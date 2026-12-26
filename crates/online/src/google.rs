// Session-only YouTube authorization. Android obtains a scoped grant through
// Google Play services. Desktop uses a browser and a one-shot loopback listener.
use super::*;
use std::time::Instant;

#[derive(Default)]
struct Session {
    epoch: u64,
    pending: bool,
    issue: Option<&'static str>,
    grant: Option<(String, Instant)>,
}
static SESSION: LazyLock<Mutex<Session>> = LazyLock::new(Mutex::default);
pub fn disconnect() {
    let mut s = SESSION.lock().unwrap();
    *s = Session {
        epoch: s.epoch + 1,
        ..Session::default()
    };
}
pub fn token() -> Option<String> {
    let mut s = SESSION.lock().unwrap();
    if s.grant
        .as_ref()
        .is_some_and(|(_, expires)| Instant::now() >= *expires)
    {
        s.grant = None;
        s.issue = Some("Google session expired. Sign in again.");
    }
    s.grant.as_ref().map(|(v, _)| v.clone())
}
pub fn status(out: &mut Value) {
    let connected = token().is_some();
    let s = SESSION.lock().unwrap();
    out["google"] = json!(connected);
    out["googlePending"] = json!(s.pending);
    out["googleIssue"] = json!(s.issue);
    if connected {
        out["youtube"] = json!(true)
    }
}
#[cfg(target_os = "android")]
pub fn accept(value: String) {
    disconnect();
    if !value.is_empty() {
        SESSION.lock().unwrap().grant = Some((value, Instant::now() + Duration::from_secs(3300)));
    }
}
#[cfg(not(target_os = "android"))]
pub fn login(a: &Value) -> Result<Value> {
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
    use ring::digest;
    use std::{net::TcpListener, thread};
    let client = text(&a["client"]).to_owned();
    let secret = text(&a["secret"]).to_owned();
    if !client.ends_with(".apps.googleusercontent.com") || client.len() > 256 || secret.len() > 256
    {
        return Err("Use a Google Desktop OAuth client ID.");
    }
    let verifier = spotify::random()?;
    let state = spotify::random()?;
    let challenge = URL_SAFE_NO_PAD.encode(digest::digest(&digest::SHA256, verifier.as_bytes()));
    let listener =
        TcpListener::bind(("127.0.0.1", 0)).map_err(|_| "Cannot open Google sign-in listener")?;
    listener
        .set_nonblocking(true)
        .map_err(|_| "Cannot start sign-in")?;
    let redirect = format!(
        "http://{}/callback",
        listener.local_addr().map_err(|_| "No callback address")?
    );
    let url = Url::parse_with_params(
        "https://accounts.google.com/o/oauth2/v2/auth",
        [
            ("client_id", client.as_str()),
            ("redirect_uri", &redirect),
            ("response_type", "code"),
            ("scope", "https://www.googleapis.com/auth/youtube.readonly"),
            ("state", &state),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
            ("prompt", "select_account"),
        ],
    )
    .unwrap();
    disconnect();
    let epoch = {
        let mut s = SESSION.lock().unwrap();
        s.pending = true;
        s.epoch
    };
    thread::spawn(move || {
        let result =
            spotify::listen_for(listener, &state, || SESSION.lock().unwrap().epoch == epoch)
                .and_then(|code| {
                    let mut form = url::form_urlencoded::Serializer::new(String::new());
                    form.extend_pairs([
                        ("code", code.as_str()),
                        ("code_verifier", &verifier),
                        ("client_id", &client),
                        ("redirect_uri", &redirect),
                        ("grant_type", "authorization_code"),
                    ]);
                    if !secret.is_empty() {
                        form.append_pair("client_secret", &secret);
                    }
                    let data = parse(send(
                        Request::post("https://oauth2.googleapis.com/token")
                            .header("Content-Type", "application/x-www-form-urlencoded")
                            .body(form.finish()),
                    )?)?;
                    let access = text(&data["access_token"]);
                    if access.is_empty() {
                        return Err("Google did not grant access");
                    }
                    Ok((
                        access.to_owned(),
                        Instant::now()
                            + Duration::from_secs(
                                data["expires_in"]
                                    .as_u64()
                                    .unwrap_or(3600)
                                    .min(3600)
                                    .saturating_sub(60),
                            ),
                    ))
                });
        let mut s = SESSION.lock().unwrap();
        if s.epoch == epoch {
            s.pending = false;
            match result {
                Ok(grant) => s.grant = Some(grant),
                Err(e) => s.issue = Some(e),
            }
        }
    });
    Ok(json!({"launch":url.as_str()}))
}
