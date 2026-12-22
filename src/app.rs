// =====================================================================
//  Drum Chopper - logica dell'interfaccia (porting di app.js della vecchia versione web)
// =====================================================================
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{pos2, vec2, Align2, Color32, CursorIcon, Event, Key, MouseWheelUnit, Painter, PointerButton, Pos2, Rect};

use crate::audio::{self, Chans, Engine};
use crate::decode;
use crate::dsp::{self, Band, MipLevel, Transient};
use crate::files::{self, DirStatus};
use crate::settings::{self, Settings};
use crate::ui::layout::{self, CellId, KnobId, Layout, KNOBS, MODULE_TITLES};
use crate::ui::paint::*;
use crate::ui::sprites::Sprites;
use crate::ui::screens::{self, Hot, MeterLevels, OvCache, View, ZoomHit, NPTS};
use crate::ui::widgets::{self as w, Icon, Led, BLUE_HI, INK};

// ------------------------------- tipi -------------------------------
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum BtnId {
    Play,
    Loop,
    Prev,
    Next,
    AutoEnd,
    Export,
    Open,
    Folder,
    ZoomSel,
    ZoomOut,
    ZoomIn,
    Band(usize),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ZDrag {
    Cursor,
    Start,
    End,
    Pending,
    Select,
    Pan,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Drag {
    Zoom(ZDrag),
    OvSeek,
    OvBar,
    Eq(Band),
    Knob(KnobId),
    Button(BtnId),
    ClipLed,
    Status,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Normal,
    Ok,
    Warn,
    Err,
}

struct FileData {
    chans: Chans,
    mip: Vec<MipLevel>,
    len: usize,
    sr: u32,
    id: u64,
    name: String,
    info: String,
    tr_all: Vec<Transient>,
}

enum Async {
    Opened(Option<PathBuf>),
    Folder(Option<PathBuf>),
    Loaded { name: String, result: Result<(Chans, u32, Vec<MipLevel>, Vec<Transient>), String> },
}

#[derive(Clone, Copy)]
enum Scale {
    Lin,
    Log,
    Pow(f64),
    Steps(&'static [f64]),
}
struct KDef {
    label: &'static str,
    min: f64,
    max: f64,
    def: f64,
    scale: Scale,
    bipolar: bool,
}
const SLOPES: &[f64] = &[12.0, 24.0, 36.0, 48.0];

fn kdef(k: KnobId) -> KDef {
    let d = |label, min, max, def, scale| KDef { label, min, max, def, scale, bipolar: false };
    match k {
        KnobId::Sens => d("SENS", 0.0, 100.0, 50.0, Scale::Lin),
        KnobId::Pre => d("PRE", 0.0, 30.0, 3.0, Scale::Pow(2.0)),
        KnobId::FadeIn => d("START", 0.0, 500.0, 0.5, Scale::Pow(3.0)),
        KnobId::FadeOut => d("END", 0.0, 2000.0, 20.0, Scale::Pow(3.0)),
        KnobId::Vol => d("VOLUME", -60.0, 12.0, 0.0, Scale::Lin),
        KnobId::HpFreq => d("FREQ", 20.0, 20000.0, 20.0, Scale::Log),
        KnobId::HpSlope => d("SLOPE", 12.0, 48.0, 24.0, Scale::Steps(SLOPES)),
        KnobId::BellFreq => d("FREQ", 20.0, 20000.0, 1000.0, Scale::Log),
        KnobId::BellQ => d("Q", 0.1, 18.0, 1.0, Scale::Log),
        KnobId::BellGain => KDef { label: "dB", min: -24.0, max: 24.0, def: 0.0, scale: Scale::Lin, bipolar: true },
        KnobId::LpFreq => d("FREQ", 20.0, 20000.0, 20000.0, Scale::Log),
        KnobId::LpSlope => d("SLOPE", 12.0, 48.0, 24.0, Scale::Steps(SLOPES)),
    }
}
fn to_norm(d: &KDef, v: f64) -> f64 {
    match d.scale {
        Scale::Steps(s) => s.iter().position(|&x| x == v).unwrap_or(0) as f64 / (s.len() - 1) as f64,
        Scale::Log => (v / d.min).ln() / (d.max / d.min).ln(),
        Scale::Pow(p) => ((v - d.min) / (d.max - d.min)).max(0.0).powf(1.0 / p),
        Scale::Lin => (v - d.min) / (d.max - d.min),
    }
}
fn from_norm(d: &KDef, t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    match d.scale {
        Scale::Steps(s) => s[(t * (s.len() - 1) as f64).round() as usize],
        Scale::Log => d.min * (d.max / d.min).powf(t),
        Scale::Pow(p) => d.min + (d.max - d.min) * t.powf(p),
        Scale::Lin => d.min + (d.max - d.min) * t,
    }
}
fn fmt_db(v: f64) -> String {
    if v <= -60.0 {
        "−∞ dB".into()
    } else {
        format!("{}{:.1} dB", if v > 0.0 { "+" } else { "" }, v)
    }
}
fn kfmt(k: KnobId, v: f64) -> String {
    match k {
        KnobId::Sens => format!("{} %", v.round() as i64),
        KnobId::Pre | KnobId::FadeIn | KnobId::FadeOut => dsp::fmt_ms(v),
        KnobId::Vol => fmt_db(v),
        KnobId::HpFreq | KnobId::BellFreq | KnobId::LpFreq => dsp::fmt_hz(v),
        KnobId::HpSlope | KnobId::LpSlope => format!("{} dB/oct", v as i64),
        KnobId::BellQ => format!("{:.2}", v),
        KnobId::BellGain => format!("{}{:.1} dB", if v > 0.0 { "+" } else { "" }, v),
    }
}

const TOOLTIPS: &[(BtnId, &str)] = &[
    (BtnId::Open, "Apri file audio (Ctrl+O)"),
    (BtnId::Play, "Play / Pausa (Spazio)"),
    (BtnId::Loop, "Loop START-END (L)"),
    (BtnId::Prev, "Transiente precedente (Freccia sinistra)"),
    (BtnId::Next, "Transiente successivo (Freccia destra)"),
    (BtnId::AutoEnd, "AUTO END: il play si ferma a END, e con PREV/NEXT l'END va da solo prima del colpo successivo"),
    (BtnId::Folder, "Scegli cartella"),
    (BtnId::Export, "Esporta la selezione (Ctrl+E)"),
    (BtnId::ZoomSel, "Zoom sulla selezione (Z)"),
    (BtnId::ZoomOut, "Zoom indietro (-)"),
    (BtnId::ZoomIn, "Zoom avanti (+)"),
    (BtnId::Band(0), "Attiva / bypassa High-Pass"),
    (BtnId::Band(1), "Attiva / bypassa Bell"),
    (BtnId::Band(2), "Attiva / bypassa Low-Pass"),
];

// ------------------------------- app -------------------------------
pub struct App {
    engine: Engine,
    file: Option<FileData>,
    next_id: u64,
    cfg: Settings,
    // stato della selezione / vista
    start: f64,
    end: f64,
    cursor: f64,
    view_start: f64,
    view_end: f64,
    playing: bool,
    gain_lin: f64,
    cur_tr: Option<f64>,
    active_tr: Vec<usize>,
    arm_start: bool, // selezione appena cambiata: il prossimo play parte da START
    prev_sel: (f64, f64),
    // mouse
    drag: Option<Drag>,
    zhover: Option<ZoomHit>,
    eq_hover: Option<Band>,
    eq_off: egui::Vec2,
    ov_bar_hover: bool,
    last_x: f32,
    down_x: f32,
    down_s: f64,
    pan_s: f64,
    ov_off: f64,
    knob_y: f32,
    knob_t: f64,
    knob_hover: Option<KnobId>,
    mouse: Option<Pos2>,
    last_press: Option<(Instant, Pos2)>,
    dbl_armed: bool,
    flashes: Vec<(BtnId, Instant)>,
    // stato
    status: String,
    status_kind: Kind,
    last_saved: Option<String>,
    dir_status: DirStatus,
    dir_check_at: Option<Instant>,
    export_led_until: Option<Instant>,
    save_at: Option<Instant>,
    // spettro / meter
    freqs: Vec<f64>,
    spec_disp: Vec<f32>,
    spec_live: Vec<f32>,
    static_pts: Option<Vec<f32>>,
    static_at: Option<Instant>,
    analyser: dsp::Analyser,
    meter: MeterLevels,
    meter_hold: [Instant; 2],
    clip: bool,
    meter_live: bool,
    tap_l: Vec<f32>,
    tap_r: Vec<f32>,
    ov_cache: OvCache,
    // varie
    tx: Sender<Async>,
    rx: Receiver<Async>,
    dialog_open: bool,
    last_frame: Instant,
    ctx: egui::Context,
    shot: Option<Shot>,
    /// DC_PROF=1: stampa ogni secondo fps e tempi del frame
    prof: Option<(Instant, u32, f64, f64)>,
    /// marcatori di sezione (nome, indice shape, istante) e totali (nome, ms ui, ms tess, vertici)
    marks: Vec<(&'static str, usize, Instant)>,
    sect: Vec<(&'static str, f64, f64, usize)>,
    /// elementi fissi disegnati una volta in texture (vedi ui/sprites.rs)
    sprites: Sprites,
}

/// spostamento verticale del testo nei campi PATH / EXPORT NAME: nel browser le maiuscole
/// stavano circa un pixel sopra il centro del campo
const TEXT_DY: f32 = -1.0;

/// modalita' di verifica: DC_SHOT=file.png scatta uno screenshot della finestra ed esce
struct Shot {
    path: String,
    frames: u32,
    done: Arc<std::sync::atomic::AtomicBool>,
    requested: bool,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let ctx = cc.egui_ctx.clone();
        crate::ui::setup_style(&ctx);
        let cfg = settings::load();
        let (tx, rx) = channel();
        let mut engine = Engine::new(ctx.clone());
        engine.set_volume_db(cfg.vol_db);
        engine.set_eq(&cfg.eq);
        let now = Instant::now();
        let mut app = App {
            engine,
            file: None,
            next_id: 1,
            gain_lin: dsp::db_to_gain(cfg.vol_db),
            cfg,
            start: 0.0,
            end: 0.0,
            cursor: 0.0,
            view_start: 0.0,
            view_end: 1.0,
            playing: false,
            cur_tr: None,
            active_tr: Vec::new(),
            arm_start: false,
            prev_sel: (-1.0, -1.0),
            drag: None,
            zhover: None,
            eq_hover: None,
            eq_off: egui::Vec2::ZERO,
            ov_bar_hover: false,
            last_x: 0.0,
            down_x: 0.0,
            down_s: 0.0,
            pan_s: 0.0,
            ov_off: 0.0,
            knob_y: 0.0,
            knob_t: 0.0,
            knob_hover: None,
            mouse: None,
            last_press: None,
            dbl_armed: false,
            flashes: Vec::new(),
            status: "PRONTO".into(),
            status_kind: Kind::Normal,
            last_saved: None,
            dir_status: DirStatus::Invalid,
            dir_check_at: None,
            export_led_until: None,
            save_at: None,
            freqs: screens::freqs(),
            spec_disp: vec![-200.0; NPTS],
            spec_live: vec![-200.0; NPTS],
            static_pts: None,
            static_at: None,
            analyser: dsp::Analyser::new(8192),
            meter: MeterLevels { l: -100.0, r: -100.0, pl: -100.0, pr: -100.0 },
            meter_hold: [now, now],
            clip: false,
            meter_live: true,
            tap_l: Vec::new(),
            tap_r: Vec::new(),
            ov_cache: OvCache::default(),
            tx,
            rx,
            dialog_open: false,
            last_frame: now,
            prof: std::env::var_os("DC_PROF").map(|_| (now, 0, 0.0, 0.0)),
            marks: Vec::new(),
            sect: Vec::new(),
            sprites: Sprites::new(cc.wgpu_render_state.clone()),
            ctx,
            shot: std::env::var("DC_SHOT").ok().map(|path| Shot { path, frames: 0, done: Default::default(), requested: false }),
        };
        if app.cfg.dir.trim().is_empty() {
            app.cfg.dir = files::default_dir();
        }
        app.check_dir();
        if let Some(e) = app.engine.error.clone() {
            app.set_status(&format!("AUDIO: {}", e.to_uppercase()), Kind::Warn);
        }
        // file passato da riga di comando (es. "Apri con...")
        if let Some(p) = std::env::args_os().nth(1).map(PathBuf::from).or_else(|| std::env::var_os("DC_FILE").map(PathBuf::from)) {
            if p.is_file() {
                app.load_path(p);
            }
        }
        app
    }

    fn sr(&self) -> f64 {
        self.file.as_ref().map(|f| f.sr as f64).unwrap_or(48000.0)
    }
    fn len(&self) -> f64 {
        self.file.as_ref().map(|f| f.len as f64).unwrap_or(0.0)
    }
    fn min_sel(&self) -> f64 {
        (self.sr() * 0.001).round()
    }

    // ---------------------- impostazioni salvate ------------------------
    fn save(&mut self) {
        self.save_at = Some(Instant::now() + Duration::from_millis(300));
    }
    fn save_now(&mut self) {
        self.save_at = None;
        settings::save(&self.cfg);
    }

    // ------------------------------ MANOPOLE ------------------------------
    fn kval(&self, k: KnobId) -> f64 {
        let c = &self.cfg;
        match k {
            KnobId::Sens => c.sens,
            KnobId::Pre => c.pre_ms,
            KnobId::FadeIn => c.fade_in,
            KnobId::FadeOut => c.fade_out,
            KnobId::Vol => c.vol_db,
            KnobId::HpFreq => c.eq.hp.freq,
            KnobId::HpSlope => c.eq.hp.slope as f64,
            KnobId::BellFreq => c.eq.bell.freq,
            KnobId::BellQ => c.eq.bell.q,
            KnobId::BellGain => c.eq.bell.gain,
            KnobId::LpFreq => c.eq.lp.freq,
            KnobId::LpSlope => c.eq.lp.slope as f64,
        }
    }

    fn knob_set(&mut self, k: KnobId, v: f64) {
        let d = kdef(k);
        let v = if matches!(d.scale, Scale::Steps(_)) { v } else { v.clamp(d.min, d.max) };
        if v == self.kval(k) {
            return;
        }
        match k {
            KnobId::Sens => {
                self.cfg.sens = v;
                self.update_active_tr();
                self.save();
            }
            KnobId::Pre => {
                let old = self.cfg.pre_ms;
                self.cfg.pre_ms = v;
                // se START e' agganciato a un transiente, lo sposta col nuovo pre-roll
                if let Some(t) = self.cur_tr {
                    let sr = self.sr();
                    if (self.start - (t - old * sr / 1000.0)).abs() < 2.0 {
                        self.start = (t - v * sr / 1000.0).round().max(0.0);
                        self.sync_sel();
                    }
                }
                self.save();
            }
            KnobId::FadeIn => {
                self.cfg.fade_in = v;
                self.sync_sel();
            }
            KnobId::FadeOut => {
                self.cfg.fade_out = v;
                self.sync_sel();
            }
            KnobId::Vol => {
                self.cfg.vol_db = v;
                self.gain_lin = dsp::db_to_gain(v);
                self.engine.set_volume_db(v);
                self.save();
            }
            KnobId::HpFreq => self.set_band(|e| e.hp.freq = v),
            KnobId::HpSlope => self.set_band(|e| e.hp.slope = v as u32),
            KnobId::BellFreq => self.set_band(|e| e.bell.freq = v),
            KnobId::BellQ => self.set_band(|e| e.bell.q = v),
            KnobId::BellGain => self.set_band(|e| e.bell.gain = v),
            KnobId::LpFreq => self.set_band(|e| e.lp.freq = v),
            KnobId::LpSlope => self.set_band(|e| e.lp.slope = v as u32),
        }
    }

    fn set_band(&mut self, f: impl FnOnce(&mut dsp::EqParams)) {
        f(&mut self.cfg.eq);
        self.engine.set_eq(&self.cfg.eq);
        self.schedule_static_spec();
        self.save();
    }
    fn toggle_band(&mut self, b: usize) {
        self.set_band(|e| match b {
            0 => e.hp.on = !e.hp.on,
            1 => e.bell.on = !e.bell.on,
            _ => e.lp.on = !e.lp.on,
        });
    }

    // --------------------------- PULSANTI ---------------------------------
    fn flash(&mut self, b: BtnId) {
        self.flashes.retain(|f| f.0 != b);
        self.flashes.push((b, Instant::now() + Duration::from_millis(130)));
    }

    fn click(&mut self, b: BtnId) {
        match b {
            BtnId::Play => self.toggle_play(),
            BtnId::Loop => self.toggle_loop(),
            BtnId::Prev => self.jump(-1),
            BtnId::Next => self.jump(1),
            BtnId::AutoEnd => {
                self.cfg.auto_end = !self.cfg.auto_end;
                self.flash(BtnId::AutoEnd);
                self.sync_sel();
            }
            BtnId::Export => self.do_export(),
            BtnId::Open => self.open_dialog(),
            BtnId::Folder => self.pick_folder(),
            BtnId::ZoomIn => {
                let c = self.center_sample();
                self.zoom_at(0.5, c);
            }
            BtnId::ZoomOut => {
                let c = self.center_sample();
                self.zoom_at(2.0, c);
            }
            BtnId::ZoomSel => self.zoom_to_sel(),
            BtnId::Band(i) => self.toggle_band(i),
        }
    }

    fn toggle_play(&mut self) {
        if self.file.is_none() {
            return;
        }
        self.flash(BtnId::Play);
        if self.engine.playing() {
            self.engine.pause();
            self.cursor = self.engine.position();
            self.arm_start = self.cfg.auto_end && !self.cfg.looping;
            self.playing = false;
            return;
        }
        let mut p = self.cursor;
        if self.arm_start {
            p = self.start; // selezione appena fatta: si parte da START
        }
        if self.cfg.looping && (p < self.start || p >= self.end) {
            p = self.start;
        }
        if self.cfg.auto_end && !self.cfg.looping && p >= self.end - self.sr() * 0.05 && p <= self.end + 1.0 {
            p = self.start; // fermo su (o quasi) END: si riparte da START
        }
        self.arm_start = false;
        if p >= self.len() - 1.0 {
            p = 0.0;
        }
        self.cursor = p;
        self.engine.play(p.round() as usize);
    }

    /// fine automatica (fine file o AUTO END): cursore su END e prossimo play da START
    fn on_ended(&mut self) {
        self.cursor = self.engine.position();
        self.playing = false;
        if self.cfg.auto_end && !self.cfg.looping {
            self.arm_start = true;
        }
    }

    fn toggle_loop(&mut self) {
        self.cfg.looping = !self.cfg.looping;
        self.flash(BtnId::Loop);
        self.sync_sel();
        self.save();
    }

    // ------------------------ SELEZIONE / CURSORE -------------------------
    fn sync_sel(&mut self) {
        if self.end < self.start {
            std::mem::swap(&mut self.start, &mut self.end);
        }
        let len = self.len();
        self.start = self.start.round().clamp(0.0, len);
        self.end = self.end.round().clamp(0.0, len);
        let key = (self.start, self.end);
        if key != self.prev_sel {
            self.prev_sel = key;
            if !self.engine.playing() {
                self.arm_start = true;
            }
        }
        let sr = self.sr();
        self.engine
            .set_selection(self.cfg.looping, self.start, self.end, self.cfg.fade_in * sr / 1000.0, self.cfg.fade_out * sr / 1000.0, self.cfg.auto_end);
        self.schedule_static_spec();
        self.save();
    }

    fn seek_to(&mut self, s: f64) {
        self.arm_start = false;
        self.cursor = s.clamp(0.0, (self.len() - 1.0).max(0.0));
        self.engine.seek(self.cursor.round() as usize);
    }

    // ----------------------------- TRANSIENTI -----------------------------
    fn update_active_tr(&mut self) {
        let th = 14.0 - self.cfg.sens / 100.0 * 12.0; // SENS 0% => servono 14 dB di salita, 100% => 2 dB
        self.active_tr = match &self.file {
            Some(f) => f.tr_all.iter().filter(|t| t.strength as f64 >= th).map(|t| t.pos).collect(),
            None => Vec::new(),
        };
    }

    fn jump(&mut self, dir: i32) {
        self.flash(if dir > 0 { BtnId::Next } else { BtnId::Prev });
        if self.file.is_none() {
            return;
        }
        if self.active_tr.is_empty() {
            self.set_status("NESSUN TRANSIENTE: ALZA \"SENS\"", Kind::Warn);
            return;
        }
        let sr = self.sr();
        let pre = self.cfg.pre_ms * sr / 1000.0;
        let eps = sr * 0.002;
        let r = match self.cur_tr {
            Some(t) if (self.start - (t - pre)).abs() < 2.0 => t,
            _ => self.start + pre,
        };
        let t = if dir > 0 {
            self.active_tr.iter().find(|&&p| p as f64 > r + eps).copied()
        } else {
            self.active_tr.iter().rev().find(|&&p| (p as f64) < r - eps).copied()
        };
        let Some(t) = t else { return };
        self.set_to_transient(t as f64);
        if self.engine.playing() {
            self.engine.seek(self.start as usize);
        }
    }

    fn set_to_transient(&mut self, t: f64) {
        let sr = self.sr();
        let pre = self.cfg.pre_ms * sr / 1000.0;
        let eps = sr * 0.002;
        let len = self.min_sel().max(self.end - self.start);
        self.cur_tr = Some(t);
        self.start = (t - pre).round().max(0.0);
        if self.cfg.auto_end {
            let nx = self.active_tr.iter().find(|&&p| p as f64 > t + eps).copied();
            self.end = match nx {
                Some(n) => (self.start + self.min_sel()).max((n as f64 - pre).round()),
                None => self.len(),
            };
        } else {
            self.end = self.len().min(self.start + len);
        }
        self.cursor = self.start;
        self.engine.seek(self.start as usize);
        self.ensure_visible(self.start, self.end);
        self.sync_sel();
    }

    // -------------------------------- VISTA ------------------------------
    fn clamp_view(&mut self) {
        let mut span = self.view_end - self.view_start;
        let len = self.len();
        if span < 24.0 {
            span = 24.0;
        }
        if span > len {
            span = len;
        }
        if self.view_start < 0.0 {
            self.view_start = 0.0;
        }
        if self.view_start + span > len {
            self.view_start = len - span;
        }
        self.view_end = self.view_start + span;
    }
    fn zoom_at(&mut self, factor: f64, anchor: f64) {
        if self.file.is_none() {
            return;
        }
        let span = self.view_end - self.view_start;
        let ns = (span * factor).min(self.len()).max(24.0);
        self.view_start = anchor - (anchor - self.view_start) * ns / span;
        self.view_end = self.view_start + ns;
        self.clamp_view();
    }
    fn center_sample(&self) -> f64 {
        let c = self.cursor;
        if c >= self.view_start && c <= self.view_end {
            c
        } else {
            (self.view_start + self.view_end) / 2.0
        }
    }
    fn zoom_to_sel(&mut self) {
        if self.file.is_none() {
            return;
        }
        let l = self.min_sel().max(self.end - self.start);
        self.view_start = self.start - l * 0.12;
        self.view_end = self.end + l * 0.12;
        self.clamp_view();
    }
    fn ensure_visible(&mut self, a: f64, b: f64) {
        let mut span = self.view_end - self.view_start;
        if b - a > span * 0.85 {
            span = (b - a) * 1.35;
        }
        if a < self.view_start || b > self.view_end || span != self.view_end - self.view_start {
            self.view_start = a - span * 0.2;
            self.view_end = self.view_start + span;
            self.clamp_view();
        }
    }

    fn view(&self) -> View<'_> {
        let (chans, mip, len, sr, id): (Option<&[Vec<f32>]>, &[MipLevel], usize, u32, u64) = match &self.file {
            Some(f) => (Some(f.chans.as_slice()), &f.mip, f.len, f.sr, f.id),
            None => (None, &[], 0, 48000, 0),
        };
        View {
            chans,
            mip,
            len,
            sr,
            file_id: id,
            start: self.start,
            end: self.end,
            cursor: self.cursor,
            view_start: self.view_start,
            view_end: self.view_end,
            gain_lin: self.gain_lin,
            fade_in: self.cfg.fade_in,
            fade_out: self.cfg.fade_out,
            active_tr: &self.active_tr,
            eq: &self.cfg.eq,
            playing: self.playing,
        }
    }

    // ------------------------- WAVEFORM ZOOMATA (mouse) -------------------
    fn z_s(&self, r: Rect, x: f32) -> f64 {
        self.view_start + (x / r.width()) as f64 * (self.view_end - self.view_start)
    }

    fn zoom_press(&mut self, r: Rect, pos: Pos2, middle: bool, alt: bool) {
        if self.file.is_none() {
            self.open_dialog();
            return;
        }
        let (x, y) = (pos.x - r.left(), pos.y - r.top());
        self.last_x = x;
        if middle || alt {
            self.drag = Some(Drag::Zoom(ZDrag::Pan));
            self.pan_s = self.z_s(r, x);
            return;
        }
        let hit = screens::zoom_hit(r, &self.view(), x, y);
        let d = match hit {
            ZoomHit::Cursor => ZDrag::Cursor,
            ZoomHit::Start => ZDrag::Start,
            ZoomHit::End => ZDrag::End,
            ZoomHit::Pending => ZDrag::Pending,
        };
        self.drag = Some(Drag::Zoom(d));
        self.down_x = x;
        self.down_s = self.z_s(r, x).clamp(0.0, self.len());
        if d == ZDrag::Cursor {
            self.seek_to(self.down_s);
        }
        if d == ZDrag::Start || d == ZDrag::End {
            self.cur_tr = None;
        }
    }

    fn apply_zoom_drag(&mut self, r: Rect, x: f32) {
        let s = self.z_s(r, x).clamp(0.0, self.len());
        let Some(Drag::Zoom(d)) = self.drag else { return };
        match d {
            ZDrag::Cursor => self.seek_to(s),
            ZDrag::Start => {
                self.start = s.min(self.end - self.min_sel());
                self.sync_sel();
            }
            ZDrag::End => {
                self.end = s.max(self.start + self.min_sel());
                self.sync_sel();
            }
            ZDrag::Pan => {
                let span = self.view_end - self.view_start;
                self.view_start = self.pan_s - (x / r.width()) as f64 * span;
                self.view_end = self.view_start + span;
                self.clamp_view();
            }
            ZDrag::Pending | ZDrag::Select => {
                if d == ZDrag::Pending {
                    if (x - self.down_x).abs() < 4.0 {
                        return;
                    }
                    self.drag = Some(Drag::Zoom(ZDrag::Select));
                    self.cur_tr = None;
                }
                let a = self.down_s.min(s);
                let b = self.down_s.max(s);
                self.start = a;
                self.end = b.max(a + self.min_sel());
                self.sync_sel();
            }
        }
    }

    /// selezione disegnata a mano: START si aggancia al primo transiente al suo interno,
    /// END si sposta della stessa quantita' (la lunghezza disegnata resta uguale)
    fn snap_selection(&mut self) {
        let pre = (self.cfg.pre_ms * self.sr() / 1000.0).round();
        let Some(t) = self.active_tr.iter().find(|&&p| p as f64 >= self.start && (p as f64) < self.end).copied() else { return };
        let len = self.end - self.start;
        self.cur_tr = Some(t as f64);
        self.start = (t as f64 - pre).max(0.0);
        self.end = self.len().min(self.start + len);
        self.sync_sel();
    }

    fn zoom_wheel(&mut self, r: Rect, pos: Pos2, dx: f32, dy: f32, shift: bool) {
        if self.file.is_none() {
            return;
        }
        if shift || dx.abs() > dy.abs() {
            let span = self.view_end - self.view_start;
            let d = (if shift { dy } else { dx }) as f64 / r.width() as f64 * span;
            self.view_start += d;
            self.view_end += d;
            self.clamp_view();
        } else {
            let a = self.z_s(r, pos.x - r.left());
            self.zoom_at((dy as f64 * 0.0018).exp(), a);
        }
    }

    // ------------------------------ OVERVIEW (mouse) ----------------------
    fn ov_press(&mut self, r: Rect, pos: Pos2) {
        if self.file.is_none() {
            self.open_dialog();
            return;
        }
        let s = ((pos.x - r.left()) / r.width()) as f64 * self.len();
        if pos.y - r.top() >= r.height() - layout::OV_BAR {
            self.drag = Some(Drag::OvBar);
            if s < self.view_start || s > self.view_end {
                let span = self.view_end - self.view_start;
                self.view_start = s - span / 2.0;
                self.view_end = s + span / 2.0;
                self.clamp_view();
            }
            self.ov_off = s - self.view_start;
        } else {
            self.drag = Some(Drag::OvSeek);
            self.ov_seek(s);
        }
    }
    fn ov_seek(&mut self, s: f64) {
        self.seek_to(s);
        if self.cursor < self.view_start || self.cursor > self.view_end {
            let span = self.view_end - self.view_start;
            self.view_start = self.cursor - span / 2.0;
            self.view_end = self.view_start + span;
            self.clamp_view();
        }
    }

    // ------------------------------ EQ (mouse) ----------------------------
    fn pick_band(&self, r: Rect, pos: Pos2) -> Option<Band> {
        let mut best = None;
        let mut bd = 1e9f32;
        for (b, h) in screens::eq_handles(r, &self.cfg.eq) {
            let d = if b == Band::Bell { (pos.x - h.x).hypot((pos.y - h.y) * 0.6) } else { (pos.x - h.x).abs() + 12.0 };
            if d < bd {
                bd = d;
                best = Some(b);
            }
        }
        best
    }

    fn eq_drag_to(&mut self, r: Rect, pos: Pos2, b: Band) {
        let e = screens::EqGeom::new(r);
        let f = e.xf(pos.x - self.eq_off.x).clamp(20.0, 20000.0);
        match b {
            Band::Hp => self.set_band(|q| q.hp.freq = f),
            Band::Lp => self.set_band(|q| q.lp.freq = f),
            Band::Bell => {
                let g = e.ydb(pos.y - self.eq_off.y).clamp(-24.0, 24.0);
                self.set_band(|q| {
                    q.bell.freq = f;
                    q.bell.gain = g;
                });
            }
        }
    }

    fn eq_wheel(&mut self, b: Band, up: bool) {
        match b {
            Band::Bell => {
                let q = (self.cfg.eq.bell.q * if up { 1.12 } else { 1.0 / 1.12 }).clamp(0.1, 18.0);
                self.set_band(|e| e.bell.q = q);
            }
            Band::Hp | Band::Lp => {
                let cur = if b == Band::Hp { self.cfg.eq.hp.slope } else { self.cfg.eq.lp.slope } as f64;
                let i = SLOPES.iter().position(|&s| s == cur).unwrap_or(1) as i32 + if up { 1 } else { -1 };
                if i >= 0 && (i as usize) < SLOPES.len() {
                    let s = SLOPES[i as usize] as u32;
                    self.set_band(|e| if b == Band::Hp { e.hp.slope = s } else { e.lp.slope = s });
                }
            }
        }
    }

    // ------------------------------ FILE ----------------------------------
    fn open_dialog(&mut self) {
        if self.dialog_open {
            return;
        }
        self.dialog_open = true;
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let r = pollster::block_on(
                rfd::AsyncFileDialog::new()
                    .set_title("Apri file audio")
                    .add_filter("Audio", &decode::EXTENSIONS)
                    .pick_file(),
            );
            let _ = tx.send(Async::Opened(r.map(|h| h.path().to_path_buf())));
            ctx.request_repaint();
        });
    }

    fn pick_folder(&mut self) {
        if self.dialog_open {
            return;
        }
        self.dialog_open = true;
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        let start = files::start_dir(&self.cfg.dir);
        std::thread::spawn(move || {
            let r = pollster::block_on(rfd::AsyncFileDialog::new().set_title("Scegli la cartella di export").set_directory(start).pick_folder());
            let _ = tx.send(Async::Folder(r.map(|h| h.path().to_path_buf())));
            ctx.request_repaint();
        });
    }

    fn load_path(&mut self, path: PathBuf) {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        self.set_status(&format!("CARICAMENTO {name} …"), Kind::Normal);
        if self.engine.playing() {
            self.engine.pause();
        }
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let result = decode::decode_file(&path).map(|d| {
                let mip = dsp::build_mipmap(&d.chans);
                let tr = dsp::detect_transients(&d.chans, d.sr);
                (Arc::new(d.chans), d.sr, mip, tr)
            });
            let _ = tx.send(Async::Loaded { name, result });
            ctx.request_repaint();
        });
    }

    fn file_loaded(&mut self, name: String, chans: Chans, sr: u32, mip: Vec<MipLevel>, tr_all: Vec<Transient>) {
        let len = chans[0].len();
        let nch = chans.len();
        self.engine.load(chans.clone(), sr);
        self.engine.set_volume_db(self.cfg.vol_db);
        self.engine.set_eq(&self.cfg.eq);
        self.file = Some(FileData { chans, mip, len, sr, id: self.next_id, name: name.clone(), info: String::new(), tr_all });
        self.next_id += 1;
        self.update_active_tr();
        // vista iniziale: primi 3 secondi, selezione sul primo colpo
        let srf = sr as f64;
        let lenf = len as f64;
        self.view_start = 0.0;
        self.view_end = lenf.min(srf * 3.0);
        self.start = 0.0;
        self.end = lenf.min((srf * 0.4).round());
        self.cur_tr = None;
        if let Some(&t) = self.active_tr.first() {
            self.set_to_transient(t as f64);
        } else {
            self.cursor = 0.0;
            self.sync_sel();
        }
        if self.active_tr.is_empty() || self.end - self.start < srf * 0.05 {
            self.end = lenf.min(self.start + (srf * 0.4).round());
        }
        self.sync_sel();
        // DC_VIEW=inizio,fine (secondi): vista iniziale fissa (per le verifiche)
        if let Some((a, b)) = std::env::var("DC_VIEW").ok().and_then(|v| {
            let (a, b) = v.split_once(',')?;
            Some((a.trim().parse::<f64>().ok()?, b.trim().parse::<f64>().ok()?))
        }) {
            self.view_start = (a * srf).clamp(0.0, lenf);
            self.view_end = (b * srf).clamp(self.view_start + 16.0, lenf.max(self.view_start + 16.0));
        }
        let dur = lenf / srf;
        let info = format!(
            "{}:{:02}  ·  {:.1} kHz  ·  {}  ·  {} COLPI",
            (dur / 60.0).floor() as i64,
            (dur % 60.0).floor() as i64,
            srf / 1000.0,
            if nch == 2 { "STEREO" } else { "MONO" },
            self.active_tr.len()
        );
        if let Some(f) = &mut self.file {
            f.info = info;
        }
        self.static_pts = None;
        self.set_status(&format!("CARICATO: {name}"), Kind::Normal);
    }

    // ------------------------------ EXPORT --------------------------------
    fn check_dir(&mut self) {
        self.dir_check_at = None;
        self.dir_status = files::dir_status(&self.cfg.dir);
    }

    fn do_export(&mut self) {
        self.flash(BtnId::Export);
        let Some(f) = &self.file else {
            self.set_status("CARICA PRIMA UN FILE AUDIO", Kind::Warn);
            return;
        };
        if self.end - self.start < self.min_sel() {
            self.set_status("SELEZIONE TROPPO CORTA", Kind::Warn);
            return;
        }
        let r = audio::render_selection(&f.chans, f.sr, self.start as usize, self.end as usize, self.cfg.fade_in, self.cfg.fade_out, &self.cfg.eq, self.cfg.vol_db);
        let bytes = dsp::encode_wav(&r.chans, r.sr, 24);
        let peak_db = 20.0 * (r.peak.max(1e-9) as f64).log10();
        let clip_note = if r.peak > 1.0 { format!("  ⚠ CLIP +{:.1} dB", peak_db) } else { String::new() };
        let mut name = self.cfg.name.trim().to_string();
        if name.is_empty() {
            name = "sample".into();
        }
        if name.to_lowercase().ends_with(".wav") {
            name.truncate(name.len() - 4);
        }
        match files::save_wav(self.cfg.dir.trim(), &name, &bytes) {
            Err(e) => {
                self.set_status(&format!("ERRORE: {e}"), Kind::Err);
                return;
            }
            Ok(path) => {
                let kind = if r.peak > 1.0 { Kind::Warn } else { Kind::Ok };
                self.set_status(&format!("✓ SALVATO  {path}{clip_note}   (clic = mostra nella cartella)"), kind);
                self.last_saved = Some(path);
                self.check_dir();
            }
        }
        self.export_led_until = Some(Instant::now() + Duration::from_millis(900));
        self.save_now();
    }

    fn set_status(&mut self, msg: &str, kind: Kind) {
        self.status = msg.to_string();
        self.status_kind = kind;
    }

    // ------------------------------ SPETTRO -------------------------------
    fn schedule_static_spec(&mut self) {
        self.static_at = Some(Instant::now() + Duration::from_millis(120));
    }
    fn compute_static_spec(&mut self) {
        self.static_at = None;
        let Some(f) = &self.file else {
            self.static_pts = None;
            return;
        };
        if self.end - self.start < 64.0 {
            self.static_pts = None;
            return;
        }
        let a = self.start as usize;
        let b = (self.end as usize).min(a + f.sr as usize * 3);
        let bins = dsp::segment_spectrum(&f.chans, a, b, 8192);
        let mut pts = vec![0f32; NPTS];
        screens::spec_to_points(&bins, f.sr as f64, &self.freqs, &mut pts);
        self.static_pts = Some(pts);
    }

    // ------------------------------ METER ---------------------------------
    fn update_meter(&mut self, k: f32) {
        let now = Instant::now();
        self.engine.taps.read(1024, &mut self.tap_l, &mut self.tap_r);
        for ch in 0..2 {
            let buf = if ch == 0 { &self.tap_l } else { &self.tap_r };
            let pk = buf.iter().fold(0f32, |m, v| m.max(v.abs()));
            if pk > 1.0 {
                self.clip = true;
            }
            let db = 20.0 * (pk + 1e-9).log10();
            let (lvl, peak) = if ch == 0 { (&mut self.meter.l, &mut self.meter.pl) } else { (&mut self.meter.r, &mut self.meter.pr) };
            *lvl = db.max(*lvl - 1.2 * k);
            if db >= *peak {
                *peak = db;
                self.meter_hold[ch] = now;
            } else if now.duration_since(self.meter_hold[ch]) > Duration::from_millis(1200) {
                *peak -= 1.5 * k;
            }
        }
    }

    /// aggiorna lo spettro mostrato; restituisce quanto si e' mosso
    fn update_spectrum(&mut self, k: f32, band_resp: &[(Band, Vec<f64>)]) -> f32 {
        let mut moving = 0f32;
        if self.playing && self.file.is_some() {
            self.engine.taps.read(8192, &mut self.tap_l, &mut self.tap_r);
            let mono: Vec<f32> = self.tap_l.iter().zip(&self.tap_r).map(|(l, r)| 0.5 * (l + r)).collect();
            self.analyser.analyse(&mono, 0.6f64.powf(k as f64));
            let sr = self.sr(); // le prese girano alla frequenza del file (prima del ricampionamento)
            screens::spec_to_points(&self.analyser.out_db, sr, &self.freqs, &mut self.spec_live);
            for i in 0..NPTS {
                self.spec_disp[i] = self.spec_live[i].max(self.spec_disp[i] - 1.6 * k);
            }
            moving = 1.0;
        } else if let Some(sp) = &self.static_pts {
            let ease = 1.0 - (1.0 - 0.22f32).powf(k);
            for i in 0..NPTS {
                let mut t = sp[i] + self.cfg.vol_db as f32;
                for (_, r) in band_resp {
                    t += r[i] as f32;
                }
                let d = (t - self.spec_disp[i]) * ease;
                self.spec_disp[i] += d;
                moving = moving.max(d.abs());
            }
        } else {
            for v in self.spec_disp.iter_mut() {
                if *v > -200.0 {
                    *v -= 1.5 * k;
                    moving = 1.0;
                }
            }
        }
        for v in self.spec_disp.iter_mut() {
            if !(*v > -200.0) {
                *v = -200.0; // mai valori non validi
            }
        }
        moving
    }

    // ------------------------------ ASINCRONI ------------------------------
    fn poll_async(&mut self) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Async::Opened(p) => {
                    self.dialog_open = false;
                    if let Some(p) = p {
                        self.load_path(p);
                    }
                }
                Async::Folder(p) => {
                    self.dialog_open = false;
                    if let Some(p) = p {
                        self.cfg.dir = p.to_string_lossy().into_owned();
                        self.save_now();
                        self.check_dir();
                    }
                }
                Async::Loaded { name, result } => match result {
                    Ok((chans, sr, mip, tr)) => self.file_loaded(name, chans, sr, mip, tr),
                    Err(e) => self.set_status(&format!("IMPOSSIBILE LEGGERE IL FILE: {e}"), Kind::Err),
                },
            }
        }
    }
}

