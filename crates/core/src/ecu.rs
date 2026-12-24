//! Calculateur moteur : ralenti, retour de gaz, coupure en deceleration, lancement.
//!
//! `Engine` mesure (regimes, cycles acheves), appelle `Ecu::update` toutes les ~1 ms papillon ferme ou non, puis
//! applique trois ordres : section d'air de ralenti (`leak`), avance (`advance`), coupure (`cut`).
//!
//! Deux familles :
//! - INJECTION : actionneur d'air (pre-commande + integrale lente bornee), correction rapide par l'avance autour
//!   d'une reserve de couple, coupure d'injection en deceleration avec reprise anticipee, amortisseur (l'air de
//!   ralenti suit le regime pendant la chute, pour retrouver une charge inflammable a la reprise) ;
//! - CARBURATEUR : AUCUNE regulation. L'air passe par la butee de papillon, fixe ; le debit etant sonique, la
//!   charge par cycle croit quand le regime baisse et le ralenti se stabilise de lui-meme. L'avance suit la
//!   courbe de l'allumeur.
use crate::config::{EngineConfig, FuelSystem, IgnitionKind, IntakeLayout};
use crate::cylinder::CylinderModel;
use crate::mechanics::Mechanics;
use std::f64::consts::PI;

/// Rendement indique au ralenti, avance reduite comprise (pre-commande d'air).
const IDLE_EFF: f64 = 0.22;
/// Charge minimale au ralenti (valeur de depart), en fraction du remplissage atmospherique.
const IDLE_MIN_AIR: f64 = 0.16;
/// Relevement maximal de la consigne quand le moteur rate a son ralenti officiel.
const IDLE_RAISE_MAX: f64 = 0.5;
/// Constante de temps de la consigne au retour (s) : elle accompagne la chute, elle ne la retient pas.
const SET_TAU: f64 = 0.12;
/// Reponse de l'actionneur d'air (s) : papillon motorise ou pas a pas rapide, 20-80 ms.
const VALVE_TAU: f64 = 0.03;

/// Integrale d'air (1/s par unite d'ecart relatif), avance de base (deg avant PMH), corrections d'avance :
/// deg par unite d'ecart relatif, et par unite d'ecart relatif et par seconde.
const FOLLOW_TAU: f64 = 1.5;
const AIR_KI: f64 = 0.35;
const IDLE_SPARK: f64 = 6.0;
/// Avance de lancement (deg avant PMH).
const START_SPARK: f64 = 8.0;
/// Gain de charge : variation relative d'air par unite d'ecart relatif (1 = debit constant, naturel).
const AIR_KP: f64 = 2.0;
const SPARK_MIN: f64 = -20.0;
const SPARK_KP: f64 = 80.0;

/// Mesures transmises par la boucle.
#[derive(Clone, Copy, Debug)]
pub struct Sense {
    /// Periode du calculateur (s).
    pub h: f64,
    /// Regime moyen sur un cycle, et sur le dernier tour.
    pub rpm: f64,
    pub rpm_fast: f64,
    /// Papillon ferme ; vilebrequin libre ; demarreur engage.
    pub closed: bool,
    pub free: bool,
    pub starter: bool,
}

