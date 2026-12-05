//! Passive interpretation of VarAC wire formats.
//! No session engine, modem commands, response generation, or transmit capability.
use crate::model::Event;
use regex::Regex;
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::OnceLock;

#[derive(Debug, Deserialize)]
pub struct Wire {
    pub timestamp: f64,
    pub kind: String,
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub from: String,
    #[serde(default)]
    pub to: String,
    #[serde(default)]
    pub raw: String,
    #[serde(default)]
    pub stream_id: String,
    #[serde(default)]
    pub payload_hex: String,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub buffer_seconds: f64,
    #[serde(default)]
    pub decode_ratio: f64,
    #[serde(default)]
    pub telemetry: serde_json::Value,
}
#[derive(Default)]
struct Stream {
    bytes: Vec<u8>,
    offset: usize,
}
#[derive(Default)]
pub struct Parser {
    streams: HashMap<String, Stream>,
    requests: HashMap<String, Vec<(String, f64)>>,
}
fn tag_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"<([^<>]+)>").unwrap())
}
pub fn callsign_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\b(?:[A-Z0-9]{1,4}/)?[A-Z0-9]{1,3}[0-9][A-Z]{1,5}(?:/[A-Z0-9]{1,4})?(?:-[0-9]{1,2})?\b").unwrap())
}
fn unhex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) || !s.is_ascii() {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect()
}
fn services(s: &str) -> String {
    [
        ('V', "VMail"),
        ('E', "Email gateway"),
        ('A', "AI gateway"),
        ('B', "BBS"),
    ]
    .into_iter()
    .filter(|(c, _)| s.contains(*c))
    .map(|(_, name)| name)
    .collect::<Vec<_>>()
    .join(", ")
}
fn band(c: u8) -> &'static str {
    match c {
        b'A' => "160m",
        b'B' => "80m",
        b'C' => "60m",
        b'D' => "40m",
        b'E' => "30m",
        b'F' => "20m",
        b'G' => "17m",
        b'H' => "15m",
        b'I' => "12m",
        b'J' => "11m",
        b'K' => "10m",
        b'T' => "8m",
        b'L' => "6m",
        b'M' => "2m",
        b'N' => "70cm",
        b'O' => "23cm",
        b'P' => "13cm",
        b'Q' => "5cm",
        b'R' => "3cm",
        b'S' => "1.2cm",
        _ => "unknown band",
    }
}

