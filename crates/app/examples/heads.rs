//! Heads from all sides, to look at while changing them: heads OUT.png
use innards::parts::{bust::{self, Look}, head::Pose};
use innards_ui::{App, Headless, Ui, theme};

struct Sheet;
impl App for Sheet {
    fn frame(&mut self, ui: &mut Ui) {
        let r = ui.window();
        ui.p.film(r);
        let p = |jaw, tongue, lips, shut, level| Pose { jaw, tongue, lips, nose: 0.0, shut, level };
        let poses = [p(0.05, 0.3, 0.6, 1.0, 0.0), p(1.0, 0.2, 0.7, 0.0, 0.9), p(0.1, 1.0, 1.0, 0.0, 0.7), p(0.35, 0.1, 0.0, 0.0, 0.8)];
        for (i, pose) in poses.iter().enumerate() {
            for (j, turn) in [0.0, 0.35, -0.62, 1.0, 1.45].into_iter().enumerate() {
                let c = r.grid(5, 4, 8.0, i * 5 + j);
                let look = Look { turn, lift: 0.0, lids: if i == 3 { 0.0 } else { 0.85 }, brow: 0.3 };
                bust::draw(&mut ui.p, c, pose, &look, theme::hue([0.85, 0.55, 0.35, 0.05][i]), 0.4);
            }
        }
    }
}
fn main() -> anyhow::Result<()> {
    let out = std::env::args().nth(1).unwrap_or("heads.png".into());
    let mut h = Headless::new(1500, 1200, 1.4)?;
    h.wait(100).frame(&mut Sheet);
    let start = std::time::Instant::now();
    for _ in 0..200 {
        h.wait(17).frame(&mut Sheet);
    }
    println!("{:.3} ms a head", start.elapsed().as_secs_f64() * 1e3 / 200.0 / 20.0);
    h.screenshot(std::path::Path::new(&out))
}
