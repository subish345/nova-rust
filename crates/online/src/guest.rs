// Public catalog metadata. No visitor cookie, account key, media resolution,
// embed execution, or transport of provider audio to the playback layer.
use super::*;
use std::collections::HashSet;

const EMPTY: &str = "No public entries available for this collection.";
fn key(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
}
fn label(s: &str) -> String {
    s.trim().chars().take(250).collect()
}
fn runs(v: &Value) -> String {
    v["runs"]
        .as_array()
        .map(|a| {
            a.iter()
                .take(32)
                .filter_map(|r| r["text"].as_str())
                .collect()
        })
        .unwrap_or_default()
}
fn duration(s: &str) -> u64 {
    s.split(':')
        .try_fold(0u64, |a, n| {
            a.checked_mul(60)?.checked_add(n.parse::<u64>().ok()?)
        })
        .filter(|d| *d <= 86400)
        .unwrap_or(0)
        * 1000
}
fn row(v: &Value, collection: bool) -> Option<Value> {
    let column =
        |i: usize| runs(&v["flexColumns"][i]["musicResponsiveListItemFlexColumnRenderer"]["text"]);
    let (title, meta) = if v["flexColumns"].is_array() {
        (column(0), column(1))
    } else {
        (runs(&v["title"]), runs(&v["subtitle"]))
    };
    let title = label(&title);
    if title.is_empty() || matches!(title.as_str(), "Private video" | "Deleted video") {
        return None;
    }
    let mut parts = meta.split(" • ");
    let tag = parts.next().unwrap_or("").trim();
    let artist = label(if collection {
        tag
    } else {
        parts.next().unwrap_or("")
    });
    let mut id = text(&v["playlistItemData"]["videoId"]);
    let kind = if collection {
        "song"
    } else {
        match tag {
            "Album" | "EP" | "Single" => "album",
            "Playlist" | "Chart" | "Community playlist" | "Featured playlist" => "playlist",
            "Artist" => "artist",
            "Song" => "song",
            "Video" => "video",
            _ => return None,
        }
    };
    let endpoint = if v["navigationEndpoint"].is_object() {
        &v["navigationEndpoint"]
    } else {
        &v["onTap"]
    };
    if matches!(kind, "album" | "artist" | "playlist") {
        id = text(&endpoint["browseEndpoint"]["browseId"])
    } else if id.is_empty() {
        id = text(&endpoint["watchEndpoint"]["videoId"])
    }
    if !key(id) {
        return None;
    }
    let length = runs(&v["fixedColumns"][0]["musicResponsiveListItemFixedColumnRenderer"]["text"]);
    let year = parts
        .find(|s| s.len() == 4 && s.bytes().all(|b| b.is_ascii_digit()))
        .unwrap_or_default();
    Some(
        json!({"provider":"ytMusic","kind":kind,"key":id,"title":title,"artist":artist,
        "tag":if collection{"Song"}else{tag},"year":year,"ms":duration(&length)}),
    )
}
fn collect(v: &Value, collection: bool, out: &mut Vec<Value>, seen: &mut HashSet<String>) {
    if out.len() >= 150 {
        return;
    }
    if let Some(arr) = v.as_array() {
        for item in arr {
            collect(item, collection, out, seen)
        }
    }
    if let Some(map) = v.as_object() {
        for (name, item) in map {
            match name.as_str() {
                "musicTwoRowItemRenderer"
                | "musicResponsiveListItemRenderer"
                | "musicCardShelfRenderer" => {
                    if collection && name != "musicResponsiveListItemRenderer" {
                        continue;
                    }
                    if let Some(r) = row(item, collection) {
                        if seen.insert(text(&r["key"]).into()) {
                            out.push(r)
                        }
                    }
                }
                "menu" | "thumbnail" | "overlay" | "buttons" => (),
                _ => collect(item, collection, out, seen),
            }
        }
    }
}
fn yt(a: &Value) -> Result<Value> {
    let date = text(&a["date"]);
    if date.len() != 8 || !date.bytes().all(|b| b.is_ascii_digit()) {
        return Err("Check the device date.");
    }
    let market = text(&a["country"]).to_ascii_uppercase();
    if market.len() != 2 || !market.bytes().all(|b| b.is_ascii_uppercase()) {
        return Err("Choose a catalog region.");
    }
    let mut body = json!({"context":{"client":{"clientName":"WEB_REMIX","clientVersion":format!("1.{date}.01.00"),"hl":"en","gl":market}}});
    let method = text(&a["method"]);
    let collection = method == "ytCollection";
    let path = if method == "ytSearch" {
        body["query"] = json!(query(a)?);
        "search"
    } else {
        let id = if collection {
            text(&a["key"])
        } else {
            "FEmusic_new_releases_albums"
        };
        if !key(id)
            || !(id.starts_with("VL")
                || id.starts_with("MPRE")
                || id == "FEmusic_new_releases_albums")
        {
            return Err("Choose a public album or playlist.");
        }
        body["browseId"] = json!(id);
        "browse"
    };
    let data = parse(send_limit(
        Request::post(format!("https://music.youtube.com/youtubei/v1/{path}"))
            .header("Content-Type", "application/json")
            .body(body.to_string()),
        8 * 1024 * 1024,
    )?)?;
    let mut items = vec![];
    collect(
        &data["contents"],
        collection,
        &mut items,
        &mut HashSet::new(),
    );
    if items.is_empty() && method != "ytSearch" {
        return Err(EMPTY);
    }
    Ok(json!({"items":items}))
}
fn public_playlist(html: &str) -> Result<Value> {
    let (_, script) = html.split_once("id=\"__NEXT_DATA__\"").ok_or(EMPTY)?;
    let (_, script) = script.split_once('>').ok_or(EMPTY)?;
    let (payload, _) = script.split_once("</script>").ok_or(EMPTY)?;
    let data: Value = serde_json::from_str(payload).map_err(|_| EMPTY)?;
    let entity = &data["props"]["pageProps"]["state"]["data"]["entity"];
    let mut items = vec![];
    for r in entity["trackList"]
        .as_array()
        .ok_or(EMPTY)?
        .iter()
        .take(100)
    {
        let Some(id) = text(&r["uri"]).strip_prefix("spotify:track:") else {
            continue;
        };
        let title = label(text(&r["title"]));
        if !key(id) || title.is_empty() {
            continue;
        }
        items.push(json!({"provider":"spotify","kind":"song","key":id,"title":title,
            "artist":label(text(&r["subtitle"])),"ms":r["duration"].as_u64().unwrap_or(0).min(86400000)}));
    }
    if items.is_empty() {
        return Err(EMPTY);
    }
    Ok(json!({"name":label(text(&entity["name"])),"items":items}))
}
pub(super) fn request(a: &Value) -> Result<Value> {
    if a["method"] == "publicSpotify" {
        let id = text(&a["key"]);
        if id.len() != 22 || !id.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return Err("Choose a Spotify playlist.");
        }
        return public_playlist(&send(
            Request::get(format!("https://open.spotify.com/embed/playlist/{id}"))
                .body(String::new()),
        )?);
    }
    yt(a)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn song_and_playlist_metadata_only() {
        let v = json!([{"musicCardShelfRenderer":{"title":{"runs":[{"text":"ഒന്ന്"}]},"subtitle":{"runs":[{"text":"Song • Ella"}]},"onTap":{"watchEndpoint":{"videoId":"abc"}},"url":"private"}},
        {"musicTwoRowItemRenderer":{"title":{"runs":[{"text":"Mix"}]},"subtitle":{"runs":[{"text":"Playlist • Artist"}]},"navigationEndpoint":{"browseEndpoint":{"browseId":"VLPL123"}}}}]);
        let mut rows = vec![];
        collect(&json!([v, v]), false, &mut rows, &mut HashSet::new());
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0]["artist"], "Ella");
        assert_eq!(rows[1]["kind"], "playlist");
        assert!(!json!(rows).to_string().contains("private"));
    }
    #[test]
    fn rejects_unknown_hosts_and_private_material() {
        assert!(request(&json!({"method":"publicSpotify","key":"../../secret"})).is_err());
        assert!(request(&json!({"method":"ytCollection","key":"FEmusic_library","date":"20260101","country":"IN"})).is_err());
        let data = r#"<script id="__NEXT_DATA__">{"props":{"pageProps":{"state":{"data":{"entity":{"name":"Test","trackList":[{"uri":"spotify:track:ID","title":"X","audioPreview":"secret"}]}}}}}}</script>"#;
        let rows = public_playlist(data).unwrap();
        assert_eq!(rows["items"][0]["title"], "X");
        assert!(!rows.to_string().contains("secret"));
    }
    #[test]
    #[ignore = "Live guest metadata only"]
    fn guest_smoke() {
        let base = json!({"method":"ytSearch","date":"20261226","country":"IN","q":"Premam"});
        for method in ["ytSearch", "ytReleases", "publicSpotify"] {
            let mut a = base.clone();
            a["method"] = json!(method);
            a["key"] = json!("37i9dQZEVXbMDoHDwVN2tF");
            let data = request(&a).unwrap();
            let rows = data["items"].as_array().unwrap();
            assert!(!rows.is_empty(), "{method}");
            assert!(!data.to_string().contains("https://"));
            if method == "ytSearch" {
                let album = rows.iter().find(|r| r["kind"] == "album").unwrap();
                a["method"] = json!("ytCollection");
                a["key"] = album["key"].clone();
                assert!(!request(&a).unwrap()["items"].as_array().unwrap().is_empty());
            }
        }
    }
}
