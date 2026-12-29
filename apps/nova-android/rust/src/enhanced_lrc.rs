//! Enhanced ("A2") LRC parser and HTML entity decoder over UTF-16 code units.
//! Ported from `EnhancedLrc.kt`, reusing `syllable_runs` for word/syllable grouping.
//!
//! Wire output (`nativeDecodeEntities`):
//! - `[0]` when unchanged (caller keeps original `String` reference).
//! - `[1][char_count u32 BE][u16 BE * char_count]` when decoded (preserving lone surrogates).
//!
//! Wire output (`nativeParse`):
//! - `[1][line_count u32 BE]` followed per line by:
//!   `[time_ms i64 BE][word_count u32 BE]`
//!   - If `word_count == 0`: `[text_len u32 BE][u16 BE * text_len]`
//!   - If `word_count > 0`: per word:
//!     `[start_ms i64 BE][end_ms i64 BE][text_len u32 BE][u16 BE * text_len]` + encoded syllables.
//!
//!   Kotlin joins word texts with `" "` and calls `withInstrumentalGaps()`.

use crate::flac_tagger::write_jbytes;
use crate::syllable_runs::{
    encode_syllables, finish_byte_array, read_jchars, trim_bounds, words_from_runs_slices,
    Syllable, TimedRunSlice,
};
use jni::objects::{JCharArray, JObject};
use jni::sys::jbyteArray;
use jni::JNIEnv;

const TAIL_MS: i64 = 800;

struct WordMatch<'a> {
    start_ms: i64,
    raw: &'a [u16],
}

struct Row<'a> {
    time_ms: i64,
    words: Vec<WordMatch<'a>>,
    plain: &'a [u16],
}

struct ParsedWord {
    start_ms: i64,
    end_ms: i64,
    text: Vec<u16>,
    syllables: Vec<Syllable>,
}

struct ParsedLine {
    time_ms: i64,
    plain: Vec<u16>,
    words: Vec<ParsedWord>,
}

fn is_ascii_digit(u: u16) -> bool {
    (b'0' as u16..=b'9' as u16).contains(&u)
}

fn is_ascii_hex(u: u16) -> bool {
    is_ascii_digit(u)
        || (b'a' as u16..=b'f' as u16).contains(&u)
        || (b'A' as u16..=b'F' as u16).contains(&u)
}

/// JVM Regex `.` (without DOTALL) rejects these five line terminators.
fn is_regex_line_terminator(u: u16) -> bool {
    matches!(u, 0x000A | 0x000D | 0x0085 | 0x2028 | 0x2029)
}

fn push_code_point_utf16(out: &mut Vec<u16>, value: i32) -> Option<()> {
    // JVM Character.isValidCodePoint(cp) accepts 0..=0x10FFFF INCLUDING lone surrogates.
    if !(0..=0x10_FFFF).contains(&value) {
        return None;
    }
    if value <= 0xFFFF {
        out.try_reserve(1).ok()?;
        out.push(value as u16);
    } else {
        let v = (value as u32) - 0x1_0000;
        let high = (0xD800 + (v >> 10)) as u16;
        let low = (0xDC00 + (v & 0x3FF)) as u16;
        out.try_reserve(2).ok()?;
        out.push(high);
        out.push(low);
    }
    Some(())
}

fn parse_i32_radix(units: &[u16], radix: u32) -> Option<i32> {
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(units.len()).ok()?;
    for &u in units {
        bytes.push(u8::try_from(u).ok()?);
    }
    let s = std::str::from_utf8(&bytes).ok()?;
    i32::from_str_radix(s, radix).ok()
}

