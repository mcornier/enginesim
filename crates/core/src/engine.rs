//! Boucle complete : reseau de gaz + cylindres + vilebrequin, calculateur, demarreur, frein.
//!
//! Un appel a `Engine::step` avance d'un pas `dt` : etats des soupapes (theta0) -> alimentation ->
//! `Network::step` -> cylindres -> couple -> vitesse. Angles en degres, theta moteur dans [0, 720[.
//!
//! Commande des gaz : `throttle` 0..1 = angle de papillon (0..90 deg) ; section = 1 - cos(angle).
use crate::config::{EngineConfig, FuelSystem, IgnitionKind, Map2, Segment, ValveSet};
use crate::cylinder::{CylTelemetry, CylinderModel};
use crate::diesel::{DieselEcu, EcuIn};
use crate::fuel::{AirPath, CylControl};
use crate::kinematics::{Kinematics, PistonState};
use crate::mechanics::Mechanics;
use crate::network::{Network, ProbeState};
use crate::ports::{CylBoundary, CylFlows};
use std::f64::consts::PI;

const DEG: f64 = 180.0 / PI;
/// Le calculateur (ralenti, coupures, frottement) travaille toutes les ~1 ms.
const ECU_PERIOD: f64 = 1.0e-3;
/// Reperes de la mesure de regime (un par 30 deg, moyenne glissante sur un cycle).
const MARKS: usize = 24;

#[derive(Clone, Copy, Debug)]
pub struct Controls {
    /// Position de la poignee / pedale, 0..1.
    pub throttle: f64,
    /// Couple resistant du frein (N.m).
    pub brake_nm: f64,
    pub ignition: bool,
    pub starter: bool,
    /// Some(regime) : regime impose (banc) ; None : vilebrequin libre.
    pub imposed_rpm: Option<f64>,
    /// Regulation de ralenti, rupteur et coupure en deceleration. Faux au banc.
    pub ecu: bool,
}
impl Default for Controls {
    fn default() -> Self { Controls { throttle: 0.0, brake_nm: 0.0, ignition: true, starter: false, imposed_rpm: None, ecu: true } }
}

/// Evenements mecaniques du pas courant, pour le bruit de structure.
#[derive(Clone, Copy, Debug, Default)]
pub struct MechEvents {
    /// Somme des pressions cylindre (Pa).
    pub p_sum: f64,
    /// Chocs du pas (soupapes sur siege, basculement de piston) : (instant en fraction de pas depuis le debut du
    /// pas precedent, 0..2 ; impulsion ponderee, N.s). L'instant exact evite le repliement des raies du son.
    pub shocks: [(f64, f64); 4],
    pub n_shocks: usize,
}
impl MechEvents {
    fn shock(&mut self, weight: f64, at: f64, impulse: f64) {
        let k = self.n_shocks.min(3);
        if self.n_shocks < 4 { self.shocks[k] = (at, 0.0); self.n_shocks += 1; }
        self.shocks[k].1 += weight * impulse;
    }
}
/// Position (0..1) de l'evenement `ev` dans l'avance [th, th+dth].
fn frac(ev: f64, th: f64, dth: f64) -> f64 {
    if dth.abs() < 1e-9 { return 0.0; }
    (((ev - th + 360.0).rem_euclid(720.0) - 360.0) / dth).clamp(0.0, 1.0)
}

pub struct Engine {
    pub cfg: EngineConfig,
    pub mech: Mechanics,
    pub cyl: Vec<CylinderModel>,
    pub net: Network,
    pub ctl: Controls,
    pub events: MechEvents,
    kin: Vec<Kinematics>,
    /// theta_local = theta + offset
    offset: Vec<f64>,
    dt: f64,
    theta: f64,
    omega: f64,
    th: Vec<f64>,
    st: Vec<PistonState>,
    vol: Vec<f64>,
    bc: Vec<CylBoundary>,
    pub flows: Vec<CylFlows>,
    m_rec: f64,
    j_const: f64,
    m_valve: [f64; 2],
    rho_amb: f64,
    carb: bool,
    steps: u64,
    time: f64,
    // mesure de regime
    marks: [f64; MARKS],
    n_marks: usize,
    rpm_cycle: f64,
    rpm_smooth: f64,
    /// moyenne sur le dernier tour, pour la regulation
    rpm_fast: f64,
    rpm_prev: f64,
    rpm_slope: f64,
    since_start: f64,
    // calculateur
    ecu_in: u32,
    ecu_every: u32,
    /// debit sonique a pleine section (kg/s) ; coefficient de debit appris
    leak_flux: f64,
    leak_k: f64,
    idle_set: f64,
    idle_raise: f64,
    misfire: f64,
    /// charge minimale au ralenti (fraction du remplissage atmospherique), apprise sur les rates
    min_air: f64,
    /// cycles allumes par cylindre depuis le lancement ; avance optimale moyenne
    fired: f64,
    /// calculateur diesel : quantite, rampe, EGR (None en allumage commande)
    diesel: Option<DieselEcu>,
    mbt: f64,
    seen: Vec<u32>,
    idle_int: f64,
    idle_cmd: f64,
    limiter: bool,
    overrun: bool,
    throttle: f64,
    cyl_ctl: CylControl,
    /// plafond d'avance au ralenti (deg avant PMH) ; 99 = inactif
    idle_advance: f64,
    /// section/regime au moment ou l'air du dernier cycle mesure est entre
    breath: Vec<[f64; 2]>,
    map: f64,
    // couples
    torque_ind: f64,
    friction: f64,
    acc_torque: f64,
    acc_angle: f64,
    acc_p: f64,
    acc_n: f64,
    mean_torque: f64,
    p_cyl_mean: f64,
}

