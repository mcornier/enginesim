//! ABI C brute (sans wasm-bindgen), importee par web/js/abi.js. Voir docs/ARCHITECTURE.md.
//!
//! Chaines entrantes : UTF-8 (ptr, len) allouees par `alloc`, liberees par l'appelant avec `dealloc`.
//! JSON sortant : pointeur vers [u32 longueur LE][octets], a rendre a `free_json`.
//! Erreur : {"error": "..."} en francais.
use enginesim_core::acoustics::LiveSim;
use enginesim_core::config::EngineConfig;
use enginesim_core::engine::{check_config, recommended_dx as core_dx};
use enginesim_core::network::ProbeState;
use enginesim_core::{dyno, materials, mechanics, presets};
use serde_json::{json, Value};
use std::alloc::{alloc as raw_alloc, dealloc as raw_dealloc, Layout};
use std::cell::RefCell;
use std::f64::consts::PI;

thread_local! { static LAST_ERROR: RefCell<String> = const { RefCell::new(String::new()) }; }

const MAX_BLOCK: usize = 1 << 16;

fn layout(len: usize) -> Layout { Layout::from_size_align(len.max(1), 8).unwrap_or(Layout::new::<u64>()) }

#[no_mangle]
pub extern "C" fn alloc(len: usize) -> *mut u8 { unsafe { raw_alloc(layout(len)) } }
/// # Safety
/// `ptr` vient de `alloc(len)`.
#[no_mangle]
pub unsafe extern "C" fn dealloc(ptr: *mut u8, len: usize) { if !ptr.is_null() { raw_dealloc(ptr, layout(len)) } }

fn give(s: &str) -> *mut u8 {
    unsafe {
        let p = raw_alloc(layout(s.len() + 4));
        if p.is_null() { return p; }
        std::ptr::copy_nonoverlapping((s.len() as u32).to_le_bytes().as_ptr(), p, 4);
        std::ptr::copy_nonoverlapping(s.as_ptr(), p.add(4), s.len());
        p
    }
}
fn give_error(e: &str) -> *mut u8 { give(&json!({ "error": e }).to_string()) }
/// # Safety
/// `ptr` vient d'une fonction de ce module qui rend du JSON.
#[no_mangle]
pub unsafe extern "C" fn free_json(ptr: *mut u8) {
    if ptr.is_null() { return; }
    let mut n = [0u8; 4];
    std::ptr::copy_nonoverlapping(ptr, n.as_mut_ptr(), 4);
    raw_dealloc(ptr, layout(u32::from_le_bytes(n) as usize + 4));
}

unsafe fn config(ptr: *const u8, len: usize) -> Result<EngineConfig, String> {
    if ptr.is_null() || len == 0 { return Err("Configuration vide.".into()); }
    let c: EngineConfig = serde_json::from_slice(std::slice::from_raw_parts(ptr, len))
        .map_err(|e| format!("Configuration illisible (ligne {}, colonne {}) : {e}", e.line(), e.column()))?;
    check_config(&c)?;
    Ok(c)
}

#[no_mangle]
pub extern "C" fn presets_json() -> *mut u8 {
    let v: Vec<Value> = presets::all().into_iter().filter_map(|(g, c)| {
        let mut o = serde_json::to_value(&c).ok()?;
        o.as_object_mut()?.insert("group".into(), g.into());
        Some(o)
    }).collect();
    give(&Value::Array(v).to_string())
}
#[no_mangle]
pub extern "C" fn materials_json() -> *mut u8 { give(&materials::materials_json()) }

/// # Safety
/// (ptr, len) : UTF-8 valide en memoire.
#[no_mangle]
pub unsafe extern "C" fn describe(ptr: *const u8, len: usize) -> *mut u8 {
    match config(ptr, len) {
        Ok(c) => match serde_json::to_string(&mechanics::describe(&c)) { Ok(s) => give(&s), Err(e) => give_error(&e.to_string()) },
        Err(e) => give_error(&e),
    }
}
/// # Safety
/// (ptr, len) : UTF-8 valide en memoire.
#[no_mangle]
pub unsafe extern "C" fn recommended_dx(ptr: *const u8, len: usize) -> f64 { config(ptr, len).map_or(0.016, |c| core_dx(&c)) }

/// # Safety
/// (ptr, len) : UTF-8 valide en memoire.
#[no_mangle]
pub unsafe extern "C" fn dyno_point(ptr: *const u8, len: usize, rpm: f64, throttle: f64, quality: u32) -> *mut u8 {
    match config(ptr, len).and_then(|c| dyno::dyno_point(&c, rpm, throttle, quality)) {
        Ok(p) => match serde_json::to_string(&p) { Ok(s) => give(&s), Err(e) => give_error(&e.to_string()) },
        Err(e) => give_error(&e),
    }
}

