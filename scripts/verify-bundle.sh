#!/bin/sh
# Exercise the packaged decoder, then verify that its signed bundle stayed immutable.
set -eu
cd "$(dirname "$0")/.."
APP="${1:-dist/VARA by Ear.app}"
mkdir -p .tools
codesign --verify --deep --strict "$APP"
PYTHON="$APP/Contents/Resources/python/bin/python3.11"
[ -x "$PYTHON" ] || PYTHON=.venv/bin/python
"$PYTHON" -B -u "$APP/Contents/Resources/integrations/desktop/worker.py" \
    --cache "$PWD/.tools/bundle-verification-cache" --bw 500 \
    --file "$APP/Contents/Resources/sample.flac" > .tools/bundle-verification-events.jsonl
.venv/bin/python -B -c 'import json; events=[json.loads(line) for line in open(".tools/bundle-verification-events.jsonl")]; assert len([event for event in events if event["kind"] == "broadcast"]) == 3, "Expected three sample beacons"'
codesign --verify --deep --strict "$APP"
if [ -n "$(find "$APP/Contents/Resources" -name __pycache__ -o -name '*.pyc' -o -name '*.nbc' -o -name '*.nbi')" ]; then
    echo 'ERROR: runtime cache files appeared inside the signed application.' >&2
    exit 1
fi
echo 'Verified: three sample beacons decoded; signature valid after execution; no runtime caches inside the app.'
