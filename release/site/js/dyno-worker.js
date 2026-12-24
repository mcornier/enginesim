'use strict';
// Worker « banc » : un point de régime par tâche.
let core = null;
self.onmessage = async ({ data: m }) => {
  if (m.type === 'init') {
    try { core = await EngineCore.create(m.source); self.postMessage({ type: 'ready' }); }
    catch (e) { self.postMessage({ type: 'fatal', message: String(e && e.message || e) }); }
    return;
  }
  let point;
  const t = performance.now();
  try { point = core.dynoPoint(m.cfg, m.rpm, m.throttle, m.quality); }
  catch (e) { point = { error: String(e && e.message || e) }; }
  self.postMessage({ type: 'point', run: m.run, rpm: m.rpm, point, ms: performance.now() - t });
};
