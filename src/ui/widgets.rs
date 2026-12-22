// =====================================================================
//  Estetica hardware (chassis antracite + deck lavanda): disegno dei
//  singoli elementi, porting di style.css e knob.js della vecchia versione web
// =====================================================================
use egui::{pos2, vec2, Align2, Color32, Painter, Pos2, Rect, Vec2};

use super::paint::*;

pub const BLUE: Color32 = rgb(0x3ea0ff);
pub const BLUE_HI: Color32 = rgb(0xa8dbff);
pub const INK: Color32 = rgb(0x272a36);
pub const AMBER: Color32 = rgb(0xffae3d);
pub const RED: Color32 = rgb(0xff4d4d);

// ------------------------------- chassis -------------------------------
// Le sfumature verticali e la grana del metallo del CSS originale erano impercettibili
// (10-15 livelli su tutta l'altezza, grana al 2-5%): qui sono la loro tinta media.
pub fn chassis(p: &Painter, rect: Rect) {
    // linear-gradient(#222428, #1b1c20 45%, #17181b) + grana 7% x .35
    p.rect_filled(rect, 0.0, rgb(0x1c1e21));
}

// ------------------------------- logo -------------------------------
pub fn logo(p: &Painter, r: Rect) {
    let s = r.width() / 40.0;
    let pt = |x: f32, y: f32| pos2(r.left() + x * s, r.top() + y * s);
    let star: Vec<Pos2> = [(20.0, 2.0), (24.0, 15.0), (38.0, 20.0), (24.0, 25.0), (20.0, 38.0), (16.0, 25.0), (2.0, 20.0), (16.0, 15.0)]
        .iter()
        .map(|&(x, y)| pt(x, y))
        .collect();
    // drop-shadow(0 2px 3px rgba(0,0,0,.6))
    let sh: Vec<Pos2> = star.iter().map(|q| *q + vec2(0.0, 2.0)).collect();
    for k in 0..3 {
        let grow = 1.0 + k as f32 * 0.6;
        let c = pt(20.0, 20.0) + vec2(0.0, 2.0);
        let pts: Vec<Pos2> = sh.iter().map(|q| c + (*q - c) * (1.0 + 0.04 * grow)).collect();
        fill_fan_fn(p, c, &pts, |_| rgba(0, 0, 0, 0.2));
    }
    let (top, bot) = (r.top() + 2.0 * s, r.top() + 38.0 * s);
    fill_fan_fn(p, pt(20.0, 20.0), &star, |q| lerp_color(rgb(0xffffff), rgb(0x9aa0b4), (q.y - top) / (bot - top)));
    let dark = rgba(0, 0, 0, 0.28);
    polygon(p, vec![pt(20.0, 2.0), pt(24.0, 15.0), pt(20.0, 20.0)], dark);
    polygon(p, vec![pt(38.0, 20.0), pt(24.0, 25.0), pt(20.0, 20.0)], dark);
}

// ------------------------------- LCD -------------------------------
pub fn lcd_box(p: &Painter, r: Rect, rad: f32, highlight: f32) {
    fill_rr(p, r.translate(vec2(0.0, 1.0)), rad, rgba(255, 255, 255, highlight)); // 0 1px 0 rgba(255,255,255,.07)
    fill_rr(p, r, rad, rgb(0x060708));
    inset_shadow(p, r, rad, 2.0, 4.0, rgba(0, 0, 0, 0.95));
    outline_inside(p, r, rad, 1.0, Color32::BLACK);
}

pub fn lcd_text(p: &Painter, pos: Pos2, align: Align2, s: &str, size: f32, color: Color32, spacing: f32) -> Rect {
    text_glow(p, pos, align, s, font(MONO, size), color, spacing, rgba(120, 190, 255, 0.35), 6.0)
}

// ------------------------------- schermi incassati -------------------------------
pub fn bezel(p: &Painter, r: Rect) {
    fill_rr(p, r.translate(vec2(0.0, 1.0)), 9.0, rgba(255, 255, 255, 0.06));
    fill_rr(p, r.translate(vec2(0.0, -1.0)), 9.0, rgba(0, 0, 0, 0.6));
    fill_rr(p, r, 9.0, rgb(0x141619)); // linear-gradient(#0b0c0e, #1d1f24)
    inset_shadow(p, r, 9.0, 2.0, 3.0, rgba(0, 0, 0, 0.95));
    inset_band(p, r, 9.0, 0.0, -1.0, rgba(255, 255, 255, 0.07));
}