impl Parser {
    pub fn finish(&mut self) -> Vec<Event> {
        self.streams
            .drain()
            .filter_map(|(id, stream)| {
                if stream.bytes.is_empty() {
                    return None;
                }
                let mut event = Event::system(format!(
                    "Reception ended with {} bytes of an incomplete VarAC message",
                    stream.bytes.len()
                ));
                event.id = format!("{id}:incomplete");
                event.kind = "WARNING".into();
                event.raw = stream.bytes.iter().map(|b| format!("{b:02x}")).collect();
                Some(event)
            })
            .collect()
    }
    pub fn accept(&mut self, wire: Wire) -> Vec<Event> {
        if wire.kind == "stream" {
            let Some(bytes) = unhex(&wire.payload_hex) else {
                return vec![self.event(&wire, "WARNING", "Invalid decoder payload".into())];
            };
            if self.streams.len() > 64 {
                self.streams.clear();
            }
            let stream = self.streams.entry(wire.stream_id.clone()).or_default();
            stream.bytes.extend(bytes);
            let mut messages = Vec::new();
            loop {
                match next_frame(&stream.bytes) {
                    Ok(Some((text, used))) => {
                        messages.push((stream.offset, text));
                        stream.bytes.drain(..used);
                        stream.offset += used;
                    }
                    Ok(None) => break,
                    Err(reason) => {
                        let raw = String::from_utf8_lossy(&stream.bytes).to_string();
                        messages.push((
                            stream.offset,
                            format!("[Incomplete/unframed: {reason}] {raw}"),
                        ));
                        stream.offset += stream.bytes.len();
                        stream.bytes.clear();
                        break;
                    }
                }
            }
            return messages
                .into_iter()
                .map(|(offset, text)| {
                    let mut event = self.message(&wire, &text);
                    if text.starts_with("[Incomplete/unframed:") {
                        event.kind = "WARNING".into();
                    }
                    event.id = format!("{}:{}", wire.stream_id, offset);
                    event
                })
                .collect();
        }
        if wire.kind == "reset" {
            if let Some(stream) = self.streams.remove(&wire.stream_id) {
                if !stream.bytes.is_empty() {
                    let mut event = self.event(
                        &wire,
                        "WARNING",
                        format!(
                            "Incomplete VarAC message: {} buffered bytes; {}",
                            stream.bytes.len(),
                            wire.text
                        ),
                    );
                    event.raw = stream.bytes.iter().map(|v| format!("{v:02x}")).collect();
                    return vec![event];
                }
            }
            return vec![];
        }
        if wire.kind == "broadcast" {
            return vec![self.broadcast(&wire)];
        }
        let kind = match wire.kind.as_str() {
            "error" => "ERROR",
            "behind" | "warning" => "WARNING",
            "control" => "CONTROL",
            "callsign" => "CQ",
            "data" => "FRAME",
            _ => "SYSTEM",
        };
        // Standard CQFRAME beacons encode their role as SSID -9 / -8.
        let mut event = self.event(&wire, kind, wire.text.clone());
        if wire.kind == "callsign" {
            if let Some(call) = callsign_re().find(&wire.text) {
                event.from = call.as_str().into();
                if event.from.ends_with("-9") || event.from.ends_with("-8") {
                    event.kind = "BEACON".into();
                    event.message = if event.from.ends_with("-8") {
                        "Standard EmComm beacon"
                    } else {
                        "Standard beacon"
                    }
                    .into();
                } else {
                    let slot = event
                        .from
                        .rsplit_once('-')
                        .and_then(|(_, s)| s.parse::<i32>().ok());
                    let offset = slot.and_then(|s| match s {
                        1..=5 => Some(-750 * s),
                        11..=15 => Some(750 * (s - 10)),
                        _ => None,
                    });
                    if let (Some(slot), Some(offset)) = (slot, offset) {
                        event.message =
                            format!("CQ · Slot {slot} ({offset:+} Hz from calling frequency)");
                    }
                }
            }
        }
        vec![event]
    }
    fn event(&self, w: &Wire, kind: &str, message: String) -> Event {
        Event {
            id: w.id.clone(),
            timestamp: w.timestamp,
            kind: kind.into(),
            from: w.from.clone(),
            to: w.to.clone(),
            message,
            raw: if w.raw.is_empty() {
                w.text.clone()
            } else {
                w.raw.clone()
            },
            source: w.source.clone(),
        }
    }
    fn broadcast(&mut self, w: &Wire) -> Event {
        let raw = w.text.as_str();
        // VarAC beacons: fixed 20-character records, with optional trailing padding.
        if raw.is_ascii() && raw.len() >= 16 && matches!(raw.as_bytes()[0], b'1' | b'2') {
            let call = raw[9..16].trim();
            if callsign_re().is_match(call) {
                let tag = &raw[1..3];
                let grid = raw[3..9].trim();
                let mut event = self.event(
                    w,
                    if raw.starts_with('2') { "BEACON" } else { "CQ" },
                    String::new(),
                );
                event.from = call.into();
                if raw.starts_with('2') {
                    let mask = match tag.as_bytes()[1] {
                        c @ b'A'..=b'P' => c - b'A',
                        _ => 0,
                    };
                    let mut flags = vec![format!("Locator {grid}")];
                    for (bit, name) in [
                        (1, "EmComm"),
                        (2, "Email gateway"),
                        (4, "AI gateway"),
                        (8, "BBS"),
                    ] {
                        if mask & bit != 0 {
                            flags.push(name.into());
                        }
                    }
                    if matches!(tag.as_bytes()[0], b'A'..=b'D') {
                        flags.push("Scanning bands".into());
                    }
                    let rank = match tag.as_bytes()[0] {
                        b'1' | b'B' => "Master",
                        b'2' | b'C' => "Elite",
                        b'3' | b'D' => "Elite and EmComm Specialist",
                        _ => "",
                    };
                    if !rank.is_empty() {
                        flags.push(rank.into());
                    }
                    if !(b'A'..=b'P').contains(&tag.as_bytes()[1]) {
                        flags.push(format!("Unrecognized flags {tag}"));
                    }
                    event.message = flags.join(" · ");
                } else {
                    let slot = tag.parse::<i32>().ok();
                    let offset = slot.and_then(|s| match s {
                        0 => Some(0),
                        1..=5 => Some(-750 * s),
                        11..=15 => Some(750 * (s - 10)),
                        _ => None,
                    });
                    event.message = format!(
                        "Locator {grid} · Slot {tag}{} · {}",
                        offset.map(|o| format!(" ({o:+} Hz)")).unwrap_or_default(),
                        raw.get(16..).unwrap_or("").trim()
                    );
                }
                return event;
            }
        }
        let raw = raw.trim_end();
        if let Some(target) = raw
            .strip_prefix('^')
            .filter(|_| w.to.eq_ignore_ascii_case("ALL"))
        {
            self.requests.retain(|_, v| {
                v.retain(|(_, t)| w.timestamp - *t < 90.0);
                !v.is_empty()
            });
            self.requests
                .entry(w.from.to_uppercase())
                .or_default()
                .push((target.trim().into(), w.timestamp));
            return self.event(
                w,
                "PATH",
                format!("Pathfinder request: looking for {}", target.trim()),
            );
        }
        if raw.starts_with('~') && raw.is_ascii() && raw.len() >= 5 {
            if let (Ok(snr), Ok(hours)) = (raw[1..3].parse::<i32>(), raw[4..].parse::<u32>()) {
                let candidates = self
                    .requests
                    .get(&w.to.to_uppercase())
                    .into_iter()
                    .flatten()
                    .filter(|(_, t)| (0.0..90.0).contains(&(w.timestamp - *t)))
                    .map(|(c, _)| c.as_str())
                    .collect::<std::collections::HashSet<_>>();
                let target = if candidates.len() == 1 {
                    *candidates.iter().next().unwrap()
                } else {
                    "target unknown"
                };
                return self.event(w, "PATH", format!("Pathfinder reply: {target} heard on {} at {:+} dB, about {hours} hours ago", band(raw.as_bytes()[3]), snr - 50));
            }
        }
        if matches!(raw.trim(), "<SMP>" | "<SMU>") {
            return self.event(
                w,
                "VMAIL",
                format!(
                    "{}VMail parked at {} for {}",
                    if raw.trim() == "<SMU>" { "Urgent " } else { "" },
                    w.from,
                    w.to
                ),
            );
        }
        self.message(w, &raw.replace('«', "<").replace('»', ">"))
    }
    fn message(&self, w: &Wire, raw: &str) -> Event {
        let mut kind = if w.kind == "broadcast" {
            "BROADCAST"
        } else {
            "CHAT"
        };
        let mut notes = Vec::new();
        let mut unknown = false;
        if raw.contains("&IT&") {
            notes.push("Typing".into());
            kind = "INFO";
        }
        if let Some(reaction) = raw.strip_prefix("&L") {
            if reaction.is_ascii() && reaction.len() > 1 && reaction[1..].parse::<u32>().is_ok() {
                return self.event(
                    w,
                    "INFO",
                    format!(
                        "{} message {}",
                        if reaction.starts_with('1') {
                            "Liked"
                        } else {
                            "Unliked"
                        },
                        &reaction[1..]
                    ),
                );
            }
        }
        static QSY: OnceLock<Regex> = OnceLock::new();
        let normalized = QSY
            .get_or_init(|| Regex::new(r"<QSYF>(\d+)</QSYF>").unwrap())
            .replace_all(raw, "<QSYF:$1>");
        let text = tag_re()
            .replace_all(&normalized, |cap: &regex::Captures<'_>| {
                let tag = &cap[1];
                let (name, value) = tag
                    .split_once(':')
                    .or_else(|| tag.strip_prefix("TO ").map(|v| ("TO", v)))
                    .unwrap_or((tag, ""));
                let note = match name {
                    "S" => format!("Services: {}", services(value)),
                    "NAME" => format!("Name: {value}"),
                    "QTH" => format!("Location: {value}"),
                    "LOC" => format!("Locator: {value}"),
                    "EM" => format!("Email: {value}"),
                    "FC" => format!("Full callsign: {value}"),
                    "INFO" => "Requests station information".into(),
                    "INFOJ" => "Station information request declined".into(),
                    "SR" | "SNRR" => "Requests a signal report".into(),
                    "VER" => "Requests software version".into(),
                    "SQ" => "Requests available services".into(),
                    "LOCR" => "Requests locator".into(),
                    "GPSR" => "Requests GPS position".into(),
                    "LHR" => "Requests last-heard list".into(),
                    "LHC" => format!("Requests last-heard information for {value}"),
                    "LHE" | "LHCE" => "Last-heard list complete".into(),
                    "LHJ" => "Last-heard request declined".into(),
                    "FSR" => "Requests frequency schedule".into(),
                    "FSO" => "Frequency schedule unavailable".into(),
                    "VRP" => "Requests parked VMail status".into(),
                    "VRPJ" => "Parked VMail inquiry declined".into(),
                    "LCR" => "Requests recent EmComm connections".into(),
                    "LCJ" => "Recent connections unavailable".into(),
                    "VSI" => "Requests continuous signal reports".into(),
                    "VSIR" => "Continuous reports accepted".into(),
                    "VSIJ" => "Continuous reports declined".into(),
                    "VSS" => "Continuous reports stopped".into(),
                    "Q" => {
                        if value.is_empty() {
                            "Invites QSY off the calling frequency".into()
                        } else {
                            value
                                .parse::<i64>()
                                .map(|n| format!("Requests QSY {:+} Hz", n * 10))
                                .unwrap_or_else(|_| format!("Unrecognized QSY: {value}"))
                        }
                    }
                    "QF" => format!("Announces QSY to {value} Hz"),
                    "QSYF" => format!("Requests QSY to {value} Hz"),
                    "QSYR" => "QSY accepted".into(),
                    "QSYJ" => "QSY declined".into(),
                    "QJO" => "QSY outside allowed range".into(),
                    "QSYU" => "Requests QSY up 750 Hz".into(),
                    "QSYD" => "Requests QSY down 750 Hz".into(),
                    "TL" => "Arrived on new frequency".into(),
                    "AWAY" => "Station is away".into(),
                    "AWQ" => "Station away; automatic QSY available".into(),
                    "IE" => "Idle timeout; disconnecting".into(),
                    "AE" => "Away timeout; disconnecting".into(),
                    "DISC" => "Disconnect after delivery".into(),
                    "VW" => "VMail waiting".into(),
                    "SM" => {
                        kind = "VMAIL";
                        "VMail".into()
                    }
                    "SMP" => {
                        kind = "VMAIL";
                        "Parked VMail".into()
                    }
                    "SMU" => {
                        kind = "VMAIL";
                        "Urgent parked VMail".into()
                    }
                    "TME" => format!("Composed: {value}"),
                    "TO" => format!("Recipient: {value}"),
                    "FRM" => format!("Sender: {value}"),
                    "SBJ" => format!("Subject: {value}"),
                    "MSG" => value.replace('«', "<").replace('»', ">"),
                    "U" => "Urgent".into(),
                    "SMR" => {
                        kind = "VMAIL";
                        "VMail acknowledged".into()
                    }
                    "SMJ" => "VMail declined".into(),
                    "SMF" => "VMail delivery failed".into(),
                    "SF" | "SFM" => {
                        kind = "FILE";
                        format!(
                            "{} offer: {value}",
                            if name == "SFM" {
                                "VMail attachment"
                            } else {
                                "File"
                            }
                        )
                    }
                    "SFB" => {
                        kind = "FILE";
                        "File data received (raw payload in details)".into()
                    }
                    "SFRD" => "Ready to receive file".into(),
                    "SFOK" => "File received successfully".into(),
                    "SFAB" => "File transfer aborted".into(),
                    "SFFA" => "File checksum failed".into(),
                    "BLR" => "Requests BBS file listing".into(),
                    "BL" => format!("BBS listing: {value}"),
                    "BG" => format!("Requests BBS file: {value}"),
                    "BLJ" => "BBS listing declined".into(),
                    "EC" => "EmComm check-in request".into(),
                    "EGA" => "Requests email gateway address".into(),
                    "EJ" => "Email gateway declined delivery".into(),
                    "ER" => "Email sent by gateway".into(),
                    "EF" => "Email gateway delivery failed".into(),
                    "CCR" => "Requests cluster stations".into(),
                    "CC" => format!("Cluster stations: {value}"),
                    "CCE" => "Cluster list complete".into(),
                    "CIR" => "Requests cluster instances".into(),
                    "CM" => "Relayed cluster message".into(),
                    "P" => format!("HamPlay game invitation: {value}"),
                    "PM" => format!("HamPlay move: {value}"),
                    "PR" => "HamPlay accepted".into(),
                    "PJ" => "HamPlay declined".into(),
                    "PA" => "HamPlay ended".into(),
                    "PE" => "HamPlay rematch requested".into(),
                    "AIJ" => "AI request declined".into(),
                    "AIE" => "AI gateway error".into(),
                    "AIL" => "AI rate limit reached".into(),
                    "DISAI" => "AI service disabled".into(),
                    "ACIE" | "SAFIE" => "AI response".into(),
                    "C" => format!("Reply to message {value}"),
                    _ if name.starts_with('R') && name[1..].parse::<i32>().is_ok() => {
                        format!("Signal report: {} dB", &name[1..])
                    }
                    _ => {
                        unknown = true;
                        format!("Unrecognized tag <{tag}>")
                    }
                };
                notes.push(note);
                String::new()
            })
            .replace("&IT&", "")
            .replace("//n", "\n");
        if kind == "FILE" && raw.contains("<SFB>") { /* keep large base64 out of the traffic view */
        } else if !text.trim().is_empty() {
            notes.insert(0, text.trim().to_string());
        }
        if notes.is_empty() {
            notes.push(raw.to_string());
        }
        if kind == "CHAT" && raw.contains('<') && text.trim().is_empty() {
            kind = "INFO";
        }
        if unknown {
            notes.push("Some fields are not yet interpreted".into());
        }
        let mut event = self.event(w, kind, notes.join(" · "));
        event.raw = if w.kind == "broadcast" {
            w.raw.clone()
        } else {
            raw.into()
        };
        // Only identify the actual sender when the message explicitly says 'de CALL'.
        if let Some(rest) = text.rsplit_once("de ").map(|(_, v)| v.trim()) {
            if let Some(call) = callsign_re().find(rest).filter(|m| m.start() == 0) {
                event.from = call.as_str().into();
            }
        }
        event
    }
}

