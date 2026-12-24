//! Solveur d'Euler 1D a section variable (volumes finis, ordre 5 caracteristique a un pas + HLLC), f32, SoA, SIMD 4 voies.
//!
//! Tous les conduits d'un cote (admission ou echappement) vivent dans une seule `Grid` : chaque conduit
//! occupe `n + 4` cases (deux cellules fantomes a chaque bout). La face `i` est la face GAUCHE de la case `i`.
//! Les flux des faces d'extremite sont ecrits par `network.rs` a partir des solveurs de bord ci-dessous.
//! Aucune allocation ni branche dans les boucles de cellules.

pub const R_GAS: f64 = 287.0;
const RHO_MIN: f32 = 0.01;
const P_MIN: f32 = 2_000.0;
const T_MAX: f32 = 3_600.0;
const U_MAX: f32 = 1_600.0;
/// Cases neutres avant la premiere case utile (lecture en i-1 permise).
pub const BASE: usize = 4;
/// Cellules fantomes a chaque bout de conduit (reconstruction sur i-2..i+2).
const GHOSTS: usize = 2;
/// Rapport de sections, sur les cinq cellules de la reconstruction, a partir duquel il y a une marche.
const STEP_RATIO: f64 = 1.5;
/// Saut entre cellules, en fraction de la pression, sous lequel l'onde est transportee sans limiteur.
const CALM: f32 = 0.005;

// ------------------------------------------------------------------ SIMD ---

#[cfg(target_arch = "x86_64")]
mod simd {
    use core::arch::x86_64::*;
    #[derive(Clone, Copy)]
    pub struct F4(__m128);
    // SSE2 fait partie du socle x86_64.
    impl F4 {
        #[inline(always)] pub fn splat(x: f32) -> Self { unsafe { F4(_mm_set1_ps(x)) } }
        /// valeurs decalees d'une case : [prev3, x0, x1, x2]
        #[inline(always)] pub fn after(self, prev: Self) -> Self { unsafe { let t = _mm_shuffle_ps::<0b10_01_00_11>(self.0, self.0); F4(_mm_move_ss(t, _mm_shuffle_ps::<0xFF>(prev.0, prev.0))) } }
        #[inline(always)] pub fn or(self, o: Self) -> Self { unsafe { F4(_mm_or_ps(self.0, o.0)) } }
        /// un bit par voie d'un masque
        #[inline(always)] pub fn bits(self) -> u32 { unsafe { _mm_movemask_ps(self.0) as u32 } }
        #[inline(always)] pub fn any(self) -> bool { self.bits() != 0 }
        #[inline(always)] pub fn arr(self) -> [f32; 4] { let mut a = [0.0; 4]; unsafe { self.store(a.as_mut_ptr()) }; a }
        #[inline(always)] pub fn from_arr(a: [f32; 4]) -> Self { unsafe { Self::load(a.as_ptr()) } }
        #[inline(always)] pub fn hmin(self) -> f32 { let a = self.arr(); a[0].min(a[1]).min(a[2].min(a[3])) }
        #[inline(always)] pub fn hmax(self) -> f32 { let a = self.arr(); a[0].max(a[1]).max(a[2].max(a[3])) }
        #[inline(always)] pub fn sum(self) -> f32 { let a = self.arr(); (a[0] + a[1]) + (a[2] + a[3]) }
        #[inline(always)] pub unsafe fn load(p: *const f32) -> Self { F4(_mm_loadu_ps(p)) }
        #[inline(always)] pub unsafe fn store(self, p: *mut f32) { _mm_storeu_ps(p, self.0) }
        #[inline(always)] pub fn add(self, o: Self) -> Self { unsafe { F4(_mm_add_ps(self.0, o.0)) } }
        #[inline(always)] pub fn sub(self, o: Self) -> Self { unsafe { F4(_mm_sub_ps(self.0, o.0)) } }
        #[inline(always)] pub fn mul(self, o: Self) -> Self { unsafe { F4(_mm_mul_ps(self.0, o.0)) } }
        #[inline(always)] pub fn div(self, o: Self) -> Self { unsafe { F4(_mm_div_ps(self.0, o.0)) } }
        #[inline(always)] pub fn sqrt(self) -> Self { unsafe { F4(_mm_sqrt_ps(self.0)) } }
        /// self > o ? self : o  (NaN dans self -> o)
        #[inline(always)] pub fn max(self, o: Self) -> Self { unsafe { F4(_mm_max_ps(self.0, o.0)) } }
        #[inline(always)] pub fn min(self, o: Self) -> Self { unsafe { F4(_mm_min_ps(self.0, o.0)) } }
        #[inline(always)] pub fn gt(self, o: Self) -> Self { unsafe { F4(_mm_cmpgt_ps(self.0, o.0)) } }
        #[inline(always)] pub fn and(self, o: Self) -> Self { unsafe { F4(_mm_and_ps(self.0, o.0)) } }
        #[inline(always)] pub fn abs(self) -> Self { unsafe { F4(_mm_andnot_ps(_mm_set1_ps(-0.0), self.0)) } }
        /// masque ? a : b
        #[inline(always)] pub fn sel(self, a: Self, b: Self) -> Self {
            unsafe { F4(_mm_or_ps(_mm_and_ps(self.0, a.0), _mm_andnot_ps(self.0, b.0))) }
        }
    }
}

#[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
mod simd {
    use core::arch::wasm32::*;
    #[derive(Clone, Copy)]
    pub struct F4(v128);
    impl F4 {
        #[inline(always)] pub fn splat(x: f32) -> Self { F4(f32x4_splat(x)) }
        /// valeurs decalees d'une case : [prev3, x0, x1, x2]
        #[inline(always)] pub fn after(self, prev: Self) -> Self { F4(i32x4_shuffle::<3, 4, 5, 6>(prev.0, self.0)) }
        #[inline(always)] pub fn or(self, o: Self) -> Self { F4(v128_or(self.0, o.0)) }
        /// un bit par voie d'un masque
        #[inline(always)] pub fn bits(self) -> u32 { i32x4_bitmask(self.0) as u32 }
        #[inline(always)] pub fn any(self) -> bool { self.bits() != 0 }
        #[inline(always)] pub fn arr(self) -> [f32; 4] { let mut a = [0.0; 4]; unsafe { self.store(a.as_mut_ptr()) }; a }
        #[inline(always)] pub fn from_arr(a: [f32; 4]) -> Self { unsafe { Self::load(a.as_ptr()) } }
        #[inline(always)] pub fn hmin(self) -> f32 { let a = self.arr(); a[0].min(a[1]).min(a[2].min(a[3])) }
        #[inline(always)] pub fn hmax(self) -> f32 { let a = self.arr(); a[0].max(a[1]).max(a[2].max(a[3])) }
        #[inline(always)] pub fn sum(self) -> f32 { let a = self.arr(); (a[0] + a[1]) + (a[2] + a[3]) }
        #[inline(always)] pub unsafe fn load(p: *const f32) -> Self { F4(v128_load(p as *const v128)) }
        #[inline(always)] pub unsafe fn store(self, p: *mut f32) { v128_store(p as *mut v128, self.0) }
        #[inline(always)] pub fn add(self, o: Self) -> Self { F4(f32x4_add(self.0, o.0)) }
        #[inline(always)] pub fn sub(self, o: Self) -> Self { F4(f32x4_sub(self.0, o.0)) }
        #[inline(always)] pub fn mul(self, o: Self) -> Self { F4(f32x4_mul(self.0, o.0)) }
        #[inline(always)] pub fn div(self, o: Self) -> Self { F4(f32x4_div(self.0, o.0)) }
        #[inline(always)] pub fn sqrt(self) -> Self { F4(f32x4_sqrt(self.0)) }
        #[inline(always)] pub fn max(self, o: Self) -> Self { F4(f32x4_pmax(o.0, self.0)) }
        #[inline(always)] pub fn min(self, o: Self) -> Self { F4(f32x4_pmin(o.0, self.0)) }
        #[inline(always)] pub fn gt(self, o: Self) -> Self { F4(f32x4_gt(self.0, o.0)) }
        #[inline(always)] pub fn and(self, o: Self) -> Self { F4(v128_and(self.0, o.0)) }
        #[inline(always)] pub fn abs(self) -> Self { F4(f32x4_abs(self.0)) }
        #[inline(always)] pub fn sel(self, a: Self, b: Self) -> Self { F4(v128_bitselect(a.0, b.0, self.0)) }
    }
}

#[cfg(target_arch = "aarch64")]
mod simd {
    use core::arch::aarch64::*;
    #[derive(Clone, Copy)]
    pub struct F4(float32x4_t);
    // NEON fait partie du socle aarch64.
    impl F4 {
        #[inline(always)] pub fn splat(x: f32) -> Self { unsafe { F4(vdupq_n_f32(x)) } }
        /// valeurs decalees d'une case : [prev3, x0, x1, x2]
        #[inline(always)] pub fn after(self, prev: Self) -> Self { unsafe { F4(vextq_f32::<3>(prev.0, self.0)) } }
        #[inline(always)] pub fn or(self, o: Self) -> Self { unsafe { F4(vreinterpretq_f32_u32(vorrq_u32(vreinterpretq_u32_f32(self.0), vreinterpretq_u32_f32(o.0)))) } }
        /// un bit par voie d'un masque
        #[inline(always)] pub fn bits(self) -> u32 { unsafe {
            let w: [u32; 4] = [1, 2, 4, 8];
            vaddvq_u32(vandq_u32(vreinterpretq_u32_f32(self.0), vld1q_u32(w.as_ptr())))
        } }
        #[inline(always)] pub fn any(self) -> bool { self.bits() != 0 }
        #[inline(always)] pub fn arr(self) -> [f32; 4] { let mut a = [0.0; 4]; unsafe { self.store(a.as_mut_ptr()) }; a }
        #[inline(always)] pub fn from_arr(a: [f32; 4]) -> Self { unsafe { Self::load(a.as_ptr()) } }
        #[inline(always)] pub fn hmin(self) -> f32 { let a = self.arr(); a[0].min(a[1]).min(a[2].min(a[3])) }
        #[inline(always)] pub fn hmax(self) -> f32 { let a = self.arr(); a[0].max(a[1]).max(a[2].max(a[3])) }
        #[inline(always)] pub fn sum(self) -> f32 { let a = self.arr(); (a[0] + a[1]) + (a[2] + a[3]) }
        #[inline(always)] pub unsafe fn load(p: *const f32) -> Self { F4(vld1q_f32(p)) }
        #[inline(always)] pub unsafe fn store(self, p: *mut f32) { vst1q_f32(p, self.0) }
        #[inline(always)] pub fn add(self, o: Self) -> Self { unsafe { F4(vaddq_f32(self.0, o.0)) } }
        #[inline(always)] pub fn sub(self, o: Self) -> Self { unsafe { F4(vsubq_f32(self.0, o.0)) } }
        #[inline(always)] pub fn mul(self, o: Self) -> Self { unsafe { F4(vmulq_f32(self.0, o.0)) } }
        #[inline(always)] pub fn div(self, o: Self) -> Self { unsafe { F4(vdivq_f32(self.0, o.0)) } }
        #[inline(always)] pub fn sqrt(self) -> Self { unsafe { F4(vsqrtq_f32(self.0)) } }
        #[inline(always)] pub fn max(self, o: Self) -> Self { self.gt(o).sel(self, o) }
        #[inline(always)] pub fn min(self, o: Self) -> Self { o.gt(self).sel(self, o) }
        #[inline(always)] pub fn gt(self, o: Self) -> Self { unsafe { F4(vreinterpretq_f32_u32(vcgtq_f32(self.0, o.0))) } }
        #[inline(always)] pub fn and(self, o: Self) -> Self {
            unsafe { F4(vreinterpretq_f32_u32(vandq_u32(vreinterpretq_u32_f32(self.0), vreinterpretq_u32_f32(o.0)))) }
        }
        #[inline(always)] pub fn abs(self) -> Self { unsafe { F4(vabsq_f32(self.0)) } }
        #[inline(always)] pub fn sel(self, a: Self, b: Self) -> Self {
            unsafe { F4(vbslq_f32(vreinterpretq_u32_f32(self.0), a.0, b.0)) }
        }
    }
}

