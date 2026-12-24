//! Moteur 2 temps : balayage, bilans du carter et du cylindre, clapets, accord du pot, multicylindre, validation.
//! `cargo test --release --test twostroke -- --nocapture` affiche les valeurs.
use enginesim_core::config::{CylinderCfg, EngineConfig, ExNodeKind, ExSource, Induction};
use enginesim_core::cylinder::{CylControl, CylinderModel};
use enginesim_core::dyno::dyno_point;
use enginesim_core::engine::{check_config, Engine};
use enginesim_core::kinematics::Kinematics;
use enginesim_core::ports::{CylFlows, PortFlow};
use enginesim_core::reed::Reed;
use enginesim_core::twostroke::{exit_fraction, PortWindow};
use enginesim_core::{mechanics, presets};

const ID: &str = "i1-2t-125";
fn preset() -> EngineConfig { presets::by_id(ID).unwrap() }

/// Deux cylindres du preset, vilebrequin a 180 deg, un pot par cylindre.
fn twin() -> EngineConfig {
    let mut c = preset();
    c.id = "bi-2t".into();
    c.cylinders.push(CylinderCfg { bank: 0, crank_offset_deg: 180.0, dead: false });
    c.fueling.carburetor.as_mut().unwrap().count = 2;
    let (nodes, pipes) = (c.exhaust.nodes.clone(), c.exhaust.pipes.clone());
    for mut n in nodes { n.id += "2"; c.exhaust.nodes.push(n); }
    for mut p in pipes {
        p.id += "2";
        p.to += "2";
        p.from = match p.from { ExSource::Cylinder(_) => ExSource::Cylinder(1), ExSource::Node(n) => ExSource::Node(n + "2") };
        c.exhaust.pipes.push(p);
    }
    c
}

/// Section d'une fenetre a coins arrondis : l'ouverture complete vaut le rectangle moins quatre coins.
#[test]
fn port_window_area() {
    let p = PortWindow::new(0.038, 0.025, 1);
    let r = 0.3 * 0.025;
    let full = 0.038 * 0.025 - (4.0 - std::f64::consts::PI) * r * r;
    assert!((p.section(0.025, 1.0) / full - 1.0).abs() < 1e-6);
    let mut last = 0.0;
    for k in 1..=250 {
        let a = p.section(k as f64 * 1e-4, 1.0);
        assert!(a >= last && a - last < 0.0381 * 1e-4, "section non monotone a {k}");
        last = a;
    }
    assert_eq!(p.section(-0.001, 1.0), 0.0);
    assert!(p.section(0.02, 0.8) < full);
}

/// Balayage isotherme a volume constant : la loi de sortie doit tomber entre melange parfait et deplacement parfait,
/// dans la plage mesuree sur les boucles usuelles (0,70-0,80 a taux de balayage 1).
#[test]
fn scavenging_curve() {
    let at = |sr: f64| { let (mut x, n) = (0.0, 20_000); for _ in 0..n { x += (1.0 - exit_fraction(x)) * sr / n as f64; } x };
    println!("SR 0,5 : {:.3}   1,0 : {:.3}   1,5 : {:.3}   2,0 : {:.3}", at(0.5), at(1.0), at(1.5), at(2.0));
    assert!((0.70..0.80).contains(&at(1.0)));
    for sr in [0.3, 0.6, 1.0, 1.5, 2.5] {
        let mix = 1.0 - (-sr as f64).exp();
        assert!(at(sr) > mix && at(sr) <= f64::min(sr, 1.0), "SR {sr} : {} melange {mix}", at(sr));
    }
}

/// Premiere frequence propre : formule de la poutre encastree, relevee sur une oscillation libre ; ferme sans depression.
#[test]
fn reed_dynamics() {
    let mut r = Reed::new(6, 22.0, 38.0, 0.4, 9.0);
    println!("clapet : {:.0} Hz", r.frequency_hz());
    assert!((120.0..320.0).contains(&r.frequency_hz()));
    for _ in 0..4000 { r.step(1e-5, 1000.0); }
    let x = r.x;
    assert!(x > 1e-4 && x < 9e-3 && r.area() > 0.0);
    for _ in 0..4000 { r.step(1e-5, 20_000.0); }
    assert!((r.x - 9e-3).abs() < 1e-3, "butee {}", r.x);
    for _ in 0..8000 { r.step(1e-5, -2000.0); }
    assert_eq!(r.area(), 0.0);
}