fn replace_numeric(input: &[u16], hex: bool) -> Option<Vec<u16>> {
    let mut out: Option<Vec<u16>> = None;
    let mut i = 0usize;
    let prefix_len = if hex { 3 } else { 2 };
    let amp = b'&' as u16;
    let hash = b'#' as u16;
    let x = b'x' as u16;
    let semi = b';' as u16;

    while i < input.len() {
        let matched = input.get(i) == Some(&amp)
            && input.get(i + 1) == Some(&hash)
            && (!hex || input.get(i + 2) == Some(&x));
        if matched {
            let digits_start = i + prefix_len;
            let mut j = digits_start;
            while j < input.len() {
                let u = input[j];
                if if hex {
                    is_ascii_hex(u)
                } else {
                    is_ascii_digit(u)
                } {
                    j += 1;
                } else {
                    break;
                }
            }
            if j > digits_start && input.get(j) == Some(&semi) {
                let radix = if hex { 16 } else { 10 };
                let digits = &input[digits_start..j];
                if let Some(cp) = parse_i32_radix(digits, radix) {
                    if (0..=0x10_FFFF).contains(&cp) {
                        if out.is_none() {
                            let mut v = Vec::new();
                            v.try_reserve(input.len()).ok()?;
                            v.extend_from_slice(&input[..i]);
                            out = Some(v);
                        }
                        if let Some(buf) = out.as_mut() {
                            push_code_point_utf16(buf, cp)?;
                        }
                        i = j + 1;
                        continue;
                    }
                }
                if let Some(buf) = out.as_mut() {
                    buf.try_reserve(j + 1 - i).ok()?;
                    buf.extend_from_slice(&input[i..=j]);
                }
                i = j + 1;
                continue;
            }
        }
        if let Some(buf) = out.as_mut() {
            buf.try_reserve(1).ok()?;
            buf.push(input[i]);
        }
        i += 1;
    }
    out
}

fn replace_literal(input: &[u16], needle: &[u8], replacement: u16) -> Option<Vec<u16>> {
    let mut out: Option<Vec<u16>> = None;
    let mut i = 0usize;
    let n = needle.len();
    while i < input.len() {
        let hit = i + n <= input.len()
            && input[i..i + n]
                .iter()
                .zip(needle.iter())
                .all(|(&u, &b)| u == u16::from(b));
        if hit {
            if out.is_none() {
                let mut v = Vec::new();
                v.try_reserve(input.len()).ok()?;
                v.extend_from_slice(&input[..i]);
                out = Some(v);
            }
            if let Some(buf) = out.as_mut() {
                buf.try_reserve(1).ok()?;
                buf.push(replacement);
            }
            i += n;
        } else {
            if let Some(buf) = out.as_mut() {
                buf.try_reserve(1).ok()?;
                buf.push(input[i]);
            }
            i += 1;
        }
    }
    out
}

/// Exact Kotlin `EnhancedLrc.decodeEntities` pass order, returning `None` if unchanged.
/// Pass order: `&#x...;`, `&#...;`, `&apos;`, `&quot;`, `&nbsp;` (0x20), `&lt;`, `&gt;`, `&amp;` LAST.
fn decode_entities(input: &[u16]) -> Option<Vec<u16>> {
    if !input.contains(&(b'&' as u16)) {
        return None;
    }
    let mut cur: Option<Vec<u16>> = None;
    macro_rules! apply {
        ($expr:expr) => {
            if let Some(next) = $expr {
                cur = Some(next);
            }
        };
    }
    apply!(replace_numeric(cur.as_deref().unwrap_or(input), true));
    apply!(replace_numeric(cur.as_deref().unwrap_or(input), false));
    apply!(replace_literal(
        cur.as_deref().unwrap_or(input),
        b"&apos;",
        b'\'' as u16
    ));
    apply!(replace_literal(
        cur.as_deref().unwrap_or(input),
        b"&quot;",
        b'"' as u16
    ));
    apply!(replace_literal(
        cur.as_deref().unwrap_or(input),
        b"&nbsp;",
        0x20
    ));
    apply!(replace_literal(
        cur.as_deref().unwrap_or(input),
        b"&lt;",
        b'<' as u16
    ));
    apply!(replace_literal(
        cur.as_deref().unwrap_or(input),
        b"&gt;",
        b'>' as u16
    ));
    // Must stay last so "&amp;#x27;" and "&amp;lt;" do not decode twice.
    apply!(replace_literal(
        cur.as_deref().unwrap_or(input),
        b"&amp;",
        b'&' as u16
    ));
    cur
}

fn parse_digits(units: &[u16]) -> Option<i64> {
    let mut value = 0i64;
    for &u in units {
        if !is_ascii_digit(u) {
            return None;
        }
        value = value * 10 + i64::from(u - b'0' as u16);
    }
    Some(value)
}

