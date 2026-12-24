//! Schema de configuration (JSON) : SEULE source de verite partagee Rust <-> interface.
//! Les suffixes donnent l'unite. Tout champ optionnel a un defaut serde.
use serde::{Deserialize, Serialize};

fn one() -> f64 { 1.0 }

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EngineConfig {
    pub id: String,
    pub name: String,                 // ex. "V2 75° — KTM LC8 1301"
    #[serde(default)] pub reference: Option<Reference>,
    #[serde(default)] pub ignition_kind: IgnitionKind,
    /// Fiche d'identite pour la recherche et les categories de l'interface.
    #[serde(default)] pub identity: Identity,
    #[serde(default)] pub cycle: CycleKind,
    /// 2 temps : lumieres, carter, clapets. Obligatoire si cycle = two_stroke (valvetrain est alors ignore).
    #[serde(default)] pub two_stroke: Option<TwoStroke>,
    /// Turbocompresseur + echangeur. None = atmospherique.
    #[serde(default)] pub turbo: Option<Turbo>,
    pub bore_mm: f64,
    pub stroke_mm: f64,
    pub rod_length_mm: f64,           // entraxe
    pub compression_ratio: f64,
    pub banks: Vec<Bank>,
    pub cylinders: Vec<CylinderCfg>,
    #[serde(default)] pub valvetrain: Valvetrain,
    pub intake: Intake,
    pub fueling: Fueling,
    pub exhaust: Exhaust,
    pub materials: MovingParts,
    pub operating: Operating,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IgnitionKind { #[default] Spark, Compression }

/// Donnees constructeur, pour comparaison/calibrage (jamais lues par la physique).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Reference {
    pub engine: String,
    #[serde(default)] pub displacement_cc: f64,
    pub power_kw: f64, pub power_rpm: f64,
    pub torque_nm: f64, pub torque_rpm: f64,
    #[serde(default)] pub sources: Vec<String>,
    #[serde(default)] pub notes: String,   // ce qui est verifie / estime
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Bank {
    pub name: String,
    pub angle_deg: f64,                       // 0 = vertical
    #[serde(default)] pub axis_offset_mm: f64, // desaxage de l'axe cylindre / vilebrequin (VR6)
}

/// PMH combustion du cylindre a l'angle vilebrequin :
///   firing = (360 - crank_offset + bank.angle) mod 720   (convention historique)
/// position physique du maneton = crank_offset mod 360.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CylinderCfg {
    pub bank: usize,
    pub crank_offset_deg: f64,                // 0..720
    #[serde(default)] pub dead: bool,         // bougie debranchee
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Valvetrain {
    pub intake: ValveSet,
    pub exhaust: ValveSet,
}

/// Admission : open = AOA (avant PMH), close = RFA (apres PMB).
/// Echappement : open = AOE (avant PMB), close = RFE (apres PMH).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ValveSet {
    pub count: u32,                           // par cylindre
    pub diameter_mm: f64,                     // tete de soupape
    pub lift_mm: f64,
    pub open_deg: f64,
    pub close_deg: f64,
    #[serde(default = "one")] pub ref_lift_mm: f64, // levee a laquelle les angles sont donnes
    #[serde(default = "one")] pub flow_quality: f64, // multiplicateur du Cd (culasse)
    /// Dephaseur : regime -> avance (deg vilo, + = plus tot). Vide = fixe.
    #[serde(default)] pub phaser: Vec<[f64; 2]>,
    /// Levee variable : regime -> multiplicateur de levee. Vide = fixe.
    #[serde(default)] pub lift_curve: Vec<[f64; 2]>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Segment { pub length_mm: f64, pub d_in_mm: f64, pub d_out_mm: f64 }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IntakeLayout { IndividualThrottles, Plenum }

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Intake {
    pub layout: IntakeLayout,
    /// De l'amont (cornet / plenum) vers la soupape, conduit de culasse inclus.
    pub runner: Vec<Segment>,
    pub throttle_d_mm: f64,                   // papillon (individuel, ou unique en amont du plenum)
    #[serde(default = "one_u")] pub throttle_count: u32, // papillons sur le plenum
    #[serde(default)] pub plenum_l: f64,      // Plenum seulement
    #[serde(default)] pub airbox_l: f64,      // 0 = aspiration directe
    #[serde(default)] pub snorkel: Option<Segment>, // entree d'air
}
fn one_u() -> u32 { 1 }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FuelSystem { PortInjection, DirectInjection, Carburetor }

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Fueling {
    pub system: FuelSystem,
    pub fuel: String,                         // "sp95" | "sp98" | "e85" | "diesel"
    /// Injection : lambda cible. rpm x charge (0..1).
    pub lambda_map: Map2,
    /// Avance allumage, deg avant PMH.
    pub ignition_map: Map2,
    /// true : ignore ignition_map, avance optimale (CA50 ~8 deg) limitee cliquetis.
    #[serde(default)] pub ignition_auto: bool,
    /// Bougies par cylindre (2 = double allumage, combustion plus rapide).
    #[serde(default = "one_u")] pub spark_plugs: u32,
    #[serde(default)] pub injector: Option<Injector>,
    #[serde(default)] pub carburetor: Option<Carburetor>,
    /// Rampe commune ; requis si ignition_kind = compression.
    #[serde(default)] pub diesel: Option<DieselInjection>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Injector {
    pub flow_cc_min: f64,                     // debit statique par injecteur (essence)
    pub per_cylinder: u32,
    pub end_of_injection_deg: f64,            // deg avant PMH combustion
    #[serde(default)] pub rail_bar: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Carburetor {
    pub count: u32,
    pub venturi_mm: f64,
    pub main_jet_mm: f64,                     // diametre de gicleur principal
    pub idle_jet_mm: f64,
    #[serde(default)] pub air_jet_mm: f64,    // compensation (enrichissement haut regime)
    #[serde(default)] pub constant_velocity: bool, // carbu a depression
}

/// Table bilineaire, values[i_load][i_rpm].
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Map2 { pub rpm: Vec<f64>, pub load: Vec<f64>, pub values: Vec<Vec<f64>> }

impl Map2 {
    pub fn eval(&self, rpm: f64, load: f64) -> f64 {
        fn loc(a: &[f64], x: f64) -> (usize, usize, f64) {
            if a.len() < 2 || x <= a[0] { return (0, 0, 0.0); }
            let n = a.len() - 1;
            if x >= a[n] { return (n, n, 0.0); }
            let i = a.iter().position(|&v| v > x).unwrap_or(n) - 1;
            (i, i + 1, (x - a[i]) / (a[i + 1] - a[i]).max(1e-9))
        }
        let (r0, r1, fr) = loc(&self.rpm, rpm);
        let (l0, l1, fl) = loc(&self.load, load);
        let g = |l: usize, r: usize| self.values.get(l).and_then(|v| v.get(r)).copied().unwrap_or(1.0);
        let a = g(l0, r0) * (1.0 - fr) + g(l0, r1) * fr;
        let b = g(l1, r0) * (1.0 - fr) + g(l1, r1) * fr;
        a * (1.0 - fl) + b * fl
    }
}

/// Graphe d'echappement libre : conduits (aretes) entre cylindres et noeuds.
/// Permet 4-1, 4-2-1, tubes H/X, boxers a primaires inegaux, silencieux a chambres...
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Exhaust {
    pub nodes: Vec<ExNode>,
    pub pipes: Vec<ExPipe>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ExNode { pub id: String, pub label: String, pub kind: ExNodeKind }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExNodeKind {
    Junction,                                 // liaison / collecteur
    Chamber { volume_l: f64 },                // chambre de silencieux
    Outlet,                                   // sortie a l'air libre
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExSource { Cylinder(usize), Node(String) }

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ExPipe {
    pub id: String,
    pub label: String,
    pub from: ExSource,
    pub to: String,                           // id de noeud
    pub segments: Vec<Segment>,               // du cylindre vers la sortie
    /// 0 = tube lisse ; 1 = silencieux a absorption tres garni (tube perfore + laine).
    #[serde(default)] pub absorption: f64,
}

/// Identifiants : alu_cast, alu_forged, iron_cast, steel_cast, steel_forged_light,
/// steel_forged_heavy, titanium (voir materials.rs).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MovingParts {
    pub piston: Part, pub pin: Part, pub rod: Part, pub crankshaft: Part,
    pub intake_valve: Part, pub exhaust_valve: Part,
    pub flywheel_mass_kg: f64, pub flywheel_diameter_mm: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Part {
    pub material: String,
    /// Masse mesuree (g) ; absente = calculee d'apres geometrie x densite.
    #[serde(default)] pub mass_g: Option<f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Operating {
    pub idle_rpm: f64,
    pub redline_rpm: f64,
    pub limiter_rpm: f64,
    #[serde(default = "patm")] pub ambient_pa: f64,
    #[serde(default = "tatm")] pub ambient_k: f64,
    /// Inertie ramenee supplementaire (alternateur, embrayage...) kg.m2
    #[serde(default)] pub extra_inertia: f64,
    /// Multiplicateur de frottement (calibrage, ~1).
    #[serde(default = "one")] pub friction_scale: f64,
}
fn patm() -> f64 { 101_325.0 }
fn tatm() -> f64 { 298.0 }

impl EngineConfig {
    pub fn displacement_m3(&self) -> f64 {
        std::f64::consts::PI / 4.0 * (self.bore_mm * 1e-3).powi(2) * self.stroke_mm * 1e-3 * self.cylinders.len() as f64
    }
    pub fn firing_deg(&self, i: usize) -> f64 {
        let c = &self.cylinders[i];
        (360.0 - c.crank_offset_deg + self.banks[c.bank].angle_deg).rem_euclid(720.0)
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Identity {
    #[serde(default)] pub maker: String,      // "KTM"
    #[serde(default)] pub engine_code: String, // "LC8", "S54B32"
    #[serde(default)] pub vehicle: String,    // "1290 Super Duke R"
    #[serde(default)] pub years: String,      // "2014-2019"
    #[serde(default)] pub usage: String,      // "moto" | "auto" | "competition" | "scooter"
    #[serde(default)] pub keywords: Vec<String>,
}

/// Convention 2 temps : l'angle moteur global reste sur 0..720 (2 tours = 2 combustions par cylindre)
/// afin que traces, ordres et interface gardent la meme fenetre. Les ordres restent en multiples du regime.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CycleKind { #[default] FourStroke, TwoStroke }

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TwoStroke {
    /// Durees d'ouverture symetriques autour du PMB, en deg vilebrequin.
    pub exhaust_duration_deg: f64,
    pub transfer_duration_deg: f64,
    pub exhaust_port_width_mm: f64,           // corde totale developpee
    pub transfer_port_width_mm: f64,          // somme des transferts + boost
    #[serde(default = "one")] pub flow_quality: f64,
    pub crankcase_compression: f64,           // rapport de compression primaire, ~1.3-1.55
    pub transfer_length_mm: f64,
    pub induction: Induction,
    /// Valve a l'echappement : regime -> fraction de la hauteur de lumiere (0..1). Vide = fixe.
    #[serde(default)] pub power_valve: Vec<[f64; 2]>,
    /// Huile melangee (ex. 0.02 = 2 %), pour l'information et le frottement.
    #[serde(default)] pub oil_ratio: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Induction {
    /// Clapets dans le carter.
    Reed { petals: u32, width_mm: f64, length_mm: f64, thickness_mm: f64, max_lift_mm: f64 },
    /// Admission par la jupe du piston.
    PistonPort { duration_deg: f64, width_mm: f64 },
    /// Distributeur rotatif : ouverture avant PMH / fermeture apres PMH.
    RotaryValve { open_deg: f64, close_deg: f64, area_mm2: f64 },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Turbo {
    pub compressor_wheel_mm: f64,             // exducteur
    pub turbine_wheel_mm: f64,
    pub turbine_area_mm2: f64,                // section efficace au col (AR), mini si geometrie variable
    /// Section maxi si geometrie variable ; 0 = fixe avec wastegate.
    #[serde(default)] pub turbine_area_max_mm2: f64,
    #[serde(default)] pub wastegate_d_mm: f64,
    pub compressor_efficiency: f64,           // pic, 0.65-0.78
    pub turbine_efficiency: f64,
    pub inertia_kgm2: f64,
    pub max_speed_rpm: f64,
    /// Pression de suralimentation visee (bar relatif) selon regime, a pleine charge.
    pub boost_target: Vec<[f64; 2]>,
    #[serde(default)] pub intercooler_efficiency: f64, // 0 = pas d'echangeur
    #[serde(default)] pub intercooler_volume_l: f64,
    #[serde(default)] pub intercooler_drop_pa: f64,    // perte au debit nominal
    /// Noeud d'echappement ou se trouve la turbine (id d'ExNode).
    pub turbine_node: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DieselInjection {
    pub nozzle_holes: u32,
    pub nozzle_hole_mm: f64,
    /// Pression de rampe (bar), regime x charge.
    pub rail_map: Map2,
    /// Debut d'injection principale (deg avant PMH), regime x charge.
    pub main_timing_map: Map2,
    /// Pilote : quantite (mg) et avance sur la principale (deg). 0 = sans.
    #[serde(default)] pub pilot_mg: f64,
    #[serde(default)] pub pilot_advance_deg: f64,
    /// Quantite injectee maxi par coup (mg), regime -> mg (couple maxi).
    pub full_load_mg: Vec<[f64; 2]>,
    /// Lambda mini avant limitation de fumee.
    pub smoke_lambda: f64,
    #[serde(default)] pub egr_map: Option<Map2>, // fraction 0..1
    #[serde(default)] pub swirl: f64,
}
