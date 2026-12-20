// =====================================================================
//  Primitive di disegno: gradienti, ombre, bagliori, testo.
//  Servono a riprodurre gli effetti CSS (linear/radial/conic-gradient,
//  box-shadow interne ed esterne, text-shadow) con le mesh di egui.
// =====================================================================
use egui::epaint::{Mesh, PathShape, PathStroke, RectShape, Vertex, WHITE_UV};
use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontFamily, FontId, Galley, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2};
use std::sync::Arc;

// ------------------------------- colori -------------------------------
pub const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}
pub fn rgba(r: u8, g: u8, b: u8, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(r, g, b, (a.clamp(0.0, 1.0) * 255.0).round() as u8)
}
/// interpolazione come i gradienti CSS/canvas: sRGB con alfa premoltiplicato
/// (Color32 e' gia' premoltiplicato, quindi basta interpolare i byte)
pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let ch = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(ch(a.r(), b.r()), ch(a.g(), b.g()), ch(a.b(), b.b()), ch(a.a(), b.a()))
}
/// colore di un gradiente a fermate (posizioni 0..1 crescenti) nel punto t
pub fn grad_at(stops: &[(f32, Color32)], t: f32) -> Color32 {
    let first = stops[0];
    if t <= first.0 {
        return first.1;
    }
    for w in stops.windows(2) {
        let (a, b) = (w[0], w[1]);
        if t <= b.0 {
            let span = (b.0 - a.0).max(1e-6);
            return lerp_color(a.1, b.1, (t - a.0) / span);
        }
    }
    stops[stops.len() - 1].1
}
/// stesso colore con l'opacita' moltiplicata per a
pub fn with_alpha(c: Color32, a: f32) -> Color32 {
    let u = c.to_srgba_unmultiplied();
    Color32::from_rgba_unmultiplied(u[0], u[1], u[2], (u[3] as f32 * a.clamp(0.0, 1.0)).round() as u8)
}
#[inline]
fn vtx(p: Pos2, c: Color32) -> Vertex {
    Vertex { pos: p, uv: WHITE_UV, color: c }
}

// ------------------------- rettangoli arrotondati -------------------------
/// estensione orizzontale [x0, x1] di un rettangolo arrotondato alla quota y
fn rr_span(rect: Rect, r: f32, y: f32) -> (f32, f32) {
    let r = r.min(rect.width() / 2.0).min(rect.height() / 2.0).max(0.0);
    let dy = if y < rect.top() + r {
        rect.top() + r - y
    } else if y > rect.bottom() - r {
        y - (rect.bottom() - r)
    } else {
        0.0
    };
    let dx = if dy > 0.0 { r - (r * r - dy.min(r) * dy.min(r)).max(0.0).sqrt() } else { 0.0 };
    (rect.left() + dx, rect.right() - dx)
}

/// righe (quote y) per la mesh di un rettangolo arrotondato: fitte negli angoli
fn rr_rows(rect: Rect, r: f32, extra: &[f32]) -> Vec<f32> {
    let r = r.min(rect.width() / 2.0).min(rect.height() / 2.0).max(0.0);
    let mut ys = vec![rect.top(), rect.bottom()];
    if r > 0.0 {
        let n = (r * 1.2).ceil().clamp(3.0, 24.0) as usize;
        for k in 1..=n {
            // distribuzione piu' fitta vicino al bordo (dove la curva e' piu' orizzontale)
            let t = k as f32 / n as f32;
            let d = r * (1.0 - (t * std::f32::consts::FRAC_PI_2).cos());
            ys.push(rect.top() + d);
            ys.push(rect.bottom() - d);
        }
    }
    for &y in extra {
        if y > rect.top() && y < rect.bottom() {
            ys.push(y);
        }
    }
    ys.sort_by(|a, b| a.partial_cmp(b).unwrap());
    ys.dedup_by(|a, b| (*a - *b).abs() < 0.05);
    ys
}

