/*
 * Nova: the Automix loop mix, a DJ transition on two beat-tracked songs.
 * Ported from the web player's playback/automix/engine/loopMix.ts (which
 * builds on AutoMix by David Finnegan, AGPL-3.0; see that folder's NOTICE.md).
 *
 * Copyright (C) 2026 Kushagra Singh
 *
 * This program is free software: you can redistribute it and/or modify it
 * under the terms of the GNU Affero General Public License as published by
 * the Free Software Foundation, either version 3 of the License, or (at your
 * option) any later version. Combined into NikoMusic (GPL-3.0-or-later) under
 * section 13 of the AGPL.
 */

//! Loop-mix planning, vocal mask stats, sung-span padding, and beat-clock construction.
//! Ported from `shared/src/commonMain/kotlin/com/music/nova/playback/smart/LoopMix.kt`.
//!
//! No strings cross JNI: rejections emit compact reason codes plus rejection counts,
//! and `nativePlanWithClock` / `nativeBuildClock` return the full `beatTimes` array once
//! per pair setup so playback ticks stay in Kotlin.

use crate::syllable_runs::read_jlongs;
use crate::transition_policy::{
    finish_doubles, jvm_f64_cmp, kotlin_max, kotlin_min, read_jdoubles, read_jints,
    VOCAL_ACTIVE_THRESHOLD,
};
use jni::objects::{JBooleanArray, JDoubleArray, JFloatArray, JIntArray, JLongArray, JObject};
use jni::sys::{jdouble, jdoubleArray, jint};
use jni::JNIEnv;

const LOOP_BARS: i32 = 4;
const LOOP_LENGTHS: [i32; 3] = [4, 2, 1];
const ENTER_BARS: i32 = 4;
const EXIT_BARS: i32 = 2;
const SETTLE_BARS: i32 = 2;
const MAX_BPM_PER_BAR: f64 = 2.5;
const MIN_RAMP_BARS: i32 = 2;
const MAX_RAMP_BARS: i32 = 24;
const MAX_SUNG_SHARE: f64 = 0.03;
const MAX_SUNG_RUN_SEC: f64 = 0.2;
const MIN_MASK_COVERAGE: f64 = 0.8;
const LYRIC_GUARD_SEC: f64 = 0.3;
const LYRIC_LEAD_SEC: f64 = 0.15;
const LYRIC_TAIL_SEC: f64 = 0.35;
const LYRIC_OPEN_LINE_SEC: f64 = 10.0;
const OPEN_LINE_CERTAIN_SEC: f64 = 2.0;
const MIN_LOUDNESS: f64 = 0.6;
const SILENT_RMS: f64 = 0.01;
const OUT_SEARCH_SEC: f64 = 60.0;
const IN_SEARCH_SEC: f64 = 45.0;

// Check ordinals matching LoopMix.Check.
const CHECK_LYRICS: f64 = 0.0;
const CHECK_MASK: f64 = 1.0;
const CHECK_LYRICS_AND_MASK: f64 = 2.0;

// Rejection reason codes (formatted verbatim into `why: StringBuilder` in Kotlin).
const REJECT_VIDEO: f64 = 1.0;
const REJECT_NO_OUT_GRID: f64 = 2.0;
const REJECT_NO_IN_GRID: f64 = 3.0;
const REJECT_OUT: f64 = 4.0;
const REJECT_IN: f64 = 5.0;
const REJECT_RAMP_TOO_STEEP: f64 = 6.0;

/// Matches JVM `Math.round(double)` -> `Int` (`kotlin.math.roundToInt()`):
/// half toward `+∞`, `0` on NaN, clamping to `i32::MIN..=i32::MAX`,
/// ensuring `0.49999999999999994 -> 0`, `0.5 -> 1`, and `-1.5 -> -1`.
#[inline]
pub(crate) fn kotlin_round_to_int(x: f64) -> i32 {
    if x.is_nan() {
        return 0;
    }
    let rounded = if x.abs() >= 4_503_599_627_370_496.0 {
        x
    } else {
        let floor = x.floor();
        if x - floor >= 0.5 {
            floor + 1.0
        } else {
            floor
        }
    };
    if rounded >= i32::MAX as f64 {
        i32::MAX
    } else if rounded <= i32::MIN as f64 {
        i32::MIN
    } else {
        rounded as i32
    }
}

#[inline]
fn rms_from_level(level: f64) -> f64 {
    if level <= 0.0 {
        0.0
    } else {
        10.0_f64.powf((level * 60.0 - 60.0) / 20.0)
    }
}

