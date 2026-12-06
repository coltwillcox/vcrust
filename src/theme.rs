//! The color themes: every color the UI uses, by its role, one palette a
//! theme (the per-file-type icon colors are `icons.rs`'s). The first is
//! the "Synthwave x Fluoromachine & epic animations & contrast" VS Code
//! theme (`themes/synthwave-x-fluoromachine.json` and `synthwave.css`).
//!
//! Syntax token colors follow the theme's `tokenColors` as repainted by the
//! neon overrides in `synthwave-lowspec.css` (see `syntax.rs`).

use std::{env, sync::OnceLock};

use ratatui::style::Color;

const fn rgb(hex: u32) -> Color {
    Color::Rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// Every color the UI uses, by its role; one palette a theme. Their
/// first, Synthwave x Fluoromachine, says where each comes from.
#[derive(Clone, Debug, PartialEq)]
pub struct Palette {
    /// As `workbench.colorTheme` and the theme picker name it.
    pub name: &'static str,
    /// Dark text on a pale background: file icons are darkened to show.
    pub light: bool,
    /// `editor.background`, and every other panel background.
    pub bg: Color,
    /// Raised surfaces (inputs, the selected setting), and the bottom of
    /// the editor's background gradient where the theme glows.
    pub surface: Color,
    /// Whether the editor's background fades from `bg` to `surface`.
    pub glow: bool,
    /// `editor.foreground`.
    pub fg: Color,
    /// Borders, line numbers, title bar text, quiet text.
    pub border: Color,
    /// Status bar text; the center of the border gradients.
    pub accent: Color,
    /// The cursor, badges, the logo.
    pub highlight: Color,
    /// Links, the logo, informative text.
    pub info: Color,
    /// The active line number, badges, messages, the selected row.
    pub emphasis: Color,
    /// Text that matters less: ignored files, incoming commits.
    pub muted: Color,
    /// The explorer's indent guides.
    pub indent_guide: Color,
    /// Git decorations (`gitDecoration.*`).
    pub git_modified: Color,
    pub git_added: Color,
    pub git_deleted: Color,
    pub git_untracked: Color,
    pub git_conflict: Color,
    /// The diff editor's backgrounds, and its filler rows' hatching.
    pub diff_inserted: Color,
    pub diff_removed: Color,
    pub diff_filler: Color,
    /// Gutter change markers (`editorGutter.*Background`).
    pub gutter_added: Color,
    pub gutter_modified: Color,
    pub gutter_deleted: Color,
    /// Syntax tokens: comments, keywords, functions, numbers and types,
    /// strings, separators, and behind invalid code.
    pub comment: Color,
    pub keyword: Color,
    pub function: Color,
    pub constant: Color,
    pub string: Color,
    pub quiet: Color,
    pub invalid_bg: Color,
    /// Bracket pair colors by nesting depth, and a closing bracket without
    /// an opening one.
    pub brackets: [Color; 3],
    pub bracket_unexpected: Color,
    /// Selected text, at [`SELECTION_ALPHA`] over the background.
    pub selection: Color,
    /// Find: the current match, the others (at [`FIND_HIGHLIGHT_ALPHA`]),
    /// and matches in the minimap.
    pub find_match: Color,
    pub find_highlight: Color,
    pub minimap_find: Color,
    /// Word highlight (at [`WORD_HIGHLIGHT_ALPHA`]), and in the minimap.
    pub word_highlight: Color,
    pub minimap_occurrence: Color,
    /// `editor.rulers`.
    pub ruler: Color,
    /// Indent guides in the text, and the cursor's block's.
    pub indent_guide_text: Color,
    pub indent_guide_active: Color,
    /// The bracket pair at the cursor, at [`BRACKET_MATCH_ALPHA`].
    pub bracket_match: Color,
    /// Diagnostics by severity.
    pub diagnostic_error: Color,
    pub diagnostic_warning: Color,
    pub diagnostic_info: Color,
    pub diagnostic_hint: Color,
    /// "No results" and other errors in words.
    pub error: Color,
    /// The minimap slider (at [`MINIMAP_SLIDER_ALPHA`]), and the
    /// scrollbars' thumb.
    pub minimap_slider: Color,
    pub scroll_thumb: Color,
    /// The terminal's cursor (OSC 12).
    pub cursor: Color,
}

impl Palette {
    /// The logo: the few letters after "VCR" change color gently.
    pub fn logo_gradient(&self) -> [Color; 2] {
        [self.info, self.highlight]
    }

    /// Activity bar and section badges.
    pub fn badge_gradient(&self) -> [Color; 2] {
        [self.emphasis, self.highlight]
    }

    /// The current line, selected list rows, hovered tabs.
    pub fn border_gradient(&self) -> [Color; 3] {
        [self.border, self.accent, self.border]
    }

    /// The cursor's color as OSC 12 takes it: `#fc28a8`.
    pub fn cursor_hex(&self) -> String {
        match self.cursor {
            Color::Rgb(r, g, b) => format!("#{r:02x}{g:02x}{b:02x}"),
            _ => "#ffffff".into(),
        }
    }
}

/// Synthwave x Fluoromachine: the VS Code theme's colors, as repainted by
/// its neon CSS; VS Code's defaults where it sets none.
pub const SYNTHWAVE: Palette = Palette {
    name: "Synthwave x Fluoromachine",
    light: false,
    bg: rgb(0x000000),
    // Bottom of the editor's background gradient (`#000000 65%` → `#3d0b43`).
    surface: rgb(0x3d0b43),
    glow: true,
    fg: rgb(0xffffff),
    border: rgb(0x743ad5),
    accent: rgb(0xf222ff),
    highlight: rgb(0xfc28a8),
    info: rgb(0x03edf9),
    emphasis: rgb(0xffd318),
    // VS Code's default `gitDecoration.ignoredResourceForeground`.
    muted: rgb(0x8c8c8c),
    // VS Code's default `tree.indentGuidesStroke`.
    indent_guide: rgb(0x585858),
    // VS Code's default git decoration colors.
    git_modified: rgb(0xe2c08d),
    git_added: rgb(0x81b88b),
    git_deleted: rgb(0xc74e39),
    git_untracked: rgb(0x73c991),
    git_conflict: rgb(0xe4676b),
    // The theme's `diffEditor.inserted` / `removedTextBackground`
    // (`#0beb9935`, `#fe445035`) over the background; filler rows hatched
    // with `diffEditor.diagonalFill`.
    diff_inserted: rgb(0x023223),
    diff_removed: rgb(0x350e0f),
    diff_filler: rgb(0x3a2a55),
    // VS Code's default gutter change markers.
    gutter_added: rgb(0x2ea043),
    gutter_modified: rgb(0x0078d4),
    gutter_deleted: rgb(0xf85149),
    // `synthwave-lowspec.css` recolors the theme's token classes: comments
    // orange, keywords cyan, functions yellow, numbers and types pink;
    // strings take the theme's purple. `invalid` on the theme's `#F92672`.
    comment: rgb(0xff6a00),
    keyword: rgb(0x61e2ff),
    function: rgb(0xffcc00),
    constant: rgb(0xfc199a),
    string: rgb(0x743ad5),
    quiet: rgb(0x8f8f8f),
    invalid_bg: rgb(0xf92672),
    // VS Code's default bracket pair colors (the theme sets none).
    brackets: [rgb(0xffd700), rgb(0xda70d6), rgb(0x179fff)],
    bracket_unexpected: rgb(0xff1212),
    // The neon CSS's `.selected-text { background-color: #ff008d55 }`.
    selection: rgb(0xff008d),
    // `editor.findMatchBackground`, `findMatchHighlightBackground`, and
    // VS Code's default `minimap.findMatchHighlight`.
    find_match: rgb(0x6688cc),
    find_highlight: rgb(0xeeeeee),
    minimap_find: rgb(0xd18616),
    // VS Code's default `editor.wordHighlightBackground` and
    // `minimap.selectionOccurrenceHighlight`.
    word_highlight: rgb(0x575757),
    minimap_occurrence: rgb(0x676767),
    // VS Code's default `editorRuler.foreground`.
    ruler: rgb(0x5a5a5a),
    // VS Code's default `editorIndentGuide.background1`, and the theme's
    // `activeBackground1`.
    indent_guide_text: rgb(0x404040),
    indent_guide_active: rgb(0x505050),
    // VS Code's default `editorBracketMatch.border`, as a tint.
    bracket_match: rgb(0x888888),
    // VS Code's `editorError.foreground` and the others, a dim hint.
    diagnostic_error: rgb(0xf14c4c),
    diagnostic_warning: rgb(0xcca700),
    diagnostic_info: rgb(0x3794ff),
    diagnostic_hint: rgb(0x8f8f8f),
    // VS Code's default `errorForeground`.
    error: rgb(0xf48771),
    // `.minimap-slider` in the neon CSS: `#8400de` at 20%; the scrollbar
    // slider `rgb(153, 99, 255)` at 50% over black.
    minimap_slider: rgb(0x8400de),
    scroll_thumb: rgb(0x4c3280),
    cursor: rgb(0xfc28a8),
};

/// Selected text's opacity over the background.
pub const SELECTION_ALPHA: f32 = 0.33;
/// Find matches other than the current one (`#eeeeee44`).
pub const FIND_HIGHLIGHT_ALPHA: f32 = 0x44 as f32 / 255.0;
/// Word highlight (`#575757b8`).
pub const WORD_HIGHLIGHT_ALPHA: f32 = 0xb8 as f32 / 255.0;
pub const BRACKET_MATCH_ALPHA: f32 = 0.4;
pub const MINIMAP_SLIDER_ALPHA: f32 = 0.2;

/// Fraction of the editor height where the background gradient starts.
pub const GLOW_START: f32 = 0.65;

/// A theme's own colors, from which [`scheme`] makes the rest of its
/// palette. `selection` is the selected text's background as it shows.
struct Scheme {
    name: &'static str,
    light: bool,
    bg: u32,
    surface: u32,
    fg: u32,
    border: u32,
    accent: u32,
    highlight: u32,
    info: u32,
    emphasis: u32,
    muted: u32,
    comment: u32,
    keyword: u32,
    function: u32,
    constant: u32,
    string: u32,
    selection: u32,
    red: u32,
    green: u32,
    yellow: u32,
    blue: u32,
    orange: u32,
    purple: u32,
}

/// `over` at `alpha` (of 255) over `base`.
const fn mix(base: u32, over: u32, alpha: u32) -> Color {
    const fn channel(base: u32, over: u32, alpha: u32, shift: u32) -> u32 {
        let (b, o) = ((base >> shift) & 0xff, (over >> shift) & 0xff);
        (b * (255 - alpha) + o * alpha + 127) / 255
    }
    rgb(channel(base, over, alpha, 16) << 16
        | channel(base, over, alpha, 8) << 8
        | channel(base, over, alpha, 0))
}

/// The color that shows as `shown` at [`SELECTION_ALPHA`] (a third) over
/// `base`, kept to what a color can be.
const fn unmix(base: u32, shown: u32) -> Color {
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

/// A whole palette from a theme's own colors: git, diff and diagnostic
/// colors from its reds, greens and blues; guides, rulers and highlights
/// from its foreground over its background.
const fn scheme(s: Scheme) -> Palette {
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

// The themes below follow fm84's: the first six its own, the rest each
// scheme's published palette.

/// A sunset over the highway: orange and hot pink, with teal for contrast.
pub const OUTRUN: Palette = Palette {
    glow: true,
    ..scheme(Scheme {
        name: "Outrun",
        light: false,
        bg: 0x180a1e,
        surface: 0x3c0a28,
        fg: 0xf8e8ff,
        border: 0xff3c78,
        accent: 0xff6e3c,
        highlight: 0xff3c78,
        info: 0x00ffc8,
        emphasis: 0xffbe00,
        muted: 0x9a80a0,
        comment: 0x7890d0,
        keyword: 0xff7828,
        function: 0xffbe00,
        constant: 0x00ffc8,
        string: 0xff6eaa,
        selection: 0x5a1438,
        red: 0xff3c50,
        green: 0x50e0a0,
        yellow: 0xffbe00,
        blue: 0x78a0ff,
        orange: 0xff7828,
        purple: 0xc070ff,
    })
};

/// Pastels: lavender, mint and pink.
pub const VAPORWAVE: Palette = Palette {
    glow: true,
    ..scheme(Scheme {
        name: "Vaporwave",
        light: false,
        bg: 0x201a34,
        surface: 0x3a2c66,
        fg: 0xfff0fa,
        border: 0x9678ff,
        accent: 0xffa0e6,
        highlight: 0xff82dc,
        info: 0x78ffe6,
        emphasis: 0xffe678,
        muted: 0x9a90b8,
        comment: 0x9a90c8,
        keyword: 0x78ffe6,
        function: 0xffe678,
        constant: 0xff82dc,
        string: 0xb4c8ff,
        selection: 0x46387a,
        red: 0xff6e96,
        green: 0x78ffb4,
        yellow: 0xffe678,
        blue: 0x82aaff,
        orange: 0xffb478,
        purple: 0xc8a0ff,
    })
};

/// Plain and bright, for a washed-out screen or eyes that need the
/// contrast.
pub const HIGH_CONTRAST: Palette = scheme(Scheme {
    name: "High Contrast",
    light: false,
    bg: 0x000000,
    surface: 0x262626,
    fg: 0xffffff,
    border: 0xc0c0c0,
    accent: 0x00ffff,
    highlight: 0xffff00,
    info: 0x00ffff,
    emphasis: 0xffff00,
    muted: 0xb0b0b0,
    comment: 0x7cfc00,
    keyword: 0x00ffff,
    function: 0xffff00,
    constant: 0xff80ff,
    string: 0xffa040,
    selection: 0x0a3c8c,
    red: 0xff4040,
    green: 0x40ff40,
    yellow: 0xffff00,
    blue: 0x40a0ff,
    orange: 0xffa040,
    purple: 0xff80ff,
});

/// Olive drab and khaki, with brass and an amber cursor: field kit at
/// night.
pub const MILITARY: Palette = scheme(Scheme {
    name: "Military",
    light: false,
    bg: 0x14180e,
    surface: 0x28301a,
    fg: 0xceccb0,
    border: 0x8a9a5c,
    accent: 0xd4ba68,
    highlight: 0xffbe00,
    info: 0xa0c258,
    emphasis: 0xeee4b8,
    muted: 0x8a8d76,
    comment: 0x8a9466,
    keyword: 0xa0c258,
    function: 0xd4ba68,
    constant: 0xffbe00,
    string: 0xc4b27a,
    selection: 0x3c4824,
    red: 0xd86a40,
    green: 0xa0c258,
    yellow: 0xe0c060,
    blue: 0x7a9cb0,
    orange: 0xffbe00,
    purple: 0xa08cb4,
});

/// A starship console: orange, periwinkle, lavender and tan on black, red
/// for alerts.
pub const PICARD: Palette = scheme(Scheme {
    name: "Picard",
    light: false,
    bg: 0x000000,
    surface: 0x221e40,
    fg: 0xffcc99,
    border: 0xff9900,
    accent: 0xcc99cc,
    highlight: 0xff9900,
    info: 0x9999ff,
    emphasis: 0xffcc66,
    muted: 0x9a8aa0,
    comment: 0xa090c0,
    keyword: 0xff9900,
    function: 0x9999ff,
    constant: 0xcc6699,
    string: 0xcc99cc,
    selection: 0x262673,
    red: 0xff5555,
    green: 0x99cc99,
    yellow: 0xffcc66,
    blue: 0x9999ff,
    orange: 0xff9900,
    purple: 0xcc99cc,
});

/// An arcade maze at night: blue walls on black, a yellow hero, and the
/// four ghosts' red, pink, cyan and orange.
pub const PACMAN: Palette = scheme(Scheme {
    name: "Pacman",
    light: false,
    bg: 0x000000,
    surface: 0x101060,
    fg: 0xf0f0ff,
    border: 0x4848ff,
    accent: 0xffb8ff,
    highlight: 0xffff00,
    info: 0x00ffff,
    emphasis: 0xffff00,
    muted: 0x8888aa,
    comment: 0x7878ff,
    keyword: 0x00ffff,
    function: 0xffff00,
    constant: 0xffb852,
    string: 0xffb8ff,
    selection: 0x14148a,
    red: 0xff2020,
    green: 0x40e040,
    yellow: 0xffff00,
    blue: 0x4848ff,
    orange: 0xffb852,
    purple: 0xffb8ff,
});

pub const DRACULA: Palette = scheme(Scheme {
    name: "Dracula",
    light: false,
    bg: 0x282a36,
    surface: 0x44475a,
    fg: 0xf8f8f2,
    border: 0x6272a4,
    accent: 0xbd93f9,
    highlight: 0xff79c6,
    info: 0x8be9fd,
    emphasis: 0xf1fa8c,
    muted: 0x6272a4,
    comment: 0x6272a4,
    keyword: 0xff79c6,
    function: 0x50fa7b,
    constant: 0xbd93f9,
    string: 0xf1fa8c,
    selection: 0x44475a,
    red: 0xff5555,
    green: 0x50fa7b,
    yellow: 0xf1fa8c,
    blue: 0x8be9fd,
    orange: 0xffb86c,
    purple: 0xbd93f9,
});

pub const MONOKAI: Palette = scheme(Scheme {
    name: "Monokai",
    light: false,
    bg: 0x272822,
    surface: 0x3e3d32,
    fg: 0xf8f8f2,
    border: 0x75715e,
    accent: 0x66d9ef,
    highlight: 0xf92672,
    info: 0x66d9ef,
    emphasis: 0xe6db74,
    muted: 0x75715e,
    comment: 0x75715e,
    keyword: 0xf92672,
    function: 0xa6e22e,
    constant: 0xae81ff,
    string: 0xe6db74,
    selection: 0x49483e,
    red: 0xf92672,
    green: 0xa6e22e,
    yellow: 0xe6db74,
    blue: 0x66d9ef,
    orange: 0xfd971f,
    purple: 0xae81ff,
});

pub const NORD: Palette = scheme(Scheme {
    name: "Nord",
    light: false,
    bg: 0x2e3440,
    surface: 0x3b4252,
    fg: 0xd8dee9,
    // Lighter than Nord's polar night: line numbers read on it.
    border: 0x7b88a1,
    accent: 0x81a1c1,
    highlight: 0x88c0d0,
    info: 0x8fbcbb,
    emphasis: 0xebcb8b,
    muted: 0x7b88a1,
    comment: 0x7b88a1,
    keyword: 0x81a1c1,
    function: 0x88c0d0,
    constant: 0xb48ead,
    string: 0xa3be8c,
    selection: 0x434c5e,
    red: 0xbf616a,
    green: 0xa3be8c,
    yellow: 0xebcb8b,
    blue: 0x81a1c1,
    orange: 0xd08770,
    purple: 0xb48ead,
});

pub const GRUVBOX_DARK: Palette = scheme(Scheme {
    name: "Gruvbox Dark",
    light: false,
    bg: 0x282828,
    surface: 0x3c3836,
    fg: 0xebdbb2,
    border: 0x928374,
    accent: 0xfabd2f,
    highlight: 0xfe8019,
    info: 0x8ec07c,
    emphasis: 0xfabd2f,
    muted: 0x928374,
    comment: 0x928374,
    keyword: 0xfb4934,
    function: 0xfabd2f,
    constant: 0xd3869b,
    string: 0xb8bb26,
    selection: 0x504945,
    red: 0xfb4934,
    green: 0xb8bb26,
    yellow: 0xfabd2f,
    blue: 0x83a598,
    orange: 0xfe8019,
    purple: 0xd3869b,
});

pub const SOLARIZED_DARK: Palette = Palette {
    // Solarized's text is soft: a softer current match keeps it legible.
    find_match: mix(0x002b36, 0x268bd2, 0x50),
    ..scheme(Scheme {
        name: "Solarized Dark",
        light: false,
        bg: 0x002b36,
        surface: 0x073642,
        fg: 0x93a1a1,
        border: 0x657b83,
        accent: 0x268bd2,
        highlight: 0xd33682,
        info: 0x2aa198,
        emphasis: 0xb58900,
        muted: 0x657b83,
        comment: 0x657b83,
        keyword: 0x859900,
        function: 0x268bd2,
        constant: 0xd33682,
        string: 0x2aa198,
        selection: 0x0e3e48,
        red: 0xdc322f,
        green: 0x859900,
        yellow: 0xb58900,
        blue: 0x268bd2,
        orange: 0xcb4b16,
        purple: 0x6c71c4,
    })
};

pub const TOKYO_NIGHT: Palette = scheme(Scheme {
    name: "Tokyo Night",
    light: false,
    bg: 0x1a1b26,
    surface: 0x292e42,
    fg: 0xc0caf5,
    border: 0x565f89,
    accent: 0x7aa2f7,
    highlight: 0xbb9af7,
    info: 0x7dcfff,
    emphasis: 0xe0af68,
    muted: 0x565f89,
    comment: 0x565f89,
    keyword: 0xbb9af7,
    function: 0x7aa2f7,
    constant: 0xff9e64,
    string: 0x9ece6a,
    selection: 0x33467c,
    red: 0xf7768e,
    green: 0x9ece6a,
    yellow: 0xe0af68,
    blue: 0x7aa2f7,
    orange: 0xff9e64,
    purple: 0xbb9af7,
});

pub const CATPPUCCIN_MOCHA: Palette = scheme(Scheme {
    name: "Catppuccin Mocha",
    light: false,
    bg: 0x1e1e2e,
    surface: 0x313244,
    fg: 0xcdd6f4,
    border: 0x6c7086,
    accent: 0xcba6f7,
    highlight: 0xf5c2e7,
    info: 0x89dceb,
    emphasis: 0xf9e2af,
    muted: 0x7f849c,
    comment: 0x7f849c,
    keyword: 0xcba6f7,
    function: 0x89b4fa,
    constant: 0xfab387,
    string: 0xa6e3a1,
    selection: 0x45475a,
    red: 0xf38ba8,
    green: 0xa6e3a1,
    yellow: 0xf9e2af,
    blue: 0x89b4fa,
    orange: 0xfab387,
    purple: 0xcba6f7,
});

pub const SOLARIZED_LIGHT: Palette = Palette {
    // Solarized's text is soft: a softer current match keeps it legible.
    find_match: mix(0xfdf6e3, 0x268bd2, 0x50),
    ..scheme(Scheme {
        name: "Solarized Light",
        light: true,
        bg: 0xfdf6e3,
        surface: 0xeee8d5,
        fg: 0x586e75,
        border: 0x839496,
        accent: 0x268bd2,
        highlight: 0xd33682,
        info: 0x268bd2,
        emphasis: 0xa07800,
        muted: 0x839496,
        comment: 0x839496,
        keyword: 0x738500,
        function: 0x268bd2,
        constant: 0xd33682,
        string: 0x1f8a82,
        selection: 0xdde6e8,
        red: 0xdc322f,
        green: 0x738500,
        yellow: 0xa07800,
        blue: 0x268bd2,
        orange: 0xcb4b16,
        purple: 0x6c71c4,
    })
};

pub const GRUVBOX_LIGHT: Palette = scheme(Scheme {
    name: "Gruvbox Light",
    light: true,
    bg: 0xfbf1c7,
    surface: 0xebdbb2,
    fg: 0x3c3836,
    border: 0x7c6f64,
    accent: 0xaf3a03,
    highlight: 0x8f3f71,
    info: 0x076678,
    emphasis: 0xaf3a03,
    muted: 0x7c6f64,
    comment: 0x928374,
    keyword: 0x9d0006,
    function: 0x8f5a00,
    constant: 0x8f3f71,
    string: 0x79740e,
    selection: 0xe0d0a8,
    red: 0x9d0006,
    green: 0x79740e,
    yellow: 0xb57614,
    blue: 0x076678,
    orange: 0xaf3a03,
    purple: 0x8f3f71,
});

pub const CATPPUCCIN_LATTE: Palette = scheme(Scheme {
    name: "Catppuccin Latte",
    light: true,
    bg: 0xeff1f5,
    surface: 0xdce0e8,
    fg: 0x4c4f69,
    border: 0x7c7f93,
    accent: 0x8839ef,
    highlight: 0xd20f39,
    info: 0x1e66f5,
    emphasis: 0xb4630a,
    muted: 0x7c7f93,
    comment: 0x8c8fa1,
    keyword: 0x8839ef,
    function: 0x1e66f5,
    constant: 0xd34f00,
    string: 0x40a02b,
    selection: 0xccd0da,
    red: 0xd20f39,
    green: 0x40a02b,
    yellow: 0xb4630a,
    blue: 0x1e66f5,
    orange: 0xd34f00,
    purple: 0x8839ef,
});

pub const GITHUB_LIGHT: Palette = scheme(Scheme {
    name: "GitHub Light",
    light: true,
    bg: 0xffffff,
    surface: 0xf0f3f6,
    fg: 0x1f2328,
    border: 0x6e7781,
    accent: 0x8250df,
    highlight: 0x0969da,
    info: 0x0969da,
    emphasis: 0x9a6700,
    muted: 0x6e7781,
    comment: 0x6e7781,
    keyword: 0xcf222e,
    function: 0x8250df,
    constant: 0x0550ae,
    string: 0x0a3069,
    selection: 0xcfe3ff,
    red: 0xcf222e,
    green: 0x1a7f37,
    yellow: 0x9a6700,
    blue: 0x0969da,
    orange: 0xbc4c00,
    purple: 0x8250df,
});

/// The palettes, in fm84's order, the first one the default.
pub const PALETTES: &[&Palette] = &[
    &SYNTHWAVE,
    &OUTRUN,
    &VAPORWAVE,
    &HIGH_CONTRAST,
    &MILITARY,
    &PICARD,
    &PACMAN,
    &DRACULA,
    &MONOKAI,
    &NORD,
    &GRUVBOX_DARK,
    &SOLARIZED_DARK,
    &TOKYO_NIGHT,
    &CATPPUCCIN_MOCHA,
    &SOLARIZED_LIGHT,
    &GRUVBOX_LIGHT,
    &CATPPUCCIN_LATTE,
    &GITHUB_LIGHT,
];

/// The themes' names, as `workbench.colorTheme` takes them.
pub const NAMES: [&str; PALETTES.len()] = {
    let mut names = [""; PALETTES.len()];
    let mut i = 0;
    while i < names.len() {
        names[i] = PALETTES[i].name;
        i += 1;
    }
    names
};

/// The palette called `name`, its case aside.
pub fn find(name: &str) -> Option<usize> {
    NAMES
        .iter()
        .position(|n| n.eq_ignore_ascii_case(name.trim()))
}

/// Puts a palette in force, by its index in [`PALETTES`].
pub fn set(index: usize) {
    #[cfg(not(test))]
    CURRENT.store(index, std::sync::atomic::Ordering::Relaxed);
    #[cfg(test)]
    CURRENT.with(|c| c.set(index));
}

/// Icon colors made for a dark background, darkened to show on a light
/// one.
pub fn readable(color: Color) -> Color {
    if palette().light {
        lerp(color, Color::Rgb(0, 0, 0), 0.35)
    } else {
        color
    }
}

#[cfg(not(test))]
static CURRENT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// The palette in force, by its index in [`PALETTES`].
#[cfg(not(test))]
pub fn index() -> usize {
    CURRENT
        .load(std::sync::atomic::Ordering::Relaxed)
        .min(PALETTES.len() - 1)
}

// Tests run side by side, each on a thread of its own: a theme one puts in
// force is its own.
#[cfg(test)]
thread_local! {
    static CURRENT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub fn index() -> usize {
    CURRENT.with(|c| c.get()).min(PALETTES.len() - 1)
}

/// The palette in force.
pub fn palette() -> &'static Palette {
    PALETTES[index()]
}

/// Samples a multi-stop gradient at `t` in `0.0..=1.0`. Non-RGB stops are
/// returned as-is.
pub fn gradient(stops: &[Color], t: f32) -> Color {
    match stops {
        [] => Color::Reset,
        [only] => *only,
        _ => {
            let scaled = t.clamp(0.0, 1.0) * (stops.len() - 1) as f32;
            let i = (scaled as usize).min(stops.len() - 2);
            lerp(stops[i], stops[i + 1], scaled - i as f32)
        }
    }
}

pub fn lerp(a: Color, b: Color, t: f32) -> Color {
    match (a, b) {
        (Color::Rgb(r1, g1, b1), Color::Rgb(r2, g2, b2)) => {
            let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
            Color::Rgb(mix(r1, r2), mix(g1, g2), mix(b1, b2))
        }
        _ => a,
    }
}

/// Whether the terminal shows 24-bit color. Most do; macOS Terminal.app is
/// the common exception, and gets the nearest 256-color palette entries.
pub fn truecolor_supported() -> bool {
    static SUPPORTED: OnceLock<bool> = OnceLock::new();
    *SUPPORTED.get_or_init(|| {
        detect_truecolor(
            env::var("COLORTERM").ok().as_deref(),
            env::var("TERM_PROGRAM").ok().as_deref(),
        )
    })
}

fn detect_truecolor(colorterm: Option<&str>, term_program: Option<&str>) -> bool {
    matches!(colorterm, Some("truecolor" | "24bit")) || term_program != Some("Apple_Terminal")
}

/// Maps an RGB color to the nearest entry of the xterm 256-color palette
/// (6x6x6 cube or grayscale ramp). Other colors are returned as-is.
pub fn to_ansi256(color: Color) -> Color {
    let Color::Rgb(r, g, b) = color else {
        return color;
    };
    const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
    let level = |v: u8| match v {
        0..48 => 0,
        48..115 => 1,
        _ => (v - 35) / 40,
    };
    let (ri, gi, bi) = (level(r), level(g), level(b));
    let cube = [
        LEVELS[ri as usize],
        LEVELS[gi as usize],
        LEVELS[bi as usize],
    ];

    let average = (r as u32 + g as u32 + b as u32) / 3;
    let gray_index = (average.saturating_sub(3) / 10).min(23) as u8;
    let gray = 8 + 10 * gray_index;

    let distance = |[x, y, z]: [u8; 3]| {
        let d = |a: u8, b: u8| (a as i32 - b as i32).pow(2);
        d(x, r) + d(y, g) + d(z, b)
    };
    if distance([gray; 3]) < distance(cube) {
        Color::Indexed(232 + gray_index)
    } else {
        Color::Indexed(16 + 36 * ri + 6 * gi + bi)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gradient_hits_stops_and_midpoints() {
        let stops = &[rgb(0x000000), rgb(0xff0000), rgb(0x000000)];
        assert_eq!(gradient(stops, 0.0), rgb(0x000000));
        assert_eq!(gradient(stops, 0.25), Color::Rgb(128, 0, 0));
        assert_eq!(gradient(stops, 0.5), rgb(0xff0000));
        assert_eq!(gradient(stops, 1.0), rgb(0x000000));
        assert_eq!(gradient(stops, 7.0), rgb(0x000000), "t is clamped");
    }

    #[test]
    fn ansi256_fallback() {
        assert_eq!(to_ansi256(SYNTHWAVE.bg), Color::Indexed(16));
        assert_eq!(to_ansi256(SYNTHWAVE.fg), Color::Indexed(231));
        assert_eq!(to_ansi256(SYNTHWAVE.border), Color::Indexed(98));
        assert_eq!(to_ansi256(rgb(0x808080)), Color::Indexed(244), "gray ramp");
        assert_eq!(to_ansi256(Color::Reset), Color::Reset);
    }

    /// WCAG's contrast ratio between two colors, 1 to 21.
    fn contrast(a: Color, b: Color) -> f32 {
        let luminance = |c: Color| {
            let Color::Rgb(r, g, b) = c else {
                panic!("{c:?} is not RGB");
            };
            let linear = |v: u8| {
                let v = v as f32 / 255.0;
                if v <= 0.04045 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
        };
        let (x, y) = (luminance(a), luminance(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    #[test]
    fn every_theme_reads() {
        let mut names = std::collections::HashSet::new();
        let mut faults = Vec::new();
        let mut check = |p: &Palette, what: &str, a: Color, b: Color, least: f32| {
            let ratio = contrast(a, b);
            if ratio < least {
                faults.push(format!("{}: {what}: {ratio:.2} < {least}", p.name));
            }
        };
        for p in PALETTES {
            assert!(names.insert(p.name.to_lowercase()), "{} twice", p.name);
            check(p, "text", p.fg, p.bg, 4.5);
            for (what, color) in [
                ("border", p.border),
                ("muted", p.muted),
                ("emphasis", p.emphasis),
                ("accent", p.accent),
                ("comment", p.comment),
                ("keyword", p.keyword),
                ("function", p.function),
                ("constant", p.constant),
                ("string", p.string),
                ("git modified", p.git_modified),
                ("git added", p.git_added),
                ("git deleted", p.git_deleted),
                ("error", p.error),
            ] {
                check(p, what, color, p.bg, 2.5);
            }
            // A light theme is pale, a dark one is not.
            assert_eq!(
                p.light,
                contrast(p.bg, Color::Rgb(0, 0, 0)) > 10.0,
                "{}: light",
                p.name
            );

            // Selected text shows, and reads (a little under the text's
            // 4.5: Solarized's own is not much over it).
            let selected = lerp(p.bg, p.selection, SELECTION_ALPHA);
            check(p, "the selection shows", selected, p.bg, 1.15);
            check(p, "selected text", p.fg, selected, 4.0);
            for (what, back) in [
                ("text on a raised surface", p.surface),
                ("text on an inserted line", p.diff_inserted),
                ("text on a removed line", p.diff_removed),
                (
                    "text on a highlighted word",
                    lerp(p.bg, p.word_highlight, WORD_HIGHLIGHT_ALPHA),
                ),
                ("text on the current match", p.find_match),
            ] {
                check(p, what, p.fg, back, 3.0);
            }
        }
        assert!(faults.is_empty(), "{}", faults.join("\n"));
    }

    #[test]
    fn mixes_and_unmixes() {
        assert_eq!(mix(0x000000, 0xffffff, 0x80), rgb(0x808080));
        assert_eq!(mix(0x102030, 0x102030, 0x55), rgb(0x102030));
        // A third of `unmix` over the base shows as asked.
        let shown = lerp(rgb(0x282a36), unmix(0x282a36, 0x44475a), SELECTION_ALPHA);
        assert!(contrast(shown, rgb(0x44475a)) < 1.03, "{shown:?}");
        assert_eq!(unmix(0xffffff, 0x000000), rgb(0x000000), "kept to 0");
    }

    #[test]
    fn icons_darken_on_light_themes() {
        let orange = rgb(0xffa040);
        assert_eq!(readable(orange), orange);
        set(PALETTES.iter().position(|p| p.light).unwrap());
        assert!(contrast(readable(orange), palette().bg) > contrast(orange, palette().bg));
        set(0);
    }

    #[test]
    fn truecolor_detection() {
        assert!(detect_truecolor(None, None));
        assert!(!detect_truecolor(None, Some("Apple_Terminal")));
        assert!(detect_truecolor(Some("truecolor"), Some("Apple_Terminal")));
        assert!(detect_truecolor(None, Some("iTerm.app")));
    }
}
