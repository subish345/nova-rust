# Nova Android migration to Rust

## Scope and constraints

Move one subsystem at a time from Nova Android 1.10.1 (version code 43, source commit `fb4f587b9226e3bf2a0976f076b11c7a0d1c319b`) into Rust. Keep the existing Compose interface, controls, storage formats, offline behavior and Android integration working. Only push and publish releases to `subish345/nova-rust` when explicitly authorized by the owner. Never commit credentials, signing keys or private media. Preserve the separate 0.5.0 client in `apps/android`, the desktop app and the existing crates.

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

### Fourth verified batch (Batch 5a)

- Ported pure binary container/tagger logic with zero new Cargo crates, zero `unsafe` blocks, zero `unwrap`/`expect`/`panic!` in non-test code, `catch_unwind` + `exception_check`/`exception_clear`, and pre-alloc bounds checks (`usize::try_from` before `try_reserve_exact`):
  - `mp4_boxes`: `rust/src/mp4_boxes.rs` (internal helper, no JNI).
  - `mp4_sidx`: `rust/src/mp4_sidx.rs`, `Mp4SidxRust.kt`, `Mp4Sidx.kt`, `Mp4SidxRustParityTest.kt`.
  - `flac_tagger`: `rust/src/flac_tagger.rs`, `FlacTaggerRust.kt`, `FlacTagger.kt`, `FlacTaggerRustParityTest.kt`.
  - `webm_tagger`: `rust/src/webm_tagger.rs`, `WebmTaggerRust.kt`, `WebmTagger.kt`, `WebmTaggerRustParityTest.kt`.
  - Android instrumentation: `RustParityTest.kt` adds `mp4Sidx`, `flacTagger`, and `webmTagger` asserting `NovaRust.wasUsed(...)`.
- Wire/safety design: 1-byte status prefix (`[0]` = unchanged/unsupported/malformed so `required` mode stays green while preserving the original `ByteArray` ref; `[1][payload...]` = splice/header/patch; `[2]` = WebM `head` prefix retry; `null` strictly reserved for JNI/wire error). Uses splice/prefix APIs (`mp4_sidx` splice, `flac_tagger` metadata prefix, `webm_tagger` `4096`-byte prefix + `fileSize`) to avoid copying full audio bodies across JNI; Kotlin pre-filters Unicode BMP `isBlank()` strings and encodes `US_ASCII` `coverMime`.
- Verified results:
  - Rust: `cargo fmt --check`, `cargo test --locked --offline` (`37 passed; 0 failed`), `cargo clippy --locked --offline --all-targets -- -D warnings` all PASS.
  - JVM native-required: 187 suites, `1688` tests, `1` skipped (`GeniusTest`), `0` failures/errors.
  - JVM Kotlin-reference (`-PnovaReference=true`): 187 suites, `1688` tests, `1` skipped (`GeniusTest`), `0` failures/errors.
  - Native `.so` checks (`app-dev-universal-debug.apk`): 14 `Java_*` symbols exported (`T`: 7 Batch 1 + 1 Batch 2 + 3 Batch 3a + 3 Batch 5a) and all `LOAD` segments aligned to `0x4000` (16 KB) on `arm64-v8a`, `armeabi-v7a`, and `x86_64`.
  - Emulator `Medium_Phone` (API 35, `x86_64`, `-gpu software`): `RustParityTest` `10/10` PASS (`Time: 0.028`, `INSTRUMENTATION_CODE: -1`); cold launch smoke `1913ms`; 0 crashes/errors.
- Built dev APK SHA-256s:
  - `app-dev-universal-debug.apk`: `f3f6f1d59be3293e781b6cdb38a81e5b76ed6bc291fb305a2daf6032a8895e28`
  - `app-dev-arm64-v8a-debug.apk`: `57a5ea9bd3ccd3b871a72bf3e4220d213471477017ac9a16dc8b26e18534c910`
  - `app-dev-armeabi-v7a-debug.apk`: `c6e82c53f8eba380dafbd029e60faaa9ccdfdadfea0c1a19fad0ff19f7f5d290`
  - `app-dev-x86_64-debug.apk`: `b84d0e41182579dbf74dfc1d2e6c7316e796df2bf3054252cb278d2124cf3f91`
  - `app-dev-debug-androidTest.apk`: `d6d5ce6b2e654656bd7eff560fea6ec520b1dbbfd848b3de36d7da91d1b37140`
- Caveats: temporary `Vec<i8>` <-> `Vec<u8>` duplicate buffers in `mp4_sidx`/`flac_tagger`/`webm_tagger` noted for future large-MP4 hardening; Batch 1 `catch_unwind`/`try_from` hardening and `VersionTimeMap` `LazyThreadSafetyMode.NONE` still deferred; no pixel diff run (no UI/layout changed); no physical ARM hardware run yet.
- Next roadmap: Batch 5b (`Mp4Tagger`, `ManifestFile`, `OfflineDash`), Batch 3b (`SyllableRuns`, `LocalGroups` ID/sort, `BucketMath` counter ops, `TrackMatcher` dedicated batch), Batch 4 (queue/playback policy), Batch 6 (DSP/lyrics post-processing), Batch 7 (settings/backup/party/clock), Batch 8 (keep Compose/Media3/platform adapters in Kotlin), plus Batch 1 JNI hardening.

### Fifth verified batch (Hardening 1h)

- Hardened Batch 1–5a JNI boundaries, byte-buffer handling, and lazy thread safety across 8 files with zero new Cargo crates, zero `unsafe` blocks, zero non-test `.unwrap()`/`.expect()`/`panic!`/`unimplemented!`/`todo!`, and no UI/API/behavior changes:
  - `rust/src/queue.rs`: `catch_unwind` + `exception_check`/`exception_clear` on `nativeOrder`; `usize::try_from(end - first)`, `u32::try_from(i.checked_add(1)?)`, `i32::try_from(order.len())`; unit assertions for negative `first`/`end` and `i32::MAX` empty range.
  - `rust/src/discovery.rs`: `catch_unwind` + `exception_check`/`exception_clear` on all 4 JNI entry points (`-1` sentinel preserved on `nativeListeningPattern`); `if limit <= 0 { return [2, 0]; }` matching `DailyDiscovery.kt:176` (`todays.size >= limit`); `usize::try_from` + `try_reserve_exact` + `resize` (modulo-3 check before alloc in `nativeAcoustics`); `i32::try_from` on output lengths; `prune` returns `Option<Vec<i64>>` via `try_reserve_exact(12)`; unit assertions for `limit` in `[0, -1, i32::MIN]`.
  - `rust/src/lrc.rs`: `catch_unwind` + `exception_check`/`exception_clear` on `nativeStage`; `usize::try_from` + `try_reserve_exact` + `resize`; `stamps` returns `Option<Vec<[i32; 3]>>` with `try_reserve(1)`, checked `offset`, and `row_offsets` using `checked_add` + `i32::try_from`; unit test `row_offsets_reject_i32_and_usize_overflow`.
  - `rust/src/lyrics.rs`: added `exception_check`/`exception_clear` on `render` JNI; `usize::try_from` + `try_reserve_exact` + `resize`; `i32::try_from(result.len())`; `try_reserve(1)` on `words`/`lines` and `try_reserve_exact(text.len())` on `out`.
  - `rust/src/flac_tagger.rs`, `rust/src/mp4_sidx.rs`, `rust/src/webm_tagger.rs`: shared `pub(crate) read_jbytes`/`write_jbytes` using `usize::try_from`, `try_reserve_exact`, `i32::try_from`, and an 8 KiB stack chunk (`[0i8; 8192]`) eliminating full-buffer `Vec<i8>` <-> `Vec<u8>` duplication; static `&[0u8]`/`&[2u8]` sentinels.
  - `shared/src/commonMain/kotlin/com/music/nova/data/model/VersionTimeMap.kt`: `LazyThreadSafetyMode.NONE` -> `LazyThreadSafetyMode.PUBLICATION` (line 24).
