//! `cargo mac plugin`: the trial of an instrument for other music programs,
//! as an Audio Unit and as a VST3. `cargo web plugin` on Windows: only the
//! latter. See docs/PLUGIN.md.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs};

use anyhow::{Result, bail, ensure};

use crate::mac::{ID, LINKED, OLDEST, SIGN, runs_where_it_says, sign};
use crate::{build_name, files, licences, remap, run, says_nothing_of_home};

/// The same as in `crates/plugin/src/au.rs`; a test compares them.
const TYPE: &str = "aumu";
const SUBTYPE: &str = "tst1";
const MAKER: &str = "Inrd";
const NAME: &str = "innards: prism (test)";
const MAKES: &str = "innards_audio_unit";
/// A name without the folder it was built in.
const NAMED: &str = "-Clink-arg=-Wl,-install_name,innards-test";
/// What programs look for in a VST3 on a Mac.
const DOORS: [&str; 3] = ["GetPluginFactory", "bundleEntry", "bundleExit"];

pub fn build(root: &Path) -> Result<()> {
    ensure!(cfg!(target_os = "macos"), "these can only be built on a Mac");
    let out = root.join("out/plugin");
    fs::create_dir_all(&out)?;

    let cargo = env::var_os("CARGO").unwrap_or("cargo".into());
    let to = env::var_os("CARGO_TARGET_DIR").map_or_else(|| root.join("target"), PathBuf::from);
    let mut build = Command::new(cargo);
    build.current_dir(root).args(["rustc", "--release", "-p", "innards-plugin", "--lib", "--", NAMED]).args(LINKED);
    build.env("CARGO_TARGET_DIR", &to).env("CARGO_ENCODED_RUSTFLAGS", remap(root)?.join("\x1f"));
    build.env("MACOSX_DEPLOYMENT_TARGET", OLDEST).env("INNARDS_BUILD", build_name(root));
    ensure!(build.status()?.success(), "the plugin doesn't compile");
    let library = to.join("release/libinnards_plugin.dylib");
    let target = if cfg!(target_arch = "aarch64") { "aarch64-apple-darwin" } else { "x86_64-apple-darwin" };
    let licences = licences::collect(root, "innards-plugin", target)?;

    // One library is both; only what is said about it differs.
    for (kind, about, doors) in [("component", about_unit(), &[MAKES][..]), ("vst3", String::new(), &DOORS[..])] {
        let bundle = out.join(format!("innards-test.{kind}"));
        let _ = fs::remove_dir_all(&bundle);
        let inside = bundle.join("Contents");
        let (macos, resources) = (inside.join("MacOS"), inside.join("Resources"));
        fs::create_dir_all(&macos)?;
        fs::create_dir_all(&resources)?;
        let program = macos.join("innards-test");
        fs::copy(&library, &program)?;
        runs_where_it_says(&program)?;
        fs::write(inside.join("Info.plist"), describe(kind, &about))?;
        fs::write(inside.join("PkgInfo"), "BNDL????")?;
        run("plutil", &["-lint", "-s"], &[&inside.join("Info.plist")])?;
        fs::copy(root.join("LICENSE"), resources.join("LICENSE"))?;
        fs::write(resources.join("licences.txt"), &licences)?;
        says_nothing_of_home(&files(&bundle)?)?;

        let signer = env::var(SIGN).ok().filter(|s| !s.is_empty());
        sign(&bundle, signer.as_deref(), &out)?;
        run("codesign", &["--verify", "--deep", "--strict"], &[&bundle])?;
        opens(&program, doors)?;
        println!("Built {}", bundle.display());
        let place = if kind == "vst3" { "VST3" } else { "Components" };
        println!("      it belongs into ~/Library/Audio/Plug-Ins/{place}");
    }
    println!("      for the first, try `auval -v {TYPE} {SUBTYPE} {MAKER}`");
    Ok(())
}

/// A folder that Windows and music programs take for one plugin.
pub fn build_for_windows(root: &Path) -> Result<()> {
    ensure!(cfg!(windows), "this one can only be built on Windows");
    let bundle = root.join("out/plugin/innards-test.vst3");
    let _ = fs::remove_dir_all(&bundle);
    let (programs, resources) = (bundle.join("Contents/x86_64-win"), bundle.join("Contents/Resources"));
    fs::create_dir_all(&programs)?;
    fs::create_dir_all(&resources)?;

    let cargo = env::var_os("CARGO").unwrap_or("cargo".into());
    let to = env::var_os("CARGO_TARGET_DIR").map_or_else(|| root.join("target"), PathBuf::from);
    // The same as in .cargo/config.toml, which doesn't count any more if there
    // are others.
    let mut flags = remap(root)?;
    flags.extend(["-Ctarget-feature=+crt-static".into(), "-Ctarget-cpu=x86-64-v3".into()]);
    let mut build = Command::new(cargo);
    build.current_dir(root).args(["build", "--release", "--locked", "-p", "innards-plugin", "--lib"]);
    build.env("CARGO_TARGET_DIR", &to).env("CARGO_ENCODED_RUSTFLAGS", flags.join("\x1f")).env("INNARDS_BUILD", build_name(root));
    ensure!(build.status()?.success(), "the plugin doesn't compile");
    fs::copy(to.join("release/innards_plugin.dll"), programs.join("innards-test.vst3"))?;
    fs::copy(root.join("LICENSE"), resources.join("LICENSE.txt"))?;
    fs::write(resources.join("licences.txt"), licences::collect(root, "innards-plugin", "x86_64-pc-windows-msvc")?)?;
    says_nothing_of_home(&files(&bundle)?)?;
    println!("Built {}", bundle.display());
    println!("      it belongs into C:\\Program Files\\Common Files\\VST3");
    Ok(())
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

/// Info.plist, with `more` in it.
fn describe(kind: &str, more: &str) -> String {
    let version = env!("CARGO_PKG_VERSION");
    let texts: String = [
        ("CFBundleDevelopmentRegion", "en"),
        ("CFBundleExecutable", "innards-test"),
        ("CFBundleIdentifier", &format!("{ID}.plugin.test.{kind}")),
        ("CFBundleInfoDictionaryVersion", "6.0"),
        ("CFBundleName", "innards test"),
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
         <plist version=\"1.0\"><dict>\n{texts}{more}</dict></plist>\n"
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
