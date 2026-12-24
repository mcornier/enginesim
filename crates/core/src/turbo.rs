//! Suralimentation : turbocompresseur (compresseur centrifuge, turbine radiale, arbre), regulation, EGR.
//!
//! Tout est quasi stationnaire a chaque pas de temps, entre des volumes 0D du reseau de gaz :
//!   boite a air -> [compresseur] -> volute -> echangeur (conduit 1D refroidi) -> plenum
//!   collecteur d'echappement (noeud `turbine_node`) -> [turbine // wastegate] -> sortie turbine
//! La turbine voit donc les bouffees d'echappement telles que le reseau les calcule, et le reseau aval ne
//! recoit que ce qui la traverse : c'est ce qui amortit le son. Rien n'est lu dans `reference`.
//!
//! Compresseur : courbe de charge adimensionnelle psi(phi) (forme de Moore-Greitzer a gauche du sommet,
//! parabole a droite, blocage au diametre d'entree), travail d'Euler avec glissement. La colonne d'air a une inertie :
//! le pompage apparait de lui-meme quand le point de fonctionnement passe a gauche du sommet.
use crate::config::{EngineConfig, ExNodeKind, IgnitionKind, Turbo as TurboCfg};
use crate::gas::R_GAS;
use crate::network::Graph;
use crate::valve::curve;
use std::f64::consts::PI;

const CP_AIR: f64 = 1004.5;
const K_AIR: f64 = 0.4 / 1.4;
const G_EX: f64 = 1.33;
const CP_EX: f64 = G_EX * R_GAS / (G_EX - 1.0);
const K_EX: f64 = (G_EX - 1.0) / G_EX;
/// Coefficients de debit (v = m/(rho1 pi/4 D2^2), rapporte a U2) au sommet de la courbe de charge et a charge nulle.
/// Petits compresseurs automobiles : pompage vers 0,035-0,05, meilleur rendement vers 0,07-0,09, blocage 0,13-0,16.
///
/// La limite de pompage se rapproche de l'axe a basse vitesse (Mach faible : diffuseur moins sensible) : sur les
/// champs publies, phi au pompage passe de ~0,025 a U2 = 200 m/s a ~0,045 vers 400 m/s.
#[inline(always)]
fn phi_peak(u: f64) -> f64 { (0.008 + 0.030 * u / 346.0).clamp(0.015, 0.060) }
const PHI_ZERO: f64 = 0.155;
/// Charge a debit nul / charge maximale.
const SHUTOFF: f64 = 0.70;
/// Travail d'Euler : facteur de glissement et inclinaison des pales (recul ~35 deg).
const SLIP: f64 = 0.80;
const BACKSWEEP: f64 = 1.3;
/// Recirculation a l'entree a faible debit : travail supplementaire (fraction de U2^2 a debit nul).
const RECIRC: f64 = 0.25;
/// Diametre d'entree (inducteur) / diametre de sortie, et contraction (pales, couche limite).
const INDUCER: f64 = 0.74;
const INDUCER_CD: f64 = 0.80;
/// Longueur de la colonne d'air entre l'entree et la volute (m).
const DUCT_L: f64 = 0.35;
/// Rapport de vitesses U/C0 de meilleur rendement d'une turbine radiale (0,60-0,70).
const BLADE_SPEED: f64 = 0.65;
/// Pertes de paliers lisses a la vitesse maxi, en fraction de la puissance de compression maximale.
const BEARING_LOSS: f64 = 0.05;
/// Pression rayonnee a 1 m par (rad/s)^2 (balourd residuel de quelques dizaines de mg.mm).
const WHINE: f64 = 1.8e-11;
/// Delai de l'actionneur (depression ou electrique), s.
const ACTUATOR: f64 = 0.08;

