'use strict';
// Vue 3D aux vraies cotes (1 unité = 100 mm). three.js r128.
const View3D = (() => {
  const U = 0.01;
  const LOOK = {
    alu_cast: [0xb9bec4, 0.55, 0.5], alu_forged: [0xd6dade, 0.8, 0.26], iron_cast: [0x4a4d50, 0.45, 0.72], steel_cast: [0x6d7276, 0.6, 0.55],
    steel_forged_light: [0x8f979e, 0.85, 0.32], steel_forged_heavy: [0x6a7178, 0.85, 0.36], titanium: [0x9d9488, 0.85, 0.34],
  };
  const V = { ok: false, cam: { az: -0.7, el: 0.32, dist: 12, tx: 0, ty: 1, tz: 0 }, dims: false, track: -1 };
  let scene, camera, renderer, root, crank, env, G, cfg, cyls = [], mats = {}, light, floor, box, hull = [], dimsGroup, labels = [], userCam = false, host, overlay;

  function init(hostEl, overlayEl) {
    host = hostEl; overlay = overlayEl;
    if (typeof THREE === 'undefined') return fail('La bibliothèque 3D n\'a pas pu être chargée.');
    try { renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true }); } catch (e) { return fail('WebGL n\'est pas disponible dans ce navigateur.'); }
    renderer.outputEncoding = THREE.sRGBEncoding; renderer.toneMapping = THREE.ACESFilmicToneMapping; renderer.toneMappingExposure = 0.82;
    renderer.shadowMap.enabled = true; renderer.shadowMap.type = THREE.PCFSoftShadowMap;
    renderer.domElement.setAttribute('aria-label', 'Moteur en 3D : glisser pour tourner, molette ou pincement pour zoomer');
    host.prepend(renderer.domElement);
    scene = new THREE.Scene(); camera = new THREE.PerspectiveCamera(28, 1, 0.1, 400);
    root = new THREE.Group(); scene.add(root);
    env = makeEnv(); scene.environment = env;
    scene.add(new THREE.HemisphereLight(0xffffff, 0x5a5f66, 0.18));
    light = new THREE.DirectionalLight(0xffffff, 1.0); light.castShadow = true; light.shadow.mapSize.set(1536, 1536); light.shadow.bias = -0.0006; light.shadow.normalBias = 0.02;
    scene.add(light, light.target);
    floor = new THREE.Mesh(new THREE.PlaneGeometry(400, 400), new THREE.ShadowMaterial({ opacity: 0.2 }));
    floor.rotation.x = -Math.PI / 2; floor.receiveShadow = true; scene.add(floor);
    controls(); new ResizeObserver(resize).observe(host); Theme.listeners.add(theme);
    V.ok = true; theme(); resize(); return true;
  }
  function fail(msg) { host.append(h('p.stage-msg', null, msg + ' Le calcul, le son et les courbes fonctionnent quand même.')); return false; }
  function theme() { if (V.ok) renderer.toneMappingExposure = Theme.dark ? 0.68 : 0.82; if (V.ok) floor.material.opacity = Theme.dark ? 0.45 : 0.18; }

  /** Studio minimal (panneaux lumineux) pour que les métaux aient quelque chose à refléter. */
  function makeEnv() {
    const s = new THREE.Scene(), pm = new THREE.PMREMGenerator(renderer);
    s.add(new THREE.Mesh(new THREE.BoxGeometry(20, 20, 20), new THREE.MeshBasicMaterial({ color: 0x5c6167, side: THREE.BackSide })));
    const panel = (x, y, z, w, hh, c) => { const m = new THREE.Mesh(new THREE.PlaneGeometry(w, hh), new THREE.MeshBasicMaterial({ color: c, side: THREE.DoubleSide })); m.position.set(x, y, z); m.lookAt(0, 0, 0); s.add(m); };
    panel(0, 9, 0, 14, 8, 0xffffff); panel(9, 3, 4, 5, 10, 0xf4f6f8); panel(-9, 2, -3, 4, 12, 0xdfe4ea); panel(0, -9, 0, 18, 18, 0x34373b); panel(0, 1, 9.5, 14, 3, 0x55595e);
    const t = pm.fromScene(s, 0.03).texture; pm.dispose(); return t;
  }
  const metal = (id) => { const [c, m, r] = LOOK[id] || LOOK.steel_forged_light; return new THREE.MeshStandardMaterial({ color: c, metalness: m, roughness: r }); };
  function dispose(o) { o.traverse((x) => { if (x.geometry) x.geometry.dispose(); if (x.material) [].concat(x.material).forEach((m) => m.dispose()); }); }
  function mesh(geo, mat, parent, shadow = true) { const m = new THREE.Mesh(geo, mat); m.castShadow = shadow; m.receiveShadow = shadow; parent.add(m); return m; }
  const cylX = (d, w, seg = 40) => new THREE.CylinderGeometry(d / 2 * U, d / 2 * U, w * U, seg).rotateZ(Math.PI / 2);
  function extrudeX(shape, w, bevel = 1) {
    const g = new THREE.ExtrudeGeometry(shape, { depth: (w - 2 * bevel) * U, bevelEnabled: true, bevelThickness: bevel * U, bevelSize: bevel * U, bevelOffset: -bevel * U, bevelSegments: 2, curveSegments: 28 });
    return g.translate(0, 0, -(w / 2 - bevel) * U).rotateY(Math.PI / 2);
  }

  /** Bras de vilebrequin : oeil du maneton en haut, contrepoids en secteur en bas. */
  function webShape(cw) {
    const s = new THREE.Shape(), R = G.R * U, rp = G.pinD * 0.72 * U, rj = G.journalD * 0.74 * U, rc = G.webR * U, arc = clamp((180 - G.cwArc) / 2, 2, 60) * DEG;
    if (cw) { s.absarc(0, 0, rc, Math.PI + arc, 2 * Math.PI - arc, false); s.quadraticCurveTo(rj * 1.15, 0, Math.max(rp, rj * 0.9), R * 0.5); } else s.absarc(0, 0, rj, Math.PI, 2 * Math.PI, false);
    s.absarc(0, R, rp, 0, Math.PI, false);
    if (cw) s.quadraticCurveTo(-Math.max(rp, rj * 0.9), R * 0.5, -rj * 1.15, 0);
    s.closePath(); return s;
  }
  function rodGeometry(part) {
    const g = new THREE.Group(), L = G.L * U, r1 = G.rod.big_outer_d / 2 * U, r2 = G.rod.small_outer_d / 2 * U, w = G.rodW * 0.94, bh = G.rod.beam_height / 2 * U, bw = G.rod.beam_width, tw = G.rod.web_thickness;
    const eye = (r, hole, y, ww) => { const s = new THREE.Shape().absarc(0, y, r, 0, 2 * Math.PI, false); s.holes.push(new THREE.Path().absarc(0, y, hole, 0, 2 * Math.PI, true)); mesh(extrudeX(s, ww, 0.6), part, g); };
    eye(r1, G.rod.big_bore_d / 2 * 1.005 * U, 0, w); eye(r2, G.rod.small_bore_d / 2 * U, L, G.rod.small_width * 0.94);
    const half = [Math.min(bh * 1.12, r1 * 0.8), Math.min(bh * 0.9, r2 * 0.9)], y0 = Math.sqrt(r1 * r1 - half[0] ** 2) * 0.96, y1 = L - Math.sqrt(r2 * r2 - half[1] ** 2) * 0.96;
    const strip = (a0, a1, b0, b1, ww) => { const s = new THREE.Shape(); s.moveTo(a0, y0); s.lineTo(b0, y1); s.lineTo(b1, y1); s.lineTo(a1, y0); s.closePath(); return extrudeX(s, ww, 0.3); };
    mesh(strip(-half[0], half[0], -half[1], half[1], tw), part, g);         // âme du profil en I
    [-1, 1].forEach((k) => {                                               // ailes et vis de chapeau
      mesh(strip(k * half[0], k * (half[0] - tw * U), k * half[1], k * (half[1] - tw * U), bw), part, g);
      mesh(new THREE.CylinderGeometry(w * 0.13 * U, w * 0.13 * U, r1 * 1.5, 12).translate(0, 0, k * r1 * 0.93), part, g); // vis de chapeau
    });
    return g;
  }
  function pistonGeometry(mat) {
    const g = new THREE.Group(), r = (G.B / 2 - 0.12) * U, top = G.compH * U, land = Math.min(0.24 * G.B, G.compH * 0.72) * U, pts = [[0, 0], [r - 0.8 * U, 0], [r, -0.8 * U]];
    for (let k = 0; k < 3; k++) { const y = -land * (0.24 + k * 0.27), t = 1.2 * U; pts.push([r, y], [r - 3 * U, y], [r - 3 * U, y - t], [r, y - t]); }
    pts.push([r, -land], [r - 1.5 * U, -land - 1 * U], [0, -land - 1 * U]);
    mesh(new THREE.LatheGeometry(pts.map(([x, y]) => new THREE.Vector2(x, y + top)), 56), mat, g);
    [0, Math.PI].forEach((a) => {                                          // jupe en deux patins, côté poussée
      const w = 1.25, hh = land + 1 * U, len = G.pistonH * U - hh;
      mesh(new THREE.CylinderGeometry(r * 0.995, r * 0.995, len, 24, 1, true, a - w / 2, w).translate(0, top - hh - len / 2, 0), mat, g);
    });
    [-1, 1].forEach((k) => mesh(cylX(G.wristD * 1.5, G.B * 0.2, 28).translate(k * G.B * 0.3 * U, 0, 0), mat, g));   // bossages d'axe
    g.traverse((o) => { if (o.isMesh) o.material.side = THREE.DoubleSide; });
    return g;
  }
  function valveGeometry(vd, mat) {
    const r = vd.head_d / 2 * U, st = vd.stem_d / 2 * U, len = vd.length * U, k = r * 0.62, t = vd.head_thickness * U;
    const pts = [[0, 0], [r, 0], [r, t * 0.4], [r * 0.9, t], [r * 0.45, k * 0.55], [st, k], [st, len], [0, len]].map(([x, y]) => new THREE.Vector2(x, y));
    return mesh(new THREE.LatheGeometry(pts, 32), mat, new THREE.Group());
  }

  // --- Bougie, injecteur, lumières ----------------------------------------------------------------
  const turned = (pts, mat, seg = 20) => new THREE.Mesh(new THREE.LatheGeometry(pts.map(([x, y]) => new THREE.Vector2(x * U, y * U)), seg), mat);
  const steel = () => new THREE.MeshStandardMaterial({ color: 0xa8adb2, metalness: 0.8, roughness: 0.4 });
  function plugMesh() {
    const g = new THREE.Group(), r = G.B < 62 ? 5 : 6, m = steel(), white = new THREE.MeshStandardMaterial({ color: 0xf1efe8, metalness: 0, roughness: 0.35 });
    g.add(turned([[0, -1.5], [1.2, -1.5], [1.2, 0], [r, 0], [r, 19], [r + 2, 19], [r + 2, 21], [0, 21]], m), turned([[0, 21], [r + 4, 21], [r + 4, 31], [0, 31]], m, 6), turned([[0, 31], [r, 31], [r - 1, 50], [0, 50]], white), turned([[0, 50], [2.6, 50], [2.6, 57], [0, 57]], m)); return g;
  }
  function injectorMesh() {
    const g = new THREE.Group(), m = steel(), dark = new THREE.MeshStandardMaterial({ color: 0x33373b, metalness: 0.3, roughness: 0.6 });
    g.add(turned([[0, -2.5], [1.6, -2], [3.5, 0], [3.5, 20], [8.5, 22], [8.5, 82], [0, 82]], m), turned([[0, 82], [10, 82], [10, 106], [5, 110], [0, 110]], dark)); return g;
  }
  /** Lumières découpées dans le fût, à leur hauteur réelle ; dir : côté de l'échappement. */
  function portMeshes(g, c, dir) {
    const T = cfg.two_stroke, out = [], crown = c.bottom + G.compH, base = dir > 0 ? 0 : Math.PI;
    const add = (centre, width, top, bottom, color, skirt) => { const a = Math.min(width / (G.B / 2), 2.4), mat = new THREE.MeshBasicMaterial({ color, transparent: true, opacity: 0.4, side: THREE.DoubleSide, depthWrite: false }), r = G.B / 2 * 1.022 * U; mesh(new THREE.CylinderGeometry(r, r, (top - bottom) * U, 24, 1, true, base + centre - a / 2, a).translate(0, (top + bottom) / 2 * U, c.e * U), mat, g, false).renderOrder = 4; out.push({ mat, top, bottom, skirt }); };
    add(0, T.exhaust_port_width_mm, crown + Extras.portHeight(cfg, T.exhaust_duration_deg), crown, 0xf47230);
    const ht = Extras.portHeight(cfg, T.transfer_duration_deg), w = T.transfer_port_width_mm / 4; [1.25, 2.2, -1.25, -2.2].forEach((a) => add(a, Math.min(w, G.B * 0.42), crown + ht, crown, 0x338ced));
    if (T.induction.piston_port) { const p = T.induction.piston_port, low = c.top + G.compH - G.pistonH; add(Math.PI, p.width_mm, low, low - Extras.drop(cfg, p.duration_deg / 2), 0x00a888, true); }
    return out;
  }
  /** Carter étanche autour de chaque embiellage, avec sa commande d'admission. */
  function crankcase() {
    const T = cfg.two_stroke, r = G.webR + 4, side = G.cyl[0].angle > 0.01 ? -1 : 1, green = (o) => new THREE.MeshStandardMaterial({ color: 0x00a888, metalness: 0.1, roughness: 0.5, transparent: o < 1, opacity: o });
    G.groups.forEach((k) => {
      const w = 2 * k.half + 2 * G.webT + 6, glass = new THREE.MeshStandardMaterial({ color: 0x9fb4c4, transparent: true, opacity: 0.12, side: THREE.DoubleSide, depthWrite: false }), rim = new THREE.MeshBasicMaterial({ color: 0x77818b, transparent: true, opacity: 0.8 });
      mesh(new THREE.CylinderGeometry(r * U, r * U, w * U, 48, 1, true).rotateZ(Math.PI / 2), glass, root, false).position.x = k.x * U; [-1, 1].forEach((s) => { mesh(new THREE.TorusGeometry(r * U, 0.45 * U, 6, 64).rotateY(Math.PI / 2), rim, root, false).position.x = (k.x + s * w / 2) * U; });
      const reed = T.induction.reed;
      if (reed) { const W = Math.min(reed.width_mm * Math.max(1, Math.ceil(reed.petals / 2)), G.B * 1.3), a = reed.length_mm * U, hh = a * 0.4, tri = new THREE.Shape(); tri.moveTo(0, 0); tri.lineTo(a, hh); tri.lineTo(a, -hh); tri.closePath(); const m = mesh(extrudeX(tri, W, 0.4), green(1), root); m.rotation.y = side > 0 ? Math.PI : 0; m.position.set(k.x * U, r * 0.3 * U, side * r * 0.98 * U); }
      if (T.induction.rotary_valve) mesh(cylX(r * 1.7, 2, 48), green(0.45), root, false).position.x = (k.x - w / 2 - 3) * U;
    });
  }

  function build(config, desc) {
    if (!desc || desc.error || !desc.dims) return;
    cfg = config; G = Geometry.build(cfg, desc); V.G = G;
    if (!V.ok) return;
    const key = JSON.stringify([desc.dims, desc.cylinders, cfg.materials, cfg.valvetrain.intake.count, cfg.valvetrain.exhaust.count, cfg.valvetrain.intake.diameter_mm, cfg.valvetrain.exhaust.diameter_mm, cfg.cycle, cfg.two_stroke, cfg.ignition_kind, cfg.fueling.spark_plugs]); if (key === V.key) return; V.key = key;
    dispose(root); root.clear(); cyls = [];
    const M = cfg.materials;
    mats = { crank: metal(M.crankshaft.material), rod: metal(M.rod.material), piston: metal(M.piston.material), wrist: metal(M.pin.material), vin: metal((M.intake_valve || M.rod).material), vex: metal((M.exhaust_valve || M.rod).material) };
    const two = cfg.cycle === 'two_stroke', diesel = cfg.ignition_kind === 'compression';
    mats.journal = mats.crank.clone(); mats.journal.roughness = 0.16; mats.journal.color.lerp(new THREE.Color(0xffffff), 0.35);
    crank = new THREE.Group(); root.add(crank);

    // Vilebrequin : portée, bras, maneton(s), bras...
    let last = G.x0;
    const journal = (a, b) => { if (b - a > 0.3) mesh(cylX(G.journalD, b - a), mats.journal, crank).position.x = (a + b) / 2 * U; };
    G.groups.forEach((k) => {
      const xl = k.x - k.half, xr = k.x + k.half, angs = k.cyl.map((c) => c.pin * DEG);
      journal(last, xl - G.webT); last = xr + G.webT;
      const addWeb = (x, a, w, cw) => { const m = mesh(extrudeX(webShape(cw), w, 1), mats.crank, crank); m.position.x = x * U; m.rotation.x = a; };
      addWeb(xl - G.webT / 2, angs[0], G.webT, true); addWeb(xr + G.webT / 2, angs[angs.length - 1], G.webT, true);
      const pin = (x, w, a) => { const m = mesh(cylX(G.pinD, w), mats.journal, crank); m.position.set(x * U, G.R * Math.cos(a) * U, G.R * Math.sin(a) * U); };
      if (k.shared) pin(k.x, 2 * k.half, angs[0]);
      else {
        k.cyl.forEach((c, m) => pin(c.x, G.rodW * 1.02, angs[m]));
        k.cyl.forEach((_, m) => addWeb(k.x, angs[m], 3.5, false));   // voile entre manetons décalés
      }
    });
    journal(last, G.x1);
    const fx = G.x1 + G.flyT / 2, fly = mesh(cylX(G.flyD, G.flyT, 72), mats.crank, crank); fly.position.x = fx * U;
    const ring = mesh(new THREE.TorusGeometry(G.flyD * 0.485 * U, G.flyD * 0.018 * U, 8, 96).rotateY(Math.PI / 2), new THREE.MeshStandardMaterial({ color: 0xd90b00, metalness: 0.2, roughness: 0.45 }), crank);
    ring.position.x = (fx + G.flyT / 2) * U;
    for (let k = 0; k < 6; k++) { const m = mesh(cylX(G.flyD * 0.05, 3, 12), mats.journal, crank), a = k * Math.PI / 3; m.position.set((fx + G.flyT / 2) * U, Math.cos(a) * G.flyD * 0.2 * U, Math.sin(a) * G.flyD * 0.2 * U); }

    G.cyl.forEach((c, i) => {
      const g = new THREE.Group(); g.position.x = c.x * U; g.rotation.x = c.angle * DEG; root.add(g);
      const piston = pistonGeometry(mats.piston), rod = rodGeometry(mats.rod); g.add(piston, rod); piston.position.z = c.e * U;
      mesh(cylX(G.wristD, G.wristL, 28), mats.wrist, piston);
      const deck = G.deck * U, low = Math.max(c.bottom - G.skirt, G.deck - G.liner) * U, r = G.B / 2 * U;
      const glass = new THREE.MeshStandardMaterial({ color: 0x9fb4c4, transparent: true, opacity: 0.1, roughness: 0.15, metalness: 0, side: THREE.DoubleSide, depthWrite: false });
      mesh(new THREE.CylinderGeometry(r * 1.015, r * 1.015, deck - low, 48, 1, true).translate(0, (deck + low) / 2, c.e * U), glass, g, false).renderOrder = 3;
      const rim = new THREE.MeshBasicMaterial({ color: 0x77818b, transparent: true, opacity: 0.8 });
      [deck, low].forEach((y) => mesh(new THREE.TorusGeometry(r * 1.015, 0.45 * U, 6, 64).rotateX(Math.PI / 2).translate(0, y, c.e * U), rim, g, false));
      const gasMat = new THREE.MeshBasicMaterial({ color: 0xffffff, transparent: true, opacity: 0.3, depthWrite: false });
      const gas = mesh(new THREE.CylinderGeometry(r * 0.99, r * 0.99, 1, 48), gasMat, g, false); gas.position.z = c.e * U; gas.renderOrder = 2;
      // Soupapes : admission côté intérieur du V, échappement côté extérieur.
      const side = c.angle > 0.01 ? -1 : 1, valves = [];
      const row = (set, vd, sgn, mat, intake) => {
        const tilt = diesel ? 0 : sgn * (set.count > 1 ? 14 : 18) * DEG, dz = sgn * Math.min(G.B * 0.24, G.B / 2 - set.diameter_mm / 2 - 1), n = Math.max(1, set.count);
        for (let k = 0; k < n; k++) {
          const grp = new THREE.Group(), v = valveGeometry(vd, mat); grp.add(v.parent);
          const pitch = Math.min(set.diameter_mm + 2, (G.B - set.diameter_mm) / Math.max(1, n - 1));
          grp.position.set((k - (n - 1) / 2) * pitch * U, deck + (Math.abs(Math.sin(tilt)) * set.diameter_mm / 2 + 0.6) * U, (c.e + dz) * U);
          grp.rotation.x = tilt; g.add(grp); valves.push({ mesh: v.parent, intake });
        }
      };
      if (!two) { row(cfg.valvetrain.intake, G.vin, side, mats.vin, true); row(cfg.valvetrain.exhaust, G.vex, -side, mats.vex, false); }
      const plugs = diesel ? 1 : Math.max(1, cfg.fueling.spark_plugs || 1); for (let k = 0; k < plugs; k++) { const p = diesel ? injectorMesh() : plugMesh(); p.position.set((k - (plugs - 1) / 2) * G.B * 0.5 * U, deck, c.e * U); g.add(p); }
      const ports = two ? portMeshes(g, c, -side) : [];
      cyls[i] = { g, piston, rod, gas, gasMat, valves, ports, c, glass };
    });
    if (two) crankcase();
    pose(V.lastCycle || 0, null);
    dimensions();
    box = new THREE.Box3().setFromObject(root); hull = []; root.traverse((o) => { if (!o.isMesh) return; o.geometry.computeBoundingBox(); const b = o.geometry.boundingBox; for (let k = 0; k < 8; k++) hull.push(new THREE.Vector3(k & 1 ? b.max.x : b.min.x, k & 2 ? b.max.y : b.min.y, k & 4 ? b.max.z : b.min.z).applyMatrix4(o.matrixWorld)); }); floor.position.y = Math.min(-G.webR, -G.R - G.pinD, -G.flyD / 2) * U - 0.08;
    const s = box.getSize(new THREE.Vector3()).length() / 2, ctr = box.getCenter(new THREE.Vector3());
    light.position.set(ctr.x - s * 0.9, ctr.y + s * 1.8, ctr.z + s * 1.1); light.target.position.copy(ctr);
    Object.assign(light.shadow.camera, { left: -s * 1.3, right: s * 1.3, top: s * 1.3, bottom: -s * 1.3, near: 0.1, far: s * 5 }); light.shadow.camera.updateProjectionMatrix();
    if (!userCam) view(V.view || 'trois'); else fit();
  }

  /** data(i) -> { p (bar), t (K), li, le (mm) } issu de la simulation, ou null. */
  function pose(cycle, data, rpm = 0) {
    V.lastCycle = cycle; if (!V.ok || !crank) return;
    crank.rotation.x = cycle * DEG;
    cyls.forEach((o, i) => {
      const c = o.c, k = Geometry.slider(G, c, cycle), d = data ? data(i) : null, th = Geometry.local(c, cycle);
      o.piston.position.y = k.s * U; o.rod.position.set(0, k.py * U, k.pz * U); o.rod.rotation.x = Math.atan2(c.e - k.pz, k.s - k.py);
      const y0 = k.s + G.compH, len = Math.max(0.5, G.deck - y0 + 0.2);
      o.gas.scale.y = len * U; o.gas.position.y = (y0 + len / 2) * U;
      const T = d && isNum(d.t) ? d.t : 320, p = d && isNum(d.p) ? d.p : 1, hot = clamp((T - 500) / 1900, 0, 1), x = clamp(Math.log(Math.max(1, p)) / 4.4, 0, 1);
      const col = hot > 0.02 ? mix([214, 96, 34], [255, 214, 140], hot) : mix([120, 170, 215], [60, 105, 190], x);
      o.gasMat.color.setRGB(col[0] / 255, col[1] / 255, col[2] / 255); o.gasMat.opacity = 0.16 + 0.3 * x + 0.42 * hot * x;
      for (const v of o.valves) { const l = v.intake ? d && d.li : d && d.le; v.mesh.position.y = -(isNum(l) ? l : Geometry.lift(v.intake ? cfg.valvetrain.intake : cfg.valvetrain.exhaust, v.intake, th, rpm)) * U; }
      for (const q of o.ports) { const open = q.skirt ? (y0 - G.pistonH - q.bottom) / (q.top - q.bottom) : (q.top - y0) / (q.top - q.bottom); q.mat.opacity = 0.3 + 0.6 * clamp(open, 0, 1); }   // part découverte
      o.glass.opacity = V.track === i ? 0.34 : 0.1;
    });
  }

  // --- Cotes ------------------------------------------------------------------------------------
  function dimensions() {
    if (dimsGroup) { scene.remove(dimsGroup); dispose(dimsGroup); }
    labels.forEach((l) => l.el.remove()); labels = [];
    dimsGroup = new THREE.Group(); dimsGroup.visible = V.dims; scene.add(dimsGroup);
    const pts = [], c = G.groups[0].cyl[0], a = c.angle * DEG;
    const P = (x, y, z) => new THREE.Vector3(x * U, (y * Math.cos(a) - z * Math.sin(a)) * U, (y * Math.sin(a) + z * Math.cos(a)) * U);
    const dim = (p, q, off, text, shift = '-50%,-100%', at = 0.5) => {                                     // cote avec attaches
      const p2 = p.clone().add(off), q2 = q.clone().add(off), over = off.clone().multiplyScalar(0.12);
      pts.push(p, p2.clone().add(over), q, q2.clone().add(over), p2, q2);
      const el = h('span.dim', null, text); overlay.append(el); labels.push({ el, at: p2.clone().lerp(q2, at), shift });
    };
    const B = G.B, up = P(0, 1, 0).sub(P(0, 0, 0)).normalize(), left = new THREE.Vector3(-1, 0, 0), vtop = G.deck + B * 1.02;
    dim(P(c.x - B / 2, G.deck, c.e), P(c.x + B / 2, G.deck, c.e), up.clone().multiplyScalar((vtop - G.deck) * U + 0.25), `alésage ${fmt(B, 1)} mm`);
    const xs = c.x - B / 2;
    dim(P(xs, c.top + G.compH, c.e), P(xs, c.bottom + G.compH, c.e), left.clone().multiplyScalar(B * 0.35 * U), `course ${fmt(G.stroke, 1)} mm`, '-100%,-50%');
    dim(P(xs, 0, c.e), P(xs, c.top + G.compH, c.e), left.clone().multiplyScalar(B * 1.05 * U), `axe - plan de joint ${fmt(c.top + G.compH, 0)} mm`, '-100%,-50%', 0.25);
    const same = G.cyl.filter((o) => o.bank === c.bank && o.i !== c.i).sort((m, n) => m.x - n.x)[0];
    if (same) dim(P(c.x, G.deck, c.e), P(same.x, G.deck, c.e), up.clone().multiplyScalar((vtop - G.deck) * U + 1.15), `entraxe ${fmt(same.x - c.x, 1)} mm`);
    const f = new THREE.Vector3((G.x1 + G.flyT) * U, G.flyD / 2 * U, 0);
    dim(f, new THREE.Vector3(f.x, -f.y, 0), new THREE.Vector3(0.45, 0, 0), `volant Ø ${fmt(G.flyD, 0)} mm`, '0,-50%');
    dimsGroup.add(new THREE.LineSegments(new THREE.BufferGeometry().setFromPoints(pts), new THREE.LineBasicMaterial({ color: 0xd90b00, depthTest: false }))); dimsGroup.renderOrder = 9;
    showDims(V.dims);
  }
  function showDims(on) { V.dims = on; if (dimsGroup) dimsGroup.visible = on; labels.forEach((l) => { l.el.hidden = !on; }); }

  // --- Caméra ------------------------------------------------------------------------------------
  const VIEWS = { trois: [-0.7, 0.32], face: [Math.PI / 2, 0.03], profil: [0, 0.03], dessus: [0.0001, 1.45] };
  function view(id) { V.view = id; [V.cam.az, V.cam.el] = VIEWS[id] || VIEWS.trois; userCam = false; fit(); }
  function place() {
    const c = V.cam, ce = Math.cos(c.el);
    camera.position.set(c.tx + c.dist * ce * Math.sin(c.az), c.ty + c.dist * Math.sin(c.el), c.tz + c.dist * ce * Math.cos(c.az)); camera.lookAt(c.tx, c.ty, c.tz); camera.updateMatrixWorld();
  }
  /** Distance et visée pour que l'enveloppe de toutes les pièces remplisse le cadre. */
  function fit() {
    if (!V.ok || !box) return;
    const ctr = box.getCenter(new THREE.Vector3()), c = V.cam; Object.assign(c, { tx: ctr.x, ty: ctr.y, tz: ctr.z });
    const v = new THREE.Vector3();
    const [px, py, bias] = V.dims ? [0.66, 0.62, 0.08] : [0.92, 0.76, 0.1]; let lo = 1, hi = 300;
    for (let it = 0; it < 26; it++) {
      c.dist = (lo + hi) / 2; place(); let x0 = 9, x1 = -9, y0 = 9, y1 = -9;
      for (const p of hull) { v.copy(p).project(camera); if (v.z > 1) { x1 = 99; break; } x0 = Math.min(x0, v.x); x1 = Math.max(x1, v.x); y0 = Math.min(y0, v.y); y1 = Math.max(y1, v.y); }
      if (x1 - x0 < 2 * px && y1 - y0 < 2 * py) hi = c.dist; else lo = c.dist;
      if (it > 5 && x1 < 9) {                                     // recentrage de l'image
        const k = c.dist * Math.tan(camera.fov * DEG / 2), dx = (x0 + x1) / 2 * k * camera.aspect, dy = ((y0 + y1) / 2 + bias) * k, m = camera.matrixWorld.elements;
        c.tx += m[0] * dx + m[4] * dy; c.ty += m[1] * dx + m[5] * dy; c.tz += m[2] * dx + m[6] * dy;
      }
    }
    c.dist = hi; place();
  }
  function resize() {
    if (!V.ok) return; const w = host.clientWidth, hh = host.clientHeight; if (!w || !hh) return;
    renderer.setPixelRatio(Math.min(2, window.devicePixelRatio || 1)); renderer.setSize(w, hh, false); camera.aspect = w / hh; camera.updateProjectionMatrix();
    if (!userCam) fit(); else place();
  }
  function controls() {
    const el = renderer.domElement, P = new Map(); let pinch = 0;
    el.addEventListener('pointerdown', (e) => { el.setPointerCapture(e.pointerId); P.set(e.pointerId, [e.clientX, e.clientY]); pinch = 0; });
    const up = (e) => { P.delete(e.pointerId); pinch = 0; };
    el.addEventListener('pointerup', up); el.addEventListener('pointercancel', up);
    el.addEventListener('pointermove', (e) => {
      const p = P.get(e.pointerId); if (!p) return;
      const dx = e.clientX - p[0], dy = e.clientY - p[1]; P.set(e.pointerId, [e.clientX, e.clientY]); userCam = true; const c = V.cam;
      if (P.size === 2) {
        const [a, b] = [...P.values()], d = Math.hypot(a[0] - b[0], a[1] - b[1]);
        if (pinch) c.dist = clamp(c.dist * pinch / d, 1, 200); pinch = d;
      } else if (e.shiftKey || e.buttons === 4 || e.buttons === 2) {
        const k = c.dist * 0.5 / host.clientHeight; c.tx -= dx * k * Math.cos(c.az); c.tz += dx * k * Math.sin(c.az); c.ty += dy * k;
      } else { c.az -= dx * 0.008; c.el = clamp(c.el + dy * 0.008, -1.4, 1.5); }
      place();
    });
    el.addEventListener('contextmenu', (e) => e.preventDefault());
    el.addEventListener('dblclick', () => { userCam = false; fit(); });
    el.addEventListener('wheel', (e) => {
      // En page défilante (panneau étroit), la molette seule reste au défilement.
      if (!e.ctrlKey && document.scrollingElement.scrollHeight > innerHeight + 4) return;
      e.preventDefault(); userCam = true; V.cam.dist = clamp(V.cam.dist * Math.exp(e.deltaY * 0.0012), 1, 200); place();
    }, { passive: false });
  }
  function render() {
    if (!V.ok || !root.children.length) return;
    renderer.render(scene, camera);
    if (V.dims) {
      const w = host.clientWidth, hh = host.clientHeight, v = new THREE.Vector3();
      for (const l of labels) { v.copy(l.at).project(camera); l.el.style.transform = `translate(${clamp((v.x + 1) / 2 * w, 8, w - 8)}px,${clamp((1 - v.y) / 2 * hh, 24, hh - 14)}px) translate(${l.shift})`; }
    }
  }
  /** Image de la vue à une taille donnée (export GIF). bg : couleur CSS ou null = transparent. */
  function snapshot(ctx, w, hh, bg) {
    const old = new THREE.Vector2(); renderer.getSize(old); const pr = renderer.getPixelRatio();
    renderer.setPixelRatio(1); renderer.setSize(w, hh, false); camera.aspect = w / hh; camera.updateProjectionMatrix(); renderer.render(scene, camera);
    ctx.clearRect(0, 0, w, hh); if (bg) { ctx.fillStyle = bg; ctx.fillRect(0, 0, w, hh); } ctx.drawImage(renderer.domElement, 0, 0);
    renderer.setPixelRatio(pr); renderer.setSize(old.x, old.y, false); camera.aspect = old.x / old.y; camera.updateProjectionMatrix();
  }
  return Object.assign(V, { init, build, pose, render, view, showDims: (on) => { showDims(on); if (!userCam) fit(); }, snapshot, setTrack: (i) => { V.track = i; } });
})();
