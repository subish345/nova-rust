//! Confidence-aware transition policy calculations for Nova Automix.
//! Ported from `shared/src/commonMain/kotlin/com/music/nova/playback/smart/TransitionPolicy.kt`
//! (Orchard AGPLv3 combined into Nova GPL-3.0-or-later under AGPLv3 section 13).
//!
//! No strings cross JNI: candidate types use compact integer codes and outputs
//! carry source indices (or negative sentinel codes for synthesized fallbacks).

use std::cmp::Ordering;

use jni::objects::{JDoubleArray, JIntArray, JObject};
use jni::sys::{jboolean, jdouble, jdoubleArray, JNI_FALSE};
use jni::JNIEnv;

pub(crate) const MIN_BEATMATCH_CONFIDENCE: f64 = 0.55;
pub(crate) const MIN_DJ_CONFIDENCE: f64 = 0.2;
pub(crate) const MIN_BPM: f64 = 40.0;
pub(crate) const MAX_BPM: f64 = 220.0;
pub(crate) const MIN_INCOMING_RATE: f64 = 0.9;
pub(crate) const MAX_INCOMING_RATE: f64 = 1.25;
pub(crate) const VOCAL_ACTIVE_THRESHOLD: f64 = 0.25;
pub(crate) const MAX_DISCARDED_MUSIC_SECONDS: f64 = 12.0;
const AUDIBLE_ENERGY_FRACTION: f64 = 0.1;

// Mix-in candidate type codes.
pub(crate) const IN_TYPE_MAIN_DROP: i32 = 1;
pub(crate) const IN_TYPE_INTRO_DROP: i32 = 2;
pub(crate) const IN_TYPE_PICKUP: i32 = 3;
pub(crate) const IN_TYPE_PHRASE: i32 = 4;

// Mix-out candidate type codes.
pub(crate) const OUT_TYPE_ENERGY_CLIFF: i32 = 1;
pub(crate) const OUT_TYPE_INTERIOR_MIX_OUT: i32 = 2;
pub(crate) const OUT_TYPE_OUTRO_START: i32 = 3;
pub(crate) const OUT_TYPE_CONTENT_END: i32 = 4;

// Fallback source identifiers emitted in rankMixOutCandidates output.
pub(crate) const FALLBACK_SRC_ENERGY_CLIFF: f64 = -1.0;
pub(crate) const FALLBACK_SRC_OUTRO_START: f64 = -2.0;
pub(crate) const FALLBACK_SRC_CONTENT_END: f64 = -3.0;

// TransitionTier ordinals.
pub(crate) const TIER_BEATMATCHED: f64 = 0.0;
pub(crate) const TIER_DJ_ASSISTED: f64 = 1.0;
pub(crate) const TIER_PLAIN_CROSSFADE: f64 = 2.0;

// Policy reason bitmask (Kotlin reconstructs exact ordering).
pub(crate) const REASON_OUTGOING_TEMPO: u32 = 1 << 0;
pub(crate) const REASON_INCOMING_TEMPO: u32 = 1 << 1;
pub(crate) const REASON_BEAT_CONFIDENCE: u32 = 1 << 2;
pub(crate) const REASON_TEMPO_DISTANCE: u32 = 1 << 3;

#[inline]
pub(crate) fn or_zero(value: f64) -> f64 {
    if value.is_finite() {
        value
    } else {
        0.0
    }
}

/// Matches `kotlin.math.max(Double, Double)`: propagates NaN and prefers `+0.0` over `-0.0`.
#[inline]
pub(crate) fn kotlin_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a.total_cmp(&b) == Ordering::Less {
        b
    } else {
        a
    }
}

/// Matches `kotlin.math.min(Double, Double)`: propagates NaN and prefers `-0.0` over `+0.0`.
#[inline]
pub(crate) fn kotlin_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a.total_cmp(&b) == Ordering::Greater {
        b
    } else {
        a
    }
}

/// Matches JVM `Double.compare`: NaN sorts equal and greater than `+Infinity`, `-0.0 < +0.0`.
#[inline]
pub(crate) fn jvm_f64_cmp(a: f64, b: f64) -> Ordering {
    match (a.is_nan(), b.is_nan()) {
        (true, true) => Ordering::Equal,
        (true, false) => Ordering::Greater,
        (false, true) => Ordering::Less,
        (false, false) => a.total_cmp(&b),
    }
}

