//! Stable score ordering followed by the listener's artist, genre and
//! novelty constraints. Labels are opaque batch-local numbers, not song IDs.
use jni::objects::{JLongArray, JObject};
use jni::sys::{jboolean, jint, jintArray};
use jni::JNIEnv;
use std::collections::VecDeque;

const FAMILIAR: i64 = 1;
const DISCOVERY: i64 = 2;
const UNFAMILIAR_ARTIST: i64 = 4;

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Standard,
    Balanced,
    Discovery,
    Station,
}

#[derive(Clone, Copy)]
struct Candidate {
    index: i32,
    score: f64,
    artist: usize,
    genre: i64,
    flags: i64,
}

impl Candidate {
    fn has(self, flag: i64) -> bool {
        self.flags & flag != 0
    }
}

fn order(records: &[i64], mode: Mode, personalized: bool, limit: usize) -> Option<Vec<i32>> {
    let (rows, tail) = records.as_chunks::<4>();
    if !tail.is_empty() {
        return None;
    }
    let mut pool = Vec::new();
    pool.try_reserve_exact(rows.len()).ok()?;
    for (i, &[bits, artist, genre, flags]) in rows.iter().enumerate() {
        let artist = usize::try_from(artist).ok()?;
        if artist > rows.len() || genre < 0 || flags & !7 != 0 {
            return None;
        }
        // Canonicalize all NaNs (including negative/payload NaNs) to match Java Double.compare.
        let raw_score = f64::from_bits(bits as u64);
        let score = if raw_score.is_nan() {
            f64::from_bits(0x7ff8_0000_0000_0000)
        } else {
            raw_score
        };
        pool.push(Candidate {
            index: i.try_into().ok()?,
            score,
            artist,
            genre,
            flags,
        });
    }
    // Total ordering matches Double.compare once NaN is canonicalized: it places
    // +0.0 before -0.0, and stable sort preserves input order on exact ties.
    pool.sort_by(|a, b| b.score.total_cmp(&a.score));
    let cap = match mode {
        Mode::Station => 6,
        Mode::Discovery => 2,
        _ => 2.max(limit / 12),
    };
    let counts_len = rows.len().checked_add(1)?;
    let mut counts = Vec::new();
    counts.try_reserve_exact(counts_len).ok()?;
    counts.resize(counts_len, 0usize);
    let mut recent = VecDeque::new();
    recent.try_reserve_exact(4).ok()?;
    let mut last_genre = 0;
    let mut familiar_run = 0;
    let mut discovery_run = 0;
    let mut unfamiliar = 0;
    let mut chosen = Vec::new();
    chosen.try_reserve_exact(limit.min(pool.len())).ok()?;

    while chosen.len() < limit && !pool.is_empty() {
        let balance = mode == Mode::Balanced && personalized && !chosen.is_empty();
        let prefer_new = mode == Mode::Discovery
            && personalized
            && (unfamiliar as f64 / chosen.len().max(1) as f64) < 0.65
            && pool.iter().any(|item| item.has(UNFAMILIAR_ARTIST));
        let alternate_genre = last_genre != 0 && pool.iter().any(|item| item.genre != last_genre);
        // First keep all constraints. Then relax spacing, and only for the
        // first eight picks allow exceeding the per-artist ceiling.
        let passes = if chosen.len() < 8 { 3 } else { 2 };
        let pick = (0..passes).find_map(|pass| {
            pool.iter().position(|&item| {
                if item.artist != 0 {
                    let artist_cap =
                        if mode == Mode::Discovery && item.has(UNFAMILIAR_ARTIST) && pass == 0 {
                            1
                        } else {
                            cap
                        };
                    let count = counts.get(item.artist).copied().unwrap_or(usize::MAX);
                    if pass < 2 && count >= artist_cap {
                        return false;
                    }
                    if pass == 0 && recent.contains(&item.artist) {
                        return false;
                    }
                }
                if pass != 0 {
                    return true;
                }
                if balance
                    && ((familiar_run >= 2 && item.has(FAMILIAR))
                        || (discovery_run >= 3 && item.has(DISCOVERY)))
                {
                    return false;
                }
                if prefer_new && !item.has(UNFAMILIAR_ARTIST) {
                    return false;
                }
                !alternate_genre || item.genre != last_genre
            })
        });
        let Some(i) = pick else { break };
        let item = pool.remove(i);
        chosen.push(item.index);
        if item.has(UNFAMILIAR_ARTIST) {
            unfamiliar += 1;
        }
        if item.genre != 0 {
            last_genre = item.genre;
        }
        if item.artist != 0 {
            if let Some(count) = counts.get_mut(item.artist) {
                *count += 1;
            }
            recent.push_back(item.artist);
            if recent.len() > 3 {
                recent.pop_front();
            }
        }
        if item.has(FAMILIAR) {
            familiar_run += 1;
            discovery_run = 0;
        } else if item.has(DISCOVERY) {
            discovery_run += 1;
            familiar_run = 0;
        } else {
            familiar_run = 0;
            discovery_run = 0;
        }
    }
    Some(chosen)
}

