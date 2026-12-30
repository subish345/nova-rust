use crate::{Action, Catalog, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

pub(crate) const MAX_QUEUE: usize = 20_000;
const MAX_HISTORY: usize = 500;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub key: String,
    pub id: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pinned: bool,
    /// Position in the unshuffled context. Manually queued songs stay pinned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) rank: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct Playlist {
    pub id: String,
    pub name: String,
    pub tracks: Vec<String>,
}

fn empty_index() -> i32 {
    -1
}

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct Snapshot {
    pub queue: Vec<Entry>,
    pub index: i32,
    pub shuffle: bool,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct State {
    pub queue: Vec<Entry>,
    pub index: i32,
    pub repeat: Repeat,
    pub shuffle: bool,
    pub likes: Vec<String>,
    pub dislikes: Vec<String>,
    pub playlists: Vec<Playlist>,
    pub history: Vec<String>,
    pub counts: BTreeMap<String, u32>,
    pub listened_ms: BTreeMap<String, u64>,
    pub(crate) serial: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) undo: Option<Snapshot>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            queue: Vec::new(),
            index: empty_index(),
            repeat: Repeat::default(),
            shuffle: false,
            likes: Vec::new(),
            dislikes: Vec::new(),
            playlists: Vec::new(),
            history: Vec::new(),
            counts: BTreeMap::new(),
            listened_ms: BTreeMap::new(),
            serial: 0,
            undo: None,
        }
    }
}

fn clean_queue(queue: &mut Vec<Entry>, index: &mut i32, catalog: &Catalog) {
    // Re-anchor by identity when a removable device or a single file vanishes.
    // If the current entry disappeared, prefer its next surviving neighbor.
    let mut seen = HashSet::new();
    let mut before = 0usize;
    let mut pos = 0;
    queue.retain(|entry| {
        let keep =
            catalog.has(&entry.id) && !entry.key.is_empty() && seen.insert(entry.key.clone());
        if pos < *index && keep {
            before += 1;
        }
        pos += 1;
        keep
    });
    queue.truncate(MAX_QUEUE);
    *index = (before as i32).min(queue.len() as i32 - 1);
}

fn checked_name(name: String) -> Result<String> {
    let value = name.trim();
    if value.is_empty() || value.chars().count() > 100 || value.chars().any(char::is_control) {
        return Err("Enter a playlist name between 1 and 100 characters");
    }
    Ok(value.to_owned())
}

impl State {
    pub fn current(&self) -> Option<&Entry> {
        self.queue.get(self.index as usize)
    }

    pub fn can_undo(&self) -> bool {
        self.undo.is_some()
    }

    pub(crate) fn reconcile(&mut self, catalog: &Catalog) {
        clean_queue(&mut self.queue, &mut self.index, catalog);
        if let Some(snapshot) = &mut self.undo {
            clean_queue(&mut snapshot.queue, &mut snapshot.index, catalog);
        }
        self.likes.retain(|id| catalog.has(id));
        self.dislikes.retain(|id| catalog.has(id));
        self.history.retain(|id| catalog.has(id));
        self.history.truncate(MAX_HISTORY);
        for list in &mut self.playlists {
            list.tracks.retain(|id| catalog.has(id));
        }
        self.counts.retain(|id, _| catalog.has(id));
        self.listened_ms.retain(|id, _| catalog.has(id));

        // The counter can be absent in restored snapshots. Include the undo
        // buffer in case it contains the most recently allocated entry.
        let highest = self
            .queue
            .iter()
            .chain(self.undo.iter().flat_map(|snap| snap.queue.iter()))
            .map(|entry| entry.key.as_str())
            .chain(self.playlists.iter().map(|list| list.id.as_str()))
            .filter_map(|key| key.get(1..)?.parse::<u64>().ok())
            .max()
            .unwrap_or_default();
        self.serial = self.serial.max(highest);
    }

    pub(crate) fn key(&mut self, prefix: char) -> String {
        self.serial = self.serial.wrapping_add(1);
        format!("{prefix}{}", self.serial)
    }

    pub(crate) fn record(&mut self) {
        if let Some(entry) = self.current() {
            let id = entry.id.clone();
            let count = self.counts.entry(id.clone()).or_default();
            *count = count.saturating_add(1);
            self.history.insert(0, id);
            self.history.truncate(MAX_HISTORY);
        }
    }

    fn playlist(&mut self, id: &str) -> Result<&mut Playlist> {
        self.playlists
            .iter_mut()
            .find(|list| list.id == id)
            .ok_or("Playlist not found")
    }

    pub(crate) fn update(
        &mut self,
        action: Action,
        catalog: &Catalog,
        seed: Option<u64>,
    ) -> Result<bool> {
        use Action::*;
        match action {
            Init => (),
            Like { ref id } | Dislike { ref id } => {
                catalog.require(id)?;
                let (active, opposite) = if matches!(action, Like { .. }) {
                    (&mut self.likes, &mut self.dislikes)
                } else {
                    (&mut self.dislikes, &mut self.likes)
                };
                opposite.retain(|other| other != id);
                if let Some(index) = active.iter().position(|other| other == id) {
                    active.remove(index);
                } else {
                    active.insert(0, id.clone());
                }
            }
            Create { name, mut ids } => {
                let name = checked_name(name)?;
                ids.retain(|id| catalog.has(id));
                let id = self.key('p');
                self.playlists.push(Playlist {
                    id,
                    name,
                    tracks: ids,
                });
            }
            Delete { playlist } => {
                self.playlist(&playlist)?;
                self.playlists.retain(|list| list.id != playlist);
            }
            Rename { playlist, name } => self.playlist(&playlist)?.name = checked_name(name)?,
            Add { playlist, id } => {
                catalog.require(&id)?;
                self.playlist(&playlist)?.tracks.push(id);
            }
            Drop { playlist, index } => {
                let list = self.playlist(&playlist)?;
                if index >= list.tracks.len() {
                    return Err("Track not found in playlist");
                }
                list.tracks.remove(index);
            }
            MovePlaylist { playlist, from, to } => {
                let list = self.playlist(&playlist)?;
                if from >= list.tracks.len() || to >= list.tracks.len() {
                    return Err("Track not found in playlist");
                }
                let id = list.tracks.remove(from);
                list.tracks.insert(to, id);
            }
            Listen { id, ms } => {
                catalog.require(&id)?;
                let total = self.listened_ms.entry(id).or_default();
                *total = total.saturating_add(ms);
            }
            ClearHistory => self.history.clear(),
            ResetStats => {
                self.counts.clear();
                self.listened_ms.clear();
                self.history.clear();
            }
            action => return self.queue_action(action, catalog, seed),
        }
        Ok(false)
    }
}
