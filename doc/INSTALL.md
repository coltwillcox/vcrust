# 🛠️ VCRust - Install

Installing from source or a release, the command line, and what VCRust is
built on.

## 📦 From source

```bash
# Straight from GitHub
cargo install --locked --git https://github.com/coltwillcox/vcrust
```

*`--locked` builds with the exact dependency versions VCRust was tested against. The binary lands in `~/.cargo/bin`.*

*Reading git needs nothing more; staging, committing and switching branches need the `git` command on the `PATH`, as in VS Code.*

```bash
# Clone the future
git clone https://github.com/coltwillcox/vcrust.git
cd vcrust

# Compile with cargo
cargo build --release

# Insert the tape
cargo run --release -- ~/code/project
```

`cargo test` runs the tests. Timings for a 100,000-line file (opening, highlighting, typing, scrolling, search, diff) are ignored tests, run optimized and one at a time:

```bash
cargo test --release perf_ -- --ignored --nocapture --test-threads=1
```

Two more are fuzz tests. `pure_functions_on_random_input` feeds random text to the parsers (settings, markdown, snippets, keybindings, launch.json) and checks search, diffs, encodings and LSP columns. `random_input_never_panics` drives the whole app with random keys, clicks, pastes and commands, against mock language and debug servers. As random commands write settings and move files to the trash, run that one with `HOME`, `XDG_*_HOME`, `TMPDIR` and `PATH` in a scratch folder: `src/app/tests/fuzz.rs` says how. `VCRUST_FUZZ_SEED` and `VCRUST_FUZZ_STEPS` choose for both:

```bash
VCRUST_FUZZ_SEED=7 cargo test pure_functions_on_random_input -- --ignored
```

## ⌨️ Command line

```bash
vcrust                     # the current directory, as you left it
vcrust ~/code/project      # that folder, as you left it
vcrust src/main.rs a.toml  # the current directory, with two files open
vcrust ~/code/p ~/code/p/README.md   # a folder and a file in it
vcrust --help              # usage
vcrust --version           # vcrust 0.26.4 (a6881e7 2026-12-06), its commit when built from git
```

`man ./doc/vcrust.1` reads the manual page from a checkout; the release archives carry `vcrust.1` beside the binary, for `/usr/local/share/man/man1`, and these documents in `doc/`, with a copy of `vcrust.1` for the README's links.


## 📀 Releases

Every tagged version beams pre-built binaries down from the neon sky:

| Platform | Architecture | Format |
|----------|--------------|--------|
| **Linux** | x86_64, ARM64 | `.tar.gz` |
| **macOS** | Intel, Apple Silicon | `.tar.gz` |
| **Windows** | x86_64 | `.zip` |

```bash
# Download from GitHub Releases
# https://github.com/coltwillcox/vcrust/releases

# Extract and run
tar -xzf vcrust-v*.tar.gz
./vcrust
```

*No cargo? No problem. Grab a binary and press play.*


## 📦 Dependencies

- **Rust** 1.96 or newer (2024 edition)
- **ratatui** + **crossterm** - TUI framework and terminal magic
- **ropey** - the text, as a rope
- **regex** - find, with regular expressions
- **pulldown-cmark** - Markdown, for the preview
- **arboard** - the system clipboard (Wayland's too, by its data-control protocol)
- **serde_json** + **std::process** - the language servers' JSON-RPC, over their stdio
- **gix** - reading git (status, blobs, blame, branches), in pure Rust; staging, commits and checkouts run the `git` binary
- **syntect** + **two-face** - syntax highlighting, with a pure-Rust regex engine
- **ignore** + **globset** - `.gitignore` rules and `files.exclude` globs for the explorer, Quick Open and search
- **grep-searcher** + **grep-regex** - ripgrep's engine, for search in files
- **notify** - watching the files
- **trash** - deleting to the trash, and restoring from it
- **serde** + **serde_json** - the session, settings and keybindings files
- **encoding_rs** - UTF-16 and Windows 1252 files
- **portable-pty** + **vt100** - the integrated terminal's shells and their screens
- **unicode-width** - how wide each character is

A terminal with a [Nerd Font](https://www.nerdfonts.com/) shows the icons; true color shows the gradients best.
