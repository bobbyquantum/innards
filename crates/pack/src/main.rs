//! `cargo web` builds the page into `dist/`; `cargo web serve` also shows it
//! at a local address. See docs/WEB.md. `cargo mac` builds the app for Macs,
//! see docs/RELEASE.md.

mod demos;
mod finder;
mod icon;
mod licences;
mod mac;
mod plugin;
mod serve;
mod windows;

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};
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
        ["mac"] => mac::build(&root),
        ["mac", "plugin"] => plugin::build(&root),
        ["plugin"] => plugin::build_for_windows(&root).map(|_| ()),
        ["windows"] => windows::build(&root),
        ["mac", "icon"] => {
            let svg = fs::read_to_string(root.join("crates/web/page/icon.svg"))?;
            icon::write_for_windows(&svg, &root.join("crates/app/innards.ico"))
        }
        _ => bail!("cargo mac                     build the app and its disk image into out/mac/\ncargo mac plugin              build the plugin into out/plugin/\ncargo web plugin              the same on Windows, as a VST3\ncargo web windows             on Windows: innards.exe with the plugin in it, into out/windows/\ncargo mac icon                draw the icon for Windows again, after changing icon.svg\ncargo web                     build the page into dist/\ncargo web serve               build it and serve it on this computer\ncargo web serve only [port]   serve what was built before"),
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
    fs::write(dist.join("licences.txt"), licences::collect(root, "innards-web", TARGET)?)?;
    says_nothing_of_home(&files(dist)?)?;
    tell_size(root, dist)?;
    move_together(dist)?;
    for f in files(dist)? {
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
    // These flags replace the ones in .cargo/config.toml, so the vectors are
    // named again.
    let mut flags = remap(root)?;
    flags.push("-Ctarget-feature=+simd128".into());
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
    let done = build.env("CARGO_TARGET_DIR", &target).env("CARGO_ENCODED_RUSTFLAGS", flags.join("\x1f")).env("INNARDS_BUILD", build_name(root)).status()?;
    ensure!(done.success(), "the page doesn't compile (is the target there? rustup target add {TARGET})");
    Ok(target.join(TARGET).join("release/innards_web.wasm"))
}

/// Messages about mistakes name source files. Whoever gets the program
/// needn't know where they lie on the computer that built it.
fn remap(root: &Path) -> Result<Vec<String>> {
    let home = env::home_dir().context("no home folder")?;
    let cache = env::var_os("CARGO_HOME").map_or_else(|| home.join(".cargo"), PathBuf::from);
    // The last one that fits counts.
    let all = [(home.as_path(), "home"), (&cache, "cargo"), (root, "innards")];
    Ok(all.iter().map(|(from, to)| format!("--remap-path-prefix={}={to}", from.display())).collect())
}

/// The commit that this is, with a plus if files have changed since. The same
/// commit gives the same program again. Empty without git.
fn build_name(root: &Path) -> String {
    let Some(commit) = git(root, &["rev-parse", "HEAD"]) else { return String::new() };
    let changed = git(root, &["status", "--porcelain", "--untracked-files=no"]).is_some_and(|s| !s.is_empty());
    format!("{}{}", &commit[..commit.len().min(7)], if changed { "+" } else { "" })
}

fn git(root: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git").current_dir(root).args(args).output().ok().filter(|o| o.status.success())?;
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// When, in seconds since 1970.
fn made(root: &Path) -> u64 {
    let commit = git(root, &["log", "-1", "--format=%ct"]).and_then(|t| t.parse().ok());
    commit.unwrap_or_else(|| SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()))
}

/// Run a tool of the system with these files. What it says is only of
/// interest if it fails, or to who asked.
fn run(tool: &str, args: &[&str], files: &[&Path]) -> Result<String> {
    let out = Command::new(tool).args(args).args(files).output().with_context(|| format!("no `{tool}` here"))?;
    let said = [String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)].concat();
    ensure!(out.status.success(), "{tool}: {}", said.trim());
    Ok(said)
}

/// The page shows how much of the program has arrived. Servers that send it
/// packed don't tell how big it is. It also has to know which of two versions
/// is the later one, for which the time of the commit will do: that way the
/// same commit gives the same page.
fn tell_size(root: &Path, dist: &Path) -> Result<()> {
    let size = fs::metadata(dist.join("innards_bg.wasm"))?.len();
    let page = dist.join("index.html");
    let text = fs::read_to_string(&page)?.replace("<title>", &format!("<meta name=\"size\" content=\"{size}\">\n<meta name=\"made\" content=\"{}\">\n<title>", made(root)));
    Ok(fs::write(page, text)?)
}

