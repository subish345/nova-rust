# Credits and notices

Nova application source is provided under GPL-3.0-or-later. The full text is in LICENSE. The source folders and lockfiles accompany the preview.

- The Niko Music project by beswinjoe and contributors was supplied in two ZIP files. Its Android and web implementations and Listen Together protocol informed this independent Rust and JavaScript implementation. The supplied license text and Gradle wrapper are preserved. Nova has a separate identity and original interface.
- Gradle Wrapper and AndroidX libraries, including Media3 and WebKit, retain their respective Apache-2.0 notices. See docs/licenses/Gradle.txt and Gradle-NOTICE.txt.
- The Android HTTPS media transport uses OkHttp and Okio by Square and contributors under Apache-2.0. See docs/licenses/Gradle.txt and the upstream [OkHttp](https://github.com/square/okhttp) and [Okio](https://github.com/square/okio) projects.
- Manrope by the Manrope Project Authors is licensed under SIL OFL 1.1. Lucide icons use the licenses in docs/licenses/Lucide.txt. The QR encoder is provided under the MIT license.
- See docs/licenses/Dependencies.txt for packaged Rust and JavaScript dependency notices, and the lockfiles for exact versions. The Windows package includes Microsoft's unmodified x64 WebView2Loader.dll from webview2-com-sys 0.39.1. Microsoft retains the rights to its runtime components.
- The six short instrumentals were created for Nova using the Sound tool, trimmed for long quiet tails, faded and encoded as MP3. Their artist labels are fictional. Original album and banner artwork was made with the built-in ImageGen tool. See docs/artwork.md for the prompts. The Nova mark is supplied as an SVG.
- The md5 crate implements the checksum required for Last.fm request signing. See [license](docs/licenses/MD5.txt).
- The built-in streaming index lists public-domain recordings on Wikimedia Commons. See [source details](docs/online.md) and the page IDs in apps/ui/recordings.json and apps/ui/heritage.json.

Desktop Discord IPC uses discord-rich-presence 1.2.0 (MIT). See docs/licenses/discord-rich-presence.txt.
