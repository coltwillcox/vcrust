//! Icons. Nerd Font glyphs by default; `VCRUST_ICONS=plain` for terminals
//! without one.

use std::env;

use ratatui::style::Color;

use crate::{find::Button, theme};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IconSet {
    Nerd,
    Plain,
}

/// A glyph and its color.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Icon {
    pub glyph: &'static str,
    pub color: Color,
}

const fn icon(glyph: &'static str, color: Color) -> Icon {
    Icon { glyph, color }
}

/// A file type color, darkened on light themes.
fn rgb(hex: u32) -> Color {
    theme::readable(Color::Rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8))
}

impl IconSet {
    pub fn from_env() -> Self {
        match env::var("VCRUST_ICONS").as_deref() {
            Ok("plain") => Self::Plain,
            _ => Self::Nerd,
        }
    }

    /// Folder expand arrow.
    pub fn chevron(self, expanded: bool) -> &'static str {
        match (self, expanded) {
            (Self::Nerd, true) => "\u{eab4}",  // cod-chevron_down
            (Self::Nerd, false) => "\u{eab6}", // cod-chevron_right
            (Self::Plain, true) => "▾",
            (Self::Plain, false) => "▸",
        }
    }

    /// A bookmarked line's mark in the gutter.
    pub fn bookmark(self) -> &'static str {
        match self {
            Self::Nerd => "\u{eaa5}", // cod-bookmark
            Self::Plain => "◆",
        }
    }

    /// A breakpoint's mark in the gutter: plain, conditional or a logpoint.
    pub fn breakpoint(self, b: &crate::editor::Breakpoint) -> &'static str {
        match (self, b.is_logpoint(), b.is_conditional()) {
            (Self::Nerd, true, _) => "\u{eaab}", // cod-debug-breakpoint-log
            (Self::Nerd, _, true) => "\u{eaa7}", // cod-debug-breakpoint-conditional
            (Self::Nerd, ..) => "\u{ea71}",      // cod-circle-filled
            (Self::Plain, true, _) => "◈",
            (Self::Plain, _, true) => "◉",
            (Self::Plain, ..) => "●",
        }
    }

    pub fn folder(self, expanded: bool) -> Option<Icon> {
        let glyph = match (self, expanded) {
            (Self::Plain, _) => return None,
            (Self::Nerd, true) => "\u{f07c}",  // fa-folder_open
            (Self::Nerd, false) => "\u{f07b}", // fa-folder
        };
        Some(icon(glyph, theme::palette().highlight))
    }

    pub fn file(self, name: &str) -> Option<Icon> {
        if self == Self::Plain {
            return None;
        }
        let lower = name.to_lowercase();
        let extension = lower.rsplit_once('.').map_or("", |(_, ext)| ext);
        Some(match (lower.as_str(), extension) {
            (".gitignore" | ".gitattributes" | ".gitmodules", _) => icon("\u{e702}", rgb(0xf14e32)), // dev-git
            ("license" | "license.md" | "license.txt", _) => {
                icon("\u{f0a3}", theme::palette().emphasis)
            } // fa-certificate
            ("dockerfile", _) => icon("\u{e7b0}", rgb(0x2496ed)), // dev-docker
            (_, "rs") => icon("\u{e7a8}", rgb(0xdea584)),         // dev-rust
            (_, "blood") => icon("\u{f043}", rgb(0xd7263d)),      // fa-tint
            (_, "toml" | "yaml" | "yml" | "ini" | "cfg" | "conf") => {
                icon("\u{e615}", rgb(0x9aa5b1))
            } // seti-config
            (_, "json") => icon("\u{e60b}", rgb(0xcbcb41)),       // seti-json
            (_, "md") => icon("\u{e73e}", rgb(0x519aba)),         // dev-markdown
            (_, "lock") => icon("\u{f023}", rgb(0x8c8c8c)),       // fa-lock
            (_, "py") => icon("\u{e73c}", rgb(0xffbc03)),         // dev-python
            (_, "go") => icon("\u{e724}", rgb(0x00add8)),         // dev-go
            (_, "js" | "mjs" | "cjs") => icon("\u{e74e}", rgb(0xf1e05a)), // dev-javascript
            (_, "html" | "htm") => icon("\u{e736}", rgb(0xe34c26)), // dev-html5
            (_, "css" | "scss") => icon("\u{e749}", rgb(0x42a5f5)), // dev-css3
            (_, "sh" | "bash" | "zsh" | "fish" | "ps1") => icon("\u{e795}", rgb(0x89e051)), // dev-terminal
            (_, "png" | "jpg" | "jpeg" | "gif" | "svg" | "webp" | "ico") => {
                icon("\u{f1c5}", rgb(0xa074c4)) // fa-file_image_o
            }
            (_, "zip" | "tar" | "gz" | "xz" | "7z") => icon("\u{f1c6}", rgb(0xeca517)), // fa-file_archive_o
            (_, "pdf") => icon("\u{f1c1}", rgb(0xf40f02)), // fa-file_pdf_o
            (_, "c" | "h" | "cpp" | "hpp" | "ts" | "tsx" | "java" | "kt") => {
                icon("\u{f121}", theme::palette().info) // fa-code
            }
            _ => icon("\u{f15b}", theme::palette().fg), // fa-file
        })
    }

    /// Before the branch in the status bar.
    /// The status bar's notifications bell, plain or with unread ones.
    pub fn bell(self, unread: bool) -> &'static str {
        match (self, unread) {
            (Self::Nerd, false) => "\u{eaa2}", // cod-bell
            (Self::Nerd, true) => "\u{eb9a}",  // cod-bell-dot
            (Self::Plain, _) => "\u{266a}",    // eighth note: a chime
        }
    }

    pub fn branch(self) -> &'static str {
        match self {
            Self::Nerd => "\u{e0a0}",  // pl-branch
            Self::Plain => "\u{2387}", // alternative key symbol
        }
    }

    /// Find widget buttons (plain: letters and arrows).
    pub fn find_button(self, button: Button) -> &'static str {
        match (self, button) {
            (_, Button::FindInput | Button::ReplaceInput) => "",
            (_, Button::ToggleReplace) => "",
            (Self::Nerd, Button::Case) => "\u{eab1}", // cod-case_sensitive
            (Self::Nerd, Button::Word) => "\u{eb7e}", // cod-whole_word
            (Self::Nerd, Button::Regex) => "\u{eb38}", // cod-regex
            (Self::Nerd, Button::Previous) => "\u{eaa1}", // cod-arrow_up
            (Self::Nerd, Button::Next) => "\u{ea9a}", // cod-arrow_down
            (Self::Nerd, Button::Close) => "\u{ea76}", // cod-close
            (Self::Nerd, Button::ReplaceOne) => "\u{eb3d}", // cod-replace
            (Self::Nerd, Button::ReplaceAll) => "\u{eb3c}", // cod-replace_all
            (Self::Plain, Button::Case) => "Aa",
            (Self::Plain, Button::Word) => "ab",
            (Self::Plain, Button::Regex) => ".*",
            (Self::Plain, Button::Previous) => "↑",
            (Self::Plain, Button::Next) => "↓",
            (Self::Plain, Button::Close) => "×",
            (Self::Plain, Button::ReplaceOne) => "R1",
            (Self::Plain, Button::ReplaceAll) => "RA",
        }
    }

    /// Terminal panel header buttons.
    pub fn panel_button(self, button: crate::app::PanelButton) -> &'static str {
        use crate::app::PanelButton;
        match (self, button) {
            (Self::Nerd, PanelButton::New) => "\u{ea60}", // cod-add
            (Self::Nerd, PanelButton::Kill) => "\u{ea81}", // cod-trash
            (Self::Nerd, PanelButton::Close) => "\u{ea76}", // cod-close
            (Self::Nerd, PanelButton::Maximize) => "\u{eab7}", // cod-chevron-up
            (Self::Nerd, PanelButton::Restore) => "\u{eab4}", // cod-chevron-down
            (Self::Plain, PanelButton::Maximize) => "▴",
            (Self::Plain, PanelButton::Restore) => "▾",
            (Self::Plain, PanelButton::New) => "+",
            (Self::Plain, PanelButton::Kill) => "kill",
            (Self::Plain, PanelButton::Close) => "×",
            // Problems: severity icons; the filter is a box.
            (Self::Nerd, PanelButton::Severity(0)) => "\u{ea87}", // cod-error
            (Self::Nerd, PanelButton::Severity(1)) => "\u{ea6c}", // cod-warning
            (Self::Nerd, PanelButton::Severity(_)) => "\u{ea74}", // cod-info
            (Self::Plain, PanelButton::Severity(0)) => "⊗",
            (Self::Plain, PanelButton::Severity(1)) => "⚠",
            (Self::Plain, PanelButton::Severity(_)) => "ⓘ",
            (_, PanelButton::Filter) => "",
        }
    }

    /// Diff tab buttons.
    pub fn diff_button(self, button: crate::app::DiffButton) -> &'static str {
        use crate::app::DiffButton;
        match (self, button) {
            (Self::Nerd, DiffButton::OpenFile) => "\u{ea94}", // cod-go_to_file
            (Self::Nerd, DiffButton::ToggleInline) => "\u{eae1}", // cod-diff
            (Self::Plain, DiffButton::OpenFile) => "open",
            (Self::Plain, DiffButton::ToggleInline) => "+-",
            (Self::Nerd, DiffButton::History) => "\u{ea82}", // cod-history
            (Self::Plain, DiffButton::History) => "⟲",
            (Self::Nerd, DiffButton::NextChange) => "\u{ea9a}", // cod-arrow_down
            (Self::Nerd, DiffButton::PreviousChange) => "\u{eaa1}", // cod-arrow_up
            (Self::Plain, DiffButton::NextChange) => "↓",
            (Self::Plain, DiffButton::PreviousChange) => "↑",
            (Self::Nerd, DiffButton::Preview) => "\u{eb2f}", // cod-open_preview
            (Self::Plain, DiffButton::Preview) => "md",
            (Self::Nerd, DiffButton::PreviewSource) => "\u{ea94}", // cod-go_to_file
            (Self::Plain, DiffButton::PreviewSource) => "open",
        }
    }

    /// Graph refresh button.
    pub fn refresh(self) -> &'static str {
        match self {
            Self::Nerd => "\u{eb37}",  // cod-refresh
            Self::Plain => "\u{21bb}", // clockwise open circle arrow
        }
    }

    /// Graph remote actions.
    pub fn remote(self, action: Remote) -> &'static str {
        match (self, action) {
            (Self::Nerd, Remote::Fetch) => "\u{ec1d}", // cod-repo-fetch
            (Self::Nerd, Remote::Pull) => "\u{eb40}",  // cod-repo-pull
            (Self::Nerd, Remote::Push) => "\u{eb41}",  // cod-repo-push
            (Self::Plain, Remote::Fetch) => "⇩",
            (Self::Plain, Remote::Pull) => "↓",
            (Self::Plain, Remote::Push) => "↑",
        }
    }

    /// Search view buttons (`expand`: when all collapsed).
    pub fn search_action(self, action: crate::search::Action, expand: bool) -> &'static str {
        use crate::search::Action;
        match (self, action) {
            (_, Action::Refresh) => self.refresh(),
            (Self::Nerd, Action::Clear) => "\u{eabf}", // cod-clear_all
            (Self::Nerd, Action::CollapseAll) if expand => "\u{eb95}", // cod-expand_all
            (Self::Nerd, Action::CollapseAll) => "\u{eac5}", // cod-collapse_all
            (Self::Plain, Action::Clear) => "×",
            (Self::Plain, Action::CollapseAll) if expand => "++",
            (Self::Plain, Action::CollapseAll) => "--",
        }
    }

    /// Beside a line with code actions.
    pub fn lightbulb(self) -> &'static str {
        match self {
            Self::Nerd => "\u{ea61}", // cod-lightbulb
            Self::Plain => "*",
        }
    }

    /// `⋯`: more actions.
    pub fn more(self) -> &'static str {
        match self {
            Self::Nerd => "\u{ea7c}", // cod-ellipsis
            Self::Plain => "⋯",
        }
    }

    /// Graph label: branch, remote branch or tag.
    pub fn git_ref(self, kind: crate::git::RefKind) -> &'static str {
        use crate::git::RefKind;
        match (self, kind) {
            (_, RefKind::Head | RefKind::Branch) => self.branch(),
            (Self::Nerd, RefKind::Remote) => "\u{ebaa}", // cod-cloud
            (Self::Nerd, RefKind::Tag) => "\u{ea66}",    // cod-tag
            (Self::Plain, RefKind::Remote) => "\u{2601}", // cloud
            (Self::Plain, RefKind::Tag) => "#",
        }
    }

    /// The sync item beside the branch.
    pub fn sync(self) -> &'static str {
        match self {
            Self::Nerd => "\u{ea77}",  // cod-sync
            Self::Plain => "\u{27f3}", // clockwise gapped circle arrow
        }
    }

    /// Publish a branch.
    pub fn cloud(self) -> &'static str {
        match self {
            Self::Nerd => "\u{eb40}",  // cod-cloud-upload
            Self::Plain => "\u{2601}", // cloud
        }
    }

    /// Source Control actions.
    pub fn git(self, action: GitAction) -> &'static str {
        match (self, action) {
            (Self::Nerd, GitAction::Stage) => "\u{ea60}", // cod-add
            (Self::Nerd, GitAction::Unstage) => "\u{eb3b}", // cod-remove
            (Self::Nerd, GitAction::Discard) => "\u{eae2}", // cod-discard
            (Self::Nerd, GitAction::Commit) => "\u{eab2}", // cod-check
            (Self::Plain, GitAction::Stage) => "+",
            (Self::Plain, GitAction::Unstage) => "-",
            (Self::Plain, GitAction::Discard) => "↶",
            (Self::Plain, GitAction::Commit) => "✓",
            (Self::Nerd, GitAction::Apply) => "\u{eab2}", // cod-check
            (Self::Nerd, GitAction::Pop) => "\u{eaa1}",   // cod-arrow-up
            (Self::Nerd, GitAction::Drop) => "\u{ea81}",  // cod-trash
            (Self::Plain, GitAction::Apply) => "✓",
            (Self::Plain, GitAction::Pop) => "↑",
            (Self::Plain, GitAction::Drop) => "×",
            (Self::Nerd, GitAction::Stash) => "\u{ea98}", // cod-archive
            (Self::Plain, GitAction::Stash) => "⇣",
        }
    }

    /// Back and forward, at the right of the tabs.
    pub fn nav_arrow(self, forward: bool) -> &'static str {
        match (self, forward) {
            (Self::Nerd, false) => "\u{ea9b}", // cod-arrow_left
            (Self::Nerd, true) => "\u{ea9c}",  // cod-arrow_right
            (Self::Plain, false) => "←",
            (Self::Plain, true) => "→",
        }
    }

    pub fn split(self) -> &'static str {
        match self {
            Self::Nerd => "\u{eb56}", // cod-split_horizontal
            Self::Plain => "|",
        }
    }

    /// Explorer header buttons.
    pub fn explorer_action(self, action: crate::explorer::Action) -> &'static str {
        use crate::explorer::Action;
        match (self, action) {
            (Self::Nerd, Action::NewFile) => "\u{ea7f}", // cod-new_file
            (Self::Nerd, Action::NewFolder) => "\u{ea80}", // cod-new_folder
            (Self::Nerd, Action::CollapseAll) => "\u{eac5}", // cod-collapse_all
            (Self::Plain, Action::NewFile) => "+F",
            (Self::Plain, Action::NewFolder) => "+D",
            (Self::Plain, Action::CollapseAll) => "--",
        }
    }

    pub fn activity(self, activity: Activity) -> &'static str {
        match (self, activity) {
            (Self::Nerd, Activity::Explorer) => "\u{eaf0}", // cod-files
            (Self::Nerd, Activity::Search) => "\u{ea6d}",   // cod-search
            (Self::Nerd, Activity::SourceControl) => "\u{ea68}", // cod-source_control
            (Self::Nerd, Activity::Outline) => "\u{eb86}",  // cod-list-tree
            (Self::Plain, Activity::Explorer) => "E",
            (Self::Plain, Activity::Search) => "S",
            (Self::Plain, Activity::SourceControl) => "G",
            (Self::Plain, Activity::Outline) => "O",
            (Self::Nerd, Activity::Bookmarks) => "\u{eaa5}", // cod-bookmark
            (Self::Plain, Activity::Bookmarks) => "B",
            (Self::Nerd, Activity::Run) => "\u{eb91}", // cod-debug-alt
            (Self::Plain, Activity::Run) => "D",
        }
    }

    /// Settings tab gear, with Nerd Font.
    pub fn settings_tab(self) -> Option<&'static str> {
        (self == Self::Nerd).then(|| self.manage())
    }

    /// The Run and Debug view's toolbar.
    pub fn debug_button(self, button: crate::app::DebugButton) -> &'static str {
        use crate::app::DebugButton as B;
        match (self, button) {
            (Self::Nerd, B::Start) => "\u{ead3}",    // cod-debug-start
            (Self::Nerd, B::Continue) => "\u{eacf}", // cod-debug-continue
            (Self::Nerd, B::Pause) => "\u{ead1}",    // cod-debug-pause
            (Self::Nerd, B::StepOver) => "\u{ead6}", // cod-debug-step-over
            (Self::Nerd, B::StepInto) => "\u{ead4}", // cod-debug-step-into
            (Self::Nerd, B::StepOut) => "\u{ead5}",  // cod-debug-step-out
            (Self::Nerd, B::Restart) => "\u{ead2}",  // cod-debug-restart
            (Self::Nerd, B::Stop) => "\u{ead7}",     // cod-debug-stop
            (Self::Plain, B::Start | B::Continue) => ">",
            (Self::Plain, B::Pause) => "||",
            (Self::Plain, B::StepOver) => "~",
            (Self::Plain, B::StepInto) => "v",
            (Self::Plain, B::StepOut) => "^",
            (Self::Plain, B::Restart) => "@",
            (Self::Plain, B::Stop) => "x",
        }
    }

    /// Activity bar gear.
    pub fn manage(self) -> &'static str {
        match self {
            Self::Nerd => "\u{eb51}", // cod-settings_gear
            Self::Plain => "M",
        }
    }
}

