//! `innards film`: the visualiser as a video, drawn one picture after the
//! other, however long each takes: nothing stutters, and picture and sound
//! belong together.

use std::io::{IsTerminal, Write};
use std::path::Path;
use std::process::{Command, Stdio};

use anyhow::{Context, Result, anyhow, bail, ensure};
use innards_dsp::Sample;
use innards_ui::{App, Headless};

use crate::cli::{load_song, render_command};
use crate::desk::Desk;
use crate::shell::Shell;

pub const HELP: &str = "\
innards film SONG OUT.mp4 [options]

  Makes a video of the visualiser with the sound of the song. Needs ffmpeg.

  SONG           a saved song, or the id of a demo
  --size WxH     in pixels (default 1920x1080)
  --zoom N       how large everything in it is (default 1.5)
  --from S       start after so many seconds
  --seconds S    and film only so many
";

/// Pictures in a second: as many as [`Headless`] has.
const RATE: usize = 60;
/// What packs the sound. ffmpeg's own adds peaks of its own, up to 5 dB above
/// those of a dense song; the one of the Mac stays within half a dB.
const VOICE: &str = if cfg!(target_os = "macos") { "aac_at" } else { "aac" };
/// Seconds in which the picture goes dark at the end.
const DARK: f64 = 2.0;

pub fn command(args: &[String]) -> Result<()> {
    if args.len() < 2 || args[0].starts_with("--") {
        print!("{HELP}");
        return Ok(());
    }
    let (mut size, mut zoom, mut from, mut most) = ((1920u32, 1080u32), 1.5f32, 0.0f64, f64::MAX);
    let mut it = args[2..].iter();
    while let Some(a) = it.next() {
        let v = it.next().with_context(|| format!("{a} needs a value"))?;
        match a.as_str() {
            "--size" => {
                let (w, h) = v.split_once('x').context("size is WxH")?;
                size = (w.parse()?, h.parse()?);
            }
            "--zoom" => zoom = v.parse()?,
            "--from" => from = v.parse()?,
            "--seconds" => most = v.parse()?,
            _ => bail!("unknown option {a}"),
        }
    }
    // Videos store colour for two by two pixels.
    ensure!(size.0 % 2 == 0 && size.1 % 2 == 0 && size.0.min(size.1) >= 240, "width and height have to be even, and 240 or more");
    ensure!((0.25..=8.0).contains(&zoom) && from >= 0.0 && most > 0.0, "there is nothing to see like that");

    let out = Path::new(&args[1]);
    let sound = out.with_extension("film.wav");
    render_command(&[args[0].clone(), sound.to_string_lossy().into_owned()])?;
    let done = film(&args[0], out, &sound, size, zoom, from, most);
    let _ = std::fs::remove_file(&sound);
    done
}

fn film(song: &str, out: &Path, sound: &Path, size: (u32, u32), zoom: f32, from: f64, most: f64) -> Result<()> {
    let mut p = load_song(song)?;
    p.loop_on = false;
    let long = Sample::load_wav(sound).map(|s| s.len() as f64 / s.sample_rate as f64).map_err(|e| anyhow!(e))?;
    let long = (long - from).min(most);
    ensure!(long > 0.0, "the song is over by then");
    let pictures = (long * RATE as f64).ceil() as usize;

    let mut desk = Desk::offline();
    desk.open(p, None);
    let start = desk.p.tempo_map().tick(from) as i64;
    let mut shell = Shell::new(desk);
    let (w, h) = ((size.0 as f32 / zoom).round() as u32, (size.1 as f32 / zoom).round() as u32);
    let mut view = Headless::new(w, h, size.0 as f32 / w as f32)?;
    // Everything is there before it begins.
    for n in 0.. {
        view.frame(&mut shell as &mut dyn App);
        if n > 30 && shell.settled() && shell.desk.opening().is_none() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    shell.desk.locate(start);
    shell.show.film();
    ensure!(view.pixel_size() == size, "this size and zoom don't go together: {:?}", view.pixel_size());

    let mut ffmpeg = Command::new("ffmpeg")
        .args(["-nostdin", "-hide_banner", "-loglevel", "error", "-y"])
        .args(["-f", "rawvideo", "-pix_fmt", "rgba", "-s", &format!("{}x{}", size.0, size.1), "-r", &RATE.to_string(), "-i", "pipe:0"])
        .args(["-ss", &from.to_string(), "-t", &long.to_string(), "-i"])
        .arg(sound)
        .args(["-vf", &format!("fade=t=out:st={}:d={DARK},scale=out_color_matrix=bt709:out_range=tv,format=yuv420p", (long - DARK).max(0.0))])
        .args(["-c:v", "libx264", "-preset", "medium", "-crf", "16", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709"])
        .args(["-c:a", VOICE, "-b:a", "320k", "-metadata", &format!("title={}", shell.desk.p.name), "-metadata", &format!("artist={}", shell.desk.p.artist)])
        .args(["-movflags", "+faststart"])
        .arg(out)
        .stdin(Stdio::piped())
        .spawn()
        .context("can't start ffmpeg, which makes the video; is it installed?")?;
    let mut pipe = ffmpeg.stdin.take().context("no way into ffmpeg")?;
    let tell = std::io::stderr().is_terminal();
    let mut off = 0.0f64;
    for n in 0..pictures {
        // The first picture starts the song, so it is one ahead.
        view.frame(&mut shell as &mut dyn App);
        if n > 0 {
            let heard = shell.desk.p.tempo_map().seconds(shell.desk.now()) - from;
            off = off.max((heard - n as f64 / RATE as f64).abs());
        }
        if pipe.write_all(&view.pixels()?).is_err() {
            // It says itself why.
            break;
        }
        shell.desk.run(1.0 / RATE as f32);
        if tell && n % RATE == 0 {
            eprint!("\r{:3.0}%", n as f64 / pictures as f64 * 100.0);
        }
    }
    drop(pipe);
    ensure!(ffmpeg.wait()?.success(), "ffmpeg could not make the video");
    if tell {
        eprint!("\r");
    }
    println!("{}: {pictures} pictures, {long:.1} s; picture and playhead at most {:.0} ms apart", out.display(), off * 1000.0);
    Ok(())
}
