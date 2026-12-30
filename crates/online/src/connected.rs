//! User-connected HTTPS libraries. Queue items carry opaque aliases. Only the
//! native media transport can exchange an alias for an authenticated request.
use super::*;
use base64::{
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
    Engine,
};
use ring::{
    digest,
    rand::{SecureRandom, SystemRandom},
};
use std::collections::HashMap;

const EXPIRED: &str = "Library disconnected. Connect your server again.";
const INVALID: &str = "Use the final HTTPS server address without credentials, query or fragment.";
const PREFIX: &str = "https://library.nova.invalid/";
struct Library {
    root: Url,
    user: String,
    auth: String,
    files: HashMap<String, String>,
    generation: String,
    download: bool,
}
static JELLY: Mutex<Option<Library>> = Mutex::new(None);
static EMBY: Mutex<Option<Library>> = Mutex::new(None);
static DAV: Mutex<Option<Library>> = Mutex::new(None);
fn slot(jelly: bool) -> &'static Mutex<Option<Library>> {
    if jelly {
        &JELLY
    } else {
        &DAV
    }
}
fn nonce() -> Result<String> {
    let mut id = [0u8; 16];
    SystemRandom::new()
        .fill(&mut id)
        .map_err(|_| "Device ID unavailable")?;
    Ok(URL_SAFE_NO_PAD.encode(id))
}
fn root(raw: &str) -> Result<Url> {
    let mut u = Url::parse(raw).map_err(|_| INVALID)?;
    if u.scheme() != "https"
        || u.host_str().is_none()
        || u.host_str() == Some("library.nova.invalid")
        || !u.username().is_empty()
        || u.password().is_some()
        || u.fragment().is_some()
        || u.query().is_some()
        || raw.len() > 2048
        || ["%2f", "%5c", "%25"]
            .iter()
            .any(|s| u.path().to_ascii_lowercase().contains(s))
    {
        return Err(INVALID);
    }
    if !u.path().ends_with('/') {
        u.path_segments_mut().map_err(|_| INVALID)?.push("");
    }
    Ok(u)
}
fn valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len()) && id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
}
fn jelly_login(
    root: &Url,
    user: &str,
    password: &str,
    emby: bool,
) -> Result<(String, String, bool)> {
    let auth = format!(
        "MediaBrowser Client=\"Nova\", Device=\"Nova Music\", DeviceId=\"{}\", Version=\"0.5.0\"",
        nonce()?
    );
    let auth = if emby {
        auth.replacen("MediaBrowser", "Emby", 1)
    } else {
        auth
    };
    let data = parse(send(
        Request::post(root.join("Users/AuthenticateByName").unwrap().as_str())
            .header("Authorization", &auth)
            .header("Content-Type", "application/json")
            .body(json!({"Username":user,"Pw":password}).to_string()),
    )?)?;
    let token = text(&data["AccessToken"]);
    let id = text(&data["User"]["Id"]);
    if !valid_id(id)
        || token.is_empty()
        || token.len() > 2048
        || !token
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
    {
        return Err("The server did not return a usable session.");
    }
    Ok((
        if emby {
            token.into()
        } else {
            format!("{auth}, Token=\"{token}\"")
        },
        id.into(),
        data["User"]["Policy"]["EnableContentDownloading"] == true,
    ))
}
fn key(user: &str, url: &str) -> String {
    URL_SAFE_NO_PAD.encode(digest::digest(
        &digest::SHA256,
        format!("{user}\0{url}").as_bytes(),
    ))
}
fn register(lib: &mut Library, upstream: &str, name: &str, row: &mut Value) -> Result<()> {
    let url = Url::parse(upstream).map_err(|_| INVALID)?;
    if url.origin() != lib.root.origin()
        || !url.path().starts_with(lib.root.path())
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return Err(INVALID);
    }
    let id = key(&lib.user, url.as_str());
    let format = text(&row["format"]).to_ascii_lowercase();
    let ext = if valid_id(&format) { &format } else { "audio" };

    let alias = format!("{PREFIX}{name}/{id}.{ext}");
    if lib.files.len() >= 20000 && !lib.files.contains_key(&alias) {
        return Err("Session library is full. Reconnect to start over.");
    }
    lib.files.insert(alias.clone(), url.into());
    row["src"] = json!(alias);
    row["id"] = json!(format!("net-{name}-{id}"));
    row["provider"] = json!(name);
    row["canDownload"] = json!(lib.download);
    Ok(())
}
fn jelly_rows(data: &Value, root: &Url, start: usize) -> Result<Value> {
    let rows = data["Items"]
        .as_array()
        .ok_or("Invalid media server response.")?;
    let mut items = vec![];
    for track in rows.iter().take(100) {
        let id = text(&track["Id"]);
        let title = text(&track["Name"]);
        if !valid_id(id)
            || title.is_empty()
            || track["Type"] != "Audio"
            || track["IsFolder"] == true
            || track["LocationType"] == "Virtual"
        {
            continue;
        }
        let artist = track["Artists"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(text)
                    .filter(|x| !x.is_empty())
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default();
        let url = root
            .join(&format!("Audio/{id}/stream?static=true"))
            .unwrap();
        let short = |s: &str| s.chars().take(200).collect::<String>();
        items.push(
            json!({"remote":true,"src":url.as_str(),"title":short(title),
    "artist":short(if artist.is_empty(){text(&track["AlbumArtist"])}else{&artist}),
    "album":short(text(&track["Album"])),"genre":short(text(&track["Genres"][0])),
    "format":short(text(&track["Container"])).to_ascii_uppercase(),
    "duration":track["RunTimeTicks"].as_u64().unwrap_or(0)/10_000_000}),
        );
    }
    let end = start + rows.len();
    let more = !rows.is_empty()
        && end < 20000
        && end < data["TotalRecordCount"].as_u64().unwrap_or(0) as usize;
    Ok(json!({"items":items,"next":more.then(||end.to_string())}))
}
fn page(root: &Url, auth: &str, user: &str, source: &str, a: &Value) -> Result<Value> {
    if source == "webdav" {
        let raw = text(&a["folder"]);
        let folder = if raw.is_empty() {
            root.clone()
        } else {
            Url::parse(raw).map_err(|_| INVALID)?
        };
        if folder.origin() != root.origin()
            || !folder.path().starts_with(root.path())
            || !folder.path().ends_with('/')
            || folder.query().is_some()
            || folder.path().to_ascii_lowercase().contains("%25")
        {
            return Err(INVALID);
        }
        return personal::browse_with_auth(folder.as_str(), Some(auth));
    }
    let start = match text(&a["cursor"]) {
        "" => 0,
        c => c
            .parse::<usize>()
            .ok()
            .filter(|n| *n < 20000)
            .ok_or("Invalid page")?,
    };
    let mut url = if source == "emby" {
        root.join(&format!("Users/{user}/Items"))
    } else {
        root.join("Items")
    }
    .map_err(|_| INVALID)?;
    url.query_pairs_mut()
        .append_pair("UserId", user)
        .append_pair("IncludeItemTypes", "Audio")
        .append_pair("Recursive", "true")
        .append_pair("Fields", "Genres")
        .append_pair("EnableImages", "false")
        .append_pair("SortBy", "SortName")
        .append_pair("SortOrder", "Ascending")
        .append_pair("StartIndex", &start.to_string())
        .append_pair("Limit", "100");
    if !text(&a["q"]).is_empty() {
        url.query_pairs_mut().append_pair("SearchTerm", query(a)?);
    }
    let data = parse(send(
        Request::get(url.as_str())
            .header(
                if source == "emby" {
                    "X-Emby-Token"
                } else {
                    "Authorization"
                },
                auth,
            )
            .body(String::new()),
    )?)?;
    jelly_rows(&data, root, start)
}
fn finish(lib: &mut Library, mut response: Value, source: &str) -> Result<Value> {
    for row in response["items"]
        .as_array_mut()
        .ok_or("No library found.")?
    {
        if row["folder"] == true {
            continue;
        }
        let url = text(&row["src"]).to_owned();
        register(lib, &url, source, row)?;
    }
    Ok(response)
}
fn logout(lib: &Library, source: &str) -> Result<()> {
    send(
        Request::post(lib.root.join("Sessions/Logout").unwrap().as_str())
            .header(
                if source == "emby" {
                    "X-Emby-Token"
                } else {
                    "Authorization"
                },
                &lib.auth,
            )
            .body(String::new()),
    )?;
    Ok(())
}
pub(super) fn status(s: &mut Value) {
    for (name, lib) in [("jellyfin", &JELLY), ("emby", &EMBY), ("webdav", &DAV)] {
        s[name] = json!(lib.lock().unwrap().is_some());
    }
}
pub(super) fn handle(a: &Value) -> Result<Value> {
    let source = text(&a["source"]);
    let jelly = match source {
        "emby" | "jellyfin" => true,
        "webdav" => false,
        _ => return Err("Choose a library."),
    };
    let session = if source == "emby" { &EMBY } else { slot(jelly) };
    match text(&a["method"]) {
        "serverDisconnect" => {
            let old = session.lock().unwrap().take();
            let revoked = old.is_none_or(|lib| !jelly || logout(&lib, source).is_ok());
            Ok(json!({"revoked":revoked}))
        }
        "serverConnect" => {
            if session.lock().unwrap().is_some() {
                return Err("Disconnect this library before switching accounts.");
            }
            let root = root(text(&a["url"]))?;
            let user = text(&a["user"]);
            let pass = a["password"].as_str().unwrap_or_default();
            if user.is_empty()
                || user.len() > 250
                || pass.len() > 2048
                || user.chars().any(char::is_control)
                || (!jelly && user.contains(':'))
            {
                return Err("Enter a valid library username.");
            }
            let generation = nonce()?;
            let (auth, user, download) = if jelly {
                jelly_login(&root, user, pass, source == "emby")?
            } else {
                (
                    format!("Basic {}", STANDARD.encode(format!("{user}:{pass}"))),
                    user.to_owned(),
                    true,
                )
            };
            let mut lib = Library {
                root,
                auth,
                user,
                files: HashMap::new(),
                generation,
                download,
            };
            let result = page(&lib.root, &lib.auth, &lib.user, source, &Value::Null)
                .and_then(|r| finish(&mut lib, r, source));
            if result.is_ok() {
                let mut locked = session.lock().unwrap();
                if locked.is_some() {
                    drop(locked);
                    if jelly {
                        let _ = logout(&lib, source);
                    }
                    return Err("Already connected.");
                }
                *locked = Some(lib);
            } else if jelly {
                let _ = logout(&lib, source);
            }
            result
        }
        _ => {
            let (root, user, auth, generation) = {
                let lock = session.lock().unwrap();
                let lib = lock.as_ref().ok_or(EXPIRED)?;
                (
                    lib.root.clone(),
                    lib.user.clone(),
                    lib.auth.clone(),
                    lib.generation.clone(),
                )
            };
            let result = page(&root, &auth, &user, source, a)?;
            let mut lock = session.lock().unwrap();
            let lib = lock
                .as_mut()
                .filter(|l| l.generation == generation)
                .ok_or(EXPIRED)?;
            finish(lib, result, source)
        }
    }
}
pub fn resolve_media(alias: &str, download: bool) -> Result<Option<(String, String)>> {
    if !alias.starts_with(PREFIX) {
        return Ok(None);
    }
    for session in [&JELLY, &EMBY, &DAV] {
        let lock = session.lock().unwrap();
        if let Some(lib) = lock.as_ref() {
            if let Some(link) = lib.files.get(alias) {
                if download && !lib.download {
                    return Err("This library permits playback only.");
                }
                return Ok(Some((link.clone(), lib.auth.clone())));
            }
        }
    }
    Err(EXPIRED)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn example() -> Library {
        Library {
            root: root("https://example.org/fin").unwrap(),
            user: "listener".into(),
            auth: "fake".into(),
            files: HashMap::new(),
            generation: "sample".into(),
            download: false,
        }
    }
    #[test]
    fn jelly_queue_has_only_opaque_aliases() {
        let mut lib = example();
        let page=jelly_rows(&json!({"TotalRecordCount":120,"Items":[
   {"Type":"Audio","Id":"1234","Name":"North","Artists":["Jane","Lou"],"RunTimeTicks":50000000,"Container":"flac","Path":"/private"},
   {"Type":"Video","Id":"123","Name":"Hidden"},{"Type":"Audio","Id":"../bad","Name":"Bad"}
  ]}),&lib.root,0).unwrap();
        let result = finish(&mut lib, page, "jellyfin").unwrap();
        assert_eq!(result["items"].as_array().unwrap().len(), 1);
        let row = &result["items"][0];
        assert_eq!(row["duration"], 5);
        assert_eq!(row["artist"], "Jane, Lou");
        assert_eq!(row["canDownload"], false);
        assert_eq!(result["next"], "3");
        assert_eq!(
            lib.files[text(&row["src"])],
            "https://example.org/fin/Audio/1234/stream?static=true"
        );
        for s in ["private", "example.org", "fake", "listener"] {
            assert!(!result.to_string().contains(s));
        }
    }
    #[test]
    fn emby_does_not_share_jellyfin_media_keys() {
        let mut lib = example();
        let mut row = json!({"format":"FLAC"});
        register(
            &mut lib,
            "https://example.org/fin/Audio/2/stream",
            "emby",
            &mut row,
        )
        .unwrap();
        assert!(text(&row["src"]).starts_with("https://library.nova.invalid/emby/"));
        assert!(resolve_media(text(&row["src"]), false).is_err());
        assert!(!row.to_string().contains("fake"));
    }
    #[test]
    fn library_scope_and_expired_aliases() {
        for bad in [
            "http://example.org",
            "https://a:b@example.org",
            "https://example.org/?key=s",
            "https://example.org/#x",
        ] {
            assert!(root(bad).is_err());
        }
        let mut l = example();
        for bad in [
            "https://another.org/fin/a.mp3",
            "https://example.org/finish/b.mp3",
            "https://example.org/fin/../b.mp3",
        ] {
            assert!(register(&mut l, bad, "webdav", &mut json!({})).is_err())
        }
        assert!(resolve_media("https://library.nova.invalid/fake", false).is_err());
        assert!(resolve_media("https://example.org/a.mp3", false)
            .unwrap()
            .is_none());
        assert!(super::super::request(&json!({"method":"resolve_media"})).is_err());
    }
}
