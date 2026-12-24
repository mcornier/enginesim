//! demo preset.json sortie.wav [rpm_max] : ralenti libre 2,5 s, 3000, 5500, 7500 (2 s), montee 4,5 s, lacher 2 s
use enginesim_core::{acoustics::*, config::EngineConfig};
use std::io::Write;
fn main(){let a:Vec<String>=std::env::args().collect();let c:EngineConfig=serde_json::from_str(&std::fs::read_to_string(&a[1]).unwrap()).unwrap();
 let top=a.get(3).and_then(|x|x.parse().ok()).unwrap_or(0.98*c.operating.limiter_rpm);let k=top/7840.0;let fs=48000.0;
 let mut l=LiveSim::new(&c,fs,enginesim_core::engine::recommended_dx(&c)).unwrap();
 l.engine.ctl.starter=true;for i in 0..(7.0*fs) as usize{l.sample();if l.engine.rpm_mean()>0.75*c.operating.idle_rpm&&i>12000{l.engine.ctl.starter=false;}}
 let mut pcm:Vec<u8>=vec![];let mut st=[(0.0f64,0.0f64,f64::MAX,0.0f64);6];
 for i in 0..(15.0*fs) as usize{let t=i as f64/fs;let e=&mut l.engine.ctl;
  let seg=if t<2.5{0}else if t<4.5{1}else if t<6.5{2}else if t<8.5{3}else if t<13.0{4}else{5};
  match seg{0=>{}, 1..=3=>{let g=[3000.0*k,5500.0*k,7500.0*k][seg-1];let p=if seg==1{c.operating.idle_rpm}else{[3000.0*k,5500.0*k][seg-2]};let f=((t-0.5-2.0*seg as f64)/0.25).min(1.0);e.throttle=1.0;e.imposed_rpm=Some(p+(g-p)*f);}
   4=>{let f=(t-8.5)/4.5;let lo=1500.0*k;let r=if f<0.06{7500.0*k+(lo-7500.0*k)*f/0.06}else{lo+(top-lo)*(f-0.06)/0.94};e.imposed_rpm=Some(r);} _=>{e.throttle=0.0;e.imposed_rpm=None;}}
  let (x,y)=l.sample();let s=&mut st[seg];s.0+=(x*x+y*y) as f64/2.0;s.1=s.1.max(x.abs().max(y.abs()) as f64);let r=l.engine.rpm_mean();s.2=s.2.min(r);s.3=s.3.max(r);
  for v in [x,y]{pcm.extend_from_slice(&((v*32767.0) as i16).to_le_bytes());}}
 let n=pcm.len() as u32;let mut h=b"RIFF".to_vec();h.extend((36+n).to_le_bytes());h.extend(b"WAVEfmt ");h.extend(16u32.to_le_bytes());h.extend(1u16.to_le_bytes());h.extend(2u16.to_le_bytes());h.extend(48000u32.to_le_bytes());h.extend(192000u32.to_le_bytes());h.extend(4u16.to_le_bytes());h.extend(16u16.to_le_bytes());h.extend(b"data");h.extend(n.to_le_bytes());
 let mut f=std::fs::File::create(&a[2]).unwrap();f.write_all(&h).unwrap();f.write_all(&pcm).unwrap();
 print!("{} def {}",a[2],l.faults);for (s,d) in st.iter().zip([2.5,2.0,2.0,2.0,4.5,2.0]){print!(" | eff {:.3} cr {:.2} [{:.0}-{:.0}]",(s.0/(d*fs)).sqrt(),s.1,s.2,s.3);}println!();}