/// riempie un rettangolo arrotondato con un colore funzione della quota (gradiente verticale)
pub fn fill_rr_fn(p: &Painter, rect: Rect, r: f32, extra_rows: &[f32], color: impl Fn(f32) -> Color32) {
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    let f = 1.0 / p.pixels_per_point(); // larghezza della sfumatura antialias
    let ys = rr_rows(rect, r, extra_rows);
    let mut m = Mesh::default();
    let mut prev: Option<u32> = None;
    for (i, &y) in ys.iter().enumerate() {
        let (x0, x1) = rr_span(rect, r, y);
        let c = color(y);
        let base = m.vertices.len() as u32;
        // per riga: [feather sx, sx, dx, feather dx]
        m.vertices.push(vtx(pos2(x0 - f * 0.5, y), Color32::TRANSPARENT));
        m.vertices.push(vtx(pos2(x0 + f * 0.5, y), c));
        m.vertices.push(vtx(pos2(x1 - f * 0.5, y), c));
        m.vertices.push(vtx(pos2(x1 + f * 0.5, y), Color32::TRANSPARENT));
        if let Some(pb) = prev {
            for k in 0..3 {
                m.add_triangle(pb + k, pb + k + 1, base + k);
                m.add_triangle(pb + k + 1, base + k + 1, base + k);
            }
        }
        prev = Some(base);
        // bordo superiore / inferiore sfumato
        if i == 0 || i == ys.len() - 1 {
            let dy = if i == 0 { -f } else { f };
            let b2 = m.vertices.len() as u32;
            m.vertices.push(vtx(pos2(x0 + f * 0.5, y + dy), Color32::TRANSPARENT));
            m.vertices.push(vtx(pos2(x1 - f * 0.5, y + dy), Color32::TRANSPARENT));
            m.add_triangle(base + 1, base + 2, b2);
            m.add_triangle(base + 2, b2 + 1, b2);
        }
    }
    p.add(Shape::mesh(m));
}

/// gradiente verticale (CSS linear-gradient 180deg)
pub fn fill_rr_vgrad(p: &Painter, rect: Rect, r: f32, stops: &[(f32, Color32)]) {
    let rows: Vec<f32> = stops.iter().map(|s| rect.top() + s.0 * rect.height()).collect();
    fill_rr_fn(p, rect, r, &rows, |y| grad_at(stops, (y - rect.top()) / rect.height().max(1e-3)));
}

pub fn fill_rr(p: &Painter, rect: Rect, r: f32, c: Color32) {
    p.add(RectShape::filled(rect, cr(r), c));
}
pub fn cr(r: f32) -> CornerRadius {
    CornerRadius::same(r.round().clamp(0.0, 255.0) as u8)
}

/// percorso chiuso di un rettangolo arrotondato (in senso orario), `n` punti per angolo
pub fn rr_path(rect: Rect, r: f32, n: usize) -> Vec<Pos2> {
    let r = r.min(rect.width() / 2.0).min(rect.height() / 2.0).max(0.0);
    let mut pts = Vec::with_capacity(n * 4);
    let corners = [
        (pos2(rect.left() + r, rect.top() + r), std::f32::consts::PI),
        (pos2(rect.right() - r, rect.top() + r), 1.5 * std::f32::consts::PI),
        (pos2(rect.right() - r, rect.bottom() - r), 0.0),
        (pos2(rect.left() + r, rect.bottom() - r), 0.5 * std::f32::consts::PI),
    ];
    for (c, a0) in corners {
        for k in 0..n {
            let a = a0 + std::f32::consts::FRAC_PI_2 * k as f32 / (n - 1).max(1) as f32;
            pts.push(pos2(c.x + r * a.cos(), c.y + r * a.sin()));
        }
    }
    pts
}

/// anello tra due rettangoli arrotondati con colori diversi (bordo esterno / interno)
fn ring(p: &Painter, outer: &[Pos2], inner: &[Pos2], c_out: Color32, c_in: Color32) {
    let n = outer.len() as u32;
    let mut m = Mesh::default();
    for i in 0..outer.len() {
        m.vertices.push(vtx(outer[i], c_out));
        m.vertices.push(vtx(inner[i], c_in));
    }
    for i in 0..n {
        let j = (i + 1) % n;
        m.add_triangle(2 * i, 2 * j, 2 * i + 1);
        m.add_triangle(2 * j, 2 * j + 1, 2 * i + 1);
    }
    p.add(Shape::mesh(m));
}

