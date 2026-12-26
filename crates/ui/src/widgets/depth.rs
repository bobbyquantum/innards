//! Moving between depths: the dive transition, the depth rail, breadcrumbs.

use crate::geom::{Rect, Transform, ease_out_expo, lerp, rect, smoothstep, vec2};
use crate::gfx::{Align, Icon};
use crate::theme::{self, Hue};
use crate::ui::{Cursor, Response, Sense, Tip, Ui};

/// Seconds a dive takes.
const DIVE_SECONDS: f64 = 0.32;

/// One moment of the zoom from a thing's rectangle to the full stage.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dive {
    /// The thing, as it lies in the outer view.
    pub from: Rect,
    /// The stage.
    pub to: Rect,
    /// 0 = outside, 1 = inside.
    pub t: f32,
}

impl Dive {
    /// The child's rectangle right now.
    pub fn rect(&self) -> Rect {
        self.from.lerp(self.to, self.t)
    }
    /// Maps the inner view, laid out on the full stage.
    pub fn child(&self) -> Transform {
        Transform::map_rect(self.to, self.rect())
    }
    /// Maps the outer view, which is zoomed past.
    pub fn parent(&self) -> Transform {
        Transform::map_rect(self.from, self.rect())
    }
    pub fn child_opacity(&self) -> f32 {
        smoothstep(0.0, 0.4, self.t)
    }
    pub fn parent_opacity(&self) -> f32 {
        1.0 - smoothstep(0.35, 0.95, self.t)
    }

    /// Draw both views, each as if it had the whole stage. Neither reacts
    /// while moving. Give each view the same [`Ui::scope`] here as when it is
    /// shown alone, or its scroll positions and animations start afresh.
    pub fn show(&self, ui: &mut Ui, outer: impl FnOnce(&mut Ui), inner: impl FnOnce(&mut Ui)) {
        ui.inert(|ui| {
            ui.clip(self.to, 0.0, |ui| {
                ui.transform(self.parent(), |ui| {
                    ui.opacity(self.parent_opacity(), outer);
                });
                let radius = lerp(theme::R_PLATE, 0.0, self.t);
                ui.clip(self.rect(), radius, |ui| {
                    ui.opacity(self.child_opacity(), |ui| {
                        ui.p.film(self.rect());
                        ui.transform(self.child(), inner);
                    });
                });
            });
        });
    }
}

/// Runs dives. Keep one next to the path of what is open:
///
/// ```no_run
/// # use innards_ui::*;
/// # use innards_ui::widgets::*;
/// # struct Level;
/// # struct Studio { path: Vec<Level>, diver: Diver }
/// # impl Studio {
/// # fn draw(&mut self, ui: &mut Ui, stage: Rect, depth: usize) {}
/// // To go in:   self.path.push(level); self.diver.dive(item_rect);
/// // To go out:  self.diver.surface();
/// fn frame(&mut self, ui: &mut Ui, stage: Rect) {
///     let depth = self.path.len();
///     match self.diver.update(ui, stage) {
///         // Moving: `depth` is the inner view in both directions.
///         Some(d) => d.show(ui, |_ui| { /* draw depth - 1 */ }, |_ui| { /* draw depth */ }),
///         None => self.draw(ui, stage, depth),
///     }
///     if self.diver.surfaced() {
///         self.path.pop(); // the way out is done
///     }
/// }
/// # }
/// ```
#[derive(Clone, Debug, Default)]
pub struct Diver {
    /// Where we came from, outermost first.
    from: Vec<Rect>,
    /// Going in (true) or out, since when.
    moving: Option<(bool, Option<f64>)>,
    surfaced: bool,
}

impl Diver {
    /// Go into the thing shown at `from` (window coordinates).
    pub fn dive(&mut self, from: Rect) {
        self.from.push(from);
        self.moving = Some((true, None));
    }
    /// Go back out. When done, [`Diver::surfaced`] is true for one frame.
    pub fn surface(&mut self) {
        if !self.from.is_empty() && !self.is_moving() {
            self.moving = Some((false, None));
        }
    }
    pub fn is_moving(&self) -> bool {
        self.moving.is_some()
    }
    pub fn surfaced(&self) -> bool {
        self.surfaced
    }
    /// Jump to a depth without a transition (0 = outermost).
    pub fn jump(&mut self, depth: usize) {
        self.from.truncate(depth);
        self.moving = None;
    }

