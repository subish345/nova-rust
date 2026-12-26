//! Native metadata clients. Service results are deliberately not player sources.
mod connected;
pub use connected::resolve_media;
mod google;
mod lastfm;
mod listens;
mod lyrics;
mod personal;
mod spotify;
#[cfg(target_os = "android")]
pub use google::accept as accept_google;

use serde_json::{json, Value};
use std::{
    sync::{LazyLock, Mutex},
    time::Duration,
};
use ureq::{http::Request, Agent};
use url::Url;

type Result<T> = std::result::Result<T, &'static str>;
static HTTP: LazyLock<Agent> = LazyLock::new(|| {
    let builder = Agent::config_builder();
    // Desktop shares the OS trust configuration with the audio HTTP client.
    #[cfg(not(target_os = "android"))]
    let builder = builder.tls_config(
        ureq::tls::TlsConfig::builder()
            .root_certs(ureq::tls::RootCerts::PlatformVerifier)
            .build(),
    );
    builder
        .user_agent("NovaMusic/0.4.2 (https://github.com/subish345/nova-rust)")
        .https_only(true)
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(16)))
        .http_status_as_error(false)
        .allow_non_standard_methods(true)
        .build()
        .into()
});
static YOUTUBE: Mutex<Option<String>> = Mutex::new(None);

fn send(req: std::result::Result<Request<String>, ureq::http::Error>) -> Result<String> {
    let mut response = HTTP
        .run(req.map_err(|_| "Check the request or API key.")?)
        .map_err(|_| "Could not reach the service. Check your connection and try again.")?;
    match response.status().as_u16() {
        200..=299 => response
            .body_mut()
            .with_config()
            .limit(3 * 1024 * 1024)
            .read_to_string()
            .map_err(|_| "Unable to read the response (3 MiB limit)."),
        300..=399 => Err("Use the final HTTPS address. Redirects are disabled."),
        400 => Err("The service declined this request. Check the search or connection settings."),
        401 => Err("Sign-in required. Reconnect or use a read-only share."),
        403 => Err("Access denied. Check account permissions, API configuration and quota."),
        404 => Err("No such collection, or it isn't shared with this account."),
        429 => Err("Service limit reached. Please try again later."),
        _ => Err("The service is unavailable. Try again later."),
    }
}
fn parse(s: String) -> Result<Value> {
    serde_json::from_str(&s).map_err(|_| "Unexpected service response.")
}
fn text(s: &Value) -> &str {
    s.as_str().unwrap_or_default().trim()
}
fn query(args: &Value) -> Result<&str> {
    let s = text(&args["q"]);
    if s.is_empty() || s.chars().count() > 200 || s.chars().any(char::is_control) {
        return Err("Enter a song or artist (up to 200 characters).");
    }
    Ok(s)
}
fn offset(args: &Value) -> Result<usize> {
    match text(&args["cursor"]) {
        "" => Ok(0),
        n => n
            .parse::<usize>()
            .ok()
            .filter(|n| *n <= 1000)
            .ok_or("Start a new search to see more."),
    }
}
fn catalog(a: &Value) -> Result<Value> {
    let region = text(&a["country"]).to_ascii_lowercase();
    let country = if region.len() == 2 && region.bytes().all(|b| b.is_ascii_lowercase()) {
        &region
    } else {
        "us"
    };
    if a["method"] == "charts" {
        let url = format!(
            "https://rss.marketingtools.apple.com/api/v2/{country}/music/most-played/50/songs.json"
        );
        let page = parse(send(Request::get(url).body(String::new()))?)?;
        let songs = page["feed"]["results"]
            .as_array()
            .ok_or("Charts unavailable in this region.")?;
        let items:Vec<_>=songs.iter().filter(|s|!text(&s["name"]).is_empty()).map(|s|json!({
            "title":s["name"], "artist":s["artistName"],"key":s["id"],"artistKey":s["artistId"], "released":s["releaseDate"]
        })).collect();
        return Ok(json!({"items":items}));
    }
    let start = offset(a)?;
    let method = text(&a["method"]);
    let lookup = matches!(method, "artistSongs" | "albumSongs" | "trackDetail");
    let entity = match method {
        "albums" => "album",
        "artists" => "musicArtist",
        _ => "song",
    };
    let mut u = if lookup {
        let key = text(&a["key"]);
        if key.is_empty() || key.len() > 20 || !key.bytes().all(|b| b.is_ascii_digit()) {
            return Err("Invalid artist or album.");
        }
        let mut u = Url::parse("https://itunes.apple.com/lookup").unwrap();
        u.query_pairs_mut()
            .append_pair("id", key)
            .append_pair("limit", "100");
        u
    } else {
        let mut u = Url::parse("https://itunes.apple.com/search").unwrap();
        u.query_pairs_mut()
            .append_pair("term", query(a)?)
            .append_pair("limit", "15")
            .append_pair("offset", &start.to_string());
        u
    };
    u.query_pairs_mut()
        .append_pair("media", "music")
        .append_pair("entity", entity)
        .append_pair("country", country);
    let data = parse(send(Request::get(u.as_str()).body(String::new()))?)?;
    catalog_page(&data, entity, start, lookup)
}
fn catalog_page(data: &Value, entity: &str, start: usize, lookup: bool) -> Result<Value> {
    let raw = data["results"]
        .as_array()
        .ok_or("Unexpected catalog response.")?;
    let mut items = vec![];
    for x in raw {
        let (name, id) = match entity {
            "album" => ("collectionName", "collectionId"),
            "musicArtist" => ("artistName", "artistId"),
            _ if x["kind"] == "song" => ("trackName", "trackId"),
            _ => continue,
        };
        let Some(key) = x[id].as_u64().filter(|n| *n != 0) else {
            continue;
        };
        if text(&x[name]).is_empty() {
            continue;
        }
        items.push(json!({
            "kind":entity,"title":x[name],"artist":x["artistName"],"album":x["collectionName"],
            "ms":x["trackTimeMillis"],"key":key,"albumKey":x["collectionId"],"artistKey":x["artistId"],
            "released":x["releaseDate"],"genre":x["primaryGenreName"],"trackCount":x["trackCount"]
        }));
    }
    Ok(
        json!({"items":items,"next":(!lookup&&raw.len()==15&&start<990).then(||(start+15).to_string())}),
    )
}
fn decode(s: &str) -> String {
    s.replace("&#39;", "'")
        .replace("&quot;", "\"")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}