#[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64", all(target_arch = "wasm32", target_feature = "simd128"))))]
mod simd {
    #[derive(Clone, Copy)]
    pub struct F4([f32; 4]);
    const T: f32 = f32::from_bits(u32::MAX);
    #[inline(always)] fn z(a: F4, b: F4, f: impl Fn(f32, f32) -> f32) -> F4 { F4(core::array::from_fn(|i| f(a.0[i], b.0[i]))) }
    impl F4 {
        #[inline(always)] pub fn splat(x: f32) -> Self { F4([x; 4]) }
        /// valeurs decalees d'une case : [prev3, x0, x1, x2]
        #[inline(always)] pub fn after(self, prev: Self) -> Self { F4([prev.0[3], self.0[0], self.0[1], self.0[2]]) }
        #[inline(always)] pub fn or(self, o: Self) -> Self { z(self, o, |a, b| f32::from_bits(a.to_bits() | b.to_bits())) }
        /// un bit par voie d'un masque
        #[inline(always)] pub fn bits(self) -> u32 { (0..4).fold(0, |a, i| a | (((self.0[i].to_bits() != 0) as u32) << i)) }
        #[inline(always)] pub fn any(self) -> bool { self.bits() != 0 }
        #[inline(always)] pub fn arr(self) -> [f32; 4] { let mut a = [0.0; 4]; unsafe { self.store(a.as_mut_ptr()) }; a }
        #[inline(always)] pub fn from_arr(a: [f32; 4]) -> Self { unsafe { Self::load(a.as_ptr()) } }
        #[inline(always)] pub fn hmin(self) -> f32 { let a = self.arr(); a[0].min(a[1]).min(a[2].min(a[3])) }
        #[inline(always)] pub fn hmax(self) -> f32 { let a = self.arr(); a[0].max(a[1]).max(a[2].max(a[3])) }
        #[inline(always)] pub fn sum(self) -> f32 { let a = self.arr(); (a[0] + a[1]) + (a[2] + a[3]) }
        #[inline(always)] pub unsafe fn load(p: *const f32) -> Self { F4(core::ptr::read_unaligned(p as *const [f32; 4])) }
        #[inline(always)] pub unsafe fn store(self, p: *mut f32) { core::ptr::write_unaligned(p as *mut [f32; 4], self.0) }
        #[inline(always)] pub fn add(self, o: Self) -> Self { z(self, o, |a, b| a + b) }
        #[inline(always)] pub fn sub(self, o: Self) -> Self { z(self, o, |a, b| a - b) }
        #[inline(always)] pub fn mul(self, o: Self) -> Self { z(self, o, |a, b| a * b) }
        #[inline(always)] pub fn div(self, o: Self) -> Self { z(self, o, |a, b| a / b) }
        #[inline(always)] pub fn sqrt(self) -> Self { F4(self.0.map(f32::sqrt)) }
        #[inline(always)] pub fn max(self, o: Self) -> Self { z(self, o, |a, b| if a > b { a } else { b }) }
        #[inline(always)] pub fn min(self, o: Self) -> Self { z(self, o, |a, b| if a < b { a } else { b }) }
        #[inline(always)] pub fn gt(self, o: Self) -> Self { z(self, o, |a, b| if a > b { T } else { 0.0 }) }
        #[inline(always)] pub fn and(self, o: Self) -> Self { z(self, o, |a, b| f32::from_bits(a.to_bits() & b.to_bits())) }
        #[inline(always)] pub fn abs(self) -> Self { F4(self.0.map(f32::abs)) }
        #[inline(always)] pub fn sel(self, a: Self, b: Self) -> Self {
            F4(core::array::from_fn(|i| if self.0[i].to_bits() != 0 { a.0[i] } else { b.0[i] }))
        }
    }
}
use simd::F4;

// ------------------------------------------------------------------ Grille ---

/// Geometrie d'une cellule (SI). Pertes `k_fwd`/`k_bwd` : -1/2 rho u|u| k [1/m] selon le sens.
#[derive(Clone, Copy, Debug, Default)]
pub struct CellGeom {
    pub volume: f64,
    pub dx: f64,
    pub k_fwd: f64,
    pub k_bwd: f64,
    /// echange thermique : 4 St / D (1/m)
    pub k_heat: f64,
    pub t_wall: f64,
}

/// Etat primitif (repere du conduit, u > 0 vers l'aval).
#[derive(Clone, Copy, Debug, Default)]
pub struct Prim { pub rho: f64, pub u: f64, pub p: f64, pub yb: f64, pub yf: f64 }

/// SoA dans un seul tampon : champ `F`, case `i` -> `buf[F * stride + i]`. Les pas de tableau usuels sont
/// des constantes de compilation : toutes les adresses se deduisent d'un seul registre (decisif en wasm).
macro_rules! soa { ($($n:ident),* $(,)?) => {
    #[allow(non_camel_case_types, clippy::upper_case_acronyms)]
    #[derive(Clone, Copy)]
    #[repr(usize)]
    enum F { $($n),* , COUNT }
} }
soa!(
    // geometrie
    area, inv_v, da, abar, iabar, ial, iar, inv_dx, inv_dxc, kp, km, kh, rtw, ho,
    // conservatives (par volume), primitives, vitesse du son, 1/rho
    r, e, u, p, b, f, c, ir,
    // etats predits face gauche / droite de chaque cellule
    lr, lu, lp, lb, lf, rr, ru, rp, rb2, rf2,
    // flux (x section) a la face gauche
    fr, fm, fe, fb, ff,
);
struct Soa { buf: Vec<f32>, stride: usize }
/// Pas compiles ; au-dela, variante a pas dynamique (S = 0).
const STRIDES: [usize; 5] = [304, 592, 1168, 2320, 4624];
impl Soa {
    fn new(len: usize) -> Self {
        let stride = STRIDES.iter().copied().find(|&s| s >= len).unwrap_or((len + 63) & !15);
        Soa { buf: vec![0.0; stride * F::COUNT as usize], stride }
    }
    #[inline(always)] fn g(&self, q: F, i: usize) -> f32 { debug_assert!(i < self.stride); self.buf[q as usize * self.stride + i] }
    #[inline(always)] fn s(&mut self, q: F, i: usize, x: f32) { debug_assert!(i < self.stride); let k = q as usize * self.stride + i; self.buf[k] = x; }
}
macro_rules! dispatch { ($self:ident, $f:ident, $($a:expr),*) => { match $self.s.stride {
    304 => $self.$f::<304>($($a),*), 592 => $self.$f::<592>($($a),*), 1168 => $self.$f::<1168>($($a),*),
    2320 => $self.$f::<2320>($($a),*), 4624 => $self.$f::<4624>($($a),*), _ => $self.$f::<0>($($a),*),
} } }

pub struct Grid {
    pub gamma: f64,
    s: Soa,
    end: usize, // premiere case apres la derniere utile
    /// max (|u|+c)/dx sur toutes les cellules, a jour
    smax: f64,
}

/// Vitesse ajoutee a |u| pour l'echange thermique (turbulence d'un ecoulement pulse), m/s.
const U_TURB: f32 = 12.0;

impl Grid {
    /// `pipes` : pour chaque conduit, sections des n+1 faces et n cellules.
    /// Retourne la grille et la case de la premiere cellule de chaque conduit.
    pub fn new(gamma: f64, pipes: &[(Vec<f64>, Vec<CellGeom>)]) -> (Grid, Vec<usize>) {
        let total: usize = pipes.iter().map(|(_, c)| c.len() + 2 * GHOSTS).sum();
        let end = BASE + total;
        let len = end + 12;
        let mut s = Soa::new(len);
        let mut starts = Vec::new();
        let mut k = BASE;
        for (faces, cells) in pipes {
            assert_eq!(faces.len(), cells.len() + 1);
            let c0 = k + GHOSTS;
            starts.push(c0);
            for (j, c) in cells.iter().enumerate() {
                let i = c0 + j;
                s.s(F::area, i, faces[j] as f32);
                s.s(F::da, i, (faces[j + 1] - faces[j]) as f32);
                s.s(F::inv_v, i, (1.0 / c.volume) as f32);
                s.s(F::inv_dx, i, (1.0 / c.dx) as f32);
                let ab = c.volume / c.dx;
                s.s(F::abar, i, ab as f32);
                s.s(F::iabar, i, (1.0 / ab) as f32);
                s.s(F::ial, i, (1.0 / faces[j]) as f32);
                s.s(F::iar, i, (1.0 / faces[j + 1]) as f32);
                s.s(F::inv_dxc, i, (faces[j].max(faces[j + 1]) / c.volume).max(1.0 / c.dx) as f32);
                s.s(F::kp, i, (0.5 * c.k_fwd) as f32);
                s.s(F::km, i, (0.5 * c.k_bwd) as f32);
                s.s(F::kh, i, (gamma * c.k_heat) as f32);
                s.s(F::rtw, i, (R_GAS * c.t_wall) as f32);
            }
            s.s(F::area, c0 + cells.len(), *faces.last().unwrap() as f32);
            for g in 1..=GHOSTS {
                s.s(F::abar, c0 - g, s.g(F::abar, c0));
                s.s(F::abar, c0 + cells.len() - 1 + g, s.g(F::abar, c0 + cells.len() - 1));
            }
            // ordre 5 la ou la section varie doucement ; aux marches, repli sur l'ordre 3 TVD
            let ab: Vec<f64> = cells.iter().map(|c| c.volume / c.dx).collect();
            for j in 0..ab.len() {
                let (mut lo, mut hi) = (f64::MAX, 0.0f64);
                for m in j.saturating_sub(2)..(j + 3).min(ab.len()) { lo = lo.min(ab[m]).min(faces[m]).min(faces[m + 1]); hi = hi.max(ab[m]).max(faces[m]).max(faces[m + 1]); }
                s.s(F::ho, c0 + j, if hi < STEP_RATIO * lo { 1.0 } else { 0.0 });
            }
            k = c0 + cells.len() + GHOSTS;
        }
        let mut g = Grid { gamma, s, end, smax: 0.0 };
        // etat neutre lu par les rangs de bourrage du banc d'extremites
        g.s.s(F::lr, 0, 1.2);
        g.s.s(F::lp, 0, 101_325.0);
        for i in 0..len { g.set_cell(i, Prim { rho: 1.2, u: 0.0, p: 101_325.0, yb: 0.0, yf: 0.0 }); }
        g.refresh_smax();
        (g, starts)
    }

