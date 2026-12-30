# Nova for Android

Nova runs on Android 8.0 (API 26) and newer. It loads the packaged interface from local assets using AndroidX WebKit. Keep Android System WebView updated. No desktop installation or web server is required for offline play.

## Install the preview

The universal debug APK has the package ID `io.nova.music.dev`. On a phone, open the APK and allow the installer for that source when prompted. To install from a computer with Android platform tools and USB debugging enabled, replace `SERIAL` with the device identifier shown by `adb devices`.

```sh
adb -s SERIAL install -r Nova-Android.apk
adb -s SERIAL shell am start -n io.nova.music.dev/io.nova.music.MainActivity
```

The preview uses a development signing certificate. An update to the same package requires the same certificate. Keep the development keystore if you plan to install your own builds over this preview. An uninstall clears Nova's private downloads, playlists and settings.

## Build from source

Use Linux or macOS, JDK 21, Node.js 22.12 or later, npm, Rust stable with rustup, Python 3 and the Android SDK. Set `ANDROID_HOME` to the SDK. Install Android platform 37.0, Build Tools 36.0.0, Platform Tools and NDK 28.2.13676358. The Android project pins Android Gradle Plugin 9.5.2 and includes Gradle Wrapper 9.8.2.

From the Nova source root, run these commands to build the shared interface, compile the Rust JNI library and package the APK.

```sh
npm --prefix apps/ui ci
npm --prefix apps/ui run build
rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
cd apps/android
./build-native.sh
./gradlew assembleDebug
./verify-apk.sh
```

Find the APK at `apps/android/build/outputs/apk/debug/Nova-debug.apk`. Rerun the UI build after changing the interface. Rerun the native script after changing Rust code, or after a Gradle clean. The verification script checks the Android signature, archive alignment, native ELF load alignment and expected media and ABI entries.

| Gradle task | Package | Signing |
| --- | --- | --- |
| `assembleDebug` | `io.nova.music.dev` | Development certificate |
| `assembleBenchmark` | `io.nova.music.benchmark` | Development certificate, optimized with R8 |
| `assembleRelease` | `io.nova.music` | Unsigned, requires the publisher's own release signing key |

For a custom build directory, set `NOVA_ANDROID_BUILD` to the same absolute location for the native script and Gradle. To work with a single ABI, set `NOVA_ABIS` to `arm64-v8a`, `armeabi-v7a` or `x86_64`. The verification script expects a universal APK.

## Device tests

On a dedicated test device or emulator, build the debug app and its instrumentation APK. These tests start muted playback and replace the active queue, so use an isolated test environment.

```sh
./gradlew assembleDebug assembleDebugAndroidTest
adb -s SERIAL install -r -t build/outputs/apk/debug/Nova-debug.apk
adb -s SERIAL install -r -t build/outputs/apk/androidTest/debug/Nova-debug-androidTest.apk
adb -s SERIAL shell am instrument -w io.nova.music.dev.test/androidx.test.runner.AndroidJUnitRunner
```

The tests connect to Media3 through a real controller and browser, check the five car browsing folders, exercise the Rust bridge with duplicate track IDs, check allowed source schemes and verify muted playback, seek, queue advancement and timer pause on bundled audio. A real Android Auto head unit, Bluetooth routes and device-specific equalizer behavior need physical testing.

## Features and data

- Choose individual files with Android's document picker or grant music access to scan MediaStore. File imports retain read access when the provider supports it. Moving the original file or revoking permission can require a new import.
- The Media3 playback service owns the queue during playback, audio focus, media notification, headset controls, equalizer and sleep timer. Equalizer support and exact band frequencies depend on the device. Playback uses the Android system mixer.
- The widget picker includes a 2×2 square, 4×2 wide and 4×1 pill. The Nova Quick Settings tile toggles playback. Open the app once to initialize the saved library.
- The Android Keystore protects the key used to encrypt Nova's saved library snapshot. Offline audio is stored separately in private app storage. Removing an item from the library leaves its audio file in place.
- Android can open an audio file shared via a granted content URI, accept an HTTPS link through text sharing, or open a six-character room code using `nova://party/CODE12`. Direct audio downloads are capped at 256 MiB. The app must stay open for transfers.
- Listen Together requires an HTTPS server reachable by the device with `https://appassets.androidplatform.net` included in `JAM_ALLOWED_ORIGINS`. See [server setup](../../crates/party-server/README.md). The room shares track identity and timing. Each participant needs the music locally.