/// vetro sopra lo schermo: riflesso diagonale (`glass_reflex`), poi ombre interne (`glass`)
pub fn glass_reflex(p: &Painter, r: Rect) {
    fill_angle_grad(p, r, 168.0, &[(0.0, rgba(255, 255, 255, 0.075)), (0.26, rgba(255, 255, 255, 0.018)), (0.42, rgba(255, 255, 255, 0.0)), (1.0, rgba(255, 255, 255, 0.0))]);
}
pub fn glass(p: &Painter, r: Rect) {
    inset_shadow(p, r, 4.0, 3.0, 10.0, rgba(0, 0, 0, 0.85));
    inset_shadow(p, r, 4.0, 0.0, 30.0, rgba(0, 0, 0, 0.35));
    outline_inside(p, r, 4.0, 1.0, rgba(0, 0, 0, 0.9));
}

pub fn screen_tag(p: &Painter, pos: Pos2, align: Align2, s: &str) {
    text(p, pos, align, s, font(UI_BOLD, 9.0), rgba(255, 255, 255, 0.3), 9.0 * 0.22);
}

// ------------------------------- deck e viti -------------------------------
pub fn deck(p: &Painter, r: Rect) {
    shadow(p, r, 14.0, vec2(0.0, 8.0), 22.0, 0.0, rgba(0, 0, 0, 0.55));
    outline(p, r, 14.0, 1.0, rgba(0, 0, 0, 0.55));
    fill_rr(p, r, 14.0, rgb(0xa4a7ba)); // linear-gradient(#b0b3c5, #9a9db1) + grana 16% x .3
    inset_band(p, r, 14.0, 0.0, 1.0, rgba(255, 255, 255, 0.6));
    inset_band(p, r, 14.0, 0.0, -2.0, rgba(0, 0, 0, 0.2));
}

pub fn screw(p: &Painter, r: Rect, deg: f32) {
    let c = r.center();
    let rad = r.width() / 2.0;
    fill_rr(p, r.translate(vec2(0.0, 1.0)), rad, rgba(255, 255, 255, 0.6));
    outline(p, r, rad, 1.0, rgba(0, 0, 0, 0.28));
    // radial-gradient(circle at 35% 30%, #fbfcff 0%, #b8bbc8 45%, #6a6d7a 100%)
    let focus = vec2(-0.3, -0.4);
    let far = 1.45;
    fill_disk_fn(p, c, rad, |v| {
        let d = (v - focus).length() / far;
        grad_at(&[(0.0, rgb(0xfbfcff)), (0.45, rgb(0xb8bbc8)), (1.0, rgb(0x6a6d7a))], d)
    });
    // inset 0 -1px 1px rgba(0,0,0,.35)
    inset_band(p, r, rad, 0.0, -1.0, rgba(0, 0, 0, 0.2));
    // taglio
    let a = deg.to_radians();
    let d = vec2(a.cos(), a.sin()) * 3.5;
    let cc = pos2(c.x, r.top() + 5.5);
    let _ = cc;
    polyline(p, vec![c - d, c + d], 2.0, rgba(40, 42, 52, 0.65));
}

// ------------------------------- moduli -------------------------------
pub fn module_frame(p: &Painter, r: Rect) {
    shadow(p, r, 10.0, vec2(0.0, 4.0), 10.0, 0.0, rgba(0, 0, 0, 0.2));
    shadow(p, r, 10.0, vec2(0.0, 1.0), 2.0, 0.0, rgba(0, 0, 0, 0.12));
    fill_rr(p, r, 10.0, rgb(0xc2c4d2)); // linear-gradient(#cbcdd9, #b9bccb)
}

/// titolo nella testata di un modulo
pub fn module_title(p: &Painter, r: Rect, title: &str) {
    let led_r = module_led_rect(r);
    text(p, pos2(led_r.right() + 8.0, r.top() + 12.0), Align2::LEFT_CENTER, title, font(UI_BOLD, 10.0), rgb(0xc8cbd7), 1.8);
}

