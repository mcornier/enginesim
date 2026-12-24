//! Manoeuvres de conduite au point mort : lachers de gaz, coups de gaz, charge, demarrage.
//! Banc de mesure du calculateur (commande CLI `idle`, tests `ecu.rs`). Aucune physique ici : on ne touche
//! qu'aux commandes du conducteur (`Controls`) et on observe le regime.
use crate::config::EngineConfig;
use crate::engine::Engine;
use std::f64::consts::PI;

pub const FS: f64 = 48_000.0;
/// Duree d'observation du ralenti (s).
pub const IDLE_S: f64 = 20.0;

/// Lacher de gaz depuis un regime tenu.
#[derive(Clone, Copy, Debug, Default)]
pub struct Release {
    pub from: f64,
    /// Temps pour passer sous 1,10 fois le ralenti, allumage actif, puis allumage coupe (chute libre : le minimum
    /// physique, inertie contre frottement et pompage).
    pub back: f64,
    pub coast: f64,
    /// Instant a partir duquel le regime reste a +/-15 % du ralenti.
    pub settled: f64,
    /// Plus long palier (regime constant a 6 % pres) au-dessus de 1,2 fois le ralenti, et son regime.
    pub plateau: f64,
    pub plateau_rpm: f64,
    /// Regime mini / ralenti dans les 6 s qui suivent.
    pub min: f64,
    pub stalled: bool,
}

