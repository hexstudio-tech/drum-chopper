// =====================================================================
//  Drum Chopper - logica dell'interfaccia
// =====================================================================
(function () {
  const $ = (id) => document.getElementById(id);
  const api = window.api || null; // presente solo nell'app desktop (Electron)
  const engine = new Engine();

  // ------------------------------- STATO -------------------------------
  const S = {
    chans: null, mip: null, len: 0, sr: 48000, fileId: 0, fileName: '',
    start: 0, end: 0, cursor: 0, viewStart: 0, viewEnd: 1,
    loop: false, playing: false,
    fadeIn: 0.5, fadeOut: 20, volDb: 0, gainLin: 1,
    sens: 50, preMs: 3, autoEnd: false, curTr: null,
    eq: {
      hp: { on: false, freq: 20, slope: 24 },
      bell: { on: false, freq: 1000, q: 1, gain: 0 },
      lp: { on: false, freq: 20000, slope: 24 },
    },
    trAll: [], activeTr: [],
    dir: '', name: 'KICK_DEEZ',
    armStart: false, // selezione appena cambiata: il prossimo play parte da START
  };
  const ui = { hover: null, drag: null, eqHover: null, eqDrag: null, ovBarHover: false, lastX: 0, lastY: 0 };
  const MIN_SEL = () => Math.round(S.sr * 0.001);

  // ---------------------- impostazioni salvate ------------------------
  const KEY = 'drumchopper.settings.v2';
  try {
    // dalla v1 si recupera tutto tranne l'EQ (che aveva default sbagliati)
    const old = JSON.parse(localStorage.getItem('drumchopper.settings.v1') || '{}');
    const saved = Object.assign({}, old, { eq: undefined }, JSON.parse(localStorage.getItem(KEY) || '{}'));
    for (const k of ['fadeIn', 'fadeOut', 'volDb', 'sens', 'preMs', 'autoEnd', 'dir', 'name', 'loop']) if (saved[k] !== undefined) S[k] = saved[k];
    if (saved.eq) for (const b of ['hp', 'bell', 'lp']) Object.assign(S.eq[b], saved.eq[b]);
  } catch (e) { }
  S.gainLin = DSP.dbToGain(S.volDb);
  let saveT = 0;
  function saveNow() {
    clearTimeout(saveT);
    const { fadeIn, fadeOut, volDb, sens, preMs, autoEnd, dir, name, loop, eq } = S;
    try { localStorage.setItem(KEY, JSON.stringify({ fadeIn, fadeOut, volDb, sens, preMs, autoEnd, dir, name, loop, eq })); } catch (e) { }
  }
  function save() { clearTimeout(saveT); saveT = setTimeout(saveNow, 300); }
  window.addEventListener('beforeunload', saveNow);

  // ------------------------------ MANOPOLE ------------------------------
  const fmtDb = (v) => (v <= -60 ? '−∞ dB' : (v > 0 ? '+' : '') + v.toFixed(1) + ' dB');
  const K = {};
  K.sens = new Knob($('kSens'), { label: 'SENS', min: 0, max: 100, value: S.sens, def: 50, size: 'sm', format: (v) => Math.round(v) + ' %', onChange: (v) => { S.sens = v; updateActiveTr(); save(); } });
  K.pre = new Knob($('kPre'), { label: 'PRE', min: 0, max: 30, value: S.preMs, def: 3, size: 'sm', scale: 'pow', pow: 2, format: DSP.fmtMs, onChange: (v) => {
    const old = S.preMs; S.preMs = v;
    // se START e' agganciato a un transiente, lo sposta col nuovo pre-roll
    if (S.curTr != null && Math.abs(S.start - (S.curTr - old * S.sr / 1000)) < 2) { S.start = Math.max(0, Math.round(S.curTr - v * S.sr / 1000)); syncSel(); }
    save();
  } });
  K.fadeIn = new Knob($('kFadeIn'), { label: 'START', min: 0, max: 500, value: S.fadeIn, def: 0.5, scale: 'pow', pow: 3, format: DSP.fmtMs, onChange: (v) => { S.fadeIn = v; syncSel(); } });
  K.fadeOut = new Knob($('kFadeOut'), { label: 'END', min: 0, max: 2000, value: S.fadeOut, def: 20, scale: 'pow', pow: 3, format: DSP.fmtMs, onChange: (v) => { S.fadeOut = v; syncSel(); } });
  K.vol = new Knob($('kVol'), { label: 'VOLUME', min: -60, max: 12, value: S.volDb, def: 0, size: 'lg', format: fmtDb, onChange: (v) => { S.volDb = v; S.gainLin = DSP.dbToGain(v); engine.setVolumeDb(v); save(); } });

  const slopeFmt = (v) => v + ' dB/oct';
  K.hpFreq = new Knob($('kHpFreq'), { label: 'FREQ', min: 20, max: 20000, value: S.eq.hp.freq, def: 20, scale: 'log', size: 'lg', format: DSP.fmtHz, onChange: (v) => setBand('hp', 'freq', v, true) });
  K.hpSlope = new Knob($('kHpSlope'), { label: 'SLOPE', steps: [12, 24, 36, 48], value: S.eq.hp.slope, def: 24, size: 'sm', format: slopeFmt, onChange: (v) => setBand('hp', 'slope', v, true) });
  K.bellFreq = new Knob($('kBellFreq'), { label: 'FREQ', min: 20, max: 20000, value: S.eq.bell.freq, def: 1000, scale: 'log', size: 'lg', format: DSP.fmtHz, onChange: (v) => setBand('bell', 'freq', v, true) });
  K.bellQ = new Knob($('kBellQ'), { label: 'Q', min: 0.1, max: 18, value: S.eq.bell.q, def: 1, scale: 'log', size: 'sm', format: (v) => v.toFixed(2), onChange: (v) => setBand('bell', 'q', v, true) });
  K.bellGain = new Knob($('kBellGain'), { label: 'dB', min: -24, max: 24, value: S.eq.bell.gain, def: 0, size: 'sm', bipolar: true, format: (v) => (v > 0 ? '+' : '') + v.toFixed(1) + ' dB', onChange: (v) => setBand('bell', 'gain', v, true) });
  K.lpFreq = new Knob($('kLpFreq'), { label: 'FREQ', min: 20, max: 20000, value: S.eq.lp.freq, def: 20000, scale: 'log', size: 'lg', format: DSP.fmtHz, onChange: (v) => setBand('lp', 'freq', v, true) });
  K.lpSlope = new Knob($('kLpSlope'), { label: 'SLOPE', steps: [12, 24, 36, 48], value: S.eq.lp.slope, def: 24, size: 'sm', format: slopeFmt, onChange: (v) => setBand('lp', 'slope', v, true) });
  const bandKnobs = { hp: { freq: K.hpFreq, slope: K.hpSlope }, bell: { freq: K.bellFreq, q: K.bellQ, gain: K.bellGain }, lp: { freq: K.lpFreq, slope: K.lpSlope } };

  function setBand(band, param, v, fromKnob) {
    S.eq[band][param] = v;
    if (!fromKnob) bandKnobs[band][param].set(v, true);
    engine.setEq(S.eq);
    scheduleStaticSpec();
    save();
  }
  function toggleBand(band) {
    S.eq[band].on = !S.eq[band].on;
    refreshBandUI();
    engine.setEq(S.eq);
    save();
  }
  function refreshBandUI() {
    for (const b of ['hp', 'bell', 'lp']) {
      document.querySelector(`.band-btn[data-band="${b}"]`).classList.toggle('on', S.eq[b].on);
      document.querySelector(`.led[data-led="${b}"]`).classList.toggle('on', S.eq[b].on);
    }
  }
  document.querySelectorAll('.band-btn').forEach((b) => b.addEventListener('click', () => toggleBand(b.dataset.band)));

  // --------------------------- PULSANTI ---------------------------------
  document.querySelectorAll('button').forEach((b) => b.addEventListener('mousedown', (e) => e.preventDefault())); // niente focus: la barra spaziatrice resta al play
  function flash(btn) { btn.classList.add('pressed'); setTimeout(() => btn.classList.remove('pressed'), 130); }

  $('btnPlay').addEventListener('click', togglePlay);
  $('btnLoop').addEventListener('click', toggleLoop);
  $('btnPrev').addEventListener('click', () => jump(-1));
  $('btnNext').addEventListener('click', () => jump(1));
  $('btnAutoEnd').addEventListener('click', () => { S.autoEnd = !S.autoEnd; $('btnAutoEnd').classList.toggle('on', S.autoEnd); flash($('btnAutoEnd')); syncSel(); });
  $('btnExport').addEventListener('click', doExport);
  $('btnOpen').addEventListener('click', openDialog);
  $('btnZoomIn').addEventListener('click', () => zoomAt(0.5, centerSample()));
  $('btnZoomOut').addEventListener('click', () => zoomAt(2, centerSample()));
  $('btnZoomSel').addEventListener('click', zoomToSel);
  $('clipLed').addEventListener('click', () => { meter.clip = false; });

  function togglePlay() {
    if (!S.chans) return;
    flash($('btnPlay'));
    if (engine.playing) { engine.pause(); S.cursor = engine.position(); S.armStart = S.autoEnd && !S.loop; S.playing = false; return; }
    let p = S.cursor;
    if (S.armStart) p = S.start; // selezione appena fatta: si parte da START
    if (S.loop && (p < S.start || p >= S.end)) p = S.start;
    if (S.autoEnd && !S.loop && p >= S.end - S.sr * 0.05 && p <= S.end + 1) p = S.start; // fermo su (o quasi) END: si riparte da START
    S.armStart = false;
    if (p >= S.len - 1) p = 0;
    S.cursor = p;
    engine.play(Math.round(p));
  }
  // fine automatica a END (AUTO END): cursore esattamente su END e prossimo play da START
  engine.onEnded = () => { if (window.__redraw) window.__redraw(); S.cursor = engine.position(); S.playing = false; if (S.autoEnd && !S.loop) S.armStart = true; };
  function toggleLoop() {
    S.loop = !S.loop;
    $('btnLoop').classList.toggle('on', S.loop);
    flash($('btnLoop'));
    syncSel(); save();
  }

  // ------------------------ SELEZIONE / CURSORE -------------------------
  let prevSel = '';
  function syncSel() {
    if (S.end < S.start) [S.start, S.end] = [S.end, S.start];
    S.start = Math.max(0, Math.min(S.len, Math.round(S.start)));
    S.end = Math.max(0, Math.min(S.len, Math.round(S.end)));
    const key = S.start + ':' + S.end;
    if (key !== prevSel) { prevSel = key; if (!engine.playing) S.armStart = true; }
    engine.setSelection(S.loop, S.start, S.end, S.fadeIn * S.sr / 1000, S.fadeOut * S.sr / 1000, S.autoEnd);
    $('ledFade').classList.toggle('on', S.fadeIn > 0 || S.fadeOut > 0);
    scheduleStaticSpec();
    save();
  }
  function seekTo(s) {
    S.armStart = false;
    S.cursor = Math.max(0, Math.min(S.len - 1, s));
    engine.seek(Math.round(S.cursor));
  }

  // ----------------------------- TRANSIENTI -----------------------------
  function updateActiveTr() {
    const th = 14 - S.sens / 100 * 12; // SENS 0% => servono 14 dB di salita, 100% => 2 dB
    S.activeTr = S.trAll.filter((t) => t.strength >= th).map((t) => t.pos);
    $('ledTr').classList.toggle('on', S.activeTr.length > 0);
  }
  function jump(dir) {
    flash($(dir > 0 ? 'btnNext' : 'btnPrev'));
    if (!S.chans) return;
    if (!S.activeTr.length) { status('NESSUN TRANSIENTE: ALZA "SENS"', 'warn'); return; }
    const pre = S.preMs * S.sr / 1000, eps = S.sr * 0.002;
    const ref = S.curTr != null && Math.abs(S.start - (S.curTr - pre)) < 2 ? S.curTr : S.start + pre;
    let t = null;
    if (dir > 0) t = S.activeTr.find((p) => p > ref + eps);
    else for (let i = S.activeTr.length - 1; i >= 0; i--) if (S.activeTr[i] < ref - eps) { t = S.activeTr[i]; break; }
    if (t == null) return;
    setToTransient(t);
    if (engine.playing) engine.seek(S.start);
  }
  function setToTransient(t) {
    const pre = S.preMs * S.sr / 1000, eps = S.sr * 0.002;
    const len = Math.max(MIN_SEL(), S.end - S.start);
    S.curTr = t;
    S.start = Math.max(0, Math.round(t - pre));
    if (S.autoEnd) {
      const nx = S.activeTr.find((p) => p > t + eps);
      S.end = nx ? Math.max(S.start + MIN_SEL(), Math.round(nx - pre)) : S.len;
    } else S.end = Math.min(S.len, S.start + len);
    S.cursor = S.start;
    engine.seek(S.start);
    ensureVisible(S.start, S.end);
    syncSel();
  }

  // -------------------------------- VISTA ------------------------------
  function clampView() {
    let span = S.viewEnd - S.viewStart;
    const minSpan = 24;
    if (span < minSpan) span = minSpan;
    if (span > S.len) span = S.len;
    if (S.viewStart < 0) S.viewStart = 0;
    if (S.viewStart + span > S.len) S.viewStart = S.len - span;
    S.viewEnd = S.viewStart + span;
  }
  function zoomAt(factor, anchor) {
    if (!S.chans) return;
    const span = S.viewEnd - S.viewStart;
    const ns = Math.max(24, Math.min(S.len, span * factor));
    S.viewStart = anchor - (anchor - S.viewStart) * ns / span;
    S.viewEnd = S.viewStart + ns;
    clampView();
  }
  function centerSample() {
    const c = S.cursor;
    return c >= S.viewStart && c <= S.viewEnd ? c : (S.viewStart + S.viewEnd) / 2;
  }
  function zoomToSel() {
    if (!S.chans) return;
    const l = Math.max(MIN_SEL(), S.end - S.start);
    S.viewStart = S.start - l * 0.12; S.viewEnd = S.end + l * 0.12;
    clampView();
  }
  function ensureVisible(a, b) {
    let span = S.viewEnd - S.viewStart;
    if (b - a > span * 0.85) span = (b - a) * 1.35;
    if (a < S.viewStart || b > S.viewEnd || span !== S.viewEnd - S.viewStart) {
      S.viewStart = a - span * 0.2; S.viewEnd = S.viewStart + span;
      clampView();
    }
  }

  // ------------------------- WAVEFORM ZOOMATA (mouse) -------------------
  const cvZoom = $('cvZoom');
  const zX = (s) => (s - S.viewStart) / (S.viewEnd - S.viewStart) * cvZoom.clientWidth;
  const zS = (x) => S.viewStart + x / cvZoom.clientWidth * (S.viewEnd - S.viewStart);
  const local = (e, el) => { const r = el.getBoundingClientRect(); return { x: e.clientX - r.left, y: e.clientY - r.top, w: r.width, h: r.height }; };

  function hitZoom(x, y, w, h) {
    if (y < Views.RULER) return 'cursor';
    const cl = (v) => Math.max(1, Math.min(w - 1, v));
    const sx = cl(zX(S.start)), ex = cl(zX(S.end));
    const tol = 7;
    // linguette: START in alto (a destra della linea), END in basso (a sinistra)
    if (y >= Views.RULER + 2 && y <= Views.RULER + 21 && x >= sx - 4 && x <= sx + 56) return 'start';
    if (y >= h - 27 && y <= h - 8 && x >= ex - 52 && x <= ex + 4) return 'end';
    const dS = Math.abs(x - sx), dE = Math.abs(x - ex);
    if (dS <= tol && dE <= tol) return y < h / 2 ? 'start' : 'end';
    if (dS <= tol) return 'start';
    if (dE <= tol) return 'end';
    const cx = zX(S.cursor);
    if (Math.abs(x - cx) <= 4) return 'cursor';
    return 'pending';
  }
  const cursorCss = { cursor: 'col-resize', start: 'ew-resize', end: 'ew-resize', pending: 'crosshair', pan: 'grabbing' };

  cvZoom.addEventListener('pointerdown', (e) => {
    if (!S.chans) { openDialog(); return; }
    const p = local(e, cvZoom);
    cvZoom.setPointerCapture(e.pointerId);
    ui.lastX = p.x; ui.lastY = p.y;
    if (e.button === 1 || e.altKey) { ui.drag = 'pan'; ui.panS = zS(p.x); cvZoom.style.cursor = 'grabbing'; return; }
    ui.drag = hitZoom(p.x, p.y, p.w, p.h);
    ui.downX = p.x; ui.downS = Math.max(0, Math.min(S.len, zS(p.x)));
    if (ui.drag === 'cursor') seekTo(ui.downS);
    if (ui.drag === 'start' || ui.drag === 'end') S.curTr = null;
  });
  cvZoom.addEventListener('pointermove', (e) => {
    const p = local(e, cvZoom);
    ui.lastX = p.x; ui.lastY = p.y;
    if (!S.chans) return;
    if (!ui.drag) {
      ui.hover = hitZoom(p.x, p.y, p.w, p.h);
      cvZoom.style.cursor = cursorCss[ui.hover] || 'default';
      return;
    }
    applyZoomDrag(p.x);
  });
  function applyZoomDrag(x) {
    const s = Math.max(0, Math.min(S.len, zS(x)));
    switch (ui.drag) {
      case 'cursor': seekTo(s); break;
      case 'start': S.start = Math.min(s, S.end - MIN_SEL()); syncSel(); break;
      case 'end': S.end = Math.max(s, S.start + MIN_SEL()); syncSel(); break;
      case 'pan': {
        const span = S.viewEnd - S.viewStart;
        S.viewStart = ui.panS - x / cvZoom.clientWidth * span; S.viewEnd = S.viewStart + span; clampView();
        break;
      }
      case 'pending':
        if (Math.abs(x - ui.downX) < 4) break;
        ui.drag = 'select'; S.curTr = null;
      // fallthrough
      case 'select': {
        const a = Math.min(ui.downS, s), b = Math.max(ui.downS, s);
        S.start = a; S.end = Math.max(b, a + MIN_SEL()); syncSel();
        break;
      }
    }
  }
  // selezione disegnata a mano: START si aggancia al primo transiente al suo interno,
  // END si sposta della stessa quantita' (la lunghezza disegnata resta uguale)
  function snapSelection() {
    const pre = Math.round(S.preMs * S.sr / 1000);
    const t = S.activeTr.find((p) => p >= S.start && p < S.end);
    if (t == null) return;
    const len = S.end - S.start;
    S.curTr = t;
    S.start = Math.max(0, t - pre);
    S.end = Math.min(S.len, S.start + len);
    syncSel();
  }
  const endZoomDrag = () => {
    if (ui.drag === 'pending') seekTo(ui.downS); // semplice clic = sposta il cursore
    if (ui.drag === 'select') snapSelection();
    ui.drag = null;
    cvZoom.style.cursor = cursorCss[ui.hover] || 'default';
  };
  cvZoom.addEventListener('pointerup', endZoomDrag);
  cvZoom.addEventListener('pointercancel', endZoomDrag);
  cvZoom.addEventListener('pointerleave', () => { if (!ui.drag) ui.hover = null; });
  cvZoom.addEventListener('wheel', (e) => {
    if (!S.chans) return;
    e.preventDefault();
    const p = local(e, cvZoom);
    if (e.shiftKey || Math.abs(e.deltaX) > Math.abs(e.deltaY)) {
      const span = S.viewEnd - S.viewStart;
      const d = (e.shiftKey ? e.deltaY : e.deltaX) / cvZoom.clientWidth * span;
      S.viewStart += d; S.viewEnd += d; clampView();
    } else zoomAt(Math.exp(e.deltaY * 0.0018), zS(p.x));
  }, { passive: false });

  // ------------------------------ OVERVIEW (mouse) ----------------------
  const cvOv = $('cvOverview');
  cvOv.addEventListener('pointerdown', (e) => {
    if (!S.chans) { openDialog(); return; }
    const p = local(e, cvOv);
    cvOv.setPointerCapture(e.pointerId);
    const s = p.x / p.w * S.len;
    if (p.y >= p.h - Views.OV_BAR) {
      ui.drag = 'ovbar';
      if (s < S.viewStart || s > S.viewEnd) { const span = S.viewEnd - S.viewStart; S.viewStart = s - span / 2; S.viewEnd = s + span / 2; clampView(); }
      ui.ovOff = s - S.viewStart;
    } else {
      ui.drag = 'ovseek';
      ovSeek(s);
    }
  });
  function ovSeek(s) {
    seekTo(s);
    if (S.cursor < S.viewStart || S.cursor > S.viewEnd) {
      const span = S.viewEnd - S.viewStart; S.viewStart = S.cursor - span / 2; S.viewEnd = S.viewStart + span; clampView();
    }
  }
  cvOv.addEventListener('pointermove', (e) => {
    const p = local(e, cvOv);
    ui.ovBarHover = p.y >= p.h - Views.OV_BAR;
    cvOv.style.cursor = ui.ovBarHover ? 'grab' : 'col-resize';
    if (!S.chans) return;
    const s = Math.max(0, Math.min(S.len, p.x / p.w * S.len));
    if (ui.drag === 'ovseek') ovSeek(s);
    else if (ui.drag === 'ovbar') { const span = S.viewEnd - S.viewStart; S.viewStart = s - ui.ovOff; S.viewEnd = S.viewStart + span; clampView(); }
  });
  const endOv = () => { if (ui.drag === 'ovseek' || ui.drag === 'ovbar') ui.drag = null; };
  cvOv.addEventListener('pointerup', endOv);
  cvOv.addEventListener('pointercancel', endOv);
  cvOv.addEventListener('pointerleave', () => { ui.ovBarHover = false; });
  cvOv.addEventListener('wheel', (e) => {
    if (!S.chans) return; e.preventDefault();
    const p = local(e, cvOv);
    zoomAt(Math.exp(e.deltaY * 0.0018), p.x / p.w * S.len);
  }, { passive: false });

  // ------------------------------ EQ (mouse) ----------------------------
  const cvEq = $('cvEq');
  let eqHandles = {};
  function pickBand(x, y) {
    let best = null, bd = 1e9;
    for (const b of ['hp', 'bell', 'lp']) {
      if (!S.eq[b].on || !eqHandles[b]) continue;
      const h = eqHandles[b];
      const d = b === 'bell' ? Math.hypot(x - h.x, (y - h.y) * 0.6) : Math.abs(x - h.x) + 12;
      if (d < bd) { bd = d; best = b; }
    }
    return best;
  }
  cvEq.addEventListener('pointerdown', (e) => {
    const p = local(e, cvEq);
    const b = pickBand(p.x, p.y);
    if (!b) return;
    cvEq.setPointerCapture(e.pointerId);
    ui.eqDrag = b;
    const h = eqHandles[b];
    ui.eqOff = { x: p.x - h.x, y: p.y - h.y };
  });
  cvEq.addEventListener('pointermove', (e) => {
    const p = local(e, cvEq);
    if (!ui.eqDrag) { ui.eqHover = pickBand(p.x, p.y); cvEq.style.cursor = ui.eqHover ? (ui.eqHover === 'bell' ? 'move' : 'ew-resize') : 'default'; return; }
    const E = Views.eqGeom(p.w, p.h);
    const b = ui.eqDrag;
    const f = Math.max(20, Math.min(20000, E.xf(p.x - ui.eqOff.x)));
    setBand(b, 'freq', f);
    if (b === 'bell') setBand('bell', 'gain', Math.max(-24, Math.min(24, E.ydb(p.y - ui.eqOff.y))));
  });
  const endEq = () => { ui.eqDrag = null; };
  cvEq.addEventListener('pointerup', endEq);
  cvEq.addEventListener('pointercancel', endEq);
  cvEq.addEventListener('pointerleave', () => { if (!ui.eqDrag) ui.eqHover = null; });
  cvEq.addEventListener('dblclick', (e) => {
    const p = local(e, cvEq);
    if (pickBand(p.x, p.y) === 'bell') setBand('bell', 'gain', 0);
  });
  cvEq.addEventListener('wheel', (e) => {
    const p = local(e, cvEq);
    const b = pickBand(p.x, p.y);
    if (!b) return;
    e.preventDefault();
    const up = e.deltaY < 0;
    if (b === 'bell') setBand('bell', 'q', Math.max(0.1, Math.min(18, S.eq.bell.q * (up ? 1.12 : 1 / 1.12))));
    else {
      const steps = [12, 24, 36, 48];
      const i = steps.indexOf(S.eq[b].slope) + (up ? 1 : -1);
      if (i >= 0 && i < steps.length) setBand(b, 'slope', steps[i]);
    }
  }, { passive: false });

  // ------------------------------ FILE ----------------------------------
  async function openDialog() {
    if (api) {
      const r = await api.openAudio();
      if (r) loadFile(r.name, r.data.buffer.slice(r.data.byteOffset, r.data.byteOffset + r.data.byteLength));
    } else $('fileInput').click();
  }
  $('fileInput').addEventListener('change', async (e) => {
    const f = e.target.files[0];
    if (f) loadFile(f.name, await f.arrayBuffer());
    e.target.value = '';
  });

  // drag & drop ovunque nella finestra
  let dragDepth = 0;
  const overlay = $('dropOverlay');
  window.addEventListener('dragenter', (e) => { e.preventDefault(); dragDepth++; overlay.classList.add('show'); });
  window.addEventListener('dragover', (e) => { e.preventDefault(); e.dataTransfer.dropEffect = 'copy'; });
  window.addEventListener('dragleave', (e) => { e.preventDefault(); if (--dragDepth <= 0) { dragDepth = 0; overlay.classList.remove('show'); } });
  window.addEventListener('drop', async (e) => {
    e.preventDefault(); dragDepth = 0; overlay.classList.remove('show');
    const f = e.dataTransfer.files && e.dataTransfer.files[0];
    if (!f) return;
    if (!/\.(wav|mp3|flac|aiff?|ogg|m4a)$/i.test(f.name)) { status('FORMATO NON SUPPORTATO: ' + f.name, 'err'); return; }
    loadFile(f.name, await f.arrayBuffer());
  });

  async function loadFile(name, ab) {
    try {
      status('CARICAMENTO ' + name + ' …');
      if (engine.ctx && engine.playing) engine.pause();
      const sr = DSP.sniffSampleRate(ab) || 48000;
      await engine.setup(sr);
      const buf = await engine.ctx.decodeAudioData(ab.slice(0));
      const nch = Math.min(2, buf.numberOfChannels);
      const chans = [];
      for (let c = 0; c < nch; c++) chans.push(buf.getChannelData(c));
      S.chans = chans; S.sr = buf.sampleRate; S.len = buf.length; S.fileName = name;
      S.mip = DSP.buildMipmap(chans);
      S.fileId++;
      engine.load(chans);
      engine.setVolumeDb(S.volDb);
      engine.setEq(S.eq);
      S.trAll = DSP.detectTransients(chans, S.sr);
      updateActiveTr();
      // vista iniziale: primi 8 secondi, selezione sul primo colpo
      S.viewStart = 0; S.viewEnd = Math.min(S.len, S.sr * 3);
      S.start = 0; S.end = Math.min(S.len, Math.round(S.sr * 0.4));
      S.curTr = null;
      if (S.activeTr.length) setToTransient(S.activeTr[0]); else { S.cursor = 0; syncSel(); }
      if (!S.activeTr.length || S.end - S.start < S.sr * 0.05) S.end = Math.min(S.len, S.start + Math.round(S.sr * 0.4));
      syncSel();
      const dur = S.len / S.sr;
      $('fileName').textContent = name;
      $('fileInfo').textContent = `${Math.floor(dur / 60)}:${String(Math.floor(dur % 60)).padStart(2, '0')}  ·  ${(S.sr / 1000).toFixed(1)} kHz  ·  ${nch === 2 ? 'STEREO' : 'MONO'}  ·  ${S.activeTr.length} COLPI`;
      status('CARICATO: ' + name);
      needDraw = true;
    } catch (err) {
      console.error(err);
      status('IMPOSSIBILE LEGGERE IL FILE: ' + (err.message || err), 'err');
    }
  }

  // ------------------------------ EXPORT --------------------------------
  const inPath = $('inPath'), inName = $('inName');
  inName.value = S.name;
  inName.addEventListener('input', () => { S.name = inName.value; save(); });
  inName.addEventListener('keydown', (e) => { if (e.key === 'Enter') doExport(); });
  let dirT = 0;
  inPath.addEventListener('input', () => { S.dir = inPath.value; save(); clearTimeout(dirT); dirT = setTimeout(checkDir, 250); });
  $('btnFolder').addEventListener('click', async () => {
    if (!api) { status('NEL BROWSER IL FILE VA IN "DOWNLOAD"', 'warn'); return; }
    const d = await api.pickFolder(S.dir);
    if (d) { S.dir = d; inPath.value = d; saveNow(); checkDir(); }
  });
  async function checkDir() {
    const led = $('ledPath');
    led.className = 'led';
    if (!api) { led.title = 'Modalità browser'; return; }
    const st = await api.dirStatus(S.dir.trim());
    led.classList.add(st === 'exists' ? 'on' : st === 'missing' ? 'warn' : 'err');
    led.title = st === 'exists' ? 'La cartella esiste' : st === 'missing' ? 'La cartella non esiste: verrà creata al primo export' : 'Percorso non valido';
  }

  let lastSaved = null;
  async function doExport() {
    const btn = $('btnExport');
    flash(btn);
    if (!S.chans) { status('CARICA PRIMA UN FILE AUDIO', 'warn'); return; }
    if (S.end - S.start < MIN_SEL()) { status('SELEZIONE TROPPO CORTA', 'warn'); return; }
    btn.classList.add('busy');
    try {
      const r = await engine.renderSelection(S.start, S.end, S.fadeIn, S.fadeOut);
      const bytes = DSP.encodeWav(r.chans, r.sr, 24);
      const peakDb = 20 * Math.log10(r.peak || 1e-9);
      const clipNote = r.peak > 1 ? `  ⚠ CLIP +${peakDb.toFixed(1)} dB` : '';
      const name = (inName.value.trim() || 'sample').replace(/\.wav$/i, '');
      if (api) {
        const res = await api.saveWav(S.dir.trim(), name, bytes);
        if (!res.ok) { status('ERRORE: ' + res.error, 'err'); return; }
        lastSaved = res.path;
        status('✓ SALVATO  ' + res.path + clipNote + '   (clic = mostra nella cartella)', r.peak > 1 ? 'warn' : 'ok');
        checkDir();
      } else {
        const a = document.createElement('a');
        a.href = URL.createObjectURL(new Blob([bytes], { type: 'audio/wav' }));
        a.download = name + '.wav'; a.click();
        setTimeout(() => URL.revokeObjectURL(a.href), 5000);
        status('✓ SCARICATO  ' + name + '.wav' + clipNote, 'ok');
      }
      $('ledExport').classList.add('on'); setTimeout(() => $('ledExport').classList.remove('on'), 900);
      saveNow();
    } catch (err) {
      console.error(err);
      status('ERRORE EXPORT: ' + (err.message || err), 'err');
    } finally { btn.classList.remove('busy'); }
  }
  $('status').addEventListener('click', () => { if (lastSaved && api) api.reveal(lastSaved); });

  function status(msg, kind) {
    const el = $('status');
    el.textContent = msg;
    el.className = 'status lcd' + (kind ? ' ' + kind : '');
  }

  // ------------------------------ TASTIERA ------------------------------
  document.addEventListener('keydown', (e) => {
    const inField = e.target.tagName === 'INPUT';
    if (e.ctrlKey || e.metaKey) {
      const k = e.key.toLowerCase();
      if (k === 'e') { e.preventDefault(); doExport(); }
      else if (k === 'o') { e.preventDefault(); openDialog(); }
      return; // Ctrl+V / Ctrl+C ecc. restano normali nei campi testo
    }
    if (inField) { if (e.key === 'Escape') e.target.blur(); return; }
    switch (e.key) {
      case ' ': e.preventDefault(); togglePlay(); break;
      case 'ArrowRight': e.preventDefault(); jump(1); break;
      case 'ArrowLeft': e.preventDefault(); jump(-1); break;
      case 'l': case 'L': toggleLoop(); break;
      case 'z': case 'Z': zoomToSel(); break;
      case '+': case '=': zoomAt(0.5, centerSample()); break;
      case '-': case '_': zoomAt(2, centerSample()); break;
      case 'Home': seekTo(S.start); ensureVisible(S.start, S.start + 1); break;
      case 'End': seekTo(S.end); ensureVisible(S.end - 1, S.end); break;
    }
  });

  // ------------------------------ SPETTRO -------------------------------
  const NP = Views.NPTS;
  const specDisp = new Float32Array(NP).fill(-200);
  const specLive = new Float32Array(NP);
  let staticPts = null, staticT = 0;
  function scheduleStaticSpec() {
    clearTimeout(staticT);
    staticT = setTimeout(() => {
      if (!S.chans || S.end - S.start < 64) { staticPts = null; return; }
      const bins = DSP.segmentSpectrum(S.chans, S.start, Math.min(S.end, S.start + S.sr * 3), 8192);
      staticPts = Views.specToPoints(bins, S.sr, new Float32Array(NP));
    }, 120);
  }

  // ------------------------------ METER ---------------------------------
  const meter = { l: -100, r: -100, pl: -100, pr: -100, hl: 0, hr: 0, clip: false };
  function updateMeter() {
    if (!engine.anL) return;
    const now = performance.now();
    for (const [an, buf, k, pk, hk] of [[engine.anL, engine.tdL, 'l', 'pl', 'hl'], [engine.anR, engine.tdR, 'r', 'pr', 'hr']]) {
      an.getFloatTimeDomainData(buf);
      let p = 0; for (let i = 0; i < buf.length; i++) { const a = Math.abs(buf[i]); if (a > p) p = a; }
      if (p > 1) meter.clip = true;
      const db = 20 * Math.log10(p + 1e-9);
      meter[k] = Math.max(db, meter[k] - 1.2);
      if (db >= meter[pk]) { meter[pk] = db; meter[hk] = now; }
      else if (now - meter[hk] > 1200) meter[pk] -= 1.5;
    }
    $('clipLed').classList.toggle('on', meter.clip);
  }

  // ------------------------------ LOOP DI DISEGNO -----------------------
  const roPos = $('roPos'), roStart = $('roStart'), roEnd = $('roEnd'), roLen = $('roLen');
  let lastRo = '', lastPlayUi = null;
  // Si ridisegna solo quando serve: durante il play, mentre si usa il mouse/tastiera,
  // mentre lo spettro o il meter si stanno muovendo. Da fermi la CPU resta a riposo.
  let lastInput = performance.now(), needDraw = true, meterLive = true, bandCache = null;
  const poke = () => { lastInput = performance.now(); };
  for (const t of ['pointerdown', 'pointermove', 'pointerup', 'wheel', 'keydown', 'keyup', 'dragover', 'drop']) window.addEventListener(t, poke, { capture: true, passive: true });
  window.addEventListener('resize', () => { poke(); needDraw = true; });
  window.__redraw = () => { needDraw = true; };
  function frame() {
    const now = performance.now();
    const interacting = now - lastInput < 450 || !!ui.drag || !!ui.eqDrag;
    if (engine.ctx && S.chans) {
      S.playing = engine.playing;
      if (S.playing && ui.drag !== 'cursor' && ui.drag !== 'ovseek') S.cursor = engine.position();
      // auto-scroll mentre si trascina vicino ai bordi
      if (['start', 'end', 'select', 'cursor'].includes(ui.drag)) {
        const w = cvZoom.clientWidth, span = S.viewEnd - S.viewStart;
        let d = 0;
        if (ui.lastX < 12) d = -(12 - ui.lastX) / w * span * 0.15;
        else if (ui.lastX > w - 12) d = (ui.lastX - (w - 12)) / w * span * 0.15;
        if (d) { S.viewStart += d; S.viewEnd += d; clampView(); applyZoomDrag(ui.lastX); }
      }
      // segui il cursore durante la riproduzione
      if (S.playing && !ui.drag && (S.cursor > S.viewEnd || S.cursor < S.viewStart)) {
        const span = S.viewEnd - S.viewStart; S.viewStart = S.cursor - span * 0.08; S.viewEnd = S.viewStart + span; clampView();
      }
    }
    const active = S.playing || interacting || needDraw;
    if (active) {
      Views.drawOverview(cvOv, S, ui);
      Views.drawZoom(cvZoom, S, ui);
    }

    // spettro: live quando suona, altrimenti quello della selezione (con EQ e volume applicati)
    if (active || !bandCache) {
      bandCache = {};
      for (const b of ['hp', 'bell', 'lp']) if (S.eq[b].on) bandCache[b] = engine.bandResponse(b, Views.freqs);
    }
    const bandResp = bandCache;
    let moving = 0;
    if (engine.ctx && S.playing) {
      engine.anSpec.getFloatFrequencyData(engine.specBuf);
      const target = Views.specToPoints(engine.specBuf, engine.ctx.sampleRate, specLive);
      for (let i = 0; i < NP; i++) specDisp[i] = Math.max(target[i], specDisp[i] - 1.6);
      moving = 1;
    } else if (staticPts) {
      for (let i = 0; i < NP; i++) {
        let t = staticPts[i] + S.volDb;
        for (const b in bandResp) t += bandResp[b][i];
        const d = (t - specDisp[i]) * 0.22;
        specDisp[i] += d;
        if (Math.abs(d) > moving) moving = Math.abs(d);
      }
    } else for (let i = 0; i < NP; i++) if (specDisp[i] > -200) { specDisp[i] -= 1.5; moving = 1; }
    for (let i = 0; i < NP; i++) if (!(specDisp[i] > -200)) specDisp[i] = -200; // mai valori non validi
    if (active || moving > 0.01) eqHandles = Views.drawEq(cvEq, S, ui, S.chans ? specDisp : null, bandResp);

    // meter: solo finche' c'e' qualcosa da mostrare
    if (S.playing || meterLive || needDraw) {
      updateMeter();
      Views.drawMeter($('cvMeter'), meter);
      meterLive = S.playing || Math.max(meter.l, meter.r, meter.pl, meter.pr) > -60;
    }
    needDraw = false;

    // display numerici
    const ro = `${Math.round(S.cursor)}|${S.start}|${S.end}`;
    if (ro !== lastRo) {
      lastRo = ro;
      roPos.textContent = DSP.fmtTime(S.cursor, S.sr);
      roStart.textContent = DSP.fmtTime(S.start, S.sr);
      roEnd.textContent = DSP.fmtTime(S.end, S.sr);
      const ms = (S.end - S.start) / S.sr * 1000;
      roLen.textContent = ms < 10000 ? (ms < 100 ? ms.toFixed(1) : Math.round(ms)) + ' ms' : (ms / 1000).toFixed(2) + ' s';
    }
    if (lastPlayUi !== S.playing) {
      lastPlayUi = S.playing;
      $('btnPlay').classList.toggle('playing', S.playing);
      $('ledPlay').classList.toggle('on', S.playing);
      if (S.playing) meterLive = true;
    }
    requestAnimationFrame(frame);
  }

  // ------------------------------ AVVIO ---------------------------------
  async function init() {
    $('btnLoop').classList.toggle('on', S.loop);
    $('btnAutoEnd').classList.toggle('on', S.autoEnd);
    refreshBandUI();
    $('ledFade').classList.toggle('on', S.fadeIn > 0 || S.fadeOut > 0);
    if (api) {
      if (!S.dir) S.dir = await api.defaultDir();
      inPath.value = S.dir;
      checkDir();
    } else {
      inPath.value = S.dir || '';
      inPath.placeholder = 'modalità browser: il file va nella cartella Download';
      document.body.classList.add('browser-mode');
    }
    await engine.setup(48000);
    engine.setVolumeDb(S.volDb);
    engine.setEq(S.eq);
    requestAnimationFrame(frame);
  }
  init();

  // per i test
  window.__chop = { S, engine, loadFile };
})();
