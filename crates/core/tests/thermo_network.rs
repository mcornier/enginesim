//! Cylindre + alimentation couples au vrai reseau 1D, sur les configurations livrees (lecture seule).
//! `cargo test --release --test thermo_network -- --nocapture`
use enginesim_core::config::EngineConfig;
use enginesim_core::cylinder::{CylControl, CylinderModel};
use enginesim_core::fuel::AirPath;
use enginesim_core::kinematics::Kinematics;
use enginesim_core::network::Network;
use enginesim_core::ports::{CylBoundary, CylFlows};
use std::path::PathBuf;

fn load(name: &str) -> EngineConfig {
    let dir = std::env::var("ENGINESIM_PRESETS").map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../presets"));
    serde_json::from_str(&std::fs::read_to_string(dir.join(format!("{name}.json"))).unwrap()).unwrap()
}

struct Out { lambda: f64, net: f64, ve: f64, res: f64, fired: f64, adv: f64, reversal: f64, p_port: f64, lmin: f64, lmax: f64 }

fn run(c: &EngineConfig, rpm: f64, throttle: f64, seconds: f64) -> Out {
    let n = c.cylinders.len();
    let mut net = Network::new(c, 0.02).unwrap();
    net.set_throttle(throttle);
    let mut cyl: Vec<_> = (0..n).map(|i| CylinderModel::new(c, i)).collect();
    let kin: Vec<_> = (0..n).map(|i| Kinematics::new(c, i)).collect();
    let dt = 1.0 / 48_000.0;
    let ctl = CylControl { load: throttle, ..Default::default() };
    let mut flows = vec![CylFlows::default(); n];
    let mut crank = 0.0f64;
    let steps = (seconds * 48_000.0) as usize;
    let vd = c.displacement_m3() / n as f64;
    let mut o = Out { lambda: 0.0, net: 0.0, ve: 0.0, res: 0.0, fired: 0.0, adv: 0.0, reversal: 0.0, p_port: 0.0, lmin: 9.0, lmax: 0.0 };
    let (mut k, mut abs, mut sum, mut pk) = (0.0, 0.0, 0.0, 0.0);
    let mut seen = vec![0; n];
    for s in 0..steps {
        let d = 6.0 * rpm * dt;
        let th: Vec<f64> = (0..n).map(|i| (crank - c.firing_deg(i) + 360.0).rem_euclid(720.0)).collect();
        let bc: Vec<CylBoundary> = (0..n).map(|i| cyl[i].boundary(th[i], rpm)).collect();
        for i in 0..n {
            let t = net.throat(i);
            let p = net.port_state(i).0.p;
            let mv = cyl[i].fuel_port(dt, th[i], th[i] + d, rpm, &AirPath { mdot: t.mdot, p: t.p, rho: t.rho, p_port: p }, &ctl);
            net.add_fuel(i, mv);
            if s > steps * 2 / 3 { abs += t.mdot.abs(); sum += t.mdot; o.p_port += p; pk += 1.0; }
        }
        net.step(dt, &bc, &mut flows);
        for i in 0..n {
            cyl[i].step(dt, th[i], th[i] + d, rpm, kin[i].volume(th[i]), kin[i].volume(th[i] + d), &flows[i], &ctl);
            let t = cyl[i].telemetry();
            if t.cycles != seen[i] {
                seen[i] = t.cycles;
                if s > steps * 2 / 3 {
                    k += 1.0;
                    o.lambda += t.air_mass; o.reversal += t.fuel_mass;
                    o.net += t.imep_net_bar; o.ve += t.air_mass / (1.184 * vd); o.res += t.residual;
                    o.fired += t.fired as u32 as f64; o.adv += t.ignition_deg;
                    o.lmin = o.lmin.min(t.lambda); o.lmax = o.lmax.max(t.lambda);
                }
            }
        }
        crank = (crank + d) % 720.0;
    }
    o.lambda /= o.reversal * cyl[0].fuel.fuel.afr;
    o.reversal = abs / sum.abs().max(1e-12);
    o.p_port /= pk;
    for x in [&mut o.net, &mut o.ve, &mut o.res, &mut o.fired, &mut o.adv] { *x /= k; }
    o
}
fn show(name: &str, rpm: f64, thr: f64, o: &Out) {
    println!("{name:10} {rpm:5.0} gaz {thr:.2} | lambda {:.2} [{:.2}-{:.2}] PMI {:5.2} VE {:.2} resid {:.2} allumes {:.2} avance {:4.1} |m|/m {:.2} p conduit {:.2} bar",
        o.lambda, o.lmin, o.lmax, o.net, o.ve, o.res, o.fired, o.adv, o.reversal, o.p_port * 1e-5);
}

