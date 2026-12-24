use crate::{sync::playhead, Config, Error};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Track {
    video_id: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    artist: String,
    thumbnail_url: Option<String>,
    duration_ms: Option<u64>,
    #[serde(default)]
    from_autoplay: bool,
}

impl Track {
    fn parse(value: &Value) -> Result<Self, Error> {
        let mut t: Self =
            serde_json::from_value(value.clone()).map_err(|_| Error::invalid("invalid_track"))?;
        if t.video_id.trim().is_empty() || t.video_id.len() > 128 {
            return Err(Error::invalid("invalid_track"));
        }
        t.title = t.title.chars().take(300).collect();
        t.artist = t.artist.chars().take(300).collect();
        t.thumbnail_url = t
            .thumbnail_url
            .filter(|s| s.starts_with("https://") && s.len() <= 1000);
        t.duration_ms = t.duration_ms.filter(|&d| d > 0);
        Ok(t)
    }
}

fn tracks(v: &Value) -> Result<Vec<Track>, Error> {
    v.as_array()
        .ok_or(Error::invalid("invalid_queue"))?
        .iter()
        .map(Track::parse)
        .collect()
}

#[derive(Default)]
pub(crate) struct Playback {
    track: Option<Track>,
    items: Vec<Track>,
    index: Option<usize>,
    queue_seq: u64,
    seq: u64,
    anchor: u64,
    position: u64,
    playing: bool,
    autoplay: bool,
    updated_by: Option<String>,
    updated_at: u64,
    started_by: Option<String>,
    started_by_name: Option<String>,
}

impl Playback {
    pub(crate) fn new(now: u64, autoplay: bool) -> Self {
        Self {
            anchor: now,
            updated_at: now,
            autoplay,
            ..Self::default()
        }
    }

    fn position_at(&self, now: u64) -> u64 {
        playhead(
            self.position,
            self.anchor,
            self.playing,
            now,
            self.track.as_ref().and_then(|t| t.duration_ms),
        )
    }

    fn wire_index(&self) -> i64 {
        self.index.map_or(-1, |i| i as i64)
    }

    pub(crate) fn state(&self, now: u64) -> Value {
        json!({
            "seq":self.seq, "track":self.track,
            "queueSeq":self.queue_seq,"queueIndex":self.wire_index(),"queueLength":self.items.len(),
            "isPlaying":self.playing,"positionMs":self.position,"anchorMs":self.anchor,
            "effectivePositionMs":self.position_at(now),"updatedBy":self.updated_by,
            "updatedAtMs":self.updated_at,"startedBy":self.started_by,
            "startedByName":self.started_by_name,"autoplayEnabled":self.autoplay
        })
    }

    pub(crate) fn queue(&self) -> Value {
        json!({"seq":self.queue_seq, "index":self.wire_index(), "items":self.items})
    }

    fn next_slot(&self) -> usize {
        self.index.map_or(0, |i| i + 1)
    }

    // Explicitly selected copies have priority. Among equidistant matches,
    // prefer a copy ahead of the current position over one already played.
    fn locate(&self, id: &str, explicit: Option<usize>) -> Option<usize> {
        let matches = |&i: &usize| self.items.get(i).is_some_and(|t| t.video_id == id);
        if let Some(i) = explicit.filter(matches) {
            return Some(i);
        }
        let near = explicit.or(self.index).unwrap_or(0);
        (0..self.items.len())
            .filter(matches)
            .min_by_key(|&i| (i.abs_diff(near) != 1, i.abs_diff(near), i < near))
    }

    fn trim(&mut self, max: usize) {
        self.items.truncate(self.next_slot() + max);
        // Keep the active slot and upcoming tracks. Drop oldest history first.
        let excess = self.items.len().saturating_sub(max + 1);
        if excess > 0 {
            self.items.drain(..excess);
            self.index = self.index.map(|i| i - excess);
        }
    }

