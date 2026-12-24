//! A theme from a few base colors: [`scheme`] fills in every role.

use super::*;

/// A theme's base colors, expanded by [`scheme`]. `selection` is the visible
/// selection color.
pub(super) struct Scheme {
    pub(super) name: &'static str,
    pub(super) light: bool,
    pub(super) bg: u32,
    pub(super) surface: u32,
    pub(super) fg: u32,
    pub(super) border: u32,
    pub(super) accent: u32,
    pub(super) highlight: u32,
    pub(super) info: u32,
    pub(super) emphasis: u32,
    pub(super) muted: u32,
    pub(super) comment: u32,
    pub(super) keyword: u32,
    pub(super) function: u32,
    pub(super) constant: u32,
    pub(super) string: u32,
    pub(super) selection: u32,
    pub(super) red: u32,
    pub(super) green: u32,
    pub(super) yellow: u32,
    pub(super) blue: u32,
    pub(super) orange: u32,
    pub(super) purple: u32,
}

/// `over` at `alpha`/255 over `base`.
pub(super) const fn mix(base: u32, over: u32, alpha: u32) -> Color {
    const fn channel(base: u32, over: u32, alpha: u32, shift: u32) -> u32 {
        let (b, o) = ((base >> shift) & 0xff, (over >> shift) & 0xff);
        (b * (255 - alpha) + o * alpha + 127) / 255
    }
    rgb(channel(base, over, alpha, 16) << 16
        | channel(base, over, alpha, 8) << 8
        | channel(base, over, alpha, 0))
}

/// The color showing as `shown` at [`SELECTION_ALPHA`] over `base`, clamped.
pub(super) const fn unmix(base: u32, shown: u32) -> Color {
    const fn channel(base: u32, shown: u32, shift: u32) -> u32 {
        let (b, s) = (
            ((base >> shift) & 0xff) as i32,
            ((shown >> shift) & 0xff) as i32,
        );
        let c = b + (s - b) * 3;
        (if c < 0 {
            0
        } else if c > 255 {
            255
        } else {
            c
        }) as u32
    }
    rgb(channel(base, shown, 16) << 16 | channel(base, shown, 8) << 8 | channel(base, shown, 0))
}

/// Expands base colors into a palette: git, diff and diagnostics from reds,
/// greens and blues; guides, rulers and highlights from foreground over
/// background.
pub(super) const fn scheme(s: Scheme) -> Palette {
    Palette {
        name: s.name,
        light: s.light,
        bg: rgb(s.bg),
        surface: rgb(s.surface),
        glow: false,
        fg: rgb(s.fg),
        border: rgb(s.border),
        accent: rgb(s.accent),
        highlight: rgb(s.highlight),
        info: rgb(s.info),
        emphasis: rgb(s.emphasis),
        muted: rgb(s.muted),
        indent_guide: mix(s.bg, s.fg, 0x50),
        git_modified: rgb(s.yellow),
        git_added: rgb(s.green),
        git_deleted: rgb(s.red),
        git_untracked: rgb(s.green),
        git_conflict: rgb(s.orange),
        diff_inserted: mix(s.bg, s.green, 0x30),
        diff_removed: mix(s.bg, s.red, 0x30),
        diff_filler: mix(s.bg, s.border, 0x60),
        gutter_added: rgb(s.green),
        gutter_modified: rgb(s.blue),
        gutter_deleted: rgb(s.red),
        comment: rgb(s.comment),
        keyword: rgb(s.keyword),
        function: rgb(s.function),
        constant: rgb(s.constant),
        string: rgb(s.string),
        quiet: rgb(s.muted),
        invalid_bg: rgb(s.red),
        brackets: [rgb(s.yellow), rgb(s.purple), rgb(s.blue)],
        bracket_unexpected: rgb(s.red),
        selection: unmix(s.bg, s.selection),
        find_match: mix(s.bg, s.blue, 0x80),
        find_highlight: rgb(s.fg),
        minimap_find: rgb(s.orange),
        word_highlight: mix(s.bg, s.fg, 0x40),
        minimap_occurrence: mix(s.bg, s.fg, 0x60),
        ruler: mix(s.bg, s.fg, 0x30),
        indent_guide_text: mix(s.bg, s.fg, 0x28),
        indent_guide_active: mix(s.bg, s.fg, 0x50),
        bracket_match: mix(s.bg, s.fg, 0x80),
        diagnostic_error: rgb(s.red),
        diagnostic_warning: rgb(s.yellow),
        diagnostic_info: rgb(s.blue),
        diagnostic_hint: rgb(s.muted),
        error: rgb(s.red),
        minimap_slider: rgb(s.border),
        scroll_thumb: mix(s.bg, s.border, 0x90),
        cursor: rgb(s.highlight),
    }
}

// Themes as in fm84: six originals, then published schemes.
