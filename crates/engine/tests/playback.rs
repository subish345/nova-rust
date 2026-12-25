use nova_engine::{apply, dispatch, Action, Request, Track};
use serde_json::{json, Value};
use std::collections::HashSet;

fn catalog() -> Value {
    json!([
        {"id":"a", "title":"Dawn", "artist":"Árni", "album":"Night", "genre":"Folk"},
        {"id":"b", "title":"Dawn Chorus", "artist":"Katee", "album":"Night", "genre":"Folk"},
        {"id":"c", "title":"A night", "artist":"Bri", "album":"Dawn"},
        {"id":"d", "title":"声", "artist":"朝"},
        {"id":"e", "title":"نشيد", "album":"الوقت"},
        {"id":"f", "title":"ലോകം", "artist":"മലയാളം"}
    ])
}

fn run(request: Value) -> Value {
    serde_json::from_str(&dispatch(&request.to_string())).unwrap()
}

fn command(prev: &Value, action: Value) -> Value {
    let response =
        run(json!({"tracks":catalog(), "state":prev["state"], "action":action, "seed":81}));
    assert!(response["error"].is_null(), "{response}");
    response
}

fn initial() -> Value {
    command(
        &Value::Null,
        json!({"type":"play","ids":["a","b","a","d","e","f"],"index":2}),
    )
}

#[test]
fn null_and_invalid_inputs() {
    let empty = run(json!({"state":null,"action":{"type":"init"}}));
    assert_eq!(empty["state"]["index"], -1);
    assert_eq!(empty["state"]["repeat"], "off");
    assert_eq!(empty["state"]["likes"], json!([]));
    assert_eq!(empty["state"]["counts"], json!({}));
    assert_eq!(empty["canUndo"], false);
    for input in ["{", r#"{"action":{"type":"oops"}}"#, r#"{"state":"oops"}"#] {
        let reply: Value = serde_json::from_str(&dispatch(input)).unwrap();
        assert!(reply["error"].is_string());
        assert!(reply.get("state").is_none());
    }
}

#[test]
fn duplicates_have_different_keys_and_all_moves_follow_the_current_entry() {
    let response = initial();
    let queue = &response["state"]["queue"];
    assert_ne!(queue[0]["key"], queue[2]["key"]);
    for from in 0..6 {
        for to in 0..6 {
            let edited = command(&response, json!({"type":"move","from":from,"to":to}));
            let state = &edited["state"];
            assert_eq!(state["queue"][to], queue[from]);
            let i = state["index"].as_u64().unwrap() as usize;
            assert_eq!(state["queue"][i]["key"], queue[2]["key"]);
            assert_eq!(state["history"], json!(["a"]));
            if from != to {
                let undo = command(&edited, json!({"type":"undo"}));
                assert_eq!(undo["state"], response["state"]);
            }
        }
    }
}

#[test]
fn invalid_edits_are_transactional() {
    let response = initial();
    for action in [
        json!({"type":"move","from":1,"to":999}),
        json!({"type":"select","index":55}),
        json!({"type":"remove","index":55}),
        json!({"type":"play","ids":["a","missing"],"index":1}),
        json!({"type":"enqueue","id":"missing"}),
        json!({"type":"create","name":"  "}),
        json!({"type":"undo"}),
    ] {
        let reply = run(json!({"tracks":catalog(),"action":action,"state":response["state"]}));
        assert!(reply["error"].is_string());
        assert_eq!(reply["state"], response["state"]);
    }
}

#[test]
fn repeat_one_applies_only_on_natural_end() {
    let one = command(
        &command(&initial(), json!({"type":"repeat"})),
        json!({"type":"repeat"}),
    );
    assert_eq!(one["state"]["repeat"], "one");
    let again = command(&one, json!({"type":"next","ended":true}));
    assert_eq!(again["state"]["index"], 2);
    assert_eq!(again["state"]["history"], json!(["a", "a"]));
    assert_eq!(again["state"]["counts"], json!({"a":2}));
    let next = command(&again, json!({"type":"next"}));
    assert_eq!(next["state"]["index"], 3);
    let prev = command(&next, json!({"type":"prev"}));
    let off = command(&prev, json!({"type":"repeat"}));
    assert_eq!(off["state"]["repeat"], "off");
    assert_eq!(off["state"]["index"], 2);
}