fn videos(data: &Value) -> Result<Value> {
    let items: Vec<_> = data["items"]
        .as_array()
        .ok_or("Unexpected YouTube response.")?
        .iter()
        .filter_map(|x| {
            let snippet = &x["snippet"];
            let id = x["id"]["videoId"]
                .as_str()
                .or_else(|| snippet["resourceId"]["videoId"].as_str())
                .or_else(|| x["id"].as_str())?;
            let title = decode(text(&snippet["title"]));
            if matches!(title.as_str(), "" | "Private video" | "Deleted video") {
                return None;
            }
            let artist = snippet["videoOwnerChannelTitle"]
                .as_str()
                .unwrap_or_else(|| text(&snippet["channelTitle"]));
            Some(json!({"key":id,"title":title,"artist":decode(artist)}))
        })
        .collect();
    Ok(json!({"items":items,"next":data["nextPageToken"]}))
}
fn youtube(a: &Value) -> Result<Value> {
    let access = google::token();
    let key = YOUTUBE.lock().unwrap().clone();
    let method = text(&a["method"]);
    let mut u = if matches!(method, "youtubeMine" | "youtubeLikes") {
        if access.is_none() {
            return Err("Sign in with Google to view your library.");
        }
        let (resource, filter, value) = if method == "youtubeMine" {
            ("playlists", "mine", "true")
        } else {
            ("videos", "myRating", "like")
        };
        Url::parse_with_params(
            &format!("https://youtube.googleapis.com/youtube/v3/{resource}"),
            [("part", "snippet"), (filter, value), ("maxResults", "50")],
        )
        .unwrap()
    } else if method == "youtubePlaylist" {
        let id = text(&a["playlist"]);
        if !(8..=100).contains(&id.len())
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
        {
            return Err("Enter a public YouTube playlist link or ID.");
        }
        let mut url =
            Url::parse("https://youtube.googleapis.com/youtube/v3/playlistItems").unwrap();
        url.query_pairs_mut()
            .append_pair("part", "snippet")
            .append_pair("playlistId", id)
            .append_pair("maxResults", "50");
        url
    } else {
        let mut u = Url::parse("https://youtube.googleapis.com/youtube/v3/search").unwrap();
        u.query_pairs_mut()
            .append_pair("part", "snippet")
            .append_pair("q", query(a)?)
            .append_pair("type", "video")
            .append_pair("videoCategoryId", "10")
            .append_pair("maxResults", "15");
        u
    };
    let cursor = text(&a["cursor"]);
    if !cursor.is_empty() {
        u.query_pairs_mut().append_pair("pageToken", cursor);
    }
    let req = Request::get(u.as_str());
    let req = if let Some(token) = access {
        req.header("Authorization", format!("Bearer {token}"))
    } else {
        req.header(
            "X-Goog-Api-Key",
            key.ok_or("Sign in with Google or add a YouTube Data API key.")?,
        )
    };
    let data = parse(send(req.body(String::new()))?)?;
    if method == "youtubeMine" {
        let items = data["items"]
            .as_array()
            .ok_or("Unexpected YouTube response")?
            .iter()
            .map(|r| json!({"key":r["id"],"title":r["snippet"]["title"],"playlist":true}))
            .collect::<Vec<_>>();
        return Ok(json!({"items":items,"next":data["nextPageToken"]}));
    }
    videos(&data)
}

