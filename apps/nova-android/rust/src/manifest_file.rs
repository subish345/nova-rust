//! Pure helpers extracted from `ManifestFile`: HLS playlist parsing, FLAC-in-MP4
//! init/fragment box extraction, STREAMINFO rewrite, and M4A box filtering.
//! HTTP fetching and temp-file streaming stay in Kotlin.
use crate::flac_tagger::{read_jbytes, write_jbytes};
use crate::lyrics::blank;
use crate::mp4_boxes::{boxes, child, read_u32, samples, BoxRef};
use jni::objects::{JByteArray, JCharArray, JObject};
use jni::sys::{jbyteArray, jint, jlong};
use jni::JNIEnv;

const HLS_ERR_INVALID: u8 = 1;
const HLS_ERR_ENCRYPTED: u8 = 2;
const HLS_ERR_NO_INIT: u8 = 3;
const HLS_ERR_NO_FRAGMENTS: u8 = 4;

const FLAC_ERR_NOT_MP4_INIT: u8 = 1;
const FLAC_ERR_NO_TRACK_HEADER: u8 = 2;
const FLAC_ERR_NO_MEDIA_HEADER: u8 = 3;
const FLAC_ERR_NO_STSD: u8 = 4;
const FLAC_ERR_NOT_FLAC: u8 = 5;
const FLAC_ERR_NO_DFLA: u8 = 6;
const FLAC_ERR_NO_STREAMINFO: u8 = 7;

const FINAL_ERR_NO_AUDIO: u8 = 1;
const FINAL_ERR_NO_STREAMINFO: u8 = 2;

fn find_u16_seq(haystack: &[u16], needle: &[u16], start: usize) -> Option<usize> {
    if needle.is_empty() || start > haystack.len() || haystack.len() - start < needle.len() {
        return None;
    }
    let last = haystack.len() - needle.len();
    (start..=last).find(|&i| &haystack[i..i + needle.len()] == needle)
}

fn contains_ascii(haystack: &[u16], ascii: &[u8]) -> bool {
    if haystack.len() < ascii.len() {
        return false;
    }
    let last = haystack.len() - ascii.len();
    (0..=last).any(|i| {
        haystack[i..i + ascii.len()]
            .iter()
            .zip(ascii)
            .all(|(&u, &b)| u == u16::from(b))
    })
}

fn starts_with_ascii(haystack: &[u16], ascii: &[u8]) -> bool {
    haystack.len() >= ascii.len()
        && haystack[..ascii.len()]
            .iter()
            .zip(ascii)
            .all(|(&u, &b)| u == u16::from(b))
}

fn trim_u16(slice: &[u16]) -> &[u16] {
    let start = slice.iter().position(|u| !blank(u)).unwrap_or(slice.len());
    let end = slice
        .iter()
        .rposition(|u| !blank(u))
        .map_or(start, |i| i + 1);
    &slice[start..end]
}

/// Matches `#EXT-X-MAP:.*URI="([^"]+)"` with default JVM regex flags (`.` excludes
/// `\r`, `\n`, `\u0085`, `\u2028`, `\u2029`). Because `.*` is greedy, the last
/// `URI="<nonempty>"` after the first `#EXT-X-MAP:` on the same line wins.
fn find_hls_init_uri(units: &[u16]) -> Option<String> {
    let map_tag: Vec<u16> = "#EXT-X-MAP:".encode_utf16().collect();
    let uri_attr: Vec<u16> = "URI=\"".encode_utf16().collect();
    let mut start = 0usize;
    while start <= units.len() {
        let mut end = start;
        while end < units.len() && !matches!(units[end], 10 | 13 | 0x0085 | 0x2028 | 0x2029) {
            end += 1;
        }
        let line = &units[start..end];
        if let Some(tag_at) = find_u16_seq(line, &map_tag, 0) {
            let after_tag = tag_at + map_tag.len();
            let mut search = after_tag;
            let mut last_match: Option<&[u16]> = None;
            while let Some(u_at) = find_u16_seq(line, &uri_attr, search) {
                let val_start = u_at + uri_attr.len();
                if let Some(q_rel) = line[val_start..].iter().position(|&u| u == u16::from(b'"')) {
                    if q_rel > 0 {
                        last_match = Some(&line[val_start..val_start + q_rel]);
                    }
                }
                search = u_at + 1;
            }
            if let Some(found) = last_match {
                return String::from_utf16(found).ok();
            }
        }
        if end == units.len() {
            break;
        }
        start = end + 1;
    }
    None
}

