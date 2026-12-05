#!/usr/bin/env python3
"""Receive-only desktop bridge. Float32 audio packets in; structured JSONL out.

Packets: little-endian uint64 sample offset, uint32 byte count, mono float32 data.
The sample offset preserves reception times when the capture queue overruns.
"""
import argparse
from collections import deque
import contextlib
import json
import os
from pathlib import Path
import struct
import sys
import threading
import time
import re

# A signed .app must remain immutable after launch. Python bytecode in Resources
# would invalidate its resource seal and, consequently, saved macOS consent.
sys.dont_write_bytecode = True

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))
OUTPUT = sys.stdout
OUTPUT_LOCK = threading.Lock()


def emit(kind, timestamp=None, **fields):
    with OUTPUT_LOCK:
        OUTPUT.write(json.dumps(dict(kind=kind, timestamp=time.time() if timestamp is None else timestamp, **fields), ensure_ascii=False) + "\n")
        OUTPUT.flush()


class Assembly:
    """Keep raw frames across LiveDecoder windows; reuse its checked reassembly.

    Snapshots are internal only. The GUI receives just newly assembled bytes.
    Direction is deliberately unknown unless a VarAC message identifies it.
    """
    def __init__(self, decoder, began):
        self.decoder, self.began = decoder, began
        self.history, self.pending, self.streams, self.broadcasts = [], [], {}, set()
        self.generation = 0

    def on_frame(self, when, kind, key, text):
        self.pending.append((when, kind, key, text))
        reception = re.search(r"(?:pilots|tones)?\s*(\d+)/(\d+)", text)
        sync = re.search(r"sync\s+([0-9.]+)", text)
        offset = re.search(r"offset\s+([+-]?[0-9.]+)\s*Hz", text)
        emit("frame_info", self.began + when, telemetry=dict(
            audio_time_s=when, frame_kind=kind,
            bandwidth=key[0] if kind in ("data", "callsign") else None,
            level=key[1] if kind in ("data", "callsign") else None,
            duration=key[2] if kind in ("data", "callsign") else self.decoder.control_span(text) if kind == "control" else 0.3,
            quality=int(reception[1]) / int(reception[2]) if reception and int(reception[2]) else float(sync[1]) if sync else None,
            quality_label=f"{reception[1]}/{reception[2]} tones" if reception else "sync" if sync else "",
            offset_hz=float(offset[1]) if offset else None,
            crc_ok="checksum valid" in text, text=text,
            raw=key[3].hex() if kind == "data" and len(key) >= 4 else text))

    def clear(self, reason):
        for stream_id in self.streams:
            emit("reset", stream_id=stream_id, text=reason)
        self.history.clear()
        self.streams.clear()
        self.broadcasts.clear()
        self.generation += 1

    def publish(self):
        if not self.pending:
            return
        self.history.extend(self.pending)
        self.history.sort(key=lambda e: e[0])
        # A hard memory limit for continuous monitoring. Never silently splice streams.
        if len(self.history) > 10000:
            pending = self.pending[:]
            self.clear("Assembly history limit reached; starting a new stream")
            self.history.extend(pending)
            emit("warning", text="Assembly history limit reached; incomplete messages were reset")

        def broadcast(when, got):
            source, target, via, text = got
            mark = (round(when, 3), source, target, text)
            if mark in self.broadcasts:
                return
            self.broadcasts.add(mark)
            emit("broadcast", self.began + when, **{"from": source or "", "to": target or "", "text": text,
                 "raw": json.dumps({"from": source, "to": target, "via": via, "text": text}, ensure_ascii=False)})

        annotated = self.decoder.read_broadcasts(self.history, on_broadcast=broadcast)
        runs, _ = self.decoder.transmissions(annotated)
        for run in runs:
            stream_id = f"{self.generation}:{run['start']:.3f}"
            data = bytes(run["data"])
            old = self.streams.get(stream_id, b"")
            if not data.startswith(old):
                emit("reset", stream_id=stream_id, text="Reassembly changed after late frames; attribution remains uncertain")
                old = b""
                # A replacement stream must get a new identity for logging.
                self.clear("Late-frame reassembly changed")
                break
            if len(data) > len(old):
                emit("stream", self.began + self.pending[-1][0], stream_id=stream_id,
                     payload_hex=data[len(old):].hex(), text="Sender unknown unless identified in message")
            self.streams[stream_id] = data
        # Past runs cannot grow once a later run began; let the UI flush partial messages.
        if runs:
            newest = f"{self.generation}:{runs[-1]['start']:.3f}"
            for stream_id in list(self.streams):
                if stream_id != newest:
                    emit("reset", stream_id=stream_id, text="Transmission ended before a complete message arrived")
                    # Keep the snapshot to avoid re-emitting old complete messages.
        for when, kind, key, text in self.pending:
            raw = key[3].hex() if kind == "data" and len(key) >= 4 else text
            emit(kind, self.began + when, text=text, raw=raw)
        self.pending.clear()

    def finish(self):
        self.publish()
        self.clear("Reception stopped")


