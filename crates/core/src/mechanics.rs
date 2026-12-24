//! Cotes parametriques, masses, inertie, couples, equilibrage, frottements et limites mecaniques.
//!
//! Unites : SI dans les methodes de `Mechanics` ; mm et grammes dans `Description`.
//! `theta` des methodes moteur = angle vilebrequin MOTEUR en degres ;
//! theta_local(i) = theta - firing_deg(i) + 360 (mod 720).
use crate::config::{EngineConfig, Part};
use crate::kinematics::Kinematics;
use crate::materials::{self, Material};
use serde::Serialize;
use std::f64::consts::PI;

// ---------------------------------------------------------------- description

#[derive(Clone, Debug, Serialize)]
pub struct Description {
    pub architecture: String,
    pub cylinder_count: usize,
    pub unit_displacement_cc: f64,
    pub displacement_cc: f64,
    pub bore_stroke_ratio: f64,
    pub rod_stroke_ratio: f64,
    pub compression_ratio: f64,
    pub clearance_volume_cc: f64,
    pub dims: Dimensions,
    pub cylinders: Vec<CylinderDesc>,
    pub masses: Vec<PartMass>,
    /// Par cylindre.
    pub reciprocating_mass_g: f64,
    /// Par cylindre (tete de bielle).
    pub rotating_mass_g: f64,
    pub inertia: Inertia,
    pub firing: Firing,
    pub balance: Balance,
    pub limits: Limits,
    pub alerts: Vec<Alert>,
    /// Lumieres et carter (2 temps seulement).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub two_stroke: Option<TwoStrokeDesc>,
}

/// Cotes de dessin d'un 2 temps (mm, mm2). Les hauteurs partent du PMB (arete basse des lumieres).
#[derive(Clone, Debug, Serialize)]
pub struct TwoStrokeDesc {
    pub exhaust_port_height: f64,
    pub exhaust_port_width: f64,
    pub exhaust_port_area_mm2: f64,
    pub transfer_port_height: f64,
    pub transfer_port_width: f64,
    pub transfer_port_area_mm2: f64,
    /// Ouverture, deg apres PMH.
    pub exhaust_open_deg: f64,
    pub transfer_open_deg: f64,
    /// Course utile (fermeture d'echappement -> PMH) et rapport de compression correspondant.
    pub trapped_stroke: f64,
    pub trapped_compression_ratio: f64,
    pub crankcase_volume_bdc_cc: f64,
    /// reed | piston_port | rotary_valve
    pub induction: &'static str,
    pub reed_frequency_hz: Option<f64>,
    pub has_power_valve: bool,
    pub oil_ratio: f64,
    /// Les champs `lift_in` / `lift_ex` des traces sont alors des sections en mm2.
    pub trace_unit: &'static str,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Dimensions {
    pub bore: f64,
    pub stroke: f64,
    pub crank_radius: f64,
    pub piston: PistonDim,
    pub pin: PinDim,
    pub rod: RodDim,
    pub crankshaft: CrankDim,
    pub flywheel: FlywheelDim,
    pub intake_valve: ValveDim,
    pub exhaust_valve: ValveDim,
    pub cylinder_pitch: f64,
    pub engine_length: f64,
    pub liner_length: f64,
    pub deck_height: f64,
}
#[derive(Clone, Copy, Debug, Serialize)]
pub struct PistonDim { pub diameter: f64, pub height: f64, pub compression_height: f64,
    pub skirt_length: f64, pub crown_thickness: f64, pub pin_below_crown: f64 }
#[derive(Clone, Copy, Debug, Serialize)]
pub struct PinDim { pub outer_d: f64, pub inner_d: f64, pub length: f64 }
#[derive(Clone, Copy, Debug, Serialize)]
pub struct RodDim { pub length: f64, pub big_bore_d: f64, pub big_outer_d: f64, pub big_width: f64,
    pub small_bore_d: f64, pub small_outer_d: f64, pub small_width: f64,
    pub beam_height: f64, pub beam_width: f64, pub web_thickness: f64, pub beam_area_mm2: f64 }
#[derive(Clone, Copy, Debug, Serialize)]
pub struct CrankDim { pub main_journal_d: f64, pub main_journal_width: f64, pub main_count: usize,
    pub crankpin_d: f64, pub crankpin_width: f64, pub throw_count: usize,
    pub web_thickness: f64, pub web_width: f64,
    pub counterweight_radius: f64, pub counterweight_thickness: f64, pub counterweight_arc_deg: f64 }
#[derive(Clone, Copy, Debug, Serialize)]
pub struct FlywheelDim { pub diameter: f64, pub thickness: f64 }
#[derive(Clone, Copy, Debug, Serialize)]
pub struct ValveDim { pub count: u32, pub head_d: f64, pub stem_d: f64, pub length: f64,
    pub head_thickness: f64, pub lift: f64 }

