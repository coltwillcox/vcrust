# 📼 VCRust

<div align="center">
<!-- Each line of a centered <pre> is centered on its own: the shorter lines are padded to the same width with no-break spaces, which editors do not trim. -->
<pre>
██╗   ██╗ ██████╗██████╗ ██╗   ██╗███████╗████████╗
██║   ██║██╔════╝██╔══██╗██║   ██║██╔════╝╚══██╔══╝
██║   ██║██║     ██████╔╝██║   ██║███████╗   ██║   
╚██╗ ██╔╝██║     ██╔══██╗██║   ██║╚════██║   ██║   
 ╚████╔╝ ╚██████╗██║  ██║╚██████╔╝███████║   ██║   
  ╚═══╝   ╚═════╝╚═╝  ╚═╝ ╚═════╝ ╚══════╝   ╚═╝   
</pre>
</div>

<div align="center">

💜 *A blazing-fast, synthwave-themed code editor for the terminal, forged in Rust* 💜

**Version 0.31.0** ▀▄▀▄ *Be Kind, Rewind Edition*

</div>

---

> ⚠️ **WARNING: ALPHA SOFTWARE** ⚠️
>
> *This is a work in progress!*
>
> Keep your files in git. Trust no one. Not even this README.
>
> *The tape is still being spliced, choom.*

---

<p align="center">
  <img src="https://raw.githubusercontent.com/coltwillcox/vcrust/master/images/screen-main.png" width="776" alt="VCRust editing its own source: the explorer, two tabs, a selection, code lenses, the minimap and the status bar">
  <br>
  <sub><b>The workbench</b><br>VCRust on its own source: the explorer with the open file revealed, tabs and breadcrumbs, Rust in the theme's neon colors with bracket pairs by depth, a selection, code lenses counting implementations, the minimap and the status bar.</sub>
</p>

---

## 🔮 The Vibe

Press ▶ PLAY. VCRust is VS Code on a VHS tape: the explorer, the tabs, the
git view and the minimap you know, rendered in a terminal, in the neon of
the *Synthwave x Fluoromachine* VS Code theme. The name plays on **VS Code**, **VCR** tapes and **Rust**.

Built with 💜 in **Rust** using **Ratatui** + **Crossterm**. Pure Rust all
the way down: no C libraries, so it builds anywhere cargo does.

---

## ⚡ Features

The highlights - [FEATURES.md](doc/FEATURES.md) has everything.

### 🗂️ Workbench

<p align="center">
  <img src="https://raw.githubusercontent.com/coltwillcox/vcrust/master/images/screen-welcome.png" width="776" alt="The welcome page: a VHS cassette over a shelf of five recent folders, the keys to begin with under it">
  <br>
  <sub><b>The welcome tape</b><br>No tab open: the cassette, and under it a shelf of the folders worked in lately, each with where it is and when it was left. A click opens one in place of this one.</sub>
</p>

- **Explorer, tabs and split editors** - file operations with undo, live updates, preview tabs, breadcrumbs, `←` `→` by the tabs back and forward through where you have been, groups side by side or stacked, tabs split or moved between them from their menu or `Ctrl+Alt+Right` / `Ctrl+Alt+Left`
- **Sessions** - every folder reopens as you left it, saved as you go so a crash loses little; `Ctrl+R` switches to a recent one, `Ctrl+K Ctrl+O` browses for any other
- **Quick Open, command palette, search in files** - `Ctrl+P`, `Ctrl+Shift+P`, `Ctrl+Shift+F`, as in VS Code; `Ctrl+O` browses the whole disk for a file; popups at the top, center or bottom (`vcrust.popupPosition`)
- **Integrated terminal** - your shell in a panel, several in tabs
- **Mouse everywhere** - clicks, drags, the wheel and hovers on every button
- **Tape deck touches** - the badge flashes `◀◀ REW` and `▶▶ FF` with undo and redo, spinners while git and language servers work, toasts for what comes in, a roomy activity bar in three sizes; smooth scrolling, rounded corners, rainbow indent guides, drop shadows under popups, a crosshair on the cursor's line and column, and an eject for the cassette when you want them
- **Zen mode** - `Ctrl+K Z`: just your text, centered over the glow, a sunset grid scrolling below the last line
- **VS Code's settings** - `settings.json` with VS Code's names, per language as `"[markdown]"`, a folder's `.vscode/settings.json` over yours; the Settings editor (`Ctrl+,`) searches, changes, resets and flags wrong values

