//! Reseau complet : robustesse, bilans, son, validation de la configuration, performances.
use enginesim_core::config::*;
use enginesim_core::network::*;
use enginesim_core::ports::*;
use std::f64::consts::PI;

const FS: f64 = 48_000.0;

fn seg(l: f64, a: f64, b: f64) -> Segment { Segment { length_mm: l, d_in_mm: a, d_out_mm: b } }
fn cylp(i: usize, to: &str, s: Vec<Segment>) -> ExPipe {
    ExPipe { id: format!("p{i}"), label: format!("Primaire {}", i + 1), from: ExSource::Cylinder(i), to: to.into(), segments: s, absorption: 0.0 }
}
fn nodep(id: &str, a: &str, b: &str, s: Vec<Segment>, abs: f64) -> ExPipe {
    ExPipe { id: id.into(), label: format!("Conduit {id}"), from: ExSource::Node(a.into()), to: b.into(), segments: s, absorption: abs }
}
fn node(id: &str, kind: ExNodeKind) -> ExNode { ExNode { id: id.into(), label: format!("Noeud {id}"), kind } }

fn config(n: usize, layout: IntakeLayout, exhaust: Exhaust) -> EngineConfig {
    let v: serde_json::Value = serde_json::json!({
        "id": "t", "name": "t", "bore_mm": 86.0, "stroke_mm": 86.0, "rod_length_mm": 145.0, "compression_ratio": 10.5,
        "banks": [{"name": "A", "angle_deg": 0.0}],
        "cylinders": (0..n).map(|i| serde_json::json!({"bank": 0, "crank_offset_deg": 720.0 * i as f64 / n as f64})).collect::<Vec<_>>(),
        "valvetrain": {"intake": {"count": 2, "diameter_mm": 34.0, "lift_mm": 10.0, "open_deg": 20.0, "close_deg": 60.0},
                       "exhaust": {"count": 2, "diameter_mm": 29.0, "lift_mm": 9.5, "open_deg": 60.0, "close_deg": 20.0}},
        "intake": {"layout": "plenum", "runner": [{"length_mm": 280.0, "d_in_mm": 46.0, "d_out_mm": 42.0}], "throttle_d_mm": 60.0, "plenum_l": 3.0},
        "fueling": {"system": "port_injection", "fuel": "sp95", "lambda_map": {"rpm": [1000.0], "load": [1.0], "values": [[1.0]]},
                    "ignition_map": {"rpm": [1000.0], "load": [1.0], "values": [[20.0]]}},
        "exhaust": {"nodes": [], "pipes": []},
        "materials": {"piston": {"material": "alu_cast"}, "pin": {"material": "steel_cast"}, "rod": {"material": "steel_cast"},
                      "crankshaft": {"material": "steel_cast"}, "intake_valve": {"material": "steel_cast"}, "exhaust_valve": {"material": "steel_cast"},
                      "flywheel_mass_kg": 8.0, "flywheel_diameter_mm": 280.0},
        "operating": {"idle_rpm": 900.0, "redline_rpm": 7000.0, "limiter_rpm": 7300.0}
    });
    let mut c: EngineConfig = serde_json::from_value(v).unwrap();
    c.intake.layout = layout;
    c.exhaust = exhaust;
    c
}
fn four_two_one() -> Exhaust {
    use ExNodeKind::*;
    let p = |i, to| cylp(i, to, vec![seg(60.0, 38.0, 40.0), seg(380.0, 40.0, 40.0)]);
    Exhaust {
        nodes: vec![node("a", Junction), node("b", Junction), node("c", Junction), node("m", Chamber { volume_l: 6.0 }), node("s", Outlet)],
        pipes: vec![p(0, "a"), p(1, "b"), p(2, "b"), p(3, "a"),
            nodep("sa", "a", "c", vec![seg(450.0, 45.0, 45.0)], 0.0), nodep("sb", "b", "c", vec![seg(450.0, 45.0, 45.0)], 0.0),
            nodep("tube", "c", "m", vec![seg(1200.0, 54.0, 54.0), seg(400.0, 54.0, 54.0)], 0.3), nodep("fin", "m", "s", vec![seg(350.0, 50.0, 50.0)], 0.0)],
    }
}

