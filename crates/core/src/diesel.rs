//! Diesel a injection directe par rampe commune : injecteur, combustion pilotee par le melange, calculateur.
//!
//! Chaine de calcul : pedale ou ralenti -> quantite demandee (`DieselEcu`) -> limite de fumee avec l'air REELLEMENT
//! piege -> pilote + principale, debit de buse q = Cd A sqrt(2 rho (p_rampe - p_cylindre)) (`CommonRail`) ->
//! delai d'auto-inflammation -> combustion premelangee puis par diffusion, au rythme du melange (`DieselCombustion`).
//! Il n'y a ni papillon regulateur, ni avance d'allumage, ni duree de combustion imposee.
use crate::combustion::{BurnCtx, BurnInfo, CombustionModel};
use crate::config::{DieselInjection, EngineConfig, IgnitionKind};
use crate::fuel::{crossed, Fuel};
use crate::valve::curve;
use std::f64::consts::PI;

// ---------------------------------------------------------------- configuration
pub fn check(c: &EngineConfig) -> Result<(), String> {
    use crate::engine::{check_curve, check_map};
    if c.ignition_kind != IgnitionKind::Compression { return Ok(()); }
    if c.cycle != crate::config::CycleKind::FourStroke { return Err("Diesel : seul le cycle 4 temps est pris en charge.".into()); }
    if c.fueling.fuel != "diesel" { return Err(format!("Allumage par compression : le carburant doit être « diesel » (« {} » donné).", c.fueling.fuel)); }
    let Some(d) = &c.fueling.diesel else { return Err("Allumage par compression : l'injection diesel (rampe commune) n'est pas définie.".into()) };
    let r = |what: &str, v: f64, lo: f64, hi: f64, unit: &str| {
        if v >= lo && v <= hi { Ok(()) } else { Err(format!("Injection diesel, {what} : {v} {unit} hors limites ({lo} à {hi} {unit}).")) }
    };
    if c.compression_ratio < 11.0 { return Err(format!("Diesel : rapport volumétrique {} trop faible pour l'auto-inflammation (11 au moins).", c.compression_ratio)); }
    r("nombre de trous", d.nozzle_holes as f64, 1.0, 20.0, "")?;
    r("diamètre des trous", d.nozzle_hole_mm, 0.05, 1.0, "mm")?;
    check_map("Injection diesel, pression de rampe", &d.rail_map, 100.0, 3000.0)?;
    check_map("Injection diesel, début de la principale", &d.main_timing_map, -20.0, 40.0)?;
    r("quantité pilote", d.pilot_mg, 0.0, 50.0, "mg")?;
    r("avance de la pilote", d.pilot_advance_deg, 0.0, 60.0, "°")?;
    if d.full_load_mg.is_empty() { return Err("Injection diesel : la courbe de pleine charge est vide.".into()); }
    check_curve("Injection diesel, quantité de pleine charge", &d.full_load_mg, 0.0, 2000.0)?;
    r("lambda mini", d.smoke_lambda, 0.8, 5.0, "")?;
    r("taux de swirl", d.swirl, 0.0, 8.0, "")?;
    if let Some(m) = &d.egr_map {
        check_map("Carte d'EGR", m, 0.0, 0.7)?;
        if c.turbo.is_none() && m.values.iter().flatten().any(|&v| v > 0.0) {
            return Err("Diesel : l'EGR demande un turbo (elle est prise au nœud de turbine).".into());
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- injecteur
/// Coefficient de debit d'un trou conique (0,78-0,88).
const CD_NOZZLE: f64 = 0.82;
/// Duree de levee d'aiguille (s) : electrovanne 0,2-0,3 ms, piezo ~0,1 ms ; debit etabli en ~0,15 ms.
const NEEDLE_S: f64 = 0.15e-3;
/// Angle (local) ou la quantite est arretee : admission fermee, avant toute injection.
const DECIDE_DEG: f64 = 280.0;
/// Pression de rampe sous laquelle l'injecteur ne s'ouvre pas (bar).
const RAIL_MIN: f64 = 150.0;
/// Ecart-type coup a coup de la quantite d'un injecteur (relatif).
const COV_QTY: f64 = 0.010;

/// Consigne du calculateur, commune a tous les cylindres.
#[derive(Clone, Copy, Debug)]
pub struct Command { pub mg: f64, pub load: f64, pub rail_bar: f64 }

/// Etat du jet au debut du sous-pas, lu par la combustion.
#[derive(Clone, Copy, Debug, Default)]
pub struct Spray {
    /// masses injectees ce cycle (kg) : pilote, principale
    pub mass: [f64; 2],
    /// puissance cinetique du jet (W)
    pub power: f64,
    /// diametre des trous (m)
    pub hole: f64,
}

#[derive(Clone, Copy, Debug, Default)]
struct Shot { soi: f64, mass: f64, done: f64, open_s: f64 }

#[derive(Clone, Debug)]
pub struct CommonRail {
    d: DieselInjection,
    area: f64,
    rho: f64,
    afr: f64,
    shots: [Shot; 2],
    /// fournis par le cylindre avant chaque appel
    pub p_cyl: f64,
    pub dt: f64,
    pub air: f64,
    pub cmd: Option<Command>,
    pub spray: Spray,
    /// quantite du dernier cycle (kg), et si la fumee l'a limitee
    pub quantity: f64,
    pub smoke_limited: bool,
    /// duree d'injection principale du dernier cycle (deg)
    pub duration_deg: f64,
    rng: u64,
}

fn gauss(s: &mut u64) -> f64 {
    let mut t = 0.0;
    for _ in 0..4 {
        *s ^= *s << 13; *s ^= *s >> 7; *s ^= *s << 17;
        t += (*s >> 11) as f64 / (1u64 << 53) as f64;
    }
    ((t - 2.0) * 3f64.sqrt()).clamp(-2.5, 2.5)
}

impl CommonRail {
    pub fn new(cfg: &EngineConfig, fuel: &Fuel, i: usize) -> Option<CommonRail> {
        if cfg.ignition_kind != IgnitionKind::Compression { return None; }
        let d = cfg.fueling.diesel.clone()?;
        let hole = d.nozzle_hole_mm * 1e-3;
        Some(CommonRail {
            area: d.nozzle_holes as f64 * PI / 4.0 * hole * hole, d, rho: fuel.rho, afr: fuel.afr, shots: [Shot::default(); 2],
            p_cyl: 1e5, dt: 2e-5, air: 0.0, cmd: None, spray: Spray { hole, ..Default::default() }, quantity: 0.0, smoke_limited: false, duration_deg: 0.0,
            rng: (i as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xA5A5_1234_89AB_CDEF,
        })
    }
    /// Reste a injecter ce cycle (kg).
    pub fn pending(&self) -> f64 { self.shots.iter().map(|s| (s.mass - s.done).max(0.0)).sum() }

    fn decide(&mut self, rpm: f64, load: f64, fuel_on: bool) {
        // sans calculateur (essais du cylindre seul) : la charge donnee, sur les cartes
        let c = self.cmd.unwrap_or_else(|| Command { mg: load * curve(&self.d.full_load_mg, rpm, 0.0), load, rail_bar: self.d.rail_map.eval(rpm, load) });
        let smoke = self.air / (self.afr * self.d.smoke_lambda);
        let want = if fuel_on && c.rail_bar >= RAIL_MIN { c.mg.max(0.0) * 1e-6 } else { 0.0 };
        self.smoke_limited = want > smoke;
        let q = want.min(smoke) * (1.0 + COV_QTY * gauss(&mut self.rng));
        let q = if q < 0.3e-6 { 0.0 } else { q };
        self.quantity = q;
        let soi = 360.0 - self.d.main_timing_map.eval(rpm, c.load);
        // la pilote ne depasse jamais 35 % du total ; a faible quantite elle retrecit avec lui
        let pilot = (self.d.pilot_mg * 1e-6).min(0.35 * q);
        let pilot = if pilot < 0.3e-6 { 0.0 } else { pilot };
        self.shots = [Shot { soi: (soi - self.d.pilot_advance_deg).max(DECIDE_DEG + 1.0), mass: pilot, ..Default::default() },
                      Shot { soi, mass: q - pilot, ..Default::default() }];
        self.spray.mass = [0.0; 2];
        self.duration_deg = 0.0;
    }

    /// Masse injectee pendant [th0, th0 + dth] (kg).
    pub fn step(&mut self, th0: f64, dth: f64, rpm: f64, load: f64, fuel_on: bool) -> f64 {
        if crossed(th0, dth, DECIDE_DEG) { self.decide(rpm, load, fuel_on); }
        self.spray.power = 0.0;
        if !(DECIDE_DEG..450.0).contains(&th0) { return 0.0; }
        let p_rail = self.cmd.map_or_else(|| self.d.rail_map.eval(rpm, load), |c| c.rail_bar) * 1e5;
        let u = (2.0 * (p_rail - self.p_cyl).max(0.0) / self.rho).sqrt();
        let mut total = 0.0;
        for (k, s) in self.shots.iter_mut().enumerate() {
            if s.done >= s.mass || th0 + dth <= s.soi { continue; }
            let f = if s.open_s == 0.0 { ((th0 + dth - s.soi) / dth).clamp(0.0, 1.0) } else { 1.0 };
            let h = self.dt * f;
            let lift = ((s.open_s + 0.5 * h) / NEEDLE_S).min(1.0);
            s.open_s += h;
            let m = (CD_NOZZLE * self.area * self.rho * u * lift * h).min(s.mass - s.done);
            s.done += m;
            self.spray.mass[k] += m;
            self.spray.power += 0.5 * m / self.dt * u * u;
            if k == 1 { self.duration_deg += dth * f; }
            total += m;
        }
        total
    }
}

// ---------------------------------------------------------------- combustion
/// Delai d'auto-inflammation, Assanis et al. (J. Eng. Gas Turbines Power 125, 2003), diesel a injection
/// directe en regime transitoire : tau(ms) = 2,4 phi^-0,2 p(bar)^-1,02 exp(2100/T).
pub fn ignition_delay_s(p: f64, t: f64, phi: f64, cetane: f64) -> f64 {
    // cetane 50 pour la correlation ; influence de Hardenberg-Hase sur l'energie d'activation
    let ea = 2100.0 * 75.0 / (cetane + 25.0);
    2.4e-3 * phi.clamp(0.15, 1.5).powf(-0.2) * (p * 1e-5).max(1.0).powf(-1.02) * (ea / t.max(250.0)).min(30.0).exp()
}
/// Sous cette temperature la chimie de basse temperature ne s'amorce plus (moteur froid qui tourne trop lentement).
const T_AUTOIGNITION: f64 = 620.0;
/// Combustion pilotee par le melange (Chmela-Orthaber, SAE 1999-01-0186) : taux = C sqrt(k) / V^(1/3) x carburant
/// disponible ; k = energie cinetique des jets, diminuee par dissipation, rapportee a la masse entrainee.
const C_MIX: f64 = 1.5;
/// Part de l'energie du jet qui devient turbulence utile (0,2-0,3), et dissipation (1/s).
const C_TURB: f64 = 0.22;
const C_DISS: f64 = 420.0;
/// Turbulence de fond : tourbillon et chasse, en fraction de la vitesse moyenne de piston.
const C_SQUISH: f64 = 0.55;
const C_SWIRL: f64 = 0.45;
/// Pendant le delai, part du melange qui atteint une richesse inflammable (le reste est trop riche ou trop pauvre).
const C_PREMIX: f64 = 0.42;
/// Phase premelangee : duree rapportee au delai, et plancher (s).
const PREMIX_DELAY: f64 = 0.75;
const PREMIX_MIN_S: f64 = 0.22e-3;
/// Dispersion cyclique du delai (diesel chaud : 2-4 %).
const COV_DELAY: f64 = 0.03;
/// Carburant qui echappe a la combustion (melange trop pauvre au bord du jet, sac d'injecteur).
const LOST: f64 = 0.008;

#[derive(Clone, Copy, Debug, Default)]
struct Event { integral: f64, delay_s: f64, lit: bool, since: f64, dur: f64, premixed: f64, burnt: f64, jitter: f64 }

pub struct DieselCombustion {
    stroke: f64,
    fuel: Fuel,
    swirl: f64,
    ev: [Event; 2],
    ek: f64,
    active: bool,
    done: bool,
    rng: u64,
    info: BurnInfo,
}
impl DieselCombustion {
    pub fn new(stroke: f64, fuel: Fuel, swirl: f64, i: usize) -> Self {
        DieselCombustion { stroke, fuel, swirl, ev: [Event::default(); 2], ek: 0.0, active: false, done: true,
            rng: (i as u64 + 7).wrapping_mul(0xD1B5_4A32_D192_ED03) | 1, info: BurnInfo::default() }
    }
}
impl CombustionModel for DieselCombustion {
    /// Pas de bougie : l'autorisation d'allumer est sans objet, seul le carburant compte.
    fn schedule(&mut self, _advance_deg: f64, _enabled: bool) {
        self.ev = [Event { jitter: 1.0 + COV_DELAY * gauss(&mut self.rng), ..Default::default() }, Event { jitter: 1.0 + COV_DELAY * gauss(&mut self.rng), ..Default::default() }];
        self.ek = 0.0;
        self.active = false;
        self.done = false;
        self.info = BurnInfo::default();
    }
    fn heat_release(&mut self, c: &BurnCtx) -> f64 {
        if self.done || c.injected <= 0.0 { return 0.0; }
        if c.quench { self.done = true; self.active = false; return 0.0; }
        // --- turbulence : jets + mouvement d'air
        self.ek += (c.spray.power - C_DISS * self.ek) * c.dt;
        let sp = 2.0 * self.stroke * c.rpm / 60.0;
        let entrained = c.injected * (1.0 + self.fuel.afr * 1.3);
        let bg = (C_SQUISH + C_SWIRL * self.swirl) * sp;
        let k = C_TURB * self.ek.max(0.0) / entrained + 0.5 * bg * bg;
        // oxygene restant : les derniers % brulent dans un milieu appauvri
        let m = c.m_air + c.m_burnt + c.m_fuel;
        let o2 = (c.m_air / m).clamp(0.0, 1.0).sqrt();
        let mix = C_MIX * k.sqrt() / c.v.cbrt() * o2;
        // --- chaque injection a son propre delai
        let phi = c.planned.max(c.injected) * self.fuel.afr / c.m_air.max(1e-12);
        let mut out = 0.0;
        for (e, &inj) in self.ev.iter_mut().zip(&c.spray.mass) {
            if inj <= 0.0 { continue; }
            if !e.lit {
                e.delay_s += c.dt;
                e.premixed += (inj - e.premixed) * (1.0 - (-C_PREMIX * mix * c.dt).exp());
                if c.t > T_AUTOIGNITION { e.integral += c.dt / (ignition_delay_s(c.p, c.t, phi.max(0.3), self.fuel.cetane) * e.jitter); }
                if e.integral < 1.0 { continue; }
                e.lit = true;
                e.since = 0.0;
                e.dur = (PREMIX_DELAY * e.delay_s).max(PREMIX_MIN_S);
                if !self.info.fired {
                    self.info = BurnInfo { fired: true, ignition_deg: 360.0 - c.theta, delay_deg: e.delay_s * 6.0 * c.rpm, ..Default::default() };
                }
                self.active = true;
            }
            // premelange : loi de Wiebe (exposant 1,5) ecrite en taux instantane
            let z = ((e.since + 0.5 * c.dt) / e.dur).min(3.0);
            let hazard = 6.908 * 2.5 * z * z.sqrt() / e.dur;
            let dp = e.premixed * (1.0 - (-hazard * c.dt).exp());
            e.premixed -= dp;
            e.since += c.dt;
            // diffusion : le carburant injecte brule des qu'il est melange
            let left = (inj * (1.0 - LOST) - e.burnt - e.premixed - dp).max(0.0);
            let dd = left * (1.0 - (-mix * c.dt).exp());
            e.burnt += dp + dd;
            out += dp + dd;
        }
        if self.active && c.theta > 400.0 && c.injected - self.ev[0].burnt - self.ev[1].burnt < 2.0 * LOST * c.injected { self.active = false; }
        out
    }
    fn active(&self) -> bool { self.active }
    fn info(&self) -> BurnInfo { self.info }
}

// ---------------------------------------------------------------- calculateur
/// Couple par mg et par cylindre-cycle, rendement indique typique d'une petite charge.
const ETA_IDLE: f64 = 0.40;
/// Bande passante de la regulation de ralenti (rad/s).
const GOV_BANDWIDTH: f64 = 4.0;
/// Pompe haute pression : rendement, et montee en pression au lancement (bar/s par tr/min).
const PUMP_ETA: f64 = 0.70;
const PUMP_RISE: f64 = 6.0;

/// Mesures lues par le calculateur (toutes les ~1 ms).
#[derive(Clone, Copy, Debug, Default)]
pub struct EcuIn {
    pub pedal: f64,
    pub rpm: f64,
    pub rpm_fast: f64,
    /// contact mis
    pub on: bool,
    /// vilebrequin libre : ralenti, survitesse et statisme actifs (faux au banc)
    pub governed: bool,
    pub friction_nm: f64,
}

/// Regulation par la QUANTITE injectee : ralenti (PI), pedale, pleine charge, regime maxi. L'air n'est pas etrangle.
pub struct DieselEcu {
    d: DieselInjection,
    idle_rpm: f64,
    limiter_rpm: f64,
    nm_per_mg: f64,
    inertia: f64,
    n: f64,
    disp_cc: f64,
    rho: f64,
    integral: f64,
    set: f64,
    running: bool,
    pub cmd: Command,
    pub limiting: bool,
    pub cut: bool,
}
impl DieselEcu {
    pub fn new(cfg: &EngineConfig, inertia: f64) -> Option<DieselEcu> {
        if cfg.ignition_kind != IgnitionKind::Compression { return None; }
        let d = cfg.fueling.diesel.clone()?;
        let fuel = Fuel::by_id(&cfg.fueling.fuel);
        let n = cfg.cylinders.len() as f64;
        Some(DieselEcu {
            d, idle_rpm: cfg.operating.idle_rpm, limiter_rpm: cfg.operating.limiter_rpm, nm_per_mg: 1e-6 * fuel.lhv * ETA_IDLE * n / (4.0 * PI), inertia, n,
            disp_cc: cfg.displacement_m3() * 1e6, rho: fuel.rho, integral: 0.0, set: cfg.operating.idle_rpm, running: false,
            cmd: Command { mg: 0.0, load: 0.0, rail_bar: 0.0 }, limiting: false, cut: false,
        })
    }
    pub fn full_mg(&self, rpm: f64) -> f64 { curve(&self.d.full_load_mg, rpm, 0.0) }
    pub fn egr_target(&self, rpm: f64) -> f64 { self.d.egr_map.as_ref().map_or(0.0, |m| m.eval(rpm, self.cmd.load)) }
    pub fn has_egr(&self) -> bool { self.d.egr_map.is_some() }

    pub fn update(&mut self, h: f64, i: &EcuIn) -> Command {
        let full = self.full_mg(i.rpm).max(0.0);
        let mut q;
        if i.governed {
            let crank = i.rpm < if self.running { 0.35 } else { 0.70 } * self.idle_rpm;
            if crank {
                // lancement : dose de surcharge, la limite de fumee la ramene a l'air disponible
                self.running = false;
                self.integral = 0.0;
                self.set = 1.15 * self.idle_rpm;
                q = 0.75 * self.full_mg(self.idle_rpm);
            } else {
                self.running = true;
                // statisme : a pedale constante la demande baisse avec le regime (carte de conduite)
                let x = ((i.rpm - self.idle_rpm) / (self.limiter_rpm - self.idle_rpm)).clamp(0.0, 1.2);
                let pedal = full * (i.pedal - 0.45 * (1.0 - i.pedal) * x).clamp(0.0, 1.0);
                // ralenti : besoin de couple estime + PI sur le regime du dernier demi-cycle
                self.set += (self.idle_rpm - self.set) * (h / 0.8).min(1.0);
                let e = self.set - i.rpm_fast;
                let w = GOV_BANDWIDTH * self.inertia * PI / 30.0 / self.nm_per_mg;
                let ff = i.friction_nm / self.nm_per_mg;
                let idle = ff + w * e + self.integral;
                if i.pedal < 0.02 && e.abs() < 0.35 * self.set && (idle > 0.0 || e > 0.0) {
                    self.integral = (self.integral + 0.4 * GOV_BANDWIDTH * w * e * h).clamp(-0.8 * ff.max(1.0), 0.4 * full.max(1.0));
                }
                q = pedal.max(idle.min(0.6 * full.max(1.0)));
                // regime maxi : la quantite s'efface sur 4 %
                let fade = ((self.limiter_rpm - i.rpm_fast.max(i.rpm)) / (0.04 * self.limiter_rpm) + 0.5).clamp(0.0, 1.0);
                self.limiting = fade < 0.6;
                q *= fade;
            }
        } else {
            self.limiting = false;
            q = full * i.pedal;
        }
        if !i.on { q = 0.0; }
        let q = q.max(0.0);
        self.cut = i.governed && self.running && q < 0.3 && i.rpm > 1.3 * self.idle_rpm;
        let load = (q / full.max(0.1)).clamp(0.0, 1.0);
        // rampe : consigne suivie en ~60 ms, montee limitee par la pompe entrainee ; fuites a l'arret
        let goal = if i.rpm > 60.0 { self.d.rail_map.eval(i.rpm, load) } else { 0.0 };
        let r = &mut self.cmd.rail_bar;
        if i.governed {
            let up = PUMP_RISE * i.rpm * h;
            *r += ((goal - *r) * (h / 0.06).min(1.0)).clamp(-1500.0 * h, up);
        } else { *r = goal; }
        self.cmd.mg = q;
        self.cmd.load = load;
        self.cmd
    }
    /// Couple absorbe par la pompe haute pression (N.m) : debit injecte + retour (fuites, commande : ~40 %, au moins
    /// 0,9 mm3/tr par 100 cm3), porte a la pression de rampe.
    pub fn pump_torque(&self, injected_mg: f64) -> f64 {
        let per_rev = (1.4 * injected_mg * self.n * 0.5 * 1e-6 / self.rho).max(0.9e-11 * self.disp_cc);
        self.cmd.rail_bar * 1e5 * per_rev / (2.0 * PI * PUMP_ETA)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn delai_dans_les_plages_mesurees() {
        // moteur chaud pleine charge ~0,2-0,5 ms ; ralenti ~0,7-1,5 ms ; froid, rien
        let ms = |p: f64, t: f64, f: f64| ignition_delay_s(p * 1e5, t, f, 52.0) * 1e3;
        assert!((0.1..0.5).contains(&ms(100.0, 950.0, 0.7)), "{}", ms(100.0, 950.0, 0.7));
        assert!((0.5..1.6).contains(&ms(38.0, 820.0, 0.3)), "{}", ms(38.0, 820.0, 0.3));
        assert!(ms(15.0, 500.0, 0.3) > 5.0);
    }
}
