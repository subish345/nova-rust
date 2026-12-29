//! Minimum-move playlist reordering via longest strictly increasing
//! subsequence over canonical `0..n` indices. No track IDs cross JNI.
use jni::objects::{JIntArray, JObject};
use jni::sys::jintArray;
use jni::JNIEnv;

/// Returns indices into `mapped_target` that are outside the chosen LIS,
/// ordered strictly descending so each move places its entry before a
/// successor that is already in place. Returns `None` if `mapped_target` is
/// not a permutation of `0..mapped_target.len()`.
fn moves(mapped_target: &[i32]) -> Option<Vec<i32>> {
    let n = mapped_target.len();
    if n == 0 {
        return Some(Vec::new());
    }
    let mut seen = Vec::new();
    seen.try_reserve_exact(n).ok()?;
    seen.resize(n, false);
    for &raw in mapped_target {
        let value = usize::try_from(raw).ok()?;
        let slot = seen.get_mut(value)?;
        if *slot {
            return None;
        }
        *slot = true;
    }

    let mut tails = Vec::new();
    tails.try_reserve_exact(n).ok()?;
    tails.resize(n, 0usize);
    let mut previous = Vec::new();
    previous.try_reserve_exact(n).ok()?;
    previous.resize(n, None::<usize>);
    let mut length = 0usize;

    for i in 0..n {
        let current = *mapped_target.get(i)?;
        let mut low = 0usize;
        let mut high = length;
        while low < high {
            let mid = low + (high - low) / 2;
            let tail_idx = *tails.get(mid)?;
            // Strict `<` matches PlaylistOrder.kt's patience-sorting tie-breaking.
            if *mapped_target.get(tail_idx)? < current {
                low = mid + 1;
            } else {
                high = mid;
            }
        }
        if low > 0 {
            *previous.get_mut(i)? = Some(*tails.get(low - 1)?);
        }
        *tails.get_mut(low)? = i;
        if low == length {
            length += 1;
        }
    }

    let mut stay = Vec::new();
    stay.try_reserve_exact(n).ok()?;
    stay.resize(n, false);
    if length > 0 {
        let mut cursor = Some(*tails.get(length - 1)?);
        while let Some(index) = cursor {
            *stay.get_mut(index)? = true;
            cursor = *previous.get(index)?;
        }
    }

    let mut out = Vec::new();
    out.try_reserve_exact(n.saturating_sub(length)).ok()?;
    for i in (0..n).rev() {
        if !*stay.get(i)? {
            out.push(i32::try_from(i).ok()?);
        }
    }
    Some(out)
}

#[no_mangle]
pub extern "system" fn Java_com_music_nova_data_model_PlaylistOrderRust_nativeMoves(
    env: JNIEnv,
    _: JObject,
    mapped_target: JIntArray,
) -> jintArray {
    let run = std::panic::catch_unwind(|| -> Option<jintArray> {
        let len = usize::try_from(env.get_array_length(&mapped_target).ok()?).ok()?;
        let mut input = Vec::new();
        input.try_reserve_exact(len).ok()?;
        input.resize(len, 0i32);
        env.get_int_array_region(&mapped_target, 0, &mut input)
            .ok()?;
        let result = moves(&input)?;
        let out_len = i32::try_from(result.len()).ok()?;
        let out = env.new_int_array(out_len).ok()?;
        env.set_int_array_region(&out, 0, &result).ok()?;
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
    fn empty_identity_and_single_moves() {
        assert_eq!(moves(&[]).unwrap(), Vec::<i32>::new());
        assert_eq!(moves(&[0, 1, 2, 3]).unwrap(), Vec::<i32>::new());
        assert_eq!(moves(&[3, 0, 1, 2]).unwrap(), [0]);
        assert_eq!(moves(&[1, 2, 3, 0]).unwrap(), [3]);
        assert_eq!(moves(&[4, 3, 2, 1, 0]).unwrap(), [3, 2, 1, 0]);
    }

    #[test]
    fn lis_tie_breaking_matches_kotlin() {
        // [2, 0, 3, 1]: tails end at indices [1, 3] (values 0, 1), so indices 0 and 2 move
        // in reverse order -> [2, 0].
        assert_eq!(moves(&[2, 0, 3, 1]).unwrap(), [2, 0]);
        assert_eq!(moves(&[1, 0, 3, 2]).unwrap(), [2, 0]);
    }

    #[test]
    fn invalid_permutations_return_none() {
        assert!(moves(&[0, 0]).is_none());
        assert!(moves(&[0, 2]).is_none());
        assert!(moves(&[-1, 0]).is_none());
        assert!(moves(&[1, 2]).is_none());
    }
}
