//! Banc : regime impose, convergence cycle a cycle, mesures moyennees sur des cycles entiers.
//!
//! Le pas de temps est choisi pour qu'un cycle (720 deg) compte un nombre ENTIER de pas : les traces
//! se superposent exactement et l'analyse par ordres (0,5 ordre = 1 cycle) n'a pas de fuite spectrale.
use crate::acoustics::{directivity, flow_noise_p2, source_positions, C0};
use crate::config::EngineConfig;
use crate::cylinder::CylTelemetry;
use crate::engine::Engine;
use crate::network::ProbeState;
use serde::Serialize;
use std::f64::consts::PI;

pub const PROBE_POINTS: usize = 256;
pub const CYL_POINTS: usize = 360;
pub const WAVE_POINTS: usize = 2048;
pub const ORDERS: usize = 128;
const P0_SPL: f64 = 20e-6;

#[derive(Clone, Debug, Serialize)]
pub struct ProbeTrace {
    pub id: String,
    pub label: String,
    pub family: &'static str,
    pub kind: &'static str,
    pub cylinder: Option<usize>,
    pub order: u32,
    pub p_mean_bar: f64,
    pub p_min_bar: f64,
    pub p_max_bar: f64,
    pub t_mean_k: f64,
    /// 256 points sur 720 deg d'angle moteur (bar)
    pub trace: Vec<f32>,
}

#[derive(Clone, Debug, Serialize)]
pub struct CylTrace {
    /// 360 points sur 720 deg d'angle moteur
    pub p_trace: Vec<f32>,
    pub v_trace: Vec<f32>,
    pub t_trace: Vec<f32>,
    pub lift_in: Vec<f32>,
    pub lift_ex: Vec<f32>,
    pub torque_share: f64,
    pub imep_bar: f64,
    pub ve: f64,
    pub lambda: f64,
    pub pmax_bar: f64,
    pub egt_k: f64,
    pub knock_margin: f64,
    pub misfires: u32,
}

#[derive(Clone, Debug, Serialize)]
pub struct DynoPoint {
    pub rpm: f64,
    pub throttle: f64,
    pub converged: bool,
    pub cycles: u32,
    pub torque_nm: f64,
    pub power_kw: f64,
    /// PMI nette (pompage compris)
    pub imep_bar: f64,
    pub bmep_bar: f64,
    pub pmep_bar: f64,
    pub fmep_bar: f64,
    pub ve: f64,
    pub lambda: f64,
    pub bsfc_g_kwh: Option<f64>,
    pub egt_k: f64,
    pub pmax_bar: f64,
    pub pmax_deg: f64,
    pub knock_margin: f64,
    pub ignition_deg: f64,
    pub ca50_deg: Option<f64>,
    pub burn_deg: f64,
    pub residual: f64,
    /// Etat moyen de la charge a la fermeture admission.
    pub p_ivc_bar: f64,
    pub t_ivc_k: f64,
    pub air_kg_h: f64,
    pub fuel_kg_h: f64,
    pub map_bar: f64,
    pub heat_loss: f64,
    /// (debit aux bouches - debit aux soupapes) / debit : erreur de bilan d'air
    pub mass_error: f64,
    pub probes: Vec<ProbeTrace>,
    pub cylinders: Vec<CylTrace>,
    pub torque_trace: Vec<f32>,
    pub orders: Vec<f64>,
    pub sound_exhaust_db: f64,
    pub sound_intake_db: f64,
    pub wave: Vec<f32>,
    /// 2 temps : balayage et carter-pompe, moyennes de la mesure.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub two_stroke: Option<crate::twostroke::TwoStrokeTele>,
    // --- suralimentation et diesel (absents = null)
    /// Pression du plenum au-dessus de l'ambiante (bar), et pression visee.
    pub boost_bar: Option<f64>,
    pub boost_target_bar: Option<f64>,
    pub turbo_rpm: Option<f64>,
    /// Bornes de la turbine et du compresseur (bar abs., K).
    pub turbine_in_bar: Option<f64>,
    pub turbine_in_k: Option<f64>,
    pub turbine_out_bar: Option<f64>,
    pub compressor_out_bar: Option<f64>,
    pub compressor_out_k: Option<f64>,
    pub compressor_eff: Option<f64>,
    pub turbine_eff: Option<f64>,
    /// 0 = aubages ou wastegate fermes, 1 = ouverts.
    pub turbine_opening: Option<f64>,
    pub egr: Option<f64>,
    /// Quantite injectee par coup (mg) et pression de rampe (bar).
    pub injected_mg: Option<f64>,
    pub rail_bar: Option<f64>,
    pub smoke_limited: Option<bool>,
    /// Montee en pression maximale (bar/deg), cylindre 1 : claquement de combustion.
    pub dpdtheta_bar_deg: f64,
}

