// =====================================================================
//  Motore audio
//  Player -> HP x N -> BELL -> LP x N -> VOLUME -> (ricampionamento) -> uscita
//                                             \-> analizzatori (spettro, meter)
//  Porting di engine.js della vecchia versione web (AudioWorklet + nodi Web Audio) su cpal.
// =====================================================================
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SizedSample};

use crate::dsp::{self, BiquadState, Coefs, EqParams, FilterKind};

pub type Chans = Arc<Vec<Vec<f32>>>;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sel {
    pub looping: bool,
    pub stop: bool,
    pub s: usize,
    pub e: usize,
    pub fi: usize,
    pub fo: usize,
}

enum Cmd {
    Load { chans: Chans, sr: u32, resampler: Option<Box<Resampler>> },
    Play(Option<usize>),
    Pause,
    Seek(usize),
    Sel(Sel),
    Eq(EqParams),
    Volume(f64),
}

#[derive(Clone, Copy, Default)]
struct Report {
    pos: f64,
    t: f64,
    playing: bool,
    seq: u64,
}

// ---------- prese per gli analizzatori: anelli di campioni (dopo il volume) ----------
const TAP_LEN: usize = 8192;
pub struct Taps {
    l: Vec<AtomicU32>,
    r: Vec<AtomicU32>,
    w: AtomicUsize,
}
impl Taps {
    fn new() -> Self {
        Taps {
            l: (0..TAP_LEN).map(|_| AtomicU32::new(0)).collect(),
            r: (0..TAP_LEN).map(|_| AtomicU32::new(0)).collect(),
            w: AtomicUsize::new(0),
        }
    }
    #[inline]
    fn push(&self, l: f32, r: f32) {
        let w = self.w.load(Ordering::Relaxed);
        let i = w % TAP_LEN;
        self.l[i].store(l.to_bits(), Ordering::Relaxed);
        self.r[i].store(r.to_bits(), Ordering::Relaxed);
        self.w.store(w.wrapping_add(1), Ordering::Release);
    }
    /// ultimi `n` campioni dei due canali
    pub fn read(&self, n: usize, l: &mut Vec<f32>, r: &mut Vec<f32>) {
        let n = n.min(TAP_LEN);
        let w = self.w.load(Ordering::Acquire);
        l.clear();
        r.clear();
        for k in 0..n {
            let i = (w + TAP_LEN * 2 - n + k) % TAP_LEN;
            l.push(f32::from_bits(self.l[i].load(Ordering::Relaxed)));
            r.push(f32::from_bits(self.r[i].load(Ordering::Relaxed)));
        }
    }
}

// ---------- ricampionatore (sinc a finestra) dalla frequenza del file a quella della scheda ----------
const HALF: usize = 16;
const TAPS: usize = HALF * 2;
const PHASES: usize = 256;
pub struct Resampler {
    step: f64,
    frac: f64,
    hist: [[f32; 2]; TAPS],
    table: Vec<f32>,
}
impl Resampler {
    pub fn new(in_sr: u32, out_sr: u32) -> Option<Box<Resampler>> {
        if in_sr == out_sr {
            return None;
        }
        let step = in_sr as f64 / out_sr as f64;
        let fc = (1.0 / step).min(1.0) * 0.94;
        let mut table = vec![0f32; (PHASES + 1) * TAPS];
        for p in 0..=PHASES {
            let frac = p as f64 / PHASES as f64;
            let mut sum = 0.0;
            let row = &mut table[p * TAPS..(p + 1) * TAPS];
            for (j, v) in row.iter_mut().enumerate() {
                let x = j as f64 - (HALF as f64 - 1.0) - frac;
                let s = if x.abs() < 1e-9 { 1.0 } else { (std::f64::consts::PI * fc * x).sin() / (std::f64::consts::PI * fc * x) };
                let t = (x / HALF as f64).clamp(-1.0, 1.0);
                let win = 0.42 + 0.5 * (std::f64::consts::PI * t).cos() + 0.08 * (2.0 * std::f64::consts::PI * t).cos();
                *v = (fc * s * win) as f32;
                sum += *v as f64;
            }
            for v in row.iter_mut() {
                *v = (*v as f64 / sum) as f32;
            }
        }
        Some(Box::new(Resampler { step, frac: 0.0, hist: [[0.0; 2]; TAPS], table }))
    }
    #[inline]
    fn next(&mut self, src: &mut impl FnMut() -> [f32; 2]) -> [f32; 2] {
        let pf = self.frac * PHASES as f64;
        let p = (pf as usize).min(PHASES - 1);
        let w = (pf - p as f64) as f32;
        let (r0, r1) = (&self.table[p * TAPS..(p + 1) * TAPS], &self.table[(p + 1) * TAPS..(p + 2) * TAPS]);
        let (mut l, mut r) = (0f32, 0f32);
        for j in 0..TAPS {
            let k = r0[j] + (r1[j] - r0[j]) * w;
            l += self.hist[j][0] * k;
            r += self.hist[j][1] * k;
        }
        self.frac += self.step;
        while self.frac >= 1.0 {
            self.frac -= 1.0;
            self.hist.copy_within(1.., 0);
            self.hist[TAPS - 1] = src();
        }
        [l, r]
    }
}

