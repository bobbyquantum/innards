use innards_ui::*;
fn main() -> anyhow::Result<()> {
    let out = std::env::args().nth(1).unwrap_or("icons.png".into());
    let mut p = Painter::new()?;
    let (w, h) = (1200.0, 900.0);
    p.begin(vec2(w, h), 2.0);
    p.film(rect(0.0, 0.0, w, h));
    for (i, ic) in Icon::ALL.iter().enumerate() {
        let c = rect(10.0, 10.0, w - 20.0, h - 20.0).grid(12, 9, 4.0, i);
        p.icon(*ic, vec2(c.x + 34.0, c.y + 34.0), 48.0, theme::BONE);
        p.icon(*ic, vec2(c.x + 78.0, c.y + 34.0), 16.0, theme::BONE);
        p.text_in(
            rect(c.x, c.bottom() - 22.0, c.w, 14.0),
            Align::Center,
            ic.name(),
            &theme::small(),
        );
    }
    let mut o = Offscreen::new()?;
    let px = o.pixels(&mut p, (2400, 1800))?;
    gfx::write_png(std::path::Path::new(&out), &px, (2400, 1800))
}
