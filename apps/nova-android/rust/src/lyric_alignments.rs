//! Alternating voice alignment for duet/group lyrics.
//! Ported from `LyricAlignments.kt`, keeping strict `f32` `0.85_f32` threshold.
//!
//! Input:
//! - `singer_ids`: interned singer IDs per line (`-1` = null/empty, `0..types.len()`).
//! - `types_by_id`: `0` = PERSON, `1` = GROUP, `2` = OTHER (with `v1000`/`v2000` resolved in Kotlin).
//!
//! Wire output:
//! - `[1][0|1 ...]` where `0` = Start, `1` = End.

use crate::flac_tagger::write_jbytes;
use crate::syllable_runs::{finish_byte_array, read_jints};
use jni::objects::{JIntArray, JObject};
use jni::sys::jbyteArray;
use jni::JNIEnv;

const TYPE_PERSON: i32 = 0;
const TYPE_GROUP: i32 = 1;
const TYPE_OTHER: i32 = 2;

const MOSTLY_RIGHT: f32 = 0.85_f32;

fn align(singer_ids: &[i32], types_by_id: &[i32]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    out.try_reserve_exact(1usize.checked_add(singer_ids.len())?)
        .ok()?;
    out.push(1u8);

    let mut left = true;
    let mut last_voice: Option<i32> = None;
    let mut rightward: i32 = 0;
    let mut placed: i32 = 0;

    for &id in singer_ids {
        if id == -1 {
            out.push(0);
            continue;
        }
        let kind = *types_by_id.get(usize::try_from(id).ok()?)?;
        if kind != TYPE_PERSON && kind != TYPE_GROUP && kind != TYPE_OTHER {
            return None;
        }
        placed = placed.checked_add(1)?;
        if kind == TYPE_GROUP {
            out.push(0);
            continue;
        }
        match last_voice {
            None => left = kind != TYPE_OTHER,
            Some(prev) if id != prev => left = !left,
            Some(_) => {}
        }
        last_voice = Some(id);
        if !left {
            rightward = rightward.checked_add(1)?;
        }
        out.push(if left { 0 } else { 1 });
    }

    // Strict f32 division matches Kotlin `rightward.toFloat() / placed < 0.85f`.
    // Empty/null and GROUP lines are flipped together with sung lines.
    if placed > 0 && (rightward as f32) / (placed as f32) >= MOSTLY_RIGHT {
        for slot in out.iter_mut().skip(1) {
            *slot = 1 - *slot;
        }
    }
    Some(out)
}

#[no_mangle]
pub extern "system" fn Java_com_music_nova_data_lyrics_LyricAlignmentsRust_nativeAlign(
    env: JNIEnv,
    _: JObject,
    singer_ids: JIntArray,
    types_by_id: JIntArray,
) -> jbyteArray {
    let run = std::panic::catch_unwind(|| -> Option<jbyteArray> {
        let ids = read_jints(&env, &singer_ids)?;
        let types = read_jints(&env, &types_by_id)?;
        let out = align(&ids, &types)?;
        write_jbytes(&env, &out)
    });
    finish_byte_array(&env, run)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duet_group_and_other_alternation() {
        let types = [TYPE_PERSON, TYPE_PERSON, TYPE_GROUP];
        let ids = [0, 1, 1, 0, 2];
        assert_eq!(align(&ids, &types).unwrap(), [1, 0, 1, 1, 0, 0]);
    }

    #[test]
    fn f32_threshold_and_flip_including_null_and_group() {
        // 17 right / 20 placed == 0.85f exact -> flips all, including null (-1) and GROUP (1).
        let types = [TYPE_OTHER, TYPE_GROUP, TYPE_PERSON];
        let mut ids = vec![0; 17]; // 17 rightward OTHER lines
        ids.push(1); // GROUP (placed=18)
        ids.push(1); // GROUP (placed=19)
        ids.push(1); // GROUP (placed=20)
        ids.push(-1); // null (unplaced)
        let res = align(&ids, &types).unwrap();
        assert_eq!(res[0], 1);
        // Before flip: 17 x 1 (End), 3 x 0 (Start), 1 x 0 (Start).
        // After flip: 17 x 0, 3 x 1, 1 x 1.
        assert_eq!(&res[1..18], &vec![0u8; 17][..]);
        assert_eq!(&res[18..], &[1, 1, 1, 1]);

        // 16 right / 19 placed = 0.84210527f < 0.85f -> does NOT flip.
        let mut ids_below = vec![0; 16];
        ids_below.extend_from_slice(&[1, 1, 1, -1]);
        let res_below = align(&ids_below, &types).unwrap();
        assert_eq!(&res_below[1..17], &vec![1u8; 16][..]);
        assert_eq!(&res_below[17..], &[0, 0, 0, 0]);
    }

    #[test]
    fn rejects_invalid_ids_and_types() {
        assert!(align(&[0], &[]).is_none());
        assert!(align(&[-2], &[TYPE_PERSON]).is_none());
        assert!(align(&[0], &[3]).is_none());
    }
}
