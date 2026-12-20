// =====================================================================
//  DSP: funzioni di calcolo (niente interfaccia qui)
//  Porting di dsp.js della vecchia versione web + i filtri biquad con le stesse formule
//  dei BiquadFilterNode di Chromium (cosi' l'EQ suona come prima).
// =====================================================================
use std::f64::consts::PI;

// ---------- "Mipmap" della forma d'onda: min/max a blocchi per disegnare veloce ----------
pub struct MipLevel {
    pub block: usize,
    pub min: Vec<f32>,
    pub max: Vec<f32>,
}

pub fn build_mipmap(chans: &[Vec<f32>]) -> Vec<MipLevel> {
    let len = chans[0].len();
    let mut levels = Vec::new();
    let mut block = 32usize;
    let mut n = len.div_ceil(block);
    let mut mn = vec![0f32; n];
    let mut mx = vec![0f32; n];
    for i in 0..n {
        let (mut lo, mut hi) = (1e9f32, -1e9f32);
        let a = i * block;
        let e = len.min(a + block);
        for c in chans {
            for &v in &c[a..e] {
                if v < lo {
                    lo = v;
                }
                if v > hi {
                    hi = v;
                }
            }
        }
        mn[i] = lo;
        mx[i] = hi;
    }
    levels.push(MipLevel { block, min: mn.clone(), max: mx.clone() });
    while n > 64 {
        let (pm, px) = (mn, mx);
        block *= 8;
        n = pm.len().div_ceil(8);
        mn = vec![0f32; n];
        mx = vec![0f32; n];
        for i in 0..n {
            let (mut lo, mut hi) = (1e9f32, -1e9f32);
            for j in i * 8..pm.len().min(i * 8 + 8) {
                if pm[j] < lo {
                    lo = pm[j];
                }
                if px[j] > hi {
                    hi = px[j];
                }
            }
            mn[i] = lo;
            mx[i] = hi;
        }
        levels.push(MipLevel { block, min: mn.clone(), max: mx.clone() });
    }
    levels
}

/// min/max dei campioni in [a, b)
pub fn range_min_max(chans: &[Vec<f32>], mip: &[MipLevel], a: f64, b: f64) -> (f32, f32) {
    let len = chans[0].len() as i64;
    let a = (a.floor() as i64).max(0);
    let mut b = (b.ceil() as i64).min(len);
    if b <= a {
        b = a + 1;
    }
    let span = (b - a) as usize;
    let mut lv: Option<&MipLevel> = None;
    for l in mip {
        if l.block * 4 <= span {
            lv = Some(l);
        }
    }
    let (mut lo, mut hi) = (1e9f32, -1e9f32);
    match lv {
        None => {
            for c in chans {
                let e = (b as usize).min(c.len());
                let s = (a as usize).min(e);
                for &v in &c[s..e] {
                    if v < lo {
                        lo = v;
                    }
                    if v > hi {
                        hi = v;
                    }
                }
            }
        }
        Some(l) => {
            let i0 = a as usize / l.block;
            let i1 = (b as usize).div_ceil(l.block).min(l.min.len());
            for i in i0..i1 {
                if l.min[i] < lo {
                    lo = l.min[i];
                }
                if l.max[i] > hi {
                    hi = l.max[i];
                }
            }
        }
    }
    if lo > hi {
        (0.0, 0.0)
    } else {
        (lo, hi)
    }
}

// ---------- Rilevamento transienti ----------
#[derive(Clone, Copy, Debug)]
pub struct Transient {
    pub pos: usize,
    pub strength: f32,
}

