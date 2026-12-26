//! Markdown preview tabs.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::{App, Focus, LinkTarget};

impl App {
    /// The link under `at` to follow: with Ctrl anywhere, without in a
    /// Markdown preview.
    pub(super) fn link_at(&self, at: ratatui::layout::Position, ctrl: bool) -> Option<LinkTarget> {
        self.view
            .links
            .iter()
            .find(|(rect, _, preview)| rect.contains(at) && (ctrl || *preview))
            .map(|(_, target, _)| target.clone())
    }

    /// The piece of a link under `at`.
    pub(super) fn link_rect_at(
        &self,
        at: ratatui::layout::Position,
    ) -> Option<ratatui::layout::Rect> {
        self.view
            .links
            .iter()
            .find(|(rect, ..)| rect.contains(at))
            .map(|(rect, ..)| *rect)
    }

    /// Opens a URL with the system's handler; a file in VCRust, previewed if
    /// Markdown, as a link from a preview leads.
    pub(super) fn follow_link(&mut self, target: LinkTarget) {
        match target {
            LinkTarget::Url(url) => {
                self.message = Some(match crate::opener::open(&url) {
                    Ok(()) => format!("Opening {url}"),
                    Err(err) => format!("Couldn't open {url}: {err}"),
                });
            }
            LinkTarget::File(path) if path.is_file() => {
                self.open_file(path, true);
                let markdown = self
                    .workspace
                    .active()
                    .is_some_and(|ed| ed.language() == "Markdown");
                if markdown && !self.workspace.markdown_active() {
                    self.open_markdown_preview(false);
                }
            }
            LinkTarget::Heading {
                group,
                line: Some(line),
                ..
            } => self.workspace.set_markdown_scroll(group, line),
            LinkTarget::Heading { anchor, .. } => {
                self.message = Some(format!("No heading #{anchor} in this document"));
            }
            LinkTarget::File(path) => {
                let name = self.relative(&path);
                self.message = Some(match path.is_dir() {
                    true => format!("{name} is a folder"),
                    false => format!("{name} doesn't exist"),
                });
            }
        }
    }

    /// Ctrl+Alt+V: previews the active Markdown file (`beside`: Ctrl+K V,
    /// in the next group); in a preview, back to its file.
    pub(super) fn open_markdown_preview(&mut self, beside: bool) {
        if self.workspace.markdown_active() {
            return self.close_markdown_preview();
        }
        let markdown = self
            .workspace
            .active()
            .is_some_and(|ed| ed.language() == "Markdown");
        if !markdown {
            self.message = Some("Open a Markdown file to preview it".into());
            return;
        }
        self.workspace.open_markdown(beside);
        self.focus = Focus::Editor;
    }

    /// From a preview back to its file, wherever it is shown.
    pub(super) fn close_markdown_preview(&mut self) {
        let group = self.workspace.focused_group();
        let doc = self
            .workspace
            .active_index()
            .and_then(|tab| self.workspace.tab_markdown(group, tab));
        if let Some(doc) = doc {
            self.workspace.activate_doc(doc);
        }
    }

    /// Keys in a preview: arrows, pages, Home and End scroll; Ctrl+Alt+V goes
    /// back to the file.
    pub(super) fn on_markdown_key(&mut self, key: KeyEvent) {
        let ctrl_alt = key
            .modifiers
            .contains(KeyModifiers::CONTROL | KeyModifiers::ALT);
        if ctrl_alt && matches!(key.code, KeyCode::Char('v' | 'V')) {
            return self.close_markdown_preview();
        }
        let group = self.workspace.focused_group();
        let Some(&(_, rows, lines)) = self.view.markdown_pages.iter().find(|p| p.0 == group) else {
            return;
        };
        let Some((_, scroll)) = self.workspace.group_markdown(group) else {
            return;
        };
        let page = rows.saturating_sub(1).max(1) as isize;
        let scroll = match key.code {
            KeyCode::Up => scroll.saturating_sub(1),
            KeyCode::Down => scroll + 1,
            KeyCode::PageUp => scroll.saturating_add_signed(-page),
            KeyCode::PageDown | KeyCode::Char(' ') => scroll.saturating_add_signed(page),
            KeyCode::Home => 0,
            KeyCode::End => lines,
            _ => return,
        };
        self.workspace
            .set_markdown_scroll(group, scroll.min(lines.saturating_sub(rows)));
    }
}
