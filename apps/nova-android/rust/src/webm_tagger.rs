//! Builds Matroska `Tags` / `Attachments` elements and patches a declared
//! `Segment` size in place using only the file's leading prefix and total size.
//!
//! Wire output:
//! - `[0]` when unchanged, invalid EBML/Segment, size mismatch, or overflow.
//! - `[2]` when `head` is a truncated prefix (`head.len() < file_size`) and
//!   the caller should retry once with the full buffer.
//! - `[1][seg_size_offset u32 BE][vint_width u8 (0 = unknown)][new_vint bytes][tail bytes]`.
use crate::flac_tagger::decode_fields;
use jni::objects::{JByteArray, JObject};
use jni::sys::{jbyteArray, jlong};
use jni::JNIEnv;

const EBML_HEADER_ID: [u8; 4] = [0x1A, 0x45, 0xDF, 0xA3];
const SEGMENT_ID: [u8; 4] = [0x18, 0x53, 0x80, 0x67];
const ID_TAGS: [u8; 4] = [0x12, 0x54, 0xC3, 0x67];
const ID_TAG: [u8; 2] = [0x73, 0x73];
const ID_TARGETS: [u8; 2] = [0x63, 0xC0];
const ID_SIMPLETAG: [u8; 2] = [0x67, 0xC8];
const ID_TAGNAME: [u8; 2] = [0x45, 0xA3];
const ID_TAGSTRING: [u8; 2] = [0x44, 0x87];
const ID_ATTACHMENTS: [u8; 4] = [0x19, 0x41, 0xA4, 0x69];
const ID_ATTACHEDFILE: [u8; 2] = [0x61, 0xA7];
const ID_FILENAME: [u8; 2] = [0x46, 0x6E];
const ID_FILEDESCRIPTION: [u8; 2] = [0x46, 0x7E];
const ID_FILEMIMETYPE: [u8; 2] = [0x46, 0x60];
const ID_FILEDATA: [u8; 2] = [0x46, 0x5C];
const ID_FILEUID: [u8; 2] = [0x46, 0xAE];

struct VintSize {
    value: u64,
    width: usize,
    is_unknown: bool,
}

fn read_size(bytes: &[u8], offset: usize) -> Option<VintSize> {
    let first = *bytes.get(offset)?;
    let mut width = 1usize;
    let mut mask = 0x80u8;
    while mask != 0 && (first & mask) == 0 {
        mask >>= 1;
        width += 1;
    }
    if mask == 0 {
        return None;
    }
    let end = offset.checked_add(width)?;
    let slice = bytes.get(offset..end)?;
    let mut value = u64::from(first & (mask - 1));
    for &b in &slice[1..] {
        value = (value << 8) | u64::from(b);
    }
    let max_val = (1u64 << (7 * width)) - 1;
    Some(VintSize {
        value,
        width,
        is_unknown: value == max_val,
    })
}

fn write_vint(out: &mut [u8], value: u64, width: usize) -> Option<()> {
    if !(1..=8).contains(&width) || out.len() < width {
        return None;
    }
    let mut v = value;
    for i in (0..width).rev() {
        out[i] = (v & 0xFF) as u8;
        v >>= 8;
    }
    out[0] |= 0x80u8 >> (width - 1);
    Some(())
}

fn encode_vint(value: u64) -> Option<Vec<u8>> {
    if value > (1u64 << 56) - 2 {
        return None;
    }
    let mut width = 1usize;
    while width < 8 && value > (1u64 << (7 * width)) - 2 {
        width += 1;
    }
    let mut buf = vec![0u8; width];
    write_vint(&mut buf, value, width)?;
    Some(buf)
}

fn push_elem(out: &mut Vec<u8>, id: &[u8], payload: &[u8]) -> Option<()> {
    let size = encode_vint(u64::try_from(payload.len()).ok()?)?;
    out.try_reserve(id.len() + size.len() + payload.len())
        .ok()?;
    out.extend_from_slice(id);
    out.extend_from_slice(&size);
    out.extend_from_slice(payload);
    Some(())
}

fn build_tail(fields: &[(&[u8], &[u8])], cover: &[u8], cover_mime: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    if !fields.is_empty() {
        let mut tag_payload = Vec::new();
        push_elem(&mut tag_payload, &ID_TARGETS, &[])?;
        for &(key, val) in fields {
            let mut simple_payload = Vec::new();
            push_elem(&mut simple_payload, &ID_TAGNAME, key)?;
            push_elem(&mut simple_payload, &ID_TAGSTRING, val)?;
            push_elem(&mut tag_payload, &ID_SIMPLETAG, &simple_payload)?;
        }
        let mut tags_payload = Vec::new();
        push_elem(&mut tags_payload, &ID_TAG, &tag_payload)?;
        push_elem(&mut out, &ID_TAGS, &tags_payload)?;
    }

    if !cover.is_empty() {
        let mut attached = Vec::new();
        push_elem(&mut attached, &ID_FILENAME, b"cover.jpg")?;
        push_elem(&mut attached, &ID_FILEDESCRIPTION, b"Cover (front)")?;
        push_elem(&mut attached, &ID_FILEMIMETYPE, cover_mime)?;
        push_elem(&mut attached, &ID_FILEUID, &[0, 0, 0, 0, 0, 0, 0, 1])?;
        push_elem(&mut attached, &ID_FILEDATA, cover)?;
        let mut attachments_payload = Vec::new();
        push_elem(&mut attachments_payload, &ID_ATTACHEDFILE, &attached)?;
        push_elem(&mut out, &ID_ATTACHMENTS, &attachments_payload)?;
    }
    Some(out)
}

