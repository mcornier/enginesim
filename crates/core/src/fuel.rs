//! Carburants et alimentation.
//!
//! # Interface avec la boucle (INTEGRATION)
//! `FuelDelivery` est detenu par `CylinderModel` (champ `fuel`). A chaque pas, AVANT `Network::step` :
//! ```ignore
//! let th = net.throat(i);
//! let (pi, _) = net.port_state(i);
//! let air = AirPath { mdot: th.mdot, p: th.p, rho: th.rho, p_port: pi.p };
//! let mv = cyl[i].fuel_port(dt, theta0, theta1, rpm, &air, &ctl);   // kg/s vapeur
//! net.add_fuel(i, mv);
//! ```
//! puis `Network::step`, puis `CylinderModel::step` (qui traite lui-meme l'injection DIRECTE : dans ce
//! cas `fuel_port` renvoie 0).
//!
//! Air du prochain cycle : par defaut l'air FRAIS net entre par la soupape au dernier cycle (l'air
//! recycle apres un rate, deja accompagne de son carburant, n'est pas compte), corrige de l'evolution
//! de `p_port`. La boucle peut fournir mieux (papillon, regime) par `set_air_estimate(kg)`, valable
//! jusqu'a deux cycles apres le dernier appel.
//!
//! * `AirPath.mdot` : debit d'air au venturi (kg/s, signe indifferent). Admission individuelle : debit
//!   du conduit du cylindre. Plenum : debit d'UN corps (convention de
//!   `Network::throat`), partage entre les cylindres.
//! * La chaleur latente est prelevee dans le cylindre au passage de la soupape (`gas_cooling`), le
//!   reseau n'ayant pas a la connaitre.
//!
//! Injection : dose = air estime / (stoechio * lambda carte), decidee au DEBUT de l'impulsion, avec
//! compensation de film (x-tau) et autocorrection lente. Si l'air prevu augmente apres la fin
//! d'impulsion, une impulsion asynchrone complete la dose tant que l'admission est ouverte.
//! Le lambda obtenu reste la consequence des masses piegees :
//! injecteur sature, transitoires et courts-circuits le font devier.
//! Carburateur : aucune consigne, tout vient des depressions et des gicleurs.
use crate::config::{EngineConfig, FuelSystem, IgnitionKind, IntakeLayout, Map2};
use std::f64::consts::PI;

#[derive(Clone, Copy, Debug)]
pub struct Fuel {
    pub lhv: f64,      // J/kg
    pub afr: f64,      // stoechiometrie massique
    pub ron: f64,
    pub mon: f64,
    pub cetane: f64,
    pub rho: f64,      // kg/m3
    pub latent: f64,   // J/kg
    pub r_vapour: f64, // J/kg/K
    /// vitesse laminaire Metghalchi-Keck : sl0 = a - b (phi - phim)^2 (m/s)
    pub sl: [f64; 3],
}

