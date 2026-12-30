// Streaming onset envelope at 100 Hz. Only the most recent eight seconds
// survive. Tempo matching is optional and uses no network or model files.
use super::Frame;
use std::collections::VecDeque;

#[derive(Default)]
pub struct Envelope {
    bins: VecDeque<f64>,
    energy: f64,
    previous: f64,
    count: u32,
    pub end: f64,
}
#[derive(Clone, Copy, Debug)]
pub struct Beat {
    period: f64,
    phase: f64,
}
impl Envelope {
    pub fn push(&mut self, frames: &[Frame], rate: u32) {
        let size = (rate / 100).max(1);
        for &[l, r] in frames {
            self.energy += (l * l + r * r) as f64;
            self.count += 1;
            if self.count >= size {
                let level = (self.energy / self.count as f64).sqrt();
                if self.bins.len() == 800 {
                    self.bins.pop_front();
                }
                self.bins.push_back((level - self.previous).max(0.));
                self.previous = level;
                self.energy = 0.;
                self.count = 0;
                self.end += size as f64 / rate as f64;
            }
        }
    }

    pub fn detect(&self) -> Option<Beat> {
        let n = self.bins.len();
        if n < 400 {
            return None;
        }
        let power = self.bins.iter().map(|v| v * v).sum::<f64>();
        if power < 0.0001 {
            return None;
        }
        let mut best = (0., 0);
        for lag in 33..=86 {
            let score = self
                .bins
                .iter()
                .skip(lag)
                .zip(&self.bins)
                .map(|(a, b)| a * b)
                .sum::<f64>();
            if score > best.0 {
                best = (score, lag);
            }
        }
        if best.0 / power < 0.26 {
            return None;
        }
        let mut bins = [0.; 86];
        for (i, x) in self.bins.iter().enumerate() {
            bins[i % best.1] += x;
        }
        let offset = (0..best.1).max_by(|&a, &b| bins[a].total_cmp(&bins[b]))?;
        Some(Beat {
            period: best.1 as f64 / 100.,
            phase: self.end - (n - offset) as f64 / 100.,
        })
    }
}

pub fn transition(out: Option<Beat>, incoming: Option<Beat>, end: f64, limit: f64) -> (f64, f64) {
    let fallback = (limit, 1.);
    let (Some(a), Some(b)) = (out, incoming) else {
        return fallback;
    };
    let ratio = b.period / a.period;
    if !(0.95..=1.05).contains(&ratio) || limit < 2. {
        return fallback;
    }
    let first = end - limit;
    let delay = (a.phase - b.phase / ratio - first).rem_euclid(a.period);
    (limit - delay, ratio)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn pulse(period: usize) -> Option<Beat> {
        let mut env = Envelope::default();
        for i in 0..800 {
            env.push(&[[if i % period == 0 { 1. } else { 0. }; 2]], 100);
        }
        env.detect()
    }
    #[test]
    fn aligns_close_tempos_and_preserves_distant_or_unknown_tempo() {
        let a = pulse(50);
        let b = pulse(51);
        let (fade, rate) = transition(a, b, 62.3, 6.);
        assert!((fade - 5.8).abs() < 0.001);
        assert!((rate - 1.02).abs() < 0.001);
        assert_eq!(transition(a, pulse(70), 62., 6.), (6., 1.));
        assert_eq!(transition(a, None, 62., 6.), (6., 1.));
        let mut silent = Envelope::default();
        silent.push(&[[0., 0.]; 800], 100);
        assert!(silent.detect().is_none());
    }
}