pub fn check(c: &EngineConfig) -> Result<(), String> {
    let Some(t) = &c.turbo else { return Ok(()) };
    let r = |what: &str, v: f64, lo: f64, hi: f64, unit: &str| {
        if v >= lo && v <= hi { Ok(()) } else { Err(format!("Turbo, {what} : {v} {unit} hors limites ({lo} à {hi} {unit}).")) }
    };
    r("roue de compresseur", t.compressor_wheel_mm, 20.0, 200.0, "mm")?;
    r("roue de turbine", t.turbine_wheel_mm, 20.0, 200.0, "mm")?;
    r("section de turbine", t.turbine_area_mm2, 10.0, 10_000.0, "mm²")?;
    if t.turbine_area_max_mm2 != 0.0 { r("section maximale de turbine", t.turbine_area_max_mm2, t.turbine_area_mm2, 20_000.0, "mm²")?; }
    r("diamètre de wastegate", t.wastegate_d_mm, 0.0, 100.0, "mm")?;
    r("rendement du compresseur", t.compressor_efficiency, 0.3, 0.88, "")?;
    r("rendement de la turbine", t.turbine_efficiency, 0.3, 0.88, "")?;
    r("inertie de l'arbre", t.inertia_kgm2, 1e-7, 1e-1, "kg.m²")?;
    r("vitesse maximale", t.max_speed_rpm, 20_000.0, 400_000.0, "tr/min")?;
    r("vitesse périphérique du compresseur", t.max_speed_rpm * PI / 60.0 * t.compressor_wheel_mm * 1e-3, 50.0, 700.0, "m/s")?;
    r("efficacité de l'échangeur", t.intercooler_efficiency, 0.0, 0.95, "")?;
    r("volume de l'échangeur", t.intercooler_volume_l, 0.0, 200.0, "L")?;
    r("perte de charge de l'échangeur", t.intercooler_drop_pa, 0.0, 60_000.0, "Pa")?;
    if t.boost_target.is_empty() { return Err("Turbo : la courbe de pression visée est vide.".into()); }
    crate::engine::check_curve("Turbo, pression visée", &t.boost_target, 0.0, 4.0)?;
    if c.cycle != crate::config::CycleKind::FourStroke { return Err("Turbo : la suralimentation n'est prise en charge que sur les moteurs 4 temps.".into()); }
    let Some(n) = c.exhaust.nodes.iter().find(|n| n.id == t.turbine_node) else {
        return Err(format!("Turbo : le nœud d'échappement « {} » (turbine) n'existe pas.", t.turbine_node));
    };
    if n.kind == ExNodeKind::Outlet { return Err("Turbo : la turbine ne peut pas être placée sur une sortie à l'air libre.".into()); }
    if !c.exhaust.pipes.iter().any(|p| matches!(&p.from, crate::config::ExSource::Node(s) if *s == t.turbine_node)) {
        return Err(format!("Turbo : aucun conduit ne part du nœud de turbine « {} ».", n.label));
    }
    Ok(())
}

/// Ce que l'interface affiche.
#[derive(Clone, Copy, Debug, Default)]
pub struct TurboState {
    pub rpm: f64,
    /// pressions et temperatures aux bornes, lissees (Pa, K)
    pub p1: f64, pub p2: f64, pub t2: f64, pub p3: f64, pub t3: f64, pub p4: f64,
    /// debit compresseur, turbine (kg/s), wastegate
    pub m_comp: f64, pub m_turb: f64, pub m_gate: f64,
    /// puissances lissees (W)
    pub w_comp: f64, pub w_turb: f64,
    pub eta_comp: f64, pub eta_turb: f64,
    /// 0 = aubages fermes / wastegate fermee, 1 = grand ouvert
    pub opening: f64,
    pub target_pa: f64,
    /// fraction du temps (lissee) a gauche de la limite de pompage, turbo en charge
    pub surge: f64,
}

