# Presets

Fichiers `presets/*.json`, embarqués par `crates/core/src/presets.rs` (`all()`, `by_id()`, `validate()`).
Les identifiants sont ceux de `legacy/moteur-4temps-v2.html` (hors `custom`).

## Fiabilité des données

Les valeurs « recoupées » viennent d'extraits de recherche web (les pages n'ont pas toutes été lues en entier).
Aucune fiche n'est issue d'un manuel d'atelier. L'échappement, les longueurs d'admission, le calage de
distribution (sauf LS3), les cartographies, le volant et l'inertie sont des valeurs d'ingénierie **estimées**.

- A : cotes, performances et cames publiées recoupées.
- B : cotes et performances recoupées, le reste estimé ou de mémoire.
- C : une partie des cotes ou des performances n'a pas été recoupée.

| id | Moteur | Alésage x course (mm) | cm3 | kW @ tr/min | Nm @ tr/min | Fiab. |
|---|---|---|---|---|---|---|
| i1 | KTM 690 Duke R (LC4, 2016) | 105 x 80 | 693 | 55 @ 8000 | 74 @ 6500 | B |
| i2-360 | Triumph Bonneville T100 865 à carburateurs (2005-2007) | 90 x 68 | 865 | 49.3 @ 7200 | 71 @ 6000 | B |
| i2-180 | Kawasaki ER-6n / Ninja 650 (2012) | 83 x 60 | 649 | 53 @ 8500 | 64 @ 7000 | C |
| i2-270 | Yamaha MT-07 (CP2 689) | 80 x 68.6 | 690 | 55 @ 9000 | 68 @ 6500 | B |
| i3 | Yamaha MT-09 847 (2014-2020) | 78 x 59.1 | 847 | 84.6 @ 10000 | 87.5 @ 8500 | C |
| i4 | Suzuki GSX-R1000 K5 (2005) | 73.4 x 59 | 999 | 131 @ 11000 | 118 @ 9000 | B |
| i4-cp | Yamaha YZF-R1 (2009) | 78 x 52.2 | 998 | 133.9 @ 12500 | 115.5 @ 10000 | B |
| i5 | Audi 2.3 20V 7A (Coupé/90 quattro) | 82.5 x 86.4 | 2309 | 125 @ 6000 | 220 @ 4500 | C |
| i6 | BMW S54B32 (M3 E46) | 87 x 91 | 3246 | 252 @ 7900 | 365 @ 4900 | B |
| v2-90 | Ducati 1098 (Testastretta Evoluzione, 2007) | 104 x 64.7 | 1099 | 119 @ 9750 | 123 @ 8000 | B |
| v2-75 | KTM 1290 Super Duke R (LC8 1301, 2014-2016) | 108 x 71 | 1301 | 132 @ 8870 | 144 @ 6500 | B |
| v4-90-360 | Honda VFR750R RC30 (1988-1990) | 70 x 48.6 | 748 | 82 @ 11000 | 75 @ 9500 | B |
| v4-90-180 | Honda VFR750F RC36 (1990-1993) | 70 x 48.6 | 748 | 74 @ 10000 | 75 @ 8500 | C |
| v6-90 | PRV V6 2664 à carburateur (Renault 30 TS, 1975-1977) | 88 x 73 | 2664 | 96 @ 5500 | 203 @ 2500 | C |
| v6-60 | Alfa Romeo V6 Busso 3.0 24V (166 / 164 QV) | 93 x 72.6 | 2959 | 166 @ 6200 | 275 @ 5000 | B |
| v8-90-cp | GM LS3 6.2 (Corvette C6) | 103.25 x 92 | 6162 | 321 @ 5900 | 575 @ 4600 | A |
| v8-90-fp | Ferrari F136 FB (458 Italia) | 94 x 81 | 4497 | 425 @ 9000 | 540 @ 6000 | B |
| v10-90 | Lamborghini Gallardo 5.0 V10 (2003-2008) | 82.5 x 92.8 | 4961 | 368 @ 7800 | 510 @ 4500 | B |
| v12-60 | BMW S70/2 (McLaren F1, 1992-1998) | 86 x 87 | 6064 | 461 @ 7400 | 650 @ 5600 | B |
| v12-90 | Honda RA273E (Formule 1, 1966-1967), échappement libre | 78 x 52.2 | 2993 | 313 @ 11500 | 275 @ 9500 | C |
| v12-180 | Ferrari F113 A (Testarossa, 1984-1991) | 82 x 78 | 4943 | 287 @ 6300 | 490 @ 4500 | B |
| v16-90 | Cizeta V16T 6.0 (1991) | 86 x 64.5 | 5995 | 397 @ 8000 | 542 @ 6000 | C |
| vr6-15 | VW VR6 2.8 AAA (Golf VR6, 1992) | 81 x 90.3 | 2792 | 128 @ 5800 | 240 @ 4200 | B |
| boxer-2 | BMW R nineT (boxer 1170 air/huile, 2014) | 101 x 73 | 1170 | 81 @ 7750 | 119 @ 6000 | B |
| boxer-4 | Subaru EJ253 2.5 atmosphérique (2009-2014) | 99.5 x 79 | 2457 | 123 @ 5600 | 229 @ 4000 | C |
| boxer-6 | Porsche M64/01 (911 964 Carrera, 1989-1993) | 100 x 76.4 | 3600 | 184 @ 6100 | 310 @ 4800 | C |

## Calibration

