//! Pure page-id parsing, path normalization, and pre-keyed index sorts for `LocalGroups.kt`.
//! Ported from `app/src/main/java/com/music/nova/data/LocalGroups.kt`.
//!
//! String comparators (`String.CASE_INSENSITIVE_ORDER`, `Locale.ROOT` lowercasing, and
//! case-sensitive `foldersOf` subtitle tie-breaks) are resolved into equivalence ranks in Kotlin
//! so Rust performs stable index sorting with zero locale or Unicode case-folding drift.

use crate::flac_tagger::read_jbytes;
use crate::flac_tagger::write_jbytes;
use crate::queue_timeline::finish_ints;
use crate::syllable_runs::{finish_byte_array, read_jchars, read_jints, read_jlongs};
use jni::objects::{JByteArray, JCharArray, JIntArray, JLongArray, JObject};
use jni::sys::{jboolean, jbyteArray, jintArray, JNI_FALSE};
use jni::JNIEnv;

const PREFIX: &[u8] = b"local:group:";
const EMULATED_PREFIX: &[u8] = b"/storage/emulated/0";
const STORAGE_PREFIX: &[u8] = b"/storage/";
const COLON: u16 = b':' as u16;
const SLASH: u16 = b'/' as u16;
const BACKSLASH: u16 = b'\\' as u16;

const KIND_ALBUM: i32 = 0;
const KIND_ARTIST: i32 = 1;
const KIND_FOLDER: i32 = 2;

fn starts_with_ascii(units: &[u16], prefix: &[u8]) -> bool {
    units.len() >= prefix.len()
        && units[..prefix.len()]
            .iter()
            .zip(prefix.iter())
            .all(|(&u, &b)| u == u16::from(b))
}

fn eq_ascii(units: &[u16], word: &[u8]) -> bool {
    units.len() == word.len() && starts_with_ascii(units, word)
}

/// Mirrors `browseId.removePrefix("local:group:").split(':', limit = 3)` preserving trailing empties
/// and colons inside the trailing group name.
fn parse_group_id(units: &[u16]) -> Option<Vec<i32>> {
    if !starts_with_ascii(units, PREFIX) {
        return Some(vec![0]);
    }
    let rest = &units[PREFIX.len()..];
    let first_colon = match rest.iter().position(|&u| u == COLON) {
        Some(pos) => pos,
        None => return Some(vec![0]),
    };
    let kind_slice = &rest[..first_colon];
    let kind = if eq_ascii(kind_slice, b"album") {
        KIND_ALBUM
    } else if eq_ascii(kind_slice, b"artist") {
        KIND_ARTIST
    } else if eq_ascii(kind_slice, b"folder") {
        KIND_FOLDER
    } else {
        return Some(vec![0]);
    };
    let after_kind = first_colon.checked_add(1)?;
    let second_rel = match rest.get(after_kind..)?.iter().position(|&u| u == COLON) {
        Some(pos) => pos,
        None => return Some(vec![0]),
    };
    if second_rel == 0 {
        return Some(vec![0]);
    }
    let folder_start = i32::try_from(PREFIX.len().checked_add(after_kind)?).ok()?;
    let folder_end = i32::try_from(
        PREFIX
            .len()
            .checked_add(after_kind)?
            .checked_add(second_rel)?,
    )
    .ok()?;
    let name_start = folder_end.checked_add(1)?;
    Some(vec![1, kind, folder_start, folder_end, name_start])
}

/// Mirrors `localPath.replace('\\', '/').substringBeforeLast('/', "").takeIf { it.isNotEmpty() }`.
fn directory_of(units: &[u16]) -> Option<Vec<u8>> {
    let last_slash = units.iter().rposition(|&u| u == SLASH || u == BACKSLASH);
    let end = match last_slash {
        Some(pos) if pos > 0 => pos,
        _ => return Some(vec![0]),
    };
    let byte_len = end.checked_mul(2)?;
    let mut out = Vec::new();
    out.try_reserve_exact(5usize.checked_add(byte_len)?).ok()?;
    out.push(1);
    out.extend_from_slice(&i32::try_from(end).ok()?.to_be_bytes());
    for &u in units.get(..end)? {
        let ch = if u == BACKSLASH { SLASH } else { u };
        out.extend_from_slice(&ch.to_be_bytes());
    }
    Some(out)
}

