//! Tooltips: what a button does, and its key, as VS Code's hovers on its
//! icons say.

use ratatui::layout::{Position, Rect};

use super::{App, DiffButton, PanelButton, PeekButton, ScmButton};
use crate::{commands::Command, find::Button};

/// `title`, with `command`'s key after it when it has one.
fn with_key(title: &str, command: Command) -> String {
    with_label(title, &command.key_label())
}

/// `title (key)`; just `title` without a key.
fn with_label(title: &str, key: &str) -> String {
    if key.is_empty() {
        title.to_string()
    } else {
        format!("{title} ({key})")
    }
}

fn find_tip(button: Button) -> Option<String> {
    Some(match button {
        Button::FindInput | Button::ReplaceInput => return None,
        Button::ToggleReplace => with_label("Toggle Replace", "Ctrl+H"),
        Button::Case => with_label("Match Case", "Alt+C"),
        Button::Word => with_label("Match Whole Word", "Alt+W"),
        Button::Regex => with_label("Use Regular Expression", "Alt+R"),
        Button::Previous => with_label("Previous Match", "Shift+Enter"),
        Button::Next => with_label("Next Match", "Enter"),
        Button::Close => with_label("Close", "Escape"),
        Button::ReplaceOne => with_label("Replace", "Enter"),
        Button::ReplaceAll => with_label("Replace All", "Ctrl+Alt+Enter"),
    })
}

fn scm_tip(button: ScmButton) -> Option<String> {
    Some(match button {
        ScmButton::Input | ScmButton::GraphHeading => return None,
        ScmButton::Commit => with_key("Commit", Command::GitCommit),
        ScmButton::StageAll => "Stage All Changes".into(),
        ScmButton::StageAllMerge => "Stage All Merge Changes: mark them resolved".into(),
        ScmButton::UnstageAll => "Unstage All Changes".into(),
        ScmButton::DiscardAll => "Discard All Changes".into(),
        ScmButton::Stage(_) => with_label("Stage Changes", "+"),
        ScmButton::Unstage(_) => with_label("Unstage Changes", "-"),
        ScmButton::Discard(_) => with_label("Discard Changes", "Delete"),
        ScmButton::Stash => with_key("Stash", Command::GitStash),
        ScmButton::PopLatestStash => "Pop Latest Stash".into(),
        ScmButton::StashApply(_) => "Apply Stash".into(),
        ScmButton::StashPop(_) => "Pop Stash".into(),
        ScmButton::StashDrop(_) => with_label("Drop Stash", "Delete"),
        ScmButton::CommitMenu(..) => with_label("More Actions...", "Shift+F10"),
        ScmButton::GraphRefresh | ScmButton::Refresh => with_key("Refresh", Command::GitRefresh),
        ScmButton::GraphFetch => with_key("Fetch", Command::GitFetch),
        ScmButton::GraphPull => with_key("Pull", Command::GitPull),
        ScmButton::GraphPush => with_key("Push", Command::GitPush),
        ScmButton::More(..) => "More Actions...".into(),
    })
}

fn diff_tip(button: DiffButton) -> String {
    match button {
        DiffButton::OpenFile => with_key("Open File", Command::OpenFileOfDiff),
        DiffButton::ToggleInline => with_key("Toggle Inline View", Command::ToggleInlineDiff),
        DiffButton::History => with_key("View File History", Command::GitViewFileHistory),
        DiffButton::NextChange => with_key("Next Change", Command::NextChange),
        DiffButton::PreviousChange => with_key("Previous Change", Command::PreviousChange),
    }
}

fn panel_tip(button: PanelButton) -> Option<String> {
    Some(match button {
        PanelButton::New => with_key("New Terminal", Command::NewTerminal),
        PanelButton::Kill => with_key("Kill Terminal", Command::KillTerminal),
        PanelButton::Close => "Close Panel".into(),
        PanelButton::Filter => return None,
        PanelButton::Severity(0) => with_label("Show or Hide Errors", "Alt+E"),
        PanelButton::Severity(1) => with_label("Show or Hide Warnings", "Alt+W"),
        PanelButton::Severity(_) => with_label("Show or Hide Infos", "Alt+I"),
    })
}

fn peek_tip(button: PeekButton) -> String {
    match button {
        PeekButton::Stage => "Stage Change".into(),
        PeekButton::Revert => "Revert Change".into(),
        PeekButton::Previous => with_key("Previous Change", Command::PreviousChange),
        PeekButton::Next => with_key("Next Change", Command::NextChange),
        PeekButton::Close => with_label("Close", "Escape"),
    }
}

impl App {
    /// The button at `at` and its tooltip.
    pub(super) fn button_tip(&self, at: Position) -> Option<(Rect, String)> {
        let view = &self.view;
        let on = |rect: &Rect| rect.contains(at);
        // The find widget and the peek lie over the editor: first.
        if let Some(&(rect, button)) = view.find_hits.iter().find(|(r, _)| on(r)) {
            return find_tip(button).map(|tip| (rect, tip));
        }
        if let Some(&(rect, button)) = view.peek_buttons.iter().find(|(r, _)| on(r)) {
            return Some((rect, peek_tip(button)));
        }
        if let Some(&(rect, action)) = view.explorer_hits.iter().find(|(r, _)| on(r)) {
            use crate::explorer::Action;
            let tip = match action {
                Action::NewFile => "New File...".into(),
                Action::NewFolder => "New Folder...".into(),
                Action::CollapseAll => "Collapse Folders in Explorer".into(),
            };
            return Some((rect, tip));
        }
        if let Some(&(rect, follow)) = view.outline_hits.iter().find(|(r, _)| on(r)) {
            let tip = if follow {
                "Follow Cursor"
            } else {
                "Sort By..."
            };
            return Some((rect, tip.into()));
        }
        if let Some(&(rect, action)) = view.search_actions.iter().find(|(r, _)| on(r)) {
            use crate::search::Action;
            let tip = match action {
                Action::Refresh => "Refresh".into(),
                Action::Clear => "Clear Search Results".into(),
                Action::CollapseAll if self.search.all_collapsed() => "Expand All".into(),
                Action::CollapseAll => "Collapse All".into(),
            };
            return Some((rect, tip));
        }
        if let Some(&(rect, button)) = view.search_hits.iter().find(|(r, _)| on(r)) {
            return find_tip(button).map(|tip| (rect, tip));
        }
        if let Some(&(rect, button)) = view.scm_hits.iter().find(|(r, _)| on(r)) {
            return scm_tip(button).map(|tip| (rect, tip));
        }
        if let Some(&(rect, _)) = view.split_buttons.iter().find(|(r, _)| on(r)) {
            return Some((rect, with_key("Split Editor Right", Command::SplitEditor)));
        }
        if let Some(&(rect, _, button)) = view.diff_buttons.iter().find(|(r, ..)| on(r)) {
            return Some((rect, diff_tip(button)));
        }
        for bar in &view.tab_bars {
            if let Some((left, right)) = bar.arrows {
                if on(&left) {
                    return Some((left, "Scroll Tabs Left".into()));
                }
                if on(&right) {
                    return Some((right, "Scroll Tabs Right".into()));
                }
            }
        }
        if let Some(&(rect, button)) = view.panel_buttons.iter().find(|(r, _)| on(r)) {
            return panel_tip(button).map(|tip| (rect, tip));
        }
        None
    }
}