#[test]
fn coupled_lambda_is_plausible() {
    let c = load("v6-90");
    for rpm in [3000.0, 4800.0] {
        let o = run(&c, rpm, 1.0, 1.0);
        show("v6-90", rpm, 1.0, &o);
        assert!((0.78..1.0).contains(&o.lambda), "{}", o.lambda);
        assert!((9.0..15.0).contains(&o.net) && o.fired > 0.99);
    }
    // reflux forts : le carburant doit atteindre le cylindre et non filer pendant le croisement
    for (name, rpm, t) in [("v12-90", 2900.0, 1.0), ("v4-90-360", 3000.0, 0.5), ("v4-90-360", 10000.0, 1.0)] {
        let o = run(&load(name), rpm, t, 1.0);
        show(name, rpm, t, &o);
        assert!((0.80..1.02).contains(&o.lambda) && o.fired > 0.99, "{name} {rpm}");
    }
    let c = load("v2-75");
    let o = run(&c, 8000.0, 1.0, 1.0);
    show("v2-75", 8000.0, 1.0, &o);
    assert!((o.lambda - 0.88).abs() < 0.04 && o.fired > 0.99);
    assert!((10.0..16.0).contains(&o.net));
}

/// Regime et papillon imposes en fonction du temps, allumage coupe a la demande sur le cylindre 0.
/// Renvoie (instant, cylindre, lambda, allume) a chaque fin de cycle ayant aspire de l'air.
fn transient(c: &EngineConfig, seconds: f64, f: &dyn Fn(f64) -> (f64, f64, bool)) -> Vec<(f64, usize, f64, bool)> {
    let n = c.cylinders.len();
    let mut net = Network::new(c, 0.02).unwrap();
    let mut cyl: Vec<_> = (0..n).map(|i| CylinderModel::new(c, i)).collect();
    let kin: Vec<_> = (0..n).map(|i| Kinematics::new(c, i)).collect();
    let dt = 1.0 / 48_000.0;
    let mut flows = vec![CylFlows::default(); n];
    let (mut crank, mut seen, mut out) = (0.0f64, vec![0; n], vec![]);
    for s in 0..(seconds * 48_000.0) as usize {
        let time = s as f64 * dt;
        let (rpm, throttle, spark) = f(time);
        net.set_throttle(throttle);
        let d = 6.0 * rpm * dt;
        let th: Vec<f64> = (0..n).map(|i| (crank - c.firing_deg(i) + 360.0).rem_euclid(720.0)).collect();
        let bc: Vec<CylBoundary> = (0..n).map(|i| cyl[i].boundary(th[i], rpm)).collect();
        let ctl = |i: usize| CylControl { load: throttle, ignition: spark || i > 0, ..Default::default() };
        for i in 0..n {
            let t = net.throat(i);
            let p = net.port_state(i).0.p;
            let mv = cyl[i].fuel_port(dt, th[i], th[i] + d, rpm, &AirPath { mdot: t.mdot, p: t.p, rho: t.rho, p_port: p }, &ctl(i));
            net.add_fuel(i, mv);
        }
        net.step(dt, &bc, &mut flows);
        for i in 0..n {
            cyl[i].step(dt, th[i], th[i] + d, rpm, kin[i].volume(th[i]), kin[i].volume(th[i] + d), &flows[i], &ctl(i));
            let t = cyl[i].telemetry();
            if t.cycles != seen[i] { seen[i] = t.cycles; if t.air_mass > 0.0 { out.push((time, i, t.lambda, t.fired)); } }
        }
        crank = (crank + d) % 720.0;
    }
    out
}
fn span(v: &[(f64, usize, f64, bool)], a: f64, b: f64) -> (f64, f64, f64) {
    let w: Vec<_> = v.iter().filter(|x| x.0 >= a && x.0 < b).collect();
    (w.iter().map(|x| x.2).fold(f64::INFINITY, f64::min), w.iter().map(|x| x.2).fold(0.0, f64::max), w.iter().filter(|x| x.3).count() as f64 / w.len() as f64)
}

