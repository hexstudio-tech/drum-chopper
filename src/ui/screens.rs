// =====================================================================
//  Disegno degli schermi: overview, waveform zoomata, spettro/EQ, meter
//  (porting di views.js della vecchia versione web)
// =====================================================================
use egui::epaint::{Mesh, Vertex, WHITE_UV};
use egui::{pos2, vec2, Align2, Color32, Painter, Pos2, Rect, Shape};

use super::layout::{OV_BAR, RULER};
use super::paint::*;
use super::widgets::{AMBER, BLUE, RED};
use crate::dsp::{self, Band, EqParams, MipLevel};

pub fn blue_soft(a: f32) -> Color32 {
    rgba(62, 160, 255, a)
}

/// tutto cio' che serve per disegnare (stato in sola lettura)
pub struct View<'a> {
    pub chans: Option<&'a [Vec<f32>]>,
    pub mip: &'a [MipLevel],
    pub len: usize,
    pub sr: u32,
    pub file_id: u64,
    pub start: f64,
    pub end: f64,
    pub cursor: f64,
    pub view_start: f64,
    pub view_end: f64,
    pub gain_lin: f64,
    pub fade_in: f64,
    pub fade_out: f64,
    pub active_tr: &'a [usize],
    pub eq: &'a EqParams,
    pub playing: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ZoomHit {
    Cursor,
    Start,
    End,
    Pending,
}

/// stato del mouse rilevante per il disegno
#[derive(Default, Clone, Copy)]
pub struct Hot {
    pub zoom_hover: Option<ZoomHit>,
    pub zoom_drag: Option<ZoomHit>,
    pub ov_bar: bool,
    pub eq_hot: Option<Band>,
}

const MONO_PX: f32 = 10.0;

fn scope_grid(p: &Painter, r: Rect, cell: f32) {
    rect_fill(p, r, rgb(0x030304));
    let mut i = 1;
    let mut x = cell;
    while x < r.width() {
        let c = if i % 4 == 0 { rgba(255, 255, 255, 0.055) } else { rgba(255, 255, 255, 0.025) };
        px_rect(p, r.left() + x.round(), r.top(), 1.0, r.height(), c);
        x += cell;
        i += 1;
    }
    let mut i = 1;
    let mut y = cell;
    while y < r.height() {
        let c = if i % 4 == 0 { rgba(255, 255, 255, 0.055) } else { rgba(255, 255, 255, 0.025) };
        px_rect(p, r.left(), r.top() + y.round(), r.width(), 1.0, c);
        y += cell;
        i += 1;
    }
}

/// filtro leggero [1 3 1]/5: toglie la "seghettatura" pixel per pixel
fn soften(v: &mut [f32]) {
    let n = v.len();
    if n < 3 {
        return;
    }
    let src = v.to_vec();
    for i in 1..n - 1 {
        v[i] = (src[i - 1] + 3.0 * src[i] + src[i + 1]) * 0.2;
    }
}

/// inviluppo min/max riempito con un gradiente verticale (chiaro al centro).
/// I bordi hanno una sfumatura di un pixel fisico (antialiasing), come il fill del canvas.
fn env_fill(p: &Painter, xs: &[f32], tp: &[f32], bt: &[f32], mid: f32, amp: f32, edge: Color32, center: Color32) {
    let n = xs.len();
    if n < 2 {
        return;
    }
    let col = |y: f32| {
        let t = ((y - (mid - amp)) / (2.0 * amp)).clamp(0.0, 1.0);
        if t < 0.5 {
            lerp_color(edge, center, t * 2.0)
        } else {
            lerp_color(center, edge, (t - 0.5) * 2.0)
        }
    };
    let half = 0.5 / p.pixels_per_point();
    // normale verso l'esterno del bordo nel punto i (tangente per differenza centrale)
    let normal = |ys: &[f32], i: usize, up: bool| {
        let (a, b) = (i.saturating_sub(1), (i + 1).min(n - 1));
        let d = vec2(xs[b] - xs[a], ys[b] - ys[a]).normalized();
        if up {
            vec2(d.y, -d.x)
        } else {
            vec2(-d.y, d.x)
        }
    };
    let mut m = Mesh::default();
    m.reserve_vertices(n * 5);
    m.reserve_triangles((n - 1) * 8);
    for i in 0..n {
        let (pt, pb) = (pos2(xs[i], tp[i]), pos2(xs[i], bt[i]));
        let (nt, nb) = (normal(tp, i, true), normal(bt, i, false));
        let (mut it, mut ib) = (pt - nt * half, pb - nb * half);
        if it.y > ib.y {
            // piu' sottile di un pixel: i bordi interni si incontrano a meta'
            let y = (it.y + ib.y) / 2.0;
            it.y = y;
            ib.y = y;
        }
        let mm = pos2(xs[i], mid.clamp(it.y, ib.y));
        for (q, c) in [
            (pt + nt * half, Color32::TRANSPARENT),
            (it, col(it.y)),
            (mm, col(mm.y)),
            (ib, col(ib.y)),
            (pb + nb * half, Color32::TRANSPARENT),
        ] {
            m.vertices.push(Vertex { pos: q, uv: WHITE_UV, color: c });
        }
    }
    for i in 0..(n - 1) as u32 {
        let a = i * 5;
        let b = a + 5;
        for k in 0..4 {
            m.add_triangle(a + k, b + k, a + k + 1);
            m.add_triangle(b + k, b + k + 1, a + k + 1);
        }
    }
    p.add(Shape::mesh(m));
}

