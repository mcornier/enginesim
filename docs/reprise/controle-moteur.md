# Reprise — contrôle moteur (ralenti, retour de gaz, calage, cartes)

État : partie A+B écrite, PAS encore fusionnée dans le code du dépôt ; partie C (cartes) pas commencée.
Le travail en cours est dans `controle-moteur.patch` (même dossier) : différence avec la base commune d'avant la
fusion DIESEL (`engine.rs`, `fuel.rs`, `cylinder.rs`, `lib.rs`, CLI) plus les nouveaux `ecu.rs` et `maneuvers.rs`.
Copie de travail (PC d'origine, temporaire) : `...\Temp\claude\s\157835846160\scratchpad\ecu`, base `..\base_ecu`.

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

## Mesures (maille conseillée ; retour = temps pour passer sous 1,1 x ralenti)
| Moteur | Retour avant | Retour en cours | Chute libre allumage coupé |
|---|---|---|---|
| K5 depuis 3000 / 5000 / 10400 | 2,76 / 3,09 / 3,36 s | 0,85 / 0,99 / 1,27 s | 0,26 / 0,50 / 0,91 s |
| LC4 depuis 3000 / 5000 | 4,14 s / plus de 6 s | ~1,0 / ~1,1 s | 0,26 / 0,57 s |
| V4 RC30 (carburateurs) depuis 3000 / 5000 | non mesuré | 0,52 / 0,73 s | 0,25 / 0,49 s |

Écart type au ralenti sur 20 s, versions de réglage successives : 7A 2,9 %, LS3 1,3 %, CB500F 1,9 %, V12 BMW 1,9 %,
RC30 3,2 %, K5 3,8 % (critère 3 % PAS atteint). Pas de mesure comparable de l'ancien code.
Calages restants : au moins K5 et V12 BMW (lâchers répétés), LS3 (coups brefs). Seuls 8 moteurs sur 35, et une
seule maille chacun, ont été essayés.

## Conception
- `ecu.rs` : injection = air (base + intégrale lente + proportionnel avec avance de phase sur plenum), avance de
  ralenti, coupure en décélération avec reprise anticipée et enrichissement ; carburateur = butée fixe, sans régulation.
- Ajout physique : couple d'alternateur moteur libre, ESTIMÉ à 250 W + 200 W par litre ; hors banc de puissance.
- `ECU_P` (variable d'environnement) et la trace `DBG` de `maneuvers.rs` sont provisoires : à retirer avant fusion.

## Reste à faire
1. Finir la stabilité, essayer les 35 moteurs aux mailles 20, 25, 30, 35 et 50 mm, mesurer la référence.
2. Butée des carburateurs : calibrer par moteur (champ optionnel). La RC30 tourne à 1375 pour 1300.
3. Fusion à trois voies (DIESEL a modifié `engine.rs`), tests du dépôt, `node crates/wasm/test.mjs`.
4. Cartes 16 x 12 : outil CLI de balayage d'avance (couple maxi, cliquetis, température), lambda, `docs/PRESETS.md`,
   effet sur couple et puissance. Tous les presets sont en `ignition_auto: true`, donc la carte d'avance est
   aujourd'hui ignorée : il faudra passer à `false`.

## Commandes et pièges
- `enginesim-cli idle all --dx-mm 20,25,30,35,50 --detail --csv f.csv` (`--quick` : ralenti seul). Long : ~1 min par moteur.
- `enginesim-cli log i4 --seconds 7 --every 0.06 --at 4 --blip 0.6` : coups de gaz, journal détaillé.
- `crates/cli/src/main.rs` est en CRLF, les autres sources en LF : à préserver pour les fusions.
- DIESEL et 2 TEMPS lisaient des champs de `Engine` (`fired`, `idle_int`, `rpm_slope`...) déplacés dans `ecu`.