/// Source Control button actions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GitAction {
    Stage,
    Unstage,
    Discard,
    Commit,
    /// Stash actions.
    Apply,
    Pop,
    Drop,
    /// Stash the changes.
    Stash,
}

/// Graph remote actions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Remote {
    Fetch,
    Pull,
    Push,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Activity {
    Explorer,
    Search,
    SourceControl,
    /// The debugger's: call stack and breakpoints.
    Run,
    /// Active file's symbols.
    Outline,
    /// Every bookmark, by file.
    Bookmarks,
}

impl Activity {
    pub const ALL: [Self; 6] = [
        Self::Explorer,
        Self::Search,
        Self::SourceControl,
        Self::Run,
        Self::Outline,
        Self::Bookmarks,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::Explorer => "Explorer",
            Self::Search => "Search",
            Self::SourceControl => "Source Control",
            Self::Run => "Run and Debug",
            Self::Outline => "Outline",
            Self::Bookmarks => "Bookmarks",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_icons_by_name_and_extension() {
        let set = IconSet::Nerd;
        assert_eq!(set.file("main.rs").unwrap().glyph, "\u{e7a8}");
        assert_eq!(set.file("main.blood").unwrap().glyph, "\u{f043}");
        assert_eq!(set.file("Cargo.TOML").unwrap().glyph, "\u{e615}");
        assert_eq!(set.file("LICENSE").unwrap().glyph, "\u{f0a3}");
        assert_eq!(set.file(".gitignore").unwrap().glyph, "\u{e702}");
        assert_eq!(set.file("unknown").unwrap().glyph, "\u{f15b}");
        assert_eq!(IconSet::Plain.file("main.rs"), None);
        assert_eq!(IconSet::Plain.folder(true), None);
    }
}
