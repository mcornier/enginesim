'use strict';
// Banc d'essai : pool de workers, un régime par tâche, puis exploitation des points.
const Dyno = {
  pool: [], points: new Map(), run: 0, queue: [], total: 0, busy: 0, stale: false, auto: false, throttle: 1, quality: 1, count: 16, memory: null, version: 0, times: [], errors: 0, source: null, subs: new Set(),
  get running() { return this.busy > 0 || this.queue.length > 0; },
  on(f) { this.subs.add(f); }, emit() { this.version++; this.subs.forEach((f) => f()); },
  /** Deux cœurs restent libres : l'interface et le moteur en direct. */
  size() { return clamp((navigator.hardwareConcurrency || 4) - 2, 1, 6); },
  /** Régimes régulièrement répartis, servis du plus grossier au plus fin pour que la courbe se forme vite. */
  schedule() {
    const op = Store.cfg.operating, a = Math.max(1000, Math.min(op.idle_rpm * 1.15, op.redline_rpm * 0.3)), b = Math.min(op.limiter_rpm, op.redline_rpm * 1.03), n = this.count, r = Array.from({ length: n }, (_, i) => Math.round(lerp(a, b, i / (n - 1)) / 50) * 50), out = [], seen = new Set(), ref = Store.reference();
    // Les régimes annoncés par le constructeur sont calculés exactement : l'écart se lit au même régime.
    if (ref) [ref.torque_rpm, ref.power_rpm].forEach((x) => { if (x > a && x < b) { let k = 1; r.forEach((v, i) => { if (i && i < n - 1 && Math.abs(v - x) < Math.abs(r[k] - x)) k = i; }); r[k] = x; } });
    for (let s = 8; s >= 1; s >>= 1) for (let i = n - 1; i >= 0; i -= s) if (!seen.has(i)) { seen.add(i); out.push(r[i]); } return out;
  },
  start() {
    this.stop(); this.points = new Map(); this.stale = false; this.errors = 0; this.run++; this.key = this.stamp(); this.cfg = JSON.stringify(Store.cfg); this.queue = this.schedule(); this.total = this.queue.length; this.t0 = performance.now(); Live.post({ type: 'bench', on: true });
    while (this.pool.length < Math.min(this.size(), this.total)) this.spawn(); this.pool.forEach((w) => this.next(w)); this.emit();
  },
  spawn() {
    const w = Workers.spawn('dyno'); w.ready = false; w.job = null; this.pool.push(w); w.postMessage({ type: 'init', source: this.source });
    w.onmessage = ({ data: m }) => {
      if (m.type === 'ready') { w.ready = true; this.next(w); return; }
      if (m.type === 'fatal') { this.crash(w, m.message); return; }
      this.busy--; w.job = null; if (m.run !== this.run) { this.next(w); return; }
      if (m.point.error) { if (!this.errors++) toast('Banc : ' + m.point.error, 'bad'); } else this.points.set(m.rpm, m.point); this.next(w); if (!this.running) { this.took = (performance.now() - this.t0) / 1000; this.release(); } this.emit();
    };
    w.onerror = (e) => { e.preventDefault(); this.crash(w, e.message); };
  },
  /** Banc fini : les workers rendent leur mémoire et leur cœur. */
  release() { this.pool.forEach((w) => w.terminate()); this.pool = []; Live.post({ type: 'bench', on: false }); },
  /** Un calcul qui tombe (panique wasm) ne doit pas bloquer le balayage : on remplace le worker. */
  crash(w, msg) { w.terminate(); this.pool = this.pool.filter((x) => x !== w); if (w.job) { this.busy--; this.errors++; } toast('Banc : un point a échoué (' + (msg || 'arrêt du calcul') + ')', 'bad'); if (this.queue.length && this.errors < 4) this.spawn(); else if (this.errors >= 4) this.queue = []; if (!this.running) this.release(); this.emit(); },
  /** Le moteur en direct manque de temps : le banc continue sur deux workers, les autres attendent. */
  next(w) {
    if (!w.ready || w.job || !this.queue.length || !this.pool.includes(w)) return;
    if (this.busy >= 2 && Live.load > 0.85) { setTimeout(() => this.next(w), 250); return; }
    const rpm = this.queue.shift(); w.job = rpm; this.busy++; w.postMessage({ type: 'point', run: this.run, cfg: this.cfg, rpm, throttle: this.throttle, quality: this.quality });
  },
  stop() { this.queue = []; this.busy = 0; this.release(); this.emit(); },
  /** Ce que les points représentent : réglage du moteur, puis options du banc. */
  stamp() { return [Store.canon(Store.cfg), [this.throttle, this.quality, this.count].join()]; },
  /** Compare au réglage mesuré : un retour en arrière rend les résultats de nouveau valables. */
  invalidate() {
    const now = this.stamp(), k = this.key || now, conf = now[0] !== k[0], diff = conf || now[1] !== k[1]; if (diff && this.running) this.stop();
    this.stale = diff && this.points.size > 0; this.why = conf ? 'La configuration a changé : ces résultats sont ceux du réglage précédent.' : 'Les options du banc ont changé : ces résultats sont ceux du passage précédent.'; this.emit(); if (diff && this.auto) this.later();
  },
  later: debounce(() => Dyno.start(), 900),
  sorted() { return [...this.points.values()].sort((a, b) => a.rpm - b.rpm); },
  memorize() { const p = this.sorted(); if (!p.length) return; this.memory = { name: Store.cfg.name, pts: p.map((q) => [q.rpm, q.torque_nm, q.power_kw]) }; this.emit(); },
};

