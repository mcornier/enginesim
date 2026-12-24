//! bands frac=0.5,0.85 dx=0,10 thr=1 presets... : par source, octaves (niveau dB 1 m) periodique / residuel ; sortie stereo ; cout
use enginesim_core::{acoustics::*, config::EngineConfig};
use std::f64::consts::PI;
fn fft(re:&mut [f64],im:&mut [f64]){let n=re.len();let mut j=0;for i in 1..n{let mut b=n>>1;while j&b!=0{j^=b;b>>=1;}j|=b;if i<j{re.swap(i,j);im.swap(i,j);}}
 let mut l=2;while l<=n{let a=-2.0*PI/l as f64;for k in 0..l/2{let(c,d)=((a*k as f64).cos(),(a*k as f64).sin());for s in (0..n).step_by(l){let(x,y)=(re[s+k+l/2],im[s+k+l/2]);let(p,q)=(x*c-y*d,x*d+y*c);re[s+k+l/2]=re[s+k]-p;im[s+k+l/2]=im[s+k]-q;re[s+k]+=p;im[s+k]+=q;}}l*=2;}}
const OCT:[f64;9]=[63.,125.,250.,500.,1000.,2000.,4000.,8000.,16000.];
fn oct(x:&[f64])->[f64;9]{let m=4096;let mut ps=vec![0.0;m/2];let mut at=0;let mut c=0.0;while at+m<=x.len(){let mut re:Vec<f64>=(0..m).map(|i|x[at+i]*(0.5-0.5*(2.0*PI*i as f64/m as f64).cos())).collect();let mut im=vec![0.0;m];fft(&mut re,&mut im);for k in 0..m/2{ps[k]+=(re[k]*re[k]+im[k]*im[k])*2.0/(m as f64*m as f64*0.375);}c+=1.0;at+=m/2;}
 let mut o=[0.0;9];for (j,b) in OCT.iter().enumerate(){let(f0,f1)=(if j==0{16.0}else{b/2f64.sqrt()},b*2f64.sqrt());for k in 0..m/2{let f=k as f64*48000.0/m as f64;if f>=f0&&f<f1{o[j]+=ps[k]/c}}}o}
