# Nova Android migration to Rust

## Scope and constraints

Move one subsystem at a time from Nova Android 1.10.1 (version code 43, source commit `fb4f587b9226e3bf2a0976f076b11c7a0d1c319b`) into Rust. Keep the existing Compose interface, controls, storage formats, offline behavior and Android integration working. Only push to `subish345/nova-rust`. Never commit credentials, signing keys or private media. Preserve the separate 0.5.0 client in `apps/android`, the desktop app and the existing crates.

## Work plan

1. Establish the Android baseline in `apps/nova-android`. Add a reproducible Rust build and a narrow JNI boundary, with the Kotlin path available to compare against and recover from loading failures.
2. Port isolated Discovery, queue and synced-lyrics computations. For each one compare Rust with the Nova implementation and exercise the native path before expanding the scope.
3. Test the original and migrated APKs on Android using the same local fixtures. Verify the tabs, offline behavior, player and lyrics. Record what actually ran.
4. Continue with recommendation ranking, remaining library and queue operations, downloads, metadata and playback logic in independently tested batches. Preserve audio output, permissions, Android Auto and Media3 service lifecycles. Keep platform-specific UI and services until replacements pass the same tests.
5. Release only after all required device and upgrade tests. This migration is not a release.

## Handoff

### First verified batch

- Rust handles seeded queue shuffles, anchoring the current item, continuation pages, and repeat cycle ordering.
- The Discovery refresh limit, refresh history cutoff, listening pattern and tempo/energy weighting run locally in Rust.
- Rust stages repeated LRC timestamps and writes normal and enhanced lyrics. Kotlin still groups words, renders text and accesses providers.
- Kotlin fallback is retained. The normal host test task requires native execution. Pass `-PnovaReference=true` to run the Kotlin reference suite.
- Android 15 x86_64 compared the original release with the development package installed alongside it. Both played the same local FLAC test signal offline and displayed all four embedded lyric cues. Home and Discovery matched pixel for pixel within the tested app area. Player and lyrics were captured at different playback positions.
- Next, compare recommendation ordering with Nova's existing diversity and pacing rules. Keep feature scoring unchanged until ordering has passed its own tests.

### Build and test

From `apps/nova-android`, use JDK 17, Android SDK 36 and 37, NDK 28.2.13676358, CMake 3.22.1, Bash and stable Rust on Linux or macOS. Make the SDK available via `ANDROID_HOME`. Install Android targets once. The Android dev variant installs as `com.dev.nova`, separate from the published app.

```sh
rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
(cd rust && cargo fmt --check && cargo test --locked && cargo clippy --locked --all-targets -- -D warnings)
./gradlew -PandroidReleaseRun=1 :shared:jvmTest :sharedUi:jvmTest :app:testDevDebugUnitTest :app:assembleDevDebug :app:assembleDevDebugAndroidTest
./gradlew -PandroidReleaseRun=1 -PnovaReference=true :shared:jvmTest :sharedUi:jvmTest :app:testDevDebugUnitTest
```

With a test emulator selected, install the Rust debug build and its test package. The instrumentation checks that native calls ran.

```sh
adb install -r app/build/outputs/apk/dev/debug/app-dev-universal-debug.apk
adb install -r app/build/outputs/apk/androidTest/dev/debug/app-dev-debug-androidTest.apk
adb shell am instrument -w -e class com.music.nova.RustParityTest com.dev.nova.test/androidx.test.runner.AndroidJUnitRunner
```