pub struct Ecu {
    carb: bool,
    nominal: f64,
    n: f64,
    /// Remplissage atmospherique complet du moteur (kg/cycle).
    full: f64,
    /// Debit sonique a pleine section (kg/s) ; coefficient de debit appris.
    flux: f64,
    k: f64,
    /// Ordres : section de ralenti (fraction du papillon), avance (deg avant PMH, 99 = carte), coupure d'injection.
    pub leak: f64,
    pub advance: f64,
    pub cut: bool,
    /// Consigne en vigueur, relevement appris, taux de rates, charge minimale.
    pub set: f64,
    pub raise: f64,
    misfire: f64,
    min_air: f64,
    pub integral: f64,
    follow: f64,
    /// Cycles moteur depuis la derniere reprise d'injection (ou le lancement).
    since_cut: f64,
    /// Duree en ralenti etabli (s) : l'integrale n'apprend pas pendant un retour de gaz.
    settled: f64,
    /// Cycles allumes par cylindre depuis le lancement ; temps depuis le lancement ; avance optimale moyenne.
    pub fired: f64,
    pub since_start: f64,
    mbt: f64,
    seen: Vec<u32>,
    rpm_prev: f64,
    pub slope: f64,
    accessory_w: f64,
    /// Retard de l'air au ralenti (s) : un demi-cycle + vidange du volume aval du papillon.
    air_lag: f64,
    air_kp: f64,
    /// Vis de butee (carburateur) : charge au ralenti, fraction du remplissage.
    screw: f64,
}

impl Ecu {
    pub fn new(cfg: &EngineConfig, mech: &Mechanics) -> Ecu {
        let op = &cfg.operating;
        let n = cfg.cylinders.len();
        let carb = cfg.fueling.system == FuelSystem::Carburetor && cfg.ignition_kind == IgnitionKind::Spark;
        let d = match (&cfg.fueling.carburetor, carb) { (Some(c), true) => c.venturi_mm.min(cfg.intake.throttle_d_mm), _ => cfg.intake.throttle_d_mm } * 1e-3;
        let bodies = if cfg.intake.layout == IntakeLayout::IndividualThrottles { n as f64 } else { cfg.intake.throttle_count.max(1) as f64 };
        let full = op.ambient_pa / (287.0 * op.ambient_k) * cfg.displacement_m3();
        let runner: f64 = cfg.intake.runner.iter().map(|s| PI / 12.0 * s.length_mm * (s.d_in_mm.powi(2) + s.d_in_mm * s.d_out_mm + s.d_out_mm.powi(2)) * 1e-9).sum::<f64>() * n as f64;
        let downstream = runner + if cfg.intake.layout == IntakeLayout::Plenum { cfg.intake.plenum_l * 1e-3 } else { 0.0 };
        let plenum = cfg.intake.layout == IntakeLayout::Plenum;
        let mut e = Ecu {
            carb, nominal: op.idle_rpm, n: n as f64, full,
            flux: 0.0404 * op.ambient_pa / op.ambient_k.sqrt() * bodies * PI / 4.0 * d * d, k: 0.82,
            leak: 0.0, advance: 99.0, cut: false, set: op.idle_rpm, raise: 0.0, misfire: 0.0, min_air: IDLE_MIN_AIR, integral: 0.0,
            since_cut: 99.0, settled: 0.0, follow: 1.0, fired: 0.0, since_start: 0.0, mbt: 25.0, seen: vec![0; n], rpm_prev: 0.0, slope: 0.0, screw: 0.0,
            air_lag: if plenum { 120.0 / op.idle_rpm * (0.5 + downstream / cfg.displacement_m3()).min(3.0) } else { 0.5 * 120.0 / op.idle_rpm },
            air_kp: if plenum { AIR_KP } else { 1.5 },
            accessory_w: 250.0 + 200e3 * cfg.displacement_m3(),
        };
        e.screw = e.need(cfg, mech, op.idle_rpm) / full;
        e.leak = e.section(0.5 * full * op.idle_rpm);
        e
    }
    /// Consigne de ralenti, relevement compris (tr/min).
    pub fn target(&self) -> f64 { self.nominal * (1.0 + self.raise) }
    /// Section donnant `kg_per_cycle` x regime (kg/cycle x tr/min).
    fn section(&self, m_rpm: f64) -> f64 { (m_rpm / 120.0 / (self.flux * self.k)).clamp(1e-4, 0.35) }
    /// Air par cycle (kg) equilibrant frottement et pompage au regime donne.
    fn need(&self, cfg: &EngineConfig, mech: &Mechanics, rpm: f64) -> f64 {
        let vd = cfg.displacement_m3();
        let torque = mech.friction_torque(rpm, 2.0 * cfg.operating.ambient_pa, 0.5) + 0.4e5 * vd / (4.0 * PI) + self.accessory_torque(rpm);
        (4.0 * PI * torque / (IDLE_EFF * 2.9e6)).clamp(0.10 * self.full, 0.6 * self.full)
    }
    /// Couple resistant des accessoires en charge (alternateur), moteur libre : puissance a peu pres constante,
    /// alternateur desamorce sous ~0,6 fois le ralenti. PNH ne compte qu'un alternateur a vide.
    pub fn accessory_torque(&self, rpm: f64) -> f64 {
        let on = ((rpm / self.nominal - 0.45) / 0.3).clamp(0.0, 1.0);
        self.accessory_w * on / (rpm.max(0.4 * self.nominal) * PI / 30.0)
    }
    /// Enrichissement transitoire (facteur sur la dose) : lancement, et reprise apres coupure, ou le film de
    /// carburant du conduit a seche et doit etre reconstitue.
    pub fn enrichment(&self) -> f64 {
        (if self.fired < 4.0 { 1.15 } else { 1.0 }) + 0.4 * (-self.since_cut / 1.5).exp()
    }
    /// Banc : calculateur hors circuit.
    pub fn bypass(&mut self) { self.cut = false; self.leak = 1e-4; self.advance = 99.0; }

