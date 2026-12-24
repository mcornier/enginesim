# Calibration des 26 presets d'origine

Banc : pleine charge, maille du banc (`dyno_point`, qualité 1), 18 régimes par moteur, plus les régimes officiels.
Reproduire : `enginesim dyno all --points 18 --detail`.

## Méthode, et ce qu'elle prouve ou non

1. Diagnostic par expériences isolées : échappement libre, admission courte, cames courtes, croisement réduit,
   pertes de charge sonde par sonde (`enginesim levels`).
2. Correction du modèle et des constantes générales, dans leurs plages usuelles.
3. Ajustement des seules grandeurs **estimées** de chaque preset par `enginesim calibrate`.

Couple et puissance maximaux sont donc **ajustés**, pas prédits : leur bon accord ne valide pas le modèle à lui seul.
Ne sont pas ajustés, et servent de contrôle : la forme de la courbe entre les deux points, la consommation, la
température d'échappement, et le sens des effets (`crates/core/tests/tendances.rs`). Les 20 variables pour 4 valeurs
publiées laissent plusieurs solutions : longueurs, diamètres et calages obtenus sont plausibles, pas ceux du moteur réel.

## Causes trouvées

| Symptôme | Cause | Correction |
|---|---|---|
| Couple faible à bas régime | Durées de came « constructeur » (au siège) saisies comme angles à 1 mm : refoulement à la fermeture admission, résiduels jusqu'à 18 % | Calages nominaux à 1 mm dans 25 presets ; LS3 : la levée de référence 0,050" est au poussoir, soit 2,16 mm à la soupape (culbuteur 1,7) |
| Puissance trop haute (médiane +16 %) | Dépression de 0,3 à 0,6 kPa seulement avant papillon, contre-pression d'échappement trop faible | Perte filtre et conduit K = 3,5 ; tube rentrant de silencieux K = 0,8 ; axe et volet de papillon K = 0,20 ; frottement échappement 0,040 (coudes compris) |
| Remplissage un peu haut partout | Échauffement de l'air sous-estimé | Échange admission x1,6 (écoulement pulsé), paroi du conduit +15 K et du canal +55 K |
| Sportives trop freinées | Terme d'accessoires de la corrélation de frottement extrapolé au-delà des moteurs d'auto | Mis à l'échelle de la vitesse de piston (course de référence 86 mm) |
| V12 90° instable, un cycle sur deux | Injecteur sous-dimensionné : l'impulsion déborde de sa fenêtre, λ alterne | Débit 240 -> 400 cm3/min (donnée estimée) |
| Calage après coupure d'injection | L'air non brûlé recyclé n'était pas compté dans la dose : λ 3,5 à la reprise | Part recyclée mesurée à la fermeture admission (`fuel.rs`) : λ 1,1 dès le premier cycle |
| 650 tr/min au démarreur, contact coupé (i1) | Démarreur d'environ 410 N.m au vilebrequin. **Pas** de création d'énergie | Couple 1,6 -> 0,9 fois la pointe de compression, roue libre vers 270 tr/min |
| Emballement après la prise | Premières combustions à pleine charge avec 30-48° d'avance, et vanne de ralenti qui s'ouvrait pendant la montée | Avance de lancement réduite à la montée, appoint d'air supprimé à la consigne |
| Carburateurs trop riches au ralenti | Réglage du circuit de ralenti λ 0,88, abaissé encore par les résiduels riches | λ 0,94 |

## Résultat

« Avant » : état brut. Trou : creux le plus profond entre deux maxima. CSE et EGT : de 25 à 102 % du régime de puissance.

