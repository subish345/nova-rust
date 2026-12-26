# Nova for Linux and Android · Discovery build

Local build based on [Nova Rust 0.4.2](https://github.com/subish345/nova-rust/tree/69879cf1f36ea1c8c64d683769cd1b9bdfabe737). The original release notes describe the starting version. This build extends Nova’s native mixer and shared interface. No Chrome extension is required.

## Get started

Open the standalone Nova-Linux executable on x86-64 Linux or install the local Fedora RPM and launch Nova. Use one copy at a time. This build shares Nova’s library and settings under the io.nova.music application ID. The standalone binary needs GTK 3, WebKitGTK 4.1 and ALSA. The optional server is included in the RPM and listens on loopback port 8000 by default.

* **Home → Made for you** offers Daily discovery and First listen from local music, On repeat from your likes and plays, and Discovery radio from playable online sources. Empty mixes stay hidden. Use the refresh icon to rotate picks, the play button to start, or open a mix to filter and save it. Top picks use Nova’s Rust ranking. Add your own files to expand the initial selection.
* **Track options → Start song radio** starts with that song and builds a queue of related tracks. Local seeds keep playback local. Online seeds can use both online and local tracks. Rankings consider genre, artist, album, mood, activity and discovery exclusions.
* **Settings → Niko Music → Import listening preferences** reads a Niko v1 JSON backup and previews artist preferences. It stores up to 200 artist names and weights locally after confirmation. Reimport replaces them. Use Remove imported artists to reset. Settings migration remains a separate option.
* **Sound → AutoMix** enables a beta beat-aware overlap. A zero crossfade is initially set to six seconds. Nova estimates rhythmic pulses in decoded audio, aligns close tempos and eases the incoming speed back to normal. Varispeed changes pitch by up to 5%. Uncertain, distant or short transitions use ordinary equal-power crossfade. Rooms disable this processing.
* **Settings → Appearance → Artwork** derives accent colors from embedded or bundled cover art. The player reports codec, bit depth when supplied, estimated average file bitrate, decoded sample rate and mixer output.
* **Lyrics** progressively colors timed words in imported lyrics. Enable Keep translated lyrics offline in Settings to reuse up to 20 translations locally. A first translation requires your own LibreTranslate endpoint. The cache stores lyric text and translations on this device. Clearing it or disabling the option removes saved translations.
* **Settings → Discord** optionally connects to the running Discord desktop client using your own numeric application ID. It shares title, artist and playback timing for this session. Pausing clears presence. No account token is requested.

## YouTube, Google and lyrics

* **Online → YouTube → Open link** accepts a YouTube Music or YouTube video URL or ID. No API key is needed for links. Select Open player to use the official visible YouTube player, then press play. The player is separate from Nova’s audio queue. When embedding is unavailable, choose Open in YouTube Music. Playback availability depends on the video, region and system codecs.
* **Search** uses YouTube Data API v3. Enable it in your Google Cloud project. A restricted API key supports public search and public playlists. Google authorization adds My playlists and Liked videos. These are YouTube library results and can differ from the YouTube Music app. Google access is read-only and session-only. Sign out clears the local grant. Sign in again after expiry.
* **Linux Google setup** uses a Desktop OAuth client ID and the client secret if issued. Enter them locally at Online → YouTube → Sign in with Google. Complete authorization in the system browser. The callback is a temporary localhost port. No Google password is accepted in Nova.
* **Android Google setup** uses Play services. Register the Android OAuth client with the exact package and signing certificate SHA-1 in your Google Cloud project. The debug package is io.nova.music.dev. The release package is io.nova.music. Use apksigner verify --print-certs on the APK to identify its certificate. Configure consent and test users as needed. No project credentials or signing keys are distributed in the repository.
* **Lyrics → Find on LRCLIB** searches by title and artist when no local lyrics exist. To run it automatically, enable Settings → Lyrics → Automatically find lyrics. Nova checks artist and title, tolerates three seconds of duration difference when known and prefers synced lyrics. Results for local music are saved with the library. YouTube playback uses the provider’s own captions and controls.
* **Home → Made for you → sparkles** opens AI music discovery. Enter a Nova server configured with a recommendation provider. Confirm to send a limited set of titles, artist preferences and your mood. Suggestions are clickable catalog searches. See crates/party-server/README.md for server configuration.
* **Android** uses the universal debug APK, Android 8 or newer. Settings → Playback and sources lets you set Wi-Fi and mobile bitrate preferences for adaptive Media3 streams. The player can only choose qualities the source supplies. These settings do not control the YouTube player or transcode files. See apps/android/README.md for Android build instructions.

## Remaining differences

This is a partial port. Nova does not provide extracted YouTube audio, YouTube offline downloads, Spotify subscription streaming, arbitrary source plugins, multi-provider lyric fallback, artwork videos, Drive backup, stem separation, pitch-preserving DJ stretching or exclusive USB output. Desktop AutoMix and Discord are not available on Android. Nova rooms require matching tracks. Google Cloud registration and live provider verification remain external setup steps.

## Rebuild

With Rust stable, Node.js 24 and Nova’s desktop build dependencies installed, run these commands from the source root.

```sh
npm --prefix apps/ui ci
npm --prefix apps/ui run build
cargo build --locked --release -p nova-desktop -p nova-party-server
cargo test --locked --release --workspace
NOVA_SERVER_BIN="$PWD/target/release/nova-party-server" npm --prefix apps/ui test
```

The resulting executables are target/release/nova and target/release/nova-party-server.