/// (maille m, frequence cible Hz, cycles max, cycles moyennes, tolerance)
fn preset(quality: u32) -> (f64, f64, u32, u32, f64) {
    match quality { 0 => (0.030, 40_000.0, 26, 3, 0.010), 1 => (0.020, 48_000.0, 40, 5, 0.006), _ => (0.010, 80_000.0, 60, 8, 0.004) }
}

/// Accumulateur d'une grandeur sur le cycle, `n` cases.
struct Bins { v: Vec<f64>, n: Vec<f64> }
impl Bins {
    fn new(n: usize) -> Self { Bins { v: vec![0.0; n], n: vec![0.0; n] } }
    #[inline]
    fn add(&mut self, k: usize, x: f64) { self.v[k] += x; self.n[k] += 1.0; }
    /// Moyennes ; les cases vides (moins de pas que de points) sont interpolees.
    fn finish(self) -> Vec<f32> {
        let n = self.v.len();
        let m: Vec<Option<f64>> = (0..n).map(|k| (self.n[k] > 0.0).then(|| self.v[k] / self.n[k])).collect();
        (0..n).map(|k| {
            if let Some(x) = m[k] { return x as f32; }
            let a = (1..n).find_map(|d| m[(k + n - d) % n].map(|x| (d, x)));
            let b = (1..n).find_map(|d| m[(k + d) % n].map(|x| (d, x)));
            match (a, b) { (Some((da, x)), Some((db, y))) => ((x * db as f64 + y * da as f64) / (da + db) as f64) as f32, _ => 0.0 }
        }).collect()
    }
}

fn fin(x: f64) -> f64 { if x.is_finite() { x } else { 0.0 } }

/// 2 temps : le balayage depend du pot deja chaud et rempli. Le moteur monte en charge jusqu'au regime demande,
/// comme sur un banc reel ; lance d'emblee pot froid, il peut rester noye loin de l'accord.
fn warm_up(e: &mut Engine, rpm: f64) {
    let from = (0.55 * rpm).max(rpm.min(2500.0));
    e.set_rpm(from);
    let n = ((40.0 * 60.0 / rpm / e.dt()) as usize).max(1);
    for k in 0..n {
        e.ctl.imposed_rpm = Some(from + (rpm - from) * (1.25 * k as f64 / n as f64).min(1.0));
        e.step();
    }
    e.ctl.imposed_rpm = Some(rpm);
    e.set_rpm(rpm);
}

pub fn dyno_point(cfg: &EngineConfig, rpm: f64, throttle: f64, quality: u32) -> Result<DynoPoint, String> {
    let (dx, fs, max, avg, tol) = preset(quality);
    dyno_point_with(cfg, rpm, throttle, dx, fs, max, avg, tol)
}