// =====================================================================
//  Ciclo dell'interfaccia
// =====================================================================
/// come l'HTML con white-space: nowrap, gli spazi consecutivi diventano uno solo
fn collapse_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn wheel_delta(unit: MouseWheelUnit, d: egui::Vec2) -> (f32, f32) {
    // come il deltaX/deltaY del browser: positivo = rotella verso il basso
    let k = match unit {
        MouseWheelUnit::Point => 1.0,
        MouseWheelUnit::Line => 100.0,
        MouseWheelUnit::Page => 800.0,
    };
    (-d.x * k, -d.y * k)
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f32().min(0.25);
        self.last_frame = now;
        let k = (dt * 60.0).max(0.01); // fattore rispetto ai 60 fps del browser

        self.poll_async();
        if self.engine.take_ended() {
            self.on_ended();
        }
        let mut wake: Vec<Duration> = Vec::new();
        if let Some(d) = self.engine.tick() {
            wake.push(d);
        }

        // timer
        if let Some(t) = self.save_at {
            if now >= t {
                self.save_now();
            } else {
                wake.push(t - now);
            }
        }
        if let Some(t) = self.dir_check_at {
            if now >= t {
                self.check_dir();
            } else {
                wake.push(t - now);
            }
        }
        if let Some(t) = self.static_at {
            if now >= t {
                self.compute_static_spec();
            } else {
                wake.push(t - now);
            }
        }
        self.flashes.retain(|f| f.1 > now);
        for f in &self.flashes {
            wake.push(f.1 - now);
        }
        if let Some(t) = self.export_led_until {
            if now >= t {
                self.export_led_until = None;
            } else {
                wake.push(t - now);
            }
        }

        let screen = ctx.content_rect();
        let painter = ui.painter().clone();
        let measure = |s: &str, fam: &str, size: f32, sp: f32| text_width(&painter, s, font(fam, size), sp);
        let l = layout::compute(screen.size(), &measure);

        // ------------------------------ input ------------------------------
        self.handle_files(&ctx);
        self.handle_pointer(&ctx, &l);
        self.handle_keys(&ctx);

        // ------------------------------ frame ------------------------------
        if self.file.is_some() {
            self.playing = self.engine.playing();
            if self.playing && self.drag != Some(Drag::Zoom(ZDrag::Cursor)) && self.drag != Some(Drag::OvSeek) {
                self.cursor = self.engine.position();
            }
            // auto-scroll mentre si trascina vicino ai bordi
            if let Some(Drag::Zoom(d)) = self.drag {
                if matches!(d, ZDrag::Start | ZDrag::End | ZDrag::Select | ZDrag::Cursor) {
                    let wd = l.zoom.width();
                    let span = self.view_end - self.view_start;
                    let mut dd = 0.0;
                    if self.last_x < 12.0 {
                        dd = -((12.0 - self.last_x) / wd) as f64 * span * 0.15 * k as f64;
                    } else if self.last_x > wd - 12.0 {
                        dd = ((self.last_x - (wd - 12.0)) / wd) as f64 * span * 0.15 * k as f64;
                    }
                    if dd != 0.0 {
                        self.view_start += dd;
                        self.view_end += dd;
                        self.clamp_view();
                        let x = self.last_x;
                        self.apply_zoom_drag(l.zoom, x);
                    }
                }
            }
            // segui il cursore durante la riproduzione
            if self.playing && self.drag.is_none() && (self.cursor > self.view_end || self.cursor < self.view_start) {
                let span = self.view_end - self.view_start;
                self.view_start = self.cursor - span * 0.08;
                self.view_end = self.view_start + span;
                self.clamp_view();
            }
        } else {
            self.playing = false;
        }

        // spettro e meter
        let sr = self.sr();
        let band_resp: Vec<(Band, Vec<f64>)> =
            dsp::BANDS.iter().filter(|&&b| self.cfg.eq.band_on(b)).map(|&b| (b, self.cfg.eq.band_response(b, &self.freqs, sr))).collect();
        let moving = self.update_spectrum(k, &band_resp);
        if self.playing || self.meter_live {
            self.update_meter(k);
            self.meter_live = self.playing || self.meter.l.max(self.meter.r).max(self.meter.pl).max(self.meter.pr) > -60.0;
        }

        // ------------------------------ disegno ------------------------------
        self.draw(ui, &painter, &l, &band_resp);

        if let Some(sh) = &mut self.shot {
            if sh.done.load(std::sync::atomic::Ordering::Relaxed) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else if self.file.is_some() || std::env::var_os("DC_FILE").is_none() {
                sh.frames += 1;
                let after: u32 = std::env::var("DC_SHOT_FRAMES").ok().and_then(|v| v.parse().ok()).unwrap_or(40);
                if sh.frames > after && !sh.requested {
                    sh.requested = true;
                    let (path, done, c2) = (sh.path.clone(), sh.done.clone(), ctx.clone());
                    ctx.request_screenshot(move |img| {
                        let _ = image::save_buffer(&path, img.as_raw(), img.width() as u32, img.height() as u32, image::ColorType::Rgba8);
                        done.store(true, std::sync::atomic::Ordering::Relaxed);
                        c2.request_repaint();
                    });
                }
            }
            ctx.request_repaint();
        }

        if self.prof.is_some() && self.marks.len() > 1 {
            let lid = painter.layer_id();
            let all: Vec<egui::epaint::ClippedShape> = ctx.graphics(|g| g.get(lid).map(|l| l.all_entries().cloned().collect()).unwrap_or_default());
            let ppp = ctx.pixels_per_point();
            let marks = std::mem::take(&mut self.marks);
            for w in marks.windows(2) {
                let (a, b) = (w[0].1.min(all.len()), w[1].1.min(all.len()));
                let t = Instant::now();
                let prims = ctx.tessellate(all[a..b].to_vec(), ppp);
                let tess = t.elapsed().as_secs_f64() * 1000.0;
                let verts: usize = prims.iter().map(|c| match &c.primitive { egui::epaint::Primitive::Mesh(m) => m.vertices.len(), _ => 0 }).sum();
                let uims = w[1].2.duration_since(w[0].2).as_secs_f64() * 1000.0;
                match self.sect.iter_mut().find(|x| x.0 == w[1].0) {
                    Some(x) => { x.1 += uims; x.2 += tess; x.3 += verts; }
                    None => self.sect.push((w[1].0, uims, tess, verts)),
                }
            }
        }
        if let Some(pr) = &mut self.prof {
            pr.1 += 1;
            pr.2 += now.elapsed().as_secs_f64() * 1000.0;
            pr.3 += frame.info().cpu_usage.unwrap_or(0.0) as f64 * 1000.0;
            let el = pr.0.elapsed().as_secs_f64();
            if el >= 1.0 {
                let n = pr.1.max(1) as f64;
                eprintln!(
                    "fps {:5.1}  ui {:6.2} ms  frame cpu {:6.2} ms  ppp {}  sprite {} (disegnati {})",
                    pr.1 as f64 / el,
                    pr.2 / n,
                    pr.3 / n,
                    ctx.pixels_per_point(),
                    self.sprites.count(),
                    self.sprites.renders
                );
                for x in &self.sect {
                    eprintln!("   {:10} ui {:5.2} ms  tess {:5.2} ms  vertici {:7}", x.0, x.1 / n, x.2 / n, x.3 / pr.1.max(1) as usize);
                }
                self.sect.clear();
                *pr = (Instant::now(), 0, 0.0, 0.0);
            }
        }

        // ridisegno solo quando serve: da fermi la CPU resta a riposo
        if self.playing || self.drag.is_some() || moving > 0.01 || self.meter_live || self.prof.is_some() {
            ctx.request_repaint();
        } else if let Some(d) = wake.into_iter().min() {
            ctx.request_repaint_after(d + Duration::from_millis(1));
        }
    }

    fn on_exit(&mut self) {
        self.save_now();
    }
}

