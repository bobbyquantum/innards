//! `cargo mac`: `innards.app`, and a disk image to give to people. Made with
//! what macOS and Apple's command line tools bring. See docs/RELEASE.md.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs};

use anyhow::{Result, ensure};

use crate::{build_name, files, finder, icon, licences, plugin, remap, run, says_nothing_of_home};

/// The oldest macOS it runs on: the first one for Apple's own processors.
pub const OLDEST: &str = "11.0";
/// How everything for a Mac is linked.
///
/// Recording what other programs play needs macOS 14.2, and is there because
/// the sound library can do it. innards never does. A weak link lets it start
/// on a Mac that lacks it.
///
/// What only a debugger needs is left out by the linker. Rust would take it out
/// afterwards, and sometimes leaves a file that macOS doesn't open.
pub const LINKED: [&str; 3] = ["-Clink-arg=-Wl,-weak_framework,CoreAudio", "-Cstrip=none", "-Clink-arg=-Wl,-S"];
/// Whose signature: the name of a "Developer ID Application" identity in the
/// keychain.
pub const SIGN: &str = "INNARDS_SIGN";
/// What `notarytool store-credentials` called the login at Apple.
const NOTARY: &str = "INNARDS_NOTARY";
pub const ID: &str = "observer.quantum.innards";
/// Only asked for with a signature that Apple knows; without it no program
/// signed like that may listen.
const ENTITLEMENTS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict><key>com.apple.security.device.audio-input</key><true/></dict></plist>
"#;

pub fn build(root: &Path) -> Result<()> {
    ensure!(cfg!(target_os = "macos"), "a Mac app can only be built on a Mac");
    let out = root.join("out/mac");
    let work = out.join("work");
    let _ = fs::remove_dir_all(&work);
    fs::create_dir_all(&work)?;
    let app = out.join("innards.app");
    let _ = fs::remove_dir_all(&app);
    let inside = app.join("Contents");
    let (macos, resources) = (inside.join("MacOS"), inside.join("Resources"));
    fs::create_dir_all(&macos)?;
    fs::create_dir_all(&resources)?;

    let program = macos.join("innards");
    let targets = targets();
    let name = build_name(root);
    let mut built = Vec::new();
    for t in &targets {
        built.push(compile(root, t, &name)?);
    }
    let mut to = vec![Path::new("-create"), Path::new("-output"), &program];
    to.extend(built.iter().map(PathBuf::as_path));
    run("lipo", &[], &to)?;
    runs_where_it_says(&program)?;

    let version = env!("CARGO_PKG_VERSION");
    fs::write(inside.join("Info.plist"), about(version))?;
    fs::write(inside.join("PkgInfo"), "APPL????")?;
    run("plutil", &["-lint", "-s"], &[&inside.join("Info.plist")])?;
    icon::write(&fs::read_to_string(root.join("crates/web/page/icon.svg"))?, &resources.join("innards.icns"))?;
    fs::copy(root.join("LICENSE"), resources.join("LICENSE"))?;
    fs::write(resources.join("licences.txt"), licences::collect(root, "innards", targets[0])?)?;
    // Signed before the app, which vouches for it. innards puts a copy where
    // other music programs look for it.
    let plugins = inside.join("PlugIns");
    fs::create_dir_all(&plugins)?;
    plugin::for_the_app(root, &plugins, &work)?;
    says_nothing_of_home(&files(&app)?)?;

    let signer = env::var(SIGN).ok().filter(|s| !s.is_empty());
    sign(&app, signer.as_deref(), &work)?;
    run("codesign", &["--verify", "--deep", "--strict"], &[&app])?;
    let said = Command::new(&program).arg("help").current_dir("/").output()?;
    ensure!(said.status.success(), "it doesn't start: {}", String::from_utf8_lossy(&said.stderr));

    let image = out.join(format!("innards-{version}.dmg"));
    // Apple's rules are met only with a login there, see `notarise`.
    let trusted = signer.is_some() && env::var(NOTARY).is_ok_and(|s| !s.is_empty());
    pack(&app, &image, &work, !trusted)?;
    let mut known = false;
    if let Some(s) = &signer {
        run("codesign", &["--force", "--timestamp", "--sign", s], &[&image])?;
        known = notarise(&image)?;
    }
    fs::remove_dir_all(work)?;
    println!("Built {}", app.display());
    println!("      {}, {:.1} MB", image.display(), fs::metadata(&image)?.len() as f64 / 1e6);
    println!("      {}, build {}, for macOS {OLDEST} and later", version, if name.is_empty() { "unknown" } else { &name });
    match targets[..] {
        [one] => println!("      only for {}; for all Macs: rustup target add {}", processor(one), other(one)),
        _ => println!("      for Apple silicon and Intel"),
    }
    match (signer, known) {
        (Some(s), true) => println!("      signed by “{s}” and notarised: opens on any Mac"),
        (Some(s), false) => println!("      signed by “{s}”, but not notarised ({NOTARY}): Macs will ask before they open it"),
        _ => println!("      signed ad hoc, by nobody in particular ({SIGN}): each Mac has to allow it once, see README.md"),
    }
    Ok(())
}