### 🌿 Git

<p align="center">
  <img src="https://raw.githubusercontent.com/coltwillcox/vcrust/master/images/screen-git.png" width="776" alt="Source Control with two changed files over the commit graph, and a file's changes side by side">
  <br>
  <sub><b>Source Control</b><br>The changes over the graph of commits, branches and tags, and a changed file open against the index, side by side.</sub>
</p>

- **Source Control** - stage, unstage, discard and commit, with the graph of commits, branches and tags underneath
- **Diffs and blame** - side by side or inline, gutter markers, blame after the line or in the status bar, file history
- **Merge conflicts, stashes, push and pull** - all of it through the `git` you know, hooks and signing included

### 🧠 Language servers

<p align="center">
  <img src="https://raw.githubusercontent.com/coltwillcox/vcrust/master/images/screen-lsp.png" width="776" alt="rust-analyzer's inferred types between the text, and the code actions menu open on a variable">
  <br>
  <sub><b>rust-analyzer at work</b><br>Inferred types and parameter names faded between the text, the lightbulb by the line, and <code>Ctrl+.</code> listing its code actions.</sub>
</p>

- **rust-analyzer first** - and `gopls`, `blood lsp`, `clangd`, Pyright and the TypeScript server, if on the `PATH`; any other in `vcrust.languageServers`
- **Diagnostics, completion, navigation** - squiggles (wavy where the terminal draws them) and the Problems view (TODO, FIXME, HACK and XXX comments listed too, even without a server), suggestions with signatures, go to definition and references, symbols across the workspace (`Ctrl+Alt+T`)
- **Refactoring** - rename across files, formatting, code actions, inlay hints, code lenses (`▶ Run`, references) above their lines
- **Call hierarchy and semantic colors** - `Shift+Alt+H` peeks at a function's callers, or the calls it makes, a level at a time; the server's semantic tokens over the grammar's colors (`editor.semanticHighlighting.enabled`): mutable variables, macros, traits, lifetimes, unsafe code

### ✍️ Editor

- **222 languages**, Blood among them, highlighted in neon, bracket pairs by depth, indent guides, sticky scroll, folding, the minimap in blocks or braille dots
- **Debugging** - `F5` launches launch.json's configuration or the Cargo binary (built first) under gdb, lldb-dap or CodeLLDB, found per platform; breakpoints from `F9` or a gutter click (conditions, hit counts, logpoints), `F10` / `F11` / `Shift+F11` to step; a Run and Debug view (`Ctrl+Shift+D`) with variables (long arrays in pages, `F2` sets one), watches, every thread's call stack and stop on panic; values on hover, a Debug Console that evaluates, the program in a terminal tab of its own
- **Bookmarks** - `Ctrl+Alt+B` marks a line, `Ctrl+Alt+L` / `J` go between them across files; a sidebar view lists them all, and the status bar counts them
- **Multiple cursors** - `Ctrl+D`, `Ctrl+Shift+L`, `Ctrl+Alt+↑` / `↓`, `Alt`+click; column selection with `Ctrl+Shift+Alt+↑` / `↓` or `Shift+Alt` / middle-button drag
- **Markdown preview** - `Ctrl+Alt+V`, or `Ctrl+K V` and the tab bar's button beside the file, following its edits
- **Links** - `Ctrl`+click opens a URL in the editor, the preview or a hover; in the preview a click follows a link, a relative one to its file
- **Find and replace** with case, whole word and regex; snippets, word wrap, line editing as in VS Code
- **Fast on big files** - highlighting only as far as you look, tabs not shown made ready while you idle so a click shows one complete at once; encodings and line endings kept as they were

---

## 🎹 Keybindings

The everyday ones - [KEYS.md](doc/KEYS.md) has every key and mouse action, and `keybindings.json` takes VS Code's format.

