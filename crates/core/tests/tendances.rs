//! Effets QUALITATIFS des reglages : le sens de variation doit etre celui d'un moteur reel.
//! Les comparaisons portent sur des moyennes de plages de regime (pas de valeur de reference).
use enginesim_core::{config::*, dyno::{dyno_point, DynoPoint}, engine::Engine, mechanics::Mechanics, presets};

const LOW: [f64; 5] = [3500.0, 4000.0, 4500.0, 5000.0, 6000.0];
const MID: [f64; 4] = [6000.0, 6500.0, 7000.0, 7500.0];
const HIGH: [f64; 3] = [12000.0, 12500.0, 13000.0];

fn base() -> EngineConfig { presets::by_id("i4").unwrap() }
fn points(c: &EngineConfig, rpms: &[f64]) -> Vec<DynoPoint> {
    std::thread::scope(|s| {
        let h: Vec<_> = rpms.iter().map(|&r| s.spawn(move || dyno_point(c, r, 1.0, 1).unwrap())).collect();
        h.into_iter().map(|x| x.join().unwrap()).collect()
    })
}
fn torque(c: &EngineConfig, rpms: &[f64]) -> f64 { points(c, rpms).iter().map(|p| p.torque_nm).sum::<f64>() / rpms.len() as f64 }
fn with(f: impl Fn(&mut EngineConfig)) -> EngineConfig { let mut c = base(); f(&mut c); c }
fn primaries(c: &mut EngineConfig, k: f64) {
    for p in &mut c.exhaust.pipes { if matches!(p.from, ExSource::Cylinder(_)) { for s in &mut p.segments { s.length_mm *= k; } } }
}

#[test]
fn primaires_longs_accordent_plus_bas() {
    let (long, short) = (with(|c| primaries(c, 1.4)), with(|c| primaries(c, 0.7)));
    let (ml, ms, hl, hs) = (torque(&long, &MID), torque(&short, &MID), torque(&long, &HIGH), torque(&short, &HIGH));
    println!("primaires longs/courts : milieu {ml:.1}/{ms:.1}, haut {hl:.1}/{hs:.1}");
    assert!(ml > 1.01 * ms && hs > 1.01 * hl);
}

#[test]
fn admission_longue_accorde_plus_bas() {
    let run = |k: f64| with(|c| for s in &mut c.intake.runner { s.length_mm *= k; });
    let (long, short) = (run(1.35), run(0.75));
    let (ml, ms, hl, hs) = (torque(&long, &MID), torque(&short, &MID), torque(&long, &HIGH), torque(&short, &HIGH));
    println!("admission longue/courte : milieu {ml:.1}/{ms:.1}, haut {hl:.1}/{hs:.1}");
    assert!(ml > 1.03 * ms && hs > 1.03 * hl);
}

#[test]
fn cames_longues_deplacent_le_couple_vers_le_haut() {
    let long = with(|c| { c.valvetrain.intake.open_deg += 12.0; c.valvetrain.intake.close_deg += 14.0; c.valvetrain.exhaust.close_deg += 12.0; });
    let b = base();
    let (l0, l1, h0, h1) = (torque(&b, &LOW), torque(&long, &LOW), torque(&b, &HIGH), torque(&long, &HIGH));
    println!("cames longues : bas {l0:.1} -> {l1:.1}, haut {h0:.1} -> {h1:.1}");
    assert!(l1 < 0.97 * l0 && h1 > 1.005 * h0);
}

#[test]
fn rapport_volumetrique_eleve_donne_du_couple() {
    let r = [6000.0, 8000.0, 10000.0];
    let (lo, hi) = (torque(&with(|c| c.compression_ratio = 9.5), &r), torque(&base(), &r));
    println!("RV 9,5 -> 12,5 : {lo:.1} -> {hi:.1}");
    assert!(hi > 1.02 * lo && hi < 1.15 * lo);
}

#[test]
fn masse_alternative_lourde_frotte_et_monte_moins_vite() {
    let heavy = with(|c| { c.materials.piston.mass_g = Some(450.0); c.materials.pin.mass_g = Some(120.0); c.materials.rod.material = "steel_forged_heavy".into(); c.materials.rod.mass_g = Some(700.0); });
    let b = base();
    let f = |c: &EngineConfig| Mechanics::new(c).fmep(12_000.0, 7e5, 1.0);
    assert!(f(&heavy) > 1.02 * f(&b), "{} {}", f(&heavy), f(&b));
    let rise = |c: &EngineConfig| {
        let mut e = Engine::new(c, 48_000.0, 0.030).unwrap();
        e.ctl.throttle = 1.0;
        e.ctl.imposed_rpm = Some(4000.0);
        for _ in 0..24_000 { e.step(); }
        e.ctl.imposed_rpm = None;
        let mut n = 0;
        while e.rpm() < 11_000.0 && n < 96_000 { e.step(); n += 1; }
        n as f64 / 48_000.0
    };
    let (t0, t1) = (rise(&b), rise(&heavy));
    println!("montee 4000-11000 tr/min : {t0:.3} s -> {t1:.3} s");
    assert!(t1 > 1.05 * t0 && t1 < 1.9);
}

/// Le bruit est compare a 5000-8000 tr/min, ou les pulsations dominent. Au-dela, la sortie reduite a 36 % de sa
/// section souffle : le bruit de jet (~U^6 a U^8) depasse les pulsations attenuees et le niveau total REMONTE
/// (i4, 11000 tr/min : 94 -> 110 dB ; sans le terme de jet : 93 -> 77 dB). Ce n'est pas une erreur de calcul.
#[test]
fn silencieux_restrictif_etouffe_puissance_et_bruit() {
    let tight = with(|c| {
        let out: Vec<String> = c.exhaust.nodes.iter().filter(|n| n.kind == ExNodeKind::Outlet).map(|n| n.id.clone()).collect();
        for p in &mut c.exhaust.pipes { if out.contains(&p.to) { for s in &mut p.segments { s.d_in_mm *= 0.6; s.d_out_mm *= 0.6; } } }
    });
    let r = [8000.0, 9500.0, 11000.0];
    for (x, y) in points(&base(), &r).iter().zip(&points(&tight, &r)) {
        println!("sortie etranglee, {} tr/min : {:.1} -> {:.1} kW", x.rpm, x.power_kw, y.power_kw);
        assert!(y.power_kw < 0.98 * x.power_kw);
    }
    let r = [5000.0, 6500.0, 8000.0];
    for (x, y) in points(&base(), &r).iter().zip(&points(&tight, &r)) {
        println!("sortie etranglee, {} tr/min : {:.1} -> {:.1} dB", x.rpm, x.sound_exhaust_db, y.sound_exhaust_db);
        assert!(y.sound_exhaust_db < x.sound_exhaust_db - 3.0);
    }
}
