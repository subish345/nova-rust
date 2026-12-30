use super::*;
use std::path::PathBuf;

fn player() -> Player {
    let mut p = Player::default();
    p.configure(48_000, 2);
    p.command(json!({
        "op":"play", "index":0, "playing":true, "position":0,
        "tracks":[
            {"src":"demo/1.mp3","duration":74,"title":"Soft Bloom"},
            {"src":"demo/2.mp3","duration":60,"title":"In Motion"}
        ]
    }))
    .unwrap();
    p
}

fn frames(p: &mut Player, count: usize) -> Vec<Frame> {
    let stop = Instant::now() + Duration::from_secs(5);
    let mut out = Vec::new();
    while out.len() < count && p.playing {
        assert!(Instant::now() < stop, "Decoder stalled");
        p.prefetch();
        for _ in 0..(count - out.len()).min(256) {
            if let Some(sample) = p.render() {
                out.push(sample);
            } else {
                thread::sleep(Duration::from_millis(1));
                break;
            }
        }
    }
    assert!(p.error.is_none(), "{:?}", p.error);
    out
}

#[test]
fn real_decoders_seek_and_run_at_two_speeds() {
    let mut p = player();
    for i in 1..=6 {
        p.command(json!({"op":"play","tracks":[{"src":format!("demo/{i}.mp3")}],"position":10,"playing":true})).unwrap();
        p.command(json!({"op":"speed","value":2})).unwrap();
        let pcm = frames(&mut p, 12_000);
        assert!(pcm.iter().flatten().any(|v| v.abs() > 0.001));
        assert!((p.position - 10.5).abs() < 0.0001);
        assert_eq!(p.status()["rate"], 48_000);
        assert_eq!(p.status()["channels"], 2);
        assert!(p.status()["decoder"].is_string());
        assert!(p.status()["bitrate"].as_u64().unwrap() > 1000);
        assert!(p.status()["duration"].as_f64().unwrap() >= 59.);
        p.command(json!({"op":"seek","position":5.5})).unwrap();
        p.command(json!({"op":"speed","value":0.5})).unwrap();
        assert_eq!(frames(&mut p, 12_000).len(), 12_000);
        assert!((p.position - 5.625).abs() < 0.0001);
    }
}

#[test]
fn playlist_edit_keeps_current_audio_and_updates_next() {
    let mut p = player();
    frames(&mut p, 100);
    p.command(json!({"op":"play","index":1,"tracks":[{"src":"demo/4.mp3"},{"src":"demo/1.mp3"},{"src":"demo/3.mp3"}],"position":0})).unwrap();
    assert_eq!(p.current.as_ref().unwrap().index, 1);
    assert_eq!(p.following(), Some(2));
    assert!(p.position > 0.);
    assert!(p.next.is_none());
    p.command(json!({"op":"repeat","mode":"one"})).unwrap();
    assert_eq!(p.following(), Some(1));
    p.command(json!({"op":"play","tracks":[]})).unwrap();
    assert_eq!(p.status()["index"], -1);
    assert!(!p.playing);
}

#[test]
fn transition_consumes_incoming_track_only_during_overlap() {
    for fade in [0., 0.2] {
        let mut p = player();
        p.command(json!({"op":"crossfade","value":fade})).unwrap();
        p.command(json!({"op":"seek","position":73.5})).unwrap();
        p.prefetch();
        p.next.as_mut().unwrap().prime_fixture(24_000);
        let pcm = frames(&mut p, 33_600);
        assert_eq!(pcm.len(), 33_600);
        assert_eq!(p.index, 1);
        assert!((p.position - (0.2 + fade)).abs() < 0.035, "{}", p.position);
        assert!(p.playing);
    }
}

#[test]
fn deadline_and_end_of_song_stop_without_autoplay() {
    let mut p = player();
    p.command(json!({"op":"timer","seconds":60})).unwrap();
    p.check_deadline(Instant::now() + Duration::from_secs(61));
    assert!(!p.playing);
    p.command(json!({"op":"resume"})).unwrap();
    p.command(json!({"op":"seek","position":73.9})).unwrap();
    p.command(json!({"op":"timer","seconds":-1})).unwrap();
    let pcm = frames(&mut p, 16_000);
    assert!(pcm.len() < 16_000 && !pcm.is_empty());
    assert!(!p.playing);
    assert!(!p.ended);
    assert_eq!(p.index, 0);
    assert_eq!(p.status()["timer"], 0.);
}

