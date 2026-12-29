/*
 * Ported from Orchard (https://github.com/SFG5453/Orchard), merging its
 * TransitionPlanner.kt and WsolaPlanner.kt into one file.
 *
 * Copyright (C) 2026 SFG545 (original Orchard implementation)
 * Copyright (C) 2026 Kushagra Singh (NikoMusic adaptation)
 *
 * Orchard's original source is licensed under the GNU Affero General Public
 * License, version 3 or later. Per AGPLv3 section 13, this file is combined
 * here into NikoMusic -- a work licensed under the GNU General Public
 * License, version 3 or later -- and remains itself governed by the AGPLv3
 * as part of that combination.
 *
 * This program is distributed in the hope that it will be useful, but
 * WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See the GNU Affero
 * General Public License for more details.
 *
 * You should have received a copy of the GNU Affero General Public License
 * along with this program. If not, see <https://www.gnu.org/licenses/>.
 */

//! Full Automix transition planner, WSOLA phrase-switch planner, and spoken/live classifier.
//! Ported from `shared/src/commonMain/kotlin/com/music/nova/playback/smart/TransitionPlanner.kt`.
//!
//! No strings cross JNI for plans: styles, variants, reasons, and policy reason flags use
//! compact integer codes/bitmasks, and `KEY_INDEX` (`♯`/`♭`) + `sameAlbum` + `analysisReady`
//! are pre-resolved in Kotlin.

use crate::loop_mix::kotlin_round_to_int;
use crate::queue_timeline::finish_ints;
use crate::syllable_runs::read_jchars;
use crate::transition_policy::{
    align_tempo_octave, assess_transition_tier, finish_doubles, jvm_f64_cmp, kotlin_max,
    kotlin_min, or_zero, rank_mix_in_candidates, rank_mix_out_candidates, read_jdoubles,
    simultaneous_vocal_fraction, stretch_reachable, vocal_activity_between,
    FALLBACK_SRC_CONTENT_END, FALLBACK_SRC_ENERGY_CLIFF, FALLBACK_SRC_OUTRO_START, MAX_BPM,
    MAX_DISCARDED_MUSIC_SECONDS, MAX_INCOMING_RATE, MIN_BEATMATCH_CONFIDENCE, MIN_BPM,
    MIN_DJ_CONFIDENCE, MIN_INCOMING_RATE, OUT_TYPE_CONTENT_END, OUT_TYPE_ENERGY_CLIFF,
    OUT_TYPE_OUTRO_START, REASON_BEAT_CONFIDENCE, REASON_INCOMING_TEMPO, REASON_OUTGOING_TEMPO,
    REASON_TEMPO_DISTANCE, TIER_BEATMATCHED, TIER_PLAIN_CROSSFADE, VOCAL_ACTIVE_THRESHOLD,
};
use jni::objects::{JCharArray, JDoubleArray, JObject};
use jni::sys::{jboolean, jdoubleArray, jintArray, JNI_FALSE};
use jni::JNIEnv;

const AUTO_TRANSITION_MAX_BEATS: f64 = 16.0;
const AUTO_MIN_SECONDS: f64 = 4.0;
const AUTO_FAST_TRACK_MIN_SECONDS: f64 = 6.0;
const AUTO_TRANSITION_MAX_SECONDS: f64 = 12.0;
const AUTO_FALLBACK_SECONDS: f64 = 8.0;
const MIX_WINDOW_SECONDS: f64 = 30.0;
const MIN_SMART_DURATION_SECONDS: f64 = 45.0;
const MIN_INCOMING_CLEARANCE_SECONDS: f64 = 5.0;
const KICK_PRESENT: f64 = 0.5;
const MAX_INCOMING_SKIP_FRACTION: f64 = 0.25;
const PHRASE_BARS_SHORT: i32 = 8;
const PHRASE_BARS_LONG: i32 = 16;
const BEATS_PER_BAR: i32 = 4;
const MAX_PHRASE_OVERLAP_SECONDS: f64 = 64.0;
const MIN_FADE_BEATS: i32 = 4;
const MAX_FADE_BEATS: i32 = 16;
const MAX_OVERLAP_SECONDS: f64 = 16.0;
const ARRANGEMENT_OVERLAP_BEATS: f64 = 8.0;
const HANDOFF_FRACTION: f64 = 0.5;
const BED_POSITION: f64 = 0.5;
const DEFAULT_BASS_SWAP_FRACTION: f64 = 0.7;
const MAX_BASS_SWAP_FRACTION: f64 = 0.85;
const MIN_BASS_STRUCTURE_SCORE: f64 = 0.25;
const BASS_SWAP_MAX_SECONDS: f64 = 6.0;
const FILTER_SWEEP: f64 = 1.0;
const MIN_CLEARANCE_SECONDS: f64 = 5.0;
const VOCAL_CLASH_TOLERANCE: f64 = 0.05;
const VOCAL_CONFLICT_PROBABILITY: f64 = 0.62;
const MAX_ADVANCED_BEATS: i32 = 32;
const CALM_MAX_SECONDS: f64 = 16.0;
const ENERGY_WINDOW_BEATS: f64 = 8.0;
const CALM_ENERGY: f64 = 0.7;
const VOCAL_REROUTE_OVERLAP: f64 = 0.3;
const VOCAL_SAFE_FALLBACK_THRESHOLD: f64 = 0.18;
const VOCAL_MASK_MISSING_PROTECTION: f64 = 0.55;
const VOCAL_REROUTE_GAIN: f64 = 0.5;
const MAX_REROUTE_CANDIDATES: usize = 3;

// TransitionStyle ordinals.
const STYLE_EQUAL_POWER: i32 = 0;
const STYLE_GAPLESS: i32 = 1;
const STYLE_DJ_BLEND: i32 = 2;
const STYLE_DJ_FILTER: i32 = 3;

// FilterTransitionVariant ordinals (ECHO_RIDE = 2 is never selected by planner).
const VARIANT_SWEEP: i32 = 0;
const VARIANT_BASS_HANDOFF: i32 = 1;

// Policy reason bitmask (bits 0..=3 match transition_policy.rs; bit 4 is unmixable-pair).
const REASON_UNMIXABLE_PAIR: u32 = 1 << 4;

// CrossfadeMode ordinals.
const MODE_SMART: i32 = 1;

// Plan reason codes (mapped verbatim in TransitionPlannerRust.kt).
const R_NO_DURATION: i32 = 1;
const R_STANDARD: i32 = 2;
const R_BEFORE_STANDARD: i32 = 3;
const R_SHORT_DURATION_GUARD: i32 = 4;
const R_SAME_ALBUM_GAPLESS: i32 = 5;
const R_BEFORE_GAPLESS: i32 = 6;
const R_BLOCKED_SPEECH_OR_LIVE: i32 = 7;
const R_SMART_SHORT_CROSSFADE: i32 = 8;
const R_BEFORE_SHORT_CROSSFADE: i32 = 9;
const R_SMART_ANALYSIS_FALLBACK: i32 = 10;
const R_BEFORE_ANALYSIS_FALLBACK: i32 = 11;
const R_SMART_PLAIN_CROSSFADE: i32 = 12;
const R_BEFORE_PLAIN_CROSSFADE: i32 = 13;
const R_SMART_UNMIXABLE: i32 = 14;
const R_BEFORE_UNMIXABLE: i32 = 15;
const R_SMART_PHRASE_8: i32 = 16;
const R_BEFORE_PHRASE_8: i32 = 17;
const R_SMART_PHRASE_16: i32 = 18;
const R_BEFORE_PHRASE_16: i32 = 19;
const R_SMART_PHRASE_SWITCH: i32 = 20;
const R_BEFORE_PHRASE_SWITCH: i32 = 21;
const R_SMART_DURATION: i32 = 22;
const R_BEFORE_SMART_DURATION: i32 = 23;

// WSOLA refusal reason codes.
const W_REFUSE_OUTGOING_TEMPO: i32 = 1;
const W_REFUSE_INCOMING_TEMPO: i32 = 2;
const W_REFUSE_TEMPO_DISTANCE: i32 = 3;
const W_REFUSE_BEAT_CONFIDENCE: i32 = 4;
const W_REFUSE_POLICY: i32 = 5;
const W_REFUSE_MISSING_DURATION: i32 = 6;
const W_REFUSE_INCOMING_MIX_IN: i32 = 7;
const W_REFUSE_OVERLAP_TOO_LONG: i32 = 8;
const W_REFUSE_INCOMING_NO_INTRO: i32 = 9;
const W_REFUSE_INCOMING_TOO_SHORT: i32 = 10;
const W_REFUSE_INCOMING_NO_RUNWAY: i32 = 11;
const W_REFUSE_OUTGOING_TOO_SHORT: i32 = 12;
const W_REFUSE_OUTGOING_OVERLAP_OVERRUNS: i32 = 13;

// ---- Spoken-word and live-recording matcher (ASCII regex semantics) ----

fn is_regex_ws(u: u16) -> bool {
    matches!(u, 0x20 | 0x09 | 0x0A | 0x0B | 0x0C | 0x0D)
}

fn is_regex_word(u: u16) -> bool {
    matches!(u, 0x30..=0x39 | 0x41..=0x5A | 0x5F | 0x61..=0x7A)
}

fn is_regex_line_term(u: u16) -> bool {
    matches!(u, 0x0A | 0x0D | 0x85 | 0x2028 | 0x2029)
}

fn eq_ascii_icase(u: u16, lower: u8) -> bool {
    u8::try_from(u).is_ok_and(|b| b.to_ascii_lowercase() == lower)
}

fn starts_with_icase(slice: &[u16], word: &[u8]) -> bool {
    slice.len() >= word.len()
        && slice[..word.len()]
            .iter()
            .zip(word.iter())
            .all(|(&u, &b)| eq_ascii_icase(u, b))
}

fn match_keyword_with_boundary(slice: &[u16], keywords: &[&[u8]]) -> bool {
    for kw in keywords {
        if starts_with_icase(slice, kw) {
            let next = slice.get(kw.len()).copied();
            if next.is_none_or(|u| !is_regex_word(u)) {
                return true;
            }
        }
    }
    false
}

fn contains_spoken_word(units: &[u16]) -> bool {
    const WORDS: &[&[u8]] = &[b"podcast", b"episode", b"audiobook", b"concert"];
    for i in 0..units.len() {
        if i > 0 && is_regex_word(units[i - 1]) {
            continue;
        }
        if match_keyword_with_boundary(&units[i..], WORDS) {
            return true;
        }
    }
    false
}

fn is_end_with_optional_term(slice: &[u16]) -> bool {
    if slice.is_empty() {
        return true;
    }
    if slice.len() == 1 && is_regex_line_term(slice[0]) {
        return true;
    }
    slice.len() == 2 && slice[0] == 0x0D && slice[1] == 0x0A
}

