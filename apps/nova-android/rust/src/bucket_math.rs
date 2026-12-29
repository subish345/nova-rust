//! Pure counter arithmetic for listening-stats buckets (`plus`, `minus`, `isEmpty`).
//! Ported from `app/src/main/java/com/music/nova/data/stats/BucketMath.kt`.
//!
//! All string keys (`track.id`, `artistKey`, `albumKey`, `dayKey`, `moodKey`) are interned to
//! contiguous `i32` IDs in Kotlin so `ListeningStats.primaryArtist`, `Locale.ROOT` lowercasing,
//! serialization, and SHA-256 hashing stay in Kotlin with zero string-encoding drift.
//! Counter additions and subtractions use wrapping `i64`/`i32` arithmetic matching JVM semantics
//! before any `.max(0)` clamp, and `Vec` + `HashMap<i32, usize>` preserves `LinkedHashMap` order.

use crate::flac_tagger::{read_jbytes, write_jbytes};
use crate::queue_timeline::finish_ints;
use crate::syllable_runs::{finish_byte_array, read_jlongs};
use jni::objects::{JByteArray, JLongArray, JObject};
use jni::sys::{jbyteArray, jint, jintArray};
use jni::JNIEnv;
use std::collections::HashMap;

const TRACK_MIN_BYTES: usize = 48; // 4+4+8+4+8+4+4+8+4
const NAME_MIN_BYTES: usize = 32; // 4+4+8+4+4+4+4
const DAY_STATS_BYTES: usize = 16; // 4+8+4
const DAY_MS_BYTES: usize = 12; // 4+8
const MOOD_BYTES: usize = 8; // 4+4

const FLAG_TRACK_ALBUM: i32 = 1 << 0;
const FLAG_TRACK_ALBUM_ID: i32 = 1 << 1;
const FLAG_TRACK_ARTIST_ID: i32 = 1 << 2;
const FLAG_TRACK_ART: i32 = 1 << 3;