impl App {
    fn mark(&mut self, p: &Painter, name: &'static str) {
        if self.prof.is_some() {
            let n = p.ctx().graphics(|g| g.get(p.layer_id()).map(|l| l.all_entries().len()).unwrap_or(0));
            self.marks.push((name, n, Instant::now()));
        }
    }
    fn handle_files(&mut self, ctx: &egui::Context) {
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        if let Some(f) = dropped.first() {
            let p = f.path().to_path_buf();
            let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            if decode::is_supported(&p) {
                self.load_path(p);
            } else if !name.is_empty() {
                self.set_status(&format!("FORMATO NON SUPPORTATO: {name}"), Kind::Err);
            }
        }
    }

    fn btn_rects(&self, l: &Layout) -> Vec<(BtnId, Rect)> {
        let mut v = vec![
            (BtnId::Open, l.btn_open),
            (BtnId::Play, l.cells[CellId::Play as usize].btn),
            (BtnId::Loop, l.cells[CellId::Loop as usize].btn),
            (BtnId::Prev, l.cells[CellId::Prev as usize].btn),
            (BtnId::Next, l.cells[CellId::Next as usize].btn),
            (BtnId::AutoEnd, l.cells[CellId::AutoEnd as usize].btn),
            (BtnId::Folder, l.btn_folder),
            (BtnId::Export, l.btn_export),
            (BtnId::ZoomSel, l.zoom_btns[0]),
            (BtnId::ZoomOut, l.zoom_btns[1]),
            (BtnId::ZoomIn, l.zoom_btns[2]),
        ];
        for i in 0..3 {
            v.push((BtnId::Band(i), l.band_btns[i]));
        }
        v
    }