// ---------- tutto quello che gira nel thread audio ----------
struct Render {
    // player (come il ChopPlayer dell'AudioWorklet)
    chans: Option<Chans>,
    len: usize,
    pos: usize,
    playing: bool,
    sel: Sel,
    was_in: bool,
    stop_ramp: u32,
    ended: bool,
    // EQ
    sr: f64,
    eq: EqParams,
    cur: [f64; 4], // hp freq, lp freq, bell freq, bell gain (valori "in transizione")
    hp: [(Coefs, BiquadState); 4],
    lp: [(Coefs, BiquadState); 4],
    bell: (Coefs, BiquadState),
    n_hp: usize,
    n_lp: usize,
    bell_on: bool,
    smooth_cnt: u32,
    // volume
    vol_target: f64,
    vol: f64,
    // uscita
    resampler: Option<Box<Resampler>>,
    taps: Arc<Taps>,
    // comunicazione
    rx: Receiver<(u64, Cmd)>,
    trash: Sender<Chans>,
    report: Arc<Mutex<Report>>,
    ended_flag: Arc<AtomicBool>,
    seq: u64,
    t0: Instant,
    repaint: Option<egui::Context>,
}

impl Render {
    fn in_sel(&self, p: usize) -> bool {
        p >= self.sel.s && p < self.sel.e
    }