fn contains_live_marker(units: &[u16]) -> bool {
    const FULL_KW: &[&[u8]] = &[
        b"at",
        b"from",
        b"in",
        b"on",
        b"version",
        b"session",
        b"recording",
        b"performance",
        b"edit",
    ];
    const ALBUM_KW: &[&[u8]] = &[b"at", b"from", b"in", b"on"];
    let lparen = b'(' as u16;
    let rparen = b')' as u16;
    let lbracket = b'[' as u16;
    let rbracket = b']' as u16;
    let colon = b':' as u16;

    // Branch 1: [(\[]\s*(?:[^)\]]*\s)?live(?:\s+(?:at|...)\b[^)\]]*)?\s*[)\]]
    for (i, &u) in units.iter().enumerate() {
        if u != lparen && u != lbracket {
            continue;
        }
        let mut close = i + 1;
        while close < units.len() && units[close] != rparen && units[close] != rbracket {
            close += 1;
        }
        if close >= units.len() {
            continue;
        }
        let inner = &units[i + 1..close];
        let mut p = 0usize;
        while p + 4 <= inner.len() {
            let preceded_ok = p == 0 || is_regex_ws(inner[p - 1]);
            if preceded_ok && starts_with_icase(&inner[p..], b"live") {
                let q = p + 4;
                if inner[q..].iter().copied().all(is_regex_ws) {
                    return true;
                }
                if q < inner.len() && is_regex_ws(inner[q]) {
                    let mut k = q;
                    while k < inner.len() && is_regex_ws(inner[k]) {
                        k += 1;
                    }
                    if match_keyword_with_boundary(&inner[k..], FULL_KW) {
                        return true;
                    }
                }
            }
            p += 1;
        }
    }

    // Branch 2: [-–—]\s*live(?:\s+(?:at|...)\b.*)?\s*$
    for (i, &u) in units.iter().enumerate() {
        if !matches!(u, 0x002D | 0x2013 | 0x2014) {
            continue;
        }
        let mut p = i + 1;
        while p < units.len() && is_regex_ws(units[p]) {
            p += 1;
        }
        if !starts_with_icase(&units[p..], b"live") {
            continue;
        }
        let q = p + 4;
        // Option B: only \s* before $ (EOF or single trailing line terminator).
        let mut tail = q;
        while tail < units.len() && is_regex_ws(units[tail]) {
            tail += 1;
        }
        if is_end_with_optional_term(&units[tail..]) {
            return true;
        }
        // Option A: \s+ keyword \b .* \s* $ (`.` rejects line terminators).
        if q < units.len() && is_regex_ws(units[q]) {
            let mut k = q;
            while k < units.len() && is_regex_ws(units[k]) {
                k += 1;
            }
            for kw in FULL_KW {
                if starts_with_icase(&units[k..], kw) {
                    let after_kw = k + kw.len();
                    if units.get(after_kw).is_none_or(|&c| !is_regex_word(c)) {
                        let rest = &units[after_kw..];
                        // Allow optional single trailing line terminator for `$`, then any `\s*`,
                        // and reject line terminators inside `.*`.
                        let mut body_end = if rest.len() >= 2
                            && rest[rest.len() - 2] == 0x0D
                            && rest[rest.len() - 1] == 0x0A
                        {
                            rest.len() - 2
                        } else if rest.last().copied().is_some_and(is_regex_line_term) {
                            rest.len() - 1
                        } else {
                            rest.len()
                        };
                        while body_end > 0 && is_regex_ws(rest[body_end - 1]) {
                            body_end -= 1;
                        }
                        if !rest[..body_end].iter().copied().any(is_regex_line_term) {
                            return true;
                        }
                    }
                }
            }
        }
    }

    // Branch 3: ^\s*live\s*(?::|\s(?:at|from|in|on)\b)
    let mut p = 0usize;
    while p < units.len() && is_regex_ws(units[p]) {
        p += 1;
    }
    if starts_with_icase(&units[p..], b"live") {
        let after_live = p + 4;
        let mut q = after_live;
        while q < units.len() && is_regex_ws(units[q]) {
            q += 1;
        }
        if units.get(q) == Some(&colon) {
            return true;
        }
        if q > after_live && match_keyword_with_boundary(&units[q..], ALBUM_KW) {
            return true;
        }
    }

    false
}

fn is_spoken_or_live(title: &[u16], artist: &[u16], album: &[u16]) -> bool {
    if contains_spoken_word(title) || contains_spoken_word(artist) || contains_spoken_word(album) {
        return true;
    }
    // Never match bare artist "Live".
    contains_live_marker(title) || contains_live_marker(album)
}

// ---- Core numeric data types & helpers ----

#[derive(Clone, Debug)]
struct PlanOut {
    should_start: bool,
    marker_visible: bool,
    blocked: bool,
    reason_code: i32,
    transition_start: f64,
    transition_end: f64,
    fade_seconds: f64,
    style: i32,
    incoming_cue_time: f64,
    incoming_handoff_time: f64,
    incoming_playback_rate: f64,
    outgoing_playback_rate: f64,
    handoff_start_seconds: f64,
    handoff_duration: f64,
    pickup_seconds: f64,
    transition_beats: i32,
    bass_swap: bool,
    handoff_fraction: f64,
    bed_position: f64,
    bass_swap_fraction: f64,
    filter_sweep: f64,
    filter_variant: i32,
    vocal_overlap: f64,
    outgoing_bpm: f64,
    incoming_bpm: f64,
    beat_seconds: f64,
    phase_lock: bool,
    echo_seconds: f64,
    policy_reason_mask: u32,
}

impl Default for PlanOut {
    fn default() -> Self {
        Self {
            should_start: false,
            marker_visible: false,
            blocked: false,
            reason_code: 0,
            transition_start: 0.0,
            transition_end: 0.0,
            fade_seconds: 0.0,
            style: STYLE_EQUAL_POWER,
            incoming_cue_time: 0.0,
            incoming_handoff_time: 0.0,
            incoming_playback_rate: 1.0,
            outgoing_playback_rate: 1.0,
            handoff_start_seconds: 0.0,
            handoff_duration: 0.0,
            pickup_seconds: 0.0,
            transition_beats: 0,
            bass_swap: false,
            handoff_fraction: HANDOFF_FRACTION,
            bed_position: BED_POSITION,
            bass_swap_fraction: DEFAULT_BASS_SWAP_FRACTION,
            filter_sweep: 0.0,
            filter_variant: VARIANT_SWEEP,
            vocal_overlap: 0.0,
            outgoing_bpm: 0.0,
            incoming_bpm: 0.0,
            beat_seconds: 0.0,
            phase_lock: false,
            echo_seconds: 0.0,
            policy_reason_mask: 0,
        }
    }
}

impl PlanOut {
    fn blocked(reason_code: i32, transition_start: f64, transition_end: f64) -> Self {
        Self {
            blocked: true,
            reason_code,
            transition_start,
            transition_end,
            ..Self::default()
        }
    }

    fn encode(&self) -> Vec<f64> {
        vec![
            1.0,
            if self.should_start { 1.0 } else { 0.0 },
            if self.marker_visible { 1.0 } else { 0.0 },
            if self.blocked { 1.0 } else { 0.0 },
            self.reason_code as f64,
            self.transition_start,
            self.transition_end,
            self.fade_seconds,
            self.style as f64,
            self.incoming_cue_time,
            self.incoming_handoff_time,
            self.incoming_playback_rate,
            self.outgoing_playback_rate,
            self.handoff_start_seconds,
            self.handoff_duration,
            self.pickup_seconds,
            self.transition_beats as f64,
            if self.bass_swap { 1.0 } else { 0.0 },
            self.handoff_fraction,
            self.bed_position,
            self.bass_swap_fraction,
            self.filter_sweep,
            self.filter_variant as f64,
            self.vocal_overlap,
            self.outgoing_bpm,
            self.incoming_bpm,
            self.beat_seconds,
            if self.phase_lock { 1.0 } else { 0.0 },
            self.echo_seconds,
            self.policy_reason_mask as f64,
        ]
    }
}

struct AnalysisInput<'a> {
    bpm: f64,
    beat_interval: f64,
    beat_confidence: f64,
    duration: f64,
    content_end_time: f64,
    mix_in_time: f64,
    mix_out_time: f64,
    intro_end_time: f64,
    outro_start_time: f64,
    audible_start_time: Option<f64>,
    pickup_time: Option<f64>,
    first_beat: f64,
    vocal_probability: f64,
    trusted_key_idx: i32,
    trusted_key_mode: i32,
    ready_for_track: bool,
    downbeats: &'a [f64],
    phrase_boundaries: &'a [f64],
    energy_times: &'a [f64],
    energy_vals: &'a [f64],
    low_times: &'a [f64],
    low_vals: &'a [f64],
    vocal_mask: &'a [f64],
    mix_in_times: &'a [f64],
    mix_in_scores: &'a [f64],
    mix_in_types: Vec<i32>,
    mix_out_times: &'a [f64],
    mix_out_scores: &'a [f64],
    mix_out_types: Vec<i32>,
}

struct RankedOutItem {
    time: f64,
    out_type: i32,
}

#[derive(Clone, Copy)]
struct WsolaPlanned {
    tier: f64,
    beat_confidence: f64,
    mix_out_type: i32,
    vocal_clash: bool,
    transition_start: f64,
    transition_end: f64,
    overlap_seconds: f64,
    beats: i32,
    fade_beats: i32,
    handoff_fraction: f64,
    bed_position: f64,
    bass_swap_fraction: f64,
    filter_sweep: f64,
    outgoing_bpm: f64,
    incoming_bpm: f64,
    stretch_ratio: f64,
    incoming_cue_time: f64,
    incoming_drop_time: f64,
    incoming_handoff_time: f64,
    incoming_resume_time: f64,
}

struct PairTraits {
    tempo_far: bool,
    key_clash: bool,
    vocal_conflict: bool,
    phase_lockable: bool,
    outgoing_grid: bool,
    outgoing_mean_energy: f64,
    incoming_mean_energy: f64,
}

#[inline]
fn clamp_tp(value: f64, lo: f64, hi: f64) -> f64 {
    if value.is_finite() {
        kotlin_max(lo, kotlin_min(hi, value))
    } else {
        lo
    }
}

#[inline]
fn nonzero(value: f64) -> Option<f64> {
    (value != 0.0).then_some(value)
}

#[inline]
fn round_rate(rate: f64) -> f64 {
    kotlin_round_to_int(rate * 10_000.0) as f64 / 10_000.0
}

#[inline]
fn incoming_rate_for(media_ratio: f64) -> f64 {
    round_rate(clamp_tp(media_ratio, MIN_INCOMING_RATE, MAX_INCOMING_RATE))
}

#[inline]
fn is_vocal_clash(out_act: Option<f64>, in_act: Option<f64>) -> bool {
    matches!((out_act, in_act), (Some(a), Some(b)) if a >= VOCAL_ACTIVE_THRESHOLD && b >= VOCAL_ACTIVE_THRESHOLD)
}

fn normalized_tempo_ratio(current_bpm: f64, next_bpm: f64) -> f64 {
    if current_bpm <= 0.0 || next_bpm <= 0.0 || !current_bpm.is_finite() || !next_bpm.is_finite() {
        return 1.0;
    }
    let mut ratio = next_bpm / current_bpm;
    if !ratio.is_finite() || ratio <= 0.0 {
        return 1.0;
    }
    while ratio > 1.5 {
        ratio /= 2.0;
    }
    while ratio < 0.67 {
        ratio *= 2.0;
    }
    ratio
}

fn has_trusted_key(a: &AnalysisInput<'_>) -> bool {
    a.trusted_key_idx >= 0
}

fn key_distance(l: &AnalysisInput<'_>, r: &AnalysisInput<'_>) -> Option<i32> {
    if l.trusted_key_idx < 0 || r.trusted_key_idx < 0 {
        return None;
    }
    let pitch = ((l.trusted_key_idx - r.trusted_key_idx + 12) % 12)
        .min((r.trusted_key_idx - l.trusted_key_idx + 12) % 12);
    let mode_pen = if l.trusted_key_mode >= 0
        && r.trusted_key_mode >= 0
        && l.trusted_key_mode != r.trusted_key_mode
    {
        1
    } else {
        0
    };
    Some(pitch + mode_pen)
}

fn harmonically_compatible(l: &AnalysisInput<'_>, r: &AnalysisInput<'_>) -> bool {
    if l.trusted_key_idx < 0 || r.trusted_key_idx < 0 {
        return false;
    }
    let dist = ((l.trusted_key_idx - r.trusted_key_idx + 12) % 12)
        .min((r.trusted_key_idx - l.trusted_key_idx + 12) % 12);
    if l.trusted_key_mode >= 0
        && r.trusted_key_mode >= 0
        && l.trusted_key_mode != r.trusted_key_mode
    {
        return dist <= 1;
    }
    dist <= 2 || dist == 5
}

fn incoming_start_point(a: &AnalysisInput<'_>) -> f64 {
    for v in [a.audible_start_time, a.pickup_time, Some(a.first_beat)]
        .into_iter()
        .flatten()
    {
        if v.is_finite() && v >= 0.0 {
            return v;
        }
    }
    0.0
}

fn audible_start_of(a: &AnalysisInput<'_>) -> f64 {
    let first_beat = (a.first_beat.is_finite() && a.first_beat > 0.0).then_some(a.first_beat);
    let mut best: Option<f64> = None;
    for v in [a.audible_start_time, a.pickup_time, first_beat]
        .into_iter()
        .flatten()
    {
        if v.is_finite() && v >= 0.0 {
            best = Some(match best {
                None => v,
                Some(prev) => kotlin_min(prev, v),
            });
        }
    }
    best.unwrap_or(0.0)
}

fn nearest_value(values: &[f64], target: f64, tolerance: f64) -> Option<f64> {
    let mut best: Option<(f64, f64)> = None;
    for &v in values {
        if !v.is_finite() {
            continue;
        }
        let d = (v - target).abs();
        if d <= tolerance && best.is_none_or(|(_, bd)| d < bd) {
            best = Some((v, d));
        }
    }
    best.map(|(v, _)| v)
}

