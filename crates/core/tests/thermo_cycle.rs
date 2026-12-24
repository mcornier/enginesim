//! Essais chiffres du cylindre 0D avec reservoirs ideaux (sans reseau 1D).
//! `cargo test --release --test thermo_cycle -- --nocapture` affiche les tableaux.
use enginesim_core::config::EngineConfig;
use enginesim_core::cylinder::{CylControl, CylTelemetry, CylinderModel};
use enginesim_core::fuel::{AirPath, Fuel, FuelDelivery};
use enginesim_core::ports::{CylFlows, PortFlow};
use enginesim_core::valve::{Valve, ValveKind};
use serde_json::{json, Value};
use std::f64::consts::PI;

const P0: f64 = 101_325.0;

/// Mono 499 cc (88 x 82), CR 11.
fn base() -> Value {
    json!({
        "id": "t", "name": "t", "bore_mm": 88.0, "stroke_mm": 82.0, "rod_length_mm": 140.0, "compression_ratio": 11.0,
        "banks": [{"name": "A", "angle_deg": 0.0}], "cylinders": [{"bank": 0, "crank_offset_deg": 0.0}],
        "valvetrain": {
            "intake": {"count": 2, "diameter_mm": 35.0, "lift_mm": 10.0, "open_deg": 15.0, "close_deg": 50.0},
            "exhaust": {"count": 2, "diameter_mm": 30.0, "lift_mm": 9.5, "open_deg": 50.0, "close_deg": 15.0}},
        "intake": {"layout": "individual_throttles", "runner": [], "throttle_d_mm": 45.0},
        "fueling": {"system": "port_injection", "fuel": "sp98",
            "lambda_map": {"rpm": [1000.0], "load": [0.0], "values": [[0.88]]},
            "ignition_map": {"rpm": [1000.0], "load": [0.0], "values": [[25.0]]}, "ignition_auto": true},
        "exhaust": {"nodes": [], "pipes": []},
        "materials": {"piston": {"material": "alu_forged"}, "pin": {"material": "x"}, "rod": {"material": "x"},
            "crankshaft": {"material": "x"}, "intake_valve": {"material": "x"}, "exhaust_valve": {"material": "x"},
            "flywheel_mass_kg": 5.0, "flywheel_diameter_mm": 250.0},
        "operating": {"idle_rpm": 1000.0, "redline_rpm": 9000.0, "limiter_rpm": 9500.0}
    })
}
fn cfg(v: &Value) -> EngineConfig { serde_json::from_value(v.clone()).unwrap() }

struct Rig {
    cyl: CylinderModel,
    c: EngineConfig,
    p_in: f64,
    p_ex: f64,
    dt: f64,
    th: f64,
    pool: f64,
    port_air: f64,
    last_in: f64,
    back: [f64; 4], // gaz refoule dans le conduit : masse, T, yb, yf
}

fn nozzle(pu: f64, tu: f64, g: f64, r: f64, pd: f64, a: f64) -> f64 {
    let pr = (pd / pu).max((2.0 / (g + 1.0)).powf(g / (g - 1.0)));
    a * pu / (r * tu).sqrt() * (2.0 * g / (g - 1.0) * (pr.powf(2.0 / g) - pr.powf((g + 1.0) / g))).max(0.0).sqrt()
}

