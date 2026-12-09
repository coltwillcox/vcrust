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

**Version 0.15.0** ▀▄▀▄ *Be Kind, Rewind Edition*

</div>

---

> ⚠️ **WARNING: ALPHA SOFTWARE** ⚠️
>
> 🚧 *This is a work in progress!* 🚧
>
> Keep your files in git. Trust no one. Not even this README.
>
> *The tape is still being spliced, choom.* 🔧

---

<p align="center">
  <img src="https://raw.githubusercontent.com/coltwillcox/vcrust/master/images/screen-main.png" width="776" alt="VCRust editing its own source: the explorer, two tabs, a selection, the minimap and the status bar">
  <br>
  <sub><b>The workbench</b><br>VCRust on its own source: the explorer with the open file revealed, tabs and breadcrumbs, Rust in the theme's neon colors with bracket pairs by depth, a selection, the minimap and the status bar.</sub>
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

### 🗂️ Workbench

<p align="center">
  <img src="https://raw.githubusercontent.com/coltwillcox/vcrust/master/images/screen-welcome.png" width="776" alt="The welcome page: a VHS cassette over a shelf of five recent folders, the keys to begin with under it">
  <br>
  <sub><b>The welcome tape</b><br>No tab open: the cassette, and under it a shelf of the folders worked in lately, each with where it is and when it was left. A click opens one in place of this one.</sub>
</p>