fn nearest_timed_value(values: &[f64], target: f64, tolerance: f64, minimum: f64) -> Option<f64> {
    let mut best: Option<(f64, f64)> = None;
    for &v in values {
        if !v.is_finite() || v < minimum {
            continue;
        }
        let d = (v - target).abs();
        if d <= tolerance && best.is_none_or(|(_, bd)| d < bd) {
            best = Some((v, d));
        }
    }
    best.map(|(v, _)| v)
}

fn timed_value_near_or_before(
    values: &[f64],
    target: f64,
    tolerance: f64,
    minimum: f64,
) -> Option<f64> {
    let mut best: Option<f64> = None;
    for &v in values {
        if !v.is_finite() || v < minimum || v > target || target - v > tolerance {
            continue;
        }
        if best.is_none_or(|prev| jvm_f64_cmp(v, prev) == std::cmp::Ordering::Greater) {
            best = Some(v);
        }
    }
    best
}

fn nearest_at_or_before(values: &[f64], target: f64) -> Option<f64> {
    let mut best: Option<f64> = None;
    for &v in values {
        if !v.is_finite() || v < 0.0 || v > target {
            continue;
        }
        if best.is_none_or(|prev| jvm_f64_cmp(v, prev) == std::cmp::Ordering::Greater) {
            best = Some(v);
        }
    }
    best
}

fn beat_interval_or_bpm(a: &AnalysisInput<'_>, fallback: f64) -> f64 {
    let bi = or_zero(a.beat_interval);
    if bi > 0.0 {
        bi
    } else if or_zero(a.bpm) > 0.0 {
        60.0 / a.bpm
    } else {
        fallback
    }
}

fn aligned_transition_start(
    a: &AnalysisInput<'_>,
    target: f64,
    end: f64,
    prefer_earlier: bool,
    minimum: f64,
) -> f64 {
    let interval = beat_interval_or_bpm(a, 0.0);
    let phrase_tol = kotlin_max(1.0, interval * 4.0);
    let downbeat_tol = kotlin_max(0.75, interval * 2.0);
    let phrase = if prefer_earlier {
        timed_value_near_or_before(a.phrase_boundaries, target, phrase_tol, minimum)
    } else {
        nearest_timed_value(a.phrase_boundaries, target, phrase_tol, minimum)
    };
    let downbeat = if prefer_earlier {
        timed_value_near_or_before(a.downbeats, target, downbeat_tol, minimum)
    } else {
        nearest_timed_value(a.downbeats, target, downbeat_tol, minimum)
    };
    clamp_tp(phrase.or(downbeat).unwrap_or(target), minimum, end)
}

fn latest_incoming_cue(length: f64) -> f64 {
    if length.is_finite() && length > 0.0 {
        length * MAX_INCOMING_SKIP_FRACTION
    } else {
        f64::INFINITY
    }
}

fn ranked_mix_ins(a: &AnalysisInput<'_>) -> Option<Vec<f64>> {
    let raw = rank_mix_in_candidates(
        a.mix_in_times,
        a.mix_in_scores,
        &a.mix_in_types,
        a.beat_interval,
        a.bpm,
        audible_start_of(a),
        a.downbeats,
        a.energy_times,
        a.vocal_mask,
    )?;
    if raw.len() < 2 || raw[0] != 1.0 {
        return None;
    }
    let count = raw[1] as usize;
    let mut times = Vec::new();
    times.try_reserve_exact(count).ok()?;
    for i in 0..count {
        let idx = *raw.get(2 + i * 2)? as usize;
        times.push(*a.mix_in_times.get(idx)?);
    }
    Some(times)
}

fn ranked_mix_outs(
    a: &AnalysisInput<'_>,
    content_end: f64,
    duration: f64,
) -> Option<Vec<RankedOutItem>> {
    let raw = rank_mix_out_candidates(
        a.mix_out_times,
        a.mix_out_scores,
        &a.mix_out_types,
        a.mix_out_time,
        a.outro_start_time,
        a.content_end_time,
        a.duration,
        content_end,
        duration,
        a.energy_times,
        a.energy_vals,
    )?;
    if raw.len() < 2 || raw[0] != 1.0 {
        return None;
    }
    let count = raw[1] as usize;
    let mut out = Vec::new();
    out.try_reserve_exact(count).ok()?;
    for i in 0..count {
        let base = 2 + i * 5;
        let src = *raw.get(base)?;
        let time = *raw.get(base + 1)?;
        let out_type = if src == FALLBACK_SRC_ENERGY_CLIFF {
            OUT_TYPE_ENERGY_CLIFF
        } else if src == FALLBACK_SRC_OUTRO_START {
            OUT_TYPE_OUTRO_START
        } else if src == FALLBACK_SRC_CONTENT_END {
            OUT_TYPE_CONTENT_END
        } else {
            *a.mix_out_types.get(src as usize)?
        };
        out.push(RankedOutItem { time, out_type });
    }
    Some(out)
}

fn incoming_cue_point(a: &AnalysisInput<'_>, latest: f64) -> Option<f64> {
    let ranked = ranked_mix_ins(a)?;
    if let Some(&time) = ranked.iter().find(|&&t| t <= latest) {
        return Some(time);
    }
    let interval = beat_interval_or_bpm(a, 0.0);
    let within = |time: f64| -> f64 {
        if time <= latest {
            time
        } else {
            nearest_at_or_before(a.downbeats, latest).unwrap_or(latest)
        }
    };
    if a.mix_in_time.is_finite() && a.mix_in_time > 0.0 {
        let snapped = nearest_timed_value(
            a.downbeats,
            a.mix_in_time,
            kotlin_max(0.5, interval * 2.0),
            0.0,
        )
        .unwrap_or(a.mix_in_time);
        return Some(within(snapped));
    }
    let pickup = kotlin_max(
        0.0,
        nonzero(or_zero(a.intro_end_time))
            .or_else(|| {
                nonzero(or_zero(
                    a.audible_start_time.or(a.pickup_time).unwrap_or(0.0),
                ))
            })
            .unwrap_or_else(|| or_zero(a.first_beat)),
    );
    let duration = nonzero(or_zero(a.duration)).unwrap_or(300.0);
    if pickup > 0.0 && pickup < duration - 10.0 {
        if let Some(&db) = a.downbeats.iter().find(|&&t| t >= pickup) {
            return Some(within(db));
        }
    }
    if a.phrase_boundaries.len() > 1 && a.phrase_boundaries[1] > 4.0 {
        return Some(within(a.phrase_boundaries[1]));
    }
    if a.downbeats.len() >= 8 {
        let idx = 8usize.min(a.downbeats.len() - 1);
        return Some(within(or_zero(*a.downbeats.get(idx)?)));
    }
    Some(within(pickup))
}

fn incoming_mix_in_point(a: &AnalysisInput<'_>, latest: f64) -> Option<Option<f64>> {
    let beat_seconds = beat_interval_or_bpm(a, 0.0);
    let tolerance = kotlin_max(0.5, beat_seconds * 2.0);
    let ranked = ranked_mix_ins(a)?;
    let target = ranked
        .iter()
        .copied()
        .find(|&t| t <= latest && t.is_finite() && t > 0.0)
        .or_else(|| {
            (a.mix_in_time.is_finite() && a.mix_in_time > 0.0 && a.mix_in_time <= latest)
                .then_some(a.mix_in_time)
        });
    let Some(t) = target else {
        return Some(None);
    };
    let snapped = nearest_value(a.downbeats, t, tolerance)
        .filter(|&v| v <= latest)
        .unwrap_or(t);
    Some(Some(snapped))
}

fn cap_incoming_skip(mut plan: PlanOut, next: &AnalysisInput<'_>, next_length: f64) -> PlanOut {
    let latest = latest_incoming_cue(next_length);
    if plan.incoming_cue_time <= latest {
        return plan;
    }
    let beat = beat_interval_or_bpm(next, 0.0);
    let over = plan.incoming_cue_time - latest;
    let shift = if beat > 0.0 {
        (over / (4.0 * beat)).ceil() * 4.0 * beat
    } else {
        over
    };
    let cue = kotlin_max(0.0, plan.incoming_cue_time - shift);
    let moved = plan.incoming_cue_time - cue;
    plan.incoming_cue_time = cue;
    plan.incoming_handoff_time = kotlin_max(cue, plan.incoming_handoff_time - moved);
    plan
}

fn average_energy(times: &[f64], vals: &[f64], from: f64, until: f64) -> Option<f64> {
    if until <= from || times.len() != vals.len() {
        return None;
    }
    // Lower-bound binary search matching Kotlin `binarySearchBy(from) { it.time }`.
    let mut low = 0usize;
    let mut high = times.len();
    while low < high {
        let mid = (low + high) >> 1;
        if jvm_f64_cmp(times[mid], from) == std::cmp::Ordering::Less {
            low = mid + 1;
        } else {
            high = mid;
        }
    }
    let mut idx = low;
    let mut sum = 0.0;
    let mut count = 0usize;
    while idx < times.len() && times[idx] < until {
        let t = times[idx];
        let e = vals[idx];
        idx += 1;
        if t.is_finite() && e.is_finite() && e >= 0.0 {
            sum += e;
            count += 1;
        }
    }
    (count > 0).then(|| sum / count as f64)
}

fn low_energy_reference(vals: &[f64]) -> Option<Option<f64>> {
    let mut sorted = Vec::new();
    for &e in vals {
        if e.is_finite() && e >= 0.0 {
            sorted.try_reserve(1).ok()?;
            sorted.push(e);
        }
    }
    if sorted.is_empty() {
        return Some(None);
    }
    sorted.sort_by(|&a, &b| jvm_f64_cmp(a, b));
    let idx = ((sorted.len() - 1) as f64 * 0.9) as usize;
    let upper = *sorted.get(idx)?;
    let last = *sorted.last()?;
    let reference = kotlin_max(upper, last * 0.25);
    Some((reference > 1e-9).then_some(reference))
}

fn low_energy_resolution(times: &[f64]) -> Option<f64> {
    if times.len() < 2 {
        return Some(0.0);
    }
    let mut gaps = Vec::new();
    for pair in times.windows(2) {
        let g = pair[1] - pair[0];
        if g.is_finite() && g > 0.0 {
            gaps.try_reserve(1).ok()?;
            gaps.push(g);
        }
    }
    if gaps.is_empty() {
        return Some(0.0);
    }
    gaps.sort_by(|&a, &b| jvm_f64_cmp(a, b));
    Some(*gaps.get(gaps.len() / 2)?)
}

fn low_energy_change(
    times: &[f64],
    vals: &[f64],
    reference: Option<f64>,
    at: f64,
    window: f64,
) -> Option<f64> {
    let ref_val = reference?;
    if times.is_empty() || window <= 0.0 {
        return None;
    }
    let before = average_energy(times, vals, at - window, at)?;
    let after = average_energy(times, vals, at, at + window)?;
    Some((after / ref_val).clamp(0.0, 1.5) - (before / ref_val).clamp(0.0, 1.5))
}