impl Fuel {
    /// Identifiant inconnu : sp95.
    pub fn by_id(id: &str) -> Fuel {
        match id {
            "sp98" => Fuel { lhv: 42.8e6, afr: 14.4, ron: 98.0, mon: 88.0, cetane: 13.0, rho: 750.0, latent: 360e3, r_vapour: 81.0, sl: [0.305, 0.549, 1.21] },
            "e85" => Fuel { lhv: 29.2e6, afr: 9.8, ron: 107.0, mon: 89.0, cetane: 10.0, rho: 782.0, latent: 840e3, r_vapour: 166.0, sl: [0.40, 0.65, 1.12] },
            "diesel" => Fuel { lhv: 42.8e6, afr: 14.5, ron: 25.0, mon: 25.0, cetane: 52.0, rho: 835.0, latent: 270e3, r_vapour: 44.0, sl: [0.30, 0.55, 1.15] },
            _ => Fuel { lhv: 42.3e6, afr: 14.2, ron: 95.0, mon: 85.0, cetane: 15.0, rho: 745.0, latent: 375e3, r_vapour: 82.0, sl: [0.305, 0.549, 1.21] },
        }
    }
    /// Indice utilise par Douaud-Eyzat : moyenne RON/MON.
    pub fn octane(&self) -> f64 { 0.5 * (self.ron + self.mon) }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct AirPath {
    pub mdot: f64,   // kg/s au venturi
    pub p: f64,      // Pa au venturi
    pub rho: f64,    // kg/m3 au venturi
    pub p_port: f64, // Pa, conduit au droit de la soupape (depression de ralenti)
}

/// Commandes du cylindre (contrat).
#[derive(Clone, Copy, Debug)]
pub struct CylControl { pub ignition: bool, pub fuel: bool, pub load: f64, pub ambient_k: f64,
    /// Plafond d'avance (deg avant PMH), pour la regulation de ralenti. 99 = inactif.
    pub max_advance: f64 }
impl Default for CylControl {
    fn default() -> Self { CylControl { ignition: true, fuel: true, load: 1.0, ambient_k: 298.0, max_advance: 99.0 } }
}

// ---- film parietal (injection dans le conduit / carburateur)
/// Fraction de carburant deposee ; plage usuelle 0,2-0,5 moteur chaud.
const FILM_X_INJ: f64 = 0.30;
const FILM_X_CARB: f64 = 0.45;
/// Un corps par cylindre : conduit court et droit, moins de parois mouillees (0,2-0,35).
const FILM_X_CARB_SHORT: f64 = 0.25;
/// 2 temps : conduit court, clapets et carter brasse ; le reste du depot est repris a chaque tour.
const FILM_X_CRANKCASE: f64 = 0.30;
/// Temps d'evaporation (s) a l'arret ; diminue avec le brassage (regime).
const FILM_TAU0: f64 = 0.25;
/// Fraction de la chaleur latente prise au gaz (le reste vient des parois).
const COOL_PORT: f64 = 0.35;
const COOL_CARB: f64 = 0.55;
const COOL_DIRECT: f64 = 0.80;
/// Rapport cyclique maximal d'un injecteur de conduit.
const MAX_DUTY: f64 = 0.90;
/// Duree (deg) apres la fin nominale pendant laquelle un complement atteint encore le cylindre.
const ASYNC_DEG: f64 = 170.0;
/// Fenetre d'injection directe essence (deg locaux).
const DI_EARLIEST: f64 = 30.0;
const DI_LATEST: f64 = 290.0;

// ---- carburateur
/// Depression au puits / depression statique au venturi : diffuseur auxiliaire (automobile) ou puits
/// carene des carburateurs a depression. Plage 1,8-4.
const GAIN_DIFFUSER: f64 = 2.2;
/// Venturi fixe ou boisseau commande, un corps par cylindre : puits simple. Plage 0,9-1,6.
const GAIN_PLAIN: f64 = 1.35;
/// Moyenne de m^2 / carre de la moyenne pour un corps par cylindre : demi-sinus pendant un tiers du
/// cycle, pi^2/(8/3).
const PULSE_FORM: f64 = 3.70;
/// Quand l'air reflue, l'ecran amont du puits recoit la pression d'arret et repousse le carburant : la
/// depression change de signe (m|m|). C'est ce qui empeche les oscillations du conduit, soupape fermee,
/// de noyer le moteur. 1 = antisymetrique ; plage 0-1.
const REVERSAL: f64 = 1.0;
/// Conicite d'aiguille : section carburant = principal * ouverture^n (n < 1 : plus riche a faible
/// ouverture). Plage 0,6-1.
const NEEDLE_TAPER: f64 = 0.85;
/// Ouverture sous laquelle l'aiguille ferme le puits (ralenti).
const NEEDLE_SEAT: f64 = 0.06;
/// Compliance du puits d'emulsion + inertie du liquide : la depression est moyennee (s). Plage 5-30 ms.
const WELL_TAU: f64 = 0.012;
/// 2 temps : puits d'aiguille primaire, sans tube d'emulsion ; seule reste l'inertie du liquide (15-20 mm a 5-10 m/s).
/// L'essence suit alors chaque bouffee ; pendant un reflux elle recule dans le puits, qui doit se remplir avant de
/// debiter a nouveau : le dosage suit l'air net, et non la valeur efficace des oscillations du conduit.
const WELL_TAU_PRIMARY: f64 = 0.002;
/// Puits d'aiguille a ecran, usuel en 2 temps : il depasse dans le venturi et amplifie la depression.
const GAIN_HOODED: f64 = 2.0;
/// Hauteur utile du puits d'aiguille (m).
const WELL_HEIGHT: f64 = 0.015;
const CD_VENTURI: f64 = 0.85;
const CD_JET: f64 = 0.78;
/// Seuil d'amorcage : denivele de cuve + tension superficielle (Pa, amplifies).
const PRIME_PA: f64 = 90.0;
/// Depression a laquelle la moitie des trous d'emulsion est decouverte (plage 2-10 kPa).
const EMULSION_PA: f64 = 6000.0;
/// Ralenti et progression : les trous, au bord du papillon, se decouvrent avec lui ; carburant et air du
/// jeu suivent la meme ouverture, donc un dosage a peu pres constant, fixe par la vis de richesse. Reglage usuel
/// 1,5-3,5 % de CO, soit lambda 0,90-0,96. La charge piegee est plus riche : les residuels du melange riche
/// rapportent leur carburant non brule.
const IDLE_LAMBDA: f64 = 0.94;
/// Depression aval qui divise le dosage par racine de 2 (Pa).
const IDLE_DP_HALF: f64 = 800.0;
/// Section relative du papillon au-dela de laquelle le bord s'eloigne des trous.
const IDLE_REACH: f64 = 0.30;
/// Lissage de l'air moyen (s), et de la course du boisseau a depression.
const MEAN_TAU: f64 = 0.035;
/// Pompe de reprise (venturi fixe) : dose de la pleine course, en charges stoechiometriques de tous les
/// cylindres servis (0,5-1,5), et duree du jet (s).
const PUMP_CYCLES: f64 = 0.8;
const PUMP_TAU: f64 = 0.15;
/// Depression que le boisseau d'un carburateur a depression maintient au puits (Pa).
const CV_SET_PA: f64 = 2000.0;

#[derive(Clone, Debug)]
struct Carb {
    a_venturi: f64,
    a_main: f64,
    idle_ratio: f64,     // gicleur/nominal (la vis de richesse compense en partie)
    mean: f64,           // debit d'air net moyen d'un corps, kg/s
    load: f64,
    pump_dose: f64,      // kg pour toute la course du papillon (0 : pas de pompe)
    pump_well: f64,
    dp_well: f64,        // depressions moyennees par le puits
    dp_idle: f64,
    a_air: f64,
    a_nozzle: f64,
    cv: bool,
    /// boisseau commande : le papillon EST le venturi (diametres egaux, un corps par cylindre)
    slide: bool,
    well_tau: f64,
    /// 2 temps : volume du puits (kg) et manque a remplir (kg) ; volume nul = sans effet
    well: f64,
    deficit: f64,
    gain: f64,
    air_split: f64,      // debit par corps = mdot * air_split
    fuel_share: f64,     // carburant pour ce cylindre = debit d'un corps * fuel_share
    flow: f64,           // debit liquide
}

#[derive(Clone, Debug)]
pub struct FuelDelivery {
    pub fuel: Fuel,
    pub system: FuelSystem,
    /// Rampe commune (diesel) : remplace l'impulsion a debit constant.
    pub rail: Option<crate::diesel::CommonRail>,
    diesel: bool,
    lambda_map: Map2,
    soi_map: Map2,
    rate: f64,           // kg/s injecteur(s)
    eoi: f64,            // angle local de fin
    carb: Option<Carb>,
    p_ambient: f64,
    // film
    film: f64,
    // impulsion planifiee
    pulse_mass: f64,
    pulse_deg: f64,      // duree angulaire
    pulse_left: f64,     // masse restante
    soi: f64,            // diesel
    saturated: bool,
    /// impulsion du cycle pas encore commencee
    /// carburant en suspension dans la colonne d'air, pas encore passe (kg) ; air entre depuis le dernier
    /// pas, et depuis la derniere fermeture
    airborne: f64,
    carry: f64,
    drawn: f64,
    taken: f64,
    armed: bool,
    /// fin nominale franchie depuis le debut de l'impulsion
    passed: bool,
    phase: i32,
    /// injection directe / diesel : planifiee a un angle fixe. Port : dose deja engagee pour ce cycle (kg vapeur vise)
    committed: f64,
    // calculateur
    /// air frais net du dernier cycle, et pression de conduit moyenne d'alors
    air_est: f64,
    air_prev: f64,
    p_mean: f64,
    p_ref: f64,
    external: Option<(f64, u32)>,
    volume: f64,
    trim: f64,
    lambda_target: f64,
    /// Rapport cyclique ou fraction de la fenetre utilisee (0..1), pour l'affichage.
    pub duty: f64,
    /// Total injecte / debite depuis le debut (kg), pour consommation et bilans.
    pub total: f64,
    /// air non brule present a l'ouverture echappement, et fraction revenue au cycle suivant
    air_evo: f64,
    recycled: f64,
    /// fraction du liquide du carburateur deposee en film
    wet: f64,
}

/// Longueur (deg) de l'intersection de l'avance [th0, th0+dth] avec la fenetre [start, start+len] mod 720.
#[inline]
fn overlap(th0: f64, dth: f64, start: f64, len: f64) -> f64 {
    let a = (th0 - start).rem_euclid(720.0);
    let mut o = ((a + dth).min(len) - a).max(0.0);
    if a + dth > 720.0 { o += (a + dth - 720.0).min(len); }
    o
}
#[inline]
pub(crate) fn crossed(th0: f64, dth: f64, ev: f64) -> bool { dth > 0.0 && (ev - th0).rem_euclid(720.0) < dth }

/// Avance angulaire d'un pas, bouclage 720 compris ; negative si le moteur tourne a l'envers.
#[inline]
pub(crate) fn advance(th0: f64, th1: f64) -> f64 { crate::valve::wrap(th1 - th0) }

impl FuelDelivery {
    pub fn new(cfg: &EngineConfig, i: usize) -> Self {
        let f = &cfg.fueling;
        let fuel = Fuel::by_id(&f.fuel);
        let n = cfg.cylinders.len().max(1) as f64;
        let vd = cfg.displacement_m3() / n;
        let diesel = cfg.ignition_kind == IgnitionKind::Compression;
        let system = if diesel { FuelSystem::DirectInjection } else { f.system };
        let rpm_max = cfg.operating.limiter_rpm.max(1000.0);
        let full = 1.1 * 1.18 * vd / (fuel.afr * if diesel { 1.2 } else { 0.85 });
        // a defaut d'injecteur decrit : dimensionne pour la pleine charge au regime maxi
        let window = match (diesel, system) { (true, _) => 28.0, (_, FuelSystem::DirectInjection) => 150.0, _ => 540.0 };
        let default_rate = full / (window / (6.0 * rpm_max));
        let rate = match &f.injector {
            Some(j) if j.flow_cc_min > 0.0 => j.flow_cc_min * 1e-6 / 60.0 * fuel.rho * j.per_cylinder.max(1) as f64,
            _ => default_rate,
        };
        let eoi_before = f.injector.as_ref().map(|j| j.end_of_injection_deg)
            .unwrap_or(if system == FuelSystem::DirectInjection { 270.0 } else { 400.0 });
        let carb = (system == FuelSystem::Carburetor).then(|| {
            let (count, dv, dj, di, da, cv) = match &f.carburetor {
                Some(c) => (c.count.max(1) as f64, c.venturi_mm, c.main_jet_mm, c.idle_jet_mm, c.air_jet_mm, c.constant_velocity),
                None => (n, cfg.bore_mm * 0.42, 0.0, 0.0, 0.0, false),
            };
            let area = |d: f64| PI / 4.0 * (d * 1e-3).powi(2);
            let dj = if dj > 0.0 { dj } else { dv / 25.0 };
            // gicleur de ralenti usuel d'apres la cylindree servie par corps (0,38 mm pour 187 cc a 1200 tr/min)
            let served = vd * 1e6 * (n / count).max(1.0) * cfg.operating.idle_rpm;
            let di_nom = 0.38 * (served / 224e3).powf(0.25);
            let di = if di > 0.0 { di } else { di_nom };
            let individual = cfg.intake.layout == IntakeLayout::IndividualThrottles;
            // individuel : corps par cylindre ; plenum : `mdot` est deja celui d'un corps
            let per_cyl = (count / n).max(1.0);
            let (air_split, fuel_share) = if individual { (1.0 / per_cyl, per_cyl) } else { (1.0, count / n) };
            Carb {
                a_venturi: area(dv), a_main: area(dj), idle_ratio: di / di_nom, mean: 0.0, load: 1.0,
                pump_dose: if cv || cfg.is_two_stroke() { 0.0 } else { PUMP_CYCLES * 1.18 * vd * (n / count).max(1.0) / fuel.afr }, pump_well: 0.0,
                dp_well: 0.0, dp_idle: 0.0, a_air: area(da), a_nozzle: area(2.2 * dj),
                cv, slide: !cv && individual && cfg.intake.throttle_d_mm <= 1.08 * dv,
                well_tau: if cfg.is_two_stroke() { WELL_TAU_PRIMARY } else { WELL_TAU },
                well: if cfg.is_two_stroke() { area(2.2 * dj) * WELL_HEIGHT * fuel.rho } else { 0.0 }, deficit: 0.0,
                gain: if cfg.is_two_stroke() && !cv { GAIN_HOODED } else if individual && !cv { GAIN_PLAIN } else { GAIN_DIFFUSER }, air_split, fuel_share, flow: 0.0,
            }
        });
        FuelDelivery {
            rail: crate::diesel::CommonRail::new(cfg, &fuel, i),
            fuel, system, diesel, lambda_map: f.lambda_map.clone(), soi_map: f.ignition_map.clone(),
            rate, eoi: (360.0 - eoi_before).rem_euclid(720.0), carb, p_ambient: cfg.operating.ambient_pa,
            air_evo: 0.0, recycled: 0.0,
            film: 0.0, pulse_mass: 0.0, pulse_deg: 0.0, pulse_left: 0.0, soi: 350.0, saturated: false,
            airborne: 0.0, carry: 0.0, drawn: 0.0, taken: 0.0, armed: true, passed: false, phase: -1, committed: 0.0, air_prev: 0.0, p_mean: cfg.operating.ambient_pa, p_ref: cfg.operating.ambient_pa,
            external: None, volume: vd,
            air_est: 0.6 * 1.18 * vd, trim: 1.0, lambda_target: 1.0, duty: 0.0, total: 0.0,
            wet: if cfg.is_two_stroke() { FILM_X_CRANKCASE } else if cfg.intake.layout == IntakeLayout::IndividualThrottles { FILM_X_CARB_SHORT } else { FILM_X_CARB },
        }
    }

