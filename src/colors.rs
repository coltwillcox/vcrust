//! Color literals in text, for the editor's swatches: `#rgb`, `#rgba`,
//! `#rrggbb`, `#rrggbbaa`, `rgb()` / `rgba()` and `hsl()` / `hsla()`.

/// A color with alpha, 0..=255 each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba {
    /// From 0..=1 components, as servers send them.
    pub fn from_unit(r: f64, g: f64, b: f64, a: f64) -> Self {
        let c = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        Self {
            r: c(r),
            g: c(g),
            b: c(b),
            a: c(a),
        }
    }
}

/// Colors on a line: the char column each literal starts at. `bare_digits`
/// lets `#123` count (off in prose, where it's an issue number).
pub fn line_colors(line: &str, bare_digits: bool) -> Vec<(usize, Rgba)> {
    let chars: Vec<char> = line.chars().collect();
    let word = |c: char| c.is_alphanumeric() || c == '_' || c == '-';
    let mut out = Vec::new();
    let mut col = 0;
    while col < chars.len() {
        let before = col.checked_sub(1).map(|i| chars[i]);
        let free = before.is_none_or(|c| !word(c) && c != '&' && c != '#');
        if chars[col] == '#' && free {
            let digits = chars[col + 1..]
                .iter()
                .take_while(|c| c.is_ascii_hexdigit())
                .count();
            let after = chars.get(col + 1 + digits).copied();
            let hex: String = chars[col + 1..col + 1 + digits].iter().collect();
            if after.is_none_or(|c| !word(c))
                && (bare_digits || hex.chars().any(|c| c.is_ascii_alphabetic()))
                && let Some(color) = parse_hex(&hex)
            {
                out.push((col, color));
                col += 1 + digits;
                continue;
            }
        }
        if free && let Some((len, color)) = parse_function(&chars[col..]) {
            out.push((col, color));
            col += len;
            continue;
        }
        col += 1;
    }
    out
}

/// A color a setting names: `#743ad5` (or without `#`, 3 to 8 digits),
/// Hyprland's `rgb(743ad5)` / `rgba(743ad5ff)`, or CSS `rgb(116, 58, 213)`
/// and `hsl(…)`. Alpha is dropped.
pub fn parse_setting(text: &str) -> Option<ratatui::style::Color> {
    let text = text.trim();
    let hyprland = text
        .strip_prefix("rgba(")
        .or_else(|| text.strip_prefix("rgb("))
        .and_then(|rest| rest.strip_suffix(')'))
        .filter(|inner| inner.chars().all(|c| c.is_ascii_hexdigit()));
    let rgba = match hyprland {
        Some(hex) => parse_hex(hex)?,
        None => match text.strip_prefix('#') {
            Some(hex) => parse_hex(hex)?,
            None if text.chars().all(|c| c.is_ascii_hexdigit()) => parse_hex(text)?,
            None => {
                let chars: Vec<char> = text.chars().collect();
                let (len, rgba) = parse_function(&chars)?;
                if len != chars.len() {
                    return None;
                }
                rgba
            }
        },
    };
    Some(ratatui::style::Color::Rgb(rgba.r, rgba.g, rgba.b))
}

/// `rgb`, `rgba`, `RRGGBB`, `RRGGBBAA` hex digits.
fn parse_hex(hex: &str) -> Option<Rgba> {
    let digit = |i: usize| u8::from_str_radix(&hex[i..i + 1], 16).ok();
    let pair = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    match hex.len() {
        3 | 4 => {
            let short = |i: usize| digit(i).map(|d| d * 17);
            Some(Rgba {
                r: short(0)?,
                g: short(1)?,
                b: short(2)?,
                a: if hex.len() == 4 { short(3)? } else { 255 },
            })
        }
        6 | 8 => Some(Rgba {
            r: pair(0)?,
            g: pair(2)?,
            b: pair(4)?,
            a: if hex.len() == 8 { pair(6)? } else { 255 },
        }),
        _ => None,
    }
}