/// Computes `lastSlash` (`-1` if absent) and `readableStart` offset within `path[..lastSlash]`.
fn readable_path_start(parent: &[u16]) -> usize {
    if starts_with_ascii(parent, EMULATED_PREFIX) {
        let mut idx = EMULATED_PREFIX.len();
        while idx < parent.len() && parent[idx] == SLASH {
            idx += 1;
        }
        idx
    } else if starts_with_ascii(parent, STORAGE_PREFIX) {
        // Deliberately preserves any extra leading slash after "/storage/".
        STORAGE_PREFIX.len()
    } else {
        let mut idx = 0usize;
        while idx < parent.len() && parent[idx] == SLASH {
            idx += 1;
        }
        idx
    }
}

fn folder_path_parts(units: &[u16]) -> Option<Vec<i32>> {
    match units.iter().rposition(|&u| u == SLASH) {
        None => Some(vec![1, -1, 0]),
        Some(last_slash) => {
            let parent = units.get(..last_slash)?;
            let readable_start = readable_path_start(parent);
            Some(vec![
                1,
                i32::try_from(last_slash).ok()?,
                i32::try_from(readable_start).ok()?,
            ])
        }
    }
}

/// Stable album index sort; returns `[0]` when every track has `trackNumber == null`.
fn sort_album_indices(
    has_track: &[u8],
    track_numbers: &[i32],
    title_ranks: &[i32],
) -> Option<Vec<i32>> {
    let n = has_track.len();
    if track_numbers.len() != n || title_ranks.len() != n {
        return None;
    }
    if has_track.iter().all(|&b| b == 0) {
        return Some(vec![0]);
    }
    if has_track.iter().any(|&b| b != 0 && b != 1) {
        return None;
    }
    let mut indices = Vec::new();
    indices.try_reserve_exact(n).ok()?;
    for i in 0..n {
        indices.push(i);
    }
    indices.sort_by(|&a, &b| {
        let ta = if has_track[a] != 0 {
            track_numbers[a]
        } else {
            i32::MAX
        };
        let tb = if has_track[b] != 0 {
            track_numbers[b]
        } else {
            i32::MAX
        };
        ta.cmp(&tb)
            .then_with(|| title_ranks[a].cmp(&title_ranks[b]))
    });
    let mut out = Vec::new();
    out.try_reserve_exact(1usize.checked_add(n)?).ok()?;
    out.push(1);
    for idx in indices {
        out.push(i32::try_from(idx).ok()?);
    }
    Some(out)
}

/// Stable two-key index sort (`primary` asc or desc, then `secondary` asc).
fn sort_by_two_longs(primary: &[i64], desc_primary: bool, secondary: &[i64]) -> Option<Vec<i32>> {
    let n = primary.len();
    if secondary.len() != n {
        return None;
    }
    let mut indices = Vec::new();
    indices.try_reserve_exact(n).ok()?;
    for i in 0..n {
        indices.push(i);
    }
    indices.sort_by(|&a, &b| {
        let p = if desc_primary {
            primary[b].cmp(&primary[a])
        } else {
            primary[a].cmp(&primary[b])
        };
        p.then_with(|| secondary[a].cmp(&secondary[b]))
    });
    let mut out = Vec::new();
    out.try_reserve_exact(1usize.checked_add(n)?).ok()?;
    out.push(1);
    for idx in indices {
        out.push(i32::try_from(idx).ok()?);
    }
    Some(out)
}

#[no_mangle]
pub extern "system" fn Java_com_music_nova_data_LocalGroupsRust_nativeParse(
    env: JNIEnv,
    _owner: JObject,
    browse_id: JCharArray,
) -> jintArray {
    let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let units = read_jchars(&env, &browse_id)?;
        parse_group_id(&units)
    }));
    finish_ints(&env, run)
}

#[no_mangle]
pub extern "system" fn Java_com_music_nova_data_LocalGroupsRust_nativeDirectory(
    env: JNIEnv,
    _owner: JObject,
    local_path: JCharArray,
) -> jbyteArray {
    let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let units = read_jchars(&env, &local_path)?;
        let out = directory_of(&units)?;
        write_jbytes(&env, &out)
    }));
    finish_byte_array(&env, run)
}

