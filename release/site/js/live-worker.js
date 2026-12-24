'use strict';
// Worker « direct » : fait tourner le moteur en temps réel, produit le son par blocs, prend des
// instantanés pour l'affichage et des « films » d'un cycle (pour le ralenti). Jamais de
// SharedArrayBuffer : tout passe par transfert.
const BLOCK = 512;
const DX_STEPS = [20, 25, 30, 35, 40, 50];   // mm, du plus fin au plus grossier
const LEAD = [0.085, 0.2];                    // avance du calcul sur l'écoute : normale, maximale (s)
const S = {
  core: null, cfg: null, sr: 48000, dxIndex: 0, dxBest: 0,
  cur: null, next: null,
  params: new Map(), dead: [],
  lead: LEAD[0], clock0: 0, produced: 0, port: null, fill: null,
  load: 0, costs: new Float32Array(64), nCost: 0, slowT: 0, easyT: 0, retry: 10, raised: 0, deferred: null, still: 0, ang: 0, ref: 0, bench: false, benchEnd: 0, gaps: 0, miss: 0, lastState: 0, lastSpectrum: 0,
  film: null, wantFilm: 0, spectrum: false, history: null, hpos: 0,
  rec: null, seq: null, running: true, gen: 0, slow: false,
};
const post = (m, t) => self.postMessage(m, t || []);
const now = () => performance.now() / 1000;

function applyParams(eng) {
  for (const [k, v] of S.params) eng.set(k, v);
  S.dead.forEach((d, i) => eng.set(LIVE.DEAD + i, d ? 1 : 0));
}
const param = (k) => S.params.get(k) || 0;
function setParam(k, v) { S.params.set(k, v); if (S.cur) S.cur.eng.set(k, v); if (S.next && k !== LIVE.MODE && k !== LIVE.TARGET) S.next.eng.set(k, v); }
/** Rien n'entraîne le moteur : ni contact, ni démarreur, ni régime imposé, ni séquence. */
const undriven = () => !param(LIVE.IGNITION) && !param(LIVE.STARTER) && !param(LIVE.MODE) && !S.seq;

function scalarIndex(layout, names) {
  for (const n of names) { const i = layout.scalars.indexOf(n); if (i >= 0) return i; }
  return -1;
}
function makeSlot(cfg) {
  const eng = S.core.liveNew(cfg, S.sr, DX_STEPS[S.dxIndex] / 1000);
  const l = eng.layout;
  return { eng, cfg, iRpm: scalarIndex(l, ['rpm']), iAng: scalarIndex(l, ['cycle_deg', 'angle_deg', 'theta_deg', 'crank_deg', 'theta']), buf: new Float32Array(eng.size), litres: Math.PI / 4 * cfg.bore_mm ** 2 * cfg.stroke_mm * cfg.cylinders.length / 1e6 };
}
function scalar(slot, i) { if (i < 0) return 0; slot.eng.readState(slot.buf); return slot.buf[i]; }

/** Coût d'un bloc, en fraction du temps réel : médiane, insensible aux coupures dues aux autres programmes. */
function median(a) { const b = Array.from(a).sort((x, y) => x - y); return b.length ? b[b.length >> 1] : 0; }
/** Moteur arrêté : mesure le coût à pleine charge et choisit la maille une fois pour toutes. */
function calibrate(cfg) {
  S.dxBest = Math.max(0, DX_STEPS.findIndex((x) => x >= S.core.recommendedDx(cfg) - 0.1));
  for (S.dxIndex = S.dxBest; S.dxIndex < DX_STEPS.length - 1; S.dxIndex++) {
    const { eng } = makeSlot(cfg), c = [];
    eng.set(LIVE.MODE, 1); eng.set(LIVE.TARGET, 0.95 * cfg.operating.redline_rpm); eng.set(LIVE.THROTTLE, 1); eng.set(LIVE.IGNITION, 1); eng.skip(1024);
    for (let i = 0; i < 25; i++) { const t = now(); eng.skip(128); c.push((now() - t) * S.sr / 128); }
    eng.free(); if (median(c) < 0.6) return;
  }
}
/**
 * Applique une configuration. Moteur arrêté ou changé : remplacement direct, il reste arrêté.
 * Moteur tournant : le nouveau est mis au régime de l'ancien puis se stabilise SANS être entendu ;
 * le fondu n'a lieu qu'une fois les deux régimes rejoints, donc sans relance ni oscillation.
 */
