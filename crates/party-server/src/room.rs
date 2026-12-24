use crate::{limit::Window, playback::Playback, Config, Error};
use axum::http::StatusCode;
use rand::{rngs::OsRng, Rng, RngCore};
use serde::Deserialize;
use serde_json::{json, Value};
use subtle::ConstantTimeEq;
use tokio::sync::mpsc;

type Outbox = mpsc::Sender<Outbound>;
pub(crate) enum Outbound {
    Frame(String),
    Bye(&'static str),
}

pub fn normalize_code(code: &str) -> String {
    code.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| match c.to_ascii_uppercase() {
            'O' => '0',
            'L' | 'I' => '1',
            c => c,
        })
        .collect()
}

pub(crate) fn code() -> String {
    let alphabet = b"0123456789ABCDEFGHJKMNPQRSTUVWXYZ";
    (0..6)
        .map(|_| char::from(alphabet[OsRng.gen_range(0..alphabet.len())]))
        .collect()
}

fn secret<const N: usize>() -> String {
    let mut bytes = [0; N];
    OsRng.fill_bytes(&mut bytes);
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Identity {
    user_id: String,
    device_id: String,
    display_name: String,
    avatar_url: Option<String>,
    pub max_members: Option<usize>,
    pub autoplay_enabled: Option<bool>,
}

impl Identity {
    pub(crate) fn validate(&mut self) -> Result<(), Error> {
        for (field, limit) in [
            (&mut self.user_id, 128),
            (&mut self.device_id, 128),
            (&mut self.display_name, 80),
        ] {
            *field = field.trim().to_owned();
            if field.is_empty() || field.len() > limit || field.chars().any(char::is_control) {
                return Err(Error::invalid("invalid_identity"));
            }
        }
        if self.max_members.is_some_and(|n| !(2..=10).contains(&n)) {
            return Err(Error::invalid("invalid_capacity"));
        }
        self.avatar_url = self
            .avatar_url
            .take()
            .filter(|s| s.starts_with("https://") && s.len() <= 1000);
        Ok(())
    }
}

struct Member {
    identity: Identity,
    token: String,
    id: String,
    joined: u64,
    last_seen: u64,
    controls: Window,
    frames: Window,
    sender: Option<Outbox>,
}

impl Member {
    fn wire(&self, host: bool) -> Value {
        json!({"memberId":self.id, "userId":self.identity.user_id, "displayName":self.identity.display_name,
            "avatarUrl":self.identity.avatar_url,"isHost":host,"connected":self.sender.is_some(),
            "joinedAtMs":self.joined, "lastSeenMs":self.last_seen})
    }
    fn send(&mut self, text: &str, now: u64) {
        // Dropping the only strong sender detaches a backlogged client.
        if let Some(tx) = &self.sender {
            if tx.try_send(Outbound::Frame(text.to_owned())).is_err() {
                self.sender = None;
                self.last_seen = now;
            }
        }
    }
}

pub(crate) struct Room {
    code: String,
    created: u64,
    cap: usize,
    host_only: bool,
    // The first surviving join owns the host role.
    members: Vec<Member>,
    playback: Playback,
    empty_since: Option<u64>,
}

impl Room {
    pub(crate) fn new(code: String, cap: usize, autoplay: bool, now: u64) -> Self {
        Self {
            code,
            created: now,
            cap,
            host_only: false,
            members: vec![],
            playback: Playback::new(now, autoplay),
            empty_since: Some(now),
        }
    }

    fn members(&self) -> Vec<Value> {
        self.members
            .iter()
            .enumerate()
            .map(|(i, m)| m.wire(i == 0))
            .collect()
    }

    pub(crate) fn preview(&self) -> Value {
        let members = self.members.iter().enumerate().map(|(i,m)|json!({
            "displayName":m.identity.display_name,"avatarUrl":m.identity.avatar_url,"isHost":i==0,
        })).collect::<Vec<_>>();
        json!({"code":self.code,"hostName":self.members.first().map_or("",|m|m.identity.display_name.as_str()),
            "memberCount":members.len(),"maxMembers":self.cap,"isFull":members.len()>=self.cap,"members":members})
    }

    pub(crate) fn snapshot(&self, now: u64) -> Value {
        json!({"code":self.code,"createdAtMs":self.created,"maxMembers":self.cap,
            "hostOnlyControl":self.host_only,"members":self.members(),"playback":self.playback.state(now),
            "queue":self.playback.queue(),"serverMs":now})
    }

    fn state_frame(&self, now: u64) -> Value {
        json!({"type":"state","playback":self.playback.state(now),"serverMs":now})
    }

    fn queue_frame(&self, now: u64) -> Value {
        json!({"type":"queue","queue":self.playback.queue(),"serverMs":now})
    }

    fn broadcast(&mut self, frame: Value, now: u64) {
        let text = frame.to_string();
        for m in &mut self.members {
            m.send(&text, now)
        }
        if self.members.iter().all(|m| m.sender.is_none()) {
            self.empty_since.get_or_insert(now);
        } else {
            self.empty_since = None;
        }
    }

    pub(crate) fn heartbeat(&mut self, now: u64) {
        self.broadcast(self.state_frame(now), now);
    }

    fn announce(&mut self, now: u64) {
        self.broadcast(
            json!({"type":"members","members":self.members(),"maxMembers":self.cap,
            "hostOnlyControl":self.host_only,"serverMs":now}),
            now,
        );
    }

    pub(crate) fn join(&mut self, identity: Identity, now: u64) -> Result<Value, Error> {
        let token = secret::<24>();
        let i = if let Some(i) = self.members.iter().position(|m| {
            m.identity.device_id == identity.device_id && m.identity.user_id == identity.user_id
        }) {
            let m = &mut self.members[i];
            m.identity = identity;
            m.token = token.clone();
            m.last_seen = now;
            m.sender = None;
            i
        } else {
            let i = self.members.len();
            if i >= self.cap {
                return Err(Error(
                    StatusCode::CONFLICT,
                    "party_full",
                    "This party is full.",
                ));
            }
            self.members.push(Member {
                identity,
                token: token.clone(),
                id: secret::<8>(),
                joined: now,
                last_seen: now,
                controls: Window::default(),
                frames: Window::default(),
                sender: None,
            });
            i
        };
        self.announce(now);
        Ok(
            json!({"code":self.code, "token":token, "you":self.members[i].wire(i==0),"party":self.snapshot(now)}),
        )
    }

    pub(crate) fn authenticate(&self, token: &str) -> Result<usize, Error> {
        self.members
            .iter()
            .position(|m| bool::from(m.token.as_bytes().ct_eq(token.as_bytes())))
            .ok_or(Error::AUTH)
    }

    pub(crate) fn remove(&mut self, i: usize, reason: &'static str, now: u64) {
        if let Some(tx) = self.members.remove(i).sender {
            let _ = tx.try_send(Outbound::Bye(reason));
        }
        self.announce(now);
    }

    pub(crate) fn connect(&mut self, token: &str, tx: Outbox, now: u64) -> Result<(), Error> {
        let i = self.authenticate(token)?;
        self.members[i].sender = Some(tx);
        self.members[i].last_seen = now;
        let welcome = json!({"type":"welcome","you":self.members[i].wire(i==0),
            "party":self.snapshot(now),"serverMs":now});
        self.members[i].send(&welcome.to_string(), now);
        self.announce(now);
        Ok(())
    }

    fn active(&self, socket: &mpsc::WeakSender<Outbound>) -> Option<usize> {
        let tx = socket.upgrade()?;
        self.members
            .iter()
            .position(|m| m.sender.as_ref().is_some_and(|s| s.same_channel(&tx)))
    }

    pub(crate) fn disconnect(&mut self, socket: &mpsc::WeakSender<Outbound>, now: u64) {
        if let Some(i) = self.active(socket) {
            self.members[i].sender = None;
            self.members[i].last_seen = now;
            self.announce(now);
        }
    }

    pub(crate) fn sweep(&mut self, cfg: &Config, now: u64) -> bool {
        if now.saturating_sub(self.created) >= cfg.max_age_ms
            || self
                .empty_since
                .is_some_and(|t| now.saturating_sub(t) >= cfg.empty_ttl_ms)
        {
            return false;
        }
        let n = self.members.len();
        self.members
            .retain(|m| m.sender.is_some() || now.saturating_sub(m.last_seen) < cfg.grace_ms);
        if n != self.members.len() {
            self.announce(now)
        }
        true
    }

    pub(crate) fn receive(
        &mut self,
        socket: &mpsc::WeakSender<Outbound>,
        frame: Option<Value>,
        now: u64,
        cfg: &Config,
    ) {
        let Some(i) = self.active(socket) else { return };
        let m = &mut self.members[i];
        m.last_seen = now;
        let response = if !m.frames.allow(now, 1000, cfg.frames_per_second) {
            Err(Error::LIMIT)
        } else if let Some(frame) = frame {
            match frame["type"].as_str().unwrap_or_default() {
                "ping" => {
                    Ok(json!({"type":"pong","clientMs":frame["clientMs"].as_i64(),"serverMs":now}))
                }
                "sync" => Ok(self.state_frame(now)),
                "syncQueue" => Ok(self.queue_frame(now)),
                "report" => return,
                "control" => {
                    if !m.controls.allow(now, 1000, cfg.controls_per_second) {
                        Err(Error::LIMIT)
                    } else if let Err(error) = self.control(i, frame, now, cfg) {
                        Err(error)
                    } else {
                        return;
                    }
                }
                _ => Err(Error::invalid("invalid_frame")),
            }
        } else {
            return;
        };
        self.members[i].send(
            &response.unwrap_or_else(|error| error.frame()).to_string(),
            now,
        );
    }

    fn control(&mut self, i: usize, frame: Value, now: u64, cfg: &Config) -> Result<(), Error> {
        let action = frame["action"].as_str().unwrap_or_default();
        let admin = matches!(action, "setMaxMembers" | "setHostOnlyControl" | "kick");
        if i != 0 && (self.host_only || admin) {
            return Err(Error(
                StatusCode::FORBIDDEN,
                "host_only",
                "Only the host may do this.",
            ));
        }
        let id = self.members[i].id.clone();
        let name = self.members[i].identity.display_name.clone();
        match action {
            "setMaxMembers" => {
                let n = frame["maxMembers"]
                    .as_u64()
                    .filter(|n| (2..=10).contains(n))
                    .ok_or(Error::invalid("invalid_capacity"))? as usize;
                if n < self.members.len() {
                    return Err(Error::invalid("party_too_small"));
                }
                self.cap = n;
            }
            "setHostOnlyControl" => {
                self.host_only = frame["enabled"]
                    .as_bool()
                    .ok_or(Error::invalid("invalid_enabled"))?
            }
            "kick" => {
                let target = self
                    .members
                    .iter()
                    .position(|m| frame["memberId"] == m.id)
                    .filter(|&t| t != i)
                    .ok_or(Error::invalid("invalid_member"))?;
                self.remove(target, "kicked", now);
            }
            _ => {
                if self.playback.apply(&frame, &id, &name, now, cfg)? {
                    self.broadcast(self.queue_frame(now), now);
                }
            }
        }
        if admin {
            self.playback.touch(&id, now);
            if action != "kick" {
                self.announce(now)
            }
        }
        self.heartbeat(now);
        self.broadcast(
            json!({"type":"activity","action":action,"by":name,"detail":action,"atMs":now}),
            now,
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn join(room: &mut Room, name: &str, now: u64) -> String {
        let id = Identity {
            user_id: name.into(),
            device_id: name.into(),
            display_name: name.into(),
            avatar_url: None,
            max_members: None,
            autoplay_enabled: None,
        };
        room.join(id, now).unwrap()["token"]
            .as_str()
            .unwrap()
            .to_string()
    }

    #[test]
    fn stale_disconnect_does_not_evict_reconnected_member() {
        let mut room = Room::new("ROOM00".into(), 2, false, 0);
        let token = join(&mut room, "Ada", 5);
        let (first, _first_rx) = mpsc::channel(16);
        let old = first.downgrade();
        room.connect(&token, first, 10).unwrap();
        let (second, _second_rx) = mpsc::channel(16);
        let current = second.downgrade();
        room.connect(&token, second, 20).unwrap();
        room.disconnect(&old, 21);
        assert_eq!(room.active(&current), Some(0));
        assert_eq!(room.active(&old), None);
        let cfg = Config::default();
        assert!(room.sweep(&cfg, 21 + cfg.grace_ms));
        assert_eq!(room.members.len(), 1);
        room.disconnect(&current, 60_000);
        assert!(room.sweep(&cfg, 60_000 + cfg.grace_ms - 1));
        assert!(room.authenticate(&token).is_ok());
        assert!(room.sweep(&cfg, 60_000 + cfg.grace_ms));
        assert!(room.authenticate(&token).is_err());
        assert!(!room.sweep(&cfg, 60_000 + cfg.empty_ttl_ms));
    }

    #[test]
    fn active_room_has_absolute_lifetime() {
        let mut room = Room::new("ROOM00".into(), 2, false, 10);
        let token = join(&mut room, "Ada", 10);
        let (tx, _rx) = mpsc::channel(4);
        room.connect(&token, tx, 15).unwrap();
        let cfg = Config::default();
        assert!(room.sweep(&cfg, 9 + cfg.max_age_ms));
        assert!(!room.sweep(&cfg, 10 + cfg.max_age_ms));
    }
}
