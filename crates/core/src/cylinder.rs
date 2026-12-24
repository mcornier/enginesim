//! Cylindre 0D : masse, energie, especes (air, brules, carburant vapeur), parois, combustion.
//!
//! Appels par pas (voir aussi l'en-tete de fuel.rs) : `boundary(theta0)` -> `fuel_port` + `add_fuel` ->
//! `Network::step` -> `step`. Origine des angles : 0 = PMH croisement, 360 = PMH combustion. Le cycle
//! de telemetrie va de 0 a 720 (admission, compression, detente, echappement).
//!
//! Energie : U = somme m_k u_k(T), u = 0 a 298 K ; la reaction libere le PCI. L'inversion U -> T est
//! exacte (Newton), le travail est integre au trapeze : le bilan ferme a la precision machine.
use crate::combustion::{BurnCtx, Chamber, CombustionModel, CompressionIgnition, SparkIgnition};
use crate::config::{EngineConfig, IgnitionKind, Map2};
use crate::diesel::{DieselCombustion, Spray};
use crate::fuel::{advance, crossed, AirPath, FuelDelivery};
use crate::ports::{CylBoundary, CylFlows, PortFlow};
use crate::valve::{Valve, ValveKind};
use std::f64::consts::PI;
use std::sync::OnceLock;

pub use crate::fuel::CylControl;
#[path = "twostroke.rs"]
pub mod twostroke;

// ------------------------------------------------------------------ proprietes des gaz
const R_AIR: f64 = 287.05;
/// Produits de combustion d'un hydrocarbure (~28,7 g/mol).
const R_BURNT: f64 = 289.7;
/// Exces de carburant dans des gaz brules = CO + H2 (davantage de moles que la vapeur).
const R_CRACKED: f64 = 1000.0;
/// ... et leur formation coute de l'energie : chaque O2 manquant laisse ~530 kJ de CO/H2 alors que la
/// combustion stoechiometrique en degage ~403, soit une perte relative (530/403 - 1) = 0,31 par unite de
/// (phi - 1), en partie compensee par la dissociation moindre du melange riche. Plage 0,20-0,31.
const RICH_PENALTY: f64 = 0.25;
const DT_TAB: f64 = 10.0;
const N_TAB: usize = 460;
const T_REF: f64 = 298.15;
const T_MIN: f64 = 120.0;
const T_MAX: f64 = 4500.0;

/// [u_air, u_brules, u_carb, cv_air, cv_brules, cv_carb] tous les 10 K.
type Row = [f64; 6];
static TABLE: OnceLock<Vec<Row>> = OnceLock::new();

fn cv_species(t: f64) -> [f64; 3] {
    let interp = |x: &[f64], y: &[f64]| {
        if t <= x[0] { return y[0]; }
        for i in 1..x.len() { if t < x[i] { return y[i - 1] + (y[i] - y[i - 1]) * (t - x[i - 1]) / (x[i] - x[i - 1]); } }
        y[y.len() - 1]
    };
    const T: [f64; 9] = [200.0, 300.0, 500.0, 800.0, 1000.0, 1500.0, 2000.0, 2500.0, 3500.0];
    let air = interp(&T, &[1003.0, 1005.0, 1030.0, 1099.0, 1141.0, 1211.0, 1249.0, 1274.0, 1305.0]) - R_AIR;
    // gaz brules figes (CO2 19 %, H2O 9 %, N2 72 %) ...
    let frozen = interp(&T, &[1055.0, 1077.0, 1126.0, 1223.0, 1281.0, 1378.0, 1440.0, 1475.0, 1510.0]) - R_BURNT;
    // ... + energie de dissociation a l'equilibre, ~175 kJ/kg a 2700 K (50 bar)
    let diss = if t > 1800.0 { 3.0 * 2.4e-4 * (t - 1800.0).powi(2) } else { 0.0 };
    let fuel = interp(&[200.0, 300.0, 500.0, 800.0, 1200.0, 2000.0], &[1200.0, 1560.0, 2250.0, 2900.0, 3400.0, 3700.0]);
    [air, frozen + diss.min(4000.0), fuel]
}

