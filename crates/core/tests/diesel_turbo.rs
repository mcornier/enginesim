//! Diesel a rampe commune et suralimentation : performances, commande par la quantite, transitoires, robustesse.
use enginesim_core::acoustics::LiveSim;
use enginesim_core::config::{EngineConfig, Turbo};
use enginesim_core::dyno::dyno_point;
use enginesim_core::engine::Engine;
use enginesim_core::presets;

fn k9k() -> EngineConfig { presets::by_id("i4-k9k").unwrap() }

#[test]
fn k9k_conforme_au_constructeur() {
    let c = k9k();
    let r = c.reference.clone().unwrap();
    let a = dyno_point(&c, r.torque_rpm, 1.0, 0).unwrap();
    let b = dyno_point(&c, r.power_rpm, 1.0, 0).unwrap();
    let m = dyno_point(&c, 2500.0, 1.0, 0).unwrap();
    assert!((a.torque_nm / r.torque_nm - 1.0).abs() < 0.10, "{}", a.torque_nm);
    assert!((b.power_kw / r.power_kw - 1.0).abs() < 0.10, "{}", b.power_kw);
    assert!(m.torque_nm > 0.9 * a.torque_nm, "plateau : {}", m.torque_nm);
    for p in [&a, &m, &b] {
        assert!((130.0..170.0).contains(&p.pmax_bar), "{} : {}", p.rpm, p.pmax_bar);
        assert!((1.2..1.5).contains(&p.lambda), "{} : {}", p.rpm, p.lambda);
        assert!(p.egt_k < 1110.0, "{} : {}", p.rpm, p.egt_k);
        assert!(p.boost_bar.unwrap() > 1.0 && p.injected_mg.unwrap() > 30.0 && p.rail_bar.unwrap() > 1000.0);
        assert!(p.turbine_in_bar.unwrap() > p.turbine_out_bar.unwrap());
    }
}

/// Demarrage, ralenti tenu par la quantite, reponse a la pedale (l'arbre met du temps), regime maxi, retour.
#[test]
fn demarrage_ralenti_montee_retour() {
    let c = k9k();
    let fs = 48_000.0;
    let mut s = LiveSim::new(&c, fs, 0.030).unwrap();
    let mut started = None;
    let (mut lo, mut hi) = (f64::INFINITY, 0.0f64);
    let (mut fast, mut boosted, mut top) = (0.0, 0.0, 0.0f64);
    for k in 0..(14.0 * fs) as usize {
        let t = k as f64 / fs;
        let e = &mut s.engine;
        if started.is_none() && t > 0.2 && e.rpm_mean() > 0.75 * c.operating.idle_rpm { started = Some(t); }
        e.ctl.starter = started.is_none();
        e.ctl.throttle = if (5.0..7.0).contains(&t) { 1.0 } else { 0.0 };
        s.sample();
        let e = &s.engine;
        assert!(e.healthy());
        if (3.0..5.0).contains(&t) || t > 12.0 { lo = lo.min(e.rpm_mean()); hi = hi.max(e.rpm_mean()); }
        if t > 5.0 && fast == 0.0 && e.injected_mg() > 12.0 { fast = t - 5.0; }
        if t > 5.0 && boosted == 0.0 && e.net.boost_pa().unwrap() > c.operating.ambient_pa + 0.4e5 { boosted = t - 5.0; }
        top = top.max(e.rpm_mean());
    }
    println!("demarre en {started:?} s, ralenti {lo:.0}-{hi:.0}, quantite apres {fast:.2} s, 0,4 bar apres {boosted:.2} s, regime maxi {top:.0}");
    assert!(started.unwrap() < 2.0);
    assert!(lo > 0.93 * c.operating.idle_rpm && hi < 1.07 * c.operating.idle_rpm, "{lo} {hi}");
    assert!(boosted > fast + 0.2, "{fast} {boosted}");
    assert!(top < 1.04 * c.operating.limiter_rpm && top > 0.95 * c.operating.limiter_rpm, "{top}");
    assert_eq!(s.faults, 0);
}

/// La quantite suit la limite de fumee : sans suralimentation, le meme injecteur debite moins.
#[test]
fn limite_de_fumee() {
    let c = k9k();
    let mut na = c.clone();
    na.turbo = None;
    na.fueling.diesel.as_mut().unwrap().egr_map = None;
    let (a, b) = (dyno_point(&c, 2000.0, 1.0, 0).unwrap(), dyno_point(&na, 2000.0, 1.0, 0).unwrap());
    assert!(b.injected_mg.unwrap() < 0.7 * a.injected_mg.unwrap());
    assert!(b.smoke_limited == Some(true) && b.lambda > 1.1 && b.boost_bar.is_none());
    assert!(b.torque_nm < 0.65 * a.torque_nm && b.torque_nm > 0.25 * a.torque_nm, "{}", b.torque_nm);
}

