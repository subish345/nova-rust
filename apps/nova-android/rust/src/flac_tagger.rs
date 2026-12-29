//! Rewrites a FLAC file's metadata block chain in place of its prefix, leaving
//! audio frames untouched.
//!
//! Wire input:
//! - `head`: prefix covering at least the entire FLAC metadata block chain.
//! - `fields`: repeated `[key_len u8][key ASCII][val_len u32 BE][val UTF-8]`,
//!   with blank values already filtered by Kotlin (matching Unicode BMP `isBlank`).
//! - `cover`: raw cover bytes (empty means no cover).
//! - `cover_mime`: ASCII-encoded MIME bytes (matching Kotlin `toByteArray(US_ASCII)`).
//!
//! Wire output:
//! - `[0]` when unchanged, truncated, invalid magic, non-STREAMINFO first block,
//!   or no additions survive the 24-bit block limit.
//! - `[1][audio_start u32 BE][metadata bytes...]` on success.
use jni::objects::{JByteArray, JObject};
use jni::sys::jbyteArray;
use jni::JNIEnv;

const MAGIC: &[u8; 4] = b"fLaC";
const BLOCK_HEADER: usize = 4;
const TYPE_STREAMINFO: u8 = 0;
const TYPE_PADDING: u8 = 1;
const TYPE_VORBIS_COMMENT: u8 = 4;
const TYPE_PICTURE: u8 = 6;
const MAX_BLOCK_BYTES: usize = (1 << 24) - 1;
const PICTURE_FRONT_COVER: u32 = 3;
const VENDOR: &[u8] = b"Nova";

struct Block {
    kind: u8,
    start: usize,
    length: usize,
}

pub(crate) fn decode_fields(raw: &[u8]) -> Option<Vec<(&[u8], &[u8])>> {
    let mut fields = Vec::new();
    let mut pos = 0usize;
    while pos < raw.len() {
        let key_len = usize::from(*raw.get(pos)?);
        pos += 1;
        let key_end = pos.checked_add(key_len)?;
        let key = raw.get(pos..key_end)?;
        pos = key_end;
        let len_end = pos.checked_add(4)?;
        let len_bytes = raw.get(pos..len_end)?;
        let val_len = usize::try_from(u32::from_be_bytes([
            len_bytes[0],
            len_bytes[1],
            len_bytes[2],
            len_bytes[3],
        ]))
        .ok()?;
        pos = len_end;
        let val_end = pos.checked_add(val_len)?;
        let val = raw.get(pos..val_end)?;
        pos = val_end;
        fields.try_reserve(1).ok()?;
        fields.push((key, val));
    }
    Some(fields)
}

fn vorbis_comment(fields: &[(&[u8], &[u8])]) -> Option<Vec<u8>> {
    if fields.is_empty() {
        return None;
    }
    let mut out = Vec::new();
    out.try_reserve(8 + VENDOR.len()).ok()?;
    // Vorbis comment lengths are little-endian with NO trailing framing bit.
    out.extend_from_slice(&(u32::try_from(VENDOR.len()).ok()?).to_le_bytes());
    out.extend_from_slice(VENDOR);
    out.extend_from_slice(&(u32::try_from(fields.len()).ok()?).to_le_bytes());
    for &(key, val) in fields {
        let entry_len = key.len().checked_add(1)?.checked_add(val.len())?;
        out.try_reserve(4usize.checked_add(entry_len)?).ok()?;
        out.extend_from_slice(&(u32::try_from(entry_len).ok()?).to_le_bytes());
        out.extend_from_slice(key);
        out.push(b'=');
        out.extend_from_slice(val);
    }
    Some(out)
}