    pub fn set_cell(&mut self, i: usize, w: Prim) {
        let s = &mut self.s;
        s.s(F::r, i, w.rho as f32);
        s.s(F::e, i, (w.p / (self.gamma - 1.0) + 0.5 * w.rho * w.u * w.u) as f32);
        s.s(F::u, i, w.u as f32);
        s.s(F::p, i, w.p as f32);
        s.s(F::b, i, w.yb as f32);
        s.s(F::f, i, w.yf as f32);
        s.s(F::c, i, (self.gamma * w.p / w.rho).sqrt() as f32);
        s.s(F::ir, i, (1.0 / w.rho) as f32);
    }
    pub fn set_wall(&mut self, i: usize, t: f64) { self.s.s(F::rtw, i, (R_GAS * t) as f32); }
    /// Impose l'echange thermique d'une cellule (1/m), pour un faisceau d'echangeur.
    pub fn set_exchange(&mut self, i: usize, k_heat: f64) { self.s.s(F::kh, i, (self.gamma * k_heat) as f32); }
    #[inline] pub fn cell(&self, i: usize) -> Prim {
        let s = &self.s;
        Prim { rho: s.g(F::r, i) as f64, u: s.g(F::u, i) as f64, p: s.g(F::p, i) as f64, yb: s.g(F::b, i) as f64, yf: s.g(F::f, i) as f64 }
    }
    #[inline] pub fn pressure(&self) -> &[f32] { &self.s.buf[F::p as usize * self.s.stride..][..self.end] }
    #[inline] pub fn volume(&self, i: usize) -> f64 { 1.0 / self.s.g(F::inv_v, i) as f64 }
    #[inline] pub fn energy(&self, i: usize) -> f64 { self.s.g(F::e, i) as f64 }
    #[inline] pub fn smax(&self) -> f64 { self.smax }
    pub fn refresh_smax(&mut self) {
        let mut m = 0.0f32;
        for i in BASE..self.end {
            let c = (self.gamma as f32 * self.s.g(F::p, i) / self.s.g(F::r, i)).sqrt();
            m = m.max((self.s.g(F::u, i).abs() + c) * self.s.g(F::inv_dxc, i));
        }
        self.smax = m as f64;
    }

    /// Ajoute `dm` (kg) de carburant vapeur dans la case i, a la temperature locale.
    pub fn add_fuel(&mut self, i: usize, dm: f64) {
        let mut w = self.cell(i);
        let d = dm / self.volume(i);
        let r = w.rho + d;
        w.p *= r / w.rho;
        w.u *= w.rho / r;
        w.yb *= w.rho / r;
        w.yf = (w.yf * w.rho + d) / r;
        w.rho = r;
        self.set_cell(i, w);
    }

    /// Etats de face predits et flux HLLC, en une passe : l'etat droit des cellules precedentes reste en
    /// registre. Les faces d'extremite sont ensuite ecrasees.
    /// Ondes acoustiques p +- rho c u : moyenne en temps, a la face, du polynome de degre 4 transporte a u +- c
    /// (ordre 5 en espace et en temps, un seul pas), bornee par le limiteur de Suresh-Huynh qui preserve les
    /// extrema lisses. Entropie et traceurs : van Leer / minmod, ordre 2.
    /// La vitesse est reconstruite via le debit volumique u*A : un changement de section, meme brusque,
    /// ne cree pas de saut de vitesse parasite a la face (reflexion exacte des marches).
    pub fn fluxes(&mut self, dt: f64) { dispatch!(self, fluxes_s, dt) }
    fn fluxes_s<const S: usize>(&mut self, dt: f64) {
        let st = if S == 0 { self.s.stride } else { S };
        assert!(self.end + 5 <= st && self.s.buf.len() == st * F::COUNT as usize);
        let bp = self.s.buf.as_mut_ptr();
        let half = F4::splat(0.5);
        let one = F4::splat(1.0);
        let zero = F4::splat(0.0);
        let sixth = F4::splat(1.0 / 6.0);
        let hdt = F4::splat(0.5 * dt as f32);
        let ig1 = F4::splat((1.0 / (self.gamma - 1.0)) as f32);
        let c1 = F4::splat(0.1);
        let nu_max = (self.smax * dt).clamp(0.05, 1.0);
        let steep = F4::splat(((1.0 - nu_max) / nu_max).min(4.0) as f32);
        let lc = F4::splat(((1.0 - nu_max) / nu_max).min(1.0) as f32);
        let (two, k6, k4, k5, k43) = (F4::splat(2.0), F4::splat(1.0 / 6.0), F4::splat(0.25), F4::splat(0.2), F4::splat(4.0 / 3.0));
        let mm = |a: F4, b: F4| a.mul(b).gt(zero).and(b.abs().gt(a.abs()).sel(a, b));
        // onde de nombre de Courant `n` ; d0..d3 : differences successives, d2 = a travers la face visee.
        // Retourne l'increment cellule -> face, moyenne sur le pas.
        let calm = F4::splat(CALM);
        let wave = |rough: bool, ho: F4, n: F4, d0: F4, d1: F4, d2: F4, d3: F4| {
            let (ka, kb, kc) = (d1.sub(d0), d2.sub(d1), d3.sub(d2));
            let (ja, jb) = (kb.sub(ka), kc.sub(kb));
            let t = jb.sub(two.add(n).mul(k5).mul(jb.sub(ja)));
            let t = kb.add(ho.mul(two.sub(n)).mul(k4).mul(t));
            let d = half.mul(one.sub(n)).mul(d2).sub(k6.mul(one.sub(n.mul(n))).mul(t));
            if !rough { return d; }
            let md = half.mul(d2.sub(ho.mul(mm(kb, kc))));
            let ul = steep.mul(d1);
            let lg = lc.mul(half.mul(d1).add(ho.mul(k43).mul(mm(ka, kb))));
            let lo = zero.min(d2).min(md).max(zero.min(ul).min(lg));
            let hi = zero.max(d2).max(md).min(zero.max(ul).max(lg));
            d.max(lo).min(hi)
        };
        // decalage constant : replie dans l'instruction d'acces en wasm
        macro_rules! ld { ($v:ident, $i:ident) => { F4::load(bp.add($i).add(F::$v as usize * st)) };
                          ($v:ident, $i:ident - 1) => { F4::load(bp.add($i).add(F::$v as usize * st - 1)) };
                          ($v:ident, $i:ident - 2) => { F4::load(bp.add($i).add(F::$v as usize * st - 2)) };
                          ($v:ident, $i:ident + 1) => { F4::load(bp.add($i).add(F::$v as usize * st + 1)) };
                          ($v:ident, $i:ident + 2) => { F4::load(bp.add($i).add(F::$v as usize * st + 2)) } }
        macro_rules! st { ($v:ident, $i:expr, $x:expr) => { $x.store(bp.add($i).add(F::$v as usize * st)) } }
        // (valeur, differences amont et aval)
        macro_rules! diff { ($v:ident, $i:ident) => {{ let w = ld!($v, $i); (w, w.sub(ld!($v, $i - 1)), ld!($v, $i + 1).sub(w)) }} }
        // scalaires : demi-pente minmod (sans division)
        macro_rules! minmod { ($v:ident, $i:ident) => {{
            let (w, a, b) = diff!($v, $i);
            (w, half.mul(a.mul(b).gt(zero).and(b.abs().gt(a.abs()).sel(a, b))))
        }} }
        // etat droit des 4 cellules precedentes ; la premiere face n'appartient a aucun conduit
        let one4 = one;
        let (mut kr, mut ku, mut kp, mut kb, mut kf, mut kc) = (one4, zero, one4, zero, zero, one4);
        let mut i = BASE;
        while i < self.end {
            // SURETE : i-1 >= 0 et i+5 <= pas (verifie ci-dessus) ; le tampon contient COUNT x pas valeurs.
            unsafe {
                // --- reconstruction ; van Leer : demi-pente ab/(a+b) si ab > 0
                let (r, ra, rb) = diff!(r, i);
                let (p, p1, p2) = diff!(p, i);
                let u = ld!(u, i);
                let abar = ld!(abar, i);
                let q = u.mul(abar);
                let (qm, qp) = (ld!(u, i - 1).mul(ld!(abar, i - 1)), ld!(u, i + 1).mul(ld!(abar, i + 1)));
                let (q1, q2) = (q.sub(qm), qp.sub(q));
                let (p0, p3) = (ld!(p, i - 1).sub(ld!(p, i - 2)), ld!(p, i + 2).sub(ld!(p, i + 1)));
                let (q0, q3) = (qm.sub(ld!(u, i - 2).mul(ld!(abar, i - 2))), ld!(u, i + 2).mul(ld!(abar, i + 2)).sub(qp));
                let vl = |a: F4, b: F4| { let ab = a.mul(b); ab.gt(zero).and(ab.div(a.add(b))) };
                let c = ld!(c, i);
                let ic = one.div(c);
                let ic2 = ic.mul(ic);
                let ds = vl(ra.sub(ic2.mul(p1)), rb.sub(ic2.mul(p2)));
                let (b, db) = minmod!(b, i);
                let (f, df) = minmod!(f, i);
                // --- transport des ondes sur le pas
                let h2 = hdt.mul(ld!(inv_dx, i));
                let h = h2.add(h2);
                let hu = h.mul(u);
                let hc = h.mul(c);
                let (np, nm) = (hc.add(hu).max(zero).min(one), hc.sub(hu).max(zero).min(one));
                let z = r.mul(c).mul(ld!(iabar, i)); // impedance rapportee au debit volumique
                let (z0, z1, z2, z3) = (z.mul(q0), z.mul(q1), z.mul(q2), z.mul(q3));
                let ho = ld!(ho, i);
                // limiteur inutile (4 cellules a la fois) si aucun saut de pression ou de vitesse n'est raide
                let e = |a: F4, b: F4, c: F4, d: F4| a.abs().max(b.abs()).max(c.abs()).max(d.abs());
                let rough = e(p0, p1, p2, p3).max(e(z0, z1, z2, z3)).gt(calm.mul(p)).any();
                let dp = wave(rough, ho, np, p0.add(z0), p1.add(z1), p2.add(z2), p3.add(z3));
                let dm = wave(rough, ho, nm, z3.sub(p3), z2.sub(p2), z1.sub(p1), z0.sub(p0));
                // vers l'aval : +dp a droite, -dp a gauche ; vers l'amont : +dm a gauche, -dm a droite
                let dr = half.mul(dp.sub(dm));
                let dk = ic2.mul(dr);
                let iz = half.mul(abar).mul(ld!(ir, i)).mul(ic);
                let qh = q.add(h2.mul(u).mul(u).mul(ld!(da, i)));
                let (rm, pm) = (c1.mul(r), c1.mul(p));
                let cu = c.max(u.abs());
                let ncu = zero.sub(cu);
                let sh = r.sub(hu.mul(ds));
                let (rr, rrs) = (sh.sub(ds).sub(dk).max(rm), sh.add(ds).add(dk).max(rm));
                let dq = iz.mul(dp.add(dm));
                let (ur, urs) = (qh.sub(dq).mul(ld!(ial, i)).min(cu).max(ncu), qh.add(dq).mul(ld!(iar, i)).min(cu).max(ncu));
                let (pr, prs) = (p.sub(dr).max(pm), p.add(dr).max(pm));
                let bh = b.sub(hu.mul(db));
                let fh = f.sub(hu.mul(df));
                let (br, brs) = (bh.sub(db), bh.add(db));
                let (fr, frs) = (fh.sub(df), fh.add(df));
                st!(lr, i, rr); st!(lu, i, ur); st!(lp, i, pr); st!(lb, i, br); st!(lf, i, fr);
                st!(rr, i, rrs); st!(ru, i, urs); st!(rp, i, prs); st!(rb2, i, brs); st!(rf2, i, frs);
                // --- HLLC : gauche = etat droit de la cellule i-1
                let (rl, ul, pl) = (rrs.after(kr), urs.after(ku), prs.after(kp));
                let (bl, fl) = (brs.after(kb), frs.after(kf));
                // vitesses d'onde estimees avec le son de cellule (HLLC n'exige qu'un encadrement)
                let cl = c.after(kc);
                (kr, ku, kp, kb, kf, kc) = (rrs, urs, prs, brs, frs, c);
                let sl = ul.sub(cl).min(ur.sub(c));
                let sr = ul.add(cl).max(ur.add(c));
                let (wl, wr) = (sl.sub(ul), sr.sub(ur)); // < 0, > 0
                let ml = rl.mul(wl);
                let mr = rr.mul(wr);
                let ss = pr.sub(pl).add(ml.mul(ul)).sub(mr.mul(ur)).div(ml.sub(mr));
                // choc tres fort : borne la compression de l'etat etoile a rho*/rho <= 6 (limite physique
                // (g+1)/(g-1)), sinon le denominateur (sk - s*) peut s'annuler
                let ss = ss.min(sr.sub(sixth.mul(wr))).max(sl.sub(sixth.mul(wl)));
                let left = ss.gt(zero);
                let rk = left.sel(rl, rr);
                let uk = left.sel(ul, ur);
                let pk = left.sel(pl, pr);
                let sk = left.sel(sl, sr);
                let wk = left.sel(wl, wr);
                let mk = rk.mul(wk);
                // supersonique : l'eventail entier est d'un seul cote
                let sup = left.sel(sl.gt(zero), zero.gt(sr));
                let ps = pk.add(mk.mul(ss.sub(uk)));
                let inv = one.div(sk.sub(ss));
                let ek = pk.mul(ig1).add(half.mul(rk).mul(uk).mul(uk));
                let es = wk.mul(ek).sub(pk.mul(uk)).add(ps.mul(ss)).mul(inv);
                let rf = sup.sel(rk, mk.mul(inv));
                let uf = sup.sel(uk, ss);
                let pf = sup.sel(pk, ps);
                let ef = sup.sel(ek, es);
                let a = ld!(area, i);
                let au = a.mul(uf);
                let fm = au.mul(rf);
                st!(fr, i, fm);
                st!(fm, i, fm.mul(uf).add(a.mul(pf)));
                st!(fe, i, au.mul(ef.add(pf)));
                st!(fb, i, fm.mul(left.sel(bl, br)));
                st!(ff, i, fm.mul(left.sel(fl, fr)));
            }
            i += 4;
        }
    }

    /// Mise a jour conservative, frottement et chaleur implicites, primitives, vitesse d'onde max.
    pub fn update(&mut self, dt: f64) { dispatch!(self, update_s, dt) }
    fn update_s<const S: usize>(&mut self, dt: f64) {
        let st = if S == 0 { self.s.stride } else { S };
        assert!(self.end + 5 <= st && self.s.buf.len() == st * F::COUNT as usize);
        let bp = self.s.buf.as_mut_ptr();
        let dtv = F4::splat(dt as f32);
        let half = F4::splat(0.5);
        let one = F4::splat(1.0);
        let zero = F4::splat(0.0);
        let g = F4::splat(self.gamma as f32);
        let g1 = F4::splat((self.gamma - 1.0) as f32);
        let ig1 = F4::splat((1.0 / (self.gamma - 1.0)) as f32);
        let rmin = F4::splat(RHO_MIN);
        let pmin = F4::splat(P_MIN);
        let rtmax = F4::splat(T_MAX * R_GAS as f32);
        let umax = F4::splat(U_MAX);
        let umin = F4::splat(-U_MAX);
        let ut = F4::splat(U_TURB);
        let tiny = F4::splat(1e-12);
        let mut sm = zero;
        // decalage constant : replie dans l'instruction d'acces en wasm
        macro_rules! ld { ($v:ident, $i:ident) => { F4::load(bp.add($i).add(F::$v as usize * st)) };
                          ($v:ident, $i:ident - 1) => { F4::load(bp.add($i).add(F::$v as usize * st - 1)) };
                          ($v:ident, $i:ident + 1) => { F4::load(bp.add($i).add(F::$v as usize * st + 1)) } }
        macro_rules! st { ($v:ident, $i:expr, $x:expr) => { $x.store(bp.add($i).add(F::$v as usize * st)) } }
        let mut i = BASE;
        while i < self.end {
            // SURETE : memes bornes que `fluxes`.
            unsafe {
                let k = dtv.mul(ld!(inv_v, i));
                let (ro, uo) = (ld!(r, i), ld!(u, i));
                let dro = k.mul(ld!(fr, i).sub(ld!(fr, i + 1)));
                let r = ro.add(dro).max(rmin);
                // pression de paroi a mi-pas : p + 1/2 c2 d(rho)
                let c0 = ld!(c, i);
                let ph = ld!(p, i).add(half.mul(c0).mul(c0).mul(dro)).max(pmin);
                let m = ro.mul(uo).add(k.mul(ld!(fm, i).sub(ld!(fm, i + 1)).add(ph.mul(ld!(da, i)))));
                let e = ld!(e, i).add(k.mul(ld!(fe, i).sub(ld!(fe, i + 1))));
                let rb = ro.mul(ld!(b, i)).add(k.mul(ld!(fb, i).sub(ld!(fb, i + 1))));
                let rf = ro.mul(ld!(f, i)).add(k.mul(ld!(ff, i).sub(ld!(ff, i + 1))));
                // frottement et chaleur implicites : deux denominateurs, une seule division
                let ir = one.div(r);
                let u0 = m.mul(ir).max(umin).min(umax);
                let au = u0.abs();
                let kf = u0.gt(zero).sel(ld!(kp, i), ld!(km, i));
                let d1 = one.add(dtv.mul(kf).mul(au));
                let a = dtv.mul(ld!(kh, i)).mul(au.add(ut));
                let d2 = one.add(a);
                let id = one.div(d1.mul(d2));
                let u = u0.mul(d2).mul(id);
                let ke = half.mul(r).mul(u).mul(u);
                // l'energie cinetique perdue par frottement reste en chaleur
                let p1 = g1.mul(e.sub(ke));
                let phi = a.mul(d1).mul(id);
                let p = p1.add(phi.mul(r.mul(ld!(rtw, i)).sub(p1))).max(pmin).min(r.mul(rtmax));
                let c = g.mul(p).mul(ir).sqrt();
                sm = u.abs().add(c).mul(ld!(inv_dxc, i)).max(sm);
                // traces -> 0 : evite les denormaux (tres lents) dans les scalaires
                let (b, f) = (rb.mul(ir).min(one), rf.mul(ir).min(one));
                st!(r, i, r);
                st!(e, i, e.add(p.sub(p1).mul(ig1)));
                st!(u, i, u);
                st!(p, i, p);
                st!(c, i, c);
                st!(ir, i, ir);
                st!(b, i, b.gt(tiny).and(b));
                st!(f, i, f.gt(tiny).and(f));
            }
            i += 4;
        }
        let mut t = [0.0f32; 4];
        unsafe { sm.store(t.as_mut_ptr()) }
        self.smax = t.iter().fold(0.0f32, |a, &b| if b > a { b } else { a }) as f64;
    }

    /// Garnissage absorbant : echange de pression avec la cavite (laine) a travers le tube perfore.
    /// `a` = taux d'echange cote gaz (1/s), `ratio` = section cavite / section tube. Energie conservee.
    pub fn absorb(&mut self, i0: usize, cavity: &mut [f32], a: f64, ratio: f64, dt: f64) {
        let tot = a * (1.0 + 1.0 / ratio);
        let x = ((1.0 - (-tot * dt).exp()) * a / tot) as f32;
        let y = x / ratio as f32;
        let ig = (1.0 / (self.gamma - 1.0)) as f32;
        let n = cavity.len();
        let st = self.s.stride;
        let (lo, hi) = self.s.buf.split_at_mut(F::p as usize * st);
        let p = &mut hi[i0..i0 + n];
        let e = &mut lo[F::e as usize * st + i0..][..n];
        for j in 0..n {
            let d = cavity[j] - p[j];
            p[j] += x * d;
            e[j] += x * d * ig;
            cavity[j] -= y * d;
        }
    }
}