    pub fn is_direct(&self) -> bool { self.system == FuelSystem::DirectInjection }
    /// Fraction de chaleur latente prise au gaz.
    pub fn gas_cooling(&self) -> f64 {
        match self.system { FuelSystem::PortInjection => COOL_PORT, FuelSystem::Carburetor => COOL_CARB, FuelSystem::DirectInjection => COOL_DIRECT }
    }
    /// Reste a injecter de l'impulsion en cours (kg).
    pub fn pending(&self) -> f64 { self.rail.as_ref().map_or(self.pulse_left, |r| r.pending()) }
    pub fn film_mass(&self) -> f64 { self.film }
    pub fn lambda_target(&self) -> f64 { self.lambda_target }

    fn film_tau(rpm: f64) -> f64 { FILM_TAU0 / (1.0 + rpm / 2500.0) }

    /// Masse d'air frais prevue au prochain cycle (kg), fournie par la boucle (papillon, regime).
    /// Remplace l'estimation interne ; expire deux cycles apres le dernier appel.
    pub fn set_air_estimate(&mut self, kg: f64) {
        if kg.is_finite() && kg > 0.0 { self.external = Some((kg, 0)); }
    }
    /// Air prevu, kg.
    pub fn air_estimate(&self) -> f64 {
        match self.external {
            Some((m, _)) => m,
            None if self.system == FuelSystem::PortInjection => self.air_est * (self.p_mean / self.p_ref).clamp(0.6, 1.8),
            None => self.air_est,
        }
    }

