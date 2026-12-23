//! A specimen of everything in the toolkit.
//!
//! `cargo run -p innards-ui --release --example gallery -- <outdir>` writes
//! PNGs; `… -- window` opens it to play with (⌘← and ⌘→ change the sheet);
//! `… -- bench` measures frame times.

mod bench;
mod controls;
mod fake;
mod foundations;
mod moments;
mod patch;
mod signal;
mod studio;

use std::path::{Path, PathBuf};

use innards_ui::widgets::*;
use innards_ui::*;

pub const W: u32 = 1440;
pub const H: u32 = 900;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Sheet {
    Foundations,
    Icons,
    Controls,
    Signal,
    Moments,
    Studio,
}

const SHEETS: [Sheet; 6] = [
    Sheet::Foundations,
    Sheet::Icons,
    Sheet::Controls,
    Sheet::Signal,
    Sheet::Moments,
    Sheet::Studio,
];

struct Gallery {
    sheet: Sheet,
    controls: controls::State,
    signal: signal::State,
    moments: moments::State,
    studio: studio::State,
}

impl Gallery {
    fn new(sheet: Sheet) -> Self {
        Self {
            sheet,
            controls: controls::State::default(),
            signal: signal::State::default(),
            moments: moments::State::default(),
            studio: studio::State::default(),
        }
    }
}

impl App for Gallery {
    fn frame(&mut self, ui: &mut Ui) {
        let w = ui.window();
        ui.p.film(w);
        let at = SHEETS.iter().position(|s| *s == self.sheet).unwrap_or(0);
        for (key, step) in [("cmd+left", SHEETS.len() - 1), ("cmd+right", 1)] {
            let name = if step == 1 {
                "Next sheet"
            } else {
                "Previous sheet"
            };
            if ui.command(Command::new(name).category("Gallery").shortcut(key)) {
                self.sheet = SHEETS[(at + step) % SHEETS.len()];
            }
        }
        match self.sheet {
            Sheet::Foundations => foundations::tokens(ui, w),
            Sheet::Icons => foundations::icons(ui, w),
            Sheet::Controls => controls::sheet(ui, w, &mut self.controls),
            Sheet::Signal => signal::sheet(ui, w, &mut self.signal),
            Sheet::Moments => moments::sheet(ui, w, &mut self.moments),
            Sheet::Studio => studio::sheet(ui, w, &mut self.studio),
        }
    }
}

/// Title of a sheet and the margins that all of them share.
pub fn page(ui: &mut Ui, r: Rect, number: &str, title: &str, note: &str) -> Rect {
    let mut inner = r.inset_xy(48.0, 40.0);
    let mut head = inner.take_top(28.0);
    let n = theme::number().size(theme::T_LARGE).color(theme::DYE);
    let w = ui.p.text_in(head, Align::Left, number, &n);
    head.take_left(w + 14.0);
    ui.p.text_in(head, Align::Left, title, &theme::large());
    ui.p.text_in(
        head,
        Align::Right,
        note,
        &theme::body().color(theme::BONE_DIM),
    );
    inner.take_top(28.0);
    inner
}

/// A titled block; returns the space below the title.
pub fn block(ui: &mut Ui, r: Rect, title: &str) -> Rect {
    let mut r = r;
    section(&mut ui.p, r.take_top(14.0), title);
    r.take_top(14.0);
    r
}

struct Shots {
    dir: PathBuf,
    only: Option<String>,
}

impl Shots {
    /// Play `script` on a fresh gallery and save what it looks like.
    fn take(
        &self,
        name: &str,
        sheet: Sheet,
        scale: f32,
        script: impl FnOnce(&mut Headless, &mut Gallery),
    ) -> anyhow::Result<()> {
        if self
            .only
            .as_ref()
            .is_some_and(|o| !name.contains(o.as_str()))
        {
            return Ok(());
        }
        let mut app = Gallery::new(sheet);
        let mut h = Headless::new(W, H, scale)?;
        h.frame(&mut app);
        script(&mut h, &mut app);
        let path = self.dir.join(format!("{name}.png"));
        h.screenshot(&path)?;
        println!("{}", path.display());
        Ok(())
    }
}

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let dir = args.next().unwrap_or_else(|| "gallery".into());
    if dir == "window" {
        let options = WindowOptions {
            title: "Gallery".into(),
            ..Default::default()
        };
        return run_window(&mut Gallery::new(Sheet::Studio), options);
    }
    if dir == "bench" {
        return bench::run();
    }
    std::fs::create_dir_all(Path::new(&dir))?;
    let shots = Shots {
        dir: dir.into(),
        only: args.next(),
    };
    let settle = |h: &mut Headless, app: &mut Gallery| {
        h.wait(700);
        h.frame(app);
    };
    shots.take("1-foundations", Sheet::Foundations, 2.0, settle)?;
    shots.take("2-icons", Sheet::Icons, 2.0, settle)?;
    shots.take("3-controls", Sheet::Controls, 2.0, settle)?;
    shots.take("4-signal", Sheet::Signal, 2.0, settle)?;
    shots.take("5-studio", Sheet::Studio, 2.0, settle)?;
    shots.take("5-studio-1x", Sheet::Studio, 1.0, settle)?;
    shots.take("5-moments-a", Sheet::Moments, 2.0, |h, app| {
        h.click_on("Material").wait(300);
        h.frame(app);
        let wood = h.find("Bone china").map_or(vec2(0.0, 0.0), |r| r.center());
        h.move_to(wood).wait(300);
        h.frame(app);
    })?;
    shots.take("5-moments-b", Sheet::Moments, 2.0, |h, app| {
        h.drag_hold((130.0, 480.0), (330.0, 560.0)).wait(200);
        h.frame(app);
    })?;
    shots.take("5-moments-c", Sheet::Moments, 2.0, |h, app| {
        let knob = h.find("Bright").map_or(vec2(0.0, 0.0), |r| r.center());
        h.move_to(knob).wait(50).type_text("1.2k").wait(300);
        h.frame(app);
    })?;
    shots.take("5-moments-d", Sheet::Moments, 2.0, |h, app| {
        h.click_on("File name")
            .key("end")
            .key("alt+shift+left")
            .wait(300);
        h.frame(app);
    })?;
    shots.take("6-menus", Sheet::Studio, 2.0, |h, app| {
        h.right_click((160.0, 270.0)).wait(200);
        h.frame(app);
        h.move_to((220.0, 340.0)).wait(400);
        h.frame(app);
        h.move_to((400.0, 365.0)).wait(400);
        h.frame(app);
    })?;
    shots.take("7-palette", Sheet::Studio, 2.0, |h, app| {
        h.key("cmd+k").wait(300).type_text("re").wait(400);
        h.frame(app);
    })?;
    shots.take("8-tooltip", Sheet::Studio, 2.0, |h, app| {
        h.key("cmd+l").wait(300).move_to((240.0, 655.0)).wait(1200);
        h.frame(app);
    })?;
    shots.take("9-modal", Sheet::Studio, 2.0, |h, app| {
        h.key("cmd+e").wait(500);
        h.frame(app);
    })?;
    for (name, ms) in [
        ("10-dive-a", 40),
        ("10-dive-b", 90),
        ("10-dive-c", 160),
        ("11-inside", 900),
    ] {
        shots.take(name, Sheet::Studio, 2.0, |h, app| {
            h.wait(600).double_click((300.0, 575.0)).wait(ms);
            h.frame(app);
        })?;
    }
    Ok(())
}
