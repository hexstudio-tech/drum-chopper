// =====================================================================
//  Motore audio
//  Player (AudioWorklet) -> HP x N -> BELL -> LP x N -> VOLUME -> uscita
//                                                       \-> analizzatori
// =====================================================================
const PLAYER_WORKLET = `
class ChopPlayer extends AudioWorkletProcessor {
  constructor() {
    super();
    this.ch = null; this.len = 0; this.pos = 0; this.playing = false;
    this.loop = false; this.stop = false; this.s = 0; this.e = 0; this.fi = 0; this.fo = 0;
    this.wasIn = false; this.blk = 0; this.stopRamp = 0;
    this.port.onmessage = (ev) => this.msg(ev.data);
  }
  msg(d) {
    if (d.type === 'load') { this.ch = d.ch; this.len = d.ch[0].length; this.pos = 0; this.playing = false; }
    else if (d.type === 'play') { if (d.pos != null) this.pos = d.pos; this.playing = true; this.stopRamp = 0; this.wasIn = this.inSel(this.pos); }
    else if (d.type === 'pause') { if (this.playing) this.stopRamp = 256; }
    else if (d.type === 'seek') { this.pos = Math.max(0, Math.min(this.len - 1, d.pos | 0)); this.wasIn = this.inSel(this.pos); }
    else if (d.type === 'sel') { this.loop = d.loop; this.stop = !!d.stop; this.s = d.s; this.e = d.e; this.fi = d.fi; this.fo = d.fo; this.wasIn = this.inSel(this.pos); }
    this.report();
  }
  inSel(p) { return p >= this.s && p < this.e; }
  report(ended) { this.port.postMessage({ pos: this.pos, playing: this.playing, t: currentTime, ended: !!ended }); }
  process(inputs, outputs) {
    const out = outputs[0];
    const oL = out[0], oR = out[1] || out[0];
    if (!this.ch || !this.playing) return true;
    const L = this.ch[0], R = this.ch[1] || this.ch[0];
    const n = oL.length;
    let p = this.pos, ended = false;
    const loopOk = this.loop && this.e - this.s > 16;
    const stopOk = !loopOk && this.stop && this.e - this.s > 16;
    const shaped = loopOk || stopOk;
    for (let i = 0; i < n; i++) {
      if (loopOk && this.wasIn && p >= this.e) p = this.s;
      if (stopOk && this.wasIn && p >= this.e) { this.playing = false; ended = true; p = this.e; break; }
      if (p >= this.len) {
        if (loopOk && this.s < this.len) { p = this.s; }
        else { this.playing = false; ended = true; p = this.len - 1; break; }
      }
      const inside = p >= this.s && p < this.e;
      this.wasIn = inside;
      let g = 1;
      if (shaped && inside) {
        const a = p - this.s, b = this.e - p;
        if (this.fi > 0 && a < this.fi) g *= Math.sin((a / this.fi) * 1.5707963);
        if (this.fo > 0 && b < this.fo) g *= Math.sin((b / this.fo) * 1.5707963);
      }
      if (this.stopRamp > 0) {
        g *= this.stopRamp / 256;
        if (--this.stopRamp === 0) { this.playing = false; oL[i] = L[p] * g; oR[i] = R[p] * g; p++; break; }
      }
      oL[i] = L[p] * g; oR[i] = R[p] * g;
      p++;
    }
    this.pos = p;
    if (ended || !this.playing || ++this.blk % 4 === 0) this.report(ended);
    return true;
  }
}
registerProcessor('chop-player', ChopPlayer);
`;

class Engine {
  constructor() {
    this.ctx = null;
    this.rep = { pos: 0, t: 0, playing: false };
    this.onEnded = null;
    this.eq = null;
    this.vol = 1;
    this.sel = { loop: false, stop: false, s: 0, e: 0, fi: 0, fo: 0 };
  }

