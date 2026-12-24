'use strict';
// Assemblage : chargement du cœur, en-tête, onglets, boucle d'affichage.
const App = {
  core: null, desc: null, materials: [], confTab: 'architecture', resTab: 'courbes', pane: 'conf', physKey: '',

  async source() {
    if (typeof createMockExports === 'function') return { mock: true };
    return { module: await Loader.module() };
  },
  async start(saved = {}) {
    Theme.init();
    try {
      const src = await this.source(); this.core = await EngineCore.create(src); Dyno.source = src; this.src = src;
      const p = this.core.presets(); if (p.error) throw new Error(p.error); Store.presets = p; this.caps = { two: p.some((x) => x.cycle === 'two_stroke'), diesel: p.some((x) => x.ignition_kind === 'compression'), turbo: p.some((x) => x.turbo) }; this.materials = this.core.materials();
    } catch (e) { $('app').replaceChildren(h('p.note.bad', { style: 'margin:24px' }, 'Le cœur de calcul n\'a pas pu démarrer dans ce navigateur : ' + (e.message || e))); return; }
    this.header(); View3D.init($('view'), $('overlay')); this.schema = new ExhaustView.Schema($('schema'), { onPick: (id) => { this.show('conf'); this.tab(/^in\d+$/.test(id) ? 'admission' : 'echappement'); } });
    const draft = saved.cfg ? saved : Store.restore();
    if (draft && !Store.validate(draft.cfg)) { Store.cfg = draft.cfg; Store.presetId = draft.presetId; const now = Store.stamp(draft.presetId); Store.base = draft.base ?? null;
      if (now && Store.base !== now && Store.modified()) { if (draft.edited === false) Store.cfg = clone(Store.preset(draft.presetId)), delete Store.cfg.group, Store.base = now; else this.outdated = true; } else { Store.base = now; if (!saved.cfg && Store.modified()) toast('Votre dernier réglage a été repris.'); } }
    else { const q = Store.preset('v2-75') || Store.presets[0]; Store.cfg = clone(q); delete Store.cfg.group; Store.presetId = q.id; Store.base = Store.stamp(q.id); }
    this.confTab = ConfigTabs.tabs().some((t) => t[0] === saved.confTab) ? saved.confTab : this.confTab; this.resTab = Results.TABS.some((t) => t[0] === saved.resTab) ? saved.resTab : this.resTab;
    if (saved.memory) Dyno.memory = saved.memory; if (saved.points) { saved.points.forEach((q) => Dyno.points.set(q.rpm, q)); Dyno.total = saved.points.length; Dyno.key = Dyno.stamp(); }
    if (saved.drive) Drive.mix = saved.drive.mix || Drive.mix; if (isNum(saved.slowmo)) Live.slowmo = saved.slowmo;
    Drive.mount($('drive')); this.notice(); this.guide(); this.transport(); this.tabs(); this.show(saved.pane || 'conf');
    Store.on((ev) => this.changed(ev)); Live.on((t, d) => this.liveEvent(t, d)); Live.start(this.src);
    this.describe(); this.refreshHead(); this.rebuild(); Results.render(this.resTab, $('res').querySelector('.host'));
    Live.config(Store.cfg, true); Drive.send(); this.engineId = Store.cfg.id; this.physKey = this.phys();
    if (matchMedia('(prefers-reduced-motion: reduce)').matches) this.pause(true);
    Export.init().then((ok) => { this.canSave = ok; this.fileMenu(); });
    let last = performance.now(), sig = 0;
    const loop = (now) => { requestAnimationFrame(loop); try { this.frame(now, Math.min(0.1, (now - last) / 1000)); } catch (e) { if (sig++ < 3) console.error(e); } last = now; }; requestAnimationFrame(loop);
    const hot = window.claude && window.claude.hot; if (hot && hot.snapshot) hot.snapshot(() => ({ cfg: Store.cfg, presetId: Store.presetId, base: Store.base, edited: Store.modified(), confTab: this.confTab, resTab: this.resTab, pane: this.pane, memory: Dyno.memory, points: Dyno.stale ? null : Dyno.sorted(), slowmo: Live.slowmo, drive: { mix: Drive.mix } }));
  },

  /** Brouillon parti d'une version antérieure du moteur prédéfini : on ne l'écrase pas, on propose. */
  notice() {
    const n = $('notice'); n.hidden = !this.outdated; if (n.hidden) return; const done = () => { this.outdated = false; Store.base = Store.stamp(Store.presetId); Store.write(); this.notice(); };
    n.replaceChildren(h('span', null, 'Ce moteur prédéfini a été mis à jour depuis votre dernier réglage.'), Ctl.btn('Recharger le moteur à jour', () => { Store.loadPreset(Store.presetId); done(); }, { cls: 'main' }), Ctl.btn('Garder mon réglage', done));
  },
  /** Première visite : les premiers gestes, qui se cochent en les faisant. */
  guide() {
    const g = $('guide'), KEY = 'enginesim.guide.v1'; let seen = null; try { seen = localStorage.getItem(KEY); } catch (e) { /* sans stockage, on montre le guide */ } if (seen || this.outdated) return; const close = () => { g.hidden = true; clearInterval(timer); try { localStorage.setItem(KEY, '1'); } catch (e) { /* idem */ } };
    const steps = [['Activer le son', () => { if (!Live.soundOn) $('sound').click(); }, () => Live.soundOn], ['Démarrer le moteur', () => Drive.crank(), () => Drive.status === 'run'], ['Donner un coup de gaz', () => Drive.blip(), () => Drive.revved || (Drive.status === 'run' && Drive.throttle > 0)], ['Passer au banc', () => { this.show('res'); this.resTab = 'courbes'; this.tabs(); Results.render('courbes', $('res').querySelector('.host')); Dyno.start(); if (innerWidth < 1100) $('switch').scrollIntoView({ block: 'start' }); }, () => Dyno.points.size > 0]].map(([t, f, ok]) => ({ ok, done: false, b: Ctl.btn(t, f) }));
    g.hidden = false; g.replaceChildren(h('b', null, 'Pour commencer :'), ...steps.map((s) => s.b), h('span.grow'), Ctl.btn('Fermer', close, { cls: 'link' })); const upd = () => { steps.forEach((s) => { s.done = s.done || s.ok(); s.b.classList.toggle('done', s.done); }); const i = steps.findIndex((s) => !s.done); steps.forEach((s, k) => s.b.classList.toggle('main', k === i)); if (i < 0) close(); }, timer = setInterval(upd, 300); upd();
  },

  // --- En-tête ------------------------------------------------------------------------------------
  header() {
    $('engine').onclick = () => Picker.open(); $('revert').onclick = () => Store.loadPreset(Store.presetId);
    $('undo').onclick = () => Store.undo(); $('redo').onclick = () => Store.redo();
    $('filebtn').onclick = () => { const f = $('file'); f.hidden = !f.hidden; $('filebtn').setAttribute('aria-expanded', !f.hidden); if (!f.hidden) this.fileMenu(); };
    $('sound').onclick = async () => { try { await Live.sound(!Live.soundOn); } catch (e) { toast('Son indisponible : ' + (e.message || e), 'bad'); } $('sound').textContent = Live.soundOn ? 'Couper le son' : 'Activer le son'; $('sound').setAttribute('aria-pressed', Live.soundOn); };
    const vol = $('vol'), v = () => { Live.volume = +vol.value; vol.style.setProperty('--f', vol.value); Live.applyVolume(); }; vol.oninput = v; v();
    addEventListener('keydown', (e) => {
      const typing = /^(INPUT|TEXTAREA|SELECT)$/.test(e.target.tagName) && e.target.type !== 'range' && e.target.type !== 'checkbox';
      if ((e.ctrlKey || e.metaKey) && !typing && /^[zy]$/i.test(e.key)) { e.preventDefault(); if (e.key.toLowerCase() === 'y' || e.shiftKey) Store.redo(); else Store.undo(); }
      else if (!typing && !e.repeat && !e.ctrlKey && !e.metaKey && !e.altKey && e.key.toLowerCase() === 'm' && !Picker.isOpen) { e.preventDefault(); Picker.open(); }
      else if (e.key === ' ' && (e.target === document.body || e.target.tagName === 'CANVAS')) { e.preventDefault(); this.pause(!Live.paused); }
    });
  },
  fileMenu() {
    const f = $('file'); if (f.hidden) return; const ta = h('textarea', { id: 'json', spellcheck: false, 'aria-label': 'Configuration JSON', placeholder: 'Collez ici une configuration JSON, puis « Charger ».' }), prog = h('span.muted', { role: 'status' });
    const busy = async (btn, fn) => { btn.disabled = true; try { await fn(); } catch (e) { toast(String(e.message || e), 'bad'); } btn.disabled = false; prog.textContent = ''; }, b = (t, fn, o) => { const x = Ctl.btn(t, () => busy(x, fn), o); return x; };
    f.replaceChildren(h('label', { for: 'json' }, 'Configuration du moteur, au format JSON'), ta, h('div.row', null,
      Ctl.btn('Copier la configuration', async () => { const t = JSON.stringify(Store.cfg, null, 1); ta.value = t; toast(await copyText(t) ? 'Configuration copiée.' : 'Copie refusée par le navigateur : le texte est dans le champ.'); }),
      Ctl.btn('Charger le texte collé', () => { let c; try { c = JSON.parse(ta.value); } catch (e) { toast('JSON illisible : ' + e.message, 'bad'); return; } const bad = Store.validate(c); if (bad) { toast('Configuration refusée : ' + bad + '.', 'bad'); return; } delete c.group; const d = this.core.describe(c); if (d.error) { toast('Configuration refusée : ' + d.error, 'bad'); return; } Store.replace(c, { reset: true, presetId: null }); toast('Configuration chargée.'); }),
      Ctl.btn('Copier les courbes (CSV)', async () => { if (!Dyno.points.size) { toast('Passez d\'abord au banc.'); return; } toast(await copyText(Results.csv()) ? 'Courbes copiées.' : 'Copie refusée par le navigateur.'); })),
    this.canSave ? h('div.row', null, h('span', null, 'Enregistrer :'), b('Configuration (JSON)', () => Export.save(Export.base() + '.json', JSON.stringify(Store.cfg, null, 1), 'application/json')),
      b('Courbes (CSV)', async () => { if (!Dyno.points.size) toast('Passez d\'abord au banc.'); else await Export.save(Export.base() + '-banc.csv', Results.csv(), 'text/csv'); }), b('Son, 8 s (WAV)', async () => { prog.textContent = 'Enregistrement du son simulé…'; await Export.sound(8); }),
      b('Cycle animé (GIF)', () => Export.animation(false, (p) => { prog.textContent = `Image ${fmt(p * 100)} %`; })), b('GIF transparent', () => Export.animation(true, (p) => { prog.textContent = `Image ${fmt(p * 100)} %`; })), prog) : '');
  },
  refreshHead() {
    const known = Store.preset(Store.presetId), mod_ = known && Store.modified(); $('engname').textContent = (known || Store.cfg).name || 'Moteur personnalisé';
    $('revert').hidden = !mod_; $('undo').disabled = !Store.undoStack.length; $('redo').disabled = !Store.redoStack.length; $('name').textContent = Store.cfg.name + (mod_ ? ' (modifié)' : '');
    const c = Store.cfg; $('sub').textContent = `${fmt(Store.displacement())} cm³, ${fmt(c.bore_mm, 1)} × ${fmt(c.stroke_mm, 1)} mm, ${fmt(c.compression_ratio, 1)} : 1`;
    $('schema').style.setProperty('--sh', clamp(100 + c.cylinders.length * 9, 128, 240) + 'px');
  },

  // --- Réaction aux changements ---------------------------------------------------------------------
  /** Empreinte de ce qui compte pour la physique (hors noms et bougies, transmises à part). */
  phys() { return Store.canon(Store.cfg, ['dead']); },
  changed(ev) {
    this.refreshHead(); this.describe(); if (ev.structural) { if (ConfigTabs.tabs().join() !== this.tabKey) this.tabs(); this.rebuild(); } else Ctl.sync();
    Live.post({ type: 'dead', list: Store.cfg.cylinders.map((c) => !!c.dead) }); const k = this.phys();
    if (k !== this.physKey) { this.physKey = k; const other = ev.reset || Store.cfg.id !== this.engineId; this.engineId = Store.cfg.id; if (other) { Drive.reset(); this.pushLive.cancel(); Live.config(Store.cfg, true); } else this.pushLive(); } Dyno.invalidate();
    if (ev.replaced) Results.render(this.resTab, $('res').querySelector('.host'));
  },
  pushLive: debounce(() => Live.config(Store.cfg), 220),
  describe() {
    let d; try { d = this.core.describe(Store.cfg); } catch (e) { d = { error: String(e.message || e) }; } this.desc = d;
    ConfigTabs.setDesc(d.error ? null : d); if (!d.error) { View3D.build(Store.cfg, d); this.strip(); }
    const al = d.error ? [{ level: 'error', message: d.error }] : [...(d.alerts || [])], box = $('alerts'), rank = { error: 0, warn: 1, info: 2 }; if (Live.error) al.unshift({ level: 'error', message: 'Moteur en direct arrêté : ' + Live.error }); al.sort((a, b) => rank[a.level] - rank[b.level]);
    const name = { error: 'Erreur', warn: 'Attention', info: 'Note' }, p = (a) => h('p.' + a.level, null, `${name[a.level] || ''} : ${a.message}`), top = al.filter((a) => a.level !== 'info'), rest = al.filter((a) => a.level === 'info'), was = box.querySelector('details'), open = was && was.open;
    box.replaceChildren(...top.slice(0, 3).map(p), ...(top.length > 3 || rest.length ? [h('details', { open }, h('summary', null, ((n) => `${n} ${top.length ? 'autre' + (n > 1 ? 's' : '') + ' ' : ''}remarque${n > 1 ? 's' : ''}`)(Math.max(0, top.length - 3) + rest.length)), ...top.slice(3).map(p), ...rest.map(p))] : []));
  },
  strip() {
    const order = this.desc.firing.order.map((i) => i - 1); this.fire = order.map((i) => ({ i, el: h('button' + (Store.cfg.cylinders[i] && Store.cfg.cylinders[i].dead ? '.dead' : ''), { type: 'button', title: 'Repérer le cylindre ' + Store.cylNo(i) + (Store.renumbered() ? `, position ${i + 1} sur le vilebrequin` : ''), 'aria-pressed': String(View3D.track === i), onclick: () => { View3D.setTrack(View3D.track === i ? -1 : i); this.strip(); } }, Store.cylNo(i)) })); $('strip').replaceChildren(...this.fire.map((f) => f.el));
  },
  liveEvent(t, d) {
    if (t === 'error') { this.liveBad = true; toast('Moteur en direct : ' + d, 'bad'); this.describe(); } else if (t === 'layout') { if (this.liveBad) this.describe(); this.liveBad = false; }
    else if (t === 'state') { const txt = Live.still ? '' : `maille ${fmt(d.dx)} mm, calcul ${fmt(d.load * 100)} % du temps réel`; if (!this.loadT || performance.now() - this.loadT > 500) { this.loadT = performance.now(); $('load').textContent = txt; } }
  },

  // --- Panneaux ------------------------------------------------------------------------------------
  tabs() {
    const make = (host, list, get, go) => { host.replaceChildren(...list.map(([id, label]) => h('button', { type: 'button', role: 'tab', id: 'tab-' + id, 'aria-selected': String(get() === id), onclick: () => go(id) }, label))); host.onkeydown = (e) => { const d = { ArrowRight: 1, ArrowLeft: -1 }[e.key]; if (!d) return; const i = mod(list.findIndex((t) => t[0] === get()) + d, list.length); go(list[i][0]); $('tab-' + list[i][0]).focus(); }; };
    const T = ConfigTabs.tabs(); this.tabKey = T.join(); if (!T.some((t) => t[0] === this.confTab)) this.confTab = 'architecture'; make($('conf').querySelector('.tabs'), T, () => this.confTab, (id) => this.tab(id)); make($('res').querySelector('.tabs'), Results.TABS, () => this.resTab, (id) => { this.resTab = id; this.tabs(); Results.render(id, $('res').querySelector('.host')); });
    document.querySelectorAll('#switch button').forEach((b) => { b.onclick = () => this.show(b.dataset.pane); });
  },
  tab(id) { this.confTab = id; this.tabs(); this.rebuild(); $('conf').querySelector('.body').scrollTop = 0; },
  rebuild() { const p = $('conf').querySelector('.body'), y = p.scrollTop, wy = scrollY; ConfigTabs.render(this.confTab, p); p.scrollTop = y; if (Math.abs(scrollY - wy) > 2) scrollTo(0, wy); },
  show(id) { this.pane = id; $('app').dataset.pane = id; document.querySelectorAll('#switch button').forEach((b) => b.setAttribute('aria-pressed', b.dataset.pane === id)); if (id === 'res') Results.refresh(); },

  // --- Lecture ---------------------------------------------------------------------------------------
  transport() {
    const slow = $('slow'), scrub = $('scrub'), K = 40, set = () => { const x = Math.max(1, Math.round(10 ** (slow.value / K))); Live.setSlowmo(x); $('slowval').textContent = x === 1 ? 'temps réel' : '× ' + fmt(x); slow.style.setProperty('--f', slow.value / 100); };
    slow.value = Math.round(Math.log10(Math.max(1, Live.slowmo)) * K); set(); slow.oninput = set; $('pause').onclick = () => this.pause(!Live.paused);
    const go = (a) => { if (Live.still) { Live.angle = mod(a, 720); return; } if (!Live.paused) this.pause(true); Live.scrubTo(a); }; scrub.oninput = () => go(+scrub.value); $('back').onclick = () => go(Live.angle - 15); $('fwd').onclick = () => go(Live.angle + 15);
    document.querySelectorAll('[data-view]').forEach((b) => { b.onclick = () => View3D.view(b.dataset.view); }); $('dims').onclick = () => { View3D.showDims(!View3D.dims); $('dims').setAttribute('aria-pressed', View3D.dims); };
  },
  pause(on) { Live.setPaused(on); $('pause').textContent = on ? 'Reprendre' : 'Pause'; },
  frame(now, dt) {
    if (document.hidden || Export.busy) return; const f = Live.frame(dt), rpm = Live.scalar('rpm') || 0;
    if (f) {
      View3D.pose(f.cycle, !f.still && Live.cylCount >= Store.cfg.cylinders.length ? (i) => Live.cyl(i, f.data) : null, rpm);
      if (document.activeElement !== $('scrub') || !(Live.paused || Live.still)) $('scrub').value = f.cycle; $('scrub').style.setProperty('--f', f.cycle / 720); $('angval').textContent = fmt(f.cycle) + '°';
      if (this.fire) this.fire.forEach((x) => { const c = View3D.G && View3D.G.cyl[x.i], t = c ? Geometry.since(c, f.cycle) : 999, on = t < 110 && !(Store.cfg.cylinders[x.i] || {}).dead && Drive.ignition && !Live.still; if (x.on !== on) { x.on = on; x.el.classList.toggle('fire', on); } });
    }
    View3D.render(); this.schema.draw(Store.cfg, f ? { data: f.data, layout: Live.layout } : null); const a = fmt(this.schema.auto, 2); if (a !== this.autoTxt) { this.autoTxt = a; $('pmin').textContent = '−' + a; $('pmax').textContent = '+' + a + ' bar'; }
    ConfigTabs.tick(f); Results.tick(now); Drive.tick(now);
  },
};
{ const hot = window.claude && window.claude.hot; if (hot && hot.ready) hot.ready((d) => App.start(d || {})); else App.start((hot && hot.data) || {}); }
