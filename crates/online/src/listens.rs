//! Optional, process-local ListenBrainz authorization. No offline outbox.
use super::*;
static TOKEN: Mutex<Option<String>> = Mutex::new(None);
const INVALID: &str = "Check your ListenBrainz user token.";

pub(super) fn connected() -> bool {
    TOKEN.lock().unwrap().is_some()
}
pub(super) fn connect(token: &str) -> Result<Value> {
    if token.is_empty() {
        *TOKEN.lock().unwrap() = None;
        return Ok(json!({}));
    }
    if !(20..=128).contains(&token.len())
        || !token
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-')
    {
        return Err(INVALID);
    }
    let response = parse(send(
        Request::get("https://api.listenbrainz.org/1/validate-token")
            .header("Authorization", format!("Token {token}"))
            .body(String::new()),
    )?)?;
    if response["valid"] != true {
        return Err(INVALID);
    }
    *TOKEN.lock().unwrap() = Some(token.to_owned());
    Ok(json!({}))
}
pub(super) fn metadata(a: &Value) -> Result<Value> {
    let mut track = json!({});
    for (key, out) in [
        ("title", "track_name"),
        ("artist", "artist_name"),
        ("album", "release_name"),
    ] {
        let val = text(&a[key]);
        if val.is_empty() && key == "album" {
            continue;
        }
        if val.is_empty() || val.contains("://") || val.starts_with('/') || val.contains('\\') {
            return Err("Missing or private track metadata.");
        }
        track[out] = json!(val.chars().take(250).collect::<String>());
    }
    let timestamp = a["time"].as_u64().ok_or("Missing listen time.")?;
    Ok(json!({"listen_type":"single","payload":[{"listened_at":timestamp,"track_metadata":track}]}))
}
pub(super) fn submit(a: &Value) -> Result<Value> {
    let token = TOKEN
        .lock()
        .unwrap()
        .clone()
        .ok_or("ListenBrainz is disconnected.")?;
    let body = metadata(a)?;
    send(
        Request::post("https://api.listenbrainz.org/1/submit-listens")
            .header("Authorization", format!("Token {token}"))
            .header("Content-Type", "application/json")
            .body(body.to_string()),
    )?;
    Ok(json!({}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_explicit_metadata_is_submitted() {
        let payload=metadata(&json!({"title":"One","artist":"A","time":100,"src":"private","cover":"private","id":"private"})).unwrap();
        assert!(!payload.to_string().contains("private"));
        assert_eq!(payload["payload"][0]["track_metadata"]["artist_name"], "A");
        assert!(metadata(&json!({"title":"https://example.org","artist":"A","time":100})).is_err());
        assert!(!connected());
        assert!(submit(&json!({})).is_err())
    }
}
