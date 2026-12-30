use crate::{Result, State};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::{SystemTime, UNIX_EPOCH};
use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Track {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub genre: Option<String>,
    /// Seconds. Zero indicates that duration is unknown.
    pub duration: f64,
    /// True when the player must use a network connection to play this track.
    pub remote: bool,
}

#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Field {
    #[default]
    All,
    Artist,
    Album,
    Title,
    Genre,
}

pub(crate) struct Catalog {
    tracks: Vec<Track>,
    ids: HashSet<String>,
    avoid_recent: bool,
}

/// Latin accents are folded for keyboard search. Diacritics used in other
/// scripts, including vowel signs, remain part of the search key.
fn fold(value: &str) -> String {
    let mut result = String::with_capacity(value.len());
    let mut latin = false;
    for ch in value.nfkd().flat_map(char::to_lowercase) {
        if is_combining_mark(ch) {
            if !latin {
                result.push(ch);
            }
            continue;
        }
        latin = ch.is_ascii_alphabetic();
        if ch.is_alphanumeric() {
            result.push(ch);
        } else if !result.is_empty() && !result.ends_with(' ') {
            result.push(' ');
        }
    }
    if result.ends_with(' ') {
        result.pop();
    }
    result
}

fn rank(track: &Track, query: &str, field: Field) -> Option<u32> {
    let fields = [
        (
            track.title.as_str(),
            matches!(field, Field::All | Field::Title),
            5,
        ),
        (
            track.artist.as_str(),
            matches!(field, Field::All | Field::Artist),
            4,
        ),
        (
            track.album.as_str(),
            matches!(field, Field::All | Field::Album),
            3,
        ),
        (
            track.genre.as_deref().unwrap_or_default(),
            matches!(field, Field::All | Field::Genre),
            1,
        ),
    ];
    let words: Vec<_> = fields
        .into_iter()
        .filter(|&(_, enabled, _)| enabled)
        .map(|(text, _, weight)| (fold(text), weight))
        .collect();
    let phrase = words
        .iter()
        .map(|(value, weight)| {
            if value == query {
                50 + weight
            } else if value.starts_with(query) {
                25 + weight
            } else {
                0
            }
        })
        .max()
        .unwrap_or(0);
    query.split_whitespace().try_fold(phrase, |sum, token| {
        words
            .iter()
            .filter_map(|(value, weight)| {
                let pos = value.find(token)?;
                let boundary = pos == 0 || value.as_bytes()[pos - 1] == b' ';
                Some(weight + if boundary { 3 } else { 0 })
            })
            .max()
            .map(|score| sum + score)
    })
}

impl Catalog {
    pub(crate) fn new(mut tracks: Vec<Track>, avoid_recent: bool) -> Self {
        let mut ids = HashSet::new();
        tracks.retain(|track| !track.id.is_empty() && ids.insert(track.id.clone()));
        Self {
            tracks,
            ids,
            avoid_recent,
        }
    }

    pub(crate) fn has(&self, id: &str) -> bool {
        self.ids.contains(id)
    }

    pub(crate) fn require(&self, id: &str) -> Result<()> {
        self.has(id)
            .then_some(())
            .ok_or("Track no longer available")
    }

    pub(crate) fn search(&self, query: &str, field: Field) -> Vec<String> {
        let query = fold(query);
        if query.is_empty() {
            return self.tracks.iter().map(|t| t.id.clone()).collect();
        }
        let mut found: Vec<_> = self
            .tracks
            .iter()
            .filter_map(|track| Some((rank(track, &query, field)?, &track.id)))
            .collect();
        found.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
        found.into_iter().map(|(_, id)| id.clone()).collect()
    }

    /// Local daily mix. Bias toward liked artists and genres while keeping
    /// space for unheard tracks, then interleave artists before filling gaps.
    pub(crate) fn recommend(&self, state: &State, autoplay: bool) -> Vec<String> {
        let day = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs()
            / 86_400;
        let liked: HashSet<_> = state.likes.iter().collect();
        let mut excluded: HashSet<_> = state.dislikes.iter().collect();
        if self.avoid_recent {
            excluded.extend(state.history.iter().take(50));
        }
        if autoplay {
            excluded.extend(state.queue.iter().map(|entry| &entry.id));
        }
        // Only continue streaming after the listener has chosen a stream.
        // A local queue and the daily mix must work without connectivity.
        let streaming = autoplay
            && state
                .current()
                .is_some_and(|entry| self.tracks.iter().any(|t| t.id == entry.id && t.remote));
        let mut artists: HashMap<&str, i32> = HashMap::new();
        let mut genres: HashMap<&str, i32> = HashMap::new();
        let mut candidates = Vec::new();
        for track in &self.tracks {
            if excluded.contains(&track.id) && !autoplay {
                continue;
            }
            let plays = state.counts.get(&track.id).copied().unwrap_or(0);
            let seconds = state.listened_ms.get(&track.id).copied().unwrap_or(0) / 1000;
            let signal = if liked.contains(&track.id) { 16 } else { 0 }
                + (plays.min(8) as i32)
                + ((seconds / 120).min(8) as i32);
            if !track.artist.is_empty() {
                *artists.entry(&track.artist).or_default() += signal;
            }
            if let Some(genre) = track.genre.as_deref().filter(|v| !v.is_empty()) {
                *genres.entry(genre).or_default() += signal;
            }
            if !excluded.contains(&track.id) && (!track.remote || streaming) {
                candidates.push((track, signal));
            }
        }
        let mut ranking: Vec<_> = candidates
            .into_iter()
            .map(|(track, signal)| {
                let mut hash = DefaultHasher::new();
                track.id.hash(&mut hash);
                day.hash(&mut hash);
                let variation = (hash.finish() % 19) as i32;
                let artist = artists
                    .get(track.artist.as_str())
                    .copied()
                    .unwrap_or(0)
                    .min(30)
                    / 2;
                let genre = track
                    .genre
                    .as_ref()
                    .and_then(|g| genres.get(g.as_str()))
                    .copied()
                    .unwrap_or(0)
                    .min(32)
                    / 4;
                let fatigue = state
                    .history
                    .iter()
                    .take(12)
                    .position(|id| id == &track.id)
                    .map_or(0, |pos| (12 - pos as i32) * 3);
                let novelty = if state.counts.contains_key(&track.id) {
                    0
                } else {
                    7
                };
                let score = variation + artist + genre + signal / 2 + novelty - fatigue;
                (score, track)
            })
            .collect();
        ranking.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
        let mut picks = Vec::new();
        let mut deferred = Vec::new();
        let mut seen = HashSet::new();
        for (_, track) in ranking {
            if track.artist.is_empty() || seen.insert(&track.artist) {
                picks.push(track.id.clone());
                if picks.len() == 24 {
                    break;
                }
            } else if deferred.len() < 24 {
                deferred.push(track.id.clone());
            }
        }
        picks.extend(deferred.into_iter().take(24 - picks.len()));
        picks
    }
}