    /// Air frais net entre au dernier cycle (kg), sans l'air recycle apres un rate : la base a utiliser
    /// pour une prevision externe (et non `telemetry().air_mass`, qui est l'air piege total).
    pub fn fresh_air(&self) -> f64 { self.air_est }

    /// Carburant vapeur vise pour un cycle (kg).
    fn demand(&mut self, rpm: f64, ctl: &CylControl) -> f64 {
        if !ctl.fuel || rpm < 30.0 { return 0.0; }
        self.lambda_target = self.lambda_map.eval(rpm, ctl.load).max(0.4);
        (self.air_estimate() / (self.fuel.afr * self.lambda_target) * self.trim - self.carry).max(0.0)
    }

    /// Dose liquide pour une demande : le film evapore une fraction 1-e par cycle, depot du jour compris.
    fn dose(&self, want: f64, rpm: f64) -> f64 {
        let e = (-(120.0 / rpm.max(30.0)) / Self::film_tau(rpm)).exp();
        ((want - self.film * (1.0 - e)) / (1.0 - FILM_X_INJ * e)).max(0.0)
    }

    fn plan(&mut self, rpm: f64, ctl: &CylControl, window_deg: f64) {
        let mut want = self.demand(rpm, ctl);
        self.committed = want;
        if self.system == FuelSystem::PortInjection { want = self.dose(want, rpm); }
        let deg_per_kg = 6.0 * rpm.max(30.0) / self.rate;
        let max = window_deg / deg_per_kg;
        self.saturated = want > max;
        let want = want.min(max);
        self.pulse_mass = want;
        self.pulse_left = want;
        self.pulse_deg = (want * deg_per_kg).max(1e-6);
        self.duty = self.pulse_deg / window_deg;
    }