impl Rig {
    fn new(v: &Value) -> Rig {
        let c = cfg(v);
        Rig { cyl: CylinderModel::new(&c, 0), p_in: P0, p_ex: 1.04 * P0, dt: 20e-6, th: 0.0, pool: 0.0, port_air: 2.0e-4, last_in: 0.0, back: [0.0, 305.0, 0.0, 0.0], c }
    }
    fn volume(&self, th: f64) -> f64 {
        let (b, s, l) = (self.c.bore_mm * 1e-3, self.c.stroke_mm * 1e-3, self.c.rod_length_mm * 1e-3);
        let a = PI / 4.0 * b * b;
        let (r, q) = (s / 2.0, th.to_radians());
        a * s / (self.c.compression_ratio - 1.0) + a * (r + l - r * q.cos() - (l * l - (r * q.sin()).powi(2)).sqrt())
    }
    fn step(&mut self, rpm: f64, ctl: &CylControl) {
        let dt = self.dt;
        let (t0, t1) = (self.th, self.th + 6.0 * rpm * dt);
        let b = self.cyl.boundary(t0, rpm);
        let air = AirPath { mdot: self.last_in, p: self.p_in, rho: self.p_in / (287.0 * 305.0), p_port: self.p_in };
        self.pool += self.cyl.fuel_port(dt, t0, t1, rpm, &air, ctl) * dt;
        let v0 = self.volume(t0);
        // debit limite pour ne pas depasser l'equilibre (reservoirs infiniment raides)
        let lim = |dp: f64, t: f64| 0.4 * dp.abs() * v0 / (b.gamma * b.r * t) / dt;
        let mut f = CylFlows::default();
        if b.area_in > 0.0 {
            let yf = self.pool / (self.pool + self.port_air);
            f.intake = if self.p_in > b.p {
                let m = nozzle(self.p_in, 305.0, 1.4, 287.0, b.p, b.area_in).min(lim(self.p_in - b.p, 305.0));
                if self.back[0] > 0.0 {
                    self.back[0] -= m * dt;
                    PortFlow { mdot: m, t0: self.back[1], yb: self.back[2], yf: self.back[3] }
                } else {
                    self.pool = (self.pool - m * yf * dt).max(0.0);
                    PortFlow { mdot: m, t0: 305.0, yb: 0.0, yf }
                }
            } else {
                let m = nozzle(b.p, b.t, b.gamma, b.r, self.p_in, b.area_in).min(lim(self.p_in - b.p, b.t));
                let (o, d) = (self.back[0].max(0.0), m * dt);
                for (k, x) in [b.t, b.yb, b.yf].iter().enumerate() { self.back[k + 1] = (self.back[k + 1] * o + x * d) / (o + d).max(1e-15); }
                self.back[0] = o + d;
                PortFlow { mdot: -m, t0: b.t, yb: b.yb, yf: b.yf }
            };
        }
        if b.area_ex > 0.0 {
            f.exhaust = if self.p_ex > b.p {
                PortFlow { mdot: nozzle(self.p_ex, 1000.0, 1.33, 287.0, b.p, b.area_ex).min(lim(self.p_ex - b.p, 1000.0)), t0: 1000.0, yb: 1.0, yf: 0.0 }
            } else {
                PortFlow { mdot: -nozzle(b.p, b.t, b.gamma, b.r, self.p_ex, b.area_ex).min(lim(self.p_ex - b.p, b.t)), t0: b.t, yb: b.yb, yf: b.yf }
            };
        }
        self.last_in = f.intake.mdot;
        let v1 = self.volume(t1);
        self.cyl.step(dt, t0, t1.rem_euclid(720.0), rpm, v0, v1, &f, ctl);
        self.th = t1.rem_euclid(720.0);
    }
    /// Fait tourner `n` cycles et renvoie la moyenne des `k` derniers.
    fn run(&mut self, rpm: f64, n: u32, k: u32, ctl: &CylControl) -> Avg {
        let mut a = Avg::default();
        let start = self.cyl.telemetry().cycles;
        let mut seen = start;
        while seen < start + n {
            self.step(rpm, ctl);
            let t = self.cyl.telemetry();
            if t.cycles != seen {
                seen = t.cycles;
                if seen > start + n - k { a.push(&t); }
            }
        }
        a.finish();
        a
    }
}