#[derive(Clone, Copy)]
struct CurveWindowRef {
    start_time: f64,
    frame_rate: f64,
    offset: usize,
    len: usize,
}

#[derive(Clone, Copy)]
struct Span {
    start: f64,
    end: f64,
    certain_until: f64,
}

#[derive(Clone, Copy)]
struct Line {
    time_ms: i64,
    end_ms: i64,
    has_end: bool,
    blank: bool,
}

struct Grid {
    beat_sec: f64,
    anchor: f64,
}

impl Grid {
    fn bar_sec(&self) -> f64 {
        self.beat_sec * 4.0
    }
}

struct SideInput<'a> {
    duration: f64,
    bpm: f64,
    beat_interval: f64,
    first_beat: f64,
    content_end_time: f64,
    downbeats: &'a [f64],
    side: Option<(f64, &'a [f64])>,
    level_windows: Vec<CurveWindowRef>,
    energy_curve: Vec<(f64, f64)>,
    vocal_windows: Vec<CurveWindowRef>,
    sung: Option<Vec<Span>>,
}

#[derive(Clone, Copy, Default)]
struct Rejections {
    loops: i32,
    quiet: i32,
    lyrics: i32,
    unmasked: i32,
    sung: i32,
}

#[derive(Clone, Copy)]
struct Clean {
    start: f64,
    end: f64,
    bars: i32,
    vocal: f64,
    check: f64,
}

struct ClockData {
    settle_beats: i32,
    ramp_from: i32,
    ramp_to: i32,
    beat_times: Vec<f64>,
}

fn read_jfloats(env: &JNIEnv, array: &JFloatArray) -> Option<Vec<f32>> {
    let len = usize::try_from(env.get_array_length(array).ok()?).ok()?;
    let mut out = Vec::new();
    out.try_reserve_exact(len).ok()?;
    let mut chunk = [0f32; 2048];
    let mut offset = 0usize;
    while offset < len {
        let take = (len - offset).min(chunk.len());
        let start = i32::try_from(offset).ok()?;
        env.get_float_array_region(array, start, &mut chunk[..take])
            .ok()?;
        out.extend_from_slice(&chunk[..take]);
        offset += take;
    }
    Some(out)
}

fn read_jbooleans(env: &JNIEnv, array: &JBooleanArray) -> Option<Vec<bool>> {
    let len = usize::try_from(env.get_array_length(array).ok()?).ok()?;
    let mut out = Vec::new();
    out.try_reserve_exact(len).ok()?;
    let mut chunk = [0u8; 8192];
    let mut offset = 0usize;
    while offset < len {
        let take = (len - offset).min(chunk.len());
        let start = i32::try_from(offset).ok()?;
        env.get_boolean_array_region(array, start, &mut chunk[..take])
            .ok()?;
        out.extend(chunk[..take].iter().map(|&b| b != 0));
        offset += take;
    }
    Some(out)
}

fn sung_spans(lines: &[Line]) -> Option<Vec<Span>> {
    let mut sorted = Vec::new();
    sorted.try_reserve_exact(lines.len()).ok()?;
    sorted.extend_from_slice(lines);
    sorted.sort_by_key(|line| line.time_ms);

    let mut spans = Vec::new();
    for (index, line) in sorted.iter().enumerate() {
        if line.blank {
            continue;
        }
        let start = line.time_ms as f64 / 1000.0;
        let next = sorted
            .get(index + 1..)?
            .iter()
            .find(|other| other.time_ms > line.time_ms)
            .map(|other| other.time_ms);
        let stated = line.has_end && line.end_ms > line.time_ms;
        let end = if stated {
            line.end_ms as f64 / 1000.0
        } else {
            kotlin_min(
                start + LYRIC_OPEN_LINE_SEC,
                next.unwrap_or_else(|| line.time_ms.wrapping_add(10_000)) as f64 / 1000.0,
            )
        };
        let certain = if stated {
            end
        } else {
            kotlin_min(end, start + OPEN_LINE_CERTAIN_SEC)
        };
        spans.try_reserve(1).ok()?;
        spans.push(Span {
            start: start - LYRIC_LEAD_SEC,
            end: end + LYRIC_TAIL_SEC,
            certain_until: certain + LYRIC_TAIL_SEC,
        });
    }
    Some(spans)
}

