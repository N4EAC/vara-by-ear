"""Bounded, disposable visualization work; capture and decoding never wait for plots."""
import math
import queue
import threading

import numpy as np


class SignalAnalyzer:
    def __init__(self, rate, publish):
        self.rate, self.publish = rate, publish
        self.size = min(32768, max(1024, 1 << math.ceil(math.log2(rate / 12))))
        self.hop = max(1, rate // 25)
        self.window = np.hanning(self.size).astype(np.float32)
        self.frequencies = np.fft.rfftfreq(self.size, 1 / rate)
        self.max_hz = min(3200.0, rate / 2)
        self.columns = np.linspace(0, self.max_hz, 320)
        self.queue = queue.Queue(maxsize=16)
        self.thread = threading.Thread(target=self._run, name="rx-signal-visualization", daemon=True)
        self.thread.start()

    def submit(self, offset, raw):
        try:
            self.queue.put_nowait((offset, raw))
        except queue.Full:
            # Only old plot samples are disposable. The decoder has its own queue.
            try:
                self.queue.get_nowait()
            except queue.Empty:
                pass
            try:
                self.queue.put_nowait((offset, raw))
            except queue.Full:
                pass

    def analyze(self, samples, end_sample, discontinuity=False):
        values = np.asarray(samples, np.float32)
        spectrum = np.abs(np.fft.rfft(values * self.window)) * (2 / self.window.sum())
        spectrum[0] *= 0.5
        db = 20 * np.log10(np.maximum(spectrum, 1e-7))
        visible = (self.frequencies >= 100) & (self.frequencies <= self.max_hz)
        indexes = np.flatnonzero(visible)
        strongest = indexes[np.argmax(db[visible])]
        peak = float(db[strongest])
        tone = float(self.frequencies[strongest]) if peak > -85 and peak > np.median(db[visible]) + 8 else None
        return dict(audio_time_s=end_sample / self.rate, max_hz=self.max_hz,
                    bins_db=np.interp(self.columns, self.frequencies, db).round(1).tolist(),
                    tone_hz=tone, peak_dbfs=round(peak, 1),
                    rms_dbfs=round(float(20 * np.log10(max(float(np.sqrt(np.mean(values ** 2))), 1e-7))), 1),
                    level=float(np.max(np.abs(values))), discontinuity=discontinuity)

    def _run(self):
        pending = np.empty(0, np.float32)
        origin, expected = 0, None
        while True:
            packet = self.queue.get()
            if packet is None:
                return
            offset, raw = packet
            discontinuity = expected is not None and offset != expected
            if expected is None or discontinuity:
                pending = np.empty(0, np.float32)
                origin = offset
            samples = np.frombuffer(raw, "<f4")
            expected = offset + len(samples)
            pending = np.concatenate((pending, samples))
            while len(pending) >= max(self.size, self.hop):
                self.publish("signal", telemetry=self.analyze(pending[:self.size], origin + self.size, discontinuity))
                discontinuity = False
                pending = pending[self.hop:]
                origin += self.hop

    def finish(self):
        self.queue.put(None)
        self.thread.join(timeout=5)