- 📼 **Welcome tape** - with no tab open, a VHS cassette whose reels turn and whose tape plays, then rewinds; `workbench.reduceMotion` keeps it still. Under it (or beside it), a shelf of tapes, one per recent folder: rest on one for where it is, when it was left, its tabs and branch; a click opens it, a right click offers Open, Copy Path and Remove from Recently Opened (`vcrust.recentFolders` says how many, 0 none)
- 🧭 **Activity bar** - Explorer, Search, Source Control and Outline, a badge with the number of changed files; the gear at the bottom opens the Manage menu
- 📁 **Explorer** - folders first, sorted by type, indent guides always shown, gitignored entries greyed, `files.exclude`'s left out (of Quick Open and search too), the open file revealed as you switch
- 🗃️ **File operations** - new file and folder, rename (F2), delete to the trash, copy, cut and paste, drag and drop; Ctrl+Z undoes them
- 👀 **Live** - files created, changed or deleted by other programs show up at once
- 📑 **Tabs** - one per file, opened at the end, `●` while unsaved, `×` to close; files with the same name show their folder. With `workbench.editor.enablePreview` on (it is off by default), a file opened from the explorer or search is a preview, in italics, which the next takes until you edit it, double-click it or `Ctrl+K Enter`
- ⏏️ **Session restore** - a folder reopens as you left it: tabs, cursors, scroll, sidebar, open folders, the graph folded or not, and the Problems, diff, Find and Search toggles
- 🗄️ **Open Recent** - `Ctrl+R` lists the other folders worked in, the last left first, and opens one in place of the current, as it was left
- 🪟 **Split editors** - Ctrl+\ beside, Ctrl+K Ctrl+\ below; each group its own tabs, the same file kept in step
- 🍞 **Breadcrumbs** - the path to the file; click a folder to find it in the explorer
- 💬 **Hovers** - full paths over tabs and breadcrumbs; the commit and author over a gutter marker
- 🖥️ **Integrated terminal** - Ctrl+\` opens your shell in a panel below the editors; several, each in a tab
- 🖼️ **Outer frame** - a line around the whole screen, as fm84's: the title written on its top edge, the lines inside joined to it; `vcrust.outerFrame` turns it off
- 📊 **Status bar** - the ▶ PLAY / ● REC badge, branch (click to switch or create one) with the commits to pull and push, Ln/Col (click to go to a line), Tab Size (click to indent with spaces or tabs, change the size, convert the indentation), encoding, line endings (click to convert) and language (click to change it, `Ctrl+K M`)
- 🖱️ **Mouse everywhere** - click, drag the sidebar's edge, scroll (sideways too, or with Shift), the wheel over the tabs to scroll them (or the `‹` `›` at the ends of a full tab bar), middle-click a tab to close it; rest on a button for what it does and its key (`vcrust.workbenchHovers` turns those hovers off, `editor.hover.enabled` the text's; `workbench.hover.delay` and `editor.hover.delay` say how long the mouse rests first)

### 🌿 Git

<p align="center">
  <img src="https://raw.githubusercontent.com/coltwillcox/vcrust/master/images/screen-git.png" width="776" alt="Source Control with two changed files over the commit graph, and a file's changes side by side">
  <br>
  <sub><b>Source Control</b><br>The changes over the graph of commits, branches and tags, and a changed file open against the index, side by side.</sub>
</p>

- 🧑‍🔧 **Source Control view** - Staged Changes and Changes, each file with its folder and status letter; stage, unstage and discard a file or all of them, and commit with the message box (nothing staged: stage everything and commit it); the title's buttons commit, refresh, and open a menu of pull, push, fetch, sync, branches and stashes
- 🕸️ **Source Control Graph** - the history under the changes, as VS Code's graph: each commit with its lanes, its branches and tags, its summary, author and age, incoming ones (on the upstream, not pulled) hollow; rest on one for its whole message. Expand a commit for the files it changed, and open one to see what the commit did to it; `scm.showHistoryGraph` turns it off
- 🎨 **Colored explorer** - modified, added, untracked, deleted and conflicted names in VS Code's git colors, folders marked when something inside changed
- ▎ **Gutter markers** - added, modified and removed lines against the index, as VS Code's quick diff shows them; hover one for the commit before, click it to peek at the old lines and stage or revert that change alone
- 🤝 **Merge conflicts** - files in conflict under Merge Changes in Source Control, staging one marks it resolved; in the editor each conflict's sides tinted, and VS Code's `Accept Current Change | Accept Incoming Change | Accept Both Changes | Compare Changes` over it, marked in the minimap and the scrollbar and counted in the status bar; `Alt+F8` goes from one to the next, `Ctrl+K C` / `I` / `B` accept a side or both
- 📦 **Stash** - `Git: Stash` (`Ctrl+K Ctrl+Z`, or the Changes header's button; with a message, untracked files too), `Git: Pop Stash...`, `Git: Apply Stash...` and `Git: Drop Stash...`; Source Control lists the stashes, each unfolding into its files, which open as diffs
- 🍒 **Commit actions** - a graph commit's menu (right click, the selected commit's `⋯`, or `Shift+F10`): checkout detached, create a branch there, cherry-pick, revert, each asked first
- 📜 **File history** - `Git: View File History` (`Ctrl+K Ctrl+H`, or the `⟲` button right of the tabs) lists the commits that changed the active file, renames followed, each opening what it did to the file; a click on the line's blame opens its commit's change
- 🔀 **Diff editor** - changed files open from Source Control against the index (or staged ones against HEAD), side by side or inline; Alt+F5 / Shift+Alt+F5 jump between changes
- 🕵️ **Inline blame** - the current line ends with who last changed it and when, faded, and the commit's summary, as GitLens shows it (`You, Uncommitted changes` on a changed line); `git.blame.editorDecoration.enabled` turns it off
- ⟳ **Incoming / outgoing** - beside the branch, VS Code's sync item: `⟳ 2↓ 1↑`, the commits to pull from the upstream and to push to it, kept current as fetches and pushes land; a click syncs
- ☁️ **Push, pull, fetch, sync** - from the palette or the status bar, and `☁ Publish` for a branch with no upstream yet; your SSH agent and credential helper do the logging in
- ⎇ **Branches** - click the branch in the status bar to pick one to check out (a remote one gets a local branch tracking it) or type a new one's name; `Git: Checkout to...` and `Git: Create Branch...` in the palette
- 🔄 **Always current** - refreshed on save, on file changes, on focus, and when another tool commits or stages
- 🧰 **The git you know** - staging and commits run the `git` binary, as VS Code does: hooks, signing and your config apply as on the command line

### 🧠 Language servers

<p align="center">
  <img src="https://raw.githubusercontent.com/coltwillcox/vcrust/master/images/screen-lsp.png" width="776" alt="rust-analyzer's inferred types between the text, and the code actions menu open on a variable">
  <br>
  <sub><b>rust-analyzer at work</b><br>Inferred types and parameter names faded between the text, the lightbulb by the line, and <code>Ctrl+.</code> listing its code actions.</sub>
</p>

- 🦀 **rust-analyzer first** - and `gopls`, `clangd`, Pyright and the TypeScript server, each started when its language's first file opens, if it is on the `PATH`
- 〰️ **Diagnostics** - squiggles in each severity's color, marks in the minimap and the scrollbar, counts in the status bar, and the Problems view (`Ctrl+Shift+M`), filtered as you type and by severity; `F8` goes from one to the next
- 💡 **Completion** - suggestions as you type, filtered as you go; `Enter` takes one, its placeholders selected; the call's signature over it, its parameter underlined
- 🧭 **Navigation** - hover for the type and docs, `F12` (or `Ctrl`+click) to the definition, `Shift+F12` for every reference
- 🧬 **Symbols** - the breadcrumbs go on into the symbol at the cursor, the Outline view in the sidebar shows the file's tree, following the cursor, by position, name or category, `Ctrl+Shift+O` (or `@` in `Ctrl+P`) goes to one
- ✏️ **Refactoring** - `F2` renames across files, `Shift+Alt+F` formats (on save too, with `editor.formatOnSave`)
- 🏷️ **Inlay hints** - the server's types and parameter names, faded, between the text, never in the cursor's way (`editor.inlayHints.enabled`)
- 💡 **Code actions** - a lightbulb by a line the server has fixes for; `Ctrl+.` (or a click on it) lists the quick fixes and refactors, each made as one undo step, across files too

### ✍️ Editor
- 🌈 **Syntax highlighting** - 221 languages from Sublime Text grammars, in the theme's neon token colors
- 🎯 **Bracket pair colors** - gold, orchid, blue by depth; a stray closing bracket in red
- 🔦 **Word highlight** - the word under the cursor tinted wherever it occurs, and marked in the minimap
- 📐 **Indent guides** - a faint line at each indentation level, the cursor's block a little brighter
- ✂️ **Snippets** - VS Code's snippet syntax and files: `Tab` from stop to stop, mirrors, choices, variables; yours come among the suggestions as you type, or from `Snippets: Insert Snippet`
- 🪗 **Folding** - by the language server's ranges, the brackets or the indentation; chevrons in the gutter, `Ctrl+Shift+[` / `Ctrl+Shift+]`, fold all with `Ctrl+K Ctrl+0`
- 🧲 **Matching brackets** - the pair at the cursor tinted, the guide of the pair around it drawn, Ctrl+Shift+\ to jump between them
- 📌 **Sticky scroll** - the first lines of the blocks you are scrolled into (a `fn`, an `impl`, a class) stay at the top of the editor, numbered; a click goes to one. `editor.stickyScroll.enabled` turns it off
- 🌯 **Word wrap** - Alt+Z (or `"editor.wordWrap": "on"`): lines longer than the editor is wide go on in the rows below, broken after a space, from their own indentation; the line is numbered once, and Up / Down go a row at a time
- 🗺️ **Minimap** - blocks in the code's colors, the slider always shown; click or drag it to scroll; `View: Toggle Minimap` hides it
- ↩️ **Undo / redo** - a run of typing is one step; undoing back to the saved text clears the REC badge
- 🖍️ **Selection** - Shift with any move, mouse drag, double-click a word, triple-click a line, Ctrl+A; typing replaces it, Tab and Shift+Tab indent and outdent its lines; in the neon CSS's pink
- 🖍️ **Multiple cursors** - `Ctrl+D` adds the next match, `Ctrl+Shift+L` every match, `Ctrl+Alt+↑` / `↓` a cursor above or below, `Alt`+click one anywhere; typing, deleting, moves and the clipboard go at each, undone as one step; `Esc` goes back to one
- 🔤 **Word by word** - Ctrl+Left / Ctrl+Right move, Ctrl+Backspace / Ctrl+Delete delete, Shift selects, stopping where VS Code stops
- 📋 **Clipboard** - Ctrl+C / Ctrl+X / Ctrl+V with the system clipboard, or the terminal's (OSC 52) over SSH; without a selection, the whole line, as VS Code does. The terminal's own paste arrives whole, as one undo step
- 📏 **Line editing** - Alt+Up / Alt+Down move lines, Shift+Alt+Up / Down copy them, Ctrl+Shift+K deletes them, Ctrl+Enter / Ctrl+Shift+Enter open a line below / above, Ctrl+/ toggles comments with the language's own marker
- 🔗 **Auto-close pairs** - brackets and quotes close themselves and wrap a selection, typing the closing one steps over it, Backspace takes an empty pair
- ↪️ **Auto-indent** - Enter keeps the indentation, one level more after an opening bracket; a closing bracket typed on its own line lines up with its opener. Tabs or spaces, as the file is indented
- 🚀 **Quick Open** - Ctrl+P: every file of the workspace, fuzzy matched, recent ones first, `file.rs:42` to land on a line
- ⏪ **Back and forward** - Alt+← / Alt+→ through where the cursor has been, across tabs
- 🎯 **Go to line** - Ctrl+G, `line` or `line:column`, shown as you type, Esc to come back
- 📼 **About** - `Help: About` in the palette, or the gear's `About`: the version, the commit and the Rust it was built from, the OS, the terminal (its colors, the kitty keyboard protocol), the theme and the config folder; `Copy` puts it all on the clipboard for a bug report
- 🎛️ **Command palette** - Ctrl+Shift+P or F1: every action with its key, narrowed by words, the last used first; Ctrl+K Ctrl+S lists the keys
- 🔎 **Search in files** - the Search view, Ctrl+Shift+F: ripgrep's engine over the workspace, results grouped by file, a click away from the line; the title's buttons refresh, clear and collapse them
- 🔍 **Find and replace** - Ctrl+F and Ctrl+H, as VS Code's find widget: matches highlighted in the text and the minimap, `3 of 17`, case, whole word and regex toggles, replace one or all in one undo step
- 💾 **New files and Save As** - Ctrl+N opens an untitled tab, Ctrl+Shift+S asks for a path with Tab completion, and a path that does not exist yet opens as a new file
- ⏱️ **Save all and auto-save** - Ctrl+K S saves every file; auto-save is off, but `"files.autoSave": "onFocusChange"` (or `onWindowChange`, or `VCRUST_AUTOSAVE`) turns it on
- 🔄 **Changed on disk** - an open file another program writes reloads by itself; under unsaved changes you are asked which to keep, and a deleted file's tab is struck through
- ⇥ **Real tabs** - Tab inserts a tab, shown 4 wide; spaces in a file indented with them, or with `editor.insertSpaces`
- ⌨️ **Keybindings** - `keybindings.json` in VS Code's format, chords and `-command` too, so your VS Code keys carry over
- 🎨 **Color themes** - 18 of them, `Ctrl+K Ctrl+T` (or the gear's `Themes`): each shown as you go through the list, `Enter` keeps it, `Esc` goes back. Synthwave by default, then fm84's: Outrun, Vaporwave, High Contrast, Military, Picard and Pacman, and Dracula, Monokai, Nord, Gruvbox, Solarized, Tokyo Night, Catppuccin and GitHub, light ones too. The editor, its syntax colors and every panel change at once; `workbench.colorTheme` keeps the choice, and `vcrust.terminalBackground` lets a transparent or pictured terminal show through
- ⚙️ **Settings** - the Settings editor (`Ctrl+,`, or the gear): every setting by group, searchable, changed with a key or a click and written to `settings.json` at once, your comments kept. Or `settings.json` itself, with VS Code's names: tab size, spaces, line numbers (on, off, relative), whitespace shown, cursor blinking, minimap, rulers, word wrap, the color theme, trimming and a final newline on save, inline blame, the history graph, format on save, suggestions as you type; applied when saved
- 📜 **Line endings and encodings kept** - LF or CRLF; UTF-8 (with or without a byte order mark), UTF-16, ISO 8859-1 or Windows 1252, saved as they were read
- 🔤 **Change encoding** - click the encoding in the status bar to reopen or save the file in another one
- 🐘 **Large files** - over 5 MB they open fast and read-only, without highlighting or minimap
- 🌏 **Wide characters** - CJK and emoji take two cells; control characters show as `�`
- 🚀 **Fast on big files** - highlighting runs only as far as you look, in slices that never block typing

### 🖥️ Terminal
- ⌨️ **Kitty keyboard protocol** where the terminal speaks it, for keys like Ctrl+0 and Ctrl+Shift+G
- 🎨 **256-color fallback** for terminals without true color, such as macOS Terminal.app
- 🔣 **Nerd Font icons**, or `VCRUST_ICONS=plain` for none

---

## 🎹 Keybindings

The everyday ones - [KEYS.md](doc/KEYS.md) has every key and mouse action.

| Key | Action |
|-----|--------|
| `Ctrl+S` | Save |
| `Ctrl+Shift+S` / `Ctrl+Alt+S` | Save As (Tab completes the path) |
| `Ctrl+N` | New file |
| `Ctrl+K S` | Save all |
| `Ctrl+C` / `Ctrl+X` / `Ctrl+V` | Copy / cut / paste (the line, without a selection) |
| `Ctrl+P` | Quick Open: go to a file (`name:42` for a line) |
| `Ctrl+Shift+P` / `F1` | Command palette |
| `Ctrl+K Ctrl+S` | Every key, searchable |
| `Ctrl+,` | Settings editor |
| `Ctrl+K Ctrl+T` | Color theme |
| `Alt+←` / `Alt+→` | Go back / forward |
| `Ctrl+G` | Go to line (`42`, `42:7`, `-1` for the last) |
| `Alt+F5` / `Shift+Alt+F5` | Next / previous change against git |
| `Alt+Z` | Word wrap on / off |
| `F12` / `Shift+F12` | Go to definition / references (language server) |
| `F2` / `Shift+Alt+F` | Rename symbol / format document |
| `Ctrl+.` | Code actions: quick fixes and refactors |
| `F8` / `Ctrl+Shift+M` | Next problem / the Problems view |
| `Ctrl+Shift+O` | Go to a symbol in the file |
| `Ctrl+K Ctrl+Alt+S` / `Ctrl+K Ctrl+R` | Stage / revert the changes the selection touches |
| `Ctrl+Shift+F` | Search in files |
| `Ctrl+F` / `Ctrl+H` | Find / replace (`Enter`: next, `Esc`: close) |
| `Ctrl+Z` / `Ctrl+Y` | Undo / redo |
| `Ctrl+←` / `Ctrl+→` | Word left / right (with `Shift`: select) |
| `Ctrl+Backspace` / `Ctrl+Delete` | Delete a word left / right |
| `Shift` + move / `Ctrl+A` | Select / select all |
| `Ctrl+D` / `Ctrl+Shift+L` | Add the next match / every match as cursors (`Alt`+click: one there) |
| `Ctrl+Alt+↑` / `Ctrl+Alt+↓` | Add a cursor above / below |
| `Alt+↑` / `Alt+↓` | Move lines up / down (with `Shift`: copy them) |
| `Ctrl+Shift+K` / `Ctrl+K K` | Delete lines |
| `Ctrl+/` | Toggle comment |
| `Tab` / `Shift+Tab` | Indent / outdent (the selected lines) |
| `Ctrl+Q` | Quit (twice with unsaved changes) |
| `Ctrl+R` | Open a recent folder |
| `Ctrl+W` | Close the tab (twice with unsaved changes) |
| `Ctrl+B` | Show / hide the sidebar |
| ``Ctrl+` `` / ``Ctrl+Shift+` `` | Show / hide the terminal / a new terminal |
| `Ctrl+Shift+E` / `Ctrl+0` | Explorer |
| `Ctrl+Shift+G` | Source Control |
| `Ctrl+1` / `Esc` | Back to the editor (`Ctrl+1`..`Ctrl+3`: that editor group) |
| `Ctrl+\` / `Ctrl+K Ctrl+\` | Split the editor right / down |
| `Ctrl+PgUp` / `Ctrl+PgDn` | Previous / next tab |
| `Alt+1`...`Alt+9` | Go to tab 1...8, or the last |
| `Ctrl+Home` / `Ctrl+End` | Start / end of the file |

---

## 🛠️ Install, Build & Run

```bash
# 📦 Straight from GitHub
cargo install --locked --git https://github.com/coltwillcox/vcrust
```

*`--locked` builds with the exact dependency versions VCRust was tested against. The binary lands in `~/.cargo/bin`.*

*Reading git needs nothing more; staging, committing and switching branches need the `git` command on the `PATH`, as in VS Code.*

```bash
# 🦀 Clone the future
git clone https://github.com/coltwillcox/vcrust.git
cd vcrust