    fn handle(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::Load { chans, sr, resampler } => {
                self.len = chans[0].len();
                if let Some(old) = self.chans.replace(chans) {
                    let _ = self.trash.send(old); // la memoria si libera nel thread dell'interfaccia
                }
                self.pos = 0;
                self.playing = false;
                if self.sr != sr as f64 {
                    self.sr = sr as f64;
                    self.snap_eq();
                }
                self.resampler = resampler;
            }
            Cmd::Play(p) => {
                if let Some(p) = p {
                    self.pos = p;
                }
                self.playing = true;
                self.stop_ramp = 0;
                self.was_in = self.in_sel(self.pos);
            }
            Cmd::Pause => {
                if self.playing {
                    self.stop_ramp = 256;
                }
            }
            Cmd::Seek(p) => {
                self.pos = p.min(self.len.saturating_sub(1));
                self.was_in = self.in_sel(self.pos);
            }
            Cmd::Sel(s) => {
                self.sel = s;
                self.was_in = self.in_sel(self.pos);
            }
            Cmd::Eq(eq) => {
                self.eq = eq;
                self.rebuild_chain();
                if !self.playing {
                    self.snap_eq(); // a riproduzione ferma i valori si impostano subito
                }
            }
            Cmd::Volume(v) => {
                self.vol_target = v;
                if !self.playing {
                    self.vol = v;
                }
            }
        }
    }

    fn rebuild_chain(&mut self) {
        let eq = &self.eq;
        self.n_hp = if eq.band_live(dsp::Band::Hp) { dsp::butter_qs(eq.hp.slope).len() } else { 0 };
        self.n_lp = if eq.band_live(dsp::Band::Lp) { dsp::butter_qs(eq.lp.slope).len() } else { 0 };
        self.bell_on = eq.bell.on;
        self.update_coefs();
    }

    fn snap_eq(&mut self) {
        self.cur = [self.eq.hp.freq, self.eq.lp.freq, self.eq.bell.freq, self.eq.bell.gain];
        self.update_coefs();
    }

    fn update_coefs(&mut self) {
        let sr = self.sr;
        let hq = dsp::butter_qs(self.eq.hp.slope);
        let lq = dsp::butter_qs(self.eq.lp.slope);
        for i in 0..4 {
            self.hp[i].0 = Coefs::new(FilterKind::Highpass, self.cur[0], *hq.get(i).unwrap_or(&std::f64::consts::FRAC_1_SQRT_2), 0.0, sr);
            self.lp[i].0 = Coefs::new(FilterKind::Lowpass, self.cur[1], *lq.get(i).unwrap_or(&std::f64::consts::FRAC_1_SQRT_2), 0.0, sr);
        }
        self.bell.0 = Coefs::new(FilterKind::Peaking, self.cur[2], self.eq.bell.q, self.cur[3], sr);
    }

    /// setTargetAtTime(v, t, 0.01): i parametri raggiungono il valore con costante di tempo 10 ms
    fn smooth_eq(&mut self) {
        let target = [self.eq.hp.freq, self.eq.lp.freq, self.eq.bell.freq, self.eq.bell.gain];
        if target == self.cur {
            return;
        }
        let k = 1.0 - (-16.0 / (0.01 * self.sr)).exp();
        for i in 0..4 {
            let d = target[i] - self.cur[i];
            self.cur[i] = if d.abs() < 1e-4 { target[i] } else { self.cur[i] + d * k };
        }
        self.update_coefs();
    }

    /// un campione del player (logica identica al ChopPlayer)
    #[inline]
    fn player_frame(&mut self) -> [f32; 2] {
        let Some(ch) = self.chans.as_ref() else { return [0.0; 2] };
        if !self.playing {
            return [0.0; 2];
        }
        let l = &ch[0];
        let r = if ch.len() > 1 { &ch[1] } else { &ch[0] };
        let sel = self.sel;
        let loop_ok = sel.looping && sel.e > sel.s + 16;
        let stop_ok = !loop_ok && sel.stop && sel.e > sel.s + 16;
        let shaped = loop_ok || stop_ok;
        let mut p = self.pos;
        if loop_ok && self.was_in && p >= sel.e {
            p = sel.s;
        }
        if stop_ok && self.was_in && p >= sel.e {
            self.playing = false;
            self.ended = true;
            self.pos = sel.e;
            return [0.0; 2];
        }
        if p >= self.len {
            if loop_ok && sel.s < self.len {
                p = sel.s;
            } else {
                self.playing = false;
                self.ended = true;
                self.pos = self.len.saturating_sub(1);
                return [0.0; 2];
            }
        }
        let inside = p >= sel.s && p < sel.e;
        self.was_in = inside;
        let mut g = 1f64;
        if shaped && inside {
            let a = (p - sel.s) as f64;
            let b = (sel.e - p) as f64;
            if sel.fi > 0 && a < sel.fi as f64 {
                g *= (a / sel.fi as f64 * 1.5707963).sin();
            }
            if sel.fo > 0 && b < sel.fo as f64 {
                g *= (b / sel.fo as f64 * 1.5707963).sin();
            }
        }
        if self.stop_ramp > 0 {
            g *= self.stop_ramp as f64 / 256.0;
            self.stop_ramp -= 1;
            if self.stop_ramp == 0 {
                self.playing = false;
            }
        }
        let out = [(l[p] as f64 * g) as f32, (r[p] as f64 * g) as f32];
        self.pos = p + 1;
        out
    }

    /// un campione completo: player -> EQ -> volume -> prese analizzatori
    #[inline]
    fn engine_frame(&mut self) -> [f32; 2] {
        self.smooth_cnt += 1;
        if self.smooth_cnt >= 16 {
            self.smooth_cnt = 0;
            self.smooth_eq();
        }
        let fr = self.player_frame();
        let mut out = [0f32; 2];
        for (c, o) in out.iter_mut().enumerate() {
            let mut x = fr[c] as f64;
            for i in 0..self.n_hp {
                let (co, st) = &mut self.hp[i];
                x = st.process(co, c, x);
            }
            if self.bell_on {
                let (co, st) = &mut self.bell;
                x = st.process(co, c, x);
            }
            for i in 0..self.n_lp {
                let (co, st) = &mut self.lp[i];
                x = st.process(co, c, x);
            }
            *o = x as f32;
        }
        // volume con setTargetAtTime(v, t, 0.015)
        if self.vol != self.vol_target {
            let k = 1.0 - (-1.0 / (0.015 * self.sr)).exp();
            let d = self.vol_target - self.vol;
            self.vol = if d.abs() < 1e-6 { self.vol_target } else { self.vol + d * k };
        }
        let g = self.vol as f32;
        out[0] *= g;
        out[1] *= g;
        self.taps.push(out[0], out[1]);
        out
    }

    fn process<T: SizedSample + FromSample<f32>>(&mut self, data: &mut [T], channels: usize) {
        while let Ok((seq, cmd)) = self.rx.try_recv() {
            self.seq = seq;
            self.handle(cmd);
        }
        let frames = data.len() / channels.max(1);
        let mut res = self.resampler.take();
        for f in 0..frames {
            let fr = match res.as_mut() {
                Some(r) => r.next(&mut || self.engine_frame()),
                None => self.engine_frame(),
            };
            let base = f * channels;
            for c in 0..channels {
                let v = if c < 2 { fr[c] } else { 0.0 };
                data[base + c] = T::from_sample(v);
            }
        }
        self.resampler = res;
        if let Ok(mut r) = self.report.try_lock() {
            *r = Report { pos: self.pos as f64, t: self.t0.elapsed().as_secs_f64(), playing: self.playing, seq: self.seq };
        }
        if self.ended {
            self.ended = false;
            self.ended_flag.store(true, Ordering::Release);
            if let Some(c) = &self.repaint {
                c.request_repaint();
            }
        }
    }
}