    /// Injection de conduit : liquide injecte pendant le pas (kg).
    fn port_pulse(&mut self, dt: f64, th0: f64, dth: f64, rpm: f64, ctl: &CylControl) -> f64 {
        if dth <= 0.0 { return 0.0; }
        let to_end = (self.eoi - th0).rem_euclid(720.0);
        // la dose est reevaluee tous les 15 deg jusqu'a ce qu'il faille commencer
        let phase = (to_end / 15.0) as i32;
        let tick = phase != self.phase;
        self.phase = phase;
        let window = 720.0 * MAX_DUTY;
        if self.armed && to_end <= window {
            if tick { self.plan(rpm, ctl, window); }
            if to_end <= self.pulse_deg + dth { self.armed = false; self.passed = false; } else { return 0.0; }
        } else if !self.armed && tick && ctl.fuel && self.passed && self.pulse_left <= 0.0 && to_end > 720.0 - ASYNC_DEG {
            // impulsion finie, admission encore ouverte : complement si l'air prevu a augmente
            let want = self.demand(rpm, ctl);
            // la hausse n'agit que sur la part d'aspiration restante
            let left = ((to_end - (720.0 - ASYNC_DEG)) / ASYNC_DEG).clamp(0.0, 1.0);
            let lack = (want - self.committed) * left;
            if lack > 0.04 * want && self.committed > 0.0 {
                self.committed += lack;
                self.pulse_left = lack / (1.0 - FILM_X_INJ);
            }
        }
        let m = if self.pulse_left > 0.0 { (self.rate * dt).min(self.pulse_left) } else { 0.0 };
        self.pulse_left -= m;
        // cycle suivant : apres la fenetre asynchrone, ou plus tot si l'impulsion doit etre plus longue
        let next = (720.0 - ASYNC_DEG).max(1.1 * self.pulse_deg).min(window);
        if to_end < dth { self.passed = true; }
        else if !self.armed && self.passed && to_end <= next {
            self.armed = true;
            self.phase = -1;
        }
        m
    }

