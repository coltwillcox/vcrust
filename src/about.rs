//! Version, commit and rustc (from `build.rs`), for Help: About and
//! `--version`.

use std::path::Path;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// `db018cd 2026-12-06`; `None` if not built from git.
pub fn commit() -> Option<&'static str> {
    Some(env!("VCRUST_COMMIT")).filter(|commit| !commit.is_empty())
}

/// `vcrust 0.10.0 (db018cd 2026-12-06)`.
pub fn version_line() -> String {
    match commit() {
        Some(commit) => format!("vcrust {VERSION} ({commit})"),
        None => format!("vcrust {VERSION}"),
    }
}

/// `1.96.0`, or empty.
const RUST: &str = env!("VCRUST_RUSTC");

/// Left to right.
pub const BUTTONS: [&str; 2] = ["Copy", "OK"];

/// The Help: About dialog.
pub struct About {
    /// Labelled lines.
    pub lines: Vec<(&'static str, String)>,
    /// Index into [`BUTTONS`] for Enter.
    pub button: usize,
}

impl About {
    /// Builds the dialog; `kitty_keys`: the kitty keyboard protocol is on.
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

    /// Copy's text, one `Label: value` per line.
    pub fn text(&self) -> String {
        let mut text: String = self
            .lines
            .iter()
            .map(|(label, value)| format!("{label}: {value}\n"))
            .collect();
        text.push_str(&format!("Repository: {}\n", repository()));
        text
    }

    /// Moves the button selection, wrapping.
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

/// `TERM_PROGRAM` or `TERM`, colors and keyboard, e.g. `kitty · true color ·
/// kitty keyboard`.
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

/// `path` with `~` for home.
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
