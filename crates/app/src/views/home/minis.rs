//! Makes the small pictures of songs, one after the other on a thread of
//! their own, and keeps them between runs.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use innards_host::{time::Instant, work::{self, Next}};
use innards_song::Project;
use innards_ui::{Color, Rect, TextureId, TextureKind, Ui, Waker, rect};

use crate::library::Library;
use crate::parts::miniature::{H, Miniature, W};

/// Where the library keeps them: key, stamp and picture of each song.
pub const FILE: &str = "pictures.txt";

type Make = Box<dyn FnOnce() -> Option<Miniature> + Send>;

struct Job {
    key: String,
    stamp: u64,
    make: Make,
}

struct Made {
    key: String,
    stamp: u64,
    mini: Option<(Miniature, Vec<u8>)>,
}

pub struct Shown {
    pub mini: Miniature,
    texture: TextureId,
    since: f64,
}

#[derive(Default)]
struct Queue {
    jobs: VecDeque<Job>,
    /// When the start screen was last visible; nobody wants pictures while
    /// music is being made.
    seen: Option<Instant>,
    running: bool,
}

#[derive(Default)]
pub struct Minis {
    queue: Arc<Mutex<Queue>>,
    news: Option<(Sender<Made>, Receiver<Made>)>,
    asked: HashSet<(String, u64)>,
    waiting: usize,
    done: HashMap<String, Shown>,
    /// What the songs call themselves, as far as that is known.
    names: HashMap<String, String>,
    /// From earlier runs: key → (stamp, picture).
    kept: Option<HashMap<String, (u64, String)>>,
}

impl Minis {
    /// Call every frame before the others.
    /// `free`: nothing more urgent is being done.
    pub fn update(&mut self, ui: &mut Ui, library: &Library, free: bool) {
        if let (true, Ok(mut q)) = (free, self.queue.lock()) {
            q.seen = Some(Instant::now());
        }
        if self.kept.is_none() {
            let text = library.read(FILE);
            let line = |l: &str| {
                let mut f = l.splitn(3, '\t');
                Some((f.next()?.to_string(), (f.next()?.parse().ok()?, f.next()?.to_string())))
            };
            self.kept = Some(text.lines().filter_map(line).collect());
        }
        let Some((_, rx)) = &self.news else { return };
        let mut fresh = false;
        for m in rx.try_iter().collect::<Vec<_>>() {
            self.waiting = self.waiting.saturating_sub(1);
            let Some((mini, picture)) = m.mini else { continue };
            let texture = ui.p.create_texture(W as u32, H as u32, TextureKind::Rgba);
            ui.p.update_texture(texture, [0, 0], [W as u32, H as u32], picture);
            if let Some(k) = &mut self.kept {
                let line = (m.stamp, mini.to_text());
                fresh |= k.insert(m.key.clone(), line.clone()) != Some(line);
            }
            self.names.insert(m.key.clone(), mini.name.clone());
            let shown = Shown { mini, texture, since: ui.time() };
            if let Some(old) = self.done.insert(m.key, shown) {
                ui.p.free_texture(old.texture);
            }
        }
        if let (true, Some(k)) = (fresh && self.waiting == 0, &self.kept) {
            let lines: Vec<String> = k.iter().map(|(k, (s, t))| format!("{k}\t{s}\t{t}")).collect();
            library.write(FILE, &lines.join("\n"));
        }
    }

    /// Ask for the picture of a song. `stamp` changes when the song does;
    /// `dir` is where it has to be read.
    pub fn want(&mut self, ui: &Ui, key: &str, stamp: u64, dir: Option<&Path>, make: impl FnOnce() -> Option<Project> + Send + 'static) {
        if !self.asked.insert((key.to_string(), stamp)) {
            return;
        }
        let kept = self.kept.as_ref().and_then(|k| k.get(key)).filter(|k| k.0 == stamp).map(|k| k.1.clone());
        let known = kept.as_deref().and_then(Miniature::from_text);
        if let Some(m) = &known {
            self.names.insert(key.into(), m.name.clone());
        }
        let (tx, _) = self.news.get_or_insert_with(channel);
        self.waiting += 1;
        let Ok(mut q) = self.queue.lock() else { return };
        // What only needs drawing goes first.
        match known {
            Some(mini) => q.jobs.push_front(Job { key: key.into(), stamp, make: Box::new(|| Some(mini)) }),
            None => {
                dir.into_iter().for_each(innards_host::fs::want);
                q.jobs.push_back(Job { key: key.into(), stamp, make: Box::new(|| Some(Miniature::of(&make()?))) });
            }
        }
        if !std::mem::replace(&mut q.running, true) {
            let (queue, tx, waker) = (self.queue.clone(), tx.clone(), ui.waker());
            work::repeat(move || make_one(&queue, &tx, &waker));
        }
    }

    /// The name in the song at `key`, if it has one.
    pub fn name(&self, key: &str) -> Option<&String> {
        self.names.get(key).filter(|n| !n.trim().is_empty())
    }

    pub fn get(&self, key: &str) -> Option<&Shown> {
        self.done.get(key)
    }
    pub fn is_idle(&self) -> bool {
        self.waiting == 0
    }

    /// Draw a picture if there is one; `light` 1 = as made, more = glowing.
    pub fn paint(&self, ui: &mut Ui, key: &str, r: Rect, light: f32) -> bool {
        let Some(s) = self.done.get(key) else { return false };
        let born = ui.time() - s.since;
        if born < 0.5 {
            ui.request_redraw();
        }
        let k = (born as f32 / 0.5).min(1.0);
        let uv = rect(0.0, 0.0, 1.0, 1.0);
        ui.p.image(s.texture, r, uv, 0.0, Color::WHITE.alpha(k * light.min(1.0)));
        if light > 1.0 {
            ui.p.with_additive(|p| p.image(s.texture, r, uv, 0.0, Color::WHITE.alpha(k * (light - 1.0))));
        }
        true
    }
}

fn make_one(queue: &Mutex<Queue>, tx: &Sender<Made>, waker: &Waker) -> Next {
    let Job { key, stamp, make } = {
        let Ok(mut q) = queue.lock() else { return Next::Never };
        if q.seen.is_some_and(|s| s.elapsed() > Duration::from_secs(2)) {
            return Next::After(Duration::from_millis(300));
        }
        let Some(j) = q.jobs.pop_front() else {
            q.running = false;
            return Next::Never;
        };
        j
    };
    let mini = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let m = make()?;
        let picture = m.picture();
        Some((m, picture))
    }));
    if tx.send(Made { key, stamp, mini: mini.ok().flatten() }).is_err() {
        return Next::Never;
    }
    waker.wake();
    Next::Now
}
