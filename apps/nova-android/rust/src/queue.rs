//! Seed-compatible queue permutations for Nova. The active queue and its
//! repeat/continuation snapshots store Kotlin Random(Long) seeds, so a
//! different generator would silently change the order after restoring one.

use jni::objects::JObject;
use jni::sys::{jint, jintArray, jlong};
use jni::JNIEnv;

/// Marsaglia's XORWOW with the seeding, warmup and range selection used by
/// Kotlin's seeded shuffle. Keep the sequence pinned by the parity tests.
struct ShuffleRandom {
    state: [u32; 5],
    counter: u32,
}

impl ShuffleRandom {
    fn new(seed: i64) -> Self {
        let low = seed as u32;
        let high = (seed >> 32) as u32;
        let mut rng = Self {
            state: [low, high, 0, 0, !low],
            counter: (low << 10) ^ (high >> 4),
        };
        for _ in 0..64 {
            rng.draw();
        }
        rng
    }

    fn draw(&mut self) -> u32 {
        let [a, b, c, d, e] = self.state;
        let t = a ^ (a >> 2);
        let next = t ^ (t << 1) ^ e ^ (e << 4);
        self.state = [b, c, d, e, next];
        self.counter = self.counter.wrapping_add(362_437);
        next.wrapping_add(self.counter)
    }

    /// Fisher-Yates requests bounds between 2 and Int.MAX_VALUE inclusive.
    fn index(&mut self, bound: u32) -> usize {
        if bound.is_power_of_two() {
            return (self.draw() >> (32 - bound.trailing_zeros())) as usize;
        }
        // Use only complete buckets of the 31-bit sample space.
        let limit = (1u32 << 31) / bound * bound;
        loop {
            let sample = self.draw() >> 1;
            if sample < limit {
                return (sample % bound) as usize;
            }
        }
    }
}

/// Only the new range crosses JNI, even when a long playlist grows by one row.
/// A start pins the selected song, while a repeat avoids playing the last
/// track of the previous cycle immediately again.
fn shuffle_order(
    seed: i64,
    first: i32,
    end: i32,
    anchor: i32,
    previous_final: i32,
) -> Option<Vec<i32>> {
    let range = first..end;
    if first < 0
        || first > end
        || (anchor != -1 && !range.contains(&anchor))
        || (previous_final != -1 && !range.contains(&previous_final))
        || (anchor != -1 && previous_final != -1)
    {
        return None;
    }
    let mut order = Vec::new();
    order.try_reserve_exact((end - first) as usize).ok()?;
    if anchor != -1 {
        order.push(anchor);
    }
    let pinned = order.len();
    order.extend(range.filter(|&index| index != anchor));
    let movable = &mut order[pinned..];
    if movable.len() > 1 {
        let mut rng = ShuffleRandom::new(seed);
        for i in (1..movable.len()).rev() {
            movable.swap(i, rng.index((i + 1) as u32));
        }
    }
    // Each canonical index occurs once, so index 1 is always different.
    if order.len() > 1 && order[0] == previous_final {
        order.swap(0, 1);
    }
    Some(order)
}

#[no_mangle]
pub extern "system" fn Java_com_music_nova_playback_QueueRust_nativeOrder(
    env: JNIEnv,
    _receiver: JObject,
    seed: jlong,
    first: jint,
    end: jint,
    anchor: jint,
    previous_final: jint,
) -> jintArray {
    let Some(order) = shuffle_order(seed, first, end, anchor, previous_final) else {
        return std::ptr::null_mut();
    };
    let Ok(result) = env.new_int_array(order.len() as jint) else {
        return std::ptr::null_mut();
    };
    if env.set_int_array_region(&result, 0, &order).is_err() {
        return std::ptr::null_mut();
    }
    result.into_raw()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nova_seed_fixtures() {
        assert_eq!(
            shuffle_order(1234, 0, 10, 7, -1).unwrap(),
            [7, 0, 2, 6, 9, 8, 3, 4, 5, 1]
        );
        assert_eq!(
            shuffle_order(i64::MIN, 0, 10, -1, -1).unwrap(),
            [1, 6, 7, 3, 4, 2, 8, 9, 5, 0]
        );
        assert_eq!(
            shuffle_order(i64::MIN, 0, 10, -1, 1).unwrap(),
            [6, 1, 7, 3, 4, 2, 8, 9, 5, 0]
        );
        assert_eq!(
            shuffle_order(-1, 8, 14, -1, -1).unwrap(),
            [11, 13, 9, 10, 12, 8]
        );
    }

    #[test]
    fn short_ranges_and_invalid_arguments() {
        assert!(shuffle_order(42, 0, 0, -1, -1).unwrap().is_empty());
        assert_eq!(shuffle_order(42, 0, 1, 0, -1).unwrap(), [0]);
        assert_eq!(shuffle_order(42, 0, 1, -1, 0).unwrap(), [0]);
        assert!(shuffle_order(42, 3, 1, -1, -1).is_none());
        assert!(shuffle_order(42, 0, 1, 1, -1).is_none());
        assert!(shuffle_order(42, 0, 2, 0, 1).is_none());
    }
}
