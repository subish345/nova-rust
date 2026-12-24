# Nova Listen Together

The Rust service coordinates one group playback clock and a bounded queue. Each Nova device plays its own matching local copy. Room members exchange song identifiers, titles, artists, durations and display names. No audio, file paths, media URLs or cover images are required by the Nova client. Start with a bundled track to ensure everyone has a copy.

## Local use

From the workspace root, run the service on the same computer as the desktop app.

```sh
export JAM_ALLOWED_ORIGINS='tauri://localhost,http://tauri.localhost,https://tauri.localhost,https://appassets.androidplatform.net'
cargo run --release -p nova-party-server
```

The server listens on `127.0.0.1:8000` by default. Enter `http://127.0.0.1:8000` in the desktop Listen Together server field, supply a name and create a room. Send the six-character room code to someone who can reach the same server. Loopback only works on the same machine. A copy of the app running in the same browser profile may share an identity and reclaim its own slot.

For Android or multiple machines, put an HTTPS reverse proxy with WebSocket upgrade support in front of this process. Set `JAM_PUBLIC_ORIGIN` to the externally visible HTTPS origin, restart the process and use that address in Nova. The proxy must forward the original Origin, Authorization and Sec-WebSocket-Protocol headers without logging credentials. Set the idle timeout comfortably above the five-second heartbeat interval. Nova accepts a server origin with no credentials, query, fragment or path prefix. Android disallows cleartext traffic. Configure an exact comma-separated origin allowlist for the hosts you use. Without one, clients sending an Origin header are refused except for public aggregate stats.

Run a single process per server address. Rooms, tokens, presence and rate limits are held in memory. A restart clears all rooms. Anyone with a code can join unless the room is full. Host-only control limits queue and playback changes, and the host can remove listeners. The 24-hour rejoin cooldown after a kick or explicit leave is local to the client. It cannot stop someone on another device. Use a private deployment for private listening.

## Test

The Rust integration tests create an ephemeral loopback listener. The JavaScript test suite can also launch its own temporary Rust process for a full two-listener test. Use Node 24 and run the following commands from the workspace root.

```sh
cargo test -p nova-party-server
cargo build -p nova-party-server
NOVA_SERVER_BIN="$PWD/target/debug/nova-party-server" node --test apps/ui/test/party.test.js
```

Point `NOVA_SERVER_BIN` at your actual binary when using another target directory or Windows. Omitting it skips the cross-language test. The tests need no credentials or external services.

## Configuration

| Environment variable | Default | Meaning |
|---|---|---|
| `JAM_BIND`, `PORT` | `127.0.0.1`, `8000` | Plain HTTP listener behind the optional TLS proxy |
| `JAM_ALLOWED_ORIGINS` | empty | Exact browser and WebView origins, separated by commas |
| `JAM_PUBLIC_ORIGIN` | empty | Public HTTPS origin to include in the Android invite deep link |
| `JAM_TRUST_PROXY` | false | Use the first forwarded IP only when a trusted proxy replaces incoming X-Forwarded-For |
| `JAM_MAX_MEMBERS` | 5 | Initial room capacity, adjustable between 2 and 10 by the host |
| `JAM_MAX_UPCOMING_QUEUE` | 25 | Upcoming tracks, plus the current song |
| `JAM_MAX_PARTIES` | 50 | Maximum live rooms |
| `JAM_PLAY_LEAD_MS`, `JAM_STATE_HEARTBEAT_MS` | 350, 5000 | Play scheduling delay and periodic state interval |
| `JAM_DISCONNECT_GRACE_MS`, `JAM_EMPTY_PARTY_TTL_MS` | 45000, 120000 | Slot retention and empty-room lifetime in milliseconds |
| `JAM_PARTY_MAX_AGE_MS`, `JAM_CONNECTION_IDLE_MS` | 43200000, 900000 | Room and idle socket lifetimes |
| `JAM_REQUEST_MAX_BYTES`, `JAM_WEBSOCKET_MAX_BYTES` | 16384 each | Incoming HTTP JSON and WebSocket frame limits |
| `JAM_CONTROL_RATE_PER_SECOND`, `JAM_FRAME_RATE_PER_SECOND` | 25, 30 | Rolling per-member inbound rates |
| `JAM_CREATE_RATE_PER_MINUTE`, `JAM_RATE_LIMIT_MAX_ENTRIES` | 2, 10000 | Creation rate per IP and tracked IP capacity |