    /// il controllo di una manopola (o di altri elementi) e' sotto il mouse?
    fn knob_at(&self, l: &Layout, pos: Pos2) -> Option<KnobId> {
        KNOBS.iter().copied().find(|&k| l.knobs[k as usize].knob.contains(pos))
    }

    /// eventi del mouse elaborati uno per uno, nell'ordine in cui arrivano (come nel browser)
    fn handle_pointer(&mut self, ctx: &egui::Context, l: &Layout) {
        let (events, overlay) = ctx.input(|i| (i.events.clone(), !i.raw.hovered_files.is_empty()));
        for ev in events {
            match ev {
                Event::PointerMoved(pos) => {
                    self.mouse = Some(pos);
                    self.pointer_move(l, pos, ctx.input(|i| i.modifiers.shift));
                }
                Event::PointerButton { pos, button, pressed, modifiers } => {
                    self.mouse = Some(pos);
                    if overlay {
                        continue;
                    }
                    if pressed {
                        self.pointer_press(l, pos, button, modifiers);
                    } else {
                        self.pointer_release(l, pos);
                    }
                }
                Event::MouseWheel { unit, delta, modifiers, .. } => {
                    if let (Some(pos), false) = (self.mouse, overlay) {
                        let (dx, dy) = wheel_delta(unit, delta);
                        self.wheel(l, pos, dx, dy, modifiers.shift);
                    }
                }
                Event::PointerGone => {
                    self.mouse = None;
                    if self.drag.is_none() {
                        self.zhover = None;
                        self.eq_hover = None;
                        self.knob_hover = None;
                    }
                    self.ov_bar_hover = false;
                }
                _ => {}
            }
        }
        // la vista puo' cambiare anche senza muovere il mouse (play, tasti): hover aggiornato
        if let (Some(pos), None) = (self.mouse, self.drag) {
            self.update_hover(l, pos);
        }
        let Some(pos) = self.mouse else { return };

        // ---- cursore del mouse ----
        let icon = match self.drag {
            Some(Drag::Zoom(ZDrag::Pan)) => Some(CursorIcon::Grabbing),
            Some(Drag::Zoom(ZDrag::Cursor)) => Some(CursorIcon::ResizeColumn),
            Some(Drag::Zoom(ZDrag::Start | ZDrag::End)) => Some(CursorIcon::ResizeHorizontal),
            Some(Drag::Zoom(_)) => Some(CursorIcon::Crosshair),
            Some(Drag::OvBar) => Some(CursorIcon::Grab),
            Some(Drag::OvSeek) => Some(CursorIcon::ResizeColumn),
            Some(Drag::Eq(Band::Bell)) => Some(CursorIcon::Move),
            Some(Drag::Eq(_)) => Some(CursorIcon::ResizeHorizontal),
            Some(Drag::Knob(_)) => Some(CursorIcon::ResizeVertical),
            Some(Drag::Button(_)) | Some(Drag::ClipLed) => Some(CursorIcon::PointingHand),
            Some(Drag::Status) => None,
            None => {
                if overlay {
                    None
                } else if self.btn_rects(l).iter().any(|(_, r)| r.contains(pos)) || l.clip_led.contains(pos) {
                    Some(CursorIcon::PointingHand)
                } else if self.knob_hover.is_some() {
                    Some(CursorIcon::ResizeVertical)
                } else if l.status.contains(pos) && self.status_kind == Kind::Ok {
                    Some(CursorIcon::PointingHand)
                } else if l.zoom.contains(pos) {
                    match self.zhover {
                        Some(ZoomHit::Cursor) => Some(CursorIcon::ResizeColumn),
                        Some(ZoomHit::Start) | Some(ZoomHit::End) => Some(CursorIcon::ResizeHorizontal),
                        Some(ZoomHit::Pending) => Some(CursorIcon::Crosshair),
                        None => None,
                    }
                } else if l.ov.contains(pos) {
                    Some(if self.ov_bar_hover { CursorIcon::Grab } else { CursorIcon::ResizeColumn })
                } else if l.eq.contains(pos) {
                    match self.eq_hover {
                        Some(Band::Bell) => Some(CursorIcon::Move),
                        Some(_) => Some(CursorIcon::ResizeHorizontal),
                        None => None,
                    }
                } else {
                    None
                }
            }
        };
        if let Some(i) = icon {
            ctx.set_cursor_icon(i);
        }
    }

