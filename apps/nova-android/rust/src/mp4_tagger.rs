//! Builds an iTunes-style `udta/meta/ilst` atom and computes `moov`/`stco`/`co64`
//! patch instructions for an MP4/M4A file without copying `mdat` back over JNI.
//!
//! Wire input:
//! - `bytes`: full MP4/M4A bytes.
//! - `fields`: `flac_tagger::decode_fields` framing using ASCII keys
//!   `"TITLE"`, `"ARTIST"`, `"ALBUM"`, `"LYRICS"`, and `"NOVA_LYRICS"` (blank
//!   values pre-filtered in Kotlin using Unicode BMP `isNotBlank`).
//! - `cover`: raw cover bytes (empty means no cover).
//! - `cover_is_png`: `true` for type indicator `14` (PNG), `false` for `13` (JPEG).
//!
//! Wire output:
//! - `[0]` when unchanged, nothing to write, no `moov`, malformed box, or overflow
//!   (caller returns the original `ByteArray` reference unchanged).
//! - `[1][insert_at u32 BE][moov_off u32 BE][moov_kind u8 (0=raw0,1=u32,2=u64)]`
//!   `[moov_new_size u64 BE][u32_count u32 BE]([off u32 BE][val u32 BE])*`
//!   `[u64_count u32 BE]([off u32 BE][val u64 BE])*[udta bytes...]`.
use crate::flac_tagger::{decode_fields, read_jbytes, write_jbytes};
use crate::mp4_boxes::{boxes, read_u32, read_u64, BoxRef};
use jni::objects::{JByteArray, JObject};
use jni::sys::{jboolean, jbyteArray};
use jni::JNIEnv;

const CONTAINERS: &[[u8; 4]] = &[*b"moov", *b"trak", *b"mdia", *b"minf", *b"stbl"];
const MEAN: &[u8] = b"com.music.nova";
const WORD_LYRICS_FIELD: &[u8] = b"NOVA_LYRICS";

// ISO-8859-1 prefix byte 0xA9 (NOT UTF-8 0xC2 0xA9).
const ATOM_TITLE: [u8; 4] = [0xA9, b'n', b'a', b'm'];
const ATOM_ARTIST: [u8; 4] = [0xA9, b'A', b'R', b'T'];
const ATOM_ALBUM: [u8; 4] = [0xA9, b'a', b'l', b'b'];
const ATOM_LYRICS: [u8; 4] = [0xA9, b'l', b'y', b'r'];

