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
    // Su Linux, se c'e' anche X11 (XWayland), lo preferisce a Wayland: con winit su Wayland
    // il trascinamento dei file non funziona e il compositor limita i frame (circa 50 fps
    // anche con la finestra vuota). DC_WAYLAND=1 forza comunque Wayland.
    #[cfg(target_os = "linux")]
    if std::env::var_os("DISPLAY").is_some() && std::env::var_os("DC_WAYLAND").is_none() {
        std::env::remove_var("WAYLAND_DISPLAY");
    }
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
    let mut opts = eframe::NativeOptions { viewport: vp, ..Default::default() };
    // prove di presentazione: DC_PRESENT=fifo|mailbox|immediate|novsync, DC_LATENCY=1|2
    {
        use eframe::egui_wgpu::wgpu::PresentMode;
        let sc = &mut opts.wgpu_options.surface;
        if let Ok(m) = std::env::var("DC_PRESENT") {
            sc.present_mode = match m.as_str() {
                "fifo" => PresentMode::Fifo,
                "mailbox" => PresentMode::Mailbox,
                "immediate" => PresentMode::Immediate,
                "novsync" => PresentMode::AutoNoVsync,
                _ => PresentMode::AutoVsync,
            };
        }
        if let Some(l) = std::env::var("DC_LATENCY").ok().and_then(|v| v.parse().ok()) {
            sc.desired_maximum_frame_latency = Some(l);
        }
        if std::env::var_os("DC_PROF").is_some() {
            eprintln!("superficie: {:?}", sc);
        }
    }
    eframe::run_native("Drum Chopper", opts, Box::new(|cc| Ok(Box::new(app::App::new(cc)))))
}
