# Reprise : diesel et suralimentation

## Fait
- `crates/core/src/turbo.rs` : compresseur, turbine (géométrie variable ou wastegate), arbre, échangeur, soupape de décharge, EGR haute pression.
- `crates/core/src/diesel.rs` : rampe commune (pilote + principale), limite de fumée, auto-inflammation, combustion prémélangée puis par diffusion, calculateur (ralenti par la quantité, régime maxi, pompe HP).
- Accroches dans network, engine, cylinder, fuel, dyno, acoustics, presets, wasm, cli. Physique décrite à la fin de `docs/ARCHITECTURE.md`.
- Preset `presets/i4-k9k.json` (Renault K9K 836, 1.5 dCi 110), sources dans `docs/PRESETS.md`. Démo : `docs/audio/k9k_demo.wav`.
- Tests : `crates/core/tests/diesel_turbo.rs` (8), dont un turbo essence à wastegate et des réglages extrêmes.

## Résultats contre constructeur (banc, qualité 1)
| | simulé | constructeur |
|---|---|---|
| Couple à 1750 tr/min | 240 Nm | 240 Nm |
| Puissance à 4000 tr/min | 78,5 kW | 81 kW |

Hors données constructeur : 1000 tr/min 109 Nm, 1500 195 Nm, 2500 environ 232 Nm. À 1750 et 4000 : Pmax 153 et 141 bar, lambda 1,37 et 1,38, échappement 969 et 1095 K. CSE mini 215 g/kWh (haut de la cible 200-215).
Direct : démarrage 0,5 s, ralenti 798-803 tr/min, régime maxi 5048, retour en 2,5 s (creux 756).

La courbe de pleine charge, la pression visée, le turbo et l'avance sont des estimations réglées pour approcher ces chiffres : l'accord valide le modèle, il ne le prédit pas. Idem pour les constantes de mélange de `diesel.rs`.

## Champs pour l'interface
- DynoPoint (null sans objet) : `boost_bar, boost_target_bar, turbo_rpm, turbine_in_bar, turbine_in_k, turbine_out_bar, compressor_out_bar, compressor_out_k, compressor_eff, turbine_eff, turbine_opening, egr, injected_mg, rail_bar, smoke_limited` ; toujours : `dpdtheta_bar_deg`.
- `live_state`, en fin de liste (0 sans objet) : `boost_bar, boost_target_bar, turbo_rpm, turbine_opening, turbine_in_bar, turbine_in_k, compressor_out_k, injected_mg, rail_bar, egr`.
- Sondes : `in:compressor, in:cooler, in:cooled, ex:turbine-out`. Configuration : blocs `turbo` et `fueling.diesel`.

## Reste à faire
- Interface : éditer `turbo` et `fueling.diesel` ; masquer allumage, cliquetis et injecteurs essence en diesel ; afficher les nouveaux champs. Rien n'a été fait dans `web/`.
- 1500 tr/min pleine charge : point « non convergé » (régulation près du pompage). À 1250, l'air de la bouche et celui des soupapes diffèrent de 6 % sur la mesure.
- Son : personne ne l'a écouté. Au ralenti, le claquement (1-4 kHz) est environ 20 dB sous le grave de l'échappement et de l'admission ; monter le gain mécanique s'il manque. Admission à 82 dB au ralenti, surtout du grave : à vérifier.
- Ralenti : environ 3 mg par coup, sans doute bas (accessoires non modélisés).
- Essence turbo : modèle testé, aucun preset. Turbo sur 2 temps refusé.

## Commandes
```
cargo run --release -p enginesim-cli -- dyno i4-k9k --quality 1 --rpm 1000,1750,2500,4000
cargo run --release -p enginesim-cli -- run i4-k9k
cargo run --release -p enginesim-cli -- log i4-k9k --seconds 13 --throttle 1 --at 4 --off 7
cargo run --release -p enginesim-cli -- wav i4-k9k --free --seconds 15 --out docs/audio/k9k_demo.wav
cargo test --release -p enginesim-core --test diesel_turbo -- --nocapture
cargo build --release -p enginesim-wasm --target wasm32-unknown-unknown && node crates/wasm/test.mjs
```

## Pièges
- Les presets sont embarqués à la compilation : recompiler après modification, ou passer le chemin du .json au CLI.
- `boost_target` trop haute à bas régime : aubages fermés, pompage, couple en baisse. Baisser la cible avant de toucher au modèle.
- `turbine_node` doit recevoir tous les cylindres (jonction finale, pas une liaison partielle d'un 4-2-1).
- Sans turbo, `Network.air` vaut `None` : l'essence atmosphérique doit rester identique au bit près.
- Fins de ligne CRLF : les normaliser avant un `git merge-file`, sinon tout le fichier entre en conflit.

## Non-régression
Comparaisons faites avant et après la fusion, avec les presets du 24/12 vers 16 h 10 :
- banc : 35 presets essence, 279 points, qualité 0, aucun écart dans le CSV ;
- son en direct : i1, i6-n52 et boxer-4, 6 s chacun, fichiers identiques au bit près.

Tests lancés dans le dépôt après la fusion (16 h 27 à 16 h 40, d'autres agents modifiaient des presets) :
- `cargo test --release --workspace` : aucun échec, 5 tests ignorés d'origine. Deux tests de `thermo_network` (v6-90, richesse) échouaient avant ma fusion comme après ; ils passent depuis la retouche du preset v6-90 par le calibrage.
- `node crates/wasm/test.mjs` : presets et fuite mémoire passés ; configurations aléatoires et vitesse NON vérifiées (arrêté avant la fin).
- Temps réel (natif, 20 mm) : K9K 0,61 s de calcul par seconde, i4 0,51, sur une machine chargée. En wasm dans le navigateur : non mesuré.

Sur la branche `wip/diesel` : seule la compilation (tests compris) a été vérifiée, les tests n'y ont pas été relancés.
