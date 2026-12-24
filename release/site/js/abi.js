'use strict';
// Enveloppe de l'ABI wasm (voir docs/ARCHITECTURE.md). Partagée entre la page et les workers.
const LIVE = { THROTTLE: 0, BRAKE: 1, IGNITION: 2, STARTER: 3, MODE: 4, TARGET: 5, G_EXHAUST: 6, G_INTAKE: 7, G_MECH: 8, DISTANCE: 9, DEAD: 10 };

class EngineCore {
  constructor(exports) { this.x = exports; this.enc = new TextEncoder(); this.dec = new TextDecoder(); }

  /** source : { module } en production, { mock: true } avec le module bouchon. */
  static async create(source) {
    if (source.mock) return new EngineCore(createMockExports());
    const inst = await WebAssembly.instantiate(source.module, {});
    return new EngineCore(inst.exports);
  }
  _json(ptr) {
    if (!ptr) return { error: 'réponse vide du cœur de calcul' };
    const len = new DataView(this.x.memory.buffer).getUint32(ptr, true);
    // slice() : TextDecoder refuse certaines vues de mémoire wasm extensible.
    const text = this.dec.decode(new Uint8Array(this.x.memory.buffer, ptr + 4, len).slice());
    this.x.free_json(ptr);
    return JSON.parse(text);
  }
  _withConfig(cfg, fn) {
    const bytes = this.enc.encode(typeof cfg === 'string' ? cfg : JSON.stringify(cfg));
    const ptr = this.x.alloc(bytes.length);
    new Uint8Array(this.x.memory.buffer, ptr, bytes.length).set(bytes);
    try { return fn(ptr, bytes.length); } finally { this.x.dealloc(ptr, bytes.length); }
  }
  presets() { return this._json(this.x.presets_json()); }
  /** Matériaux ; liste minimale si le cœur n'exporte pas encore materials_json. */
  materials() {
    if (this.x.materials_json) { const m = this._json(this.x.materials_json()); if (Array.isArray(m)) return m; }
    return [['alu_cast', 'Aluminium moulé'], ['alu_forged', 'Aluminium forgé'], ['iron_cast', 'Fonte moulée'], ['steel_cast', 'Acier moulé'], ['steel_forged_light', 'Acier forgé léger'], ['steel_forged_heavy', 'Acier forgé lourd'], ['titanium', 'Titane']].map(([id, label]) => ({ id, label }));
  }
  describe(cfg) { return this._withConfig(cfg, (p, n) => this._json(this.x.describe(p, n))); }
  /** Maille conseillée (mm) pour le direct. */
  recommendedDx(cfg) { return this.x.recommended_dx ? this._withConfig(cfg, (p, n) => this.x.recommended_dx(p, n)) * 1000 : 20; }
  dynoPoint(cfg, rpm, throttle, quality) {
    return this._withConfig(cfg, (p, n) => this._json(this.x.dyno_point(p, n, rpm, throttle, quality)));
  }
  liveNew(cfg, sampleRate, dx) {
    const h = this._withConfig(cfg, (p, n) => this.x.live_new(p, n, sampleRate, dx));
    if (!h) { const e = this._json(this.x.last_error()); throw new Error(e.error || String(e)); }
    return new LiveEngine(this, h);
  }
}

class LiveEngine {
  constructor(core, handle) {
    this.core = core; this.h = handle;
    this.layout = core._json(core.x.live_layout(handle));
    this.size = LiveEngine.stateSize(this.layout);
  }
  static stateSize(l) {
    let n = (l.scalars || []).length;
    if (l.cylinders) n = Math.max(n, l.cylinders.offset + l.cylinders.stride * (l.cylinders.count || 0));
    if (l.probes) n = Math.max(n, l.probes.offset + (l.probes.stride || 1) * (l.probes.count || (l.probes.items || l.probes.list || []).length));
    if (l.cells) n = Math.max(n, l.cells.offset + l.cells.count);
    return l.size || n;
  }
  set(param, value) { this.core.x.live_set(this.h, param, value); }
  /** Rend n échantillons ; renvoie [gauche, droite], copies transférables. */
  render(n) {
    const p = this.core.x.live_render(this.h, n);
    const v = new Float32Array(this.core.x.memory.buffer, p, 2 * n);
    return [v.slice(0, n), v.slice(n)];
  }
  skip(n) { this.core.x.live_render(this.h, n); }
  readState(out, at = 0) {
    const p = this.core.x.live_state(this.h);
    out.set(new Float32Array(this.core.x.memory.buffer, p, this.size), at);
  }
  free() { if (this.h) { this.core.x.live_free(this.h); this.h = 0; } }
}