#[no_mangle]
pub extern "system" fn Java_com_music_nova_data_RankingRust_nativeOrder(
    env: JNIEnv,
    _: JObject,
    input: JLongArray,
    mode: jint,
    personalized: jboolean,
    limit: jint,
) -> jintArray {
    let run = std::panic::catch_unwind(|| -> Option<jintArray> {
        let mode = match mode {
            0 => Mode::Standard,
            1 => Mode::Balanced,
            2 => Mode::Discovery,
            3 => Mode::Station,
            _ => return None,
        };
        let limit = usize::try_from(limit).ok()?;
        let len = usize::try_from(env.get_array_length(&input).ok()?).ok()?;
        if len % 4 != 0 {
            return None;
        }
        let mut rows = Vec::new();
        rows.try_reserve_exact(len).ok()?;
        rows.resize(len, 0);
        env.get_long_array_region(&input, 0, &mut rows).ok()?;
        let picked = order(&rows, mode, personalized != 0, limit)?;
        let out_len = i32::try_from(picked.len()).ok()?;
        let out = env.new_int_array(out_len).ok()?;
        env.set_int_array_region(&out, 0, &picked).ok()?;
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

    fn row(score: f64, artist: i64, genre: i64, flags: i64) -> [i64; 4] {
        [score.to_bits() as i64, artist, genre, flags]
    }

    fn rows_flat(items: &[[i64; 4]]) -> Vec<i64> {
        items.iter().flatten().copied().collect()
    }

    #[test]
    fn novelty_and_spacing_before_relaxation() {
        // Item 0: a=1, g=0; Item 1: a=2, g=1, U; Item 2: a=2, g=2, U; Item 3: a=3, g=2.
        // Pick 0 picks 1 (U). Pick 1 has ratio 1/1 >= 0.65 so picks 0 (g=0 allowed).
        // Pick 2 has ratio 1/2 < 0.65 with item 2 (U) still in pool: pass 0 blocks 2
        // (unfamiliar cap=1 & recent) and blocks 3 (novelty ratio), so pass 1 relaxes
        // to cap=2/no spacing and picks 2 before 3.
        let rows = [0, 1, 0, 0, 0, 2, 1, 4, 0, 2, 2, 4, 0, 3, 2, 0];
        assert_eq!(
            order(&rows, Mode::Discovery, true, 4).unwrap(),
            [1, 0, 2, 3]
        );
        assert_eq!(order(&rows, Mode::Standard, false, 3).unwrap(), [0, 1, 3]);
    }

    #[test]
    fn relax_cap_only_until_eight() {
        let rows = [0, 1, 0, 0].repeat(12);
        assert_eq!(order(&rows, Mode::Discovery, false, 12).unwrap().len(), 8);
        assert!(order(&[0, 2, 0, 0], Mode::Standard, true, 1).is_none());
        assert!(order(&[0, 1], Mode::Standard, true, 1).is_none());
    }

    #[test]
    fn all_four_modes_and_artist_caps() {
        // 10 tracks by artist 1 + 10 tracks by artist 2, so after 8 picks caps govern.
        let mut items = Vec::new();
        for _ in 0..10 {
            items.push(row(1.0, 1, 1, 0));
        }
        for _ in 0..10 {
            items.push(row(0.5, 2, 2, 0));
        }
        let flat = rows_flat(&items);

        // Station cap = 6 per artist -> 6 from artist 1 + 6 from artist 2 = 12.
        let station = order(&flat, Mode::Station, true, 20).unwrap();
        assert_eq!(station.len(), 12);
        assert_eq!(station.iter().filter(|&&i| i < 10).count(), 6);
        assert_eq!(station.iter().filter(|&&i| i >= 10).count(), 6);

        // Discovery cap = 2 per artist, relaxation stops at 8 -> 8 picks total.
        let discovery = order(&flat, Mode::Discovery, false, 20).unwrap();
        assert_eq!(discovery.len(), 8);

        // Standard cap = max(2, limit / 12): limit=36 -> cap=3; limit=48 -> cap=4.
        let many: Vec<_> = (0..12).map(|_| row(1.0, 1, 1, 0)).collect();
        let many_flat = rows_flat(&many);
        assert_eq!(
            order(&many_flat, Mode::Standard, true, 12).unwrap().len(),
            8
        );
        assert_eq!(
            order(&many_flat, Mode::Standard, true, 23).unwrap().len(),
            8
        );
        assert_eq!(
            order(&many_flat, Mode::Standard, true, 24).unwrap().len(),
            8
        );
        let mut big = Vec::new();
        for a in 1..=3 {
            for _ in 0..10 {
                big.push(row(1.0, a, a, 0));
            }
        }
        let big_flat = rows_flat(&big);
        assert_eq!(order(&big_flat, Mode::Standard, true, 35).unwrap().len(), 8);
        let std36 = order(&big_flat, Mode::Standard, true, 36).unwrap();
        assert_eq!(std36.len(), 9);
        let std48 = order(&big_flat, Mode::Standard, true, 48).unwrap();
        assert_eq!(std48.len(), 12);
    }

    #[test]
    fn balanced_pacing_reset_and_cold_start() {
        // 3 familiar (distinct artists/genres), 1 neutral, 4 discovery, 1 familiar.
        let items = [
            row(10.0, 1, 1, FAMILIAR),
            row(9.0, 2, 2, FAMILIAR),
            row(8.0, 3, 3, FAMILIAR),
            row(7.0, 4, 4, 0),
            row(6.0, 5, 5, DISCOVERY),
            row(5.0, 6, 6, DISCOVERY),
            row(4.0, 7, 7, DISCOVERY),
            row(3.0, 8, 8, DISCOVERY),
            row(2.0, 9, 9, FAMILIAR),
        ];
        let flat = rows_flat(&items);
        // Personalized: 0 (F1), 1 (F2), skip 2 (familiar_run=2), pick 3 (neutral -> reset),
        // then 2 (F1), 4 (D1), 5 (D2), 6 (D3), skip 7 (discovery_run=3), pick 8 (F), then 7 (D).
        assert_eq!(
            order(&flat, Mode::Balanced, true, 9).unwrap(),
            [0, 1, 3, 2, 4, 5, 6, 8, 7]
        );
        // Cold-start disables pacing -> pure score order.
        assert_eq!(
            order(&flat, Mode::Balanced, false, 9).unwrap(),
            [0, 1, 2, 3, 4, 5, 6, 7, 8]
        );

        // Combined FAMILIAR | DISCOVERY counts as FAMILIAR for run tracking (if/else if),
        // and is blocked by either familiar_run >= 2 or discovery_run >= 3.
        let combined = [
            row(5.0, 1, 1, FAMILIAR),
            row(4.0, 2, 2, FAMILIAR | DISCOVERY), // familiar_run becomes 2 (not discovery_run=1)
            row(3.0, 3, 3, FAMILIAR),             // blocked because familiar_run == 2
            row(2.0, 4, 4, DISCOVERY),            // allowed -> resets familiar_run
        ];
        assert_eq!(
            order(&rows_flat(&combined), Mode::Balanced, true, 4).unwrap(),
            [0, 1, 3, 2]
        );
        let combined_blocked = [
            row(5.0, 1, 1, DISCOVERY),
            row(4.0, 2, 2, DISCOVERY),
            row(3.0, 3, 3, DISCOVERY),
            row(2.0, 4, 4, FAMILIAR | DISCOVERY), // blocked by discovery_run == 3
            row(1.0, 5, 5, 0),                    // neutral allowed
        ];
        assert_eq!(
            order(&rows_flat(&combined_blocked), Mode::Balanced, true, 5).unwrap(),
            [0, 1, 2, 4, 3]
        );
    }

    #[test]
    fn discovery_novelty_exact_boundary_and_cold_start() {
        // Build 13 unfamiliar + 7 familiar (all distinct artists) so after picking
        // 13 unfamiliar + 7 familiar = 20 items, ratio = 13/20 == 0.65 (not < 0.65).
        // Put one extra high-scoring familiar (idx 0) and one low-scoring unfamiliar (idx 20).
        let mut items = Vec::with_capacity(22);
        for i in 0..13 {
            items.push(row(
                100.0 - i as f64,
                (i + 1) as i64,
                (i + 1) as i64,
                UNFAMILIAR_ARTIST,
            ));
        }
        for i in 0..7 {
            items.push(row(50.0 - i as f64, (i + 14) as i64, (i + 14) as i64, 0));
        }
        // Index 20: lower-scoring familiar; index 21: lowest-scoring unfamiliar.
        items.push(row(20.0, 21, 21, 0));
        items.push(row(10.0, 22, 22, UNFAMILIAR_ARTIST));
        let flat = rows_flat(&items);
        let picked = order(&flat, Mode::Discovery, true, 22).unwrap();
        // First 13 are unfamiliar (ratio reaches 13/13), then 7 familiars bring count to 20
        // with unfamiliar/20 = 13/20 = 0.65 exactly -> index 20 (familiar) is allowed on pass 0!
        assert_eq!(picked[20], 20);
        assert_eq!(picked[21], 21);

        // With 12 unfamiliar + 8 familiar: after 12 U + 6 F = 18 items, ratio = 12/18 = 0.667 >= 0.65
        // -> picks 7th F (19 total, 12/19 = 0.6316 < 0.65) -> must pick remaining U before 8th F!
        let mut items2 = Vec::with_capacity(21);
        for i in 0..12 {
            items2.push(row(
                100.0 - i as f64,
                (i + 1) as i64,
                (i + 1) as i64,
                UNFAMILIAR_ARTIST,
            ));
        }
        for i in 0..8 {
            items2.push(row(50.0 - i as f64, (i + 13) as i64, (i + 13) as i64, 0));
        }
        items2.push(row(10.0, 21, 21, UNFAMILIAR_ARTIST));
        let picked2 = order(&rows_flat(&items2), Mode::Discovery, true, 21).unwrap();
        assert_eq!(picked2[19], 20);
        assert_eq!(picked2[20], 19);

        // Cold-start disables novelty preference, but unfamiliar cap=1 on pass 0 still applies.
        let cold_items = [
            row(3.0, 1, 1, 0),
            row(2.0, 2, 2, UNFAMILIAR_ARTIST),
            row(1.0, 2, 3, UNFAMILIAR_ARTIST),
            row(0.0, 3, 4, 0),
        ];
        assert_eq!(
            order(&rows_flat(&cold_items), Mode::Discovery, false, 4).unwrap(),
            [0, 1, 3, 2]
        );
    }

    #[test]
    fn spacing_gap_three_exact_boundary() {
        // Artist 1 appears at index 0 and 4. Distinct fillers 2,3,4,5 fill slots 1,2,3,4.
        let items = [
            row(10.0, 1, 1, 0),
            row(9.0, 1, 2, 0),
            row(8.0, 2, 3, 0),
            row(7.0, 3, 4, 0),
            row(6.0, 4, 5, 0),
            row(5.0, 5, 6, 0),
        ];
        // Pick 0: idx 0 (a1). Recent = [1] -> skip idx 1; pick idx 2 (a2).
        // Recent = [1, 2] -> skip idx 1; pick idx 3 (a3).
        // Recent = [1, 2, 3] -> skip idx 1; pick idx 4 (a4).
        // Recent = [2, 3, 4] -> a1 left the 3-item window, pick idx 1!
        assert_eq!(
            order(&rows_flat(&items), Mode::Standard, true, 6).unwrap(),
            [0, 2, 3, 4, 1, 5]
        );
    }

    #[test]
    fn genre_zero_allowed_and_preserves_last_genre() {
        let items = [
            row(5.0, 1, 7, 0), // sets last_genre = 7
            row(4.0, 2, 7, 0), // skipped while non-7 exists
            row(3.0, 3, 0, 0), // genre 0 allowed and preserves last_genre = 7
            row(2.0, 4, 7, 0), // still skipped because last_genre stayed 7 and idx 4 has genre 8
            row(1.0, 5, 8, 0), // genre 8 != 7
        ];
        assert_eq!(
            order(&rows_flat(&items), Mode::Standard, true, 5).unwrap(),
            [0, 2, 4, 1, 3]
        );
    }

    #[test]
    fn artist_zero_bypasses_cap_and_spacing() {
        let items: Vec<_> = (0..12)
            .map(|i| row(12.0 - i as f64, 0, i as i64 + 1, 0))
            .collect();
        let expected: Vec<i32> = (0..12).collect();
        assert_eq!(
            order(&rows_flat(&items), Mode::Discovery, false, 12).unwrap(),
            expected
        );
    }

    #[test]
    fn score_ordering_signed_zero_nan_inf_and_stable_ties() {
        let rows = [
            f64::NEG_INFINITY.to_bits() as i64,
            0,
            0,
            0, // 0: -Inf
            (-1.5_f64).to_bits() as i64,
            0,
            0,
            0, // 1: -1.5
            (-0.0_f64).to_bits() as i64,
            0,
            0,
            0, // 2: -0.0
            0.0_f64.to_bits() as i64,
            0,
            0,
            0, // 3: +0.0 (tie A)
            0.0_f64.to_bits() as i64,
            0,
            0,
            0, // 4: +0.0 (tie B)
            2.5_f64.to_bits() as i64,
            0,
            0,
            0, // 5: +2.5
            f64::INFINITY.to_bits() as i64,
            0,
            0,
            0, // 6: +Inf
            0x7ff8_0000_0000_0000_u64 as i64,
            0,
            0,
            0, // 7: canonical qNaN
            0xfff8_0000_0000_0000_u64 as i64,
            0,
            0,
            0, // 8: negative qNaN
            0xfff0_0000_0000_0001_u64 as i64,
            0,
            0,
            0, // 9: negative sNaN payload
            0x7ff0_0000_0000_0001_u64 as i64,
            0,
            0,
            0, // 10: positive sNaN payload
        ];
        assert_eq!(
            order(&rows, Mode::Standard, false, 11).unwrap(),
            [7, 8, 9, 10, 6, 5, 3, 4, 2, 1, 0]
        );
    }

    #[test]
    fn limit_zero_empty_and_invalid_inputs() {
        assert_eq!(
            order(&[], Mode::Standard, true, 10).unwrap(),
            Vec::<i32>::new()
        );
        assert_eq!(
            order(&[], Mode::Standard, true, 0).unwrap(),
            Vec::<i32>::new()
        );
        assert_eq!(
            order(&rows_flat(&[row(1.0, 1, 1, 0)]), Mode::Standard, true, 0).unwrap(),
            Vec::<i32>::new()
        );
        // Invalid artist (< 0, > rows.len()), genre (< 0), flags (extra bit, negative), length.
        assert!(order(&[0, -1, 0, 0], Mode::Standard, true, 1).is_none());
        assert!(order(&[0, 2, 0, 0], Mode::Standard, true, 1).is_none());
        assert!(order(&[0, 0, -1, 0], Mode::Standard, true, 1).is_none());
        assert!(order(&[0, 0, 0, 8], Mode::Standard, true, 1).is_none());
        assert!(order(&[0, 0, 0, -1], Mode::Standard, true, 1).is_none());
        for bad_len in [1usize, 2, 3, 5] {
            assert!(order(&vec![0; bad_len], Mode::Standard, true, 1).is_none());
        }
    }
}