/// Return a complete UTF-8 VarAC message whose prefix counts UTF-16 code units.
fn next_frame(bytes: &[u8]) -> Result<Option<(String, usize)>, &'static str> {
    if bytes.is_empty() {
        return Ok(None);
    }
    if !bytes[0].is_ascii_digit() {
        return Err("length prefix missing");
    }
    let Some(space) = bytes.iter().position(|b| *b == b' ') else {
        return if bytes.len() > 8 {
            Err("invalid length prefix")
        } else {
            Ok(None)
        };
    };
    if space > 8 {
        return Err("length prefix too large");
    }
    let count = std::str::from_utf8(&bytes[..space])
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
        .ok_or("invalid length")?;
    if count > 1_000_000 {
        return Err("message exceeds 1 MB limit");
    }
    let data = &bytes[space + 1..];
    let (text, invalid) = match std::str::from_utf8(data) {
        Ok(s) => (s, false),
        Err(e) => (
            std::str::from_utf8(&data[..e.valid_up_to()]).unwrap(),
            e.error_len().is_some(),
        ),
    };
    let mut units = 0;
    let mut end = 0;
    for c in text.chars() {
        if units == count {
            break;
        }
        units += c.len_utf16();
        end += c.len_utf8();
    }
    if units < count {
        return if invalid {
            Err("invalid UTF-8 / missing audio data")
        } else {
            Ok(None)
        };
    }
    if units != count {
        return Err("invalid UTF-16 boundary");
    }
    // Observed VarAC VMail exception: some declared lengths omit
    // the final closing '>'. Wait if that byte is split across audio blocks.
    if text.starts_with("<SM") && text[..end].rfind('<') > text[..end].rfind('>') {
        match data.get(end) {
            Some(b'>') => end += 1,
            None => return Ok(None),
            _ => {}
        }
    }
    Ok(Some((text[..end].into(), space + 1 + end)))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn wire(kind: &str, text: &str) -> Wire {
        Wire {
            timestamp: 1000.0,
            kind: kind.into(),
            id: "test".into(),
            text: text.into(),
            from: "W5TST".into(),
            to: "ALL".into(),
            raw: text.into(),
            stream_id: "s1".into(),
            payload_hex: String::new(),
            source: String::new(),
            buffer_seconds: 0.0,
            decode_ratio: 0.0,
            telemetry: serde_json::Value::Null,
        }
    }
    #[test]
    fn advanced_beacon_decodes_all_service_flags() {
        let mut p = Parser::default();
        let e = p
            .accept(wire("broadcast", "20CEM10  W5TST      "))
            .remove(0);
        assert_eq!(e.kind, "BEACON");
        assert_eq!(e.from, "W5TST");
        assert!(e.message.contains("Email gateway"));
        assert!(!e.message.contains("EmComm"));
        for mask in 0u8..16 {
            let raw = format!("2A{}EM10  W5TST      ", (b'A' + mask) as char);
            let e = p.accept(wire("broadcast", &raw)).remove(0);
            for (bit, label) in [
                (1, "EmComm"),
                (2, "Email gateway"),
                (4, "AI gateway"),
                (8, "BBS"),
            ] {
                assert_eq!(e.message.contains(label), mask & bit != 0);
            }
            assert!(e.message.contains("Scanning"));
        }
    }
    #[test]
    fn pathfinder_is_passive_and_correlates_only_unique_targets() {
        let mut p = Parser::default();
        let mut req = wire("broadcast", "^K1ABC");
        req.from = "N0ABC".into();
        p.accept(req);
        let mut reply = wire("broadcast", "~45F3");
        reply.to = "N0ABC".into();
        let e = p.accept(reply).remove(0);
        assert!(e.message.contains("K1ABC heard on 20m at -5 dB"));
        let mut reply = wire("broadcast", "~45F3");
        reply.to = "OTHER".into();
        assert!(p.accept(reply)[0].message.contains("target unknown"));
        let mut req = wire("broadcast", "^K2XYZ");
        req.from = "N0ABC".into();
        p.accept(req);
        let mut reply = wire("broadcast", "~45F3");
        reply.to = "N0ABC".into();
        assert!(p.accept(reply)[0].message.contains("target unknown"));
    }
    #[test]
    fn unicode_fragmentation_and_multiple_frames() {
        let message = "Hello 🎵 «73»";
        let encoded = format!("{} {message}5 <SMR>", message.encode_utf16().count());
        for split in 1..encoded.len() {
            let mut p = Parser::default();
            let mut a = wire("stream", "");
            a.payload_hex = encoded.as_bytes()[..split]
                .iter()
                .map(|v| format!("{v:02x}"))
                .collect();
            let mut out = p.accept(a);
            let mut b = wire("stream", "");
            b.payload_hex = encoded.as_bytes()[split..]
                .iter()
                .map(|v| format!("{v:02x}"))
                .collect();
            out.extend(p.accept(b));
            assert_eq!(out.len(), 2, "split {split}");
            assert_eq!(out[0].raw, message);
            assert_eq!(out[1].kind, "VMAIL");
        }
    }
    #[test]
    fn unknown_tags_survive_and_urgent_mail_is_readable() {
        let p = Parser::default();
        let w = wire("stream", "");
        let e = p.message(&w, "<SM><TO:K1ABC><FRM:W5TST><SBJ:Test><MSG:Hello><U>");
        assert_eq!(e.kind, "VMAIL");
        assert!(e.message.contains("Subject: Test"));
        assert!(e.message.contains("Urgent"));
        assert!(p.message(&w, "<FUTURE:42>").message.contains("<FUTURE:42>"));
    }
    #[test]
    fn vmail_length_exception_and_qsy_frequency() {
        let mail = "<SM><MSG:Hello>";
        let bytes = format!("{} {mail}5 <SMR>", mail.len() - 1);
        let (message, consumed) = next_frame(bytes.as_bytes()).unwrap().unwrap();
        assert_eq!(message, mail);
        assert_eq!(
            next_frame(&bytes.as_bytes()[consumed..])
                .unwrap()
                .unwrap()
                .0,
            "<SMR>"
        );
        let p = Parser::default();
        let e = p.message(&wire("stream", ""), "<QSYF>14106500</QSYF>");
        assert_eq!(e.message, "Requests QSY to 14106500 Hz");
        // An invalid later frame must not discard an earlier complete message.
        assert_eq!(next_frame(b"5 hello\xff").unwrap().unwrap().0, "hello");
    }
}