fn mask_stats(
    windows: &[CurveWindowRef],
    values: &[f32],
    from: f64,
    to: f64,
) -> Option<Option<(f64, f64)>> {
    let mut sung = 0i64;
    let mut n = 0i64;
    let mut covered = 0.0;
    let mut run = 0i32;
    let mut longest = 0i32;
    let mut fps = 1.0;

    for win in windows {
        let end_off = win.offset.checked_add(win.len)?;
        let slice = values.get(win.offset..end_off)?;
        let len_i32 = i32::try_from(win.len).ok()?;
        let a = 0.max(((from - win.start_time) * win.frame_rate).ceil() as i32);
        let b = len_i32.min(((to - win.start_time) * win.frame_rate).floor() as i32);
        if b > a {
            let a_usize = usize::try_from(a).ok()?;
            let b_usize = usize::try_from(b).ok()?;
            for &raw in slice.get(a_usize..b_usize)? {
                n += 1;
                // Promote f32 -> f64 and apply strict `>` matching LoopMix.kt:456.
                if (raw as f64) > VOCAL_ACTIVE_THRESHOLD {
                    sung += 1;
                    run += 1;
                    longest = longest.max(run);
                } else {
                    run = 0;
                }
            }
            covered += (b - a) as f64 / win.frame_rate;
            fps = win.frame_rate;
        }
    }

    if n > 0 && covered >= (to - from) * MIN_MASK_COVERAGE {
        Some(Some((sung as f64 / n as f64, longest as f64 / fps)))
    } else {
        Some(None)
    }
}

fn mean_rms(windows: &[CurveWindowRef], values: &[f32], from: f64, to: f64) -> Option<f64> {
    let mut sum_squares = 0.0;
    let mut count = 0i64;
    for win in windows {
        let end_off = win.offset.checked_add(win.len)?;
        let slice = values.get(win.offset..end_off)?;
        let len_i32 = i32::try_from(win.len).ok()?;
        let a = 0.max(((from - win.start_time) * win.frame_rate).ceil() as i32);
        let b = len_i32.min(((to - win.start_time) * win.frame_rate).floor() as i32);
        if b > a {
            let a_usize = usize::try_from(a).ok()?;
            let b_usize = usize::try_from(b).ok()?;
            for &raw in slice.get(a_usize..b_usize)? {
                let rms = rms_from_level(raw as f64);
                sum_squares += rms * rms;
                count += 1;
            }
        }
    }
    Some(if count == 0 {
        f64::NAN
    } else {
        (sum_squares / count as f64).sqrt()
    })
}

fn quietest_bar(
    windows: &[CurveWindowRef],
    values: &[f32],
    start: f64,
    end: f64,
    bars: i32,
) -> Option<f64> {
    if windows.is_empty() {
        return Some(f64::NAN);
    }
    let mut quietest = f64::INFINITY;
    let bar = (end - start) / bars as f64;
    for b in 0..bars {
        let rms = mean_rms(
            windows,
            values,
            start + b as f64 * bar,
            start + (b + 1) as f64 * bar,
        )?;
        if rms.is_nan() {
            return Some(f64::NAN);
        }
        quietest = kotlin_min(quietest, rms);
    }
    Some(quietest)
}

fn quietest_energy_bar(samples: &[(f64, f64)], start: f64, end: f64, bars: i32) -> f64 {
    if samples.is_empty() {
        return f64::NAN;
    }
    let mut quietest = f64::INFINITY;
    let bar = (end - start) / bars as f64;
    for b in 0..bars {
        let from = start + b as f64 * bar;
        let to = start + (b + 1) as f64 * bar;
        let mut sum = 0.0;
        let mut count = 0i64;
        for &(time, energy) in samples {
            if time >= from && time < to && energy.is_finite() {
                sum += kotlin_max(0.0, energy);
                count += 1;
            }
        }
        if count == 0 {
            return f64::NAN;
        }
        quietest = kotlin_min(quietest, sum / count as f64);
    }
    quietest
}

fn constant_grid(input: &SideInput<'_>) -> Option<Grid> {
    let beat = if input.beat_interval.is_finite() && input.beat_interval > 0.0 {
        input.beat_interval
    } else if input.bpm.is_finite() && input.bpm > 0.0 {
        60.0 / input.bpm
    } else {
        return None;
    };
    let anchor = input
        .downbeats
        .iter()
        .copied()
        .find(|v| v.is_finite())
        .unwrap_or(input.first_beat);
    if !anchor.is_finite() {
        return None;
    }
    Some(Grid {
        beat_sec: beat,
        anchor,
    })
}

