//! What this VCRust is: its version, and (from `build.rs`) the commit it
//! was built from and the Rust it was built with. Help: About shows it, as
//! VS Code's dialog does, with where it runs, and copies it for a report.

use std::path::Path;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The commit, `db018cd 2026-12-06`; `None` built from a package rather
/// than from git.
pub fn commit() -> Option<&'static str> {
    Some(env!("VCRUST_COMMIT")).filter(|commit| !commit.is_empty())
}

/// `vcrust --version`: `vcrust 0.10.0 (db018cd 2026-12-06)`, as rustc
/// gives its own.
pub fn version_line() -> String {
    match commit() {
        Some(commit) => format!("vcrust {VERSION} ({commit})"),
        None => format!("vcrust {VERSION}"),
    }
}

/// The Rust VCRust was built with, `1.96.0` (empty where unknown).
const RUST: &str = env!("VCRUST_RUSTC");

/// The dialog's buttons, left to right.
pub const BUTTONS: [&str; 2] = ["Copy", "OK"];

/// Help: About, while it shows.
pub struct About {
    /// What it says, a labelled line each.
    pub lines: Vec<(&'static str, String)>,
    /// The button `Enter` presses, by its index in [`BUTTONS`].
    pub button: usize,
}

impl About {
    /// What this VCRust is and where it runs: in a terminal with the kitty
    /// keyboard protocol on (`kitty_keys`) or not.
    pub fn new(kitty_keys: bool) -> Self {
        let mut lines = vec![("Version", VERSION.to_string())];
        if let Some(commit) = commit() {
            lines.push(("Commit", commit.to_string()));
        }
        if !RUST.is_empty() {
            lines.push(("Rust", RUST.to_string()));
        }
        lines.push((
            "OS",
            format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
        ));
        lines.push(("Terminal", terminal(kitty_keys)));
        lines.push(("Theme", crate::theme::palette().name.to_string()));
        if let Some(dir) = crate::paths::config_dir() {
            lines.push(("Config", tilde(&dir, crate::paths::home().as_deref())));
        }
        Self { lines, button: 1 }
    }

    /// What Copy puts on the clipboard: `Version: 0.10.0`, a line each.
    pub fn text(&self) -> String {
        let mut text: String = self
            .lines
            .iter()
            .map(|(label, value)| format!("{label}: {value}\n"))
            .collect();
        text.push_str(&format!("Repository: {}\n", repository()));
        text
    }

    /// The button to the right (`forward`) or the left, around the ends.
    pub fn step(&mut self, forward: bool) {
        let len = BUTTONS.len();
        self.button = if forward {
            (self.button + 1) % len
        } else {
            (self.button + len - 1) % len
        };
    }
}

/// `github.com/coltwillcox/vcrust`.
pub fn repository() -> &'static str {
    let url = env!("CARGO_PKG_REPOSITORY");
    url.strip_prefix("https://").unwrap_or(url)
}

/// The terminal's name (`TERM_PROGRAM`, else `TERM`), its colors and its
/// keys: `kitty · true color · kitty keyboard`.
fn terminal(kitty_keys: bool) -> String {
    let var = |name| std::env::var(name).ok().filter(|v: &String| !v.is_empty());
    let mut parts = vec![
        var("TERM_PROGRAM")
            .or_else(|| var("TERM"))
            .unwrap_or_else(|| "unknown".into()),
    ];
    parts.push(if crate::theme::truecolor_supported() {
        "true color".into()
    } else {
        "256 colors".into()
    });
    if kitty_keys {
        parts.push("kitty keyboard".into());
    }
    parts.join(" · ")
}

/// `path` with the home folder as `~`.
fn tilde(path: &Path, home: Option<&Path>) -> String {
    match home.and_then(|home| path.strip_prefix(home).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".into(),
        Some(rest) => format!("~{}{}", std::path::MAIN_SEPARATOR, rest.display()),
        None => path.display().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_version_line_names_the_commit_when_there_is_one() {
        let line = version_line();
        assert!(line.starts_with(&format!("vcrust {VERSION}")), "{line}");
        match commit() {
            Some(commit) => {
                assert!(line.ends_with(&format!("({commit})")), "{line}");
                // A short hash and a date.
                let (hash, date) = commit.split_once(' ').unwrap();
                assert!(hash.len() >= 7 && hash.chars().all(|c| c.is_ascii_hexdigit()));
                assert_eq!(date.len(), 10, "{date}");
            }
            None => assert_eq!(line, format!("vcrust {VERSION}")),
        }
    }

    #[test]
    fn about_says_what_and_where_and_copies_it() {
        let about = About::new(true);
        let labels: Vec<&str> = about.lines.iter().map(|(label, _)| *label).collect();
        for label in ["Version", "OS", "Terminal", "Theme"] {
            assert!(labels.contains(&label), "{label} in {labels:?}");
        }
        let terminal = &about.lines[labels.iter().position(|&l| l == "Terminal").unwrap()].1;
        assert!(terminal.ends_with("kitty keyboard"), "{terminal}");
        let text = about.text();
        assert!(text.starts_with(&format!("Version: {VERSION}\n")), "{text}");
        assert!(text.ends_with("Repository: github.com/coltwillcox/vcrust\n"));

        let mut about = about;
        assert_eq!(BUTTONS[about.button], "OK");
        about.step(true);
        assert_eq!(BUTTONS[about.button], "Copy", "around the end");
        about.step(false);
        assert_eq!(BUTTONS[about.button], "OK");
    }

    #[test]
    fn the_home_folder_is_a_tilde() {
        let home = Path::new("/home/me");
        let sep = std::path::MAIN_SEPARATOR;
        assert_eq!(
            tilde(Path::new("/home/me/.config/vcrust"), Some(home)),
            format!("~{sep}.config/vcrust")
        );
        assert_eq!(tilde(Path::new("/etc/vcrust"), Some(home)), "/etc/vcrust");
        assert_eq!(tilde(home, Some(home)), "~");
    }
}
