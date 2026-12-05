# VARA by Ear 0.1.1 — RX meter and smoother live plots

This macOS patch fixes the apparently stationary RX level display and makes the
spectrum and waterfall update more smoothly during live reception.

![Updated live dashboard with dBFS RX meter](https://raw.githubusercontent.com/N4EAC/vara-by-ear/v0.1.1-macos.1/docs/screenshots/live-dashboard.png)

## Changes since 0.1.0

- **Readable RX meter:** replaces the linear-amplitude progress bar with a
  −60 to 0 dBFS meter. Ordinary radio audio now visibly fills the meter rather
  than staying near zero. The label shows the current level.
- **Meter ballistics:** fast attack, gentle release, an 800 ms peak hold, and
  a one-second clipping indicator. Short peaks are preserved across audio
  callbacks. The meter decays when input stops. Audio RX setup uses the same meter.
- **Bounded meter updates:** native capture collects peaks and sends at most
  about 30 UI updates per second instead of sending one event per tiny callback.
- **Fluid signal feed:** visualization receives roughly 20 ms audio chunks
  before the decoder's half-second batching. This removes the old burst of
  several plot rows every half second. Recordings in real-time mode use the
  same small-chunk timing.
- **Faster drawing:** about 25 signal measurements and 30 UI repaints per
  second, a denser waterfall texture, and short spectrum attack/release smoothing.
  The waterfall retains 60 seconds at the higher measurement rate. Peak/RMS
  readouts remain measured values; smoothing affects only the plotted curve.

Capture and DSP retain their separate bounded queues. Only obsolete plot work
is disposable if the display cannot keep up; decoder audio is preserved and
overload/gaps remain explicit. Reception still searches 500, 2300 and 2750 Hz
by default and never responds or transmits. Existing settings and logs are retained.

## Download and install

Download **VARA-by-Ear-0.1.1-macos.1-macOS-arm64.zip**, unzip, and replace the old
app while it is closed. Requires **Apple Silicon and macOS 14.2 or later**.
The native Rust GUI, Python runtime, and decoder dependencies are all included:
no Python, Homebrew, Rust, VARA Modem, or VarAC installation is needed.

This preview is ad-hoc signed and **not Apple-notarized**. macOS may require
Privacy & Security → Open Anyway at first launch, and audio permission may need
renewal after replacing an ad-hoc build. The app does not bypass these protections.
SHA256SUMS.txt accompanies the archive.

## Verification

- Nine Rust tests and eleven Python tests pass, including quiet input, short
  peak/clip hold, meter event limiting, and plots arriving before a DSP batch.
  Cargo Clippy passes with warnings denied.
- The live Firefox UI showed changing meter readings and decoded a beacon
  after restarting with the fix.
- A cold-seed 72-second real-time run across all three bandwidths processed
  **3,456,000 samples with zero gaps**, with 1,784 plot rows at a median 40 ms
  audio interval. DSP took 35.86 seconds; the longest capture write was 0.0005 s
  on the development Mac. Performance varies by hardware and input.
- The release ZIP is tested after extraction to a separate folder with a fresh
  cache and its own bundled interpreter. All three sample beacons decode, the
  Rust parser reads them, and the signed bundle stays free of runtime caches.
  Native deployment targets and load dependencies are checked as part of this test.

See the [illustrated panel guide](https://github.com/N4EAC/vara-by-ear/blob/v0.1.1-macos.1/docs/UI-GUIDE.md)
for display controls and measurements, and the
[original release comparison](https://github.com/N4EAC/vara-by-ear/blob/v0.1.0-macos.1/docs/RELEASE-0.1.0-macos.1.md)
for the full desktop feature list and reception limitations.