fn parse_hls(units: &[u16]) -> Option<Vec<u8>> {
    if !starts_with_ascii(units, b"#EXTM3U") {
        return Some(vec![0u8, HLS_ERR_INVALID]);
    }
    if contains_ascii(units, b"#EXT-X-KEY:") && !contains_ascii(units, b"METHOD=NONE") {
        return Some(vec![0u8, HLS_ERR_ENCRYPTED]);
    }
    let Some(init) = find_hls_init_uri(units) else {
        return Some(vec![0u8, HLS_ERR_NO_INIT]);
    };

    // Match Kotlin `lineSequence()`: splits on `\r\n`, `\n`, or `\r`.
    let mut media = Vec::new();
    let mut i = 0usize;
    let mut line_start = 0usize;
    while i <= units.len() {
        let at_end = i == units.len();
        let is_nl = !at_end && matches!(units[i], 10 | 13);
        if at_end || is_nl {
            let trimmed = trim_u16(&units[line_start..i]);
            if !trimmed.is_empty() && trimmed[0] != u16::from(b'#') {
                let s = String::from_utf16(trimmed).ok()?;
                media.try_reserve(1).ok()?;
                media.push(s);
            }
            if at_end {
                break;
            }
            if units[i] == 13 && units.get(i + 1) == Some(&10) {
                i += 2;
            } else {
                i += 1;
            }
            line_start = i;
        } else {
            i += 1;
        }
    }
    if media.is_empty() {
        return Some(vec![0u8, HLS_ERR_NO_FRAGMENTS]);
    }

    let mut total = 1usize
        .checked_add(4)?
        .checked_add(init.len())?
        .checked_add(4)?;
    for item in &media {
        total = total.checked_add(4)?.checked_add(item.len())?;
    }
    let init_len_u32 = u32::try_from(init.len()).ok()?;
    let media_cnt_u32 = u32::try_from(media.len()).ok()?;
    let mut out = Vec::new();
    out.try_reserve_exact(total).ok()?;
    out.push(1);
    out.extend_from_slice(&init_len_u32.to_be_bytes());
    out.extend_from_slice(init.as_bytes());
    out.extend_from_slice(&media_cnt_u32.to_be_bytes());
    for item in media {
        let len_u32 = u32::try_from(item.len()).ok()?;
        out.extend_from_slice(&len_u32.to_be_bytes());
        out.extend_from_slice(item.as_bytes());
    }
    Some(out)
}

fn find_path(bytes: &[u8], path: &[[u8; 4]]) -> Option<BoxRef> {
    let first = path.first()?;
    let mut cur = boxes(bytes, 0, bytes.len())
        .into_iter()
        .find(|b| b.kind == *first)?;
    for kind in &path[1..] {
        cur = child(bytes, cur, *kind)?;
    }
    Some(cur)
}

fn parse_metadata_blocks(payload: &[u8]) -> Option<Vec<(u8, &[u8])>> {
    let mut out = Vec::new();
    let mut p = 0usize;
    while p < payload.len() && payload.len() - p >= 4 {
        let kind = payload[p] & 0x7F;
        let len = (usize::from(payload[p + 1]) << 16)
            | (usize::from(payload[p + 2]) << 8)
            | usize::from(payload[p + 3]);
        let body_start = p + 4;
        let Some(body_end) = body_start.checked_add(len) else {
            break;
        };
        if body_end > payload.len() {
            break;
        }
        out.try_reserve(1).ok()?;
        out.push((kind, &payload[body_start..body_end]));
        let last = payload[p] & 0x80 != 0;
        p = body_end;
        if last {
            break;
        }
    }
    if !matches!(out.first(), Some(&(0, body)) if body.len() == 34) {
        return None;
    }
    Some(out)
}