    /// Vapeur liberee dans le conduit (kg/s, moyenne sur le pas). 0 en injection directe.
    pub fn port_step(&mut self, dt: f64, th0: f64, th1: f64, rpm: f64, air: &AirPath, ctl: &CylControl) -> f64 {
        let dth = advance(th0, th1);
        let (liquid, x) = match self.system {
            FuelSystem::DirectInjection => return 0.0,
            FuelSystem::PortInjection => {
                let k = (dt * rpm.max(30.0) / 120.0).min(1.0);
                self.p_mean += (air.p_port - self.p_mean) * k;
                (self.port_pulse(dt, th0, dth, rpm, ctl), FILM_X_INJ)
            }
            FuelSystem::Carburetor => {
                let q = if ctl.fuel { self.carb_flow(dt, air, ctl.load) } else { 0.0 };
                (q * dt, self.wet)
            }
        };
        self.total += liquid;
        let tau = Self::film_tau(rpm);
        let evap = self.film * (dt / tau).min(1.0);
        self.film += x * liquid - evap;
        // Le carburant en suspension voyage avec la colonne d'air : il se libere au prorata de l'air qui
        // franchit la soupape. Libere en continu contre la soupape fermee, il entrerait d'un bloc pendant
        // le croisement et filerait a l'echappement.
        self.airborne += (1.0 - x) * liquid + evap;
        let m = self.drawn;
        self.drawn = 0.0;
        if m <= 0.0 || self.airborne <= 0.0 { return 0.0; }
        let out = self.airborne * (m / (self.air_est - self.taken).max(0.25 * self.air_est)).min(1.0);
        self.taken += m;
        self.airborne -= out;
        out / dt
    }

