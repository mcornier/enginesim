'use strict';
// Schéma des conduits à l'échelle, coloré cellule par cellule par la pression simulée.
// Longueurs à l'échelle horizontale ; diamètres grossis si nécessaire (facteur indiqué sous la règle).
const FONT = '"Barlow Semi Condensed", "Arial Narrow", sans-serif';
const ExhaustView = (() => {
  const M = ExhaustModels, ATM = 1.013;
  function line(g, pts, color, w) { g.strokeStyle = color; g.lineWidth = w; g.beginPath(); pts.forEach((p, i) => (i ? g.lineTo(...p) : g.moveTo(...p))); g.stroke(); }
  function box(g, x, y, w, hh, r) { g.beginPath(); g.moveTo(x + r, y); g.arcTo(x + w, y, x + w, y + hh, r); g.arcTo(x + w, y + hh, x, y + hh, r); g.arcTo(x, y + hh, x, y, r); g.arcTo(x, y, x + w, y, r); g.closePath(); }

  /** Associe les conduits affichés aux plages de cellules du cœur (PipeView de network.rs). */
  let memo = { layout: null, map: null };
  function pipeIndex(layout, cfg) {
    if (memo.layout === layout) return memo.map;
    const map = new Map(), ids = new Set(cfg.exhaust.pipes.map((p) => p.id));
    (layout.pipes || []).forEach((p) => {
      const r = { start: p.start, count: p.count };
      const id = String(p.id).replace(/^ex:pipe:/, '');                             // le cœur préfixe ses conduits : « ex:pipe:p1 »
      if (p.family !== 'admission') { if (ids.has(id)) map.set(id, r); }
      else if (isNum(p.cylinder)) { if (!map.has('in' + p.cylinder)) map.set('in' + p.cylinder, r); }
    });
    memo = { layout, map }; return map;
  }

  /** Volute de turbocompresseur : T (turbine) ou C (compresseur). */
  function wheel(g, x, y, t, on) { const c = Theme.c, r = 11; g.beginPath(); g.moveTo(x, y - r); g.lineTo(x + r + 4, y - r); g.lineTo(x + r + 4, y - r + 7); g.lineTo(x + r, y); g.arc(x, y, r, 0, 1.5 * Math.PI); g.closePath(); g.fillStyle = c.card; g.fill(); g.strokeStyle = on ? c.accent : c.ink; g.lineWidth = on ? 3 : 1.5; g.lineJoin = 'round'; g.stroke(); g.fillStyle = c.ink; g.font = `600 13px ${FONT}`; g.textAlign = 'center'; g.textBaseline = 'middle'; g.fillText(t, x, y + 0.5); }

  class Schema {
    constructor(canvas, { onPick } = {}) {
      this.c = canvas; this.onPick = onPick; this.hits = []; this.sel = null; this.hover = null; this.auto = 0.15; this.autoIn = 0.15;
      if (!onPick) return;
      canvas.addEventListener('click', (e) => { const p = this.at(e); if (p) onPick(p); });
      canvas.addEventListener('pointermove', (e) => { this.hover = this.at(e); canvas.style.cursor = this.hover ? 'pointer' : ''; });
      canvas.addEventListener('pointerleave', () => { this.hover = null; });
    }
    at(e) {
      const r = this.c.getBoundingClientRect(), x = e.clientX - r.left, y = e.clientY - r.top; let best = null, bd = 14;
      for (const q of this.hits) for (const [px, py] of q.pts) { const d = Math.hypot(px - x, py - y) - (q.node ? 5 : 0); if (d < bd) { bd = d; best = q; } }
      return best && best.id;
    }
    /** Abscisse d'un nœud = distance à la sortie ; ordonnée = moyenne de ses amonts. */
    layout(cfg) {
      const ex = cfg.exhaust, dist = new Map(), lv = M.levels(ex);
      ex.nodes.forEach((n) => { if (M.kindOf(n) === 'outlet') dist.set(n.id, 0); });
      for (let k = 0; k <= ex.nodes.length; k++) for (const p of ex.pipes) {
        const s = M.srcNode(p); if (s === null || !dist.has(p.to)) continue;
        const d = dist.get(p.to) + M.length(p); if (!dist.has(s) || d < dist.get(s) - 1e-6) dist.set(s, d);
      }
      ex.nodes.forEach((n) => dist.has(n.id) || dist.set(n.id, 0));
      // Ordre vertical des cylindres : regroupés par chemin aval commun.
      const chain = (id, k = 0) => { const q = ex.pipes.find((p) => M.srcNode(p) === id); return !q || k > 20 ? id : chain(q.to, k + 1) + '/' + id; };
      const order = [], prim = ex.pipes.filter((p) => M.srcCyl(p) !== null).map((p) => ({ i: M.srcCyl(p), k: chain(p.to) }));
      prim.sort((a, b) => (a.k < b.k ? -1 : a.k > b.k ? 1 : a.i - b.i)).forEach((p) => order.includes(p.i) || order.push(p.i));
      cfg.cylinders.forEach((_, i) => order.includes(i) || order.push(i));
      const cylY = new Map(order.map((c, i) => [c, order.length === 1 ? 0.5 : i / (order.length - 1)])), nodeY = new Map(), cylX = new Map();
      [...ex.pipes].sort((a, b) => lv.get(a.id) - lv.get(b.id)).forEach((p) => {
        const s = M.srcCyl(p), y = s !== null ? cylY.get(s) ?? 0.5 : nodeY.has(M.srcNode(p)) ? nodeY.get(M.srcNode(p)).v : 0.5, o = nodeY.get(p.to);
        if (!o) nodeY.set(p.to, { sum: y, n: 1, v: y, lv: lv.get(p.id) }); else if (lv.get(p.id) <= o.lv) { o.sum += y; o.n++; o.v = o.sum / o.n; }
        if (s !== null) cylX.set(s, (dist.get(p.to) || 0) + M.length(p));
      });
      // Nœuds superposés (plusieurs départs d'un même nœud) : on les écarte.
      const stack = {};
      ex.nodes.forEach((n) => { const y = nodeY.get(n.id) || { v: 0.5 }; nodeY.set(n.id, y); const from = ex.pipes.filter((p) => p.to === n.id).map((p) => M.srcNode(p)).sort().join(); if (from) (stack[from] = stack[from] || []).push(y); });
      Object.values(stack).forEach((b) => b.length > 1 && b.every((y) => Math.abs(y.v - b[0].v) < 0.01) && b.forEach((y, i) => { y.v += (i - (b.length - 1) / 2) * 0.5; }));
      const runner = cfg.intake.runner.reduce((s, x) => s + x.length_mm, 0), exL = Math.max(1, ...cylX.values(), ...dist.values());
      return { ex, dist, nodeY, cylY, cylX, runner, exL, total: exL + runner, lv };
    }
    draw(cfg, live) {
      const [g, W, H] = fitCanvas(this.c); if (!W || !H) return;
      const c = Theme.c, L = this.layout(cfg), n = cfg.cylinders.length; g.clearRect(0, 0, W, H); this.hits = [];
      const turbo = cfg.turbo, padL = turbo ? 84 : 34, padR = 34, padT = 20, padB = 40, k = (W - padL - padR - 16) / L.total, h0 = H - padT - padB;
      const X = (d) => W - padR - d * k, Y = (y) => padT + clamp(y, 0, 1) * h0, rowH = n > 1 ? h0 / (n - 1) : h0;
      const maxD = Math.max(30, ...cfg.exhaust.pipes.filter((p) => M.srcCyl(p) !== null).flatMap((p) => p.segments.map((s) => s.d_out_mm)));
      const dk = clamp(k, 7 / maxD, Math.max(7 / maxD, rowH * 0.62 / maxD));      // échelle des diamètres
      const st = live && live.data && live.layout && live.layout.cells, cells = st ? live.layout.cells : null, pipes = st ? pipeIndex(live.layout, cfg) : null;
      if (st) {                                                                   // échelles stables, séparées : la dépression d'admission écraserait les ondes d'échappement
        let mi = 0, me = 0;
        pipes.forEach((r, key) => { const adm = /^in\d+$/.test(key); for (let i = 0; i < r.count; i++) { const v = Math.abs(live.data[cells.offset + r.start + i] - ATM); if (adm) mi = Math.max(mi, v); else me = Math.max(me, v); } });
        const ease = (a, m, lo) => a + (clamp(m, lo, 1.5) - a) * (m > a ? 0.2 : 0.02);
        this.auto = ease(this.auto, me, 0.01); this.autoIn = ease(this.autoIn, mi, 0.03);
      }
      const valueAt = (key) => { const r = pipes && pipes.get(key); return r && r.count ? (u) => live.data[cells.offset + r.start + Math.min(r.count - 1, Math.floor(u * r.count))] - ATM : null; };
      const tube = (id, curve, segs, val, sel, span = this.auto) => {
        const total = segs.reduce((s, x) => s + x.length_mm, 0), p0 = curve(0), p1 = curve(1), N = clamp(Math.round(Math.hypot(p1[0] - p0[0], p1[1] - p0[1]) / 3), 8, 160), pts = [];
        const dia = (u) => { let d = u * total; for (const s of segs) { if (d <= s.length_mm) return lerp(s.d_in_mm, s.d_out_mm, d / s.length_mm); d -= s.length_mm; } return segs[segs.length - 1].d_out_mm; };
        for (let i = 0; i <= N; i++) {
          const u = i / N, a = curve(Math.max(0, u - 0.01)), b = curve(Math.min(1, u + 0.01)), p = curve(u), l = Math.hypot(b[0] - a[0], b[1] - a[1]) || 1, r = Math.max(1.6, dia(u) * dk / 2);
          pts.push([p[0], p[1], -(b[1] - a[1]) / l * r, (b[0] - a[0]) / l * r]);
        }
        g.beginPath(); pts.forEach((p, i) => (i ? g.lineTo(p[0] + p[2], p[1] + p[3]) : g.moveTo(p[0] + p[2], p[1] + p[3])));
        for (let i = N; i >= 0; i--) g.lineTo(pts[i][0] - pts[i][2], pts[i][1] - pts[i][3]); g.closePath();
        g.lineWidth = sel ? 5 : 2; g.strokeStyle = sel ? c.accent : c.muted; g.lineJoin = 'round'; g.stroke(); g.fillStyle = c.mid; g.fill();
        if (val) for (let i = 0; i < N; i++) {
          const a = pts[i], b = pts[i + 1], e = i < N - 1 ? 0.25 : 0, dx = (b[0] - a[0]) * e, dy = (b[1] - a[1]) * e; g.fillStyle = css(pressureColor(val((i + 0.5) / N), span));
          g.beginPath(); g.moveTo(a[0] + a[2], a[1] + a[3]); g.lineTo(b[0] + b[2] + dx, b[1] + b[3] + dy); g.lineTo(b[0] - b[2] + dx, b[1] - b[3] + dy); g.lineTo(a[0] - a[2], a[1] - a[3]); g.fill();
        }
        this.hits.push({ id, pts: pts.filter((_, i) => i % 3 === 0) });
      };
      const cx = (i) => X(L.cylX.get(i) ?? L.exL), pos = (id) => [X(L.dist.get(id)), Y(L.nodeY.get(id).v)], lit = (id) => this.sel === id || this.hover === id;
      // Admission : du plenum (ou de l'air libre) vers la soupape.
      const minX = Math.min(...cfg.cylinders.map((_, i) => cx(i))) - 8 - L.runner * k;
      if (cfg.intake.layout === 'plenum') { g.fillStyle = c.mid; g.strokeStyle = c.muted; g.lineWidth = 2; box(g, minX - 20, Y(L.cylY.size > 1 ? 0 : 0.5) - 9, 20, (n > 1 ? h0 : 0) + 18, 5); g.fill(); g.stroke(); }
      if (turbo) {                                                                // compresseur, puis échangeur, vers le plenum
        const y = Y(0.5), x = minX - 62; line(g, [[x, y], [minX - 20, y]], c.muted, 5); g.fillStyle = c.card; g.strokeStyle = c.ink; g.lineWidth = 1.5; if (turbo.intercooler_efficiency > 0) { g.fillRect(x + 20, y - 13, 14, 26); g.strokeRect(x + 20, y - 13, 14, 26); line(g, [[x + 25, y - 13], [x + 25, y + 13]], c.muted, 1); line(g, [[x + 30, y - 13], [x + 30, y + 13]], c.muted, 1); } wheel(g, x, y, 'C');
      }
      cfg.cylinders.forEach((_, i) => { const x1 = cx(i) - 8, x0 = x1 - L.runner * k, y = Y(L.cylY.get(i)); if (cfg.intake.layout === 'plenum' && x0 > minX + 1) line(g, [[minX, y], [x0, y]], c.line, 2); tube('in' + i, (u) => [lerp(x0, x1, u), y], cfg.intake.runner, valueAt('in' + i), lit('in' + i), this.autoIn); });
      // Échappement, de l'aval vers l'amont pour que les primaires passent devant.
      [...L.ex.pipes].sort((a, b) => L.lv.get(b.id) - L.lv.get(a.id)).forEach((p) => {
        const s = M.srcCyl(p), a = s !== null ? [cx(s) + 8, Y(L.cylY.get(s) ?? 0.5)] : L.nodeY.has(M.srcNode(p)) ? pos(M.srcNode(p)) : null, b = L.nodeY.has(p.to) ? pos(p.to) : null; if (!a || !b) return;
        const mx = (b[0] - a[0]) * 0.5;
        const curve = Math.abs(b[0] - a[0]) < 14 ? (u) => [a[0] + 16 * Math.sin(Math.PI * u), lerp(a[1], b[1], u)]
          : (u) => { const v = 1 - u, q = 3 * v * v * u, r = 3 * v * u * u; return [v ** 3 * a[0] + q * (a[0] + mx) + r * (b[0] - mx) + u ** 3 * b[0], (v ** 3 + q) * a[1] + (r + u ** 3) * b[1]]; };
        tube(p.id, curve, p.segments, valueAt(p.id), lit(p.id));
      });
      g.font = `600 13px ${FONT}`; g.textBaseline = 'middle';
      L.ex.nodes.forEach((nd) => {
        const [x, y] = pos(nd.id), kind = M.kindOf(nd); g.strokeStyle = lit(nd.id) ? c.accent : c.ink; g.lineWidth = lit(nd.id) ? 3 : 1.5; g.fillStyle = c.card;
        if (kind === 'chamber') { const v = nd.kind.chamber.volume_l, bw = clamp(Math.cbrt(v) * 17, 18, 60), bh = Math.min(bw * 0.62, Math.max(12, h0)); box(g, x - bw / 2, y - bh / 2, bw, bh, 4); g.fill(); g.stroke(); if (bw > 34 && bh > 16) { g.fillStyle = c.ink; g.textAlign = 'center'; g.fillText(fmt(v) + ' L', x, y + 0.5); } }
        else if (kind === 'outlet') { g.beginPath(); g.moveTo(x + 7, y - 6); g.lineTo(x + 15, y); g.lineTo(x + 7, y + 6); g.stroke(); }
        else { g.beginPath(); g.arc(x, y, 5, 0, 7); g.fill(); g.stroke(); }
        if (turbo && turbo.turbine_node === nd.id) wheel(g, x, y, 'T', lit(nd.id));
        this.hits.push({ id: nd.id, node: true, pts: [[x, y]] });
      });
      cfg.cylinders.forEach((cy, i) => {
        const x = cx(i), y = Y(L.cylY.get(i)), r = clamp(rowH * 0.42, 6, 11), d = st && i < Live.cylCount ? Live.cyl(i, live.data) : null, hot = d && isNum(d.p) ? clamp(Math.log(Math.max(1, d.p)) / 4.2, 0, 1) : 0;
        g.beginPath(); g.arc(x, y, r, 0, 7); g.fillStyle = cy.dead ? c.mid : css(mix(Theme.rgb('card'), Theme.rgb('hot'), hot)); g.fill(); g.strokeStyle = c.ink; g.lineWidth = 1.5; g.stroke();
        if (r >= 7.5) { g.fillStyle = hot > 0.55 ? '#fff' : c.ink; g.textAlign = 'center'; g.fillText(Store.cylNo(i), x, y + 0.5); }
      });
      const step = [100, 200, 250, 500, 1000, 2000].find((s) => s * k >= 60) || 2000, yb = H - 12;
      line(g, [[padL, yb - 4], [padL, yb], [padL + step * k, yb], [padL + step * k, yb - 4]], c.muted, 1.5);
      g.font = `500 13px ${FONT}`; g.fillStyle = c.muted; g.textAlign = 'left'; g.fillText(`${fmt(step)} mm` + (dk / k > 1.05 ? `, diamètres × ${fmt(dk / k, 1)}` : ''), padL + step * k + 8, yb - 3);
    }
  }
  return { Schema, box, line, pipeIndex };
})();
