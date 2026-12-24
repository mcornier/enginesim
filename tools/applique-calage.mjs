// Reporte dans un preset les nombres trouvés par `enginesim calibrate`, sans toucher au reste du fichier.
// usage : node tools/applique-calage.mjs <calage.json> [--sauf intake,exhaust]
import fs from 'node:fs';
const [src, opt, list] = process.argv.slice(2);
const sauf = opt === '--sauf' ? list.split(',') : [];
const c = JSON.parse(fs.readFileSync(src, 'utf8'));
const path = new URL(`../presets/${c.id}.json`, import.meta.url);
const raw = fs.readFileSync(path, 'utf8');
const a = JSON.parse(raw);
let n = 0;
const walk = (x, y) => {
  for (const k in x) {
    if (y?.[k] === undefined || y[k] === null) continue;
    if (x[k] && typeof x[k] === 'object') walk(x[k], y[k]);
    else if (typeof x[k] === 'number' && Math.abs(x[k] - y[k]) > 1e-9) { x[k] = +y[k].toFixed(3); n++; }
  }
};
for (const k of ['valvetrain', 'intake', 'exhaust']) if (!sauf.includes(k)) walk(a[k], c[k]);
a.operating.friction_scale = +c.operating.friction_scale.toFixed(3);
if (a.fueling.carburetor) a.fueling.carburetor.main_jet_mm = +c.fueling.carburetor.main_jet_mm.toFixed(3);
let t = JSON.stringify(a, null, 1) + '\n';
const m = raw.match(/^ "identity": \{.*\},?\r?$/m); // bloc écrit sur une ligne : conservé tel quel
if (m) t = t.replace(/^ "identity": \{[\s\S]*?^ \},?$/m, () => m[0].replace('\r', ''));
if (JSON.stringify(JSON.parse(t)) !== JSON.stringify(a)) throw new Error('réécriture infidèle');
fs.writeFileSync(path, t);
console.log(`${c.id} : ${n} valeurs`);
