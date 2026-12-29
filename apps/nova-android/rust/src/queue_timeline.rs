//! Three-tier queue timeline index planners (`USER_QUEUE=0`, `CONTEXT=1`, `AUTOPLAY=2`).
//! Ported from `shared/src/jvmSharedMain/kotlin/com/music/nova/playback/QueueTimeline.kt`.
//!
//! All JNI outputs carry a non-null 1-int status prefix (`[0]` for OOB jump / `[1, ...]`)
//! so `nova.rust.mode=required` proves native execution even on empty or rejected calls.

use crate::syllable_runs::read_jints;
use jni::objects::{JIntArray, JObject};
use jni::sys::{jboolean, jint, jintArray};
use jni::JNIEnv;

const TIER_USER_QUEUE: i32 = 0;
const TIER_CONTEXT: i32 = 1;
const TIER_AUTOPLAY: i32 = 2;

fn valid_tiers(tiers: &[i32]) -> bool {
    tiers
        .iter()
        .all(|&t| matches!(t, TIER_USER_QUEUE | TIER_CONTEXT | TIER_AUTOPLAY))
}

/// Shared 8 KiB chunked writer for `jintArray` (`2048 * 4 = 8192` bytes) with exception clearing.
pub(crate) fn finish_ints(env: &JNIEnv, run: std::thread::Result<Option<Vec<i32>>>) -> jintArray {
    let produced = match run {
        Ok(Some(values)) => i32::try_from(values.len()).ok().and_then(|len| {
            let out = env.new_int_array(len).ok()?;
            let mut offset = 0usize;
            for chunk in values.chunks(2048) {
                let start = i32::try_from(offset).ok()?;
                env.set_int_array_region(&out, start, chunk).ok()?;
                offset += chunk.len();
            }
            Some(out.into_raw())
        }),
        Ok(None) | Err(_) => None,
    };
    match produced {
        Some(ptr) => ptr,
        None => {
            if env.exception_check().unwrap_or(false) {
                let _ = env.exception_clear();
            }
            std::ptr::null_mut()
        }
    }
}

fn find_user_queue_insertion_index(
    tiers: &[i32],
    current_index: i32,
    is_next: bool,
) -> Option<i32> {
    if !valid_tiers(tiers) {
        return None;
    }
    if tiers.is_empty() {
        return Some(0);
    }
    let len_i32 = i32::try_from(tiers.len()).ok()?;
    let start = current_index.wrapping_add(1).clamp(0, len_i32);
    if is_next {
        return Some(start);
    }
    let start_usize = usize::try_from(start).ok()?;
    for (offset, &tier) in tiers.get(start_usize..)?.iter().enumerate() {
        if tier != TIER_USER_QUEUE {
            return i32::try_from(start_usize.checked_add(offset)?).ok();
        }
    }
    Some(len_i32)
}

