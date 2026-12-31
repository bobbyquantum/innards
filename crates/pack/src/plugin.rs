//! `cargo mac plugin`: innards as an instrument for other music programs, as a
//! VST3, and the trial of the same as an Audio Unit. `cargo web plugin` on
//! Windows: only the former. See docs/PLUGIN.md.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs};

use anyhow::{Context, Result, bail, ensure};
use innards::plugin::{FOLDER, SAID};
use innards_song::zip::Writer;

use crate::mac::{ID, LINKED, OLDEST, SIGN, runs_where_it_says, sign, targets};
use crate::{build_name, files, licences, remap, run, says_nothing_of_home};

/// The same as in `crates/plugin/src/au.rs`; a test compares them.
const TYPE: &str = "aumu";
const SUBTYPE: &str = "tst1";
const MAKER: &str = "Inrd";
const NAME: &str = "innards: prism (test)";
const MAKES: &str = "innards_audio_unit";
/// A name without the folder it was built in.
const NAMED: &str = "-Clink-arg=-Wl,-install_name,innards";
/// What programs look for in a VST3 on a Mac.
const DOORS: [&str; 3] = ["GetPluginFactory", "bundleEntry", "bundleExit"];

/// What a plugin says about itself, and what differs between the two kinds.
struct Kind {
    folder: &'static str,
    program: &'static str,
    /// Added to the id of the app.
    id: &'static str,
    title: &'static str,
    doors: &'static [&'static str],
    more: String,
}

fn vst3() -> Kind {
    Kind { folder: FOLDER, program: "innards", id: "vst3", title: innards::plugin::NAME, doors: &DOORS, more: String::new() }
}

pub fn build(root: &Path) -> Result<()> {
    let out = root.join("out/plugin");
    let library = library(root, &out)?;
    let unit = Kind { folder: "innards-test.component", program: "innards-test", id: "plugin.test.component", title: "innards test", doors: &[MAKES], more: about_unit() };
    // One library is both; only what is said about it differs.
    for (kind, place) in [(unit, "Components"), (vst3(), "VST3")] {
        let bundle = bundle(root, &library, &kind, &out)?;
        println!("Built {}", bundle.display());
        println!("      it belongs into ~/Library/Audio/Plug-Ins/{place}");
    }
    fs::remove_file(library)?;
    let zip = out.join(zip_name("mac"));
    let _ = fs::remove_file(&zip);
    // Keeps what makes it a program.
    run("ditto", &["-c", "-k", "--norsrc", "--keepParent"], &[&out.join(FOLDER), &zip])?;
    println!("      {}, {:.1} MB", zip.display(), fs::metadata(&zip)?.len() as f64 / 1e6);
    println!("      for the first, try `auval -v {TYPE} {SUBTYPE} {MAKER}`");
    Ok(())
}

/// The one for other music programs, into the folder `to`; `work` is for what
/// nobody needs afterwards.
pub fn for_the_app(root: &Path, to: &Path, work: &Path) -> Result<()> {
    bundle(root, &library(root, work)?, &vst3(), to).map(|_| ())
}

fn zip_name(system: &str) -> String {
    format!("innards-plugin-{}-{system}.zip", env!("CARGO_PKG_VERSION"))
}

/// What the plugin says to innards, which compares it with its own.
fn version(root: &Path) -> String {
    format!("{} {}\n", env!("CARGO_PKG_VERSION"), build_name(root))
}

/// Compiled for all the Macs that the app is for.
fn library(root: &Path, out: &Path) -> Result<PathBuf> {
    ensure!(cfg!(target_os = "macos"), "this can only be built on a Mac");
    fs::create_dir_all(out)?;
    let cargo = env::var_os("CARGO").unwrap_or("cargo".into());
    let to = env::var_os("CARGO_TARGET_DIR").map_or_else(|| root.join("target"), PathBuf::from);
    let mut built = Vec::new();
    for target in targets() {
        let mut build = Command::new(&cargo);
        build.current_dir(root).args(["rustc", "--release", "-p", "innards-plugin", "--lib", "--target", target, "--", NAMED]).args(LINKED);
        build.env("CARGO_TARGET_DIR", &to).env("CARGO_ENCODED_RUSTFLAGS", remap(root)?.join("\x1f"));
        build.env("MACOSX_DEPLOYMENT_TARGET", OLDEST).env("INNARDS_BUILD", build_name(root));
        ensure!(build.status()?.success(), "the plugin doesn't compile");
        built.push(to.join(target).join("release/libinnards_plugin.dylib"));
    }
    let library = out.join("library");
    let mut all = vec![Path::new("-create"), Path::new("-output"), &library];
    all.extend(built.iter().map(PathBuf::as_path));
    run("lipo", &[], &all)?;
    Ok(library)
}