/// aree di ritaglio della forma d'onda zoomata: quella tra le linee 0 dB (bianca) e, se c'e' clipping,
/// quelle oltre le linee (rosse). Il bordo e' netto, come il clip() del canvas; niente sconfina nel righello.
fn clip_bands(p: &Painter, r: Rect, g: &ZoomGeom, clipped: bool) -> (Painter, Vec<Painter>) {
    let x = r.x_range();
    if !clipped {
        return (p.with_clip_rect(Rect::from_x_y_ranges(x, g.top..=r.bottom())), Vec::new());
    }
    let (yt, yb) = ((g.mid - g.amp).round(), (g.mid + g.amp).round() + 1.0);
    (
        p.with_clip_rect(Rect::from_x_y_ranges(x, yt..=yb)),
        vec![p.with_clip_rect(Rect::from_x_y_ranges(x, g.top..=yt)), p.with_clip_rect(Rect::from_x_y_ranges(x, yb..=r.bottom()))],
    )
}

// ================================ OVERVIEW ================================
#[derive(Default)]
pub struct OvCache {
    key: (u32, u32, u32, u64),
    xs: Vec<f32>,
    tp: Vec<f32>,
    bt: Vec<f32>,
}

pub fn draw_overview(p: &Painter, r: Rect, v: &View, hot: &Hot, cache: &mut OvCache) {
    let p = &p.with_clip_rect(r);
    let (w, h) = (r.width(), r.height());
    let wh = h - OV_BAR;
    scope_grid(p, r, 16.0);
    let Some(chans) = v.chans else {
        text(
            p,
            pos2(r.left() + w / 2.0, r.top() + wh / 2.0),
            Align2::CENTER_CENTER,
            "TRASCINA UN FILE AUDIO OVUNQUE NELLA FINESTRA  ·  oppure clicca sull'icona cartella in alto",
            font(UI_BOLD, 10.0),
            rgba(255, 255, 255, 0.35),
            0.0,
        );
        return;
    };
    let len = v.len as f64;
    let xf = |s: f64| r.left() + (s / len * w as f64) as f32;
    let ppp = p.pixels_per_point();
    let key = (w.to_bits(), h.to_bits(), ppp.to_bits(), v.file_id);
    let mid = r.top() + wh / 2.0;
    let amp = wh / 2.0 * 0.86;
    if cache.key != key {
        cache.key = key;
        let cols = (w * ppp).round().max(1.0) as usize;
        cache.xs.clear();
        cache.tp.clear();
        cache.bt.clear();
        for i in 0..cols {
            let (lo, hi) = dsp::range_min_max(chans, v.mip, i as f64 / cols as f64 * len, (i + 1) as f64 / cols as f64 * len);
            cache.xs.push((i as f32 + 0.5) / ppp);
            cache.tp.push(wh / 2.0 - hi.min(1.0) * amp);
            cache.bt.push(wh / 2.0 - lo.max(-1.0) * amp);
        }
        soften(&mut cache.tp);
        soften(&mut cache.bt);
        for i in 0..cols {
            if cache.bt[i] - cache.tp[i] < 0.8 {
                let m = (cache.tp[i] + cache.bt[i]) / 2.0;
                cache.tp[i] = m - 0.4;
                cache.bt[i] = m + 0.4;
            }
        }
    }
    let xs: Vec<f32> = cache.xs.iter().map(|x| x + r.left()).collect();
    let tp: Vec<f32> = cache.tp.iter().map(|y| y + r.top()).collect();
    let bt: Vec<f32> = cache.bt.iter().map(|y| y + r.top()).collect();
    env_fill(p, &xs, &tp, &bt, mid, amp, rgb(0xc9cede), rgb(0xf3f5fb));
    let line = rgba(243, 245, 251, 0.5);
    polyline(p, xs.iter().zip(&tp).map(|(x, y)| pos2(*x, *y)).collect(), 0.6, line);
    polyline(p, xs.iter().zip(&bt).map(|(x, y)| pos2(*x, *y)).collect(), 0.6, line);

    // fuori dalla vista zoomata: piu' scuro
    let vx0 = xf(v.view_start);
    let vx1 = xf(v.view_end);
    let dark = rgba(0, 0, 0, 0.42);
    rect_fill(p, Rect::from_min_max(pos2(r.left(), r.top()), pos2(vx0, r.top() + wh)), dark);
    rect_fill(p, Rect::from_min_max(pos2(vx1, r.top()), pos2(r.right(), r.top() + wh)), dark);
    let vr = Rect::from_min_size(pos2(vx0.round(), r.top()), vec2((vx1 - vx0).max(2.0), wh));
    outline_inside(p, vr, 0.0, 1.0, rgba(255, 255, 255, 0.35));
    // selezione
    let sx0 = xf(v.start);
    let sx1 = xf(v.end);
    rect_fill(p, Rect::from_min_size(pos2(sx0, r.top()), vec2((sx1 - sx0).max(1.5), wh)), blue_soft(0.28));
    px_rect(p, sx0 - 0.5, r.top(), 1.5, wh, BLUE);
    px_rect(p, sx1 - 1.0, r.top(), 1.5, wh, BLUE);
    // transienti
    for &t in v.active_tr {
        px_rect(p, xf(t as f64).round(), r.top(), 1.0, 4.0, blue_soft(0.7));
    }
    // barra di scorrimento della vista
    rect_fill(p, Rect::from_min_size(pos2(r.left(), r.top() + wh), vec2(w, OV_BAR)), rgb(0x0d0e11));
    let bar_c = if hot.ov_bar { rgba(255, 255, 255, 0.55) } else { rgba(255, 255, 255, 0.28) };
    fill_rr(p, Rect::from_min_size(pos2(vx0, r.top() + wh + 3.0), vec2((vx1 - vx0).max(8.0), OV_BAR - 6.0)), 3.0, bar_c);
    // play cursor
    let cx = xf(v.cursor);
    px_rect(p, cx.round() - 0.75, r.top(), 1.5, wh, Color32::WHITE);
    polygon(p, vec![pos2(cx - 5.0, r.top()), pos2(cx + 5.0, r.top()), pos2(cx, r.top() + 6.0)], Color32::WHITE);
}

