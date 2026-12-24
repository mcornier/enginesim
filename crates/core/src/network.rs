//! Reseau de gaz : graphe conduits / noeuds au-dessus de `gas::Grid`.
//! `Graph` est generique (utilise aussi par les tests) ; `Network` le construit depuis `EngineConfig`
//! avec deux graphes independants (admission, echappement) qui se sous-cyclent separement.
use crate::config::*;
use crate::gas::*;
use crate::ports::*;
use crate::turbo::{self, AirSystem, Egr, Nodes, Turbo};
use serde::Serialize;
use std::f64::consts::PI;

// ================================================================ graphe ===

#[derive(Clone, Debug)]
pub enum NodeSpec {
    Wall,
    Junction,
    /// Volume 0D. `k_in` : perte a l'entree d'un conduit partant de la chambre.
    Chamber { volume: f64, k_in: f64, t_wall: f64 },
    /// Air libre.
    Mouth { k_in: f64 },
    /// Soupape numero n (donnees fournies a chaque pas).
    Port(usize),
}

#[derive(Clone, Debug)]
pub struct PipeSpec {
    /// (longueur, d_entree, d_sortie) en metres
    pub segments: Vec<(f64, f64, f64)>,
    pub from: usize,
    pub to: usize,
    /// papillon a l'extremite amont / aval : section du col grand ouvert (m2)
    pub throttle_from: Option<f64>,
    pub throttle_to: Option<f64>,
    pub absorption: f64,
    pub t_wall: (f64, f64),
    /// perte singuliere repartie sur la longueur (K, rapporte a la section moyenne)
    pub k_loss: f64,
}

#[derive(Clone, Debug)]
pub struct GraphSpec {
    pub gamma: f64,
    /// coefficient de Darcy des parois et multiplicateur d'echange thermique (0 = ideal)
    pub darcy: f64,
    pub heat: f64,
    pub pipes: Vec<PipeSpec>,
    pub nodes: Vec<NodeSpec>,
}

/// Condition a une soupape pour le pas courant.
#[derive(Clone, Copy, Debug)]
pub struct PortBc { pub res: Reservoir, pub ae: f64 }

#[derive(Clone, Copy, Debug)]
enum Kind { Wall, Junction, Chamber(usize), Mouth, Port(usize) }

#[derive(Clone, Debug)]
pub struct End {
    pub cell: usize,
    sign: f64,
    pub area: f64,
    kind: Kind,
    /// section du col papillon grand ouvert (0 = pas de papillon)
    a_t: f64,
}

#[derive(Clone, Debug)]
pub struct Chamber { pub volume: f64, m: f64, e: f64, mb: f64, mf: f64, ha: f64, tw: f64, pub res: Reservoir }

impl Chamber {
    /// (m, e, especes) -> (p, T, y), bornes de securite comprises.
    #[inline(always)]
    fn settle(&mut self, gm: &Gam) {
        let cv = gm.cp - R_GAS;
        self.m = self.m.max(1e-3 * self.volume);
        self.e = self.e.clamp(2_000.0 * self.volume / (gm.g - 1.0), self.m * cv * 3_600.0);
        self.res.p = self.e * (gm.g - 1.0) / self.volume;
        self.res.t = self.e / (self.m * cv);
        self.mb = self.mb.clamp(0.0, self.m);
        self.mf = self.mf.clamp(0.0, self.m);
        self.res.yb = self.mb / self.m;
        self.res.yf = self.mf / self.m;
    }
}

struct Absorber { start: usize, cavity: Vec<f32>, rate: f64 }

pub struct PipeGeom { pub start: usize, pub n: usize, pub dx: f64, pub ends: [usize; 2] }

/// Section cavite / section tube d'un silencieux a absorption.
const CAVITY_RATIO: f64 = 2.5;
/// Taux d'echange tube perfore <-> laine a absorption = 1 (1/s) : ~40 dB/m en haute frequence.
const ABSORB_RATE: f64 = 5_000.0;
/// Filtre, coude et grille d'entree d'air, rapportes a la pression dynamique de l'entree d'air (plage 2-5) :
/// 1 a 3 kPa a pleine puissance, comme mesure sur les boites a air de serie. Sans boite a air : pas de filtre.
const K_FILTER: f64 = 3.5;
/// Entree d'un tube rentrant dans une chambre de silencieux ou de catalyseur (Idel'cik : 0,5 a ras, 0,8-1,0 rentrant).
const K_SILENCER: f64 = 0.8;
/// Papillon grand ouvert : axe et volet (plage 0,1-0,3).
const K_SHAFT: f64 = 0.20;
/// CFL visee en debut de pas (le schema est stable jusqu'a 1 ; garde-fou a 0,95 dans `step`).
const CFL: f64 = 0.85;
/// Nombre de pas pendant lesquels un sous-cyclage plus fin est maintenu (evite toute modulation audible).
const HOLD: u32 = 6_000;

pub struct Graph {
    pub grid: Grid,
    gam: Gam,
    pub ends: Vec<End>,
    bank: EndBank,
    /// extremite de chaque soupape (indice de soupape -> extremites)
    ports: Vec<(usize, usize)>,
    /// (extremite, chambre)
    chamber_ends: Vec<(usize, usize)>,
    pub pipes: Vec<PipeGeom>,
    pub chambers: Vec<Chamber>,
    /// noeud -> (type, indice) pour les sondes
    node_ref: Vec<Kind>,
    node_junction: Vec<usize>,
    end_node: Vec<usize>,
    absorbers: Vec<Absorber>,
    amb: Reservoir,
    pub substeps: u32,
    hold: u32,
}

fn circle(d: f64) -> f64 { PI * 0.25 * d * d }

