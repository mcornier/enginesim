//! Presets : moteurs reels (voir docs/PRESETS.md).
//! Les JSON de `presets/` sont embarques ; `validate` verifie la coherence d'une configuration.
//!
//! Convention : l'ordre des cylindres d'une configuration est leur ordre le long du vilebrequin.
use crate::config::{CycleKind, EngineConfig, ExNodeKind, ExSource, FuelSystem, IgnitionKind, IntakeLayout, Map2, Segment};
use std::collections::{HashMap, HashSet};

pub const GROUP_INLINE: &str = "En ligne";
pub const GROUP_V: &str = "V";
pub const GROUP_VR: &str = "VR";
pub const GROUP_BOXER: &str = "Boxer";

macro_rules! presets {
    ($($group:ident : $id:literal),* $(,)?) => {
        const RAW: &[(&str, &str, &str)] =
            &[$(($group, $id, include_str!(concat!("../../../presets/", $id, ".json")))),*];
    };
}

presets! {
    GROUP_INLINE: "i1", GROUP_INLINE: "i2-360", GROUP_INLINE: "i2-180", GROUP_INLINE: "i2-270",
    GROUP_INLINE: "i3", GROUP_INLINE: "i4", GROUP_INLINE: "i4-cp", GROUP_INLINE: "i5", GROUP_INLINE: "i6",
    GROUP_INLINE: "i6-n52", GROUP_INLINE: "i2-f800", GROUP_INLINE: "i2-hornet750", GROUP_INLINE: "i3-tplane",
    GROUP_INLINE: "i4-cbf1000", GROUP_INLINE: "i4-cb650r", GROUP_INLINE: "i4-xj600", GROUP_INLINE: "i2-cbf500",
    GROUP_INLINE: "i2-cb500f",
    GROUP_INLINE: "i4-k9k",
    GROUP_V: "v2-90", GROUP_V: "v2-75", GROUP_V: "v4-90-360", GROUP_V: "v4-90-180",
    GROUP_V: "v6-90", GROUP_V: "v6-60", GROUP_V: "v8-90-cp", GROUP_V: "v8-90-fp",
    GROUP_V: "v10-90", GROUP_V: "v12-60", GROUP_V: "v12-90", GROUP_V: "v12-180", GROUP_V: "v16-90",
    GROUP_VR: "vr6-15",
    GROUP_BOXER: "boxer-2", GROUP_BOXER: "boxer-4", GROUP_BOXER: "boxer-6",
}

fn parse(id: &str, json: &str) -> EngineConfig {
    // Les JSON sont embarques a la compilation et couverts par les tests.
    serde_json::from_str(json).unwrap_or_else(|e| panic!("preset {id} invalide : {e}"))
}

/// Tous les presets avec leur groupe, dans l'ordre d'affichage.
pub fn all() -> Vec<(&'static str, EngineConfig)> {
    RAW.iter().map(|&(g, id, json)| (g, parse(id, json))).collect()
}

/// Preset par identifiant.
pub fn by_id(id: &str) -> Option<EngineConfig> {
    RAW.iter().find(|r| r.1 == id).map(|&(_, id, json)| parse(id, json))
}

fn check_segments(what: &str, segs: &[Segment], err: &mut Vec<String>) {
    if segs.is_empty() {
        err.push(format!("{what} : aucun segment"));
    }
    if segs.iter().any(|s| !(s.length_mm > 0.0 && s.d_in_mm > 0.0 && s.d_out_mm > 0.0)) {
        err.push(format!("{what} : longueurs et diametres doivent etre > 0"));
    }
}

fn check_map(what: &str, m: &Map2, err: &mut Vec<String>) {
    let increasing = |a: &[f64]| !a.is_empty() && a.windows(2).all(|w| w[1] > w[0]);
    if !increasing(&m.rpm) || !increasing(&m.load) {
        err.push(format!("{what} : axes vides ou non croissants"));
    }
    if m.values.len() != m.load.len() || m.values.iter().any(|r| r.len() != m.rpm.len()) {
        err.push(format!("{what} : dimensions values[charge][regime] incoherentes"));
    }
}