enum BuildOutcome {
    Unchanged,
    NeedMoreHead,
    Patch(Vec<u8>),
}

fn build_patch(
    head: &[u8],
    file_size: u64,
    fields_raw: &[u8],
    cover: &[u8],
    cover_mime: &[u8],
) -> Option<BuildOutcome> {
    let fields = decode_fields(fields_raw)?;
    let tail = build_tail(&fields, cover, cover_mime)?;
    if tail.is_empty() {
        return Some(BuildOutcome::Unchanged);
    }
    if file_size < 16 || head.get(..4) != Some(&EBML_HEADER_ID[..]) {
        return Some(BuildOutcome::Unchanged);
    }

    let is_prefix = (head.len() as u64) < file_size;
    let Some(header_size) = read_size(head, 4) else {
        return Some(if is_prefix {
            BuildOutcome::NeedMoreHead
        } else {
            BuildOutcome::Unchanged
        });
    };
    let Ok(header_len) = usize::try_from(header_size.value) else {
        return Some(BuildOutcome::Unchanged);
    };
    let Some(segment_id_offset) = 4usize
        .checked_add(header_size.width)
        .and_then(|v| v.checked_add(header_len))
    else {
        return Some(BuildOutcome::Unchanged);
    };
    let Some(seg_end) = segment_id_offset.checked_add(4) else {
        return Some(BuildOutcome::Unchanged);
    };
    if seg_end > head.len() {
        return Some(if is_prefix && (seg_end as u64) <= file_size {
            BuildOutcome::NeedMoreHead
        } else {
            BuildOutcome::Unchanged
        });
    }
    if head.get(segment_id_offset..seg_end) != Some(&SEGMENT_ID[..]) {
        return Some(BuildOutcome::Unchanged);
    }

    let Some(segment_size) = read_size(head, seg_end) else {
        return Some(if is_prefix {
            BuildOutcome::NeedMoreHead
        } else {
            BuildOutcome::Unchanged
        });
    };
    let Some(segment_content_start) = u64::try_from(seg_end)
        .ok()
        .and_then(|v| v.checked_add(u64::try_from(segment_size.width).ok()?))
    else {
        return Some(BuildOutcome::Unchanged);
    };
    let seg_size_off_u32 = u32::try_from(seg_end).ok()?;

    let mut out = Vec::new();
    if segment_size.is_unknown {
        out.try_reserve_exact(6usize.checked_add(tail.len())?)
            .ok()?;
        out.push(1);
        out.extend_from_slice(&seg_size_off_u32.to_be_bytes());
        out.push(0); // width 0 signals unknown-size Segment (append only)
        out.extend_from_slice(&tail);
        return Some(BuildOutcome::Patch(out));
    }

    let Some(declared_end) = segment_content_start.checked_add(segment_size.value) else {
        return Some(BuildOutcome::Unchanged);
    };
    if declared_end != file_size {
        return Some(BuildOutcome::Unchanged);
    }
    let Some(new_size) = segment_size
        .value
        .checked_add(u64::try_from(tail.len()).ok()?)
    else {
        return Some(BuildOutcome::Unchanged);
    };
    let max_for_width = (1u64 << (7 * segment_size.width)) - 2;
    if new_size > max_for_width {
        return Some(BuildOutcome::Unchanged);
    }
    let mut new_vint = vec![0u8; segment_size.width];
    write_vint(&mut new_vint, new_size, segment_size.width)?;
    out.try_reserve_exact(
        6usize
            .checked_add(segment_size.width)?
            .checked_add(tail.len())?,
    )
    .ok()?;
    out.push(1);
    out.extend_from_slice(&seg_size_off_u32.to_be_bytes());
    out.push(u8::try_from(segment_size.width).ok()?);
    out.extend_from_slice(&new_vint);
    out.extend_from_slice(&tail);
    Some(BuildOutcome::Patch(out))
}

fn read_bytes(env: &JNIEnv, array: &JByteArray) -> Option<Vec<u8>> {
    let len = usize::try_from(env.get_array_length(array).ok()?).ok()?;
    let mut buf = Vec::new();
    buf.try_reserve_exact(len).ok()?;
    buf.resize(len, 0i8);
    env.get_byte_array_region(array, 0, &mut buf).ok()?;
    Some(buf.into_iter().map(|b| b as u8).collect())
}