fn make_box(kind: &[u8; 4], payload: &[u8]) -> Option<Vec<u8>> {
    let total = 8usize.checked_add(payload.len())?;
    let total_u32 = u32::try_from(total).ok()?;
    let mut out = Vec::new();
    out.try_reserve_exact(total).ok()?;
    out.extend_from_slice(&total_u32.to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(payload);
    Some(out)
}

fn data_atom(type_indicator: u32, payload: &[u8]) -> Option<Vec<u8>> {
    let body_len = 8usize.checked_add(payload.len())?;
    let mut body = Vec::new();
    body.try_reserve_exact(body_len).ok()?;
    body.extend_from_slice(&type_indicator.to_be_bytes());
    body.extend_from_slice(&0u32.to_be_bytes());
    body.extend_from_slice(payload);
    make_box(b"data", &body)
}

fn text_item(fourcc: &[u8; 4], text: &[u8]) -> Option<Vec<u8>> {
    let data = data_atom(1, text)?;
    make_box(fourcc, &data)
}

fn cover_item(image: &[u8], is_png: bool) -> Option<Vec<u8>> {
    let data = data_atom(if is_png { 14 } else { 13 }, image)?;
    make_box(b"covr", &data)
}

fn freeform_item(name: &[u8], text: &[u8]) -> Option<Vec<u8>> {
    let mut mean_body = Vec::new();
    mean_body
        .try_reserve_exact(4usize.checked_add(MEAN.len())?)
        .ok()?;
    mean_body.extend_from_slice(&0u32.to_be_bytes());
    mean_body.extend_from_slice(MEAN);
    let mean = make_box(b"mean", &mean_body)?;

    let mut label_body = Vec::new();
    label_body
        .try_reserve_exact(4usize.checked_add(name.len())?)
        .ok()?;
    label_body.extend_from_slice(&0u32.to_be_bytes());
    label_body.extend_from_slice(name);
    let label = make_box(b"name", &label_body)?;

    let data = data_atom(1, text)?;
    let total = mean
        .len()
        .checked_add(label.len())?
        .checked_add(data.len())?;
    let mut body = Vec::new();
    body.try_reserve_exact(total).ok()?;
    body.extend_from_slice(&mean);
    body.extend_from_slice(&label);
    body.extend_from_slice(&data);
    make_box(b"----", &body)
}

fn hdlr_atom() -> Option<Vec<u8>> {
    // version/flags(4) + pre_defined(4) + handler_type(4) + reserved(12) + name(1)
    let mut body = [0u8; 25];
    body[8..12].copy_from_slice(b"mdir");
    make_box(b"hdlr", &body)
}

fn build_udta(fields: &[(&[u8], &[u8])], cover: &[u8], cover_is_png: bool) -> Option<Vec<u8>> {
    let mut items = Vec::new();
    for &(key, val) in fields {
        let item = match key {
            b"TITLE" => text_item(&ATOM_TITLE, val)?,
            b"ARTIST" => text_item(&ATOM_ARTIST, val)?,
            b"ALBUM" => text_item(&ATOM_ALBUM, val)?,
            b"LYRICS" => text_item(&ATOM_LYRICS, val)?,
            WORD_LYRICS_FIELD => freeform_item(WORD_LYRICS_FIELD, val)?,
            _ => return None,
        };
        items.try_reserve(1).ok()?;
        items.push(item);
    }
    if !cover.is_empty() {
        let item = cover_item(cover, cover_is_png)?;
        items.try_reserve(1).ok()?;
        items.push(item);
    }
    if items.is_empty() {
        return None;
    }

    let mut ilst_payload_len = 0usize;
    for item in &items {
        ilst_payload_len = ilst_payload_len.checked_add(item.len())?;
    }
    let mut ilst_payload = Vec::new();
    ilst_payload.try_reserve_exact(ilst_payload_len).ok()?;
    for item in &items {
        ilst_payload.extend_from_slice(item);
    }
    let ilst = make_box(b"ilst", &ilst_payload)?;
    let hdlr = hdlr_atom()?;

    let meta_payload_len = 4usize.checked_add(hdlr.len())?.checked_add(ilst.len())?;
    let mut meta_payload = Vec::new();
    meta_payload.try_reserve_exact(meta_payload_len).ok()?;
    meta_payload.extend_from_slice(&0u32.to_be_bytes());
    meta_payload.extend_from_slice(&hdlr);
    meta_payload.extend_from_slice(&ilst);
    let meta = make_box(b"meta", &meta_payload)?;
    make_box(b"udta", &meta)
}

/// Walks sibling boxes matching `Mp4Tagger.parseBoxes` (`size <= Int.MAX_VALUE`).
fn parse_boxes_i32(bytes: &[u8], start: usize, end: usize) -> Vec<BoxRef> {
    let mut out = Vec::new();
    for b in boxes(bytes, start, end) {
        if b.size > i32::MAX as usize {
            break;
        }
        out.push(b);
    }
    out
}

fn collect_offset_boxes(bytes: &[u8], b: BoxRef, out: &mut Vec<BoxRef>) -> Option<()> {
    if b.kind == *b"stco" || b.kind == *b"co64" {
        out.try_reserve(1).ok()?;
        out.push(b);
        return Some(());
    }
    if CONTAINERS.contains(&b.kind) {
        for child in parse_boxes_i32(bytes, b.content(), b.end()) {
            collect_offset_boxes(bytes, child, out)?;
        }
    }
    Some(())
}

/// Returns `Ok(Some(patch))` to rewrite, `Ok(None)` for unchanged `[0]`,
/// and `Err(())` only for malformed wire input.
fn build_patch(
    bytes: &[u8],
    fields_raw: &[u8],
    cover: &[u8],
    cover_is_png: bool,
) -> Result<Option<Vec<u8>>, ()> {
    let fields = decode_fields(fields_raw).ok_or(())?;
    for &(key, _) in &fields {
        if !matches!(
            key,
            b"TITLE" | b"ARTIST" | b"ALBUM" | b"LYRICS" | WORD_LYRICS_FIELD
        ) {
            return Err(());
        }
    }
    if fields.is_empty() && cover.is_empty() {
        return Ok(None);
    }
    let Some(udta) = build_udta(&fields, cover, cover_is_png) else {
        return Ok(None);
    };
    if bytes
        .len()
        .checked_add(udta.len())
        .is_none_or(|n| n > i32::MAX as usize)
    {
        return Ok(None);
    }
    let Some(moov) = parse_boxes_i32(bytes, 0, bytes.len())
        .into_iter()
        .find(|b| b.kind == *b"moov")
    else {
        return Ok(None);
    };

    let insert_at = moov.end();
    let delta = udta.len();
    let prefix = bytes.get(..insert_at).ok_or(())?;

    let (moov_kind, moov_new_size) = if moov.raw_size32 == 0 {
        (0u8, 0u64)
    } else {
        let Some(new_sz) = (moov.size as u64).checked_add(delta as u64) else {
            return Ok(None);
        };
        if moov.header_len == 16 {
            (2u8, new_sz)
        } else {
            (1u8, new_sz)
        }
    };

    let mut offset_boxes = Vec::new();
    if collect_offset_boxes(bytes, moov, &mut offset_boxes).is_none() {
        return Ok(None);
    }

    let mut u32_patches: Vec<(u32, u32)> = Vec::new();
    let mut u64_patches: Vec<(u32, u64)> = Vec::new();
    for b in offset_boxes {
        let Some(base) = b.content().checked_add(4) else {
            return Ok(None);
        };
        let Some(raw_count) = read_u32(prefix, base) else {
            return Ok(None);
        };
        // Kotlin casts readU32 to signed Int; negative values make repeat(count) run 0 times.
        let count = raw_count as i32;
        if count <= 0 {
            continue;
        }
        let Ok(count_usize) = usize::try_from(count) else {
            return Ok(None);
        };
        let Some(mut p) = base.checked_add(4) else {
            return Ok(None);
        };
        if b.kind == *b"stco" {
            let Some(table_end) = count_usize.checked_mul(4).and_then(|n| p.checked_add(n)) else {
                return Ok(None);
            };
            if table_end > prefix.len() {
                return Ok(None);
            }
            for _ in 0..count_usize {
                let Some(off) = read_u32(prefix, p) else {
                    return Ok(None);
                };
                if u64::from(off) >= insert_at as u64 {
                    let pos_u32 = u32::try_from(p).ok().ok_or(())?;
                    let delta_u32 = u32::try_from(delta).ok().ok_or(())?;
                    u32_patches.try_reserve(1).ok().ok_or(())?;
                    u32_patches.push((pos_u32, off.wrapping_add(delta_u32)));
                }
                p += 4;
            }
        } else {
            let Some(table_end) = count_usize.checked_mul(8).and_then(|n| p.checked_add(n)) else {
                return Ok(None);
            };
            if table_end > prefix.len() {
                return Ok(None);
            }
            for _ in 0..count_usize {
                let Some(off) = read_u64(prefix, p) else {
                    return Ok(None);
                };
                // Match Kotlin signed Long comparison: high-bit offsets read negative and fail >= insertAt.
                if off <= i64::MAX as u64 && off >= insert_at as u64 {
                    let pos_u32 = u32::try_from(p).ok().ok_or(())?;
                    u64_patches.try_reserve(1).ok().ok_or(())?;
                    u64_patches.push((pos_u32, off.wrapping_add(delta as u64)));
                }
                p += 8;
            }
        }
    }

    let insert_at_u32 = u32::try_from(insert_at).ok().ok_or(())?;
    let moov_off_u32 = u32::try_from(moov.offset).ok().ok_or(())?;
    let u32_cnt = u32::try_from(u32_patches.len()).ok().ok_or(())?;
    let u64_cnt = u32::try_from(u64_patches.len()).ok().ok_or(())?;

    let header_len = 1usize + 4 + 4 + 1 + 8 + 4 + 4;
    let u32_bytes = u32_patches.len().checked_mul(8).ok_or(())?;
    let u64_bytes = u64_patches.len().checked_mul(12).ok_or(())?;
    let total = header_len
        .checked_add(u32_bytes)
        .and_then(|n| n.checked_add(u64_bytes))
        .and_then(|n| n.checked_add(udta.len()))
        .ok_or(())?;

    let mut out = Vec::new();
    out.try_reserve_exact(total).ok().ok_or(())?;
    out.push(1);
    out.extend_from_slice(&insert_at_u32.to_be_bytes());
    out.extend_from_slice(&moov_off_u32.to_be_bytes());
    out.push(moov_kind);
    out.extend_from_slice(&moov_new_size.to_be_bytes());
    out.extend_from_slice(&u32_cnt.to_be_bytes());
    for (pos, val) in u32_patches {
        out.extend_from_slice(&pos.to_be_bytes());
        out.extend_from_slice(&val.to_be_bytes());
    }
    out.extend_from_slice(&u64_cnt.to_be_bytes());
    for (pos, val) in u64_patches {
        out.extend_from_slice(&pos.to_be_bytes());
        out.extend_from_slice(&val.to_be_bytes());
    }
    out.extend_from_slice(&udta);
    Ok(Some(out))
}

#[no_mangle]
pub extern "system" fn Java_com_music_nova_download_Mp4TaggerRust_nativeTag(
    env: JNIEnv,
    _: JObject,
    bytes: JByteArray,
    fields: JByteArray,
    cover: JByteArray,
    cover_is_png: jboolean,
) -> jbyteArray {
    let run = std::panic::catch_unwind(|| -> Option<jbyteArray> {
        let input = read_jbytes(&env, &bytes)?;
        let field_bytes = read_jbytes(&env, &fields)?;
        let cover_bytes = read_jbytes(&env, &cover)?;
        let patch = build_patch(&input, &field_bytes, &cover_bytes, cover_is_png != 0).ok()?;
        let out_bytes = patch.as_deref().unwrap_or(&[0u8]);
        write_jbytes(&env, out_bytes)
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

    fn mk_box(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        make_box(kind, payload).unwrap()
    }

    fn mk_ext_box(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&1u32.to_be_bytes());
        out.extend_from_slice(kind);
        out.extend_from_slice(&((16 + payload.len()) as u64).to_be_bytes());
        out.extend_from_slice(payload);
        out
    }

    fn encode_fields(pairs: &[(&str, &str)]) -> Vec<u8> {
        let mut out = Vec::new();
        for &(k, v) in pairs {
            out.push(k.len() as u8);
            out.extend_from_slice(k.as_bytes());
            out.extend_from_slice(&(v.len() as u32).to_be_bytes());
            out.extend_from_slice(v.as_bytes());
        }
        out
    }

    fn mp4_with_co64(offset_val: u64, ext_moov: bool, raw0_moov: bool) -> Vec<u8> {
        let ftyp = mk_box(b"ftyp", &[0u8; 8]);
        let mut co64_payload = vec![0u8; 16];
        co64_payload[7] = 1;
        co64_payload[8..16].copy_from_slice(&offset_val.to_be_bytes());
        let stbl = mk_box(b"stbl", &mk_box(b"co64", &co64_payload));
        let trak = mk_box(b"trak", &mk_box(b"mdia", &mk_box(b"minf", &stbl)));
        let moov = if raw0_moov {
            let mut v = Vec::new();
            v.extend_from_slice(&0u32.to_be_bytes());
            v.extend_from_slice(b"moov");
            v.extend_from_slice(&trak);
            v
        } else if ext_moov {
            mk_ext_box(b"moov", &trak)
        } else {
            mk_box(b"moov", &trak)
        };
        let mut out = ftyp;
        out.extend_from_slice(&moov);
        if !raw0_moov {
            out.extend_from_slice(&mk_box(b"mdat", &[1, 2, 3, 4]));
        }
        out
    }

    #[test]
    fn builds_iso_latin1_atoms_png_cover_and_freeform() {
        let input = mp4_with_co64(200, false, false);
        let fields = encode_fields(&[
            ("TITLE", "Song"),
            ("ARTIST", "Artist"),
            ("ALBUM", "Album"),
            ("LYRICS", "[00:01.00]Hi"),
            ("NOVA_LYRICS", "[00:01.00]<00:01.00>Hi<00:02.00>"),
        ]);
        let patch = build_patch(&input, &fields, &[1, 2, 3], true)
            .unwrap()
            .unwrap();
        assert_eq!(patch[0], 1);
        assert_eq!(patch[9], 1); // u32 moov patch
        let u32_cnt = read_u32(&patch, 18).unwrap();
        assert_eq!(u32_cnt, 0);
        let u64_cnt = read_u32(&patch, 22).unwrap();
        assert_eq!(u64_cnt, 1);
        let udta = &patch[22 + 4 + 12..];
        assert!(udta.windows(4).any(|w| w == ATOM_TITLE));
        assert!(udta.windows(4).any(|w| w == ATOM_ARTIST));
        assert!(udta.windows(4).any(|w| w == ATOM_ALBUM));
        assert!(udta.windows(4).any(|w| w == ATOM_LYRICS));
        assert!(udta.windows(4).any(|w| w == b"----"));
        assert!(udta.windows(MEAN.len()).any(|w| w == MEAN));
        assert!(udta
            .windows(WORD_LYRICS_FIELD.len())
            .any(|w| w == WORD_LYRICS_FIELD));
        // PNG cover type indicator 14.
        assert!(udta.windows(8).any(|w| w == [0, 0, 0, 14, 0, 0, 0, 0]));
    }

    #[test]
    fn handles_ext_moov_raw0_moov_high_bit_co64_and_truncated_tables() {
        let fields = encode_fields(&[("TITLE", "T")]);

        // Extended 16-byte moov header -> moov_kind == 2.
        let ext = mp4_with_co64(200, true, false);
        let p_ext = build_patch(&ext, &fields, &[], false).unwrap().unwrap();
        assert_eq!(p_ext[9], 2);

        // rawSize32 == 0 -> moov_kind == 0 (leave size field untouched).
        let raw0 = mp4_with_co64(200, false, true);
        let p_raw0 = build_patch(&raw0, &fields, &[], false).unwrap().unwrap();
        assert_eq!(p_raw0[9], 0);
        assert_eq!(read_u64(&p_raw0, 10), Some(0));

        // High-bit co64 offset reads negative as signed Long in Kotlin -> NOT patched.
        let high = mp4_with_co64(0x8000_0000_0000_0100, false, false);
        let p_high = build_patch(&high, &fields, &[], false).unwrap().unwrap();
        assert_eq!(read_u32(&p_high, 22), Some(0));

        // Truncated stco claiming 100 entries -> Ok(None) ([0]).
        let mut bad_stco = vec![0u8; 8];
        bad_stco[7] = 100;
        let bad_moov = mk_box(
            b"moov",
            &mk_box(
                b"trak",
                &mk_box(
                    b"mdia",
                    &mk_box(b"minf", &mk_box(b"stbl", &mk_box(b"stco", &bad_stco))),
                ),
            ),
        );
        let mut bad_file = mk_box(b"ftyp", &[0u8; 8]);
        bad_file.extend_from_slice(&bad_moov);
        assert_eq!(build_patch(&bad_file, &fields, &[], false), Ok(None));

        // Empty fields + empty cover -> Ok(None); unknown key -> Err(()).
        assert_eq!(build_patch(&ext, &[], &[], false), Ok(None));
        assert!(build_patch(&ext, &[3, b'B', b'A', b'D', 0, 0, 0, 1, b'x'], &[], false).is_err());
    }
}
