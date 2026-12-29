//! Smooth-mix greedy queue ordering reusing `transition_policy` tempo/math helpers.
//! Ported from `QueueBuilder.orderForSmoothMix` in `QueueBuilder.kt`.
//!
//! Kotlin pre-normalizes `leadArtist`, `albumKey`, Camelot key `(num, mode)`, and
//! `meanEnergy` so zero `Locale.ROOT`, Unicode regex, or string normalization crosses JNI.

use crate::flac_tagger::read_jbytes;
use crate::queue_timeline::finish_ints;
use crate::syllable_runs::read_jints;
use crate::transition_policy::{align_tempo_octave, kotlin_max, read_jdoubles, stretch_reachable};
use jni::objects::{JByteArray, JDoubleArray, JIntArray, JObject};
use jni::sys::jintArray;
use jni::JNIEnv;

fn harmonic_score(l_num: i32, l_mode: i32, r_num: i32, r_mode: i32) -> f64 {
    if l_num < 0 || r_num < 0 || l_mode < 0 || r_mode < 0 {
        return 0.0;
    }
    if l_num == r_num && l_mode == r_mode {
        return 1.1;
    }
    let abs_diff = (l_num - r_num).abs();
    let num_diff = abs_diff.min(12 - abs_diff);
    if l_num == r_num && l_mode != r_mode {
        0.85
    } else if l_mode == r_mode && num_diff == 1 {
        0.75
    } else if l_mode != r_mode && num_diff == 1 {
        0.3
    } else if num_diff >= 4 {
        -0.8
    } else {
        -0.2
    }
}

fn validate_camelot(num: i32, mode: i32) -> bool {
    (num == -1 && mode == -1) || ((1..=12).contains(&num) && matches!(mode, 0 | 1))
}

