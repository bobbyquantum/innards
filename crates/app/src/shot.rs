//! `innards shot`: pictures of the interface without a window.

use std::path::Path;

use anyhow::{Context, Result, anyhow, bail};
use innards_engine::{NodeKind, Prim, patch_at};
use innards_song::Tick;
use innards_ui::{App, Event, Headless, Mods, MouseButton, Shortcut, Touch, Vec2, vec2};

use crate::cli::load_song;
use crate::desk::{Desk, Dock, Place};
use crate::shell::Shell;

pub const HELP: &str = "\
innards shot PLACE OUT.png [options]

  PLACE   home | song | show | mixer | clip[:CLIP] | track[:TRACK] | sample:NAME
          patch[:TRACK/SUB/SUB…]     wiring of a track's instrument
          fx:TRACK/N[/SUB…]          wiring of its Nth effect (from 1)
          zones[:TRACK]              sounds on the keys of a track's sampler
          circuit[:TRACK/…/NODE]     a circuit; without a path the first one found
  --demo ID or --song FILE           what to open (default: a small test song)
  --size WxH                         default 1440x900, drawn at double resolution
  --at BAR                           where to play from (default 1)
  --seconds S                        how long to play before the picture (default 1.5)
  --dock devices|clip|mixer|none     dock under the arrangement
  --browser                          with the browser open
  --track NAME                       select this track
  --stand-ins N                      N made-up demo songs on the start screen
  --recent N                         and N made-up recent songs
  --pointer X,Y                      where the pointer is
  --browser-width N                  220 to 520
  --first-steps                      with the notes for beginners
  --news                             as after an update
  --touch                            as on a screen made for fingers
  --do ACTION                        something to do before the picture; repeatable
  --script FILE                      one action per line, # for remarks

  ACTIONS (X,Y does for a NAME)
          click:NAME double:NAME right:NAME hover:NAME
          drag:NAME>NAME (stays held) release swipe:NAME>NAME (lets go)
          scroll:NAME>DX,DY pinch:NAME>FACTOR mods:cmd+shift (held until mods:)
          key:cmd+k down:a up:a type:TEXT wait:SECONDS size:WxH
          tap:NAME taps:NAME (two) hold:NAME (long press)
          finger:NAME>NAME pull:NAME>NAME (rests first) pulling:NAME>NAME
                                      (stays held) lift
          drop:FILE>NAME              files from outside
          answer:PATH                 what the next file panel will say
          cc:NUMBER>VALUE,VALUE…      turn a knob of a MIDI controller
          shot:FILE.png               a picture now
          names[:PART] state          what is there to click; where we are
";

struct Options {
    song: Option<String>,
    size: (u32, u32),
    bar: f64,
    seconds: f32,
    dock: String,
    browser: bool,
    browser_w: f32,
    track: Option<String>,
    stand_ins: usize,
    recent: usize,
    pointer: Option<(f32, f32)>,
    actions: Vec<String>,
    first_steps: bool,
    news: bool,
    touch: bool,
}