fn compute_jump_order(tiers: &[i32], current_index: i32, target_index: i32) -> Option<Vec<i32>> {
    if !valid_tiers(tiers) {
        return None;
    }
    let len_i32 = i32::try_from(tiers.len()).ok()?;
    if current_index < 0 || current_index >= len_i32 || target_index < 0 || target_index >= len_i32
    {
        return Some(vec![0]);
    }
    let cur = usize::try_from(current_index).ok()?;
    let tgt = usize::try_from(target_index).ok()?;
    if target_index <= current_index {
        let mut out = Vec::new();
        out.try_reserve_exact(4usize.checked_add(tiers.len())?)
            .ok()?;
        out.extend_from_slice(&[1, 1, 0, target_index]);
        for i in 0..tiers.len() {
            out.push(i32::try_from(i).ok()?);
        }
        return Some(out);
    }

    let push_filtered =
        |out: &mut Vec<i32>, range: std::ops::Range<usize>, want: i32| -> Option<usize> {
            let mut added = 0usize;
            for idx in range {
                if *tiers.get(idx)? == want {
                    out.try_reserve(1).ok()?;
                    out.push(i32::try_from(idx).ok()?);
                    added += 1;
                }
            }
            Some(added)
        };

    match *tiers.get(tgt)? {
        TIER_CONTEXT => {
            let has_crossed_user = tiers.get(cur + 1..tgt)?.contains(&TIER_USER_QUEUE);
            if !has_crossed_user {
                let mut out = Vec::new();
                out.try_reserve_exact(4usize.checked_add(tiers.len())?)
                    .ok()?;
                out.extend_from_slice(&[1, 1, 0, target_index]);
                for i in 0..tiers.len() {
                    out.push(i32::try_from(i).ok()?);
                }
                return Some(out);
            }
            let mut out = Vec::new();
            out.try_reserve(4usize.checked_add(tiers.len())?).ok()?;
            out.extend_from_slice(&[1, 0, 0, 0]);
            for i in 0..=cur {
                out.push(i32::try_from(i).ok()?);
            }
            let bypassed = push_filtered(&mut out, cur + 1..tgt, TIER_CONTEXT)?;
            out.push(target_index);
            push_filtered(&mut out, cur + 1..tgt, TIER_USER_QUEUE)?;
            push_filtered(&mut out, tgt + 1..tiers.len(), TIER_USER_QUEUE)?;
            push_filtered(&mut out, tgt + 1..tiers.len(), TIER_CONTEXT)?;
            push_filtered(&mut out, tgt + 1..tiers.len(), TIER_AUTOPLAY)?;
            let new_target = i32::try_from(cur.checked_add(1)?.checked_add(bypassed)?).ok()?;
            out[3] = new_target;
            Some(out)
        }
        TIER_USER_QUEUE => {
            let mut out = Vec::new();
            out.try_reserve(4usize.checked_add(tiers.len())?).ok()?;
            let new_target = i32::try_from(cur.checked_add(1)?).ok()?;
            out.extend_from_slice(&[1, 0, 0, new_target]);
            for i in 0..=cur {
                out.push(i32::try_from(i).ok()?);
            }
            out.push(target_index);
            push_filtered(&mut out, tgt + 1..tiers.len(), TIER_USER_QUEUE)?;
            push_filtered(&mut out, cur + 1..tiers.len(), TIER_CONTEXT)?;
            push_filtered(&mut out, cur + 1..tiers.len(), TIER_AUTOPLAY)?;
            Some(out)
        }
        TIER_AUTOPLAY => {
            let mut out = Vec::new();
            out.try_reserve(4usize.checked_add(tiers.len())?).ok()?;
            let new_target = i32::try_from(cur.checked_add(1)?).ok()?;
            out.extend_from_slice(&[1, 0, 1, new_target]);
            for i in 0..=cur {
                out.push(i32::try_from(i).ok()?);
            }
            out.push(target_index);
            push_filtered(&mut out, cur + 1..tiers.len(), TIER_USER_QUEUE)?;
            push_filtered(&mut out, tgt + 1..tiers.len(), TIER_AUTOPLAY)?;
            Some(out)
        }
        _ => None,
    }
}

fn upcoming_user_queue_indices(tiers: &[i32], current_index: i32) -> Option<Vec<i32>> {
    if !valid_tiers(tiers) {
        return None;
    }
    let start = current_index.wrapping_add(1).max(0);
    let start_usize = usize::try_from(start).ok()?;
    let mut out = Vec::new();
    out.try_reserve(1).ok()?;
    out.push(1);
    if start_usize < tiers.len() {
        for (offset, &tier) in tiers.get(start_usize..)?.iter().enumerate() {
            if tier == TIER_USER_QUEUE {
                out.try_reserve(1).ok()?;
                out.push(i32::try_from(start_usize.checked_add(offset)?).ok()?);
            }
        }
    }
    Some(out)
}

