//! Syllable-to-word grouping and syllable normalization over UTF-16 code units.
//! Ported from `SyllableRuns.kt` and `LyricSyllable.normalized` in `LyricLine.kt`.
//!
//! Wire output (`nativeNormalize`):
//! - `[1][count u32 BE]([start_ms i64 BE][end_ms i64 BE][start_char i32 BE][end_char i32 BE])*`
//!
//! Wire output (`nativeWordsFromRuns`):
//! - `[1][word_count u32 BE]` followed per word by:
//!   `[start_ms i64 BE][end_ms i64 BE][slice_count u32 BE]([from u32 BE][to u32 BE])*`
//!   `[syllable_count u32 BE]([start_ms i64 BE][end_ms i64 BE][start_char i32 BE][end_char i32 BE])*`
//!
//! Also hosts shared 8 KiB chunked JNI array helpers for Batch 3b lyrics modules.

use crate::flac_tagger::write_jbytes;
use crate::lyrics::blank;
use jni::objects::{JCharArray, JIntArray, JLongArray, JObject};
use jni::sys::{jboolean, jbyteArray, jint};
use jni::JNIEnv;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Syllable {
    pub start_ms: i64,
    pub end_ms: i64,
    pub start_char: i32,
    pub end_char: i32,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct TimedRunSlice {
    pub start_ms: i64,
    pub end_ms: i64,
    pub start: usize,
    pub end: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct WordSlices {
    pub start_ms: i64,
    pub end_ms: i64,
    pub slices: Vec<(usize, usize)>,
    pub syllables: Vec<Syllable>,
}

/// Shared 8 KiB chunked reader for `JCharArray` (`4096 * 2 = 8192` bytes).
pub(crate) fn read_jchars(env: &JNIEnv, array: &JCharArray) -> Option<Vec<u16>> {
    let len = usize::try_from(env.get_array_length(array).ok()?).ok()?;
    let mut out = Vec::new();
    out.try_reserve_exact(len).ok()?;
    let mut chunk = [0u16; 4096];
    let mut offset = 0usize;
    while offset < len {
        let take = (len - offset).min(chunk.len());
        let start = i32::try_from(offset).ok()?;
        env.get_char_array_region(array, start, &mut chunk[..take])
            .ok()?;
        out.extend_from_slice(&chunk[..take]);
        offset += take;
    }
    Some(out)
}

/// Shared 8 KiB chunked reader for `JLongArray` (`1024 * 8 = 8192` bytes).
pub(crate) fn read_jlongs(env: &JNIEnv, array: &JLongArray) -> Option<Vec<i64>> {
    let len = usize::try_from(env.get_array_length(array).ok()?).ok()?;
    let mut out = Vec::new();
    out.try_reserve_exact(len).ok()?;
    let mut chunk = [0i64; 1024];
    let mut offset = 0usize;
    while offset < len {
        let take = (len - offset).min(chunk.len());
        let start = i32::try_from(offset).ok()?;
        env.get_long_array_region(array, start, &mut chunk[..take])
            .ok()?;
        out.extend_from_slice(&chunk[..take]);
        offset += take;
    }
    Some(out)
}

/// Shared 8 KiB chunked reader for `JIntArray` (`2048 * 4 = 8192` bytes).
pub(crate) fn read_jints(env: &JNIEnv, array: &JIntArray) -> Option<Vec<i32>> {
    let len = usize::try_from(env.get_array_length(array).ok()?).ok()?;
    let mut out = Vec::new();
    out.try_reserve_exact(len).ok()?;
    let mut chunk = [0i32; 2048];
    let mut offset = 0usize;
    while offset < len {
        let take = (len - offset).min(chunk.len());
        let start = i32::try_from(offset).ok()?;
        env.get_int_array_region(array, start, &mut chunk[..take])
            .ok()?;
        out.extend_from_slice(&chunk[..take]);
        offset += take;
    }
    Some(out)
}

/// Shared JNI exit clearing any pending JVM exception and returning null on failure.
pub(crate) fn finish_byte_array(
    env: &JNIEnv,
    run: std::thread::Result<Option<jbyteArray>>,
) -> jbyteArray {
    match run {
        Ok(Some(array)) => array,
        Ok(None) | Err(_) => {
            if env.exception_check().unwrap_or(false) {
                let _ = env.exception_clear();
            }
            std::ptr::null_mut()
        }
    }
}

/// Scripts written without spaces between words (`SyllableRuns.kt`).
fn is_unspaced_script(unit: u16) -> bool {
    matches!(
        unit,
        0x3400..=0x9FFF // Han
            | 0x3040..=0x30FF // hiragana and katakana
            | 0x3000..=0x303F // CJK punctuation
            | 0xFF00..=0xFFEF // full-width forms
            | 0x0E00..=0x0E7F // Thai
    )
}

/// Returns `(start, end)` bounds after Kotlin `Char.isWhitespace()` trimming.
pub(crate) fn trim_bounds(units: &[u16]) -> (usize, usize) {
    let start = units.iter().position(|u| !blank(u)).unwrap_or(units.len());
    let end = units
        .iter()
        .rposition(|u| !blank(u))
        .map_or(start, |i| i + 1);
    (start, end)
}

/// Matches `LyricSyllable.normalized(parts, length)` in `LyricLine.kt`:
/// keeps `endChar > startChar && startChar < length` (allowing negative `startChar`),
/// sorts stably by `startChar`, and returns empty when fewer than 2 remain.
pub(crate) fn normalize_syllables(parts: &[Syllable], length: i32) -> Option<Vec<Syllable>> {
    let mut usable = Vec::new();
    for &part in parts {
        if part.end_char > part.start_char && part.start_char < length {
            usable.try_reserve(1).ok()?;
            usable.push(part);
        }
    }
    if usable.len() < 2 {
        return Some(Vec::new());
    }
    usable.sort_by_key(|part| part.start_char);
    let mut out = Vec::new();
    out.try_reserve_exact(usable.len()).ok()?;
    for (index, &part) in usable.iter().enumerate() {
        let start_char = if index == 0 { 0 } else { part.start_char };
        let end_char = usable.get(index + 1).map_or(length, |next| next.start_char);
        out.push(Syllable {
            start_ms: part.start_ms,
            end_ms: part.start_ms.max(part.end_ms),
            start_char,
            end_char,
        });
    }
    Some(out)
}

/// Encodes normalized syllables into `out` as `[count u32 BE]` + 24-byte entries.
pub(crate) fn encode_syllables(out: &mut Vec<u8>, syllables: &[Syllable]) -> Option<()> {
    let count = u32::try_from(syllables.len()).ok()?;
    let need = 4usize.checked_add(syllables.len().checked_mul(24)?)?;
    out.try_reserve(need).ok()?;
    out.extend_from_slice(&count.to_be_bytes());
    for s in syllables {
        out.extend_from_slice(&s.start_ms.to_be_bytes());
        out.extend_from_slice(&s.end_ms.to_be_bytes());
        out.extend_from_slice(&s.start_char.to_be_bytes());
        out.extend_from_slice(&s.end_char.to_be_bytes());
    }
    Some(())
}

/// Core `wordsFromRuns` returning UTF-16 slice descriptors into `text`.
pub(crate) fn words_from_runs_slices(
    runs: &[TimedRunSlice],
    text: &[u16],
    spacing_is_explicit: bool,
) -> Option<Vec<WordSlices>> {
    let mut glue = spacing_is_explicit;
    if !glue {
        for run in runs {
            let raw = text.get(run.start..run.end)?;
            if raw.iter().any(blank) {
                glue = true;
                break;
            }
        }
    }

    let mut words = Vec::new();
    let mut current_slices: Vec<(usize, usize)> = Vec::new();
    let mut current_len = 0usize;
    let mut current_last: Option<u16> = None;
    let mut parts: Vec<Syllable> = Vec::new();
    let mut start = 0i64;
    let mut end = 0i64;

    let flush = |words: &mut Vec<WordSlices>,
                 current_slices: &mut Vec<(usize, usize)>,
                 current_len: &mut usize,
                 current_last: &mut Option<u16>,
                 parts: &mut Vec<Syllable>,
                 start: i64,
                 end: i64|
     -> Option<()> {
        if *current_len > 0 {
            let len_i32 = i32::try_from(*current_len).ok()?;
            let syllables = normalize_syllables(parts, len_i32)?;
            let mut slices = Vec::new();
            slices.try_reserve_exact(current_slices.len()).ok()?;
            slices.extend_from_slice(current_slices);
            words.try_reserve(1).ok()?;
            words.push(WordSlices {
                start_ms: start,
                end_ms: start.max(end),
                slices,
                syllables,
            });
        }
        current_slices.clear();
        *current_len = 0;
        *current_last = None;
        parts.clear();
        Some(())
    };

    for run in runs {
        let raw = text.get(run.start..run.end)?;
        let (trim_start, trim_end) = trim_bounds(raw);
        let content = raw.get(trim_start..trim_end)?;
        if content.is_empty() {
            flush(
                &mut words,
                &mut current_slices,
                &mut current_len,
                &mut current_last,
                &mut parts,
                start,
                end,
            )?;
            continue;
        }
        let (&raw_first, _) = raw.split_first()?;
        let (&raw_last, _) = raw.split_last()?;
        let (&content_first, _) = content.split_first()?;
        let (&content_last, _) = content.split_last()?;

        let joins = glue
            && current_len > 0
            && !blank(&raw_first)
            && !current_last.is_some_and(is_unspaced_script)
            && !is_unspaced_script(content_first);
        if !joins {
            flush(
                &mut words,
                &mut current_slices,
                &mut current_len,
                &mut current_last,
                &mut parts,
                start,
                end,
            )?;
        }
        if current_len == 0 {
            start = run.start_ms;
            end = run.start_ms;
        }
        let from = i32::try_from(current_len).ok()?;
        let abs_start = run.start.checked_add(trim_start)?;
        let abs_end = run.start.checked_add(trim_end)?;
        current_slices.try_reserve(1).ok()?;
        current_slices.push((abs_start, abs_end));
        current_len = current_len.checked_add(content.len())?;
        current_last = Some(content_last);
        let to = i32::try_from(current_len).ok()?;
        let run_end = run.start_ms.max(run.end_ms);
        parts.try_reserve(1).ok()?;
        parts.push(Syllable {
            start_ms: run.start_ms,
            end_ms: run_end,
            start_char: from,
            end_char: to,
        });
        end = end.max(run_end);
        if !glue || blank(&raw_last) {
            flush(
                &mut words,
                &mut current_slices,
                &mut current_len,
                &mut current_last,
                &mut parts,
                start,
                end,
            )?;
        }
    }
    flush(
        &mut words,
        &mut current_slices,
        &mut current_len,
        &mut current_last,
        &mut parts,
        start,
        end,
    )?;
    Some(words)
}

fn encode_words_response(words: &[WordSlices]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let count = u32::try_from(words.len()).ok()?;
    out.try_reserve(5).ok()?;
    out.push(1);
    out.extend_from_slice(&count.to_be_bytes());
    for word in words {
        let slice_count = u32::try_from(word.slices.len()).ok()?;
        let need = 20usize.checked_add(word.slices.len().checked_mul(8)?)?;
        out.try_reserve(need).ok()?;
        out.extend_from_slice(&word.start_ms.to_be_bytes());
        out.extend_from_slice(&word.end_ms.to_be_bytes());
        out.extend_from_slice(&slice_count.to_be_bytes());
        for &(from, to) in &word.slices {
            out.extend_from_slice(&(u32::try_from(from).ok()?).to_be_bytes());
            out.extend_from_slice(&(u32::try_from(to).ok()?).to_be_bytes());
        }
        encode_syllables(&mut out, &word.syllables)?;
    }
    Some(out)
}

fn decode_runs(meta: &[i64], text_len: usize) -> Option<Vec<TimedRunSlice>> {
    let (rows, tail) = meta.as_chunks::<3>();
    if !tail.is_empty() {
        return None;
    }
    let mut runs = Vec::new();
    runs.try_reserve_exact(rows.len()).ok()?;
    let mut offset = 0usize;
    for &[start_ms, end_ms, len_raw] in rows {
        let len = usize::try_from(len_raw).ok()?;
        let end = offset.checked_add(len)?;
        if end > text_len {
            return None;
        }
        runs.push(TimedRunSlice {
            start_ms,
            end_ms,
            start: offset,
            end,
        });
        offset = end;
    }
    (offset == text_len).then_some(runs)
}

#[no_mangle]
pub extern "system" fn Java_com_music_nova_data_lyrics_SyllableRunsRust_nativeNormalize(
    env: JNIEnv,
    _: JObject,
    times: JLongArray,
    spans: JIntArray,
    length: jint,
) -> jbyteArray {
    let run = std::panic::catch_unwind(|| -> Option<jbyteArray> {
        let time_vals = read_jlongs(&env, &times)?;
        let span_vals = read_jints(&env, &spans)?;
        let (t_pairs, t_tail) = time_vals.as_chunks::<2>();
        let (s_pairs, s_tail) = span_vals.as_chunks::<2>();
        if !t_tail.is_empty() || !s_tail.is_empty() || t_pairs.len() != s_pairs.len() {
            return None;
        }
        let mut parts = Vec::new();
        parts.try_reserve_exact(t_pairs.len()).ok()?;
        for (&[start_ms, end_ms], &[start_char, end_char]) in t_pairs.iter().zip(s_pairs.iter()) {
            parts.push(Syllable {
                start_ms,
                end_ms,
                start_char,
                end_char,
            });
        }
        let normalized = normalize_syllables(&parts, length)?;
        let mut out = Vec::new();
        out.try_reserve(1).ok()?;
        out.push(1);
        encode_syllables(&mut out, &normalized)?;
        write_jbytes(&env, &out)
    });
    finish_byte_array(&env, run)
}

#[no_mangle]
pub extern "system" fn Java_com_music_nova_data_lyrics_SyllableRunsRust_nativeWordsFromRuns(
    env: JNIEnv,
    _: JObject,
    meta: JLongArray,
    text: JCharArray,
    spacing_is_explicit: jboolean,
) -> jbyteArray {
    let run = std::panic::catch_unwind(|| -> Option<jbyteArray> {
        let meta_vals = read_jlongs(&env, &meta)?;
        let units = read_jchars(&env, &text)?;
        let runs = decode_runs(&meta_vals, units.len())?;
        let words = words_from_runs_slices(&runs, &units, spacing_is_explicit != 0)?;
        let out = encode_words_response(&words)?;
        write_jbytes(&env, &out)
    });
    finish_byte_array(&env, run)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_runs(items: &[(i64, i64, &str)]) -> (Vec<TimedRunSlice>, Vec<u16>) {
        let mut text = Vec::new();
        let mut runs = Vec::new();
        for &(s, e, raw) in items {
            let start = text.len();
            text.extend(raw.encode_utf16());
            runs.push(TimedRunSlice {
                start_ms: s,
                end_ms: e,
                start,
                end: text.len(),
            });
        }
        (runs, text)
    }

    fn materialize(words: &[WordSlices], text: &[u16]) -> Vec<(i64, i64, String, Vec<Syllable>)> {
        words
            .iter()
            .map(|w| {
                let mut buf = Vec::new();
                for &(a, b) in &w.slices {
                    buf.extend_from_slice(&text[a..b]);
                }
                (
                    w.start_ms,
                    w.end_ms,
                    String::from_utf16(&buf).unwrap(),
                    w.syllables.clone(),
                )
            })
            .collect()
    }

    #[test]
    fn normalize_filters_sorts_stably_and_allows_negative_start() {
        let parts = [
            Syllable {
                start_ms: 50,
                end_ms: 40, // clamped to 50
                start_char: 2,
                end_char: 4,
            },
            Syllable {
                start_ms: 10,
                end_ms: 20,
                start_char: -1, // allowed because end > start && start < length
                end_char: 1,
            },
            Syllable {
                start_ms: 99,
                end_ms: 100,
                start_char: 2,
                end_char: 2, // dropped: end == start
            },
            Syllable {
                start_ms: 88,
                end_ms: 90,
                start_char: 5,
                end_char: 7, // dropped: start >= length
            },
            Syllable {
                start_ms: 60,
                end_ms: 80,
                start_char: 2, // ties with first part; stable sort keeps 50ms first
                end_char: 5,
            },
        ];
        assert_eq!(
            normalize_syllables(&parts, 5).unwrap(),
            vec![
                Syllable {
                    start_ms: 10,
                    end_ms: 20,
                    start_char: 0,
                    end_char: 2,
                },
                Syllable {
                    start_ms: 50,
                    end_ms: 50,
                    start_char: 2,
                    end_char: 2,
                },
                Syllable {
                    start_ms: 60,
                    end_ms: 80,
                    start_char: 2,
                    end_char: 5,
                },
            ]
        );
        assert!(normalize_syllables(&parts[..1], 5).unwrap().is_empty());
    }

    #[test]
    fn glue_whitespace_unspaced_scripts_and_explicit_flag() {
        let (runs, text) = make_runs(&[
            (0, 100, "long "),
            (100, 200, "e"),
            (200, 400, "nough "),
            (400, 500, "   "),
            (500, 600, "東"),
            (600, 700, "京"),
            (700, 800, "ก"),
            (800, 900, "ข"),
        ]);
        let words = materialize(&words_from_runs_slices(&runs, &text, false).unwrap(), &text);
        assert_eq!(words.len(), 6);
        assert_eq!(words[0].2, "long");
        assert!(words[0].3.is_empty());
        assert_eq!(words[1].2, "enough");
        assert_eq!(words[1].3.len(), 2);
        assert_eq!(words[2].2, "東");
        assert_eq!(words[3].2, "京");
        assert_eq!(words[4].2, "ก");
        assert_eq!(words[5].2, "ข");

        let (no_ws_runs, no_ws_text) = make_runs(&[(0, 100, "e"), (100, 200, "nough")]);
        let unglued = materialize(
            &words_from_runs_slices(&no_ws_runs, &no_ws_text, false).unwrap(),
            &no_ws_text,
        );
        assert_eq!(unglued.len(), 2);
        let glued = materialize(
            &words_from_runs_slices(&no_ws_runs, &no_ws_text, true).unwrap(),
            &no_ws_text,
        );
        assert_eq!(glued.len(), 1);
        assert_eq!(glued[0].2, "enough");
    }

    #[test]
    fn rejects_mismatched_run_lengths() {
        assert!(decode_runs(&[0, 1], 0).is_none());
        assert!(decode_runs(&[0, 1, -1], 0).is_none());
        assert!(decode_runs(&[0, 1, 2], 1).is_none());
        assert!(decode_runs(&[0, 1, 1], 2).is_none());
    }
}
