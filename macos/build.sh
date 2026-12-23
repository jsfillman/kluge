#!/bin/bash
# Build target/Kluge.app. See docs/spec/desktop.md "The bundle".
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "${HERE}/.." && pwd)"
APP="${ROOT}/target/Kluge.app"
BIN="${APP}/Contents/MacOS"

cargo build --release --manifest-path "${ROOT}/Cargo.toml" -p kluge-cli

# The load window is drawn with ST-UI, a private checkout beside this
# repository. Without it the bundle is built with no window.
DESK="${HERE}/kluge-desk"
STUI="${ROOT}/../simian-terminal/st-ui/crates/st-ui"
WINDOW=""
if [ -d "${STUI}" ]; then
  cargo build --release --manifest-path "${DESK}/Cargo.toml"
  WINDOW="${DESK}/target/release/kluge-desk"
else
  echo "ST-UI is not at ${STUI}. The bundle will have no load window. See docs/spec/desktop.md \"ST-UI\"." >&2
fi

rm -rf "${ROOT}/target/Kluge.app"
mkdir -p "${BIN}" "${APP}/Contents/Resources"

swiftc -O -o "${BIN}/KlugeMenu" "${HERE}/KlugeMenu/main.swift"
cp "${ROOT}/target/release/kluge" "${BIN}/kluge"
if [ -n "${WINDOW}" ]; then
  cp "${WINDOW}" "${BIN}/kluge-desk"
fi

# The existing logo, as the bundle's icon. A logo that sips cannot
# convert leaves the bundle without one.
ICON=""
if sips -z 512 512 -s format icns "${ROOT}/assets/kluge-logo.png" \
  --out "${APP}/Contents/Resources/Kluge.icns" >/dev/null 2>&1; then
  ICON="<key>CFBundleIconFile</key><string>Kluge</string>"
fi

cat > "${APP}/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Kluge</string>
  <key>CFBundleIdentifier</key><string>dev.kluge.app</string>
  <key>CFBundleExecutable</key><string>KlugeMenu</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>0.1.0</string>
  <key>CFBundleVersion</key><string>1</string>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
  <key>LSUIElement</key><true/>
  <key>NSHighResolutionCapable</key><true/>
  ${ICON}
</dict>
</plist>
PLIST

# Ad-hoc. Not notarized. The helpers are signed first: signing the
# bundle signs its main executable and wants everything beside it sealed.
for binary in "${BIN}"/*; do
  [ "$(basename "${binary}")" = KlugeMenu ] && continue
  codesign --force --sign - "${binary}"
done
codesign --force --sign - "${APP}"

echo "built ${APP}"