    /// Cycles acheves depuis le dernier passage : allumages, rates, avance optimale. Renvoie l'air frais (kg/cycle).
    fn watch(&mut self, s: &Sense, cyl: &[CylinderModel]) -> f64 {
        let mut air = 0.0;
        for (c, seen) in cyl.iter().zip(&mut self.seen) {
            let t = c.telemetry();
            air += c.fuel.fresh_air();
            if t.cycles == *seen { continue; }
            *seen = t.cycles;
            if t.fired {
                self.fired += 1.0 / self.n;
                let mbt = t.ignition_deg + t.ca50 - 8.0;
                if mbt.is_finite() { self.mbt += (mbt.clamp(5.0, 60.0) - self.mbt) * (0.25 / self.n); }
            }
            if s.closed && s.free && !self.cut { self.misfire += ((!t.fired) as u32 as f64 - self.misfire) * (0.05 / self.n); }
        }
        air
    }

    pub fn update(&mut self, s: &Sense, cfg: &EngineConfig, mech: &Mechanics, cyl: &[CylinderModel]) {
        let slope = (s.rpm_fast - self.rpm_prev) / s.h;
        self.rpm_prev = s.rpm_fast;
        self.slope += (slope - self.slope) * (s.h / 0.04).min(1.0);
        let air = self.watch(s, cyl);
        let crank = s.starter || s.rpm < 0.4 * self.nominal;
        if crank { self.fired = 0.0; self.since_start = 0.0; } else { self.since_start += s.h; }
        if self.carb { self.carburetor(s) } else { self.injection(s, cfg, mech, air, crank) }
    }

    fn carburetor(&mut self, s: &Sense) {
        self.cut = false;
        self.leak = self.section(self.screw * self.full * self.nominal);
        let _ = s;
        self.advance = 12.0 + 25.0 * ((s.rpm / self.nominal - 1.5) / 2.0).clamp(0.0, 1.0);
        if !s.closed { self.advance = 99.0; }
    }

