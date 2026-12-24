'use strict';
// Contrôles de formulaire liés à la configuration. Chaque contrôle sait se resynchroniser.
const Ctl = {
  syncs: [], uid: 0,
  reset() { this.syncs = []; },
  sync() { this.syncs.forEach((f) => f()); },
  watch(f) { this.syncs.push(f); f(); },

  /** Curseur + champ numérique. set(cfg, valeur) modifie la config. */
  num(label, unit, min, max, step, get, set, o = {}) {
    const id = 'c' + ++this.uid, key = o.key || label, d = o.digits ?? (step < 0.1 ? 2 : step < 1 ? 1 : 0);
    const range = h('input', { type: 'range', min, max, step, 'aria-label': label, tabindex: -1 }), field = h('input', { type: 'number', id, step, inputmode: 'decimal', min: o.min, max: o.max });
    const apply = (v, from) => {
      if (!isNum(v)) return; v = clamp(v, o.min ?? -Infinity, o.max ?? Infinity);
      if (from === field) range.value = v; else field.value = +v.toFixed(3);
      if (o.live) o.live(v); else Store.change((c) => set(c, v), { key, structural: false });
    };
    range.addEventListener('input', () => apply(+range.value, range));
    field.addEventListener('change', () => { if (field.value === '') { sync(); return; } apply(+field.value.replace(',', '.'), field); sync(); });
    field.addEventListener('keydown', (e) => { if (e.key === 'Enter') field.blur(); });
    const sync = () => { if (o.top) range.max = o.top(); const v = o.live ? get() : get(Store.cfg); if (document.activeElement !== field) field.value = isNum(v) ? +v.toFixed(Math.max(d, 2)) : ''; range.value = isNum(v) ? v : min; range.style.setProperty('--f', clamp((range.value - min) / (range.max - min), 0, 1)); };
    range.addEventListener('input', () => range.style.setProperty('--f', (range.value - min) / (range.max - min)));
    if (!o.live) this.syncs.push(sync); sync();
    const el = h('div.num', { title: o.hint }, h('label', { for: id }, label), h('span.field', null, field, unit ? h('i', null, unit) : null), range, o.note ? h('small', null, o.note) : null); el.sync = sync; return el;
  },
  /** Champ numérique compact, pour les tableaux. */
  cell(label, get, set, o = {}) {
    const f = h('input', { type: 'number', step: o.step || 1, 'aria-label': label, inputmode: 'decimal' });
    f.addEventListener('change', () => { const v = +f.value.replace(',', '.'); if (f.value !== '' && isNum(v)) Store.change((c) => set(c, clamp(v, o.min ?? 0, o.max ?? 1e6)), { structural: !!o.structural }); sync(); });
    f.addEventListener('keydown', (e) => { if (e.key === 'Enter') f.blur(); });
    const sync = () => { if (document.activeElement !== f) { const v = get(Store.cfg); f.value = isNum(v) ? +v.toFixed(o.digits ?? 2) : ''; } }; this.syncs.push(sync); sync(); return f;
  },
  select(label, options, get, set, o = {}) {
    const id = 'c' + ++this.uid, s = h('select', { id, 'aria-label': label }, options.map(([v, t]) => h('option', { value: v }, t)));
    s.addEventListener('change', () => Store.change((c) => set(c, s.value), { structural: o.structural !== false }));
    const sync = () => { s.value = get(Store.cfg); }; this.syncs.push(sync); sync(); return o.bare ? s : h('div.sel', null, h('label', { for: id }, label), s);
  },
  check(label, get, set, o = {}) {
    const i = h('input', { type: 'checkbox' }); i.addEventListener('change', () => { if (o.live) set(i.checked); else Store.change((c) => set(c, i.checked), { structural: o.structural !== false }); });
    const sync = () => { i.checked = o.live ? get() : !!get(Store.cfg); }; if (!o.live) this.syncs.push(sync); sync(); const el = h('label.check', { title: o.hint }, i, h('span', null, label)); el.sync = sync; return el;
  },
  text(label, get, set) { const i = h('input', { type: 'text', 'aria-label': label, value: get(Store.cfg) }); i.addEventListener('change', () => Store.change((c) => set(c, i.value || label), { structural: true })); return i; },
  btn(text, onclick, o = {}) { return h('button' + (o.cls ? '.' + o.cls : ''), { type: 'button', onclick, title: o.title, 'aria-label': o.aria, disabled: o.disabled }, text); },
  /** Valeur dérivée, recalculée à chaque changement. */
  out(label, fn, unit) { const b = h('b'), u = h('span', null, unit ? ' ' + unit : ''); this.watch(() => { const t = fn(); b.textContent = t; u.hidden = !/\d/.test(t); }); return h('div.out', null, h('span', null, label), h('span', null, b, u)); },
  section(title, ...kids) { return h('section', null, title ? h('h3', null, title) : null, ...kids); },
  grid(...kids) { return h('div.nums', null, ...kids); },

  /** Éditeur de tronçons [{length_mm, d_in_mm, d_out_mm}]. */
  segments(get, o = {}) {
    const list = get(Store.cfg), rm = (i) => Store.change((c) => get(c).splice(i, 1), { structural: true });
    return h('div.scroll', null, h('table.edit', null, h('thead', null, h('tr', null, ['Longueur', 'Ø entrée', 'Ø sortie', ''].map((t) => h('th', null, t, t ? h('i', null, ' mm') : null)))),
      h('tbody', null, list.map((_, i) => h('tr', null,
        h('td', null, this.cell('Longueur en mm', (c) => (get(c)[i] || {}).length_mm, (c, v) => { get(c)[i].length_mm = v; }, { min: 5, max: 6000, step: 5 })),
        h('td', null, this.cell('Diamètre d\'entrée en mm', (c) => (get(c)[i] || {}).d_in_mm, (c, v) => { get(c)[i].d_in_mm = v; }, { min: 5, max: 300 })),
        h('td', null, this.cell('Diamètre de sortie en mm', (c) => (get(c)[i] || {}).d_out_mm, (c, v) => { get(c)[i].d_out_mm = v; }, { min: 5, max: 300 })),
        h('td', null, list.length > 1 ? this.btn('Retirer', () => rm(i), { cls: 'link' }) : null))),
      o.single ? null : h('tr', null, h('td', { colSpan: 4 }, this.btn('Ajouter un tronçon', () => Store.change((c) => { const l = get(c), z = l[l.length - 1]; l.push({ length_mm: 100, d_in_mm: z.d_out_mm, d_out_mm: z.d_out_mm }); }, { structural: true }), { cls: 'link' }))))));
  },
  /** Courbe par points [[régime, valeur], ...]. */
  points(label, unit, get, dflt, o = {}) {
    const list = get(Store.cfg) || [], edit = o.ensure || get;
    return h('details', { open: list.length > 0 }, h('summary', null, label, h('span.muted', null, list.length ? ` ${list.length} points` : ' fixe')), h('table.edit', null, h('tbody', null, list.map((_, i) => h('tr', null,
      h('td', null, this.cell('Régime', (c) => (get(c)[i] || [])[0], (c, v) => { get(c)[i][0] = v; get(c).sort((a, b) => a[0] - b[0]); }, { step: 100, max: 25000, structural: true })), h('td', null, 'tr/min'),
      h('td', null, this.cell(label, (c) => (get(c)[i] || [])[1], (c, v) => { get(c)[i][1] = v; }, { min: o.min ?? -90, max: o.max ?? 90, step: o.step || 1 })), h('td', null, unit),
      h('td', null, list.length > (o.keep || 0) ? this.btn('Retirer', () => Store.change((c) => edit(c).splice(i, 1), { structural: true }), { cls: 'link' }) : null))))),
      this.btn(list.length ? 'Ajouter un point' : 'Rendre variable', () => Store.change((c) => { const l = edit(c), op = c.operating; if (!l.length) l.push([op.idle_rpm, dflt], [op.redline_rpm, dflt]); else l.push([Math.min(25000, l[l.length - 1][0] + 1000), l[l.length - 1][1]]); }, { structural: true }), { cls: 'link' }));
  },
};

