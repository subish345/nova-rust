use super::*;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use ring::{
    digest,
    rand::{SecureRandom, SystemRandom},
};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    thread,
    time::Instant,
};

const REDIRECT: &str = "http://127.0.0.1:43821/callback";
const RECONNECT: &str = "Reconnect Spotify to read your library.";
#[derive(Clone)]
struct Login {
    client: String,
    access: String,
    refresh: String,
    expires: Instant,
}
#[derive(Default)]
struct Account {
    generation: u64,
    waiting: bool,
    problem: Option<&'static str>,
    login: Option<Login>,
}
static ACCOUNT: LazyLock<Mutex<Account>> = LazyLock::new(Mutex::default);
static REFRESH: Mutex<()> = Mutex::new(());

pub(super) fn valid_id(s: &str) -> bool {
    s.len() == 22 && s.bytes().all(|c| c.is_ascii_alphanumeric())
}
pub(super) fn status(youtube: bool) -> Value {
    let a = ACCOUNT.lock().unwrap();
    json!({"spotify":a.login.is_some(),"pending":a.waiting,"problem":a.problem,"youtube":youtube})
}
pub(super) fn logout() {
    let mut a = ACCOUNT.lock().unwrap();
    *a = Account {
        generation: a.generation + 1,
        ..Account::default()
    };
}
pub(super) fn random() -> Result<String> {
    let mut bytes = [0; 32];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| "Unable to start sign-in.")?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}
