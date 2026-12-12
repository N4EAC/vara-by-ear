# VARA by Ear desktop — iteration 1

A native Rust/egui macOS monitor for **receiving VARA HF** and displaying VarAC
traffic. It decodes radio audio directly; an installed VARA modem or VarAC client
is not required. This app has no transmitter, modem command connection, CAT/PTT,
message composer, or automatic protocol responses.

## Run the built app

Open `dist/VARA by Ear.app`. Choose **Audio RX…**, select a source, save, and press
**Start RX**. It never starts reception automatically on launch.

For a reproducible first check, select **Recording → Use bundled sample.flac**.
The bundled recording contains three advanced VarAC beacons. The first run learns
the phrase dictionary and decoder seeds; later runs reuse the local cache.

## Build

Requires macOS 14.2+, Xcode command-line tools, Rust/Cargo, and Python 3.11 with venv.

```sh
scripts/setup.sh
scripts/build.sh
open "dist/VARA by Ear.app"
```

If Rust was installed under the project's `.tools/` directory, the build script
finds it automatically. Otherwise it uses Cargo from PATH. Set `PYTHON` when
running setup if the Python 3.11 executable has another path.

**`scripts/build.sh` makes a local development build.** The app embeds the decoder scripts,
lessons, recording, and native capture library, but points to this checkout's
`.venv/bin/python`. Keep the checkout in place. A self-contained release
with an embedded Python runtime is produced separately by `scripts/package-release.sh`.
That script downloads a checksum-pinned CPython runtime from Astral's
python-build-standalone releases, installs the pinned wheels, signs nested
binaries before sealing the app, verifies decoding and signature integrity,
and writes the Apple Silicon ZIP and SHA256SUMS.txt under `dist/`.
It does not notarize the application. GitHub release downloads are self-contained.

See the [illustrated panel guide](UI-GUIDE.md) and
[latest release notes](RELEASE-0.1.2-macos.1.md) and
[original upstream comparison](RELEASE-0.1.0-macos.1.md).

## Audio RX

- **Input device:** any input exposed by Core Audio, including USB radio audio,
  a microphone, or a virtual loopback device. Select the input channel explicitly;
  channel 0 is left and channel 1 is right. Hardware capture uses the device's
  native sample rate and resamples inside the existing decoder. Supported device
  sample formats in this iteration: float32, signed int16, unsigned int16.
- **Browser / app:** choose Safari, Chrome, Firefox, or enter another application's
  bundle ID. The application must be running and playing audio. A Core Audio tap captures audio
  from that application, including its tabs; individual tab isolation is not
  implemented.
- **System audio:** captures system playback through a Core Audio tap.
- **Recording:** decodes an audio file through libsndfile, using the first channel.
  Recording timestamps are relative to the file's audio, anchored at replay start;
  they do not recover the original off-air recording date.

Browser/system capture uses **System Audio Recording** permission. Capture runs
inside the GUI process, so permission belongs to VARA by Ear itself. No separate
capture executable is launched, and no screen-capture APIs are used. Browser audio
subprocesses are included when they descend from the selected application.
Input-device capture requires microphone permission. macOS may prompt when capture
first starts. Denial is shown as a persistent RX error; the app never resets TCC or
retries permission requests automatically.

The earlier ScreenCaptureKit helper was removed because its separate ad-hoc
identity and screen-recording permission path caused confusing repeated prompts.
This local build is still ad-hoc signed: replacing/rebuilding the app can require
fresh approval. Ordinary restarts use the same signed binary. To retain approval
across app updates, build with a stable Apple signing identity:

```sh
CODE_SIGN_IDENTITY="Apple Development: YOUR IDENTITY" scripts/build.sh
```

The build signs the capture library first and the enclosing app last. It reuses
the native library when its source has not changed. No development certificate is
installed or created automatically, and no privacy permission is bypassed.
Python runs with bytecode writes disabled, and the build removes caches left in
Resources by older versions. This prevents decoder imports from modifying sealed
resources and invalidating the app's signature after launch. Decoder caches live
in Application Support, outside the signed bundle. The standalone bridge also
routes Numba's separate native-code cache to its explicit `--cache` directory.

Use USB receiver audio with the VARA signal centered on 1500 Hz. The browser or
receiver remains responsible for tuning. The default searches all supported VARA
HF bandwidths (500, 2300, and 2750 Hz). This costs more CPU; select a single
bandwidth if the decoder cannot keep up. The default 24-second window ordinarily adds
roughly 12 seconds of reporting delay, plus processing. Cold seed learning can
take longer and requires suitable tone-shift frames. Input level/clipping and
decoder status are visible in the main window. A dedicated reader drains live
audio independently of DSP and startup learning, coalescing tiny native callbacks
into half-second blocks. The compiled DSP kernels release Python's GIL so the
reader can continue during long seed/control searches. The status bar shows
queued audio in seconds and DSP time per second of audio (below 1× can keep up).
The queue is bounded to 120 seconds (about 23 MB at 48 kHz). Sustained overload
stops reception with an explicit error instead of silently discarding samples.
Genuine upstream audio gaps still reset incomplete message assembly and are
reported. The app retains all selected bandwidths while buffering.

## Traffic and appearance