    /// Liquide injecte directement dans le cylindre pendant le pas (kg).
    pub fn direct_step(&mut self, th0: f64, dth: f64, rpm: f64, ctl: &CylControl) -> f64 {
        if !self.is_direct() || dth <= 0.0 { return 0.0; }
        if let Some(r) = &mut self.rail {
            let m = r.step(th0, dth, rpm, ctl.load, ctl.fuel);
            self.total += m;
            self.duty = r.duration_deg / 45.0;
            return m;
        }
        if self.diesel {
            // quantite decidee a 300 deg avec l'air du cycle ; debut = carte d'avance
            if crossed(th0, dth, 300.0) {
                self.soi = 360.0 - self.soi_map.eval(rpm, ctl.load).clamp(-10.0, 55.0);
                self.plan(rpm, ctl, 45.0);
            }
        } else if crossed(th0, dth, 0.0) {
            // fin nominale `eoi` ; l'impulsion commence au plus tot a la fermeture echappement et, si elle
            // est trop longue, deborde jusqu'a 70 deg avant le PMH combustion
            self.plan(rpm, ctl, DI_LATEST - DI_EARLIEST);
            self.soi = (self.eoi - self.pulse_deg).max(DI_EARLIEST);
        }
        if self.pulse_left <= 0.0 { return 0.0; }
                let m = (self.pulse_mass * overlap(th0, dth, self.soi, self.pulse_deg) / self.pulse_deg).min(self.pulse_left);
        self.pulse_left -= m;
        self.total += m;
        m
    }

    /// Bilan de la charge a l'ouverture echappement et part qui restera dans le cylindre : l'exces de
    /// carburant est deduit de la dose suivante (rate, cylindre noye) ; l'air non brule en reclame (reprise
    /// apres coupure).
    pub(crate) fn retain(&mut self, air: f64, fuel: f64, kept: f64) {
        // air non brule (coupure, rate) : la part reellement recyclee, reflux dans les conduits compris, est mesuree
        // a la fermeture admission ; la seule masse restee dans le cylindre la sous-estime (lambda 2,5 a la reprise)
        self.air_evo = air;
        let lean = air / (self.fuel.afr * self.lambda_target) > fuel;
        let kept = if lean { kept.max(self.recycled) } else { kept };
        self.carry = if self.carb.is_some() || self.diesel { 0.0 } else { kept * (fuel - air / (self.fuel.afr * self.lambda_target)) };
    }

    /// Air frais entre par la soupape pendant le pas (kg).
    #[inline]
    pub(crate) fn draw(&mut self, m: f64) { if m > 0.0 { self.drawn += m; } }

    /// Fermeture d'admission : air frais net du cycle (diesel : air piege, limite de fumee).
    pub(crate) fn on_intake_closed(&mut self, fresh: f64, trapped: f64) {
        self.recycled = if self.air_evo > 0.3 * trapped { ((trapped - fresh) / self.air_evo).clamp(0.0, 0.9) } else { 0.0 };
        self.air_prev = self.air_est;
        self.taken = 0.0;
        self.air_est = if self.diesel { trapped } else { fresh.clamp(0.02 * self.volume, 3.0 * self.volume) };
        self.p_ref = self.p_mean;
        self.external = self.external.and_then(|(m, k)| (k < 2).then_some((m, k + 1)));
        if self.diesel { self.external = None; }
        if let Some(r) = &mut self.rail { r.air = trapped; }
    }

    /// Fin de cycle : correction lente (sonde lambda), bornee a +/-25 %, seulement si le cylindre a
    /// brule normalement et a air etabli.
    pub(crate) fn learn(&mut self, lambda: f64, fired: bool) {
        if self.carb.is_some() || self.diesel || !fired || self.saturated { return; }
        if (self.air_est / self.air_prev.max(1e-12) - 1.0).abs() > 0.05 || !(0.6..1.6).contains(&(lambda / self.lambda_target)) { return; }
        let e = (lambda / self.lambda_target - 1.0).clamp(-0.2, 0.2);
        self.trim = (self.trim * (1.0 + 0.05 * e)).clamp(0.75, 1.25);
    }