#[allow(clippy::too_many_arguments)]
fn bass_swap_fraction_for(
    out_a: &AnalysisInput<'_>,
    in_a: &AnalysisInput<'_>,
    transition_start: f64,
    incoming_cue_time: f64,
    out_beat_sec: f64,
    in_beat_sec: f64,
    overlap_seconds: f64,
    overlap_beats: i32,
) -> Option<f64> {
    if overlap_seconds <= 0.0 {
        return Some(DEFAULT_BASS_SWAP_FRACTION);
    }
    let latest_fraction = kotlin_min(
        MAX_BASS_SWAP_FRACTION,
        BASS_SWAP_MAX_SECONDS / overlap_seconds,
    )
    .clamp(0.0, 1.0);
    let prior = kotlin_min(DEFAULT_BASS_SWAP_FRACTION, latest_fraction);
    if overlap_beats < 2 {
        return Some(prior);
    }
    let earliest_fraction = kotlin_min(HANDOFF_FRACTION, latest_fraction);
    let earliest_beat = ((earliest_fraction * overlap_beats as f64 - 1e-9).ceil() as i32)
        .clamp(1, overlap_beats - 1);
    let latest_beat = ((latest_fraction * overlap_beats as f64 + 1e-9).floor() as i32)
        .clamp(earliest_beat, overlap_beats - 1);

    let mut fallback_beat = earliest_beat;
    let mut best_fb_dist = (earliest_beat as f64 / overlap_beats as f64 - prior).abs();
    let mut best_fb_mod = if earliest_beat % 4 == 0 { 0 } else { 1 };
    for beat in (earliest_beat + 1)..=latest_beat {
        let d = (beat as f64 / overlap_beats as f64 - prior).abs();
        let m = if beat % 4 == 0 { 0 } else { 1 };
        let cmp = jvm_f64_cmp(d, best_fb_dist).then_with(|| m.cmp(&best_fb_mod));
        if cmp == std::cmp::Ordering::Less {
            fallback_beat = beat;
            best_fb_dist = d;
            best_fb_mod = m;
        }
    }

    let out_ref = low_energy_reference(out_a.low_vals)?;
    let in_ref = low_energy_reference(in_a.low_vals)?;
    let out_win = kotlin_max(out_beat_sec, low_energy_resolution(out_a.low_times)? * 1.1);
    let in_win = kotlin_max(in_beat_sec, low_energy_resolution(in_a.low_times)? * 1.1);

    let mut strongest: Option<(i32, f64, i32, f64)> = None;
    for beat in earliest_beat..=latest_beat {
        let out_at = transition_start + beat as f64 * out_beat_sec;
        let in_at = incoming_cue_time + beat as f64 * in_beat_sec;
        let in_ch = low_energy_change(in_a.low_times, in_a.low_vals, in_ref, in_at, in_win);
        let out_ch = low_energy_change(out_a.low_times, out_a.low_vals, out_ref, out_at, out_win);
        if in_ch.is_none() && out_ch.is_none() {
            continue;
        }
        let score = in_ch.unwrap_or(0.0) - out_ch.unwrap_or(0.0);
        let m = if beat % 4 == 0 { 1 } else { 0 };
        let neg_dist = -(beat as f64 / overlap_beats as f64 - prior).abs();
        let replace = match strongest {
            None => true,
            Some((_, bs, bm, bd)) => {
                jvm_f64_cmp(score, bs)
                    .then_with(|| m.cmp(&bm))
                    .then_with(|| jvm_f64_cmp(neg_dist, bd))
                    == std::cmp::Ordering::Greater
            }
        };
        if replace {
            strongest = Some((beat, score, m, neg_dist));
        }
    }

    let chosen_beat = match strongest {
        Some((beat, score, _, _)) if score >= MIN_BASS_STRUCTURE_SCORE => beat,
        _ => fallback_beat,
    };
    Some(chosen_beat as f64 / overlap_beats as f64)
}

fn planned_vocal_overlap(
    out_a: &AnalysisInput<'_>,
    in_a: &AnalysisInput<'_>,
    transition_start: f64,
    transition_end: f64,
    incoming_cue_time: f64,
    incoming_playback_rate: f64,
) -> f64 {
    let span = transition_end - transition_start;
    if span <= 0.0 || !span.is_finite() {
        return 0.0;
    }
    let rate = if incoming_playback_rate.is_finite() && incoming_playback_rate > 0.0 {
        incoming_playback_rate
    } else {
        1.0
    };
    simultaneous_vocal_fraction(
        out_a.vocal_mask,
        out_a.energy_times,
        in_a.vocal_mask,
        in_a.energy_times,
        transition_start,
        transition_end,
        incoming_cue_time,
        rate,
    )
    .unwrap_or(0.0)
}

/// Requires `energy.is_finite() && energy >= 0.0` (differs from `QueueBuilder.meanEnergy`).
fn mean_energy(vals: &[f64]) -> f64 {
    let mut sum = 0.0;
    let mut count = 0usize;
    for &e in vals {
        if e.is_finite() && e >= 0.0 {
            sum += e;
            count += 1;
        }
    }
    if count > 0 {
        sum / count as f64
    } else {
        0.0
    }
}

fn build_pair_traits(out_a: &AnalysisInput<'_>, in_a: &AnalysisInput<'_>) -> PairTraits {
    let cur_bpm = or_zero(out_a.bpm);
    let nxt_bpm = or_zero(in_a.bpm);
    let tempo_far = cur_bpm > 0.0 && nxt_bpm > 0.0 && !stretch_reachable(cur_bpm, nxt_bpm);
    let key_clash =
        has_trusted_key(out_a) && has_trusted_key(in_a) && !harmonically_compatible(out_a, in_a);
    let vocal_conflict = out_a.vocal_probability >= VOCAL_CONFLICT_PROBABILITY
        && in_a.vocal_probability >= VOCAL_CONFLICT_PROBABILITY;
    let phase_lockable = cur_bpm > 0.0
        && nxt_bpm > 0.0
        && !tempo_far
        && or_zero(out_a.beat_confidence) >= MIN_BEATMATCH_CONFIDENCE
        && or_zero(in_a.beat_confidence) >= MIN_BEATMATCH_CONFIDENCE;
    let outgoing_grid = cur_bpm > 0.0 && or_zero(out_a.beat_confidence) >= MIN_DJ_CONFIDENCE;
    PairTraits {
        tempo_far,
        key_clash,
        vocal_conflict,
        phase_lockable,
        outgoing_grid,
        outgoing_mean_energy: mean_energy(out_a.energy_vals),
        incoming_mean_energy: mean_energy(in_a.energy_vals),
    }
}

fn is_unmixable_pair(out_a: &AnalysisInput<'_>, in_a: &AnalysisInput<'_>) -> bool {
    let cur_bpm = or_zero(out_a.bpm);
    let nxt_bpm = or_zero(in_a.bpm);
    if cur_bpm <= 0.0 || nxt_bpm <= 0.0 {
        return false;
    }
    if stretch_reachable(cur_bpm, nxt_bpm) {
        return false;
    }
    let key_clash =
        has_trusted_key(out_a) && has_trusted_key(in_a) && !harmonically_compatible(out_a, in_a);
    let vocal_conflict = out_a.vocal_probability >= VOCAL_CONFLICT_PROBABILITY
        && in_a.vocal_probability >= VOCAL_CONFLICT_PROBABILITY;
    key_clash || vocal_conflict
}

fn fallback_variant_for(
    out_a: &AnalysisInput<'_>,
    in_a: &AnalysisInput<'_>,
    exit_at: f64,
    beat_seconds: f64,
) -> Option<i32> {
    let window = ENERGY_WINDOW_BEATS
        * if beat_seconds > 0.0 {
            beat_seconds
        } else {
            0.5
        };
    let entry = incoming_start_point(in_a);
    let Some(out_ref) = low_energy_reference(out_a.low_vals)? else {
        return Some(VARIANT_SWEEP);
    };
    let Some(in_ref) = low_energy_reference(in_a.low_vals)? else {
        return Some(VARIANT_SWEEP);
    };
    let Some(out_avg) = average_energy(out_a.low_times, out_a.low_vals, exit_at - window, exit_at)
    else {
        return Some(VARIANT_SWEEP);
    };
    let Some(in_avg) = average_energy(in_a.low_times, in_a.low_vals, entry, entry + window) else {
        return Some(VARIANT_SWEEP);
    };
    Some(
        if out_avg / out_ref >= KICK_PRESENT && in_avg / in_ref >= KICK_PRESENT {
            VARIANT_BASS_HANDOFF
        } else {
            VARIANT_SWEEP
        },
    )
}

fn energy_scale(
    out_a: &AnalysisInput<'_>,
    in_a: &AnalysisInput<'_>,
    traits: &PairTraits,
    exit_at: f64,
    beat_seconds: f64,
) -> f64 {
    if beat_seconds <= 0.0
        || traits.outgoing_mean_energy <= 0.0
        || traits.incoming_mean_energy <= 0.0
    {
        return 1.0;
    }
    let window = ENERGY_WINDOW_BEATS * beat_seconds;
    let entry = incoming_start_point(in_a);
    let Some(out_avg) = average_energy(
        out_a.energy_times,
        out_a.energy_vals,
        exit_at - window,
        exit_at,
    ) else {
        return 1.0;
    };
    let Some(in_avg) = average_energy(in_a.energy_times, in_a.energy_vals, entry, entry + window)
    else {
        return 1.0;
    };
    if out_avg / traits.outgoing_mean_energy < CALM_ENERGY
        && in_avg / traits.incoming_mean_energy < CALM_ENERGY
    {
        2.0
    } else {
        1.0
    }
}

/// Uses IEEE 754 `round_ties_even()` matching `kotlin.math.round()`, NOT `Math.round`,
/// plus exact `1e-6` epsilons from `TransitionPlanner.kt:1259-1265`.
fn whole_bars(seconds: f64, beat_seconds: f64, maximum: f64) -> f64 {
    if beat_seconds <= 0.0 {
        return seconds;
    }
    let bar = 4.0 * beat_seconds;
    let mut bars = (seconds / bar).round_ties_even();
    if bars * bar > maximum + 1e-6 {
        bars = (maximum / bar + 1e-6).floor();
    }
    if bars >= 1.0 {
        bars * bar
    } else {
        seconds
    }
}

fn on_downbeat_before(a: &AnalysisInput<'_>, time: f64, tolerance: f64) -> f64 {
    timed_value_near_or_before(a.downbeats, time, tolerance, 0.0).unwrap_or(time)
}

fn adaptive_overlap(
    out_a: &AnalysisInput<'_>,
    in_a: &AnalysisInput<'_>,
    traits: Option<&PairTraits>,
    energy: f64,
    filter_variant: i32,
) -> (f64, i32, f64) {
    let cur_bpm = or_zero(out_a.bpm);
    let nxt_bpm = or_zero(in_a.bpm);
    if cur_bpm <= 0.0 || nxt_bpm <= 0.0 {
        return (AUTO_FALLBACK_SECONDS, 0, 1.0);
    }
    let ratio = normalized_tempo_ratio(cur_bpm, nxt_bpm);
    let transition_beats = match traits {
        None => {
            let dist = key_distance(out_a, in_a);
            let vocal_conflict = out_a.vocal_probability >= VOCAL_CONFLICT_PROBABILITY
                && in_a.vocal_probability >= VOCAL_CONFLICT_PROBABILITY;
            if !vocal_conflict && ((1.0 - ratio).abs() > 0.07 || dist.is_some_and(|d| d > 4)) {
                16
            } else {
                8
            }
        }
        Some(t) => {
            let base = if t.tempo_far {
                if filter_variant == VARIANT_SWEEP {
                    12
                } else {
                    8
                }
            } else if t.key_clash || t.vocal_conflict {
                8
            } else {
                16
            };
            kotlin_round_to_int(base as f64 * energy).clamp(MIN_FADE_BEATS, MAX_ADVANCED_BEATS)
        }
    };
    let beat_seconds = 60.0 / cur_bpm;
    let min_overlap = if cur_bpm >= 140.0 {
        AUTO_FAST_TRACK_MIN_SECONDS
    } else {
        AUTO_MIN_SECONDS
    };
    let max_overlap = if traits.is_some() && energy > 1.0 {
        CALM_MAX_SECONDS
    } else {
        AUTO_TRANSITION_MAX_SECONDS
    };
    let overlap = clamp_tp(
        transition_beats as f64 * beat_seconds,
        min_overlap,
        max_overlap,
    );
    let inv = 1.0 / ratio;
    let incoming_rate = match traits {
        Some(t) => {
            if t.tempo_far {
                1.0
            } else {
                round_rate(inv)
            }
        }
        // Strict MIN_INCOMING_RATE..=MAX_INCOMING_RATE (no epsilon).
        None => {
            if (MIN_INCOMING_RATE..=MAX_INCOMING_RATE).contains(&inv) {
                round_rate(inv)
            } else {
                1.0
            }
        }
    };
    let final_overlap = if traits.is_some() {
        whole_bars(overlap, beat_seconds, max_overlap)
    } else {
        overlap
    };
    (final_overlap, transition_beats, incoming_rate)
}

fn standard_transition(
    length: f64,
    playback_time: f64,
    fade_seconds: f64,
    min_fade_seconds: f64,
    reason_started: i32,
    reason_before: i32,
) -> PlanOut {
    let fade = clamp_tp(fade_seconds, min_fade_seconds, 12.0);
    let start = kotlin_max(0.0, length - fade);
    let started = playback_time >= start;
    PlanOut {
        should_start: started,
        marker_visible: true,
        transition_start: start,
        transition_end: length,
        fade_seconds: fade,
        style: STYLE_EQUAL_POWER,
        reason_code: if started {
            reason_started
        } else {
            reason_before
        },
        ..PlanOut::default()
    }
}