fn parse_flac_init(init: &[u8]) -> Option<Vec<u8>> {
    let Some(trak) = find_path(init, &[*b"moov", *b"trak"]) else {
        return Some(vec![0u8, FLAC_ERR_NOT_MP4_INIT]);
    };
    let Some(tkhd) = child(init, trak, *b"tkhd") else {
        return Some(vec![0u8, FLAC_ERR_NO_TRACK_HEADER]);
    };
    let tkhd_ver = *init.get(tkhd.content())? as i8;
    let track_id = read_u32(
        init,
        tkhd.content()
            .checked_add(if tkhd_ver == 1 { 20 } else { 12 })?,
    )?;
    let Some(mdhd) = find_path(init, &[*b"moov", *b"trak", *b"mdia", *b"mdhd"]) else {
        return Some(vec![0u8, FLAC_ERR_NO_MEDIA_HEADER]);
    };
    let mdhd_ver = *init.get(mdhd.content())? as i8;
    let timescale = read_u32(
        init,
        mdhd.content()
            .checked_add(if mdhd_ver == 1 { 20 } else { 12 })?,
    )?;
    let Some(stsd) = find_path(
        init,
        &[*b"moov", *b"trak", *b"mdia", *b"minf", *b"stbl", *b"stsd"],
    ) else {
        return Some(vec![0u8, FLAC_ERR_NO_STSD]);
    };
    let entry_start = stsd.content().checked_add(8)?;
    let entry = boxes(init, entry_start, stsd.end()).into_iter().next();
    match entry {
        Some(e) if e.kind == *b"fLaC" => {
            let dfla_search_start = e.content().checked_add(28)?;
            let Some(dfla) = boxes(init, dfla_search_start, e.end())
                .into_iter()
                .find(|b| b.kind == *b"dfLa")
            else {
                return Some(vec![0u8, FLAC_ERR_NO_DFLA]);
            };
            let payload_start = dfla.content().checked_add(4)?;
            let payload = init.get(payload_start..dfla.end())?;
            let Some(blocks) = parse_metadata_blocks(payload) else {
                return Some(vec![0u8, FLAC_ERR_NO_STREAMINFO]);
            };
            let trex = find_path(init, &[*b"moov", *b"mvex", *b"trex"]);
            let (trex_dur, trex_size) = if let Some(t) = trex {
                (
                    read_u32(init, t.content().checked_add(12)?)?,
                    read_u32(init, t.content().checked_add(16)?)?,
                )
            } else {
                (0, 0)
            };

            let mut total = 1usize + 4 + 4 + 4 + 4 + 4;
            for &(_, body) in &blocks {
                total = total.checked_add(5)?.checked_add(body.len())?;
            }
            let blk_cnt = u32::try_from(blocks.len()).ok()?;
            let mut out = Vec::new();
            out.try_reserve_exact(total).ok()?;
            out.push(1);
            out.extend_from_slice(&track_id.to_be_bytes());
            out.extend_from_slice(&timescale.to_be_bytes());
            out.extend_from_slice(&trex_dur.to_be_bytes());
            out.extend_from_slice(&trex_size.to_be_bytes());
            out.extend_from_slice(&blk_cnt.to_be_bytes());
            for (kind, body) in blocks {
                let len_u32 = u32::try_from(body.len()).ok()?;
                out.push(kind);
                out.extend_from_slice(&len_u32.to_be_bytes());
                out.extend_from_slice(body);
            }
            Some(out)
        }
        Some(e) => {
            let mut out = Vec::with_capacity(7);
            out.extend_from_slice(&[0u8, FLAC_ERR_NOT_FLAC, 1]);
            out.extend_from_slice(&e.kind);
            Some(out)
        }
        None => Some(vec![0u8, FLAC_ERR_NOT_FLAC, 0]),
    }
}

