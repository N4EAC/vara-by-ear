# VARA by Ear 0.1.0-macos.1 — macOS receive-only preview

The first N4EAC desktop release adds a native Rust/egui interface to
[whatthebaud/vara-by-ear](https://github.com/whatthebaud/vara-by-ear), based on
upstream commit `39a44cf6b509f615146f44797affc557debb9d03`.
It receives VARA HF audio and makes supported VarAC traffic readable without
running VARA Modem or a VarAC client. It never transmits or responds.

![Live macOS dashboard](https://raw.githubusercontent.com/N4EAC/vara-by-ear/v0.1.0-macos.1/docs/screenshots/live-dashboard.png)

## Download and install

Download **VARA-by-Ear-0.1.0-macos.1-macOS-arm64.zip** from this release, unzip,
and move **VARA by Ear.app** to Applications. Requires an Apple Silicon Mac
(M1 or later) running macOS 14.2 or later. Intel and universal binaries are not
included. Python and decoder dependencies are bundled; no Homebrew, Python,
Rust, installed VARA Modem, or VarAC installation is needed.

This preview is ad-hoc signed and **not Apple-notarized**. macOS may block its
first launch. Review the source/release and use the macOS Privacy & Security
**Open Anyway** flow if you choose to run it. This release does not disable
Gatekeeper or remove quarantine automatically. A checksum file accompanies the
ZIP; SHA256 detects a changed download but is not an Apple notarization.

Open **Audio RX…**, choose a source, save, and press **Start RX**. For a first
check, choose Recording → Use bundled sample.flac. The included off-air recording
contains three advanced beacons. The first run learns its phrase dictionary and
seeds; subsequent starts reuse the cache. Audio sources require macOS microphone
or System Audio Recording permission as appropriate. Replacing an ad-hoc build
may require renewed audio permission.

## Differences from upstream

| Area | Upstream base | This macOS fork |
|---|---|---|
| Main interface | Python CLI with terminal diagnostics and existing SDR integrations | Native Rust/egui monospaced desktop with ear icon; original CLI and integrations retained |
| Audio selection | Recording/live stream and integration-specific sources | Core Audio input devices, browser/application audio, system playback, and recording replay |
| Capture permissions | Source-dependent | In-process audio-only Core Audio taps for browser/system audio; no screen capture APIs |
| Live diagnostics | Terminal/provided integration views and diagnostic figures | One signal desk: waterfall, spectrum, tone trace, frame timeline, quality/CRC, decoder progress, seed candidates, raw frame inspection |
| VarAC interpretation | Existing decoded broadcasts and message reconstruction | Additional receive-only parsing of VarAC wire formats: advanced beacon flags, typed CQs, Pathfinder, supported connected-message tags |
| Traffic history | Existing CLI output/save options | Persistent SQLite traffic log, JSONL export, filters, follow mode, clear visible traffic |
| Appearance | Existing terminal color output | Separate callsign/message colors, font size, custom monospaced TTF/OTF, persistent settings |
| Packaging | Python source/dependencies | Self-contained macOS arm64 ZIP with pinned decoder dependencies and bundled CPython |
| DSP integration | Original decoding implementation | Optional frame/broadcast/seed-score callbacks and GIL release in long compiled kernels; receiver algorithm remains based on upstream |
| Live buffering | Existing live decode engine | Dedicated capture reader before numerical imports/learning, half-second coalescing, bounded 120-second queue, explicit overload/gap errors |

Default reception searches **500, 2300, and 2750 Hz VARA HF**. A 500 Hz plot zoom
does not restrict decoding. This release does not add VARA FM/SAT or simultaneous
decoding of signals centered at arbitrary audio frequencies; receiver audio should
center the wanted signal on 1500 Hz.

## Readable VarAC traffic

Advanced beacons expand locator, EmComm, email/AI gateway and BBS bits, scanning,
and rank indicators. Standard `-8`/`-9` beacons and CQ slot offsets are recognized.
Pathfinder `^CALL` requests and encoded replies become readable events; a reply's
target is shown only when an observed request makes the association unambiguous.

Connected-message interpretation includes chat, typing/reactions, station info,
signal reports, inquiries/services, QSY, VMail metadata/body, BBS/file-transfer
events, EmComm, cluster, AI status, and HamPlay tags. Unknown/incomplete data is
retained. This is a passive parser, not an implementation of the active VarAC
session engine, and full version parity is not claimed. Reconstructed attachments
are not exported by the desktop GUI in this preview.

## UI screenshots and panel explanations

The **[illustrated UI guide](https://github.com/N4EAC/vara-by-ear/blob/v0.1.0-macos.1/docs/UI-GUIDE.md)**
explains every major panel: what it measures, how it updates, its controls, and
how to interpret waiting/cached/unavailable states.

### Audio RX

![Audio RX setup](https://raw.githubusercontent.com/N4EAC/vara-by-ear/v0.1.0-macos.1/docs/screenshots/audio-rx.png)

Select an input device/channel, browser bundle ID, system audio, or recording.
The screenshot shows settings locked while reception is running. Stop RX to
change them. The separate bandwidth setting controls the actual decode search.

### Appearance

![Appearance settings](https://raw.githubusercontent.com/N4EAC/vara-by-ear/v0.1.0-macos.1/docs/screenshots/appearance.png)

Configure the monospaced font, size, callsign color, background, and individual
traffic categories. Settings persist between launches.

## Verification and limitations

- Six Rust tests and ten Python tests pass; Cargo Clippy passes with warnings
  denied. Tests cover protocol parsing, fragmented messages, buffer stalls,
  explicit gaps/overflow, known-tone FFT calibration, silence, and plot isolation.
- A 72-second real-time pipeline run across all three bandwidths processed
  3,456,000 samples with **zero capture gaps**; 32.9 seconds of DSP and a longest
  capture write of 0.002 seconds on the development Mac. Performance varies.
- The live UI was exercised with sample replay and browser reception. Sample
  replay decoded all three beacons and populated frame quality/timeline/inspection.
- The release bundle is checked after decoding for a valid resource seal and
  absence of runtime caches inside the signed app. A relocated copy is tested
  with its embedded interpreter, independently of the development checkout.
- Decoder windows add reporting delay. Cold seed learning can take longer and
  needs suitable tone-shift frames. A quiet channel does not create frames or
  seed scores. Audio plots can update before decoded traffic appears.
- This is an initial Apple Silicon preview, not a universal/notarized release or
  a claim of testing on every supported macOS version. Reception can be partial;
  missing traffic may prevent message reconstruction or station attribution.

Local logs/settings/cache live in
`~/Library/Application Support/net.vara-by-ear.VARA-by-Ear/`.
Raw audio is not saved. Clear screen preserves disk logs.

Upstream remains MIT licensed. Protocol references, runtime provenance, and
dependency notices are documented in `THIRD_PARTY_NOTICES.md` and inside the app.
