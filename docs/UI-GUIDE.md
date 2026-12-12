# VARA by Ear: UI panel guide

![Live browser reception dashboard](screenshots/live-dashboard.png)

This screenshot is from actual browser-audio reception. Callsigns and beacon
flags come from decoded radio traffic. No artificial chart data is injected.
The app only receives: it never acknowledges, replies, keys a radio, or transmits.

## Toolbar and audio level

**Start RX / Stop RX** controls reception. **Audio RX…** selects the audio source;
**Appearance…** configures the monospaced font and traffic colors.
**Live signals** hides or reveals the signal desk, leaving reception running.
**Export log…** writes the persistent traffic history as JSON Lines;
**Open logs** opens the local log directory. The RX meter uses a −60 to 0 dBFS scale, so quiet radio audio stays visible.
It has a fast attack, a slow release, and a held-peak line. RX CLIP remains
visible for one second after samples approach full scale. This measures input
level, not decoding success. The same meter appears in Audio RX setup.

## Waterfall

The horizontal axis is audio frequency. New rows enter at the bottom, keeping up
to 60 seconds of recent input. Brighter colors mean more spectral energy.
The vertical line marks 1500 Hz, where receiver audio should center the VARA
signal. Hover for frequency and relative time. Adjust **Floor** to distinguish
signals from the noise floor. This is a relative audio display, not a calibrated
RF signal-strength meter.

## Spectrum

The blue curve follows incoming FFT measurements with a short visual smoothing
filter, with frequency aligned to the waterfall. The spectrum/waterfall analysis
updates about 25 times per second and the running UI repaints at about 30 Hz.
The numerical peak/RMS readouts remain unsmoothed measurements. Peak and RMS values use dBFS; they are audio-level measurements,
not SNR. The frequency selector offers Wide (0–3200 Hz) or 500/2300/2750 Hz views
around 1500 Hz. **Changing this selector only zooms the plots.** Select decoding
bandwidth separately in Audio RX; the default searches all three supported widths.

## Tone trace

The green trace follows the strongest distinguishable audio tone over 30 seconds.
It can reveal hopping tones, tuning drift, or interference. Noise and other audio
can produce a strongest tone too; this panel does not identify a VARA signal or
prove that a message decoded. Silence leaves the trace without a dominant tone.

## Frame timeline

Three lanes show actual decoded **data**, **control**, and **callsign** frames
over the last 120 seconds of audio. Block positions and lengths follow the
decoder's reception times and durations. Hover over a block to read its frame
description. Audio plots update before the buffered DSP window reports frames,
so timeline entries can appear several seconds after a signal passes.

## Reception quality

This panel describes the latest received frame: kind, bandwidth and level where
known, frequency offset, and checksum status. The progress bar is the decoder's
pilot/tone match fraction or sync estimate; it is **not a probability that the
message is correct**. CRC OK means the decoder reported a valid checksum.
A dash means a value was unavailable. The short bars retain recent quality
measurements. Colors help distinguish strong and weak matches.

## Decoder progress

The label and progress bar follow the current DSP stage, including bandwidth and
modulation searches, control-frame searches, and identification. It measures work
within the current decode pass, not elapsed time or signal strength. Slow stages
can leave the label unchanged while audio capture and the plots continue.

## Seed search

During learning, each bar summarizes the strongest pilot-match score within a
group of candidate table states. Pink marks groups containing a best-scoring
candidate. The text reports the level, best match out of 24 pilots, and number of
winning candidates among 65,536 possibilities. Ties are settled by decoding.
Learned table/whitening states are shown below the plot.

Normal starts reuse cached seeds and explicitly say **Cached seeds · no search
required**. An empty chart then is expected. Enable **Relearn seeds from received
audio** under Audio RX → Decoder configuration to run a new measured search.
Learning needs suitable tone-shift frames; it cannot complete from arbitrary audio.

## Traffic table and frame monitor

The main table shows UTC, type, source, destination, and readable VarAC text.
Messages wrap to the available column width, and rows grow to show the complete
text. Received line breaks are preserved. Resizing the window or changing the
font size reflows the messages; callsign colors and click-to-inspect remain available.
Advanced beacons expand locator and service bits into names such as Email
gateway, AI gateway, BBS, scanning, and rank. Callsigns use a separate color.
Pathfinder requests/replies and supported connected-message tags receive readable
interpretations. Unknown or incomplete data remains visible without inventing
missing stations or fields.

The right-hand **Frame monitor** retains the latest 512 raw receptions. Click a
frame to open its full decoder description and payload bytes. This is useful for
comparing a readable message with the underlying reception. **Frames** below the
traffic table includes raw/control events there as well; the frame monitor has
its own visibility checkbox.

## Filters, clear, and status

Use the type selector and callsign/text filter to narrow the traffic table.
**Follow** scrolls with new traffic. **Clear screen** clears the visible traffic
history without deleting saved logs or interrupting reception. It does not reset
the signal plots or protocol assembly.

The bottom status shows logging state, event count, queued audio seconds, and DSP
seconds per audio second. Below 1× means processing can keep up on average.
Plots use a disposable queue so drawing cannot silently discard decoder audio;
sustained decoder overload stops RX with an error at its 120-second buffer limit.
LIVE refers to recently arriving audio. STOPPED preserves the most recent plots.

## Audio RX setup

![Audio RX setup during browser reception](screenshots/audio-rx.png)

Choose **Input device**, **Browser / app**, **System audio**, or **Recording**.
Browser capture follows the chosen application's audio, including its tabs.
USB radio input uses the selected channel. Stop RX before changing source or
decoder options; the screenshot shows these controls disabled during reception.

Keep all bandwidths selected to search 500, 2300, and 2750 Hz VARA HF. Receiver
tuning remains external to this app. Real-time recording replay makes the panels
follow the file as audio arrives; fast replay is useful for offline decoding.
Input devices require microphone permission; browser/system capture uses macOS
System Audio Recording permission through an audio-only Core Audio tap.

## Appearance

![Monospaced font and message colors](screenshots/appearance.png)

Set font size, choose a TTF/OTF font, and configure background, callsigns, chat,
beacons, CQ, Pathfinder, VMail/files, system, and warning colors. A preview shows
the choices immediately. Settings persist between launches.
