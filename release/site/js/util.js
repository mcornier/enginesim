'use strict';
// Petits outils communs, sans dépendance.
const $ = (id) => document.getElementById(id);
const clamp = (x, a, b) => Math.min(b, Math.max(a, x));
const lerp = (a, b, t) => a + (b - a) * t;
const mod = (x, m) => ((x % m) + m) % m;
const DEG = Math.PI / 180;
const clone = (o) => JSON.parse(JSON.stringify(o));
const isNum = (x) => typeof x === 'number' && isFinite(x);

/** h('div.classe', {attr, onclick, style}, ...enfants) — le texte passe toujours par des nœuds texte. */
function h(tag, props, ...kids) {
  const [name, ...cls] = tag.split('.');
  const e = document.createElement(name || 'div');
  if (cls.length) e.className = cls.join(' ');
  if (props) for (const [k, v] of Object.entries(props)) {
    if (v == null || v === false) continue;
    if (k.startsWith('on')) e.addEventListener(k.slice(2), v);
    else if (k === 'style') e.style.cssText = v;
    else if (k in e && k !== 'list' && typeof v !== 'string') e[k] = v;
    else e.setAttribute(k, v === true ? '' : v);
  }
  for (const c of kids.flat()) if (c != null && c !== false) e.append(c.nodeType ? c : document.createTextNode(String(c)));
  return e;
}
function svg(tag, props, ...kids) {
  const e = document.createElementNS('http://www.w3.org/2000/svg', tag);
  if (props) for (const [k, v] of Object.entries(props)) if (v != null) (k.startsWith('on') ? e.addEventListener(k.slice(2), v) : k === 'style' ? e.style.cssText = v : e.setAttribute(k, v));
  for (const c of kids.flat()) if (c != null) e.append(c.nodeType ? c : document.createTextNode(String(c)));
  return e;
}
const nf = [0, 1, 2, 3].map((d) => new Intl.NumberFormat('fr-FR', { minimumFractionDigits: d, maximumFractionDigits: d }));
const fmt = (x, d = 0) => (isNum(x) ? nf[d].format(Math.abs(x) < 0.5 * 10 ** -d ? 0 : x) : '–');

/** Regroupe les appels rapprochés. */
function debounce(fn, ms) { let t; const f = (...a) => { clearTimeout(t); t = setTimeout(() => fn(...a), ms); }; f.cancel = () => clearTimeout(t); return f; }

/** FFT réelle (puissance de 2), renvoie les modules normalisés en amplitude. */
function spectrum(signal, windowed = true) {
  const n = signal.length, re = new Float64Array(n), im = new Float64Array(n);
  let gain = 0;
  for (let i = 0; i < n; i++) { const w = windowed ? 0.5 - 0.5 * Math.cos(2 * Math.PI * i / n) : 1; re[i] = signal[i] * w; gain += w; }
  for (let i = 1, j = 0; i < n; i++) {
    let bit = n >> 1; for (; j & bit; bit >>= 1) j ^= bit; j ^= bit;
    if (i < j) { const t = re[i]; re[i] = re[j]; re[j] = t; }
  }
  for (let len = 2; len <= n; len <<= 1) {
    const a = -2 * Math.PI / len, half = len >> 1;
    for (let k = 0; k < half; k++) {
      const c = Math.cos(a * k), s = Math.sin(a * k);
      for (let i = k; i < n; i += len) {
        const j = i + half, xr = re[j] * c - im[j] * s, xi = re[j] * s + im[j] * c;
        re[j] = re[i] - xr; im[j] = im[i] - xi; re[i] += xr; im[i] += xi;
      }
    }
  }
  const out = new Float32Array(n / 2);
  for (let i = 0; i < out.length; i++) out[i] = 2 * Math.hypot(re[i], im[i]) / gain;
  return out;
}
/** Dimensionne un canvas à sa taille CSS ; renvoie [ctx, largeur, hauteur] en px CSS. */
function fitCanvas(c) {
  const r = Math.min(2, window.devicePixelRatio || 1), w = c.clientWidth, H = c.clientHeight;
  if (c.width !== Math.round(w * r) || c.height !== Math.round(H * r)) { c.width = Math.round(w * r); c.height = Math.round(H * r); }
  const g = c.getContext('2d'); g.setTransform(r, 0, 0, r, 0, 0);
  return [g, w, H];
}
/** Couleurs résolues du thème, rafraîchies au changement de thème. */
const Theme = {
  c: {}, listeners: new Set(),
  names: ['bg', 'card', 'sunk', 'ink', 'muted', 'line', 'grid', 'accent', 's1', 's2', 's3', 's4', 's5', 's6', 'stage', 'mid', 'cold', 'hot', 'warn'],
  read() {
    const probe = h('span', { style: 'display:none' }); document.body.append(probe);
    for (const n of this.names) { probe.style.color = `var(--${n})`; this.c[n] = getComputedStyle(probe).color; }
    probe.remove();
    this.dark = this.rgb('bg')[0] < 128;
    this.listeners.forEach((f) => f());
  },
  rgb(n) { return parseRgb(this.c[n]); },
  init() {
    this.read();
    new MutationObserver(() => this.read()).observe(document.documentElement, { attributes: true, attributeFilter: ['data-theme', 'class'] });
    matchMedia('(prefers-color-scheme: dark)').addEventListener('change', () => this.read());
  },
};
function parseRgb(s) {
  const m = s.match(/[\d.]+/g).map(Number);
  return s.startsWith('color(') ? m.slice(0, 3).map((x) => x * 255) : m.slice(0, 3);
}
const mix = (a, b, t) => [0, 1, 2].map((i) => Math.round(a[i] + (b[i] - a[i]) * t));
const css = (c, a = 1) => `rgba(${c[0]},${c[1]},${c[2]},${a})`;
/** Pression relative (bar) -> couleur divergente froid / neutre / chaud. */
function pressureColor(dp, span) {
  const t = clamp(dp / span, -1, 1), k = Math.pow(Math.abs(t), 0.7);
  return mix(Theme.rgb('mid'), Theme.rgb(t < 0 ? 'cold' : 'hot'), k);
}
async function copyText(t) {
  try { await navigator.clipboard.writeText(t); return true; } catch (e) {
    const a = h('textarea', { style: 'position:fixed;opacity:0' }); a.value = t; document.body.append(a); a.select();
    let ok = false; try { ok = document.execCommand('copy'); } catch (_) { /* refusé */ } a.remove(); return ok;
  }
}
function toast(msg, kind = '') {
  const e = h('div.toast' + (kind ? '.' + kind : ''), { role: 'status' }, msg); $('toasts').append(e);
  setTimeout(() => e.remove(), kind === 'bad' ? 7000 : 3200);
}
/** Interpolation linéaire dans une table triée [[x, y], ...]. */
function table1(t, x) {
  if (!t || !t.length) return null;
  if (x <= t[0][0]) return t[0][1];
  for (let i = 1; i < t.length; i++) if (x <= t[i][0]) return lerp(t[i - 1][1], t[i][1], (x - t[i - 1][0]) / (t[i][0] - t[i - 1][0]));
  return t[t.length - 1][1];
}
