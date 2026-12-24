//! Native metadata clients. Service results are deliberately not player sources.
mod listens;
mod personal;
mod spotify;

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
        .user_agent("Nova/0.3.0")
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
fn external(a: &Value) -> Result<Value> {
    let link = match text(&a["provider"]) {
        "spotify" if spotify::valid_id(text(&a["track"])) => {
            format!("https://open.spotify.com/track/{}", text(&a["track"]))
        }
        "spotify" => format!(
            "https://open.spotify.com/search/{}",
            percent_encoding::utf8_percent_encode(query(a)?, percent_encoding::NON_ALPHANUMERIC)
        ),
        "youtube" => {
            Url::parse_with_params("https://music.youtube.com/search", &[("q", query(a)?)])
                .unwrap()
                .to_string()
        }
        _ => return Err("Unknown music service."),
    };
    Ok(json!({"launch":link}))
}
fn catalog(a: &Value) -> Result<Value> {
    let start = offset(a)?;
    let mut u = Url::parse("https://itunes.apple.com/search").unwrap();
    u.query_pairs_mut()
        .append_pair("term", query(a)?)
        .append_pair("media", "music")
        .append_pair("entity", "song")
        .append_pair("limit", "15")
        .append_pair("offset", &start.to_string());
    let data = parse(send(Request::get(u.as_str()).body(String::new()))?)?;
    let raw = data["results"]
        .as_array()
        .ok_or("Unexpected catalog response.")?;
    let items: Vec<_> = raw
        .iter()
        .filter(|x| x["kind"] == "song" && !text(&x["trackName"]).is_empty())
        .map(|x| {
            json!({
                "title":x["trackName"],"artist":x["artistName"],"album":x["collectionName"],
                "ms":x["trackTimeMillis"],"key":x["trackId"]
            })
        })
        .collect();
    Ok(json!({"items":items,"next":(raw.len()==15&&start<990).then(||(start+15).to_string())}))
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
                .or_else(|| snippet["resourceId"]["videoId"].as_str())?;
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
    let key = YOUTUBE
        .lock()
        .unwrap()
        .clone()
        .ok_or("Add a YouTube Data API key first.")?;
    let mut u = if a["method"] == "youtubePlaylist" {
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
    videos(&parse(send(
        Request::get(u.as_str())
            .header("X-Goog-Api-Key", key)
            .body(String::new()),
    )?)?)
}

pub fn request(a: &Value) -> Result<Value> {
    match text(&a["method"]) {
        "status" => {
            let mut s = spotify::status(YOUTUBE.lock().unwrap().is_some());
            s["listenbrainz"] = json!(listens::connected());
            Ok(s)
        }
        "listenKey" => listens::connect(text(&a["key"])),
        "scrobble" => listens::submit(a),
        "open" => external(a),
        "catalog" => catalog(a),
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
        "youtube" | "youtubePlaylist" => youtube(a),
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
    fn external_targets_are_fixed() {
        for provider in ["spotify", "youtube"] {
            let link = external(&json!({"provider":provider,"q":"A & B /?x=a#b 日本語"})).unwrap();
            let u = Url::parse(text(&link["launch"])).unwrap();
            assert!(matches!(
                u.host_str(),
                Some("open.spotify.com" | "music.youtube.com")
            ));
            assert!(u.fragment().is_none());
            if provider == "youtube" {
                assert_eq!(u.query_pairs().count(), 1);
            }
        }
        assert!(external(&json!({"provider":"bad","q":"anything"})).is_err());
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
