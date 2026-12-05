#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
PYTHON=${PYTHON:-python3.11}
"$PYTHON" -m venv .venv
.venv/bin/python -m pip install -r requirements-lock.txt
echo 'Python decoder ready. Install Rust if needed, then run scripts/build.sh.'