| id | Nm sim @ tr/min | réf | écart (avant) | au régime de couple | kW sim @ tr/min | réf | écart (avant) | trou max | CSE | EGT K | dB |
|---|---|---|---|---|---|---|---|---|---|---|---|
| i1 | 72 @ 6700 | 74 @ 6500 | -2.6 (-6.6) | -3.4 | 55.2 @ 8000 | 55 @ 8000 | +0.3 (-2.6) | 8 % à 4300 | 261-297 | 1125-1242 | 115 |
| i2-360 | 73 @ 3500 | 71 @ 6000 | +3.1 (+17.3) | +1.9 | 49.8 @ 7250 | 49.3 @ 7200 | +1.0 (+24.3) | 6 % à 2750 | 289-319 | 1109-1306 | 105 |
| i2-180 | 65 @ 7550 | 64 @ 7000 | +0.8 (-4.0) | +0.0 | 53.6 @ 9150 | 53 @ 8500 | +1.1 (+19.6) | 13 % à 5350 | 281-316 | 1130-1247 | 115 |
| i2-270 | 69 @ 7200 | 68 @ 6500 | +1.3 (+5.4) | -3.2 | 55.7 @ 8250 | 55 @ 9000 | +1.2 (+14.2) | 9 % à 5100 | 276-313 | 1107-1233 | 116 |
| i3 | 87 @ 7950 | 87.5 @ 8500 | -0.3 (+2.9) | -3.1 | 83.9 @ 10000 | 84.6 @ 10000 | -0.8 (+12.6) | 12 % à 3150 | 279-306 | 1097-1227 | 116 |
| i4 | 117 @ 9000 | 118 @ 9000 | -0.8 (-13.5) | -0.8 | 129.9 @ 11000 | 131 @ 11000 | -0.8 (-7.4) | 15 % à 6100 | 269-287 | 1093-1220 | 114 |
| i4-cp | 111 @ 10000 | 115.5 @ 10000 | -3.5 (-13.7) | -3.5 | 132.1 @ 12500 | 133.9 @ 12500 | -1.3 (+4.1) | 13 % à 5100 | 274-307 | 1101-1247 | 115 |
| i5 | 214 @ 4800 | 220 @ 4500 | -2.6 (+2.0) | -3.6 | 127.0 @ 6550 | 125 @ 6000 | +1.6 (+21.1) | 0 % à 3800 | 276-298 | 1081-1213 | 101 |
| i6 | 349 @ 5550 | 365 @ 4900 | -4.4 (-3.7) | -5.3 | 261.0 @ 8000 | 252 @ 7900 | +3.6 (+7.9) | 11 % à 2250 | 268-281 | 1143-1228 | 103 |
| v2-90 | 121 @ 7900 | 123 @ 8000 | -2.0 (-11.8) | -2.2 | 116.9 @ 10050 | 119 @ 9750 | -1.8 (-0.0) | 13 % à 5800 | 271-291 | 1153-1277 | 116 |
| v2-75 | 147 @ 6900 | 144 @ 6500 | +2.0 (-7.2) | -3.6 | 129.2 @ 9800 | 132 @ 8870 | -2.1 (+0.5) | 4 % à 4500 | 259-281 | 1142-1242 | 115 |
| v4-90-360 | 78 @ 8750 | 75 @ 9500 | +4.5 (+6.5) | +0.4 | 83.7 @ 11000 | 82 @ 11000 | +2.1 (+18.3) | 16 % à 5450 | 301-338 | 1017-1234 | 118 |
| v4-90-180 | 77 @ 8750 | 75 @ 8500 | +2.6 (+6.5) | +1.9 | 73.9 @ 10600 | 74 @ 10000 | -0.1 (+21.6) | 8 % à 5050 | 266-283 | 1126-1263 | 104 |
| v6-90 | 210 @ 2250 | 203 @ 2500 | +3.2 (+22.8) | +2.2 | 95.1 @ 5250 | 96 @ 5500 | -1.0 (+48.0) | 3 % à 3150 | 302-359 | 1089-1256 | 99 |
| v6-60 | 274 @ 5000 | 275 @ 5000 | -0.5 (+16.6) | -0.5 | 167.1 @ 6850 | 166 @ 6200 | +0.6 (+24.8) | 3 % à 2450 | 279-302 | 1139-1274 | 107 |
| v8-90-cp | 575 @ 4600 | 575 @ 4600 | -0.1 (+4.8) | -0.1 | 319.9 @ 5900 | 321 @ 5900 | -0.4 (+8.2) | 0 % à 0 | 273-297 | 1148-1268 | 112 |
| v8-90-fp | 523 @ 6000 | 540 @ 6000 | -3.2 (-11.7) | -3.2 | 420.2 @ 9100 | 425 @ 9000 | -1.1 (+2.7) | 12 % à 2950 | 258-291 | 1123-1259 | 111 |
| v10-90 | 512 @ 5250 | 510 @ 4500 | +0.4 (-1.2) | +0.1 | 362.6 @ 8200 | 368 @ 7800 | -1.5 (-3.2) | 9 % à 3150 | 265-297 | 1090-1224 | 110 |
| v12-60 | 641 @ 6050 | 650 @ 5600 | -1.3 (+1.4) | -5.0 | 456.3 @ 7400 | 461 @ 7400 | -1.0 (+10.4) | 11 % à 4100 | 265-285 | 1102-1241 | 110 |
| v12-90 | 272 @ 9500 | 275 @ 9500 | -1.2 (+5.7) | -1.2 | 319.2 @ 12350 | 313 @ 11500 | +2.0 (+19.6) | 18 % à 3450 | 298-354 | 1108-1267 | 134 |
| v12-180 | 487 @ 5600 | 490 @ 4500 | -0.7 (+3.0) | -4.3 | 290.7 @ 5950 | 287 @ 6300 | +1.3 (+26.2) | 10 % à 3500 | 281-302 | 1091-1257 | 116 |
| v16-90 | 553 @ 5650 | 542 @ 6000 | +2.1 (+11.1) | +0.1 | 396.8 @ 8200 | 397 @ 8000 | -0.0 (+13.1) | 13 % à 1450 | 289-321 | 1128-1277 | 114 |
| vr6-15 | 246 @ 4200 | 240 @ 4200 | +2.6 (+10.6) | +2.6 | 128.5 @ 5500 | 128 @ 5800 | +0.4 (+16.7) | 2 % à 1950 | 278-313 | 1064-1245 | 101 |
| boxer-2 | 120 @ 5350 | 119 @ 6000 | +1.0 (+5.3) | +0.8 | 81.8 @ 7400 | 81 @ 7750 | +1.0 (+26.3) | 11 % à 3300 | 265-299 | 1103-1256 | 114 |
| boxer-4 | 234 @ 4150 | 229 @ 4000 | +2.2 (+3.0) | +1.2 | 121.8 @ 5450 | 123 @ 5600 | -1.0 (+16.4) | 1 % à 2250 | 281-307 | 1155-1260 | 101 |
| boxer-6 | 316 @ 5100 | 310 @ 4800 | +2.1 (+25.6) | +0.6 | 185.3 @ 6450 | 184 @ 6100 | +0.7 (+25.3) | 4 % à 2700 | 270-298 | 1072-1246 | 107 |

