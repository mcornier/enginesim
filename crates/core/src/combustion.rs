//! Modeles de combustion : allumage commande (Wiebe a duree physique) et compression (diesel).
//!
//! Le cylindre appelle `heat_release` a chaque sous-pas ; le modele renvoie la masse de carburant
//! brulee (kg). Le cylindre applique la stoechiometrie, l'energie et les limites de matiere.
use crate::fuel::Fuel;

/// Etat de la charge au debut du sous-pas.
#[derive(Clone, Copy, Debug)]
pub struct BurnCtx {
    pub dt: f64,
    pub theta: f64,   // angle local au debut du sous-pas, 0..720
    pub dtheta: f64,  // > 0
    pub rpm: f64,
    pub p: f64,
    pub t: f64,
    pub v: f64,
    pub gamma: f64,
    pub m_air: f64,
    pub m_fuel: f64,  // vapeur presente
    pub m_burnt: f64,
    /// carburant direct deja injecte ce cycle / prevu (kg), diesel
    pub injected: f64,
    pub planned: f64,
    /// soupape d'echappement ouverte : la flamme est soufflee
    pub quench: bool,
    /// jets d'une injection a rampe commune (nul sinon)
    pub spray: crate::diesel::Spray,
}

/// Bilan du cycle pour la telemetrie et le calculateur d'avance.
#[derive(Clone, Copy, Debug, Default)]
pub struct BurnInfo {
    pub fired: bool,
    pub ignition_deg: f64, // avance reelle, deg avant PMH (allumage, ou debut de combustion diesel)
    pub delay_deg: f64,    // 0-10 %
    pub duration_deg: f64, // 10-90 %
    pub ca50_nominal: f64, // deg apres PMH, sans dispersion cyclique
    pub knock: f64,        // integrale de Livengood-Wu (1 = auto-allumage)
}

pub trait CombustionModel: Send {
    /// Nouveau cycle : avance demandee (deg avant PMH) et autorisation d'allumer.
    fn schedule(&mut self, advance_deg: f64, enabled: bool);
    /// Masse de carburant brulee pendant le sous-pas (kg).
    fn heat_release(&mut self, c: &BurnCtx) -> f64;
    /// Une combustion est en cours (sous-pas fins necessaires).
    fn active(&self) -> bool;
    fn info(&self) -> BurnInfo;
    /// Angle etincelle -> 50 % brule (deg) estime pour cette charge ; sert a anticiper l'avance.
    fn half_burn(&self, _c: &BurnCtx) -> f64 { 0.0 }
}

/// Geometrie utile a la combustion.
#[derive(Clone, Copy, Debug)]
pub struct Chamber { pub bore: f64, pub stroke: f64, pub v_clear: f64, pub plugs: u32 }

/// Part du carburant (rapportee au carburant stoechiometrique) qui peut bruler : limitee par l'O2 en
/// melange riche, par le carburant en pauvre, transition lisse (heterogeneite). phi=1 -> 0,958 (n = 16).
pub fn burnable(phi: f64, n: f64) -> f64 { phi / (1.0 + phi.powf(n)).powf(1.0 / n) }

/// Carburant qui echappe a la flamme (interstices, coincement parietal).
const CREVICE_LOSS: f64 = 0.02;

// ------------------------------------------------------------------ allumage commande
/// Phase 0-10 % (Hires/Tabaczynski/Heywood) : C_D/S (Sp nu)^(1/3) (h/SL)^(2/3). Plage 700-1300.
const C_DELAY: f64 = 950.0;
/// Phase 10-90 % : C_B (B/h)/S (Sp nu)^(1/3) (h/SL)^(2/3). Plage 110-200 (culasse turbulente -> calme).
const C_BURN: f64 = 132.0;
/// Plusieurs bougies : n noyaux atteignent ensemble 10 % avec chacun 1/n du volume (rayon^3), d'ou
/// n^(-1/3) = 0,79 ; phase principale ~ distance moyenne a la bougie la plus proche, B/3 au centre
/// contre ~0,24 B pour deux bougies a +/-B/4, soit 0,72 ; 0,75 retenu (fronts qui se rejoignent).
const PLUG_EXP_DELAY: f64 = -1.0 / 3.0;
const PLUG_EXP_BURN: f64 = -0.415;
/// Attenuation de la flamme par les gaz residuels : exp(-k x) (equivaut a Rhodes-Keck jusqu'a 25 %).
const K_RESIDUAL: f64 = 4.4;
/// Au-dela de cette phase 0-10 % (deg) le noyau s'eteint : rate.
const MISFIRE_DEG: f64 = 85.0;
/// Dispersion cyclique relative de base (ecart-type du delai).
const COV_BASE: f64 = 0.06;
/// Ecart-type relatif du carburant brule (melange, interstices).
const COV_MASS: f64 = 0.010;

