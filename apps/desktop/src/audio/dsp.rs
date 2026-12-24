use super::Frame;
use std::f64::consts::TAU;

#[derive(Clone, Copy, Default)]
struct Bell {
    b: [f64; 3],
    a: [f64; 2],
    memory: [[f64; 2]; 2],
    active: bool,
}

impl Bell {
    fn new(rate: f64, hz: f64, db: f64) -> Self {
        if db.abs() < 0.01 || hz >= rate * 0.49 {
            return Self::default();
        }
        // RBJ Audio EQ Cookbook, peaking filter with Q = 0.75.
        let (s, c) = (TAU * hz / rate).sin_cos();
        let alpha = s / 1.5;
        let gain = 10f64.powf(db / 40.);
        let d = 1. / (1. + alpha / gain);
        Self {
            b: [
                (1. + alpha * gain) * d,
                -2. * c * d,
                (1. - alpha * gain) * d,
            ],
            a: [-2. * c * d, (1. - alpha / gain) * d],
            memory: [[0.; 2]; 2],
            active: true,
        }
    }

    fn apply(&mut self, samples: &mut Frame) {
        if !self.active {
            return;
        }
        for (mem, ch) in self.memory.iter_mut().zip(samples) {
            let x = *ch as f64;
            let y = x * self.b[0] + mem[0];
            mem[0] = x * self.b[1] - y * self.a[0] + mem[1];
            mem[1] = x * self.b[2] - y * self.a[1];
            *ch = y as f32;
        }
    }
}

pub(super) struct Dsp {
    bands: [Bell; 5],
    rate: f64,
    volume: f32,
    limiter_gain: f32,
    release: f32,
}

impl Dsp {
    pub fn new(rate: u32, levels: [f64; 5], volume: f32) -> Self {
        let mut chain = Self {
            bands: [Bell::default(); 5],
            rate: rate as f64,
            volume,
            limiter_gain: 1.,
            release: 1. - (-1. / (0.06 * rate as f32)).exp(),
        };
        chain.equalize(levels);
        chain
    }
    pub fn equalize(&mut self, levels: [f64; 5]) {
        let centers = [60., 250., 1_000., 4_000., 12_000.];
        self.bands = std::array::from_fn(|i| Bell::new(self.rate, centers[i], levels[i]));
    }
    pub fn process(&mut self, mut frame: Frame, volume: f32, spatial: bool) -> Frame {
        for ch in &mut frame {
            if !ch.is_finite() {
                *ch = 0.;
            }
        }
        for band in &mut self.bands {
            band.apply(&mut frame);
        }
        if spatial {
            // Mid-side stereo widening leaves a mono source centred.
            let side = (frame[0] - frame[1]) * 0.175;
            frame[0] += side;
            frame[1] -= side;
        }
        self.volume += (volume - self.volume).clamp(-0.004, 0.004);
        let peak = frame[0].abs().max(frame[1].abs()) * self.volume;
        let released = self.limiter_gain + (1. - self.limiter_gain) * self.release;
        self.limiter_gain = released.min(0.985 / peak.max(0.001));
        frame.map(|ch| (ch * self.volume * self.limiter_gain).clamp(-0.985, 0.985))
    }
}

pub(super) fn overlap(old: Frame, new: Frame, fraction: f32) -> Frame {
    let (a, b) = (fraction.clamp(0., 1.) * std::f32::consts::FRAC_PI_2).sin_cos();
    [b * old[0] + a * new[0], b * old[1] + a * new[1]]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neutral_is_transparent_and_boost_is_bounded() {
        let mut chain = Dsp::new(48_000, [0.; 5], 1.);
        assert_eq!(chain.process([0.2, -0.75], 1., false), [0.2, -0.75]);
        chain.equalize([12.; 5]);
        for f in [[1., 1.], [-0.5, 0.99], [f32::NAN, f32::INFINITY], [2., -3.]] {
            assert!(chain.process(f, 1., true).iter().all(|x| x.abs() <= 0.985));
        }
    }

    #[test]
    fn peak_filter_hits_its_centre_and_channels_are_independent() {
        let mut band = Bell::new(48_000., 1_000., 6.);
        let mut peak = 0f32;
        for i in 0..4800 {
            let mut frame = [(TAU * i as f64 / 48.).sin() as f32, 0.];
            band.apply(&mut frame);
            assert_eq!(frame[1], 0.);
            if i > 2400 {
                peak = peak.max(frame[0]);
            }
        }
        assert!((peak - 10f32.powf(6. / 20.)).abs() < 0.001);
    }

    #[test]
    fn crossfade_is_equal_power() {
        for i in 0..=100 {
            let [l, r] = overlap([1., 0.], [0., 1.], i as f32 / 100.);
            assert!((l * l + r * r - 1.).abs() < 1e-6);
        }
    }
}
