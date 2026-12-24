//! Contrat entre le reseau de gaz (GAZ) et les cylindres (THERMO). Unites SI.

/// Etat du gaz vu par une soupape cote cylindre + section efficace instantanee.
/// Rempli par `Engine` AVANT `Network::step`.
#[derive(Clone, Copy, Debug, Default)]
pub struct CylBoundary {
    pub p: f64,        // Pa
    pub t: f64,        // K
    pub yb: f64,       // fraction massique gaz brules
    pub yf: f64,       // fraction massique carburant vapeur (non brule)
    pub gamma: f64,
    pub r: f64,        // J/kg/K
    pub area_in: f64,  // section efficace Cd*A admission (m2), 0 = fermee
    pub area_ex: f64,  // section efficace Cd*A echappement (m2)
}

/// Flux a travers une soupape, moyens sur le pas. Convention : positif = ENTRE dans le cylindre.
#[derive(Clone, Copy, Debug, Default)]
pub struct PortFlow {
    pub mdot: f64,     // kg/s
    pub t0: f64,       // K, temperature totale du gaz amont transporte
    pub yb: f64,       // composition du gaz amont transporte
    pub yf: f64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct CylFlows {
    pub intake: PortFlow,
    pub exhaust: PortFlow,
}