fn nearest(sorted: &[f64], target: f64) -> Option<f64> {
    if sorted.is_empty() {
        return None;
    }
    let mut low = 0usize;
    let mut high = sorted.len() - 1;
    while low < high {
        let mid = (low + high) >> 1;
        if sorted[mid] < target {
            low = mid + 1;
        } else {
            high = mid;
        }
    }
    let after = *sorted.get(low)?;
    if low == 0 {
        return Some(after);
    }
    let before = *sorted.get(low - 1)?;
    // Tie-break `<=` picks `before` (earlier downbeat).
    Some(if (before - target).abs() <= (after - target).abs() {
        before
    } else {
        after
    })
}

fn loops_between(
    side: Option<(f64, &[f64])>,
    grid: &Grid,
    from: f64,
    to: f64,
    bars: i32,
) -> Option<Vec<(f64, f64)>> {
    let mut loops = Vec::new();
    let bars_usize = usize::try_from(bars).ok()?;
    if let Some((side_bpm, downs)) = side {
        if side_bpm > 0.0 && downs.len() >= bars_usize.saturating_add(1) {
            let beat = 60.0 / side_bpm;
            for &start in downs {
                if start < from {
                    continue;
                }
                let target = start + (bars * 4) as f64 * beat;
                let Some(end) = nearest(downs, target) else {
                    break;
                };
                if (end - target).abs() > beat / 4.0 || end > to {
                    continue;
                }
                loops.try_reserve(1).ok()?;
                loops.push((start, end));
            }
            if !loops.is_empty() {
                return Some(loops);
            }
        }
    }
    if to < from {
        return Some(loops);
    }
    let bar = grid.bar_sec();
    if !bar.is_finite() || bar <= 0.0 {
        return Some(loops);
    }
    let length = bars as f64 * bar;
    let mut t = grid.anchor + ((from - grid.anchor) / bar).ceil() * bar;
    while t.is_finite() && t + length <= to {
        loops.try_reserve(1).ok()?;
        loops.push((t, t + length));
        let next = t + bar;
        if next == t {
            break;
        }
        t = next;
    }
    Some(loops)
}

fn first_clean(
    input: &SideInput<'_>,
    floats: &[f32],
    grid: &Grid,
    from: f64,
    to: f64,
    reverse: bool,
) -> Option<(Option<Clean>, Rejections)> {
    let mut count = Rejections::default();
    for bars in LOOP_LENGTHS {
        let mut loops = loops_between(input.side, grid, from, to, bars)?;
        if loops.is_empty() {
            continue;
        }
        if reverse {
            loops.reverse();
        }
        count.loops = count.loops.saturating_add(i32::try_from(loops.len()).ok()?);

        let mut louds = Vec::new();
        louds.try_reserve_exact(loops.len()).ok()?;
        let mut known = Vec::new();
        for &(start, end) in &loops {
            let loud = if input.content_end_time > 0.0 && end > input.content_end_time + 0.5 {
                0.0
            } else {
                let level_quiet = quietest_bar(&input.level_windows, floats, start, end, bars)?;
                if !level_quiet.is_nan() {
                    level_quiet
                } else {
                    quietest_energy_bar(&input.energy_curve, start, end, bars)
                }
            };
            louds.push(loud);
            if !loud.is_nan() {
                known.try_reserve(1).ok()?;
                known.push(loud);
            }
        }
        known.sort_by(|&a, &b| jvm_f64_cmp(a, b));
        let typical = if known.is_empty() {
            f64::NAN
        } else {
            let idx = (known.len() - 1).min((known.len() as f64 * 0.6).floor() as usize);
            *known.get(idx)?
        };

        for (&(start, end), &loud) in loops.iter().zip(louds.iter()) {
            if !loud.is_nan() && (loud < typical * MIN_LOUDNESS || loud <= SILENT_RMS) {
                count.quiet += 1;
                continue;
            }
            if let Some(sung) = &input.sung {
                let guard_from = start - LYRIC_GUARD_SEC;
                let mut any_touching = false;
                let mut any_certain = false;
                for span in sung {
                    if span.start < end && span.end > guard_from {
                        any_touching = true;
                        if span.certain_until > guard_from {
                            any_certain = true;
                            break;
                        }
                    }
                }
                if any_certain {
                    count.lyrics += 1;
                    continue;
                }
                if !any_touching {
                    return Some((
                        Some(Clean {
                            start,
                            end,
                            bars,
                            vocal: 0.0,
                            check: CHECK_LYRICS,
                        }),
                        count,
                    ));
                }
                let Some((share, longest_run_sec)) =
                    mask_stats(&input.vocal_windows, floats, start - grid.beat_sec, end)?
                else {
                    count.unmasked += 1;
                    continue;
                };
                if share > MAX_SUNG_SHARE || longest_run_sec > MAX_SUNG_RUN_SEC {
                    count.sung += 1;
                    continue;
                }
                return Some((
                    Some(Clean {
                        start,
                        end,
                        bars,
                        vocal: share,
                        check: CHECK_LYRICS_AND_MASK,
                    }),
                    count,
                ));
            }
            let Some((share, longest_run_sec)) =
                mask_stats(&input.vocal_windows, floats, start - grid.beat_sec, end)?
            else {
                count.unmasked += 1;
                continue;
            };
            if share > MAX_SUNG_SHARE || longest_run_sec > MAX_SUNG_RUN_SEC {
                count.sung += 1;
                continue;
            }
            return Some((
                Some(Clean {
                    start,
                    end,
                    bars,
                    vocal: share,
                    check: CHECK_MASK,
                }),
                count,
            ));
        }
    }
    Some((None, count))
}