#[test]
fn terminal_stop_repeat_all_and_disliked_tracks() {
    let last = command(&initial(), json!({"type":"select","index":5}));
    let terminal = command(&last, json!({"type":"next","ended":true}));
    assert_eq!(terminal["stopped"], true);
    assert_eq!(terminal["state"], last["state"]);
    let cycle = command(&last, json!({"type":"repeat"}));
    let first = command(&cycle, json!({"type":"next","ended":true}));
    assert_eq!(first["state"]["index"], 0);
    let prev = command(&first, json!({"type":"prev"}));
    assert_eq!(prev["state"]["index"], 5);
    let veto = command(&cycle, json!({"type":"dislike","id":"a"}));
    let next = command(&veto, json!({"type":"next"}));
    assert_eq!(next["state"]["index"], 1);
    assert!(!next["picks"].as_array().unwrap().contains(&json!("a")));
    let liked = command(&next, json!({"type":"like","id":"a"}));
    assert_eq!(liked["state"]["dislikes"], json!([]));
    assert_eq!(liked["state"]["likes"], json!(["a"]));
}

#[test]
fn autoplay_never_appends_an_existing_identity() {
    let last = command(&initial(), json!({"type":"select","index":5}));
    let auto = command(&last, json!({"type":"next","ended":true,"autoplay":true}));
    assert_eq!(auto["state"]["index"], 6);
    assert_eq!(auto["state"]["queue"][6]["id"], "c");
    let terminal = command(&auto, json!({"type":"next","ended":true,"autoplay":true}));
    assert_eq!(terminal["stopped"], true);
}

#[test]
fn toggling_shuffle_keeps_pins_and_undo_restores_order() {
    let state = command(&initial(), json!({"type":"enqueue","id":"c","next":true}));
    let before = &state["state"]["queue"];
    let shuffled = command(&state, json!({"type":"shuffle"}));
    for pos in 0..4 {
        assert_eq!(shuffled["state"]["queue"][pos]["key"], before[pos]["key"]);
    }
    assert_eq!(shuffled["state"]["queue"][3]["id"], "c");
    assert_eq!(shuffled["state"]["shuffle"], true);
    let restored = command(&shuffled, json!({"type":"shuffle"}));
    assert_eq!(restored["state"]["queue"], *before);
    let undo = command(&restored, json!({"type":"undo"}));
    assert_eq!(undo["state"]["queue"], shuffled["state"]["queue"]);
    assert_eq!(undo["canUndo"], false);
}

#[test]
fn clear_and_remove_only_item() {
    let start = initial();
    let clear = command(&start, json!({"type":"clear"}));
    assert_eq!(clear["state"]["queue"], json!([start["state"]["queue"][2]]));
    assert_eq!(clear["state"]["index"], 0);
    let removed = command(&clear, json!({"type":"remove","index":0}));
    assert_eq!(removed["state"]["index"], -1);
    assert_eq!(removed["stopped"], true);
    let undo = command(&removed, json!({"type":"undo"}));
    assert_eq!(undo["state"]["index"], 0);
    assert_eq!(undo["state"]["counts"]["a"], 2);
}

#[test]
fn rescan_reconciles_missing_tracks_and_repairs_an_invalid_index() {
    let playing = initial();
    let rescanned = run(json!({"tracks":[{"id":"d"},{"id":"f"}],"state":playing["state"]}));
    assert_eq!(rescanned["state"]["index"], 0);
    assert_eq!(rescanned["state"]["queue"][0]["id"], "d");
    assert_eq!(rescanned["state"]["history"], json!([]));
    let mut state = playing["state"].clone();
    state["index"] = json!(9999);
    state["queue"][0]["key"] = state["queue"][2]["key"].clone();
    let repaired = run(json!({"tracks":catalog(),"state":state}));
    assert_eq!(repaired["state"]["index"], 4);
}

#[test]
fn playlists_preserve_duplicates_and_allow_position_based_edits() {
    let list = command(
        &Value::Null,
        json!({"type":"create","name":"  Evening  ","ids":["d","a","d"]}),
    );
    let id = &list["state"]["playlists"][0]["id"];
    assert_eq!(list["state"]["playlists"][0]["name"], "Evening");
    let add = command(&list, json!({"type":"add","playlist":id,"id":"b"}));
    let moved = command(
        &add,
        json!({"type":"movePlaylist","playlist":id,"from":3,"to":0}),
    );
    let dropped = command(&moved, json!({"type":"drop","playlist":id,"index":1}));
    assert_eq!(
        dropped["state"]["playlists"][0]["tracks"],
        json!(["b", "a", "d"])
    );
    let renamed = command(
        &dropped,
        json!({"type":"rename","playlist":id,"name":"Night"}),
    );
    assert_eq!(renamed["state"]["playlists"][0]["name"], "Night");
    let deleted = command(&renamed, json!({"type":"delete","playlist":id}));
    assert_eq!(deleted["state"]["playlists"], json!([]));
}

