//! `cargo web windows`: `innards.exe`, one file that needs no installer. The
//! plugin for other music programs hangs at its end, and innards itself puts it
//! in its place (`crates/app/src/plugin.rs`).

use std::fs;
use std::path::Path;
use std::process::Command;

use anyhow::{Result, ensure};
use innards::plugin::Source;

use crate::{licences, plugin, says_nothing_of_home};

pub fn build(root: &Path) -> Result<()> {
    let bundle = plugin::build_for_windows(root)?;
    let built = plugin::compile_for_windows(root, &["-p", "innards", "--bin", "innards"])?;
    let out = root.join("out/windows");
    let _ = fs::remove_dir_all(&out);
    fs::create_dir_all(&out)?;
    let program = out.join("innards.exe");
    fs::write(&program, plugin::add_to(fs::read(built.join("innards.exe"))?, &bundle)?)?;
    says_nothing_of_home(std::slice::from_ref(&program))?;
    let said = Command::new(&program).arg("help").output()?;
    ensure!(said.status.success(), "it doesn't start: {}", String::from_utf8_lossy(&said.stderr));
    let found = Source::Behind(program.clone()).version();
    ensure!(found.is_some(), "it doesn't find its plugin");
    fs::copy(root.join("LICENSE"), out.join("LICENSE.txt"))?;
    fs::write(out.join("licences.txt"), licences::collect(root, "innards", "x86_64-pc-windows-msvc")?)?;
    println!("Built {}, {:.1} MB", program.display(), fs::metadata(&program)?.len() as f64 / 1e6);
    println!("      with the plugin {}", found.unwrap_or_default());
    Ok(())
}