Écart médian (valeur absolue) : couple 2.1 % (avant 6.5 %), puissance 1.0 % (avant 16.4 %).

## Contrôle démarrage, ralenti, rupteur, retour (`enginesim run all`)

```
preset     dx mm | démarr pointe  stab. | cons. moyen   min   max   MAP  lamb  avan    VE résid  Tech | t.mont    max rupteur | retour   min défaut
i1          20.0 |  0.57s  1.74x  2.59s |  1600  1755  1696  1822  0.49  1.00 -13.4  0.15  0.33  1319 |  0.30s   9335  68 cp ok |  3.01s  1626     0
i2-360      20.0 |  0.85s  1.20x  1.16s |  1100  1176  1120  1219  0.50  1.05   4.2  0.16  0.30  1284 |  0.63s   7967  29 cp ok |  4.04s  1080     0
i2-180      20.0 |  0.52s  1.57x  2.35s |  1300  1428  1326  1499  0.60  1.00   3.7  0.17  0.40  1229 |  0.45s  11206  39 cp ok |  3.41s  1290     0
i2-270      20.0 |  0.52s  1.57x  2.24s |  1300  1410  1303  1478  0.58  1.00   1.0  0.16  0.42  1192 |  0.42s  10726  34 cp ok |  3.36s  1246     0
i3          20.0 |  0.42s  1.63x  2.66s |  1200  1298  1178  1379  0.65  1.02  -0.3  0.17  0.43  1175 |  0.36s  11803  43 cp ok |  3.22s  1135     0
i4          20.0 |  0.41s  1.78x  2.82s |  1200  1298  1173  1426  0.68  0.99   4.4  0.16  0.49  1082 |  0.29s  13364  48 cp ok |  3.03s  1104     0
i4-cp       20.0 |  0.44s  1.80x  4.30s |  1200  1311  1151  1451  0.64  1.00   5.2  0.16  0.45  1104 |  0.31s  14364  54 cp ok |  2.96s  1093     0
i5          25.0 |  0.64s  1.99x  2.75s |   800   839   756   890  0.44  1.00   0.2  0.16  0.42  1091 |  0.66s   7033  21 cp ok |  4.14s   717     0
i6          25.0 |  0.55s  1.62x  2.88s |   850   912   863   947  0.53  1.00  -4.4  0.15  0.44  1125 |  0.50s   8205  24 cp ok |  4.12s   843     0
v2-90       20.0 |  0.40s  1.78x  2.51s |  1350  1456  1335  1534  0.59  1.00   1.9  0.15  0.41  1240 |  0.29s  11120  36 cp ok |  3.18s  1306     0
v2-75       20.0 |  0.50s  1.76x  2.54s |  1400  1517  1449  1573  0.62  1.00  -8.7  0.15  0.46  1216 |  0.29s  10177  34 cp ok |  3.03s  1391     0
v4-90-360   20.0 |  0.79s  1.54x  2.75s |  1300  1401  1300  1488  0.64  0.87   7.1  0.17  0.43  1160 |  0.38s  13121  50 cp ok |  2.95s  1207     0
v4-90-180   20.0 |  0.83s  1.43x  1.88s |  1200  1295  1211  1390  0.73  0.91   7.4  0.17  0.50  1095 |  0.48s  12255  47 cp ok |  3.44s  1196     0
v6-90       25.0 |  1.23s  1.29x  1.77s |   900   930   884   957  0.48  0.87  11.5  0.16  0.43  1125 |  0.63s   6393  22 cp ok |  5.00s   894     0
v6-60       25.0 |  0.55s  2.06x  2.61s |   850   893   836   929  0.45  1.00   1.5  0.16  0.40  1181 |  0.55s   7366  23 cp ok |  3.77s   830     0
v8-90-cp    25.0 |  0.60s  2.57x  2.92s |   650   672   661   693  0.31  1.00 -13.6  0.16  0.25  1220 |  0.58s   6667  21 cp ok |  3.87s   645     0
v8-90-fp    25.0 |  0.43s  2.71x  2.52s |   900   956   838  1032  0.64  1.00   3.4  0.15  0.53  1042 |  0.32s   9443  41 cp ok |  1.53s   400     0
v10-90      30.0 |  0.54s  2.60x  2.53s |   900   950   897   996  0.49  1.00  -2.4  0.15  0.45  1087 |  0.36s   8496  32 cp ok |  3.02s   844     0
v12-60      30.0 |  0.53s  1.98x  2.66s |   850   902   869   942  0.41  1.00 -10.2  0.15  0.31  1190 |  0.26s   7934  34 cp ok |  2.98s   837     0
v12-90      30.0 |  0.58s  1.14x  0.01s |  2500  2670  2577  2757  0.67  1.00   8.7  0.19  0.34  1354 |  0.21s  12915  54 cp ok |  2.51s  2498     0
v12-180     30.0 |  0.56s  3.07x  5.00s |  1345  1678   804  3025  0.49  1.10  -0.3  0.20  0.36  1255 |  0.40s   7273  25 cp ok |  7.01s   939     0
v16-90      35.0 |  0.59s  1.86x  2.44s |   900   934   734  1091  0.77  1.00  13.7  0.18  0.55  1054 |  0.36s   8471  30 cp ok |  3.18s   830     0
vr6-15      25.0 |  0.54s  2.33x  2.70s |   750   778   758   802  0.33  1.00  -7.5  0.15  0.32  1115 |  0.57s   6628  21 cp ok |  3.79s   741     0
boxer-2     20.0 |  0.56s  1.56x  2.53s |  1100  1184  1134  1223  0.54  1.00 -10.2  0.14  0.41  1214 |  0.44s   8409  29 cp ok |  3.81s  1099     0
boxer-4     20.0 |  0.55s  2.38x  2.75s |   700   725   706   744  0.31  1.00  -8.5  0.16  0.27  1231 |  0.57s   6659  21 cp ok |  3.83s   688     0
boxer-6     25.0 |  0.49s  2.48x  2.63s |   880   924   895   950  0.43  1.00 -15.0  0.16  0.34  1230 |  0.43s   7016  27 cp ok |  3.16s   879     0
```

