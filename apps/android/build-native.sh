#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
sdk="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-$HOME/Android/Sdk}}"
ndk="${ANDROID_NDK_HOME:-$sdk/ndk/28.2.13676358}"
case "$(uname -s)" in
    Linux) host=linux-x86_64 ;;
    Darwin) host=darwin-x86_64 ;;
    *) echo "Use Linux or macOS to build the Android JNI libraries" >&2; exit 1 ;;
esac
toolchain="$ndk/toolchains/llvm/prebuilt/$host/bin"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/native/target}"
for abi in ${NOVA_ABIS:-arm64-v8a armeabi-v7a x86_64}; do
    case "$abi" in
        arm64-v8a) rust=aarch64-linux-android; clang=$rust ;;
        armeabi-v7a) rust=armv7-linux-androideabi; clang=armv7a-linux-androideabi ;;
        x86_64) rust=x86_64-linux-android; clang=$rust ;;
        *) echo "Unsupported ABI $abi" >&2; exit 1 ;;
    esac
    export "CC_${rust//-/_}=$toolchain/${clang}26-clang"
    export "AR_${rust//-/_}=$toolchain/llvm-ar"
    export RUSTFLAGS="-C linker=$toolchain/${clang}26-clang -C link-arg=-Wl,-z,max-page-size=16384"
    cargo build --locked --manifest-path native/Cargo.toml --release --target "$rust"
    dest="${NOVA_ANDROID_BUILD:-$PWD/build}/native/$abi"
    mkdir -p "$dest"
    cp "$CARGO_TARGET_DIR/$rust/release/libnova_jni.so" "$dest/"
done