#[derive(Default, Debug, Clone)]
struct Avg { n: f64, net: f64, net2: f64, pmep: f64, pmax: f64, pdeg: f64, lambda: f64, res: f64, ca50: f64, adv: f64, d: f64, b: f64, egt: f64, knock: f64, eff: f64, air: f64, wall: f64, fuel: f64, cov: f64, fired: f64, retard: f64 }
impl Avg {
    fn push(&mut self, t: &CylTelemetry) {
        self.n += 1.0;
        self.net += t.imep_net_bar; self.net2 += t.imep_net_bar.powi(2); self.pmep += t.pmep_bar;
        self.pmax += t.pmax_bar; self.pdeg += t.pmax_deg; self.lambda += t.lambda; self.res += t.residual;
        self.ca50 += if t.ca50.is_nan() { 0.0 } else { t.ca50 };
        self.adv += t.ignition_deg; self.d += t.burn_delay_deg; self.b += t.burn_duration_deg; self.egt += t.egt_k;
        self.knock += t.knock_margin; self.air += t.air_mass; self.wall += t.heat_loss_j; self.fuel += t.fuel_mass;
        self.eff += t.work_j; self.fired += t.fired as u32 as f64; self.retard += t.knock_retard_deg;
    }
    fn finish(&mut self) {
        let n = self.n;
        for x in [&mut self.net, &mut self.net2, &mut self.pmep, &mut self.pmax, &mut self.pdeg, &mut self.lambda, &mut self.res, &mut self.ca50, &mut self.adv, &mut self.d, &mut self.b, &mut self.egt, &mut self.knock, &mut self.air, &mut self.wall, &mut self.fuel, &mut self.eff, &mut self.fired, &mut self.retard] { *x /= n; }
        self.cov = (self.net2 - self.net * self.net).max(0.0).sqrt() / self.net.abs();
    }
    /// (rendement indique net, part paroi) rapportes au PCI du carburant piege.
    fn share(&self, f: &Fuel) -> (f64, f64) { let q = self.fuel * f.lhv; (self.eff / q, self.wall / q) }
}
fn header() { println!("  rpm |  net  pmep | pmax @deg | lam   res  | CA50  av  recul  d10  b80 | EGT  | cliq  | eta  paroi | VE   COV  allum"); }
fn show(rpm: f64, a: &Avg, r: &Rig) {
    let f = Fuel::by_id(&r.c.fueling.fuel);
    let (e, w) = a.share(&f);
    println!("{rpm:5.0} | {:5.2} {:5.2} | {:5.1} {:4.1} | {:4.2} {:5.3} | {:4.1} {:4.1} {:4.1} {:5.1} {:4.1} | {:4.0} | {:5.2} | {:4.3} {:4.3} | {:4.2} {:5.3} {:4.2}",
        a.net, a.pmep, a.pmax, a.pdeg, a.lambda, a.res, a.ca50, a.adv, a.retard, a.d, a.b, a.egt, a.knock, e, w,
        a.air / (1.184 * r.c.displacement_m3()), a.cov, a.fired);
}

#[test]
fn valve_profile_is_smooth_and_hits_reference_angles() {
    let c = cfg(&base());
    let v = Valve::new(&c.valvetrain.intake, ValveKind::Intake);
    let e = Valve::new(&c.valvetrain.exhaust, ValveKind::Exhaust);
    for (val, th) in [(&v, -15.0), (&v, 230.0), (&v, 705.0), (&e, 490.0), (&e, 735.0), (&e, 15.0)] {
        assert!((val.lift(th, 3000.0) - 1e-3).abs() < 1e-6, "{th} {}", val.lift(th, 3000.0));
    }
    assert!((v.lift(107.5, 3000.0) - 10e-3).abs() < 1e-9);
    // continuite de la derivee seconde
    let h = 0.25;
    let acc = |t: f64| (v.lift(t + h, 0.0) - 2.0 * v.lift(t, 0.0) + v.lift(t - h, 0.0)) / (h * h);
    let peak = (0..1440).map(|i| acc(i as f64 * 0.5).abs()).fold(0.0, f64::max);
    for i in 0..2880 { let t = i as f64 * 0.25; assert!((acc(t + h) - acc(t)).abs() < 0.06 * peak, "{t}"); }
    // debit rapporte a la section de tete
    let head = 2.0 * PI / 4.0 * 0.035f64.powi(2);
    let alpha = v.area(107.5, 0.0) / head;
    println!("alpha(L/D=0.286) = {alpha:.3}");
    assert!((0.55..0.66).contains(&alpha));
    // dephaseur : + = plus tot ; levee variable
    let mut s = c.valvetrain.intake.clone();
    s.phaser = vec![[1000.0, 0.0], [3000.0, 20.0]];
    s.lift_curve = vec![[1000.0, 0.5], [3000.0, 1.0]];
    let p = Valve::new(&s, ValveKind::Intake);
    assert!((p.lift(-35.0, 3000.0) - 1e-3).abs() < 1e-6);
    assert!((p.lift(107.5, 1000.0) - 5e-3).abs() < 1e-9);
    assert!((p.open_angle(3000.0) + 35.0).abs() < 1e-9);
}