/// Decoupe un conduit : sections des faces + cellules. `total` : longueur effective voulue.
fn mesh(p: &PipeSpec, total: f64, dx: f64, darcy: f64, heat: f64) -> (Vec<f64>, Vec<CellGeom>) {
    let l0: f64 = p.segments.iter().map(|s| s.0).sum();
    let sc = total / l0;
    let n = ((total / dx).round() as usize).max(3);
    let h = total / n as f64;
    // bornes cumulees des segments
    let mut b = vec![0.0];
    for s in &p.segments { b.push(b.last().unwrap() + s.0 * sc); }
    let ns = p.segments.len();
    let dia = |x: f64, k: usize| {
        let s = &p.segments[k];
        let f = ((x - b[k]) / (b[k + 1] - b[k])).clamp(0.0, 1.0);
        s.1 + (s.2 - s.1) * f
    };
    let face = |x: f64| {
        let mut d = f64::INFINITY; // sur une marche : la plus petite des deux sections
        for k in 0..ns {
            if x >= b[k] - 1e-9 * total && x <= b[k + 1] + 1e-9 * total { d = d.min(dia(x, k)); }
        }
        circle(d)
    };
    let mut faces: Vec<f64> = (0..=n).map(|i| face(i as f64 * h)).collect();
    faces[0] = circle(p.segments[0].1);
    faces[n] = circle(p.segments[ns - 1].2);
    let mut cells = Vec::with_capacity(n);
    for i in 0..n {
        let (x0, x1) = (i as f64 * h, (i + 1) as f64 * h);
        let mut vol = 0.0;
        for k in 0..ns {
            let (a, c) = (x0.max(b[k]), x1.min(b[k + 1]));
            if c > a {
                let (d0, d1) = (dia(a, k), dia(c, k));
                vol += PI / 12.0 * (c - a) * (d0 * d0 + d0 * d1 + d1 * d1);
            }
        }
        let area = vol / h;
        let d = (4.0 * area / PI).sqrt();
        let x = (i as f64 + 0.5) / n as f64;
        cells.push(CellGeom {
            volume: vol, dx: h,
            k_fwd: darcy / d + p.k_loss / total, k_bwd: darcy / d + p.k_loss / total,
            k_heat: heat * 4.0 * (0.028 / 8.0) / d,
            t_wall: p.t_wall.0 + (p.t_wall.1 - p.t_wall.0) * x,
        });
    }
    // pertes singulieres : marches et cones raides, reparties sur les cellules traversees
    if darcy > 0.0 {
        let mut add = |x0: f64, x1: f64, d0: f64, d1: f64, w_exp: f64, w_con: f64| {
            let (small, big) = (d0.min(d1), d0.max(d1));
            let r = (small / big).powi(2);
            let ke = w_exp * (1.0 - r).powi(2);
            let kc = w_con * 0.5 * (1.0 - r);
            let i0 = ((x0 / h) as usize).min(n - 1);
            let i1 = (((x1 / h).ceil() as usize).max(i0 + 1)).min(n);
            let cnt = (i1 - i0) as f64;
            for c in cells[i0..i1].iter_mut() {
                let q = (c.volume / h / circle(small)).powi(2) / (cnt * h);
                let (f, bk) = if d1 > d0 { (ke, kc) } else { (kc, ke) };
                c.k_fwd += f * q;
                c.k_bwd += bk * q;
            }
        };
        for k in 0..ns {
            let s = &p.segments[k];
            if (s.1 - s.2).abs() > 1e-6 {
                let half = ((s.1 - s.2).abs() * 0.5 / (s.0 * sc)).atan();
                let w = (2.6 * half.sin()).min(1.0);
                add(b[k], b[k + 1], s.1, s.2, if s.0 * sc < 2.0 * h { 0.0 } else { w }, w);
            }
            if k + 1 < ns && (s.2 - p.segments[k + 1].1).abs() > 1e-6 {
                add(b[k + 1], b[k + 1], s.2, p.segments[k + 1].1, 0.0, 1.0); // detente : Borda-Carnot emerge du schema
            }
        }
    }
    (faces, cells)
}

impl Graph {
    pub fn new(spec: &GraphSpec, dx: f64, p0: f64, t_amb: f64) -> Graph {
        let gam = Gam::new(spec.gamma, R_GAS);
        // --- conduits trop courts : allonges a 3 cellules de 0,8 dx, longueur reprise aux voisins
        // de l'autre cote d'une liaison, pour garder les longueurs acoustiques des trajets.
        let raw: Vec<f64> = spec.pipes.iter().map(|p| p.segments.iter().map(|s| s.0).sum()).collect();
        let mut len = raw.clone();
        let lmin = 3.0 * 0.8 * dx;
        for k in 0..len.len() {
            if raw[k] >= lmin { continue; }
            let deficit = lmin - raw[k];
            len[k] = lmin;
            let p = &spec.pipes[k];
            for (node, downstream) in [(p.to, true), (p.from, false)] {
                if !matches!(spec.nodes[node], NodeSpec::Junction) { continue; }
                let nb: Vec<usize> = (0..len.len())
                    .filter(|&j| j != k && if downstream { spec.pipes[j].from == node } else { spec.pipes[j].to == node })
                    .collect();
                if !nb.is_empty() && nb.iter().all(|&j| len[j] - deficit >= 1.3 * lmin) {
                    for j in nb { len[j] -= deficit; }
                    break;
                }
            }
        }
        let meshes: Vec<_> = spec.pipes.iter().zip(&len).map(|(p, &l)| mesh(p, l, dx, spec.darcy, spec.heat)).collect();
        let (mut grid, starts) = Grid::new(spec.gamma, &meshes);
        let amb = Reservoir { p: p0, t: t_amb, yb: 0.0, yf: 0.0, gam };

        // --- noeuds
        let mut chambers = Vec::new();
        let mut node_ref = Vec::new();
        for (i, nd) in spec.nodes.iter().enumerate() {
            node_ref.push(match nd {
                NodeSpec::Wall => Kind::Wall,
                NodeSpec::Junction => Kind::Junction,
                NodeSpec::Mouth { .. } => Kind::Mouth,
                NodeSpec::Port(k) => Kind::Port(*k),
                NodeSpec::Chamber { volume, t_wall, .. } => {
                    // stabilite du couplage explicite : volume >= sections raccordees x dx
                    let mut s = 0.0;
                    for (p, m) in spec.pipes.iter().zip(&meshes) {
                        if p.from == i { s += m.0[0]; }
                        if p.to == i { s += m.0[m.0.len() - 1]; }
                    }
                    let v = volume.max(s * dx);
                    let ha = if spec.heat > 0.0 { 25.0 * 6.0 * v.powf(2.0 / 3.0) } else { 0.0 };
                    let t = if spec.heat > 0.0 { *t_wall } else { t_amb };
                    let m = p0 * v / (R_GAS * t);
                    chambers.push(Chamber { volume: v, m, e: p0 * v / (spec.gamma - 1.0), mb: 0.0, mf: 0.0, ha, tw: *t_wall,
                                            res: Reservoir { t, ..amb } });
                    Kind::Chamber(chambers.len() - 1)
                }
            });
        }
        // --- extremites
        let mut ends: Vec<End> = Vec::new();
        let mut pipes = Vec::new();
        let (mut defs, mut ports, mut chamber_ends) = (Vec::new(), Vec::new(), Vec::new());
        let mut node_junction = vec![usize::MAX; spec.nodes.len()];
        let mut nj = 0;
        for (i, nd) in spec.nodes.iter().enumerate() {
            if matches!(nd, NodeSpec::Junction) { node_junction[i] = nj; nj += 1; }
        }
        for (k, p) in spec.pipes.iter().enumerate() {
            let (faces, cells) = &meshes[k];
            let n = cells.len();
            for j in 0..n {
                let t = if spec.heat > 0.0 { cells[j].t_wall } else { t_amb };
                grid.set_cell(starts[k] + j, Prim { rho: p0 / (R_GAS * t), u: 0.0, p: p0, yb: 0.0, yf: 0.0 });
            }
            let mut mk = |right: bool, node: usize, thr: Option<f64>| {
                let (cell, a) = if right { (starts[k] + n - 1, faces[n]) } else { (starts[k], faces[0]) };
                let k_in = match spec.nodes[node] { NodeSpec::Chamber { k_in, .. } | NodeSpec::Mouth { k_in } => k_in, _ => 0.0 };
                let kind = node_ref[node];
                let e = ends.len();
                let class = match kind {
                    Kind::Wall => EndClass::Wall,
                    Kind::Junction => EndClass::Junction(node_junction[node]),
                    Kind::Port(p) => { ports.push((p, e)); EndClass::Port }
                    _ if thr.is_some() => EndClass::Throttled,
                    _ => EndClass::Open,
                };
                if let Kind::Chamber(c) = kind { chamber_ends.push((e, c)); }
                defs.push(EndDef { class, cell, right, area: a, side: if right { 1.0 } else { -1.0 }, flanged: matches!(kind, Kind::Chamber(_)), k_in });
                ends.push(End { cell, sign: if right { 1.0 } else { -1.0 }, area: a, kind, a_t: thr.unwrap_or(0.0) });
                e
            };
            let e = [mk(false, p.from, p.throttle_from), mk(true, p.to, p.throttle_to)];
            pipes.push(PipeGeom { start: starts[k], n, dx: len[k] / n as f64, ends: e });
        }
        let mut bank = EndBank::new(&gam, &grid, &defs, nj);
        for j in &mut bank.junctions { j.p = p0; j.t0 = t_amb; }
        let end_node = spec.pipes.iter().flat_map(|p| [p.from, p.to]).collect();
        let absorbers = spec.pipes.iter().zip(&pipes).filter(|(p, _)| p.absorption > 0.0)
            .map(|(p, g)| Absorber { start: g.start, cavity: vec![p0 as f32; g.n], rate: ABSORB_RATE * p.absorption.min(1.0) }).collect();
        let mut g = Graph { grid, gam, ends, bank, ports, chamber_ends, pipes, chambers, node_ref, node_junction, end_node, absorbers, amb, substeps: 1, hold: 0 };
        g.set_ambient(p0, t_amb);
        g.push_chambers();
        g.sync();
        g
    }

