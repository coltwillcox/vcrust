//! Color Theme picker (Ctrl+K Ctrl+T): previews each theme; Enter saves it to
//! `workbench.colorTheme`, Esc reverts.

use serde_json::Value;

use super::App;
use crate::{
    quick::{Item, QuickOpen, Target},
    theme,
};

/// Identifies the picker among Quick Open lists.
const TITLE: &str = "Select Color Theme";

impl App {
    /// Opens the picker on the current theme.
    pub(super) fn pick_theme(&mut self) {
        let items = theme::PALETTES
            .iter()
            .enumerate()
            .map(|(i, palette)| Item {
                label: palette.name.into(),
                label_hits: Vec::new(),
                description: if palette.light { "light" } else { "dark" }.into(),
                description_hits: Vec::new(),
                key: String::new(),
                target: Target::Theme(i),
            })
            .collect();
        let mut quick = QuickOpen::list(self.workspace.root(), TITLE, items);
        quick.selected = theme::index();
        self.prompt = None;
        self.quick = Some(quick);
        // Reopening still reverts to the original theme.
        self.theme_preview.get_or_insert(theme::index());
    }

    /// Called after every event: previews the selection, or reverts once the
    /// picker closes without Enter.
    pub(super) fn preview_theme(&mut self) {
        let Some(before) = self.theme_preview else {
            return;
        };
        let picker = self
            .quick
            .as_ref()
            .filter(|quick| quick.list_title() == Some(TITLE));
        match picker {
            Some(quick) => {
                if let Some(&Target::Theme(index)) = quick.selected_item().map(|item| &item.target)
                {
                    theme::set(index);
                }
            }
            None => {
                self.theme_preview = None;
                theme::set(before);
            }
        }
    }

    /// Enter: keeps the theme and saves it.
    pub(super) fn keep_theme(&mut self, index: usize) {
        self.theme_preview = None;
        theme::set(index);
        self.set_setting(
            "workbench.colorTheme",
            Some(Value::from(theme::NAMES[index])),
        );
    }
}