Les grandeurs estimées des 26 presets d'origine ont été ajustées sur le couple et la puissance publiés : tableau, causes et
limites dans `docs/CALIBRATION.md`. Les angles de distribution sont donnés à `ref_lift_mm` (1 mm ; LS3 : 2,16 mm, soit 0,050" au
poussoir), et non au siège. V12 90° : injecteurs portés à 400 cm3/min ; KTM 690 : double allumage.

## Conventions

- `firing = (360 - crank_offset + angle banc) mod 720` ; le cylindre constructeur 1 allume à 0°.
- **L'ordre des cylindres dans la configuration est leur position le long du vilebrequin.** Pour les V et
  le boxer 6 à bancs numérotés en bloc, les bancs sont alternés (numéro constructeur, dans l'ordre de la config) :
  - v6-90, v6-60, boxer-6 : 1,4,2,5,3,6
  - v8-90-fp : 1,5,2,6,3,7,4,8
  - v10-90 : 1,6,2,7,3,8,4,9,5,10
  - v12-60, v12-90, v12-180 : 1,7,2,8,3,9,4,10,5,11,6,12
  - v16-90 : 1,9,2,10,3,11,4,12,5,13,6,14,7,15,8,16

  Les libellés des conduits d'échappement (`p7`, « Primaire cyl. 7 ») gardent le numéro constructeur.
- VR6 : désaxage négatif sur le banc à -7,5°, positif sur l'autre.

## Simplifications connues

- Admission variable (R1 YCC-I), double allumage (964), prises de mouvement centrales (RA273, V16T) : non modélisés.
- Testarossa et Cizeta (K-Jetronic) : injection indirecte. PRV : carburateur unique équivalent.
- Gicleurs : diamètres physiques usuels ; les aiguilles des carburateurs à dépression ne sont pas décrites.

## Détail et sources par preset

### i1

Recoupé par recherche web : alésage 105, course 80, RV 12,7, puissance ~55 kW (54-56 selon source), couple ~74-75 Nm. Non recoupé (connaissance générale, à vérifier) ou estimé : régimes de puissance/couple, bielle, diamètres/levées de soupapes, calage de distribution, longueurs et diamètres d'admission et d'échappement, volumes de silencieux, cartographies, matériaux non cités, volant et inertie. Calages de distribution, longueurs, diamètres d'admission et d'échappement, volumes, levées, débit de soupape et frottement ajustés sur les performances publiées (voir docs/CALIBRATION.md) : plausibles, non mesurés.

- <https://www.motorcyclespecs.co.za/model/ktm/ktm_690_duke%20%2016.htm>
- <https://www.totalmotorcycle.com/motorcycles/2016/2016-KTM-690-Duke>
- <https://en.wikipedia.org/wiki/KTM_690_Duke>

### i2-360

Recoupé par recherche web : 90 x 68, RV 9,2, vilebrequin 360°, 67 PS à 7200 tr/min et 71 Nm à 6000 (essai 2007), carburateurs Keihin CVK 36 (vendeurs de kits). Non recoupé (connaissance générale, à vérifier) ou estimé : gicleurs (principal 1,25 mm, ralenti 0,42 mm : valeurs usuelles), bielle, diamètres/levées de soupapes, calage de distribution, longueurs et diamètres d'admission et d'échappement, volumes de silencieux, cartographies, matériaux non cités, volant et inertie. Calages de distribution, longueurs, diamètres d'admission et d'échappement, volumes, levées, débit de soupape et frottement ajustés sur les performances publiées (voir docs/CALIBRATION.md) : plausibles, non mesurés.

- <https://www.bikesales.com.au/editorial/details/triumph-bonneville-865-14166/>
- <https://www.triumphmotorcycles.co.uk/motorcycles/classic/bonneville-t100/specification>

### i2-180

Recoupé par recherche web : 83 x 60, RV 11,3, papillons 38 mm. Non recoupé (connaissance générale, à vérifier) ou estimé : puissance/couple (53 kW/8500, 64 Nm/7000), bielle, diamètres/levées de soupapes, calage de distribution, longueurs et diamètres d'admission et d'échappement, volumes de silencieux, cartographies, matériaux non cités, volant et inertie. Calages de distribution, longueurs, diamètres d'admission et d'échappement, volumes, levées, débit de soupape et frottement ajustés sur les performances publiées (voir docs/CALIBRATION.md) : plausibles, non mesurés.

- <https://www.motorcyclespecs.co.za/model/kawasaki/kawasaki_er-6%2011.htm>
- <https://www.ultimatespecs.com/motorcycles-specs/kawasaki/kawasaki-er-6n-2007>

### i2-270

Recoupé par recherche web : 80 x 68,6, RV 11,5, 55 kW à 9000, couple 67-68 Nm à 6500. Non recoupé (connaissance générale, à vérifier) ou estimé : vilebrequin 270° (connu), bielle, diamètres/levées de soupapes, calage de distribution, longueurs et diamètres d'admission et d'échappement, volumes de silencieux, cartographies, matériaux non cités, volant et inertie. Calages de distribution, longueurs, diamètres d'admission et d'échappement, volumes, levées, débit de soupape et frottement ajustés sur les performances publiées (voir docs/CALIBRATION.md) : plausibles, non mesurés.

- <https://cdn2.yamaha-motor.eu/prod/product-assets/2024/MT07A/Factsheets/2024-MT07A_en.pdf>
- <https://yamahamotorsports.com/models/mt-07/specs>

### i3

Recoupé par recherche web : 78 x 59,1, RV 11,5 (génération 847). Non recoupé (connaissance générale, à vérifier) ou estimé : puissance 84,6 kW/10000 et couple 87,5 Nm/8500, ordre 1-2-3, bielle, diamètres/levées de soupapes, calage de distribution, longueurs et diamètres d'admission et d'échappement, volumes de silencieux, cartographies, matériaux non cités, volant et inertie. Calages de distribution, longueurs, diamètres d'admission et d'échappement, volumes, levées, débit de soupape et frottement ajustés sur les performances publiées (voir docs/CALIBRATION.md) : plausibles, non mesurés.

- <https://cdn2.yamaha-motor.eu/prod/product-assets/2022/MT09/Factsheets/2022-MT09_en.pdf>
- <https://yamahamotorsports.com/models/mt-09/specs>

### i4

Recoupé par recherche web : 73,4 x 59, RV 12,5, soupapes titane, ~131 kW à 11000, couple 118-121 Nm à 9000. Non recoupé (connaissance générale, à vérifier) ou estimé : ordre 1-2-4-3, bielle, diamètres/levées de soupapes, calage de distribution, longueurs et diamètres d'admission et d'échappement, volumes de silencieux, cartographies, matériaux non cités, volant et inertie. Calages de distribution, longueurs, diamètres d'admission et d'échappement, volumes, levées, débit de soupape et frottement ajustés sur les performances publiées (voir docs/CALIBRATION.md) : plausibles, non mesurés.

- <https://suzukicycles.org/GSX-R-series/GSX-R1000b.shtml>
- <https://motorcyclespecs.co.za/model/suzu/suzuki_gsxr1000%2005.htm>

### i4-cp

Recoupé par recherche web : 78 x 52,2, RV 12,7, 133,9 kW à 12500, 115,5 Nm à 10000, vilebrequin crossplane. Non recoupé (connaissance générale, à vérifier) ou estimé : bielles titane, ordre 1-3-2-4 (270-180-90-180), admission à longueur variable YCC-I non modélisée (longueur moyenne), bielle, diamètres/levées de soupapes, calage de distribution, longueurs et diamètres d'admission et d'échappement, volumes de silencieux, cartographies, matériaux non cités, volant et inertie. Calages de distribution, longueurs, diamètres d'admission et d'échappement, volumes, levées, débit de soupape et frottement ajustés sur les performances publiées (voir docs/CALIBRATION.md) : plausibles, non mesurés.

- <https://global.yamaha-motor.com/news/2008/0909/yzf-r1.html>
- <https://en.wikipedia.org/wiki/Yamaha_YZF-R1>

### i5

Recoupé par recherche web : 82,5 x 86,4, 20 soupapes, 125 kW à 6000 (RV donné entre 10,0 et 10,5 selon source ; couple 213-220 Nm). Non recoupé (connaissance générale, à vérifier) ou estimé : ordre 1-2-4-5-3, bielle, diamètres/levées de soupapes, calage de distribution, longueurs et diamètres d'admission et d'échappement, volumes de silencieux, cartographies, matériaux non cités, volant et inertie. Calages de distribution, longueurs, diamètres d'admission et d'échappement, volumes, levées, débit de soupape et frottement ajustés sur les performances publiées (voir docs/CALIBRATION.md) : plausibles, non mesurés.

- <https://www.autohints.com/audi-7a-23l-167hp-inline-5-cylinder-engine-396>
- <https://audi.humanspeakers.com/engines.htm>

### i6

Recoupé par recherche web : 87 x 91, 3246 cm3, double VANOS, ~252 kW à 7900, couple 355-365 Nm à 4900. Non recoupé (connaissance générale, à vérifier) ou estimé : RV 11,5, ordre 1-5-3-6-2-4, lois de déphasage VANOS, bielle, diamètres/levées de soupapes, calage de distribution, longueurs et diamètres d'admission et d'échappement, volumes de silencieux, cartographies, matériaux non cités, volant et inertie. Calages de distribution, débit de soupape et frottement ajustés sur les performances publiées (voir docs/CALIBRATION.md) : plausibles, non mesurés.

- <https://en.wikipedia.org/wiki/BMW_S54>
- <https://www.fcpeuro.com/blog/the-definitive-guide-to-the-bmw-s54-engine-common-faults-tech-specs-upgrades>

### v2-90

Recoupé par recherche web : 104 x 64,7, soupapes 42/34, 119 kW à 9750, couple 122-123 Nm à 8000. Non recoupé (connaissance générale, à vérifier) ou estimé : bielle 124, RV 12,5, titane, intervalles 450/270 (maneton commun), bielle, diamètres/levées de soupapes, calage de distribution, longueurs et diamètres d'admission et d'échappement, volumes de silencieux, cartographies, matériaux non cités, volant et inertie. Calages de distribution, longueurs, diamètres d'admission et d'échappement, volumes, levées, débit de soupape et frottement ajustés sur les performances publiées (voir docs/CALIBRATION.md) : plausibles, non mesurés.

- <https://en.wikipedia.org/wiki/Ducati_1098>
- <https://motorcyclespecs.co.za/model/ducati/ducati_1098%2007.htm>

### v2-75

Recoupé par recherche web : 108 x 71, RV 13,2 (2014-2016 ; 13,6 ensuite), soupape d'admission titane (39 g), 130-132 kW, 140-144 Nm. Non recoupé (connaissance générale, à vérifier) ou estimé : régimes 8870 et 6500, maneton commun (intervalles 285/435), bielle, diamètres/levées de soupapes, calage de distribution, longueurs et diamètres d'admission et d'échappement, volumes de silencieux, cartographies, matériaux non cités, volant et inertie. Calages de distribution, longueurs, diamètres d'admission et d'échappement, volumes, levées, débit de soupape et frottement ajustés sur les performances publiées (voir docs/CALIBRATION.md) : plausibles, non mesurés.

- <https://en.wikipedia.org/wiki/KTM_1290_Super_Duke_R>
- <https://www.ktm.com/en-au/models/naked-bike/2023-ktm-1290-superduker/technical-specifications.html>

### v4-90-360

Recoupé par recherche web : 70 x 48,6, RV 11,0, vilebrequin 360°, bielles et soupapes titane, 82 kW à 11000. Non recoupé (connaissance générale, à vérifier) ou estimé : couple (75 Nm/9500, non publié dans les sources consultées), carburateurs 35,5 mm et gicleurs, numérotation des cylindres, bielle, diamètres/levées de soupapes, calage de distribution, longueurs et diamètres d'admission et d'échappement, volumes de silencieux, cartographies, matériaux non cités, volant et inertie. Calages de distribution, longueurs, diamètres d'admission et d'échappement, volumes, levées, débit de soupape et frottement ajustés sur les performances publiées (voir docs/CALIBRATION.md) : plausibles, non mesurés.

- <https://www.ultimatespecs.com/motorcycles-specs/honda/honda-vfr-750-r-rc-30-1991>
- <https://en.wikipedia.org/wiki/Honda_VFR750R>

### v4-90-180

Recoupé par recherche web : 70 x 48,6, vilebrequin 180°, intervalles 180-270-180-90. Non recoupé (connaissance générale, à vérifier) ou estimé : puissance/couple (74 kW/10000, 75 Nm/8500), carburateurs 34 mm et gicleurs, ordre 1-3-2-4 et numérotation, bielle, diamètres/levées de soupapes, calage de distribution, longueurs et diamètres d'admission et d'échappement, volumes de silencieux, cartographies, matériaux non cités, volant et inertie. Calages de distribution, longueurs, diamètres d'admission et d'échappement, volumes, levées, débit de soupape et frottement ajustés sur les performances publiées (voir docs/CALIBRATION.md) : plausibles, non mesurés.

- <https://wikipedia.com/wiki/VFR750F>
- <https://en.wikipedia.org/wiki/Big_bang_engine>
- <https://vfrworld.com/posts/336470/>

### v6-90

Recoupé par recherche web : 88 x 73, 2664 cm3, RV 8,65, carburateur Solex, 96 kW (131 PS) à 5500, 203 Nm à 2500. Non recoupé (connaissance générale, à vérifier) ou estimé : ordre 1-6-3-5-2-4 (90/150), 2 soupapes par cylindre, venturi et gicleurs ÉQUIVALENTS (un seul corps représentant le montage Solex), bielle, diamètres/levées de soupapes, calage de distribution, longueurs et diamètres d'admission et d'échappement, volumes de silencieux, cartographies, matériaux non cités, volant et inertie. Ordre des cylindres dans la configuration = position le long du vilebrequin : numéros constructeur 1-4-2-5-3-6. Calages de distribution, longueurs, diamètres d'admission et d'échappement, volumes, levées, débit de soupape et frottement ajustés sur les performances publiées (voir docs/CALIBRATION.md) : plausibles, non mesurés.

- <https://zeperfs.com/en/fiche2844-renault-30-ts.htm>
- <https://www.ultimatespecs.com/car-specs/Renault/M1056/30>
- <https://en.wikipedia.org/wiki/PRV_V6>

### v6-60

Recoupé par recherche web : 93 x 72,6, RV 10, 4 soupapes, ~166 kW et 275 Nm à 5000 (166). Non recoupé (connaissance générale, à vérifier) ou estimé : ordre 1-4-2-5-3-6, manetons décalés 60°, bielle, diamètres/levées de soupapes, calage de distribution, longueurs et diamètres d'admission et d'échappement, volumes de silencieux, cartographies, matériaux non cités, volant et inertie. Ordre des cylindres dans la configuration = position le long du vilebrequin : numéros constructeur 1-4-2-5-3-6. Calages de distribution, longueurs, diamètres d'admission et d'échappement, volumes, levées, débit de soupape et frottement ajustés sur les performances publiées (voir docs/CALIBRATION.md) : plausibles, non mesurés.

- <https://uniquecarsandparts.com.au/specifications/alfa_romeo/1998_alfa_romeo_166_3.0_v6_24v>
- <https://www.auto-data.net/en/compare?carId1=1253>
- <https://en.wikipedia.org/wiki/Alfa_Romeo_V6_engine>

### v8-90-cp

Recoupé par recherche web : 103,25 x 92, RV 10,7, arbre à cames 204°/211° à 0,050", levées 14,0/13,3, angle entre lobes 116-117°, ~320 kW / 575 Nm. Non recoupé (connaissance générale, à vérifier) ou estimé : bielle 154,9, soupapes 55/40,4, ordre 1-8-7-2-6-5-4-3, position exacte de l'arbre à cames (AOA négatif = ouverture après PMH à 1,27 mm), bielle, diamètres/levées de soupapes, calage de distribution, longueurs et diamètres d'admission et d'échappement, volumes de silencieux, cartographies, matériaux non cités, volant et inertie. Calages de distribution, longueurs, diamètres d'admission et d'échappement, volumes, levées, débit de soupape et frottement ajustés sur les performances publiées (voir docs/CALIBRATION.md) : plausibles, non mesurés.

- <https://www.chevrolet.com/performance/powertrain/engines/engine-redesign-2017/ls3>
- <https://www.enginetechcatalog.com/Images/Downloadfile/LS-Catalog-2015-Lo-Res.pdf>

### v8-90-fp

Recoupé par recherche web : 94 x 81, RV 12,5, vilebrequin plat, injection directe, 425 kW à 9000, 540 Nm à 6000. Non recoupé (connaissance générale, à vérifier) ou estimé : ordre 1-5-3-7-4-8-2-6, lois de calage variable, bielle, diamètres/levées de soupapes, calage de distribution, longueurs et diamètres d'admission et d'échappement, volumes de silencieux, cartographies, matériaux non cités, volant et inertie. Ordre des cylindres dans la configuration = position le long du vilebrequin : numéros constructeur 1-5-2-6-3-7-4-8. Calages de distribution, longueurs, diamètres d'admission et d'échappement, volumes, levées, débit de soupape et frottement ajustés sur les performances publiées (voir docs/CALIBRATION.md) : plausibles, non mesurés.

- <https://www.encycarpedia.com/ferrari/09-458-italia-coupe>
- <https://en.wikipedia.org/wiki/Ferrari_F136_engine>

### v10-90

Recoupé par recherche web : 82,5 x 92,8, manetons décalés de 18°, 368 kW, 510 Nm à 4500, RV 11,0 (11,5 selon une source). Non recoupé (connaissance générale, à vérifier) ou estimé : ordre 1-6-5-10-2-7-3-8-4-9, lois de calage variable, bielle, diamètres/levées de soupapes, calage de distribution, longueurs et diamètres d'admission et d'échappement, volumes de silencieux, cartographies, matériaux non cités, volant et inertie. Ordre des cylindres dans la configuration = position le long du vilebrequin : numéros constructeur 1-6-2-7-3-8-4-9-5-10. Calages de distribution, longueurs, diamètres d'admission et d'échappement, volumes, levées, débit de soupape et frottement ajustés sur les performances publiées (voir docs/CALIBRATION.md) : plausibles, non mesurés.

- <https://en.wikipedia.org/wiki/Lamborghini_V10>
- <https://www.ultimatespecs.com/car-specs/Lamborghini/160079/Lamborghini-Gallardo-50-V10.html>

### v12-60

Recoupé par recherche web : 86 x 87, 6064 cm3, 461 kW à 7400-7500, 650 Nm à 5600, RV 11,0 (10,5 dans le dossier de presse McLaren). Non recoupé (connaissance générale, à vérifier) ou estimé : ordre 1-7-5-11-3-9-6-12-2-8-4-10, VANOS, bielle, diamètres/levées de soupapes, calage de distribution, longueurs et diamètres d'admission et d'échappement, volumes de silencieux, cartographies, matériaux non cités, volant et inertie. Ordre des cylindres dans la configuration = position le long du vilebrequin : numéros constructeur 1-7-2-8-3-9-4-10-5-11-6-12. Calages de distribution, longueurs, diamètres d'admission et d'échappement, volumes, levées, débit de soupape et frottement ajustés sur les performances publiées (voir docs/CALIBRATION.md) : plausibles, non mesurés.

- <https://www.bmw-m.com/en/topics/magazine-article-pool/bmw-m-engines.html>
- <https://www.auto-data.net/en/compare?carId1=11835>
- <https://www.evo.co.uk/mclaren/f1/17794/the-original-mclaren-f1-press-release-in-full-every-detail-of-the-incredible-v12/page/0/17>

### v12-90

Recoupé par recherche web : V12 à 90°, 78 x 52,2, 4 soupapes, plus de 420 ch (313 kW) à 11500 (version 1967). Non recoupé (connaissance générale, à vérifier) ou estimé : RV 10,5 (tableau Honda cité en extrait), couple (275 Nm/9500), ordre d'allumage et vilebrequin (manetons communs type 6 en ligne, d'où 90/30), injection (débits), prise de force centrale non modélisée, bielle, diamètres/levées de soupapes, calage de distribution, longueurs et diamètres d'admission et d'échappement, volumes de silencieux, cartographies, matériaux non cités, volant et inertie. Ordre des cylindres dans la configuration = position le long du vilebrequin : numéros constructeur 1-7-2-8-3-9-4-10-5-11-6-12. Calages de distribution, longueurs, diamètres d'admission et d'échappement, volumes, levées, débit de soupape et frottement ajustés sur les performances publiées (voir docs/CALIBRATION.md) : plausibles, non mesurés.

