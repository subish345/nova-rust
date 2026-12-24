use super::{clock, Line, Run, MAX_ROWS, MAX_TIME, TOO_BIG};
use crate::Result;

fn decode(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }
    let mut output = String::with_capacity(text.len());
    let mut pieces = text.split('&');
    output.push_str(pieces.next().unwrap_or_default());
    for piece in pieces {
        if let Some((symbol, tail)) = piece.split_once(';') {
            let decoded = match symbol {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "apos" => Some('\''),
                "quot" => Some('"'),
                "nbsp" => Some(' '),
                _ => {
                    let code = if let Some(value) = symbol.strip_prefix("#x") {
                        u32::from_str_radix(value, 16).ok()
                    } else {
                        symbol.strip_prefix('#').and_then(|v| v.parse().ok())
                    };
                    code.and_then(char::from_u32)
                }
            };
            if let Some(ch) = decoded {
                output.push(ch);
                output.push_str(tail);
                continue;
            }
        }
        output.push('&');
        output.push_str(piece);
    }
    output
}

fn metadata(row: &str) -> bool {
    let Some((key, _)) = row.split_once(':') else {
        return false;
    };
    matches!(
        key.to_ascii_lowercase().as_str(),
        "[ar"
            | "[al"
            | "[ti"
            | "[offset"
            | "[by"
            | "[au"
            | "[length"
            | "[re"
            | "[ve"
            | "[la"
            | "[tool"
    )
}

pub(super) fn parse(input: &str) -> Result<Vec<Line>> {
    let offset = input
        .lines()
        .filter_map(|row| {
            let (tag, ms) = row.trim().trim_end_matches(']').split_once(':')?;
            if !tag.eq_ignore_ascii_case("[offset") {
                return None;
            }
            ms.trim().parse::<i64>().ok()
        })
        .next_back()
        .unwrap_or(0)
        .clamp(-86_400_000, 86_400_000);
    let mut rows = Vec::new();
    let mut expanded = 0;
    for raw in input.lines() {
        let mut row = raw.trim();
        if row.is_empty() || metadata(row) {
            continue;
        }
        let mut stamps = Vec::new();
        while let Some((tag, tail)) = row.strip_prefix('[').and_then(|v| v.split_once(']')) {
            let Some(ms) = clock(tag, true) else {
                break;
            };
            stamps.push(ms);
            row = tail.trim_start();
        }
        if stamps.is_empty() {
            continue;
        }
        // Multi-stamp lines repeat the same verse. Bound both row count
        // and expansion so a short input can never allocate a huge chorus.
        if rows.len() + stamps.len() > MAX_ROWS
            || row.len().saturating_mul(stamps.len()) > 4_194_304
        {
            return Err(TOO_BIG);
        }
        expanded += row.len() * stamps.len();
        if expanded > 4_194_304 {
            return Err(TOO_BIG);
        }
        let base = stamps[0];
        for stamp in stamps {
            let shift = offset + stamp as i64 - base as i64;
            let at = (stamp as i64 + offset).clamp(0, MAX_TIME as i64) as u64;
            rows.push(enhanced(row, at, shift));
        }
    }
    if rows.is_empty() {
        for row in input.lines().map(str::trim).filter(|s| !metadata(s)) {
            if rows.len() >= MAX_ROWS {
                return Err(TOO_BIG);
            }
            rows.push(Line {
                text: decode(row),
                ..Default::default()
            });
        }
    }
    Ok(rows)
}

fn enhanced(row: &str, ms: u64, shift: i64) -> Line {
    let mut line = Line {
        ms,
        timed: true,
        ..Default::default()
    };
    let mut cursor = 0;
    let mut start = ms;
    let mut stamped = false;
    for (position, _) in row.match_indices('<') {
        // Bound the scan, including when '<' is ordinary sung text.
        let tail = &row[position + 1..];
        let Some(close) = tail.bytes().take(32).position(|b| b == b'>') else {
            continue;
        };
        let Some(time) = clock(&tail[..close], true) else {
            continue;
        };
        if position > cursor {
            line.words.push(Run {
                ms: start,
                text: decode(&row[cursor..position]),
                ..Default::default()
            });
        }
        stamped = true;
        start = (time as i64 + shift).clamp(0, MAX_TIME as i64) as u64;
        cursor = position + close + 2;
    }
    if stamped {
        if cursor < row.len() {
            line.words.push(Run {
                ms: start,
                text: decode(&row[cursor..]),
                ..Default::default()
            });
        } else {
            line.end_ms = start;
        }
        if let Some(first) = line.words.first() {
            line.ms = line.ms.min(first.ms);
        }
        line.text = line
            .words
            .iter()
            .map(|word| word.text.as_str())
            .collect::<String>()
            .trim()
            .to_owned();
    } else {
        line.text = decode(row);
    }
    line
}