    fn add(&mut self, frame: &Value, max: usize) -> Result<bool, Error> {
        let mut batch = tracks(&frame["tracks"])?;
        if batch.is_empty() {
            return Err(Error::invalid("no_tracks"));
        }
        let start = self.next_slot();
        let mut ids: HashSet<_> = self.items[start..]
            .iter()
            .map(|t| t.video_id.clone())
            .collect();
        batch.retain(|t| ids.insert(t.video_id.clone()) || !t.from_autoplay);
        if batch.is_empty() {
            return Ok(false);
        }
        let available = max.saturating_sub(self.items.len() - start);
        if available == 0 {
            return Err(Error::invalid("queue_full"));
        }
        batch.truncate(available);
        let at = if frame["playNext"] == true {
            start
        } else {
            self.items.len()
        };
        self.items.splice(at..at, batch);
        self.trim(max);
        Ok(true)
    }

    fn locate_upcoming(&self, frame: &Value) -> Result<usize, Error> {
        let hinted = index(&frame["fromIndex"]);
        let anchor = frame["videoId"].as_str().filter(|s| !s.is_empty());
        (self.next_slot()..self.items.len())
            .filter(|&i| match anchor {
                Some(id) => self.items[i].video_id == id,
                None => hinted == Some(i),
            })
            .min_by_key(|i| i.abs_diff(hinted.unwrap_or(0)))
            .ok_or(Error::invalid("invalid_index"))
    }

    fn edit(&mut self, action: &str, frame: &Value, max: usize) -> Result<bool, Error> {
        match action {
            "setQueue" => {
                self.items = tracks(&frame["queue"])?;
                let hint = index(&frame["queueIndex"]).filter(|&i| i < self.items.len());
                self.index = match &self.track {
                    Some(t) => self.locate(&t.video_id, hint),
                    None => hint,
                };
                self.trim(max);
            }
            "queueAdd" => return self.add(frame, max),
            "queueMove" => {
                let from = self.locate_upcoming(frame)?;
                let to = index(&frame["toIndex"])
                    .filter(|i| (self.next_slot()..self.items.len()).contains(i))
                    .ok_or(Error::invalid("invalid_index"))?;
                if from == to {
                    return Ok(false);
                }
                let item = self.items.remove(from);
                self.items.insert(to, item);
            }
            "queueRemove" => {
                self.items.remove(self.locate_upcoming(frame)?);
            }
            "queueClear" => {
                let first = self.next_slot();
                if first == self.items.len() {
                    return Ok(false);
                }
                self.items.truncate(first);
            }
            _ => return Err(Error::invalid("unknown_action")),
        }
        Ok(true)
    }

    pub(crate) fn touch(&mut self, who: &str, now: u64) {
        self.seq += 1;
        self.updated_at = now;
        self.updated_by = Some(who.into());
    }

    // The room lock covers both resolution of a delta and its application.
    // Returning true requests a full queue frame before the state frame.
    pub(crate) fn apply(
        &mut self,
        frame: &Value,
        who: &str,
        name: &str,
        now: u64,
        cfg: &Config,
    ) -> Result<bool, Error> {
        let action = frame["action"].as_str().unwrap_or_default();
        let position = frame["positionMs"].as_i64().map(|p| p.max(0) as u64);
        let mut changed = false;
        match action {
            "play" | "pause" | "seek" => {
                if action == "seek" && position.is_none() {
                    return Err(Error::invalid("invalid_position"));
                }
                self.position = position.unwrap_or_else(|| self.position_at(now));
                self.playing = action == "play" || (action == "seek" && self.playing);
                self.anchor = now + if self.playing { cfg.lead_ms } else { 0 };
            }
            "setQueue" if frame["isPlaying"].is_boolean() => {
                // Nova extension for replacing the queue and selecting its active
                // song in one control. Plain setQueue still edits only the list.
                let items = tracks(&frame["queue"])?;
                let i = index(&frame["queueIndex"])
                    .filter(|&i| i < items.len())
                    .ok_or(Error::invalid("invalid_index"))?;
                self.track = Some(items[i].clone());
                self.items = items;
                self.index = Some(i);
                self.trim(cfg.max_upcoming);
                self.started_by = Some(who.into());
                self.started_by_name = Some(name.into());
                self.position = position.unwrap_or(0);
                self.playing = frame["isPlaying"] == true;
                self.anchor = now + if self.playing { cfg.lead_ms } else { 0 };
                changed = true;
            }
            "setTrack" | "next" | "previous" => {
                let (track, selected) = if action == "setTrack" {
                    let track = Track::parse(&frame["track"])?;
                    let selected = self.locate(&track.video_id, index(&frame["queueIndex"]));
                    (track, selected)
                } else {
                    let target = if action == "next" {
                        Some(self.next_slot())
                    } else {
                        self.index.and_then(|i| i.checked_sub(1))
                    };
                    let item = target
                        .and_then(|i| self.items.get(i))
                        .ok_or(Error::invalid("end_of_queue"))?;
                    (item.clone(), target)
                };
                changed = selected != self.index;
                self.track = Some(track);
                self.index = selected;
                self.trim(cfg.max_upcoming);
                self.started_by = Some(who.into());
                self.started_by_name = Some(name.into());
                self.position = position.unwrap_or(0);
                self.playing = frame["isPlaying"].as_bool().unwrap_or(true);
                self.anchor = now + if self.playing { cfg.lead_ms } else { 0 };
            }
            "setAutoplay" => {
                self.autoplay = frame["enabled"]
                    .as_bool()
                    .ok_or(Error::invalid("invalid_autoplay"))?
            }
            other => {
                changed = self.edit(other, frame, cfg.max_upcoming)?;
                if !changed {
                    return Ok(false);
                }
            }
        }
        if changed {
            self.queue_seq += 1;
        }
        self.touch(who, now);
        Ok(changed)
    }
}

