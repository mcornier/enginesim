'use strict';
// Conduite en direct : commandes, compte-tours, télémétrie, séquences.
const Drive = (() => {
  const D = { throttle: 0, brake: 0, status: 'off', ignition: false, starter: false, imposed: false, target: 3000, mix: { ex: 1, in: 0.6, mech: 0.35, dist: 3 }, seq: null };
  let ui = {}, starterT = 0, limiterT = 0, lastT = 0, waiting = null;
  const STATUS = { off: 'éteint', crank: 'démarreur', coast: 'éteint', run: 'en marche', stall: 'calé' };

  // --- Séquences héritées de l'outil d'origine : [durée, régime(p), rapport, gaz, coupure] ---------
  const ease = (p) => (p < 0.5 ? 2 * p * p : 1 - (-2 * p + 2) ** 2 / 2);
  const HOLD = (d, r, g) => ({ d, g, f: () => r, th: r < 1300 ? 0.04 : 0.22 });
  const RAMP = (d, a, b, g, e) => ({ d, g, f: (p) => a + (b - a) * (e ? ease(p) : p), th: b > a ? 1 : 0 });
  const QSHIFT = (d, r, g) => ({ d, g, f: (p) => r * (1 - 0.03 * p), th: 1, cut: true });
  const MSHIFT = (d, a, b, g) => { const low = Math.max(1200, b - 450); return { d, g, th: 0, f: (p) => (p < 0.6 ? a + (low - a) * p / 0.6 : low + (b - low) * (p - 0.6) / 0.4) }; };
  const DSHIFT = (d, a, b, g) => { const low = a - 250; return { d, g, th: 0.5, f: (p) => (p < 0.45 ? a + (low - a) * p / 0.45 : low + (b - low) * (p - 0.45) / 0.55) }; };
  const BLIP = (a, b, g) => ({ d: 0.15, g, th: 0.7, f: (p) => a + (b - a) * p });
  const car = (up, dn) => [HOLD(4, 900, 'N'), RAMP(5, 900, 3500, '1'), up(3500, 2500, '2'), RAMP(4, 2500, 6200, '2'), up(6200, 4950, '3'), RAMP(3.5, 4950, 6200, '3'), up(6200, 5150, '4'), RAMP(4.5, 5150, 6200, '4'), up(6200, 5300, '5'), RAMP(5, 5300, 6000, '5'), RAMP(3, 6000, 2200, '5', 1), dn(2200, 2750, '4'), RAMP(2.5, 2750, 1800, '4', 1), dn(1800, 2300, '3'), RAMP(2, 2300, 1500, '3', 1), dn(1500, 1900, '2'), RAMP(1.5, 1900, 1100, '2', 1), RAMP(2, 1100, 900, '1', 1), HOLD(3, 900, 'N')];
  const conv = (d) => (a, b, g) => ({ d, g, th: 0.6, f: (p) => a + (b - a) * p });
  const SEQ = {
    dyno: { name: 'Montée au banc, pleins gaz', idle: 0, max: 1, segs: [{ d: 0.6, g: '4', th: 1, f: () => 0.18 }, { d: 9, g: '4', th: 1, f: (p) => 0.18 + 0.82 * p }, { d: 2.5, g: '4', th: 0, f: (p) => 1 - 0.75 * p }] },
    moto: { name: 'Moto, 6 rapports, shifter et blipper', idle: 1200, max: 8200, segs: [HOLD(4, 1200, 'N'), RAMP(1.6, 1200, 5000, '1'), QSHIFT(0.07, 5000, '2'), RAMP(2, 4000, 8000, '2'), QSHIFT(0.07, 8000, '3'), RAMP(2.6, 6550, 8200, '3'), QSHIFT(0.07, 8200, '4'), RAMP(3.2, 6900, 8200, '4'), QSHIFT(0.07, 8200, '5'), RAMP(4, 7050, 8200, '5'), RAMP(2.5, 8200, 4500, '5', 1), BLIP(4500, 5200, '4'), RAMP(2, 5200, 3800, '4', 1), BLIP(3800, 4400, '3'), RAMP(1.8, 4400, 3000, '3', 1), BLIP(3000, 3500, '2'), RAMP(1.5, 3500, 2200, '2', 1), BLIP(2200, 2550, '1'), RAMP(2, 2550, 1200, '1', 1), HOLD(3, 1200, 'N')] },
    autoD: { name: 'Boîte auto, mode D', idle: 900, max: 6200, segs: car(conv(0.25), conv(0.25)) },
    autoS: { name: 'Boîte auto, mode sport', idle: 900, max: 6200, segs: car(conv(0.12), conv(0.12)) },
    dct: { name: 'Robot à double embrayage', idle: 900, max: 6200, segs: car(conv(0.08), conv(0.08)) },
    meca: { name: 'Boîte mécanique', idle: 900, max: 6200, segs: car((a, b, g) => MSHIFT(0.5, a, b, g), (a, b, g) => DSHIFT(0.45, a, b, g)) },
    cvt: { name: 'Variation continue (CVT)', idle: 1000, max: 6000, segs: [HOLD(3, 1000, 'D'), RAMP(2.5, 1000, 4000, 'D', 1), HOLD(4, 4000, 'D'), RAMP(1.5, 4000, 6000, 'D', 1), HOLD(3, 6000, 'D'), RAMP(0.8, 6000, 4000, 'D', 1), HOLD(2, 4000, 'D'), RAMP(0.8, 4000, 5200, 'D', 1), HOLD(2, 5200, 'D'), RAMP(1.2, 5200, 2000, 'D', 1), HOLD(1.5, 2000, 'D'), RAMP(1, 2000, 1000, 'D', 1), HOLD(1.5, 1000, 'N')] },
  };
  /** Échantillonne une séquence à 10 ms, régimes ramenés à la plage du moteur courant. */
  function sample(s) {
    const op = Store.cfg.operating, dt = 0.01, lo = op.idle_rpm, hi = op.redline_rpm * 0.985, map = (r) => (s.max === 1 ? r * op.redline_rpm : lo + (r - s.idle) / (s.max - s.idle) * (hi - lo)), out = [], gears = []; let t0 = 0;
    for (const g of s.segs) { const n = Math.max(1, Math.round(g.d / dt)); for (let i = 0; i < n; i++) out.push(Math.max(300, map(g.f(i / n))), g.th, g.cut ? 1 : 0); gears.push([t0, g.g]); t0 += n * dt; }
    return { data: new Float32Array(out), dt, gears, total: t0 };
  }
  function play(id) {
    if (!id) { D.seq = null; Live.post({ type: 'sequence', data: null }); refresh(); return; }
    if (D.status !== 'run') { waiting = id; crank(); return; }      // séquence demandée moteur arrêté : on démarre d'abord
    const s = sample(SEQ[id]); D.seq = { id, ...s }; Live.post({ type: 'sequence', data: s.data, dt: s.dt }); refresh();
  }

  function send() {
    Live.set(LIVE.THROTTLE, D.throttle); Live.set(LIVE.BRAKE, D.brake); Live.set(LIVE.IGNITION, D.ignition ? 1 : 0); Live.set(LIVE.STARTER, D.starter ? 1 : 0);
    Live.set(LIVE.TARGET, D.target); Live.set(LIVE.MODE, D.imposed ? 1 : 0); mixer(); Live.post({ type: 'dead', list: Store.cfg.cylinders.map((c) => !!c.dead) });
  }
  function mixer() { Live.set(LIVE.G_EXHAUST, D.mix.ex); Live.set(LIVE.G_INTAKE, D.mix.in); Live.set(LIVE.G_MECH, D.mix.mech); Live.set(LIVE.DISTANCE, D.mix.dist); }
  const setIgnition = (on) => { D.ignition = on; Live.set(LIVE.IGNITION, on ? 1 : 0); }, setStarter = (on) => { D.starter = on; Live.set(LIVE.STARTER, on ? 1 : 0); };
  /** Démarreur : entraîne le moteur jusqu'à ce qu'il prenne, 4 s au plus. */
  function crank() { if (D.status === 'run' || D.starter) return; starterT = lastT = performance.now(); setIgnition(true); setStarter(true); D.status = 'crank'; refresh(); }
  /** Bouton ou touche relâché avant que le moteur ait pris. */
  function release() { if (D.status !== 'crank') return; setStarter(false); D.status = 'coast'; waiting = null; refresh(); }
  function endSeq() { waiting = null; if (D.seq) { D.seq = null; Live.post({ type: 'sequence', data: null }); } }
  function unimpose() { D.imposed = false; Live.set(LIVE.MODE, 0); }
  /** Coupe le contact : le moteur retombe de lui-même. */
  function stop(status = 'off') { endSeq(); unimpose(); setStarter(false); setIgnition(false); D.status = status; refresh(); }
  /** Moteur remplacé : tout revient au repos. */
  function reset() { held = false; D.throttle = D.brake = 0; Live.set(LIVE.THROTTLE, 0); Live.set(LIVE.BRAKE, 0); ui.rev && ui.rev.classList.remove('on'); stop(); }

  const dial = { max: 0, needle: null };
  function buildDial() {
    const op = Store.cfg.operating, max = Math.ceil(Math.max(op.limiter_rpm, op.redline_rpm) * 1.04 / 1000) * 1000, key = max + ':' + op.redline_rpm; if (dial.key === key) return; dial.key = key; dial.max = max;
    const A = (r) => (-210 + 240 * r / max) * DEG, P = (r, R) => [100 + R * Math.cos(A(r)), 100 + R * Math.sin(A(r))], arc = (a, b, R) => { const p = P(a, R), q = P(b, R); return `M${p}A${R} ${R} 0 ${240 * (b - a) / max > 180 ? 1 : 0} 1 ${q}`; }, st = max > 13000 ? 2000 : 1000, kids = [svg('path', { d: arc(0, max, 86), class: 'd-track' }), svg('path', { d: arc(op.redline_rpm, max, 86), class: 'd-red' })];
    for (let r = 0; r <= max; r += st / 2) { const big = r % st === 0, p = P(r, 81), q = P(r, big ? 70 : 76); kids.push(svg('line', { x1: p[0], y1: p[1], x2: q[0], y2: q[1], class: 'd-tick' })); if (big) { const t = P(r, 57); kids.push(svg('text', { x: t[0], y: t[1], class: 'd-num' }, r / 1000)); } }
    dial.needle = svg('line', { x1: 100, y1: 100, x2: 100, y2: 100, class: 'd-needle' }); kids.push(dial.needle, svg('circle', { cx: 100, cy: 100, r: 6, class: 'd-hub' }), svg('text', { x: 100, y: 176, class: 'd-num' }, '× 1000 tr/min')); ui.dial.replaceChildren(...kids); dial.P = P;
  }

  const TILES = [
    ['Couple', 'Nm', (s) => fmt(s('torque'), Math.abs(s('torque')) < 100 ? 1 : 0)], ['Puissance', 'ch', (s) => fmt(s('power') == null ? null : s('power') * 1.35962, 1)], ['Dépression', 'mbar', (s) => fmt(s('map') == null ? null : Math.max(0, (Store.cfg.operating.ambient_pa ?? 101325) / 100 - s('map') * 1000))],
    ['Lambda', '', (s) => (s('cut') > 0.5 ? 'coupure' : s('lambda') > 3 ? '–' : fmt(s('lambda'), 2))], ['Avance', '°', (s) => fmt(s('ign'), 1)], ['Échapp.', '°C', (s) => fmt(s('egt') == null ? null : s('egt') - 273.15)], ['Rempl.', '%', (s) => fmt(s('ve') == null ? null : s('ve') * (s('ve') > 3 ? 1 : 100))], ['Marge cliq.', '%', (s) => fmt(s('knock') == null ? null : s('knock') * 100)],
  ];
  function mount(host) {
    const thr = Ctl.num('Gaz', '%', 0, 100, 1, () => D.throttle * 100, null, { min: 0, max: 100, live: (v) => { if (D.seq) { endSeq(); refresh(); } D.throttle = v / 100; Live.set(LIVE.THROTTLE, D.throttle); } }), brk = Ctl.num('Frein', 'Nm', 0, 600, 5, () => D.brake, null, { min: 0, max: 3000, live: (v) => { if (D.seq) { endSeq(); refresh(); } D.brake = v; Live.set(LIVE.BRAKE, v); }, hint: 'Couple résistant appliqué au vilebrequin', top: () => Math.ceil(Store.displacement() * 0.16 / 50) * 50 }), tgt = Ctl.num('Régime', 'tr/min', 500, 12000, 50, () => D.target, null, { min: 200, max: 25000, top: () => Store.cfg.operating.limiter_rpm, live: (v) => { D.target = v; Live.set(LIVE.TARGET, v); if (D.seq) endSeq(); if (!D.imposed) { D.imposed = true; Live.set(LIVE.MODE, 1); refresh(); } } });
    ui = { thr, brk, tgt, dial: svg('svg', { viewBox: '0 0 200 186', class: 'dial', role: 'img', 'aria-label': 'Compte-tours' }), rpm: h('b', null, '0'), gear: h('span.gear'), state: h('span.state', { role: 'status' }), start: h('button', { type: 'button', id: 'start', title: 'Un clic, ou maintenir comme une clé de contact (touche D)' }, 'Démarrer', h('kbd', null, 'D')), rev: h('button', { type: 'button', id: 'rev', title: 'Pleins gaz tant que c\'est tenu (touche G)' }, 'Accélérer', h('kbd', null, 'G')), ign: Ctl.btn('Arrêter', () => stop(), { title: 'Coupe le contact' }), imp: Ctl.check('Imposer le régime', () => D.imposed, (v) => { if (D.seq) endSeq(); D.imposed = v; if (v) { const r = Live.scalar('rpm'); if (r > 400) D.target = Math.round(r / 50) * 50; tgt.sync(); } Live.set(LIVE.TARGET, D.target); Live.set(LIVE.MODE, v ? 1 : 0); }, { live: true, hint: 'Le banc maintient le régime, quel que soit le couple' }), lim: h('span.flag', null, 'rupteur'), knock: h('span.flag', null, 'cliquetis'), seq: h('select', { id: 'seq', 'aria-label': 'Séquence de conduite', onchange: (e) => play(e.target.value) }, h('option', { value: '' }, 'Séquence de conduite'), Object.entries(SEQ).map(([k, s]) => h('option', { value: k }, s.name))), stop: Ctl.btn('Arrêter la séquence', () => play('')), bar: h('i') };
    ui.tiles = TILES.map(([l, u]) => { const b = h('b', null, '–'); return { b, el: h('div', null, h('span', null, l), h('span', null, b, u ? ' ' + u : '')) }; });
    const mix = (l, k, max = 2) => Ctl.num(l, '×', 0, max, 0.05, () => D.mix[k], null, { min: 0, max: 8, live: (v) => { D.mix[k] = v; mixer(); } });
    host.append(h('div.tach', null, ui.dial, h('div.rpm', null, ui.rpm, h('span', null, 'tr/min'), ui.gear, ui.state)), h('div.cmd', null,
      h('div.row', null, ui.start, ui.ign, ui.rev, ui.seq, ui.stop), h('span.seqbar', null, ui.bar), h('div.nums', null, thr, brk, tgt), h('div.row', null, ui.imp, h('span.grow'), ui.lim, ui.knock),
      h('details', null, h('summary', null, 'Mixage du son'), h('div.nums', null, mix('Échappement', 'ex'), mix('Admission', 'in'), mix('Mécanique', 'mech'), Ctl.num('Distance d\'écoute', 'm', 0.5, 30, 0.5, () => D.mix.dist, null, { min: 0.3, max: 200, live: (v) => { D.mix.dist = v; mixer(); } })))), h('div.tiles', null, ui.tiles.map((t) => t.el))); refresh();
    hold(ui.rev, () => rev(true), () => rev(false)); hold(ui.start, press, unpress);
    const typing = (e) => /^(INPUT|TEXTAREA|SELECT)$/.test(e.target.tagName) && !/^(range|checkbox)$/.test(e.target.type), key = (e) => (e.ctrlKey || e.metaKey || e.altKey ? '' : e.key.toLowerCase());
    addEventListener('keydown', (e) => { if (e.repeat || typing(e)) return; if (key(e) === 'd') press(); else if (key(e) === 'g') rev(true); });
    addEventListener('keyup', (e) => { if (key(e) === 'd') unpress(); else if (key(e) === 'g') rev(false); }); addEventListener('blur', () => { unpress(); rev(false); });
  }
  /** Bouton tenu, au doigt, à la souris ou au clavier. */
  function hold(b, on, off) {
    b.addEventListener('pointerdown', (e) => { if (e.button) return; b.setPointerCapture(e.pointerId); on(); }); ['pointerup', 'pointercancel', 'lostpointercapture', 'blur'].forEach((n) => b.addEventListener(n, off));
    b.addEventListener('keydown', (e) => { if (e.key === ' ' || e.key === 'Enter') { e.preventDefault(); if (!e.repeat) on(); } }); b.addEventListener('keyup', (e) => { if (e.key === ' ' || e.key === 'Enter') off(); }); b.addEventListener('contextmenu', (e) => e.preventDefault());
  }
  // Appui bref : le démarreur reste engagé jusqu'à la prise. Appui long : il s'arrête au relâchement.
  let pressT = 0;
  function press() { if (pressT) return; pressT = performance.now(); crank(); }
  function unpress() { if (!pressT) return; const long = performance.now() - pressT > 300; pressT = 0; if (long) release(); }
  let held = false;
  /** Pleins gaz tant que c'est tenu ; le réglage du curseur revient ensuite. */
  function rev(on) { if (on === held) return; held = on; if (on && D.seq) { endSeq(); refresh(); } Live.set(LIVE.THROTTLE, on ? 1 : D.throttle); ui.rev.classList.toggle('on', on); if (on && D.status === 'run') D.revved = true; }
  function blip() { if (D.status !== 'run') { toast('Démarrez d\'abord le moteur.'); return; } rev(true); setTimeout(() => rev(false), 600); }
  function refresh() {
    if (!ui.ign) return; const run = D.status === 'run'; ui.state.textContent = STATUS[D.status]; ui.state.className = 'state ' + D.status;
    ui.start.disabled = run; ui.ign.disabled = !D.ignition; ui.start.classList.toggle('on', D.starter); ui.start.classList.toggle('main', !run && !D.starter);
    for (const x of [...ui.tgt.querySelectorAll('input'), ...ui.imp.querySelectorAll('input')]) x.disabled = !run;
    ui.imp.sync(); ui.thr.sync(); ui.brk.sync(); ui.tgt.sync(); ui.seq.value = D.seq ? D.seq.id : waiting || ''; ui.stop.hidden = !D.seq; ui.bar.parentNode.hidden = !D.seq;
  }
  /** Démarrage, prise, calage : suivi à chaque état reçu, même si la page n'est pas affichée. */
  function follow() {
    const now = performance.now(), rpm = Live.scalar('rpm') || 0; if (now - lastT > 500) starterT += now - lastT - 500;      // démarreur compté en temps utile, pas en attente de calcul
    lastT = now;      // le démarreur compte en temps simulé, pas en attente de calcul
    if (D.status === 'crank' || D.status === 'coast') {
      if (rpm > Math.max(480, 0.5 * Store.cfg.operating.idle_rpm)) { setStarter(false); D.status = 'run'; const w = waiting; waiting = null; refresh(); if (w) play(w); }
      else if (D.status === 'coast') { if (rpm < 60) stop(); }
      else if (now - starterT > 4000) { stop(); toast('Le moteur n\'a pas démarré. Vérifiez l\'alimentation, les bougies et le frein.', 'bad'); }
    } else if (D.status === 'run' && rpm < 60) stop('stall');
  }
  let shown = 0;
  function tick(now) {
    if (!ui.rpm) return; const rpm = Live.scalar('rpm') || 0; buildDial(); shown += (rpm - shown) * 0.35; const p = dial.P(clamp(shown, 0, dial.max), 74); dial.needle.setAttribute('x2', p[0]); dial.needle.setAttribute('y2', p[1]);
    if (Live.scalar('limiter') > 0.5) limiterT = now;
    if (now - (tick.last || 0) < 100) return; tick.last = now; const s = (n) => Live.scalar(n); ui.rpm.textContent = fmt(rpm < 1500 ? rpm : Math.round(rpm / 10) * 10); TILES.forEach((t, i) => { ui.tiles[i].b.textContent = Live.still || !Live.state ? '–' : t[2](s); }); ui.lim.classList.toggle('on', now - limiterT < 400); ui.knock.classList.toggle('on', isNum(s('knock')) && s('knock') < 0 && rpm > 500);
    if (D.seq && Live.seqT >= 0) { let g = ''; for (const [t, x] of D.seq.gears) if (Live.seqT >= t) g = x; ui.gear.textContent = g; ui.bar.style.width = clamp(Live.seqT / D.seq.total, 0, 1) * 100 + '%'; } else ui.gear.textContent = '';
  }
  Live.on((t) => { if (t === 'state') follow(); else if (t === 'layout') { lastT = starterT = performance.now(); } else if (t === 'seqEnd') { D.seq = null; refresh(); } });
  return Object.assign(D, { mount, tick, send, crank, stop, reset, refresh, play, blip });
})();