- <https://global.honda/en/POWEREDbyHONDA/1967_ra273e/>
- <https://global.honda/en/F1/machine/1966_HondaRA273/>

### v12-180

Recoupé par recherche web : 82 x 78, 4943 cm3, 287 kW (390 PS) à 6300, couple 480-490 Nm à 4500, RV 9,2-9,3. Non recoupé (connaissance générale, à vérifier) ou estimé : ordre 1-9-5-12-3-8-6-10-2-7-4-11, injection réelle K-Jetronic représentée par une injection indirecte, bielle, diamètres/levées de soupapes, calage de distribution, longueurs et diamètres d'admission et d'échappement, volumes de silencieux, cartographies, matériaux non cités, volant et inertie. Ordre des cylindres dans la configuration = position le long du vilebrequin : numéros constructeur 1-7-2-8-3-9-4-10-5-11-6-12. Calages de distribution, longueurs, diamètres d'admission et d'échappement, volumes, levées, débit de soupape et frottement ajustés sur les performances publiées (voir docs/CALIBRATION.md) : plausibles, non mesurés.

- <https://www.ferrari.com/en-GB/auto/testarossa>
- <https://www.ultimatespecs.com/car-specs/Ferrari/131838/Ferrari-Testarossa-Europe-market.html>
- <https://supercarnostalgia.com/blog/ferrari-testarossa>

