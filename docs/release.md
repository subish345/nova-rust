**One search for local music, online catalogs and playlists.** Open Search and choose All, On device or Playlists. Home retrieves YouTube Music releases and public Spotify lists without Google sign-in. Suggestions identify playable copies. Add copy requires your own audio. Guest catalogs do not supply full commercial streams.

New features include on-device recommendations, Emby support, an editable Spotify shelf and pasted Listen Together invites. Automatic online search sends partial queries to enabled services. Disable it in Settings or use On device. See [sources, privacy and limits](https://github.com/subish345/nova-rust/blob/v0.5.0/docs/online.md).

* Android — install the preview APK. GitHub runners use temporary debug certificates. A different signing certificate prevents an in-place update. Keep the previous app if it contains important data.
* Windows x64 — extract the entire ZIP and open Nova.exe with WebView2 installed.
* Linux x64 — extract the archive and run Nova. Requires GTK 3, WebKitGTK 4.1 and ALSA.
* macOS — when both Mac builds pass, choose the archive for Apple Silicon or Intel. These builds are ad hoc signed and have no Apple notarization.
* The Listen Together server is optional. See the source README and docs/online.md for setup and limitations.

Preview build. Linux and Windows packages are unsigned.