    /// Recale les etats de bord sur les cellules (apres une initialisation manuelle).
    pub fn sync(&mut self) {
        self.bank.sync(&self.grid);
        self.grid.refresh_smax();
    }
    /// Solution a la face de l'extremite `e` (sens sortant positif).
    pub fn sol(&self, e: usize) -> EdgeSol { self.bank.sol(self.bank.slot[e]) }

    pub fn set_ambient(&mut self, p: f64, t: f64) {
        self.amb.p = p;
        self.amb.t = t;
        for (e, d) in self.ends.iter().enumerate() {
            if matches!(d.kind, Kind::Mouth) { self.bank.set_reservoir_state(self.bank.slot[e], &self.amb); }
        }
    }
    fn push_chambers(&mut self) {
        for &(e, c) in &self.chamber_ends { self.bank.set_reservoir_state(self.bank.slot[e], &self.chambers[c].res); }
    }

    /// Section efficace du papillon : perte K(o) rapportee a la section du col, sans recuperation au-dela.
    pub fn set_throttle(&mut self, o: f64) {
        let o = o.clamp(1e-6, 1.0);
        let k = (1.0 / (0.85 * o) - 1.0).powi(2) + K_SHAFT;
        for (i, e) in self.ends.iter().enumerate() {
            if e.a_t > 0.0 { self.bank.set_ae(self.bank.slot[i], e.area / (1.0 + (e.area / e.a_t).powi(2) * k).sqrt()); }
        }
    }

    /// Avance de `dt`, en sous-cycles entiers si la CFL l'exige.
    pub fn step(&mut self, dt: f64, ports: &[PortBc]) {
        let need = ((dt * self.grid.smax() / CFL).ceil() as u32).clamp(1, 64);
        if need >= self.substeps { self.substeps = need; self.hold = HOLD; }
        else if self.hold == 0 { self.substeps = need; self.hold = HOLD; }
        else { self.hold -= 1; }
        self.bank.clear_means();
        for &(p, e) in &self.ports {
            let (s, b) = (self.bank.slot[e], &ports[p]);
            self.bank.set_ae(s, b.ae);
            if b.ae > 0.0 { self.bank.set_reservoir(s, &b.res); }
        }
        let h0 = dt / self.substeps as f64;
        let mut left = dt;
        while left > 1e-3 * h0 {
            let mut h = h0.min(left);
            // garde-fou : onde brusque nee pendant le pas
            let lim = 0.95 / self.grid.smax();
            if h > lim { h = 0.8 / self.grid.smax(); }
            self.substep(h, h / dt);
            left -= h;
        }
        for a in &mut self.absorbers {
            self.grid.absorb(a.start, &mut a.cavity, a.rate, CAVITY_RATIO, dt);
        }
    }

    fn substep(&mut self, h: f64, wt: f64) {
        let gm = self.gam;
        self.bank.ghosts(&mut self.grid);
        self.grid.fluxes(h);
        self.bank.solve(&mut self.grid, h, wt);
        self.grid.update(h);
        if self.chambers.is_empty() { return; }
        for &(e, c) in &self.chamber_ends {
            let s = self.bank.sol(self.bank.slot[e]);
            let c = &mut self.chambers[c];
            let dm = s.mdot * h;
            c.m += dm;
            c.e += dm * gm.cp * s.t0;
            c.mb += dm * s.yb;
            c.mf += dm * s.yf;
        }
        for c in &mut self.chambers {
            c.e += c.ha * (c.tw - c.res.t) * h;
            c.settle(&gm);
        }
        self.push_chambers();
    }

    /// Apport (ou retrait) de matiere hors conduits dans la chambre c : dm (kg), dh (J). A suivre de `refresh_chambers`.
    pub(crate) fn transfer(&mut self, c: usize, dm: f64, dh: f64, yb: f64, yf: f64) {
        let c = &mut self.chambers[c];
        c.m += dm;
        c.e += dh;
        c.mb += dm * yb;
        c.mf += dm * yf;
    }
    pub(crate) fn refresh_chambers(&mut self) {
        let gm = self.gam;
        for c in &mut self.chambers { c.settle(&gm); }
        self.push_chambers();
    }
    /// Indice de chambre d'un noeud.
    fn chamber_of(&self, node: usize) -> usize { match self.node_ref[node] { Kind::Chamber(c) => c, _ => unreachable!("noeud sans volume") } }

    /// (masse, energie, masse brulee) totales, cavites et chambres comprises.
    pub fn totals(&self) -> (f64, f64, f64) {
        let (mut m, mut e, mut b) = (0.0, 0.0, 0.0);
        for p in &self.pipes {
            for i in p.start..p.start + p.n {
                let (w, v) = (self.grid.cell(i), self.grid.volume(i));
                m += w.rho * v; b += w.rho * w.yb * v; e += self.grid.energy(i) * v;
            }
        }
        for a in &self.absorbers {
            for (j, &p) in a.cavity.iter().enumerate() {
                e += p as f64 * CAVITY_RATIO * self.grid.volume(a.start + j) / (self.gam.g - 1.0);
            }
        }
        for c in &self.chambers { m += c.m; e += c.e; b += c.mb; }
        (m, e, b)
    }

    fn port_flow(&self, end: usize) -> PortFlow {
        let (mdot, t0, yb, yf) = self.bank.mean_flow(self.bank.slot[end]);
        PortFlow { mdot, t0, yb, yf }
    }

    /// Etat au noeud `n` (liaison ou chambre).
    fn node_probe(&self, n: usize) -> ProbeState {
        match self.node_ref[n] {
            Kind::Chamber(c) => {
                let r = &self.chambers[c].res;
                ProbeState { p: r.p, t: r.t, u: 0.0, yb: r.yb }
            }
            _ => {
                let j = &self.bank.junctions[self.node_junction[n]];
                // vitesse moyenne de passage
                let (mut q, mut s) = (0.0, 0.0);
                for (e, d) in self.ends.iter().enumerate() {
                    if matches!(d.kind, Kind::Junction) && self.end_node[e] == n { q += self.sol(e).v.abs() * d.area; s += d.area; }
                }
                ProbeState { p: j.p, t: j.t0, u: q / s, yb: j.yb }
            }
        }
    }
    fn cell_probe(&self, i: usize) -> ProbeState {
        let w = self.grid.cell(i);
        ProbeState { p: w.p, t: w.p / (w.rho * R_GAS), u: w.u, yb: w.yb }
    }
}

// =============================================================== Network ===

/// Etat a une sonde : Pa, K, m/s (positif vers l'aval), fraction de gaz brules.
#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct ProbeState { pub p: f64, pub t: f64, pub u: f64, pub yb: f64 }

