//! What Windows wants to find inside a program: its icon, its name and
//! version, and what it can deal with. Elsewhere this does nothing.
//!
//! The linker takes these in a simple file (`.res`), written here directly,
//! so that nobody needs the tool that usually makes it.

use std::path::PathBuf;
use std::{env, fs};

const ICON: u16 = 3;
const ICONS: u16 = 14;
const VERSION: u16 = 16;
const MANIFEST: u16 = 24;
/// English (US), Unicode.
const LANGUAGE: u16 = 0x0409;
const UNICODE: u16 = 1200;

/// Buttons in the style of this century, letters of all languages, long paths.
const ABLE: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
<dependency><dependentAssembly><assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/></dependentAssembly></dependency>
<compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1"><application><supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/></application></compatibility>
<application xmlns="urn:schemas-microsoft-com:asm.v3"><windowsSettings>
<activeCodePage xmlns="http://schemas.microsoft.com/SMI/2019/WindowsSettings">UTF-8</activeCodePage>
<longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
</windowsSettings></application>
<trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges><requestedExecutionLevel level="asInvoker" uiAccess="false"/></requestedPrivileges></security></trustInfo>
</assembly>
"#;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=innards.ico");
    let is = |what: &str, value: &str| env::var(what).is_ok_and(|v| v == value);
    if !is("CARGO_CFG_TARGET_OS", "windows") || !is("CARGO_CFG_TARGET_ENV", "msvc") {
        return;
    }
    let mut res = Vec::new();
    // Says that what follows is of the newer kind.
    add(&mut res, 0, 0, &[]);
    icon(&mut res, &fs::read("innards.ico").expect("crates/app/innards.ico"));
    add(&mut res, VERSION, 1, &version());
    add(&mut res, MANIFEST, 1, ABLE.as_bytes());
    let to = PathBuf::from(env::var_os("OUT_DIR").expect("cargo says where")).join("innards.res");
    fs::write(&to, res).expect("a file for the linker");
    println!("cargo:rustc-link-arg-bins={}", to.display());
    // Libraries of Windows come from Windows, and not from the folder that the
    // program was downloaded to: there might be others of the same name, and
    // sometimes it has the rights of an administrator.
    println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
}

fn add(res: &mut Vec<u8>, kind: u16, id: u16, data: &[u8]) {
    res.extend((data.len() as u32).to_le_bytes());
    res.extend(32u32.to_le_bytes());
    for x in [0xffff, kind, 0xffff, id, 0, 0, 0, if kind == 0 { 0 } else { LANGUAGE }, 0, 0, 0, 0] {
        res.extend(x.to_le_bytes());
    }
    res.extend(data);
    pad(res);
}

fn pad(v: &mut Vec<u8>) {
    v.resize(v.len().next_multiple_of(4), 0);
}

/// The pictures one by one, then the list of them.
fn icon(res: &mut Vec<u8>, ico: &[u8]) {
    let number = |at: usize| u32::from_le_bytes(ico[at..at + 4].try_into().unwrap()) as usize;
    let mut list = ico[..6].to_vec();
    for i in 0..ico[4] as usize {
        let entry = 6 + 16 * i;
        let id = i as u16 + 1;
        add(res, ICON, id, &ico[number(entry + 12)..][..number(entry + 8)]);
        // Where it was in the file becomes which one it is.
        list.extend(&ico[entry..entry + 12]);
        list.extend(id.to_le_bytes());
    }
    add(res, ICONS, 1, &list);
}

fn version() -> Vec<u8> {
    let part = |n: &str| env::var(format!("CARGO_PKG_VERSION_{n}")).ok().and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
    let (high, low) = (part("MAJOR") << 16 | part("MINOR"), part("PATCH") << 16);
    // A signature, its version, the program's twice, and that it is a program
    // for Windows.
    let fixed = [0xfeef_04bd, 0x0001_0000, high, low, high, low, 0x3f, 0, 0x0004_0004, 1, 0, 0, 0u32];
    let fixed: Vec<u8> = fixed.iter().flat_map(|x| x.to_le_bytes()).collect();
    let text = env::var("CARGO_PKG_VERSION").unwrap_or_default();
    let words = [
        ("FileDescription", "innards"),
        ("ProductName", "innards"),
        ("InternalName", "innards"),
        ("OriginalFilename", "innards.exe"),
        ("FileVersion", &text),
        ("ProductVersion", &text),
    ];
    let words = words.map(|(name, value)| {
        let wide: Vec<u8> = value.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
        node(name, wide.len() / 2, true, &wide, &[])
    });
    let table = node(&format!("{LANGUAGE:04x}{UNICODE:04x}"), 0, true, &[], &words);
    let known = [LANGUAGE.to_le_bytes(), UNICODE.to_le_bytes()].concat();
    let known = node("VarFileInfo", 0, true, &[], &[node("Translation", known.len(), false, &known, &[])]);
    node("VS_VERSION_INFO", fixed.len(), false, &fixed, &[node("StringFileInfo", 0, true, &[], &[table]), known])
}

/// `size`: in letters for text, in bytes for anything else.
fn node(name: &str, size: usize, text: bool, value: &[u8], inside: &[Vec<u8>]) -> Vec<u8> {
    let mut v = vec![0, 0];
    v.extend((size as u16).to_le_bytes());
    v.extend((text as u16).to_le_bytes());
    v.extend(name.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
    pad(&mut v);
    v.extend(value);
    for i in inside {
        pad(&mut v);
        v.extend(i);
    }
    let len = v.len() as u16;
    v[..2].copy_from_slice(&len.to_le_bytes());
    v
}
