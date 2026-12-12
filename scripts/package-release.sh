#!/bin/sh
# Self-contained Apple Silicon release; no global Python or Homebrew dependency.
set -eu
cd "$(dirname "$0")/.."
[ "$(uname -m)" = arm64 ] || { echo 'Build this release on Apple Silicon.' >&2; exit 1; }
VERSION=0.1.2-macos.1
ARCHIVE=cpython-3.11.18+20261201-aarch64-apple-darwin-install_only_stripped.tar.gz
SHA256=8397e5fe7591681a0634ecaf77667dd0ed318929ffbe7c913551f4983d16c9e2
RUNTIME="$PWD/.tools/release-runtime"
mkdir -p "$RUNTIME" dist/release
if [ ! -f "$RUNTIME/$ARCHIVE" ]; then
    curl -fL "https://github.com/astral-sh/python-build-standalone/releases/download/20261201/$ARCHIVE" -o "$RUNTIME/$ARCHIVE"
fi
echo "$SHA256  $RUNTIME/$ARCHIVE" | shasum -a 256 -c -
if [ ! -x "$RUNTIME/python/bin/python3.11" ]; then
    tar -xzf "$RUNTIME/$ARCHIVE" -C "$RUNTIME"
fi
"$RUNTIME/python/bin/python3.11" -B -m pip install --only-binary=:all: -r requirements-lock.txt
BUNDLED_PYTHON_DIR="$RUNTIME/python" APP_OUTPUT='dist/release/VARA by Ear.app' scripts/build.sh
scripts/verify-bundle.sh 'dist/release/VARA by Ear.app'
ZIP="VARA-by-Ear-$VERSION-macOS-arm64.zip"
ditto -c -k --sequesterRsrc --keepParent 'dist/release/VARA by Ear.app' "dist/$ZIP"
(cd dist && shasum -a 256 "$ZIP" > SHA256SUMS.txt)
echo "Release archive: dist/$ZIP"
