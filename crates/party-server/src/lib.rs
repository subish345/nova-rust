//! Single-process Nova Listen Together service. See README.md for deployment.
mod config;
mod discovery;
mod error;
mod http;
mod limit;
mod playback;
mod room;
mod socket;
pub mod sync;

pub use config::Config;
use discovery::{Curator, Presence};
use error::Error;
use limit::IpLimits;
pub use room::normalize_code;
use room::Room;
use std::{
    collections::HashMap,
    net::SocketAddr,
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};
use tokio::{
    net::TcpListener,
    time::{self, MissedTickBehavior},
};

#[derive(Default)]
struct Store {
    rooms: HashMap<String, Room>,
    create: IpLimits,
    recommendations: IpLimits,
    presence: Presence,
}

impl Store {
    fn room(&mut self, raw: &str) -> Result<&mut Room, Error> {
        self.rooms
            .get_mut(&normalize_code(raw))
            .ok_or(Error::MISSING)
    }
}

type App = Arc<Server>;

struct Server {
    clock: sync::Clock,
    cfg: Config,
    db: Mutex<Store>,
    curator: Option<Curator>,
}

impl Server {
    // All operations while holding this guard are synchronous and bounded.
    // Socket writes use per-connection mailboxes, outside the guard.
    fn db(&self) -> MutexGuard<'_, Store> {
        self.db.lock().expect("room store lock")
    }

    fn now(&self) -> u64 {
        self.clock.now()
    }

    fn sweep(&self, heartbeat: bool) {
        let mut db = self.db();
        let now = self.now();
        db.rooms.retain(|_, room| {
            if !room.sweep(&self.cfg, now) {
                return false;
            }
            if heartbeat {
                room.heartbeat(now)
            }
            true
        });
        db.create.sweep(now);
        db.recommendations.sweep(now);
        db.presence.sweep(now);
    }
}

async fn maintenance(app: App) {
    let mut beats = time::interval(Duration::from_millis(app.cfg.heartbeat_ms));
    beats.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let mut sweeps = time::interval(Duration::from_secs(1));
    sweeps.set_missed_tick_behavior(MissedTickBehavior::Skip);
    beats.tick().await;
    loop {
        tokio::select! {
            _=beats.tick()=>app.sweep(true),
            _=sweeps.tick()=>app.sweep(false),
        }
    }
}

/// Serve a bound listener until the future is dropped. Only the binary loads
/// optional external AI credentials. Embedding this function is fully offline.
pub async fn serve(listener: TcpListener, cfg: Config) -> std::io::Result<()> {
    run(listener, cfg, None).await
}

pub async fn serve_from_env(listener: TcpListener) -> Result<(), Box<dyn std::error::Error>> {
    run(listener, Config::from_env()?, Curator::from_env()?).await?;
    Ok(())
}

async fn run(listener: TcpListener, cfg: Config, curator: Option<Curator>) -> std::io::Result<()> {
    let app = Arc::new(Server {
        clock: sync::Clock::start(),
        cfg,
        db: Mutex::default(),
        curator,
    });
    let router = http::router(app.clone());
    tokio::select! {
        result=axum::serve(listener,router.into_make_service_with_connect_info::<SocketAddr>())=>result,
        _=maintenance(app)=>Ok(()),
    }
}
