**Search any song title** and press Enter. Nova lists playable copies above catalog results. To play music beyond the built-in collection, choose **Online → Connect library** and add your own Jellyfin server, WebDAV folder, playlist or local files. A catalog entry on its own cannot supply protected audio.

This version adds regional charts, artist and album browsing, private server playback, offline playlist selection, search deduplication, silence skipping, yearly Replay, optional lyric translation and a release checker. See [coverage and limits](https://github.com/subish345/nova-rust/blob/v0.4.0/docs/section-2.md).

* Android — install the preview APK. GitHub runners use temporary debug certificates. A different signing certificate prevents an in-place update. Keep the previous app if it contains important data.
* Windows x64 — extract the entire ZIP and open Nova.exe with WebView2 installed.
* Linux x64 — extract the archive and run Nova. Requires GTK 3, WebKitGTK 4.1 and ALSA.
* macOS — when both Mac builds pass, choose the archive for Apple Silicon or Intel. These builds are ad hoc signed and have no Apple notarization.
* The Listen Together server is optional. See the source README and docs/online.md for setup and limitations.

Preview build. Linux and Windows packages are unsigned.
