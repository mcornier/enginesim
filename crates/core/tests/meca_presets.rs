use enginesim_core::mechanics::describe;
use enginesim_core::presets;

#[test]
fn dump_presets() {
    for (_, c) in presets::all() {
        let d = describe(&c);
        let m = |p: &str| d.masses.iter().find(|m| m.part == p).unwrap().mass_g;
        let l = &d.limits;
        let fm = enginesim_core::mechanics::Mechanics::new(&c).fmep(c.operating.redline_rpm, 7e5, 1.0) / 1e5;
        println!("{:10} coudes {:2} paliers {:2} P {:4.0} B {:4.0} float {:6.0} rod {:6.0} pis {:6.0} crk {:6.0} lim {:6.0} fmep {:.2}",
            c.id, d.dims.crankshaft.throw_count, d.dims.crankshaft.main_count, m("piston"), m("rod"),
            l.valve_float_rpm, l.rod_rpm_max, l.piston_rpm_max, l.crankshaft_rpm_max, c.operating.limiter_rpm, fm);
        for a in &d.alerts { println!("      [{}] {} : {}", a.level, a.code, a.message); }
    }
}

#[test]
fn presets_sains() {
    for (_, mut c) in presets::all() {
        let d = describe(&c);
        assert!(d.limits.valve_float_rpm >= c.operating.limiter_rpm, "{} {}", c.id, d.limits.valve_float_rpm);
        assert!(d.alerts.iter().all(|a| a.level != "error"), "{} {:?}", c.id, d.alerts);
        if c.is_two_stroke() { continue; } // pas de soupapes
        // soupapes alourdies : la limite chute nettement
        let m = |p: &str| d.masses.iter().find(|m| m.part == p).unwrap().mass_g;
        c.materials.intake_valve.mass_g = Some(2.0 * m("intake_valve"));
        c.materials.exhaust_valve.mass_g = Some(2.0 * m("exhaust_valve"));
        let heavy = describe(&c).limits.valve_float_rpm;
        assert!(heavy < 0.9 * d.limits.valve_float_rpm, "{} {heavy}", c.id);
    }
}

#[test]
fn coudes() {
    let d = |id: &str| describe(&presets::by_id(id).unwrap());
    for (id, throws, mains) in [("v10-90", 5, 6), ("vr6-15", 6, 7), ("v6-60", 3, 4), ("boxer-2", 2, 2),
                                ("boxer-4", 4, 5), ("boxer-6", 6, 7), ("v12-180", 6, 7)] {
        let c = d(id).dims.crankshaft;
        assert_eq!((c.throw_count, c.main_count), (throws, mains), "{id}");
    }
    assert!(d("v10-90").cylinders.iter().all(|c| (c.pin_split_deg.abs() - 9.0).abs() < 1e-6));
    assert!(d("v8-90-cp").cylinders.iter().all(|c| c.pin_split_deg.abs() < 1e-6));
}
