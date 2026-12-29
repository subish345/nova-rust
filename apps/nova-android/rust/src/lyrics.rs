//! Plain and A2 LRC export. Keep UTF-16 throughout: Kotlin syllable offsets
//! index code units, and splitting at a UTF-8 byte offset would corrupt text.
use jni::{
    objects::{JCharArray, JLongArray, JObject},
    sys::{jboolean, jcharArray},
    JNIEnv,
};

struct Word<'a> {
    start: i64,
    end: i64,
    text: &'a [u16],
    // Triples of start time and the two UTF-16 offsets into this word.
    parts: &'a [i64],
}

struct Voice<'a> {
    start: i64,
    end: i64,
    text: &'a [u16],
    words: Vec<Word<'a>>,
}

struct Line<'a> {
    right: bool,
    lead: Voice<'a>,
    answer: Option<Voice<'a>>,
}

// The two slices follow LyricsRust.Input. All lengths are checked before
// slicing. An incompatible payload returns null to the Kotlin fallback.
struct Input<'a> {
    fields: &'a [i64],
    text: &'a [u16],
}

impl<'a> Input<'a> {
    fn field(&mut self) -> Option<i64> {
        let (&value, rest) = self.fields.split_first()?;
        self.fields = rest;
        Some(value)
    }

    fn length(&mut self) -> Option<usize> {
        self.field()?.try_into().ok()
    }

    fn string(&mut self) -> Option<&'a [u16]> {
        let len = self.length()?;
        let (value, rest) = self.text.split_at_checked(len)?;
        self.text = rest;
        Some(value)
    }

    fn voice(&mut self) -> Option<Voice<'a>> {
        let start = self.field()?;
        let end = self.field()?;
        let text = self.string()?;
        let mut words = Vec::new();
        for _ in 0..self.length()? {
            let start = self.field()?;
            let end = self.field()?;
            let text = self.string()?;
            let count = self.length()?.checked_mul(3)?;
            let (parts, rest) = self.fields.split_at_checked(count)?;
            self.fields = rest;
            words.try_reserve(1).ok()?;
            words.push(Word {
                start,
                end,
                text,
                parts,
            });
        }
        Some(Voice {
            start,
            end,
            text,
            words,
        })
    }

    fn lines(mut self) -> Option<Vec<Line<'a>>> {
        let mut lines = Vec::new();
        while !self.fields.is_empty() {
            let right = self.field()? != 0;
            let lead = self.voice()?;
            let answer = if self.field()? == 0 {
                None
            } else {
                Some(self.voice()?)
            };
            lines.try_reserve(1).ok()?;
            lines.push(Line {
                right,
                lead,
                answer,
            });
        }
        self.text.is_empty().then_some(lines)
    }
}

// Kotlin Char.isWhitespace includes JVM space characters and file separators.
pub(super) fn blank(unit: &u16) -> bool {
    matches!(*unit, 9..=13 | 28..=32 | 0xa0 | 0x1680 | 0x2000..=0x200a | 0x2028 | 0x2029 | 0x202f | 0x205f | 0x3000)
}

fn stamp(out: &mut Vec<u16>, time: i64, word: bool) {
    let t = time.max(0);
    let (left, right) = if word { ('<', '>') } else { ('[', ']') };
    let clock = format!(
        "{left}{:02}:{:02}.{:02}{right}",
        t / 60_000,
        t % 60_000 / 1_000,
        t % 1_000 / 10
    );
    out.extend(clock.encode_utf16());
}

impl Line<'_> {
    fn flatten(&self, out: &mut Vec<u16>) {
        let Some(answer) = &self.answer else {
            out.extend_from_slice(self.lead.text);
            return;
        };
        let joined = self
            .lead
            .text
            .iter()
            .copied()
            .chain([32])
            .chain(answer.text.iter().copied());
        let before = out.len();
        out.extend(joined.skip_while(blank));
        while out.len() > before && out.last().is_some_and(blank) {
            out.pop();
        }
    }

    fn enhanced(&self, out: &mut Vec<u16>) -> Option<()> {
        // A backing voice alone cannot supply timings for the lead.
        if self.lead.words.is_empty() {
            self.flatten(out);
            return Some(());
        }
        if self.right {
            out.extend("<R>".encode_utf16());
        }
        let mut previous = self.lead.start;
        let mut end = previous;
        let mut split = false;
        let mut first = true;
        for voice in std::iter::once(&self.lead).chain(&self.answer) {
            if voice.words.is_empty() && !voice.text.iter().all(blank) {
                // Untimed backing vocals are one run at the answer's own stamp.
                out.push(32);
                previous = previous.max(voice.start);
                stamp(out, previous, true);
                out.extend_from_slice(voice.text);
                end = end.max(voice.end);
            }
            for word in &voice.words {
                if !first {
                    out.push(32);
                }
                first = false;
                end = end.max(word.end);
                if word.parts.is_empty() {
                    previous = previous.max(word.start);
                    stamp(out, previous, true);
                    out.extend_from_slice(word.text);
                } else {
                    split = true;
                    for part in word.parts.as_chunks::<3>().0 {
                        let start = usize::try_from(part[1]).ok()?;
                        let stop = usize::try_from(part[2]).ok()?;
                        previous = previous.max(part[0]);
                        stamp(out, previous, true);
                        out.extend_from_slice(word.text.get(start..stop)?);
                    }
                }
            }
        }
        // The space disambiguates a single syllabified word on readback.
        if split {
            out.push(32);
        }
        stamp(out, previous.max(end), true);
        Some(())
    }
}