fn petrol_turbo() -> EngineConfig {
    let mut c = presets::by_id("i4").unwrap();
    c.compression_ratio = 9.0;
    let node = "c"; // jonction finale du 4-2-1
    let t: Turbo = serde_json::from_value(serde_json::json!({
        "compressor_wheel_mm": 44, "turbine_wheel_mm": 40, "turbine_area_mm2": 230, "turbine_area_max_mm2": 0, "wastegate_d_mm": 26,
        "compressor_efficiency": 0.74, "turbine_efficiency": 0.68, "inertia_kgm2": 1.4e-5, "max_speed_rpm": 220000,
        "boost_target": [[1500, 0.2], [2500, 0.6], [6000, 0.6]], "intercooler_efficiency": 0.7, "intercooler_volume_l": 6, "intercooler_drop_pa": 8000,
        "turbine_node": node })).unwrap();
    c.turbo = Some(t);
    c
}

/// Le turbo est generique : essence a wastegate, papillon ferme, sans divergence.
#[test]
fn turbo_essence_a_wastegate() {
    let na = { let mut c = petrol_turbo(); c.turbo = None; c };
    let c = petrol_turbo();
    let (a, b) = (dyno_point(&na, 4000.0, 1.0, 0).unwrap(), dyno_point(&c, 4000.0, 1.0, 0).unwrap());
    println!("essence 4000 tr/min : {:.0} Nm atmo, {:.0} Nm a {:.2} bar, arbre {:.0} tr/min, wastegate {:.2}", a.torque_nm, b.torque_nm, b.boost_bar.unwrap(), b.turbo_rpm.unwrap(), b.turbine_opening.unwrap());
    assert!((b.boost_bar.unwrap() - 0.6).abs() < 0.12, "{:?}", b.boost_bar);
    assert!(b.torque_nm > 1.25 * a.torque_nm && b.torque_nm < 1.9 * a.torque_nm);
    let p = dyno_point(&c, 3000.0, 0.15, 0).unwrap();
    assert!(p.boost_bar.unwrap() < 0.1);
    let mut e = Engine::new(&c, 48_000.0, 0.030).unwrap();
    e.ctl.imposed_rpm = Some(5000.0);
    for k in 0..96_000 { e.ctl.throttle = if (k / 24_000) % 2 == 0 { 1.0 } else { 0.0 }; e.step(); }
    assert!(e.healthy());
}

/// L'arbre : la puissance de turbine equilibre celle du compresseur et des paliers en regime etabli ; les masses se ferment.
#[test]
fn bilans_du_turbo() {
    let c = k9k();
    let mut e = Engine::new(&c, 48_000.0, 0.030).unwrap();
    e.ctl.ecu = false;
    e.ctl.throttle = 1.0;
    e.ctl.imposed_rpm = Some(2500.0);
    e.set_rpm(2500.0);
    e.prepare_bench();
    for _ in 0..4 * 48_000 { e.step(); }
    let (mut w, mut m, n) = ([0.0; 2], [0.0; 3], 48_000);
    let w0 = e.net.turbo().unwrap().omega();
    for _ in 0..n {
        e.step();
        let s = e.net.turbo().unwrap().state;
        w[0] += s.w_turb / n as f64; w[1] += s.w_comp / n as f64;
        m[0] += s.m_comp / n as f64; m[1] += (s.m_turb + s.m_gate) / n as f64;
    }
    m[2] = e.injected_mg() * 1e-6 * 4.0 * 2500.0 / 120.0;
    let w1 = e.net.turbo().unwrap().omega();
    println!("turbine {:.0} W, compresseur {:.0} W, air {:.4}, gaz {:.4}, gazole {:.4} kg/s, arbre {:.0} -> {:.0} rad/s", w[0], w[1], m[0], m[1], m[2], w0, w1);
    assert!((w1 / w0 - 1.0).abs() < 0.02);
    assert!(w[0] > w[1] && w[0] < 1.12 * w[1], "{w:?}");
    assert!(((m[0] + m[2]) / m[1] - 1.0).abs() < 0.02, "{m:?}");
}

#[test]
fn configurations_invalides_refusees_en_francais() {
    let bad: Vec<(&str, Box<dyn Fn(&mut EngineConfig)>)> = vec![
        ("diesel absent", Box::new(|c| c.fueling.diesel = None)),
        ("carburant", Box::new(|c| c.fueling.fuel = "sp95".into())),
        ("taux", Box::new(|c| c.compression_ratio = 9.0)),
        ("noeud", Box::new(|c| c.turbo.as_mut().unwrap().turbine_node = "rien".into())),
        ("sortie", Box::new(|c| c.turbo.as_mut().unwrap().turbine_node = "o".into())),
        ("inertie", Box::new(|c| c.turbo.as_mut().unwrap().inertia_kgm2 = 0.0)),
        ("nan", Box::new(|c| c.turbo.as_mut().unwrap().turbine_area_mm2 = f64::NAN)),
        ("cible vide", Box::new(|c| c.turbo.as_mut().unwrap().boost_target.clear())),
        ("trous", Box::new(|c| c.fueling.diesel.as_mut().unwrap().nozzle_holes = 0)),
        ("egr sans turbo", Box::new(|c| c.turbo = None)),
    ];
    for (n, f) in bad {
        let mut c = k9k();
        f(&mut c);
        let e = Engine::new(&c, 48_000.0, 0.030).err().unwrap_or_else(|| panic!("{n} accepte"));
        println!("{n} : {e}");
    }
}