/// Col du papillon / venturi.
#[derive(Clone, Copy, Debug, Default)]
pub struct ThroatState { pub mdot: f64, pub p: f64, pub rho: f64, pub u: f64 }

#[derive(Clone, Debug, Serialize)]
pub struct ProbeInfo {
    pub id: String,
    pub label: String,
    /// "admission" | "echappement"
    pub family: &'static str,
    /// "bouche" | "chambre" | "conduit" | "liaison" | "soupape" | "sortie"
    pub kind: &'static str,
    pub cylinder: Option<usize>,
    /// rang de l'amont vers l'aval
    pub order: u32,
}

#[derive(Clone, Debug, Serialize)]
pub struct OutletInfo {
    pub id: String,
    pub label: String,
    /// "admission" (bouche d'aspiration) | "echappement"
    pub family: &'static str,
    pub area_m2: f64,
    pub diameter_m: f64,
}

/// Moyennes sur le pas a la section de sortie ; mdot et u positifs = VERS L'ATMOSPHERE.
#[derive(Clone, Copy, Debug, Default)]
pub struct OutletFlow { pub mdot: f64, pub u: f64, pub rho: f64, pub t: f64 }

#[derive(Clone, Debug, Serialize)]
pub struct PipeView {
    pub id: String,
    pub label: String,
    pub family: &'static str,
    /// plage dans le tableau de `write_pressure`
    pub start: usize,
    pub count: usize,
    pub dx_m: f64,
    pub cylinder: Option<usize>,
}

#[derive(Clone, Copy)]
enum ProbeAt { Cell(bool, usize), Node(bool, usize), Crank(usize), Transfer(usize) } // bool : cote echappement

#[derive(Clone, Copy)]
struct Venturi { end: usize, area: f64, share: f64 }

pub struct Network {
    intake: Graph,
    exhaust: Graph,
    in_bc: Vec<PortBc>,
    ex_bc: Vec<PortBc>,
    /// extremite (cote soupape) du conduit d'admission de chaque cylindre
    in_end: Vec<usize>,
    /// par soupape d'echappement : (cylindre, part de section, extremite)
    ex_port: Vec<(usize, f64, usize)>,
    ex_first: Vec<usize>,
    fuel: Vec<f64>,
    gams: GamTable,
    throats: Vec<Venturi>,
    probes: Vec<ProbeInfo>,
    probe_at: Vec<ProbeAt>,
    outlets: Vec<OutletInfo>,
    outlet_end: Vec<(bool, usize)>,
    layout: Vec<PipeView>,
    cells: usize,
    throttle: f64,
    leak: f64,
    intake_walls: Vec<(usize, f64)>,
    /// 2 temps : l'admission debouche dans le carter (vide en 4 temps) ; etat au debouche des transferts
    crank: Vec<CylBoundary>,
    transfer: Vec<ProbeState>,
    /// turbo et EGR : echanges entre les deux graphes (None = atmospherique, rien n'est calcule)
    pub air: Option<AirSystem>,
    /// diesel : pas d'etranglement de l'air
    unthrottled: bool,
}

/// Fuite d'air par defaut papillon ferme (fraction de la section).
pub const DEFAULT_IDLE_LEAK: f64 = 0.002;

fn check_segments(what: &str, segs: &[Segment]) -> Result<(), String> {
    if segs.is_empty() { return Err(format!("{what} : aucun segment défini.")); }
    for (k, s) in segs.iter().enumerate() {
        let k = k + 1;
        if !(s.length_mm >= 1.0 && s.length_mm <= 20_000.0) {
            return Err(format!("{what}, segment {k} : longueur {} mm hors limites (1 à 20000 mm).", s.length_mm));
        }
        for d in [s.d_in_mm, s.d_out_mm] {
            if !(d >= 5.0 && d <= 500.0) {
                return Err(format!("{what}, segment {k} : diamètre {d} mm hors limites (5 à 500 mm)."));
            }
        }
    }
    Ok(())
}
fn check_range(what: &str, v: f64, lo: f64, hi: f64, unit: &str) -> Result<(), String> {
    if v >= lo && v <= hi { Ok(()) } else { Err(format!("{what} : {v} {unit} hors limites ({lo} à {hi} {unit}).")) }
}
fn seg_m(segs: &[Segment]) -> Vec<(f64, f64, f64)> {
    segs.iter().map(|s| (s.length_mm * 1e-3, s.d_in_mm * 1e-3, s.d_out_mm * 1e-3)).collect()
}

/// Description d'un graphe avant construction, avec identites pour l'interface.
#[derive(Default)]
struct Draft { nodes: Vec<NodeSpec>, pipes: Vec<PipeSpec>, names: Vec<(String, String, Option<usize>)> }
impl Draft {
    fn node(&mut self, n: NodeSpec) -> usize { self.nodes.push(n); self.nodes.len() - 1 }
    fn pipe(&mut self, id: String, label: String, cyl: Option<usize>, p: PipeSpec) -> usize {
        self.pipes.push(p);
        self.names.push((id, label, cyl));
        self.pipes.len() - 1
    }
}

impl Network {
    pub fn new(cfg: &EngineConfig, dx_m: f64) -> Result<Network, String> {
        if !(dx_m > 0.0) { return Err("Finesse de maille invalide.".into()); }
        let dx = dx_m.clamp(0.004, 0.10);
        let ncyl = cfg.cylinders.len();
        if ncyl == 0 { return Err("Le moteur n'a aucun cylindre.".into()); }
        let (pa, ta) = (cfg.operating.ambient_pa, cfg.operating.ambient_k);
        check_range("Pression ambiante", pa, 20_000.0, 500_000.0, "Pa")?;
        check_range("Température ambiante", ta, 200.0, 400.0, "K")?;

        // ------------------------------------------------------ admission ---
        let ic = &cfg.intake;
        check_segments("Conduit d'admission", &ic.runner)?;
        if let Some(s) = &ic.snorkel { check_segments("Entrée d'air", std::slice::from_ref(s))?; }
        check_range("Diamètre de papillon", ic.throttle_d_mm, 5.0, 300.0, "mm")?;
        check_range("Volume du plénum", ic.plenum_l, 0.0, 200.0, "L")?;
        check_range("Volume de la boîte à air", ic.airbox_l, 0.0, 500.0, "L")?;
        let disp = cfg.displacement_m3();
        let mut d = Draft::default();
        let mut pr: Vec<(ProbeInfo, bool, bool, usize)> = Vec::new(); // (info, echappement, noeud?, indice)
        let probe = |id: String, label: String, ex: bool, kind: &'static str, cylinder: Option<usize>| ProbeInfo {
            id, label, family: if ex { "echappement" } else { "admission" }, kind, cylinder, order: 0,
        };
        let tw_in = ta + 15.0;
        let carb = if cfg.fueling.system == FuelSystem::Carburetor { cfg.fueling.carburetor.as_ref() } else { None };
        if let Some(c) = carb { check_range("Diamètre de venturi", c.venturi_mm, 3.0, 200.0, "mm")?; }
        // section de passage au col d'un papillon / carburateur
        let d_col = carb.map_or(ic.throttle_d_mm, |c| c.venturi_mm.min(ic.throttle_d_mm)) * 1e-3;
        let bell = NodeSpec::Mouth { k_in: 0.05 };
        let plain = |segments, from, to, tw: (f64, f64)| PipeSpec { segments, from, to, throttle_from: None, throttle_to: None, absorption: 0.0, t_wall: tw, k_loss: 0.0 };
        let n_thr = match ic.layout { IntakeLayout::IndividualThrottles => ncyl as f64, IntakeLayout::Plenum => ic.throttle_count.max(1) as f64 };