/// Compresseur : charge isentropique et travail en J/kg pour (v, U2), v = vitesse debitante rapportee a la roue.
#[derive(Clone, Copy, Debug)]
struct Compressor { a2: f64, r2: f64, psi: f64, choke_flux: f64 }
impl Compressor {
    fn new(d2: f64, eta: f64) -> Self {
        let mut c = Compressor { a2: PI / 4.0 * d2 * d2, r2: 0.5 * d2, psi: 1.0, choke_flux: PI / 4.0 * (INDUCER * d2).powi(2) * INDUCER_CD * 0.0404 };
        // le rendement maxi demande fixe le niveau de la courbe de charge
        let best = (1..150).map(|k| { let f = 0.35 * k as f64; c.head(f, 350.0) / c.work(f, 350.0) }).fold(0.0, f64::max);
        c.psi = eta / best;
        c
    }
    fn head(&self, v: f64, u: f64) -> f64 {
        let pk = phi_peak(u);
        let vp = pk * u;
        if v >= vp {
            let w = PHI_ZERO / pk - 1.0;
            let d = (v / pk - u) / w;
            self.psi * (u * u - d * d)
        } else if v >= 0.0 {
            let x = v / vp.max(1e-9);
            self.psi * u * u * (SHUTOFF + (1.0 - SHUTOFF) * x * x * (3.0 - 2.0 * x))
        } else { self.psi * (SHUTOFF * u * u + 40.0 * v * v) }
    }
    fn work(&self, v: f64, u: f64) -> f64 {
        let x = (v.max(0.0) / (phi_peak(u) * u).max(1e-9)).min(1.0);
        u * (SLIP * u - BACKSWEEP * v.max(0.0)) + RECIRC * (1.0 - x) * (1.0 - x) * u * u
    }
    /// Pression de refoulement (Pa) au debit m.
    fn outlet(&self, m: f64, u: f64, p1: f64, t1: f64) -> f64 {
        let rho = p1 / (R_GAS * t1);
        let v = m / (rho * self.a2);
        // blocage sonique de l'entree : perte qui diverge au debit limite
        let mach = u / (1.4 * R_GAS * t1).sqrt();
        let s = (m / (self.choke_flux * p1 / t1.sqrt() * (1.0 + 0.12 * mach * mach))).clamp(0.0, 0.995);
        let s4 = s * s * s * s;
        let loss = 2.0e4 * s4 * s4 / (1.0 - s4 * s4) + 0.10 * (mach - 1.0).max(0.0).powi(2) * u * u;
        let h = self.head(v, u) - loss;
        p1 * (1.0 + h / (CP_AIR * t1)).max(0.2).powf(1.0 / K_AIR)
    }
}

pub struct Turbo {
    comp: Compressor,
    r_t: f64,
    area: (f64, f64),
    a_gate: f64,
    eta_t: f64,
    j: f64,
    bearing: f64,
    w_max: f64,
    omega: f64,
    m_c: f64,
    // regulation
    integral: f64,
    cmd: f64,
    x: f64,
    /// acceleration du banc : l'inertie ne change pas l'equilibre, seulement le temps pour l'atteindre
    pub inertia_scale: f64,
    /// decharge du compresseur (moteurs a papillon) : ouverture 0..1
    recirc: bool,
    dump: f64,
    pub state: TurboState,
    /// angle de l'arbre (rad), pour le bruit de balourd
    pub angle: f64,
}

/// Debit isentropique d'un orifice (kg/s) de l'amont vers l'aval, gaz d'indice g.
fn orifice(a: f64, pu: f64, tu: f64, pd: f64, g: f64) -> f64 {
    let pr = (pd / pu).clamp((2.0 / (g + 1.0)).powf(g / (g - 1.0)), 1.0);
    a * pu / (R_GAS * tu).sqrt() * (2.0 * g / (g - 1.0) * (pr.powf(2.0 / g) - pr.powf((g + 1.0) / g))).max(0.0).sqrt()
}