fn inset_rect(rect: Rect, t: f32, r: f32, b: f32, l: f32) -> Rect {
    Rect::from_min_max(pos2(rect.left() + l, rect.top() + t), pos2(rect.right() - r, rect.bottom() - b))
}

/// box-shadow inset senza sfocatura (es. "inset 0 1px 0 rgba(255,255,255,.24)"): una "falce" lungo un bordo
pub fn inset_band(p: &Painter, rect: Rect, r: f32, dx: f32, dy: f32, c: Color32) {
    const N: usize = 10;
    let outer = rr_path(rect, r, N);
    let inner_r = inset_rect(rect, dy.max(0.0), (-dx).max(0.0), (-dy).max(0.0), dx.max(0.0));
    let inner = rr_path(inner_r, r, N);
    ring(p, &outer, &inner, c, c);
}

fn erf(x: f32) -> f32 {
    // Abramowitz-Stegun 7.1.26
    let t = 1.0 / (1.0 + 0.3275911 * x.abs());
    let y = 1.0 - (((((1.061405429 * t - 1.453152027) * t) + 1.421413741) * t - 0.284496736) * t + 0.254829592) * t * (-x * x).exp();
    if x >= 0.0 {
        y
    } else {
        -y
    }
}
fn phi(x: f32) -> f32 {
    0.5 * (1.0 + erf(x * std::f32::consts::FRAC_1_SQRT_2))
}

/// coordinate della griglia: fitte entro `ext` dai due bordi, una sola cella nel mezzo
fn edge_grid(a: f32, b: f32, ext_a: f32, ext_b: f32) -> Vec<f32> {
    let mut v = vec![a];
    let n = 14;
    let ea = ext_a.min((b - a) / 2.0);
    let eb = ext_b.min((b - a) / 2.0);
    for i in 1..=n {
        v.push(a + ea * i as f32 / n as f32);
    }
    for i in (0..n).rev() {
        let x = b - eb * i as f32 / n as f32;
        if x > *v.last().unwrap() + 0.01 {
            v.push(x);
        }
    }
    if *v.last().unwrap() < b {
        v.push(b);
    }
    v
}

/// box-shadow inset sfocata (es. "inset 0 2px 4px rgba(0,0,0,.95)"):
/// ombra = 1 - copertura gaussiana del "buco" spostato di dy
pub fn inset_shadow(p: &Painter, rect: Rect, _r: f32, dy: f32, blur: f32, c: Color32) {
    let sig = (blur / 2.0).max(0.3);
    let ext = 3.0 * sig + dy.abs() + 1.0;
    let xs = edge_grid(rect.left(), rect.right(), ext, ext);
    let ys = edge_grid(rect.top(), rect.bottom(), ext + dy.max(0.0), ext + (-dy).max(0.0));
    let (l, r) = (rect.left(), rect.right());
    let (t, b) = (rect.top() + dy, rect.bottom() + dy);
    let gx: Vec<f32> = xs.iter().map(|&x| phi((x - l) / sig) - phi((x - r) / sig)).collect();
    let gy: Vec<f32> = ys.iter().map(|&y| phi((y - t) / sig) - phi((y - b) / sig)).collect();
    let mut m = Mesh::default();
    let nx = xs.len() as u32;
    for (j, &y) in ys.iter().enumerate() {
        for (i, &x) in xs.iter().enumerate() {
            let a = (1.0 - gx[i] * gy[j]).clamp(0.0, 1.0);
            m.vertices.push(Vertex { pos: pos2(x, y), uv: WHITE_UV, color: with_alpha(c, a) });
        }
    }
    for j in 0..ys.len() as u32 - 1 {
        for i in 0..nx - 1 {
            let k = j * nx + i;
            // salta le celle interne completamente trasparenti
            if m.vertices[k as usize].color.a() == 0
                && m.vertices[(k + 1) as usize].color.a() == 0
                && m.vertices[(k + nx) as usize].color.a() == 0
                && m.vertices[(k + nx + 1) as usize].color.a() == 0
            {
                continue;
            }
            m.add_triangle(k, k + 1, k + nx);
            m.add_triangle(k + 1, k + nx + 1, k + nx);
        }
    }
    p.add(Shape::mesh(m));
}