const Results = (() => {
  const CH = 1.35962; let sel = null, cyl = 0, probeSel = null, charts = [], liveSpec = null, root = null, bar = {}, active = 'courbes', logPV = false; const smooth = { v: null };
  const pts = (k, f = (x) => x) => Dyno.sorted().filter((p) => isNum(p[k])).map((p) => [p.rpm, f(p[k])]), xr = () => { const op = Store.cfg.operating; return [0, Math.ceil(op.limiter_rpm / 500) * 500]; };
  const peak = (k) => Dyno.sorted().reduce((m, p) => (!m || p[k] > m[k] ? p : m), null);
  /** Point étudié : celui choisi, sinon le couple maximal. */
  const point = () => { const l = Dyno.sorted(); if (!l.length) return null; if (sel == null) return peak('torque_nm'); return l.reduce((a, b) => (Math.abs(b.rpm - sel) < Math.abs(a.rpm - sel) ? b : a)); };
  /** Libellé de sonde au numéro du constructeur (le cœur numérote par position). */
  const name = (q) => (isNum(q.cylinder) ? q.label.replace(/(cyl\.?\s*)\d+/i, 'cyl. ' + Store.cylNo(q.cylinder)).replace('Soupape admission', 'Soupape d\'admission,').replace('Soupape échappement', 'Soupape d\'échappement,') : q.label);
  const pick = (r) => { sel = r; refresh(true); };
  const add = (host, spec, o) => { const c = new Charts.Line(host, spec, o); charts.push(c); return c; };

  function toolbar() {
    bar.go = Ctl.btn('Passer au banc', () => (Dyno.running ? Dyno.stop() : Dyno.start()), { cls: 'main' }); bar.txt = h('span.muted', { role: 'status' }); bar.fill = h('i'); bar.track = h('span.seqbar', null, bar.fill); bar.stale = h('p.note.warnnote', { hidden: true });
    const opt = (label, k, list) => { const s = h('select', { 'aria-label': label, title: label, onchange: () => { Dyno[k] = +s.value; Dyno.invalidate(); } }, list.map(([v, t]) => h('option', { value: v }, t))); s.value = Dyno[k]; return s; };
    return h('div.benchbar', null, h('div.row', null, bar.go, opt('Ouverture des gaz', 'throttle', [[1, 'Pleins gaz'], [0.6, 'Gaz 60 %'], [0.3, 'Gaz 30 %'], [0.15, 'Gaz 15 %']]), opt('Nombre de régimes', 'count', [[8, '8 régimes'], [16, '16 régimes'], [28, '28 régimes']]), opt('Finesse', 'quality', [[0, 'Rapide'], [1, 'Normale'], [2, 'Fine']]), Ctl.check('Relance auto', () => Dyno.auto, (v) => { Dyno.auto = v; if (v && (Dyno.stale || !Dyno.points.size)) Dyno.start(); }, { live: true, hint: 'Relance le balayage après chaque modification' })), h('div.row', null, bar.track, bar.txt), bar.stale);
  }
  const rpmPicker = () => { const s = h('select', { 'aria-label': 'Régime étudié', onchange: () => pick(+s.value) }); s.fill = () => { const l = Dyno.sorted(), p = point(), key = l.map((q) => q.rpm).join(); if (s.key !== key) { s.key = key; s.replaceChildren(...l.map((q) => h('option', { value: q.rpm }, fmt(q.rpm) + ' tr/min'))); } if (p) s.value = p.rpm; s.disabled = !p; }; s.fill(); charts.push({ draw: s.fill }); return s; };

  // --- Courbes --------------------------------------------------------------------------------------
  function courbes(box) {
    const big = h('div.peaks'); charts.push({ draw: () => { const t = peak('torque_nm'), p = peak('power_kw'); big.replaceChildren(...[['Couple maximal', t && fmt(t.torque_nm, t.torque_nm < 100 ? 1 : 0), 'Nm', t && `à ${fmt(t.rpm)} tr/min`], ['Puissance maximale', p && fmt(p.power_kw * CH), 'ch', p && `${fmt(p.power_kw)} kW à ${fmt(p.rpm)} tr/min`]].map(([l, v, u, s]) => h('div', null, h('span', null, l), h('strong', null, v || '–', h('small', null, ' ' + u)), h('span.muted', null, s || 'en attente du banc')))); } });
    const mem = (i, f = 1) => (Dyno.memory ? [{ name: 'mémorisé', color: Theme.c.muted, dash: true, pts: Dyno.memory.pts.map((p) => [p[0], p[i] * f]) }] : []), ref = (k, rk, f, u) => { const r = Store.reference(); return r && r[k] > 0 && r[rk] > 0 ? [{ x: r[rk], y: r[k] * f, label: `constructeur ${fmt(r[k] * f)} ${u}` }] : []; };
    const memBtn = Ctl.btn('Mémoriser cette courbe', () => Dyno.memorize()), clr = Ctl.btn('Effacer la mémoire', () => { Dyno.memory = null; Dyno.emit(); }, { cls: 'link' }), memTxt = h('span.muted'); charts.push({ draw: () => { memBtn.disabled = !Dyno.points.size; clr.hidden = !Dyno.memory; memTxt.textContent = Dyno.memory ? 'Mémorisé : ' + Dyno.memory.name : ''; } });
    box.append(big, versus()); const A = h('div'), B = h('div'); box.append(A, B, h('div.row', null, memBtn, clr, memTxt));
    const running = () => Live.scalar('rpm');
    charts.liveLine = [add(A, () => ({ title: 'Couple', unit: 'Nm', xUnit: 'tr/min', x: xr(), empty: 'Lancez le banc pour tracer la courbe', series: [...mem(1), { name: 'ce réglage', color: Theme.c.s1, pts: pts('torque_nm'), dots: true, width: 2.5 }], marks: ref('torque_nm', 'torque_rpm', 1, 'Nm'), vline: running() }), { height: 210, onPickX: pick }), add(B, () => ({ title: 'Puissance', unit: 'ch', xUnit: 'tr/min', x: xr(), empty: 'Lancez le banc pour tracer la courbe', series: [...mem(2, CH), { name: 'ce réglage', color: Theme.c.s1, pts: pts('power_kw', (x) => x * CH), dots: true, width: 2.5 }], marks: ref('power_kw', 'power_rpm', CH, 'ch'), vline: running() }), { height: 210, onPickX: pick })];
    const g = h('div.multi'); box.append(g); const small = (title, unit, series, o = {}) => { const d = h('div'); g.append(d); add(d, () => ({ title, unit, xUnit: 'tr/min', x: xr(), zero: false, series: series(), ...o }), { height: 150, onPickX: pick }); }, one = (k, f, n) => () => [{ name: n, color: Theme.c.s1, pts: pts(k, f) }];
    small('Remplissage', '%', one('ve', (x) => x * (x > 3 ? 1 : 100)), { digits: 0 }); small('Pressions moyennes', 'bar', () => [['bmep_bar', 'effective (PME)', 's1'], ['imep_bar', 'indiquée', 's2'], ['fmep_bar', 'frottement', 's3'], ['pmep_bar', 'pompage', 's4']].map(([k, n, c]) => ({ name: n, color: Theme.c[c], pts: pts(k) })), { digits: 2 });
    small('Lambda', '', one('lambda'), { digits: 3 }); small('Consommation spécifique', 'g/kWh', one('bsfc_g_kwh'), { digits: 0 }); small('Température d\'échappement', '°C', one('egt_k', (x) => x - 273.15), { digits: 0 }); small(Extras.diesel(Store.cfg) ? 'Avance à l\'injection' : 'Avance à l\'allumage', '° av. PMH', one('ignition_deg')); small('Pression maximale', 'bar', one('pmax_bar')); if (!Extras.diesel(Store.cfg)) small('Marge au cliquetis', '', one('knock_margin'), { digits: 2 }); small('Débit d\'air', 'kg/h', one('air_kg_h'), { digits: 0 }); small('Bruit d\'échappement à 1 m', 'dB', one('sound_exhaust_db'), { digits: 1 });
  }

  /** Constructeur face au calcul, avec ce que valent les données d'origine. */
  function versus() {
    const r = Store.reference(); if (!r || !(r.power_kw > 0)) return h('div'); const el = h('div.versus'), body = h('tbody'), note = h('p.note', { hidden: true }), g = (typeof RELIABILITY === 'object' && RELIABILITY[Store.cfg.id]) || null;
    const at = (rpm) => Dyno.sorted().find((p) => Math.abs(p.rpm - rpm) < 1), pc = (v, x) => (isNum(v) ? `${v >= x ? '+' : '−'}${fmt(Math.abs(v / x - 1) * 100, 1)} %` : '–');
    charts.push({ draw: () => {
      const t = peak('torque_nm'), p = peak('power_kw'), nb = (t) => t.replace(/ /g, '\u00a0'), row = (l, ref, sim, gap) => h('tr', null, h('td.name', null, l), h('td.r', null, nb(ref)), h('td.r', null, nb(sim)), h('td.r', null, h('b', null, nb(gap)))), rpm = (x) => fmt(x) + ' tr/min', tr = at(r.torque_rpm), pr = at(r.power_rpm), W = (kw) => `${fmt(kw * CH)} ch`;
      body.replaceChildren(row('Couple maximal', `${fmt(r.torque_nm)} Nm`, t ? `${fmt(t.torque_nm)} Nm` : '–', pc(t && t.torque_nm, r.torque_nm)), row('obtenu à', rpm(r.torque_rpm), t ? rpm(t.rpm) : '–', pc(t && t.rpm, r.torque_rpm)), row('Puissance maximale', W(r.power_kw), p ? W(p.power_kw) : '–', pc(p && p.power_kw, r.power_kw)), row('obtenue à', rpm(r.power_rpm), p ? rpm(p.rpm) : '–', pc(p && p.rpm, r.power_rpm)), row(`Couple à ${rpm(r.torque_rpm)}`, `${fmt(r.torque_nm)} Nm`, tr ? `${fmt(tr.torque_nm)} Nm` : '–', pc(tr && tr.torque_nm, r.torque_nm)), row(`Puissance à ${rpm(r.power_rpm)}`, W(r.power_kw), pr ? W(pr.power_kw) : '–', pc(pr && pr.power_kw, r.power_kw)));
      const why = [Store.modified() && 'le moteur a été modifié', Dyno.throttle < 1 && 'le banc n\'est pas à pleins gaz'].filter(Boolean); note.hidden = !why.length; note.textContent = `Les écarts ne se comparent pas au moteur d'origine : ${why.join(' et ')}.`;
    } });
    const cut = (r.notes || '').search(/Non recoup/i), clean = (s) => s.replace(/^[^:]*:\s*/, '').replace(/\s*Ordre des cylindres dans la configuration.*$/, '').trim(), known = clean(cut < 0 ? r.notes || '' : r.notes.slice(0, cut)), guess = cut < 0 ? '' : clean(r.notes.slice(cut)), G = { A: 'cotes, performances et cames recoupées.', B: 'cotes et performances recoupées, le reste est estimé.', C: 'une partie des cotes ou des performances n\'est pas recoupée.' };
    el.append(h('div.scroll', null, h('table.edit', null, h('thead', null, h('tr', null, h('th'), h('th.r', null, 'Constructeur'), h('th.r', null, 'Simulé'), h('th.r', null, 'Écart'))), body)), note, h('details', null, h('summary', null, g ? `Fiabilité des données d'origine : ${g}, ${G[g]}` : 'Fiabilité des données d\'origine'), h('p', null, r.engine + '.'), known ? h('p', null, h('b', null, 'Recoupé : '), known) : null, guess ? h('p', null, h('b', null, 'Estimé ou à vérifier : '), guess) : null, (r.sources || []).filter((s) => /^https:\/\//.test(s)).map((s) => h('p', null, h('a', { href: s, target: '_blank', rel: 'noopener' }, s)))));
    return el;
  }

  // --- Pressions ------------------------------------------------------------------------------------
  function pressions(box) {
    const probes = () => { const p = point(); return p ? p.probes || [] : []; };
    /** Chemin des gaz du cylindre étudié : son admission, son primaire et tout ce qui suit. */
    const path = () => { const M = ExhaustModels, ex = Store.cfg.exhaust, ids = new Set(), go = (p) => { if (ids.has('ex:pipe:' + p.id)) return; ids.add('ex:pipe:' + p.id); ids.add('ex:node:' + p.to); ex.pipes.filter((q) => M.srcNode(q) === p.to).forEach(go); }; ex.pipes.filter((p) => M.srcCyl(p) === cyl).forEach(go); return ids; };
    const mine = (q) => (isNum(q.cylinder) ? q.cylinder === cyl : !/^ex:(pipe|node):/.test(q.id) || path().has(q.id)), chosen = () => probes().filter((q) => (probeSel ? probeSel.has(q.id) : mine(q)));
    const cs = h('select', { 'aria-label': 'Cylindre', onchange: () => { cyl = +cs.value; probeSel = null; build(); refresh(true); } }, Store.cfg.cylinders.map((_, i) => h('option', { value: i }, 'Cylindre ' + Store.cylNo(i)))); cyl = Math.min(cyl, Store.cfg.cylinders.length - 1); cs.value = cyl;
    const chips = h('div.chips'), rows = h('div.traces'), ranges = h('div.multi'), pv = h('div'); let built = '';
    const two = Extras.two(Store.cfg), shades = () => { const V = Store.cfg.valvetrain, P = Store.cfg.two_stroke, f = Geometry.firing(Store.cfg, cyl), z = (a, b, c) => ({ a: mod(a - 360 + f, 720), b: mod(b - 360 + f, 720), color: css(Theme.rgb(c), 0.1) }); if (Extras.two(Store.cfg)) return [180, 540].flatMap((m) => [z(m - P.transfer_duration_deg / 2, m + P.transfer_duration_deg / 2, 's1'), z(m - P.exhaust_duration_deg / 2, m + P.exhaust_duration_deg / 2, 's2')]); return [z(-V.intake.open_deg, 180 + V.intake.close_deg, 's1'), z(540 - V.exhaust.open_deg, 720 + V.exhaust.close_deg, 's2')]; };
    const tr = (a) => (a || []).map((v, i) => [i * 720 / a.length, v]).concat(a && a.length ? [[720, a[0]]] : []), find = (id) => probes().find((q) => q.id === id), X = { xUnit: '° vilebrequin', x: [0, 720], xTicks: [0, 90, 180, 270, 360, 450, 540, 630, 720], zero: false };
    function build() {
      const p = point(), key = p ? probes().map((q) => q.id).join() + '|' + cyl + '|' + (probeSel ? [...probeSel].join() : '') : ''; if (key === built) return; built = key; charts = charts.filter((c) => !c.temp); rows.replaceChildren(); ranges.replaceChildren(); chips.replaceChildren(); if (!p) { rows.append(h('p.muted', null, 'Passez au banc pour voir la pression à chaque niveau, de la bouche d\'admission à la sortie.')); return; }
      const temp = (host, spec, o) => { const d = h('div'); host.append(d); add(d, spec, o).temp = true; }, list = chosen();
      chips.append(...probes().filter((q) => probeSel || mine(q) || probes().length < 20).map((q) => h('button.chip', { type: 'button', 'aria-pressed': String(list.some((x) => x.id === q.id)), onclick: () => { const s = new Set(chosen().map((x) => x.id)); if (!s.delete(q.id)) s.add(q.id); probeSel = s; build(); refresh(true); } }, name(q))));
      temp(rows, () => { const q = point(), c = q && (q.cylinders || [])[cyl]; return { title: 'Cylindre ' + Store.cylNo(cyl), unit: 'bar', ...X, zero: true, noX: list.length > 0, shades: shades(), series: [{ color: Theme.c.s1, pts: tr(c && c.p_trace) }], vline: Live.angle, digits: 1 }; }, { height: 150 });
      list.forEach((q, i) => temp(rows, () => { const o = find(q.id); return { title: name(q), unit: 'bar', ...X, noX: i < list.length - 1, shades: shades(), series: [{ color: Theme.c.s1, pts: tr(o && o.trace) }], vline: Live.angle, digits: 3 }; }, { height: i < list.length - 1 ? 92 : 116 }));
      list.forEach((q) => temp(ranges, () => ({ title: name(q), unit: 'bar', xUnit: 'tr/min', x: xr(), zero: false, digits: 3, series: [{ color: Theme.c.s1, band: true, pts: Dyno.sorted().map((d) => { const o = (d.probes || []).find((y) => y.id === q.id); return o && [d.rpm, o.p_mean_bar, o.p_min_bar, o.p_max_bar]; }).filter(Boolean) }], vline: point() && point().rpm }), { height: 130, onPickX: pick }));
    }
    charts.push({ draw: build });
    box.append(h('div.row', null, cs, rpmPicker()), h('p.muted', null, (two ? 'Zones teintées : transferts (bleu) et lumière d\'échappement (orange) ouverts pour ce cylindre.' : 'Zones teintées : soupapes d\'admission (bleu) et d\'échappement (orange) ouvertes pour ce cylindre.') + ' Trait rouge : position actuelle du moteur 3D.'), chips, rows, h('h3', null, 'Minimum, moyenne et maximum selon le régime'), ranges, h('h3', null, 'Diagramme pression - volume'), Ctl.check('Échelle logarithmique', () => logPV, (v) => { logPV = v; refresh(true); }, { live: true }), pv);
    add(pv, () => { const p = point(), c = p && (p.cylinders || [])[cyl], v = c ? c.v_trace || [] : [], L = logPV ? Math.log10 : (x) => x, q = c ? c.p_trace.map((y, i) => [v[i], L(Math.max(0.05, y))]) : []; if (q.length) q.push(q[0]); return { title: `Cycle du cylindre ${Store.cylNo(cyl)}`, unit: logPV ? 'log10(bar)' : 'bar', xUnit: 'cm³', x: [0, v.length ? Math.max(...v) * 1.03 : 100], table: false, zero: !logPV, series: [{ color: Theme.c.s1, pts: q }], empty: 'En attente du banc', digits: 2 }; }, { height: 270 });
  }

  // --- Harmoniques ----------------------------------------------------------------------------------
  function harmoniques(box) {
    const db = (p, j) => { const o = p.orders || []; return Array.isArray(o[0]) ? o[Math.floor(j / 2)][j % 2] : isNum(o[j]) ? o[j] : -120; };
    const map = h('div'); const heat = new Charts.Heat(map, () => { const l = Dyno.sorted().filter((p) => p.orders), n = l.length ? l[0].orders.flat().length : 128, orders = Array.from({ length: n }, (_, j) => (j + 1) / 2), p = point(); let max = -Infinity; l.forEach((q) => { for (let j = 0; j < n; j++) max = Math.max(max, db(q, j)); }); return { rpms: l.map((q) => q.rpm), orders, max: Math.ceil(max / 5) * 5, z: (i, j) => db(l[i], j), sel: p ? l.indexOf(p) : -1 }; }, { height: 320, onPick: (i) => pick(Dyno.sorted().filter((p) => p.orders)[i].rpm) }); charts.push(heat);
    const s1 = h('div'), s2 = h('div'), s3 = h('div'); box.append(Ctl.section('Carte d\'harmoniques', h('p.muted', null, 'Niveau du bruit d\'échappement rayonné à 1 m. Ordre 1 = une fois par tour ; cliquer une ligne pour l\'étudier.'), map), h('div.row', null, rpmPicker()), s1, s3, s2);
    const n = Store.cfg.cylinders.length;
    add(s1, () => { const p = point(), m = p && p.orders ? p.orders.flat().length : 0, a = Array.from({ length: m }, (_, j) => [(j + 1) / 2, db(p, j)]), top = Math.max(...a.map((q) => q[1]), 0); return { title: p ? `Spectre par ordres à ${fmt(p.rpm)} tr/min` : 'Spectre par ordres', unit: 'dB', xUnit: 'ordre moteur', x: [0, 32], y: a.length ? [top - 70, top + 5] : [0, 100], series: [{ color: Theme.c.s1, pts: a, dots: true }], vline: n / 2, empty: 'En attente du banc' }; }, { height: 200 });
    add(s3, () => { const p = point(), w = (p && p.wave) || [], k = Math.max(1, Math.floor(w.length / 720)); return { title: 'Pression acoustique sur un cycle', unit: 'Pa', xUnit: '° vilebrequin', x: [0, 720], xTicks: [0, 180, 360, 540, 720], zero: false, table: false, series: [{ color: Theme.c.s1, pts: w.filter((_, i) => i % k === 0).map((v, i) => [i * k * 720 / w.length, v]) }], empty: 'En attente du banc', digits: 2 }; }, { height: 150 });
    // Spectre du son en direct, avec repères d'ordres.
    liveSpec = add(s2, () => { const d = smooth, out = []; if (d.v) { const df = d.sr / (2 * d.v.length); for (let i = 1; i < d.v.length && i * df < 2000; i++) out.push([i * df, d.v[i]]); } const top = out.reduce((m, p) => Math.max(m, p[1]), -80); return { title: 'Spectre du son en direct', unit: 'dB', tipUnit: 'dB', xUnit: 'Hz', x: [0, 2000], y: [top - 75, top + 6], table: false, digits: 0, series: [{ color: Theme.c.s1, pts: out, width: 1.5 }], shades: orderLines(d.rpm, n), empty: 'En attente du moteur' }; }, { height: 220 });
    s2.append(h('p.muted', null, `Bandes : multiples de l'ordre d'allumage (${fmt(n / 2, n % 2 ? 1 : 0)}). Le trait rouge du spectre par ordres marque le même ordre.`));
  }
  const orderLines = (rpm, n) => { if (!rpm) return []; const f = rpm / 60 * n / 2, o = []; for (let k = 1; k * f < 2000 && k <= 16; k++) o.push({ a: k * f - 4, b: k * f + 4, color: css(Theme.rgb('accent'), 0.22) }); return o; };
  Live.on((t, m) => {
    if (t !== 'pcm') return; const s = spectrum(m.pcm); if (!smooth.v || smooth.v.length !== s.length) smooth.v = new Float32Array(s.length).fill(-120); for (let i = 0; i < s.length; i++) { const d = 20 * Math.log10(s[i] + 1e-9); smooth.v[i] += (d - smooth.v[i]) * (d > smooth.v[i] ? 0.6 : 0.2); } smooth.sr = m.sr; smooth.rpm = m.rpm; if (liveSpec && active === 'harmoniques') liveSpec.draw();
  });

  const TABS = [['courbes', 'Courbes', courbes], ['pressions', 'Pressions', pressions], ['harmoniques', 'Harmoniques', harmoniques]];
  function render(id, box) { active = id; root = box; charts = []; liveSpec = null; const body = h('div.body'); box.replaceChildren(toolbar(), body); TABS.find((t) => t[0] === id)[2](body); Live.post({ type: 'spectrum', on: id === 'harmoniques' }); refresh(true); }
  let queued = false;
  function refresh(now) { if (!root) return; if (!now) { if (!queued) { queued = true; requestAnimationFrame(() => { queued = false; refresh(true); }); } return; } charts.slice().forEach((c) => c.draw()); status(); }
  function status() {
    if (!bar.go) return; const D = Dyno, n = D.points.size, run = D.running; bar.go.textContent = run ? 'Arrêter le banc' : D.stale ? 'Repasser au banc' : 'Passer au banc'; bar.track.hidden = !run; bar.fill.style.width = (D.total ? (D.total - D.queue.length - D.busy) / D.total * 100 : 0) + '%'; bar.stale.hidden = !D.stale; bar.stale.textContent = D.why || ''; root.classList.toggle('stale', D.stale); bar.txt.textContent = run ? `${n} régimes sur ${D.total}` : n ? `${n} régimes calculés${D.took ? ` en ${fmt(D.took, 1)} s` : ''}` : '';
  }
  let lastTick = 0;
  /** Suit le moteur en direct (traits rouges), quelques fois par seconde. */
  function tick(now) { if (!root || !root.offsetParent || now - lastTick < (active === 'pressions' ? 66 : 250) || active === 'harmoniques') return; lastTick = now; if (active === 'courbes' && charts.liveLine) charts.liveLine.forEach((c) => c.draw()); if (active === 'pressions') charts.filter((c) => c.temp && c.root.parentNode.parentNode.className === 'traces').forEach((c) => c.draw()); }
  Dyno.on(() => refresh());
  return { TABS, render, refresh, tick, peak, pick, csv() { const c = [['rpm', 'regime_tr_min'], ['torque_nm', 'couple_Nm'], ['power_kw', 'puissance_kW'], ['ve', 'remplissage'], ['lambda', 'lambda'], ['bsfc_g_kwh', 'cse_g_kWh'], ['egt_k', 'T_echappement_K'], ['imep_bar', 'PMI_bar'], ['bmep_bar', 'PME_bar'], ['pmep_bar', 'pompage_bar'], ['fmep_bar', 'frottement_bar'], ['pmax_bar', 'Pmax_bar'], ['pmax_deg', 'angle_Pmax_deg'], ['ignition_deg', 'avance_deg'], ['knock_margin', 'marge_cliquetis'], ['air_kg_h', 'air_kg_h'], ['fuel_kg_h', 'carburant_kg_h'], ['sound_exhaust_db', 'bruit_dB']], n = (v) => (isNum(v) ? String(+v.toPrecision(6)).replace('.', ',') : ''); return '\ufeff' + [c.map((x) => x[1]).join(';'), ...Dyno.sorted().map((p) => c.map((x) => n(p[x[0]])).join(';'))].join('\r\n'); } };
})();
