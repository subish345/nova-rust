//! Sample clock and varispeed conversion. The mixer never waits on a decoder.
use super::{decode::Feed, Frame, Track};
use std::{collections::VecDeque, f64::consts::PI, sync::mpsc::TryRecvError};

const LEFT: usize = 11;
const TAPS: usize = 24;
const PHASES: usize = 256;

#[derive(Default)]
struct Resampler {
    step: f64,
    lut: Vec<[f32; TAPS]>,
}

impl Resampler {
    fn configure(&mut self, step: f64) {
        if (self.step - step).abs() < 1e-10 {
            return;
        }
        self.step = step;
        // Band limit before down-sampling. A normalized Blackman-windowed
        // sinc table costs one dot product per channel at run time.
        let cutoff = (1. / step).min(1.);
        self.lut.clear();
        for i in 0..PHASES {
            let frac = i as f64 / PHASES as f64;
            let mut taps = std::array::from_fn(|j| {
                let x = (j as f64 - LEFT as f64 - frac) * PI;
                let y = x / (TAPS as f64 * 0.5);
                let win = 0.42 + 0.5 * y.cos() + 0.08 * (2. * y).cos();
                if x == 0. {
                    cutoff as f32
                } else {
                    (win * (x * cutoff).sin() / x) as f32
                }
            });
            let sum = taps.iter().sum::<f32>();
            for tap in &mut taps {
                *tap /= sum;
            }
            self.lut.push(taps);
        }
    }

    fn sample(&self, buffer: &VecDeque<Frame>, fraction: f64) -> Frame {
        let row = (fraction * PHASES as f64) as usize;
        let mut out = [0.; 2];
        for (coeff, [left, right]) in self.lut[row].iter().zip(buffer) {
            out[0] += coeff * left;
            out[1] += coeff * right;
        }
        out
    }
}

pub(super) enum Read {
    Frame(Frame),
    Pending,
    Finished,
    Failed(&'static str),
}

pub(super) struct Deck {
    pub decoder: Option<&'static str>,
    pub bitrate: Option<u64>,
    pub depth: Option<u32>,
    pub index: usize,
    pub position: f64,
    pub duration: f64,
    pub rate: u32,
    pub channels: usize,
    pub envelope: super::beat::Envelope,
    pub plan: Option<(f64, f64)>,
    pub analyze: bool,
    failure: Option<&'static str>,
    feed: Feed,
    buffer: VecDeque<Frame>,
    converter: Resampler,
    phase: f64,
    done: bool,
}

impl Deck {
    pub fn new(index: usize, track: &Track, position: f64) -> Self {
        let mut envelope = super::beat::Envelope::default();
        envelope.end = position;
        Self {
            envelope,
            plan: None,
            analyze: false,
            failure: None,
            index,
            position,
            duration: track.duration,
            decoder: None,
            bitrate: None,
            depth: None,
            rate: 0,
            channels: 0,
            feed: Feed::new(track.src.clone(), position),
            buffer: VecDeque::from([[0.; 2]; LEFT]),
            converter: Resampler::default(),
            phase: 0.,
            done: false,
        }
    }

    // Test renderers can outrun the decoder because there is no hardware clock.
    #[cfg(test)]
    pub(super) fn prime_fixture(&mut self, frames: usize) {
        while self.buffer.len() < frames {
            let packet = self
                .feed
                .blocks
                .recv_timeout(std::time::Duration::from_secs(5))
                .expect("fixture decoder stalled")
                .expect("fixture did not decode");
            self.rate = packet.rate;
            self.channels = packet.channels;
            self.duration = packet.duration.unwrap_or(self.duration);
            self.buffer.extend(packet.frames);
        }
    }

    fn pull(&mut self) -> bool {
        if self.failure.is_some() {
            return false;
        }
        match self.feed.blocks.try_recv() {
            Ok(Ok(packet)) => {
                self.decoder = packet.decoder;
                self.depth = packet.depth;
                self.bitrate = packet.bitrate;
                self.rate = packet.rate;
                self.channels = packet.channels;
                if let Some(total) = packet.duration {
                    self.duration = total;
                }
                if self.analyze {
                    self.envelope.push(&packet.frames, packet.rate);
                }
                self.buffer.extend(packet.frames);
            }
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => self.done = true,
            Ok(Err(e)) => {
                self.failure = Some(e);
                return false;
            }
        }
        true
    }
    pub fn prime(&mut self) {
        for _ in 0..4 {
            if self.done || self.envelope.end >= 8. || self.buffer.len() >= 800000 || !self.pull() {
                break;
            }
        }
    }

    pub fn left(&self) -> f64 {
        if self.duration > 0. {
            (self.duration - self.position).max(0.)
        } else {
            f64::INFINITY
        }
    }

    /// Read blocks only when needed, and preserve filter history between them.
    /// The final frame is emitted even for unusually short tracks.
    pub fn read(&mut self, seconds_per_sample: f64) -> Read {
        let needed = TAPS + self.phase as usize;
        while self.buffer.len() < needed && !self.done {
            if !self.pull() {
                return self.failure.map_or(Read::Pending, Read::Failed);
            }
        }
        let advance = self.phase as usize;
        if self.buffer.len() <= LEFT + advance {
            return Read::Finished;
        }
        self.buffer.drain(..advance);
        self.phase -= advance as f64;
        let step = self.rate as f64 * seconds_per_sample;
        let sample = if (step - 1.).abs() < 1e-10 && self.phase < 1e-10 {
            self.buffer[LEFT]
        } else {
            self.converter.configure(if self.analyze {
                (step * 100.).ceil() / 100.
            } else {
                step
            });
            self.converter.sample(&self.buffer, self.phase)
        };
        self.phase += step;
        self.position += seconds_per_sample;
        Read::Frame(sample)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resampler_preserves_dc_and_rejects_aliases() {
        let mut converter = Resampler::default();
        converter.configure(2.);
        let dc = VecDeque::from([[0.25, -0.5]; TAPS]);
        let nyquist: VecDeque<_> = (0..TAPS)
            .map(|i| [if i % 2 == 0 { 1. } else { -1. }; 2])
            .collect();
        for phase in [0., 0.22, 0.999] {
            assert!((converter.sample(&dc, phase)[0] - 0.25).abs() < 0.0001);
            assert!(converter.sample(&nyquist, phase)[0].abs() < 0.001);
        }
    }
}