/// LED della testata di un modulo
pub fn module_led_rect(r: Rect) -> Rect {
    Rect::from_min_size(pos2(r.left() + 10.0, r.top() + 12.0 - 3.5), vec2(7.0, 7.0))
}

/// testata di un modulo: fascia nera e "grip" (il titolo e' in `module_title`, il LED in `module_led`)
pub fn module_head(p: &Painter, r: Rect) {
    let head = Rect::from_min_size(r.min, vec2(r.width(), 24.0));
    p.add(egui::epaint::RectShape::filled(head, egui::CornerRadius { nw: 10, ne: 10, sw: 0, se: 0 }, rgb(0x151619))); // #141518 + grana
    px_rect(p, head.left(), head.bottom() - 1.0, head.width(), 1.0, rgba(0, 0, 0, 0.6));
    let g = Rect::from_min_size(pos2(head.right() - 10.0 - 18.0, head.center().y - 2.5), vec2(18.0, 5.0));
    px_rect(p, g.left(), g.top(), 18.0, 1.0, rgb(0x3c3e47));
    px_rect(p, g.left(), g.bottom() - 1.0, 18.0, 1.0, rgb(0x3c3e47));
}

// ------------------------------- LED -------------------------------
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Led {
    Off,
    On,
    Warn,
    Err,
}

pub fn led(p: &Painter, r: Rect, rad: f32, s: Led) {
    match s {
        Led::Off => {
            fill_rr(p, r.translate(vec2(0.0, 1.0)), rad, rgba(255, 255, 255, 0.06));
            fill_rr(p, r, rad, rgb(0x2a2c33));
            inset_shadow(p, r, rad, 1.0, 1.0, rgba(0, 0, 0, 0.85));
        }
        Led::On | Led::Warn | Led::Err => {
            // 0 0 3px <g1>, 0 0 8-9px <g2> (+ inset 0 0 2px #fff per il LED blu)
            let (fill, g1, g2, b2) = match s {
                Led::On => (BLUE_HI, BLUE, rgba(62, 160, 255, 0.85), 9.0),
                Led::Warn => (rgb(0xffc46b), AMBER, rgba(255, 174, 61, 0.7), 8.0),
                _ => (rgb(0xff6b6b), RED, rgba(255, 77, 77, 0.7), 8.0),
            };
            glow(p, r, rad, b2, g2);
            glow(p, r, rad, 3.0, g1);
            fill_rr(p, r, rad, fill);
            if s == Led::On {
                inset_shadow(p, r, rad, 0.0, 2.0, Color32::WHITE);
            }
        }
    }
}

// ------------------------------- pulsanti 3D -------------------------------
/// rettangolo del tasto: spostato di 2px se premuto
pub fn hw_button_rect(r: Rect, pressed: bool) -> Rect {
    if pressed {
        r.translate(vec2(0.0, 2.0))
    } else {
        r
    }
}

/// pulsante .hw-btn; restituisce il rettangolo del tasto (spostato di 2px se premuto)
pub fn hw_button(p: &Painter, r: Rect, rad: f32, pressed: bool) -> Rect {
    if pressed {
        let r2 = r.translate(vec2(0.0, 2.0));
        shadow(p, r2, rad, vec2(0.0, 2.0), 3.0, 0.0, rgba(0, 0, 0, 0.3));
        fill_rr(p, r2.translate(vec2(0.0, 1.0)), rad, rgb(0x0b0c0f));
        outline(p, r2, rad, 1.0, rgba(0, 0, 0, 0.65));
        fill_rr_vgrad(p, r2, rad, &[(0.0, rgb(0x3d3f48)), (0.4, rgb(0x282a31)), (1.0, rgb(0x1b1c21))]);
        inset_shadow(p, r2, rad, 2.0, 5.0, rgba(0, 0, 0, 0.55));
        inset_band(p, r2, rad, 0.0, 1.0, rgba(255, 255, 255, 0.12));
        r2
    } else {
        shadow(p, r, rad, vec2(0.0, 5.0), 8.0, 0.0, rgba(0, 0, 0, 0.38));
        fill_rr(p, r.translate(vec2(0.0, 3.0)), rad, rgb(0x0b0c0f));
        outline(p, r, rad, 1.0, rgba(0, 0, 0, 0.65));
        outline(p, r.translate(vec2(0.0, 3.0)), rad, 1.0, rgba(0, 0, 0, 0.65));
        fill_rr_vgrad(p, r, rad, &[(0.0, rgb(0x3d3f48)), (0.4, rgb(0x282a31)), (1.0, rgb(0x1b1c21))]);
        inset_band(p, r, rad, 0.0, 1.0, rgba(255, 255, 255, 0.24));
        inset_band(p, r, rad, 0.0, -2.0, rgba(0, 0, 0, 0.45));
        r
    }
}

