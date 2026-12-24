# Reprise : agent CALIBRAGE

État au 24/12/2026, 16 h 40. Détail et tableau complet : `docs/CALIBRATION.md`.

## Fait

- 26 presets d'origine calés sur couple et puissance publiés (géométrie d'échappement et d'admission de `i6` : agent SON).
- Modèle : pertes filtre, papillon et silencieux (`network.rs`), frottement d'accessoires selon la course (`mechanics.rs`),
  démarreur, avance de lancement et réserve de ralenti (`engine.rs`), dose après coupure et λ de ralenti carbu (`fuel.rs`),
  borne d'avance -35° (`cylinder.rs`).
- Tests : `crates/core/tests/tendances.rs` (sens des effets), `crates/core/tests/energie.rs` (pas de création d'énergie).
- Outils : `enginesim calibrate`, `enginesim levels`, `tools/applique-calage.mjs`, `tools/tableau-calage.mjs`.

## Mesuré (avant la fusion DIESEL de 16 h 25)

- Banc : 26/26 à ±5 % en couple et puissance ; médianes 2,1 % et 1,0 % (avant : 6,5 % et 16,4 %).
- `run all` : aucun calage sur 35 presets ; tous les tests verts ; wasm : presets, fuites et fuzz (400 cas) bons.

## Non validé

- Après la fusion DIESEL, la suite de tests a été interrompue par le déménagement : `diesel_turbo`, `energie`, `engine_dyno` et
  `engine_idle` sont verts, les suivants (`gas_network`, `gas_solver`, `tendances`, `thermo_network`...) ne sont **pas** rejoués.
- Banc complet, `run all` et wasm non rejoués après cette fusion : les tableaux de `docs/CALIBRATION.md` datent d'avant.
- Test wasm complet jamais mené au bout : fuzz limité à 400 cas (1500 prévus), section `bench` non exécutée.
- `i6` : à recontrôler si l'agent SON change encore son échappement.

## Reste à faire

0. Rejouer toutes les vérifications ci-dessus.
1. Caler les 9 presets ajoutés. Aucun ne l'est : le premier (`i6-n52`) a été interrompu sans résultat enregistré. Liste (puissance +7 à +44 % avant calage) : `i6-n52 i2-f800 i2-hornet750 i3-tplane i4-cb650r
   i4-xj600 i2-cbf500 i2-cb500f`, puis `i4-cbf1000` en dernier (échappement susceptible de changer).
2. Relancer `calibrate` après l'arrivée des nouvelles cartes de l'agent CONTRÔLE MOTEUR.
3. Ralenti (agent CONTRÔLE MOTEUR) : v12-180 oscille de 800 à 3000 tr/min ; réserve d'avance encore de 38° ; emballement
   après démarrage de 1,1 à 3,1 fois le ralenti ; EGT de ralenti trop haute.
4. Échappement : i6 anormalement discret (78-93 dB de 3000 à 7500 tr/min) ; bruit de jet dominant à haut régime.

## Commandes

```
cargo build --release -p enginesim-cli
enginesim calibrate presets/<id>.json --out calage.json --points 18 --generations 16 [--lock var,var]
node tools/applique-calage.mjs calage.json [--sauf intake,exhaust]
enginesim dyno all --points 18 --detail --csv banc.csv && node tools/tableau-calage.mjs banc.csv
enginesim run all
cargo test --release --no-fail-fast
node tools/build.mjs && node crates/wasm/test.mjs presets && node crates/wasm/test.mjs leak
```

## Pièges

- Calage : plus de 10 min par moteur quand d'autres agents calculent (i6-n52, machine chargée).
- `node crates/wasm/test.mjs` sans argument enchaîne 1500 cas de fuzz et un banc de coût : très long et muet. Donner la section.
- Angles de came à `ref_lift_mm` (1 mm), pas au siège : la première cause d'erreur des données d'origine.
- Une avance retardée quand le régime baisse, ou une réserve de ralenti de 30°, font caler les gros moteurs à plenum.
- Relire le JSON du preset juste avant d'écrire (bloc `identity`) ; ne jamais lire `reference` dans la physique.
- Avant de caler les 9, vérifier dans `docs/PRESETS.md` quels diamètres de papillon sont sourcés, et les verrouiller au besoin.
- `cargo test` lancé par un script survit parfois à l'arrêt de la tâche : contrôler les processus restants.
- Papillons, soupapes, alésage, course et RV sourcés : ne pas les ajuster.