/// Cylindre 0D minimal (adiabatique, chaleur degagee pres du PMH) pour exciter le reseau.
struct Cyl { m: f64, e: f64, b: f64, phase: f64 }
const G: f64 = 1.33;
const R: f64 = 287.0;
struct Rig { net: Network, cyl: Vec<Cyl>, th: f64, bc: Vec<CylBoundary>, fl: Vec<CylFlows>, fire: f64, air: f64 }
impl Rig {
    fn new(cfg: &EngineConfig, dx: f64) -> Rig {
        let net = Network::new(cfg, dx).unwrap();
        let n = cfg.cylinders.len();
        let v0 = vol(0.0).0;
        let cyl = (0..n).map(|i| Cyl { m: 1e5 * v0 / (R * 400.0), e: 1e5 * v0 / (G - 1.0), b: 0.0, phase: 720.0 * i as f64 / n as f64 }).collect();
        Rig { net, cyl, th: 0.0, bc: vec![CylBoundary::default(); n], fl: vec![CylFlows::default(); n], fire: 1.0, air: 0.0 }
    }
    fn step(&mut self, dt: f64, rpm: f64) {
        let dth = rpm * 6.0 * dt;
        for (c, b) in self.cyl.iter().zip(&mut self.bc) {
            let t = (self.th + c.phase).rem_euclid(720.0);
            let v = vol(t).0;
            let lift = |a: f64, z: f64| { let x = (t - a).rem_euclid(720.0) / z; if x < 1.0 { (PI * x).sin().powi(2) } else { 0.0 } };
            let p = c.e * (G - 1.0) / v;
            *b = CylBoundary { p, t: p * v / (c.m * R), yb: c.b / c.m, yf: 0.0, gamma: G, r: R,
                               area_in: 6.5e-4 * lift(690.0, 270.0), area_ex: 5.5e-4 * lift(480.0, 270.0) };
        }
        self.net.step(dt, &self.bc, &mut self.fl);
        for (c, f) in self.cyl.iter_mut().zip(&self.fl) {
            let t = (self.th + c.phase).rem_euclid(720.0);
            let (v, dv) = vol(t);
            let p = c.e * (G - 1.0) / v;
            let cp = G * R / (G - 1.0);
            for q in [&f.intake, &f.exhaust] { c.m += q.mdot * dt; c.e += q.mdot * dt * cp * q.t0; c.b += q.mdot * dt * q.yb; }
            c.e -= p * dv * dth;
            if (350.0..410.0).contains(&t) { let h = self.fire * 2.4e6 * (c.m - c.b).max(0.0) * dth / (410.0 - t).max(dth); c.e += h * 0.8; c.b += h / 2.4e6; }
            c.m = c.m.max(1e-6); c.b = c.b.clamp(0.0, c.m);
            let (lo, hi) = (150.0 * c.m * R / (G - 1.0), 3200.0 * c.m * R / (G - 1.0));
            c.e = c.e.clamp(lo, hi);
            self.air += f.intake.mdot * dt;
        }
        self.th = (self.th + dth).rem_euclid(720.0);
    }
}
fn vol(t: f64) -> (f64, f64) {
    let vd = 5e-4;
    let a = t.to_radians();
    (vd / 9.5 + 0.5 * vd * (1.0 - a.cos()), 0.5 * vd * a.sin() * PI / 180.0)
}
fn sane(net: &Network) {
    let mut p = vec![0f32; net.cell_count()];
    net.write_pressure(&mut p);
    assert!(p.iter().all(|x| x.is_finite() && *x > 0.0 && *x < 40.0), "{p:?}");
    let mut s = vec![ProbeState::default(); net.probes().len()];
    net.read_probes(&mut s);
    for (s, i) in s.iter().zip(net.probes()) {
        assert!(s.p.is_finite() && s.t > 80.0 && s.t < 4000.0 && s.u.abs() < 1700.0 && (-1e-6..=1.0 + 1e-6).contains(&s.yb), "{} {s:?}", i.id);
    }
    for k in 0..net.outlets().len() { let f = net.outlet_flow(k); assert!(f.mdot.is_finite() && f.u.is_finite()); }
}