fn picture(cover: &[u8], cover_mime: &[u8]) -> Option<Vec<u8>> {
    if cover.is_empty() {
        return None;
    }
    let total = 32usize
        .checked_add(cover_mime.len())?
        .checked_add(cover.len())?;
    let mut out = Vec::new();
    out.try_reserve_exact(total).ok()?;
    // FLAC PICTURE block uses big-endian lengths throughout.
    out.extend_from_slice(&PICTURE_FRONT_COVER.to_be_bytes());
    out.extend_from_slice(&(u32::try_from(cover_mime.len()).ok()?).to_be_bytes());
    out.extend_from_slice(cover_mime);
    for _ in 0..5 {
        out.extend_from_slice(&0u32.to_be_bytes());
    }
    out.extend_from_slice(&(u32::try_from(cover.len()).ok()?).to_be_bytes());
    out.extend_from_slice(cover);
    Some(out)
}

/// Returns `Ok(Some(response))` for valid rewrite, `Ok(None)` for unchanged/invalid FLAC,
/// and `Err(())` only if `fields` wire framing is malformed.
fn build_header(
    head: &[u8],
    fields_raw: &[u8],
    cover: &[u8],
    cover_mime: &[u8],
) -> Result<Option<Vec<u8>>, ()> {
    let fields = decode_fields(fields_raw).ok_or(())?;
    if head.get(..MAGIC.len()) != Some(&MAGIC[..]) {
        return Ok(None);
    }

    let mut blocks = Vec::new();
    let mut offset = MAGIC.len();
    loop {
        let Some(header_end) = offset.checked_add(BLOCK_HEADER) else {
            return Ok(None);
        };
        let Some(hdr) = head.get(offset..header_end) else {
            return Ok(None);
        };
        let flags = hdr[0];
        let length = (usize::from(hdr[1]) << 16) | (usize::from(hdr[2]) << 8) | usize::from(hdr[3]);
        let start = header_end;
        let Some(end) = start.checked_add(length) else {
            return Ok(None);
        };
        if end > head.len() {
            return Ok(None);
        }
        blocks.try_reserve(1).ok().ok_or(())?;
        blocks.push(Block {
            kind: flags & 0x7F,
            start,
            length,
        });
        offset = end;
        if flags & 0x80 != 0 {
            break;
        }
    }
    if blocks.first().map(|b| b.kind) != Some(TYPE_STREAMINFO) {
        return Ok(None);
    }

    let mut additions = Vec::new();
    if let Some(comment) = vorbis_comment(&fields) {
        if comment.len() <= MAX_BLOCK_BYTES {
            additions.push((TYPE_VORBIS_COMMENT, comment));
        }
    }
    if let Some(pic) = picture(cover, cover_mime) {
        if pic.len() <= MAX_BLOCK_BYTES {
            additions.push((TYPE_PICTURE, pic));
        }
    }
    if additions.is_empty() {
        return Ok(None);
    }

    let kept: Vec<&Block> = blocks
        .iter()
        .filter(|b| !matches!(b.kind, TYPE_PADDING | TYPE_VORBIS_COMMENT | TYPE_PICTURE))
        .collect();
    let total_blocks = kept.len() + additions.len();
    let audio_start = u32::try_from(offset).ok().ok_or(())?;

    let mut out = Vec::new();
    out.try_reserve(5 + MAGIC.len() + offset).ok().ok_or(())?;
    out.push(1);
    out.extend_from_slice(&audio_start.to_be_bytes());
    out.extend_from_slice(MAGIC);

    let mut written = 0usize;
    for block in kept {
        written += 1;
        let is_last = written == total_blocks;
        let payload = head
            .get(block.start..block.start + block.length)
            .ok_or(())?;
        out.try_reserve(BLOCK_HEADER + payload.len())
            .ok()
            .ok_or(())?;
        out.push(if is_last {
            block.kind | 0x80
        } else {
            block.kind
        });
        out.push(((payload.len() >> 16) & 0xFF) as u8);
        out.push(((payload.len() >> 8) & 0xFF) as u8);
        out.push((payload.len() & 0xFF) as u8);
        out.extend_from_slice(payload);
    }
    for (kind, payload) in additions {
        written += 1;
        let is_last = written == total_blocks;
        out.try_reserve(BLOCK_HEADER + payload.len())
            .ok()
            .ok_or(())?;
        out.push(if is_last { kind | 0x80 } else { kind });
        out.push(((payload.len() >> 16) & 0xFF) as u8);
        out.push(((payload.len() >> 8) & 0xFF) as u8);
        out.push((payload.len() & 0xFF) as u8);
        out.extend_from_slice(&payload);
    }
    Ok(Some(out))
}

