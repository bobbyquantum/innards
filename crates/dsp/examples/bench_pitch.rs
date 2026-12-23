use innards_dsp::fft::Fft;
use std::time::Instant;
fn main(){
 for n in [1024usize,2048,4096]{
  let f=Fft::new(n);let mut re:Vec<f32>=(0..n).map(|i|(i as f32*0.1).sin()).collect();let mut im=vec![0.0;n];
  let mut best=1e9f64;
  for _ in 0..400{let t=Instant::now();f.forward(&mut re,&mut im);best=best.min(t.elapsed().as_secs_f64());for x in re.iter_mut().chain(im.iter_mut()){*x*=0.02}}
  println!("{n}: {:.1} us",best*1e6);
 }
}
