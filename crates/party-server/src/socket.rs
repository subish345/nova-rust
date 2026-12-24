use crate::{http::bearer, room::Outbound, App, Error};
use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Path, State,
    },
    http::{header::SEC_WEBSOCKET_PROTOCOL, HeaderMap, Uri},
    response::Response,
};
use serde_json::{json, Value};
use tokio::{
    sync::mpsc,
    time::{self, Duration, Instant},
};

const VERSION: &str = "nova.v1";
const TOKEN_PREFIX: &str = "nova.token.";

fn protocol_token(headers: &HeaderMap) -> Result<&str, Error> {
    let offered = headers
        .get_all(SEC_WEBSOCKET_PROTOCOL)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .map(str::trim);
    let (mut version, mut token) = (false, None);
    for proto in offered {
        version |= proto == VERSION;
        if let Some(value) = proto.strip_prefix(TOKEN_PREFIX) {
            if value.is_empty() || token.replace(value).is_some() {
                return Err(Error::AUTH);
            }
        }
    }
    token.filter(|_| version).ok_or(Error::AUTH)
}

pub(crate) async fn upgrade(
    State(app): State<App>,
    Path(code): Path<String>,
    uri: Uri,
    headers: HeaderMap,
    upgrade: WebSocketUpgrade,
) -> Result<Response, Error> {
    if uri.query().is_some() {
        return Err(Error::AUTH);
    }
    let token = bearer(&headers)
        .or_else(|_| protocol_token(&headers))?
        .to_owned();
    app.db().room(&code)?.authenticate(&token)?;
    let size = app.cfg.frame_bytes;
    Ok(upgrade
        .protocols([VERSION])
        .max_message_size(size)
        .max_frame_size(size)
        .on_upgrade(move |socket| serve(app, crate::normalize_code(&code), token, socket)))
}

async fn serve(app: App, code: String, token: String, mut ws: WebSocket) {
    let (tx, mut rx) = mpsc::channel(64);
    let connection = tx.downgrade();
    {
        let mut db = app.db();
        let Some(room) = db.rooms.get_mut(&code) else {
            return;
        };
        if room.connect(&token, tx, app.now()).is_err() {
            return;
        }
    }
    drop(token);
    let idle = Duration::from_millis(app.cfg.idle_ms);
    let mut deadline = Instant::now() + idle;
    loop {
        tokio::select! {
            _=time::sleep_until(deadline)=>break,
            outgoing=rx.recv()=> {
                let (text,closing)=match outgoing {
                    Some(Outbound::Frame(frame))=>(frame,false),
                    Some(Outbound::Bye(reason))=>(json!({"type":"bye","reason":reason}).to_string(),true),
                    None=>break,
                };
                let write=ws.send(Message::Text(text.into()));
                if !matches!(time::timeout(Duration::from_secs(5),write).await,Ok(Ok(()))) || closing {break}
            }
            incoming=ws.recv()=> {
                deadline=Instant::now()+idle;
                let frame=match incoming {
                    Some(Ok(Message::Text(text)))=>Some(serde_json::from_str(&text).unwrap_or(Value::Null)),
                    Some(Ok(Message::Binary(_)))=>Some(Value::Null),
                    Some(Ok(Message::Ping(_) | Message::Pong(_)))=>None,
                    _=>break,
                };
                let mut db=app.db();
                let Some(room)=db.rooms.get_mut(&code) else {break};
                room.receive(&connection,frame,app.now(),&app.cfg);
            }
        }
    }
    if let Some(room) = app.db().rooms.get_mut(&code) {
        room.disconnect(&connection, app.now());
    }
    let _ = time::timeout(Duration::from_secs(1), ws.send(Message::Close(None))).await;
}