// ---------- motore (lato interfaccia) ----------
pub struct Engine {
    stream: Option<cpal::Stream>,
    stream_ok: Arc<AtomicBool>,
    running: bool,
    out_sr: u32,
    tx: Option<Sender<(u64, Cmd)>>,
    trash_rx: Option<Receiver<Chans>>,
    report: Arc<Mutex<Report>>,
    ended_flag: Arc<AtomicBool>,
    pub taps: Arc<Taps>,
    t0: Instant,
    seq: u64,
    local: Report, // stato "ottimistico" dopo un comando, finche' il thread audio non risponde
    sr: u32,
    len: usize,
    sel: Sel,
    vol: f64,
    eq: EqParams,
    chans: Option<Chans>,
    idle_since: Option<Instant>,
    repaint: egui::Context,
    pub error: Option<String>,
}

impl Engine {
    pub fn new(repaint: egui::Context) -> Engine {
        let mut e = Engine {
            stream: None,
            stream_ok: Arc::new(AtomicBool::new(false)),
            running: false,
            out_sr: 48000,
            tx: None,
            trash_rx: None,
            report: Arc::new(Mutex::new(Report::default())),
            ended_flag: Arc::new(AtomicBool::new(false)),
            taps: Arc::new(Taps::new()),
            t0: Instant::now(),
            seq: 0,
            local: Report::default(),
            sr: 48000,
            len: 0,
            sel: Sel::default(),
            vol: 1.0,
            eq: EqParams::default(),
            chans: None,
            idle_since: None,
            repaint,
            error: None,
        };
        e.open_stream();
        e
    }