#[inline]
fn mix_in_type_weight(code: i32) -> f64 {
    match code {
        IN_TYPE_MAIN_DROP => 0.5,
        IN_TYPE_INTRO_DROP => 0.4,
        IN_TYPE_PICKUP => 0.15,
        IN_TYPE_PHRASE => 0.1,
        _ => 0.0,
    }
}

#[inline]
fn mix_out_type_score(code: i32) -> f64 {
    match code {
        OUT_TYPE_ENERGY_CLIFF | OUT_TYPE_INTERIOR_MIX_OUT => 0.95,
        OUT_TYPE_OUTRO_START => 0.9,
        OUT_TYPE_CONTENT_END => 0.75,
        _ => 0.0,
    }
}

pub(crate) fn align_tempo_octave(outgoing_bpm: f64, incoming_bpm: f64) -> f64 {
    if outgoing_bpm <= 0.0
        || incoming_bpm <= 0.0
        || !outgoing_bpm.is_finite()
        || !incoming_bpm.is_finite()
    {
        return incoming_bpm;
    }
    let mut aligned = incoming_bpm;
    while aligned / outgoing_bpm > 1.5 {
        aligned /= 2.0;
    }
    while aligned / outgoing_bpm < 0.67 {
        aligned *= 2.0;
    }
    aligned
}

pub(crate) fn stretch_reachable(outgoing_bpm: f64, incoming_bpm: f64) -> bool {
    if outgoing_bpm <= 0.0 || incoming_bpm <= 0.0 {
        return false;
    }
    let rate = outgoing_bpm / align_tempo_octave(outgoing_bpm, incoming_bpm);
    rate.is_finite() && (MIN_INCOMING_RATE - 1e-9..=MAX_INCOMING_RATE + 1e-9).contains(&rate)
}

pub(crate) fn vocal_activity_between(
    curve_times: &[f64],
    mask: &[f64],
    start: f64,
    end: f64,
) -> Option<f64> {
    if mask.is_empty() || mask.len() != curve_times.len() || end <= start {
        return None;
    }
    let mut sum = 0.0;
    let mut count = 0usize;
    for (&time, &value) in curve_times.iter().zip(mask.iter()) {
        if !time.is_finite() || time < start || time > end {
            continue;
        }
        if !value.is_finite() {
            continue;
        }
        sum += value;
        count += 1;
    }
    if count > 0 {
        Some(sum / count as f64)
    } else {
        None
    }
}

