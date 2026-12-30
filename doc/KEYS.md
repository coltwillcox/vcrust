# 🎹 VCRust - Keys

Every key and mouse action, by where it works. Keys marked *kitty* need a
terminal that speaks the kitty keyboard protocol (kitty, WezTerm, foot,
Ghostty, Alacritty, recent iTerm2); other terminals never send them, so
each has another way in.

kitty itself keeps many `Ctrl+Shift` keys for its own shortcuts (copy,
paste, tabs, windows, scrolling), so those never reach VCRust there; each
has a second key it leaves alone, listed beside it (`Ctrl+K F`, `Ctrl+Alt+G`,
`Ctrl+Alt+O`, `Ctrl+Alt+P`, `Ctrl+F2`, `Ctrl+Alt+Shift+←`...). To have the `Ctrl+Shift` ones too, move
kitty's shortcuts to another modifier with `kitty_mod ctrl+alt+shift` in
`kitty.conf` (then kitty takes VCRust's `Ctrl+Alt+Shift` arrows, those
stand-ins and the column selection, for itself), or free a single one with
`map ctrl+shift+f no_op`.

Your own keys go in `keybindings.json`, beside `settings.json`, in VS Code's
format: `{ "key": "ctrl+shift+d", "command": "editor.action.copyLinesDownAction" }`,
chords as `ctrl+k ctrl+c`, `-command` to free a key. Shift with a symbol is
the symbol it types on a US keyboard: `ctrl+shift+/` and `ctrl+?` are the same
key. They come before the keys below; `Preferences: Open Keyboard Shortcuts (JSON)` in the palette
opens the file. Command IDs are in [COMMANDS.md](COMMANDS.md), or in
`Ctrl+K Ctrl+S`, where `Ctrl+C` copies the selected one.

## 📼 Everywhere