fn played_user_queue_indices(tiers: &[i32], current_index: i32) -> Option<Vec<i32>> {
    if !valid_tiers(tiers) {
        return None;
    }
    let mut out = Vec::new();
    out.try_reserve(1).ok()?;
    out.push(1);
    if current_index <= 0 {
        return Some(out);
    }
    let cur = usize::try_from(current_index).ok()?;
    if cur >= tiers.len() || *tiers.get(cur)? != TIER_CONTEXT {
        return Some(out);
    }
    for (i, &tier) in tiers.get(..cur)?.iter().enumerate() {
        if tier == TIER_USER_QUEUE {
            out.try_reserve(1).ok()?;
            out.push(i32::try_from(i).ok()?);
        }
    }
    Some(out)
}

fn sectioned_order(restored: &[i32], upcoming: &[i32]) -> Option<Vec<i32>> {
    if !valid_tiers(upcoming) {
        return None;
    }
    let mut out = Vec::new();
    out.try_reserve_exact(1usize.checked_add(restored.len())?)
        .ok()?;
    out.push(1);
    for want in [TIER_USER_QUEUE, TIER_CONTEXT, TIER_AUTOPLAY] {
        for &idx in restored {
            let i = usize::try_from(idx).ok()?;
            if *upcoming.get(i)? == want {
                out.push(idx);
            }
        }
    }
    Some(out)
}

fn avoid_identity_shuffle(original: &[i32], shuffled: &[i32]) -> Option<Vec<i32>> {
    let mut out = Vec::new();
    out.try_reserve_exact(1usize.checked_add(shuffled.len())?)
        .ok()?;
    out.push(1);
    if original.len() <= 1 || shuffled != original {
        out.extend_from_slice(shuffled);
    } else {
        out.extend_from_slice(shuffled.get(1..)?);
        out.push(*shuffled.first()?);
    }
    Some(out)
}

#[no_mangle]
pub extern "system" fn Java_com_music_nova_playback_QueueTimelineRust_nativeFindUserQueueInsertionIndex(
    env: JNIEnv,
    _: JObject,
    tiers: JIntArray,
    current_index: jint,
    is_next: jboolean,
) -> jintArray {
    let run = std::panic::catch_unwind(|| -> Option<Vec<i32>> {
        let t = read_jints(&env, &tiers)?;
        let idx = find_user_queue_insertion_index(&t, current_index, is_next != 0)?;
        Some(vec![1, idx])
    });
    finish_ints(&env, run)
}

#[no_mangle]
pub extern "system" fn Java_com_music_nova_playback_QueueTimelineRust_nativeComputeJumpOrder(
    env: JNIEnv,
    _: JObject,
    tiers: JIntArray,
    current_index: jint,
    target_index: jint,
) -> jintArray {
    let run = std::panic::catch_unwind(|| -> Option<Vec<i32>> {
        let t = read_jints(&env, &tiers)?;
        compute_jump_order(&t, current_index, target_index)
    });
    finish_ints(&env, run)
}

#[no_mangle]
pub extern "system" fn Java_com_music_nova_playback_QueueTimelineRust_nativeUpcomingUserQueueIndices(
    env: JNIEnv,
    _: JObject,
    tiers: JIntArray,
    current_index: jint,
) -> jintArray {
    let run = std::panic::catch_unwind(|| -> Option<Vec<i32>> {
        let t = read_jints(&env, &tiers)?;
        upcoming_user_queue_indices(&t, current_index)
    });
    finish_ints(&env, run)
}

#[no_mangle]
pub extern "system" fn Java_com_music_nova_playback_QueueTimelineRust_nativePlayedUserQueueIndices(
    env: JNIEnv,
    _: JObject,
    tiers: JIntArray,
    current_index: jint,
) -> jintArray {
    let run = std::panic::catch_unwind(|| -> Option<Vec<i32>> {
        let t = read_jints(&env, &tiers)?;
        played_user_queue_indices(&t, current_index)
    });
    finish_ints(&env, run)
}

#[no_mangle]
pub extern "system" fn Java_com_music_nova_playback_QueueTimelineRust_nativeSectionedOrder(
    env: JNIEnv,
    _: JObject,
    restored: JIntArray,
    upcoming: JIntArray,
) -> jintArray {
    let run = std::panic::catch_unwind(|| -> Option<Vec<i32>> {
        let r = read_jints(&env, &restored)?;
        let u = read_jints(&env, &upcoming)?;
        sectioned_order(&r, &u)
    });
    finish_ints(&env, run)
}