function schedule(cfg, reset) {
  if (S.next) { S.next.eng.free(); S.next = null; } S.deferred = null;
  const rpm = S.cur && !reset && S.still < 4 ? scalar(S.cur, S.cur.iRpm) : 0;
  if (S.cur && !reset && !(undriven() && rpm < 1) && (rpm < 250 || param(LIVE.STARTER) || undriven())) { S.deferred = cfg; return; }   // en train de démarrer ou de s'arrêter
  let slot;
  try {
    if (rpm < 1) calibrate(cfg); else { S.dxBest = Math.max(0, DX_STEPS.findIndex((x) => x >= S.core.recommendedDx(cfg) - 0.1)); S.dxIndex = Math.max(S.dxIndex, S.dxBest); }
    slot = makeSlot(cfg);
  } catch (e) { post({ type: 'error', where: 'live', message: String(e.message || e) }); return; }
  applyParams(slot.eng);
  if (rpm < 1) { if (S.cur) S.cur.eng.free(); S.seq = null; S.still = 0; activate(slot); return; }
  slot.eng.set(LIVE.MODE, 1); slot.eng.set(LIVE.TARGET, rpm); slot.t0 = now(); slot.sim = 0; slot.near = 0; S.next = slot;
}
function activate(slot) {
  S.cur = slot; S.gen++; S.film = null; S.nCost = 0; S.slowT = S.easyT = 0;
  post({ type: 'layout', layout: slot.eng.layout, size: slot.eng.size, dx: DX_STEPS[S.dxIndex], gen: S.gen, sr: S.sr });
}
/** Avance le moteur en préparation ; vrai quand il peut prendre le relais. */
function warmNext(budget) {
  const s = S.next, t = now(), imposed = param(LIVE.MODE) || S.seq || param(LIVE.THROTTLE) > 0.02;
  while (now() - t < budget) {
    const ref = scalar(S.cur, S.cur.iRpm), free = !imposed && s.sim > 1;
    s.eng.set(LIVE.TARGET, ref); if (s.free !== free) { s.free = free; s.eng.set(LIVE.MODE, free ? 0 : 1); }
    s.eng.skip(256); s.sim += 256 / S.sr;
    if (!free) { if (imposed && s.sim > 0.6) return true; continue; }
    // Comparaison des régimes lissés : le ralenti ondule toujours un peu.
    s.avg = s.avg ? s.avg + (scalar(s, s.iRpm) - s.avg) * 0.03 : ref; s.ref = s.ref ? s.ref + (ref - s.ref) * 0.03 : ref;
    s.near = s.sim > 1.7 && Math.abs(s.avg - s.ref) < 0.04 * s.ref && Math.abs(scalar(s, s.iRpm) - ref) < 0.08 * ref ? s.near + 256 / S.sr : 0;
    if (s.near > 0.4 || s.sim > 6) return true;
  }
  return false;
}
function restoreMode(eng) { for (const k of [LIVE.TARGET, LIVE.MODE]) eng.set(k, S.params.get(k) || 0); }

// --- Séquence de conduite : table [régime, gaz, coupure] à pas fixe -------------------------------
function stepSequence() {
  const q = S.seq; if (!q) return;
  const i = Math.floor(q.t / q.dt);
  if (i * 3 >= q.data.length) { S.seq = null; restoreMode(S.cur.eng); applyParams(S.cur.eng); post({ type: 'seqEnd' }); return; }
  const e = S.cur.eng;
  e.set(LIVE.MODE, 1); e.set(LIVE.TARGET, q.data[i * 3]);
  e.set(LIVE.THROTTLE, q.data[i * 3 + 1]); e.set(LIVE.IGNITION, q.data[i * 3 + 2] ? 0 : 1);
  q.t += BLOCK / S.sr;
}

/** Film : un cycle complet échantillonné finement pour rejouer les ondes au ralenti. */
function beginFilm() {
  const rpm = Math.max(200, scalar(S.cur, S.cur.iRpm));
  const cycle = 120 / rpm * S.sr;
  const step = Math.max(8, Math.min(128, Math.round(cycle / 180)));   // ~4 degrés par image
  const frames = Math.min(260, Math.ceil(cycle / step) + 2);
  S.film = { step, frames, n: 0, size: S.cur.eng.size, data: new Float32Array(frames * S.cur.eng.size), rpm };
}
function renderBlock(slot, n) {
  const f = slot === S.cur ? S.film : null;
  if (!f) return slot.eng.render(n);
  const L = new Float32Array(n), R = new Float32Array(n);
  for (let i = 0; i < n;) {
    const k = Math.min(f.step, n - i);
    const [l, r] = slot.eng.render(k);
    L.set(l, i); R.set(r, i); i += k;
    if (S.film) {
      slot.eng.readState(f.data, f.n * f.size); f.n++;
      if (f.n >= f.frames) { post({ type: 'film', gen: S.gen, step: f.step / S.sr, frames: f.n, size: f.size, data: f.data, iAng: slot.iAng }, [f.data.buffer]); S.film = null; }
    }
  }
  return [L, R];
}