/// piccolo LED tondo dei pulsanti (.btn-led)
pub fn btn_led(p: &Painter, c: Pos2, d: f32, on: bool) {
    let r = Rect::from_center_size(c, vec2(d, d));
    if on {
        glow(p, r, d / 2.0, 10.0, BLUE);
        glow(p, r, d / 2.0, 4.0, BLUE);
        p.circle_filled(c, d / 2.0, BLUE_HI);
    } else {
        p.circle_filled(c + vec2(0.0, 1.0), d / 2.0, rgba(255, 255, 255, 0.08));
        p.circle_filled(c, d / 2.0, rgb(0x0c0d11));
        p.circle_filled(c + vec2(0.0, 0.6), d / 2.0 - 0.8, rgb(0x14151a));
    }
}

/// colore dell'icona: normale, hover (bianco) o acceso (blu)
pub fn icon_color(hover: bool, on: bool) -> Color32 {
    if on {
        BLUE_HI
    } else if hover {
        Color32::WHITE
    } else {
        rgb(0xe9ebf3)
    }
}

// ------------------------------- icone (dagli SVG originali) -------------------------------
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Icon {
    Folder,
    Play,
    Pause,
    Loop,
    Prev,
    Next,
}

/// disegna un'icona del viewBox 24x24 dentro un quadrato di lato `size` centrato in `c`
pub fn icon(p: &Painter, c: Pos2, size: f32, ic: Icon, col: Color32, glow_on: bool) {
    let s = size / 24.0;
    let o = c - vec2(size / 2.0, size / 2.0);
    let pt = |x: f32, y: f32| o + vec2(x * s, y * s);
    let mut strokes: Vec<(Vec<Pos2>, f32)> = Vec::new();
    let mut fills: Vec<Vec<Pos2>> = Vec::new();
    match ic {
        Icon::Folder => {
            let mut v = vec![pt(3.0, 6.0), pt(10.0, 6.0), pt(12.0, 8.0), pt(21.0, 8.0), pt(21.0, 18.0), pt(3.0, 18.0), pt(3.0, 6.0)];
            v.push(pt(10.0, 6.0));
            strokes.push((v, 1.8));
        }
        Icon::Play => fills.push(vec![pt(7.0, 4.5), pt(19.5, 12.0), pt(7.0, 19.5)]),
        Icon::Pause => {
            fills.push(vec![pt(6.5, 4.5), pt(10.5, 4.5), pt(10.5, 19.5), pt(6.5, 19.5)]);
            fills.push(vec![pt(13.5, 4.5), pt(17.5, 4.5), pt(17.5, 19.5), pt(13.5, 19.5)]);
        }
        Icon::Loop => {
            use std::f32::consts::PI;
            strokes.push((vec![pt(17.0, 3.0), pt(20.0, 6.0), pt(17.0, 9.0)], 1.9));
            let mut a = vec![pt(20.0, 6.0), pt(8.0, 6.0)];
            arc(&mut a, pt(8.0, 10.0), 4.0 * s, -0.5 * PI, -PI, 8);
            a.push(pt(4.0, 11.0));
            strokes.push((a, 1.9));
            strokes.push((vec![pt(7.0, 21.0), pt(4.0, 18.0), pt(7.0, 15.0)], 1.9));
            let mut b = vec![pt(4.0, 18.0), pt(16.0, 18.0)];
            arc(&mut b, pt(16.0, 14.0), 4.0 * s, 0.5 * PI, 0.0, 8);
            b.push(pt(20.0, 13.0));
            strokes.push((b, 1.9));
        }
        Icon::Prev => {
            strokes.push((vec![pt(20.0, 12.0), pt(5.0, 12.0)], 2.2));
            strokes.push((vec![pt(11.0, 5.0), pt(4.0, 12.0), pt(11.0, 19.0)], 2.2));
        }
        Icon::Next => {
            strokes.push((vec![pt(4.0, 12.0), pt(19.0, 12.0)], 2.2));
            strokes.push((vec![pt(13.0, 5.0), pt(20.0, 12.0), pt(13.0, 19.0)], 2.2));
        }
    }
    if glow_on {
        // drop-shadow(0 0 3px rgba(62,160,255,.9))
        for (pts, w) in &strokes {
            line_glow(p, pts, w * s, 1.5, rgba(62, 160, 255, 0.9));
        }
        for f in &fills {
            let c0 = centroid(f);
            let big: Vec<Pos2> = f.iter().map(|q| c0 + (*q - c0) * 1.25).collect();
            polygon(p, big, rgba(62, 160, 255, 0.25));
        }
    }
    for (pts, w) in strokes {
        round_polyline(p, &pts, w * s, col);
    }
    for f in fills {
        polygon(p, f, col);
    }
}