pub struct SparkIgnition {
    ch: Chamber,
    fuel: Fuel,
    rng: u64,
    advance: f64,
    enabled: bool,
    burning: bool,
    mass: f64,        // carburant qui brulera
    x: f64,
    elapsed: f64,     // deg depuis l'etincelle
    d_total: f64,     // echelle de Wiebe
    m1: f64,          // m + 1
    // gaz frais : compression isentropique depuis l'etincelle
    p_ref: f64,
    t_ref: f64,
    kappa: f64,
    armed: bool,
    pub info: BurnInfo,
}

impl SparkIgnition {
    pub fn new(ch: Chamber, fuel: Fuel, seed: u64) -> Self {
        SparkIgnition {
            ch, fuel, rng: seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xD1B5_4A32_D192_ED03,
            advance: 20.0, enabled: false, burning: false, mass: 0.0, x: 0.0, elapsed: 0.0,
            d_total: 60.0, m1: 3.5, p_ref: 1e5, t_ref: 300.0, kappa: 0.25, armed: false, info: BurnInfo::default(),
        }
    }
    fn uniform(&mut self) -> f64 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        (self.rng >> 11) as f64 / (1u64 << 53) as f64
    }
    fn gauss(&mut self) -> f64 {
        let s: f64 = (0..4).map(|_| self.uniform()).sum();
        ((s - 2.0) * 3f64.sqrt()).clamp(-2.5, 2.5)
    }
    /// Vitesse laminaire (m/s) : Metghalchi-Keck, residuels.
    pub fn laminar_speed(fuel: &Fuel, phi: f64, t: f64, p: f64, residual: f64) -> f64 {
        let ph = phi.clamp(0.3, 2.2);
        let [a, b, m] = fuel.sl;
        let sl0 = (a - b * (ph - m).powi(2)).max(0.008);
        let e = ph.clamp(0.7, 1.4) - 1.0;
        sl0 * (t / 298.0).powf(2.18 - 0.8 * e) * (p / 101_325.0).powf(-0.16 + 0.22 * e) * (-K_RESIDUAL * residual).exp()
    }
    /// (delai 0-10 %, duree 10-90 %) en degres.
    pub fn durations(&self, c: &BurnCtx) -> (f64, f64) {
        let m = c.m_air + c.m_fuel + c.m_burnt;
        let phi = c.m_fuel * self.fuel.afr / c.m_air.max(1e-12);
        let res = c.m_burnt / m;
        let sp = (2.0 * self.ch.stroke * c.rpm / 60.0).max(0.3);
        let ab = std::f64::consts::PI / 4.0 * self.ch.bore * self.ch.bore;
        let f = |t: f64, p: f64, v: f64| {
            let nu = 3.3e-5 * (t / 680.0).powf(0.7) * v / m;
            let h = v / ab;
            (sp * nu).cbrt() * (h / Self::laminar_speed(&self.fuel, phi, t, p, res)).powf(2.0 / 3.0) / self.ch.stroke
        };
        // le noyau se developpe pendant la compression : etat a mi-angle entre etincelle et PMH
        // (V - Vc ~ theta^2, donc le quart de l'exces de volume)
        let vr = (c.v / self.ch.v_clear).max(1.0);
        let k = vr.powf(0.30);
        let vh = vr / (1.0 + 0.25 * (vr - 1.0));
        let kh = vh.powf(0.30);
        let n = self.ch.plugs.max(1) as f64;
        let d = C_DELAY * n.powf(PLUG_EXP_DELAY) * f(c.t * kh, c.p * kh * vh, c.v / vh);
        // conditions ramenees au PMH pour la phase principale
        let b = C_BURN * n.powf(PLUG_EXP_BURN) * self.ch.bore * ab / self.ch.v_clear * f(c.t * k, c.p * k * vr, self.ch.v_clear);
        (d, b)
    }
    fn wiebe_shape(d: f64, b: f64) -> (f64, f64) {
        // ln(ln10/ln(1/0.9)) = 3.0844
        let m1 = (3.0844 / ((d + b) / d).ln()).clamp(1.8, 6.0);
        // x = 1 - exp(-(u/D)^m1) ; 10-90 % exact
        let (u10, u90) = (0.105_36f64.powf(1.0 / m1), 2.302_59f64.powf(1.0 / m1));
        (m1, b / (u90 - u10))
    }
    fn ignite(&mut self, c: &BurnCtx, adv: f64) {
        let (d0, b0) = self.durations(c);
        let res = c.m_burnt / (c.m_air + c.m_fuel + c.m_burnt);
        let phi = c.m_fuel * self.fuel.afr / c.m_air.max(1e-12);
        let (m1, dt0) = Self::wiebe_shape(d0, b0);
        // dispersion : croit avec les residuels et l'eloignement de la richesse optimale
        let cov = COV_BASE * (1.0 + 18.0 * res * res + 2.0 * (phi - 1.12).powi(2) / 0.1)
            / (self.ch.plugs.max(1) as f64).sqrt(); // noyaux independants
        let (g1, g2, g3) = (self.gauss(), self.gauss(), self.gauss());
        let d = d0 * (1.0 + cov * g1).clamp(0.6, 1.6);
        let b = b0 * (1.0 + 0.7 * cov * g2 + 0.3 * cov * g1).clamp(0.6, 1.6);
        self.p_ref = c.p;
        self.t_ref = c.t;
        self.info = BurnInfo {
            fired: d < MISFIRE_DEG && c.m_fuel > 0.0,
            ignition_deg: adv, delay_deg: d, duration_deg: b,
            ca50_nominal: dt0 * 0.693_15f64.powf(1.0 / m1) - adv, knock: self.info.knock,
        };
        if !self.info.fired { return; }
        let (m1, dt) = Self::wiebe_shape(d, b);
        self.m1 = m1;
        self.d_total = dt;
        self.x = 0.0;
        self.elapsed = 0.0;
        self.burning = true;
        self.mass = c.m_air / self.fuel.afr * burnable(phi, 16.0) * (1.0 - CREVICE_LOSS) * (1.0 + COV_MASS * (g3 - 1.0));
    }
}