#[test]
fn rejects_invalid_sources_and_attributes() {
    let mut p = player();
    assert!(p.command(json!({"op":"eq","gains":[0]})).is_err());
    assert!(p.command(json!({"op":"timer","seconds":"off"})).is_err());
    p.command(json!({"op":"speed","value":-1})).unwrap();
    assert_eq!(p.speed, 0.5);
    p.command(json!({"op":"crossfade","value":30})).unwrap();
    assert_eq!(p.crossfade, 12.);
    for src in [
        "http://example.invalid/song.mp3",
        "https://name:pass@example.invalid/",
    ] {
        let feed = decode::Feed::new(src.into(), 0.);
        let error = feed
            .blocks
            .recv_timeout(Duration::from_secs(5))
            .unwrap()
            .unwrap_err();
        assert_eq!(error, "Use a public HTTPS audio URL");
    }
}

#[test]
fn paused_transport_does_not_open_output_or_download() {
    fn assert_thread_safe<T: Send + Sync>() {}
    assert_thread_safe::<Audio>();
    let audio = Audio::new();
    audio.request(json!({"op":"play","index":0,"tracks":[{"src":"https://example.invalid/song.mp3"}],"playing":false})).unwrap();
    let s = audio.request(json!({"op":"status"})).unwrap();
    assert_eq!(s["outputRate"], 0);
    assert_eq!(s["rate"], 0);
    assert_eq!(s["playing"], false);
    assert_eq!(s["index"], 0);
}

#[test]
#[ignore = "requires default OS audio endpoint, plays muted PCM"]
fn muted_native_output() {
    let audio = Audio::new();
    audio.request(json!({"op":"volume","value":0})).unwrap();
    audio
        .request(json!({"op":"play","tracks":[{"src":"demo/1.mp3"}],"position":10,"playing":true}))
        .unwrap();
    thread::sleep(Duration::from_millis(900));
    let s = audio.request(json!({"op":"status"})).unwrap();
    eprintln!("{s}");
    assert!(s["error"].is_null());
    assert!(s["outputRate"].as_u64().unwrap() > 0);
    assert!(s["position"].as_f64().unwrap() > 10.35);
    audio.request(json!({"op":"pause"})).unwrap();
    assert_eq!(
        audio.request(json!({"op":"status"})).unwrap()["playing"],
        false
    );
}

#[test]
#[ignore = "supply NOVA_CODEC_FIXTURES with audio files named sample.<extension>"]
fn local_codec_fixtures() {
    let root = PathBuf::from(std::env::var_os("NOVA_CODEC_FIXTURES").expect("fixture directory"));
    for ext in ["wav", "flac", "opus", "ogg", "m4a", "mp3"] {
        let mut p = player();
        let path = root.join(format!("sample.{ext}"));
        p.command(json!({"op":"play","tracks":[{"src":path}],"position":1.}))
            .unwrap();
        let pcm = frames(&mut p, 20_000);
        eprintln!("{ext} {}", p.status());
        assert!(pcm.iter().flatten().any(|n| n.abs() > 0.001), "{ext}");
    }
}

#[test]
fn silence_detection_keeps_short_pauses_and_resets_on_either_channel() {
    let mut silence = Silence::default();
    for _ in 0..340 {
        assert!(!silence.skip([0., 0.], 0.001));
    }
    for _ in 0..30 {
        silence.skip([0., 0.], 0.001);
    }
    assert!(silence.skip([0.0001, 0.], 0.001));
    for sound in [[0., -0.01], [0.01, 0.]] {
        assert!(!silence.skip(sound, 0.001));
        assert!(!silence.skip([0.; 2], 0.001));
        assert!(silence.skip([0.; 2], 0.5));
    }
}

#[test]
fn timer_fades_without_changing_user_volume() {
    let mut p = player();
    let start = Instant::now();
    p.deadline = Some(start + Duration::from_secs(20));
    p.command(json!({"op":"timerFade","value":true})).unwrap();
    let volume = p.volume;
    p.check_deadline(start + Duration::from_secs(15));
    assert!((p.timer_gain - 0.5).abs() < 0.0001);
    assert_eq!(p.volume, volume);
    p.check_deadline(start + Duration::from_secs(20));
    assert!(!p.playing);
    assert_eq!(p.timer_gain, 1.);
}

#[test]
fn automix_prefetch_and_handoff_on_real_decoders() {
    let mut p = player();
    p.command(json!({"op":"automix","value":true})).unwrap();
    p.command(json!({"op":"crossfade","value":6})).unwrap();
    p.command(json!({"op":"seek","position":62.})).unwrap();
    let pcm = frames(&mut p, 48000 * 13);
    assert!(pcm.iter().flatten().all(|v| v.is_finite()));
    assert_eq!(p.index, 1);
    assert!((5.6..7.5).contains(&p.position));
    assert!(p.current.as_ref().unwrap().plan.is_some());
}