#[test]
fn engine_runs_and_balances() {
    for layout in [IntakeLayout::Plenum, IntakeLayout::IndividualThrottles] {
        let mut c = config(4, layout, four_two_one());
        if layout == IntakeLayout::IndividualThrottles { c.intake.throttle_d_mm = 45.0; c.intake.airbox_l = 8.0; c.intake.snorkel = Some(seg(200.0, 70.0, 70.0)); }
        let mut r = Rig::new(&c, 0.02);
        for p in r.net.probes() { println!("  {:2} {:12} {:9} {}", p.order, p.family, p.kind, p.label); }
        let rpm = 6000.0;
        let cyc = (120.0 / rpm * FS) as usize;
        for _ in 0..40 * cyc { r.step(1.0 / FS, rpm); }
        let (air0, m0) = (r.air, r.net.totals());
        let (mut o, mut i, mut ex) = (0.0, 0.0, 0.0);
        let mut pm: Vec<(f64, f64, f64)> = vec![(0.0, 1e9, 0.0); r.net.probes().len()];
        let mut st = vec![ProbeState::default(); pm.len()];
        for _ in 0..4 * cyc {
            r.step(1.0 / FS, rpm);
            for (k, q) in r.net.outlets().iter().enumerate() { if q.family == "echappement" { o += r.net.outlet_flow(k).mdot / FS } else { i -= r.net.outlet_flow(k).mdot / FS } }
            ex -= r.fl.iter().map(|f| f.exhaust.mdot).sum::<f64>() / FS;
            r.net.read_probes(&mut st);
            for (a, s) in pm.iter_mut().zip(&st) { a.0 += s.p / (4 * cyc) as f64; a.1 = a.1.min(s.p); a.2 = a.2.max(s.p); }
        }
        let m1 = r.net.totals();
        let air = r.air - air0;
        println!("{layout:?} : VE {:.3}, air {:.4} g/cycle, bouche {:.4}, sortie {:.4}, sous-cycles {:?}", air / 16.0 / (5e-4 * 1.185), air / 4.0 * 1e3, i / 4.0 * 1e3, o / 4.0 * 1e3, r.net.substeps());
        for (a, q) in pm.iter().zip(r.net.probes()) { println!("  {:32} moy {:.3} min {:.3} max {:.3} bar", q.label, a.0 * 1e-5, a.1 * 1e-5, a.2 * 1e-5); }
        // bilans exacts : ce qui entre - ce qui sort = variation de masse contenue
        assert!((i - air - (m1[0].0 - m0[0].0)).abs() < 2e-3 * air, "admission {i} {air}");
        assert!((ex - o - (m1[1].0 - m0[1].0)).abs() < 2e-3 * ex, "echappement {ex} {o}");
        assert!((o / air - 1.0).abs() < 0.03);
        sane(&r.net);
    }
}

#[test]
fn closed_throttle_vacuum() {
    let mut r = Rig::new(&config(4, IntakeLayout::Plenum, four_two_one()), 0.02);
    r.net.set_throttle(0.0);
    for _ in 0..FS as usize { r.step(1.0 / FS, 3000.0); }
    let mut s = vec![ProbeState::default(); r.net.probes().len()];
    r.net.read_probes(&mut s);
    let k = r.net.probes().iter().position(|p| p.id == "in:plenum").unwrap();
    println!("papillon ferme a 3000 tr/min : plenum {:.3} bar, debit col {:.3} g/s", s[k].p * 1e-5, r.net.throat(0).mdot * 1e3);
    assert!(s[k].p < 0.4e5 && s[k].p > 0.05e5);
    sane(&r.net);
    // arret, reouverture brutale, redemarrage
    r.net.set_throttle(1.0);
    for _ in 0..4800 { r.step(1.0 / FS, 9000.0); }
    r.fire = 0.0;
    for _ in 0..48000 { r.step(1.0 / FS, 0.0); }
    sane(&r.net);
}