function produce() {
  if (S.wantFilm && !S.film) { S.wantFilm = 0; beginFilm(); }
  stepSequence();
  const rpm = scalar(S.cur, S.cur.iRpm), idle = undriven();
  // Frottement sec des derniers tours : sans lui le régime tendrait vers zéro sans l'atteindre.
  const grip = rpm < 70 && rpm > 0 && !param(LIVE.STARTER) && !param(LIVE.MODE) && !S.seq;
  if (grip !== !!S.grip) { S.grip = grip; S.cur.eng.set(LIVE.BRAKE, param(LIVE.BRAKE) + (grip ? 15 * S.cur.litres : 0)); }
  // Le régime du cœur est une moyenne par cycle : l'arrêt se lit sur l'angle.
  const ang = scalar(S.cur, S.cur.iAng); S.still = idle && Math.abs(ang - S.ang) < 0.02 ? S.still + 1 : 0; S.ang = ang;
  if (S.still > 90) {                                            // moteur arrêté depuis 1 s : plus rien à calculer
    S.load = 0; S.produced += BLOCK; if (S.deferred) schedule(S.deferred);
    if (S.port) { const z = new Float32Array(BLOCK), z2 = new Float32Array(BLOCK); S.port.postMessage({ L: z, R: z2 }, [z.buffer, z2.buffer]); } return;
  }
  const t = now();
  let [L, R] = renderBlock(S.cur, BLOCK);
  if (S.still === 90) for (let i = 0; i < BLOCK; i++) { L[i] *= 1 - i / BLOCK; R[i] *= 1 - i / BLOCK; }
  // Borné : un bloc isolé très long vient d'un autre programme, pas du coût du calcul.
  const cost = Math.min(3, (now() - t) / (BLOCK / S.sr));
  S.costs[S.nCost++ % S.costs.length] = cost;
  if (S.next && S.next.ready) {                                  // fondu enchaîné sur un bloc
    const s = S.next; S.next = null;
    const [l2, r2] = s.eng.render(BLOCK);
    for (let i = 0; i < BLOCK; i++) {
      const a = 0.5 - 0.5 * Math.cos(Math.PI * i / BLOCK);
      L[i] = L[i] * (1 - a) + l2[i] * a; R[i] = R[i] * (1 - a) + r2[i] * a;
    }
    S.cur.eng.free(); S.grip = false; if (!S.seq) restoreMode(s.eng);
    activate(s);
  }
  for (let i = 0; i < BLOCK; i++) { S.history[S.hpos] = 0.5 * (L[i] + R[i]); S.hpos = (S.hpos + 1) % S.history.length; }
  if (S.rec) {
    S.rec.L.push(L.slice()); S.rec.R.push(R.slice()); S.rec.left -= BLOCK;
    if (S.rec.left <= 0) { const r = S.rec; S.rec = null; post({ type: 'recording', sr: S.sr, L: r.L, R: r.R }); }
  }
  S.produced += BLOCK;
  if (S.port) S.port.postMessage({ L, R }, [L.buffer, R.buffer]);
}

/** Le banc occupe les autres cœurs : sa charge ne dit rien du coût réel du direct. */
const benchNear = () => S.bench || now() - S.benchEnd < 2;
/**
 * La maille est choisie moteur arrêté (calibrate). En marche elle ne change que si le calcul ne suit
 * vraiment plus (médiane au-delà du temps réel), ou pour revenir après coup vers la maille conseillée.
 */
function adapt() {
  S.load = S.still > 90 ? 0 : median(S.costs.subarray(0, Math.min(S.nCost, S.costs.length)));
  const t = now(); if (benchNear() || S.next || S.deferred || S.nCost < 64 || undriven()) { S.slowT = S.easyT = 0; return; }
  if (S.load < 0.9) S.slowT = 0; else if (!S.slowT) S.slowT = t;
  if (S.slowT && t - S.slowT > 1 && S.dxIndex < DX_STEPS.length - 1) { if (t - S.raised < 30) S.retry = Math.min(120, S.retry * 2); S.dxIndex++; schedule(S.cur.cfg); return; }
  const finer = S.dxIndex > S.dxBest ? S.load * (DX_STEPS[S.dxIndex] / DX_STEPS[S.dxIndex - 1]) ** 2 : 9;
  if (finer > 0.5) S.easyT = 0; else if (!S.easyT) S.easyT = t; else if (t - S.easyT > S.retry) { S.raised = t; S.dxIndex--; schedule(S.cur.cfg); }
  if (S.lead > LEAD[0]) S.lead = Math.max(LEAD[0], S.lead - 0.0001);
}

