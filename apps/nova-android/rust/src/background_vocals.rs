//! Trailing bracket splitting for background vocals over UTF-16 code units.
//! Ported from `BackgroundVocals.kt`.
//!
//! To prevent Unicode version drift between JDK 21 and Android ICU (API 26+),
//! Rust returns candidate `(line_idx, open, lead_end, backing_start, backing_end, split)`
//! records and Kotlin checks `backing.any { it.isLetterOrDigit() }` on the runtime JVM/ART.
//!
//! Wire output:
//! - `[1][candidate_count u32 BE]` + per candidate 6 * `i32 BE`:
//!   `[line_idx][open][lead_end][backing_start][backing_end][split (-1 for line-synced)]`.

use crate::flac_tagger::{read_jbytes, write_jbytes};
use crate::lyrics::blank;
use crate::syllable_runs::{finish_byte_array, read_jchars, read_jints, trim_bounds};
use jni::objects::{JByteArray, JCharArray, JIntArray, JObject};
use jni::sys::jbyteArray;
use jni::JNIEnv;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Candidate {
    line_idx: i32,
    open: i32,
    lead_end: i32,
    backing_start: i32,
    backing_end: i32,
    split: i32,
}

fn bracket_start(text: &[u16]) -> Option<usize> {
    if text.last() != Some(&(b')' as u16)) {
        return None;
    }
    let lparen = b'(' as u16;
    let rparen = b')' as u16;
    let mut depth = 0i32;
    for index in (0..text.len()).rev() {
        let u = text[index];
        if u == rparen {
            depth += 1;
        } else if u == lparen {
            depth -= 1;
            if depth == 0 {
                return (index > 0).then_some(index);
            }
        }
    }
    None
}

/// Index of the word starting at UTF-16 offset `offset` in space-joined text.
fn index_of_first_starting_at(word_lens: &[i32], offset: i32) -> Option<usize> {
    let mut at = 0i32;
    for (index, &len) in word_lens.iter().enumerate() {
        if at == offset {
            return Some(index);
        }
        if at > offset {
            return None;
        }
        at = at.wrapping_add(len).wrapping_add(1);
    }
    None
}

fn plan_splits(
    eligible: &[u8],
    line_meta: &[i32],
    word_lens: &[i32],
    text: &[u16],
) -> Option<Vec<Candidate>> {
    let (meta_pairs, meta_tail) = line_meta.as_chunks::<2>();
    if !meta_tail.is_empty() || meta_pairs.len() != eligible.len() {
        return None;
    }

    let mut text_off = 0usize;
    let mut word_off = 0usize;
    let mut candidates = Vec::new();

    for (idx, (&flag, &[t_len_raw, w_count_raw])) in
        eligible.iter().zip(meta_pairs.iter()).enumerate()
    {
        if flag > 1 {
            return None;
        }
        let t_len = usize::try_from(t_len_raw).ok()?;
        let w_count = usize::try_from(w_count_raw).ok()?;
        if flag == 0 {
            if t_len != 0 || w_count != 0 {
                return None;
            }
            continue;
        }
        let t_end = text_off.checked_add(t_len)?;
        let w_end = word_off.checked_add(w_count)?;
        let line_text = text.get(text_off..t_end)?;
        let line_words = word_lens.get(word_off..w_end)?;
        text_off = t_end;
        word_off = w_end;

        for &wl in line_words {
            if wl < 0 {
                return None;
            }
        }
        let Some(open) = bracket_start(line_text) else {
            continue;
        };
        let lead_end = line_text[..open]
            .iter()
            .rposition(|u| !blank(u))
            .map_or(0, |i| i + 1);
        if lead_end == 0 {
            continue;
        }
        let (rel_start, rel_end) = trim_bounds(&line_text[open..]);
        let backing_start = open.checked_add(rel_start)?;
        let backing_end = open.checked_add(rel_end)?;
        if backing_start >= backing_end {
            continue;
        }
        let open_i32 = i32::try_from(open).ok()?;
        let split = if line_words.is_empty() {
            -1
        } else {
            match index_of_first_starting_at(line_words, open_i32) {
                Some(s) if s > 0 => i32::try_from(s).ok()?,
                _ => continue,
            }
        };
        candidates.try_reserve(1).ok()?;
        candidates.push(Candidate {
            line_idx: i32::try_from(idx).ok()?,
            open: open_i32,
            lead_end: i32::try_from(lead_end).ok()?,
            backing_start: i32::try_from(backing_start).ok()?,
            backing_end: i32::try_from(backing_end).ok()?,
            split,
        });
    }
    if text_off != text.len() || word_off != word_lens.len() {
        return None;
    }
    Some(candidates)
}

