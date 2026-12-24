//! Outils en ligne de commande : banc, export WAV, traces, mesure du temps reel.
mod calibrate;
use enginesim_core::acoustics::LiveSim;
use enginesim_core::config::EngineConfig;
use enginesim_core::dyno::{dyno_point, DynoPoint};
use enginesim_core::engine::recommended_dx;
use enginesim_core::{maneuvers, presets};
use std::collections::HashMap;
use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Instant;

const HELP: &str = "\
enginesim <commande> <preset|fichier.json,...|all> [options]
  dyno        balayage simulé et comparaison constructeur
                --points 16  --quality 0|1|2  --throttle 1.0  --rpm R (un seul régime)  --csv fichier
  wav         son simulé, WAV stéréo 48 kHz 16 bits
                --rpm R | --sweep R1:R2 | --free (démarrage, ralenti, coups de gaz)
                --throttle 1.0  --seconds 5  --dx-mm auto  --out fichier.wav  --mix ex:adm:meca:distance
  trace       pressions sur un cycle, CSV sur la sortie standard   --rpm R  --quality 1
  levels      pression et température moyennes à chaque sonde, état à la fermeture admission   --rpm R (défaut : régime de puissance)
  run         démarrage, ralenti, montée à vide, rupteur (contrôle)   --dx-mm 20
  calibrate   ajuste les grandeurs estimées sur les performances de référence ; écrit un fichier, ne touche pas au preset
                --out fichier.json  --generations 16  --points 12  --sigma 0.4 (0.2 pour affiner)
                --cam-scale 1 (0.25 : cames publiées)  --lock IO,IC,levee,...   puis : node tools/applique-calage.mjs
  idle        ralenti, retour au ralenti et calage : lâchers de gaz, coups brefs, charge, démarrage
                --dx-mm 20,25,30,35,50 (défaut : maille conseillée)  --detail  --quick (ralenti seul)  --csv fichier
  live-bench  coût du direct (temps de calcul / temps simulé)   --seconds 2  --dx-mm auto|liste";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 2 { eprintln!("{HELP}"); std::process::exit(2); }
    let mut opt: HashMap<String, String> = HashMap::new();
    let mut i = 2;
    while i < args.len() {
        let k = args[i].trim_start_matches("--").to_string();
        if i + 1 < args.len() && !args[i + 1].starts_with("--") { opt.insert(k, args[i + 1].clone()); i += 2; } else { opt.insert(k, "1".into()); i += 1; }
    }
    let cfgs = match load(&args[1]) { Ok(c) => c, Err(e) => { eprintln!("{e}"); std::process::exit(2) } };
    let r = match args[0].as_str() {
        "dyno" => dyno(&cfgs, &opt),
        "wav" => wav(&cfgs, &opt),
        "trace" => trace(&cfgs[0], &opt),
        "levels" => levels(&cfgs, &opt),
        "run" => run(&cfgs, &opt),
        "idle" => idle(&cfgs, &opt),
        "log" => log(&cfgs[0], &opt),
        "calibrate" => cfgs.iter().try_for_each(|c| calibrate::calibrate(c, &opt)),
        "live-bench" => bench(&cfgs, &opt),
        c => Err(format!("commande inconnue : {c}\n{HELP}")),
    };
    if let Err(e) = r { eprintln!("Erreur : {e}"); std::process::exit(1); }
}

fn load(what: &str) -> Result<Vec<EngineConfig>, String> {
    if what == "all" { return Ok(presets::all().into_iter().map(|p| p.1).collect()); }
    what.split(',').map(|id| {
        if !id.ends_with(".json") { return presets::by_id(id).ok_or_else(|| format!("preset inconnu : {id}")); }
        let s = std::fs::read_to_string(id).map_err(|e| format!("{id} : {e}"))?;
        serde_json::from_str(&s).map_err(|e| format!("{id} : {e}"))
    }).collect()
}
fn num(o: &HashMap<String, String>, k: &str, d: f64) -> f64 { o.get(k).and_then(|s| s.parse().ok()).unwrap_or(d) }

