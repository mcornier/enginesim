//! Moteur 2 temps : lumieres, carter-pompe, transferts, balayage. Sous-module de `cylinder` (acces a son etat).
//!
//! Angles : `phi` = degres apres PMH, dans [-180, 180[ ; chaque tour est un cycle complet, de fermeture
//! d'echappement (EC) a fermeture d'echappement. La fenetre moteur reste 0..720 (deux combustions).
//!
//! * Carter 0D par cylindre : V = Vmin + A (course - x) ; Vmin donne par le rapport de compression primaire.
//!   L'admission (reseau 1D) y debouche par `Inlet` ; le cylindre n'echange avec le reseau que par l'echappement.
//! * Transferts : colonne de gaz inertielle (longueur, section) entre carter et cylindre. Le gaz brule refoule a
//!   l'ouverture est garde en tete de conduit et ressort le premier.
//! * Balayage a deux zones (Benson et Brandham 1969 : deplacement, melange, court-circuit) : la charge neuve et
//!   l'ancien gaz ont chacun leur temperature ; la composition a la lumiere d'echappement est `exit_fraction`.
//!   A la fermeture de l'echappement les zones se melangent.
//! Rien ici ne decide de la suralimentation par le pot : elle vient de la pression du reseau a la lumiere.
use super::{energy, Acc, CylTelemetry, CylinderModel, Row, CA50_TARGET, R_AIR, R_BURNT, RICH_PENALTY, R_WALL, T_COOLANT, T_MAX, T_MIN, KNOCK_TARGET};
use crate::combustion::BurnCtx;
use crate::config::{CycleKind, EngineConfig, ExSource, FuelSystem, IgnitionKind, Induction, TwoStroke};
use crate::fuel::{advance, CylControl};
use crate::kinematics::Kinematics;
use crate::ports::{CylBoundary, CylFlows};
use crate::reed::Inlet;
use crate::valve::curve;
use serde::Serialize;
use std::f64::consts::PI;

/// Coefficients de debit des lumieres (bancs publies : 0,7 a 0,85).
const CD_EXHAUST: f64 = 0.78;
const CD_TRANSFER: f64 = 0.75;
/// Part de la charge neuve qui file directement a l'echappement (boucle bien orientee : 2 a 8 %).
const SHORT_CIRCUIT: f64 = 0.03;
/// Section moyenne du conduit de transfert / section de ses lumieres (il converge vers le cylindre).
const DUCT_RATIO: f64 = 1.25;
/// Carter : echange (W/m2/K) brasse par le vilebrequin, temperature de paroi.
const H_CRANKCASE: f64 = 130.0;
const T_CRANKCASE: f64 = 345.0;

// ---------------------------------------------------------------- configuration
impl EngineConfig {
    pub fn is_two_stroke(&self) -> bool { self.cycle == CycleKind::TwoStroke && self.two_stroke.is_some() }
    /// Angle d'un cycle thermodynamique (rad) : 4 pi en 4 temps, 2 pi en 2 temps. PME = couple x angle / cylindree.
    pub fn cycle_rad(&self) -> f64 { if self.is_two_stroke() { 2.0 * PI } else { 4.0 * PI } }
    /// Combustions par cylindre dans la fenetre de 720 deg.
    pub fn cycles_per_720(&self) -> f64 { if self.is_two_stroke() { 2.0 } else { 1.0 } }
}