// ------------------------------------------------------- puissances rapides ---

#[inline] fn ln_fast(x: f64) -> f64 {
    let b = x.to_bits();
    let adj = b.wrapping_sub(0x3fe6_a09e_667f_3bcd); // sqrt(1/2)
    let k = (adj as i64) >> 52;
    let m = f64::from_bits(b.wrapping_sub((k as u64) << 52));
    let z = (m - 1.0) / (m + 1.0);
    let z2 = z * z;
    let z4 = z2 * z2;
    // Estrin : chaine de dependance courte
    let s = (1.0 + z2 * (1.0 / 3.0)) + z4 * ((0.2 + z2 * (1.0 / 7.0)) + z4 * (1.0 / 9.0 + z2 * (1.0 / 11.0)));
    2.0 * z * s + k as f64 * core::f64::consts::LN_2
}
#[inline] fn exp_fast(x: f64) -> f64 {
    const S: f64 = 6755399441055744.0;
    let k = (x * core::f64::consts::LOG2_E + S) - S;
    let r = x - k * core::f64::consts::LN_2;
    let r2 = r * r;
    let p = ((1.0 + r) + r2 * (0.5 + r * (1.0 / 6.0)))
        + r2 * r2 * ((1.0 / 24.0 + r * (1.0 / 120.0)) + r2 * (1.0 / 720.0 + r * (1.0 / 5040.0)));
    p * f64::from_bits(((k as i64 + 1023) as u64) << 52)
}
/// x^y pour x > 0 fini, resultat dans la plage normale ; erreur relative < 1e-8.
#[inline] pub fn pow_fast(x: f64, y: f64) -> f64 { exp_fast(y * ln_fast(x)) }

// ------------------------------------------------------------ solveurs de bord ---
// Quatre extremites a la fois, f32. Les differences de pression sont formees avant toute division, ce qui
// garde la precision relative des faibles debits. Newton borne : amorce par le pas precedent, repli bissection.

/// Constantes de gamma precalculees.
#[derive(Clone, Copy, Debug)]
pub struct Gam { pub g: f64, pub cp: f64, pub psi2c: f64, pub r: f64 }
impl Gam {
    pub fn new(g: f64, r: f64) -> Gam {
        Gam { g, cp: g * r / (g - 1.0), psi2c: g * pow_fast(2.0 / (g + 1.0), (g + 1.0) / (g - 1.0)), r }
    }
}

/// Flux critique tabule en gamma (1,10 a 1,66) : erreur relative < 2e-6, sans puissance a chaque pas.
pub struct GamTable(Vec<f64>);
impl GamTable {
    const N: usize = 112;
    pub fn new() -> GamTable { GamTable((0..=Self::N + 1).map(|i| Gam::new(1.10 + 0.005 * i as f64, R_GAS).psi2c).collect()) }
    #[inline] pub fn at(&self, g: f64, r: f64) -> Gam {
        let g = g.clamp(1.1, 1.66);
        let x = (g - 1.10) * 200.0;
        let i = (x as usize).min(Self::N);
        let f = x - i as f64;
        Gam { g, cp: g * r / (g - 1.0), psi2c: self.0[i] * (1.0 - f) + self.0[i + 1] * f, r }
    }
}

/// Reservoir (cylindre, chambre, atmosphere) vu par une extremite.
#[derive(Clone, Copy, Debug)]
pub struct Reservoir { pub p: f64, pub t: f64, pub yb: f64, pub yf: f64, pub gam: Gam }

/// Impedance de rayonnement / masse ajoutee : p_ext = p_res + z (v - ul). z = 0 : aucune.
#[derive(Clone, Copy, Debug, Default)]
pub struct EndZ { pub z: f64, pub ul: f64 }

/// Etat interieur a l'extremite, v > 0 = SORT du conduit.
#[derive(Clone, Copy, Debug)]
pub struct Inside { pub rho: f64, pub v: f64, pub p: f64, pub yb: f64, pub yf: f64 }

/// Solution a la face : debit `mdot` > 0 = sort du conduit, t0 = temperature totale transportee.
#[derive(Clone, Copy, Debug, Default)]
pub struct EdgeSol { pub mdot: f64, pub p: f64, pub v: f64, pub rho: f64, pub t0: f64, pub yb: f64, pub yf: f64 }

/// Arret des Newton (derivees exactes : l'erreur restante est du second ordre). Les orifices ont en plus un
/// critere relatif a l'ecart de pression, indispensable a faible debit.
const TOL: f32 = 1e-3;

#[inline(always)] fn sp(x: f64) -> F4 { F4::splat(x as f32) }
#[inline(always)] fn k(x: f32) -> F4 { F4::splat(x) }

/// Constantes du gaz du conduit.
#[derive(Clone, Copy)]
struct Gv { g: F4, ig: F4, k: F4, hk: F4, mu: F4, mu2: F4, r: F4, ir: F4, icp: F4, tc: F4, psi: F4, c: F4, ex: F4, hg: F4, c3: F4 }
impl Gv {
    fn new(m: &Gam) -> Gv {
        let g = m.g;
        let mu = (g - 1.0) / (g + 1.0);
        let kk = (g + 1.0) / (2.0 * g);
        Gv { g: sp(g), ig: sp(1.0 / g), k: sp(kk), hk: sp(0.5 * kk), mu: sp(mu), mu2: sp(1.0 - mu * mu), r: sp(m.r), ir: sp(1.0 / m.r),
             icp: sp(0.5 / m.cp), tc: sp(2.0 / (g + 1.0)), psi: sp(m.psi2c), c: sp(2.0 * g / (g - 1.0)), ex: sp((g - 1.0) / g),
             hg: sp(0.5 * g), c3: sp((2.0 - g) / 6.0) }
    }
}

