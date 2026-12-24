'use strict';
// Chargement, version « site statique » : fichiers voisins, chemins relatifs à ce script, aucun script en ligne.
const Loader = {
  base: document.currentScript.src,
  url(f) { return new URL(f, this.base).href; },
  async module() {
    const get = async () => { const r = await fetch(this.url('../enginesim.wasm')); if (!r.ok) throw new Error('enginesim.wasm introuvable (' + r.status + ')'); return r; };
    try { return await WebAssembly.compileStreaming(await get()); }
    catch (e) { return WebAssembly.compile(await (await get()).arrayBuffer()); }        // serveur sans type application/wasm
  },
  sources: { live: ['abi', 'live-worker'], dyno: ['abi', 'dyno-worker'] },
  blobs: {},
  worker(name) {
    if (name === 'player') return this.url('player-worklet.js');
    if (self.origin !== 'null') return this.url(`worker-${name}.js`);
    // Page isolée (iframe ou CSP « sandbox » sans allow-same-origin) : un worker ne peut pas y être ouvert par son
    // adresse. On passe par un petit blob local qui importe les mêmes fichiers.
    return this.blobs[name] = this.blobs[name] || URL.createObjectURL(new Blob([`'use strict';\nimportScripts(${this.sources[name].map((f) => JSON.stringify(this.url(f + '.js'))).join(', ')});\n`], { type: 'text/javascript' }));
  },
};
