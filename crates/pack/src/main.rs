//! `cargo web` builds the page into `dist/`; `cargo web serve` also shows it
//! at a local address. See docs/WEB.md.

mod demos;
mod serve;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs};

use anyhow::{Context, Result, bail, ensure};
use wasm_bindgen_cli_support::Bindgen;

const TARGET: &str = "wasm32-unknown-unknown";
const PORT: u16 = 8123;

fn main() -> Result<()> {
    let args: Vec<String> = env::args().skip(1).collect();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize()?;
    let dist = root.join("dist");
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] => build(&root, &dist),
        ["serve"] => build(&root, &dist).and_then(|_| serve::serve(&dist, PORT)),
        ["serve", "only"] => serve::serve(&dist, PORT),
        ["serve", "only", port] => serve::serve(&dist, port.parse().context("a port is a number")?),
        _ => bail!("cargo web                     build the page into dist/\ncargo web serve               build it and serve it on this computer\ncargo web serve only [port]   serve what was built before"),
    }
}

fn build(root: &Path, dist: &Path) -> Result<()> {
    let wasm = compile(root)?;
    let _ = fs::remove_dir_all(dist);
    fs::create_dir_all(dist)?;
    Bindgen::new().input_path(&wasm).web(true)?.typescript(false).out_name("innards").generate(dist)?;
    let page = root.join("crates/web/page");
    for f in fs::read_dir(&page)? {
        let f = f?.path();
        fs::copy(&f, dist.join(f.file_name().context("a file has a name")?))?;
    }
    fs::write(dist.join("demos.txt"), demos::describe())?;
    tell_size(dist)?;
    for f in fs::read_dir(dist)? {
        let f = f?;
        println!("{:>9}  {}", f.metadata()?.len(), f.file_name().to_string_lossy());
    }
    println!("Built {}", dist.display());
    Ok(())
}

fn compile(root: &Path) -> Result<PathBuf> {
    let target = env::var_os("INNARDS_WASM_TARGET").map_or_else(|| root.join("target/web"), PathBuf::from);
    let cargo = env::var_os("CARGO").unwrap_or("cargo".into());
    let done = Command::new(cargo)
        .current_dir(root)
        .args(["build", "--release", "-p", "innards-web", "--target", TARGET])
        .env("CARGO_TARGET_DIR", &target)
        .status()?;
    ensure!(done.success(), "the page doesn't compile (is the target there? rustup target add {TARGET})");
    Ok(target.join(TARGET).join("release/innards_web.wasm"))
}

/// The page shows how much of the program has arrived. Servers that send it
/// packed don't tell how big it is.
fn tell_size(dist: &Path) -> Result<()> {
    let size = fs::metadata(dist.join("innards_bg.wasm"))?.len();
    let page = dist.join("index.html");
    let text = fs::read_to_string(&page)?.replace("<title>", &format!("<meta name=\"size\" content=\"{size}\">\n<title>"));
    Ok(fs::write(page, text)?)
}