#[derive(Clone, Copy, Debug, Serialize)]
pub struct CylinderDesc {
    pub index: usize,
    pub bank: usize,
    pub bank_angle_deg: f64,
    pub axis_offset_mm: f64,
    /// Position angulaire du maneton (deg) a theta moteur = 0.
    pub pin_angle_deg: f64,
    /// Numero de coude de vilebrequin (deux bielles cote a cote = meme numero).
    pub throw_index: usize,
    /// Ecart du maneton de ce cylindre par rapport a la position moyenne de son coude (deg, signe).
    /// Non nul = manetons decales (split pin) : dessiner un demi-maneton par cylindre.
    pub pin_split_deg: f64,
    /// Position le long du vilebrequin, centree (mm).
    pub z_mm: f64,
    pub firing_deg: f64,
    /// Angle maneton/axe cylindre au PMH reel (desaxage).
    pub tdc_shift_deg: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct PartMass {
    /// piston, pin, rod, crankshaft, intake_valve, exhaust_valve, flywheel
    pub part: &'static str,
    pub label: &'static str,
    pub material: String,
    pub material_label: &'static str,
    /// Masse unitaire (g).
    pub mass_g: f64,
    pub count: u32,
    /// true : masse imposee par la configuration.
    pub imposed: bool,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Inertia {
    pub crankshaft: f64,
    pub rods_rotating: f64,
    pub flywheel: f64,
    pub extra: f64,
    /// Moyenne sur un tour de l'inertie ramenee des masses alternatives.
    pub reciprocating_mean: f64,
    pub total: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Firing {
    /// Indices de cylindre (base 1) dans l'ordre d'allumage a partir du cylindre 1.
    pub order: Vec<usize>,
    /// Intervalle apres chaque allumage de `order` (deg), somme 720.
    pub intervals_deg: Vec<f64>,
    pub even: bool,
    pub simultaneous: bool,
}

/// Amplitudes crete (N, N.m) au regime `rpm`. `*_residual` = ce qui reste apres contrepoids
/// ideaux (composante contre-rotative : seul un arbre d'equilibrage l'annule).
#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct Balance {
    pub rpm: f64,
    pub primary_force_n: f64,
    pub primary_force_residual_n: f64,
    pub primary_couple_nm: f64,
    pub primary_couple_residual_nm: f64,
    pub secondary_force_n: f64,
    pub secondary_couple_nm: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Limits {
    pub mean_piston_speed_redline: f64,
    pub mean_piston_speed_limiter: f64,
    pub max_piston_accel_g_limiter: f64,
    /// Effort de traction bielle au PMH au rupteur (N).
    pub rod_tension_n: f64,
    /// Effort de compression (pression de combustion estimee) (N).
    pub rod_compression_n: f64,
    pub rod_safety: f64,
    pub rod_rpm_max: f64,
    pub piston_rpm_max: f64,
    pub crankshaft_rpm_max: f64,
    pub valve_float_rpm: f64,
    pub mechanical_rpm_max: f64,
    /// bielle, piston, vilebrequin, soupapes
    pub limiting_part: &'static str,
    pub valve_piston_margin_mm: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Alert {
    /// info, warn, error
    pub level: &'static str,
    pub code: &'static str,
    pub message: String,
}

// ---------------------------------------------------------------- moteur mecanique

#[derive(Clone, Copy, Debug)]
struct Cyl { kin: Kinematics, firing: f64 }

#[derive(Clone, Copy, Debug, Default)]
struct Friction {
    /// kPa constants / proportionnels, precalcules (Patton-Nitschke-Heywood)
    seal: f64, bearing_n: f64, turb_n2: f64, skirt_sp: f64, ring: f64,
    cam_const: f64, cam_n: f64, follower: f64, v_hydro_sqrt: f64, v_mixed: f64,
    inertial_w2: f64,
    cr: f64, stroke: f64, vd_total: f64,
    /// 2 temps : taux d'huile, sinon negatif ; angle du cycle (rad)
    oil: f64, cycle_rad: f64,
}

#[derive(Clone, Debug)]
pub struct Mechanics {
    cyl: Vec<Cyl>,
    m_rec: f64,
    j_const: f64,
    j_mean: f64,
    ambient: f64,
    friction_scale: f64,
    fr: Friction,
    desc: Description,
}

pub fn describe(cfg: &EngineConfig) -> Description { Mechanics::new(cfg).desc }

/// Rapport de calibrage global du modele PNH (huiles et segments modernes).
const PNH_SCALE: f64 = 0.95;
/// Course type des moteurs de la base PNH (m).
const AUX_STROKE: f64 = 0.086;

fn material<'a>(p: &Part, fallback: &str, part: &str, alerts: &mut Vec<Alert>) -> &'a Material {
    match materials::get(&p.material) {
        Some(m) => {
            if !m.parts.contains(&part) {
                alerts.push(alert("warn", "material_incompatible",
                    format!("Matériau « {} » inhabituel pour la pièce « {} ».", m.label, part_label(part))));
            }
            m
        }
        None => {
            alerts.push(alert("error", "material_unknown",
                format!("Matériau inconnu « {} » : « {} » utilisé.", p.material, fallback)));
            materials::get(fallback).expect("materiau par defaut")
        }
    }
}

fn part_label(p: &str) -> &'static str {
    match p {
        "piston" => "Piston", "pin" => "Axe de piston", "rod" => "Bielle",
        "crankshaft" => "Vilebrequin", "intake_valve" => "Soupape d'admission",
        "exhaust_valve" => "Soupape d'échappement", _ => "Volant moteur",
    }
}

fn alert(level: &'static str, code: &'static str, message: String) -> Alert { Alert { level, code, message } }

fn angle_diff(a: f64, b: f64) -> f64 { ((a - b + 180.0).rem_euclid(360.0) - 180.0).abs() }

/// Regroupe les cylindres en coudes (bielles 2k et 2k+1 d'un V classique, sans desaxage, ou tout
/// couple sur le meme maneton ; VR et boxer : un coude par cylindre) et place chacun le long du vilebrequin (mm, centre).
fn layout(cfg: &EngineConfig, big_width: f64) -> (Vec<(usize, f64)>, usize, usize, f64) {
    let n = cfg.cylinders.len();
    let b = cfg.bore_mm;
    let ang = |i: usize| cfg.banks.get(cfg.cylinders[i].bank).map(|k| k.angle_deg).unwrap_or(0.0);
    let pin = |i: usize| cfg.cylinders[i].crank_offset_deg.rem_euclid(360.0);
    let nb = cfg.banks.len();
    let max_bank = (0..n).flat_map(|i| (0..n).map(move |j| (i, j)))
        .map(|(i, j)| angle_diff(ang(i), ang(j))).fold(0.0, f64::max);
    let staggered = nb > 1 && (max_bank < 30.0 || max_bank > 150.0);
    let mut out = vec![(0usize, 0.0f64); n];
    let off = |i: usize| cfg.banks.get(cfg.cylinders[i].bank).map(|k| k.axis_offset_mm.abs()).unwrap_or(0.0);
    let (mut i, mut throw, mut z) = (0usize, 0usize, 0.0f64);
    while i < n {
        let pair = i % 2 == 0 && i + 1 < n && cfg.cylinders[i].bank != cfg.cylinders[i + 1].bank && {
            let d = angle_diff(ang(i), ang(i + 1));
            angle_diff(pin(i), pin(i + 1)) < 1.0
                || ((30.0..=150.0).contains(&d) && off(i) < 0.1 && off(i + 1) < 0.1)
        };
        if pair {
            out[i] = (throw, z - 0.5 * big_width);
            out[i + 1] = (throw, z + 0.5 * big_width);
            z += (1.2 * b).max(b + 12.0);
            i += 2;
        } else {
            out[i] = (throw, z);
            z += if staggered { (0.62 * b).max(big_width + 10.0) } else { (1.13 * b).max(b + 8.0) };
            i += 1;
        }
        throw += 1;
    }
    let lo = out.iter().map(|o| o.1).fold(f64::MAX, f64::min);
    let hi = out.iter().map(|o| o.1).fold(f64::MIN, f64::max);
    for o in out.iter_mut() { o.1 -= 0.5 * (lo + hi); }
    // un bicylindre a plat n'a que deux paliers ; sinon un palier entre chaque coude
    let mains = if staggered && max_bank > 150.0 && n <= 2 { 2 } else { throw + 1 };
    let pitch = if throw > 1 { (hi - lo) / (throw - 1) as f64 } else { 1.13 * b };
    (out, throw, mains, pitch)
}

fn architecture(cfg: &EngineConfig) -> String {
    let n = cfg.cylinders.len();
    let mut angs: Vec<f64> = Vec::new();
    for c in &cfg.cylinders {
        let a = cfg.banks.get(c.bank).map(|k| k.angle_deg).unwrap_or(0.0);
        if !angs.iter().any(|&x| angle_diff(x, a) < 0.5) { angs.push(a); }
    }
    match angs.len() {
        0 | 1 if n == 1 => "Monocylindre".into(),
        0 | 1 => format!("{n} cylindres en ligne (I{n})"),
        2 => {
            let d = angle_diff(angs[0], angs[1]);
            if d > 170.0 {
                let opposed = cfg.cylinders.chunks(2).all(|p| p.len() == 2
                    && angle_diff(p[0].crank_offset_deg, p[1].crank_offset_deg) > 170.0);
                if opposed { format!("Boxer {n} cylindres à plat") } else { format!("V{n} à 180°") }
            } else if d < 30.0 {
                format!("VR{n} à {d:.1}°")
            } else {
                format!("V{n} à {d:.0}°")
            }
        }
        k => format!("W{n} ({k} bancs)"),
    }
}

fn firing(cfg: &EngineConfig) -> Firing {
    let n = cfg.cylinders.len();
    if n == 0 { return Firing { order: vec![], intervals_deg: vec![], even: true, simultaneous: false }; }
    let first = cfg.firing_deg(0);
    let period = 720.0 / cfg.cycles_per_720();
    let mut v: Vec<(f64, usize)> = (0..n).map(|i| {
        let mut d = (cfg.firing_deg(i) - first).rem_euclid(period);
        if d > period - 0.5 { d = 0.0; }
        (d, i)
    }).collect();
    // 2 temps : chaque cylindre allume a chaque tour, donc deux fois dans la fenetre de 720 deg
    if period < 720.0 { v.extend((0..n).map(|k| v[k]).collect::<Vec<_>>().into_iter().map(|(d, i)| (d + 360.0, i))); }
    let n = v.len();
    v.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let intervals: Vec<f64> = (0..n).map(|k| if k + 1 < n { v[k + 1].0 - v[k].0 } else { 720.0 - v[k].0 }).collect();
    let ideal = 720.0 / n as f64;
    Firing {
        order: v.iter().map(|x| x.1 + 1).collect(),
        even: intervals.iter().all(|&d| (d - ideal).abs() < 1.0),
        simultaneous: intervals.iter().any(|&d| d < 1.0),
        intervals_deg: intervals,
    }
}

/// Levee estimee (profil sin2 entre ouverture et fermeture), th dans le cycle 720.
fn lift_at(lift: f64, open: f64, dur: f64, th: f64) -> f64 {
    let d = (th - open).rem_euclid(720.0);
    if d < dur { lift * (PI * d / dur).sin().powi(2) } else { 0.0 }
}

fn curve_max(c: &[[f64; 2]], dflt: f64) -> f64 {
    if c.is_empty() { dflt } else { c.iter().map(|p| p[1]).fold(f64::MIN, f64::max) }
}

fn two_stroke_desc(cfg: &EngineConfig, kin: &Kinematics) -> Option<TwoStrokeDesc> {
    use crate::config::Induction;
    if !cfg.is_two_stroke() { return None; }
    let t = cfg.two_stroke.as_ref()?;
    let (ex, tr) = crate::twostroke::windows(kin, t);
    let up = kin.stroke() - ex.height;
    Some(TwoStrokeDesc {
        exhaust_port_height: ex.height * 1e3, exhaust_port_width: t.exhaust_port_width_mm, exhaust_port_area_mm2: ex.section(ex.height, 1.0) * 1e6,
        transfer_port_height: tr.height * 1e3, transfer_port_width: t.transfer_port_width_mm, transfer_port_area_mm2: tr.section(tr.height, 1.0) * 1e6,
        exhaust_open_deg: 180.0 - 0.5 * t.exhaust_duration_deg, transfer_open_deg: 180.0 - 0.5 * t.transfer_duration_deg,
        trapped_stroke: up * 1e3, trapped_compression_ratio: 1.0 + up * kin.area() / kin.clearance_volume(),
        crankcase_volume_bdc_cc: kin.swept_volume() / (t.crankcase_compression - 1.0) * 1e6,
        induction: match t.induction { Induction::Reed { .. } => "reed", Induction::PistonPort { .. } => "piston_port", Induction::RotaryValve { .. } => "rotary_valve" },
        reed_frequency_hz: if let Induction::Reed { petals, width_mm, length_mm, thickness_mm, max_lift_mm } = t.induction {
            Some(crate::reed::Reed::new(petals, width_mm, length_mm, thickness_mm, max_lift_mm).frequency_hz()) } else { None },
        has_power_valve: !t.power_valve.is_empty(), oil_ratio: t.oil_ratio, trace_unit: "mm2",
    })
}

impl Mechanics {
    pub fn new(cfg: &EngineConfig) -> Mechanics {
        let mut alerts = Vec::new();
        let (b, s) = (cfg.bore_mm.max(1.0), cfg.stroke_mm.max(1.0));
        let l = cfg.rod_length_mm;
        let sb = (s / b).clamp(0.4, 1.8);
        let mp = &cfg.materials;
        let m_pis = material(&mp.piston, "alu_forged", "piston", &mut alerts);
        let m_pin = material(&mp.pin, "steel_forged_light", "pin", &mut alerts);
        let m_rod = material(&mp.rod, "steel_forged_light", "rod", &mut alerts);
        let m_crk = material(&mp.crankshaft, "steel_forged_heavy", "crankshaft", &mut alerts);
        let m_vin = material(&mp.intake_valve, "steel_forged_light", "intake_valve", &mut alerts);
        let m_vex = material(&mp.exhaust_valve, "steel_forged_light", "exhaust_valve", &mut alerts);
        let two = cfg.is_two_stroke();
        let diesel = cfg.ignition_kind == crate::config::IgnitionKind::Compression;
        let dk: f64 = if diesel { 1.3 } else { 1.0 }; // pressions diesel : pieces renforcees

        // ---- cotes
        let pin_od = (0.21 + 0.04 * sb.min(1.0)) * b * dk.sqrt() * if diesel { 1.15 } else { 1.0 };
        let pin_len = 0.64 * b;
        // fraction de section pleine de l'axe
        let pin_fill = (0.55 * m_pin.section_factor * dk).clamp(0.35, 0.85);
        let pin_id = pin_od * (1.0 - pin_fill).sqrt();

        // 2 temps : vilebrequin assemble sur roulements, maneton plus petit
        let dcp = b * (0.36 + 0.17 * sb).clamp(0.44, 0.62) * dk.sqrt() * if two { 0.77 } else { 1.0 };
        let dmj = 1.18 * dcp;
        let big_w = 0.25 * b;
        let small_w = 0.28 * b;
        let big_od = 1.38 * dcp;
        let small_od = 1.40 * pin_od;
        let beam_area_full = 0.028 * b * b * m_rod.section_factor * dk; // mm2
        // profil en I : A = 2*largeur*t + (hauteur-2t)*t, largeur = 0.65 hauteur
        let bt = (beam_area_full / 9.3).sqrt();
        let beam_h = (5.65 * bt).min(1.2 * big_od);
        let beam_w = (beam_area_full - (beam_h - 2.0 * bt) * bt) / (2.0 * bt);

        // usage sportif (haut regime, super-carre, gros alesage) : pieces tres allegees, type moto
        let ramp = |x: f64| x.clamp(0.0, 1.0);
        let sport = if diesel { 0.0 } else {
            ramp((cfg.operating.limiter_rpm - 7000.0) / 3000.0) * ramp((b / s - 1.0) / 0.4) * ramp((b - 76.0) / 32.0)
        };
        let (k_pis, k_rod) = (1.0 - 0.24 * sport, 1.0 - 0.36 * sport);
        // 2 temps : axe bas (segments au-dessus des lumieres), jupe qui couvre l'echappement jusqu'au PMH
        let comp_h = if two { 0.50 * b } else { b * (0.27 + 0.07 * sb) * dk };
        let skirt = if two { 2.0 * (1.06 * s - comp_h).max(0.15 * b) } else { b * (0.20 + 0.25 * sb).clamp(0.30, 0.60) };
        let crown_t = 0.07 * b * dk;
        // la jupe est raccourcie pour degager le vilebrequin au PMB, sans descendre sous 0,13 B
        let crank_r = Kinematics::from_dims(b, s, l, 0.0, cfg.compression_ratio).crank_radius() * 1e3;
        let room = l - 2.0 * crank_r - 0.5 * dcp - 5.0;
        let skirt_below = (0.5 * skirt).min(room.max(0.13 * b));
        let skirt = 2.0 * skirt_below;
        let pis_h = comp_h + skirt_below;

        let pis_sf = m_pis.section_factor / 2.0;
        let pis_nom = 2700.0 * 0.168 * (b * 1e-3).powi(3); // kg, alu forge
        let pis_shape = 0.6 + 0.4 * (pis_h / (b * (0.27 + 0.07 * sb + 0.5 * (0.20 + 0.25 * sb).clamp(0.30, 0.60))));
        let mass = |p: &Part, computed: f64| p.mass_g.filter(|m| *m > 0.0).map(|m| m * 1e-3).unwrap_or(computed);
        let piston_kg = mass(&mp.piston, k_pis * pis_nom * pis_shape * pis_sf * (m_pis.density / 2700.0));

        let cyl_vol = |od: f64, id: f64, len: f64| PI / 4.0 * (od * od - id * id).max(0.0) * len * 1e-9; // m3
        let pin_kg = mass(&mp.pin, cyl_vol(pin_od, pin_id, pin_len) * m_pin.density);

        let ends_k = (0.5 + 0.5 * m_rod.section_factor) * dk.sqrt();
        let beam_len = (l - 0.5 * (big_od + small_od)).max(0.2 * l);
        let rod_big = k_rod * cyl_vol(big_od, dcp, big_w) * ends_k * m_rod.density * 1.12; // vis comprises
        let rod_small = k_rod * cyl_vol(small_od, pin_od, small_w) * ends_k * m_rod.density;
        let rod_beam = k_rod * beam_area_full * beam_len * 1e-9 * m_rod.density;
        // section resistante effective (sert au facteur de securite)
        let beam_area = beam_area_full * k_rod.sqrt();
        let rod_calc = rod_big + rod_small + rod_beam;
        let rod_kg = mass(&mp.rod, rod_calc);
        let rec_frac = (rod_small + 0.5 * rod_beam) / rod_calc;
        let rod_rec = rod_kg * rec_frac;
        let rod_rot = rod_kg - rod_rec;
        let m_rec = piston_kg + pin_kg + rod_rec;

        // ---- soupapes
        let valve = |count: u32, d: f64, lift: f64, m: &Material, p: &Part| {
            let stem = (0.17 * d).max(3.5);
            let len = 55.0 + 0.55 * b;
            let th = 0.095 * d;
            let vol = (PI / 4.0 * d * d * th + PI / 4.0 * stem * stem * len * m.section_factor.min(1.3)) * 1e-9;
            (ValveDim { count, head_d: d, stem_d: stem, length: len, head_thickness: th, lift },
             mass(p, vol * m.density))
        };
        let vt = &cfg.valvetrain;
        let (dim_vin, vin_kg) = valve(vt.intake.count, vt.intake.diameter_mm, vt.intake.lift_mm, m_vin, &mp.intake_valve);
        let (dim_vex, vex_kg) = valve(vt.exhaust.count, vt.exhaust.diameter_mm, vt.exhaust.lift_mm, m_vex, &mp.exhaust_valve);

        // ---- disposition et vilebrequin
        let (lay, throws, mains, pitch) = layout(cfg, big_w);
        let kins: Vec<Cyl> = (0..cfg.cylinders.len())
            .map(|i| Cyl { kin: Kinematics::new(cfg, i), firing: cfg.firing_deg(i) }).collect();
        let r = kins.first().map(|c| c.kin.crank_radius() * 1e3).unwrap_or(s / 2.0);
        let per_throw = cfg.cylinders.len() as f64 / throws.max(1) as f64;
        let pin_w = big_w * per_throw.max(1.0) + 1.0;
        let mj_w = 0.26 * b;
        let crk_sf = (m_crk.section_factor * dk).sqrt();
        let web_t = 0.17 * b * crk_sf;
        let web_w = 1.35 * dcp;
        let web_h = r + 0.5 * (dcp + dmj);
        let rho = m_crk.density;
        let v_main = cyl_vol(dmj, 0.0, mj_w);
        let v_pin = cyl_vol(dcp, 0.0, pin_w);
        let v_web = web_t * web_w * web_h * 1e-9 * 0.85;
        let kg_main = v_main * rho * mains as f64;
        let kg_pins = v_pin * rho * throws as f64;
        let kg_webs = v_web * rho * 2.0 * throws as f64;
        // contrepoids : masses tournantes + 50 % de l'alternatif, par coude
        let cw_r = (r + 0.62 * dmj).min((l - r - skirt_below - 2.0).max(0.5 * dmj + 5.0));
        let cw_cg = 0.6 * cw_r;
        let unbalance = v_pin * rho * r + 2.0 * v_web * rho * 0.35 * r
            + per_throw * (rod_rot + 0.5 * m_rec) * r; // kg.mm
        let kg_cw = unbalance / cw_cg.max(1.0) * throws as f64;
        let crk_calc = kg_main + kg_pins + kg_webs + kg_cw;
        let crk_kg = mass(&mp.crankshaft, crk_calc);
        let cw_t = (kg_cw / (throws.max(1) as f64 * 2.0) / rho / (0.5 * PI * 0.8 * (cw_r * 1e-3).powi(2)) * 1e3)
            .min(0.4 * b);
        let mm2 = 1e-6;
        let j_crank = (kg_main * dmj * dmj / 8.0
            + kg_pins * (dcp * dcp / 8.0 + r * r)
            + kg_webs * (web_h * web_h / 12.0 + (0.4 * r) * (0.4 * r) + web_w * web_w / 12.0)
            + kg_cw * (0.66 * cw_r) * (0.66 * cw_r)) * mm2 * crk_kg / crk_calc;
        let ncyl = cfg.cylinders.len() as f64;
        let j_rods = ncyl * rod_rot * r * r * mm2;
        let fly_r = 0.5e-3 * mp.flywheel_diameter_mm.max(0.0);
        let j_fly = 0.6 * mp.flywheel_mass_kg.max(0.0) * fly_r * fly_r;
        let fly_t = if fly_r > 0.0 { mp.flywheel_mass_kg / (7200.0 * PI * fly_r * fly_r) * 1e3 } else { 0.0 };
        let j_const = j_crank + j_rods + j_fly + cfg.operating.extra_inertia.max(0.0);
        let mut j_rec = 0.0;
        for k in 0..72 {
            let th = k as f64 * 5.0;
            for c in &kins { let d = c.kin.state(th - c.firing + 360.0).dx; j_rec += m_rec * d * d; }
        }
        j_rec /= 72.0;

        // ---- equilibrage au regime de reference
        let rpm_bal = cfg.operating.redline_rpm;
        let om = rpm_bal * PI / 30.0;
        // harmonique k : [force+, force-, couple+, couple-] en complexes (re, im)
        let mut h = [[[0.0f64; 2]; 4]; 2];
        const NS: usize = 72;
        for q in 0..NS {
            let th = q as f64 * 360.0 / NS as f64;
            let (mut fx, mut fy, mut mx, mut my) = (0.0, 0.0, 0.0, 0.0);
            for (i, c) in kins.iter().enumerate() {
                let a = cfg.banks.get(cfg.cylinders[i].bank).map(|k| k.angle_deg).unwrap_or(0.0).to_radians();
                let f = m_rec * c.kin.state(th - c.firing + 360.0).ddx * om * om;
                let z = lay[i].1 * 1e-3;
                fx += f * a.sin(); fy += f * a.cos();
                mx += z * f * a.sin(); my += z * f * a.cos();
            }
            for (k, hk) in h.iter_mut().enumerate() {
                let (sn, cs) = ((k + 1) as f64 * th.to_radians()).sin_cos();
                for (j, (re, im)) in [(fy, fx), (my, mx)].into_iter().enumerate() {
                    hk[2 * j][0] += (re * cs + im * sn) / NS as f64;
                    hk[2 * j][1] += (im * cs - re * sn) / NS as f64;
                    hk[2 * j + 1][0] += (re * cs - im * sn) / NS as f64;
                    hk[2 * j + 1][1] += (im * cs + re * sn) / NS as f64;
                }
            }
        }
        let md = |c: [f64; 2]| { let v = (c[0] * c[0] + c[1] * c[1]).sqrt(); if v < 1e-3 { 0.0 } else { v } };
        let balance = Balance {
            rpm: rpm_bal,
            primary_force_n: md(h[0][0]) + md(h[0][1]),
            primary_force_residual_n: md(h[0][1]),
            primary_couple_nm: md(h[0][2]) + md(h[0][3]),
            primary_couple_residual_nm: md(h[0][3]),
            secondary_force_n: md(h[1][0]) + md(h[1][1]),
            secondary_couple_nm: md(h[1][2]) + md(h[1][3]),
        };

        // ---- limites
        let lim_rpm = cfg.operating.limiter_rpm;
        let om_l = lim_rpm * PI / 30.0;
        let sp = |rpm: f64| 2.0 * s * 1e-3 * rpm / 60.0;
        let kin0 = Kinematics::from_dims(b, s, l, 0.0, cfg.compression_ratio);
        let acc = kin0.state(0.0).ddx.abs() * om_l * om_l;
        let tension = m_rec * acc;
        let pmax = if diesel { 160e5 } else { 7.5e5 * cfg.compression_ratio.clamp(7.0, 15.0) };
        let area = kin0.area();
        let compression = pmax * area;
        let a_beam = beam_area * 1e-6;
        const KT: f64 = 2.2;
        let t_allow = m_rod.fatigue_hot_pa * a_beam / KT;
        let sf_t = t_allow / tension.max(1.0);
        let sf_c = m_rod.yield_pa * a_beam / (1.3 * compression);
        let rod_rpm = lim_rpm * sf_t.max(0.0).sqrt();
        let pis_rpm = m_pis.piston_speed_max * 60.0 / (2.0 * s * 1e-3);
        let crk_vmax = match m_crk.id { "iron_cast" => 22.0, "steel_cast" => 23.0, "steel_forged_light" => 30.0, _ => 28.0 };
        let crk_rpm = crk_vmax * 60.0 / (2.0 * s * 1e-3);
        // Affolement. Le ressort est choisi pour le moteur : il suit la came jusqu'a 1,2 x le rupteur
        // avec une soupape acier nominale, sans depasser l'effort realisable (~1500 N pour 33 mm).
        // La masse reelle (titane, mass_g) deplace la limite ; poussoir/coupelle/ressort = 0,45 nominale.
        let float = |v: &crate::config::ValveSet, dim: &ValveDim, kg: f64| {
            let dur = (v.open_deg + v.close_deg + 180.0).clamp(120.0, 400.0).to_radians();
            let lift = v.lift_mm * 1e-3 * curve_max(&v.lift_curve, 1.0);
            let acc_rad = (2.0 * lift * (PI / dur).powi(2)).max(1e-9);
            let st = materials::get("steel_forged_light").expect("materiau");
            let nominal = (PI / 4.0 * dim.head_d.powi(2) * dim.head_thickness
                + PI / 4.0 * dim.stem_d.powi(2) * dim.length) * 1e-9 * st.density;
            let om_design = 1.2 * om_l;
            let spring = (1.45 * nominal * acc_rad * om_design * om_design).min(1500.0 * v.diameter_mm / 33.0);
            (spring / ((kg + 0.45 * nominal) * acc_rad)).sqrt() * 30.0 / PI
        };
        let float_rpm = if two { 1e5 } else { float(&vt.intake, &dim_vin, vin_kg).min(float(&vt.exhaust, &dim_vex, vex_kg)) };
        let (mech_rpm, limiting) = [(rod_rpm, "bielle"), (pis_rpm, "piston"), (crk_rpm, "vilebrequin"),
            (float_rpm, "soupapes")].into_iter()
            .fold((f64::MAX, "bielle"), |a, x| if x.0 < a.0 { x } else { a });

        // ---- collision soupape / piston autour du croisement
        // jeu au PMH : garde + empreintes dans le piston (0.065 D)
        let gap = 0.9 + 0.065 * b;
        let mut margin = f64::MAX;
        for (v, adv, is_in) in [(&vt.intake, curve_max(&vt.intake.phaser, 0.0), true),
                                (&vt.exhaust, vt.exhaust.phaser.iter().map(|p| p[1]).fold(0.0, f64::min), false)] {
            // admission : avance maxi ; echappement : retard maxi
            let dur = v.open_deg + v.close_deg + 180.0;
            let open = if is_in { -v.open_deg - adv } else { 540.0 - v.open_deg - adv };
            let lift = v.lift_mm * curve_max(&v.lift_curve, 1.0);
            for k in -60..=60 {
                let th = k as f64;
                let m = kin0.piston_x(th) * 1e3 + gap - lift_at(lift, open, dur, th) * 0.94;
                margin = margin.min(m);
            }
        }

        // ---- alertes
        if l - r - skirt_below <= 0.5 * dmj {
            alerts.push(alert("error", "rod_impossible",
                format!("Bielle de {l:.0} mm trop courte pour une course de {s:.0} mm : montage impossible.")));
        } else if room < 0.13 * b {
            alerts.push(alert("warn", "skirt_contact",
                "La jupe de piston risque de toucher le vilebrequin au point mort bas.".into()));
        }
        if l / s < 1.45 {
            alerts.push(alert("warn", "rod_short", format!(
                "Bielle courte (rapport bielle/course {:.2}) : efforts latéraux et accélérations élevés.", l / s)));
        }
        let va = if two { 0.0 } else { vt.intake.count as f64 * vt.intake.diameter_mm.powi(2)
            + vt.exhaust.count as f64 * vt.exhaust.diameter_mm.powi(2) };
        let too_wide = |c: u32, d: f64| d > b * match c { 1 => 0.58, 2 => 0.45, _ => 0.36 };
        if !two && (va > 0.62 * b * b || too_wide(vt.intake.count, vt.intake.diameter_mm)
            || too_wide(vt.exhaust.count, vt.exhaust.diameter_mm)) {
            alerts.push(alert("warn", "valves_too_big",
                format!("Soupapes trop grandes pour un alésage de {b:.0} mm : elles ne logent pas dans la chambre.")));
        }
        if two {
            // pas de soupape
        } else if margin < 0.0 {
            alerts.push(alert("error", "valve_piston", format!(
                "Collision soupape-piston estimée au croisement (interférence {:.1} mm).", -margin)));
        } else if margin < 1.0 {
            alerts.push(alert("warn", "valve_piston",
                format!("Marge soupape-piston faible au croisement ({margin:.1} mm).")));
        }
        if sp(lim_rpm) > m_pis.piston_speed_max {
            alerts.push(alert("warn", "piston_speed", format!(
                "Vitesse moyenne de piston excessive au rupteur : {:.1} m/s (maximum {:.0} m/s).",
                sp(lim_rpm), m_pis.piston_speed_max)));
        }
        if mech_rpm < lim_rpm {
            alerts.push(alert("warn", "over_rev", format!(
                "Le rupteur ({lim_rpm:.0} tr/min) dépasse le régime mécanique estimé ({mech_rpm:.0} tr/min, limite : {limiting}).")));
        }
        if sf_c < 1.0 {
            alerts.push(alert("error", "rod_compression",
                "La bielle ne tient pas la pression de combustion estimée.".into()));
        }
        let fire = firing(cfg);
        if fire.simultaneous {
            alerts.push(alert("warn", "simultaneous_firing",
                "Allumages simultanés : plusieurs cylindres allument au même angle vilebrequin.".into()));
        }
        if cfg.cylinders.iter().any(|c| c.bank >= cfg.banks.len()) || cfg.cylinders.is_empty() {
            alerts.push(alert("error", "config", "Configuration des cylindres ou des bancs invalide.".into()));
        }

        // ---- frottements (Patton-Nitschke-Heywood), pression en kPa, longueurs en mm
        let (nc, nbm) = (ncyl.max(1.0), mains as f64);
        let bbs = b * b * s * nc;
        let banks_used = if architecture(cfg).starts_with("VR") { 1 } else { cfg.banks.len().max(1) };
        let cams = 2.0 * banks_used as f64;
        let cam_brg = cams * (nc / banks_used as f64 + 1.0);
        let nv = (vt.intake.count + vt.exhaust.count) as f64 * nc;
        let lb_main = 0.8 * mj_w;
        let lv = 0.5 * (vt.intake.lift_mm + vt.exhaust.lift_mm);
        let fr = Friction {
            seal: 1.22e5 * dmj / bbs,
            bearing_n: 3.03e-4 * (dmj.powi(3) * lb_main * nbm + dcp.powi(3) * 0.8 * big_w * nc) / bbs,
            turb_n2: 1.35e-10 * dmj * dmj * nbm / nc,
            skirt_sp: 294.0 / b,
            ring: 4.06e4 / (b * b),
            cam_const: 4.12,
            cam_n: 244.0 * cam_brg / bbs * 0.5,
            follower: 0.0151 * nv / (s * nc),
            v_hydro_sqrt: 0.5 * lv.powf(1.5) * nv / (b * s * nc),
            v_mixed: 10.7 * lv * nv / (s * nc) * 0.5,
            inertial_w2: 0.009 * m_rec * r * 1e-3 / area * 1e-3,
            cr: cfg.compression_ratio,
            stroke: s * 1e-3,
            vd_total: area * s * 1e-3 * ncyl,
            oil: if two { cfg.two_stroke.as_ref().map_or(0.02, |t| t.oil_ratio) } else { -1.0 },
            cycle_rad: cfg.cycle_rad(),
        };

        let pm = |part: &'static str, p: &Part, m: &Material, kg: f64, count: u32| PartMass {
            part, label: part_label(part), material: m.id.into(), material_label: m.label,
            mass_g: kg * 1e3, count, imposed: p.mass_g.is_some_and(|x| x > 0.0),
        };
        let nu = cfg.cylinders.len() as u32;
        let mut masses = vec![
            pm("piston", &mp.piston, m_pis, piston_kg, nu),
            pm("pin", &mp.pin, m_pin, pin_kg, nu),
            pm("rod", &mp.rod, m_rod, rod_kg, nu),
            pm("crankshaft", &mp.crankshaft, m_crk, crk_kg, 1),
            pm("intake_valve", &mp.intake_valve, m_vin, vin_kg, vt.intake.count * nu),
            pm("exhaust_valve", &mp.exhaust_valve, m_vex, vex_kg, vt.exhaust.count * nu),
        ];
        if two { masses.retain(|m| !m.part.ends_with("valve")); }
        masses.push(PartMass { part: "flywheel", label: part_label("flywheel"), material: "steel_cast".into(),
            material_label: "Acier", mass_g: mp.flywheel_mass_kg * 1e3, count: 1, imposed: true });

        let zmin = lay.iter().map(|o| o.1).fold(0.0, f64::min);
        let zmax = lay.iter().map(|o| o.1).fold(0.0, f64::max);
        let dims = Dimensions {
            bore: b, stroke: s, crank_radius: r,
            piston: PistonDim { diameter: b - 0.05, height: pis_h, compression_height: comp_h,
                skirt_length: skirt, crown_thickness: crown_t, pin_below_crown: comp_h },
            pin: PinDim { outer_d: pin_od, inner_d: pin_id, length: pin_len },
            rod: RodDim { length: l, big_bore_d: dcp, big_outer_d: big_od, big_width: big_w,
                small_bore_d: pin_od, small_outer_d: small_od, small_width: small_w,
                beam_height: beam_h, beam_width: beam_w, web_thickness: bt, beam_area_mm2: beam_area },
            crankshaft: CrankDim { main_journal_d: dmj, main_journal_width: mj_w, main_count: mains,
                crankpin_d: dcp, crankpin_width: pin_w, throw_count: throws,
                web_thickness: web_t, web_width: web_w,
                counterweight_radius: cw_r, counterweight_thickness: cw_t, counterweight_arc_deg: 144.0 },
            flywheel: FlywheelDim { diameter: mp.flywheel_diameter_mm, thickness: fly_t },
            intake_valve: dim_vin,
            exhaust_valve: dim_vex,
            cylinder_pitch: pitch,
            engine_length: zmax - zmin + b + 2.0 * mj_w,
            liner_length: s + skirt + 10.0,
            deck_height: r + l + comp_h,
        };
        let cyl_desc = cfg.cylinders.iter().enumerate().map(|(i, c)| CylinderDesc {
            index: i,
            bank: c.bank,
            bank_angle_deg: cfg.banks.get(c.bank).map(|k| k.angle_deg).unwrap_or(0.0),
            axis_offset_mm: kins[i].kin.offset() * 1e3,
            pin_angle_deg: c.crank_offset_deg.rem_euclid(360.0),
            throw_index: lay[i].0,
            pin_split_deg: {
                let (sn, cs) = (0..lay.len()).filter(|&k| lay[k].0 == lay[i].0)
                    .map(|k| cfg.cylinders[k].crank_offset_deg.to_radians().sin_cos())
                    .fold((0.0, 0.0), |a, v| (a.0 + v.0, a.1 + v.1));
                (c.crank_offset_deg - f64::atan2(sn, cs).to_degrees() + 180.0).rem_euclid(360.0) - 180.0
            },
            z_mm: lay[i].1,
            firing_deg: kins[i].firing,
            tdc_shift_deg: kins[i].kin.tdc_shift_deg(),
        }).collect();

        let desc = Description {
            architecture: if two { format!("{} 2 temps", architecture(cfg)) } else { architecture(cfg) },
            cylinder_count: cfg.cylinders.len(),
            unit_displacement_cc: area * s * 1e-3 * 1e6,
            displacement_cc: area * s * 1e-3 * 1e6 * ncyl,
            bore_stroke_ratio: b / s,
            rod_stroke_ratio: l / s,
            compression_ratio: cfg.compression_ratio,
            clearance_volume_cc: kin0.clearance_volume() * 1e6,
            dims,
            cylinders: cyl_desc,
            masses,
            reciprocating_mass_g: m_rec * 1e3,
            rotating_mass_g: rod_rot * 1e3,
            inertia: Inertia { crankshaft: j_crank, rods_rotating: j_rods, flywheel: j_fly,
                extra: cfg.operating.extra_inertia, reciprocating_mean: j_rec, total: j_const + j_rec },
            firing: fire,
            balance,
            limits: Limits {
                mean_piston_speed_redline: sp(cfg.operating.redline_rpm),
                mean_piston_speed_limiter: sp(lim_rpm),
                max_piston_accel_g_limiter: acc / 9.80665,
                rod_tension_n: tension,
                rod_compression_n: compression,
                rod_safety: sf_t.min(sf_c),
                rod_rpm_max: rod_rpm,
                piston_rpm_max: pis_rpm,
                crankshaft_rpm_max: crk_rpm,
                valve_float_rpm: float_rpm,
                mechanical_rpm_max: mech_rpm,
                limiting_part: limiting,
                valve_piston_margin_mm: margin,
            },
            alerts,
            two_stroke: two_stroke_desc(cfg, &kin0),
        };

        Mechanics {
            cyl: kins,
            m_rec,
            j_const,
            j_mean: j_const + j_rec,
            ambient: cfg.operating.ambient_pa,
            friction_scale: cfg.operating.friction_scale,
            fr,
            desc,
        }
    }

    pub fn description(&self) -> &Description { &self.desc }
    pub fn cylinder_count(&self) -> usize { self.cyl.len() }
    pub fn kinematics(&self, i: usize) -> &Kinematics { &self.cyl[i].kin }

    /// theta moteur (deg) -> theta_local du cylindre i, dans [0, 720[.
    #[inline]
    pub fn theta_local(&self, i: usize, theta: f64) -> f64 { (theta - self.cyl[i].firing + 360.0).rem_euclid(720.0) }

    /// Inertie moyenne totale (kg.m2) : vilebrequin, volant, bielles, extra + alternatif moyen.
    pub fn inertia(&self) -> f64 { self.j_mean }

    /// Inertie instantanee J(theta). Equation exacte :
    /// J(theta) domega/dt = torque_gas + torque_inertia - frottement - charge.
    #[inline]
    pub fn inertia_at(&self, theta: f64) -> f64 {
        let mut j = self.j_const;
        for c in &self.cyl {
            let d = c.kin.state(theta - c.firing + 360.0).dx;
            j += self.m_rec * d * d;
        }
        j
    }

    /// Couple des gaz d'un cylindre (N.m) ; p absolue (Pa), carter a la pression ambiante.
    #[inline]
    pub fn torque_gas_cyl(&self, i: usize, theta_local: f64, p: f64) -> f64 {
        let k = &self.cyl[i].kin;
        (p - self.ambient) * k.area() * k.state(theta_local).dx
    }

    /// Couple instantane des gaz ; `p_cyl[i]` = pression absolue du cylindre i (Pa).
    #[inline]
    pub fn torque_gas(&self, theta: f64, p_cyl: &[f64]) -> f64 {
        self.cyl.iter().zip(p_cyl).map(|(c, &p)| {
            (p - self.ambient) * c.kin.area() * c.kin.state(theta - c.firing + 360.0).dx
        }).sum()
    }

    /// Couple d'inertie des masses alternatives (terme en omega^2), N.m. Moyenne nulle.
    #[inline]
    pub fn torque_inertia(&self, theta: f64, omega: f64) -> f64 {
        let mut t = 0.0;
        for c in &self.cyl {
            let st = c.kin.state(theta - c.firing + 360.0);
            t -= self.m_rec * st.dx * st.ddx;
        }
        t * omega * omega
    }

    /// FMEP (Pa), hors pompage. `p_cyl_mean` : pression cylindre moyenne sur le cycle (Pa abs.),
    /// `load` 0..1 (pression collecteur approchee).
    pub fn fmep(&self, rpm: f64, p_cyl_mean: f64, load: f64) -> f64 {
        let f = &self.fr;
        if f.oil >= 0.0 { return self.fmep_two(rpm, p_cyl_mean); }
        let n = rpm.abs().max(200.0);
        let sp = 2.0 * f.stroke * n / 60.0;
        let om = n * PI / 30.0;
        let pi_pa = 0.3 + 0.7 * load.clamp(0.0, 1.5);
        let crank = f.seal + f.bearing_n * n + f.turb_n2 * n * n;
        let gas = 6.89 * pi_pa * (0.088 * f.cr + 0.182 * f.cr.powf((1.33 - 2.38e-2 * sp).max(0.0)));
        let sp_skirt = sp.min(15.0 + 0.5 * (sp - 15.0).max(0.0)); // PNH surestime au-dela de 15 m/s
        let recip = f.skirt_sp * sp_skirt + f.ring * (1.0 + 500.0 / n) + gas;
        let vtrain = f.cam_const + f.cam_n * n + f.follower * n + f.v_hydro_sqrt * n.sqrt()
            + f.v_mixed * (1.0 + 1000.0 / n);
        // accessoires : correlation etablie sur des moteurs automobiles (course ~86 mm, < 6500 tr/min). Les pompes
        // d'un moteur rapide sont demultipliees : le regime equivalent suit la vitesse de piston.
        let na = n * f.stroke / AUX_STROKE;
        let aux = 6.23 + 5.22e-3 * na - 1.79e-7 * na * na;
        let extra = f.inertial_w2 * om * om + 0.03 * (p_cyl_mean - self.ambient).max(0.0) * 1e-3;
        let mut kpa = PNH_SCALE * (crank + recip + vtrain + aux.max(0.0)) + extra;
        // au-dela de 2 bar, PNH (etabli sur moteurs automobiles) surestime les moteurs rapides
        if kpa > 200.0 { kpa = 200.0 + 0.65 * (kpa - 200.0); }
        kpa * 1e3 * self.friction_scale
    }

    /// 2 temps : roulements, un ou deux segments, ni distribution ni pompe a huile sous pression. Ordre de grandeur
    /// de Blair pour les moteurs de moto sur roulements : PMF (Pa) ~ 150 x course (m) x regime (tr/min), soit
    /// 0,8 bar a 10 000 tr/min pour 54,5 mm ; plus joints, pompe a eau et poussee des gaz. PME rapportee a un tour.
    fn fmep_two(&self, rpm: f64, p_cyl_mean: f64) -> f64 {
        let f = &self.fr;
        let n = rpm.abs().max(200.0);
        // huile : +/-5 % entre 1 et 5 %
        let oil = (0.02 / f.oil.clamp(0.005, 0.10)).powf(0.06);
        let drag = 0.12e5 * (1.0 + 300.0 / n) + 150.0 * f.stroke * n + 0.02 * (p_cyl_mean - self.ambient).max(0.0);
        drag * oil * self.friction_scale
    }

    /// Couple de frottement (N.m, >= 0 : a retrancher dans le sens de rotation).
    pub fn friction_torque(&self, rpm: f64, p_cyl_mean: f64, load: f64) -> f64 {
        self.fmep(rpm, p_cyl_mean, load) * self.fr.vd_total / self.fr.cycle_rad
    }
}