// ================================ ZOOM =====================================
pub struct ZoomGeom {
    pub top: f32,
    pub bot: f32,
    pub mid: f32,
    pub amp: f32,
}
pub fn zoom_geom(r: Rect) -> ZoomGeom {
    let top = r.top() + RULER;
    let bot = r.bottom();
    let mid = (top + bot) / 2.0;
    ZoomGeom { top, bot, mid, amp: (bot - top) / 2.0 * 0.78 }
}

fn nice_step(sec_per_px: f64) -> f64 {
    let target = sec_per_px * 110.0;
    for s in [0.0005, 0.001, 0.002, 0.005, 0.01, 0.02, 0.05, 0.1, 0.2, 0.5, 1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0] {
        if s >= target {
            return s;
        }
    }
    120.0
}
fn fmt_ruler(t: f64, step: f64) -> String {
    let m = (t / 60.0).floor();
    let s = t - m * 60.0;
    let dec = if step < 0.01 {
        4
    } else if step < 0.1 {
        3
    } else if step < 1.0 {
        2
    } else {
        0
    };
    format!("{}:{}{:.*}", m as i64, if s < 10.0 { "0" } else { "" }, dec, s)
}

pub fn draw_zoom(p: &Painter, r: Rect, v: &View, hot: &Hot) {
    let p = &p.with_clip_rect(r);
    let (w, h) = (r.width(), r.height());
    let g = zoom_geom(r);
    scope_grid(p, r, 20.0);
    // righello
    rect_fill(p, Rect::from_min_size(r.min, vec2(w, RULER)), rgb(0x0b0c0f));
    px_rect(p, r.left(), r.top() + RULER - 1.0, w, 1.0, rgba(255, 255, 255, 0.08));
    let Some(chans) = v.chans else {
        text(p, pos2(r.center().x, g.mid), Align2::CENTER_CENTER, "NESSUN FILE CARICATO", font(UI_BOLD, 10.0), rgba(255, 255, 255, 0.3), 0.0);
        return;
    };
    let (v0, v1) = (v.view_start, v.view_end);
    let span = v1 - v0;
    let spp = span / w as f64;
    let xf = |s: f64| r.left() + ((s - v0) / span * w as f64) as f32;
    let gain = v.gain_lin;
    let yf = |val: f64| g.mid - (val * gain) as f32 * g.amp;
    let sr = v.sr as f64;

    // griglia temporale + etichette
    let step = nice_step(spp / sr);
    let mut t = (v0 / sr / step).ceil() * step;
    let mono = font(MONO, MONO_PX);
    while t * sr < v1 {
        let x = xf(t * sr).round();
        px_rect(p, x, r.top() + RULER, 1.0, h - RULER, rgba(255, 255, 255, 0.07));
        px_rect(p, x, r.top() + RULER - 6.0, 1.0, 5.0, rgba(255, 255, 255, 0.35));
        text(p, pos2(x + 3.5, r.top() + 12.0), Align2::LEFT_BOTTOM, &fmt_ruler(t, step), mono.clone(), rgba(255, 255, 255, 0.5), 0.0);
        t += step;
    }

    // selezione: sfondo
    let sx = xf(v.start);
    let ex = xf(v.end);
    let a = sx.max(r.left());
    let b = ex.min(r.right());
    if b > a {
        rect_fill(p, Rect::from_min_max(pos2(a, g.top), pos2(b, r.bottom())), rgba(120, 170, 255, 0.07));
    }
    // linea centrale
    px_rect(p, r.left(), g.mid.round(), w, 1.0, rgba(255, 255, 255, 0.13));

    // forma d'onda
    let ppp = p.pixels_per_point();
    let cols = (w * ppp).round().max(1.0) as usize;
    let mut clipped = false;
    if spp > 1.2 {
        // colonne agganciate alla griglia assoluta dei campioni: scorrendo la vista la forma non "sfarfalla"
        let sd = span / cols as f64;
        let k0 = (v0 / sd).floor() as i64;
        let n = cols + 2;
        let (mut xs, mut tp, mut bt) = (Vec::with_capacity(n), Vec::with_capacity(n), Vec::with_capacity(n));
        for k in k0..k0 + n as i64 {
            let a = k as f64 * sd;
            let b = a + sd;
            if b < 0.0 || a > v.len as f64 {
                continue;
            }
            let (lo, hi) = dsp::range_min_max(chans, v.mip, a, b);
            if hi as f64 * gain > 1.0 || (lo as f64) * gain < -1.0 {
                clipped = true;
            }
            xs.push(xf(a + sd / 2.0));
            tp.push(yf(hi as f64));
            bt.push(yf(lo as f64));
        }
        let m = xs.len();
        if m > 1 {
            // prima si ammorbidisce, poi si limita all'area visibile: i picchi oltre il bordo restano
            // sempre appoggiati al bordo, a qualunque zoom
            soften(&mut tp);
            soften(&mut bt);
            for i in 0..m {
                tp[i] = tp[i].max(g.top).min(g.bot);
                bt[i] = bt[i].max(g.top).min(g.bot);
                if bt[i] - tp[i] < 0.9 {
                    let mm = (tp[i] + bt[i]) / 2.0;
                    tp[i] = mm - 0.45;
                    bt[i] = mm + 0.45;
                }
            }
            // ogni passata e' limitata alla sua fascia [lo, hi] (+2 px, il resto lo taglia il clip):
            // niente triangoli lunghi tutta l'altezza disegnati tre volte
            let draw = |pp: &Painter, k: std::ops::Range<usize>, lo: f32, hi: f32, edge: Color32, center: Color32, line: Option<Color32>| {
                let xs = &xs[k.clone()];
                let tp: Vec<f32> = tp[k.clone()].iter().map(|y| y.max(lo - 2.0).min(hi + 2.0)).collect();
                let bt: Vec<f32> = bt[k].iter().map(|y| y.max(lo - 2.0).min(hi + 2.0)).collect();
                env_fill(pp, xs, &tp, &bt, g.mid, g.amp, edge, center);
                let Some(line) = line else { return };
                polyline(pp, xs.iter().zip(&tp).map(|(x, y)| pos2(*x, *y)).collect(), 0.7, line);
                polyline(pp, xs.iter().zip(&bt).map(|(x, y)| pos2(*x, *y)).collect(), 0.7, line);
            };
            let (white, red) = clip_bands(p, r, &g, clipped);
            let (yt, yb) = (g.mid - g.amp, g.mid + g.amp);
            let (wlo, whi) = if clipped { (yt, yb) } else { (g.top, g.bot) };
            draw(&white, 0..m, wlo, whi, rgb(0xd3d8e6), rgb(0xfbfcff), Some(rgba(251, 252, 255, 0.55)));
            // parti oltre 0 dB in rosso: stessa forma, ritagliata fuori dalle linee di clip, solo
            // riempita come nel canvas (i tratti di contorno, a zig-zag sui picchi fitti, costavano
            // molto al driver). Una forma per fascia, limitata alla fascia: il resto lo taglia il clip.
            if let [top, bottom] = &red[..] {
                draw(top, 0..m, g.top, yt, RED, RED, None);
                draw(bottom, 0..m, yb, g.bot, RED, RED, None);
            }
        }
    } else {
        // zoom estremo: linea campione per campione
        let a = (v0.floor() as i64 - 1).max(0) as usize;
        let b = ((v1.ceil() as i64 + 1) as usize).min(v.len.saturating_sub(1));
        let nc = chans.len() as f64;
        let sample = |i: usize| chans.iter().map(|c| c[i] as f64).sum::<f64>() / nc;
        let mut pts = Vec::with_capacity(b.saturating_sub(a) + 1);
        for i in a..=b {
            let s = sample(i);
            if (s * gain).abs() > 1.0 {
                clipped = true;
            }
            pts.push(pos2(xf(i as f64), yf(s).max(g.top).min(g.bot)));
        }
        let (white, red) = clip_bands(p, r, &g, clipped);
        for (pp, line, dot) in std::iter::once((&white, rgb(0xf4f6fb), Color32::WHITE)).chain(red.iter().map(|rp| (rp, RED, RED))) {
            super::widgets::round_polyline(pp, &pts, 1.4, line);
            if spp < 0.12 {
                for q in &pts {
                    px_rect(pp, q.x - 1.5, q.y - 1.5, 3.0, 3.0, dot);
                }
            }
        }
    }

    // linee 0 dB (rosse se c'e' clipping nella vista)
    let lc = if clipped { rgba(255, 77, 77, 0.85) } else { rgba(255, 255, 255, 0.4) };
    px_rect(p, r.left(), (g.mid - g.amp).round(), w, 1.0, lc);
    px_rect(p, r.left(), (g.mid + g.amp).round(), w, 1.0, lc);
    text(
        p,
        pos2(r.left() + 6.0, g.mid - g.amp - 4.0),
        Align2::LEFT_BOTTOM,
        if clipped { "0 dB  CLIP" } else { "0 dB" },
        mono.clone(),
        if clipped { RED } else { rgba(255, 255, 255, 0.6) },
        0.0,
    );

    // fuori selezione: piu' scuro
    let dark = rgba(0, 0, 0, 0.24);
    if sx > r.left() {
        rect_fill(p, Rect::from_min_max(pos2(r.left(), g.top), pos2(sx.min(r.right()), r.bottom())), dark);
    }
    if ex < r.right() {
        rect_fill(p, Rect::from_min_max(pos2(ex.max(r.left()), g.top), pos2(r.right(), r.bottom())), dark);
    }

    // fade: sfumatura + curva d'inviluppo
    let fi = v.fade_in * sr / 1000.0;
    let fo = v.fade_out * sr / 1000.0;
    let sel_len = v.end - v.start;
    let fi_s = fi.min(sel_len);
    let fo_s = fo.min(sel_len);
    if fi_s > 0.0 {
        let (x0, x1) = (xf(v.start), xf(v.start + fi_s));
        if x1 > r.left() && x0 < r.right() {
            fill_hgrad(p, Rect::from_min_max(pos2(x0, g.top), pos2(x1, r.bottom())), rgba(0, 0, 0, 0.78), rgba(0, 0, 0, 0.0));
        }
    }
    if fo_s > 0.0 {
        let (x0, x1) = (xf(v.end - fo_s), xf(v.end));
        if x1 > r.left() && x0 < r.right() {
            fill_hgrad(p, Rect::from_min_max(pos2(x0, g.top), pos2(x1, r.bottom())), rgba(0, 0, 0, 0.0), rgba(0, 0, 0, 0.78));
        }
    }
    if (fi_s > 0.0 || fo_s > 0.0) && ex > r.left() && sx < r.right() {
        let xa = sx.max(r.left());
        let xb = ex.min(r.right());
        for sgn in [1.0f32, -1.0] {
            let mut pts = Vec::new();
            let mut x = xa;
            while x <= xb {
                let s = v0 + ((x - r.left()) / w) as f64 * span - v.start;
                let mut gg = 1.0;
                if fi_s > 0.0 && s < fi_s {
                    gg *= dsp::fade_gain(s / fi_s);
                }
                if fo_s > 0.0 && sel_len - s < fo_s {
                    gg *= dsp::fade_gain((sel_len - s) / fo_s);
                }
                pts.push(pos2(x, g.mid - sgn * gg as f32 * g.amp));
                x += 1.0;
            }
            if pts.len() > 1 {
                dashed_path(p, &pts, 1.4, blue_soft(0.9), 4.0, 3.0);
            }
        }
    }

    // marcatori transienti
    for &t in v.active_tr {
        let t = t as f64;
        if t < v0 || t > v1 {
            continue;
        }
        let x = xf(t);
        polygon(p, vec![pos2(x, r.bottom() - 7.0), pos2(x + 4.0, r.bottom()), pos2(x - 4.0, r.bottom())], BLUE);
    }

    // maniglie START / END (ancorate al bordo se fuori vista)
    let hs = hot.zoom_hover == Some(ZoomHit::Start) || hot.zoom_drag == Some(ZoomHit::Start);
    let he = hot.zoom_hover == Some(ZoomHit::End) || hot.zoom_drag == Some(ZoomHit::End);
    draw_handle(p, r, sx, true, hs);
    draw_handle(p, r, ex, false, he);

    // play cursor
    let cx = xf(v.cursor);
    if cx >= r.left() - 2.0 && cx <= r.right() + 2.0 {
        let hotc = hot.zoom_hover == Some(ZoomHit::Cursor) || hot.zoom_drag == Some(ZoomHit::Cursor);
        let (off, ww) = if hotc { (1.0, 2.0) } else { (0.75, 1.5) };
        px_rect(p, cx.round() - off, g.top, ww, h - RULER, Color32::WHITE);
        let t = r.top();
        fill_fan_fn(
            p,
            pos2(cx, t + 7.0),
            &[pos2(cx - 6.0, t + 2.0), pos2(cx + 6.0, t + 2.0), pos2(cx + 6.0, t + 9.0), pos2(cx, t + RULER - 1.0), pos2(cx - 6.0, t + 9.0)],
            |_| Color32::WHITE,
        );
    } else {
        // indicatore: il cursore e' fuori vista
        let c = rgba(255, 255, 255, 0.7);
        let y = r.top() + RULER + 34.0;
        let (aw, gap) = (4.0, 4.0);
        if cx < r.left() {
            let tr = text(p, pos2(r.left() + 4.0 + aw + gap, y), Align2::LEFT_BOTTOM, "PLAY", mono, c, 0.0);
            arrow(p, pos2(r.left() + 4.0, tr.center().y), aw, true, c);
        } else {
            let tr = text(p, pos2(r.right() - 4.0 - aw - gap, y), Align2::RIGHT_BOTTOM, "PLAY", mono, c, 0.0);
            arrow(p, pos2(tr.right() + gap, tr.center().y), aw, false, c);
        }
    }
}