/// Un tour complet lumieres d'echappement et clapets sans debit : la masse totale (cylindre + carter) et l'energie
/// ne varient que des echanges declares.
#[test]
fn closed_mass_balance() {
    let c = preset();
    let k = Kinematics::new(&c, 0);
    let mut cy = CylinderModel::new(&c, 0);
    cy.set_state(3e5, 700.0, k.volume(360.0), 0.0, 0.0);
    let total = |cy: &CylinderModel| { let (a, b) = (cy.species(), cy.two_stroke().unwrap().crankcase_species()); a.iter().sum::<f64>() + b.iter().sum::<f64>() };
    let m0 = total(&cy);
    let mc0 = cy.mass();
    let ctl = CylControl { ignition: false, fuel: false, ..Default::default() };
    let (dt, rpm) = (1.0 / 96_000.0, 6000.0);
    let (mut th, dth) = (360.0, 6.0 * rpm * dt);
    let mut moved: f64 = 0.0;
    for _ in 0..(1440.0 / dth) as usize {
        let t1 = (th + dth) % 720.0;
        let f = CylFlows { intake: PortFlow::default(), exhaust: PortFlow::default() };
        cy.step(dt, th, t1, rpm, k.volume(th), k.volume(t1), &f, &ctl);
        th = t1;
        moved = moved.max((cy.mass() / mc0 - 1.0).abs());
        assert!((total(&cy) / m0 - 1.0).abs() < 1e-9, "masse {}", total(&cy) / m0);
        assert!(cy.p().is_finite() && cy.p() > 1e4);
    }
    assert!(moved > 0.05, "les transferts n'ont rien deplace");
}

/// Vidange a 10000 tr/min : le cylindre reste au-dessus du carter a l'ouverture des transferts (reflux bref dans les
/// conduits), mais passe sous lui dans les 15 deg qui suivent.
#[test]
fn blowdown_before_transfer() {
    let c = preset();
    let p = dyno_point(&c, 10_000.0, 1.0, 1).unwrap();
    let to = 180.0 - 0.5 * c.two_stroke.as_ref().unwrap().transfer_duration_deg;
    let at = |v: &[f32], a: f64| { let n = v.len() as f64; v[((a / 720.0 * n) as usize).min(v.len() - 1)] as f64 };
    let cyl = &p.cylinders[0].p_trace;
    let cc = &p.probes.iter().find(|x| x.id == "cc:0").unwrap().trace;
    println!("ouverture transferts ({to:.0} deg) : cylindre {:.2} bar, carter {:.2} bar", at(cyl, to), at(cc, to));
    assert!(at(cyl, to) < at(cc, to) + 1.5);
    assert!(at(cyl, to + 15.0) < at(cc, to + 15.0) + 0.1);
}

/// Pression maximale du banc : regimes et puissances, puis pot raccourci : la plage doit monter en regime.
#[test]
fn pipe_length_moves_power_band() {
    let power = |c: &EngineConfig, r: f64| dyno_point(c, r, 1.0, 1).unwrap().power_kw;
    let c = preset();
    let scale = |k: f64| { let mut s = c.clone(); for g in &mut s.exhaust.pipes[0].segments[..4] { g.length_mm *= k; } s };
    let rpms = [7000.0, 8000.0, 9000.0, 10_000.0, 11_000.0, 12_000.0, 13_000.0];
    let mut centre = vec![];
    for (name, c) in [("allonge", scale(1.18)), ("origine", c.clone()), ("raccourci", scale(0.82))] {
        let p: Vec<f64> = rpms.iter().map(|&r| power(&c, r)).collect();
        // barycentre de la part de puissance au-dessus de 60 % du maximum
        let m = p.iter().cloned().fold(0.0, f64::max);
        let w: Vec<f64> = p.iter().map(|x| (x - 0.6 * m).max(0.0)).collect();
        let g = rpms.iter().zip(&w).map(|(r, w)| r * w).sum::<f64>() / w.iter().sum::<f64>();
        println!("{name:10} {} kW   centre {g:.0} tr/min", p.iter().map(|x| format!("{x:5.1}")).collect::<Vec<_>>().join(" "));
        centre.push(g);
    }
    assert!(centre[0] + 300.0 < centre[1] && centre[1] + 300.0 < centre[2], "{centre:?}");
}

