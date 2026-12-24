use enginesim_core::{gas::*,network::*};use std::time::Instant;
fn main(){let nx:f64=20.0;for np in [4usize,12]{let pipes=(0..np).map(|_|PipeSpec{segments:vec![(nx,0.05,0.05)],from:0,to:1,throttle_from:None,throttle_to:None,absorption:0.0,t_wall:(800.0,800.0),k_loss:0.0}).collect();
let mut g=Graph::new(&GraphSpec{gamma:1.4,darcy:0.04,heat:1.6,pipes,nodes:vec![NodeSpec::Wall,NodeSpec::Wall]},0.05/(np as f64/4.0)*4.0,101325.0,800.0);
for p in &g.pipes{for i in 0..p.n{let d=3e3*(i as f64*0.1).sin();g.grid.set_cell(p.start+i,Prim{rho:0.44*(1.0+d/1e5/1.4),u:0.0,p:101325.0+d,yb:0.0,yf:0.0});}}g.sync();
let n:usize=g.pipes.iter().map(|p|p.n).sum();let mut best=1e9f64;for _ in 0..15{let t=Instant::now();for _ in 0..4000{g.step(1.0/48e3,&[]);}best=best.min(t.elapsed().as_secs_f64());}
println!("{np} conduits {n} cellules sc {} : {:.2} ns/cellule/sous-pas",g.substeps,best*1e9/4000.0/n as f64/g.substeps as f64);}}
