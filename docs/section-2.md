# Nova 0.4.2 baseline coverage

This table describes the original preview. See [Discovery changes and remaining differences](../DISCOVERY.md) for the current Linux and Android build.

This is a preview. The following table distinguishes the working paths from gaps in the section 2 specification. An entry in the implemented column does not mean every requirement in the category has passed device testing.

| Area | Implemented | Remaining limits |
| --- | --- | --- |
| A · Engine | Rust queue identities, shuffle, history, undo, mood filters, discovery exclusions, queue gestures and history visibility, timer with optional fade, speed, silence skipping, decoder and mixer details | Adaptive network quality, hardware telemetry and Android crossfade |
| B · Catalog | Guest searches for songs, artists and film albums, optional suggestions, regional charts, offline chart snapshot and track lookup, YouTube Data API search with optional title filtering and public playlist metadata | No direct protected catalog streams, complete new-release feed, Google identity, subscriber feeds, signature bypass or anonymous playback resolver |
| C · Sources | Device import, folder scans, mounted desktop shares, M3U, XSPF, public and authenticated WebDAV, Jellyfin original audio, metadata matching | No built-in SMB client, uploads, persistent private source registry, addon execution or quality switching |
| D · Audio | Progressive HTTPS, stereo desktop processing, EQ, limiter, spatial widening, crossfade, Android Media3 playback | No system-wide exclusive output, DSD, direct USB, Cast, FFmpeg fallback or verified bit-perfect path |
| E · AutoMix | Timed crossfade on desktop | No model-based beat grids, stems, tempo ramps or dual-deck DJ renderer |
| F · Lyrics | Embedded and imported lyrics, LRC and TTML parsing, player preview, line and word timing, copy, opt-in translation of lyrics through a user-configured server | No bundled lyric provider accounts, generated video cards, translated syllable timing or persistent translation cache |
| G · Offline | Manual progressive downloads, playlist and liked selection, skip existing copies, local-file preference, Android Wi-Fi switch | No scheduled background sync, offline adaptive formats or configurable disk cache |
| H · Together | Self-hosted Rust room service, invitations, shared queue, controls, clock sync and reconnect handling | Participants must have matching audio. Exact protocol parity and physical multi-device timing remain unverified |
| I · Integrations | Spotify metadata and playlist links, imports, optional Last.fm and ListenBrainz sharing, artist and album stats, yearly Replay, release check | No automatic installation, cloud backup, Discord, animated provider artwork or AI recommendations |
| J · Native UI | Shared responsive UI, themes and selected Niko settings import, Android background service, media library, widgets and tile, desktop packaging | Incomplete onboarding, localization, account management and external output controls. No web or extension target |
