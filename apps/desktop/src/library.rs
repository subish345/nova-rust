//! The renderer receives file selections from native dialogs. Only explicitly
//! selected local paths, the six embedded tracks and HTTPS audio may be opened.
use base64::{engine::general_purpose::STANDARD, Engine};
use lofty::{
    file::{AudioFile, TaggedFileExt},
    tag::{Accessor, ItemKey},
};
use rfd::FileDialog;
use serde_json::{json, Value};
use std::{
    collections::{hash_map::DefaultHasher, HashSet},
    fs,
    hash::{Hash, Hasher},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::Mutex,
    time::Duration,
};
use tempfile::NamedTempFile;

const EXT: &[&str] = &[
    "mp3", "m4a", "mp4", "ogg", "opus", "aif", "aiff", "flac", "wav", "aac", "mka", "webm", "caf",
];
const LIMIT: u64 = 256 * 1024 * 1024;

pub struct Library {
    root: PathBuf,
    allowed: Mutex<HashSet<String>>,
}

fn text(path: &Path) -> Option<String> {
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() > 1024 * 1024 {
        return None;
    }
    fs::read_to_string(path).ok()
}

pub fn json_file() -> Result<Value, String> {
    let Some(path) = FileDialog::new()
        .add_filter("JSON data", &["json"])
        .pick_file()
    else {
        return Ok(json!(""));
    };
    const LIMIT: u64 = 8 * 1024 * 1024;
    const INVALID: &str = "Select a UTF-8 JSON file up to 8 MiB.";
    let file = fs::File::open(path).map_err(|_| INVALID)?;
    let mut data = String::new();
    std::io::Read::read_to_string(&mut std::io::Read::take(file, LIMIT + 1), &mut data)
        .map_err(|_| INVALID)?;
    if data.len() > LIMIT as usize {
        return Err(INVALID.into());
    }
    Ok(Value::String(data))
}

pub fn lyrics() -> Result<Value, String> {
    let Some(path) = FileDialog::new()
        .add_filter("Lyrics", &["lrc", "ttml", "txt", "xml"])
        .pick_file()
    else {
        return Ok(json!(""));
    };
    text(&path)
        .map(Value::String)
        .ok_or("Select a UTF-8 lyrics file up to 1 MiB".into())
}

fn extension(path: &Path) -> Option<String> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    EXT.contains(&ext.as_str()).then_some(ext)
}

fn thumbnail(bytes: &[u8]) -> Option<String> {
    if bytes.len() > 16 * 1024 * 1024 {
        return None;
    }
    let mut decoder = image::ImageReader::new(io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(96 * 1024 * 1024);
    decoder.limits(limits);
    let img = decoder.decode().ok()?.thumbnail(256, 256).into_rgb8();
    let mut buf = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, 80)
        .encode_image(&img)
        .ok()?;
    Some(format!("data:image/jpeg;base64,{}", STANDARD.encode(buf)))
}

fn metadata(path: &Path) -> Option<Value> {
    let ext = extension(path)?;
    let src = path.to_str()?;
    let mut hasher = DefaultHasher::new();
    src.hash(&mut hasher);
    let id = format!("local-{:016x}", hasher.finish());
    let base = path.file_stem()?.to_string_lossy();
    let f = lofty::read_from_path(path).ok();
    let tag = f
        .as_ref()
        .and_then(|f| f.primary_tag().or_else(|| f.first_tag()));
    let duration = f
        .as_ref()
        .map(|f| f.properties().duration().as_secs_f64())
        .unwrap_or(0.0);
    let lyrics = ["lrc", "ttml"]
        .iter()
        .find_map(|s| text(&path.with_extension(s)))
        .or_else(|| tag?.get_string(&ItemKey::Lyrics).map(str::to_owned));
    let art = tag
        .and_then(|t| t.pictures().first())
        .and_then(|p| thumbnail(p.data()));
    Some(
        json!({"id":id,"src":src,"duration":duration,"format":ext.to_uppercase(),
        "title":tag.and_then(|t|t.title()).unwrap_or(base),
        "artist":tag.and_then(|t|t.artist()).unwrap_or("Unknown artist".into()),
        "album":tag.and_then(|t|t.album()).unwrap_or("Local files".into()),
        "genre":tag.and_then(|t|t.genre()),"lyrics":lyrics,"art":art}),
    )
}