/// Execute `jobs` taches sur tous les coeurs, resultats dans l'ordre.
fn parallel<T: Send>(jobs: usize, f: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let next = AtomicUsize::new(0);
    let out: Mutex<Vec<(usize, T)>> = Mutex::new(Vec::new());
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(jobs.max(1));
    std::thread::scope(|s| for _ in 0..threads {
        s.spawn(|| loop {
            let k = next.fetch_add(1, Ordering::Relaxed);
            if k >= jobs { break; }
            let r = f(k);
            out.lock().unwrap().push((k, r));
        });
    });
    let mut v = out.into_inner().unwrap();
    v.sort_by_key(|x| x.0);
    v.into_iter().map(|x| x.1).collect()
}

fn rpm_list(c: &EngineConfig, n: usize) -> Vec<f64> {
    let o = &c.operating;
    let a = (o.idle_rpm * 1.15).min(o.redline_rpm * 0.3).max(1000.0);
    let b = o.limiter_rpm.min(o.redline_rpm * 1.03);
    let mut v: Vec<f64> = (0..n).map(|i| ((a + (b - a) * i as f64 / (n - 1).max(1) as f64) / 50.0).round() * 50.0).collect();
    if let Some(r) = &c.reference { v.push(r.torque_rpm); v.push(r.power_rpm); } // points de comparaison exacts
    v.sort_by(f64::total_cmp);
    v.dedup();
    v
}

