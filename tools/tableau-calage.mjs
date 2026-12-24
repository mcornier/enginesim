// Tableau markdown « simulé / publié » depuis un CSV du banc.
//   enginesim dyno all --points 18 --detail --csv banc.csv
//   node tools/tableau-calage.mjs banc.csv [--avant ancien.csv] [id,id...]
import fs from 'node:fs';import path from 'node:path';import{fileURLToPath}from'node:url';
const root=path.resolve(path.dirname(fileURLToPath(import.meta.url)),'..'),args=process.argv.slice(2),k=args.indexOf('--avant'),avant=k>=0?args.splice(k,2)[1]:null;
if(!args.length){console.error('usage : node tools/tableau-calage.mjs banc.csv [--avant ancien.csv] [id,id...]');process.exit(1)}
const rd=f=>{const[h,...l]=fs.readFileSync(f,'utf8').trim().split('\n').map(x=>x.split(';'));const m={};for(const r of l)(m[r[0]]??=[]).push(Object.fromEntries(h.map((k,i)=>[k,i?+r[i]:r[i]])));return m};
const a=rd(args[0]),b=avant?rd(avant):{},ids=args[1]?args[1].split(','):Object.keys(a);
const st={T:[],P:[],T0:[],P0:[]};const med=v=>{v=v.map(Math.abs).sort((x,y)=>x-y);return v[v.length>>1]};
const an=(v,r)=>{const mt=v.reduce((x,y)=>y.couple_nm>x.couple_nm?y:x),mp=v.reduce((x,y)=>y.puissance_kw>x.puissance_kw?y:x),at=v.reduce((x,y)=>Math.abs(y.rpm-r.torque_rpm)<Math.abs(x.rpm-r.torque_rpm)?y:x);
let h=0,hr=0;for(let i=1;i<v.length-1;i++){const q=Math.min(Math.max(...v.slice(0,i).map(p=>p.couple_nm)),Math.max(...v.slice(i+1).map(p=>p.couple_nm)));const d=1-v[i].couple_nm/q;if(d>h){h=d;hr=v[i].rpm}}
return{mt,mp,at,h,hr}};const pc=(x,y)=>((x/y-1)*100);const f=x=>(x>=0?'+':'')+x.toFixed(1);
console.log('| id | Nm sim @ tr/min | réf | écart (avant) | au régime de couple | kW sim @ tr/min | réf | écart (avant) | trou max | CSE | EGT K | dB |\n|---|---|---|---|---|---|---|---|---|---|---|---|');
for(const id of ids){const r=JSON.parse(fs.readFileSync(path.join(root,'presets',id+'.json'))).reference,v=a[id],x=an(v,r);const eT=pc(x.mt.couple_nm,r.torque_nm),eP=pc(x.mp.puissance_kw,r.power_kw);st.T.push(eT);st.P.push(eP);let bt='',bp='';if(b[id]){const y=an(b[id],r);const p=pc(y.mt.couple_nm,r.torque_nm),q=pc(y.mp.puissance_kw,r.power_kw);st.T0.push(p);st.P0.push(q);bt=' ('+f(p)+')';bp=' ('+f(q)+')'}
const mid=v.filter(p=>p.rpm>=.25*r.power_rpm&&p.rpm<=1.02*r.power_rpm),c=mid.map(p=>p.cse_g_kwh),e=mid.map(p=>p.t_ech_k);
console.log(`| ${id} | ${x.mt.couple_nm.toFixed(0)} @ ${x.mt.rpm} | ${r.torque_nm} @ ${r.torque_rpm} | ${f(eT)}${bt} | ${f(pc(x.at.couple_nm,r.torque_nm))} | ${x.mp.puissance_kw.toFixed(1)} @ ${x.mp.rpm} | ${r.power_kw} @ ${r.power_rpm} | ${f(eP)}${bp} | ${(x.h*100).toFixed(0)} % à ${x.hr} | ${Math.min(...c).toFixed(0)}-${Math.max(...c).toFixed(0)} | ${Math.min(...e).toFixed(0)}-${Math.max(...e).toFixed(0)} | ${Math.max(...v.map(p=>p.db_echappement)).toFixed(0)} |`)}
console.log('médiane |T|',med(st.T).toFixed(1),'|P|',med(st.P).toFixed(1),'avant',st.T0.length&&med(st.T0).toFixed(1),st.P0.length&&med(st.P0).toFixed(1));
