//! File and progressive HTTPS decoding. Each deck gets a bounded supply of PCM
//! blocks and an independently cancellable worker, including during network I/O.
use super::Frame;
use opus_decoder::OpusDecoder;
use std::{
    fs::File,
    io::{self, Cursor, Read, Seek},
    num::NonZeroUsize,
    path::Path,
    sync::mpsc::{self, Receiver, SyncSender},
    thread,
    time::Duration,
};
use stream_download::{
    http::{reqwest::Client, HttpStream},
    storage::{
        adaptive::AdaptiveStorageProvider, memory::MemoryStorageProvider, temp::TempStorageProvider,
    },
    Settings, StreamDownload,
};
use symphonia::{
    core::{
        audio::SampleBuffer,
        codecs::{Decoder, CODEC_TYPE_OPUS},
        errors::Error,
        formats::{FormatOptions, Packet, SeekMode, SeekTo},
        io::{MediaSource, MediaSourceStream},
        probe::Hint,
    },
    default::{get_codecs, get_probe},
};
use tokio_util::sync::CancellationToken;
use url::Url;

const DEMOS: [&[u8]; 6] = [
    include_bytes!("../../../ui/public/demo/1.mp3"),
    include_bytes!("../../../ui/public/demo/2.mp3"),
    include_bytes!("../../../ui/public/demo/3.mp3"),
    include_bytes!("../../../ui/public/demo/4.mp3"),
    include_bytes!("../../../ui/public/demo/5.mp3"),
    include_bytes!("../../../ui/public/demo/6.mp3"),
];

type Storage = AdaptiveStorageProvider<MemoryStorageProvider, TempStorageProvider>;
struct Remote(StreamDownload<Storage>);
impl Read for Remote {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        self.0.read(out)
    }
}
impl Seek for Remote {
    fn seek(&mut self, at: io::SeekFrom) -> io::Result<u64> {
        self.0.seek(at)
    }
}
impl MediaSource for Remote {
    fn is_seekable(&self) -> bool {
        self.byte_len().is_some()
    }
    fn byte_len(&self) -> Option<u64> {
        self.0.content_length()
    }
}

async fn remote(src: &str, cancel: CancellationToken) -> Result<Remote, &'static str> {
    const MAX_FILE: u64 = 512 * 1024 * 1024;
    let prepared = crate::library::prepare_media(src, false)?;
    let url = Url::parse(&prepared.0).map_err(|_| "Invalid audio URL")?;
    if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() {
        return Err("Use a public HTTPS audio URL");
    }
    let mut builder = Client::builder();
    if let Some(headers) = prepared.1 {
        builder = builder
            .redirect(reqwest::redirect::Policy::none())
            .default_headers(headers);
    }
    let client = builder
        .https_only(true)
        .user_agent("NovaMusic/0.4.2 (https://github.com/subish345/nova-rust)")
        .connect_timeout(Duration::from_secs(8))
        .read_timeout(Duration::from_secs(15))
        .build()
        .map_err(|_| "Could not initialize streaming")?;
    let stream = HttpStream::new(client, url)
        .await
        .map_err(|_| "Could not open the audio stream")?;
    let storage = Storage::with_fixed_and_variable(
        MemoryStorageProvider,
        TempStorageProvider::default(),
        NonZeroUsize::new(4 * 1024 * 1024).unwrap(),
    );
    let settings = Settings::default()
        .cancellation_token(cancel)
        .prefetch_bytes(64 * 1024)
        .on_progress(|_, progress, token| {
            if progress.current_position > MAX_FILE {
                token.cancel();
            }
        });
    let reader = StreamDownload::from_stream(stream, storage, settings)
        .await
        .map_err(|_| "Could not buffer the audio stream")?;
    if reader.content_length().is_some_and(|n| n > MAX_FILE) {
        return Err("Remote file exceeds 512 MiB");
    }
    Ok(Remote(reader))
}

#[derive(Debug)]
pub(super) struct Block {
    pub decoder: Option<&'static str>,
    pub bitrate: Option<u64>,
    pub depth: Option<u32>,
    pub frames: Vec<Frame>,
    pub channels: usize,
    pub rate: u32,
    pub duration: Option<f64>,
}
type PacketResult = Result<Block, &'static str>;