/// Compression puis detente sans combustion ; parois neutralisees par bilan : on compare
/// l'exposant local et la fermeture du bilan d'energie.
#[test]
fn motored_compression_matches_isentrope_and_energy_closes() {
    let c = cfg(&base());
    let r = Rig::new(&base());
    let ctl = CylControl { ignition: false, fuel: false, ..Default::default() };
    for rpm in [1000.0, 6000.0, 16000.0] {
        let mut cyl = CylinderModel::new(&c, 0);
        cyl.set_state(P0, 330.0, r.volume(180.0), 0.0, 0.0);
        let (mut th, dt) = (180.0f64, 20e-6);
        let mut pmax: f64 = 0.0;
        let mut ln = 0.0; // integrale analytique de gamma dV/V + pertes parois
        while th < 540.0 {
            let t1 = (th + 6.0 * rpm * dt).min(540.0);
            let h = (t1 - th) / (6.0 * rpm);
            let (v0, v1) = (r.volume(th), r.volume(t1));
            let g0 = cyl.boundary(th, rpm).gamma;
            let (p0, w0) = (cyl.p(), cyl.audit.wall);
            cyl.step(h, th, t1, rpm, v0, v1, &CylFlows::default(), &ctl);
            let g1 = cyl.boundary(th, rpm).gamma;
            let g = 0.5 * (g0 + g1);
            // premier principe ferme : d ln p = -g d ln V - (g-1) dQ/(pV)
            ln += -g * (v1 / v0).ln() - (g - 1.0) * (cyl.audit.wall - w0) / (0.5 * (p0 * v0 + cyl.p() * v1));
            if cyl.p() > pmax {
                pmax = cyl.p();
                let ana = P0 * ln.exp();
                assert!((pmax / ana - 1.0).abs() < 4e-3, "{rpm} {th} {pmax} {ana}");
            }
            th = t1;
        }
        let err = cyl.audit.error(cyl.internal_energy());
        println!("entraine {rpm:6.0} tr/min : pmax {:.2} bar, retour PMB {:.3} bar (analytique {:.3}), residu {err:.2e} J", pmax * 1e-5, cyl.p() * 1e-5, P0 * ln.exp() * 1e-5);
        assert!((cyl.p() / (P0 * ln.exp()) - 1.0).abs() < 6e-3);
        assert!(err.abs() < 1e-6);
        assert!((19e5..29e5).contains(&pmax));
    }
}