  async setup(sr) {
    if (this.ctx && this.ctx.sampleRate === sr) return;
    if (this.ctx) { try { await this.ctx.close(); } catch (e) { } }
    let ctx;
    try { ctx = new AudioContext({ sampleRate: sr, latencyHint: 'interactive' }); }
    catch (e) { ctx = new AudioContext({ latencyHint: 'interactive' }); }
    this.ctx = ctx;
    const url = URL.createObjectURL(new Blob([PLAYER_WORKLET], { type: 'application/javascript' }));
    await ctx.audioWorklet.addModule(url);
    URL.revokeObjectURL(url);

    this.node = new AudioWorkletNode(ctx, 'chop-player', { numberOfInputs: 0, numberOfOutputs: 1, outputChannelCount: [2] });
    this.node.port.onmessage = (ev) => {
      const d = ev.data;
      this.rep = { pos: d.pos, t: d.t, playing: d.playing };
      if (d.ended) { this._idleSuspend(); if (this.onEnded) this.onEnded(); }
    };
    this.hp = [0, 1, 2, 3].map(() => { const f = ctx.createBiquadFilter(); f.type = 'highpass'; return f; });
    this.lp = [0, 1, 2, 3].map(() => { const f = ctx.createBiquadFilter(); f.type = 'lowpass'; return f; });
    this.bell = ctx.createBiquadFilter(); this.bell.type = 'peaking';
    this.gain = ctx.createGain();
    this.anSpec = ctx.createAnalyser(); this.anSpec.fftSize = 8192; this.anSpec.smoothingTimeConstant = 0.6;
    this.anSpec.minDecibels = -140; this.anSpec.maxDecibels = 10;
    this.split = ctx.createChannelSplitter(2);
    this.anL = ctx.createAnalyser(); this.anL.fftSize = 1024;
    this.anR = ctx.createAnalyser(); this.anR.fftSize = 1024;
    this.gain.connect(ctx.destination);
    this.gain.connect(this.anSpec);
    this.gain.connect(this.split);
    this.split.connect(this.anL, 0); this.split.connect(this.anR, 1);
    this.specBuf = new Float32Array(this.anSpec.frequencyBinCount);
    this.tdL = new Float32Array(this.anL.fftSize); this.tdR = new Float32Array(this.anR.fftSize);
    this.gain.gain.value = this.vol;
    this._chainKey = null;
    if (this.eq) this.setEq(this.eq);
    else this.node.connect(this.gain);
    this.node.port.postMessage(Object.assign({ type: 'sel' }, this.sel));
    this._idleSuspend();
  }

  get sampleRate() { return this.ctx ? this.ctx.sampleRate : 48000; }

  load(chans) {
    this.chans = chans;
    const ch = chans.map((c) => c.slice());
    this.node.port.postMessage({ type: 'load', ch }, ch.map((c) => c.buffer));
    this.rep = { pos: 0, t: this.ctx.currentTime, playing: false };
  }

  // a riproduzione ferma l'audio si "spegne": niente CPU consumata dal motore audio
  _idleSuspend() {
    clearTimeout(this._susT);
    this._susT = setTimeout(() => {
      if (this.ctx && !this.rep.playing && this.ctx.state === 'running') this.ctx.suspend().then(() => { if (this.eq) this.setEq(this.eq); }).catch(() => { });
    }, 500);
  }
  async play(pos) {
    clearTimeout(this._susT);
    if (this.ctx.state !== 'running') await this.ctx.resume();
    this.node.port.postMessage({ type: 'play', pos });
    this.rep = { pos: pos != null ? pos : this.position(), t: this.ctx.currentTime, playing: true };
  }
  pause() {
    this.node.port.postMessage({ type: 'pause' });
    this.rep = { pos: this.position(), t: this.ctx.currentTime, playing: false };
    this._idleSuspend();
  }
  seek(pos) {
    this.node.port.postMessage({ type: 'seek', pos });
    this.rep = { pos, t: this.ctx.currentTime, playing: this.rep.playing };
  }
  setSelection(loop, s, e, fiSamples, foSamples, stop) {
    this.sel = { loop, stop: !!stop, s: Math.round(s), e: Math.round(e), fi: Math.round(fiSamples), fo: Math.round(foSamples) };
    if (this.node) this.node.port.postMessage(Object.assign({ type: 'sel' }, this.sel));
  }

  // posizione stimata (interpolata tra un messaggio e l'altro del worklet)
  position() {
    const r = this.rep;
    if (!r.playing || !this.ctx) return r.pos;
    let p = r.pos + (this.ctx.currentTime - r.t) * this.ctx.sampleRate;
    const s = this.sel;
    if (s.loop && s.e - s.s > 16 && r.pos >= s.s && r.pos < s.e && p >= s.e) p = s.s + ((p - s.s) % (s.e - s.s));
    else if (s.stop && r.pos >= s.s && r.pos < s.e && p >= s.e) p = s.e;
    if (this.chans) p = Math.min(p, this.chans[0].length - 1);
    return p;
  }
  get playing() { return this.rep.playing; }

  setVolumeDb(db) {
    this.vol = DSP.dbToGain(db);
    if (!this.gain) return;
    if (this.ctx.state === 'running') this.gain.gain.setTargetAtTime(this.vol, this.ctx.currentTime, 0.015);
    else { this.gain.gain.cancelScheduledValues(0); this.gain.gain.value = this.vol; }
  }

  // applica i parametri EQ e ricollega solo le bande attive
  setEq(eq) {
    this.eq = JSON.parse(JSON.stringify(eq));
    if (!this.ctx) return;
    // con l'audio sospeso il tempo e' fermo: i valori vanno impostati subito (servono anche per disegnare le curve)
    Engine.applyEq(this.hp, this.bell, this.lp, eq, this.ctx.state === 'running' ? this.ctx.currentTime : null);
    const chain = Engine.activeChain(this.hp, this.bell, this.lp, eq);
    const key = chain.map((n) => (this.hp.includes(n) ? 'h' + this.hp.indexOf(n) : this.lp.includes(n) ? 'l' + this.lp.indexOf(n) : 'b')).join(',');
    if (key === this._chainKey) return;
    this._chainKey = key;
    try { this.node.disconnect(); } catch (e) { }
    [...this.hp, this.bell, ...this.lp].forEach((n) => { try { n.disconnect(); } catch (e) { } });
    let prev = this.node;
    for (const n of chain) { prev.connect(n); prev = n; }
    prev.connect(this.gain);
  }