### v16-90

Recoupé par recherche web : 86 x 64,5, 5995 cm3, V16 à 90°, RV 9,3, ~397 kW (540 bhp) à 8000, ~542 Nm à 6000. Non recoupé (connaissance générale, à vérifier) ou estimé : vilebrequins plats type Lamborghini Urraco et déphasage de 45° entre les deux demi-blocs (allumage régulier, NON documenté), prise de mouvement centrale non modélisée, bielle, diamètres/levées de soupapes, calage de distribution, longueurs et diamètres d'admission et d'échappement, volumes de silencieux, cartographies, matériaux non cités, volant et inertie. Ordre des cylindres dans la configuration = position le long du vilebrequin : numéros constructeur 1-9-2-10-3-11-4-12-5-13-6-14-7-15-8-16. Calages de distribution, longueurs, diamètres d'admission et d'échappement, volumes, levées, débit de soupape et frottement ajustés sur les performances publiées (voir docs/CALIBRATION.md) : plausibles, non mesurés.

- <https://www.ultimatespecs.com/car-specs/Cizeta-Moroder/M1800/V16T>
- <https://www.conceptcarz.com/w33722/cizeta-16t.aspx>
- <https://en.wikipedia.org/wiki/Cizeta_V16T>

### vr6-15

Recoupé par recherche web : 81 x 90,3 (90,0 selon certaines sources), RV 10, désaxage 12,5 mm, ordre 1-5-3-6-2-4, 128 kW, 235-240 Nm à 4200. Non recoupé (connaissance générale, à vérifier) ou estimé : bielle 164, 2 soupapes par cylindre (39/34,3), signe du désaxage, calage : les manetons réels sont décalés de 22° (15° de V + correction du désaxage), la config donne les angles d'allumage (120° réguliers) et la cinématique avec désaxage restitue le décalage physique, bielle, diamètres/levées de soupapes, calage de distribution, longueurs et diamètres d'admission et d'échappement, volumes de silencieux, cartographies, matériaux non cités, volant et inertie. Calages de distribution, longueurs, diamètres d'admission et d'échappement, volumes, levées, débit de soupape et frottement ajustés sur les performances publiées (voir docs/CALIBRATION.md) : plausibles, non mesurés.