fn table() -> &'static [Row] {
    TABLE.get_or_init(|| {
        let mut v = Vec::with_capacity(N_TAB);
        let mut u = [0.0f64; 3];
        for i in 0..N_TAB {
            let t = i as f64 * DT_TAB;
            let c = cv_species(t);
            if i > 0 {
                let p: &Row = &v[i - 1];
                for k in 0..3 { u[k] += 0.5 * (p[3 + k] + c[k]) * DT_TAB; }
            }
            v.push([u[0], u[1], u[2], c[0], c[1], c[2]]);
        }
        let i = (T_REF / DT_TAB) as usize;
        let f = T_REF / DT_TAB - i as f64;
        let z: Vec<f64> = (0..3).map(|k| v[i][k] * (1.0 - f) + v[i + 1][k] * f).collect();
        for r in v.iter_mut() { for k in 0..3 { r[k] -= z[k]; } }
        v
    })
}

/// (energie interne, cv) d'un melange de masses [air, brules, carburant] (J, J/K).
#[inline]
fn energy(tab: &[Row], t: f64, m: &[f64; 3]) -> (f64, f64) {
    let x = t.clamp(T_MIN, T_MAX) * (1.0 / DT_TAB);
    let i = (x as usize).min(N_TAB - 2);
    let f = x - i as f64;
    let (a, b) = (&tab[i], &tab[i + 1]);
    let l = |k: usize| a[k] + (b[k] - a[k]) * f;
    (m[0] * l(0) + m[1] * l(1) + m[2] * l(2), m[0] * l(3) + m[1] * l(4) + m[2] * l(5))
}

// ------------------------------------------------------------------ parois
/// Echelle de Woschni (1 = correlation d'origine, etablie sur diesel calme ; culasse a fort tumble 1,1-1,7).
const WOSCHNI_SCALE: f64 = 1.35;
/// Resistance thermique paroi -> eau (m2 K/W) : culasse, piston, chemise.
const R_WALL: [f64; 3] = [3.0e-4, 3.5e-4, 1.4e-4];
const T_COOLANT: f64 = 363.0;
/// Seuil vise pour l'integrale de cliquetis par l'avance automatique.
const KNOCK_TARGET: f64 = 0.90;
const CA50_TARGET: f64 = 8.0;

/// Grandeurs du dernier cycle complet (0-720 deg locaux).
#[derive(Clone, Copy, Debug, Default, serde::Serialize)]
pub struct CylTelemetry {
    pub cycles: u32,
    /// PMI haute pression (180-540), bar.
    pub imep_bar: f64,
    /// PMI de la boucle basse pression, bar, SIGNEE : negative = travail perdu.
    pub pmep_bar: f64,
    /// imep_bar + pmep_bar.
    pub imep_net_bar: f64,
    pub pmax_bar: f64,
    pub pmax_deg: f64,       // deg apres PMH combustion
    pub lambda: f64,         // masses piegees ; 0 si pas de carburant
    pub lambda_target: f64,  // consigne (injection), 0 en carburateur
    pub residual: f64,       // fraction massique de brules a la fermeture admission
    pub p_ivc_bar: f64,      // etat a la fermeture admission (levee de reference)
    pub t_ivc_k: f64,
    pub ca10: f64, pub ca50: f64, pub ca90: f64, // deg apres PMH (NaN si rate)
    pub ignition_deg: f64,   // avance, deg avant PMH
    pub burn_delay_deg: f64, // 0-10 %
    pub burn_duration_deg: f64, // 10-90 %
    pub fired: bool,
    /// 1 - integrale Livengood-Wu : <= 0 = cliquetis.
    pub knock_margin: f64,
    /// Recul d'avance applique par l'avance automatique (deg).
    pub knock_retard_deg: f64,
    pub air_mass: f64,       // kg pieges
    pub fuel_mass: f64,      // kg pieges (vapeur + injection directe)
    pub fuel_delivered: f64, // kg debites par l'alimentation pendant le cycle
    pub fuel_burnt: f64,     // kg
    pub combustion_eff: f64,
    pub egt_k: f64,          // moyenne massique du gaz sortant par l'echappement
    pub heat_loss_j: f64,
    pub work_j: f64,         // travail indique net
    pub injector_duty: f64,
    pub film_mass: f64,      // kg
    /// Balayage et carter-pompe (2 temps ; nul en 4 temps).
    pub two: twostroke::TwoStrokeTele,
}

