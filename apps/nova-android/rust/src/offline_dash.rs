//! Pure-std MPEG-DASH MPD parser and HLS VOD playlist renderer matching `OfflineDash`.
//!
//! Wire output for `nativeParse`:
//! - `[0][err_code u8]`: definitive refusal mapping verbatim to Kotlin `error(...)`:
//!   1 = Encrypted DASH cannot be saved
//!   2 = Multi-period DASH cannot be saved
//!   3 = DASH manifest has no segment template
//!   4 = DASH manifest has no initialization segment
//!   5 = DASH manifest has no media template
//!   6 = Unsupported DASH media template
//!   7 = DASH manifest has neither a timeline nor a segment duration
//!   8 = DASH manifest states no duration
//!   9 = DASH manifest has no segments
//! - `[1][init_len u32 BE][init UTF-8][count u32 BE]([url_len u32 BE][url UTF-8][sec f64 BE])*`
//! - `null`: unexpected wire/OOM/hostile repeat count -> Kotlin fallback.
//!
//! Wire output for `nativePlaylist`:
//! - `[1][UTF-8 HLS playlist]`
//! - `null`: fallback (e.g. finite duration `>= 1e15` outside fast `u128` HALF_UP formatter).
use crate::flac_tagger::{read_jbytes, write_jbytes};
use jni::objects::{JByteArray, JDoubleArray, JObject};
use jni::sys::jbyteArray;
use jni::JNIEnv;

const MAX_SEGMENTS: usize = 1_000_000;

const ERR_ENCRYPTED: u8 = 1;
const ERR_MULTI_PERIOD: u8 = 2;
const ERR_NO_TEMPLATE: u8 = 3;
const ERR_NO_INIT: u8 = 4;
const ERR_NO_MEDIA: u8 = 5;
const ERR_UNSUPPORTED_MEDIA: u8 = 6;
const ERR_NO_TIMELINE_OR_DURATION: u8 = 7;
const ERR_NO_DURATION: u8 = 8;
const ERR_NO_SEGMENTS: u8 = 9;

enum ParseOutcome {
    Refused(u8),
    Plan {
        initialization: String,
        media: Vec<String>,
        seconds: Vec<f64>,
    },
    Fallback,
}

fn is_jvm_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | 0x0B | 0x0C | b'\r')
}

fn is_jvm_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn find_ascii_ci(haystack: &[u8], needle: &[u8], start: usize) -> Option<usize> {
    if needle.is_empty() || start > haystack.len() || haystack.len() - start < needle.len() {
        return None;
    }
    let last = haystack.len() - needle.len();
    for i in start..=last {
        if haystack[i..i + needle.len()].eq_ignore_ascii_case(needle) {
            return Some(i);
        }
    }
    None
}

fn find_bytes(haystack: &[u8], needle: &[u8], start: usize) -> Option<usize> {
    if needle.is_empty() || start > haystack.len() || haystack.len() - start < needle.len() {
        return None;
    }
    let last = haystack.len() - needle.len();
    for i in start..=last {
        if &haystack[i..i + needle.len()] == needle {
            return Some(i);
        }
    }
    None
}

fn count_periods(manifest: &[u8]) -> usize {
    let needle = b"<Period";
    let mut pos = 0usize;
    let mut count = 0usize;
    while let Some(at) = find_bytes(manifest, needle, pos) {
        let after = at + needle.len();
        if let Some(&next) = manifest.get(after) {
            if is_jvm_ws(next) || next == b'>' {
                count += 1;
                pos = after + 1;
                continue;
            }
        }
        pos = at + 1;
    }
    count
}