fn centroid(v: &[Pos2]) -> Pos2 {
    let mut c = Vec2::ZERO;
    for q in v {
        c += q.to_vec2();
    }
    (c / v.len() as f32).to_pos2()
}

/// polilinea con estremi e giunzioni arrotondati (stroke-linecap/linejoin: round)
pub fn round_polyline(p: &Painter, pts: &[Pos2], w: f32, col: Color32) {
    polyline(p, pts.to_vec(), w, col);
    for q in pts {
        p.circle_filled(*q, w / 2.0, col);
    }
}

/// icone delle bande EQ (viewBox 60x30 disegnato in 50x25)
pub fn band_icon(p: &Painter, c: Pos2, band: usize, col: Color32, glow_on: bool) {
    let s = 50.0 / 60.0;
    let o = c - vec2(25.0, 12.5);
    let pt = |x: f32, y: f32| o + vec2(x * s, y * s);
    let mut v = Vec::new();
    match band {
        0 => {
            v.push(pt(6.0, 27.0));
            cubic(&mut v, pt(6.0, 27.0), pt(14.0, 8.0), pt(18.0, 5.0), pt(30.0, 5.0), 16);
            v.push(pt(54.0, 5.0));
        }
        1 => {
            v.push(pt(4.0, 25.0));
            v.push(pt(18.0, 25.0));
            cubic(&mut v, pt(18.0, 25.0), pt(25.0, 25.0), pt(26.0, 5.0), pt(30.0, 5.0), 12);
            cubic(&mut v, pt(30.0, 5.0), pt(34.0, 5.0), pt(35.0, 25.0), pt(42.0, 25.0), 12);
            v.push(pt(56.0, 25.0));
        }
        _ => {
            v.push(pt(6.0, 5.0));
            v.push(pt(30.0, 5.0));
            cubic(&mut v, pt(30.0, 5.0), pt(42.0, 5.0), pt(46.0, 8.0), pt(54.0, 27.0), 16);
        }
    }
    if glow_on {
        line_glow(p, &v, 3.0 * s, 2.0, rgba(62, 160, 255, 1.0));
    }
    round_polyline(p, &v, 3.0 * s, col);
}

/// pulsante di una banda EQ (.band-btn)
pub fn band_button(p: &Painter, r: Rect, band: usize, on: bool, pressed: bool) {
    let r = if pressed { r.translate(vec2(0.0, 1.0)) } else { r };
    if on {
        glow(p, r, 7.0, 12.0, rgba(62, 160, 255, 0.55));
        fill_rr(p, r.translate(vec2(0.0, 2.0)), 7.0, Color32::BLACK);
        outline(p, r, 7.0, 1.0, rgb(0x08111c));
        fill_rr_vgrad(p, r, 7.0, &[(0.0, rgb(0x23344a)), (1.0, rgb(0x142030))]);
        inset_shadow(p, r, 7.0, 0.0, 14.0, rgba(62, 160, 255, 0.45));
        inset_band(p, r, 7.0, 0.0, 1.0, rgba(255, 255, 255, 0.22));
        band_icon(p, r.center(), band, BLUE_HI, true);
    } else {
        fill_rr(p, r.translate(vec2(0.0, 2.0)), 7.0, Color32::BLACK);
        outline(p, r, 7.0, 1.0, Color32::BLACK);
        fill_rr_vgrad(p, r, 7.0, &[(0.0, rgb(0x2b2d34)), (1.0, rgb(0x1a1b20))]);
        inset_band(p, r, 7.0, 0.0, 1.0, rgba(255, 255, 255, 0.12));
        band_icon(p, r.center(), band, rgb(0x626674), false);
    }
}