Optional server-side taste query generation is off by default. To use it set a complete `GEMINI_API_KEY`, `GEMINI_BASE_URL`, `GEMINI_MODEL` trio or the corresponding `OPENAI_` variables. For the Gemini backend the server appends `/v1beta/models/{model}:generateContent`. The OpenAI-compatible backend appends `/chat/completions`. Use a trusted HTTPS API base. Gemini takes precedence if both are configured. Requests are limited to six per minute per IP, but the endpoint has no account login. Protect it at the proxy and monitor costs before enabling it. The standalone client does not call this endpoint automatically. External providers are outside the offline tests.

## Protocol

| Route | Purpose |
|---|---|
| GET `/healthz`, `/api/time` | Health and monotonically advanced server clock |
| POST `/api/parties` | Create with `userId`, `deviceId`, `displayName`. Returns 201 and `{code, token, you, party}` |
| POST `/api/parties/{code}/join` | Join using the same fields. A returning user and device reclaim their slot with a fresh token |
| GET `/api/parties/{code}/preview`, `/invite/{code}` | Public roster summary and invite landing page |
| GET `/api/parties/{code}`, POST `/api/parties/{code}/leave` | Authenticated snapshot and departure with a Bearer token |
| GET `/ws/parties/{code}` | WebSocket upgrade for room traffic |
| POST `/api/presence` | Optional UUID `id`, `platform` (`pc`, `android` or `browser`) and boolean `open`, refreshed every 120 seconds |
| GET `/api/stats/live`, `/api/stats/live/badge.svg` | Anonymous aggregate counts and badge |
| POST `/api/ai/recommend` | Optional taste query endpoint. Returns `enabled: false` with empty lists when disabled |

Native WebSocket users send a Bearer header. Browser clients offer `nova.v1` and `nova.token.<token>` as subprotocols. The server negotiates only `nova.v1` and refuses any WebSocket URL query. A welcome snapshot contains the member list, playback and queue. The client stores the connection token only in memory. Per-server random user and device IDs support reconnection when web storage is available.

Send a `ping` with integer `clientMs`. Each listener keeps its lowest round-trip sample and computes offset as `serverMs - (sentMs + receivedMs) / 2`. A playing device schedules at `anchorMs` in server time, then seeks to `positionMs + max(0, serverNow - anchorMs)`. Paused devices use `positionMs` directly. The timebase is monotonic after startup. Client reports never move the anchor.

A typical control from the Nova UI is shown below. It atomically replaces the queue and selects the requested track when the boolean `isPlaying` is present. Sending `setQueue` without that field edits only the list.

```json
{"type":"control","action":"setQueue","queue":[{"videoId":"nova-1","title":"Soft Bloom","artist":"Ivy North","durationMs":74000}],"queueIndex":0,"positionMs":0,"isPlaying":true}
```

Other actions include `play`, `pause`, `seek`, `setTrack`, `next`, `previous`, `setAutoplay`, `queueAdd`, `queueRemove`, `queueMove` and `queueClear`. Use `tracks` plus optional `playNext` when adding. Moves use `fromIndex`, `toIndex` and optional `videoId` to resolve stale positions under the room lock. Removals use `fromIndex` and optional `videoId`. Host actions are `setHostOnlyControl` with `enabled`, `setMaxMembers` with `maxMembers`, and `kick` with `memberId`.

Changes reach all listeners, including the sender. A queue frame carries `{seq,index,items}`. Playback in each state frame carries only the queue sequence, index and length along with the current track and timing fields. Ignore non-increasing playback sequences. Request `syncQueue` on a queue sequence mismatch. The service stores control state and leaves track advancement to a controller. Device buffering, output latency and background timer throttling may cause audible offsets.