#[test]
fn wide_open_throttle_sweep() {
    header();
    let ctl = CylControl::default();
    for rpm in [2000.0, 3000.0, 4500.0, 6000.0, 7500.0, 9000.0] {
        let mut r = Rig::new(&base());
        let a = r.run(rpm, 70, 30, &ctl);
        show(rpm, &a, &r);
        let err = r.cyl.audit.error(r.cyl.internal_energy());
        assert!(err.abs() < 1e-3, "bilan {err}");
        if rpm >= 3000.0 {
            let (e, w) = a.share(&Fuel::by_id("sp98"));
            // reservoirs statiques : pas d'accord d'admission, VE ~0,8 ; on borne aussi la PMI a VE = 1
            let ve = a.air / (1.184 * r.c.displacement_m3());
            assert!((9.5..14.0).contains(&a.net), "PMI {}", a.net);
            assert!((12.0..15.0).contains(&(a.net / ve)), "PMI/VE {}", a.net / ve);
            assert!((50.0..95.0).contains(&a.pmax), "pmax {}", a.pmax);
            assert!((900.0..1250.0).contains(&a.egt), "EGT {}", a.egt);
            assert!((0.29..0.40).contains(&e), "rendement {e}");
            assert!((0.08..0.28).contains(&w), "paroi {w}");
            assert!((a.lambda - 0.88).abs() < 0.03, "lambda {}", a.lambda);
            assert!(a.cov < 0.04);
        }
    }
}

#[test]
fn lambda_and_spark_sweeps() {
    let ctl = CylControl::default();
    println!("-- lambda, 5000 tr/min, avance auto");
    header();
    let mut best = (0.0, 0.0);
    let mut eff = Vec::new();
    for l in [0.70, 0.76, 0.82, 0.86, 0.90, 0.95, 1.0, 1.1, 1.2, 1.35, 1.5, 1.7] {
        let mut v = base();
        v["fueling"]["lambda_map"]["values"] = json!([[l]]);
        let mut r = Rig::new(&v);
        let a = r.run(5000.0, 70, 30, &ctl);
        show(5000.0, &a, &r);
        if a.net > best.1 { best = (l, a.net); }
        eff.push((l, a.share(&Fuel::by_id("sp98")).0));
    }
    let be = eff.iter().cloned().fold((0.0, 0.0), |m, x| if x.1 > m.1 { x } else { m });
    println!("puissance max a lambda {:.2}, rendement max a lambda {:.2} ({:.3})", best.0, be.0, be.1);
    assert!((0.82..=0.92).contains(&best.0));
    assert!((1.05..=1.4).contains(&be.0));
    println!("-- avance, 5000 tr/min, lambda 0.88");
    header();
    let mut best = (0.0, 0.0, 0.0);
    for adv in [5.0, 10.0, 15.0, 20.0, 25.0, 30.0, 35.0, 40.0, 45.0] {
        let mut v = base();
        v["fueling"]["ignition_auto"] = json!(false);
        v["fueling"]["ignition_map"]["values"] = json!([[adv]]);
        let mut r = Rig::new(&v);
        let a = r.run(5000.0, 60, 30, &ctl);
        show(5000.0, &a, &r);
        if a.net > best.1 { best = (adv, a.net, a.ca50); }
    }
    println!("MBT : avance {} deg, CA50 {:.1}", best.0, best.2);
    assert!((3.0..13.0).contains(&best.2));
}

#[test]
fn part_load_idle_fuel_cut_and_misfire() {
    header();
    // ralenti : croisement faible (le reservoir ideal avale trop de brules avec un arbre sportif)
    let mut v = base();
    v["valvetrain"]["intake"]["open_deg"] = json!(-15.0);
    v["valvetrain"]["exhaust"]["close_deg"] = json!(-8.0);
    let mut r = Rig::new(&v);
    r.p_in = 0.45 * P0;
    let a = r.run(1000.0, 60, 40, &CylControl { load: 0.05, ..Default::default() });
    show(1000.0, &a, &r);
    assert!(a.fired > 0.85 && a.net > 0.8);
    r.p_in = 0.5 * P0;
    let b = r.run(3000.0, 60, 40, &CylControl { load: 0.3, ..Default::default() });
    show(3000.0, &b, &r);
    // coupure allumage : carburant expulse, pas de chaleur
    let q = r.cyl.audit.heat;
    let c = r.run(3000.0, 10, 5, &CylControl { ignition: false, load: 0.3, ..Default::default() });
    assert!(c.net < 0.0 && c.fuel > 1e-7);
    let q2 = r.cyl.audit.heat;
    let d = r.run(3000.0, 40, 5, &CylControl { fuel: false, load: 0.3, ..Default::default() });
    println!("allumage coupe : PMI {:.2} bar, chaleur {:.1} J (premier cycle), carburant expulse {:.1} mg/cycle ; injection coupee : {:.3} mg", c.net, q2 - q, c.fuel * 1e6, d.fuel * 1e6);
    assert!(d.fuel < 0.05 * c.fuel);
}

