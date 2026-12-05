"""Measured signal telemetry and visualization isolation checks."""
from pathlib import Path
import sys
import threading
import time
import unittest

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "integrations/desktop"))
from live_signals import SignalAnalyzer


class SignalTest(unittest.TestCase):
    def test_known_tone_has_correct_frequency_and_dbfs(self):
        for rate in (12000, 48000, 96000):
            analyzer = SignalAnalyzer(rate, lambda *args, **kwargs: None)
            try:
                samples = 0.5 * np.sin(2 * np.pi * 1500 * np.arange(analyzer.size) / rate)
                row = analyzer.analyze(samples, analyzer.size)
                self.assertAlmostEqual(row["tone_hz"], 1500, delta=12)
                self.assertAlmostEqual(row["peak_dbfs"], -6.0, delta=0.2)
                self.assertAlmostEqual(row["rms_dbfs"], -9.0, delta=0.2)
                self.assertEqual(len(row["bins_db"]), 320)
                self.assertTrue(np.all(np.isfinite(row["bins_db"])))
            finally:
                analyzer.finish()

    def test_silence_never_claims_a_signal_lock(self):
        analyzer = SignalAnalyzer(48000, lambda *args, **kwargs: None)
        try:
            row = analyzer.analyze(np.zeros(analyzer.size), analyzer.size)
            self.assertIsNone(row["tone_hz"])
            self.assertLess(row["peak_dbfs"], -100)
            self.assertEqual(row["level"], 0)
        finally:
            analyzer.finish()

    def test_slow_visualization_never_backpressures_the_capture_submitter(self):
        entered, release = threading.Event(), threading.Event()
        def slow_plot(*args, **kwargs):
            entered.set()
            release.wait(3)
        analyzer = SignalAnalyzer(48000, slow_plot)
        raw = np.zeros(24000, dtype="<f4").tobytes()
        try:
            analyzer.submit(0, raw)
            self.assertTrue(entered.wait(2))
            started = time.monotonic()
            for index in range(1, 501):
                analyzer.submit(index * 24000, raw)
            self.assertLess(time.monotonic() - started, 0.5)
            self.assertLessEqual(analyzer.queue.qsize(), 16)
        finally:
            release.set()
            analyzer.finish()


if __name__ == "__main__":
    unittest.main()