/// Parses `(\d{1,3}):(\d{2})[.:](\d{2,3})` followed by `close` starting at `pos`.
/// Returns `(time_ms, end_index_after_close)`.
fn parse_stamp(units: &[u16], pos: usize, close: u16) -> Option<(i64, usize)> {
    let mut i = pos;
    let min_start = i;
    while i < units.len() && i - min_start < 3 && is_ascii_digit(units[i]) {
        i += 1;
    }
    let min_len = i - min_start;
    if min_len == 0 {
        return None;
    }
    if units.get(i) != Some(&(b':' as u16)) {
        return None;
    }
    i += 1;
    let sec_start = i;
    if sec_start + 2 > units.len()
        || !is_ascii_digit(units[sec_start])
        || !is_ascii_digit(units[sec_start + 1])
    {
        return None;
    }
    i = sec_start + 2;
    match units.get(i).copied() {
        Some(u) if u == b'.' as u16 || u == b':' as u16 => i += 1,
        _ => return None,
    }
    let frac_start = i;
    while i < units.len() && i - frac_start < 3 && is_ascii_digit(units[i]) {
        i += 1;
    }
    let frac_len = i - frac_start;
    if frac_len != 2 && frac_len != 3 {
        return None;
    }
    if units.get(i) != Some(&close) {
        return None;
    }
    let minutes = parse_digits(&units[min_start..min_start + min_len])?;
    let seconds = parse_digits(&units[sec_start..sec_start + 2])?;
    let frac = parse_digits(&units[frac_start..frac_start + frac_len])?;
    let frac_ms = if frac_len == 3 { frac } else { frac * 10 };
    Some((minutes * 60_000 + seconds * 1_000 + frac_ms, i + 1))
}

fn find_word_matches(body: &[u16]) -> Option<Vec<WordMatch<'_>>> {
    let lt = b'<' as u16;
    let gt = b'>' as u16;
    let mut words = Vec::new();
    let mut i = 0usize;
    while i < body.len() {
        if body[i] == lt {
            if let Some((start_ms, raw_start)) = parse_stamp(body, i + 1, gt) {
                let mut raw_end = raw_start;
                while raw_end < body.len() && body[raw_end] != lt {
                    raw_end += 1;
                }
                words.try_reserve(1).ok()?;
                words.push(WordMatch {
                    start_ms,
                    raw: &body[raw_start..raw_end],
                });
                i = raw_end;
                continue;
            }
        }
        i += 1;
    }
    Some(words)
}

/// Splits UTF-16 input matching Kotlin `String.lineSequence()` (`\r\n`, `\n`, `\r`).
fn for_each_line<'a>(input: &'a [u16], mut f: impl FnMut(&'a [u16]) -> Option<()>) -> Option<()> {
    let lf = 0x000Au16;
    let cr = 0x000Du16;
    let mut start = 0usize;
    let mut i = 0usize;
    while i < input.len() {
        let u = input[i];
        if u == lf || u == cr {
            f(&input[start..i])?;
            if u == cr && input.get(i + 1) == Some(&lf) {
                i += 1;
            }
            start = i + 1;
        }
        i += 1;
    }
    f(&input[start..])
}