- <https://en.wikipedia.org/wiki/VR6>
- <https://www.motor-car.net/vw-engines/item/13797-vw-vr6-engine>

### boxer-2

Recoupé par recherche web : 101 x 73, RV 12, 81 kW à 7750, papillons 50 mm ; couple 116 Nm à 6000 selon bikez/moto-data. Non recoupé (connaissance générale, à vérifier) ou estimé : couple retenu 119 Nm, bielle, diamètres/levées de soupapes, calage de distribution, longueurs et diamètres d'admission et d'échappement, volumes de silencieux, cartographies, matériaux non cités, volant et inertie. Calages de distribution, longueurs, diamètres d'admission et d'échappement, volumes, levées, débit de soupape et frottement ajustés sur les performances publiées (voir docs/CALIBRATION.md) : plausibles, non mesurés.

- <https://www.press.bmwgroup.com/south-africa/article/attachment/T0263899EN/367110>
- <https://www.ultimatespecs.com/motorcycles-specs/bmw/bmw-r-nine-t-2014>
- <https://en.wikipedia.org/wiki/BMW_R_nineT>

### boxer-4

Recoupé par recherche web : 99,5 x 79, 2457 cm3, SOHC i-AVLS, 123 kW et 229 Nm. Non recoupé (connaissance générale, à vérifier) ou estimé : RV 10, bielle 130,5, régimes 5600/4000, ordre 1-3-2-4, levée variable i-AVLS simplifiée, inégalité des collecteurs, bielle, diamètres/levées de soupapes, calage de distribution, longueurs et diamètres d'admission et d'échappement, volumes de silencieux, cartographies, matériaux non cités, volant et inertie. Calages de distribution, longueurs, diamètres d'admission et d'échappement, volumes, levées, débit de soupape et frottement ajustés sur les performances publiées (voir docs/CALIBRATION.md) : plausibles, non mesurés.

