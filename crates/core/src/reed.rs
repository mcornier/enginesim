//! Admission dans le carter d'un 2 temps : clapets dynamiques, jupe de piston ou distributeur rotatif.
//!
//! Clapet : poutre encastree reduite a son premier mode (deplacement en bout `x`),
//!     x'' + 2 z w x' + w^2 x = G dp / (rho e),   w = 3,516 e / L^2 sqrt(E / 12 rho),   G = 1,566
//! (G : participation modale d'une pression uniforme). Butee et siege rendent une partie de la vitesse.
//! Materiau : verre-epoxy, le plus courant sur les moteurs de serie (acier : 5 fois plus raide a epaisseur egale).
use crate::config::Induction;
use crate::kinematics::Kinematics;
use crate::twostroke::PortWindow;

const E_REED: f64 = 21.5e9;
const RHO_REED: f64 = 1850.0;
const DAMPING: f64 = 0.06;
const RESTITUTION: f64 = 0.25;
const MODAL: f64 = 1.566;
/// Aire balayee par la deformee du premier mode / (L x) : passage sur chaque cote de la lame.
const SIDE: f64 = 0.39;
/// Section des fenetres de la boite a clapets / surface des lames.
const BLOCK: f64 = 0.60;
/// La pression sur la lame baisse quand elle s'ecarte du siege (fraction restante, grande ouverture).
const OPEN_LOAD: f64 = 0.55;
const CD_REED: f64 = 0.70;
const CD_PORT: f64 = 0.70;

#[derive(Clone, Debug)]
pub struct Reed { n: f64, w: f64, len: f64, omega: f64, load: f64, stop: f64, pub x: f64, v: f64 }

impl Reed {
    pub fn new(petals: u32, width_mm: f64, length_mm: f64, thickness_mm: f64, max_lift_mm: f64) -> Reed {
        let (w, l, e) = (width_mm * 1e-3, length_mm * 1e-3, thickness_mm * 1e-3);
        Reed { n: petals as f64, w, len: l, omega: 3.516 * e / (l * l) * (E_REED / (12.0 * RHO_REED)).sqrt(),
               load: MODAL / (RHO_REED * e), stop: max_lift_mm * 1e-3, x: 0.0, v: 0.0 }
    }
    pub fn frequency_hz(&self) -> f64 { self.omega / (2.0 * std::f64::consts::PI) }
    /// `dp` = pression du conduit - pression du carter (Pa).
    pub fn step(&mut self, dt: f64, dp: f64) {
        let n = (dt * self.omega / 0.05).ceil().clamp(1.0, 20.0);
        let h = dt / n;
        for _ in 0..n as usize {
            let f = 1.0 - (1.0 - OPEN_LOAD) * (self.x / self.stop).clamp(0.0, 1.0);
            let a = self.load * dp * f - self.omega * (self.omega * self.x + 2.0 * DAMPING * self.v);
            self.v += a * h;
            self.x += self.v * h;
            if self.x <= 0.0 { self.x = 0.0; self.v = (-RESTITUTION * self.v).max(0.0); if self.v < 0.05 { self.v = 0.0; } }
            else if self.x >= self.stop { self.x = self.stop; self.v = (-RESTITUTION * self.v).min(0.0); }
        }
    }
    /// Section efficace Cd A (m2).
    pub fn area(&self) -> f64 {
        if self.x < 5e-6 { return 0.0; }
        let c = self.n * self.x * (self.w + 2.0 * SIDE * self.len * 0.5); // cotes en partie masques par la lame voisine
        let b = self.n * BLOCK * self.w * self.len;
        CD_REED * c * b / (c * c + b * b).sqrt()
    }
}

#[derive(Clone, Debug)]
pub enum Inlet {
    Reed(Reed),
    /// Lumiere decouverte par le bas de la jupe : hauteur = course restante au-dessus de l'angle d'ouverture.
    Skirt { port: PortWindow, x_open: f64 },
    Rotary { open: f64, close: f64, area: f64 },
}

impl Inlet {
    pub fn new(i: &Induction, kin: &Kinematics) -> Inlet {
        match *i {
            Induction::Reed { petals, width_mm, length_mm, thickness_mm, max_lift_mm } => Inlet::Reed(Reed::new(petals, width_mm, length_mm, thickness_mm, max_lift_mm)),
            Induction::PistonPort { duration_deg, width_mm } => {
                let x = kin.piston_x(0.5 * duration_deg);
                Inlet::Skirt { port: PortWindow::new(width_mm * 1e-3, x, 1), x_open: x }
            }
            Induction::RotaryValve { open_deg, close_deg, area_mm2 } => Inlet::Rotary { open: open_deg, close: close_deg, area: area_mm2 * 1e-6 },
        }
    }
    pub fn step(&mut self, dt: f64, dp: f64) { if let Inlet::Reed(r) = self { r.step(dt, dp); } }
    /// `phi` : deg apres PMH, dans [-180, 180[ ; `x` : descente du piston.
    pub fn area(&self, phi: f64, x: f64) -> f64 {
        match self {
            Inlet::Reed(r) => r.area(),
            Inlet::Skirt { port, x_open } => CD_PORT * port.section(x_open - x, 1.0),
            Inlet::Rotary { open, close, area } => {
                // decoupe du disque : la fenetre se decouvre sur ~35 deg de rotation
                const RAMP: f64 = 35.0;
                let r = ((phi + open).rem_euclid(360.0)).min((close - phi).rem_euclid(360.0));
                if (phi + open).rem_euclid(360.0) > open + close { return 0.0; }
                CD_PORT * area * (r / RAMP).min(1.0)
            }
        }
    }
    /// Levee de clapet (mm) ; 0 pour les autres systemes.
    pub fn lift_mm(&self) -> f64 { if let Inlet::Reed(r) = self { r.x * 1e3 } else { 0.0 } }
}