impl CombustionModel for SparkIgnition {
    fn half_burn(&self, c: &BurnCtx) -> f64 {
        let (d, b) = self.durations(c);
        let (m1, dt) = Self::wiebe_shape(d, b);
        dt * 0.693_15f64.powf(1.0 / m1)
    }
    fn schedule(&mut self, advance_deg: f64, enabled: bool) {
        self.advance = advance_deg;
        self.enabled = enabled;
        self.armed = true;
        self.burning = false;
        self.info = BurnInfo { ignition_deg: advance_deg, ..Default::default() };
    }
    fn heat_release(&mut self, c: &BurnCtx) -> f64 {
        let mut frac = 1.0;
        if self.armed && c.theta > 180.0 {
            let to_spark = 360.0 - self.advance - c.theta;
            if to_spark < c.dtheta {
                self.armed = false;
                self.kappa = (c.gamma - 1.0) / c.gamma;
                self.p_ref = c.p;
                self.t_ref = c.t;
                if self.enabled && !c.quench { self.ignite(c, self.advance); }
                frac = (1.0 - (to_spark / c.dtheta).max(0.0)).clamp(0.0, 1.0);
            }
        }
        // cliquetis (Douaud-Eyzat / Livengood-Wu) dans les gaz frais
        if c.p > 6e5 && self.x < 0.85 && !c.quench {
            let tu = if self.burning { self.t_ref * (c.p / self.p_ref).powf(self.kappa) } else { c.t };
            // tau(ms) = 17,68 (ON/100)^3,402 p_atm^-1,7 exp(3800/T)
            let tau = 17.68e-3 * (3.402 * (self.fuel.octane() / 100.0).ln() - 1.7 * (c.p / 101_325.0).ln() + 3800.0 / tu).exp();
            self.info.knock += c.dt / tau;
        }
        if !self.burning { return 0.0; }
        if c.quench { self.burning = false; return 0.0; }
        self.elapsed += c.dtheta * frac;
        let x = 1.0 - (-(self.elapsed / self.d_total).powf(self.m1)).exp();
        let dm = (x - self.x) * self.mass;
        self.x = x;
        if x > 0.9995 { self.burning = false; }
        dm
    }
    fn active(&self) -> bool { self.burning }
    fn info(&self) -> BurnInfo { self.info }
}