/** Cartographie Map2 éditable. o: {get, step, digits, min, max, kind:'lambda'|'seq', unit, label} */
class MapGrid {
  constructor(o) {
    this.o = o; this.sel = null; this.step = o.step; this.root = h('div.map');
    this.table = h('table.maptable', { tabIndex: 0, 'aria-label': o.label }); this.dot = h('div.mapdot', { hidden: true }); this.wrap = h('div.scroll.mapwrap', null, h('div.mapin', null, this.table, this.dot)); this.info = h('span.muted');
    const stepIn = h('input', { type: 'number', step: 'any', value: o.step, 'aria-label': 'Pas', onchange: (e) => { this.step = Math.abs(+e.target.value) || o.step; } }), setIn = h('input', { type: 'number', step: 'any', 'aria-label': 'Valeur à fixer', placeholder: 'valeur', onkeydown: (e) => { if (e.key === 'Enter' && e.target.value !== '') this.apply(() => +e.target.value); } });
    this.root.append(h('div.row.maptools', null, Ctl.btn('−', () => this.apply((v) => v - this.step), { title: 'Diminuer la sélection (touche −)', aria: 'Diminuer' }), Ctl.btn('+', () => this.apply((v) => v + this.step), { title: 'Augmenter la sélection (touche +)', aria: 'Augmenter' }),
      h('label.inline', null, 'pas', stepIn), h('label.inline', null, 'fixer à', setIn), Ctl.btn('Interpoler', () => this.interpolate(), { title: 'Interpole entre les coins de la sélection (touche I)' }), Ctl.btn('Lisser', () => this.smooth()), Ctl.btn('Tout', () => this.selectAll())), this.wrap,
      h('div.row', null, this.info, h('span.grow'), Ctl.btn('+ régime', () => this.addCol(), { cls: 'link' }), Ctl.btn('− régime', () => this.delCol(), { cls: 'link' }), Ctl.btn('+ charge', () => this.addRow(), { cls: 'link' }), Ctl.btn('− charge', () => this.delRow(), { cls: 'link' })));
    this.build(); this.events(); Ctl.syncs.push(() => this.paint());
  }
  get m() { return this.o.get(Store.cfg); }
  build() {
    const m = this.m; this.cells = m.load.map(() => []);
    const axis = (kind, i) => { const f = Ctl.cell(kind === 'rpm' ? 'Régime de la colonne' : 'Charge de la ligne', (c) => { const v = this.o.get(c)[kind][i]; return kind === 'load' && isNum(v) ? Math.round(v * 1000) / 10 : v; }, (c, v) => { const a = this.o.get(c)[kind], x = kind === 'load' ? v / 100 : v, e = kind === 'load' ? 0.005 : 10; a[i] = clamp(x, i ? a[i - 1] + e : 0, i < a.length - 1 ? a[i + 1] - e : Infinity); }, { step: kind === 'rpm' ? 100 : 5 }); return f; };
    const rows = m.load.map((_, l) => h('tr', null, h('th', null, axis('load', l), h('i', null, '%')), m.rpm.map((__, r) => { const td = h('td'); td._at = [l, r]; this.cells[l][r] = td; return td; }))).reverse();
    this.table.replaceChildren(h('thead', null, h('tr', null, h('th.corner', null, 'charge \\ tr/min'), m.rpm.map((_, r) => h('th', null, axis('rpm', r))))), h('tbody', null, rows)); this.paint();
  }
  paint() {
    const m = this.m; if (!m || m.load.length !== this.cells.length || m.rpm.length !== this.cells[0].length) return;
    const all = m.values.flat(), lo = Math.min(...all), hi = Math.max(...all);
    m.load.forEach((_, l) => m.rpm.forEach((__, r) => {
      const v = m.values[l][r], td = this.cells[l][r]; if (this.editing !== td) td.textContent = fmt(v, this.o.digits);
      const col = this.o.kind === 'lambda' ? mix(Theme.rgb('card'), Theme.rgb(v < 1 ? 'hot' : 'cold'), clamp(Math.abs(v - 1) / 0.25, 0, 1) * 0.75) : mix(Theme.rgb('card'), Theme.rgb('s1'), 0.06 + 0.72 * (hi > lo ? (v - lo) / (hi - lo) : 0));
      td.style.background = css(col); td.style.color = 0.3 * col[0] + 0.59 * col[1] + 0.11 * col[2] > 125 ? '#16181d' : '#ffffff'; const s = this.sel; td.classList.toggle('on', !!s && l >= Math.min(s.a[0], s.b[0]) && l <= Math.max(s.a[0], s.b[0]) && r >= Math.min(s.a[1], s.b[1]) && r <= Math.max(s.a[1], s.b[1]));
    }));
    const n = this.each().length; this.info.textContent = n > 1 ? `${n} cases sélectionnées` : 'Glisser pour sélectionner, saisir une valeur, + et − pour ajuster';
  }
  events() {
    const t = this.table; let drag = false; const at = (e) => { const el = document.elementFromPoint(e.clientX, e.clientY), td = el && el.closest('td'); return td && td._at && this.table.contains(td) ? td._at : null; };
    t.addEventListener('pointerdown', (e) => { const p = at(e); if (!p || this.editing) return; if (e.pointerType === 'mouse') { drag = true; t.setPointerCapture(e.pointerId); } this.sel = e.shiftKey && this.sel ? { a: this.sel.a, b: p } : { a: p, b: p }; t.focus({ preventScroll: true }); this.paint(); });
    t.addEventListener('pointermove', (e) => { if (!drag) return; const p = at(e); if (p) { this.sel.b = p; this.paint(); } }); const end = () => { drag = false; }; t.addEventListener('pointerup', end); t.addEventListener('pointercancel', end);
    t.addEventListener('dblclick', (e) => { const p = at(e); if (p) this.edit(''); });
    t.addEventListener('keydown', (e) => {
      if (e.target !== t || this.editing) return; const m = this.m, s = this.sel || (this.sel = { a: [m.load.length - 1, 0], b: [m.load.length - 1, 0] }), mv = { ArrowUp: [1, 0], ArrowDown: [-1, 0], ArrowLeft: [0, -1], ArrowRight: [0, 1] }[e.key];
      if (mv) { const b = [clamp(s.b[0] + mv[0], 0, m.load.length - 1), clamp(s.b[1] + mv[1], 0, m.rpm.length - 1)]; this.sel = e.shiftKey ? { a: s.a, b } : { a: b, b }; this.paint(); }
      else if (e.key === '+' || e.key === '=') this.apply((v) => v + this.step); else if (e.key === '-') this.apply((v) => v - this.step); else if (e.key === 'i' && !e.ctrlKey) this.interpolate();
      else if (e.key === 'a' && (e.ctrlKey || e.metaKey)) this.selectAll(); else if (/^[\d.,]$/.test(e.key) && !e.ctrlKey) this.edit(e.key.replace(',', '.')); else if (e.key === 'Enter') this.edit(''); else return; e.preventDefault();
    });
    t.addEventListener('copy', (e) => { if (e.target.tagName === 'INPUT') return; const m = this.m, s = this.box(); if (!s) return; e.clipboardData.setData('text/plain', m.values.slice(s.l0, s.l1 + 1).reverse().map((r) => r.slice(s.r0, s.r1 + 1).join('\t')).join('\n')); e.preventDefault(); });
    t.addEventListener('paste', (e) => { if (e.target.tagName === 'INPUT') return; const s = this.box(); if (!s) return; e.preventDefault(); const rows = e.clipboardData.getData('text').trim().split(/\r?\n/).map((r) => r.split(/[\t;]/).map((x) => +x.replace(',', '.'))); this.change((m) => rows.forEach((row, i) => row.forEach((v, j) => { const l = s.l1 - i, r = s.r0 + j; if (isNum(v) && m.values[l] && r < m.rpm.length) m.values[l][r] = this.lim(v); }))); });
  }
  box() { const s = this.sel; return s && { l0: Math.min(s.a[0], s.b[0]), l1: Math.max(s.a[0], s.b[0]), r0: Math.min(s.a[1], s.b[1]), r1: Math.max(s.a[1], s.b[1]) }; }
  each() { const s = this.box(), o = []; if (s) for (let l = s.l0; l <= s.l1; l++) for (let r = s.r0; r <= s.r1; r++) o.push([l, r]); return o; }
  lim(v) { return +clamp(v, this.o.min, this.o.max).toFixed(3); }
  change(f, structural = false) { Store.change((c) => f(this.o.get(c)), { structural, key: null }); }
  apply(f) { const cs = this.each(); if (!cs.length) { toast('Sélectionnez d\'abord des cases de la carte.'); return; } Store.change((c) => { const m = this.o.get(c); cs.forEach(([l, r]) => { m.values[l][r] = this.lim(f(m.values[l][r])); }); }, { key: 'map' + this.o.label + JSON.stringify(this.sel) }); }
  selectAll() { const m = this.m; this.sel = { a: [0, 0], b: [m.load.length - 1, m.rpm.length - 1] }; this.paint(); this.table.focus({ preventScroll: true }); }
  interpolate() {
    const s = this.box(); if (!s || (s.l0 === s.l1 && s.r0 === s.r1)) { toast('Sélectionnez au moins deux cases à interpoler.'); return; }
    this.change((m) => { const v = m.values, c = [v[s.l0][s.r0], v[s.l0][s.r1], v[s.l1][s.r0], v[s.l1][s.r1]], u = (a, i, j, k) => (j > i ? (a[k] - a[i]) / (a[j] - a[i]) : 0); this.each().forEach(([l, r]) => { const x = u(m.rpm, s.r0, s.r1, r), y = u(m.load, s.l0, s.l1, l); v[l][r] = this.lim(lerp(lerp(c[0], c[1], x), lerp(c[2], c[3], x), y)); }); });
  }
  smooth() { if (!this.box()) { toast('Sélectionnez d\'abord des cases de la carte.'); return; } this.change((m) => { const o = clone(m.values); this.each().forEach(([l, r]) => { let s = o[l][r] * 4, w = 4; [[1, 0], [-1, 0], [0, 1], [0, -1]].forEach(([i, j]) => { const v = o[l + i] && o[l + i][r + j]; if (isNum(v)) { s += v; w++; } }); m.values[l][r] = this.lim(s / w); }); }); }
  edit(first) {
    const s = this.sel; if (!s) return; const td = this.cells[s.b[0]][s.b[1]], i = h('input', { type: 'text', inputmode: 'decimal', value: first || String(this.m.values[s.b[0]][s.b[1]]), 'aria-label': 'Valeur' }); this.editing = td; td.replaceChildren(i); i.focus(); if (!first) i.select();
    let done = false; const end = (ok, mv) => { if (done) return; done = true; this.editing = null; const v = +i.value.replace(',', '.'); i.remove(); if (ok && i.value !== '' && isNum(v)) this.apply(() => v); if (mv) this.sel = { a: [clamp(s.b[0] - 1, 0, this.m.load.length - 1), s.b[1]], b: [clamp(s.b[0] - 1, 0, this.m.load.length - 1), s.b[1]] }; this.paint(); if (mv || !ok) this.table.focus({ preventScroll: true }); };
    i.addEventListener('blur', () => end(true)); i.addEventListener('keydown', (e) => { e.stopPropagation(); if (e.key === 'Enter') { e.preventDefault(); end(true, true); } else if (e.key === 'Escape') end(false); });
  }
  addCol() { this.change((m) => { const s = this.box(), i = s ? s.r1 : m.rpm.length - 1, last = i >= m.rpm.length - 1; m.rpm.splice(i + 1, 0, last ? m.rpm[i] + 1000 : Math.round((m.rpm[i] + m.rpm[i + 1]) / 2)); m.values.forEach((r) => r.splice(i + 1, 0, this.lim(last ? r[i] : (r[i] + r[i + 1]) / 2))); }, true); }
  delCol() { if (this.m.rpm.length > 2) this.change((m) => { const s = this.box(), i = s ? s.r1 : m.rpm.length - 1; m.rpm.splice(i, 1); m.values.forEach((r) => r.splice(i, 1)); }, true); }
  addRow() { this.change((m) => { const s = this.box(), i = Math.min(s ? s.l1 : 0, m.load.length - 2); m.load.splice(i + 1, 0, +((m.load[i] + m.load[i + 1]) / 2).toFixed(3)); m.values.splice(i + 1, 0, m.values[i].map((v, k) => this.lim((v + m.values[i + 1][k]) / 2))); }, true); }
  delRow() { if (this.m.load.length > 2) this.change((m) => { const s = this.box(), i = s ? s.l1 : 0; m.load.splice(i, 1); m.values.splice(i, 1); }, true); }
  /** Curseur du point de fonctionnement en direct. */
  cursor(rpm, load) {
    const m = this.m; this.dot.hidden = !isNum(rpm) || !isNum(load) || !this.cells.length; if (this.dot.hidden || m.load.length !== this.cells.length) return;
    const f = (a, x) => { if (x <= a[0]) return 0; for (let i = 1; i < a.length; i++) if (x <= a[i]) return i - 1 + (x - a[i - 1]) / (a[i] - a[i - 1]); return a.length - 1; }, r = f(m.rpm, rpm), l = f(m.load, load);
    const c = (ll, rr) => { const t = this.cells[ll][rr]; return [t.offsetLeft + t.offsetWidth / 2, t.offsetTop + t.offsetHeight / 2]; }, r0 = Math.floor(r), l0 = Math.floor(l), a = c(l0, r0), b = c(Math.min(l0 + 1, m.load.length - 1), Math.min(r0 + 1, m.rpm.length - 1));
    this.dot.style.transform = `translate(${lerp(a[0], b[0], r - r0)}px,${lerp(a[1], b[1], l - l0)}px)`;
  }
}