/// zona scura sopra le manopole EQ (.mod-top)
pub fn eq_top(p: &Painter, r: Rect) {
    px_rect(p, r.left(), r.top(), r.width(), r.height(), rgb(0x16171b));
    px_rect(p, r.left(), r.top(), r.width(), 1.0, rgba(255, 255, 255, 0.03));
    px_rect(p, r.left(), r.bottom() - 1.0, r.width(), 1.0, rgba(0, 0, 0, 0.6));
}

/// pulsantini dello schermo (.mini): corpo
pub fn mini_button_body(p: &Painter, r: Rect, pressed: bool) {
    let r = if pressed { r.translate(vec2(0.0, 1.0)) } else { r };
    fill_rr(p, r, 3.0, Color32::BLACK);
    let inner = r.shrink(1.0);
    fill_rr_vgrad(p, inner, 2.0, &[(0.0, rgb(0x2a2c32)), (1.0, rgb(0x18191d))]);
    inset_band(p, inner, 2.0, 0.0, 1.0, rgba(255, 255, 255, 0.12));
}
/// pulsantini dello schermo: scritta
pub fn mini_button_label(p: &Painter, r: Rect, label: &str, hover: bool, pressed: bool) {
    let r = if pressed { r.translate(vec2(0.0, 1.0)) } else { r };
    let col = if hover { Color32::WHITE } else { rgb(0xaeb3c4) };
    text(p, r.center() + vec2(0.0, 0.5), Align2::CENTER_CENTER, label, font(UI_BOLD, 9.0), col, 0.72);
}

// ------------------------------- manopole -------------------------------
pub const A0: f32 = -135.0;
pub const A1: f32 = 135.0;

fn polar(c: Pos2, r: f32, deg: f32) -> Pos2 {
    let a = (deg - 90.0).to_radians();
    pos2(c.x + r * a.cos(), c.y + r * a.sin())
}

/// manopola: `t` = posizione 0..1, `ticks` = numero di tacche, `bipolar` = arco dal centro
/// strati di una manopola, dal basso verso l'alto. Quelli fissi (scala, ombra, faccia, riflesso)
/// possono finire nelle texture statiche; quelli mobili (arco, zigrinatura, indicatore) dipendono dal valore.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum KnobPart {
    Scale,
    Arc,
    Shadow,
    Knurl,
    Face,
    Pointer,
    Gloss,
}