/// Etat interieur de 4 extremites et grandeurs derivees (une division, deux racines).
#[derive(Clone, Copy)]
struct In4 { rho: F4, v: F4, p: F4, c: F4, irho: F4, ip: F4, irc: F4, pw: F4 }
impl In4 {
    #[inline(always)] fn new(q: &Gv, rho: F4, v: F4, p: F4) -> In4 {
        let id = k(1.0).div(rho.mul(p));
        let (irho, ip) = (id.mul(p), id.mul(rho));
        let c = q.g.mul(p).mul(irho).sqrt();
        let ic = c.mul(rho).mul(ip).mul(q.ig);
        // paroi (v = 0) : racine du second degre de la relation d'onde
        let gm = q.g.mul(v).mul(ic);
        let a = gm.mul(gm);
        let ak = a.mul(q.k);
        let r = ak.mul(ak).add(k(4.0).mul(a)).sqrt();
        let y = k(0.5).mul(v.gt(k(0.0)).sel(ak.add(r), ak.sub(r)));
        In4 { rho, v, p, c, irho, ip, irc: irho.mul(ic), pw: p.add(p.mul(y)).max(k(0.02).mul(p)) }
    }
    /// Vitesse a la face si la pression y vaut p (onde simple ; relation de choc, precise a 0,3 % en detente
    /// jusqu'a p/pi = 0,25), et dv/dp.
    #[inline(always)] fn vel(&self, q: &Gv, p: F4) -> (F4, F4) {
        let d = p.sub(self.p);
        let dk = d.mul(self.ip);
        let is = k(1.0).div(k(1.0).add(q.k.mul(dk)));
        let y = self.irc.mul(is.sqrt());
        (self.v.sub(d.mul(y)), k(0.0).sub(y).mul(k(1.0).sub(q.hk.mul(dk).mul(is))))
    }
    /// Masse volumique, R T, d ln rho / dp apres l'onde (Hugoniot rationnelle).
    #[inline(always)] fn rho_at(&self, q: &Gv, p: F4) -> (F4, F4, F4) {
        let x = p.mul(self.ip);
        let (n, d) = (x.add(q.mu), q.mu.mul(x).add(k(1.0)));
        let id = k(1.0).div(n.mul(d));
        (self.rho.mul(n).mul(n).mul(id), p.mul(self.irho).mul(d).mul(d).mul(id), q.mu2.mul(id).mul(self.ip))
    }
    /// Etat sonique sortant (invariant de Riemann), ou etat interieur si deja supersonique. Rare : scalaire.
    #[cold] fn sonic(&self, g: f64, mask: F4, p: &mut F4, v: &mut F4, rho: &mut F4) {
        let (r, vi, pi, c) = (self.rho.arr(), self.v.arr(), self.p.arr(), self.c.arr());
        let (mut ap, mut av, mut ar) = (p.arr(), v.arr(), rho.arr());
        let b = mask.bits();
        for i in 0..4 {
            if b >> i & 1 == 0 { continue; }
            if vi[i] >= c[i] { ap[i] = pi[i]; av[i] = vi[i]; ar[i] = r[i]; continue; }
            let (vi, ci) = (vi[i] as f64, c[i] as f64);
            let cs = (vi * (g - 1.0) + 2.0 * ci) / (g + 1.0);
            let ps = pi[i] as f64 * pow_fast((cs / ci).max(0.05), 2.0 * g / (g - 1.0));
            ap[i] = ps as f32; av[i] = cs as f32; ar[i] = (g * ps / (cs * cs)) as f32;
        }
        *p = F4::from_arr(ap); *v = F4::from_arr(av); *rho = F4::from_arr(ar);
    }
    /// Sortie impossible a piloter depuis le bord : jet sonique, ou interieur supersonique dont le choc de
    /// raccord partirait vers l'AVAL (flux d'etoile > flux interieur).
    #[inline(always)] fn choked(&self, q: &Gv, p: F4, v: F4, rho: F4) -> F4 {
        v.gt(k(0.0)).and(v.mul(v).mul(rho).gt(q.g.mul(p)).or(self.v.gt(self.c).and(rho.mul(v).gt(self.rho.mul(self.v)))))
    }
}

#[derive(Clone, Copy)]
struct Res4 { p: F4, t: F4, ir: F4, ig: F4, ex: F4, c: F4, tc: F4, psi: F4 }
#[derive(Clone, Copy)]
struct Out4 { md: F4, p: F4, v: F4, rho: F4, t0: F4 }

/// Paroi : debit nul, etat de face complet (t0 compris : lu par les sondes et le col).
#[inline(always)] fn wall4(q: &Gv, w: &In4) -> Out4 {
    let (rho, rt, _) = w.rho_at(q, w.pw);
    Out4 { md: k(0.0), p: w.pw, v: k(0.0), rho, t0: rt.mul(q.ir) }
}

/// psi^2 et d(psi^2)/dx du debit isentropique m = A p0/sqrt(R T0) psi, en fonction de x1 = p/p0 - 1.
/// Serie de ln puis expm1 : erreur < 1e-5, exacte au premier ordre pour x1 -> 0. Tangente au-dela de x = 1.
#[inline(always)] fn psi2(x1: F4, ig: F4, ex: F4, c: F4, tc: F4, psic: F4) -> (F4, F4) {
    let xc = x1.min(k(0.0)).max(k(-0.55)); // toujours bloque sous x = 0,45 (gamma >= 1,1)
    let x = xc.add(k(1.0));
    let z = xc.div(xc.add(k(2.0)));
    let z2 = z.mul(z);
    let ln = z.add(z).mul(k(1.0).add(z2.mul(k(1.0 / 3.0).add(z2.mul(k(0.2).add(z2.mul(k(1.0 / 7.0).add(z2.mul(k(1.0 / 9.0)))))))))) ;
    let e = ex.mul(ln);
    let em = e.mul(k(1.0).add(e.mul(k(0.5).add(e.mul(k(1.0 / 6.0).add(e.mul(k(1.0 / 24.0).add(e.mul(k(1.0 / 120.0)))))))))) ;
    let t = em.add(k(1.0));
    let it = k(1.0).div(t);
    let a = x.mul(it); // x^(1/g)
    let ca = c.mul(a);
    let y = k(0.0).sub(ca.mul(a).mul(em));
    // d/dx [x^(2/g) - x^(1+1/g)] = (1/g) x^(1/g - 1) (2 x^(1/g) - (g+1) x), et (g+1)/g = 1 + 1/g
    let dy = c.mul(it).mul(k(2.0).mul(ig).mul(a).sub(x.add(ig.mul(x))));
    let ch = tc.gt(t);
    let y = ch.sel(psic, y);
    let dy = ch.sel(k(0.0), dy);
    let over = x1.gt(k(0.0));
    (over.sel(k(-2.0).mul(x1), y), over.sel(k(-2.0), dy))
}

/// Orifice de section efficace `ae` (<= a) entre le conduit (section `a`) et un reservoir.
/// Isentropique jusqu'au col, bloque ou non, dans les deux sens ; pas de recuperation apres le col.
/// `phi` : (p - p_paroi) / (p_res - p_paroi) du pas precedent, amorce du Newton (0 = inconnue) ; mise a jour.
#[inline(always)]
fn orifice4(q: &Gv, w: &In4, a: F4, ae: F4, res: &Res4, z: F4, ul: F4, phi: F4) -> (Out4, F4) {
    let (zero, one) = (k(0.0), k(1.0));
    let wall = wall4(q, w);
    let pw = w.pw;
    let pr0 = res.p.sub(z.mul(ul)).max(k(0.05).mul(res.p));
    let d = pr0.sub(pw);
    let act = ae.gt(a.mul(k(1e-7))).and(d.abs().gt(k(1e-6).mul(pw)));
    if !act.any() { return (wall, zero); }
    let guess = pw.add(phi.mul(d));
    let ae = ae.min(k(0.995).mul(a));
    let inw = d.gt(zero); // reservoir -> conduit
    let (ig, ex, c, tc, psic) = (inw.sel(res.ig, q.ig), inw.sel(res.ex, q.ex), inw.sel(res.c, q.c), inw.sel(res.tc, q.tc), inw.sel(res.psi, q.psi));
    let ae2 = ae.mul(ae).mul(inw.sel(res.ir, q.ir));
    let sg = inw.sel(one, k(-1.0));
    let itr = one.div(res.t);
    let ts_min = k(0.2).mul(res.t);
    let sup = w.v.gt(w.c);
    // renvoie (m_col^2, derivee, G = +-(m_conduit^2 - m_col^2) croissante, derivee)
    let eval = |p: F4| {
        let (v, dv) = w.vel(q, p);
        // sortie : arret isentropique a partir de l'etat de face
        let vo = v.max(zero);
        let (rho, rt, dlr) = w.rho_at(q, p);
        let ip = one.div(p);
        let kr = rho.mul(ip).mul(q.ig);
        let m2 = vo.mul(vo).mul(kr);
        let dm2 = k(2.0).mul(vo).mul(dv).mul(kr).add(m2.mul(dlr.sub(ip)));
        let c3 = q.c3.mul(m2);
        let fm = q.hg.mul(m2).mul(one.add(k(0.25).mul(m2).mul(one.add(c3))));
        let df = q.hg.mul(one.add(k(0.5).mul(m2).mul(one.add(k(1.5).mul(c3)))));
        let pfm = p.mul(fm);
        let p0 = p.add(pfm);
        let dp0 = one.add(fm).add(p.mul(dm2).mul(df));
        let ts = rt.mul(q.ir);
        let t0 = ts.add(vo.mul(vo).mul(q.icp));
        let dt0 = ts.mul(ip.sub(dlr)).add(k(2.0).mul(vo).mul(dv).mul(q.icp));
        // entree : detente depuis le reservoir
        let tin = res.t.sub(v.mul(v).mul(q.icp)).max(ts_min);
        let zdv = z.mul(dv);
        let pr = res.p.add(z.mul(inw.sel(v, vo).sub(ul))).max(inw.sel(k(0.2).mul(p), k(0.02).mul(p0)));
        let (pu, dpu, pd, dpd) = (inw.sel(pr, p0), inw.sel(zdv, dp0), inw.sel(p, pr), inw.sel(one, zdv));
        let diff = inw.sel(p.sub(pr), pr.sub(p).sub(pfm));
        let i = one.div(inw.sel(tin, t0));
        let itu = inw.sel(itr, i);
        let (y, dy) = psi2(diff.div(pu), ig, ex, c, tc, psic);
        let kk = ae2.mul(itu);
        let mc = kk.mul(pu).mul(pu).mul(y);
        let dmc = kk.mul(k(2.0).mul(pu).mul(dpu).mul(y).add(dy.mul(dpd.mul(pu).sub(pd.mul(dpu))))).sub(inw.sel(zero, mc.mul(dt0).mul(i)));
        let (gi, gv) = (a.mul(q.ir).mul(i), a.mul(rho));
        let mp = inw.sel(zero.sub(gi.mul(p).mul(v)), gv.mul(vo));
        let dmp = inw.sel(zero.sub(gi.mul(v.add(p.mul(dv)))), gv.mul(dv.add(vo.mul(dlr))));
        let am = mp.abs();
        (mc, dmc, sg.mul(mp.mul(am).sub(mc)), sg.mul(k(2.0).mul(am).mul(dmp).sub(dmc)))
    };
    let mut lo = inw.sel(pw, pr0.min(pw).mul(z.gt(zero).sel(k(0.5), k(0.999))));
    let mut hi = inw.sel(pr0, pw);
    let (gl, gh) = (inw.sel(pw.add(k(0.02).mul(d)), lo), inw.sel(pr0, pw.add(k(0.02).mul(d))));
    let mut p = guess;
    let good = guess.gt(gl).and(gh.gt(guess));
    if (good.bits() | !act.bits()) & 15 != 15 {
        // modele quadratique : m_conduit = Y |p - pw|, m_col^2 = m0 (1 - (p - pw)/d)
        let (m0, ..) = eval(pw);
        let y0 = inw.sel(a.mul(q.ir).mul(pw).mul(itr).mul(w.irc), a.mul(w.rho).mul(w.irc));
        let y2 = y0.mul(y0);
        let b = m0.div(d.abs());
        // forme sans annulation de (sqrt(b^2 + 4 y2 m0) - b) / (2 y2)
        let dx = k(2.0).mul(m0).div(b.add(b.mul(b).add(k(4.0).mul(y2).mul(m0)).sqrt()));
        let g = pw.add(sg.mul(dx));
        let ok = g.gt(lo).and(hi.gt(g));
        p = good.sel(p, ok.sel(g, inw.sel(k(0.5).mul(lo.add(hi)), k(0.5).mul(pr0.add(hi)))));
    }
    p = act.sel(p, pw);
    let mut mc = zero;
    let mut open = act; // voies non convergees
    for _ in 0..14 {
        let (m, dm, f, df) = eval(p);
        let pos = f.gt(zero);
        hi = pos.sel(p, hi);
        lo = pos.sel(lo, p);
        let n = p.sub(f.div(df));
        let n = n.gt(lo).and(hi.gt(n)).sel(n, k(0.5).mul(lo.add(hi)));
        let e = n.sub(p);
        mc = open.sel(m.add(dm.mul(e)), mc);
        p = open.sel(n, p);
        // relatif aussi a l'ecart paroi-solution : a faible debit, TOL x p depasserait tout l'ecart
        open = open.and(e.abs().gt(k(TOL).mul(p).min(k(0.003).mul(n.sub(pw).abs()).add(k(3e-7).mul(p)))));
        if !open.any() { break; }
    }
    let (v, _) = w.vel(q, p);
    let v = inw.sel(v.min(zero), v.max(zero));
    let (ro, rt, _) = w.rho_at(q, p);
    let v2 = v.mul(v).mul(q.icp);
    let rho = inw.sel(p.div(q.r.mul(res.t.sub(v2).max(ts_min))), ro);
    // les deux debits sont egaux a convergence ; on garde le mieux conditionne
    let mp = a.mul(rho).mul(v).abs();
    let md = d.abs().mul(k(0.5)).gt(p.sub(pw).abs()).sel(mc.max(zero).sqrt(), mp);
    let md = inw.sel(md, sup.sel(md.min(a.mul(w.rho).mul(w.v)), md));
    let phi = act.and(p.sub(pw).div(d));
    (Out4 {
        md: act.sel(zero.sub(sg).mul(md), zero), p: act.sel(p, pw), v: act.sel(v, zero), rho: act.sel(rho, wall.rho),
        t0: act.sel(inw.sel(res.t, rt.mul(q.ir).add(v2)), wall.t0),
    }, phi)
}

