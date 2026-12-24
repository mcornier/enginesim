// Assemble dist/index.html : une page autonome (CSS, scripts, workers et wasm en base64), non minifiée.
//   node tools/build.mjs          compile le cœur Rust puis assemble -> dist/index.html
//   node tools/build.mjs --mock   module bouchon à la place du wasm  -> dist/mock.html (développement seulement)
//   --no-cargo                    réutilise le wasm déjà compilé
//   --zip                         en plus : site statique release/site/ et release/banc-moteur.zip (hors ligne, chemins
//                                 relatifs, compatible « script-src 'self' 'wasm-unsafe-eval' »)
//   --fetch-vendor                télécharge une fois three.js r128, les polices Barlow et leurs licences dans web/vendor
//                                 et web/fonts, nécessaires à --zip
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import zlib from 'node:zlib';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const mock = process.argv.includes('--mock');
const web = (f) => { const s = fs.readFileSync(path.join(root, 'web', f), 'utf8').replace(/\r\n/g, '\n'); return f === 'index.html' ? titled(s) : s; };
// La page s'appelle « Banc moteur » dès qu'un preset 2 temps est livré, « Banc moteur 4 temps » avant.
const TWO = mock || fs.readdirSync(path.join(root, 'presets')).some((f) => f.endsWith('.json') && JSON.parse(fs.readFileSync(path.join(root, 'presets', f), 'utf8')).cycle === 'two_stroke');
const titled = (s) => (TWO ? s.replaceAll('Banc moteur 4 temps', 'Banc moteur').replaceAll('Simulateur de moteur 4 temps', 'Simulateur de moteur 4 temps et 2 temps') : s);
const js = (names) => names.map((n) => `// ===== ${n}.js =====\n${web(`js/${n}.js`)}`).join('\n');
// Un « </script » dans une source couperait la balise.
const safe = (s) => s.replace(/<\/script/gi, '<\\/script').replace(/<!--/g, '<\\!--');

if (process.argv.includes('--fetch-vendor')) await fetchVendor();

const MOCK = mock ? ['mock'] : [];
const PAGE = ['util', 'loader', 'exhaust-models', 'abi', 'player-worklet', 'store', 'geometry', 'view3d', 'live', 'exhaustview', 'charts', 'controls', 'extras', 'dials', 'drive', 'results', 'config-tabs', 'export', 'picker', 'app'];
const SOURCES = { live: ['abi', 'live-worker'], dyno: ['abi', 'dyno-worker'], player: ['player-worklet'] };

let core = '', presets = '', wasm = null;
if (mock) {
  const dir = path.join(root, 'presets');
  const list = fs.readdirSync(dir).filter((f) => f.endsWith('.json')).map((f) => JSON.parse(fs.readFileSync(path.join(dir, f), 'utf8')));
  presets = `const MOCK_PRESETS = ${JSON.stringify(list)};\n`;
} else {
  if (!process.argv.includes('--no-cargo')) execFileSync('cargo', ['build', '--release', '--target', 'wasm32-unknown-unknown', '-p', 'enginesim-wasm'], { cwd: root, stdio: 'inherit' });
  wasm = fs.readFileSync(path.join(root, 'target/wasm32-unknown-unknown/release/enginesim_wasm.wasm'));
  const need = ['memory', 'alloc', 'dealloc', 'free_json', 'presets_json', 'describe', 'dyno_point', 'live_new', 'live_free', 'live_set', 'live_render', 'live_state', 'live_layout', 'last_error', 'recommended_dx', 'materials_json'];
  const mod = new WebAssembly.Module(wasm), have = WebAssembly.Module.exports(mod).map((e) => e.name), miss = need.filter((n) => !have.includes(n));
  if (miss.length) throw new Error('Exports wasm manquants : ' + miss.join(', '));
  if (WebAssembly.Module.imports(mod).length) throw new Error('Le wasm demande des imports : ' + JSON.stringify(WebAssembly.Module.imports(mod)));
  core = `<script type="text/plain" id="wasm">${wasm.toString('base64')}</script>\n`;
  console.log(`wasm : ${(wasm.length / 1024).toFixed(0)} Kio`);
}
const workers = Object.entries(SOURCES).map(([id, names]) => `<script type="text/plain" id="src-${id}">\n${safe((id === 'player' ? '' : presets) + js([...(id === 'player' ? [] : MOCK), ...names]))}</script>`).join('\n');
// Note de fiabilité (A, B, C) de chaque preset, lue dans le tableau de docs/PRESETS.md.
const grades = Object.fromEntries([...fs.readFileSync(path.join(root, 'docs/PRESETS.md'), 'utf8').matchAll(/^\| ([\w-]+) \|.*\| ([ABC]) \|\s*$/gm)].map((m) => [m[1], m[2]]));
if (Object.keys(grades).length < 20) throw new Error('Tableau de fiabilité introuvable dans docs/PRESETS.md');
const page = `<script>\n'use strict';\n${safe(`const RELIABILITY = ${JSON.stringify(grades)};\n` + presets + js([...MOCK, ...PAGE]))}</script>`;