/// `rgb(…)`, `rgba(…)`, `hsl(…)` or `hsla(…)` at the start: its length and
/// color. Commas or spaces between, an alpha after `/` or a fourth value.
fn parse_function(chars: &[char]) -> Option<(usize, Rgba)> {
    let name_len = chars.iter().take_while(|c| c.is_ascii_alphabetic()).count();
    let name: String = chars[..name_len]
        .iter()
        .collect::<String>()
        .to_ascii_lowercase();
    if !matches!(name.as_str(), "rgb" | "rgba" | "hsl" | "hsla")
        || chars.get(name_len) != Some(&'(')
    {
        return None;
    }
    let close = chars[name_len..].iter().position(|&c| c == ')')? + name_len;
    let inner: String = chars[name_len + 1..close].iter().collect();
    let parts: Vec<&str> = inner
        .split(|c: char| c == ',' || c == '/' || c.is_whitespace())
        .filter(|p| !p.is_empty())
        .collect();
    if !(3..=4).contains(&parts.len()) {
        return None;
    }
    // A number, or a percentage of `full`.
    let value = |part: &str, full: f64| -> Option<f64> {
        match part.strip_suffix('%') {
            Some(p) => Some(p.parse::<f64>().ok()? / 100.0 * full),
            None => part.parse::<f64>().ok(),
        }
    };
    let alpha = match parts.get(3) {
        Some(part) => value(part, 1.0)?,
        None => 1.0,
    };
    let color = if name.starts_with("rgb") {
        let c = |i: usize| value(parts[i], 255.0).map(|v| v / 255.0);
        Rgba::from_unit(c(0)?, c(1)?, c(2)?, alpha)
    } else {
        let hue = value(parts[0].trim_end_matches("deg"), 360.0)?;
        let (s, l) = (value(parts[1], 1.0)?, value(parts[2], 1.0)?);
        let (r, g, b) = hsl_to_rgb(hue, s.clamp(0.0, 1.0), l.clamp(0.0, 1.0));
        Rgba::from_unit(r, g, b, alpha)
    };
    Some((close + 1, color))
}

/// Hue in degrees, saturation and lightness 0..=1, to 0..=1 RGB.
fn hsl_to_rgb(hue: f64, s: f64, l: f64) -> (f64, f64, f64) {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let h = hue.rem_euclid(360.0) / 60.0;
    let x = c * (1.0 - (h % 2.0 - 1.0).abs());
    let (r, g, b) = match h as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    (r + m, g + m, b + m)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rgb(r: u8, g: u8, b: u8) -> Rgba {
        Rgba { r, g, b, a: 255 }
    }

    #[test]
    fn setting_colors_in_their_forms() {
        use ratatui::style::Color;
        let purple = Some(Color::Rgb(0x74, 0x3a, 0xd5));
        for text in [
            "#743ad5",
            "743ad5",
            "rgb(743ad5)",
            "rgba(743ad5ff)",
            "rgb(116, 58, 213)",
            " #743AD5 ",
        ] {
            assert_eq!(parse_setting(text), purple, "{text}");
        }
        for text in ["", "#74", "purple", "rgb(743ad5", "#743ad5 x"] {
            assert_eq!(parse_setting(text), None, "{text}");
        }
    }

    #[test]
    fn hex_literals_in_their_forms() {
        let line = r##"  "editor.background": "#1e1e2e", "fg": "#FFF", "x": #11223380 #abcd"##;
        let colors = line_colors(line, true);
        assert_eq!(
            colors,
            [
                (24, rgb(0x1e, 0x1e, 0x2e)),
                (41, rgb(255, 255, 255)),
                (
                    53,
                    Rgba {
                        r: 0x11,
                        g: 0x22,
                        b: 0x33,
                        a: 0x80
                    }
                ),
                (
                    63,
                    Rgba {
                        r: 0xaa,
                        g: 0xbb,
                        b: 0xcc,
                        a: 0xdd
                    }
                ),
            ]
        );
    }

    #[test]
    fn not_colors() {
        // Wrong lengths, inside words, entities, attributes, bare issue numbers.
        for line in [
            "#12345",
            "a#fff",
            "#fffz",
            "&#123;",
            "#[derive(Debug)]",
            "##fff",
            "x-#fff",
        ] {
            assert_eq!(line_colors(line, true), [], "{line}");
        }
        assert_eq!(
            line_colors("Fixes #123 and #a0a", false),
            [(15, rgb(0xaa, 0, 0xaa))]
        );
        assert_eq!(line_colors("Fixes #123", true).len(), 1);
    }

    #[test]
    fn rgb_and_hsl_functions() {
        let colors = |line: &str| -> Vec<Rgba> {
            line_colors(line, true)
                .into_iter()
                .map(|(_, c)| c)
                .collect()
        };
        assert_eq!(colors("color: rgb(255, 0, 0);"), [rgb(255, 0, 0)]);
        assert_eq!(
            colors("rgba(0 128 255 / 50%) RGB(100%, 50%, 0%)"),
            [
                Rgba {
                    r: 0,
                    g: 128,
                    b: 255,
                    a: 128
                },
                rgb(255, 128, 0)
            ]
        );
        assert_eq!(
            colors("hsl(120, 100%, 50%) hsla(240deg 100% 50% / 0.5) hsl(0 0% 100%)"),
            [
                rgb(0, 255, 0),
                Rgba {
                    r: 0,
                    g: 0,
                    b: 255,
                    a: 128
                },
                rgb(255, 255, 255)
            ]
        );
        assert_eq!(line_colors("  x = rgb(1, 2, 3)", true)[0].0, 6);
        // Not a call, or not its values.
        assert_eq!(colors("torgb(1, 2, 3) rgb(a, b, c) rgb(1, 2) rgb"), []);
    }
}
