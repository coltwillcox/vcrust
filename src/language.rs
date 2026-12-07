//! Language modes, named as in VS Code's status bar.

use std::path::Path;

/// The language of a file, from its name or extension.
pub fn language_name(path: &Path) -> &'static str {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    match name.as_str() {
        "cargo.lock" => return "TOML",
        "dockerfile" | "containerfile" => return "Dockerfile",
        "makefile" | "gnumakefile" => return "Makefile",
        ".gitignore" | ".dockerignore" | ".ignore" => return "Ignore",
        ".gitattributes" => return "Git Attributes",
        ".bashrc" | ".bash_profile" | ".zshrc" | ".profile" => return "Shell Script",
        _ => {}
    }
    let extension = match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => extension,
        _ => "",
    };
    match extension {
        "rs" => "Rust",
        "toml" => "TOML",
        "md" | "markdown" => "Markdown",
        "json" => "JSON",
        "jsonc" => "JSON with Comments",
        "yaml" | "yml" => "YAML",
        "ini" | "cfg" | "conf" => "Ini",
        "py" | "pyw" => "Python",
        "go" => "Go",
        "js" | "mjs" | "cjs" => "JavaScript",
        "jsx" => "JavaScript JSX",
        "ts" | "mts" | "cts" => "TypeScript",
        "tsx" => "TypeScript JSX",
        "html" | "htm" => "HTML",
        "css" => "CSS",
        "scss" => "SCSS",
        "xml" | "svg" => "XML",
        "sh" | "bash" | "zsh" => "Shell Script",
        "ps1" | "psm1" => "PowerShell",
        "bat" | "cmd" => "Batch",
        "c" | "h" => "C",
        "cpp" | "cc" | "cxx" | "hpp" | "hh" => "C++",
        "cs" => "C#",
        "java" => "Java",
        "kt" | "kts" => "Kotlin",
        "swift" => "Swift",
        "rb" => "Ruby",
        "php" => "PHP",
        "lua" => "Lua",
        "sql" => "SQL",
        "dart" => "Dart",
        "diff" | "patch" => "Diff",
        "log" => "Log",
        _ => "Plain Text",
    }
}

/// The languages to pick from (Change Language Mode), each with a file
/// name it is found by, which picks its grammar.
pub const LANGUAGES: &[(&str, &str)] = &[
    ("Batch", "a.bat"),
    ("C", "a.c"),
    ("C#", "a.cs"),
    ("C++", "a.cpp"),
    ("CSS", "a.css"),
    ("Dart", "a.dart"),
    ("Diff", "a.diff"),
    ("Dockerfile", "Dockerfile"),
    ("Git Attributes", ".gitattributes"),
    ("Go", "a.go"),
    ("HTML", "a.html"),
    ("Ignore", ".gitignore"),
    ("Ini", "a.ini"),
    ("Java", "a.java"),
    ("JavaScript", "a.js"),
    ("JavaScript JSX", "a.jsx"),
    ("JSON", "a.json"),
    ("JSON with Comments", "a.jsonc"),
    ("Kotlin", "a.kt"),
    ("Log", "a.log"),
    ("Lua", "a.lua"),
    ("Makefile", "Makefile"),
    ("Markdown", "a.md"),
    ("PHP", "a.php"),
    ("Plain Text", "a.txt"),
    ("PowerShell", "a.ps1"),
    ("Python", "a.py"),
    ("Ruby", "a.rb"),
    ("Rust", "a.rs"),
    ("SCSS", "a.scss"),
    ("Shell Script", "a.sh"),
    ("SQL", "a.sql"),
    ("Swift", "a.swift"),
    ("TOML", "a.toml"),
    ("TypeScript", "a.ts"),
    ("TypeScript JSX", "a.tsx"),
    ("XML", "a.xml"),
    ("YAML", "a.yaml"),
];

/// A file name `language` is found by.
pub fn sample_name(language: &str) -> Option<&'static str> {
    LANGUAGES
        .iter()
        .find(|(name, _)| *name == language)
        .map(|&(_, sample)| sample)
}

/// A language's identifier, as VS Code names it in `languageId`s and its
/// snippet files (`rust.json`).
pub fn language_id(language: &str) -> String {
    match language {
        "C++" => "cpp".into(),
        "C#" => "csharp".into(),
        "JavaScript JSX" => "javascriptreact".into(),
        "TypeScript JSX" => "typescriptreact".into(),
        "JSON with Comments" => "jsonc".into(),
        "Shell Script" | "Bourne Again Shell (bash)" => "shellscript".into(),
        "Plain Text" => "plaintext".into(),
        "Batch" | "Batch File" => "bat".into(),
        "Git Attributes" => "gitattributes".into(),
        "Ignore" => "ignore".into(),
        other => other.to_lowercase().replace(' ', ""),
    }
}

/// How a language comments out a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Comment {
    /// A marker before the text, as `//`.
    Line(&'static str),
    /// Markers around the text, as `<!--` and `-->`.
    Block(&'static str, &'static str),
}

/// The comment markers of a language, by its name here or syntect's (for
/// files known only by their first line, as scripts).
pub fn comment(language: &str) -> Option<Comment> {
    Some(match language {
        "Rust" | "Go" | "JavaScript" | "JavaScript JSX" | "TypeScript" | "TypeScript JSX"
        | "JavaScript (Babel)" | "C" | "C++" | "C#" | "Java" | "Kotlin" | "Swift" | "PHP"
        | "Dart" | "SCSS" | "JSON with Comments" => Comment::Line("//"),
        "TOML"
        | "YAML"
        | "Python"
        | "Shell Script"
        | "Bourne Again Shell (bash)"
        | "PowerShell"
        | "Ruby"
        | "Makefile"
        | "Dockerfile"
        | "Ignore"
        | "Git Attributes"
        | "Perl"
        | "R" => Comment::Line("#"),
        "Ini" => Comment::Line(";"),
        "Lua" | "SQL" | "Haskell" => Comment::Line("--"),
        "Batch" | "Batch File" => Comment::Line("REM"),
        "HTML" | "XML" | "Markdown" => Comment::Block("<!--", "-->"),
        "CSS" => Comment::Block("/*", "*/"),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_language_to_pick_is_found_by_its_sample() {
        for &(name, sample) in LANGUAGES {
            assert_eq!(language_name(Path::new(sample)), name);
        }
    }

    #[test]
    fn names_by_file_name_and_extension() {
        let name = |p: &str| language_name(Path::new(p));
        assert_eq!(name("src/main.rs"), "Rust");
        assert_eq!(name("Cargo.lock"), "TOML");
        assert_eq!(name("Cargo.toml"), "TOML");
        assert_eq!(name(".gitignore"), "Ignore");
        assert_eq!(name("README.MD"), "Markdown");
        assert_eq!(name("LICENSE"), "Plain Text");
        assert_eq!(name(".rs"), "Plain Text", "a dotfile has no extension");
    }
}
