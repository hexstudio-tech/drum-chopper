// =====================================================================
//  DSP: funzioni di calcolo (niente interfaccia qui)
// =====================================================================
const DSP = (function () {

  // ---------- Legge la frequenza di campionamento originale del file ----------
  function sniffSampleRate(bytes) {
    const b = new Uint8Array(bytes);
    const str = (o, n) => String.fromCharCode(...b.subarray(o, o + n));
    const u32 = (o) => (b[o] | (b[o + 1] << 8) | (b[o + 2] << 16) | (b[o + 3] << 24)) >>> 0;
    try {
      if (str(0, 4) === 'RIFF' && str(8, 4) === 'WAVE') {
        let o = 12;
        while (o + 8 < b.length) {
          const id = str(o, 4), size = u32(o + 4);
          if (id === 'fmt ') return u32(o + 12) >>> 0;
          o += 8 + size + (size & 1);
        }
      }
      if (str(0, 4) === 'fLaC') return (b[18] << 12) | (b[19] << 4) | (b[20] >> 4);
      if (str(0, 4) === 'FORM' && (str(8, 4) === 'AIFF' || str(8, 4) === 'AIFC')) {
        let o = 12;
        while (o + 8 < b.length) {
          const id = str(o, 4), size = (b[o + 4] << 24 | b[o + 5] << 16 | b[o + 6] << 8 | b[o + 7]) >>> 0;
          if (id === 'COMM') { // 80-bit extended float
            const p = o + 16;
            const exp = ((b[p] & 0x7f) << 8 | b[p + 1]) - 16383;
            let mant = 0; for (let i = 0; i < 4; i++) mant = mant * 256 + b[p + 2 + i];
            return Math.round(mant * Math.pow(2, exp - 31));
          }
          o += 8 + size + (size & 1);
        }
      }
      // MP3: salta il tag ID3 e cerca il primo frame
      let o = 0;
      if (str(0, 3) === 'ID3') o = 10 + ((b[6] & 0x7f) << 21 | (b[7] & 0x7f) << 14 | (b[8] & 0x7f) << 7 | (b[9] & 0x7f));
      for (let i = o; i < Math.min(b.length - 4, o + 65536); i++) {
        if (b[i] === 0xff && (b[i + 1] & 0xe0) === 0xe0) {
          const ver = (b[i + 1] >> 3) & 3, layer = (b[i + 1] >> 1) & 3, sri = (b[i + 2] >> 2) & 3;
          if (ver === 1 || layer === 0 || sri === 3) continue;
          const base = [44100, 48000, 32000][sri];
          return ver === 3 ? base : ver === 2 ? base / 2 : base / 4;
        }
      }
    } catch (e) { /* ignora */ }
    return null;
  }

  // ---------- "Mipmap" della forma d'onda: min/max a blocchi per disegnare veloce ----------
  function buildMipmap(chans) {
    const len = chans[0].length;
    const levels = [];
    let block = 32;
    // livello 0 dai campioni
    let n = Math.ceil(len / block);
    let mn = new Float32Array(n), mx = new Float32Array(n);
    for (let i = 0; i < n; i++) {
      let lo = 1e9, hi = -1e9;
      const a = i * block, e = Math.min(len, a + block);
      for (const c of chans) for (let j = a; j < e; j++) { const v = c[j]; if (v < lo) lo = v; if (v > hi) hi = v; }
      mn[i] = lo; mx[i] = hi;
    }
    levels.push({ block, min: mn, max: mx });
    while (n > 64) {
      const pm = mn, px = mx;
      block *= 8; n = Math.ceil(pm.length / 8);
      mn = new Float32Array(n); mx = new Float32Array(n);
      for (let i = 0; i < n; i++) {
        let lo = 1e9, hi = -1e9;
        for (let j = i * 8; j < Math.min(pm.length, i * 8 + 8); j++) { if (pm[j] < lo) lo = pm[j]; if (px[j] > hi) hi = px[j]; }
        mn[i] = lo; mx[i] = hi;
      }
      levels.push({ block, min: mn, max: mx });
    }
    return levels;
  }

  // min/max dei campioni in [a, b)
  function rangeMinMax(chans, mip, a, b) {
    a = Math.max(0, Math.floor(a)); b = Math.min(chans[0].length, Math.ceil(b));
    if (b <= a) b = a + 1;
    const span = b - a;
    let lv = null;
    for (const L of mip) if (L.block * 4 <= span) lv = L;
    let lo = 1e9, hi = -1e9;
    if (!lv) {
      for (const c of chans) for (let j = a; j < b && j < c.length; j++) { const v = c[j]; if (v < lo) lo = v; if (v > hi) hi = v; }
    } else {
      const i0 = Math.floor(a / lv.block), i1 = Math.ceil(b / lv.block);
      for (let i = i0; i < i1 && i < lv.min.length; i++) { if (lv.min[i] < lo) lo = lv.min[i]; if (lv.max[i] > hi) hi = lv.max[i]; }
    }
    if (lo > hi) { lo = 0; hi = 0; }
    return [lo, hi];
  }

  // ---------- Rilevamento transienti ----------
  // Restituisce candidati {pos (attacco, in campioni), strength (dB di salita)} ordinati
  function detectTransients(chans, sr) {
    const len = chans[0].length;
    const H = Math.max(64, Math.round(sr * 0.0025)); // ~2.5 ms
    const W = H * 2;
    const nF = Math.floor((len - W) / H);
    if (nF < 8) return [];
    const mono = new Float32Array(len);
    for (const c of chans) for (let i = 0; i < len; i++) mono[i] += c[i] / chans.length;
    const L = new Float32Array(nF);
    let gmax = -200;
    for (let f = 0; f < nF; f++) {
      let e = 0, prev = mono[f * H] || 0;
      const a = f * H;
      for (let j = a; j < a + W; j++) {
        const x = mono[j], d = x - prev; prev = x;
        e += x * x + 4 * d * d; // energia + enfasi sugli attacchi
      }
      L[f] = 10 * Math.log10(e / W + 1e-12);
      if (L[f] > gmax) gmax = L[f];
    }
    const floor = gmax - 60;
    const odf = new Float32Array(nF);
    for (let f = 4; f < nF; f++) {
      const ref = (L[f - 2] + L[f - 3] + L[f - 4]) / 3;
      odf[f] = L[f] > floor ? Math.max(0, L[f] - Math.max(ref, floor)) : 0;
    }
    const gap = Math.max(1, Math.round(0.035 * sr / H)); // 35 ms minimo tra colpi
    const out = [];
    for (let f = 4; f < nF - 1; f++) {
      const v = odf[f];
      if (v < 2) continue;
      let isMax = true;
      for (let k = Math.max(0, f - gap); k <= Math.min(nF - 1, f + gap); k++) {
        if (odf[k] > v || (odf[k] === v && k < f)) { isMax = false; break; }
      }
      if (!isMax) continue;
      out.push({ pos: refineAttack(mono, sr, (f - 1) * H, W * 3), strength: v });
    }
    out.sort((a, b) => a.pos - b.pos);
    return out;
  }

  // trova il campione in cui l'attacco "parte" davvero
  function refineAttack(x, sr, a, span) {
    const len = x.length;
    a = Math.max(0, a);
    const bgA = Math.max(0, a - Math.round(sr * 0.01));
    let bg = 0; for (let i = bgA; i < a; i++) bg = Math.max(bg, Math.abs(x[i]));
    let pk = 0; const pe = Math.min(len, a + span + Math.round(sr * 0.01));
    for (let i = a; i < pe; i++) pk = Math.max(pk, Math.abs(x[i]));
    const th = bg + 0.12 * (pk - bg);
    let n = a;
    while (n < pe && Math.abs(x[n]) <= th) n++;
    // torna indietro fino al passaggio per lo zero piu' vicino
    let z = n;
    const lim = Math.max(0, n - Math.round(sr * 0.003));
    while (z > lim && Math.sign(x[z - 1]) === Math.sign(x[n]) && x[n] !== 0) z--;
    return z;
  }

  // ---------- Curve di fade (identiche in ascolto ed export) ----------
  function fadeGain(t) { // t: 0..1
    if (t <= 0) return 0; if (t >= 1) return 1;
    return Math.sin(t * Math.PI / 2);
  }

  // ---------- Butterworth: Q dei filtri in cascata per pendenze 12/24/36/48 dB/oct ----------
  function butterQs(slope) {
    const n = Math.max(1, Math.round(slope / 12)); // numero di biquad
    const order = n * 2, qs = [];
    for (let k = 1; k <= n; k++) qs.push(1 / (2 * Math.cos((2 * k - 1) * Math.PI / (2 * order))));
    return qs;
  }

  // ---------- Codifica WAV ----------
  function encodeWav(chans, sr, bits) {
    const nCh = chans.length, len = chans[0].length;
    const float = bits === 32;
    const bps = bits / 8, blockAlign = nCh * bps;
    const dataSize = len * blockAlign;
    const buf = new ArrayBuffer(44 + dataSize);
    const v = new DataView(buf);
    const ws = (o, s) => { for (let i = 0; i < s.length; i++) v.setUint8(o + i, s.charCodeAt(i)); };
    ws(0, 'RIFF'); v.setUint32(4, 36 + dataSize, true); ws(8, 'WAVE');
    ws(12, 'fmt '); v.setUint32(16, 16, true); v.setUint16(20, float ? 3 : 1, true); v.setUint16(22, nCh, true);
    v.setUint32(24, sr, true); v.setUint32(28, sr * blockAlign, true); v.setUint16(32, blockAlign, true); v.setUint16(34, bits, true);
    ws(36, 'data'); v.setUint32(40, dataSize, true);
    let o = 44;
    const dither = bits === 16;
    for (let i = 0; i < len; i++) {
      for (let c = 0; c < nCh; c++) {
        let s = chans[c][i];
        if (float) { v.setFloat32(o, s, true); o += 4; continue; }
        if (bits === 16) {
          if (dither) s += (Math.random() - Math.random()) / 32768; // TPDF dither
          s = Math.max(-1, Math.min(1, s));
          v.setInt16(o, s < 0 ? Math.round(s * 32768) : Math.round(s * 32767), true); o += 2;
        } else {
          s = Math.max(-1, Math.min(1, s));
          let q = s < 0 ? Math.round(s * 8388608) : Math.round(s * 8388607);
          v.setUint8(o, q & 255); v.setUint8(o + 1, (q >> 8) & 255); v.setUint8(o + 2, (q >> 16) & 255); o += 3;
        }
      }
    }
    return buf;
  }

  // ---------- FFT (per lo spettro "statico" della selezione a riproduzione ferma) ----------
  function fft(re, im) {
    const n = re.length;
    for (let i = 1, j = 0; i < n; i++) {
      let bit = n >> 1;
      for (; j & bit; bit >>= 1) j ^= bit;
      j ^= bit;
      if (i < j) { [re[i], re[j]] = [re[j], re[i]]; [im[i], im[j]] = [im[j], im[i]]; }
    }
    for (let size = 2; size <= n; size <<= 1) {
      const ang = -2 * Math.PI / size;
      const wr = Math.cos(ang), wi = Math.sin(ang);
      for (let i = 0; i < n; i += size) {
        let cr = 1, ci = 0;
        for (let k = 0; k < size / 2; k++) {
          const a = i + k, b = a + size / 2;
          const tr = re[b] * cr - im[b] * ci, ti = re[b] * ci + im[b] * cr;
          re[b] = re[a] - tr; im[b] = im[a] - ti; re[a] += tr; im[a] += ti;
          const nr = cr * wr - ci * wi; ci = cr * wi + ci * wr; cr = nr;
        }
      }
    }
  }

  // spettro medio (potenza) del segmento [a,b): restituisce Float32Array di dB per bin (N/2)
  function segmentSpectrum(chans, a, b, N) {
    N = N || 8192;
    const half = N / 2;
    const acc = new Float64Array(half);
    const win = new Float32Array(N);
    for (let i = 0; i < N; i++) win[i] = 0.42 - 0.5 * Math.cos(2 * Math.PI * i / N) + 0.08 * Math.cos(4 * Math.PI * i / N); // Blackman
    const segLen = b - a;
    const hop = N / 2;
    const frames = Math.max(1, Math.min(24, Math.ceil((segLen - N) / hop) + 1));
    const re = new Float32Array(N), im = new Float32Array(N);
    for (let f = 0; f < frames; f++) {
      const o = a + f * hop;
      for (let i = 0; i < N; i++) {
        let s = 0; const idx = o + i;
        if (idx < b) for (const c of chans) s += c[idx] || 0;
        re[i] = (s / chans.length) * win[i]; im[i] = 0;
      }
      fft(re, im);
      for (let k = 0; k < half; k++) acc[k] += (re[k] * re[k] + im[k] * im[k]) / (N * N);
    }
    const out = new Float32Array(half);
    for (let k = 0; k < half; k++) out[k] = 10 * Math.log10(acc[k] / frames + 1e-20);
    return out;
  }

  // ---------- Formattazione ----------
  function fmtTime(samples, sr) {
    if (!sr) return '0:00.000';
    const t = Math.max(0, samples / sr);
    const m = Math.floor(t / 60), s = t - m * 60;
    return `${m}:${s < 10 ? '0' : ''}${s.toFixed(3)}`;
  }
  function fmtHz(f) { return f >= 1000 ? (f / 1000).toFixed(f >= 10000 ? 1 : 2) + ' kHz' : Math.round(f) + ' Hz'; }
  function fmtMs(ms) { return ms < 10 ? ms.toFixed(1) + ' ms' : Math.round(ms) + ' ms'; }
  function dbToGain(db) { return db <= -60 ? 0 : Math.pow(10, db / 20); }

  return { sniffSampleRate, buildMipmap, rangeMinMax, detectTransients, fadeGain, butterQs, encodeWav, segmentSpectrum, fmtTime, fmtHz, fmtMs, dbToGain };
})();
