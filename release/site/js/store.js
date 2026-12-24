'use strict';
// État de l'application : configuration courante, annuler/refaire, brouillon local.
const Store = {
  cfg: null, base: null, presets: [], presetId: null, undoStack: [], redoStack: [], lastKey: null, lastTime: 0, version: 0,
  subs: new Set(), KEY: 'enginesim.brouillon.v1',
  on(f) { this.subs.add(f); return () => this.subs.delete(f); },
  emit(ev) { this.subs.forEach((f) => f(ev)); },

  /** Modifie la config. key : regroupe les gestes continus d'un même réglage ; structural : reconstruire l'onglet. */
  change(fn, { key = null, structural = false } = {}) {
    const t = Date.now(), merge = key && key === this.lastKey && t - this.lastTime < 900;
    if (!merge) { this.undoStack.push(JSON.stringify(this.cfg)); if (this.undoStack.length > 120) this.undoStack.shift(); }
    this.redoStack.length = 0; this.lastKey = key; this.lastTime = t;
    fn(this.cfg); this._after({ structural });
  },
  _after(ev) { this.version++; this.save(); this.emit({ type: 'config', ...ev }); },
  replace(cfg, { reset = false, presetId = this.presetId } = {}) {
    if (this.cfg) this.undoStack.push(JSON.stringify(this.cfg));
    this.redoStack.length = 0; this.lastKey = null; this.cfg = clone(cfg); this.presetId = presetId; this.base = this.stamp(presetId);
    this._after({ structural: true, replaced: true, reset });
  },
  _swap(from, to) {
    if (!from.length) return;
    to.push(JSON.stringify(this.cfg)); this.cfg = JSON.parse(from.pop()); this.lastKey = null;
    this._after({ structural: true, replaced: true });
  },
  undo() { this._swap(this.undoStack, this.redoStack); },
  redo() { this._swap(this.redoStack, this.undoStack); },
  /** Moteur d'origine : prédéfini ou enregistré par l'utilisateur. */
  preset(id) { return this.presets.find((p) => p.id === id) || Garage.get(id); },
  loadPreset(id) { const p = this.preset(id); if (!p) return; const c = clone(p); delete c.group; this.replace(c, { reset: true, presetId: id }); },
  modified() {
    const p = this.preset(this.presetId); if (!p) return true;
    return !Store.same(p, this.cfg);
  },
  /** Valeurs que le cœur prend quand un champ manque (config.rs, #[serde(default)]). */
  DEFAULTS: { cycle: 'four_stroke', two_stroke: null, turbo: null, diesel: null, ignition_kind: 'spark', power_valve: [], oil_ratio: 0, turbine_area_max_mm2: 0, wastegate_d_mm: 0, intercooler_efficiency: 0, intercooler_volume_l: 0, intercooler_drop_pa: 0, pilot_mg: 0, pilot_advance_deg: 0, egr_map: null, swirl: 0, snorkel: null, axis_offset_mm: 0, dead: false, ref_lift_mm: 1, flow_quality: 1, phaser: [], lift_curve: [], throttle_count: 1, plenum_l: 0, airbox_l: 0, ignition_auto: false, spark_plugs: 1, rail_bar: 0, air_jet_mm: 0, constant_velocity: false, absorption: 0, ambient_pa: 101325, ambient_k: 298, extra_inertia: 0, friction_scale: 1 },
  /** Égalité de deux configurations aux valeurs par défaut près ; textes de référence ignorés. */
  same(a, b, key) {
    a = a ?? Store.DEFAULTS[key] ?? null; b = b ?? Store.DEFAULTS[key] ?? null; if (a === b) return true; if (a === null || b === null) return false;
    if (typeof a === 'number' && typeof b === 'number') return Math.abs(a - b) <= 1e-9 * Math.max(1, Math.abs(a));
    if (typeof a !== 'object' || typeof b !== 'object' || Array.isArray(a) !== Array.isArray(b)) return false;
    if (Array.isArray(a)) return a.length === b.length && a.every((x, i) => Store.same(x, b[i]));
    return [...new Set([...Object.keys(a), ...Object.keys(b)])].every((k) => ['group', 'reference', 'identity'].includes(k) || Store.same(a[k], b[k], k));
  },
  /** Forme canonique de ce qui compte pour le calcul : sans les textes ni les valeurs par défaut, clés triées. */
  canon(cfg, skip = []) {
    const drop = new Set(['group', 'reference', 'identity', 'name', 'label', ...skip]), D = Store.DEFAULTS;
    const f = (v, key) => { if (v === null || v === undefined || (key in D && Store.same(v, D[key], key))) return undefined; if (typeof v === 'number') return +v.toPrecision(10); if (Array.isArray(v)) return v.map((x) => f(x) ?? null); if (typeof v !== 'object') return v; const o = {}; Object.keys(v).sort().forEach((k) => { if (!drop.has(k)) { const x = f(v[k], k); if (x !== undefined) o[k] = x; } }); return o; };
    return JSON.stringify(f(cfg));
  },
  /** Empreinte du preset d'origine : dit si un brouillon part d'une version antérieure. */
  stamp(id) { const p = this.preset(id); if (!p) return null; let x = 5381; for (const ch of this.canon(p)) x = (x * 33 + ch.charCodeAt(0)) >>> 0; return x.toString(36); },
  /** Données constructeur : celles du preset actuel, plus à jour que celles d'un brouillon. */
  reference() { const p = this.preset(this.cfg.id); return (p && p.reference) || this.cfg.reference; },
  /** Numéro constructeur du cylindre i (l'ordre de la config est la position sur le vilebrequin). */
  cylNo(i) {
    const N = this._no && this._no.v === this.version && this._no.c === this.cfg ? this._no : (this._no = { v: this.version, c: this.cfg, list: this._numbers() });
    return N.list ? N.list[i] ?? i + 1 : i + 1;
  },
  _numbers() {
    const read = (c) => { const o = []; c.exhaust.pipes.forEach((p) => { const k = p.from && p.from.cylinder, m = /cyl\.?\s*(\d+)/i.exec(p.label); if (isNum(k) && m) o[k] = +m[1]; }); return c.cylinders.length === o.length && [...o].sort((a, b) => a - b).every((x, i) => x === i + 1) ? o : null; };
    const p = this.preset(this.cfg.id); return read(this.cfg) || (p && p.cylinders.length === this.cfg.cylinders.length ? read(p) : null);
  },
  /** Vrai si la numérotation constructeur diffère de la position. */
  renumbered() { return this.cfg.cylinders.some((_, i) => this.cylNo(i) !== i + 1); },
  write() { if (!Store.cfg) return; try { localStorage.setItem(Store.KEY, JSON.stringify({ cfg: Store.cfg, presetId: Store.presetId, base: Store.base, edited: Store.modified() })); } catch (e) { /* stockage refusé : sans conséquence */ } },
  save: debounce(() => Store.write(), 400),
  restore() { try { const d = JSON.parse(localStorage.getItem(this.KEY)); return d && d.cfg && d.cfg.cylinders ? d : null; } catch (e) { return null; } },
  /** Vérifie la forme minimale d'une config collée. */
  validate(c) {
    if (!c || typeof c !== 'object') return 'ce n\'est pas un objet JSON';
    for (const k of ['bore_mm', 'stroke_mm', 'rod_length_mm', 'compression_ratio']) if (!isNum(c[k]) || c[k] <= 0) return `champ « ${k} » absent ou invalide`;
    for (const k of ['banks', 'cylinders']) if (!Array.isArray(c[k]) || !c[k].length) return `champ « ${k} » absent ou vide`;
    if (c.cycle === 'two_stroke' && !c.valvetrain) { const z = { count: 0, diameter_mm: 0, lift_mm: 0, open_deg: 0, close_deg: 0 }; c.valvetrain = { intake: { ...z }, exhaust: { ...z } }; }
    for (const k of ['valvetrain', 'intake', 'fueling', 'exhaust', 'materials', 'operating']) if (!c[k]) return `section « ${k} » absente`;
    if (c.cylinders.some((x) => !c.banks[x.bank])) return 'un cylindre désigne un banc inexistant';
    if (c.cylinders.length > 24) return 'plus de 24 cylindres';
    if (c.cycle === 'two_stroke' && !c.two_stroke) return 'section « two_stroke » absente pour un 2 temps';
    if (c.ignition_kind === 'compression' && !c.fueling.diesel) return 'section « fueling.diesel » absente pour un diesel';
    return null;
  },
  displacement() { const c = this.cfg; return Math.PI / 4 * c.bore_mm ** 2 * c.stroke_mm * c.cylinders.length / 1000; },
};
/** Moteurs enregistrés par l'utilisateur, dans ce navigateur seulement. */
const Garage = {
  KEY: 'enginesim.moteurs.v1', list: null,
  all() { if (!this.list) { try { this.list = JSON.parse(localStorage.getItem(this.KEY)) || []; } catch (e) { this.list = []; } if (!Array.isArray(this.list)) this.list = []; this.list = this.list.filter((x) => x && x.cfg && !Store.validate(x.cfg)); } return this.list; },
  /** Le stockage peut être refusé (navigation privée, page isolée) : les moteurs ne vivent alors que le temps de la page. */
  get ok() { try { localStorage.setItem(this.KEY + '.essai', '1'); localStorage.removeItem(this.KEY + '.essai'); return true; } catch (e) { return false; } },
  get(id) { const x = this.all().find((g) => g.id === id); return x && x.cfg; },
  named(name) { return this.all().find((g) => g.cfg.name === name); },
  write(list) { this.list = list; try { localStorage.setItem(this.KEY, JSON.stringify(list)); return true; } catch (e) { return false; } },
  /** Enregistre la configuration courante ; un même nom remplace. Faux si elle n'est gardée que le temps de la page. */
  save(name) {
    const old = this.named(name), id = old ? old.id : 'u-' + Date.now().toString(36), cfg = clone(Store.cfg); cfg.name = name; delete cfg.group;
    const kept = this.write([{ id, cfg }, ...this.all().filter((g) => g.id !== id)]);
    Store.presetId = id; Store.base = Store.stamp(id); Store.cfg.name = name; Store._after({ structural: false }); return kept;
  },
  toFile() { return JSON.stringify({ format: 'enginesim.moteurs', version: 1, moteurs: this.all().map((g) => g.cfg) }, null, 1); },
  /** Lit un fichier exporté, ou une configuration seule. Renvoie les identifiants ajoutés. */
  fromFile(text, check) {
    const d = JSON.parse(text), src = Array.isArray(d) ? d : d && Array.isArray(d.moteurs) ? d.moteurs : [d], ids = []; let bad = '', list = this.all();
    src.forEach((c, i) => { const why = Store.validate(c) || check(c); if (why) { bad = why; return; } delete c.group; c.name = String(c.name || 'Moteur importé').slice(0, 80); const old = list.find((g) => g.cfg.name === c.name), id = old ? old.id : 'u-' + Date.now().toString(36) + '-' + i; list = [{ id, cfg: c }, ...list.filter((g) => g.id !== id)]; ids.push(id); });
    if (!ids.length) throw new Error(bad || 'aucun moteur dans ce fichier'); this.write(list); return { ids, refused: src.length - ids.length };
  },
  remove(id) { this.write(this.all().filter((g) => g.id !== id)); if (Store.presetId === id) { Store.presetId = null; Store._after({ structural: false }); } },
};
// Une modification faite juste avant de quitter la page ne doit pas attendre le délai d'écriture.
addEventListener('pagehide', () => Store.write());