fn flac_segment_samples(
    segment: &[u8],
    track_id: u32,
    trex_dur: u32,
    trex_size: u32,
) -> Option<Vec<u8>> {
    let mut ticks = 0i64;
    let mut ranges: Vec<(u32, u32)> = Vec::new();
    for moof in boxes(segment, 0, segment.len()) {
        if moof.kind != *b"moof" {
            continue;
        }
        let Some(found) = samples(segment, moof, track_id, trex_dur, trex_size) else {
            return Some(vec![0u8]);
        };
        for s in found {
            let off_u32 = u32::try_from(s.offset).ok()?;
            let size_u32 = u32::try_from(s.size).ok()?;
            ranges.try_reserve(1).ok()?;
            ranges.push((off_u32, size_u32));
            ticks = ticks.wrapping_add(i64::from(s.duration));
        }
    }
    let count_u32 = u32::try_from(ranges.len()).ok()?;
    let total = 1usize
        .checked_add(8)?
        .checked_add(4)?
        .checked_add(ranges.len().checked_mul(8)?)?;
    let mut out = Vec::new();
    out.try_reserve_exact(total).ok()?;
    out.push(1);
    out.extend_from_slice(&ticks.to_be_bytes());
    out.extend_from_slice(&count_u32.to_be_bytes());
    for (off, sz) in ranges {
        out.extend_from_slice(&off.to_be_bytes());
        out.extend_from_slice(&sz.to_be_bytes());
    }
    Some(out)
}

fn flac_finalize_header(blocks_raw: &[u8], timescale: u32, ticks: i64) -> Option<Vec<u8>> {
    if ticks <= 0 {
        return Some(vec![0u8, FINAL_ERR_NO_AUDIO]);
    }
    let count = usize::try_from(read_u32(blocks_raw, 0)?).ok()?;
    let mut p = 4usize;
    let mut blocks: Vec<(u8, Vec<u8>)> = Vec::new();
    blocks.try_reserve_exact(count).ok()?;
    for _ in 0..count {
        let kind = *blocks_raw.get(p)?;
        p = p.checked_add(1)?;
        let len = usize::try_from(read_u32(blocks_raw, p)?).ok()?;
        p = p.checked_add(4)?;
        let end = p.checked_add(len)?;
        let body = blocks_raw.get(p..end)?;
        let mut owned = Vec::new();
        owned.try_reserve_exact(body.len()).ok()?;
        owned.extend_from_slice(body);
        blocks.push((kind, owned));
        p = end;
    }
    if p != blocks_raw.len() {
        return None;
    }
    if !matches!(blocks.first(), Some((0, body)) if body.len() == 34) {
        return Some(vec![0u8, FINAL_ERR_NO_STREAMINFO]);
    }

    let info = &mut blocks[0].1;
    let rate =
        (i64::from(info[10]) << 12) | (i64::from(info[11]) << 4) | (i64::from(info[12]) >> 4);
    let timescale_i64 = i64::from(timescale);
    let total_samples = if timescale_i64 > 0 && rate > 0 {
        ticks.wrapping_mul(rate).checked_div(timescale_i64)?
    } else {
        ticks
    };
    info[13] = (info[13] & 0xF0) | (((total_samples >> 32) & 0x0F) as u8);
    info[14] = ((total_samples >> 24) & 0xFF) as u8;
    info[15] = ((total_samples >> 16) & 0xFF) as u8;
    info[16] = ((total_samples >> 8) & 0xFF) as u8;
    info[17] = (total_samples & 0xFF) as u8;

    let mut total = 1usize + 4;
    for (_, body) in &blocks {
        total = total.checked_add(4)?.checked_add(body.len())?;
    }
    let mut out = Vec::new();
    out.try_reserve_exact(total).ok()?;
    out.push(1);
    out.extend_from_slice(b"fLaC");
    let last_idx = blocks.len() - 1;
    for (i, (kind, body)) in blocks.iter().enumerate() {
        let last = if i == last_idx { 0x80 } else { 0 };
        out.push(last | (kind & 0x7F));
        out.push(((body.len() >> 16) & 0xFF) as u8);
        out.push(((body.len() >> 8) & 0xFF) as u8);
        out.push((body.len() & 0xFF) as u8);
        out.extend_from_slice(body);
    }
    Some(out)
}