#[test]
fn search_supports_unicode_accents_and_fields() {
    for (text, field, expected) in [
        ("Dawn", "all", json!(["a", "c", "b"])),
        ("ArNi", "artist", json!(["a"])),
        ("night", "title", json!(["c"])),
        ("night", "album", json!(["a", "b"])),
        ("dawn KAtee", "all", json!(["b"])),
        ("folk", "genre", json!(["a", "b"])),
        ("朝", "artist", json!(["d"])),
        ("نشيد", "all", json!(["e"])),
        ("ലോകം", "title", json!(["f"])),
    ] {
        let response = run(json!({"query":text,"field":field,"tracks":catalog()}));
        assert_eq!(response["results"], expected, "query {text}, field {field}");
    }
}

#[test]
fn listening_time_counts_and_history_have_independent_semantics() {
    let played = initial();
    let mut current = played;
    for _ in 0..5 {
        current = command(&current, json!({"type":"listen","id":"a","ms":1000}));
    }
    let cleared = command(&current, json!({"type":"clearHistory"}));
    assert_eq!(cleared["state"]["history"], json!([]));
    assert_eq!(cleared["state"]["counts"]["a"], 1);
    assert_eq!(cleared["state"]["listenedMs"]["a"], 5000);
    let reset = command(&cleared, json!({"type":"resetStats"}));
    assert_eq!(reset["state"]["counts"], json!({}));
    assert_eq!(reset["state"]["listenedMs"], json!({}));
}

#[test]
fn randomized_transport_preserves_index_and_identity_invariants() {
    let tracks: Vec<Track> = serde_json::from_value(catalog()).unwrap();
    let mut session = None;
    let mut rng = fastrand::Rng::with_seed(7);
    for _ in 0..3000 {
        let i = rng.usize(0..8);
        let id = tracks[rng.usize(0..tracks.len())].id.clone();
        let action = match rng.u8(0..14) {
            0 => Action::Play {
                ids: tracks.iter().map(|track| track.id.clone()).collect(),
                index: Some(i),
                shuffle: rng.bool(),
            },
            1 => Action::Enqueue {
                id,
                next: rng.bool(),
            },
            2 => Action::Prev,
            3 => Action::Next {
                ended: rng.bool(),
                autoplay: rng.bool(),
            },
            4 => Action::Select { index: i },
            5 => Action::Repeat,
            6 => Action::Shuffle,
            7 => Action::Clear,
            8 => Action::Remove { index: i },
            9 => Action::Move {
                from: i,
                to: rng.usize(0..8),
            },
            10 => Action::Dislike { id },
            11 => Action::Like { id },
            12 => Action::Undo,
            _ => Action::Init,
        };
        let result = apply(Request {
            state: session,
            tracks: tracks.clone(),
            action,
            seed: Some(42),
            ..Default::default()
        });
        let state = result.state;
        assert_eq!(state.queue.is_empty(), state.index == -1);
        assert_eq!(state.current().is_some(), !state.queue.is_empty());
        assert!(state.history.len() <= 500);
        let keys: HashSet<_> = state.queue.iter().map(|entry| &entry.key).collect();
        assert_eq!(keys.len(), state.queue.len());
        session = Some(state);
    }
}

#[test]
fn streaming_is_searchable_but_never_starts_after_a_local_queue() {
    let tracks = json!([
        {"id":"local","title":"Demo"},
        {"id":"remote","remote":true,"title":"Morning Mood","artist":"Grieg"}
    ]);
    let start = run(
        json!({"tracks":tracks,"query":"grieg morning","action":{"type":"play","ids":["local"],"index":0}}),
    );
    assert_eq!(start["results"], json!(["remote"]));
    assert_eq!(start["picks"], json!(["local"]));
    let end = run(
        json!({"tracks":tracks,"state":start["state"],"action":{"type":"next","ended":true,"autoplay":true}}),
    );
    assert_eq!(end["stopped"], true);
    assert_eq!(end["state"]["queue"].as_array().unwrap().len(), 1);
}

#[test]
fn avoid_recent_keeps_history_searchable() {
    let result = run(
        json!({"tracks":catalog(),"state":{"history":["a","b"]},"avoidRecent":true,"query":"dawn","action":{"type":"init"}}),
    );
    assert!(result["results"].as_array().unwrap().contains(&json!("a")));
    assert!(!result["picks"].as_array().unwrap().contains(&json!("a")));
}