// ------------------------------------------------------------------ allumage par compression
/// Injection directe : delai Hardenberg-Hase integre, puis Wiebe premelange + diffusion (Watson).
pub struct CompressionIgnition {
    ch: Chamber,
    fuel: Fuel,
    enabled: bool,
    delay_integral: f64,
    delay_deg: f64,
    delay_s: f64,
    lit: bool,
    done: bool,
    elapsed: f64,
    beta: f64,
    cd1: f64,
    cd2: f64,
    d_pre: f64,
    total: f64,
    burnt: f64,
    pub info: BurnInfo,
}

impl CompressionIgnition {
    pub fn new(ch: Chamber, fuel: Fuel) -> Self {
        CompressionIgnition {
            ch, fuel, enabled: false, delay_integral: 0.0, delay_deg: 0.0, delay_s: 0.0, lit: false, done: true,
            elapsed: 0.0, beta: 0.0, cd1: 14.0, cd2: 1.5, d_pre: 7.0, total: 0.0, burnt: 0.0, info: BurnInfo::default(),
        }
    }
    /// Delai Hardenberg-Hase en degres (p en Pa, T en K).
    pub fn delay(&self, p: f64, t: f64, rpm: f64) -> f64 {
        let sp = 2.0 * self.ch.stroke * rpm / 60.0;
        let ea = 618_840.0 / (self.fuel.cetane + 25.0);
        let pb = (p * 1e-5 - 12.4).max(1.0);
        (0.36 + 0.22 * sp) * (ea * (1.0 / (8.3143 * t) - 1.0 / 17_190.0) * (21.2 / pb).powf(0.63)).min(12.0).exp()
    }
}

impl CombustionModel for CompressionIgnition {
    fn schedule(&mut self, _advance_deg: f64, _enabled: bool) {
        // pas de bougie : seule la presence de carburant compte
        self.enabled = true;
        self.delay_integral = 0.0;
        self.delay_deg = 0.0;
        self.delay_s = 0.0;
        self.lit = false;
        self.done = false;
        self.burnt = 0.0;
        self.info = BurnInfo::default();
    }
    fn heat_release(&mut self, c: &BurnCtx) -> f64 {
        if !self.enabled || self.done || c.injected <= 0.0 { return 0.0; }
        if c.quench { self.done = true; return 0.0; }
        if !self.lit {
            self.delay_deg += c.dtheta;
            self.delay_s += c.dt;
            self.delay_integral += c.dtheta / self.delay(c.p, c.t, c.rpm);
            if self.delay_integral < 1.0 { return 0.0; }
            self.lit = true;
            self.elapsed = 0.0;
            let phi_g = c.planned * self.fuel.afr / c.m_air.max(1e-12);
            // Watson, Pilley & Marzouk
            let phi = phi_g.clamp(0.1, 1.5);
            self.beta = (1.0 - 0.926 * phi.powf(0.37) / (self.delay_s * 1e3).max(0.05).powf(0.26)).clamp(0.03, 0.95);
            self.beta = self.beta.min(c.injected / c.planned.max(1e-12));
            self.cd1 = 14.2 / phi.powf(0.644);
            self.cd2 = 0.79 * self.cd1.powf(0.25);
            self.d_pre = (3.0 + 0.5 * self.delay_deg).clamp(3.0, 15.0);
            self.total = c.m_air / self.fuel.afr * burnable(phi_g, 7.0) * 0.99;
            self.info = BurnInfo {
                fired: true, ignition_deg: 360.0 - c.theta, delay_deg: self.delay_deg,
                duration_deg: 125.0 * ((2.3026 / self.cd1).powf(1.0 / self.cd2) - (0.10536 / self.cd1).powf(1.0 / self.cd2)),
                ca50_nominal: 0.0, knock: 0.0,
            };
        }
        self.elapsed += c.dtheta;
        let xp = 1.0 - (-6.908 * (self.elapsed / self.d_pre).powi(3)).exp();
        let xd = 1.0 - (-self.cd1 * (self.elapsed / 125.0).powf(self.cd2)).exp();
        let x = self.beta * xp + (1.0 - self.beta) * xd;
        // jamais plus que ce qui a ete injecte
        let target = (x * self.total).min(0.98 * c.injected);
        let dm = (target - self.burnt).max(0.0);
        self.burnt += dm;
        if x > 0.9995 { self.done = true; }
        dm
    }
    fn active(&self) -> bool { self.lit && !self.done }
    fn info(&self) -> BurnInfo { self.info }
}