const APPLE: &str = "aarch64-apple-darwin";
const INTEL: &str = "x86_64-apple-darwin";

fn processor(target: &str) -> &str {
    if target == APPLE { "Apple silicon" } else { "Intel" }
}

fn other(target: &str) -> &str {
    if target == APPLE { INTEL } else { APPLE }
}

/// This Mac's own first, and the other one if Rust can build for it.
pub fn targets() -> Vec<&'static str> {
    let out = Command::new("rustc").args(["--print", "sysroot"]).output();
    let root = out.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    let there = |t: &&str| Path::new(&root).join("lib/rustlib").join(t).join("lib").is_dir();
    let own = if cfg!(target_arch = "aarch64") { APPLE } else { INTEL };
    [own].into_iter().chain([APPLE, INTEL].into_iter().filter(|t| *t != own).filter(there)).collect()
}

fn compile(root: &Path, target: &str, name: &str) -> Result<PathBuf> {
    let cargo = env::var_os("CARGO").unwrap_or("cargo".into());
    let to = env::var_os("CARGO_TARGET_DIR").map_or_else(|| root.join("target"), PathBuf::from);
    let mut flags = remap(root)?;
    flags.extend(LINKED.map(String::from));
    let mut build = Command::new(cargo);
    build.current_dir(root).args(["build", "--release", "-p", "innards", "--bin", "innards", "--target", target]);
    build.env("CARGO_TARGET_DIR", &to).env("CARGO_ENCODED_RUSTFLAGS", flags.join("\x1f"));
    build.env("MACOSX_DEPLOYMENT_TARGET", OLDEST).env("INNARDS_BUILD", name);
    ensure!(build.status()?.success(), "innards doesn't compile");
    Ok(to.join(target).join("release/innards"))
}

/// What the program needs of macOS is what Info.plist will promise.
pub fn runs_where_it_says(program: &Path) -> Result<()> {
    let built = run("vtool", &["-show-build"], &[program])?;
    let oldest: Vec<&str> = built.lines().filter_map(|l| l.trim().strip_prefix("minos ")).collect();
    ensure!(!oldest.is_empty() && oldest.iter().all(|o| *o == OLDEST), "built for macOS {oldest:?} instead of {OLDEST}");
    let names = run("nm", &["-um"], &[program])?;
    // A Mac without one of these wouldn't even start the program.
    let new = names.lines().find(|l| l.contains("(from CoreAudio)") && !l.contains("weak"));
    ensure!(new.is_none(), "needs a newer macOS than {OLDEST}: {}", new.unwrap_or_default());
    Ok(())
}

pub fn sign(app: &Path, signer: Option<&str>, work: &Path) -> Result<()> {
    let Some(s) = signer else {
        run("codesign", &["--force", "--sign", "-"], &[app])?;
        return Ok(());
    };
    let rights = work.join("innards.entitlements");
    fs::write(&rights, ENTITLEMENTS)?;
    let args = ["--force", "--timestamp", "--options", "runtime", "--sign", s, "--entitlements"];
    run("codesign", &args, &[&rights, app])?;
    Ok(())
}

/// Have Apple look at it, and staple the answer to it so that Macs without a
/// network can read it, too. False if nobody said how to log in there.
fn notarise(image: &Path) -> Result<bool> {
    let Some(login) = env::var(NOTARY).ok().filter(|s| !s.is_empty()) else { return Ok(false) };
    println!("Waiting for Apple to look at it …");
    let said = run("xcrun", &["notarytool", "submit", "--wait", "--keychain-profile", &login], &[image])?;
    // It also ends well when the answer is no.
    ensure!(said.contains("status: Accepted"), "Apple said:\n{said}");
    run("xcrun", &["stapler", "staple"], &[image])?;
    Ok(true)
}

/// What helps where macOS refuses to open it.
const HELP: &str = "If it won't open.txt";

/// The image with the app and the way to Applications.
fn pack(app: &Path, image: &Path, work: &Path, help: bool) -> Result<()> {
    let folder = work.join("image");
    fs::create_dir_all(&folder)?;
    // Keeps all that belongs to a Mac file.
    run("ditto", &[], &[app, &folder.join("innards.app")])?;
    #[cfg(unix)]
    std::os::unix::fs::symlink("/Applications", folder.join("Applications"))?;
    let (w, h) = finder::WINDOW;
    let y = h / 2 - 20;
    let mut things = vec![("innards.app", (w / 4, y)), ("Applications", (w * 3 / 4, y))];
    if help {
        fs::write(folder.join(HELP), include_str!("wont-open.txt"))?;
        things.push((HELP, (w / 2, h - 10 + finder::ICON / 2)));
    }
    let room = if help { finder::ICON + 40 } else { 0 };
    fs::write(folder.join(".DS_Store"), finder::layout(h + room, &things)?)?;
    let _ = fs::remove_file(image);
    let args = ["create", "-quiet", "-volname", "innards", "-fs", "HFS+", "-format", "ULMO", "-srcfolder"];
    run("hdiutil", &args, &[&folder, image])?;
    Ok(())
}

