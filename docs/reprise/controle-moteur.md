# Reprise — contrôle moteur (ralenti, retour de gaz, calage, cartes)

État : partie A+B (ralenti, retour de gaz, calage) appliquée au code sur la branche `wip/controle-moteur`, fusionnée avec
DIESEL. NON VALIDÉE : `cargo check` passe, mais ni les tests, ni `node crates/wasm/test.mjs`, ni un seul moteur n'ont été
exécutés après la fusion. Des calages subsistent. À ne pas fusionner dans main en l'état. Partie C (cartes) pas commencée.

## Causes trouvées
1. Palier vers 2000 tr/min : artefact du régulateur. La consigne partait à 1,6 x le ralenti et descendait de
   0,3 x ralenti par seconde ; l'air et l'avance tenaient donc le moteur là-haut environ 2 s. Les carburateurs
   passaient par la même régulation, ce qui n'a pas de sens physique. S'y ajoutait `idle_raise` (ralenti relevé
   jusqu'à +50 % sur ratés) : K5 à 1324 au lieu de 1200, LC4 à 1819 au lieu de 1600.
2. Ralenti trop dilué : 42 à 55 % de gaz résiduels (moteurs à fort croisement), remplissage ~0,15. La dispersion de
   combustion y est forte et le couple très sensible à l'air. Le moteur n'avait aucune charge d'accessoires.
3. Ralenti du 7A : le volume du plenum met ~0,4 s à suivre la section d'air, et le recyclage par le croisement
   augmente quand le régime baisse. L'air corrigé sans avance de phase fait pomper le régime.
4. Calage de la K5 : inertie faible (0,016 kg.m²) et fenêtre de reprise très courte. Après coupure, 2 à 3 cycles
   trop pauvres (film sec, lambda 1,6 à 3), et l'intégrale d'air se vidait pendant les retours successifs.
   Non reproduit avec l'ancien code à 20 mm dans mes manœuvres : le lien avec le constat de l'utilisateur est déduit.

## Mesures (avant la fusion DIESEL ; maille conseillée ; retour = temps pour passer sous 1,1 x ralenti)
| Moteur | Retour avant | Retour après | Chute libre allumage coupé |
|---|---|---|---|
| K5 depuis 3000 / 5000 / 10400 | 2,76 / 3,09 / 3,36 s | 0,85 / 0,99 / 1,27 s | 0,26 / 0,50 / 0,91 s |
| 7A depuis 3000 / 5000 / 80 % (*) | non mesuré | 2,04 / 2,53 / 2,56 s | 1,11 / 1,90 / 1,90 s |
| V12 BMW depuis 3000 / 5000 / 6080 | non mesuré | 1,00 / 1,16 / 1,15 s | 0,42 / 0,69 / 0,78 s |
| CB500F depuis 3000 / 5000 / 7360 | non mesuré | 1,07 / 1,53 / 1,95 s | 0,54 / 1,06 / 1,45 s |
| v2-90 depuis 3000 / 5000 / 8560 | non mesuré | 0,77 / 1,06 / 1,40 s | 0,26 / 0,54 / 0,85 s |
| RC30, carburateurs, depuis 3000 / 5000 / 80 % (*) | non mesuré | 0,52 / 0,73 / 1,15 s | 0,25 / 0,49 / 0,87 s |

(*) mesuré sur une version antérieure des réglages, à refaire. LC4 avant : 4,14 s depuis 3000, plus de 6 s depuis 5000.

Écart type du régime au ralenti sur 20 s (critère : 3 %) : K5 3,8 % (NON atteint), v2-90 2,7 %, V12 BMW 2,0 %,
CB500F 1,9 % ; versions antérieures : 7A 2,9 % (800 tr/min), LS3 1,3 %, RC30 3,2 %. Ancien code : pas d'écart type
comparable ; journaux du 7A entre 829 et 1171 tr/min, K5 entre 1217 et 1489. Les 386 à 2343 tr/min relevés par
CALIBRAGE sur le 7A n'ont pas été reproduits.

Calages restants : K5 (lâchers répétés), V12 BMW (charge de 0,3 bar), LS3 (coups brefs, version antérieure). CB500F et
v2-90 : aucun. Dernière idée, dans le code mais PAS mesurée : `settled`, l'intégrale d'air n'apprend qu'après 1,2 s de
ralenti établi (la K5 calait avec une intégrale vidée à -0,26). Seuls 8 moteurs sur 35 ont été essayés, à une maille chacun.

## Conception
- `ecu.rs` : injection = air (base + intégrale lente + proportionnel avec avance de phase sur plenum), avance de
  ralenti, coupure en décélération avec reprise anticipée et enrichissement ; carburateur = butée fixe, sans régulation.
- Ajout physique : couple d'alternateur moteur libre, ESTIMÉ à 250 W + 200 W par litre ; hors banc de puissance.
- Fusion : le diesel garde son propre calculateur ; ni `ecu.rs` ni la charge d'alternateur ne s'y appliquent. L'avance et
  le retard de lancement ajoutés par DIESEL ou CALIBRAGE (`LAUNCH_*`) sont remplacés par la logique d'`ecu.rs`, alors que
  le couple de démarreur réduit (0,9) est conservé : démarrages à revérifier en premier.
- Restes à nettoyer dans `ecu.rs` : bloc `if false`, paramètre `_air`, champs `min_air`, `raise`, `misfire`.

## Reste à faire
1. Finir la stabilité, essayer les 35 moteurs aux mailles 20, 25, 30, 35 et 50 mm, mesurer la référence.
2. Butée des carburateurs : calibrer par moteur (champ optionnel). La RC30 tourne à 1375 pour 1300.
3. `cargo test`, `node crates/wasm/test.mjs`, `live-bench` ; écrire `crates/core/tests/ecu.rs` ; compléter ARCHITECTURE.md.
4. Cartes 16 x 12 : outil CLI de balayage d'avance (couple maxi, cliquetis, température), lambda, `docs/PRESETS.md`,
   effet sur couple et puissance. Tous les presets sont en `ignition_auto: true`, donc la carte d'avance est
   aujourd'hui ignorée : il faudra passer à `false`.

## Commandes et pièges
- `enginesim-cli idle all --dx-mm 20,25,30,35,50 --detail --csv f.csv` (`--quick` : ralenti seul). Long : ~1 min par moteur.
- `enginesim-cli log i4 --seconds 7 --every 0.06 --at 4 --blip 0.6` : coups de gaz, journal détaillé.
- `crates/cli/src/main.rs` était en CRLF et les autres sources en LF (autocrlf actif) : normaliser les fins de ligne avant toute fusion.
- 2 TEMPS lit des champs de `Engine` (`fired`, `idle_int`, `rpm_slope`...) déplacés dans `ecu`.
