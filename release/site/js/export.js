'use strict';
// Exports : JSON, CSV, WAV du son simulé, GIF d'un cycle. Capacité « downloads » si la page est publiée.
const Export = (() => {
  let api = null, local = false;
  async function init() { try { if (window.claude && window.claude.use) api = await window.claude.use('downloads'); else local = true; } catch (e) { api = null; } return api || local; }
  async function save(filename, data, type) {
    if (api) { try { await api.save({ filename, data: typeof data === 'string' ? data : new Blob([data], { type }) }); } catch (e) { if (e && e.code === 'declined') return; toast(e && e.code === 'host_unavailable' ? 'Cette application ne permet pas d\'enregistrer : ouvrez la page dans un navigateur.' : 'Enregistrement non effectué' + (e && e.code ? ` (${e.code}).` : '.'), 'bad'); } return; }
    if (local) { const u = URL.createObjectURL(new Blob([data], { type })), a = h('a', { href: u, download: filename }); document.body.append(a); a.click(); a.remove(); setTimeout(() => URL.revokeObjectURL(u), 10000); }
  }
  const base = () => (Store.cfg.name || 'moteur').normalize('NFD').replace(/[\u0300-\u036f]/g, '').replace(/[^\w.-]+/g, '-').replace(/^-|-$/g, '').toLowerCase();

  function wav(L, R, sr) {
    const n = L.reduce((s, b) => s + b.length, 0), v = new DataView(new ArrayBuffer(44 + n * 4)), str = (o, s) => [...s].forEach((c, i) => v.setUint8(o + i, c.charCodeAt(0))); let peak = 1e-6; [L, R].forEach((c) => c.forEach((b) => b.forEach((x) => { peak = Math.max(peak, Math.abs(x)); }))); const g = 0.89 / peak;
    str(0, 'RIFF'); v.setUint32(4, 36 + n * 4, true); str(8, 'WAVEfmt '); v.setUint32(16, 16, true); v.setUint16(20, 1, true); v.setUint16(22, 2, true); v.setUint32(24, sr, true); v.setUint32(28, sr * 4, true); v.setUint16(32, 4, true); v.setUint16(34, 16, true); str(36, 'data'); v.setUint32(40, n * 4, true);
    let o = 44; L.forEach((b, k) => { for (let i = 0; i < b.length; i++) { v.setInt16(o, b[i] * g * 32767, true); v.setInt16(o + 2, R[k][i] * g * 32767, true); o += 4; } }); return v.buffer;
  }
  /** Archive zip sans compression : claude.ai n'autorise pas l'extension .wav, mais autorise .zip. */
  function zip(name, buf) {
    const d = new Uint8Array(buf), nm = new TextEncoder().encode(name); let c, crc = -1; const T = Array.from({ length: 256 }, (_, n) => { c = n; for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1; return c >>> 0; }); for (const b of d) crc = T[(crc ^ b) & 255] ^ (crc >>> 8); crc = (crc ^ -1) >>> 0;
    const out = new Uint8Array(98 + 2 * nm.length + d.length), v = new DataView(out.buffer), head = (o, sig) => { const k = sig === 0x04034b50 ? 0 : 2; v.setUint32(o, sig, true); v.setUint16(o + 4, 20, true); if (k) v.setUint16(o + 6, 20, true); v.setUint16(o + 12 + k, 0x21, true); v.setUint32(o + 14 + k, crc, true); v.setUint32(o + 18 + k, d.length, true); v.setUint32(o + 22 + k, d.length, true); v.setUint16(o + 26 + k, nm.length, true); };
    head(0, 0x04034b50); out.set(nm, 30); out.set(d, 30 + nm.length); const cd = 30 + nm.length + d.length; head(cd, 0x02014b50); out.set(nm, cd + 46); const e = cd + 46 + nm.length;
    v.setUint32(e, 0x06054b50, true); v.setUint16(e + 8, 1, true); v.setUint16(e + 10, 1, true); v.setUint32(e + 12, 46 + nm.length, true); v.setUint32(e + 16, cd, true); return out;
  }
  let recording = null;
  function sound(seconds) { return new Promise((res) => { recording = res; Live.post({ type: 'record', seconds }); }).then((m) => { const w = wav(m.L, m.R, m.sr); return api ? save(base() + '-son.zip', zip(base() + '.wav', w), 'application/zip') : save(base() + '.wav', w, 'audio/wav'); }); }
  Live.on((t, m) => { if (t === 'recording' && recording) { recording(m); recording = null; } });

  /** Encodeur GIF89a : palette fixe 6 x 7 x 5 + gris, LZW, index 255 transparent. */
  async function gif(frames, w, hh, delayMs, transparent, progress = () => {}) {
    const out = [], u16 = (v) => out.push(v & 255, v >> 8), str = (s) => [...s].forEach((c) => out.push(c.charCodeAt(0))); str('GIF89a'); u16(w); u16(hh); out.push(0xf7, 0, 0); const pal = [];
    for (let r = 0; r < 6; r++) for (let g = 0; g < 7; g++) for (let b = 0; b < 5; b++) pal.push([r * 51, Math.round(g * 42.5), Math.round(b * 63.75)]); for (let i = 0; i < 45; i++) pal.push([1, 1, 1].map(() => Math.round(4 + i * 5.6))); pal.push([0, 0, 0]); pal.forEach((c) => out.push(...c));
    out.push(0x21, 0xff, 11); str('NETSCAPE2.0'); out.push(3, 1, 0, 0, 0);
    const idx = (r, g, b) => { if (Math.max(r, g, b) - Math.min(r, g, b) < 14) return 210 + clamp(Math.round(((r + g + b) / 3 - 4) / 5.6), 0, 44); return Math.round(r / 51) * 35 + Math.round(g / 42.5) * 5 + Math.round(b / 63.75); };
    let done = 0;
    for (const px of frames) {
      progress(done++ / frames.length); await new Promise((r) => setTimeout(r));      // une image à la fois : la page reste fluide
      out.push(0x21, 0xf9, 4, transparent ? 9 : 4); u16(Math.round(delayMs / 10)); out.push(255, 0, 0x2c); u16(0); u16(0); u16(w); u16(hh); out.push(0, 8);
      let bits = 0, nb = 0, size = 9, next = 258, dict = new Map(), block = []; const byte = (v) => { block.push(v); if (block.length === 255) { out.push(255); for (const x of block) out.push(x); block = []; } }, emit = (c) => { bits |= c << nb; nb += size; while (nb >= 8) { byte(bits & 255); bits >>= 8; nb -= 8; } };
      emit(256); let cur = -1; for (let i = 0; i < w * hh; i++) { const o = i * 4, k = transparent && px[o + 3] < 128 ? 255 : idx(px[o], px[o + 1], px[o + 2]); if (cur < 0) { cur = k; continue; } const key = cur * 256 + k, d = dict.get(key); if (d !== undefined) { cur = d; continue; } emit(cur); if (next < 4096) { dict.set(key, next++); if (next > (1 << size) && size < 12) size++; } else { emit(256); dict = new Map(); next = 258; size = 9; } cur = k; }
      emit(cur); emit(257); if (nb > 0) byte(bits & 255); if (block.length) { out.push(block.length); for (const x of block) out.push(x); } out.push(0);
    }
    out.push(0x3b); return new Uint8Array(out);
  }
  async function animation(transparent, progress) {
    if (!View3D.ok) { toast('La vue 3D est indisponible : pas d\'animation à exporter.', 'bad'); return; }
    const N = 60, w = 480, hh = 480, c = h('canvas', { width: w, height: hh }), g = c.getContext('2d', { willReadFrequently: true }), frames = [], bg = transparent ? null : Theme.c.stage, keep = Live.angle, was = Live.paused; Live.paused = true; Export.busy = true;
    try {
      for (let i = 0; i < N; i++) { const a = i * 720 / N; let data = null; if (Live.film) { Live.scrubTo(a); const f = Live.frame(0); if (f) data = (k) => Live.cyl(k, f.data); } View3D.pose(a, data, Live.scalar('rpm') || 0); View3D.snapshot(g, w, hh, bg); frames.push(g.getImageData(0, 0, w, hh).data); progress(i / N * 0.6); if (i % 6 === 0) await new Promise((r) => setTimeout(r)); }
      progress(0.65); await new Promise((r) => setTimeout(r, 20)); const bytes = await gif(frames, w, hh, 50, transparent, (f) => progress(0.65 + 0.35 * f)); progress(1); await save(base() + '.gif', bytes, 'image/gif');
    } finally { Live.paused = was; Live.scrubTo(keep); Export.busy = false; }
  }
  return { init, save, sound, animation, gif, wav, zip, base, busy: false };
})();
