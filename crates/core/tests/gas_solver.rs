//! Validation chiffree du solveur 1D et des solveurs de bord (sans EngineConfig).
use enginesim_core::gas::*;
use enginesim_core::network::*;
use std::f64::consts::PI;

const P0: f64 = 101_325.0;
const T0: f64 = 300.0;

fn pipe(l: f64, d: f64, from: usize, to: usize) -> PipeSpec {
    PipeSpec { segments: vec![(l, d, d)], from, to, throttle_from: None, throttle_to: None, absorption: 0.0, t_wall: (T0, T0), k_loss: 0.0 }
}
fn ideal(pipes: Vec<PipeSpec>, nodes: Vec<NodeSpec>) -> GraphSpec { GraphSpec { gamma: 1.4, darcy: 0.0, heat: 0.0, pipes, nodes } }
fn res(p: f64, t: f64) -> Reservoir { Reservoir { p, t, yb: 0.0, yf: 0.0, gam: Gam::new(1.4, R_GAS) } }

/// Solution exacte du probleme de Riemann (Toro) : (rho, u, p) en x/t.
fn riemann(l: [f64; 3], r: [f64; 3], s: f64) -> [f64; 3] {
    let g = 1.4;
    let f = |p: f64, w: [f64; 3]| {
        let c = (g * w[2] / w[0]).sqrt();
        if p > w[2] { (p - w[2]) * (2.0 / ((g + 1.0) * w[0]) / (p + (g - 1.0) / (g + 1.0) * w[2])).sqrt() }
        else { 2.0 * c / (g - 1.0) * ((p / w[2]).powf((g - 1.0) / (2.0 * g)) - 1.0) }
    };
    let (mut a, mut b) = (1.0, 1e8);
    for _ in 0..200 { let m: f64 = 0.5 * (a + b); if f(m, l) + f(m, r) + r[1] - l[1] > 0.0 { b = m } else { a = m } }
    let ps = 0.5 * (a + b);
    let us = 0.5 * (l[1] + r[1]) + 0.5 * (f(ps, r) - f(ps, l));
    let (w, sg) = if s < us { (l, 1.0) } else { (r, -1.0) };
    let (u, s, us) = (w[1] * sg, s * sg, us * sg); // repere ou l'onde va vers -x
    let c = (g * w[2] / w[0]).sqrt();
    let q = ps / w[2];
    let m = (g - 1.0) / (g + 1.0);
    if ps > w[2] {
        let sh = u - c * ((g + 1.0) / (2.0 * g) * q + (g - 1.0) / (2.0 * g)).sqrt();
        if s < sh { w } else { [w[0] * (q + m) / (m * q + 1.0), us * sg, ps] }
    } else {
        let cs = c * q.powf((g - 1.0) / (2.0 * g));
        if s < u - c { w } else if s > us - cs { [w[0] * q.powf(1.0 / g), us * sg, ps] } else {
            let k = 2.0 / (g + 1.0) + m / c * (u - s);
            [w[0] * k.powf(2.0 / (g - 1.0)), 2.0 / (g + 1.0) * (c + (g - 1.0) / 2.0 * u + s) * sg, w[2] * k.powf(2.0 * g / (g - 1.0))]
        }
    }
}

#[test]
fn sod_vs_exact() {
    let mut errs = vec![];
    for n in [100usize, 200, 400] {
        let mut g = Graph::new(&ideal(vec![pipe(1.0, 0.05, 0, 1)], vec![NodeSpec::Wall, NodeSpec::Wall]), 1.0 / n as f64, P0, T0);
        let (l, r) = ([1.0, 0.0, 1e5], [0.125, 0.0, 1e4]);
        let s = g.pipes[0].start;
        for i in 0..n {
            let w = if i < n / 2 { l } else { r };
            g.grid.set_cell(s + i, Prim { rho: w[0], u: 0.0, p: w[2], yb: 0.0, yf: 0.0 });
        }
        g.sync();
        let t = 0.2 / 1e5f64.sqrt();
        for _ in 0..n { g.step(t / n as f64, &[]); }
        let mut e = [0.0f64; 3];
        for i in 0..n {
            let x = (i as f64 + 0.5) / n as f64 - 0.5;
            let ex = riemann(l, r, x / t);
            let w = g.grid.cell(s + i);
            e[0] += (w.rho - ex[0]).abs() / n as f64;
            e[1] += (w.u - ex[1]).abs() / 316.2 / n as f64;
            e[2] += (w.p - ex[2]).abs() / 1e5 / n as f64;
        }
        println!("Sod n={n} L1 rho {:.5} u {:.5} p {:.5}", e[0], e[1], e[2]);
        errs.push(e);
    }
    assert!(errs[1][0] < 0.006 && errs[1][1] < 0.01 && errs[1][2] < 0.005, "{errs:?}");
    assert!(errs[2][0] < 0.65 * errs[1][0], "convergence {errs:?}");
}