        // boite a air + entree d'air
        let boosted = cfg.turbo.as_ref();
        let need_box = boosted.is_some() || ic.airbox_l > 0.0 || (ic.snorkel.is_some() && ic.layout == IntakeLayout::IndividualThrottles);
        let mut mouth_pipes: Vec<(usize, String, String)> = Vec::new();
        let mut airbox = None;
        if need_box {
            let v = if ic.airbox_l > 0.0 { ic.airbox_l * 1e-3 } else { (0.5 * disp).max(5e-4) };
            let m = d.node(bell.clone());
            let b = d.node(NodeSpec::Chamber { volume: v, k_in: 0.05, t_wall: tw_in });
            let seg = ic.snorkel.clone().map(|s| seg_m(&[s])).unwrap_or_else(|| {
                let ds = ic.throttle_d_mm * 1e-3 * (0.5 * n_thr).max(1.0).sqrt();
                vec![(0.08, ds, ds)]
            });
            let mut p = plain(seg, m, b, (ta, ta));
            if ic.airbox_l > 0.0 { p.k_loss = K_FILTER; }
            let k = d.pipe("in:snorkel".into(), "Entrée d'air".into(), None, p);
            mouth_pipes.push((k, "in:mouth".into(), "Bouche d'admission".into()));
            pr.push((probe("in:snorkel".into(), "Entrée d'air".into(), false, "conduit", None), false, false, k));
            pr.push((probe("in:airbox".into(), "Boîte à air".into(), false, "chambre", None), false, true, b));
            airbox = Some(b);
        }
        // compresseur : boite a air -> volute (echange hors conduit) -> echangeur -> boite de suralimentation
        let mut cooler = None; // (conduit, nombre d'unites de transfert)
        let mut at_in = [0usize; 3]; // noeuds : entree compresseur, volute, plenum
        if let (Some(t), Some(b)) = (boosted, airbox) {
            let v = (t.intercooler_volume_l * 1e-3).max(0.6 * disp);
            let volute = d.node(NodeSpec::Chamber { volume: 0.25 * v, k_in: 0.05, t_wall: ta + 60.0 });
            let cooled = d.node(NodeSpec::Chamber { volume: 0.15 * v, k_in: 0.05, t_wall: tw_in });
            let len = 0.70f64;
            let dia = (4.0 * 0.6 * v / (PI * len)).sqrt().clamp(0.02, 0.45);
            let mut p = plain(vec![(len, dia, dia)], volute, cooled, (ta, ta));
            // la perte annoncee vaut au debit nominal du compresseur, a la densite d'air comprime (~1,9 kg/m3)
            let u = turbo::nominal_flow(t) / (1.9 * circle(dia));
            p.k_loss = (t.intercooler_drop_pa / (0.5 * 1.9 * u * u)).min(400.0);
            let k = d.pipe("in:cooler".into(), "Échangeur".into(), None, p);
            pr.push((probe("in:compressor".into(), "Sortie compresseur".into(), false, "chambre", None), false, true, volute));
            pr.push((probe("in:cooler".into(), "Échangeur".into(), false, "conduit", None), false, false, k));
            pr.push((probe("in:cooled".into(), "Sortie échangeur".into(), false, "chambre", None), false, true, cooled));
            // l'echange suit (|u| + 12 m/s) : l'efficacite annoncee vaut au debit nominal
            cooler = Some((k, -(1.0 - t.intercooler_efficiency).ln() * u / (u + 12.0)));
            at_in = [b, volute, cooled];
            airbox = Some(cooled);
        }
        let mut runner_from: Vec<usize> = Vec::new();
        let mut thr_pipe = None;
        match ic.layout {
            IntakeLayout::Plenum => {
                let v = if ic.plenum_l > 0.0 { ic.plenum_l * 1e-3 } else { 0.8 * disp };
                let pl = d.node(NodeSpec::Chamber { volume: v, k_in: 0.08, t_wall: tw_in + 10.0 });
                let a_col = n_thr * circle(d_col);
                let from = match airbox { Some(b) => b, None => d.node(bell.clone()) };
                let (seg, id, label) = match (&ic.snorkel, airbox) {
                    (Some(s), None) => (seg_m(std::slice::from_ref(s)), "in:snorkel", "Entrée d'air"),
                    _ => {
                        let dt = ic.throttle_d_mm * 1e-3 * n_thr.sqrt();
                        (vec![((1.2 * ic.throttle_d_mm * 1e-3).max(0.06), dt, dt)], "in:throttle", "Corps de papillon")
                    }
                };
                let mut p = plain(seg, from, pl, (ta, ta));
                p.throttle_to = Some(a_col);
                let k = d.pipe(id.into(), label.into(), None, p);
                if airbox.is_none() { mouth_pipes.push((k, "in:mouth".into(), "Bouche d'admission".into())); }
                pr.push((probe(id.into(), label.into(), false, "conduit", None), false, false, k));
                pr.push((probe("in:plenum".into(), "Plénum".into(), false, "chambre", None), false, true, pl));
                thr_pipe = Some(k);
                at_in[2] = pl;
                runner_from = vec![pl; ncyl];
            }
            IntakeLayout::IndividualThrottles => for _ in 0..ncyl {
                runner_from.push(match airbox { Some(b) => b, None => d.node(bell.clone()) });
            },
        }
        let mut runner_pipe = Vec::new();
        for i in 0..ncyl {
            let port = d.node(NodeSpec::Port(i));
            let mut p = plain(seg_m(&ic.runner), runner_from[i], port, (tw_in, tw_in + 55.0));
            if ic.layout == IntakeLayout::IndividualThrottles { p.throttle_from = Some(circle(d_col)); }
            let k = d.pipe(format!("in:runner:{i}"), format!("Conduit d'admission cyl {}", i + 1), Some(i), p);
            if ic.layout == IntakeLayout::IndividualThrottles && airbox.is_none() {
                mouth_pipes.push((k, format!("in:mouth:{i}"), format!("Bouche d'admission cyl {}", i + 1)));
            }
            pr.push((probe(format!("in:port:{i}"), format!("Soupape admission cyl {}", i + 1), false, "soupape", Some(i)), false, false, k));
            if cfg.is_two_stroke() {
                pr.push((probe(format!("cc:{i}"), format!("Carter-pompe cyl {}", i + 1), false, "carter", Some(i)), false, false, i));
                pr.push((probe(format!("tr:{i}"), format!("Transferts cyl {}", i + 1), false, "transfert", Some(i)), false, false, i));
            }
            runner_pipe.push(k);
        }
        // echange x1,6 : ecoulement pulse, usuellement 1,5 a 2 fois le tube en regime permanent
        let spec_in = GraphSpec { gamma: 1.40, darcy: 0.024, heat: 1.6, pipes: d.pipes, nodes: d.nodes };
        let names_in = d.names;
        let mut intake = Graph::new(&spec_in, dx, pa, ta);
        if let Some((k, ntu)) = cooler {
            // efficacite 1 - exp(-NTU) repartie sur la longueur du faisceau
            let g = &intake.pipes[k];
            for j in g.start..g.start + g.n { intake.grid.set_exchange(j, ntu / (g.n as f64 * g.dx)); }
        }

