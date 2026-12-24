#!/usr/bin/env bash
# Verify a locally built APK without installing it or connecting to a device.
set -euo pipefail
cd "$(dirname "$0")"
sdk="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-$HOME/Android/Sdk}}"
tools="${ANDROID_BUILD_TOOLS:-$sdk/build-tools/36.0.0}"
apk="${1:-${NOVA_ANDROID_BUILD:-build}/outputs/apk/debug/Nova-debug.apk}"
"${tools}/apksigner" verify --verbose "$apk"
"${tools}/zipalign" -c -P 16 4 "$apk"
python3 - "$apk" <<'PY'
import struct, sys, zipfile
with zipfile.ZipFile(sys.argv[1]) as package:
    names = package.namelist()
    required = {"lib/" + abi + "/libnova_jni.so"
                for abi in ("arm64-v8a", "armeabi-v7a", "x86_64")}
    required.update("assets/demo/%d.mp3" % n for n in range(1,7))
    required.add("assets/index.html")
    absent = required.difference(names)
    if absent:
        raise SystemExit("Missing APK content: " + ", ".join(sorted(absent)))
    for name in names:
        if not name.endswith(".so"):
            continue
        data = package.read(name)
        if data[:4] != b"\x7fELF" or data[5] != 1 or data[4] not in (1, 2):
            raise SystemExit("Unrecognized Android ELF " + name)
        wide = data[4] == 2
        phoff, = struct.unpack_from("<Q" if wide else "<I", data, 32 if wide else 28)
        entsize, count = struct.unpack_from("<HH", data, 54 if wide else 42)
        loads = []
        for i in range(count):
            start = phoff + i * entsize
            kind, = struct.unpack_from("<I", data, start)
            if kind == 1:
                align, = struct.unpack_from("<Q" if wide else "<I", data, start + (48 if wide else 28))
                loads.append(align)
        if not loads or min(loads) < 16384:
            raise SystemExit("Insufficient PT_LOAD alignment in " + name)
        print(name, "minimum PT_LOAD alignment", min(loads))
PY