#[test]
fn fuel_throat_and_ambient() {
    let mut c = config(2, IntakeLayout::IndividualThrottles, Exhaust {
        nodes: vec![node("j", ExNodeKind::Junction), node("s", ExNodeKind::Outlet)],
        pipes: vec![cylp(0, "j", vec![seg(500.0, 42.0, 42.0)]), cylp(1, "j", vec![seg(500.0, 42.0, 42.0)]), nodep("t", "j", "s", vec![seg(800.0, 50.0, 50.0)], 0.0)] });
    c.fueling.system = FuelSystem::Carburetor;
    c.fueling.carburetor = Some(Carburetor { count: 2, venturi_mm: 34.0, main_jet_mm: 1.3, idle_jet_mm: 0.5, air_jet_mm: 0.0, constant_velocity: false });
    c.intake.throttle_d_mm = 40.0;
    let mut r = Rig::new(&c, 0.02);
    r.net.set_ambient(90_000.0, 285.0);
    let cyc = (120.0 / 5000.0 * FS) as usize;
    let (mut inj, mut got, mut air, mut col, mut umax) = (0.0, 0.0, 0.0, 0.0, 0.0f64);
    for k in 0..60 * cyc {
        for i in 0..2 {
            let t = r.net.throat(i);
            assert!(t.p > 3e4 && t.p < 1.4e5 && t.rho > 0.3, "{t:?}");
            let m = t.mdot.max(0.0) / 14.0;
            r.net.add_fuel(i, m);
            if k >= 50 * cyc { inj += m / FS; if i == 0 { col += t.mdot / FS; } umax = umax.max(t.u); }
        }
        r.step(1.0 / FS, 5000.0);
        if k >= 50 * cyc { for f in &r.fl { got += f.intake.mdot * f.intake.yf / FS; } air += r.fl[0].intake.mdot / FS; }
    }
    println!("carburant injecte {:.3} g, aspire {:.3} g ; air col {:.3} g, soupape {:.3} g ; vitesse max au venturi {umax:.0} m/s", inj * 1e3, got * 1e3, col * 1e3, air * 1e3);
    assert!((got / inj - 1.0).abs() < 0.03);
    assert!((air / (col + 0.5 * inj) - 1.0).abs() < 0.03);
    sane(&r.net);
}

struct Rng(u64);
impl Rng {
    fn f(&mut self) -> f64 { self.0 ^= self.0 << 13; self.0 ^= self.0 >> 7; self.0 ^= self.0 << 17; (self.0 >> 11) as f64 / (1u64 << 53) as f64 }
    fn r(&mut self, a: f64, b: f64) -> f64 { a + (b - a) * self.f() }
    fn n(&mut self, n: usize) -> usize { ((self.f() * n as f64) as usize).min(n - 1) }
}