def read_exact(source, size):
    chunks = bytearray()
    while len(chunks) < size:
        more = source.read(size - len(chunks))
        if not more:
            return bytes(chunks)
        chunks.extend(more)
    return bytes(chunks)


class AudioPacketReader:
    """Drain capture independently of expensive DSP, with a bounded sample budget.

    Native callbacks are often only a few milliseconds long. Coalesce contiguous
    packets into half-second blocks to avoid repeatedly copying LiveDecoder's
    entire pending window for every callback. Offsets and genuine gaps survive.
    """
    def __init__(self, source, rate, buffer_seconds=120.0, batch_seconds=0.5, on_audio=None):
        self.source, self.rate = source, rate
        self.limit = max(1, int(rate * buffer_seconds))
        self.batch_samples = max(1, int(rate * batch_seconds))
        self.condition = threading.Condition()
        self.packets = deque()
        self.buffered_samples = self.peak_samples = self.received_samples = 0
        self.error, self.done = None, False
        self.on_audio = on_audio
        self.batch, self.batch_origin = bytearray(), 0
        self.plot_batch, self.plot_origin = bytearray(), 0
        self.started_at = time.time()
        self.thread = threading.Thread(target=self._run, name="rx-audio-reader", daemon=True)
        self.thread.start()

    def _enqueue(self, offset, raw):
        count = len(raw) // 4
        with self.condition:
            if self.source is None:
                self.condition.wait_for(lambda: self.buffered_samples + count <= self.limit)
            if self.buffered_samples + count > self.limit:
                raise BufferError(f"Decoder cannot keep up: RX buffer exceeded {self.limit / self.rate:.0f} seconds; reception stopped")
            self.packets.append((offset, bytes(raw)))
            self.buffered_samples += count
            self.peak_samples = max(self.peak_samples, self.buffered_samples)
            self.condition.notify()

    def _run(self):
        try:
            self._read()
        except Exception as error:
            with self.condition:
                self.error = error
        finally:
            with self.condition:
                self.done = True
                self.condition.notify_all()

    def _receive(self, offset, raw):
        with self.condition:
            self.received_samples += len(raw) // 4
        # Plots receive 20 ms chunks before the decoder's half-second coalescing.
        # This callback only submits to the disposable analysis queue.
        if self.on_audio is not None:
            if self.plot_batch and offset != self.plot_origin + len(self.plot_batch) // 4:
                self._flush_plot()
            if not self.plot_batch:
                self.plot_origin = offset
            self.plot_batch.extend(raw)
            if len(self.plot_batch) // 4 >= max(1, self.rate // 50):
                self._flush_plot()
        if self.batch and offset != self.batch_origin + len(self.batch) // 4:
            self._enqueue(self.batch_origin, self.batch)
            self.batch.clear()
        if not self.batch:
            self.batch_origin = offset
        self.batch.extend(raw)
        if len(self.batch) // 4 >= self.batch_samples:
            self._enqueue(self.batch_origin, self.batch)
            self.batch.clear()

    def _flush_plot(self):
        if self.plot_batch and self.on_audio is not None:
            self.on_audio(self.plot_origin, bytes(self.plot_batch))
        self.plot_batch.clear()

    def _flush(self):
        self._flush_plot()
        if self.batch:
            self._enqueue(self.batch_origin, self.batch)
            self.batch.clear()

    def _read(self):
        while True:
            head = read_exact(self.source, 12)
            if not head:
                break
            if len(head) != 12:
                raise ValueError("Truncated audio packet header")
            offset, size = struct.unpack("<QI", head)
            if size == 0 or size > self.rate * 4 * 10 or size % 4:
                raise ValueError("Invalid audio packet size")
            raw = read_exact(self.source, size)
            if len(raw) != size:
                raise ValueError("Truncated audio packet")
            self._receive(offset, raw)
        self._flush()

    def __iter__(self):
        while True:
            with self.condition:
                self.condition.wait_for(lambda: self.packets or self.done)
                if self.error is not None:
                    raise self.error
                if not self.packets:
                    return
                offset, raw = self.packets.popleft()
                self.buffered_samples -= len(raw) // 4
                self.condition.notify_all()
            yield offset, raw

    def stats(self):
        with self.condition:
            return dict(captured_samples=self.received_samples,
                        buffer_seconds=self.buffered_samples / self.rate,
                        max_buffered_seconds=self.peak_samples / self.rate)