fn build_clock(
    out_bpm: f64,
    in_bpm: f64,
    fold: f64,
    enter_bars: i32,
    ramp_bars: i32,
    total_bars: i32,
) -> Option<ClockData> {
    let beats = total_bars.checked_mul(4)?;
    let settle_beats = kotlin_round_to_int((SETTLE_BARS * 4) as f64 / fold);
    let ramp_from = enter_bars.checked_mul(4)?;
    let ramp_to = enter_bars.checked_add(ramp_bars)?.checked_mul(4)?;
    let target_bpm = in_bpm / fold;
    let total_steps = beats.checked_add(settle_beats)?;
    if total_steps < 0 {
        return None;
    }
    let steps_usize = usize::try_from(total_steps).ok()?;
    let mut beat_times = Vec::new();
    beat_times
        .try_reserve_exact(steps_usize.checked_add(1)?)
        .ok()?;
    beat_times.push(0.0);
    for k in 0..total_steps {
        let tempo = if k < ramp_from {
            out_bpm
        } else if k >= ramp_to {
            target_bpm
        } else {
            let t = (k as f64 - ramp_from as f64 + 0.5) / (ramp_to - ramp_from) as f64;
            out_bpm + (target_bpm - out_bpm) * t * t * (3.0 - 2.0 * t)
        };
        let prev = *beat_times.last()?;
        beat_times.push(prev + 60.0 / tempo);
    }
    Some(ClockData {
        settle_beats,
        ramp_from,
        ramp_to,
        beat_times,
    })
}

fn push_reject(code: f64, rej: Rejections) -> Vec<f64> {
    vec![
        0.0,
        code,
        rej.loops as f64,
        rej.quiet as f64,
        rej.lyrics as f64,
        rej.sung as f64,
        rej.unmasked as f64,
    ]
}