#[test]
fn injector_saturation_leans_out() {
    let mut v = base();
    v["fueling"]["injector"] = json!({"flow_cc_min": 200.0, "per_cylinder": 1, "end_of_injection_deg": 420.0, "rail_bar": 3.0});
    for rpm in [3000.0, 6000.0, 9000.0] {
        let mut r = Rig::new(&v);
        let a = r.run(rpm, 60, 20, &CylControl::default());
        println!("injecteur 200 cc/min a {rpm} : lambda {:.2}, fenetre {:.2}, PMI {:.2}", a.lambda, r.cyl.telemetry().injector_duty, a.net);
        if rpm < 4000.0 { assert!((a.lambda - 0.88).abs() < 0.03) }
        if rpm > 8000.0 { assert!(a.lambda > 1.05) }
    }
}

#[test]
fn other_fuels_and_direct_injection() {
    header();
    for (fuel, sys, eoi) in [("sp95", "port_injection", 420.0), ("sp98", "port_injection", 420.0), ("e85", "port_injection", 420.0), ("sp98", "direct_injection", 220.0)] {
        let mut v = base();
        v["compression_ratio"] = json!(12.5);
        v["fueling"]["fuel"] = json!(fuel);
        v["fueling"]["system"] = json!(sys);
        v["fueling"]["injector"] = json!({"flow_cc_min": 900.0, "per_cylinder": 1, "end_of_injection_deg": eoi, "rail_bar": 3.0});
        let mut r = Rig::new(&v);
        let a = r.run(3000.0, 80, 30, &CylControl::default());
        print!("{fuel} {sys}\n");
        show(3000.0, &a, &r);
        assert!((a.lambda - 0.88).abs() < 0.03, "{fuel} {}", a.lambda);
    }
}

#[test]
fn carburettor_curve() {
    for (cv, dv, dj, di, da) in [(true, 36.0, 1.25, 0.42, 0.7), (false, 35.5, 1.22, 0.40, 0.7), (false, 35.5, 1.22, 0.40, 0.0), (false, 35.5, 1.35, 0.40, 0.7)] {
        let mut v = base();
        v["fueling"]["system"] = json!("carburetor");
        v["fueling"]["fuel"] = json!("sp95");
        v["fueling"]["carburetor"] = json!({"count": 1, "venturi_mm": dv, "main_jet_mm": dj, "idle_jet_mm": di, "air_jet_mm": da, "constant_velocity": cv});
        let c = cfg(&v);
        let mut out = Vec::new();
        print!("CV={cv} venturi {dv} gicleur {dj} air {da} :");
        for m in [0.002, 0.005, 0.01, 0.02, 0.04, 0.08, 0.12, 0.16, 0.20] {
            let mut f = FuelDelivery::new(&c, 0);
            let l = f.carb_steady_lambda(&AirPath { mdot: m, p: P0, rho: 1.18, p_port: P0 - 200.0 }, 1.0);
            print!(" {:.0}g/s:{l:.2}", m * 1e3);
            out.push(l);
        }
        println!();
        if !cv { assert!(out[1] > 1.15 * out[4], "seuil d'amorcage"); }
        if !cv { assert!(out[8] < out[5], "enrichissement a fort debit"); }
        // moteur complet
        let mut line = String::new();
        for rpm in [3000.0, 5000.0, 7000.0, 9000.0] {
            let mut r = Rig::new(&v);
            let a = r.run(rpm, 60, 20, &CylControl::default());
            line += &format!("  {rpm}: lambda {:.2} PMI {:.1}", a.lambda, a.net);
        }
        println!("   moteur{line}");
    }
}

