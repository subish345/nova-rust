use discord_rich_presence::{
    activity::{Activity, ActivityType, Timestamps},
    DiscordIpc, DiscordIpcClient,
};
use serde_json::Value;
use std::sync::Mutex;

#[derive(Default)]
pub struct Presence(Mutex<Option<DiscordIpcClient>>);

impl Presence {
    pub fn update(&self, args: &Value) -> Result<Value, String> {
        let mut channel = self.0.lock().map_err(|_| "Discord unavailable")?;
        if args["disconnect"] == true {
            if let Some(mut client) = channel.take() {
                let _ = client.clear_activity();
                let _ = client.close();
            }
            return Ok(Value::Null);
        }
        if let Some(id) = args["client"].as_str() {
            if !(16..=20).contains(&id.len()) || !id.bytes().all(|b| b.is_ascii_digit()) {
                return Err("Enter a numeric Discord application ID".into());
            }
            let mut client = DiscordIpcClient::new(id);
            client
                .connect()
                .map_err(|_| "Open Discord on this computer and check your application ID.")?;
            *channel = Some(client);
            return Ok(Value::Null);
        }
        let client = channel.as_mut().ok_or("Connect Discord in Settings")?;
        if let Some(title) = args["title"].as_str() {
            let artist = args["artist"].as_str().unwrap_or_default();
            let mut activity = Activity::new()
                .activity_type(ActivityType::Listening)
                .details(title.chars().take(100).collect::<String>());
            if !artist.is_empty() {
                activity = activity.state(artist.chars().take(100).collect::<String>());
            }
            if let (Some(start), Some(end)) = (args["start"].as_i64(), args["end"].as_i64()) {
                if end > start {
                    activity = activity.timestamps(Timestamps::new().start(start).end(end));
                }
            }
            client.set_activity(activity)
        } else {
            client.clear_activity()
        }
        .map_err(|_| "Discord disconnected. Reconnect from Settings.")?;
        Ok(Value::Null)
    }
}

#[test]
fn rejects_invalid_ids_without_connecting() {
    let presence = Presence::default();
    assert!(presence
        .update(&serde_json::json!({"client":"bad"}))
        .is_err());
    assert!(presence
        .update(&serde_json::json!({"disconnect":true}))
        .is_ok());
}