#[allow(clippy::too_many_arguments)]
fn order_for_smooth_mix(
    anchor: &[f64],
    cand_ready: &[u8],
    cand_bpms: &[f64],
    cand_energies: &[f64],
    cand_meta: &[i32],
    counts_and_limit: &[i32],
) -> Option<Vec<i32>> {
    if anchor.len() != 7 || counts_and_limit.len() != 3 {
        return None;
    }
    let n = cand_ready.len();
    if cand_bpms.len() != n || cand_energies.len() != n || cand_meta.len() != n.checked_mul(4)? {
        return None;
    }
    let artist_count = usize::try_from(counts_and_limit[0]).ok()?;
    let album_count = usize::try_from(counts_and_limit[1]).ok()?;
    let limit = counts_and_limit[2];

    let anchor_ready_raw = anchor[0];
    if anchor_ready_raw != 0.0 && anchor_ready_raw != 1.0 {
        return None;
    }
    let mut cur_ready = anchor_ready_raw == 1.0;
    let mut cur_bpm = anchor[1];
    let mut cur_cam_num = anchor[2] as i32;
    let mut cur_cam_mode = anchor[3] as i32;
    let mut cur_energy = anchor[4];
    let mut prev_artist = anchor[5] as i32;
    let mut prev_album = anchor[6] as i32;
    if !validate_camelot(cur_cam_num, cur_cam_mode) {
        return None;
    }
    if prev_artist < -1 || (prev_artist >= 0 && usize::try_from(prev_artist).ok()? >= artist_count)
    {
        return None;
    }
    if prev_album < -1 || (prev_album >= 0 && usize::try_from(prev_album).ok()? >= album_count) {
        return None;
    }

    for &r in cand_ready {
        if r > 1 {
            return None;
        }
    }
    let (meta_rows, meta_tail) = cand_meta.as_chunks::<4>();
    if !meta_tail.is_empty() {
        return None;
    }
    for &[cam_num, cam_mode, artist_id, album_id] in meta_rows {
        if !validate_camelot(cam_num, cam_mode) {
            return None;
        }
        if artist_id < -1 || (artist_id >= 0 && usize::try_from(artist_id).ok()? >= artist_count) {
            return None;
        }
        if album_id < -1 || (album_id >= 0 && usize::try_from(album_id).ok()? >= album_count) {
            return None;
        }
    }

    if n <= 1 || limit <= 0 {
        let take = n.min(usize::try_from(limit.max(0)).ok()?);
        let mut out = Vec::new();
        out.try_reserve_exact(1usize.checked_add(take)?).ok()?;
        out.push(1);
        for i in 0..take {
            out.push(i32::try_from(i).ok()?);
        }
        return Some(out);
    }

    let limit_usize = n.min(usize::try_from(limit).ok()?);
    let mut pool = Vec::new();
    pool.try_reserve_exact(n).ok()?;
    for i in 0..n {
        pool.push(i);
    }
    let mut artist_counts = Vec::new();
    artist_counts.try_reserve_exact(artist_count).ok()?;
    artist_counts.resize(artist_count, 0i32);
    let mut album_counts = Vec::new();
    album_counts.try_reserve_exact(album_count).ok()?;
    album_counts.resize(album_count, 0i32);

    let mut out = Vec::new();
    out.try_reserve_exact(1usize.checked_add(limit_usize)?)
        .ok()?;
    out.push(1);

    while out.len() - 1 < limit_usize && !pool.is_empty() {
        let mut best_pos = 0usize;
        let mut best_score = f64::NEG_INFINITY;

        for (pool_idx, &cand_idx) in pool.iter().enumerate() {
            let &[cam_num, cam_mode, lead_artist, album_key] = meta_rows.get(cand_idx)?;
            let is_ready = cand_ready[cand_idx] == 1;
            let mut score = 0.0;

            if cur_ready && is_ready {
                let in_bpm = cand_bpms[cand_idx];
                if cur_bpm > 0.0 && in_bpm > 0.0 {
                    let aligned = align_tempo_octave(cur_bpm, in_bpm);
                    let rel = (aligned - cur_bpm).abs() / cur_bpm;
                    score += if rel <= 0.06 {
                        2.4 - rel * 10.0
                    } else if stretch_reachable(cur_bpm, in_bpm) {
                        1.3 - (rel - 0.06) * 5.0
                    } else {
                        -1.4 - rel
                    };
                }
                score += harmonic_score(cur_cam_num, cur_cam_mode, cam_num, cam_mode);
                let cand_energy = cand_energies[cand_idx];
                if !cur_energy.is_nan() && !cand_energy.is_nan() {
                    score += kotlin_max(-1.0, 0.8 - (cand_energy - cur_energy).abs() * 2.2);
                }
            } else if is_ready {
                score += 0.15;
            }

            // Mild preference for current `pool` position (not original index).
            score -= pool_idx as f64 * 0.03;

            if lead_artist >= 0 {
                if lead_artist == prev_artist {
                    score -= 2.4;
                }
                let prior = artist_counts[usize::try_from(lead_artist).ok()?];
                if prior > 0 {
                    score -= prior as f64 * 0.7;
                }
            }
            if album_key >= 0 {
                if album_key == prev_album {
                    score -= 1.0;
                }
                let prior_album = album_counts[usize::try_from(album_key).ok()?];
                if prior_album > 0 {
                    score -= prior_album as f64 * 0.35;
                }
            }

            // Strict `>`: NaN and ties never displace the earlier winner (all-NaN picks pool[0]).
            if score > best_score {
                best_score = score;
                best_pos = pool_idx;
            }
        }

        let chosen = pool.remove(best_pos);
        out.push(i32::try_from(chosen).ok()?);
        cur_ready = cand_ready[chosen] == 1;
        cur_bpm = cand_bpms[chosen];
        let &[cam_num, cam_mode, lead_artist, album_key] = meta_rows.get(chosen)?;
        cur_cam_num = cam_num;
        cur_cam_mode = cam_mode;
        cur_energy = cand_energies[chosen];
        prev_artist = lead_artist;
        if prev_artist >= 0 {
            let slot = artist_counts.get_mut(usize::try_from(prev_artist).ok()?)?;
            *slot = slot.wrapping_add(1);
        }
        prev_album = album_key;
        if prev_album >= 0 {
            let slot = album_counts.get_mut(usize::try_from(prev_album).ok()?)?;
            *slot = slot.wrapping_add(1);
        }
    }
    Some(out)
}

