//! `cargo mac plugin`: the trial of an instrument for other music programs,
//! as an Audio Unit. `cargo web plugin` on Windows: the same as a VST3. See
//! docs/PLUGIN.md.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs};

use anyhow::{Result, ensure};

use crate::mac::{ID, OLDEST, SIGN, runs_where_it_says, sign};
use crate::{build_name, files, licences, remap, run, says_nothing_of_home};

/// The same as in `crates/plugin/src/au.rs`; a test compares them.
const TYPE: &str = "aumu";
const SUBTYPE: &str = "tst1";
const MAKER: &str = "Inrd";
const NAME: &str = "innards: prism (test)";
const MAKES: &str = "innards_audio_unit";

pub fn build(root: &Path) -> Result<()> {
    ensure!(cfg!(target_os = "macos"), "an Audio Unit can only be built on a Mac");
    let out = root.join("out/plugin");
    let bundle = out.join("innards-test.component");
    let _ = fs::remove_dir_all(&bundle);
    let inside = bundle.join("Contents");
    let (macos, resources) = (inside.join("MacOS"), inside.join("Resources"));
    fs::create_dir_all(&macos)?;
    fs::create_dir_all(&resources)?;

    let cargo = env::var_os("CARGO").unwrap_or("cargo".into());
    let to = env::var_os("CARGO_TARGET_DIR").map_or_else(|| root.join("target"), PathBuf::from);
    let mut build = Command::new(cargo);
    build.current_dir(root).args(["build", "--release", "-p", "innards-plugin", "--lib"]);
    build.env("CARGO_TARGET_DIR", &to).env("CARGO_ENCODED_RUSTFLAGS", remap(root)?.join("\x1f"));
    build.env("MACOSX_DEPLOYMENT_TARGET", OLDEST).env("INNARDS_BUILD", build_name(root));
    ensure!(build.status()?.success(), "the plugin doesn't compile");
    let program = macos.join("innards-test");
    fs::copy(to.join("release/libinnards_plugin.dylib"), &program)?;
    run("install_name_tool", &["-id", "innards-test"], &[&program])?;
    runs_where_it_says(&program)?;
    let names = run("nm", &["-gU"], &[&program])?;
    ensure!(names.lines().any(|l| l.ends_with(&format!(" _{MAKES}"))), "macOS wouldn't find {MAKES} in it");

    fs::write(inside.join("Info.plist"), about(env!("CARGO_PKG_VERSION")))?;
    fs::write(inside.join("PkgInfo"), "BNDL????")?;
    run("plutil", &["-lint", "-s"], &[&inside.join("Info.plist")])?;
    fs::copy(root.join("LICENSE"), resources.join("LICENSE"))?;
    let target = if cfg!(target_arch = "aarch64") { "aarch64-apple-darwin" } else { "x86_64-apple-darwin" };
    fs::write(resources.join("licences.txt"), licences::collect(root, "innards-plugin", target)?)?;
    says_nothing_of_home(&files(&bundle)?)?;

    let signer = env::var(SIGN).ok().filter(|s| !s.is_empty());
    sign(&bundle, signer.as_deref(), &out)?;
    run("codesign", &["--verify", "--deep", "--strict"], &[&bundle])?;
    println!("Built {}", bundle.display());
    println!("      it belongs into ~/Library/Audio/Plug-Ins/Components");
    println!("      then try `auval -v {TYPE} {SUBTYPE} {MAKER}`");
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

/// Info.plist
fn about(version: &str) -> String {
    let texts: String = [
        ("CFBundleDevelopmentRegion", "en"),
        ("CFBundleExecutable", "innards-test"),
        ("CFBundleIdentifier", &format!("{ID}.plugin.test")),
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
         <plist version=\"1.0\"><dict>\n{texts}\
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
         </dict></array>\n\
         </dict></plist>\n",
        number(version)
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