        // ---------------------------------------------------- echappement ---
        let ex = &cfg.exhaust;
        let mut d = Draft::default();
        let turbine = match boosted {
            Some(t) => Some(ex.nodes.iter().position(|n| n.id == t.turbine_node && n.kind != ExNodeKind::Outlet)
                .ok_or_else(|| format!("Turbo : nœud de turbine « {} » introuvable dans l'échappement.", t.turbine_node))?),
            None => None,
        };
        for (k, n) in ex.nodes.iter().enumerate() {
            if ex.nodes[..k].iter().any(|m| m.id == n.id) { return Err(format!("Échappement : le nœud « {} » est défini deux fois.", n.id)); }
            d.node(match &n.kind {
                // carter de turbine : le volume du noeud, ou a defaut celui d'un collecteur court
                ExNodeKind::Junction if turbine == Some(k) => NodeSpec::Chamber { volume: 0.25 * disp, k_in: 0.3, t_wall: 750.0 },
                ExNodeKind::Junction => NodeSpec::Junction,
                ExNodeKind::Chamber { volume_l } => {
                    check_range(&format!("Volume de la chambre « {} »", n.label), *volume_l, 0.01, 500.0, "L")?;
                    NodeSpec::Chamber { volume: volume_l * 1e-3, k_in: K_SILENCER, t_wall: 500.0 }
                }
                ExNodeKind::Outlet => NodeSpec::Mouth { k_in: 0.5 },
            });
        }
        let nn = ex.nodes.len();
        // les conduits qui partent du noeud de turbine partent en fait de sa sortie
        let turbine_out = turbine.map(|_| d.node(NodeSpec::Chamber { volume: 0.25 * disp, k_in: 0.2, t_wall: 620.0 }));
        let find = |id: &str| ex.nodes.iter().position(|n| n.id == id);
        let mut links: Vec<(Option<usize>, usize)> = Vec::new();
        for p in &ex.pipes {
            let what = format!("Échappement, conduit « {} »", p.label);
            check_segments(&what, &p.segments)?;
            check_range(&format!("{what}, absorption"), p.absorption, 0.0, 1.0, "")?;
            let to = find(&p.to).ok_or_else(|| format!("{what} : nœud d'arrivée « {} » inconnu.", p.to))?;
            let from = match &p.from {
                ExSource::Cylinder(c) if *c < ncyl => None,
                ExSource::Cylinder(c) => return Err(format!("{what} : le cylindre {} n'existe pas (moteur à {ncyl} cylindres).", c + 1)),
                ExSource::Node(id) => {
                    let f = find(id).ok_or_else(|| format!("{what} : nœud de départ « {id} » inconnu."))?;
                    if f == to { return Err(format!("{what} : relie le nœud « {id} » à lui-même.")); }
                    if ex.nodes[f].kind == ExNodeKind::Outlet { return Err(format!("{what} : ne peut pas partir d'une sortie à l'air libre (« {id} »).")); }
                    Some(f)
                }
            };
            links.push((from, to));
        }
        for (k, n) in ex.nodes.iter().enumerate() {
            if !links.iter().any(|l| l.0 == Some(k) || l.1 == k) {
                return Err(format!("Échappement : le nœud « {} » n'est relié à aucun conduit.", n.label));
            }
        }
        // noeuds d'ou l'on peut atteindre une sortie
        let mut ok: Vec<bool> = ex.nodes.iter().map(|n| n.kind == ExNodeKind::Outlet).collect();
        // distance (m) depuis la soupape la plus proche
        let mut dist = vec![f64::INFINITY; nn];
        let plen: Vec<f64> = ex.pipes.iter().map(|p| p.segments.iter().map(|s| s.length_mm * 1e-3).sum()).collect();
        for _ in 0..nn + 1 {
            for (l, &len) in links.iter().zip(&plen) {
                match l.0 {
                    None => dist[l.1] = dist[l.1].min(len),
                    Some(f) => {
                        let o = ok[f] || ok[l.1];
                        ok[f] = o; ok[l.1] = o;
                        dist[l.1] = dist[l.1].min(dist[f] + len);
                        dist[f] = dist[f].min(dist[l.1] + len);
                    }
                }
            }
        }
        for i in 0..ncyl {
            let mut any = false;
            for (p, l) in ex.pipes.iter().zip(&links) {
                if p.from == ExSource::Cylinder(i) {
                    any = true;
                    if !ok[l.1] { return Err(format!("Échappement : aucune sortie à l'air libre n'est atteignable depuis le cylindre {}.", i + 1)); }
                }
            }
            if !any { return Err(format!("Échappement : le cylindre {} n'est relié à aucun conduit.", i + 1)); }
        }
        let tw = |x: f64| 580.0 + 320.0 * (-if x.is_finite() { x } else { 2.0 } / 0.9).exp();
        let area_of = |k: usize| circle(ex.pipes[k].segments[0].d_in_mm * 1e-3);
        let mut ex_port: Vec<(usize, f64, usize)> = Vec::new();
        for (k, p) in ex.pipes.iter().enumerate() {
            let to = links[k].1;
            let (from, x0, cyl) = match (&p.from, links[k].0) {
                (_, Some(f)) => (if turbine == Some(f) { turbine_out.unwrap_or(f) } else { f }, dist[f], None),
                (ExSource::Cylinder(c), _) => {
                    let tot: f64 = (0..ex.pipes.len()).filter(|&j| ex.pipes[j].from == ExSource::Cylinder(*c)).map(area_of).sum();
                    ex_port.push((*c, area_of(k) / tot, k));
                    (d.node(NodeSpec::Port(ex_port.len() - 1)), 0.0, Some(*c))
                }
                _ => unreachable!(),
            };
            let mut s = plain(seg_m(&p.segments), from, to, (tw(x0), tw(dist[to])));
            s.absorption = p.absorption;
            d.pipe(format!("ex:pipe:{}", p.id), p.label.clone(), cyl, s);
        }
        // Darcy 0,028 (tube acier) + coudes reels, ~1 coude K = 0,2 par 0,5 m : 0,040
        let spec_ex = GraphSpec { gamma: 1.33, darcy: 0.040, heat: 1.6, pipes: d.pipes, nodes: d.nodes };
        let names_ex = d.names;
        let exhaust = Graph::new(&spec_ex, dx, pa, ta);

        // sondes d'echappement, triees par distance a la soupape
        let mut ex_first = vec![usize::MAX; ncyl];
        for q in &ex_port { if ex_first[q.0] == usize::MAX { ex_first[q.0] = exhaust.pipes[q.2].ends[0]; } }
        for i in 0..ncyl {
            let k = ex_port.iter().find(|q| q.0 == i).unwrap().2;
            pr.push((probe(format!("ex:port:{i}"), format!("Soupape échappement cyl {}", i + 1), true, "soupape", Some(i)), true, false, k));
        }
        let mut later: Vec<(f64, (ProbeInfo, bool, bool, usize))> = Vec::new();
        for (k, p) in ex.pipes.iter().enumerate() {
            if let Some(f) = links[k].0 {
                let x = dist[f].min(dist[links[k].1]) + 0.5 * plen[k];
                later.push((x, (probe(format!("ex:pipe:{}", p.id), p.label.clone(), true, "conduit", None), true, false, k)));
            }
        }
        for (k, n) in ex.nodes.iter().enumerate() {
            let (kind, is_node, idx) = match n.kind {
                ExNodeKind::Junction => ("liaison", true, k),
                ExNodeKind::Chamber { .. } => ("chambre", true, k),
                ExNodeKind::Outlet => ("sortie", false, links.iter().position(|l| l.1 == k).unwrap()),
            };
            later.push((dist[k], (probe(format!("ex:node:{}", n.id), n.label.clone(), true, kind, None), true, is_node, idx)));
        }
        if let (Some(k), Some(o)) = (turbine, turbine_out) {
            later.push((dist[k] + 1e-6, (probe("ex:turbine-out".into(), "Sortie turbine".into(), true, "chambre", None), true, true, o)));
        }
        later.sort_by(|a, b| a.0.total_cmp(&b.0));
        pr.extend(later.into_iter().map(|x| x.1));
        // bouches d'admission en tete
        let mut head: Vec<_> = mouth_pipes.iter().enumerate()
            .map(|(i, (k, id, label))| {
                let cyl = if mouth_pipes.len() > 1 { Some(i) } else { None };
                (probe(id.clone(), label.clone(), false, "bouche", cyl), false, false, *k)
            }).collect();
        head.append(&mut pr);

