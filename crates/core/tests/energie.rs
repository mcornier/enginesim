//! Bilan d'energie du vilebrequin sans combustion : rien d'autre que le demarreur ne doit fournir d'energie.
use enginesim_core::{engine::Engine, mechanics::Mechanics, presets};

/// Energie cinetique du systeme bielle-manivelle (J), inertie variable comprise.
fn kinetic(m: &Mechanics, e: &Engine) -> f64 { let w = e.rpm() * std::f64::consts::PI / 30.0; 0.5 * m.inertia_at(e.theta()) * w * w }

/// Lance puis lache, allumage coupe : l'energie prise au meme angle doit baisser a chaque cycle.
#[test]
fn moteur_lache_sans_allumage_ralentit() {
    for id in ["i1", "i2-360", "v2-75", "i4", "v8-90-cp"] {
        let c = presets::by_id(id).unwrap();
        let m = Mechanics::new(&c);
        for (n0, thr) in [(0.5 * c.operating.redline_rpm, 0.0), (0.5 * c.operating.redline_rpm, 1.0), (1000.0, 1.0)] {
            let mut e = Engine::new(&c, 48_000.0, 0.030).unwrap();
            e.ctl.ignition = false;
            e.ctl.throttle = thr;
            e.ctl.imposed_rpm = Some(n0);
            for _ in 0..24_000 { e.step(); }
            e.ctl.imposed_rpm = None;
            let (mut last, mut prev, mut n, mut cycles) = (f64::INFINITY, e.theta(), 0, 0);
            while n < 96_000 && e.rpm() > 150.0 {
                e.step();
                n += 1;
                if e.theta() < prev - 360.0 {
                    let k = kinetic(&m, &e);
                    assert!(k < last, "{id} {n0:.0} tr/min papillon {thr} cycle {cycles} : {last:.2} -> {k:.2} J");
                    last = k;
                    cycles += 1;
                }
                prev = e.theta();
            }
            println!("{id} {n0:.0} tr/min, papillon {thr} : {cycles} cycles en {:.2} s", n as f64 / 48_000.0);
        }
    }
}

/// Demarreur seul, contact coupe. La roue libre du demarreur s'arrete a ~270 tr/min ; la moyenne peut la depasser
/// sans creation d'energie, car le travail de compression paye par le demarreur est rendu a la detente et lance un
/// volant leger (mono 690 : 100 a 900 tr/min dans un meme cycle, sans decompresseur dans le modele). Borne : deux
/// fois la roue libre. L'ancien demarreur, 3 fois trop puissant, donnait 646 tr/min sur le mono.
#[test]
fn demarreur_seul_reste_a_son_regime() {
    for id in ["i1", "i2-360", "v2-75", "i4", "v8-90-cp"] {
        let c = presets::by_id(id).unwrap();
        let mut e = Engine::new(&c, 48_000.0, 0.030).unwrap();
        e.ctl.ignition = false;
        e.ctl.starter = true;
        let (mut hi, mut lo, mut mean, mut disp) = (0.0f64, f64::INFINITY, 0.0, 0.0f64);
        for k in 0..4 * 48_000 {
            e.step();
            if k >= 2 * 48_000 { hi = hi.max(e.rpm()); lo = lo.min(e.rpm()); mean += e.rpm() / (2.0 * 48_000.0); disp = disp.max(e.rpm_mean()); }
        }
        println!("{id} demarreur : moyenne {mean:.0}, instantane {lo:.0} a {hi:.0}, affiche max {disp:.0} tr/min");
        assert!(mean < 540.0, "{id} : moyenne {mean:.0} tr/min au demarreur");
    }
}
