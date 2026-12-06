//! Preferences: Color Theme (Ctrl+K Ctrl+T), as VS Code's: the themes in
//! Quick Open, each shown as it is chosen. Enter keeps it (in
//! settings.json, as `workbench.colorTheme`); Esc goes back.

use serde_json::Value;

use super::App;
use crate::{
    quick::{Item, QuickOpen, Target},
    theme,
};

/// The picker's title, which tells it from other lists.
const TITLE: &str = "Select Color Theme";

impl App {
    /// Opens the picker on the theme in force.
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
        // Opened again over itself: still back to the first one.
        self.theme_preview.get_or_insert(theme::index());
    }

    /// After every event: the theme chosen in the picker is shown; the
    /// picker gone other than by Enter, the theme before is again.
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

    /// Enter on a theme: it stays, written to settings.json.
    pub(super) fn keep_theme(&mut self, index: usize) {
        self.theme_preview = None;
        theme::set(index);
        self.set_setting(
            "workbench.colorTheme",
            Some(Value::from(theme::NAMES[index])),
        );
    }
}
