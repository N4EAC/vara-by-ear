#!/usr/bin/env python3
"""Sign nested runtime binaries before signing the enclosing macOS application."""
from pathlib import Path
import subprocess
import sys

root, identity = Path(sys.argv[1]), sys.argv[2]
magic = {bytes.fromhex(h) for h in ("feedface", "cefaedfe", "feedfacf", "cffaedfe", "cafebabe", "bebafeca", "cafebabf", "bfbafeca")}
count = 0
for path in sorted(root.rglob("*")):
    if path.is_symlink() or not path.is_file():
        continue
    with path.open("rb") as f:
        is_macho = f.read(4) in magic
    if is_macho:
        subprocess.run(["codesign", "--force", "--sign", identity, str(path)], check=True, capture_output=True)
        count += 1
print(f"Signed {count} nested runtime binaries")