pub fn knob_part(p: &Painter, part: KnobPart, r: Rect, t: f32, ticks: usize, bipolar: bool, has_steps: bool) {
    let ks = r.width();
    let u = ks / 100.0;
    let c = r.center();
    let rk = rect_key(r);
    let ang = A0 + (A1 - A0) * t;
    let cap_r = ks * 0.3;
    let face_r = cap_r * 0.84;
    match part {
        // tacche della scala e binario
        KnobPart::Scale => cached(p, ("knob-scala", rk, ticks, has_steps), |p| {
            for i in 0..ticks {
                let a = A0 + (A1 - A0) * (i as f32 / (ticks - 1) as f32);
                let long = i == 0 || i == ticks - 1 || (!has_steps && i == 5);
                let p0 = polar(c, 46.0 * u, a);
                let p1 = polar(c, if long { 40.5 } else { 42.5 } * u, a);
                round_polyline(p, &[p0, p1], 1.7 * u, rgba(32, 34, 46, 0.5));
            }
            let mut track = Vec::new();
            arc_deg(&mut track, c, 37.0 * u, A0, A1);
            capped_polyline(p, &track, 3.4 * u, rgba(22, 24, 32, 0.16));
        }),
        // arco del valore
        KnobPart::Arc => {
            let from = if bipolar { 0.0 } else { A0 };
            let (a0, a1) = if from <= ang { (from, ang) } else { (ang, from) };
            if a1 - a0 > 0.01 {
                let mut v = Vec::new();
                arc_deg(&mut v, c, 37.0 * u, a0, a1);
                // drop-shadow(0 0 1.5px rgba(255,255,255,.9))
                line_glow(p, &v, 3.4 * u, 0.75, rgba(255, 255, 255, 0.9));
                capped_polyline(p, &v, 3.4 * u, Color32::WHITE);
            }
        }
        // ombra del cappuccio (inset 20%)
        KnobPart::Shadow => cached(p, ("knob-ombra", rk), |p| {
            let cap = Rect::from_center_size(c, vec2(cap_r * 2.0, cap_r * 2.0));
            shadow(p, cap, cap_r, vec2(0.0, 5.0), 8.0, 0.0, rgba(0, 0, 0, 0.42));
            shadow(p, cap, cap_r, vec2(0.0, 2.0), 2.0, 0.0, rgba(0, 0, 0, 0.5));
            p.circle_filled(c, cap_r + 1.0, rgba(0, 0, 0, 0.75));
        }),
        // zigrinatura che ruota
        KnobPart::Knurl => conic_segments(p, c, cap_r, 72, ang.to_radians(), rgb(0x1b1c21), rgb(0x2b2d33)),
        KnobPart::Face => cached(p, ("knob-faccia", rk), |p| {
            // luce del bordo
            fill_disk_fn(p, c, cap_r, |v| {
                let y = (v.y + 1.0) / 2.0;
                grad_at(&[(0.0, rgba(255, 255, 255, 0.16)), (0.45, rgba(255, 255, 255, 0.0)), (1.0, rgba(0, 0, 0, 0.35))], y)
            });
            // faccia (inset 8% del cappuccio)
            p.circle_filled(c, face_r + 1.0, rgba(0, 0, 0, 0.6));
            let far = (0.5f32 * 0.5 + 0.7 * 0.7).sqrt() * 2.0; // farthest-corner da (50%, 30%)
            // inset 0 1px 1px rgba(255,255,255,.28), inset 0 -2px 3px rgba(0,0,0,.65): calcolate
            // direttamente sui vertici del disco (ombra = 1 - copertura sfocata del "buco" spostato)
            let face = Rect::from_center_size(c, vec2(face_r * 2.0, face_r * 2.0));
            let (hole_hi, hole_lo) = (face.translate(vec2(0.0, 1.0)), face.translate(vec2(0.0, -2.0)));
            fill_disk_fn(p, c, face_r, |v| {
                let d = (v - vec2(0.0, -0.4)).length() / far;
                let base = grad_at(&[(0.0, rgb(0x4a4c55)), (0.42, rgb(0x2a2c32)), (1.0, rgb(0x131417))], d);
                let q = c + v * face_r;
                let hi = 1.0 - blurred_rr(hole_hi, face_r, 0.5, q);
                let lo = 1.0 - blurred_rr(hole_lo, face_r, 1.5, q);
                over(rgba(255, 255, 255, 0.28 * hi), over(rgba(0, 0, 0, 0.65 * lo), base))
            });
        }),
        // indicatore
        KnobPart::Pointer => {
            let a = (ang - 90.0).to_radians();
            let dir = vec2(a.cos(), a.sin());
            let p_out = c + dir * (cap_r - cap_r * 2.0 * 0.10);
            let p_in = c + dir * (cap_r - cap_r * 2.0 * 0.40);
            // box-shadow: 0 0 3px rgba(255,255,255,.8)
            line_glow(p, &[p_in, p_out], 3.0, 1.5, rgba(255, 255, 255, 0.8));
            round_polyline(p, &[p_in + dir * 1.2, p_out - dir * 1.2], 3.0, Color32::WHITE);
        }
        // riflesso
        KnobPart::Gloss => cached(p, ("knob-riflesso", rk), |p| {
            fill_disk_fn(p, c, face_r, |v| {
                let e = vec2(v.x / 0.7, (v.y - (-0.76)) / 0.45);
                let a1 = (1.0 - e.length()).clamp(0.0, 1.0) * 0.26;
                // conic-gradient(from 200deg ...): leggero riflesso laterale
                let ang = (v.x.atan2(-v.y).to_degrees() + 360.0) % 360.0;
                let rel = (ang - 200.0 + 360.0) % 360.0;
                let a2 = if rel < 80.0 { (1.0 - (rel - 40.0).abs() / 40.0) * 0.07 } else { 0.0 };
                rgba(255, 255, 255, (a1 + a2).min(1.0))
            });
        }),
    }
}

