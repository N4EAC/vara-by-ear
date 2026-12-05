//! Live, bounded signal views. These only consume telemetry; they never control the receiver.
use crate::model::{Appearance, Event};
use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, TextureHandle, Vec2};
use serde::{Deserialize, Serialize};
use std::{collections::VecDeque, time::Instant};

const CYAN: Color32 = Color32::from_rgb(105, 207, 255);
const GREEN: Color32 = Color32::from_rgb(115, 220, 157);
const MUTED: Color32 = Color32::from_rgb(142, 160, 180);
const GRID: Color32 = Color32::from_rgb(36, 49, 65);
const BACK: Color32 = Color32::from_rgb(10, 16, 24);

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PanelSettings {
    pub visible: bool,
    pub frames: bool,
    pub zoom: usize,
    pub floor: f32,
    pub range: f32,
}
impl Default for PanelSettings {
    fn default() -> Self {
        Self {
            visible: true,
            frames: true,
            zoom: 0,
            floor: -95.0,
            range: 70.0,
        }
    }
}

#[derive(Clone, Default, Deserialize)]
#[serde(default)]
struct SignalRow {
    audio_time_s: f64,
    max_hz: f32,
    bins_db: Vec<f32>,
    tone_hz: Option<f32>,
    peak_dbfs: f32,
    rms_dbfs: f32,
    level: f32,
    discontinuity: bool,
}
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub struct FrameInfo {
    pub audio_time_s: f64,
    pub frame_kind: String,
    pub bandwidth: Option<u32>,
    pub level: Option<u32>,
    pub duration: f64,
    pub quality: Option<f32>,
    pub quality_label: String,
    pub offset_hz: Option<f32>,
    pub crc_ok: bool,
    pub text: String,
    pub raw: String,
    #[serde(skip)]
    pub timestamp: f64,
}
impl FrameInfo {
    pub fn event(&self) -> Event {
        Event {
            id: format!("inspect-{}", self.timestamp),
            timestamp: self.timestamp,
            kind: "FRAME".into(),
            from: String::new(),
            to: String::new(),
            message: self.text.clone(),
            raw: self.raw.clone(),
            source: "Live frame monitor".into(),
        }
    }
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct SeedScores {
    profile: Vec<f32>,
    histogram: Vec<u32>,
    best: u32,
    candidates: u32,
    level: u32,
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct Stage {
    done: u32,
    total: u32,
    label: String,
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct SeedStatus {
    state: String,
    table: String,
    whitening: String,
}

pub struct SignalDesk {
    rows: VecDeque<SignalRow>,
    frames: VecDeque<FrameInfo>,
    scores: SeedScores,
    stage: Stage,
    seeds: SeedStatus,
    texture: Option<TextureHandle>,
    dirty: bool,
    spectrum_db: Vec<f32>,
    last_signal: Option<Instant>,
    total_frames: usize,
}
impl Default for SignalDesk {
    fn default() -> Self {
        Self {
            rows: VecDeque::new(),
            frames: VecDeque::new(),
            scores: SeedScores::default(),
            stage: Stage::default(),
            seeds: SeedStatus::default(),
            texture: None,
            dirty: true,
            spectrum_db: Vec::new(),
            last_signal: None,
            total_frames: 0,
        }
    }
}

impl SignalDesk {
    pub fn ingest(&mut self, kind: &str, value: serde_json::Value, timestamp: f64) -> bool {
        match kind {
            "signal" => {
                if let Ok(row) = serde_json::from_value::<SignalRow>(value) {
                    if row.bins_db.len() == 320 && row.max_hz > 0.0 {
                        self.rows.push_back(row);
                        while self.rows.len() > 1500 {
                            self.rows.pop_front();
                        }
                        self.last_signal = Some(Instant::now());
                        self.dirty = true;
                    }
                }
            }
            "frame_info" => {
                if let Ok(mut frame) = serde_json::from_value::<FrameInfo>(value) {
                    frame.timestamp = timestamp;
                    self.frames.push_back(frame);
                    self.total_frames += 1;
                    while self.frames.len() > 512 {
                        self.frames.pop_front();
                    }
                }
            }
            "seed_scores" => {
                if let Ok(scores) = serde_json::from_value(value) {
                    self.scores = scores;
                }
            }
            "seed_status" => {
                if let Ok(status) = serde_json::from_value(value) {
                    self.seeds = status;
                }
            }
            "decode_stage" => {
                if let Ok(stage) = serde_json::from_value(value) {
                    self.stage = stage;
                }
            }
            _ => return false,
        }
        true
    }
    pub fn animate(&mut self, dt: f32) {
        if let Some(row) = self.rows.back() {
            if self.spectrum_db.is_empty() || row.discontinuity {
                self.spectrum_db.clone_from(&row.bins_db);
            } else {
                for (shown, measured) in self.spectrum_db.iter_mut().zip(&row.bins_db) {
                    let tau = if measured > shown { 0.035 } else { 0.10 };
                    *shown += (*measured - *shown) * (1.0 - (-dt.clamp(0.001, 0.1) / tau).exp());
                }
            }
        }
    }
    pub fn input_level(&self) -> f32 {
        self.rows.back().map(|r| r.level).unwrap_or(0.0)
    }
    fn now(&self) -> f64 {
        self.rows.back().map(|r| r.audio_time_s).unwrap_or(0.0)
    }
    fn range(&self, settings: &PanelSettings) -> (f32, f32) {
        match settings.zoom {
            1 => (1250.0, 1750.0),
            2 => (350.0, 2650.0),
            3 => (125.0, 2875.0),
            _ => (0.0, self.rows.back().map(|r| r.max_hz).unwrap_or(3200.0)),
        }
    }

    pub fn dashboard(
        &mut self,
        ui: &mut egui::Ui,
        settings: &mut PanelSettings,
        appearance: &Appearance,
        running: bool,
    ) -> bool {
        let mut changed = false;
        ui.horizontal(|ui| {
            ui.strong("SIGNAL DESK");
            let fresh = running
                && self
                    .last_signal
                    .is_some_and(|t| t.elapsed().as_secs_f32() < 2.0);
            ui.colored_label(
                if fresh { GREEN } else { MUTED },
                if fresh {
                    "● LIVE"
                } else if running {
                    "○ WAITING FOR AUDIO"
                } else {
                    "○ STOPPED"
                },
            );
            let before = settings.zoom;
            egui::ComboBox::from_id_salt("signal-range")
                .selected_text(
                    [
                        "Wide · 0–3200 Hz",
                        "500 Hz view",
                        "2300 Hz view",
                        "2750 Hz view",
                    ][settings.zoom.min(3)],
                )
                .show_ui(ui, |ui| {
                    for (i, label) in [
                        "Wide · 0–3200 Hz",
                        "500 Hz view",
                        "2300 Hz view",
                        "2750 Hz view",
                    ]
                    .iter()
                    .enumerate()
                    {
                        ui.selectable_value(&mut settings.zoom, i, *label);
                    }
                })
                .response
                .on_hover_text(
                    "Display range only. The decoder still searches all selected bandwidths.",
                );
            changed |= before != settings.zoom;
            ui.label("Floor");
            changed |= ui
                .add(
                    egui::Slider::new(&mut settings.floor, -120.0..=-30.0)
                        .suffix(" dB")
                        .show_value(false),
                )
                .changed();
            changed |= ui.checkbox(&mut settings.frames, "Frame monitor").changed();
        });
        let (lo, hi) = self.range(settings);
        let left = (ui.available_width() * 0.69).max(420.0);
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                Vec2::new(left, 290.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    title(ui, "WATERFALL", "newest at the bottom · up to 60 s");
                    self.waterfall(ui, settings, lo, hi);
                    title(ui, "SPECTRUM", "dBFS / FFT bin");
                    self.spectrum(ui, settings, lo, hi);
                    ui.columns(2, |columns| {
                        title(
                            &mut columns[0],
                            "TONE TRACE",
                            "strongest detected tone · 30 s",
                        );
                        self.tone(&mut columns[0], lo, hi);
                        title(
                            &mut columns[1],
                            "FRAME TIMELINE",
                            "data / control / callsign · 120 s",
                        );
                        self.timeline(&mut columns[1], appearance);
                    });
                },
            );
            ui.separator();
            ui.vertical(|ui| {
                title(ui, "RECEPTION QUALITY", "latest received frame");
                self.quality(ui, appearance);
                ui.add_space(3.0);
                title(ui, "DECODER", "live progress");
                ui.add(
                    egui::Label::new(if self.stage.label.is_empty() {
                        "Waiting for a decode window"
                    } else {
                        &self.stage.label
                    })
                    .truncate(),
                )
                .on_hover_text(&self.stage.label);
                ui.add(
                    egui::ProgressBar::new(self.stage.done as f32 / self.stage.total.max(1) as f32)
                        .desired_width(ui.available_width())
                        .text(format!("{} / {} stages", self.stage.done, self.stage.total)),
                );
                ui.add_space(4.0);
                title(ui, "SEED SEARCH", "measured candidate scores");
                self.seed_chart(ui);
            });
        });
        if changed {
            self.dirty = true;
        }
        changed
    }
    fn waterfall(&mut self, ui: &mut egui::Ui, settings: &PanelSettings, lo: f32, hi: f32) {
        let height = 600;
        if self.dirty || self.texture.is_none() {
            let mut image = egui::ColorImage::new([320, height], BACK);
            let visible = self.rows.len().min(1500);
            for y in 0..height {
                if visible == 0 {
                    break;
                }
                let index = if visible < height {
                    if y < height - visible {
                        continue;
                    }
                    y - (height - visible)
                } else {
                    y * visible / height
                };
                let row = &self.rows[self.rows.len() - visible + index];
                for x in 0..320 {
                    let frequency = lo + (hi - lo) * x as f32 / 319.0;
                    let bin = (frequency / row.max_hz * 319.0).round().clamp(0.0, 319.0) as usize;
                    image.pixels[y * 320 + x] =
                        heat((row.bins_db[bin] - settings.floor) / settings.range);
                }
                if row.discontinuity {
                    for x in 0..320 {
                        image.pixels[y * 320 + x] = MUTED;
                    }
                }
            }
            if let Some(texture) = self.texture.as_mut() {
                texture.set(image, egui::TextureOptions::LINEAR);
            } else {
                self.texture = Some(ui.ctx().load_texture(
                    "live-waterfall",
                    image,
                    egui::TextureOptions::LINEAR,
                ));
            }
            self.dirty = false;
        }
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 112.0), Sense::hover());
        if let Some(texture) = &self.texture {
            ui.painter().image(
                texture.id(),
                rect,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        center_marker(ui, rect, lo, hi);
        if self.rows.is_empty() {
            empty(ui, rect, "Waiting for input audio");
        }
        if let Some(pointer) = response.hover_pos() {
            let frequency = lo + (pointer.x - rect.left()) / rect.width() * (hi - lo);
            let seconds = self
                .rows
                .front()
                .map(|r| self.now() - r.audio_time_s)
                .unwrap_or(0.0);
            response.on_hover_text(format!(
                "{frequency:.0} Hz · {:.1} s ago",
                seconds * (1.0 - (pointer.y - rect.top()) / rect.height()) as f64
            ));
        }
        frequency_axis(ui, lo, hi);
    }
    fn spectrum(&self, ui: &mut egui::Ui, settings: &PanelSettings, lo: f32, hi: f32) {
        let rect = chart(ui, 58.0);
        grid(ui, rect, 3);
        if let Some(row) = self.rows.back() {
            let points: Vec<_> = self
                .spectrum_db
                .iter()
                .enumerate()
                .filter_map(|(i, db)| {
                    let hz = i as f32 / 319.0 * row.max_hz;
                    (hz >= lo && hz <= hi).then(|| {
                        Pos2::new(
                            rect.left() + (hz - lo) / (hi - lo) * rect.width(),
                            rect.bottom()
                                - ((*db - settings.floor) / settings.range).clamp(0.0, 1.0)
                                    * rect.height(),
                        )
                    })
                })
                .collect();
            if points.len() > 1 {
                ui.painter()
                    .add(egui::Shape::line(points, Stroke::new(1.5_f32, CYAN)));
            }
            ui.painter().text(
                rect.left_top() + Vec2::new(5.0, 3.0),
                Align2::LEFT_TOP,
                format!("peak {:.1} · RMS {:.1} dBFS", row.peak_dbfs, row.rms_dbfs),
                FontId::monospace(10.0),
                MUTED,
            );
        } else {
            empty(ui, rect, "Spectrum appears as audio arrives");
        }
        center_marker(ui, rect, lo, hi);
        frequency_axis(ui, lo, hi);
    }
    fn tone(&self, ui: &mut egui::Ui, lo: f32, hi: f32) {
        let rect = chart(ui, 48.0);
        grid(ui, rect, 2);
        let now = self.now();
        let mut last = None;
        for row in self.rows.iter().filter(|r| now - r.audio_time_s <= 30.0) {
            if let Some(hz) = row.tone_hz.filter(|hz| *hz >= lo && *hz <= hi) {
                let point = Pos2::new(
                    rect.right() - ((now - row.audio_time_s) / 30.0) as f32 * rect.width(),
                    rect.bottom() - (hz - lo) / (hi - lo) * rect.height(),
                );
                if let Some((time, previous)) = last {
                    if row.audio_time_s - time < 0.3 && !row.discontinuity {
                        ui.painter()
                            .line_segment([previous, point], Stroke::new(1.4_f32, GREEN));
                    }
                }
                last = Some((row.audio_time_s, point));
            } else {
                last = None;
            }
        }
        ui.painter().text(
            rect.left_top() + Vec2::splat(4.0),
            Align2::LEFT_TOP,
            self.rows
                .back()
                .and_then(|r| r.tone_hz)
                .map(|hz| format!("{hz:.0} Hz"))
                .unwrap_or_else(|| "No dominant tone".into()),
            FontId::monospace(10.0),
            MUTED,
        );
    }
    fn timeline(&self, ui: &mut egui::Ui, appearance: &Appearance) {
        let rect = chart(ui, 48.0);
        let now = self.now();
        for lane in 1..3 {
            ui.painter().hline(
                rect.x_range(),
                rect.top() + lane as f32 * rect.height() / 3.0,
                Stroke::new(1.0_f32, GRID),
            );
        }
        for frame in &self.frames {
            let end = frame.audio_time_s + frame.duration;
            if end < now - 120.0 || frame.audio_time_s > now {
                continue;
            }
            let lane = match frame.frame_kind.as_str() {
                "data" => 0,
                "control" => 1,
                _ => 2,
            };
            let x = |time: f64| {
                rect.right() - ((now - time) / 120.0).clamp(0.0, 1.0) as f32 * rect.width()
            };
            let item = Rect::from_min_max(
                Pos2::new(x(frame.audio_time_s), rect.top() + lane as f32 * 16.0 + 2.0),
                Pos2::new(
                    x(end).max(x(frame.audio_time_s) + 2.0).min(rect.right()),
                    rect.top() + lane as f32 * 16.0 + 13.0,
                ),
            );
            ui.painter()
                .rect_filled(item, 2.0, frame_color(frame, appearance));
            if ui.rect_contains_pointer(item) {
                egui::show_tooltip_at_pointer(
                    ui.ctx(),
                    ui.layer_id(),
                    egui::Id::new("timeline-frame"),
                    |ui| {
                        ui.label(&frame.text);
                    },
                );
            }
        }
        if self.frames.is_empty() {
            empty(ui, rect, "No decoded frames yet");
        }
    }
    fn quality(&self, ui: &mut egui::Ui, appearance: &Appearance) {
        if let Some(frame) = self.frames.back() {
            ui.horizontal(|ui| {
                ui.colored_label(
                    frame_color(frame, appearance),
                    frame.frame_kind.to_uppercase(),
                );
                ui.label(format!(
                    "{} Hz · L{}",
                    frame
                        .bandwidth
                        .map(|v| v.to_string())
                        .unwrap_or_else(|| "—".into()),
                    frame
                        .level
                        .map(|v| v.to_string())
                        .unwrap_or_else(|| "—".into())
                ));
            });
            ui.horizontal(|ui| {
                ui.label(
                    frame
                        .offset_hz
                        .map(|v| format!("Offset {v:+.1} Hz"))
                        .unwrap_or_else(|| "Offset —".into()),
                );
                ui.colored_label(
                    if frame.crc_ok { GREEN } else { MUTED },
                    if frame.crc_ok { "CRC OK" } else { "CRC —" },
                );
            });
            ui.add(
                egui::ProgressBar::new(frame.quality.unwrap_or(0.0).clamp(0.0, 1.0))
                    .desired_width(ui.available_width())
                    .fill(quality_color(frame.quality))
                    .text(if let Some(quality) = frame.quality {
                        format!("{} · {:.0}%", frame.quality_label, quality * 100.0)
                    } else {
                        "No quality estimate for this frame".into()
                    }),
            );
        } else {
            ui.label("Waiting for the first decoded frame");
            ui.label("Quality and checksum values come from RX.");
        }
        let rect = chart(ui, 22.0);
        let recent: Vec<_> = self
            .frames
            .iter()
            .rev()
            .filter_map(|f| f.quality)
            .take(48)
            .collect();
        for (i, q) in recent.iter().rev().enumerate() {
            let width = rect.width() / 48.0;
            let x = rect.right() - (recent.len() - i) as f32 * width;
            ui.painter().rect_filled(
                Rect::from_min_max(
                    Pos2::new(x, rect.bottom() - q.clamp(0.0, 1.0) * rect.height()),
                    Pos2::new(x + width - 1.0, rect.bottom()),
                ),
                0.0,
                quality_color(Some(*q)),
            );
        }
    }
    fn seed_chart(&self, ui: &mut egui::Ui) {
        let rect = chart(ui, 66.0);
        if self.scores.profile.is_empty() {
            empty(
                ui,
                rect,
                if self.seeds.state == "cached" {
                    "Cached seeds · no search required"
                } else {
                    "Candidate scores appear during learning"
                },
            );
        } else {
            let width = rect.width() / self.scores.profile.len() as f32;
            for (i, score) in self.scores.profile.iter().enumerate() {
                let h = (*score / 24.0).clamp(0.0, 1.0) * rect.height();
                ui.painter().rect_filled(
                    Rect::from_min_max(
                        Pos2::new(rect.left() + i as f32 * width, rect.bottom() - h),
                        Pos2::new(rect.left() + (i + 1) as f32 * width, rect.bottom()),
                    ),
                    0.0,
                    if *score >= self.scores.best as f32 {
                        Color32::from_rgb(255, 125, 180)
                    } else {
                        Color32::from_rgb(77, 119, 150)
                    },
                );
            }
        }
        if !self.scores.profile.is_empty() {
            ui.small(format!(
                "L{} · best {}/24 · {} winners / {}",
                self.scores.level,
                self.scores.best,
                self.scores.candidates,
                self.scores.histogram.iter().sum::<u32>()
            ));
        }
        ui.small(format!(
            "{} · table {} · whitening {}",
            if self.seeds.state.is_empty() {
                "Not initialized"
            } else {
                &self.seeds.state
            },
            if self.seeds.table.is_empty() {
                "—"
            } else {
                &self.seeds.table
            },
            if self.seeds.whitening.is_empty() {
                "—"
            } else {
                &self.seeds.whitening
            }
        ));
    }
    pub fn monitor(&self, ui: &mut egui::Ui, appearance: &Appearance) -> Option<FrameInfo> {
        let mut selected = None;
        ui.horizontal(|ui| {
            ui.strong("FRAME MONITOR");
            ui.weak(self.total_frames.to_string());
        });
        ui.small("Raw receptions · select for full details");
        ui.separator();
        egui::ScrollArea::vertical()
            .stick_to_bottom(true)
            .show_rows(ui, 42.0, self.frames.len(), |ui, range| {
                for i in range {
                    let f = &self.frames[i];
                    let summary = format!(
                        "{}  {:.1}s{}\n{} Hz · L{} · {}",
                        f.frame_kind.to_uppercase(),
                        f.audio_time_s,
                        if f.crc_ok { "  CRC OK" } else { "" },
                        f.bandwidth
                            .map(|v| v.to_string())
                            .unwrap_or_else(|| "—".into()),
                        f.level.map(|v| v.to_string()).unwrap_or_else(|| "—".into()),
                        if f.quality_label.is_empty() {
                            "quality —"
                        } else {
                            &f.quality_label
                        }
                    );
                    let response = ui.add_sized(
                        [ui.available_width(), 42.0],
                        egui::Button::new(
                            egui::RichText::new(summary)
                                .color(frame_color(f, appearance))
                                .size(11.0),
                        )
                        .wrap_mode(egui::TextWrapMode::Truncate),
                    );
                    if response.clicked() {
                        selected = Some(f.clone());
                    }
                    response.on_hover_text(&f.text);
                }
            });
        selected
    }
}

