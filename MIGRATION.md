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

Started from the 1.10.1 source tree. Update this section with the verified scope, commands, limitations and first unfinished task at each checkpoint.