#[allow(clippy::too_many_arguments)]
fn plan_with_clock(
    out_in: &SideInput<'_>,
    inn_in: &SideInput<'_>,
    floats: &[f32],
    earliest_out_sec: f64,
    out_video: bool,
    in_video: bool,
) -> Option<Vec<f64>> {
    if out_video || in_video {
        return Some(vec![0.0, REJECT_VIDEO]);
    }
    let Some(out_grid) = constant_grid(out_in) else {
        return Some(vec![0.0, REJECT_NO_OUT_GRID]);
    };
    let Some(in_grid) = constant_grid(inn_in) else {
        return Some(vec![0.0, REJECT_NO_IN_GRID]);
    };

    let out_end = out_in.duration - 0.5;
    let out_first = kotlin_max(earliest_out_sec, out_in.duration - OUT_SEARCH_SEC);
    let (out_pick_opt, out_rej) = first_clean(out_in, floats, &out_grid, out_first, out_end, true)?;
    let Some(out_pick) = out_pick_opt else {
        return Some(push_reject(REJECT_OUT, out_rej));
    };

    let in_end = kotlin_min(
        IN_SEARCH_SEC + LOOP_BARS as f64 * in_grid.bar_sec(),
        inn_in.duration - 20.0,
    );
    let (in_pick_opt, in_rej) = first_clean(inn_in, floats, &in_grid, 0.0, in_end, false)?;
    let Some(in_pick) = in_pick_opt else {
        return Some(push_reject(REJECT_IN, in_rej));
    };

    let out_beat = (out_pick.end - out_pick.start) / (out_pick.bars * 4) as f64;
    let in_beat = (in_pick.end - in_pick.start) / (in_pick.bars * 4) as f64;
    let out_bpm = 60.0 / out_beat;
    let in_bpm = 60.0 / in_beat;

    // `minBy` order [1.0, 2.0, 0.5] with strict `<` keeps first on tie/NaN.
    let mut fold = 1.0;
    let mut best_dist = (in_bpm / fold / out_bpm).ln().abs();
    for candidate in [2.0_f64, 0.5_f64] {
        let dist = (in_bpm / candidate / out_bpm).ln().abs();
        if dist < best_dist {
            best_dist = dist;
            fold = candidate;
        }
    }
    let target = in_bpm / fold;
    let needed_ramp_bars = (1.5 * (target - out_bpm).abs() / MAX_BPM_PER_BAR).ceil() as i32;
    if needed_ramp_bars > MAX_RAMP_BARS {
        return Some(vec![0.0, REJECT_RAMP_TOO_STEEP]);
    }
    let ramp_bars = needed_ramp_bars.clamp(MIN_RAMP_BARS, MAX_RAMP_BARS);
    let in_loop_out_bars = in_pick.bars as f64 / fold;
    let total_bars = kotlin_round_to_int(
        ((ENTER_BARS + ramp_bars + EXIT_BARS) as f64 / in_loop_out_bars).ceil() * in_loop_out_bars,
    );
    let exit_bars = total_bars - ENTER_BARS - ramp_bars;

    let clock = build_clock(out_bpm, in_bpm, fold, ENTER_BARS, ramp_bars, total_bars)?;
    let mut out = Vec::new();
    out.try_reserve_exact(24usize.checked_add(clock.beat_times.len())?)
        .ok()?;
    out.extend_from_slice(&[
        1.0,
        out_pick.start,
        out_pick.end,
        out_pick.bars as f64,
        out_beat,
        out_bpm,
        out_pick.vocal,
        out_pick.check,
        in_pick.start,
        in_pick.end,
        in_pick.bars as f64,
        in_beat,
        in_bpm,
        in_pick.vocal,
        in_pick.check,
        fold,
        ENTER_BARS as f64,
        ramp_bars as f64,
        exit_bars as f64,
        total_bars as f64,
        clock.settle_beats as f64,
        clock.ramp_from as f64,
        clock.ramp_to as f64,
        clock.beat_times.len() as f64,
    ]);
    out.extend_from_slice(&clock.beat_times);
    Some(out)
}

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

    fn windows(&mut self, floats_len: usize) -> Option<Vec<CurveWindowRef>> {
        let count = self.count()?;
        let mut out = Vec::new();
        out.try_reserve_exact(count).ok()?;
        for _ in 0..count {
            let start_time = self.next()?;
            let frame_rate = self.next()?;
            let offset = self.count()?;
            let len = self.count()?;
            if offset.checked_add(len)? > floats_len {
                return None;
            }
            out.push(CurveWindowRef {
                start_time,
                frame_rate,
                offset,
                len,
            });
        }
        Some(out)
    }

    fn side(&mut self, floats_len: usize) -> Option<SideInput<'a>> {
        let duration = self.next()?;
        let bpm = self.next()?;
        let beat_interval = self.next()?;
        let first_beat = self.next()?;
        let content_end_time = self.next()?;
        let down_len = self.count()?;
        let downbeats = self.slice(down_len)?;
        let side = if self.flag()? {
            let side_bpm = self.next()?;
            let sd_len = self.count()?;
            let side_downs = self.slice(sd_len)?;
            Some((side_bpm, side_downs))
        } else {
            None
        };
        let level_windows = self.windows(floats_len)?;
        let energy_len = self.count()?;
        let mut energy_curve = Vec::new();
        energy_curve.try_reserve_exact(energy_len).ok()?;
        for _ in 0..energy_len {
            energy_curve.push((self.next()?, self.next()?));
        }
        let vocal_windows = self.windows(floats_len)?;
        let sung = if self.flag()? {
            let sung_len = self.count()?;
            let mut spans = Vec::new();
            spans.try_reserve_exact(sung_len).ok()?;
            for _ in 0..sung_len {
                spans.push(Span {
                    start: self.next()?,
                    end: self.next()?,
                    certain_until: self.next()?,
                });
            }
            Some(spans)
        } else {
            None
        };
        Some(SideInput {
            duration,
            bpm,
            beat_interval,
            first_beat,
            content_end_time,
            downbeats,
            side,
            level_windows,
            energy_curve,
            vocal_windows,
            sung,
        })
    }
}