/// Candidati {pos (attacco, in campioni), strength (dB di salita)} ordinati
pub fn detect_transients(chans: &[Vec<f32>], sr: u32) -> Vec<Transient> {
    let len = chans[0].len();
    let srf = sr as f64;
    let h = 64usize.max((srf * 0.0025).round() as usize); // ~2.5 ms
    let w = h * 2;
    if len < w {
        return Vec::new();
    }
    let nf = (len - w) / h;
    if nf < 8 {
        return Vec::new();
    }
    let nc = chans.len() as f64;
    let mut mono = vec![0f32; len];
    for c in chans {
        for i in 0..len {
            mono[i] = (mono[i] as f64 + c[i] as f64 / nc) as f32;
        }
    }
    let mut l = vec![0f32; nf];
    let mut gmax = -200f64;
    for f in 0..nf {
        let a = f * h;
        let mut e = 0f64;
        let mut prev = mono[a] as f64;
        for &xv in &mono[a..a + w] {
            let x = xv as f64;
            let d = x - prev;
            prev = x;
            e += x * x + 4.0 * d * d; // energia + enfasi sugli attacchi
        }
        l[f] = (10.0 * (e / w as f64 + 1e-12).log10()) as f32;
        if (l[f] as f64) > gmax {
            gmax = l[f] as f64;
        }
    }
    let floor = gmax - 60.0;
    let mut odf = vec![0f32; nf];
    for f in 4..nf {
        let r = (l[f - 2] as f64 + l[f - 3] as f64 + l[f - 4] as f64) / 3.0;
        let lf = l[f] as f64;
        odf[f] = if lf > floor { (lf - r.max(floor)).max(0.0) as f32 } else { 0.0 };
    }
    let gap = 1usize.max((0.035 * srf / h as f64).round() as usize); // 35 ms minimo tra colpi
    let mut out = Vec::new();
    for f in 4..nf.saturating_sub(1) {
        let v = odf[f];
        if v < 2.0 {
            continue;
        }
        let mut is_max = true;
        for k in f.saturating_sub(gap)..=(nf - 1).min(f + gap) {
            if odf[k] > v || (odf[k] == v && k < f) {
                is_max = false;
                break;
            }
        }
        if !is_max {
            continue;
        }
        out.push(Transient { pos: refine_attack(&mono, srf, (f as i64 - 1) * h as i64, w * 3), strength: v });
    }
    out.sort_by_key(|t| t.pos);
    out
}

/// trova il campione in cui l'attacco "parte" davvero
fn refine_attack(x: &[f32], sr: f64, a: i64, span: usize) -> usize {
    let len = x.len();
    let a = a.max(0) as usize;
    let bg_a = a.saturating_sub((sr * 0.01).round() as usize);
    let mut bg = 0f32;
    for &v in &x[bg_a..a.min(len)] {
        bg = bg.max(v.abs());
    }
    let mut pk = 0f32;
    let pe = len.min(a + span + (sr * 0.01).round() as usize);
    for &v in &x[a.min(pe)..pe] {
        pk = pk.max(v.abs());
    }
    let th = bg as f64 + 0.12 * (pk as f64 - bg as f64);
    let mut n = a;
    while n < pe && (x[n].abs() as f64) <= th {
        n += 1;
    }
    let xn = if n < len { x[n] } else { 0.0 };
    let sign = |v: f32| if v > 0.0 { 1 } else if v < 0.0 { -1 } else { 0 };
    // torna indietro fino al passaggio per lo zero piu' vicino
    let mut z = n;
    let lim = n.saturating_sub((sr * 0.003).round() as usize);
    while z > lim && sign(x[z - 1]) == sign(xn) && xn != 0.0 {
        z -= 1;
    }
    z
}

// ---------- Curve di fade (identiche in ascolto ed export) ----------
pub fn fade_gain(t: f64) -> f64 {
    if t <= 0.0 {
        0.0
    } else if t >= 1.0 {
        1.0
    } else {
        (t * PI / 2.0).sin()
    }
}

// ---------- Butterworth: Q dei filtri in cascata per pendenze 12/24/36/48 dB/oct ----------
pub fn butter_qs(slope: u32) -> Vec<f64> {
    let n = ((slope as f64 / 12.0).round() as usize).max(1); // numero di biquad
    let order = (n * 2) as f64;
    (1..=n).map(|k| 1.0 / (2.0 * ((2 * k - 1) as f64 * PI / (2.0 * order)).cos())).collect()
}

// ---------- Biquad (formule dei BiquadFilterNode di Chromium) ----------
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FilterKind {
    Lowpass,
    Highpass,
    Peaking,
}

#[derive(Clone, Copy, Debug)]
pub struct Coefs {
    pub b0: f64,
    pub b1: f64,
    pub b2: f64,
    pub a1: f64,
    pub a2: f64,
}

impl Coefs {
    pub const IDENTITY: Coefs = Coefs { b0: 1.0, b1: 0.0, b2: 0.0, a1: 0.0, a2: 0.0 };
    fn norm(b0: f64, b1: f64, b2: f64, a0: f64, a1: f64, a2: f64) -> Coefs {
        let k = 1.0 / a0;
        Coefs { b0: b0 * k, b1: b1 * k, b2: b2 * k, a1: a1 * k, a2: a2 * k }
    }

