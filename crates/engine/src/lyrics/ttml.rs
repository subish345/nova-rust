use super::{clock, seconds, Line, Run, INVALID, MAX_ROWS, MAX_TIME, TOO_BIG};
use crate::Result;
use roxmltree::{Document, Node, ParsingOptions};

fn time(value: &str) -> Option<u64> {
    let value = value.trim();
    let ms = if value.contains(':') {
        clock(value, false)?
    } else if let Some(v) = value.strip_suffix("ms") {
        seconds(v)? / 1000
    } else if let Some(v) = value.strip_suffix('m') {
        seconds(v)? * 60
    } else if let Some(v) = value.strip_suffix('h') {
        seconds(v)? * 3600
    } else {
        seconds(value.trim_end_matches('s'))?
    };
    (ms <= MAX_TIME).then_some(ms)
}

fn end(node: Node<'_, '_>, ms: u64) -> u64 {
    node.attribute("end")
        .and_then(time)
        .or_else(|| node.attribute("dur").and_then(time).map(|dur| ms + dur))
        .unwrap_or_default()
}

pub(super) fn parse(input: &str) -> Result<Vec<Line>> {
    let limits = ParsingOptions {
        allow_dtd: false,
        nodes_limit: 60_000,
        entity_resolver: None,
    };
    let doc = Document::parse_with_options(input, limits).map_err(|_| INVALID)?;
    let mut rows = Vec::new();
    for node in doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "p")
    {
        if rows.len() >= MAX_ROWS {
            return Err(TOO_BIG);
        }
        let mut row = Row::default();
        let begin = node.attribute("begin").and_then(time);
        row.visit(node, false, None, 0)?;
        let mut line = row.lead.into_line(begin, node);
        if !row.back.words.is_empty() {
            line.background = Some(Box::new(row.back.into_line(None, node)));
        }
        rows.push(line);
    }
    if rows.is_empty() {
        Err(INVALID)
    } else {
        Ok(rows)
    }
}

#[derive(Default)]
struct Voice {
    words: Vec<Run>,
    first: Option<u64>,
    gap: bool,
}

impl Voice {
    fn push(&mut self, raw: &str, timing: Option<(u64, u64)>) {
        if raw.trim().is_empty() {
            self.gap |= !raw.contains(['\r', '\n']);
            return;
        }
        if self.gap || raw.starts_with(char::is_whitespace) {
            if let Some(last) = self.words.last_mut() {
                last.text.push(' ');
            }
        }
        self.gap = raw.ends_with(char::is_whitespace);
        let text = raw.split_whitespace().collect::<Vec<_>>().join(" ");
        let (ms, end_ms) = if let Some((start, stop)) = timing {
            self.first.get_or_insert(start);
            (start, stop)
        } else {
            (self.words.last().map_or(0, |last| last.end_ms), 0)
        };
        self.words.push(Run { ms, end_ms, text });
    }

    fn into_line(self, begin: Option<u64>, node: Node<'_, '_>) -> Line {
        let ms = begin.or(self.first).unwrap_or_default();
        let text = self.words.iter().map(|word| word.text.as_str()).collect();
        Line {
            ms,
            text,
            words: if self.first.is_some() {
                self.words
            } else {
                Vec::new()
            },
            end_ms: end(node, ms),
            timed: begin.is_some() || self.first.is_some(),
            background: None,
        }
    }
}

#[derive(Default)]
struct Row {
    lead: Voice,
    back: Voice,
}

impl Row {
    fn visit(
        &mut self,
        node: Node<'_, '_>,
        mut background: bool,
        mut timing: Option<(u64, u64)>,
        depth: usize,
    ) -> Result<()> {
        if depth > 48 {
            return Err(INVALID);
        }
        if node.is_element() {
            match node
                .attributes()
                .find(|attr| attr.name() == "role")
                .map(|attr| attr.value())
            {
                Some("x-translation" | "x-roman" | "x-romanization") => return Ok(()),
                Some("x-bg") => background = true,
                _ => (),
            }
            if depth > 0 {
                match node.tag_name().name() {
                    "p" => return Err(INVALID),
                    "br" => {
                        if background {
                            self.back.gap = true;
                        } else {
                            self.lead.gap = true;
                        }
                    }
                    _ => {
                        if let Some(ms) = node.attribute("begin").and_then(time) {
                            timing = Some((ms, end(node, ms)));
                        }
                    }
                }
            }
            for child in node.children() {
                self.visit(child, background, timing, depth + 1)?;
            }
        } else if node.is_text() {
            let dest = if background {
                &mut self.back
            } else {
                &mut self.lead
            };
            dest.push(node.text().unwrap_or_default(), timing);
        }
        Ok(())
    }
}