/// Issue d'une manoeuvre : regime mini rapporte au ralenti, calage.
#[derive(Clone, Copy, Debug)]
pub struct Outcome { pub name: &'static str, pub min: f64, pub stalled: bool }

#[derive(Clone, Debug, Default)]
pub struct Report {
    pub started: f64,
    /// Ralenti sur `IDLE_S` secondes : moyen, mini et maxi (tr/min) apres stabilisation.
    pub idle: [f64; 3],
    /// Ecart type du regime (moyenne par cycle) au ralenti, rapporte a la consigne.
    pub idle_sd: f64,
    pub releases: Vec<Release>,
    pub outcomes: Vec<Outcome>,
}
impl Report {
    pub fn stalls(&self) -> usize { self.releases.iter().filter(|r| r.stalled).count() + self.outcomes.iter().filter(|o| o.stalled).count() }
}

/// Moteur + regime mini depuis la derniere remise a zero.
pub struct Driver { pub e: Engine, idle: f64, min: f64 }

impl Driver {
    pub fn new(cfg: &EngineConfig, dx: f64) -> Result<Driver, String> {
        Ok(Driver { e: Engine::new(cfg, FS, dx)?, idle: cfg.operating.idle_rpm, min: f64::INFINITY })
    }
    fn tick(&mut self) -> f64 { self.e.step(); let r = self.e.rpm_mean(); self.min = self.min.min(r); r }
    pub fn wait(&mut self, s: f64) { for _ in 0..(s * FS) as usize { self.tick(); } }
    /// Demarreur jusqu'a la prise ; renvoie la duree (NaN : ne demarre pas en 5 s).
    pub fn start(&mut self) -> f64 {
        self.e.ctl.starter = true;
        let mut t = f64::NAN;
        for i in 0..(5.0 * FS) as usize {
            if self.tick() > 0.75 * self.idle && i > 12_000 { t = i as f64 / FS; break; }
        }
        self.e.ctl.starter = false;
        t
    }
    fn gas(&mut self, open: f64, s: f64) { self.e.ctl.throttle = open; self.wait(s); }
    /// Ouvre jusqu'a `rpm` ou `limit` secondes.
    fn rev(&mut self, open: f64, rpm: f64, limit: f64) {
        self.e.ctl.throttle = open;
        for _ in 0..(limit * FS) as usize { if self.tick() > rpm { break; } }
    }
    /// Tient un regime au poignet pendant `s` secondes.
    fn hold(&mut self, rpm: f64, s: f64) {
        self.rev(0.25, 0.97 * rpm, 4.0);
        let mut i = 0.05;
        for k in 0..(s * FS) as usize {
            let r = self.tick();
            if k % 480 == 0 {
                let e = (rpm - r) / rpm;
                i = (i + 0.004 * e).clamp(0.0, 0.6);
                self.e.ctl.throttle = (i + 0.35 * e).clamp(0.0, 1.0);
            }
        }
    }
    fn stalled(&self) -> bool { self.e.rpm_mean() < 0.55 * self.idle || self.min < 0.30 * self.idle }
    fn observe(&mut self) { self.min = f64::INFINITY; }
    fn result(&self, name: &'static str) -> Outcome { Outcome { name, min: self.min / self.idle, stalled: self.stalled() } }
}

/// Chute libre depuis le plus haut point, allumage coupe : temps jusqu'a 1,1 x ralenti depuis chaque regime.
fn coast(cfg: &EngineConfig, dx: f64, points: &[f64]) -> Result<Vec<f64>, String> {
    let mut d = Driver::new(cfg, dx)?;
    d.start();
    d.wait(1.0);
    d.hold(points.iter().cloned().fold(0.0, f64::max), 0.7);
    d.e.ctl.throttle = 0.0;
    d.e.ctl.ignition = false;
    let mut at = vec![f64::NAN; points.len()];
    for i in 0..(8.0 * FS) as usize {
        let r = d.tick();
        for (a, p) in at.iter_mut().zip(points) { if a.is_nan() && r < *p { *a = i as f64 / FS; } }
        if r < 1.10 * cfg.operating.idle_rpm { return Ok(at.into_iter().map(|a| i as f64 / FS - a).collect()); }
    }
    Ok(vec![f64::NAN; points.len()])
}

/// Lachers successifs depuis chaque regime tenu, suivis pendant 5 s.
pub fn releases(cfg: &EngineConfig, dx: f64, points: &[f64]) -> Result<Vec<Release>, String> {
    let free = coast(cfg, dx, points)?;
    let mut d = Driver::new(cfg, dx)?;
    d.start();
    d.wait(3.0);
    let mut out = Vec::new();
    for (&from, &coast) in points.iter().zip(&free) {
        if out.last().map_or(false, |r: &Release| r.stalled) { d = Driver::new(cfg, dx)?; d.start(); d.wait(3.0); }
        out.push(release(&mut d, from, coast));
    }
    Ok(out)
}

fn release(d: &mut Driver, from: f64, coast: f64) -> Release {
    let idle = d.idle;
    let mut r = Release { from, coast, ..Default::default() };
    d.hold(from, 1.2);
    d.e.ctl.throttle = 0.0;
    d.observe();
    let mut curve = Vec::new();
    for i in 0..(5.0 * FS) as usize { let x = d.tick(); if i % 480 == 0 { curve.push(x); } }
    r.back = curve.iter().position(|&x| x < 1.10 * idle).map_or(f64::NAN, |k| k as f64 * 0.01);
    r.settled = curve.iter().rposition(|&x| (x / idle - 1.0).abs() > 0.15).map_or(0.0, |k| (k + 1) as f64 * 0.01);
    r.min = d.min / idle;
    r.stalled = d.stalled();
    // palier : la plus longue fenetre ou max/min < 1,06
    let mut a = 0;
    for b in 0..curve.len() {
        if curve[b] < 1.2 * idle { a = b + 1; continue; }
        while a < b {
            let (lo, hi) = curve[a..=b].iter().fold((f64::INFINITY, 0.0f64), |m, &x| (m.0.min(x), m.1.max(x)));
            if hi < 1.06 * lo { break; }
            a += 1;
        }
        let t = (b - a) as f64 * 0.01;
        if t > r.plateau { r.plateau = t; r.plateau_rpm = 0.5 * (curve[a] + curve[b]); }
    }
    r
}

/// Couple resistant equivalant a `bar` de PME (alternateur, embrayage qui leche...).
pub fn load_nm(cfg: &EngineConfig, bar: f64) -> f64 { bar * 1e5 * cfg.displacement_m3() / (4.0 * PI) }

/// Serie complete des manoeuvres a risque de calage.
pub fn stall_tests(cfg: &EngineConfig, dx: f64) -> Result<Vec<Outcome>, String> {
    let top = cfg.operating.limiter_rpm;
    let mut out = Vec::new();
    let mut warm = Driver::new(cfg, dx)?;
    warm.start();
    warm.wait(4.0);

    // coups de gaz brefs, de plus en plus grands
    warm.observe();
    for open in [0.15, 0.3, 0.6, 1.0, 1.0] { warm.gas(open, 0.12); warm.gas(0.0, 0.9); }
    warm.wait(2.0);
    out.push(warm.result("coups brefs"));

    // ouverture brutale en grand depuis le ralenti, relachee haut
    if warm.stalled() { warm = Driver::new(cfg, dx)?; warm.start(); warm.wait(4.0); }
    warm.observe();
    warm.rev(1.0, 0.8 * top, 3.0);
    warm.gas(0.0, 5.0);
    out.push(warm.result("ouverture brutale"));

    // lachers repetes : reprise pendant la chute
    if warm.stalled() { warm = Driver::new(cfg, dx)?; warm.start(); warm.wait(4.0); }
    warm.observe();
    for k in 0..6 { warm.rev(0.25, 0.45 * top, 0.7); warm.gas(0.0, 0.35 + 0.15 * k as f64); }
    warm.wait(2.5);
    out.push(warm.result("lachers repetes"));

    // charge legere au ralenti, puis lacher sous charge
    if warm.stalled() { warm = Driver::new(cfg, dx)?; warm.start(); warm.wait(4.0); }
    warm.observe();
    warm.e.ctl.brake_nm = load_nm(cfg, 0.3);
    warm.wait(2.5);
    warm.rev(0.3, 0.4 * top, 1.5);
    warm.gas(0.0, 3.0);
    out.push(warm.result("charge 0,3 bar"));

    // demarrage puis gaz immediats
    let mut d = Driver::new(cfg, dx)?;
    let t = d.start();
    d.observe();
    d.gas(0.4, 0.4);
    d.gas(0.0, 4.0);
    let mut o = d.result("demarrage + gaz");
    o.stalled |= t.is_nan();
    out.push(o);
    Ok(out)
}

/// Demarrage puis ralenti observe `IDLE_S` secondes : duree de demarrage, [moyen, mini, maxi], ecart type relatif.
pub fn idle(cfg: &EngineConfig, dx: f64) -> Result<(f64, [f64; 3], f64), String> {
    let mut d = Driver::new(cfg, dx)?;
    let started = d.start();
    d.wait(5.0);
    let (mut s, mut q, mut lo, mut hi, n) = (0.0, 0.0, f64::INFINITY, 0.0f64, IDLE_S * FS);
    for _ in 0..n as usize { let r = d.tick(); s += r / n; q += r * r / n; lo = lo.min(r); hi = hi.max(r); }
    Ok((started, [s, lo, hi], (q - s * s).max(0.0).sqrt() / d.idle))
}

/// Banc complet d'un moteur pour une maille.
pub fn report(cfg: &EngineConfig, dx: f64) -> Result<Report, String> {
    let (started, idle, idle_sd) = self::idle(cfg, dx)?;
    Ok(Report { started, idle, idle_sd, releases: releases(cfg, dx, &release_points(cfg))?, outcomes: stall_tests(cfg, dx)? })
}

/// 3000, 5000 tr/min (si le moteur y va) et 80 % du rupteur.
pub fn release_points(cfg: &EngineConfig) -> Vec<f64> {
    let top = 0.8 * cfg.operating.limiter_rpm;
    let mut v: Vec<f64> = [3000.0, 5000.0].into_iter().filter(|r| *r < 0.93 * top).collect();
    v.push(top);
    v
}