/// Coherence geometrique, alimentation et graphe d'echappement. Renvoie la liste des defauts.
pub fn validate(c: &EngineConfig) -> Result<(), Vec<String>> {
    let mut err = Vec::new();

    if !(c.bore_mm > 0.0 && c.stroke_mm > 0.0) {
        err.push("alesage et course doivent etre > 0".into());
    }
    if c.rod_length_mm <= c.stroke_mm {
        err.push("bielle trop courte (entraxe <= course)".into());
    }
    if !(c.compression_ratio > 4.0 && c.compression_ratio < 25.0) {
        err.push("taux de compression hors limites".into());
    }
    if c.cylinders.is_empty() {
        err.push("aucun cylindre".into());
    }
    if c.cylinders.iter().any(|y| y.bank >= c.banks.len()) {
        err.push("indice de banc invalide".into());
    }

    let (iv, ev) = (&c.valvetrain.intake, &c.valvetrain.exhaust);
    // 2 temps : lumieres au lieu de soupapes.
    let four_stroke = c.cycle == CycleKind::FourStroke;
    if !four_stroke && c.two_stroke.is_none() {
        err.push("2 temps sans bloc two_stroke".into());
    }
    for (what, v) in [("admission", iv), ("echappement", ev)].into_iter().filter(|_| four_stroke) {
        if v.count == 0 || v.diameter_mm <= 0.0 || v.lift_mm <= v.ref_lift_mm || v.ref_lift_mm <= 0.0 {
            err.push(format!("soupapes {what} : nombre, diametre ou levee invalide"));
        }
        let duration = v.open_deg + v.close_deg + 180.0;
        if !(150.0..=340.0).contains(&duration) {
            err.push(format!("soupapes {what} : duree {duration} deg implausible"));
        }
    }
    // Une soupape d'admission et une d'echappement cote a cote (chambre en toit : marge 5 %).
    if four_stroke && iv.diameter_mm + ev.diameter_mm > 1.05 * c.bore_mm || iv.diameter_mm.max(ev.diameter_mm) > 0.62 * c.bore_mm {
        err.push("soupapes trop grandes pour l'alesage".into());
    }

    check_segments("conduit d'admission", &c.intake.runner, &mut err);
    if let Some(s) = &c.intake.snorkel {
        check_segments("entree d'air", std::slice::from_ref(s), &mut err);
    }
    if c.intake.throttle_d_mm <= 0.0 || c.intake.throttle_count == 0 {
        err.push("papillon invalide".into());
    }
    if c.intake.layout == IntakeLayout::Plenum && c.intake.plenum_l <= 0.0 {
        err.push("plenum sans volume".into());
    }
    if c.intake.plenum_l < 0.0 || c.intake.airbox_l < 0.0 {
        err.push("volume d'admission negatif".into());
    }
    // Section cote soupape comparee a la section totale des soupapes d'admission.
    if let Some(last) = c.intake.runner.last().filter(|_| four_stroke) {
        let ratio = last.d_out_mm.powi(2) / (iv.count as f64 * iv.diameter_mm.powi(2));
        if !(0.4..=1.3).contains(&ratio) {
            err.push(format!("section du conduit d'admission implausible ({ratio:.2} x soupapes)"));
        }
    }

    check_map("carte lambda", &c.fueling.lambda_map, &mut err);
    check_map("carte d'avance", &c.fueling.ignition_map, &mut err);
    match c.fueling.system {
        // diesel : l'injection est decrite par `fueling.diesel`
        _ if c.ignition_kind == IgnitionKind::Compression => {
            if let Err(e) = crate::diesel::check(c) {
                err.push(e);
            }
        }
        FuelSystem::Carburetor => match &c.fueling.carburetor {
            Some(k) if k.count > 0 && k.venturi_mm > 0.0 && k.main_jet_mm > 0.0 && k.idle_jet_mm > 0.0 => {}
            _ => err.push("carburateur absent ou invalide".into()),
        },
        _ => match &c.fueling.injector {
            Some(k) if k.flow_cc_min > 0.0 && k.per_cylinder > 0 => {}
            _ => err.push("injecteur absent ou invalide".into()),
        },
    }

    if let Err(e) = crate::turbo::check(c) {
        err.push(e);
    }

    validate_exhaust(c, &mut err);

    let o = &c.operating;
    if !(o.idle_rpm > 0.0 && o.idle_rpm < o.redline_rpm && o.redline_rpm <= o.limiter_rpm) {
        err.push("regimes attendus : ralenti < zone rouge <= rupteur".into());
    }
    if err.is_empty() {
        Ok(())
    } else {
        Err(err)
    }
}