pub(crate) fn prepare_media(
    src: &str,
    download: bool,
) -> Result<(String, Option<reqwest::header::HeaderMap>), &'static str> {
    let Some((url, auth)) = nova_online::resolve_media(src, download)? else {
        return Ok((src.to_owned(), None));
    };
    let mut headers = reqwest::header::HeaderMap::new();
    let mut value =
        reqwest::header::HeaderValue::from_str(&auth).map_err(|_| "Invalid library login")?;
    value.set_sensitive(true);
    headers.insert(
        if src.starts_with("https://library.nova.invalid/emby/") {
            "x-emby-token"
        } else {
            "authorization"
        },
        value,
    );
    Ok((url, Some(headers)))
}
fn https(s: &str) -> Result<url::Url, String> {
    url::Url::parse(s)
        .ok()
        .filter(|u| {
            u.scheme() == "https"
                && u.username().is_empty()
                && u.password().is_none()
                && u.host().is_some()
        })
        .ok_or("Use a public HTTPS audio link without credentials".into())
}

impl Library {
    pub fn new(root: PathBuf) -> io::Result<Self> {
        fs::create_dir_all(&root)?;
        Ok(Self {
            root,
            allowed: Mutex::default(),
        })
    }
    fn register(&self, s: &str) {
        self.allowed.lock().unwrap().insert(s.into());
    }
    pub fn validate(&self, tracks: &Value) -> Result<(), String> {
        let allowed = self.allowed.lock().unwrap();
        for track in tracks.as_array().ok_or("Invalid track list")? {
            let s = track["src"].as_str().ok_or("Missing audio source")?;
            if allowed.contains(s)
                || (1..=6).any(|i| s == format!("demo/{i}.mp3"))
                || https(s).is_ok()
            {
                continue;
            }
            return Err("Import this file again to play it".into());
        }
        Ok(())
    }
    pub fn load(&self) -> Result<Value, String> {
        let path = self.root.join("library.json");
        if !path.exists() {
            return Ok(Value::Null);
        }
        let data = fs::read_to_string(&path).map_err(|_| "Cannot open Nova library")?;
        let parsed: Value =
            serde_json::from_str(&data).map_err(|_| "Could not read the saved library")?;
        for t in parsed["tracks"].as_array().ok_or("Invalid music library")? {
            if let Some(s) = t["src"].as_str() {
                if Path::new(s).is_absolute() && extension(Path::new(s)).is_some() {
                    self.register(s);
                }
            }
        }
        Ok(Value::String(data))
    }
    pub fn save(&self, data: &str) -> Result<Value, String> {
        let parsed: Value = serde_json::from_str(data).map_err(|_| "Invalid snapshot")?;
        self.validate(&parsed["tracks"])?;
        let mut f = NamedTempFile::new_in(&self.root).map_err(|_| "Cannot create library file")?;
        f.write_all(data.as_bytes())
            .and_then(|_| f.as_file().sync_all())
            .map_err(|_| "Cannot write library")?;
        f.persist(self.root.join("library.json"))
            .map_err(|_| "Cannot replace library")?;
        Ok(Value::Null)
    }
    pub fn pick(&self, folder: bool) -> Result<Value, String> {
        let paths: Vec<_> = if folder {
            let Some(root) = FileDialog::new()
                .set_title("Add a music folder")
                .pick_folder()
            else {
                return Ok(json!([]));
            };
            walkdir::WalkDir::new(root)
                .sort_by_file_name()
                .into_iter()
                .flatten()
                .filter(|f| f.file_type().is_file() && extension(f.path()).is_some())
                .map(|f| f.into_path())
                .collect()
        } else {
            FileDialog::new()
                .add_filter("Audio", EXT)
                .pick_files()
                .unwrap_or_default()
        };
        if paths.len() > 20000 {
            return Err("Select a smaller folder (up to 20,000 tracks)".into());
        }
        let mut tracks = vec![];
        for path in paths {
            if let Some(t) = metadata(&path) {
                self.register(t["src"].as_str().unwrap());
                tracks.push(t);
            }
        }
        Ok(Value::Array(tracks))
    }
    pub fn download(&self, link: &str, title: &str) -> Result<Value, String> {
        let (link, headers) = prepare_media(link, true)?;
        let url = https(&link)?;
        let dir = self.root.join("downloads");
        fs::create_dir_all(&dir).map_err(|_| "Couldn't open Downloads")?;
        let mut builder = reqwest::blocking::Client::builder();
        if let Some(headers) = headers {
            builder = builder
                .redirect(reqwest::redirect::Policy::none())
                .default_headers(headers)
        }
        let client = builder
            .https_only(true)
            .user_agent("NovaMusic/0.5.0 (https://github.com/subish345/nova-rust)")
            .timeout(Duration::from_secs(300))
            .build()
            .map_err(|_| "Could not start download")?;
        let response = client
            .get(url.clone())
            .send()
            .and_then(|r| r.error_for_status())
            .map_err(|_| "Unable to download this track")?;
        if response.content_length().unwrap_or(0) > LIMIT {
            return Err("Download exceeds 256 MiB".into());
        }
        let mut file = NamedTempFile::new_in(&dir).map_err(|_| "Storage unavailable")?;
        let size = io::copy(&mut response.take(LIMIT + 1), &mut file)
            .map_err(|_| "Download interrupted")?;
        if size > LIMIT {
            return Err("Download exceeds 256 MiB".into());
        }
        let media = lofty::probe::Probe::open(file.path())
            .and_then(|p| p.guess_file_type().map_err(Into::into))
            .and_then(|p| p.read())
            .map_err(|_| "Use a direct audio file link")?;
        let ext = EXT
            .iter()
            .copied()
            .find(|e| lofty::file::FileType::from_ext(e) == Some(media.file_type()))
            .ok_or("Unsupported audio format")?;
        let destination = file.path().with_extension(ext);
        file.persist_noclobber(&destination)
            .map_err(|_| "Could not save the downloaded file")?;
        let mut t = metadata(&destination).ok_or("No audio in this file")?;
        self.register(t["src"].as_str().unwrap());
        t["downloaded"] = json!(true);
        if !title.trim().is_empty() {
            t["title"] = json!(title)
        }
        Ok(t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn import_lyrics_and_restore() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("test.mp3");
        fs::write(&p, include_bytes!("../../ui/public/demo/1.mp3")).unwrap();
        fs::write(p.with_extension("lrc"), "[00:00]Hello").unwrap();
        let track = metadata(&p).unwrap();
        assert_eq!(track["title"], "Soft Bloom");
        assert_eq!(track["lyrics"], "[00:00]Hello");
        assert!(track["duration"].as_f64().unwrap() > 72.);
        let lib = Library::new(d.path().to_owned()).unwrap();
        let snapshot = json!({"tracks":[track]});
        assert!(lib.save(&snapshot.to_string()).is_err());
        lib.register(p.to_str().unwrap());
        lib.save(&snapshot.to_string()).unwrap();
        let restored = Library::new(d.path().to_owned()).unwrap();
        assert_eq!(restored.load().unwrap(), snapshot.to_string());
        restored.validate(&snapshot["tracks"]).unwrap();
    }
    #[test]
    fn rejects_untrusted_sources() {
        for src in [
            "http://host/music.mp3",
            "file:///a",
            "https://me:pass@host/a",
        ] {
            assert!(https(src).is_err())
        }
    }
}