    /// The transition to draw now, if any. Call once per frame.
    pub fn update(&mut self, ui: &mut Ui, stage: Rect) -> Option<Dive> {
        self.surfaced = false;
        let (inward, since) = self.moving?;
        let now = ui.time();
        let since = since.unwrap_or(now);
        self.moving = Some((inward, Some(since)));
        ui.request_redraw();
        let from = *self.from.last()?;
        let done = ((now - since) / DIVE_SECONDS) as f32;
        if done >= 1.0 {
            self.moving = None;
            if inward {
                return None;
            }
            self.from.pop();
            self.surfaced = true;
        }
        let e = ease_out_expo(done);
        let t = if inward { e } else { 1.0 - e };
        Some(Dive { from, to: stage, t })
    }
}

/// One entry of the [`depth_rail`].
#[derive(Clone, Copy, Debug)]
pub struct Depth<'a> {
    pub label: &'a str,
    pub hue: Hue,
    pub icon: Icon,
}

/// Width of the [`depth_rail`].
pub const RAIL_W: f32 = 56.0;

/// Height of the picture on a tile, and of a line of its name.
const H: f32 = 28.0;
const LINE: f32 = 12.0;

/// Height of a [`rail_tile`] with its name.
pub const TILE_H: f32 = H + 4.0 + LINE;

/// What the [`depth_rail`] tells.
pub struct Rail {
    /// The depth that was clicked.
    pub picked: Option<usize>,
    /// Each level, and where its picture is.
    pub tiles: Vec<(Response, Rect)>,
    /// Below here is room for other things.
    pub end: f32,
}

/// One more tile like those of the [`depth_rail`], with its name in one line:
/// `r` is as wide as the rail and [`TILE_H`] high. Returns where the picture is.
pub fn rail_tile(
    ui: &mut Ui,
    resp: &Response,
    r: Rect,
    l: &Depth,
    here: bool,
    thumb: impl FnMut(&mut Ui, Rect) -> bool,
) -> Rect {
    let box_ = rect(r.center().x - 20.0, r.y, 40.0, H);
    let tiny = theme::small().size(theme::T_TINY);
    let name = ui.p.ellipsize(l.label, &tiny, r.w - 2.0);
    tile(ui, resp, box_, l, here, &[name], thumb);
    if resp.hovered {
        ui.set_cursor(Cursor::Pointer);
    }
    box_
}

fn tile(
    ui: &mut Ui,
    resp: &Response,
    box_: Rect,
    l: &Depth,
    here: bool,
    name: &[String],
    mut thumb: impl FnMut(&mut Ui, Rect) -> bool,
) {
    let id = resp.id;
    let hair = ui.p.hair();
    let hover = ui.animate_bool(id.with("hover"), resp.hovered);
    let born = ui.animate_with(id.with("born"), 0.0, 1.0, 26.0);
    ui.opacity(born, |ui| {
        let edge = if here {
            l.hue.base
        } else {
            theme::BONE_FAINT.mix(theme::BONE_DIM, hover)
        };
        ui.p.fill(box_, theme::R_CONTROL, theme::FILM);
        let fill = if here {
            l.hue.base.alpha(0.12)
        } else {
            theme::PLATE.alpha(0.9)
        };
        ui.p.plate(box_, theme::R_CONTROL, fill, hair.max(0.75), edge);
        let drawn = ui.clip(box_.inset(1.0), theme::R_CONTROL, |ui| {
            ui.inert(|ui| ui.scope(("thumb", id), |ui| thumb(ui, box_.inset(2.0))))
        });
        let c = if here {
            l.hue.base
        } else {
            theme::BONE_DIM.mix(theme::BONE, hover)
        };
        if !drawn {
            ui.p.icon(l.icon, box_.center(), 16.0, c);
        }
        let text = theme::small().size(theme::T_TINY).color(if here { theme::BONE } else { c });
        for (k, name) in name.iter().enumerate() {
            let y = box_.bottom() + 4.0 + LINE * k as f32;
            let line = rect(box_.center().x - RAIL_W * 0.5 + 1.0, y, RAIL_W - 2.0, LINE);
            ui.p.fill(line, 0.0, theme::FILM.alpha(0.85));
            ui.p.text_in(line, Align::Center, name, &text);
        }
    });
}