/// Lancement, coup de gaz, retour au ralenti, sans aucune aide de la boucle.
#[test]
fn transients_keep_a_burnable_mixture() {
    for name in ["i4", "v2-75", "v8-90-cp", "i2-360", "v4-90-180", "v4-90-360", "v6-90"] {
        let c = load(name);
        let idle = c.operating.idle_rpm;
        // papillon ferme : filet de ralenti ; coup de gaz a 1 s en 60 ms, lever de pied a 2 s
        let small = if name == "v8-90-cp" { 0.012 } else { 0.03 };
        let go = |t: f64| {
            let g = ((t - 1.0) / 0.06).clamp(0.0, 1.0) - ((t - 2.0) / 0.06).clamp(0.0, 1.0);
            let r = if t < 0.4 { 250.0 } else { idle } + 2.0 * idle * (((t - 1.0) / 0.5).clamp(0.0, 1.0) - ((t - 2.0) / 0.5).clamp(0.0, 1.0));
            (r, small + (0.6 - small) * g, true)
        };
        let v = transient(&c, 4.0, &go);
        let first = v.iter().find(|x| x.3).map_or(f64::NAN, |x| x.0);
        let (idl, tip, wot, back, end) = (span(&v, 0.6, 1.0), span(&v, 1.0, 1.4), span(&v, 1.5, 2.0), span(&v, 2.0, 2.8), span(&v, 3.2, 4.0));
        println!("{name:10} 1er allumage {first:.2} s | ralenti {:.2}-{:.2} ({:.2}) | coup de gaz {:.2}-{:.2} ({:.2}) | etabli {:.2}-{:.2} | lever {:.2}-{:.2} ({:.2}) | ralenti {:.2}-{:.2} ({:.2})",
            idl.0, idl.1, idl.2, tip.0, tip.1, tip.2, wot.0, wot.1, back.0, back.1, back.2, end.0, end.1, end.2);
        assert!(first < 0.6, "{name} : demarrage");
        assert!(tip.0 > 0.65 && tip.1 < 1.8 && tip.2 > 0.97, "{name} : reprise {tip:?}");
        assert!(wot.0 > 0.80 && wot.1 < 1.2, "{name} : charge etablie {wot:?}");
        // lever de pied : le film du collecteur se vide, richesse breve admise
        assert!(back.0 > 0.25 && back.1 < 1.2, "{name} : lever {back:?}");
        assert!(end.0 > 0.60 && end.1 < 1.15 && end.2 > 0.99, "{name} : ralenti {end:?}");
    }
}

/// Un allumage manque ne doit pas noyer les cycles suivants.
#[test]
fn single_misfire_recovers() {
    for name in ["i4", "v8-90-cp", "v4-90-180"] {
        let c = load(name);
        let rpm = 3000.0;
        let v = transient(&c, 1.6, &|t| (rpm, 0.15, !(1.0..1.0 + 120.0 / rpm).contains(&t)));
        let w: Vec<_> = v.iter().filter(|x| x.1 == 0 && x.0 > 0.95 && x.0 < 1.3).collect();
        println!("{name}: {}", w.iter().map(|x| format!("{:.2}{}", x.2, if x.3 { "" } else { "*" })).collect::<Vec<_>>().join(" "));
        assert_eq!(w.iter().filter(|x| !x.3).count(), 1, "{name} : un seul rate");
        assert!(w.iter().all(|x| (0.78..1.2).contains(&x.2)), "{name}");
    }
}

/// Tableau complet (environ 1 min) : `-- --ignored --nocapture`.
#[test]
#[ignore]
fn carburettor_presets_full_load_lambda() {
    for name in ["i2-360", "v4-90-180", "v4-90-360", "v6-90"] {
        let c = load(name);
        for f in [0.35, 0.5, 0.65, 0.8, 0.95] {
            let rpm = f * c.operating.redline_rpm;
            let o = run(&c, rpm, 1.0, 1.2);
            show(name, rpm, 1.0, &o);
        }
        for t in [0.03, 0.06, 0.12, 0.25, 0.5] { show(name, 3000.0, t, &run(&c, 3000.0, t, 1.5)); }
        for t in [0.02, 0.04, 0.07] { show(name, c.operating.idle_rpm, t, &run(&c, c.operating.idle_rpm, t, 3.0)); }
    }
}

#[test]
#[ignore]
fn injected_presets_run() {
    for name in ["v2-75", "i4", "v8-90-cp", "v8-90-fp"] {
        let c = load(name);
        for (rpm, t) in [(0.5 * c.operating.redline_rpm, 1.0), (0.85 * c.operating.redline_rpm, 1.0), (c.operating.idle_rpm, 0.01)] {
            let o = run(&c, rpm, t, if t < 1.0 { 3.0 } else { 1.0 });
            show(name, rpm, t, &o);
        }
    }
}