// Fonctions de remplacement : le contenu peut contenir des « $ ».
const html = web('index.html')
  .replace('<link rel="stylesheet" href="style.css">', () => `<style>\n${web('style.css')}</style>`)
  .replace('<!-- build:sources -->', () => `${core}${workers}\n${page}`);
const out = path.join(root, 'dist', mock ? 'mock.html' : 'index.html');
fs.mkdirSync(path.dirname(out), { recursive: true });
fs.writeFileSync(out, html);
console.log(`${path.relative(root, out)} : ${(html.length / 1024).toFixed(0)} Kio`);
if (process.argv.includes('--zip') && !mock) buildSite();

// --- Site statique ---------------------------------------------------------------------------------
function buildSite() {
  const dir = path.join(root, 'release', 'site'), files = new Map(), put = (n, d) => files.set(n, Buffer.from(d));
  const names = PAGE.map((n) => (n === 'loader' ? 'loader-site' : n)), strict = (s) => `'use strict';\n${s}`;
  for (const n of new Set([...names, ...Object.values(SOURCES).flat()])) put(`js/${n}.js`, strict(web(`js/${n}.js`)));
  put('js/reliability.js', `// Généré depuis docs/PRESETS.md : fiabilité des données de chaque moteur (A, B, C).\nconst RELIABILITY = ${JSON.stringify(grades, null, 1)};\n`);
  for (const [id, list] of Object.entries(SOURCES)) if (id !== 'player') put(`js/worker-${id}.js`, `'use strict';\nimportScripts(${list.map((n) => `'${n}.js'`).join(', ')});\n`);
  put('style.css', web('style.css')); put('enginesim.wasm', wasm);
  const missing = [];
  for (const f of ['vendor/three.min.js', 'vendor/three-LICENSE.txt', 'fonts/fonts.css', 'fonts/OFL.txt']) if (!fs.existsSync(path.join(root, 'web', f))) missing.push(f);
  for (const d of ['vendor', 'fonts']) { const p = path.join(root, 'web', d); if (fs.existsSync(p)) for (const f of fs.readdirSync(p)) put(`${d}/${f}`, fs.readFileSync(path.join(p, f))); }
  const tags = ['vendor/three.min.js', 'js/reliability.js', ...names.map((n) => `js/${n}.js`)].map((f) => `<script src="${f}"></script>`).join('\n');
  const page = web('index.html').replace(/<meta name="claude:search"[^>]*>\n/, '').replace(/<link rel="stylesheet" href="https:[^>]*>/, '<link rel="stylesheet" href="fonts/fonts.css">').replace(/<script src="https:[^>]*><\/script>\n/, '').replace('<!-- build:sources -->', () => tags);
  if (/(src|href)="(https?:|\/)/.test(page)) throw new Error('Le site contient un chemin absolu ou externe.');
  put('index.html', page);
  put('LISEZMOI.txt', titled('Banc moteur 4 temps') + ', site statique.\nDécompressez dans n\'importe quel dossier servi en http(s) et ouvrez index.html. Aucun accès réseau externe.\nCSP compatible : script-src \'self\' \'wasm-unsafe-eval\'; style-src \'self\'; worker-src \'self\'; font-src \'self\'; connect-src \'self\'.\n\nComposants tiers\nthree.js r128, licence MIT : vendor/three-LICENSE.txt\nBarlow et Barlow Semi Condensed, SIL Open Font License 1.1 : fonts/OFL.txt\n');
  fs.rmSync(dir, { recursive: true, force: true });
  for (const [n, d] of files) { const f = path.join(dir, n); fs.mkdirSync(path.dirname(f), { recursive: true }); fs.writeFileSync(f, d); }
  const zipName = missing.length ? 'banc-moteur-incomplet.zip' : 'banc-moteur.zip'; fs.writeFileSync(path.join(root, 'release', zipName), zip(files));
  console.log(`release/site : ${files.size} fichiers ; release/${zipName}`);
  if (missing.length) { console.error('ATTENTION, il manque : ' + missing.join(', ') + '. Lancez une fois : node tools/build.mjs --fetch-vendor --zip'); process.exitCode = 1; }
}
/** Archive zip (deflate), noms en UTF-8. */
function zip(files) {
  const T = Array.from({ length: 256 }, (_, n) => { for (let k = 0; k < 8; k++) n = n & 1 ? 0xedb88320 ^ (n >>> 1) : n >>> 1; return n >>> 0; }), crc = (b) => { let c = -1; for (const x of b) c = T[(c ^ x) & 255] ^ (c >>> 8); return (c ^ -1) >>> 0; };
  const body = [], dir = []; let at = 0;
  for (const [name, data] of files) {
    const n = Buffer.from(name), z = zlib.deflateRawSync(data, { level: 9 }), h = Buffer.alloc(26);
    h.writeUInt16LE(20, 0); h.writeUInt16LE(0x800, 2); h.writeUInt16LE(8, 4); h.writeUInt16LE(0x21, 8); h.writeUInt32LE(crc(data), 10); h.writeUInt32LE(z.length, 14); h.writeUInt32LE(data.length, 18); h.writeUInt16LE(n.length, 22);
    const tail = Buffer.alloc(14); tail.writeUInt32LE(at, 10); dir.push(Buffer.from('504b01021400', 'hex'), h, tail, n);
    body.push(Buffer.from('504b0304', 'hex'), h, n, z); at += 30 + n.length + z.length;
  }
  const d = Buffer.concat(dir), end = Buffer.alloc(22); end.writeUInt32LE(0x06054b50, 0); end.writeUInt16LE(files.size, 8); end.writeUInt16LE(files.size, 10); end.writeUInt32LE(d.length, 12); end.writeUInt32LE(at, 16);
  return Buffer.concat([...body, d, end]);
}
/** Télécharge three.js, les polices et leurs licences. Seul accès réseau de l'outil, jamais fait sans l'option. */
async function fetchVendor() {
  const get = async (u, o) => { const r = await fetch(u, o); if (!r.ok) throw new Error(`${u} : ${r.status}`); return Buffer.from(await r.arrayBuffer()); }, save = (f, d) => { const p = path.join(root, 'web', f); fs.mkdirSync(path.dirname(p), { recursive: true }); fs.writeFileSync(p, d); };
  const three = await get('https://cdnjs.cloudflare.com/ajax/libs/three.js/r128/three.min.js'); if (!three.includes('"128"')) throw new Error('three.js : version inattendue'); save('vendor/three.min.js', three);
  save('vendor/three-LICENSE.txt', await get('https://raw.githubusercontent.com/mrdoob/three.js/r128/LICENSE')); save('fonts/OFL.txt', await get('https://raw.githubusercontent.com/google/fonts/main/ofl/barlow/OFL.txt'));
  const link = /href="(https:\/\/fonts\.googleapis\.com[^"]+)"/.exec(web('index.html'))[1].replace(/&amp;/g, '&'); let css = (await get(link, { headers: { 'User-Agent': 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0 Safari/537.36' } })).toString(), k = 0;
  css = css.replace(/\/\* (?!latin)[\w-]+ \*\/\s*@font-face \{[^}]*\}\s*/g, '');
  for (const u of new Set(css.match(/https:\/\/[^)]+\.woff2/g) || [])) { const f = `barlow-${++k}.woff2`; save('fonts/' + f, await get(u)); css = css.replaceAll(u, f); }
  if (!k || css.includes('https:')) throw new Error('Feuille de polices inattendue'); save('fonts/fonts.css', css);
}
