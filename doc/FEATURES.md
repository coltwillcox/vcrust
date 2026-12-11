# ⚡ VCRust - Features

Everything VCRust does, by part. The keys for each are in
[KEYS.md](KEYS.md); building and installing in [INSTALL.md](INSTALL.md).

## 🗂️ Workbench

- **Welcome tape** - with no tab open, a VHS cassette whose reels turn and whose tape plays, then rewinds; with `vcrust.ejectAnimation` on, closing the last tab ejects it, sliding it in from above first; `workbench.reduceMotion` keeps it still. Under it (or beside it), a shelf of tapes, one per recent folder: rest on one for where it is, when it was left, its tabs and branch; a click opens it, a right click offers Open, Copy Path and Remove from Recently Opened (`vcrust.recentFolders` says how many, 0 none)
- **Activity bar** - Explorer, Search, Source Control and Outline, each with a slot of its own, neighbors sharing the row between them: the open one boxed in the badge gradient (bracketed when compact), its edge joined to the gear's box where they meet, the one under the mouse boxed in the border color (bracketed when compact), a badge with the number of changed files at Source Control's corner (set into its box's edge while it is open); the gear at the bottom, in a slot as high as a view's (boxed while open), opens the Manage menu. `vcrust.activityBarSize`: `default` (six columns, three-row slots two rows apart), `compact` (four and two, for small terminals) or `wide` (ten, four-row slots three apart, a word under each icon and the gear)
- **Explorer** - folders first, sorted by type, indent guides always shown, gitignored entries greyed, `files.exclude`'s left out (of Quick Open and search too), the open file revealed as you switch
- **File operations** - new file and folder, rename (F2), delete to the trash, copy, cut and paste, drag and drop; Ctrl+Z undoes them
- **Live** - files created, changed or deleted by other programs show up at once
- **Tabs** - one per file, opened at the end, `●` while unsaved, `×` to close; the active one marked `▶` (`●` while unsaved) between yellow and pink separators, the others' names dimmed (`vcrust.dimInactiveTabs`); files with the same name show their folder. With `workbench.editor.enablePreview` on (it is off by default), a file opened from the explorer or search is a preview, in italics, which the next takes until you edit it, double-click it or `Ctrl+K Enter`
- **Session restore** - a folder reopens as you left it: tabs, cursors, scroll, sidebar, open folders, the palette's recent commands, the graph folded or not and its height, the panel open or not and its height (terminals come back as fresh shells in the folders they were in), and the Problems, diff, Find and Search toggles
- **Open Recent** - `Ctrl+R` lists the other folders worked in, the last left first, and opens one in place of the current, as it was left
- **Split editors** - Ctrl+\ beside, Ctrl+K Ctrl+\ below; each group its own tabs, the same file kept in step. Ctrl+K Shift+M zooms the focused group over the whole window, the sidebar, panel and other groups hidden till pressed again
- **Drag tabs** - drag a tab along its bar to reorder it, onto another group's tabs or editor to move it there, or onto an editor's edge to split it off beside (or above or below) it; a bar marks where it goes and the group or half it takes is tinted, as the explorer's drop folder
- **Markdown preview** - `Ctrl+Alt+V` (or `Ctrl+K V`, or the button right of the tabs, beside the file): headings, emphasis, links, lists and task lists, quotes, tables, rules and code blocks highlighted by their language, in the theme's colors, wrapped to the tab and following every edit; HTML shows its text and an image its alt text
- **Breadcrumbs** - the path to the file; click a folder to find it in the explorer
- **Hovers** - full paths over tabs and breadcrumbs; the commit and author over a gutter marker
- **Integrated terminal** - Ctrl+\` opens your shell in a panel below the editors; several, each in a tab. The header's chevron maximizes the panel over the editors and restores it; drag its top edge to resize it
- **Outer frame** - a line around the whole screen, as fm84's: the title written on its top edge, the lines inside joined to it; `vcrust.outerFrame` turns it off
- **Rounded corners** - `vcrust.roundedCorners` rounds every box's corners, `╭╮╰╯` for `┌┐└┘`: popups, menus, the find widget, hovers, peeks, the outer frame and the open view's box in the activity bar; where lines join they stay square
- **Status bar** - the ▶ PLAY / ● REC badge (flashing ◀◀ REW for undo and Ctrl+Home, ▶▶ FF for redo and Ctrl+End; `vcrust.tapeFlash` turns that off), branch (click to switch or create one) with the commits to pull and push, Ln/Col (click to go to a line), Tab Size (click to indent with spaces or tabs, change the size, convert the indentation), encoding, line endings (click to convert) and language (click to change it, `Ctrl+K M`), a spinner while a push, pull or fetch runs or a language server is busy (`vcrust.spinners`), three key hints when it has nothing else to say, a different draw each run, a click running one (`vcrust.keyHints`), and a bell listing the last messages after the bar has moved on, with a count of the git results, hook output and server failures not yet seen. Those also pop up as toasts at the bottom right, sliding in and fading after five seconds, a click dismissing one (`vcrust.toasts`)
- **Mouse everywhere** - click, a sidebar row under the mouse highlighted as Quick Open's selection, drag the sidebar's edge, scroll (sideways too, or with Shift), the wheel over the tabs to scroll them (or the `‹` `›` at the ends of a full tab bar), middle-click a tab to close it; rest on a button for what it does and its key (`vcrust.workbenchHovers` turns those hovers off, `editor.hover.enabled` the text's; `workbench.hover.delay` and `editor.hover.delay` say how long the mouse rests first)

## 🌿 Git

- **Source Control view** - Staged Changes and Changes, each file with its folder and status letter; stage, unstage and discard a file or all of them, and commit with the message box (nothing staged: stage everything and commit it); the title's buttons commit, refresh, and open a menu of pull, push, fetch, sync, branches and stashes
- **Source Control Graph** - the history under the changes, as VS Code's graph: each commit with its lanes, its branches and tags, its summary, author and age, incoming ones (on the upstream, not pulled) hollow; rest on one for its whole message. Expand a commit for the files it changed, and open one to see what the commit did to it; drag the line above its heading to resize it against the changes; `scm.showHistoryGraph` turns it off
- **Colored explorer** - modified, added, untracked, deleted and conflicted names in VS Code's git colors, folders marked when something inside changed
- **Gutter markers** - added, modified and removed lines against the index, as VS Code's quick diff shows them; hover one for the commit before, click it to peek at the old lines and stage or revert that change alone
- **Merge conflicts** - files in conflict under Merge Changes in Source Control, staging one marks it resolved; in the editor each conflict's sides tinted, and VS Code's `Accept Current Change | Accept Incoming Change | Accept Both Changes | Compare Changes` over it, marked in the minimap and the scrollbar and counted in the status bar; `Alt+F8` goes from one to the next, `Ctrl+K C` / `I` / `B` accept a side or both
- **Stash** - `Git: Stash` (`Ctrl+K Ctrl+Z`, or the Changes header's button; with a message, untracked files too), `Git: Pop Stash...`, `Git: Apply Stash...` and `Git: Drop Stash...`; Source Control lists the stashes, each unfolding into its files, which open as diffs
- **Commit actions** - a graph commit's menu (right click, the selected commit's `⋯`, or `Shift+F10`): checkout detached, create a branch there, cherry-pick, revert, each asked first
- **File history** - `Git: View File History` (`Ctrl+K Ctrl+H`, or the `⟲` button right of the tabs) lists the commits that changed the active file, renames followed, each opening what it did to the file; a click on the line's blame opens its commit's change
- **Diff editor** - changed files open from Source Control against the index (or staged ones against HEAD), side by side or inline; Alt+F5 / Shift+Alt+F5 jump between changes
- **Inline blame** - the current line ends with who last changed it and when, faded, and the commit's summary, as GitLens shows it (`You, Uncommitted changes` on a changed line); `git.blame.editorDecoration.enabled` turns it off
- **Incoming / outgoing** - beside the branch, VS Code's sync item: `⟳ 2↓ 1↑`, the commits to pull from the upstream and to push to it, kept current as fetches and pushes land; a click syncs
- **Push, pull, fetch, sync** - from the palette or the status bar, and `☁ Publish` for a branch with no upstream yet; your SSH agent and credential helper do the logging in
- **Branches** - click the branch in the status bar to pick one to check out (a remote one gets a local branch tracking it) or type a new one's name; `Git: Checkout to...` and `Git: Create Branch...` in the palette
- **Always current** - refreshed on save, on file changes, on focus, and when another tool commits or stages
- **The git you know** - staging and commits run the `git` binary, as VS Code does: hooks, signing and your config apply as on the command line

## 🧠 Language servers

- **rust-analyzer first** - and `gopls`, `clangd`, Pyright and the TypeScript server, each started when its language's first file opens, if it is on the `PATH`; `vcrust.languageServers` turns one off, changes its command, arguments or `initializationOptions`, or adds a server for another language (`{"zls": {"command": "zls", "languages": {".zig": "zig"}}}`)
- **Diagnostics** - squiggles in each severity's color, marks in the minimap and the scrollbar, counts in the status bar, and the Problems view (`Ctrl+Shift+M`), filtered as you type and by severity; `F8` goes from one to the next
- **Completion** - suggestions as you type, filtered as you go; `Enter` takes one, its placeholders selected; the call's signature over it, its parameter underlined
- **Navigation** - hover for the type and docs, `F12` (or `Ctrl`+click) to the definition, `Alt+F12` to peek at it and `Shift+F12` at every reference, in a box under the line with the target's highlighted code, a list beside it to pick from
- **Symbols** - the breadcrumbs go on into the symbol at the cursor, the Outline view in the sidebar shows the file's tree, following the cursor, by position, name or category, `Ctrl+Shift+O` (or `@` in `Ctrl+P`) goes to one
- **Refactoring** - `F2` renames across files, `Shift+Alt+F` formats (on save too, with `editor.formatOnSave`)
- **Inlay hints** - the server's types and parameter names, faded, between the text, never in the cursor's way (`editor.inlayHints.enabled`)
- **Color swatches** - a cell of the color before `#rrggbb`, `#rgb`, `rgb()` and `hsl()` literals (alpha blended in) and the language server's colors, in code, `settings.json` and themes alike (`editor.colorDecorators`)
- **Code actions** - a lightbulb by a line the server has fixes for; `Ctrl+.` (or a click on it) lists the quick fixes and refactors, each made as one undo step, across files too

## ✍️ Editor
- **Syntax highlighting** - 221 languages from Sublime Text grammars, in the theme's neon token colors
- **Bracket pair colors** - gold, orchid, blue by depth; a stray closing bracket in red
- **Word highlight** - the word under the cursor tinted wherever it occurs, and marked in the minimap
- **Indent guides** - a faint line at each indentation level, the cursor's block a little brighter; `vcrust.rainbowIndentGuides` colors them by depth in the bracket pair colors
- **Snippets** - VS Code's snippet syntax and files: `Tab` from stop to stop, mirrors, choices, variables; yours come among the suggestions as you type, or from `Snippets: Insert Snippet`
- **Folding** - by the language server's ranges, the brackets or the indentation; chevrons in the gutter, `Ctrl+Shift+[` / `Ctrl+Shift+]`, fold all with `Ctrl+K Ctrl+0`
- **Matching brackets** - the pair at the cursor tinted, the guide of the pair around it drawn, Ctrl+Shift+\ to jump between them
- **Expand / shrink selection** - Shift+Alt+Right grows the selection a step: word, string, brackets' contents, brackets, line, block, file, with the language server's selection ranges in between; Shift+Alt+Left steps back
- **Smooth scrolling** - pages, jumps and minimap clicks glide to where they go rather than snap, the wheel staying immediate; off by default, `"editor.smoothScrolling": true` turns it on (not with `workbench.reduceMotion`)
- **Sticky scroll** - the first lines of the blocks you are scrolled into (a `fn`, an `impl`, a class) stay at the top of the editor, numbered; a click goes to one. `editor.stickyScroll.enabled` turns it off
- **Word wrap** - Alt+Z (or `"editor.wordWrap": "on"`): lines longer than the editor is wide go on in the rows below, broken after a space, from their own indentation; the line is numbered once, and Up / Down go a row at a time. `"wordWrapColumn"` or `"bounded"` wrap at `editor.wordWrapColumn` (80) when the editor is wider
- **Minimap** - blocks in the code's colors, the slider always shown; click or drag it to scroll; find matches, the word under the cursor, errors and warnings, conflicts and git changes marked on it (changes as a bar on its left edge, in the gutter's colors), `editor.rulers` faint behind the code; `View: Toggle Minimap` hides it
- **Undo / redo** - a run of typing is one step; undoing back to the saved text clears the REC badge
- **Selection** - Shift with any move, mouse drag, double-click a word, triple-click a line, Ctrl+A; typing replaces it, Tab and Shift+Tab indent and outdent its lines; in the neon CSS's pink
- **Multiple cursors** - `Ctrl+D` adds the next match, `Ctrl+Shift+L` every match, `Ctrl+Alt+↑` / `↓` a cursor above or below, `Alt`+click one anywhere; typing, deleting, moves and the clipboard go at each, undone as one step; `Esc` goes back to one
- **Word by word** - Ctrl+Left / Ctrl+Right move, Ctrl+Backspace / Ctrl+Delete delete, Shift selects, stopping where VS Code stops
- **Clipboard** - Ctrl+C / Ctrl+X / Ctrl+V with the system clipboard, or the terminal's (OSC 52) over SSH; without a selection, the whole line, as VS Code does. The terminal's own paste arrives whole, as one undo step
- **Line editing** - Alt+Up / Alt+Down move lines, Shift+Alt+Up / Down copy them, Ctrl+Shift+K deletes them, Ctrl+Enter / Ctrl+Shift+Enter open a line below / above, Ctrl+/ toggles comments with the language's own marker
- **Auto-close pairs** - brackets and quotes close themselves and wrap a selection, typing the closing one steps over it, Backspace takes an empty pair
- **Auto-indent** - Enter keeps the indentation, one level more after an opening bracket; a closing bracket typed on its own line lines up with its opener. Tabs or spaces, as the file is indented
- **Quick Open** - Ctrl+P: every file of the workspace, fuzzy matched, recent ones first, `file.rs:42` to land on a line
- **Back and forward** - Alt+← / Alt+→ through where the cursor has been, across tabs
- **Go to line** - Ctrl+G, `line` or `line:column`, shown as you type, Esc to come back
- **About** - `Help: About` in the palette, or the gear's `About`: the version, the commit and the Rust it was built from, the OS, the terminal (its colors, the kitty keyboard protocol), the theme and the config folder; `Copy` puts it all on the clipboard for a bug report
- **Command palette** - Ctrl+Shift+P or F1: every action with its key, narrowed by words, the last used first (kept with the session); Ctrl+K Ctrl+S lists every command with its ID and key, Ctrl+C there copies the ID
- **Search in files** - the Search view, Ctrl+Shift+F: ripgrep's engine over the workspace, open files as edited, results grouped by file, a click away from the line; the title's buttons refresh, clear and collapse them
- **Replace in files** - Ctrl+Alt+H (Ctrl+Shift+H) or the Search view's chevron: a replace input under the query, each match previewing its replacement; replace one match, a file's or all of them (once confirmed), with `$1` groups in regex mode. Open files change in place as one undo step each, the rest are written with their encoding and line endings kept
- **Find and replace** - Ctrl+F and Ctrl+H, as VS Code's find widget: matches highlighted in the text and the minimap, `3 of 17`, case, whole word and regex toggles, replace one or all in one undo step
- **New files and Save As** - Ctrl+N opens an untitled tab, Ctrl+Shift+S asks for a path with Tab completion, and a path that does not exist yet opens as a new file
- **Save all and auto-save** - Ctrl+K S saves every file; auto-save is off, but `"files.autoSave": "afterDelay"` (after `files.autoSaveDelay` ms without typing), `onFocusChange` or `onWindowChange` (or `VCRUST_AUTOSAVE`) turns it on
- **Changed on disk** - an open file another program writes reloads by itself; under unsaved changes you are asked which to keep, and a deleted file's tab is struck through
- **Real tabs** - Tab inserts a tab, shown 4 wide; spaces in a file indented with them, or with `editor.insertSpaces`
- **Keybindings** - `keybindings.json` in VS Code's format, chords and `-command` too, so your VS Code keys carry over; [COMMANDS.md](COMMANDS.md) lists every command's ID
- **Color themes** - 18 of them, `Ctrl+K Ctrl+T` (or the gear's `Themes`): each shown as you go through the list, `Enter` keeps it, `Esc` goes back. Synthwave by default, then fm84's: Outrun, Vaporwave, High Contrast, Military, Picard and Pacman, and Dracula, Monokai, Nord, Gruvbox, Solarized, Tokyo Night, Catppuccin and GitHub, light ones too. The editor, its syntax colors and every panel change at once; `workbench.colorTheme` keeps the choice, and `vcrust.terminalBackground` lets a transparent or pictured terminal show through
- **Settings** - the Settings editor (`Ctrl+,`, or the gear): every setting by group, searchable (`@modified`, `@group:git`, or a click on a heading), changed with a key or a click and written to `settings.json` at once, your comments kept; `Reset N Modified` puts them all back. A wrong value is marked `• Invalid` with why, keeping its default while the rest applies; keys VCRust doesn't use are listed last, a click going to their line. Or `settings.json` itself, with VS Code's names: tab size, spaces, line numbers (on, off, relative), whitespace shown, the cursor's style, blinking and surrounding lines, smooth scrolling, minimap, rulers, word wrap (at the edge or a column), bracket and occurrence highlights, auto closing, the wheel's speed, the color theme, trimming, final newlines and the line ending and encoding of new files, auto save (after a delay too), tabs shown and how many kept open, what opens at startup, the terminal's shell and scrollback, search excludes, confirmations, inline blame and its template, autofetch, a command after commits, the history graph, format on save, suggestions as you type, language servers; applied when saved. A language's own editor and file settings go under its id, as VS Code's `"[markdown]": {"editor.wordWrap": "on"}`. A folder's `.vscode/settings.json` goes over yours (the Settings editor's Workspace tab), but for those that run programs or skip a confirmation
- **Line endings and encodings kept** - LF or CRLF; UTF-8 (with or without a byte order mark), UTF-16, ISO 8859-1 or Windows 1252, saved as they were read
- **Change encoding** - click the encoding in the status bar to reopen or save the file in another one
- **Large files** - over 5 MB they open fast and read-only, without highlighting or minimap
- **Wide characters** - CJK and emoji take two cells; control characters show as `�`
- **Fast on big files** - highlighting runs only as far as you look, in slices that never block typing

## 🖥️ Terminal
- **Kitty keyboard protocol** where the terminal speaks it, for keys like Ctrl+0 and Ctrl+Shift+G; the Ctrl+Shift keys kitty keeps for its own shortcuts each have a second key it leaves alone (F1 or Ctrl+Alt+P for the palette, Ctrl+Alt+G, Ctrl+K F...)
- **AltGr on Windows** - characters typed with AltGr (`@`, `{`, `€`...) type, though Windows reports them as Ctrl+Alt; Ctrl+Alt with a letter stays a shortcut
- **256-color fallback** for terminals without true color, such as macOS Terminal.app
- **Nerd Font icons**, or `VCRUST_ICONS=plain` for none