- <https://www.australiancar.reviews/?p=52486>
- <https://wikipedia.com/wiki/EJ25>

### boxer-6

Recoupé par recherche web : 3,6 l, RV 11,3, ~184 kW à 6100, 310 Nm à 4800. Non recoupé (connaissance générale, à vérifier) ou estimé : 100 x 76,4, bielle 127, soupapes 49/42,5, ordre 1-6-2-4-3-5, double allumage non modélisé, bielle, diamètres/levées de soupapes, calage de distribution, longueurs et diamètres d'admission et d'échappement, volumes de silencieux, cartographies, matériaux non cités, volant et inertie. Ordre des cylindres dans la configuration = position le long du vilebrequin : numéros constructeur 1-4-2-5-3-6. Calages de distribution, longueurs, diamètres d'admission et d'échappement, volumes, levées, débit de soupape et frottement ajustés sur les performances publiées (voir docs/CALIBRATION.md) : plausibles, non mesurés.

- <https://members.rennlist.com/jfk964/engine_types.htm>
- <https://newsroom.porsche.com/pdf/6d88d54c-007c-4f7f-b374-7520db07a095>
- <https://en.wikipedia.org/wiki/Porsche_964>

## Presets ajoutés (9)

Pour ces fiches, A signifie que cotes, performances et disposition (allumage ou échappement) sont recoupées ;
aucune n'a de cames publiées (distribution toujours estimée).