#[test]
fn fuzz_geometries() {
    let mut g = Rng(0x9E37_79B9_7F4A_7C15);
    let mut worst: f64 = 0.0;
    for _ in 0..150 {
        let n = 1 + g.n(6);
        let segs = |g: &mut Rng| (0..1 + g.n(3)).map(|_| seg(g.r(1.0, 10.0).powf(g.r(1.0, 3.0)).min(1500.0), g.r(8.0, 150.0), g.r(8.0, 150.0))).collect::<Vec<_>>();
        let nj = 1 + g.n(4);
        let mut nodes: Vec<_> = (0..nj).map(|k| node(&format!("n{k}"), if g.f() < 0.5 { ExNodeKind::Junction } else { ExNodeKind::Chamber { volume_l: g.r(0.01, 8.0) } })).collect();
        nodes.push(node("out", ExNodeKind::Outlet));
        let mut pipes: Vec<_> = (0..n).map(|i| cylp(i, &format!("n{}", g.n(nj)), segs(&mut g))).collect();
        for k in 0..nj {
            let to = if k + 1 < nj { format!("n{}", k + 1) } else { "out".into() };
            let a = g.f() * (g.f() * 2.0).floor();
            pipes.push(nodep(&format!("c{k}"), &format!("n{k}"), &to, segs(&mut g), a));
            if g.f() < 0.3 { let b = g.n(nj); if b != k { pipes.push(nodep(&format!("x{k}"), &format!("n{k}"), &format!("n{b}"), segs(&mut g), 0.0)); } }
        }
        let mut c = config(n, if g.f() < 0.5 { IntakeLayout::Plenum } else { IntakeLayout::IndividualThrottles }, Exhaust { nodes, pipes });
        c.intake.runner = segs(&mut g);
        c.intake.throttle_d_mm = g.r(10.0, 120.0);
        c.intake.plenum_l = g.r(0.0, 5.0);
        if g.f() < 0.5 { c.intake.airbox_l = g.r(0.0, 10.0); }
        if g.f() < 0.5 { c.intake.snorkel = Some(segs(&mut g).remove(0)); }
        let mut r = Rig::new(&c, g.r(0.008, 0.04));
        for _ in 0..6 {
            r.net.set_throttle(if g.f() < 0.3 { 0.0 } else { g.f() });
            // rupture brutale : 6 a 12 bar / 1500 a 2800 K dans un cylindre
            let k = g.n(n);
            let (p, t) = (g.r(6e5, 12e5), g.r(1500.0, 2800.0));
            let v = vol((r.th + r.cyl[k].phase).rem_euclid(720.0)).0;
            r.cyl[k].m = p * v / (R * t); r.cyl[k].e = p * v / (G - 1.0); r.cyl[k].b = r.cyl[k].m;
            let rpm = g.r(0.0, 14_000.0);
            let m0 = r.net.totals();
            let mut d = [0.0; 2];
            let mut gross = 0.0;
            for _ in 0..1200 {
                r.step(1.0 / FS, rpm);
                for f in &r.fl { d[0] -= f.intake.mdot / FS; d[1] -= f.exhaust.mdot / FS; gross += (f.intake.mdot.abs() + f.exhaust.mdot.abs()) / FS; }
                for (k, o) in r.net.outlets().iter().enumerate() { let m = r.net.outlet_flow(k).mdot / FS; d[(o.family == "echappement") as usize] -= m; gross += m.abs(); }
            }
            sane(&r.net);
            // bilan de masse de chaque cote
            let m1 = r.net.totals();
            for k in 0..2 {
                let e = (m1[k].0 - m0[k].0 - d[k]).abs() / (gross + m0[k].0);
                worst = worst.max(e);
                assert!(e < 5e-3, "bilan de masse cote {k} : {e:.2e}");
            }
        }
        // moteur arrete : aucune liaison ne reste bloquee loin de la pression ambiante
        r.fire = 0.0;
        r.net.set_throttle(1.0);
        // (jusqu'a 4 s : une grosse chambre se vide lentement par un tube de 8 mm)
        let mut st = vec![ProbeState::default(); r.net.probes().len()];
        let mut far = vec![];
        for _ in 0..16 {
            for _ in 0..12_000 { r.step(1.0 / FS, 0.0); }
            r.net.read_probes(&mut st);
            far = st.iter().zip(r.net.probes()).filter(|(s, _)| (s.p / 101_325.0 - 1.0).abs() > 0.10).map(|(s, p)| (p.id.clone(), s.p)).collect::<Vec<_>>();
            if far.is_empty() { break; }
        }
        assert!(far.is_empty(), "reseau bloque : {far:?}");
    }
    println!("fuzz : 150 reseaux, pire ecart de bilan de masse {worst:.1e}");
}

