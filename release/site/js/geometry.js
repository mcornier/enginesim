'use strict';
// Cotes 3D (mm) : tout vient de describe() du cœur Rust (mechanics.rs). Cinématique identique à kinematics.rs.
const Geometry = (() => {
  const firing = (cfg, i) => mod(360 - cfg.cylinders[i].crank_offset_deg + cfg.banks[cfg.cylinders[i].bank].angle_deg, 720);

  function build(cfg, desc) {
    const d = desc.dims, k = d.crankshaft;
    const G = {
      B: d.bore, R: d.crank_radius, stroke: d.stroke, L: d.rod.length, rod: d.rod, pitch: d.cylinder_pitch,
      pinD: k.crankpin_d, journalD: k.main_journal_d, journalW: k.main_journal_width, rodW: d.rod.big_width, webT: k.web_thickness, webW: k.web_width,
      webR: k.counterweight_radius, cwArc: k.counterweight_arc_deg, compH: d.piston.compression_height, pistonH: d.piston.height,
      wristD: d.pin.outer_d, wristIn: d.pin.inner_d, wristL: d.pin.length, flyD: d.flywheel.diameter, flyT: d.flywheel.thickness,
      deck: d.deck_height, liner: d.liner_length, vin: d.intake_valve, vex: d.exhaust_valve,
    };
    G.skirt = Math.max(0, G.pistonH - G.compH);
    G.cyl = desc.cylinders.map((c, i) => ({
      i, x: c.z_mm, bank: c.bank, angle: c.bank_angle_deg, e: c.axis_offset_mm, firing: c.firing_deg, two: cfg.cycle === 'two_stroke', pin: c.pin_angle_deg, split: c.pin_split_deg || 0, throw: c.throw_index,
      top: Math.sqrt((G.L + G.R) ** 2 - c.axis_offset_mm ** 2), bottom: Math.sqrt(Math.max(1, (G.L - G.R) ** 2 - c.axis_offset_mm ** 2)),
    }));
    const by = new Map(); G.cyl.forEach((c) => (by.get(c.throw) || by.set(c.throw, []).get(c.throw)).push(c));
    G.groups = [...by.values()].map((cs) => {
      cs.sort((a, b) => a.x - b.x); const lo = cs[0].x - G.rodW / 2, hi = cs[cs.length - 1].x + G.rodW / 2;
      return { cyl: cs, x: (lo + hi) / 2, half: (hi - lo) / 2, shared: cs.every((c) => Math.abs(c.split) < 0.5) };
    }).sort((a, b) => a.x - b.x);
    const a = G.groups[0], z = G.groups[G.groups.length - 1];
    G.x0 = a.x - a.half - G.webT - G.journalW; G.x1 = z.x + z.half + G.webT + G.journalW;
    return G;
  }
  /** Maneton (y, z) et hauteur d'axe de piston dans le repère du fût, en mm. */
  function slider(G, c, cycleDeg) {
    const a = (cycleDeg + c.pin - c.angle) * DEG, y = G.R * Math.cos(a), z = G.R * Math.sin(a);
    return { py: y, pz: z, s: y + Math.sqrt(Math.max(1, G.L ** 2 - (z - c.e) ** 2)) };
  }
  /** Angle local du cycle : 0 = PMH croisement, 360 = PMH combustion. */
  const local = (c, cycleDeg) => mod(cycleDeg - c.firing + 360, 720);
  /** Degrés après le dernier PMH combustion : tous les 720° en 4 temps, tous les 360° en 2 temps. */
  const since = (c, cycleDeg) => mod(cycleDeg - c.firing, c.two ? 360 : 720);

  /** Levée (mm) à l'angle local, quand le cœur ne la fournit pas (diagramme, attente du direct). */
  function lift(set, isIntake, th, rpm = 0) {
    const adv = table1(set.phaser, rpm) || 0, mult = set.lift_curve && set.lift_curve.length ? table1(set.lift_curve, rpm) : 1;
    const a = (isIntake ? -set.open_deg : 540 - set.open_deg) - adv, b = (isIntake ? 180 + set.close_deg : 720 + set.close_deg) - adv;
    const max = set.lift_mm * mult, ref = clamp((set.ref_lift_mm ?? 1) / Math.max(0.1, max), 0, 0.9);
    const x0 = Math.asin(Math.sqrt(ref)) / Math.PI, dur = (b - a) / (1 - 2 * x0), u = mod(th - a + x0 * dur, 720) / dur;
    return u >= 1 ? 0 : max * Math.sin(Math.PI * u) ** 2;
  }
  return { build, slider, local, since, lift, firing };
})();
