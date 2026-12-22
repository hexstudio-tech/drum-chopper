pub mod sprites;
pub mod layout;
pub mod paint;
pub mod screens;
pub mod widgets;

use egui::{FontData, FontDefinitions, FontFamily};
use std::sync::Arc;

/// font inclusi nell'eseguibile (tutti con licenza SIL OFL 1.1)
pub fn setup_fonts(ctx: &egui::Context) {
    let mut f = FontDefinitions::default();
    let add = |f: &mut FontDefinitions, name: &str, bytes: &'static [u8]| {
        f.font_data.insert(name.to_owned(), Arc::new(FontData::from_static(bytes)));
    };
    add(&mut f, "d-din", include_bytes!("../../fonts/D-DIN.otf"));
    add(&mut f, "d-din-bold", include_bytes!("../../fonts/D-DIN-Bold.otf"));
    // Inconsolata e' piu' stretta di Consolas (avanzamento 0.50 em contro 0.55):
    // la si ingrandisce del 10% perche' i testi occupino lo stesso spazio
    f.font_data.insert(
        "inconsolata".to_owned(),
        Arc::new(FontData::from_static(include_bytes!("../../fonts/Inconsolata-Regular.ttf")).tweak(egui::FontTweak { scale: 1.1, ..Default::default() })),
    );
    // i font di egui restano come riserva per i simboli (◀ ▶ ⚠ ✓ ...)
    let fallback: Vec<String> = f.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let fam = |main: &str| {
        let mut v = vec![main.to_owned()];
        v.extend(fallback.iter().cloned());
        v
    };
    f.families.insert(FontFamily::Name(paint::UI.into()), fam("d-din"));
    f.families.insert(FontFamily::Name(paint::UI_BOLD.into()), fam("d-din-bold"));
    f.families.insert(FontFamily::Name(paint::MONO.into()), fam("inconsolata"));
    f.families.get_mut(&FontFamily::Proportional).unwrap().insert(0, "d-din".into());
    f.families.get_mut(&FontFamily::Monospace).unwrap().insert(0, "inconsolata".into());
    ctx.set_fonts(f);
}

pub fn setup_style(ctx: &egui::Context) {
    setup_fonts(ctx);
    if let Some(ppp) = std::env::var("DC_PPP").ok().and_then(|v| v.parse::<f32>().ok()) {
        ctx.set_pixels_per_point(ppp);
    }
    ctx.global_style_mut(|s| {
        s.visuals = egui::Visuals::dark();
        s.visuals.panel_fill = paint::rgb(0x0b0c0e);
        s.visuals.selection.bg_fill = paint::rgba(62, 160, 255, 0.35);
        s.visuals.text_cursor.stroke = egui::Stroke::new(1.5, widgets::BLUE_HI);
        s.interaction.tooltip_delay = 0.5;
    });
}