impl Turbo {
    pub fn new(cfg: &EngineConfig, t: &TurboCfg) -> Turbo {
        let comp = Compressor::new(t.compressor_wheel_mm * 1e-3, t.compressor_efficiency);
        let w_max = t.max_speed_rpm * PI / 30.0;
        let u = w_max * comp.r2;
        let p_comp = 1.18 * comp.a2 * 0.08 * u * comp.work(0.08 * u, u);
        let a1 = t.turbine_area_max_mm2.max(t.turbine_area_mm2) * 1e-6;
        Turbo {
            comp, r_t: 0.5e-3 * t.turbine_wheel_mm, area: (t.turbine_area_mm2 * 1e-6, a1), a_gate: PI / 4.0 * (t.wastegate_d_mm * 1e-3).powi(2) * 0.72,
            eta_t: t.turbine_efficiency, j: t.inertia_kgm2, bearing: BEARING_LOSS * p_comp / (w_max * w_max), w_max,
            omega: 0.0, m_c: 0.0, integral: 0.0, cmd: 0.0, x: 0.0, inertia_scale: 1.0,
            recirc: cfg.ignition_kind == IgnitionKind::Spark, dump: 0.0,
            state: TurboState { p1: cfg.operating.ambient_pa, p2: cfg.operating.ambient_pa, p3: cfg.operating.ambient_pa, p4: cfg.operating.ambient_pa,
                t2: cfg.operating.ambient_k, t3: cfg.operating.ambient_k, target_pa: cfg.operating.ambient_pa, ..Default::default() },
            angle: 0.0,
        }
    }
    fn variable(&self) -> bool { self.area.1 > 1.001 * self.area.0 }
    pub fn omega(&self) -> f64 { self.omega }
    pub fn set_speed(&mut self, rpm: f64) { self.omega = (rpm * PI / 30.0).clamp(0.0, self.w_max); }
    /// Sifflement synchrone de l'arbre (Pa a 1 m) : force de balourd residuel, en omega^2, transmise au carter.
    /// ~49 dB a 200 000 tr/min : audible au ralenti moteur qui retombe, masque en charge.
    pub fn whine(&self) -> f64 { WHINE * self.omega * self.omega * self.angle.sin() }
    pub fn max_speed(&self) -> f64 { self.w_max * 30.0 / PI }

    /// Regulation (toutes les ~1 ms) : PI sur la pression du plenum, borne par la vitesse d'arbre et la
    /// contre-pression. Commande : 0 = tout ferme ; 1 = aubages (ou wastegate) grands ouverts ; 2 = les deux.
    pub fn control(&mut self, h: f64, target_pa: f64, p_plenum: f64, p_ambient: f64) {
        let s = &mut self.state;
        s.target_pa = target_pa;
        let mut e = (p_plenum - target_pa) / p_ambient;
        e = e.max(6.0 * (self.omega / self.w_max - 0.97)); // survitesse
        e = e.max(0.5 * ((s.p3 - p_plenum) / p_ambient - 2.0)); // contre-pression excessive
        // garde au pompage : debit d'air mesure sous la limite du champ -> on ouvre, l'arbre ralentit
        let u = self.omega * self.comp.r2;
        if u > 150.0 { e = e.max(0.6 * (1.03 - s.m_comp * R_GAS * 298.0 / (s.p1 * self.comp.a2 * phi_peak(u) * u))); }
        let hi = if self.area.1 > 1.001 * self.area.0 && self.a_gate > 0.0 { 2.0 } else { 1.0 };
        self.integral = (self.integral + 2.5 * e.clamp(-0.3, 0.5) * h).clamp(0.0, hi);
        self.cmd = (self.integral + 1.2 * e).clamp(0.0, hi);
        self.x += (self.cmd - self.x) * (h / ACTUATOR).min(1.0);
        s.opening = self.x;
        // soupape de decharge : le papillon s'est referme devant l'air comprime
        let open = if self.recirc && s.p2 - p_plenum > 0.35 * p_ambient { 1.0 } else { 0.0 };
        self.dump += (open - self.dump) * (h / 0.02).min(1.0);
    }