#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn Java_com_music_nova_playback_QueueBuilderRust_nativeOrderForSmoothMix(
    env: JNIEnv,
    _: JObject,
    anchor: JDoubleArray,
    cand_ready: JByteArray,
    cand_bpms: JDoubleArray,
    cand_energies: JDoubleArray,
    cand_meta: JIntArray,
    counts_and_limit: JIntArray,
) -> jintArray {
    let run = std::panic::catch_unwind(|| -> Option<Vec<i32>> {
        let a = read_jdoubles(&env, &anchor)?;
        let r = read_jbytes(&env, &cand_ready)?;
        let b = read_jdoubles(&env, &cand_bpms)?;
        let e = read_jdoubles(&env, &cand_energies)?;
        let m = read_jints(&env, &cand_meta)?;
        let c = read_jints(&env, &counts_and_limit)?;
        order_for_smooth_mix(&a, &r, &b, &e, &m, &c)
    });
    finish_ints(&env, run)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn harmonic_and_nan_inf_edge_cases() {
        assert_eq!(harmonic_score(8, 1, 8, 1), 1.1);
        assert_eq!(harmonic_score(8, 1, 8, 0), 0.85);
        assert_eq!(harmonic_score(12, 1, 1, 1), 0.75);
        assert_eq!(harmonic_score(12, 1, 1, 0), 0.3);
        assert_eq!(harmonic_score(1, 1, 5, 1), -0.8);
        assert_eq!(harmonic_score(1, 1, 3, 1), -0.2);
        assert_eq!(harmonic_score(-1, -1, 8, 1), 0.0);

        // All-NaN BPM/energy picks pool index 0 cleanly.
        let anchor = [1.0, f64::NAN, -1.0, -1.0, f64::NAN, -1.0, -1.0];
        let ready = [1u8, 1u8, 1u8];
        let bpms = [f64::INFINITY, f64::NAN, f64::NEG_INFINITY];
        let energies = [f64::NAN, f64::NAN, f64::NAN];
        let meta = [-1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1];
        let res =
            order_for_smooth_mix(&anchor, &ready, &bpms, &energies, &meta, &[0, 0, 3]).unwrap();
        assert_eq!(res, [1, 0, 1, 2]);
    }

    #[test]
    fn prefers_compatible_tempo_and_key_over_same_artist() {
        let anchor = [1.0, 120.0, 8.0, 1.0, 0.55, 0.0, 0.0];
        let ready = [1u8, 1u8, 1u8, 1u8];
        let bpms = [172.0, 121.0, 122.0, 124.0];
        let energies = [0.95, 0.55, 0.56, 0.58];
        let meta = [
            2, 1, 1, 1, // harsh
            8, 1, 0, 0, // same artist/album
            9, 1, 2, 2, // smooth
            10, 1, 3, 3, // followup
        ];
        let res =
            order_for_smooth_mix(&anchor, &ready, &bpms, &energies, &meta, &[4, 4, 4]).unwrap();
        // After picking smooth (2), sameArtist (1) is no longer consecutive with anchor
        // and sits closer in BPM/energy/pool-index than followup (3).
        assert_eq!(res, [1, 2, 1, 3, 0]);
    }

    #[test]
    fn rejects_invalid_inputs() {
        assert!(order_for_smooth_mix(&[], &[], &[], &[], &[], &[0, 0, 0]).is_none());
        let anchor = [1.0, 120.0, 13.0, 1.0, 0.5, -1.0, -1.0];
        assert!(order_for_smooth_mix(&anchor, &[], &[], &[], &[], &[0, 0, 0]).is_none());
    }
}