fn policy_reason_to_wsola_refusal(mask: u32) -> i32 {
    if mask & REASON_OUTGOING_TEMPO != 0 {
        W_REFUSE_OUTGOING_TEMPO
    } else if mask & REASON_INCOMING_TEMPO != 0 {
        W_REFUSE_INCOMING_TEMPO
    } else if mask & REASON_TEMPO_DISTANCE != 0 {
        W_REFUSE_TEMPO_DISTANCE
    } else if mask & REASON_BEAT_CONFIDENCE != 0 {
        W_REFUSE_BEAT_CONFIDENCE
    } else {
        W_REFUSE_POLICY
    }
}

fn plan_wsola_transition(
    out_a: &AnalysisInput<'_>,
    in_a: &AnalysisInput<'_>,
    duration: f64,
    next_duration: f64,
) -> Option<Result<WsolaPlanned, i32>> {
    let [tier, mask_f, beat_conf] = assess_transition_tier(
        out_a.bpm,
        in_a.bpm,
        out_a.beat_confidence,
        in_a.beat_confidence,
    );
    if tier != TIER_BEATMATCHED {
        return Some(Err(policy_reason_to_wsola_refusal(mask_f as u32)));
    }
    let out_bpm = or_zero(out_a.bpm);
    let in_bpm = align_tempo_octave(out_bpm, or_zero(in_a.bpm));
    let stretch_ratio = out_bpm / in_bpm;
    let out_len = kotlin_max(or_zero(duration), or_zero(out_a.duration));
    let in_len = kotlin_max(or_zero(next_duration), or_zero(in_a.duration));
    if out_len <= 0.0 || in_len <= 0.0 {
        return Some(Err(W_REFUSE_MISSING_DURATION));
    }
    let in_beat_sec = 60.0 / in_bpm;
    let out_beat_sec = 60.0 / out_bpm;

    let Some(in_drop) = incoming_mix_in_point(in_a, latest_incoming_cue(in_len))? else {
        return Some(Err(W_REFUSE_INCOMING_MIX_IN));
    };
    if !in_drop.is_finite() || in_drop < 0.0 {
        return Some(Err(W_REFUSE_INCOMING_MIX_IN));
    }

    let content_end = nonzero(or_zero(out_a.content_end_time)).unwrap_or(out_len);
    let ranked_outs = ranked_mix_outs(out_a, content_end, out_len)?;
    let (anchor_time, anchor_type) = ranked_outs
        .first()
        .map_or((content_end, OUT_TYPE_CONTENT_END), |r| {
            (r.time, r.out_type)
        });
    let unshifted_end = kotlin_min(out_len, anchor_time);
    let out_arr_overlap = if anchor_type == OUT_TYPE_CONTENT_END {
        kotlin_min(
            ARRANGEMENT_OVERLAP_BEATS * out_beat_sec,
            MAX_DISCARDED_MUSIC_SECONDS,
        )
    } else {
        0.0
    };
    let overlap_end_target = kotlin_max(MIN_CLEARANCE_SECONDS, unshifted_end - out_arr_overlap);
    let audible_start = audible_start_of(in_a);
    let avail_fade_beats = kotlin_max(0.0, in_drop - audible_start) / in_beat_sec;
    let capped_by_overlap = ((MAX_OVERLAP_SECONDS / in_beat_sec).floor() / 4.0).floor() as i32 * 4;
    if capped_by_overlap < MIN_FADE_BEATS {
        return Some(Err(W_REFUSE_OVERLAP_TOO_LONG));
    }
    let mut fade_beats = MAX_FADE_BEATS
        .min(capped_by_overlap)
        .min((avail_fade_beats / 4.0).floor() as i32 * 4);
    if fade_beats < MIN_FADE_BEATS {
        fade_beats = MIN_FADE_BEATS;
    }

    let clash_over = |beats: i32| -> bool {
        let out_start = overlap_end_target - beats as f64 * out_beat_sec;
        let in_start = kotlin_max(audible_start, in_drop - beats as f64 * in_beat_sec);
        let out_vocal = vocal_activity_between(
            out_a.energy_times,
            out_a.vocal_mask,
            out_start,
            overlap_end_target,
        );
        let in_vocal =
            vocal_activity_between(in_a.energy_times, in_a.vocal_mask, in_start, in_drop);
        let rate = if out_beat_sec > 0.0 {
            in_beat_sec / out_beat_sec
        } else {
            1.0
        };
        if let Some(sim) = simultaneous_vocal_fraction(
            out_a.vocal_mask,
            out_a.energy_times,
            in_a.vocal_mask,
            in_a.energy_times,
            out_start,
            overlap_end_target,
            in_start,
            rate,
        ) {
            if sim > VOCAL_CLASH_TOLERANCE {
                return true;
            }
        }
        if is_vocal_clash(out_vocal, in_vocal) {
            return true;
        }
        if beats > 8 && out_vocal.is_some_and(|v| v >= VOCAL_ACTIVE_THRESHOLD) {
            let deep = vocal_activity_between(
                out_a.energy_times,
                out_a.vocal_mask,
                out_start,
                overlap_end_target - 8.0 * out_beat_sec,
            );
            if deep.is_some_and(|v| v >= VOCAL_ACTIVE_THRESHOLD) {
                return true;
            }
        }
        false
    };

    let mut fade_vocal_clash = clash_over(fade_beats);
    while fade_vocal_clash && fade_beats > MIN_FADE_BEATS {
        fade_beats -= 4;
        fade_vocal_clash = clash_over(fade_beats);
    }

    let coverable_beats = (kotlin_max(0.0, in_drop - audible_start) / in_beat_sec).floor() as i32;
    let overlap_beats = fade_beats.min(coverable_beats);
    if overlap_beats < 1 {
        return Some(Err(W_REFUSE_INCOMING_NO_INTRO));
    }

    let out_overlap_sec = overlap_beats as f64 * out_beat_sec;
    let overlap_sec = overlap_beats as f64 * in_beat_sec;
    let req_in_handoff = in_drop + ARRANGEMENT_OVERLAP_BEATS * in_beat_sec;
    let max_in_handoff = in_len - MIN_CLEARANCE_SECONDS;
    if max_in_handoff < in_drop {
        return Some(Err(W_REFUSE_INCOMING_TOO_SHORT));
    }
    let in_handoff = kotlin_min(req_in_handoff, max_in_handoff);
    let in_cue = in_handoff - overlap_sec;
    if in_cue < audible_start - 0.05 {
        return Some(Err(W_REFUSE_INCOMING_NO_RUNWAY));
    }

    let start_target = overlap_end_target - out_overlap_sec;
    let t_start = nearest_at_or_before(out_a.downbeats, start_target).unwrap_or(start_target);
    if t_start < MIN_CLEARANCE_SECONDS {
        return Some(Err(W_REFUSE_OUTGOING_TOO_SHORT));
    }
    let t_end = t_start + out_overlap_sec;
    if t_end > out_len + 0.05 {
        return Some(Err(W_REFUSE_OUTGOING_OVERLAP_OVERRUNS));
    }
    let in_resume = in_cue + overlap_sec;
    if in_resume + MIN_CLEARANCE_SECONDS > in_len {
        return Some(Err(W_REFUSE_INCOMING_TOO_SHORT));
    }

    let bass_swap_fraction = bass_swap_fraction_for(
        out_a,
        in_a,
        t_start,
        in_cue,
        out_beat_sec,
        in_beat_sec,
        overlap_sec,
        overlap_beats,
    )?;

    Some(Ok(WsolaPlanned {
        tier,
        beat_confidence: beat_conf,
        mix_out_type: anchor_type,
        vocal_clash: fade_vocal_clash,
        transition_start: t_start,
        transition_end: t_end,
        overlap_seconds: overlap_sec,
        beats: overlap_beats,
        fade_beats: overlap_beats,
        handoff_fraction: HANDOFF_FRACTION,
        bed_position: BED_POSITION,
        bass_swap_fraction,
        filter_sweep: FILTER_SWEEP,
        outgoing_bpm: out_bpm,
        incoming_bpm: in_bpm,
        stretch_ratio,
        incoming_cue_time: in_cue,
        incoming_drop_time: in_drop,
        incoming_handoff_time: in_handoff,
        incoming_resume_time: in_resume,
    }))
}

fn phrase_bar_plan(
    out_a: &AnalysisInput<'_>,
    in_a: &AnalysisInput<'_>,
    length: f64,
    next_length: f64,
    phrase_bars: i32,
    mix_anchor: f64,
) -> Option<Option<PlanOut>> {
    let out_bpm = or_zero(out_a.bpm);
    if !(MIN_BPM..=MAX_BPM).contains(&out_bpm) {
        return Some(None);
    }
    let beat_sec = nonzero(or_zero(out_a.beat_interval)).unwrap_or(60.0 / out_bpm);
    if beat_sec <= 0.0 {
        return Some(None);
    }
    let overlap_beats = phrase_bars * BEATS_PER_BAR;
    let req_overlap = overlap_beats as f64 * beat_sec;
    if req_overlap <= 0.0 || req_overlap > MAX_PHRASE_OVERLAP_SECONDS {
        return Some(None);
    }
    let content_end = nonzero(or_zero(out_a.content_end_time)).unwrap_or(length);
    let anchor = kotlin_min(mix_anchor, content_end).min(length);
    let grid_trusted = or_zero(out_a.beat_confidence) >= MIN_DJ_CONFIDENCE;
    let mix_end = if grid_trusted {
        on_downbeat_before(out_a, anchor, BEATS_PER_BAR as f64 * beat_sec)
    } else {
        anchor
    };
    if mix_end <= 0.0 {
        return Some(None);
    }
    let latest_start = mix_end - req_overlap;
    if latest_start < MIN_CLEARANCE_SECONDS {
        return Some(None);
    }
    let t_start = if grid_trusted {
        aligned_transition_start(
            out_a,
            latest_start,
            mix_end - 0.05,
            true,
            MIN_CLEARANCE_SECONDS,
        )
    } else {
        latest_start
    };
    let t_end = t_start + req_overlap;
    if t_end > length + 0.05 {
        return Some(None);
    }
    let overlap_sec = t_end - t_start;
    if overlap_sec <= 0.0 {
        return Some(None);
    }
    let [tier, _, _] = assess_transition_tier(
        out_a.bpm,
        in_a.bpm,
        out_a.beat_confidence,
        in_a.beat_confidence,
    );
    let beatmatched = tier == TIER_BEATMATCHED;
    let next_bpm = or_zero(in_a.bpm);
    let aligned_in_bpm = align_tempo_octave(out_bpm, next_bpm);
    let tempo_far = next_bpm > 0.0 && !stretch_reachable(out_bpm, next_bpm);
    let media_ratio = if next_bpm > 0.0 && !tempo_far {
        round_rate(1.0 / normalized_tempo_ratio(out_bpm, next_bpm))
    } else {
        1.0
    };
    let in_rate = incoming_rate_for(media_ratio);
    let in_beat_sec = if aligned_in_bpm > 0.0 {
        60.0 / aligned_in_bpm
    } else {
        beat_sec
    };
    let audible_start = incoming_start_point(in_a);
    let in_drop = incoming_cue_point(in_a, latest_incoming_cue(next_length))?;
    let final_cue = audible_start;
    let in_handoff = if next_length > 0.0 {
        kotlin_min(in_drop, next_length - MIN_INCOMING_CLEARANCE_SECONDS).max(final_cue)
    } else {
        in_drop
    };
    let in_resume = final_cue + overlap_sec * in_rate;
    if next_length > 0.0 && in_resume + MIN_INCOMING_CLEARANCE_SECONDS > next_length {
        return Some(None);
    }
    let vocal_overlap = planned_vocal_overlap(out_a, in_a, t_start, t_end, final_cue, in_rate);
    let bass_swap_fraction = bass_swap_fraction_for(
        out_a,
        in_a,
        t_start,
        final_cue,
        beat_sec,
        in_beat_sec,
        overlap_sec,
        overlap_beats,
    )?;
    let has_bass = !out_a.low_vals.is_empty() || !in_a.low_vals.is_empty();
    Some(Some(PlanOut {
        marker_visible: true,
        transition_start: t_start,
        transition_end: t_end,
        fade_seconds: overlap_sec,
        handoff_duration: overlap_sec,
        incoming_cue_time: final_cue,
        incoming_handoff_time: in_handoff,
        incoming_playback_rate: in_rate,
        outgoing_playback_rate: 1.0,
        pickup_seconds: audible_start,
        transition_beats: overlap_beats,
        bass_swap: beatmatched || has_bass,
        handoff_fraction: HANDOFF_FRACTION,
        bed_position: BED_POSITION,
        bass_swap_fraction,
        filter_sweep: if beatmatched { 0.0 } else { FILTER_SWEEP },
        filter_variant: VARIANT_SWEEP,
        vocal_overlap,
        outgoing_bpm: out_bpm,
        incoming_bpm: aligned_in_bpm,
        beat_seconds: if grid_trusted { beat_sec } else { 0.0 },
        phase_lock: false,
        echo_seconds: 0.0,
        style: if beatmatched {
            STYLE_DJ_BLEND
        } else {
            STYLE_DJ_FILTER
        },
        ..PlanOut::default()
    }))
}

