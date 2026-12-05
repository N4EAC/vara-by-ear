#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
if [ -x .tools/cargo/bin/cargo ]; then
    export CARGO_HOME="$PWD/.tools/cargo"
    export RUSTUP_HOME="$PWD/.tools/rustup"
    export PATH="$CARGO_HOME/bin:$PATH"
fi
mkdir -p .tools/swift-cache dist
if [ ! -f native/libVaraAudio.dylib ] || [ native/ProcessAudio.swift -nt native/libVaraAudio.dylib ] || [ scripts/build.sh -nt native/libVaraAudio.dylib ]; then
    xcrun swiftc -swift-version 5 -target "$(uname -m)-apple-macos14.2" -O -emit-library -module-cache-path "$PWD/.tools/swift-cache" native/ProcessAudio.swift -o native/libVaraAudio.dylib
fi
xcrun swiftc -O -module-cache-path "$PWD/.tools/swift-cache" native/MakeIcon.swift -o .tools/make-icon
.tools/make-icon .tools/AppIcon.iconset
iconutil -c icns .tools/AppIcon.iconset -o .tools/AppIcon.icns
cp .tools/AppIcon.iconset/icon_256x256@2x.png native/AppIcon.png
MACOSX_DEPLOYMENT_TARGET=14.2 cargo build --release
APP="${APP_OUTPUT:-dist/VARA by Ear.app}"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Frameworks" "$APP/Contents/Resources/integrations/desktop"
# Earlier builds allowed Python to modify sealed resources. Never sign those caches.
rm -rf "$APP/Contents/Resources/__pycache__" "$APP/Contents/Resources/integrations/desktop/__pycache__"
cp target/release/vara-by-ear "$APP/Contents/MacOS/vara-by-ear"
cp native/libVaraAudio.dylib "$APP/Contents/Frameworks/"
# Remove the obsolete generated ScreenCaptureKit helper from earlier local builds.
rm -f "$APP/Contents/Resources/native/audio-capture"
cp vara_turbo_decode.py learn_phrases.py lessons.flac sample.flac LICENSE "$APP/Contents/Resources/"
cp integrations/desktop/worker.py "$APP/Contents/Resources/integrations/desktop/"
cp integrations/desktop/live_signals.py "$APP/Contents/Resources/integrations/desktop/"
if [ -n "${BUNDLED_PYTHON_DIR:-}" ]; then
    rm -rf "$APP/Contents/Resources/python"
    ditto "$BUNDLED_PYTHON_DIR" "$APP/Contents/Resources/python"
    rm -f "$APP/Contents/Resources/python-path.txt"
    find "$APP/Contents/Resources/python" -type d -name __pycache__ -prune -exec rm -rf {} +
else
    echo "$PWD/.venv/bin/python" > "$APP/Contents/Resources/python-path.txt"
fi
cp THIRD_PARTY_NOTICES.md "$APP/Contents/Resources/"
if [ -n "${BUNDLED_PYTHON_DIR:-}" ]; then
    .venv/bin/python -B scripts/collect-licenses.py "$APP/Contents/Resources/licenses/rust"
fi
cp native/Info.plist "$APP/Contents/Info.plist"
cp .tools/AppIcon.icns "$APP/Contents/Resources/AppIcon.icns"
SIGNING_IDENTITY=${CODE_SIGN_IDENTITY:--}
if [ -n "${BUNDLED_PYTHON_DIR:-}" ]; then
    # Sign every nested Mach-O before sealing the app, including Python extensions.
    .venv/bin/python -B scripts/sign-runtime.py "$APP/Contents/Resources/python" "$SIGNING_IDENTITY"
fi
codesign --force --sign "$SIGNING_IDENTITY" "$APP/Contents/Frameworks/libVaraAudio.dylib"
codesign --force --sign "$SIGNING_IDENTITY" "$APP"
if [ "$SIGNING_IDENTITY" = - ]; then
    echo 'Local ad-hoc build: new builds may require renewed audio permission. Set CODE_SIGN_IDENTITY to an Apple signing identity to retain approval across updates.'
fi
echo "Built $APP"