/// box-shadow esterna sfocata
pub fn shadow(p: &Painter, rect: Rect, r: f32, off: Vec2, blur: f32, spread: f32, c: Color32) {
    let rr = rect.translate(off).expand(spread);
    if blur <= 0.0 {
        fill_rr(p, rr, r + spread, c);
    } else {
        p.add(RectShape::filled(rr, cr(r + spread), c).with_blur_width(blur));
    }
}

/// anello di 1px fuori dal bordo ("0 0 0 1px ...")
pub fn outline(p: &Painter, rect: Rect, r: f32, w: f32, c: Color32) {
    p.add(RectShape::stroke(rect, cr(r), Stroke::new(w, c), StrokeKind::Outside));
}
pub fn outline_inside(p: &Painter, rect: Rect, r: f32, w: f32, c: Color32) {
    p.add(RectShape::stroke(rect, cr(r), Stroke::new(w, c), StrokeKind::Inside));
}

/// bagliore circolare (box-shadow colorata attorno a un LED rotondo/quadrato)
pub fn glow(p: &Painter, rect: Rect, r: f32, blur: f32, c: Color32) {
    p.add(RectShape::filled(rect, cr(r), c).with_blur_width(blur * 2.0));
}

// ------------------------- dischi (manopole) -------------------------
/// disco con colore funzione della posizione (coordinate normalizzate -1..1 rispetto al centro)
pub fn fill_disk_fn(p: &Painter, c: Pos2, rad: f32, color: impl Fn(Vec2) -> Color32) {
    let rings = 18usize;
    let segs = 72usize;
    let f = 1.0 / p.pixels_per_point();
    let mut m = Mesh::default();
    m.vertices.push(vtx(c, color(Vec2::ZERO)));
    for ri in 1..=rings {
        let rr = rad * ri as f32 / rings as f32;
        let rr = if ri == rings { rr - f * 0.5 } else { rr };
        for s in 0..segs {
            let a = s as f32 / segs as f32 * std::f32::consts::TAU;
            let d = vec2(a.cos(), a.sin());
            m.vertices.push(vtx(c + d * rr, color(d * (rr / rad))));
        }
    }
    // anello di antialias
    for s in 0..segs {
        let a = s as f32 / segs as f32 * std::f32::consts::TAU;
        let d = vec2(a.cos(), a.sin());
        let col = color(d);
        m.vertices.push(vtx(c + d * (rad + f * 0.5), Color32::TRANSPARENT.lerp_to_gamma(col, 0.0)));
    }
    let seg = segs as u32;
    for s in 0..seg {
        m.add_triangle(0, 1 + s, 1 + (s + 1) % seg);
    }
    for ri in 0..rings as u32 {
        let a0 = 1 + ri * seg;
        let b0 = 1 + (ri + 1) * seg;
        for s in 0..seg {
            let s1 = (s + 1) % seg;
            m.add_triangle(a0 + s, b0 + s, a0 + s1);
            m.add_triangle(a0 + s1, b0 + s, b0 + s1);
        }
    }
    p.add(Shape::mesh(m));
}