#[no_mangle]
pub extern "system" fn Java_com_music_nova_download_WebmTaggerRust_nativeBuild(
    env: JNIEnv,
    _: JObject,
    head: JByteArray,
    file_size: jlong,
    fields: JByteArray,
    cover: JByteArray,
    cover_mime: JByteArray,
) -> jbyteArray {
    let run = std::panic::catch_unwind(|| -> Option<jbyteArray> {
        let size_u64 = u64::try_from(file_size).ok()?;
        let head_bytes = read_bytes(&env, &head)?;
        let field_bytes = read_bytes(&env, &fields)?;
        let cover_bytes = read_bytes(&env, &cover)?;
        let mime_bytes = read_bytes(&env, &cover_mime)?;
        let response = match build_patch(
            &head_bytes,
            size_u64,
            &field_bytes,
            &cover_bytes,
            &mime_bytes,
        )? {
            BuildOutcome::Unchanged => vec![0u8],
            BuildOutcome::NeedMoreHead => vec![2u8],
            BuildOutcome::Patch(buf) => buf,
        };
        let out_len = i32::try_from(response.len()).ok()?;
        let out = env.new_byte_array(out_len).ok()?;
        let signed: Vec<i8> = response.into_iter().map(|b| b as i8).collect();
        env.set_byte_array_region(&out, 0, &signed).ok()?;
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

    fn fake_webm(seg_size: &[u8], body_len: usize) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&EBML_HEADER_ID);
        out.push(0x84); // 1-byte vint = 4
        out.extend_from_slice(&[0u8; 4]);
        out.extend_from_slice(&SEGMENT_ID);
        out.extend_from_slice(seg_size);
        out.extend_from_slice(&vec![1u8; body_len]);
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

    #[test]
    fn vint_widths_one_through_eight_and_unknown() {
        for w in 1..=8usize {
            let max_known = (1u64 << (7 * w)) - 2;
            let mut buf = vec![0u8; w];
            write_vint(&mut buf, max_known, w).unwrap();
            let parsed = read_size(&buf, 0).unwrap();
            assert_eq!(parsed.width, w);
            assert_eq!(parsed.value, max_known);
            assert!(!parsed.is_unknown);

            let unknown = (1u64 << (7 * w)) - 1;
            write_vint(&mut buf, unknown, w).unwrap();
            let parsed_u = read_size(&buf, 0).unwrap();
            assert_eq!(parsed_u.width, w);
            assert!(parsed_u.is_unknown);
        }
        assert!(read_size(&[0x00], 0).is_none());
        assert!(read_size(&[0x40], 0).is_none());
    }

    #[test]
    fn unknown_and_definite_segment_patching_and_overflow() {
        let fields = encode_fields(&[("TITLE", "T")]);
        // Unknown-size 8-byte all-ones vint.
        let unknown_bytes = [0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF];
        let webm_u = fake_webm(&unknown_bytes, 10);
        match build_patch(&webm_u, webm_u.len() as u64, &fields, &[], b"image/jpeg").unwrap() {
            BuildOutcome::Patch(p) => {
                assert_eq!(p[0], 1);
                assert_eq!(p[5], 0); // unknown width marker
                assert!(p.len() > 6);
            }
            _ => panic!("expected patch"),
        }

        // Definite 2-byte vint matching body_len = 20.
        let webm_d = fake_webm(&[0x40, 20], 20);
        match build_patch(&webm_d, webm_d.len() as u64, &fields, &[], b"image/jpeg").unwrap() {
            BuildOutcome::Patch(p) => {
                assert_eq!(p[0], 1);
                assert_eq!(u32::from_be_bytes([p[1], p[2], p[3], p[4]]), 13);
                assert_eq!(p[5], 2);
                let tail_len = p.len() - 8;
                let decoded = read_size(&p[6..8], 0).unwrap();
                assert_eq!(decoded.value, 20 + tail_len as u64);
            }
            _ => panic!("expected patch"),
        }

        // Overflow: 1-byte vint already at 120 cannot grow by tags.
        let webm_ov = fake_webm(&[0x80 | 120], 120);
        assert!(matches!(
            build_patch(&webm_ov, webm_ov.len() as u64, &fields, &[], b"image/jpeg").unwrap(),
            BuildOutcome::Unchanged
        ));

        // Mismatched declaredEnd != fileSize -> Unchanged.
        let webm_bad = fake_webm(&[0x40, 19], 20);
        assert!(matches!(
            build_patch(
                &webm_bad,
                webm_bad.len() as u64,
                &fields,
                &[],
                b"image/jpeg"
            )
            .unwrap(),
            BuildOutcome::Unchanged
        ));

        // Truncated prefix triggers NeedMoreHead.
        assert!(matches!(
            build_patch(
                &webm_d[..6],
                webm_d.len() as u64,
                &fields,
                &[],
                b"image/jpeg"
            )
            .unwrap(),
            BuildOutcome::NeedMoreHead
        ));

        // Empty fields and empty cover -> Unchanged.
        assert!(matches!(
            build_patch(&webm_u, webm_u.len() as u64, &[], &[], b"image/jpeg").unwrap(),
            BuildOutcome::Unchanged
        ));
    }
}