// ------------------------------------------------------------------ controle de la configuration
fn range(what: &str, v: f64, lo: f64, hi: f64, unit: &str) -> Result<(), String> {
    if v >= lo && v <= hi { return Ok(()); }
    let u = if unit.is_empty() { String::new() } else { format!(" {unit}") };
    Err(format!("{what} : {v}{u} hors limites ({lo} à {hi}{u})."))
}
pub(crate) fn check_curve(what: &str, c: &[[f64; 2]], lo: f64, hi: f64) -> Result<(), String> {
    if c.len() > 64 { return Err(format!("{what} : trop de points (64 au plus).")); }
    for p in c { range(&format!("{what}, régime"), p[0], 0.0, 40_000.0, "tr/min")?; range(what, p[1], lo, hi, "")?; }
    if c.windows(2).any(|w| w[1][0] <= w[0][0]) { return Err(format!("{what} : les régimes doivent être croissants.")); }
    Ok(())
}
pub(crate) fn check_map(what: &str, m: &Map2, lo: f64, hi: f64) -> Result<(), String> {
    let axis = |a: &[f64]| !a.is_empty() && a.len() <= 64 && a.iter().all(|x| x.is_finite()) && a.windows(2).all(|w| w[1] > w[0]);
    if !axis(&m.rpm) || !axis(&m.load) { return Err(format!("{what} : les axes doivent être non vides et croissants.")); }
    if m.values.len() != m.load.len() || m.values.iter().any(|r| r.len() != m.rpm.len()) {
        return Err(format!("{what} : le tableau doit avoir {} lignes (charge) de {} valeurs (régime).", m.load.len(), m.rpm.len()));
    }
    for &v in m.values.iter().flatten() { range(what, v, lo, hi, "")?; }
    Ok(())
}
fn check_valve(what: &str, v: &ValveSet) -> Result<(), String> {
    range(&format!("Soupapes d'{what}, nombre par cylindre"), v.count as f64, 1.0, 8.0, "")?;
    range(&format!("Soupapes d'{what}, diamètre"), v.diameter_mm, 5.0, 200.0, "mm")?;
    range(&format!("Soupapes d'{what}, levée"), v.lift_mm, 0.5, 40.0, "mm")?;
    range(&format!("Soupapes d'{what}, ouverture"), v.open_deg, -120.0, 180.0, "°")?;
    range(&format!("Soupapes d'{what}, fermeture"), v.close_deg, -120.0, 180.0, "°")?;
    range(&format!("Soupapes d'{what}, durée d'ouverture"), v.open_deg + v.close_deg + 180.0, 60.0, 480.0, "°")?;
    range(&format!("Soupapes d'{what}, levée de référence"), v.ref_lift_mm, 0.0, v.lift_mm, "mm")?;
    range(&format!("Soupapes d'{what}, qualité d'écoulement"), v.flow_quality, 0.05, 3.0, "")?;
    check_curve(&format!("Soupapes d'{what}, déphaseur"), &v.phaser, -90.0, 90.0)?;
    check_curve(&format!("Soupapes d'{what}, levée variable"), &v.lift_curve, 0.02, 3.0)
}

/// Refuse ce que la physique ne peut pas traiter (message affichable). Le reseau verifie en plus son
/// graphe a la construction. Ne juge pas la vraisemblance : voir `presets::validate` et les alertes.
pub fn check_config(c: &EngineConfig) -> Result<(), String> {
    range("Alésage", c.bore_mm, 20.0, 400.0, "mm")?;
    range("Course", c.stroke_mm, 20.0, 500.0, "mm")?;
    range("Entraxe de bielle", c.rod_length_mm, 0.8 * c.stroke_mm, 6.0 * c.stroke_mm, "mm")?;
    range("Rapport volumétrique", c.compression_ratio, 4.0, 30.0, "")?;
    range("Nombre de cylindres", c.cylinders.len() as f64, 1.0, 24.0, "")?;
    range("Nombre de bancs", c.banks.len() as f64, 1.0, 24.0, "")?;
    for b in &c.banks {
        range("Angle de banc", b.angle_deg, -720.0, 720.0, "°")?;
        range("Désaxage de banc", b.axis_offset_mm, -100.0, 100.0, "mm")?;
    }
    for (i, y) in c.cylinders.iter().enumerate() {
        if y.bank >= c.banks.len() { return Err(format!("Le cylindre {} désigne un banc inexistant.", i + 1)); }
        range(&format!("Calage du maneton du cylindre {}", i + 1), y.crank_offset_deg, -1440.0, 1440.0, "°")?;
    }
    crate::twostroke::check(c)?;
    if !c.is_two_stroke() {
        check_valve("admission", &c.valvetrain.intake)?;
        check_valve("échappement", &c.valvetrain.exhaust)?;
    }
    let f = &c.fueling;
    check_map("Carte de richesse (lambda)", &f.lambda_map, 0.3, 10.0)?;
    check_map("Carte d'avance", &f.ignition_map, -60.0, 90.0)?;
    range("Bougies par cylindre", f.spark_plugs as f64, 0.0, 4.0, "")?;
    if let Some(j) = &f.injector {
        range("Débit d'injecteur", j.flow_cc_min, 0.0, 1e5, "cm³/min")?;
        range("Injecteurs par cylindre", j.per_cylinder as f64, 0.0, 16.0, "")?;
        range("Fin d'injection", j.end_of_injection_deg, -720.0, 720.0, "°")?;
    }
    if let Some(k) = &f.carburetor {
        range("Nombre de carburateurs", k.count as f64, 1.0, 48.0, "")?;
        range("Diamètre de venturi", k.venturi_mm, 3.0, 200.0, "mm")?;
        range("Gicleur principal", k.main_jet_mm, 0.0, 20.0, "mm")?;
        range("Gicleur de ralenti", k.idle_jet_mm, 0.0, 10.0, "mm")?;
        range("Gicleur d'air", k.air_jet_mm, 0.0, 20.0, "mm")?;
    }
    range("Nombre de papillons", c.intake.throttle_count as f64, 0.0, 32.0, "")?;
    let o = &c.operating;
    range("Régime de ralenti", o.idle_rpm, 200.0, 6000.0, "tr/min")?;
    range("Régime de rupteur", o.limiter_rpm, 500.0, 25_000.0, "tr/min")?;
    range("Zone rouge", o.redline_rpm, 500.0, 25_000.0, "tr/min")?;
    if o.idle_rpm >= 0.9 * o.limiter_rpm { return Err("Le régime de ralenti doit être inférieur au rupteur.".into()); }
    range("Pression ambiante", o.ambient_pa, 20_000.0, 500_000.0, "Pa")?;
    range("Température ambiante", o.ambient_k, 200.0, 400.0, "K")?;
    range("Inertie supplémentaire", o.extra_inertia, 0.0, 100.0, "kg.m²")?;
    range("Coefficient de frottement", o.friction_scale, 0.0, 10.0, "")?;
    let m = &c.materials;
    range("Masse du volant", m.flywheel_mass_kg, 0.0, 500.0, "kg")?;
    range("Diamètre du volant", m.flywheel_diameter_mm, 0.0, 2000.0, "mm")?;
    for (n, p) in [("piston", &m.piston), ("axe", &m.pin), ("bielle", &m.rod), ("vilebrequin", &m.crankshaft),
                   ("soupape d'admission", &m.intake_valve), ("soupape d'échappement", &m.exhaust_valve)] {
        if let Some(g) = p.mass_g { range(&format!("Masse ({n})"), g, 0.0, 1e6, "g")?; }
    }
    range("Conduits d'échappement", c.exhaust.pipes.len() as f64, 1.0, 200.0, "")?;
    range("Nœuds d'échappement", c.exhaust.nodes.len() as f64, 1.0, 200.0, "")?;
    let len = |s: &[Segment]| s.iter().map(|x| x.length_mm.max(0.0)).sum::<f64>() * 1e-3;
    let total: f64 = c.exhaust.pipes.iter().map(|p| len(&p.segments)).sum::<f64>() + len(&c.intake.runner) * c.cylinders.len() as f64;
    range("Longueur totale des conduits", total, 0.0, 120.0, "m")?;
    crate::diesel::check(c)?;
    crate::turbo::check(c)
}