/// Debit nul (soupapes fermees, papillon ouvert ou ferme, avec/sans carburateur) : tout reste fini.
#[test]
fn zero_flow_is_finite() {
    for layout in [IntakeLayout::Plenum, IntakeLayout::IndividualThrottles] {
        for carb in [false, true] {
            for airbox in [0.0, 6.0] {
                let mut c = config(4, layout, four_two_one());
                c.intake.airbox_l = airbox;
                if carb {
                    c.fueling.system = FuelSystem::Carburetor;
                    c.fueling.carburetor = Some(Carburetor { count: 2, venturi_mm: 34.0, main_jet_mm: 1.3, idle_jet_mm: 0.5, air_jet_mm: 0.0, constant_velocity: false });
                }
                let mut net = Network::new(&c, 0.02).unwrap();
                let bc = vec![CylBoundary::default(); 4];
                let mut fl = vec![CylFlows::default(); 4];
                let check = |net: &Network, fl: &[CylFlows]| {
                    for i in 0..4 {
                        let t = net.throat(i);
                        assert!([t.mdot, t.p, t.rho, t.u].iter().all(|x| x.is_finite()) && t.p > 5e4 && t.rho > 0.5, "{t:?}");
                        let (a, b) = net.port_state(i);
                        for s in [a, b] { assert!([s.p, s.t, s.u, s.yb].iter().all(|x| x.is_finite()) && s.t > 200.0, "{s:?}"); }
                        for f in [fl[i].intake, fl[i].exhaust] { assert!(f.mdot == 0.0 && f.t0.is_finite() && f.yb.is_finite() && f.yf.is_finite(), "{f:?}"); }
                    }
                    let mut s = vec![ProbeState::default(); net.probes().len()];
                    net.read_probes(&mut s);
                    assert!(s.iter().all(|s| [s.p, s.t, s.u, s.yb].iter().all(|x| x.is_finite()) && s.p > 5e4 && s.t > 200.0));
                    for k in 0..net.outlets().len() { let f = net.outlet_flow(k); assert!([f.mdot, f.u, f.rho, f.t].iter().all(|x| x.is_finite())); }
                };
                check(&net, &fl); // avant tout pas
                for open in [1.0, 0.0, 1.0] {
                    net.set_throttle(open);
                    for _ in 0..2000 { net.step(1.0 / FS, &bc, &mut fl); check(&net, &fl); }
                }
            }
        }
    }
}

/// Energie relative au-dessus de `fc` de la derivee d'un signal (fenetre de Hann, DFT directe).
fn hf_db(x: &[f64], fc: f64, fs: f64) -> f64 {
    let n = x.len();
    let d: Vec<f64> = (1..n).map(|i| x[i] - x[i - 1]).collect();
    let (mut lo, mut hi) = (0.0, 0.0);
    let mut f = 50.0;
    while f < 0.49 * fs {
        let (mut a, mut b) = (0.0, 0.0);
        for (i, v) in d.iter().enumerate() {
            let w = 0.5 - 0.5 * (2.0 * PI * i as f64 / n as f64).cos();
            let ph = 2.0 * PI * f * i as f64 / fs;
            a += w * v * ph.cos(); b += w * v * ph.sin();
        }
        if f < fc { lo += a * a + b * b } else { hi += a * a + b * b }
        f += 25.0;
    }
    10.0 * (hi / lo).log10()
}

