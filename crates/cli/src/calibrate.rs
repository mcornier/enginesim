//! Calage des grandeurs ESTIMEES d'un preset sur les performances publiees (commande `calibrate`).
//!
//! Strategie d'evolution a matrice diagonale (sep-CMA-ES). Chaque variable u, bornee a [-1, 1], couvre une plage
//! d'ingenierie autour de la valeur du fichier. Jamais modifies : alesage, course, RV, soupapes, puissance de
//! reference, cartes d'avance et de richesse. A relancer si ces cartes changent.
use crate::parallel;
use enginesim_core::{config::*, dyno::*};
use std::collections::HashMap;

fn grid(c: &EngineConfig, n: usize) -> Vec<f64> {
    let o = &c.operating;
    let a = (o.idle_rpm * 1.15).min(o.redline_rpm * 0.3).max(1000.0);
    let b = o.limiter_rpm.min(o.redline_rpm * 1.03);
    let mut v: Vec<f64> = (0..n).map(|i| ((a + (b - a) * i as f64 / (n - 1) as f64) / 50.0).round() * 50.0).collect();
    let r = c.reference.as_ref().unwrap(); v.push(r.torque_rpm); v.push(r.power_rpm);
    v.sort_by(f64::total_cmp); v.dedup(); v
}
const NAMES: [&str; 20] = ["IO", "IC", "EO", "EC", "Ladm", "Dadm", "Lprim", "Dprim", "fqin", "fqex", "snork", "sortie", "frot", "Vsil", "Lsec", "phin", "phex", "papillon", "levee", "gicleur"];
const N: usize = NAMES.len();

fn silenced(c: &EngineConfig) -> bool { c.exhaust.nodes.iter().any(|n| matches!(n.kind, ExNodeKind::Chamber { .. })) }

