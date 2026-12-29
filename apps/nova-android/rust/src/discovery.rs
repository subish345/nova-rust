//! On-device Daily Discovery. IDs, lyrics, and titles never enter these routines.
use jni::{
    objects::{JDoubleArray, JLongArray, JObject},
    sys::{jdoubleArray, jint, jlong, jlongArray},
    JNIEnv,
};
use std::ptr;

// Return [kind, value] to the JVM. Use wrapping arithmetic for Kotlin Long
// parity with future or malformed timestamps, including in Rust debug builds.
fn refresh(now: i64, start: i64, timestamps: &[i64], limit: i32, cooldown: i64) -> [i64; 2] {
    if limit <= 0 {
        return [2, 0];
    }
    let mut today = 0;
    let mut latest = i64::MIN;
    for &time in timestamps {
        if time >= start {
            today += 1;
            if today >= limit {
                return [2, 0];
            }
            latest = latest.max(time);
        }
    }
    let elapsed = now.wrapping_sub(latest);
    if today > 0 && elapsed < cooldown {
        let remaining = cooldown.wrapping_sub(elapsed).max(1_000);
        return [1, remaining.wrapping_add(999) / 1_000];
    }
    [0, i64::from(limit - today)]
}

fn prune(timestamps: &[i64], cutoff: i64) -> Option<Vec<i64>> {
    // Preserve input order and duplicates, even for a clock that moved backwards.
    let mut kept = Vec::new();
    kept.try_reserve_exact(12).ok()?;
    for &t in timestamps.iter().rev() {
        if t >= cutoff {
            kept.push(t);
            if kept.len() == 12 {
                break;
            }
        }
    }
    kept.reverse();
    Some(kept)
}

fn listening_pattern(hours: &[i64]) -> i32 {
    if hours.len() < 24 {
        return 0;
    }
    let total = hours.iter().copied().fold(0_i64, i64::wrapping_add);
    if total <= 0 {
        return 0;
    }
    let mut buckets = [0_i64; 4];
    for (hour, &count) in hours.iter().take(24).enumerate() {
        let bucket = match hour {
            5..=11 => 0,
            12..=16 => 1,
            17..=21 => 2,
            _ => 3,
        };
        buckets[bucket] = buckets[bucket].wrapping_add(count);
    }
    // The first bucket wins ties, matching the original stable descending sort.
    let mut best = 0;
    for i in 1..buckets.len() {
        if buckets[i] > buckets[best] {
            best = i;
        }
    }
    if buckets[best] as f64 / total as f64 >= 0.34 {
        best as i32 + 1
    } else {
        5
    }
}

fn acoustics(records: &[f64]) -> Option<[f64; 2]> {
    let (mut bpm_sum, mut bpm_weight) = (0.0, 0.0);
    let (mut energy_sum, mut energy_weight) = (0.0, 0.0);
    for triple in records.as_chunks::<3>().0 {
        let (bpm, mean) = (triple[0], triple[1]);
        let weight = if triple[2] == 1.0 { 2.5 } else { 1.0 };
        if (40.0..=240.0).contains(&bpm) {
            bpm_sum += bpm * weight;
            bpm_weight += weight;
        }
        // Energy is independent of the BPM range, including for usable
        // recordings whose tempo is outside the accepted range.
        if mean > 0.0 && mean.is_finite() {
            energy_sum += mean.min(1.0) * weight;
            energy_weight += weight;
        }
    }
    if bpm_weight == 0.0 {
        return None;
    }
    let bpm = (bpm_sum / bpm_weight * 10.0).trunc() / 10.0;
    let energy = if energy_weight > 0.0 {
        (energy_sum / energy_weight * 100.0).trunc() / 100.0
    } else {
        0.5
    };
    Some([bpm, energy])
}

fn read_longs(env: &JNIEnv, input: &JLongArray) -> Option<Vec<i64>> {
    let size = usize::try_from(env.get_array_length(input).ok()?).ok()?;
    let mut values = Vec::new();
    values.try_reserve_exact(size).ok()?;
    values.resize(size, 0);
    env.get_long_array_region(input, 0, &mut values).ok()?;
    Some(values)
}

fn write_longs(env: &JNIEnv, values: &[i64]) -> Option<jlongArray> {
    let len = i32::try_from(values.len()).ok()?;
    let array = env.new_long_array(len).ok()?;
    env.set_long_array_region(&array, 0, values).ok()?;
    Some(array.into_raw())
}