/// A kind of file that innards made up.
struct Own {
    ending: &'static str,
    what: &'static str,
    /// Changes such files, or only takes them in.
    role: &'static str,
}

const OWN: [Own; 3] = [
    Own { ending: "innards", what: "innards song", role: "Editor" },
    Own { ending: "organ", what: "innards instrument", role: "Viewer" },
    Own { ending: "transplant", what: "innards instruments", role: "Viewer" },
];

/// Kinds that others know better what to do with.
const TAKEN: [(&str, &str); 2] = [("MIDI file", "public.midi-audio"), ("WAV audio", "com.microsoft.waveform-audio")];

fn id(o: &Own) -> String {
    format!("{ID}.{}", if o.ending == "innards" { "song" } else { o.ending })
}

/// Info.plist
fn about(version: &str) -> String {
    let own = OWN.iter().map(|o| {
        format!(
            "<dict><key>CFBundleTypeName</key><string>{}</string><key>CFBundleTypeRole</key><string>{}</string>\
             <key>LSHandlerRank</key><string>Owner</string>\
             <key>LSItemContentTypes</key><array><string>{}</string></array></dict>\n",
            o.what,
            o.role,
            id(o)
        )
    });
    let taken = TAKEN.iter().map(|(what, kind)| {
        format!(
            "<dict><key>CFBundleTypeName</key><string>{what}</string><key>CFBundleTypeRole</key><string>Viewer</string>\
             <key>LSHandlerRank</key><string>Alternate</string>\
             <key>LSItemContentTypes</key><array><string>{kind}</string></array></dict>\n"
        )
    });
    let documents: String = own.chain(taken).collect();
    let kinds: String = OWN
        .iter()
        .map(|o| {
            format!(
                "<dict><key>UTTypeIdentifier</key><string>{}</string><key>UTTypeDescription</key><string>{}</string>\
                 <key>UTTypeConformsTo</key><array><string>public.data</string><string>public.content</string></array>\
                 <key>UTTypeIcons</key><dict><key>UTTypeIconText</key><string>{ending}</string></dict>\
                 <key>UTTypeTagSpecification</key><dict><key>public.filename-extension</key><array><string>{ending}</string></array></dict></dict>\n",
                id(o),
                o.what,
                ending = o.ending
            )
        })
        .collect();
    let mut texts = String::new();
    for (key, text) in [
        ("CFBundleDevelopmentRegion", "en"),
        ("CFBundleDisplayName", "innards"),
        ("CFBundleExecutable", "innards"),
        ("CFBundleIconFile", "innards"),
        ("CFBundleIdentifier", ID),
        ("CFBundleInfoDictionaryVersion", "6.0"),
        ("CFBundleName", "innards"),
        ("CFBundlePackageType", "APPL"),
        ("CFBundleShortVersionString", version),
        ("CFBundleVersion", version),
        ("LSApplicationCategoryType", "public.app-category.music"),
        ("LSMinimumSystemVersion", OLDEST),
        ("NSMicrophoneUsageDescription", "To record you, and to play your voice or your instrument through the devices of a track. The sound stays on this Mac."),
        ("NSPrincipalClass", "NSApplication"),
    ] {
        texts += &format!("<key>{key}</key><string>{text}</string>\n");
    }
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\"><dict>\n{texts}\
         <key>NSHighResolutionCapable</key><true/>\n\
         <key>NSSupportsAutomaticGraphicsSwitching</key><true/>\n\
         <key>CFBundleDocumentTypes</key><array>\n{documents}</array>\n\
         <key>UTExportedTypeDeclarations</key><array>\n{kinds}</array>\n\
         </dict></plist>\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_app_says_what_it_opens() {
        let text = about("1.2.3");
        for o in &OWN {
            // Once as a document, once as a kind.
            assert_eq!(text.matches(&format!("<string>{}</string>", id(o))).count(), 2, "{}", o.ending);
        }
        assert!(OWN.iter().any(|o| o.ending == innards_song::file::EXTENSION));
        assert_eq!(text.matches("<dict>").count(), text.matches("</dict>").count());
        assert_eq!(text.matches("<string>1.2.3</string>").count(), 2);
        assert!(ID.is_ascii() && !text.contains("public.zip"));
    }
}
