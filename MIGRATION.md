# Nova Android migration to Rust

## Scope and constraints

Move one subsystem at a time from Nova Android 1.10.1 (version code 43, source commit `fb4f587b9226e3bf2a0976f076b11c7a0d1c319b`) into Rust. Keep the existing Compose interface, controls, storage formats, offline behavior and Android integration working. Local development only: do not push, publish, or upload anything to GitHub or any remote. Never commit credentials, signing keys or private media. Preserve the separate 0.5.0 client in `apps/android`, the desktop app and the existing crates.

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

### Second verified batch (Recommendation Ranking ordering)

- Active workspace copied from `outputs/NovaRust` (`d0336ac`) to `/home/subish-loq/Developement/nova-rust`; `outputs/NovaRust` and `outputs/Nova` left untouched.
- Verification discipline adopted from `erkamyaman/rust-anything` v6.5.0 patterns (without duplicating `nova-core`'s JNI bridge): `cargo fmt --check`, `cargo clippy --locked --offline --all-targets -- -D warnings`, `catch_unwind` + `exception_check`/`exception_clear` at the JNI boundary, pre-alloc bounds checks (`usize::try_from`, modulo check, `try_reserve_exact`), `// SAFETY:` comments on any `unsafe` block, 16 KB `LOAD` alignment, `Java_*` dynamic export checks, and explicit Kotlin/JVM parity edge cases.
- Ported recommendation ordering (`apps/nova-android/rust/src/ranking.rs`, `rust-version = "1.88"` in `rust/Cargo.toml`, `mod ranking;` in `rust/src/lib.rs`) with `RankingRust.kt` (`commonMain` expect + `jvmSharedMain` actual), `RecommendationEngine.kt` (`ScoredTrack` promoted to `internal`, `orderScoredKotlin` extracted, `orderScored` routed through `RankingRust.order`, scoring lines 535-770 unchanged), `RankingRustParityTest.kt`, and `RustParityTest.kt#ranking`.
- Confirmed `ranking::tests::novelty_and_spacing_before_relaxation` expectation `[1, 0, 2, 3]` matches `RecommendationEngine.kt:771-859` (pass 0 blocks `2` and `3`, so pass 1 selects `2` before `3`).
- Fallback semantics retained: `nova.rust.mode=required` throws `IllegalStateException` on native error/invalid negative `limit` with non-empty pool; `auto`/`kotlin` fall back to `orderScoredKotlin` (which throws `IllegalArgumentException` on negative `limit`). Empty pool with negative `limit` returns `emptyList()`.
- Verified results (Temurin OpenJDK `21.0.6+7-LTS`; JDK 17 not installed locally):
  - Rust: `cargo fmt --check`, `cargo test --locked --offline` (`21 passed; 0 failed`), `cargo clippy --locked --offline --all-targets -- -D warnings` all PASS.
  - JVM native-required: 181 suites, `1674` tests, `1` skipped (`GeniusTest`), `0` failures/errors (`RankingRustParityTest`: 5/5 asserting `NovaRust.wasUsed("ranking")`).
  - JVM Kotlin-reference (`-PnovaReference=true`): 181 suites, `1674` tests, `1` skipped (`GeniusTest`), `0` failures/errors (`RankingRustParityTest`: 5/5).
  - Native `.so` checks (`app-dev-universal-debug.apk`): `Java_com_music_nova_data_RankingRust_nativeOrder` plus all 7 Batch 1 `Java_*` symbols exported (`T`), and all `LOAD` segments aligned to `0x4000` (16 KB) on `arm64-v8a`, `armeabi-v7a`, and `x86_64`.
  - Emulator `Medium_Phone` (API 35, `x86_64`, `-gpu software`): `RustParityTest` `4/4` PASS (`lyricsRoundTrip`, `shuffleAndRestore`, `discovery`, `ranking`; `Time: 0.017`, `INSTRUMENTATION_CODE: -1`); logcat clean.
  - Visual parity (offline, dark theme, `NovaSignal.flac`): Home `0 / 2,397,600 (0.0000%)` content diff, Daily Discovery `0 / 2,592,000 (0.0000%)` full/content diff, Lyrics (`0:10`, controls visible) `1,223 / 2,397,600 (0.0510%)` (`Hi-Res Lossless` badge shimmer only).
- Built dev APK SHA-256s:
  - `app-dev-universal-debug.apk`: `7324b382df4992dcaeb041b56a3f12fc8d850341689b8ad27cd6206c7cc870e7`
  - `app-dev-arm64-v8a-debug.apk`: `eba09fc68f8538d72714105857eb20beb7e8424b4be7e3ffa951cf529d8fffae`
  - `app-dev-armeabi-v7a-debug.apk`: `d6405b3cd58a5b495412bf7b72c8fe2a6d7e22c173db4909b42336424380ba96`
  - `app-dev-x86_64-debug.apk`: `a9de6f47a81d03940f840d54fa0ae206326749fccf55e7db9dffeebded2fd6a9`
  - `app-dev-debug-androidTest.apk`: `a0cbd3f0905d2d2b75ee20163031258c999cf841bb704a5cee5105f6160adc11`
- Caveats: direct `orderScoredKotlin` comparison runs on JVM only (`internal` to `:shared`); standalone collapsed Player shot was not re-captured at matched timestamp; Batch 1 `catch_unwind`/`try_from` hardening deferred; no physical ARM hardware run yet.
- Next: Batch 3a (`playlist_order`, `version_map`, `lyric_gaps`).

### Third verified batch (Batch 3a)

- Ported three pure-logic integer/index subsystems with zero new Cargo crates, zero `unsafe` blocks, zero `unwrap`/`expect`/`panic!` in non-test code, `catch_unwind` + `exception_check`/`exception_clear` at every JNI entry point, and `usize::try_from` + modulo checks before `try_reserve_exact`:
  - `playlist_order`: `rust/src/playlist_order.rs`, `PlaylistOrderRust.kt` (`commonMain` + `jvmSharedMain`), `PlaylistOrder.kt`, `PlaylistOrderRustParityTest.kt`.
  - `version_map`: `rust/src/version_map.rs`, `VersionMapRust.kt` (`commonMain` + `jvmSharedMain`), `VersionTimeMap.kt`, `VersionMapRustParityTest.kt`.
  - `lyric_gaps`: `rust/src/lyric_gaps.rs`, `LyricGapsRust.kt` (`jvmSharedMain`), `LyricGaps.kt`, `LyricGapsRustParityTest.kt`.
  - Android instrumentation: `RustParityTest.kt` adds `playlistOrder`, `versionMap`, and `lyricGaps` asserting `NovaRust.wasUsed(...)`.
- Verified results:
  - Rust: `cargo fmt --check`, `cargo test --locked --offline` (`30 passed; 0 failed`), `cargo clippy --locked --offline --all-targets -- -D warnings` all PASS.
  - JVM native-required: 184 suites, `1682` tests, `1` skipped (`GeniusTest`), `0` failures/errors.
  - JVM Kotlin-reference (`-PnovaReference=true`): 184 suites, `1682` tests, `1` skipped (`GeniusTest`), `0` failures/errors.
  - Native `.so` checks (`app-dev-universal-debug.apk`): 11 `Java_*` symbols exported (`T`: 7 Batch 1 + 1 Batch 2 + 3 Batch 3a) and all `LOAD` segments aligned to `0x4000` (16 KB) on `arm64-v8a`, `armeabi-v7a`, and `x86_64`.
  - Emulator `Medium_Phone` (API 35, `x86_64`, `-gpu software`): `RustParityTest` `7/7` PASS (`Time: 0.034`, `INSTRUMENTATION_CODE: -1`); cold launch smoke `2231ms`; 0 crashes/errors.
- Built dev APK SHA-256s:
  - `app-dev-universal-debug.apk`: `ff95b55b7a81e4fd8abb25f3734019c67387aa511c05120ec6d18aacf4b54eb3`
  - `app-dev-arm64-v8a-debug.apk`: `6c79b50294449648160e240d44678e0fad284549a29bfec8abd6da4a105e1bb7`
  - `app-dev-armeabi-v7a-debug.apk`: `af0e1a7bd896723d6f24b90a06c95a6487737ceb18b918d60aed10347105551f`
  - `app-dev-x86_64-debug.apk`: `7cb174d9f88efbccb3022acd0945bdbc8fea4306517ea2a1e903bcdaa731983f`
  - `app-dev-debug-androidTest.apk`: `6312cd6037e55fb3fc1e00885aebdb1d716f80867661903c15980cff643a376c`
- Caveats: `VersionTimeMap.encodedSegments` uses `LazyThreadSafetyMode.NONE` (non-blocking follow-up if shared across threads); no pixel diff run (no UI/layout changed); no physical ARM hardware run yet.
- Next: Batch 5a (`mp4_boxes`, `mp4_sidx`, `flac_tagger`, `webm_tagger`), then Batch 3b/4/6/7.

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
