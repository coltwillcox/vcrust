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

/// WCAG contrast ratio, 1 to 21.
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
        // Light themes are pale, dark ones not.
        assert_eq!(
            p.light,
            contrast(p.bg, Color::Rgb(0, 0, 0)) > 10.0,
            "{}: light",
            p.name
        );

        // Selected text stays readable (just under 4.5, like Solarized's
        // own).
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
    // `unmix` round-trips.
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