fn phrase_switch(
    out_a: &AnalysisInput<'_>,
    in_a: &AnalysisInput<'_>,
    length: f64,
    next_length: f64,
) -> Option<Option<PlanOut>> {
    if !harmonically_compatible(out_a, in_a) {
        return Some(None);
    }
    let Ok(planned) = plan_wsola_transition(out_a, in_a, length, next_length)? else {
        return Some(None);
    };
    // Strict MIN_INCOMING_RATE..=MAX_INCOMING_RATE (no epsilon).
    if !(MIN_INCOMING_RATE..=MAX_INCOMING_RATE).contains(&planned.stretch_ratio) {
        return Some(None);
    }
    let overlap = planned.transition_end - planned.transition_start;
    let rendered_in_rate = incoming_rate_for(planned.stretch_ratio);
    let vocal_overlap = planned_vocal_overlap(
        out_a,
        in_a,
        planned.transition_start,
        planned.transition_end,
        planned.incoming_cue_time,
        rendered_in_rate,
    );
    Some(Some(PlanOut {
        marker_visible: true,
        transition_start: planned.transition_start,
        transition_end: planned.transition_end,
        fade_seconds: overlap,
        handoff_duration: overlap,
        incoming_cue_time: planned.incoming_cue_time,
        incoming_handoff_time: planned.incoming_handoff_time,
        incoming_playback_rate: rendered_in_rate,
        outgoing_playback_rate: 1.0,
        pickup_seconds: audible_start_of(in_a),
        transition_beats: planned.beats,
        bass_swap: true,
        handoff_fraction: planned.handoff_fraction,
        bed_position: planned.bed_position,
        bass_swap_fraction: planned.bass_swap_fraction,
        filter_sweep: 0.0,
        vocal_overlap,
        outgoing_bpm: planned.outgoing_bpm,
        incoming_bpm: planned.incoming_bpm,
        beat_seconds: 60.0 / planned.outgoing_bpm,
        phase_lock: false,
        style: STYLE_DJ_BLEND,
        ..PlanOut::default()
    }))
}

fn mix_plan(
    out_a: &AnalysisInput<'_>,
    in_a: &AnalysisInput<'_>,
    mix_anchor: f64,
    mix_out_type: i32,
    next_length: f64,
    traits: Option<&PairTraits>,
) -> Option<PlanOut> {
    let cur_bpm = or_zero(out_a.bpm);
    let nxt_bpm = or_zero(in_a.bpm);
    let grid_beat_sec = if traits.is_some_and(|t| t.outgoing_grid) {
        60.0 / cur_bpm
    } else {
        0.0
    };
    let filter_variant = if traits.is_some() {
        fallback_variant_for(
            out_a,
            in_a,
            mix_anchor,
            if cur_bpm > 0.0 { 60.0 / cur_bpm } else { 0.0 },
        )?
    } else {
        VARIANT_SWEEP
    };
    let energy = match traits {
        Some(t) => energy_scale(out_a, in_a, t, mix_anchor, grid_beat_sec),
        None => 1.0,
    };
    let (overlap, transition_beats, incoming_rate) =
        adaptive_overlap(out_a, in_a, traits, energy, filter_variant);
    let handoff_bpm = if cur_bpm > 0.0 { cur_bpm } else { nxt_bpm };
    // Kotlin `&&` binds tighter than `||`.
    let same_beat_blend = (traits.is_none() || incoming_rate >= 1.0)
        && ((cur_bpm > 0.0
            && nxt_bpm > 0.0
            && (1.0 - normalized_tempo_ratio(cur_bpm, nxt_bpm)).abs() <= 0.05
            && (or_zero(out_a.beat_confidence) >= 0.2 || or_zero(in_a.beat_confidence) >= 0.2))
            || traits.is_some_and(|t| t.phase_lockable));
    let out_arr_overlap = if same_beat_blend && mix_out_type == OUT_TYPE_CONTENT_END {
        kotlin_min(
            ARRANGEMENT_OVERLAP_BEATS * 60.0 / cur_bpm,
            MAX_DISCARDED_MUSIC_SECONDS,
        )
    } else {
        0.0
    };
    let arr_end = kotlin_max(0.0, mix_anchor - out_arr_overlap);
    let mix_end = if grid_beat_sec > 0.0 {
        on_downbeat_before(out_a, arr_end, 4.0 * grid_beat_sec)
    } else {
        arr_end
    };
    let max_beats = if traits.is_some() {
        MAX_ADVANCED_BEATS as f64
    } else {
        AUTO_TRANSITION_MAX_BEATS
    };
    let fallback_max = if filter_variant == VARIANT_SWEEP {
        8.0
    } else {
        7.0
    };
    let max_seconds = if traits.is_some() && !same_beat_blend {
        fallback_max
    } else if traits.is_some() && energy > 1.0 {
        CALM_MAX_SECONDS
    } else {
        AUTO_TRANSITION_MAX_SECONDS
    };
    let max_overlap = kotlin_min(
        kotlin_min(
            if handoff_bpm > 0.0 {
                (max_beats * 60.0) / handoff_bpm
            } else {
                max_seconds
            },
            max_seconds,
        ),
        kotlin_min(
            mix_end * 0.4,
            if next_length > 0.0 {
                next_length * 0.4
            } else {
                max_seconds
            },
        ),
    );
    let handoff_beats = if same_beat_blend { 8.0 } else { 4.0 };
    let beat_sec = if handoff_bpm > 0.0 {
        60.0 / handoff_bpm
    } else {
        0.5
    };
    let handoff_sec = if handoff_bpm > 0.0 {
        clamp_tp(
            (handoff_beats * 60.0) / handoff_bpm,
            2.0,
            if same_beat_blend { 6.0 } else { 5.0 },
        )
    } else {
        4.0
    };
    let pickup_seconds = match in_a.audible_start_time.or(in_a.pickup_time) {
        Some(v) if v.is_finite() && v >= 0.0 => v,
        _ => 0.0,
    };
    let in_drop = incoming_cue_point(in_a, latest_incoming_cue(next_length))?;
    let aligned_in_bpm = align_tempo_octave(cur_bpm, nxt_bpm);
    let req_handoff = if same_beat_blend && aligned_in_bpm > 0.0 {
        in_drop + ARRANGEMENT_OVERLAP_BEATS * 60.0 / aligned_in_bpm
    } else {
        in_drop
    };
    let max_in_handoff = next_length - MIN_INCOMING_CLEARANCE_SECONDS;
    let in_handoff = if max_in_handoff >= in_drop {
        kotlin_min(req_handoff, max_in_handoff)
    } else {
        in_drop
    };
    let raw_cue = incoming_start_point(in_a);

    let (final_cue, t_start) = if same_beat_blend && beat_sec > 0.0 {
        let intro_drop = in_handoff / kotlin_max(0.8, incoming_rate);
        let clamped = clamp_tp(intro_drop, kotlin_min(12.0, max_overlap), max_overlap);
        let total = if traits.is_some() {
            whole_bars(clamped, beat_sec, max_overlap)
        } else {
            clamped
        };
        let target_start = kotlin_max(0.0, mix_end - total);
        let min_start = kotlin_max(0.0, mix_end - max_overlap);
        let ts = aligned_transition_start(out_a, target_start, mix_end - 0.05, true, min_start);
        let fc = kotlin_max(0.0, in_handoff - (mix_end - ts) * incoming_rate);
        (fc, ts)
    } else {
        let clamped = clamp_tp(overlap, kotlin_min(handoff_sec, max_overlap), max_overlap);
        let actual = if traits.is_some() {
            whole_bars(clamped, beat_sec, max_overlap)
        } else {
            clamped
        };
        let target_start = kotlin_max(0.0, mix_end - actual);
        let min_start = kotlin_max(0.0, mix_end - max_overlap);
        let ts = aligned_transition_start(out_a, target_start, mix_end - 0.05, false, min_start);
        (raw_cue, ts)
    };

    let aligned_overlap = mix_end - t_start;
    let has_bass = !out_a.low_vals.is_empty() || !in_a.low_vals.is_empty();
    let measured = planned_vocal_overlap(out_a, in_a, t_start, mix_end, final_cue, incoming_rate);
    let missing_mask_pen = if traits.is_some_and(|t| t.vocal_conflict)
        && (out_a.vocal_mask.is_empty() || in_a.vocal_mask.is_empty())
    {
        VOCAL_MASK_MISSING_PROTECTION
    } else {
        0.0
    };
    let vocal_overlap = kotlin_max(measured, missing_mask_pen);
    let vocal_safe_fallback = !same_beat_blend && vocal_overlap >= VOCAL_SAFE_FALLBACK_THRESHOLD;
    let resolved_variant = if vocal_safe_fallback {
        VARIANT_SWEEP
    } else {
        filter_variant
    };

    Some(PlanOut {
        marker_visible: true,
        transition_start: t_start,
        transition_end: mix_end,
        fade_seconds: aligned_overlap,
        handoff_duration: aligned_overlap,
        incoming_cue_time: final_cue,
        incoming_handoff_time: in_handoff,
        incoming_playback_rate: incoming_rate_for(incoming_rate),
        outgoing_playback_rate: 1.0,
        pickup_seconds,
        transition_beats,
        bass_swap: same_beat_blend || has_bass,
        style: if same_beat_blend {
            STYLE_DJ_BLEND
        } else {
            STYLE_DJ_FILTER
        },
        filter_sweep: if same_beat_blend { 0.0 } else { FILTER_SWEEP },
        filter_variant: if same_beat_blend {
            VARIANT_SWEEP
        } else {
            resolved_variant
        },
        vocal_overlap,
        beat_seconds: grid_beat_sec,
        phase_lock: false,
        echo_seconds: 0.0,
        reason_code: R_SMART_DURATION,
        ..PlanOut::default()
    })
}

fn clamp_to_mix_window(mut plan: PlanOut, length: f64, playback_time: f64) -> PlanOut {
    if plan.blocked || length <= 0.0 {
        return plan;
    }
    let earliest_start = kotlin_max(0.0, length - MIX_WINDOW_SECONDS);
    if plan.transition_start < earliest_start {
        let end = kotlin_max(plan.transition_end, earliest_start);
        let mut clamped_start = earliest_start;
        if plan.beat_seconds > 0.0 && end - earliest_start > 1.5 {
            let delta = earliest_start - plan.transition_start;
            let beats_forward = (delta / plan.beat_seconds).ceil() as i32;
            let candidate = plan.transition_start + beats_forward as f64 * plan.beat_seconds;
            if candidate < end - 0.5 {
                clamped_start = candidate;
            }
        }
        let out_shift = kotlin_max(0.0, clamped_start - plan.transition_start);
        let rate = if plan.incoming_playback_rate.is_finite() && plan.incoming_playback_rate > 0.0 {
            plan.incoming_playback_rate
        } else {
            1.0
        };
        let mut shifted_cue = plan.incoming_cue_time + out_shift * rate;
        if plan.incoming_handoff_time > plan.incoming_cue_time {
            shifted_cue = kotlin_min(shifted_cue, plan.incoming_handoff_time);
        }
        plan.should_start = playback_time >= clamped_start;
        plan.transition_start = clamped_start;
        plan.transition_end = end;
        plan.fade_seconds = kotlin_max(0.0, end - clamped_start);
        plan.incoming_cue_time = shifted_cue;
    }
    if plan.incoming_cue_time > MIX_WINDOW_SECONDS {
        let excess = plan.incoming_cue_time - MIX_WINDOW_SECONDS;
        if plan.incoming_handoff_time >= plan.incoming_cue_time {
            plan.incoming_handoff_time =
                kotlin_max(MIX_WINDOW_SECONDS, plan.incoming_handoff_time - excess);
        }
        plan.incoming_cue_time = MIX_WINDOW_SECONDS;
    }
    plan
}