/// Rendement indique au ralenti, avance reduite comprise.
const IDLE_EFF: f64 = 0.16;
/// Reserve d'avance au ralenti (deg sous l'optimum) : 20-30 deg en serie. L'optimum est lui-meme tres avance au
/// ralenti (35-45 deg, charge diluee) : l'avance reelle tombe vers 5-20 deg. En dessous de ~26 deg la charge
/// necessaire passe sous 0,13 de remplissage, ou les residuels font rater et le regime pompe.
const IDLE_RESERVE: f64 = 38.0;
/// Charge minimale au ralenti (valeur de depart), en fraction du remplissage atmospherique.
const IDLE_MIN_AIR: f64 = 0.16;
/// Lancement : avance des premieres combustions (deg), et retard ajoute par unite de regime/consigne au-dela de
/// 0,8. Le collecteur est encore a la pression atmospherique : a l'avance de pleine charge le regime montait a
/// 3-4 fois le ralenti.
const LAUNCH_ADVANCE: f64 = 0.0;
const LAUNCH_RETARD: f64 = 80.0;
/// Relevement maximal de la consigne quand le moteur rate a son ralenti officiel.
const IDLE_RAISE_MAX: f64 = 0.5;

/// Maille conseillee pour le direct a 48 kHz (m) : compromis entre finesse et nombre de sous-pas.
pub fn recommended_dx(cfg: &EngineConfig) -> f64 {
    match cfg.cylinders.len() { 0..=4 => 0.020, 5..=8 => 0.025, 9..=12 => 0.030, _ => 0.035 }
}

impl Engine {
    pub fn new(cfg: &EngineConfig, fs: f64, dx_m: f64) -> Result<Engine, String> {
        check_config(cfg)?;
        range("Fréquence de calcul", fs, 8_000.0, 400_000.0, "Hz")?;
        let mut net = Network::new(cfg, dx_m)?;
        let n = cfg.cylinders.len();
        let mech = Mechanics::new(cfg);
        let kin: Vec<_> = (0..n).map(|i| *mech.kinematics(i)).collect();
        let offset: Vec<f64> = (0..n).map(|i| mech.theta_local(i, 0.0)).collect();
        let m_rec = mech.description().reciprocating_mass_g * 1e-3;
        let st: Vec<_> = (0..n).map(|i| kin[i].state(offset[i])).collect();
        let j_const = (mech.inertia_at(0.0) - st.iter().map(|s| m_rec * s.dx * s.dx).sum::<f64>()).max(1e-5);
        let vol: Vec<f64> = (0..n).map(|i| kin[i].clearance_volume() + kin[i].area() * st[i].x).collect();
        let mut cyl: Vec<_> = (0..n).map(|i| CylinderModel::new(cfg, i)).collect();
        let (pa, ta) = (cfg.operating.ambient_pa, cfg.operating.ambient_k);
        for i in 0..n { cyl[i].set_state(pa, ta, vol[i], 0.0, 0.0); }
        let vd = cfg.displacement_m3();
        let ic = &cfg.intake;
        let col = match (&cfg.fueling.carburetor, cfg.fueling.system) {
            (Some(c), FuelSystem::Carburetor) => c.venturi_mm.min(ic.throttle_d_mm), _ => ic.throttle_d_mm } * 1e-3;
        let bodies = if ic.layout == crate::config::IntakeLayout::IndividualThrottles { n as f64 } else { ic.throttle_count.max(1) as f64 };
        let rho_amb = pa / (287.0 * ta);
        let leak_flux = 0.0404 * pa / ta.sqrt() * bodies * PI / 4.0 * col * col; // col sonique, air
        let leak_k = 0.6;
        let idle_cmd = (0.5 * rho_amb * vd * cfg.operating.idle_rpm / 120.0 / (leak_flux * leak_k)).clamp(1e-4, 0.35);
        net.set_throttle(0.0);
        net.set_idle_leak(idle_cmd);
        let valve = |p: &str| mech.description().masses.iter().find(|m| m.part == p).map_or(0.04, |m| m.mass_g * 1e-3);
        let m_valve = [valve("intake_valve") * cfg.valvetrain.intake.count as f64, valve("exhaust_valve") * cfg.valvetrain.exhaust.count as f64];
        Ok(Engine {
            diesel: DieselEcu::new(cfg, mech.inertia()),
            carb: cfg.fueling.system == FuelSystem::Carburetor && cfg.ignition_kind == IgnitionKind::Spark,
            cfg: cfg.clone(), mech, cyl, net, ctl: Controls::default(), events: MechEvents::default(), kin,
            th: offset.clone(), offset, dt: 1.0 / fs, theta: 0.0, omega: 0.0, st, vol,
            bc: vec![CylBoundary::default(); n], flows: vec![CylFlows::default(); n], m_rec, j_const, m_valve, rho_amb,
            steps: 0, time: 0.0, marks: [0.0; MARKS], n_marks: 0, rpm_cycle: 0.0, rpm_smooth: 0.0, rpm_fast: 0.0, rpm_prev: 0.0, rpm_slope: 0.0, since_start: 0.0,
            ecu_in: 0, ecu_every: (ECU_PERIOD * fs).round().max(1.0) as u32, leak_flux, leak_k, idle_set: cfg.operating.idle_rpm, idle_raise: 0.0, misfire: 0.0, min_air: IDLE_MIN_AIR, fired: 0.0, mbt: 25.0, seen: vec![0; n], idle_int: 0.0, idle_cmd,
            limiter: false, overrun: false, throttle: 0.0, cyl_ctl: CylControl { ambient_k: ta, ..Default::default() }, map: pa, idle_advance: 99.0, breath: vec![[0.0; 2]; n],
            torque_ind: 0.0, friction: 0.0, acc_torque: 0.0, acc_angle: 0.0, acc_p: 0.0, acc_n: 0.0, mean_torque: 0.0, p_cyl_mean: 2.0 * pa,
        })
    }

