#!/usr/bin/env python3
"""Retain Cargo package license declarations and source-distributed notices."""
import json
from pathlib import Path
import shutil
import subprocess
import sys

destination = Path(sys.argv[1])
destination.mkdir(parents=True, exist_ok=True)
metadata = json.loads(subprocess.check_output(["cargo", "metadata", "--locked", "--offline", "--format-version", "1", "--filter-platform", "aarch64-apple-darwin"]))
inventory = []
for package in sorted(metadata["packages"], key=lambda p: (p["name"], p["version"])):
    source = Path(package["manifest_path"]).parent
    target = destination / f'{package["name"]}-{package["version"]}'
    notices = []
    for path in sorted(source.iterdir()):
        if path.is_file() and path.name.upper().startswith(("LICENSE", "COPYING", "NOTICE", "UNLICENSE", "COPYRIGHT")):
            target.mkdir(exist_ok=True)
            shutil.copy2(path, target / path.name)
            notices.append(path.name)
        elif path.is_dir() and path.name.lower() in ("licenses", "license"):
            shutil.copytree(path, target / path.name, dirs_exist_ok=True)
            notices.append(path.name + "/")
    fallback = Path("native/third-party-licenses") / target.name
    if fallback.is_dir():
        shutil.copytree(fallback, target, dirs_exist_ok=True)
        notices.extend(path.name for path in fallback.iterdir() if path.is_file())
    if (source / "fonts").is_dir():
        for path in (source / "fonts").glob("*.txt"):
            (target / "fonts").mkdir(parents=True, exist_ok=True)
            shutil.copy2(path, target / "fonts" / path.name)
            notices.append("fonts/" + path.name)
    inventory.append(dict(name=package["name"], version=package["version"], license=package["license"], repository=package["repository"], notices=notices))
(destination / "inventory.json").write_text(json.dumps(inventory, indent=2) + "\n")
print(f"Collected license declarations and available notices for {len(inventory)} Cargo packages")