/// Cumuls depuis l'origine (J, kg) : u1 - u0 = h_in - h_out... voir `EnergyAudit::error`.
#[derive(Clone, Copy, Debug, Default)]
pub struct EnergyAudit { pub u0: f64, pub enthalpy: f64, pub latent: f64, pub heat: f64, pub wall: f64, pub work: f64 }

#[derive(Clone, Copy, Debug, Default)]
struct Acc {
    w_hp: f64, w_lp: f64, pmax: f64, pmax_deg: f64,
    burnt: f64, m_out: f64, mt_out: f64, wall: f64,
    s_h: f64, s_ht: f64, time: f64, direct: f64, fuel0: f64,
}

pub struct CylinderModel {
    // geometrie
    bore: f64,
    stroke: f64,
    a_bore: f64,
    vd: f64,
    pub intake: Valve,
    pub exhaust: Valve,
    pub fuel: FuelDelivery,
    pub burn: Box<dyn CombustionModel>,
    /// Bougie debranchee (initialise d'apres la configuration, modifiable en marche).
    pub dead: bool,
    diesel: bool,
    /// Woschni : echelle, et terme de tourbillon (vitesse / vitesse moyenne de piston)
    woschni: f64,
    swirl_w: f64,
    ignition_map: Map2,
    auto: bool,
    tab: &'static [Row],
    // etat : masses [air, brules, carburant vapeur]
    m: [f64; 3],
    u: f64,
    t: f64,
    p: f64,
    r: f64,
    gamma: f64,
    v: f64,
    started: bool,
    t_wall: [f64; 3],
    b02: f64,
    // references du cycle
    ivc: (f64, f64, f64),    // p, T, V a la fermeture admission
    motored: Option<(f64, f64)>, // p, V a l'allumage
    trapped: [f64; 3],
    direct_ivc: f64,
    m_evo: f64, // masse a l'ouverture echappement, et fraction restante a sa fermeture
    kept: f64,
    fresh: f64, // air net entre par l'admission depuis la derniere fermeture
    heat_factor: f64,
    acc: Acc,
    marks: [f64; 3],
    curve: Vec<(f64, f64)>,
    // calculateur d'avance
    advance: f64,
    /// duree etincelle -> 50 % prevue a 290 deg, et rapport reel/prevu appris
    span: f64,
    span_gain: f64,
    retard: f64,
    tele: CylTelemetry,
    pub audit: EnergyAudit,
    /// Lumieres et carter-pompe : present en 2 temps seulement.
    two: Option<Box<twostroke::TwoState>>,
}