fn main(){let a:Vec<String>=std::env::args().skip(1).collect();
 let get=|k:&str,d:&str|a.iter().find_map(|x|x.strip_prefix(&format!("{k}="))).unwrap_or(d).to_string();
 let list=|s:String|->Vec<f64>{s.split(',').map(|x|x.parse().unwrap()).collect()};
 let (fr,dxs,thr)=(list(get("frac","0.5,0.85")),list(get("dx","0")),get("thr","1").parse::<f64>().unwrap());let src=get("src","0")=="1";let sec:f64=get("sec","2").parse().unwrap();
 let mut jobs=vec![];for f in a.iter().filter(|x|x.ends_with(".json")){for &r in &fr{for &d in &dxs{jobs.push((f.clone(),r,d));}}}
 let next=std::sync::atomic::AtomicUsize::new(0);let out=std::sync::Mutex::new(vec![]);
 std::thread::scope(|s|{for _ in 0..6{s.spawn(||loop{let k=next.fetch_add(1,std::sync::atomic::Ordering::Relaxed);if k>=jobs.len(){break;}let j=&jobs[k];
  let c:EngineConfig=serde_json::from_str(&std::fs::read_to_string(&j.0).unwrap()).unwrap();
  let fs=48000.0;let dx=if j.2>0.0{j.2*1e-3}else{enginesim_core::engine::recommended_dx(&c)};
  let period=(120.0*fs/(j.1*c.operating.redline_rpm)).round() as usize;let rpm=120.0*fs/period as f64;
  let mut l=LiveSim::new(&c,fs,dx).unwrap();l.engine.ctl.throttle=thr;l.engine.ctl.imposed_rpm=Some(rpm);for _ in 0..(2.0*fs) as usize{l.sample();}
  let nc=((sec*fs) as usize/period).max(4);let n=nc*period;let mut x=vec![Vec::with_capacity(n);3];let (mut ll,mut rr,mut lr,mut pk)=(0.0,0.0,0.0,0.0f64);let t=std::time::Instant::now();
  for _ in 0..n{let (p,q)=l.sample();let r=l.sound.last;x[0].push(r.exhaust);x[1].push(r.intake);x[2].push(r.mechanical);let(p,q)=(p as f64,q as f64);ll+=p*p;rr+=q*q;lr+=p*q;pk=pk.max(p.abs()).max(q.abs());}
  let cost=t.elapsed().as_secs_f64()/(n as f64/fs);let db=|p:f64|10.0*(p.max(1e-9)/4e-10).log10();
  let mut s=format!("{} {:.0} dx{:.0} cell {} sc {:?} cout {:.3} | sortie eff {:.3} crete {:.1} dB corr {:.2}\n",j.0.rsplit('/').next().unwrap(),rpm,dx*1e3,l.engine.net.cell_count(),l.engine.net.substeps(),cost,((ll+rr)/2.0/n as f64).sqrt(),20.0*(pk/((ll+rr)/2.0/n as f64).sqrt()).log10(),lr/(ll*rr).sqrt());
  if get("c","0")=="1"{let kin=if c.displacement_m3()>1.6e-3{3.0/5.5}else{3.0/3.9};let g=[1.0,0.6*kin,0.35*kin];
   const AW:[f64;9]=[-26.2,-16.1,-8.6,-3.2,0.0,1.2,1.0,-1.1,-6.6];let da=|x:&[f64]|{let o=oct(x);(db(o.iter().sum()),db((0..9).map(|k|o[k]*10f64.powf(AW[k]/10.0)).sum()))};
   let y:Vec<Vec<f64>>=(0..3).map(|i|x[i].iter().map(|v|v*g[i]).collect()).collect();let h:Vec<f64>=(0..n).map(|k|y[0][k]+y[1][k]+y[2][k]).collect();
   let q:Vec<(f64,f64)>=y.iter().map(|v|da(v)).collect();let tot=da(&h);
   let mut m=vec![0.0;period];for k in 0..n{m[k%period]+=h[k]/nc as f64;}let per:f64=m.iter().map(|v|v*v).sum::<f64>()/period as f64;let all=h.iter().map(|v|v*v).sum::<f64>()/n as f64;
   let nf=c.cylinders.len();let mut fire=0.0;for o in 1..40{let w=2.0*PI*(o*nf) as f64/period as f64;let(mut a,mut b)=(0.0,0.0);for k in 0..period{a+=m[k]*(w*k as f64).cos();b+=m[k]*(w*k as f64).sin();}fire+=2.0*(a*a+b*b)/(period*period) as f64;}
   let o=oct(&h);let hi=db(o[5..].iter().sum());
   s=format!("{:16} {:5.0} dB(dBA) ech {:.0}({:.0}) adm {:.0}({:.0}) mec {:.0}({:.0}) total {:.0}({:.0}) | >1.4k {:.0} | allumage {:.0}% autres ordres {:.0}% alea {:.1}% | cr {:.1} corr {:.2}\n",j.0.rsplit('/').next().unwrap(),rpm,q[0].0,q[0].1,q[1].0,q[1].1,q[2].0,q[2].1,tot.0,tot.1,hi,100.0*fire/all,100.0*(per-fire)/all,100.0*(1.0-per/all),20.0*(pk/((ll+rr)/2.0/n as f64).sqrt()).log10(),lr/(ll*rr).sqrt());}
  if src{for (i,nm) in ["ech","adm","mec"].iter().enumerate(){let mut m=vec![0.0;period];for (k,v) in x[i].iter().enumerate(){m[k%period]+=v/nc as f64;}let per:Vec<f64>=(0..n).map(|k|m[k%period]).collect();let res:Vec<f64>=(0..n).map(|k|x[i][k]-per[k]).collect();
   let (a,b)=(oct(&per),oct(&res));s+=&format!("   {nm} {:5.1} dB ",db(x[i].iter().map(|v|v*v).sum::<f64>()/n as f64));for k in 0..9{s+=&format!(" {:.0}/{:.0}",db(a[k]),db(b[k]));}s+="\n";}}
  out.lock().unwrap().push((k,s));});}});
 let mut v=out.into_inner().unwrap();v.sort_by_key(|x|x.0);for x in v{print!("{}",x.1);}}