- Verified results (independent verifier passed static, Rust, XML, APK SHA-256, and `.so` checks):
  - Safety audit across all 13 `rust/src/*.rs`: `unsafe=0`, zero non-test `unwrap`/`expect`/`panic!`, all 14 `extern "system"` functions protected with `catch_unwind` + `exception_check`/`exception_clear`.
  - Rust: `cargo fmt --check`, `cargo test --locked --offline` (`38 passed; 0 failed`), `cargo clippy --locked --offline --all-targets -- -D warnings` all PASS.
  - JVM native-required: 187 suites, `1688` tests, `1` skipped (`GeniusTest`), `0` failures/errors.
  - JVM Kotlin-reference (`-PnovaReference=true`): 187 suites, `1688` tests, `1` skipped (`GeniusTest`), `0` failures/errors.
  - Native `.so` checks (NDK `28.2.13676358`, `app-dev-universal-debug.apk`): 14 `Java_*` symbols exported (`T`) and all `LOAD` segments aligned to `0x4000` (16 KB) on `arm64-v8a` (422,776 B), `armeabi-v7a` (290,712 B), and `x86_64` (467,560 B).
- Built dev APK SHA-256s:
  - `app-dev-universal-debug.apk`: `f8a39883326a762f104611deb73337c4512d19a51947b4932df3ec70071fc96c` (160,191,553 B)
  - `app-dev-arm64-v8a-debug.apk`: `82318b2bdde7284efdc3c3da44a0199f58c0e883a2bf9861cc58acbb04f81116` (103,571,782 B)
  - `app-dev-armeabi-v7a-debug.apk`: `0c3324cf9cae8a2083855137d02665c3db365d727e0b2b6861c3568df93e5810` (97,579,176 B)
  - `app-dev-x86_64-debug.apk`: `371aeba7523d128fb3d0d365e3d38805b927e95cae3decfd3b4208ac8a648b3c` (106,644,647 B)
  - `app-dev-debug-androidTest.apk`: `d6d5ce6b2e654656bd7eff560fea6ec520b1dbbfd848b3de36d7da91d1b37140` (587,897 B)
- Caveats / deferred: `Medium_Phone` instrumentation deferred because headless `emulator-5554` reported `adb: device unauthorized` (not bypassed or wiped; to be verified with the full side-by-side UI/feature pass once authorized). Existing tagger/sidx parity tests only pass buffers `< 8192` B; `> 8 KiB` multi-chunk `read_jbytes`/`write_jbytes` tests are queued in Batch 5b. No physical ARM hardware run yet.
- Next: Android Studio Flatpak `cargo` fallback, then Batch 5b (`Mp4Tagger`, `OfflineDash`, `ManifestFile`).

### Sixth verified batch (Batch 5b) & Android Studio Flatpak fix

- Android Studio Flatpak (`2026.2.3.7`) readiness (`e22ee61`): gitignored `local.properties`, scoped `init.d/nova-offline-deps.gradle`, Flatpak `data/gradle/gradle.properties` (Temurin 21), and `CARGO_HOME`/`~/.cargo/bin` fallback in `apps/nova-android/build.gradle.kts` (`rustHost`) and `apps/nova-android/rust/build-android.sh`. Verified headless Flatpak build (`cargo_on_path=NO`, no `--init-script`): `BUILD SUCCESSFUL in 35s` (`:app:buildRustAndroid`, CMake 3 ABIs, `:rustHost`, `:shared:jvmTest`, `:app:assembleDevDebug`).
- Ported pure MP4 tagging, MPEG-DASH parsing/playlist formatting, and manifest assembly helpers with zero new Cargo crates, `unsafe=0`, zero non-test `.unwrap()`/`.expect()`/`panic!`/`unimplemented!`/`todo!`, `catch_unwind` + `exception_check`/`exception_clear` on every JNI entry point, `usize::try_from` + checked arithmetic before `try_reserve_exact`, and 8 KiB chunked JNI transfers:
  - `mp4_boxes` ext: `rust/src/mp4_boxes.rs` (`BoxRef.raw_size32`, `Sample.{offset,size}`).
  - `mp4_tagger`: `rust/src/mp4_tagger.rs`, `Mp4TaggerRust.kt`, `Mp4Tagger.kt`, `Mp4TaggerRustParityTest.kt` (patch-list `[1]` protocol avoiding `mdat` copy-back; `[0]` preserves `===` original `ByteArray` ref; ISO-8859-1 `0xA9` atoms, `raw_size32==0`, 16B extended `moov`, PNG/JPEG cover, freeform `NOVA_LYRICS`, signed-`Long` high-bit `co64`, negative `stco` count).
  - `offline_dash`: `rust/src/offline_dash.rs`, `OfflineDashRust.kt`, `OfflineDash.kt`, `OfflineDashRustParityTest.kt` (pure-std XML scanner, exact case-sensitivity rules, `&amp;` unescaped last, 9 verbatim refusal codes via `[0][errCode]`, hostile `r` guard `MAX_SEGMENTS=1_000_000`, shortest-decimal `HALF_UP` `%.3f` matching JVM `java.util.Formatter` incl. `1.0005 -> 1.001` and `0.0625 -> 0.063`).
  - `manifest_file`: `rust/src/manifest_file.rs`, `ManifestFileRust.kt`, `ManifestFile.kt`, `ManifestFileRustParityTest.kt` (UTF-16 `hlsSegments` with 4 verbatim error codes, `flacInit` with 7 error codes incl. exact FourCC, `flacSegmentSamples`, `flacFinalizeHeader` with signed `i64` `wrapping_mul` + div, `m4aSegmentRanges`; `ManifestFileRustParityTest` returns early in `reference` mode while failing hard in `required` mode).
  - Android instrumentation: `RustParityTest.kt` adds `mp4Tagger`, `offlineDash`, and `manifestFile` asserting `NovaRust.wasUsed(...)`.
  - Multi-chunk `> 8192` B partial-final-chunk coverage across all 3 parity suites (`mdat=19_003` + `cover=9_517`, `1_157` doubles + `9_013` B padding, `> 4096` UTF-16 chars + `9_517` B segment).
- Verified results (independent verifier passed static, Rust, XML, APK SHA-256, and `.so` checks):
  - Rust: `cargo fmt --check`, `cargo test --locked --offline` (`46 passed; 0 failed`), `cargo clippy --locked --offline --all-targets -- -D warnings` all PASS.
  - JVM native-required: 190 suites, `1695` tests, `1` skipped (`GeniusTest`), `0` failures/errors.
  - JVM Kotlin-reference (`-PnovaReference=true`): 190 suites, `1695` tests, `1` skipped (`GeniusTest`), `0` failures/errors.
  - Native `.so` checks (NDK `28.2.13676358`, `app-dev-universal-debug.apk`): 22 `Java_*` symbols exported (`T`, identical across all 3 ABIs) and all `LOAD` segments aligned to `0x4000` (16 KB) on `arm64-v8a` (515,424 B), `armeabi-v7a` (361,760 B), and `x86_64` (570,600 B).
