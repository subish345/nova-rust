#!/usr/bin/env bash
# Run from the unzipped source on an Intel or Apple Silicon Mac.
set -euo pipefail
cd "$(dirname "$0")"
[[ "$(uname -s)" == Darwin ]] || { echo "Run this on macOS with Xcode command line tools, Rust and Node.js 24."; exit 1; }
if [[ "${1:-}" != "--package-only" ]]; then
    npm --prefix apps/ui ci
    npm --prefix apps/ui run build
    cargo build --locked --release -p nova-desktop -p nova-party-server
fi
binaries="${CARGO_TARGET_DIR:-target}/release"
out="$(mktemp -d "$PWD/Nova-macOS-XXXXXX")"
app="$out/Nova.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$binaries/nova" "$app/Contents/MacOS/Nova"
cp "$binaries/nova-party-server" "$out/Nova-Server"
cp -R docs/licenses LICENSE THIRD-PARTY.md "$out/"
cat > "$app/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
 <key>CFBundleIdentifier</key><string>io.nova.music</string>
 <key>CFBundleName</key><string>Nova</string>
 <key>CFBundleDisplayName</key><string>Nova</string>
 <key>CFBundleExecutable</key><string>Nova</string>
 <key>CFBundlePackageType</key><string>APPL</string>
 <key>CFBundleShortVersionString</key><string>0.3.1</string>
 <key>CFBundleVersion</key><string>4</string>
 <key>CFBundleIconFile</key><string>Nova.icns</string>
 <key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
icons="$(mktemp -d)/Nova.iconset"
mkdir -p "$icons"
for size in 16 32 128 256 512; do
    sips -z "$size" "$size" apps/desktop/icons/icon.png --out "$icons/icon_${size}x${size}.png" >/dev/null
    sips -z "$((size*2))" "$((size*2))" apps/desktop/icons/icon.png --out "$icons/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$icons" -o "$app/Contents/Resources/Nova.icns"
rm -r "$icons"
plutil -lint "$app/Contents/Info.plist"
codesign --force --sign - "$app"
codesign --verify --strict "$app"
ditto -c -k --sequesterRsrc --keepParent "$out" "$out.zip"
echo "Built $app and $out.zip"