/// Controle du bloc 2 temps (messages affichables).
pub fn check(c: &EngineConfig) -> Result<(), String> {
    if c.cycle != CycleKind::TwoStroke { return Ok(()); }
    let Some(t) = &c.two_stroke else { return Err("Moteur 2 temps : le bloc « two_stroke » (lumières, carter, admission) est absent.".into()) };
    let range = |what: &str, v: f64, lo: f64, hi: f64, unit: &str| if v >= lo && v <= hi { Ok(()) } else { Err(format!("2 temps, {what} : {v} {unit} hors limites ({lo} à {hi} {unit}).")) };
    if c.ignition_kind != IgnitionKind::Spark { return Err("2 temps : seul l'allumage commandé est pris en charge.".into()); }
    if c.fueling.system != FuelSystem::Carburetor { return Err("2 temps : seule l'alimentation par carburateur est prise en charge.".into()); }
    if c.turbo.is_some() { return Err("2 temps : la suralimentation par turbocompresseur n'est pas prise en charge.".into()); }
    range("durée d'ouverture d'échappement", t.exhaust_duration_deg, 100.0, 230.0, "°")?;
    range("durée d'ouverture des transferts", t.transfer_duration_deg, 60.0, 180.0, "°")?;
    if t.transfer_duration_deg >= t.exhaust_duration_deg { return Err("2 temps : l'échappement doit s'ouvrir avant les transferts (durée plus longue).".into()); }
    range("largeur de lumière d'échappement", t.exhaust_port_width_mm, 3.0, 2.0 * c.bore_mm, "mm")?;
    range("largeur totale des transferts", t.transfer_port_width_mm, 3.0, PI * c.bore_mm, "mm")?;
    range("qualité d'écoulement", t.flow_quality, 0.05, 1.3, "")?;
    range("rapport de compression du carter", t.crankcase_compression, 1.05, 2.5, "")?;
    range("longueur des transferts", t.transfer_length_mm, 5.0, 400.0, "mm")?;
    range("taux d'huile", t.oil_ratio, 0.0, 0.2, "")?;
    if t.power_valve.len() > 64 { return Err("2 temps, valve à l'échappement : trop de points (64 au plus).".into()); }
    for p in &t.power_valve {
        range("valve à l'échappement, régime", p[0], 0.0, 40_000.0, "tr/min")?;
        range("valve à l'échappement, fraction de hauteur", p[1], 0.3, 1.0, "")?;
    }
    if t.power_valve.windows(2).any(|w| w[1][0] <= w[0][0]) { return Err("2 temps, valve à l'échappement : les régimes doivent être croissants.".into()); }
    match t.induction {
        Induction::Reed { petals, width_mm, length_mm, thickness_mm, max_lift_mm } => {
            range("nombre de lames de clapet", petals as f64, 1.0, 32.0, "")?;
            range("largeur de lame", width_mm, 2.0, 150.0, "mm")?;
            range("longueur libre de lame", length_mm, 5.0, 150.0, "mm")?;
            range("épaisseur de lame", thickness_mm, 0.05, 3.0, "mm")?;
            range("levée maximale de lame", max_lift_mm, 0.5, 40.0, "mm")
        }
        Induction::PistonPort { duration_deg, width_mm } => {
            range("durée d'admission par la jupe", duration_deg, 60.0, 240.0, "°")?;
            range("largeur de la lumière d'admission", width_mm, 3.0, 2.0 * c.bore_mm, "mm")
        }
        Induction::RotaryValve { open_deg, close_deg, area_mm2 } => {
            range("ouverture du distributeur avant PMH", open_deg, 30.0, 220.0, "°")?;
            range("fermeture du distributeur après PMH", close_deg, 0.0, 120.0, "°")?;
            range("section du distributeur", area_mm2, 10.0, 20_000.0, "mm²")
        }
    }
}

// ---------------------------------------------------------------- lumieres
/// Groupe de `n` fenetres rectangulaires a coins arrondis, decouvertes par le haut.
#[derive(Clone, Copy, Debug)]
pub struct PortWindow { w: f64, pub height: f64, n: f64, r: f64 }

impl PortWindow {
    /// `width` : largeur totale (m), repartie sur `n` fenetres.
    pub fn new(width: f64, height: f64, n: u32) -> PortWindow {
        let w = width / n as f64;
        PortWindow { w, height, n: n as f64, r: 0.30 * height.min(w) }
    }
    /// Section geometrique (m2) decouverte sur `h` ; `frac` : fraction de hauteur laissee par la valve.
    pub fn section(&self, h: f64, frac: f64) -> f64 {
        let hh = self.height * frac;
        let h = h.min(hh);
        if h <= 0.0 { return 0.0; }
        let r = self.r.min(0.5 * hh);
        // surface perdue dans un coin sur les `y` premiers metres
        let lost = |y: f64| {
            let y = y.clamp(0.0, r);
            let f = |t: f64| 0.5 * (t * (r * r - t * t).max(0.0).sqrt() + r * r * (t / r).clamp(-1.0, 1.0).asin());
            if r <= 0.0 { 0.0 } else { r * y - (f(r) - f(r - y)) }
        };
        let bottom = lost(r) - lost(hh - h); // coins bas, a partir de hh - r
        self.n * (self.w * h - 2.0 * lost(h) - 2.0 * if h > hh - r { bottom } else { 0.0 })
    }
}

/// Fraction volumique de charge neuve dans le gaz qui sort, pour une fraction `x` dans le cylindre.
/// x petit : deplacement (seul le court-circuit sort) ; x -> 1 : melange. A volume et temperature constants,
/// le rendement de balayage vaut ~0,73 pour un taux de balayage de 1 (melange parfait : 0,63 ; boucles usuelles : 0,70-0,80).
#[inline]
pub fn exit_fraction(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    SHORT_CIRCUIT + (1.0 - SHORT_CIRCUIT) * x * x * x * (3.0 - 2.0 * x)
}

// ---------------------------------------------------------------- etat
/// Mesures du dernier cycle 2 temps.
#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct TwoStrokeTele {
    /// Charge neuve piegee / masse piegee.
    pub scavenging_eff: f64,
    /// Charge neuve piegee / charge neuve passee par les transferts ; bornee a 1 (apres un rate, du melange imbrule revient du pot).
    pub trapping_eff: f64,
    /// Charge neuve passee par les transferts / (densite ambiante x cylindree).
    pub delivery_ratio: f64,
    /// Charge neuve piegee / (densite ambiante x cylindree).
    pub charging_eff: f64,
    pub p_crank_max_bar: f64,
    pub p_crank_min_bar: f64,
    /// Travail du carter-pompe (bar, negatif = consomme).
    pub crankcase_mep_bar: f64,
}