struct PlanParams {
    cur_track_dur_sec: f64,
    nxt_track_dur_sec: f64,
    current_time: f64,
    duration: f64,
    fade_seconds: f64,
    min_fade_seconds: f64,
    mode: i32,
    album_sequential: bool,
    same_album: bool,
    spoken_or_live: bool,
    advanced: bool,
    phrase_bars: i32,
    mix_window: bool,
}

fn plan_transition_inner(
    out_a: &AnalysisInput<'_>,
    in_a: &AnalysisInput<'_>,
    p: &PlanParams,
) -> Option<PlanOut> {
    let length = kotlin_max(or_zero(p.duration), p.cur_track_dur_sec);
    let playback_time = kotlin_max(0.0, or_zero(p.current_time));
    if length <= 0.0 {
        return Some(PlanOut::blocked(R_NO_DURATION, 0.0, 0.0));
    }
    let standard_fade = clamp_tp(p.fade_seconds, p.min_fade_seconds, 12.0);
    if p.mode != MODE_SMART {
        return Some(standard_transition(
            length,
            playback_time,
            standard_fade,
            p.min_fade_seconds,
            R_STANDARD,
            R_BEFORE_STANDARD,
        ));
    }
    if length < 15.0 {
        return Some(PlanOut::blocked(R_SHORT_DURATION_GUARD, length, length));
    }

    let analyzed_content_end = nonzero(or_zero(out_a.content_end_time)).unwrap_or(length);
    let final_mix_anchor = if analyzed_content_end > 0.0 && analyzed_content_end <= length {
        analyzed_content_end
    } else {
        length
    };
    let ranked_outs = ranked_mix_outs(out_a, final_mix_anchor, length)?;
    let (anchor_time, anchor_type) = ranked_outs
        .first()
        .map_or((final_mix_anchor, OUT_TYPE_CONTENT_END), |r| {
            (r.time, r.out_type)
        });
    let has_interior_mix_out = anchor_time < final_mix_anchor - 1.0;

    // Exact guard order: albumSequential && sameAlbum && !hasInteriorMixOut BEFORE spoken/live BEFORE < 45s.
    if p.album_sequential && p.same_album && !has_interior_mix_out {
        let t_start = kotlin_max(0.0, length - 0.45);
        let started = playback_time >= t_start;
        return Some(PlanOut {
            should_start: started,
            marker_visible: true,
            transition_start: t_start,
            transition_end: length,
            fade_seconds: 0.12,
            style: STYLE_GAPLESS,
            reason_code: if started {
                R_SAME_ALBUM_GAPLESS
            } else {
                R_BEFORE_GAPLESS
            },
            ..PlanOut::default()
        });
    }

    if p.spoken_or_live {
        return Some(PlanOut::blocked(R_BLOCKED_SPEECH_OR_LIVE, 0.0, 0.0));
    }

    if length < MIN_SMART_DURATION_SECONDS {
        let compact_end = kotlin_min(length, final_mix_anchor);
        let max_safe = kotlin_max(
            kotlin_min(p.min_fade_seconds, length * 0.25),
            kotlin_min(4.0, length * 0.24),
        );
        let compact_fade = clamp_tp(
            kotlin_min(standard_fade, length * 0.22),
            kotlin_min(p.min_fade_seconds, max_safe),
            max_safe,
        );
        let t_start = kotlin_max(length * 0.5, compact_end - compact_fade);
        let in_cue = if in_a.ready_for_track {
            incoming_start_point(in_a)
        } else {
            0.0
        };
        let started = playback_time >= t_start;
        return Some(PlanOut {
            should_start: started,
            marker_visible: true,
            transition_start: t_start,
            transition_end: compact_end,
            fade_seconds: kotlin_max(0.0, compact_end - t_start),
            style: STYLE_EQUAL_POWER,
            incoming_cue_time: in_cue,
            incoming_handoff_time: in_cue,
            reason_code: if started {
                R_SMART_SHORT_CROSSFADE
            } else {
                R_BEFORE_SHORT_CROSSFADE
            },
            ..PlanOut::default()
        });
    }

    if !out_a.ready_for_track || !in_a.ready_for_track {
        return Some(standard_transition(
            length,
            playback_time,
            standard_fade,
            p.min_fade_seconds,
            R_SMART_ANALYSIS_FALLBACK,
            R_BEFORE_ANALYSIS_FALLBACK,
        ));
    }

    let preferred_anchor = kotlin_min(length, anchor_time);
    let mix_anchor =
        if playback_time >= preferred_anchor - 0.05 && preferred_anchor < final_mix_anchor - 1.0 {
            final_mix_anchor
        } else {
            preferred_anchor
        };

    let [tier, mask_f, _] = assess_transition_tier(
        out_a.bpm,
        in_a.bpm,
        out_a.beat_confidence,
        in_a.beat_confidence,
    );
    let policy_mask = mask_f as u32;

    if tier == TIER_PLAIN_CROSSFADE {
        let in_cue = incoming_start_point(in_a);
        let primary_start = kotlin_max(0.0, mix_anchor - standard_fade);
        let primary_overlap =
            planned_vocal_overlap(out_a, in_a, primary_start, mix_anchor, in_cue, 1.0);
        let rerouted_end = if primary_overlap > VOCAL_REROUTE_OVERLAP
            && playback_time < primary_start
        {
            let mut best: Option<(f64, f64)> = None;
            for item in ranked_outs
                .iter()
                .filter(|r| (r.time - mix_anchor).abs() > 1.0 && r.time <= length)
                .take(MAX_REROUTE_CANDIDATES)
            {
                let cand_start = kotlin_max(0.0, item.time - standard_fade);
                if playback_time < cand_start {
                    let ov = planned_vocal_overlap(out_a, in_a, cand_start, item.time, in_cue, 1.0);
                    if best.is_none_or(|(_, bv)| ov < bv) {
                        best = Some((item.time, ov));
                    }
                }
            }
            match best {
                Some((t, ov)) if ov <= primary_overlap * 0.65 => t,
                _ => mix_anchor,
            }
        } else {
            mix_anchor
        };
        let tentative = planned_vocal_overlap(
            out_a,
            in_a,
            kotlin_max(0.0, rerouted_end - standard_fade),
            rerouted_end,
            in_cue,
            1.0,
        );
        let plain_fade = if tentative > VOCAL_REROUTE_OVERLAP {
            clamp_tp(
                standard_fade * (1.0 - (tentative - 0.25).clamp(0.0, 0.55)),
                kotlin_max(p.min_fade_seconds, 2.0),
                standard_fade,
            )
        } else {
            standard_fade
        };
        let t_start = kotlin_max(0.0, rerouted_end - plain_fade);
        let final_ov = planned_vocal_overlap(out_a, in_a, t_start, rerouted_end, in_cue, 1.0);
        let started = playback_time >= t_start;
        return Some(PlanOut {
            should_start: started,
            marker_visible: true,
            transition_start: t_start,
            transition_end: rerouted_end,
            fade_seconds: rerouted_end - t_start,
            style: STYLE_EQUAL_POWER,
            incoming_cue_time: in_cue,
            incoming_handoff_time: in_cue,
            vocal_overlap: final_ov,
            policy_reason_mask: policy_mask,
            reason_code: if started {
                R_SMART_PLAIN_CROSSFADE
            } else {
                R_BEFORE_PLAIN_CROSSFADE
            },
            ..PlanOut::default()
        });
    }

    let next_length = kotlin_max(or_zero(in_a.duration), p.nxt_track_dur_sec);

    if is_unmixable_pair(out_a, in_a) {
        let in_cue = incoming_start_point(in_a);
        let init_ov = planned_vocal_overlap(
            out_a,
            in_a,
            kotlin_max(0.0, final_mix_anchor - standard_fade),
            final_mix_anchor,
            in_cue,
            1.0,
        );
        let unmix_fade = if init_ov > VOCAL_REROUTE_OVERLAP {
            clamp_tp(
                kotlin_min(standard_fade, 3.0),
                p.min_fade_seconds,
                standard_fade,
            )
        } else {
            standard_fade
        };
        let t_start = kotlin_max(0.0, final_mix_anchor - unmix_fade);
        let started = playback_time >= t_start;
        return Some(PlanOut {
            should_start: started,
            marker_visible: true,
            transition_start: t_start,
            transition_end: final_mix_anchor,
            fade_seconds: final_mix_anchor - t_start,
            style: STYLE_EQUAL_POWER,
            incoming_cue_time: in_cue,
            incoming_handoff_time: in_cue,
            vocal_overlap: planned_vocal_overlap(
                out_a,
                in_a,
                t_start,
                final_mix_anchor,
                in_cue,
                1.0,
            ),
            policy_reason_mask: policy_mask | REASON_UNMIXABLE_PAIR,
            reason_code: if started {
                R_SMART_UNMIXABLE
            } else {
                R_BEFORE_UNMIXABLE
            },
            ..PlanOut::default()
        });
    }

    if p.phrase_bars == PHRASE_BARS_SHORT || p.phrase_bars == PHRASE_BARS_LONG {
        if let Some(mut plan) =
            phrase_bar_plan(out_a, in_a, length, next_length, p.phrase_bars, mix_anchor)?
        {
            if playback_time < plan.transition_end {
                let started = playback_time >= plan.transition_start;
                plan.should_start = started;
                plan.policy_reason_mask = policy_mask;
                plan.reason_code = if p.phrase_bars == PHRASE_BARS_SHORT {
                    if started {
                        R_SMART_PHRASE_8
                    } else {
                        R_BEFORE_PHRASE_8
                    }
                } else if started {
                    R_SMART_PHRASE_16
                } else {
                    R_BEFORE_PHRASE_16
                };
                return Some(cap_incoming_skip(plan, in_a, next_length));
            }
        }
    }

    if let Some(mut plan) = phrase_switch(out_a, in_a, length, next_length)? {
        if playback_time < plan.transition_end {
            let started = playback_time >= plan.transition_start;
            plan.should_start = started;
            plan.policy_reason_mask = policy_mask;
            plan.reason_code = if started {
                R_SMART_PHRASE_SWITCH
            } else {
                R_BEFORE_PHRASE_SWITCH
            };
            return Some(cap_incoming_skip(plan, in_a, next_length));
        }
    }

    let traits = p.advanced.then(|| build_pair_traits(out_a, in_a));
    let primary = mix_plan(
        out_a,
        in_a,
        mix_anchor,
        anchor_type,
        next_length,
        traits.as_ref(),
    )?;
    let mut plan = if traits.is_some()
        && primary.vocal_overlap > VOCAL_REROUTE_OVERLAP
        && playback_time < primary.transition_start
    {
        let mut best: Option<PlanOut> = None;
        for item in ranked_outs
            .iter()
            .filter(|r| (r.time - mix_anchor).abs() > 1.0 && r.time <= length)
            .take(MAX_REROUTE_CANDIDATES)
        {
            let cand = mix_plan(
                out_a,
                in_a,
                item.time,
                item.out_type,
                next_length,
                traits.as_ref(),
            )?;
            if playback_time < cand.transition_start
                && best
                    .as_ref()
                    .is_none_or(|b| cand.vocal_overlap < b.vocal_overlap)
            {
                best = Some(cand);
            }
        }
        match best {
            Some(cand) if cand.vocal_overlap <= primary.vocal_overlap * VOCAL_REROUTE_GAIN => cand,
            _ => primary,
        }
    } else {
        primary
    };
    let started = playback_time >= plan.transition_start;
    plan.should_start = started;
    plan.policy_reason_mask = policy_mask;
    plan.reason_code = if started {
        R_SMART_DURATION
    } else {
        R_BEFORE_SMART_DURATION
    };
    Some(cap_incoming_skip(plan, in_a, next_length))
}

