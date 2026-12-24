'use strict';
// Choix du moteur : modale avec recherche, filtres combinables et moteurs enregistrés par l'utilisateur.
const Picker = (() => {
  const CH = 1.35962, plain = (s) => String(s || '').normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase();
  const MOTO = /\b(ktm|kawasaki|yamaha|triumph|ducati|suzuki|aprilia|husqvarna|harley|rotax|r ninet|vfr|rc30|cbr?\d*|hornet)/, RACE = /formule|\bf1 19|competition|\bgp\b/;
  const OTHER = /^(McLaren|Chevrolet|Renault|Cizeta|Alpine|Lotus|Dacia|Nissan)/;                   // véhicule d'une autre marque que le moteur
  const MULTI = ['', 'mono monocylindre', 'bicylindre twin', '3 cylindres triple', '4 cylindres quatre', '5 cylindres', '6 cylindres'];
  const FAMILIES = [['ligne', 'En ligne'], ['v', 'V'], ['vr', 'VR'], ['boxer', 'Boxer']], USAGES = { moto: 'Moto', auto: 'Auto', competition: 'Compétition', scooter: 'Scooter' };
  const cache = new WeakMap(); let dlg = null, ui = {}, state = { q: '', sort: 'archi', on: {}, open: false };

  /** Disposition d'après les bancs ; à plat, des manetons partagés font un V à 180°, pas un boxer. */
  function family(p) {
    if (p.group) return { 'En ligne': 'ligne', V: 'v', VR: 'vr', Boxer: 'boxer' }[p.group] || 'ligne';
    const a = p.cylinders.map((c) => p.banks[c.bank].angle_deg), span = Math.max(...a) - Math.min(...a);
    if (span < 1) return 'ligne'; if (span < 30) return 'vr'; if (span < 150) return 'v';
    const pin = (c) => mod(c.crank_offset_deg, 360); return p.cylinders.some((c, i) => p.cylinders.slice(i + 1).some((d) => d.bank !== c.bank && Math.abs(pin(c) - pin(d)) < 1)) ? 'v' : 'boxer';
  }
  /** Fiche d'un moteur. `identity` fait foi ; vide, tout est déduit du nom et des données constructeur. */
  function info(p, own) {
    if (cache.has(p)) return cache.get(p);
    const I = p.identity || {}, R = p.reference || {}, n = p.cylinders.length, fam = family(p), cut = String(p.name || '').split(/\s+—\s+/), tail = cut.slice(1).join(' '), head = cut[0];
    const named = [I.maker, I.vehicle].filter(Boolean).join(' '), title = own ? p.name : I.vehicle ? (OTHER.test(I.vehicle) || plain(I.vehicle).startsWith(plain(I.maker)) ? I.vehicle : named) : tail || p.name;
    const cc = Math.PI / 4 * p.bore_mm ** 2 * p.stroke_mm * n / 1000, two = p.cycle === 'two_stroke', diesel = p.ignition_kind === 'compression', carb = !diesel && p.fueling.system === 'carburetor';
    const all = plain([p.name, R.engine, I.maker].join(' ')), usage = USAGES[I.usage] ? I.usage : RACE.test(all) ? 'competition' : MOTO.test(all) ? 'moto' : 'auto';
    const arch = tail ? head : (n === 1 ? 'Monocylindre' : fam === 'ligne' ? `${n} cylindres en ligne` : fam === 'boxer' ? `Flat-${n}` : `${fam.toUpperCase()}${n}`);
    const cycle = diesel ? 'diesel' : two ? '2t' : '4t', words = [p.name, title, arch, I.maker, I.engine_code, I.vehicle, I.years, ...(I.keywords || []), R.engine, MULTI[n], `${n} cylindres ${n}cylindres ${n}cyl`, FAMILIES.find((f) => f[0] === fam)[1], fam === 'boxer' ? 'flat a plat' : '', USAGES[usage], usage === 'auto' ? 'voiture' : '',
      carb ? 'carburateur carbu' : 'injection', { diesel: 'diesel gazole hdi', '2t': '2temps 2t essence', '4t': '4temps 4t essence' }[cycle], p.turbo ? 'turbo suralimente' : '', Math.round(cc), Math.round(cc / 10) * 10, Math.round(cc / 50) * 50, (cc / 1000).toFixed(1), (cc / 1000).toFixed(1) + 'l'].map(plain).join(' ');
    const list = new Set(words.split(/[\s,;:()/·°—]+/).flatMap((w) => [w, w.replace(/[^a-z0-9]/g, ''), ...w.split(/[^a-z0-9.]+/)]).filter(Boolean)), pairs = words.split(/[^a-z0-9]+/).filter(Boolean); pairs.forEach((w, i) => { if (pairs[i + 1] && /[a-z]$/.test(w) && /^\d/.test(pairs[i + 1])) list.add(w + pairs[i + 1]); });
    const o = { id: p.id, p, own, title, arch, code: I.engine_code, maker: I.maker || '', years: I.years, fam, n, cc, usage, carb: carb ? 'carb' : 'inj', cycle, turbo: !!p.turbo, kw: R.power_kw, kwAt: R.power_rpm, nm: R.torque_nm, words: [...list], grade: typeof RELIABILITY === 'object' ? RELIABILITY[p.id] : null };
    cache.set(p, o); return o;
  }
  const match = (o, q) => plain(q).replace(',', '.').replace(/\b(\d+) ?(temps|cylindre|cyl)/g, '$1$2').split(/\s+/).filter(Boolean).every((t) => { const s = t.replace(/[^a-z0-9.]/g, ''); return !s || o.words.some((w) => (/^\d{1,2}$/.test(s) ? w === s : w.startsWith(s) || (s.length > 3 && w.includes(s)))); });

  // Filtres : « ou » dans un groupe, « et » entre groupes.
  const GROUPS = [['fam', 'Architecture', (o) => o.fam, FAMILIES], ['n', 'Cylindres', (o) => o.n, null], ['usage', 'Usage', (o) => o.usage, Object.entries(USAGES)], ['cycle', 'Cycle et carburant', (o) => o.cycle, [['4t', '4 temps essence'], ['diesel', 'Diesel'], ['2t', '2 temps']]], ['carb', 'Alimentation', (o) => o.carb, [['inj', 'Injection'], ['carb', 'Carburateur']]], ['own', 'Origine', (o) => (o.own ? 'own' : 'pre'), [['pre', 'Prédéfinis'], ['own', 'Mes moteurs']]]];
  const pass = (o, except) => GROUPS.every(([k, , f]) => k === except || !state.on[k] || !state.on[k].size || state.on[k].has(f(o)));
  const rank = (o) => FAMILIES.findIndex((f) => f[0] === o.fam) * 100 + o.n, byName = (a, b) => a.title.localeCompare(b.title, 'fr', { numeric: true });
  const SORTS = { archi: ['Architecture', (a, b) => rank(a) - rank(b) || a.cc - b.cc], nom: ['Nom', byName], cc: ['Cylindrée', (a, b) => a.cc - b.cc || byName(a, b)], kw: ['Puissance', (a, b) => (b.kw || 0) - (a.kw || 0) || byName(a, b)] };
  const every = () => [...Garage.all().map((g) => ({ ...info(g.cfg, true), id: g.id })), ...Store.presets.map((p) => info(p, false))];

  /** Vue de face (bancs) et rythme d'allumage sur deux tours. */
  function sketch(o) {
    const p = o.p, two = o.cycle === '2t', angles = [...new Set(p.cylinders.map((c) => p.banks[c.bank].angle_deg))], flat = angles.every((a) => Math.abs(a) > 70), oy = flat ? 24 : 38;
    const bank = angles.map((a) => svg('g', { transform: `translate(30 ${oy}) rotate(${a})` }, svg('rect', { x: -7, y: -27, width: 14, height: 19, rx: 1.5, class: 'k-cyl' }), svg('rect', { x: -5.5, y: -21, width: 11, height: 6, class: 'k-pis' }), svg('line', { x1: 0, y1: -15, x2: 0, y2: 0, class: 'k-rod' })));
    const at = {}; p.cylinders.forEach((_, i) => { const f = Geometry.firing(p, i); (two ? [mod(f, 360), mod(f, 360) + 360] : [f]).forEach((x) => { const k = Math.round(x); at[k] = (at[k] || 0) + 1; }); });
    return svg('svg', { viewBox: '0 0 176 48', class: 'sketch', 'aria-hidden': 'true' }, ...bank, svg('circle', { cx: 30, cy: oy, r: 5, class: 'k-crank' }), svg('line', { x1: 70, y1: 40, x2: 172, y2: 40, class: 'k-axis' }), svg('line', { x1: 121, y1: 36, x2: 121, y2: 44, class: 'k-axis' }),
      ...Object.entries(at).map(([a, k]) => svg('line', { x1: 71 + a / 720 * 100, x2: 71 + a / 720 * 100, y1: 40, y2: k > 1 ? 12 : 22, class: 'k-fire' })));
  }
  function card(o) {
    const cur = o.id === Store.presetId, p = o.p, extra = [o.code && !plain(o.title).includes(plain(o.code)) ? (OTHER.test(o.title) && !plain(o.title).startsWith(plain(o.maker)) ? o.maker + ' ' : '') + o.code : null, o.years].filter(Boolean).join(', ');
    const facts = [`${fmt(o.cc)} cm³`, `${fmt(p.bore_mm, p.bore_mm % 1 ? 1 : 0)} × ${fmt(p.stroke_mm, p.stroke_mm % 1 ? 1 : 0)} mm`], out = o.own || !(o.kw > 0) ? null : `${fmt(o.kw * CH, o.kw < 44 ? 1 : 0)} ch, ${fmt(o.nm, o.nm < 30 ? 1 : 0)} Nm`;
    const tags = [o.cycle === 'diesel' ? 'Diesel' : o.cycle === '2t' ? '2 temps' : null, o.turbo ? 'Turbo' : null, o.carb === 'carb' ? 'Carburateur' : null, o.own ? 'Enregistré' : null, cur ? 'Actuel' : null].filter(Boolean);
    const b = h('button.pick' + (cur ? '.cur' : ''), { type: 'button', tabindex: -1, 'aria-current': cur ? 'true' : null, onclick: () => choose(o.id) }, h('b', null, o.title), h('span.muted', null, o.arch + (extra ? ` · ${extra}` : '')), sketch(o), h('span.facts', null, h('span', null, facts.join(', ')), out ? h('strong', null, out) : null), tags.length || o.grade ? h('span.tags', null, tags.map((t) => h('i', null, t)), o.grade && !o.own ? h('i.grade', { title: { A: 'Données vérifiées', B: 'Données en partie estimées', C: 'Données largement estimées' }[o.grade] }, 'Fiabilité ' + o.grade) : null) : null);
    b._id = o.id; if (!o.own) return b;
    let sure = false; const del = Ctl.btn('Supprimer', () => { if (!sure) { sure = true; del.textContent = 'Confirmer'; del.classList.add('main'); return; } Garage.remove(o.id); ui.save.replaceChildren(...saver()); draw(); ui.q.focus(); }, { aria: 'Supprimer ' + o.title }); del.addEventListener('blur', () => { sure = false; del.textContent = 'Supprimer'; del.classList.remove('main'); });
    return h('div.owned', null, b, del);
  }
  function choose(id) { close(); if (id !== Store.presetId) Store.loadPreset(id); }

  function draw() {
    const all = every(), hit = all.filter((o) => match(o, state.q)), list = hit.filter((o) => pass(o)).sort(SORTS[state.sort][1]);
    const used = GROUPS.reduce((s, [k]) => s + (state.on[k] ? state.on[k].size : 0), 0);
    ui.groups.replaceChildren(...GROUPS.map(([k, label, f, opts]) => {
      const vals = opts || [...new Set(all.map(f))].sort((a, b) => a - b).map((v) => [v, String(v)]), present = vals.filter(([v]) => all.some((o) => f(o) === v)); if (present.length < 2) return null;
      const set = state.on[k] || (state.on[k] = new Set()), base = hit.filter((o) => pass(o, k));
      return h('fieldset', null, h('legend', null, label), present.map(([v, t]) => { const c = base.filter((o) => f(o) === v).length, on = set.has(v); return h('button.chip', { type: 'button', 'data-f': k + ':' + v, 'aria-pressed': String(on), disabled: !c && !on, onclick: () => { if (on) set.delete(v); else set.add(v); draw(); const n = ui.groups.querySelector(`[data-f="${k}:${v}"]`); if (n) n.focus(); } }, t, h('small', null, `(${c})`)); }));
    }).filter(Boolean));
    ui.clear.hidden = !used && !state.q; ui.more.textContent = used ? `Filtres (${used})` : 'Filtres'; ui.count.textContent = list.length ? `${list.length} moteur${list.length > 1 ? 's' : ''}` : 'Aucun moteur ne correspond';
    ui.grid.replaceChildren(...list.map(card)); const c = cards(); const first = c.find((b) => b.classList.contains('cur')) || c[0]; if (first) first.tabIndex = 0;
  }
  const cards = () => [...ui.grid.querySelectorAll('.pick')];
  const focusCard = (b) => { cards().forEach((x) => { x.tabIndex = x === b ? 0 : -1; }); b.focus(); b.scrollIntoView({ block: 'nearest' }); };
  /** Déplacement selon la position réelle des cartes : valable quel que soit le nombre de colonnes. */
  function move(from, key) {
    const c = cards(), i = c.indexOf(from); if (key === 'Home') return c[0]; if (key === 'End') return c[c.length - 1]; if (key === 'ArrowRight') return c[i + 1]; if (key === 'ArrowLeft') return c[i - 1];
    const r = from.getBoundingClientRect(), up = key === 'ArrowUp'; let best = null, score = Infinity;
    for (const b of c) { const q = b.getBoundingClientRect(), dy = up ? r.top - q.top : q.top - r.top; if (dy < 8) continue; const s = dy * 10 + Math.abs(q.left - r.left); if (s < score) { score = s; best = b; } } return best;
  }
  function keys(e) {
    e.stopPropagation(); const on = e.target.closest && e.target.closest('.pick');
    if (on && /^(Arrow|Home$|End$)/.test(e.key)) { e.preventDefault(); const n = move(on, e.key); if (n) focusCard(n); else if (e.key === 'ArrowUp') ui.q.focus(); }
    else if (on && e.key.length === 1 && e.key !== ' ' && !e.ctrlKey && !e.metaKey && !e.altKey) ui.q.focus();
    else if (e.target === ui.q && (e.key === 'ArrowDown' || e.key === 'Enter')) { e.preventDefault(); const c = cards(); if (!c.length) return; if (e.key === 'Enter') { if (state.q.trim()) c[0].click(); } else focusCard(state.q ? c[0] : c.find((b) => b.tabIndex === 0) || c[0]); }
    else if (e.target === ui.q && e.key === 'Escape') { e.preventDefault(); close(); }
  }
  /** Enregistrer, exporter, importer. Sans mémoire du navigateur, le fichier est la seule façon de garder ses moteurs. */
  function saver() {
    const cur = Garage.get(Store.presetId), mine = Garage.all().length, name = h('input', { type: 'text', 'aria-label': 'Nom du moteur à enregistrer', maxlength: 80, value: cur ? cur.name : Store.cfg.name + (Store.preset(Store.presetId) ? ' (modifié)' : '') });
    const redo = () => { ui.save.replaceChildren(...saver()); draw(); }, b = Ctl.btn('', () => { const t = name.value.trim(); if (!t) { name.focus(); return; } const kept = Garage.save(t); toast(kept ? `« ${t} » est enregistré dans ce navigateur.` : `« ${t} » est gardé jusqu'à la fermeture de la page. Exportez-le pour le conserver.`); redo(); }, { cls: 'main' });
    const label = () => { b.textContent = Garage.named(name.value.trim()) ? 'Remplacer' : 'Enregistrer'; }; name.oninput = label; label(); name.addEventListener('keydown', (e) => { if (e.key === 'Enter') { e.preventDefault(); b.click(); } });
    const file = h('input', { type: 'file', accept: '.json,application/json', hidden: true, onchange: async () => { const f = file.files[0]; file.value = ''; if (!f) return; try { const r = Garage.fromFile(await f.text(), (c) => { const d = App.core.describe(c); return d.error || null; }); toast(`${r.ids.length} moteur${r.ids.length > 1 ? 's importés' : ' importé'}${r.refused ? `, ${r.refused} refusé${r.refused > 1 ? 's' : ''}` : ''}.`); state.q = ui.q.value = ''; state.on = {}; redo(); const c = cards().find((x) => x._id === r.ids[0]); if (c) focusCard(c); } catch (e) { toast('Import impossible : ' + (e instanceof SyntaxError ? 'ce fichier n\'est pas du JSON.' : e.message || e), 'bad'); } } });
    return [h('summary', null, 'Mes moteurs' + (mine ? ` (${mine})` : '')), h('div.row', null, name, b), h('div.row', null, mine && App.canSave ? Ctl.btn('Exporter', () => Export.save('mes-moteurs.json', Garage.toFile(), 'application/json'), { title: 'Tous mes moteurs dans un fichier' }) : null, Ctl.btn('Importer', () => file.click(), { title: 'Un fichier exporté, ou une configuration' }), file), h('p.muted', null, Garage.ok ? 'Conservés dans ce navigateur seulement.' : 'Ce site n\'a pas accès à la mémoire du navigateur : vos moteurs disparaissent à la fermeture de la page. Exportez-les pour les garder.')];
  }
  function make() {
    ui.q = h('input', { type: 'search', placeholder: 'Marque, modèle, code, cylindrée…', 'aria-label': 'Rechercher un moteur', autocomplete: 'off', spellcheck: false, oninput: () => { state.q = ui.q.value; draw(); ui.grid.scrollTop = 0; } });
    ui.sort = h('select', { 'aria-label': 'Trier par', onchange: () => { state.sort = ui.sort.value; draw(); } }, Object.entries(SORTS).map(([k, [t]]) => h('option', { value: k }, t)));
    ui.count = h('span.muted', { role: 'status' }); ui.clear = Ctl.btn('Tout effacer', () => { state.q = ui.q.value = ''; state.on = {}; draw(); ui.q.focus(); }, { cls: 'link' }); ui.groups = h('div.facets'); ui.grid = h('div.picks', { role: 'group', 'aria-label': 'Moteurs' });
    ui.more = Ctl.btn('Filtres', () => { const o = ui.side.classList.toggle('open'); ui.more.setAttribute('aria-expanded', o); }, { cls: 'more' }); ui.more.setAttribute('aria-expanded', 'false'); ui.save = h('details.keep'); ui.side = h('div.side', null, ui.groups, ui.save);
    dlg = h('dialog.picker', { 'aria-label': 'Choisir un moteur' }, h('div.pickbox', null, h('div.pickbar', null, ui.q, h('label.inline', null, 'Trier par', ui.sort), ui.more, Ctl.btn('Fermer', () => close())), h('div.pickbody', null, ui.side, h('div.pickmain', null, h('div.row', null, ui.count, h('span.grow'), ui.clear), ui.grid))));
    dlg.addEventListener('keydown', keys); dlg.addEventListener('click', (e) => { if (e.target === dlg) close(); }); document.body.append(dlg);
    dlg.addEventListener('close', () => document.body.append($('toasts')));
  }
  function open() {
    if (!dlg) make(); if (dlg.open) return; ui.save.replaceChildren(...saver()); draw(); dlg.append($('toasts')); dlg.showModal();                       // les messages restent visibles au-dessus de la modale
    ui.q.focus(); ui.q.select(); const c = ui.grid.querySelector('.cur'); if (c) c.scrollIntoView({ block: 'center' });
  }
  function close() { if (dlg && dlg.open) dlg.close(); }
  return { open, close, info, match, get isOpen() { return !!dlg && dlg.open; } };
})();
