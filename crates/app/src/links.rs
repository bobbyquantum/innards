//! Where innards lives, for whoever wants to read it or to say what is wrong.

use crate::desk::Desk;
use crate::news;

pub const HOME: &str = "https://github.com/BobbyQuantum/innards";
/// The same for people.
pub const HOME_IS: &str = "github.com/BobbyQuantum/innards";

/// Leads to the newest release.
pub const LATEST: &str = "https://github.com/BobbyQuantum/innards/releases/latest";

/// The form for a new issue, with what one is always asked for filled in.
/// Everybody sees it there before they send it, and can take it out.
pub fn report() -> String {
    let on = if innards_host::WEB {
        "in a browser (which one?)".into()
    } else {
        format!("on {} {}", std::env::consts::OS, std::env::consts::ARCH)
    };
    let body = format!("What happened:\n\n\nWhat I did just before:\n\n\n---\ninnards {}, {on}\n", news::version());
    format!("{HOME}/issues/new?body={}", encoded(&body))
}

fn encoded(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => out.push(b as char),
            _ => out += &format!("%{b:02X}"),
        }
    }
    out
}

impl Desk {
    /// Show a page in the browser.
    pub fn visit(&mut self, url: &str) {
        if !self.is_offline() && !innards_host::visit(url) {
            self.complain(format!("No browser wanted to open. The address is {url}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_says_which_version_it_is_about() {
        let url = report();
        assert!(url.starts_with("https://github.com/BobbyQuantum/innards/issues/new?body=What%20happened%3A%0A"), "{url}");
        assert!(url.contains(&format!("innards%20{}", news::VERSION)), "{url}");
        assert!(url.bytes().all(|b| b.is_ascii_graphic()), "{url}");
        assert!(HOME.ends_with(HOME_IS));
    }

    #[test]
    fn nothing_that_ends_a_part_of_an_address_gets_through() {
        assert_eq!(encoded("a&b=c #é"), "a%26b%3Dc%20%23%C3%A9");
    }
}
