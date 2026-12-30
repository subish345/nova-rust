use crate::{
    discovery,
    room::{code, Identity, Room},
    socket, App, Error,
};
use axum::{
    extract::{ConnectInfo, DefaultBodyLimit, Path, Request, State},
    http::{header::*, HeaderMap, Method, StatusCode},
    middleware::{self, Next},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use serde_json::{json, Value};
use std::net::{IpAddr, SocketAddr};

type JsonResult = Result<Json<Value>, Error>;

pub(crate) fn router(app: App) -> Router {
    Router::new()
        .route("/healthz", get(|| async { Json(json!({"ok":true})) }))
        .route(
            "/api/time",
            get(|State(app): State<App>| async move { Json(json!({"serverMs":app.now()})) }),
        )
        .route("/api/parties", post(create))
        .route("/api/parties/{code}/join", post(join))
        .route("/api/parties/{code}/leave", post(leave))
        .route("/api/parties/{code}/preview", get(preview))
        .route("/api/parties/{code}", get(snapshot))
        .route("/invite/{code}", get(invite))
        .route("/ws/parties/{code}", get(socket::upgrade))
        .route("/api/presence", post(discovery::presence))
        .route("/api/stats/live", get(discovery::stats))
        .route("/api/stats/live/badge.svg", get(discovery::badge))
        .route("/api/ai/recommend", post(discovery::recommend))
        .layer(DefaultBodyLimit::max(app.cfg.body_bytes))
        .layer(middleware::from_fn_with_state(app.clone(), browser))
        .with_state(app)
}

async fn browser(State(app): State<App>, req: Request, next: Next) -> Response {
    let origin = req.headers().get(ORIGIN).cloned();
    let public = req.uri().path().starts_with("/api/stats/live");
    if !public
        && origin
            .as_ref()
            .is_some_and(|o| !app.cfg.allowed_origins.iter().any(|s| o == s))
        || req.headers().get_all(ORIGIN).iter().count() > 1
    {
        return Error::ORIGIN.into_response();
    }
    let preflight = req.method() == Method::OPTIONS;
    let mut response = if preflight {
        StatusCode::NO_CONTENT.into_response()
    } else {
        next.run(req).await
    };
    let headers = response.headers_mut();
    headers.insert(CACHE_CONTROL, "no-store".parse().unwrap());
    headers.insert(X_CONTENT_TYPE_OPTIONS, "nosniff".parse().unwrap());
    if let Some(origin) = origin {
        headers.insert(ACCESS_CONTROL_ALLOW_ORIGIN, origin);
        headers.insert(VARY, "Origin".parse().unwrap());
        if preflight {
            headers.insert(
                ACCESS_CONTROL_ALLOW_HEADERS,
                "content-type, authorization".parse().unwrap(),
            );
            headers.insert(
                ACCESS_CONTROL_ALLOW_METHODS,
                "GET, POST, OPTIONS".parse().unwrap(),
            );
            headers.insert(ACCESS_CONTROL_MAX_AGE, "600".parse().unwrap());
        }
    }
    response
}

pub(crate) fn ip(app: &App, peer: SocketAddr, headers: &HeaderMap) -> IpAddr {
    if app.cfg.trust_proxy {
        if let Some(ip) = headers
            .get("x-forwarded-for")
            .and_then(|s| s.to_str().ok())
            .and_then(|s| s.split(',').next())
            .and_then(|s| s.trim().parse().ok())
        {
            return ip;
        }
    }
    peer.ip()
}

pub(crate) fn bearer(headers: &HeaderMap) -> Result<&str, Error> {
    headers
        .get(AUTHORIZATION)
        .and_then(|h| h.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .filter(|t| !t.is_empty())
        .ok_or(Error::AUTH)
}

fn identity(payload: Value) -> Result<Identity, Error> {
    let mut identity: Identity =
        serde_json::from_value(payload).map_err(|_| Error::invalid("invalid_identity"))?;
    identity.validate()?;
    Ok(identity)
}

async fn create(
    State(app): State<App>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Result<(StatusCode, Json<Value>), Error> {
    let identity = identity(body)?;
    let mut store = app.db();
    let now = app.now();
    if !store.create.allow(
        ip(&app, peer, &headers),
        now,
        app.cfg.creates_per_minute,
        app.cfg.limit_entries,
    ) {
        return Err(Error::LIMIT);
    }
    if store.rooms.len() >= app.cfg.max_parties {
        return Err(Error(
            StatusCode::SERVICE_UNAVAILABLE,
            "server_full",
            "All rooms are occupied.",
        ));
    }
    let mut key = code();
    while store.rooms.contains_key(&key) {
        key = code()
    }
    let mut room = Room::new(
        key.clone(),
        identity.max_members.unwrap_or(app.cfg.max_members),
        identity.autoplay_enabled.unwrap_or(false),
        now,
    );
    let reply = room.join(identity, now)?;
    store.rooms.insert(key, room);
    Ok((StatusCode::CREATED, Json(reply)))
}

async fn join(
    State(app): State<App>,
    Path(raw): Path<String>,
    Json(body): Json<Value>,
) -> JsonResult {
    let identity = identity(body)?;
    Ok(Json(app.db().room(&raw)?.join(identity, app.now())?))
}

async fn snapshot(
    State(app): State<App>,
    Path(raw): Path<String>,
    headers: HeaderMap,
) -> JsonResult {
    let token = bearer(&headers)?;
    let mut store = app.db();
    let room = store.room(&raw)?;
    room.authenticate(token)?;
    Ok(Json(room.snapshot(app.now())))
}

async fn preview(State(app): State<App>, Path(raw): Path<String>) -> JsonResult {
    Ok(Json(app.db().room(&raw)?.preview()))
}

async fn leave(State(app): State<App>, Path(raw): Path<String>, headers: HeaderMap) -> JsonResult {
    let token = bearer(&headers)?;
    let mut store = app.db();
    let room = store.room(&raw)?;
    let i = room.authenticate(token)?;
    room.remove(i, "left", app.now());
    Ok(Json(json!({"ok":true})))
}

async fn invite(State(app): State<App>, Path(raw): Path<String>) -> Result<Html<String>, Error> {
    app.db().room(&raw)?;
    // The only substitutions are an alphanumeric code and a percent-encoded
    // operator-configured origin. Never interpolate request headers or metadata.
    let code = crate::normalize_code(&raw);
    let query = app
        .cfg
        .public_origin
        .as_ref()
        .map(|origin| {
            let encoded: String = origin.bytes().map(|b| format!("%{b:02X}")).collect();
            format!("?server={encoded}")
        })
        .unwrap_or_default();
    Ok(Html(format!(
        include_str!("invite.html"),
        code = code,
        query = query
    )))
}
