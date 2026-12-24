//! Du debit simule au son.
//!
//! Chaque orifice reel (sorties d'echappement, bouches d'admission) rayonne comme un monopole :
//!     p(r, t) = rho0 / (4 pi r) dQ/dt,   Q = u A = debit volumique calcule par le reseau de gaz.
//! La section finie de l'orifice (piston de rayon a) attenue les aigus hors de l'axe : 2 J1(x)/x,
//! x = k a sin(angle). S'y ajoute le bruit d'ecoulement, large bande, dont la puissance suit la vitesse
//! simulee (dipole U^6 + quadripole U^8) et dont le spectre suit le nombre de Strouhal, puis un bruit de
//! structure excite par les evenements mecaniques simules. Rien n'est cale sur le regime.
use crate::config::{EngineConfig, ExSource};
use crate::engine::{Controls, Engine};
use crate::network::Network;
use std::f64::consts::PI;

pub const C0: f64 = 343.0;
/// Position d'ecoute : angle par rapport a l'axe des sorties (norme de bruit au point fixe : 45 deg).
pub const LISTEN_ANGLE_SIN: f64 = 0.7071;
/// Rendement acoustique du bruit d'ecoulement. Quadripole (jet libre) : 3e-5 a 1e-4 ; dipole (levre,
/// garnissage) : 1e-6 a 1e-5 selon la turbulence.
const K_QUAD: f64 = 5e-5;
const K_DIPOLE: f64 = 4e-6;
/// Ecoulement entrant (bouche d'admission) : pas de jet, seulement le bruit de pavillon et de papillon.
const K_INFLOW: f64 = 1.5e-6;
const STROUHAL: f64 = 0.2;
/// Niveau de reference : cette pression efficace a 1 m donne `RMS_REF` en sortie.
const P_REF_1M: f64 = 6.3; // 110 dB
const RMS_REF: f64 = 0.16;

/// Position d'un orifice (m) : x = cote (gauche < 0), y = eloignement supplementaire pour l'auditeur place derriere.
#[derive(Clone, Copy, Debug)]
pub struct SourcePos { pub x: f64, pub y: f64 }

/// Eloignement supplementaire du moteur (admission, structure) pour l'auditeur place derriere : voiture ou moto.
fn engine_offset(cfg: &EngineConfig) -> f64 { if cfg.displacement_m3() > 1.6e-3 { 2.5 } else { 0.9 } }

