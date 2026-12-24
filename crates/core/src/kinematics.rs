//! Attelage bielle-manivelle exact, avec desaxage.
//!
//! Conventions :
//! - `theta` = theta_local en DEGRES : 0 = PMH croisement, 360 = PMH combustion, periode 720
//!   (la cinematique a une periode de 360).
//! - Les derivees sont par RADIAN de vilebrequin (SI).
//! - `x` = descente du piston depuis le PMH (m, >= 0).
//!
//! Desaxage `e` (Bank.axis_offset_mm) : le PMH reel a lieu quand maneton et bielle sont alignes,
//! soit a un angle vilebrequin phi_tdc = asin(e / (l + r)) par rapport a l'axe du cylindre.
//! theta_local = 0 designe ce PMH REEL (les calages et l'avance sont mesures depuis le PMH reel,
//! comme sur un moteur). L'angle geometrique du maneton par rapport a l'axe cylindre est donc
//! `theta_local + tdc_shift_deg()` (a utiliser pour le dessin).
//! Le rayon de maneton r est calcule pour que la course reelle soit exactement `stroke_mm`
//! (r < course/2 si desaxe) : cylindree et rapport volumetrique sont exacts.
use crate::config::EngineConfig;
use std::f64::consts::PI;

#[derive(Clone, Copy, Debug)]
pub struct Kinematics {
    r: f64,
    l: f64,
    e: f64,
    area: f64,
    stroke: f64,
    vc: f64,
    phi_tdc: f64,
    y_tdc: f64,
}

/// Etat cinematique a un angle donne (derivees par radian).
#[derive(Clone, Copy, Debug, Default)]
pub struct PistonState {
    pub x: f64,
    pub dx: f64,
    pub ddx: f64,
}

impl Kinematics {
    /// Les cotes non physiques sont bornees (bielle > rayon + desaxage, rapport > 1).
    pub fn new(cfg: &EngineConfig, i: usize) -> Kinematics {
        let bank = cfg.cylinders.get(i).map(|c| c.bank).unwrap_or(0);
        let e = cfg.banks.get(bank).map(|b| b.axis_offset_mm).unwrap_or(0.0);
        Self::from_dims(cfg.bore_mm, cfg.stroke_mm, cfg.rod_length_mm, e, cfg.compression_ratio)
    }

    pub fn from_dims(bore_mm: f64, stroke_mm: f64, rod_mm: f64, offset_mm: f64, cr: f64) -> Kinematics {
        let s = stroke_mm.max(1.0) * 1e-3;
        let b = bore_mm.max(1.0) * 1e-3;
        let l = (rod_mm * 1e-3).max(0.55 * s);
        let lim = (l - 0.52 * s).max(0.0);
        let e = (offset_mm * 1e-3).clamp(-lim, lim);
        let r = 0.5 * s * ((4.0 * (l * l - e * e) - s * s) / (4.0 * l * l - s * s)).max(0.0).sqrt();
        let area = PI / 4.0 * b * b;
        let vc = area * s / (cr.max(1.5) - 1.0);
        let phi_tdc = (e / (l + r)).asin();
        let y_tdc = ((l + r) * (l + r) - e * e).sqrt();
        Kinematics { r, l, e, area, stroke: s, vc, phi_tdc, y_tdc }
    }

    #[inline]
    pub fn state(&self, theta: f64) -> PistonState {
        let (sn, cs) = (theta.to_radians() + self.phi_tdc).sin_cos();
        let u = self.r * sn - self.e;
        let du = self.r * cs;
        let q = (self.l * self.l - u * u).sqrt();
        let y = self.r * cs + q;
        let dy = -self.r * sn - u * du / q;
        let ddy = -self.r * cs - (du * du - u * self.r * sn) / q - (u * du) * (u * du) / (q * q * q);
        PistonState { x: self.y_tdc - y, dx: -dy, ddx: -ddy }
    }

    /// Volume du cylindre (m3).
    #[inline]
    pub fn volume(&self, theta: f64) -> f64 { self.vc + self.area * self.state(theta).x }
    /// dV/dtheta (m3/rad).
    #[inline]
    pub fn dvdtheta(&self, theta: f64) -> f64 { self.area * self.state(theta).dx }
    /// Descente depuis le PMH (m).
    #[inline]
    pub fn piston_x(&self, theta: f64) -> f64 { self.state(theta).x }
    /// Vitesse (m/s, + vers le PMB) pour omega en rad/s.
    #[inline]
    pub fn piston_velocity(&self, theta: f64, omega: f64) -> f64 { self.state(theta).dx * omega }
    /// Acceleration (m/s2, + vers le PMB) a regime constant.
    #[inline]
    pub fn piston_acceleration(&self, theta: f64, omega: f64) -> f64 { self.state(theta).ddx * omega * omega }
    /// Distance axe vilebrequin -> axe de piston, le long du cylindre (m).
    #[inline]
    pub fn pin_height(&self, theta: f64) -> f64 { self.y_tdc - self.state(theta).x }
    /// Inclinaison de la bielle par rapport a l'axe du cylindre (rad).
    #[inline]
    pub fn rod_angle(&self, theta: f64) -> f64 {
        ((self.r * (theta.to_radians() + self.phi_tdc).sin() - self.e) / self.l).asin()
    }
    /// theta_local (deg, dans [0,360[) du PMB reel.
    pub fn bdc_theta_deg(&self) -> f64 {
        let phi = PI + (self.e / (self.l - self.r)).asin();
        (phi - self.phi_tdc).to_degrees().rem_euclid(360.0)
    }

    pub fn crank_radius(&self) -> f64 { self.r }
    pub fn rod_length(&self) -> f64 { self.l }
    pub fn offset(&self) -> f64 { self.e }
    pub fn area(&self) -> f64 { self.area }
    pub fn stroke(&self) -> f64 { self.stroke }
    pub fn clearance_volume(&self) -> f64 { self.vc }
    pub fn swept_volume(&self) -> f64 { self.area * self.stroke }
    pub fn tdc_shift_deg(&self) -> f64 { self.phi_tdc.to_degrees() }
}
