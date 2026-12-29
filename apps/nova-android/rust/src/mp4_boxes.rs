//! Bounds-checked ISO BMFF box walker shared by MP4 container modules.
//! Box types are raw 4-byte FourCCs (ISO-8859-1 bytes), avoiding string allocations.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct BoxRef {
    pub offset: usize,
    pub header_len: usize,
    pub size: usize,
    pub raw_size32: u32,
    pub kind: [u8; 4],
}

impl BoxRef {
    pub fn content(self) -> usize {
        self.offset + self.header_len
    }

    pub fn end(self) -> usize {
        self.offset + self.size
    }
}

pub(crate) fn read_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    let slice = bytes.get(offset..offset.checked_add(4)?)?;
    Some(u32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

pub(crate) fn read_u64(bytes: &[u8], offset: usize) -> Option<u64> {
    let slice = bytes.get(offset..offset.checked_add(8)?)?;
    Some(u64::from_be_bytes([
        slice[0], slice[1], slice[2], slice[3], slice[4], slice[5], slice[6], slice[7],
    ]))
}

pub(crate) fn write_u32(bytes: &mut [u8], offset: usize, value: u32) -> Option<()> {
    let slice = bytes.get_mut(offset..offset.checked_add(4)?)?;
    slice.copy_from_slice(&value.to_be_bytes());
    Some(())
}

pub(crate) fn write_u64(bytes: &mut [u8], offset: usize, value: u64) -> Option<()> {
    let slice = bytes.get_mut(offset..offset.checked_add(8)?)?;
    slice.copy_from_slice(&value.to_be_bytes());
    Some(())
}

/// Walks sibling boxes in `bytes[start..end]`. Any malformed or truncated box
/// terminates the walk cleanly without panicking, matching `Mp4Boxes.boxes`.
pub(crate) fn boxes(bytes: &[u8], start: usize, end: usize) -> Vec<BoxRef> {
    let mut out = Vec::new();
    let limit = end.min(bytes.len());
    let mut pos = start;
    while pos < limit && limit - pos >= 8 {
        let Some(size_u32) = read_u32(bytes, pos) else {
            break;
        };
        let mut size_u64 = u64::from(size_u32);
        let mut header_len = 8usize;
        if size_u64 == 1 {
            if limit - pos < 16 {
                break;
            }
            let Some(ext) = read_u64(bytes, pos + 8) else {
                break;
            };
            // Match Kotlin's signed Long `readU64`: high-bit sizes read negative
            // and fail `size < header`.
            if ext > i64::MAX as u64 {
                break;
            }
            size_u64 = ext;
            header_len = 16;
        } else if size_u64 == 0 {
            size_u64 = (limit - pos) as u64;
        }
        if size_u64 < header_len as u64 {
            break;
        }
        let Ok(size) = usize::try_from(size_u64) else {
            break;
        };
        let Some(box_end) = pos.checked_add(size) else {
            break;
        };
        if box_end > limit {
            break;
        }
        let Some(kind_slice) = bytes.get(pos + 4..pos + 8) else {
            break;
        };
        out.push(BoxRef {
            offset: pos,
            header_len,
            size,
            raw_size32: size_u32,
            kind: [kind_slice[0], kind_slice[1], kind_slice[2], kind_slice[3]],
        });
        pos = box_end;
    }
    out
}

pub(crate) fn child(bytes: &[u8], parent: BoxRef, kind: [u8; 4]) -> Option<BoxRef> {
    boxes(bytes, parent.content(), parent.end())
        .into_iter()
        .find(|b| b.kind == kind)
}

/// 24-bit flags field of an ISO BMFF FullBox.
pub(crate) fn flags(bytes: &[u8], b: BoxRef) -> Option<u32> {
    Some(read_u32(bytes, b.content())? & 0x00FF_FFFF)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Sample {
    pub offset: usize,
    pub size: usize,
    pub duration: u32,
}

/// Extracts one track's sample durations inside a `moof`. Rejects
/// `base_data_offset` (tfhd flag 0x1) and out-of-bounds reads, matching
/// `Mp4Boxes.samples`.
pub(crate) fn samples(
    bytes: &[u8],
    moof: BoxRef,
    track_id: u32,
    trex_duration: u32,
    trex_size: u32,
) -> Option<Vec<Sample>> {
    let mut out = Vec::new();
    for traf in boxes(bytes, moof.content(), moof.end()) {
        if traf.kind != *b"traf" {
            continue;
        }
        let parts = boxes(bytes, traf.content(), traf.end());
        let Some(tfhd) = parts.iter().copied().find(|b| b.kind == *b"tfhd") else {
            continue;
        };
        if read_u32(bytes, tfhd.content().checked_add(4)?)? != track_id {
            continue;
        }
        let tf = flags(bytes, tfhd)?;
        if tf & 0x1 != 0 {
            return None;
        }
        let mut p = tfhd.content().checked_add(8)?;
        if tf & 0x2 != 0 {
            p = p.checked_add(4)?;
        }
        let default_duration = if tf & 0x8 != 0 {
            let v = read_u32(bytes, p)?;
            p = p.checked_add(4)?;
            v
        } else {
            trex_duration
        };
        let default_size = if tf & 0x10 != 0 {
            read_u32(bytes, p)?
        } else {
            trex_size
        };

        let mut cursor = i64::try_from(
            boxes(bytes, moof.end(), bytes.len())
                .into_iter()
                .find(|b| b.kind == *b"mdat")?
                .content(),
        )
        .ok()?;

        for trun in parts.iter().copied().filter(|b| b.kind == *b"trun") {
            let f = flags(bytes, trun)?;
            // Kotlin casts u32 to signed Int; negative values make `repeat(count)` do 0 iterations.
            let count = read_u32(bytes, trun.content().checked_add(4)?)? as i32;
            let mut q = trun.content().checked_add(8)?;
            if f & 0x1 != 0 {
                // Match Kotlin `moof.offset + readU32(bytes, q).toInt()`.
                let rel = read_u32(bytes, q)? as i32;
                cursor = i64::try_from(moof.offset)
                    .ok()?
                    .checked_add(i64::from(rel))?;
                q = q.checked_add(4)?;
            }
            if f & 0x4 != 0 {
                q = q.checked_add(4)?;
            }
            if count <= 0 {
                continue;
            }
            let count_usize = usize::try_from(count).ok()?;
            for _ in 0..count_usize {
                let duration = if f & 0x100 != 0 {
                    let v = read_u32(bytes, q)?;
                    q = q.checked_add(4)?;
                    v
                } else {
                    default_duration
                };
                let size = if f & 0x200 != 0 {
                    let v = read_u32(bytes, q)?;
                    q = q.checked_add(4)?;
                    v
                } else {
                    default_size
                };
                if f & 0x400 != 0 {
                    q = q.checked_add(4)?;
                }
                if f & 0x800 != 0 {
                    q = q.checked_add(4)?;
                }
                let size_i64 = i64::from(size);
                let end = cursor.checked_add(size_i64)?;
                if size == 0 || cursor < 0 || end > bytes.len() as i64 {
                    return None;
                }
                let sample_offset = usize::try_from(cursor).ok()?;
                let sample_size = usize::try_from(size).ok()?;
                out.try_reserve(1).ok()?;
                out.push(Sample {
                    offset: sample_offset,
                    size: sample_size,
                    duration,
                });
                cursor = end;
            }
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn box_bytes(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(8 + payload.len());
        out.extend_from_slice(&((8 + payload.len()) as u32).to_be_bytes());
        out.extend_from_slice(kind);
        out.extend_from_slice(payload);
        out
    }

    #[test]
    fn high_bit_u64_and_size_zero_and_truncated_boxes() {
        // Extended size with high bit set must terminate cleanly (matching signed Long).
        let mut bad = Vec::new();
        bad.extend_from_slice(&1u32.to_be_bytes());
        bad.extend_from_slice(b"free");
        bad.extend_from_slice(&0x8000_0000_0000_0020u64.to_be_bytes());
        bad.extend_from_slice(&[0u8; 32]);
        assert!(boxes(&bad, 0, bad.len()).is_empty());

        // Size == 0 spans to end of slice.
        let mut zero_size = Vec::new();
        zero_size.extend_from_slice(&0u32.to_be_bytes());
        zero_size.extend_from_slice(b"mdat");
        zero_size.extend_from_slice(&[1, 2, 3, 4]);
        let parsed = boxes(&zero_size, 0, zero_size.len());
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].size, 12);

        // Extended size with truncated header stops cleanly.
        let mut short_ext = Vec::new();
        short_ext.extend_from_slice(&1u32.to_be_bytes());
        short_ext.extend_from_slice(b"mdat");
        short_ext.extend_from_slice(&[0u8; 4]);
        assert!(boxes(&short_ext, 0, short_ext.len()).is_empty());

        // Valid box followed by truncated size stops cleanly.
        let mut combo = box_bytes(b"ftyp", b"iso6");
        combo.extend_from_slice(&100u32.to_be_bytes());
        combo.extend_from_slice(b"moov");
        let parsed = boxes(&combo, 0, combo.len());
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].kind, *b"ftyp");
    }
}