/// Emplacement des orifices : une sortie d'echappement est du cote des cylindres qui l'alimentent.
pub fn source_positions(cfg: &EngineConfig, net: &Network) -> Vec<SourcePos> {
    let outs = net.outlets();
    let ex = &cfg.exhaust;
    let ids: Vec<&str> = ex.nodes.iter().map(|n| n.id.as_str()).collect();
    let find = |s: &str| ids.iter().position(|x| *x == s);
    // angle moyen des bancs en amont de chaque noeud (propagation dans le sens des conduits)
    let nn = ids.len();
    let mut w = vec![(0.0f64, 0.0f64); nn];
    for (c, y) in cfg.cylinders.iter().enumerate() {
        let a = (cfg.banks[y.bank].angle_deg + 180.0).rem_euclid(360.0) - 180.0;
        let mut seen = vec![false; nn];
        let mut stack: Vec<usize> = ex.pipes.iter().filter(|p| p.from == ExSource::Cylinder(c)).filter_map(|p| find(&p.to)).collect();
        while let Some(k) = stack.pop() {
            if seen[k] { continue; }
            seen[k] = true;
            w[k].0 += a.to_radians().sin();
            w[k].1 += 1.0;
            for p in &ex.pipes { if matches!(&p.from, ExSource::Node(s) if s == ids[k]) { stack.extend(find(&p.to)); } }
        }
    }
    let n_ex = outs.iter().filter(|o| o.family == "echappement").count();
    let n_in = outs.len() - n_ex;
    let side: Vec<f64> = outs.iter().map(|o| {
        let id = o.id.trim_start_matches("ex:out:");
        find(id).or_else(|| id.split(':').next().and_then(find)).map_or(0.0, |k| if w[k].1 > 0.0 { w[k].0 / w[k].1 } else { 0.0 })
    }).collect();
    let spread = side[..n_ex].iter().any(|s| s.abs() > 0.05) && {
        let (a, b) = side[..n_ex].iter().fold((9.0f64, -9.0f64), |m, &s| (m.0.min(s), m.1.max(s)));
        b - a > 0.05
    };
    let big = cfg.displacement_m3() > 1.6e-3;
    let half = if big { 0.55 } else { 0.18 };
    let mut out = Vec::with_capacity(outs.len());
    let (mut left, mut right) = (0.0, 0.0);
    for k in 0..outs.len() {
        if k < n_ex {
            let x = if n_ex == 1 { 0.0 }
                else if spread && side[k].abs() > 0.02 {
                    // plusieurs sorties du meme cote : cote a cote
                    let s = side[k].signum();
                    let r: &mut f64 = if s < 0.0 { &mut left } else { &mut right };
                    let x = s * (half + 0.10 * *r);
                    *r += 1.0;
                    x
                } else { half * (2.0 * k as f64 / (n_ex - 1) as f64 - 1.0) };
            out.push(SourcePos { x, y: 0.0 });
        } else {
            let j = (k - n_ex) as f64;
            let x = if n_in > 1 { 0.25 * (2.0 * j / (n_in - 1) as f64 - 1.0) } else { 0.0 };
            out.push(SourcePos { x, y: engine_offset(cfg) });
        }
    }
    out
}

/// Pression quadratique moyenne (Pa^2) du bruit d'ecoulement a 1 m, pour une vitesse `u` (> 0 : sortante).
#[inline]
pub fn flow_noise_p2(u: f64, rho: f64, area: f64, exhaust: bool, rho0: f64) -> f64 {
    let v = u.abs().min(600.0);
    let u2 = v * v;
    let m2 = u2 / (C0 * C0);
    // W = rho U^3 A (Kd M^3 + Kq M^5)
    let k = if exhaust && u > 0.0 { K_DIPOLE * m2 * m2.sqrt() + K_QUAD * m2 * m2 * m2.sqrt() } else { K_INFLOW * m2 * m2.sqrt() };
    rho0 * C0 / (4.0 * PI) * k * rho * u2 * v * area
}

/// Attenuation de directivite d'un piston de rayon a (amplitude), hors axe.
pub fn directivity(freq: f64, radius: f64) -> f64 {
    let fc = directivity_corner(radius);
    1.0 / (1.0 + (freq / fc).powi(2)) // equivalent du filtre temporel a deux poles
}
/// Deux poles reels egaux : -3 dB en x = 1,616 (|2 J1(x)/x| = 0,707) -> pole a 1,616/0,644.
fn directivity_corner(radius: f64) -> f64 { 1.616 / 0.644 * C0 / (2.0 * PI * radius.max(0.004) * LISTEN_ANGLE_SIN) }

struct Source {
    exhaust: bool,
    area: f64,
    q: f64,
    primed: bool,
    lp: [f64; 2],
    k_lp: f64,
    // bruit d'ecoulement
    p2: f64,
    u: f64,
    n_lp: f64,
    n_hp: f64,
    rng: u64,
    delay: Vec<f32>,
    dl: usize,
    dr: usize,
    gl: f32,
    gr: f32,
}