/// Frequence dominante par projection de Fourier fine autour de f0.
fn peak(x: &[f64], fs: f64, f0: f64) -> f64 {
    let m = x.iter().sum::<f64>() / x.len() as f64;
    let n = x.len() as f64;
    let mag = |f: f64| {
        let (mut a, mut b) = (0.0, 0.0);
        for (i, v) in x.iter().enumerate() {
            let w = 0.5 - 0.5 * (2.0 * PI * i as f64 / n).cos();
            let ph = 2.0 * PI * f * i as f64 / fs;
            a += w * (v - m) * ph.cos(); b += w * (v - m) * ph.sin();
        }
        a.hypot(b)
    };
    let mut best = (0.0, f0);
    for k in 0..600 { let f = f0 * (0.85 + 0.0005 * k as f64); let v = mag(f); if v > best.0 { best = (v, f) } }
    best.1
}

fn ring(from: NodeSpec, to: NodeSpec, l: f64, d: f64, half: bool, f0: f64) -> f64 {
    let fs = 48_000.0;
    let mut g = Graph::new(&ideal(vec![pipe(l, d, 0, 1)], vec![from, to]), 0.015, P0, T0);
    let (s, n) = (g.pipes[0].start, g.pipes[0].n);
    for i in 0..n {
        let x = (i as f64 + 0.5) / n as f64;
        let sh = if half { (PI * x).cos() } else { (0.5 * PI * x).cos() };
        let p = P0 * (1.0 + 0.005 * sh);
        g.grid.set_cell(s + i, Prim { rho: P0 / (R_GAS * T0) * (p / P0).powf(1.0 / 1.4), u: 0.0, p, yb: 0.0, yf: 0.0 });
    }
    g.sync();
    let y: Vec<f64> = (0..9600).map(|_| { g.step(1.0 / fs, &[]); g.grid.cell(s).p }).collect();
    peak(&y, fs, f0)
}

#[test]
fn organ_pipe_modes() {
    let c = (1.4f64 * R_GAS * T0).sqrt();
    let (l, d) = (0.80, 0.045);
    let f4 = c / (4.0 * (l + 0.6133 * d / 2.0));
    let q = ring(NodeSpec::Wall, NodeSpec::Mouth { k_in: 0.0 }, l, d, false, f4);
    let f2 = c / (2.0 * l);
    let h = ring(NodeSpec::Wall, NodeSpec::Wall, l, d, true, f2);
    println!("quart d'onde {q:.2} Hz (theorie {f4:.2}) ; demi-onde {h:.2} Hz (theorie {f2:.2})");
    assert!((q / f4 - 1.0).abs() < 0.01 && (h / f2 - 1.0).abs() < 0.005);
}

/// Impulsion envoyee sur un noeud : rapport d'amplitude reflechie, mesuree au milieu du tube 1.
fn pulse(g: &mut Graph, amp: f64) -> (f64, Vec<f64>) {
    let (s, n) = (g.pipes[0].start, g.pipes[0].n);
    let c = (1.4f64 * R_GAS * T0).sqrt();
    let r0 = P0 / (R_GAS * T0);
    let w = 0.12;
    let len = g.pipes[0].dx * n as f64;
    for i in 0..n {
        let x = (i as f64 + 0.5) * g.pipes[0].dx - 0.3 * len;
        let dp = amp * (-(x / w).powi(2)).exp();
        let rho = r0 * (1.0 + dp / P0).powf(1.0 / 1.4);
        g.grid.set_cell(s + i, Prim { rho, u: dp / (r0 * c), p: P0 + dp, yb: 0.0, yf: 0.0 });
    }
    g.sync();
    let mut y = vec![];
    for _ in 0..(1.4 * len / c * 48_000.0) as usize { g.step(1.0 / 48_000.0, &[]); y.push(g.grid.cell(s + n / 2).p - P0); }
    let cut = (0.45 * len / c * 48_000.0) as usize;
    let inc = y[..cut].iter().fold(0.0f64, |a, &b| if b.abs() > a.abs() { b } else { a });
    let rf = y[cut..].iter().fold(0.0f64, |a, &b| if b.abs() > a.abs() { b } else { a });
    (rf / inc, y)
}

