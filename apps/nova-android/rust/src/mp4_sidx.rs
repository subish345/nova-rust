//! Builds a version-1 `sidx` box for an unindexed single-track fragmented MP4.
//!
//! Wire output:
//! - `[0]` when unchanged, already indexed, unsupported, or malformed (caller
//!   keeps its original `ByteArray` reference).
//! - `[1][insert_offset u32 BE][sidx bytes...]` when a `sidx` should be spliced
//!   directly after `moov`. Returning only the splice avoids copying the whole
//!   MP4 back across JNI.
use crate::mp4_boxes::{boxes, child, read_u32, read_u64, samples, write_u32, write_u64, BoxRef};
use jni::objects::{JByteArray, JObject};
use jni::sys::jbyteArray;
use jni::JNIEnv;

struct Fragment {
    offset: usize,
    end: usize,
    ticks: i64,
    decode_time: Option<u64>,
}

fn decode_time(bytes: &[u8], moof: BoxRef) -> Option<u64> {
    let traf = child(bytes, moof, *b"traf")?;
    let tfdt = child(bytes, traf, *b"tfdt")?;
    let version = *bytes.get(tfdt.content())?;
    let at = tfdt.content().checked_add(4)?;
    if version == 1 {
        read_u64(bytes, at)
    } else {
        read_u32(bytes, at).map(u64::from)
    }
}

fn build_sidx(bytes: &[u8]) -> Option<Vec<u8>> {
    let top = boxes(bytes, 0, bytes.len());
    if top.iter().any(|b| b.kind == *b"sidx") {
        return None;
    }
    let moov = top.iter().copied().find(|b| b.kind == *b"moov")?;
    let moofs: Vec<BoxRef> = top.into_iter().filter(|b| b.kind == *b"moof").collect();
    if moofs.is_empty() || moofs.first()?.offset < moov.end() {
        return None;
    }

    let moov_children = boxes(bytes, moov.content(), moov.end());
    let mvex = moov_children.iter().copied().find(|b| b.kind == *b"mvex")?;
    let traks: Vec<BoxRef> = moov_children
        .into_iter()
        .filter(|b| b.kind == *b"trak")
        .collect();
    if traks.len() != 1 {
        return None;
    }
    let trak = traks[0];
    let mdia = child(bytes, trak, *b"mdia")?;
    let mdhd = child(bytes, mdia, *b"mdhd")?;
    let mdhd_ver = *bytes.get(mdhd.content())?;
    let timescale_off = mdhd
        .content()
        .checked_add(if mdhd_ver == 1 { 20 } else { 12 })?;
    let timescale = read_u32(bytes, timescale_off)?;
    if timescale == 0 {
        return None;
    }
    let tkhd = child(bytes, trak, *b"tkhd")?;
    let tkhd_ver = *bytes.get(tkhd.content())?;
    let track_id_off = tkhd
        .content()
        .checked_add(if tkhd_ver == 1 { 20 } else { 12 })?;
    let track_id = read_u32(bytes, track_id_off)?;

    let mvex_children = boxes(bytes, mvex.content(), mvex.end());
    let mut trex_duration = 0u32;
    let mut trex_size = 0u32;
    for b in mvex_children {
        if b.kind == *b"trex" && read_u32(bytes, b.content().checked_add(4)?)? == track_id {
            trex_duration = read_u32(bytes, b.content().checked_add(12)?)?;
            trex_size = read_u32(bytes, b.content().checked_add(16)?)?;
            break;
        }
    }

    // sidx reference_count is a 16-bit big-endian field.
    if moofs.len() > 0xFFFF {
        return None;
    }
    let mut fragments = Vec::new();
    fragments.try_reserve_exact(moofs.len()).ok()?;
    for moof in moofs {
        let moof_samples = samples(bytes, moof, track_id, trex_duration, trex_size)?;
        let ticks = moof_samples
            .iter()
            .fold(0i64, |acc, s| acc.wrapping_add(i64::from(s.duration)));
        fragments.push(Fragment {
            offset: moof.offset,
            end: moof.end(),
            ticks,
            decode_time: decode_time(bytes, moof),
        });
    }
    let frag_len = fragments.len();
    for i in 0..frag_len {
        let next_start = fragments.get(i + 1).map_or(bytes.len(), |next| next.offset);
        let frag = fragments.get_mut(i)?;
        frag.end = next_start;
        if frag.ticks <= 0 || frag.end <= frag.offset {
            return None;
        }
    }

    let sidx_size = 40usize.checked_add(12usize.checked_mul(frag_len)?)?;
    let total_out = 5usize.checked_add(sidx_size)?;
    let insert_at = u32::try_from(moov.end()).ok()?;
    let first_offset = u64::try_from(fragments.first()?.offset.checked_sub(moov.end())?).ok()?;
    let earliest_pt = fragments.first()?.decode_time.unwrap_or(0);

    let mut out = Vec::new();
    out.try_reserve_exact(total_out).ok()?;
    out.resize(total_out, 0u8);
    out[0] = 1;
    write_u32(&mut out, 1, insert_at)?;
    let sidx = out.get_mut(5..)?;
    write_u32(sidx, 0, u32::try_from(sidx_size).ok()?)?;
    sidx.get_mut(4..8)?.copy_from_slice(b"sidx");
    sidx[8] = 1; // version 1: 64-bit times and offset
    write_u32(sidx, 12, track_id)?;
    write_u32(sidx, 16, timescale)?;
    write_u64(sidx, 20, earliest_pt)?;
    write_u64(sidx, 28, first_offset)?;
    let count_u16 = u16::try_from(frag_len).ok()?;
    sidx.get_mut(38..40)?
        .copy_from_slice(&count_u16.to_be_bytes());
    for (i, frag) in fragments.iter().enumerate() {
        let at = 40 + 12 * i;
        // Match Kotlin writeU32 truncation semantics cleanly.
        let ref_size = (frag.end - frag.offset) as u32;
        let sub_dur = frag.ticks as u32;
        write_u32(sidx, at, ref_size)?;
        write_u32(sidx, at + 4, sub_dur)?;
        // starts_with_SAP = 1, SAP_type = 1
        write_u32(sidx, at + 8, 0x9000_0000)?;
    }
    Some(out)
}

