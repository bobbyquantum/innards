//! One demo song as a strip of developed film.

use innards_content::songs::Song;
use innards_ui::theme;
use innards_ui::widgets::progress;
use innards_ui::{Align, Icon, Rect, Ui, rect, vec2};

use super::minis::Minis;
use crate::parts::miniature::{self, Miniature, duration};

/// Height of a film of width `w`.
pub fn height(w: f32) -> f32 {
    EDGE + picture_h(w) + TEXT
}
const EDGE: f32 = 24.0;
const TEXT: f32 = 106.0;
/// Lines about the song.
const LINES: usize = 3;

fn picture_h(w: f32) -> f32 {
    (w * 0.34).round()
}

pub struct Film<'a> {
    pub song: &'a Song,
    pub number: usize,
    /// Under the pointer or chosen with the arrow keys, 0..1.
    pub lit: f32,
    /// Being opened.
    pub opening: bool,
    /// Another one is being opened, 0..1.
    pub faded: f32,
}

impl Film<'_> {
    pub fn draw(&self, ui: &mut Ui, r: Rect, minis: &Minis) {
        ui.name(self.song.title, r);
        let hue = theme::hue(self.song.hue);
        let hair = ui.p.hair();
        let lit = if self.opening { 1.0 } else { self.lit };
        ui.opacity(1.0 - 0.72 * self.faded, |ui| {
            let ground = theme::FILM.mix(hue.ink, 0.35 + 0.3 * lit).alpha(0.72);
            ui.p.frosted(r, theme::R_PLATE, ground, theme::EDGE);
            ui.p.with_glow(0.6 * lit, |p| p.stroke(r, theme::R_PLATE, hair.max(1.0), hue.base.alpha(0.8 * lit)));
            let mut inner = r;
            let edge = inner.take_top(EDGE);
            let picture = inner.take_top(picture_h(r.w));
            let mini = minis.get(self.song.id).map(|s| &s.mini);
            self.edge(ui, edge, mini);
            self.picture(ui, picture, minis, mini, lit);
            self.words(ui, inner, lit);
        });
    }

    /// What is printed along the margin.
    fn edge(&self, ui: &mut Ui, r: Rect, mini: Option<&Miniature>) {
        let hue = theme::hue(self.song.hue);
        let mut x = r.inset_xy(12.0, 0.0);
        let st = theme::engraved().color(theme::BONE_DIM);
        let w = ui.p.text_in(x, Align::Left, &format!("{:02}", self.number), &st.color(hue.base));
        x.take_left(w + 12.0);
        if let Some(m) = mini {
            let right = duration(m.seconds);
            let w = ui.p.text_in(x, Align::Right, &right, &st);
            x.take_right(w + 12.0);
            let tracks = m.hues.len();
            let text = format!("{}   {:.0} bpm   {tracks} tracks", m.key, m.bpm);
            ui.p.text_in(x, Align::Left, &text, &st);
        }
    }

    fn picture(&self, ui: &mut Ui, r: Rect, minis: &Minis, mini: Option<&Miniature>, lit: f32) {
        let hue = theme::hue(self.song.hue);
        ui.p.fill(r, 0.0, theme::FILM.alpha(0.72));
        let hair = ui.p.hair();
        for y in [r.y, r.bottom()] {
            ui.p.hline(r.x, r.right(), y, hair, theme::EDGE);
        }
        let inner = r.inset_xy(10.0, 6.0);
        let drawn = ui.clip(r, 0.0, |ui| minis.paint(ui, self.song.id, inner, 0.85 + 0.45 * lit));
        if self.opening {
            progress(ui, rect(r.x, r.bottom() - 2.0, r.w, 4.0), None, hue);
        }
        let Some(m) = mini.filter(|_| drawn) else {
            // Not developed yet: a pulse on an empty wire.
            if !self.opening {
                progress(ui, r.centered(r.w * 0.36, 4.0), None, theme::Hue { base: hue.dim, bright: hue.base, ..hue });
            }
            return;
        };
        if lit > 0.02 {
            self.scrub(ui, inner, m, lit);
        }
    }

    /// A playhead that follows the pointer, or runs by itself; the notes
    /// under it ignite.
    fn scrub(&self, ui: &mut Ui, r: Rect, m: &Miniature, lit: f32) {
        ui.request_redraw();
        let pointer = ui.pointer().filter(|p| !self.opening && r.inset_xy(-8.0, -5.0).contains(*p));
        let running = (ui.time() / 9.0).fract() as f32;
        let at = pointer.map_or(running, |p| ((p.x - r.x) / r.w).clamp(0.0, 1.0));
        let x = r.x + r.w * at;
        let lanes = m.hues.len().max(1) as f32;
        // The same places as in the picture.
        let lane = miniature::lane_height(m.hues.len());
        let k = r.h / miniature::H as f32;
        let top = r.center().y - lane * lanes * k / 2.0;
        let now = (at * 10_000.0) as i32;
        ui.clip(r, 0.0, |ui| {
            let trail = rect(x - 46.0, r.y, 46.0, r.h);
            let (clear, light) = (theme::BONE.alpha(0.0), theme::BONE.alpha(0.09 * lit));
            ui.p.fill(trail, 0.0, innards_ui::Paint::horizontal(clear, light));
            ui.p.with_glow(1.1 * lit, |p| {
                for s in &m.strips {
                    let hue = theme::hue(m.hues.get(s.lane as usize).copied().unwrap_or(0.0));
                    let y = top + (s.lane as f32 * lane) * k;
                    let pad = (lane * 0.14).min(5.0);
                    let room = lane - 2.0 * pad;
                    let thick = (room / 8.0).clamp(1.3, 3.0);
                    for (a, b, up, vel) in &s.notes {
                        let gone = now - *a as i32;
                        // Struck a moment ago, or still held.
                        if gone < 0 || (gone > 160 && now > *b as i32) {
                            continue;
                        }
                        let glow = (1.0 - gone as f32 / 400.0).max(0.35) * *vel as f32 / 255.0 * lit;
                        let ny = y + (pad + (room - thick) * (1.0 - *up as f32 / 255.0)) * k;
                        let w = ((*b - *a) as f32 / 10_000.0 * r.w).max(2.0);
                        let note = rect(r.x + *a as f32 / 10_000.0 * r.w, ny - 0.5, w, thick * k + 1.0);
                        p.fill(note, 0.5, hue.bright.alpha(glow));
                    }
                }
            });
            ui.p.with_glow(0.8, |p| p.vline(x, r.y, r.bottom(), 1.0, theme::BONE.alpha(0.85 * lit)));
        });
    }

    fn words(&self, ui: &mut Ui, r: Rect, lit: f32) {
        let hue = theme::hue(self.song.hue);
        let mut x = r.inset_xy(14.0, 0.0);
        x.skip_top(10.0);
        let mut line = x.take_top(22.0);
        // What a click does.
        let play = line.take_right(22.0).center();
        let ring = theme::BONE_FAINT.mix(hue.base, lit);
        ui.p.with_glow(0.8 * lit, |p| {
            p.ring(play, 10.0, 1.0, ring);
            p.icon(Icon::Play, play + vec2(0.5, 0.0), 10.0, theme::BONE_DIM.mix(hue.bright, lit));
        });
        line.take_right(8.0);
        let title = theme::title();
        let w = ui.p.text_in(line, Align::Left, self.song.title, &title);
        line.take_left(w + 10.0);
        let style = innards_song::proper_name(self.song.style);
        let (what, color) = if self.opening { ("Opening…", hue.base) } else { (&*style, theme::BONE_DIM) };
        if line.w > 50.0 {
            ui.p.text_in(line.translate(vec2(0.0, 1.5)), Align::Left, what, &theme::small().color(color));
        }
        x.skip_top(3.0);
        let st = theme::body().size(12.5).color(theme::BONE_DIM.mix(theme::BONE, 0.25 + 0.4 * lit));
        let lines = ui.p.wrap(self.song.blurb, &st, x.w);
        for (i, l) in lines.iter().take(LINES).enumerate() {
            let row = x.take_top(18.0);
            let more = i + 1 == LINES && lines.len() > LINES;
            let text = if more { ui.p.ellipsize(&format!("{l} {}", lines[LINES]), &st, x.w) } else { l.clone() };
            ui.p.text_in(row, Align::Left, &text, &st);
        }
    }
}
