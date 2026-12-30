//! The playback snapshot is owned by the host. These operations never touch a
//! shared session, device, database, network, or platform audio callback.
mod catalog;
pub mod lyrics;
mod queue;
mod state;

pub use catalog::{Field, Track};
pub use lyrics::Line;
pub use state::{Entry, Playlist, Repeat, State};

use catalog::Catalog;
use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Request {
    pub state: Option<State>,
    pub tracks: Vec<Track>,
    pub action: Action,
    pub query: String,
    pub field: Field,
    #[serde(rename = "avoidRecent")]
    pub avoid_recent: bool,
    /// For replaying a specific shuffle in tests or on another device.
    pub seed: Option<u64>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Action {
    #[default]
    Init,
    Play {
        ids: Vec<String>,
        index: Option<usize>,
        #[serde(default)]
        shuffle: bool,
    },
    Enqueue {
        id: String,
        #[serde(default)]
        next: bool,
    },
    Select {
        index: usize,
    },
    Next {
        #[serde(default)]
        ended: bool,
        #[serde(default)]
        autoplay: bool,
    },
    Prev,
    Move {
        from: usize,
        to: usize,
    },
    Remove {
        index: usize,
    },
    Clear,
    Undo,
    Shuffle,
    Repeat,
    Like {
        id: String,
    },
    Dislike {
        id: String,
    },
    Create {
        name: String,
        #[serde(default)]
        ids: Vec<String>,
    },
    Delete {
        playlist: String,
    },
    Rename {
        playlist: String,
        name: String,
    },
    Add {
        playlist: String,
        id: String,
    },
    Drop {
        playlist: String,
        index: usize,
    },
    MovePlaylist {
        playlist: String,
        from: usize,
        to: usize,
    },
    Listen {
        id: String,
        ms: u64,
    },
    ClearHistory,
    ResetStats,
    Lyrics {
        text: String,
    },
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Response {
    pub state: State,
    pub stopped: bool,
    pub can_undo: bool,
    pub results: Vec<String>,
    pub picks: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lines: Option<Vec<Line>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<&'static str>,
}

type Result<T> = std::result::Result<T, &'static str>;

pub fn apply(request: Request) -> Response {
    let mut state = request.state.unwrap_or_default();
    let catalog = Catalog::new(request.tracks, request.avoid_recent);
    state.reconcile(&catalog);
    let mut stopped = false;
    let mut lines = None;
    let result = match request.action {
        Action::Lyrics { text } => lyrics::parse(&text).map(|v| lines = Some(v)),
        action => state
            .update(action, &catalog, request.seed)
            .map(|end| stopped = end),
    };
    Response {
        can_undo: state.can_undo(),
        results: catalog.search(&request.query, request.field),
        picks: catalog.recommend(&state, false),
        stopped,
        state,
        lines,
        error: result.err(),
    }
}

/// The same entry point is used from JNI and Tauri. Malformed JSON does not
/// produce a replacement snapshot, so clients cannot overwrite saved data with
/// defaults when an old or corrupt message fails to deserialize.
pub fn dispatch(input: &str) -> String {
    let Ok(request) = serde_json::from_str::<Request>(input) else {
        return r#"{"error":"Invalid playback request"}"#.to_owned();
    };
    serde_json::to_string(&apply(request))
        .unwrap_or_else(|_| r#"{"error":"Playback response could not be encoded"}"#.to_owned())
}