fn m4a_segment_ranges(segment: &[u8]) -> Option<Vec<u8>> {
    let mut ranges: Vec<(u32, u32)> = Vec::new();
    for b in boxes(segment, 0, segment.len()) {
        if b.kind == *b"styp" || b.kind == *b"sidx" {
            continue;
        }
        let off_u32 = u32::try_from(b.offset).ok()?;
        let size_u32 = u32::try_from(b.size).ok()?;
        ranges.try_reserve(1).ok()?;
        ranges.push((off_u32, size_u32));
    }
    let count_u32 = u32::try_from(ranges.len()).ok()?;
    let total = 1usize
        .checked_add(4)?
        .checked_add(ranges.len().checked_mul(8)?)?;
    let mut out = Vec::new();
    out.try_reserve_exact(total).ok()?;
    out.push(1);
    out.extend_from_slice(&count_u32.to_be_bytes());
    for (off, sz) in ranges {
        out.extend_from_slice(&off.to_be_bytes());
        out.extend_from_slice(&sz.to_be_bytes());
    }
    Some(out)
}

fn read_jchars(env: &JNIEnv, array: &JCharArray) -> Option<Vec<u16>> {
    let len = usize::try_from(env.get_array_length(array).ok()?).ok()?;
    let mut out = Vec::new();
    out.try_reserve_exact(len).ok()?;
    let mut chunk = [0u16; 4096];
    let mut offset = 0usize;
    while offset < len {
        let take = (len - offset).min(chunk.len());
        let start = i32::try_from(offset).ok()?;
        env.get_char_array_region(array, start, &mut chunk[..take])
            .ok()?;
        out.extend_from_slice(&chunk[..take]);
        offset += take;
    }
    Some(out)
}

