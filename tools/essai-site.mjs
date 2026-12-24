// Essai du site statique (release/site) dans un vrai Chrome sans fenêtre, avec les contraintes du site hôte :
// CSP « sandbox » (origine nulle) et bandeau de 62 px qui décale les éléments sticky/fixed.
//   node tools/essai-site.mjs [ids de moteurs...] [--dir release/site] [--shots dossier]
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..'), argv = process.argv.slice(2);
const opt = (n, d) => { const i = argv.indexOf(n); return i < 0 ? d : argv.splice(i, 2)[1]; };
const dir = path.resolve(root, opt('--dir', 'release/site')), shots = opt('--shots', ''), ids = argv.length ? argv : ['v2-75', 'i4', 'i5'];
const TYPES = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.wasm': 'application/wasm', '.woff2': 'font/woff2', '.txt': 'text/plain' };
const BAR = `<style>html{padding-top:62px!important}</style><script>addEventListener('load',()=>setTimeout(()=>document.querySelectorAll('body *').forEach((e)=>{const s=getComputedStyle(e),t=parseFloat(s.top);if(/fixed|sticky/.test(s.position)&&Number.isFinite(t))e.style.setProperty('top',t+62+'px','important')}),500))</script></head>`;
const server = http.createServer((q, r) => {
  const f = path.join(dir, decodeURIComponent(new URL(q.url, 'http://x').pathname).replace(/^\/essai\//, '').replace(/^$/, 'index.html'));
  if (!f.startsWith(dir) || !fs.existsSync(f)) { r.writeHead(404); return r.end(); }
  let d = fs.readFileSync(f); if (f.endsWith('index.html')) d = d.toString().replace('</head>', BAR);
  r.writeHead(200, { 'Content-Type': TYPES[path.extname(f)] || 'application/octet-stream', 'Access-Control-Allow-Origin': '*', 'X-Content-Type-Options': 'nosniff', 'Content-Security-Policy': 'sandbox allow-scripts allow-forms allow-popups allow-popups-to-escape-sandbox allow-modals allow-downloads' }); r.end(d);
});
await new Promise((r) => server.listen(0, '127.0.0.1', r));
const exe = [process.env.CHROME, 'C:/Program Files/Google/Chrome/Application/chrome.exe', 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe', '/usr/bin/google-chrome', '/usr/bin/chromium'].find((f) => f && fs.existsSync(f));
if (!exe) throw new Error('Chrome ou Edge introuvable (variable CHROME).');
const prof = fs.mkdtempSync(path.join(os.tmpdir(), 'essai-site-')), w = (ms) => new Promise((r) => setTimeout(r, ms));
const p = spawn(exe, ['--headless=new', '--mute-audio', '--no-first-run', '--autoplay-policy=no-user-gesture-required', '--remote-debugging-port=0', '--user-data-dir=' + prof, 'about:blank'], { stdio: 'ignore' });
let bad = 0; const check = (ok, t) => { if (!ok) bad++; console.log((ok ? 'ok     ' : 'ÉCHEC  ') + t); };
try {
  const pf = path.join(prof, 'DevToolsActivePort'); for (let i = 0; i < 90 && !fs.existsSync(pf); i++) await w(500); await w(300);
  const port = fs.readFileSync(pf, 'utf8').split('\n')[0]; let tab; for (let i = 0; i < 40 && !tab; i++) { tab = (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find((t) => t.type === 'page'); if (!tab) await w(300); }
  const ws = new WebSocket(tab.webSocketDebuggerUrl); await new Promise((r) => { ws.onopen = r; }); let id = 0; const wait = {};
  ws.onmessage = (m) => { const d = JSON.parse(m.data); if (d.id) wait[d.id]?.(d.result || d); else if (d.method === 'Runtime.exceptionThrown') check(false, 'exception : ' + (d.params.exceptionDetails.exception?.description || d.params.exceptionDetails.text).slice(0, 300)); };
  const c = (method, params = {}) => new Promise((r) => { wait[++id] = r; ws.send(JSON.stringify({ id, method, params })); });
  const ev = async (expression) => { const r = await c('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true, userGesture: true }); if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description || expression); return r.result?.value; };
  const shot = async (n) => { if (shots) { fs.mkdirSync(shots, { recursive: true }); fs.writeFileSync(path.join(shots, n + '.png'), Buffer.from((await c('Page.captureScreenshot')).data, 'base64')); } };
  await c('Runtime.enable'); await c('Page.enable'); await c('Emulation.setDeviceMetricsOverride', { width: 1440, height: 900, deviceScaleFactor: 1, mobile: false });
  await c('Page.navigate', { url: `http://127.0.0.1:${server.address().port}/essai/` });
  for (let i = 0; i < 60 && !(await ev('typeof Store!=="undefined"&&!!Store.presets&&!!Live.layout')); i++) await w(500);
  check(await ev('self.origin') === 'null', 'page isolée (origine nulle)'); check(await ev('Drive.status') === 'off', 'moteur éteint au chargement'); await w(1000);
  for (const pane of ['conf', 'res']) check(await ev(`(()=>{App.show('${pane}');const p=document.getElementById('${pane}'),t=p.querySelector('.tabs');return Math.abs(t.getBoundingClientRect().top-p.getBoundingClientRect().top)<4})()`), 'onglets en haut : ' + pane);
  for (const m of ids) {
    await ev(`Store.loadPreset('${m}')`); await w(2500); check(await ev('Drive.status') === 'off', m + ' : éteint après le choix'); await ev('Drive.crank()'); await w(6000);
    const s = JSON.parse(await ev(`JSON.stringify({s:Drive.status,rpm:Math.round(Live.scalar('rpm')),dx:Live.dx,load:+Live.load.toFixed(2),gaps:Live.miss,err:Live.error})`));
    check(s.s === 'run' && s.rpm > 300 && !s.err, `${m} : ${s.s}, ${s.rpm} tr/min, maille ${s.dx} mm, charge ${s.load}`);
    check(await ev(`(()=>{const m=ExhaustView.pipeIndex(Live.layout,Store.cfg);return Store.cfg.exhaust.pipes.every(p=>m.has(p.id))})()`), m + ' : pressions reliées à tous les tubes'); await shot(m);
  }
  c('Browser.close'); await w(700);
} catch (e) { check(false, String(e.message || e)); } finally { p.kill(); server.close(); try { fs.rmSync(prof, { recursive: true, force: true }); } catch { /* fichier encore ouvert */ } }
console.log(bad ? `${bad} échec(s)` : 'Tout est bon.'); process.exit(bad ? 1 : 0);
