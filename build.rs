//! Records what VCRust was built from, for `--version` and Help: About:
//! the commit and its date when built from git (none from a crates.io
//! package or a tarball), and the Rust compiler's version.

use std::{env, path::Path, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let commit = git(&["log", "-1", "--format=%h %cs"]).unwrap_or_default();
    println!("cargo:rustc-env=VCRUST_COMMIT={commit}");
    // Built again when `HEAD` moves: a checkout, or a commit on its branch.
    if !commit.is_empty() {
        let head = git(&["symbolic-ref", "-q", "HEAD"]);
        for name in ["HEAD", "packed-refs"].into_iter().chain(head.as_deref()) {
            if let Some(path) = git(&["rev-parse", "--git-path", name])
                && Path::new(&path).exists()
            {
                println!("cargo:rerun-if-changed={path}");
            }
        }
    }

    // `rustc 1.96.0 (f6e511eec 2026-11-26)`: the number.
    let rustc = env::var("RUSTC").unwrap_or_else(|_| "rustc".into());
    let rust = Command::new(rustc)
        .arg("--version")
        .output()
        .ok()
        .and_then(|out| String::from_utf8(out.stdout).ok())
        .and_then(|text| text.split_whitespace().nth(1).map(str::to_string))
        .unwrap_or_default();
    println!("cargo:rustc-env=VCRUST_RUSTC={rust}");
}

/// A git command's output, trimmed; `None` where git fails or is missing.
fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    let text = String::from_utf8(out.stdout).ok()?;
    let text = text.trim();
    (out.status.success() && !text.is_empty()).then(|| text.to_string())
}