fn bundle(root: &Path, library: &Path, kind: &Kind, out: &Path) -> Result<PathBuf> {
    let bundle = out.join(kind.folder);
    let _ = fs::remove_dir_all(&bundle);
    let inside = bundle.join("Contents");
    let (macos, resources) = (inside.join("MacOS"), inside.join("Resources"));
    fs::create_dir_all(&macos)?;
    fs::create_dir_all(&resources)?;
    let program = macos.join(kind.program);
    fs::copy(library, &program)?;
    runs_where_it_says(&program)?;
    fs::write(inside.join("Info.plist"), describe(kind))?;
    fs::write(inside.join("PkgInfo"), "BNDL????")?;
    run("plutil", &["-lint", "-s"], &[&inside.join("Info.plist")])?;
    fs::copy(root.join("LICENSE"), resources.join("LICENSE"))?;
    fs::write(resources.join("licences.txt"), licences::collect(root, "innards-plugin", targets()[0])?)?;
    fs::write(bundle.join(SAID), version(root))?;
    says_nothing_of_home(&files(&bundle)?)?;

    let signer = env::var(SIGN).ok().filter(|s| !s.is_empty());
    sign(&bundle, signer.as_deref(), out)?;
    run("codesign", &["--verify", "--deep", "--strict"], &[&bundle])?;
    opens(&program, kind.doors)?;
    Ok(bundle)
}

/// Compile something on Windows and tell where Cargo puts it.
pub fn compile_for_windows(root: &Path, what: &[&str]) -> Result<PathBuf> {
    ensure!(cfg!(windows), "this can only be built on Windows");
    let cargo = env::var_os("CARGO").unwrap_or("cargo".into());
    let to = env::var_os("CARGO_TARGET_DIR").map_or_else(|| root.join("target"), PathBuf::from);
    // The same as in .cargo/config.toml, which doesn't count any more if there
    // are others.
    let mut flags = remap(root)?;
    flags.extend(["-Ctarget-feature=+crt-static".into(), "-Ctarget-cpu=x86-64-v3".into()]);
    let mut build = Command::new(cargo);
    build.current_dir(root).args(["build", "--release", "--locked"]).args(what);
    build.env("CARGO_TARGET_DIR", &to).env("CARGO_ENCODED_RUSTFLAGS", flags.join("\x1f")).env("INNARDS_BUILD", build_name(root));
    ensure!(build.status()?.success(), "it doesn't compile");
    Ok(to.join("release"))
}

/// A folder that Windows and music programs take for one plugin, and the same
/// as a zip file.
pub fn build_for_windows(root: &Path) -> Result<PathBuf> {
    let built = compile_for_windows(root, &["-p", "innards-plugin", "--lib"])?;
    let out = root.join("out/plugin");
    let bundle = out.join(FOLDER);
    let _ = fs::remove_dir_all(&bundle);
    let (programs, resources) = (bundle.join("Contents/x86_64-win"), bundle.join("Contents/Resources"));
    fs::create_dir_all(&programs)?;
    fs::create_dir_all(&resources)?;
    // Programs look for the name of the folder.
    fs::copy(built.join("innards_plugin.dll"), programs.join(FOLDER))?;
    fs::copy(root.join("LICENSE"), resources.join("LICENSE.txt"))?;
    fs::write(resources.join("licences.txt"), licences::collect(root, "innards-plugin", "x86_64-pc-windows-msvc")?)?;
    fs::write(bundle.join(SAID), version(root))?;
    says_nothing_of_home(&files(&bundle)?)?;
    let zip = out.join(zip_name("windows"));
    fs::write(&zip, add_to(Vec::new(), &bundle)?)?;
    println!("Built {}", bundle.display());
    println!("      {}, {:.1} MB", zip.display(), fs::metadata(&zip)?.len() as f64 / 1e6);
    println!("      it belongs into C:\\Program Files\\Common Files\\VST3");
    Ok(bundle)
}