pub fn request(a: &Value) -> Result<Value> {
    match text(&a["method"]) {
        "status" => {
            let mut s = spotify::status(YOUTUBE.lock().unwrap().is_some());
            google::status(&mut s);
            s["listenbrainz"] = json!(listens::connected());
            connected::status(&mut s);
            s["lastfm"] = json!(lastfm::state());
            Ok(s)
        }
        "serverConnect" | "serverPage" | "serverDisconnect" => connected::handle(a),
        "lastfmStart" | "lastfmStop" | "lastfmFinish" | "lastfmNow" | "lastfmListen" => {
            lastfm::handle(a)
        }
        "listenKey" => listens::connect(text(&a["key"])),
        "scrobble" => listens::submit(a),
        "catalog" | "charts" | "albums" | "artists" | "trackDetail" | "albumSongs"
        | "artistSongs" => catalog(a),
        "translate" => {
            let endpoint =
                Url::parse(text(&a["url"])).map_err(|_| "Use an HTTPS LibreTranslate endpoint.")?;
            let target = text(&a["target"]);
            let lines = a["lines"].as_array().ok_or("No text selected.")?;
            if endpoint.scheme() != "https"
                || endpoint.host().is_none()
                || !endpoint.username().is_empty()
                || endpoint.password().is_some()
                || endpoint.query().is_some()
                || endpoint.fragment().is_some()
                || !endpoint.path().ends_with("/translate")
                || target.len() != 2
                || !target.bytes().all(|x| x.is_ascii_lowercase())
                || lines.is_empty()
                || lines.len() > 80
                || lines.iter().any(|x| !x.is_string())
                || lines
                    .iter()
                    .map(|x| x.as_str().unwrap_or_default().chars().count())
                    .sum::<usize>()
                    > 3500
            {
                return Err("Check the translation server, language or text length.");
            }
            let body = json!({"q":lines,"source":"auto","target":target,"format":"text"});
            let result = parse(send(
                Request::post(endpoint.as_str())
                    .header("Content-Type", "application/json")
                    .body(body.to_string()),
            )?)?;
            let translated = &result["translatedText"];
            if !translated.as_array().is_some_and(|items| {
                items.len() == lines.len() && items.iter().all(|x| !text(x).is_empty())
            }) {
                return Err("Incomplete translation.");
            }
            Ok(json!({"lines":translated}))
        }
        "release" => {
            let d = parse(send(
                Request::get("https://api.github.com/repos/subish345/nova-rust/releases/latest")
                    .body(String::new()),
            )?)?;
            let version = text(&d["tag_name"]);
            let names: Vec<_> = d["assets"]
                .as_array()
                .ok_or("Release not found.")?
                .iter()
                .map(|f| text(&f["name"]))
                .filter(|name| name.starts_with("Nova-"))
                .collect();
            Ok(json!({"tag":version,"assets":names}))
        }
        "youtubeKey" => {
            let key = text(&a["key"]);
            if !key.is_empty()
                && (!(20..=150).contains(&key.len())
                    || !key
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b)))
            {
                return Err("Check the YouTube Data API key.");
            }
            *YOUTUBE.lock().unwrap() = (!key.is_empty()).then(|| key.to_owned());
            Ok(json!({}))
        }
        "youtube" | "youtubePlaylist" | "youtubeMine" | "youtubeLikes" => youtube(a),
        "lookupLyrics" => lyrics::lookup(a),
        #[cfg(not(target_os = "android"))]
        "googleLogin" => google::login(a),
        "googleLogout" => {
            google::disconnect();
            Ok(json!({}))
        }
        "login" => spotify::login(text(&a["client"])),
        "logout" => {
            spotify::logout();
            Ok(json!({}))
        }
        "spotify" | "liked" | "playlists" | "playlist" => spotify::browse(a),
        "personal" => personal::browse(text(&a["url"])),
        _ => Err("Unsupported online action."),
    }
}
pub fn dispatch(input: &str) -> String {
    serde_json::from_str(input)
        .map_err(|_| "Invalid request.")
        .and_then(|v| request(&v))
        .unwrap_or_else(|error| json!({"error":error}))
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn playback_never_launches_a_provider() {
        for provider in ["spotify", "youtube"] {
            assert!(request(&json!({"method":"open","provider":provider,"q":"song"})).is_err());
        }
    }
    #[test]
    fn film_albums_keep_distinct_versions_and_unicode() {
        let data = json!({"results":[{"collectionName":"പ്രേമം","collectionId":19,"trackCount":4,"previewUrl":"private"},{"collectionName":"പ്രേമം","collectionId":20},{"collectionName":"Missing key"}]});
        let page = catalog_page(&data, "album", 0, false).unwrap();
        assert_eq!(page["items"].as_array().unwrap().len(), 2);
        assert_eq!(page["items"][0]["title"], "പ്രേമം");
        assert_eq!(page["items"][1]["albumKey"], 20);
        assert!(!page.to_string().contains("private"));
    }
    #[test]
    fn artist_results_and_track_lookup_do_not_mix_types() {
        let data = json!({"results":[{"artistName":"A","artistId":2},{"trackId":3,"kind":"song","trackName":"Song"}]});
        let artists = catalog_page(&data, "musicArtist", 0, false).unwrap();
        let tracks = catalog_page(&data, "song", 0, true).unwrap();
        assert_eq!(artists["items"][0]["key"], 2);
        assert_eq!(tracks["items"][0]["key"], 3);
        assert!(tracks["next"].is_null());
    }
    #[test]
    fn music_metadata_has_no_audio() {
        let page=videos(&json!({"nextPageToken":"NEXT","items":[{"id":{"videoId":"x"},"snippet":{"title":"A &amp; B","channelTitle":"Artist"},"url":"fake"}]})).unwrap();
        assert_eq!(page["items"][0]["title"], "A & B");
        assert_eq!(page["next"], "NEXT");
        assert!(!page.to_string().contains("fake"));
    }
    #[test]
    fn playlist_videos_use_original_artist_and_exclude_missing_entries() {
        let result=videos(&json!({"items":[
            {"snippet":{"resourceId":{"videoId":"one"},"title":"Song","channelTitle":"Playlist owner","videoOwnerChannelTitle":"Artist"}},
            {"snippet":{"resourceId":{"videoId":"two"},"title":"Deleted video"}}
        ]})).unwrap();
        assert_eq!(result["items"].as_array().unwrap().len(), 1);
        assert_eq!(result["items"][0]["artist"], "Artist");
    }
    #[test]
    #[ignore = "Live public metadata only"]
    fn catalog_smoke() {
        let data = catalog(&json!({"q":"blue hour"})).unwrap();
        assert!(!data["items"].as_array().unwrap().is_empty());
        assert!(!data.to_string().contains("previewUrl"));
    }
}

