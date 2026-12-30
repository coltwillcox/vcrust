# 📼 Changelog

All notable changes to VCRust will be documented in this file.

*The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).*

---

## [Unreleased]

## [0.32.0] - 2026-12-30

### ✨ Added
- **Back and forward arrows** - `←` `→` at the right of the tabs, by the split button, go where `Alt+←` / `Alt+→` do; dim with nowhere to go, their key shown on hover
- **`window.confirmBeforeClose`** - `keyboardOnly` or `always` asks before quitting with everything saved too, naming a debug session or terminals still running; `never`, the default, quits at once

### 🔧 Changed
- **Quitting with unsaved changes** - `Ctrl+Q` asks in a prompt naming the files: save them all and quit, quit without saving, or cancel; pressed again it saves and quits, where it lost them before. Exit from the palette or a key of your own can be confirmed now too, and opening another folder asks the same
- **The title in a narrow window** - a title too long is cut at its end; the logo covered its start, the file's name

## [0.31.0] - 2026-12-30

### ✨ Added
- **Blood** - `.blood` files are highlighted, with a grammar of VCRust's own: `$name` and the code in `${...}` colored inside strings, raw, byte and `"""` strings, attributes, tests, `needs` and `fails`; in Markdown's code blocks too, with `//` comments and an icon
- **Blood's language server** - `blood lsp` starts with the first `.blood` file opened, if `blood` is on the `PATH`: errors, hovers, go to definition, the outline, workspace symbols and folding, in a folder with a `package.blood`. Like any server it reads the folder you open; `"vcrust.languageServers": {"Blood": false}` keeps it off for code you don't trust

## [0.30.2] - 2026-12-30

### 🐛 Fixed
- **The Windows build** - two tests of Open File and Open Folder compared the folder shown (`C:\...`) with Windows' long form of it (`\\?\C:\...`) and failed, stopping 0.30.1's build there; the editor itself is as in 0.30.1

## [0.30.1] - 2026-12-30

### 🐛 Fixed
- **`$10` in a regex replacement** - with fewer than ten groups, `$10` stood for a group that isn't there and the matched text was deleted; as in VS Code it is now group 1 followed by `0`, and a group that isn't there (`$5`) stays as typed, in Find and in Replace in Files
- **`$` in a regex search of CRLF files** - Search in Files found no line of a CRLF file by its end (`foo$`), as the `\r` was taken for part of the line; the find widget did, and both agree now
- **One launch configuration stopping them all** - a launch.json with one configuration using a variable not supported (`${command:pickProcess}`), or `${file}` with no file open, launched none of them; only that one says why now, when it is chosen
- **Shift with a symbol in keybindings.json** - `ctrl+shift+/`, `ctrl+shift+[` and the like never ran their command, and in kitty pressing them ran `ctrl+/`'s or `ctrl+[`'s; they are now the shifted symbol of a US keyboard (`ctrl+?`), however written or sent
- **git in another language** - with git's messages translated, stashing with nothing to stash said it had stashed, and a stash, cherry-pick or revert stopped on conflicts showed git's raw error instead of saying where to resolve them; git is now run in English
- **Language after Save As** - a file with a language chosen by hand, saved under another name, was highlighted by the new name while the status bar, settings and snippets kept the old language; the new name now decides them all
- **Ctrl+D after selecting by hand** - once Ctrl+D had picked a word, selecting the same text by hand later still added only whole words; a selection made by hand now matches anywhere, as in VS Code
- **Whole words in Search in Files** - with Match Whole Word, a search for text starting or ending with a symbol (`-foo` in `a-foo`) found nothing, while Find and Replace in Files matched it; they now tell whole words the same way
- **Debugging an example** - the Debug lens on an example's `main` built it and then said the build made nothing to debug, as only binaries were looked for; `--example` is now read like `--bin`, a toolchain (`+nightly test`) is passed over, and the program's own arguments after `--` are left alone
- **Punctuation alone on a line in the Markdown preview** - where a line wrapped right after bold text, code or a link, the comma or full stop following it could start the next line by itself; a word in several styles now wraps as one
- **Problems of a language server that stopped** - when a server crashed, its errors stayed in the editor, the Problems view and the status bar, fixed or not, as nothing was left to clear them; they now go with it, and with a server stopped for changed settings those of files not open go too
- **Numbers in launch.json's `env`** - under lldb-dap, `"PORT": 8080` or `"DEBUG": true` reached the program empty; they are now passed as typed, and a `null` is left out

## [0.30.0] - 2026-12-30

### ✨ Added
- **Open File and Open Folder** - `Ctrl+O` and `Ctrl+K Ctrl+O` (File: Open File..., File: Open Folder...) browse the disk for a file or folder, which only the command line could open outside the workspace until now: a path to type or paste (`~` for home) over the folder's entries, narrowed by the name typed; `Enter` goes into a folder or opens, `Tab` completes, `..` goes up, hidden entries show after a `.`

## [0.29.2] - 2026-12-26

### 🐛 Fixed
- **Saves on Windows, still refused** - the wait for a file another instance is replacing, about a second, was too short when a virus scanner holds the file too; it now waits up to a few seconds

## [0.29.1] - 2026-12-26

### 🐛 Fixed
- **Settings written twice within a second, on Windows** - a second write in the same second that kept the file's size (`"editor.tabSize": 3` to `7`) still went unnoticed there, Windows having no inode to tell the new file by; the text itself is compared
- **Two instances saving at once, on Windows** - Windows won't replace a file another write is replacing or a reader has open, so a session, settings or keybindings save meeting another instance's failed with "Access is denied"; it now waits for it, up to about a second

## [0.29.0] - 2026-12-26

### ✨ Added
- **Session saved while running** - the session (tabs, cursors, bookmarks, layout) was saved only on quitting or switching folders, so a crash, a kill or a closed terminal lost everything since opening; it is now saved every 30 seconds too, when it changed
- **Dotted minimap** - `vcrust.minimapStyle`: `blocks` (the default) or `dots`, the text in braille: a row of dots a line, a dot for each half of a cell with text, a blank row between lines, in the code's colors; marks, the slider, rulers, clicks and drags as with blocks

