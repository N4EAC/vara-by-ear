//! Audio peak meter in dBFS, with fast attack, gentle release and a peak hold.
use egui::{Align2, Color32, FontId, Rect, Sense, Stroke, Vec2};
use std::time::Instant;

pub struct InputMeter {
    db: f32,
    target: f32,
    pending: f32,
    peak: f32,
    hold: f32,
    clip: f32,
    received: Option<Instant>,
}
impl Default for InputMeter {
    fn default() -> Self {
        Self {
            db: -60.0,
            target: -60.0,
            pending: -60.0,
            peak: -60.0,
            hold: 0.0,
            clip: 0.0,
            received: None,
        }
    }
}
fn dbfs(amplitude: f32) -> f32 {
    if !amplitude.is_finite() {
        return -60.0;
    }
    (20.0 * amplitude.abs().max(0.001).log10()).clamp(-60.0, 0.0)
}
impl InputMeter {
    pub fn observe(&mut self, amplitude: f32) {
        self.target = dbfs(amplitude);
        self.pending = self.pending.max(self.target);
        self.received = Some(Instant::now());
        if amplitude >= 0.99 {
            self.clip = 1.0;
        }
    }
    pub fn advance(&mut self, dt: f32, running: bool) {
        let dt = dt.clamp(0.001, 0.25);
        let fresh = running
            && self
                .received
                .is_some_and(|t| t.elapsed().as_secs_f32() < 0.2);
        let target = if fresh {
            self.target.max(self.pending)
        } else {
            -60.0
        };
        self.pending = -60.0;
        let tau = if target > self.db { 0.025 } else { 0.30 };
        self.db += (target - self.db) * (1.0 - (-dt / tau).exp());
        if fresh && target >= self.peak {
            self.peak = target;
            self.hold = 0.8;
        } else if self.hold > 0.0 {
            self.hold -= dt;
        } else {
            self.peak = (self.peak - 18.0 * dt).max(self.db);
        }
        self.clip = (self.clip - dt).max(0.0);
    }
    pub fn show(&self, ui: &mut egui::Ui, width: f32) {
        let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 23.0), Sense::hover());
        let p = ui.painter();
        p.rect_filled(rect, 3.0, Color32::from_rgb(8, 15, 23));
        let fraction = ((self.db + 60.0) / 60.0).clamp(0.0, 1.0);
        let bar = Rect::from_min_size(
            rect.left_top(),
            Vec2::new(rect.width() * fraction, rect.height()),
        );
        let color = if self.clip > 0.0 {
            Color32::from_rgb(185, 55, 52)
        } else if self.db > -6.0 {
            Color32::from_rgb(125, 107, 28)
        } else {
            Color32::from_rgb(20, 98, 99)
        };
        p.rect_filled(bar, 3.0, color);
        for n in 1..6 {
            let x = rect.left() + rect.width() * n as f32 / 6.0;
            p.line_segment(
                [
                    egui::pos2(x, rect.bottom() - 4.0),
                    egui::pos2(x, rect.bottom()),
                ],
                Stroke::new(1.0_f32, Color32::GRAY),
            );
        }
        let x = rect.left() + rect.width() * ((self.peak + 60.0) / 60.0).clamp(0.0, 1.0);
        p.line_segment(
            [egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())],
            Stroke::new(1.5_f32, Color32::from_rgb(114, 224, 169)),
        );
        let label = if self.clip > 0.0 {
            "RX CLIP".into()
        } else if self.db < -59.0 {
            "RX — dBFS".into()
        } else {
            format!("RX {:.0} dBFS", self.db)
        };
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::ProgressIndicator, ui.is_enabled(), &label)
        });
        p.text(
            rect.center(),
            Align2::CENTER_CENTER,
            label,
            FontId::monospace(11.0),
            Color32::from_rgb(218, 233, 240),
        );
        response.on_hover_text("Input peak level, −60 to 0 dBFS. Line: held peak. Fast attack, slow release; clipping is held for one second.");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quiet_audio_is_visible_and_stopped_audio_decays() {
        let mut meter = InputMeter::default();
        meter.observe(0.01);
        meter.advance(0.1, true);
        assert!((meter.db + 40.0).abs() < 1.0);
        assert!((meter.peak + 40.0).abs() < 0.01);
        for _ in 0..30 {
            meter.advance(0.1, false);
        }
        assert!(meter.db < -59.0);
    }
    #[test]
    fn short_peak_and_clipping_survive_until_the_next_paint() {
        let mut meter = InputMeter::default();
        meter.observe(1.0);
        meter.observe(0.01);
        meter.advance(0.033, true);
        assert_eq!(meter.peak, 0.0);
        assert!(meter.clip > 0.9);
        assert!(meter.db > -20.0);
        assert_eq!(dbfs(f32::NAN), -60.0);
    }
}
