// Chargement, version « page unique » : tout est embarqué dans des balises (voir loader-site.js pour le site statique).
const Loader = {
  urls: {},
  async module() { return WebAssembly.compile(Uint8Array.from(atob($('wasm').textContent.trim()), (c) => c.charCodeAt(0))); },
  worker(name) { return this.urls[name] = this.urls[name] || URL.createObjectURL(new Blob([$('src-' + name).textContent], { type: 'text/javascript' })); },
};