  static applyEq(hp, bell, lp, eq, t) {
    const set = (param, v) => { if (t != null) param.setTargetAtTime(v, t, 0.01); else { param.cancelScheduledValues(0); param.value = v; } };
    const hq = DSP.butterQs(eq.hp.slope), lq = DSP.butterQs(eq.lp.slope);
    hp.forEach((f, i) => { set(f.frequency, eq.hp.freq); f.Q.value = qToDb(hq[i] || 0.7071); });
    lp.forEach((f, i) => { set(f.frequency, eq.lp.freq); f.Q.value = qToDb(lq[i] || 0.7071); });
    set(bell.frequency, eq.bell.freq); set(bell.gain, eq.bell.gain); bell.Q.value = eq.bell.q;
  }
  static bandLive(eq, b) {
    if (!eq[b].on) return false;
    if (b === 'hp') return eq.hp.freq > 20.5;
    if (b === 'lp') return eq.lp.freq < 19900;
    return true;
  }
  static activeChain(hp, bell, lp, eq) {
    const c = [];
    if (Engine.bandLive(eq, 'hp')) c.push(...hp.slice(0, DSP.butterQs(eq.hp.slope).length));
    if (eq.bell.on) c.push(bell);
    if (Engine.bandLive(eq, 'lp')) c.push(...lp.slice(0, DSP.butterQs(eq.lp.slope).length));
    return c;
  }

  // risposta in frequenza (dB) di ciascuna banda, ai punti freqs
  bandResponse(band, freqs) {
    const out = new Float32Array(freqs.length);
    if (!this.ctx || !Engine.bandLive(this.eq, band)) return out;
    const mag = new Float32Array(freqs.length), ph = new Float32Array(freqs.length);
    const nodes = band === 'hp' ? this.hp.slice(0, DSP.butterQs(this.eq.hp.slope).length)
      : band === 'lp' ? this.lp.slice(0, DSP.butterQs(this.eq.lp.slope).length) : [this.bell];
    // valori "istantanei" (non quelli in transizione)
    const tmpEq = this.eq;
    for (const n of nodes) {
      n.getFrequencyResponse(freqs, mag, ph);
      for (let i = 0; i < freqs.length; i++) out[i] += 20 * Math.log10(Math.max(1e-9, mag[i]));
    }
    return out;
  }

  // ---------- Export offline: selezione + EQ + volume + fade ----------
  async renderSelection(s, e, fadeInMs, fadeOutMs) {
    const sr = this.ctx.sampleRate, chans = this.chans;
    s = Math.round(s); e = Math.round(e);
    const pre = Math.min(s, Math.round(sr * 0.5)); // pre-roll per "scaldare" i filtri come in ascolto
    const from = s - pre, len = e - from;
    const nCh = chans.length;
    const off = new OfflineAudioContext(nCh, len, sr);
    const b = off.createBuffer(nCh, len, sr);
    for (let c = 0; c < nCh; c++) b.copyToChannel(chans[c].subarray(from, e), c);
    const src = off.createBufferSource(); src.buffer = b;
    const hp = [0, 1, 2, 3].map(() => { const f = off.createBiquadFilter(); f.type = 'highpass'; return f; });
    const lp = [0, 1, 2, 3].map(() => { const f = off.createBiquadFilter(); f.type = 'lowpass'; return f; });
    const bell = off.createBiquadFilter(); bell.type = 'peaking';
    Engine.applyEq(hp, bell, lp, this.eq, null);
    const g = off.createGain(); g.gain.value = this.vol;
    let prev = src;
    for (const n of Engine.activeChain(hp, bell, lp, this.eq)) { prev.connect(n); prev = n; }
    prev.connect(g); g.connect(off.destination);
    src.start();
    const r = await off.startRendering();
    const outLen = e - s;
    const fi = Math.round(fadeInMs * sr / 1000), fo = Math.round(fadeOutMs * sr / 1000);
    const out = [];
    let peak = 0;
    for (let c = 0; c < nCh; c++) {
      const d = r.getChannelData(c).slice(pre, pre + outLen);
      for (let i = 0; i < outLen; i++) {
        let gg = 1;
        if (fi > 0 && i < fi) gg *= DSP.fadeGain(i / fi);
        if (fo > 0 && outLen - i <= fo) gg *= DSP.fadeGain((outLen - i - 1) / fo);
        d[i] *= gg;
        const a = Math.abs(d[i]); if (a > peak) peak = a;
      }
      out.push(d);
    }
    return { chans: out, sr, peak };
  }
}

// La Web Audio API per highpass/lowpass usa Q in dB: convertiamo il Q "lineare"
function qToDb(q) { return 20 * Math.log10(q); }
