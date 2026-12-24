'use strict';
// Diagrammes circulaires interactifs : distribution (360°) et allumage (720°).
const Dials = (() => {
  const pt = (a, r) => [150 + r * Math.sin(a * DEG), 150 - r * Math.cos(a * DEG)];
  const arc = (a, b, r) => { const p = pt(a, r), q = pt(b, r); return `M${p}A${r} ${r} 0 ${b - a > 180 ? 1 : 0} 1 ${q}`; };
  const wrap = (a) => mod(a + 180, 360) - 180;
  function dragger(root, handle, onAngle) {
    handle.addEventListener('pointerdown', (e) => {
      e.preventDefault(); handle.setPointerCapture(e.pointerId);
      const mv = (ev) => { const r = root.getBoundingClientRect(), k = 300 / r.width; onAngle(Math.atan2((ev.clientX - r.left) * k - 150, 150 - (ev.clientY - r.top) * k) / DEG); };
      const up = () => { handle.removeEventListener('pointermove', mv); handle.removeEventListener('pointerup', up); handle.removeEventListener('pointercancel', up); };
      handle.addEventListener('pointermove', mv); handle.addEventListener('pointerup', up); handle.addEventListener('pointercancel', up);
    });
  }
  function timing() {
    const root = svg('svg', { viewBox: '0 0 300 300', class: 'timing', role: 'group', 'aria-label': 'Diagramme de distribution, poignées déplaçables' });
    const HANDLES = [
      ['intake', 'open_deg', 'AOA', 112, (v) => -v, (a) => -wrap(a), [-60, 120]], ['intake', 'close_deg', 'RFA', 112, (v) => 180 + v, (a) => wrap(a - 180), [-40, 130]],
      ['exhaust', 'open_deg', 'AOE', 88, (v) => 180 - v, (a) => wrap(180 - a), [-40, 130]], ['exhaust', 'close_deg', 'RFE', 88, (v) => v, (a) => wrap(a), [-60, 120]],
    ];
    const names = { AOA: 'Avance ouverture admission', RFA: 'Retard fermeture admission', AOE: 'Avance ouverture échappement', RFE: 'Retard fermeture échappement' };
    const inA = svg('path', { class: 't-in' }), exA = svg('path', { class: 't-ex' }), hand = svg('line', { x1: 150, y1: 150, x2: 150, y2: 60, class: 't-hand' }), mid = [svg('text', { x: 150, y: 146, class: 't-mid' }), svg('text', { x: 150, y: 164, class: 't-mid' })];
    root.append(svg('circle', { cx: 150, cy: 150, r: 112, class: 't-ring' }), svg('circle', { cx: 150, cy: 150, r: 88, class: 't-ring' }), svg('line', { x1: 150, y1: 24, x2: 150, y2: 276, class: 't-axis' }), svg('text', { x: 150, y: 2, class: 't-lab' }, 'PMH'), svg('text', { x: 150, y: 304, class: 't-lab' }, 'PMB'), inA, exA, hand, ...mid);
    const hs = HANDLES.map(([set, key, name, r, toA, toV, lim]) => {
      const c = svg('circle', { r: 9, class: set === 'intake' ? 't-h in' : 't-h ex', tabindex: 0, role: 'slider', 'aria-label': names[name] }), hit = svg('circle', { r: 20, fill: 'transparent', style: 'cursor:grab;touch-action:none' }), t = svg('text', { class: 't-val' }); root.append(t, c, hit);
      const put = (v) => Store.change((cfg) => { cfg.valvetrain[set][key] = clamp(Math.round(v), ...lim); }, { key: 'dist' + name });
      dragger(root, hit, (a) => put(toV(a))); c.addEventListener('keydown', (e) => { const d = { ArrowUp: 1, ArrowRight: 1, ArrowDown: -1, ArrowLeft: -1 }[e.key]; if (d) { e.preventDefault(); put(Store.cfg.valvetrain[set][key] + d); } });
      return () => { const v = Store.cfg.valvetrain[set][key], a = toA(v), p = pt(a, r), q = pt(a, r === 112 ? 134 : 62); for (const n of [c, hit]) { n.setAttribute('cx', p[0]); n.setAttribute('cy', p[1]); } c.setAttribute('aria-valuenow', v); t.setAttribute('x', clamp(q[0], 30, 270)); t.setAttribute('y', q[1] + 4); t.textContent = `${name} ${fmt(v)}°`; };
    });
    Ctl.watch(() => { const v = Store.cfg.valvetrain, i = v.intake, e = v.exhaust; inA.setAttribute('d', arc(-i.open_deg, 180 + i.close_deg, 112)); exA.setAttribute('d', arc(180 - e.open_deg, 360 + e.close_deg, 88)); hs.forEach((f) => f()); mid[0].textContent = 'croisement'; mid[1].textContent = fmt(i.open_deg + e.close_deg) + '°'; });
    root.tick = (cycle) => { const c = View3D.G && View3D.G.cyl[0]; if (!c) return; const p = pt(Geometry.local(c, cycle), 80); hand.setAttribute('x2', p[0]); hand.setAttribute('y2', p[1]); };
    return root;
  }
  /** Diagramme 2 temps : un tour, durées symétriques autour du PMB ; l'admission, autour du PMH. */
  function ports() {
    const root = svg('svg', { viewBox: '0 0 300 300', class: 'timing', role: 'group', 'aria-label': 'Diagramme des lumières, poignées déplaçables' }), hand = svg('line', { x1: 150, y1: 150, x2: 150, y2: 60, class: 't-hand' }), exA = svg('path', { class: 't-ex' }), trA = svg('path', { class: 't-in' }), inA = svg('path', { class: 't-in soft' }), mid = [svg('text', { x: 150, y: 146, class: 't-mid' }), svg('text', { x: 150, y: 164, class: 't-mid' })];
    root.append(...[112, 88, 62].map((r) => svg('circle', { cx: 150, cy: 150, r, class: 't-ring' })), svg('line', { x1: 150, y1: 24, x2: 150, y2: 276, class: 't-axis' }), svg('text', { x: 150, y: 2, class: 't-lab' }, 'PMH'), svg('text', { x: 150, y: 304, class: 't-lab' }, 'PMB'), exA, trA, inA, hand, ...mid);
    const hs = [['exhaust_duration_deg', 'Échap.', 'Durée d\'échappement', 112, 't-h ex', [100, 240]], ['transfer_duration_deg', 'Transf.', 'Durée des transferts', 88, 't-h in', [60, 200]]].map(([key, short, name, r, cls, lim]) => {
      const c = svg('circle', { r: 9, class: cls, tabindex: 0, role: 'slider', 'aria-label': name }), hit = svg('circle', { r: 20, fill: 'transparent', style: 'cursor:grab;touch-action:none' }), t = svg('text', { class: 't-val', x: r === 112 ? 262 : 38, y: 296, style: `fill:var(${r === 112 ? '--s2' : '--s1'})` }); root.append(t, c, hit);
      const put = (v) => Store.change((cfg) => { cfg.two_stroke[key] = clamp(Math.round(v), ...lim); }, { key: 'lum' + key }); dragger(root, hit, (a) => put(2 * (180 - Math.abs(wrap(a)))));
      c.addEventListener('keydown', (e) => { const d = { ArrowUp: 1, ArrowRight: 1, ArrowDown: -1, ArrowLeft: -1 }[e.key]; if (d) { e.preventDefault(); put(Store.cfg.two_stroke[key] + d); } });
      return (T) => { const v = T[key], a = 180 - v / 2, p = pt(a, r); for (const n of [c, hit]) { n.setAttribute('cx', p[0]); n.setAttribute('cy', p[1]); } c.setAttribute('aria-valuenow', v); t.textContent = `${short} ${fmt(v)}°`; };
    });
    Ctl.watch(() => { const t = Store.cfg.two_stroke; if (!t) return; const w = Extras.inlet(t), e = t.exhaust_duration_deg / 2, r = t.transfer_duration_deg / 2; exA.setAttribute('d', arc(180 - e, 180 + e, 112)); trA.setAttribute('d', arc(180 - r, 180 + r, 88)); inA.setAttribute('d', w ? arc(-w[0], w[1], 62) : ''); hs.forEach((f) => f(t)); mid[0].textContent = 'admission'; mid[1].textContent = w ? fmt(w[0] + w[1]) + '°' : 'par clapets'; });
    root.tick = (cycle) => { const c = View3D.G && View3D.G.cyl[0]; if (!c) return; const p = pt(Geometry.local(c, cycle), 80); hand.setAttribute('x2', p[0]); hand.setAttribute('y2', p[1]); }; return root;
  }
  function firing() {
    const span = Extras.two(Store.cfg) ? 360 : 720, k2 = 360 / span;
    const root = svg('svg', { viewBox: '0 0 300 300', class: 'timing', role: 'group', 'aria-label': `Cadran d'allumage sur ${span} degrés` }), hand = svg('line', { x1: 150, y1: 150, x2: 150, y2: 60, class: 't-hand' });
    root.append(svg('circle', { cx: 150, cy: 150, r: 108, class: 't-ring thick' })); for (let a = 0; a < span; a += span / 8) { const p = pt(a * k2, 90), q = pt(a * k2, 72); root.append(svg('line', { x1: pt(a * k2, 98)[0], y1: pt(a * k2, 98)[1], x2: p[0], y2: p[1], class: 't-axis' }), svg('text', { x: q[0], y: q[1] + 4, class: 't-lab' }, a + '°')); } root.append(hand);
    const set = (i, f) => Store.change((c) => { c.cylinders[i].crank_offset_deg = mod(Math.round(360 - f + c.banks[c.cylinders[i].bank].angle_deg), 720); }, { key: 'feu' + i });
    const hs = Store.cfg.cylinders.map((_, i) => {
      const g = svg('g', { tabindex: 0, role: 'slider', 'aria-label': `Allumage du cylindre ${Store.cylNo(i)}`, class: 't-cyl' }, svg('circle', { r: 13 }), svg('text', { y: 4.5 }, Store.cylNo(i))); g.style.cssText = 'cursor:grab;touch-action:none'; root.append(g); dragger(root, g, (a) => set(i, mod(a, 360) / k2));
      g.addEventListener('keydown', (e) => { const d = { ArrowUp: 1, ArrowRight: 1, ArrowDown: -1, ArrowLeft: -1 }[e.key]; if (d) { e.preventDefault(); set(i, Geometry.firing(Store.cfg, i) + d); } }); return g;
    });
    Ctl.watch(() => { const seen = {}; hs.forEach((g, i) => { if (!Store.cfg.cylinders[i]) return; const f = mod(Geometry.firing(Store.cfg, i), span), k = Math.round(f / 12), n = (seen[k] = (seen[k] || 0) + 1) - 1, p = pt(f * k2, 108 + n * 26); g.setAttribute('transform', `translate(${p})`); g.setAttribute('aria-valuenow', Math.round(f)); g.classList.toggle('dead', !!Store.cfg.cylinders[i].dead); }); });
    root.tick = (cycle) => { const p = pt(mod(cycle, span) * k2, 96); hand.setAttribute('x2', p[0]); hand.setAttribute('y2', p[1]); }; return root;
  }
  return { timing, ports, firing };
})();
