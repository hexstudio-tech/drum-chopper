// =====================================================================
//  Primitive di disegno: gradienti, ombre, bagliori, testo.
//  Servono a riprodurre gli effetti CSS (linear/radial/conic-gradient,
//  box-shadow interne ed esterne, text-shadow) con le mesh di egui.
// =====================================================================
use egui::epaint::{Mesh, PathShape, PathStroke, Vertex, WHITE_UV};
use egui::{pos2, vec2, Align2, Color32, FontFamily, FontId, Galley, Painter, Pos2, Rect, Shape, Stroke, Vec2};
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
/// composizione "source-over" di `top` sopra `bottom` (colori premoltiplicati)
pub fn over(top: Color32, bottom: Color32) -> Color32 {
    let k = 1.0 - top.a() as f32 / 255.0;
    let ch = |t: u8, b: u8| (t as f32 + b as f32 * k).round().min(255.0) as u8;
    Color32::from_rgba_premultiplied(ch(top.r(), bottom.r()), ch(top.g(), bottom.g()), ch(top.b(), bottom.b()), ch(top.a(), bottom.a()))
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
// Tutti gli strati di un riquadro (riempimento, gradienti, riflessi, ombre interne, bordi, grana)
// nascono dallo stesso contorno, costruito da `rr_contour`: stesso allineamento ai pixel, stesso
// raggio, stessi vertici negli angoli e stessa sfumatura antialias, perpendicolare al bordo e larga
// un pixel (meta' dentro e meta' fuori). Cosi' gli strati combaciano sempre, a ogni dimensione.

/// estensione orizzontale [x0, x1] di un rettangolo arrotondato alla quota y (cerchio esatto)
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

/// riquadro allineato ai pixel fisici e raggio limitato a meta' del lato piu' corto
/// (sotto mezzo pixel l'angolo e' vivo)
fn rr_geom(rect: Rect, r: f32, ppp: f32) -> (Rect, f32) {
    let s = |v: f32| (v * ppp).round() / ppp;
    let rect = Rect::from_min_max(pos2(s(rect.left()), s(rect.top())), pos2(s(rect.right()), s(rect.bottom())));
    let r = r.min(rect.width() / 2.0).min(rect.height() / 2.0).max(0.0);
    (rect, if r * ppp < 0.5 { 0.0 } else { r })
}

/// vertice del contorno
#[derive(Clone, Copy)]
struct Cv {
    /// posizione sul contorno
    p: Pos2,
    /// normale verso l'esterno: radiale negli archi, del lato nei tratti dritti
    n: Vec2,
    /// distanza dal centro dell'arco (0 nei tratti dritti e negli spigoli vivi)
    rad: f32,
    /// direzione dello spigolo vivo dell'angolo a cui appartiene (±1, ±1)
    miter: Vec2,
}

impl Cv {
    /// punto del contorno spostato di d lungo la normale (d > 0 verso l'esterno). Verso l'interno,
    /// oltre il raggio, l'arco si chiude nello spigolo vivo, come il bordo interno di un riquadro.
    fn at(&self, d: f32) -> Pos2 {
        if self.rad > 0.0 {
            let c = self.p - self.n * self.rad;
            if self.rad + d >= 0.0 {
                c + self.n * (self.rad + d)
            } else {
                c + self.miter * (self.rad + d)
            }
        } else if self.n.x != 0.0 && self.n.y != 0.0 {
            self.p + self.miter * d // spigolo vivo: entrambi i lati si spostano di d
        } else {
            self.p + self.n * d
        }
    }
}

/// contorno chiuso in senso orario: lato destro dall'alto in basso, poi lato sinistro dal basso in
/// alto; il lato sinistro e' lo specchio esatto del destro (stesse quote). Gli archi hanno abbastanza
/// punti da scostarsi dal cerchio vero di meno di 0.05 px; `extra` aggiunge righe (cambi di
/// gradiente, griglie). Restituisce anche quante righe ha ogni lato.
fn rr_contour(rect: Rect, r: f32, ppp: f32, extra: &[f32]) -> (Vec<Cv>, usize) {
    use std::f32::consts::FRAC_PI_2;
    let mut ys = vec![rect.top(), rect.bottom()];
    if r > 0.0 {
        let tol = (0.05 / (r * ppp)).min(1.0);
        let seg = (FRAC_PI_2 / (2.0 * (1.0 - tol).acos())).ceil().clamp(2.0, 64.0) as usize;
        for k in 1..=seg {
            let d = r * (1.0 - (FRAC_PI_2 * k as f32 / seg as f32).cos());
            ys.push(rect.top() + d);
            ys.push(rect.bottom() - d);
        }
    }
    ys.extend(extra.iter().copied().filter(|&y| y > rect.top() && y < rect.bottom()));
    ys.sort_by(|a, b| a.partial_cmp(b).unwrap());
    ys.dedup_by(|a, b| (*a - *b).abs() < 0.01);
    let mid = rect.left() + rect.right();
    let right: Vec<Cv> = ys
        .iter()
        .map(|&y| {
            let x = rr_span(rect, r, y).1;
            let top = y < rect.center().y;
            let miter = vec2(1.0, if top { -1.0 } else { 1.0 });
            if r == 0.0 {
                let n = if y <= rect.top() || y >= rect.bottom() { miter } else { vec2(1.0, 0.0) };
                return Cv { p: pos2(x, y), n, rad: 0.0, miter };
            }
            let cy = if y < rect.top() + r {
                Some(rect.top() + r)
            } else if y > rect.bottom() - r {
                Some(rect.bottom() - r)
            } else {
                None
            };
            match cy {
                Some(cy) => {
                    let c = pos2(rect.right() - r, cy);
                    Cv { p: pos2(x, y), n: (pos2(x, y) - c).normalized(), rad: r, miter }
                }
                None => Cv { p: pos2(x, y), n: vec2(1.0, 0.0), rad: 0.0, miter },
            }
        })
        .collect();
    let rows = right.len();
    let mut out = right.clone();
    for cv in right.iter().rev() {
        out.push(Cv {
            p: pos2(mid - cv.p.x, cv.p.y),
            n: vec2(-cv.n.x, cv.n.y),
            rad: cv.rad,
            miter: vec2(-cv.miter.x, cv.miter.y),
        });
    }
    (out, rows)
}

/// mesh piena di un riquadro arrotondato: colore `color(punto)`, righe in piu' `rows` (es. cambi di
/// gradiente) e colonne `cols` per i colori che cambiano in orizzontale (es. ombre). Le celle tutte
/// trasparenti non vengono disegnate.
fn rr_mesh(rect: Rect, r: f32, ppp: f32, rows: &[f32], cols: &[f32], color: impl Fn(Pos2) -> Color32) -> Mesh {
    let h = 0.5 / ppp;
    let (cv, n) = rr_contour(rect, r, ppp, rows);
    let mut m = Mesh::default();
    let push = |m: &mut Mesh, q: Pos2, c: Color32| {
        m.vertices.push(vtx(q, c));
        m.vertices.len() as u32 - 1
    };
    // vertici sul bordo interno della sfumatura (opachi) e su quello esterno (trasparenti)
    let inner: Vec<u32> = cv.iter().map(|v| {
        let q = v.at(-h);
        push(&mut m, q, color(q))
    }).collect();
    let outer: Vec<u32> = cv.iter().map(|v| push(&mut m, v.at(h), Color32::TRANSPARENT)).collect();
    // interno: per ogni riga [sinistra, colonne..., destra]; lato destro = cv[i], sinistro = cv[2n-1-i]
    let mut prev: Option<Vec<u32>> = None;
    for i in 0..n {
        let (li, ri) = (inner[2 * n - 1 - i], inner[i]);
        let (xl, xr, y) = (m.vertices[li as usize].pos.x, m.vertices[ri as usize].pos.x, m.vertices[ri as usize].pos.y);
        let mut row = vec![li];
        for &x in cols {
            if x > xl + 0.05 && x < xr - 0.05 {
                let q = pos2(x, y);
                row.push(push(&mut m, q, color(q)));
            }
        }
        if ri != li {
            row.push(ri);
        }
        if let Some(a) = &prev {
            zip_rows(&mut m, a, &row);
        }
        prev = Some(row);
    }
    // sfumatura antialias lungo tutto il contorno
    let k = cv.len();
    for i in 0..k {
        let j = (i + 1) % k;
        add_tri(&mut m, inner[i], outer[i], inner[j]);
        add_tri(&mut m, outer[i], outer[j], inner[j]);
    }
    m
}

fn add_tri(m: &mut Mesh, a: u32, b: u32, c: u32) {
    if [a, b, c].iter().any(|&v| m.vertices[v as usize].color.a() != 0) {
        m.add_triangle(a, b, c);
    }
}

/// triangoli fra due righe orizzontali di vertici (ordinati per x), anche di lunghezza diversa
fn zip_rows(m: &mut Mesh, a: &[u32], b: &[u32]) {
    let x = |m: &Mesh, v: u32| m.vertices[v as usize].pos.x;
    let (mut i, mut j) = (0, 0);
    while i + 1 < a.len() || j + 1 < b.len() {
        let adv_a = if i + 1 >= a.len() {
            false
        } else if j + 1 >= b.len() {
            true
        } else {
            x(m, a[i + 1]) <= x(m, b[j + 1])
        };
        if adv_a {
            add_tri(m, a[i], a[i + 1], b[j]);
            i += 1;
        } else {
            add_tri(m, a[i], b[j + 1], b[j]);
            j += 1;
        }
    }
}

/// anelli concentrici attorno al contorno: per ogni (spostamento lungo la normale, colore) un giro
/// di vertici, uniti a coppie consecutive
fn rr_rings(rect: Rect, r: f32, ppp: f32, layers: &[(f32, Color32)]) -> Mesh {
    let (cv, _) = rr_contour(rect, r, ppp, &[]);
    let k = cv.len() as u32;
    let mut m = Mesh::default();
    for &(d, c) in layers {
        for v in &cv {
            m.vertices.push(vtx(v.at(d), c));
        }
    }
    for l in 0..layers.len().saturating_sub(1) as u32 {
        for i in 0..k {
            let j = (i + 1) % k;
            let (a, b, c, d) = (l * k + i, l * k + j, (l + 1) * k + i, (l + 1) * k + j);
            add_tri(&mut m, a, c, b);
            add_tri(&mut m, b, c, d);
        }
    }
    m
}

/// riempie un rettangolo arrotondato con un colore funzione della quota (gradiente verticale)
pub fn fill_rr_fn(p: &Painter, rect: Rect, r: f32, extra_rows: &[f32], color: impl Fn(f32) -> Color32) {
    let ppp = p.pixels_per_point();
    let (rect, r) = rr_geom(rect, r, ppp);
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    p.add(Shape::mesh(rr_mesh(rect, r, ppp, extra_rows, &[], |q| color(q.y))));
}

/// gradiente verticale (CSS linear-gradient 180deg)
pub fn fill_rr_vgrad(p: &Painter, rect: Rect, r: f32, stops: &[(f32, Color32)]) {
    let key: Vec<(u32, Color32)> = stops.iter().map(|s| (s.0.to_bits(), s.1)).collect();
    cached(p, ("rr-vgrad", rect_key(rect), r.to_bits(), key), |p| {
        let rows: Vec<f32> = stops.iter().map(|s| rect.top() + s.0 * rect.height()).collect();
        fill_rr_fn(p, rect, r, &rows, |y| grad_at(stops, (y - rect.top()) / rect.height().max(1e-3)));
    });
}

/// rettangolo arrotondato a tinta unita
pub fn fill_rr(p: &Painter, rect: Rect, r: f32, c: Color32) {
    cached(p, ("rr-fill", rect_key(rect), r.to_bits(), c), |p| fill_rr_fn(p, rect, r, &[], |_| c));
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

/// box-shadow inset senza sfocatura (es. "inset 0 1px 0 rgba(255,255,255,.24)"): la "falce" fra il
/// contorno e lo stesso contorno spostato di dy. Spessore lungo la normale = |dy| per la componente
/// verticale della normale: pieno sul lato superiore (dy > 0) o inferiore (dy < 0), nullo sui
/// fianchi. Il bordo esterno ha la stessa sfumatura del riempimento.
pub fn inset_band(p: &Painter, rect: Rect, r: f32, dx: f32, dy: f32, c: Color32) {
    debug_assert!(dx == 0.0, "inset_band: solo spostamenti verticali");
    let ppp = p.pixels_per_point();
    let (rect, r) = rr_geom(rect, r, ppp);
    if rect.width() <= 0.0 || rect.height() <= 0.0 || dy == 0.0 {
        return;
    }
    cached(p, ("inset-band", rect_key(rect), r.to_bits(), dy.to_bits(), c), |p| {
        let h = 0.5 / ppp;
        let (cv, _) = rr_contour(rect, r, ppp, &[]);
        let k = cv.len() as u32;
        let mut m = Mesh::default();
        for v in &cv {
            let nu = v.n.normalized();
            let t = (-nu.y * dy).max(0.0); // spessore della falce lungo la normale
            let a = (t / h).min(1.0);
            let cc = with_alpha(c, a * c.a() as f32 / 255.0);
            m.vertices.push(vtx(v.at(h), Color32::TRANSPARENT));
            m.vertices.push(vtx(v.at(-h), cc));
            m.vertices.push(vtx(v.at(-t.max(h)), cc));
        }
        for i in 0..k {
            let j = (i + 1) % k;
            for l in 0..2 {
                add_tri(&mut m, 3 * i + l, 3 * i + l + 1, 3 * j + l);
                add_tri(&mut m, 3 * i + l + 1, 3 * j + l + 1, 3 * j + l);
            }
        }
        p.add(Shape::mesh(m));
    });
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

/// copertura (0..1) nel punto q di un rettangolo arrotondato sfocato con una gaussiana di deviazione `sig`
/// (come la sfocatura delle box-shadow CSS, sigma = blur / 2): per ogni striscia orizzontale del
/// rettangolo la sfocatura in x e' esatta (erf), lungo y si integra numericamente.
pub fn blurred_rr(rect: Rect, r: f32, sig: f32, q: Pos2) -> f32 {
    let lo = (q.y - 3.0 * sig).max(rect.top());
    let hi = (q.y + 3.0 * sig).min(rect.bottom());
    if hi <= lo {
        return 0.0;
    }
    const N: usize = 10;
    let step = (hi - lo) / N as f32;
    let mut acc = 0.0;
    for i in 0..N {
        let y = lo + (i as f32 + 0.5) * step;
        let (x0, x1) = rr_span(rect, r, y);
        let d = (q.y - y) / sig;
        acc += (-0.5 * d * d).exp() * (phi((q.x - x0) / sig) - phi((q.x - x1) / sig));
    }
    (acc * step / (sig * (2.0 * std::f32::consts::PI).sqrt())).clamp(0.0, 1.0)
}

/// quote di una griglia attorno all'intervallo [a, b]: fitte nelle fasce [a-e_out, a+e_in] e
/// [b-e_in, b+e_out], una sola cella nel mezzo
fn band_grid(a: f32, b: f32, e_out: f32, e_in: f32, step: f32) -> Vec<f32> {
    let e_in = e_in.min((b - a) / 2.0).max(0.0);
    let n = (((e_out + e_in) / step.max(0.5)).ceil() as usize).clamp(3, 14);
    let mut v = Vec::with_capacity(2 * n + 2);
    for i in 0..=n {
        v.push(a - e_out + (e_out + e_in) * i as f32 / n as f32);
    }
    for i in 0..=n {
        v.push(b - e_in + (e_in + e_out) * i as f32 / n as f32);
    }
    v.sort_by(|x, y| x.partial_cmp(y).unwrap());
    v.dedup_by(|x, y| (*x - *y).abs() < 0.05);
    v
}

/// triangoli di una griglia di righe con lo stesso numero di vertici, saltando le celle tutte trasparenti
fn grid_triangles(m: &mut Mesh, rows: usize, cols: usize) {
    let nx = cols as u32;
    for j in 0..rows.saturating_sub(1) as u32 {
        for i in 0..nx - 1 {
            let k = j * nx + i;
            let q = [k, k + 1, k + nx, k + nx + 1];
            if q.iter().all(|&v| m.vertices[v as usize].color.a() == 0) {
                continue;
            }
            m.add_triangle(k, k + 1, k + nx);
            m.add_triangle(k + 1, k + nx + 1, k + nx);
        }
    }
}

/// box-shadow inset sfocata (es. "inset 0 2px 4px rgba(0,0,0,.95)"): ombra = 1 - copertura sfocata del
/// "buco" (il riquadro stesso spostato di dy), dentro il contorno del riquadro
pub fn inset_shadow(p: &Painter, rect: Rect, r: f32, dy: f32, blur: f32, c: Color32) {
    let ppp = p.pixels_per_point();
    let (rect, r) = rr_geom(rect, r, ppp);
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    let sig = (blur / 2.0).max(0.3);
    cached(p, ("inset-shadow", rect_key(rect), r.to_bits(), dy.to_bits(), sig.to_bits(), c), |p| {
        let hole = rect.translate(vec2(0.0, dy));
        let e = 3.0 * sig + dy.abs() + 1.0;
        let step = (0.6 * sig).max(1.0);
        let xs = band_grid(rect.left(), rect.right(), 0.0, e + r, step);
        let ys = band_grid(rect.top(), rect.bottom(), 0.0, e + r, step);
        let m = rr_mesh(rect, r, ppp, &ys, &xs, |q| with_alpha(c, (1.0 - blurred_rr(hole, r, sig, q)) * c.a() as f32 / 255.0));
        p.add(Shape::mesh(m));
    });
}

/// box-shadow esterna sfocata (sfocatura gaussiana vera, come nel CSS)
pub fn shadow(p: &Painter, rect: Rect, r: f32, off: Vec2, blur: f32, spread: f32, c: Color32) {
    let rr = rect.translate(off).expand(spread);
    let rad = (r + spread).max(0.0).min(rr.width() / 2.0).min(rr.height() / 2.0);
    if blur <= 0.0 {
        fill_rr(p, rr, rad, c);
        return;
    }
    let sig = blur / 2.0;
    cached(p, ("shadow", rect_key(rr), rad.to_bits(), sig.to_bits(), c), |p| {
        let e = 3.0 * sig;
        let step = (0.6 * sig).max(1.0);
        let xs = band_grid(rr.left(), rr.right(), e, e + rad, step);
        let ys = band_grid(rr.top(), rr.bottom(), e, e + rad, step);
        let mut m = Mesh::default();
        for &y in &ys {
            for &x in &xs {
                m.vertices.push(vtx(pos2(x, y), with_alpha(c, blurred_rr(rr, rad, sig, pos2(x, y)))));
            }
        }
        grid_triangles(&mut m, ys.len(), xs.len());
        p.add(Shape::mesh(m));
    });
}

/// anello largo w fuori dal bordo ("0 0 0 1px ..."). Il lato interno parte da mezzo pixel dentro il
/// contorno, senza sfumatura: copre esattamente la sfumatura del riempimento, senza fessure.
pub fn outline(p: &Painter, rect: Rect, r: f32, w: f32, c: Color32) {
    let ppp = p.pixels_per_point();
    let (rect, r) = rr_geom(rect, r, ppp);
    if rect.width() <= 0.0 || rect.height() <= 0.0 || w <= 0.0 {
        return;
    }
    cached(p, ("rr-outline", rect_key(rect), r.to_bits(), w.to_bits(), c), |p| {
        let f = 1.0 / ppp;
        let (wn, a) = (w.max(f), (w / f).min(1.0));
        let cc = with_alpha(c, a * c.a() as f32 / 255.0);
        let m = rr_rings(rect, r, ppp, &[(-0.5 * f, cc), (wn - 0.5 * f, cc), (wn + 0.5 * f, Color32::TRANSPARENT)]);
        p.add(Shape::mesh(m));
    });
}

/// anello largo w dentro il bordo: il lato esterno ha la stessa sfumatura del riempimento
pub fn outline_inside(p: &Painter, rect: Rect, r: f32, w: f32, c: Color32) {
    let ppp = p.pixels_per_point();
    let (rect, r) = rr_geom(rect, r, ppp);
    if rect.width() <= 0.0 || rect.height() <= 0.0 || w <= 0.0 {
        return;
    }
    cached(p, ("rr-outline-in", rect_key(rect), r.to_bits(), w.to_bits(), c), |p| {
        let f = 1.0 / ppp;
        let (wn, a) = (w.max(f), (w / f).min(1.0));
        let cc = with_alpha(c, a * c.a() as f32 / 255.0);
        let layers = [(0.5 * f, Color32::TRANSPARENT), (-0.5 * f, cc), (-(wn - 0.5 * f), cc), (-(wn + 0.5 * f), Color32::TRANSPARENT)];
        p.add(Shape::mesh(rr_rings(rect, r, ppp, &layers)));
    });
}

/// bagliore ("box-shadow: 0 0 <blur> colore") attorno a un riquadro o a un LED
pub fn glow(p: &Painter, rect: Rect, r: f32, blur: f32, c: Color32) {
    shadow(p, rect, r, Vec2::ZERO, blur, 0.0, c);
}

/// bagliore gaussiano attorno a una linea larga w (shadowBlur del canvas, filter: drop-shadow):
/// strati concentrici sempre piu' larghi la cui somma segue il profilo della linea sfocata
pub fn line_glow(p: &Painter, pts: &[Pos2], w: f32, sig: f32, c: Color32) {
    // uno strato ogni ~0.75 px (le sfumature antialias delle linee raccordano i gradini)
    let k = ((3.0 * sig / 0.75).ceil() as usize).clamp(2, 4);
    let step = sig * 3.0 / k as f32;
    let ca = c.a() as f32 / 255.0;
    // profilo: copertura della linea sfocata a distanza d dal centro
    let prof = |d: f32| (ca * (phi((d + w / 2.0) / sig) - phi((d - w / 2.0) / sig))).min(0.98);
    let mut s_next = 1.0; // trasparenza residua degli strati piu' esterni
    let mut layers = Vec::with_capacity(k);
    for j in (1..=k).rev() {
        let s_j = 1.0 - prof(w / 2.0 + (j as f32 - 0.5) * step);
        let a = (1.0 - s_j / s_next).max(0.0);
        s_next = s_j;
        layers.push((w + 2.0 * j as f32 * step, a));
    }
    let u = c.to_srgba_unmultiplied();
    for (lw, a) in layers {
        polyline(p, pts.to_vec(), lw, Color32::from_rgba_unmultiplied(u[0], u[1], u[2], (a * 255.0).round() as u8));
    }
}

/// bagliore di una curva morbida (molti punti, senza spigoli vivi): nastro lungo la curva con
/// l'intensita' della linea sfocata campionata ogni mezza sigma, quindi una sfumatura continua senza
/// gradini anche per sfocature larghe. Per linee con spigoli (icone) resta `line_glow`.
pub fn curve_glow(p: &Painter, pts: &[Pos2], w: f32, sig: f32, c: Color32) {
    if pts.len() < 2 {
        return;
    }
    let ca = c.a() as f32 / 255.0;
    let prof = |d: f32| (ca * (phi((d + w / 2.0) / sig) - phi((d - w / 2.0) / sig))).min(0.98);
    // distanze dal centro: il centro, il bordo della linea, poi passi fino a 3 sigma oltre il bordo
    let reach = w / 2.0 + 3.0 * sig;
    let n = ((3.0 * sig) / (sig / 2.0).max(0.5)).ceil() as usize;
    let mut ds = vec![0.0, w / 2.0];
    for i in 1..=n {
        ds.push(w / 2.0 + (reach - w / 2.0) * i as f32 / n as f32);
    }
    let u = c.to_srgba_unmultiplied();
    let cols: Vec<Color32> = ds
        .iter()
        .enumerate()
        .map(|(i, d)| if i == ds.len() - 1 { Color32::TRANSPARENT } else { Color32::from_rgba_unmultiplied(u[0], u[1], u[2], (prof(*d) * 255.0).round() as u8) })
        .collect();
    // normali ai vertici: media delle normali dei due segmenti, allungata sugli angoli (al massimo x2)
    let seg_n = |a: Pos2, b: Pos2| {
        let d = (b - a).normalized();
        vec2(-d.y, d.x)
    };
    let mut normals = Vec::with_capacity(pts.len());
    for i in 0..pts.len() {
        let n0 = if i > 0 { seg_n(pts[i - 1], pts[i]) } else { seg_n(pts[i], pts[i + 1]) };
        let n1 = if i + 1 < pts.len() { seg_n(pts[i], pts[i + 1]) } else { n0 };
        let m = (n0 + n1).normalized();
        let cos = m.dot(n1).max(0.5);
        normals.push(if m.is_finite() { m / cos } else { n1 });
    }
    // righe di vertici: da -reach a +reach
    let rows: Vec<(f32, Color32)> = ds.iter().rev().map(|d| -*d).zip(cols.iter().rev().copied()).chain(ds.iter().copied().zip(cols.iter().copied()).skip(1)).collect();
    let nr = rows.len() as u32;
    let mut m = Mesh::default();
    for (q, nv) in pts.iter().zip(&normals) {
        for (d, col) in &rows {
            m.vertices.push(vtx(*q + *nv * *d, *col));
        }
    }
    for i in 0..pts.len() as u32 - 1 {
        for j in 0..nr - 1 {
            let (a, b) = (i * nr + j, (i + 1) * nr + j);
            m.add_triangle(a, b, a + 1);
            m.add_triangle(a + 1, b, b + 1);
        }
    }
    p.add(Shape::mesh(m));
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

/// settori alternati (repeating-conic-gradient della zigrinatura); `rot` in radianti.
/// Il passaggio fra un settore e l'altro e' sfumato: vicino al centro i settori sono piu' stretti
/// di un pixel e con bordi netti diventerebbero una trama "a puntini" (il canvas li media).
pub fn conic_segments(p: &Painter, c: Pos2, rad: f32, n: usize, rot: f32, a: Color32, b: Color32) {
    let mut m = Mesh::default();
    let f = 1.0 / p.pixels_per_point();
    let mid = lerp_color(a, b, 0.5);
    // larghezza (in pixel, sul bordo) della sfumatura fra due settori: circa un pixel
    let seg_px = std::f32::consts::TAU * rad / n as f32;
    let soft = (f / seg_px).clamp(0.1, 0.5);
    m.vertices.push(vtx(c, mid));
    let ring = |m: &mut Mesh, r: f32, transparent: bool| {
        let start = m.vertices.len() as u32;
        for i in 0..n {
            let col = if i % 2 == 0 { a } else { b };
            let a0 = rot + i as f32 / n as f32 * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
            let da = std::f32::consts::TAU / n as f32;
            for (t, cc) in [(0.0, mid), (soft, col), (1.0 - soft, col)] {
                let ang = a0 + da * t;
                let cc = if transparent { Color32::TRANSPARENT } else { cc };
                m.vertices.push(vtx(c + vec2(ang.cos(), ang.sin()) * r, cc));
            }
        }
        start
    };
    let inner = ring(&mut m, rad - f * 0.5, false);
    let outer = ring(&mut m, rad + f * 0.5, true);
    let k = (n * 3) as u32;
    for i in 0..k {
        let j = (i + 1) % k;
        m.add_triangle(0, inner + i, inner + j);
        m.add_triangle(inner + i, outer + i, inner + j);
        m.add_triangle(inner + j, outer + i, outer + j);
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

/// copie sfocate di un testo gia' impaginato (il bagliore di text_glow), da mettere sotto al testo
pub fn text_glow_shapes(pos: Pos2, g: &Arc<Galley>, glow: Color32, radius: f32) -> Vec<Shape> {
    let n = 8;
    let ga = glow.a() as f32 / 255.0;
    let col = with_alpha(glow, (0.16 / ga.max(0.01)).min(1.0) * ga * 0.9);
    let mut v = Vec::with_capacity(2 * n);
    for ring in [radius * 0.35, radius * 0.7] {
        for k in 0..n {
            let a = k as f32 / n as f32 * std::f32::consts::TAU;
            v.push(Shape::galley_with_override_text_color(pos + vec2(a.cos(), a.sin()) * ring, g.clone(), col));
        }
    }
    v
}

/// testo con bagliore (text-shadow: 0 0 Npx colore)
#[allow(clippy::too_many_arguments)]
pub fn text_glow(p: &Painter, pos: Pos2, align: Align2, s: &str, f: FontId, color: Color32, spacing: f32, glow: Color32, radius: f32) -> Rect {
    let g = galley(p, s, f, color, spacing);
    let size = g.size() + vec2(spacing, 0.0);
    let rect = align.anchor_size(pos, size);
    p.add(Shape::Vec(text_glow_shapes(rect.min, &g, glow, radius)));
    p.galley(rect.min, g, color);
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

/// rettangolo con gradiente lineare con angolo CSS (gradi) e piu' fermate. Ogni tratto fra due
/// fermate e' lineare: basta il poligono "rettangolo tagliato fra le due fermate", colorato ai vertici.
pub fn fill_angle_grad(p: &Painter, rect: Rect, deg: f32, stops: &[(f32, Color32)]) {
    let a = deg.to_radians();
    let dir = vec2(a.sin(), -a.cos());
    let (w, h) = (rect.width(), rect.height());
    let len = (w * a.sin()).abs() + (h * a.cos()).abs();
    let c = rect.center();
    let t_of = |pt: Pos2| ((pt - c).dot(dir) / len) + 0.5;
    let corners = vec![rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom()];
    let mut m = Mesh::default();
    for s in stops.windows(2) {
        let ((t0, c0), (t1, c1)) = (s[0], s[1]);
        if t1 <= t0 || (c0.a() == 0 && c1.a() == 0) {
            continue;
        }
        let poly = clip_half(&clip_half(&corners, |q| t_of(q) - t0), |q| t1 - t_of(q));
        if poly.len() < 3 {
            continue;
        }
        let base = m.vertices.len() as u32;
        for q in &poly {
            m.vertices.push(vtx(*q, lerp_color(c0, c1, ((t_of(*q) - t0) / (t1 - t0)).clamp(0.0, 1.0))));
        }
        for i in 1..poly.len() as u32 - 1 {
            m.add_triangle(base, base + i, base + i + 1);
        }
    }
    p.add(Shape::mesh(m));
}

/// la parte di un poligono convesso dove f >= 0 (Sutherland-Hodgman)
fn clip_half(poly: &[Pos2], f: impl Fn(Pos2) -> f32) -> Vec<Pos2> {
    let mut out = Vec::with_capacity(poly.len() + 1);
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        let (fa, fb) = (f(a), f(b));
        if fa >= 0.0 {
            out.push(a);
        }
        if (fa >= 0.0) != (fb >= 0.0) {
            out.push(a + (b - a) * (fa / (fa - fb)));
        }
    }
    out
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