| Key | Action |
|-----|--------|
| `Ctrl+S` / `Ctrl+N` | Save / new file |
| `Ctrl+P` | Quick Open: go to a file (`name:42` for a line) |
| `Ctrl+Shift+P` / `F1` | Command palette |
| `Ctrl+Shift+F` / `Ctrl+Alt+H` | Search / replace in files |
| `Ctrl+F` / `Ctrl+H` | Find / replace |
| `Ctrl+D` / `Ctrl+Shift+L` | Add the next match / every match as cursors |
| `F12` / `F2` / `Ctrl+.` | Go to definition / rename / code actions |
| `Shift+Alt+H` | Call hierarchy: callers, or the calls made |
| `Ctrl+Shift+E` / `Ctrl+Shift+G` | Explorer / Source Control |
| `Ctrl+B` / ``Ctrl+` `` | Sidebar / terminal |
| `Ctrl+O` / `Ctrl+K Ctrl+O` | Open a file / folder from anywhere on the disk |
| `Ctrl+R` | Open a recent folder |
| `Ctrl+,` / `Ctrl+K Ctrl+T` | Settings / color theme |
| `Ctrl+K Z` | Zen mode (`Esc` `Esc` leaves) |
| `Ctrl+K Ctrl+S` | Every key, searchable |
| `Ctrl+Q` | Quit (with unsaved changes, asks to save them) |

---

## 🛠️ Install

```bash
# Straight from GitHub
cargo install --locked --git https://github.com/coltwillcox/vcrust

# Insert the tape
vcrust ~/code/project
```

*No cargo? Pre-built binaries for Linux, macOS and Windows are on the [Releases](https://github.com/coltwillcox/vcrust/releases) page.* Building from a clone, the command line, the man page and the dependencies are in [INSTALL.md](doc/INSTALL.md).

Needs Rust 1.96 or newer to build, `git` on the `PATH` to stage and commit, and a [Nerd Font](https://www.nerdfonts.com/) for the icons.

---

## 📚 Documentation

- [FEATURES.md](doc/FEATURES.md) - everything VCRust does
- [KEYS.md](doc/KEYS.md) - every key and mouse action
- [COMMANDS.md](doc/COMMANDS.md) - every command's ID, for `keybindings.json`
- [INSTALL.md](doc/INSTALL.md) - install, build, command line, releases, dependencies
- [vcrust.1](doc/vcrust.1) - the manual page (`man ./doc/vcrust.1`)
- [CHANGELOG.md](CHANGELOG.md) - what changed in each version

---

## 🌃 Aesthetic

<div align="center">
<pre>
╔══════════════════════════════════════╗
║  ▶ PLAY • ● REC • ◀◀ REWIND • ■ STOP ║
║    ▓▓▓▓▓ SYNTHWAVE FOREVER ▓▓▓▓▓     ║
╚══════════════════════════════════════╝
</pre>
</div>

The default theme, Synthwave, is the Synthwave x Fluoromachine VS Code theme
with the neon of its CSS
(`Ctrl+K Ctrl+T` for the 17 others):
- **Black background** - `#000000`, glowing to plum `#3D0B43` at the bottom
- **Violet borders** - `#743AD5`
- **Pink and magenta** - `#FC28A8`, `#F222FF`
- **Cyan logo and keywords** - `#03EDF9`, `#61E2FF`
- **Yellow list selection and functions** - `#FFD318`, `#FFCC00`
- **Pink text selection** - `#FF008D` at 33%
- **Orange comments** - `#FF6A00`

<p align="center">
  <img src="https://raw.githubusercontent.com/coltwillcox/vcrust/master/images/screen-theme.png" width="776" alt="The workbench in the light Catppuccin Latte theme, the theme picker open">
  <br>
  <sub><b>And 17 others</b><br>The same workbench in Catppuccin Latte, with <code>Ctrl+K Ctrl+T</code> open to pick another.</sub>
</p>

---

## 🎵 Inspired By

- VS Code and VSCodium
- VHS tapes and the VCRs that played them
- Synthwave aesthetics
- That retro terminal feel

---

## 📜 License

*Ride free through the neon grid.*

Released under the [MIT License](LICENSE) - use it, change it, ship it, keep the notice.

---

<p align="center">
  <strong>💜 VCRust 💜</strong><br>
  <em>Where every keystroke is recorded on tape</em><br>
  <code>▀▄▀▄▀▄ v0.31.0 ▄▀▄▀▄▀</code>
</p>