/// Volume 0D simple (carter).
#[derive(Clone, Copy, Debug)]
struct Gas { m: [f64; 3], u: f64, t: f64, p: f64, r: f64, gamma: f64, v: f64 }
impl Gas {
    fn mass(&self) -> f64 { self.m[0] + self.m[1] + self.m[2] }
    fn close(&mut self, tab: &[Row], rf: f64) {
        let mt = self.mass();
        let mut cv = 1.0;
        for _ in 0..6 {
            let (u, c) = energy(tab, self.t, &self.m);
            cv = c;
            let d = (self.u - u) / c;
            self.t = (self.t + d).clamp(T_MIN, T_MAX);
            if d.abs() < 0.01 { break; }
        }
        self.r = (self.m[0] * R_AIR + self.m[1] * R_BURNT + self.m[2] * rf) / mt;
        self.p = mt * self.r * self.t / self.v;
        self.gamma = 1.0 + self.r * mt / cv;
    }
}

/// Paquet de gaz : masses et energie interne.
#[derive(Clone, Copy, Debug, Default)]
struct Parcel { m: [f64; 3], t: f64 }
impl Parcel {
    fn mass(&self) -> f64 { self.m[0] + self.m[1] + self.m[2] }
    fn add(&mut self, dm: f64, y: &[f64; 3], t: f64) {
        let m = self.mass();
        self.t = if m + dm > 0.0 { (m * self.t + dm * t) / (m + dm) } else { t };
        for k in 0..3 { self.m[k] += dm * y[k]; }
    }
    /// Retire `dm` (borne a la masse presente) ; rend la composition.
    fn take(&mut self, dm: f64) -> ([f64; 3], f64) {
        let m = self.mass();
        if m <= 1e-15 { return ([1.0, 0.0, 0.0], 0.0); }
        let y = self.m.map(|x| x / m);
        let d = dm.min(m);
        for k in 0..3 { self.m[k] = (self.m[k] - d * y[k]).max(0.0); }
        (y, d)
    }
}

#[derive(Clone, Debug)]
pub struct TwoState {
    kin: Kinematics,
    ex: PortWindow,
    tr: PortWindow,
    q_ex: f64,
    q_tr: f64,
    a_pipe: f64,
    valve: Vec<[f64; 2]>,
    pub inlet: Inlet,
    cc: Gas,
    v_min: f64,
    s_wall: f64,
    // conduit de transfert
    duct_a: f64,
    duct_l: f64,
    mdot: f64,
    slug: Parcel,
    // zones du balayage
    fresh: Parcel,
    t_old: f64,
    scavenging: bool,
    /// gaz present a la lumiere d'echappement : fractions, temperature, part de la zone neuve
    exit: ([f64; 3], f64, f64),
    /// rapport d'ouverture de la valve et angle d'ouverture d'echappement (deg apres PMH)
    frac: f64,
    eo: f64,
    phi: f64,
    rho_amb: f64,
    delivered: f64,
    delivered_prev: f64,
    drawn: f64,
    w_cc: f64,
    pcc: (f64, f64),
    scav: TwoStrokeTele,
}

/// Angle (deg apres PMH, 0..180) ou le piston est descendu de `x`.
fn angle_at(kin: &Kinematics, x: f64) -> f64 {
    let (mut a, mut b) = (0.0, 180.0);
    for _ in 0..40 { let m = 0.5 * (a + b); if kin.piston_x(m) < x { a = m } else { b = m } }
    0.5 * (a + b)
}
/// Angle local 0..720 -> degres apres PMH, [-180, 180[.
#[inline]
pub fn after_tdc(theta: f64) -> f64 { (theta + 180.0).rem_euclid(360.0) - 180.0 }
#[inline]
fn crossed360(phi: f64, dth: f64, ev: f64) -> bool { dth > 0.0 && (ev - phi).rem_euclid(360.0) < dth }

pub fn windows(kin: &Kinematics, t: &TwoStroke) -> (PortWindow, PortWindow) {
    let h = |dur: f64| (kin.stroke() - kin.piston_x(180.0 - 0.5 * dur)).max(1e-4);
    (PortWindow::new(t.exhaust_port_width_mm * 1e-3, h(t.exhaust_duration_deg), 1),
     PortWindow::new(t.transfer_port_width_mm * 1e-3, h(t.transfer_duration_deg), 5))
}