/// Extremite pleine section vers un reservoir : sortie en jet a la pression exterieure (ou sonique),
/// entree par acceleration isentropique + perte `k_in` (en pressions dynamiques).
#[inline(always)]
fn open4(q: &Gv, gd: f64, w: &In4, a: F4, rp: F4, rt: F4, z: F4, ul: F4, k_in: F4, guess: F4) -> Out4 {
    let (zero, one) = (k(0.0), k(1.0));
    let out = rp.sub(z.mul(ul)).gt(w.pw).sel(zero, one).gt(zero);
    let irt = one.div(q.r.mul(rt));
    let kk = out.sel(zero, k(0.5).mul(one.add(k_in)).mul(irt));
    let ic2 = k(0.25).mul(q.ig).mul(irt);
    let mut p = guess;
    for _ in 0..12 {
        let (v, dv) = w.vel(q, p);
        let v = out.sel(v, v.min(zero));
        let i2 = ic2.mul(v).mul(v);
        let l = kk.mul(v).mul(v).mul(one.add(i2));
        let f = p.sub(rp).add(p.mul(l)).sub(z.mul(v.sub(ul)));
        let df = one.add(l).add(k(2.0).mul(p).mul(kk).mul(v).mul(one.add(i2).add(i2)).sub(z).mul(dv));
        let n = p.sub(f.div(df)).max(k(0.2).mul(p));
        let e = n.sub(p).abs();
        p = n;
        if !e.gt(k(TOL).mul(p)).any() { break; }
    }
    let (v, _) = w.vel(q, p);
    let (rho, _, _) = w.rho_at(q, p);
    let (mut po, mut vo, mut ro) = (p, v, rho);
    let ch = out.and(w.choked(q, p, v, rho));
    if ch.any() { w.sonic(gd, ch, &mut po, &mut vo, &mut ro); }
    let vo = vo.max(zero);
    // entree : au plus le col sonique du reservoir
    let vm = k(0.98).mul(q.g.mul(q.r).mul(rt).mul(q.tc).sqrt());
    let vi = v.min(zero).max(zero.sub(vm));
    let v = out.sel(vo, vi);
    let p = out.sel(po, p);
    let v2 = v.mul(v).mul(q.icp);
    let ri = p.div(q.r.mul(rt.sub(v2)));
    let rho = out.sel(ro, ri);
    Out4 { md: a.mul(rho).mul(v), p, v, rho, t0: out.sel(p.div(q.r.mul(ro)).add(v2), rt) }
}

/// Un orifice isole (tests et verifications) : meme noyau que le reseau.
pub fn orifice_end(gm: &Gam, w: &Inside, a: f64, ae: f64, res: &Reservoir, ez: EndZ) -> EdgeSol {
    let q = Gv::new(gm);
    let g = res.gam.g;
    let r = Res4 { p: sp(res.p), t: sp(res.t), ir: sp(1.0 / res.gam.r), ig: sp(1.0 / g), ex: sp((g - 1.0) / g), c: sp(2.0 * g / (g - 1.0)),
                   tc: sp(2.0 / (g + 1.0)), psi: sp(res.gam.psi2c) };
    let (o, _) = orifice4(&q, &In4::new(&q, sp(w.rho), sp(w.v), sp(w.p)), sp(a), sp(ae), &r, sp(ez.z), sp(ez.ul), k(0.0));
    let f = |x: F4| x.arr()[0] as f64;
    let md = f(o.md);
    let (yb, yf) = if md < 0.0 { (res.yb, res.yf) } else { (w.yb, w.yf) };
    EdgeSol { mdot: md, p: f(o.p), v: f(o.v), rho: f(o.rho), t0: f(o.t0), yb, yf }
}

// ------------------------------------------------------------ banc d'extremites ---

#[allow(non_camel_case_types, clippy::upper_case_acronyms)]
#[derive(Clone, Copy)]
#[repr(usize)]
enum B {
    // fixes
    area, sign, lm, rr, irad, kin, ga, side, valid,
    // reservoir vu par chaque extremite
    ae, resp, rest, resb, resf, rir, rig, rex, rc, rtc, rpsi,
    // inertance de bouche ; amorce : position relative de la solution entre paroi et reservoir
    ul, phi,
    // etat interieur
    rho, v, p, yb, yf, c, irho, ip, irc, pw,
    // solution a la face
    op, ov, orho, omd, ot0, ob, of,
    // moyennes sur le pas : (masse, m T0, m yb, m yf) sortantes puis entrantes, puis u, rho, T
    m1, t1, b1, f1, m2, t2, b2, f2, av, arho, at,
    COUNT,
}

/// Classe d'une extremite (ordre de rangement).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndClass { Port, Throttled, Open, Wall, Junction(usize) }

/// Description d'une extremite pour `EndBank::new`.
#[derive(Clone, Copy, Debug)]
pub struct EndDef {
    pub class: EndClass,
    pub cell: usize,
    pub right: bool,
    pub area: f64,
    /// +1 : le conduit arrive au noeud, -1 : il en part
    pub side: f64,
    /// chambre (rayonnement flasque) ou air libre
    pub flanged: bool,
    pub k_in: f64,
}

/// Etat persistant d'une liaison.
#[derive(Clone, Debug)]
pub struct JunctionState {
    pub p: f64,
    /// temperature totale et composition du melange
    pub t0: f64,
    pub yb: f64,
    pub yf: f64,
    vb_p: f32, // elan recu par les conduits partants
    vb_m: f32, // ... par les conduits arrivants
    off: f32,  // ecart entre la solution et l'estimation acoustique, au pas precedent
    start: usize,
    n: usize,
}

/// Toutes les extremites d'un graphe, rangees par classe et par paquets de 4.
pub struct EndBank {
    st: usize,
    b: Vec<f32>,
    q: Gv,
    g: f64,
    /// case de grille : etat predit, face, fantome, cellule (indices absolus dans le tampon de la grille)
    edge_at: Vec<u32>,
    face_at: Vec<u32>,
    ghost: Vec<u32>,
    cell: Vec<u32>,
    /// extremite -> rang
    pub slot: Vec<usize>,
    real: Vec<u32>,
    /// fins des plages Port, Throttled, Open, Wall
    lim: [usize; 4],
    pub junctions: Vec<JunctionState>,
}

macro_rules! at { ($s:ident, $f:ident, $i:expr) => { $s.b[B::$f as usize * $s.st + $i] } }

impl EndBank {
    pub fn new(gm: &Gam, grid: &Grid, defs: &[EndDef], n_junctions: usize) -> EndBank {
        let mut slot = vec![0; defs.len()];
        let mut n = 0;
        let mut lim = [0; 4];
        for (c, cl) in [EndClass::Port, EndClass::Throttled, EndClass::Open, EndClass::Wall].into_iter().enumerate() {
            for (e, d) in defs.iter().enumerate() { if d.class == cl { slot[e] = n; n += 1; } }
            n = (n + 3) & !3;
            lim[c] = n;
        }
        let mut junctions = Vec::new();
        for j in 0..n_junctions {
            let start = n;
            for (e, d) in defs.iter().enumerate() { if d.class == EndClass::Junction(j) { slot[e] = n; n += 1; } }
            junctions.push(JunctionState { p: 101_325.0, t0: 300.0, yb: 0.0, yf: 0.0, vb_p: 0.0, vb_m: 0.0, off: 0.0, start, n: n - start });
            n = (n + 3) & !3;
        }
        let gs = grid.s.stride;
        let mut s = EndBank {
            st: n, b: vec![0.0; n * B::COUNT as usize], q: Gv::new(gm), g: gm.g,
            // rangs de bourrage : cases neutres 0..2 de la grille, jamais lues par les cellules
            edge_at: vec![(F::lr as usize * gs) as u32; n], face_at: vec![(F::fr as usize * gs + 1) as u32; n],
            ghost: vec![2; n], cell: vec![0; n], real: slot.iter().map(|&x| x as u32).collect(), slot, lim, junctions,
        };
        for i in 0..n {
            at!(s, sign, i) = 1.0; at!(s, irad, i) = 1.0; at!(s, lm, i) = 1.0; at!(s, rr, i) = 1.0;
            at!(s, op, i) = 1e5; at!(s, orho, i) = 1.2; at!(s, ot0, i) = 300.0;
        }
        for (e, d) in defs.iter().enumerate() {
            let i = s.slot[e];
            s.edge_at[i] = ((if d.right { F::rr } else { F::lr }) as usize * gs + d.cell) as u32;
            s.face_at[i] = (F::fr as usize * gs + d.cell + d.right as usize) as u32;
            s.ghost[i] = if d.right { d.cell + 1 } else { d.cell - 1 } as u32;
            s.cell[i] = d.cell as u32;
            at!(s, area, i) = d.area as f32;
            at!(s, sign, i) = if d.right { 1.0 } else { -1.0 };
            at!(s, side, i) = d.side as f32;
            at!(s, valid, i) = 1.0;
            at!(s, irad, i) = (1.0 / (d.area / std::f64::consts::PI).sqrt()) as f32;
            // Impedance de rayonnement : masse ajoutee en parallele d'une resistance.
            // Tube non flasque : 0,613 a et Re Z = (ka)^2/4 ; flasque : 0,82 a et (ka)^2/2.
            let (l, r) = if d.flanged { (0.82, 1.345) } else { (0.6133, 1.504) };
            at!(s, lm, i) = l; at!(s, rr, i) = r;
            at!(s, kin, i) = d.k_in as f32;
            at!(s, ga, i) = d.area as f32 * grid.s.g(F::iabar, d.cell);
        }
        for i in 0..n { s.set_reservoir(i, &Reservoir { p: 101_325.0, t: 300.0, yb: 0.0, yf: 0.0, gam: *gm }); }
        assert!(s.b.len() == n * B::COUNT as usize && s.edge_at.iter().all(|&x| x as usize + 4 * gs < grid.s.buf.len()));
        s
    }