    fn pointer_press(&mut self, l: &Layout, pos: Pos2, button: PointerButton, mods: egui::Modifiers) {
        let primary = button == PointerButton::Primary;
        let middle = button == PointerButton::Middle;
        if primary {
            // doppio clic: due pressioni vicine entro 400 ms (l'azione scatta al rilascio, come dblclick)
            let now = Instant::now();
            self.dbl_armed = matches!(self.last_press, Some((t, p)) if now.duration_since(t) < Duration::from_millis(400) && (p - pos).length() < 6.0);
            self.last_press = if self.dbl_armed { None } else { Some((now, pos)) };
        }
        let in_field = l.path_field.contains(pos) || l.name_field.contains(pos);
        if !(primary || middle) || self.drag.is_some() || in_field {
            return;
        }
        if primary {
            if let Some((b, _)) = self.btn_rects(l).iter().find(|(_, r)| r.contains(pos)) {
                self.drag = Some(Drag::Button(*b));
            } else if let Some(k) = self.knob_at(l, pos) {
                self.drag = Some(Drag::Knob(k));
                self.knob_y = pos.y;
                self.knob_t = to_norm(&kdef(k), self.kval(k));
            } else if l.clip_led.contains(pos) {
                self.drag = Some(Drag::ClipLed);
            } else if l.status.contains(pos) {
                self.drag = Some(Drag::Status);
            }
        }
        if self.drag.is_none() {
            if l.zoom.contains(pos) {
                self.zoom_press(l.zoom, pos, middle, mods.alt);
            } else if primary && l.ov.contains(pos) {
                self.ov_press(l.ov, pos);
            } else if primary && l.eq.contains(pos) {
                if let Some(b) = self.pick_band(l.eq, pos) {
                    self.drag = Some(Drag::Eq(b));
                    let h = screens::eq_handles(l.eq, &self.cfg.eq).into_iter().find(|x| x.0 == b).map(|x| x.1).unwrap_or(pos);
                    self.eq_off = pos - h;
                }
            }
        }
    }