| Key | Action |
|-----|--------|
| `Ctrl+S` | Save the file (the status bar says *Recorded*); a new file asks for a name first |
| `Ctrl+Shift+S` / `Ctrl+Alt+S` | Save As: asks for a path (`Ctrl+Shift+S`: *kitty*) |
| `Ctrl+N` | New untitled file |
| `Ctrl+P` | Quick Open: go to a file of the workspace |
| `Ctrl+O` | Open File: browse the disk for a file, from the active file's folder ([below](#-open-file-and-open-folder)). Not in the terminal panel, whose programs get it |
| `Ctrl+K Ctrl+O` | Open Folder: browse for a folder to open in place of this one, from beside it. Not in the terminal panel either; the palette's `File: Open Folder...` works there |
| `Ctrl+G` | Go to a line of the file |
| `Alt+Z` | Word wrap on or off (`View: Toggle Word Wrap`, kept as `editor.wordWrap`, in the language's block when one sets it): long lines go on in the rows below from their indentation, `↑` `↓` go a row at a time; a diff does not wrap |
| `Alt+F5` / `Shift+Alt+F5` | Go to the next / previous change against git, wrapping: in a diff, or the gutter markers' changes in a file; an open peek follows |
| `Alt+←` / `Alt+→` | Go back / forward through where the cursor has been (a jump of more than 10 lines, or to another file), across tabs; the `←` `→` at the right of the tabs do the same |
| `Ctrl+Shift+P` / `F1` / `Ctrl+Alt+P` | Command palette: every action, by name (`Ctrl+Shift+P`: *kitty*, with its own `ctrl+shift+p`, a hints prefix, unmapped; or `>` in Quick Open) |
| `Ctrl+K Ctrl+S` | Keyboard shortcuts: every command with its ID (for `keybindings.json`) and key, searchable by any of them; `Ctrl+C` copies the selected command's ID |
| `Ctrl+,` | The Settings editor (*kitty*; or the gear's `Settings`, or `Preferences: Open Settings`); `Preferences: Open User Settings (JSON)` opens settings.json, made the first time with every setting commented out |
| `Ctrl+K Ctrl+T` | Color theme: the 18 themes, each shown as it is chosen; `Enter` keeps it (as `workbench.colorTheme` in settings.json), `Esc` goes back to the one before (or the gear's `Themes`, or `Preferences: Color Theme`) |
| `Ctrl+K S` | Save all: every file with unsaved changes (untitled ones need `Ctrl+S` for a name) |
| `Ctrl+K W` | Close all the group's tabs; one with unsaved changes stays |
| `Ctrl+K U` | Close Saved: close the group's tabs without unsaved changes |
| `Ctrl+K P` | Copy the active file's path |
| `Ctrl+K Shift+P` / `Ctrl+K Ctrl+Shift+C` | Copy its path relative to the workspace folder (VS Code's `Ctrl+K Ctrl+Shift+C` needs kitty with its own `ctrl+shift+c`, the copy, unmapped: `map ctrl+shift+c no_op`) |
| `Ctrl+K M` | Change Language Mode: the file highlighted, commented and given snippets as another language (or click the language in the status bar) |
| `Ctrl+K Ctrl+M` | Show / hide the minimap (*kitty*: legacy terminals send `Ctrl+M` as `Enter`) |
| `Ctrl+K Ctrl+B` | Show / hide the blame at the cursor's line |
| `Ctrl+K Ctrl+D` | Open the active file's changes (`Git: Open Changes`) |
| `Ctrl+Alt+V` / `Ctrl+K V` | Preview the Markdown file in a tab, or beside it (`Markdown: Open Preview`, `... to the Side`, or the preview button right of a Markdown file's tabs); in a preview, back to the file |
| `Ctrl+K Ctrl+Enter` | Commit, from anywhere, with the message typed in Source Control (*kitty*) |
| `Ctrl+K Ctrl+Shift+Down` / `Ctrl+K Ctrl+Shift+Up` | Pull / push |
| `Ctrl+K Enter` | Keep the preview tab (in italics) open: the next file opened from the explorer or search no longer takes its place |
| `Ctrl+K` | Starts a chord, as in VS Code: the next key says what to do; `Esc` cancels |
| `Ctrl+Q` | Quit; with unsaved changes, asks first: save them all and quit, quit without saving, or cancel (`Esc`); `Ctrl+Q` again takes the selected one, as `Enter` does: saving, unless you moved. A file that can't be saved, or has no name yet, keeps VCRust open. With everything saved it quits at once, unless `window.confirmBeforeClose` is `keyboardOnly` or `always` |
| `Ctrl+R` | Open Recent (or click a tape on the welcome page's shelf, or right-click it to copy its path or remove it): the other folders worked in, the last left first; `Enter` opens one in place of this one, as it was left (with unsaved changes, asks first, as `Ctrl+Q` does). Not in the terminal panel, whose shell searches its history with it |
| `Ctrl+W` | Close the tab; with unsaved changes, press again to discard them |
| `Ctrl+Shift+T` / `Ctrl+T` | Reopen Closed Editor: the last closed file's tab again, at its cursor and scroll; again for the one before (up to 20; a file gone from disk is skipped). Legacy terminals send `Ctrl+Shift+T` as `Ctrl+T`, and kitty keeps `ctrl+shift+t` for its own tabs, so `Ctrl+T` does the same |
| `Ctrl+B` | Show / hide the sidebar |
| ``Ctrl+` `` | Show the terminal panel and move there (with a shell, the first time); there, hide it. Legacy terminals send it as `Ctrl+Space`, which works too |
| ``Ctrl+Shift+` `` / ``Ctrl+Alt+` `` | A new terminal, in a tab of its own (*kitty*; or the `+` in the panel's header) |
| `Ctrl+Shift+E` / `Ctrl+0` / `Ctrl+Alt+E` | Show the Explorer and move there (`Ctrl+0`: *kitty*; `Ctrl+Shift+E`: *kitty*, with its own unmapped) |
| `Ctrl+Shift+D` / `Ctrl+Alt+D` | Show Run and Debug and move there (`Ctrl+Shift+D`: *kitty*) |
| `Ctrl+Shift+G` / `Ctrl+Alt+G` | Show Source Control and move there (`Ctrl+Shift+G`: *kitty*, with its own unmapped; or click the activity bar's icon) |
| `Ctrl+Shift+F` / `Ctrl+K F` | Search in files: the Search view, in its input (`Ctrl+Shift+F`: *kitty*, with its own unmapped; or click its icon) |
| `Ctrl+Alt+H` / `Ctrl+Shift+H` | Replace in files: the Search view with its replace input (or `Search: Replace in Files` in the palette, or the chevron left of the query). `Ctrl+Shift+H` needs kitty with its own `ctrl+shift+h` (the scrollback) unmapped: `map ctrl+shift+h no_op` in `kitty.conf` |
| `Ctrl+Shift+O` / `Ctrl+Alt+O` | Go to a symbol of the file: Quick Open with `@`, its functions, types, fields... filtered by what is typed (*kitty*; or type `@` in `Ctrl+P`) |
| `Ctrl+Alt+T` | Go to a symbol of the workspace: Quick Open with `#` (VS Code's `Ctrl+T`, which reopens a closed editor here; or type `#` in `Ctrl+P`) |
| `Ctrl+Shift+M` | Show the Problems view in the panel and move there; again, hide it (*kitty*; or click the problem counts in the status bar) |
| `Ctrl+1` / `Ctrl+2` / `Ctrl+3` | Move to the first / second / third editor group; one past the last splits (*kitty*; or `Esc` in the sidebar) |
| `Ctrl+\` | Split the editor: the file in a new group to the right (*kitty*: legacy terminals send it as `Ctrl+4`, which goes to the bracket; click the split button at the right of the tabs) |
| `Ctrl+K Ctrl+\` | Split the editor down |
| `Ctrl+Alt+Right` / `Ctrl+Alt+Left` | Move Editor into Next / Previous Group: the tab (moved, not copied) to the end of that group's tabs; from the last group, into a new group after it. A group left empty closes. *Move Editor into New Group* (palette, tab menu) puts it alone in a new group |
| `Ctrl+K Shift+M` | Toggle Maximize Editor Group: the focused group fills the window, the sidebar, the panel and the other groups hidden, till pressed again (or a group comes or goes, or the sidebar or panel is brought back). VS Code's `Ctrl+K Ctrl+M` is the minimap here |
| `Ctrl+K Z` | Zen mode: the focused editor's text alone in a centered column (no title, bars, tabs, line numbers, minimap or scrollbar) over the background glow, a sunset grid scrolling below its last line (`vcrust.zenGrid`); again, or `Esc` `Esc`, to leave (so does the sidebar or the panel taking focus) |
| `Ctrl+PgUp` / `Ctrl+PgDn` | Previous / next tab |
| `Ctrl+Shift+Tab` / `Ctrl+Tab` | Previous / next tab (*kitty*) |
| `Alt+1`...`Alt+8` | Go to tab 1...8 |
| `Alt+9` | Go to the last tab |

## ✍️ Editor

| Key | Action |
|-----|--------|
| *typing* | Insert at the cursor, or replace the selection |
| `Enter` | New line, with the file's own line ending and the line's indentation; one level more after `{` `(` `[`, and between a pair the closing bracket goes on a line of its own |
| `(` `[` `{` `"` `'` `` ` `` | Close themselves where no text follows; over a selection, wrap it. Typing the closing one where it stands steps over it, `Backspace` between an empty pair removes both |
| `}` `)` `]` | Typed first on a line, take the indentation of the line their opening bracket is on |
| `Tab` | Insert a tab; with a selection over several lines, indent them |
| `Shift+Tab` | Outdent the selected lines, or the cursor's line (a tab, or up to 4 spaces) |
| `Backspace` / `Delete` | Delete before / after the cursor, or the selection |
| `←` `→` `↑` `↓` | Move; up and down keep the column; left and right collapse a selection to its start or end |
| `Shift` + any move | Select as the cursor moves: arrows, `Ctrl+←`/`Ctrl+→`, `Home`/`End`, `PageUp`/`PageDown`, `Ctrl+Home`/`Ctrl+End`. kitty keeps `Ctrl+Shift+←`/`→` (its tabs) and `Ctrl+Shift+Home`/`End` (its scrolling): `Ctrl+Alt+Shift` with them selects the same (some desktops move the window to another workspace with `Ctrl+Alt+Shift+←`/`→`) |
| `Ctrl+A` | Select all |
| `Ctrl+D` | Select the word at the cursor; again, add the next match of the selection as another cursor (whole words when it began from a word, not from text selected by hand), wrapping |
| `Ctrl+Shift+L` / `Ctrl+F2` | A cursor at every match of the selection, or of the word at the cursor (*kitty*; legacy terminals send it as `Ctrl+L`) |
| `Ctrl+Alt+↑` / `Ctrl+Alt+↓` | Add a cursor on the line above the top one, or below the bottom one (`Ctrl+Shift+↑` / `↓` too, where the desktop takes `Ctrl+Alt`) |
| `Ctrl+Shift+Alt+↑` / `↓` / `PageUp` / `PageDown` | Column (box) selection: grow a rectangle up or down from the cursor, a cursor on each line selecting its part, lines too short for it a cursor at their end; then `Ctrl+Shift+Alt+←` / `→` narrow or widen it (without a box, they select by word) |
| `Ctrl+Alt+B` | Bookmark the cursor's line (each cursor's), or unmark it: a mark in the gutter, the minimap's edge and the scrollbar, moving with lines added above, kept in the session (VS Code's Bookmarks extension uses `Ctrl+Alt+K`, which deletes lines here) |
| `F5` | Start debugging: launch.json's configuration (the last chosen, else the first) or the Cargo project's binary, built first; when stopped, continue (`Debug: Select and Start Debugging` picks one) |
| `Shift+F5` | Stop debugging, the program with it (again: kill the adapter) |
| `Ctrl+Shift+F5` / `Ctrl+K F5` | Restart debugging: stop and launch the same configuration again (kitty itself reloads its config on `Ctrl+Shift+F5`) |
| `F6` | Pause the running program |
| `F10` / `F11` / `Shift+F11` | Step over / into / out of, when stopped (Windows Terminal takes `F11` for full screen and macOS needs `Fn` for F-keys: bind them elsewhere in keybindings.json, by the command ids in COMMANDS.md). In a shell, F5, F6, F10 and F11 stay the shell's unless debugging |
| `F9` | Set a breakpoint on the cursor's line (each cursor's), or remove it; conditions, hit counts and logpoints from the palette's `Debug: Add Conditional Breakpoint...` / `Add Logpoint...` or a right click in the gutter |
| `Ctrl+Alt+L` / `Ctrl+Alt+J` | The next / previous bookmark, on through the other files' (opening them), round to the first / last; `Bookmarks: List from All Files` and `Bookmarks: Clear` in the palette |
| `Esc` | With several cursors, back to one; else drop the selection |
| `Ctrl+C` | Copy the selection; without one, the whole line |
| `Ctrl+X` | Cut the selection; without one, the whole line |
| `Ctrl+V` | Paste; a whole line copied without a selection goes in above the cursor's line. Line breaks become the file's own |
| *terminal paste* | Pasted whole (bracketed paste), as one undo step |
| `Alt+↑` / `Alt+↓` | Move the selected lines, or the cursor's, up / down |
| `Shift+Alt+↑` / `Shift+Alt+↓` | Copy the selected lines, or the cursor's, above / below |
| `Ctrl+Shift+K` / `Ctrl+K K` / `Ctrl+Alt+K` | Delete the selected lines, or the cursor's (`Ctrl+Shift+K`: *kitty*, with its own unmapped) |
| `Ctrl+Enter` / `Ctrl+Shift+Enter` or `Ctrl+Alt+Enter` | New line below / above, with the line's indentation (*kitty*) |
| `Shift+Alt+Right` / `Shift+Alt+Left` | Expand / shrink the selection: the word, a string's contents then the string, brackets' contents then the brackets, the line's text, a block (a folding region with its closing line), the file; with a language server, its selection ranges join in (asked on the first press, so they count from the second). Shrinking retraces the steps to where you began; moving or selecting otherwise starts afresh |
| `Ctrl+Shift+\` / `Ctrl+\` | Go to the bracket matching the one at the cursor, or to the closing one of the pair around it (`Ctrl+Shift+\`: *kitty*; legacy terminals send `Ctrl+\` as `Ctrl+4`) |
| `Ctrl+Shift+[` / `Ctrl+Shift+]`, or `Ctrl+Alt+[` / `Ctrl+Alt+]` | Fold the innermost region the cursor is in / unfold the one on its line (*kitty*: legacy terminals send `Ctrl+[` as `Esc`; the palette's `Fold` and `Unfold`, or the chevrons) |
| `Ctrl+K Ctrl+L` | Toggle the fold at the cursor |
| `Ctrl+K Ctrl+0` / `Ctrl+K Ctrl+J` | Fold every region, nested ones too / unfold all |
| `Ctrl+/` | Comment out the selected lines, or the cursor's, or uncomment them when all are; the language's own marker (`//`, `#`, `--`, `<!-- -->`...) |
| `Ctrl+←` / `Ctrl+→` | Start of the word before / end of the word after; across line breaks at a line's edge |
| `Ctrl+Backspace` / `Ctrl+Delete` | Delete to where `Ctrl+←` / `Ctrl+→` go, or the selection. In legacy terminals `Ctrl+Backspace` arrives as `Ctrl+H`, which does the same; `Alt+Backspace` too |
| `Home` / `End` | Start / end of the line |
| `Ctrl+Home` / `Ctrl+End` | Start / end of the file |
| `Ctrl+F` | Find in the file |
| `Ctrl+H` / `Ctrl+Alt+F` | Replace in the file (`Ctrl+H`: *kitty* and Windows) |
| `Ctrl+Z` | Undo: a run of typing, of `Backspace` or of `Delete` is one step; moving the cursor, `Enter` or a pause of a second starts the next |
| `Ctrl+Y` / `Ctrl+Shift+Z` | Redo (`Ctrl+Shift+Z`: *kitty*) |
| `Ctrl+K Ctrl+Alt+S` | Stage the selected lines of the changes, or the whole change at the cursor: only they go into the index, saved or not. A line removed goes with the new line beside it (as side by side shows them), or past a change's last new line, with that one; a selection ending at a line's start leaves that line out |
| `Ctrl+K Ctrl+R` | Revert the selected lines of the changes, or the whole change at the cursor: the indexed lines back in their place, one step of undo |
| `Ctrl+K Ctrl+N` | In `name (Index)`: unstage the selected rows' lines (`HEAD`'s back in the index, the file kept), or with one row, its change |
| `PageUp` / `PageDown` | A screen up / down |

With several cursors, typing, `Enter`, `Tab`, `Backspace`, `Delete`, the
word deletes and every move go at each, as one undo step that brings the
cursors back; cursors that meet become one. `Ctrl+C` and `Ctrl+X` take
each selection (or, with none, each line) as a line; `Ctrl+V` with as many
lines as cursors gives each its line. The status bar counts the
selections. Other commands (line moves, comments, completions) act at the
newest cursor, the one the view follows, and drop the rest.

A snippet (a suggestion with placeholders, one of yours) is filled in
stop by stop, as in VS Code:

| Key | Action |
|-----|--------|
| `Tab` / `Shift+Tab` | The next / previous tab stop, its placeholder selected to type over; what is typed shows in its mirrors. The last `Tab` puts the cursor at the snippet's end (`$0`) |
| `Esc` | Leave the snippet as it is (so does moving out of the stop) |
| `↑` `↓` `Enter` | At a stop with choices (`${1\|a,b\|}`), pick one |

Your snippets are in `snippets/<language>.json` beside `settings.json`
(`rust.json`, `python.json`...), or in `*.code-snippets` files there for
the languages their `scope` names, in VS Code's format and syntax: tab
stops, placeholders, choices and variables (`$TM_FILENAME`,
`$CURRENT_YEAR`, `$CLIPBOARD`, `$UUID`...). Their prefixes come among the
suggestions as you type (with or without a language server);
`Snippets: Insert Snippet` in the palette lists them, and
`Snippets: Configure Snippets` opens the active language's file, made the
first time with an example.

A region folds from its first line: the language server's ranges where it
gives them, otherwise those of the brackets the grammar finds in code (up
to the line before the closing one), otherwise the indentation's (the
lines below indented deeper). A chevron beside the line number shows each
(`▾`), brighter when folded (`▸`), and a folded line ends with `⋯`. Moves
step over a fold; going into one (a search, a definition) opens it, and so
does an edit reaching into it. Edits above a fold move it along.

## 🔍 Find and replace

`Ctrl+F` opens the find widget at the top right of the editor; the selection
within a line, or the word at the cursor, becomes the query. `Ctrl+H` opens
it with the replace row (in legacy terminals `Ctrl+H` is `Ctrl+Backspace`:
use `Ctrl+Alt+F` there).

| Key | Action |
|-----|--------|
| *typing* | Edit the query; the first match from where the search started is selected |
| `Enter` / `F3` | Next match, wrapping around |
| `Shift+Enter` / `Shift+F3` | Previous match (*kitty*; or click `↑`) |
| `Alt+C` / `Alt+W` / `Alt+R` | Toggle match case / whole word / regular expression (kept with the session) |
| `Tab` | Go between the find and replace inputs |
| `Enter` *(in replace)* | Replace the selected match and go to the next |
| `Ctrl+Alt+Enter` | Replace all, as one undo step (past the 19,999 the count stops at too); `$1` and `${name}` in regex mode (`$10` is group 1 and a `0` where there are fewer than ten) |
| `Ctrl+V` | Paste into the input |
| `Esc` | Close, leaving the match selected |

`F3`, `Shift+F3`, the toggles and `Esc` also work from the text while the
widget shows; click the text to type there, or an input to go back.

## 🚀 Quick Open

`Ctrl+P` lists the workspace's files (`.gitignore` respected), recently
opened ones first; before anything is typed, only those, the previous one
first.

| Key | Action |
|-----|--------|
| *typing* | Match the letters in order anywhere in the path, the file name first; `name:42` or `name:42:7` goes to that line and column |
| `@` *name* | A symbol of the active file, from its language server |
| `#` *name* | A symbol anywhere in the workspace, from the running language servers: its kind, container and file beside it; `Enter` opens the file at it |
| `↑` `↓` / `Ctrl+P` | Choose (`Ctrl+P` goes down) |
| `PageUp` / `PageDown` | A page up / down |
| `Enter` | Open the file |
| `Esc` | Close (a click elsewhere too) |

## 📂 Open File and Open Folder

`Ctrl+O` browses the disk for a file, `Ctrl+K Ctrl+O` for a folder (only
folders listed): a path at the top, the entries of its folder below.

| Key | Action |
|-----|--------|
| *typing* | The path: the name after the last separator narrows the list, `/` goes into the folder named; `~` is home, and `/` or `~/` right after a separator starts over from there. Hidden entries show after a `.` |
| *paste* | A whole path takes the place of the one there |
| `↑` `↓` / `PageUp` / `PageDown` | Choose |
| `Enter` | Go into the folder (`..`: up), or open the file; on `Open this folder`, open it in place of this one (with unsaved changes, asks first) |
| `Tab` | Go into the folder, or fill in the file's name |
| `Esc` | Close (a click elsewhere too) |

## 🎛️ Command palette

`Ctrl+Shift+P`, `F1` or `Ctrl+Alt+P` opens Quick Open with `>` typed: every command, its
key at the right. `Ctrl+K Ctrl+S` lists every command with its ID and key.

| Key | Action |
|-----|--------|
| *typing* | Narrow by words of the title, in any order (in the keyboard shortcuts list, of the key too) |
| `↑` `↓` | Choose; the commands run last come first, kept with the folder's session |
| `Enter` | Run the command |
| `Esc` | Close |

## 📝 Markdown preview

The file rendered: headings, emphasis, links, lists and task lists, quotes,
tables, rules, code blocks highlighted by their language; HTML shows its
text, an image its alt text. It follows the file's edits as they are made,
and is read-only.

| Key | Action |
|-----|--------|
| `↑` `↓` / `PageUp` `PageDown` (`Space`) | Scroll a line / a page |
| `Home` / `End` | The top / the end |
| `Ctrl+Alt+V` / `Ctrl+K V` | Back to the file (or the button right of its tabs) |
| Wheel | Scroll three lines |

## 🎯 Go to line

`Ctrl+G` opens Quick Open with `:` typed; `:` typed in Quick Open does the
same.

| Key | Action |
|-----|--------|
| *typing* | `42` or `42:7` (`42,7` too): the line, and the column, shown as you type; `-1` is the last line |
| `Enter` | Stay there |
| `Esc` | Back to where the cursor was |

## 💾 Save As

A box at the top of the editor asks for the path, relative to the workspace
folder or absolute; missing folders are made.

| Key | Action |
|-----|--------|
| *typing* | Edit the path; `←` `→` `Home` `End` `Backspace` `Delete` as usual |
| `Tab` | Complete the name from its folder; where several names fit, they are listed and `Tab` again goes through them. Hidden files need a leading `.` |
| `Enter` | Save there; over another file, press it again to replace that one |
| `Esc` | Cancel (a click elsewhere too) |

## 🔄 Changed on disk

When another program changes a file open with unsaved changes, a box asks
which to keep (an unchanged file just reloads).

| Key | Action |
|-----|--------|
| `↑` `↓` | Choose |
| `Enter` | Take the choice: reload the file (`Ctrl+Z` brings your changes back), or keep yours |
| `Esc` | Keep yours; `Ctrl+S` then writes them over the file |

## 📼 About

`Help: About` in the palette, or the gear's `About`: the version, the
commit it was built from, the Rust, the OS, the terminal, the theme and the
config folder.

| Key | Action |
|-----|--------|
| `←` / `→`, `Tab` | Choose `Copy` or `OK` |
| `Enter` / `Space` | Press it: `Copy` puts what it says on the clipboard; either closes it |
| `Esc` | Close it (so does a click outside) |

## ⚙️ Settings editor

Every setting by group (Text Editor, Workbench, Terminal, Files, Search,
Explorer, Source Control, Git), each with its name in settings.json, what it does and its value. A change is written to settings.json at once, the rest of
the file (your comments too) left as it was; one changed from its default
is marked `• Modified`. A wrong value in settings.json (`"editor.tabSize": 0`)
is marked `• Invalid`, why said under its title, and keeps the default while
the rest of the file applies; `Delete` takes it out. A settings.json that
isn't JSON is not written over. Keys settings.json sets that VCRust doesn't use
(VS Code's others) are listed last, under `Not Used by VCRust`: a click opens
settings.json at the line.

`User` and `Workspace` above the list switch between your settings.json and
the open folder's `.vscode/settings.json`, which goes over it (an object such
as `files.exclude` adds to yours); `Preferences: Open Workspace Settings` opens
the Workspace one, `Preferences: Open Workspace Settings (JSON)` its file. A
setting the workspace sets is marked `• Workspace overrides` under User.
Language servers, the post-commit command, the terminal's shell and the
confirmations to skip apply only from your own settings.json, so a cloned
repository can't set them; the Workspace list leaves them out.

| Key | Action |
|-----|--------|
| Typing | Search, by words of the title, the name or the description; `@modified` for the changed ones, `@group:git` (or its start, `@group:text`) for a group's |
| `↓` / `Enter` | From the search box to the settings |
| `↑` / `↓`, `PgUp` / `PgDn`, `Home` / `End` | Go through the settings (up from the first: the search box) |
| `Space` / `Enter` | Turn a setting on or off; type a number, columns (`80, 100`), a text or arguments (`-l "two words"`), `Enter` to set it, `Esc` to leave it; language servers open settings.json |
| `←` / `→` | The choice before or after (`files.autoSave`, `workbench.colorTheme`) |
| `Delete` | Back to the default: out of settings.json |
| `Esc` | Back to the search box; there, empty it |
| `Ctrl+F` | The search box |

Click a control to change it, a group's heading to show its settings alone,
`Edit in settings.json` to open the file, `Reset N Modified` (or
`Preferences: Reset Modified Settings`) to put every changed setting back to
its default, once confirmed.

## 📁 Explorer

| Key | Action |
|-----|--------|
| `↑` `↓` | Move |
| `PageUp` / `PageDown` | A screen up / down |
| `Home` / `End` | First / last entry |
| `→` | Open a folder, or go into an open one |
| `←` | Close a folder, or go to the one above |
| `Enter` | Open or close a folder, or open a file and move to the editor |
| `Space` | Open or close a folder, or open a file and stay in the explorer |
| `F2` | Rename the entry; a path moves it |
| `Delete` | Move the entry to the trash, once confirmed (`explorer.confirmDelete`) |
| `Ctrl+C` / `Ctrl+X` | Copy / cut the entry |
| `Ctrl+V` | Paste it into the selected folder (a copy of a taken name as `name copy.ext`) |
| `Ctrl+Enter` | Open the file to the side: in the next group, made when there is none |
| `Shift+F10` / `Menu` (or a right click) | The entry's menu: New File, New Folder, Open to the Side, Cut, Copy, Paste, Copy Path, Copy Relative Path, Rename, Delete, View File History |
| `Ctrl+Z` | Undo the last file operation |
| `Esc` | Back to the editor |

The header's buttons make a new file or folder in the selected folder, or
close every folder.

## 🔎 Search

The Search view searches the workspace's files (`.gitignore` respected),
open ones as edited, as you type; a selection within a line becomes the
query.

Its chevron (or `Ctrl+Alt+H`) shows a replace input under the query. While
it shows, each match previews its replacement: the match struck through, the
new text after it. Replacing changes open files in place, one undo step per
file, unsaved; the others are written, their encoding, line endings and other
lines kept. Large (read-only) files are left out. The search then runs again.

| Key | Action |
|-----|--------|
| *typing* | Edit the query, in the input; in the results, typing goes back to it |
| `Alt+C` / `Alt+W` / `Alt+R` | Toggle match case / whole word / regular expression (kept with the session) |
| `Enter` *(in an input)* | Search again |
| `Tab` / `↓` `↑` *(in an input)* | Go between the query and the replacement; `↓` from the last goes to the results |
| `↑` `↓` | Move; up from the first row goes back to the input |
| `Ctrl+Enter` / `Ctrl+Shift+1` | Replace the selected match, or every match in the selected file (*kitty*; or `Search: Replace` in the palette, or the button on the row). `Ctrl+Shift+1` also needs kitty's own (its first window) unmapped: `map ctrl+shift+1 no_op` |
| `Ctrl+Alt+Enter` | Replace all, once confirmed; `$1` and `${name}` in regex mode (legacy terminals: `Alt+Enter`; or the button right of the replacement) |
| `PageUp` / `PageDown`, `Home` / `End` | A screen up / down, first / last row |
| `Enter` | Open the match, selected, and move to the editor; on a file, fold or unfold it |
| `Space` | Open the match and stay in the results |
| `←` / `→` | Fold / unfold the file |
| `Esc` | Back to the editor |

## 🌿 Source Control

| Key | Action |
|-----|--------|
| `↑` `↓` | Move between files and section headings; `↑` from the first row goes to the message |
| `PageUp` / `PageDown` | A screen up / down |
| `Home` / `End` | First / last row |
| `←` / `→` | On a heading: fold / unfold its section; `←` from a file goes to its heading |
| `Enter` | On a heading: fold or unfold its section. Else open the change and move to the editor: a changed file as a diff against the index (a staged one, the index against HEAD), a new one as itself |
| `Space` | Open the change and stay in the list |
| `+` / `-` | Stage / unstage the selected file |
| `Delete` | Discard the selected file's changes, once confirmed: a tracked file goes back to the index, an untracked one to the trash |
| `Shift+F10` / `Menu` (or a right click) | The file's menu: Open Changes, Open File, Stage / Unstage Changes, Discard Changes, View File History |
| Typing | Goes to the message |
| `Ctrl+Enter` | Commit |
| `Esc` | Back to the editor |

### 📦 Stashes

`Git: Stash` (`Ctrl+K Ctrl+Z`, or the Changes header's `⇣`) asks a
message (or none: git's `WIP on main: ...`) and puts every change away,
untracked files too, saving unsaved files first. The Stashes header's
`↑` pops the newest; `Ctrl+K Ctrl+Shift+Z` (*kitty*) or `Ctrl+K Alt+Z` picks one to pop.
`Git: Pop Stash...`, `Git: Apply Stash...` and `Git: Drop Stash...` pick
one: popping applies it and drops it, applying keeps it, dropping asks
first. Source Control lists them under **Stashes**, below the changes:

| Key | Action |
|-----|--------|
| `→` / `←` on a stash, `Enter` / `Space` | List the files it holds under it / fold them |
| `Enter` on a stash's file | What the stash holds of it: a read-only diff against the commit it was made on (an untracked one, against nothing) |
| `Delete` on a stash | Drop it, once confirmed |

A selected stash's buttons drop (`×`), apply (`✓`) and pop (`↑`) it. One
that conflicts with the working tree leaves the conflicts under Merge
Changes; a pop then keeps the stash.

### 🔀 Merge conflicts

A file in conflict is listed under **Merge Changes**, at the top; it opens
as itself (not a diff), and `+` (or the section's `+`) stages it, which
marks it resolved, as `git add` does. In the editor, each conflict's
current change is tinted teal and its incoming change blue, and its
`<<<<<<<` line ends with VS Code's actions: **Accept Current Change**,
**Accept Incoming Change**, **Accept Both Changes** and **Compare
Changes** (shorter where there is no room). A click on one resolves the
conflict, as one step of `Ctrl+Z`. Compare Changes opens a read-only diff
of the file with every conflict as its current change against every one
as its incoming change. The palette has them too, under `Merge Conflict:`
(`Accept Current`, `Accept Incoming`, `Accept Both`, the `Accept All`
ones for the whole file, `Next Conflict`, `Previous Conflict`, `Compare
Current Conflict`), with VS Code's command ids for keybindings.json. The
sides are marked in the minimap and the scrollbar, and the status bar
counts the file's conflicts (`⇄ 2 conflicts`): a click goes to the next.

| Key | Action |
|-----|--------|
| `Alt+F8` / `Shift+Alt+F8` | The next / previous conflict, round the file's end |
| `Ctrl+K C` / `Ctrl+K I` / `Ctrl+K B` | Accept the current / incoming / both changes of the conflict at the cursor |
| `Ctrl+K Ctrl+C` | Compare the conflicts' sides: every current change against every incoming one |

### 🕸️ Graph

Under the changes, the history: each commit with its lanes, its branches
and tags, its summary, author and age. Commits on the upstream not yet
pulled are hollow (`○`). More are read as the list nears its end. Folded
(click its heading), it waits at the bottom; its `↻` reads it again.
`scm.showHistoryGraph` turns it off.

| Key | Action |
|-----|--------|
| `↓` from the last file, `Tab` | Into the graph (`Tab` again, or `↑` from the first commit: back to the changes) |
| `↑` `↓`, `PageUp` / `PageDown`, `Home` / `End` | Move between commits and files |
| `Enter` / `Space` on a commit, `→` / `←` | List the files it changed under it / fold them |
| `Enter` on a file | What the commit did to it: a read-only diff, `name (2776ab5)`, against the commit's first parent; `Space` opens it and stays in the graph |
| `Shift+F10` / `Menu` on a commit (or a right click, or the selected commit's `⋯`) | Its menu: Checkout (Detached), Create Branch..., Cherry Pick, Revert, Copy Commit ID, Copy Commit Message |

The palette has `Source Control: Focus on Graph View`, and `Git: Copy
Commit ID` and `Git: Copy Commit Message` for the selected commit.

A commit's menu acts on it, each asked first: **Checkout (Detached)**
puts `HEAD` on it, on no branch; **Create Branch...** asks the name of a
new branch there and checks it out; **Cherry Pick** applies its changes
as a new commit on the branch; **Revert** makes a new commit undoing them
(a merge commit's, against its first parent). The palette has them too:
`Git: Checkout Commit (Detached)`, `Git: Create Branch from Commit...`,
`Git: Cherry Pick Commit` and `Git: Revert Commit`. A cherry-pick or a
revert that stops on conflicts leaves them under Merge Changes: resolve
them, stage them and commit.

### 📜 File history

`Git: View File History` (`Ctrl+K Ctrl+H`, or the history button `⟲`
right of a tracked file's tabs; VS Code's Timeline) lists the commits that
changed the active file (in Source Control, the selected one), newest
first, each with its author, age and short ID, following the file across
renames (`git log --follow`): a commit that renamed it says from what.
Typing filters them; `Enter` opens what the commit did to the file, a
read-only diff `name (2776ab5)`, under the name it had then. A click on
the current line's blame opens what its commit did to the file (on a
changed line, `You, Uncommitted changes`: the file's changes); resting
the mouse on it shows the commit in full: its summary, author and age, ID,
the rest of its message and the branches and tags at it.

At the top are the commit message and the Commit button. With nothing to
commit and no message typed, the button syncs instead: `⟳ Sync Changes 2↓
1↑` pulls and pushes the branch's commits (asking first, as the status
bar's sync, unless `git.confirmSync` is off), and on a branch not on the
remote `☁ Publish Branch` publishes it. In the message,
`Enter` commits what is staged (`↓` goes back to the list). With nothing
staged, it offers to stage every change, untracked files too, and commit
them. The palette has `Git: Commit`, `Git: Stage Changes`, `Git: Unstage
Changes` and `Git: Discard Changes` (the selected file, or the active
one), and `Git: Stage All Changes`, `Git: Unstage All Changes` and `Git:
Discard All Changes`; `Git: Push`, `Git: Pull`, `Git: Fetch`, `Git: Sync`
and `Git: Publish Branch` talk to the remote (a push with no upstream
publishes the branch, to `origin` or the only remote). Git itself does the work, the `git` binary as VS
Code runs it, so hooks and your config apply; its own words say why when
it refuses. It never asks for a password or a passphrase, which it would
ask under the editor: use an SSH agent or a credential helper, or the
terminal for the rest.

### 🔀 Diffs

A diff shows the old text left and the new right, a changed line facing
what it became, or inline: the removed lines over the added ones. The
buttons right of its tabs go to the previous and next change (`↑` `↓`, as
`Shift+Alt+F5` and `Alt+F5`), open the file and switch to inline (or
`Git: Open File` and `Toggle Inline View` in the palette; the layout is
kept with the session); `Git: Open
Changes` diffs the active file. In `name (Working Tree)` the right side is
the file: keys edit it as anywhere. `name (Index)` shows staged changes and
is read-only: arrows and pages scroll it, as in `name (2776ab5)`, what a
commit of the graph did to the file. A click selects a row there,
`Shift`+click, a drag or `Shift+↑` / `↓` / `PageUp` / `PageDown` more
(`Esc` lets go); `Ctrl+K Ctrl+N` (`Git: Unstage Selected Ranges`) unstages
their lines. The gutter peek's Stage and Revert take only the selected
lines when the selection is in its change. By each changed row a diff has
a button at its left edge: `+` in `name (Working Tree)` stages that row's
lines (inline, a removed line alone), `−` in `name (Index)` unstages them;
on a row in the selection, the selection's. With the mouse on a change, its
first row shows Stage Block and Revert Block (in `name (Index)`, Unstage
Block), as VS Code's diff editor: they take the whole change.

## 🧠 Language servers

With a language server on the `PATH` (`rust-analyzer`, `gopls`, `blood`,
`clangd`, `pyright-langserver`, `typescript-language-server`), its
language's files get what VS Code gives them:

| Key | Action |
|-----|--------|
| `F12` | Go to the definition of the symbol at the cursor (or `Ctrl`+click it); several: a list to pick from |
| `Alt+F12` | Peek at the definition: its code in a box under the line, highlighted, the cursor staying put |
| `Shift+F12` | Peek at every reference to it: the box shows each one's code, the one at the cursor first, and lists them beside it where there is room |
| `Shift+Alt+H` | Peek at the call hierarchy: the function's callers as a tree beside the selected call's code, a function on each row with where it calls and how often (`×2`); pressed again (or the title's `⇄`), the calls it makes |
| *in a peek* | `↑` `↓` (`PageUp` / `PageDown`, `Home` / `End`) pick a target, `Enter` goes there, `Esc` closes; any other key closes it and does its own job. In the call hierarchy, `→` opens a row (its callers asked for then) or steps into it, `←` closes it or steps out, and a click on a chevron opens or closes one |
| `F2` | Rename it, here and in every file that uses it (files not open are saved) |
| `Ctrl+.` | The code actions at the cursor (or click the lightbulb by its line): quick fixes first, the preferred on top, then refactors; `Enter` makes one, as one undo step in each file it changes (*kitty*) |
| `Shift+Alt+F` | Format the file |
| `Ctrl+K Ctrl+I` | The hover at the cursor: the problem there, the type and the docs |
| `F8` / `Shift+F8` | The next / previous problem in the file, wrapping, its message in the status bar |
| `Ctrl+Space` | Suggestions for the word at the cursor (*kitty*: legacy terminals send ``Ctrl+` `` as `Ctrl+Space`, so there it toggles the terminal; suggestions come as you type anyway) |
| `Ctrl+Shift+Space` / `Ctrl+Alt+Space` | The signature of the call at the cursor (*kitty*; it comes with `(` and `,` too) |

The server's inlay hints (the types it infers, the names of a call's
parameters) show faded between the text, unless `editor.inlayHints.enabled`
is `"off"`. They take no place of the cursor's: at a hint's spot it sits
before the hint, the arrows step over it, and a click on one goes there.

Color literals (`#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`, `rgb()`, `rgba()`,
`hsl()`, `hsla()`) get a swatch of their color before them, as do the
language server's colors (`textDocument/documentColor`), in every file,
`settings.json` and themes included, unless `editor.colorDecorators` is
`false`. In Markdown and plain text, `#123` is taken for an issue number,
not a color. Swatches step aside like hints; on a line too long for the
editor, the cursor's keeps none so the cursor stays in view.
The line being edited drops its own until the server sends new ones.

Suggestions show as a word is typed, and after a `.` or the server's other
trigger characters: `↑` `↓` choose, `Enter` or `Tab` take one, `Esc` closes
them. A suggestion with placeholders (a function's arguments) puts the
cursor on the first, selected. The signature of a call shows over it, its
current parameter underlined. Errors and warnings are underlined in red and
yellow, marked in the minimap and the scrollbar, counted in the status
bar, and listed in the Problems view: `↑` `↓` choose, `Enter` opens one
(`Space`: and stays), `Esc` goes back to the editor. Typing filters it
(`Ctrl+F` goes into the filter box in its header): problems with each
word in their message, source, code or file, `!word` those without it;
`Esc` clears the filter. `Alt+E`, `Alt+W` and `Alt+I` (or a click on the
counts beside the box) show or hide the errors, warnings and infos, kept
with the session. `Ctrl+C`
copies the selected problem's message; `Shift+F10`, the Menu key or a right
click opens its menu (Go to Problem, Copy Message). Settings:
`editor.formatOnSave` (off) formats on `Ctrl+S`, `editor.quickSuggestions`
(on) suggests as you type.

The server's symbols carry the breadcrumbs on past the file, into the
symbols the cursor is in; a click on one goes there. The Outline view (its
icon in the activity bar, or `View: Show Outline`) lists them as a tree,
the one the cursor is in selected: `↑` `↓` choose, `Enter` goes to one
(`Space`: and stays), `Esc` goes back to the editor. Its header's `◎`
turns following the cursor off and on (`Outline: Follow Cursor`), and
`⇅` sorts each level by position, name or category (`Outline: Sort By:
Position`, `Name`, `Category`); both are kept with the session.

The Bookmarks view (its icon in the activity bar, its badge the number of
bookmarks, or `View: Show Bookmarks`) lists every file with bookmarks and
how many, and under each its bookmarks' line numbers and text, the one at
the cursor selected: `↑` `↓` choose, `Enter` goes to one (`Space`: and
stays, `Ctrl+Enter`: in the group beside), `Delete` removes it, or a
file's all, `Ctrl+C` copies its location (`path:line`), `Shift+F10` or
`Menu` opens its menu (also a right click): Go to Bookmark, Open to the
Side, Copy Location, Remove Bookmark (on a file, Remove Bookmarks in
File) and Clear Bookmarks from All Files, `Esc` goes back to the
editor. The status bar shows `◆ 2/5` while there are any, the file's
bookmarks of all; a click opens the view.

## 🐞 Run and Debug

| Key | Action |
|-----|--------|
| `↑` / `↓` / `PageUp` / `PageDown` / `Home` / `End` | Move through the rows |
| `Enter` | Launch the configuration, choose the frame (opening it; another thread's: that thread is stepped from then), show another thread's frames, go to the breakpoint, or fold the section |
| `Space` | Turn the breakpoint, or the exception to stop on (Rust: on panic...), off or on; elsewhere as `Enter`, staying in the view |
| `←` / `→` | Fold / unfold the section on its header, a variable's (or watch's) fields, or another thread's frames |
| `Insert` | Add a watch expression (`Debug: Add to Watch` takes the editor's selection or word) |
| `F2` | Set the variable's value (`Debug: Set Value`; a watch's from its menu), or edit the watch expression |
| `Ctrl+C` | Copy the variable's or watch's value |
| `Delete` | Remove the breakpoint or the watch expression |
| `Shift+F10` | The breakpoint's menu |
| `Esc` | Back to the editor |

## 🐞 Debug Console

| Key | Action |
|-----|--------|
| `Enter` | Evaluate what is typed in the paused frame (gdb: a gdb command; `p x * 2` evaluates) |
| `↑` / `↓` | Go through what was typed |
| `Tab` | Complete what is typed: one way is put in, several are listed |
| `PageUp` / `PageDown` | Scroll the output (the wheel too) |
| `Ctrl+Home` / `Ctrl+End` | To the first / the last lines |
| `Ctrl+L` | Clear the output |
| `Esc` | Back to the editor |

## 🖥️ Terminal

The panel below the editors runs your shell (`$SHELL`, or `%COMSPEC%` on
Windows) in the workspace folder. Keys go to the shell, but for these, which
the workbench keeps as VS Code does:

| Key | Action |
|-----|--------|
| ``Ctrl+` `` | Hide the panel, back to the editor |
| ``Ctrl+Shift+` `` / ``Ctrl+Alt+` `` | Another terminal |
| `Ctrl+Q` / `Ctrl+P` / `Ctrl+Shift+P` / `F1` / `Ctrl+B` | As everywhere |
| `Ctrl+1`...`Ctrl+3` | That editor group (*kitty*) |

The header's PROBLEMS and TERMINAL switch the panel's view; the tabs after
them switch shells, and its buttons start one, kill the active one,
maximize the panel over the editors (View: Toggle Maximized Panel; the same
button, or moving to an editor, restores it) and close the panel. The wheel scrolls back through 5000 lines; typing comes
back to the bottom. A shell that exits closes its tab, and the last one the
panel.

## 🖱️ Mouse

| Where | Action |
|-------|--------|
| Activity bar | Show that view (anywhere in its slot); click the shown one to hide the sidebar; rest on an icon for its name (Source Control's: and its pending changes), its slot boxed in the border color under the mouse |
| Gutter chevron | Rest on it for Fold or Unfold and the lines it hides |
| Any button | (Unless `vcrust.workbenchHovers` is off, as every hover but the text's; `editor.hover.enabled` is the text's; `workbench.hover.delay` and `editor.hover.delay`, 500 ms each, how long to rest) Rest on it for what it does and its key, as `Stage Changes (+)` or `Match Case (Alt+C)`; a merge conflict's actions too, whole when shortened |
| Status bar item | Rest on it for what it shows in full and what a click does: the branch and its upstream, the commits to pull and push, the problems counted, the unsaved changes behind `● REC`, a language server's whole progress |
| Gear (bottom of the activity bar, anywhere in its slot) | The Manage menu: Command Palette, Settings, Keyboard Shortcuts, Snippets, Themes, Minimap and Inline Blame (checked while on; a pick turns it off or on, as `editor.minimap.enabled` and `git.blame.editorDecoration.enabled`), Settings (JSON), Keyboard Shortcuts (JSON), About; `↑` `↓` and `Enter`, or click one; `Esc` or a click elsewhere closes it |
| Explorer / Source Control | Click a file to open it, a folder or a Source Control heading to open or close it; rest on one for its path and its change in words (`Modified`, `Untracked`, `Conflict`...), a folder for how many changed files it holds, an ignored entry for that git ignores it, a stash for its whole message, name and files; in the Outline, a symbol for its kind, lines and detail |
| Explorer | Drag an entry onto a folder to move it there, once confirmed (`explorer.confirmDragAndDrop`); right click one for its menu; the header's buttons: new file, new folder, collapse |
| Search | Click an input or a toggle; a match to open it, a file to fold it; rest on a match for its whole line and place, on a file for its count; the title's buttons search again, clear the results and collapse (or expand) every file; the chevron shows or hides the replace input, the button at its right replaces all, and the selected row's button replaces its match or its file's |
| Sidebar's right edge | Drag to resize |
| Line above the Graph | Drag up or down to share Source Control between the changes and the Graph; each keeps a row |
| Panel's top edge | Drag the header's free space (not its labels, tabs or buttons) up or down to resize the panel; the editor keeps at least six rows and the panel its header and five |
| Tab | Click to switch, `×` or middle-click to close; drag it along the bar to reorder, onto another group's tabs or text to move it there (a group left empty closes), or onto a quarter at an editor's edge to split it off on that side (above or below only across a single group, as groups share one direction); a bar marks where it goes, the group or half it takes is tinted; rest on it for its full path; the wheel (sideways too) over the tabs scrolls them, a tab a step, until another tab is active; with more tabs than fit, `‹` and `›` at the bar's ends (bright where tabs are out of sight) scroll a tab a click; right click for its menu: Close, Close Others, Close to the Right, Close Saved, Close All, Split Right, Split Left, Split Down and Split Up (only the way groups already go, as they share one direction; none at four groups or for Settings), Move to Next Group, Move to Previous Group and Move into New Group (where there is one, or room for one and other tabs left), Open Preview to the Side (a Markdown file), Keep Open, Copy Path, Copy Relative Path, Reveal in Explorer View, View File History |
| `←` `→` (right of the tabs) | Go back / forward through where the cursor has been, in that group; dim with nowhere to go. A very narrow group has none |
| Split button (right of the tabs) | Split that group's file into a new group to the right |
| Preview button (left of it, on a Markdown file) | Open the file's preview beside it; on a preview, back to the file |
| Editor group | Click to focus it; the wheel scrolls the group under the mouse |
| Breadcrumb | Click to find that folder or file in the explorer, a symbol to go to it; rest on a folder or file for its full path |
| Outline | Click a symbol to go to it |
| Bookmarks | Click a bookmark to go to it, a file for its first; right-click for its menu |
| Gutter chevron | Fold or unfold the region starting on that line |
| Gutter, left of the number | Click to set a breakpoint on that line (the mouse over it shows a faint one), again to remove it; right click for its menu: add a conditional breakpoint or logpoint, or on one remove, disable, or edit its condition, hit count or log message; rest on it for what is set |
| Gutter marker | Rest on it for the commit the line was in, its author and message; click to peek at the change (again, or `Esc`, closes it). The peek's buttons stage or revert that change, and go to the previous and next one |
| Definition / references peek | Click a listed target to show it, double-click it or click the code to go there; the title's `↑` `↓` pick, `×` closes, the wheel goes through them; a click elsewhere closes it |
| Source Control | The title's buttons: commit, refresh (`Git: Refresh`), and `⋯` for Pull, Push, Fetch, Sync, Checkout to, Create Branch, Publish Branch and the stash commands; the message box to type in, the Commit button (Sync Changes or Publish Branch when there is nothing to commit); a section's buttons discard, stage or unstage all of it, the selected file's that file |
| Graph | Click a commit to list its files (again: fold them), a file to open what the commit did to it; rest on a commit for all of it; the heading folds it (kept with the session), its `↻` reads it again, and (in a sidebar wide enough) its `⇩` `↓` `↑` fetch, pull and push |
| Link (a URL in the editor, a preview or a hover) | `Ctrl`+click opens it with the system's handler (with `Ctrl` held, the mouse over it underlines it); in a Markdown preview a click does, a relative link opening its file in VCRust; the terminal's own link click works too (kitty: `Ctrl+Shift`+click) |
| Editor | Click to place the cursor, drag or `Shift`+click to select; double-click a word, triple-click a line; `Alt`+click to add a cursor (again on one: remove it); `Shift`+`Alt`+drag (or click) a column selection from the cursor, or drag with the middle button one from where it is pressed (kitty keeps `Shift` with the mouse for its own selection: use the middle button, or `terminal_select_modifiers` another modifier); `Ctrl`+click a symbol to go to its definition (a link: opens it); rest on text for its problem, type and docs; right click for its menu (Go to Definition, Go to References, Rename Symbol, Quick Fix, Format Document, Cut, Copy, Paste, Command Palette), the cursor going there unless text is selected; `Shift+F10` or the Menu key opens it under the cursor |
| Problems view | Click a problem to open it; rest on one for its whole message, source, code and place; right click for its menu: Go to Problem, Copy Message |
| Status bar `⊗ 1 ⚠ 2` | The errors and warnings: show or hide the Problems view |
| Minimap | Click to jump there, drag the slider to scroll (`View: Toggle Minimap` in the palette hides or shows it) |
| Quick Open | Click a file to open it, wheel to scroll |
| Find widget | The chevron shows or hides replace; click the toggles, `↑` `↓`, `×`, replace and replace all |
| Wheel | Scroll the sidebar or the editor, wherever the mouse is |
| Sideways wheel, or `Shift`+wheel | Scroll the editor or a diff sideways, as far as the widest line in view goes; the cursor stays where it is (nothing to scroll with word wrap) |
| Status bar sync item | `⟳ 2↓ 1↑` beside the branch: the commits to pull from its upstream and to push; click to sync (pull, then push), after saying what it will do (`git.confirmSync`) |
| Status bar `☁ Publish` | A branch with no upstream, in a repository with a remote: click to push it there and track it |
| Status bar branch | The branch picker: pick a branch to check out (a remote one through a new local branch tracking it), or type a new branch's name and `Enter` to create it there; `Git: Checkout to...` and `Git: Create Branch...` in the palette too |
| Status bar `LF` / `CRLF` | Convert the file to the other line ending |
| Status bar `Spaces: 4` / `Tab Size: 4` | Indent Using Spaces or Tabs (this file), Change Tab Display Size (`editor.tabSize`, every file), Convert Indentation to Spaces or Tabs (one undo step) |
| Status bar language | Change Language Mode (`Ctrl+K M`): the file highlighted, commented and given snippets as another language; its language server stays its file type's |
| Status bar encoding | Reopen or save the file in another encoding |
| Status bar `Ln 3, Col 7` | Go to Line |
| Status bar bell | Notifications: the last 50 status bar messages, newest first, with how long ago; type to filter, `Enter` copies one, the last row clears them all (also `Notifications: Show Notifications` / `Clear All Notifications` in the palette). A count beside the bell gives those that came on their own (a git operation's result or hook output, a language server's failure) and have left the status bar since the list was last opened |
| Toast (bottom right) | Dismisses it; the bell keeps it (`vcrust.toasts` turns toasts off) |
| Status bar hint | three keys, drawn anew each run (`Ctrl+P open file`, `Alt+Z word wrap`...): a click runs one, but quit; `vcrust.keyHints` hides them |