impl CylinderModel {
    pub fn new(cfg: &EngineConfig, i: usize) -> Self {
        let (bore, stroke) = (cfg.bore_mm * 1e-3, cfg.stroke_mm * 1e-3);
        let a_bore = PI / 4.0 * bore * bore;
        let vd = a_bore * stroke;
        let fuel = FuelDelivery::new(cfg, i);
        let ch = Chamber { bore, stroke, v_clear: vd / (cfg.compression_ratio - 1.0).max(1.0), plugs: cfg.fueling.spark_plugs };
        let diesel = cfg.ignition_kind == IgnitionKind::Compression;
        let burn: Box<dyn CombustionModel> = if fuel.rail.is_some() {
            Box::new(DieselCombustion::new(stroke, fuel.fuel, cfg.fueling.diesel.as_ref().map_or(0.0, |d| d.swirl), i))
        } else if diesel {
            Box::new(CompressionIgnition::new(ch, fuel.fuel))
        } else {
            Box::new(SparkIgnition::new(ch, fuel.fuel, i as u64 + 1))
        };
        let fuel_rail = fuel.rail.is_some();
        CylinderModel {
            bore, stroke, a_bore, vd,
            intake: Valve::new(&cfg.valvetrain.intake, ValveKind::Intake),
            exhaust: Valve::new(&cfg.valvetrain.exhaust, ValveKind::Exhaust),
            fuel, burn,
            dead: cfg.cylinders.get(i).map_or(false, |c| c.dead),
            diesel,
            // diesel : echelle d'origine, tourbillon explicite, 2,28 + 0,308 w_t / S_p avec w_t mesure a 0,7 B
            woschni: if fuel_rail { 1.0 } else { WOSCHNI_SCALE },
            swirl_w: if fuel_rail { 0.308 * cfg.fueling.diesel.as_ref().map_or(0.0, |d| d.swirl) * PI * 0.7 * bore / (2.0 * stroke) } else { 0.0 },
            ignition_map: cfg.fueling.ignition_map.clone(),
            auto: cfg.fueling.ignition_auto,
            tab: table(),
            m: [0.0; 3], u: 0.0, t: cfg.operating.ambient_k, p: cfg.operating.ambient_pa, r: R_AIR, gamma: 1.4, v: 0.0,
            started: false,
            t_wall: [430.0, 440.0, 390.0],
            b02: 3.26 * bore.powf(-0.2),
            ivc: (1e5, 330.0, vd), motored: None, trapped: [0.0; 3], direct_ivc: 0.0, fresh: 0.0, m_evo: 0.0, kept: 0.1, heat_factor: 1.0,
            acc: Acc::default(), marks: [f64::NAN; 3], curve: Vec::with_capacity(512),
            advance: 22.0, span: 0.0, span_gain: 1.0, retard: 0.0,
            tele: CylTelemetry::default(), audit: EnergyAudit::default(),
            two: twostroke::TwoState::new(cfg, i).map(Box::new),
        }
    }

    pub fn p(&self) -> f64 { self.p }
    pub fn t(&self) -> f64 { self.t }
    pub fn mass(&self) -> f64 { self.m[0] + self.m[1] + self.m[2] }
    /// Masses [air, brules, carburant vapeur] (kg).
    pub fn species(&self) -> [f64; 3] { self.m }
    pub fn internal_energy(&self) -> f64 { self.u }
    pub fn wall_temperatures(&self) -> [f64; 3] { self.t_wall }
    pub fn telemetry(&self) -> CylTelemetry { self.tele }

    /// Impose l'etat (essais, initialisation).
    pub fn set_state(&mut self, p: f64, t: f64, v: f64, yb: f64, yf: f64) {
        self.m = [1.0 - yb - yf, yb, yf];
        let r = self.gas_r();
        let m = p * v / (r * t);
        for x in &mut self.m { *x *= m; }
        self.t = t;
        self.v = v;
        self.u = energy(self.tab, t, &self.m).0;
        self.close_state();
        self.started = true;
        if self.two.is_some() { self.init_two(p, t, v); }
        self.audit = EnergyAudit { u0: self.u, ..Default::default() };
    }