| id | Moteur | Alésage x course (mm) | cm3 | kW @ tr/min | Nm @ tr/min | Fiab. |
|---|---|---|---|---|---|---|
| i6-n52 | BMW N52B25 (325i Coupé E92, 218 ch) | 82 x 78.8 | 2497 | 160 @ 6500 | 250 @ 2750 | B |
| i2-f800 | BMW F800S / F800ST (Rotax 804, 2006-2010) | 82 x 75.6 | 798 | 62.5 @ 8000 | 86 @ 5800 | B |
| i2-hornet750 | Honda CB750 Hornet (2023) | 87 x 63.5 | 755 | 67.5 @ 9500 | 75 @ 7250 | B |
| i3-tplane | Triumph Tiger 900 (888 cc T-Plane, 2020-2023) | 78 x 61.9 | 887 | 70 @ 8750 | 87 @ 7250 | A |
| i4-cbf1000 | Honda CBF1000 / CBF1000A SC58 (2006-2009) | 75 x 56.5 | 998 | 72 @ 8000 | 93 @ 6500 | B |
| i4-cb650r | Honda CB650R (2019-2023) | 67 x 46 | 649 | 70 @ 12000 | 63 @ 8500 | A |
| i4-xj600 | Yamaha XJ600S Diversion (4BR, 1992-2003) | 58.5 x 55.7 | 599 | 45 @ 8500 | 54 @ 7000 | B |
| i2-cbf500 | Honda CBF500 (PC39, 2004-2006) | 73 x 59.6 | 499 | 42 @ 9500 | 45 @ 8000 | B |
| i2-cb500f | Honda CB500F (PC45/PC63, 471 cc, permis A2) | 67 x 66.8 | 471 | 35 @ 8600 | 43 @ 6500 | A |

### Écarts entre la demande et la réalité

- **CBF1000FA** : la FA (SC64, 2010+) a un 4 en 1 à silencieux unique. La ligne à deux silencieux est celle
  de la SC58 (2006-2009, 4 en 2 d'origine selon Wikipédia) ; `i4-cbf1000` est donc la SC58 (72 kW, 93 Nm).
  Si « 4-2/2-1 » voulait dire 4 en 2 en 1, il faut réunir les deux côtés vers un seul silencieux et prendre
  les valeurs SC64 (79 kW à 9000, ~96 Nm à 6500). L'appariement 1-2 / 3-4 et l'absence de liaison entre
  côtés ne sont pas vérifiés.
- **XJ600** : la ligne externes/internes retenue est celle de la XJ600S Diversion (source unique, extrait de
  recherche ; page non consultable). La XJ600 1984-1991 n'a pas été retenue.
- **CB650R** : 4 en 1 confirmé.
- **N52** : 250 Nm repris de la demande (non retrouvé dans les extraits). DISA non modélisée.
- **F800** : la bielle d'équilibrage n'est pas modélisée.

## Identité

Chaque preset porte un bloc `identity` (constructeur, code moteur, véhicule, années, usage, mots-clés).

### i6-n52

Recoupé par recherche web : 82 x 78,8 (79,0 selon une source), RV 11,0, 160 kW (218 ch) à 6500, double VANOS et Valvetronic, soupapes 32,2/27. Non recoupé (connaissance générale, à vérifier) ou estimé : couple 250 Nm à 2750 (imposé par la demande, non retrouvé dans les extraits), Valvetronic simplifié en lift_curve pleine charge, admission variable DISA non modélisée (longueur fixe), ordre 1-5-3-6-2-4, bielle, diamètres/levées de soupapes, calage de distribution, longueurs et diamètres d'admission et d'échappement, volumes de silencieux, cartographies, matériaux, volant et inertie.

- <https://www.wikipedia.org/wiki/BMW_N52>
- <https://www.auto-data.net/en/bmw-3-series-coupe-e92-325i-218hp-steptronic-27765>
- <https://www.encycarpedia.com/bmw/06-325i-coupe>

### i2-f800

Recoupé par recherche web : 82 x 75,6, 798 cm3, RV 12,0, calage 360°, bielle d'équilibrage pivotante, 62,5-63,5 kW à 8000, 86 Nm à 5800. Non recoupé (connaissance générale, à vérifier) ou estimé : bielle d'équilibrage non modélisée (les efforts primaires affichés ne sont donc pas compensés), échappement 2 en 1, bielle, diamètres/levées de soupapes, calage de distribution, longueurs et diamètres d'admission et d'échappement, volumes de silencieux, cartographies, matériaux, volant et inertie.

- <https://en.wikipedia.org/wiki/BMW_F800S>
- <https://www.press.bmwgroup.com/global/article/attachment/T0022462EN/42058>
- <https://gk-2020.rotax.com/en/100-years/historical-vehicles-engines/detail/type-804.html>

### i2-hornet750

Recoupé par recherche web : 87 x 63,5, 755 cm3, RV 11,0, 270°, papillons 46 mm, ~67-67,5 kW à 9500, ~75 Nm à 7250. Non recoupé (connaissance générale, à vérifier) ou estimé : distribution Unicam, bielle, diamètres/levées de soupapes, calage de distribution, longueurs et diamètres d'admission et d'échappement, volumes de silencieux, cartographies, matériaux, volant et inertie.

- <https://global.honda/en/CB/models/2023_cb750-hornet>
- <https://powersports.honda.com/motorcycle/standard/cb750-hornet/cb750-hornet>
- <https://mcnews.com.au/?p=400821>

### i3-tplane

Recoupé par recherche web : 78 x 61,9, 888 cm3, RV 11,27, 70 kW à 8750, 87 Nm à 7250, ordre 1-3-2 à intervalles 180-270-270 (manetons à 90°). Non recoupé (connaissance générale, à vérifier) ou estimé : papillons, bielle, diamètres/levées de soupapes, calage de distribution, longueurs et diamètres d'admission et d'échappement, volumes de silencieux, cartographies, matériaux, volant et inertie.

- <https://triumph-motorcycles.ca/motorcycles/adventure/tiger-900-2023/specification>
- <https://www.triumphmotorcycles.co.nz/motorcycles/adventure/tiger-900-2023/specification>
- <https://www.visordown.com/features/workshop/triumph-tiger-900-t-plane-engine-explained>

### i4-cbf1000

Recoupé par recherche web : dossier de presse Honda : 75 x 56,5, RV 11,0, papillons 36 mm, 72 kW à 8000, 93 Nm à 6500 ; Wikipédia : 4 en 2 d'origine (SC58), 4 en 1 à partir de 2010. Non recoupé (connaissance générale, à vérifier) ou estimé : appariement 1-2 / 3-4 sans liaison entre côtés (demande de l'utilisateur, non vérifié), ordre 1-2-4-3. La CBF1000FA (SC64, 2010+, 79 kW) a un silencieux unique et n'est PAS ce preset, bielle, diamètres/levées de soupapes, calage de distribution, longueurs et diamètres d'admission et d'échappement, volumes de silencieux, cartographies, matériaux, volant et inertie.