/// Where you are, from the song at the top down to the current depth: a
/// stack of thumbnails on a wire. `here` is the level one is at; levels below
/// it are a way back in. `thumb` may draw a tiny picture into the
/// given rectangle; return false to show the icon.
pub fn depth_rail(
    ui: &mut Ui,
    r: Rect,
    levels: &[Depth],
    here: usize,
    mut thumb: impl FnMut(&mut Ui, usize, Rect) -> bool,
) -> Rail {
    const STEP: f32 = 58.0;
    let mut rail = Rail { picked: None, tiles: Vec::with_capacity(levels.len()), end: r.y };
    let cx = r.center().x;
    let last = levels.len().saturating_sub(1);
    // Longer names go on in a second line.
    let tiny = theme::small().size(theme::T_TINY);
    let names: Vec<Vec<String>> = levels
        .iter()
        .map(|l| {
            let lines = ui.p.wrap(l.label, &tiny, r.w - 2.0);
            let rest = lines[1..].join(" ");
            lines.into_iter().take(1).chain((!rest.is_empty()).then_some(rest)).collect()
        })
        .collect();
    let mut tops = Vec::with_capacity(levels.len() + 1);
    let mut y = r.y;
    for n in &names {
        tops.push(y);
        y += STEP + LINE * (n.len() - 1) as f32;
    }
    tops.push(y);
    let end = tops[last];
    ui.p.vline(
        cx,
        r.y + H,
        end.max(r.y + H),
        1.0,
        theme::BONE_FAINT.alpha(0.7),
    );
    rail.end = y;
    for (i, l) in levels.iter().enumerate() {
        let id = ui.id(("rail", i));
        let below = i > here;
        let here = i == here;
        let box_ = rect(cx - 20.0, tops[i], 40.0, H);
        let hit = rect(r.x, box_.y, r.w, tops[i + 1] - box_.y - 6.0);
        let resp = ui.interact(id, hit, Sense::CLICK | Sense::TAB);
        ui.name(&format!("depth {}", l.label), hit);
        tile(ui, &resp, box_, l, here, &names[i], |ui, r| thumb(ui, i, r));
        rail.tiles.push((resp, box_));
        if here {
            continue;
        }
        if resp.hovered {
            ui.set_cursor(Cursor::Pointer);
        }
        ui.tooltip(&resp, || Tip::new(l.label).text(if below { "Go back in." } else { "Go back up to here." }));
        if resp.clicked || ui.activated(&resp) {
            rail.picked = Some(i);
        }
    }
    rail
}

/// The path as text: `Song › Bass › Filter`. Returns the clicked index.
pub fn breadcrumbs(ui: &mut Ui, r: Rect, path: &[&str]) -> Option<usize> {
    let mut x = r.x;
    let mut picked = None;
    for (i, s) in path.iter().enumerate() {
        let last = i + 1 == path.len();
        let st = if last {
            theme::strong()
        } else {
            theme::body().color(theme::BONE_DIM)
        };
        let w = ui.p.text_width(s, &st);
        let cell = rect(x - 4.0, r.y, w + 8.0, r.h);
        let resp = ui.interact(ui.id(("crumb", i)), cell, Sense::CLICK);
        let c = ui.hover_mix(&resp, st.color, theme::BONE);
        ui.p.text_in(rect(x, r.y, w + 1.0, r.h), Align::Left, s, &st.color(c));
        x += w;
        if !last {
            if resp.hovered {
                ui.set_cursor(Cursor::Pointer);
            }
            if resp.clicked {
                picked = Some(i);
            }
            let at = vec2(x + 10.0, r.center().y);
            ui.p.icon(Icon::ChevronRight, at, 11.0, theme::BONE_FAINT);
            x += 20.0;
        }
    }
    picked
}

/// Draw `f` faintly under what follows, as the insides of a device seen
/// through its faceplate.
pub fn beneath(ui: &mut Ui, r: Rect, opacity: f32, f: impl FnOnce(&mut Ui)) {
    ui.inert(|ui| ui.clip(r, theme::R_PLATE, |ui| ui.opacity(opacity, f)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dive_starts_on_the_item_and_ends_on_the_stage() {
        let from = rect(300.0, 200.0, 160.0, 90.0);
        let to = rect(0.0, 0.0, 1600.0, 900.0);
        let close = |a: Rect, b: Rect| {
            let d = (a.min() - b.min()).len() + (a.max() - b.max()).len();
            assert!(d < 1e-2, "{a:?} {b:?}");
        };
        let start = Dive { from, to, t: 0.0 };
        close(start.child().apply_rect(to), from);
        close(start.parent().apply_rect(from), from);
        let end = Dive { from, to, t: 1.0 };
        close(end.child().apply_rect(to), to);
        close(end.parent().apply_rect(from), to);
        assert_eq!((start.child_opacity(), end.parent_opacity()), (0.0, 0.0));
    }
}
