"""Regression checks for the new live bridge, using actual decoder frame layouts."""
import importlib.util
import io
import json
import os
from pathlib import Path
import sys
import struct
import threading
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
import vara_turbo_decode as decoder

spec = importlib.util.spec_from_file_location("desktop_worker", ROOT / "integrations/desktop/worker.py")
worker = importlib.util.module_from_spec(spec)
spec.loader.exec_module(worker)


class BridgeTest(unittest.TestCase):
    def setUp(self):
        self.output = io.StringIO()
        self.previous = worker.OUTPUT
        worker.OUTPUT = self.output
        self.assembly = worker.Assembly(decoder, 1000)

    def tearDown(self):
        worker.OUTPUT = self.previous

    def events(self, kind):
        return [e for e in map(json.loads, self.output.getvalue().splitlines()) if e["kind"] == kind]

    def connected(self, when, payload):
        frame = payload + b"\x14" + b"\x00\x00\x00"
        self.assembly.on_frame(when, "data", (2300, 1, 1.0, frame), "2300 Hz level 1, checksum valid")
        self.assembly.publish()

    def test_message_split_across_live_windows_emits_only_new_bytes(self):
        self.connected(1, b"11 Hello ")
        self.connected(3, b"world")
        streams = self.events("stream")
        self.assertEqual(len(streams), 2)
        self.assertEqual(b"".join(bytes.fromhex(e["payload_hex"]) for e in streams), b"11 Hello world")
        self.assertEqual(streams[0]["stream_id"], streams[1]["stream_id"])
        # A later control event must not re-emit the already assembled bytes.
        self.assembly.on_frame(6, "control", (1, True), "control frame ACK")
        self.assembly.publish()
        self.assertEqual(len(self.events("stream")), 2)

    def test_sample_advanced_beacon_is_not_misclassified_as_chat(self):
        frame = bytes.fromhex("2164c23c39ce1b51ad2e236915ed204081020f149600009b04")
        event = (3, "data", (500, 2, 3.0, frame), "500 Hz level 2, checksum valid")
        original = decoder.read_broadcasts([event])
        callbacks = []
        self.assertEqual(original, decoder.read_broadcasts([event], lambda *args: callbacks.append(args)))
        self.assertEqual(callbacks[0][1][3], "20GCN86QVKD6HWZ     ")
        self.assembly.on_frame(*event)
        self.assembly.publish()
        self.assertEqual(self.events("broadcast")[0]["text"], "20GCN86QVKD6HWZ     ")
        self.assertEqual(self.events("stream"), [])
        self.assembly.on_frame(8, "control", (1, True), "control frame ACK")
        self.assembly.publish()
        self.assertEqual(len(self.events("broadcast")), 1)

    def test_gap_resets_partial_message_with_explicit_event(self):
        self.connected(1, b"99 partial")
        old = self.events("stream")[0]["stream_id"]
        self.assembly.clear("Audio capture gap")
        self.assertEqual(self.events("reset")[0]["stream_id"], old)
        self.connected(5, b"5 hello")
        self.assertNotEqual(self.events("stream")[-1]["stream_id"], old)


class AudioReaderTest(unittest.TestCase):
    def test_plots_arrive_before_decoder_batch_and_keep_every_sample(self):
        read_fd, write_fd = os.pipe()
        plotted, ready = [], threading.Event()
        def observe(offset, raw):
            plotted.append((offset, raw))
            ready.set()
        raw = struct.pack("<f", 0.125) * 1024
        with os.fdopen(read_fd, "rb") as source:
            reader = worker.AudioPacketReader(source, 48000, on_audio=observe)
            with os.fdopen(write_fd, "wb", buffering=0) as capture:
                capture.write(self.packet(0, raw))
                self.assertTrue(ready.wait(2), "Plots waited for the half-second DSP batch")
                self.assertEqual(reader.stats()["buffer_seconds"], 0)
            blocks = list(reader)
        self.assertEqual(blocks, [(0, raw)])
        self.assertEqual(plotted, [(0, raw)])

    @staticmethod
    def packet(offset, raw):
        return struct.pack("<QI", offset, len(raw)) + raw

    def test_capture_keeps_draining_during_a_decoder_stall(self):
        # Much more than an OS pipe can hold, while the DSP consumer is paused.
        read_fd, write_fd = os.pipe()
        count, samples = 600, 512
        expected = [struct.pack("<f", float(n)) * samples for n in range(count)]
        complete = threading.Event()
        def produce():
            with os.fdopen(write_fd, "wb") as source:
                for n, raw in enumerate(expected):
                    source.write(self.packet(n * samples, raw))
            complete.set()
        with os.fdopen(read_fd, "rb") as source:
            reader = worker.AudioPacketReader(source, 48000, buffer_seconds=20)
            producer = threading.Thread(target=produce, daemon=True)
            producer.start()
            self.assertTrue(complete.wait(3), "Capture blocked behind the paused decoder")
            blocks = list(reader)
        self.assertEqual(b"".join(raw for _, raw in blocks), b"".join(expected))
        offset = 0
        for position, raw in blocks:
            self.assertEqual(position, offset)
            offset += len(raw) // 4
        self.assertEqual(offset, count * samples)
        self.assertEqual(reader.stats()["captured_samples"], offset)
        self.assertLess(len(blocks), count // 10, "Small callbacks were not coalesced")

    def test_real_capture_gaps_are_preserved(self):
        raw = b"\0" * (24000 * 4)
        source = io.BytesIO(self.packet(0, raw) + self.packet(30000, raw))
        blocks = list(worker.AudioPacketReader(source, 48000))
        self.assertEqual([offset for offset, _ in blocks], [0, 30000])

    def test_overload_is_bounded_and_explicit(self):
        source = io.BytesIO(self.packet(0, b"\0" * (101 * 4)))
        reader = worker.AudioPacketReader(source, 100, buffer_seconds=1, batch_seconds=0.1)
        with self.assertRaisesRegex(BufferError, "RX buffer exceeded"):
            list(reader)

    def test_truncated_packets_fail_instead_of_fabricating_audio(self):
        source = io.BytesIO(struct.pack("<QI", 0, 128) + b"\0" * 4)
        with self.assertRaisesRegex(ValueError, "Truncated audio packet"):
            list(worker.AudioPacketReader(source, 48000))


if __name__ == "__main__":
    unittest.main()