fn parse_enhanced_lrc(input: &[u16]) -> Option<Vec<ParsedLine>> {
    let lbracket = b'[' as u16;
    let rbracket = b']' as u16;
    let mut rows: Vec<Row<'_>> = Vec::new();
    for_each_line(input, |line| {
        let (ts, te) = trim_bounds(line);
        let trimmed = &line[ts..te];
        if trimmed.first() != Some(&lbracket) {
            return Some(());
        }
        let Some((time_ms, body_start)) = parse_stamp(trimmed, 1, rbracket) else {
            return Some(());
        };
        let body = &trimmed[body_start..];
        if body.iter().copied().any(is_regex_line_terminator) {
            return Some(());
        }
        let words = find_word_matches(body)?;
        let (ps, pe) = trim_bounds(body);
        rows.try_reserve(1).ok()?;
        rows.push(Row {
            time_ms,
            words,
            plain: &body[ps..pe],
        });
        Some(())
    })?;

    rows.sort_by_key(|r| r.time_ms);
    if rows.iter().all(|r| r.words.is_empty()) {
        return Some(Vec::new());
    }

    let mut out = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        if row.words.is_empty() {
            let decoded = decode_entities(row.plain);
            let slice = decoded.as_deref().unwrap_or(row.plain);
            if slice.is_empty() {
                continue;
            }
            let mut plain = Vec::new();
            plain.try_reserve_exact(slice.len()).ok()?;
            plain.extend_from_slice(slice);
            out.try_reserve(1).ok()?;
            out.push(ParsedLine {
                time_ms: row.time_ms,
                plain,
                words: Vec::new(),
            });
            continue;
        }
        let last_word = row.words.last()?;
        let line_end = rows
            .get(index + 1)
            .map_or(last_word.start_ms + TAIL_MS, |next| next.time_ms);

        let mut arena: Vec<u16> = Vec::new();
        let mut runs: Vec<TimedRunSlice> = Vec::new();
        runs.try_reserve_exact(row.words.len()).ok()?;
        for (i, word_match) in row.words.iter().enumerate() {
            let word_end = row.words.get(i + 1).map_or(line_end, |next| next.start_ms);
            let decoded = decode_entities(word_match.raw);
            let slice = decoded.as_deref().unwrap_or(word_match.raw);
            let start = arena.len();
            arena.try_reserve(slice.len()).ok()?;
            arena.extend_from_slice(slice);
            runs.push(TimedRunSlice {
                start_ms: word_match.start_ms,
                end_ms: word_end,
                start,
                end: arena.len(),
            });
        }
        let grouped = words_from_runs_slices(&runs, &arena, false)?;
        if grouped.is_empty() {
            continue;
        }
        let first_start = grouped[0].start_ms;
        let mut words = Vec::new();
        words.try_reserve_exact(grouped.len()).ok()?;
        for w in grouped {
            let mut text = Vec::new();
            let total_len: usize = w
                .slices
                .iter()
                .try_fold(0usize, |acc, &(a, b)| acc.checked_add(b.checked_sub(a)?))?;
            text.try_reserve_exact(total_len).ok()?;
            for &(a, b) in &w.slices {
                text.extend_from_slice(arena.get(a..b)?);
            }
            words.push(ParsedWord {
                start_ms: w.start_ms,
                end_ms: w.end_ms,
                text,
                syllables: w.syllables,
            });
        }
        out.try_reserve(1).ok()?;
        out.push(ParsedLine {
            time_ms: row.time_ms.min(first_start),
            plain: Vec::new(),
            words,
        });
    }
    Some(out)
}

fn encode_u16_vec(out: &mut Vec<u8>, units: &[u16]) -> Option<()> {
    let count = u32::try_from(units.len()).ok()?;
    let need = 4usize.checked_add(units.len().checked_mul(2)?)?;
    out.try_reserve(need).ok()?;
    out.extend_from_slice(&count.to_be_bytes());
    for &u in units {
        out.extend_from_slice(&u.to_be_bytes());
    }
    Some(())
}

fn encode_parsed(lines: &[ParsedLine]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let count = u32::try_from(lines.len()).ok()?;
    out.try_reserve(5).ok()?;
    out.push(1);
    out.extend_from_slice(&count.to_be_bytes());
    for line in lines {
        let word_count = u32::try_from(line.words.len()).ok()?;
        out.try_reserve(12).ok()?;
        out.extend_from_slice(&line.time_ms.to_be_bytes());
        out.extend_from_slice(&word_count.to_be_bytes());
        if line.words.is_empty() {
            encode_u16_vec(&mut out, &line.plain)?;
        } else {
            for word in &line.words {
                out.try_reserve(16).ok()?;
                out.extend_from_slice(&word.start_ms.to_be_bytes());
                out.extend_from_slice(&word.end_ms.to_be_bytes());
                encode_u16_vec(&mut out, &word.text)?;
                encode_syllables(&mut out, &word.syllables)?;
            }
        }
    }
    Some(out)
}