    #[inline]
    fn gas_r(&self) -> f64 {
        let mt = self.m[0] + self.m[1] + self.m[2];
        let yb = self.m[1] / mt;
        let rf = self.fuel.fuel.r_vapour;
        let rf = rf + (R_CRACKED - rf) * yb * yb;
        (self.m[0] * R_AIR + self.m[1] * R_BURNT + self.m[2] * rf) / mt
    }
    /// U -> T (Newton), puis p, R, gamma.
    #[inline]
    fn close_state(&mut self) {
        let mut t = self.t;
        let mut c = 1.0;
        for _ in 0..6 {
            let (u, cv) = energy(self.tab, t, &self.m);
            c = cv;
            let d = (self.u - u) / cv;
            t = (t + d).clamp(T_MIN, T_MAX);
            if d.abs() < 0.02 { break; }
        }
        let mt = self.m[0] + self.m[1] + self.m[2];
        self.t = t;
        self.r = self.gas_r();
        self.p = mt * self.r * t / self.v;
        self.gamma = 1.0 + self.r * mt / c;
    }

    /// Etat vu par le reseau. `theta_local` : 0 = PMH croisement, 360 = PMH combustion.
    pub fn boundary(&self, theta_local: f64, rpm: f64) -> CylBoundary {
        if let Some(s) = &self.two { return self.boundary_two(s, theta_local); }
        let mt = self.mass();
        let i = if mt > 0.0 { 1.0 / mt } else { 0.0 };
        CylBoundary {
            p: self.p, t: self.t, yb: self.m[1] * i, yf: self.m[2] * i, gamma: self.gamma, r: self.r,
            area_in: self.intake.area(theta_local, rpm),
            area_ex: self.exhaust.area(theta_local, rpm),
        }
    }

    /// Alimentation du conduit : vapeur a donner a `Network::add_fuel` (kg/s). A appeler avant `Network::step`.
    pub fn fuel_port(&mut self, dt: f64, theta0: f64, theta1: f64, rpm: f64, air: &AirPath, ctl: &CylControl) -> f64 {
        if self.two.is_some() { self.inlet_two(dt, air.p_port); }
        self.fuel.port_step(dt, theta0, theta1, rpm, air, ctl)
    }

