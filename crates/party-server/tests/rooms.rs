//! Exercise a fresh in-memory server on an ephemeral loopback socket per test.
//! No API keys, internet, fixed port or credentials from the host are needed.
use futures_util::{SinkExt, StreamExt};
use nova_party_server::{normalize_code, serve, Config};
use reqwest::{Client, Response};
use serde_json::{json, Value};
use tokio::{
    net::{TcpListener, TcpStream},
    time::{timeout, Duration},
};
use tokio_tungstenite::{
    connect_async,
    tungstenite::{client::IntoClientRequest, http::Request, Error as WsError, Message},
    MaybeTlsStream, WebSocketStream,
};

const ORIGIN: &str = "tauri://localhost";
type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;
struct RoomServer {
    http: Client,
    root: String,
    code: String,
    host_token: String,
}

fn identity(name: &str) -> Value {
    json!({"userId":format!("user-{name}"),"deviceId":format!("device-{name}"),"displayName":name})
}

async fn body(response: Response) -> Value {
    response.error_for_status().unwrap().json().await.unwrap()
}

impl RoomServer {
    async fn new(mut config: Config) -> Self {
        config.allowed_origins.push(ORIGIN.into());
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let root = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(serve(listener, config));
        let http = Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(3))
            .build()
            .unwrap();
        let response = http
            .post(format!("{root}/api/parties"))
            .json(&identity("Ada"))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 201);
        let host = body(response).await;
        assert_eq!(host["you"]["isHost"], true);
        let code = host["code"].as_str().unwrap().to_string();
        assert_eq!(code.len(), 6);
        Self {
            http,
            root,
            code,
            host_token: host["token"].as_str().unwrap().into(),
        }
    }
    fn party(&self) -> String {
        format!("{}/api/parties/{}", self.root, self.code)
    }
    async fn join(&self, name: &str) -> Response {
        self.http
            .post(format!("{}/join", self.party().to_lowercase()))
            .json(&identity(name))
            .send()
            .await
            .unwrap()
    }
    async fn post(&self, path: &str, data: Value) -> Response {
        self.http
            .post(format!("{}{path}", self.root))
            .json(&data)
            .send()
            .await
            .unwrap()
    }
    async fn get(&self, path: &str) -> Response {
        self.http
            .get(format!("{}{path}", self.root))
            .send()
            .await
            .unwrap()
    }
    fn socket_uri(&self) -> String {
        format!(
            "{}/ws/parties/{}",
            self.root.replace("http:", "ws:"),
            self.code
        )
    }
    fn browser_request(&self, origin: &str) -> Request<()> {
        let mut req = self.socket_uri().into_client_request().unwrap();
        req.headers_mut().insert("origin", origin.parse().unwrap());
        let protocol = format!("nova.v1, nova.token.{}", self.host_token);
        req.headers_mut()
            .insert("sec-websocket-protocol", protocol.parse().unwrap());
        req
    }
    async fn connect(&self, token: &str) -> Socket {
        let mut req = self.socket_uri().into_client_request().unwrap();
        req.headers_mut()
            .insert("authorization", format!("Bearer {token}").parse().unwrap());
        let (mut socket, _) = connect_async(req).await.unwrap();
        let welcome = next(&mut socket, "welcome").await;
        assert_eq!(welcome["party"]["code"], self.code);
        socket
    }
}

async fn send(socket: &mut Socket, value: Value) {
    socket
        .send(Message::Text(value.to_string().into()))
        .await
        .unwrap();
}