const FLAG_NAME_ART: i32 = 1 << 0;
const FLAG_NAME_ID: i32 = 1 << 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DayEntry {
    key_id: i32,
    ms: i64,
    plays: i32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TrackRec {
    key_id: i32,
    meta_flags: i32,
    ms: i64,
    plays: i32,
    last: i64,
    skips: i32,
    early_skips: i32,
    last_skipped_at: i64,
    days: Vec<DayEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct NameRec {
    key_id: i32,
    meta_flags: i32,
    ms: i64,
    plays: i32,
    skips: i32,
    early_skips: i32,
    days: Vec<DayEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct BucketRec {
    version: i32,
    hours: Vec<i64>,
    days: Vec<(i32, i64)>,
    tracks: Vec<TrackRec>,
    artists: Vec<NameRec>,
    albums: Vec<NameRec>,
    track_days: Option<Vec<DayEntry>>,
    artist_days: Option<Vec<DayEntry>>,
    album_days: Option<Vec<DayEntry>>,
    mood_counts: Vec<(i32, i32)>,
}

struct MergedTrack {
    primary_idx: i32,
    album_src: i32,
    album_id_src: i32,
    artist_id_src: i32,
    art_src: i32,
    ms: i64,
    plays: i32,
    last: i64,
    skips: i32,
    early_skips: i32,
    last_skipped_at: i64,
    days: Vec<DayEntry>,
    day_index: HashMap<i32, usize>,
}

struct MergedName {
    primary_idx: i32,
    art_src: i32,
    id_src: i32,
    ms: i64,
    plays: i32,
    skips: i32,
    early_skips: i32,
    days: Vec<DayEntry>,
    day_index: HashMap<i32, usize>,
}

struct Decoder<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Decoder<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    fn remaining(&self) -> usize {
        self.bytes.len().saturating_sub(self.pos)
    }

    fn take(&mut self, len: usize) -> Option<&'a [u8]> {
        let end = self.pos.checked_add(len)?;
        let slice = self.bytes.get(self.pos..end)?;
        self.pos = end;
        Some(slice)
    }

    fn read_u8(&mut self) -> Option<u8> {
        self.take(1)?.first().copied()
    }

    fn read_i32(&mut self) -> Option<i32> {
        let s = self.take(4)?;
        let arr: [u8; 4] = s.try_into().ok()?;
        Some(i32::from_be_bytes(arr))
    }

    fn read_i64(&mut self) -> Option<i64> {
        let s = self.take(8)?;
        let arr: [u8; 8] = s.try_into().ok()?;
        Some(i64::from_be_bytes(arr))
    }

    fn read_count(&mut self, min_elem_bytes: usize) -> Option<usize> {
        let raw = self.read_i32()?;
        let count = usize::try_from(raw).ok()?;
        let max_count = self.remaining() / min_elem_bytes;
        if count > max_count {
            return None;
        }
        Some(count)
    }

    fn read_day_stats(&mut self) -> Option<Vec<DayEntry>> {
        let count = self.read_count(DAY_STATS_BYTES)?;
        let mut out = Vec::new();
        out.try_reserve_exact(count).ok()?;
        for _ in 0..count {
            let key_id = self.read_i32()?;
            if key_id < 0 {
                return None;
            }
            let ms = self.read_i64()?;
            let plays = self.read_i32()?;
            out.push(DayEntry { key_id, ms, plays });
        }
        Some(out)
    }

    fn read_opt_day_stats(&mut self) -> Option<Option<Vec<DayEntry>>> {
        match self.read_u8()? {
            0 => Some(None),
            1 => Some(Some(self.read_day_stats()?)),
            _ => None,
        }
    }

    fn read_name_list(&mut self) -> Option<Vec<NameRec>> {
        let count = self.read_count(NAME_MIN_BYTES)?;
        let mut out = Vec::new();
        out.try_reserve_exact(count).ok()?;
        for _ in 0..count {
            let key_id = self.read_i32()?;
            if key_id < 0 {
                return None;
            }
            let meta_flags = self.read_i32()?;
            let ms = self.read_i64()?;
            let plays = self.read_i32()?;
            let skips = self.read_i32()?;
            let early_skips = self.read_i32()?;
            let days = self.read_day_stats()?;
            out.push(NameRec {
                key_id,
                meta_flags,
                ms,
                plays,
                skips,
                early_skips,
                days,
            });
        }
        Some(out)
    }

    fn read_bucket(&mut self) -> Option<BucketRec> {
        let version = self.read_i32()?;

        let hour_count = self.read_count(8)?;
        let mut hours = Vec::new();
        hours.try_reserve_exact(hour_count).ok()?;
        for _ in 0..hour_count {
            hours.push(self.read_i64()?);
        }

        let day_count = self.read_count(DAY_MS_BYTES)?;
        let mut days = Vec::new();
        days.try_reserve_exact(day_count).ok()?;
        for _ in 0..day_count {
            days.push((self.read_i32()?, self.read_i64()?));
        }

        let track_count = self.read_count(TRACK_MIN_BYTES)?;
        let mut tracks = Vec::new();
        tracks.try_reserve_exact(track_count).ok()?;
        for _ in 0..track_count {
            let key_id = self.read_i32()?;
            if key_id < 0 {
                return None;
            }
            let meta_flags = self.read_i32()?;
            let ms = self.read_i64()?;
            let plays = self.read_i32()?;
            let last = self.read_i64()?;
            let skips = self.read_i32()?;
            let early_skips = self.read_i32()?;
            let last_skipped_at = self.read_i64()?;
            let days = self.read_day_stats()?;
            tracks.push(TrackRec {
                key_id,
                meta_flags,
                ms,
                plays,
                last,
                skips,
                early_skips,
                last_skipped_at,
                days,
            });
        }

        let artists = self.read_name_list()?;
        let albums = self.read_name_list()?;
        let track_days = self.read_opt_day_stats()?;
        let artist_days = self.read_opt_day_stats()?;
        let album_days = self.read_opt_day_stats()?;

        let mood_count = self.read_count(MOOD_BYTES)?;
        let mut mood_counts = Vec::new();
        mood_counts.try_reserve_exact(mood_count).ok()?;
        for _ in 0..mood_count {
            let key_id = self.read_i32()?;
            if key_id < 0 {
                return None;
            }
            let count = self.read_i32()?;
            mood_counts.push((key_id, count));
        }

        if self.remaining() != 0 {
            return None;
        }

        Some(BucketRec {
            version,
            hours,
            days,
            tracks,
            artists,
            albums,
            track_days,
            artist_days,
            album_days,
            mood_counts,
        })
    }
}

fn push_i32(out: &mut Vec<u8>, value: i32) -> Option<()> {
    out.try_reserve(4).ok()?;
    out.extend_from_slice(&value.to_be_bytes());
    Some(())
}

fn push_i64(out: &mut Vec<u8>, value: i64) -> Option<()> {
    out.try_reserve(8).ok()?;
    out.extend_from_slice(&value.to_be_bytes());
    Some(())
}

fn push_day_entries(out: &mut Vec<u8>, entries: &[DayEntry]) -> Option<()> {
    push_i32(out, i32::try_from(entries.len()).ok()?)?;
    for entry in entries {
        push_i32(out, entry.key_id)?;
        push_i64(out, entry.ms)?;
        push_i32(out, entry.plays)?;
    }
    Some(())
}

fn push_opt_day_entries(out: &mut Vec<u8>, entries: Option<&[DayEntry]>) -> Option<()> {
    match entries {
        None => {
            out.try_reserve(1).ok()?;
            out.push(0);
            Some(())
        }
        Some(list) => {
            out.try_reserve(1).ok()?;
            out.push(1);
            push_day_entries(out, list)
        }
    }
}

fn absorb_day_entries(
    dst: &mut Vec<DayEntry>,
    index: &mut HashMap<i32, usize>,
    src: &[DayEntry],
) -> Option<()> {
    for &entry in src {
        if let Some(&pos) = index.get(&entry.key_id) {
            let slot = dst.get_mut(pos)?;
            slot.ms = slot.ms.wrapping_add(entry.ms);
            slot.plays = slot.plays.wrapping_add(entry.plays);
        } else {
            let pos = dst.len();
            dst.try_reserve(1).ok()?;
            dst.push(entry);
            index.try_reserve(1).ok()?;
            index.insert(entry.key_id, pos);
        }
    }
    Some(())
}

fn add_day_maps(a: Option<&[DayEntry]>, b: Option<&[DayEntry]>) -> Option<Option<Vec<DayEntry>>> {
    if a.is_none() && b.is_none() {
        return Some(None);
    }
    let mut out = Vec::new();
    let mut index = HashMap::new();
    if let Some(left) = a {
        absorb_day_entries(&mut out, &mut index, left)?;
    }
    if let Some(right) = b {
        absorb_day_entries(&mut out, &mut index, right)?;
    }
    Some(Some(out))
}

fn subtract_day_maps(from: &[DayEntry], take: &[DayEntry]) -> Option<Vec<DayEntry>> {
    let mut old_map = HashMap::new();
    old_map.try_reserve(take.len()).ok()?;
    for entry in take {
        old_map.insert(entry.key_id, (entry.ms, entry.plays));
    }
    let mut out = Vec::new();
    for entry in from {
        let (old_ms, old_plays) = old_map.get(&entry.key_id).copied().unwrap_or((0, 0));
        let left_ms = entry.ms.wrapping_sub(old_ms).max(0);
        let left_plays = entry.plays.wrapping_sub(old_plays).max(0);
        if left_ms > 0 || left_plays > 0 {
            out.try_reserve(1).ok()?;
            out.push(DayEntry {
                key_id: entry.key_id,
                ms: left_ms,
                plays: left_plays,
            });
        }
    }
    Some(out)
}

fn add_i32_i64_maps(a: &[(i32, i64)], b: &[(i32, i64)]) -> Option<Vec<(i32, i64)>> {
    let mut out: Vec<(i32, i64)> = Vec::new();
    let mut index: HashMap<i32, usize> = HashMap::new();
    for &(k, v) in a.iter().chain(b.iter()) {
        if let Some(&pos) = index.get(&k) {
            let slot = out.get_mut(pos)?;
            slot.1 = slot.1.wrapping_add(v);
        } else {
            let pos = out.len();
            out.try_reserve(1).ok()?;
            out.push((k, v));
            index.try_reserve(1).ok()?;
            index.insert(k, pos);
        }
    }
    Some(out)
}

fn add_i32_i32_maps(a: &[(i32, i32)], b: &[(i32, i32)]) -> Option<Vec<(i32, i32)>> {
    let mut out: Vec<(i32, i32)> = Vec::new();
    let mut index: HashMap<i32, usize> = HashMap::new();
    for &(k, v) in a.iter().chain(b.iter()) {
        if let Some(&pos) = index.get(&k) {
            let slot = out.get_mut(pos)?;
            slot.1 = slot.1.wrapping_add(v);
        } else {
            let pos = out.len();
            out.try_reserve(1).ok()?;
            out.push((k, v));
            index.try_reserve(1).ok()?;
            index.insert(k, pos);
        }
    }
    Some(out)
}

fn merge_names(a: &[NameRec], b: &[NameRec]) -> Option<Vec<MergedName>> {
    let mut out: Vec<MergedName> = Vec::new();
    let mut index: HashMap<i32, usize> = HashMap::new();
    for (raw_idx, entry) in a.iter().chain(b.iter()).enumerate() {
        let src_idx = i32::try_from(raw_idx).ok()?;
        let art_src = if (entry.meta_flags & FLAG_NAME_ART) != 0 {
            src_idx
        } else {
            -1
        };
        let id_src = if (entry.meta_flags & FLAG_NAME_ID) != 0 {
            src_idx
        } else {
            -1
        };
        if let Some(&pos) = index.get(&entry.key_id) {
            let dst = out.get_mut(pos)?;
            dst.ms = dst.ms.wrapping_add(entry.ms);
            dst.plays = dst.plays.wrapping_add(entry.plays);
            dst.skips = dst.skips.wrapping_add(entry.skips);
            dst.early_skips = dst.early_skips.wrapping_add(entry.early_skips);
            if dst.art_src < 0 && art_src >= 0 {
                dst.art_src = art_src;
            }
            if dst.id_src < 0 && id_src >= 0 {
                dst.id_src = id_src;
            }
            absorb_day_entries(&mut dst.days, &mut dst.day_index, &entry.days)?;
        } else {
            let mut days = Vec::new();
            let mut day_index = HashMap::new();
            absorb_day_entries(&mut days, &mut day_index, &entry.days)?;
            let pos = out.len();
            out.try_reserve(1).ok()?;
            out.push(MergedName {
                primary_idx: src_idx,
                art_src,
                id_src,
                ms: entry.ms,
                plays: entry.plays,
                skips: entry.skips,
                early_skips: entry.early_skips,
                days,
                day_index,
            });
            index.try_reserve(1).ok()?;
            index.insert(entry.key_id, pos);
        }
    }
    Some(out)
}

fn push_merged_names(out: &mut Vec<u8>, names: &[MergedName]) -> Option<()> {
    push_i32(out, i32::try_from(names.len()).ok()?)?;
    for n in names {
        push_i32(out, n.primary_idx)?;
        push_i32(out, n.art_src)?;
        push_i32(out, n.id_src)?;
        push_i64(out, n.ms)?;
        push_i32(out, n.plays)?;
        push_i32(out, n.skips)?;
        push_i32(out, n.early_skips)?;
        push_day_entries(out, &n.days)?;
    }
    Some(())
}

fn plus_buckets(a: &BucketRec, b: &BucketRec) -> Option<Vec<u8>> {
    let mut tracks: Vec<MergedTrack> = Vec::new();
    let mut track_index: HashMap<i32, usize> = HashMap::new();
    for (raw_idx, entry) in a.tracks.iter().chain(b.tracks.iter()).enumerate() {
        let src_idx = i32::try_from(raw_idx).ok()?;
        let album_src = if (entry.meta_flags & FLAG_TRACK_ALBUM) != 0 {
            src_idx
        } else {
            -1
        };
        let album_id_src = if (entry.meta_flags & FLAG_TRACK_ALBUM_ID) != 0 {
            src_idx
        } else {
            -1
        };
        let artist_id_src = if (entry.meta_flags & FLAG_TRACK_ARTIST_ID) != 0 {
            src_idx
        } else {
            -1
        };
        let art_src = if (entry.meta_flags & FLAG_TRACK_ART) != 0 {
            src_idx
        } else {
            -1
        };
        if let Some(&pos) = track_index.get(&entry.key_id) {
            let dst = tracks.get_mut(pos)?;
            dst.ms = dst.ms.wrapping_add(entry.ms);
            dst.plays = dst.plays.wrapping_add(entry.plays);
            dst.last = dst.last.max(entry.last);
            dst.skips = dst.skips.wrapping_add(entry.skips);
            dst.early_skips = dst.early_skips.wrapping_add(entry.early_skips);
            dst.last_skipped_at = dst.last_skipped_at.max(entry.last_skipped_at);
            if dst.album_src < 0 && album_src >= 0 {
                dst.album_src = album_src;
            }
            if dst.album_id_src < 0 && album_id_src >= 0 {
                dst.album_id_src = album_id_src;
            }
            if dst.artist_id_src < 0 && artist_id_src >= 0 {
                dst.artist_id_src = artist_id_src;
            }
            if dst.art_src < 0 && art_src >= 0 {
                dst.art_src = art_src;
            }
            absorb_day_entries(&mut dst.days, &mut dst.day_index, &entry.days)?;
        } else {
            let mut days = Vec::new();
            let mut day_index = HashMap::new();
            absorb_day_entries(&mut days, &mut day_index, &entry.days)?;
            let pos = tracks.len();
            tracks.try_reserve(1).ok()?;
            tracks.push(MergedTrack {
                primary_idx: src_idx,
                album_src,
                album_id_src,
                artist_id_src,
                art_src,
                ms: entry.ms,
                plays: entry.plays,
                last: entry.last,
                skips: entry.skips,
                early_skips: entry.early_skips,
                last_skipped_at: entry.last_skipped_at,
                days,
                day_index,
            });
            track_index.try_reserve(1).ok()?;
            track_index.insert(entry.key_id, pos);
        }
    }

    let artists = merge_names(&a.artists, &b.artists)?;
    let albums = merge_names(&a.albums, &b.albums)?;
    let days = add_i32_i64_maps(&a.days, &b.days)?;
    let track_days = add_day_maps(a.track_days.as_deref(), b.track_days.as_deref())?;
    let artist_days = add_day_maps(a.artist_days.as_deref(), b.artist_days.as_deref())?;
    let album_days = add_day_maps(a.album_days.as_deref(), b.album_days.as_deref())?;
    let mood_counts = add_i32_i32_maps(&a.mood_counts, &b.mood_counts)?;

    let mut out = Vec::new();
    out.try_reserve(1 + 4 + 24 * 8).ok()?;
    out.push(1);
    push_i32(&mut out, a.version.max(b.version))?;
    for h in 0..24 {
        let av = a.hours.get(h).copied().unwrap_or(0);
        let bv = b.hours.get(h).copied().unwrap_or(0);
        push_i64(&mut out, av.wrapping_add(bv))?;
    }
    push_i32(&mut out, i32::try_from(days.len()).ok()?)?;
    for &(day, ms) in &days {
        push_i32(&mut out, day)?;
        push_i64(&mut out, ms)?;
    }
    push_i32(&mut out, i32::try_from(tracks.len()).ok()?)?;
    for t in &tracks {
        push_i32(&mut out, t.primary_idx)?;
        push_i32(&mut out, t.album_src)?;
        push_i32(&mut out, t.album_id_src)?;
        push_i32(&mut out, t.artist_id_src)?;
        push_i32(&mut out, t.art_src)?;
        push_i64(&mut out, t.ms)?;
        push_i32(&mut out, t.plays)?;
        push_i64(&mut out, t.last)?;
        push_i32(&mut out, t.skips)?;
        push_i32(&mut out, t.early_skips)?;
        push_i64(&mut out, t.last_skipped_at)?;
        push_day_entries(&mut out, &t.days)?;
    }
    push_merged_names(&mut out, &artists)?;
    push_merged_names(&mut out, &albums)?;
    push_opt_day_entries(&mut out, track_days.as_deref())?;
    push_opt_day_entries(&mut out, artist_days.as_deref())?;
    push_opt_day_entries(&mut out, album_days.as_deref())?;
    push_i32(&mut out, i32::try_from(mood_counts.len()).ok()?)?;
    for &(k, v) in &mood_counts {
        push_i32(&mut out, k)?;
        push_i32(&mut out, v)?;
    }
    Some(out)
}

struct MinusItem {
    src_idx: i32,
    ms: i64,
    plays: i32,
    days: Vec<DayEntry>,
}

fn subtract_names(a: &[NameRec], b: &[NameRec]) -> Option<Vec<MinusItem>> {
    // Kotlin `associateBy` keeps the last occurrence for duplicate keys in `b`.
    let mut old_map: HashMap<i32, usize> = HashMap::new();
    old_map.try_reserve(b.len()).ok()?;
    for (idx, entry) in b.iter().enumerate() {
        old_map.insert(entry.key_id, idx);
    }
    let mut out = Vec::new();
    for (raw_idx, entry) in a.iter().enumerate() {
        let src_idx = i32::try_from(raw_idx).ok()?;
        if let Some(&old_idx) = old_map.get(&entry.key_id) {
            let old = b.get(old_idx)?;
            let ms = entry.ms.wrapping_sub(old.ms).max(0);
            let plays = entry.plays.wrapping_sub(old.plays).max(0);
            if ms > 0 || plays > 0 {
                let days = subtract_day_maps(&entry.days, &old.days)?;
                out.try_reserve(1).ok()?;
                out.push(MinusItem {
                    src_idx,
                    ms,
                    plays,
                    days,
                });
            }
        } else {
            out.try_reserve(1).ok()?;
            out.push(MinusItem {
                src_idx,
                ms: entry.ms,
                plays: entry.plays,
                days: entry.days.clone(),
            });
        }
    }
    Some(out)
}

fn push_minus_items(out: &mut Vec<u8>, items: &[MinusItem]) -> Option<()> {
    push_i32(out, i32::try_from(items.len()).ok()?)?;
    for item in items {
        push_i32(out, item.src_idx)?;
        push_i64(out, item.ms)?;
        push_i32(out, item.plays)?;
        push_day_entries(out, &item.days)?;
    }
    Some(())
}

fn minus_buckets(a: &BucketRec, b: &BucketRec) -> Option<Vec<u8>> {
    // Kotlin `associateBy` keeps the last occurrence for duplicate keys in `b`.
    let mut old_tracks: HashMap<i32, usize> = HashMap::new();
    old_tracks.try_reserve(b.tracks.len()).ok()?;
    for (idx, entry) in b.tracks.iter().enumerate() {
        old_tracks.insert(entry.key_id, idx);
    }
    let mut tracks = Vec::new();
    for (raw_idx, entry) in a.tracks.iter().enumerate() {
        let src_idx = i32::try_from(raw_idx).ok()?;
        if let Some(&old_idx) = old_tracks.get(&entry.key_id) {
            let old = b.tracks.get(old_idx)?;
            let ms = entry.ms.wrapping_sub(old.ms).max(0);
            let plays = entry.plays.wrapping_sub(old.plays).max(0);
            if ms > 0 || plays > 0 {
                let days = subtract_day_maps(&entry.days, &old.days)?;
                tracks.try_reserve(1).ok()?;
                tracks.push(MinusItem {
                    src_idx,
                    ms,
                    plays,
                    days,
                });
            }
        } else {
            tracks.try_reserve(1).ok()?;
            tracks.push(MinusItem {
                src_idx,
                ms: entry.ms,
                plays: entry.plays,
                days: entry.days.clone(),
            });
        }
    }

    let artists = subtract_names(&a.artists, &b.artists)?;
    let albums = subtract_names(&a.albums, &b.albums)?;

    let mut old_days: HashMap<i32, i64> = HashMap::new();
    old_days.try_reserve(b.days.len()).ok()?;
    for &(day, ms) in &b.days {
        old_days.insert(day, ms);
    }
    let mut days = Vec::new();
    for &(day, ms) in &a.days {
        let old_ms = old_days.get(&day).copied().unwrap_or(0);
        let left = ms.wrapping_sub(old_ms);
        if left > 0 {
            days.try_reserve(1).ok()?;
            days.push((day, left));
        }
    }

    let track_days = match a.track_days.as_deref() {
        None => None,
        Some(from) => Some(subtract_day_maps(
            from,
            b.track_days.as_deref().unwrap_or(&[]),
        )?),
    };
    let artist_days = match a.artist_days.as_deref() {
        None => None,
        Some(from) => Some(subtract_day_maps(
            from,
            b.artist_days.as_deref().unwrap_or(&[]),
        )?),
    };
    let album_days = match a.album_days.as_deref() {
        None => None,
        Some(from) => Some(subtract_day_maps(
            from,
            b.album_days.as_deref().unwrap_or(&[]),
        )?),
    };

    let mut out = Vec::new();
    out.try_reserve(1 + 4 + 24 * 8).ok()?;
    out.push(1);
    push_i32(&mut out, a.version)?;
    for h in 0..24 {
        let av = a.hours.get(h).copied().unwrap_or(0);
        let bv = b.hours.get(h).copied().unwrap_or(0);
        push_i64(&mut out, av.wrapping_sub(bv).max(0))?;
    }
    push_i32(&mut out, i32::try_from(days.len()).ok()?)?;
    for &(day, ms) in &days {
        push_i32(&mut out, day)?;
        push_i64(&mut out, ms)?;
    }
    push_minus_items(&mut out, &tracks)?;
    push_minus_items(&mut out, &artists)?;
    push_minus_items(&mut out, &albums)?;
    push_opt_day_entries(&mut out, track_days.as_deref())?;
    push_opt_day_entries(&mut out, artist_days.as_deref())?;
    push_opt_day_entries(&mut out, album_days.as_deref())?;
    Some(out)
}

fn is_empty_bucket(track_count: i32, hours: &[i64], day_values: &[i64]) -> Option<bool> {
    if track_count < 0 {
        return None;
    }
    Some(track_count == 0 && hours.iter().all(|&h| h == 0) && day_values.iter().all(|&v| v == 0))
}

#[no_mangle]
pub extern "system" fn Java_com_music_nova_data_stats_BucketMathRust_nativePlus(
    env: JNIEnv,
    _owner: JObject,
    a_bytes: JByteArray,
    b_bytes: JByteArray,
) -> jbyteArray {
    let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let a_raw = read_jbytes(&env, &a_bytes)?;
        let b_raw = read_jbytes(&env, &b_bytes)?;
        let a = Decoder::new(&a_raw).read_bucket()?;
        let b = Decoder::new(&b_raw).read_bucket()?;
        let out = plus_buckets(&a, &b)?;
        write_jbytes(&env, &out)
    }));
    finish_byte_array(&env, run)
}

