//! Read-only HTTPS shares selected by the listener. No account or URL is saved.
use super::*;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use percent_encoding::percent_decode_str;
use std::collections::HashSet;

const INVALID: &str =
    "Use an HTTPS WebDAV folder or M3U / XSPF playlist without embedded credentials.";
fn safe(u: &Url) -> bool {
    u.scheme() == "https"
        && u.username().is_empty()
        && u.password().is_none()
        && u.fragment().is_none()
        && !u.path().to_lowercase().contains("%2f")
        && !u.path().to_lowercase().contains("%5c")
}
fn child(parent: &Url, href: &str, folder: bool, label: &str, ms: u64) -> Option<Value> {
    let mut url = parent.join(href.trim()).ok()?;
    let root = parent.join("./").ok()?;
    if !safe(&url)
        || url.origin() != parent.origin()
        || !url.path().starts_with(root.path())
        || url.path() == root.path()
    {
        return None;
    }
    let raw = url.path().trim_end_matches('/').rsplit('/').next()?;
    let name = percent_decode_str(raw).decode_utf8().ok()?.into_owned();
    if name.chars().any(char::is_control) || name.starts_with('.') || name.is_empty() {
        return None;
    }
    if folder {
        if !url.path().ends_with('/') {
            url.path_segments_mut().ok()?.push("");
        }
        return Some(json!({"folder":true,"url":url.as_str(),"title":name}));
    }
    let (stem, ext) = name.rsplit_once('.')?;
    let format = ext.to_ascii_lowercase();
    if !matches!(
        format.as_str(),
        "mp3" | "ogg" | "opus" | "wav" | "m4a" | "aac" | "flac" | "aiff" | "alac"
    ) {
        return None;
    }
    let display = if label.is_empty() { stem } else { label };
    let (artist, title) = display.split_once(" - ").unwrap_or(("My files", display));
    let key = URL_SAFE_NO_PAD.encode(ring::digest::digest(
        &ring::digest::SHA256,
        url.as_str().as_bytes(),
    ));
    Some(
        json!({"id":format!("net-{key}"),"remote":true,"src":url.as_str(),"title":title.trim().chars().take(200).collect::<String>(),
        "artist":artist.trim().chars().take(200).collect::<String>(),"album":"Online library","duration":ms/1000,"format":format.to_uppercase()}),
    )
}
fn list(parent: &Url, body: &str, m3u: bool) -> Result<Value> {
    let mut items = Vec::new();
    if m3u {
        if body.contains("#EXT-X-") {
            return Err("Choose a file playlist. Adaptive streams aren't supported.");
        }
        let mut label = "";
        let mut duration = 0;
        for line in body.trim_start_matches('\u{feff}').lines().map(str::trim) {
            if let Some((n, s)) = line
                .strip_prefix("#EXTINF:")
                .and_then(|x| x.split_once(','))
            {
                label = s.trim();
                duration = n.parse::<u64>().unwrap_or(0).min(86400) * 1000;
            } else if !line.is_empty() && !line.starts_with('#') {
                if let Some(item) = child(parent, line, false, label, duration) {
                    items.push(item)
                }
                label = "";
                duration = 0;
            }
            if items.len() > 500 {
                break;
            }
        }
    } else {
        let doc = roxmltree::Document::parse_with_options(
            body,
            roxmltree::ParsingOptions {
                nodes_limit: 100000,
                ..Default::default()
            },
        )
        .map_err(|_| "No WebDAV directory found. Check your shared folder address.")?;
        let mut seen = HashSet::new();
        for row in doc
            .descendants()
            .filter(|n| n.has_tag_name(("DAV:", "response")))
        {
            let Some(href) = row
                .children()
                .find(|n| n.has_tag_name(("DAV:", "href")))
                .and_then(|n| n.text())
            else {
                continue;
            };
            let dir = row
                .descendants()
                .any(|n| n.has_tag_name(("DAV:", "collection")));
            if seen.insert(href) {
                if let Some(item) = child(parent, href, dir, "", 0) {
                    items.push(item)
                }
            }
            if items.len() > 500 {
                break;
            }
        }
        items.sort_by_key(|x| (x["folder"] != true, text(&x["title"]).to_lowercase()));
    }
    let truncated = items.len() > 500;
    items.truncate(500);
    Ok(json!({"items":items,"truncated":truncated}))
}
fn xspf(parent: &Url, body: &str) -> Result<Value> {
    let doc = roxmltree::Document::parse_with_options(
        body,
        roxmltree::ParsingOptions {
            nodes_limit: 100000,
            ..Default::default()
        },
    )
    .map_err(|_| "Unable to read XSPF playlist.")?;
    let mut items = Vec::new();
    for track in doc.descendants().filter(|n| n.has_tag_name("track")) {
        let field = |name: &str| {
            track
                .children()
                .find(|n| n.has_tag_name(name))
                .and_then(|n| n.text())
                .map(str::trim)
                .unwrap_or_default()
        };
        let ms = field("duration").parse::<u64>().unwrap_or(0).min(86400000);
        let location = field("location");
        if location.is_empty() {
            continue;
        }
        let Some(mut item) = child(parent, location, false, "", ms) else {
            continue;
        };
        for (tag, key) in [
            ("title", "title"),
            ("creator", "artist"),
            ("album", "album"),
        ] {
            if !field(tag).is_empty() {
                item[key] = json!(field(tag).chars().take(200).collect::<String>())
            }
        }
        items.push(item);
        if items.len() > 500 {
            break;
        }
    }
    let truncated = items.len() > 500;
    items.truncate(500);
    Ok(json!({"items":items,"truncated":truncated}))
}