fn capped_polyline(p: &Painter, pts: &[Pos2], w: f32, col: Color32) {
    polyline(p, pts.to_vec(), w, col);
    if let (Some(a), Some(b)) = (pts.first(), pts.last()) {
        p.circle_filled(*a, w / 2.0, col);
        p.circle_filled(*b, w / 2.0, col);
    }
}

fn arc_deg(out: &mut Vec<Pos2>, c: Pos2, r: f32, d0: f32, d1: f32) {
    let n = (((d1 - d0).abs() / 4.0).ceil() as usize).max(2);
    for k in 0..=n {
        let d = d0 + (d1 - d0) * k as f32 / n as f32;
        out.push(polar(c, r, d));
    }
}

/// etichetta della manopola: nome oppure valore (sfondo scuro) durante hover/drag
pub fn knob_label(p: &Painter, r: Rect, label: &str, value: Option<&str>) {
    match value {
        None => {
            text(p, r.center(), Align2::CENTER_CENTER, label, font(UI_BOLD, 10.0), INK, 1.4);
        }
        Some(v) => {
            let f = font(MONO, 10.0);
            let tw = text_width(p, v, f.clone(), 0.2) + 8.0;
            let w = tw.max(r.width());
            let bg = Rect::from_center_size(r.center(), vec2(w, r.height()));
            fill_rr(p, bg, 3.0, rgb(0x121317));
            inset_shadow(p, bg, 3.0, 1.0, 2.0, Color32::BLACK);
            text(p, bg.center(), Align2::CENTER_CENTER, v, f, BLUE_HI, 0.2);
        }
    }
}

// ------------------------------- meter -------------------------------
pub fn meter_strip(p: &Painter, r: Rect) {
    fill_rr(p, r.translate(vec2(0.0, 1.0)), 10.0, rgba(255, 255, 255, 0.45));
    fill_rr(p, r, 10.0, rgb(0x141518));
    inset_shadow(p, r, 10.0, 2.0, 5.0, rgba(0, 0, 0, 0.85));
}

pub fn clip_led(p: &Painter, r: Rect, on: bool) {
    if on {
        glow(p, r, 2.0, 12.0, rgba(255, 77, 77, 0.7));
        glow(p, r, 2.0, 6.0, RED);
        fill_rr(p, r, 2.0, rgb(0xff5a5a));
    } else {
        fill_rr(p, r, 2.0, rgb(0x3a1c1f));
        inset_shadow(p, r, 2.0, 1.0, 1.0, Color32::BLACK);
    }
}

// ------------------------------- campi di testo -------------------------------
/// campo di testo LCD senza fuoco (parte fissa)
pub fn lcd_input(p: &Painter, r: Rect) {
    fill_rr(p, r.translate(vec2(0.0, 1.0)), 6.0, rgba(255, 255, 255, 0.6));
    fill_rr(p, r, 6.0, rgb(0x060708));
    inset_shadow(p, r, 6.0, 2.0, 4.0, rgba(0, 0, 0, 0.95));
    outline_inside(p, r, 6.0, 1.0, Color32::BLACK);
}

/// campo con il fuoco: si disegna sopra `lcd_input` e lo copre del tutto (bagliore, poi di nuovo il campo)
pub fn lcd_input_focus(p: &Painter, r: Rect) {
    glow(p, r, 6.0, 8.0, rgba(62, 160, 255, 0.35));
    fill_rr(p, r, 6.0, rgb(0x060708));
    inset_shadow(p, r, 6.0, 2.0, 4.0, rgba(0, 0, 0, 0.95));
    outline_inside(p, r, 6.0, 1.0, rgba(62, 160, 255, 0.8));
}
