//! Demarrage au demarreur, ralenti tenu, coup de gaz, rupteur, retour au ralenti sans caler.
use enginesim_core::{engine::Engine, presets};

fn cycle(id: &str) {
    let c = presets::by_id(id).unwrap();
    let idle = c.operating.idle_rpm;
    let mut e = Engine::new(&c, 48_000.0, 0.036).unwrap();
    e.ctl.starter = true;
    let mut n = 0;
    while e.rpm_mean() < 0.75 * idle || n < 12_000 { e.step(); n += 1; assert!(n < 4 * 48_000, "{id} ne demarre pas"); }
    e.ctl.starter = false;
    for _ in 0..5 * 48_000 { e.step(); }
    let mut a = 0.0;
    for _ in 0..4 * 48_000 { e.step(); a += e.rpm_mean() / (4.0 * 48_000.0); }
    assert!((a / idle - 1.0).abs() < 0.15, "{id} ralenti {a:.0} pour {idle:.0}");
    e.ctl.throttle = 1.0;
    let mut cut = false;
    for _ in 0..2 * 48_000 { e.step(); cut |= e.limiter_active(); }
    assert!(cut, "{id} n'atteint pas le rupteur");
    e.ctl.throttle = 0.0;
    for _ in 0..12 * 48_000 { e.step(); assert!(e.rpm_mean() > 0.35 * idle, "{id} cale au retour"); }
    assert!(e.healthy() && e.rpm_mean() < 1.4 * idle, "{id} retour {}", e.rpm_mean());
}

#[test] fn injection() { for id in ["v2-75", "i4", "boxer-4"] { cycle(id); } }
#[test] fn plenum_et_gros_moteurs() { for id in ["v8-90-cp", "v10-90"] { cycle(id); } }
#[test] fn carburateurs() { for id in ["v4-90-360", "v6-90"] { cycle(id); } }
