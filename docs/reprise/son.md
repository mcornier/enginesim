# Reprise : agent SON (24 décembre)

Demandes : (A) i6 peu réaliste, (B) qualité du son qui baisse à partir de 4 cylindres, (C) perte numérique dans les longues lignes.
Tout est sur la branche `wip/son` ; rien d'utile ne reste dans le dossier temporaire.

## Fait
- `acoustics.rs` : le bruit mécanique de chaque cylindre excite les modes du bloc à sa position. Avant, tous les cylindres s'additionnaient en phase en un point. Le bruit du bloc subit aussi l'éloignement de l'auditeur (moteur à 2,5 m ou 0,9 m de plus).
- `presets/i6.json`, bloc `exhaust` : deux lignes, liaison en H, résonateur, silencieux. Longueurs et volumes **estimés**, aucune cote d'origine trouvée.
- `gas.rs` : nouveau schéma. `network.rs` : maille par conduit. `tests/gas_loss.rs` : test de pertes.
- Outils : `crates/core/examples/{son_spectres,son_demo,gaz_cout}.rs`, `tools/banc-wasm.mjs`, `tools/analyse-wav.cjs`.
- `docs/audio/i6_avant.wav`, `i6_apres.wav` : faits avec l'**ancien** schéma de gaz.

## Schéma numérique
- Ondes p ± ρcu transportées à l'ordre 5 en un seul pas, puis HLLC. Limiteur de Suresh-Huynh, sauté si les sauts entre cellules restent sous 0,5 % de la pression. Repli à l'ordre 3 aux marches de section (rapport > 1,5). Deux cellules fantômes par bout.
- `exhaust_dx` : conduits chauds vers 31 mm, aval à la maille demandée. CFL visée 0,93 au lieu de 0,85. Résultat : un sous-pas à 48 kHz au lieu de deux entre 20 et 30 mm sur i1, v2-75, i4, i5, i6, v8-90-cp, v12-60.

Perte du schéma seul en dB, 3 m, 800 K (avant = mesure du manager) :

| maille | 1 kHz avant | 1 kHz après | 2 kHz avant | 2 kHz après |
|---|---|---|---|---|
| 20 mm | -1,0 | 0,0 | -4,7 | -0,1 |
| 25 mm | -1,8 | 0,0 | -9,2 | -0,3 |
| 30 mm | -2,7 | 0,0 | -17,9 | -0,8 |

L'objectif (moins de 1 dB à 2 kHz) est tenu à 800 K. Il ne l'est **pas** à 300 K : -2,1 dB à 20 mm, -6,8 à 25 (admission).
À 300 K et 2 kHz, sauter le limiteur dégrade 25 mm (-3,0 dB avec limiteur partout) ; cause non cherchée.

Coût wasm à 20 mm, avant / après (× temps réel, PC très chargé, à remesurer) : i1 0,49/0,42 ; v2-75 0,73/0,65 ; i4 1,29/0,98 ; i6 7,4/5,4 ; v8-90-cp 12,2/10,4. Une cellule coûte plus cher, mais il y a moitié moins de sous-pas côté échappement.

## Hypothèses
- **Mécanique trop fort : confirmé.** v8-90-fp à 5400 tr/min : bloc 104 dB contre 99 pour l'échappement ; 89 après. Mono : 2 à 3 dB de moins (éloignement).
- **Perte dans les longues lignes : confirmée**, corrigée ci-dessus.
- **Volumes 0D en cascade : confirmé sur l'i6**, probable ailleurs. Échappement à 5500 tr/min : 83 à 91 dB pour vr6-15, i5, v6-60, v6-90, v12-60, contre 110 à 114 pour i3, i4, v2-75.
- **Cylindres trop identiques : plausible.** ±2 % de dispersion remonte les ordres 2,5 et 3,5 de l'i6 de -45/-42 à -28/-27 dB. Non codé (relève de `engine.rs`).
- **Coupures audio, limiteur, stéréo : non tranché.** Aucune mesure dans le navigateur. Corrélation gauche/droite de 0,9 à 1,0 sur la plupart des presets.

## Non validé
- Prototype (avant fusion DIESEL) : `gas_solver`, `gas_network` (dont `fuzz_geometries`) et pertes passent. Sur la version **fusionnée** : `cargo check` seulement, voir le message de commit ; la suite complète a été interrompue.
- Couple, puissance, ralenti et calage des presets avec le nouveau schéma : **non mesurés**. Moins de pertes peut changer l'accord et demander un recalage.
- Mono et bicylindres : spectres avant/après avec ce schéma non comparés.
- Aucune écoute.

## Reste à faire
1. `cargo test --release --no-fail-fast`, puis comparer les courbes des presets avec `main`.
2. `recommended_dx` : essayer 20 mm jusqu'à 8 cylindres et 25 au-delà, après mesure du coût sur PC libre.
3. `web/js/live-worker.js` : `calibrate()` et `DX_STEPS`. Le coût varie peu entre 20 et 30 mm avec ce schéma ; grossir la maille n'aide presque plus. Seuil 0,6 à revoir.
4. `son/corps_silencieux.patch` (corps de silencieux en conduit 1D, écrit pour le `network.rs` d'avant DIESEL) : v8-90-fp passe de 99 à 121 dB à 5400 tr/min, sans doute trop. À régler. `son/plenum_reparti.patch` : ordre 1,5 trop fort, pas prêt.
5. WAV avant/après à niveau égal pour i4, i4-cp, v8-90-cp, v8-90-fp, v12-60 ; refaire l'i6.

## Commandes
- Parts par source : `cargo run --release -p enginesim-core --example son_spectres -- c=1 frac=0.35,0.6,0.9 sec=1 presets/i4.json`
- Octaves selon la maille : même outil avec `src=1 dx=10,20,30`
- WAV : `cargo run --release -p enginesim-core --example son_demo -- presets/i4.json sortie.wav`, puis `node tools/analyse-wav.cjs sortie.wav`
- Pertes : `cargo test --release -p enginesim-core --test gas_loss -- --nocapture`
- Coût : `node tools/banc-wasm.mjs ancien.wasm nouveau.wasm dx=20,25 presets/i4.json`

## Pièges
- Sources en CRLF ou LF selon les fichiers : normaliser avant `git merge-file`, sinon tout est en conflit.
- Coûts : ne comparer que des valeurs d'un même lancement.
- Trois échecs existaient avant mes changements : `engine_idle::injection`, `thermo_network::coupled_lambda_is_plausible`, `thermo_network::transients_keep_a_burnable_mixture`.