    pub fn step(&mut self, dt: f64, theta0: f64, theta1: f64, rpm: f64, v0: f64, v1: f64, flows: &CylFlows, ctl: &CylControl) {
        if !self.started { self.set_state(self.p, ctl.ambient_k, v0, 0.0, 0.0); }
        if self.two.is_some() { return self.step_two(dt, theta0, theta1, rpm, v0, v1, flows, ctl); }
        self.v = v0;
        let dth = advance(theta0, theta1);
        let th0 = theta0.rem_euclid(720.0);

        // evenements de cycle
        if crossed(th0, dth, 0.0) { self.end_cycle(); }
        if crossed(th0, dth, 200.0) {
            let map = self.ignition_map.eval(rpm, ctl.load);
            let adv = if self.auto && !self.diesel { self.advance - self.retard } else { map };
            let adv = if self.diesel { adv } else { adv.min(ctl.max_advance) };
            self.burn.schedule(adv.clamp(-35.0, 65.0), ctl.ignition && !self.dead);
            self.motored = None;
        }
        // La charge est connue : l'avance automatique suit la duree de flamme prevue pour ELLE. Sans cela, une
        // reprise a pleine charge garderait l'avance du ralenti (50 deg) et freinerait le moteur.
        if self.auto && !self.diesel && crossed(th0, dth, 290.0) {
            let c = BurnCtx { dt, theta: 290.0, dtheta: dth, rpm: rpm.max(100.0), p: self.p, t: self.t, v: self.v, gamma: self.gamma,
                              m_air: self.m[0], m_fuel: self.m[2], m_burnt: self.m[1], injected: 0.0, planned: 0.0, quench: false, spray: Spray::default() };
            self.span = self.burn.half_burn(&c);
            if self.span.is_finite() && self.span > 0.0 {
                self.advance = (self.span_gain * self.span - CA50_TARGET).clamp(-5.0, 60.0);
                self.burn.schedule((self.advance - self.retard).min(ctl.max_advance).clamp(-35.0, 65.0), ctl.ignition && !self.dead);
            }
        }
        let ivc = self.intake.close_angle(rpm).clamp(100.0, 290.0);
        if crossed(th0, dth, ivc) {
            self.ivc = (self.p, self.t, v0);
            self.trapped = self.m;
            self.direct_ivc = self.acc.direct;
            self.fuel.on_intake_closed(self.fresh, self.m[0]);
            self.fresh = 0.0;
        }
        let evo = self.exhaust.open_angle(rpm);

        if crossed(th0, dth, evo) {
            self.m_evo = self.mass();
            self.fuel.retain(self.m[0], self.m[2], self.kept);
        }
        if crossed(th0, dth, self.exhaust.close_angle(rpm)) && self.m_evo > 0.0 { self.kept = (self.mass() / self.m_evo).clamp(0.0, 0.6); }

        // sous-pas : 1 deg pendant la combustion, 2 deg sinon
        let fine = self.burn.active() || (th0 > 290.0 && th0 < 380.0);
        let n = ((dth.abs() / if fine { 1.0 } else { 2.0 }).ceil() as usize).clamp(1, 24);
        let h = dt / n as f64;
        let dv = (v1 - v0) / n as f64;
        let dths = dth / n as f64;

        // parois : coefficient de Woschni evalue une fois par pas
        let (hc, ht_dt) = self.wall_coefficient(rpm, th0, h);
        let cooling = self.fuel.gas_cooling() * self.fuel.fuel.latent;
        let direct = self.fuel.is_direct();

        for k in 0..n {
            let th = th0 + k as f64 * dths;
            let (p0, m0) = (self.p, self.m);
            let mut du = 0.0;
            // echanges aux soupapes
            let intake_latent = if direct { 0.0 } else { cooling };
            let a0 = self.m[0];
            du += self.exchange(&flows.intake, h, &m0, intake_latent);
            self.fresh += self.m[0] - a0;
            self.fuel.draw(self.m[0] - a0);
            let tl = self.t;
            du += self.exchange(&flows.exhaust, h, &m0, 0.0);
            if flows.exhaust.mdot < 0.0 {
                self.acc.m_out -= flows.exhaust.mdot * h;
                self.acc.mt_out -= flows.exhaust.mdot * h * tl;
            }
            // injection directe
            if direct {
                if let Some(r) = &mut self.fuel.rail { r.p_cyl = self.p; r.dt = h; }
                let dm = self.fuel.direct_step(th.rem_euclid(720.0), dths, rpm, ctl);
                if dm > 0.0 {
                    self.m[2] += dm;
                    self.acc.direct += dm;
                    let e = dm * self.fuel.fuel.r_vapour * T_REF;
                    self.audit.enthalpy += e;
                    self.audit.latent += dm * cooling;
                    du += e - dm * cooling;
                }
            }
            // combustion
            if dths > 0.0 && th > 180.0 && th < 600.0 {
                let c = BurnCtx {
                    dt: h, theta: th, dtheta: dths, rpm, p: self.p, t: self.t, v: self.v, gamma: self.gamma,
                    m_air: self.m[0], m_fuel: self.m[2], m_burnt: self.m[1],
                    injected: self.acc.direct, planned: self.acc.direct + self.fuel.pending(),
                    quench: th > evo,
                    spray: self.fuel.rail.as_ref().map_or(Spray::default(), |r| r.spray),
                };
                if self.motored.is_none() && (self.burn.active() || th > 360.0) { self.motored = Some((self.p, self.v)); }
                let afr = self.fuel.fuel.afr;
                if !self.burn.active() {
                    let phi = self.m[2] * afr / self.m[0].max(1e-12);
                    self.heat_factor = 1.0 - RICH_PENALTY * (phi - 1.0).clamp(0.0, 1.0);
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
                    self.curve.push((th + dths - 360.0, self.acc.burnt));
                }
            }
            // parois
            let al = 4.0 * (self.v + 0.5 * dv) / self.bore; // chemise decouverte
            let ah = 1.15 * self.a_bore;
            let q = hc * h * (ah * (self.t - self.t_wall[0]) + self.a_bore * (self.t - self.t_wall[1]) + al * (self.t - self.t_wall[2]));
            du -= q;
            self.acc.wall += q;
            self.audit.wall += q;
            // travail : predicteur isentropique, puis correction au trapeze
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
            let thm = th.rem_euclid(720.0);
            if (180.0..540.0).contains(&thm) { self.acc.w_hp += w } else { self.acc.w_lp += w }
            if self.p > self.acc.pmax && thm > 180.0 && thm < 540.0 { self.acc.pmax = self.p; self.acc.pmax_deg = thm + dths - 360.0; }
        }
        self.acc.s_h += hc * dt;
        self.acc.s_ht += ht_dt * n as f64;
        self.acc.time += dt;
    }