/// settori alternati (repeating-conic-gradient della zigrinatura); `rot` in radianti
pub fn conic_segments(p: &Painter, c: Pos2, rad: f32, n: usize, rot: f32, a: Color32, b: Color32) {
    let mut m = Mesh::default();
    let f = 1.0 / p.pixels_per_point();
    for i in 0..n {
        let a0 = rot + i as f32 / n as f32 * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
        let a1 = rot + (i + 1) as f32 / n as f32 * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
        let col = if i % 2 == 0 { a } else { b };
        let base = m.vertices.len() as u32;
        m.vertices.push(vtx(c, col));
        let sub = 3;
        for k in 0..=sub {
            let ang = a0 + (a1 - a0) * k as f32 / sub as f32;
            m.vertices.push(vtx(c + vec2(ang.cos(), ang.sin()) * (rad - f * 0.5), col));
        }
        for k in 0..sub as u32 {
            m.add_triangle(base, base + 1 + k, base + 2 + k);
        }
        // antialias sul bordo esterno
        let b2 = m.vertices.len() as u32;
        for k in 0..=sub {
            let ang = a0 + (a1 - a0) * k as f32 / sub as f32;
            m.vertices.push(vtx(c + vec2(ang.cos(), ang.sin()) * (rad + f * 0.5), Color32::TRANSPARENT));
        }
        for k in 0..sub as u32 {
            m.add_triangle(base + 1 + k, b2 + k, base + 2 + k);
            m.add_triangle(base + 2 + k, b2 + k, b2 + k + 1);
        }
    }
    p.add(Shape::mesh(m));
}

// ------------------------- poligoni e linee -------------------------
/// poligono "a stella" rispetto a `center` (ventaglio), con colore funzione della posizione
pub fn fill_fan_fn(p: &Painter, center: Pos2, pts: &[Pos2], color: impl Fn(Pos2) -> Color32) {
    let f = 1.0 / p.pixels_per_point();
    let n = pts.len();
    let mut m = Mesh::default();
    m.vertices.push(vtx(center, color(center)));
    // normali verso l'esterno (rispetto al centro)
    for i in 0..n {
        let d = (pts[i] - center).normalized();
        m.vertices.push(vtx(pts[i] - d * f * 0.5, color(pts[i])));
        m.vertices.push(vtx(pts[i] + d * f * 0.5, Color32::TRANSPARENT));
    }
    let n32 = n as u32;
    for i in 0..n32 {
        let j = (i + 1) % n32;
        m.add_triangle(0, 1 + 2 * i, 1 + 2 * j);
        m.add_triangle(1 + 2 * i, 2 + 2 * i, 1 + 2 * j);
        m.add_triangle(1 + 2 * j, 2 + 2 * i, 2 + 2 * j);
    }
    p.add(Shape::mesh(m));
}

pub fn polyline(p: &Painter, pts: Vec<Pos2>, w: f32, c: Color32) {
    if pts.len() >= 2 {
        p.add(PathShape::line(pts, PathStroke::new(w, c)));
    }
}
pub fn polygon(p: &Painter, pts: Vec<Pos2>, fill: Color32) {
    if pts.len() >= 3 {
        p.add(PathShape::convex_polygon(pts, fill, PathStroke::NONE));
    }
}

/// punti di una curva di Bézier cubica
pub fn cubic(out: &mut Vec<Pos2>, p0: Pos2, p1: Pos2, p2: Pos2, p3: Pos2, n: usize) {
    for k in 1..=n {
        let t = k as f32 / n as f32;
        let u = 1.0 - t;
        let x = u * u * u * p0.x + 3.0 * u * u * t * p1.x + 3.0 * u * t * t * p2.x + t * t * t * p3.x;
        let y = u * u * u * p0.y + 3.0 * u * u * t * p1.y + 3.0 * u * t * t * p2.y + t * t * t * p3.y;
        out.push(pos2(x, y));
    }
}
/// punti di un arco di cerchio (angoli in radianti, 0 = destra, senso orario a schermo)
pub fn arc(out: &mut Vec<Pos2>, c: Pos2, r: f32, a0: f32, a1: f32, n: usize) {
    for k in 0..=n {
        let a = a0 + (a1 - a0) * k as f32 / n as f32;
        out.push(pos2(c.x + r * a.cos(), c.y + r * a.sin()));
    }
}

/// linea tratteggiata verticale/qualsiasi
pub fn dashed(p: &Painter, a: Pos2, b: Pos2, w: f32, c: Color32, dash: f32, gap: f32) {
    p.extend(Shape::dashed_line(&[a, b], Stroke::new(w, c), dash, gap));
}

