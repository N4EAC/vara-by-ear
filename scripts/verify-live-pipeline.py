#!/usr/bin/env python3
"""Replay native-size audio packets in real time through the actual all-bandwidth worker."""
import argparse
from fractions import Fraction
import json
import os
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import threading
import time

import numpy as np
import soundfile
from scipy.signal import resample_poly

ROOT = Path(__file__).resolve().parents[1]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--seconds", type=float, default=72)
    parser.add_argument("--worker", type=Path, default=ROOT / "integrations/desktop/worker.py")
    parser.add_argument("--cold-seeds", action="store_true", help="Also exercise startup seed learning while capture continues")
    args = parser.parse_args()
    audio, source_rate = soundfile.read(ROOT / "sample.flac", dtype="float32", always_2d=True)
    rate = 48000
    ratio = Fraction(rate, source_rate)
    audio = resample_poly(audio[:, 0], ratio.numerator, ratio.denominator).astype("<f4")
    total = int(args.seconds * rate)
    waveform = np.resize(audio, total).tobytes()
    events = []
    output_dir = ROOT / ".tools"
    output_dir.mkdir(exist_ok=True)
    cache = output_dir / "bundle-verification-cache"
    if args.cold_seeds:
        cache = output_dir / "live-cold-cache"
        cache.mkdir(exist_ok=True)
        (cache / "seeds.txt").unlink(missing_ok=True)
        shutil.copyfile(output_dir / "bundle-verification-cache/phrases.bin", cache / "phrases.bin")
    with (output_dir / "live-pipeline.stderr").open("w") as diagnostics:
        process = subprocess.Popen([sys.executable, "-B", "-u", str(args.worker), "--rate", str(rate),
                                    "--bw", "500,2300,2750", "--cache", str(cache)],
                                   stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=diagnostics,
                                   env={**os.environ, "PYTHONDONTWRITEBYTECODE": "1", "NUMBA_CACHE_DIR": str(output_dir / "bundle-verification-cache/numba")})
        def collect():
            with (output_dir / "live-pipeline-events.jsonl").open("w") as recorded:
                for line in process.stdout:
                    recorded.write(line.decode("utf-8"))
                    events.append(json.loads(line))
        reader = threading.Thread(target=collect, daemon=True)
        reader.start()
        began, max_write = time.monotonic(), 0.0
        # 128 samples is intentionally smaller than many native hardware callbacks.
        for offset in range(0, total, 128):
            delay = began + offset / rate - time.monotonic()
            if delay > 0:
                time.sleep(delay)
            raw = waveform[offset * 4:min(total, offset + 128) * 4]
            started = time.monotonic()
            process.stdin.write(struct.pack("<QI", offset, len(raw)) + raw)
            process.stdin.flush()
            max_write = max(max_write, time.monotonic() - started)
            if offset and offset % (rate * 12) == 0:
                print(f"Fed {offset / rate:.0f}s of live audio; longest capture write {max_write:.3f}s", flush=True)
        process.stdin.close()
        assert process.wait(timeout=120) == 0, "Decoder process failed; inspect .tools/live-pipeline.stderr"
        reader.join(timeout=5)
    metrics = next(event for event in reversed(events) if event["kind"] == "metrics")
    assert metrics["captured_samples"] == metrics["processed_samples"] == total, metrics
    assert metrics["gap_samples"] == 0, metrics
    assert not any(event["kind"] == "error" or "Audio capture gap" in event.get("text", "") for event in events)
    assert max_write < 0.5, f"Capture was blocked behind decoding for {max_write:.3f}s"
    if not args.cold_seeds:
        assert metrics["decode_seconds"] < args.seconds, "Decoder cannot sustain real-time operation"
    print(json.dumps(dict(audio_seconds=args.seconds, samples=total, gap_samples=0,
                          longest_capture_write_s=round(max_write, 4),
                          max_buffered_seconds=metrics["max_buffered_seconds"],
                          decode_seconds=round(metrics["decode_seconds"], 2),
                          broadcasts=sum(e["kind"] == "broadcast" for e in events)), indent=2))


if __name__ == "__main__":
    main()