fn apply(b: &EngineConfig, u: &[f64], lock: &[bool], k: f64) -> EngineConfig {
    let u: Vec<f64> = u.iter().zip(lock).map(|(x, l)| if *l { 0.0 } else { x.clamp(-1.0, 1.0) }).collect();
    let mut c = b.clone();
    // pas d'arrondi si rien ne change : la valeur d'origine reste intacte
    let r = |x: f64, y: f64, d: f64| if (y - x).abs() < 1e-9 { x } else { (y / d).round() * d };
    let mul = |x: &mut f64, f: f64, d: f64| *x = r(*x, *x * f, d);
    let v = &mut c.valvetrain;
    for (x, d) in [(&mut v.intake.open_deg, 8.0 * u[0]), (&mut v.intake.close_deg, 9.0 * u[1]), (&mut v.exhaust.open_deg, 9.0 * u[2]), (&mut v.exhaust.close_deg, 7.0 * u[3])] { *x = r(*x, *x + k * d, 1.0); }
    v.intake.flow_quality = r(v.intake.flow_quality, (v.intake.flow_quality + 0.12 * u[8]).clamp(0.82, 1.10), 0.01);
    v.exhaust.flow_quality = r(v.exhaust.flow_quality, (v.exhaust.flow_quality + 0.12 * u[9]).clamp(0.82, 1.10), 0.01);
    for p in &mut v.intake.phaser { mul(&mut p[1], 1.0 + 0.3 * u[15], 1.0); }
    for p in &mut v.exhaust.phaser { mul(&mut p[1], 1.0 + 0.3 * u[16], 1.0); }
    mul(&mut v.intake.lift_mm, 1.0 + 0.07 * u[18], 0.1);
    mul(&mut v.exhaust.lift_mm, 1.0 + 0.07 * u[18], 0.1);
    let len = |u: f64| (0.3 * u).exp();
    for s in &mut c.intake.runner { mul(&mut s.length_mm, len(u[4]), 5.0); mul(&mut s.d_in_mm, 1.0 + 0.08 * u[5], 0.5); mul(&mut s.d_out_mm, 1.0 + 0.08 * u[5], 0.5); }
    if let Some(s) = &mut c.intake.snorkel { mul(&mut s.d_in_mm, 1.0 + 0.2 * u[10], 1.0); mul(&mut s.d_out_mm, 1.0 + 0.2 * u[10], 1.0); }
    let outlets: Vec<String> = c.exhaust.nodes.iter().filter(|n| n.kind == ExNodeKind::Outlet).map(|n| n.id.clone()).collect();
    for p in &mut c.exhaust.pipes {
        let (out, cyl, n) = (outlets.contains(&p.to), matches!(p.from, ExSource::Cylinder(_)), p.segments.len());
        for (j, s) in p.segments.iter_mut().enumerate() {
            if cyl {
                if n == 1 || j > 0 { mul(&mut s.length_mm, len(u[6]), 5.0); }
                mul(&mut s.d_in_mm, 1.0 + 0.08 * u[7], 0.5);
                mul(&mut s.d_out_mm, 1.0 + 0.08 * u[7], 0.5);
            } else if out {
                mul(&mut s.d_in_mm, 1.0 + 0.18 * u[11], 1.0);
                mul(&mut s.d_out_mm, 1.0 + 0.18 * u[11], 1.0);
            } else { mul(&mut s.length_mm, len(u[14]), 5.0); }
        }
    }
    for n in &mut c.exhaust.nodes { if let ExNodeKind::Chamber { volume_l } = &mut n.kind { mul(volume_l, (0.35 * u[13]).exp(), 0.1); } }
    c.operating.friction_scale = r(c.operating.friction_scale, (c.operating.friction_scale + 0.12 * u[12]).clamp(0.85, 1.15), 0.01);
    if c.intake.layout == IntakeLayout::Plenum { mul(&mut c.intake.throttle_d_mm, 1.0 + 0.12 * u[17], 1.0); }
    if let Some(q) = &mut c.fueling.carburetor { mul(&mut q.main_jet_mm, 1.0 + 0.15 * u[19], 0.01); }
    c
}
fn sq(x: f64) -> f64 { x * x }
struct Sum { loss: f64, txt: String }
fn score(c: &EngineConfig, v: &[DynoPoint], u: &[f64]) -> Sum {
    let r = c.reference.as_ref().unwrap();
    let t: Vec<f64> = v.iter().map(|p| p.torque_nm / r.torque_nm).collect();
    let w: Vec<f64> = v.iter().map(|p| p.power_kw / r.power_kw).collect();
    let mx = |x: &[f64], f: &dyn Fn(f64) -> bool| v.iter().zip(x).filter(|(p, _)| f(p.rpm)).map(|(_, y)| *y).fold(0.0, f64::max);
    let (tm, pm) = (mx(&t, &|_| true), mx(&w, &|_| true));
    let at = |x: &[f64], rpm: f64| v.iter().zip(x).min_by(|a, b| (a.0.rpm - rpm).abs().total_cmp(&(b.0.rpm - rpm).abs())).map(|a| *a.1).unwrap();
    let (tt, pp) = (at(&t, r.torque_rpm), at(&w, r.power_rpm));
    let near = |rpm: f64, r0: f64| (rpm / r0 - 1.0).abs() <= 0.10;
    let ft = mx(&t, &|x| !near(x, r.torque_rpm)) - mx(&t, &|x| near(x, r.torque_rpm));
    let fp = mx(&w, &|x| !near(x, r.power_rpm)) - mx(&w, &|x| near(x, r.power_rpm));
    let relu = |x: f64| x.max(0.0);
    let mut l = sq((tm - 1.0) / 0.025) + sq((pm - 1.0) / 0.025) + sq(relu(0.98 - tt) / 0.03) + sq((pp - 1.0) / 0.04) + sq(relu(ft + 0.004) / 0.02) + sq(relu(fp + 0.004) / 0.02);
    let mut hole = 0.0f64;
    for i in 1..t.len() - 1 {
        let a = t[..i].iter().copied().fold(0.0, f64::max); let b = t[i + 1..].iter().copied().fold(0.0, f64::max);
        let h = (a.min(b) - t[i]) / a.min(b).max(0.1); hole = hole.max(h); l += 0.6 * sq(relu(h - 0.06) / 0.05);
    }
    for (p, t) in v.iter().zip(&t) { if p.rpm > 0.28 * c.operating.redline_rpm { l += 0.3 * sq(relu(0.70 * tm - t) / 0.05); }
        l += 0.2 * sq(relu(p.egt_k - 1250.0) / 15.0); if !p.converged { l += 1.0; }
        // melange de pleine charge : ne pas acheter une puissance avec une richesse fausse
        l += 0.3 * sq(relu((p.lambda - 0.90).abs() - 0.05) / 0.03); }
    let db = v.iter().map(|p| p.sound_exhaust_db).fold(0.0, f64::max);
    if silenced(c) { l += 0.3 * sq(relu(db - 114.0) / 2.0); }
    l += 0.25 * u.iter().map(|x| x * x + 30.0 * sq(relu(x.abs() - 1.0))).sum::<f64>();
    Sum { loss: l, txt: format!("T {:+.1}% pt {:+.1}% P {:+.1}% pt {:+.1}% dT {:.3} dP {:.3} trou {:.0}% dB {:.1}", (tm - 1.0) * 100.0, (tt - 1.0) * 100.0, (pm - 1.0) * 100.0, (pp - 1.0) * 100.0, ft, fp, hole * 100.0, db) }
}
fn eval(b: &EngineConfig, pop: &[Vec<f64>], n: usize, lock: &[bool], cam: f64) -> Vec<Sum> {
    let cs: Vec<_> = pop.iter().map(|u| apply(b, u, lock, cam)).collect();
    let g = grid(b, n);
    let m = g.len();
    let mut it = parallel(cs.len() * m, |k| dyno_point(&cs[k / m], g[m - 1 - k % m], 1.0, 1)).into_iter();
    cs.iter().zip(pop).map(|(c, u)| {
        let mut v: Vec<DynoPoint> = it.by_ref().take(m).flatten().collect();
        v.reverse();
        if v.len() < m { Sum { loss: 1e6, txt: "echec".into() } } else { score(c, &v, u) }
    }).collect()
}
struct Rng(u64);
impl Rng { fn u(&mut self) -> f64 { self.0 ^= self.0 << 13; self.0 ^= self.0 >> 7; self.0 ^= self.0 << 17; (self.0 >> 11) as f64 / (1u64 << 53) as f64 }
    fn g(&mut self) -> f64 { (-2.0 * self.u().max(1e-300).ln()).sqrt() * (6.283185307179586 * self.u()).cos() } }