fn title(ui: &mut egui::Ui, name: &str, note: &str) {
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(name).size(10.5).strong().color(MUTED));
        ui.add(egui::Label::new(egui::RichText::new(note).size(9.5).color(MUTED)).truncate());
    });
}
fn chart(ui: &mut egui::Ui, height: f32) -> Rect {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    ui.painter().rect_filled(rect, 3.0, BACK);
    rect
}
fn empty(ui: &egui::Ui, rect: Rect, text: &str) {
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::monospace(10.0),
        MUTED,
    );
}
fn grid(ui: &egui::Ui, rect: Rect, count: usize) {
    for i in 1..count {
        ui.painter().hline(
            rect.x_range(),
            rect.top() + rect.height() * i as f32 / count as f32,
            Stroke::new(1.0_f32, GRID),
        );
    }
}
fn center_marker(ui: &egui::Ui, rect: Rect, lo: f32, hi: f32) {
    if (lo..=hi).contains(&1500.0) {
        let x = rect.left() + (1500.0 - lo) / (hi - lo) * rect.width();
        ui.painter().vline(
            x,
            rect.y_range(),
            Stroke::new(0.6_f32, Color32::from_rgba_unmultiplied(200, 230, 255, 60)),
        );
    }
}
fn frequency_axis(ui: &mut egui::Ui, lo: f32, hi: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 12.0), Sense::hover());
    for i in 0..=4 {
        ui.painter().text(
            Pos2::new(rect.left() + i as f32 / 4.0 * rect.width(), rect.center().y),
            if i == 0 {
                Align2::LEFT_CENTER
            } else if i == 4 {
                Align2::RIGHT_CENTER
            } else {
                Align2::CENTER_CENTER
            },
            format!("{:.0} Hz", lo + (hi - lo) * i as f32 / 4.0),
            FontId::monospace(9.0),
            MUTED,
        );
    }
}
fn frame_color(frame: &FrameInfo, appearance: &Appearance) -> Color32 {
    match frame.frame_kind.as_str() {
        "data" => appearance.beacon,
        "callsign" => appearance.cq,
        "control" => appearance.path,
        _ => appearance.system,
    }
}
fn quality_color(q: Option<f32>) -> Color32 {
    match q {
        Some(q) if q >= 0.9 => GREEN,
        Some(q) if q >= 0.75 => Color32::from_rgb(255, 210, 111),
        Some(_) => Color32::from_rgb(255, 130, 112),
        None => MUTED,
    }
}
fn heat(v: f32) -> Color32 {
    let palette = [
        [10., 16., 24.],
        [20., 43., 78.],
        [24., 104., 157.],
        [69., 196., 207.],
        [128., 227., 167.],
        [255., 212., 112.],
        [255., 120., 143.],
    ];
    let p = v.clamp(0.0, 1.0) * (palette.len() - 1) as f32;
    let i = (p as usize).min(palette.len() - 2);
    let t = p - i as f32;
    Color32::from_rgb(
        (palette[i][0] * (1.0 - t) + palette[i + 1][0] * t) as u8,
        (palette[i][1] * (1.0 - t) + palette[i + 1][1] * t) as u8,
        (palette[i][2] * (1.0 - t) + palette[i + 1][2] * t) as u8,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn live_histories_are_bounded_and_frame_fields_remain_measured() {
        let mut desk = SignalDesk::default();
        for i in 0..1650 {
            desk.ingest("signal",serde_json::json!({"audio_time_s":i as f64/10.0,"max_hz":3200.0,"bins_db":vec![-80.0;320]}),0.0);
            desk.ingest("frame_info",serde_json::json!({"audio_time_s":i,"frame_kind":"data","bandwidth":500,"level":2,"quality":0.875,"crc_ok":true}),i as f64);
        }
        assert_eq!(desk.rows.len(), 1500);
        assert_eq!(desk.frames.len(), 512);
        assert_eq!(desk.frames.back().unwrap().quality, Some(0.875));
        assert_eq!(desk.frames.back().unwrap().offset_hz, None);
        assert!(!desk.ingest("broadcast", serde_json::Value::Null, 0.0));
    }
}
