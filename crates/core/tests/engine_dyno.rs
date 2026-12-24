//! Moteur complet : bancs, bilans, robustesse. Aucune comparaison aux performances de reference.
use enginesim_core::{acoustics::LiveSim, dyno, engine::{check_config, Engine}, presets};

fn cfg(id: &str) -> enginesim_core::config::EngineConfig { presets::by_id(id).unwrap() }

#[test]
fn banc_bilans_et_couple() {
    for id in ["i1", "v2-75", "i4", "v8-90-cp"] {
        let c = cfg(id);
        let p = dyno::dyno_point(&c, 0.6 * c.operating.redline_rpm, 1.0, 0).unwrap();
        assert!(p.converged, "{id} non converge");
        assert!((p.imep_bar - p.fmep_bar - p.bmep_bar).abs() < 0.02 * p.bmep_bar.abs(), "{id} PMI-PMF {} {} {}", p.imep_bar, p.fmep_bar, p.bmep_bar);
        // couple moyen = travail par cycle / 4 pi
        let w = p.bmep_bar * 1e5 * c.displacement_m3() / (4.0 * std::f64::consts::PI);
        assert!((w - p.torque_nm).abs() < 0.01 * w.abs(), "{id} couple {w} {}", p.torque_nm);
        assert!((0.8..1.1).contains(&p.lambda) && (0.4..1.3).contains(&p.ve), "{id} lambda {} remplissage {}", p.lambda, p.ve);
    }
}

#[test]
fn regime_impose_tenu_puis_libre() {
    let mut e = Engine::new(&cfg("i4"), 48_000.0, 0.036).unwrap();
    e.ctl.throttle = 1.0;
    e.ctl.imposed_rpm = Some(5000.0);
    for _ in 0..48_000 { e.step(); }
    assert!((e.rpm() - 5000.0).abs() < 1.0);
    e.ctl.imposed_rpm = None;
    e.step();
    assert!((e.rpm() - 5000.0).abs() < 60.0, "le passage en libre doit garder le regime : {}", e.rpm());
}

#[test]
fn rupteur() {
    let c = cfg("i4");
    let mut e = Engine::new(&c, 48_000.0, 0.036).unwrap();
    e.ctl.throttle = 1.0;
    e.ctl.imposed_rpm = Some(0.8 * c.operating.limiter_rpm);
    for _ in 0..24_000 { e.step(); }
    e.ctl.imposed_rpm = None;
    let (mut top, mut cut) = (0.0f64, false);
    for _ in 0..96_000 { e.step(); top = top.max(e.rpm()); cut |= e.limiter_active(); }
    assert!(cut && top < 1.05 * c.operating.limiter_rpm, "{top}");
}

#[test]
fn tous_les_presets_sans_defaut() {
    for (_, c) in presets::all() {
        let mut s = LiveSim::new(&c, 48_000.0, 0.036).unwrap();
        s.engine.ctl.throttle = 1.0;
        s.engine.ctl.imposed_rpm = Some(0.9 * c.operating.redline_rpm);
        for _ in 0..12_000 { let (l, r) = s.sample(); assert!(l.is_finite() && r.is_finite() && l.abs() <= 1.0 && r.abs() <= 1.0, "{}", c.id); }
        assert_eq!(s.faults, 0, "{}", c.id);
    }
}

#[test]
fn son_suit_le_regime() {
    // l'ordre d'allumage doit rester un ordre moteur : meme rang, frequence proportionnelle au regime
    let c = cfg("i4");
    for rpm in [4000.0, 6000.0] {
        let p = dyno::dyno_point(&c, rpm, 1.0, 0).unwrap();
        let k = (0..p.orders.len()).max_by(|&a, &b| p.orders[a].total_cmp(&p.orders[b])).unwrap();
        assert_eq!((k + 1) as f64 * 0.5, 2.0, "ordre dominant a {rpm}");
    }
}

#[test]
fn configurations_refusees() {
    let mut c = cfg("i4");
    c.cylinders.clear();
    assert!(check_config(&c).is_err());
    let mut c = cfg("i4");
    c.bore_mm = f64::NAN;
    assert!(check_config(&c).is_err() && Engine::new(&c, 48_000.0, 0.02).is_err());
}