    fn pointer_move(&mut self, l: &Layout, pos: Pos2, shift: bool) {
        match self.drag {
            Some(Drag::Zoom(_)) => {
                self.last_x = pos.x - l.zoom.left();
                if self.file.is_some() {
                    let x = self.last_x;
                    self.apply_zoom_drag(l.zoom, x);
                }
            }
            Some(Drag::OvSeek) | Some(Drag::OvBar) => {
                if self.file.is_some() {
                    let s = (((pos.x - l.ov.left()) / l.ov.width()) as f64 * self.len()).clamp(0.0, self.len());
                    if self.drag == Some(Drag::OvSeek) {
                        self.ov_seek(s);
                    } else {
                        let span = self.view_end - self.view_start;
                        self.view_start = s - self.ov_off;
                        self.view_end = self.view_start + span;
                        self.clamp_view();
                    }
                }
            }
            Some(Drag::Eq(b)) => self.eq_drag_to(l.eq, pos, b),
            Some(Drag::Knob(k)) => {
                let sens = if shift { 900.0 } else { 180.0 };
                self.knob_t = (self.knob_t + ((self.knob_y - pos.y) / sens) as f64).clamp(0.0, 1.0);
                self.knob_y = pos.y;
                let v = from_norm(&kdef(k), self.knob_t);
                self.knob_set(k, v);
            }
            _ => self.update_hover(l, pos),
        }
        self.ov_bar_hover = (l.ov.contains(pos) && pos.y >= l.ov.bottom() - layout::OV_BAR) || self.drag == Some(Drag::OvBar);
    }

    fn update_hover(&mut self, l: &Layout, pos: Pos2) {
        self.zhover = if l.zoom.contains(pos) && self.file.is_some() {
            Some(screens::zoom_hit(l.zoom, &self.view(), pos.x - l.zoom.left(), pos.y - l.zoom.top()))
        } else {
            None
        };
        self.eq_hover = if l.eq.contains(pos) { self.pick_band(l.eq, pos) } else { None };
        self.knob_hover = self.knob_at(l, pos);
        if l.zoom.contains(pos) {
            self.last_x = pos.x - l.zoom.left();
        }
        self.ov_bar_hover = l.ov.contains(pos) && pos.y >= l.ov.bottom() - layout::OV_BAR;
    }

    fn pointer_release(&mut self, l: &Layout, pos: Pos2) {
        match self.drag {
            Some(Drag::Zoom(ZDrag::Pending)) => {
                let s = self.down_s;
                self.seek_to(s); // semplice clic = sposta il cursore
            }
            Some(Drag::Zoom(ZDrag::Select)) => self.snap_selection(),
            Some(Drag::Button(b)) => {
                let r = self.btn_rects(l).into_iter().find(|x| x.0 == b).map(|x| x.1).unwrap_or(Rect::NOTHING);
                if r.contains(pos) {
                    self.click(b);
                }
            }
            Some(Drag::ClipLed) => {
                if l.clip_led.contains(pos) {
                    self.clip = false;
                }
            }
            Some(Drag::Status) => {
                if l.status.contains(pos) {
                    if let Some(p) = &self.last_saved {
                        files::reveal(p);
                    }
                }
            }
            _ => {}
        }
        self.drag = None;
        self.ov_bar_hover = l.ov.contains(pos) && pos.y >= l.ov.bottom() - layout::OV_BAR;
        // doppio clic: reset della manopola, o guadagno della Bell a 0 dB
        if std::mem::take(&mut self.dbl_armed) && !(l.path_field.contains(pos) || l.name_field.contains(pos)) {
            if let Some(k) = self.knob_at(l, pos) {
                self.knob_set(k, kdef(k).def);
            } else if l.eq.contains(pos) && self.pick_band(l.eq, pos) == Some(Band::Bell) {
                self.set_band(|e| e.bell.gain = 0.0);
            }
        }
    }

    fn wheel(&mut self, l: &Layout, pos: Pos2, dx: f32, dy: f32, shift: bool) {
        if let Some(k) = self.knob_at(l, pos) {
            let d = kdef(k);
            let dir = if dy < 0.0 { 1.0 } else { -1.0 };
            if let Scale::Steps(s) = d.scale {
                let i = s.iter().position(|&x| x == self.kval(k)).unwrap_or(0) as i32 + dir as i32;
                if i >= 0 && (i as usize) < s.len() {
                    self.knob_set(k, s[i as usize]);
                }
            } else {
                let t = to_norm(&d, self.kval(k)) + dir * if shift { 0.005 } else { 0.025 };
                self.knob_set(k, from_norm(&d, t));
            }
        } else if l.zoom.contains(pos) {
            self.zoom_wheel(l.zoom, pos, dx, dy, shift);
        } else if l.ov.contains(pos) {
            if self.file.is_some() {
                let a = ((pos.x - l.ov.left()) / l.ov.width()) as f64 * self.len();
                self.zoom_at((dy as f64 * 0.0018).exp(), a);
            }
        } else if l.eq.contains(pos) {
            if let Some(b) = self.pick_band(l.eq, pos) {
                self.eq_wheel(b, dy < 0.0);
            }
        }
    }

