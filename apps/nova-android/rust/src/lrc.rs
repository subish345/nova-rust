//! Timed line staging. Return UTF-16 source offsets, never a separate string
//! across JNI for each word. The platform retains its provider-specific runs.
use crate::lyrics::blank;
use jni::objects::{JCharArray, JObject};
use jni::sys::jintArray;
use jni::JNIEnv;

fn number(digits: &[u16], min: usize, max: usize) -> Option<i32> {
    if !(min..=max).contains(&digits.len()) {
        return None;
    }
    digits.iter().try_fold(0, |n, &unit| {
        let digit = unit.checked_sub(48)?;
        (digit < 10).then_some(n * 10 + i32::from(digit))
    })
}

// LRC allows an optional hour and either a dot or a colon before fractions.
// Try the hours form first, just like the existing parser's greedy group.
fn parse_clock(units: &[u16]) -> Option<i32> {
    let colon = units.iter().position(|&c| c == 58)?;
    let minutes = number(&units[..colon], 1, 3)?;
    let tail = &units[colon + 1..];
    let seconds = number(tail.get(..2)?, 2, 2)?;
    let fraction = match &tail[2..] {
        [] => 0,
        [46 | 58, rest @ ..] => number(rest, 1, 3)? * [0, 100, 10, 1][rest.len()],
        _ => return None,
    };
    Some(60_000 * minutes + 1_000 * seconds + fraction)
}

fn timestamp(units: &[u16]) -> Option<i32> {
    if let Some(colon @ 1..=2) = units.iter().position(|&c| c == 58) {
        if let Some(rest) = parse_clock(&units[colon + 1..]) {
            return Some(number(&units[..colon], 1, 2)? * 3_600_000 + rest);
        }
    }
    parse_clock(units)
}

fn row_offsets(offset: usize, body: usize, line_len: usize) -> Option<[i32; 2]> {
    let body_off = i32::try_from(offset.checked_add(body)?).ok()?;
    let end_off = i32::try_from(offset.checked_add(line_len)?).ok()?;
    Some([body_off, end_off])
}

fn stamps(text: &[u16]) -> Option<Vec<[i32; 3]>> {
    let mut output = Vec::new();
    let mut offset = 0usize;
    for line in text.split(|&unit| matches!(unit, 10 | 13)) {
        let first = output.len();
        let mut body = 0usize;
        for (pos, &unit) in line.iter().enumerate() {
            if unit != 91 {
                continue;
            }
            if output.len() > first && !line[body..pos].iter().all(blank) {
                break;
            }
            let tail = &line[pos + 1..];
            // Bound the scan even on a long line full of unmatched opening brackets.
            let Some(end) = tail.iter().take(14).position(|&u| u == 93) else {
                continue;
            };
            if let Some(ms) = timestamp(&tail[..end]) {
                body = pos + 2 + end;
                output.try_reserve(1).ok()?;
                output.push([ms, 0, 0]);
            }
        }
        if output.len() > first {
            let [body_off, end_off] = row_offsets(offset, body, line.len())?;
            for row in &mut output[first..] {
                row[1] = body_off;
                row[2] = end_off;
            }
        }
        offset = offset.checked_add(line.len())?.checked_add(1)?;
    }
    output.sort_by_key(|row| row[0]);
    Some(output)
}

#[no_mangle]
pub extern "system" fn Java_com_music_nova_data_lyrics_LrcLib_nativeStage(
    env: JNIEnv,
    _receiver: JObject,
    input: JCharArray,
) -> jintArray {
    let run = std::panic::catch_unwind(|| -> Option<jintArray> {
        let len = usize::try_from(env.get_array_length(&input).ok()?).ok()?;
        let mut text = Vec::new();
        text.try_reserve_exact(len).ok()?;
        text.resize(len, 0u16);
        env.get_char_array_region(&input, 0, &mut text).ok()?;
        let rows = stamps(&text)?;
        let values = rows.as_flattened();
        let out_len = i32::try_from(values.len()).ok()?;
        let array = env.new_int_array(out_len).ok()?;
        env.set_int_array_region(&array, 0, values).ok()?;
        Some(array.into_raw())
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
    fn hours_fractions_and_ambiguous_colons() {
        let ms = |s: &str| timestamp(&s.encode_utf16().collect::<Vec<_>>());
        assert_eq!(ms("1:02.3"), Some(62_300));
        assert_eq!(ms("00:01:02"), Some(62_000));
        assert_eq!(ms("00:01:012"), Some(1_012));
        assert_eq!(ms("01:234:56.789"), Some(17_696_789));
        assert_eq!(ms("01:7"), None);
        assert_eq!(ms("1:02.1234"), None);
    }

    #[test]
    fn compressed_chorus_and_embedded_brackets() {
        let text: Vec<_> = "[0:02] [0:01]🌙[0:03]\r\n[0:00]!".encode_utf16().collect();
        assert_eq!(
            stamps(&text).unwrap(),
            [[0, 29, 30], [1000, 13, 21], [2000, 13, 21]]
        );
    }

    #[test]
    fn row_offsets_reject_i32_and_usize_overflow() {
        let max = i32::MAX as usize;
        assert_eq!(row_offsets(max, 0, 0), Some([i32::MAX, i32::MAX]));
        assert_eq!(row_offsets(max, 1, 1), None);
        assert_eq!(row_offsets(max, 0, 1), None);
        assert_eq!(row_offsets(usize::MAX, 1, 1), None);
    }
}