    fn step(&mut self, dt: f64, at: &Nodes, intake: &mut Graph, exhaust: &mut Graph) {
        let (c1, c2) = (intake.chambers[at.inlet].res, intake.chambers[at.volute].res);
        let (c3, c4) = (exhaust.chambers[at.turbine].res, exhaust.chambers[at.outlet].res);
        let u = self.omega * self.comp.r2;
        // --- compresseur : quantite de mouvement de la colonne d'air (Greitzer), implicite linearisee
        let ga = self.comp.a2 * INDUCER * INDUCER / DUCT_L;
        let f = |m: f64| self.comp.outlet(m, u, c1.p, c1.t) - c2.p;
        let f0 = f(self.m_c);
        let dm = 1e-3 * self.comp.a2 * 200.0;
        let slope = (f(self.m_c + dm) - f0) / dm;
        let lim = 0.98 * self.comp.choke_flux * c1.p / c1.t.sqrt() * 1.3;
        self.m_c = (self.m_c + dt * ga * f0 / (1.0 - (dt * ga * slope).min(0.0))).clamp(-0.5 * lim, lim);
        let m = self.m_c;
        let mut torque = -self.bearing * self.omega;
        let mut wc = 0.0;
        if m >= 0.0 {
            let v = m * R_GAS * c1.t / (c1.p * self.comp.a2);
            let w = self.comp.work(v, u);
            intake.transfer(at.inlet, -m * dt, -m * dt * CP_AIR * c1.t, c1.yb, c1.yf);
            intake.transfer(at.volute, m * dt, m * dt * (CP_AIR * c1.t + w), c1.yb, c1.yf);
            // couple = debit x moment cinetique : reste defini a l'arret
            let x = (v / (phi_peak(u) * u).max(1e-9)).min(1.0);
            torque -= m * self.comp.r2 * (SLIP * u - BACKSWEEP * v + RECIRC * (1.0 - x) * (1.0 - x) * u);
            wc = m * w;
        } else {
            let w = self.comp.work(0.0, u) * 0.5;
            intake.transfer(at.volute, m * dt, m * dt * CP_AIR * c2.t, c2.yb, c2.yf);
            intake.transfer(at.inlet, -m * dt, -m * dt * (CP_AIR * c2.t + w), c2.yb, c2.yf);
            torque += m * self.comp.r2 * 0.5 * (SLIP + RECIRC) * u;
            wc -= m * w;
        }
        if self.dump > 0.01 && c2.p > c1.p {
            let q = orifice(self.dump * 0.35 * self.comp.a2, c2.p, c2.t, c1.p, 1.4) * dt;
            intake.transfer(at.volute, -q, -q * CP_AIR * c2.t, c2.yb, c2.yf);
            intake.transfer(at.inlet, q, q * CP_AIR * c2.t, c2.yb, c2.yf);
        }
        // --- turbine : deux grilles en serie, debit par l'ellipse de Stodola, bloque a 0,667 A p/sqrt(RT)
        let var = self.variable();
        let vane = if var { self.x.min(1.0) } else { 0.0 };
        let area = self.area.0 + (self.area.1 - self.area.0) * vane;
        let (mut mt, mut mg, mut wt) = (0.0, 0.0, 0.0);
        if c3.p > c4.p {
            let pr = c4.p / c3.p;
            mt = 0.667 * area * c3.p / (R_GAS * c3.t).sqrt() * (1.0 - pr * pr).sqrt();
            let dh = CP_EX * c3.t * (1.0 - pr.powf(K_EX));
            let c0 = (2.0 * dh).sqrt().max(1.0);
            // aubages trop fermes : incidence et jeux ; trop ouverts : angle d'attaque faible
            let k = if var { let y = (vane - 0.5) / 0.5; 1.0 - if y < 0.0 { 0.22 } else { 0.10 } * y * y } else { 1.0 };
            let nu = self.omega * self.r_t / (c0 * BLADE_SPEED);
            // rendement parabolique en U/C0 ; couple fini a l'arret
            let w = dh * self.eta_t * k * nu * (2.0 - nu);
            torque += mt * dh * self.eta_t * k * self.r_t / (c0 * BLADE_SPEED) * (2.0 - nu);
            wt = mt * w;
            let q = mt * dt;
            exhaust.transfer(at.turbine, -q, -q * CP_EX * c3.t, c3.yb, c3.yf);
            exhaust.transfer(at.outlet, q, q * (CP_EX * c3.t - w), c3.yb, c3.yf);
            let gate = if var { self.x - 1.0 } else { self.x }.clamp(0.0, 1.0) * self.a_gate;
            if gate > 0.0 {
                mg = orifice(gate, c3.p, c3.t, c4.p, G_EX);
                let q = mg * dt;
                exhaust.transfer(at.turbine, -q, -q * CP_EX * c3.t, c3.yb, c3.yf);
                exhaust.transfer(at.outlet, q, q * CP_EX * c3.t, c3.yb, c3.yf);
            }
        } else if c4.p > c3.p {
            let q = orifice(0.6 * area, c4.p, c4.t, c3.p, G_EX) * dt;
            exhaust.transfer(at.outlet, -q, -q * CP_EX * c4.t, c4.yb, c4.yf);
            exhaust.transfer(at.turbine, q, q * CP_EX * c4.t, c4.yb, c4.yf);
            mt = -q / dt;
        }
        self.omega = (self.omega + torque / (self.j * self.inertia_scale) * dt).clamp(0.0, 1.25 * self.w_max);
        self.angle = (self.angle + self.omega * dt) % (2.0 * PI);
        // --- affichage : moyennes glissantes ~60 ms
        let s = &mut self.state;
        let k = (dt / 0.06).min(1.0);
        for (y, x) in [(&mut s.p1, c1.p), (&mut s.p2, c2.p), (&mut s.t2, c2.t), (&mut s.p3, c3.p), (&mut s.t3, c3.t), (&mut s.p4, c4.p),
                       (&mut s.m_comp, m), (&mut s.m_turb, mt), (&mut s.m_gate, mg), (&mut s.w_comp, wc), (&mut s.w_turb, wt),
                       (&mut s.surge, (u > 120.0 && m * R_GAS * c1.t / (c1.p * self.comp.a2) < 0.8 * phi_peak(u) * u) as u32 as f64)] { *y += (x - *y) * k; }
        s.rpm = self.omega * 30.0 / PI;
        let his = CP_AIR * c1.t * ((s.p2 / s.p1).max(1.0).powf(K_AIR) - 1.0);
        s.eta_comp = if s.w_comp > 1.0 { (his * s.m_comp.max(0.0) / s.w_comp).clamp(0.0, 1.0) } else { 0.0 };
        let hist = CP_EX * s.t3 * (1.0 - (s.p4 / s.p3).min(1.0).powf(K_EX));
        s.eta_turb = if hist * s.m_turb > 1.0 { (s.w_turb / (hist * s.m_turb)).clamp(0.0, 1.0) } else { 0.0 };
    }
}