    fn injection(&mut self, s: &Sense, cfg: &EngineConfig, mech: &Mechanics, _air: f64, crank: bool) {
        let (h, rpm, full) = (s.h, s.rpm, self.full);
        // consigne : relevee si les rates persistent ; d'abord plus d'air (charge moins diluee, avance reduite)
        if false {
            let bad = self.misfire > 0.06;
            let fast = (s.rpm_fast / self.set - 1.0).clamp(0.0, 0.5);
            self.min_air = (self.min_air + if bad { 0.02 } else { -0.05 * fast } * h).clamp(0.10, 0.28);
            let up = if bad && self.min_air > 0.27 { 0.10 } else { -0.005 };
            self.raise = (self.raise + up * h).clamp(0.0, IDLE_RAISE_MAX);
        }
        let target = self.target();
        // retour : la consigne part du regime et rejoint le ralenti en ~0,3 s
        if !s.closed || !s.free || self.cut || self.fired < 10.0 { self.set = rpm.clamp(target, 1.6 * target); }
        else { self.set += (target - self.set) * (h / SET_TAU).min(1.0); }
        let set = self.set;

        // coupure en deceleration : la reprise anticipe la chute (deux cycles d'aspiration/compression)
        let lead = (-self.slope).max(0.0) * (2.0 * 120.0 / rpm.max(300.0)).min(0.35);
        let resume = 1.15 * target + lead;
        if s.closed && s.free && self.fired > 10.0 {
            if rpm > (1.9 * target).max(resume + 400.0) { self.cut = true; } else if rpm < resume { self.cut = false; }
        } else { self.cut = false; }

        if self.cut { self.since_cut = 0.0; } else { self.since_cut += rpm / 120.0 * h; }
        let running = !crank && self.fired > 1.5;
        let e = (set - s.rpm_fast) / set;
        let em = (target - rpm) / target;
        let hold = s.free && s.closed && running && !self.cut;
        // actionneur d'air : pre-commande x (1 + integrale). Aucun terme rapide en regime etabli : l'air agit avec
        // un cycle (ou un remplissage de plenum) de retard et ferait pomper le regime.
        self.settled = if hold { self.settled + h } else { 0.0 };
        if self.settled > 1.2 && self.fired > 8.0 && em < 0.4 && (em > 0.0 && self.slope < 0.5 * target || em < 0.0 && self.slope > -0.12 * target) {
            let rate = if self.advance <= SPARK_MIN + 1.0 { 3.0 * AIR_KI } else { AIR_KI };
            let step = rate * em.max(-0.5) * h;
            if (step > 0.0 && self.integral < 2.0) || (step < 0.0 && self.integral > -0.7) { self.integral += step; }
        }
        let base = self.need(cfg, mech, target) * (1.0 + self.integral);
        let m = if crank { 0.35 * full } else {
            base + if self.fired < 3.0 { 0.20 * full } else { 0.4 * base * (-(self.fired - 3.0) / 6.0).exp() }
        };
        // amortisseur : au-dessus du ralenti le debit suit le regime, la charge par cycle reste inflammable ;
        // anti-calage : sous 0,85 fois la consigne l'air s'ouvre franchement
        if !hold || self.fired < 10.0 { self.follow = 2.5; } else { self.follow += (1.0 - self.follow) * (h / FOLLOW_TAU).min(1.0); }
        let follow = (rpm / target).clamp(1.0, self.follow);
        // regulation de charge : proportionnelle a l'ecart, avec avance de phase egale au retard de remplissage
        // (le volume aval du papillon doit etre rempli avant que le cylindre ne le voie)
        let fall = -self.slope / target;
        let trim = if hold { (1.0 + (self.air_kp - 1.0) * em + self.air_kp * self.air_lag * fall + 4.0 * (e - 0.15 + 0.05 * fall).clamp(0.0, 0.3)).clamp(0.4, 3.0) } else { 1.0 };
        let cmd = self.section(m * target * follow * trim);
        self.leak += (cmd - self.leak) * (h / VALVE_TAU).min(1.0);

        // avance de ralenti : base retardee (reserve de couple), correction proportionnelle a l'ecart et a la pente
        self.advance = if hold {
            let d = (-self.slope / set * SPARK_KP * 60.0 / target).clamp(-20.0, 40.0);
            (IDLE_SPARK + SPARK_KP * e + d).clamp(SPARK_MIN, self.mbt.clamp(20.0, 40.0))
        } else if s.free && self.fired < 3.0 { START_SPARK } else { 99.0 };
    }
}
