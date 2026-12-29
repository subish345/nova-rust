//! Segment-map position projection between a music video and its catalogue
//! audio counterpart. Uses wrapping i64 arithmetic to match Kotlin Long parity.
use jni::objects::{JLongArray, JObject};
use jni::sys::{jlong, jlongArray};
use jni::JNIEnv;

/// `records` holds flat triples `[from_start_ms, to_start_ms, duration_ms, ...]`.
fn map_position(records: &[i64], position_ms: i64) -> Option<i64> {
    let (rows, tail) = records.as_chunks::<3>();
    if rows.is_empty() || !tail.is_empty() {
        return None;
    }
    let mut segments = Vec::new();
    segments.try_reserve_exact(rows.len()).ok()?;
    segments.extend_from_slice(rows);
    // Stable sort matches Kotlin `sortedBy { it.fromStartMs }`.
    segments.sort_by_key(|seg| seg[0]);

    for &[from_start, to_start, duration] in &segments {
        if position_ms < from_start {
            return Some(to_start);
        }
        let into = position_ms.wrapping_sub(from_start);
        if into < duration {
            return Some(to_start.wrapping_add(into));
        }
    }
    let &[_, to_start, duration] = segments.last()?;
    Some(to_start.wrapping_add(duration))
}

#[no_mangle]
pub extern "system" fn Java_com_music_nova_data_model_VersionMapRust_nativeMap(
    env: JNIEnv,
    _: JObject,
    records: JLongArray,
    position_ms: jlong,
) -> jlongArray {
    let run = std::panic::catch_unwind(|| -> Option<jlongArray> {
        let len = usize::try_from(env.get_array_length(&records).ok()?).ok()?;
        if len == 0 || len % 3 != 0 {
            return None;
        }
        let mut input = Vec::new();
        input.try_reserve_exact(len).ok()?;
        input.resize(len, 0i64);
        env.get_long_array_region(&records, 0, &mut input).ok()?;
        let mapped = map_position(&input, position_ms)?;
        let out = env.new_long_array(1).ok()?;
        env.set_long_array_region(&out, 0, &[mapped]).ok()?;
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
    fn maps_intro_inside_gap_and_outro_with_unsorted_segments() {
        let segs = [90_000, 60_000, 60_000, 10_000, 0, 60_000];
        assert_eq!(map_position(&segs, 3_000), Some(0));
        assert_eq!(map_position(&segs, 10_000), Some(0));
        assert_eq!(map_position(&segs, 60_000), Some(50_000));
        assert_eq!(map_position(&segs, 70_000), Some(60_000));
        assert_eq!(map_position(&segs, 80_000), Some(60_000));
        assert_eq!(map_position(&segs, 90_000), Some(60_000));
        assert_eq!(map_position(&segs, 120_000), Some(90_000));
        assert_eq!(map_position(&segs, 150_000), Some(120_000));
        assert_eq!(map_position(&segs, 200_000), Some(120_000));
    }

    #[test]
    fn stable_ties_and_wrapping_boundaries() {
        // Equal from_start preserves input order.
        let tied = [100, 10, 50, 100, 999, 50];
        assert_eq!(map_position(&tied, 100), Some(10));
        assert_eq!(map_position(&tied, 50), Some(10));
        assert_eq!(map_position(&tied, 160), Some(1_049));

        // Wrapping subtraction/addition matches Kotlin Long:
        // i64::MAX - i64::MIN wraps to -1 (< 10), so it returns i64::MAX + (-1).
        let wrap = [i64::MIN, i64::MAX, 10];
        assert_eq!(map_position(&wrap, i64::MAX), Some(i64::MAX - 1));
        assert_eq!(
            map_position(&wrap, i64::MIN + 5),
            Some(i64::MIN.wrapping_add(4))
        );
        // Past the segment (into = 10 >= 10) falls through to to_start + duration (wrapping).
        assert_eq!(
            map_position(&wrap, i64::MIN + 10),
            Some(i64::MAX.wrapping_add(10))
        );

        let neg_dur = [0, 50, -5];
        assert_eq!(map_position(&neg_dur, 0), Some(45));
    }

    #[test]
    fn rejects_empty_and_truncated_inputs() {
        assert_eq!(map_position(&[], 0), None);
        assert_eq!(map_position(&[0, 1], 0), None);
        assert_eq!(map_position(&[0, 1, 2, 3], 0), None);
    }
}