#[test]
fn outlet_is_smooth_and_substep_independent() {
    let c = config(4, IntakeLayout::Plenum, four_two_one());
    // moteur en charge : contenu numerique au-dela de 12 kHz, et accord 48 kHz / 96 kHz
    let run = |fs: f64| {
        let mut r = Rig::new(&c, 0.02);
        let k = r.net.outlets().iter().position(|o| o.family == "echappement").unwrap();
        let warm = (0.6 * fs) as usize;
        for _ in 0..warm { r.step(1.0 / fs, 4000.0); }
        (0..(0.06 * fs) as usize).map(|_| { r.step(1.0 / fs, 4000.0); r.net.outlet_flow(k).mdot }).collect::<Vec<_>>()
    };
    let (a, b) = (run(48e3), run(96e3));
    let m = a.iter().sum::<f64>() / a.len() as f64;
    let (mut e, mut s) = (0.0, 0.0);
    for i in 0..a.len() { let y = 0.5 * (b[2 * i] + b[2 * i + 1]); e += (a[i] - y).powi(2); s += (a[i] - m).powi(2); }
    let err = (e / s).sqrt();
    let hf = hf_db(&a, 12e3, 48e3);
    println!("sortie : ecart 48/96 kHz {:.2} % ; energie de dQ/dt > 12 kHz : {hf:.1} dB", err * 100.0);
    assert!(err < 0.05 && hf < -45.0);
    // repos total : aucun bruit propre
    let mut r = Rig::new(&c, 0.02);
    r.fire = 0.0;
    for x in &mut r.bc { *x = CylBoundary::default(); }
    let bc = r.bc.clone();
    for _ in 0..96_000 { r.net.step(1.0 / FS, &bc, &mut r.fl); }
    let k = 0;
    let y: Vec<f64> = (0..4800).map(|_| { r.net.step(1.0 / FS, &bc, &mut r.fl); r.net.outlet_flow(k).mdot }).collect();
    let d = (1..y.len()).map(|i| (y[i] - y[i - 1]).powi(2)).sum::<f64>().sqrt() / (y.len() as f64).sqrt();
    let da = (1..a.len()).map(|i| (a[i] - a[i - 1]).powi(2)).sum::<f64>().sqrt() / (a.len() as f64).sqrt();
    println!("plancher de bruit au repos : {:.1} dB sous le signal en charge", 20.0 * (d / da).log10());
    assert!(20.0 * (d / da).log10() < -70.0);
}

#[test]
fn multiple_exhaust_pipes_and_crossover() {
    use ExNodeKind::*;
    let e = Exhaust { nodes: vec![node("a", Junction), node("b", Junction), node("s", Outlet), node("t", Outlet), node("r", Junction)],
        pipes: vec![cylp(0, "a", vec![seg(400.0, 45.0, 45.0)]), ExPipe { id: "bis".into(), ..cylp(0, "b", vec![seg(500.0, 40.0, 40.0)]) },
            cylp(1, "b", vec![seg(400.0, 45.0, 45.0)]), nodep("h", "b", "a", vec![seg(30.0, 40.0, 40.0)], 0.0), nodep("res", "a", "r", vec![seg(300.0, 30.0, 30.0)], 0.0),
            nodep("x", "a", "s", vec![seg(700.0, 48.0, 48.0)], 1.0), nodep("y", "b", "t", vec![seg(700.0, 48.0, 48.0)], 0.0)] };
    let mut r = Rig::new(&config(2, IntakeLayout::IndividualThrottles, e), 0.02);
    for _ in 0..48_000 { r.step(1.0 / FS, 5000.0); }
    sane(&r.net);
    assert_eq!(r.net.outlets().len(), 4);
}

#[test]
fn clear_french_errors() {
    let err = |f: &dyn Fn(&mut EngineConfig)| {
        let mut c = config(4, IntakeLayout::Plenum, four_two_one());
        f(&mut c);
        let e = Network::new(&c, 0.02).err().expect("devrait echouer");
        println!("  {e}");
        e
    };
    assert!(err(&|c| c.exhaust.pipes[0].to = "zz".into()).contains("inconnu"));
    assert!(err(&|c| c.exhaust.pipes[4].from = ExSource::Node("zz".into())).contains("inconnu"));
    assert!(err(&|c| { c.exhaust.pipes.remove(0); }).contains("cylindre 1 n'est relié"));
    assert!(err(&|c| c.exhaust.nodes[4].kind = ExNodeKind::Junction).contains("aucune sortie"));
    assert!(err(&|c| c.exhaust.pipes[0].from = ExSource::Cylinder(9)).contains("n'existe pas"));
    assert!(err(&|c| c.exhaust.pipes[0].segments[0].length_mm = 0.0).contains("longueur"));
    assert!(err(&|c| c.exhaust.pipes[0].segments[0].d_in_mm = f64::NAN).contains("diamètre"));
    assert!(err(&|c| c.exhaust.pipes[0].segments.clear()).contains("aucun segment"));
    assert!(err(&|c| c.exhaust.nodes.push(node("seul", ExNodeKind::Junction))).contains("aucun conduit"));
    assert!(err(&|c| c.exhaust.nodes.push(node("a", ExNodeKind::Junction))).contains("deux fois"));
    assert!(err(&|c| c.intake.runner.clear()).contains("admission"));
    assert!(err(&|c| c.exhaust.pipes[4].to = "a".into()).contains("lui-même"));
}