#[no_mangle]
pub extern "system" fn Java_com_music_nova_playback_QueueTimelineRust_nativeAvoidIdentityShuffle(
    env: JNIEnv,
    _: JObject,
    original: JIntArray,
    shuffled: JIntArray,
) -> jintArray {
    let run = std::panic::catch_unwind(|| -> Option<Vec<i32>> {
        let o = read_jints(&env, &original)?;
        let s = read_jints(&env, &shuffled)?;
        avoid_identity_shuffle(&o, &s)
    });
    finish_ints(&env, run)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insertion_index_and_wrapping_current() {
        let tiers = [TIER_CONTEXT, TIER_USER_QUEUE, TIER_USER_QUEUE, TIER_CONTEXT];
        assert_eq!(find_user_queue_insertion_index(&tiers, 0, true), Some(1));
        assert_eq!(find_user_queue_insertion_index(&tiers, 0, false), Some(3));
        assert_eq!(
            find_user_queue_insertion_index(&tiers, i32::MAX, true),
            Some(0)
        );
        assert_eq!(
            find_user_queue_insertion_index(&tiers, i32::MAX, false),
            Some(0)
        );
        assert_eq!(find_user_queue_insertion_index(&[], 5, false), Some(0));
    }

    #[test]
    fn jump_order_covers_all_tiers_and_oob() {
        let tiers = [
            TIER_CONTEXT,    // 0
            TIER_USER_QUEUE, // 1
            TIER_CONTEXT,    // 2
            TIER_USER_QUEUE, // 3
            TIER_CONTEXT,    // 4
            TIER_AUTOPLAY,   // 5
        ];
        // OOB returns non-null [0].
        assert_eq!(compute_jump_order(&tiers, -1, 2).unwrap(), vec![0]);
        assert_eq!(compute_jump_order(&tiers, 0, 6).unwrap(), vec![0]);
        // CONTEXT crossing USER_QUEUE pins all unplayed user queue after target.
        assert_eq!(
            compute_jump_order(&tiers, 0, 2).unwrap(),
            vec![1, 0, 0, 1, 0, 2, 1, 3, 4, 5]
        );
        // USER_QUEUE prunes bypassed manual item 1.
        assert_eq!(
            compute_jump_order(&tiers, 0, 3).unwrap(),
            vec![1, 0, 0, 1, 0, 3, 2, 4, 5]
        );
        // AUTOPLAY promotes target and preserves user queue while dropping context.
        assert_eq!(
            compute_jump_order(&tiers, 0, 5).unwrap(),
            vec![1, 0, 1, 1, 0, 5, 1, 3]
        );
    }

    #[test]
    fn upcoming_played_sectioned_and_identity() {
        let tiers = [
            TIER_USER_QUEUE,
            TIER_CONTEXT,
            TIER_USER_QUEUE,
            TIER_AUTOPLAY,
        ];
        assert_eq!(upcoming_user_queue_indices(&tiers, -2).unwrap(), [1, 0, 2]);
        assert_eq!(played_user_queue_indices(&tiers, 1).unwrap(), [1, 0]);
        assert_eq!(played_user_queue_indices(&tiers, 2).unwrap(), [1]);
        assert_eq!(
            sectioned_order(&[3, 2, 1, 0], &tiers).unwrap(),
            [1, 2, 0, 1, 3]
        );
        assert_eq!(
            avoid_identity_shuffle(&[1, 2, 3], &[1, 2, 3]).unwrap(),
            [1, 2, 3, 1]
        );
        assert_eq!(
            avoid_identity_shuffle(&[1, 2, 3], &[2, 1, 3]).unwrap(),
            [1, 2, 1, 3]
        );
        assert!(sectioned_order(&[4], &tiers).is_none());
    }
}
