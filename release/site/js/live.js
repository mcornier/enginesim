'use strict';
// Côté page du moteur en direct : worker, sortie audio, lecture des instantanés et des films.
const Live = {
  worker: null, layout: null, gen: -1, idx: {}, cidx: {}, state: null, stateT: 0, load: 0, dx: 0, error: null, seqT: -1,
  slowmo: 100, paused: false, film: null, nextFilm: null, filmPos: 0, filmAsked: false, angle: 0,
  audio: null, soundOn: false, volume: 0.6, subs: new Set(),
  ALIAS: {
    angle: ['cycle_deg', 'theta_deg', 'angle_deg', 'crank_deg', 'theta'], rpm: ['rpm'], torque: ['torque_nm', 'torque_brake_nm', 'torque'], power: ['power_kw', 'power'],
    map: ['map_bar', 'p_intake_bar', 'manifold_bar', 'map'], lambda: ['lambda'], ign: ['ignition_deg', 'advance_deg'], egt: ['egt_k', 'egt'], ve: ['ve'],
    knock: ['knock_margin', 'knock'], limiter: ['limiter', 'limiter_active', 'rev_limiter'], load: ['load'], cut: ['fuel_cut'], bmep: ['bmep_bar', 'imep_bar'],
  },
  CYL: { p: ['p_bar', 'p'], t: ['t_k', 't'], li: ['lift_in_mm', 'lift_in'], le: ['lift_ex_mm', 'lift_ex'], v: ['v_cm3', 'volume_cm3'] },
  on(f) { this.subs.add(f); }, emit(t, d) { this.subs.forEach((f) => f(t, d)); },

  start(source) {
    this.worker = Workers.spawn('live');
    this.worker.onmessage = (e) => this.receive(e.data);
    this.worker.onerror = (e) => this.fail(e.message || 'le calcul en direct s\'est arrêté');
    this.worker.postMessage({ type: 'init', source });
  },
  fail(message) { this.error = message; this.emit('error', message); },
  post(m, t) { if (this.worker) this.worker.postMessage(m, t || []); },
  set(param, value) { this.post({ type: 'set', param, value }); },
  /** reset : moteur remplacé ; l'affichage tombe à l'arrêt sans attendre le worker. */
  config(cfg, reset = false) { if (reset) Object.assign(this, { state: null, still: true, gen: -1, film: null, nextFilm: null, filmAsked: false, angle: 0 }); this.post({ type: 'config', cfg, reset }); },

  receive(m) {
    if (m.type === 'state') {
      if (m.gen !== this.gen) return;
      Object.assign(this, { state: m.state, stateT: performance.now(), load: m.load, dx: m.dx, miss: m.miss, seqT: m.seqT });
      const was = this.still; this.still = Math.abs(this.scalar('rpm') || 0) < 1; if (this.still) { if (!was) this.angle = mod(this.scalar('angle') || 0, 720); this.film = this.nextFilm = null; this.filmAsked = false; }
      if (!this.still && this.slowmo > 1 && !this.paused && !this.nextFilm && !this.filmAsked && (!this.film || this.filmPos > 0.55 * this.film.span)) this.askFilm();
      this.emit('state', m);
    } else if (m.type === 'layout') {
      const find = (list, names) => { for (const n of names) { const i = list.indexOf(n); if (i >= 0) return i; } return -1; };
      Object.assign(this, { layout: m.layout, gen: m.gen, dx: m.dx, error: null, film: null, nextFilm: null, filmAsked: false, state: null, still: true, idx: {}, cidx: {} });
      for (const [k, v] of Object.entries(this.ALIAS)) this.idx[k] = find(m.layout.scalars || [], v);
      for (const [k, v] of Object.entries(this.CYL)) this.cidx[k] = find((m.layout.cylinders || {}).fields || [], v);
      if (this.paused) this.askFilm();
      this.emit('layout', m.layout);
    } else if (m.type === 'film') {
      this.filmAsked = false; if (m.gen !== this.gen || this.still) return;
      const f = m; f.ang = new Float32Array(f.frames);
      for (let i = 0; i < f.frames; i++) { let a = f.data[i * f.size + m.iAng]; if (i) while (a < f.ang[i - 1] - 1) a += 720; f.ang[i] = a; }
      f.span = (f.frames - 1) * f.step;
      if (!this.film) { this.film = f; this.filmPos = this.locate(f, this.angle); } else this.nextFilm = f;
    } else if (m.type === 'error') this.fail(m.message);
    else this.emit(m.type, m);
  },
  askFilm() { this.filmAsked = true; this.post({ type: 'film' }); },
  /** Instant du film où l'angle vaut a (modulo 720). */
  locate(f, a) {
    const t = f.ang[0] + mod(a - f.ang[0], 720);
    for (let i = 1; i < f.frames; i++) if (f.ang[i] >= t) return (i - 1 + (t - f.ang[i - 1]) / Math.max(1e-6, f.ang[i] - f.ang[i - 1])) * f.step;
    return f.span;
  },
  setPaused(on) { this.paused = on; if (on && !this.film) this.askFilm(); if (!on && this.slowmo <= 1) this.film = this.nextFilm = null; },
  setSlowmo(x) { this.slowmo = x; if (x <= 1 && !this.paused) this.film = this.nextFilm = null; },
  /** En pause : va à l'angle a du cycle. */
  scrubTo(a) { this.angle = mod(a, 720); if (this.film) this.filmPos = this.locate(this.film, this.angle); },

  /** Image à afficher, dt en secondes réelles. Le tampon renvoyé est réutilisé d'un appel à l'autre. */
  frame(dt) {
    if (!this.layout || !this.state) return null;
    if (this.still) return { cycle: this.angle, data: this.state, still: true };      // à l'arrêt : seul l'utilisateur tourne le vilebrequin
    if (!((this.paused || this.slowmo > 1) && this.film)) {
      const age = Math.min(0.06, (performance.now() - this.stateT) / 1000);
      if (!this.paused) this.angle = mod((this.scalar('angle') || 0) + (this.scalar('rpm') || 0) * 6 * age, 720);
      return { cycle: this.angle, data: this.state };
    }
    let f = this.film;
    if (!this.paused) {
      this.filmPos += dt / this.slowmo;
      if (this.nextFilm && this.filmPos > 0.5 * f.span) { const a = this.angleAt(f, this.filmPos); f = this.film = this.nextFilm; this.nextFilm = null; this.filmPos = this.locate(f, a); }
      if (this.filmPos >= f.span) this.filmPos = this.locate(f, this.angleAt(f, f.span)) % f.span;
    }
    const x = clamp(this.filmPos / f.step, 0, f.frames - 1.001), i = Math.floor(x), t = x - i, n = f.size, a = i * n, b = a + n;
    if (!this.buf || this.buf.length !== n) this.buf = new Float32Array(n);
    for (let k = 0; k < n; k++) this.buf[k] = f.data[a + k] + (f.data[b + k] - f.data[a + k]) * t;
    this.angle = mod(this.angleAt(f, this.filmPos), 720);
    return { cycle: this.angle, data: this.buf };
  },
  angleAt(f, pos) { const x = clamp(pos / f.step, 0, f.frames - 1.001), i = Math.floor(x); return lerp(f.ang[i], f.ang[i + 1], x - i); },
  scalar(name, data = this.state) { const i = this.idx[name]; return data && i >= 0 ? data[i] : null; },
  cyl(i, data) {
    const c = this.layout.cylinders, o = c.offset + i * c.stride, g = (k) => (this.cidx[k] >= 0 ? data[o + this.cidx[k]] : null);
    return { p: g('p'), t: g('t'), li: g('li'), le: g('le'), v: g('v') };
  },
  get cylCount() { const c = this.layout && this.layout.cylinders; return c ? c.count || 0 : 0; },

  // --- Audio -------------------------------------------------------------------------------------
  async sound(on) {
    if (on && !this.audio) await this.openAudio();
    if (!this.audio) return;
    if (on) await this.audio.ctx.resume();
    this.soundOn = on; this.applyVolume();
    if (!on) setTimeout(() => { if (!this.soundOn) this.audio.ctx.suspend(); }, 250);
  },
  async openAudio() {
    const AC = window.AudioContext || window.webkitAudioContext; if (!AC) throw new Error('audio indisponible dans ce navigateur');
    let ctx; try { ctx = new AC({ sampleRate: 48000, latencyHint: 'interactive' }); } catch (e) { ctx = new AC(); }
    const gain = ctx.createGain(), lim = ctx.createDynamicsCompressor(); gain.gain.value = 0;
    lim.threshold.value = -3; lim.knee.value = 3; lim.ratio.value = 12; lim.attack.value = 0.002; lim.release.value = 0.12;
    gain.connect(lim); lim.connect(ctx.destination);
    const ch = new MessageChannel(), audio = { ctx, gain };
    try {
      await ctx.audioWorklet.addModule(Loader.worker('player'));
      audio.node = new AudioWorkletNode(ctx, 'engine-player', { numberOfInputs: 0, outputChannelCount: [2] });
      audio.node.port.postMessage({ port: ch.port2 }, [ch.port2]); audio.mode = 'worklet';
    } catch (e) {                                                // repli si la page interdit les worklets
      const node = ctx.createScriptProcessor(1024, 0, 2), p = new Player(); p.attach(ch.port2);
      node.onaudioprocess = (ev) => p.pull(ev.outputBuffer.getChannelData(0), ev.outputBuffer.getChannelData(1));
      audio.node = node; audio.mode = 'script';
    }
    audio.node.connect(gain); this.audio = audio;
    this.post({ type: 'port', port: ch.port1, sr: ctx.sampleRate }, [ch.port1]);
  },
  applyVolume() { if (this.audio) this.audio.gain.gain.setTargetAtTime(this.soundOn ? this.volume ** 2 * 1.6 : 0, this.audio.ctx.currentTime, 0.03); },
};

const Workers = { spawn(name) { return new Worker(Loader.worker(name)); } };
