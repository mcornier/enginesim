'use strict';
// Lecteur audio à tampon. Reçoit des blocs {L,R} sur un port dédié et renvoie son remplissage.
class Player {
  constructor() { this.q = []; this.off = 0; this.fill = 0; this.primed = false; this.last = [0, 0]; this.gain = 0; this.tick = 0; this.miss = 0; this.port = null; }
  attach(port) {
    this.port = port;
    port.onmessage = (e) => {
      this.q.push(e.data); this.fill += e.data.L.length;
      while (this.fill > 24000 && this.q.length > 1) { const b = this.q.shift(); this.fill -= b.L.length - this.off; this.off = 0; }
    };
  }
  pull(L, R) {
    const n = L.length;
    if (!this.primed && this.fill > 2400) this.primed = true;
    for (let i = 0; i < n; i++) {
      const b = this.q[0];
      if (this.primed && b) {
        this.last[0] = b.L[this.off]; this.last[1] = b.R[this.off];
        if (++this.off >= b.L.length) { this.q.shift(); this.off = 0; }
        this.fill--; if (this.gain < 1) this.gain = Math.min(1, this.gain + 0.002);
      } else { if (this.primed) this.miss++; this.primed = false; this.gain *= 0.995; }        // manque : extinction douce, pas de clic
      L[i] = this.last[0] * this.gain; R[i] = this.last[1] * this.gain;
    }
    if (++this.tick % Math.max(1, Math.round(1024 / n)) === 0 && this.port) this.port.postMessage({ fill: this.fill, miss: this.miss });
  }
}
if (typeof AudioWorkletProcessor !== 'undefined') {
  registerProcessor('engine-player', class extends AudioWorkletProcessor {
    constructor() { super(); this.p = new Player(); this.port.onmessage = (e) => this.p.attach(e.data.port); }
    process(_, out) { const o = out[0]; this.p.pull(o[0], o[1] || o[0]); return true; }
  });
}