- <https://hondanews.eu/eu/en/motorcycles/media/pressreleases/34833/cbf1000-press-pack>
- <https://en.wikipedia.org/wiki/Honda_CBF1000>

### i4-cb650r

Recoupé par recherche web : 67 x 46, 649 cm3, RV 11,6, papillons 32 mm, 70 kW à 12000, 63 Nm à 8500 (9500 selon la fiche européenne), échappement 4 en 1. Non recoupé (connaissance générale, à vérifier) ou estimé : ordre 1-2-4-3, bielle, diamètres/levées de soupapes, calage de distribution, longueurs et diamètres d'admission et d'échappement, volumes de silencieux, cartographies, matériaux, volant et inertie.

- <https://powersports.honda.com/-/media/products/family/cb650r/brochure/2025/2025-cb650r-brochure.pdf>
- <https://www.motorcyclespecs.co.za/model/Honda/honda_cb650r_20.html>
- <https://powersports.honda.com/motorcycle/standard/cb650r/2025/cb650r-e-clutch>

### i4-xj600

Recoupé par recherche web : 58,5 x 55,7, 598 cm3, RV 10, 2 soupapes par cylindre, refroidi par air, 4 carburateurs Mikuni BDS28, ~45 kW à 8500, tubes externes 1+4 à gauche et internes 2+3 à droite (extrait cyclechaos). Non recoupé (connaissance générale, à vérifier) ou estimé : couple (54 Nm/7000), ordre 1-2-4-3, gicleurs, bielle, diamètres/levées de soupapes, calage de distribution, longueurs et diamètres d'admission et d'échappement, volumes de silencieux, cartographies, matériaux, volant et inertie.

- <https://cyclechaos.com/wiki/Yamaha_XJ600S_Diversion>
- <https://motorcyclespecs.co.za/model/yamaha/yamaha_xj600s%20diver%2092.htm>
- <https://global.yamaha-motor.com/showroom/cp/collection/diversion600_xj600s/>

### i2-cbf500

Recoupé par recherche web : 73 x 59,6 (59,5 pour l'ancienne CB500), 499 cm3, RV 10,5, 2 carburateurs de 34 mm, 41-42 kW à 9500, 45 Nm à 8000. Non recoupé (connaissance générale, à vérifier) ou estimé : calage 180°, gicleurs, bielle, diamètres/levées de soupapes, calage de distribution, longueurs et diamètres d'admission et d'échappement, volumes de silencieux, cartographies, matériaux, volant et inertie.

- <https://www.webbikeworld.com/honda-cbf500/>
- <https://www.totalmotorcycle.com/motorcyclespecshandbook/honda/2004-honda-CBF500/>
- <https://www.cyclechaos.com/wiki/Honda_CBF500>

### i2-cb500f

Recoupé par recherche web : 67 x 66,8, 471 cm3, RV 10,7, papillon 34 mm, 180°, 35 kW à 8600, 43 Nm à 6500. Non recoupé (connaissance générale, à vérifier) ou estimé : codes châssis PC45/PC63, bielle, diamètres/levées de soupapes, calage de distribution, longueurs et diamètres d'admission et d'échappement, volumes de silencieux, cartographies, matériaux, volant et inertie.

- <https://honda.co.uk/motorcycles/range/street/cb500f/specifications.html>
- <https://hondanews.com/en-US/powersports/releases/release-f43bcac5ded8efe77b071fcb0c01a25b-2024-honda-cb500f-specifications>

### i4-k9k

Diesel suralimenté : Renault 1.5 dCi 110 (K9K 836). Recoupé : 76 x 80,5, 1461 cm3, RV 15,2, 8 soupapes, 1-3-4-2, 81 kW à 4000, 240 Nm à 1750. Une seule source (version voisine) : diamètres, levées et durées des soupapes, entraxe de bielle. Estimé : calage de distribution, tout le turbo (roues, sections, inertie, rendements, pression visée), échangeur, trous d'injecteur, cartes de rampe, d'avance et d'EGR, quantité de pleine charge, swirl, conduits, FAP, silencieux, volant.

- <https://www.auto-data.net/fr/renault-megane-iii-1.5-dci-110hp-fap-16729>
- <https://www.engine-specs.net/?p=6835>
- <https://en.wikipedia.org/wiki/Renault_K-Type_engine>