fn draw_handle(p: &Painter, r: Rect, x_abs: f32, is_start: bool, hot: bool) {
    let (w, h) = (r.width(), r.height());
    let mut x = x_abs - r.left();
    let mut anchored = 0;
    if x < 0.0 {
        anchored = -1;
        x = 1.0;
    } else if x > w {
        anchored = 1;
        x = w - 1.0;
    }
    let col = if anchored != 0 {
        AMBER
    } else if hot {
        Color32::WHITE
    } else {
        rgba(225, 235, 255, 0.9)
    };
    let top = r.top() + RULER;
    if anchored != 0 {
        dashed(p, pos2(r.left() + x, top), pos2(r.left() + x, r.bottom()), 2.0, col, 5.0, 4.0);
        // bagliore sul bordo
        let gr = if anchored < 0 {
            Rect::from_min_size(pos2(r.left(), top), vec2(16.0, h - RULER))
        } else {
            Rect::from_min_size(pos2(r.right() - 16.0, top), vec2(16.0, h - RULER))
        };
        let (c0, c1) = (rgba(255, 174, 61, 0.35), rgba(255, 174, 61, 0.0));
        if anchored < 0 {
            fill_hgrad(p, gr, c0, c1);
        } else {
            fill_hgrad(p, gr, c1, c0);
        }
    } else {
        let (off, ww) = if hot { (1.0, 2.0) } else { (0.5, 1.0) };
        px_rect(p, r.left() + x.round() - off, top, ww, h - RULER, col);
    }
    // linguetta: START in alto, END in basso
    // (le frecce sono triangoli disegnati: i caratteri ◀ ▶ nel font di riserva diventano emoji)
    let label = if is_start { "START" } else { "END" };
    let f = font(UI_BOLD, 9.0);
    let (aw, gap) = (5.0, 4.0);
    let lw = text_width(p, label, f.clone(), 0.0);
    let tw = lw + 10.0 + if anchored != 0 { aw + gap } else { 0.0 };
    let th = 15.0;
    let ty = if is_start { top + 4.0 } else { r.bottom() - th - 10.0 };
    let mut tx = if is_start { x } else { x - tw };
    if anchored < 0 {
        tx = x;
    }
    if anchored > 0 {
        tx = x - tw;
    }
    tx = tx.max(0.0).min(w - tw);
    let tr = Rect::from_min_size(pos2(r.left() + tx, ty), vec2(tw, th));
    fill_rr(p, tr, 3.0, col);
    let ink = rgb(0x0a0b0d);
    let cy = tr.center().y;
    let lx = if anchored < 0 { tr.left() + 5.0 + aw + gap } else { tr.left() + 5.0 };
    text(p, pos2(lx, cy + 0.5), Align2::LEFT_CENTER, label, f, ink, 0.0);
    match anchored {
        -1 => arrow(p, pos2(tr.left() + 5.0, cy), aw, true, ink),
        1 => arrow(p, pos2(lx + lw + gap, cy), aw, false, ink),
        _ => {}
    }
}