// ------------------------------------------------------------------ direct
const SCALARS: [&str; 38] = [
    "cycle_deg", "rpm", "torque_nm", "power_kw", "map_bar", "lambda", "ignition_deg", "egt_k", "ve", "knock_margin", "limiter",
    "throttle", "load", "bmep_bar", "imep_bar", "pmep_bar", "fmep_bar", "pmax_bar", "residual", "fuel_cut", "injector_duty",
    "level_exhaust_db", "level_intake_db", "faults",
    // suralimentation et diesel : 0 sans objet
    "boost_bar", "boost_target_bar", "turbo_rpm", "turbine_opening", "turbine_in_bar", "turbine_in_k", "compressor_out_k",
    "injected_mg", "rail_bar", "egr",
    // 2 temps (0 en 4 temps)
    "scavenging_eff", "trapping_eff", "delivery_ratio", "p_crank_bar",
];
const CYL: [&str; 8] = ["theta_deg", "p_bar", "t_k", "v_cm3", "lift_in_mm", "lift_ex_mm", "yb", "p_crank_bar"];
const PROBE: [&str; 4] = ["p_bar", "t_k", "u", "yb"];

pub struct Live {
    sim: LiveSim,
    audio: Vec<f32>,
    state: Vec<f32>,
    probes: Vec<ProbeState>,
    p2: [f64; 2],
    k: f64,
    imposed: bool,
    target: f64,
    off_cyl: usize,
    off_probe: usize,
    off_cell: usize,
}

/// # Safety
/// (ptr, len) : UTF-8 valide en memoire.
#[no_mangle]
pub unsafe extern "C" fn live_new(ptr: *const u8, len: usize, sr: f32, dx_m: f32) -> *mut Live {
    let r = config(ptr, len).and_then(|c| {
        if !(8_000.0..=192_000.0).contains(&sr) { return Err(format!("Fréquence d'échantillonnage : {sr} Hz non prise en charge.")); }
        LiveSim::new(&c, sr as f64, dx_m as f64)
    });
    match r {
        Ok(sim) => {
            let (n, p, c) = (sim.engine.cyl.len(), sim.engine.net.probes().len(), sim.engine.net.cell_count());
            let off_cyl = SCALARS.len();
            let off_probe = off_cyl + CYL.len() * n;
            let off_cell = off_probe + PROBE.len() * p;
            Box::into_raw(Box::new(Live {
                sim, audio: Vec::new(), state: vec![0.0; off_cell + c], probes: vec![ProbeState::default(); p],
                p2: [0.0; 2], k: 1.0 / (0.125 * sr as f64), imposed: false, target: 3000.0, off_cyl, off_probe, off_cell,
            }))
        }
        Err(e) => { LAST_ERROR.with(|l| *l.borrow_mut() = e); std::ptr::null_mut() }
    }
}
#[no_mangle]
pub extern "C" fn last_error() -> *mut u8 { LAST_ERROR.with(|l| give_error(&l.borrow())) }
/// # Safety
/// `h` vient de `live_new` et n'est plus utilise ensuite.
#[no_mangle]
pub unsafe extern "C" fn live_free(h: *mut Live) { if !h.is_null() { drop(Box::from_raw(h)); } }

/// # Safety
/// `h` : moteur vivant.
#[no_mangle]
pub unsafe extern "C" fn live_set(h: *mut Live, param: u32, value: f32) {
    let Some(l) = h.as_mut() else { return };
    let v = value as f64;
    if !v.is_finite() { return; }
    let e = &mut l.sim.engine;
    let m = &mut l.sim.sound.mix;
    match param {
        0 => e.ctl.throttle = v.clamp(0.0, 1.0),
        1 => e.ctl.brake_nm = v.clamp(0.0, 1e5),
        2 => e.ctl.ignition = v > 0.5,
        3 => e.ctl.starter = v > 0.5,
        4 => l.imposed = v > 0.5,
        5 => l.target = v.clamp(0.0, 1.05 * e.cfg.operating.limiter_rpm.max(e.cfg.operating.redline_rpm)),
        6 => m.exhaust = v.clamp(0.0, 10.0),
        7 => m.intake = v.clamp(0.0, 10.0),
        8 => m.mechanical = v.clamp(0.0, 10.0),
        9 => m.distance = v.clamp(0.1, 1000.0),
        p => if let Some(c) = e.cyl.get_mut((p - 10) as usize) { c.dead = v > 0.5 },
    }
    if param == 4 || param == 5 { e.ctl.imposed_rpm = l.imposed.then_some(l.target); }
}

