//! One producer (mixer) and one consumer (CPAL). The realtime callback only
//! drains preallocated frames, converts sample types and zero-fills underruns.
use super::Frame;
use cpal::{
    traits::{DeviceTrait, HostTrait, StreamTrait},
    Device, FromSample, SampleFormat, SizedSample, Stream, StreamConfig,
};
use rtrb::{Consumer, Producer, RingBuffer};
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    Arc,
};

type Slot = (usize, Frame);

pub(super) struct Output {
    _stream: Stream,
    queue: Producer<Slot>,
    epoch: Arc<AtomicUsize>,
    error: Arc<AtomicBool>,
    pub rate: u32,
    pub channels: u16,
}

impl Output {
    pub fn open() -> Result<Self, &'static str> {
        let device = cpal::default_host()
            .default_output_device()
            .ok_or("No audio output available")?;
        let supported = device
            .default_output_config()
            .map_err(|_| "Cannot read output settings")?;
        let config = supported.config();
        #[cfg(target_os = "linux")]
        if let cpal::SupportedBufferSize::Range { min, max } = *supported.buffer_size() {
            // PipeWire may require whole graph quanta. Try a small,
            // power-of-two ALSA buffer, then let ALSA negotiate normally.
            let mut small = config.clone();
            small.buffer_size = cpal::BufferSize::Fixed(2048u32.clamp(min, max));
            if let Ok(output) = Self::with_config(&device, small, supported.sample_format()) {
                return Ok(output);
            }
        }
        Self::with_config(&device, config, supported.sample_format())
    }

    fn with_config(
        device: &Device,
        config: StreamConfig,
        format: SampleFormat,
    ) -> Result<Self, &'static str> {
        let rate = config.sample_rate.0;
        let channels = config.channels;
        if rate == 0 || channels == 0 {
            return Err("Invalid output settings");
        }
        let (queue, consumer) = RingBuffer::new((rate as usize / 16).max(2048));
        let epoch = Arc::new(AtomicUsize::new(0));
        let error = Arc::new(AtomicBool::default());
        macro_rules! output {
            ($sample:ty) => {
                build::<$sample>(device, &config, consumer, epoch.clone(), error.clone())
            };
        }
        let stream = match format {
            SampleFormat::F32 => output!(f32),
            SampleFormat::F64 => output!(f64),
            SampleFormat::I8 => output!(i8),
            SampleFormat::I16 => output!(i16),
            SampleFormat::I24 => output!(cpal::I24),
            SampleFormat::I32 => output!(i32),
            SampleFormat::I64 => output!(i64),
            SampleFormat::U8 => output!(u8),
            SampleFormat::U16 => output!(u16),
            SampleFormat::U32 => output!(u32),
            SampleFormat::U64 => output!(u64),
            _ => return Err("Unsupported output sample type"),
        }
        .map_err(|_e| {
            #[cfg(test)]
            eprintln!("Could not open {config:?} {format:?}: {_e:?}");
            "Cannot open audio output"
        })?;
        stream.play().map_err(|_| "Cannot start audio output")?;
        Ok(Self {
            _stream: stream,
            queue,
            epoch,
            error,
            rate,
            channels,
        })
    }
    pub fn failed(&self) -> bool {
        self.error.load(Ordering::Relaxed)
    }
    pub fn clear(&self) {
        self.epoch.fetch_add(1, Ordering::Release);
    }
    pub fn space(&self) -> usize {
        self.queue.slots()
    }
    pub fn push(&mut self, sample: Frame) {
        // Single producer, always called with a known free slot.
        let pushed = self
            .queue
            .push((self.epoch.load(Ordering::Relaxed), sample));
        debug_assert!(pushed.is_ok());
    }
}

fn build<T: SizedSample + FromSample<f32>>(
    device: &Device,
    config: &StreamConfig,
    mut reader: Consumer<Slot>,
    epoch: Arc<AtomicUsize>,
    error: Arc<AtomicBool>,
) -> Result<Stream, cpal::BuildStreamError> {
    let channels = config.channels as usize;
    device.build_output_stream(
        config,
        move |data: &mut [T], _| render(data, channels, &mut reader, &epoch),
        move |_| error.store(true, Ordering::Relaxed),
        None,
    )
}

fn render<T: SizedSample + FromSample<f32>>(
    data: &mut [T],
    channels: usize,
    reader: &mut Consumer<Slot>,
    epoch: &AtomicUsize,
) {
    data.fill(T::EQUILIBRIUM);
    for out in data.chunks_exact_mut(channels) {
        let [left, right] = loop {
            let Ok((tag, sample)) = reader.pop() else {
                return;
            };
            if epoch.load(Ordering::Acquire) == tag {
                break sample;
            }
        };
        if channels == 1 {
            out[0] = T::from_sample(0.5 * (left + right));
        } else {
            out[0] = T::from_sample(left);
            out[1] = T::from_sample(right);
        }
    }
}

#[test]
fn callback_ignores_stale_audio_and_zero_fills_underruns() {
    let (mut sender, mut reader) = RingBuffer::new(8);
    sender.push((0, [0.8, 0.8])).unwrap();
    sender.push((1, [0.25, -0.5])).unwrap();
    let mut data = [-1i16; 6];
    render(&mut data, 2, &mut reader, &AtomicUsize::new(1));
    assert_eq!(data, [8192, -16384, 0, 0, 0, 0]);
    let mut mono = [0u16; 2];
    render(&mut mono, 1, &mut reader, &AtomicUsize::new(1));
    assert_eq!(mono, [32768; 2]);
}