fn encode_candidates(candidates: &[Candidate]) -> Option<Vec<u8>> {
    let count = u32::try_from(candidates.len()).ok()?;
    let total = 5usize.checked_add(candidates.len().checked_mul(24)?)?;
    let mut out = Vec::new();
    out.try_reserve_exact(total).ok()?;
    out.push(1u8);
    out.extend_from_slice(&count.to_be_bytes());
    for c in candidates {
        out.extend_from_slice(&c.line_idx.to_be_bytes());
        out.extend_from_slice(&c.open.to_be_bytes());
        out.extend_from_slice(&c.lead_end.to_be_bytes());
        out.extend_from_slice(&c.backing_start.to_be_bytes());
        out.extend_from_slice(&c.backing_end.to_be_bytes());
        out.extend_from_slice(&c.split.to_be_bytes());
    }
    Some(out)
}

#[no_mangle]
pub extern "system" fn Java_com_music_nova_data_lyrics_BackgroundVocalsRust_nativePlan(
    env: JNIEnv,
    _: JObject,
    eligible: JByteArray,
    line_meta: JIntArray,
    word_lens: JIntArray,
    text: JCharArray,
) -> jbyteArray {
    let run = std::panic::catch_unwind(|| -> Option<jbyteArray> {
        let elig = read_jbytes(&env, &eligible)?;
        let meta = read_jints(&env, &line_meta)?;
        let w_lens = read_jints(&env, &word_lens)?;
        let units = read_jchars(&env, &text)?;
        let candidates = plan_splits(&elig, &meta, &w_lens, &units)?;
        let out = encode_candidates(&candidates)?;
        write_jbytes(&env, &out)
    });
    finish_byte_array(&env, run)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utf16(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    #[test]
    fn bracket_nested_word_synced_mid_word_and_utf16_offsets() {
        let lines = [
            "lead (echo (twice))",
            "(entirely bracketed)",
            "   (blank lead)",
            "still wait(ing)",
            "🔥 (echo)",
        ];
        let mut text = Vec::new();
        let mut meta = Vec::new();
        let mut word_lens = Vec::new();
        for (i, line) in lines.iter().enumerate() {
            let u = utf16(line);
            let wc = match i {
                3 => {
                    word_lens.extend_from_slice(&[5, 9]);
                    2
                }
                4 => {
                    // "🔥" is 2 UTF-16 code units, "(echo)" is 6.
                    word_lens.extend_from_slice(&[2, 6]);
                    2
                }
                _ => 0,
            };
            meta.push(u.len() as i32);
            meta.push(wc);
            text.extend_from_slice(&u);
        }
        let eligible = [1u8; 5];
        let cands = plan_splits(&eligible, &meta, &word_lens, &text).unwrap();
        assert_eq!(
            cands,
            vec![
                Candidate {
                    line_idx: 0,
                    open: 5,
                    lead_end: 4,
                    backing_start: 5,
                    backing_end: 19,
                    split: -1,
                },
                Candidate {
                    line_idx: 4,
                    open: 3, // UTF-16 offset after 2-unit emoji + space
                    lead_end: 2,
                    backing_start: 3,
                    backing_end: 9,
                    split: 1,
                },
            ]
        );
    }

    #[test]
    fn rejects_invalid_flags_and_lengths() {
        assert!(plan_splits(&[2], &[0, 0], &[], &[]).is_none());
        assert!(plan_splits(&[0], &[1, 0], &[], &[b'a' as u16]).is_none());
        assert!(plan_splits(&[1], &[2, 0], &[], &[b'a' as u16]).is_none());
        assert!(plan_splits(&[1], &[1, 1], &[-1], &[b'a' as u16]).is_none());
    }
}