async fn next(socket: &mut Socket, kind: &str) -> Value {
    timeout(Duration::from_secs(3), async {
        while let Some(msg) = socket.next().await {
            if let Message::Text(text) = msg.unwrap() {
                let frame: Value = serde_json::from_str(&text).unwrap();
                if frame["type"] == kind {
                    return frame;
                }
                assert_ne!(frame["type"], "error", "{frame}");
            }
        }
        panic!("Socket closed before {kind}");
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn membership_identity_capacity_and_explicit_leave() {
    assert_eq!(normalize_code("a 1O-IlZ"), "A1011Z");
    let server = RoomServer::new(Config {
        max_members: 2,
        ..Config::default()
    })
    .await;
    assert_eq!(
        server
            .post("/api/parties/missing/join", identity("Bob"))
            .await
            .status(),
        404
    );
    assert_eq!(
        server
            .post(&format!("/api/parties/{}/join", server.code), json!({}))
            .await
            .status(),
        422
    );
    let bob = body(server.join("Bob").await).await;
    assert_eq!(server.join("Cam").await.status(), 409);
    let other = body(server.join("Bob").await).await;
    assert_eq!(other["you"]["memberId"], bob["you"]["memberId"]);
    assert_ne!(other["token"], bob["token"]);
    let url = server.party();
    for token in ["", bob["token"].as_str().unwrap()] {
        assert_eq!(
            server
                .http
                .get(&url)
                .bearer_auth(token)
                .send()
                .await
                .unwrap()
                .status(),
            401
        );
    }
    let preview = body(
        server
            .http
            .get(format!("{url}/preview"))
            .send()
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(preview["memberCount"], 2);
    for field in ["userId", "token", "deviceId", "memberId"] {
        assert!(!preview.to_string().contains(field));
    }
    let invite = server
        .get(&format!("/invite/{}", server.code))
        .await
        .text()
        .await
        .unwrap();
    assert!(invite.contains(&format!("nova://party/{}", server.code)));
    let mut host = server.connect(&server.host_token).await;
    server
        .http
        .post(format!("{url}/leave"))
        .bearer_auth(&server.host_token)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap();
    assert_eq!(next(&mut host, "bye").await["reason"], "left");
    let snapshot = body(
        server
            .http
            .get(url)
            .bearer_auth(other["token"].as_str().unwrap())
            .send()
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(snapshot["members"][0]["displayName"], "Bob");
    assert_eq!(snapshot["members"][0]["isHost"], true);
}

#[tokio::test]
async fn loopback_service_limits_presence_and_discovery() {
    let server = RoomServer::new(Config::default()).await;
    assert_eq!(body(server.get("/healthz").await).await["ok"], true);
    let a = body(server.get("/api/time").await).await["serverMs"]
        .as_u64()
        .unwrap();
    let b = body(server.get("/api/time").await).await["serverMs"]
        .as_u64()
        .unwrap();
    assert!(a <= b);
    assert_eq!(
        server.post("/api/parties", identity("Bob")).await.status(),
        201
    );
    assert_eq!(
        server.post("/api/parties", identity("Cam")).await.status(),
        429
    );
    assert_eq!(
        server
            .post("/api/parties", json!({"data":"x".repeat(16384)}))
            .await
            .status(),
        413
    );
    let disabled = body(
        server
            .post("/api/ai/recommend", json!({"likedArtists":["A"]}))
            .await,
    )
    .await;
    assert_eq!(disabled["enabled"], false);
    for (open, expected) in [(true, 1), (false, 0)] {
        let presence =
            json!({"id":"81f7d98e-73f1-4021-b838-7c5dd0da393b","platform":"pc","open":open});
        assert_eq!(server.post("/api/presence", presence).await.status(), 200);
        let stats = body(server.get("/api/stats/live").await).await;
        assert_eq!(stats["pc"], expected);
        assert_eq!(stats["online"], expected);
        let badge = server.get("/api/stats/live/badge.svg").await;
        assert_eq!(badge.headers()["content-type"], "image/svg+xml");
        assert!(badge
            .text()
            .await
            .unwrap()
            .contains(&format!("{expected} listening now")));
    }
}

#[tokio::test]
async fn allowed_origin_and_selected_protocol() {
    let server = RoomServer::new(Config::default()).await;
    let cors = server
        .http
        .request(reqwest::Method::OPTIONS, server.party())
        .header("origin", ORIGIN)
        .send()
        .await
        .unwrap();
    assert_eq!(cors.status(), 204);
    assert_eq!(cors.headers()["access-control-allow-origin"], ORIGIN);
    let mut query = server.browser_request(ORIGIN);
    *query.uri_mut() = format!("{}?token=unused", server.socket_uri())
        .parse()
        .unwrap();
    for (req, expected) in [
        (server.browser_request("https://unlisted.invalid"), 403),
        (query, 401),
    ] {
        let Err(WsError::Http(resp)) = connect_async(req).await else {
            panic!("Expected refusal")
        };
        assert_eq!(resp.status(), expected)
    }
    let (mut socket, reply) = connect_async(server.browser_request(ORIGIN)).await.unwrap();
    assert_eq!(reply.headers()["sec-websocket-protocol"], "nova.v1");
    let welcome = next(&mut socket, "welcome").await;
    assert!(!welcome.to_string().contains(&server.host_token));
    send(&mut socket, json!({"type":"ping","clientMs":1234})).await;
    assert_eq!(next(&mut socket, "pong").await["clientMs"], 1234);
}

#[tokio::test]
async fn authoritative_controls_deltas_and_host_lock() {
    let server = RoomServer::new(Config::default()).await;
    let mut host = server.connect(&server.host_token).await;
    let guest = body(server.join("Bob").await).await;
    let mut bob = server.connect(guest["token"].as_str().unwrap()).await;
    let tracks = ["a", "b", "c", "d"].map(|id| json!({"videoId":id}));
    send(&mut host,json!({"type":"control","action":"setQueue","queue":tracks,"queueIndex":0,"positionMs":12,"isPlaying":true})).await;
    for ws in [&mut host, &mut bob] {
        let queue = next(ws, "queue").await;
        let frame = next(ws, "state").await;
        assert!(frame.get("queue").is_none());
        let p = &frame["playback"];
        assert_eq!(p["seq"], 1);
        assert_eq!(p["queueSeq"], queue["queue"]["seq"]);
        assert_eq!(p["queueLength"], 4);
        assert!(p.get("queue").is_none());
        assert_eq!(
            p["anchorMs"].as_u64().unwrap(),
            frame["serverMs"].as_u64().unwrap() + 350
        );
        assert_eq!(p["positionMs"], 12);
    }
    send(&mut bob, json!({"type":"report","positionMs":9000})).await;
    send(
        &mut bob,
        json!({"type":"control","action":"queueMove","fromIndex":2,"toIndex":1,"videoId":"d"}),
    )
    .await;
    let frame = next(&mut host, "queue").await;
    assert_eq!(frame["queue"]["items"][1]["videoId"], "d");
    let frame = next(&mut host, "state").await;
    assert_eq!(frame["playback"]["seq"], 2);
    assert_eq!(frame["playback"]["positionMs"], 12);
    send(
        &mut host,
        json!({"type":"control","action":"setHostOnlyControl","enabled":true}),
    )
    .await;
    assert_eq!(next(&mut host, "state").await["playback"]["seq"], 3);
    for action in ["play", "pause", "queueClear", "setMaxMembers"] {
        send(&mut bob, json!({"type":"control","action":action})).await;
        assert_eq!(next(&mut bob, "error").await["error"], "host_only");
    }
    send(
        &mut host,
        json!({"type":"control","action":"kick","memberId":guest["you"]["memberId"]}),
    )
    .await;
    assert_eq!(next(&mut bob, "bye").await["reason"], "kicked");
    assert_eq!(next(&mut host, "state").await["playback"]["seq"], 4);
}

#[tokio::test]
async fn disconnect_and_reconnect_preserve_the_slot_and_limits() {
    let cfg = Config {
        controls_per_second: 1,
        heartbeat_ms: 100,
        ..Config::default()
    };
    let server = RoomServer::new(cfg).await;
    let mut host = server.connect(&server.host_token).await;
    let start = next(&mut host, "state").await;
    assert_eq!(start["playback"]["seq"], 0);
    send(&mut host, json!({"type":"control","action":"pause"})).await;
    assert_eq!(next(&mut host, "state").await["playback"]["seq"], 1);
    host.close(None).await.unwrap();
    let mut host = server.connect(&server.host_token).await;
    send(&mut host, json!({"type":"control","action":"play"})).await;
    assert_eq!(next(&mut host, "error").await["status"], 429);
    assert_eq!(next(&mut host, "state").await["playback"]["seq"], 1);
}