#[cfg(test)]
mod request_limits {
    use super::*;
    #[test]
    fn translation_requires_an_explicit_endpoint_and_complete_batches() {
        for url in [
            "http://invalid/translate",
            "https://user@invalid/translate",
            "https://invalid/path",
            "https://invalid/translate?secret=x",
        ] {
            assert!(
                request(&json!({"method":"translate","target":"en","lines":["A"],"url":url}))
                    .is_err()
            );
        }
        assert!(request(&json!({"method":"translate","target":"en","lines":["a".repeat(3501)],"url":"https://invalid/translate"})).is_err());
    }
    #[test]
    fn album_lookup_requires_a_numeric_id() {
        assert!(catalog(&json!({"method":"albumSongs","key":"../album"})).is_err());
    }
}

#[cfg(test)]
mod video_library_tests {
    use super::*;
    #[test]
    fn direct_likes_and_playlist_entries_share_the_same_player_identity() {
        let page=videos(&json!({"items":[
            {"id":"abcdefghijk","snippet":{"title":"Title","channelTitle":"Artist"}},
            {"id":"playlistEntry","snippet":{"resourceId":{"videoId":"12345678901"},"title":"Another","videoOwnerChannelTitle":"Band"}},
            {"id":"private","snippet":{"title":"Private video"}}
        ]})).unwrap();
        assert_eq!(page["items"].as_array().unwrap().len(), 2);
        assert_eq!(page["items"][0]["key"], "abcdefghijk");
        assert_eq!(page["items"][1]["key"], "12345678901");
        assert!(page["items"][0].get("src").is_none());
    }
    #[test]
    fn private_library_is_not_requested_without_a_grant() {
        assert!(request(&json!({"method":"youtubeMine"})).is_err());
        assert!(request(&json!({"method":"youtubeLikes"})).is_err());
    }
}