/// triangolo pieno (freccia) largo w, con il lato sinistro in x0 e centrato verticalmente su y
fn arrow(p: &Painter, at: Pos2, w: f32, left: bool, c: Color32) {
    let h = w * 1.25;
    let (x0, x1) = (at.x, at.x + w);
    let pts = if left {
        vec![pos2(x0, at.y), pos2(x1, at.y - h / 2.0), pos2(x1, at.y + h / 2.0)]
    } else {
        vec![pos2(x1, at.y), pos2(x0, at.y + h / 2.0), pos2(x0, at.y - h / 2.0)]
    };
    polygon(p, pts, c);
}

/// rettangoli delle linguette (per il mouse): come in hitZoom
pub fn zoom_hit(r: Rect, v: &View, x: f32, y: f32) -> ZoomHit {
    let (w, h) = (r.width(), r.height());
    if y < RULER {
        return ZoomHit::Cursor;
    }
    let span = v.view_end - v.view_start;
    let zx = |s: f64| ((s - v.view_start) / span * w as f64) as f32;
    let cl = |val: f32| val.max(1.0).min(w - 1.0);
    let sx = cl(zx(v.start));
    let ex = cl(zx(v.end));
    let tol = 7.0;
    if y >= RULER + 2.0 && y <= RULER + 21.0 && x >= sx - 4.0 && x <= sx + 56.0 {
        return ZoomHit::Start;
    }
    if y >= h - 27.0 && y <= h - 8.0 && x >= ex - 52.0 && x <= ex + 4.0 {
        return ZoomHit::End;
    }
    let ds = (x - sx).abs();
    let de = (x - ex).abs();
    if ds <= tol && de <= tol {
        return if y < h / 2.0 { ZoomHit::Start } else { ZoomHit::End };
    }
    if ds <= tol {
        return ZoomHit::Start;
    }
    if de <= tol {
        return ZoomHit::End;
    }
    let cx = zx(v.cursor);
    if (x - cx).abs() <= 4.0 {
        return ZoomHit::Cursor;
    }
    ZoomHit::Pending
}