# ⚙️ Compile with cargo
cargo build --release

# 🚀 Insert the tape
cargo run --release -- ~/code/project
```

### ⌨️ Command line

```bash
vcrust                     # the current directory, as you left it
vcrust ~/code/project      # that folder, as you left it
vcrust src/main.rs a.toml  # the current directory, with two files open
vcrust ~/code/p ~/code/p/README.md   # a folder and a file in it
vcrust --help              # usage
vcrust --version           # vcrust 0.15.0 (a6881e7 2026-12-06), its commit when built from git
```

📖 `man ./doc/vcrust.1` reads the manual page from a checkout; the release archives carry `vcrust.1` beside the binary, for `/usr/local/share/man/man1`.

---

## 📀 Releases

Every tagged version beams pre-built binaries down from the neon sky:

| Platform | Architecture | Format |
|----------|--------------|--------|
| 🐧 **Linux** | x86_64, ARM64 | `.tar.gz` |
| 🍎 **macOS** | Intel, Apple Silicon | `.tar.gz` |
| 🪟 **Windows** | x86_64 | `.zip` |

```bash
# 📥 Download from GitHub Releases
# https://github.com/coltwillcox/vcrust/releases

# 🎮 Extract and run
tar -xzf vcrust-v*.tar.gz
./vcrust
```

*No cargo? No problem. Grab a binary and press play.* 🔌

---

## 📦 Dependencies

- 🦀 **Rust** 1.96 or newer (2024 edition)
- 🖥️ **ratatui** + **crossterm** - TUI framework and terminal magic
- 🧵 **ropey** - the text, as a rope
- 🔍 **regex** - find, with regular expressions
- 📋 **arboard** - the system clipboard (Wayland's too, by its data-control protocol)
- 🗣️ **serde_json** + **std::process** - the language servers' JSON-RPC, over their stdio
- 🌿 **gix** - reading git (status, blobs, blame, branches), in pure Rust; staging, commits and checkouts run the `git` binary
- 🎨 **syntect** + **two-face** - syntax highlighting, with a pure-Rust regex engine
- 🌲 **ignore** + **globset** - `.gitignore` rules and `files.exclude` globs for the explorer, Quick Open and search
- 🐕 **grep-searcher** + **grep-regex** - ripgrep's engine, for search in files
- 👁️ **notify** - watching the files
- 🗑️ **trash** - deleting to the trash, and restoring from it
- 🗂️ **serde** + **serde_json** - the session, settings and keybindings files
- 🔤 **encoding_rs** - UTF-16 and Windows 1252 files
- 🐚 **portable-pty** + **vt100** - the integrated terminal's shells and their screens
- 📏 **unicode-width** - how wide each character is

A terminal with a [Nerd Font](https://www.nerdfonts.com/) shows the icons; true color shows the gradients best.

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
- 🖤 **Black background** - `#000000`, glowing to plum `#3D0B43` at the bottom
- 💜 **Violet borders** - `#743AD5`
- 💗 **Pink and magenta** - `#FC28A8`, `#F222FF`
- 🩵 **Cyan logo and keywords** - `#03EDF9`, `#61E2FF`
- 💛 **Yellow list selection and functions** - `#FFD318`, `#FFCC00`
- 🩷 **Pink text selection** - `#FF008D` at 33%
- 🧡 **Orange comments** - `#FF6A00`

<p align="center">
  <img src="https://raw.githubusercontent.com/coltwillcox/vcrust/master/images/screen-theme.png" width="776" alt="The workbench in the light Catppuccin Latte theme, the theme picker open">
  <br>
  <sub><b>And 17 others</b><br>The same workbench in Catppuccin Latte, with <code>Ctrl+K Ctrl+T</code> open to pick another.</sub>
</p>

---

## 🎵 Inspired By

- 🖥️ VS Code and VSCodium
- 📼 VHS tapes and the VCRs that played them
- 🌆 Synthwave aesthetics
- 🎮 That retro terminal feel

---

## 📜 License

*Ride free through the neon grid.*

Released under the [MIT License](LICENSE) - use it, change it, ship it, keep the notice.

---

<p align="center">
  <strong>💜 VCRust 💜</strong><br>
  <em>Where every keystroke is recorded on tape</em><br>
  <code>▀▄▀▄▀▄ v0.15.0 ▄▀▄▀▄▀</code>
</p>