    /// Echange par une soupape pendant h ; renvoie l'apport d'energie. Sortie plafonnee a 50 % de la masse.
    #[inline]
    fn exchange(&mut self, f: &PortFlow, h: f64, m0: &[f64; 3], latent: f64) -> f64 {
        if f.mdot == 0.0 { return 0.0; }
        let dm = f.mdot * h;
        let (y, t) = if dm > 0.0 {
            let (yb, yf) = (f.yb.clamp(0.0, 1.0), f.yf.clamp(0.0, 1.0));
            ([(1.0 - yb - yf).max(0.0), yb, yf], f.t0)
        } else {
            let i = 1.0 / (m0[0] + m0[1] + m0[2]);
            ([m0[0] * i, m0[1] * i, m0[2] * i], self.t)
        };
        let mt = m0[0] + m0[1] + m0[2];
        let dm = dm.max(-0.5 * mt);
        let r = if dm > 0.0 { y[0] * R_AIR + y[1] * R_BURNT + y[2] * self.fuel.fuel.r_vapour } else { self.r };
        let e = dm * (energy(self.tab, t, &y).0 + r * t);
        let l = dm * y[2] * latent;
        for k in 0..3 { self.m[k] = (self.m[k] + dm * y[k]).max(0.0); }
        self.audit.enthalpy += e;
        self.audit.latent += l;
        e - l
    }

    /// Woschni : h = 3,26 B^-0,2 p^0,8 T^-0,55 w^0,8 (kPa, K, m/s).
    fn wall_coefficient(&self, rpm: f64, th: f64, h: f64) -> (f64, f64) {
        let sp = 2.0 * self.stroke * rpm.abs() / 60.0;
        let closed = th > 200.0 && th < 540.0;
        let mut w = if closed { 2.28 + self.swirl_w } else { 6.18 + 1.35 * self.swirl_w } * sp;
        if closed {
            if let Some((ps, vs)) = self.motored {
                let pm = ps * (1.32 * (vs / self.v).ln()).exp();
                let (pr, tr, vr) = self.ivc;
                w += 3.24e-3 * self.vd * tr / (pr * vr) * (self.p - pm).max(0.0);
            }
        }
        let hc = self.woschni * self.b02 * (0.8 * (self.p * 1e-3 * w.max(0.2)).ln() - 0.55 * self.t.ln()).exp();
        (hc, hc * self.t * h)
    }

    /// Angles 10, 50 et 90 % de la fraction reellement brulee.
    fn set_marks(&mut self, burnt: f64) {
        self.marks = [f64::NAN; 3];
        for (k, f) in [0.1, 0.5, 0.9].iter().enumerate() {
            let goal = f * burnt;
            let mut prev = None;
            for &(th, b) in &self.curve {
                if b >= goal && burnt > 0.0 {
                    self.marks[k] = match prev { Some((t0, b0)) => t0 + (th - t0) * (goal - b0) / f64::max(b - b0, 1e-18), None => th };
                    break;
                }
                prev = Some((th, b));
            }
        }
        self.curve.clear();
    }