fn token(client: &str, pairs: &[(&str, &str)], previous: &str) -> Result<Login> {
    let body = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("client_id", client)
        .extend_pairs(pairs)
        .finish();
    let data = parse(send(
        Request::post("https://accounts.spotify.com/api/token")
            .header("Content-Type", "application/x-www-form-urlencoded")
            .body(body),
    )?)?;
    let access = text(&data["access_token"]);
    let refresh = data["refresh_token"].as_str().unwrap_or(previous);
    if access.is_empty() || refresh.is_empty() {
        return Err(RECONNECT);
    }
    Ok(Login {
        client: client.into(),
        access: access.into(),
        refresh: refresh.into(),
        expires: Instant::now()
            + Duration::from_secs(
                data["expires_in"]
                    .as_u64()
                    .unwrap_or(3600)
                    .min(86400)
                    .saturating_sub(60),
            ),
    })
}
fn callback(line: &str, state: &str) -> Option<Result<String>> {
    let uri = line.strip_prefix("GET ")?.split_whitespace().next()?;
    let pairs =
        url::form_urlencoded::parse(uri.strip_prefix("/callback?")?.as_bytes()).collect::<Vec<_>>();
    let field = |name: &str| {
        pairs
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_ref())
    };
    if field("state")? != state {
        return None;
    }
    Some(
        field("code")
            .filter(|v| !v.is_empty())
            .map(String::from)
            .ok_or("Sign-in was cancelled."),
    )
}
pub(super) fn listen_for(
    listener: TcpListener,
    state: &str,
    active: impl Fn() -> bool,
) -> Result<String> {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(180) {
        if !active() {
            return Err("Cancelled.");
        }
        let (mut conn, _) = match listener.accept() {
            Ok(conn) => conn,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(90));
                continue;
            }
            Err(_) => return Err("Could not receive the browser callback."),
        };
        if conn.set_read_timeout(Some(Duration::from_secs(2))).is_err() {
            continue;
        }
        let _ = conn.set_write_timeout(Some(Duration::from_secs(2)));
        let mut line = String::new();
        let mut input = BufReader::new((&conn).take(16384));
        if input.read_line(&mut line).is_err() {
            continue;
        }
        let res = callback(&line, state);
        let mut buf = String::new();
        while input.read_line(&mut buf).unwrap_or(0) > 0 && !buf.trim().is_empty() {
            buf.clear()
        }
        let message = if res.is_some() {
            "Return to Nova to check your connection."
        } else {
            "This is not an active Nova sign-in."
        };
        let _=write!(conn,"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nCache-Control: no-store\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{}",message.len(),message);
        if let Some(result) = res {
            return result;
        }
    }
    Err("Sign-in timed out. Please reconnect.")
}
pub(super) fn login(client: &str) -> Result<Value> {
    if client.len() != 32 || !client.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err("Enter the 32-character Spotify client ID.");
    }
    let verifier = random()?;
    let state = random()?;
    let challenge = URL_SAFE_NO_PAD.encode(digest::digest(&digest::SHA256, verifier.as_bytes()));
    let url = Url::parse_with_params(
        "https://accounts.spotify.com/authorize",
        [
            ("response_type", "code"),
            ("client_id", client),
            (
                "scope",
                "user-library-read playlist-read-private playlist-read-collaborative",
            ),
            ("redirect_uri", REDIRECT),
            ("state", &state),
            ("code_challenge_method", "S256"),
            ("code_challenge", &challenge),
        ],
    )
    .unwrap();
    let listener = TcpListener::bind(("127.0.0.1", 43821))
        .map_err(|_| "The Spotify sign-in port (43821) is busy. Retry in a moment.")?;
    listener
        .set_nonblocking(true)
        .map_err(|_| "Could not start sign-in.")?;
    let client = client.to_owned();
    let generation = {
        let mut a = ACCOUNT.lock().unwrap();
        *a = Account {
            generation: a.generation + 1,
            waiting: true,
            ..Account::default()
        };
        a.generation
    };
    thread::spawn(move || {
        let result = listen_for(listener, &state, || {
            ACCOUNT.lock().unwrap().generation == generation
        })
        .and_then(|code| {
            token(
                &client,
                &[
                    ("grant_type", "authorization_code"),
                    ("code", &code),
                    ("redirect_uri", REDIRECT),
                    ("code_verifier", &verifier),
                ],
                "",
            )
        });
        let mut a = ACCOUNT.lock().unwrap();
        if a.generation == generation {
            a.waiting = false;
            match result {
                Ok(login) => a.login = Some(login),
                Err(msg) => a.problem = Some(msg),
            }
        }
    });
    Ok(json!({"launch":url.as_str()}))
}
fn session() -> Result<(String, u64)> {
    let _guard = REFRESH.lock().unwrap();
    let (login, generation) = {
        let a = ACCOUNT.lock().unwrap();
        (a.login.clone().ok_or(RECONNECT)?, a.generation)
    };
    if login.expires > Instant::now() {
        return Ok((login.access, generation));
    }
    let new = token(
        &login.client,
        &[
            ("grant_type", "refresh_token"),
            ("refresh_token", &login.refresh),
        ],
        &login.refresh,
    )
    .map_err(|_| RECONNECT)?;
    let mut a = ACCOUNT.lock().unwrap();
    if a.generation != generation {
        return Err(RECONNECT);
    }
    let access = new.access.clone();
    a.login = Some(new);
    Ok((access, generation))
}
fn page(data: &Value, method: &str, start: usize) -> Result<Value> {
    let tracks = if method == "spotify" {
        &data["tracks"]
    } else {
        data
    };
    let raw = tracks["items"]
        .as_array()
        .ok_or("Unexpected Spotify response.")?;
    let items:Vec<_>=raw.iter().filter_map(|item|{
        let t=item.get("item").or_else(||item.get("track")).unwrap_or(item);
        let id=text(&t["id"]);
        if !valid_id(id)||text(&t["name"]).is_empty(){return None}
        if method=="playlists"{
            return Some(json!({"key":id,"title":t["name"],"artist":t["owner"]["display_name"],"playlist":true}))
        }
        if t["type"]!="track" || t["is_local"]==true{return None}
        let credits:Vec<_>=t["artists"].as_array()?.iter().map(|c|text(&c["name"])).collect();
        Some(json!({"key":id,"title":t["name"],"artist":credits.join(", "),"album":t["album"]["name"],"ms":t["duration_ms"]}))
    }).collect();
    let end = start + raw.len();
    Ok(
        json!({"items":items,"next":(end>start&&end<=1000&&tracks["next"].is_string()).then(||end.to_string())}),
    )
}
pub(super) fn browse(a: &Value) -> Result<Value> {
    let method = text(&a["method"]);
    let path = match method {
        "spotify" => "search".into(),
        "liked" => "me/tracks".into(),
        "playlists" => "me/playlists".into(),
        "playlist" if valid_id(text(&a["playlist"])) => {
            format!("playlists/{}/items", text(&a["playlist"]))
        }
        _ => return Err("Choose a Spotify playlist."),
    };
    let mut u = Url::parse(&format!("https://api.spotify.com/v1/{path}")).unwrap();
    let start = offset(a)?;
    if method == "spotify" {
        u.query_pairs_mut()
            .append_pair("q", query(a)?)
            .append_pair("type", "track");
    }
    u.query_pairs_mut()
        .append_pair("limit", if method == "spotify" { "10" } else { "50" })
        .append_pair("offset", &start.to_string());
    let (access, generation) = session()?;
    let data = parse(send(
        Request::get(u.as_str())
            .header("Authorization", format!("Bearer {access}"))
            .body(String::new()),
    )?)?;
    if ACCOUNT.lock().unwrap().generation != generation {
        return Err(RECONNECT);
    }
    page(&data, method, start)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn callback_requires_exact_state_and_route() {
        assert!(callback("GET /callback?code=x&state=other HTTP/1.1", "ok").is_none());
        assert!(callback("GET /wrong?code=x&state=ok HTTP/1.1", "ok").is_none());
        assert_eq!(
            callback("GET /callback?code=abc&state=ok HTTP/1.1", "ok")
                .unwrap()
                .unwrap(),
            "abc"
        );
        assert!(
            callback("GET /callback?error=access_denied&state=ok HTTP/1.1", "ok")
                .unwrap()
                .is_err()
        );
    }
    #[test]
    fn playlist_skips_missing_and_non_music_but_counts_offsets() {
        let t = json!({"id":"1234567890123456789012","name":"Title","type":"track","artists":[{"name":"A"},{"name":"B"}],"duration_ms":140000,"preview_url":"private"});
        let response = json!({"items":[{"item":t},{"track":null},{"item":{"type":"episode"}},{"track":t}],"next":"ignored"});
        let result = page(&response, "playlist", 50).unwrap();
        assert_eq!(result["items"].as_array().unwrap().len(), 2);
        assert_eq!(result["items"][0]["artist"], "A, B");
        assert_eq!(result["next"], "54");
        assert!(!result.to_string().contains("private"));
    }
}