fn finish_jni(env: &JNIEnv, run: std::thread::Result<Option<jbyteArray>>) -> jbyteArray {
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

#[no_mangle]
pub extern "system" fn Java_com_music_nova_download_ManifestFileRust_nativeHlsSegments(
    env: JNIEnv,
    _: JObject,
    playlist: JCharArray,
) -> jbyteArray {
    let run = std::panic::catch_unwind(|| -> Option<jbyteArray> {
        let units = read_jchars(&env, &playlist)?;
        let out_bytes = parse_hls(&units)?;
        write_jbytes(&env, &out_bytes)
    });
    finish_jni(&env, run)
}

#[no_mangle]
pub extern "system" fn Java_com_music_nova_download_ManifestFileRust_nativeFlacInit(
    env: JNIEnv,
    _: JObject,
    init: JByteArray,
) -> jbyteArray {
    let run = std::panic::catch_unwind(|| -> Option<jbyteArray> {
        let bytes = read_jbytes(&env, &init)?;
        let out_bytes = parse_flac_init(&bytes)?;
        write_jbytes(&env, &out_bytes)
    });
    finish_jni(&env, run)
}

#[no_mangle]
pub extern "system" fn Java_com_music_nova_download_ManifestFileRust_nativeFlacSegmentSamples(
    env: JNIEnv,
    _: JObject,
    segment: JByteArray,
    track_id: jint,
    trex_dur: jint,
    trex_size: jint,
) -> jbyteArray {
    let run = std::panic::catch_unwind(|| -> Option<jbyteArray> {
        let bytes = read_jbytes(&env, &segment)?;
        let out_bytes =
            flac_segment_samples(&bytes, track_id as u32, trex_dur as u32, trex_size as u32)?;
        write_jbytes(&env, &out_bytes)
    });
    finish_jni(&env, run)
}

#[no_mangle]
pub extern "system" fn Java_com_music_nova_download_ManifestFileRust_nativeFlacFinalizeHeader(
    env: JNIEnv,
    _: JObject,
    blocks: JByteArray,
    timescale: jint,
    ticks: jlong,
) -> jbyteArray {
    let run = std::panic::catch_unwind(|| -> Option<jbyteArray> {
        let bytes = read_jbytes(&env, &blocks)?;
        let out_bytes = flac_finalize_header(&bytes, timescale as u32, ticks)?;
        write_jbytes(&env, &out_bytes)
    });
    finish_jni(&env, run)
}

#[no_mangle]
pub extern "system" fn Java_com_music_nova_download_ManifestFileRust_nativeM4aSegmentRanges(
    env: JNIEnv,
    _: JObject,
    segment: JByteArray,
) -> jbyteArray {
    let run = std::panic::catch_unwind(|| -> Option<jbyteArray> {
        let bytes = read_jbytes(&env, &segment)?;
        let out_bytes = m4a_segment_ranges(&bytes)?;
        write_jbytes(&env, &out_bytes)
    });
    finish_jni(&env, run)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_box(kind: &[u8; 4], parts: &[&[u8]]) -> Vec<u8> {
        let body_len: usize = parts.iter().map(|p| p.len()).sum();
        let mut out = Vec::with_capacity(8 + body_len);
        out.extend_from_slice(&((8 + body_len) as u32).to_be_bytes());
        out.extend_from_slice(kind);
        for p in parts {
            out.extend_from_slice(p);
        }
        out
    }

    #[test]
    fn hls_errors_and_greedy_map_uri() {
        let u = |s: &str| s.encode_utf16().collect::<Vec<_>>();
        assert_eq!(parse_hls(&u("nope")), Some(vec![0, HLS_ERR_INVALID]));
        assert_eq!(
            parse_hls(&u("#EXTM3U\n#EXT-X-KEY:METHOD=AES-128\nseg.m4s")),
            Some(vec![0, HLS_ERR_ENCRYPTED])
        );
        assert_eq!(
            parse_hls(&u("#EXTM3U\nseg.m4s")),
            Some(vec![0, HLS_ERR_NO_INIT])
        );
        assert_eq!(
            parse_hls(&u("#EXTM3U\n#EXT-X-MAP:URI=\"init.mp4\"\n  \u{00a0}  ")),
            Some(vec![0, HLS_ERR_NO_FRAGMENTS])
        );
        let ok = parse_hls(&u(
            "#EXTM3U\r\n#EXT-X-KEY:METHOD=NONE\r\n#EXT-X-MAP:URI=\"a.mp4\",URI=\"init.mp4\"\r\nseg1.m4s\rseg2.m4s\n",
        ))
        .unwrap();
        assert_eq!(ok[0], 1);
        let init_len = read_u32(&ok, 1).unwrap() as usize;
        assert_eq!(&ok[5..5 + init_len], b"init.mp4");
        assert_eq!(read_u32(&ok, 5 + init_len), Some(2));
    }

    #[test]
    fn flac_init_errors_and_finalize_streaminfo() {
        let mut info = [0u8; 34];
        // 44100 Hz = 0x0AC44, channels=2 (1), bps=16 (15)
        info[10] = 0x0A;
        info[11] = 0xC4;
        info[12] = 0x42;
        info[13] = 0xF0;
        let dfla_bad = mk_box(
            b"dfLa",
            &[&0u32.to_be_bytes(), &[0x80, 0, 0, 10], &[0u8; 10]],
        );
        let se_bad = mk_box(b"fLaC", &[&[0u8; 28], &dfla_bad]);
        let stsd_bad = mk_box(
            b"stsd",
            &[&0u32.to_be_bytes(), &1u32.to_be_bytes(), &se_bad],
        );
        let mdhd = mk_box(b"mdhd", &[&[0u8; 12], &44_100u32.to_be_bytes(), &[0u8; 8]]);
        let tkhd = mk_box(b"tkhd", &[&[0u8; 12], &1u32.to_be_bytes(), &[0u8; 8]]);
        let trak = mk_box(
            b"trak",
            &[
                &tkhd,
                &mk_box(
                    b"mdia",
                    &[&mdhd, &mk_box(b"minf", &[&mk_box(b"stbl", &[&stsd_bad])])],
                ),
            ],
        );
        let init_bad = mk_box(b"moov", &[&trak]);
        assert_eq!(
            parse_flac_init(&init_bad),
            Some(vec![0, FLAC_ERR_NO_STREAMINFO])
        );

        let dfla_ok = mk_box(b"dfLa", &[&0u32.to_be_bytes(), &[0x80, 0, 0, 34], &info]);
        let se_ok = mk_box(b"fLaC", &[&[0u8; 28], &dfla_ok]);
        let stsd_ok = mk_box(b"stsd", &[&0u32.to_be_bytes(), &1u32.to_be_bytes(), &se_ok]);
        let trak_ok = mk_box(
            b"trak",
            &[
                &tkhd,
                &mk_box(
                    b"mdia",
                    &[&mdhd, &mk_box(b"minf", &[&mk_box(b"stbl", &[&stsd_ok])])],
                ),
            ],
        );
        let parsed = parse_flac_init(&mk_box(b"moov", &[&trak_ok])).unwrap();
        assert_eq!(parsed[0], 1);
        let blocks = &parsed[17..];
        let finalized = flac_finalize_header(blocks, 44_100, 24_576).unwrap();
        assert_eq!(finalized[0], 1);
        assert_eq!(&finalized[1..5], b"fLaC");
        assert_eq!(finalized[5], 0x80);
        let out_info = &finalized[9..43];
        assert_eq!(out_info[13] & 0xF0, 0xF0);
        let total =
            ((u64::from(out_info[13] & 0x0F)) << 32) | u64::from(read_u32(out_info, 14).unwrap());
        assert_eq!(total, 24_576);
        assert_eq!(
            flac_finalize_header(blocks, 44_100, 0),
            Some(vec![0, FINAL_ERR_NO_AUDIO])
        );

        // Non-FLAC sample entry returns exact FourCC.
        let se_aac = mk_box(b"mp4a", &[&[0u8; 28]]);
        let stsd_aac = mk_box(
            b"stsd",
            &[&0u32.to_be_bytes(), &1u32.to_be_bytes(), &se_aac],
        );
        let trak_aac = mk_box(
            b"trak",
            &[
                &tkhd,
                &mk_box(
                    b"mdia",
                    &[&mdhd, &mk_box(b"minf", &[&mk_box(b"stbl", &[&stsd_aac])])],
                ),
            ],
        );
        assert_eq!(
            parse_flac_init(&mk_box(b"moov", &[&trak_aac])),
            Some(vec![0, FLAC_ERR_NOT_FLAC, 1, b'm', b'p', b'4', b'a'])
        );
    }

    #[test]
    fn m4a_segment_ranges_drops_styp_and_sidx_only() {
        let mut seg = mk_box(b"styp", &[b"msdh"]);
        seg.extend_from_slice(&mk_box(b"sidx", &[&[0u8; 8]]));
        let moof_off = seg.len();
        let moof = mk_box(b"moof", &[&[1, 2, 3, 4]]);
        seg.extend_from_slice(&moof);
        let mdat_off = seg.len();
        let mdat = mk_box(b"mdat", &[&[5, 6, 7, 8]]);
        seg.extend_from_slice(&mdat);
        let res = m4a_segment_ranges(&seg).unwrap();
        assert_eq!(res[0], 1);
        assert_eq!(read_u32(&res, 1), Some(2));
        assert_eq!(read_u32(&res, 5), Some(moof_off as u32));
        assert_eq!(read_u32(&res, 9), Some(moof.len() as u32));
        assert_eq!(read_u32(&res, 13), Some(mdat_off as u32));
        assert_eq!(read_u32(&res, 17), Some(mdat.len() as u32));
    }
}