    pub fn set_reservoir(&mut self, i: usize, r: &Reservoir) {
        let g = r.gam.g as f32;
        let ig = 1.0 / g;
        at!(self, rir, i) = 1.0 / r.gam.r as f32;
        at!(self, rig, i) = ig;
        at!(self, rex, i) = 1.0 - ig;
        at!(self, rc, i) = 2.0 * g / (g - 1.0);
        at!(self, rtc, i) = 2.0 / (g + 1.0);
        at!(self, rpsi, i) = r.gam.psi2c as f32;
        self.set_reservoir_state(i, r);
    }
    /// Sans changer le gaz (gamma, R).
    #[inline] pub fn set_reservoir_state(&mut self, i: usize, r: &Reservoir) {
        at!(self, resp, i) = r.p as f32;
        at!(self, rest, i) = r.t as f32;
        at!(self, resb, i) = r.yb as f32;
        at!(self, resf, i) = r.yf as f32;
    }
    #[inline] pub fn set_ae(&mut self, i: usize, ae: f64) { at!(self, ae, i) = ae as f32; }

    pub fn sol(&self, i: usize) -> EdgeSol {
        EdgeSol { mdot: at!(self, omd, i) as f64, p: at!(self, op, i) as f64, v: at!(self, ov, i) as f64, rho: at!(self, orho, i) as f64,
                  t0: at!(self, ot0, i) as f64, yb: at!(self, ob, i) as f64, yf: at!(self, of, i) as f64 }
    }
    /// Recale la solution de face sur la cellule voisine.
    pub fn sync(&mut self, grid: &Grid) {
        for r in 0..self.real.len() {
            let i = self.real[r] as usize;
            let w = grid.cell(self.cell[i] as usize);
            at!(self, omd, i) = 0.0;
            at!(self, op, i) = w.p as f32;
            at!(self, ov, i) = w.u as f32 * at!(self, sign, i);
            at!(self, orho, i) = w.rho as f32;
            at!(self, ot0, i) = (w.p / (w.rho * R_GAS)) as f32;
            at!(self, ob, i) = w.yb as f32;
            at!(self, of, i) = w.yf as f32;
        }
    }

    /// Debit moyen, et (m, T0, yb, yf) du sens dominant.
    pub fn mean_flow(&self, i: usize) -> (f64, f64, f64, f64) {
        let (a, b) = (at!(self, m1, i), at!(self, m2, i));
        let m = a as f64 + b as f64;
        let (q, t, y, f) = if m >= 0.0 { (a, at!(self, t1, i), at!(self, b1, i), at!(self, f1, i)) }
                           else { (b, at!(self, t2, i), at!(self, b2, i), at!(self, f2, i)) };
        if q == 0.0 { return (0.0, at!(self, ot0, i) as f64, at!(self, ob, i) as f64, at!(self, of, i) as f64); }
        let iq = 1.0 / q as f64;
        (m, t as f64 * iq, y as f64 * iq, f as f64 * iq)
    }
    pub fn mean_mdot(&self, i: usize) -> f64 { at!(self, m1, i) as f64 + at!(self, m2, i) as f64 }
    /// (u, rho, T) moyens a la face d'une bouche.
    pub fn mean_face(&self, i: usize) -> (f64, f64, f64) { (at!(self, av, i) as f64, at!(self, arho, i) as f64, at!(self, at, i) as f64) }
    pub fn clear_means(&mut self) { let a = B::m1 as usize * self.st; self.b[a..].fill(0.0); }

    /// Cellules fantomes : extrapolation lineaire de l'etat de face, bornee.
    #[inline(never)] pub fn ghosts(&self, grid: &mut Grid) {
        let (st, gs) = (self.st, grid.s.stride);
        assert!(grid.s.buf.len() == gs * F::COUNT as usize);
        let gb = grid.s.buf.as_mut_ptr();
        let bp = self.b.as_ptr();
        // SURETE : cases ghost/cell < gs par construction (`new`), rangs < st.
        unsafe {
            for r in 0..self.real.len() {
                let i = *self.real.get_unchecked(r) as usize;
                let (g, c) = (*self.ghost.get_unchecked(i) as usize, *self.cell.get_unchecked(i) as usize);
                let o = |x: B| *bp.add(x as usize * st + i);
                let w = |x: F, j: usize| gb.add(x as usize * gs + j);
                let ex = |a: f32, c: f32| { let y = a + a - c; let lo = 0.4 * c; let hi = 2.5 * c; let y = if y > lo { y } else { lo }; if y < hi { y } else { hi } };
                *w(F::r, g) = ex(o(B::orho), *w(F::r, c));
                *w(F::p, g) = ex(o(B::op), *w(F::p, c));
                *w(F::u, g) = 2.0 * o(B::ov) * o(B::sign) * o(B::ga) - *w(F::u, c);
                // deuxieme fantome : prolongement lineaire
                let g2 = 2 * g - c;
                *w(F::p, g2) = ex(*w(F::p, g), *w(F::p, c));
                *w(F::u, g2) = 2.0 * *w(F::u, g) - *w(F::u, c);
                *w(F::r, g2) = *w(F::r, g);
                *w(F::b, g) = o(B::ob);
                *w(F::f, g) = o(B::of);
            }
        }
    }

    /// Lit les etats predits, resout tous les bords, ecrit les flux. `h` : sous-pas, `wt` = h / pas.
    pub fn solve(&mut self, grid: &mut Grid, h: f64, wt: f64) {
        self.gather(grid);
        self.simple_ends(h);
        for j in 0..self.junctions.len() { self.junction(j); }
        self.scatter(grid, wt);
    }

    #[inline(never)] fn gather(&mut self, grid: &Grid) {
        let (st, gs) = (self.st, grid.s.stride);
        let gb = grid.s.buf.as_ptr();
        let bp = self.b.as_mut_ptr();
        assert!(self.edge_at.len() == st && self.b.len() == st * B::COUNT as usize);
        // SURETE : edge_at + 4 gs < taille du tampon (verifie dans `new`, la grille ne change pas de taille).
        unsafe {
            for i in 0..st {
                let e = gb.add(*self.edge_at.get_unchecked(i) as usize);
                *bp.add(B::rho as usize * st + i) = *e;
                *bp.add(B::v as usize * st + i) = *e.add(gs);
                *bp.add(B::p as usize * st + i) = *e.add(2 * gs);
                *bp.add(B::yb as usize * st + i) = *e.add(3 * gs);
                *bp.add(B::yf as usize * st + i) = *e.add(4 * gs);
            }
        }
    }
    #[inline(always)] fn ld(&self, f: B, i: usize) -> F4 {
        debug_assert!(i + 4 <= self.st);
        // SURETE : i multiple de 4 < st, st multiple de 4, tampon de COUNT x st valeurs.
        unsafe { F4::load(self.b.as_ptr().add(f as usize * self.st + i)) }
    }
    #[inline(always)] fn sv(&mut self, f: B, i: usize, x: F4) {
        debug_assert!(i + 4 <= self.st);
        // SURETE : idem.
        unsafe { x.store(self.b.as_mut_ptr().add(f as usize * self.st + i)) }
    }
    #[inline(always)] fn store_out(&mut self, i: usize, o: &Out4, yb: F4, yf: F4) {
        let into = k(0.0).gt(o.md); // entre dans le conduit : composition du reservoir
        let (rb, rf) = (self.ld(B::resb, i), self.ld(B::resf, i));
        self.sv(B::omd, i, o.md); self.sv(B::op, i, o.p); self.sv(B::ov, i, o.v); self.sv(B::orho, i, o.rho); self.sv(B::ot0, i, o.t0);
        self.sv(B::ob, i, into.sel(rb, yb)); self.sv(B::of, i, into.sel(rf, yf));
    }
    #[inline(always)] fn inside(&self, i: usize) -> In4 {
        In4::new(&self.q, self.ld(B::rho, i), self.ld(B::v, i).mul(self.ld(B::sign, i)), self.ld(B::p, i))
    }

    #[inline(never)] fn simple_ends(&mut self, h: f64) {
        let q = self.q;
        let [np, nt, no, nw] = self.lim;
        let h = sp(h);
        let mut i = 0;
        while i < nw {
            let w = self.inside(i);
            let (yb, yf) = (self.ld(B::yb, i), self.ld(B::yf, i));
            let area = self.ld(B::area, i);
            let o = if i >= no { wall4(&q, &w) } else {
                let ae = self.ld(B::ae, i);
                let mouth = i >= np;
                if !mouth && !ae.gt(k(0.0)).any() { wall4(&q, &w) } else {
                    let (z, ul, kap) = if mouth {
                        let rr = self.ld(B::rr, i);
                        let kap = rr.div(self.ld(B::lm, i)).mul(w.c).mul(h).mul(self.ld(B::irad, i));
                        (rr.mul(w.rho).mul(w.c).div(k(1.0).add(kap)), self.ld(B::ul, i), kap)
                    } else { (k(0.0), k(0.0), k(0.0)) };
                    let (rp, rt) = (self.ld(B::resp, i), self.ld(B::rest, i));
                    let o = if i < nt {
                        let r = Res4 { p: rp, t: rt, ir: self.ld(B::rir, i), ig: self.ld(B::rig, i), ex: self.ld(B::rex, i), c: self.ld(B::rc, i),
                                       tc: self.ld(B::rtc, i), psi: self.ld(B::rpsi, i) };
                        let (o, phi) = orifice4(&q, &w, area, ae, &r, z, ul, self.ld(B::phi, i));
                        self.sv(B::phi, i, phi);
                        o
                    } else { open4(&q, self.g, &w, area, rp, rt, z, ul, self.ld(B::kin, i), self.ld(B::op, i)) };
                    if mouth { self.sv(B::ul, i, ul.add(kap.mul(o.v)).div(k(1.0).add(kap))); }
                    o
                }
            };
            self.store_out(i, &o, yb, yf);
            i += 4;
        }
    }

    /// Liaison de N conduits : masse et enthalpie totale conservees, pertes de melange. L'elan n'est transmis
    /// qu'entre conduits de cotes opposes (`side`).
    #[inline(never)] fn junction(&mut self, j: usize) {
        let q = self.q;
        let (zero, one) = (k(0.0), k(1.0));
        let JunctionState { start, n, .. } = self.junctions[j];
        if n == 0 { return; }
        let end = start + ((n + 3) & !3);
        if n == 1 {
            let w = self.inside(start);
            let o = wall4(&q, &w);
            let (yb, yf) = (self.ld(B::yb, start), self.ld(B::yf, start));
            self.store_out(start, &o, yb, yf);
            let s = self.sol(start);
            let t = &mut self.junctions[j];
            t.p = s.p; t.t0 = s.t0; t.yb = s.yb; t.yf = s.yf;
            return;
        }
        let cos = if n == 2 { 1.0f32 } else { 0.95 };
        let mut pn = self.junctions[j].p as f32;
        let mut t0 = self.junctions[j].t0 as f32;
        let (mut vb_p, mut vb_m) = (self.junctions[j].vb_p, self.junctions[j].vb_m);
        // la solution est encadree par les pressions de paroi : tous fournisseurs / tous receveurs
        let (mut lo, mut hi) = (f32::INFINITY, 0.0f32);
        let (mut sy, mut sp) = (zero, zero);
        let mut i = start;
        while i < end {
            let w = self.inside(i);
            let ok = self.ld(B::valid, i).gt(zero);
            lo = lo.min(ok.sel(w.pw, k(f32::INFINITY)).hmin());
            hi = hi.max(ok.sel(w.pw, zero).hmax());
            self.sv(B::v, i, w.v); self.sv(B::c, i, w.c); self.sv(B::irho, i, w.irho); self.sv(B::ip, i, w.ip); self.sv(B::irc, i, w.irc); self.sv(B::pw, i, w.pw);
            // debit acoustique : A rho (pw - pn) / (rho c)
            let y = self.ld(B::area, i).mul(w.rho).mul(w.irc);
            sy = sy.add(y);
            sp = sp.add(y.mul(w.pw.sub(k(pn))));
            i += 4;
        }
        // amorce : estimation acoustique + ecart observe au pas precedent
        let old = pn;
        let est = pn + sp.sum() / sy.sum();
        pn = est + self.junctions[j].off;
        let mut i = start;
        while i < end {
            let g = self.ld(B::op, i).add(k(pn - old));
            self.sv(B::op, i, g.max(self.ld(B::pw, i)));
            i += 4;
        }
        if !(pn >= lo && pn <= hi) { pn = 0.5 * (lo + hi); }
        for _ in 0..14 {
            let (mut sm, mut sd, mut mi, mut hm, mut jp, mut jm, mut rm) = (zero, zero, zero, zero, zero, zero, zero);
            let pv = k(pn);
            let it0 = k(1.0 / t0);
            let (vp, vm) = (k(vb_p), k(vb_m));
            let mut i = start;
            while i < end {
                let w = In4 { rho: self.ld(B::rho, i), v: self.ld(B::v, i), p: self.ld(B::p, i), c: self.ld(B::c, i), irho: self.ld(B::irho, i),
                              ip: self.ld(B::ip, i), irc: self.ld(B::irc, i), pw: self.ld(B::pw, i) };
                let a = self.ld(B::area, i); // nulle sur les rangs de bourrage
                let left = self.ld(B::side, i).gt(zero);
                let sup = w.pw.gt(pv);
                let mut p = sup.sel(pv, self.ld(B::op, i).max(w.pw));
                let (v, dv) = w.vel(&q, p);
                // fournisseur : jet a la pression du noeud (ou bloque)
                let mut vs = v;
                let (mut rs, _, _) = w.rho_at(&q, p);
                let ch = sup.and(w.choked(&q, p, v, rs));
                let mut free = one;
                if ch.any() { w.sonic(self.g, ch, &mut p, &mut vs, &mut rs); free = ch.sel(zero, one); }
                let i_rt = rs.div(p); // 1 / (R T)
                let ms = a.mul(rs).mul(vs);
                let ts = vs.mul(vs).mul(q.icp).add(one.div(q.r.mul(i_rt)));
                let ds = free.mul(a).mul(rs.mul(dv).add(vs.mul(i_rt).mul(q.ig)));
                // receveur : acceleration depuis le melange
                let x = zero.sub(v).max(zero);
                let ir = it0.mul(one.add(x.mul(x).mul(q.icp).mul(it0))).mul(q.ir);
                let rr = p.mul(ir);
                let vb = left.sel(vm, vp);
                let slow = vb.gt(x);
                // contraction : perte 0,25 (1 - vb/x) q (raccord soude, non vif)
                let g = slow.sel(rr.mul(x).mul(vb.sub(x)), zero.sub(rr.mul(k(0.5).mul(x.mul(x).sub(vb.mul(vb))).add(k(0.125).mul(x).mul(x.sub(vb))))));
                let dg = slow.sel(rr.mul(vb.sub(x).sub(x)), zero.sub(rr.mul(x.add(k(0.125).mul(x.add(x).sub(vb))))));
                let r = p.sub(pv).sub(g);
                let id = one.div(one.add(dg.mul(dv)).max(k(0.2)));
                let mr = zero.sub(a.mul(rr).mul(x));
                let dr = a.mul(rr.mul(dv).sub(x.mul(ir)));
                let ok = self.ld(B::valid, i).gt(zero);
                let corr = sup.sel(zero, r.mul(id));
                let gain = sup.sel(free, id);
                let (m, dm) = (sup.sel(ms, mr), sup.sel(ds, dr));
                sm = sm.add(m.sub(dm.mul(corr)));
                sd = sd.add(dm.mul(gain));
                let mo = sup.sel(ms, zero);
                mi = mi.add(mo);
                hm = hm.add(mo.mul(ts));
                let mv = mo.mul(vs);
                jp = jp.add(left.sel(mv, zero));
                jm = jm.add(left.sel(zero, mv));
                rm = rm.max(ok.and(sup.sel(zero, r.abs())));
                self.sv(B::op, i, p); self.sv(B::omd, i, m); self.sv(B::ov, i, sup.sel(vs, zero.sub(x))); self.sv(B::orho, i, sup.sel(rs, rr));
                self.sv(B::ot0, i, ts);
                // zones de travail : d m/dp, correction, gain
                self.sv(B::av, i, dm); self.sv(B::arho, i, corr); self.sv(B::at, i, gain);
                i += 4;
            }
            let (sm, sd, mi) = (sm.sum(), sd.sum(), mi.sum());
            if mi > 0.0 { let im = 1.0 / mi; t0 = (hm.sum() * im).max(100.0); vb_p = cos * jp.sum() * im; vb_m = cos * jm.sum() * im; }
            if sm > 0.0 { lo = lo.max(pn) } else { hi = hi.min(pn) }
            let mut np = pn - sm / sd;
            if !(np >= lo && np <= hi) { np = 0.5 * (lo + hi); }
            let dp = np - pn;
            pn = np;
            let done = dp.abs() < 3e-4 * pn && rm.hmax() < TOL * pn;
            let mut i = start;
            while i < end {
                let e = k(dp).mul(self.ld(B::at, i)).sub(self.ld(B::arho, i));
                let p = self.ld(B::op, i);
                if done { let m = self.ld(B::omd, i).add(self.ld(B::av, i).mul(e)); self.sv(B::omd, i, m); }
                self.sv(B::op, i, p.add(e).max(k(0.5).mul(p)).min(k(2.0).mul(p)));
                i += 4;
            }
            if done { break; }
        }
        self.junctions[j].off = pn - est;
        // bilan exact : les receveurs s'alignent sur les fournisseurs
        let (mut mi, mut mo, mut hm, mut b, mut f) = (zero, zero, zero, zero, zero);
        let mut i = start;
        while i < end {
            let m = self.ld(B::omd, i);
            let o = m.max(zero);
            mi = mi.add(o);
            mo = mo.sub(m.min(zero));
            hm = hm.add(o.mul(self.ld(B::ot0, i)));
            b = b.add(o.mul(self.ld(B::yb, i)));
            f = f.add(o.mul(self.ld(B::yf, i)));
            i += 4;
        }
        let (mi, mo) = (mi.sum(), mo.sum());
        let mut i = start;
        if !(mi > 1e-12 && mo > 1e-12) {
            while i < end {
                // la vitesse est deja dans le sens sortant
                let w = In4::new(&q, self.ld(B::rho, i), self.ld(B::v, i), self.ld(B::p, i));
                let o = wall4(&q, &w);
                let (yb, yf) = (self.ld(B::yb, i), self.ld(B::yf, i));
                self.store_out(i, &o, yb, yf);
                i += 4;
            }
            self.junctions[j].p = pn as f64;
            return;
        }
        let im = 1.0 / mi;
        let (tm, bm, fm) = (hm.sum() * im, b.sum() * im, f.sum() * im);
        let fo = k(mi / mo);
        while i < end {
            let m = self.ld(B::omd, i);
            let s = m.gt(zero);
            self.sv(B::omd, i, s.sel(m, m.mul(fo)));
            self.sv(B::ot0, i, s.sel(self.ld(B::ot0, i), k(tm)));
            self.sv(B::ob, i, s.sel(self.ld(B::yb, i), k(bm)));
            self.sv(B::of, i, s.sel(self.ld(B::yf, i), k(fm)));
            i += 4;
        }
        let t = &mut self.junctions[j];
        t.p = pn as f64; t.t0 = t0.max(100.0) as f64; t.yb = bm as f64; t.yf = fm as f64; t.vb_p = vb_p; t.vb_m = vb_m;
    }

    /// Flux aux faces d'extremite et cumul des moyennes publiees.
    #[inline(never)] fn scatter(&mut self, grid: &mut Grid, wt: f64) {
        let q = self.q;
        let (st, gs) = (self.st, grid.s.stride);
        let zero = k(0.0);
        let wt = sp(wt);
        let cp = k(0.5).div(q.icp);
        let (np, no) = (self.lim[0], self.lim[2]);
        assert!(grid.s.buf.len() == gs * F::COUNT as usize && self.face_at.len() == st);
        let gb = grid.s.buf.as_mut_ptr();
        let mut i = 0;
        while i < st {
            let (md, p, v, t0) = (self.ld(B::omd, i), self.ld(B::op, i), self.ld(B::ov, i), self.ld(B::ot0, i));
            let (yb, yf) = (self.ld(B::ob, i), self.ld(B::of, i));
            let m = md.mul(self.ld(B::sign, i));
            let x = [m.arr(), p.mul(self.ld(B::area, i)).add(md.mul(v)).arr(), m.mul(cp).mul(t0).arr(), m.mul(yb).arr(), m.mul(yf).arr()];
            for l in 0..4 {
                // SURETE : face_at = champ fr + case < gs, et fr..ff sont 5 champs consecutifs.
                unsafe {
                    let f = gb.add(*self.face_at.get_unchecked(i + l) as usize);
                    for (c, y) in x.iter().enumerate() { *f.add(c * gs) = y[l]; }
                }
            }
            if i < no {
                let dm = md.mul(wt);
                let (o, n) = (dm.max(zero), dm.min(zero));
                macro_rules! acc { ($f:ident, $x:expr) => { let y = self.ld(B::$f, i).add($x); self.sv(B::$f, i, y); } }
                acc!(m1, o); acc!(m2, n);
                if i < np {
                    acc!(t1, o.mul(t0)); acc!(b1, o.mul(yb)); acc!(f1, o.mul(yf));
                    acc!(t2, n.mul(t0)); acc!(b2, n.mul(yb)); acc!(f2, n.mul(yf));
                } else {
                    let rho = self.ld(B::orho, i);
                    acc!(av, v.mul(wt)); acc!(arho, rho.mul(wt)); acc!(at, p.div(rho.mul(q.r)).mul(wt));
                }
            }
            i += 4;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Approximations sans puissance : ecart au calcul exact < 1e-4 (rapporte au debit critique).
    #[test]
    fn nozzle_approximations() {
        let table = GamTable::new();
        let (mut e_psi, mut e_dpsi, mut e_tab) = (0.0f64, 0.0f64, 0.0f64);
        for i in 0..=56 {
            let g = 1.10 + 0.01 * i as f64 + if i < 56 { 0.0023 } else { 0.0 };
            let crit = g * (2.0 / (g + 1.0)).powf((g + 1.0) / (g - 1.0));
            e_tab = e_tab.max((table.at(g, R_GAS).psi2c / crit - 1.0).abs());
            let xc = (2.0 / (g + 1.0)).powf(g / (g - 1.0));
            for j in 0..=1000 {
                let x1 = -(j as f64) / 1000.0;
                let x = 1.0 + x1;
                let (y, dy) = if x <= xc { (crit, 0.0) } else {
                    let c = 2.0 * g / (g - 1.0);
                    (c * (x.powf(2.0 / g) - x.powf(1.0 + 1.0 / g)), c * (2.0 / g * x.powf(2.0 / g - 1.0) - (1.0 + 1.0 / g) * x.powf(1.0 / g)))
                };
                let (a, b) = psi2(sp(x1), sp(1.0 / g), sp((g - 1.0) / g), sp(2.0 * g / (g - 1.0)), sp(2.0 / (g + 1.0)), sp(crit));
                e_psi = e_psi.max((a.arr()[0] as f64 - y).abs() / crit);
                if (x / xc - 1.0).abs() > 1e-4 { e_dpsi = e_dpsi.max((b.arr()[0] as f64 - dy).abs()); }
            }
        }
        println!("psi2 {e_psi:.1e}, derivee {e_dpsi:.1e}, flux critique tabule {e_tab:.1e}");
        assert!(e_psi < 1e-4 && e_dpsi < 1e-3 && e_tab < 1e-4);
    }
}