fn plan_transition(
    out_a: &AnalysisInput<'_>,
    in_a: &AnalysisInput<'_>,
    p: &PlanParams,
) -> Option<PlanOut> {
    let plan = plan_transition_inner(out_a, in_a, p)?;
    if !p.mix_window {
        return Some(plan);
    }
    let length = kotlin_max(or_zero(p.duration), p.cur_track_dur_sec);
    let playback_time = kotlin_max(0.0, or_zero(p.current_time));
    Some(clamp_to_mix_window(plan, length, playback_time))
}

// ---- Wire decoding ----

struct Cursor<'a> {
    data: &'a [f64],
}

impl<'a> Cursor<'a> {
    fn next(&mut self) -> Option<f64> {
        let (&v, rest) = self.data.split_first()?;
        self.data = rest;
        Some(v)
    }

    fn flag(&mut self) -> Option<bool> {
        let v = self.next()?;
        if v == 0.0 {
            Some(false)
        } else if v == 1.0 {
            Some(true)
        } else {
            None
        }
    }

    fn opt_f64(&mut self) -> Option<Option<f64>> {
        if self.flag()? {
            Some(Some(self.next()?))
        } else {
            Some(None)
        }
    }

    fn count(&mut self) -> Option<usize> {
        let v = self.next()?;
        if !v.is_finite() || v < 0.0 || v.fract() != 0.0 || v > usize::MAX as f64 {
            return None;
        }
        let n = v as usize;
        (n as f64 == v).then_some(n)
    }

    fn slice(&mut self, len: usize) -> Option<&'a [f64]> {
        let (head, rest) = self.data.split_at_checked(len)?;
        self.data = rest;
        Some(head)
    }

    fn i32_vec(&mut self, len: usize) -> Option<Vec<i32>> {
        let raw = self.slice(len)?;
        let mut out = Vec::new();
        out.try_reserve_exact(len).ok()?;
        for &v in raw {
            if !v.is_finite() || v.fract() != 0.0 || v < i32::MIN as f64 || v > i32::MAX as f64 {
                return None;
            }
            out.push(v as i32);
        }
        Some(out)
    }

    fn analysis(&mut self) -> Option<AnalysisInput<'a>> {
        let bpm = self.next()?;
        let beat_interval = self.next()?;
        let beat_confidence = self.next()?;
        let duration = self.next()?;
        let content_end_time = self.next()?;
        let mix_in_time = self.next()?;
        let mix_out_time = self.next()?;
        let intro_end_time = self.next()?;
        let outro_start_time = self.next()?;
        let audible_start_time = self.opt_f64()?;
        let pickup_time = self.opt_f64()?;
        let first_beat = self.next()?;
        let vocal_probability = self.next()?;
        let trusted_key_idx = self.next()? as i32;
        let trusted_key_mode = self.next()? as i32;
        let ready_for_track = self.flag()?;

        let db_len = self.count()?;
        let downbeats = self.slice(db_len)?;
        let pb_len = self.count()?;
        let phrase_boundaries = self.slice(pb_len)?;
        let ec_len = self.count()?;
        let energy_times = self.slice(ec_len)?;
        let energy_vals = self.slice(ec_len)?;
        let lc_len = self.count()?;
        let low_times = self.slice(lc_len)?;
        let low_vals = self.slice(lc_len)?;
        let vm_len = self.count()?;
        let vocal_mask = self.slice(vm_len)?;
        let mi_len = self.count()?;
        let mix_in_times = self.slice(mi_len)?;
        let mix_in_scores = self.slice(mi_len)?;
        let mix_in_types = self.i32_vec(mi_len)?;
        let mo_len = self.count()?;
        let mix_out_times = self.slice(mo_len)?;
        let mix_out_scores = self.slice(mo_len)?;
        let mix_out_types = self.i32_vec(mo_len)?;

        Some(AnalysisInput {
            bpm,
            beat_interval,
            beat_confidence,
            duration,
            content_end_time,
            mix_in_time,
            mix_out_time,
            intro_end_time,
            outro_start_time,
            audible_start_time,
            pickup_time,
            first_beat,
            vocal_probability,
            trusted_key_idx,
            trusted_key_mode,
            ready_for_track,
            downbeats,
            phrase_boundaries,
            energy_times,
            energy_vals,
            low_times,
            low_vals,
            vocal_mask,
            mix_in_times,
            mix_in_scores,
            mix_in_types,
            mix_out_times,
            mix_out_scores,
            mix_out_types,
        })
    }
}

#[no_mangle]
pub extern "system" fn Java_com_music_nova_playback_smart_TransitionPlannerRust_nativeIsSpokenOrLive(
    env: JNIEnv,
    _: JObject,
    has_track: jboolean,
    title: JCharArray,
    artist: JCharArray,
    album: JCharArray,
) -> jintArray {
    let run = std::panic::catch_unwind(|| -> Option<Vec<i32>> {
        if has_track == JNI_FALSE {
            return Some(vec![1, 0]);
        }
        let t = read_jchars(&env, &title)?;
        let a = read_jchars(&env, &artist)?;
        let al = read_jchars(&env, &album)?;
        Some(vec![1, i32::from(is_spoken_or_live(&t, &a, &al))])
    });
    finish_ints(&env, run)
}

#[no_mangle]
pub extern "system" fn Java_com_music_nova_playback_smart_TransitionPlannerRust_nativePlanWsola(
    env: JNIEnv,
    _: JObject,
    doubles: JDoubleArray,
) -> jdoubleArray {
    let run = std::panic::catch_unwind(|| -> Option<Vec<f64>> {
        let data = read_jdoubles(&env, &doubles)?;
        let mut cur = Cursor { data: &data };
        let duration = cur.next()?;
        let next_duration = cur.next()?;
        let out_a = cur.analysis()?;
        let in_a = cur.analysis()?;
        if !cur.data.is_empty() {
            return None;
        }
        match plan_wsola_transition(&out_a, &in_a, duration, next_duration)? {
            Err(code) => Some(vec![0.0, code as f64]),
            Ok(p) => Some(vec![
                1.0,
                p.tier,
                p.beat_confidence,
                p.mix_out_type as f64,
                if p.vocal_clash { 1.0 } else { 0.0 },
                p.transition_start,
                p.transition_end,
                p.overlap_seconds,
                p.beats as f64,
                p.fade_beats as f64,
                p.handoff_fraction,
                p.bed_position,
                p.bass_swap_fraction,
                p.filter_sweep,
                p.outgoing_bpm,
                p.incoming_bpm,
                p.stretch_ratio,
                p.incoming_cue_time,
                p.incoming_drop_time,
                p.incoming_handoff_time,
                p.incoming_resume_time,
            ]),
        }
    });
    finish_doubles(&env, run)
}

#[no_mangle]
pub extern "system" fn Java_com_music_nova_playback_smart_TransitionPlannerRust_nativePlanTransition(
    env: JNIEnv,
    _: JObject,
    doubles: JDoubleArray,
) -> jdoubleArray {
    let run = std::panic::catch_unwind(|| -> Option<Vec<f64>> {
        let data = read_jdoubles(&env, &doubles)?;
        let mut cur = Cursor { data: &data };
        let p = PlanParams {
            cur_track_dur_sec: cur.next()?,
            nxt_track_dur_sec: cur.next()?,
            current_time: cur.next()?,
            duration: cur.next()?,
            fade_seconds: cur.next()?,
            min_fade_seconds: cur.next()?,
            mode: cur.next()? as i32,
            album_sequential: cur.flag()?,
            same_album: cur.flag()?,
            spoken_or_live: cur.flag()?,
            advanced: cur.flag()?,
            phrase_bars: cur.next()? as i32,
            mix_window: cur.flag()?,
        };
        let out_a = cur.analysis()?;
        let in_a = cur.analysis()?;
        if !cur.data.is_empty() {
            return None;
        }
        Some(plan_transition(&out_a, &in_a, &p)?.encode())
    });
    finish_doubles(&env, run)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u16s(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    #[test]
    fn spoken_and_live_regex_parity() {
        assert!(!is_spoken_or_live(&u16s("Live It Up"), &u16s("Nicky"), &[]));
        assert!(!is_spoken_or_live(
            &u16s("Lightning Crashes"),
            &u16s("Live"),
            &[]
        ));
        assert!(is_spoken_or_live(
            &u16s("Bohemian (Live)"),
            &u16s("Queen"),
            &[]
        ));
        assert!(is_spoken_or_live(&u16s("Creep [Live]"), &u16s("RH"), &[]));
        assert!(is_spoken_or_live(
            &u16s("Hello – Live from Royal Albert"),
            &u16s("Adele"),
            &[]
        ));
        assert!(is_spoken_or_live(&u16s("Hello — Live"), &[], &[]));
        assert!(is_spoken_or_live(
            &u16s("Song"),
            &[],
            &u16s("Live: At The Hall")
        ));
        assert!(is_spoken_or_live(
            &u16s("Song"),
            &[],
            &u16s("Live at Wembley")
        ));
        assert!(is_spoken_or_live(
            &u16s("Episode 12"),
            &u16s("Some Podcast"),
            &[]
        ));
        assert!(!is_spoken_or_live(
            &u16s("Song (Live atmosphere)"),
            &[],
            &[]
        ));
        assert!(is_spoken_or_live(
            &u16s("Song - Live at Wembley\n "),
            &[],
            &[]
        ));
        assert!(is_spoken_or_live(
            &u16s("Song - Live at Wembley\n\n"),
            &[],
            &[]
        ));
        assert!(!is_spoken_or_live(
            &u16s("Song - Live at Wembley\nextra"),
            &[],
            &[]
        ));
        assert!(!is_spoken_or_live(
            &u16s("Song - Live at Wembley\u{2028} "),
            &[],
            &[]
        ));
    }

    #[test]
    fn whole_bars_ties_even_and_round_rate_half_pos_inf() {
        // whole_bars uses IEEE round_ties_even: 0.5 -> 0 (not 1), 1.5 -> 2, 2.5 -> 2!
        // When bars == 0 (< 1), returns original `seconds`.
        assert_eq!(whole_bars(1.0, 0.5, 10.0), 1.0); // 1 / 2 = 0.5 -> 0 -> unchanged
        assert_eq!(whole_bars(3.0, 0.5, 10.0), 4.0); // 3 / 2 = 1.5 -> 2 -> 4.0
        assert_eq!(whole_bars(5.0, 0.5, 10.0), 4.0); // 5 / 2 = 2.5 -> 2 -> 4.0
                                                     // round_rate uses JVM Math.round (half toward +∞).
        assert_eq!(round_rate(1.00005), 1.0001);
        assert_eq!(round_rate(1.00004), 1.0);
    }

    #[test]
    fn guard_order_album_sequential_before_spoken_before_short_interlude() {
        let empty = AnalysisInput {
            bpm: 120.0,
            beat_interval: 0.5,
            beat_confidence: 0.8,
            duration: 30.0,
            content_end_time: 0.0,
            mix_in_time: 0.0,
            mix_out_time: 0.0,
            intro_end_time: 0.0,
            outro_start_time: 0.0,
            audible_start_time: None,
            pickup_time: None,
            first_beat: 0.0,
            vocal_probability: 0.0,
            trusted_key_idx: -1,
            trusted_key_mode: -1,
            ready_for_track: true,
            downbeats: &[],
            phrase_boundaries: &[],
            energy_times: &[],
            energy_vals: &[],
            low_times: &[],
            low_vals: &[],
            vocal_mask: &[],
            mix_in_times: &[],
            mix_in_scores: &[],
            mix_in_types: Vec::new(),
            mix_out_times: &[],
            mix_out_scores: &[],
            mix_out_types: Vec::new(),
        };
        let p = PlanParams {
            cur_track_dur_sec: 30.0,
            nxt_track_dur_sec: 30.0,
            current_time: 0.0,
            duration: 30.0,
            fade_seconds: 6.0,
            min_fade_seconds: 1.0,
            mode: MODE_SMART,
            album_sequential: true,
            same_album: true,
            spoken_or_live: true,
            advanced: false,
            phrase_bars: 0,
            mix_window: false,
        };
        let res = plan_transition(&empty, &empty, &p).unwrap();
        assert_eq!(res.style, STYLE_GAPLESS);
        assert_eq!(res.reason_code, R_BEFORE_GAPLESS);

        let p_spoken = PlanParams {
            album_sequential: false,
            ..p
        };
        let res_spoken = plan_transition(&empty, &empty, &p_spoken).unwrap();
        assert!(res_spoken.blocked);
        assert_eq!(res_spoken.reason_code, R_BLOCKED_SPEECH_OR_LIVE);
    }
}
