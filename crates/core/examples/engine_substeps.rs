//! Sous-pas (admission, echappement) et cout natif selon la maille. `cargo run --release --example engine_substeps`
use enginesim_core::{acoustics::LiveSim, engine::recommended_dx, presets};
fn main() {
    for (_, c) in presets::all() {
        print!("{:10}", c.id);
        for dx in [0.02, 0.025, 0.03, 0.034, 0.036, 0.04, recommended_dx(&c)] {
            let mut s = LiveSim::new(&c, 48_000.0, dx).unwrap();
            s.engine.ctl.throttle = 1.0;
            s.engine.ctl.imposed_rpm = Some(0.8 * c.operating.redline_rpm);
            for _ in 0..12_000 { s.sample(); }
            let (mut a, mut b, mut x) = (0, 0, f64::INFINITY);
            for _ in 0..4 {
                let t = std::time::Instant::now();
                for _ in 0..2400 { std::hint::black_box(s.sample()); let u = s.engine.net.substeps(); a += u.0; b += u.1; }
                x = x.min(t.elapsed().as_secs_f64() / 0.05);
            }
            print!(" | {:.0} {:.1}/{:.1} {x:.2}", dx * 1e3, a as f64 / 9600.0, b as f64 / 9600.0);
        }
        println!();
    }
}
