use enginesim_core::{mechanics, presets};
#[test]
#[ignore = "rapport manuel : cargo test --test presets_report -- --ignored --nocapture"]
fn print_describe() {
    for (_, c) in presets::all() {
        let d = mechanics::describe(&c);
        let b = d.balance;
        println!("{} | F1 {:.0}/{:.0} C1 {:.0}/{:.0} F2 {:.0} C2 {:.0} | margin {:.2} mech {:.0} ({}) lim {}", c.id,
            b.primary_force_n, b.primary_force_residual_n, b.primary_couple_nm, b.primary_couple_residual_nm,
            b.secondary_force_n, b.secondary_couple_nm, d.limits.valve_piston_margin_mm, d.limits.mechanical_rpm_max,
            d.limits.limiting_part, c.operating.limiter_rpm);
        for a in &d.alerts { println!("    {} {} : {}", a.level, a.code, a.message); }
    }
}
