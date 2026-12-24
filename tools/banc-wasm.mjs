import fs from 'node:fs';
const [,,...a]=process.argv; const files=a.filter(x=>x.endsWith('.wasm')),ps=a.filter(x=>x.endsWith('.json')),dxs=a.find(x=>x.startsWith('dx=')).slice(3).split(',').map(Number);
const mods=files.map(f=>new WebAssembly.Instance(new WebAssembly.Module(fs.readFileSync(f)),{}).exports);
for(const p of ps){const b=fs.readFileSync(p);const runs=[];mods.forEach((x,m)=>dxs.forEach(dx=>{const q=x.alloc(b.length);new Uint8Array(x.memory.buffer,q,b.length).set(b);const h=x.live_new(q,b.length,48000,dx/1000);const c=JSON.parse(b);x.live_set(h,4,1);x.live_set(h,5,.8*c.operating.redline_rpm);x.live_set(h,0,1);x.live_set(h,2,1);for(let i=0;i<40;i++)x.live_render(h,512);runs.push({x,h,m,dx,t:[]});}));
for(let k=0;k<150;k++)for(const r of runs){const t=performance.now();r.x.live_render(r.h,128);r.t.push((performance.now()-t)/1000*48000/128);}
console.log(p.split('/').pop().padEnd(16),runs.map(r=>{r.t.sort((a,b)=>a-b);return `${files[r.m].slice(0,2)} ${r.dx}: ${r.t[15].toFixed(2)}`}).join(' | '));runs.forEach(r=>r.x.live_free(r.h));}
