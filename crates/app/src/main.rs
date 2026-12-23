use anyhow::{Result, bail};
use innards::cli;

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["help" | "--help" | "-h", ..] => print!("{}", cli::HELP),
        ["demos"] => cli::demos(),
        ["devices"] => cli::devices(None)?,
        ["devices", id] => cli::devices(Some(id))?,
        ["render", ..] => cli::render_command(&args[1..])?,
        _ => bail!("not yet"),
    }
    Ok(())
}
