#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod audio;
mod library;
mod presence;
#[cfg(target_os = "linux")]
mod youtube;

use audio::Audio;
use library::Library;
use serde_json::Value;
use std::sync::Arc;
use tauri::Manager;

#[derive(Clone)]
struct Host {
    audio: Arc<Audio>,
    library: Arc<Library>,
    presence: Arc<presence::Presence>,
}

// Only native provider code can construct an external destination.
fn open_page(url: &str) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    let mut command = {
        let mut process = std::process::Command::new("rundll32.exe");
        process.arg("url.dll,FileProtocolHandler");
        process
    };
    #[cfg(target_os = "macos")]
    let mut command = std::process::Command::new("open");
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let mut command = std::process::Command::new("xdg-open");
    let status = command
        .arg(url)
        .status()
        .map_err(|_| "Unable to open the system browser.")?;
    if !status.success() {
        return Err("Check your default browser.".to_owned());
    }
    Ok(())
}

impl Host {
    fn perform(&self, args: Value) -> Result<Value, String> {
        let string = |key: &str| args[key].as_str().ok_or("Missing argument".to_owned());
        match string("op")? {
            "presence" => self.presence.update(&args),
            "online" => {
                let response = nova_online::request(&args)?;
                if let Some(url) = response["launch"].as_str() {
                    if let Err(err) = open_page(url) {
                        if args["method"] == "googleLogin" {
                            let _ =
                                nova_online::request(&serde_json::json!({"method":"googleLogout"}));
                        }
                        if args["method"] == "login" {
                            let _ = nova_online::request(&serde_json::json!({"method":"logout"}));
                        }
                        return Err(err);
                    }
                    return Ok(Value::Null);
                }
                Ok(response)
            }
            "engine" => Ok(Value::String(nova_engine::dispatch(string("input")?))),
            "save" => self.library.save(string("data")?),
            "load" => self.library.load(),
            "import" => self.library.pick(false),
            "scan" => self.library.pick(true),
            "download" => self.library.download(string("url")?, string("title")?),
            "spotifyFile" | "settingsFile" => library::json_file(),
            "lyrics" => library::lyrics(),
            "play" => {
                self.library.validate(&args["tracks"])?;
                self.audio.request(args)
            }
            _ => self.audio.request(args),
        }
    }
}

#[tauri::command]
async fn request(
    args: Value,
    app: tauri::AppHandle,
    host: tauri::State<'_, Host>,
) -> Result<Value, String> {
    if args["op"] == "youtubePlayer" {
        let id = args["video"].as_str().unwrap_or_default().to_owned();
        if id.len() != 11
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Err("Invalid video ID".into());
        }
        #[cfg(target_os = "linux")]
        if args["external"] != true {
            app.run_on_main_thread(move || youtube::show(&id))
                .map_err(|_| "Could not open player")?;
            return Ok(Value::Null);
        }
        open_page(&format!("https://music.youtube.com/watch?v={id}"))?;
        return Ok(Value::Null);
    }
    let owned = host.inner().clone();
    tauri::async_runtime::spawn_blocking(move || owned.perform(args))
        .await
        .map_err(|_| "Could not complete the request".to_string())?
}

fn main() {
    tauri::Builder::default()
        .setup(|app| {
            let path = app.path().app_local_data_dir()?;
            app.manage(Host {
                audio: Arc::new(Audio::new()),
                presence: Arc::default(),
                library: Arc::new(Library::new(path)?),
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![request])
        .run(tauri::generate_context!())
        .expect("Nova could not start");
}
