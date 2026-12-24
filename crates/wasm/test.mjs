// Contrôle du module wasm sous node, avec l'enveloppe web/js/abi.js telle quelle.
//   node crates/wasm/test.mjs [chemin.wasm] [presets|leak|fuzz|bench ...]
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');
const args = process.argv.slice(2), file = args[0]?.endsWith('.wasm') ? args.shift() : path.join(root, 'target/wasm32-unknown-unknown/release/enginesim_wasm.wasm');
const want = (k) => !args.length || args.includes(k);
const { EngineCore, LIVE } = new Function(fs.readFileSync(path.join(root, 'web/js/abi.js'), 'utf8') + '\nreturn { EngineCore, LIVE };')();
const module = new WebAssembly.Module(fs.readFileSync(file));
console.log('imports', WebAssembly.Module.imports(module).length, 'exports', WebAssembly.Module.exports(module).map((e) => e.name).join(' '));
const core = await EngineCore.create({ module });
const presets = core.presets(), clone = (x) => JSON.parse(JSON.stringify(x));
let bad = 0;
const check = (ok, what) => { if (!ok) { bad++; console.log('ECHEC', what); } };
const deepFinite = (o, p = '') => { if (typeof o === 'number') return Number.isFinite(o) ? null : p; if (o && typeof o === 'object') for (const k in o) { const r = deepFinite(o[k], p + '.' + k); if (r) return r; } return null; };
console.log('presets', presets.length, 'matériaux', core.materials().length);