pub(super) struct Feed {
    pub blocks: Receiver<PacketResult>,
    stop: CancellationToken,
}

impl Drop for Feed {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}

impl Feed {
    pub fn new(src: String, position: f64) -> Self {
        let (tx, blocks) = mpsc::sync_channel(32);
        let stop = CancellationToken::new();
        let cancel = stop.clone();
        let worker = tx.clone();
        if thread::Builder::new()
            .name("nova-decode".into())
            .spawn(move || {
                if let Err(e) = decode(&src, position, &worker, &cancel) {
                    let _ = worker.send(Err(e));
                }
            })
            .is_err()
        {
            let _ = tx.send(Err("Could not start audio decoder"));
        }
        Self { blocks, stop }
    }
}

fn decode(
    src: &str,
    position: f64,
    tx: &SyncSender<PacketResult>,
    cancel: &CancellationToken,
) -> Result<(), &'static str> {
    // Keep the network reactor alive until the whole decoder has dropped.
    let runtime;
    let source: Box<dyn MediaSource> = if let Some(n) = DEMOS
        .iter()
        .enumerate()
        .find_map(|(i, bytes)| (src == format!("demo/{}.mp3", i + 1)).then_some(*bytes))
    {
        Box::new(Cursor::new(n))
    } else if Path::new(src).is_absolute() {
        let file = File::open(src).map_err(|_| "Audio file is missing or no longer readable")?;
        if !file.metadata().is_ok_and(|m| m.is_file()) {
            return Err("Invalid audio file");
        }
        Box::new(file)
    } else {
        runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .worker_threads(1)
            .build()
            .map_err(|_| "Could not initialize streaming")?;
        let reader = runtime.block_on(async {
            tokio::select! {
                _ = cancel.cancelled() => Err("Stream closed"),
                result = remote(src, cancel.clone()) => result,
            }
        })?;
        Box::new(reader)
    };
    let mut hint = Hint::new();
    if let Some(ext) = Path::new(src.split('?').next().unwrap_or(""))
        .extension()
        .and_then(|s| s.to_str())
    {
        hint.with_extension(ext);
    }
    let size = source.byte_len();
    let stream = MediaSourceStream::new(source, Default::default());
    let opts = FormatOptions {
        enable_gapless: true,
        ..Default::default()
    };
    let mut format = get_probe()
        .format(&hint, stream, &opts, &Default::default())
        .map_err(|_| "Unsupported or unreadable audio file")?
        .format;
    let (track, mut codec) = format
        .tracks()
        .iter()
        .find_map(|t| {
            let p = &t.codec_params;
            let codec = if p.codec == CODEC_TYPE_OPUS {
                let channels = p.channels?.count();
                let gain = p
                    .extra_data
                    .as_deref()
                    .filter(|h| h.starts_with(b"OpusHead") && h.len() >= 18)
                    .map(|h| i16::from_le_bytes([h[16], h[17]]) as f32 / 256.0)
                    .unwrap_or(0.0);
                Codec::Opus(
                    Box::new(OpusDecoder::new(48_000, channels).ok()?),
                    channels,
                    10_f32.powf(gain / 20.0),
                )
            } else {
                Codec::Standard(get_codecs().make(p, &Default::default()).ok()?)
            };
            Some((t, codec))
        })
        .ok_or("No supported audio track found")?;
    let id = track.id;
    let p = &track.codec_params;
    let depth = p.bits_per_sample;
    let decoder = if p.codec == CODEC_TYPE_OPUS {
        Some("opus")
    } else {
        get_codecs().get_codec(p.codec).map(|d| d.short_name)
    };
    let time_base = p.time_base;
    let duration = p
        .n_frames
        .zip(time_base)
        .map(|(n, base)| {
            let t = base.calc_time(n);
            t.seconds as f64 + t.frac
        })
        .filter(|n| *n > 0.);
    // Leave pre-roll for codecs with inter-packet dependencies and refine the
    // first decoded block to the requested sample position.
    let mut skip = position;
    if position > 0.15 {
        let target = Duration::from_secs_f64(position - 0.12);
        let moved = format
            .seek(
                SeekMode::Accurate,
                SeekTo::Time {
                    time: target.into(),
                    track_id: Some(id),
                },
            )
            .map_err(|_| "This track cannot seek to that position")?;
        if let Some(base) = time_base {
            let at = base.calc_time(moved.actual_ts);
            skip = (position - at.seconds as f64 - at.frac).max(0.);
        } else {
            skip = 0.;
        }
    }
    let mut errors = 0;
    let mut started = false;
    while !cancel.is_cancelled() {
        let packet = match format.next_packet() {
            Ok(pkt) if pkt.track_id() == id => pkt,
            Ok(_) => continue,
            Err(Error::IoError(e)) if e.kind() == io::ErrorKind::UnexpectedEof => break,
            Err(_) => return Err("Could not read the next audio packet"),
        };
        let Some((mut samples, rate, channels)) = codec.decode(&packet) else {
            errors += 1;
            if errors > 16 {
                return Err("Damaged or unsupported audio data");
            }
            continue;
        };
        if !(8000..=768000).contains(&rate) || channels == 0 {
            return Err("Unsupported audio format");
        }
        errors = 0;
        let discard = ((skip * rate as f64).round() as usize).min(samples.len());
        skip = (skip - discard as f64 / rate as f64).max(0.);
        samples.drain(..discard);
        if samples.is_empty() {
            continue;
        }
        started = true;
        let block = Block {
            decoder,
            depth,
            bitrate: size
                .zip(duration)
                .map(|(bytes, sec)| (bytes as f64 * 8. / sec) as u64),
            frames: samples,
            channels,
            rate,
            duration,
        };
        if tx.send(Ok(block)).is_err() {
            return Ok(());
        }
    }
    if started || position > 0. {
        Ok(())
    } else {
        Err("No playable audio in this track")
    }
}

