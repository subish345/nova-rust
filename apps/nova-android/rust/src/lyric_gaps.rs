//! Instrumental gap marker placement for synced lyrics. Uses wrapping i64
//! subtraction to match Kotlin `next.timeMs - line.endMs` semantics.
use jni::objects::{JLongArray, JObject};
use jni::sys::{jlong, jlongArray};
use jni::JNIEnv;

/// `records` holds flat triples `[time_ms, end_ms, has_known_end (0|1), ...]`.
/// Returns flat pairs `[insert_after_index (-1 for intro), gap_time_ms, ...]`.
fn gaps(records: &[i64], min_gap_ms: i64) -> Option<Vec<i64>> {
    let (rows, tail) = records.as_chunks::<3>();
    if !tail.is_empty() {
        return None;
    }
    for &[_, _, known] in rows {
        if known & !1 != 0 {
            return None;
        }
    }
    let mut out = Vec::new();
    if let Some(&[first_time, _, _]) = rows.first() {
        if first_time >= min_gap_ms {
            out.try_reserve(2).ok()?;
            out.push(-1);
            out.push(0);
        }
    }
    for i in 0..rows.len() {
        let &[time_ms, end_ms, known] = rows.get(i)?;
        let Some(&[next_time_ms, _, _]) = rows.get(i + 1) else {
            break;
        };
        if known == 0 {
            continue;
        }
        let silence = next_time_ms.wrapping_sub(end_ms);
        if silence >= min_gap_ms && end_ms > time_ms {
            out.try_reserve(2).ok()?;
            out.push(i64::try_from(i).ok()?);
            out.push(end_ms);
        }
    }
    Some(out)
}

#[no_mangle]
pub extern "system" fn Java_com_music_nova_data_lyrics_LyricGapsRust_nativeGaps(
    env: JNIEnv,
    _: JObject,
    records: JLongArray,
    min_gap_ms: jlong,
) -> jlongArray {
    let run = std::panic::catch_unwind(|| -> Option<jlongArray> {
        let len = usize::try_from(env.get_array_length(&records).ok()?).ok()?;
        if len % 3 != 0 {
            return None;
        }
        let mut input = Vec::new();
        input.try_reserve_exact(len).ok()?;
        input.resize(len, 0i64);
        env.get_long_array_region(&records, 0, &mut input).ok()?;
        let result = gaps(&input, min_gap_ms)?;
        let out_len = i32::try_from(result.len()).ok()?;
        let out = env.new_long_array(out_len).ok()?;
        env.set_long_array_region(&out, 0, &result).ok()?;
        Some(out.into_raw())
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
    fn empty_and_intro_boundaries() {
        assert_eq!(gaps(&[], 4_000).unwrap(), Vec::<i64>::new());
        assert_eq!(gaps(&[3_999, 3_999, 0], 4_000).unwrap(), Vec::<i64>::new());
        assert_eq!(gaps(&[4_000, 4_000, 0], 4_000).unwrap(), [-1, 0]);
    }

    #[test]
    fn mid_song_gap_rules_and_wrapping() {
        let rows = [
            // 0: known end > time, silence 4000 -> gap at (0, 2000)
            1_000, 2_000, 1, // 1: unknown end -> skipped even though silence is large
            6_000, 7_000, 0, // 2: end == time -> skipped
            20_000, 20_000, 1, // 3: end < time -> skipped
            30_000, 29_000, 1, // 4: silence 3999 -> skipped
            40_000, 41_000, 1, // 5: trailing line -> never inserts a gap after it
            44_999, 46_000, 1,
        ];
        assert_eq!(gaps(&rows, 4_000).unwrap(), [0, 2_000]);

        // Wrapping: next_time_ms (i64::MIN) - end_ms (10) wraps positive (i64::MAX - 9).
        let wrap = [0, 10, 1, i64::MIN, i64::MIN, 0];
        assert_eq!(gaps(&wrap, 4_000).unwrap(), [0, 10]);
    }

    #[test]
    fn invalid_inputs_return_none() {
        assert!(gaps(&[0, 1], 4_000).is_none());
        assert!(gaps(&[0, 1, 2], 4_000).is_none());
        assert!(gaps(&[0, 1, -1], 4_000).is_none());
    }
}