impl TwoState {
    pub fn new(cfg: &EngineConfig, i: usize) -> Option<TwoState> {
        if !cfg.is_two_stroke() { return None; }
        let t = cfg.two_stroke.as_ref()?;
        let kin = Kinematics::new(cfg, i);
        let (ex, tr) = windows(&kin, t);
        let a_pipe: f64 = cfg.exhaust.pipes.iter().filter(|p| p.from == ExSource::Cylinder(i)).filter_map(|p| p.segments.first())
            .map(|s| PI / 4.0 * (s.d_in_mm * 1e-3).powi(2)).sum();
        let (pa, ta) = (cfg.operating.ambient_pa, cfg.operating.ambient_k);
        let v_min = kin.swept_volume() / (t.crankcase_compression - 1.0).max(0.02);
        let mut s = TwoState {
            ex, tr, q_ex: CD_EXHAUST * t.flow_quality, q_tr: CD_TRANSFER * t.flow_quality, a_pipe,
            valve: t.power_valve.clone(), inlet: Inlet::new(&t.induction, &kin), kin,
            cc: Gas { m: [0.0; 3], u: 0.0, t: ta, p: pa, r: R_AIR, gamma: 1.4, v: v_min },
            v_min, s_wall: 6.0 * v_min.powf(2.0 / 3.0) + 2.0 * kin.area(),
            duct_a: DUCT_RATIO * tr.section(tr.height, 1.0), duct_l: t.transfer_length_mm * 1e-3, mdot: 0.0, slug: Parcel::default(),
            fresh: Parcel::default(), t_old: ta, scavenging: false, exit: ([1.0, 0.0, 0.0], ta, 0.0),
            frac: 1.0, eo: 90.0, phi: 0.0, rho_amb: pa / (R_AIR * ta), delivered: 0.0, delivered_prev: 0.0, drawn: 0.0,
            w_cc: 0.0, pcc: (f64::INFINITY, 0.0), scav: TwoStrokeTele::default(),
        };
        s.frac = curve(&s.valve, 0.0, 1.0).clamp(0.2, 1.0);
        s.eo = angle_at(&s.kin, s.kin.stroke() - s.frac * s.ex.height);
        Some(s)
    }
    fn set_valve(&mut self, rpm: f64) {
        if self.valve.is_empty() { return; }
        let f = curve(&self.valve, rpm, 1.0).clamp(0.2, 1.0);
        if (f - self.frac).abs() > 1e-4 { self.frac = f; self.eo = angle_at(&self.kin, self.kin.stroke() - f * self.ex.height); }
    }
    fn valve_at(&self, rpm: f64) -> f64 { curve(&self.valve, rpm, 1.0).clamp(0.2, 1.0) }
    /// Sections geometriques (transferts, echappement), m2.
    pub fn sections(&self, phi: f64, rpm: f64) -> (f64, f64) {
        let up = self.kin.stroke() - self.kin.piston_x(phi);
        let f = self.valve_at(rpm);
        (self.tr.section(self.tr.height - up, 1.0), self.ex.section(f * self.ex.height - up, f))
    }
    fn effective(&self, phi: f64) -> (f64, f64) {
        let up = self.kin.stroke() - self.kin.piston_x(phi);
        let a = self.q_ex * self.ex.section(self.frac * self.ex.height - up, self.frac);
        (self.q_tr * self.tr.section(self.tr.height - up, 1.0), a.min(0.92 * self.a_pipe))
    }
    fn crank_volume(&self, x: f64) -> f64 { self.v_min + self.kin.area() * (self.kin.stroke() - x) }
    /// Masses du carter, conduits de transfert compris [air, brules, carburant].
    pub fn crankcase_species(&self) -> [f64; 3] { self.cc.m }
}

impl CylinderModel {
    pub fn two_stroke(&self) -> Option<&TwoState> { self.two.as_deref() }

    pub(super) fn init_two(&mut self, p: f64, t: f64, v: f64) {
        let (tab, rf) = (self.tab, self.fuel.fuel.r_vapour);
        let vc = self.v_clear();
        let Some(s) = self.two.as_mut() else { return };
        let x = (v - vc) / s.kin.area();
        s.cc.v = s.crank_volume(x);
        s.cc.m = [p * s.cc.v / (R_AIR * t), 0.0, 0.0];
        s.cc.t = t;
        s.cc.u = energy(tab, t, &s.cc.m).0;
        s.cc.close(tab, rf);
        s.exit = ([1.0, 0.0, 0.0], t, 0.0);
    }
    fn v_clear(&self) -> f64 { self.two.as_ref().map_or(0.0, |s| s.kin.clearance_volume()) }

    /// Pression sous le piston : carter en 2 temps, `ambient` sinon.
    #[inline]
    pub fn under_piston(&self, ambient: f64) -> f64 { self.two.as_ref().map_or(ambient, |s| s.cc.p) }