    fn handle_keys(&mut self, ctx: &egui::Context) {
        let in_field = ctx.memory(|m| m.focused().is_some());
        let keys: Vec<(Key, egui::Modifiers)> = ctx.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match e {
                    Event::Key { key, pressed: true, modifiers, .. } => Some((*key, *modifiers)),
                    _ => None,
                })
                .collect()
        });
        for (key, m) in keys {
            if m.command || m.ctrl {
                match key {
                    Key::E => self.do_export(),
                    Key::O => self.open_dialog(),
                    _ => {}
                }
                continue; // Ctrl+V / Ctrl+C ecc. restano normali nei campi testo
            }
            if in_field {
                continue; // Escape lo gestisce il campo di testo (perde il focus)
            }
            match key {
                Key::Space => self.toggle_play(),
                Key::ArrowRight => self.jump(1),
                Key::ArrowLeft => self.jump(-1),
                Key::L => self.toggle_loop(),
                Key::Z => self.zoom_to_sel(),
                Key::Plus | Key::Equals => {
                    let c = self.center_sample();
                    self.zoom_at(0.5, c);
                }
                Key::Minus => {
                    let c = self.center_sample();
                    self.zoom_at(2.0, c);
                }
                Key::Home => {
                    let s = self.start;
                    self.seek_to(s);
                    self.ensure_visible(s, s + 1.0);
                }
                Key::End => {
                    let e = self.end;
                    self.seek_to(e);
                    self.ensure_visible(e - 1.0, e);
                }
                _ => {}
            }
        }
    }

    // =====================================================================
    //  Disegno della finestra
    // =====================================================================
    fn pressed(&self, b: BtnId, r: Rect, pos: Option<Pos2>) -> bool {
        let captured = self.drag == Some(Drag::Button(b)) && pos.map(|p| r.contains(p)).unwrap_or(false);
        captured || self.drag == Some(Drag::Button(b)) || self.flashes.iter().any(|f| f.0 == b)
    }

    /// disegna il frame. Gli elementi fissi sono sprite (ui/sprites.rs): disegnati una volta in una
    /// texture e poi riusati; testi, schermi e meter si disegnano a ogni frame.
    fn draw(&mut self, ui: &mut egui::Ui, p: &Painter, l: &Layout, band_resp: &[(Band, Vec<f64>)]) {
        let mut sp = std::mem::take(&mut self.sprites);
        self.mark(p, "inizio");
        self.draw_scene(ui, &mut sp, p, l, band_resp);
        // ------------------------- campi di testo -------------------------
        self.text_fields(ui, &mut sp, p, l);
        self.sprites = sp;

        self.mark(p, "testi");
        // ------------------------- tooltip -------------------------
        for (b, r) in self.btn_rects(l) {
            if let Some(t) = TOOLTIPS.iter().find(|x| x.0 == b).map(|x| x.1) {
                ui.interact(r, ui.scope_id().with(("tip", format!("{b:?}"))), egui::Sense::hover()).on_hover_text(t);
            }
        }
        ui.interact(l.clip_led, ui.scope_id().with("tip-clip"), egui::Sense::hover()).on_hover_text("Clip (clic per azzerare)");

        // ------------------------- trascinamento file -------------------------
        if ui.ctx().input(|i| !i.raw.hovered_files.is_empty()) {
            let fg = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("drop")));
            let full = ui.ctx().content_rect();
            fg.rect_filled(full, 0.0, rgba(4, 7, 12, 0.78));
            let f = font(UI_BOLD, 20.0);
            let tw = text_width(&fg, "RILASCIA IL FILE AUDIO", f.clone(), 4.8);
            let bx = Rect::from_center_size(full.center(), vec2(tw + 180.0, 20.0 + 92.0 + 4.0));
            glow(&fg, bx, 18.0, 30.0, rgba(62, 160, 255, 0.35));
            fill_rr(&fg, bx, 18.0, rgb(0x070b11));
            inset_shadow(&fg, bx, 18.0, 0.0, 30.0, rgba(62, 160, 255, 0.15));
            let pts = rr_path(bx, 18.0, 12);
            let mut closed = pts.clone();
            closed.push(pts[0]);
            dashed_path(&fg, &closed, 2.0, w::BLUE, 7.0, 5.0);
            text(&fg, bx.center(), Align2::CENTER_CENTER, "RILASCIA IL FILE AUDIO", f, BLUE_HI, 4.8);
        }
    }

    fn draw_scene(&mut self, ui: &mut egui::Ui, sp: &mut Sprites, p: &Painter, l: &Layout, band_resp: &[(Band, Vec<f64>)]) {
        let pos = ui.ctx().input(|i| i.pointer.latest_pos());
        let hover = |r: Rect| pos.map(|q| r.contains(q)).unwrap_or(false);

        w::chassis(p, ui.ctx().content_rect());
        self.mark(p, "chassis");

        // ------------------------- barra in alto -------------------------
        sp.fixed(p, "logo", l.logo, 6.0, w::logo);
        let bt = l.brand_text;
        text(p, bt, Align2::LEFT_TOP, "CHOP", font(UI_BOLD, 25.0), rgb(0xf2f3f7), 25.0 * 0.22);
        text(p, bt + vec2(0.0, 28.0), Align2::LEFT_TOP, "drum sample extractor", font(UI, 11.0), rgb(0x8d92a3), 11.0 * 0.06);
        let pr = self.pressed(BtnId::Open, l.btn_open, pos);
        let br = s_hw(sp, p, l.btn_open, 6.0, pr);
        s_icon(sp, p, br.center(), 18.0, Icon::Folder, w::icon_color(hover(l.btn_open), false), false);
        s_lcd_box(sp, p, l.file_lcd, 5.0, 0.07);
        {
            let r = l.file_lcd;
            let (name, info) = match &self.file {
                Some(f) => (collapse_ws(&f.name), collapse_ws(&f.info)),
                None => ("TRASCINA QUI UN FILE AUDIO (.wav .mp3 .flac)".to_string(), String::new()),
            };
            let f12 = font(MONO, 12.0);
            let info_w = if info.is_empty() { 0.0 } else { text_width(p, &info, f12.clone(), 0.0) };
            if !info.is_empty() {
                w::lcd_text(p, pos2(r.right() - 14.0, r.center().y), Align2::RIGHT_CENTER, &info, 12.0, rgb(0x7f8ca3), 0.0);
            }
            let max_w = r.width() - 28.0 - if info_w > 0.0 { info_w + 12.0 } else { 0.0 };
            let shown = ellipsize(p, &name, f12, 0.72, max_w);
            w::lcd_text(p, pos2(r.left() + 14.0, r.center().y), Align2::LEFT_CENTER, &shown, 12.0, rgb(0xf4f7ff), 0.72);
        }
        let sr = self.file.as_ref().map(|f| f.sr).unwrap_or(0);
        let ms = (self.end - self.start) / self.sr() * 1000.0;
        let len_s = if ms < 10000.0 {
            if ms < 100.0 {
                format!("{:.1} ms", ms)
            } else {
                format!("{} ms", ms.round() as i64)
            }
        } else {
            format!("{:.2} s", ms / 1000.0)
        };
        let ros = [
            ("POS", dsp::fmt_time(self.cursor.round(), sr)),
            ("START", dsp::fmt_time(self.start, sr)),
            ("END", dsp::fmt_time(self.end, sr)),
            ("LEN", len_s),
        ];
        for (i, (lab, val)) in ros.iter().enumerate() {
            text(p, l.ro_label[i].left_center(), Align2::LEFT_CENTER, lab, font(UI, 9.0), rgb(0x7f8496), 9.0 * 0.18);
            s_lcd_box(sp, p, l.ro_lcd[i], 5.0, 0.07);
            let col = if i == 3 { BLUE_HI } else { rgb(0xd5eaff) };
            w::lcd_text(p, pos2(l.ro_lcd[i].right() - 8.0, l.ro_lcd[i].center().y), Align2::RIGHT_CENTER, val, 13.0, col, 0.0);
        }

        self.mark(p, "barra");
        // ------------------------- schermi -------------------------
        let hot = Hot {
            zoom_hover: self.zhover,
            zoom_drag: match self.drag {
                Some(Drag::Zoom(ZDrag::Start)) => Some(ZoomHit::Start),
                Some(Drag::Zoom(ZDrag::End)) => Some(ZoomHit::End),
                Some(Drag::Zoom(ZDrag::Cursor)) => Some(ZoomHit::Cursor),
                _ => None,
            },
            ov_bar: self.ov_bar_hover,
            eq_hot: match self.drag {
                Some(Drag::Eq(b)) => Some(b),
                _ => self.eq_hover,
            },
        };
        s_bezel(sp, p, l.ov_bezel);
        let mut cache = std::mem::take(&mut self.ov_cache);
        screens::draw_overview(p, l.ov, &self.view(), &hot, &mut cache);
        self.ov_cache = cache;
        s_glass(sp, p, l.ov);
        w::screen_tag(p, l.ov_bezel.left_top() + vec2(13.0, 10.0), Align2::LEFT_TOP, "OVERVIEW");

        self.mark(p, "overview");
        s_bezel(sp, p, l.zoom_bezel);
        screens::draw_zoom(p, l.zoom, &self.view(), &hot);
        s_glass(sp, p, l.zoom);
        w::screen_tag(p, l.zoom_bezel.left_bottom() + vec2(13.0, -11.0), Align2::LEFT_BOTTOM, "SAMPLE");
        for (i, (b, lab)) in [(BtnId::ZoomSel, "SEL"), (BtnId::ZoomOut, "−"), (BtnId::ZoomIn, "+")].iter().enumerate() {
            let r = l.zoom_btns[i];
            let pressed = self.drag == Some(Drag::Button(*b)) && hover(r);
            sp.fixed(p, ("mini", pressed), r, 1.0, |p, r| w::mini_button_body(p, r, pressed));
            w::mini_button_label(p, r, lab, hover(r), pressed);
        }

        self.mark(p, "zoom");
        s_bezel(sp, p, l.eq_bezel);
        let spec = if self.file.is_some() { Some(&self.spec_disp[..]) } else { None };
        screens::draw_eq(p, l.eq, &self.view(), &hot, spec, band_resp, &self.freqs);
        s_glass(sp, p, l.eq);
        w::screen_tag(p, l.eq_bezel.right_top() + vec2(-14.0, 10.0), Align2::RIGHT_TOP, "SPECTRUM / EQ");

        self.mark(p, "eq");
        // ------------------------- pannello comandi -------------------------
        sp.nine(p, "deck", l.deck, 44.0, [58.0; 4], w::deck);
        // una sola vite, ruotata di un quarto di giro in ogni angolo (alto sx, alto dx, basso sx, basso dx)
        for (s, q) in l.screws.iter().zip([0u8, 1, 3, 2]) {
            sp.rotated(p, "screw", *s, 2.0, q, |p, r| w::screw(p, r, -35.0));
        }
        self.mark(p, "deck");
        let leds = [
            if self.playing { Led::On } else { Led::Off },
            if self.active_tr.is_empty() { Led::Off } else { Led::On },
            if self.cfg.fade_in > 0.0 || self.cfg.fade_out > 0.0 { Led::On } else { Led::Off },
            Led::On,
        ];
        for i in 0..4 {
            s_module(sp, p, l.modules[i], MODULE_TITLES[i], leds[i]);
        }
        // pulsanti dei moduli
        let cells = [
            (CellId::Play, BtnId::Play, "PLAY"),
            (CellId::Loop, BtnId::Loop, "LOOP"),
            (CellId::Prev, BtnId::Prev, "PREV"),
            (CellId::Next, BtnId::Next, "NEXT"),
            (CellId::AutoEnd, BtnId::AutoEnd, "AUTO END"),
        ];
        for (cid, bid, lab) in cells {
            let c = l.cells[cid as usize];
            let mi = match cid {
                CellId::Play | CellId::Loop => 0,
                _ => 1,
            };
            let cp = p.with_clip_rect(l.modules[mi]);
            let pressed = self.pressed(bid, c.btn, pos);
            let rad = if cid == CellId::AutoEnd { 5.0 } else { 7.0 };
            let r = s_hw(sp, &cp, c.btn, rad, pressed);
            let hv = hover(c.btn);
            match cid {
                CellId::Play => {
                    let ic = if self.playing { Icon::Pause } else { Icon::Play };
                    s_icon(sp, &cp, r.center(), 22.0, ic, w::icon_color(hv, self.playing), self.playing);
                }
                CellId::Loop => {
                    s_btn_led(sp, &cp, pos2(r.right() - 9.0, r.top() + 8.0), 6.0, self.cfg.looping);
                    s_icon(sp, &cp, r.center(), 22.0, Icon::Loop, w::icon_color(hv, self.cfg.looping), self.cfg.looping);
                }
                CellId::Prev => s_icon(sp, &cp, r.center(), 22.0, Icon::Prev, w::icon_color(hv, false), false),
                CellId::Next => s_icon(sp, &cp, r.center(), 22.0, Icon::Next, w::icon_color(hv, false), false),
                CellId::AutoEnd => s_btn_led(sp, &cp, r.center(), 8.0, self.cfg.auto_end),
            }
            let f = font(UI_BOLD, 10.0);
            if c.wrap {
                let mut y = c.label.top();
                for word in lab.split(' ') {
                    text(&cp, pos2(c.label.center().x, y + 7.0), Align2::CENTER_CENTER, word, f.clone(), INK, 1.4);
                    y += layout::LABEL_LINE;
                }
            } else {
                text(&cp, c.label.center(), Align2::CENTER_CENTER, lab, f, INK, 1.4);
            }
        }

        self.mark(p, "moduli");
        // export
        let lab_f = font(UI_BOLD, 10.0);
        let exp_led = if self.export_led_until.is_some() { Led::On } else { Led::Off };
        s_module(sp, p, l.export_mod, "EXPORT", exp_led);
        text(p, l.path_label.left_center(), Align2::LEFT_CENTER, "PATH", lab_f.clone(), INK, 1.4);
        text(p, l.name_label.left_center(), Align2::LEFT_CENTER, "EXPORT NAME", lab_f.clone(), INK, 1.4);
        let pr = self.pressed(BtnId::Folder, l.btn_folder, pos);
        let br = s_hw(sp, p, l.btn_folder, 6.0, pr);
        s_icon(sp, p, br.center(), 18.0, Icon::Folder, w::icon_color(hover(l.btn_folder), false), false);
        let pr = self.pressed(BtnId::Export, l.btn_export, pos);
        let br = s_hw(sp, p, l.btn_export, 7.0, pr);
        text(p, br.center() + vec2(3.0, 0.0), Align2::CENTER_CENTER, "EXPORT", font(UI_BOLD, 16.0), w::icon_color(hover(l.btn_export), false), 16.0 * 0.26);
        // stato
        s_lcd_box(sp, p, l.status, 5.0, 0.07);
        let sc = match self.status_kind {
            Kind::Normal => rgb(0x8fa2bb),
            Kind::Ok => rgb(0x8ff0b6),
            Kind::Warn => rgb(0xffc46b),
            Kind::Err => rgb(0xff8080),
        };
        let st = ellipsize(p, &collapse_ws(&self.status), font(MONO, 11.0), 0.0, l.status.width() - 20.0);
        w::lcd_text(p, pos2(l.status.left() + 10.0, l.status.center().y), Align2::LEFT_CENTER, &st, 11.0, sc, 0.0);
        // campi di testo senza fuoco (testo, LED e fuoco in `text_fields`)
        for f in [l.path_field, l.name_field] {
            sp.nine(p, "lcd-input", f, 2.0, [16.0; 4], w::lcd_input);
        }
        text(p, pos2(l.name_field.right() - 10.0, l.name_field.center().y + TEXT_DY), Align2::RIGHT_CENTER, ".wav", font(MONO, 13.0), rgb(0x56657a), 0.0);

        self.mark(p, "export");
        // moduli EQ
        let titles = ["HIGH PASS", "BELL", "LOW PASS"];
        for i in 0..3 {
            let m = l.eq_mods[i];
            let on = self.cfg.eq.band_on(dsp::BANDS[i]);
            s_module(sp, p, m, titles[i], if on { Led::On } else { Led::Off });
            w::eq_top(p, l.eq_tops[i]);
            let pressed = self.drag == Some(Drag::Button(BtnId::Band(i))) && hover(l.band_btns[i]);
            sp.fixed(p, ("band", i, on, pressed), l.band_btns[i], 20.0, |p, r| w::band_button(p, r, i, on, pressed));
        }
        self.mark(p, "moduli eq");
        // manopole: sfondo fisso (scala, ombra, anello) + cappuccio ridisegnato quando cambia il valore
        for k in KNOBS {
            let kb = l.knobs[k as usize];
            let d = kdef(k);
            let v = self.kval(k);
            let t = to_norm(&d, v) as f32;
            let ticks = match d.scale {
                Scale::Steps(s) => s.len(),
                _ => 11,
            };
            let steps = matches!(d.scale, Scale::Steps(_));
            let bip = d.bipolar;
            sp.fixed(p, ("knob-sfondo", ticks, steps), kb.knob, 4.0, |p, r| {
                for part in [w::KnobPart::Scale, w::KnobPart::Shadow] {
                    w::knob_part(p, part, r, t, ticks, bip, steps);
                }
            });
            sp.slot(p, ("knob-cappuccio", k as usize), (t.to_bits(), bip), kb.knob, 4.0, 0, |p, r| {
                for part in [w::KnobPart::Arc, w::KnobPart::Knurl, w::KnobPart::Face, w::KnobPart::Pointer, w::KnobPart::Gloss] {
                    w::knob_part(p, part, r, t, ticks, bip, steps);
                }
            });
            let active = self.drag == Some(Drag::Knob(k)) || (self.drag.is_none() && self.knob_hover == Some(k));
            let val = if active { Some(kfmt(k, v)) } else { None };
            w::knob_label(p, kb.label, d.label, val.as_deref());
        }

        self.mark(p, "manopole");
        // meter
        sp.fixed(p, "meter-strip", l.meter_strip, 2.0, w::meter_strip);
        let clip = self.clip;
        sp.fixed(p, ("clip", clip), l.clip_led, 18.0, |p, r| w::clip_led(p, r, clip));
        screens::draw_meter(p, l.meter, &self.meter);
        text(p, l.meter_label.center(), Align2::CENTER_CENTER, "OUT", lab_f, rgb(0x9a9eae), 1.2);

        self.mark(p, "meter");
        // suggerimenti tasti
        self.draw_keys_hint(p, l.keys_hint);
        self.mark(p, "tasti");
    }

    fn draw_keys_hint(&self, p: &Painter, r: Rect) {
        let parts: [(&str, bool); 19] = [
            ("SPACE", true),
            (" play/pause · ", false),
            ("← →", true),
            (" transients · ", false),
            ("L", true),
            (" loop · ", false),
            ("Z", true),
            (" zoom to selection · ", false),
            ("+ −", true),
            (" / wheel zoom · ", false),
            ("Shift+wheel", true),
            (" scroll · ", false),
            ("HOME", true),
            (" cursor to START · ", false),
            ("Ctrl+E", true),
            (" export · ", false),
            ("double-click", true),
            (" a knob = reset", false),
            ("", false),
        ];
        let mut job = egui::text::LayoutJob::default();
        for (s, b) in parts {
            if s.is_empty() {
                continue;
            }
            job.append(
                s,
                0.0,
                egui::TextFormat {
                    font_id: font(if b { UI_BOLD } else { UI }, 10.0),
                    color: if b { rgb(0x1f2230) } else { rgb(0x3b3e4c) },
                    extra_letter_spacing: 0.3,
                    ..Default::default()
                },
            );
        }
        let g = p.layout_job(job);
        let pos = r.center() - g.size() / 2.0;
        p.galley(pos, g, Color32::WHITE);
    }

    fn text_fields(&mut self, ui: &mut egui::Ui, sp: &mut Sprites, p: &Painter, l: &Layout) {
        let path_id = egui::Id::unique("in-path");
        let name_id = egui::Id::unique("in-name");
        let focused = ui.ctx().memory(|m| m.focused());
        // PATH (il campo senza fuoco e' gia' disegnato in `draw_scene`)
        if focused == Some(path_id) {
            sp.nine(p, "lcd-fuoco", l.path_field, 13.0, [20.0; 4], w::lcd_input_focus);
        }
        let led_r = Rect::from_min_size(pos2(l.path_field.right() - 10.0 - 7.0, l.path_field.center().y - 3.5), vec2(7.0, 7.0));
        let st = match self.dir_status {
            DirStatus::Exists => Led::On,
            DirStatus::Missing => Led::Warn,
            DirStatus::Invalid => Led::Err,
        };
        s_led(sp, p, led_r, st);
        let tip = match self.dir_status {
            DirStatus::Exists => "La cartella esiste",
            DirStatus::Missing => "La cartella non esiste: verrà creata al primo export",
            DirStatus::Invalid => "Percorso non valido",
        };
        ui.interact(led_r.expand(3.0), ui.scope_id().with("tip-led"), egui::Sense::hover()).on_hover_text(tip);
        let inner = Rect::from_min_max(pos2(l.path_field.left() + 10.0, l.path_field.top()), pos2(led_r.left() - 8.0, l.path_field.bottom()));
        let changed = self.text_edit(ui, inner, path_id, true);
        if changed {
            self.save();
            self.dir_check_at = Some(Instant::now() + Duration::from_millis(250));
        }
        // EXPORT NAME
        let f13 = font(MONO, 13.0);
        let ext_w = text_width(p, ".wav", f13.clone(), 0.0);
        if focused == Some(name_id) {
            sp.nine(p, "lcd-fuoco", l.name_field, 13.0, [20.0; 4], w::lcd_input_focus);
            text(p, pos2(l.name_field.right() - 10.0, l.name_field.center().y + TEXT_DY), Align2::RIGHT_CENTER, ".wav", f13, rgb(0x56657a), 0.0);
        }
        let inner = Rect::from_min_max(pos2(l.name_field.left() + 10.0, l.name_field.top()), pos2(l.name_field.right() - 10.0 - ext_w - 8.0, l.name_field.bottom()));
        if self.text_edit(ui, inner, name_id, false) {
            self.save();
        }
    }

    /// campo di testo "LCD"; restituisce true se il testo e' cambiato
    fn text_edit(&mut self, ui: &mut egui::Ui, rect: Rect, id: egui::Id, is_path: bool) -> bool {
        let mut enter = false;
        let mut changed = false;
        // il testo e' centrato su tutta l'altezza del campo (come ".wav"), spostato di TEXT_DY
        let rect = rect.translate(vec2(0.0, TEXT_DY));
        ui.scope_builder(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
            // posto riservato sotto il testo per il bagliore (text-shadow: 0 0 6px rgba(120,190,255,.4))
            let gp = ui.painter().with_clip_rect(rect);
            let slot = gp.add(egui::Shape::Noop);
            let buf = if is_path { &mut self.cfg.dir } else { &mut self.cfg.name };
            let te = egui::TextEdit::singleline(buf)
                .id(id)
                .frame(egui::Frame::NONE)
                .font(font(MONO, 13.0))
                .text_color(rgb(0xd9efff))
                .margin(egui::Margin::ZERO)
                .min_size(rect.size())
                .align(Align2::LEFT_CENTER)
                .desired_width(rect.width());
            let out = te.show(ui);
            gp.set(slot, egui::Shape::Vec(text_glow_shapes(out.galley_pos, &out.galley, rgba(120, 190, 255, 0.4), 6.0)));
            let r = out.response;
            changed = r.changed();
            if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                enter = true;
            }
        });
        if enter && !is_path {
            self.do_export();
        }
        changed
    }
}

