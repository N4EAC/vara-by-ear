#!/bin/sh
# Exercise an extracted download using only its own runtime and a fresh cache.
set -eu
cd "$(dirname "$0")/.."
ZIP="${1:-dist/VARA-by-Ear-0.1.1-macos.1-macOS-arm64.zip}"
CHECK_DIR=$(mktemp -d /private/tmp/vara-release-check.XXXXXX)
ditto -x -k "$ZIP" "$CHECK_DIR"
APP="$CHECK_DIR/VARA by Ear.app"
codesign --verify --deep --strict "$APP"
cd "$CHECK_DIR"
"$APP/Contents/Resources/python/bin/python3.11" -B - "$APP" <<'PY'
from pathlib import Path
import re, subprocess, sys
count = 0
for path in Path(sys.argv[1]).rglob("*"):
    if path.is_symlink() or not path.is_file():
        continue
    with path.open("rb") as f:
        magic = f.read(4)
    if magic != bytes.fromhex("cffaedfe"):
        continue
    build = subprocess.check_output(["xcrun", "vtool", "-show-build", str(path)], text=True)
    version = re.search(r"minos\s+([0-9.]+)", build) or re.search(r"version\s+([0-9.]+)", build)
    assert version and tuple(map(int, version[1].split(".")[:2])) <= (14, 2), str(path)
    dependencies = subprocess.check_output(["otool", "-L", str(path)], text=True)
    identity = subprocess.check_output(["otool", "-D", str(path)], text=True).splitlines()[1:]
    external = [line.strip() for line in dependencies.splitlines()[1:]
                if line.strip().startswith("/") and not line.strip().startswith(("/usr/lib/", "/System/"))
                and line.strip().split(" (")[0] not in identity]
    assert not external, (str(path), external)
    count += 1
assert count >= 3
print(f"Verified {count} native arm64 binaries: macOS 14.2 or earlier deployment targets; system-only absolute load dependencies")
PY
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