#[allow(clippy::too_many_arguments)]
pub fn dyno_point_with(cfg: &EngineConfig, rpm: f64, throttle: f64, dx: f64, fs: f64, max: u32, avg: u32, tol: f64) -> Result<DynoPoint, String> {
    if !(rpm >= 200.0 && rpm <= 25_000.0) { return Err(format!("Régime de banc : {rpm} tr/min hors limites (200 à 25000).")); }
    if !throttle.is_finite() { return Err("Ouverture des gaz invalide.".into()); }
    let throttle = throttle.clamp(0.0, 1.0);
    let steps = (120.0 / rpm * fs).round().max(300.0) as usize; // par cycle
    let mut e = Engine::new(cfg, steps as f64 * rpm / 120.0, dx)?;
    e.ctl.ecu = false;
    e.ctl.throttle = throttle;
    e.ctl.imposed_rpm = Some(rpm);
    e.set_rpm(rpm);
    if cfg.is_two_stroke() { warm_up(&mut e, rpm); }
    e.prepare_bench();
    let boosted = e.net.turbo().is_some();
    // l'air suralimente met plus de cycles a s'etablir (arbre, echangeur, regulation)
    let (max, least) = if boosted { (max.max(60).max((3.0 * rpm / 120.0) as u32), 24.max((0.9 * rpm / 120.0) as usize)) } else { (max, 9) };
    let n = cfg.cylinders.len();
    let vd = cfg.displacement_m3();
    let per720 = cfg.cycles_per_720();
    let bar_per_nm = cfg.cycle_rad() / vd * 1e-5;

    // --- mise en regime : PMI et masse d'air, moyennes glissantes de 3 cycles
    let avg = avg.max((18 / n as u32).min(16));
    let avg = if boosted { avg.max(8) } else { avg };
    let mut shaft: Vec<(f64, f64)> = Vec::new(); // vitesse d'arbre et suralimentation
    let mut hist: Vec<(f64, f64)> = Vec::new();
    let mut converged = false;
    let mut cycles = 0;
    while cycles < max {
        for _ in 0..steps { e.step(); }
        cycles += 1;
        let t = e.telemetry();
        hist.push((e.indicated_torque() * bar_per_nm, t.air_mass));
        if !e.healthy() { return Err("Le calcul a divergé pour cette configuration.".into()); }
        if let Some(x) = e.net.turbo() { shaft.push((x.state.rpm, e.net.boost_pa().unwrap_or(0.0))); }
        let k = hist.len();
        let steady = !boosted || k < 7 || { let (a, b) = (shaft[k - 1], shaft[k - 7]); (a.0 - b.0).abs() < 2.0 * tol * a.0.max(2e4) && (a.1 - b.1).abs() < 2.0 * tol * a.1 };
        if steady && k >= least {
            let m = |a: usize| { let s = &hist[a - 3..a]; (s.iter().map(|x| x.0).sum::<f64>() / 3.0, s.iter().map(|x| x.1).sum::<f64>() / 3.0) };
            let (a, b, c) = (m(k), m(k - 3), m(k - 6));
            let near = |x: f64, y: f64, floor: f64| (x - y).abs() < tol * x.abs().max(floor);
            // la dispersion cyclique s'ajoute a la tolerance pour les moteurs a peu de cylindres
            let slack = 1.0 + 1.0 / (n as f64).sqrt();
            let ti = |x: f64, y: f64| (x - y).abs() < slack * tol * x.abs().max(3.0);
            if ti(a.0, b.0) && ti(a.0, c.0) && near(a.1, b.1, 1e-6) && near(a.1, c.1, 1e-6) { converged = true; break; }
        }
    }

    // --- mesure sur `avg` cycles entiers
    let n_out = e.net.outlets().len();
    let n_ex = e.net.outlets().iter().filter(|o| o.family == "echappement").count();
    let np = e.net.probes().len();
    let mut probes: Vec<Bins> = (0..np).map(|_| Bins::new(PROBE_POINTS)).collect();
    let mut stat = vec![(0.0f64, f64::INFINITY, f64::NEG_INFINITY, 0.0f64); np];
    let mut buf = vec![ProbeState::default(); np];
    let mut cyls: Vec<[Bins; 5]> = (0..n).map(|_| std::array::from_fn(|_| Bins::new(CYL_POINTS))).collect();
    let mut torque = Bins::new(CYL_POINTS);
    let mut q = vec![vec![0.0f64; steps]; n_out];
    let mut noise = [0.0f64; 2];
    let mut seen: Vec<u32> = e.cyl.iter().map(|c| c.telemetry().cycles).collect();
    let mut tele: Vec<Vec<CylTelemetry>> = vec![Vec::new(); n];
    let mut mouth = 0.0;
    let mut recirculated = 0.0;
    let mut valve = vec![0.0; n];
    let mut map = 0.0;
    let (mut dp_max, mut p_last) = (0.0f64, e.cyl[0].p());
    let areas: Vec<f64> = e.net.outlets().iter().map(|o| o.area_m2).collect();
    let radii: Vec<f64> = e.net.outlets().iter().map(|o| 0.5 * o.diameter_m).collect();
    let rho0 = e.ambient_density();
    let theta0 = e.theta();
    let total = avg as usize * steps;
    for s in 0..total {
        e.step();
        // milieu du pas pour les debits, fin du pas pour les etats
        let ang = (theta0 + 720.0 * ((s % steps) as f64 + 1.0) / steps as f64).rem_euclid(720.0);
        let kp = ((ang / 720.0 * PROBE_POINTS as f64).round() as usize) % PROBE_POINTS;
        let kc = ((ang / 720.0 * CYL_POINTS as f64).round() as usize) % CYL_POINTS;
        e.net.read_probes(&mut buf);
        for k in 0..np {
            let p = buf[k].p * 1e-5;
            probes[k].add(kp, p);
            let m = &mut stat[k];
            m.0 += p;
            m.1 = m.1.min(p);
            m.2 = m.2.max(p);
            m.3 += buf[k].t;
        }
        let rs = e.rpm_smooth();
        for i in 0..n {
            let c = &e.cyl[i];
            let th = e.theta_local(i);
            let b = &mut cyls[i];
            b[0].add(kc, c.p() * 1e-5);
            b[1].add(kc, e.volumes()[i] * 1e6);
            b[2].add(kc, c.t());
            let (oi, oe) = c.opening_trace(th, rs);
            b[3].add(kc, oi);
            b[4].add(kc, oe);
            valve[i] += e.flows[i].intake.mdot;
            let t = c.telemetry();
            if t.cycles != seen[i] { seen[i] = t.cycles; tele[i].push(t); }
        }
        torque.add(kc, e.instant_torque());
        let p0 = e.cyl[0].p();
        dp_max = dp_max.max(p0 - p_last);
        p_last = p0;
        map += e.map_pa();
        recirculated += e.net.egr_flow();
        for k in 0..n_out {
            let f = e.net.outlet_flow(k);
            q[k][s % steps] += f.u * areas[k] / avg as f64;
            noise[(k >= n_ex) as usize] += flow_noise_p2(f.u, f.rho, areas[k], k < n_ex, rho0);
            if k >= n_ex { mouth -= f.mdot; }
        }
    }
    if !e.healthy() { return Err("Le calcul a divergé pour cette configuration.".into()); }
    let total = total as f64;

    // --- bilans
    let all: Vec<&CylTelemetry> = tele.iter().flatten().collect();
    let mean = |v: &[&CylTelemetry], f: &dyn Fn(&CylTelemetry) -> f64| {
        let x: Vec<f64> = v.iter().map(|t| f(t)).filter(|x| x.is_finite()).collect();
        if x.is_empty() { 0.0 } else { x.iter().sum::<f64>() / x.len() as f64 }
    };
    let imep = mean(&all, &|t| t.imep_net_bar);
    let map = map / total;
    let fmep = e.mech.fmep(rpm, e.mean_cylinder_pressure(), map / cfg.operating.ambient_pa) * 1e-5;
    let fmep = fmep + e.pump_torque() * bar_per_nm;
    let bmep = imep - fmep;
    let torque_nm = bmep / bar_per_nm;
    let power_kw = torque_nm * rpm * PI / 30.0 * 1e-3;
    let air_valve: f64 = valve.iter().sum::<f64>() / total; // kg/s
    let fuel_cycle = mean(&all, &|t| t.fuel_delivered); // kg/cycle/cylindre
    let fuel_kg_h = fuel_cycle * n as f64 * per720 * rpm / 120.0 * 3600.0;
    let mouth = mouth / total;
    let vapour = if e.cyl[0].fuel.is_direct() { 0.0 } else { fuel_kg_h / 3600.0 };
    // la soupape voit aussi les gaz recircules, qui n'entrent pas par la bouche
    let recirculated = recirculated / total;
    let air = air_valve - recirculated - vapour; // la soupape voit aussi la vapeur
    let (sa, sf) = (all.iter().map(|t| t.air_mass).sum::<f64>(), all.iter().map(|t| t.fuel_mass).sum::<f64>());
    let afr = e.cyl[0].fuel.fuel.afr;
    let per_cyl = rho0 * vd / n as f64 * per720 * rpm / 120.0;
    let share_total: f64 = tele.iter().map(|t| t.iter().map(|x| x.work_j).sum::<f64>() / t.len().max(1) as f64).sum();

    // --- acoustique : spectre exact de chaque orifice, micro a 1 m de la premiere sortie, a 45 deg
    let pos = source_positions(cfg, &e.net);
    let mic = (pos[0].x - std::f64::consts::FRAC_1_SQRT_2, -std::f64::consts::FRAC_1_SQRT_2);
    let dist: Vec<f64> = pos.iter().map(|p| ((p.x - mic.0).powi(2) + (p.y - mic.1).powi(2)).sqrt().max(0.5)).collect();
    let f1 = rpm / 120.0;
    let nh = (steps / 2 - 1).min(((12_000.0 / f1) as usize).max(ORDERS)).min(900);
    let mut spec = [vec![[0.0f64; 2]; nh + 1], vec![[0.0f64; 2]; nh + 1]]; // echappement, admission
    for k in 0..n_out {
        let fam = (k >= n_ex) as usize;
        for h in 1..=nh {
            let w = 2.0 * PI * h as f64 / steps as f64;
            // Goertzel complexe par rotation
            let (sn, cs) = w.sin_cos();
            let (mut c, mut s, mut re, mut im) = (1.0f64, 0.0f64, 0.0f64, 0.0f64);
            for &x in &q[k] {
                re += x * c;
                im -= x * s;
                let t = c * cs - s * sn;
                s = s * cs + c * sn;
                c = t;
            }
            // p = rho0/(4 pi r) dQ/dt ; retard r/c (relatif au micro de reference)
            let f = h as f64 * f1;
            let g = rho0 / (4.0 * PI * dist[k]) * 2.0 * PI * f * directivity(f, radii[k]) * 2.0 / steps as f64;
            let ph = PI / 2.0 - 2.0 * PI * f * (dist[k] - 1.0) / C0;
            let (sp, cp) = ph.sin_cos();
            spec[fam][h][0] += g * (re * cp - im * sp);
            spec[fam][h][1] += g * (re * sp + im * cp);
        }
    }
    let db = |p2: f64| 10.0 * (p2 / (P0_SPL * P0_SPL)).max(1e-3).log10();
    let level = |k: usize| db(spec[k][1..].iter().map(|a| 0.5 * (a[0] * a[0] + a[1] * a[1])).sum::<f64>() + noise[k] / total);
    let orders: Vec<f64> = (1..=ORDERS).map(|h| spec[0].get(h).map_or(-30.0, |a| db(0.5 * (a[0] * a[0] + a[1] * a[1])))).collect();
    let mut wave = vec![0.0f64; WAVE_POINTS];
    for h in 1..=nh.min(WAVE_POINTS / 2 - 1) {
        let a = spec[0][h];
        // origine des angles : l'echantillon s couvre [s, s+1] pas apres theta0
        let ph0 = -2.0 * PI * h as f64 * (theta0 / 720.0 + 0.5 / steps as f64);
        let (sn, cs) = (2.0 * PI * h as f64 / WAVE_POINTS as f64).sin_cos();
        let (mut s, mut c) = ph0.sin_cos();
        for y in wave.iter_mut() {
            *y += a[0] * c - a[1] * s;
            let t = c * cs - s * sn;
            s = s * cs + c * sn;
            c = t;
        }
    }

    let infos = e.net.probes().to_vec();
    let probes = infos.into_iter().zip(probes).zip(stat).map(|((i, b), m)| ProbeTrace {
        id: i.id, label: i.label, family: i.family, kind: i.kind, cylinder: i.cylinder, order: i.order,
        p_mean_bar: m.0 / total, p_min_bar: m.1, p_max_bar: m.2, t_mean_k: m.3 / total, trace: b.finish(),
    }).collect();
    let cylinders = cyls.into_iter().enumerate().map(|(i, b)| {
        let [p, v, t, li, le] = b;
        let c: Vec<&CylTelemetry> = tele[i].iter().collect();
        let (a, f) = (c.iter().map(|t| t.air_mass).sum::<f64>(), c.iter().map(|t| t.fuel_mass).sum::<f64>());
        let work = c.iter().map(|x| x.work_j).sum::<f64>() / c.len().max(1) as f64;
        CylTrace {
            p_trace: p.finish(), v_trace: v.finish(), t_trace: t.finish(), lift_in: li.finish(), lift_ex: le.finish(),
            torque_share: if share_total.abs() > 1e-9 { fin(work / share_total) } else { 0.0 },
            imep_bar: mean(&c, &|t| t.imep_net_bar), ve: (valve[i] / total - (vapour + recirculated) / n as f64) / per_cyl,
            lambda: if f > 1e-12 { a / (f * afr) } else { 0.0 }, pmax_bar: mean(&c, &|t| t.pmax_bar), egt_k: mean(&c, &|t| t.egt_k),
            knock_margin: mean(&c, &|t| t.knock_margin), misfires: c.iter().filter(|t| !t.fired).count() as u32,
        }
    }).collect();
    let ca50: Vec<f64> = all.iter().map(|t| t.ca50).filter(|x| x.is_finite()).collect();
    let ts = e.net.turbo().map(|t| t.state);
    let pa = cfg.operating.ambient_pa;
    let diesel = cfg.fueling.diesel.is_some() && e.rail_bar() > 0.0;
    Ok(DynoPoint {
        rpm, throttle, converged, cycles: cycles + avg, torque_nm, power_kw,
        imep_bar: imep, bmep_bar: bmep, pmep_bar: mean(&all, &|t| t.pmep_bar), fmep_bar: fmep,
        ve: air / (per_cyl * n as f64), lambda: if sf > 1e-12 { sa / (sf * afr) } else { 0.0 },
        bsfc_g_kwh: (power_kw > 0.02).then(|| fuel_kg_h * 1000.0 / power_kw),
        egt_k: mean(&all, &|t| t.egt_k), pmax_bar: mean(&all, &|t| t.pmax_bar), pmax_deg: mean(&all, &|t| t.pmax_deg),
        knock_margin: mean(&all, &|t| t.knock_margin), ignition_deg: mean(&all, &|t| t.ignition_deg),
        ca50_deg: (!ca50.is_empty()).then(|| ca50.iter().sum::<f64>() / ca50.len() as f64),
        burn_deg: mean(&all, &|t| t.burn_duration_deg), residual: mean(&all, &|t| t.residual),
        p_ivc_bar: mean(&all, &|t| t.p_ivc_bar), t_ivc_k: mean(&all, &|t| t.t_ivc_k),
        air_kg_h: air * 3600.0, fuel_kg_h, map_bar: map * 1e-5,
        heat_loss: fin(mean(&all, &|t| t.heat_loss_j) / (mean(&all, &|t| t.fuel_burnt) * e.cyl[0].fuel.fuel.lhv)),
        mass_error: if air.abs() > 1e-9 { (mouth - air) / air } else { 0.0 },
        probes, cylinders, torque_trace: torque.finish(), orders,
        sound_exhaust_db: level(0), sound_intake_db: level(1), wave: wave.iter().map(|&x| x as f32).collect(),
        two_stroke: cfg.is_two_stroke().then(|| crate::twostroke::TwoStrokeTele {
            scavenging_eff: mean(&all, &|t| t.two.scavenging_eff), trapping_eff: mean(&all, &|t| t.two.trapping_eff),
            delivery_ratio: mean(&all, &|t| t.two.delivery_ratio), charging_eff: mean(&all, &|t| t.two.charging_eff),
            p_crank_max_bar: mean(&all, &|t| t.two.p_crank_max_bar), p_crank_min_bar: mean(&all, &|t| t.two.p_crank_min_bar),
            crankcase_mep_bar: mean(&all, &|t| t.two.crankcase_mep_bar),
        }),
        boost_bar: e.net.boost_pa().map(|p| (p - pa) * 1e-5), boost_target_bar: ts.map(|s| (s.target_pa - pa) * 1e-5), turbo_rpm: ts.map(|s| s.rpm),
        turbine_in_bar: ts.map(|s| s.p3 * 1e-5), turbine_in_k: ts.map(|s| s.t3), turbine_out_bar: ts.map(|s| s.p4 * 1e-5),
        compressor_out_bar: ts.map(|s| s.p2 * 1e-5), compressor_out_k: ts.map(|s| s.t2), compressor_eff: ts.map(|s| s.eta_comp), turbine_eff: ts.map(|s| s.eta_turb),
        turbine_opening: ts.map(|s| s.opening), egr: e.net.air.as_ref().and_then(|a| a.egr.as_ref()).map(|x| x.fraction),
        injected_mg: diesel.then(|| e.injected_mg()), rail_bar: diesel.then(|| e.rail_bar()),
        smoke_limited: diesel.then(|| e.cyl.iter().any(|c| c.fuel.rail.as_ref().is_some_and(|r| r.smoke_limited))),
        dpdtheta_bar_deg: dp_max * 1e-5 / (720.0 / steps as f64),
    })
}
