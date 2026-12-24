# EngineSim (banc moteur)

Simulateur de moteurs en Rust/WebAssembly avec interface JS : gaz 1D, cylindre 0D, son calculé. Aucun backend.
Dialogue, interface, commentaires et notes en **français**.

**Pour reprendre le travail : lire `docs/reprise/README.md`**, puis `docs/ARCHITECTURE.md` (contrats).

## Règles
- Le son est la pression rayonnée calculée : ni oscillateur, ni échantillon.
- Aucun code physique ne lit `reference` ; aucun cas particulier par moteur. Une valeur sourcée ne s'ajuste pas ;
  `docs/PRESETS.md` distingue sourcé et estimé.
- Le moteur est éteint au chargement et à chaque changement de moteur. Il ne démarre que par le démarreur. Le régime ne
  dépend que de l'utilisateur ; les séquences ne partent jamais seules.
- Nouveau champ de configuration : optionnel, avec valeur par défaut serde.
- `web/js/mock.js` ne va jamais en production.
- Fins de ligne mélangées (CRLF et LF) : garder celles du fichier, normaliser avant `git merge-file`.
- L'utilisateur juge à l'oreille ; nous ne pouvons que mesurer. Le dire, et fournir des WAV avant/après.
- Le manager (session principale) délègue à des sous-agents, un propriétaire par fichier, une branche ou un worktree
  par chantier. Ne pas brider leur CPU.

## Commandes
```
rustup target add wasm32-unknown-unknown
cargo test --release --no-fail-fast
cargo run --release -p enginesim-cli -- dyno all     # aussi run, log, trace, wav, calibrate, idle selon la branche
node tools/build.mjs --zip                            # dist/index.html, release/site, release/banc-moteur.zip
node crates/wasm/test.mjs presets                     # donner une section : sans argument, c'est très long et muet
node tools/essai-site.mjs v2-75 i4 i5                 # page réelle dans Chrome, contraintes du site hôte
```

## Contraintes du site hôte (zip importé par l'utilisateur)
- CSP `sandbox` sans `allow-same-origin` : origine nulle. `new Worker(url)` échoue (blob dans `web/js/loader-site.js`) ;
  localStorage, IndexedDB et cookies lèvent une erreur au simple accès.
- Un bandeau de 62 px est injecté, et son script décale de 62 px tout élément `sticky` ou `fixed`, même dans un panneau.
  Ne pas utiliser `sticky` : garder les barres hors de la zone défilante.
