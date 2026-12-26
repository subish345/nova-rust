//! Native desktop transport. Commands and mixer state belong to one worker.
//! Decoders supply bounded PCM blocks and the CPAL callback only drains the
//! output ring. No filesystem, network, JSON or locking work in the callback.
mod beat;
mod deck;
mod decode;
mod dsp;
mod output;

use deck::{Deck, Read};
use dsp::Dsp;
use output::Output;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    thread,
    time::{Duration, Instant},
};

type Frame = [f32; 2];
type Response = Result<Value, String>;
type Request = (Value, Sender<Response>);

pub struct Audio(Sender<Request>);
impl Audio {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        // Device handles stay thread-local across platforms, including Windows.
        let _ = thread::Builder::new()
            .name("nova-mixer".into())
            .spawn(move || run(rx));
        Self(tx)
    }
    pub fn request(&self, input: Value) -> Response {
        let (tx, rx) = mpsc::channel();
        self.0
            .send((input, tx))
            .map_err(|_| "Audio engine stopped")?;
        rx.recv_timeout(Duration::from_secs(10))
            .map_err(|_| "Audio engine unavailable")?
    }
}

fn run(rx: Receiver<Request>) {
    let mut p = Player::default();
    let mut output: Option<Output> = None;
    let mut idle_since = Instant::now();
    loop {
        if output.as_ref().is_some_and(Output::failed) {
            output = None;
            p.fail("Audio output disconnected");
        }
        p.check_deadline(Instant::now());
        if p.playing && output.is_none() {
            match Output::open() {
                Ok(out) => {
                    p.configure(out.rate, out.channels);
                    output = Some(out);
                }
                Err(e) => p.fail(e),
            }
        }
        let wait = if p.playing {
            idle_since = Instant::now();
            if let Some(out) = &mut output {
                p.prefetch();
                for _ in 0..out.space() {
                    let Some(frame) = p.render() else { break };
                    out.push(frame);
                }
            }
            Duration::from_millis(4)
        } else {
            if idle_since.elapsed() > Duration::from_secs(2) {
                output = None;
                p.output_rate = 0;
                p.output_channels = 0;
            }
            Duration::from_millis(100)
        };

        match rx.recv_timeout(wait) {
            Ok((input, tx)) => {
                let response = p.command(input);
                if p.flush {
                    if let Some(out) = &output {
                        out.clear();
                    }
                    p.flush = false;
                }
                let _ = tx.send(response);
            }
            Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => continue,
        }
    }
}

#[derive(Deserialize)]
struct Track {
    src: String,
    #[serde(default)]
    duration: f64,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "lowercase")]
enum Repeat {
    #[default]
    Off,
    One,
    All,
}

#[derive(Default)]
struct Silence(f64);
impl Silence {
    fn skip(&mut self, frame: Frame, interval: f64) -> bool {
        if frame[0].abs().max(frame[1].abs()) > 0.0002 {
            self.0 = 0.;
            return false;
        }
        self.0 += interval;
        self.0 > 0.35
    }
}

struct Player {
    tracks: Vec<Track>,
    index: usize,
    position: f64,
    current: Option<Deck>,
    next: Option<Deck>,
    playing: bool,
    ended: bool,
    error: Option<&'static str>,
    repeat: Repeat,
    deadline: Option<Instant>,
    fade_timer: bool,
    timer_gain: f32,
    after_song: bool,
    stopped_after_song: bool,
    volume: f32,
    speed: f64,
    automix: bool,
    crossfade: f64,
    skip_silence: bool,
    quiet: Silence,
    spatial: bool,
    gains: [f64; 5],
    dsp: Dsp,
    output_rate: u32,
    output_channels: u16,
    flush: bool,
}

impl Default for Player {
    fn default() -> Self {
        Self {
            tracks: vec![],
            index: 0,
            position: 0.,
            current: None,
            next: None,
            playing: false,
            ended: false,
            error: None,
            repeat: Repeat::Off,
            deadline: None,
            fade_timer: false,
            timer_gain: 1.,
            after_song: false,
            stopped_after_song: false,
            volume: 1.,
            speed: 1.,
            automix: false,
            crossfade: 0.,
            skip_silence: false,
            quiet: Silence::default(),
            spatial: false,
            gains: [0.; 5],
            dsp: Dsp::new(48_000, [0.; 5], 1.),
            output_rate: 0,
            output_channels: 0,
            flush: false,
        }
    }
}

impl Player {
    fn configure(&mut self, rate: u32, channels: u16) {
        self.output_rate = rate;
        self.output_channels = channels;
        self.dsp = Dsp::new(rate, self.gains, self.volume);
    }