fn index(value: &Value) -> Option<usize> {
    value.as_u64()?.try_into().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn control(p: &mut Playback, frame: Value) -> bool {
        p.apply(
            &frame,
            "device",
            "A",
            100,
            &Config {
                max_upcoming: 3,
                ..Config::default()
            },
        )
        .unwrap()
    }
    #[test]
    fn changes_are_bounded_and_preserve_history_only_when_room() {
        let mut p = Playback::default();
        control(
            &mut p,
            json!({"action":"setQueue","queue":[{"videoId":"x"},{"videoId":"y"},{"videoId":"x"},{"videoId":"z"}],"queueIndex":0}),
        );
        control(
            &mut p,
            json!({"action":"setTrack","track":{"videoId":"x"},"queueIndex":2}),
        );
        assert_eq!(p.index, Some(2));
        assert_eq!(p.anchor, 450);
        assert!(control(
            &mut p,
            json!({"action":"queueAdd","tracks":[{"videoId":"z","fromAutoplay":true},{"videoId":"y"},{"videoId":"y"},{"videoId":"x"}]})
        ));
        assert_eq!(p.items.len(), 4);
        assert_eq!(p.index, Some(0));
        assert_eq!(p.items[0].video_id, "x");
        assert!(!control(
            &mut p,
            json!({"action":"queueAdd","tracks":[{"videoId":"y","fromAutoplay":true}]})
        ));
        assert_eq!(p.seq, 3);
        assert!(control(
            &mut p,
            json!({"action":"queueMove","videoId":"z","fromIndex":3,"toIndex":2})
        ));
        assert_eq!(p.items[2].video_id, "z");
        assert!(p
            .apply(
                &json!({"action":"queueMove","videoId":"x","toIndex":1}),
                "a",
                "a",
                1,
                &Config::default()
            )
            .is_err());
        control(&mut p, json!({"action":"queueRemove","videoId":"y"}));
        assert_eq!(p.items.len(), 3);
        control(&mut p, json!({"action":"queueClear"}));
        assert_eq!(p.items.len(), 1);
    }
    #[test]
    fn selection_moves_to_next_copy_and_attribution_survives_seek() {
        let mut p = Playback::default();
        control(
            &mut p,
            json!({"action":"setQueue","queue":[{"videoId":"x"},{"videoId":"y"},{"videoId":"x"}],"queueIndex":1}),
        );
        control(&mut p, json!({"action":"setTrack","track":{"videoId":"x"}}));
        assert_eq!(p.index, Some(2));
        p.apply(
            &json!({"action":"seek","positionMs":19}),
            "b",
            "B",
            101,
            &Config::default(),
        )
        .unwrap();
        assert_eq!(p.state(500)["effectivePositionMs"], 68);
        assert_eq!(p.state(500)["startedByName"], "A");
        assert_eq!(p.state(500)["updatedBy"], "b");
        assert!(p.state(500).get("queue").is_none());
        control(&mut p, json!({"action":"previous"}));
        assert_eq!(p.index, Some(1));
        control(&mut p, json!({"action":"next"}));
        assert_eq!(p.index, Some(2));
    }
}
