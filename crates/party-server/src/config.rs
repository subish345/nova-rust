use std::env;

#[derive(Clone)]
pub struct Config {
    pub max_members: usize,
    pub max_upcoming: usize,
    pub max_parties: usize,
    pub lead_ms: u64,
    pub heartbeat_ms: u64,
    pub grace_ms: u64,
    pub empty_ttl_ms: u64,
    pub max_age_ms: u64,
    pub idle_ms: u64,
    pub body_bytes: usize,
    pub frame_bytes: usize,
    pub controls_per_second: usize,
    pub frames_per_second: usize,
    pub creates_per_minute: usize,
    pub limit_entries: usize,
    pub allowed_origins: Vec<String>,
    pub trust_proxy: bool,
    pub public_origin: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            max_members: 5,
            max_upcoming: 25,
            max_parties: 50,
            lead_ms: 350,
            heartbeat_ms: 5_000,
            grace_ms: 45_000,
            empty_ttl_ms: 120_000,
            max_age_ms: 43_200_000,
            idle_ms: 900_000,
            body_bytes: 16_384,
            frame_bytes: 16_384,
            controls_per_second: 25,
            frames_per_second: 30,
            creates_per_minute: 2,
            limit_entries: 10_000,
            allowed_origins: Vec::new(),
            trust_proxy: false,
            public_origin: None,
        }
    }
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        let mut c = Self::default();
        macro_rules! read {
            ($field:ident, $name:literal, $range:expr) => {
                if let Ok(raw) = env::var(concat!("JAM_", $name)) {
                    c.$field = raw
                        .parse()
                        .ok()
                        .filter(|v| ($range).contains(v))
                        .ok_or_else(|| format!("Invalid JAM_{} (expected {:?})", $name, $range))?;
                }
            };
        }
        read!(max_members, "MAX_MEMBERS", 2..=10);
        read!(max_upcoming, "MAX_UPCOMING_QUEUE", 1..=250);
        read!(max_parties, "MAX_PARTIES", 1..=100_000);
        read!(lead_ms, "PLAY_LEAD_MS", 0..=60_000);
        read!(heartbeat_ms, "STATE_HEARTBEAT_MS", 50..=60_000);
        read!(grace_ms, "DISCONNECT_GRACE_MS", 0..=3_600_000);
        read!(empty_ttl_ms, "EMPTY_PARTY_TTL_MS", 1..=86_400_000);
        read!(max_age_ms, "PARTY_MAX_AGE_MS", 1..=604_800_000);
        read!(idle_ms, "CONNECTION_IDLE_MS", 1..=86_400_000);
        read!(body_bytes, "REQUEST_MAX_BYTES", 64..=1_048_576);
        read!(frame_bytes, "WEBSOCKET_MAX_BYTES", 64..=1_048_576);
        read!(controls_per_second, "CONTROL_RATE_PER_SECOND", 1..=1000);
        read!(frames_per_second, "FRAME_RATE_PER_SECOND", 1..=1000);
        read!(creates_per_minute, "CREATE_RATE_PER_MINUTE", 1..=1000);
        read!(limit_entries, "RATE_LIMIT_MAX_ENTRIES", 1..=1_000_000);
        if let Ok(raw) = env::var("JAM_TRUST_PROXY") {
            c.trust_proxy = raw
                .parse()
                .map_err(|_| "Expected true or false for JAM_TRUST_PROXY")?;
        }
        c.allowed_origins = env::var("JAM_ALLOWED_ORIGINS")
            .unwrap_or_default()
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .collect();
        if c.allowed_origins.iter().any(|s| s == "*" || s == "null") {
            return Err("Use exact origins in JAM_ALLOWED_ORIGINS".into());
        }
        if let Ok(url) = env::var("JAM_PUBLIC_ORIGIN") {
            if !url.trim().is_empty() {
                let origin = reqwest::Url::parse(&url)
                    .ok()
                    .filter(|v| {
                        v.scheme() == "https"
                            && v.username().is_empty()
                            && v.password().is_none()
                            && v.path() == "/"
                            && v.query().is_none()
                            && v.fragment().is_none()
                    })
                    .ok_or("Expected an HTTPS origin for JAM_PUBLIC_ORIGIN")?;
                c.public_origin = Some(origin.origin().ascii_serialization());
            }
        }
        Ok(c)
    }
}