    fn status(&self) -> Value {
        let track = self.tracks.get(self.index);
        let current = self.current.as_ref();
        let timer = if self.after_song {
            -1.
        } else {
            self.deadline.map_or(0., |t| {
                t.saturating_duration_since(Instant::now()).as_secs_f64()
            })
        };
        let duration = current
            .map(|d| d.duration)
            .or_else(|| track.map(|t| t.duration))
            .unwrap_or_default();
        let mut s = json!({
            "index": if track.is_some() { self.index as i64 } else { -1 },
            "position": self.position, "duration": duration, "playing": self.playing,
            "ended": self.ended, "timer": timer, "src": track.map(|t| &t.src),
            "decoder":current.and_then(|d|d.decoder),
            "bitrate":current.and_then(|d|d.bitrate),
            "depth":current.and_then(|d|d.depth),
            "rate": current.map_or(0, |d| d.rate), "channels": current.map_or(0, |d| d.channels),
            "skipSilence":self.skip_silence,"outputRate": self.output_rate, "outputChannels": self.output_channels
        });
        if let Some(message) = self.error {
            s["error"] = message.into();
        }
        s
    }

    fn command(&mut self, mut input: Value) -> Response {
        let number = |name: &str| input[name].as_f64().ok_or("Expected a number");
        match input["op"].as_str() {
            Some("status") => return Ok(self.status()),
            Some("play") => {
                let tracks: Vec<Track> = serde_json::from_value(input["tracks"].take())
                    .map_err(|_| "Invalid playlist")?;
                let index = input["index"].as_u64().unwrap_or(0) as usize;
                let at = input["position"].as_f64().unwrap_or(0.).max(0.);
                let start = input["playing"].as_bool().unwrap_or(true);
                self.load(tracks, index, at, start);
            }
            Some("pause") => self.pause(),
            Some("resume") => {
                if self.ended || self.stopped_after_song {
                    self.seek(0.);
                }
                if self.error.is_some() {
                    self.seek(self.position);
                }
                self.playing = !self.tracks.is_empty();
            }
            Some("seek") => self.seek(number("position")?),
            Some("volume") => self.volume = number("value")?.clamp(0., 1.) as f32,
            Some("speed") => self.speed = number("value")?.clamp(0.5, 2.),
            Some("spatial") => {
                self.spatial = input["value"].as_bool().ok_or("Expected a boolean")?
            }
            Some("timerFade") => {
                self.fade_timer = input["value"].as_bool().ok_or("Expected a boolean")?
            }
            Some("skipSilence") => {
                self.skip_silence = input["value"].as_bool().ok_or("Expected a boolean")?;
                self.quiet = Silence::default();
            }
            Some("automix") => {
                self.automix = input["value"].as_bool().ok_or("Expected a boolean")?
            }
            Some("crossfade") => self.crossfade = number("value")?.clamp(0., 12.),
            Some("repeat") => {
                self.repeat = serde_json::from_value(input["mode"].take())
                    .map_err(|_| "Invalid repeat mode")?;
                self.check_next();
            }
            Some("eq") => {
                let gains: [f64; 5] = serde_json::from_value(input["gains"].take())
                    .map_err(|_| "Expected five EQ bands")?;
                self.gains = gains.map(|v| v.clamp(-12., 12.));
                self.dsp.equalize(self.gains);
            }
            Some("timer") => {
                let seconds = number("seconds")?.clamp(-1., 86_400.);
                self.after_song = seconds < 0.;
                self.deadline =
                    (seconds > 0.).then(|| Instant::now() + Duration::from_secs_f64(seconds));
                self.check_next();
            }
            _ => return Err("Unknown audio command".to_owned()),
        }
        Ok(Value::Null)
    }

    fn load(&mut self, tracks: Vec<Track>, index: usize, at: f64, start: bool) {
        self.quiet = Silence::default();
        let index = index.min(tracks.len().saturating_sub(1));
        let keep = self
            .tracks
            .get(self.index)
            .zip(tracks.get(index))
            .is_some_and(|(a, b)| a.src == b.src)
            && (self.position - at).abs() < 0.35
            && !self.ended
            && !self.stopped_after_song
            && self.error.is_none();
        self.tracks = tracks;
        self.index = index;
        self.playing = start && !self.tracks.is_empty();
        // A queue edit must not reset the decoder on the current track.
        if keep {
            if let Some(deck) = &mut self.current {
                deck.index = index;
            }
            self.next = None;
        } else {
            self.seek(if self.tracks.is_empty() { 0. } else { at });
        }
    }

    fn seek(&mut self, at: f64) {
        self.quiet = Silence::default();
        let duration = self.tracks.get(self.index).map_or(0., |t| t.duration);
        self.position = at.clamp(
            0.,
            if duration > 0. {
                duration
            } else {
                7. * 86_400.
            },
        );
        self.flush = true;
        self.current = None;
        self.next = None;
        self.error = None;
        self.ended = false;
        self.stopped_after_song = false;
        self.dsp = Dsp::new(self.output_rate.max(1), self.gains, self.volume);
    }

