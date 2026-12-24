# Reprise du projet

Écrit le 24/12/2026, au passage sur un PC dédié. Chaque chantier a sa note dans ce dossier.

## Demande de l'utilisateur
Reprendre `legacy/moteur-4temps-v2.html` en simulateur réaliste : configurer n'importe quel moteur (cotes, distribution,
échappement tube par tube, cartes, matériaux), gaz réellement simulés, vraie sonorité, courbes de couple, puissance et
pressions, pièces 3D aux bonnes cotes. Le KTM LC8 1301 est imposé pour le V2 à 75°. Livrables : l'artefact claude.ai et
un zip multi-fichiers pour son site.

## Retours de l'utilisateur
| Retour | État |
|---|---|
| Lancement automatique, variations pendant 15 s | corrigé |
| Page bloquée sur son site (worker) ; onglets trop bas | corrigé, `tools/essai-site.mjs` le vérifie |
| Schéma d'échappement sans pressions | corrigé (préfixe `ex:pipe:`, échelles séparées) |
| Modale de choix avec recherche et catégories | faite |
| 9 moteurs ajoutés | présents, à calibrer (`calibrage.md`) |
| Régime qui reste vers 2000 puis descend doucement | cause trouvée, correction en cours (`controle-moteur.md`) |
| La K5 cale ; ralenti du 7A très instable | en cours (`controle-moteur.md`) |
| Cartes trop simples (5 × 4) | à faire : environ 16 × 12, par balayage d'avance (`controle-moteur.md`) |
| Son moins bon à partir de 4 cylindres ; 6 en ligne irréaliste | en cours (`son.md`) |
| Diesel 1.5 dCi | modèle fait (`diesel.md`), interface à relier |
| 2 temps 125 cm³ | modèle fait (`deux-temps.md`), interface à relier |

Il apprécie : l'interface, la sonorité des mono et bicylindres, l'effet visible des cartes sur le moteur.

## Fait mesuré important : le son des 4 cylindres et plus
Le schéma numérique étouffe les ondes dans les longs tubes. Perte pour 3 m, Ø 50, à 800 K, à 1000 / 2000 Hz :
10 mm −0,2 / −1,0 dB ; 20 mm −1,0 / −4,7 ; 25 mm −1,8 / −9,2 ; 30 mm −2,7 / −17,9. Les pertes physiques sont négligeables
(environ 0,1 dB). La page grossit en plus la maille si le PC est chargé (`calibrate()` dans `web/js/live-worker.js`).
Objectif : moins de 1 dB à 2 kHz sur 3 m aux mailles utilisées en direct, à coût égal.

## Question ouverte, posée sans réponse
CBF1000FA : l'utilisateur décrit « 4-2/2-1, les 2 de gauche, les 2 de droite ». D'après les sources, la FA (2010 et après)
a un seul silencieux, et les deux sorties séparées sont celles de la version 2006-2009, qui est celle modélisée.
Lui demander : les paires se rejoignent-elles dans un seul silencieux ? Calibrer ce moteur en dernier.

## Suite proposée
1. Fusionner les branches `wip/*` dans cet ordre : diesel, contrôle moteur, son, 2 temps, calibrage. Tous les tests après chacune.
2. Finir ralenti, K5 et 7A, puis livrer un zip : c'est la correction la plus attendue.
3. Finir le schéma numérique et faire écouter les WAV avant/après.
4. Cartes 16 × 12, puis relancer le calibrage sur tous les moteurs.
5. Relier diesel et 2 temps à l'interface (`web/js/extras.js` est prêt, essayé seulement avec le mock).
6. Éditeur de grandes cartes : couleurs, point de fonctionnement en direct, sélection de zone, lissage, comparaison à l'origine.
7. Titre « Banc moteur » dès qu'un 2 temps est livré (fait par le build). Mettre à jour l'artefact.

## Artefact claude.ai
« Banc moteur 4 temps », privé, identifiant `5509d1e4-3375-4293-b225-ed9f3619fbf2` : republier `dist/index.html` sur ce même
identifiant, avec le compte de l'utilisateur. Version en ligne en retard sur le zip.

## Pièges généraux
- Le navigateur intégré à l'application refuse la CSP `sandbox` : utiliser `tools/essai-site.mjs`.
- Mesures de coût et trous audio : seulement sur une machine au repos.
- Les presets sont embarqués à la compilation : recompiler le wasm après toute modification.
- three.js r128 et la police Barlow sont dans `web/vendor` et `web/fonts`, avec leurs licences.
