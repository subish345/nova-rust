use crate::state::{Snapshot, MAX_QUEUE};
use crate::{Action, Catalog, Entry, Repeat, Result, State};
use std::collections::HashSet;

impl State {
    fn save_edit(&mut self) {
        self.undo = Some(Snapshot {
            queue: self.queue.clone(),
            index: self.index,
            shuffle: self.shuffle,
        });
    }

    fn edit_done(&mut self, previous: Option<String>) -> bool {
        if previous.as_deref() != self.current().map(|entry| entry.key.as_str()) {
            self.record();
        }
        self.queue.is_empty()
    }

    fn check_position(&self, index: usize) -> Result<()> {
        if index >= self.queue.len() {
            return Err("Queue position no longer available");
        }
        Ok(())
    }

    fn new_entry(&mut self, id: String, pinned: bool) -> Entry {
        Entry {
            key: self.key('q'),
            id,
            pinned,
            rank: None,
        }
    }

    /// Shuffle is a physical permutation. Hardware Next and the visible queue
    /// therefore follow the same sequence. Never reshuffle hand-queued entries.
    fn reorder(&mut self, start: usize, seed: Option<u64>) {
        let mut context = Vec::new();
        for (rank, entry) in self.queue.iter_mut().enumerate() {
            if !self.shuffle {
                entry.rank = Some(rank);
            }
            if rank >= start && !entry.pinned {
                context.push(entry.clone());
            }
        }
        if self.shuffle {
            context.sort_by_key(|entry| entry.rank.unwrap_or(usize::MAX));
        } else {
            let mut rng = seed.map(fastrand::Rng::with_seed).unwrap_or_default();
            rng.shuffle(&mut context);
        }
        let slots = self.queue[start..].iter_mut().filter(|entry| !entry.pinned);
        for (slot, replacement) in slots.zip(context) {
            *slot = replacement;
        }
        self.shuffle = !self.shuffle;
        if !self.shuffle {
            for entry in &mut self.queue {
                entry.rank = None;
            }
        }
    }

    fn start(
        &mut self,
        ids: Vec<String>,
        index: Option<usize>,
        shuffle: bool,
        catalog: &Catalog,
        seed: Option<u64>,
    ) -> Result<()> {
        let selected = index.unwrap_or(0);
        if selected >= ids.len() || !catalog.has(&ids[selected]) {
            return Err("Choose an available track to play");
        }
        if ids.len() > MAX_QUEUE {
            return Err("Select up to 20,000 tracks at a time");
        }
        self.index = ids[..selected].iter().filter(|id| catalog.has(id)).count() as i32;
        self.queue = ids
            .into_iter()
            .filter(|id| catalog.has(id))
            .map(|id| self.new_entry(id, false))
            .collect();
        self.undo = None;
        self.shuffle = false;
        if shuffle {
            // Opening a shuffled album can choose any first song. A selected
            // row always stays current, even when shuffle is also requested.
            let start = index.map(|_| self.index as usize + 1).unwrap_or(0);
            self.reorder(start, seed);
        }
        self.record();
        Ok(())
    }

    fn advance(&mut self, ended: bool, autoplay: bool, catalog: &Catalog) -> bool {
        if self.queue.is_empty() {
            return true;
        }
        if self.repeat == Repeat::One && ended {
            self.record();
            return false;
        }
        let start = self.index as usize + 1;
        let blocked: HashSet<_> = self.dislikes.iter().collect();
        let advance = (start..self.queue.len())
            .chain((0..start).take(if self.repeat == Repeat::All { start } else { 0 }))
            .find(|&i| !blocked.contains(&self.queue[i].id));
        if let Some(pos) = advance {
            self.index = pos as i32;
        } else if autoplay && ended && self.queue.len() < MAX_QUEUE {
            let Some(id) = catalog.recommend(self, true).into_iter().next() else {
                return true;
            };
            let entry = self.new_entry(id, false);
            self.queue.push(entry);
            self.index = self.queue.len() as i32 - 1;
        } else {
            return true;
        }
        self.undo = None;
        self.record();
        false
    }

    pub(crate) fn queue_action(
        &mut self,
        action: Action,
        catalog: &Catalog,
        seed: Option<u64>,
    ) -> Result<bool> {
        use Action::*;
        match action {
            Play {
                ids,
                index,
                shuffle,
            } => self.start(ids, index, shuffle, catalog, seed)?,
            Enqueue { id, next } => {
                catalog.require(&id)?;
                if self.queue.len() >= MAX_QUEUE {
                    return Err("The queue is full");
                }
                self.save_edit();
                let entry = self.new_entry(id, true);
                let position = if next {
                    (self.index + 1) as usize
                } else {
                    self.queue.len()
                };
                self.queue.insert(position, entry);
                if self.index == -1 {
                    self.index = 0;
                }
            }
            Select { index } => {
                self.check_position(index)?;
                self.index = index as i32;
                self.undo = None;
                self.record();
            }
            Next { ended, autoplay } => return Ok(self.advance(ended, autoplay, catalog)),
            Prev => {
                if self.queue.is_empty() {
                    return Ok(true);
                }
                self.index = if self.index == 0 && self.repeat == crate::Repeat::All {
                    self.queue.len() as i32 - 1
                } else {
                    (self.index - 1).max(0)
                };
                self.undo = None;
                self.record();
            }
            Move { from, to } => {
                self.check_position(from)?;
                self.check_position(to)?;
                if from != to {
                    self.save_edit();
                    let current = self.index as usize;
                    let entry = self.queue.remove(from);
                    self.queue.insert(to, entry);
                    self.index = if current == from {
                        to as i32
                    } else if from < current && to >= current {
                        self.index - 1
                    } else if to <= current && from > current {
                        self.index + 1
                    } else {
                        self.index
                    };
                }
            }
            Remove { index } => {
                self.check_position(index)?;
                self.save_edit();
                let previous = self.current().map(|e| e.key.clone());
                self.queue.remove(index);
                if index < self.index as usize || self.index as usize == self.queue.len() {
                    self.index -= 1;
                }
                return Ok(self.edit_done(previous));
            }
            Clear => {
                if self.queue.len() > 1 {
                    self.save_edit();
                    let current = self.queue.remove(self.index as usize);
                    self.queue.clear();
                    self.queue.push(current);
                    self.index = 0;
                }
            }
            Undo => {
                let previous = self.current().map(|e| e.key.clone());
                let snapshot = self.undo.take().ok_or("No queue edit to undo")?;
                self.queue = snapshot.queue;
                self.index = snapshot.index;
                self.shuffle = snapshot.shuffle;
                return Ok(self.edit_done(previous));
            }
            Shuffle => {
                self.save_edit();
                self.reorder((self.index + 1) as usize, seed);
            }
            Repeat => {
                use crate::Repeat::{All, Off, One};
                self.repeat = match self.repeat {
                    Off => All,
                    All => One,
                    One => Off,
                };
            }
            _ => return Err("Unknown queue operation"),
        }
        Ok(false)
    }
}
