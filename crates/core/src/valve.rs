//! Soupapes : loi de levee lisse (C2), section efficace Cd*A.
//!
//! Angles locaux du cylindre : 0 = PMH croisement, 180 = PMB, 360 = PMH combustion, 540 = PMB.
//! Loi normalisee s(x) = (1 - |x|^2.5)^3, x = (theta - centre)/demi-duree totale ; s, s', s''
//! s'annulent aux extremites (pas de choc au siege). La duree totale est deduite pour que la levee
//! vaille `ref_lift_mm` exactement aux angles donnes.
use crate::config::ValveSet;
use std::f64::consts::PI;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValveKind { Intake, Exhaust }

/// Diametre de col / diametre de tete et diametre de queue / tete (ordres de grandeur usuels).
const THROAT_RATIO: f64 = 0.87;
const STEM_RATIO: f64 = 0.18;

#[derive(Clone, Debug)]
pub struct Valve {
    pub kind: ValveKind,
    d: f64,
    lift: f64,
    /// centre et demi-duree totale (siege a siege), deg
    centre: f64,
    half: f64,
    open_ref: f64,
    close_ref: f64,
    a_throat: f64,
    k: f64, // nombre * qualite
    phaser: Vec<[f64; 2]>,
    lift_curve: Vec<[f64; 2]>,
}

/// Interpolation lineaire bornee d'une courbe (x croissant) ; `default` si vide.
pub fn curve(c: &[[f64; 2]], x: f64, default: f64) -> f64 {
    match c {
        [] => default,
        [a] => a[1],
        _ => {
            if x <= c[0][0] { return c[0][1]; }
            for w in c.windows(2) {
                if x < w[1][0] {
                    return w[0][1] + (w[1][1] - w[0][1]) * (x - w[0][0]) / (w[1][0] - w[0][0]).max(1e-9);
                }
            }
            c[c.len() - 1][1]
        }
    }
}

/// Ramene un ecart angulaire dans [-360, 360).
#[inline]
pub fn wrap(mut d: f64) -> f64 {
    while d >= 360.0 { d -= 720.0 }
    while d < -360.0 { d += 720.0 }
    d
}

/// Coefficient de decharge (reference : min lisse rideau/col) en fonction de L/D.
/// Donne un debit rapporte a la tete de soupape ~0,28 / 0,50 / 0,57 / 0,61 a L/D = 0,1 / 0,2 / 0,25 / 0,3,
/// valeurs typiques d'un banc de soufflerie de culasse 4 soupapes.
#[inline]
pub fn discharge_coefficient(ld: f64, kind: ValveKind) -> f64 {
    let x = ((ld - 0.06) / 0.26).clamp(0.0, 1.0);
    let s = x * x * (3.0 - 2.0 * x);
    match kind {
        ValveKind::Intake => 0.69 + 0.18 * s,
        ValveKind::Exhaust => 0.71 + 0.15 * s,
    }
}

impl Valve {
    pub fn new(s: &ValveSet, kind: ValveKind) -> Self {
        let (o, c) = match kind {
            ValveKind::Intake => (-s.open_deg, 180.0 + s.close_deg),
            ValveKind::Exhaust => (540.0 - s.open_deg, 720.0 + s.close_deg),
        };
        let d = s.diameter_mm * 1e-3;
        let lift = (s.lift_mm * 1e-3).max(1e-5);
        let r = (s.ref_lift_mm / s.lift_mm.max(1e-2)).clamp(0.0, 0.6);
        let xref = (1.0 - r.cbrt()).powf(0.4);
        Valve {
            kind, d, lift,
            centre: 0.5 * (o + c),
            half: (0.5 * (c - o) / xref).clamp(10.0, 355.0),
            open_ref: o,
            close_ref: c,
            a_throat: PI / 4.0 * d * d * (THROAT_RATIO * THROAT_RATIO - STEM_RATIO * STEM_RATIO),
            k: s.count as f64 * s.flow_quality,
            phaser: s.phaser.clone(),
            lift_curve: s.lift_curve.clone(),
        }
    }
    /// Angle d'ouverture a la levee de reference, dephaseur compris (peut etre < 0).
    pub fn open_angle(&self, rpm: f64) -> f64 { self.open_ref - curve(&self.phaser, rpm, 0.0) }
    pub fn close_angle(&self, rpm: f64) -> f64 { self.close_ref - curve(&self.phaser, rpm, 0.0) }

    /// Levee (m).
    #[inline]
    pub fn lift(&self, theta: f64, rpm: f64) -> f64 {
        let x = wrap(theta - self.centre + curve(&self.phaser, rpm, 0.0)).abs() / self.half;
        if x >= 1.0 { return 0.0; }
        let q = 1.0 - x * x * x.sqrt();
        self.lift * curve(&self.lift_curve, rpm, 1.0) * q * q * q
    }
    /// Section efficace totale Cd*A de toutes les soupapes de ce type (m2).
    #[inline]
    pub fn area(&self, theta: f64, rpm: f64) -> f64 {
        let l = self.lift(theta, rpm);
        // < 5 um : ferme (evite un debit de fuite numerique permanent)
        if l < 5e-6 { return 0.0; }
        let c = PI * self.d * l;
        let t = self.a_throat;
        let (c2, t2) = (c * c, t * t);
        // minimum lisse (norme -4) : rideau a faible levee, col a forte levee
        let a = c * t / (c2 * c2 + t2 * t2).sqrt().sqrt();
        self.k * a * discharge_coefficient(l / self.d, self.kind)
    }
}