/// Le pot accorde remplit mieux que le meme echappement sans cones.
#[test]
fn tuned_pipe_beats_plain_pipe() {
    let c = preset();
    let mut plain = c.clone();
    for s in &mut plain.exhaust.pipes[0].segments { s.d_in_mm = 38.0; s.d_out_mm = 38.0; }
    let (a, b) = (dyno_point(&c, 9500.0, 1.0, 1).unwrap(), dyno_point(&plain, 9500.0, 1.0, 1).unwrap());
    println!("9500 tr/min : pot {:.1} Nm (piege {:.2}), tube {:.1} Nm (piege {:.2})", a.torque_nm, a.two_stroke.unwrap().charging_eff, b.torque_nm, b.two_stroke.unwrap().charging_eff);
    assert!(a.torque_nm > 1.25 * b.torque_nm);
}

#[test]
fn preset_matches_reference() {
    let c = preset();
    let r = c.reference.clone().unwrap();
    let mut best = ((0.0, 0.0), (0.0, 0.0));
    for k in 0..15 {
        let rpm = 8000.0 + 250.0 * k as f64;
        let p = dyno_point(&c, rpm, 1.0, 1).unwrap();
        assert!(p.mass_error.abs() < 0.02, "{rpm} bilan {}", p.mass_error);
        if p.torque_nm > best.0 .0 { best.0 = (p.torque_nm, rpm); }
        if p.power_kw > best.1 .0 { best.1 = (p.power_kw, rpm); }
    }
    println!("{best:?}");
    let near = |a: f64, b: f64| assert!((a / b - 1.0).abs() < 0.10, "{a} pour {b}");
    near(best.0 .0, r.torque_nm); near(best.0 .1, r.torque_rpm);
    near(best.1 .0, r.power_kw); near(best.1 .1, r.power_rpm);
}

/// Demarrage, ralenti irregulier sans caler, rupteur, retour ; rates « 4 temps » a faible charge par les residuels.
#[test]
fn live_cycle() {
    let c = preset();
    let mut e = Engine::new(&c, 48_000.0, 0.02).unwrap();
    e.ctl.starter = true;
    let mut n = 0;
    while e.rpm_mean() < 1000.0 || n < 24_000 { e.step(); n += 1; assert!(n < 4 * 48_000, "ne demarre pas"); }
    e.ctl.starter = false;
    for _ in 0..6 * 48_000 { e.step(); }
    let (mut a, mut lo, mut hi, mut cycles, mut weak, mut seen) = (0.0, f64::MAX, 0.0f64, 0, 0, 0);
    for _ in 0..5 * 48_000 {
        e.step();
        let r = e.rpm_mean();
        a += r / (5.0 * 48_000.0); lo = lo.min(r); hi = hi.max(r);
        let t = e.telemetry();
        if t.cycles != seen { seen = t.cycles; cycles += 1; if t.combustion_eff < 0.4 { weak += 1; } }
    }
    println!("ralenti {a:.0} ({lo:.0} a {hi:.0}), cycles rates ou partiels {weak}/{cycles}");
    assert!((a / c.operating.idle_rpm - 1.0).abs() < 0.25 && lo > 700.0);
    assert!(weak > 0 && weak < cycles * 3 / 4);
    e.ctl.throttle = 1.0;
    let mut cut = false;
    for _ in 0..2 * 48_000 { e.step(); cut |= e.limiter_active(); }
    assert!(cut, "n'atteint pas le rupteur");
    e.ctl.throttle = 0.0;
    for _ in 0..12 * 48_000 { e.step(); assert!(e.rpm_mean() > 400.0, "cale au retour"); }
    assert!(e.healthy() && e.rpm_mean() < 2500.0, "retour {}", e.rpm_mean());
}

