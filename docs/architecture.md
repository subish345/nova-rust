# Implementation and scope

## Reference projects

The supplied archives `nikomusic-main.zip` and `nikomusic-source-main.zip` each contained 1,410 regular files. A comparison of relative paths and SHA-256 content hashes found identical file lists and 29 differing files. Of those, 13 are web files, nine shared Kotlin files, five Android application files and two shared UI files. Changes include the discovery and top picks logic, search, motion artwork and player behavior. The backend files matched.

Those archives describe an Android and web player, shared Kotlin code, native audio components and a Go server. Nova uses their behavior and the accompanying master brief as references. The player shell and Rust code live in a new workspace. The old branding, release URLs, credentials, platform account code and artwork are absent. The GPL license text and Android Gradle wrapper are retained with attribution. The master brief is a longer roadmap than the features delivered in this preview.

## Design

The visual system uses a near-black canvas (#0F0F12), charcoal player (#18181D), ash text (#A1A0AE), violet controls (#B091FF) and green status accents (#A7EF83). Manrope is packaged locally. The light palette preserves the violet and green roles. The internal CSS variables and reduced-motion behavior are in `apps/ui/style.css`.

Wide windows use a left navigation rail, six artwork columns and a persistent bottom transport. Narrow layouts use a compact player, scrollable artwork and bottom navigation. The expanded player switches between stacked portrait and side-by-side landscape layouts. The song and queue stay in the native playback service on Android during rotation. Album artwork preserves its own colors.

## Data flow

The UI serializes Rust actions through one promise chain. An operation contains a library projection, queue and playlist state, and an action. Rust returns a replacement state, search results and recommendations. Tracks have stable local IDs. Every queued occurrence has its own key, so a move follows the selected occurrence even when a song repeats. A single undo snapshot restores the last queue edit.

Android runs the same Rust dispatcher through JNI. Java hosts the Android MediaLibraryService, MediaSession, ExoPlayer and document picker. The packaged UI is loaded through WebViewAssetLoader. The external media browser exposes Quick picks, Recents, Playlists, Liked and All tracks. The developer build includes three widgets, a Quick Settings tile, shared audio and text intents, and the nova party scheme.

On desktop, native file dialogs and Lofty read local tags and covers. Symphonia and a Rust Opus decoder feed two bounded PCM queues. A mixer thread converts to stereo, resamples with a windowed-sinc converter, overlaps adjacent decks and applies EQ, volume, optional stereo widening and a peak limiter. The CPAL callback drains a preallocated ring and fills underruns with silence. HTTPS streaming uses a temporary backing store and a 512 MiB remote-file ceiling. The prefetch deck prepares one next track. Crossfade duration is limited for short tracks.

Desktop library metadata, paths, settings, search history, art thumbnails and listening counts are saved in an atomically replaced JSON file under the per-user app data directory. The desktop snapshot is unencrypted. Android encrypts its library snapshot using a Keystore key with AES-GCM. Offline audio files are stored separately. Direct stream URLs and room session tokens are excluded from the saved library. Room device identifiers are stored separately per server in WebView storage. Room participants receive the current track's title, artist, opaque ID, duration and playback timing. A reachable HTTPS endpoint is required between devices.

See [online setup and privacy](online.md) for service boundaries, session storage and playback sources.

## Preview coverage

| Area | Delivered | Remaining from the brief |
| --- | --- | --- |
| Library and discovery | Local import, folder or MediaStore scanning, tags, artwork, filtered search, playlists, history, counts, daily ranking offline samples, online metadata, Spotify playlist matching and import, public YouTube playlists, recursive read-only WebDAV, M3U and XSPF | Personalized YouTube Music, external provider modules, SMB, WebDAV login and upload |
| Playback | Native Android and desktop playback, queue edits, local autoplay, speed, EQ, sleep timer, desktop crossfade and stereo widening | Beat analysis, model-based AutoMix, loudness matching, silence detection, exclusive output, native USB DAC driver, DSD/DST and FFmpeg fallback |
| Lyrics | Local plain text, LRC, enhanced LRC, timed TTML subset, word highlighting, background lines and timed seek | Provider lookup, translation and sharing |
| Offline | Manual HTTPS downloads, resumable playlist batches and local library persistence | Background playlist synchronization, persistent LRU stream cache, offline adaptive playlists, cloud backup and restore |
| Listen Together | Self-hosted REST and WebSockets, queue and playback synchronization, QR invite, room code, host lock and kick | Physical multi-device latency tests, guaranteed background synchronization and hosted infrastructure |
| Platform | Android media notification, media browsing, widgets, tile, file intents, system/light/dark modes, four surface styles, lyric and player customization, ListenBrainz, desktop shell | Cast, full localization, selectable icons, Last.fm, presence UI, Discord and signed updates |
| Distribution | Android preview APK and Linux and Windows x64 release builds | Publisher signing, installers, macOS validation and store publication. Web and browser extensions were outside the chosen targets. |

The app does not solve provider signatures, bypass protected streaming controls, or include third-party recordings. Use local files and direct links that you are authorized to play or save.