/// Recirculation des gaz d'echappement haute pression (collecteur -> plenum) a travers un echangeur.
pub struct Egr {
    a_max: f64,
    x: f64,
    pub target: f64,
    /// fraction massique d'EGR dans l'admission, lissee
    pub fraction: f64,
    q: f64,
    air: f64,
}
/// Sortie de l'echangeur d'EGR : T = eau + (1 - eps)(Tech - eau).
const EGR_COOLER: f64 = 0.75;
const T_WATER: f64 = 360.0;
impl Egr {
    pub fn new(displacement: f64) -> Egr { Egr { a_max: 0.11 * displacement, x: 0.0, target: 0.0, fraction: 0.0, q: 0.0, air: 0.0 } }
    pub fn flow(&self) -> f64 { self.q }
    pub fn control(&mut self, h: f64, target: f64, air: f64) {
        self.target = target.clamp(0.0, 0.7);
        self.air += (air.max(0.0) - self.air) * (h / 0.1).min(1.0);
        self.fraction = if self.q + self.air > 1e-7 { (self.q / (self.q + self.air)).clamp(0.0, 1.0) } else { 0.0 };
        if self.target <= 0.0 { self.x = (self.x - h / 0.05).max(0.0); }
        else { self.x = (self.x + (2.5 * (self.target - self.fraction)).clamp(-4.0, 4.0) * h).clamp(0.0, 1.0); }
    }
    fn step(&mut self, dt: f64, at: &Nodes, intake: &mut Graph, exhaust: &mut Graph) {
        let mut q = 0.0;
        if self.x > 0.0 {
            let (a, b) = (exhaust.chambers[at.turbine].res, intake.chambers[at.plenum].res);
            if a.p > b.p { // clapet anti-retour
                q = orifice(self.x * self.a_max, a.p, a.t, b.p, G_EX);
                let t = T_WATER + (1.0 - EGR_COOLER) * (a.t - T_WATER).max(0.0);
                exhaust.transfer(at.turbine, -q * dt, -q * dt * CP_EX * a.t, a.yb, a.yf);
                intake.transfer(at.plenum, q * dt, q * dt * CP_AIR * t.min(a.t), a.yb, a.yf);
            }
        }
        self.q += (q - self.q) * (dt / 0.1).min(1.0);
    }
}

