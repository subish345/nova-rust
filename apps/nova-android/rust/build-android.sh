#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
sdk="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-$HOME/Android/Sdk}}"
ndk="${ANDROID_NDK_HOME:-$sdk/ndk/28.2.13676358}"
case "$(uname -s)" in
    Linux) host=linux-x86_64 ;;
    Darwin) host=darwin-x86_64 ;;
    *) echo "Use Linux or macOS with the Android NDK" >&2; exit 1 ;;
esac
bin="$ndk/toolchains/llvm/prebuilt/$host/bin"
out="$1"
export CARGO_TARGET_DIR="$PWD/target"
export PATH="$PATH:${CARGO_HOME:-$HOME/.cargo}/bin"
command -v cargo >/dev/null || { echo "Missing cargo; install Rust or add \$HOME/.cargo/bin to PATH" >&2; exit 1; }
for target in aarch64-linux-android armv7-linux-androideabi x86_64-linux-android; do
    case "$target" in
        aarch64-linux-android) abi=arm64-v8a; clang="$target" ;;
        armv7-linux-androideabi) abi=armeabi-v7a; clang=armv7a-linux-androideabi ;;
        x86_64-linux-android) abi=x86_64; clang="$target" ;;
    esac
    linker="$bin/${clang}26-clang"
    test -x "$linker" || { echo "Missing NDK compiler $linker" >&2; exit 1; }
    export "CARGO_TARGET_$(echo "$target" | tr '[:lower:]-' '[:upper:]_')_LINKER=$linker"
    RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384" cargo build --locked --release --target "$target"
    mkdir -p "$out/$abi"
    cp "$CARGO_TARGET_DIR/$target/release/libnova_core.so" "$out/$abi/"
done
