use std::io::Write;
use std::process::{Command, Stdio};

/// Where cut and copied text goes. The window uses the system's clipboard,
/// the headless driver a [`MemoryClipboard`].
pub trait Clipboard {
    fn get(&mut self) -> String;
    fn set(&mut self, text: &str);
}

#[derive(Default)]
pub struct MemoryClipboard(pub String);

impl Clipboard for MemoryClipboard {
    fn get(&mut self) -> String {
        self.0.clone()
    }
    fn set(&mut self, text: &str) {
        self.0 = text.to_string();
    }
}

/// The system clipboard through the platform's command line tools: rare and
/// short operations, not worth a dependency.
#[derive(Default)]
pub struct SystemClipboard {
    /// Used if the tools are missing.
    fallback: String,
}

#[cfg(target_os = "macos")]
const TOOLS: (&[&str], &[&str]) = (&["pbpaste"], &["pbcopy"]);
#[cfg(target_os = "windows")]
const TOOLS: (&[&str], &[&str]) = (
    &["powershell", "-NoProfile", "-Command", "Get-Clipboard"],
    &["clip"],
);
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
const TOOLS: (&[&str], &[&str]) = (
    &["xclip", "-selection", "clipboard", "-o"],
    &["xclip", "-selection", "clipboard"],
);

fn tool(args: &[&str]) -> Command {
    let mut c = Command::new(args[0]);
    // pbcopy decides the encoding from the locale, which apps started from
    // the Finder don't have.
    c.args(&args[1..]).env("LC_CTYPE", "UTF-8");
    c
}

impl Clipboard for SystemClipboard {
    fn get(&mut self) -> String {
        match tool(TOOLS.0).stderr(Stdio::null()).output() {
            Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout).into_owned(),
            _ => self.fallback.clone(),
        }
    }
    fn set(&mut self, text: &str) {
        self.fallback = text.to_string();
        let child = tool(TOOLS.1)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        if let Ok(mut child) = child {
            if let Some(mut stdin) = child.stdin.take() {
                // The fallback above still has the text if this fails.
                let _ = stdin.write_all(text.as_bytes());
            }
            let _ = child.wait();
        }
    }
}