    pub fn dt(&self) -> f64 { self.dt }
    pub fn set_dt(&mut self, dt: f64) { self.dt = dt; self.ecu_every = (ECU_PERIOD / dt).round().max(1.0) as u32; }
    pub fn theta(&self) -> f64 { self.theta }
    pub fn time(&self) -> f64 { self.time }
    pub fn rpm(&self) -> f64 { self.omega * 30.0 / PI }
    /// Regime moyen sur le dernier cycle (0 a l'arret).
    pub fn rpm_mean(&self) -> f64 { self.rpm_cycle }
    /// Regime lisse, vu par les cylindres (cartes, dephaseurs, injecteurs).
    pub fn rpm_smooth(&self) -> f64 { self.rpm_smooth }
    pub fn limiter_active(&self) -> bool { self.limiter }
    pub fn fuel_cut(&self) -> bool { self.overrun }
    pub fn volumes(&self) -> &[f64] { &self.vol }
    pub fn theta_local(&self, i: usize) -> f64 { self.th[i] }
    pub fn boundaries(&self) -> &[CylBoundary] { &self.bc }
    pub fn map_pa(&self) -> f64 { self.map }
    pub fn ambient_density(&self) -> f64 { self.rho_amb }
    pub fn load(&self) -> f64 { self.cyl_ctl.load }
    /// Consigne de ralenti en vigueur, relevement compris (tr/min).
    pub fn idle_target(&self) -> f64 { self.cfg.operating.idle_rpm * (1.0 + self.idle_raise) }
    pub fn idle_air(&self) -> f64 { self.idle_cmd }
    /// Couple indique net moyen du dernier cycle (gaz + pompage), N.m.
    pub fn indicated_torque(&self) -> f64 { self.mean_torque }
    pub fn friction_torque(&self) -> f64 { self.friction }
    pub fn mean_cylinder_pressure(&self) -> f64 { self.p_cyl_mean }
    /// Couple instantane au vilebrequin (gaz + inertie), avant frottement.
    pub fn instant_torque(&self) -> f64 { self.torque_ind }
    /// Couple moyen disponible a l'arbre (N.m).
    pub fn brake_torque(&self) -> f64 { if self.rpm_smooth > 30.0 { self.mean_torque - self.friction } else { 0.0 } }
    /// Tout est fini : sinon l'appelant reconstruit le moteur.
    pub fn healthy(&self) -> bool {
        self.omega.is_finite() && self.theta.is_finite() && self.cyl.iter().all(|c| c.p().is_finite() && c.t().is_finite())
    }
    /// Impose la vitesse immediatement (banc, prechauffage).
    pub fn set_rpm(&mut self, rpm: f64) {
        self.omega = rpm * PI / 30.0;
        self.rpm_cycle = rpm;
        self.rpm_smooth = rpm;
        self.rpm_fast = rpm;
        self.rpm_prev = rpm;
        self.n_marks = 0;
    }

    /// Moyenne des cylindres pour les cadrans ; ignore les valeurs indefinies (rates).
    pub fn telemetry(&self) -> CylTelemetry {
        let t: Vec<CylTelemetry> = self.cyl.iter().map(|c| c.telemetry()).collect();
        let mean = |f: &dyn Fn(&CylTelemetry) -> f64| {
            let (mut s, mut k) = (0.0, 0.0);
            for x in &t { let v = f(x); if v.is_finite() { s += v; k += 1.0; } }
            if k > 0.0 { s / k } else { 0.0 }
        };
        let sum_air: f64 = t.iter().map(|x| x.air_mass).sum();
        let sum_fuel: f64 = t.iter().map(|x| x.fuel_mass).sum();
        CylTelemetry {
            cycles: t.iter().map(|x| x.cycles).min().unwrap_or(0),
            imep_bar: mean(&|x| x.imep_bar), pmep_bar: mean(&|x| x.pmep_bar), imep_net_bar: mean(&|x| x.imep_net_bar),
            pmax_bar: mean(&|x| x.pmax_bar), pmax_deg: mean(&|x| x.pmax_deg),
            lambda: if sum_fuel > 1e-9 * t.len() as f64 { sum_air / (sum_fuel * self.cyl[0].fuel.fuel.afr) } else { 0.0 },
            lambda_target: mean(&|x| x.lambda_target), residual: mean(&|x| x.residual),
            p_ivc_bar: mean(&|x| x.p_ivc_bar), t_ivc_k: mean(&|x| x.t_ivc_k),
            ca10: mean(&|x| x.ca10), ca50: mean(&|x| x.ca50), ca90: mean(&|x| x.ca90),
            ignition_deg: mean(&|x| x.ignition_deg), burn_delay_deg: mean(&|x| x.burn_delay_deg), burn_duration_deg: mean(&|x| x.burn_duration_deg),
            fired: t.iter().any(|x| x.fired),
            knock_margin: t.iter().map(|x| x.knock_margin).filter(|x| x.is_finite()).fold(f64::INFINITY, f64::min).min(1.0),
            knock_retard_deg: mean(&|x| x.knock_retard_deg), air_mass: mean(&|x| x.air_mass), fuel_mass: mean(&|x| x.fuel_mass),
            fuel_delivered: mean(&|x| x.fuel_delivered), fuel_burnt: mean(&|x| x.fuel_burnt), combustion_eff: mean(&|x| x.combustion_eff),
            egt_k: mean(&|x| x.egt_k), heat_loss_j: mean(&|x| x.heat_loss_j), work_j: mean(&|x| x.work_j),
            injector_duty: mean(&|x| x.injector_duty), film_mass: mean(&|x| x.film_mass),
            two: crate::twostroke::TwoStrokeTele {
                scavenging_eff: mean(&|x| x.two.scavenging_eff), trapping_eff: mean(&|x| x.two.trapping_eff),
                delivery_ratio: mean(&|x| x.two.delivery_ratio), charging_eff: mean(&|x| x.two.charging_eff),
                p_crank_max_bar: mean(&|x| x.two.p_crank_max_bar), p_crank_min_bar: mean(&|x| x.two.p_crank_min_bar),
                crankcase_mep_bar: mean(&|x| x.two.crankcase_mep_bar),
            },
        }
    }