#[test]
fn diesel_cycle_is_plausible() {
    let mut v = base();
    v["ignition_kind"] = json!("compression");
    v["compression_ratio"] = json!(17.5);
    v["fueling"]["fuel"] = json!("diesel");
    v["fueling"]["system"] = json!("direct_injection");
    v["fueling"]["ignition_map"]["values"] = json!([[10.0]]);
    header();
    for (l, lo, hi) in [(1.35, 6.5, 11.5), (2.5, 3.0, 7.0), (5.0, 1.0, 3.8)] {
        v["fueling"]["lambda_map"]["values"] = json!([[l]]);
        for rpm in [1500.0, 3000.0, 4000.0] {
            let mut r = Rig::new(&v);
            let a = r.run(rpm, 40, 10, &CylControl::default());
            show(rpm, &a, &r);
            assert!((a.lambda / l - 1.0).abs() < 0.03, "{}", a.lambda);
            assert!((lo..hi).contains(&a.net), "PMI {}", a.net);
            assert!((45.0..130.0).contains(&a.pmax), "pmax {}", a.pmax);
            assert!(r.cyl.audit.error(r.cyl.internal_energy()).abs() < 1e-3);
        }
    }
}

#[test]
fn stable_and_deterministic_at_16000() {
    let mut v = base();
    v["bore_mm"] = json!(74.0); v["stroke_mm"] = json!(48.0); v["rod_length_mm"] = json!(95.0);
    let run = |dt: f64| { let mut r = Rig::new(&v); r.dt = dt; let a = r.run(16000.0, 60, 30, &CylControl::default()); show(16000.0, &a, &r); a };
    let (a, b, c) = (run(20e-6), run(20e-6), run(4e-6));
    assert_eq!(a.net, b.net);
    assert!((a.net / c.net - 1.0).abs() < 0.05, "{} {}", a.net, c.net);
}

/// Cout de boundary() + step() (indicatif, build release).
#[test]
fn performance() {
    let r0 = Rig::new(&base());
    let ctl = CylControl::default();
    for rpm in [3000.0, 9000.0, 16000.0] {
        let mut r = Rig::new(&base());
        r.run(rpm, 5, 1, &ctl);
        let dt = 1.0 / 48_000.0;
        // volumes precalcules, debits d'orifice nuls : on ne mesure que le cylindre
        let n = 400_000;
        let vols: Vec<f64> = (0..7201).map(|i| r0.volume(i as f64 * 0.1)).collect();
        let vol = |t: f64| vols[(t * 10.0) as usize % 7200];
        let mut th = r.th;
        r.cyl.set_state(P0, 400.0, vol(th), 0.05, 0.06);
        let mut s = 0.0;
        let t = std::time::Instant::now();
        for _ in 0..n {
            let t1 = (th + 6.0 * rpm * dt) % 720.0;
            let b = r.cyl.boundary(th, rpm);
            let mut f = CylFlows::default();
            f.intake = PortFlow { mdot: if b.area_in > 0.0 { 0.02 } else { 0.0 }, t0: 305.0, yb: 0.0, yf: 0.065 };
            f.exhaust = PortFlow { mdot: if b.area_ex > 0.0 { -b.area_ex * 40.0 * b.p / 1e5 } else { 0.0 }, t0: b.t, yb: b.yb, yf: b.yf };
            r.cyl.step(dt, th, t1, rpm, vol(th), vol(t1), &f, &ctl);
            s += b.p;
            th = t1;
        }
        println!("{rpm:6} tr/min : {:.0} ns par pas ({:.1e})", t.elapsed().as_nanos() as f64 / n as f64, s / n as f64);
    }
}

