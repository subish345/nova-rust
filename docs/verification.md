# Nova 0.5.0 verification

81 Rust, 56 JavaScript and 5 Android instrumentation tests passed locally. The live metadata check covered guest YouTube Music search, releases, album browsing and a Spotify playlist. Android API 35 showed a bundled match and online metadata in one search, returned playlist matches and played a public-domain recording with an advancing position. Commons also returned busy responses. Emby was checked with synthetic data only. Physical devices, private provider accounts and native Mac and Windows interfaces were not tested.

## Nova 0.4.2 verification

- Linux and Android API 35 returned separate 2015 and 2016 albums in a live guest search for Premam. Android opened both track lists and loaded details from the chart shelf. No provider music was downloaded during these checks.
- Local checks passed for 69 Rust tests, 41 JavaScript tests and 5 Android instrumentation tests. They cover distinct album versions, Unicode, privacy boundaries, refreshed songs independent of charts, stale snapshots, concurrent requests, region changes, cursor loops and suggestion limits. Offline and race cases use synthetic responses. Formatting, Clippy, Android lint and APK verification were also run.
- This build adds no Google sign-in or subscriber streaming. Authenticated providers, physical Android hardware and native Windows or Mac user interfaces were not exercised locally. Check GitHub Actions for platform builds.

## 0.4.1 verification

- Passed locally on Linux with 67 Rust tests including optional checks, 34 JavaScript tests, 5 Android instrumentation tests on API 35, Rust formatting and Clippy, Android lint and APK validation. Linux and Windows compiled locally.
- On a muted Android emulator a search for Gokul found a new recording. Swiping right queued it and Next started playback with an advancing media session. A synthetic Niko v1 file changed four settings after review, skipped the name and restored the original preferences on undo. The emulator used a test profile.
- All 313 metadata entries passed automated checks. The 14 added MP3 endpoints returned audio to range requests. Provider testing used no real user credentials. Real Last.fm submissions and authenticated Spotify or YouTube access remain unverified. The macOS workflow runs tests on Intel and cross-compiles the Apple Silicon binaries, checking their architecture. No physical phone, Mac or Windows UI tests were performed.
- See [coverage](section-2.md) for remaining features.

## 0.4.0 verification

- Local tests passed for Rust (63 including optional checks), JavaScript (29) and Android instrumentation (5 on API 35). Formatting, Clippy, Android lint and native alignment checks ran locally.
- A temporary loopback HTTPS fixture served a Nova demo file with simulated Jellyfin and WebDAV responses. Linux signed in, searched, streamed, signed out, saved a WebDAV copy and played it after disconnect. No real private account was used.
- Linux and the Android emulator returned live catalog results, including artist or album metadata and charts, and played a public-domain recording from the search results. Tests used silent audio sinks. Translation batching and validation used synthetic text. A live translation provider, physical Android device, native Windows UI and Mac UI were not tested.
- Check GitHub Actions for release builds on each OS. See [section 2](section-2.md) for limitations.

## 0.3.1 local checks

- 58 Rust tests including optional codec, muted playback and live catalog checks, 22 JavaScript tests and 5 Android instrumentation tests passed. Rust formatting, Clippy, Android lint and APK verification passed.
- In the packaged Linux app, searching for Mountain King and selecting the result started streaming. The offline playlist action saved the MP3. On Linux and the Android API 35 emulator, searching for Chopin nocturnes and selecting a result started playback in Nova. The Android media session reported an advancing position. Smoke tests used muted audio.
- Automated checks cover all 299 metadata entries, direct MP3 host restrictions, search, queue resolution after a download and preventing an automatic transition from local listening to streaming. Live playback was sampled. File availability may change.
- Windows was cross-compiled locally. Mac packaging requires GitHub-hosted Mac runners or a local Mac. Physical Android hardware, the Windows and Mac interfaces and authenticated provider accounts were not exercised in this round.

## 0.3.0 local checks

- 57 Rust tests, including the optional audio, six-format and live metadata checks, 19 JavaScript tests and 5 Android instrumentation tests passed. Formatting, Clippy, Android lint and APK verification completed. Android was tested on an API 35 x86-64 emulator.
- A temporary HTTPS server served Nova’s included samples. On Linux the player indexed the M3U session, found a song by title and played it directly. Offline save created a two-track playlist without writing the test server address to the library. On Android a search for a bundled song started playback inside the app. Tests cover scoped XSPF parsing, duplicate files, cancellation, failed folder access, search and offline retry.
- The local Windows build is cross-compiled. No physical handset, live subscriber account, Windows desktop or Mac desktop was used for interactive checks. Check the GitHub Actions run for native runner results. The earlier preview reports below describe the older versions. The external playback buttons in 0.2.0 were removed.