Aucun calage sur les 26. `pointe` : régime maximal après la prise, en multiple du ralenti ; `Tech` en kelvins.

## Limites et écarts restants

- **Régime du couple maximal** à plus de 10 % de l'officiel : boxer-2 (5350 pour 6000), i2-270 (7200 pour 6500), i2-360 (3500 pour 6000), i6 (5550 pour 4900), v10-90 (5250 pour 4500), v12-180 (5600 pour 4500). Au régime officiel, le couple reste à ±5,5 % partout.
- **Régime de puissance** à plus de 10 % : v2-75 (9800 pour 8870), v6-60 (6850 pour 6200).
- **Trou de couple** supérieur à 15 % : v12-90 (18 %), v4-90-360 (16 %).
- **EGT** au-dessus de 1250 K : boxer-2 1256, boxer-4 1260, i2-360 1306, v12-180 1257, v12-90 1267, v16-90 1277, v2-90 1277, v4-90-180 1263, v6-60 1274, v6-90 1256, v8-90-cp 1268, v8-90-fp 1259.
- **CSE** au-dessus de 300 g/kWh en un point au moins : boxer-4 307, i2-180 316, i2-270 313, i2-360 319, i3 306, i4-cp 307, v12-180 302, v12-90 354, v16-90 321, v4-90-360 338, v6-60 302, v6-90 359, vr6-15 313.
- **Niveau** au-dessus de 118 dB (moteurs à silencieux) : aucun.
- **v12-180** : ralenti instable (804-3025 tr/min, consigne relevée à 1345), bien que le contrôle ne signale aucun calage.