/// Double allumage, alesage 108 : combustion plus courte, avance MBT plus faible, meilleure tenue aux residuels.
#[test]
fn twin_plugs_burn_faster_and_tolerate_residuals() {
    let mut out = Vec::new();
    header();
    for n in [1, 2] {
        let mut v = base();
        v["bore_mm"] = json!(108.0); v["stroke_mm"] = json!(71.0); v["fueling"]["fuel"] = json!("e85"); // hors cliquetis
        v["valvetrain"]["intake"]["diameter_mm"] = json!(42.0); v["valvetrain"]["exhaust"]["diameter_mm"] = json!(36.0);
        v["fueling"]["spark_plugs"] = json!(n);
        let mut r = Rig::new(&v);
        let full = r.run(6000.0, 70, 30, &CylControl::default());
        show(6000.0, &full, &r);
        // avance optimale par balayage
        let mut mbt = (0.0, 0.0);
        for k in 0..12 {
            let adv = 8.0 + 3.0 * k as f64;
            v["fueling"]["ignition_auto"] = json!(false);
            v["fueling"]["ignition_map"]["values"] = json!([[adv]]);
            let a = Rig::new(&v).run(6000.0, 50, 30, &CylControl::default());
            if a.net > mbt.1 { mbt = (adv, a.net); }
        }
        // faible charge, fort croisement : beaucoup de residuels
        v["fueling"]["ignition_auto"] = json!(true);
        v["valvetrain"]["intake"]["open_deg"] = json!(0.0); v["valvetrain"]["exhaust"]["close_deg"] = json!(0.0);
        let mut r = Rig::new(&v);
        r.p_in = 0.40 * P0;
        let low = r.run(1400.0, 100, 60, &CylControl { load: 0.05, ..Default::default() });
        show(1400.0, &low, &r);
        println!("{n} bougie(s) : MBT {:.0} deg, PMI {:.2}", mbt.0, mbt.1);
        out.push((full, mbt, low));
    }
    let (a, b) = (&out[0], &out[1]);
    assert!((0.70..0.82).contains(&(b.0.b / a.0.b)), "10-90 {}", b.0.b / a.0.b);
    assert!((0.65..0.85).contains(&(b.0.d / a.0.d)), "delai {}", b.0.d / a.0.d);
    assert!(b.1 .0 <= a.1 .0 - 3.0, "MBT");
    assert!(b.0.adv < a.0.adv - 4.0);
    assert!(b.0.net >= a.0.net);
    assert!(b.2.cov < a.2.cov && b.2.fired >= a.2.fired);
}

/// Plafond d'avance (regulation de ralenti) : respecte, sans derive de l'avance automatique ensuite.
#[test]
fn max_advance_caps_without_windup() {
    let mut r = Rig::new(&base());
    let free = CylControl::default();
    r.run(3000.0, 40, 10, &free);
    let before = r.cyl.telemetry().ignition_deg;
    r.run(3000.0, 60, 10, &CylControl { max_advance: 2.0, ..free });
    let capped = r.cyl.telemetry();
    assert!(capped.ignition_deg <= 2.0 + 1e-9 && capped.fired);
    r.run(3000.0, 2, 1, &free);
    let after = r.cyl.telemetry().ignition_deg;
    println!("avance libre {before:.1}, plafonnee {:.1}, puis {after:.1}", capped.ignition_deg);
    assert!((after - before).abs() < 6.0);
}

/// L'air fourni par la boucle remplace l'estimation, puis expire.
#[test]
fn external_air_estimate() {
    let mut r = Rig::new(&base());
    let ctl = CylControl::default();
    r.run(3000.0, 60, 10, &ctl);
    let (l0, air) = (r.cyl.telemetry().lambda, r.cyl.fuel.fresh_air());
    for _ in 0..4 { r.cyl.fuel.set_air_estimate(1.25 * air); r.run(3000.0, 1, 1, &ctl); }
    let l1 = r.cyl.telemetry().lambda;
    r.run(3000.0, 30, 10, &ctl);
    let l2 = r.cyl.telemetry().lambda;
    println!("lambda {l0:.2}, air annonce +25 % : {l1:.2}, puis {l2:.2}");
    assert!(l1 < 0.88 * l0 && (l2 - l0).abs() < 0.03);
}