- Built dev APK SHA-256s:
  - `app-dev-universal-debug.apk`: `f0af62380d69fb4f6af9d1e8dd27e9a2a7c7267c335454a167848005bfd45081` (159,950,529 B)
  - `app-dev-arm64-v8a-debug.apk`: `69fc052875c4efa8ac493e266f7a8ad109af16b38b876f601f5d654096d906bd` (103,532,249 B)
  - `app-dev-armeabi-v7a-debug.apk`: `0f585e5f5e95c621a357c734e3bb0e5b3c98c12deb0ac4c0b3e9408dab0dccc5` (97,365,683 B)
  - `app-dev-x86_64-debug.apk`: `209bf3ab7d0df4137c3299406172709c16dc6932ffc7cfcd728f2d872b2cec14` (106,683,962 B)
  - `app-dev-debug-androidTest.apk`: `23bbf7776c31aa3cc26dd6f0188a95189ffa72824afaccf48564f36dced07c72` (589,153 B)
- Caveats / deferred: `Medium_Phone` instrumentation deferred (`adb: device unauthorized` headless; awaiting visible authorization for combined `RustParityTest` + full side-by-side feature comparison vs `Nova-v1.10.1-universal.apk`). No physical ARM hardware run yet.
- Next: Batch 6a+6c (`TransitionPolicy.kt`, `EqualizerCurve.kt`), then Batch 3b / 6b / 6d / 4a / 4b.

### Seventh verified batch (Batch 6a+6c)

- Modules ported offline with zero new Cargo crates (`unsafe = 0`, zero non-test `.unwrap()`/`.expect()`/`panic!` across all 18 `rust/src/*.rs`, all **29 `extern "system"` fns** wrapped in `catch_unwind` + `exception_check`/`exception_clear`, `*Kotlin` fallbacks retained):
  - `transition_policy`: `rust/src/transition_policy.rs`, `shared/src/{commonMain,jvmSharedMain}/kotlin/com/music/nova/playback/smart/TransitionPolicyRust.kt`, `TransitionPolicy.kt`, `TransitionPolicyRustParityTest.kt` (zero strings over JNI via type codes and source indices / `-1..-3` fallbacks; `jvm_f64_cmp`, NaN-propagating `kotlin_max`/`kotlin_min`, `orZero`/`clamp`, `alignTempoOctave`, `stretchReachable` `1e-9` epsilon, `floor((len-1)*0.85)`, exact reason ordering).
  - `eq_curve`: `rust/src/eq_curve.rs`, `shared/src/{commonMain,jvmSharedMain}/kotlin/com/music/nova/playback/EqualizerCurveRust.kt`, `EqualizerCurve.kt`, `EqualizerCurveRustParityTest.kt` (exact `f32`-before-widening order, `0.01f` threshold; runs only on slider/preset/tone-pad change, never audio thread).
  - Android instrumentation: `RustParityTest.kt` adds `transitionPolicy` and `equalizerCurve` (15 `@Test` methods covering all 29 `Java_*` symbols).
