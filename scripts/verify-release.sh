#!/bin/sh
# Exercise an extracted download using only its own runtime and a fresh cache.
set -eu
cd "$(dirname "$0")/.."
ZIP="${1:-dist/VARA-by-Ear-0.1.0-macos.1-macOS-arm64.zip}"
CHECK_DIR=$(mktemp -d /private/tmp/vara-release-check.XXXXXX)
ditto -x -k "$ZIP" "$CHECK_DIR"
APP="$CHECK_DIR/VARA by Ear.app"
codesign --verify --deep --strict "$APP"
cd "$CHECK_DIR"
env -u PYTHONPATH -u PYTHONHOME PATH=/usr/bin:/bin \
    "$APP/Contents/Resources/python/bin/python3.11" -B -u \
    "$APP/Contents/Resources/integrations/desktop/worker.py" \
    --cache "$CHECK_DIR/cache" --file "$APP/Contents/Resources/sample.flac" \
    > events.jsonl 2> decoder-stderr.txt
"$APP/Contents/Resources/python/bin/python3.11" -B -c '
import json, soundfile
rows=[json.loads(s) for s in open("events.jsonl")]
assert len([r for r in rows if r["kind"]=="broadcast"]) == 3
metrics=next(r for r in rows if r["kind"]=="metrics")
assert metrics["gap_samples"] == 0
assert metrics["processed_samples"] == soundfile.info("VARA by Ear.app/Contents/Resources/sample.flac").frames
assert not [r for r in rows if r["kind"]=="error"]
print("Relocated embedded runtime:", metrics["text"])
'
"$APP/Contents/MacOS/vara-by-ear" --inspect-events events.jsonl > interpreted.jsonl
"$APP/Contents/Resources/python/bin/python3.11" -B -c '
import json
rows=[json.loads(s) for s in open("interpreted.jsonl")]
assert len([r for r in rows if r["kind"]=="BEACON"]) == 3
print("Relocated Rust GUI binary: three readable VarAC beacons verified")
'
codesign --verify --deep --strict "$APP"
if [ -n "$(find "$APP/Contents/Resources" -name __pycache__ -o -name '*.pyc' -o -name '*.nbc' -o -name '*.nbi')" ]; then
    echo 'ERROR: runtime cache inside the release app' >&2
    exit 1
fi
echo "Verified extracted release; results retained at $CHECK_DIR"