fn validate_exhaust(c: &EngineConfig, err: &mut Vec<String>) {
    let mut nodes: HashMap<&str, &ExNodeKind> = HashMap::new();
    for n in &c.exhaust.nodes {
        if nodes.insert(&n.id, &n.kind).is_some() {
            err.push(format!("noeud en double : {}", n.id));
        }
        if let ExNodeKind::Chamber { volume_l } = n.kind {
            if volume_l <= 0.0 {
                err.push(format!("chambre {} sans volume", n.id));
            }
        }
    }
    let mut ids = HashSet::new();
    let mut fed = vec![0usize; c.cylinders.len()];
    let mut incoming: HashMap<&str, usize> = HashMap::new();
    let mut next: HashMap<&str, Vec<&str>> = HashMap::new();
    for p in &c.exhaust.pipes {
        if !ids.insert(p.id.as_str()) {
            err.push(format!("conduit en double : {}", p.id));
        }
        check_segments(&p.id, &p.segments, err);
        if !(0.0..=1.0).contains(&p.absorption) {
            err.push(format!("{} : absorption hors 0..1", p.id));
        }
        if !nodes.contains_key(p.to.as_str()) {
            err.push(format!("{} : noeud d'arrivee inconnu {}", p.id, p.to));
        }
        *incoming.entry(p.to.as_str()).or_default() += 1;
        match &p.from {
            ExSource::Cylinder(i) => match fed.get_mut(*i) {
                Some(n) => *n += 1,
                None => err.push(format!("{} : cylindre {i} inexistant", p.id)),
            },
            ExSource::Node(n) => {
                if !nodes.contains_key(n.as_str()) {
                    err.push(format!("{} : noeud de depart inconnu {n}", p.id));
                }
                next.entry(n.as_str()).or_default().push(p.to.as_str());
            }
        }
    }
    for (i, n) in fed.iter().enumerate() {
        if *n != 1 {
            err.push(format!("cylindre {i} : {n} conduit(s) d'echappement au lieu d'un"));
        }
    }
    for (&id, &kind) in &nodes {
        let inn = incoming.get(id).copied().unwrap_or(0);
        let out = next.get(id).map_or(0, |v| v.len());
        if *kind == ExNodeKind::Outlet {
            if inn != 1 || out != 0 {
                err.push(format!("sortie {id} : une seule arrivee et aucun depart attendus"));
            }
        } else if inn == 0 || inn + out < 2 {
            err.push(format!("noeud {id} : non alimente ou en cul-de-sac"));
        }
        // Tout noeud doit atteindre une sortie en suivant le sens des conduits.
        let mut seen = HashSet::new();
        let mut stack = vec![id];
        let mut reached = false;
        while let Some(n) = stack.pop() {
            if nodes.get(n) == Some(&&ExNodeKind::Outlet) {
                reached = true;
                break;
            }
            if seen.insert(n) {
                stack.extend(next.get(n).into_iter().flatten().copied());
            }
        }
        if !reached {
            err.push(format!("noeud {id} : aucune sortie atteignable"));
        }
    }
}
