# Reprise : moteur 2 temps

État au 24/12/2026. **Code pas encore fusionné dans le dépôt** : il est dans la copie de travail
`C:\Users\micke\AppData\Local\Temp\claude\s\157835846160\scratchpad\deuxtemps` (à emporter si cette ligne est encore là).

## Fait
- `crates/core/src/twostroke.rs` (lumières, valve, carter 0D, transferts, balayage à deux zones, contrôle de configuration) et `reed.rs` (clapets dynamiques, jupe, distributeur).
- Accroches : cylinder, engine (vis de ralenti `idle_screw`), fuel (puits d'aiguille primaire), network (`set_crankcase`, sondes `cc:N` et `tr:N`), dyno, mechanics, presets, wasm.
- Préréglage `presets/i1-2t-125.json` (Aprilia RS 125, Rotax 122), tests `crates/core/tests/twostroke.rs`, sections dans ARCHITECTURE.md et PRESETS.md.
- Copie déjà resynchronisée avec le dépôt après la livraison DIESEL.

## Mesuré
- Banc : 16,7 Nm à 9400 (réf. 17,0 à 9750) ; 17,0 kW à 9750 (réf. 17,6 à 10000).
- Direct : démarre en 1,1 s, ralenti moyen 1425 (1103 à 1752), rupteur atteint, retour sans caler.
- Accord du pot (centre de la plage de puissance) : allongé 8650, origine 10100, raccourci 11100 tr/min.
- Bicylindre fictif : allumages tous les 180°, 32,0 Nm contre 15,9 en mono à 9000.
- wasm sous node (avant la livraison DIESEL) : tout est bon, fuzz compris.
- 4 temps (avant la livraison DIESEL) : sorties identiques sur les 20 préréglages comparés ; comparaison à refaire sur tous.

## En cours
- Tests complets et comparaison 4 temps sur le code resynchronisé.

## Reste à faire
1. Fusion à trois voies vers le dépôt, puis tous les tests et le wasm dans le dépôt.
2. `docs/audio/2t125_demo.wav`.
3. Interface : afficher les champs 2 temps (`two_stroke` dans describe et banc, scalaires `scavenging_eff, trapping_eff, delivery_ratio, p_crank_bar`).

## Commandes
- `cargo test --release -p enginesim-core --test twostroke -- --nocapture`
- `cargo run --release -p enginesim-cli -- dyno i1-2t-125` (aussi `run`, `log`, `trace`)
- `cargo run --release -p enginesim-cli -- wav i1-2t-125 --free --seconds 15 --dx-mm 10 --out docs/audio/2t125_demo.wav`
- `cargo build --release --target wasm32-unknown-unknown -p enginesim-wasm`, puis `node crates/wasm/test.mjs`

## Pièges
- Fins de ligne : le dépôt mélange CRLF et LF ; normaliser en LF avant `git merge-file`.
- 2 temps : `lift_in` et `lift_ex` sont des sections en mm², pas des levées. Pas de masses de soupapes dans `describe`.
- Le banc 2 temps monte en régime avant la mesure (`warm_up`) : lancé pot froid près de l'accord, le moteur reste éteint.
- Diagramme, lumières, clapets et cotes du pot sont estimés (aucune cote publiée trouvée).
- Échecs constatés avant la livraison DIESEL, présents aussi sans le 2 temps : `energie` (i1 au démarreur), `thermo_network` (v6-90). À revérifier.
