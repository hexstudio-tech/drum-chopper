// =====================================================================
//  Knob: manopola rotativa "hardware".
//  - trascina su/giu (Shift = regolazione fine)
//  - rotella del mouse
//  - doppio clic = valore di default
// =====================================================================
(function () {
  const A0 = -135, A1 = 135; // corsa in gradi
  const SVGNS = 'http://www.w3.org/2000/svg';

  function polar(cx, cy, r, deg) {
    const a = (deg - 90) * Math.PI / 180;
    return [cx + r * Math.cos(a), cy + r * Math.sin(a)];
  }
  function arcPath(cx, cy, r, a0, a1) {
    if (Math.abs(a1 - a0) < 0.01) a1 = a0 + 0.01;
    const [x0, y0] = polar(cx, cy, r, Math.min(a0, a1));
    const [x1, y1] = polar(cx, cy, r, Math.max(a0, a1));
    const large = Math.abs(a1 - a0) > 180 ? 1 : 0;
    return `M${x0.toFixed(2)} ${y0.toFixed(2)} A${r} ${r} 0 ${large} 1 ${x1.toFixed(2)} ${y1.toFixed(2)}`;
  }

  class Knob {
    /**
     * opts: label, min, max, value, def, scale('lin'|'log'), steps (array di valori discreti),
     *       bipolar (arco dal centro), size ('sm'|'md'|'lg'), format(v) -> string, onChange(v)
     */
    constructor(host, opts) {
      this.o = Object.assign({ scale: 'lin', size: 'md', bipolar: false, format: (v) => v.toFixed(1) }, opts);
      this.value = this.o.value;
      this.host = host;
      host.classList.add('knob-wrap', 'k-' + this.o.size);
      host.innerHTML = '';

      const k = document.createElement('div');
      k.className = 'knob';
      const svg = document.createElementNS(SVGNS, 'svg');
      svg.setAttribute('viewBox', '0 0 100 100');
      svg.classList.add('ring');
      // tacche della scala
      const ticks = document.createElementNS(SVGNS, 'g');
      ticks.setAttribute('class', 'ticks');
      const n = this.o.steps ? this.o.steps.length : 11;
      for (let i = 0; i < n; i++) {
        const a = A0 + (A1 - A0) * (i / (n - 1));
        const [x0, y0] = polar(50, 50, 46, a);
        const [x1, y1] = polar(50, 50, (i === 0 || i === n - 1 || (!this.o.steps && i === 5)) ? 40.5 : 42.5, a);
        const l = document.createElementNS(SVGNS, 'line');
        l.setAttribute('x1', x0); l.setAttribute('y1', y0); l.setAttribute('x2', x1); l.setAttribute('y2', y1);
        ticks.appendChild(l);
      }
      svg.appendChild(ticks);
      this.track = document.createElementNS(SVGNS, 'path');
      this.track.setAttribute('class', 'track');
      this.track.setAttribute('d', arcPath(50, 50, 37, A0, A1));
      svg.appendChild(this.track);
      this.arc = document.createElementNS(SVGNS, 'path');
      this.arc.setAttribute('class', 'val');
      svg.appendChild(this.arc);
      k.appendChild(svg);

      const cap = document.createElement('div');
      cap.className = 'cap';
      // .cap = ombra fissa (luce dall'alto), .rot = parte che ruota, .shine = riflesso fisso
      // solo zigrinatura e indicatore ruotano; luci e ombre restano ferme
      cap.innerHTML = '<div class="rot"><div class="knurl"></div></div><div class="rim-light"></div><div class="face"></div><div class="rot"><div class="pointer"></div></div><div class="shine"></div>';
      k.appendChild(cap);
      this.rots = [...cap.querySelectorAll('.rot')];
      host.appendChild(k);

      const lab = document.createElement('div');
      lab.className = 'klabel';
      lab.textContent = this.o.label;
      host.appendChild(lab);
      this.lab = lab;
      this.knobEl = k;

      this._bind();
      this.render();
    }

    // --- conversione valore <-> posizione 0..1 ---
    toNorm(v) {
      const o = this.o;
      if (o.steps) { const i = o.steps.indexOf(v); return (i < 0 ? 0 : i) / (o.steps.length - 1); }
      if (o.scale === 'log') return Math.log(v / o.min) / Math.log(o.max / o.min);
      if (o.scale === 'pow') return Math.pow((v - o.min) / (o.max - o.min), 1 / (o.pow || 2));
      return (v - o.min) / (o.max - o.min);
    }
    fromNorm(t) {
      const o = this.o;
      t = Math.min(1, Math.max(0, t));
      if (o.steps) return o.steps[Math.round(t * (o.steps.length - 1))];
      if (o.scale === 'log') return o.min * Math.pow(o.max / o.min, t);
      if (o.scale === 'pow') return o.min + (o.max - o.min) * Math.pow(t, o.pow || 2);
      return o.min + (o.max - o.min) * t;
    }

    set(v, silent) {
      const o = this.o;
      if (!o.steps) v = Math.min(o.max, Math.max(o.min, v));
      if (v === this.value) return;
      this.value = v;
      this.render();
      if (this.showing) this.lab.textContent = o.format(v);
      if (!silent && o.onChange) o.onChange(v);
    }

    render() {
      const t = this.toNorm(this.value);
      const ang = A0 + (A1 - A0) * t;
      for (const r of this.rots) r.style.transform = `rotate(${ang}deg)`;
      const from = this.o.bipolar ? 0 : A0;
      this.arc.setAttribute('d', arcPath(50, 50, 37, from, ang));
    }

    _show(on) {
      this.showing = on;
      this.lab.textContent = on ? this.o.format(this.value) : this.o.label;
      this.host.classList.toggle('active', on);
    }

    _bind() {
      const el = this.knobEl;
      let startY = 0, startT = 0, dragging = false;
      el.addEventListener('pointerdown', (e) => {
        e.preventDefault();
        el.setPointerCapture(e.pointerId);
        dragging = true; startY = e.clientY; startT = this.toNorm(this.value);
        this._show(true);
        document.body.classList.add('knob-drag');
      });
      el.addEventListener('pointermove', (e) => {
        if (!dragging) return;
        const sens = e.shiftKey ? 900 : 180;
        startT = Math.min(1, Math.max(0, startT + (startY - e.clientY) / sens));
        startY = e.clientY;
        this.set(this.fromNorm(startT));
      });
      const end = () => { if (!dragging) return; dragging = false; document.body.classList.remove('knob-drag'); if (!this.hover) this._show(false); };
      el.addEventListener('pointerup', end);
      el.addEventListener('pointercancel', end);
      el.addEventListener('pointerenter', () => { this.hover = true; this._show(true); });
      el.addEventListener('pointerleave', () => { this.hover = false; if (!dragging) this._show(false); });
      el.addEventListener('dblclick', () => { if (this.o.def !== undefined) this.set(this.o.def); });
      el.addEventListener('wheel', (e) => {
        e.preventDefault();
        const dir = e.deltaY < 0 ? 1 : -1;
        if (this.o.steps) {
          const i = this.o.steps.indexOf(this.value) + dir;
          if (i >= 0 && i < this.o.steps.length) this.set(this.o.steps[i]);
        } else {
          this.set(this.fromNorm(this.toNorm(this.value) + dir * (e.shiftKey ? 0.005 : 0.025)));
        }
      }, { passive: false });
    }
  }

  window.Knob = Knob;
})();
