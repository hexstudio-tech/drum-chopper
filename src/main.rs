#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod audio;
mod decode;
mod dsp;
mod files;
mod settings;
mod ui;

fn icon() -> Option<egui::IconData> {
    let img = image::load_from_memory(include_bytes!("../assets/icon.png")).ok()?.into_rgba8();
    let (width, height) = img.dimensions();
    Some(egui::IconData { rgba: img.into_raw(), width, height })
}

fn main() -> eframe::Result<()> {
    // DC_SIZE=LxA: dimensione iniziale (per le verifiche)
    let size = std::env::var("DC_SIZE")
        .ok()
        .and_then(|s| {
            let (a, b) = s.split_once('x')?;
            Some([a.parse().ok()?, b.parse().ok()?])
        })
        .unwrap_or([1480.0, 960.0]);
    let mut vp = egui::ViewportBuilder::default()
        .with_title("Drum Chopper")
        .with_app_id("drum-chopper")
        .with_inner_size(size)
        .with_min_inner_size([1280.0, 800.0])
        .with_drag_and_drop(true);
    if let Some(i) = icon() {
        vp = vp.with_icon(std::sync::Arc::new(i));
    }
    let opts = eframe::NativeOptions { viewport: vp, ..Default::default() };
    eframe::run_native("Drum Chopper", opts, Box::new(|cc| Ok(Box::new(app::App::new(cc)))))
}