pub fn command(args: &[String]) -> Result<()> {
    if args.len() < 2 || args[0].starts_with("--") {
        print!("{HELP}");
        return Ok(());
    }
    let mut o = Options {
        song: None,
        size: (1440, 900),
        bar: 1.0,
        seconds: 1.5,
        dock: "devices".into(),
        browser: false,
        browser_w: 300.0,
        track: None,
        stand_ins: 0,
        recent: 0,
        pointer: None,
        actions: Vec::new(),
        first_steps: false,
        news: false,
        touch: false,
    };
    let mut it = args[2..].iter();
    while let Some(a) = it.next() {
        let mut value = || it.next().cloned().with_context(|| format!("{a} needs a value"));
        match a.as_str() {
            "--demo" | "--song" => o.song = Some(value()?),
            "--size" => {
                let v = value()?;
                let (w, h) = v.split_once('x').context("size is WxH")?;
                o.size = (w.parse()?, h.parse()?);
            }
            "--at" => o.bar = value()?.parse()?,
            "--seconds" => o.seconds = value()?.parse()?,
            "--dock" => o.dock = value()?,
            "--browser" => o.browser = true,
            "--stand-ins" => o.stand_ins = value()?.parse()?,
            "--recent" => o.recent = value()?.parse()?,
            "--first-steps" => o.first_steps = true,
            "--news" => o.news = true,
            "--touch" => o.touch = true,
            "--do" => o.actions.push(value()?),
            "--script" => {
                let text = std::fs::read_to_string(value()?)?;
                let lines = text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#'));
                o.actions.extend(lines.map(String::from));
            }
            "--pointer" => {
                let v = value()?;
                let (x, y) = v.split_once(',').context("a pointer is X,Y")?;
                o.pointer = Some((x.parse()?, y.parse()?));
            }
            "--browser-width" => o.browser_w = value()?.parse()?,
            "--track" => o.track = Some(value()?),
            _ => bail!("unknown option {a}"),
        }
    }
    let mut shell = Shell::new(open(&args[0], &o)?);
    shell.desk.plugin.look();
    shell.desk.look_at_endings();
    if args[0] == "show" {
        shell.show.open();
    }
    shell.dock_open = o.dock != "none";
    shell.browser_open = o.browser;
    shell.browser_w = o.browser_w;
    if o.first_steps {
        shell.steps.again(&shell.desk.library);
    }
    if o.news {
        shell.desk.news.again();
    }
    if o.stand_ins > 0 {
        shell.show_demos(crate::fixture::demos(o.stand_ins));
    }
    if o.recent > 0 {
        let dir = std::env::temp_dir().join("innards-stand-ins");
        let _ = std::fs::remove_dir_all(&dir);
        shell.desk.library = crate::fixture::library(&dir, o.recent);
    }
    let mut view = Headless::new(o.size.0, o.size.1, 2.0)?;
    if o.touch {
        view.event(Event::Fingers(true));
    }
    if let Some((x, y)) = o.pointer {
        view.event(Event::PointerMoved(vec2(x, y)));
    }
    run(&mut shell, &mut view, o.seconds.max(0.5));
    for a in &o.actions {
        let pause = act(&mut shell, &mut view, a).with_context(|| format!("in `{a}`"))?;
        run(&mut shell, &mut view, pause);
    }
    view.screenshot(Path::new(&args[1]))
}

/// Something with a name, or a point given as X,Y.
fn spot(view: &Headless, what: &str) -> Result<Vec2> {
    let point = || {
        let (x, y) = what.split_once(',')?;
        Some(vec2(x.parse().ok()?, y.parse().ok()?))
    };
    let at = view.find(what).map(|r| r.center()).or_else(point);
    at.with_context(|| format!("there is no `{what}`"))
}

/// `NAME>NAME`
fn way(view: &Headless, what: &str) -> Result<(Vec2, Vec2)> {
    let (from, to) = what.split_once('>').context("this needs FROM>TO")?;
    Ok((spot(view, from)?, spot(view, to)?))
}

/// Modifiers as in a shortcut, without a key.
fn mods(text: &str) -> Result<Mods> {
    match text {
        "" => Ok(Mods::NONE),
        t => Shortcut::parse(&format!("{t}+a")).map(|s| s.mods).context("unknown modifier"),
    }
}