- Verified results (independent verifier #59 passed static, Rust, XML, APK SHA-256, and `.so` checks):
  - Rust: `cargo fmt --check`, `cargo test --locked --offline` (`53 passed; 0 failed`), `cargo clippy --locked --offline --all-targets -- -D warnings` all PASS.
  - JVM native-required: 192 suites, `1700` tests, `1` skipped (`GeniusTest`), `0` failures/errors.
  - JVM Kotlin-reference (`-PnovaReference=true`): 192 suites, `1700` tests, `1` skipped (`GeniusTest`), `0` failures/errors.
  - Native `.so` checks (NDK `28.2.13676358`, `app-dev-universal-debug.apk`): 29 `Java_*` symbols exported (`T`, identical across all 3 ABIs) and all `LOAD` segments aligned to `0x4000` (16 KB) on `arm64-v8a` (559,248 B), `armeabi-v7a` (402,016 B), and `x86_64` (624,408 B).
- Built dev APK SHA-256s:
  - `app-dev-universal-debug.apk`: `027ac10c8e18c6e2a8484d1d597fc6ea3d4b347abe4965ccb1df4469ff0dd278` (160,577,777 B)
  - `app-dev-arm64-v8a-debug.apk`: `fc356f51a501c01a0e12721bae78a81f6081128a933c89205ebc73c994f4576a` (103,576,073 B)
  - `app-dev-armeabi-v7a-debug.apk`: `e3c4bc1cec195071316778579e0d184ec9094893f59dd17c4fb6e04df4286a21` (97,405,939 B)
  - `app-dev-x86_64-debug.apk`: `a3242fc3bff427160a5e13f7d46dd040b7ecc8d1bf592d4eb6981f52b39b8fdd` (106,737,770 B)
  - `app-dev-debug-androidTest.apk`: `c214354343a7bb771590ca6229e1e222c042df6cc62ee28eb7db2bc5d0968583` (589,827 B)
- Caveats / deferred: `Medium_Phone` instrumentation deferred (`adb: device unauthorized` headless; awaiting visible authorization for combined `RustParityTest` — 15 tests covering all 29 `Java_*` symbols — and full side-by-side Nova 1.10.1 vs NovaRust feature/screen comparison). No physical ARM hardware run yet.
- Next remaining batches: `3b` (`syllable_runs`, `enhanced_lrc`, `lyric_alignments`, `background_vocals`), `6b` (`loop_mix`), `6d` (`transition_planner`), `4a` (`QueueTimeline` index planners), `4b` (`QueueBuilder.orderForSmoothMix`), plus optional `3c` (`local_groups`/`bucket_math`/numeric scoring).

### Eighth verified batch (Batch 3b)

- Ported four lyric post-processing subsystems offline across 19 files (7 modified, 12 new) with zero new Cargo crates, `unsafe = 0`, zero non-test `.unwrap()`/`.expect()`/`panic!`/`unimplemented!`/`todo!` across all 22 `rust/src/*.rs`, all **35 `extern "system"` fns** wrapped in `catch_unwind` + `exception_check`/`exception_clear`, pre-alloc bounds checks (`usize::try_from`, checked math, `try_reserve`/`try_reserve_exact`), 8 KiB chunked JNI array transfers, and `*Kotlin` fallbacks preserved:
  - `syllable_runs`: `rust/src/syllable_runs.rs`, `SyllableRunsRust.kt`, `SyllableRuns.kt`, `LyricLine.kt` (`LyricSyllable.normalized` only), `SyllableRunsRustParityTest.kt` (reuses `crate::lyrics::blank`, BMP `isUnspacedScript`, negative `startChar` allowed, stable sort; hosts shared 8 KiB `read_jchars`/`read_jlongs`/`read_jints`/`finish_byte_array` helpers).
  - `enhanced_lrc`: `rust/src/enhanced_lrc.rs`, `EnhancedLrcRust.kt`, `EnhancedLrc.kt`, `EnhancedLrcRustParityTest.kt` (reuses `syllable_runs::words_from_runs_slices`; 8-pass entity decode with `&amp;` last, `i32` radix parse, JVM `0..=0x10FFFF` incl. lone surrogates, regex line terminators after `trim()`, `2..=3`-digit fractions, `TAIL_MS=800`, `minOf(row, firstWord)`).
  - `lyric_alignments`: `rust/src/lyric_alignments.rs`, `LyricAlignmentsRust.kt`, `LyricAlignments.kt`, `LyricAlignmentsRustParityTest.kt` (Kotlin interns singer IDs/types; strict `0.85_f32`; flips null/`GROUP` lines together with sung lines).
  - `background_vocals`: `rust/src/background_vocals.rs`, `BackgroundVocalsRust.kt`, `BackgroundVocals.kt`, `BackgroundVocalsRustParityTest.kt` (whole-list batch call, UTF-16 offsets, wrapping `i32` word-start walk; Kotlin evaluates runtime `backing.any { it.isLetterOrDigit() }` for zero Unicode drift across JDK 21 and Android API 26+).
  - Android instrumentation: `RustParityTest.kt` adds `syllableRuns`, `enhancedLrc`, `lyricAlignments`, and `backgroundVocals` asserting `NovaRust.wasUsed(...)`.
- Verified results (independent verifier #71 passed static, Rust, XML, APK SHA-256, and `.so` checks):
  - Rust: `cargo fmt --check`, `cargo test --locked --offline` (`63 passed; 0 failed`), `cargo clippy --locked --offline --all-targets -- -D warnings` all PASS.
  - JVM native-required: 196 suites, `1711` tests, `0` failures/errors, `1` skipped (`GeniusTest`) — `shared:jvmTest` 45/228, `sharedUi:jvmTest` 16/114, `app:testDevDebugUnitTest` 135/1369.
  - JVM Kotlin-reference (`-PnovaReference=true`): identical (45/228, 16/114, 135/1369, total `1711`, `0` fail/err, `1` skipped `GeniusTest`).
  - Native `.so` checks (`app-dev-universal-debug.apk`): **35** identical `Java_*` symbols exported (`T`: 29 + 6 new) and all `LOAD` segments aligned to `0x4000` (16 KB) on `arm64-v8a`, `armeabi-v7a`, and `x86_64`.
- Built dev APK SHA-256s:
  - `app-dev-universal-debug.apk`: `4a67b2fe1c3ef85b606adfee0ce240f92cdf549ae156060486bba5125335f842` (160,657,873 B)
  - `app-dev-arm64-v8a-debug.apk`: `67a827c461eda4b9da92a678cdc1c59d918f6982ed67db0c4694a0c85e012c88` (103,615,689 B)
  - `app-dev-armeabi-v7a-debug.apk`: `f7114a482f47954f30de512b2cece41e99b73437894f9db997896bdab566b68b` (97,433,667 B)
  - `app-dev-x86_64-debug.apk`: `4de454e0bf44b520e355408353708671a24ab7111c9251e9665686fdb0c071d6` (106,785,098 B)
  - `app-dev-debug-androidTest.apk`: `3a464a5c4bfa164118b67a0c63677525d7eccc4fd7c6536a88dcb77fc3cc0020` (591,629 B)
- Caveats / deferred: emulator `Medium_Phone` instrumentation deferred (no authorized device/emulator running). Non-blocking verifier observation (#71): `SyllableRunsRust.kt:50` and `EnhancedLrcRust.kt:32,41` pre-size `ArrayList(count)` before checking `count` against `buf.remaining()` minimum record bytes (safe for trusted Rust output).
- Next remaining batches: `6b` (`loop_mix`), `6d` (`transition_planner`), `4a` (`QueueTimeline` index planners), `4b` (`QueueBuilder.orderForSmoothMix`), plus optional `3c`.

### Ninth verified batch (Batch 6b)

- Ported `LoopMix.kt` (`loop_mix`) offline across 8 files (4 modified, 4 new) with zero new Cargo crates, AGPLv3 sec. 13 license header preserved (`Copyright (C) 2026 Kushagra Singh`; port of `loopMix.ts` / AutoMix by David Finnegan), `unsafe = 0`, zero non-test `.unwrap()`/`.expect()`/`panic!`/`unimplemented!`/`todo!` across all 23 `rust/src/*.rs`, all **39 `extern "system"` fns** wrapped in `catch_unwind` + `exception_check`/`exception_clear`, 8 KiB chunked `read_jfloats`/`read_jbooleans`/`read_jlongs`, and `*Kotlin` fallbacks preserved:
  - `rust/src/lib.rs` (`mod loop_mix;`), `rust/src/transition_policy.rs` (`pub(crate)` visibility promotions only per #69, zero behavior change), `rust/src/loop_mix.rs` (`nativeSungSpans`, `nativeMaskStats`, `nativeBuildClock`, `nativePlanWithClock`; zero strings cross JNI; exact JVM `kotlin_round_to_int` handling `0.49999999999999994 -> 0`, `-1.5 -> -1`, `0.5 -> 1`, `NaN -> 0`; `f32 -> f64` before `rms_from_level` and strict `>` `VOCAL_ACTIVE_THRESHOLD`; `mask_stats` last-window `fps` & additive coverage; `nearest` `<=` earlier tie-break; `minBy` `[1.0, 2.0, 0.5]` strict `<`; stable `sort_by_key`; `jvm_f64_cmp` sort; `first_clean` skipping `mask_stats` when `sung` has no touching span; finite/progress guard in `loops_between`; non-null status prefix on rejections; full `beatTimes` returned once per setup so playback ticks stay in Kotlin).
  - `shared/src/{commonMain,jvmSharedMain}/kotlin/com/music/nova/playback/smart/LoopMixRust.kt`, `LoopMix.kt` (retains `planKotlin`/`maskStatsKotlin`/`sungSpansKotlin`/`buildBeatTimesKotlin`), `LoopMixRustParityTest.kt` (3 tests incl. multi-chunk `8500` lines + `3000` floats, overlapping windows, strict `>`, `0.49999999999999994`, NaN bounds, steep ramp `100->141`, exact `why`, energy fallback, `LYRICS_AND_MASK`, standalone `Clock` folds, `NovaRust.wasUsed("loop_mix")` under `required`).
  - Android instrumentation: `RustParityTest.kt` adds `loopMix()`.
- Verified results (independent verifier #74 passed static, Rust, XML, APK SHA-256, and `.so` checks):
  - Rust: `cargo fmt --check`, `cargo test --locked --offline` (`67 passed; 0 failed`), `cargo clippy --locked --offline --all-targets -- -D warnings` all PASS.
  - JVM native-required: 197 suites, `1714` tests, `0` failures/errors, `1` skipped (`GeniusTest`) — `shared:jvmTest` 46/231 (`LoopMixRustParityTest` 3/3, `LoopMixTest` 20/20), `sharedUi:jvmTest` 16/114, `app:testDevDebugUnitTest` 135/1369.
  - JVM Kotlin-reference (`-PnovaReference=true`): identical (46/231, 16/114, 135/1369, total `1714`, `0` fail/err, `1` skipped `GeniusTest`).
  - Native `.so` checks (`app-dev-universal-debug.apk`): **39** identical `Java_*` symbols exported (`T`: 35 + 4 new) and all `LOAD` segments aligned to `0x4000` (16 KB) on `arm64-v8a`, `armeabi-v7a`, and `x86_64`.
- Built dev APK SHA-256s:
  - `app-dev-universal-debug.apk`: `0a6c25e22e7721918da4c48d6f3b802ca267d3d81eec30604931ec5df8d315d1` (160,728,017 B)
  - `app-dev-arm64-v8a-debug.apk`: `75cbf84fd85b425f82826c7a30ada0ea3b67dd381fb2f0000e1eec75d7a64b8c` (103,645,249 B)
  - `app-dev-armeabi-v7a-debug.apk`: `7a659df3529fd26f7e551fe9df4933fbf03a0254aec73adc0907c7f79d707bbc` (97,456,683 B)
  - `app-dev-x86_64-debug.apk`: `104577f273fb17687fce75fe5fe0f4129a84c9bccd9ad34fb582b9d077a77ba5` (106,822,474 B)
  - `app-dev-debug-androidTest.apk`: `1603de0fb1d85ba03e8b08caf26fd99469a73eaf6c1a197b5c0d2949d2b3935c` (592,290 B)
- Caveats / deferred / non-blocking notes (#74): emulator `Medium_Phone` instrumentation deferred (no authorized device/emulator running); `LoopMix.plan` drops `result.clock` and `LoopMix.Clock` calls `nativeBuildClock` once per plan setup (still zero per-tick JNI, identical `ClockData`); `LoopMixRust.kt:55-56` relies on trusted Rust `count` before `ArrayList(count)` (same note as Batch 3b).
- Next remaining batches: `4a+4b` (`QueueTimeline`, `QueueBuilder.orderForSmoothMix`), `6d` (`transition_planner`), plus optional `3c`.

### Tenth verified batch (Batch 4a+4b)

- Ported `QueueTimeline.kt` index planners (`queue_timeline`) and `QueueBuilder.orderForSmoothMix` (`queue_builder`) offline across 10 files (4 modified, 6 new) with zero new Cargo crates, `unsafe = 0`, zero non-test `.unwrap()`/`.expect()`/`panic!`/`unimplemented!`/`todo!` across all 25 `rust/src/*.rs`, all **46 `extern "system"` fns** wrapped in `catch_unwind` + `exception_check`/`exception_clear`, 8 KiB chunked `read_jints`/`finish_ints`, and `*Kotlin` fallbacks preserved:
  - `rust/src/lib.rs` (`mod queue_builder; mod queue_timeline;`).
  - `queue_timeline`: `rust/src/queue_timeline.rs`, `shared/src/jvmSharedMain/kotlin/com/music/nova/playback/QueueTimelineRust.kt`, `QueueTimeline.kt`, `QueueTimelineRustParityTest.kt` (6 JNI exports: `nativeFindUserQueueInsertionIndex`, `nativeComputeJumpOrder` [`[0]` non-null on OOB], `nativeUpcomingUserQueueIndices`, `nativePlayedUserQueueIndices`, `nativeSectionedOrder`, `nativeAvoidIdentityShuffle`; wrapping `currentIndex + 1`; unseeded `.shuffled()` and Song wrappers stay in Kotlin).
  - `queue_builder`: `rust/src/queue_builder.rs`, `shared/src/jvmSharedMain/kotlin/com/music/nova/playback/QueueBuilderRust.kt`, `QueueBuilder.kt`, `QueueBuilderRustParityTest.kt` (`nativeOrderForSmoothMix`; reuses `transition_policy::{align_tempo_octave, stretch_reachable, kotlin_max, read_jdoubles}`, `flac_tagger::read_jbytes`, `syllable_runs::read_jints`, `queue_timeline::finish_ints`; Kotlin pre-normalizes artist/album IDs, Camelot keys, and `meanEnergy` incl. negative/level-window fallback; strict `>` with `-Inf` init, current `pool` index `-0.03` penalty, `out_bpm > 0 && in_bpm > 0`; `extend`/`isSameRecording`/`normalisedTitle`/`artistSet` stay in Kotlin).
  - Android instrumentation: `RustParityTest.kt` adds `queueTimeline()` and `queueBuilder()`.
- Verified results (independent verifier #81 passed static, Rust, XML, APK SHA-256, and `.so` checks):
  - Rust: `cargo fmt --check`, `cargo test --locked --offline` (`73 passed; 0 failed`), `cargo clippy --locked --offline --all-targets -- -D warnings` all PASS.
  - JVM native-required: 199 suites, `1718` tests, `0` failures/errors, `1` skipped (`GeniusTest`) — `shared:jvmTest` 48/235 (`QueueTimelineRustParityTest` 2/2, `QueueBuilderRustParityTest` 2/2), `sharedUi:jvmTest` 16/114, `app:testDevDebugUnitTest` 135/1369.
  - JVM Kotlin-reference (`-PnovaReference=true`): identical (48/235, 16/114, 135/1369, total `1718`, `0` fail/err, `1` skipped `GeniusTest`).
  - Native `.so` checks (`app-dev-universal-debug.apk`): **46** identical `Java_*` symbols exported (`T`: 39 + 7 new) and all `LOAD` segments aligned to `0x4000` (16 KB) on `arm64-v8a`, `armeabi-v7a`, and `x86_64`.
- Built dev APK SHA-256s:
  - `app-dev-universal-debug.apk`: `079736c618bac2e8d8cca4bd45843da3d1147f7b3602458c244abbcef4b69c33` (161,546,153 B)
  - `app-dev-arm64-v8a-debug.apk`: `386010ed87c8e3a65ad165260ed94fc3e707c59fde15cfaf6f29186a43b96a28` (104,444,721 B)
  - `app-dev-armeabi-v7a-debug.apk`: `328298e700b205863fc2415f0c0423772d0897583a6734ec2c8b927f38109c36` (98,251,515 B)
  - `app-dev-x86_64-debug.apk`: `b91360a5adaa1ff50bc408913a1df7b411bc83e87815a431adbc4120e5d47bd3` (107,624,226 B)
  - `app-dev-debug-androidTest.apk`: `7c1e406de9639c7663db6193e6b04d10e5e3f490e80dbc97491107c8042bcf02` (594,012 B)
- Pre-existing Kotlin bug noted (untouched to preserve original Nova behavior): `TransitionPolicy.kt:166-172` `alignTempoOctave` loops forever on `+Inf` BPM (`Inf / 2.0 == Inf > 1.5`); Rust `transition_policy.rs:116-123` already guards `!is_finite()`, verified under `nova.rust.mode == "required"`.
- Caveats / deferred / non-blocking notes (#81): emulator `Medium_Phone` instrumentation deferred (no authorized device/emulator running); `QueueTimeline.kt:186` uses `?.getOrNull() ?: computeJumpOrderKotlin(...)`, invoking `computeJumpOrderKotlin` redundantly on Rust's non-null `[0]` OOB sentinel (both return `null`, `wasUsed("queue_timeline")` already true).
- Next remaining batch: `6d` (`transition_planner`), plus optional `3c`.

### Eleventh verified batch (Batch 6d)

- Ported `TransitionPlanner.kt` (`transition_planner`) offline across 8 files (4 modified, 4 new) with zero new Cargo crates, AGPLv3 sec. 13 license header preserved (`Copyright (C) 2026 SFG545` + `Copyright (C) 2026 Kushagra Singh` / Orchard), `unsafe = 0`, zero non-test `.unwrap()`/`.expect()`/`panic!`/`unimplemented!`/`todo!` across all **26** `rust/src/*.rs`, all **49 `extern "system"` fns** wrapped in `catch_unwind` + `exception_check`/`exception_clear`, and `*Kotlin` fallbacks preserved:
  - `rust/src/lib.rs` (`mod transition_planner;`), `rust/src/loop_mix.rs` (`pub(crate) fn kotlin_round_to_int` visibility only), `rust/src/transition_planner.rs` (3 JNI exports: `nativeIsSpokenOrLive`, `nativePlanWsola`, `nativePlanTransition`; zero strings over plan JNI; reuses `transition_policy` helpers/consts, `loop_mix::kotlin_round_to_int`, `syllable_runs::read_jchars`, `queue_timeline::finish_ints`; hand-rolled ASCII `SPOKEN_TEXT`/`LIVE_TEXT` with `-`/`–`/`—`; `whole_bars` IEEE `round_ties_even` + `1e-6` epsilons vs `round_rate`/adaptive `kotlin_round_to_int`; `bass_swap_fraction_for` `1e-9` epsilons + tie-breaks; strict `MIN_INCOMING_RATE..=MAX_INCOMING_RATE` in `phrase_switch` & `adaptive_overlap`; `mean_energy` `>= 0`; `incoming_start_point` first non-null vs `audible_start_of` min; `outgoing_playback_rate = 1.0`; `clamp_to_mix_window`; exact guard order `albumSequential && sameAlbum && !hasInteriorMixOut` -> `spoken_or_live` -> `< 45s`).
  - `shared/src/{commonMain,jvmSharedMain}/kotlin/com/music/nova/playback/smart/TransitionPlannerRust.kt` (maps Unicode `♯`/`♭` `KEY_INDEX` and mode IDs; `REASON_BEAT_CONFIDENCE = 1 shl 2`, `REASON_TEMPO_DISTANCE = 1 shl 3`), `TransitionPlanner.kt` (retains `isSpokenOrLiveKotlin`/`planWsolaTransitionKotlin`/`planTransitionKotlin`, `CrossfadeMode`, `TransitionTrackInfo`, `TransitionStyle`, `FilterTransitionVariant`, `TransitionPlan` [`fadeMs`], `sameAlbum`, `analysisReadyForTrack`, `latestIncomingCue`, `echoTailSeconds`, and reason/policyReasons formatting; zero UI/`CrossfadeController` drift), `TransitionPlannerRustParityTest.kt` (2 tests incl. Unicode dashes, `5000`-char multi-chunk, `C♯`/`D♭` keys, guard precedence, WSOLA/phraseBar 8&16/phraseSwitch/mixWindow/unmixable/plain-reroute/calm 2x/bass handoff/`600s` multi-chunk curves, `fadeMs`, `NovaRust.wasUsed("transition_planner")` under `required`).
  - Android instrumentation: `RustParityTest.kt` adds `transitionPlanner()` (**23** `@Test` methods total covering all **49** `Java_*` symbols).
- Verified results (independent verifier #85 passed static, Rust, XML, APK SHA-256, and `.so` checks):
  - Rust: `cargo fmt --check`, `cargo test --locked --offline` (`76 passed; 0 failed`), `cargo clippy --locked --offline --all-targets -- -D warnings` all PASS.
  - JVM native-required: 200 suites, `1720` tests, `0` failures/errors, `1` skipped (`GeniusTest`) — `shared:jvmTest` 49/237 (`TransitionPlannerRustParityTest` 2/2), `sharedUi:jvmTest` 16/114, `app:testDevDebugUnitTest` 135/1369.
  - JVM Kotlin-reference (`-PnovaReference=true`): identical (49/237, 16/114, 135/1369, total `1720`, `0` fail/err, `1` skipped `GeniusTest`).
  - Native `.so` checks (`app-dev-universal-debug.apk`): **49** identical `Java_*` symbols exported (`T`: 46 + 3 new) and all `LOAD` segments aligned to `0x4000` (16 KB) on `arm64-v8a`, `armeabi-v7a`, and `x86_64`.
- Built dev APK SHA-256s:
  - `app-dev-universal-debug.apk`: `1b57c255695e5148ae5799b8fc004d76c239dbe60b1feb126cde3e9cbd6865ec` (161,666,873 B)
  - `app-dev-arm64-v8a-debug.apk`: `41e5b32576827be725de3a5018725c7f627b7b3c3868c30cbc4ac2307f6a5647` (104,499,929 B)
  - `app-dev-armeabi-v7a-debug.apk`: `443c241f77cf7bf2ea54b83225e97786fd9fc8396f9fe36b79e111a65682cdf8` (98,303,267 B)
  - `app-dev-x86_64-debug.apk`: `529768ba77a3ccc181f9f1bef43a53425243362c4a8a256c35fb08f1bf7d0e1b` (107,695,794 B)
  - `app-dev-debug-androidTest.apk`: `64ccfc6f13feb4c0c95a3d624a3aaea1acbdbf7c09a0a1ef9711de3a027c2568` (594,544 B)
- Caveats / deferred / non-blocking notes (#85): `contains_live_marker` Branch 2 Option A checks only 1 trailing line terminator (synthetic `"\n "` or `"\n\n"` edge); emulator `Medium_Phone` pass (`RustParityTest` 23 `@Test` methods covering all 49 `Java_*` symbols + full side-by-side Nova 1.10.1 vs NovaRust feature comparison) pending authorized `Medium_Phone`.
- Optional future work: Batch `3c` (`local_groups`/`bucket_math`/numeric scoring).

### Twelfth verified check — Final emulator parity (`RustParityTest` 23/23)

- Verified side-by-side on `Medium_Phone` (`emulator-5554`, Android 15 / SDK 35, `1080x2400 @ 420dpi`, ABI `x86_64,arm64-v8a`) comparing published `Nova-v1.10.1-universal.apk` (`com.music.nova`, SHA-256 `5cb25a5eaaddfb22b984c3829109087cbd2844ad3ce0844fc750dd6720edb059`) against host-signed `com.dev.nova`:
  - **Keystore finding:** Flatpak Android Studio signed `app-dev-universal-debug.apk` (`dace504a9095e6e582e91f21d6fb83c838034ce82cd692dab246008c70b6da78`) with `~/.var/app/com.google.AndroidStudio/config/.android/debug.keystore` (`SHA-256 D0:20:51:80:...`), mismatching host `~/.android/debug.keystore` (`EA:72:84:95:...`, sig `b6c91293`) used by `androidTest` and existing `com.dev.nova` on `Medium_Phone`. Rebuilt `:app:assembleDevDebug` and `:app:assembleDevDebugAndroidTest` offline on host Gradle so both install via `-r` without uninstalling `com.dev.nova`.
  - **Built host-signed APK SHA-256s:**
    - `app-dev-universal-debug.apk`: `cf08c6df386b523bc022e8a07123c88b32ad9172cd620bbbde85e9031e17b882` (160,009,954 B)
    - `app-dev-debug-androidTest.apk`: `06ecae1222df65f4d052165899657ee4f4daf2385e8a3e6db72a4acede5c5030` (594,540 B)
- **Android instrumentation (`RustParityTest`):**
  - Initial run: `22/23 PASS`, 1 test-expectation typo at `RustParityTest.kt:302` (`expected:<[1, 0, 2, 3]> but was:<[1, 2, 0, 3]>`). Confirmed in `QueueTimeline.kt:334-337`: with `restored = [3, 2, 1, 0]` and `upcoming = [CONTEXT, USER_QUEUE, CONTEXT, AUTOPLAY]`, both `sectionedOrderKotlin` and Rust preserve restored order inside each tier (`USER_QUEUE [1], CONTEXT [2, 0], AUTOPLAY [3]`).
  - After fixing line 302 only and rebuilding `:app:assembleDevDebugAndroidTest`: **`OK (23 tests)`**, `Time: 0.052s`, **`INSTRUMENTATION_CODE: -1`**.
- **Offline cold-start, PSS memory, and logcat (`Active default network: none`):**
  - `com.music.nova` (release R8/AOT, non-debuggable): `TotalTime = 979 ms`, `WaitTime = 980 ms`, `TOTAL PSS = 95,547 KB` (`TOTAL RSS = 196,620 KB`, `Native Heap = 23,584 KB`, `Java Heap = 20,508 KB`, `Unknown = 19,208 KB`).
  - `com.dev.nova` (debuggable, unminified multi-dex): `TotalTime = 1,703 ms`, `WaitTime = 1,705 ms`, `TOTAL PSS = 265,362 KB` (`TOTAL RSS = 369,548 KB`, `Native Heap = 23,904 KB` [`+320 KB` vs ref], `Java Heap = 33,844 KB`, `Unknown = 161,824 KB`). PSS/cold-start delta reflects debuggable/unminified APK vs release R8/AOT.
  - `logcat`: `nativeloader: Load .../lib/x86_64/libnova_core.so ...: ok` verified; **0** `AndroidRuntime:E`, `libc:F`, `DEBUG:F`, `art:F`, `FATAL EXCEPTION`, or `PlaybackException`.
- **Side-by-side 18-screen offline visual parity (`1080x2400`, content crop `y=[100:2320]`):**
  - **12/18 `0.0000%` content diff:** `daily-discovery`, `explore`, `search`, `settings`, `settings-storage` (`0.0000%` full-frame too); `local-songs`, `local-folders`, `local-all-3`, `history`, `equalizer`, `settings-playback`, `settings-local-music` (status-bar clock tick only).
  - **6 non-zero content diffs (all state/animation, zero layout/logic regressions):** `player-collapsed` (`0.4193%`) & `queue` (`0.4193%`) and `lyrics` (`5.2349%`, all 4 embedded cues present) due to ref's pre-saved `Ten seconds` cue vs rust at `0:00` `Signal start`; `home` (`0.5214%`, `REPLAY '26` pill) & `library` (`54.2088%`, `YOUR LISTENING EXPERIENCE` card) due to ref's pre-existing play history; `radio` (`10.3894%`, MAE `0.3619`, max `13`) due to animated gradient phase drift.
- **Local 3-format playback smoke (`Filter non-music audio` toggled OFF, tested, restored `true`):** `NovaDecoderCheck.m4a`, `Nova Preview.wav`, and `NovaSignal.flac` all reached `PLAYING(3)` with `error=null` and 0 crashes/errors in both `com.music.nova` and `com.dev.nova`.
- **Not testable offline / emulator limits:** Google/YT Music sign-in, live Home/Explore/Radio feeds, YT/Addon search, Mixes generation, Spotify import, Listen Together sync, online lyrics fetch/romanization/translation, Automix 32 MB model download, populated Replay '26 history, Dolby Atmos (unsupported on emulator), USB DAC / bit-perfect / Bluetooth switching, and acoustic EQ/loudness listening.
- **Cleanup:** removed `/sdcard/Music/NovaDecoderCheck.m4a`, `/sdcard/Music/Nova Preview.wav`, and `/data/local/tmp/ui*.xml` (pre-existing `/sdcard/Music/NovaSignal.flac` preserved); restored `wifi_on=1`, `mobile_data=1`, `airplane=0`; stopped `Medium_Phone` cleanly.

### Thirteenth verified check — Polish + Batch 3c (`b69f142`), R8 `devBenchmark` & `RustParityTest` 25/25

- **Batch Polish + Batch 3c (`b69f142`, 11 modified + 6 new, independent verifier #113 PASS):**
  - Polish fixes: `TransitionPolicy.kt` `alignTempoOctave` now guards `!isFinite()` (`+Infinity` BPM asserted equal Kotlin == Rust == `["n1","n0","n2"]`); `transition_planner.rs` `contains_live_marker` handles trailing whitespace after newline (`"\n "`, `"\n\n"`, `"\u{2028} "`); `SyllableRunsRust.kt`, `EnhancedLrcRust.kt`, and `LoopMixRust.kt` guard `buf.remaining()` before `ArrayList(count)` pre-sizing; `QueueTimeline.kt` skips redundant `computeJumpOrderKotlin` on Rust's `[0]` OOB sentinel.
  - Batch 3c pure cores (zero new crates, `*Kotlin` fallbacks retained): `rust/src/bucket_math.rs` (`BucketMathRust.kt`, `BucketMath.kt`, `BucketMathRustParityTest.kt`; `kotlinx.serialization`/SHA-256/`primaryArtist` kept in Kotlin) and `rust/src/local_groups.rs` (`LocalGroupsRust.kt`, `LocalGroups.kt`, `LocalGroupsRustParityTest.kt`; comparator equivalence ranks preserve `CASE_INSENSITIVE_ORDER`/`Locale.ROOT`/case-sensitive `subtitle` tie-breaks). Remaining `RecommendationEngine.kt` helpers stay in Kotlin due to default-locale `.lowercase()`, `XorWowRandom`, and trivial string-set dedup.
  - Safety audit across all **28** `rust/src/*.rs`: `unsafe = 0`, zero non-test `.unwrap()`/`.expect()`/`panic!`/`unimplemented!`/`todo!`, all **57/57** `extern "system"` fns protected with `catch_unwind` + `exception_check`/`exception_clear`.
  - Rust: `cargo fmt --check`, `cargo test --locked --offline` (**82 passed; 0 failed**), `cargo clippy --locked --offline --all-targets -- -D warnings` clean.
  - JVM native-required & `-PnovaReference=true`: identical **202 suites, `1726` tests, `1` skipped (`GeniusTest`), `0` fail/err** (`shared` 49/237, `sharedUi` 16/114, `app` 137/1375).
  - Dev APK SHA-256s: `universal` `3b88ce02052a34c1046befacf13ac597caf02ecfbbe573c7e575a17b39c701e5` (`160,255,710 B`), `arm64-v8a` `3215bb30b8282f1a7538a3095d42093ebf5175976a8ebaa4d909f76f0bc2e30b`, `armeabi-v7a` `bc59d5984edceee40ab69d9252170ec213f1fb7816269c24847ebac91fedad43`, `x86_64` `c35de74b0deb95b14fb3a0fc65ba54e7943fcd9782c8bf63dc15692c6c85342f`, `androidTest` `0ef574e8188ed2ea302c4b6b4ac22b6fca5cea385f02cb4360a3ea1465332f5b` (`596,487 B`).
- **R8-minified non-debuggable `devBenchmark` (`com.dev.nova.benchmark`, `versionCode=43`, `1.10.1`, signed with `~/.android/debug.keystore`, offline `BUILD SUCCESSFUL in 2m 38s`):**
  - Benchmark APK SHA-256s: `universal` `d3b2192a83dfe620e62644013849856516422afcca0fee9a04957799047283ef` (`109,299,957 B`), `arm64-v8a` `3aecdcd516f88de0e5d3a9f0034a97c4d1a56c1bd76be92a7e05951d64e6a1b2`, `armeabi-v7a` `c7e0a794739c0d241bf7e0943e082109a6213fb6088ba90f9052e55b1251c451`, `x86_64` `b1f5457f5cd1a169e7d122cfb4540e2359f9f01b3bd72f7a0193719153b701d4`.
  - ELF & R8: **57** identical `Java_*` exports and all 4 `LOAD` segments `0x4000` (16 KB) aligned on `arm64-v8a`, `armeabi-v7a`, and `x86_64` (plus all 7 other `libnova*.so` libs aligned `0x4000`). R8 `seeds.txt` kept **26/26** Rust bridge classes (25 `*Rust` + `LrcLib`); **0** `native` methods in `usage.txt`.
- **Emulator `RustParityTest` (`Medium_Phone`, API 35, `b69f142`):** **`OK (25 tests)`**, `Time: 0.046s`, **`INSTRUMENTATION_CODE: -1`** (includes `bucketMath` and `localGroups`).
- **Offline R8-vs-R8 Cold-Start & Meminfo (3x alternating `am start -W -S`, `wifi=0 data=0`, both `versionCode=43` `1.10.1` non-debuggable):**
  - `com.music.nova` median (runs 1/2/3): `TotalTime = 753 ms` (`847/753/749`), `TOTAL PSS = 81,535 KB`, `TOTAL RSS = 191,184 KB`, `Native Heap = 21,516 KB`, `Dalvik Heap = 15,188 KB`, `Unknown = 19,180 KB` *(had pre-existing saved Discovery card + miniplayer)*.
  - `com.dev.nova.benchmark` median (runs 1/2/3): `TotalTime = 503 ms` (`645/503/482`, `-250 ms`), `TOTAL PSS = 74,593 KB` (`-6,942 KB`), `TOTAL RSS = 183,320 KB` (`-7,864 KB`), `Native Heap = 21,952 KB` (`+436 KB`), `Dalvik Heap = 11,092 KB` (`-4,096 KB`), `Unknown = 536 KB` (`-18,644 KB`) *(fresh post-onboarding Home screen)*.
- **3-Format R8 Playback Smoke (`com.dev.nova.benchmark`, decoded-PCM baseline verified via `ffprobe`/`ffmpeg -v error -xerror`):**
  - `NovaSignal.flac` (44.1 kHz mono 24-bit FLAC, active signal + 4 synced lyric lines): **`PLAYING(3)`**, `error=null`, `Hi-Res Lossless` badge, all 4 lyric cues rendered.
  - `NovaDecoderCheck.m4a` (48 kHz stereo 16-bit ALAC via vendored FFmpeg): **`PLAYING(3)`**, `error=null`.
  - `Nova Preview.wav` (44.1 kHz mono 16-bit PCM): **`PLAYING(3)`**, `error=null`.
  - **0** app crashes/errors in `logcat` (`E AndroidRuntime`, `F libc`, `F DEBUG`, `F art`, `FATAL EXCEPTION`, `PlaybackException`, `UnsatisfiedLinkError`, `ClassNotFoundException`, `NoSuchMethodError`). One unrelated emulator `droid.bluetooth` `libbluetooth_jni.so` `on_hardware_error` SIGABRT appeared.
- **Cleanup:** removed `/sdcard/Music/NovaDecoderCheck.m4a`, `/sdcard/Music/Nova Preview.wav`, and `/data/local/tmp/ui*.xml` (pre-existing `NovaSignal.flac` preserved); restored `wifi=1 data=1 airplane=0`; stopped `Medium_Phone` cleanly.

### Fourteenth verified check — Physical ARM64 QA & 5/5 live fix re-verification (`ab951be`)

- **Device:** Xiaomi Redmi Note 7 Pro (`violet`, serial `ce81c463`, Android 10 / API 29, MIUI `V125`, `arm64-v8a`, `4 KB` page size, `1080x2340 @ 440 dpi`, kernel `4.14.117`, SELinux Enforcing).
- **Initial hardware `RustParityTest` (`b69f142`):** **`OK (25 tests)`**, `Time: 0.324s`, **`INSTRUMENTATION_CODE: -1`**, uncompressed `lib/arm64-v8a/libnova_core.so` (`776,464 B`, `Stored`) verified in `base.apk`; cold-start median `932 ms` (`1504/913/932`), `TOTAL PSS` `145.5–148.6 MB`.
- **Automated E2E QA sweep (`com.dev.nova.benchmark`, `08:43`–`09:00`):** 0 crashes, 0 ANRs, 0 app `E`/`F` logcat entries (`gfxinfo`: `29,775` frames, `50th: 5ms`, `90th: 12ms`, `99th: 23ms`, `7.17%` jank). FLAC (`Hi-Res Lossless` + 4 synced cues) and ALAC (`48 kHz` stereo, `Lossless`) both played `PLAYING(3)` with `error=null`. Caught 5 real defects (all confirmed **pre-existing in upstream Nova 1.10.1**, zero Rust regressions).
- **Fixes committed at `ab951be` (`7` files, `rust/` untouched, independent verifier #136 PASS, `1734/1734` JVM tests incl. 8 new `PlayerMenuTrackChangeTest` tests, `1` skip: `GeniusTest`; APK `app-dev-arm64-v8a-benchmark.apk` `52,685,353 B`, SHA-256 `df0c67b440141e0b038cc186bc57af130bdb0826f84aed1e3d115e20d14a95b9`, `57` `Java_*` exports + `0x4000` alignment intact):**
  1. MIUI API 29 ForceDark white-on-white pill CTAs (`values-v29/themes.xml`, `values-night-v29/themes.xml`, `MainActivity.onCreate` `decorView.isForceDarkAllowed = false`).
  2. Equalizer black-on-dark Tone pad puck, 7-band thumbs, and Balance knob (`EqualizerScreen.kt` -> `Color.White`).
  3. Stale Player overflow menu & `Song Info` across track change (`shouldDismissPlayerMenuOnTrackChange` + `SyncPlayerMenuWithTrack` + `rememberEnrichedPlayerSong` keeping `NovaApp` under JVM 65,535-byte limit).
  4. API 29 translucent mini-player bleed-through (`MiniPlayer.kt` opaque `surface` fallback when `reduceDynamicBlur || !isGlassSupported()`, leaving API 31+ untouched).
  5. `History` signed-out CTA (`HistoryScreen.kt` -> `"Sign in"` launching sign-in; `"Try Again"` kept when signed in).
- **Independent live re-verification on `ce81c463` (`lastUpdateTime=2026-12-30 09:20:14`, #140): 5/5 PASS:**
  - Fix 1: `Local Music` `Play` pill on first render pure `#000000` (`1,840 px`) on `#FFFFFF` (`44,287 px`), `#FFFEFE = 0 px`; `Radio` dark theme normal.
  - Fix 2: EQ Dynamic Tone puck, Manual 7-band thumbs, and Balance knob all `(255,255,255)` on dark charcoal.
  - Fix 3: Menu stayed open on seek-to-`0:00`, auto-dismissed on track switch to `Nova Test Signal`, re-opened `Song Info` showed `Nova Test Signal` / `Audio Check` / `Album: Device Tests`.
  - Fix 4: Mini-player over `Settings` solid `(13,13,15)` (`160/160 px`) with `(38,38,39)` border, zero bleed-through.
  - Fix 5: `History` signed-out button reads **`"Sign in"`**.
  - Regression & logcat: `NovaSignal_novatest.flac` `PLAYING(3)`, `speed=1.0`, `error=null`, `Hi-Res Lossless`, all 4 embedded lyric cues visible; 0 crashes/ANRs/errors; temporary test file deleted from disk & MediaStore.
- **Left untouched (upstream Nova 1.10.1 choices / optional follow-up):** `#C477FF` lavender pill contrast (`2.83:1`), `font_scale=1.33` Settings truncations/status-bar scrim, translucent bottom nav pill/back button on API 29, and onboarding IME `adjust=pan`.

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