### 🐛 Fixed
- **A server's edit sent in both forms** - a rename or code action whose edit came both as `documentChanges` and as `changes` (the protocol allows it, the first to be used) was applied twice, `old` renamed to `newnew` or a fix made twice; only `documentChanges` is applied then
- **A paste ending itself in the terminal** - text pasted into a terminal program that asks for bracketed paste (shells do) was sent as it was, so text holding `ESC[201~` ended the paste there and the rest ran as if typed, a command in a copied snippet running at once; escapes are left out of a bracketed paste, as terminals do
- **Lines pasted into the find bar or the Search view** - each takes the first line of a paste, but a terminal sending the line breaks as `\r` (xterm and others) gave all the lines run together; they break there too
- **A terminal's paste with several carets** - text the terminal pasted (its own paste key, a middle click) went in at one caret only, the others left where the text before them had been; it now goes in at every caret as `Ctrl+V` does, a line each when the lines match the carets
- **A preview's links to its own headings** - a `[usage](#usage)` link in the Markdown preview was drawn as a link but a click did nothing; it now scrolls to that heading, named as GitHub names them (`## Usage notes!` is `#usage-notes`, a repeated one `#usage-notes-1`), or says no heading has that name
- **A setting commented out after a value** - changing a setting from the Settings editor uncommented a `// "key": value` remark written after another setting on its line as if it were a template line, which could put two values side by side and leave `settings.json` broken; only a comment alone on its line is uncommented
- **A file split in two groups** - a group kept its cursor, selection and scroll by line number while the file was edited in another, so lines added above put it on other text; they now move with lines added or removed above them
- **A line break typed as a character** - a key sending `\n` or `\r` as a character (as some terminals and input methods send Enter) inserted the break without moving the cursor to the next line, leaving it past its line's end, and the next key brought the editor down; it is now Enter
- **Settings written twice within a second** - `settings.json` and `keybindings.json` were read again when their modification time changed, so on a disk keeping whole seconds (FAT, HFS+, some network shares) a second write in the same second, from another instance or another editor, went unnoticed; their size and file are compared too
- **Diagnostics follow the lines they are on** - squiggles, the Problems view, F8 and the minimap kept a diagnostic on the line number the server gave until it sent new ones, and rust-analyzer's `cargo check` errors come again only on save: a line added above an error put its squiggle on the line above it. Diagnostics now move with lines added or removed above them (one whose line is deleted goes) until the server sends new ones
- **The lightbulb for diagnostics that come late** - a line's code actions were asked for once, with the diagnostics known then; a check's errors coming seconds after the text (rust-analyzer's `cargo check`) never brought their quick fixes, so no lightbulb showed on the line. They are asked for again when the line's diagnostics change, as in VS Code
- **Links from the root in the Markdown preview** - a link starting with `/` (`[features](/doc/FEATURES.md)`, as READMEs write them for GitHub) was looked for from the root of the disk and said not to exist; it now starts at the workspace's root, as on GitHub and in VS Code
- **Overlapping edits from a language server** - edits overlapping each other (a server's mistake, in a format, a code action, a rename or a completion's extra edits) brought the editor down; those overlapping one after them, or reaching past the end, are now left out and the rest applied
- **The change peek's removed lines after a lone carriage return** - the peek a gutter marker opens split the index's text at `\n` alone, so after a lone `\r` it showed other lines as removed (two run together, or the ones below); lines now break as the editor breaks them
- **Two instances writing at once** - every safe write (sessions, `settings.json`, `keybindings.json`) went through one temporary file beside it, so two instances writing the same file at the same moment could rename the other's half-written file into place, leaving it cut off; each write now has a temporary file of its own, and the last whole one wins
- **Smoother keyboard scrolling with a language server** - every line the cursor passed asked the server for its code actions, and each answer drew the screen again: holding an arrow key drew two frames a key, the lightbulb flashing on lines on the way past. As VS Code, the lightbulb's actions are now asked for once the cursor rests for a quarter of a second, so a held key draws one frame a key and the server isn't kept busy

## [0.28.0] - 2026-12-26

### ✨ Added
- **Blame in the status bar** - `vcrust.blamePosition`: `line` (the default) keeps the cursor line's blame after it, `statusBar` puts it on the left of the status bar instead, faded, a click opening its commit's change and a hover the commit in full, as on the line
- **Background tabs ready for a click** - `vcrust.prepareBackgroundTabs` (on by default): while the editor is idle, open tabs not shown are made ready as if shown before - highlighted as far as they would show (where each was left, a restored session's deep in a big file too), their git markers and merge conflicts found, and the language server asked for their folding ranges, inlay hints, semantic tokens, code lenses, colors and symbols - one tab at a time, colors first, in short slices or on a worker, never while the text shown waits for its colors. A click shows one complete in its first frame: on a 100,000-line tracked file, 2 ms instead of 34 and colors filling in, with hints, lenses and breadcrumbs there from the start
- **Sync Changes button** - with nothing to commit, the Source Control view's Commit button turns into `⟳ Sync Changes 2↓ 1↑` for a branch ahead of or behind its upstream (asking first unless `git.confirmSync` is off), or `☁ Publish Branch` for one not on the remote, as VS Code's action button; dimmed with its progress while a push, pull or fetch runs

### 🐛 Fixed
- **Debug Console completion over an emoji** - a completion replacing text with an emoji (or another character outside the Basic Multilingual Plane) replaced a character too many for each; the adapter's length is in UTF-16 units, now counted as characters
- **Files with a `%` in their name** - a language server's path with a `%` before a non-ASCII character (`50%€.rs`) was dropped, losing go to definition, references and diagnostics there; a `%` not starting an escape is kept as it is
- **Typing in big tracked files** - the gutter's markers diffed the whole file against the index after every key (about 22 ms a key on a 100,000-line file); in files of 10,000 lines and more they now follow each edit, diffing only the changed lines and the changes they touch, and are diffed whole once typing pauses for half a second, as the diff view shows them. Typing there went from about 29 ms a frame to 7
- **Semantic tokens on long lines** - each token's columns were counted from the start of its line, so a minified line with thousands of tokens froze the editor for seconds whenever its tokens came (2.5 s for a 120 KB line); each line is now walked once
- **Faster typing in big files** - the TODO tags of an open file were looked for line by line after every key (about 6 ms a key on a 100,000-line file); one pass now finds the tags and only their lines are read. Typing there went from about 12 ms a frame to 6
- **TODO tags of closed files** - once a file had been open, its TODO tags stayed as they were when it closed: a tag typed and discarded with the unsaved changes stayed in the Problems view, the minimap and the scrollbar, and changes on disk afterwards (a checkout, another editor) were not read; a closed file's tags come from disk again
- **TODO tags after a lone carriage return** - in a file with a lone `\r` line break, TODO, FIXME, HACK and XXX tags after it were listed in the Problems view, the minimap and the scrollbar on the wrong line (all on the line before, joined); lines now break as the editor breaks them
- **Closed files' lines after a lone carriage return** - the line shown for a bookmark in a closed file, and for a reference or definition there in the list of several, was a line off after a lone `\r` (two lines run together), and the column of the place picked was counted along the wrong line
- **Search results after a lone carriage return** - in a file with a lone `\r` line break, Search in Files listed the matches after it on the line before, run together with it: a click opened the wrong line and column, and replacing that one match said it had changed since the search; such files are matched again by the editor's lines
- **Change End of Line Sequence keeps every line** - converting to LF joined a lone `\r` and the CRLF after it (`\r\r\n`, left by a double conversion) into one line break, so the lines after it, their bookmarks and breakpoints moved up; every line break, a lone `\r` too, now becomes the chosen one
- **Files growing past the large-file limit** - a file reloaded from disk kept the large-file state it was opened with: one written past 5 MiB while open (a log) stayed editable, highlighted, diffed against git and drawn in the minimap, slowing every frame, and one shrinking under it stayed read-only; a reload decides as opening does
- **Quick Open with a letter lowercasing to two** - a query with `İ` (or another letter whose lowercase is two characters) matched no name, not even one with the same letter; both sides now lowercase one character for one
- **Changes after a lone carriage return** - in a file with a lone `\r` (an old Mac line break, or a stray one), the gutter markers, change navigation, the diff view and inline blame counted lines a line short after it, and reverting a change replaced the line above it; lines now break as the editor breaks them

## [0.27.0] - 2026-12-24

### ✨ Added
- **Line and column highlight** - `editor.renderLineHighlight` (`line`, the default and today's underline; `gutter`, `all`, `none`) and `editor.renderLineHighlightOnlyWhenFocus`; `vcrust.lineHighlightStyle` (`underline` or a faint `background` tint); `vcrust.columnHighlight` (off by default; View: Toggle Column Highlight) tints the cursor's column, a crosshair with the tinted line. Every cursor's line is marked now, not only the first's
- **Semantic highlighting** - `editor.semanticHighlighting.enabled` (off by default; VS Code's `"configuredByTheme"` reads as on): the language server's semantic tokens over the grammar's colors, styled by each theme's token colors as VS Code does for themes without `semanticTokenColors` - mutable variables underlined, macros bold, traits, lifetimes, constants and type parameters in their colors, unsafe code in the error color, deprecated names struck through; keywords, strings, comments and bracket colors keep the grammar's look. Asked whenever a shown file changes and again when the server says they changed (rust-analyzer, once its project loads); an edited line shows the grammar's colors until new tokens come
- **Call hierarchy** - `Shift+Alt+H` (Calls: Show Call Hierarchy, or Peek Call Hierarchy in the editor's menu) shows the function's callers in the peek under the line, as a tree beside the selected call's code: a row per function with where it calls and how often, `→` / `←` opening and closing a row (its callers asked of the language server then), `Enter` going to the call; `Shift+Alt+H` again, or the title's `⇄`, turns to the calls it makes
- **Drop shadows** - `vcrust.dropShadows` (off by default): completion lists, signature help, hovers, menus, the palette, prompts, the find widget and About darken the cells right of and below them, their text kept, so they float over the editor; a box drawn over another's shadow stays clear, and lines joining a box still join under its shadow
- **Settings tab in the session** - an open Settings editor comes back in its group and place when the folder reopens, active if it was

### 🐛 Fixed
- **No cursor flicker while drawing** - each frame is drawn as one synchronized update (where the terminal supports it, as kitty does) with the cursor hidden until it is back on the caret; a frame changing many rows, as the column highlight's does on each cursor move, showed the cursor flash on other rows
- **Settings descriptions wrap** - a setting's description, and why its value is invalid, wrap onto as many lines as they need instead of being cut off with `…`
- **Bookmarks and breakpoints after Change End of Line Sequence** - converting between LF and CRLF moved bookmarks and breakpoints to other lines at the next edit, and undoing the conversion removed them all; a snippet's tab stops now end with the conversion
- **Blank line left on save** - with Trim Final Newlines, Trim Trailing Whitespace and Insert Final Newline all on, a file ending in a line of only spaces, without a line break, was saved with a blank line at its end
- **Unsaved changes shown as saved** - after more than 10,000 undo steps, undoing all that were kept marked the file unmodified, though its oldest edits were still in it, so closing it didn't ask to save

## [0.26.4] - 2026-12-20

### 🐛 Fixed
- **Windows build** - the test of suggestions closing when a new file opens expected an LF line break, where an untitled file on Windows breaks lines with CRLF

## [0.26.3] - 2026-12-19

### 🐛 Fixed
- **Terminal cursor answer** - a program asking where the cursor is, with more output after the question in the same write, is told where the cursor was when it asked, not after that output
- **Terminal hang** - a long paste into a program that neither read it nor had its output read, while asking where the cursor was, could hang the terminal
- **File History quoted names** - a file whose name has a quote, a backslash or a tab, which git writes quoted, is found in each commit of File History
- **Crash after cutting a line** - `Ctrl+X` with an empty selection (Shift+Left then Shift+Right) on the last line left it behind, and the next key typed crashed the editor
- **Crash matching brackets after an edit** - bracket matching, Go to Bracket or Fold All on lines edited since the editor was last drawn (as in a terminal too small to show it) read brackets from before the edit, and could crash
- **Crash moving lines to the end** - `Alt+Down` on lines selected to the start of an empty last line left the cursor past the text, and the next key crashed the editor
- **Carets in CRLF line breaks** - with several carets on one line of a CRLF file, pasting whole lines could leave a caret between `\r` and `\n`, where the next edit could crash the editor
- **Suggestions left over another file** - suggestions (or signature help) open when a new file was made or another opened by a command crashed the editor as they were drawn over it, and Enter put them in that file
- **Markdown tables with control characters** - a narrow table whose cell held a control character (or other text whose width as a whole differs from its characters') could crash the Markdown preview and hovers
- **Column selection after an edit** - growing a column selection again (`Ctrl+Shift+Alt+Up` / `Down`) after an edit that joined its lines, as `Ctrl+Delete` at their ends, took the old box and could crash the editor
- **Renaming onto a broken link** - the Explorer took a link to nothing for a free name: renaming or moving a file onto it replaced the link, and New Folder or a copy could go through it
- **Replace in a stale row** - a row's replace button clicked as new search results came could crash; it says to search again
- **Wheel after deleting lines** - in a wrapped file, a wheel turn before the view was drawn again after lines were deleted below its top (as in one burst of keys) scrolled from lines no longer there, and crashed the editor
- **Clicks after an edit, before a draw** - a click, drag, `Alt`+click, right click, sideways scroll or hover handled in the same burst as an edit that removed lines (keys typed fast, a paste) used the rows drawn before it, and could crash the editor

## [0.26.2] - 2026-12-18

### 🐛 Fixed
- **macOS build** - the test of the terminal's cursor answer, which failed on macOS runners, runs on Linux only

## [0.26.1] - 2026-12-18

### 🐛 Fixed
- **Terminal queries** - the terminal answers a program asking where the cursor is (`ESC[6n`) or how it is (`ESC[5n`), as terminals do; ConPTY on Windows asks before it shows a shell's output

## [0.26.0] - 2026-12-18

### ✨ Added
- **Set Value** - `F2` on a variable in Run and Debug (Debug: Set Value, in its right click menu too) sets its value through the adapter, as VS Code's: a prompt with the value selected, every value fetched again after, why not when refused. A watch expression's is set where the adapter can (gdb)
- **Long arrays in pages** - in Run and Debug's variables and watches, an array (or Vec) of more than 100 elements opens to pages, `[0..99]`, `[100..199]`... (pages of pages past 10,000), each page's elements fetched only as it opens, as VS Code's; a hover fetches just the first. Where the adapter sends them all at once (CodeLLDB, and gdb for a page), they are paged from those
- **Other threads' frames** - in Run and Debug's Call Stack, opening another thread (Enter, a click or `→`) fetches its frames; choosing one makes that thread the one stepped, its variables and watches shown, as VS Code's. lldb-dap's thread list, which missed threads started since the last stop, is asked for again
- **Restart key** - `Ctrl+Shift+F5` restarts debugging, as VS Code's; `Ctrl+K F5` where kitty keeps it

## [0.25.0] - 2026-12-18

### ✨ Added
- **Popup position** - `vcrust.popupPosition`: Quick Open, the command palette, pickers and prompts open at the `top` of the editors (as before, and VS Code), in the `center` or at the `bottom`; placed by their full height, so the line typed in stays put as the list narrows

### 🐛 Fixed
- **Code lenses on Windows** - `▶ Run` quotes its arguments in double quotes for cmd.exe; single quotes reached the program as part of its arguments
- **Tests on Windows** - the bookmark Copy Location test expects the system's separator (`sub\b.txt:2`), as Copy Relative Path gives

## [0.24.0] - 2026-12-18

### ✨ Added
- **Breakpoints** - `F9` or a click left of a line's number sets one, again removes it: a red dot in the gutter, the minimap and the scrollbar; a right click there edits its condition, hit count or log message (a logpoint) or turns it off. They follow edits and renamed files and are kept in the session. While debugging, one the adapter could not place is faint
- **Exception breakpoints** - Run and Debug's Breakpoints section lists the exceptions to stop on as checkboxes, kept per folder: "Rust: on panic" (on by default in a Cargo folder; a function breakpoint on std's `rust_panic`, today's `__rustc::` name and older toolchains') and the adapter's own filters, with its defaults. A panic stops at the line that panicked in your code, not std's, its message in the status bar and by the stopped thread; an exception says what it is
- **The debugged program's terminal** - the program runs in a terminal tab of its own, so it can be typed to: lldb-dap and CodeLLDB run it there, gdb (on Unix) is given the tab's terminal; `"console": "internalConsole"` keeps it in the Debug Console
- **Debug Console input** - typed at its bottom, an expression is evaluated in the paused frame (gdb: a gdb command, `p` evaluating), its value or why not shown; `↑` `↓` go through what was typed, `Tab` completes, `Ctrl+L` clears
- **Values on hover** - paused, resting the mouse on a variable (or a field: `point.y`) shows its value and type, and a struct's fields, above the language server's hover
- **Run and Debug view** - `Ctrl+Shift+D` or the activity bar's new icon: Start, Continue, Pause, the steps, Restart and Stop as buttons; the launch configurations, or while debugging the chosen frame's variables (a tree, fetched as it opens, what changed since the last stop marked) and the call stack, each thread and the stopped one's frames (choosing a caller opens it, tinted green); watch expressions, kept per folder (`Insert` adds one, Debug: Add to Watch the word at the cursor); and every breakpoint, to go to, turn off with `Space` or remove with `Delete`
- **Debugging** - `F5` launches `.vscode/launch.json`'s configuration (variables filled in, `type` picking gdb, lldb-dap or CodeLLDB; CodeLLDB's `cargo` built first) or the Cargo project's binary, built first; Debug: Select and Start Debugging picks one, and a code lens's Debug builds and debugs that test or binary. Where it stops the file opens at the line, tinted with a `▶`; `F10` / `F11` / `Shift+F11` step over, into and out, `F5` continues, `F6` pauses, `Shift+F5` stops, Debug: Restart. The program's output goes to the new Debug Console tab in the panel
- **Debug adapters** - gdb 14+ (`gdb -i dap`), lldb-dap or CodeLLDB, found by platform (lldb-dap first on macOS and Windows), set with `vcrust.debugAdapters`; Debug: Check Debug Adapter says which is found and what it supports
- **TODO highlights** - `TODO`, `FIXME`, `HACK` and `XXX` in comments (whole words) in the accent color, bold, marked over their words in the minimap and in the scrollbar; listed in the Problems view as information from `todo` (`TODO: what follows`), for every file in the workspace (gitignore and `files.exclude` respected, read at start and as files change on disk, open ones as they are edited), filtered by typing and hidden with the information toggle as the rest. `vcrust.todoHighlights` turns them off
- **Stage selected lines** - `Ctrl+K Ctrl+Alt+S` (Git: Stage Selected Ranges) and `Ctrl+K Ctrl+R` (Revert Selected Ranges) take just the selected lines of a change now, not every change they touch, as VS Code's: in the file, its working tree diff, or the gutter peek's Stage and Revert when the selection is in its change. A removed line goes with the new line beside it, as side by side pairs them; with only a cursor, its change goes whole as before
- **Stage, Revert and Unstage Block** - as VS Code's diff editor: with the mouse on a change in a working tree diff, its first row shows Stage Block and Revert Block, in a staged diff Unstage Block; each takes the whole change
- **Line stage buttons** - a `+` by each changed row of a working tree diff, at its left edge, stages that row's lines (inline, a removed line alone); a `−` in a staged diff unstages them. On a row in the selection they take the selection's lines; a tooltip says which
- **Unstage selected lines** - `Ctrl+K Ctrl+N` (Git: Unstage Selected Ranges, `git.unstageSelectedRanges`) in a staged diff unstages the lines of the selected rows, the file untouched; rows are selected there by a click, `Shift`+click, a drag or `Shift+↑` / `↓`, tinted as a selection

### 🔧 Changed
- **Activity bar overflow** - on a terminal too short for every view the gear keeps its place and the views that do not fit go behind a `⋯` slot, a click listing them (a dot when one has a badge); the open view always shows. They used to be cut off, the gear first

### 🐛 Fixed
- **Clicks in diffs** - a click in a working tree diff's text puts the cursor there; it did nothing

## [0.23.0] - 2026-12-17

### ✨ Added
- **Bookmarks view menu** - a right click on a row, or `Shift+F10` / `Menu`: Go to Bookmark (a file's first), Open to the Side (`Ctrl+Enter`), Copy Location (`Ctrl+C`, as `path:line`), Remove Bookmark (a file's: Remove Bookmarks in File) and Clear Bookmarks from All Files, also `Bookmarks: Clear from All Files` in the palette
- **Bookmarks view** - an activity bar icon, its badge the number of bookmarks, opens a sidebar view of them all, as the Bookmarks extension's: each file with its count, under it each bookmark's line number and text (a closed file's read from disk), the one at the cursor selected. A click or `Enter` goes to one (`Space`: and stays), `Delete` removes it or a file's all; `View: Show Bookmarks` opens it
- **Bookmarks in the status bar** - `◆ 2/5`, the file's bookmarks of all, while there are any; a click opens the Bookmarks view
- **Bookmarks** - `Ctrl+Alt+B` bookmarks the cursor's line, or every cursor's (again: unmarked), shown in the gutter's free cell left of the number, at the minimap's right edge and in the scrollbar; `Ctrl+Alt+L` / `Ctrl+Alt+J` go to the next / previous across files, opening closed ones, round to the first / last. Bookmarks move with lines added or removed above them (at every cursor), go with a deleted line, onto the line above with a joined one, move with files renamed or moved in the explorer and go with those deleted there, and are kept for closed files and in the session; a file deleted elsewhere keeps them, marked deleted in the view, but is not gone to. `Bookmarks: List from All Files` and `Bookmarks: Clear` in the palette; the commands carry the Bookmarks extension's IDs for `keybindings.json`
- **Column selection** - a box of the text as a cursor per line, as VS Code's: `Ctrl+Shift+Alt+↑` / `↓` / `PageUp` / `PageDown` grow it from the cursor, `Ctrl+Shift+Alt+←` / `→` then narrow or widen it (without a box they still select by word, as kitty keeps `Ctrl+Shift+←` / `→`); `Shift+Alt`+drag or click draws one from the cursor, a middle-button drag from where it is pressed, which kitty passes on while it keeps `Shift` with the mouse. Visual columns, so tabs and wide characters line up; lines too short for the box get a cursor at their end. The six Column Select commands carry VS Code's IDs (`cursorColumnSelectUp`...) for `keybindings.json`
- **Code lens** - a language server's lenses on a row of their own above their line, as VS Code's (`editor.codeLens`, on by default): rust-analyzer's `▶ Run` over `main`, `▶ Run Tests` / `▶ Run Test` over tests and `N implementations` over traits and types, resolved as they come into view. A click runs one, or Show CodeLens Commands for Current Line in the palette: Run types its cargo command into a new terminal in its folder, the editor kept focused; implementations open in the peek under the line; other servers' run as their commands. Lenses move with lines added or removed above them until the new ones arrive; cursor moves and clicks pass over their rows. No `Debug`: there is no debugger to start
- **Go to Symbol in Workspace** - `Ctrl+Alt+T`, or `#` in `Ctrl+P`, searches symbols across the whole workspace (`workspace/symbol`) as VS Code's `Ctrl+T` does, asking every running language server as you type: unopened files too, best fuzzy match first, each with its kind, container and file; `Enter` opens the file at it. rust-analyzer is started with `workspace.symbol.search.kind` `all_symbols`, so functions and constants are found, not only types (an `initializationOptions` of your own for it replaces that). `Ctrl+T` stays Reopen Closed Editor, as kitty keeps `Ctrl+Shift+T`
- **Scrollable scrollbars** - the scrollbar of an editor, a diff or a Markdown preview scrolls with the mouse, as VS Code's does: drag its thumb, or click the track to jump the thumb's middle there and keep dragging. Before, only the wheel and the minimap scrolled
- **Horizontal scrollbar** - a row under the editor's text when word wrap is off, its thumb showing how far the widest line shown is scrolled sideways; drag it or click the track, as the vertical one
- **Scrollbar options** - `editor.scrollbar.vertical` and `editor.scrollbar.horizontal`, as VS Code's: `auto` (the default: the room kept, the thumb shown when there is more to scroll), `visible` (the track drawn too) or `hidden` (no bar; the text takes its column or row). `vcrust.scrollbarStyle` draws them `line` (┃ ━ on a faint │ ─, the default; before, scrollbars were ▐), `block` (▐ ▄), `thin`, `full`, `shade` or `dots`; `vcrust.scrollbarCharacters` with your own thumb and track, two characters for both bars or four for each its own. Error, warning and conflict marks take the thumb's character
- **Active icon border** - the box round the open view's icon in the activity bar (and the gear's, its menu open) is drawn in the theme's border gradient from left to right, as the Synthwave x Fluoromachine VS Code CSS boxes it (`#743ad5`, `#f222ff`, `#743ad5`; before, the badge gradient clockwise). `vcrust.activeIconBorder` chooses: `gradient` (the default), `badge` (the old look), `plain` (the border color), `accent` or `none`
- **Window title optional** - `vcrust.windowTitle` (on by default) turns off the title, `▶ VCRUST` and the file, folder and app's names: the outer frame's top edge is then a plain line; without the frame, the title bar's row goes to the rest of the workbench
- **Tab border** - a line under the tab bar, as folder tabs: the separators between tabs join it (`┴`), it opens under the active tab (`┘ … └`), and its ends join the sidebar's edge, the lines between groups and the outer frame. On by default; `vcrust.tabBorder` turns it off for the row back

### 🔧 Changed
- **Ctrl+Alt+B** - no longer toggles the sidebar as Ctrl+B does: it bookmarks the line
- **Plain tab separators** - the separators either side of the active tab are drawn in the border color as the others, no longer in the badge gradient's yellow and pink
- **Popups join the lines behind them** - where a popup, hover, menu, notification, peek or the find widget lies across a workbench line (the sidebar's edge, the line under the tabs, the lines between groups, the outer frame), its border is joined to the line (`┬` `┴` `├` `┤`) instead of cutting it off, so the line seems to pass behind it. Only lines in the border color: text and indent guides under a popup stay as they are

### 🐛 Fixed
- **Emoji with VS16** - `⚠️`, `🗂️` and other emoji written with VS16 (U+FE0F) are drawn as text, one width wherever they show. In kitty, scrolling past one (README.md's warning) pushed the rest of its row a column right, leaving stray characters on the scrollbar and the right frame; in the editor the cursor after one was a column off
- **Symbols terminals draw wider** - kitty draws some symbols wider than VCRust counts them (`✍`, README.md's Editor heading, is two cells there, one by Unicode's tables); everything drawn after one in the same update then landed a column right, leaving stray characters on the scrollbar and the right frame while scrolling. After any symbol, emoji or icon the cursor is now placed again, and the cell after it is drawn first, so such a symbol shows whole without moving the rest of its row, whichever width the terminal gives it

## [0.22.0] - 2026-12-14

### ✨ Added
- **Markdown preview from a tab's menu** - a Markdown file's tab menu has Open Preview to the Side, as `Ctrl+K V` does
- **Move tabs between groups** - `Ctrl+Alt+Right` / `Ctrl+Alt+Left` (VS Code's Move Editor into Next / Previous Group) move the tab to the end of the next or previous group's tabs, from the last group into a new one; *View: Move Editor into New Group* puts it alone in a new group after its own. The tab moves rather than copies, and a group left empty closes, as when dragging it. All three are in a tab's menu where they apply
- **Split from a tab's menu** - a tab's right-click menu has Split Right and Split Down, copying the tab into a new group beside or below as `Ctrl+\` and `Ctrl+K Ctrl+\` do, and Split Left and Split Up (*View: Split Editor Left / Up* in the palette), the new group before the tab's own; only the way existing groups go (they share one direction), and none at four groups or on Settings
- **Dim unfocused groups** - with the editor split, the groups other than the focused one are drawn a little darker below their tabs: text, line numbers, breadcrumbs, the minimap, and diffs, previews or Settings shown there, each cell's color blended 30% toward its background, which stays. Off by default; `vcrust.dimUnfocusedGroups` turns it on
- **Active tab gradient** - `vcrust.activeTabGradient` (off by default) underlines the focused group's active tab with the gradient of the sidebar's selected row, along with its tape marker

### 🔧 Changed
- **Background highlighting** - a jump far into a big file (Ctrl+End, Go to Line, a session reopening deep in one) is highlighted on a background thread: the colors fill in, every ~30 ms, while frames stay short (under 10 ms on a 100,000-line file, where 0.21.1 took two minutes of 150 ms frames to color the end). Edits and theme changes stop it and start over from the changed line; the few hundred lines nearest what is shown are still highlighted on the spot, so typing never shows plain text
- **Incremental highlighting after edits** - an edit re-highlights from the line before it only until the grammar is back where it was, at most a checkpoint (16 lines) further, and keeps the rest, moved by the lines added or removed; before, everything from the edit to the bottom of the screen and the minimap was done again on every key. An edit that does change what follows (opening a block comment or a string) still re-highlights as far as it reaches

### 🐛 Fixed
- **Fewer whole-file scans per key** - three costs of every key in a big file: the merge-conflict count first checks the text for a `<<<<<<<` (a fast byte search) and skips its line scan without one; the enclosing bracket pair for the guide reads only the brackets highlighting found, not every char of up to 5,000 lines, and is kept while the text and cursor stay; and sticky scroll on a blank line or below a finished block no longer walks up 5,000 lines trying each. On a 100,000-line file Enter at the end went from about 23 ms a frame to 6
- **Word highlight while typing** - the other occurrences of the word at the cursor are looked for only in the lines shown and the minimap's, not the whole file after every key (about 27 ms a key on a 100,000-line file)
- **Large files redraw 10× faster** - each frame scanned the whole file for merge-conflict markers twice (about 130 ms on a 100,000-line file); the scan now reads only lines starting with a marker's character, once per edit. Typing, scrolling and Page Down there went from about 140 ms a frame to 13-35 ms
- **No panic when a thread can't start** - if the git operation thread fails to start (out of threads or memory), the status bar says so instead of the app panicking with unsaved work open; the input thread failing at startup is an ordinary error

## [0.21.1] - 2026-12-11

### 🐛 Fixed
- **Tests on Windows** - the link test expects a missing file's path with the system's separator (`doc\x.md` on Windows)

## [0.21.0] - 2026-12-11

### ✨ Added
- **Zen mode** - `Ctrl+K Z` (View: Toggle Zen Mode, also in the gear's menu): the focused editor's text alone in a centered column, without the title, activity bar, sidebar, panel, status bar, tabs, breadcrumbs, line numbers, minimap or scrollbar, over the background glow across the whole screen; below the last line a sunset grid scrolls slowly toward you, still with `workbench.reduceMotion` (`vcrust.zenGrid`, on by default, turns it off). `Ctrl+K Z` again, `Esc` `Esc`, or the sidebar or panel taking focus leaves it
- **Undercurl** - errors, warnings and infos are underlined with a wavy line (`CSI 4:3 m`) in their color in kitty, WezTerm and Ghostty, as is the link under a Ctrl-held mouse; other terminals and tmux keep the straight colored underline. `vcrust.undercurl`, on by default
- **Hyperlinks** - `http(s)://`, `ftp://`, `file://` and `mailto:` URLs in the editor, the Markdown preview (code blocks too) and hovers: Ctrl+click opens one with the system's handler (`xdg-open`, `open`, Windows' URL handler), in the editor in place of Go to Definition; with Ctrl held, the link under the mouse is underlined, wavy in kitty, WezTerm and Ghostty (in terminals with the kitty keyboard protocol, also when Ctrl is pressed with the mouse already resting on it; `vcrust.linkUnderline`, on by default, turns it off). In the preview a plain click follows a link, a relative one (`[notes](doc/notes.md)`) opening that file in VCRust, previewed if Markdown. They are OSC 8 links too, for the terminal's own link click (kitty: Ctrl+Shift+click). The editor links the whole URL even where scrolling cuts it off; the preview links a `[text](url)` link's text to its destination and keeps a wrapped URL whole. Each character keeps its colors. `vcrust.hyperlinks` (on by default) turns the OSC 8 links off for terminals that show the sequences
- **Pause badge** - the status bar's badge shows `❚❚ PAUSE` while the terminal is in the background (where it reports focus, as kitty, WezTerm, Ghostty and most others do), back to `▶ PLAY` or `● REC` on return; `vcrust.pauseBadge` (on by default) turns it off
- **Graph splitter** - a line between Source Control's changes and its Graph, joined to the borders on either side; drag it to give either more room (the changes keep a row and the graph a commit; dragging a folded graph unfolds it). The height stays for the session and the folder's next one
- **Foldable Source Control sections** - Merge Changes, Staged Changes, Changes and Stashes fold to their heading (its count and buttons kept) with a click on it, Enter or Space, or `←` / `→`; headings are selectable, `←` from a file goes to its heading, and folded sections come back with the session
- **Sidebar row hover** - the Explorer, Search, Source Control, Graph or Outline row under the mouse is highlighted as Quick Open's selection: on the border color, its quiet text white, but not Source Control's section headings; hovering only shows, it doesn't select
- **Dim inactive tabs** - the names of tabs other than the active one are drawn darker, the text color faded toward the background; `vcrust.dimInactiveTabs` (on by default) turns it off

### 🔧 Changed
- **Tape-marked active tab** - the active tab is marked `▶`, or `●` while unsaved, as the status bar's PLAY / REC badge, between separators in the badge gradient's yellow and pink, instead of underlined; its close button stays while it is unsaved. In an unfocused group the marker is dim and the separators plain
- **Tighter activity bar** - neighboring views' slots share the row between them, so the icons sit two rows apart (three in `wide`) and a box's edge is its neighbor's; where the open view's box meets the gear's, their edge joins as `├───┤`. Source Control's change count stays on top when the view below it is open
- **Activity bar hover box** - the view or gear under the mouse is boxed in the borders' color (bracketed when compact) instead of tinted; next to the open view the two share their edge, in the open one's colors

## [0.20.0] - 2026-12-11

### ✨ Added
- **Toasts** - notifications that come on their own (a push's or pull's result, hook output, a language server's failure) slide in at the bottom right, up to three stacked, and fade after five seconds; a click dismisses one, opening the bell clears them, and the bell keeps them all as before. `vcrust.toasts` (on by default) turns them off; with `workbench.reduceMotion` they neither slide nor fade
- **Rainbow indent guides** - `vcrust.rainbowIndentGuides` (off by default, per language too) colors each indent level's guide in the bracket pair color of its depth, faint, the cursor's block brighter
- **Eject** - closing the last tab slides the welcome page's cassette in from above, easing into place, before its reels start turning; off by default, `"vcrust.ejectAnimation": true` turns it on (not with `workbench.reduceMotion`)
- **Rounded corners** - `vcrust.roundedCorners` (off by default) draws every box with `╭╮╰╯` corners: popups, menus, the find widget, hovers, peeks, the outer frame and the activity bar's box; joints such as `├` and `┴` stay square
- **Activity bar sizes** - `vcrust.activityBarSize`: `default`, `compact` (the old four columns and two rows a view, for small terminals) or `wide` (ten columns, a word under each icon: Files, Search, Git, Outline)
- **Activity bar hover** - the view or gear under the mouse is tinted, its icon brightened
- **Key Hints setting** - `vcrust.keyHints` (on by default) hides the status bar's idle key hints
- **Spinners** - a braille spinner turns in the status bar before a running push, pull, fetch or sync (kept till it is done, past other messages) and before a busy language server's progress; still with `workbench.reduceMotion`, gone with `vcrust.spinners` (on by default) off
- **Tape flash** - undo and Ctrl+Home flash `◀◀ REW` in the status bar's badge for a moment, redo and Ctrl+End `▶▶ FF`, before it goes back to `▶ PLAY` / `● REC`; `vcrust.tapeFlash` (on by default) turns it off
- **Smooth scrolling** - Page Up / Down, jumps (to a definition, a match, a line) and minimap clicks glide to where they go over a few frames, easing out, instead of snapping; a far jump glides its last screen. The wheel and dragging the minimap stay immediate. `"editor.smoothScrolling": true` turns it on (it is off by default, as in VS Code); `workbench.reduceMotion` keeps it off

### 🔧 Changed
- **Roomier activity bar** - six columns wide with each view in a three-row slot, the icon centered and the whole slot clickable; the open view is boxed in the badge gradient instead of marked on the left (bracketed in `compact`), and the change count sits at Source Control's icon's corner, set into the box's bottom edge while it is open. The gear's slot is as high as a view's, the whole of it clickable, and boxed while its menu is open (`Manage` under it in `wide`)
- **Random key hints** - the idle status bar names three keys drawn anew each run from some thirty (`Ctrl+P open file`, `Alt+Z word wrap`, `Ctrl+K Ctrl+T themes`...), in your keybindings, instead of always `Ctrl+S save · Ctrl+B sidebar · Ctrl+Q quit`

### 🐛 Fixed
- **A post-commit push isn't news** - with `git.postCommitCommand`, the bell no longer counts the push's own `Pushing...` as an unread notification

## [0.19.1] - 2026-12-11

### 🐛 Fixed
- **Tests on macOS and Windows** - the open-editor limit test compares paths as files, so `/var` through `/private/var` and Windows' short names pass; the `doc/COMMANDS.md` check reads a CRLF checkout too

## [0.19.0] - 2026-12-11

### ✨ Added
- **Auto save after a delay** - `"files.autoSave": "afterDelay"` saves every edited file once typing pauses for `files.autoSaveDelay` milliseconds (1000 by default), as in VS Code; before, it meant off
- **Auto closing settings** - `editor.autoClosingBrackets` and `editor.autoClosingQuotes`, as in VS Code: `languageDefined` (the way so far), `always`, `beforeWhitespace` or `never`; with `never` a closer already there is typed rather than stepped over
- **Cursor style** - `editor.cursorStyle`: a `line` (the bar, as before), `block` or `underline`; `line-thin`, `block-outline` and `underline-thin` draw as the nearest the terminal has
- **Scroll Beyond Last Line** - `editor.scrollBeyondLastLine` off stops the editor with the last line at the bottom, rather than scrolling on till it is at the top
- **Cursor Surrounding Lines** - `editor.cursorSurroundingLines` keeps that many lines in view above and below the cursor as keys move it (up to half the editor); a click scrolls nothing
- **Match Brackets** - `editor.matchBrackets`: `never` leaves the bracket at the cursor and its match untinted; `always` and `near` tint them
- **Occurrences Highlight** - `editor.occurrencesHighlight` `off` stops tinting the word at the cursor elsewhere in the file and marking it in the minimap; VS Code's older `true` and `false` are read too
- **Mouse Wheel Scroll Sensitivity** - `editor.mouseWheelScrollSensitivity` multiplies the three lines a wheel notch scrolls the editor; fractions like `0.5` too
- **Word Wrap Column** - `editor.wordWrap` takes VS Code's `wordWrapColumn` and `bounded` too, wrapping at `editor.wordWrapColumn` (80) or the editor's edge, whichever is nearer; before, they meant off
- **Trim Final Newlines** - `files.trimFinalNewlines` takes the blank lines off the end of a file when saving, keeping the line break after its last text, in the same undo step as the other save tidying
- **Eol** - `files.eol` picks the line break of new files and files without one: `"\n"` (LF), `"\r\n"` (CRLF) or `"auto"`, the system's, as before
- **Encoding** - `files.encoding` sets the encoding of new files (`utf8`, `utf8bom`, `utf16le`, `utf16be`, `iso88591`, `windows1252`); with `iso88591`, files that aren't UTF-8 read as ISO 8859-1 rather than Windows 1252
- **Explorer confirmations** - an entry dropped on a folder is moved once confirmed, as in VS Code; `explorer.confirmDragAndDrop` and `explorer.confirmDelete` turned off move or trash without asking. Both are in the Settings editor's new Explorer group
- **Terminal settings** - `terminal.integrated.shell.linux` (`.osx`, `.windows`) and `terminal.integrated.shellArgs.linux` pick the program a new terminal runs and its arguments, rather than `$SHELL`; `terminal.integrated.scrollback` the lines it keeps (5000). In the Settings editor's new Terminal group, where texts and argument lists are typed too
- **Show Tabs** - `workbench.editor.showTabs`: `single` shows only the active tab over each editor, `none` no tab bar at all (VS Code's older `false` too); `Ctrl+Tab` still goes through them
- **Limit open editors** - `workbench.editor.limit.enabled` keeps each group to `workbench.editor.limit.value` tabs (10): opening one more closes the least recently used, never the active one or one with unsaved changes; `Ctrl+Shift+T` reopens them
- **Startup Editor** - `workbench.startupEditor` picks what shows when VCRust starts with no file given or kept from last time: the welcome page, `none`, a `newUntitledFile`, the folder's `readme`, or a `terminal`
- **Autofetch** - `git.autofetch` fetches from the remotes in the background every `git.autofetchPeriod` seconds (180), saying nothing, so the sync item's counts and the graph stay current
- **Confirm Discard** - `vcrust.confirmDiscard` off discards changes from Source Control without asking (tracked changes are lost, untracked files go to the trash)
- **Inline blame template** - `git.blame.editorDecoration.template` sets inline blame's text with VS Code's `${authorName}`, `${authorDateAgo}`, `${authorDate}`, `${subject}`, `${hash}` and `${hashShort}`; by default `${authorName}, ${authorDateAgo} • ${subject}`, as before
- **Post Commit Command** - `git.postCommitCommand`: `push` or `sync` runs after each commit
- **Search exclude** - `search.exclude` leaves globs out of the Search view (and Replace in Files) only, the explorer and Quick Open still showing them; VS Code's defaults, `**/node_modules`, `**/bower_components` and `**/*.code-search`, are on unless set `false`
- **Language server settings** - `vcrust.languageServers`, by server name: `false` turns one off, an object sets its `command`, `args`, `env`, `languages` (by VCRust's language name, or `.ext`) and `initializationOptions`, and a new name adds a server for any language. Saved, the running servers restart with it
- **Settings by language** - VS Code's `"[markdown]": {"editor.wordWrap": "on"}` (or `"[markdown][plaintext]"`) gives a language its own editor and file settings: wrap, rulers, indentation, tab size, save tidying, format on save, auto closing and the rest; the tab size follows the active file's
- **Settings by group** - `@group:git` in the Settings editor's search (or the start of a group's name, `@group:text`) shows that group's settings; a click on a group's heading types it
- **Reset Modified Settings** - `Reset N Modified` beside the Settings editor's settings.json link, or `Preferences: Reset Modified Settings` in the palette, takes every changed setting back to its default once confirmed, the rest of settings.json kept
- **Keys VCRust doesn't use** - the Settings editor lists the keys settings.json sets that VCRust doesn't use (VS Code's others) last, under `Not Used by VCRust`, when the search matches them; a click opens settings.json at the line
- **Workspace settings** - the open folder's `.vscode/settings.json` goes over the user's settings.json (objects as `files.exclude` add to it), reloaded when it changes; the Settings editor's `User` and `Workspace` tabs edit either file, a setting the workspace overrides marked under User; `Preferences: Open Workspace Settings` and `(JSON)`; language servers, the post-commit command, the shell and the confirmations to skip apply only from the user's

### 🔧 Changed
- **Toggles write where the setting applies** - `View: Toggle Minimap`, `View: Toggle Word Wrap`, `Git: Toggle Blame Editor Decoration`, the theme and tab size pickers change `.vscode/settings.json` when it sets the key, and `Alt+Z` the language's `"[markdown]"` block when that sets `editor.wordWrap`; before, the change went to the user's settings.json, where the other value overrode it
- **Wrong values in settings.json** - one setting of the wrong type or out of range no longer keeps the whole file from applying: it keeps its default, the status bar says why, and the Settings editor marks it `• Invalid` with the reason under its title

### 🐛 Fixed
- **Silent git failures** - a git command that failed without a message was reported as `git --literal-pathspecs failed` instead of by its name
- **Tab size picker past 8** - with `editor.tabSize` over 8 the picker selected no row, so `Enter` did nothing; it now lists sizes up to the current one
- **Save with Encoding that fails** - a file that cannot be written in the chosen encoding (`€` in ISO 8859-1) was left marked modified though nothing changed
- **Symlinked settings** - changing a setting from the Settings editor replaced a symlinked `settings.json` (as dotfile managers make) with a plain file; it now writes the file the link points to
- **Renames in unopened files** - a language server's rename trimmed trailing whitespace and added a final newline in files that weren't open, when those save settings were on; like Replace in Files, it now changes only what the server asked
- **Symbols that start together** - from servers that list symbols flat, one starting where its container starts (`export default class`) could show beside it rather than in it, in the Outline, breadcrumbs and `Ctrl+Shift+O`
- **Bracket match beside an unmatched one** - with an unmatched bracket just before the cursor, the matched one just after it was neither highlighted nor reached by `Ctrl+Shift+\`
- **Inline blame with staged changes** - lines were looked up at their place in the index but blamed at `HEAD`, so after staging lines above them the blame named the wrong commit, and staged lines got an old commit's; staged lines now show as uncommitted, the rest by where they are in `HEAD`
- **Save All and auto save tell the language server** - files saved by `Ctrl+K S` or `files.autoSave` weren't reported as saved, so servers that check on save (rust-analyzer's `cargo check`) left their problems stale
- **Search with a regex that can match nothing** - `x*`, `^` or `a?` in the Search view listed an empty match on almost every line, and in a file with non-ASCII text stopped the search for good, still showing it running
- **Recent files after an Explorer move** - a file moved, renamed or deleted from the Explorer stayed in Quick Open's recent files and in `Alt+Left` / `Alt+Right` under its old path, where opening it started a new empty file; they now follow it, or drop it
- **Reopening a tab after an Explorer move** - `Ctrl+Shift+T` skipped a closed file once it was renamed or moved from the Explorer; it now reopens it at its new path
- **Change marker hover with staged changes** - hovering a gutter marker named the commit of the wrong line once lines above it were staged, like inline blame did; it now looks the old line up where it is in `HEAD`
- **Wheel over the Problems view** - the mouse wheel scrolled the terminal hidden behind it, so a long list could only be scrolled with the keys
- **Accepting conflicts from a read-only diff** - `Merge Conflict: Accept...` from the palette or `Ctrl+K C` / `I` / `B` in Compare Conflicts or a staged diff changed the file hidden behind it; like other edits there, they are now refused

## [0.18.0] - 2026-12-10

### ✨ Added
- **Command IDs** - `Ctrl+K Ctrl+S` lists every command, not only those with a key, with the ID `keybindings.json` takes; type to search titles, IDs or keys, `Ctrl+C` copies the selected ID. [COMMANDS.md](doc/COMMANDS.md) lists them all, generated from the code
- **Keys kitty leaves alone** - kitty's default shortcuts take many `Ctrl+Shift` keys, so each now has another: `Ctrl+Alt+P` (Command Palette, besides `F1`), `Ctrl+K F` (Find in Files), `Ctrl+Alt+E` (Explorer), `Ctrl+Alt+G` (Source Control), `Ctrl+Alt+K` (Delete Line), `Ctrl+Alt+O` (Go to Symbol), `Ctrl+F2` (every occurrence, VS Code's Change All Occurrences), `Ctrl+Alt+[` / `]` (fold, unfold), `Ctrl+Alt+Enter` (line above), ``Ctrl+Alt+` `` (new terminal), `Ctrl+Alt+Space` (parameter hints), `Ctrl+K Alt+Z` (stash pop), `Ctrl+Alt+Shift+←` / `→` (select by word) and `Ctrl+Alt+Shift+Home` / `End` (select to the file's start or end). Or move kitty's own with `kitty_mod ctrl+alt+shift` in `kitty.conf`
- **Minimap and inline blame in the gear's menu** - checked while on; picking one turns it off or on
- **Recent commands kept** - the palette's last used commands, listed first, come back with the folder's session
- **Close Saved** - closes the group's tabs without unsaved changes; in the tabs' menu between Close to the Right and Close All, and `Ctrl+K U`
- **Reopen Closed Editor** - `Ctrl+Shift+T` (or `Ctrl+T`, which kitty leaves alone) brings back the last closed file tab at its cursor and scroll, then the one before, up to 20; files gone from disk are skipped
- **Copy Relative Path** - the path from the workspace folder, in the explorer's and the tabs' menus and the palette; `Ctrl+K Shift+P`, or VS Code's `Ctrl+K Ctrl+Shift+C` where the terminal lets it through
- **Color swatches** - a cell of the color before `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`, `rgb()` / `rgba()` and `hsl()` / `hsla()` literals, with its alpha blended into the background, and before the language server's colors (`textDocument/documentColor`); in any file, `settings.json` and themes too. `editor.colorDecorators` turns them off; in Markdown and plain text a bare `#123` stays an issue number
- **Expand / shrink selection** - `Shift+Alt+Right` grows the selection to the next region around it: the word, a string's contents then the string, brackets' contents then the brackets, the line's text, a block (a folding region, its closing line included), the whole file. A language server's selection ranges join in from the second press. `Shift+Alt+Left` retraces the steps back to the caret; Expand Selection and Shrink Selection are in the palette
- **Notifications** - a bell at the right end of the status bar lists the last 50 messages, newest first, after the bar has moved on: type to filter, `Enter` copies one, the last row clears them. Messages that came on their own (git results and hook output, language server failures) are counted beside the bell once they leave the bar, till the list is opened; replies to a key or click are listed without a count. `Notifications: Show Notifications` and `Clear All Notifications` in the palette
- **Resizable panel** - drag the panel's top edge (the header's free space) to make it taller or shorter. Its height, and whether it is open on the terminal or Problems, come back with the session; terminals reopen as fresh shells in the folders they were in (on Linux; elsewhere in the workspace folder), the editor keeping focus
- **Maximize the panel, zoom a group** - a chevron in the panel's header (View: Toggle Maximized Panel) lets the terminal or Problems take the whole editor area; the chevron again, or moving to an editor, restores it. `Ctrl+K Shift+M` (View: Toggle Maximize Editor Group) gives the focused group the whole window, hiding the sidebar, the panel and the other groups till pressed again; a split, a closed group or bringing back the sidebar or panel ends it too
- **Drag tabs** - drag a tab along its bar to reorder it, onto another group's tabs or text to move it there, or onto the outer quarter of an editor to split it off on that side; a bar marks where it goes and the group (or the half a split takes) is tinted as the explorer's drop folder. The moved tab becomes active, a group left empty closes, and a file already open in the target group is just brought forward there
- **Peek Definition and References** - `Alt+F12` (`Peek Definition`, also in the editor's menu) opens the definition in a box under the line, as the change peek does, and `Shift+F12` the references, instead of jumping or listing: the target's code with the theme's highlighting, its line marked and the symbol tinted, and with several targets their files, lines and text listed beside it (where there is room). `↑` `↓` or the title's arrows pick one, `Enter`, a double click or a click on the code goes there, `Esc` or a click elsewhere closes it, and any other key closes it and does its own job. In `keybindings.json` as VS Code's `editor.action.peekDefinition`
- **Replace in files** - `Ctrl+Alt+H` or `Ctrl+Shift+H` (`Search: Replace in Files`), or the chevron left of the Search view's query, shows a replace input under it. Each match previews its replacement, struck through with the new text after it; `Ctrl+Enter` or `Ctrl+Shift+1` (`Search: Replace`) or the selected row's button replaces that match or every match in that file, `Ctrl+Alt+Enter` (`Search: Replace All`) or the button right of the input all of them once confirmed, with `$1` and `${name}` groups in regex mode. Open files change in place as one undo step each, unsaved; the rest are written with their encoding, line endings and other lines kept. In `keybindings.json` as VS Code's `workbench.action.replaceInFiles`, `search.action.replace` and `search.action.replaceAll`. Kitty keeps `Ctrl+Shift+H` (its scrollback) and `Ctrl+Shift+1` (its first window) unless `kitty.conf` maps them to `no_op`

### 🔧 Changed
- **Search in files** - open files are searched as edited, not as last saved

### 🐛 Fixed
- **`Ctrl+Space` under kitty's keyboard protocol** - suggestions (and `Ctrl+Shift+Space`, the signature) toggled the terminal instead; only legacy terminals, which send ``Ctrl+` `` as `Ctrl+Space`, toggle it now

## [0.17.0] - 2026-12-09

### ✨ Added
- **Markdown preview** - `Ctrl+Alt+V` (`Markdown: Open Preview`) previews a Markdown file in a tab, `Ctrl+K V` (`... to the Side`) or the button right of its tabs beside it: headings, emphasis, links, lists and task lists, quotes, tables, rules and code blocks highlighted by their language, in the theme's colors, wrapped to the tab and following every edit. HTML shows its text and an image its alt text; arrows, pages, `Home`, `End` and the wheel scroll it, and the same keys go back to the file

### 🐛 Fixed
- **AltGr on Windows** - characters typed with AltGr (`@`, `{`, `}`, `[`, `]`, `\`, `€` on a German layout) now type: Windows reports them as Ctrl+Alt, and they were taken for shortcuts

## [0.16.0] - 2026-12-09

### ✨ Added
- **Minimap marks** - git changes as a bar on the minimap's left edge, in the gutter's colors (added green, modified blue, deleted red), and the `editor.rulers` columns as faint stripes behind the code
- **Multiple cursors** - `Ctrl+D` selects the word, then adds its next match as another cursor; `Ctrl+Shift+L` puts one at every match; `Ctrl+Alt+↑` / `↓` (or `Ctrl+Shift+↑` / `↓`) add one above or below, and `Alt`+click one anywhere. Typing, `Enter`, `Tab`, deleting and every move go at each, as one undo step that brings the cursors back; `Ctrl+C` / `Ctrl+X` take a line per cursor, and `Ctrl+V` gives each its line back. The status bar counts the selections; `Esc` goes back to one cursor. In the palette and `keybindings.json` as VS Code's `editor.action.addSelectionToNextFindMatch`, `selectHighlights`, `insertCursorAbove` and `insertCursorBelow`

### 🔧 Changed
- **Documentation** - the README keeps the screenshots, the highlights, the everyday keys and a quick install; every feature moved to `doc/FEATURES.md`, building, the command line, releases and dependencies to `doc/INSTALL.md`. The release archives carry them, and `doc/KEYS.md`, in a `doc/` folder

## [0.15.0] - 2026-12-09

### 🐛 Fixed
- **Open Recent** - switching folders stalled for two seconds; it is immediate now

### 🔧 Changed
- **Session restore** - a folder also reopens with the Source Control Graph folded or unfolded as left, the Problems view's severity filters, the diff layout (inline or side by side), and the Find and Search toggles (case, whole word, regex)

## [0.14.1] - 2026-12-09

### 🐛 Fixed
- **Lines after a form feed** - a form feed, a vertical tab, U+0085, U+2028 or U+2029 no longer starts a line: language servers, git and the search count lines by `\n`, `\r\n` and `\r` alone, and VCRust now does too. Before, every line after one was a line off for them: diagnostics, go to definition and search results landed a line out, rename, formatting and code actions changed the wrong text, and the gutter's markers and diffs were misplaced
- **A window a row high or a column wide** - with a file open, VCRust crashed in a terminal one row high or one column wide (or four by four or less); it draws no text there now
- **Replace All** - replaced the first 19,999 matches only, where the count stops, and said so as if that were all of them; it replaces every match now
- **Rename after typing on** - a rename whose answer came after the file was typed on made its edits where the names had been; it is left out now, with a word to rename again
- **Inlay hints of a server still loading** - a file opened before rust-analyzer had loaded the project showed no hints till it was edited: VCRust now tells servers it takes `workspace/inlayHint/refresh`, and asks for the shown files' hints again when one comes
- **Signature help** - a server's parameter range given backwards crashed VCRust; it marks no parameter now
- **Explorer undo** - an undo that failed (the file moved on by another program, say) was lost; it stays, to try again
- **Open Recent with unsaved changes** - after the warning, picking the folder again left edits made since then too; an edit since asks again

### 🔧 Changed
- **Screenshots** - the README shows the welcome tape and its shelf, Source Control with the graph and a diff, rust-analyzer's inlay hints and code actions, and a light theme with the theme picker

## [0.14.0] - 2026-12-07

### ✨ Added
- **A tape's menu** - a right click on a tape of the welcome page's shelf opens its menu: Open, Copy Path, and Remove from Recently Opened, which forgets the folder's session (it leaves the shelf and Open Recent, and opens as new); `vcrust.recentFolders` says how many tapes the shelf holds (5; 0 for none)
- **A shelf of recent folders** - under the welcome page's cassette (beside it in a wide, short window; under the one-line logo in a small one), a tape lying flat for each of the last five folders worked in, each in a color of the theme of its own: its name, where it is and when it was left. Resting on one says where it is, when it was left, the tabs it was left with and its branch; a click opens it in place of this one, as Open Recent does
- **Open Recent** - `Ctrl+R` (`File: Open Recent...`) lists the other folders worked in, from their saved sessions, the last left first, with where they are and when they were left; `Enter` opens one in place of this one, as it was left: VCRust starts over there in the same terminal, its shells, language servers and watchers ending with the old folder. With unsaved changes, picking it again leaves them
- **A cassette on the welcome page** - with no tab open, a VHS tape in the theme's colors: its reels turn, its tape winds from the left reel to the right over three minutes, then rewinds fast (`◀◀ VCRUST`); the keys to begin with stay under it, and a small window shows the one-line logo as before. `workbench.reduceMotion` set to `"on"` keeps it still, rewound

### 🐛 Fixed
- **Tests on Windows** - four tests failed there (a path's separator, and git refusing the `\\?\C:\` paths of the bare repositories they made), which stopped the 0.13.0 release before its binaries and crates.io: this release carries 0.13.0 too

## [0.13.0] - 2026-12-07

### ✨ Added
- **Inlay hints** - the language server's inferred types and parameter names, faded, between the text; the cursor sits before a hint at its spot and steps over it, clicks land on the text they point at, and the line being edited drops its stale ones until new ones come; `editor.inlayHints.enabled` (`"on"` or `"off"`) turns them off
- **Code actions** - a lightbulb by the cursor's line when the language server has fixes for it; `Ctrl+.` or a click on it lists them (quick fixes first, the preferred on top, then refactors and source actions) and makes the one picked as one undo step, in every file it touches; an action's command runs on the server, whose edits are made the same way
- **Hover delays** - `editor.hover.delay` for the text's hover and `workbench.hover.delay` for every other, in milliseconds (500 each, as before)
- **Hovers can be turned off** - `editor.hover.enabled` (`"on"` or `"off"`, as VS Code) for the text's problems and docs (`Ctrl+K Ctrl+I` shows them anyway), `vcrust.workbenchHovers` for every other hover: tooltips, the status bar's, the rows', tabs', commits' and the blame's
- **Smaller hovers** - Source Control's icon counts the pending changes behind its badge, a merge conflict's actions say their whole name and key, and a fold chevron says Fold or Unfold and which lines
- **Hovers on cut-short rows** - a search match's whole line and place (a file's count of matches), a problem's whole message with its source, code and place, a stash's whole message, name and file count, and an outline symbol's kind, lines and detail
- **The blame's hover** - resting on the current line's blame shows its commit in full, as a graph commit's hover does, and what a click opens
- **Row hovers in the Explorer and Source Control** - a file's path and its change in words instead of a letter, staged or not; a folder's count of changed files inside; and whether git ignores an entry
- **Status bar hovers** - each item says what it shows and what a click does: the branch and its upstream, the commits to pull and to push, the errors and warnings, the badge's unsaved file, the language server's whole progress, and the position, indentation, encoding, line ending and language pickers with their keys
- **Button tooltips** - resting the mouse on a button says what it does and its key, as VS Code's do: the views' title and row buttons, the graph's, the search and find toggles, the diff and split buttons, the tab arrows, the panel's and the peek's
- **More keys** - `Ctrl+K Ctrl+M` the minimap, `Ctrl+K Ctrl+B` the blame, `Ctrl+K Ctrl+D` Open Changes, `Ctrl+K Ctrl+Enter` commit from anywhere, `Ctrl+K Ctrl+Shift+Down` / `Up` pull and push, `Ctrl+K Ctrl+C` compare a conflict's sides; the man page lists these and the other new keys
- **Indentation and language pickers** - a click on `Spaces: 4` offers Indent Using Spaces, Indent Using Tabs, Change Tab Display Size and Convert Indentation to Spaces or Tabs; a click on the language (or `Ctrl+K M`, Change Language Mode) highlights, comments and suggests snippets for the file as another language
- **More of the status bar clickable** - `Ln, Col` opens Go to Line, and the idle hint's `Ctrl+S save` and `Ctrl+B sidebar` run what they say
- **Change arrows on a diff** - `↑` and `↓` right of a diff's tabs go to the previous and next change, as `Shift+Alt+F5` and `Alt+F5`
- **Search's title buttons** - Refresh, Clear Search Results and Collapse All (Expand All once all are), each in the palette too
- **Fetch, pull and push on the graph** - beside the graph heading's refresh, as in VS Code, when the sidebar is wide enough
- **Source Control's title buttons** - commit, refresh (`Git: Refresh`, in the palette too) and `⋯`, a menu of Pull, Push, Fetch, Sync, Checkout to, Create Branch, Publish Branch, Stash, Pop Stash, Apply Stash and Drop Stash
- **A problem's menu** - a right click on a problem (or `Shift+F10`, the Menu key) opens its menu: Go to Problem and Copy Message; `Ctrl+C` in the Problems view copies the selected one's message
- **An explorer entry's menu** - a right click on a file or folder (or `Shift+F10`, the Menu key) opens its menu: New File, New Folder, Open to the Side, Cut, Copy, Paste, Copy Path, Rename, Delete and View File History; `Ctrl+Enter` opens a file to the side, and the explorer's cut, copy and paste are in the palette
- **A tab's menu** - a right click on a tab opens its menu: Close, Close Others, Close to the Right, Close All, Keep Open, Copy Path, Reveal in Explorer View and View File History; the new commands are in the palette too, Close All on `Ctrl+K W` and Copy Path on `Ctrl+K P`; closing several keeps any tab with unsaved changes
- **A changed file's menu** - a right click on a file in Source Control (or `Shift+F10`, the Menu key) opens its menu: Open Changes, Open File, Stage or Unstage Changes, Discard Changes and View File History; `Git: Open Changes` and `Git: Open File` act on the file selected there
- **The editor's menu** - a right click in the text (or `Shift+F10`, the Menu key) opens VS Code's context menu: Go to Definition, Go to References, Rename Symbol, Format Document, Cut, Copy, Paste and the Command Palette; the cursor goes where it was clicked, unless text is selected
- **Tab bar arrows** - with more tabs than fit, `‹` and `›` at the bar's ends, bright where tabs are out of sight that way; a click scrolls a tab
- **Stash buttons and keys** - the Changes header's stash button and `Ctrl+K Ctrl+Z` stash the changes; the Stashes header's pop button pops the newest, and `Ctrl+K Ctrl+Shift+Z` picks one to pop
- **A commit's menu button** - the selected commit of the graph ends with `⋯`, which opens its menu; a commit's hover says how to reach its actions
- **Ways into the file history** - `Ctrl+K Ctrl+H` and a history button right of a tracked file's tabs open `Git: View File History`; a click on the current line's blame opens what its commit did to the file (on `You, Uncommitted changes`, the file's changes). A diff's buttons no longer cover the last tabs on a narrow tab bar
- **Merge conflict keys** - `Alt+F8` / `Shift+Alt+F8` go to the next / previous conflict, `Ctrl+K C`, `Ctrl+K I` and `Ctrl+K B` accept the current, incoming or both changes at the cursor; the sides are marked in the minimap and the scrollbar, and the status bar counts the file's conflicts (`⇄ 2 conflicts`), a click going to the next
- **Stash** - `Git: Stash` asks a message and puts every change away, untracked files too (unsaved files saved first); `Git: Pop Stash...`, `Git: Apply Stash...` and `Git: Drop Stash...` pick one, a drop asked first. Source Control lists them under Stashes: `→` (or `Enter`) unfolds one into its files, each opening as a read-only diff of what the stash holds of it, and a selected stash's buttons drop, apply and pop it (`Delete` drops it too)
- **Commit actions in the graph** - a right click on a commit (or `Shift+F10` / the Menu key on the selected one) opens its menu, as VS Code's: Checkout (Detached), Create Branch... (there, asking its name), Cherry Pick and Revert, each asked first and run by git, a merge commit's against its first parent, and Copy Commit ID / Message. In the palette as `Git: Checkout Commit (Detached)`, `Git: Create Branch from Commit...`, `Git: Cherry Pick Commit` and `Git: Revert Commit`; one stopped on conflicts leaves them under Merge Changes
- **File history** - `Git: View File History`, as VS Code's Timeline: the commits that changed the active file (or the one selected in Source Control), newest first, with their authors, ages and short IDs, followed across renames (`git log --follow`); typing filters them, and one opens what the commit did to the file as a read-only diff, under the name the file had then

## [0.12.0] - 2026-12-07

### ✨ Added
- **Merge conflicts** - as VS Code's: each conflict's current change tinted teal and its incoming change blue, its `<<<<<<<` line ending with `Accept Current Change | Accept Incoming Change | Accept Both Changes | Compare Changes` (shorter where there is no room), a click resolving it as one undo step; Compare Changes opens a read-only diff of every current change against every incoming one. The palette has the `Merge Conflict:` commands, Accept All and Next/Previous Conflict included. Source Control lists the files in conflict under Merge Changes, opening them as themselves; staging one marks it resolved
- **Problems filter** - the Problems view filters as you type, as VS Code's: the problems holding each word in their message, source, code or file, `!word` those without it, the files' counts following; `Ctrl+F` goes into the filter box in the panel's header, `Esc` clears it. The errors, warnings and infos can be hidden and shown again by their counts beside the box, or `Alt+E`, `Alt+W` and `Alt+I`
- **Outline: Follow Cursor and Sort By** - as VS Code's Outline: `◎` in its header (`Outline: Follow Cursor`) stops it selecting the symbol at the cursor, or starts it again; `⇅` (`Outline: Sort By: Position`, `Name`, `Category`) sorts each level as the file has them, by name, or by kind then name. Both are kept with the session
- **Scrolling the tabs** - the wheel over a group's tabs scrolls them a tab a step, as VS Code's (sideways or with `Shift` too), no further than the last tab whole; the active tab stays as it is, and the bar goes back to it when another is activated
- **Preview tabs** - `workbench.editor.enablePreview`, as VS Code's, but off by default: turned on, a file opened from the explorer (a click, `Enter`, `Space`) or from a search result shows in a preview tab, its name in italics, and the next file opened so takes its place, its document closing. It is kept, as a tab of its own, once edited, double-clicked (its tab or its explorer row), opened from elsewhere, or by `View: Keep Editor` (`Ctrl+K Enter`)
- **Files exclude** - `files.exclude`, as VS Code's: glob patterns from the workspace's folder (`**/node_modules`, `*.{js,map}`) that the explorer, Quick Open and search leave out, a folder with all it holds. Over VS Code's defaults (`**/.git`, `**/.svn`, `**/.hg`, `**/CVS`, `**/.DS_Store`, `**/Thumbs.db`, which were fixed before), `false` bringing one back. In the Settings editor's Files group as patterns apart by commas; the explorer lists again as it changes
- **Cursor blinking** - `editor.cursorBlinking`, as VS Code's: `solid` keeps the cursor still, applied at once; `blink` (the default), `smooth`, `phase` and `expand` blink it as the terminal blinks
- **Render whitespace** - `editor.renderWhitespace`, as VS Code's: spaces show as a faint `·` and tabs as `→`: nowhere (`none`, the default), in the selection (`selection`), all but single spaces between words (`boundary`), at the ends of lines (`trailing`) or everywhere (`all`)
- **Line numbers** - `editor.lineNumbers`, as VS Code's (in the Settings editor's Text Editor group): `on`, `off` (the gutter keeps only the git markers and the chevrons) or `relative` (each line numbered by how far it is from the cursor's, which keeps its own number)
- **Sticky scroll** - as VS Code's: the first lines of the blocks the top of the editor is in (a `fn`, an `impl`, a class, up to 5) stay at the top as it scrolls, each with its number, on a raised background, the last underlined. The blocks are those that fold: the language server's ranges, else the brackets', else the indentation's. A block goes when its last line comes up, and none covers the cursor's row. A click on one puts the cursor on it and its line at the top. `editor.stickyScroll.enabled` (in the Settings editor's Text Editor group) turns it off; on by default
- **Outer frame** - a line around the whole screen, as fm84 draws it: the title bar is written on its top edge, between the corners, and the workbench sits a cell in from the sides and the bottom. The workbench's own lines that run out to the edge join it: the status bar's border with `├` and `┤`, the activity bar's, the sidebar's and a split's with `┬`, the panel's header with `┤`. Popups go over it. `vcrust.outerFrame` (in the Settings editor's Workbench group) turns it off; on by default

### 🐛 Fixed
- **Clipboard on Wayland** - copying and pasting talk to the compositor's clipboard (the data-control protocol: Hyprland, Sway, KDE...), not XWayland's, which other apps did not always see: what VCRust copied now pastes elsewhere, and the other way round

## [0.11.1] - 2026-12-06

### 🐛 Fixed
- **Tests on Windows** - the Source Control Graph's test of commits to pull gives git its folders without Windows' verbatim prefix (`\\?\C:\...`), at which git could not make the clone; the push test shares the same helper

## [0.11.0] - 2026-12-06

### ✨ Added
- **About** - `Help: About` (VS Code's `workbench.action.showAboutDialog`), or `About` at the end of the gear's menu, shows VS Code's About dialog: the version, the commit and the Rust VCRust was built from, the OS, the terminal (its name, true color or 256 colors, the kitty keyboard protocol), the theme and the config folder, the license and the repository. `Copy` puts it on the clipboard, a `Label: value` line each, for a bug report; it and `OK` close it, as do `Esc` and a click outside. `←` `→` and `Tab` go between the buttons
- **The commit in `--version`** - `vcrust --version` says the commit it was built from and its date, as rustc does: `vcrust 0.11.0 (a6881e7 2026-12-06)`; built from a package without git, the version alone

## [0.10.0] - 2026-12-06

### ✨ Added
- **Manage menu** - a gear at the bottom of the activity bar, as VS Code's, opens a menu beside it: `Command Palette...`, `Settings`, `Keyboard Shortcuts`, `Snippets`, `Themes`, `Settings (JSON)` and `Keyboard Shortcuts (JSON)`, each with its key. `↑` `↓` (past the separators, around the ends), `Home` `End` and `Enter` or `Space`, or the mouse: resting on an item selects it, a click runs it; `Esc` or a click elsewhere closes it. The gear leaves a terminal too short to hold it below the views' icons. Resting on an activity bar icon names it
- **Sideways scrolling** - a tilting wheel or a touchpad scrolls the editor sideways, as `Shift`+wheel does where the terminal sends no sideways wheel (as in VS Code): 6 columns a step, as far as the end of the widest line in view, the cursor left where it is. Diffs scroll too, read-only ones (staged, a commit's) for the first time
- **Word wrap** - `Alt+Z` (`View: Toggle Word Wrap`), or `"editor.wordWrap": "on"` (also in the Settings editor, a checkbox there that writes VS Code's `"on"` and `"off"`): a line longer than the editor is wide goes on in the rows below, broken after a space where there is one, the rows after the first from the line's own indentation (none past half the width). The gutter numbers a line once; `↑` `↓` and the pages go a row at a time, keeping to the column on screen; clicks, selections, matches, diagnostics, brackets and guides follow the rows. The toggle writes the setting, so it holds. Diffs and large files do not wrap
- **Toggles that stay** - `View: Toggle Minimap`, `View: Toggle Word Wrap` (`Alt+Z`) and `Git: Toggle Blame Editor Decoration` in the palette, as VS Code's: each writes its setting (`editor.minimap.enabled`, `editor.wordWrap`, `git.blame.editorDecoration.enabled`) to settings.json, so it holds the next time too. Settings are written as VS Code writes them: the value replaced where it is, a new one added at the end or in place of the template's commented-out line, the rest of the file, comments and all, left as it was. A settings.json in error is not written over: it says what to mend
- **Settings editor** - `Ctrl+,` (or the gear's `Settings`, or `Preferences: Open Settings`) opens VS Code's Settings editor in a tab: every setting by group (Text Editor, Workbench, Files, Source Control, Git), each with its title, its name in settings.json, what it does and its value. Typing searches, by words of the title, the name or the description, `@modified` for the changed ones. `Space` or `Enter` turns a setting on or off, or types a number or columns (`80, 100`), checked before it is set; `←` `→` go through a choice; `Delete` takes one back to its default. Each change goes to settings.json at once, the rest of the file left as it was, and one changed from its default is marked `• Modified`. A click changes a control; `Edit in settings.json` opens the file. One Settings tab in the window: opened again, it is the same one. The Manage menu has `Settings (JSON)` for the file; `Preferences: Open User Settings (JSON)` no longer has `Ctrl+,`
- **Source Control Graph** - VS Code's graph, under the changes in the Source Control view: the commits newest first, each with its lanes (merges and branches drawn), its branches and tags, its summary, author and age. Commits on the upstream not yet pulled are hollow. More are read as the list nears its end, and it is read again when a branch, a tag or `HEAD` moves. Rest on a commit for its ID, author, date and whole message. `Enter` or a click lists the files a commit changed (renames found), and a file opens as a read-only diff, `name (2776ab5)`, of what the commit did to it, against its first parent: the file need not still be there. `↓` from the last change or `Tab` goes into it; the heading folds it, its button reads it again. `Source Control: Focus on Graph View`, `Git: Copy Commit ID` and `Git: Copy Commit Message` in the palette; `scm.showHistoryGraph` turns it off
- **Color themes** - 18 themes: Synthwave (the Synthwave x Fluoromachine colors), still the default, and the 17 others of fm84 (Outrun, Vaporwave, High Contrast, Military, Picard, Pacman, Dracula, Monokai, Nord, Gruvbox Dark, Solarized Dark, Tokyo Night, Catppuccin Mocha, and the light Solarized Light, Gruvbox Light, Catppuccin Latte and GitHub Light). `Ctrl+K Ctrl+T` (`Preferences: Color Theme`, or the gear's `Themes`) lists them, the one in force chosen: each is shown as it is chosen, typing narrows them, `Enter` keeps one and `Esc` goes back. Kept as `workbench.colorTheme`, VS Code's name, also in the Settings editor (a new Workbench group). The text, syntax colors, diffs, git colors and every panel change at once; file icons are darkened on the light themes
- **Terminal background** - `vcrust.terminalBackground` (in the Settings editor's Workbench group): the terminal's own background, a picture, a tint or transparency, shows wherever the theme's would, and the editor does not glow over it; selections, diffs and raised panels keep their colors

### 🔧 Changed
- **Colors by role** - the theme's colors are a palette of roles (border, accent, emphasis...), so another theme can fill them
- **settings.json explained** - the file `Preferences: Open User Settings (JSON)` makes the first time lists the settings by group (Text Editor, Workbench, Files, Source Control, Git), each under its title and what it does. VCRust's settings are now described in one table, which the Settings editor will show too

### 🐛 Fixed
- **Renaming to another case** - renaming `a.txt` to `A.txt` where another `A.txt` exists (Linux keeps both) says it already exists rather than writing over it; undoing a rename no longer writes over a file that took the old name since
- **Edits at one place** - a language server's insertions at the same place (two imports, say) go in in their order rather than reversed, and before a range it replaces there rather than into it
- **Undoing a delete on Windows** - `Ctrl+Z` in the explorer brings a deleted file back from the Recycle Bin, which keeps its path without the `\\?\` the explorer's paths carry, rather than saying it is no longer there
- **Copying folders with links** - a link in a copied folder is copied as a link, not followed: one to a folder above no longer copies the folder into itself until the path is too long. A copy that fails leaves nothing of itself behind
- **Regex replacements as VS Code reads them** - `$1foo` is group 1 then `foo` rather than an empty group named `1foo`; `$0` and `$&` are the whole match, `$<name>` a named group, `$$` a `$`, and any other `$` stays itself
- **Clicking a choice** - a click on a choice in a prompt (`Sync` or `Cancel`, `Delete`, `Discard`, an encoding) takes it as `Enter` does, and one on a path's completion puts it in as `Tab` does; a click did nothing but close the prompt

## [0.9.1] - 2026-12-06

### 🐛 Fixed
- **Language servers on Windows** - diagnostics, hovers, rename and go to definition reach the open files: the paths in the server's replies are made canonical (`\\?\C:\...`), as the files were opened, rather than `C:/...`, which never matched them
- **Tests on Windows** - the test repositories check files out as written whatever `core.autocrlf` says, and the remote of the push test is a path git takes as one

## [0.9.0] - 2026-12-06

### ✨ Added
- **Push, pull, fetch and sync** - `Git: Push`, `Git: Pull`, `Git: Fetch`, `Git: Sync` (pull, then push) and `Git: Publish Branch` in the palette, run by the `git` binary in the background ("Pushing..." while they run). Clicking the sync item syncs, after saying what it will do (`Pull 2 commits and push 1, from and to 'origin/main'?`; `git.confirmSync: false` skips the question). A branch without an upstream shows `☁ Publish` instead, and a push from it publishes it: pushed to `origin` (or the only remote) and set to track it. Git never asks for a password or an SSH passphrase (it would ask under the editor): an SSH agent, a credential helper or a known host does the logging in, and otherwise git's own words say why it failed
- **Language servers** - a file whose language has a server on the `PATH` (`rust-analyzer` first; `gopls`, `clangd`, `pyright-langserver` and `typescript-language-server` too) starts it, as VS Code does: a process per server, speaking JSON-RPC over its stdio, read on a thread of its own and told of each change. Its diagnostics are underlined in their severity's color (red errors, yellow warnings, blue infos), marked in the minimap and the scrollbar and counted in the status bar (`⊗ 1 ⚠ 2`, a click shows the Problems view). The panel has a Problems view beside the terminal (`Ctrl+Shift+M`, `View: Toggle Problems`): each file's problems, errors first, `Enter` or a click opening one; `F8` / `Shift+F8` go from problem to problem in the file. Resting the mouse on text shows the problem there and the server's hover (`Ctrl+K Ctrl+I` at the cursor). `F12` or `Ctrl`+click goes to the definition, `Shift+F12` lists every reference, `F2` renames across files (those not open are saved, as VS Code's `files.refactoring.autoSave`), `Shift+Alt+F` formats, and with `editor.formatOnSave` `Ctrl+S` does too. Suggestions come as a word is typed (`editor.quickSuggestions`), after a `.` and the server's other trigger characters, or on `Ctrl+Space`: a popup with each one's kind and detail, filtered as typing goes on; `Enter` or `Tab` takes one, with its imports, a snippet's first placeholder selected. `(` and `,` show the call's signature over it, the current parameter underlined. A server's progress (indexing) shows in the status bar
- **Document symbols** - the server's symbols carry the breadcrumbs on past the file into the symbols the cursor is in, as VS Code's do (a click goes to one). The Outline view, a fourth icon in the activity bar (`View: Show Outline`), shows them as a tree with their kinds and details, following the cursor; `Enter` or a click goes to one. `Ctrl+Shift+O` (`Go to Symbol in Editor...`), or `@` in Quick Open, lists them to filter and pick
- **Snippets** - VS Code's snippet syntax, with tab stops: a suggestion with placeholders, or one of your snippets, goes in indented as its line (tabs as the file indents) and is filled in stop by stop, `Tab` / `Shift+Tab` going from one to the next with its placeholder selected, what is typed copied to its mirrors (one undo takes both), a stop's choices (`${1|a,b|}`) shown to pick from, and the last `Tab`, `Esc` or leaving the stop ending it. Variables as VS Code's: `$TM_FILENAME`, `$TM_SELECTED_TEXT`, `$RELATIVE_FILEPATH`, `$CLIPBOARD`, `$WORKSPACE_NAME`, `$CURRENT_YEAR` and the other dates (local time), `$RANDOM`, `$UUID`, `$LINE_COMMENT`... Your snippets live in `snippets/<language>.json` beside `settings.json`, or `*.code-snippets` with a `scope`, in VS Code's format: their prefixes come among the suggestions as you type, also in files without a language server; `Snippets: Insert Snippet` picks one, `Snippets: Configure Snippets` opens the language's file, made with an example the first time
- **Folding** - regions fold from their first line, as VS Code's: by the language server's folding ranges where it gives them, otherwise by the brackets the grammar finds in code (the closing line stays shown), otherwise by indentation. Chevrons in the gutter, beside the git markers, show each region and fold or unfold it on a click; a folded line ends with `⋯`. `Ctrl+Shift+[` / `Ctrl+Shift+]` fold and unfold at the cursor, `Ctrl+K Ctrl+L` toggles, `Ctrl+K Ctrl+0` folds all and `Ctrl+K Ctrl+J` unfolds all (`Fold`, `Unfold`, `Toggle Fold`, `Fold All`, `Unfold All` in the palette). Moves, the wheel and clicks step over folds; going into one opens it, edits above one move it along

### 🐛 Fixed
- **Rust 1.96** is the minimum version, as ripgrep's crates for search in files (`grep-matcher`, `grep-regex`, `grep-searcher`) need it; since 0.5.0 VCRust said 1.95, and an older Rust failed to build it with their error rather than VCRust's

## [0.8.0] - 2026-12-06

### ✨ Added
- **Stage, unstage, discard, commit** - Source Control has VS Code's message box (`Message (Enter to commit on 'main')`) and Commit button over its lists. A section's buttons discard, stage or unstage all of it, the selected file's that file; in the list `+` and `-` stage and unstage, `Delete` discards once confirmed (a tracked file back to the index, an untracked one to the trash), and typing goes to the message. `Enter` there (or `Ctrl+Enter` in the list, or `Git: Commit`) commits what is staged; with nothing staged it offers to stage every change and commit them, as VS Code's smart commit. From the gutter the peek's new buttons stage or revert its change alone, and `Ctrl+K Ctrl+Alt+S` / `Ctrl+K Ctrl+R` (`Git: Stage Selected Ranges` / `Git: Revert Selected Ranges`) do it for the changes the selection touches: staging puts just them in the index, saved or not, reverting puts the indexed lines back as one step of undo. The palette has `Git: Stage Changes`, `Git: Unstage Changes`, `Git: Discard Changes` and their `All` forms. Writing runs the `git` binary, as VS Code does, one operation at a time on a thread of its own: hooks, signing and your config apply, and git's own words say why when it refuses
- **Branches** - a click on the branch in the status bar opens VS Code's branch picker: `+ Create new branch...` first, then the local branches and the remote ones, each with its commit and summary, the current one marked. Typing filters them, and a name no branch has becomes `+ Create new branch 'name'`. Picking a branch checks it out; a remote one gets a local branch that tracks it. `Git: Checkout to...` and `Git: Create Branch...` in the palette do the same
- **Incoming / outgoing** - beside the branch, VS Code's sync item counts the commits to pull from the upstream and to push to it (`⟳ 2↓ 1↑`; the icon alone when they agree, nothing without an upstream). A click says it in words. VCRust now watches `.git/refs` too, so a fetch or a push from another terminal updates it
- **Inline blame** - once the cursor rests on a line, its end shows, faded, who last changed it and when and the commit's summary (`Colt Willcox, 3 days ago • Fix the diff click`), as GitLens does; a line changed since is `You, Uncommitted changes`. Looked up on a thread of its own and kept until git changes. The `git.blame.editorDecoration.enabled` setting (on by default) turns it off

## [0.7.3] - 2026-12-06

### 🐛 Fixed
- A click in a diff places the cursor, and a drag there selects: on the working tree's side, on a line of the old side the line facing it; a staged diff, read-only, leaves them alone
- A panic in a thread of its own (git status, the search, a terminal's shell) no longer throws the terminal out of the editor while it goes on: the editor keeps running and the message is printed once it ends. One in the editor itself puts the terminal back whole (mouse, keyboard protocol, bracketed paste, cursor) before the message, and one reading the keys ends the editor rather than leaving it deaf to them

## [0.7.2] - 2026-12-05

### 🔧 Changed
- Released again, the same as 0.7.1: no changes to VCRust

## [0.7.1] - 2026-12-05

### 🔧 Changed
- **crates.io** - a release tag publishes the crate too, once every platform has built and passed its tests, through crates.io's Trusted Publishing (no token stored); pre-release tags (`alpha`, `beta`, `rc`) stay on GitHub, and a tag that is not the version in `Cargo.toml` stops before anything goes out
- The crate leaves out the README's screenshot, which loads from GitHub: 202 KiB instead of 462 KiB

### 🐛 Fixed
- The README's logo lines up: each line of a centered `<pre>` is centered on its own, so the shorter lines are padded to the same width

## [0.7.0] - 2026-12-05

### ✨ Added
- **Diff editor** - a changed file opened from Source Control shows as a diff, as VS Code's: `main.rs (Working Tree)` (the index against the file) or, for a staged one, `main.rs (Index)` (`HEAD` against the index). Side by side, each changed line faces what it became, filler hatched where one side has no line, removed lines tinted red and added ones green, both sides highlighted; or inline, the removed lines over the added ones, both line numbers and `-` / `+` in the gutter (the button right of the tabs, `Toggle Inline View`, or a window under 70 columns). The working tree's side is the file itself, edited in place with its cursor and selection; a staged diff is read-only and scrolls. `Git: Open Changes` diffs the active file, `Git: Open File` (or its button) opens the file at the line shown. `Alt+F5` / `Shift+Alt+F5` (`Go to Next Change` / `Go to Previous Change`) go between the changes of a diff or of a plain editor, wrapping. Clicking a gutter marker peeks at its change, as VS Code's dirty diff peek: a box under it with the old lines and the new, `2 of 5 changes`, and buttons to the previous and next one; `Esc` or a click on the marker again closes it

## [0.6.0] - 2026-12-05

### ✨ Added
- **Explorer file operations** - the explorer's header has VS Code's New File, New Folder and Collapse Folders buttons (also `Explorer: New File...`, `Explorer: New Folder...` and `Explorer: Collapse Folders in Explorer` in the palette): a path is asked for in the selected folder, missing folders made on the way, and a new file opens. In the explorer `F2` renames (or moves, with a path), `Delete` moves to the trash once confirmed (the Recycle Bin on Windows, through the trash crate), `Ctrl+C` / `Ctrl+X` and `Ctrl+V` copy or move into the selected folder, a taken name pasted as `name copy.ext`, `name copy 2.ext`; dragging an entry onto a folder moves it there, the folder highlighted. `Ctrl+Z` in the explorer undoes them, the last 50: a new file or a copy goes to the trash, a rename goes back, a deleted file comes back from the trash (on macOS Finder's Put Back does that). Open tabs follow their files when renamed or moved
- **Split editors** - `Ctrl+\` (*kitty*; or the split button at the right of the tabs, or `View: Split Editor`) opens the file in a new group beside the focused one, `Ctrl+K Ctrl+\` below it (`View: Split Editor Down`); up to 4 groups, all lying the way of the last split. Each group has its own tabs, cursor and scroll; a file open in two groups is one document, so an edit in one shows in the other at once, and closing one of its tabs keeps its unsaved changes. `Ctrl+1`, `Ctrl+2` and `Ctrl+3` (the last two: *kitty*) focus a group, one past the last splits, as VS Code's; a click in a group focuses it, the wheel scrolls the group under the mouse. A group closes with its last tab
- **Session restore** - a folder opens as it was left: its tabs in their groups, each with its cursor and scroll, the focused group, the sidebar (shown or not, its width and view), the explorer's open folders and Quick Open's recent files. Kept per folder in the platform's state directory: `$XDG_STATE_HOME/vcrust` (else `~/.local/state/vcrust`) on Linux, `~/Library/Application Support/vcrust` on macOS, `%LOCALAPPDATA%\vcrust` on Windows. Files named on the command line open instead; untitled tabs and files gone since are left out
- **Settings file** - `settings.json` in the platform's config directory (`$XDG_CONFIG_HOME/vcrust`, else `~/.config/vcrust`, on Linux; `~/Library/Application Support/vcrust` on macOS; `%APPDATA%\vcrust` on Windows), with VS Code's names and its JSON with comments and trailing commas: `editor.tabSize`, `editor.insertSpaces`, `editor.detectIndentation`, `editor.minimap.enabled`, `editor.rulers` (drawn as faint lines, VS Code's `#5a5a5a`), `files.trimTrailingWhitespace` and `files.insertFinalNewline` (on save, one step of undo) and `files.autoSave` (`VCRUST_AUTOSAVE` still wins). `Ctrl+,` (*kitty*) or `Preferences: Open User Settings (JSON)` opens it, made the first time with every setting commented out. Saved, here or by another program, it applies at once; a mistake is named with its line, the settings left as they were. With spaces, `Tab` inserts them to the next tab stop, and the status bar reads `Spaces: 4` as VS Code's
- **Keybindings file** - `keybindings.json` beside settings.json, in VS Code's own format, so a VS Code file carries over: `{ "key": "ctrl+shift+d", "command": "editor.action.copyLinesDownAction" }`, chords as `ctrl+k ctrl+c`, and `-command` to free a key. Every command has its VS Code id; others are passed over. A `when` naming the editor (`editorTextFocus`) or the explorer (`filesExplorerFocus`) holds the key there; later entries win. The keyboard shortcuts list (`Ctrl+K Ctrl+S`) and the palette show the keys as bound. `Preferences: Open Keyboard Shortcuts (JSON)` opens it, made the first time; saved, it applies at once
- **Hovers** - resting the mouse half a second (`workbench.hover.delay`) on a tab or a breadcrumb shows its full path; on a git change marker in the gutter, what changed and the commit the line was in before, with its author, how long ago and its message, blamed with gix on a thread of its own. Moving away, clicking or a key closes it
- **Encodings** - files open in UTF-8 (with or without a byte order mark), UTF-16 LE and BE, ISO 8859-1 and Windows 1252, told from a byte order mark or the bytes themselves; the status bar's encoding (or **Change File Encoding**) reopens the file in another one, as one undo step, or saves it in another one, refusing chars the encoding has no byte for
- **Large files** - files over 5 MB open read-only, without syntax highlighting, git change markers, word highlight or minimap, and say so in the status bar; moving, selecting, copying and find still work
- **Integrated terminal** - Ctrl+\` (Ctrl+Space in legacy terminals) shows or hides a panel below the editors with your shell (`$SHELL`, or `%COMSPEC%` on Windows) in the workspace folder, through a pseudo terminal (portable-pty, ConPTY on Windows) parsed by vt100: colors, full-screen programs, bracketed paste, 5000 lines to scroll back with the wheel. Ctrl+Shift+\` or the + button starts another one in a tab of its own; the trash button kills it, and a shell that exits closes its tab. Keys go to the shell, but for Ctrl+\`, Ctrl+Q, Ctrl+P, Ctrl+Shift+P, F1, Ctrl+B and Ctrl+1..3

## [0.5.0] - 2026-12-05

### ✨ Added
- **Find in file** - `Ctrl+F` opens a find widget at the top right of the editor, on rows of its own so no match hides under it, as VS Code's `editor.find.addExtraSpaceOnTop` keeps them clear. The selection within a line, or the word at the cursor, becomes the query. Typing selects the first match from where the search started; `Enter` / `F3` go to the next, `Shift+Enter` / `Shift+F3` to the previous (*kitty*), wrapping around, the view centering on a match out of sight. The count reads `3 of 17`, `? of 17` when no match is selected, or `No results`. `Alt+C`, `Alt+W` and `Alt+R` toggle match case, whole word and regular expressions (the regex crate, pure Rust); the toggles, arrows and close button can be clicked. Matches are tinted `#eeeeee44` and the current one `#6688cc`, the theme's own find colors, and marked in the minimap. `Esc` closes it, leaving the match selected
- **Quick Open** - `Ctrl+P` lists every file of the workspace, as VS Code's quick input: `.gitignore` respected, hidden files kept, `files.exclude` left out. Typing matches the letters in order anywhere in the path, the file name first, word starts and runs scoring higher, the matched letters in cyan; recently opened files come first, and before anything is typed they are the list, the one before the current first, so `Ctrl+P Enter` goes back. Each file shows its icon and folder. `main.rs:42` (or `:42:7`) opens it at that line. `↑` `↓` or `Ctrl+P` again choose, `Enter` opens, `Esc` or a click elsewhere closes; listed on the welcome screen
- **Go to line** - `Ctrl+G` opens Quick Open with `:`, as VS Code does: it says where the cursor is and how many lines there are, then `42`, `42:7` or `42,7` shows that line and column as you type, the view centered on it. `-1` is the last line, `-2` the one before. `Enter` stays there, `Esc` brings the cursor and the view back. `:` typed in Quick Open does the same
- **Command palette** - `Ctrl+Shift+P` or `F1` (or `>` typed in Quick Open, as legacy terminals send `Ctrl+Shift+P` as `Ctrl+P`) lists every action, titled as VS Code titles it, its key at the right. Words typed narrow it, in any order, matched letters in cyan; the commands run from it last come first, the rest alphabetically. `Enter` runs one. A few have no key at all, as `Change End of Line Sequence`
- **Keyboard shortcuts** - `Ctrl+K Ctrl+S` (as VS Code's) lists every command with its key, filtered by words of the title or the key, so `ctrl+shift` shows what needs the kitty protocol; `Enter` runs one
- **Search in files** - the activity bar's Search view, `Ctrl+Shift+F` (*kitty*; or click its icon, or `Search: Find in Files` in the palette), with ripgrep's own engine (grep-searcher and grep-regex, pure Rust) over the workspace: `.gitignore` respected, hidden files kept, `files.exclude` and binary files left out, the files as saved. A selection within a line becomes the query. It searches as you type, on a thread of its own that typing again cancels, up to VS Code's 20000 results; the results group by file, with its icon, folder and number of matches, and under it each match's line, the match tinted. `Alt+C`, `Alt+W` and `Alt+R` toggle case, whole word and regex, as in the find widget. `↓` goes to the results, `Enter` opens a match with it selected (`Space` stays in the view), `←` `→` fold a file, typing goes back to the query; a click opens a match or folds a file
- **Matching brackets** - the bracket next to the cursor and its partner are tinted (VS Code's `editorBracketMatch.border`, `#888888`), and the innermost pair around the cursor draws its guide down the blank cells between its lines in the pair's own color (`editor.guides.bracketPairs: active`). Brackets in strings and comments are left out, as the highlighter tells. `Ctrl+Shift+\` (`Ctrl+\` in legacy terminals, which send it as `Ctrl+4`; `Go to Bracket` in the palette) jumps to the partner, or away from brackets to the closing one of the pair around the cursor
- **Indent guides** - a faint `│` at each level of indentation in the text, as the explorer has: VS Code's `#404040`, the cursor's block in the theme's `#505050` (`editorIndentGuide.activeBackground1`). They run through blank lines as VS Code carries them, a blank line belonging to the block it is in, and never over text
- **Word highlight** - every occurrence of the word the cursor is in (or at an edge of) is tinted, as a whole word, in VS Code's `editor.wordHighlightBackground` (`#575757b8`), and marked in the minimap in `minimap.selectionOccurrenceHighlight` (`#676767`); not with a selection, and the find matches take the minimap while the find widget is open
- **Back and forward** - `Alt+←` and `Alt+→` (or `Go Back` / `Go Forward` in the palette) go through where the cursor has been, across tabs, as VS Code's navigation history: a move of more than 10 lines or to another file leaves its place behind, smaller moves update the current one; a closed file opens again. A Quick Open line preview only counts once it is accepted
- **Replace** - `Ctrl+H` (`Ctrl+Alt+F` in legacy terminals, where `Ctrl+H` is `Ctrl+Backspace`) adds the replace row; the chevron shows or hides it too. `Tab` goes between the inputs; `Enter` in the replace input replaces the selected match and goes to the next, `Ctrl+Alt+Enter` replaces all, as one undo step. In regex mode `$1` and `${name}` bring in the groups

## [0.4.1] - 2026-12-05

### ✨ Added
- **Screenshot** - the README shows VCRust at work, the explorer, tabs, highlighting, a selection and the status bar

### 🐛 Fixed
- The tests pass on Windows: the editor tests no longer take the platform's line ending, CRLF there, for text without a line break

## [0.4.0] - 2026-12-04

### ✨ Added
- **Selection** - `Shift` with the arrows, `Home`/`End`, `PageUp`/`PageDown` and `Ctrl+Home`/`Ctrl+End` selects as the cursor moves; a mouse drag or `Shift`+click selects too, a double-click a word (or a run of spaces or punctuation), a triple-click the line with its break, `Ctrl+A` everything. Plain `←`/`→` collapse it to its start or end, `Esc` drops it. Drawn in the neon CSS's `#ff008d` at 33%, a line break inside it as one tinted cell; the status bar counts what is selected, `Ln 3, Col 5 (12 selected)`
- **Editing a selection** - typing, `Enter`, `Backspace` and `Delete` replace it, as a new undo step that the typing after it joins
- **Indent and outdent** - `Tab` with a selection over several lines indents each of them (empty ones left alone), `Shift+Tab` takes one level off the selected lines or the cursor's line: a tab, or up to 4 spaces. One undo step, the selection kept
- **Word movement** - `Ctrl+←` / `Ctrl+→` go to the start of the word before and the end of the word after, past spaces, a run of punctuation counting as a word, across the line break at a line's edge, as VS Code goes; with `Shift` they select. `Ctrl+Backspace` / `Ctrl+Delete` delete as far, or the selection, joining a run of `Backspace` or `Delete` for undo. Legacy terminals send `Ctrl+Backspace` as `Ctrl+H`, which does the same, and so does `Alt+Backspace`
- **Clipboard** - `Ctrl+C`, `Ctrl+X` and `Ctrl+V`. Without a selection, the whole line with its break, which pastes above the cursor's line, as in VS Code; cutting the last line takes the break before it. Pasted line breaks become the file's own, and a paste is one undo step. The system clipboard through arboard, where a display can be reached (X11 or XWayland, macOS, Windows); elsewhere, as over SSH, the terminal's through OSC 52, and `Ctrl+V` pastes VCRust's own copy
- **Bracketed paste** - the terminal's own paste arrives whole instead of as typed keys: one undo step, line breaks converted
- **Line editing** - `Alt+↑` / `Alt+↓` move the selected lines, or the cursor's, past the line above or below, the selection along with them; `Shift+Alt+↑` / `Shift+Alt+↓` copy them above or below. `Ctrl+Shift+K` deletes them (`Ctrl+K K` in legacy terminals, which cannot send it), the cursor keeping its column. `Ctrl+Enter` / `Ctrl+Shift+Enter` open a line below or above with the line's indentation, wherever the cursor is in it (kitty protocol). Each is one undo step
- **Toggle comment** - `Ctrl+/` (`Ctrl+7` in legacy terminals, the same byte) comments out the selected lines, or the cursor's, or uncomments them when all already are. Line markers by language (`//`, `#`, `--`, `;`, `REM`) go at the lines' least indentation, block markers (`<!-- -->` in HTML, XML and Markdown, `/* */` in CSS) around each line; blank lines are left alone. Scripts known only by their shebang get their marker too
- **Auto-close pairs** - `(`, `[`, `{`, `"` and `` ` `` close themselves where no text follows (only spaces, the end of the line, or `;:.,=}])>` and quotes), quotes not right after a word. `'` pairs too, but not in Rust (lifetimes), Markdown or plain text (apostrophes). Typing the closing one where it already stands steps over it, so typing the whole of `f("a")` gives just that; `Backspace` between an empty pair removes both. With a selection, an opening bracket or quote wraps it and keeps it selected, as one undo step
- **Auto-indent** - `Enter` keeps the line's indentation, one level more after `{`, `(` or `[`; pressed between a pair, it puts the closing bracket on a line of its own with the cursor indented between. Spaces after the cursor are dropped, and `Enter` over a selection is one undo step. `}`, `)` or `]` typed with only indentation before it takes the indentation of the line its opening bracket is on. A level is a tab, or four spaces in a file indented mostly with spaces; `Ctrl+Enter` below an opening bracket indents one level too
- **New files** - `Ctrl+N` opens an untitled tab, `Untitled-1` and on, the lowest number free, as VS Code numbers them; `Ctrl+N` is listed on the welcome screen. A path on the command line that does not exist yet opens empty, and saving creates it with any missing folders
- **Save As** - `Ctrl+Shift+S` (or `Ctrl+Alt+S`, in terminals without the kitty protocol), and `Ctrl+S` on an untitled tab, open a box at the top of the editor, as VS Code's quick input, holding the file's path relative to the folder. `Tab` completes the name from its folder: a single fit goes in whole (a folder with its separator), several go in as far as they agree and are listed, and `Tab` again goes through them; hidden files only after a leading `.`. `Enter` saves, but over another file only when pressed a second time, and never over a file open in another tab; `Esc` or a click elsewhere cancels. The tab then takes the new name, and its language, highlighting and comment marker follow it
- **Save all** - `Ctrl+K S`, every file with unsaved changes; untitled ones are counted, waiting for `Ctrl+S` to name them. `Ctrl+K` starts a chord as in VS Code, the status bar waiting for the second key and saying when a combination is not a command
- **Auto-save** - off by default, as in VS Code. `VCRUST_AUTOSAVE=onFocusChange` saves the file being edited when the editor loses focus, to another tab, the sidebar or another window; `onWindowChange` saves every file when the terminal window loses focus. Untitled files, files deleted from disk and files changed on disk under unsaved changes are left alone
- **Files changed on disk** - the folders of the open files are watched, wherever they are. An open file another program writes reloads by itself, also when written by renaming a new file over it, as many programs save; only what differs is replaced, so the cursor, the view and the highlighting stay, and it is one undo step, `Ctrl+Z` bringing the text before back. A file with unsaved changes asks instead, once however many writes it takes: reload it, or keep yours, which `Ctrl+S` then writes over it. VCRust's own saves are told apart by a fingerprint of the file, so they never ask. A file deleted from disk keeps its text, its tab struck through and the title saying `(deleted)`, and counts as unsaved, so closing or quitting asks first; saving brings it back

### 🔧 Changed
- `Ctrl+S` on an untitled file asks for a name instead of saying Save As is missing
- The status bar names the language of an untitled file too, `Plain Text`
- Closing or quitting asks first for a file deleted from disk, as for unsaved changes

---

## [0.3.0] - 2026-12-04

### ✨ Added
- **Undo / redo** - `Ctrl+Z`, and `Ctrl+Y` or `Ctrl+Shift+Z`. A run of typing is one step, as is a run of `Backspace` or of `Delete`; `Enter`, moving the cursor or a pause of a second starts the next. The cursor goes back with each step, and undoing back to the saved text clears the `●` and the REC badge. Converting the line endings is a step too, and undoing it brings back even mixed endings exactly

---

## [0.2.0] - 2026-12-04

### ✨ Added
- **Workbench in the image of VS Code** - title bar, activity bar, resizable sidebar, editor and status bar, laid out as VSCodium lays them out; one workspace folder, `vcrust [FOLDER] [FILE...]` as `codium` takes them
- **Explorer** - the workspace as a tree, folders first and files sorted by type with natural numbering, indent guides always, Nerd Font icons per file type, gitignored entries greyed. Folders load when opened, and only open ones are watched: files made, changed or deleted by other programs show up at once, a `.gitignore` change reloads it all. The open file is revealed as tabs change
- **Tabs** - one per file, opened at the end, `●` while unsaved, `×` to close, middle-click too; files with the same name show their folder. `Ctrl+PgUp`/`Ctrl+PgDn`, `Ctrl+Tab`, `Alt+1`...`Alt+9`
- **Breadcrumbs** - the file's path under the tabs; clicking one finds it in the explorer
- **Status bar** - the ▶ PLAY / ● REC badge, the branch, `Ln`/`Col`, `Tab Size`, the encoding, the line ending and the language. Clicking `LF` or `CRLF` converts the file
- **Git** - through gix, read-only: a Source Control view with Staged Changes and Changes, a badge with the number of changed files, explorer names in VS Code's git colors with their status letter, the folders above them marked, and change markers in the gutter against the index. Refreshed on save, on file changes, when the terminal gets focus back, and when another tool commits or stages
- **Syntax highlighting** - 221 languages from Sublime Text grammars (syntect with bat's extra syntaxes), in the colors the theme's neon CSS gives VS Code: orange comments, cyan keywords, yellow italic functions, pink numbers and types, purple strings. Only as far as the view needs, from the line an edit changed, in slices that never block typing
- **Bracket pair colors** - `()`, `[]` and `{}` in gold, orchid and blue by depth, outside strings and comments; a stray closing bracket in red
- **Minimap** - half-block cells in the code's colors, 120 columns wide, the slider always shown; scrolls with long files, click to jump, drag the slider. Hidden in narrow windows
- **Mouse** - clicks, drags and the wheel in every part
- **Kitty keyboard protocol** - where the terminal supports it, so `Ctrl+0`, `Ctrl+1` and `Ctrl+Shift+G` arrive
- **`Ctrl+Home` / `Ctrl+End`** - start and end of the file
- **`--help` and `--version`**
- **256-color fallback** - for terminals without true color, such as macOS Terminal.app
- **Release workflow** - pushing a `v*` tag builds Linux (x86_64, ARM64), macOS (Intel, Apple Silicon) and Windows (x86_64) binaries and publishes them as a GitHub release
- **Manual page and key reference** - `doc/vcrust.1` and `doc/KEYS.md`; release archives carry the manual page and the README

### 🛠️ Changed
- **Real tabs** - `Tab` inserts a tab character, shown 4 wide, as VSCodium is set up here
- **Line endings and BOM kept** - a file saves with the line ending and byte order mark it was read with
- **Display widths** - wide characters take two cells, control characters show as `�`
- **Redraw only on change** - the screen is drawn when something changed, never on a timer
- **Rust 1.95** is the minimum version

---

## [0.1.0] - 2026-12-04

### ✨ Added
- **Terminal editor** - open a file, move with the arrows, `Home`/`End` and `PageUp`/`PageDown`, type, save with `Ctrl+S`, quit with `Ctrl+Q`
- **Synthwave x Fluoromachine theme** - black background glowing to plum, violet borders, the cyan to pink VCRUST logo, a gradient underline on the current line, a blinking pink bar cursor

---

<p align="center">
  <code>▀▄▀▄ BE KIND, REWIND ▄▀▄▀</code>
</p>