pub fn calibrate(b: &EngineConfig, o: &HashMap<String, String>) -> Result<(), String> {
    if b.reference.is_none() { return Err("pas de performances de référence dans ce fichier".into()); }
    let get = |k: &str, d: f64| o.get(k).and_then(|s| s.parse::<f64>().ok()).unwrap_or(d);
    let (gens, np, cam, sigma) = (get("generations", 16.0) as usize, get("points", 12.0) as usize, get("cam-scale", 1.0), get("sigma", 0.4));
    let locked: Vec<&str> = o.get("lock").map(|s| s.split(',').collect()).unwrap_or_default();
    if let Some(x) = locked.iter().find(|x| !NAMES.contains(x)) { return Err(format!("variable inconnue : {x} (possibles : {})", NAMES.join(", "))); }
    let lock: Vec<bool> = NAMES.iter().map(|n| locked.contains(n)).collect();
    let n = N; let lam = 14; let mu = 7;
    let w: Vec<f64> = { let r: Vec<f64> = (0..mu).map(|i| (mu as f64 + 0.5).ln() - (i as f64 + 1.0).ln()).collect(); let s: f64 = r.iter().sum(); r.iter().map(|x| x / s).collect() };
    let mueff = 1.0 / w.iter().map(|x| x * x).sum::<f64>(); let nf = n as f64;
    let cc = (4.0 + mueff / nf) / (nf + 4.0 + 2.0 * mueff / nf); let cs = (mueff + 2.0) / (nf + mueff + 5.0);
    // sep-CMA : matrice diagonale, apprentissage accelere
    let sepf = (nf + 2.0) / 3.0;
    let c1 = sepf * 2.0 / ((nf + 1.3).powi(2) + mueff); let cmu = (sepf * 2.0 * (mueff - 2.0 + 1.0 / mueff) / ((nf + 2.0).powi(2) + mueff)).min(0.9 - c1);
    let ds = 1.0 + cs; let chi = nf.sqrt() * (1.0 - 1.0 / (4.0 * nf) + 1.0 / (21.0 * nf * nf));
    let mut m = vec![0.0; n];
    
    let (mut c, mut pc, mut ps, mut sig) = (vec![1.0f64; n], vec![0.0; n], vec![0.0; n], sigma);
    let mut rng = Rng(0x1234567 ^ b.id.bytes().fold(7u64, |h, x| h.wrapping_mul(131).wrapping_add(x as u64)));
    for _ in 0..10 { rng.u(); }
    let (mut best, mut bu, mut bt) = (f64::INFINITY, m.clone(), String::new());
    for g in 0..gens {
        let z: Vec<Vec<f64>> = (0..lam).map(|k| (0..n).map(|_| if g == 0 && k == 0 { 0.0 } else { rng.g() }).collect()).collect();
        let pop: Vec<Vec<f64>> = z.iter().map(|z| (0..n).map(|i| m[i] + sig * c[i].sqrt() * z[i]).collect()).collect();
        let s = eval(b, &pop, np, &lock, cam);
        if g == 0 { println!("{} depart {:.1} {}", b.id, s[0].loss, s[0].txt); }
        let mut ix: Vec<usize> = (0..lam).collect(); ix.sort_by(|&a, &b| s[a].loss.total_cmp(&s[b].loss));
        if s[ix[0]].loss < best { best = s[ix[0]].loss; bu = pop[ix[0]].iter().map(|x| x.clamp(-1.0, 1.0)).collect(); bt = s[ix[0]].txt.clone(); }
        let old = m.clone();
        for i in 0..n { m[i] = (0..mu).map(|k| w[k] * pop[ix[k]][i]).sum::<f64>().clamp(-1.1, 1.1); }
        for i in 0..n { let y = (m[i] - old[i]) / sig; ps[i] = (1.0 - cs) * ps[i] + (cs * (2.0 - cs) * mueff).sqrt() * y / c[i].sqrt(); pc[i] = (1.0 - cc) * pc[i] + (cc * (2.0 - cc) * mueff).sqrt() * y;
            let r: f64 = (0..mu).map(|k| w[k] * c[i] * z[ix[k]][i] * z[ix[k]][i]).sum(); c[i] = (1.0 - c1 - cmu) * c[i] + c1 * pc[i] * pc[i] + cmu * r; }
        sig *= ((cs / ds) * (ps.iter().map(|x| x * x).sum::<f64>().sqrt() / chi - 1.0)).exp(); sig = sig.min(0.6);
        if best < 2.2 { break; }
    }
    println!("{} FIN {:.1} {}\n   {}", b.id, best, bt, NAMES.iter().zip(&bu).zip(&lock).filter(|x| !*x.1).map(|((n, x), _)| format!("{n}{x:+.2}")).collect::<Vec<_>>().join(" "));
    let out = o.get("out").cloned().unwrap_or(format!("{}-calage.json", b.id));
    std::fs::write(&out, serde_json::to_string_pretty(&apply(b, &bu, &lock, cam)).map_err(|e| e.to_string())?).map_err(|e| format!("{out} : {e}"))
}