class RecordingReader(AudioPacketReader):
    def __init__(self, recording, realtime, on_audio):
        self.recording, self.realtime = recording, realtime
        super().__init__(None, recording.samplerate, on_audio=on_audio)

    def _read(self):
        offset = 0
        with self.recording:
            for block in self.recording.blocks(blocksize=max(1, self.rate // 50), dtype="float32", always_2d=True):
                if self.realtime:
                    delay = self.started_at + offset / self.rate - time.time()
                    if delay > 0:
                        time.sleep(delay)
                raw = block[:, 0].astype("<f4").tobytes()
                self._receive(offset, raw)
                offset += len(block)
            self._flush()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--rate", type=int, default=48000)
    parser.add_argument("--bw", default="500,2300,2750")
    parser.add_argument("--window", type=float, default=24)
    parser.add_argument("--seeds", default="")
    parser.add_argument("--cache", required=True)
    parser.add_argument("--file", default="")
    parser.add_argument("--buffer-seconds", type=float, default=120.0)
    parser.add_argument("--realtime", action="store_true", help="Replay recordings at their original audio rate")
    parser.add_argument("--relearn-seeds", action="store_true")
    args = parser.parse_args()
    if args.rate <= 0 or args.buffer_seconds <= 0:
        parser.error("Audio rate and buffer duration must be positive")
    # Start draining stdin before NumPy imports, dictionary learning, or seed search.
    reader = None if args.file else AudioPacketReader(sys.stdin.buffer, args.rate, args.buffer_seconds)
    # Numba's native-code cache is independent of Python's bytecode setting.
    # Set this before importing the decoder, including when run without the GUI.
    os.environ.setdefault("NUMBA_CACHE_DIR", str(Path(args.cache).resolve() / "numba"))
    import numpy as np
    import soundfile
    import vara_turbo_decode as decoder
    from types import SimpleNamespace
    sys.path.insert(0, str(Path(__file__).resolve().parent))
    from live_signals import SignalAnalyzer
    recording = soundfile.SoundFile(args.file) if args.file else None
    rate = recording.samplerate if recording else args.rate
    visuals = SignalAnalyzer(rate, emit)
    if reader:
        reader.on_audio = visuals.submit
    decoder.ON_STEP = lambda done, total, label: emit("decode_stage", telemetry=dict(done=done, total=total, label=label))
    def seed_scores(hits, level):
        emit("seed_scores", telemetry=dict(level=level, histogram=np.bincount(hits, minlength=25).tolist(),
             profile=np.max(hits.reshape(256, -1), axis=1).tolist(), best=int(hits.max()),
             candidates=int(np.count_nonzero(hits == hits.max()))))
    decoder.ON_SEED_SCORES = seed_scores
    cache = Path(args.cache)
    cache.mkdir(parents=True, exist_ok=True)
    dictionary = cache / "phrases.bin"
    if not dictionary.exists():
        emit("status", text="Learning compressed-text dictionary from bundled lessons (first run)")
        import learn_phrases
        with contextlib.redirect_stdout(sys.stderr):
            learn_phrases.build([str(ROOT / "lessons.flac")], str(dictionary), lambda *_: None)
    decoder.DICTIONARY = decoder.load_dictionary(str(dictionary))
    seed_file = cache / "seeds.txt"
    seeds = None
    if args.seeds:
        seeds = tuple(int(s, 16) for s in args.seeds.split(","))
        if len(seeds) != 2:
            raise ValueError("Seeds must be TABLE,WHITENING in hexadecimal")
    elif seed_file.exists() and not args.relearn_seeds:
        try:
            seeds = tuple(int(s, 16) for s in seed_file.read_text().strip().split(","))
            if len(seeds) != 2:
                seeds = None
        except ValueError:
            pass
    options = SimpleNamespace(bw=args.bw, levels=",".join(map(str, range(1, 18))), receiver="loop", control=True, window=args.window, show=True)
    emit("seed_status", telemetry=dict(state="cached" if seeds else "learning", table=f"{seeds[0]:06x}" if seeds else "", whitening=f"{seeds[1]:06x}" if seeds else ""))
    if recording:
        reader = RecordingReader(recording, args.realtime, visuals.submit)
    began = reader.started_at if reader else time.time()
    assembly = Assembly(decoder, began)
    engine = decoder.LiveDecoder(options, rate, seeds, on_frame=assembly.on_frame)
    emit("status", text="Decoding recording" if recording else "Listening — receive only")
    if seeds is None:
        emit("status", text="Waiting for tone-shift frames to learn decoder seeds")

    processed_samples, gap_samples, decode_seconds, last_buffer_update = 0, 0, 0.0, 0.0

    def feed(samples):
        nonlocal processed_samples, decode_seconds, last_buffer_update
        started = time.perf_counter()
        with contextlib.redirect_stdout(sys.stderr):
            events = engine.feed(samples)
        for when, kind, text in events:
            if kind in ("seeds", "behind"):
                emit(kind, began + when, text=text)
                if kind == "seeds":
                    emit("seed_status", telemetry=dict(state="learned", table=f"{engine.seeds[0]:06x}", whitening=f"{engine.seeds[1]:06x}"))
                    seed_file.write_text(",".join(f"{s:06x}" for s in engine.seeds))
        assembly.publish()
        processed_samples += len(samples)
        decode_seconds += time.perf_counter() - started
        if reader and time.monotonic() - last_buffer_update >= 1.0:
            last_buffer_update = time.monotonic()
            emit("buffer", **reader.stats(), decode_ratio=decode_seconds / max(processed_samples / rate, 0.001))

    if reader:
        expected = 0
        for offset, raw in reader:
            if offset > expected:
                gap_samples += offset - expected
                assembly.clear("Audio capture gap")
                emit("warning", text=f"Audio capture gap: {(offset - expected) / rate:.3f} seconds; incomplete messages reset")
                remaining = offset - expected
                while remaining:
                    count = min(remaining, rate)
                    feed(np.zeros(count, np.float32))
                    remaining -= count
            feed(np.frombuffer(raw, "<f4"))
            expected = offset + len(raw) // 4
    started = time.perf_counter()
    with contextlib.redirect_stdout(sys.stderr):
        engine.finish()
    assembly.finish()
    visuals.finish()
    decode_seconds += time.perf_counter() - started
    emit("metrics", text=f"Processed {processed_samples / rate:.1f} s of audio in {decode_seconds:.1f} s; missing capture samples: {gap_samples}",
         processed_samples=processed_samples, gap_samples=gap_samples, decode_seconds=decode_seconds,
         audio_seconds=processed_samples / rate, **(reader.stats() if reader else dict(captured_samples=processed_samples)))
    emit("status", text="Reception finished")


if __name__ == "__main__":
    try:
        main()
    except Exception as error:
        emit("error", text=f"Decoder stopped: {type(error).__name__}: {error}")
        raise
