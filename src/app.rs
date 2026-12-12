use crate::{
    audio::{self, Message, Session},
    model::{Event, Settings},
    protocol::{callsign_re, Parser},
    signals::SignalDesk,
    store::{self, Store},
};
use egui::{Color32, FontFamily, FontId, RichText};
use std::{
    collections::{HashMap, VecDeque},
    sync::{atomic::Ordering, mpsc},
    time::Duration,
};

pub struct App {
    settings: Settings,
    store: Option<Store>,
    events: VecDeque<Event>,
    parser: Parser,
    session: Option<Session>,
    receiver: mpsc::Receiver<Message>,
    sender: mpsc::Sender<Message>,
    devices: Vec<String>,
    devices_requested: bool,
    status: String,
    log_error: Option<String>,
    rx_error: Option<String>,
    meter: crate::meter::InputMeter,
    rx_buffer_seconds: f64,
    decode_ratio: f64,
    follow: bool,
    filter: String,
    type_filter: String,
    show_frames: bool,
    appearance_open: bool,
    audio_open: bool,
    selected: Option<Event>,
    received: usize,
    signals: SignalDesk,
    traffic_layout: HashMap<String, std::sync::Arc<egui::Galley>>,
    traffic_width: f32,
}
impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let settings = store::load_settings();
        let (store, error) = match Store::open() {
            Ok(s) => (Some(s), None),
            Err(e) => (None, Some(e)),
        };
        let events: VecDeque<Event> = store
            .as_ref()
            .and_then(|s| s.recent().ok())
            .unwrap_or_default()
            .into();
        let received = events.len();
        let (sender, receiver) = mpsc::channel();
        let mut app = Self {
            settings,
            store,
            events,
            parser: Parser::default(),
            session: None,
            receiver,
            sender,
            devices: Vec::new(),
            devices_requested: false,
            status: "Ready · receive only".into(),
            log_error: error,
            rx_error: None,
            meter: crate::meter::InputMeter::default(),
            rx_buffer_seconds: 0.0,
            decode_ratio: 0.0,
            follow: true,
            filter: String::new(),
            type_filter: "All types".into(),
            show_frames: false,
            appearance_open: false,
            audio_open: false,
            selected: None,
            received,
            signals: SignalDesk::default(),
            traffic_layout: HashMap::new(),
            traffic_width: 0.0,
        };
        app.apply_style(&cc.egui_ctx);
        app
    }
    fn apply_style(&mut self, ctx: &egui::Context) {
        self.traffic_layout.clear();
        let mut fonts = egui::FontDefinitions::default();
        let path = &self.settings.appearance.font_path;
        if !path.is_empty() {
            match std::fs::read(path) {
                Ok(bytes) => {
                    fonts.font_data.insert(
                        "custom-mono".into(),
                        egui::FontData::from_owned(bytes).into(),
                    );
                    fonts
                        .families
                        .entry(FontFamily::Monospace)
                        .or_default()
                        .insert(0, "custom-mono".into());
                }
                Err(e) => self.status = format!("Cannot load font: {e}"),
            }
        }
        ctx.set_fonts(fonts);
        let mut style = (*ctx.style()).clone();
        for font in style.text_styles.values_mut() {
            *font = FontId::new(self.settings.appearance.size, FontFamily::Monospace);
        }
        style.spacing.item_spacing = egui::vec2(7.0, 5.0);
        style.visuals = egui::Visuals::dark();
        style.visuals.panel_fill = self.settings.appearance.background;
        style.visuals.window_fill = self.settings.appearance.background;
        ctx.set_style(style);
    }
    fn save(&mut self) {
        if let Err(e) = store::save_settings(&self.settings) {
            self.status = format!("Settings could not be saved: {e}");
        }
    }
    fn push(&mut self, mut event: Event) {
        if event.source.is_empty() {
            event.source = self.source_name();
        }
        if let Some(store) = &self.store {
            if let Err(e) = store.append(&event) {
                self.log_error = Some(e);
            }
        }
        self.received += 1;
        self.events.push_back(event);
        while self.events.len() > 10000 {
            if let Some(expired) = self.events.pop_front() {
                self.traffic_layout.remove(&expired.id);
            }
        }
    }
    fn source_name(&self) -> String {
        match self.settings.rx.mode.as_str() {
            "Browser / app" => self.settings.rx.browser_bundle.clone(),
            "Input device" => {
                if self.settings.rx.device.is_empty() {
                    "Default input".into()
                } else {
                    self.settings.rx.device.clone()
                }
            }
            "Recording" => self.settings.rx.file.clone(),
            _ => "System audio".into(),
        }
    }
    fn running(&self) -> bool {
        self.session
            .as_ref()
            .is_some_and(|s| s.running.load(Ordering::Relaxed))
    }
    fn start(&mut self) {
        if self.running() {
            return;
        }
        self.save();
        self.rx_error = None;
        self.rx_buffer_seconds = 0.0;
        self.decode_ratio = 0.0;
        self.parser = Parser::default();
        self.signals = SignalDesk::default();
        self.meter = crate::meter::InputMeter::default();
        self.session = Some(audio::start(self.settings.rx.clone(), self.sender.clone()));
        self.status = "Starting receiver…".into();
        self.push(Event::system(format!("RX started: {}", self.source_name())));
    }
    fn poll(&mut self) {
        for _ in 0..500 {
            let Ok(message) = self.receiver.try_recv() else {
                break;
            };
            match message {
                Message::Wire(w) => {
                    if matches!(
                        w.kind.as_str(),
                        "signal" | "frame_info" | "seed_scores" | "seed_status" | "decode_stage"
                    ) {
                        let recording = self.settings.rx.mode == "Recording" && w.kind == "signal";
                        self.signals.ingest(&w.kind, w.telemetry, w.timestamp);
                        if recording {
                            self.meter.observe(self.signals.input_level());
                        }
                        continue;
                    }
                    if w.kind == "buffer" {
                        self.rx_buffer_seconds = w.buffer_seconds;
                        self.decode_ratio = w.decode_ratio;
                        continue;
                    }
                    if w.kind == "status" || w.kind == "seeds" {
                        self.status = w.text.clone();
                    }
                    for event in self.parser.accept(*w) {
                        self.push(event);
                    }
                }
                Message::Status(s) => {
                    if s == "Stopped" {
                        for event in self.parser.finish() {
                            self.push(event);
                        }
                    }
                    self.status = s;
                }
                Message::Error(s) => {
                    self.rx_error = Some(s.clone());
                    self.status = s.clone();
                    let mut event = Event::system(s);
                    event.kind = "ERROR".into();
                    self.push(event);
                }
                Message::Level(level) => self.meter.observe(level),
                Message::Devices(devices) => self.devices = devices,
            }
        }
    }
    fn appearance(&mut self, ctx: &egui::Context) {
        let mut open = self.appearance_open;
        let mut apply = false;
        egui::Window::new("Appearance")
            .open(&mut open)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label("Monospaced font and traffic colors");
                ui.horizontal(|ui| {
                    ui.label("Font size");
                    apply |= ui
                        .add(
                            egui::Slider::new(&mut self.settings.appearance.size, 10.0..=24.0)
                                .suffix(" pt"),
                        )
                        .changed();
                });
                ui.horizontal(|ui| {
                    ui.label(if self.settings.appearance.font_path.is_empty() {
                        "Built-in monospace"
                    } else {
                        &self.settings.appearance.font_path
                    });
                    if ui.button("Choose TTF/OTF…").clicked() {
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("Fonts", &["ttf", "otf"])
                            .pick_file()
                        {
                            self.settings.appearance.font_path = path.to_string_lossy().into();
                            apply = true;
                        }
                    }
                });
                egui::Grid::new("colors").num_columns(2).show(ui, |ui| {
                    let a = &mut self.settings.appearance;
                    for (label, color) in [
                        ("Background", &mut a.background),
                        ("Callsigns", &mut a.callsign),
                        ("Chat / broadcasts", &mut a.chat),
                        ("Beacons", &mut a.beacon),
                        ("CQ", &mut a.cq),
                        ("Pathfinder", &mut a.path),
                        ("VMail / files", &mut a.mail),
                        ("System / controls", &mut a.system),
                        ("Warnings / unknown", &mut a.warning),
                    ] {
                        ui.label(label);
                        apply |= ui.color_edit_button_srgba(color).changed();
                        ui.end_row();
                    }
                });
                ui.separator();
                ui.label(self.rich(
                    "W5TST · BEACON · EM10 · Email gateway",
                    self.settings.appearance.beacon,
                ));
                ui.label(self.rich(
                    "K1ABC · CHAT · Good afternoon!",
                    self.settings.appearance.chat,
                ));
                if ui.button("Reset defaults").clicked() {
                    self.settings.appearance = Default::default();
                    apply = true;
                }
            });
        self.appearance_open = open;
        if apply {
            self.apply_style(ctx);
            self.save();
        }
    }
    fn audio_setup(&mut self, ctx: &egui::Context) {
        if !self.devices_requested && self.settings.rx.mode == "Input device" {
            self.devices_requested = true;
            audio::request_devices(self.sender.clone());
        }
        let mut open = self.audio_open;
        let running = self.running();
        egui::Window::new("Audio RX setup").open(&mut open).default_width(490.0).show(ctx,|ui| {
            ui.label("Select the audio to decode. All sources are input only.");
            ui.add_enabled_ui(!running,|ui| {
                egui::ComboBox::from_label("Source").selected_text(&self.settings.rx.mode).show_ui(ui,|ui| {
                    for mode in ["Input device","Browser / app","System audio","Recording"] {ui.selectable_value(&mut self.settings.rx.mode,mode.into(),mode);}
                });
                match self.settings.rx.mode.as_str() {
                    "Input device"=>{
                        egui::ComboBox::from_label("Input").selected_text(if self.settings.rx.device.is_empty(){"Default input"}else{&self.settings.rx.device}).show_ui(ui,|ui| {
                            ui.selectable_value(&mut self.settings.rx.device,String::new(),"Default input");
                            for device in &self.devices {ui.selectable_value(&mut self.settings.rx.device,device.clone(),device);}
                        });
                        ui.horizontal(|ui| {ui.label("Channel (0 = left, 1 = right)");ui.add(egui::DragValue::new(&mut self.settings.rx.channel).range(0..=63));});
                        if ui.button("Refresh devices").clicked(){audio::request_devices(self.sender.clone());}
                    }
                    "Browser / app"=>{
                        ui.horizontal(|ui| {ui.label("App bundle ID");ui.text_edit_singleline(&mut self.settings.rx.browser_bundle);});
                        ui.horizontal(|ui| {for (label,bundle) in [("Safari","com.apple.Safari"),("Chrome","com.google.Chrome"),("Firefox","org.mozilla.firefox")] {if ui.button(label).clicked(){self.settings.rx.browser_bundle=bundle.into();}}});
                        ui.label("Captures the selected application's audio across its tabs.");
                    }
                    "Recording"=>{
                        ui.text_edit_singleline(&mut self.settings.rx.file);
                        if ui.button("Choose recording…").clicked(){if let Some(p)=rfd::FileDialog::new().add_filter("Audio",&["wav","flac","aiff","ogg"]).pick_file(){self.settings.rx.file=p.to_string_lossy().into();}}
                        if ui.button("Use bundled sample.flac").clicked(){self.settings.rx.file=audio::resources().join("sample.flac").to_string_lossy().into();}
                        ui.checkbox(&mut self.settings.rx.realtime_file,"Replay at real time (live signal displays)");
                    }
                    _=>{ui.label("Captures system playback audio.");}
                }
                if matches!(self.settings.rx.mode.as_str(),"Browser / app"|"System audio") {
                    ui.label("Uses audio-only Core Audio capture inside this app.\nmacOS may ask for System Audio Recording permission once.\nScreen Recording permission is not used.");
                }
                ui.separator();
                egui::ComboBox::from_label("VARA HF bandwidth").selected_text(&self.settings.rx.bandwidth).show_ui(ui,|ui| {
                    for bw in ["500","2300","2750","500,2300,2750"] {ui.selectable_value(&mut self.settings.rx.bandwidth,bw.into(),bw);}
                });
                ui.horizontal(|ui|{ui.label("Decode window");ui.add(egui::Slider::new(&mut self.settings.rx.window,16.0..=48.0).suffix(" s"));});
                ui.label("USB receiver audio, signal centered on 1500 Hz.\nWider searches increase CPU use and decode delay.");
                ui.collapsing("Decoder configuration",|ui| {
                    ui.label("Python interpreter (blank = bundled runtime or project .venv)");ui.text_edit_singleline(&mut self.settings.rx.python);
                    ui.label("Optional seeds: TABLE,WHITENING (hex)");ui.text_edit_singleline(&mut self.settings.rx.seeds);
                    ui.checkbox(&mut self.settings.rx.relearn_seeds,"Relearn seeds from received audio").on_hover_text("Ignores the cached seeds at the next Start RX, showing actual candidate scores while learning.");
                });
            });
            if running {ui.label("Stop RX to change the audio source.");}
            self.meter.show(ui, ui.available_width());
            if ui.button("Save settings").clicked(){self.save();}
        });
        self.audio_open = open;
    }
    fn rich(&self, text: &str, color: Color32) -> egui::text::LayoutJob {
        rich_text(&self.settings.appearance, text, color)
    }
}
impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll();
        let running = self.running();
        let dt = ctx.input(|i| i.stable_dt);
        self.meter.advance(dt, running);
        self.signals.animate(dt);
        ctx.request_repaint_after(Duration::from_millis(if running { 33 } else { 100 }));
        egui::TopBottomPanel::top("toolbar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("VARA by Ear").strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.colored_label(self.settings.appearance.beacon, "RECEIVE ONLY");
                });
            });
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(!self.running(), egui::Button::new("Start RX"))
                    .clicked()
                {
                    self.start();
                }
                if ui
                    .add_enabled(self.running(), egui::Button::new("Stop RX"))
                    .clicked()
                {
                    if let Some(s) = &self.session {
                        s.stop();
                    }
                    self.push(Event::system("RX stopped by operator"));
                }
                if ui.button("Audio RX…").clicked() {
                    self.audio_open = true;
                }
                if ui.button("Appearance…").clicked() {
                    self.appearance_open = true;
                }
                if ui
                    .selectable_label(self.settings.panels.visible, "Live signals")
                    .clicked()
                {
                    self.settings.panels.visible = !self.settings.panels.visible;
                    self.save();
                }
                if ui.button("Export log…").clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .set_file_name("vara-traffic.jsonl")
                        .save_file()
                    {
                        if let Some(s) = &self.store {
                            match s.export(&path) {
                                Ok(()) => self.status = format!("Exported {}", path.display()),
                                Err(e) => self.log_error = Some(e),
                            }
                        }
                    }
                }
                if ui.button("Open logs").clicked() {
                    if let Some(s) = &self.store {
                        let _ = std::process::Command::new("open").arg(&s.directory).spawn();
                    }
                }
            });
            ui.horizontal(|ui| {
                let source = self.source_name();
                let label = if self.settings.rx.mode == "Recording" {
                    std::path::Path::new(&source)
                        .file_name()
                        .map(|p| p.to_string_lossy().into_owned())
                        .unwrap_or_else(|| source.clone())
                } else {
                    source.clone()
                };
                ui.add_sized(
                    [ui.available_width() - 130.0, 20.0],
                    egui::Label::new(format!("Source: {label}")).truncate(),
                )
                .on_hover_text(source);
                self.meter.show(ui, 120.0);
            });
        });
        egui::TopBottomPanel::bottom("status").show(ctx, |ui| {
            ui.horizontal(|ui| {
                egui::ComboBox::from_id_salt("type")
                    .selected_text(&self.type_filter)
                    .width(100.0)
                    .show_ui(ui, |ui| {
                        for kind in [
                            "All types",
                            "BEACON",
                            "CQ",
                            "PATH",
                            "CHAT",
                            "INFO",
                            "VMAIL",
                            "FILE",
                            "BROADCAST",
                            "SYSTEM",
                            "WARNING",
                            "ERROR",
                        ] {
                            ui.selectable_value(&mut self.type_filter, kind.into(), kind);
                        }
                    });
                ui.add(
                    egui::TextEdit::singleline(&mut self.filter)
                        .hint_text("Filter callsign / text")
                        .desired_width(175.0),
                );
                ui.checkbox(&mut self.show_frames, "Frames");
                ui.checkbox(&mut self.follow, "Follow");
                if ui
                    .button("Clear screen")
                    .on_hover_text("Clears visible traffic; reception and disk logging continue")
                    .clicked()
                {
                    self.events.clear();
                    self.traffic_layout.clear();
                    self.selected = None;
                }
            });
            if let Some(error) = &self.log_error {
                ui.colored_label(
                    self.settings.appearance.warning,
                    format!("LOGGING ERROR: {error}"),
                );
            }
            if let Some(error) = &self.rx_error {
                ui.colored_label(
                    self.settings.appearance.warning,
                    format!("RX ERROR: {error}"),
                );
            }
            ui.horizontal(|ui| {
                ui.colored_label(
                    if self.log_error.is_none() {
                        self.settings.appearance.beacon
                    } else {
                        self.settings.appearance.warning
                    },
                    if self.log_error.is_none() {
                        "● Logging"
                    } else {
                        "● Log error"
                    },
                );
                ui.label(format!(
                    "{} events · Buffer {:.1}s · DSP {:.2}×",
                    self.received, self.rx_buffer_seconds, self.decode_ratio
                ));
                ui.add(egui::Label::new(&self.status).truncate())
                    .on_hover_text(&self.status);
            });
        });
        if let Some(event) = self.selected.clone() {
            egui::TopBottomPanel::bottom("details")
                .resizable(true)
                .default_height(140.0)
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(format!(
                            "{} UTC · {} · {}",
                            event.clock(),
                            event.kind,
                            event.source
                        ));
                        if ui.button("Close details").clicked() {
                            self.selected = None;
                        }
                    });
                    egui::ScrollArea::vertical()
                        .max_height(200.0)
                        .show(ui, |ui| {
                            ui.label(
                                self.rich(
                                    &event.message,
                                    self.settings.appearance.color(&event.kind),
                                ),
                            );
                            ui.label("Original received payload / frame:");
                            let mut raw = event.raw.clone();
                            ui.add(
                                egui::TextEdit::multiline(&mut raw)
                                    .font(egui::TextStyle::Monospace)
                                    .desired_width(f32::INFINITY)
                                    .interactive(false),
                            );
                        });
                });
        }
        if self.settings.panels.visible {
            let running = self.running();
            let mut changed = false;
            egui::TopBottomPanel::top("live-signal-desk")
                .resizable(true)
                .default_height(340.0)
                .min_height(315.0)
                .max_height(440.0)
                .show(ctx, |ui| {
                    changed = self.signals.dashboard(
                        ui,
                        &mut self.settings.panels,
                        &self.settings.appearance,
                        running,
                    );
                });
            if changed {
                self.save();
            }
        }
        if self.settings.panels.frames {
            egui::SidePanel::right("live-frame-monitor")
                .resizable(true)
                .default_width(275.0)
                .width_range(235.0..=420.0)
                .show(ctx, |ui| {
                    if let Some(frame) = self.signals.monitor(ui, &self.settings.appearance) {
                        self.selected = Some(frame.event());
                    }
                });
        }
        egui::CentralPanel::default().show(ctx, |ui| {
            let cell = self.settings.appearance.size * 0.61;
            let widths = [cell * 9.0, cell * 9.0, cell * 12.0, cell * 12.0];
            ui.horizontal(|ui| {
                for (title, width) in ["UTC", "TYPE", "FROM", "TO"].into_iter().zip(widths) {
                    ui.add_sized(
                        [width, 20.0],
                        egui::Label::new(
                            RichText::new(title).color(self.settings.appearance.system),
                        )
                        .truncate(),
                    );
                }
                ui.label(RichText::new("MESSAGE").color(self.settings.appearance.system));
            });
            ui.separator();
            let needle = self.filter.to_lowercase();
            let visible: Vec<_> = self
                .events
                .iter()
                .filter(|e| {
                    (self.show_frames || !matches!(e.kind.as_str(), "FRAME" | "CONTROL"))
                        && (self.type_filter == "All types" || self.type_filter == e.kind)
                        && (needle.is_empty()
                            || format!("{} {} {}", e.from, e.to, e.message)
                                .to_lowercase()
                                .contains(&needle))
                })
                .collect();
            if visible.is_empty() {
                ui.label("Waiting for received traffic. Choose an audio source, then Start RX.");
            }
            let min_height = self.settings.appearance.size + 8.0;
            let mut selected = None;
            let scroll = egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .stick_to_bottom(self.follow)
                .show_viewport(ui, |ui, viewport| {
                    let spacing = ui.spacing().item_spacing;
                    let message_width =
                        (ui.available_width() - widths.iter().sum::<f32>() - spacing.x * 4.0)
                            .max(1.0)
                            .floor();
                    if self.traffic_width != message_width {
                        self.traffic_layout.clear();
                        self.traffic_width = message_width;
                    }
                    // Cache measured wrapped layouts, then paint only rows in the viewport.
                    // Unlike fixed-height show_rows, this preserves complete multi-line text.
                    let mut offsets = Vec::with_capacity(visible.len() + 1);
                    offsets.push(0.0);
                    for event in &visible {
                        if !self.traffic_layout.contains_key(&event.id) {
                            let mut job = rich_text(
                                &self.settings.appearance,
                                &event.message,
                                self.settings.appearance.color(&event.kind),
                            );
                            job.wrap.max_width = message_width;
                            let galley = ui.fonts(|fonts| fonts.layout_job(job));
                            self.traffic_layout.insert(event.id.clone(), galley);
                        }
                        let height = self.traffic_layout[&event.id].size().y.max(min_height);
                        offsets.push(offsets.last().unwrap() + height + spacing.y);
                    }
                    let total = (offsets.last().copied().unwrap_or(0.0) - spacing.y).max(0.0);
                    ui.set_height(total);
                    let first = offsets
                        .partition_point(|y| *y < viewport.min.y)
                        .saturating_sub(1);
                    let end = offsets
                        .partition_point(|y| *y <= viewport.max.y)
                        .min(visible.len());
                    let origin = ui.max_rect().left_top();
                    for index in first..end {
                        let event = visible[index];
                        let color = self.settings.appearance.color(&event.kind);
                        let rect = egui::Rect::from_min_size(
                            origin + egui::vec2(0.0, offsets[index]),
                            egui::vec2(
                                ui.available_width(),
                                offsets[index + 1] - offsets[index] - spacing.y,
                            ),
                        );
                        ui.push_id(&event.id, |ui| {
                            ui.allocate_new_ui(
                                egui::UiBuilder::new()
                                    .max_rect(rect)
                                    .layout(egui::Layout::left_to_right(egui::Align::Min)),
                                |ui| {
                                    for ((text, width), color) in [
                                        event.clock(),
                                        event.kind.clone(),
                                        event.from.clone(),
                                        event.to.clone(),
                                    ]
                                    .into_iter()
                                    .zip(widths)
                                    .zip([
                                        color,
                                        color,
                                        self.settings.appearance.callsign,
                                        self.settings.appearance.callsign,
                                    ]) {
                                        if ui
                                            .add_sized(
                                                [width, min_height],
                                                egui::Label::new(RichText::new(text).color(color))
                                                    .truncate()
                                                    .sense(egui::Sense::click()),
                                            )
                                            .clicked()
                                        {
                                            selected = Some(event.clone());
                                        }
                                    }
                                    if ui
                                        .add(
                                            egui::Label::new(
                                                self.traffic_layout[&event.id].clone(),
                                            )
                                            .sense(egui::Sense::click()),
                                        )
                                        .on_hover_text(
                                            "Click to inspect the original received payload",
                                        )
                                        .clicked()
                                    {
                                        selected = Some(event.clone());
                                    }
                                },
                            );
                        });
                    }
                });
            if selected.is_some() {
                self.selected = selected;
            }
            if scroll
                .inner_rect
                .contains(ctx.pointer_hover_pos().unwrap_or_default())
                && ctx.input(|i| i.smooth_scroll_delta.y > 0.0)
            {
                self.follow = false;
            }
        });
        if self.appearance_open {
            self.appearance(ctx);
        }
        if self.audio_open {
            self.audio_setup(ctx);
        }
    }
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Some(s) = &self.session {
            s.stop();
        }
        self.save();
    }
}

fn rich_text(
    appearance: &crate::model::Appearance,
    text: &str,
    color: Color32,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    let font = FontId::new(appearance.size, FontFamily::Monospace);
    let mut at = 0;
    for found in callsign_re().find_iter(text) {
        let token = found.as_str().as_bytes();
        // Six-character Maidenhead locators can resemble callsigns.
        if token.len() == 6
            && token[0..2].iter().all(|b| (b'A'..=b'R').contains(b))
            && token[2..4].iter().all(u8::is_ascii_digit)
            && token[4..6].iter().all(|b| (b'A'..=b'X').contains(b))
        {
            continue;
        }
        job.append(
            &text[at..found.start()],
            0.0,
            egui::TextFormat {
                font_id: font.clone(),
                color,
                ..Default::default()
            },
        );
        job.append(
            found.as_str(),
            0.0,
            egui::TextFormat {
                font_id: font.clone(),
                color: appearance.callsign,
                ..Default::default()
            },
        );
        at = found.end();
    }
    job.append(
        &text[at..],
        0.0,
        egui::TextFormat {
            font_id: font,
            color,
            ..Default::default()
        },
    );
    job
}
