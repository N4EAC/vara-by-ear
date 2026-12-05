use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Event {
    pub id: String,
    pub timestamp: f64,
    pub kind: String,
    pub from: String,
    pub to: String,
    pub message: String,
    pub raw: String,
    #[serde(default)]
    pub source: String,
}

impl Event {
    pub fn system(message: impl Into<String>) -> Self {
        let timestamp = chrono::Utc::now().timestamp_micros() as f64 / 1e6;
        Self {
            id: format!("system-{timestamp}"),
            timestamp,
            kind: "SYSTEM".into(),
            from: String::new(),
            to: String::new(),
            message: message.into(),
            raw: String::new(),
            source: String::new(),
        }
    }
    pub fn clock(&self) -> String {
        chrono::DateTime::from_timestamp_millis((self.timestamp * 1000.0) as i64)
            .map(|t| t.format("%H:%M:%S").to_string())
            .unwrap_or_default()
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Appearance {
    pub size: f32,
    pub font_path: String,
    pub background: egui::Color32,
    pub callsign: egui::Color32,
    pub chat: egui::Color32,
    pub beacon: egui::Color32,
    pub cq: egui::Color32,
    pub path: egui::Color32,
    pub mail: egui::Color32,
    pub system: egui::Color32,
    pub warning: egui::Color32,
}
impl Default for Appearance {
    fn default() -> Self {
        Self {
            size: 13.0,
            font_path: String::new(),
            background: egui::Color32::from_rgb(17, 21, 27),
            callsign: egui::Color32::from_rgb(107, 207, 255),
            chat: egui::Color32::from_rgb(222, 230, 235),
            beacon: egui::Color32::from_rgb(115, 220, 157),
            cq: egui::Color32::from_rgb(255, 210, 111),
            path: egui::Color32::from_rgb(194, 160, 255),
            mail: egui::Color32::from_rgb(245, 160, 208),
            system: egui::Color32::from_rgb(148, 162, 178),
            warning: egui::Color32::from_rgb(255, 130, 112),
        }
    }
}
impl Appearance {
    pub fn color(&self, kind: &str) -> egui::Color32 {
        match kind {
            "BEACON" => self.beacon,
            "CQ" => self.cq,
            "PATH" => self.path,
            "VMAIL" | "FILE" => self.mail,
            "CHAT" | "INFO" | "BROADCAST" => self.chat,
            "WARNING" | "ERROR" | "UNKNOWN" => self.warning,
            _ => self.system,
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct RxSettings {
    pub mode: String,
    pub device: String,
    pub channel: usize,
    pub browser_bundle: String,
    pub file: String,
    pub python: String,
    pub bandwidth: String,
    pub window: f64,
    pub seeds: String,
    pub realtime_file: bool,
    pub relearn_seeds: bool,
}
impl Default for RxSettings {
    fn default() -> Self {
        Self {
            mode: "Input device".into(),
            device: String::new(),
            channel: 0,
            browser_bundle: "com.apple.Safari".into(),
            file: String::new(),
            python: String::new(),
            bandwidth: "500,2300,2750".into(),
            window: 24.0,
            seeds: String::new(),
            realtime_file: true,
            relearn_seeds: false,
        }
    }
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub appearance: Appearance,
    pub rx: RxSettings,
    pub panels: crate::signals::PanelSettings,
}