/// Mode de structure (carter / bloc) : biquad passe-bande.
#[derive(Clone, Copy, Default)]
struct Mode { b: f64, a1: f64, a2: f64, x1: f64, x2: f64, y1: f64, y2: f64, g: f64 }
impl Mode {
    fn new(f: f64, q: f64, g: f64, fs: f64) -> Mode {
        let w = 2.0 * PI * (f / fs).min(0.45);
        let al = w.sin() / (2.0 * q);
        Mode { b: al / (1.0 + al), a1: -2.0 * w.cos() / (1.0 + al), a2: (1.0 - al) / (1.0 + al), g, ..Default::default() }
    }
    #[inline]
    fn run(&mut self, x: f64) -> f64 {
        let y = self.b * (x - self.x2) - self.a1 * self.y1 - self.a2 * self.y2 + 1e-24;
        self.x2 = self.x1; self.x1 = x; self.y2 = self.y1; self.y1 = y;
        y * self.g
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Mix { pub exhaust: f64, pub intake: f64, pub mechanical: f64, pub distance: f64 }
impl Default for Mix { fn default() -> Self { Mix { exhaust: 1.0, intake: 0.6, mechanical: 0.35, distance: 3.0 } } }

/// Ce que rend un pas, en pascals a 1 m (avant distance, gain et limiteur).
#[derive(Clone, Copy, Debug, Default)]
pub struct Radiated { pub exhaust: f64, pub intake: f64, pub mechanical: f64 }

/// Participation de chaque cylindre aux trois modes de structure.
/// Le bloc n'est pas excite en un point unique : la force du cylindre i entre a sa place le long du vilebrequin,
/// avec le poids phi_m(x_i) = 1/racine(2) + cos(m pi x) (reponse locale de la chemise + deformee du bloc), normalise
/// a 1 en moyenne quadratique. Masse modale ~ n et surface rayonnante ~ n : pression par cylindre ~ 1/racine(n).
/// Le niveau ne croit donc pas avec le nombre de cylindres et les demi-ordres naissent de la position.
fn mode_shapes(cfg: &EngineConfig) -> Vec<[f64; 3]> {
    let n = cfg.cylinders.len();
    let mut w = vec![[1.0; 3]; n];
    for (i, y) in cfg.cylinders.iter().enumerate() {
        let nb = cfg.cylinders.iter().filter(|c| c.bank == y.bank).count();
        let k = cfg.cylinders[..i].iter().filter(|c| c.bank == y.bank).count();
        if nb > 1 {
            let x = k as f64 / (nb - 1) as f64;
            for (m, v) in w[i].iter_mut().enumerate() { *v = 0.5f64.sqrt() + ((m + 1) as f64 * PI * x).cos(); }
        }
    }
    for m in 0..3 {
        let e: f64 = w.iter().map(|v| v[m] * v[m]).sum();
        for v in &mut w { v[m] /= e.sqrt(); } // rms 1, puis 1/racine(n)
    }
    w
}

pub struct Sound {
    src: Vec<Source>,
    modes: [Mode; 3],
    /// participation de chaque cylindre a chaque mode (voir `mode_shapes`)
    shape: Vec<[f64; 3]>,
    /// distance du bloc, comme les bouches d'admission
    g_mech: f64,
    /// par cylindre : (p, section admission, section echappement, theta local) au pas precedent
    before: Vec<[f64; 4]>,
    /// chocs en cours : (age en pas, impulsion, cylindre)
    shocks: Vec<(f64, f64, usize)>,
    fs: f64,
    rho0: f64,
    pub mix: Mix,
    cur: Mix,
    pos: usize,
    hp: [[f64; 4]; 2],
    hp_c: [f64; 5],
    level: f64,
    agc: f64,
    k_level: f64,
    pub last: Radiated,
}

const RING: usize = 4096;

impl Sound {
    pub fn new(e: &Engine, fs: f64) -> Sound {
        let pos = source_positions(&e.cfg, &e.net);
        let outs = e.net.outlets();
        // deux micros a 3 m derriere, ecartes de 0,6 m
        let mic = [(-0.3, 3.0), (0.3, 3.0)];
        let d: Vec<[f64; 2]> = pos.iter().map(|p| mic.map(|m| ((p.x - m.0).powi(2) + (p.y + m.1).powi(2)).sqrt())).collect();
        let dmin = d.iter().flatten().copied().fold(f64::INFINITY, f64::min);
        let ring = RING * (1 + (fs / 100_000.0) as usize);
        let src = outs.iter().zip(&d).enumerate().map(|(k, (o, d))| {
            let a = 0.5 * o.diameter_m;
            // panoramique modere : l'ombre de la caisse et l'orientation accentuent l'ecart d'intensite
            let pan = (pos[k].x / 0.6).clamp(-1.0, 1.0) * 0.45;
            Source {
                exhaust: o.family == "echappement", area: o.area_m2, q: 0.0, primed: false, lp: [0.0; 2],
                k_lp: 1.0 - (-2.0 * PI * directivity_corner(a) / fs).exp(),
                p2: 0.0, u: 0.0, n_lp: 0.0, n_hp: 0.0, rng: 0x9E37_79B9_7F4A_7C15u64.wrapping_mul(2 * k as u64 + 3),
                delay: vec![0.0; ring],
                dl: (((d[0] - dmin) / C0 * fs) as usize).min(ring - 1), dr: (((d[1] - dmin) / C0 * fs) as usize).min(ring - 1),
                gl: ((1.0 - pan) * 3.0 / d[0].max(1.0)) as f32, gr: ((1.0 + pan) * 3.0 / d[1].max(1.0)) as f32,
            }
        }).collect();
        // modes de flexion de la jupe de bloc : frequence ~ 1/taille
        let f1 = 1150.0 * (0.090 / (e.cfg.bore_mm * 1e-3)).clamp(0.4, 2.5);
        let w = 2.0 * PI * 16.0 / fs; // passe-haut Butterworth 16 Hz
        let al = w.sin() / 2f64.sqrt();
        let (c, a0) = (w.cos(), 1.0 + al);
        Sound {
            src, modes: [Mode::new(f1, 5.0, 1.0, fs), Mode::new(1.72 * f1, 6.0, 0.8, fs), Mode::new(2.9 * f1, 6.0, 0.5, fs)],
            shape: mode_shapes(&e.cfg), g_mech: 3.0 / (3.0 + engine_offset(&e.cfg)), before: e.boundaries().iter().enumerate().map(|(i, b)| [0.0, b.area_in, b.area_ex, e.theta_local(i)]).collect(),
            shocks: Vec::with_capacity(64), fs, rho0: e.ambient_density(), mix: Mix::default(), cur: Mix::default(), pos: 0,
            hp: [[0.0; 4]; 2], hp_c: [(1.0 + c) / 2.0 / a0, -(1.0 + c) / a0, (1.0 + c) / 2.0 / a0, -2.0 * c / a0, (1.0 - al) / a0],
            level: 0.1 * P_REF_1M * P_REF_1M, agc: 1.0, k_level: 1.0 / (2.5 * fs), last: Radiated::default(),
        }
    }

    /// Un echantillon stereo, a appeler apres chaque `Engine::step`.
    #[inline]
    pub fn sample(&mut self, e: &Engine) -> (f32, f32) {
        let fs = self.fs;
        let k = 0.002 * 48_000.0 / fs;
        self.cur.exhaust += (self.mix.exhaust - self.cur.exhaust) * k;
        self.cur.intake += (self.mix.intake - self.cur.intake) * k;
        self.cur.mechanical += (self.mix.mechanical - self.cur.mechanical) * k;
        self.cur.distance += (self.mix.distance - self.cur.distance) * k;
        let mono = self.rho0 / (4.0 * PI) * fs;
        let (mut l, mut r) = (0.0f64, 0.0f64);
        let mut out = Radiated::default();
        for (i, s) in self.src.iter_mut().enumerate() {
            let f = e.net.outlet_flow(i);
            let q = f.u * s.area;
            let dq = if s.primed { q - s.q } else { 0.0 };
            s.primed = true;
            s.q = q;
            s.lp[0] += (mono * dq - s.lp[0]) * s.k_lp;
            s.lp[1] += (s.lp[0] - s.lp[1]) * s.k_lp;
            // turbulence : la vitesse instantanee, avec un temps d'etablissement de quelques D/U
            let p2 = flow_noise_p2(f.u, f.rho, s.area, s.exhaust, self.rho0);
            s.p2 += (p2 - s.p2) * (1.0 / (0.0008 * fs)).min(1.0);
            s.u += (f.u.abs() - s.u) * (1.0 / (0.0008 * fs)).min(1.0);
            s.rng ^= s.rng << 13; s.rng ^= s.rng >> 7; s.rng ^= s.rng << 17;
            let white = (s.rng >> 12) as f64 * (2.0 / (1u64 << 52) as f64) - 1.0; // variance 1/3
            let d = (s.area * 4.0 / PI).sqrt();
            let fp = (STROUHAL * s.u / d).clamp(60.0, 0.2 * fs);
            let a = (2.0 * PI * fp / fs).min(0.9);
            s.n_lp += (white - s.n_lp) * a;
            s.n_hp += (s.n_lp - s.n_hp) * a;
            // variance de bruit blanc a travers passe-bas + passe-haut du premier ordre : pi fp / (2 fs)
            let noise = (s.n_lp - s.n_hp) * (3.0 * s.p2 * 2.0 * fs / (PI * fp)).sqrt();
            let p = s.lp[1] + noise;
            if s.exhaust { out.exhaust += p } else { out.intake += p }
            let g = if s.exhaust { self.cur.exhaust } else { self.cur.intake };
            let n = s.delay.len();
            let at = self.pos % n;
            s.delay[at] = (p * g) as f32;
            l += (s.delay[(at + n - s.dl) % n] * s.gl) as f64;
            r += (s.delay[(at + n - s.dr) % n] * s.gr) as f64;
        }
        self.pos = self.pos.wrapping_add(1);
        // structure : dp/dt des cylindres + chocs (N.s -> N : / dt)
        let ev = &e.events;
        let mut f = [0.0f64; 3];
        // chocs du pas, dans l'ordre ou le moteur les emet : soupapes par cylindre, puis pistons
        let mut who = [0usize; 4];
        let mut k = 0;
        for (i, b) in e.boundaries().iter().enumerate() {
            let old = &mut self.before[i];
            for hit in [old[1] > 0.0 && b.area_in == 0.0, old[2] > 0.0 && b.area_ex == 0.0] {
                if hit { who[k.min(3)] = i; k += 1; }
            }
            old[1] = b.area_in;
            old[2] = b.area_ex;
        }
        for (i, old) in self.before.iter_mut().enumerate() {
            let (p, th) = (e.cyl[i].p(), e.theta_local(i));
            if old[3] < 360.0 && th >= 360.0 && th - old[3] < 180.0 { who[k.min(3)] = i; k += 1; }
            old[3] = th;
            let dp = if old[0] > 0.0 { (p - old[0]) * fs * 4.0e-9 } else { 0.0 }; // Pa/s
            old[0] = p;
            for (x, w) in f.iter_mut().zip(&self.shape[i]) { *x += dp * w; }
        }
        for (j, &(at, imp)) in ev.shocks[..ev.n_shocks].iter().enumerate() { self.shocks.push((2.0 - at, imp, who[j])); }
        // contact de Hertz : impulsion en cosinus sureleve de ~0,3 ms, echantillonnee a sa phase exacte
        let w = CONTACT_S * fs;
        let shape = &self.shape;
        self.shocks.retain_mut(|s| {
            if s.0 < w {
                let hit = s.1 / w * (1.0 - (2.0 * PI * s.0 / w).cos()) * fs * 1.0e-2;
                for (x, g) in f.iter_mut().zip(&shape[s.2]) { *x += hit * g; }
            }
            s.0 += 1.0;
            s.0 < w
        });
        let m = self.modes.iter_mut().zip(f).map(|(m, x)| m.run(x)).sum::<f64>() + e.net.turbo().map_or(0.0, |t| t.whine());
        out.mechanical = m;
        self.last = out;
        let m = m * self.cur.mechanical * self.g_mech;
        l += m;
        r += m;

        // gain automatique lent, compression 2:1 bornee a [-28, +9] dB, sur le niveau a 1 m
        let p2 = 0.5 * (l * l + r * r);
        self.level += (p2.min(1e6) - self.level) * self.k_level;
        if self.pos & 63 == 0 {
            let db = -5.0 * (self.level.max(1e-9) / (P_REF_1M * P_REF_1M)).log10();
            self.agc = 10f64.powf(db.clamp(-28.0, 9.0) / 20.0);
        }
        let g = RMS_REF / P_REF_1M * self.agc * 3.0 / self.cur.distance.clamp(1.0, 200.0);
        (limit(self.high_pass(0, l * g)) as f32, limit(self.high_pass(1, r * g)) as f32)
    }

    #[inline]
    fn high_pass(&mut self, ch: usize, x: f64) -> f64 {
        let c = &self.hp_c;
        let s = &mut self.hp[ch];
        let y = c[0] * x + c[1] * s[0] + c[2] * s[1] - c[3] * s[2] - c[4] * s[3] + 1e-24;
        *s = [x, s[0], y, s[2]];
        y
    }
}

/// Duree d'un contact soupape/siege ou piston/chemise.
const CONTACT_S: f64 = 0.3e-3;

/// Limiteur doux : lineaire sous 0,6, asymptote a 0,98.
#[inline]
fn limit(x: f64) -> f64 {
    let a = x.abs();
    if a <= 0.6 { return x; }
    let y = 0.6 + 0.38 * ((a - 0.6) / 0.38).tanh();
    if x < 0.0 { -y } else { y }
}

/// Moteur + son : ce que pilote l'interface en direct.
pub struct LiveSim {
    pub engine: Engine,
    pub sound: Sound,
    dx: f64,
    fs: f64,
    /// Reconstructions apres un etat non fini (0 attendu).
    pub faults: u32,
    check: u32,
}

impl LiveSim {
    pub fn new(cfg: &EngineConfig, fs: f64, dx: f64) -> Result<LiveSim, String> {
        let engine = Engine::new(cfg, fs, dx)?;
        let sound = Sound::new(&engine, fs);
        Ok(LiveSim { engine, sound, dx, fs, faults: 0, check: 0 })
    }
    #[inline]
    pub fn sample(&mut self) -> (f32, f32) {
        self.engine.step();
        let s = self.sound.sample(&self.engine);
        self.check += 1;
        if self.check >= 256 {
            self.check = 0;
            if !self.engine.healthy() || !s.0.is_finite() || !s.1.is_finite() { self.recover(); return (0.0, 0.0); }
        }
        if s.0.is_finite() && s.1.is_finite() { s } else { (0.0, 0.0) }
    }
    fn recover(&mut self) {
        self.faults += 1;
        let (ctl, mix, rpm) = (self.engine.ctl, self.sound.mix, self.engine.rpm());
        let dead: Vec<bool> = self.engine.cyl.iter().map(|c| c.dead).collect();
        let cfg = self.engine.cfg.clone();
        if let Ok(mut e) = Engine::new(&cfg, self.fs, self.dx) {
            e.ctl = Controls { ..ctl };
            for (c, d) in e.cyl.iter_mut().zip(dead) { c.dead = d; }
            if rpm.is_finite() { e.set_rpm(rpm.clamp(0.0, cfg.operating.limiter_rpm)); }
            self.sound = Sound::new(&e, self.fs);
            self.sound.mix = mix;
            self.engine = e;
        }
    }
}