#[no_mangle]
pub extern "system" fn Java_com_music_nova_data_stats_BucketMathRust_nativeMinus(
    env: JNIEnv,
    _owner: JObject,
    a_bytes: JByteArray,
    b_bytes: JByteArray,
) -> jbyteArray {
    let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let a_raw = read_jbytes(&env, &a_bytes)?;
        let b_raw = read_jbytes(&env, &b_bytes)?;
        let a = Decoder::new(&a_raw).read_bucket()?;
        let b = Decoder::new(&b_raw).read_bucket()?;
        let out = minus_buckets(&a, &b)?;
        write_jbytes(&env, &out)
    }));
    finish_byte_array(&env, run)
}

#[no_mangle]
pub extern "system" fn Java_com_music_nova_data_stats_BucketMathRust_nativeIsEmpty(
    env: JNIEnv,
    _owner: JObject,
    track_count: jint,
    hours: JLongArray,
    day_values: JLongArray,
) -> jintArray {
    let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let hours_vec = read_jlongs(&env, &hours)?;
        let day_vec = read_jlongs(&env, &day_values)?;
        let empty = is_empty_bucket(track_count, &hours_vec, &day_vec)?;
        Some(vec![1, i32::from(empty)])
    }));
    finish_ints(&env, run)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_bucket(version: i32) -> BucketRec {
        BucketRec {
            version,
            hours: vec![0; 24],
            days: Vec::new(),
            tracks: Vec::new(),
            artists: Vec::new(),
            albums: Vec::new(),
            track_days: None,
            artist_days: None,
            album_days: None,
            mood_counts: Vec::new(),
        }
    }

    #[test]
    fn wrapping_overflow_and_minus_quirks() {
        let mut a = sample_bucket(2);
        a.hours[0] = i64::MAX;
        a.hours[1] = i64::MIN;
        a.days = vec![(5, 100), (2, 10)];
        a.tracks.push(TrackRec {
            key_id: 0,
            meta_flags: FLAG_TRACK_ALBUM,
            ms: i64::MAX,
            plays: i32::MAX,
            last: 50,
            skips: 4,
            early_skips: 2,
            last_skipped_at: 99,
            days: vec![DayEntry {
                key_id: 0,
                ms: i64::MAX,
                plays: i32::MAX,
            }],
        });
        a.track_days = Some(Vec::new());
        a.mood_counts = vec![(0, 3)];

        let mut b = sample_bucket(5);
        b.hours[0] = 1;
        b.hours[1] = -1;
        b.days = vec![(2, 10), (9, 50)];
        b.tracks.push(TrackRec {
            key_id: 0,
            meta_flags: FLAG_TRACK_ART,
            ms: 1,
            plays: 1,
            last: 100,
            skips: 1,
            early_skips: 1,
            last_skipped_at: 10,
            days: vec![DayEntry {
                key_id: 0,
                ms: 1,
                plays: 1,
            }],
        });
        b.artist_days = Some(Vec::new());

        let sum_raw = plus_buckets(&a, &b).expect("plus");
        assert_eq!(sum_raw[0], 1);
        assert_eq!(
            i32::from_be_bytes([sum_raw[1], sum_raw[2], sum_raw[3], sum_raw[4]]),
            5
        );
        assert_eq!(
            i64::from_be_bytes(sum_raw[5..13].try_into().expect("hour0")),
            i64::MIN
        );

        let diff_raw = minus_buckets(&a, &b).expect("minus");
        assert_eq!(diff_raw[0], 1);
        assert_eq!(
            i32::from_be_bytes([diff_raw[1], diff_raw[2], diff_raw[3], diff_raw[4]]),
            2
        );
        // hour[0]: MAX - 1; hour[1]: MIN - (-1) = MIN + 1 -> clamped to 0
        assert_eq!(
            i64::from_be_bytes(diff_raw[5..13].try_into().expect("hour0")),
            i64::MAX - 1
        );
        assert_eq!(
            i64::from_be_bytes(diff_raw[13..21].try_into().expect("hour1")),
            0
        );
    }

    #[test]
    fn decoder_rejects_truncated_counts() {
        let mut bad = Vec::new();
        bad.extend_from_slice(&1i32.to_be_bytes());
        bad.extend_from_slice(&i32::MAX.to_be_bytes());
        assert!(Decoder::new(&bad).read_bucket().is_none());
    }

    #[test]
    fn is_empty_ignores_non_core_fields() {
        assert_eq!(is_empty_bucket(0, &[0; 24], &[0, 0]), Some(true));
        assert_eq!(is_empty_bucket(0, &[0; 24], &[0, 1]), Some(false));
        assert_eq!(is_empty_bucket(1, &[0; 24], &[]), Some(false));
        assert_eq!(is_empty_bucket(-1, &[], &[]), None);
    }
}