// ------------------------------- testo -------------------------------
/// linea tratteggiata lungo una spezzata (come setLineDash del canvas)
pub fn dashed_path(p: &Painter, pts: &[Pos2], w: f32, c: Color32, dash: f32, gap: f32) {
    let period = dash + gap;
    let mut pos = 0.0f32; // distanza percorsa nel ciclo tratto+spazio
    let mut cur: Vec<Pos2> = Vec::new();
    let stroke = Stroke::new(w, c);
    for seg in pts.windows(2) {
        let (a, b) = (seg[0], seg[1]);
        let len = (b - a).length();
        if len <= 0.0 {
            continue;
        }
        let mut t = 0.0f32;
        while t < len {
            let in_dash = pos < dash;
            let left = if in_dash { dash - pos } else { period - pos };
            let step = left.min(len - t);
            let q0 = a + (b - a) * (t / len);
            let q1 = a + (b - a) * ((t + step) / len);
            if in_dash {
                if cur.is_empty() {
                    cur.push(q0);
                }
                cur.push(q1);
            }
            t += step;
            pos += step;
            if pos >= period - 1e-4 {
                pos = 0.0;
            }
            if in_dash && pos >= dash - 1e-4 && !cur.is_empty() {
                p.add(Shape::line(std::mem::take(&mut cur), stroke));
            }
        }
    }
    if cur.len() > 1 {
        p.add(Shape::line(cur, stroke));
    }
}

pub const UI: &str = "ui";
pub const UI_BOLD: &str = "ui_bold";
pub const MONO: &str = "mono";

pub fn font(family: &str, size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(family.into()))
}

pub fn galley(p: &Painter, text: &str, f: FontId, color: Color32, spacing: f32) -> Arc<Galley> {
    let mut job = egui::text::LayoutJob::default();
    job.append(
        text,
        0.0,
        egui::TextFormat { font_id: f, color, extra_letter_spacing: spacing, ..Default::default() },
    );
    job.wrap.max_width = f32::INFINITY;
    p.layout_job(job)
}

/// larghezza come in CSS: la spaziatura si aggiunge anche dopo l'ultima lettera
pub fn text_width(p: &Painter, text: &str, f: FontId, spacing: f32) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    galley(p, text, f, Color32::WHITE, spacing).size().x + spacing
}

/// scrive un testo allineato rispetto a `pos`; restituisce il rettangolo occupato
pub fn text(p: &Painter, pos: Pos2, align: Align2, s: &str, f: FontId, color: Color32, spacing: f32) -> Rect {
    let g = galley(p, s, f, color, spacing);
    let size = g.size() + vec2(spacing, 0.0);
    let rect = align.anchor_size(pos, size);
    p.galley(rect.min, g, color);
    rect
}

/// testo con bagliore (text-shadow: 0 0 Npx colore)
#[allow(clippy::too_many_arguments)]
pub fn text_glow(p: &Painter, pos: Pos2, align: Align2, s: &str, f: FontId, color: Color32, spacing: f32, glow: Color32, radius: f32) -> Rect {
    let g = galley(p, s, f.clone(), glow, spacing);
    let size = g.size() + vec2(spacing, 0.0);
    let rect = align.anchor_size(pos, size);
    let n = 8;
    let ga = glow.a() as f32 / 255.0;
    for ring in [radius * 0.35, radius * 0.7] {
        for k in 0..n {
            let a = k as f32 / n as f32 * std::f32::consts::TAU;
            let off = vec2(a.cos(), a.sin()) * ring;
            p.galley_with_override_text_color(rect.min + off, g.clone(), with_alpha(glow, (0.16 / ga.max(0.01)).min(1.0) * ga * 0.9));
        }
    }
    p.galley(rect.min, galley(p, s, f, color, spacing), color);
    rect
}