#[no_mangle]
pub extern "system" fn Java_com_music_nova_download_Mp4SidxRust_nativeEnsure(
    env: JNIEnv,
    _: JObject,
    input: JByteArray,
) -> jbyteArray {
    let run = std::panic::catch_unwind(|| -> Option<jbyteArray> {
        let len = usize::try_from(env.get_array_length(&input).ok()?).ok()?;
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(len).ok()?;
        bytes.resize(len, 0i8);
        env.get_byte_array_region(&input, 0, &mut bytes).ok()?;
        let raw: Vec<u8> = bytes.into_iter().map(|b| b as u8).collect();
        let response = build_sidx(&raw).unwrap_or_else(|| vec![0u8]);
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

    fn u32_be(v: u32) -> [u8; 4] {
        v.to_be_bytes()
    }

    fn box_bytes(kind: &[u8; 4], parts: &[&[u8]]) -> Vec<u8> {
        let body_len: usize = parts.iter().map(|p| p.len()).sum();
        let mut out = Vec::with_capacity(8 + body_len);
        out.extend_from_slice(&u32_be((8 + body_len) as u32));
        out.extend_from_slice(kind);
        for p in parts {
            out.extend_from_slice(p);
        }
        out
    }

    fn make_fmp4(fragments: usize, samples_each: usize, ticks: u32, mdhd_v1: bool) -> Vec<u8> {
        let mdhd = if mdhd_v1 {
            box_bytes(
                b"mdhd",
                &[
                    &u32_be(0x0100_0000),
                    &0u64.to_be_bytes(),
                    &0u64.to_be_bytes(),
                    &u32_be(48_000),
                    &0u64.to_be_bytes(),
                    &u32_be(0),
                ],
            )
        } else {
            box_bytes(
                b"mdhd",
                &[
                    &u32_be(0),
                    &u32_be(0),
                    &u32_be(0),
                    &u32_be(48_000),
                    &u32_be(0),
                    &u32_be(0),
                ],
            )
        };
        let tkhd = box_bytes(
            b"tkhd",
            &[
                &u32_be(0),
                &u32_be(0),
                &u32_be(0),
                &u32_be(1),
                &u32_be(0),
                &u32_be(0),
            ],
        );
        let mdia = box_bytes(b"mdia", &[&mdhd]);
        let trak = box_bytes(b"trak", &[&tkhd, &mdia]);
        let trex = box_bytes(
            b"trex",
            &[
                &u32_be(0),
                &u32_be(1),
                &u32_be(1),
                &u32_be(0),
                &u32_be(0),
                &u32_be(0),
            ],
        );
        let mvex = box_bytes(b"mvex", &[&trex]);
        let moov = box_bytes(b"moov", &[&trak, &mvex]);
        let mut out = box_bytes(b"ftyp", &[b"iso6", &u32_be(0)]);
        out.extend_from_slice(&moov);
        for n in 0..fragments {
            let tfhd = box_bytes(b"tfhd", &[&u32_be(0x20000), &u32_be(1)]);
            let tfdt = box_bytes(
                b"tfdt",
                &[&u32_be(0), &u32_be((n * samples_each) as u32 * ticks)],
            );
            let mut sbuf = Vec::new();
            for _ in 0..samples_each {
                sbuf.extend_from_slice(&u32_be(ticks));
                sbuf.extend_from_slice(&u32_be(10));
            }
            let trun = box_bytes(
                b"trun",
                &[&u32_be(0x300), &u32_be(samples_each as u32), &sbuf],
            );
            let traf = box_bytes(b"traf", &[&tfhd, &tfdt, &trun]);
            out.extend_from_slice(&box_bytes(b"moof", &[&traf]));
            out.extend_from_slice(&box_bytes(b"mdat", &[&vec![0u8; samples_each * 10]]));
        }
        out
    }

    #[test]
    fn builds_sidx_for_v0_and_v1_and_skips_indexed_or_invalid() {
        for v1 in [false, true] {
            let input = make_fmp4(3, 4, 1536, v1);
            let res = build_sidx(&input).unwrap();
            assert_eq!(res[0], 1);
            let insert_at = read_u32(&res, 1).unwrap() as usize;
            let sidx = &res[5..];
            assert_eq!(sidx.len(), 40 + 12 * 3);
            assert_eq!(&sidx[4..8], b"sidx");
            assert_eq!(sidx[8], 1);
            assert_eq!(read_u32(sidx, 12), Some(1));
            assert_eq!(read_u32(sidx, 16), Some(48_000));
            assert_eq!(read_u16_be(sidx, 38), 3);
            assert_eq!(insert_at, 16 + boxes(&input, 0, input.len())[1].size);
        }

        // Already indexed -> None (returns [0] via JNI).
        let mut with_sidx = make_fmp4(1, 2, 1024, false);
        with_sidx.extend_from_slice(&box_bytes(b"sidx", &[&[0u8; 8]]));
        assert!(build_sidx(&with_sidx).is_none());

        // Progressive file without mvex/moof -> None.
        let mut progressive = box_bytes(b"ftyp", &[b"iso6", &u32_be(0)]);
        progressive.extend_from_slice(&box_bytes(b"moov", &[&box_bytes(b"trak", &[])]));
        assert!(build_sidx(&progressive).is_none());

        // Empty / truncated input -> None.
        assert!(build_sidx(&[]).is_none());
        assert!(build_sidx(&[0, 0, 0, 12, b'f', b't', b'y']).is_none());
    }

    #[test]
    fn rejects_over_65535_fragments() {
        // Minimal valid moov + 65536 empty moof boxes hits the 16-bit guard before sample parsing.
        let mdhd = box_bytes(
            b"mdhd",
            &[
                &u32_be(0),
                &u32_be(0),
                &u32_be(0),
                &u32_be(48_000),
                &u32_be(0),
                &u32_be(0),
            ],
        );
        let tkhd = box_bytes(
            b"tkhd",
            &[
                &u32_be(0),
                &u32_be(0),
                &u32_be(0),
                &u32_be(1),
                &u32_be(0),
                &u32_be(0),
            ],
        );
        let trak = box_bytes(b"trak", &[&tkhd, &box_bytes(b"mdia", &[&mdhd])]);
        let moov = box_bytes(b"moov", &[&trak, &box_bytes(b"mvex", &[])]);
        let mut big = moov;
        let moof = box_bytes(b"moof", &[]);
        for _ in 0..=0xFFFF {
            big.extend_from_slice(&moof);
        }
        assert!(build_sidx(&big).is_none());
    }

    fn read_u16_be(bytes: &[u8], off: usize) -> u16 {
        u16::from_be_bytes([bytes[off], bytes[off + 1]])
    }
}