fn directory(parent: &Url, body: &str) -> Result<Value> {
    let mut seen = HashSet::new();
    let mut items = vec![];
    // Plain directory listings only. Never execute HTML or follow parent/external links.
    for tag in body.split('<').take(20000) {
        let Some((tag, _)) = tag.split_once('>') else {
            continue;
        };
        if !tag.get(..2).is_some_and(|s| s.eq_ignore_ascii_case("a ")) {
            continue;
        }
        let lower = tag.to_ascii_lowercase();
        let Some(pos) = lower.find(" href=") else {
            continue;
        };
        let value = tag[pos + 6..].trim_start();
        let Some(quote) = value.chars().next().filter(|ch| matches!(ch, '"' | '\'')) else {
            continue;
        };
        let Some((href, _)) = value[1..].split_once(quote) else {
            continue;
        };
        if href.contains(['?', '#']) || href.to_ascii_lowercase().contains("%25") {
            continue;
        }
        if let Some(item) = child(
            parent,
            &href.replace("&amp;", "&"),
            href.ends_with('/'),
            "",
            0,
        ) {
            let id = if item["folder"] == true {
                text(&item["url"])
            } else {
                text(&item["id"])
            };
            if seen.insert(id.to_owned()) {
                items.push(item)
            }
        }
        if items.len() > 500 {
            break;
        }
    }
    if items.is_empty() {
        return Err("No WebDAV or HTTPS music directory here. Try a playlist link.");
    }
    let truncated = items.len() > 500;
    items.truncate(500);
    Ok(json!({"items":items,"truncated":truncated}))
}