        let (mut probes, mut probe_at) = (Vec::new(), Vec::new());
        for (i, (mut info, is_ex, node, k)) in head.into_iter().enumerate() {
            info.order = i as u32;
            probe_at.push(if info.kind == "carter" { ProbeAt::Crank(k) } else if info.kind == "transfert" { ProbeAt::Transfer(k) } else if node { ProbeAt::Node(is_ex, k) } else {
                let g = &(if is_ex { &exhaust } else { &intake }).pipes[k];
                let off = match (info.kind, is_ex) {
                    ("bouche", _) => 0,
                    ("soupape", false) | ("sortie", _) => g.n - 1,
                    ("soupape", true) => 0,
                    _ => g.n / 2,
                };
                ProbeAt::Cell(is_ex, g.start + off)
            });
            probes.push(info);
        }

        // sorties
        let (mut outlets, mut outlet_end) = (Vec::new(), Vec::new());
        for (k, l) in links.iter().enumerate() {
            let n = &ex.nodes[l.1];
            if n.kind != ExNodeKind::Outlet { continue; }
            let many = links.iter().filter(|m| m.1 == l.1).count() > 1;
            let e = exhaust.pipes[k].ends[1];
            let a = exhaust.ends[e].area;
            outlets.push(OutletInfo {
                id: if many { format!("ex:out:{}:{}", n.id, ex.pipes[k].id) } else { format!("ex:out:{}", n.id) },
                label: if many { format!("{} ({})", n.label, ex.pipes[k].label) } else { n.label.clone() },
                family: "echappement", area_m2: a, diameter_m: (4.0 * a / PI).sqrt(),
            });
            outlet_end.push((true, e));
        }
        for (k, id, label) in &mouth_pipes {
            let e = intake.pipes[*k].ends[0];
            let a = intake.ends[e].area;
            outlets.push(OutletInfo { id: id.clone(), label: label.clone(), family: "admission", area_m2: a, diameter_m: (4.0 * a / PI).sqrt() });
            outlet_end.push((false, e));
        }

