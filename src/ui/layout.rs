// =====================================================================
//  Layout: tutte le posizioni calcolate dalla dimensione della finestra,
//  con le stesse regole del CSS originale (flex/grid), cosi' il resize
//  si comporta come prima: gli schermi prendono l'altezza libera, il
//  pannello comandi resta alto 325 px e si allarga, i moduli crescono
//  o si restringono come i flex item del browser.
// =====================================================================
use egui::{pos2, vec2, Pos2, Rect, Vec2};

/// misura del testo: (testo, famiglia, dimensione, spaziatura lettere) -> larghezza
pub type Measure<'a> = &'a dyn Fn(&str, &str, f32, f32) -> f32;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum KnobId {
    Sens,
    Pre,
    FadeIn,
    FadeOut,
    Vol,
    HpFreq,
    HpSlope,
    BellFreq,
    BellQ,
    BellGain,
    LpFreq,
    LpSlope,
}
pub const KNOBS: [KnobId; 12] = [
    KnobId::Sens,
    KnobId::Pre,
    KnobId::FadeIn,
    KnobId::FadeOut,
    KnobId::Vol,
    KnobId::HpFreq,
    KnobId::HpSlope,
    KnobId::BellFreq,
    KnobId::BellQ,
    KnobId::BellGain,
    KnobId::LpFreq,
    KnobId::LpSlope,
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CellId {
    Play,
    Loop,
    Prev,
    Next,
    AutoEnd,
}

#[derive(Clone, Copy, Debug)]
pub struct KnobBox {
    pub knob: Rect,
    pub label: Rect,
}

#[derive(Clone, Copy, Debug)]
pub struct CellBox {
    pub btn: Rect,
    pub label: Rect,
    /// etichetta su due righe (cella ristretta, come il "AUTO END" del CSS)
    pub wrap: bool,
}

#[derive(Debug)]
pub struct Layout {
    pub app: Rect,
    // barra in alto
    pub logo: Rect,
    pub brand_text: Pos2,
    pub btn_open: Rect,
    pub file_lcd: Rect,
    pub ro_label: [Rect; 4],
    pub ro_lcd: [Rect; 4],
    // schermi
    pub ov_bezel: Rect,
    pub ov: Rect,
    pub zoom_bezel: Rect,
    pub zoom: Rect,
    pub eq_bezel: Rect,
    pub eq: Rect,
    pub zoom_btns: [Rect; 3],
    // pannello comandi
    pub deck: Rect,
    pub screws: [Rect; 4],
    pub modules: [Rect; 4],
    pub export_mod: Rect,
    pub eq_mods: [Rect; 3],
    pub eq_tops: [Rect; 3],
    pub band_btns: [Rect; 3],
    pub meter_strip: Rect,
    pub clip_led: Rect,
    pub meter: Rect,
    pub meter_label: Rect,
    pub keys_hint: Rect,
    pub knobs: [KnobBox; 12],
    pub cells: [CellBox; 5],
    // export
    pub path_label: Rect,
    pub btn_folder: Rect,
    pub path_field: Rect,
    pub name_label: Rect,
    pub name_field: Rect,
    pub btn_export: Rect,
    pub status: Rect,
}

impl Default for KnobBox {
    fn default() -> Self {
        KnobBox { knob: Rect::ZERO, label: Rect::ZERO }
    }
}
impl Default for CellBox {
    fn default() -> Self {
        CellBox { btn: Rect::ZERO, label: Rect::ZERO, wrap: false }
    }
}
impl Default for Layout {
    fn default() -> Self {
        // SAFETY: Layout contiene solo f32 (Rect/Pos2), array di essi e bool: lo zero e' valido
        unsafe { std::mem::zeroed() }
    }
}

pub const RULER: f32 = 18.0;
pub const OV_BAR: f32 = 12.0;
pub const DECK_H: f32 = 325.0;
pub const HEAD_H: f32 = 24.0;
pub const LABEL_LINE: f32 = 14.0;

pub fn knob_size(k: KnobId) -> f32 {
    match k {
        KnobId::Sens | KnobId::Pre | KnobId::HpSlope | KnobId::BellQ | KnobId::BellGain | KnobId::LpSlope => 46.0,
        KnobId::FadeIn | KnobId::FadeOut => 60.0,
        KnobId::Vol | KnobId::HpFreq | KnobId::BellFreq | KnobId::LpFreq => 78.0,
    }
}
/// larghezza della cella di una manopola (l'etichetta e' larga almeno 50)
fn knob_cell_w(k: KnobId) -> f32 {
    knob_size(k).max(50.0)
}
fn knob_cell_h(k: KnobId) -> f32 {
    knob_size(k) + 2.0 + LABEL_LINE + 4.0
}

pub const MODULE_TITLES: [&str; 4] = ["PLAYBACK", "TRANSIENTS", "FADE", "OUTPUT"];

/// un elemento di una riga flex: larghezza di base e minima
#[derive(Clone, Copy)]
struct FlexItem {
    base: f32,
    min: f32,
}

/// posizioni (x, larghezza) degli elementi di una riga con justify-content: space-around e gap
fn flex_row(items: &[FlexItem], left: f32, inner: f32, gap: f32) -> Vec<(f32, f32)> {
    let n = items.len();
    let gaps = gap * (n.saturating_sub(1)) as f32;
    let total: f32 = items.iter().map(|i| i.base).sum::<f32>() + gaps;
    let mut widths: Vec<f32> = items.iter().map(|i| i.base).collect();
    let mut out = Vec::with_capacity(n);
    if total <= inner {
        let s = (inner - total) / n as f32;
        let mut x = left + s / 2.0;
        for w in widths {
            out.push((x, w));
            x += w + gap + s;
        }
        return out;
    }
    // restringimento proporzionale alla base, senza scendere sotto il minimo
    let mut deficit = total - inner;
    let mut frozen = vec![false; n];
    for _ in 0..n {
        let weight: f32 = (0..n).filter(|&i| !frozen[i]).map(|i| items[i].base).sum();
        if deficit <= 0.01 || weight <= 0.0 {
            break;
        }
        let mut again = false;
        for i in 0..n {
            if frozen[i] {
                continue;
            }
            let want = widths[i] - deficit * items[i].base / weight;
            if want < items[i].min {
                again = true;
            }
        }
        if !again {
            for i in 0..n {
                if !frozen[i] {
                    widths[i] -= deficit * items[i].base / weight;
                }
            }
            break;
        }
        for i in 0..n {
            if !frozen[i] && widths[i] - deficit * items[i].base / weight < items[i].min {
                deficit -= widths[i] - items[i].min;
                widths[i] = items[i].min;
                frozen[i] = true;
            }
        }
    }
    let mut x = left;
    for w in widths {
        out.push((x, w));
        x += w + gap;
    }
    out
}

pub fn compute(size: Vec2, m: Measure) -> Layout {
    let mut l = Layout::default();
    let w = size.x.max(1240.0); // #app { min-width: 1240px }
    let h = size.y;
    l.app = Rect::from_min_size(Pos2::ZERO, vec2(w, h));

    let (x0, x1) = (14.0, w - 14.0);
    let content_w = x1 - x0;

    // ------------------------- barra in alto -------------------------
    let top_y = 10.0;
    let bar = Rect::from_min_max(pos2(x0, top_y), pos2(x1, top_y + 50.0));
    let cy = bar.center().y;
    let brand_l = bar.left() + 4.0;
    l.logo = Rect::from_center_size(pos2(brand_l + 17.0, cy), vec2(34.0, 34.0));
    l.brand_text = pos2(brand_l + 34.0 + 10.0, cy - 39.0 / 2.0);
    let brand_r = brand_l + 210.0;
    let ro_w = 4.0 * 82.0 + 3.0 * 8.0;
    let ro_l = bar.right() - 4.0 - ro_w;
    for i in 0..4 {
        let x = ro_l + i as f32 * 90.0;
        let top = cy - 20.0;
        l.ro_label[i] = Rect::from_min_size(pos2(x + 2.0, top), vec2(80.0, 12.0));
        l.ro_lcd[i] = Rect::from_min_size(pos2(x, top + 15.0), vec2(82.0, 25.0));
    }
    let avail_l = brand_r + 22.0;
    let avail_r = ro_l - 22.0;
    let fb_w = (avail_r - avail_l).clamp(0.0, 640.0);
    let fb_l = avail_l + ((avail_r - avail_l) - fb_w).max(0.0) / 2.0;
    l.btn_open = Rect::from_min_size(pos2(fb_l, cy - 16.0), vec2(36.0, 32.0));
    l.file_lcd = Rect::from_min_max(pos2(fb_l + 44.0, cy - 18.0), pos2(fb_l + fb_w, cy + 18.0));

    // ------------------------- schermi -------------------------
    let deck_top = h - 12.0 - DECK_H;
    let top_bottom = deck_top - 12.0;
    l.ov_bezel = Rect::from_min_size(pos2(x0, bar.bottom() + 10.0), vec2(content_w, 96.0));
    l.ov = l.ov_bezel.shrink(5.0);
    let scr_top = l.ov_bezel.bottom() + 10.0;
    let scr_h = (top_bottom - scr_top).max(0.0);
    let zw = content_w * 0.55;
    l.zoom_bezel = Rect::from_min_size(pos2(x0, scr_top), vec2(zw, scr_h));
    l.eq_bezel = Rect::from_min_max(pos2(x0 + zw + 12.0, scr_top), pos2(x1, scr_top + scr_h));
    l.zoom = l.zoom_bezel.shrink(5.0);
    l.eq = l.eq_bezel.shrink(5.0);
    {
        // .zoom-ctl: in alto a destra, pulsantini alti 15
        let sel_w = (m("SEL", "ui_bold", 9.0, 0.72) + 10.0 + 2.0).max(24.0);
        let ws = [sel_w, 24.0, 24.0];
        let mut x = l.zoom_bezel.right() - 9.0 - (ws.iter().sum::<f32>() + 6.0);
        for (i, ww) in ws.iter().enumerate() {
            l.zoom_btns[i] = Rect::from_min_size(pos2(x, l.zoom_bezel.top() + 6.0), vec2(*ww, 15.0));
            x += ww + 3.0;
        }
    }

    // ------------------------- pannello comandi -------------------------
    l.deck = Rect::from_min_size(pos2(x0, deck_top), vec2(content_w, DECK_H));
    let d = l.deck;
    l.screws = [
        Rect::from_min_size(pos2(d.left() + 4.0, d.top() + 4.0), vec2(11.0, 11.0)),
        Rect::from_min_size(pos2(d.right() - 15.0, d.top() + 4.0), vec2(11.0, 11.0)),
        Rect::from_min_size(pos2(d.left() + 4.0, d.bottom() - 15.0), vec2(11.0, 11.0)),
        Rect::from_min_size(pos2(d.right() - 15.0, d.bottom() - 15.0), vec2(11.0, 11.0)),
    ];
    let inner_l = d.left() + 16.0;
    let inner_r = d.right() - 16.0;
    let inner_w = inner_r - inner_l;
    let left_w = inner_w * 0.55;
    let right_l = inner_l + left_w + 12.0;
    let right_w = inner_r - right_l;
    let ctop = d.top() + 14.0;

    // --- riga dei moduli (PLAYBACK, TRANSIENTS, FADE, OUTPUT): flex 1 1 auto ---
    let lbl = |s: &str| m(s, "ui_bold", 10.0, 1.4);
    let btn_cell = |label: &str, btn_w: f32| -> FlexItem {
        let full = lbl(label).max(btn_w);
        let longest_word = label.split(' ').map(lbl).fold(0.0f32, f32::max).max(btn_w);
        FlexItem { base: full, min: longest_word }
    };
    let knob_item = |k: KnobId| FlexItem { base: knob_cell_w(k), min: knob_cell_w(k) };
    let rows: [Vec<FlexItem>; 4] = [
        vec![btn_cell("PLAY", 50.0), btn_cell("LOOP", 50.0)],
        vec![
            btn_cell("PREV", 50.0),
            btn_cell("NEXT", 50.0),
            knob_item(KnobId::Sens),
            knob_item(KnobId::Pre),
            btn_cell("AUTO END", 34.0),
        ],
        vec![knob_item(KnobId::FadeIn), knob_item(KnobId::FadeOut)],
        vec![knob_item(KnobId::Vol)],
    ];
    let mut bases = [0f32; 4];
    for i in 0..4 {
        let body = rows[i].iter().map(|it| it.base).sum::<f32>() + 8.0 * (rows[i].len() - 1) as f32 + 20.0;
        let head = 10.0 + 7.0 + 8.0 + m(MODULE_TITLES[i], "ui_bold", 10.0, 1.8) + 8.0 + 18.0 + 10.0;
        bases[i] = body.max(head);
    }
    let sum_b: f32 = bases.iter().sum();
    let free = left_w - 24.0 - sum_b;
    let mut x = inner_l;
    for i in 0..4 {
        let ww = if free >= 0.0 { bases[i] + free / 4.0 } else { bases[i] * (1.0 + free / sum_b) };
        l.modules[i] = Rect::from_min_size(pos2(x, ctop), vec2(ww, 144.0));
        x += ww + 8.0;
    }
    let cell_ids: [&[Option<CellId>]; 4] = [
        &[Some(CellId::Play), Some(CellId::Loop)],
        &[Some(CellId::Prev), Some(CellId::Next), None, None, Some(CellId::AutoEnd)],
        &[None, None],
        &[None],
    ];
    let knob_ids: [&[Option<KnobId>]; 4] = [
        &[None, None],
        &[None, None, Some(KnobId::Sens), Some(KnobId::Pre), None],
        &[Some(KnobId::FadeIn), Some(KnobId::FadeOut)],
        &[Some(KnobId::Vol)],
    ];
    for i in 0..4 {
        let md = l.modules[i];
        let body_top = md.top() + HEAD_H + 12.0;
        let pos = flex_row(&rows[i], md.left() + 10.0, md.width() - 20.0, 8.0);
        for (j, (px, pw)) in pos.iter().enumerate() {
            if let Some(c) = cell_ids[i][j] {
                let (bw, bh, by) = if c == CellId::AutoEnd { (34.0, 24.0, body_top + 10.0) } else { (50.0, 44.0, body_top) };
                let wrap = c == CellId::AutoEnd && *pw + 0.5 < rows[i][j].base;
                let lines = if wrap { 2.0 } else { 1.0 };
                l.cells[c as usize] = CellBox {
                    btn: Rect::from_min_size(pos2(px + (pw - bw) / 2.0, by), vec2(bw, bh)),
                    label: Rect::from_min_size(pos2(*px, body_top + 51.0), vec2(*pw, LABEL_LINE * lines)),
                    wrap,
                };
            }
            if let Some(k) = knob_ids[i][j] {
                let ks = knob_size(k);
                l.knobs[k as usize] = KnobBox {
                    knob: Rect::from_min_size(pos2(px + (pw - ks) / 2.0, body_top), vec2(ks, ks)),
                    label: Rect::from_min_size(pos2(px + (pw - knob_cell_w(k)) / 2.0, body_top + ks + 2.0), vec2(knob_cell_w(k), LABEL_LINE + 4.0)),
                };
            }
        }
    }

    // --- modulo EXPORT ---
    l.export_mod = Rect::from_min_size(pos2(inner_l, ctop + 144.0 + 12.0), vec2(left_w, 127.0));
    {
        let e = l.export_mod;
        let body_l = e.left() + 14.0;
        let body_w = e.width() - 28.0;
        let row_top = e.top() + HEAD_H + 10.0;
        let row_bot = row_top + 53.0;
        let fr = (body_w - 150.0 - 24.0).max(0.0);
        let c1 = fr * 0.6;
        let c2 = fr * 0.4;
        l.path_label = Rect::from_min_size(pos2(body_l + 2.0, row_top), vec2(c1, LABEL_LINE));
        l.btn_folder = Rect::from_min_size(pos2(body_l, row_bot - 34.0 + 1.0), vec2(36.0, 32.0));
        l.path_field = Rect::from_min_max(pos2(body_l + 44.0, row_bot - 34.0), pos2(body_l + c1, row_bot));
        let n_l = body_l + c1 + 12.0;
        l.name_label = Rect::from_min_size(pos2(n_l + 2.0, row_top), vec2(c2, LABEL_LINE));
        l.name_field = Rect::from_min_max(pos2(n_l, row_bot - 34.0), pos2(n_l + c2, row_bot));
        let b_l = n_l + c2 + 12.0;
        l.btn_export = Rect::from_min_size(pos2(b_l, row_bot - 50.0), vec2(150.0, 50.0));
        l.status = Rect::from_min_size(pos2(body_l, row_bot + 8.0), vec2(body_w, 22.0));
    }

    // --- colonna destra: 3 moduli EQ + meter (grid 1fr 1fr 1fr 46px) ---
    let col_h = 283.0;
    let eq_w = (right_w - 46.0 - 30.0) / 3.0;
    let band_knobs: [(KnobId, &[KnobId]); 3] = [
        (KnobId::HpFreq, &[KnobId::HpSlope]),
        (KnobId::BellFreq, &[KnobId::BellQ, KnobId::BellGain]),
        (KnobId::LpFreq, &[KnobId::LpSlope]),
    ];
    for i in 0..3 {
        let r = Rect::from_min_size(pos2(right_l + i as f32 * (eq_w + 10.0), ctop), vec2(eq_w, col_h));
        l.eq_mods[i] = r;
        let top = Rect::from_min_size(pos2(r.left(), r.top() + HEAD_H), vec2(eq_w, 62.0));
        l.eq_tops[i] = top;
        l.band_btns[i] = Rect::from_min_size(pos2(r.center().x - 46.0, top.top() + 10.0), vec2(92.0, 40.0));
        let body_top = top.bottom();
        let body_h = r.bottom() - body_top;
        let (big, small) = band_knobs[i];
        let h1 = knob_cell_h(big);
        let h2 = knob_cell_h(small[0]);
        let free = (body_h - 22.0) - (h1 + h2 + 6.0);
        let y1 = body_top + 12.0 + free / 3.0;
        let y2 = y1 + h1 + 6.0 + free / 3.0;
        let cx = r.center().x;
        let ks = knob_size(big);
        l.knobs[big as usize] = KnobBox {
            knob: Rect::from_min_size(pos2(cx - ks / 2.0, y1), vec2(ks, ks)),
            label: Rect::from_min_size(pos2(cx - knob_cell_w(big) / 2.0, y1 + ks + 2.0), vec2(knob_cell_w(big), LABEL_LINE + 4.0)),
        };
        let n = small.len() as f32;
        let row_w = n * 50.0 + (n - 1.0) * 10.0;
        for (j, k) in small.iter().enumerate() {
            let cell_l = cx - row_w / 2.0 + j as f32 * 60.0;
            let ks = knob_size(*k);
            l.knobs[*k as usize] = KnobBox {
                knob: Rect::from_min_size(pos2(cell_l + (50.0 - ks) / 2.0, y2), vec2(ks, ks)),
                label: Rect::from_min_size(pos2(cell_l, y2 + ks + 2.0), vec2(50.0, LABEL_LINE + 4.0)),
            };
        }
    }
    l.meter_strip = Rect::from_min_size(pos2(inner_r - 46.0, ctop), vec2(46.0, col_h));
    {
        let s = l.meter_strip;
        l.clip_led = Rect::from_min_size(pos2(s.center().x - 10.0, s.top() + 9.0), vec2(20.0, 6.0));
        l.meter_label = Rect::from_min_size(pos2(s.left(), s.bottom() - 8.0 - LABEL_LINE), vec2(46.0, LABEL_LINE));
        l.meter = Rect::from_min_max(pos2(s.center().x - 13.0, l.clip_led.bottom() + 6.0), pos2(s.center().x + 13.0, l.meter_label.top() - 6.0));
    }
    l.keys_hint = Rect::from_min_max(pos2(inner_l, ctop + col_h + 6.0), pos2(inner_r, ctop + col_h + 6.0 + 14.0));
    l
}
