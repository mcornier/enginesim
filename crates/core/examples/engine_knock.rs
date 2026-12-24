//! Couple perdu par le recul d'avance au cliquetis : meme moteur avec l'essence d'origine puis avance fixe a l'optimum (carte constante = avance + recul).
//! Colonnes : avance retiree par la regulation de cliquetis, CA50, couple indique. `cargo run --release --example engine_knock`
use enginesim_core::{engine::{recommended_dx, Engine}, presets};
fn point(c: &enginesim_core::config::EngineConfig, rpm: f64, fixed: Option<f64>) -> (f64, f64, f64, f64) {
    let mut c = c.clone();
    if let Some(a) = fixed { c.fueling.ignition_auto = false; for r in &mut c.fueling.ignition_map.values { r.fill(a); } }
    let c = &c;
    let mut e = Engine::new(c, 48_000.0, recommended_dx(c)).unwrap();
    e.ctl.ecu = false;
    e.ctl.throttle = 1.0;
    e.ctl.imposed_rpm = Some(rpm);
    let cycle = (120.0 / rpm * 48_000.0) as usize;
    for _ in 0..40 * cycle { e.step(); }
    let mut a = (0.0, 0.0, 0.0, 0.0);
    for _ in 0..12 { for _ in 0..cycle { e.step(); } let t = e.telemetry(); a.0 += e.indicated_torque() / 12.0; a.1 += t.knock_retard_deg / 12.0; a.2 += t.ca50 / 12.0; a.3 += t.ignition_deg / 12.0; }
    a
}
fn main() {
    println!("{:10} {:>6} | {:>6} {:>6} {:>6} | {:>6} {:>6} | {:>7}", "preset", "tr/min", "retiré", "avance", "CA50", "avance", "CA50", "couple");
    let all = presets::all();
    let rows: Vec<String> = std::thread::scope(|s| {
        let h: Vec<_> = all.iter().map(|(_, c)| s.spawn(move || {
            let mut o = String::new();
            for f in [0.2, 0.35, 0.5, 0.7, 0.95] {
                let rpm = f * c.operating.redline_rpm;
                let a = point(c, rpm, None);
                let b = point(c, rpm, Some(a.1 + a.3));
                o += &format!("{:10} {:6.0} | {:6.1} {:6.1} {:6.1} | {:6.1} {:6.1} | {:+6.1}%\n", c.id, rpm, a.1, a.3, a.2, b.3, b.2, 100.0 * (a.0 / b.0 - 1.0));
            }
            o
        })).collect();
        h.into_iter().map(|x| x.join().unwrap()).collect()
    });
    for r in rows { print!("{r}"); }
}