    /// Calculateur : regime moyen, ralenti, rupteur, coupures, frottement.
    fn ecu(&mut self) {
        let h = self.ecu_every as f64 * self.dt;
        let op = &self.cfg.operating;
        let inst = self.rpm();
        // sans repere recent, le regime moyen ne peut depasser ce que l'attente permet
        if self.n_marks == 0 { self.rpm_cycle = inst.max(0.0); self.rpm_fast = self.rpm_cycle; }
        else {
            let last = self.marks[(self.n_marks - 1) % MARKS];
            self.rpm_cycle = self.rpm_cycle.min(3.0 * 5.0 / (self.time - last).max(1e-4)).max(0.0);
            self.rpm_fast = self.rpm_fast.min(1.5 * self.rpm_cycle);
        }
        let tau = (30.0 / self.rpm_cycle.max(200.0)).clamp(0.004, 0.08);
        self.rpm_smooth += (self.rpm_cycle - self.rpm_smooth) * (h / tau).min(1.0);
        let rpm = self.rpm_cycle;
        // papillon motorise / poignet : pleine course en ~0,1 s (instantane au banc)
        let goal = if self.ctl.throttle.is_finite() { self.ctl.throttle.clamp(0.0, 1.0) } else { 0.0 };
        if self.ctl.ecu && self.steps > 0 { let m = h / 0.10; self.throttle += (goal - self.throttle).clamp(-m, m); } else { self.throttle = goal; }
        let thr = self.throttle;
        let area = 1.0 - (0.5 * PI * thr).cos();
        let closed = thr < 0.02;

        if self.ctl.ecu {
            // rupteur a hysteresis
            let hyst = (0.012 * op.limiter_rpm).clamp(80.0, 200.0);
            if rpm > op.limiter_rpm || inst > 1.03 * op.limiter_rpm { self.limiter = true; }
            else if rpm < op.limiter_rpm - hyst { self.limiter = false; }
            if self.cfg.is_two_stroke() { self.idle_screw(h, closed); } else if self.diesel.is_none() { self.idle_control(h, closed); }
        } else {
            self.limiter = false;
            self.overrun = false;
            self.idle_cmd = 1e-4;
            self.idle_advance = 99.0;
        }
        let op = &self.cfg.operating;
        let leak = self.idle_cmd.clamp(1e-4, 0.4);
        self.net.set_throttle(area);
        self.net.set_idle_leak(leak);
        let opening = leak + (1.0 - leak) * area;
        self.cyl_ctl = CylControl {
            ignition: self.ctl.ignition && !self.limiter,
            fuel: self.ctl.ignition && !self.overrun && !(self.limiter && !self.carb),
            // carburateur : le boisseau suit la section ; injection : cartes angle-regime
            load: if self.carb { opening } else { thr.max(leak.min(0.1)) },
            ambient_k: op.ambient_k,
            max_advance: self.idle_advance,
        };
        if self.carb { self.cyl_ctl.fuel = true; } // les gicleurs coulent tant que l'air passe
        self.boost_control(h, area);
        let op = &self.cfg.operating;
        let n = self.cyl.len();
        // Masse d'air du prochain cycle : derniere masse piegee, corrigee du changement de (section du
        // papillon / regime) depuis, d'autant plus que le moteur est etrangle. Sans anticipation, la dose
        // aurait 2-3 cycles de retard (moteur noye au lancement, trou a l'ouverture des gaz).
        if self.ctl.ecu && !self.carb && self.cfg.ignition_kind == IgnitionKind::Spark {
            // la colonne se remplit entre deux aspirations : l'air varie moins vite que 1/regime
            let x = opening / self.rpm_fast.max(150.0).sqrt();
            // corps individuels : le volume aval est petit, l'air suit la section ; avec un plenum il suit la
            // pression du collecteur, que l'alimentation observe deja : la section ne compte qu'en grand
            let itb = self.cfg.intake.layout == crate::config::IntakeLayout::IndividualThrottles;
            let gain = if itb { 0.8 } else { 0.3 };
            let rich = if self.fired < 4.0 { 1.15 } else { 1.0 };
            let full = self.rho_amb * self.kin[0].swept_volume();
            for i in 0..n {
                let b = &mut self.breath[i];
                if self.th[i] < 220.0 { b[0] = x; } else if self.th[i] < 400.0 { b[1] = b[0]; }
                let m = self.cyl[i].fuel.fresh_air();
                if m > 0.0 && b[1] > 0.0 {
                    let w = (gain * (1.0 - m / (0.95 * full))).clamp(0.0, 1.0);
                    let cap = m.max(0.90 * full);
                    let w = if x > b[1] { w.max(0.3) } else { w };
                    let p = (m * (x / b[1]).powf(w)).clamp(0.05 * full, cap);
                    self.cyl[i].fuel.set_air_estimate(p * rich);
                }
            }
        }
        let p: f64 = (0..n).map(|i| self.net.port_state(i).0.p).sum::<f64>() / n as f64;
        self.map += (p - self.map) * (h / tau.max(0.01)).min(1.0);
        self.friction = self.mech.friction_torque(self.rpm_smooth, self.p_cyl_mean, self.map / op.ambient_pa) + self.pump_torque();
    }

    /// Couple de la pompe d'injection haute pression (diesel), N.m.
    pub fn pump_torque(&self) -> f64 { self.diesel.as_ref().map_or(0.0, |d| d.pump_torque(self.injected_mg())) }
    /// Quantite injectee par coup (mg), moyenne des cylindres ; 0 en essence.
    pub fn injected_mg(&self) -> f64 {
        self.cyl.iter().filter_map(|c| c.fuel.rail.as_ref()).map(|r| r.quantity * 1e6).sum::<f64>() / self.cyl.len() as f64
    }
    /// Pression de rampe (bar) ; 0 sans rampe commune.
    pub fn rail_bar(&self) -> f64 { self.diesel.as_ref().map_or(0.0, |d| d.cmd.rail_bar) }

