# Reprise : moteur 2 temps

État au 24/12/2026. Code complet sur la branche `wip/deux-temps`, partie de la photo du dépôt de 16 h 40 (DIESEL inclus).
Pas encore fusionné dans `main`. `cargo check --all-targets` passe.

## Fait
- `crates/core/src/twostroke.rs` (lumières, valve, carter 0D, transferts, balayage à deux zones, contrôle de configuration) et `reed.rs` (clapets dynamiques, jupe, distributeur).
- Accroches : cylinder, engine (vis de ralenti `idle_screw`), fuel (puits d'aiguille primaire), network (`set_crankcase`, sondes `cc:N` et `tr:N`), dyno, mechanics, presets, wasm.
- Préréglage `presets/i1-2t-125.json` (Aprilia RS 125, Rotax 122), tests `crates/core/tests/twostroke.rs`, sections dans ARCHITECTURE.md et PRESETS.md.
- `docs/audio/2t125_demo.wav` : démarrage, ralenti, deux coups de gaz (généré juste avant la fusion DIESEL).

## Mesuré
- Banc : 16,7 Nm à 9400 (réf. 17,0 à 9750) ; 17,0 kW à 9750 (réf. 17,6 à 10000).
- Direct : démarre en 1,1 s, ralenti moyen 1425 (1103 à 1752), rupteur atteint, retour sans caler.
- 3000 à 5000 tr/min et très faible charge : points de banc souvent non convergés (irrégularité cycle à cycle).
- Accord du pot (centre de la plage de puissance) : allongé 8650, origine 10100, raccourci 11100 tr/min.
- Bicylindre fictif : allumages tous les 180°, 32,0 Nm contre 15,9 en mono à 9000.
- Son à 10000 tr/min : ordres entiers dominants (5 et 6), demi-ordres au moins 28 dB plus bas, comme attendu avec une combustion par tour.
- Coût du direct proche de celui du mono 4 temps (0,59 contre 0,51 du temps réel, PC très chargé).
- wasm sous node, avant la fusion DIESEL : tout est bon, fuzz compris.
- Tests du 2 temps avant la fusion DIESEL : les 12 passent (le 12e après correction du test lui-même).

Le banc et le cycle démarrage-ralenti-rupteur ont été remesurés après la fusion DIESEL : mêmes valeurs. Le reste ne l'a pas été.

## Non validé
- **4 temps inchangé** : sorties identiques sur 25 préréglages avant la fusion DIESEL. Les suivants (V4, V6, V8, V16, V2, VR6) ne sont pas vérifiés : v4-90-180, v4-90-360 et v6-60 sont sortis « différents », mais pendant que les programmes et les préréglages changeaient. À refaire sur tous, contre un programme compilé sans le 2 temps.
- Suite de tests complète sur le code fusionné : interrompue pendant `engine_idle`. Les suites passées avant sont vertes (dont `diesel_turbo`, `energie`).
- wasm et `crates/wasm/test.mjs` sur le code fusionné (38 scalaires).
- `thermo_network` (v6-90) échouait aussi sans le 2 temps ; ce préréglage a changé depuis, à revérifier.

## Reste à faire
1. Les quatre points ci-dessus, puis fusion dans `main`.
2. Interface : afficher les champs 2 temps (`two_stroke` dans describe et banc ; scalaires `scavenging_eff, trapping_eff, delivery_ratio, p_crank_bar`).
3. Écoute critique du son : jamais faite, seules des mesures existent.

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