**Live signals** opens the integrated signal desk above the traffic log:

- Waterfall and spectrum update from incoming audio at approximately 25 Hz,
  with a 60-second waterfall history and a dBFS spectrum scale.
- Tone trace follows the strongest detected tone over 30 seconds; it is an
  audio measurement, not a decoded modulation or station identifier.
- Frame timeline shows actual data, control, and callsign receptions over
  120 seconds. Hover for frame details.
- Reception quality displays the decoder's measured tone/sync quality,
  frequency offset, and checksum result when available.
- Decoder progress follows the current DSP stage. Seed search shows measured
  candidate scores during learning, or the cached state when no search is needed.
- Frame monitor retains the latest 512 receptions. Select one to inspect its
  full description and original bytes alongside the readable traffic.

The signal desk resizes vertically, and its frequency view offers Wide, 500,
2300, and 2750 Hz zooms centered on 1500 Hz. These are display controls; decoding
bandwidth remains the separate Audio RX setting. The Floor slider adjusts the
waterfall sensitivity. Panel visibility and display settings persist.

Plots run on a separate bounded analysis queue. If graphics fall behind, old
visualization samples may be dropped without discarding decoder audio. Missing
measurements remain explicitly unavailable. Plot telemetry is transient;
received frames and interpreted traffic continue to use the persistent logs.

Recording sources default to real-time replay so all panels follow the file as
audio arrives. Disable **Replay at real time** for a fast offline decode. Under
**Decoder configuration**, **Relearn seeds from received audio** ignores the
cached seeds on the next start and exposes the actual search scores. Leave it
off for normal reception.

The main window shows UTC, type, source callsign, destination, and readable text.
Click a row for the complete message and original received data. Raw VARA frames
and control events are logged but hidden unless **Frames** is selected. Filter by
type, callsign, or message text. **Follow** keeps the view at the newest traffic;
scrolling upward releases it.

**Appearance…** controls global monospaced font size, a custom TTF/OTF font,
background, callsign color, and colors for beacons, CQ, Pathfinder, chat,
VMail/files, system messages, and warnings. Settings persist between launches.

**Clear screen** clears only the visible session history. It does not erase disk
logs, stop RX, or reset protocol assembly. On relaunch, the latest 2,000 logged
events are restored. The live view retains at most 10,000 events.

## Logging

All decoder and interpreted events are written to SQLite in:

```text
~/Library/Application Support/net.vara-by-ear.VARA-by-Ear/traffic.sqlite3
```

The same directory stores settings, the learned decoder seeds/dictionary, and
Numba's compilation cache. **Open logs** opens the directory. **Export log…**
exports all traffic as JSON Lines, preserving raw payloads, source, timestamps,
and interpretations. A visible error banner reports any logging failure.
Logs persist until managed by the user; automatic retention/deletion is not part
of this iteration. Raw audio is not saved.

## VarAC coverage

Advanced beacons and typed CQs use fixed-width VarAC layouts. Advanced
beacons decode locator, EmComm, email/AI gateway and BBS bits, scanning, and rank
indicators. Standard beacon SSIDs `-9` / `-8` and CQ slot offsets are recognized.

Pathfinder `^CALL` requests and `~45F3` style replies are interpreted for **all**
stations, without the recipient filtering used by an active client. A target is
associated with a reply only when an observed request makes the association
unambiguous within 90 seconds; otherwise it says **target unknown**.

Connected messages are reconstructed across live decode windows and framed as
UTF-8 with UTF-16 code-unit lengths.
Supported interpretations include chat, typing/reactions, station information,
signal reports, inquiry tags, services, QSY, VMail headers/body/urgency/parking,
BBS/file-transfer events, EmComm check-ins, cluster messages, AI status, and
HamPlay events. Unknown tags remain visible. File data is summarized; this first
iteration does not export reconstructed attachments or implement games/gateways.

Reception can be partial. The decoder's existing reassembly heuristics cannot
always attribute both directions of an overheard connection or resolve missing
frames/retransmissions. Sender fields remain blank unless explicitly known;
incomplete or invalid messages are reported and retain their raw bytes. Connected
assembly currently retains up to 10,000 raw frames, then explicitly resets with a
warning. Full VarAC version parity and VARA FM/SAT are not claimed.

## Verification

```sh
cargo test
cargo clippy --all-targets -- -D warnings
.venv/bin/python -m unittest discover -s tests -v
scripts/verify-bundle.sh "dist/VARA by Ear.app"
.venv/bin/python -B scripts/verify-live-pipeline.py
.venv/bin/python -B scripts/verify-live-pipeline.py --cold-seeds
scripts/package-release.sh
scripts/verify-release.sh
```

To inspect the complete decoder → VarAC parser pipeline without opening the GUI:

```sh
.venv/bin/python integrations/desktop/worker.py \
  --cache .tools/test-cache --file sample.flac > .tools/sample-events.jsonl
cargo run -- --inspect-events .tools/sample-events.jsonl
```

Protocol provenance is documented in `THIRD_PARTY_NOTICES.md`. Build outputs,
toolchains, Python environment, caches, and generated test traffic are ignored by
Git. The committed source does not contain recovered modem seeds or a phrase list.