fn has_nearest_value(values: &[f64], target: f64, tolerance: f64) -> bool {
    values
        .iter()
        .any(|&value| value.is_finite() && (value - target).abs() <= tolerance)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn simultaneous_vocal_fraction(
    out_mask: &[f64],
    out_times: &[f64],
    in_mask: &[f64],
    in_times: &[f64],
    out_start: f64,
    out_end: f64,
    in_start: f64,
    rate: f64,
) -> Option<f64> {
    if out_mask.is_empty() || out_mask.len() != out_times.len() {
        return None;
    }
    if in_mask.is_empty() || in_mask.len() != in_times.len() {
        return None;
    }
    if out_end <= out_start {
        return None;
    }
    let step = if rate.is_finite() && rate > 0.0 {
        rate
    } else {
        1.0
    };

    let mut in_index = 0usize;
    let mut both = 0usize;
    let mut total = 0usize;
    for (&time, &out_val) in out_times.iter().zip(out_mask.iter()) {
        if !time.is_finite() || time < out_start {
            continue;
        }
        if time > out_end {
            break;
        }
        total += 1;
        if out_val < VOCAL_ACTIVE_THRESHOLD {
            continue;
        }
        let target = in_start + (time - out_start) * step;
        while in_index + 1 < in_times.len() {
            let Some(&next_time) = in_times.get(in_index + 1) else {
                break;
            };
            if next_time <= target {
                in_index += 1;
            } else {
                break;
            }
        }
        if let Some(&in_val) = in_mask.get(in_index) {
            if in_val >= VOCAL_ACTIVE_THRESHOLD {
                both += 1;
            }
        }
    }
    if total > 0 {
        Some(both as f64 / total as f64)
    } else {
        None
    }
}

fn audible_seconds_between(times: &[f64], energies: &[f64], start: f64, end: f64) -> Option<f64> {
    if times.len() != energies.len() || times.len() < 2 || end <= start {
        return None;
    }
    let mut sorted = Vec::new();
    sorted.try_reserve_exact(energies.len()).ok()?;
    for &energy in energies {
        if energy.is_finite() && energy >= 0.0 {
            sorted.push(energy);
        }
    }
    if sorted.is_empty() {
        return None;
    }
    sorted.sort_by(|&a, &b| jvm_f64_cmp(a, b));
    let ref_idx = ((sorted.len() - 1) as f64 * 0.85).floor() as usize;
    let reference = or_zero(*sorted.get(ref_idx)?);
    if reference <= 0.0 {
        return Some(0.0);
    }
    let threshold = reference * AUDIBLE_ENERGY_FRACTION;
    let first = *times.first()?;
    let last = *times.last()?;
    if !first.is_finite() || !last.is_finite() || last <= first {
        return None;
    }
    let sample_seconds = (last - first) / (times.len() - 1) as f64;
    let mut audible = 0.0;
    for (&time, &energy) in times.iter().zip(energies.iter()) {
        if !time.is_finite() || time < start || time > end {
            continue;
        }
        if energy >= threshold {
            audible += sample_seconds;
        }
    }
    Some(audible)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn rank_mix_in_candidates(
    cand_times: &[f64],
    cand_scores: &[f64],
    cand_types: &[i32],
    beat_interval: f64,
    bpm: f64,
    audible_start: f64,
    downbeats: &[f64],
    curve_times: &[f64],
    vocal_mask: &[f64],
) -> Option<Vec<f64>> {
    if cand_times.len() != cand_scores.len() || cand_times.len() != cand_types.len() {
        return None;
    }
    let bi = or_zero(beat_interval);
    let b = or_zero(bpm);
    let beat_seconds = if bi > 0.0 {
        bi
    } else if b > 0.0 {
        60.0 / b
    } else {
        0.5
    };

    let mut ranked: Vec<(usize, f64)> = Vec::new();
    for (idx, ((&time, &score), &kind)) in cand_times
        .iter()
        .zip(cand_scores.iter())
        .zip(cand_types.iter())
        .enumerate()
    {
        if !time.is_finite() || time < 0.0 {
            continue;
        }
        let mut rank_score = or_zero(score) + mix_in_type_weight(kind);
        if has_nearest_value(downbeats, time, beat_seconds / 2.0) {
            rank_score += 0.1;
        }
        if time - audible_start < beat_seconds * 4.0 {
            rank_score -= 0.2;
        }
        if let Some(vocal) = vocal_activity_between(
            curve_times,
            vocal_mask,
            kotlin_max(audible_start, time - beat_seconds * 16.0),
            time,
        ) {
            rank_score += (0.5 - vocal) * 0.4;
        }
        ranked.push((idx, rank_score));
    }
    ranked.sort_by(|a, b| jvm_f64_cmp(b.1, a.1));

    let mut out = Vec::new();
    out.try_reserve_exact(2 + ranked.len() * 2).ok()?;
    out.push(1.0);
    out.push(ranked.len() as f64);
    for (idx, rank_score) in ranked {
        out.push(idx as f64);
        out.push(rank_score);
    }
    Some(out)
}

fn resolve_content_end(
    analysis_content_end: f64,
    analysis_duration: f64,
    content_end_override: f64,
    duration_override: f64,
) -> f64 {
    let ce = or_zero(content_end_override);
    if ce != 0.0 {
        return ce;
    }
    let ace = or_zero(analysis_content_end);
    if ace != 0.0 {
        return ace;
    }
    let d = or_zero(duration_override);
    if d != 0.0 {
        return d;
    }
    or_zero(analysis_duration)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn rank_mix_out_candidates(
    cand_times: &[f64],
    cand_scores: &[f64],
    cand_types: &[i32],
    mix_out_time: f64,
    outro_start_time: f64,
    analysis_content_end: f64,
    analysis_duration: f64,
    content_end_override: f64,
    duration_override: f64,
    curve_times: &[f64],
    curve_energies: &[f64],
) -> Option<Vec<f64>> {
    if cand_times.len() != cand_scores.len() || cand_times.len() != cand_types.len() {
        return None;
    }
    if curve_times.len() != curve_energies.len() {
        return None;
    }
    let end = resolve_content_end(
        analysis_content_end,
        analysis_duration,
        content_end_override,
        duration_override,
    );
    if end <= 0.0 {
        return Some(vec![1.0, 0.0]);
    }

    // (source_id, time, score, type_code)
    let mut candidates: Vec<(f64, f64, f64, i32)> = Vec::new();
    for (idx, ((&time, &score), &kind)) in cand_times
        .iter()
        .zip(cand_scores.iter())
        .zip(cand_types.iter())
        .enumerate()
    {
        if time.is_finite() && time > 0.0 {
            candidates.push((idx as f64, time, or_zero(score), kind));
        }
    }
    if candidates.is_empty() {
        let mix_out = or_zero(mix_out_time);
        let outro_start = or_zero(outro_start_time);
        if mix_out > 0.0 && mix_out < end - 1.0 {
            candidates.push((
                FALLBACK_SRC_ENERGY_CLIFF,
                mix_out,
                0.95,
                OUT_TYPE_ENERGY_CLIFF,
            ));
        }
        if outro_start > 0.0 && outro_start < end - 1.0 {
            candidates.push((
                FALLBACK_SRC_OUTRO_START,
                outro_start,
                0.9,
                OUT_TYPE_OUTRO_START,
            ));
        }
    }
    if candidates.iter().all(|c| (c.1 - end).abs() >= 0.05) {
        candidates.push((FALLBACK_SRC_CONTENT_END, end, 0.75, OUT_TYPE_CONTENT_END));
    }

    struct RankedOut {
        source_id: f64,
        time: f64,
        rank_score: f64,
        discarded: f64,
        measured: bool,
    }

    let mut ranked: Vec<RankedOut> = Vec::new();
    for (source_id, time, score, kind) in candidates {
        let measured = audible_seconds_between(curve_times, curve_energies, time, end);
        let discarded = measured.unwrap_or_else(|| kotlin_max(0.0, end - time));
        if discarded <= MAX_DISCARDED_MUSIC_SECONDS {
            ranked.push(RankedOut {
                source_id,
                time,
                rank_score: score + mix_out_type_score(kind),
                discarded,
                measured: measured.is_some(),
            });
        }
    }
    ranked.sort_by(|a, b| {
        jvm_f64_cmp(b.rank_score, a.rank_score).then_with(|| jvm_f64_cmp(b.time, a.time))
    });

    let mut out = Vec::new();
    out.try_reserve_exact(2 + ranked.len() * 5).ok()?;
    out.push(1.0);
    out.push(ranked.len() as f64);
    for item in ranked {
        out.push(item.source_id);
        out.push(item.time);
        out.push(item.rank_score);
        out.push(item.discarded);
        out.push(if item.measured { 1.0 } else { 0.0 });
    }
    Some(out)
}

pub(crate) fn assess_transition_tier(
    outgoing_bpm: f64,
    incoming_bpm: f64,
    outgoing_confidence: f64,
    incoming_confidence: f64,
) -> [f64; 3] {
    let out_bpm = or_zero(outgoing_bpm);
    let in_bpm = or_zero(incoming_bpm);
    let out_conf = or_zero(outgoing_confidence);
    let in_conf = or_zero(incoming_confidence);
    let floor_conf = kotlin_min(out_conf, in_conf);
    let mut reasons = 0u32;

    if !(MIN_BPM..=MAX_BPM).contains(&out_bpm) {
        reasons |= REASON_OUTGOING_TEMPO;
    }
    if !(MIN_BPM..=MAX_BPM).contains(&in_bpm) {
        reasons |= REASON_INCOMING_TEMPO;
    }
    if reasons != 0 {
        return [TIER_PLAIN_CROSSFADE, reasons as f64, floor_conf];
    }

    if out_conf <= 0.05
        || in_conf <= 0.05
        || (out_conf < MIN_DJ_CONFIDENCE && in_conf < MIN_DJ_CONFIDENCE)
    {
        return [
            TIER_PLAIN_CROSSFADE,
            REASON_BEAT_CONFIDENCE as f64,
            floor_conf,
        ];
    }

    if !stretch_reachable(out_bpm, in_bpm) {
        reasons |= REASON_TEMPO_DISTANCE;
    }
    if out_conf < MIN_BEATMATCH_CONFIDENCE || in_conf < MIN_BEATMATCH_CONFIDENCE {
        reasons |= REASON_BEAT_CONFIDENCE;
    }

    let tier = if reasons == 0 {
        TIER_BEATMATCHED
    } else {
        TIER_DJ_ASSISTED
    };
    [tier, reasons as f64, floor_conf]
}

pub(crate) fn read_jdoubles(env: &JNIEnv, array: &JDoubleArray) -> Option<Vec<f64>> {
    let len = usize::try_from(env.get_array_length(array).ok()?).ok()?;
    let mut buf = Vec::new();
    buf.try_reserve_exact(len).ok()?;
    buf.resize(len, 0.0);
    if len > 0 {
        env.get_double_array_region(array, 0, &mut buf).ok()?;
    }
    Some(buf)
}

pub(crate) fn read_jints(env: &JNIEnv, array: &JIntArray) -> Option<Vec<i32>> {
    let len = usize::try_from(env.get_array_length(array).ok()?).ok()?;
    let mut buf = Vec::new();
    buf.try_reserve_exact(len).ok()?;
    buf.resize(len, 0);
    if len > 0 {
        env.get_int_array_region(array, 0, &mut buf).ok()?;
    }
    Some(buf)
}

pub(crate) fn finish_doubles(
    env: &JNIEnv,
    result: std::thread::Result<Option<Vec<f64>>>,
) -> jdoubleArray {
    let produced = match result {
        Ok(Some(values)) => i32::try_from(values.len()).ok().and_then(|len| {
            let out = env.new_double_array(len).ok()?;
            if len > 0 {
                env.set_double_array_region(&out, 0, &values).ok()?;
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

#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn Java_com_music_nova_playback_smart_TransitionPolicyRust_nativeSimultaneousVocalFraction(
    env: JNIEnv,
    _: JObject,
    out_mask: JDoubleArray,
    out_times: JDoubleArray,
    in_mask: JDoubleArray,
    in_times: JDoubleArray,
    out_start: jdouble,
    out_end: jdouble,
    in_start: jdouble,
    rate: jdouble,
) -> jdoubleArray {
    let run = std::panic::catch_unwind(|| -> Option<Vec<f64>> {
        let om = read_jdoubles(&env, &out_mask)?;
        let ot = read_jdoubles(&env, &out_times)?;
        let im = read_jdoubles(&env, &in_mask)?;
        let it = read_jdoubles(&env, &in_times)?;
        match simultaneous_vocal_fraction(&om, &ot, &im, &it, out_start, out_end, in_start, rate) {
            Some(value) => Some(vec![1.0, value]),
            None => Some(vec![0.0]),
        }
    });
    finish_doubles(&env, run)
}

#[no_mangle]
pub extern "system" fn Java_com_music_nova_playback_smart_TransitionPolicyRust_nativeAudibleSecondsBetween(
    env: JNIEnv,
    _: JObject,
    times: JDoubleArray,
    energies: JDoubleArray,
    start: jdouble,
    end: jdouble,
) -> jdoubleArray {
    let run = std::panic::catch_unwind(|| -> Option<Vec<f64>> {
        let t = read_jdoubles(&env, &times)?;
        let e = read_jdoubles(&env, &energies)?;
        match audible_seconds_between(&t, &e, start, end) {
            Some(value) => Some(vec![1.0, value]),
            None => Some(vec![0.0]),
        }
    });
    finish_doubles(&env, run)
}

#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn Java_com_music_nova_playback_smart_TransitionPolicyRust_nativeRankMixInCandidates(
    env: JNIEnv,
    _: JObject,
    cand_times: JDoubleArray,
    cand_scores: JDoubleArray,
    cand_types: JIntArray,
    beat_interval: jdouble,
    bpm: jdouble,
    audible_start: jdouble,
    downbeats: JDoubleArray,
    curve_times: JDoubleArray,
    vocal_mask: JDoubleArray,
) -> jdoubleArray {
    let run = std::panic::catch_unwind(|| -> Option<Vec<f64>> {
        let ct = read_jdoubles(&env, &cand_times)?;
        let cs = read_jdoubles(&env, &cand_scores)?;
        let ck = read_jints(&env, &cand_types)?;
        let db = read_jdoubles(&env, &downbeats)?;
        let et = read_jdoubles(&env, &curve_times)?;
        let vm = read_jdoubles(&env, &vocal_mask)?;
        rank_mix_in_candidates(
            &ct,
            &cs,
            &ck,
            beat_interval,
            bpm,
            audible_start,
            &db,
            &et,
            &vm,
        )
    });
    finish_doubles(&env, run)
}

#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn Java_com_music_nova_playback_smart_TransitionPolicyRust_nativeRankMixOutCandidates(
    env: JNIEnv,
    _: JObject,
    cand_times: JDoubleArray,
    cand_scores: JDoubleArray,
    cand_types: JIntArray,
    mix_out_time: jdouble,
    outro_start_time: jdouble,
    analysis_content_end: jdouble,
    analysis_duration: jdouble,
    content_end_override: jdouble,
    duration_override: jdouble,
    curve_times: JDoubleArray,
    curve_energies: JDoubleArray,
) -> jdoubleArray {
    let run = std::panic::catch_unwind(|| -> Option<Vec<f64>> {
        let ct = read_jdoubles(&env, &cand_times)?;
        let cs = read_jdoubles(&env, &cand_scores)?;
        let ck = read_jints(&env, &cand_types)?;
        let et = read_jdoubles(&env, &curve_times)?;
        let ee = read_jdoubles(&env, &curve_energies)?;
        rank_mix_out_candidates(
            &ct,
            &cs,
            &ck,
            mix_out_time,
            outro_start_time,
            analysis_content_end,
            analysis_duration,
            content_end_override,
            duration_override,
            &et,
            &ee,
        )
    });
    finish_doubles(&env, run)
}

#[no_mangle]
pub extern "system" fn Java_com_music_nova_playback_smart_TransitionPolicyRust_nativeAssessTransitionTier(
    env: JNIEnv,
    _: JObject,
    outgoing_bpm: jdouble,
    incoming_bpm: jdouble,
    outgoing_confidence: jdouble,
    incoming_confidence: jdouble,
    _advanced: jboolean,
) -> jdoubleArray {
    let run = std::panic::catch_unwind(|| -> Option<Vec<f64>> {
        let _ = _advanced != JNI_FALSE;
        Some(
            assess_transition_tier(
                outgoing_bpm,
                incoming_bpm,
                outgoing_confidence,
                incoming_confidence,
            )
            .to_vec(),
        )
    });
    finish_doubles(&env, run)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn octave_fold_and_stretch_epsilon() {
        assert_eq!(align_tempo_octave(126.0, 63.0), 126.0);
        assert_eq!(align_tempo_octave(80.0, 160.0), 80.0);
        assert!(stretch_reachable(120.0, 120.0 / 0.9));
        assert!(stretch_reachable(120.0, 120.0 / 1.25));
        assert!(!stretch_reachable(120.0, 120.0 / 0.89));
        assert!(!stretch_reachable(120.0, 120.0 / 1.26));
        assert!(!stretch_reachable(f64::NAN, 120.0));
    }

    #[test]
    fn tier_and_reason_ordering() {
        assert_eq!(
            assess_transition_tier(120.0, 125.0, 0.8, 0.7),
            [TIER_BEATMATCHED, 0.0, 0.7]
        );
        assert_eq!(
            assess_transition_tier(30.0, 250.0, 0.9, 0.9),
            [
                TIER_PLAIN_CROSSFADE,
                (REASON_OUTGOING_TEMPO | REASON_INCOMING_TEMPO) as f64,
                0.9
            ]
        );
        assert_eq!(
            assess_transition_tier(120.0, 120.0, 0.1, 0.15),
            [TIER_PLAIN_CROSSFADE, REASON_BEAT_CONFIDENCE as f64, 0.1]
        );
        assert_eq!(
            assess_transition_tier(90.0, 120.0, 0.4, 0.8),
            [
                TIER_DJ_ASSISTED,
                (REASON_TEMPO_DISTANCE | REASON_BEAT_CONFIDENCE) as f64,
                0.4
            ]
        );
    }

    #[test]
    fn audible_and_vocal_fraction() {
        let times = [0.0, 1.0, 2.0, 3.0, 4.0];
        let energies = [0.0, 0.5, 1.0, 1.0, 0.0];
        assert_eq!(
            audible_seconds_between(&times, &energies, 0.5, 3.5),
            Some(3.0)
        );
        assert_eq!(audible_seconds_between(&times, &energies, 3.0, 2.0), None);
        let out_m = [0.1, 0.5, 0.6, 0.1];
        let in_m = [0.0, 0.4, 0.2, 0.9];
        let t = [0.0, 1.0, 2.0, 3.0];
        assert_eq!(
            simultaneous_vocal_fraction(&out_m, &t, &in_m, &t, 0.0, 3.0, 0.0, 1.0),
            Some(0.25)
        );
    }

    #[test]
    fn mix_out_fallback_and_budget() {
        let ranked =
            rank_mix_out_candidates(&[], &[], &[], 175.0, 170.0, 0.0, 180.0, 0.0, 0.0, &[], &[])
                .unwrap();
        assert_eq!(ranked[0], 1.0);
        assert_eq!(ranked[1], 3.0);
        assert_eq!(ranked[2], FALLBACK_SRC_ENERGY_CLIFF);
        assert_eq!(ranked[7], FALLBACK_SRC_OUTRO_START);
        assert_eq!(ranked[12], FALLBACK_SRC_CONTENT_END);
    }
}
