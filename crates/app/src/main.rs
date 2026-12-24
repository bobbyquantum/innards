use std::path::Path;

use anyhow::{Context, Result, bail};
use innards::desk::midi_file::is_midi;
use innards::parts::nodeface;
use innards::{Desk, Shell, cli, shot};
use innards_ui::{WindowOptions, run_window};

fn main() -> std::process::ExitCode {
    let Err(e) = start() else { return std::process::ExitCode::SUCCESS };
    let words = |e: &(dyn std::error::Error + 'static)| e.downcast_ref().map_or_else(|| e.to_string(), innards_dsp::words::plain);
    eprintln!("{}", e.chain().map(words).collect::<Vec<_>>().join(": "));
    std::process::ExitCode::FAILURE
}

fn start() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] => window(Desk::live()),
        ["help" | "--help" | "-h", ..] => {
            print!("{}", cli::HELP);
            Ok(())
        }
        ["demos"] => {
            cli::demos();
            Ok(())
        }
        ["demo", id] => demo(id, false),
        ["demo", id, "--show"] | ["demo", "--show", id] => demo(id, true),
        ["devices"] => cli::devices(None),
        ["devices", id] => cli::devices(Some(id)),
        ["render", ..] => cli::render_command(&args[1..]),
        ["midi", ..] => cli::midi(&args[1..]),
        ["rehearse", ..] => cli::rehearse(&args[1..]),
        ["shot", ..] => shot::command(&args[1..]),
        [song] if innards_song::file::is_song(Path::new(song)) || is_midi(Path::new(song)) => {
            let mut desk = Desk::live();
            desk.open_file(Path::new(song));
            window(desk)
        }
        _ => bail!("unknown command; try `innards help`"),
    }
}

fn demo(id: &str, show: bool) -> Result<()> {
    let song = innards_content::songs::find(id).with_context(|| format!("no demo `{id}`; see `innards demos`"))?;
    let mut desk = Desk::live();
    desk.open_demo(song, true);
    let mut shell = Shell::new(desk);
    if show {
        shell.show.open();
    }
    run(shell)
}

fn window(desk: Desk) -> Result<()> {
    run(Shell::new(desk))
}

fn run(mut shell: Shell) -> Result<()> {
    nodeface::layouts::in_background();
    run_window(&mut shell, WindowOptions::default())
}