#[test]
fn reflections() {
    let wall = || NodeSpec::Wall;
    let (r, _) = pulse(&mut Graph::new(&ideal(vec![pipe(3.0, 0.04, 0, 1)], vec![wall(), wall()]), 0.01, P0, T0), 300.0);
    println!("paroi R={r:.3} (attenuation numerique de reference, normalise la suite)");
    let r0n = r;
    assert!((r - 1.0).abs() < 0.04);
    let (r, _) = pulse(&mut Graph::new(&ideal(vec![pipe(3.0, 0.04, 0, 1)], vec![wall(), NodeSpec::Mouth { k_in: 0.0 }]), 0.01, P0, T0), 300.0);
    println!("ouvert R={r:.3}");
    assert!(r < -0.88 && r > -1.02);
    // jonction de deux tubes identiques : transparente
    let (r, _) = pulse(&mut Graph::new(&ideal(vec![pipe(3.0, 0.04, 0, 1), pipe(3.0, 0.04, 1, 2)], vec![wall(), NodeSpec::Junction, wall()]), 0.01, P0, T0), 300.0);
    println!("jonction 2 voies neutre R={r:.5}");
    assert!(r.abs() < 0.01);
    // changement de section et jonction 4-1 : R = (A1 - somme A)/(A1 + somme A)
    let (d1, d2) = (0.04, 0.07);
    let th = (d1 * d1 - d2 * d2) / (d1 * d1 + d2 * d2);
    let (r, _) = pulse(&mut Graph::new(&ideal(vec![pipe(3.0, d1, 0, 1), pipe(3.0, d2, 1, 2)], vec![wall(), NodeSpec::Junction, wall()]), 0.01, P0, T0), 300.0);
    let r = r / r0n;
    println!("elargissement (noeud) R={r:.4} theorie {th:.4}");
    assert!((r - th).abs() < 0.02);
    let mut p = pipe(6.0, d1, 0, 1);
    p.segments = vec![(3.0, d1, d1), (3.0, d2, d2)];
    let mut g = Graph::new(&ideal(vec![p], vec![wall(), wall()]), 0.01, P0, T0);
    // meme mesure dans un seul conduit a marche interne : impulsion a 0,9 m, sonde a 1,5 m
    let (s, n) = (g.pipes[0].start, g.pipes[0].n);
    let c = (1.4f64 * R_GAS * T0).sqrt();
    let r0 = P0 / (R_GAS * T0);
    for i in 0..n {
        let x = (i as f64 + 0.5) * 0.01 - 0.9;
        let dp = 300.0 * (-(x / 0.12f64).powi(2)).exp();
        g.grid.set_cell(s + i, Prim { rho: r0 * (1.0 + dp / P0).powf(1.0 / 1.4), u: dp / (r0 * c), p: P0 + dp, yb: 0.0, yf: 0.0 });
    }
    g.sync();
    let y: Vec<f64> = (0..580).map(|_| { g.step(1.0 / 48_000.0, &[]); g.grid.cell(s + 150).p - P0 }).collect();
    let ext = |a: &[f64]| a.iter().fold(0.0f64, |a, &b| if b.abs() > a.abs() { b } else { a });
    let r = ext(&y[190..]) / ext(&y[..190]);
    let r = r / r0n;
    println!("elargissement (marche interne) R={r:.4} theorie {th:.4}");
    assert!((r - th).abs() < 0.02);
    let nodes = vec![wall(), wall(), wall(), wall(), NodeSpec::Junction, wall()];
    let ps = vec![pipe(3.0, 0.04, 0, 4), pipe(3.0, 0.04, 1, 4), pipe(3.0, 0.04, 2, 4), pipe(3.0, 0.04, 3, 4), pipe(3.0, 0.06, 4, 5)];
    let (r, _) = pulse(&mut Graph::new(&ideal(ps, nodes), 0.01, P0, T0), 300.0);
    let so = 3.0 * 0.04f64.powi(2) + 0.06f64.powi(2);
    let th = (0.04f64.powi(2) - so) / (0.04f64.powi(2) + so);
    let r = r / r0n;
    println!("jonction 4-1 R={r:.4} theorie {th:.4}");
    assert!((r - th).abs() < 0.02);
}