    fn pause(&mut self) {
        self.playing = false;
        if self.next.as_ref().is_some_and(|d| d.position == 0.) {
            self.next = None;
        }
    }

    fn fail(&mut self, error: &'static str) {
        self.playing = false;
        self.error = Some(error);
        self.current = None;
        self.next = None;
    }

    fn check_deadline(&mut self, now: Instant) {
        if self.deadline.is_some_and(|time| now >= time) {
            self.deadline = None;
            self.pause();
        }
        self.timer_gain = if self.fade_timer {
            self.deadline
                .map(|end| (end.saturating_duration_since(now).as_secs_f32() / 10.).min(1.))
                .unwrap_or(1.)
        } else {
            1.
        };
    }

    fn following(&self) -> Option<usize> {
        if self.after_song || self.tracks.is_empty() {
            return None;
        }
        match self.repeat {
            Repeat::One => Some(self.index),
            _ if self.index + 1 < self.tracks.len() => Some(self.index + 1),
            Repeat::All => Some(0),
            _ => None,
        }
    }

    fn check_next(&mut self) {
        if self.next.as_ref().map(|d| d.index) != self.following() {
            self.next = None;
        }
    }

    fn prefetch(&mut self) {
        let deck = self
            .current
            .get_or_insert_with(|| Deck::new(self.index, &self.tracks[self.index], self.position));
        deck.analyze = self.automix;
        let left = deck.left();
        if self.next.is_none() {
            if let Some(index) = self.following() {
                let track = &self.tracks[index];
                // Delay network prefetch until the transition is near.
                if !track.src.starts_with("https://") || left <= (self.crossfade + 6.) * self.speed
                {
                    self.next = Some(Deck::new(index, track, 0.));
                }
            }
        }
        if let Some(next) = self.next.as_mut() {
            next.analyze = self.automix;
            if self.automix && next.position == 0. && left <= (self.crossfade + 6.) * self.speed {
                next.prime();
                if next.plan.is_none() && left <= self.crossfade * self.speed + 0.1 {
                    let current = self.current.as_ref().unwrap();
                    let mut limit = (self.crossfade * self.speed).min(current.duration / 2.);
                    if next.duration > 0. {
                        limit = limit.min(next.duration / 2.);
                    }
                    next.plan = Some(beat::transition(
                        current.envelope.detect(),
                        next.envelope.detect(),
                        current.duration,
                        limit,
                    ));
                }
            }
        }
    }

    fn render(&mut self) -> Option<Frame> {
        let interval = self.speed / self.output_rate as f64;
        let current = self.current.as_mut()?;
        let mut sample = current.read(interval);
        // Bound work per callback and preserve a lead-in for each quiet passage.
        if self.skip_silence {
            for _ in 0..4096 {
                let Read::Frame(frame) = sample else { break };
                if current.left() <= self.crossfade * self.speed
                    || !self.quiet.skip(frame, interval)
                {
                    break;
                }
                self.position = current.position;
                sample = current.read(interval);
            }
        }
        match sample {
            Read::Frame(mut frame) => {
                self.position = current.position;
                if let Some(next) = &mut self.next {
                    // Stop short songs being entirely consumed by a crossfade.
                    let duration = (self.crossfade * self.speed).min(current.duration / 2.);
                    let fade = if next.duration > 0. {
                        duration.min(next.duration / 2.)
                    } else {
                        duration
                    };
                    let (fade, ratio) = if self.automix {
                        next.plan.map_or((fade, 1.), |(n, r)| (n.min(fade), r))
                    } else {
                        (fade, 1.)
                    };
                    if fade > 0. && current.left() < fade {
                        // Ease varispeed back to normal over the final quarter.
                        let rate = 1. + (ratio - 1.) * (4. * current.left() / fade).min(1.);
                        match next.read(interval * rate) {
                            Read::Frame(other) => {
                                let mix = next.position / (next.position + current.left());
                                frame = dsp::overlap(frame, other, mix as f32);
                            }
                            Read::Failed(_) | Read::Finished => self.next = None,
                            Read::Pending => (),
                        }
                    }
                }
                Some(
                    self.dsp
                        .process(frame, self.volume, self.spatial)
                        .map(|v| v * self.timer_gain),
                )
            }
            Read::Pending => None,
            Read::Failed(e) => {
                self.fail(e);
                None
            }
            Read::Finished => {
                if let Some(index) = self.following() {
                    let incoming = self
                        .next
                        .take()
                        .unwrap_or_else(|| Deck::new(index, &self.tracks[index], 0.));
                    self.index = index;
                    self.quiet = Silence::default();
                    self.position = incoming.position;
                    self.current = Some(incoming);
                    // Do not insert silence or wait for a UI tick between tracks.
                    self.render()
                } else {
                    self.playing = false;
                    self.ended = !self.after_song;
                    self.stopped_after_song = self.after_song;
                    self.after_song = false;
                    None
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
