'use strict';
// Modèles d'échappement rapides et opérations sur le graphe (config.exhaust).
const ExhaustModels = (() => {
  const seg = (length_mm, d_in_mm, d_out_mm = d_in_mm) => ({ length_mm, d_in_mm, d_out_mm });
  const area = (d) => d * d;
  const joinD = (d, n) => Math.round(Math.sqrt(n * area(d)) * 0.78);

  /** Ordre d'allumage des cylindres d'une liste. */
  function byFiring(cfg, list) {
    const f = (i) => mod(360 - cfg.cylinders[i].crank_offset_deg + cfg.banks[cfg.cylinders[i].bank].angle_deg, 720);
    return [...list].sort((a, b) => f(a) - f(b));
  }
  function banks(cfg) {
    const g = cfg.banks.map((_, b) => cfg.cylinders.map((c, i) => (c.bank === b ? i : -1)).filter((i) => i >= 0)).filter((x) => x.length);
    // Bancs très serrés (VR) : une seule culasse, donc un seul collecteur.
    const a = cfg.banks.map((b) => b.angle_deg);
    return Math.max(...a) - Math.min(...a) < 30 ? [cfg.cylinders.map((_, i) => i)] : g;
  }
  const portD = (cfg) => { if (cfg.cycle === 'two_stroke') return Math.round(Math.sqrt(4 / Math.PI * cfg.two_stroke.exhaust_port_width_mm * 0.8 * Extras.portHeight(cfg, cfg.two_stroke.exhaust_duration_deg))); const v = cfg.valvetrain.exhaust; return Math.round(v.diameter_mm * Math.sqrt(v.count) * 0.92); };

  class Builder {
    constructor(cfg, o) { this.cfg = cfg; this.o = o; this.nodes = []; this.pipes = []; this.d = o.primary_d || portD(cfg); }
    node(id, label, kind) { this.nodes.push({ id, label, kind }); return id; }
    pipe(id, label, from, to, segments, absorption = 0) { this.pipes.push({ id, label, from, to, segments, absorption }); }
    primary(i, to, len) { this.pipe('p' + (i + 1), 'Primaire cyl. ' + Store.cylNo(i), { cylinder: i }, to, [seg(len, this.d)]); }
    /** Silencieux : absorption + chambre + sortie, depuis le nœud donné. */
    tail(from, d, k, label) {
      const s = k ? ' ' + label : '';
      const muf = this.node('ch' + k, 'Silencieux' + s, { chamber: { volume_l: +(clamp(d * d / 420, 2, 14)).toFixed(1) } });
      this.pipe('mid' + k, 'Intermédiaire' + s, { node: from }, muf, [seg(this.o.mid || 700, d)], 0.25);
      const out = this.node('out' + k, 'Sortie' + s, 'outlet');
      this.pipe('tail' + k, 'Canule' + s, { node: muf }, out, [seg(350, Math.round(d * 0.9))], 0.5);
    }
    collect(list, k, label, L) {                              // N-1
      const s = label ? ' ' + label : '', c = this.node('col' + k, 'Collecteur' + s, 'junction');
      list.forEach((i) => this.primary(i, c, L));
      return [c, list.length > 1 ? joinD(this.d, Math.min(3, list.length)) : this.d];
    }
    collect421(list, k, label, L1, L2) {                      // N-2-1 : on jumelle les cylindres opposés à l'allumage
      const s = label ? ' ' + label : '', f = byFiring(this.cfg, list), half = Math.floor(f.length / 2);
      const c = this.node('col' + k, 'Collecteur' + s, 'junction'), d2 = Math.round(this.d * 1.12);
      for (let a = 0; a < Math.ceil(f.length / 2); a++) {
        const pair = f.length % 2 ? [f[2 * a], f[2 * a + 1]] : [f[a], f[a + half]];
        const n = this.node(`y${k}_${a + 1}`, `Liaison ${a + 1}${s}`, 'junction');
        pair.filter((i) => i != null).forEach((i) => this.primary(i, n, L1));
        this.pipe(`s${k}_${a + 1}`, `Secondaire ${a + 1}${s}`, { node: n }, c, [seg(L2, d2)]);
      }
      return [c, joinD(this.d, Math.min(3, f.length))];
    }
  }
  const LIST = [
    { id: 'detente', two: true, label: 'Pots de détente', hint: 'Une ligne par cylindre : divergent, corps, contre-cône et fuite, accordés sur la durée d\'échappement.' },
    { id: 'n1', label: 'N-1 par banc', hint: 'Tous les primaires d\'un banc dans un collecteur, ligne par banc.' },
    { id: 'n21', label: 'N-2-1 par banc', hint: 'Primaires jumelés par paires opposées à l\'allumage, puis réunis.' },
    { id: 'all1', label: 'Tous vers 1', hint: 'Un seul collecteur et une seule sortie (2-1, 4-1...).' },
    { id: 'sep', label: 'Séparés', hint: 'Une ligne indépendante par cylindre.' },
    { id: 'open', label: 'Tubes libres', hint: 'Un tube nu par cylindre, sans silencieux.' },
    { id: 'h', label: 'Double ligne, tube H', hint: 'Deux lignes reliées par un tube d\'équilibrage.' },
    { id: 'x', label: 'Double ligne, tube X', hint: 'Deux lignes qui se croisent dans une liaison commune.' },
  ];
  function build(cfg, id, o = {}) {
    const b = new Builder(cfg, o), L = o.primary || 700, all = cfg.cylinders.map((_, i) => i);
    let sides = banks(cfg);
    if ((id === 'h' || id === 'x') && sides.length < 2) {
      const f = byFiring(cfg, all); sides = [f.filter((_, i) => i % 2 === 0), f.filter((_, i) => i % 2)].filter((s) => s.length);
    }
    const name = (k) => (sides.length > 1 ? 'ABCDEFGH'[k] : '');
    if (id === 'detente') all.forEach((i) => {
      // Longueur accordée lumière - contre-cône : aller et retour de l'onde pendant l'ouverture, à 90 % de la zone rouge.
      const T = cfg.two_stroke, D = b.d, A = o.primary || Math.round((T ? T.exhaust_duration_deg : 186) * 42500 / (cfg.operating.redline_rpm * 0.9)), k = all.length > 1 ? ' ' + Store.cylNo(i) : '', mm = (f) => Math.round(A * f), d = (f) => Math.round(D * f);
      const n = b.node('fuite' + i, 'Fuite' + k, 'junction'), e = b.node('out' + i, 'Sortie' + k, 'outlet');
      b.pipe('p' + (i + 1), 'Détente cyl. ' + Store.cylNo(i), { cylinder: i }, n, [seg(mm(0.3), D, d(1.1)), seg(mm(0.26), d(1.1), d(1.75)), seg(mm(0.16), d(1.75), d(2.5)), seg(mm(0.12), d(2.5)), seg(mm(0.3), d(2.5), d(0.62)), seg(200, d(0.62))]);
      b.pipe('sil' + (i + 1), 'Silencieux' + k, { node: n }, e, [seg(280, d(0.66))], 0.7);
    });
    else if (id === 'sep') all.forEach((i) => { const c = b.node('col' + i, 'Raccord ' + (i + 1), 'junction'); b.primary(i, c, L); b.tail(c, b.d, i + 1, String(i + 1)); });
    else if (id === 'open') all.forEach((i) => b.primary(i, b.node('out' + i, 'Sortie ' + (i + 1), 'outlet'), L));
    else if (id === 'all1') { const [c, d] = all.length > 4 ? b.collect421(all, 0, '', L, 450) : b.collect(all, 0, '', L); b.tail(c, d, 0, ''); }
    else if ((id === 'h' || id === 'x') && sides.length === 2) {
      const ends = sides.map((s, k) => b.collect(s, k, name(k), L));
      if (id === 'x') {
        const x = b.node('x', 'Croisement X', 'junction');
        ends.forEach(([c, d], k) => b.pipe('down' + k, 'Descente ' + name(k), { node: c }, x, [seg(500, d)]));
        ends.forEach(([, d], k) => b.tail(x, d, k + 1, name(k)));
      } else {
        const hs = ends.map(([c, d], k) => { const n = b.node('h' + k, 'Piquage H ' + name(k), 'junction'); b.pipe('down' + k, 'Descente ' + name(k), { node: c }, n, [seg(500, d)]); return n; });
        b.pipe('hh', 'Tube H', { node: hs[0] }, hs[1], [seg(300, Math.round(ends[0][1] * 0.8))]);
        ends.forEach(([, d], k) => b.tail(hs[k], d, k + 1, name(k)));
      }
    } else sides.forEach((s, k) => {
      const [c, d] = id === 'n21' && s.length > 2 ? b.collect421(s, k, name(k), Math.min(L, 450), 400) : b.collect(s, k, name(k), L);
      b.tail(c, d, sides.length > 1 ? k + 1 : 0, name(k));
    });
    return { nodes: b.nodes, pipes: b.pipes };
  }
  const srcNode = (p) => (p.from && p.from.node !== undefined ? p.from.node : null);
  const srcCyl = (p) => (p.from && p.from.cylinder !== undefined ? p.from.cylinder : null);
  const length = (p) => p.segments.reduce((s, x) => s + x.length_mm, 0);
  const kindOf = (n) => (typeof n.kind === 'string' ? n.kind : Object.keys(n.kind)[0]);

  /** Niveau de chaque conduit : 1 = depuis le cylindre, 2 = après la première liaison... */
  function levels(ex) {
    const lv = new Map(), nodeLv = new Map();
    for (let pass = 0; pass <= ex.pipes.length; pass++) {
      let moved = false;
      for (const p of ex.pipes) {
        if (lv.has(p.id)) continue;
        const l = srcCyl(p) !== null ? 1 : nodeLv.has(srcNode(p)) ? nodeLv.get(srcNode(p)) + 1 : null;
        if (l) { lv.set(p.id, l); if (!nodeLv.has(p.to)) nodeLv.set(p.to, l); moved = true; }
      }
      if (!moved) break;
    }
    ex.pipes.forEach((p) => lv.has(p.id) || lv.set(p.id, 99));
    return lv;
  }
  /** Contrôle le graphe ; renvoie une liste de problèmes lisibles. */
  function check(cfg) {
    const ex = cfg.exhaust, bad = [], ids = new Set(ex.nodes.map((n) => n.id));
    cfg.cylinders.forEach((_, i) => { if (!ex.pipes.some((p) => srcCyl(p) === i)) bad.push(`Le cylindre ${Store.cylNo(i)} n'a pas de tube d'échappement.`); });
    ex.pipes.forEach((p) => {
      if (!ids.has(p.to)) bad.push(`« ${p.label} » n'arrive nulle part.`);
      if (srcCyl(p) !== null && srcCyl(p) >= cfg.cylinders.length) bad.push(`« ${p.label} » part d'un cylindre inexistant.`);
      if (srcNode(p) !== null && !ids.has(srcNode(p))) bad.push(`« ${p.label} » part d'un nœud inexistant.`);
    });
    ex.nodes.forEach((n) => {
      const inn = ex.pipes.filter((p) => p.to === n.id).length, out = ex.pipes.filter((p) => srcNode(p) === n.id).length;
      if (!inn && !out) bad.push(`« ${n.label} » n'est relié à rien.`);
      else if (kindOf(n) !== 'outlet' && (!out && inn < 2)) bad.push(`« ${n.label} » est un cul-de-sac.`);
    });
    if (!ex.nodes.some((n) => kindOf(n) === 'outlet')) bad.push('Aucune sortie à l\'air libre.');
    return bad;
  }
  return { LIST, build, levels, check, srcNode, srcCyl, length, kindOf, portD, seg, byFiring, banks };
})();
