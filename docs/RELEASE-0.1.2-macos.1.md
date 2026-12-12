# VARA by Ear 0.1.2 — Fully readable received messages

Long received messages, including CHAT, now wrap onto additional lines instead
of being cut off with an ellipsis. Rows expand to fit the complete message and
preserve its original line breaks. Resizing the message column or changing the
font size reflows the text.

Callsign coloring, filtering, follow mode, and click-to-inspect remain available.
Measured text layouts are cached and only visible rows are drawn, keeping the
traffic view efficient as history grows. Reception, decoding, and disk logs are
unchanged.

## Download

Download **VARA-by-Ear-0.1.2-macos.1-macOS-arm64.zip**, close the old app, unzip,
and replace it with the included application. Requires **Apple Silicon and
macOS 14.2 or later**. All runtime dependencies are bundled; no separate Python,
Homebrew, Rust, VARA Modem, or VarAC installation is required.

This preview is ad-hoc signed and not Apple-notarized. macOS may require
Privacy & Security → Open Anyway for first launch, and renewed audio permission
after replacing the app. SHA256SUMS.txt accompanies the download.

## Verification

Long CHAT messages and received multi-line text were visually checked in the
updated desktop app, including row spacing and click-to-inspect. Cargo tests and
Clippy pass. The extracted release is tested using its bundled interpreter and
a fresh cache: all three sample beacons decode, the Rust parser reads them, and
the app signature remains valid. Native deployment targets and library load
dependencies are checked during release verification.

See the [UI guide](https://github.com/N4EAC/vara-by-ear/blob/v0.1.2-macos.1/docs/UI-GUIDE.md)
for panel explanations and the
[0.1.1 notes](https://github.com/N4EAC/vara-by-ear/releases/tag/v0.1.1-macos.1)
for the RX meter and smooth spectrum/waterfall improvements retained here.