/// Reglages extremes mais admis : jamais de panique ni de valeur non finie.
#[test]
fn reglages_extremes_sans_divergence() {
    let k: Vec<Box<dyn Fn(&mut EngineConfig)>> = vec![
        Box::new(|c| { let t = c.turbo.as_mut().unwrap(); t.turbine_area_mm2 = 10.0; t.turbine_area_max_mm2 = 0.0; }),
        Box::new(|c| { let t = c.turbo.as_mut().unwrap(); t.inertia_kgm2 = 1e-7; t.compressor_wheel_mm = 20.0; }),
        Box::new(|c| { let t = c.turbo.as_mut().unwrap(); t.compressor_wheel_mm = 60.0; t.boost_target = vec![[1000.0, 4.0]]; }),
        Box::new(|c| { let t = c.turbo.as_mut().unwrap(); t.wastegate_d_mm = 40.0; t.intercooler_efficiency = 0.0; t.intercooler_volume_l = 0.0; }),
        Box::new(|c| { let d = c.fueling.diesel.as_mut().unwrap(); d.full_load_mg = vec![[1000.0, 400.0]]; d.nozzle_hole_mm = 0.4; d.smoke_lambda = 0.8; }),
        Box::new(|c| { let d = c.fueling.diesel.as_mut().unwrap(); d.pilot_mg = 0.0; d.nozzle_hole_mm = 0.05; }),
        Box::new(|c| { c.intake.airbox_l = 0.0; c.operating.ambient_pa = 60_000.0; c.operating.ambient_k = 230.0; }),
    ];
    for (i, f) in k.iter().enumerate() {
        let mut c = k9k();
        f(&mut c);
        for rpm in [900.0, 4800.0] {
            let mut e = Engine::new(&c, 48_000.0, 0.030).unwrap_or_else(|x| panic!("{i} : {x}"));
            e.ctl.imposed_rpm = Some(rpm);
            for n in 0..72_000 { e.ctl.throttle = if (n / 18_000) % 2 == 0 { 1.0 } else { 0.0 }; e.step(); }
            let s = e.net.turbo().unwrap().state;
            println!("cas {i} a {rpm} : Pmax {:.0} bar, sural. {:.2} bar, arbre {:.0}", e.telemetry().pmax_bar, (e.net.boost_pa().unwrap() - c.operating.ambient_pa) * 1e-5, s.rpm);
            assert!(e.healthy() && s.rpm.is_finite() && s.p2.is_finite(), "cas {i}");
        }
    }
}

/// Bruit de combustion : le claquement vient de dp/dt ; il domine l'echappement au ralenti, l'arbre du turbo reste discret.
#[test]
fn niveaux_sonores_du_diesel() {
    let db = |p2: f64| 10.0 * (p2 / 4e-10).max(1e-6).log10();
    let run = |id: &str, rpm: f64, thr: f64| {
        let c = presets::by_id(id).unwrap();
        let mut s = LiveSim::new(&c, 48_000.0, 0.025).unwrap();
        s.engine.ctl.throttle = thr;
        if rpm > 1000.0 { s.engine.ctl.imposed_rpm = Some(rpm); }
        let mut sums = [0.0f64; 4];
        let (mut peak, mut lp) = (0.0f64, 0.0);
        for k in 0..6 * 48_000 {
            if rpm <= 1000.0 { s.engine.ctl.starter = s.engine.rpm_mean() < 0.7 * rpm && k < 96_000; }
            s.sample();
            if k < 4 * 48_000 { continue; }
            let r = s.sound.last;
            lp += (r.mechanical - lp) * 0.123; // passe-haut ~1 kHz
            for (a, x) in sums.iter_mut().zip([r.exhaust, r.intake, r.mechanical, r.mechanical - lp]) { *a += x * x / 96_000.0; }
            peak = peak.max(r.mechanical.abs());
        }
        let w = s.engine.net.turbo().map_or(0.0, |t| t.state.rpm);
        let l = [db(sums[0]), db(sums[1]), db(sums[2]), db(sums[3])];
        println!("{id} {rpm:.0} tr/min gaz {thr} : echappement {:.1} dB, admission {:.1}, moteur {:.1} (> 1 kHz : {:.1}), facteur de crete {:.1}, arbre {w:.0} tr/min", l[0], l[1], l[2], l[3], peak / sums[2].sqrt());
        l
    };
    for (n, t) in [(1500.0, 0.0), (2000.0, 1.0), (4000.0, 1.0)] { run("i4-k9k", n, t); }
    let (d, p) = (run("i4-k9k", 800.0, 0.0), run("boxer-4", 800.0, 0.0));
    run("boxer-4", 4000.0, 1.0);
    assert!(d[3] > p[3] + 4.0, "claquement : {} contre {}", d[3], p[3]);
}