    /// Debit de carburant (kg/s) pour ce cylindre. Principal : depression au venturi amplifiee,
    /// moins le seuil d'amorcage et la chute due a l'air d'emulsion. Ralenti/progression :
    /// depression en aval du papillon.
    fn carb_flow(&mut self, dt: f64, air: &AirPath, load: f64) -> f64 {
        let rho_f = self.fuel.rho;
        let Some(c) = self.carb.as_mut() else { return 0.0 };
        let m = air.mdot.abs() * c.air_split;
        let rho0 = air.rho.max(0.2);
        // boisseau commande : la section suit l'ouverture
        let slide = if c.slide { load.clamp(0.08, 1.0) } else { 1.0 };
        // vitesse au venturi, densite locale isentropique (2 iterations)
        let g = m / (CD_VENTURI * c.a_venturi * slide);
        let a2 = 1.4 * air.p.max(2e4) / rho0;
        let mut m2 = (g / rho0).powi(2) / a2;
        for _ in 0..2 {
            let d = 1.0 + 0.2 * m2.min(1.0);
            m2 = (g / rho0).powi(2) * d.powi(4) * d / a2; // (rho0/rho)^2 = d^5
        }
        m2 = m2.min(1.0);
        let d = 1.0 + 0.2 * m2;
        let dp_v = air.p * (1.0 - 1.0 / (d * d * d * d.sqrt()));
        let gain = if air.mdot < 0.0 { -REVERSAL * c.gain } else { c.gain };
        let lag = (dt / c.well_tau).min(1.0);
        let signal = gain * dp_v;
        // puits primaire : c'est la vitesse du liquide (racine signee) qui a de l'inertie, pas la depression
        let signal = if c.well > 0.0 { signal.signum() * signal.abs().sqrt() } else { signal };
        c.dp_well += (signal - c.dp_well) * lag;
        let slow = (dt / MEAN_TAU).min(1.0);
        c.dp_idle += (self.p_ambient - air.p_port - c.dp_idle) * slow;
        c.mean += (air.mdot * c.air_split - c.mean) * slow;
        let mean = c.mean.max(0.0);
        // Boisseau a depression : amorti, il suit le debit MOYEN et se ferme jusqu'a retablir la depression
        // de consigne (dp ~ 1/section^2). Le reseau ignore ce venturi variable et surestime donc les
        // oscillations a bas regime : la depression est calculee sur l'air net et la forme des bouffees.
        let (dp, frac) = if c.cv {
            let full = c.gain * PULSE_FORM * (mean / (CD_VENTURI * c.a_venturi)).powi(2) / (2.0 * rho0);
            (full.max(CV_SET_PA), (full / CV_SET_PA).min(1.0).sqrt())
        } else if c.well > 0.0 { (c.dp_well * c.dp_well.abs(), slide) } else { (c.dp_well, slide) };
        let needle = if c.cv || c.slide { ((frac - NEEDLE_SEAT) / (1.0 - NEEDLE_SEAT)).max(0.0).powf(NEEDLE_TAPER) } else { 1.0 };
        let suction = (dp - PRIME_PA).max(0.0);
        let cf = CD_JET * c.a_main * (2.0 * rho_f).sqrt();
        let ca = CD_JET * c.a_air * (2.0 * rho0).sqrt();
        // puits : y = depression au gicleur ; l'air d'emulsion entre d'autant plus que le niveau baisse
        let mut y = suction;
        for _ in 0..3 {
            let cae = ca * y / (y + EMULSION_PA);
            let k = (cf + cae) * (cf / rho_f + cae / rho0) / (2.0 * c.a_nozzle * c.a_nozzle);
            y = suction / (1.0 + k);
        }
        let mut main = cf * needle * y.sqrt();
        if c.well > 0.0 {
            c.deficit = (c.deficit + cf * needle * (-dp).max(0.0).sqrt() * dt).min(c.well);
            let fill = c.deficit.min(main * dt);
            c.deficit -= fill;
            main -= fill / dt;
        }
        // ralenti + progression ; alimentes par le puits principal, ils s'effacent a mesure qu'il debite
        let dpi = c.dp_idle.max(0.0);
        let reach = 1.0 / (1.0 + (load / IDLE_REACH).powi(2));
        let idle = mean / (IDLE_LAMBDA * self.fuel.afr) * c.idle_ratio * (dpi / (dpi + IDLE_DP_HALF)).sqrt() * reach;
        let idle = (idle - main).max(0.0);
        // pompe de reprise : le papillon qui s'ouvre chasse un volume proportionnel a sa course
        if c.pump_dose > 0.0 {
            c.pump_well = (c.pump_well + c.pump_dose * (load - c.load).max(0.0)).min(c.pump_dose);
        }
        c.load = load;
        let shot = c.pump_well * (dt / PUMP_TAU).min(1.0);
        c.pump_well -= shot;
        c.flow = main + idle + shot / dt;
        c.flow * c.fuel_share
    }

    /// Lambda instantane d'un ecoulement stationnaire au carburateur (banc de debit, sans film).
    pub fn carb_steady_lambda(&mut self, air: &AirPath, load: f64) -> f64 {
        let mut q = 0.0;
        for _ in 0..4000 { q = self.carb_flow(1e-3, air, load); }
        let cyl_air = self.carb.as_ref().map_or(0.0, |c| air.mdot.abs() * c.air_split * c.fuel_share);
        cyl_air / (q.max(1e-12) * self.fuel.afr)
    }
}