    /// Calculateur diesel (quantite, rampe, EGR) et regulation de suralimentation. Sans objet pour un
    /// moteur essence atmospherique : rien n'est modifie.
    fn boost_control(&mut self, h: f64, area: f64) {
        let op = &self.cfg.operating;
        let mut demand = area;
        if let Some(d) = &mut self.diesel {
            let i = EcuIn { pedal: self.throttle, rpm: self.rpm_cycle, rpm_fast: self.rpm_fast, on: self.ctl.ignition, governed: self.ctl.ecu && self.ctl.imposed_rpm.is_none(),
                            friction_nm: self.mech.friction_torque(self.rpm_smooth, 2.0 * op.ambient_pa, 1.0) };
            let c = d.update(h, &i);
            self.limiter = d.limiting;
            self.overrun = d.cut;
            demand = c.load;
            self.cyl_ctl.load = c.load;
            self.cyl_ctl.fuel = c.mg > 0.0;
            for y in &mut self.cyl { let dead = y.dead; if let Some(r) = &mut y.fuel.rail { r.cmd = Some(crate::diesel::Command { mg: if dead { 0.0 } else { c.mg }, ..c }); } }
        }
        let (rpm, pa) = (self.rpm_smooth, op.ambient_pa);
        let (Some(t), Some(p)) = (&self.cfg.turbo, self.net.boost_pa()) else { return };
        let egr = self.diesel.as_ref().filter(|d| d.has_egr()).map(|d| if d.cut { 0.0 } else { d.egr_target(rpm) });
        if let Some(a) = &mut self.net.air {
            let mut air = 0.0;
            if let Some(x) = &mut a.turbo { x.control(h, crate::turbo::target(t, rpm, demand, pa), p, pa); air = x.state.m_comp; }
            if let (Some(e), Some(g)) = (&mut a.egr, egr) { e.control(h, g, air); }
        }
    }
    /// Banc : l'arbre du turbo part pres de son equilibre et y arrive plus vite (inertie reduite, equilibre inchange).
    pub fn prepare_bench(&mut self) {
        let throttle = self.ctl.throttle;
        if let Some(x) = self.net.air.as_mut().and_then(|a| a.turbo.as_mut()) {
            x.inertia_scale = 0.12;
            x.set_speed(x.max_speed() * (0.15 + 0.5 * throttle.clamp(0.0, 1.0) * (self.rpm_smooth / (0.4 * self.cfg.operating.redline_rpm)).min(1.0)));
        }
    }

    /// Avance d'un pas.
    pub fn step(&mut self) {
        if self.ecu_in == 0 { self.ecu(); self.ecu_in = self.ecu_every; }
        self.ecu_in -= 1;
        let n = self.cyl.len();
        let dt = self.dt;
        if let Some(target) = self.ctl.imposed_rpm {
            let w = target.clamp(0.0, 30_000.0) * PI / 30.0;
            // le banc suit la consigne en ~25 ms ; depart arrete : immediat
            if self.omega < 5.0 { self.set_rpm(target.clamp(0.0, 30_000.0)); } else { self.omega += (w - self.omega) * (dt / 0.025).min(1.0); }
        }
        let dth = self.omega * dt * DEG;
        let rpm = self.rpm_smooth;
        let pa = self.cfg.operating.ambient_pa;
        let mut ev = MechEvents::default();
        let two = self.cfg.is_two_stroke();

        for i in 0..n {
            let (th, old) = (self.th[i], self.bc[i]);
            let b = self.cyl[i].boundary(th, rpm);
            // siege : vitesse d'approche ~ levee / 60 deg de rampe
            if old.area_in > 0.0 && b.area_in == 0.0 { ev.shock(1.0, frac(self.cyl[i].intake.close_angle(rpm), th - dth, dth), self.m_valve[0] * 0.012 * self.omega.abs() * self.cfg.valvetrain.intake.lift_mm * 1e-3); }
            if old.area_ex > 0.0 && b.area_ex == 0.0 { ev.shock(1.0, frac(self.cyl[i].exhaust.close_angle(rpm), th - dth, dth), self.m_valve[1] * 0.012 * self.omega.abs() * self.cfg.valvetrain.exhaust.lift_mm * 1e-3); }
            self.bc[i] = b;
            let air = if self.carb {
                let t = self.net.throat(i);
                AirPath { mdot: t.mdot, p: t.p, rho: t.rho, p_port: self.net.port_state(i).0.p }
            } else { AirPath { mdot: 0.0, p: pa, rho: self.rho_amb, p_port: self.net.port_state(i).0.p } };
            let mv = self.cyl[i].fuel_port(dt, th, th + dth, rpm, &air, &self.cyl_ctl);
            if mv > 0.0 { self.net.add_fuel(i, mv); }
            if let (Some(c), Some(t)) = (self.cyl[i].crankcase(), self.cyl[i].transfer_state()) {
                self.net.set_crankcase(i, c, ProbeState { p: t.0, t: t.1, u: t.2, yb: t.3 });
            }
        }
        self.net.step(dt, &self.bc, &mut self.flows);

        let (mut tg, mut ti, mut j) = (0.0, 0.0, self.j_const);
        for i in 0..n {
            let k = self.kin[i];
            let th = self.th[i];
            let s1 = k.state(th + dth);
            let v1 = k.clearance_volume() + k.area() * s1.x;
            let p0 = self.cyl[i].p();
            let u0 = self.cyl[i].under_piston(pa);
            self.cyl[i].step(dt, th, th + dth, rpm, self.vol[i], v1, &self.flows[i], &self.cyl_ctl);
            let p1 = self.cyl[i].p();
            let u1 = self.cyl[i].under_piston(pa);
            let s0 = self.st[i];
            tg += 0.5 * k.area() * ((p0 - u0) * s0.dx + (p1 - u1) * s1.dx);
            ti -= self.m_rec * s1.dx * s1.ddx;
            j += self.m_rec * s1.dx * s1.dx;
            ev.p_sum += p1;
            // basculement du piston au PMH : l'effort lateral change de signe
            if th < 360.0 && th + dth >= 360.0 {
                ev.shock(0.5, 1.0 + frac(360.0, th, dth), (p1 - pa).max(0.0) * k.area() * k.crank_radius() / k.rod_length() * self.omega.abs() * 2.5e-7);
            }
            // 2 temps : une combustion par tour, donc un second basculement
            if two && th < 720.0 && th + dth >= 720.0 {
                ev.shock(0.5, 1.0 + frac(720.0, th, dth), (p1 - pa).max(0.0) * k.area() * k.crank_radius() / k.rod_length() * self.omega.abs() * 2.5e-7);
            }
            self.st[i] = s1;
            self.vol[i] = v1;
            let mut t1 = th + dth;
            if t1 >= 720.0 { t1 -= 720.0 } else if t1 < 0.0 { t1 += 720.0 }
            self.th[i] = t1;
        }
        ti *= self.omega * self.omega;
        self.torque_ind = tg + ti;
        self.events = ev;

        if self.ctl.imposed_rpm.is_none() {
            let mut drive = tg + ti;
            if self.ctl.starter {
                // demarreur : couple decroissant avec la vitesse, roue libre ; dimensionne sur la compression
                let free = 28.0; // rad/s, ~270 tr/min
                drive += self.starter_torque() * (1.0 - self.omega / free).clamp(0.0, 1.0);
            }
            let mut w = self.omega + drive / j * dt;
            // efforts resistants : ils arretent, ils n'entrainent pas
            let dw = (self.friction + self.ctl.brake_nm.max(0.0)) / j * dt;
            w = if w > dw { w - dw } else if w < -dw { w + dw } else { 0.0 };
            self.omega = w.clamp(-50.0, 4000.0);
        }

        // moyennes de cycle
        self.acc_torque += tg * dth;
        self.acc_angle += dth;
        self.acc_p += ev.p_sum;
        self.acc_n += 1.0;
        let old = self.theta;
        self.theta += dth;
        self.time += dt;
        self.steps += 1;
        if (self.theta / 30.0) as i32 != (old / 30.0) as i32 && dth > 0.0 { self.mark(); }
        if self.theta >= 720.0 || self.theta < 0.0 {
            self.theta = self.theta.rem_euclid(720.0);
            // recale la somme des pas : theta_local reste exactement lie a theta
            for i in 0..n { self.th[i] = (self.theta + self.offset[i]).rem_euclid(720.0); }
            if self.acc_angle > 1.0 {
                self.mean_torque = self.acc_torque / self.acc_angle;
                self.p_cyl_mean = self.acc_p / (self.acc_n * n as f64);
            }
            self.acc_torque = 0.0;
            self.acc_angle = 0.0;
            self.acc_p = 0.0;
            self.acc_n = 0.0;
        }
    }