    /// apre (o riapre) l'uscita audio e rimanda al thread audio lo stato corrente
    fn open_stream(&mut self) {
        self.stream = None;
        self.tx = None;
        self.running = false;
        let host = cpal::default_host();
        let Some(device) = host.default_output_device() else {
            self.error = Some("nessuna uscita audio disponibile".into());
            return;
        };
        let supported = match device.default_output_config() {
            Ok(c) => c,
            Err(e) => {
                self.error = Some(format!("uscita audio non disponibile: {e}"));
                return;
            }
        };
        let fmt = supported.sample_format();
        let config: cpal::StreamConfig = supported.config();
        self.out_sr = config.sample_rate;
        let channels = config.channels as usize;

        let (tx, rx) = channel();
        let (trash_tx, trash_rx) = channel();
        let mut render = Render {
            chans: None,
            len: 0,
            pos: 0,
            playing: false,
            sel: Sel::default(),
            was_in: false,
            stop_ramp: 0,
            ended: false,
            sr: self.sr as f64,
            eq: self.eq,
            cur: [0.0; 4],
            hp: [(Coefs::IDENTITY, BiquadState::default()); 4],
            lp: [(Coefs::IDENTITY, BiquadState::default()); 4],
            bell: (Coefs::IDENTITY, BiquadState::default()),
            n_hp: 0,
            n_lp: 0,
            bell_on: false,
            smooth_cnt: 0,
            vol_target: self.vol,
            vol: self.vol,
            resampler: Resampler::new(self.sr, self.out_sr),
            taps: self.taps.clone(),
            rx,
            trash: trash_tx,
            report: self.report.clone(),
            ended_flag: self.ended_flag.clone(),
            seq: self.seq,
            t0: self.t0,
            repaint: Some(self.repaint.clone()),
        };
        render.rebuild_chain();
        render.snap_eq();
        if let Some(ch) = &self.chans {
            render.chans = Some(ch.clone());
            render.len = ch[0].len();
        }
        render.sel = self.sel;
        let ok = self.stream_ok.clone();
        let err_ok = self.stream_ok.clone();
        let err_fn = move |e: cpal::Error| {
            eprintln!("errore audio: {e}");
            err_ok.store(false, Ordering::Release);
        };
        macro_rules! build {
            ($t:ty) => {
                device.build_output_stream::<$t, _, _>(
                    config.clone(),
                    move |data: &mut [$t], _: &cpal::OutputCallbackInfo| render.process(data, channels),
                    err_fn,
                    None,
                )
            };
        }
        let stream = match fmt {
            cpal::SampleFormat::F32 => build!(f32),
            cpal::SampleFormat::I16 => build!(i16),
            cpal::SampleFormat::U16 => build!(u16),
            cpal::SampleFormat::I32 => build!(i32),
            cpal::SampleFormat::F64 => build!(f64),
            other => {
                self.error = Some(format!("formato audio non supportato: {other:?}"));
                return;
            }
        };
        match stream {
            Ok(s) => {
                // parte in pausa: da fermo il motore audio non consuma CPU
                let _ = s.pause();
                ok.store(true, Ordering::Release);
                self.stream = Some(s);
                self.tx = Some(tx);
                self.trash_rx = Some(trash_rx);
                self.error = None;
            }
            Err(e) => self.error = Some(format!("impossibile aprire l'uscita audio: {e}")),
        }
    }

    fn send(&mut self, cmd: Cmd) {
        self.seq += 1;
        if let Some(tx) = &self.tx {
            if tx.send((self.seq, cmd)).is_err() {
                self.stream_ok.store(false, Ordering::Release);
            }
        }
    }

    fn now(&self) -> f64 {
        self.t0.elapsed().as_secs_f64()
    }

    fn ensure_running(&mut self) {
        if self.stream.is_none() || !self.stream_ok.load(Ordering::Acquire) {
            self.open_stream();
        }
        if let Some(s) = &self.stream {
            if !self.running && s.play().is_ok() {
                self.running = true;
            }
        }
        self.idle_since = None;
    }

    pub fn load(&mut self, chans: Chans, sr: u32) {
        self.len = chans[0].len();
        self.sr = sr;
        self.chans = Some(chans.clone());
        let resampler = Resampler::new(sr, self.out_sr);
        self.send(Cmd::Load { chans, sr, resampler });
        // (se l'audio e' sospeso i comandi restano in coda e arrivano al prossimo play)
        self.local = Report { pos: 0.0, t: self.now(), playing: false, seq: self.seq };
    }

    pub fn play(&mut self, pos: usize) {
        self.ensure_running();
        self.send(Cmd::Play(Some(pos)));
        self.local = Report { pos: pos as f64, t: self.now(), playing: true, seq: self.seq };
    }

    pub fn pause(&mut self) {
        let p = self.position();
        self.send(Cmd::Pause);
        self.local = Report { pos: p, t: self.now(), playing: false, seq: self.seq };
        self.idle_since = Some(Instant::now());
    }

    pub fn seek(&mut self, pos: usize) {
        let playing = self.playing();
        self.send(Cmd::Seek(pos));
        self.local = Report { pos: pos as f64, t: self.now(), playing, seq: self.seq };
    }

    pub fn set_selection(&mut self, looping: bool, s: f64, e: f64, fi: f64, fo: f64, stop: bool) {
        let sel = Sel {
            looping,
            stop,
            s: s.round().max(0.0) as usize,
            e: e.round().max(0.0) as usize,
            fi: fi.round().max(0.0) as usize,
            fo: fo.round().max(0.0) as usize,
        };
        if sel == self.sel {
            return;
        }
        self.sel = sel;
        self.send(Cmd::Sel(sel));
    }

    pub fn set_volume_db(&mut self, db: f64) {
        self.vol = dsp::db_to_gain(db);
        self.send(Cmd::Volume(self.vol));
    }

