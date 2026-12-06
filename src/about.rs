//! What this VCRust is: its version, and (from `build.rs`) the commit it
//! was built from and the Rust it was built with.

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
}
