//! Materiaux des pieces mobiles : proprietes mecaniques et facteur de section.
//!
//! `section_factor` : section resistante necessaire relativement a l'acier forge leger (= 1).
//! Un materiau plus faible impose une piece plus epaisse ; « forge leger » = section optimisee,
//! « forge lourd » = section genereuse (acier moins pousse).
use serde::Serialize;

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Material {
    pub id: &'static str,
    pub label: &'static str,
    /// kg/m3
    pub density: f64,
    /// Module d'Young (Pa)
    pub young_pa: f64,
    /// Limite elastique (Pa)
    pub yield_pa: f64,
    /// Limite de fatigue a chaud (Pa)
    pub fatigue_hot_pa: f64,
    pub section_factor: f64,
    /// Vitesse moyenne de piston admissible si le piston est en ce materiau (m/s).
    pub piston_speed_max: f64,
    /// Pieces compatibles : piston, pin, rod, crankshaft, intake_valve, exhaust_valve.
    pub parts: &'static [&'static str],
}

macro_rules! mat {
    ($id:expr, $label:expr, $rho:expr, $e:expr, $y:expr, $f:expr, $sf:expr, $v:expr, $parts:expr) => {
        Material { id: $id, label: $label, density: $rho, young_pa: $e * 1e9, yield_pa: $y * 1e6,
                   fatigue_hot_pa: $f * 1e6, section_factor: $sf, piston_speed_max: $v, parts: &$parts }
    };
}

pub const MATERIALS: [Material; 7] = [
    mat!("alu_cast", "Aluminium moulé", 2680.0, 75.0, 220.0, 55.0, 2.4, 20.0, ["piston"]),
    mat!("alu_forged", "Aluminium forgé", 2700.0, 79.0, 350.0, 95.0, 2.0, 26.0, ["piston", "rod"]),
    mat!("iron_cast", "Fonte moulée (GS)", 7100.0, 170.0, 420.0, 180.0, 1.45, 14.0,
         ["piston", "rod", "crankshaft"]),
    mat!("steel_cast", "Acier moulé", 7800.0, 200.0, 450.0, 200.0, 1.35, 17.0,
         ["rod", "crankshaft", "intake_valve", "exhaust_valve"]),
    mat!("steel_forged_light", "Acier forgé léger", 7850.0, 210.0, 900.0, 420.0, 1.0, 24.0,
         ["piston", "pin", "rod", "crankshaft", "intake_valve", "exhaust_valve"]),
    mat!("steel_forged_heavy", "Acier forgé lourd", 7850.0, 210.0, 750.0, 350.0, 1.25, 20.0,
         ["piston", "pin", "rod", "crankshaft", "intake_valve", "exhaust_valve"]),
    mat!("titanium", "Titane (Ti-6Al-4V)", 4430.0, 114.0, 880.0, 400.0, 1.05, 24.0,
         ["pin", "rod", "intake_valve", "exhaust_valve"]),
];

pub fn get(id: &str) -> Option<&'static Material> {
    MATERIALS.iter().find(|m| m.id == id)
}

/// Liste JSON : [{id,label,density,young_pa,yield_pa,fatigue_hot_pa,section_factor,piston_speed_max,parts}]
pub fn materials_json() -> String {
    serde_json::to_string(&MATERIALS[..]).unwrap_or_else(|_| "[]".into())
}
