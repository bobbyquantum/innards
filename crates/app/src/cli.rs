//! Command line: render, inspect and list without opening a window.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use innards_content::{factory, report, songs};
use innards_engine::{NodeKind, Patch, Prim};
use innards_song::{Project, RenderOptions, render};

pub const HELP: &str = "\
innards — a music studio you can open all the way down

  innards                          open the studio
  innards SONG.innards             open a project
  innards demo ID                  open a demo song and play it
  innards demos                    list the demo songs
  innards devices [ID]             list devices, or one device's knobs, presets and wiring
  innards render SONG OUT.wav      bounce a project folder or demo song
      --stems DIR                  one file per track as well
      --picture OUT.png            spectrogram
      --report                     loudness, balance, levels per section
      --bars FROM TO               only part of it
  innards shot PLACE OUT.png       picture of the interface (see --help shot)
";

pub fn load_song(what: &str) -> Result<Project> {
    if let Some(s) = songs::find(what) {
        return Ok((s.build)());
    }
    let dir = Path::new(what);
    if !dir.join("project.ron").exists() {
        bail!("`{what}` is neither a demo song nor a project folder; `innards demos` lists the demos");
    }
    innards_song::file::load(dir, factory::get).map_err(|e| anyhow!(e))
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
            "--bars" => {
                let bar = p.bar() as f64;
                let from: f64 = next("two bar numbers")?.parse()?;
                let to: f64 = next("two bar numbers")?.parse()?;
                range = Some(((from * bar) as i64, (to * bar) as i64));
            }
            _ => bail!("unknown option {a}"),
        }
    }
    let o = RenderOptions { stems: stems.is_some() || full, range, ..Default::default() };
    let r = render(&p, &o, |_| true);
    r.save_wav(Path::new(out)).map_err(|e| anyhow!(e))?;
    println!("{out}: {:.0} s in {:.1} s", r.seconds(), r.took);
    if full {
        print!("{}", report::describe(&p, &r));
    }
    if let Some(f) = picture {
        report::spectrogram(&p, &r, &f).map_err(|e| anyhow!(e))?;
    }
    if let Some(dir) = stems {
        crate::desk::write_stems(&p, r, &dir).map_err(|e| anyhow!(e))?;
    }
    Ok(())
}