/// Rend n echantillons : [n gauche, n droite]. Pointeur valable jusqu'au prochain appel.
/// # Safety
/// `h` : moteur vivant.
#[no_mangle]
pub unsafe extern "C" fn live_render(h: *mut Live, n: u32) -> *const f32 {
    let Some(l) = h.as_mut() else { return std::ptr::null() };
    let n = (n as usize).min(MAX_BLOCK);
    if l.audio.len() < 2 * n { l.audio.resize(2 * n, 0.0); }
    let (a, b) = l.audio.split_at_mut(n);
    for i in 0..n {
        let (x, y) = l.sim.sample();
        a[i] = x;
        b[i] = y;
        let r = l.sim.sound.last;
        l.p2[0] += (r.exhaust * r.exhaust - l.p2[0]) * l.k;
        l.p2[1] += (r.intake * r.intake - l.p2[1]) * l.k;
    }
    l.audio.as_ptr()
}

/// # Safety
/// `h` : moteur vivant.
#[no_mangle]
pub unsafe extern "C" fn live_state(h: *mut Live) -> *const f32 {
    let Some(l) = h.as_mut() else { return std::ptr::null() };
    let e = &l.sim.engine;
    let t = e.telemetry();
    let n = e.cyl.len();
    let vd = e.cfg.displacement_m3();
    let rpm = e.rpm_smooth();
    let bar = e.cfg.cycle_rad() / vd * 1e-5;
    let torque = e.brake_torque();
    let db = |p2: f64| 10.0 * (p2.max(1e-12) / 4e-10).log10();
    if !(l.p2[0] + l.p2[1]).is_finite() { l.p2 = [0.0; 2]; }
    let ts = e.net.turbo().map(|t| t.state);
    let pa = e.cfg.operating.ambient_pa;
    let s: [f64; SCALARS.len()] = [
        e.theta(), rpm, torque, torque * rpm * PI / 30_000.0, e.map_pa() * 1e-5, t.lambda, t.ignition_deg, t.egt_k,
        t.air_mass / (e.ambient_density() * vd / n as f64), t.knock_margin, e.limiter_active() as u32 as f64,
        e.ctl.throttle, e.load(), torque * bar, t.imep_net_bar, t.pmep_bar, e.friction_torque() * bar, t.pmax_bar, t.residual,
        e.fuel_cut() as u32 as f64, t.injector_duty, db(l.p2[0]), db(l.p2[1]), l.sim.faults as f64,
        e.net.boost_pa().map_or(0.0, |p| (p - pa) * 1e-5), ts.map_or(0.0, |s| (s.target_pa - pa) * 1e-5), ts.map_or(0.0, |s| s.rpm), ts.map_or(0.0, |s| s.opening),
        ts.map_or(0.0, |s| s.p3 * 1e-5), ts.map_or(0.0, |s| s.t3), ts.map_or(0.0, |s| s.t2),
        e.injected_mg(), e.rail_bar(), e.net.air.as_ref().and_then(|a| a.egr.as_ref()).map_or(0.0, |x| x.fraction),
        t.two.scavenging_eff, t.two.trapping_eff, t.two.delivery_ratio,
        if e.cfg.is_two_stroke() { e.cyl.iter().map(|c| c.under_piston(0.0)).sum::<f64>() / n as f64 * 1e-5 } else { 0.0 },
    ];
    for (o, v) in l.state.iter_mut().zip(s) { *o = if v.is_finite() { v as f32 } else { 0.0 }; }
    let rs = rpm;
    for i in 0..n {
        let c = &e.cyl[i];
        let th = e.theta_local(i);
        let m = c.species();
        let (oi, oe) = c.opening_trace(th, rs);
        let v = [th, c.p() * 1e-5, c.t(), e.volumes()[i] * 1e6, oi, oe, m[1] / c.mass().max(1e-12), c.under_piston(0.0) * 1e-5];
        for (k, x) in v.into_iter().enumerate() { l.state[l.off_cyl + i * CYL.len() + k] = x as f32; }
    }
    e.net.read_probes(&mut l.probes);
    for (i, p) in l.probes.iter().enumerate() {
        for (k, x) in [p.p * 1e-5, p.t, p.u, p.yb].into_iter().enumerate() { l.state[l.off_probe + i * PROBE.len() + k] = x as f32; }
    }
    e.net.write_pressure(&mut l.state[l.off_cell..]);
    l.state.as_ptr()
}

/// # Safety
/// `h` : moteur vivant.
#[no_mangle]
pub unsafe extern "C" fn live_layout(h: *mut Live) -> *mut u8 {
    let Some(l) = h.as_ref() else { return give_error("Moteur en direct absent.") };
    let net = &l.sim.engine.net;
    give(&json!({
        "scalars": &SCALARS[..],
        "cylinders": { "offset": l.off_cyl, "stride": CYL.len(), "count": l.sim.engine.cyl.len(), "fields": CYL },
        "probes": { "offset": l.off_probe, "stride": PROBE.len(), "count": l.probes.len(), "fields": PROBE, "items": net.probes() },
        "cells": { "offset": l.off_cell, "count": net.cell_count() },
        "pipes": net.pipe_layout(),
        "size": l.state.len(),
    }).to_string())
}
