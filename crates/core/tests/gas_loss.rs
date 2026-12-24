//! Dissipation numerique d'une petite onde (300 Pa) dans un tube lisse : perte en dB pour 3 m.
//! Au-dessus de 2 kHz en maille grossiere, l'impulsion a trop peu d'energie : ne pas interpreter.
use enginesim_core::gas::*; use enginesim_core::network::*; use std::f64::consts::PI;
const P0:f64=101_325.0; const FS:f64=48_000.0;
fn run(dx:f64,darcy:f64,heat:f64,t0:f64)->Vec<f64>{
  let p=PipeSpec{segments:vec![(9.0,0.05,0.05)],from:0,to:1,throttle_from:None,throttle_to:None,absorption:0.0,t_wall:(t0,t0),k_loss:0.0};
  let mut g=Graph::new(&GraphSpec{gamma:1.4,darcy,heat,pipes:vec![p],nodes:vec![NodeSpec::Wall,NodeSpec::Wall]},dx,P0,t0);
  let (s,n)=(g.pipes[0].start,g.pipes[0].n);let h=g.pipes[0].dx;let c=(1.4*R_GAS*t0).sqrt();let r0=P0/(R_GAS*t0);
  for i in 0..n{let x=(i as f64+0.5)*h-1.5;let dp=300.0*(-(x/0.06f64).powi(2)).exp();
    g.grid.set_cell(s+i,Prim{rho:r0*(1.0+dp/P0).powf(1.0/1.4),u:dp/(r0*c),p:P0+dp,yb:0.0,yf:0.0});}
  g.sync();let (a,b)=(s+(2.5/h) as usize,s+(5.5/h) as usize);let d=(b-a) as f64*h;
  let (mut ya,mut yb)=(vec![],vec![]);for _ in 0..(6.0/c*FS) as usize{g.step(1.0/FS,&[]);ya.push(g.grid.cell(a).p-P0);yb.push(g.grid.cell(b).p-P0);}
  let m=|y:&[f64],f:f64|{let (mut r,mut i)=(0.0,0.0);for (k,v) in y.iter().enumerate(){let w=2.0*PI*f*k as f64/FS;r+=v*w.cos();i+=v*w.sin();}(r*r+i*i).sqrt()};
  [250.0,500.0,1000.0,1500.0,2000.0,3000.0].iter().map(|&f|20.0*(m(&yb,f)/m(&ya,f)).log10()*3.0/d).collect()}
#[test]
fn numerical_loss_is_small() {
    for t0 in [300.0, 800.0] {
        println!("T={t0} K, dB pour 3 m, a 250 500 1000 1500 2000 3000 Hz");
        for (d, h, l) in [(0.0, 0.0, "schema seul"), (0.040, 1.6, "avec parois")] {
            for dx in [0.005, 0.010, 0.020, 0.025, 0.030, 0.050] {
                let v = run(dx, d, h, t0);
                println!("{l} {:>3.0} mm {}", dx * 1e3, v.iter().map(|x| format!("{x:7.1}")).collect::<Vec<_>>().join(" "));
                if t0 == 800.0 && dx <= 0.025 { assert!(v[4] > -1.0, "{l}, {dx} m : {:.1} dB a 2 kHz", v[4]); }
            }
        }
    }
}