function pump() {
  setTimeout(pump, 6);
  if (!S.cur || !S.running) { S.clock0 = now(); S.produced = 0; return; }
  const t = now();
  let played = (t - S.clock0) * S.sr;
  // Rattrapage impossible (onglet en veille, calcul trop lent) : on recale l'horloge sans accumuler.
  if (played - S.produced > 0.15 * S.sr) { S.produced = 0; S.clock0 = t; played = 0; S.gaps++; S.lead = Math.min(LEAD[1], S.lead + 0.04); post({ type: 'underrun' }); }
  // Asservissement lent sur le remplissage réel du lecteur audio.
  if (S.port && S.fill != null) { S.clock0 += Math.max(-0.002, Math.min(0.002, (S.fill / S.sr - S.lead) * 0.02)); S.fill = null; }
  const target = played + S.lead * S.sr;
  while (S.produced < target && now() - t < 0.05) produce();
  if (S.next && !S.next.ready) {
    const slack = S.produced / S.sr - (now() - S.clock0);
    if (undriven()) { S.deferred = S.next.cfg; S.next.eng.free(); S.next = null; }                 // contact coupé entre-temps
    else if (warmNext(slack > 0.05 ? 0.008 : 0.002)) S.next.ready = true;
  } else if (S.deferred && !undriven() && !param(LIVE.STARTER) && scalar(S.cur, S.cur.iRpm) > 250) schedule(S.deferred);
  if (t - S.lastState > 1 / 45) {
    S.lastState = t; adapt();
    const st = new Float32Array(S.cur.eng.size); S.cur.eng.readState(st); if (S.still > 3) st[S.cur.iRpm] = 0;
    post({ type: 'state', gen: S.gen, state: st, load: S.load, gaps: S.gaps, miss: S.miss, lead: S.lead, dx: DX_STEPS[S.dxIndex], seqT: S.seq ? S.seq.t : -1 }, [st.buffer]);
  }
  if (S.spectrum && t - S.lastSpectrum > 1 / 12) {
    S.lastSpectrum = t;
    const h = new Float32Array(S.history.length);
    h.set(S.history.subarray(S.hpos)); h.set(S.history.subarray(0, S.hpos), S.history.length - S.hpos);
    post({ type: 'pcm', sr: S.sr, pcm: h, rpm: scalar(S.cur, S.cur.iRpm) }, [h.buffer]);
  }
}

self.onmessage = async ({ data: m }) => {
  try {
    if (m.type === 'init') {
      S.history = new Float32Array(16384);
      S.core = await EngineCore.create(m.source);
      S.clock0 = now(); post({ type: 'ready' }); pump();
    } else if (m.type === 'config') {
      S.cfg = m.cfg; schedule(m.cfg, m.reset);
    } else if (m.type === 'set') setParam(m.param, m.value);
    else if (m.type === 'dead') { S.dead = m.list; for (const s of [S.cur, S.next]) if (s) S.dead.forEach((d, i) => s.eng.set(LIVE.DEAD + i, d ? 1 : 0)); }
    else if (m.type === 'port') {
      S.port = m.port; S.fill = null; S.miss = 0;
      if (S.port) S.port.onmessage = (e) => { S.fill = e.data.fill; if (e.data.miss > S.miss) S.lead = Math.min(LEAD[1], S.lead + 0.04); S.miss = e.data.miss; };
      if (m.sr && m.sr !== S.sr) { S.sr = m.sr; if (S.cur) schedule(S.cur.cfg); }
      S.clock0 = now(); S.produced = 0;
    } else if (m.type === 'bench') { S.bench = m.on; if (!m.on) S.benchEnd = now(); }
    else if (m.type === 'film') S.wantFilm = 1;
    else if (m.type === 'spectrum') S.spectrum = m.on;
    else if (m.type === 'record') S.rec = { L: [], R: [], left: Math.round(m.seconds * S.sr) };
    else if (m.type === 'sequence') { S.seq = m.data ? { data: m.data, dt: m.dt, t: 0 } : null; if (!m.data && S.cur) { restoreMode(S.cur.eng); applyParams(S.cur.eng); } }
    else if (m.type === 'run') S.running = m.on;
  } catch (e) { post({ type: 'error', where: 'live', message: String(e && e.message || e) }); }
};
