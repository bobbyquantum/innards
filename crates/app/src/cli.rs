//! Command line: render, inspect and list without opening a window.

use std::time::Duration;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use innards_content::{factory, report, songs};
use innards_engine::{NodeKind, Patch, Prim};
use crate::desk::midi_file::{self, is_midi};
use innards_song::file::EXTENSION;
use innards_song::pack::{ORGAN, TRANSPLANT};
use innards_song::{Files, Project, RenderOptions, Rendered, render_into};

pub const HELP: &str = "\
innards — music studio with guts

  innards                          open the studio
  innards FILE...                  open a song or a MIDI file, or bring sounds into
                                   a new song
  innards demo ID                  open a demo song and play it
      --show                       in the visualiser
  innards demos                    list the demo songs
  innards devices [ID]             list devices, or one device's knobs, presets and wiring
  innards render SONG OUT.wav      write a song to a file: a song file (.innards) or
                                   the ID of a demo
      --stems DIR                  one file per track as well
      --picture OUT.png            spectrogram
      --report                     loudness, balance, levels per section
      --bars FROM TO               only from one bar to the beginning of another,
                                   counted from 1 as in the ruler
  innards midi SONG OUT.mid        write its notes as a MIDI file
  innards rehearse SONG            play through the sound card without a sound and
                                   tell how close it comes to dropouts
      --bars FROM TO               as above
  innards shot PLACE OUT.png       picture of the interface (see innards shot --help)
  innards film SONG OUT.mp4        video of the visualiser (see innards film --help)
  innards plugin install           have other music programs play innards; on Windows
                                   as an administrator. `remove` takes it away again
  innards double-click on          have Windows open songs here, or `off`
";

/// What to say to arguments that make no sense.
pub fn unknown(args: &[String]) -> String {
    let endings = [EXTENSION, "zip", "mid", "midi", "wav", ORGAN, TRANSPLANT];
    let is_file = |a: &Path| a.components().count() > 1 || a.extension().is_some_and(|e| endings.iter().any(|x| e.eq_ignore_ascii_case(x)));
    let missing = args.iter().map(Path::new).find(|a| is_file(a) && !a.exists());
    missing.map_or("unknown command; try `innards help`".into(), |a| format!("there is no file {}", a.display()))
}

/// The part of a song from one bar to the beginning of another. Bars are
/// counted from 1, as everywhere in the program.
fn bars(p: &Project, from: &str, to: &str) -> Result<(i64, i64)> {
    let number = |x: &str| x.parse::<f64>().ok().filter(|x| x.is_finite()).with_context(|| format!("`{x}` is no bar number"));
    let (from, to) = (number(from)?, number(to)?);
    if from < 1.0 || to <= from {
        bail!("--bars needs the first bar, counted from 1, and a later one that it stops before: --bars 1 9 is the first eight");
    }
    let at = |x: f64| ((x - 1.0) * p.bar() as f64) as i64;
    Ok((at(from), at(to)))
}

pub fn load_song(what: &str) -> Result<Project> {
    if let Some(s) = songs::find(what) {
        return Ok((s.build)());
    }
    let song = Path::new(what);
    if is_midi(song) {
        let m = midi_file::read(song).map_err(|e| anyhow!("{what}: {e}"))?;
        m.remarks.iter().for_each(|r| eprintln!("{r}"));
        let mut p = midi_file::song(&m, &song.file_stem().unwrap_or_default().to_string_lossy());
        factory::fill(&mut p);
        return Ok(p);
    }
    if !innards_song::file::is_song(song) {
        bail!("`{what}` is neither a demo song nor a saved one; `innards demos` lists the demos");
    }
    innards_song::file::load(song, factory::get).map_err(|e| anyhow!(e))
}

pub fn midi(args: &[String]) -> Result<()> {
    let [song, out] = args else { bail!("usage: innards midi SONG OUT.mid") };
    let w = innards_song::smf::write(&load_song(song)?, crate::gm::voice).map_err(|e| anyhow!(e))?;
    std::fs::write(out, &w.bytes).with_context(|| out.clone())?;
    println!("{out}: {} bytes", w.bytes.len());
    w.remarks.iter().for_each(|r| println!("{r}"));
    Ok(())
}

/// Play for real, but silently, and count what came too late.
pub fn rehearse(args: &[String]) -> Result<()> {
    let [song, rest @ ..] = args else { bail!("usage: innards rehearse SONG [--bars FROM TO]") };
    let p = load_song(song)?;
    let (from, to) = match rest {
        [] => (0, p.end()),
        [a, x, y] if a == "--bars" => bars(&p, x, y)?,
        _ => bail!("usage: innards rehearse SONG [--bars FROM TO]"),
    };
    let (mut studio, _speakers, took) = crate::audio::Speakers::silent()?;
    let mut p = p;
    p.loop_on = false;
    studio.sync(&p);
    while studio.behind() {
        std::thread::sleep(Duration::from_millis(5));
        studio.sync(&p);
    }
    studio.seek(from);
    std::thread::sleep(Duration::from_millis(500));
    while took.pop().is_some() {}
    studio.play();
    let (mut all, mut began) = (Vec::new(), false);
    loop {
        std::thread::sleep(Duration::from_millis(20));
        studio.collect();
        all.extend(std::iter::from_fn(|| took.pop()));
        began |= studio.playing();
        if studio.position() >= to as f64 || (began && !studio.playing()) {
            break;
        }
    }
    if all.is_empty() {
        bail!("the sound card asked for nothing");
    }
    let late = all.iter().filter(|x| **x >= 1.0).count();
    all.sort_by(f32::total_cmp);
    let at = |q: f64| all[((all.len() - 1) as f64 * q) as usize] * 100.0;
    println!(
        "{:28} {:6} buffers  typical {:3.0} %  1 in 100 above {:3.0} %  worst {:3.0} %  late {late}",
        p.name,
        all.len(),
        at(0.5),
        at(0.99),
        at(1.0)
    );
    Ok(())
}