#[no_mangle]
pub extern "system" fn Java_com_music_nova_playback_smart_LoopMixRust_nativeSungSpans(
    env: JNIEnv,
    _: JObject,
    time_ms: JLongArray,
    end_ms: JLongArray,
    has_end: JBooleanArray,
    blank: JBooleanArray,
) -> jdoubleArray {
    let run = std::panic::catch_unwind(|| -> Option<Vec<f64>> {
        let times = read_jlongs(&env, &time_ms)?;
        let ends = read_jlongs(&env, &end_ms)?;
        let has_ends = read_jbooleans(&env, &has_end)?;
        let blanks = read_jbooleans(&env, &blank)?;
        let n = times.len();
        if ends.len() != n || has_ends.len() != n || blanks.len() != n {
            return None;
        }
        let mut lines = Vec::new();
        lines.try_reserve_exact(n).ok()?;
        for i in 0..n {
            lines.push(Line {
                time_ms: times[i],
                end_ms: ends[i],
                has_end: has_ends[i],
                blank: blanks[i],
            });
        }
        let spans = sung_spans(&lines)?;
        let mut out = Vec::new();
        out.try_reserve_exact(2usize.checked_add(spans.len().checked_mul(3)?)?)
            .ok()?;
        out.push(1.0);
        out.push(spans.len() as f64);
        for span in spans {
            out.push(span.start);
            out.push(span.end);
            out.push(span.certain_until);
        }
        Some(out)
    });
    finish_doubles(&env, run)
}

#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn Java_com_music_nova_playback_smart_LoopMixRust_nativeMaskStats(
    env: JNIEnv,
    _: JObject,
    win_starts: JDoubleArray,
    win_rates: JDoubleArray,
    win_offsets: JIntArray,
    win_lengths: JIntArray,
    values: JFloatArray,
    from: jdouble,
    to: jdouble,
) -> jdoubleArray {
    let run = std::panic::catch_unwind(|| -> Option<Vec<f64>> {
        let starts = read_jdoubles(&env, &win_starts)?;
        let rates = read_jdoubles(&env, &win_rates)?;
        let offsets = read_jints(&env, &win_offsets)?;
        let lengths = read_jints(&env, &win_lengths)?;
        let vals = read_jfloats(&env, &values)?;
        let n = starts.len();
        if rates.len() != n || offsets.len() != n || lengths.len() != n {
            return None;
        }
        let mut windows = Vec::new();
        windows.try_reserve_exact(n).ok()?;
        for i in 0..n {
            let offset = usize::try_from(offsets[i]).ok()?;
            let len = usize::try_from(lengths[i]).ok()?;
            if offset.checked_add(len)? > vals.len() {
                return None;
            }
            windows.push(CurveWindowRef {
                start_time: starts[i],
                frame_rate: rates[i],
                offset,
                len,
            });
        }
        match mask_stats(&windows, &vals, from, to)? {
            None => Some(vec![0.0]),
            Some((share, longest)) => Some(vec![1.0, share, longest]),
        }
    });
    finish_doubles(&env, run)
}

#[no_mangle]
pub extern "system" fn Java_com_music_nova_playback_smart_LoopMixRust_nativeBuildClock(
    env: JNIEnv,
    _: JObject,
    out_bpm: jdouble,
    in_bpm: jdouble,
    fold: jdouble,
    enter_bars: jint,
    ramp_bars: jint,
    total_bars: jint,
) -> jdoubleArray {
    let run = std::panic::catch_unwind(|| -> Option<Vec<f64>> {
        let clock = build_clock(out_bpm, in_bpm, fold, enter_bars, ramp_bars, total_bars)?;
        let mut out = Vec::new();
        out.try_reserve_exact(5usize.checked_add(clock.beat_times.len())?)
            .ok()?;
        out.extend_from_slice(&[
            1.0,
            clock.settle_beats as f64,
            clock.ramp_from as f64,
            clock.ramp_to as f64,
            clock.beat_times.len() as f64,
        ]);
        out.extend_from_slice(&clock.beat_times);
        Some(out)
    });
    finish_doubles(&env, run)
}

