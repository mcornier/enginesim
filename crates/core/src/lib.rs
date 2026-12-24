//! Coeur physique du simulateur (aucune dependance navigateur).
pub mod config;
pub mod ports;
pub mod kinematics;   // agent MECA
pub mod materials;    // agent MECA
pub mod mechanics;    // agent MECA (masses, inerties, equilibrage, frottements)
pub mod gas;          // agent GAZ (volumes finis 1D)
pub mod network;      // agent GAZ (graphe conduits/noeuds)
pub mod valve;        // agent THERMO (profils de levee, sections)
pub mod fuel;         // agent THERMO (carburants, injection, carburateur, cartographies)
pub mod turbo;        // agent DIESEL (turbocompresseur, echangeur, EGR)
pub mod diesel;       // agent DIESEL (rampe commune, combustion par compression, calculateur)
pub mod combustion;   // agent THERMO (allumage commande / diesel)
pub mod cylinder;     // agent THERMO (thermodynamique 0D)
pub mod reed;         // 2 temps : clapets, jupe, distributeur rotatif
pub use cylinder::twostroke; // 2 temps : lumieres, carter, transferts, balayage
pub mod engine;       // agent INTEGRATION
pub mod acoustics;    // agent INTEGRATION
pub mod dyno;         // agent INTEGRATION
pub mod presets;      // agent PRESETS (include_str! des JSON)

