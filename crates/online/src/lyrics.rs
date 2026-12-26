use super::*;
fn choose(rows: &Value, title: &str, artist: &str, duration: f64) -> Result<Value> {
    let same = |a: &str, b: &str| a.to_lowercase() == b.to_lowercase();
    let matches = rows
        .as_array()
        .ok_or("Invalid LRCLIB response")?
        .iter()
        .filter(|r| {
            same(text(&r["trackName"]), title)
                && same(text(&r["artistName"]), artist)
                && (duration <= 0.
                    || r["duration"]
                        .as_f64()
                        .is_some_and(|d| (d - duration).abs() <= 3.))
        });
    for key in ["syncedLyrics", "plainLyrics"] {
        if let Some(body) = matches
            .clone()
            .map(|r| text(&r[key]))
            .find(|s| !s.is_empty() && s.len() <= 1024 * 1024)
        {
            return Ok(json!({"lyrics":body}));
        }
    }
    Ok(json!({"lyrics":null}))
}
pub fn lookup(a: &Value) -> Result<Value> {
    let title = text(&a["title"]);
    let artist = text(&a["artist"]);
    if [title, artist]
        .iter()
        .any(|s| s.is_empty() || s.len() > 512)
    {
        return Err("A title and artist are required");
    }
    let url = Url::parse_with_params(
        "https://lrclib.net/api/search",
        [("track_name", title), ("artist_name", artist)],
    )
    .unwrap();
    let rows = parse(send(Request::get(url.as_str()).body(String::new()))?)?;
    choose(&rows, title, artist, a["duration"].as_f64().unwrap_or(0.))
}
#[test]
fn exact_lyrics_only() {
    let rows = json!([{"trackName":"A","artistName":"B","duration":200,"plainLyrics":"plain"},{"trackName":"A","artistName":"B","duration":201,"syncedLyrics":"[00:02]example"}]);
    assert_eq!(
        choose(&rows, "a", "b", 200.).unwrap()["lyrics"],
        "[00:02]example"
    );
    assert!(choose(&rows, "a", "c", 200.).unwrap()["lyrics"].is_null());
    assert!(choose(&rows, "a", "b", 210.).unwrap()["lyrics"].is_null());
}