/// Matches `\b$name\s*=\s*"([^"]*)"` with configurable ASCII case sensitivity.
fn find_attr<'a>(attrs: &'a [u8], name: &[u8], ignore_case: bool) -> Option<&'a [u8]> {
    let mut pos = 0usize;
    while pos < attrs.len() {
        let found = if ignore_case {
            find_ascii_ci(attrs, name, pos)?
        } else {
            find_bytes(attrs, name, pos)?
        };
        let left_ok = found == 0 || !is_jvm_word(attrs[found - 1]);
        let mut q = found + name.len();
        let right_ok = q == attrs.len() || !is_jvm_word(attrs[q]);
        if left_ok && right_ok {
            while q < attrs.len() && is_jvm_ws(attrs[q]) {
                q += 1;
            }
            if attrs.get(q) == Some(&b'=') {
                q += 1;
                while q < attrs.len() && is_jvm_ws(attrs[q]) {
                    q += 1;
                }
                if attrs.get(q) == Some(&b'"') {
                    q += 1;
                    let start = q;
                    if let Some(end_rel) = attrs[start..].iter().position(|&b| b == b'"') {
                        return Some(&attrs[start..start + end_rel]);
                    }
                    return None;
                }
            }
        }
        pos = found + 1;
    }
    None
}

fn parse_i64_attr(bytes: &[u8]) -> Option<i64> {
    std::str::from_utf8(bytes).ok()?.parse::<i64>().ok()
}

fn parse_i32_attr(bytes: &[u8]) -> Option<i32> {
    std::str::from_utf8(bytes).ok()?.parse::<i32>().ok()
}

/// Parses JVM `String.toDoubleOrNull()` conservatively: rejects type suffixes (`d`/`f`)
/// or exotic hex floats by returning `Err(())` so Kotlin handles them verbatim.
fn parse_timescale(bytes: &[u8]) -> Result<Option<f64>, ()> {
    let s = std::str::from_utf8(bytes).map_err(|_| ())?;
    let trimmed = s.trim_matches(|c: char| c <= ' ');
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.eq_ignore_ascii_case("nan") {
        return Ok(None);
    }
    if trimmed.eq_ignore_ascii_case("infinity") || trimmed.eq_ignore_ascii_case("+infinity") {
        return Ok(Some(f64::INFINITY));
    }
    if trimmed.eq_ignore_ascii_case("-infinity") {
        return Ok(None);
    }
    if trimmed
        .bytes()
        .any(|b| matches!(b, b'd' | b'D' | b'f' | b'F' | b'x' | b'X' | b'p' | b'P'))
    {
        return Err(());
    }
    match trimmed.parse::<f64>() {
        Ok(v) if v > 0.0 => Ok(Some(v)),
        Ok(_) => Ok(None),
        Err(_) => Ok(None),
    }
}

fn is_lossless(codecs_lower: &[u8]) -> bool {
    codecs_lower.starts_with(b"flac") || codecs_lower.starts_with(b"alac")
}

struct Rendition<'a> {
    lossless: bool,
    bandwidth: i64,
    body: &'a [u8],
}

/// Matches `<Representation\b([^>]*?)(?:/>|>(.*?)</Representation>)` (`IGNORE_CASE | DOT_MATCHES_ALL`).
fn best_rendition(manifest: &[u8]) -> Option<Rendition<'_>> {
    let open_tag = b"<Representation";
    let close_tag = b"</Representation>";
    let mut best: Option<Rendition<'_>> = None;
    let mut pos = 0usize;
    while let Some(at) = find_ascii_ci(manifest, open_tag, pos) {
        let after = at + open_tag.len();
        let word_ok = after >= manifest.len() || !is_jvm_word(manifest[after]);
        if !word_ok {
            pos = at + 1;
            continue;
        }
        let Some(gt_rel) = manifest[after..].iter().position(|&b| b == b'>') else {
            break;
        };
        let gt = after + gt_rel;
        let (attrs, body, next_pos) = if gt > after && manifest[gt - 1] == b'/' {
            (&manifest[after..gt - 1], &[][..], gt + 1)
        } else if let Some(close_at) = find_ascii_ci(manifest, close_tag, gt + 1) {
            (
                &manifest[after..gt],
                &manifest[gt + 1..close_at],
                close_at + close_tag.len(),
            )
        } else {
            pos = at + 1;
            continue;
        };

        let bandwidth = find_attr(attrs, b"bandwidth", true)
            .and_then(parse_i64_attr)
            .unwrap_or(0);
        let codecs_raw = find_attr(attrs, b"codecs", true).unwrap_or(&[]);
        let mut codecs_lower = [0u8; 4];
        let copy_len = codecs_raw.len().min(4);
        for (dst, &src) in codecs_lower[..copy_len]
            .iter_mut()
            .zip(&codecs_raw[..copy_len])
        {
            *dst = src.to_ascii_lowercase();
        }
        let lossless = copy_len >= 4 && is_lossless(&codecs_lower);
        let candidate = Rendition {
            lossless,
            bandwidth,
            body,
        };
        let replace = match &best {
            None => true,
            // Kotlin `maxWithOrNull` keeps the FIRST element on a tie (strict `>`).
            Some(cur) => (candidate.lossless, candidate.bandwidth) > (cur.lossless, cur.bandwidth),
        };
        if replace {
            best = Some(candidate);
        }
        pos = next_pos;
    }
    best
}