#[test]
fn closed_network_conserves() {
    // boucle avec liaisons, chambre, cone et marche, absorption, etats initiaux violents
    let mut a = pipe(0.5, 0.04, 0, 1);
    a.segments = vec![(0.2, 0.04, 0.04), (0.2, 0.04, 0.07), (0.2, 0.05, 0.05)];
    let mut b = pipe(0.4, 0.05, 1, 2);
    b.absorption = 0.8;
    let ps = vec![a, b, pipe(0.7, 0.035, 1, 3), pipe(0.3, 0.05, 2, 3), pipe(0.25, 0.03, 3, 4)];
    let nodes = vec![NodeSpec::Wall, NodeSpec::Junction, NodeSpec::Chamber { volume: 0.003, k_in: 0.4, t_wall: 300.0 }, NodeSpec::Junction, NodeSpec::Wall];
    let mut g = Graph::new(&ideal(ps, nodes), 0.02, P0, T0);
    for (k, p) in [(0, 4e5), (2, 2.5e5)] {
        let (s, n) = (g.pipes[k].start, g.pipes[k].n);
        for i in 0..n { g.grid.set_cell(s + i, Prim { rho: p / (R_GAS * 1200.0), u: 100.0, p, yb: 1.0, yf: 0.0 }); }
    }
    g.sync();
    let t0 = g.totals();
    for _ in 0..96_000 { g.step(1.0 / 48_000.0, &[]); }
    let t1 = g.totals();
    let (dm, de, db) = (t1.0 / t0.0 - 1.0, t1.1 / t0.1 - 1.0, t1.2 / t0.2 - 1.0);
    println!("reseau ferme, 2 s : dm {dm:.2e} dE {de:.2e} d(brules) {db:.2e}");
    assert!(dm.abs() < 1e-4 && de.abs() < 1e-4 && db.abs() < 1e-4);
}

/// Ecoulement permanent 4-1 : `active` primaires alimentes ; renvoie K = perte de pression totale / q primaire.
fn collector_loss(active: usize, dc: f64) -> (f64, f64) {
    let d = 0.040;
    let nodes = vec![NodeSpec::Port(0), NodeSpec::Port(1), NodeSpec::Port(2), NodeSpec::Port(3), NodeSpec::Junction, NodeSpec::Mouth { k_in: 0.0 }];
    let ps = (0..4).map(|i| pipe(0.4, d, i, 4)).chain([pipe(0.6, dc, 4, 5)]).collect();
    let mut g = Graph::new(&ideal(ps, nodes), 0.02, P0, T0);
    let a = PI / 4.0 * d * d;
    let bc: Vec<_> = (0..4).map(|i| PortBc { res: res(1.12 * P0, T0), ae: if i < active { 0.5 * a } else { 0.0 } }).collect();
    for _ in 0..48_000 { g.step(1.0 / 48_000.0, &bc); }
    let tot = |i: usize| {
        let w = g.grid.cell(i);
        let m2 = w.rho * w.u * w.u / (1.4 * w.p);
        (w.p * (1.0 + 0.2 * m2).powf(3.5), 0.5 * w.rho * w.u * w.u, w.u)
    };
    let up = tot(g.pipes[0].start + g.pipes[0].n - 3);
    let dn = tot(g.pipes[4].start + 3);
    // debit uniforme dans le collecteur
    let m0 = g.sol(g.pipes[4].ends[1]).mdot;
    let mi: f64 = (0..active).map(|i| -g.sol(g.pipes[i].ends[0]).mdot).sum();
    assert!((m0 / mi - 1.0).abs() < 1e-3, "debit {m0} vs {mi}");
    ((up.0 - dn.0) / up.1, dn.2 / up.2)
}