/// Indices de chambre des volumes raccordes.
#[derive(Clone, Copy, Debug, Default)]
pub struct Nodes { pub inlet: usize, pub volute: usize, pub plenum: usize, pub turbine: usize, pub outlet: usize }

/// Echanges hors conduits entre les deux graphes, calcules une fois par pas.
pub struct AirSystem { pub turbo: Option<Turbo>, pub egr: Option<Egr>, pub at: Nodes }
impl AirSystem {
    pub fn step(&mut self, dt: f64, intake: &mut Graph, exhaust: &mut Graph) {
        if let Some(t) = &mut self.turbo { t.step(dt, &self.at, intake, exhaust); }
        if let Some(e) = &mut self.egr { e.step(dt, &self.at, intake, exhaust); }
        intake.refresh_chambers();
        exhaust.refresh_chambers();
    }
}

/// Debit nominal du compresseur (kg/s) : sert a situer la perte de charge donnee pour l'echangeur.
pub fn nominal_flow(t: &TurboCfg) -> f64 {
    let d = t.compressor_wheel_mm * 1e-3;
    1.18 * PI / 4.0 * d * d * 0.085 * 0.88 * t.max_speed_rpm * PI / 60.0 * d
}
/// Pression visee (Pa abs.) selon le regime et la charge demandee 0..1.
pub fn target(t: &TurboCfg, rpm: f64, load: f64, p_ambient: f64) -> f64 { p_ambient + 1e5 * curve(&t.boost_target, rpm, 0.0) * load.clamp(0.0, 1.0) }

#[cfg(test)]
mod tests {
    use super::*;
    /// Champ d'un compresseur de 46 mm : rapport de pression, rendement et debit dans les plages publiees.
    #[test]
    fn champ_compresseur_plausible() {
        let c = Compressor::new(0.046, 0.72);
        for n in [80e3, 120e3, 160e3, 200e3] {
            let u = n * PI / 60.0 * 0.046;
            let (mut best, mut at, mut pk) = (0.0, 0.0, 0.0f64);
            for k in 1..200 {
                let m = k as f64 * 1e-3;
                let pr = c.outlet(m, u, 1e5, 298.0) / 1e5;
                let v = m * R_GAS * 298.0 / (1e5 * c.a2);
                let eta = CP_AIR * 298.0 * (pr.max(1.0).powf(K_AIR) - 1.0) / c.work(v, u);
                pk = pk.max(pr);
                if eta > best { best = eta; at = m; }
            }
            println!("{n:6.0} tr/min : rapport maxi {pk:.2}, rendement maxi {best:.3} à {:.0} g/s", at * 1e3);
            assert!(best > 0.60 && best < 0.78, "{best}");
            if n == 200e3 { assert!(pk > 2.7 && pk < 3.8, "{pk}"); assert!(at > 0.04 && at < 0.09); }
        }
    }
}