    /// Ralenti, lancement et retour de deceleration, comme un calculateur de serie :
    /// - pre-commande : couple de frottement + pompage a la consigne -> masse d'air -> section, a travers un
    ///   coefficient de debit appris sur l'air reellement aspire ;
    /// - boucle lente (PI borne) sur l'air, boucle rapide (PD) sur l'avance autour d'une reserve de couple ;
    /// - consigne qui redescend en rampe au lever de pied, coupure d'injection levee avant le ralenti ;
    /// - consigne relevee, de facon bornee, si le moteur rate au ralenti officiel (fort croisement).
    fn idle_control(&mut self, h: f64, closed: bool) {
        let op = &self.cfg.operating;
        let nominal = op.idle_rpm;
        let n = self.cyl.len() as f64;
        let rpm = self.rpm_cycle;
        let free = self.ctl.imposed_rpm.is_none();
        let slope = (self.rpm_fast - self.rpm_prev) / h;
        self.rpm_prev = self.rpm_fast;
        self.rpm_slope += (slope - self.rpm_slope) * (h / 0.04).min(1.0);

        // cycles acheves depuis le dernier passage : rates, avance optimale, debit d'air
        let mut air = 0.0;
        for i in 0..self.cyl.len() {
            let t = self.cyl[i].telemetry();
            air += self.cyl[i].fuel.fresh_air();
            if t.cycles == self.seen[i] { continue; }
            self.seen[i] = t.cycles;
            if t.fired {
                self.fired += 1.0 / n;
                let mbt = t.ignition_deg + t.ca50 - 8.0;
                if mbt.is_finite() { self.mbt += (mbt.clamp(5.0, 60.0) - self.mbt) * (0.25 / n); }
            }
            if closed && free && !self.overrun { self.misfire += ((!t.fired) as u32 as f64 - self.misfire) * (0.05 / n); }
        }
        let crank = self.ctl.starter || rpm < 0.4 * nominal;
        if crank { self.fired = 0.0; self.since_start = 0.0; } else { self.since_start += h; }

        // consigne : releve si rates persistants, puis rampe au retour
        if closed && free && !crank && !self.overrun && self.since_start > 1.5 {
            // d'abord plus d'air (charge moins diluee, avance reduite) ; la consigne ne monte qu'en dernier recours
            let bad = self.misfire > 0.06;
            let fast = (self.rpm_fast / self.idle_set - 1.0).clamp(0.0, 0.5);
            self.min_air = (self.min_air + if bad { 0.02 } else { -0.05 * fast } * h).clamp(0.10, 0.28);
            let up = if bad && self.min_air > 0.27 { 0.10 } else { -0.005 };
            self.idle_raise = (self.idle_raise + up * h).clamp(0.0, IDLE_RAISE_MAX);
        }
        let target = nominal * (1.0 + self.idle_raise);
        if !closed || !free || self.overrun || self.fired < 10.0 { self.idle_set = rpm.clamp(target, 1.6 * target); }
        else if rpm < 1.25 * self.idle_set { self.idle_set -= 0.3 * nominal * h; }
        // rattrapage d'un calage : consigne provisoirement haute, puis rampe. Sinon l'emballement qui suit
        // referme l'air, le collecteur se vide et le moteur cale a la redescente
        if closed && free && self.fired > 10.0 && !self.overrun && self.rpm_fast < 0.80 * target {
            self.idle_set = self.idle_set.max(1.2 * target);
            self.idle_raise = (self.idle_raise + 0.5 * h).min(IDLE_RAISE_MAX); // ~0,2 s sous le seuil : +10 %
        }
        self.idle_set = self.idle_set.max(target);
        let set = self.idle_set;

        // coupure en deceleration : la reprise anticipe la chute (deux cycles d'aspiration/compression)
        let lead = (-self.rpm_slope).max(0.0) * (2.5 * 120.0 / rpm.max(300.0)).min(0.35);
        let resume = 1.5 * target + lead;
        if closed && !self.carb && free && self.since_start > 2.5 {
            if rpm > (2.2 * target).max(resume + 500.0) { self.overrun = true; } else if rpm < resume { self.overrun = false; }
        } else { self.overrun = false; }

        // pre-commande : chaleur par kg d'air x rendement indique avec reserve d'avance
        let full = self.rho_amb * self.cfg.displacement_m3();
        let torque = self.mech.friction_torque(set, 2.0 * op.ambient_pa, 0.5) + 0.4e5 * self.cfg.displacement_m3() / (4.0 * PI);
        let need = (4.0 * PI * torque / (IDLE_EFF * 2.9e6)).clamp(0.10 * full, 0.6 * full);
        // debit reel / debit sonique de la section commandee
        let sonic = self.leak_flux * self.idle_cmd.max(1e-5);
        if closed && !crank && self.fired > 3.0 && !self.overrun {
            let k = air * rpm / 120.0 / sonic;
            if k.is_finite() { self.leak_k += (k.clamp(0.1, 1.5) - self.leak_k) * (h / if self.fired < 15.0 { 0.25 } else { 1.5 }); }
        }
        let e = (set - self.rpm_fast) / set;
        let em = (set - rpm) / set;
        let running = !crank && self.fired > 1.5;
        if free && closed && running && !self.overrun && em < 0.4 && em > -1.2 && (em > 0.0 || self.rpm_slope > -0.4 * set) {
            let step = 0.2 * em.max(-0.4) * h;
            // anti-emballement : pas d'integration vers une butee deja atteinte
            if (step > 0.0 && self.idle_int < 2.0) || (step < 0.0 && self.idle_int > -0.7) { self.idle_int += step; }
        }
        // anti-calage : sous 0,88 fois la consigne l'air s'ouvre franchement ; au-dessus il reste doux, car il
        // agit avec un cycle (ou un remplissage de plenum) de retard et ferait pomper le regime
        let fall = (-self.rpm_slope / set * 0.15).clamp(-0.1, 0.6) + 5.0 * (e - 0.12).max(0.0);
        let m = if crank { full * 0.15 } else {
            let launch = if self.fired < 3.0 { 0.20 * full } else { 0.4 * need * (-(self.fired - 3.0) / 6.0).exp() };
            // l'appoint de lancement disparait quand le regime atteint la consigne
            let launch = launch * ((1.1 - rpm.max(self.rpm()) / target) / 0.4).clamp(0.0, 1.0);
            need * (1.0 + self.idle_int + (0.6 * e).clamp(-0.3, 0.6) + if em > -1.0 { fall } else { 0.0 }).max(0.35) + launch
        };
        // jamais moins que la charge encore inflammable, a la consigne : l'exces de couple se reprend sur
        // l'avance. Fermer davantage ne fait que concentrer les residuels, puis rater.
        let floor = if self.overrun { 0.0 } else { self.min_air * full * set };
        let cmd = ((m * set).max(floor) / 120.0 / (self.leak_flux * self.leak_k)).clamp(1e-4, 0.35);
        self.idle_cmd += (cmd - self.idle_cmd) * (h / 0.015).min(1.0);

        // avance : reserve sous l'optimum, rendue des que le regime baisse
        self.idle_advance = if free && closed && running {
            let d = (-self.rpm_slope / set * 14.0).clamp(-14.0, 45.0);
            (self.mbt + (-IDLE_RESERVE + 120.0 * e + d).clamp(-65.0, 4.0)).max(-20.0)
        } else if free && closed { LAUNCH_ADVANCE } else { 99.0 };
        // a la montee seulement : a la redescente la boucle normale doit pouvoir rendre du couple
        if free && closed && self.since_start < 1.5 && self.fired < 40.0 && self.rpm_slope >= 0.0 {
            let ahead = (self.rpm_fast.max(self.rpm()) + 0.06 * self.rpm_slope.max(0.0)) / target;
            self.idle_advance = self.idle_advance.min(LAUNCH_ADVANCE - LAUNCH_RETARD * (ahead - 0.8).max(0.0));
        }
    }