    pub fn set_eq(&mut self, eq: &EqParams) {
        if *eq == self.eq {
            return;
        }
        self.eq = *eq;
        self.send(Cmd::Eq(*eq));
    }

    fn current_report(&self) -> Report {
        let r = self.report.lock().map(|r| *r).unwrap_or_default();
        if r.seq >= self.local.seq {
            r
        } else {
            self.local
        }
    }

    pub fn playing(&self) -> bool {
        self.current_report().playing
    }

    /// posizione stimata (interpolata tra un aggiornamento e l'altro del thread audio)
    pub fn position(&self) -> f64 {
        let r = self.current_report();
        if !r.playing {
            return r.pos;
        }
        let mut p = r.pos + (self.now() - r.t).max(0.0) * self.sr as f64;
        let s = self.sel;
        let rp = r.pos as usize;
        if s.looping && s.e > s.s + 16 && rp >= s.s && rp < s.e && p >= s.e as f64 {
            p = s.s as f64 + ((p - s.s as f64) % (s.e - s.s) as f64);
        } else if s.stop && rp >= s.s && rp < s.e && p >= s.e as f64 {
            p = s.e as f64;
        }
        if self.len > 0 {
            p = p.min((self.len - 1) as f64);
        }
        p
    }

    /// la riproduzione e' finita da sola (fine file o AUTO END)?
    pub fn take_ended(&mut self) -> bool {
        let e = self.ended_flag.swap(false, Ordering::AcqRel);
        if e {
            self.idle_since = Some(Instant::now());
        }
        e
    }

    /// da chiamare a ogni frame: libera la memoria dei file vecchi e sospende l'audio da fermo.
    /// Restituisce dopo quanto richiamarla (se serve).
    pub fn tick(&mut self) -> Option<Duration> {
        if let Some(rx) = &self.trash_rx {
            while rx.try_recv().is_ok() {}
        }
        if !self.stream_ok.load(Ordering::Acquire) && self.stream.is_some() {
            // uscita audio persa (es. cuffie scollegate): si riapre al prossimo play
            self.stream = None;
            self.running = false;
        }
        if self.running && !self.playing() {
            let since = *self.idle_since.get_or_insert_with(Instant::now);
            let wait = Duration::from_millis(500);
            let el = since.elapsed();
            if el >= wait {
                if let Some(s) = &self.stream {
                    let _ = s.pause();
                }
                self.running = false;
                self.idle_since = None;
                return None;
            }
            return Some(wait - el);
        }
        None
    }
}

// ---------- Export offline: selezione + EQ + volume + fade ----------
pub struct Rendered {
    pub chans: Vec<Vec<f32>>,
    pub sr: u32,
    pub peak: f32,
}

#[allow(clippy::too_many_arguments)]
pub fn render_selection(chans: &[Vec<f32>], sr: u32, s: usize, e: usize, fade_in_ms: f64, fade_out_ms: f64, eq: &EqParams, vol_db: f64) -> Rendered {
    let pre = s.min((sr as f64 * 0.5).round() as usize); // pre-roll per "scaldare" i filtri come in ascolto
    let from = s - pre;
    let out_len = e - s;
    let chain = eq.chain(sr as f64);
    let gain = dsp::db_to_gain(vol_db);
    let fi = (fade_in_ms * sr as f64 / 1000.0).round() as usize;
    let fo = (fade_out_ms * sr as f64 / 1000.0).round() as usize;
    let mut peak = 0f32;
    let mut out = Vec::with_capacity(chans.len());
    for ch in chans {
        let mut states = vec![BiquadState::default(); chain.len()];
        let mut d = Vec::with_capacity(out_len);
        for (k, &x) in ch[from..e].iter().enumerate() {
            let mut y = x as f64;
            for (c, st) in chain.iter().zip(states.iter_mut()) {
                y = st.process(c, 0, y);
            }
            let y = (y * gain) as f32;
            if k >= pre {
                d.push(y);
            }
        }
        for (i, v) in d.iter_mut().enumerate() {
            let mut gg = 1f64;
            if fi > 0 && i < fi {
                gg *= dsp::fade_gain(i as f64 / fi as f64);
            }
            if fo > 0 && out_len - i <= fo {
                gg *= dsp::fade_gain((out_len - i - 1) as f64 / fo as f64);
            }
            *v = (*v as f64 * gg) as f32;
            peak = peak.max(v.abs());
        }
        out.push(d);
    }
    Rendered { chans: out, sr, peak }
}
