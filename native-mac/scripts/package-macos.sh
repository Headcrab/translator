#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
: "${PROFILE:=release}"
target="${1:-$(rustc -vV | sed -n 's/^host: //p')}"
case "$target" in aarch64-apple-darwin|x86_64-apple-darwin) ;; *) echo "Specify a Rust Apple Darwin target on a Mac (or set up a licensed macOS SDK and cross linker)." >&2; exit 2;; esac
target_dir="${CARGO_TARGET_DIR:-target}"
if [[ "${SKIP_BUILD:-0}" != 1 ]]; then cargo build --locked --profile "$PROFILE" --target "$target"; fi
out="dist/macos-$target"
bundle="$out/Translator Rust.app"
install -d "$bundle/Contents/MacOS" "$bundle/Contents/Resources"
install -m 755 "$target_dir/$target/$PROFILE/translator-rs" "$bundle/Contents/MacOS/translator-rs"
install -m 644 assets/icon.icns "$bundle/Contents/Resources/Translator.icns"
cat > "$bundle/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
<key>CFBundleExecutable</key><string>translator-rs</string>
<key>CFBundleIdentifier</key><string>org.headcrab.translator.rust</string>
<key>CFBundleName</key><string>Translator Rust</string>
<key>CFBundleDevelopmentRegion</key><string>ru</string>
<key>CFBundleDisplayName</key><string>Translator Rust</string>
<key>CFBundleShortVersionString</key><string>0.2.0</string>
<key>CFBundleVersion</key><string>2</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleIconFile</key><string>Translator.icns</string>
<key>NSHighResolutionCapable</key><true/>
<key>LSMinimumSystemVersion</key><string>11.0</string>
</dict></plist>
PLIST
if [[ "$(uname -s)" == Darwin ]]; then
  codesign --force --sign - "$bundle"
  codesign --verify --strict "$bundle"
fi
printf '%s\n' "$bundle"
