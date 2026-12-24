'use strict';
// Extensions du moteur : 2 temps (lumières, carter), diesel, suralimentation. Champs du contrat config.rs.
const Extras = (() => {
  const two = (c) => c.cycle === 'two_stroke', diesel = (c) => c.ignition_kind === 'compression', { num } = { num: Ctl.num.bind(Ctl) };
  const unit = (c) => Math.PI / 4 * c.bore_mm ** 2 * c.stroke_mm / 1000, r1 = (x, s = 1) => +(Math.round(x / s) * s).toFixed(4);
  /** Ce que le cœur sait calculer : un réglage n'est proposé que si un moteur livré l'utilise, ou si la configuration l'a déjà. */
  const can = (k) => !!(App.caps && App.caps[k]);

  // --- Lumières ---------------------------------------------------------------------------------------
  /** Descente du piston depuis le PMH (mm) à un angle de vilebrequin. */
  function drop(c, deg) { const R = c.stroke_mm / 2, L = c.rod_length_mm, a = deg * DEG; return R * (1 - Math.cos(a)) + L - Math.sqrt(Math.max(1, L * L - (R * Math.sin(a)) ** 2)); }
  /** Hauteur d'une lumière découverte par la calotte pendant `duration` degrés autour du PMB. */
  const portHeight = (c, duration) => c.stroke_mm - drop(c, 180 - duration / 2);
  const kindOf = (ind) => (ind ? Object.keys(ind)[0] : 'reed');
  /** Fenêtre d'admission autour du PMH : [avant, après], ou null pour des clapets (pilotés par la pression). */
  function inlet(t) { const k = kindOf(t.induction), i = t.induction[k]; return k === 'piston_port' ? [i.duration_deg / 2, i.duration_deg / 2] : k === 'rotary_valve' ? [i.open_deg, i.close_deg] : null; }
  const INDUCTION = {
    reed: (c) => ({ petals: 6, width_mm: r1(c.bore_mm * 0.42), length_mm: r1(c.bore_mm * 0.55), thickness_mm: 0.4, max_lift_mm: r1(c.bore_mm * 0.17, 0.5) }),
    piston_port: (c) => ({ duration_deg: 150, width_mm: r1(c.bore_mm * 0.6) }), rotary_valve: (c) => ({ open_deg: 140, close_deg: 65, area_mm2: r1(c.bore_mm ** 2 * 0.2, 10) }),
  };

  // --- Passage d'un type à l'autre ----------------------------------------------------------------------
  function setCycle(c, v) {
    c.cycle = v;
    if (v === 'two_stroke') {
      if (!c.two_stroke) c.two_stroke = { exhaust_duration_deg: 186, transfer_duration_deg: 128, exhaust_port_width_mm: r1(c.bore_mm * 0.7), transfer_port_width_mm: r1(c.bore_mm * 1.6), flow_quality: 1, crankcase_compression: 1.4, transfer_length_mm: r1(c.stroke_mm), induction: { reed: INDUCTION.reed(c) }, power_valve: [], oil_ratio: 0.02 };
      if (diesel(c)) setIgnition(c, 'spark'); c.exhaust = ExhaustModels.build(c, 'detente');
    } else {
      const d = c.bore_mm, z = c.valvetrain; if (!(z.intake.count > 0)) z.intake = { count: 2, diameter_mm: r1(d * 0.38, 0.5), lift_mm: r1(d * 0.105, 0.1), open_deg: 12, close_deg: 48 }; if (!(z.exhaust.count > 0)) z.exhaust = { count: 2, diameter_mm: r1(d * 0.32, 0.5), lift_mm: r1(d * 0.095, 0.1), open_deg: 48, close_deg: 12 };
      c.exhaust = ExhaustModels.build(c, 'n1');
    }
    fix(c);
  }
  function setIgnition(c, v) {
    c.ignition_kind = v; const F = c.fueling;
    if (v === 'compression') {
      if (two(c)) setCycle(c, 'four_stroke'); const op = c.operating; if (op.redline_rpm > 5200) { if (c.turbo) c.turbo.boost_target.forEach((p) => { p[0] = r1(p[0] * 4800 / op.redline_rpm, 50); }); Object.assign(op, { idle_rpm: 850, redline_rpm: 4800, limiter_rpm: 5000 }); }
      if (!F.diesel) F.diesel = injection(c); F.fuel = 'diesel'; F.system = 'direct_injection'; if (c.compression_ratio < 14) c.compression_ratio = 17;
    } else { if (F.fuel === 'diesel') F.fuel = 'sp95'; if (c.compression_ratio > 14) c.compression_ratio = 10.5; if (F.system === 'direct_injection') F.system = 'port_injection'; if (!F.injector) F.injector = { flow_cc_min: r1(unit(c) * 0.75, 10), per_cylinder: 1, end_of_injection_deg: 420, rail_bar: 3 }; }
  }
  /** Injection diesel de départ : dose plafonnée à lambda 1,35 pour l'air admis, suralimentation comprise. */
  function injection(c) {
    const top = r1(c.operating.redline_rpm, 100), rpm = [0.2, 0.37, 0.52, 0.75, 1].map((f) => r1(top * f, 50)), load = [0, 0.25, 0.5, 0.75, 1], boost = c.turbo ? 1 + Math.max(0, ...c.turbo.boost_target.map((p) => p[1])) : 1, mg = unit(c) * 1.18 * 0.9 * boost / (14.5 * 1.35), map = (f, s) => ({ rpm: [...rpm], load: [...load], values: load.map((l) => rpm.map((n) => r1(f(n / top, l), s))) });
    return { nozzle_holes: 6, nozzle_hole_mm: 0.13, rail_map: map((n, l) => 280 + 520 * n + 800 * l * Math.min(1, 0.35 + n), 10), main_timing_map: map((n, l) => 1 + 11 * n + 3 * l * n, 1), pilot_mg: 1.5, pilot_advance_deg: 14, full_load_mg: [[rpm[0], r1(mg * 0.6, 0.5)], [rpm[1], r1(mg * 0.95, 0.5)], [rpm[2], r1(mg, 0.5)], [rpm[4], r1(mg * 0.8, 0.5)]], smoke_lambda: 1.2, egr_map: null, swirl: 2 };
  }
  function addTurbo(c) {
    const V = unit(c) * c.cylinders.length / 1000, d = r1(44 * Math.sqrt(V / 1.5)), op = c.operating;
    c.turbo = { compressor_wheel_mm: d, turbine_wheel_mm: r1(d * 0.88), turbine_area_mm2: r1(230 * V, 5), turbine_area_max_mm2: 0, wastegate_d_mm: r1(22 * Math.sqrt(V / 1.5)), compressor_efficiency: 0.72, turbine_efficiency: 0.66, inertia_kgm2: +(2e-5 * (d / 44) ** 5).toPrecision(2), max_speed_rpm: r1(500 / (Math.PI * d / 1000) * 60, 1000), boost_target: [[op.idle_rpm, 0.05], [r1(op.redline_rpm * 0.4, 50), 0.7], [op.redline_rpm, 0.6]], intercooler_efficiency: 0.7, intercooler_volume_l: +(V * 2.5).toFixed(1), intercooler_drop_pa: 6000, turbine_node: '' };
    if (c.intake.layout !== 'plenum') { c.intake.layout = 'plenum'; if (!(c.intake.plenum_l > 0)) c.intake.plenum_l = +(V * 1.2).toFixed(1); } fix(c);
  }
  /** La turbine suit la ligne : si son nœud disparaît, elle passe à la liaison qui reçoit le plus de primaires. */
  function fix(c) {
    if (!c.turbo) return; const ex = c.exhaust, M = ExhaustModels, ok = ex.nodes.filter((n) => M.kindOf(n) !== 'outlet'); if (ok.some((n) => n.id === c.turbo.turbine_node)) return;
    const n = ok.map((q) => [ex.pipes.filter((p) => p.to === q.id && M.srcCyl(p) !== null).length, q.id]).sort((a, b) => b[0] - a[0])[0]; c.turbo.turbine_node = n ? n[1] : '';
  }

  // --- Sélecteurs d'architecture ------------------------------------------------------------------------
  function kinds() {
    const c = Store.cfg, a = can('two') || two(c), b = (can('diesel') || diesel(c)) && !two(c); if (!a && !b) return null;
    return Ctl.section('Principe', h('div.nums', null, a ? Ctl.select('Cycle', [['four_stroke', '4 temps'], ['two_stroke', '2 temps']], (k) => k.cycle || 'four_stroke', setCycle) : null, b ? Ctl.select('Allumage', [['spark', 'Commandé (essence)'], ['compression', 'Par compression (diesel)']], (k) => k.ignition_kind || 'spark', setIgnition) : null));
  }

  // --- Onglet des lumières ------------------------------------------------------------------------------
  function lumieres(box, live) {
    live.dial = Dials.ports(); const t = (k) => (c) => (c.two_stroke || {})[k], w = (k) => (c, v) => { c.two_stroke[k] = v; }, T = () => Store.cfg.two_stroke || {}, k = kindOf(T().induction), i = (n) => (c) => (((c.two_stroke || {}).induction || {})[k] || {})[n], wi = (n) => (c, v) => { c.two_stroke.induction[k][n] = v; };
    box.append(Ctl.section('Diagramme', h('div.split', null, live.dial, h('div', null, num('Échappement ouvert', '°', 140, 210, 1, t('exhaust_duration_deg'), w('exhaust_duration_deg'), { min: 60, max: 260, key: 'lumE' }), num('Transferts ouverts', '°', 90, 150, 1, t('transfer_duration_deg'), w('transfer_duration_deg'), { min: 40, max: 220, key: 'lumT' }),
      h('p.muted', null, 'Durées symétriques autour du PMB. Un tour de cadran = un tour de vilebrequin.')))),
    Ctl.section('Lumières', Ctl.grid(num('Largeur d\'échappement', 'mm', 10, 90, 0.5, t('exhaust_port_width_mm'), w('exhaust_port_width_mm'), { min: 2, max: 300, hint: 'Corde développée totale' }), num('Largeur des transferts', 'mm', 20, 200, 1, t('transfer_port_width_mm'), w('transfer_port_width_mm'), { min: 4, max: 600, hint: 'Somme des transferts et du boost' }), num('Qualité de conduit', '×', 0.6, 1.4, 0.01, (c) => t('flow_quality')(c) ?? 1, w('flow_quality'), { min: 0.2, max: 2 })),
      h('div.outs', null, Ctl.out('Hauteur d\'échappement', () => fmt(portHeight(Store.cfg, T().exhaust_duration_deg), 1), 'mm'), Ctl.out('Hauteur des transferts', () => fmt(portHeight(Store.cfg, T().transfer_duration_deg), 1), 'mm'), Ctl.out('Bouffée (échappement seul)', () => fmt((T().exhaust_duration_deg - T().transfer_duration_deg) / 2, 1), '°'), Ctl.out('Rapport volumétrique, lumières fermées', () => { const c = Store.cfg, s = drop(c, 180 - T().exhaust_duration_deg / 2) / c.stroke_mm; return fmt(1 + (c.compression_ratio - 1) * s, 1) + ' : 1'; })),
      Ctl.points('Valve à l\'échappement', '× hauteur', (c) => (c.two_stroke || {}).power_valve || [], 1, { min: 0.3, max: 1, step: 0.05, ensure: (c) => (c.two_stroke.power_valve ||= []) })),
    Ctl.section('Carter et transferts', Ctl.grid(num('Compression primaire', ': 1', 1.2, 1.7, 0.01, t('crankcase_compression'), w('crankcase_compression'), { min: 1.05, max: 3 }), num('Longueur des transferts', 'mm', 20, 150, 1, t('transfer_length_mm'), w('transfer_length_mm'), { min: 5, max: 400 }), num('Huile dans l\'essence', '%', 0, 6, 0.1, (c) => (t('oil_ratio')(c) || 0) * 100, (c, v) => { c.two_stroke.oil_ratio = v / 100; }, { min: 0, max: 15 }))),
    Ctl.section('Admission au carter', Ctl.select('Commande', [['reed', 'Clapets'], ['piston_port', 'Jupe de piston'], ['rotary_valve', 'Distributeur rotatif']], (c) => kindOf((c.two_stroke || {}).induction), (c, v) => { c.two_stroke.induction = { [v]: INDUCTION[v](c) }; }), Ctl.grid(...(k === 'reed' ? [num('Lamelles', '', 2, 12, 1, i('petals'), (c, v) => wi('petals')(c, Math.round(v)), { min: 1, max: 32 }), num('Largeur d\'une lamelle', 'mm', 8, 50, 0.5, i('width_mm'), wi('width_mm'), { min: 2, max: 120 }), num('Longueur libre', 'mm', 10, 60, 0.5, i('length_mm'), wi('length_mm'), { min: 3, max: 150 }), num('Épaisseur', 'mm', 0.15, 1, 0.01, i('thickness_mm'), wi('thickness_mm'), { min: 0.05, max: 3 }), num('Levée maximale', 'mm', 2, 20, 0.5, i('max_lift_mm'), wi('max_lift_mm'), { min: 0.5, max: 50 })]
      : k === 'piston_port' ? [num('Admission ouverte', '°', 100, 200, 1, i('duration_deg'), wi('duration_deg'), { min: 40, max: 300 }), num('Largeur', 'mm', 10, 90, 0.5, i('width_mm'), wi('width_mm'), { min: 2, max: 300 })] : [num('Ouverture, avant PMH', '°', 90, 180, 1, i('open_deg'), wi('open_deg'), { min: 20, max: 230 }), num('Fermeture, après PMH', '°', 30, 100, 1, i('close_deg'), wi('close_deg'), { min: 0, max: 150 }), num('Section de passage', 'mm²', 100, 2500, 10, i('area_mm2'), wi('area_mm2'), { min: 10, max: 10000 })]))));
  }

  // --- Onglet suralimentation ---------------------------------------------------------------------------
  function suralimentation(box) {
    const on = !!Store.cfg.turbo, t = (k) => (c) => (c.turbo || {})[k] ?? 0, w = (k) => (c, v) => { c.turbo[k] = v; }, pct = (k, label, lo, hi, o) => num(label, '%', lo, hi, 1, (c) => t(k)(c) * 100, (c, v) => { c.turbo[k] = v / 100; }, { key: k, ...o });
    box.append(Ctl.section('Turbocompresseur', Ctl.check('Moteur suralimenté', (c) => !!c.turbo, (c, v) => { if (v) addTurbo(c); else c.turbo = null; }, { hint: 'Turbine à l\'échappement, compresseur en amont du plenum' }))); if (!on) return;
    const vgt = Store.cfg.turbo.turbine_area_max_mm2 > 0, M = ExhaustModels;
    box.append(Ctl.section('Pression visée à pleine charge', Ctl.points('Pression de suralimentation', 'bar', (c) => (c.turbo || {}).boost_target || [], 0.5, { min: 0, max: 5, step: 0.05, keep: 1 }), h('p.muted', null, 'Pression relative au plenum. Elle n\'est atteinte que si la turbine reçoit assez d\'énergie.')),
    Ctl.section('Compresseur', Ctl.grid(num('Diamètre de roue', 'mm', 25, 100, 0.5, t('compressor_wheel_mm'), w('compressor_wheel_mm'), { min: 10, max: 300, key: 'cd', hint: 'Exducteur' }), pct('compressor_efficiency', 'Rendement maximal', 55, 82, { min: 20, max: 90 }), num('Régime maximal', '× 1000 tr/min', 60, 300, 1, (c) => t('max_speed_rpm')(c) / 1000, (c, v) => { c.turbo.max_speed_rpm = v * 1000; }, { min: 10, max: 500 }), num('Inertie du rotor', 'g·cm²', 20, 2000, 1, (c) => t('inertia_kgm2')(c) * 1e7, (c, v) => { c.turbo.inertia_kgm2 = v / 1e7; }, { min: 1, max: 100000 }))),
    Ctl.section('Turbine', h('div.nums', null, Ctl.select('Régulation', [['wg', 'Géométrie fixe, soupape de décharge'], ['vgt', 'Géométrie variable']], (c) => (t('turbine_area_max_mm2')(c) > 0 ? 'vgt' : 'wg'), (c, v) => { const q = c.turbo; if (v === 'vgt') { q.turbine_area_max_mm2 = r1(q.turbine_area_mm2 * 2.5, 5); q.wastegate_d_mm = 0; } else { q.turbine_area_max_mm2 = 0; q.wastegate_d_mm = q.wastegate_d_mm || 22; } }),
      Ctl.select('Emplacement', Store.cfg.exhaust.nodes.filter((n) => M.kindOf(n) !== 'outlet').map((n) => [n.id, n.label]), t('turbine_node'), w('turbine_node'))), Ctl.grid(num('Diamètre de roue', 'mm', 20, 95, 0.5, t('turbine_wheel_mm'), w('turbine_wheel_mm'), { min: 10, max: 300, key: 'td' }), num(vgt ? 'Section minimale' : 'Section au col', 'mm²', 50, 2500, 5, t('turbine_area_mm2'), w('turbine_area_mm2'), { min: 10, max: 20000 }), vgt ? num('Section maximale', 'mm²', 100, 5000, 5, t('turbine_area_max_mm2'), w('turbine_area_max_mm2'), { min: 11, max: 40000 }) : num('Soupape de décharge', 'mm', 0, 60, 0.5, t('wastegate_d_mm'), w('wastegate_d_mm'), { min: 0, max: 150 }), pct('turbine_efficiency', 'Rendement maximal', 50, 80, { min: 20, max: 90 }))),
    Ctl.section('Échangeur', Ctl.grid(pct('intercooler_efficiency', 'Efficacité', 0, 95, { min: 0, max: 98, hint: '0 = sans échangeur' }), num('Volume', 'L', 0, 20, 0.1, t('intercooler_volume_l'), w('intercooler_volume_l'), { min: 0, max: 100 }), num('Perte de charge', 'mbar', 0, 300, 5, (c) => t('intercooler_drop_pa')(c) / 100, (c, v) => { c.turbo.intercooler_drop_pa = v * 100; }, { min: 0, max: 2000 }))));
  }

  // --- Injection diesel, dans l'onglet alimentation ---------------------------------------------------------
  function dieselFuel(box, live) {
    const g = (c) => c.fueling.diesel || {}, d = (k) => (c) => g(c)[k] ?? 0, w = (k) => (c, v) => { c.fueling.diesel[k] = v; }, D = Store.cfg.fueling.diesel;
    box.append(Ctl.section('Injecteur', Ctl.grid(num('Trous', '', 4, 12, 1, d('nozzle_holes'), (c, v) => { c.fueling.diesel.nozzle_holes = Math.round(v); }, { min: 1, max: 24 }), num('Diamètre des trous', 'mm', 0.08, 0.3, 0.005, d('nozzle_hole_mm'), w('nozzle_hole_mm'), { min: 0.03, max: 1, digits: 3 }), num('Swirl', '', 0, 5, 0.1, d('swirl'), w('swirl'), { min: 0, max: 12, hint: 'Rotation de l\'air rapportée au régime' })), h('div.outs', null, Ctl.out('Section totale des trous', () => fmt(d('nozzle_holes')(Store.cfg) * Math.PI / 4 * d('nozzle_hole_mm')(Store.cfg) ** 2, 3), 'mm²'))),
    Ctl.section('Débit', Ctl.points('Pleine charge', 'mg/coup', (c) => g(c).full_load_mg || [], 30, { min: 0, max: 1000, step: 0.5, keep: 1 }), Ctl.grid(num('Lambda minimal (fumées)', '', 1, 2, 0.01, d('smoke_lambda'), w('smoke_lambda'), { min: 0.8, max: 4 }), num('Pré-injection', 'mg', 0, 6, 0.1, d('pilot_mg'), w('pilot_mg'), { min: 0, max: 50, hint: '0 = sans pré-injection' }), num('Avance de la pré-injection', '°', 0, 40, 1, d('pilot_advance_deg'), w('pilot_advance_deg'), { min: 0, max: 90, hint: 'Avant l\'injection principale' }))));
    const map = (title, o, extra) => { const m = new MapGrid(o); live.maps.push(m); box.append(Ctl.section(title, extra, m.root)); };
    map('Pression de rampe, bar', { label: 'Pression de rampe', get: (c) => g(c).rail_map, step: 50, digits: 0, min: 100, max: 3500, kind: 'seq' });
    map('Début d\'injection principale, degrés avant PMH', { label: 'Avance à l\'injection', get: (c) => g(c).main_timing_map, step: 1, digits: 0, min: -20, max: 40, kind: 'seq' });
    const egr = Ctl.check('Recirculation des gaz (EGR)', (c) => !!g(c).egr_map, (c, v) => { const q = c.fueling.diesel, m = q.rail_map; q.egr_map = v ? { rpm: [...m.rpm], load: [...m.load], values: m.load.map((l) => m.rpm.map((n) => (l < 0.55 && n < 3000 ? 0.3 : 0))) } : null; });
    if (D.egr_map) map('Taux d\'EGR, de 0 à 1', { label: 'Taux d\'EGR', get: (c) => g(c).egr_map, step: 0.05, digits: 2, min: 0, max: 0.7, kind: 'seq' }, egr); else box.append(Ctl.section('Recirculation', egr));
  }
  return { two, diesel, can, drop, portHeight, inlet, setCycle, setIgnition, addTurbo, fix, kinds, lumieres, suralimentation, dieselFuel };
})();