    /// Etat du carter vu par l'admission (section de l'admission comprise).
    pub fn crankcase(&self) -> Option<CylBoundary> {
        let s = self.two.as_ref()?;
        let mt = s.cc.mass();
        Some(CylBoundary { p: s.cc.p, t: s.cc.t, yb: s.cc.m[1] / mt, yf: s.cc.m[2] / mt, gamma: s.cc.gamma, r: s.cc.r,
                           area_in: s.inlet.area(s.phi, s.kin.piston_x(s.phi)), area_ex: 0.0 })
    }
    /// Etat au debouche des transferts : pression, temperature, vitesse (m/s, + vers le cylindre), fraction brulee.
    pub fn transfer_state(&self) -> Option<(f64, f64, f64, f64)> {
        let s = self.two.as_ref()?;
        let open = s.effective(s.phi).0 > 0.0;
        let (p, t) = if open { (self.p, if s.mdot < 0.0 { self.t } else { s.cc.t }) } else { (s.cc.p, s.cc.t) };
        let rho = p / (R_AIR * t);
        let yb = if s.slug.mass() > 0.0 { s.slug.m[1] / s.slug.mass() } else { s.cc.m[1] / s.cc.mass() };
        Some((p, t, s.mdot / (rho * s.duct_a), yb))
    }
    /// Traces affichees : levees (mm) en 4 temps, sections (mm2) des transferts et de l'echappement en 2 temps.
    pub fn opening_trace(&self, theta: f64, rpm: f64) -> (f64, f64) {
        match &self.two {
            None => (self.intake.lift(theta, rpm) * 1e3, self.exhaust.lift(theta, rpm) * 1e3),
            Some(s) => { let (a, b) = s.sections(after_tdc(theta), rpm); (a * 1e6, b * 1e6) }
        }
    }

    pub(super) fn boundary_two(&self, s: &TwoState, theta: f64) -> CylBoundary {
        let phi = after_tdc(theta);
        let (y, t, _) = s.exit;
        CylBoundary { p: self.p, t, yb: y[1], yf: y[2], gamma: self.gamma, r: self.r,
                      area_in: s.inlet.area(phi, s.kin.piston_x(phi)), area_ex: s.effective(phi).1 }
    }

