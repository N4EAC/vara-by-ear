mod app;
mod audio;
mod meter;
mod model;
mod process_audio;
mod protocol;
mod signals;
mod store;

fn main() -> eframe::Result<()> {
    // Headless decoder-event inspection also provides an end-to-end verification path.
    if let Some(path) = std::env::args()
        .nth(1)
        .filter(|s| s == "--inspect-events")
        .and_then(|_| std::env::args().nth(2))
    {
        use std::io::BufRead;
        let file = std::fs::File::open(path).expect("Cannot open event recording");
        let mut parser = protocol::Parser::default();
        for (index, line) in std::io::BufReader::new(file).lines().enumerate() {
            let mut wire: protocol::Wire = serde_json::from_str(&line.expect("Cannot read event"))
                .expect("Invalid event JSON");
            wire.id = format!("inspection:{index}");
            if matches!(
                wire.kind.as_str(),
                "signal" | "frame_info" | "decode_stage" | "seed_scores" | "seed_status" | "buffer"
            ) {
                continue;
            }
            for event in parser.accept(wire) {
                println!("{}", serde_json::to_string(&event).unwrap());
            }
        }
        return Ok(());
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("VARA by Ear — Receive only")
            .with_icon(
                eframe::icon_data::from_png_bytes(include_bytes!("../native/AppIcon.png"))
                    .expect("Bundled ear icon must be valid PNG"),
            )
            .with_inner_size([1180.0, 850.0])
            .with_min_inner_size([960.0, 700.0]),
        ..Default::default()
    };
    eframe::run_native(
        "VARA by Ear",
        options,
        Box::new(|cc| Ok(Box::new(app::App::new(cc)))),
    )
}