/// One thing a user might do. Returns the seconds to let pass after it.
fn act(shell: &mut Shell, view: &mut Headless, what: &str) -> Result<f32> {
    let (verb, rest) = what.split_once(':').unwrap_or((what, ""));
    match verb {
        "click" => drop(view.click(spot(view, rest)?)),
        "double" => drop(view.double_click(spot(view, rest)?)),
        "right" => drop(view.right_click(spot(view, rest)?)),
        "hover" => drop(view.move_to(spot(view, rest)?)),
        "key" => drop(view.key(rest)),
        "down" | "up" => {
            let key = Shortcut::parse(rest).context("unknown key")?.key;
            view.key_event(key, verb == "down", Mods::NONE);
            return Ok(0.1);
        }
        "mods" => drop(view.mods(mods(rest)?)),
        "type" => drop(view.type_text(rest)),
        "drag" | "swipe" => {
            let (from, to) = way(view, rest)?;
            view.drag_hold(from, to);
            if verb == "swipe" {
                view.release(MouseButton::Primary);
            }
        }
        "tap" => drop(view.tap(spot(view, rest)?)),
        "taps" => drop(view.double_tap(spot(view, rest)?)),
        "hold" => drop(view.long_press(spot(view, rest)?)),
        "finger" | "pull" | "pulling" => {
            let (from, to) = way(view, rest)?;
            view.swipe_hold(from, to, verb != "finger");
            if verb != "pulling" {
                view.finger(0, Touch::Up, to);
            }
        }
        "lift" => drop(view.finger(0, Touch::Up, Vec2::ZERO)),
        "release" => drop(view.release(MouseButton::Primary)),
        "scroll" => {
            let (at, by) = rest.split_once('>').context("scroll:NAME>DX,DY")?;
            let (at, by) = (spot(view, at)?, spot(view, by)?);
            view.move_to(at).scroll(by.x, by.y);
        }
        "pinch" => {
            let (at, by) = rest.split_once('>').context("pinch:NAME>FACTOR")?;
            view.move_to(spot(view, at)?).pinch(by.parse()?);
        }
        "wait" => return Ok(rest.parse()?),
        "size" => {
            let (w, h) = rest.split_once('x').context("size is WxH")?;
            view.resize(w.parse()?, h.parse()?);
        }
        "drop" => {
            let (file, at) = rest.split_once('>').context("drop:FILE>NAME")?;
            view.move_to(spot(view, at)?).event(Event::FilesDropped(vec![file.into()]));
        }
        "answer" => shell.answer(rest.into()),
        "cc" => {
            let (number, values) = rest.split_once('>').context("cc:NUMBER>VALUE,VALUE…")?;
            for v in values.split(',') {
                shell.desk.pretend_turn(number.parse()?, v.parse()?);
                shell.desk.run(1.0 / 60.0);
                view.frame(shell as &mut dyn App);
            }
        }
        "shot" => {
            view.screenshot(Path::new(rest))?;
            return Ok(0.0);
        }
        "names" => {
            let mut names: Vec<_> = view.names().map(|(n, r)| (n.to_string(), r.center())).collect();
            names.sort_by(|a, b| a.0.cmp(&b.0));
            for (n, at) in names.into_iter().filter(|n| n.0.to_lowercase().contains(&rest.to_lowercase())) {
                println!("{n}  @{:.0},{:.0}", at.x, at.y);
            }
            return Ok(0.0);
        }
        "state" => {
            println!("{}", shell.state());
            return Ok(0.0);
        }
        _ => bail!("unknown action {verb}"),
    }
    Ok(0.5)
}

/// Let the interface run for a while with sound.
fn run(shell: &mut Shell, view: &mut Headless, seconds: f32) {
    let frames = (seconds * 60.0) as usize;
    for _ in 0..frames {
        shell.desk.run(1.0 / 60.0);
        view.frame(shell as &mut dyn App);
    }
    // Pictures of songs, opening and exporting happen in the background.
    while !shell.settled() || shell.desk.opening().is_some() || shell.desk.exporting().is_some() || shell.desk.hearing().is_some() {
        std::thread::sleep(std::time::Duration::from_millis(10));
        view.frame(shell as &mut dyn App);
    }
    for _ in 0..frames / 2 {
        shell.desk.run(1.0 / 60.0);
        view.frame(shell as &mut dyn App);
    }
}