#[test]
fn junction_4_1_loss() {
    for (active, dc) in [(1, 0.040), (1, 0.060), (4, 0.060), (4, 0.080), (2, 0.050)] {
        let (k, r) = collector_loss(active, dc);
        let borda = (1.0 - r).powi(2);
        println!("4-1 : {active} actif(s), collecteur {:.0} mm : K = {k:.3} (vitesses u2/u1 {r:.2}, Borda-Carnot {borda:.3})", dc * 1e3);
        assert!(k > -0.02 && k < 1.6, "K={k}");
        if active == 1 { assert!((k - borda).abs() < 0.15); }
    }
}

#[test]
fn blowdown_vs_isentropic() {
    // vidange adiabatique d'un volume par une soupape vers un gros conduit ouvert
    let (vol, ae, t0) = (4e-4f64, 6e-5f64, 1200.0f64);
    let g0 = 1.33;
    let spec = GraphSpec { gamma: g0, darcy: 0.0, heat: 0.0, pipes: vec![pipe(0.5, 0.08, 0, 1)], nodes: vec![NodeSpec::Port(0), NodeSpec::Mouth { k_in: 0.0 }] };
    let mut g = Graph::new(&spec, 0.02, P0, T0);
    let gam = Gam::new(g0, R_GAS);
    let (mut m, mut e) = (6e5 * vol / (R_GAS * t0), 6e5 * vol / (g0 - 1.0));
    let dt = 1.0 / 96_000.0;
    let k = (g0 * R_GAS * t0).sqrt() * (2.0 / (g0 + 1.0)).powf((g0 + 1.0) / (2.0 * (g0 - 1.0))) * ae / vol;
    let mut worst: f64 = 0.0;
    let mut t = 0.0;
    for _ in 0..4000 {
        let p = e * (g0 - 1.0) / vol;
        let th = 6e5 * (1.0 + 0.5 * (g0 - 1.0) * k * t).powf(-2.0 * g0 / (g0 - 1.0));
        if th < 2.2 * P0 { break; }
        worst = worst.max((p / th - 1.0).abs());
        let r = Reservoir { p, t: p * vol / (m * R_GAS), yb: 1.0, yf: 0.0, gam };
        g.step(dt, &[PortBc { res: r, ae }]);
        let s = g.sol(g.pipes[0].ends[0]);
        m += s.mdot * dt; e += s.mdot * dt * gam.cp * s.t0;
        t += dt;
    }
    println!("vidange bloquee 6 -> 2,2 bar en {:.2} ms, ecart max {:.3} %", t * 1e3, worst * 100.0);
    assert!(t > 1e-3 && worst < 0.01);
}

#[test]
fn orifice_steady_flow() {
    // debit subsonique a travers un orifice, dans les deux sens, vs formule isentropique
    let gm = Gam::new(1.4, R_GAS);
    let a = 1.2e-3;
    for pr in [0.99f64, 0.9, 0.7, 0.4] {
        let ae = 1e-4 * a; // conduit ~ au repos
        let w = Inside { rho: P0 / (R_GAS * T0), v: 0.0, p: P0, yb: 0.0, yf: 0.0 };
        let x = pr.max(0.52828f64);
        let psi = (2.0 * 1.4 / 0.4 * (x.powf(2.0 / 1.4) - x.powf(2.4 / 1.4))).sqrt();
        let th = ae * P0 / (R_GAS * T0).sqrt() * psi;
        let s = orifice_end(&gm, &w, a, ae, &res(pr * P0, T0), EndZ::default());
        assert!((s.mdot / th - 1.0).abs() < 0.03, "sortie pr={pr} {} {}", s.mdot, th);
        let s = orifice_end(&gm, &w, a, ae, &res(P0 / pr, T0), EndZ::default());
        assert!((-s.mdot * pr / th - 1.0).abs() < 0.04, "entree pr={pr} {} {}", s.mdot, th / pr);
    }
    for (x, y) in [(0.3f64, 0.2857f64), (0.999999, 5.0), (7.0, -3.1), (1.0, 2.0)] {
        assert!((pow_fast(x, y) / x.powf(y) - 1.0).abs() < 1e-7);
    }
}