// ------------------------- elementi disegnati come sprite -------------------------
/// pulsante 3D; restituisce il rettangolo del tasto (spostato se premuto)
fn s_hw(sp: &mut Sprites, p: &Painter, r: Rect, rad: f32, pressed: bool) -> Rect {
    sp.fixed(p, ("hw", rad.to_bits(), pressed), r, 18.0, |p, r| {
        w::hw_button(p, r, rad, pressed);
    });
    w::hw_button_rect(r, pressed)
}

fn s_icon(sp: &mut Sprites, p: &Painter, c: Pos2, size: f32, ic: Icon, col: Color32, glow: bool) {
    let r = Rect::from_center_size(c, vec2(size, size));
    sp.fixed(p, ("icona", ic, size.to_bits(), col, glow), r, 6.0, |p, r| w::icon(p, r.center(), size, ic, col, glow));
}

fn s_btn_led(sp: &mut Sprites, p: &Painter, c: Pos2, d: f32, on: bool) {
    let r = Rect::from_center_size(c, vec2(d, d));
    sp.fixed(p, ("btn-led", d.to_bits(), on), r, 16.0, |p, r| w::btn_led(p, r.center(), d, on));
}

fn s_led(sp: &mut Sprites, p: &Painter, r: Rect, st: Led) {
    sp.fixed(p, ("led", st), r, 14.0, |p, r| w::led(p, r, 2.0, st));
}

fn s_lcd_box(sp: &mut Sprites, p: &Painter, r: Rect, rad: f32, hl: f32) {
    sp.nine(p, ("lcd", rad.to_bits(), hl.to_bits()), r, 2.0, [rad + 9.0; 4], |p, r| w::lcd_box(p, r, rad, hl));
}

fn s_bezel(sp: &mut Sprites, p: &Painter, r: Rect) {
    sp.nine(p, "cornice", r, 3.0, [18.0; 4], w::bezel);
}

/// vetro: riflesso diagonale disegnato direttamente (non si puo' allungare), ombre interne come sprite
fn s_glass(sp: &mut Sprites, p: &Painter, r: Rect) {
    w::glass_reflex(p, r);
    sp.nine(p, "vetro", r, 1.0, [54.0; 4], w::glass);
}

/// modulo: corpo e testata (con il "grip", che sta nell'angolo in alto a destra) come sprite, poi titolo e LED
fn s_module(sp: &mut Sprites, p: &Painter, r: Rect, title: &str, led: Led) {
    sp.nine(p, "modulo", r, 20.0, [30.0, 30.0, 32.0, 30.0], |p, r| {
        w::module_frame(p, r);
        w::module_head(p, r);
    });
    w::module_title(p, r, title);
    s_led(sp, p, w::module_led_rect(r), led);
}