pub fn demos() {
    for s in songs::SONGS {
        println!("{:<12} {} ({})\n             {}", s.id, s.title, s.style, s.blurb);
    }
}

pub fn devices(id: Option<&str>) -> Result<()> {
    let Some(id) = id else {
        for d in innards_devices::devices() {
            let p = innards_devices::patch(d.id).context("no patch")?;
            println!("{:<12} {:<12} {}", d.id, p.meta.category, p.meta.blurb);
        }
        return Ok(());
    };
    let def = innards_devices::find(id).with_context(|| format!("no device `{id}`"))?;
    let p = innards_devices::patch(id).context("no patch")?;
    println!("{} — {}\n\nknobs", p.name, p.meta.blurb);
    for s in innards_song::model::param_specs(&p) {
        println!("  {:<18} {:>10}   {}", s.name, s.format(s.default), s.doc);
    }
    println!("\npresets");
    for pr in (def.presets)() {
        println!("  {:<26} {}", pr.name, pr.tags.join(", "));
    }
    println!("\nwiring");
    outline(&p, 1);
    Ok(())
}

fn outline(p: &Patch, depth: usize) {
    for n in &p.nodes {
        let pad = "  ".repeat(depth);
        match &n.kind {
            NodeKind::Sub(c) => {
                println!("{pad}{}", n.label);
                outline(c, depth + 1);
            }
            NodeKind::Prim(k @ (Prim::Kernel(_) | Prim::Circuit { .. })) => println!("{pad}{} [{}]", n.label, k.name()),
            _ => {}
        }
    }
}

pub fn render_command(args: &[String]) -> Result<()> {
    let [song, out, rest @ ..] = args else { bail!("usage: innards render SONG OUT.wav [options]") };
    let p = load_song(song)?;
    let (mut stems, mut picture, mut full, mut range) = (None, None, false, None);
    let mut it = rest.iter();
    while let Some(a) = it.next() {
        let mut next = |what: &str| it.next().with_context(|| format!("{a} needs {what}"));
        match a.as_str() {
            "--stems" => stems = Some(PathBuf::from(next("a folder")?)),
            "--picture" => picture = Some(PathBuf::from(next("a file")?)),
            "--report" => full = true,
            "--bars" => range = Some(bars(&p, next("two bar numbers")?, next("two bar numbers")?)?),
            _ => bail!("unknown option {a}"),
        }
    }
    let o = RenderOptions { stems: stems.is_some() || full, range, ..Default::default() };
    let mut files = Files::create(&p, o.sample_rate, Path::new(out), stems.as_deref()).map_err(|e| anyhow!(e))?;
    // Only reports need all of it at once.
    let keep = full || picture.is_some();
    let tracks = p.tracks.iter().filter(|_| full).map(|t| (t.id, Vec::new(), Vec::new()));
    let mut r = Rendered { sample_rate: o.sample_rate, stems: tracks.collect(), ..Default::default() };
    let done = render_into(&p, &o, |_| true, |part, left, right| {
        if keep {
            r.add(part, left, right);
        }
        files.add(part, left, right)
    });
    let done = done.and_then(|d| files.finish().map(|_| d)).map_err(|e| anyhow!(e))?;
    (r.errors, r.took) = (done.errors, done.took);
    println!("{out}: {:.0} s in {:.1} s", done.frames as f32 / o.sample_rate, r.took);
    if full {
        print!("{}", report::describe(&p, &r));
    }
    if let Some(f) = picture {
        report::spectrogram(&p, &r, &f).map_err(|e| anyhow!(e))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bars_are_counted_as_in_the_ruler() {
        let p = crate::fixture::song();
        let bar = p.bar();
        assert_eq!(bars(&p, "1", "9").unwrap(), (0, 8 * bar));
        assert_eq!(bars(&p, "17", "17.5").unwrap(), (16 * bar, 16 * bar + bar / 2));
        for (from, to) in [("0", "4"), ("5", "5"), ("25", "17"), ("1", "x"), ("nan", "3"), ("1", "inf")] {
            assert!(bars(&p, from, to).is_err(), "{from} {to}");
        }
    }

    #[test]
    fn a_wrong_name_of_a_file_is_no_command() {
        let say = |a: &[&str]| unknown(&a.iter().map(|x| x.to_string()).collect::<Vec<_>>());
        assert_eq!(say(&["/nowhere/Sogn.innards"]), "there is no file /nowhere/Sogn.innards");
        assert_eq!(say(&["Sogn.innards"]), "there is no file Sogn.innards");
        assert!(say(&["rendre", "x", "y"]).starts_with("unknown command"));
    }
}