if (want('presets')) for (const c of presets) {
  const d = core.describe(c); check(!d.error && d.cylinder_count === c.cylinders.length, c.id + ' describe ' + d.error);
  const p = core.dynoPoint(c, Math.round(c.operating.redline_rpm * 0.7), 1, 0);
  check(!p.error, c.id + ' dyno ' + p.error); check(!deepFinite(p), c.id + ' non fini ' + deepFinite(p));
  check(p.orders.flat().length === 128 && p.wave.length === 2048 && p.probes.every((q) => q.trace.length === 256 && 'cylinder' in q && q.kind) && p.cylinders.every((q) => q.p_trace.length === 360), c.id + ' formes');
  const e = core.liveNew(c, 48000, 0.02); e.set(LIVE.TARGET, 4000); e.set(LIVE.MODE, 1); e.set(LIVE.THROTTLE, 1); const [L] = e.render(24000), st = new Float32Array(e.size); e.readState(st);
  const s = (n) => st[e.layout.scalars.indexOf(n)]; check(L.every(Number.isFinite) && st.every(Number.isFinite), c.id + ' direct non fini'); check(Math.abs(s('rpm') - 4000) < 5, c.id + ' régime ' + s('rpm')); check(s('faults') === 0, c.id + ' défauts');
  check(L.some((x) => Math.abs(x) > 0.02), c.id + ' muet'); e.free();
}
if (want('leak')) {
  const mem = () => core.x.memory.buffer.byteLength / 1048576; let a = 0;
  for (let i = 0; i < 200; i++) { const c = presets[i % presets.length], e = core.liveNew(c, 48000, 0.02); e.render(256); e.free(); core.describe(c); if (i === 51) a = mem(); }
  console.log(`mémoire après 52 créations ${a.toFixed(1)} Mio, après 200 : ${mem().toFixed(1)} Mio`); check(mem() <= a + 0.1, 'fuite');
}
if (want('fuzz')) {
  let seed = 12345; const rnd = () => (seed = (seed * 1103515245 + 12345) % 2147483648) / 2147483648, pick = (a) => a[Math.floor(rnd() * a.length)];
  const leaves = (o, out = []) => { for (const k in o) { out.push([o, k]); if (o[k] && typeof o[k] === 'object') leaves(o[k], out); } return out; };
  const N = +(process.env.N || 1500), stat = {}; let okCount = 0;
  for (let i = 0; i < N; i++) {
    const c = clone(pick(presets)); delete c.reference; const muts = 1 + Math.floor(rnd() * 3), log = [];
    for (let k = 0; k < muts; k++) { const [o, key] = pick(leaves(c)), v = o[key]; let n;
      if (typeof v === 'number') n = pick([0, -1, 1, v * 0.1, v * 0.3, v * 0.7, v * 1.4, v * 3, v * 10, -v, 1e9, 1e-9, 1e300, v + 1]);
      else if (Array.isArray(v)) n = pick([[], v.slice(1), v.concat(v), v.slice().reverse()]);
      else if (typeof v === 'string') n = pick(['', 'zzz', 'diesel', 'carburetor', 'port_injection', 'direct_injection', 'plenum', 'individual_throttles', 'compression']);
      else if (typeof v === 'boolean') n = !v; else n = null;
      o[key] = n; log.push(key + '=' + JSON.stringify(n)?.slice(0, 40)); }
    let stage = 'describe';
    try {
      const d = core.describe(c); if (d.error) { stat[d.error.replace(/[-\d.e+]+/g, '#').slice(0, 60)] = 1; let threw = false; try { core.liveNew(c, 48000, 0.03).free(); } catch (e) { if (e instanceof WebAssembly.RuntimeError) throw e; threw = true; } check(threw, 'refus incohérent ' + log); continue; }
      stage = 'live'; let e; try { e = core.liveNew(c, 48000, 0.03); } catch (x) { if (x instanceof WebAssembly.RuntimeError) throw x; continue; }
      okCount++; e.set(LIVE.STARTER, 1); e.set(LIVE.THROTTLE, 0.3); e.render(9600); e.set(LIVE.STARTER, 0); e.set(LIVE.MODE, 1); e.set(LIVE.TARGET, 5000); const [L] = e.render(4800), st = new Float32Array(e.size); e.readState(st);
      check(L.every(Number.isFinite) && st.every(Number.isFinite), 'non fini : ' + c.id + ' ' + log); if (st[e.layout.scalars.indexOf('faults')]) { console.log('  défaut récupéré', c.id, log.join(' ')); } e.free();
      if (i % 10 === 0) { stage = 'dyno'; const p = core.dynoPoint(c, 3000, 1, 0); if (!p.error) check(!deepFinite(p), 'banc non fini ' + log); }
    } catch (x) { bad++; console.log('PANIQUE', stage, c.id, log.join(' '), String(x.message).slice(0, 80)); break; }
  }
  console.log(`fuzz : ${N} configurations, ${okCount} acceptées, ${Object.keys(stat).length} messages d'erreur distincts`);
  for (const b of ['', '{', 'null', '[]', '{"id":1}']) { const r = core.describe(b); check(!!r.error, 'JSON ' + b); }
}
if (want('bench')) {
  const dxs = (process.env.DX || '12.5,16,20,25,32,40').split(',').map(Number); console.log('coût (calcul / temps réel) à 80 % de la zone rouge, pleins gaz'); console.log('preset'.padEnd(11), 'conseil', ...dxs.map((d) => String(d).padStart(6)), 'au conseil');
  for (const c of presets) {
    const dx = core._withConfig(c, (p, n) => core.x.recommended_dx(p, n)) * 1000; const r = [...dxs, dx].map((dx) => { const e = core.liveNew(c, 48000, dx / 1000); e.set(LIVE.THROTTLE, 1); e.set(LIVE.TARGET, 0.8 * c.operating.redline_rpm); e.set(LIVE.MODE, 1); e.skip(12000); let x = 1e9; for (let k = 0; k < 6; k++) { const t = performance.now(); for (let i = 0; i < 16; i++) e.skip(512); x = Math.min(x, (performance.now() - t) / 1000 / (16 * 512 / 48000)); } e.free(); return x; }); // meilleur de 6 : écarte la charge des autres processus
    console.log(c.id.padEnd(11), dx.toFixed(1).padStart(6), ...r.map((x) => x.toFixed(2).padStart(6)));
  }
}
console.log(bad ? `${bad} échec(s)` : 'tout est bon'); process.exit(bad ? 1 : 0);