    /// `q` e' il Q "lineare" (per HP/LP la Web Audio lo vuole in dB: qui e' gia' convertito)
    pub fn new(kind: FilterKind, freq: f64, q: f64, gain_db: f64, sr: f64) -> Coefs {
        let nyq = sr / 2.0;
        let f = (freq.clamp(0.0, nyq)) / nyq;
        match kind {
            FilterKind::Lowpass => {
                if f >= 1.0 {
                    Coefs::IDENTITY
                } else if f > 0.0 {
                    let theta = PI * f;
                    let alpha = theta.sin() / (2.0 * q);
                    let cosw = theta.cos();
                    let beta = (1.0 - cosw) / 2.0;
                    Coefs::norm(beta, 2.0 * beta, beta, 1.0 + alpha, -2.0 * cosw, 1.0 - alpha)
                } else {
                    Coefs { b0: 0.0, b1: 0.0, b2: 0.0, a1: 0.0, a2: 0.0 }
                }
            }
            FilterKind::Highpass => {
                if f >= 1.0 {
                    Coefs { b0: 0.0, b1: 0.0, b2: 0.0, a1: 0.0, a2: 0.0 }
                } else if f > 0.0 {
                    let theta = PI * f;
                    let alpha = theta.sin() / (2.0 * q);
                    let cosw = theta.cos();
                    let beta = (1.0 + cosw) / 2.0;
                    Coefs::norm(beta, -2.0 * beta, beta, 1.0 + alpha, -2.0 * cosw, 1.0 - alpha)
                } else {
                    Coefs::IDENTITY
                }
            }
            FilterKind::Peaking => {
                let a = 10f64.powf(gain_db / 40.0);
                let q = q.max(0.0);
                if f > 0.0 && f < 1.0 {
                    if q > 0.0 {
                        let w0 = PI * f;
                        let alpha = w0.sin() / (2.0 * q);
                        let k = w0.cos();
                        Coefs::norm(1.0 + alpha * a, -2.0 * k, 1.0 - alpha * a, 1.0 + alpha / a, -2.0 * k, 1.0 - alpha / a)
                    } else {
                        Coefs { b0: a * a, b1: 0.0, b2: 0.0, a1: 0.0, a2: 0.0 }
                    }
                } else {
                    Coefs::IDENTITY
                }
            }
        }
    }

    /// modulo della risposta in frequenza alla frequenza `freq`
    pub fn magnitude(&self, freq: f64, sr: f64) -> f64 {
        let w = PI * (freq / (sr / 2.0)).clamp(0.0, 1.0);
        let (c1, s1) = (w.cos(), -w.sin()); // z^-1
        let (c2, s2) = ((2.0 * w).cos(), -(2.0 * w).sin()); // z^-2
        let nr = self.b0 + self.b1 * c1 + self.b2 * c2;
        let ni = self.b1 * s1 + self.b2 * s2;
        let dr = 1.0 + self.a1 * c1 + self.a2 * c2;
        let di = self.a1 * s1 + self.a2 * s2;
        ((nr * nr + ni * ni) / (dr * dr + di * di)).sqrt()
    }
}

/// stato di un biquad (forma diretta I, come in Chromium), per 2 canali
#[derive(Clone, Copy, Default)]
pub struct BiquadState {
    x1: [f64; 2],
    x2: [f64; 2],
    y1: [f64; 2],
    y2: [f64; 2],
}

impl BiquadState {
    #[inline]
    pub fn process(&mut self, c: &Coefs, ch: usize, x: f64) -> f64 {
        let y = c.b0 * x + c.b1 * self.x1[ch] + c.b2 * self.x2[ch] - c.a1 * self.y1[ch] - c.a2 * self.y2[ch];
        self.x2[ch] = self.x1[ch];
        self.x1[ch] = x;
        self.y2[ch] = self.y1[ch];
        // niente denormali
        self.y1[ch] = if y.abs() < 1e-30 { 0.0 } else { y };
        y
    }
}