enum Codec {
    Standard(Box<dyn Decoder>),
    Opus(Box<OpusDecoder>, usize, f32),
}

impl Codec {
    fn decode(&mut self, packet: &Packet) -> Option<(Vec<Frame>, u32, usize)> {
        match self {
            Self::Standard(dec) => {
                let audio = dec.decode(packet).ok()?;
                let spec = *audio.spec();
                let channels = spec.channels.count();
                if channels == 0 {
                    return None;
                }
                // Overlap codecs may emit an empty priming packet.
                if audio.frames() == 0 {
                    return Some((Vec::new(), spec.rate, channels));
                }
                let mut pcm = SampleBuffer::<f32>::new(audio.frames() as u64, spec);
                pcm.copy_interleaved_ref(audio);
                let frames = pcm.samples().chunks_exact(channels).map(stereo).collect();
                Some((frames, spec.rate, channels))
            }
            Self::Opus(dec, channels, gain) => {
                let mut pcm = vec![0.; dec.max_frame_size_per_channel() * *channels];
                let n = dec.decode_float(&packet.data, &mut pcm, false).ok()?;
                let start = (packet.trim_start as usize).min(n);
                let end = n.saturating_sub(packet.trim_end as usize).max(start);
                let frames = pcm[start * *channels..end * *channels]
                    .chunks_exact(*channels)
                    .map(|s| stereo(s).map(|v| v * *gain))
                    .collect();
                Some((frames, 48_000, *channels))
            }
        }
    }
}

fn stereo(frame: &[f32]) -> Frame {
    match frame {
        [x] => [*x, *x],
        [l, r] => [*l, *r],
        // Common surround ordering FL, FR, centre, LFE, rear L/R, side L/R.
        [l, r, rest @ ..] => {
            let surround = |ch| rest.get(ch).copied().unwrap_or(0.);
            let centre = if rest.len() == 2 {
                0.
            } else {
                surround(0) * 0.707
            };
            let indices = match rest.len() {
                2 => 0,
                3 => 1,
                _ => 2,
            };
            [*l, *r]
                .map(|x| x + centre)
                .into_iter()
                .enumerate()
                .fold([0.; 2], |mut out, (i, x)| {
                    out[i] = (x + 0.707 * (surround(indices + i) + surround(4 + i))) * 0.5;
                    out
                })
        }
        [] => [0.; 2],
    }
}
