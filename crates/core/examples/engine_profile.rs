//! Repartition du cout d'un pas (ns par cylindre et par pas), appels isoles. `cargo run --release --example engine_profile`
use enginesim_core::{acoustics::LiveSim, cylinder::CylControl, fuel::AirPath, ports::CylFlows, presets};
use std::{hint::black_box, time::Instant};
fn main() {
    for id in ["i4", "v8-90-cp"] {
        let c = presets::by_id(id).unwrap();
        let mut s = LiveSim::new(&c, 48_000.0, 0.032).unwrap();
        s.engine.ctl.throttle = 1.0;
        s.engine.ctl.imposed_rpm = Some(0.8 * c.operating.redline_rpm);
        for _ in 0..24_000 { s.sample(); }
        let n = c.cylinders.len() as f64;
        let steps = 48_000usize;
        let t = Instant::now();
        for _ in 0..steps { black_box(s.sample()); }
        let all = t.elapsed().as_nanos() as f64 / steps as f64 / n;
        let e = &mut s.engine;
        let rpm = e.rpm();
        let d = rpm * 6.0 * e.dt();
        let mut fl = vec![CylFlows::default(); c.cylinders.len()];
        let mut time = |f: &mut dyn FnMut(f64)| { let t = Instant::now(); for k in 0..steps { f((k as f64 * d) % 720.0); } t.elapsed().as_nanos() as f64 / steps as f64 };
        let bc = e.boundaries().to_vec();
        let dt = e.dt();
        let net = time(&mut |_| e.net.step(dt, &bc, &mut fl)) / n;
        let area = time(&mut |th| { black_box(e.cyl[0].boundary(th, rpm)); });
        let fuel = time(&mut |th| { black_box(e.cyl[0].fuel_port(dt, th, th + d, rpm, &AirPath::default(), &CylControl::default())); });
        let kin = *e.mech.kinematics(0);
        let k = time(&mut |th| { black_box(kin.state(th)); });
        let cyl = time(&mut |th| e.cyl[0].step(dt, th, th + d, rpm, kin.volume(th), kin.volume(th + d), &CylFlows::default(), &CylControl::default()));
        let mut snd = enginesim_core::acoustics::Sound::new(e, 48_000.0);
        let so = time(&mut |_| { black_box(snd.sample(e)); }) / n;
        println!("{id:9} total {all:6.0} | reseau {net:6.0} | cylindre {cyl:5.0} | sections {area:4.0} | carburant {fuel:4.0} | cinematique {k:4.0} | son {so:4.0}");
    }
}