#[test]
fn absorption_attenuates_hf_not_mean_flow() {
    let run = |abs: f64| {
        let mut p = pipe(3.0, 0.05, 0, 1);
        p.absorption = 0.0;
        let mut q = pipe(0.4, 0.05, 1, 2);
        q.absorption = abs;
        let mut g = Graph::new(&ideal(vec![p, q, pipe(3.0, 0.05, 2, 3)], vec![NodeSpec::Wall, NodeSpec::Junction, NodeSpec::Junction, NodeSpec::Wall]), 0.01, P0, T0);
        let k = g.pipes[2].start + 60;
        let s = g.pipes[0].start;
        let c = (1.4f64 * R_GAS * T0).sqrt();
        let r0 = P0 / (R_GAS * T0);
        for i in 0..g.pipes[0].n {
            let x = (i as f64 + 0.5) * 0.01 - 2.0;
            let dp = 300.0 * (-(x / 0.06f64).powi(2)).exp() * (2.0 * PI * x / 0.25).cos();
            g.grid.set_cell(s + i, Prim { rho: r0 * (1.0 + dp / P0).powf(1.0 / 1.4), u: dp / (r0 * c), p: P0 + dp, yb: 0.0, yf: 0.0 });
        }
        g.sync();
        let mut m: f64 = 0.0;
        for _ in 0..400 { g.step(1.0 / 48_000.0, &[]); m = m.max((g.grid.cell(k).p - P0).abs()); }
        m
    };
    let db = 20.0 * (run(0.0) / run(1.0)).log10();
    println!("attenuation d'un silencieux absorbant de 400 mm (~1,4 kHz) : {db:.1} dB");
    assert!(db > 8.0 && db < 40.0);
}

/// Runner soupape fermee, quart d'onde de forte amplitude : l'amortissement est domine par l'energie
/// cinetique perdue a la bouche. Bilan : E = rho U^2 A L / 4, dE/dt = -(2/3pi) rho U^3 A (kout + kin) / 2.
#[test]
fn closed_runner_ringdown() {
    let (l, d) = (0.30, 0.040);
    let a = PI / 4.0 * d * d;
    let c = (1.4f64 * R_GAS * T0).sqrt();
    let r0 = P0 / (R_GAS * T0);
    let boite = || NodeSpec::Chamber { volume: 0.5, k_in: 0.05, t_wall: T0 };
    // (nom, noeud amont, papillon, pertes sortie + entree en 1/2 rho u^2)
    for (nom, amont, thr, k) in [("bouche libre", NodeSpec::Mouth { k_in: 0.05 }, None, 1.05), ("boite a air", boite(), None, 1.05),
                                 ("boite a air + papillon ouvert", boite(), Some(a), 1.0 + 2.0 * 0.131)] {
        let mut p = pipe(l, d, 0, 1);
        p.throttle_from = thr;
        let mut g = Graph::new(&ideal(vec![p], vec![amont, NodeSpec::Wall]), 0.01, P0, T0);
        g.set_throttle(1.0);
        let (s, n) = (g.pipes[0].start, g.pipes[0].n);
        let u0 = 70.0;
        for i in 0..n {
            let dp = r0 * c * u0 * (0.5 * PI * (i as f64 + 0.5) / n as f64).sin();
            g.grid.set_cell(s + i, Prim { rho: r0 * (1.0 + dp / P0).powf(1.0 / 1.4), u: 0.0, p: P0 + dp, yb: 0.0, yf: 0.0 });
        }
        g.sync();
        let le = l + 0.82 * d / 2.0;
        let per = 4.0 * le / c;
        let y: Vec<f64> = (0..(12.0 * per * 48e3) as usize).map(|_| { g.step(1.0 / 48e3, &[]); (g.grid.cell(s + n - 1).p - P0) / (r0 * c) }).collect();
        let amp = |k: usize| { let w = (per * 48e3) as usize; let z = &y[k * w..(k + 1) * w]; 0.5 * (z.iter().cloned().fold(f64::MIN, f64::max) - z.iter().cloned().fold(f64::MAX, f64::min)) };
        // dU/dt = -beta U^2 -> 1/U croit lineairement
        let beta = 2.0 / (3.0 * PI) * k / le;
        let (m1, m2) = (amp(1), amp(9));
        let mes = (1.0 / m2 - 1.0 / m1) / (8.0 * per);
        println!("runner ferme, {nom} : u {m1:.1} -> {m2:.1} m/s en 8 periodes ; taux mesure {mes:.3}, theorie pertes de bouche seules {beta:.3} (1/m)");
        assert!(mes > 0.8 * beta && mes < 2.0 * beta);
    }
}
