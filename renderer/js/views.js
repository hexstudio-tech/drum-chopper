// =====================================================================
//  Disegno degli schermi: overview, waveform zoomata, spettro/EQ, meter
// =====================================================================
const Views = (function () {
  const BLUE = '#3ea0ff', BLUE_SOFT = 'rgba(62,160,255,', AMBER = '#ffae3d', RED = '#ff4d4d';
  const MONO = '10px Consolas, "Cascadia Mono", monospace';
  const SANS = '600 10px Bahnschrift, "Segoe UI", sans-serif';

  function fit(cv) {
    const dpr = window.devicePixelRatio || 1;
    const w = cv.clientWidth, h = cv.clientHeight;
    const W = Math.max(1, Math.round(w * dpr)), H = Math.max(1, Math.round(h * dpr));
    if (cv.width !== W || cv.height !== H) { cv.width = W; cv.height = H; cv._resized = true; }
    const c = cv.getContext('2d');
    c.setTransform(dpr, 0, 0, dpr, 0, 0);
    return { c, w, h, dpr };
  }

  // ---- forma d'onda "levigata": inviluppo min/max riempito come un'unica forma antialiasata ----
  let envBuf = new Float32Array(0);
  function envArrays(n) {
    if (envBuf.length < n * 4) envBuf = new Float32Array(n * 4 + 256);
    return [envBuf.subarray(0, n), envBuf.subarray(n, 2 * n), envBuf.subarray(2 * n, 3 * n), envBuf.subarray(3 * n, 4 * n)];
  }
  // filtro leggero [1 3 1]/5: toglie la "seghettatura" pixel per pixel senza ammorbidire i colpi
  function soften(src, dst, n) {
    if (n < 3) { dst.set(src.subarray(0, n)); return; }
    dst[0] = src[0]; dst[n - 1] = src[n - 1];
    for (let i = 1; i < n - 1; i++) dst[i] = (src[i - 1] + 3 * src[i] + src[i + 1]) * 0.2;
  }
  function envPath(c, xs, top, bot, n) {
    c.beginPath();
    c.moveTo(xs[0], top[0]);
    for (let i = 1; i < n; i++) c.lineTo(xs[i], top[i]);
    for (let i = n - 1; i >= 0; i--) c.lineTo(xs[i], bot[i]);
    c.closePath();
  }
  // curva morbida tra i punti (quadratiche sui punti medi)
  function smoothLine(c, xs, ys, n, move) {
    if (move) c.moveTo(xs[0], ys[0]); else c.lineTo(xs[0], ys[0]);
    for (let i = 1; i < n - 1; i++) c.quadraticCurveTo(xs[i], ys[i], (xs[i] + xs[i + 1]) / 2, (ys[i] + ys[i + 1]) / 2);
    if (n > 1) c.lineTo(xs[n - 1], ys[n - 1]);
  }

  function scopeGrid(c, w, h, cell) {
    c.fillStyle = '#030304';
    c.fillRect(0, 0, w, h);
    c.lineWidth = 1;
    for (let x = cell, i = 1; x < w; x += cell, i++) {
      c.strokeStyle = i % 4 === 0 ? 'rgba(255,255,255,0.055)' : 'rgba(255,255,255,0.025)';
      c.beginPath(); c.moveTo(Math.round(x) + 0.5, 0); c.lineTo(Math.round(x) + 0.5, h); c.stroke();
    }
    for (let y = cell, i = 1; y < h; y += cell, i++) {
      c.strokeStyle = i % 4 === 0 ? 'rgba(255,255,255,0.055)' : 'rgba(255,255,255,0.025)';
      c.beginPath(); c.moveTo(0, Math.round(y) + 0.5); c.lineTo(w, Math.round(y) + 0.5); c.stroke();
    }
  }

  function roundRect(c, x, y, w, h, r) {
    c.beginPath();
    c.moveTo(x + r, y); c.arcTo(x + w, y, x + w, y + h, r); c.arcTo(x + w, y + h, x, y + h, r);
    c.arcTo(x, y + h, x, y, r); c.arcTo(x, y, x + w, y, r); c.closePath();
  }

  // ================================ OVERVIEW ================================
  const OV_BAR = 12; // striscia in basso per spostare la vista
  let ovCache = null, ovKey = '';

  function drawOverview(cv, S, ui) {
    const { c, w, h, dpr } = fit(cv);
    const wh = h - OV_BAR;
    scopeGrid(c, w, h, 16);
    if (!S.chans) {
      c.fillStyle = 'rgba(255,255,255,0.35)'; c.font = SANS; c.textAlign = 'center';
      c.fillText('TRASCINA UN FILE AUDIO OVUNQUE NELLA FINESTRA  ·  oppure clicca sull\'icona cartella in alto', w / 2, wh / 2 + 4);
      return;
    }
    const len = S.len, X = (s) => s / len * w;
    // forma d'onda (in cache)
    const key = `${w}x${h}@${dpr}#${S.fileId}`;
    if (key !== ovKey) {
      ovKey = key;
      ovCache = document.createElement('canvas');
      ovCache.width = Math.round(w * dpr); ovCache.height = Math.round(wh * dpr);
      const oc = ovCache.getContext('2d');
      oc.setTransform(dpr, 0, 0, dpr, 0, 0);
      const mid = wh / 2, amp = wh / 2 * 0.86, cols = Math.round(w * dpr);
      const [xs, tp, bt, tmp] = envArrays(cols);
      for (let i = 0; i < cols; i++) {
        const [lo, hi] = DSP.rangeMinMax(S.chans, S.mip, i / cols * len, (i + 1) / cols * len);
        xs[i] = (i + 0.5) / dpr;
        tp[i] = mid - Math.min(1, hi) * amp; bt[i] = mid - Math.max(-1, lo) * amp;
      }
      soften(tp, tmp, cols); tp.set(tmp.subarray(0, cols));
      soften(bt, tmp, cols); bt.set(tmp.subarray(0, cols));
      for (let i = 0; i < cols; i++) if (bt[i] - tp[i] < 0.8) { const m = (tp[i] + bt[i]) / 2; tp[i] = m - 0.4; bt[i] = m + 0.4; }
      const gr = oc.createLinearGradient(0, mid - amp, 0, mid + amp);
      gr.addColorStop(0, '#c9cede'); gr.addColorStop(0.5, '#f3f5fb'); gr.addColorStop(1, '#c9cede');
      envPath(oc, xs, tp, bt, cols);
      oc.fillStyle = gr; oc.fill();
      oc.lineWidth = 0.6; oc.strokeStyle = 'rgba(243,245,251,0.5)'; oc.stroke();
    }
    c.drawImage(ovCache, 0, 0, w, wh);
    // fuori dalla vista zoomata: piu' scuro
    const vx0 = X(S.viewStart), vx1 = X(S.viewEnd);
    c.fillStyle = 'rgba(0,0,0,0.42)';
    c.fillRect(0, 0, vx0, wh); c.fillRect(vx1, 0, w - vx1, wh);
    c.strokeStyle = 'rgba(255,255,255,0.35)'; c.lineWidth = 1;
    c.strokeRect(Math.round(vx0) + 0.5, 0.5, Math.max(2, vx1 - vx0) - 1, wh - 1);
    // selezione
    const sx0 = X(S.start), sx1 = X(S.end);
    c.fillStyle = BLUE_SOFT + '0.28)';
    c.fillRect(sx0, 0, Math.max(1.5, sx1 - sx0), wh);
    c.fillStyle = BLUE; c.fillRect(sx0 - 0.5, 0, 1.5, wh); c.fillRect(sx1 - 1, 0, 1.5, wh);
    // transienti
    c.fillStyle = BLUE_SOFT + '0.7)';
    for (const t of S.activeTr) c.fillRect(Math.round(X(t)), 0, 1, 4);
    // barra di scorrimento della vista
    c.fillStyle = '#0d0e11'; c.fillRect(0, wh, w, OV_BAR);
    c.fillStyle = ui.ovBarHover || ui.drag === 'ovbar' ? 'rgba(255,255,255,0.55)' : 'rgba(255,255,255,0.28)';
    roundRect(c, vx0, wh + 3, Math.max(8, vx1 - vx0), OV_BAR - 6, 3); c.fill();
    // play cursor
    const cx = X(S.cursor);
    c.fillStyle = '#fff';
    c.fillRect(Math.round(cx) - 0.75, 0, 1.5, wh);
    c.beginPath(); c.moveTo(cx - 5, 0); c.lineTo(cx + 5, 0); c.lineTo(cx, 6); c.closePath(); c.fill();
  }

  // ================================ ZOOM =====================================
  const RULER = 18;
  function zoomGeom(h) {
    const top = RULER, bot = h;
    const mid = (top + bot) / 2;
    const amp = (bot - top) / 2 * 0.78;
    return { top, bot, mid, amp };
  }

  function niceStep(secPerPx) {
    const target = secPerPx * 110;
    const steps = [0.0005, 0.001, 0.002, 0.005, 0.01, 0.02, 0.05, 0.1, 0.2, 0.5, 1, 2, 5, 10, 15, 30, 60];
    for (const s of steps) if (s >= target) return s;
    return 120;
  }
  function fmtRuler(t, step) {
    const m = Math.floor(t / 60), s = t - m * 60;
    const dec = step < 0.01 ? 4 : step < 0.1 ? 3 : step < 1 ? 2 : 0;
    const ss = s.toFixed(dec);
    return `${m}:${s < 10 ? '0' : ''}${ss}`;
  }

  function drawZoom(cv, S, ui) {
    const { c, w, h, dpr } = fit(cv);
    const G = zoomGeom(h);
    scopeGrid(c, w, h, 20);
    // righello
    c.fillStyle = '#0b0c0f'; c.fillRect(0, 0, w, RULER);
    c.fillStyle = 'rgba(255,255,255,0.08)'; c.fillRect(0, RULER - 1, w, 1);
    if (!S.chans) {
      c.fillStyle = 'rgba(255,255,255,0.3)'; c.font = SANS; c.textAlign = 'center';
      c.fillText('NESSUN FILE CARICATO', w / 2, G.mid + 4);
      return;
    }
    const v0 = S.viewStart, v1 = S.viewEnd, span = v1 - v0, spp = span / w;
    const X = (s) => (s - v0) / span * w;
    const g = S.gainLin;
    const Y = (v) => G.mid - v * g * G.amp;

    // griglia temporale + etichette
    const step = niceStep(spp / S.sr);
    const t0 = Math.ceil(v0 / S.sr / step) * step;
    c.font = MONO; c.textAlign = 'left';
    for (let t = t0; t * S.sr < v1; t += step) {
      const x = Math.round(X(t * S.sr)) + 0.5;
      c.strokeStyle = 'rgba(255,255,255,0.07)';
      c.beginPath(); c.moveTo(x, RULER); c.lineTo(x, h); c.stroke();
      c.strokeStyle = 'rgba(255,255,255,0.35)';
      c.beginPath(); c.moveTo(x, RULER - 6); c.lineTo(x, RULER - 1); c.stroke();
      c.fillStyle = 'rgba(255,255,255,0.5)';
      c.fillText(fmtRuler(t, step), x + 3, 12);
    }

    // selezione: sfondo
    const sx = X(S.start), ex = X(S.end);
    c.fillStyle = 'rgba(120,170,255,0.07)';
    c.fillRect(Math.max(0, sx), RULER, Math.min(w, ex) - Math.max(0, sx), h - RULER);

    // linea centrale e 0 dB
    c.fillStyle = 'rgba(255,255,255,0.13)'; c.fillRect(0, Math.round(G.mid), w, 1);

    // forma d'onda
    const cols = Math.round(w * dpr);
    let clipped = false;
    if (spp > 1.2) {
      // colonne agganciate alla griglia assoluta dei campioni: scorrendo la vista la forma non "sfarfalla"
      const sd = span / cols; // campioni per pixel fisico
      const k0 = Math.floor(v0 / sd);
      const n = cols + 2;
      const [xs, tp, bt, tmp] = envArrays(n);
      let m = 0;
      for (let k = k0; k < k0 + n; k++) {
        const a = k * sd, b = a + sd;
        if (b < 0 || a > S.len) continue;
        const [lo, hi] = DSP.rangeMinMax(S.chans, S.mip, a, b);
        if (hi * g > 1 || lo * g < -1) clipped = true;
        xs[m] = X(a + sd / 2);
        tp[m] = Math.max(G.top, Y(hi)); bt[m] = Math.min(G.bot, Y(lo));
        m++;
      }
      if (m > 1) {
        soften(tp, tmp, m); tp.set(tmp.subarray(0, m));
        soften(bt, tmp, m); bt.set(tmp.subarray(0, m));
        for (let i = 0; i < m; i++) if (bt[i] - tp[i] < 0.9) { const mm = (tp[i] + bt[i]) / 2; tp[i] = mm - 0.45; bt[i] = mm + 0.45; }
        envPath(c, xs, tp, bt, m);
        const gr = c.createLinearGradient(0, G.mid - G.amp, 0, G.mid + G.amp);
        gr.addColorStop(0, '#d3d8e6'); gr.addColorStop(0.5, '#fbfcff'); gr.addColorStop(1, '#d3d8e6');
        c.fillStyle = gr; c.fill();
        c.lineWidth = 0.7; c.strokeStyle = 'rgba(251,252,255,0.55)'; c.stroke();
        if (clipped) {
          // parti oltre 0 dB in rosso: stessa forma, ritagliata fuori dalle linee di clip
          c.save();
          c.beginPath();
          c.rect(0, G.top - 2, w, G.mid - G.amp - G.top + 2);
          c.rect(0, G.mid + G.amp, w, G.bot - (G.mid + G.amp) + 2);
          c.clip();
          envPath(c, xs, tp, bt, m);
          c.fillStyle = RED; c.fill();
          c.restore();
        }
      }
    } else {
      // zoom estremo: linea campione per campione
      const a = Math.max(0, Math.floor(v0) - 1), b = Math.min(S.len - 1, Math.ceil(v1) + 1);
      c.beginPath();
      for (let i = a; i <= b; i++) {
        let v = 0; for (const ch of S.chans) v += ch[i]; v /= S.chans.length;
        if (Math.abs(v * g) > 1) clipped = true;
        const x = X(i), y = Math.max(G.top, Math.min(G.bot, Y(v)));
        i === a ? c.moveTo(x, y) : c.lineTo(x, y);
      }
      c.lineJoin = 'round'; c.lineCap = 'round';
      c.strokeStyle = '#f4f6fb'; c.lineWidth = 1.4; c.stroke();
      if (spp < 0.12) {
        c.fillStyle = '#fff';
        for (let i = a; i <= b; i++) {
          let v = 0; for (const ch of S.chans) v += ch[i]; v /= S.chans.length;
          c.fillRect(X(i) - 1.5, Math.max(G.top, Math.min(G.bot, Y(v))) - 1.5, 3, 3);
        }
      }
    }

    // linee 0 dB (rosse se c'e' clipping nella vista)
    c.fillStyle = clipped ? 'rgba(255,77,77,0.85)' : 'rgba(255,255,255,0.4)';
    c.fillRect(0, Math.round(G.mid - G.amp), w, 1);
    c.fillRect(0, Math.round(G.mid + G.amp), w, 1);
    c.font = MONO; c.textAlign = 'left';
    c.fillStyle = clipped ? RED : 'rgba(255,255,255,0.6)';
    c.fillText(clipped ? '0 dB  CLIP' : '0 dB', 6, G.mid - G.amp - 4);

    // fuori selezione: piu' scuro
    c.fillStyle = 'rgba(0,0,0,0.24)';
    if (sx > 0) c.fillRect(0, RULER, Math.min(w, sx), h - RULER);
    if (ex < w) c.fillRect(Math.max(0, ex), RULER, w - Math.max(0, ex), h - RULER);

    // fade: sfumatura + curva d'inviluppo
    const fi = S.fadeIn * S.sr / 1000, fo = S.fadeOut * S.sr / 1000;
    const selLen = S.end - S.start;
    const fiS = Math.min(fi, selLen), foS = Math.min(fo, selLen);
    if (fiS > 0) {
      const x0 = X(S.start), x1 = X(S.start + fiS);
      if (x1 > 0 && x0 < w) {
        const gr = c.createLinearGradient(x0, 0, x1, 0);
        gr.addColorStop(0, 'rgba(0,0,0,0.78)'); gr.addColorStop(1, 'rgba(0,0,0,0)');
        c.fillStyle = gr; c.fillRect(x0, RULER, x1 - x0, h - RULER);
      }
    }
    if (foS > 0) {
      const x0 = X(S.end - foS), x1 = X(S.end);
      if (x1 > 0 && x0 < w) {
        const gr = c.createLinearGradient(x0, 0, x1, 0);
        gr.addColorStop(0, 'rgba(0,0,0,0)'); gr.addColorStop(1, 'rgba(0,0,0,0.78)');
        c.fillStyle = gr; c.fillRect(x0, RULER, x1 - x0, h - RULER);
      }
    }
    if ((fiS > 0 || foS > 0) && ex > 0 && sx < w) {
      c.save();
      c.beginPath(); c.rect(0, RULER, w, h - RULER); c.clip();
      const xa = Math.max(0, sx), xb = Math.min(w, ex);
      for (const sgn of [1, -1]) {
        c.beginPath();
        for (let x = xa; x <= xb; x += 1) {
          const s = v0 + x / w * span - S.start;
          let gg = 1;
          if (fiS > 0 && s < fiS) gg *= DSP.fadeGain(s / fiS);
          if (foS > 0 && selLen - s < foS) gg *= DSP.fadeGain((selLen - s) / foS);
          const y = G.mid - sgn * gg * G.amp;
          x === xa ? c.moveTo(x, y) : c.lineTo(x, y);
        }
        c.strokeStyle = BLUE_SOFT + '0.9)'; c.lineWidth = 1.4; c.setLineDash([4, 3]); c.stroke();
      }
      c.restore();
    }

    // marcatori transienti
    c.fillStyle = BLUE;
    for (const t of S.activeTr) {
      if (t < v0 || t > v1) continue;
      const x = X(t);
      c.beginPath(); c.moveTo(x, h - 7); c.lineTo(x - 4, h); c.lineTo(x + 4, h); c.closePath(); c.fill();
    }

    // maniglie START / END (ancorate al bordo se fuori vista)
    drawHandle(c, w, h, sx, 'START', ui.hover === 'start' || ui.drag === 'start');
    drawHandle(c, w, h, ex, 'END', ui.hover === 'end' || ui.drag === 'end');

    // play cursor
    const cx = X(S.cursor);
    if (cx >= -2 && cx <= w + 2) {
      const hot = ui.hover === 'cursor' || ui.drag === 'cursor';
      c.fillStyle = '#fff';
      c.fillRect(Math.round(cx) - (hot ? 1 : 0.75), RULER, hot ? 2 : 1.5, h - RULER);
      c.beginPath(); c.moveTo(cx - 6, 2); c.lineTo(cx + 6, 2); c.lineTo(cx + 6, 9); c.lineTo(cx, RULER - 1); c.lineTo(cx - 6, 9); c.closePath();
      c.fill();
    } else {
      // indicatore: il cursore e' fuori vista
      c.fillStyle = 'rgba(255,255,255,0.7)'; c.font = MONO;
      if (cx < 0) { c.textAlign = 'left'; c.fillText('◂ PLAY', 4, RULER + 34); }
      else { c.textAlign = 'right'; c.fillText('PLAY ▸', w - 4, RULER + 34); }
    }
  }

  function drawHandle(c, w, h, x, label, hot) {
    const isStart = label === 'START';
    let anchored = 0;
    if (x < 0) { anchored = -1; x = 1; } else if (x > w) { anchored = 1; x = w - 1; }
    const col = anchored ? AMBER : (hot ? '#fff' : 'rgba(225,235,255,0.9)');
    c.save();
    if (anchored) {
      c.setLineDash([5, 4]);
      c.strokeStyle = col; c.lineWidth = 2;
      c.beginPath(); c.moveTo(x, RULER); c.lineTo(x, h); c.stroke();
      c.setLineDash([]);
      // bagliore sul bordo
      const gr = c.createLinearGradient(anchored < 0 ? 0 : w, 0, anchored < 0 ? 16 : w - 16, 0);
      gr.addColorStop(0, 'rgba(255,174,61,0.35)'); gr.addColorStop(1, 'rgba(255,174,61,0)');
      c.fillStyle = gr; c.fillRect(anchored < 0 ? 0 : w - 16, RULER, 16, h - RULER);
    } else {
      c.fillStyle = col;
      c.fillRect(Math.round(x) - (hot ? 1 : 0.5), RULER, hot ? 2 : 1, h - RULER);
    }
    // linguetta: START in alto, END in basso
    const txt = anchored ? (anchored < 0 ? '◀ ' + label : label + ' ▶') : label;
    c.font = '700 9px Bahnschrift, "Segoe UI", sans-serif';
    const tw = c.measureText(txt).width + 10, th = 15;
    const ty = isStart ? RULER + 4 : h - th - 10;
    let tx = isStart ? x : x - tw;
    if (anchored < 0) tx = x; if (anchored > 0) tx = x - tw;
    tx = Math.max(0, Math.min(w - tw, tx));
    roundRect(c, tx, ty, tw, th, 3);
    c.fillStyle = col; c.fill();
    c.fillStyle = '#0a0b0d'; c.textAlign = 'left';
    c.fillText(txt, tx + 5, ty + 11);
    c.restore();
    return { x, anchored, tx, ty, tw, th };
  }

  // ================================ EQ / SPETTRO ============================
  const F0 = 20, F1 = 20000, EQ_RANGE = 24;
  const SPEC_MAX = -12, SPEC_MIN = -108;
  const NPTS = 360;
  const freqs = new Float32Array(NPTS);
  const specXs = new Float32Array(NPTS), specYs = new Float32Array(NPTS);
  const SPEC_K = [0.15, 0.45, 0.8, 1, 0.8, 0.45, 0.15];
  for (let i = 0; i < NPTS; i++) freqs[i] = F0 * Math.pow(F1 / F0, i / (NPTS - 1));

  function eqGeom(w, h) {
    const bottom = h - 16;
    const zero = bottom * 0.5;
    const scale = bottom * 0.44 / EQ_RANGE;
    return {
      w, h, bottom, zero,
      fx: (f) => Math.log(f / F0) / Math.log(F1 / F0) * w,
      xf: (x) => F0 * Math.pow(F1 / F0, Math.max(0, Math.min(1, x / w))),
      y: (db) => zero - db * scale,
      ydb: (y) => (zero - y) / scale,
      sy: (db) => (SPEC_MAX - db) / (SPEC_MAX - SPEC_MIN) * bottom,
    };
  }

  // da spettro "per bin" (dB) a valori sui punti log, con inclinazione +4.5 dB/ottava
  function specToPoints(binsDb, sr, out) {
    const nb = binsDb.length, hz = sr / 2 / nb;
    for (let i = 0; i < NPTS; i++) {
      const f = freqs[i];
      const flo = i > 0 ? Math.sqrt(freqs[i - 1] * f) : f;
      const fhi = i < NPTS - 1 ? Math.sqrt(freqs[i + 1] * f) : f;
      let k0 = Math.floor(flo / hz), k1 = Math.ceil(fhi / hz);
      let p = 0, n = 0;
      if (k1 - k0 <= 1) {
        const kf = f / hz, k = Math.floor(kf), fr = kf - k;
        const fin = (v) => (v > -200 ? v : -200); // -Infinity (silenzio) / NaN -> -200
        const a = fin(binsDb[Math.min(nb - 1, k)]), b = fin(binsDb[Math.min(nb - 1, k + 1)]);
        out[i] = a + (b - a) * fr;
      } else {
        for (let k = k0; k < k1 && k < nb; k++) { p += Math.pow(10, binsDb[k] / 10); n++; }
        out[i] = n ? 10 * Math.log10(p / n + 1e-20) : -200;
      }
      if (f > sr / 2) out[i] = -200;
      out[i] += 4.5 * Math.log2(f / 1000);
      if (!(out[i] > -200)) out[i] = -200;
    }
    return out;
  }

  function drawEq(cv, S, ui, specPts, bandResp) {
    const { c, w, h } = fit(cv);
    scopeGrid(c, w, h, 22);
    const E = eqGeom(w, h);
    // griglia frequenze
    c.font = MONO; c.textAlign = 'center';
    const marks = [20, 30, 40, 50, 60, 70, 80, 90, 100, 200, 300, 400, 500, 600, 700, 800, 900, 1000, 2000, 3000, 4000, 5000, 6000, 7000, 8000, 9000, 10000, 20000];
    const labeled = { 50: '50', 100: '100', 200: '200', 500: '500', 1000: '1k', 2000: '2k', 5000: '5k', 10000: '10k' };
    for (const f of marks) {
      const x = Math.round(E.fx(f)) + 0.5;
      c.strokeStyle = labeled[f] ? 'rgba(255,255,255,0.09)' : 'rgba(255,255,255,0.035)';
      c.beginPath(); c.moveTo(x, 0); c.lineTo(x, E.bottom); c.stroke();
      if (labeled[f]) { c.fillStyle = 'rgba(255,255,255,0.4)'; c.fillText(labeled[f], x, h - 4); }
    }
    c.fillStyle = '#08090b'; c.fillRect(0, E.bottom, w, 1);
    // griglia dB (EQ)
    c.textAlign = 'right';
    for (const db of [-18, -12, -6, 6, 12, 18]) {
      const y = Math.round(E.y(db)) + 0.5;
      c.strokeStyle = 'rgba(255,255,255,0.05)';
      c.beginPath(); c.moveTo(0, y); c.lineTo(w, y); c.stroke();
      c.fillStyle = 'rgba(255,255,255,0.3)'; c.fillText((db > 0 ? '+' : '') + db, w - 4, y - 3);
    }

    // spettro (levigato: media gaussiana su ~1/12 di ottava + curve morbide)
    if (specPts) {
      for (let i = 0; i < NPTS; i++) {
        let acc = 0, wt = 0;
        for (let j = -3; j <= 3; j++) {
          const k = i + j; if (k < 0 || k >= NPTS) continue;
          const v = specPts[k] > -200 ? specPts[k] : -200;
          const ww = SPEC_K[j + 3]; acc += v * ww; wt += ww;
        }
        specXs[i] = E.fx(freqs[i]);
        specYs[i] = Math.min(E.bottom, Math.max(0, E.sy(acc / wt)));
      }
      c.beginPath();
      smoothLine(c, specXs, specYs, NPTS, true);
      c.save();
      c.lineTo(w, E.bottom); c.lineTo(0, E.bottom); c.closePath();
      const gr = c.createLinearGradient(0, 0, 0, E.bottom);
      gr.addColorStop(0, 'rgba(255,255,255,0.22)'); gr.addColorStop(1, 'rgba(255,255,255,0.02)');
      c.fillStyle = gr; c.fill();
      c.restore();
      c.beginPath();
      smoothLine(c, specXs, specYs, NPTS, true);
      c.lineJoin = 'round';
      c.strokeStyle = S.playing ? 'rgba(255,255,255,0.95)' : 'rgba(255,255,255,0.6)';
      c.lineWidth = 1.5; c.stroke();
    }

    // linea 0 dB EQ
    c.fillStyle = 'rgba(255,255,255,0.55)'; c.fillRect(0, Math.round(E.y(0)), w, 1);

    // curve EQ (solo bande attive)
    const anyOn = S.eq.hp.on || S.eq.bell.on || S.eq.lp.on;
    if (!anyOn) {
      c.fillStyle = 'rgba(255,255,255,0.32)'; c.font = SANS; c.textAlign = 'left';
      c.fillText('EQ IN BYPASS — accendi HIGH PASS · BELL · LOW PASS con le icone sotto lo schermo', 10, 16);
    }
    const handles = {};
    for (const band of ['hp', 'bell', 'lp']) {
      if (!S.eq[band].on || !bandResp[band]) continue;
      const r = bandResp[band];
      const hot = ui.eqHover === band || ui.eqDrag === band;
      c.beginPath();
      for (let i = 0; i < NPTS; i++) {
        const x = E.fx(freqs[i]), y = Math.min(E.bottom + 2, E.y(r[i]));
        i ? c.lineTo(x, y) : c.moveTo(x, y);
      }
      c.save();
      c.shadowColor = BLUE; c.shadowBlur = hot ? 14 : 8;
      c.strokeStyle = BLUE; c.lineWidth = hot ? 3 : 2.3; c.stroke();
      c.restore();
      // riempimento verso lo zero
      c.lineTo(w, E.y(0)); c.lineTo(0, E.y(0)); c.closePath();
      c.fillStyle = BLUE_SOFT + (hot ? '0.16)' : '0.09)'); c.fill();
      // maniglia
      const b = S.eq[band];
      const hx = E.fx(b.freq);
      const hy = band === 'bell' ? E.y(b.gain) : E.y(0);
      handles[band] = { x: hx, y: hy };
      c.beginPath(); c.arc(hx, hy, hot ? 8 : 6.5, 0, Math.PI * 2);
      c.fillStyle = hot ? '#fff' : BLUE; c.fill();
      c.lineWidth = 2; c.strokeStyle = '#04070c'; c.stroke();
      c.font = '700 9px Bahnschrift, "Segoe UI", sans-serif'; c.textAlign = 'center';
      c.fillStyle = BLUE;
      const lbl = band === 'hp' ? 'HP' : band === 'lp' ? 'LP' : 'BELL';
      c.fillText(lbl, hx, hy - 13);
      if (hot) {
        c.fillStyle = 'rgba(255,255,255,0.85)'; c.font = MONO;
        const info = band === 'bell' ? `${DSP.fmtHz(b.freq)}  ${b.gain > 0 ? '+' : ''}${b.gain.toFixed(1)} dB  Q ${b.q.toFixed(2)}`
          : `${DSP.fmtHz(b.freq)}  ${b.slope} dB/oct`;
        c.fillText(info, Math.max(70, Math.min(w - 70, hx)), hy + 22);
      }
    }
    return handles;
  }

  // ================================ METER ===================================
  function drawMeter(cv, lv) {
    const { c, w, h } = fit(cv);
    c.clearRect(0, 0, w, h);
    const N = 34, gap = 2.2, segH = (h - gap * (N - 1)) / N;
    const colW = (w - 4) / 2;
    const dbOf = (i) => -48 + (51 * i) / (N - 1); // -48 .. +3
    for (let ch = 0; ch < 2; ch++) {
      const x = ch * (colW + 4);
      const v = ch === 0 ? lv.l : lv.r, pk = ch === 0 ? lv.pl : lv.pr;
      for (let i = 0; i < N; i++) {
        const db = dbOf(i);
        const y = h - (i + 1) * segH - i * gap;
        const lit = v >= db;
        const isPeak = Math.abs(pk - db) < 51 / (N - 1) / 2 + 0.01 && pk > -48;
        let col;
        if (db > 0) col = lit || isPeak ? '#ff4d4d' : 'rgba(255,77,77,0.13)';
        else if (db > -6) col = lit || isPeak ? '#ffae3d' : 'rgba(255,255,255,0.08)';
        else col = lit || isPeak ? '#f2f4fa' : 'rgba(255,255,255,0.08)';
        c.fillStyle = col;
        roundRect(c, x + colW * 0.18, y, colW * 0.64, segH, Math.min(1.5, segH / 2));
        c.fill();
      }
    }
  }

  return { fit, drawOverview, drawZoom, drawEq, drawMeter, zoomGeom, eqGeom, specToPoints, freqs, NPTS, RULER, OV_BAR };
})();