- **Ralenti : objectif non atteint.** Réserve d'avance ramenée de 46° à 38° seulement (visé 10-25°) : à 30° les gros moteurs à
  plenum ratent et calent. L'avance réelle va de -15° à +14° et l'EGT de 1040 à 1350 K (visé 670-920 K).
- **Emballement** : réduit, mais au-dessus de la cible de 1,4 à 1,6 fois le ralenti sur la plupart des moteurs à plenum.
- **Démarreur** : pas de décompresseur ; un mono ou un gros twin oscille fortement et dépasse la roue libre en moyenne.
- **Injecteur trop petit** : au-delà de ~75 % de durée d'ouverture, la planification peut encore alterner. Le défaut a été
  évité par la donnée, pas corrigé dans le planificateur.
- Valves d'échappement (EXUP, SET), admission variable et double allumage du 964 non modélisés : le creux des quatre et
  des twins sportifs à bas régime est en partie réel, ces organes servant à le combler.

## Pour l'agent son

- i6 : l'admission et l'échappement n'ont **pas** été touchés par la calibration ; seuls distribution et frottement l'ont
  été. À recaler (`--lock Ladm,Dadm,Lprim,Dprim,snork,sortie,Vsil,Lsec`) si sa géométrie change.
- Pertes de silencieux et de conduit plus élevées : niveaux et timbre ont changé sur tous les moteurs.
- Sortie étroite : le bruit de jet dépasse les pulsations à haut régime (i4, sortie à 60 % du diamètre, 11 000 tr/min :
  94 -> 110 dB au total, 93 -> 77 dB sans ce terme).

## Recaler

```
enginesim calibrate presets/<id>.json --out calage.json --points 18 --generations 16
node tools/applique-calage.mjs calage.json            # --sauf intake,exhaust pour protéger une géométrie
```

À refaire si les cartes d'avance ou de richesse changent. Ne jamais compenser une carte faible par un autre paramètre :
c'est arrivé au PRV, où un gicleur trop gros (λ 0,67) avait été masqué ; λ est désormais pénalisé hors de 0,85-0,95.