fn render(enhanced: bool, fields: &[i64], text: &[u16]) -> Option<Vec<u16>> {
    let mut lines = Input { fields, text }.lines()?;
    if enhanced
        && !lines.iter().any(|line| {
            !line.lead.words.is_empty() || line.answer.as_ref().is_some_and(|a| !a.words.is_empty())
        })
    {
        return Some(Vec::new());
    }
    let timed = enhanced || lines.iter().any(|line| line.lead.start > 0);
    if timed {
        lines.sort_by_key(|line| line.lead.start);
    }
    let mut out = Vec::new();
    out.try_reserve_exact(text.len()).ok()?;
    for (index, line) in lines.iter().enumerate() {
        if index > 0 {
            out.push(10);
        }
        if timed {
            stamp(&mut out, line.lead.start, false);
        }
        if enhanced {
            line.enhanced(&mut out)?;
        } else {
            line.flatten(&mut out);
        }
    }
    Some(out)
}

#[no_mangle]
pub extern "system" fn Java_com_music_nova_data_lyrics_LyricsRust_render(
    env: JNIEnv,
    _this: JObject,
    enhanced: jboolean,
    fields: JLongArray,
    text: JCharArray,
) -> jcharArray {
    let run = std::panic::catch_unwind(|| -> Option<jcharArray> {
        let meta_len = usize::try_from(env.get_array_length(&fields).ok()?).ok()?;
        let input_len = usize::try_from(env.get_array_length(&text).ok()?).ok()?;
        let mut meta = Vec::new();
        meta.try_reserve_exact(meta_len).ok()?;
        meta.resize(meta_len, 0i64);
        let mut input = Vec::new();
        input.try_reserve_exact(input_len).ok()?;
        input.resize(input_len, 0u16);
        env.get_long_array_region(&fields, 0, &mut meta).ok()?;
        env.get_char_array_region(&text, 0, &mut input).ok()?;
        let result = render(enhanced != 0, &meta, &input)?;
        let out_len = i32::try_from(result.len()).ok()?;
        let array = env.new_char_array(out_len).ok()?;
        env.set_char_array_region(&array, 0, &result).ok()?;
        Some(array.into_raw())
    });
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncated_or_mismatched_payloads_return_none() {
        assert!(render(false, &[0, 0, 0, 1, 0, 0], &[]).is_none());
        assert!(render(true, &[0, 0, 0, 0, 1, 0, 0, 0, i64::MAX], &[]).is_none());
        assert!(render(true, &[0, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 9, 0], &[]).is_none());
        assert!(render(false, &[], &[1]).is_none());
    }

    #[test]
    fn stable_sort_and_centiseconds() {
        let fields = [
            0, 60_099, 0, 1, 0, 0, 0, -10, 0, 1, 0, 0, 0, -10, 0, 1, 0, 0,
        ];
        let out = render(false, &fields, &[65, 66, 67]).unwrap();
        assert_eq!(
            String::from_utf16(&out).unwrap(),
            "[00:00.00]B\n[00:00.00]C\n[01:00.09]A"
        );
    }

    #[test]
    fn syllables_and_background_share_one_forward_clock() {
        let fields = [
            1, 1000, 2100, 0, 1, // RTL lead, one word
            1100, 1800, 3, 2, // three UTF-16 units, two syllables
            1100, 0, 2, 1400, 2, 3, 1, 1150, 2100, 1,
            0, // untimed answer overlapping the lead
        ];
        let text: Vec<_> = "🟣xy".encode_utf16().collect();
        let out = render(true, &fields, &text).unwrap();
        assert_eq!(
            String::from_utf16(&out).unwrap(),
            "[00:01.00]<R><00:01.10>🟣<00:01.40>x <00:01.40>y <00:02.10>"
        );
    }
}