[Linux direct playback](screenshots/linux-direct.png) · [Android direct playback](screenshots/android-direct.png)


## 0.2.0 checks

- 53 default Rust tests, two additional desktop audio tests and one opt-in live public metadata search passed. Cargo formatting and Clippy passed. All 15 JavaScript tests passed, including offline matching, export parsing, appearance and scrobbling logic.
- Linux and Android API 35 returned live song results. The Linux test intercepted both external search URLs before opening a browser. A temporary loopback HTTPS server served Nova’s original samples, an M3U and a WebDAV listing. The Linux player advanced through both streams with a silent output device. The test share address was absent from the saved library.
- Android imported two of three test items from a Spotify-format JSON file and excluded the wrong artist. The Glass selection survived relaunch on both tested platforms. Five Android instrumented tests passed with foreground audio focus. The debug APK retained its earlier signing certificate. Signature, ZIP and 16 KiB native alignment checks passed for all three ABIs. Lint reported zero errors and 13 warnings.
- Windows x64 cross-build and loader inspection passed. No Windows runtime or Mac was available. The Mac packaging script passed Bash syntax checking only.
- Live Spotify OAuth, keyed YouTube API, ListenBrainz submission and real remote shares were not tested. No provider music was fetched or played. These checks do not establish store readiness or full parity with the master brief.

## Earlier 0.1.0 baseline

| Check | Result |
| --- | --- |
| Cargo formatting, locked workspace check and Clippy with warnings denied | Passed |
| Rust tests | 45 default tests passed. The two opt-in desktop tests also passed when run separately, for 47 total. |
| JavaScript tests | Eight passed, including real two-client room synchronization against a locally launched Rust server. |
| Linux x86-64 | Release compiled and launched on Fedora 45 using a separate display and a temporary library. Checked the home screen, featured mix playback, search, queue, likes, playlist saving, sound controls and creation of a local room with QR invite. |
| Native desktop output | A muted CPAL test advanced playback through the system endpoint. Decode and seek checks used MP3, WAV, FLAC, Opus, Ogg Vorbis and M4A/AAC files derived from the included music. |
| Android | Four instrumented tests passed on a disposable Android API 35 x86-64 emulator. The tests cover the native bridge, media browser, accepted source schemes, playback, seek, queue advance and timer. Manual checks included portrait, landscape, search, playlist edits, scanning, playback during rotation, notification and media controls. |
| Android packaging | Debug, optimized benchmark and unsigned release variants built. The delivered debug APK passes APK Signature Scheme v2, ZIP alignment and native ELF alignment checks for arm64-v8a, armeabi-v7a and x86_64. All JNI libraries have at least 16 KiB PT_LOAD alignment. |
| Android lint | Zero errors and 13 warnings. Ten relate to attributes used on later Android versions. The other three flag ChromeOS ABI detection, the exported media service and backup settings. The APK was independently checked for x86-64, and the service gates external controllers. Revisit the warnings before store submission. |
| Windows x64 | Cross-compiled GNU release app and room server on Linux. Checked executable format and imports, including the x64 WebView2 loader bundled in the ZIP. No Windows runtime test. |

The native audio callback, resampling, duplicate queue identity, undo, enhanced lyric timing, invalid input, clock offset, stale frame rejection and host policies have automated coverage. The screenshots were captured from the running native app and Android emulator.

To run the two opt-in Rust tests, place six local recordings named `sample.wav`, `sample.flac`, `sample.opus`, `sample.ogg`, `sample.m4a` and `sample.mp3` in a fixture directory. Use recordings with more than two seconds of non-silent audio. The native test opens the default device at zero volume.

```sh
NOVA_CODEC_FIXTURES=/path/to/fixtures cargo test --locked -p nova-desktop -- --ignored --test-threads=1
```

## Limits

No physical Android handset, Android Auto head unit, external DAC, Windows machine or Mac was used. External media servers, third-party accounts, optional AI providers, production TLS deployment and room synchronization across real networks have not been verified. Network playback and download compatibility depend on the format and server. A local room test exercises timing and messages, not end-to-end acoustic alignment. The UI records listening time by polling the native player, so background playback while the UI is suspended can be undercounted. No benchmark for very large libraries was performed. The Linux executable uses the system's shared libraries. Rebuild it on the target distribution if its ABI differs.