    /// Ralenti d'un 2 temps a carburateur : pas de calculateur. La vis de butee du boisseau est reglee une fois,
    /// lentement, pour le regime moyen voulu (un mecanicien, pas une regulation) ; l'avance reste celle de la
    /// courbe. L'irregularite cycle a cycle (rates par exces de residuels) n'est pas corrigee.
    fn idle_screw(&mut self, h: f64, closed: bool) {
        let nominal = self.cfg.operating.idle_rpm;
        let rpm = self.rpm_cycle;
        let n = self.cyl.len() as f64;
        self.overrun = false;
        self.idle_advance = 99.0;
        for i in 0..self.cyl.len() {
            let t = self.cyl[i].telemetry();
            if t.cycles == self.seen[i] { continue; }
            self.seen[i] = t.cycles;
            if t.fired { self.fired += 1.0 / n; }
        }
        if self.ctl.starter || rpm < 0.4 * nominal { self.fired = 0.0; self.since_start = 0.0; } else { self.since_start += h; }
        let slope = (rpm - self.rpm_prev) / h;
        self.rpm_prev = rpm;
        self.rpm_slope += (slope - self.rpm_slope) * (h / 0.4).min(1.0);
        if closed && self.ctl.imposed_rpm.is_none() && self.since_start > 1.0 && self.rpm_slope.abs() < 0.3 * nominal {
            let e = (1.0 - rpm / nominal).clamp(-0.5, 0.5);
            if e.abs() > 0.05 { self.idle_int = (self.idle_int + 0.3 * e * h).clamp(-0.7, 3.0); }
        }
        // demarreur (starter tire) : un peu plus de gaz jusqu'aux premieres combustions regulieres
        let choke = 1.0 + 0.8 * (-(self.fired / 25.0)).exp();
        let base = 0.0065 * nominal / 1400.0 * (self.cfg.displacement_m3() / n) / 125e-6 * PI / 4.0 * 0.028f64.powi(2) * self.leak_bodies() / self.leak_area();
        self.idle_cmd = (base * (1.0 + self.idle_int) * choke).clamp(1e-4, 0.35);
    }
    fn leak_bodies(&self) -> f64 { if self.cfg.intake.layout == crate::config::IntakeLayout::IndividualThrottles { self.cyl.len() as f64 } else { self.cfg.intake.throttle_count.max(1) as f64 } }
    /// Section totale des venturis (m2), deduite du debit sonique.
    fn leak_area(&self) -> f64 { self.leak_flux / (0.0404 * self.cfg.operating.ambient_pa / self.cfg.operating.ambient_k.sqrt()) }

    fn mark(&mut self) {
        let k = self.n_marks;
        let span = k.min(MARKS);
        if span > 0 {
            let first = self.marks[(k - span) % MARKS];
            self.rpm_cycle = 5.0 * span as f64 / (self.time - first).max(1e-5);
            let half = span.min(MARKS / 2);
            self.rpm_fast = 5.0 * half as f64 / (self.time - self.marks[(k - half) % MARKS]).max(1e-5);
        }
        self.marks[k % MARKS] = self.time;
        self.n_marks += 1;
        if self.n_marks > 1_000_000 { self.n_marks -= 40_000 * MARKS; }
    }

    /// Couple de calage du demarreur ramene au vilebrequin (N.m).
    fn starter_torque(&self) -> f64 {
        let k = &self.kin[0];
        // ~0,9 fois la pointe d'une compression a froid (~0,45 rayon x p de compression) + frottement ; l'elan du
        // volant fait le reste. Au-dela, le demarreur comprime de force et la detente emballe un volant leger
        let pc = 1.0e5 * self.cfg.compression_ratio.powf(1.15);
        0.9 * pc * k.area() * 0.40 * k.crank_radius() * (1.0 + 0.10 * self.cyl.len() as f64) + 1.5 * self.friction
    }
}

