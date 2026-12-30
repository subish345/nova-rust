//! Last.fm desktop authorization. Only explicitly provided application credentials
//! are accepted. No cookies, user passwords, or packaged application secrets.
use super::*;
use std::collections::BTreeMap;
use std::time::Instant;
const ENDPOINT: &str = "https://ws.audioscrobbler.com/2.0/";
const INVALID: &str = "Check your Last.fm API key and shared secret.";
const OFF: &str = "Connect Last.fm before submitting listens.";
#[derive(Clone)]
struct Client {
    key: String,
    secret: String,
    pending: String,
    session: String,
    created: Instant,
}
static CLIENT: Mutex<Option<Client>> = Mutex::new(None);
fn valid(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit())
}
fn form(method: &str, c: &Client, items: &[(&str, &str)]) -> String {
    let mut fields = BTreeMap::from([("api_key", c.key.as_str()), ("method", method)]);
    for &(key, value) in items {
        fields.insert(key, value);
    }
    let mut signature = String::new();
    for (name, value) in &fields {
        signature.push_str(name);
        signature.push_str(value);
    }
    signature.push_str(&c.secret);
    // The desktop API specifies this checksum over sorted, unescaped fields.
    let sig = format!("{:x}", md5::compute(signature.as_bytes()));
    url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(fields)
        .append_pair("api_sig", &sig)
        .append_pair("format", "json")
        .finish()
}
fn api(method: &str, c: &Client, items: &[(&str, &str)], write: bool) -> Result<Value> {
    let body = form(method, c, items);
    let request = if write {
        Request::post(ENDPOINT)
            .header("Content-Type", "application/x-www-form-urlencoded")
            .body(body)
    } else {
        Request::get(format!("{ENDPOINT}?{body}")).body(String::new())
    };
    let result = parse(send(request)?)?;
    match result["error"].as_u64() {
        None => Ok(result),
        Some(14) => Err("Approve Nova on Last.fm, then choose Finish sign-in."),
        Some(9 | 15) => Err("Session expired. Reconnect Last.fm."),
        Some(10 | 13) => Err(INVALID),
        _ => Err("Last.fm declined this request."),
    }
}
pub(super) fn state() -> &'static str {
    let mut lock = CLIENT.lock().unwrap();
    if lock
        .as_ref()
        .is_some_and(|c| c.session.is_empty() && c.created.elapsed() > Duration::from_secs(3600))
    {
        *lock = None;
    }
    match lock.as_ref() {
        Some(c) if !c.session.is_empty() => "ready",
        Some(_) => "pending",
        None => "",
    }
}
pub(super) fn handle(a: &Value) -> Result<Value> {
    match text(&a["method"]) {
        "lastfmStart" => {
            let key = text(&a["key"]);
            let secret = text(&a["secret"]);
            if !valid(key) || !valid(secret) {
                return Err(INVALID);
            }
            let mut c = Client {
                key: key.into(),
                secret: secret.into(),
                pending: String::new(),
                session: String::new(),
                created: Instant::now(),
            };
            let result = api("auth.getToken", &c, &[], false)?;
            let token = text(&result["token"]);
            if token.is_empty()
                || token.len() > 128
                || !token
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
            {
                return Err("Unable to start Last.fm sign-in.");
            }
            c.pending = token.into();
            let mut url = Url::parse("https://www.last.fm/api/auth/").unwrap();
            url.query_pairs_mut()
                .append_pair("api_key", key)
                .append_pair("token", token);
            *CLIENT.lock().unwrap() = Some(c);
            Ok(json!({"launch":url.as_str()}))
        }
        "lastfmStop" => {
            *CLIENT.lock().unwrap() = None;
            Ok(json!({}))
        }
        "lastfmFinish" => {
            if state() != "pending" {
                return Err(OFF);
            }
            let c = CLIENT.lock().unwrap().clone().ok_or(OFF)?;
            let result = api("auth.getSession", &c, &[("token", &c.pending)], false)?;
            let session = text(&result["session"]["key"]);
            if session.is_empty() || session.len() > 256 {
                return Err(OFF);
            }
            let mut lock = CLIENT.lock().unwrap();
            let account = lock
                .as_mut()
                .filter(|v| v.pending == c.pending)
                .ok_or(OFF)?;
            account.pending.clear();
            account.session = session.into();
            Ok(json!({}))
        }
        "lastfmNow" | "lastfmListen" => {
            let c = CLIENT
                .lock()
                .unwrap()
                .clone()
                .filter(|c| !c.session.is_empty())
                .ok_or(OFF)?;
            let data = listens::metadata(a)?;
            let track = &data["payload"][0]["track_metadata"];
            let mut fields = vec![
                ("artist", text(&track["artist_name"])),
                ("track", text(&track["track_name"])),
                ("sk", c.session.as_str()),
            ];
            let album = text(&track["release_name"]);
            if !album.is_empty() {
                fields.push(("album", album))
            }
            let ts = a["time"].as_u64().unwrap_or_default().to_string();
            let method = if a["method"] == "lastfmListen" {
                fields.push(("timestamp", &ts));
                "track.scrobble"
            } else {
                "track.updateNowPlaying"
            };
            let result = api(method, &c, &fields, true)?;
            if result["scrobbles"]["@attr"]["ignored"] == 1 {
                return Err("Last.fm ignored this listen.");
            }
            Ok(json!({}))
        }
        _ => Err("Unknown Last.fm method"),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn request_keeps_secret_out_of_body_and_escapes_values() {
        let c = Client {
            key: "sample".into(),
            secret: "private example".into(),
            pending: String::new(),
            session: String::new(),
            created: Instant::now(),
        };
        let value = form(
            "track.scrobble",
            &c,
            &[("track", "A+B & C"), ("artist", "Name")],
        );
        assert_eq!(
            value,
            form(
                "track.scrobble",
                &c,
                &[("artist", "Name"), ("track", "A+B & C")]
            )
        );
        assert!(value.contains("A%2BB+%26+C"));
        assert!(!value.contains("private"));
        assert!(value.contains("api_sig="));
    }
    #[test]
    fn no_implicit_authorization() {
        assert_eq!(state(), "");
        assert!(handle(&json!({"method":"lastfmStart","key":"bad"})).is_err());
        assert!(handle(&json!({"method":"lastfmListen","time":123})).is_err());
    }
}
