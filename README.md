# Nova 0.4.2

**[Discovery build guide](DISCOVERY.md)** · Open YouTube Music links, connect a Google library, find synced lyrics, import Niko artist preferences and create personalized stations. Linux includes beta AutoMix. The latest published release may predate these source changes.

[Download Nova](https://github.com/subish345/nova-rust/releases/latest) · [Builds and tests](https://github.com/subish345/nova-rust/actions)

Type any title in the main search bar and press **Enter** or tap **Search online**. The **Play in Nova** section lists playable copies first. Connect a Jellyfin server, a private WebDAV folder or a file playlist under **Online → Connect library**. No external music app is needed to play those files. Catalog listings alone do not supply a licensed stream.

**Moving from Niko Music?** Choose **Settings → Niko Music → Import Niko settings**, select a v1 JSON backup and review the changes. Nova skips credentials and account data. Use **Settings → Music connections** to connect your own accounts. Swipe right on a song row to play it next.

Try **Gokul** or **Grieg** to hear a recording without connecting anything. [Sources and privacy](docs/online.md) · [Section 2 coverage](docs/section-2.md)

Nova is a music player for Android and desktop. Open **After Hours** to try the six included instrumentals, or choose **Add music** to play your own files. The library, playlists, lyrics and sound controls work offline. Listen Together is optional.

[Android home](docs/screenshots/android-home.png) · [Android player](docs/screenshots/android-player.png) · [Detailed test results and limits](docs/verification.md)

![Nova on Linux](docs/screenshots/linux-home.png)

## Start here

| Platform | How to run |
| --- | --- |
| Linux x86-64 | Open the executable `Nova-Linux` or run `./Nova-Linux` from its folder. If a copy loses its executable permission, run `chmod +x Nova-Linux`. The GitHub Linux archive contains the player named `Nova`. The build uses the installed GTK 3, WebKitGTK 4.1, ALSA and desktop file portal. It was built and tested on Fedora 45. |
| Android 8 or later | Open `Nova-Android.apk` on the phone. This preview is debug signed and installs as `io.nova.music.dev`. See [Android instructions](apps/android/README.md) for rebuilding, signing and testing. |
| Windows x64 | Unzip the entire Windows archive and start `Nova.exe`. Keep `WebView2Loader.dll` beside it. The computer needs the Microsoft Edge WebView2 Runtime. The executable is unsigned and has not been run on Windows. |
| macOS | On a Mac with Xcode command line tools, Rust and Node.js 24, run `bash Build-Mac.command` in the unzipped source. It builds a local app and ZIP for the current architecture. The macOS app bundles use local ad hoc signatures. |

No signup, API key or server is needed to play local music. The base application ID is `io.nova.music`. The sample artist names are fictional labels for original instrumental tracks generated for Nova with Sound.

## Search and play inside Nova

To find a movie score, type the movie title and tap **Albums & film soundtracks**. Compare release years, genres and credits, then select an album for its track list. **Online → Search online** also has dedicated Songs, Albums & films and Artists filters. Public discovery works without a login. **Home → Recent chart releases** shows up to 12 of the newest releases in your regional Apple Music top 50. This is a chart sample. Search the catalog directly for other releases.

Choose **Online → Play now**. Type a title, artist, album or genre. Select a result to play it without leaving Nova. The six included samples work immediately. Import your music or choose **Connect library** to search your own WebDAV folders, M3U and XSPF playlists over HTTPS.

Use the Online filter to play a remote copy or save selected search results as an offline playlist. Catalog results identify matching files you can play. YouTube results also open the official player. A catalog entry alone supplies no audio. See [setup and privacy](docs/online.md).

![Play now](docs/screenshots/linux-direct.png)

[Download versioned builds](https://github.com/subish345/nova-rust/releases/latest) · [Builds and tests](https://github.com/subish345/nova-rust/actions/workflows/verify.yml) · [Android playback](docs/screenshots/android-direct.png)

**Settings → Appearance** applies Classic, Glass, Black or Ash across the app. Change accents, choose a system, dark or light mode and adjust font, motion, glass blur and row density. Reset style keeps your library and sound preferences. Customize the player, timed lyrics, startup page, song order and home sections below. Android also supports Wi-Fi checks when downloads start, a hidden player status bar and stopping playback when the task is dismissed.

[Linux settings](docs/screenshots/linux-settings.png) · [Android settings](docs/screenshots/android-settings.png) · [Linux search](docs/screenshots/linux-direct.png) · [Android search](docs/screenshots/android-direct.png)

## Using Nova

- **Your library** groups music by song, artist and album. Choose files, select a desktop folder, or scan Android's music library. Imports generally point to the original files. Keep those files accessible. Android scanning requires permission.
- **Find and save** with the search box, heart button and track options menu. Choose **Add to playlist** to create a list or append a song. Each playlist entry can be moved or removed independently. The plus on a featured mix saves it as a playlist.
- **Play queue** supports duplicates, reordering, play next, removal, shuffle and undo. Use drag and drop on desktop or the arrows on any device. **Keep current** removes all other entries. **History** shows recently started songs and listening statistics.
- **Now playing** opens from the small cover. Tap **Lyrics** to import a UTF-8 LRC, enhanced LRC, TTML or text file up to 1 MiB. Select a timed line to seek. On desktop, Nova also looks for embedded lyrics or a matching `.lrc` or `.ttml` beside a track.
- **Sound** includes a five-band EQ, presets, speed and a sleep timer. Desktop also has an adjustable equal-power crossfade up to 12 seconds and stereo widening. Desktop speed changes pitch. Output uses the OS mixer. The information panel reports application formats only.
- **Stream or download a link** accepts direct HTTPS audio files you have permission to use. Live links are session-only. Keep the app open during downloads, which are limited to 256 MiB each. Removing a track from the library leaves its file in place.
- **Desktop shortcuts** include Space for playback, left and right arrows to seek five seconds, Ctrl/Cmd K to search and Escape to go back.

## Listen Together

Every participant needs a matching copy of the track. The server coordinates playback and exchanges track metadata and display names. It does not transmit audio. All six demo tracks are included in every app build.

For a single-computer test, open a terminal in the folder containing the Linux server and run

```sh
JAM_ALLOWED_ORIGINS='tauri://localhost,http://tauri.localhost,https://tauri.localhost' ./Nova-Server-Linux
```

On Windows, open PowerShell in the extracted folder and run

```powershell
$env:JAM_ALLOWED_ORIGINS = 'tauri://localhost,http://tauri.localhost,https://tauri.localhost'
.\Nova-Server.exe
```

Open **Listen together** in Nova, enter `http://127.0.0.1:8000` and a name, then create a room. A phone or another computer needs a reachable HTTPS server with WebSocket support. See the [server guide](crates/party-server/README.md) before deploying. No hosted service is provisioned. Sessions are held in memory and disappear on restart.

## Build from source

The workspace uses Rust stable, Cargo, Node 24 and npm. Rust 1.100.1, Node 24.20.0 and JDK 21 were used for this build. Install the development packages for GTK 3, WebKitGTK 4.1, ALSA, Wayland and a C/C++ compiler on Linux. Install the MSVC C++ build tools and WebView2 on Windows. On macOS use Xcode Command Line Tools. The shared UI is packaged into both native apps and uses the host bridge.

Run the following from the folder containing this README.

```sh
npm --prefix apps/ui ci
npm --prefix apps/ui run build
cargo build --locked --release -p nova-desktop -p nova-party-server
```

The executables are in `target/release` as `nova` and `nova-party-server`, with `.exe` on Windows. For a GNU Windows build, include the x64 WebView2 loader shipped by the pinned webview2-com-sys crate alongside the app. The desktop source uses Tauri 2. The project includes a CI matrix for native Linux, Windows, macOS and the Android build. The remote workflow has not been run.

For Android, follow [the native build guide](apps/android/README.md). Use the `build-native.sh` step before Gradle. No signing key, personal library or server secrets are included.

### Checks

```sh
cargo fmt --all -- --check
cargo check --locked --workspace
cargo test --locked --workspace
cargo clippy --locked --workspace --all-targets -- -D warnings
NOVA_SERVER_BIN="$PWD/target/release/nova-party-server" npm --prefix apps/ui test
```

The optional desktop audio tests require a working default audio output and an audio fixture directory. See [verification](docs/verification.md) for the exact commands.

## GitHub Actions

Nova Rust has its own repository. Pushes to any branch and pull requests to `main` run tests and build release packages. For a new version, update the app versions and Android version code before including `[release]` in the head commit message on `main`. Android, Linux and Windows must pass before the workflow publishes those downloads. Both Mac builds must pass before they are attached to the same release with SHA256SUMS-macOS.txt. Existing release tags are never overwritten. Choose the appropriate architecture and verify each download with its checksum file.

## Source guide

| Path | Responsibility |
| --- | --- |
| `crates/engine` | Shared Rust queue, library ranking, search, playback history, playlist state, timing parsers and LRC export |
| `apps/ui` | Local responsive UI, navigation, media controls, typed JSON operations and Listen Together client |
| `apps/desktop` | Tauri host, native dialogs, metadata, private app data, downloads, decoding, resampling, DSP and audio output |
| `apps/android` | JNI bridge, Android WebView, Media3 session, file access, Keystore, widgets, intents and Quick Settings |
| `crates/online` | Catalog, Spotify, YouTube, ListenBrainz, Jellyfin, WebDAV and M3U clients |
| `crates/party-server` | Axum REST and WebSocket server, sync math, queue edits, presence and optional server-side recommendation endpoint |
| `docs` | Source analysis, design, coverage, screenshots, asset provenance and notices |

Read [architecture and scope](docs/architecture.md) for behavior, remaining work and the comparison of the two reference archives. The [artwork notes](docs/artwork.md) include image prompts and paths. Nova application source is provided under GPL-3.0-or-later. See [LICENSE](LICENSE) and [third-party notices](THIRD-PARTY.md).