fn find_segment_template_attrs(scope: &[u8]) -> Option<&[u8]> {
    let needle = b"<SegmentTemplate";
    let at = find_ascii_ci(scope, needle, 0)?;
    let start = at + needle.len();
    let end_rel = scope[start..].iter().position(|&b| b == b'>')?;
    Some(&scope[start..start + end_rel])
}

fn find_segment_timeline(scope: &[u8]) -> Option<&[u8]> {
    let open = b"<SegmentTimeline>";
    let close = b"</SegmentTimeline>";
    let at = find_ascii_ci(scope, open, 0)?;
    let body_start = at + open.len();
    let close_at = find_ascii_ci(scope, close, body_start)?;
    Some(&scope[body_start..close_at])
}

/// Exact entity unescape order from `OfflineDash.kt`: `&amp;` MUST be last.
fn unescape_xml(value: &str) -> String {
    value
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// Matches JVM `Regex("PT(?:(\\d+(?:\\.\\d+)?)H)?(?:(\\d+(?:\\.\\d+)?)M)?(?:(\\d+(?:\\.\\d+)?)S)?").find(value)`.
fn iso_seconds(value: &[u8]) -> Option<f64> {
    let at = find_bytes(value, b"PT", 0)?;
    let mut p = at + 2;
    let mut parse_part = |unit: u8| -> Option<f64> {
        let save = p;
        let num_start = p;
        while p < value.len() && value[p].is_ascii_digit() {
            p += 1;
        }
        if p == num_start {
            p = save;
            return Some(0.0);
        }
        if value.get(p) == Some(&b'.') {
            let frac_start = p + 1;
            let mut q = frac_start;
            while q < value.len() && value[q].is_ascii_digit() {
                q += 1;
            }
            if q > frac_start {
                p = q;
            }
        }
        if value.get(p) == Some(&unit) {
            let slice = std::str::from_utf8(&value[num_start..p]).ok()?;
            let val = slice.parse::<f64>().ok()?;
            p += 1;
            Some(val)
        } else {
            p = save;
            Some(0.0)
        }
    };
    let h = parse_part(b'H')?;
    let m = parse_part(b'M')?;
    let s = parse_part(b'S')?;
    let total = h * 3600.0 + m * 60.0 + s;
    (total > 0.0).then_some(total)
}

fn parse_manifest(manifest_bytes: &[u8]) -> ParseOutcome {
    if std::str::from_utf8(manifest_bytes).is_err() {
        return ParseOutcome::Fallback;
    }
    if find_ascii_ci(manifest_bytes, b"<ContentProtection", 0).is_some() {
        return ParseOutcome::Refused(ERR_ENCRYPTED);
    }
    if count_periods(manifest_bytes) > 1 {
        return ParseOutcome::Refused(ERR_MULTI_PERIOD);
    }

    let rendition = best_rendition(manifest_bytes);
    let scope = rendition
        .as_ref()
        .map(|r| r.body)
        .filter(|body| find_ascii_ci(body, b"<SegmentTemplate", 0).is_some())
        .unwrap_or(manifest_bytes);
    let Some(template) = find_segment_template_attrs(scope) else {
        return ParseOutcome::Refused(ERR_NO_TEMPLATE);
    };

    let Some(init_raw) = find_attr(template, b"initialization", true) else {
        return ParseOutcome::Refused(ERR_NO_INIT);
    };
    let Ok(init_str) = std::str::from_utf8(init_raw) else {
        return ParseOutcome::Fallback;
    };
    let initialization = unescape_xml(init_str);

    let Some(media_raw) = find_attr(template, b"media", true) else {
        return ParseOutcome::Refused(ERR_NO_MEDIA);
    };
    let Ok(media_str) = std::str::from_utf8(media_raw) else {
        return ParseOutcome::Fallback;
    };
    let media_template = unescape_xml(media_str);
    if !media_template.contains("$Number$") {
        return ParseOutcome::Refused(ERR_UNSUPPORTED_MEDIA);
    }

    let timescale = match find_attr(template, b"timescale", true) {
        Some(raw) => match parse_timescale(raw) {
            Ok(Some(v)) => v,
            Ok(None) => 1.0,
            Err(()) => return ParseOutcome::Fallback,
        },
        None => 1.0,
    };
    let start_number = find_attr(template, b"startNumber", true)
        .and_then(parse_i32_attr)
        .unwrap_or(1);

    let mut ticks = Vec::new();
    if let Some(timeline) = find_segment_timeline(scope) {
        let mut pos = 0usize;
        while let Some(at) = find_ascii_ci(timeline, b"<S", pos) {
            let after = at + 2;
            let word_ok = after >= timeline.len() || !is_jvm_word(timeline[after]);
            if !word_ok {
                pos = at + 1;
                continue;
            }
            let Some(gt_rel) = timeline[after..].iter().position(|&b| b == b'>') else {
                break;
            };
            let body = &timeline[after..after + gt_rel];
            pos = after + gt_rel + 1;
            // `<S>` attributes `d` and `r` are CASE-SENSITIVE in OfflineDash.kt!
            let Some(d) = find_attr(body, b"d", false).and_then(parse_i64_attr) else {
                continue;
            };
            let r = find_attr(body, b"r", false)
                .and_then(parse_i32_attr)
                .unwrap_or(0);
            let count = r.wrapping_add(1);
            if count <= 0 {
                continue;
            }
            let Ok(count_usize) = usize::try_from(count) else {
                return ParseOutcome::Fallback;
            };
            if count_usize > MAX_SEGMENTS.saturating_sub(ticks.len()) {
                return ParseOutcome::Fallback;
            }
            if ticks.try_reserve(count_usize).is_err() {
                return ParseOutcome::Fallback;
            }
            ticks.resize(ticks.len() + count_usize, d);
        }
    }

    if ticks.is_empty() {
        let Some(d) = find_attr(template, b"duration", true)
            .and_then(parse_i64_attr)
            .filter(|&v| v > 0)
        else {
            return ParseOutcome::Refused(ERR_NO_TIMELINE_OR_DURATION);
        };
        // `mediaPresentationDuration` is CASE-SENSITIVE in OfflineDash.kt!
        let Some(total) =
            find_attr(manifest_bytes, b"mediaPresentationDuration", false).and_then(iso_seconds)
        else {
            return ParseOutcome::Refused(ERR_NO_DURATION);
        };
        let count_f = (total / (d as f64 / timescale)).ceil();
        let count = (count_f as i32).max(1);
        let Ok(count_usize) = usize::try_from(count) else {
            return ParseOutcome::Fallback;
        };
        if count_usize > MAX_SEGMENTS || ticks.try_reserve_exact(count_usize).is_err() {
            return ParseOutcome::Fallback;
        }
        ticks.resize(count_usize, d);
    }

    if ticks.is_empty() {
        return ParseOutcome::Refused(ERR_NO_SEGMENTS);
    }

    let mut media = Vec::new();
    let mut seconds = Vec::new();
    if media.try_reserve_exact(ticks.len()).is_err()
        || seconds.try_reserve_exact(ticks.len()).is_err()
    {
        return ParseOutcome::Fallback;
    }
    for (at, &t) in ticks.iter().enumerate() {
        let num = start_number.wrapping_add(at as i32).to_string();
        media.push(media_template.replace("$Number$", &num));
        seconds.push(t as f64 / timescale);
    }
    ParseOutcome::Plan {
        initialization,
        media,
        seconds,
    }
}

/// Formats `x` to 3 decimal places matching JVM `java.util.Formatter` (`%.3f`):
/// `HALF_UP` rounding applied to the shortest round-trip decimal representation
/// (`Double.toString` / Rust `format!("{ax}")`), NOT Rust's half-to-even `{:.3}`.
/// Returns `None` for finite `|x| >= 1e15` so Kotlin handles extreme values.
fn format_half_up_3(x: f64) -> Option<String> {
    if x.is_nan() {
        return Some("NaN".to_string());
    }
    let neg = x.is_sign_negative();
    let ax = x.abs();
    if ax.is_infinite() {
        return Some(if neg { "-Infinity" } else { "Infinity" }.to_string());
    }
    if ax == 0.0 {
        return Some(if neg { "-0.000" } else { "0.000" }.to_string());
    }
    if ax >= 1e15 {
        return None;
    }
    let repr = format!("{ax}");
    // Rust's Display for finite f64 never emits scientific notation.
    if repr.bytes().any(|b| b == b'e' || b == b'E') {
        return None;
    }
    let (int_part, frac_part) = match repr.split_once('.') {
        Some((i, f)) => (i, f.as_bytes()),
        None => (repr.as_str(), &[][..]),
    };
    let mut digits: Vec<u8> = Vec::new();
    let cap = int_part.len().checked_add(4)?;
    digits.try_reserve_exact(cap).ok()?;
    digits.extend_from_slice(int_part.as_bytes());
    for i in 0..3 {
        digits.push(frac_part.get(i).copied().unwrap_or(b'0'));
    }
    let round_up = frac_part.get(3).is_some_and(|&b| b >= b'5');
    if round_up {
        let mut carry = true;
        for d in digits.iter_mut().rev() {
            if !carry {
                break;
            }
            if *d == b'9' {
                *d = b'0';
            } else {
                *d += 1;
                carry = false;
            }
        }
        if carry {
            let mut grown = Vec::new();
            grown.try_reserve_exact(digits.len().checked_add(1)?).ok()?;
            grown.push(b'1');
            grown.extend_from_slice(&digits);
            digits = grown;
        }
    }
    let split_at = digits.len() - 3;
    let mut out = String::new();
    out.try_reserve_exact(digits.len().checked_add(2)?).ok()?;
    if neg {
        out.push('-');
    }
    for &b in &digits[..split_at] {
        out.push(b as char);
    }
    out.push('.');
    for &b in &digits[split_at..] {
        out.push(b as char);
    }
    Some(out)
}

fn build_playlist(seconds: &[f64]) -> Option<Vec<u8>> {
    // Match Kotlin `Iterable<Double>.maxOrNull()`: propagates NaN via IEEE max.
    let max_sec = if seconds.is_empty() {
        0.0
    } else {
        let mut max = seconds[0];
        for &s in &seconds[1..] {
            if max.is_nan() || s.is_nan() {
                max = f64::NAN;
            } else if s > max {
                max = s;
            }
        }
        max
    };
    let target = max_sec.ceil() as i32;

    let mut text = String::new();
    let est = 128usize.checked_add(seconds.len().checked_mul(36)?)?;
    text.try_reserve(est).ok()?;
    text.push_str("#EXTM3U\n#EXT-X-VERSION:7\n#EXT-X-PLAYLIST-TYPE:VOD\n#EXT-X-TARGETDURATION:");
    text.push_str(&target.to_string());
    text.push_str("\n#EXT-X-MAP:URI=\"segment-00000.m4s\"\n");
    for (at, &sec) in seconds.iter().enumerate() {
        let formatted = format_half_up_3(sec)?;
        text.push_str("#EXTINF:");
        text.push_str(&formatted);
        text.push_str(",\nsegment-");
        let idx = at.checked_add(1)?;
        let num = format!("{idx:05}");
        text.push_str(&num);
        text.push_str(".m4s\n");
    }
    text.push_str("#EXT-X-ENDLIST\n");

    let mut out = Vec::new();
    out.try_reserve_exact(1usize.checked_add(text.len())?)
        .ok()?;
    out.push(1);
    out.extend_from_slice(text.as_bytes());
    Some(out)
}

fn encode_plan(initialization: &str, media: &[String], seconds: &[f64]) -> Option<Vec<u8>> {
    let mut total = 1usize
        .checked_add(4)?
        .checked_add(initialization.len())?
        .checked_add(4)?;
    for url in media {
        total = total
            .checked_add(4)?
            .checked_add(url.len())?
            .checked_add(8)?;
    }
    let count_u32 = u32::try_from(media.len()).ok()?;
    let init_len_u32 = u32::try_from(initialization.len()).ok()?;
    let mut out = Vec::new();
    out.try_reserve_exact(total).ok()?;
    out.push(1);
    out.extend_from_slice(&init_len_u32.to_be_bytes());
    out.extend_from_slice(initialization.as_bytes());
    out.extend_from_slice(&count_u32.to_be_bytes());
    for (url, &sec) in media.iter().zip(seconds) {
        let url_len_u32 = u32::try_from(url.len()).ok()?;
        out.extend_from_slice(&url_len_u32.to_be_bytes());
        out.extend_from_slice(url.as_bytes());
        out.extend_from_slice(&sec.to_be_bytes());
    }
    Some(out)
}

fn read_jdoubles(env: &JNIEnv, array: &JDoubleArray) -> Option<Vec<f64>> {
    let len = usize::try_from(env.get_array_length(array).ok()?).ok()?;
    let mut out = Vec::new();
    out.try_reserve_exact(len).ok()?;
    let mut chunk = [0f64; 1024];
    let mut offset = 0usize;
    while offset < len {
        let take = (len - offset).min(chunk.len());
        let start = i32::try_from(offset).ok()?;
        env.get_double_array_region(array, start, &mut chunk[..take])
            .ok()?;
        out.extend_from_slice(&chunk[..take]);
        offset += take;
    }
    Some(out)
}

#[no_mangle]
pub extern "system" fn Java_com_music_nova_download_OfflineDashRust_nativeParse(
    env: JNIEnv,
    _: JObject,
    manifest: JByteArray,
) -> jbyteArray {
    let run = std::panic::catch_unwind(|| -> Option<jbyteArray> {
        let bytes = read_jbytes(&env, &manifest)?;
        let out_bytes = match parse_manifest(&bytes) {
            ParseOutcome::Refused(code) => vec![0u8, code],
            ParseOutcome::Plan {
                initialization,
                media,
                seconds,
            } => encode_plan(&initialization, &media, &seconds)?,
            ParseOutcome::Fallback => return None,
        };
        write_jbytes(&env, &out_bytes)
    });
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

#[no_mangle]
pub extern "system" fn Java_com_music_nova_download_OfflineDashRust_nativePlaylist(
    env: JNIEnv,
    _: JObject,
    seconds: JDoubleArray,
) -> jbyteArray {
    let run = std::panic::catch_unwind(|| -> Option<jbyteArray> {
        let values = read_jdoubles(&env, &seconds)?;
        let out_bytes = build_playlist(&values)?;
        write_jbytes(&env, &out_bytes)
    });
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_up_matches_jvm_formatter_for_shortest_decimal_halves() {
        // JVM `java.util.Formatter` applies HALF_UP to the shortest round-trip
        // decimal digits (`Double.toString` / Rust `format!("{x}")`).
        assert_eq!(format_half_up_3(0.0625).as_deref(), Some("0.063"));
        assert_eq!(format_half_up_3(0.3125).as_deref(), Some("0.313"));
        assert_eq!(format_half_up_3(-0.0625).as_deref(), Some("-0.063"));
        assert_eq!(format_half_up_3(1.0625).as_deref(), Some("1.063"));
        assert_eq!(format_half_up_3(1.0005).as_deref(), Some("1.001"));
        assert_eq!(
            format_half_up_3(1.0004999999999997).as_deref(),
            Some("1.000")
        );
        assert_eq!(format_half_up_3(1.0095).as_deref(), Some("1.010"));
        assert_eq!(format_half_up_3(9.9995).as_deref(), Some("10.000"));
        assert_eq!(format_half_up_3(0.0005).as_deref(), Some("0.001"));
        assert_eq!(format_half_up_3(0.00049).as_deref(), Some("0.000"));
        assert_eq!(format_half_up_3(1.0e-5).as_deref(), Some("0.000"));
        assert_eq!(format_half_up_3(12345.6785).as_deref(), Some("12345.679"));
        assert_eq!(format_half_up_3(-0.0).as_deref(), Some("-0.000"));
        assert_eq!(format_half_up_3(f64::NAN).as_deref(), Some("NaN"));
        assert_eq!(format_half_up_3(f64::INFINITY).as_deref(), Some("Infinity"));
        assert_eq!(format_half_up_3(1e15), None);
    }

    #[test]
    fn unescape_order_and_case_sensitivity_match_kotlin() {
        // `&amp;` MUST be decoded last so `&amp;lt;` becomes `&lt;`, not `<`.
        assert_eq!(unescape_xml("&amp;lt;&lt;&gt;&quot;&apos;"), "&lt;<>\"'");

        // Lowercase `<period>` is NOT multi-period (case-sensitive regex).
        let mpd = concat!(
            r#"<MPD mediaPresentationDuration="PT10S"><Period><period>"#,
            r#"<SegmentTemplate initialization="a&amp;lt;b" media="$Number$.m4s" duration="5" timescale="1"/>"#,
            r#"</Period></MPD>"#,
        );
        match parse_manifest(mpd.as_bytes()) {
            ParseOutcome::Plan {
                initialization,
                media,
                seconds,
            } => {
                assert_eq!(initialization, "a&lt;b");
                assert_eq!(media, vec!["1.m4s", "2.m4s"]);
                assert_eq!(seconds, vec![5.0, 5.0]);
            }
            _ => panic!("expected plan"),
        }

        // Uppercase `D`/`R` inside `<S>` are ignored (case-sensitive!).
        let bad_s = r#"<MPD><Period><SegmentTemplate initialization="i" media="$Number$.m4s"><SegmentTimeline><S D="100"/></SegmentTimeline></SegmentTemplate></Period></MPD>"#;
        assert!(matches!(
            parse_manifest(bad_s.as_bytes()),
            ParseOutcome::Refused(ERR_NO_TIMELINE_OR_DURATION)
        ));

        // Lowercase `pt10s` fails isoSeconds (case-sensitive!).
        let bad_pt = r#"<MPD mediaPresentationDuration="pt10s"><Period><SegmentTemplate initialization="i" media="$Number$.m4s" duration="5"/></Period></MPD>"#;
        assert!(matches!(
            parse_manifest(bad_pt.as_bytes()),
            ParseOutcome::Refused(ERR_NO_DURATION)
        ));
    }

    #[test]
    fn negative_r_wrap_and_hostile_r_guard() {
        let neg_r = r#"<MPD mediaPresentationDuration="PT4S"><Period><SegmentTemplate initialization="i" media="$Number$.m4s" duration="2"><SegmentTimeline><S d="2" r="-1"/></SegmentTimeline></SegmentTemplate></Period></MPD>"#;
        match parse_manifest(neg_r.as_bytes()) {
            ParseOutcome::Plan { media, .. } => assert_eq!(media.len(), 2), // fell back to duration
            _ => panic!("expected fallback to duration"),
        }
        let wrap_r = r#"<MPD mediaPresentationDuration="PT4S"><Period><SegmentTemplate initialization="i" media="$Number$.m4s" duration="2"><SegmentTimeline><S d="2" r="2147483647"/></SegmentTimeline></SegmentTemplate></Period></MPD>"#;
        match parse_manifest(wrap_r.as_bytes()) {
            ParseOutcome::Plan { media, .. } => assert_eq!(media.len(), 2),
            _ => panic!("expected wrap to 0 repeats"),
        }
        let huge_r = r#"<MPD><Period><SegmentTemplate initialization="i" media="$Number$.m4s"><SegmentTimeline><S d="2" r="5000000"/></SegmentTimeline></SegmentTemplate></Period></MPD>"#;
        assert!(matches!(
            parse_manifest(huge_r.as_bytes()),
            ParseOutcome::Fallback
        ));
    }
}