// ---------- Parametri EQ ----------
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct PassBand {
    pub on: bool,
    pub freq: f64,
    pub slope: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct BellBand {
    pub on: bool,
    pub freq: f64,
    pub q: f64,
    pub gain: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct EqParams {
    pub hp: PassBand,
    pub bell: BellBand,
    pub lp: PassBand,
}

impl Default for PassBand {
    fn default() -> Self {
        PassBand { on: false, freq: 20.0, slope: 24 }
    }
}
impl Default for BellBand {
    fn default() -> Self {
        BellBand { on: false, freq: 1000.0, q: 1.0, gain: 0.0 }
    }
}
impl Default for EqParams {
    fn default() -> Self {
        EqParams {
            hp: PassBand { on: false, freq: 20.0, slope: 24 },
            bell: BellBand::default(),
            lp: PassBand { on: false, freq: 20000.0, slope: 24 },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Band {
    Hp,
    Bell,
    Lp,
}
pub const BANDS: [Band; 3] = [Band::Hp, Band::Bell, Band::Lp];

impl EqParams {
    pub fn band_on(&self, b: Band) -> bool {
        match b {
            Band::Hp => self.hp.on,
            Band::Bell => self.bell.on,
            Band::Lp => self.lp.on,
        }
    }
    /// la banda agisce davvero sul suono?
    pub fn band_live(&self, b: Band) -> bool {
        match b {
            Band::Hp => self.hp.on && self.hp.freq > 20.5,
            Band::Lp => self.lp.on && self.lp.freq < 19900.0,
            Band::Bell => self.bell.on,
        }
    }
    /// sezioni biquad della banda (vuoto se la banda e' spenta)
    pub fn band_sections(&self, b: Band, sr: f64) -> Vec<Coefs> {
        if !self.band_live(b) {
            return Vec::new();
        }
        match b {
            Band::Hp => butter_qs(self.hp.slope).iter().map(|&q| Coefs::new(FilterKind::Highpass, self.hp.freq, q, 0.0, sr)).collect(),
            Band::Lp => butter_qs(self.lp.slope).iter().map(|&q| Coefs::new(FilterKind::Lowpass, self.lp.freq, q, 0.0, sr)).collect(),
            Band::Bell => vec![Coefs::new(FilterKind::Peaking, self.bell.freq, self.bell.q, self.bell.gain, sr)],
        }
    }
    /// catena completa nell'ordine HP -> BELL -> LP
    pub fn chain(&self, sr: f64) -> Vec<Coefs> {
        let mut c = self.band_sections(Band::Hp, sr);
        c.extend(self.band_sections(Band::Bell, sr));
        c.extend(self.band_sections(Band::Lp, sr));
        c
    }
    /// risposta (dB) di una banda ai punti `freqs`
    pub fn band_response(&self, b: Band, freqs: &[f64], sr: f64) -> Vec<f64> {
        let secs = self.band_sections(b, sr);
        freqs
            .iter()
            .map(|&f| {
                if f > sr / 2.0 {
                    return 0.0;
                }
                secs.iter().map(|c| 20.0 * c.magnitude(f, sr).max(1e-9).log10()).sum()
            })
            .collect()
    }
}

// ---------- Codifica WAV ----------
pub fn encode_wav(chans: &[Vec<f32>], sr: u32, bits: u16) -> Vec<u8> {
    let n_ch = chans.len();
    let len = chans[0].len();
    let float = bits == 32;
    let bps = (bits / 8) as usize;
    let block_align = n_ch * bps;
    let data_size = len * block_align;
    let mut v = Vec::with_capacity(44 + data_size);
    v.extend_from_slice(b"RIFF");
    v.extend_from_slice(&((36 + data_size) as u32).to_le_bytes());
    v.extend_from_slice(b"WAVE");
    v.extend_from_slice(b"fmt ");
    v.extend_from_slice(&16u32.to_le_bytes());
    v.extend_from_slice(&(if float { 3u16 } else { 1u16 }).to_le_bytes());
    v.extend_from_slice(&(n_ch as u16).to_le_bytes());
    v.extend_from_slice(&sr.to_le_bytes());
    v.extend_from_slice(&(sr * block_align as u32).to_le_bytes());
    v.extend_from_slice(&(block_align as u16).to_le_bytes());
    v.extend_from_slice(&bits.to_le_bytes());
    v.extend_from_slice(b"data");
    v.extend_from_slice(&(data_size as u32).to_le_bytes());
    for i in 0..len {
        for c in chans {
            let s = c[i] as f64;
            if float {
                v.extend_from_slice(&(s as f32).to_le_bytes());
                continue;
            }
            let s = s.clamp(-1.0, 1.0);
            if bits == 16 {
                let q = if s < 0.0 { (s * 32768.0).round() } else { (s * 32767.0).round() } as i16;
                v.extend_from_slice(&q.to_le_bytes());
            } else {
                let q = if s < 0.0 { (s * 8388608.0).round() } else { (s * 8388607.0).round() } as i32;
                v.push((q & 255) as u8);
                v.push(((q >> 8) & 255) as u8);
                v.push(((q >> 16) & 255) as u8);
            }
        }
    }
    v
}

// ---------- Spettro medio (potenza) di un segmento [a,b): dB per bin (N/2) ----------
pub fn blackman(n: usize) -> Vec<f32> {
    (0..n)
        .map(|i| {
            let t = i as f64 / n as f64;
            (0.42 - 0.5 * (2.0 * PI * t).cos() + 0.08 * (4.0 * PI * t).cos()) as f32
        })
        .collect()
}

pub fn segment_spectrum(chans: &[Vec<f32>], a: usize, b: usize, n: usize) -> Vec<f32> {
    use rustfft::{num_complex::Complex, FftPlanner};
    let half = n / 2;
    let mut acc = vec![0f64; half];
    let win = blackman(n);
    let seg_len = b as i64 - a as i64;
    let hop = n / 2;
    let frames = ((seg_len - n as i64) as f64 / hop as f64).ceil() as i64 + 1;
    let frames = frames.clamp(1, 24) as usize;
    let fft = FftPlanner::<f32>::new().plan_fft_forward(n);
    let mut buf = vec![Complex::new(0f32, 0f32); n];
    let nc = chans.len() as f32;
    for f in 0..frames {
        let o = a + f * hop;
        for i in 0..n {
            let idx = o + i;
            let mut s = 0f32;
            if idx < b {
                for c in chans {
                    s += c.get(idx).copied().unwrap_or(0.0);
                }
            }
            buf[i] = Complex::new((s / nc) * win[i], 0.0);
        }
        fft.process(&mut buf);
        let nn = (n * n) as f64;
        for k in 0..half {
            let c = buf[k];
            acc[k] += (c.re as f64 * c.re as f64 + c.im as f64 * c.im as f64) / nn;
        }
    }
    acc.iter().map(|&p| (10.0 * (p / frames as f64 + 1e-20).log10()) as f32).collect()
}

/// Analizzatore "come l'AnalyserNode": finestra Blackman, smoothing nel tempo, dB per bin
pub struct Analyser {
    n: usize,
    win: Vec<f32>,
    smooth: Vec<f64>,
    fft: std::sync::Arc<dyn rustfft::Fft<f32>>,
    buf: Vec<rustfft::num_complex::Complex<f32>>,
    pub out_db: Vec<f32>,
}

impl Analyser {
    pub fn new(n: usize) -> Self {
        let fft = rustfft::FftPlanner::<f32>::new().plan_fft_forward(n);
        Analyser {
            n,
            win: blackman(n),
            smooth: vec![0.0; n / 2],
            fft,
            buf: vec![rustfft::num_complex::Complex::new(0.0, 0.0); n],
            out_db: vec![-200.0; n / 2],
        }
    }
    /// `time` = ultimi n campioni (mono); smoothing = smoothingTimeConstant
    pub fn analyse(&mut self, time: &[f32], smoothing: f64) {
        for i in 0..self.n {
            self.buf[i] = rustfft::num_complex::Complex::new(time[i] * self.win[i], 0.0);
        }
        self.fft.process(&mut self.buf);
        let scale = 1.0 / self.n as f64;
        for k in 0..self.n / 2 {
            let c = self.buf[k];
            let mag = ((c.re as f64).powi(2) + (c.im as f64).powi(2)).sqrt() * scale;
            let v = smoothing * self.smooth[k] + (1.0 - smoothing) * mag;
            self.smooth[k] = if v.is_finite() { v } else { 0.0 };
            self.out_db[k] = if self.smooth[k] > 0.0 { (20.0 * self.smooth[k].log10()) as f32 } else { f32::NEG_INFINITY };
        }
    }
}

// ---------- Formattazione ----------
pub fn fmt_time(samples: f64, sr: u32) -> String {
    if sr == 0 {
        return "0:00.000".into();
    }
    let t = (samples / sr as f64).max(0.0);
    let m = (t / 60.0).floor();
    let s = t - m * 60.0;
    format!("{}:{}{:.3}", m as i64, if s < 10.0 { "0" } else { "" }, s)
}
pub fn fmt_hz(f: f64) -> String {
    if f >= 1000.0 {
        format!("{:.*} kHz", if f >= 10000.0 { 1 } else { 2 }, f / 1000.0)
    } else {
        format!("{} Hz", f.round() as i64)
    }
}
pub fn fmt_ms(ms: f64) -> String {
    if ms < 10.0 {
        format!("{:.1} ms", ms)
    } else {
        format!("{} ms", ms.round() as i64)
    }
}
pub fn db_to_gain(db: f64) -> f64 {
    if db <= -60.0 {
        0.0
    } else {
        10f64.powf(db / 20.0)
    }
}