// ================================ EQ / SPETTRO ============================
pub const F0: f64 = 20.0;
pub const F1: f64 = 20000.0;
const EQ_RANGE: f32 = 24.0;
const SPEC_MAX: f32 = -12.0;
const SPEC_MIN: f32 = -108.0;
pub const NPTS: usize = 360;
const SPEC_K: [f32; 7] = [0.15, 0.45, 0.8, 1.0, 0.8, 0.45, 0.15];

pub fn freqs() -> Vec<f64> {
    (0..NPTS).map(|i| F0 * (F1 / F0).powf(i as f64 / (NPTS - 1) as f64)).collect()
}

pub struct EqGeom {
    pub r: Rect,
    pub bottom: f32,
    pub zero: f32,
    pub scale: f32,
}
impl EqGeom {
    pub fn new(r: Rect) -> Self {
        let bottom = r.height() - 16.0;
        let zero = bottom * 0.5;
        EqGeom { r, bottom, zero, scale: bottom * 0.44 / EQ_RANGE }
    }
    pub fn fx(&self, f: f64) -> f32 {
        self.r.left() + ((f / F0).ln() / (F1 / F0).ln()) as f32 * self.r.width()
    }
    pub fn xf(&self, x: f32) -> f64 {
        F0 * (F1 / F0).powf(((x - self.r.left()) / self.r.width()).clamp(0.0, 1.0) as f64)
    }
    pub fn y(&self, db: f64) -> f32 {
        self.r.top() + self.zero - db as f32 * self.scale
    }
    pub fn ydb(&self, y: f32) -> f64 {
        ((self.r.top() + self.zero - y) / self.scale) as f64
    }
    pub fn sy(&self, db: f32) -> f32 {
        self.r.top() + (SPEC_MAX - db) / (SPEC_MAX - SPEC_MIN) * self.bottom
    }
}

/// da spettro "per bin" (dB) a valori sui punti log, con inclinazione +4.5 dB/ottava
pub fn spec_to_points(bins_db: &[f32], sr: f64, freqs: &[f64], out: &mut [f32]) {
    let nb = bins_db.len();
    let hz = sr / 2.0 / nb as f64;
    let fin = |v: f32| if v > -200.0 { v } else { -200.0 };
    for i in 0..NPTS {
        let f = freqs[i];
        let flo = if i > 0 { (freqs[i - 1] * f).sqrt() } else { f };
        let fhi = if i < NPTS - 1 { (freqs[i + 1] * f).sqrt() } else { f };
        let k0 = (flo / hz).floor() as i64;
        let k1 = (fhi / hz).ceil() as i64;
        let mut o;
        if k1 - k0 <= 1 {
            let kf = f / hz;
            let k = kf.floor() as usize;
            let fr = (kf - k as f64) as f32;
            let a = fin(bins_db[k.min(nb - 1)]);
            let b = fin(bins_db[(k + 1).min(nb - 1)]);
            o = a + (b - a) * fr;
        } else {
            let (mut pw, mut n) = (0f64, 0usize);
            let mut k = k0.max(0) as usize;
            while (k as i64) < k1 && k < nb {
                pw += 10f64.powf(bins_db[k] as f64 / 10.0);
                n += 1;
                k += 1;
            }
            o = if n > 0 { (10.0 * (pw / n as f64 + 1e-20).log10()) as f32 } else { -200.0 };
        }
        if f > sr / 2.0 {
            o = -200.0;
        }
        o += (4.5 * (f / 1000.0).log2()) as f32;
        out[i] = if o > -200.0 { o } else { -200.0 };
    }
}