#[no_mangle]
pub extern "system" fn Java_com_music_nova_data_LocalGroupsRust_nativeFolderPathParts(
    env: JNIEnv,
    _owner: JObject,
    path: JCharArray,
) -> jintArray {
    let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let units = read_jchars(&env, &path)?;
        folder_path_parts(&units)
    }));
    finish_ints(&env, run)
}

#[no_mangle]
pub extern "system" fn Java_com_music_nova_data_LocalGroupsRust_nativeSortAlbumIndices(
    env: JNIEnv,
    _owner: JObject,
    has_track: JByteArray,
    track_numbers: JIntArray,
    title_ranks: JIntArray,
) -> jintArray {
    let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let has = read_jbytes(&env, &has_track)?;
        let nums = read_jints(&env, &track_numbers)?;
        let ranks = read_jints(&env, &title_ranks)?;
        sort_album_indices(&has, &nums, &ranks)
    }));
    finish_ints(&env, run)
}

#[no_mangle]
pub extern "system" fn Java_com_music_nova_data_LocalGroupsRust_nativeSortByTwoLongs(
    env: JNIEnv,
    _owner: JObject,
    primary: JLongArray,
    desc_primary: jboolean,
    secondary: JLongArray,
) -> jintArray {
    let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let prim = read_jlongs(&env, &primary)?;
        let sec = read_jlongs(&env, &secondary)?;
        sort_by_two_longs(&prim, desc_primary != JNI_FALSE, &sec)
    }));
    finish_ints(&env, run)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u16s(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    #[test]
    fn parse_handles_colons_and_trailing_empty() {
        assert_eq!(
            parse_group_id(&u16s("local:group:album:all:")),
            Some(vec![1, KIND_ALBUM, 18, 21, 22])
        );
        assert_eq!(
            parse_group_id(&u16s("local:group:artist:downloads:A:B:C")),
            Some(vec![1, KIND_ARTIST, 19, 28, 29])
        );
        assert_eq!(
            parse_group_id(&u16s("local:group:folder:all:/a:b")),
            Some(vec![1, KIND_FOLDER, 19, 22, 23])
        );
        assert_eq!(parse_group_id(&u16s("local:group:album::x")), Some(vec![0]));
        assert_eq!(
            parse_group_id(&u16s("local:group:album:all")),
            Some(vec![0])
        );
        assert_eq!(
            parse_group_id(&u16s("local:group:bogus:all:x")),
            Some(vec![0])
        );
        assert_eq!(parse_group_id(&u16s("local:downloads")), Some(vec![0]));
    }

    #[test]
    fn directory_and_readable_path_edge_cases() {
        assert_eq!(directory_of(&u16s("song.mp3")), Some(vec![0]));
        assert_eq!(directory_of(&u16s("/song.mp3")), Some(vec![0]));
        let win = directory_of(&u16s("C:\\Music\\Rock\\a.mp3")).expect("dir");
        assert_eq!(win[0], 1);
        let len = i32::from_be_bytes([win[1], win[2], win[3], win[4]]) as usize;
        let units: Vec<u16> = win[5..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&c| u16::from_be_bytes(c))
            .collect();
        assert_eq!(len, units.len());
        assert_eq!(String::from_utf16(&units).expect("utf16"), "C:/Music/Rock");

        assert_eq!(
            folder_path_parts(&u16s("/storage/emulated/0//Music/Rock")),
            Some(vec![1, 26, 21])
        );
        assert_eq!(
            folder_path_parts(&u16s("/storage//Music/Rock")),
            Some(vec![1, 15, 9])
        );
        assert_eq!(folder_path_parts(&u16s("///foo")), Some(vec![1, 2, 2]));
        assert_eq!(folder_path_parts(&u16s("plain")), Some(vec![1, -1, 0]));
    }

    #[test]
    fn sort_album_returns_sentinel_when_all_null_and_sorts_stably() {
        assert_eq!(sort_album_indices(&[0, 0], &[0, 0], &[1, 0]), Some(vec![0]));
        assert_eq!(
            sort_album_indices(&[0, 1, 1, 1], &[i32::MAX, 2, 1, 1], &[0, 0, 1, 0]),
            Some(vec![1, 3, 2, 1, 0])
        );
        assert_eq!(
            sort_by_two_longs(&[1, 1, 2, 2], true, &[5, 2, 1, 1]),
            Some(vec![1, 2, 3, 1, 0])
        );
    }
}
