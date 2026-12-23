//! `cargo web` builds the page into `dist/`; `cargo web serve` also shows it
//! at a local address. See docs/WEB.md.

mod demos;
mod licences;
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

/// The program comes twice: browsers that share memory between threads get
/// the second one.
#[derive(Clone, Copy, PartialEq)]
enum Threads {
    One,
    Many,
}

impl Threads {
    /// Where it lies in `dist/`.
    fn folder(self) -> &'static str {
        match self {
            Threads::One => ".",
            Threads::Many => "threads",
        }
    }
}

fn build(root: &Path, dist: &Path) -> Result<()> {
    let mut wasm = vec![(Threads::One, compile(root, Threads::One)?)];
    if has_library_source() {
        wasm.push((Threads::Many, compile(root, Threads::Many)?));
    } else {
        println!("Only for one thread: the other needs `rustup component add rust-src`");
    }
    let _ = fs::remove_dir_all(dist);
    fs::create_dir_all(dist)?;
    for (threads, wasm) in &wasm {
        let to = dist.join(threads.folder());
        Bindgen::new().input_path(wasm).web(true)?.typescript(false).out_name("innards").generate(to)?;
    }
    let page = root.join("crates/web/page");
    for f in fs::read_dir(&page)? {
        let f = f?.path();
        fs::copy(&f, dist.join(f.file_name().context("a file has a name")?))?;
    }
    fs::write(dist.join("demos.txt"), demos::describe())?;
    fs::write(dist.join("licences.txt"), licences::collect(root, TARGET)?)?;
    let files = files(dist)?;
    says_nothing_of_home(&files)?;
    tell_size(dist)?;
    for f in files {
        println!("{:>9}  {}", fs::metadata(&f)?.len(), f.strip_prefix(dist)?.display());
    }
    println!("Built {}", dist.display());
    Ok(())
}

fn files(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut all = Vec::new();
    for f in fs::read_dir(dir)? {
        let f = f?.path();
        if f.is_dir() {
            all.extend(files(&f)?);
        } else {
            all.push(f);
        }
    }
    Ok(all)
}

/// Rust's own library comes compiled for one thread. For several it has to
/// be built from source, which is a component of its own.
fn has_library_source() -> bool {
    let out = Command::new("rustc").args(["--print", "sysroot"]).output();
    let root = out.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    Path::new(&root).join("lib/rustlib/src/rust/library/std/Cargo.toml").exists()
}

/// Most memory that threads can share. Browsers want to know in advance.
const MOST_MEMORY: u32 = 2 << 30;

fn compile(root: &Path, threads: Threads) -> Result<PathBuf> {
    let target = env::var_os("INNARDS_WASM_TARGET").map_or_else(|| root.join("target/web"), PathBuf::from);
    // Not to build everything anew each time.
    let target = target.join(threads.folder());
    let cargo = env::var_os("CARGO").unwrap_or("cargo".into());
    // Messages about mistakes name source files. Whoever opens the page needn't
    // know where they lie on the computer that built it. These flags replace
    // the ones in .cargo/config.toml, so the vectors are named again.
    let home = env::home_dir().context("no home folder")?;
    let cache = env::var_os("CARGO_HOME").map_or_else(|| home.join(".cargo"), PathBuf::from);
    let mut flags = vec![
        "-Ctarget-feature=+simd128".to_string(),
        format!("--remap-path-prefix={}=home", home.display()),
        format!("--remap-path-prefix={}=cargo", cache.display()),
        format!("--remap-path-prefix={}=innards", root.display()),
    ];
    let mut build = Command::new(cargo);
    build.current_dir(root).args(["build", "--release", "-p", "innards-web", "--target", TARGET]);
    if threads == Threads::Many {
        flags.push("-Ctarget-feature=+atomics,+bulk-memory,+mutable-globals".into());
        let link = ["--shared-memory", "--import-memory", "--export=__wasm_init_tls", "--export=__tls_size", "--export=__tls_align", "--export=__tls_base"];
        flags.extend(link.map(|a| format!("-Clink-arg={a}")));
        flags.push(format!("-Clink-arg=--max-memory={MOST_MEMORY}"));
        // Stable Rust lets nobody build its library, except like this.
        build.args(["-Z", "build-std=std,panic_abort"]).env("RUSTC_BOOTSTRAP", "1");
    }
    let done = build.env("CARGO_TARGET_DIR", &target).env("CARGO_ENCODED_RUSTFLAGS", flags.join("\x1f")).status()?;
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

/// The page may go anywhere, so nothing in it may tell whose computer made it.
fn says_nothing_of_home(files: &[PathBuf]) -> Result<()> {
    let home = env::home_dir().context("no home folder")?;
    let home = home.to_string_lossy();
    for f in files {
        let found = fs::read(f)?.windows(home.len()).any(|w| w == home.as_bytes());
        ensure!(!found, "{} contains the path of your home folder", f.display());
    }
    Ok(())
}
