use enginesim_core::config::EngineConfig;
use enginesim_core::kinematics::Kinematics;
use enginesim_core::materials;
use enginesim_core::mechanics::{describe, Mechanics};
use serde_json::json;

struct E {
    b: f64, s: f64, l: f64, cr: f64,
    banks: Vec<(f64, f64)>,
    cyl: Vec<(usize, f64)>,
    vin: (u32, f64, f64), vex: (u32, f64, f64),
    mats: [&'static str; 6],
    redline: f64,
    fly: (f64, f64),
}

const STEEL: [&str; 6] = ["alu_forged", "steel_forged_light", "steel_forged_heavy", "steel_forged_heavy",
    "steel_forged_light", "steel_forged_light"];
const MOTO: [&str; 6] = ["alu_forged", "steel_forged_light", "steel_forged_light", "steel_forged_heavy",
    "titanium", "steel_forged_light"];

fn cfg(e: E) -> EngineConfig {
    let map = json!({"rpm":[1000],"load":[1],"values":[[1.0]]});
    let part = |m: &str| json!({ "material": m });
    serde_json::from_value(json!({
        "id":"t","name":"t","bore_mm":e.b,"stroke_mm":e.s,"rod_length_mm":e.l,"compression_ratio":e.cr,
        "banks": e.banks.iter().map(|b| json!({"name":"A","angle_deg":b.0,"axis_offset_mm":b.1})).collect::<Vec<_>>(),
        "cylinders": e.cyl.iter().map(|c| json!({"bank":c.0,"crank_offset_deg":c.1})).collect::<Vec<_>>(),
        "valvetrain":{
          "intake":{"count":e.vin.0,"diameter_mm":e.vin.1,"lift_mm":e.vin.2,"open_deg":12,"close_deg":48},
          "exhaust":{"count":e.vex.0,"diameter_mm":e.vex.1,"lift_mm":e.vex.2,"open_deg":48,"close_deg":12}},
        "intake":{"layout":"individual_throttles","runner":[],"throttle_d_mm":40},
        "fueling":{"system":"port_injection","fuel":"sp98","lambda_map":map,"ignition_map":map},
        "exhaust":{"nodes":[],"pipes":[]},
        "materials":{"piston":part(e.mats[0]),"pin":part(e.mats[1]),"rod":part(e.mats[2]),
          "crankshaft":part(e.mats[3]),"intake_valve":part(e.mats[4]),"exhaust_valve":part(e.mats[5]),
          "flywheel_mass_kg":e.fly.0,"flywheel_diameter_mm":e.fly.1},
        "operating":{"idle_rpm":900,"redline_rpm":e.redline,"limiter_rpm":e.redline+200.0}
    })).unwrap()
}

fn auto_i4() -> E {
    E { b: 86.0, s: 86.0, l: 144.0, cr: 10.5, banks: vec![(0.0, 0.0)],
        cyl: vec![(0, 0.0), (0, 540.0), (0, 180.0), (0, 360.0)],
        vin: (2, 33.0, 10.0), vex: (2, 28.0, 9.0), mats: STEEL, redline: 6500.0, fly: (8.0, 280.0) }
}
fn moto_i4() -> E {
    E { b: 76.0, s: 55.0, l: 104.0, cr: 13.0, banks: vec![(0.0, 0.0)],
        cyl: vec![(0, 0.0), (0, 540.0), (0, 180.0), (0, 360.0)],
        vin: (2, 31.0, 9.5), vex: (2, 25.0, 8.5), mats: MOTO, redline: 13500.0, fly: (2.0, 200.0) }
}
fn v2_75() -> E {
    E { b: 108.0, s: 71.0, l: 130.0, cr: 13.5, banks: vec![(-37.5, 0.0), (37.5, 0.0)],
        cyl: vec![(0, 0.0), (1, 360.0)],
        vin: (2, 42.0, 11.5), vex: (2, 34.0, 10.0), mats: MOTO, redline: 9500.0, fly: (3.0, 240.0) }
}
fn simple(banks: Vec<(f64, f64)>, cyl: Vec<(usize, f64)>) -> EngineConfig {
    let mut e = auto_i4();
    e.banks = banks; e.cyl = cyl; cfg(e)
}
fn line(off: &[f64]) -> EngineConfig { simple(vec![(0.0, 0.0)], off.iter().map(|&o| (0, o)).collect()) }
fn vee(a: f64, cyl: &[(usize, f64)]) -> EngineConfig {
    simple(vec![(-a / 2.0, 0.0), (a / 2.0, 0.0)], cyl.to_vec())
}
fn i6() -> EngineConfig { line(&[360.0, 480.0, 240.0, 600.0, 120.0, 0.0]) }
fn v12() -> EngineConfig {
    // vilebrequin de V12 : 6 manetons en miroir (0,240,120,120,240,0), allumage tous les 60 deg
    vee(60.0, &[(0, 0.), (1, 360.), (0, 240.), (1, 600.), (0, 480.), (1, 120.), (0, 120.), (1, 480.),
        (0, 600.), (1, 240.), (0, 360.), (1, 0.)])
}

fn mass(d: &enginesim_core::mechanics::Description, p: &str) -> f64 {
    d.masses.iter().find(|m| m.part == p).unwrap().mass_g
}

#[test]
fn volume_exact_avec_desaxage() {
    for off in [0.0, 12.0, -12.0] {
        let k = Kinematics::from_dims(81.0, 90.0, 164.0, off, 11.0);
        let (mut lo, mut hi) = (f64::MAX, 0.0f64);
        for i in 0..36000 { let v = k.volume(i as f64 * 0.01); lo = lo.min(v); hi = hi.max(v); }
        assert!((hi / lo - 11.0).abs() < 1e-5, "{off} {}", hi / lo);
        assert!((k.volume(0.0) - lo).abs() < 1e-10 && (k.volume(360.0) - lo).abs() < 1e-10);
        assert!((hi - lo - k.swept_volume()).abs() < 1e-9);
        assert!((k.volume(k.bdc_theta_deg()) - hi).abs() < 1e-10);
        // derivees
        for th in [13.0, 95.0, 181.0, 300.0] {
            let h = 1e-3f64;
            let d = h.to_radians();
            let num = (k.volume(th + h) - k.volume(th - h)) / (2.0 * d);
            assert!((num - k.dvdtheta(th)).abs() < 1e-9);
            let num2 = (k.state(th + h).dx - k.state(th - h).dx) / (2.0 * d);
            assert!((num2 - k.state(th).ddx).abs() < 1e-6);
        }
    }
}

#[test]
fn materiaux() {
    assert_eq!(materials::MATERIALS.len(), 7);
    let j: serde_json::Value = serde_json::from_str(&materials::materials_json()).unwrap();
    assert_eq!(j.as_array().unwrap().len(), 7);
}

#[test]
fn masses_ordres_de_grandeur() {
    let piston = |b: f64| {
        let mut e = auto_i4(); e.b = b; e.s = b; e.l = 1.65 * b;
        describe(&cfg(e))
    };
    let d100 = piston(100.0); let d74 = piston(74.0); let d86 = piston(86.0);
    assert!((400.0..=520.0).contains(&mass(&d100, "piston")), "{}", mass(&d100, "piston"));
    assert!((160.0..=220.0).contains(&mass(&d74, "piston")), "{}", mass(&d74, "piston"));
    for d in [&d86, &d100] { assert!((80.0..=150.0).contains(&mass(d, "pin")), "{}", mass(d, "pin")); }
    let auto = describe(&cfg(auto_i4()));
    assert!((550.0..=650.0).contains(&mass(&auto, "rod")), "{}", mass(&auto, "rod"));
    let moto = describe(&cfg(moto_i4()));
    assert!((280.0..=360.0).contains(&mass(&moto, "rod")), "{}", mass(&moto, "rod"));
    assert!((40.0..=55.0).contains(&mass(&auto, "intake_valve")), "{}", mass(&auto, "intake_valve"));
}

#[test]
fn equilibrage() {
    let b = |c: &EngineConfig| describe(c).balance;
    let zero = |x: f64| x < 5.0;
    let i4 = b(&line(&[0.0, 540.0, 180.0, 360.0]));
    assert!(zero(i4.primary_force_n) && zero(i4.primary_couple_nm) && i4.secondary_force_n > 1000.0, "{i4:?}");
    for c in [i6(), v12()] {
        let x = b(&c);
        assert!(zero(x.primary_force_n) && zero(x.primary_couple_nm)
            && zero(x.secondary_force_n) && zero(x.secondary_couple_nm), "{x:?}");
    }
    let v2 = b(&vee(90.0, &[(0, 0.0), (1, 360.0)]));
    assert!(v2.primary_force_n > 1000.0 && v2.primary_force_residual_n < 0.01 * v2.primary_force_n, "{v2:?}");
    let v75 = b(&cfg(v2_75()));
    assert!(v75.primary_force_residual_n > 0.1 * v75.primary_force_n);
    let i3 = b(&line(&[0.0, 480.0, 240.0]));
    assert!(zero(i3.primary_force_n) && i3.primary_couple_nm > 100.0);
    let flat2 = b(&vee(180.0, &[(0, 0.0), (1, 540.0)]));
    assert!(zero(flat2.primary_force_n) && zero(flat2.secondary_force_n) && flat2.primary_couple_nm > 10.0, "{flat2:?}");
    let mono = b(&line(&[0.0]));
    assert!(mono.primary_force_residual_n > 0.4 * mono.primary_force_n);
}

#[test]
fn allumage_et_noms() {
    let d = describe(&line(&[0.0, 540.0, 180.0, 360.0]));
    assert!(d.firing.even && !d.firing.simultaneous);
    assert_eq!(d.firing.intervals_deg, vec![180.0; 4]);
    let d = describe(&line(&[0.0, 0.0]));
    assert!(d.firing.simultaneous && d.alerts.iter().any(|a| a.code == "simultaneous_firing"));
    let d = describe(&vee(90.0, &[(0, 0.0), (1, 360.0)]));
    assert_eq!(d.firing.intervals_deg, vec![450.0, 270.0]);
    assert!(d.architecture.starts_with("V2"), "{}", d.architecture);
    assert_eq!(d.dims.crankshaft.throw_count, 1);
    assert!(describe(&vee(180.0, &[(0, 0.0), (1, 540.0)])).architecture.starts_with("Boxer"));
    let d = describe(&v12());
    assert_eq!(d.dims.crankshaft.throw_count, 6);
    assert!(d.firing.even && !d.firing.simultaneous, "{:?}", d.firing);
}

#[test]
fn couples_coherents() {
    let c = cfg(auto_i4());
    let m = Mechanics::new(&c);
    // inertie : moyenne nulle et coherence avec -1/2 dJ/dtheta w2
    let mut mean = 0.0;
    for k in 0..720 {
        let th = k as f64;
        mean += m.torque_inertia(th, 500.0);
        let h = 0.01f64;
        let dj = (m.inertia_at(th + h) - m.inertia_at(th - h)) / (2.0 * h.to_radians());
        assert!((m.torque_inertia(th, 500.0) + 0.5 * dj * 250000.0).abs() < 0.05);
    }
    assert!((mean / 720.0).abs() < 1e-6);
    // gaz : pression constante = travail nul sur un tour ; detente apres PMH combustion = couple > 0
    let w: f64 = (0..720).map(|k| m.torque_gas(k as f64, &[10e5; 4])).sum();
    assert!(w.abs() < 1e-3);
    let th = m.description().cylinders[0].firing_deg + 30.0;
    assert!((m.theta_local(0, th) - 390.0).abs() < 1e-9);
    assert!(m.torque_gas_cyl(0, 390.0, 60e5) > 0.0);
    assert!(m.inertia() > 0.05 && m.inertia() < 0.5, "{}", m.inertia());
}

#[test]
fn frottements() {
    for (name, e, rpms) in [("auto", auto_i4(), [2000.0, 3000.0, 6500.0]),
                            ("moto", moto_i4(), [2000.0, 3000.0, 13500.0]),
                            ("v2", v2_75(), [2000.0, 3000.0, 9500.0])] {
        let m = Mechanics::new(&cfg(e));
        let lo = m.fmep(rpms[0], 3e5, 0.4) / 1e5;
        let mid = m.fmep(rpms[1], 4e5, 0.7) / 1e5;
        let hi = m.fmep(rpms[2], 7e5, 1.0) / 1e5;
        println!("{name}: FMEP {lo:.2} {mid:.2} {hi:.2}");
        assert!((0.75..=1.25).contains(&lo), "{name} {lo}");
        assert!((0.8..=1.35).contains(&mid), "{name} {mid}");
        assert!((1.9..=3.2).contains(&hi), "{name} {hi}");
    }
}

#[test]
fn alertes() {
    let mut e = auto_i4(); e.l = 100.0; e.vin = (2, 45.0, 14.0); e.redline = 10000.0;
    let d = describe(&cfg(e));
    let has = |c: &str| d.alerts.iter().any(|a| a.code == c);
    for c in ["rod_short", "valves_too_big", "piston_speed", "over_rev"] { assert!(has(c), "{c} {:?}", d.alerts); }
    for e in [auto_i4(), moto_i4(), v2_75()] {
        let d = describe(&cfg(e));
        assert!(d.alerts.iter().all(|a| a.level != "error"), "{:?}", d.alerts);
    }
}

#[test]
fn rapport() {
    for e in [auto_i4(), moto_i4(), v2_75()] {
        let d = describe(&cfg(e));
        println!("{}", serde_json::to_string(&d).unwrap());
    }
}