/// What is asked for by its name, whatever the version.
const FRONT: [&str; 7] = ["index.html", "offline.js", "_headers", "app.webmanifest", "icon.svg", "icon-round.svg", "licences.txt"];

/// While a new version goes online, some servers of a network still have the
/// old one. So that nobody gets half of each, all parts of a program lie in a
/// folder named after what is in them, and the page asks for that folder.
fn move_together(dist: &Path) -> Result<()> {
    let mut all = files(dist)?;
    all.sort();
    let mut hash = DefaultHasher::new();
    for f in &all {
        f.strip_prefix(dist)?.hash(&mut hash);
        fs::read(f)?.hash(&mut hash);
    }
    let name = format!("{:016x}", hash.finish());
    let folder = dist.join(&name);
    fs::create_dir(&folder)?;
    for f in fs::read_dir(dist)? {
        let f = f?;
        let own = f.file_name();
        if f.path() != folder && !FRONT.iter().any(|n| own == *n) {
            fs::rename(f.path(), folder.join(own))?;
        }
    }
    let page = dist.join("index.html");
    let text = fs::read_to_string(&page)?;
    ensure!(text.matches("src=\"main.js\"").count() == 1, "the page doesn't start main.js");
    let text = text.replace("src=\"main.js\"", &format!("src=\"{name}/main.js\""));
    // To start without a network, the browser keeps the folder and nothing
    // else (page/versions.js). So it has the page in it, too; not as a page,
    // or some servers would send people there.
    fs::write(folder.join("page.txt"), &text)?;
    fs::write(folder.join("files.txt"), contents(&folder)?)?;
    Ok(fs::write(&page, text)?)
}

/// Who needs a file, its size, and where it is, one on each line. Versions
/// that are out there read this of later ones: its form has to stay.
fn contents(folder: &Path) -> Result<String> {
    let mut all = files(folder)?;
    all.sort();
    let mut text = String::new();
    for f in all {
        let path = f.strip_prefix(folder)?.to_string_lossy().replace('\\', "/");
        let who = match path.as_str() {
            p if p.starts_with("threads/") => "many",
            // As wasm-bindgen calls what belongs to the program.
            p if p.starts_with("innards") || p.starts_with("snippets/") => "one",
            _ => "all",
        };
        text += &format!("{who}\t{}\t{path}\n", fs::metadata(&f)?.len());
    }
    Ok(text)
}

/// It may go anywhere, so nothing in it may tell whose computer made it.
fn says_nothing_of_home(files: &[PathBuf]) -> Result<()> {
    let home = env::home_dir().context("no home folder")?;
    let home = home.to_string_lossy();
    for f in files {
        let found = fs::read(f)?.windows(home.len()).any(|w| w == home.as_bytes());
        ensure!(!found, "{} contains the path of your home folder", f.display());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_version_keeps_to_itself() {
        let dist = env::temp_dir().join(format!("innards-pack-{}", std::process::id()));
        let build = |program: &str| {
            let _ = fs::remove_dir_all(&dist);
            fs::create_dir_all(dist.join("threads")).unwrap();
            fs::write(dist.join("index.html"), include_str!("../../web/page/index.html")).unwrap();
            fs::write(dist.join("main.js"), program).unwrap();
            fs::write(dist.join("threads/innards.js"), "2").unwrap();
            fs::write(dist.join("innards.js"), "one").unwrap();
            fs::write(dist.join("offline.js"), "").unwrap();
            move_together(&dist).unwrap();
            let page = fs::read_to_string(dist.join("index.html")).unwrap();
            let from = page.find("src=\"").unwrap() + 5;
            let main = page[from..].split('"').next().unwrap().to_string();
            assert_eq!(fs::read_to_string(dist.join(&main)).unwrap(), program);
            assert!(dist.join(main.replace("main.js", "threads/innards.js")).exists() && !dist.join("threads").exists());
            // All that a browser keeps is in the folder, and what it reads by
            // its name is not.
            let inside = |name: &str| fs::read_to_string(dist.join(main.replace("main.js", name)));
            assert_eq!(inside("page.txt").unwrap(), page);
            let list = format!("one\t3\tinnards.js\nall\t{}\tmain.js\nall\t{}\tpage.txt\nmany\t1\tthreads/innards.js\n", program.len(), page.len());
            assert_eq!(inside("files.txt").unwrap(), list);
            assert!(dist.join("offline.js").exists() && inside("offline.js").is_err());
            main
        };
        let (one, same, other) = (build("1"), build("1"), build("3"));
        fs::remove_dir_all(&dist).unwrap();
        assert!(one == same && one != other);
    }
}