#[no_mangle]
pub extern "system" fn Java_com_music_nova_data_lyrics_EnhancedLrcRust_nativeDecodeEntities(
    env: JNIEnv,
    _: JObject,
    text: JCharArray,
) -> jbyteArray {
    let run = std::panic::catch_unwind(|| -> Option<jbyteArray> {
        let units = read_jchars(&env, &text)?;
        match decode_entities(&units) {
            None => write_jbytes(&env, &[0u8]),
            Some(decoded) => {
                let mut out = Vec::new();
                out.try_reserve(1).ok()?;
                out.push(1u8);
                encode_u16_vec(&mut out, &decoded)?;
                write_jbytes(&env, &out)
            }
        }
    });
    finish_byte_array(&env, run)
}

#[no_mangle]
pub extern "system" fn Java_com_music_nova_data_lyrics_EnhancedLrcRust_nativeParse(
    env: JNIEnv,
    _: JObject,
    lrc: JCharArray,
) -> jbyteArray {
    let run = std::panic::catch_unwind(|| -> Option<jbyteArray> {
        let units = read_jchars(&env, &lrc)?;
        let lines = parse_enhanced_lrc(&units)?;
        let out = encode_parsed(&lines)?;
        write_jbytes(&env, &out)
    });
    finish_byte_array(&env, run)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utf16(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    #[test]
    fn decode_entities_order_lone_surrogates_and_overflow() {
        assert_eq!(decode_entities(&utf16("plain text")), None);
        assert_eq!(decode_entities(&utf16("a & b")), None);
        assert_eq!(decode_entities(&utf16("&amp;lt;")).unwrap(), utf16("&lt;"));
        assert_eq!(
            decode_entities(&utf16("&amp;#x27;")).unwrap(),
            utf16("&#x27;")
        );
        assert_eq!(decode_entities(&utf16("&#x26;lt;")).unwrap(), utf16("<"));
        assert_eq!(decode_entities(&utf16("&#x26;#65;")).unwrap(), utf16("A"));
        assert_eq!(
            decode_entities(&utf16("&apos;&quot;&nbsp;&lt;&gt;&amp;")).unwrap(),
            utf16("'\" <>&")
        );
        assert_eq!(
            decode_entities(&utf16("&#128293; &#x1F525;")).unwrap(),
            utf16("🔥 🔥")
        );
        assert_eq!(decode_entities(&utf16("&#99999999999; &#x110000;")), None);
        // Lone surrogate allowed by JVM Character.isValidCodePoint!
        assert_eq!(
            decode_entities(&utf16("&#xD800;&#xDC00;")).unwrap(),
            vec![0xD800u16, 0xDC00u16]
        );
    }

    #[test]
    fn parse_enhanced_lrc_edge_cases() {
        // Plain LRC returns empty.
        assert!(
            parse_enhanced_lrc(&utf16("[00:01.00]plain\n[00:02.00]line"))
                .unwrap()
                .is_empty()
        );

        // Word earlier than row stamp uses minOf(row, firstWord); closing word gets +800ms.
        // Closing bare stamp protects the space after "nough" from line.trim().
        let src = "[00:05.00]<00:04.50>e<00:04.60>nough <00:04.90>\n[00:02.00]intro&#x27;s\n[00:03.00]<00:03.00>hi\u{2028}bad";
        let lines = parse_enhanced_lrc(&utf16(src)).unwrap();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].time_ms, 2_000);
        assert_eq!(lines[0].plain, utf16("intro's"));
        assert!(lines[0].words.is_empty());
        assert_eq!(lines[1].time_ms, 4_500);
        assert_eq!(lines[1].words.len(), 1);
        assert_eq!(lines[1].words[0].text, utf16("enough"));
        assert_eq!(lines[1].words[0].end_ms, 4_900);
        assert_eq!(lines[1].words[0].syllables.len(), 2);
        // Trailing space without closing bare stamp is stripped by line.trim() -> unglued + TAIL_MS.
        let tail = parse_enhanced_lrc(&utf16("[00:05.00]<00:04.50>e<00:04.60>nough ")).unwrap();
        assert_eq!(tail[0].words.len(), 2);
        assert_eq!(tail[0].words[1].end_ms, 4_600 + TAIL_MS);
    }
}
