# EngineSim — architecture et contrats

But : simuler un moteur 4T quelconque (essence d'abord, diesel prévu) : gaz 1D compressibles dans
l'admission et l'échappement, cylindre 0D, combustion, alimentation, mécanique. **Le son est la
pression rayonnée aux orifices calculée par la simulation**, jamais un oscillateur ni un échantillon.
Interface en français. Livrable : UN fichier `dist/index.html` autonome (WASM en base64), artefact claude.ai.

Règles : unités SI à l'intérieur, unités suffixées dans la config. `crates/core/src/config.rs` et
`ports.rs` = contrat ; ne pas les modifier sans l'accord du manager. Chaque agent ne touche QUE ses
fichiers. Pas de git. Pas de triche de calibrage : aucun code ne lit `reference` pour ajuster un
résultat, aucun cas particulier par preset. Signaler honnêtement ce qui ne marche pas.

## Temps
Pas fixe dt = 1/fs (fs = 48 kHz typ.) côté Live ; `Network::step` sous-cycle lui-même si CFL > 0,85.
Le balayage banc utilise la même boucle, avec sa propre finesse de maille.

## Modules (core)
### gas.rs + network.rs (GAZ)
Euler 1D à section variable, volumes finis, ordre 2 (MUSCL + limiteur, HLLC ou équivalent), f32 en
structure de tableaux, autovectorisable (simd128). Scalaires transportés : yb (brûlés), yf (carburant
vapeur). Gamma par conduit (admission 1,40 ; échappement 1,33), R=287. Frottement pariétal, échange
thermique (paroi : admission ~ambiante+, échappement ~600-900 K selon position), absorption acoustique.
```rust
pub struct Network { .. }
impl Network {
  pub fn new(cfg: &EngineConfig, dx_m: f64) -> Result<Network, String>; // construit admission + échappement
  pub fn set_throttle(&mut self, open: f64);               // 0..1, section réelle du papillon
  pub fn set_ambient(&mut self, p: f64, t: f64);
  pub fn step(&mut self, dt: f64, cyl: &[CylBoundary], out: &mut [CylFlows]);
  /// injection de carburant vapeur (kg/s) dans la dernière cellule du conduit admission du cylindre i
  pub fn add_fuel(&mut self, i: usize, mdot_vapour: f64);
  /// carburateur : débit d'air (kg/s) au venturi alimentant le cylindre i, et p, rho locales
  pub fn throat(&self, i: usize) -> ThroatState;           // {mdot, p, rho, u}
  pub fn port_state(&self, i: usize) -> (ProbeState, ProbeState); // (admission, échappement) au droit des soupapes
  pub fn probes(&self) -> &[ProbeInfo];                    // chaque niveau : id, libellé, famille, ordre
  pub fn read_probes(&self, out: &mut [ProbeState]);       // ProbeState {p,t,u,yb}
  pub fn outlets(&self) -> &[OutletInfo];                  // échappements + bouches d'admission (section)
  pub fn outlet_flow(&self, k: usize) -> OutletFlow;       // {mdot, u, rho, t} moyens sur le pas
  pub fn pipe_layout(&self) -> &[PipeView];                // id conduit, plage de cellules, dx, pour l'affichage
  pub fn write_pressure(&self, out: &mut [f32]);           // toutes les cellules (bar)
  pub fn cell_count(&self) -> usize;
}
```
Liaisons : N conduits quelconques, conservation masse/énergie, pertes de jonction ; deux conduits de
sections différentes = changement brusque de section. Un nœud Chamber = volume 0D (masse/énergie/espèces).
Outlet : réflexion à pression ambiante avec correction de longueur 0,61 r ; amortissement radiatif.
Soupapes : orifice compressible isentropique (bloqué/non bloqué, dans les deux sens) couplé à la
dernière cellule par caractéristiques.

### valve.rs, fuel.rs, combustion.rs, cylinder.rs (THERMO)
Levée polynomiale lisse (angles donnés à ref_lift), Cd(L/D), section rideau puis section col.
```rust
pub struct CylinderModel; impl {
  pub fn new(cfg:&EngineConfig, i:usize)->Self;
  /// theta_local : 0 = PMH croisement (debut admission), 360 = PMH combustion. 0..720
  pub fn boundary(&self, theta_local: f64, rpm: f64) -> CylBoundary;
  pub fn step(&mut self, dt:f64, theta0:f64, theta1:f64, rpm:f64, v0:f64, v1:f64, flows:&CylFlows, ctl:&CylControl);
  pub fn p(&self)->f64; pub fn t(&self)->f64;
  pub fn telemetry(&self)->CylTelemetry; // dernier cycle : imep, pmep, pmax, angle pmax, lambda, résiduels, ca50, avance, cliquetis (marge), masse air/carburant, EGT
}
pub struct CylControl { pub ignition: bool, pub fuel: bool, pub load: f64, pub ambient_k: f64 }
```
Gamma(T, composition), Woschni, Wiebe dont la durée dépend du régime, lambda, résiduels, alésage,
turbulence (échelle de vitesse piston). Dispersion cycle à cycle légère et déterministe (graine) —
réaliste pour le son. Trait `CombustionModel { fn heat_release(..) }` : `SparkIgnition` complet et
`CompressionIgnition` (délai Hardenberg-Hase + double Wiebe) fonctionnel de base mais non exposé.
Alimentation : `FuelDelivery` — injection port (film pariétal, durée limitée par débit injecteur),
directe, carburateur (Bernoulli au venturi, gicleurs principal/ralenti/air, enrichissement émergent).
Lambda réel = conséquence de la masse d'air piégée et du carburant arrivé, pas une consigne imposée.
Cliquetis : Douaud-Eyzat / Livengood-Wu selon l'octane.

### kinematics.rs, materials.rs, mechanics.rs (MECA)
```rust
pub struct Kinematics; // new(cfg, i) ; fn volume(theta_local)->m3 ; fn dvdtheta ; fn piston_x ; désaxage inclus
pub struct Mechanics;  // new(cfg) ; masses, inertie J(kg.m2), torque_gas/inertia(theta), friction_torque(rpm, p_cyl_mean, load), limites
pub fn describe(cfg:&EngineConfig)->Description; // Serialize : cotes 3D (mm), masses, allumages, équilibrage, alertes
```
Cotes 3D en mm réelles : piston (hauteur, axe), bielle (entraxe, largeur), manetons, tourillons,
soupapes, entraxe cylindres... Chaque matériau : densité, limite élastique, fatigue, facteur de forme.
Équilibrage : forces/couples primaires et secondaires. Limite mécanique estimée (accélération, bielle).

### engine.rs, acoustics.rs, dyno.rs (INTEGRATION)
Boucle complète, vilebrequin à inertie, régulateur de ralenti, rupteur, démarreur, frein ; rayonnement
monopôle dQ/dt + bruit de jet piloté par la turbulence du débit simulé ; balayage régime (convergence
cycle à cycle), traces p(θ) à chaque niveau, spectre par ordres (résolution 0,5 ordre = 1 cycle 720°).

### ABI wasm (crates/wasm) — C brut, sans wasm-bindgen, `instantiate(bytes, {})`
Chaînes : UTF-8 (ptr,len) via `alloc(len)->ptr` / `dealloc(ptr,len)`. Retours JSON : pointeur vers
[u32 longueur LE][octets], à libérer par `free_json(ptr)`. Erreur : `{"error":"..."}`.
- `presets_json()`            -> [{group, ...EngineConfig}]
- `describe(ptr,len)`         -> Description JSON
- `dyno_point(ptr,len,rpm:f64,throttle:f64,quality:u32)` -> DynoPoint JSON
- `live_new(ptr,len,sr:f32,dx_m:f32)` -> handle (0 = erreur, `last_error()` -> JSON)
- `live_free(h)`, `live_set(h, param:u32, value:f32)`, `live_render(h, n:u32)` -> ptr f32 [n G puis n D]
- `live_state(h)` -> ptr f32, disposition donnée par `live_layout(h)` JSON {scalars:[noms], cylinders:{offset,stride,fields}, probes:{offset,stride,...}, cells:{offset,count}, pipes:[...]}
Params live_set : 0 gaz(0..1) 1 frein(Nm) 2 allumage(0/1) 3 démarreur(0/1) 4 mode(0 libre,1 régime imposé)
5 régime imposé 6 gain échappement 7 gain admission 8 gain mécanique 9 distance d'écoute(m)
10+i cylindre i mort(0/1).

DynoPoint : { rpm, throttle, converged, cycles, torque_nm, power_kw, imep_bar, bmep_bar, pmep_bar, fmep_bar,
 ve, lambda, bsfc_g_kwh, egt_k, pmax_bar, pmax_deg, knock_margin, ignition_deg, residual, air_kg_h, fuel_kg_h,
 probes:[{id,label,family,p_mean_bar,p_min_bar,p_max_bar,t_mean_k, trace:[256 pts bar]}],
 cylinders:[{p_trace:[360 pts], v_trace:[360 pts cm3], lift_in, lift_ex, torque_share, ...}], torque_trace:[360],
 orders:[64 x2 niveaux dB SPL à 1 m : ordres 0.5..64], sound_exhaust_db, wave:[1 cycle, f32 rayonné, 2048 pts] }

### Web (UI)
Thread UI ; Worker « live » (boucle temps réel, envoie des blocs audio) ; AudioWorklet lecteur à tampon
(repli ScriptProcessor si CSP) ; pool de Workers « banc » (un régime par tâche). SharedArrayBuffer INDISPONIBLE.
Tout est chargé via Blob URL ; l'artefact interdit : fetch externe, alert, téléchargement direct, window.open.

## Extensions (diesel, 2 temps, suralimentation)
Contrat : `CycleKind`, `TwoStroke`, `Turbo`, `DieselInjection`, `Identity` dans config.rs.
- 2 temps : fenêtre globale 0..720° conservée (2 combustions par cylindre), ordres en multiples du régime.
- 2 temps, modules `twostroke.rs` (lumières, carter 0D, transferts, balayage) et `reed.rs` (clapets, jupe, distributeur). L'admission du réseau débouche dans le carter (`Network::set_crankcase`) ; le cylindre n'échange avec le réseau que par l'échappement. Cycle : de fermeture à fermeture d'échappement. PME = couple x `cycle_rad()` / cylindrée (2π au lieu de 4π).
- 2 temps, affichage : `lift_in` / `lift_ex` portent les sections de transferts et d'échappement en mm² (`Description.two_stroke.trace_unit`) ; sondes `cc:N` (carter) et `tr:N` (transferts) ; `DynoPoint.two_stroke` ; scalaires `scavenging_eff, trapping_eff, delivery_ratio, p_crank_bar` et champ cylindre `p_crank_bar`. Ces champs sont absents ou nuls en 4 temps.
- 2 temps, limites : allumage commandé, carburateur, atmosphérique.
- Turbo : la turbine est placée au nœud d'échappement `turbine_node` ; le compresseur alimente le plenum via l'échangeur.
- Absent = comportement 4T atmosphérique strictement inchangé (bit à bit si possible).
Travail parallèle : base commune `scratchpad/base_v2`, copie isolée par agent, fusion à trois voies
(`git merge-file`) vers le dépôt en fin de tâche, puis tous les tests + non-régression des presets.

### Suralimentation : turbo.rs
Échanges hors conduits entre volumes 0D, une fois par pas (`AirSystem::step`, avant les deux graphes ; `Network.air = None`
sans turbo : rien n'est calculé). Boîte à air -> compresseur -> « Sortie compresseur » -> conduit « Échangeur » (NTU imposé)
-> « Sortie échangeur » -> papillon -> plénum ; nœud `turbine_node` (rendu volumique) -> turbine et wastegate en parallèle ->
« Sortie turbine », d'où partent les conduits du nœud.
- Compresseur : psi(phi) avec limite de pompage dépendant de U2, travail d'Euler, blocage à l'inducteur, inertie de la colonne
  d'air (le pompage émerge). Turbine : ellipse de Stodola, rendement parabolique en U/C0. Arbre : J dω/dt = Ct − Cc − kω.
- Régulation PI sur les aubages (`turbine_area_max_mm2` > min) ou la wastegate ; gardes de survitesse, de contre-pression et de pompage.
  Moteur à papillon : soupape de décharge.
- Banc : inertie d'arbre réduite (`prepare_bench`), l'équilibre ne change pas ; convergence jugée aussi sur l'arbre et la suralimentation.

### Diesel : diesel.rs
- `CommonRail` (dans `FuelDelivery.rail`) : pilote + principale, débit Cd A sqrt(2 rho (p_rampe − p_cyl)), quantité arrêtée après la
  fermeture d'admission et bornée par `smoke_lambda` avec l'air piégé.
- `DieselCombustion` : délai d'Assanis (2003) intégré par injection, part prémélangée (Wiebe), diffusion au rythme du mélange
  (énergie cinétique des jets, forme de Chmela). Ni cliquetis ni avance d'allumage.
- `DieselEcu` : ralenti PI sur la quantité, pédale avec statisme, surcharge au lancement, effacement au régime maxi, rampe dynamique,
  couple de pompe HP ajouté aux frottements. L'air n'est jamais étranglé. EGR haute pression : nœud de turbine -> plénum, refroidie.
- `ignition_kind = compression` exige `fuel = "diesel"`, `fueling.diesel`, un taux >= 11 et 4 temps ; l'EGR exige un turbo.

Champs ajoutés. DynoPoint (null sans objet) : boost_bar, boost_target_bar, turbo_rpm, turbine_in_bar, turbine_in_k, turbine_out_bar,
compressor_out_bar, compressor_out_k, compressor_eff, turbine_eff, turbine_opening, egr, injected_mg, rail_bar, smoke_limited ;
dpdtheta_bar_deg (toujours). `live_state`, scalaires en fin de liste (0 sans objet) : boost_bar, boost_target_bar, turbo_rpm,
turbine_opening, turbine_in_bar, turbine_in_k, compressor_out_k, injected_mg, rail_bar, egr.
Sondes : in:compressor, in:cooler, in:cooled, ex:turbine-out.