pub(crate) fn read_jbytes(env: &JNIEnv, array: &JByteArray) -> Option<Vec<u8>> {
    let len = usize::try_from(env.get_array_length(array).ok()?).ok()?;
    let mut out = Vec::new();
    out.try_reserve_exact(len).ok()?;
    let mut chunk = [0i8; 8192];
    let mut offset = 0usize;
    while offset < len {
        let take = (len - offset).min(chunk.len());
        let start = i32::try_from(offset).ok()?;
        env.get_byte_array_region(array, start, &mut chunk[..take])
            .ok()?;
        out.extend(chunk[..take].iter().map(|&b| b as u8));
        offset += take;
    }
    Some(out)
}

pub(crate) fn write_jbytes(env: &JNIEnv, bytes: &[u8]) -> Option<jbyteArray> {
    let out_len = i32::try_from(bytes.len()).ok()?;
    let out = env.new_byte_array(out_len).ok()?;
    let mut chunk = [0i8; 8192];
    let mut offset = 0usize;
    for slice in bytes.chunks(chunk.len()) {
        let take = slice.len();
        for (dst, &src) in chunk[..take].iter_mut().zip(slice) {
            *dst = src as i8;
        }
        let start = i32::try_from(offset).ok()?;
        env.set_byte_array_region(&out, start, &chunk[..take])
            .ok()?;
        offset += take;
    }
    Some(out.into_raw())
}