        // affichage
        let mut layout = Vec::new();
        let mut cells = 0;
        for (g, names, family) in [(&intake, &names_in, "admission"), (&exhaust, &names_ex, "echappement")] {
            for (p, n) in g.pipes.iter().zip(names) {
                layout.push(PipeView { id: n.0.clone(), label: n.1.clone(), family, start: cells, count: p.n, dx_m: p.dx, cylinder: n.2 });
                cells += p.n;
            }
        }
        let n_ven = carb.map_or(n_thr, |c| if ic.layout == IntakeLayout::Plenum { c.count.max(1) as f64 } else { n_thr });
        let throats = (0..ncyl).map(|i| match thr_pipe {
            Some(k) => Venturi { end: intake.pipes[k].ends[1], area: circle(d_col), share: 1.0 / n_ven },
            None => Venturi { end: intake.pipes[runner_pipe[i]].ends[0], area: circle(d_col), share: 1.0 },
        }).collect();
        let mut intake_walls = Vec::new();
        for (p, g) in spec_in.pipes.iter().zip(&intake.pipes) {
            for j in 0..g.n {
                let x = (j as f64 + 0.5) / g.n as f64;
                intake_walls.push((g.start + j, p.t_wall.0 + (p.t_wall.1 - p.t_wall.0) * x - ta));
            }
        }
        let bc = PortBc { res: Reservoir { p: pa, t: ta, yb: 0.0, yf: 0.0, gam: Gam::new(1.35, R_GAS) }, ae: 0.0 };
        let in_end = runner_pipe.iter().map(|&k| intake.pipes[k].ends[1]).collect();
        let ex_port: Vec<_> = ex_port.iter().map(|q| (q.0, q.1, exhaust.pipes[q.2].ends[0])).collect();
        let mut net = Network {
            in_bc: vec![bc; ncyl], ex_bc: vec![bc; ex_port.len()], intake, exhaust, in_end, ex_port, ex_first,
            fuel: vec![0.0; ncyl], gams: GamTable::new(), throats, probes, probe_at, outlets, outlet_end, layout, cells,
            crank: if cfg.is_two_stroke() { vec![CylBoundary { p: pa, t: ta, gamma: 1.4, r: R_GAS, ..Default::default() }; ncyl] } else { Vec::new() },
            transfer: if cfg.is_two_stroke() { vec![ProbeState { p: pa, t: ta, ..Default::default() }; ncyl] } else { Vec::new() },
            throttle: 1.0, leak: DEFAULT_IDLE_LEAK, intake_walls, air: None, unthrottled: cfg.ignition_kind == IgnitionKind::Compression,
        };
        if let (Some(t), Some(k), Some(o)) = (boosted, turbine, turbine_out) {
            let at = Nodes { inlet: net.intake.chamber_of(at_in[0]), volute: net.intake.chamber_of(at_in[1]), plenum: net.intake.chamber_of(at_in[2]),
                             turbine: net.exhaust.chamber_of(k), outlet: net.exhaust.chamber_of(o) };
            let egr = cfg.fueling.diesel.as_ref().filter(|_| cfg.ignition_kind == IgnitionKind::Compression)
                .and_then(|x| x.egr_map.as_ref()).map(|_| Egr::new(disp));
            net.air = Some(AirSystem { turbo: Some(Turbo::new(cfg, t)), egr, at });
        }
        net.set_throttle(1.0);
        Ok(net)
    }

    /// Ouverture 0..1 = fraction de la section du papillon.
    pub fn set_throttle(&mut self, open: f64) {
        self.throttle = if open.is_finite() { open.clamp(0.0, 1.0) } else { 0.0 };
        if self.unthrottled { self.throttle = 1.0; }
        self.intake.set_throttle(self.leak + (1.0 - self.leak) * self.throttle);
    }
    /// Fuite papillon ferme, en fraction de la section (defaut `DEFAULT_IDLE_LEAK`).
    pub fn set_idle_leak(&mut self, fraction: f64) {
        self.leak = fraction.clamp(1e-5, 0.5);
        self.set_throttle(self.throttle);
    }
    pub fn set_ambient(&mut self, p: f64, t: f64) {
        self.intake.set_ambient(p, t);
        self.exhaust.set_ambient(p, t);
        for &(i, d) in &self.intake_walls { self.intake.grid.set_wall(i, t + d); }
    }

    /// Carburant vapeur (kg/s) dans la cellule contre la soupape du cylindre i, consomme par le PROCHAIN
    /// `step` seulement ; plusieurs appels avant un meme pas se cumulent.
    pub fn add_fuel(&mut self, i: usize, mdot_vapour: f64) {
        if mdot_vapour > 0.0 && mdot_vapour.is_finite() { self.fuel[i] += mdot_vapour; }
    }

    /// 2 temps : etat du carter i (section d'admission comprise) et au debouche de ses transferts.
    pub fn set_crankcase(&mut self, i: usize, c: CylBoundary, transfer: ProbeState) {
        if let (Some(a), Some(b)) = (self.crank.get_mut(i), self.transfer.get_mut(i)) { *a = c; *b = transfer; }
    }

    pub fn step(&mut self, dt: f64, cyl: &[CylBoundary], out: &mut [CylFlows]) {
        for (i, f) in self.fuel.iter_mut().enumerate() {
            if *f > 0.0 {
                self.intake.grid.add_fuel(self.intake.ends[self.in_end[i]].cell, *f * dt);
                *f = 0.0;
            }
        }
        let gams = &self.gams;
        let bc = |c: &CylBoundary, a: f64, b: &mut PortBc| {
            b.ae = a;
            if a > 0.0 {
                b.res = Reservoir { p: c.p.max(1000.0), t: c.t.clamp(150.0, 4000.0), yb: c.yb, yf: c.yf,
                                    gam: gams.at(c.gamma, c.r.max(100.0)) };
            }
        };
        if self.crank.is_empty() { for (c, b) in cyl.iter().zip(&mut self.in_bc) { bc(c, c.area_in, b); } }
        else { for (c, b) in self.crank.iter().zip(&mut self.in_bc) { bc(c, c.area_in, b); } }
        for (q, b) in self.ex_port.iter().zip(&mut self.ex_bc) { bc(&cyl[q.0], cyl[q.0].area_ex * q.1, b); }
        if let Some(a) = &mut self.air { a.step(dt, &mut self.intake, &mut self.exhaust); }
        self.intake.step(dt, &self.in_bc);
        self.exhaust.step(dt, &self.ex_bc);
        for (i, o) in out.iter_mut().enumerate().take(self.in_end.len()) {
            o.intake = self.intake.port_flow(self.in_end[i]);
            o.exhaust = self.exhaust.port_flow(self.ex_first[i]);
        }
        if self.ex_port.len() > self.in_end.len() {
            // plusieurs conduits par cylindre : cumul, composition ponderee par la part dominante
            for (i, o) in out.iter_mut().enumerate().take(self.in_end.len()) {
                let net: f64 = self.ex_port.iter().filter(|q| q.0 == i).map(|q| self.exhaust.bank.mean_mdot(self.exhaust.bank.slot[q.2])).sum();
                let (mut m, mut t, mut b, mut f) = (0.0, 0.0, 0.0, 0.0);
                for q in self.ex_port.iter().filter(|q| q.0 == i) {
                    let x = self.exhaust.port_flow(q.2);
                    if x.mdot * net > 0.0 { m += x.mdot; t += x.mdot * x.t0; b += x.mdot * x.yb; f += x.mdot * x.yf; }
                }
                if m != 0.0 { o.exhaust = PortFlow { mdot: net, t0: t / m, yb: b / m, yf: f / m }; }
                else { o.exhaust.mdot = 0.0; }
            }
        }
    }

    /// Col (venturi du carburateur, sinon papillon) alimentant le cylindre i. `mdot` : debit d'UN col,
    /// positif vers le moteur ; avec un plenum, ce col est partage par plusieurs cylindres.
    pub fn throat(&self, i: usize) -> ThroatState {
        let v = &self.throats[i];
        let e = &self.intake.ends[v.end];
        // amont du col : reservoir si le col est a l'entree du conduit, conduit sinon
        let mdot = self.intake.bank.mean_mdot(self.intake.bank.slot[v.end]) * e.sign * v.share;
        let (p0, t0) = if e.sign < 0.0 {
            match e.kind { Kind::Chamber(c) => (self.intake.chambers[c].res.p, self.intake.chambers[c].res.t), _ => (self.intake.amb.p, self.intake.amb.t) }
        } else { let s = self.intake.sol(v.end); (s.p + 0.5 * s.rho * s.v * s.v, s.t0) };
        let r0 = p0 / (R_GAS * t0);
        let area = v.area * (self.leak + (1.0 - self.leak) * self.throttle).max(0.05);
        let umax = (1.4 * R_GAS * t0 / 1.2).sqrt();
        let mut rho = r0;
        let mut u = 0.0;
        for _ in 0..4 {
            u = (mdot / (rho * area)).clamp(-umax, umax);
            rho = r0 * (1.0 - 0.2 * u * u / (1.4 * R_GAS * t0)).powf(2.5).max(0.5);
        }
        ThroatState { mdot, p: p0 * (rho / r0).powf(1.4), rho, u }
    }

    /// (admission, echappement) dans la cellule au droit des soupapes du cylindre i.
    pub fn port_state(&self, i: usize) -> (ProbeState, ProbeState) {
        (self.intake.cell_probe(self.intake.ends[self.in_end[i]].cell),
         self.exhaust.cell_probe(self.exhaust.ends[self.ex_first[i]].cell))
    }
    /// Pression du plenum (ou du volume qui alimente les conduits) d'un moteur suralimente, Pa.
    pub fn boost_pa(&self) -> Option<f64> { self.air.as_ref().map(|a| self.intake.chambers[a.at.plenum].res.p) }
    /// Debit d'EGR (kg/s), lisse.
    pub fn egr_flow(&self) -> f64 { self.air.as_ref().and_then(|a| a.egr.as_ref()).map_or(0.0, |e| e.flow()) }
    pub fn turbo(&self) -> Option<&Turbo> { self.air.as_ref().and_then(|a| a.turbo.as_ref()) }
    pub fn probes(&self) -> &[ProbeInfo] { &self.probes }
    pub fn read_probes(&self, out: &mut [ProbeState]) {
        for (o, at) in out.iter_mut().zip(&self.probe_at) {
            let side = |ex: bool| if ex { &self.exhaust } else { &self.intake };
            *o = match *at { ProbeAt::Cell(x, i) => side(x).cell_probe(i), ProbeAt::Node(x, n) => side(x).node_probe(n),
                          ProbeAt::Crank(i) => { let c = &self.crank[i]; ProbeState { p: c.p, t: c.t, u: 0.0, yb: c.yb } }
                          ProbeAt::Transfer(i) => self.transfer[i] };
        }
    }
    pub fn outlets(&self) -> &[OutletInfo] { &self.outlets }
    pub fn outlet_flow(&self, k: usize) -> OutletFlow {
        let (x, e) = self.outlet_end[k];
        let g = &(if x { &self.exhaust } else { &self.intake }).bank;
        let (mdot, (u, rho, t)) = (g.mean_mdot(g.slot[e]), g.mean_face(g.slot[e]));
        OutletFlow { mdot, u, rho, t }
    }
    pub fn pipe_layout(&self) -> &[PipeView] { &self.layout }
    pub fn cell_count(&self) -> usize { self.cells }
    /// Pression de chaque cellule (bar), rangee selon `pipe_layout`.
    pub fn write_pressure(&self, out: &mut [f32]) {
        let mut k = 0;
        for g in [&self.intake, &self.exhaust] {
            for p in &g.pipes {
                for &x in &g.grid.pressure()[p.start..p.start + p.n] {
                    if k < out.len() { out[k] = x * 1e-5; k += 1; }
                }
            }
        }
    }
    /// Sous-cycles courants (admission, echappement).
    pub fn substeps(&self) -> (u32, u32) { (self.intake.substeps, self.exhaust.substeps) }
    /// Bilan (masse, energie, masse brulee) admission puis echappement.
    pub fn totals(&self) -> [(f64, f64, f64); 2] { [self.intake.totals(), self.exhaust.totals()] }
}