    /// Clapets : avant `Network::step`, avec la pression du conduit d'admission.
    pub(super) fn inlet_two(&mut self, dt: f64, p_port: f64) {
        if let Some(s) = self.two.as_mut() { let dp = p_port - s.cc.p; s.inlet.step(dt, dp); }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn step_two(&mut self, dt: f64, theta0: f64, theta1: f64, rpm: f64, v0: f64, v1: f64, flows: &CylFlows, ctl: &CylControl) {
        let Some(mut s) = self.two.take() else { return };
        self.v = v0;
        let dth = advance(theta0, theta1);
        let phi0 = after_tdc(theta0);
        s.set_valve(rpm);

        // fermeture de l'echappement : fin du cycle precedent, charge connue
        if crossed360(phi0, dth, -s.eo) {
            self.end_cycle_two(&mut s, rpm);
            self.ivc = (self.p, self.t, v0);
            self.trapped = self.m;
            self.motored = None;
            s.scavenging = false;
            s.fresh = Parcel::default();
            let map = self.ignition_map.eval(rpm, ctl.load);
            let on = ctl.ignition && !self.dead;
            let mut adv = map;
            if self.auto {
                let c = self.burn_ctx(dt, 360.0 - s.eo, dth, rpm.max(100.0), false);
                self.span = self.burn.half_burn(&c);
                if self.span.is_finite() && self.span > 0.0 { self.advance = (self.span_gain * self.span - CA50_TARGET).clamp(-5.0, 45.0); }
                adv = self.advance - self.retard;
            }
            self.burn.schedule(adv.min(ctl.max_advance).clamp(-20.0, 65.0), on);
        }
        if crossed360(phi0, dth, s.eo) { s.t_old = self.t; }
        // PMB : air aspire pendant le tour, pour le dosage du carburateur
        if crossed360(phi0, dth, 180.0) { self.fuel.on_intake_closed(s.drawn, self.m[0]); s.drawn = 0.0; }

        let fine = self.burn.active() || (phi0 > -70.0 && phi0 < 20.0) || phi0.abs() > s.eo - 2.0;
        let n = ((dth.abs() / if fine { 1.0 } else { 2.0 }).ceil() as usize).clamp(1, 24);
        let h = dt / n as f64;
        let dv = (v1 - v0) / n as f64;
        let dths = dth / n as f64;
        let closed = phi0.abs() < s.eo;
        let (hc, ht_dt) = self.wall_two(rpm, closed, h);
        let latent = self.fuel.gas_cooling() * self.fuel.fuel.latent;
        let (tab, rf, afr) = (self.tab, self.fuel.fuel.r_vapour, self.fuel.fuel.afr);
        let vc = s.kin.clearance_volume();

        for k in 0..n {
            let phi = phi0 + k as f64 * dths;
            let th = 360.0 + phi; // 180..540 : repere des modeles de combustion
            let p0 = self.p;
            let mut du = 0.0;

            // --- echappement (debit du reseau)
            let f = &flows.exhaust;
            if f.mdot > 0.0 {
                let m0 = self.m;
                du += self.exchange(f, h, &m0, 0.0); // reflux : rejoint la zone ancienne
            } else if f.mdot < 0.0 {
                let mt = self.mass();
                let dm = (-f.mdot * h).min(0.5 * mt);
                let (_, t, share) = s.exit;
                // part prise a la zone neuve, le reste a l'ancienne ; jamais plus que ce qui est present
                let (yn, dn) = s.fresh.take(dm * share);
                let rest = dm - dn;
                let mut out = [0.0; 3];
                let old: [f64; 3] = std::array::from_fn(|j| (self.m[j] - dn * yn[j] - s.fresh.m[j]).max(0.0));
                let mo = old.iter().sum::<f64>().max(1e-15);
                for j in 0..3 { out[j] = (dn * yn[j] + rest * old[j] / mo).min(self.m[j]); }
                let e = energy(tab, t, &out).0 + (out[0] * R_AIR + out[1] * R_BURNT + out[2] * rf) * t;
                for j in 0..3 { self.m[j] -= out[j]; }
                du -= e;
                self.audit.enthalpy -= e;
                self.acc.m_out += dm;
                self.acc.mt_out += dm * t;
            }

            // --- admission dans le carter
            let mut dq = 0.0;
            let f = &flows.intake;
            if f.mdot != 0.0 {
                let mt = s.cc.mass();
                let dm = (f.mdot * h).max(-0.5 * mt);
                let (y, t) = if dm > 0.0 { let (b, v) = (f.yb.clamp(0.0, 1.0), f.yf.clamp(0.0, 1.0)); ([(1.0 - b - v).max(0.0), b, v], f.t0) }
                             else { (s.cc.m.map(|x| x / mt), s.cc.t) };
                let r = if dm > 0.0 { y[0] * R_AIR + y[1] * R_BURNT + y[2] * rf } else { s.cc.r };
                dq += dm * (energy(tab, t, &y).0 + r * t) - if dm > 0.0 { dm * y[2] * latent } else { 0.0 };
                for j in 0..3 { s.cc.m[j] = (s.cc.m[j] + dm * y[j]).max(0.0); }
                s.drawn += dm * y[0];
                self.fuel.draw(dm * y[0]);
            }

            // --- transferts : inertie de la colonne, perte a la lumiere (implicite)
            let (ae, _) = s.effective(phi + 0.5 * dths);
            if ae > 1e-9 {
                if !s.scavenging { s.scavenging = true; s.fresh = Parcel { m: [0.0; 3], t: s.cc.t }; }
                let dp = s.cc.p - self.p;
                let a = s.duct_a / s.duct_l;
                let (pu, tu, ru) = if s.mdot + a * h * dp >= 0.0 { (s.cc.p, s.cc.t, s.cc.r) } else { (self.p, self.t, self.r) };
                let kq = ru * tu / (2.0 * pu * ae * ae) * a * h;
                let q = s.mdot + a * h * dp;
                let m1 = q.signum() * ((1.0 + 4.0 * kq * q.abs()).sqrt() - 1.0) / (2.0 * kq);
                let sonic = 0.684 * ae * pu / (ru * tu).sqrt();
                s.mdot = m1.clamp(-sonic, sonic);
                let dm = s.mdot * h;
                if dm > 0.0 {
                    let (ys, d0) = s.slug.take(dm);
                    let ts = s.slug.t;
                    if d0 > 0.0 { dq -= self.deliver(&mut s, d0, &ys, ts, &mut du); }
                    let rest = dm.min(0.3 * s.cc.mass()) - d0;
                    if rest > 0.0 {
                        let y: [f64; 3] = std::array::from_fn(|j| (s.cc.m[j] - s.slug.m[j]).max(0.0));
                        let mt = y.iter().sum::<f64>().max(1e-15);
                        let tc = s.cc.t;
                        dq -= self.deliver(&mut s, rest, &y.map(|v| v / mt), tc, &mut du);
                        s.delivered += rest * (y[0] + y[2]) / mt;
                    }
                } else if dm < 0.0 {
                    let mt = self.mass();
                    let dm = (-dm).min(0.3 * mt);
                    let y = self.m.map(|x| x / mt);
                    let e = dm * (energy(tab, self.t, &y).0 + self.r * self.t);
                    for j in 0..3 { self.m[j] -= dm * y[j]; s.cc.m[j] += dm * y[j]; }
                    let fr = s.fresh.mass() / mt;
                    s.fresh.take(dm * fr);
                    s.slug.add(dm, &y, self.t);
                    // le conduit plein deborde dans le carter
                    let cap = s.cc.p * s.duct_a * s.duct_l / (R_AIR * s.slug.t);
                    let over = s.slug.mass() - cap;
                    if over > 0.0 { s.slug.take(over); }
                    du -= e;
                    dq += e;
                    self.audit.enthalpy -= e;
                }
            } else { s.mdot = 0.0; }

            // --- combustion
            if dths > 0.0 && phi > -s.eo && phi < s.eo + 2.0 {
                let c = self.burn_ctx(h, th, dths, rpm, phi > s.eo);
                if self.motored.is_none() && (self.burn.active() || phi > 0.0) { self.motored = Some((self.p, self.v)); }
                if !self.burn.active() {
                    let ph = self.m[2] * afr / self.m[0].max(1e-12);
                    self.heat_factor = 1.0 - RICH_PENALTY * (ph - 1.0).clamp(0.0, 1.0);
                }
                let dm = self.burn.heat_release(&c).min(self.m[2]).min(self.m[0] / afr);
                if dm > 0.0 {
                    self.m[2] -= dm;
                    self.m[0] -= dm * afr;
                    self.m[1] += dm * (1.0 + afr);
                    let q = dm * self.fuel.fuel.lhv * self.heat_factor;
                    du += q;
                    self.audit.heat += q;
                    self.acc.burnt += dm;
                    self.curve.push((phi + dths, self.acc.burnt));
                }
            }

            // --- parois
            let al = 4.0 * (self.v + 0.5 * dv) / self.bore;
            let ah = 1.15 * self.a_bore;
            let q = hc * h * (ah * (self.t - self.t_wall[0]) + self.a_bore * (self.t - self.t_wall[1]) + al * (self.t - self.t_wall[2]));
            du -= q;
            self.acc.wall += q;
            self.audit.wall += q;
            dq += H_CRANKCASE * s.s_wall * (T_CRANKCASE - s.cc.t) * h;

            // --- travail : cylindre, puis carter (volumes opposes)
            let vn = self.v + dv;
            let p_est = p0 * (1.0 - self.gamma * dv / (self.v + 0.5 * dv)) + (self.gamma - 1.0) * du / vn;
            let w0 = 0.5 * (p0 + p_est.max(0.2 * p0)) * dv;
            self.u += du - w0;
            self.v = vn;
            self.close_state();
            let w = 0.5 * (p0 + self.p) * dv;
            self.u += w0 - w;
            self.close_state();
            self.audit.work += w;
            self.acc.w_hp += w;
            if self.p > self.acc.pmax { self.acc.pmax = self.p; self.acc.pmax_deg = after_tdc(phi + dths); }

            let g0 = s.cc.p;
            let x1 = (vn - vc) / s.kin.area();
            s.cc.v = s.crank_volume(x1);
            let pe = g0 * (1.0 + s.cc.gamma * dv / s.cc.v) + (s.cc.gamma - 1.0) * dq / s.cc.v;
            let wc0 = -0.5 * (g0 + pe) * dv;
            s.cc.u += dq - wc0;
            s.cc.close(tab, rf);
            let wc = -0.5 * (g0 + s.cc.p) * dv;
            s.cc.u += wc0 - wc;
            s.cc.close(tab, rf);
            s.w_cc += wc;
            s.pcc = (s.pcc.0.min(s.cc.p), s.pcc.1.max(s.cc.p));
            let kc = (s.cc.p / g0).powf(0.286);
            s.slug.t *= kc;
            // zones : detente / compression isentropique
            let ks = (self.p / p0).powf(1.0 - 1.0 / self.gamma);
            s.t_old = (s.t_old * ks).clamp(T_MIN, T_MAX);
            s.fresh.t = (s.fresh.t * ks).clamp(T_MIN, T_MAX);
        }
        s.phi = after_tdc(phi0 + dth);
        self.acc.s_h += hc * dt;
        self.acc.s_ht += ht_dt * n as f64;
        self.acc.time += dt;
        self.exit_state(&mut s);
        self.two = Some(s);
    }

    /// Fait entrer `dm` dans le cylindre depuis le carter ; rend l'energie retiree au carter.
    fn deliver(&mut self, s: &mut TwoState, dm: f64, y: &[f64; 3], t: f64, du: &mut f64) -> f64 {
        let r = y[0] * R_AIR + y[1] * R_BURNT + y[2] * self.fuel.fuel.r_vapour;
        let e = dm * (energy(self.tab, t, y).0 + r * t);
        for j in 0..3 { let d = (dm * y[j]).min(s.cc.m[j]); s.cc.m[j] -= d; self.m[j] += d; }
        s.fresh.add(dm, y, t);
        *du += e;
        self.audit.enthalpy += e;
        e
    }

    /// Composition et temperature du gaz qui se presente a la lumiere d'echappement.
    fn exit_state(&self, s: &mut TwoState) {
        let mt = self.mass();
        let y = self.m.map(|x| x / mt);
        let mf = s.fresh.mass().min(mt);
        let mo = mt - mf;
        if !s.scavenging || mf < 1e-4 * mt || mo < 1e-4 * mt { s.exit = (y, self.t, mf / mt); return; }
        // la temperature moyenne est celle du bilan ; l'ecart entre zones est repris par la zone ancienne, puis la neuve
        let tf = s.fresh.t.min(self.t);
        let to = ((mt * self.t - mf * tf) / mo).clamp(self.t, 1.3 * s.t_old.max(self.t));
        let tf = ((mt * self.t - mo * to) / mf).clamp(200.0, self.t);
        s.t_old = to;
        s.fresh.t = tf;
        let x = mf * tf / (mf * tf + mo * to);
        let e = exit_fraction(x);
        let share = (e / tf) / (e / tf + (1.0 - e) / to);
        let yn = s.fresh.m.map(|v| v / mf);
        let yo: [f64; 3] = std::array::from_fn(|j| (self.m[j] - s.fresh.m[j]).max(0.0) / mo);
        s.exit = (std::array::from_fn(|j| share * yn[j] + (1.0 - share) * yo[j]), share * tf + (1.0 - share) * to, share);
    }

    fn burn_ctx(&self, dt: f64, theta: f64, dtheta: f64, rpm: f64, quench: bool) -> BurnCtx {
        BurnCtx { dt, theta, dtheta, rpm, p: self.p, t: self.t, v: self.v, gamma: self.gamma,
                  m_air: self.m[0], m_fuel: self.m[2], m_burnt: self.m[1], injected: 0.0, planned: 0.0, quench, spray: Default::default() }
    }

    fn wall_two(&self, rpm: f64, closed: bool, h: f64) -> (f64, f64) {
        // meme correlation que le 4 temps, angle de renvoi dans la phase correspondante
        self.wall_coefficient(rpm, if closed { 360.0 } else { 0.0 }, h)
    }

    fn end_cycle_two(&mut self, s: &mut TwoState, _rpm: f64) {
        let a = self.acc;
        let info = self.burn.info();
        let total = self.trapped[2];
        let mt: f64 = self.trapped.iter().sum();
        let afr = self.fuel.fuel.afr;
        self.set_marks(a.burnt);
        let bar = 1e-5 / self.vd;
        let lambda = if total > 1e-10 { self.trapped[0] / (total * afr) } else { 0.0 };
        let w_cc = s.w_cc;
        let scav = TwoStrokeTele { crankcase_mep_bar: w_cc * bar, p_crank_min_bar: s.pcc.0 * 1e-5, p_crank_max_bar: s.pcc.1 * 1e-5, ..s.scav };
        self.tele = CylTelemetry {
            cycles: self.tele.cycles + 1,
            imep_bar: a.w_hp * bar, pmep_bar: w_cc * bar, imep_net_bar: (a.w_hp + w_cc) * bar,
            pmax_bar: a.pmax * 1e-5, pmax_deg: a.pmax_deg,
            lambda, lambda_target: 0.0,
            residual: if mt > 0.0 { self.trapped[1] / mt } else { 0.0 },
            p_ivc_bar: self.ivc.0 * 1e-5, t_ivc_k: self.ivc.1,
            ca10: self.marks[0], ca50: self.marks[1], ca90: self.marks[2],
            ignition_deg: info.ignition_deg, burn_delay_deg: info.delay_deg, burn_duration_deg: info.duration_deg,
            fired: info.fired, knock_margin: 1.0 - info.knock, knock_retard_deg: self.retard,
            air_mass: self.trapped[0], fuel_mass: total, fuel_delivered: self.fuel.total - a.fuel0,
            fuel_burnt: a.burnt, combustion_eff: if total > 0.0 { a.burnt / total } else { 0.0 },
            egt_k: if a.m_out > 0.0 { a.mt_out / a.m_out } else { self.t },
            heat_loss_j: a.wall, work_j: a.w_hp + w_cc,
            injector_duty: 0.0, film_mass: self.fuel.film_mass(),
            two: scav,
        };
        if self.auto && info.fired {
            if self.span > 0.0 {
                let g = (info.ignition_deg + info.ca50_nominal) / self.span;
                self.span_gain = (self.span_gain + 0.4 * (g - self.span_gain)).clamp(0.3, 2.0);
            }
            let e = info.knock - KNOCK_TARGET;
            self.retard = (self.retard + if e > 0.0 { (5.0 * e).min(4.0) } else { (4.0 * e).max(-0.6) }).clamp(0.0, 25.0);
        }
        if a.time > 0.0 {
            for k in 0..3 {
                let g = R_WALL[k] / a.time;
                let eq = (T_COOLANT + g * a.s_ht) / (1.0 + g * a.s_h);
                self.t_wall[k] += 0.4 * (eq.clamp(300.0, 750.0) - self.t_wall[k]);
            }
        }
        self.acc = Acc { fuel0: self.fuel.total, ..Default::default() };
        s.w_cc = 0.0;
        s.pcc = (f64::INFINITY, 0.0);
        // balayage qui vient de s'achever : concerne le cycle qui commence
        let full = s.rho_amb * self.vd;
        let m: f64 = self.mass();
        let new = self.m[0] + self.m[2];
        s.delivered_prev = s.delivered;
        s.scav = TwoStrokeTele {
            scavenging_eff: new / m, charging_eff: new / full, delivery_ratio: s.delivered / full,
            trapping_eff: if s.delivered > 1e-3 * full { (new / s.delivered).min(1.0) } else { 0.0 }, ..Default::default()
        };
        s.delivered = 0.0;
    }
}
