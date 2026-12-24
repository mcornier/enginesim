// analyse stereo du WAV : bandes d'octave (G+D) et ordres sur une fenetre
const fs=require('fs');for(const f of process.argv.slice(2)){const b=fs.readFileSync(f).subarray(44);const n=b.length/4;const L=new Float64Array(n),R=new Float64Array(n);for(let i=0;i<n;i++){L[i]=b.readInt16LE(4*i)/32768;R[i]=b.readInt16LE(4*i+2)/32768;}
for(const [nm,t0,t1,rpm] of [['ralenti',.3,2.3,0],['3000',3.2,4.4,3000],['5500',5.2,6.4,5500],['7500',7.2,8.4,7500],['montee',9,12.9,0],['lacher',13.3,14.9,0]]){const a=Math.round(t0*48000),m=Math.round((t1-t0)*48000);let e=0,pk=0;for(let i=a;i<a+m;i++){e+=(L[i]**2+R[i]**2)/2;pk=Math.max(pk,Math.abs(L[i]),Math.abs(R[i]));}e/=m;
const P=fq=>{let s=0;for(const x of [L,R]){let c=0,d=0;for(let i=0;i<m;i++){const w=2*Math.PI*fq*i/48000,h=1-Math.cos(2*Math.PI*i/m);c+=x[a+i]*h*Math.cos(w);d+=x[a+i]*h*Math.sin(w);}s+=(c*c+d*d)*2/(m*m);}return 10*Math.log10(s/2/e+1e-12);};
let o='';if(rpm)for(const k of [.5,1,1.5,2,2.5,3,3.5,4.5,6,7.5,9,12])o+=` ${k}:${P(rpm/60*k).toFixed(0)}`;
console.log(f.split('/').pop(),nm,'eff',Math.sqrt(e).toFixed(3),'crete',(20*Math.log10(pk/Math.sqrt(e))).toFixed(1),'dB ; ordres dB/total',o);}}