/// testo troncato con "…" se piu' largo di max_w
pub fn ellipsize(p: &Painter, s: &str, f: FontId, spacing: f32, max_w: f32) -> String {
    if text_width(p, s, f.clone(), spacing) <= max_w {
        return s.to_string();
    }
    let chars: Vec<char> = s.chars().collect();
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let t: String = chars[..mid].iter().collect::<String>() + "…";
        if text_width(p, &t, f.clone(), spacing) <= max_w {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    chars[..lo].iter().collect::<String>() + "…"
}

// ------------------------- grana del metallo -------------------------
/// texture di rumore ripetibile (come il feTurbulence del CSS)
pub fn noise_texture(ctx: &egui::Context) -> egui::TextureHandle {
    let n = 180usize;
    let mut px = Vec::with_capacity(n * n);
    let mut seed: u32 = 0x9e3779b9;
    let mut rnd = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        (seed as f32) / (u32::MAX as f32)
    };
    for _ in 0..n * n {
        // rumore "frattale": somma di campioni casuali, poi bianco/nero con alpha proporzionale
        let v = (rnd() + rnd() + rnd()) / 3.0 - 0.5;
        let a = (v.abs() * 2.6).min(1.0);
        let c = if v > 0.0 { 255u8 } else { 0u8 };
        px.push(Color32::from_rgba_unmultiplied(c, c, c, (a * 255.0) as u8));
    }
    let img = egui::ColorImage::new([n, n], px);
    ctx.load_texture(
        "noise",
        img,
        egui::TextureOptions { wrap_mode: egui::TextureWrapMode::Repeat, ..egui::TextureOptions::NEAREST },
    )
}

/// copre `rect` con la grana ripetuta (alpha complessiva `a`), ritagliata a un rettangolo arrotondato
pub fn noise(p: &Painter, tex: &egui::TextureHandle, rect: Rect, r: f32, a: f32) {
    let n = 180.0;
    let ys = rr_rows(rect, r, &[]);
    let mut m = Mesh::with_texture(tex.id());
    let col = Color32::from_white_alpha((a * 255.0) as u8);
    let mut prev: Option<u32> = None;
    for &y in &ys {
        let (x0, x1) = rr_span(rect, r, y);
        let base = m.vertices.len() as u32;
        let v = (y - rect.top()) / n;
        m.vertices.push(Vertex { pos: pos2(x0, y), uv: pos2((x0 - rect.left()) / n, v), color: col });
        m.vertices.push(Vertex { pos: pos2(x1, y), uv: pos2((x1 - rect.left()) / n, v), color: col });
        if let Some(pb) = prev {
            m.add_triangle(pb, pb + 1, base);
            m.add_triangle(pb + 1, base + 1, base);
        }
        prev = Some(base);
    }
    p.add(Shape::mesh(m));
}

/// rettangolo con gradiente lineare orizzontale
pub fn fill_hgrad(p: &Painter, rect: Rect, c0: Color32, c1: Color32) {
    let mut m = Mesh::default();
    m.vertices.push(vtx(rect.left_top(), c0));
    m.vertices.push(vtx(rect.right_top(), c1));
    m.vertices.push(vtx(rect.right_bottom(), c1));
    m.vertices.push(vtx(rect.left_bottom(), c0));
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    p.add(Shape::mesh(m));
}

/// rettangolo con gradiente lineare con angolo CSS (gradi) e piu' fermate: griglia di vertici
pub fn fill_angle_grad(p: &Painter, rect: Rect, deg: f32, stops: &[(f32, Color32)]) {
    let a = deg.to_radians();
    let dir = vec2(a.sin(), -a.cos());
    let (w, h) = (rect.width(), rect.height());
    let len = (w * a.sin()).abs() + (h * a.cos()).abs();
    let c = rect.center();
    let t_of = |pt: Pos2| ((pt - c).dot(dir) / len) + 0.5;
    let (nx, ny) = (24usize, 24usize);
    let mut m = Mesh::default();
    for j in 0..=ny {
        for i in 0..=nx {
            let pt = pos2(rect.left() + w * i as f32 / nx as f32, rect.top() + h * j as f32 / ny as f32);
            m.vertices.push(vtx(pt, grad_at(stops, t_of(pt))));
        }
    }
    let row = (nx + 1) as u32;
    for j in 0..ny as u32 {
        for i in 0..nx as u32 {
            let k = j * row + i;
            m.add_triangle(k, k + 1, k + row);
            m.add_triangle(k + 1, k + row + 1, k + row);
        }
    }
    p.add(Shape::mesh(m));
}