#[no_mangle]
pub extern "system" fn Java_com_music_nova_playback_smart_LoopMixRust_nativePlanWithClock(
    env: JNIEnv,
    _: JObject,
    doubles: JDoubleArray,
    floats: JFloatArray,
) -> jdoubleArray {
    let run = std::panic::catch_unwind(|| -> Option<Vec<f64>> {
        let d = read_jdoubles(&env, &doubles)?;
        let f = read_jfloats(&env, &floats)?;
        let mut cur = Cursor { data: &d };
        let earliest_out_sec = cur.next()?;
        let out_video = cur.flag()?;
        let in_video = cur.flag()?;
        let out_side = cur.side(f.len())?;
        let in_side = cur.side(f.len())?;
        if !cur.data.is_empty() {
            return None;
        }
        plan_with_clock(
            &out_side,
            &in_side,
            &f,
            earliest_out_sec,
            out_video,
            in_video,
        )
    });
    finish_doubles(&env, run)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jvm_round_to_int_half_toward_pos_inf_and_magic_double() {
        assert_eq!(kotlin_round_to_int(f64::NAN), 0);
        assert_eq!(kotlin_round_to_int(0.49999999999999994), 0);
        assert_eq!(kotlin_round_to_int(0.5), 1);
        assert_eq!(kotlin_round_to_int(-0.5), 0);
        assert_eq!(kotlin_round_to_int(-0.5000000000000001), -1);
        assert_eq!(kotlin_round_to_int(-1.5), -1);
        assert_eq!(kotlin_round_to_int(1.5), 2);
        assert_eq!(kotlin_round_to_int(f64::INFINITY), i32::MAX);
        assert_eq!(kotlin_round_to_int(f64::NEG_INFINITY), i32::MIN);
    }

    #[test]
    fn mask_stats_uses_last_fps_and_strict_gt_and_additive_coverage() {
        // Two overlapping windows: w0 has fps=10, w1 has fps=20; both contribute b > a.
        // Value 0.25f is NOT > 0.25 (strict >).
        let vals = [0.25_f32, 0.26_f32, 0.26_f32, 0.25_f32];
        let wins = [
            CurveWindowRef {
                start_time: 0.0,
                frame_rate: 10.0,
                offset: 0,
                len: 2,
            },
            CurveWindowRef {
                start_time: 0.0,
                frame_rate: 20.0,
                offset: 2,
                len: 2,
            },
        ];
        let (share, longest) = mask_stats(&wins, &vals, 0.0, 0.3).unwrap().unwrap();
        assert!((share - 0.5).abs() < 1e-12);
        // Longest run is 2 frames, divided by LAST window fps (20.0), not 10.0!
        assert!((longest - 0.1).abs() < 1e-12);
    }

    #[test]
    fn sung_spans_stable_sort_and_open_line_certainty() {
        let lines = [
            Line {
                time_ms: 10_000,
                end_ms: 0,
                has_end: false,
                blank: false,
            },
            Line {
                time_ms: 10_000,
                end_ms: 12_000,
                has_end: true,
                blank: false,
            },
            Line {
                time_ms: 16_000,
                end_ms: 0,
                has_end: false,
                blank: true, // still anchors `next` for earlier open line!
            },
        ];
        let spans = sung_spans(&lines).unwrap();
        assert_eq!(spans.len(), 2);
        assert!((spans[0].end - 16.35).abs() < 1e-12);
        assert!((spans[0].certain_until - 12.35).abs() < 1e-12);
        assert!((spans[1].end - 12.35).abs() < 1e-12);
        assert!((spans[1].certain_until - 12.35).abs() < 1e-12);
    }

    #[test]
    fn nearest_tie_breaks_earlier_and_video_rejection() {
        assert_eq!(nearest(&[1.0, 3.0, 5.0], 2.0), Some(1.0));
        assert_eq!(nearest(&[1.0, 3.0, 5.0], 4.0), Some(3.0));
        let empty = SideInput {
            duration: 100.0,
            bpm: 120.0,
            beat_interval: 0.5,
            first_beat: 0.0,
            content_end_time: 0.0,
            downbeats: &[],
            side: None,
            level_windows: Vec::new(),
            energy_curve: Vec::new(),
            vocal_windows: Vec::new(),
            sung: None,
        };
        assert_eq!(
            plan_with_clock(&empty, &empty, &[], 0.0, true, false).unwrap(),
            vec![0.0, REJECT_VIDEO]
        );
    }
}
