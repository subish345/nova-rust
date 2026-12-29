//! Equalizer curve make-up attenuation and filter-section magnitude response.
//! Ported from `shared/src/commonMain/kotlin/com/music/nova/playback/EqualizerCurve.kt`.
//!
//! Runs only when a slider, tone-pad point, or preset changes — never on the audio thread.

use jni::objects::{JFloatArray, JObject};
use jni::sys::{jfloat, jfloatArray, jint};
use jni::JNIEnv;

const KIND_BELL: i32 = 0;
const KIND_LOW_SHELF: i32 = 1;
const KIND_HIGH_SHELF: i32 = 2;

const SLOTS: usize = 10;
const RESPONSE_POINTS: usize = 96;
const MAKEUP_FRACTION: f32 = 0.5;

const SLOT_TABLE: [(i32, f32); SLOTS] = [
    (KIND_LOW_SHELF, 60.0),
    (KIND_BELL, 150.0),
    (KIND_BELL, 400.0),
    (KIND_BELL, 1_000.0),
    (KIND_BELL, 2_500.0),
    (KIND_BELL, 6_000.0),
    (KIND_HIGH_SHELF, 14_000.0),
    (KIND_LOW_SHELF, 250.0),
    (KIND_BELL, 1_000.0),
    (KIND_HIGH_SHELF, 4_000.0),
];

/// Analog prototype magnitude response of one section in dB, preserving Kotlin's
/// exact f32-before-widening evaluation order (`hz / freq_hz` and `q * q` in f32).
fn section_gain_db(kind: i32, freq_hz: f32, gain_db: f32, q: f32, hz: f32) -> Option<f32> {
    if gain_db.abs() < 0.01_f32 {
        return Some(0.0);
    }
    let a = 10.0_f64.powf(gain_db as f64 / 40.0);
    let a2 = a * a;
    let x = (hz / freq_hz) as f64;
    let x2 = x * x;
    let qq = (q * q) as f64;
    let magnitude = match kind {
        KIND_BELL => {
            let flat = (1.0 - x2) * (1.0 - x2);
            ((flat + x2 * a2 / qq) / (flat + x2 / (a2 * qq))).sqrt()
        }
        KIND_LOW_SHELF => {
            let common = x2 * a / qq;
            a * (((a - x2) * (a - x2) + common) / ((1.0 - a * x2) * (1.0 - a * x2) + common)).sqrt()
        }
        KIND_HIGH_SHELF => {
            let common = x2 * a / qq;
            a * (((1.0 - a * x2) * (1.0 - a * x2) + common) / ((a - x2) * (a - x2) + common)).sqrt()
        }
        _ => return None,
    };
    Some((20.0 * magnitude.log10()) as f32)
}

fn response_frequency(point: usize) -> f32 {
    let fraction = point as f64 / (RESPONSE_POINTS - 1) as f64;
    (20.0 * 1_000.0_f64.powf(fraction)) as f32
}

fn preamp_for(gains_db: &[f32], qs: &[f32]) -> Option<f32> {
    if gains_db.len() != SLOTS || qs.len() != SLOTS {
        return None;
    }
    let mut peak = 0.0_f32;
    for point in 0..RESPONSE_POINTS {
        let hz = response_frequency(point);
        let mut sum = 0.0_f32;
        for (slot, &(kind, freq_hz)) in SLOT_TABLE.iter().enumerate() {
            sum += section_gain_db(kind, freq_hz, *gains_db.get(slot)?, *qs.get(slot)?, hz)?;
        }
        if sum > peak {
            peak = sum;
        }
    }
    Some(-peak * MAKEUP_FRACTION)
}

fn finish_single(env: &JNIEnv, result: std::thread::Result<Option<f32>>) -> jfloatArray {
    let produced = match result {
        Ok(Some(value)) => env.new_float_array(1).ok().and_then(|out| {
            env.set_float_array_region(&out, 0, &[value]).ok()?;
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
pub extern "system" fn Java_com_music_nova_playback_EqualizerCurveRust_nativePreampFor(
    env: JNIEnv,
    _: JObject,
    gains_db: JFloatArray,
    qs: JFloatArray,
) -> jfloatArray {
    let run = std::panic::catch_unwind(|| -> Option<f32> {
        let g_len = usize::try_from(env.get_array_length(&gains_db).ok()?).ok()?;
        let q_len = usize::try_from(env.get_array_length(&qs).ok()?).ok()?;
        if g_len != SLOTS || q_len != SLOTS {
            return None;
        }
        let mut gains = [0.0_f32; SLOTS];
        let mut q_vals = [0.0_f32; SLOTS];
        env.get_float_array_region(&gains_db, 0, &mut gains).ok()?;
        env.get_float_array_region(&qs, 0, &mut q_vals).ok()?;
        preamp_for(&gains, &q_vals)
    });
    finish_single(&env, run)
}

#[no_mangle]
pub extern "system" fn Java_com_music_nova_playback_EqualizerCurveRust_nativeSectionGainDb(
    env: JNIEnv,
    _: JObject,
    kind: jint,
    freq_hz: jfloat,
    gain_db: jfloat,
    q: jfloat,
    hz: jfloat,
) -> jfloatArray {
    let run = std::panic::catch_unwind(|| section_gain_db(kind, freq_hz, gain_db, q, hz));
    finish_single(&env, run)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flat_and_threshold_return_zero() {
        let gains = [0.0_f32; SLOTS];
        let qs = [0.707_f32; SLOTS];
        assert_eq!(preamp_for(&gains, &qs), Some(-0.0));
        assert_eq!(
            section_gain_db(KIND_BELL, 1_000.0, 0.009, 1.0, 1_000.0),
            Some(0.0)
        );
        assert_eq!(
            section_gain_db(KIND_BELL, 1_000.0, -0.0099, 1.0, 1_000.0),
            Some(0.0)
        );
        assert!(section_gain_db(KIND_BELL, 1_000.0, 0.01, 1.0, 1_000.0).unwrap() > 0.0);
        assert!(section_gain_db(99, 1_000.0, 3.0, 1.0, 1_000.0).is_none());
    }

    #[test]
    fn invalid_slot_lengths_rejected() {
        assert!(preamp_for(&[0.0; 9], &[1.0; 9]).is_none());
        assert!(preamp_for(&[0.0; 10], &[1.0; 7]).is_none());
    }

    #[test]
    fn bass_boost_produces_negative_half_peak_preamp() {
        let gains = [6.0, 4.0, 1.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        let qs = [1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.707, 0.707, 0.707];
        let preamp = preamp_for(&gains, &qs).unwrap();
        assert!(preamp < -3.0 && preamp > -6.0, "unexpected preamp={preamp}");
    }
}
