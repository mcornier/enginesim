use enginesim_core::config::{CycleKind, EngineConfig, ExSource, FuelSystem, IgnitionKind};
use enginesim_core::presets;

const LEGACY_IDS: [&str; 26] = [
    "i1", "i2-360", "i2-180", "i2-270", "i3", "i4", "i4-cp", "i5", "i6", "v2-90", "v2-75", "v4-90-360",
    "v4-90-180", "v6-90", "v6-60", "v8-90-cp", "v8-90-fp", "v10-90", "v12-60", "v12-90", "v12-180",
    "v16-90", "vr6-15", "boxer-2", "boxer-4", "boxer-6",
];

const ADDED_IDS: [&str; 9] = [
    "i6-n52", "i2-f800", "i2-hornet750", "i3-tplane", "i4-cbf1000", "i4-cb650r", "i4-xj600", "i2-cbf500",
    "i2-cb500f",
];

/// Presets essence 4 temps atmospheriques (les diesel / 2 temps / turbo ont leurs propres regles).
fn atmo() -> impl Iterator<Item = EngineConfig> {
    presets::all().into_iter().map(|p| p.1).filter(|c| {
        c.turbo.is_none() && c.ignition_kind == IgnitionKind::Spark && c.cycle == CycleKind::FourStroke
    })
}

#[test]
fn historical_and_added_presets_have_identity() {
    for id in LEGACY_IDS.iter().chain(&ADDED_IDS) {
        let c = presets::by_id(id).expect(id);
        let i = &c.identity;
        assert!([&i.maker, &i.engine_code, &i.vehicle, &i.years].iter().all(|s| !s.is_empty()), "{id}");
        assert!(["moto", "auto", "competition", "scooter"].contains(&i.usage.as_str()), "{id}");
        assert!(i.keywords.len() >= 4, "{id}");
    }
}

#[test]
fn every_legacy_id_is_present_once() {
    let ids: Vec<String> = presets::all().into_iter().map(|(_, c)| c.id).collect();
    for id in LEGACY_IDS.into_iter().chain(ADDED_IDS) {
        assert_eq!(ids.iter().filter(|i| *i == id).count(), 1, "{id}");
        assert_eq!(presets::by_id(id).expect(id).id, id);
    }
    assert!(presets::by_id("custom").is_none());
}

#[test]
fn every_preset_is_structurally_valid() {
    for (_, c) in presets::all() {
        if let Err(e) = presets::validate(&c) {
            panic!("{} : {e:#?}", c.id);
        }
    }
}

#[test]
fn validation_rejects_broken_exhaust() {
    let mut c = presets::by_id("i4").unwrap();
    c.exhaust.pipes.retain(|p| p.from != ExSource::Cylinder(2));
    assert!(presets::validate(&c).is_err());
    let mut c = presets::by_id("i4").unwrap();
    c.exhaust.pipes.retain(|p| p.id != "fin_s");
    assert!(presets::validate(&c).is_err());
    let mut c = presets::by_id("i4").unwrap();
    c.exhaust.pipes[1].id = c.exhaust.pipes[0].id.clone();
    assert!(presets::validate(&c).is_err());
}

#[test]
fn reference_data_is_consistent() {
    for c in atmo() {
        let r = c.reference.as_ref().expect(&c.id);
        let cc = c.displacement_m3() * 1e6;
        assert!((cc - r.displacement_cc).abs() < 0.001 * cc, "{} cylindree", c.id);
        assert!(!r.sources.is_empty() && !r.notes.is_empty(), "{}", c.id);
        // PME au couple maxi et au regime de puissance : plage atmospherique essence.
        let bmep = |t: f64| 4.0 * std::f64::consts::PI * t / c.displacement_m3() / 1e5;
        let at_power = r.power_kw * 1000.0 / (r.power_rpm * std::f64::consts::PI / 30.0);
        assert!((7.0..15.5).contains(&bmep(r.torque_nm)), "{} PME couple {}", c.id, bmep(r.torque_nm));
        assert!((7.0..15.0).contains(&bmep(at_power)), "{} PME puissance {}", c.id, bmep(at_power));
        assert!(at_power <= r.torque_nm * 1.005, "{} couple au regime de puissance > couple maxi", c.id);
        assert!(r.power_rpm <= c.operating.limiter_rpm && r.torque_rpm < c.operating.redline_rpm, "{}", c.id);
        let piston_speed = 2.0 * c.stroke_mm * 1e-3 * c.operating.redline_rpm / 60.0;
        assert!(piston_speed < 27.0, "{} vitesse piston {piston_speed}", c.id);
    }
}

#[test]
fn injectors_can_feed_the_reference_power() {
    for c in atmo() {
        if c.fueling.system == FuelSystem::Carburetor {
            continue;
        }
        let i = c.fueling.injector.as_ref().unwrap();
        let power = c.reference.as_ref().unwrap().power_kw;
        // 300 g/kWh, essence 750 g/L, injecteurs a 85 % maxi.
        let need = power * 300.0 / 750.0 * 1000.0 / 60.0;
        let have = i.flow_cc_min * f64::from(i.per_cylinder) * c.cylinders.len() as f64 * 0.85;
        assert!(have >= need, "{} : {have} < {need} cc/min", c.id);
    }
}