/// curva morbida tra i punti (quadratiche sui punti medi)
fn smooth_points(xs: &[f32], ys: &[f32]) -> Vec<Pos2> {
    let n = xs.len();
    let mut out = Vec::with_capacity(n * 3);
    out.push(pos2(xs[0], ys[0]));
    let mut prev = pos2(xs[0], ys[0]);
    for i in 1..n - 1 {
        let c = pos2(xs[i], ys[i]);
        let e = pos2((xs[i] + xs[i + 1]) / 2.0, (ys[i] + ys[i + 1]) / 2.0);
        for k in 1..=3 {
            let t = k as f32 / 3.0;
            let u = 1.0 - t;
            out.push(pos2(u * u * prev.x + 2.0 * u * t * c.x + t * t * e.x, u * u * prev.y + 2.0 * u * t * c.y + t * t * e.y));
        }
        prev = e;
    }
    out.push(pos2(xs[n - 1], ys[n - 1]));
    out
}

/// maniglie delle bande attive (per il mouse): posizione per banda
pub fn eq_handles(r: Rect, eq: &EqParams) -> Vec<(Band, Pos2)> {
    let e = EqGeom::new(r);
    let mut v = Vec::new();
    for b in dsp::BANDS {
        if !eq.band_on(b) {
            continue;
        }
        let (f, y) = match b {
            Band::Hp => (eq.hp.freq, e.y(0.0)),
            Band::Bell => (eq.bell.freq, e.y(eq.bell.gain)),
            Band::Lp => (eq.lp.freq, e.y(0.0)),
        };
        v.push((b, pos2(e.fx(f), y)));
    }
    v
}

pub fn draw_eq(p: &Painter, r: Rect, v: &View, hot: &Hot, spec: Option<&[f32]>, band_resp: &[(Band, Vec<f64>)], freqs: &[f64]) {
    let p = &p.with_clip_rect(r);
    let (w, h) = (r.width(), r.height());
    scope_grid(p, r, 22.0);
    let e = EqGeom::new(r);
    let mono = font(MONO, MONO_PX);
    // griglia frequenze
    let marks = [
        20, 30, 40, 50, 60, 70, 80, 90, 100, 200, 300, 400, 500, 600, 700, 800, 900, 1000, 2000, 3000, 4000, 5000, 6000, 7000, 8000, 9000, 10000, 20000,
    ];
    for f in marks {
        let lab = match f {
            50 => Some("50"),
            100 => Some("100"),
            200 => Some("200"),
            500 => Some("500"),
            1000 => Some("1k"),
            2000 => Some("2k"),
            5000 => Some("5k"),
            10000 => Some("10k"),
            _ => None,
        };
        let x = e.fx(f as f64).round();
        let c = if lab.is_some() { rgba(255, 255, 255, 0.09) } else { rgba(255, 255, 255, 0.035) };
        px_rect(p, x, r.top(), 1.0, e.bottom, c);
        if let Some(l) = lab {
            text(p, pos2(x + 0.5, r.top() + h - 4.0), Align2::CENTER_BOTTOM, l, mono.clone(), rgba(255, 255, 255, 0.4), 0.0);
        }
    }
    px_rect(p, r.left(), r.top() + e.bottom, w, 1.0, rgb(0x08090b));
    // griglia dB (EQ)
    for db in [-18, -12, -6, 6, 12, 18] {
        let y = e.y(db as f64).round();
        px_rect(p, r.left(), y, w, 1.0, rgba(255, 255, 255, 0.05));
        let s = if db > 0 { format!("+{db}") } else { format!("{db}") };
        text(p, pos2(r.right() - 4.0, y - 2.0), Align2::RIGHT_BOTTOM, &s, mono.clone(), rgba(255, 255, 255, 0.3), 0.0);
    }

    // spettro (levigato: media gaussiana su ~1/12 di ottava + curve morbide)
    if let Some(sp) = spec {
        let mut xs = vec![0f32; NPTS];
        let mut ys = vec![0f32; NPTS];
        for i in 0..NPTS {
            let (mut acc, mut wt) = (0f32, 0f32);
            for j in -3i32..=3 {
                let k = i as i32 + j;
                if k < 0 || k >= NPTS as i32 {
                    continue;
                }
                let val = if sp[k as usize] > -200.0 { sp[k as usize] } else { -200.0 };
                let ww = SPEC_K[(j + 3) as usize];
                acc += val * ww;
                wt += ww;
            }
            xs[i] = e.fx(freqs[i]);
            ys[i] = e.sy(acc / wt).max(r.top()).min(r.top() + e.bottom);
        }
        let pts = smooth_points(&xs, &ys);
        // riempimento sotto la curva, gradiente verticale
        let bottom = r.top() + e.bottom;
        let col = |y: f32| lerp_color(rgba(255, 255, 255, 0.22), rgba(255, 255, 255, 0.02), (y - r.top()) / e.bottom);
        let mut m = Mesh::default();
        for q in &pts {
            m.vertices.push(Vertex { pos: *q, uv: WHITE_UV, color: col(q.y) });
            m.vertices.push(Vertex { pos: pos2(q.x, bottom), uv: WHITE_UV, color: col(bottom) });
        }
        for i in 0..(pts.len() - 1) as u32 {
            m.add_triangle(2 * i, 2 * i + 2, 2 * i + 1);
            m.add_triangle(2 * i + 2, 2 * i + 3, 2 * i + 1);
        }
        p.add(Shape::mesh(m));
        let lc = if v.playing { rgba(255, 255, 255, 0.95) } else { rgba(255, 255, 255, 0.6) };
        polyline(p, pts, 1.5, lc);
    }

    // linea 0 dB EQ
    px_rect(p, r.left(), e.y(0.0).round(), w, 1.0, rgba(255, 255, 255, 0.55));

    // curve EQ (solo bande attive)
    let any_on = v.eq.hp.on || v.eq.bell.on || v.eq.lp.on;
    if !any_on {
        text(
            p,
            pos2(r.left() + 10.0, r.top() + 16.0),
            Align2::LEFT_BOTTOM,
            "EQ IN BYPASS — accendi HIGH PASS · BELL · LOW PASS con le icone sotto lo schermo",
            font(UI_BOLD, 10.0),
            rgba(255, 255, 255, 0.32),
            0.0,
        );
    }
    for (band, resp) in band_resp {
        let band = *band;
        if !v.eq.band_on(band) {
            continue;
        }
        let hotb = hot.eq_hot == Some(band);
        let pts: Vec<Pos2> = (0..NPTS).map(|i| pos2(e.fx(freqs[i]), e.y(resp[i]).min(r.top() + e.bottom + 2.0))).collect();
        // riempimento verso lo zero
        let zero = e.y(0.0);
        let fill = blue_soft(if hotb { 0.16 } else { 0.09 });
        let mut m = Mesh::default();
        for q in &pts {
            m.vertices.push(Vertex { pos: *q, uv: WHITE_UV, color: fill });
            m.vertices.push(Vertex { pos: pos2(q.x, zero), uv: WHITE_UV, color: fill });
        }
        for i in 0..(pts.len() - 1) as u32 {
            m.add_triangle(2 * i, 2 * i + 2, 2 * i + 1);
            m.add_triangle(2 * i + 2, 2 * i + 3, 2 * i + 1);
        }
        p.add(Shape::mesh(m));
        // bagliore (shadowBlur) + linea
        // shadowBlur 8 (14 se attiva): sfocatura gaussiana con sigma = blur / 2
        let (blur, lw) = if hotb { (14.0, 3.0) } else { (8.0, 2.3) };
        curve_glow(p, &pts, lw, blur / 2.0, BLUE);
        polyline(p, pts.clone(), lw, BLUE);
        // maniglia
        let (hx, hy) = match band {
            Band::Hp => (e.fx(v.eq.hp.freq), e.y(0.0)),
            Band::Bell => (e.fx(v.eq.bell.freq), e.y(v.eq.bell.gain)),
            Band::Lp => (e.fx(v.eq.lp.freq), e.y(0.0)),
        };
        let rad = if hotb { 8.0 } else { 6.5 };
        p.circle_filled(pos2(hx, hy), rad + 1.0, rgb(0x04070c));
        p.circle_filled(pos2(hx, hy), rad - 1.0, if hotb { Color32::WHITE } else { BLUE });
        let lbl = match band {
            Band::Hp => "HP",
            Band::Lp => "LP",
            Band::Bell => "BELL",
        };
        text(p, pos2(hx, hy - 10.0), Align2::CENTER_BOTTOM, lbl, font(UI_BOLD, 9.0), BLUE, 0.0);
        if hotb {
            let info = match band {
                Band::Bell => format!(
                    "{}  {}{:.1} dB  Q {:.2}",
                    dsp::fmt_hz(v.eq.bell.freq),
                    if v.eq.bell.gain > 0.0 { "+" } else { "" },
                    v.eq.bell.gain,
                    v.eq.bell.q
                ),
                Band::Hp => format!("{}  {} dB/oct", dsp::fmt_hz(v.eq.hp.freq), v.eq.hp.slope),
                Band::Lp => format!("{}  {} dB/oct", dsp::fmt_hz(v.eq.lp.freq), v.eq.lp.slope),
            };
            let cx = hx.max(r.left() + 70.0).min(r.right() - 70.0);
            text(p, pos2(cx, hy + 25.0), Align2::CENTER_BOTTOM, &info, mono.clone(), rgba(255, 255, 255, 0.85), 0.0);
        }
    }
}