fn open(place: &str, o: &Options) -> Result<Desk> {
    let mut desk = Desk::offline();
    let (kind, rest) = place.split_once(':').unwrap_or((place, ""));
    if kind == "home" {
        return Ok(desk);
    }
    let song = match &o.song {
        Some(s) => load_song(s)?,
        None => crate::fixture::song(),
    };
    desk.open(song, None);
    let named = |desk: &Desk, name: &str| -> Result<u64> {
        let t = desk.p.all_tracks().find(|t| t.name.eq_ignore_ascii_case(name));
        t.map(|t| t.id).with_context(|| format!("no track `{name}`"))
    };
    if let Some(t) = &o.track {
        let t = named(&desk, t)?;
        desk.select_track(t);
    }
    desk.dock = match o.dock.as_str() {
        "clip" => Dock::Clip,
        "mixer" => Dock::Mixer,
        _ => Dock::Devices,
    };
    let selected = desk.sel.track.context("the song has no tracks")?;
    let first_clip = desk.p.track(selected).and_then(|t| t.clips.first()).map(|c| c.id);
    desk.sel.clips = first_clip.into_iter().collect();
    let mut way = rest.split('/').filter(|s| !s.is_empty());
    let places = match kind {
        "song" | "show" => vec![],
        "mixer" => vec![Place::Mixer],
        "clip" => {
            let id = match way.next() {
                Some(name) => {
                    let mut all = desk.p.tracks.iter().flat_map(|t| &t.clips);
                    all.find(|c| c.name.eq_ignore_ascii_case(name)).map(|c| c.id)
                }
                None => first_clip,
            };
            vec![Place::Clip(id.context("no such clip")?)]
        }
        "track" => vec![Place::Track(way.next().map_or(Ok(selected), |t| named(&desk, t))?)],
        "sample" => vec![Place::Sample(rest.into())],
        "zones" => {
            let track = way.next().map_or(Ok(selected), |t| named(&desk, t))?;
            let device = desk.p.track(track).and_then(|t| t.instrument.as_ref()).context("no instrument on this track")?;
            let s = crate::parts::zones::Sampler::in_device(&desk.p, device.id).context("no sampler in it")?;
            vec![crate::views::zones::place(&s)]
        }
        "patch" | "fx" | "circuit" => {
            let track = way.next().map_or(Ok(selected), |t| named(&desk, t))?;
            device_places(&desk, kind, track, way.map(str::to_string).collect())?
        }
        _ => bail!("unknown place `{kind}`; see `innards shot --help`"),
    };
    desk.go(places);
    desk.locate(((o.bar - 1.0) * desk.p.bar() as f64) as Tick);
    desk.toggle_play();
    Ok(desk)
}

/// Places inside a device, one for each level.
fn device_places(desk: &Desk, kind: &str, track: u64, mut way: Vec<String>) -> Result<Vec<Place>> {
    let t = desk.p.track(track).context("no such track")?;
    if kind == "circuit" && way.is_empty() {
        return first_circuit(desk).context("no circuit in this song");
    }
    let device = if kind == "fx" {
        let n: usize = if way.is_empty() { 1 } else { way.remove(0).parse()? };
        t.inserts.get(n.max(1) - 1).context("no such effect")?
    } else {
        t.instrument.as_ref().or(t.inserts.first()).context("no device on this track")?
    };
    let mut places = vec![Place::Patch { device: device.id, path: vec![] }];
    let mut path = Vec::new();
    for name in way {
        let p = patch_at(&device.patch, &path).context("bad path")?;
        let n = p.nodes.iter().find(|n| n.label == name).ok_or_else(|| {
            let all: Vec<_> = p.nodes.iter().map(|n| n.label.as_str()).collect();
            anyhow!("no node `{name}`; there are: {}", all.join(", "))
        })?;
        if matches!(n.kind, NodeKind::Prim(Prim::Circuit { .. })) {
            places.push(Place::Circuit { device: device.id, path: path.clone(), node: n.id });
            break;
        }
        path.push(n.id);
        places.push(Place::Patch { device: device.id, path: path.clone() });
    }
    Ok(places)
}

fn first_circuit(desk: &Desk) -> Option<Vec<Place>> {
    fn search(p: &innards_engine::Patch, path: &mut Vec<innards_engine::NodeId>) -> Option<innards_engine::NodeId> {
        for n in &p.nodes {
            match &n.kind {
                NodeKind::Prim(Prim::Circuit { .. }) => return Some(n.id),
                NodeKind::Sub(s) => {
                    path.push(n.id);
                    if let Some(id) = search(s, path) {
                        return Some(id);
                    }
                    path.pop();
                }
                _ => {}
            }
        }
        None
    }
    desk.p.devices().find_map(|d| {
        let mut path = Vec::new();
        let node = search(&d.patch, &mut path)?;
        let levels = (0..=path.len()).map(|n| Place::Patch { device: d.id, path: path[..n].to_vec() });
        Some(levels.chain([Place::Circuit { device: d.id, path: path.clone(), node }]).collect())
    })
}
