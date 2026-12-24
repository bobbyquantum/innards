//! What the libraries in a program ask for in return: that their notices come
//! along. They are read from their own sources at every build.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs};

use anyhow::{Context, Result, ensure};

/// For one of our packages and all that it is made of.
pub fn collect(root: &Path, package: &str, target: &str) -> Result<String> {
    let cargo = env::var_os("CARGO").unwrap_or("cargo".into());
    let args = ["tree", "-p", package, "--target", target, "-e", "normal", "--prefix", "none", "--no-dedupe", "-f", "{p}|{l}"];
    let out = Command::new(cargo).current_dir(root).args(args).output()?;
    ensure!(out.status.success(), "cargo tree: {}", String::from_utf8_lossy(&out.stderr));
    let mut packages: Vec<(String, String)> = String::from_utf8(out.stdout)?
        .lines()
        .filter(|l| !l.starts_with("innards"))
        .filter_map(|l| {
            let (name, licence) = l.split_once('|')?;
            let mut words = name.split(' ');
            Some((format!("{}-{}", words.next()?, words.next()?.trim_start_matches('v')), licence.to_string()))
        })
        .collect();
    packages.sort();
    packages.dedup();

    let mut text = String::from(
        "innards is under the MIT licence:\nhttps://github.com/BobbyQuantum/innards\n\nIt is built with Rust, whose standard library is under MIT or Apache-2.0\n(https://github.com/rust-lang/rust), and with these libraries:\n\n",
    );
    let sources = sources()?;
    // Many share a text to the letter: it is printed once.
    let mut texts: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (package, licence) in &packages {
        ensure!(!licence.is_empty(), "{package} names no licence");
        text += &format!("  {package}  {licence}\n");
        let folder = sources.iter().map(|s| s.join(package)).find(|f| f.is_dir()).with_context(|| format!("no source of {package}"))?;
        for f in notices(&folder)? {
            texts.entry(fs::read_to_string(f)?.replace("\r\n", "\n").trim().to_string()).or_default().push(package.clone());
        }
    }
    for (notice, mut of) in texts {
        of.dedup();
        text += &format!("\n\n{}\n{}\n\n{notice}\n", "-".repeat(72), of.join(", "));
    }
    Ok(text)
}

fn sources() -> Result<Vec<PathBuf>> {
    let home = env::home_dir().context("no home folder")?;
    let cargo = env::var_os("CARGO_HOME").map_or_else(|| home.join(".cargo"), PathBuf::from);
    Ok(fs::read_dir(cargo.join("registry/src"))?.filter_map(|f| Some(f.ok()?.path())).collect())
}

fn notices(folder: &Path) -> Result<Vec<PathBuf>> {
    let mut all: Vec<PathBuf> = fs::read_dir(folder)?
        .filter_map(|f| Some(f.ok()?.path()))
        .filter(|f| {
            let name = f.file_name().unwrap_or_default().to_string_lossy().to_uppercase();
            f.is_file() && ["LICENSE", "LICENCE", "COPYING", "NOTICE", "COPYRIGHT"].iter().any(|n| name.starts_with(n))
        })
        .collect();
    all.sort();
    Ok(all)
}