/// rettangolo pieno (senza arrotondamento)
pub fn rect_fill(p: &Painter, rect: Rect, c: Color32) {
    p.rect_filled(rect, 0.0, c);
}

/// rettangolo "a pixel" (per linee sottili nitide)
pub fn px_rect(p: &Painter, x: f32, y: f32, w: f32, h: f32, c: Color32) {
    p.rect_filled(Rect::from_min_size(pos2(x, y), vec2(w, h)), 0.0, c);
}

// ------------------------- cache di mesh pronte -------------------------
// egui ridisegna tutto a ogni frame. Le parti che non cambiano (corpo delle
// manopole, ombre, riflessi...) si disegnano una volta sola, si tessellano e
// si conservano come mesh: nei frame successivi basta riaggiungerle.
// Non usarla per il testo: l'atlante dei font puo' essere ricostruito.
struct MeshCache {
    map: std::collections::HashMap<u64, (Vec<Arc<Mesh>>, u64)>,
    last_sweep: u64,
}

thread_local! {
    static MESH_CACHE: std::cell::RefCell<MeshCache> =
        std::cell::RefCell::new(MeshCache { map: Default::default(), last_sweep: 0 });
}

pub fn rect_key(r: Rect) -> [u32; 4] {
    [r.min.x.to_bits(), r.min.y.to_bits(), r.max.x.to_bits(), r.max.y.to_bits()]
}

/// disegna con `draw` la prima volta, poi riusa la mesh tessellata con la stessa chiave
pub fn cached(p: &Painter, key: impl std::hash::Hash, draw: impl FnOnce(&Painter)) {
    use std::hash::{Hash, Hasher};
    let ctx = p.ctx();
    let ppp = p.pixels_per_point();
    let mut h = std::collections::hash_map::DefaultHasher::new();
    key.hash(&mut h);
    ppp.to_bits().hash(&mut h);
    rect_key(p.clip_rect()).hash(&mut h);
    let k = h.finish();
    let frame = ctx.cumulative_pass_nr();

    let hit = MESH_CACHE.with(|c| {
        let mut c = c.borrow_mut();
        // ogni tanto butta via quello che non si usa piu' (per esempio dopo un ridimensionamento)
        if frame >= c.last_sweep + 60 {
            c.last_sweep = frame;
            c.map.retain(|_, e| e.1 + 120 >= frame);
        }
        c.map.get_mut(&k).map(|e| {
            e.1 = frame;
            e.0.clone()
        })
    });
    let meshes = match hit {
        Some(m) => m,
        None => {
            // disegna su un livello d'appoggio, raccoglie le forme e le toglie da li'
            let layer = egui::LayerId::new(egui::Order::Background, egui::Id::unique("mesh-cache-tmp"));
            let start = ctx.graphics(|g| g.get(layer).map(|l| l.all_entries().len()).unwrap_or(0));
            draw(&Painter::new(ctx.clone(), layer, p.clip_rect()));
            let shapes: Vec<egui::epaint::ClippedShape> = ctx.graphics_mut(|g| {
                let list = g.entry(layer);
                let out: Vec<_> = list.all_entries().skip(start).cloned().collect();
                for i in start..start + out.len() {
                    list.reset_shape(egui::layers::ShapeIdx(i));
                }
                out
            });
            let mut meshes: Vec<Mesh> = Vec::new();
            for prim in ctx.tessellate(shapes, ppp) {
                if let egui::epaint::Primitive::Mesh(m) = prim.primitive {
                    match meshes.last_mut() {
                        Some(last) if last.texture_id == m.texture_id => last.append(m),
                        _ => meshes.push(m),
                    }
                }
            }
            let meshes: Vec<Arc<Mesh>> = meshes.into_iter().map(Arc::new).collect();
            MESH_CACHE.with(|c| c.borrow_mut().map.insert(k, (meshes.clone(), frame)));
            meshes
        }
    };
    for m in meshes {
        p.add(Shape::Mesh(m));
    }
}