#[no_mangle]
pub extern "system" fn Java_com_music_nova_data_DiscoveryRust_nativeRefresh(
    env: JNIEnv,
    _: JObject,
    now: jlong,
    start: jlong,
    times: JLongArray,
    limit: jint,
    cooldown: jlong,
) -> jlongArray {
    let run = std::panic::catch_unwind(|| -> Option<jlongArray> {
        let values = read_longs(&env, &times)?;
        write_longs(&env, &refresh(now, start, &values, limit, cooldown))
    });
    match run {
        Ok(Some(array)) => array,
        Ok(None) | Err(_) => {
            if env.exception_check().unwrap_or(false) {
                let _ = env.exception_clear();
            }
            ptr::null_mut()
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_music_nova_data_DiscoveryRust_nativePrune(
    env: JNIEnv,
    _: JObject,
    times: JLongArray,
    cutoff: jlong,
) -> jlongArray {
    let run = std::panic::catch_unwind(|| -> Option<jlongArray> {
        let values = read_longs(&env, &times)?;
        let kept = prune(&values, cutoff)?;
        write_longs(&env, &kept)
    });
    match run {
        Ok(Some(array)) => array,
        Ok(None) | Err(_) => {
            if env.exception_check().unwrap_or(false) {
                let _ = env.exception_clear();
            }
            ptr::null_mut()
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_music_nova_data_DiscoveryRust_nativeListeningPattern(
    env: JNIEnv,
    _: JObject,
    hours: JLongArray,
) -> jint {
    let run = std::panic::catch_unwind(|| -> Option<jint> {
        let values = read_longs(&env, &hours)?;
        Some(listening_pattern(&values))
    });
    match run {
        Ok(Some(value)) => value,
        Ok(None) | Err(_) => {
            if env.exception_check().unwrap_or(false) {
                let _ = env.exception_clear();
            }
            -1
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_com_music_nova_data_DiscoveryRust_nativeAcoustics(
    env: JNIEnv,
    _: JObject,
    records: JDoubleArray,
) -> jdoubleArray {
    let run = std::panic::catch_unwind(|| -> Option<jdoubleArray> {
        let len = usize::try_from(env.get_array_length(&records).ok()?).ok()?;
        if len % 3 != 0 {
            return None;
        }
        let mut values = Vec::new();
        values.try_reserve_exact(len).ok()?;
        values.resize(len, 0.0);
        env.get_double_array_region(&records, 0, &mut values).ok()?;
        let summary = acoustics(&values);
        let output = summary.as_ref().map_or(&[][..], |pair| pair.as_slice());
        let out_len = i32::try_from(output.len()).ok()?;
        let array = env.new_double_array(out_len).ok()?;
        env.set_double_array_region(&array, 0, output).ok()?;
        Some(array.into_raw())
    });
    match run {
        Ok(Some(array)) => array,
        Ok(None) | Err(_) => {
            if env.exception_check().unwrap_or(false) {
                let _ = env.exception_clear();
            }
            ptr::null_mut()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refresh_boundaries_and_cap() {
        assert_eq!(refresh(100_000, 0, &[40_001, 1], 3, 60_000), [1, 1]);
        assert_eq!(refresh(100_000, 0, &[40_000, 1], 3, 60_000), [0, 1]);
        assert_eq!(refresh(100_000, 0, &[0, 1, 99_999], 3, 60_000), [2, 0]);
        assert_eq!(refresh(0, 0, &[1], 3, 60_000), [1, 61]);
        for limit in [0, -1, i32::MIN] {
            assert_eq!(refresh(100_000, 50_000, &[], limit, 60_000), [2, 0]);
            assert_eq!(refresh(100_000, 50_000, &[10_000], limit, 60_000), [2, 0]);
            assert_eq!(refresh(100_000, 50_000, &[60_000], limit, 60_000), [2, 0]);
        }
    }

    #[test]
    fn retain_last_twelve_in_input_order() {
        let times: Vec<_> = (0..20).rev().collect();
        assert_eq!(prune(&times, 3).unwrap(), times[5..17]);
    }

    #[test]
    fn stable_ties_and_missing_hours() {
        let mut hours = [0; 24];
        assert_eq!(listening_pattern(&hours), 0);
        hours[23] = 4;
        hours[5] = 4;
        assert_eq!(listening_pattern(&hours), 1);
        assert_eq!(listening_pattern(&hours[..23]), 0);
        assert_eq!(listening_pattern(&[1; 24]), 5);
    }

    #[test]
    fn independent_energy_and_tempo_weighting() {
        assert_eq!(acoustics(&[20.0, 0.8, 1.0]), None);
        assert_eq!(acoustics(&[40.0, f64::NAN, 0.0]), Some([40.0, 0.5]));
        assert_eq!(
            acoustics(&[120.0, 0.8, 1.0, 85.0, 0.2, 0.0]),
            Some([110.0, 0.62])
        );
        assert_eq!(
            acoustics(&[240.0, 0.0, 0.0, 250.0, 1.5, 1.0]),
            Some([240.0, 1.0])
        );
    }
}