pub(super) fn browse(raw: &str) -> Result<Value> {
    browse_with_auth(raw, None)
}
pub(super) fn browse_with_auth(raw: &str, auth: Option<&str>) -> Result<Value> {
    let mut u = Url::parse(raw).map_err(|_| INVALID)?;
    if !safe(&u) || u.as_str().len() > 4096 {
        return Err(INVALID);
    }
    let path = u.path().to_lowercase();
    if path.ends_with(".xspf") {
        return xspf(&u, &send(Request::get(u.as_str()).body(String::new()))?);
    }
    let playlist = path.ends_with(".m3u") || path.ends_with(".m3u8");
    let request = if playlist {
        Request::get(u.as_str()).body(String::new())
    } else {
        if !path.ends_with('/') {
            u.path_segments_mut().map_err(|_| INVALID)?.push("");
        }
        Request::builder()
            .method("PROPFIND")
            .uri(u.as_str())
            .header("Depth", "1")
            .header("Content-Type", "application/xml; charset=utf-8")
            .body(
                r#"<d:propfind xmlns:d="DAV:"><d:prop><d:resourcetype/></d:prop></d:propfind>"#
                    .into(),
            )
    };
    let mut request = request;
    if let Some(auth) = auth {
        if playlist {
            return Err(INVALID);
        }
        request
            .as_mut()
            .map_err(|_| INVALID)?
            .headers_mut()
            .insert("Authorization", auth.parse().map_err(|_| INVALID)?);
    }
    let result = send(request).and_then(|body| list(&u, &body, playlist));
    match result {
        Err(
            "The service is unavailable. Try again later."
            | "No WebDAV directory found. Check your shared folder address."
            | "Service method not supported.",
        ) if auth.is_none() && !playlist => {
            directory(&u, &send(Request::get(u.as_str()).body(String::new()))?)
        }
        other => other,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn static_directory_stays_under_selected_folder() {
        let root = Url::parse("https://example.org/files/").unwrap();
        let result=directory(&root,r#"<a href="../"></a><a href='x.flac'></a><a href="https://another.org/file.mp3"></a><a href="album/"></a><a href="x.flac"></a>"#).unwrap();
        assert_eq!(result["items"].as_array().unwrap().len(), 2);
        assert_eq!(result["items"][0]["title"], "x");
    }
    #[test]
    fn xspf_uses_scoped_sources_and_metadata() {
        let u = Url::parse("https://files.example/mix/list.xspf").unwrap();
        let page=xspf(&u,r#"<playlist xmlns="http://xspf.org/ns/0/"><trackList>
          <track><location>song.flac</location><title>Demo</title><creator>A &amp; B</creator><duration>90000</duration></track>
          <track><location>../private.mp3</location></track>
          <track><location>https://other.example/asset.mp3</location></track></trackList></playlist>"#).unwrap();
        assert_eq!(page["items"].as_array().unwrap().len(), 1);
        assert_eq!(page["items"][0]["duration"], 90);
        assert_eq!(page["items"][0]["artist"], "A & B");
        assert_eq!(
            page["items"][0]["src"],
            "https://files.example/mix/song.flac"
        );
    }
    #[test]
    fn playlist_is_scoped_and_parses_labels() {
        let root = Url::parse("https://files.example/set/list.m3u").unwrap();
        let page=list(&root,"#EXTM3U\n#EXTINF:72,Ivy - Bloom\nsub/1.mp3\n../hidden.mp3\n//other.example/file.mp3\nhttps://a:b@files.example/set/private.wav\nabout.html\n",true).unwrap();
        assert_eq!(page["items"].as_array().unwrap().len(), 1);
        let track = &page["items"][0];
        assert_eq!(track["duration"], 72);
        assert_eq!(track["title"], "Bloom");
        assert_eq!(track["artist"], "Ivy");
        assert!(!text(&track["id"]).contains("example"));
        assert!(list(&root, "#EXT-X-STREAM-INF", true).is_err());
    }
    #[test]
    fn dav_skips_self_and_invalid_targets() {
        let root = Url::parse("https://files.example/set/").unwrap();
        let page = list(
            &root,
            r#"<multistatus xmlns="DAV:">
        <response><href>/set/</href><collection/></response>
        <response><href>/set/One%20-%20Two.flac</href></response>
        <response><href>/set/mixes</href><collection/></response>
        <response><href>/other/a.mp3</href></response>
        </multistatus>"#,
            false,
        )
        .unwrap();
        assert_eq!(page["items"].as_array().unwrap().len(), 2);
        assert_eq!(page["items"][0]["url"], "https://files.example/set/mixes/");
        assert_eq!(page["items"][1]["title"], "Two");
        assert!(browse("http://invalid/").is_err());
    }
}