/// cargo test --release --test gas_network -- --ignored --nocapture bench
#[test]
#[ignore]
fn bench() {
    for (n, dx) in [(4usize, 0.02), (16, 0.02), (16, 0.025), (16, 0.012), (16, 0.03)] {
        let pipes = |base: usize| (0..4).map(move |i| cylp(base + i, &format!("c{}", base / 4), vec![seg(600.0, 40.0, 42.0)]));
        let (mut nodes, mut ps) = (vec![], vec![]);
        for b in 0..n / 4 {
            nodes.push(node(&format!("c{b}"), ExNodeKind::Junction));
            nodes.push(node(&format!("o{b}"), ExNodeKind::Outlet));
            ps.extend(pipes(4 * b));
            ps.push(nodep(&format!("t{b}"), &format!("c{b}"), &format!("o{b}"), vec![seg(1500.0, 60.0, 60.0)], 0.3));
        }
        let c = config(n, IntakeLayout::IndividualThrottles, Exhaust { nodes, pipes: ps });
        let mut r = Rig::new(&c, dx);
        for _ in 0..24_000 { r.step(1.0 / FS, 7000.0); }
        // rejeu : on ne chronometre que Network::step
        let mut t = std::time::Duration::ZERO;
        let steps = 48_000;
        let mut sub = (0u64, 0u64);
        for _ in 0..steps / 48 {
            let bcs: Vec<_> = (0..48).map(|_| { r.step(1.0 / FS, 7000.0); r.bc.clone() }).collect();
            let t0 = std::time::Instant::now();
            for b in &bcs { r.net.step(1.0 / FS, b, &mut r.fl); }
            t += t0.elapsed();
            let s = r.net.substeps(); sub.0 += s.0 as u64; sub.1 += s.1 as u64;
        }
        let cells = r.net.cell_count();
        let k = (steps / 48) as f64;
        println!("{n} cyl dx {:.0} mm : {cells} cellules, sous-cycles adm {:.2} / ech {:.2}, {:.0} ns/pas, {:.2} ns/cellule/pas, {:.1} % d'un coeur a 48 kHz",
            dx * 1e3, sub.0 as f64 / k, sub.1 as f64 / k, t.as_nanos() as f64 / steps as f64, t.as_nanos() as f64 / steps as f64 / cells as f64, t.as_secs_f64() * 100.0);
    }
}

/// Regime etabli : deux cycles successifs doivent etre identiques. Un Newton arrete trop tot aux bords a
/// faible debit injecte un bruit de plusieurs dizaines de % ici, sans rien changer aux bilans.
#[test]
fn steady_cycles_repeat() {
    for (layout, name) in [(IntakeLayout::IndividualThrottles, "papillons individuels"), (IntakeLayout::Plenum, "plenum")] {
        let mut r = Rig::new(&config(4, layout, four_two_one()), 0.03);
        r.net.set_throttle(1.0);
        let cyc = 3840; // 1500 tr/min a 48 kHz
        let mut q = Vec::new();
        for i in 0..cyc * 50 {
            r.step(1.0 / FS, 1500.0);
            if i >= cyc * 48 { q.push((0..r.net.outlets().len()).map(|k| r.net.outlet_flow(k).mdot).sum::<f64>()); }
        }
        let (a, b) = q.split_at(cyc);
        let av = a.iter().sum::<f64>() / cyc as f64;
        let ac = a.iter().map(|x| (x - av).powi(2)).sum::<f64>();
        let e = (a.iter().zip(b).map(|(x, y)| (x - y).powi(2)).sum::<f64>() / ac).sqrt();
        println!("{name}, 1500 tr/min : ecart cycle a cycle du signal de sortie {:.3} %", e * 100.0);
        assert!(e < 0.005, "{name} : {e}");
    }
}