    fn end_cycle(&mut self) {
        let a = self.acc;
        let info = self.burn.info();
        let total = self.trapped[2] + if self.fuel.is_direct() { (a.direct - self.direct_ivc).max(0.0) } else { 0.0 };
        let mt: f64 = self.trapped.iter().sum();
        let afr = self.fuel.fuel.afr;
        // instants de combustion d'apres la fraction reellement brulee
        self.set_marks(a.burnt);
        let bar = 1e-5 / self.vd;
        let lambda = if total > 1e-10 { self.trapped[0] / (total * afr) } else { 0.0 };
        self.tele = CylTelemetry {
            cycles: self.tele.cycles + 1,
            imep_bar: a.w_hp * bar, pmep_bar: a.w_lp * bar, imep_net_bar: (a.w_hp + a.w_lp) * bar,
            pmax_bar: a.pmax * 1e-5, pmax_deg: a.pmax_deg,
            lambda, lambda_target: if self.fuel.system == crate::config::FuelSystem::Carburetor { 0.0 } else { self.fuel.lambda_target() },
            residual: if mt > 0.0 { self.trapped[1] / mt } else { 0.0 },
            p_ivc_bar: self.ivc.0 * 1e-5, t_ivc_k: self.ivc.1,
            ca10: self.marks[0], ca50: self.marks[1], ca90: self.marks[2],
            ignition_deg: info.ignition_deg, burn_delay_deg: info.delay_deg, burn_duration_deg: if self.fuel.rail.is_some() && self.marks[2].is_finite() { self.marks[2] - self.marks[0] } else { info.duration_deg },
            fired: info.fired, knock_margin: 1.0 - info.knock, knock_retard_deg: self.retard,
            air_mass: self.trapped[0], fuel_mass: total, fuel_delivered: self.fuel.total - a.fuel0,
            fuel_burnt: a.burnt, combustion_eff: if total > 0.0 { a.burnt / total } else { 0.0 },
            egt_k: if a.m_out > 0.0 { a.mt_out / a.m_out } else { self.t },
            heat_loss_j: a.wall, work_j: a.w_hp + a.w_lp,
            injector_duty: self.fuel.duty, film_mass: self.fuel.film_mass(),
            two: Default::default(),
        };
        self.fuel.learn(lambda, info.fired);
        // avance automatique : CA50 vise, recul sur cliquetis
        if self.auto && info.fired {
            // optimum deduit de l'avance REELLE : pas d'emballement quand `max_advance` la plafonne
            if self.span > 0.0 {
                let g = (info.ignition_deg + info.ca50_nominal) / self.span;
                self.span_gain = (self.span_gain + 0.4 * (g - self.span_gain)).clamp(0.3, 2.0);
            }
            let e = info.knock - KNOCK_TARGET;
            self.retard = (self.retard + if e > 0.0 { (5.0 * e).min(4.0) } else { (4.0 * e).max(-0.6) }).clamp(0.0, 25.0);
        }
        // temperatures de paroi : equilibre flux moyen / conduction, relaxe
        if a.time > 0.0 {
            for k in 0..3 {
                let g = R_WALL[k] / a.time;
                let eq = (T_COOLANT + g * a.s_ht) / (1.0 + g * a.s_h);
                self.t_wall[k] += 0.4 * (eq.clamp(300.0, 750.0) - self.t_wall[k]);
            }
        }
        self.acc = Acc { fuel0: self.fuel.total, ..Default::default() };
    }
}

impl EnergyAudit {
    /// Residu du bilan (J) : U - U0 - (enthalpie - latent + chaleur - parois - travail).
    pub fn error(&self, u: f64) -> f64 { u - self.u0 - (self.enthalpy - self.latent + self.heat - self.wall - self.work) }
}
