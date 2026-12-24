'use strict';
// Graphiques : courbes, bandes min/max, carte de chaleur. Canvas, survol, tableau équivalent.
const Charts = (() => {
  function ticks(a, b, n) {
    const span = b - a || 1, raw = span / Math.max(1, n), p = 10 ** Math.floor(Math.log10(raw)), s = [1, 2, 2.5, 5, 10].map((m) => m * p).find((x) => x >= raw) || raw, out = [];
    for (let v = Math.ceil(a / s - 1e-9) * s; v <= b + s * 1e-6; v += s) out.push(Math.abs(v) < s * 1e-6 ? 0 : v);
    out.step = s; return out;
  }
  const digits = (s) => (s >= 1 ? (s % 1 ? 1 : 0) : s >= 0.1 ? (Math.abs(s * 10 % 1) > 1e-6 ? 2 : 1) : s >= 0.01 ? 2 : 3);

  /** spec() -> { title, unit, xUnit, x:[a,b], y:[a,b]|null, xTicks, series:[{name,color,pts,dash,band,dots,width}], marks:[{x,y,label}], shades:[{a,b,color,label}], vline, digits, empty } */
  class Line {
    constructor(host, spec, { height = 200, onPickX } = {}) {
      this.spec = spec; this.onPickX = onPickX;
      this.head = h('div.chart-head'); this.c = h('canvas', { style: `height:${height}px`, tabIndex: 0, role: 'img' }); this.tip = h('div.tip', { hidden: true });
      this.tableBox = h('div.scroll.chart-table', { hidden: true }); this.root = h('figure.chart', null, this.head, h('div.chart-plot', null, this.c, this.tip), this.tableBox); host.append(this.root);
      this.c.addEventListener('pointermove', (e) => { this.hx = e.clientX - this.c.getBoundingClientRect().left; this.draw(); });
      this.c.addEventListener('pointerleave', () => { this.hx = null; this.draw(); });
      this.c.addEventListener('click', () => { if (this.onPickX && this.hval != null) this.onPickX(this.hval); });
      this.c.addEventListener('keydown', (e) => { if (!/^Arrow(Left|Right)$/.test(e.key)) return; e.preventDefault(); this.hx = clamp((this.hx ?? this.L) + (e.key === 'ArrowRight' ? 8 : -8), this.L, this.R); this.draw(); });
      this.c.addEventListener('blur', () => { this.hx = null; this.draw(); });
      new ResizeObserver(() => this.draw()).observe(this.c);
    }
    header(s) {
      const key = JSON.stringify([s.title, s.unit, s.series.map((q) => [q.name, q.color, q.dash])]); if (key === this.headKey) return; this.headKey = key;
      const named = s.series.filter((q) => q.name);
      this.head.replaceChildren(h('b', null, s.title), h('span.muted', null, s.unit || ''), h('span.legend', null, named.length > 1 ? named.map((q) => h('span', null, h('i', { style: `background:${q.dash ? 'none' : q.color};border-top:2px ${q.dash ? 'dashed' : 'solid'} ${q.color}` }), q.name)) : []),
        s.table === false ? '' : h('button.link', { type: 'button', 'aria-expanded': 'false', onclick: (e) => { this.tableBox.hidden = !this.tableBox.hidden; e.target.setAttribute('aria-expanded', !this.tableBox.hidden); this.table(); } }, 'Tableau'));
      this.c.setAttribute('aria-label', `${s.title} (${s.unit || ''})`);
    }
    table() {
      if (this.tableBox.hidden) return; const s = this.spec(), xs = [...new Set(s.series.flatMap((q) => q.pts.map((p) => p[0])))].sort((a, b) => a - b), every = Math.max(1, Math.ceil(xs.length / 60)), d = s.digits ?? 1;
      this.tableBox.replaceChildren(h('table', null, h('thead', null, h('tr', null, h('th', null, s.xUnit), s.series.map((q) => h('th', null, q.name || s.title)))),
        h('tbody', null, xs.filter((_, i) => i % every === 0).map((x) => h('tr', null, h('td', null, fmt(x)), s.series.map((q) => { const p = q.pts.find((r) => r[0] === x); return h('td', null, p ? fmt(p[1], d) : ''); }))))));
    }
    draw() {
      const s = this.spec(); this.header(s); const [g, W, H] = fitCanvas(this.c); if (!W) return; const c = Theme.c; g.clearRect(0, 0, W, H);
      let y = s.y; if (!y) { let a = Infinity, b = -Infinity; for (const q of s.series) for (const p of q.pts) for (let k = 1; k < p.length; k++) if (isNum(p[k])) { a = Math.min(a, p[k]); b = Math.max(b, p[k]); } for (const m of s.marks || []) { a = Math.min(a, m.y); b = Math.max(b, m.y); } if (a > b) { a = 0; b = 1; } if (s.zero !== false) a = Math.min(0, a); const pad = (b - a || 1) * 0.08; y = [s.zero !== false && a === 0 ? 0 : a - pad, b + pad]; }
      const T = 10, B = s.noX ? H - 6 : H - 24, L = this.L = 46, R = this.R = W - 12, px = (v) => L + (v - s.x[0]) / (s.x[1] - s.x[0]) * (R - L), py = (v) => B - (v - y[0]) / (y[1] - y[0]) * (B - T);
      g.font = `500 13px ${FONT}`; g.textBaseline = 'middle';
      for (const z of s.shades || []) for (const [a, b] of z.a <= z.b ? [[z.a, z.b]] : [[s.x[0], z.b], [z.a, s.x[1]]]) { g.fillStyle = z.color; g.fillRect(px(a), T, px(b) - px(a), B - T); }
      const yt = ticks(y[0], y[1], Math.max(3, (B - T) / 42)), yd = digits(yt.step); g.textAlign = 'right';
      yt.forEach((v) => { ExhaustView.line(g, [[L, Math.round(py(v)) + 0.5], [R, Math.round(py(v)) + 0.5]], v === 0 ? c.line : c.grid, 1); g.fillStyle = c.muted; g.fillText(fmt(v, yd), L - 7, py(v)); });
      if (!s.noX) { g.textAlign = 'center'; (s.xTicks || ticks(s.x[0], s.x[1], (R - L) / 74)).forEach((v) => { g.fillStyle = c.muted; const t = fmt(v); g.fillText(t, clamp(px(v), L + 4, R - g.measureText(t).width / 2 + 8), B + 13); ExhaustView.line(g, [[px(v), B], [px(v), B + 4]], c.line, 1); }); }
      g.save(); g.beginPath(); g.rect(L, T - 4, R - L + 6, B - T + 8); g.clip();
      for (const q of s.series) {
        if (!q.pts.length) continue; g.globalAlpha = q.alpha ?? 1;
        if (q.band) { g.fillStyle = q.color; g.globalAlpha = 0.16; g.beginPath(); q.pts.forEach((p, i) => (i ? g.lineTo(px(p[0]), py(p[3])) : g.moveTo(px(p[0]), py(p[3])))); for (let i = q.pts.length - 1; i >= 0; i--) g.lineTo(px(q.pts[i][0]), py(q.pts[i][2])); g.fill(); g.globalAlpha = 1; }
        g.strokeStyle = q.color; g.lineWidth = q.width || 2; g.lineJoin = g.lineCap = 'round'; g.setLineDash(q.dash ? [6, 5] : []); g.beginPath(); q.pts.forEach((p, i) => (i ? g.lineTo(px(p[0]), py(p[1])) : g.moveTo(px(p[0]), py(p[1])))); g.stroke(); g.setLineDash([]);
        if (q.dots && q.pts.length < 40) q.pts.forEach((p) => { g.beginPath(); g.arc(px(p[0]), py(p[1]), 3, 0, 7); g.fillStyle = q.color; g.fill(); }); g.globalAlpha = 1;
      }
      g.restore();
      for (const m of s.marks || []) {                              // points constructeur
        const x = px(m.x), yy = py(m.y); g.beginPath(); g.moveTo(x, yy - 7); g.lineTo(x + 7, yy); g.lineTo(x, yy + 7); g.lineTo(x - 7, yy); g.closePath(); g.fillStyle = c.card; g.fill(); g.strokeStyle = c.ink; g.lineWidth = 2; g.stroke();
        g.font = `600 13px ${FONT}`; g.fillStyle = c.ink; const w = g.measureText(m.label).width, left = x + 12 + w > R; g.textAlign = left ? 'right' : 'left'; const ty = Math.max(T + 6, yy - 12); g.strokeStyle = c.card; g.lineWidth = 4; g.strokeText(m.label, x + (left ? -11 : 11), ty); g.fillText(m.label, x + (left ? -11 : 11), ty);
      }
      if (s.vline != null && s.vline >= s.x[0] && s.vline <= s.x[1]) ExhaustView.line(g, [[px(s.vline), T], [px(s.vline), B]], c.accent, 1.5);
      if (s.empty && !s.series.some((q) => q.pts.length)) { g.fillStyle = c.muted; g.textAlign = 'center'; g.font = `500 14px ${FONT}`; g.fillText(s.empty, (L + R) / 2, (T + B) / 2); }
      this.hover(s, g, px, py, T, B, W);
    }
    hover(s, g, px, py, T, B, W) {
      this.hval = null; if (this.hx == null || !s.series.some((q) => q.pts.length)) { this.tip.hidden = true; return; }
      const v = s.x[0] + (this.hx - this.L) / (this.R - this.L) * (s.x[1] - s.x[0]); let bx = null, bd = Infinity;
      for (const q of s.series) for (const p of q.pts) { const d = Math.abs(p[0] - v); if (d < bd) { bd = d; bx = p[0]; } }
      this.hval = bx; ExhaustView.line(g, [[px(bx), T], [px(bx), B]], Theme.c.muted, 1); const rows = [], d = s.digits ?? 1;
      for (const q of s.series) {
        let p = null, m = Infinity; for (const r of q.pts) { const e = Math.abs(r[0] - bx); if (e < m) { m = e; p = r; } } if (!p || m > (s.x[1] - s.x[0]) * 0.03) continue;
        g.beginPath(); g.arc(px(p[0]), py(p[1]), 4.5, 0, 7); g.fillStyle = q.color; g.fill(); g.strokeStyle = Theme.c.card; g.lineWidth = 2; g.stroke();
        rows.push(h('div', null, h('i', { style: `background:${q.color}` }), (q.name ? q.name + ' ' : ''), h('b', null, fmt(p[1], d)), ' ' + (s.tipUnit ?? s.unit ?? ''), q.band ? ` (${fmt(p[2], d)} à ${fmt(p[3], d)})` : ''));
      }
      this.tip.replaceChildren(h('div.muted', null, `${fmt(bx)} ${s.xUnit || ''}`), ...rows); this.tip.hidden = false;
      const w = this.tip.offsetWidth; this.tip.style.left = clamp(px(bx) + 12 + w > W ? px(bx) - w - 12 : px(bx) + 12, 0, Math.max(0, W - w)) + 'px';
    }
  }

  /** Rampe séquentielle à une teinte, du fond vers le bleu soutenu. */
  function ramp(t) {
    const light = [[238, 243, 249], [182, 213, 248], [106, 171, 241], [37, 125, 224], [23, 87, 172], [10, 44, 94]], dark = [[30, 34, 39], [14, 61, 126], [27, 100, 190], [51, 140, 237], [132, 185, 243], [214, 232, 252]], r = Theme.dark ? dark : light, x = clamp(t, 0, 1) * (r.length - 1), i = Math.min(r.length - 2, Math.floor(x));
    return mix(r[i], r[i + 1], x - i);
  }
  /** Carte ordres x régime. data() -> { rpms, orders, z(i,j) dB, max, sel } ; onPick(i régime) */
  class Heat {
    constructor(host, data, { height = 300, onPick } = {}) {
      this.data = data; this.c = h('canvas', { style: `height:${height}px`, tabIndex: 0, role: 'img', 'aria-label': 'Carte d\'harmoniques : ordres moteur en abscisse, régime en ordonnée, niveau en décibels' }); this.tip = h('div.tip', { hidden: true }); host.append(h('div.chart-plot', null, this.c, this.tip));
      const at = (e) => { const r = this.c.getBoundingClientRect(), d = this.d, m = this.m; if (!d || !d.rpms.length) return null; const j = Math.floor((e.clientX - r.left - m.L) / (m.R - m.L) * m.n), i = d.rpms.length - 1 - Math.floor((e.clientY - r.top - m.T) / (m.B - m.T) * d.rpms.length); return j >= 0 && j < m.n && i >= 0 && i < d.rpms.length ? [i, j, e.clientX - r.left, e.clientY - r.top] : null; };
      this.c.addEventListener('pointermove', (e) => { const p = at(e); this.tip.hidden = !p; if (!p) return; const [i, j, x, y] = p, v = this.d.z(i, j); this.tip.replaceChildren(h('div.muted', null, `ordre ${fmt(this.d.orders[j], 1)} à ${fmt(this.d.rpms[i])} tr/min`), h('div', null, h('b', null, fmt(v, 1)), ' dB, ', h('b', null, fmt(this.d.orders[j] * this.d.rpms[i] / 60)), ' Hz')); this.tip.style.left = clamp(x + 14, 0, Math.max(0, this.c.clientWidth - this.tip.offsetWidth)) + 'px'; this.tip.style.top = clamp(y - 50, 0, this.c.clientHeight) + 'px'; });
      this.c.addEventListener('pointerleave', () => { this.tip.hidden = true; }); this.c.addEventListener('click', (e) => { const p = at(e); if (p && onPick) onPick(p[0]); });
      new ResizeObserver(() => this.draw()).observe(this.c);
    }
    draw() {
      const d = this.d = this.data(), [g, W, H] = fitCanvas(this.c); if (!W) return; const c = Theme.c, T = 8, B = H - 58, L = 58, R = W - 12, n = Math.min(d.orders.length, W < 480 ? 32 : W < 760 ? 48 : 128); this.m = { T, B, L, R, n }; g.clearRect(0, 0, W, H); g.font = `500 13px ${FONT}`; g.textBaseline = 'middle';
      if (!d.rpms.length) { g.fillStyle = c.muted; g.textAlign = 'center'; g.fillText('Passez au banc pour remplir la carte', W / 2, H / 2); return; }
      const cw = (R - L) / n, ch = (B - T) / d.rpms.length, top = d.max, range = 60;
      d.rpms.forEach((r, i) => { for (let j = 0; j < n; j++) { g.fillStyle = css(ramp((d.z(i, j) - top + range) / range)); g.fillRect(L + j * cw, B - (i + 1) * ch, cw + 0.4, ch + 0.4); } });
      g.fillStyle = c.muted; g.textAlign = 'right'; const used = [], put = (i) => { const y = B - (i + 0.5) * ch; if (i < 0 || used.some((v) => Math.abs(v - y) < 16)) return; used.push(y); const on = i === d.sel; g.font = `${on ? 700 : 500} 13px ${FONT}`; g.fillStyle = on ? c.ink : c.muted; g.fillText(fmt(d.rpms[i]), L - 7, y); ExhaustView.line(g, [[L - 4, y], [L, y]], c.line, 1); };
      // Le régime choisi et les extrêmes d'abord, puis tous ceux qui tiennent.
      [d.sel ?? -1, d.rpms.length - 1, 0, ...d.rpms.keys()].forEach(put); g.font = `500 13px ${FONT}`; g.fillStyle = c.muted;
      g.textAlign = 'center'; const st = cw * 4 > 30 ? 2 : cw * 8 > 30 ? 4 : 8; for (let o = st; o <= d.orders[n - 1]; o += st) g.fillText(fmt(o), L + (o * 2 - 0.5) * cw, B + 12); g.textAlign = 'left'; g.fillText('ordre moteur', L, B + 30);
      if (d.sel != null && d.sel >= 0) { g.strokeStyle = c.accent; g.lineWidth = 2; g.strokeRect(L, B - (d.sel + 1) * ch, R - L, ch); }
      const lw = Math.min(170, R - L - 130), lx = R - lw; for (let i = 0; i < lw; i++) { g.fillStyle = css(ramp(i / lw)); g.fillRect(lx + i, B + 26, 1.4, 9); } g.fillStyle = c.muted; g.textAlign = 'left'; g.fillText(fmt(top - range), lx, B + 46); g.textAlign = 'right'; g.fillText(fmt(top) + ' dB', R, B + 46);
    }
  }
  return { Line, Heat, ticks, ramp };
})();
