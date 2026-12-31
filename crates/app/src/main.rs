// Without it a double-click would open a black window, too.
#![cfg_attr(windows, windows_subsystem = "windows")]

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use innards::parts::nodeface;
use innards::{Desk, Shell, cli, endings, film, mishap, plugin, shot};
use innards_ui::{App, WindowOptions, run_window};

/// A program with windows of its own has no terminal on Windows, not even if
/// it is started from one. This takes the one it was started from.
#[cfg(windows)]
fn take_terminal() {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn AttachConsole(process: u32) -> i32;
    }
    const PARENT: u32 = u32::MAX;
    // SAFETY: takes a number. Without a terminal there it does nothing.
    unsafe { AttachConsole(PARENT) };
}

fn main() -> std::process::ExitCode {
    #[cfg(windows)]
    take_terminal();
    let Err(e) = start() else { return std::process::ExitCode::SUCCESS };
    let words = |e: &(dyn std::error::Error + 'static)| e.downcast_ref().map_or_else(|| e.to_string(), innards_dsp::words::plain);
    eprintln!("{}", e.chain().map(words).collect::<Vec<_>>().join(": "));
    std::process::ExitCode::FAILURE
}

fn start() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] => window(&[]),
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
        ["plugin", word] => plugin::command(word),
        ["double-click", word] => endings::command(word),
        ["film", ..] => film::command(&args[1..]),
        [_, ..] if args.iter().all(|a| Path::new(a).exists()) => {
            // They are remembered, and the next start may be from elsewhere.
            window(&args.iter().map(std::path::absolute).collect::<Result<Vec<_>, _>>()?)
        }
        _ => bail!(cli::unknown(&args)),
    }
}

fn demo(id: &str, show: bool) -> Result<()> {
    let song = innards_content::songs::find(id).with_context(|| format!("no demo `{id}`; see `innards demos`"))?;
    run(|shell| {
        shell.desk.open_demo(song, true);
        if show {
            shell.show.open();
        }
    })
}

/// The files go the same way as those that are dropped on the icon.
fn window(files: &[PathBuf]) -> Result<()> {
    run(|shell| {
        if !files.is_empty() {
            shell.files_opened(files);
        }
    })
}

fn run(begin: impl FnOnce(&mut Shell)) -> Result<()> {
    mishap::watched(|| {
        let mut shell = Shell::new(Desk::live());
        shell.desk.mind_plugin();
        shell.desk.look_at_endings();
        begin(&mut shell);
        nodeface::layouts::in_background();
        run_window(&mut shell, WindowOptions::default())
    })
}