#[no_mangle]
pub extern "system" fn Java_com_music_nova_download_FlacTaggerRust_nativeHeader(
    env: JNIEnv,
    _: JObject,
    head: JByteArray,
    fields: JByteArray,
    cover: JByteArray,
    cover_mime: JByteArray,
) -> jbyteArray {
    let run = std::panic::catch_unwind(|| -> Option<jbyteArray> {
        let head_bytes = read_jbytes(&env, &head)?;
        let field_bytes = read_jbytes(&env, &fields)?;
        let cover_bytes = read_jbytes(&env, &cover)?;
        let mime_bytes = read_jbytes(&env, &cover_mime)?;
        let response = build_header(&head_bytes, &field_bytes, &cover_bytes, &mime_bytes).ok()?;
        let out_bytes = response.as_deref().unwrap_or(&[0u8]);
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

    fn block(kind: u8, payload: &[u8], last: bool) -> Vec<u8> {
        let mut out = Vec::with_capacity(4 + payload.len());
        out.push(if last { kind | 0x80 } else { kind });
        out.push(((payload.len() >> 16) & 0xFF) as u8);
        out.push(((payload.len() >> 8) & 0xFF) as u8);
        out.push((payload.len() & 0xFF) as u8);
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

    #[test]
    fn rewrites_le_vorbis_without_framing_bit_and_be_picture() {
        let mut input = MAGIC.to_vec();
        input.extend_from_slice(&block(TYPE_STREAMINFO, &[1u8; 34], false));
        input.extend_from_slice(&block(3, &[2u8; 18], false)); // SEEKTABLE kept
        input.extend_from_slice(&block(TYPE_PADDING, &[0u8; 32], false));
        input.extend_from_slice(&block(TYPE_VORBIS_COMMENT, &[9u8; 12], true));
        let expected_audio_start = input.len();
        input.extend_from_slice(&[7u8; 20]); // frames

        let fields = encode_fields(&[("TITLE", "Song"), ("LYRICS", "[00:01.00]Hi\n[00:02.00]Bye")]);
        let res = build_header(&input, &fields, &[3, 1, 4], b"image/png")
            .unwrap()
            .unwrap();
        assert_eq!(res[0], 1);
        let audio_start = u32::from_be_bytes([res[1], res[2], res[3], res[4]]) as usize;
        assert_eq!(audio_start, expected_audio_start);
        let meta = &res[5..];
        assert_eq!(&meta[..4], MAGIC);

        // Walk blocks: STREAMINFO(0), SEEKTABLE(3), VORBIS_COMMENT(4), PICTURE(6|0x80).
        let mut pos = 4;
        let mut kinds = Vec::new();
        let mut vorbis = Vec::new();
        let mut pic = Vec::new();
        loop {
            let flags = meta[pos];
            let len = ((meta[pos + 1] as usize) << 16)
                | ((meta[pos + 2] as usize) << 8)
                | meta[pos + 3] as usize;
            let body = &meta[pos + 4..pos + 4 + len];
            kinds.push(flags & 0x7F);
            if flags & 0x7F == TYPE_VORBIS_COMMENT {
                vorbis = body.to_vec();
            }
            if flags & 0x7F == TYPE_PICTURE {
                pic = body.to_vec();
            }
            pos += 4 + len;
            if flags & 0x80 != 0 {
                break;
            }
        }
        assert_eq!(pos, meta.len());
        assert_eq!(
            kinds,
            [TYPE_STREAMINFO, 3, TYPE_VORBIS_COMMENT, TYPE_PICTURE]
        );

        // Verify LE vendor & field count with no trailing framing bit.
        let vlen = u32::from_le_bytes([vorbis[0], vorbis[1], vorbis[2], vorbis[3]]) as usize;
        assert_eq!(&vorbis[4..4 + vlen], b"Nova");
        let fcount = u32::from_le_bytes([
            vorbis[4 + vlen],
            vorbis[5 + vlen],
            vorbis[6 + vlen],
            vorbis[7 + vlen],
        ]);
        assert_eq!(fcount, 2);

        // Verify BE picture block.
        assert_eq!(u32::from_be_bytes([pic[0], pic[1], pic[2], pic[3]]), 3);
        let mlen = u32::from_be_bytes([pic[4], pic[5], pic[6], pic[7]]) as usize;
        assert_eq!(&pic[8..8 + mlen], b"image/png");
    }

    #[test]
    fn rejects_invalid_truncated_non_streaminfo_and_empty_additions() {
        let valid = {
            let mut v = MAGIC.to_vec();
            v.extend_from_slice(&block(TYPE_STREAMINFO, &[0u8; 34], true));
            v
        };
        assert_eq!(build_header(&[0u8; 16], &[], &[], b"image/jpeg"), Ok(None));
        assert_eq!(build_header(&valid, &[], &[], b"image/jpeg"), Ok(None));
        // Truncated chain.
        let fields = encode_fields(&[("TITLE", "X")]);
        assert_eq!(
            build_header(&valid[..12], &fields, &[], b"image/jpeg"),
            Ok(None)
        );
        // First block is not STREAMINFO.
        let mut bad_first = MAGIC.to_vec();
        bad_first.extend_from_slice(&block(TYPE_PADDING, &[0u8; 4], true));
        assert_eq!(
            build_header(&bad_first, &fields, &[], b"image/jpeg"),
            Ok(None)
        );
        // Oversized cover (> 24-bit block limit) dropped cleanly; if nothing else -> Ok(None).
        let huge = vec![0u8; MAX_BLOCK_BYTES + 1];
        assert_eq!(build_header(&valid, &[], &huge, b"image/jpeg"), Ok(None));
        // Oversized cover with a valid title still emits VORBIS_COMMENT only.
        assert!(build_header(&valid, &fields, &huge, b"image/jpeg")
            .unwrap()
            .is_some());
        // Corrupt wire framing returns Err(()).
        assert!(build_header(&valid, &[5, b'T'], &[], b"image/jpeg").is_err());
    }
}