fn dyno(cfgs: &[EngineConfig], o: &HashMap<String, String>) -> Result<(), String> {
    let (q, thr) = (num(o, "quality", 1.0) as u32, num(o, "throttle", 1.0));
    let mut jobs = Vec::new();
    for (k, c) in cfgs.iter().enumerate() {
        match o.get("rpm") {
            Some(r) => for x in r.split(',') { jobs.push((k, x.parse::<f64>().map_err(|e| e.to_string())?)) },
            None => for r in rpm_list(c, num(o, "points", 16.0) as usize) { jobs.push((k, r)); },
        }
    }
    let t0 = Instant::now();
    let res = parallel(jobs.len(), |j| dyno_point(&cfgs[jobs[j].0], jobs[j].1, thr, q));
    let mut by: Vec<Vec<DynoPoint>> = vec![Vec::new(); cfgs.len()];
    for (j, r) in jobs.iter().zip(res) { by[j.0].push(r.map_err(|e| format!("{} à {} tr/min : {e}", cfgs[j.0].id, j.1))?); }
    if cfgs.len() == 1 || o.contains_key("rpm") || o.contains_key("detail") {
        println!("{:10} {:>6} {:>7} {:>7} {:>6} {:>6} {:>6} {:>6} {:>5} {:>5} {:>5} {:>5} {:>5} {:>6} {:>5} {:>5} {:>5} {:>5} {:>5} {:>6} {:>6} {:>4}", "preset", "tr/min", "Nm", "kW", "PMI", "PMF", "pomp", "PME", "VE", "lamb", "CSE", "Tech", "Pmax", "avance", "CA50", "durée", "cliq", "resid", "pth", "dBéch", "bilan%", "cyc");
        for (c, v) in cfgs.iter().zip(&by) { for p in v {
            println!("{:10} {:6.0} {:7.1} {:7.1} {:6.2} {:6.2} {:6.2} {:6.2} {:5.2} {:5.2} {:5.0} {:5.0} {:5.0} {:6.1} {:5.1} {:5.1} {:5.2} {:5.3} {:5.2} {:6.1} {:6.2} {:3}{}",
                c.id, p.rpm, p.torque_nm, p.power_kw, p.imep_bar, p.fmep_bar, p.pmep_bar, p.bmep_bar, p.ve, p.lambda, p.bsfc_g_kwh.unwrap_or(0.0), p.egt_k,
                p.pmax_bar, p.ignition_deg, p.ca50_deg.unwrap_or(f64::NAN), p.burn_deg, p.knock_margin, p.residual, p.heat_loss, p.sound_exhaust_db, p.mass_error * 100.0, p.cycles, if p.converged { "" } else { "*" });
        } }
        let f = |x: Option<f64>, k: f64| x.map_or(f64::NAN, |v| v * k);
        if by.iter().flatten().any(|p| p.turbo_rpm.is_some()) {
            println!("\n{:10} {:>6} {:>6} {:>6} {:>7} {:>5} {:>5} {:>6} {:>5} {:>5} {:>5} {:>5} {:>5} {:>6} {:>6} {:>5} {:>7} {:>5}", "suralim.", "tr/min", "bar", "visée", "ktr/min", "ouv.", "P2", "T2", "ηc", "P3", "T3", "P4", "ηt", "mg", "rampe", "EGR", "bar/deg", "fumée");
            for (c, v) in cfgs.iter().zip(&by) { for p in v { if p.turbo_rpm.is_some() {
                println!("{:10} {:6.0} {:6.2} {:6.2} {:7.1} {:5.2} {:5.2} {:6.0} {:5.2} {:5.2} {:5.0} {:5.2} {:5.2} {:6.1} {:6.0} {:5.2} {:7.1} {:>5}", c.id, p.rpm, f(p.boost_bar, 1.0), f(p.boost_target_bar, 1.0), f(p.turbo_rpm, 1e-3),
                    f(p.turbine_opening, 1.0), f(p.compressor_out_bar, 1.0), f(p.compressor_out_k, 1.0), f(p.compressor_eff, 1.0), f(p.turbine_in_bar, 1.0), f(p.turbine_in_k, 1.0), f(p.turbine_out_bar, 1.0), f(p.turbine_eff, 1.0),
                    f(p.injected_mg, 1.0), f(p.rail_bar, 1.0), f(p.egr, 1.0), p.dpdtheta_bar_deg, if p.smoke_limited == Some(true) { "oui" } else { "" });
            } } }
        }
    }
    println!("\n{:10} | {:>8} {:>6} | {:>8} {:>6} | {:>6} {:>6} | {:>8} {:>6} | {:>8} {:>6} | {:>6} {:>6} | {:>6} {:>5}", "preset", "Nm sim", "à", "Nm réf", "à", "err%", "err.pt", "kW sim", "à", "kW réf", "à", "err%", "err.pt", "dB max", "bilan");
    let (mut st, mut sp, mut k) = (Vec::new(), Vec::new(), 0);
    for (c, v) in cfgs.iter().zip(&by) {
        let best = |f: &dyn Fn(&DynoPoint) -> f64| v.iter().max_by(|a, b| f(a).total_cmp(&f(b))).unwrap();
        let (t, p) = (best(&|x| x.torque_nm), best(&|x| x.power_kw));
        let r = c.reference.clone().unwrap_or_default();
        let at = |rpm: f64| v.iter().min_by(|a, b| (a.rpm - rpm).abs().total_cmp(&(b.rpm - rpm).abs())).unwrap();
        let (et, ep) = ((t.torque_nm / r.torque_nm - 1.0) * 100.0, (p.power_kw / r.power_kw - 1.0) * 100.0);
        println!("{:10} | {:8.1} {:6.0} | {:8.1} {:6.0} | {:+6.1} {:+6.1} | {:8.1} {:6.0} | {:8.1} {:6.0} | {:+6.1} {:+6.1} | {:6.1} {:5.2}{}", c.id,
            t.torque_nm, t.rpm, r.torque_nm, r.torque_rpm, et, (at(r.torque_rpm).torque_nm / r.torque_nm - 1.0) * 100.0,
            p.power_kw, p.rpm, r.power_kw, r.power_rpm, ep, (at(r.power_rpm).power_kw / r.power_kw - 1.0) * 100.0,
            v.iter().map(|x| x.sound_exhaust_db).fold(0.0, f64::max), v.iter().map(|x| x.mass_error.abs() * 100.0).fold(0.0, f64::max),
            if v.iter().any(|x| !x.converged) { format!("  {} pt non convergés", v.iter().filter(|x| !x.converged).count()) } else { String::new() });
        if et.is_finite() { st.push(et); sp.push(ep); k += 1; }
    }
    if k > 1 {
        let s = |v: &[f64]| { let m = v.iter().sum::<f64>() / v.len() as f64; (m, (v.iter().map(|x| (x - m).powi(2)).sum::<f64>() / v.len() as f64).sqrt(), v.iter().map(|x| x.abs()).sum::<f64>() / v.len() as f64) };
        let (a, b) = (s(&st), s(&sp));
        println!("couple : biais {:+.1} %, écart-type {:.1}, |err| moyenne {:.1} ; puissance : {:+.1} %, {:.1}, {:.1}", a.0, a.1, a.2, b.0, b.1, b.2);
    }
    println!("{} points en {:.1} s", jobs.len(), t0.elapsed().as_secs_f64());
    if let Some(f) = o.get("csv") {
        let mut s = String::from("preset;rpm;couple_nm;puissance_kw;pmi_bar;pmf_bar;pompage_bar;ve;lambda;cse_g_kwh;t_ech_k;pmax_bar;avance;ca50;duree;marge_cliquetis;residuels;pertes_thermiques;db_echappement;db_admission;bilan\n");
        for (c, v) in cfgs.iter().zip(&by) { for p in v {
            s += &format!("{};{};{:.3};{:.3};{:.3};{:.3};{:.3};{:.4};{:.3};{:.1};{:.0};{:.1};{:.1};{:.1};{:.1};{:.3};{:.4};{:.3};{:.1};{:.1};{:.5}\n", c.id, p.rpm, p.torque_nm, p.power_kw, p.imep_bar, p.fmep_bar, p.pmep_bar, p.ve, p.lambda,
                p.bsfc_g_kwh.unwrap_or(0.0), p.egt_k, p.pmax_bar, p.ignition_deg, p.ca50_deg.unwrap_or(0.0), p.burn_deg, p.knock_margin, p.residual, p.heat_loss, p.sound_exhaust_db, p.sound_intake_db, p.mass_error);
        } }
        std::fs::write(f, s).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Pertes de charge : ecart moyen a l'ambiante (kPa) et temperature moyenne de chaque sonde.
fn levels(cfgs: &[EngineConfig], o: &HashMap<String, String>) -> Result<(), String> {
    let res = parallel(cfgs.len(), |k| { let c = &cfgs[k]; dyno_point(c, num(o, "rpm", c.reference.as_ref().map_or(0.7 * c.operating.redline_rpm, |r| r.power_rpm)), num(o, "throttle", 1.0), num(o, "quality", 1.0) as u32) });
    for (c, p) in cfgs.iter().zip(res) {
        let p = p?;
        println!("{} à {:.0} tr/min : VE {:.3}, PMI {:.2}, pompage {:.2}, fermeture admission {:.3} bar {:.0} K, résiduels {:.3}", c.id, p.rpm, p.ve, p.imep_bar, p.pmep_bar, p.p_ivc_bar, p.t_ivc_k, p.residual);
        for q in &p.probes { if q.cylinder.map_or(true, |i| i == 0) {
            println!("   {:34} {:+7.1} kPa  [{:.2} {:.2}] bar {:5.0} K", q.label, (q.p_mean_bar * 1e5 - c.operating.ambient_pa) * 1e-3, q.p_min_bar, q.p_max_bar, q.t_mean_k);
        } }
    }
    Ok(())
}

fn dx_of(o: &HashMap<String, String>, c: &EngineConfig) -> f64 { match num(o, "dx-mm", 0.0) { x if x > 0.0 => x * 1e-3, _ => recommended_dx(c) } }

fn wav(cfgs: &[EngineConfig], o: &HashMap<String, String>) -> Result<(), String> {
    let fs = 48_000.0;
    let secs = num(o, "seconds", 5.0);
    let r = parallel(cfgs.len(), |k| -> Result<String, String> {
        let c = &cfgs[k];
        let mut s = LiveSim::new(c, fs, dx_of(o, c))?;
        if let Some(m) = o.get("mix") {
            let v: Vec<f64> = m.split(':').filter_map(|x| x.parse().ok()).collect();
            if let [a, b, d, r] = v[..] { s.sound.mix.exhaust = a; s.sound.mix.intake = b; s.sound.mix.mechanical = d; s.sound.mix.distance = r; }
        }
        let free = o.contains_key("free");
        let sweep = o.get("sweep").and_then(|x| x.split_once(':').map(|(a, b)| (a.parse::<f64>().unwrap_or(2000.0), b.parse::<f64>().unwrap_or(6000.0))));
        let (r0, r1) = sweep.unwrap_or_else(|| { let r = num(o, "rpm", 0.7 * c.operating.redline_rpm); (r, r) });
        if !free {
            s.engine.ctl.throttle = num(o, "throttle", 1.0);
            s.engine.ctl.imposed_rpm = Some(r0);
            for _ in 0..fs as usize { s.sample(); } // mise en regime
        }
        let n = (secs * fs) as usize;
        let mut pcm = Vec::with_capacity(4 * n);
        let (mut peak, mut sum) = (0.0f64, 0.0f64);
        for i in 0..n {
            let t = i as f64 / fs;
            if free {
                let e = &mut s.engine;
                e.ctl.starter = t < 1.2 && e.rpm_mean() < 0.75 * c.operating.idle_rpm;
                let f = t / secs;
                e.ctl.throttle = if (0.45..0.50).contains(&f) { 0.35 } else if (0.62..0.72).contains(&f) { 1.0 } else { 0.0 };
            } else { s.engine.ctl.imposed_rpm = Some(r0 + (r1 - r0) * i as f64 / n as f64); }
            let (l, r) = s.sample();
            for x in [l, r] { peak = peak.max(x.abs() as f64); sum += (x * x) as f64; pcm.extend_from_slice(&((x * 32767.0).clamp(-32768.0, 32767.0) as i16).to_le_bytes()); }
        }
        let out = o.get("out").cloned().unwrap_or_else(|| ".".into());
        let path = if out.ends_with(".wav") { out } else { format!("{out}/{}{}.wav", c.id, if free { "-libre".into() } else if sweep.is_some() { "-montee".into() } else { format!("-{r0:.0}") }) };
        let mut f = std::fs::File::create(&path).map_err(|e| format!("{path} : {e}"))?;
        let len = pcm.len() as u32;
        let mut h = Vec::new();
        h.extend_from_slice(b"RIFF"); h.extend_from_slice(&(36 + len).to_le_bytes()); h.extend_from_slice(b"WAVEfmt ");
        h.extend_from_slice(&16u32.to_le_bytes()); h.extend_from_slice(&1u16.to_le_bytes()); h.extend_from_slice(&2u16.to_le_bytes());
        h.extend_from_slice(&(fs as u32).to_le_bytes()); h.extend_from_slice(&(fs as u32 * 4).to_le_bytes());
        h.extend_from_slice(&4u16.to_le_bytes()); h.extend_from_slice(&16u16.to_le_bytes()); h.extend_from_slice(b"data"); h.extend_from_slice(&len.to_le_bytes());
        f.write_all(&h).and_then(|_| f.write_all(&pcm)).map_err(|e| e.to_string())?;
        Ok(format!("{path} : eff. {:.3}, crête {:.3}, défauts {}", (sum / (2 * n) as f64).sqrt(), peak, s.faults))
    });
    for x in r { println!("{}", x?); }
    Ok(())
}

fn trace(c: &EngineConfig, o: &HashMap<String, String>) -> Result<(), String> {
    let p = dyno_point(c, num(o, "rpm", 0.7 * c.operating.redline_rpm), num(o, "throttle", 1.0), num(o, "quality", 1.0) as u32)?;
    let n = p.cylinders[0].p_trace.len();
    let mut head = vec!["angle".to_string()];
    for i in 0..p.cylinders.len() { head.push(format!("p_cyl_{}", i + 1)); }
    head.extend(p.probes.iter().map(|q| q.label.clone()));
    println!("{}", head.join(";"));
    for k in 0..n {
        let mut r = vec![format!("{}", k as f64 * 720.0 / n as f64)];
        r.extend(p.cylinders.iter().map(|c| format!("{:.4}", c.p_trace[k])));
        r.extend(p.probes.iter().map(|q| format!("{:.4}", q.trace[k * q.trace.len() / n])));
        println!("{}", r.join(";"));
    }
    Ok(())
}

/// Demarrage au demarreur, ralenti, montee a vide jusqu'au rupteur, retour au ralenti.
fn run(cfgs: &[EngineConfig], o: &HashMap<String, String>) -> Result<(), String> {
    println!("{:10} {:>5} | {:>6} {:>5} {:>6} | {:>5} {:>5} {:>5} {:>5} {:>5} {:>5} {:>5} {:>5} {:>5} {:>5} | {:>6} {:>6} {:>7} | {:>6} {:>5} {:>5}", "preset", "dx mm", "démarr", "pointe", "stab.", "cons.", "moyen", "min", "max", "MAP", "lamb", "avan", "VE", "résid", "Tech", "t.mont", "max", "rupteur", "retour", "min", "défaut");
    let rows = parallel(cfgs.len(), |k| -> Result<String, String> {
        let c = &cfgs[k];
        let fs = 48_000.0;
        let dx = dx_of(o, c);
        let mut s = LiveSim::new(c, fs, dx)?;
        let op = &c.operating;
        let sec = |s: &mut LiveSim, t: f64, f: &mut dyn FnMut(&mut LiveSim)| for _ in 0..(t * fs) as usize { s.sample(); f(s); };
        // demarrage
        let mut started = f64::NAN;
        s.engine.ctl.starter = true;
        for i in 0..(4.0 * fs) as usize {
            s.sample();
            if s.engine.rpm_mean() > 0.75 * op.idle_rpm && i > 12_000 { started = i as f64 / fs; break; }
        }
        s.engine.ctl.starter = false;
        // emballement apres la prise (x ralenti), et instant ou le regime reste a +/-20 % de la consigne
        let (mut flare, mut stab, mut i) = (0.0f64, 0.0, 0);
        sec(&mut s, num(o, "settle", 5.0), &mut |s| { i += 1; let r = s.engine.rpm_mean() / op.idle_rpm; flare = flare.max(r); if (r - 1.0).abs() > 0.2 { stab = i as f64 / fs; } });
        let (mut a, mut lo, mut hi, mut m, mut q) = (0.0, f64::INFINITY, 0.0f64, 0.0, [0.0f64; 5]);
        let t = num(o, "hold", 10.0);
        sec(&mut s, t, &mut |s| { let r = s.engine.rpm_mean(); a += r; lo = lo.min(r); hi = hi.max(r); m += s.engine.map_pa();
            let e = s.engine.telemetry(); for (x, y) in q.iter_mut().zip([e.lambda, e.ignition_deg, e.air_mass, e.residual, e.egt_k]) { *x += y; } });
        let k = t * fs;
        for x in &mut q { *x /= k; }
        let full = s.engine.ambient_density() * c.displacement_m3() / c.cylinders.len() as f64;
        let held_idle = s.engine.idle_target();
        // montee a vide
        s.engine.ctl.throttle = 1.0;
        let (mut up, mut top, mut cuts, mut was) = (f64::NAN, 0.0f64, 0, false);
        for i in 0..(3.0 * fs) as usize {
            s.sample();
            let r = s.engine.rpm_mean();
            top = top.max(r);
            if up.is_nan() && r > 0.98 * op.redline_rpm { up = i as f64 / fs; }
            let l = s.engine.limiter_active();
            if l && !was { cuts += 1; }
            was = l;
        }
        // lever de pied
        s.engine.ctl.throttle = 0.0;
        let (mut back, mut min) = (f64::NAN, f64::INFINITY);
        for i in 0..(12.0 * fs) as usize {
            s.sample();
            let r = s.engine.rpm_mean();
            min = min.min(r);
            if back.is_nan() && r < 1.15 * op.idle_rpm { back = i as f64 / fs; }
        }
        Ok(format!("{:10} {:5.1} | {:5.2}s {:5.2}x {:5.2}s | {:5.0} {:5.0} {:5.0} {:5.0} {:5.2} {:5.2} {:5.1} {:5.2} {:5.2} {:5.0} | {:5.2}s {:6.0} {:3} cp {} | {:5.2}s {:5.0} {:5}{}", c.id, dx * 1e3, started, flare, stab, held_idle, a / k, lo, hi, m / k * 1e-5, q[0], q[1], q[2] / full, q[3], q[4],
            up, top, cuts, if cuts > 0 { "ok" } else { "--" }, back, min, s.faults, if s.engine.rpm_mean() < 0.6 * op.idle_rpm { "  CALE" } else { "" }))
    });
    for r in rows { println!("{}", r?); }
    Ok(())
}

/// Banc du calculateur : ralenti, retours, calages, sur une ou plusieurs mailles.
fn idle(cfgs: &[EngineConfig], o: &HashMap<String, String>) -> Result<(), String> {
    let list: Vec<f64> = o.get("dx-mm").map_or(vec![], |l| l.split(',').filter_map(|x| x.parse::<f64>().ok()).map(|x| x * 1e-3).collect());
    let mut jobs = Vec::new();
    for c in cfgs { if list.is_empty() { jobs.push((c, recommended_dx(c))); } else { for &d in &list { jobs.push((c, d)); } } }
    let quick = o.contains_key("quick"); // ralenti seul
    let res = parallel(jobs.len(), |k| if quick { maneuvers::idle(jobs[k].0, jobs[k].1).map(|x| maneuvers::Report { started: x.0, idle: x.1, idle_sd: x.2, ..Default::default() }) } else { maneuvers::report(jobs[k].0, jobs[k].1) });
    println!("retours : regime de depart > temps jusqu'a 1,1 x ralenti (chute libre allumage coupe) / palier le plus long @ regime / mini (x ralenti)");
    let (mut stalls, mut csv) = (0, String::from("preset;maille_mm;depart;retour_s;chute_libre_s;pose_s;palier_s;palier_rpm;mini;cale\n"));
    let mut worst: (f64, f64, f64) = (0.0, 0.0, 9.0);
    for ((c, dx), r) in jobs.iter().zip(res) {
        let r = r?;
        let op = c.operating.idle_rpm;
        let mut l = format!("{:12} {:4.0} dem {:4.2}s ral {:5.0} s{:4.1}% [{:4.2} {:4.2}]", c.id, dx * 1e3, r.started, r.idle[0], r.idle_sd * 100.0, r.idle[1] / op, r.idle[2] / op);
        for x in &r.releases {
            l += &format!(" | {:5.0}>{:5.2} ({:4.2}) /{:4.2}@{:4.0} /{:4.2}{}", x.from, x.back, x.coast, x.plateau, x.plateau_rpm, x.min, if x.stalled { " CALE" } else { "" });
            csv += &format!("{};{:.0};{:.0};{:.2};{:.2};{:.2};{:.2};{:.0};{:.3};{}\n", c.id, dx * 1e3, x.from, x.back, x.coast, x.settled, x.plateau, x.plateau_rpm, x.min, x.stalled as u32);
            worst = (worst.0.max(if x.back.is_nan() { 9.9 } else { x.back - x.coast }), worst.1.max(x.plateau), worst.2.min(x.min));
        }
        l += " |";
        for x in &r.outcomes { l += &format!(" {:4.2}{}", x.min, if x.stalled { " CALE" } else { "" }); if x.stalled && o.contains_key("detail") { l += &format!(" ({})", x.name); } }
        stalls += r.stalls();
        println!("{l}");
    }
    println!("{} cas, {stalls} calages ; pire exces sur la chute libre {:.2} s, pire palier {:.2} s, regime mini {:.2} x ralenti", jobs.len(), worst.0, worst.1, worst.2);
    if let Some(f) = o.get("csv") { std::fs::write(f, csv).map_err(|e| e.to_string())?; }
    Ok(())
}

/// Journal d'un demarrage : regime, depression, richesse, air de ralenti, couples.
fn log(c: &EngineConfig, o: &HashMap<String, String>) -> Result<(), String> {
    let fs = 48_000.0;
    let mut s = LiveSim::new(c, fs, dx_of(o, c))?;
    let blip = num(o, "blip", 0.0); // coups de gaz de 0,12 s toutes les secondes a partir de --at
    let every = (num(o, "every", 0.1) * fs) as usize;
    let (stop, thr, t_thr, t_off) = (num(o, "starter", 0.0), num(o, "throttle", 0.0), num(o, "at", 1e9), num(o, "off", 1e9));
    let mut held = true;
    for i in 0..(num(o, "seconds", 4.0) * fs) as usize {
        let t = i as f64 / fs;
        if held && ((stop > 0.0 && t > stop) || (stop == 0.0 && t > 0.25 && s.engine.rpm_mean() > 0.75 * c.operating.idle_rpm) || t > 4.0) { held = false; }
        s.engine.ctl.starter = held;
        s.engine.ctl.throttle = if t > t_thr && t < t_off && (blip == 0.0 || (t - t_thr) % 1.02 < 0.12) { if blip > 0.0 { blip } else { thr } } else { 0.0 };
        s.sample();
        if i % every == 0 {
            let e = &s.engine;
            let q = e.telemetry();
            println!("t {t:5.2} {} rpm {:6.0} inst {:6.0} MAP {:.2} air {:.4} lam {:5.2} masse {:6.1} mg carb {:5.2} mg film {:5.2} PMI {:6.2} pomp {:5.2} ratés {} brûlé {:.2} av {:5.1} ca50 {:5.1} résid {:.2} ind {:6.1} frot {:5.1} {}{}", if held { "D" } else { " " }, e.rpm_mean(), e.rpm(), e.map_pa() * 1e-5, e.idle_air(),
                q.lambda, q.air_mass * 1e6, q.fuel_mass * 1e6, q.film_mass * 1e6, q.imep_bar, q.pmep_bar, e.cyl.iter().filter(|c| !c.telemetry().fired).count(), q.combustion_eff, q.ignition_deg, q.ca50, q.residual, e.indicated_torque(), e.friction_torque(), if e.fuel_cut() { "coupure " } else { "" }, if e.limiter_active() { "rupteur" } else { "" });
            if let Some(x) = e.net.turbo() { println!("        turbo {:6.0} tr/min  sural. {:.2} bar  P3 {:.2}  ouv {:.2}  q {:.1} mg  rampe {:.0} bar  EGR {:.2}  Pmax {:.0}  0-10 % {:.1}°", x.state.rpm, (e.net.boost_pa().unwrap_or(0.0) - c.operating.ambient_pa) * 1e-5, x.state.p3 * 1e-5, x.state.opening, e.injected_mg(), e.rail_bar(), e.net.air.as_ref().and_then(|a| a.egr.as_ref()).map_or(0.0, |g| g.fraction), q.pmax_bar, e.cyl[0].telemetry().burn_delay_deg); }
        }
    }
    Ok(())
}

fn bench(cfgs: &[EngineConfig], o: &HashMap<String, String>) -> Result<(), String> {
    let secs = num(o, "seconds", 2.0);
    let list: Vec<f64> = match o.get("dx-mm") { Some(l) if l.contains(',') => l.split(',').filter_map(|x| x.parse().ok()).collect(), _ => vec![] };
    for c in cfgs {
        let dxs = if list.is_empty() { vec![dx_of(o, c)] } else { list.iter().map(|x| x * 1e-3).collect() };
        let mut line = format!("{:10}", c.id);
        for dx in dxs {
            let mut s = LiveSim::new(c, 48_000.0, dx)?;
            s.engine.ctl.throttle = 1.0;
            s.engine.ctl.imposed_rpm = Some(0.8 * c.operating.redline_rpm);
            for _ in 0..24_000 { s.sample(); }
            let t = Instant::now();
            let mut z = 0.0;
            for _ in 0..(secs * 48_000.0) as usize { z += s.sample().0; }
            std::hint::black_box(z);
            line += &format!(" | dx {:4.1} mm {:5} cell. sc {:?} : {:.3}x", dx * 1e3, s.engine.net.cell_count(), s.engine.net.substeps(), t.elapsed().as_secs_f64() / secs);
        }
        println!("{line}");
    }
    Ok(())
}