/// `file` with everything in `bundle` behind it, as a zip file.
pub fn add_to(mut file: Vec<u8>, bundle: &Path) -> Result<Vec<u8>> {
    let above = bundle.parent().context("a folder is in another one")?;
    let mut all = files(bundle)?;
    all.sort();
    let at = file.len() as u64;
    let mut zip = Writer::behind(&mut file, at);
    for f in all {
        let name = f.strip_prefix(above)?.to_string_lossy().replace('\\', "/");
        zip.put_packed(&name, &fs::read(&f)?).map_err(|e| anyhow::anyhow!(e))?;
    }
    zip.finish().map_err(|e| anyhow::anyhow!(e))?;
    Ok(file)
}

/// 1.2.3 as macOS wants it here: 0x00010203.
fn number(version: &str) -> u32 {
    version.split('.').take(3).fold(0, |n, x| n << 8 | x.parse::<u32>().unwrap_or(0) & 255)
}

/// Does macOS take it, and does it have what other programs look for?
#[cfg(target_os = "macos")]
fn opens(program: &Path, doors: &[&str]) -> Result<()> {
    use std::ffi::{CStr, CString, c_char, c_int, c_void};
    use std::os::unix::ffi::OsStrExt;
    unsafe extern "C" {
        fn dlopen(path: *const c_char, how: c_int) -> *mut c_void;
        fn dlsym(library: *mut c_void, name: *const c_char) -> *mut c_void;
        fn dlerror() -> *const c_char;
    }
    const NOW: c_int = 2;
    let path = CString::new(program.as_os_str().as_bytes())?;
    // SAFETY: names that end with a zero. Nothing in the library is called,
    // and it stays open until this program ends.
    unsafe {
        let library = dlopen(path.as_ptr(), NOW);
        if library.is_null() {
            let why = dlerror();
            let why = if why.is_null() { "no reason given".into() } else { CStr::from_ptr(why).to_string_lossy() };
            bail!("macOS doesn't open it: {why}");
        }
        for d in doors {
            ensure!(!dlsym(library, CString::new(*d)?.as_ptr()).is_null(), "nobody would find {d} in it");
        }
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn opens(_: &Path, _: &[&str]) -> Result<()> {
    bail!("only a Mac can tell")
}

/// Info.plist
fn describe(kind: &Kind) -> String {
    let version = env!("CARGO_PKG_VERSION");
    let texts: String = [
        ("CFBundleDevelopmentRegion", "en"),
        ("CFBundleExecutable", kind.program),
        ("CFBundleIdentifier", &format!("{ID}.{}", kind.id)),
        ("CFBundleInfoDictionaryVersion", "6.0"),
        ("CFBundleName", kind.title),
        ("CFBundlePackageType", "BNDL"),
        ("CFBundleShortVersionString", version),
        ("CFBundleVersion", version),
        ("LSMinimumSystemVersion", OLDEST),
    ]
    .iter()
    .map(|(k, v)| format!("<key>{k}</key><string>{v}</string>\n"))
    .collect();
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\"><dict>\n{texts}{}</dict></plist>\n",
        kind.more
    )
}

/// What macOS wants to know about an Audio Unit.
fn about_unit() -> String {
    format!(
        "\
         <key>AudioComponents</key><array><dict>\n\
         <key>name</key><string>{NAME}</string>\n\
         <key>description</key><string>{NAME}</string>\n\
         <key>type</key><string>{TYPE}</string>\n\
         <key>subtype</key><string>{SUBTYPE}</string>\n\
         <key>manufacturer</key><string>{MAKER}</string>\n\
         <key>factoryFunction</key><string>{MAKES}</string>\n\
         <key>version</key><integer>{}</integer>\n\
         <key>sandboxSafe</key><true/>\n\
         <key>tags</key><array><string>Synthesizer</string></array>\n\
         </dict></array>\n",
        number(env!("CARGO_PKG_VERSION"))
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_become_numbers() {
        assert_eq!(number("1.2.3"), 0x010203);
        assert_eq!(number("0.9.12"), 0x00090c);
    }

    #[test]
    fn both_call_it_the_same() {
        let au = include_str!("../../plugin/src/au.rs");
        for (name, text) in [("TYPE", TYPE), ("SUBTYPE", SUBTYPE), ("MAKER", MAKER)] {
            assert!(au.contains(&format!("pub const {name}: u32 = code(b\"{text}\");")), "{name}");
        }
        assert!(au.contains(&format!("pub const NAME: &str = \"{NAME}\";")) && au.contains(&format!("fn {MAKES}(")));
    }
}