/// Bicylindre fictif : carters separes, allumages tous les 180 deg, deux fois le couple du mono.
#[test]
fn twin_cylinder() {
    let c = twin();
    check_config(&c).unwrap();
    let d = mechanics::describe(&c);
    println!("{} : ordre {:?} intervalles {:?}", d.architecture, d.firing.order, d.firing.intervals_deg);
    assert!(d.firing.intervals_deg.iter().all(|x| (x - 180.0).abs() < 1e-6) && d.firing.intervals_deg.len() == 4);
    let (one, two) = (dyno_point(&preset(), 9000.0, 1.0, 1).unwrap(), dyno_point(&c, 9000.0, 1.0, 1).unwrap());
    println!("mono {:.1} Nm, bi {:.1} Nm", one.torque_nm, two.torque_nm);
    assert!((two.torque_nm / one.torque_nm - 2.0).abs() < 0.25);
    assert!(two.probes.iter().any(|p| p.id == "cc:1"));
}

#[test]
fn other_inductions_run() {
    for i in [Induction::PistonPort { duration_deg: 150.0, width_mm: 34.0 }, Induction::RotaryValve { open_deg: 130.0, close_deg: 65.0, area_mm2: 650.0 }] {
        let mut c = preset();
        c.two_stroke.as_mut().unwrap().induction = i.clone();
        check_config(&c).unwrap();
        let p = dyno_point(&c, 8500.0, 1.0, 1).unwrap();
        println!("{i:?} : {:.1} Nm, taux d'admission {:.2}", p.torque_nm, p.two_stroke.unwrap().delivery_ratio);
        assert!(p.torque_nm > 5.0);
    }
}

/// Configurations absurdes : message, jamais de panique.
#[test]
fn invalid_configurations_are_refused() {
    type Edit = fn(&mut EngineConfig);
    let bad: [(&str, Edit); 9] = [
        ("sans bloc", |c| c.two_stroke = None),
        ("transferts avant echappement", |c| c.two_stroke.as_mut().unwrap().exhaust_duration_deg = 120.0),
        ("carter", |c| c.two_stroke.as_mut().unwrap().crankcase_compression = 1.0),
        ("NaN", |c| c.two_stroke.as_mut().unwrap().exhaust_port_width_mm = f64::NAN),
        ("lames", |c| c.two_stroke.as_mut().unwrap().induction = Induction::Reed { petals: 0, width_mm: 20.0, length_mm: 38.0, thickness_mm: 0.4, max_lift_mm: 9.0 }),
        ("valve", |c| c.two_stroke.as_mut().unwrap().power_valve = vec![[8000.0, 0.8], [6000.0, 1.0]]),
        ("injection", |c| c.fueling.system = enginesim_core::config::FuelSystem::PortInjection),
        ("huile", |c| c.two_stroke.as_mut().unwrap().oil_ratio = -1.0),
        ("jupe", |c| c.two_stroke.as_mut().unwrap().induction = Induction::PistonPort { duration_deg: 400.0, width_mm: 30.0 }),
    ];
    for (name, edit) in bad {
        let mut c = preset();
        edit(&mut c);
        let r = Engine::new(&c, 48_000.0, 0.02);
        assert!(r.is_err(), "{name} accepte");
        println!("{name} : {}", r.err().unwrap());
        let _ = mechanics::describe(&c);
    }
    // extremes admis : le calcul doit rester sain
    let mut c = preset();
    let t = c.two_stroke.as_mut().unwrap();
    t.exhaust_duration_deg = 225.0; t.transfer_duration_deg = 60.0; t.crankcase_compression = 2.4; t.transfer_length_mm = 5.0; t.power_valve.clear();
    let mut e = Engine::new(&c, 48_000.0, 0.02).unwrap();
    e.ctl.imposed_rpm = Some(14_000.0); e.ctl.throttle = 1.0;
    for _ in 0..48_000 { e.step(); }
    assert!(e.healthy());
    assert!(c.exhaust.nodes.iter().any(|n| matches!(n.kind, ExNodeKind::Outlet)));
}