// ================================ METER ===================================
#[derive(Clone, Copy)]
pub struct MeterLevels {
    pub l: f32,
    pub r: f32,
    pub pl: f32,
    pub pr: f32,
}

pub fn draw_meter(p: &Painter, r: Rect, lv: &MeterLevels) {
    let (w, h) = (r.width(), r.height());
    let n = 34usize;
    let gap = 2.2;
    let seg_h = (h - gap * (n - 1) as f32) / n as f32;
    let col_w = (w - 4.0) / 2.0;
    let db_of = |i: usize| -48.0 + (51.0 * i as f32) / (n - 1) as f32;
    for ch in 0..2 {
        let x = r.left() + ch as f32 * (col_w + 4.0);
        let (val, pk) = if ch == 0 { (lv.l, lv.pl) } else { (lv.r, lv.pr) };
        for i in 0..n {
            let db = db_of(i);
            let y = r.bottom() - (i + 1) as f32 * seg_h - i as f32 * gap;
            let lit = val >= db;
            let is_peak = (pk - db).abs() < 51.0 / (n - 1) as f32 / 2.0 + 0.01 && pk > -48.0;
            let on = lit || is_peak;
            let col = if db > 0.0 {
                if on {
                    rgb(0xff4d4d)
                } else {
                    rgba(255, 77, 77, 0.13)
                }
            } else if db > -6.0 {
                if on {
                    rgb(0xffae3d)
                } else {
                    rgba(255, 255, 255, 0.08)
                }
            } else if on {
                rgb(0xf2f4fa)
            } else {
                rgba(255, 255, 255, 0.08)
            };
            let sr = Rect::from_min_size(pos2(x + col_w * 0.18, y), vec2(col_w * 0.64, seg_h));
            p.rect_filled(sr, egui::CornerRadius::same(1), col);
        }
    }
}
