//! Local, offline lyric support. All timings are in track-relative milliseconds.
//! Timed runs preserve whitespace, so concatenating them also works for scripts
//! without spaces and for multiple syllables within one word.
mod lrc;
mod ttml;

use crate::Result;
use serde::{Deserialize, Serialize};

const MAX_ROWS: usize = 10_000;
const MAX_TIME: u64 = 1_000_000_000;
const INVALID: &str = "Could not read the lyric timing";
const TOO_BIG: &str = "Lyrics file is too large";

#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Line {
    pub ms: u64,
    pub end_ms: u64,
    pub text: String,
    pub words: Vec<Run>,
    pub timed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<Box<Line>>,
}

#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Run {
    pub ms: u64,
    pub end_ms: u64,
    pub text: String,
}

impl Line {
    fn finish(&mut self, next: Option<u64>) {
        if !self.timed {
            return;
        }
        let mut last = self.ms;
        for run in &mut self.words {
            run.ms = run.ms.max(last);
            last = run.ms;
        }
        if self.end_ms <= self.ms {
            self.end_ms = next.unwrap_or(last + 4000);
        }
        self.end_ms = self.end_ms.max(last + 1);
        let mut end = self.end_ms;
        for run in self.words.iter_mut().rev() {
            if run.end_ms <= run.ms {
                run.end_ms = end;
            }
            run.end_ms = run.end_ms.clamp(run.ms, end);
            end = run.ms;
        }
        if let Some(bg) = &mut self.background {
            bg.finish(Some(self.end_ms));
        }
    }
}

/// Parse plain UTF-8, LRC, enhanced LRC, or the clock/seconds subset of TTML.
/// No XML DTDs, external entities or network resolution are allowed.
pub fn parse(input: &str) -> Result<Vec<Line>> {
    if input.len() > 1_048_576 {
        return Err(TOO_BIG);
    }
    let input = input.trim().trim_start_matches('\u{feff}').trim_start();
    let mut lines = if input.starts_with('<') {
        ttml::parse(input)?
    } else {
        lrc::parse(input)?
    };
    lines.sort_by_key(|line| line.ms);
    let mut previous = None;
    let mut next = None;
    for line in lines.iter_mut().rev() {
        if Some(line.ms) != previous {
            next = previous;
        }
        line.finish(next);
        previous = Some(line.ms);
    }
    Ok(lines)
}

fn seconds(value: &str) -> Option<u64> {
    if value.is_empty() || value.bytes().any(|b| !b.is_ascii_digit() && b != b'.') {
        return None;
    }
    let ms = value.parse::<f64>().ok()? * 1000.0;
    (ms <= MAX_TIME as f64).then_some(ms.round() as u64)
}

fn clock(value: &str, lrc: bool) -> Option<u64> {
    let (first, tail) = value.split_once(':')?;
    let first = first.parse::<u64>().ok().filter(|v| *v <= MAX_TIME)?;
    let result = if let Some((middle, last)) = tail.split_once(':') {
        let middle = middle.parse::<u64>().ok().filter(|v| *v < 60)?;
        if lrc && !last.contains('.') {
            first * 60_000 + middle * 1_000 + seconds(&format!("0.{last}"))?
        } else {
            first * 3_600_000 + middle * 60_000 + seconds(last)?
        }
    } else {
        first * 60_000 + seconds(tail)?
    };
    (result <= MAX_TIME).then_some(result)
}

fn stamp(ms: u64) -> String {
    format!("{:02}:{:02}.{:03}", ms / 60_000, ms / 1000 % 60, ms % 1000)
}

/// Export lead vocals in enhanced LRC when runs are available.
pub fn to_lrc(lines: &[Line]) -> String {
    let mut output = String::new();
    for line in lines {
        if line.timed {
            output.push_str(&format!("[{}]", stamp(line.ms)));
        }
        if line.words.is_empty() {
            output.push_str(&line.text);
        } else {
            for run in &line.words {
                output.push_str(&format!("<{}>{}", stamp(run.ms), run.text));
            }
            output.push_str(&format!("<{}>", stamp(line.end_ms)));
        }
        output.push('\n');
    }
    output
}
