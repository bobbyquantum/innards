use std::path::Path;

use anyhow::{Context, Result, bail};
use innards::parts::nodeface;
use innards::{Desk, Shell, cli, shot};
use innards_ui::{WindowOptions, run_window};

fn main() -> std::process::ExitCode {
    let Err(e) = run() else { return std::process::ExitCode::SUCCESS };
    let words = |e: &(dyn std::error::Error + 'static)| e.downcast_ref().map_or_else(|| e.to_string(), innards_dsp::words::plain);
    eprintln!("{}", e.chain().map(words).collect::<Vec<_>>().join(": "));
    std::process::ExitCode::FAILURE
}

fn run() -> Result<()> {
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
        ["demo", id] => {
            let song = innards_content::songs::find(id).with_context(|| format!("no demo `{id}`; see `innards demos`"))?;
            let mut desk = Desk::live();
            desk.open_demo(song, true);
            window(desk)
        }
        ["devices"] => cli::devices(None),
        ["devices", id] => cli::devices(Some(id)),
        ["render", ..] => cli::render_command(&args[1..]),
        ["rehearse", ..] => cli::rehearse(&args[1..]),
        ["shot", ..] => shot::command(&args[1..]),
        [song] if innards_song::file::is_song(Path::new(song)) => {
            let mut desk = Desk::live();
            desk.open_file(Path::new(song));
            window(desk)
        }
        _ => bail!("unknown command; try `innards help`"),
    }
}

fn window(desk: Desk) -> Result<()> {
    nodeface::layouts::in_background();
    run_window(&mut Shell::new(desk), WindowOptions::default())
}
