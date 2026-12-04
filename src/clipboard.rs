//! The clipboard: the system's where a display can be reached (arboard:
//! X11 on Linux, AppKit on macOS, Win32 on Windows), else the terminal's via
//! OSC 52, which also reaches across SSH. VCRust keeps its own copy too, to
//! paste from where the system clipboard cannot be read, and to remember
//! whether a copy was a whole line.

use std::io::{self, Write};

/// What was copied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Clip {
    pub text: String,
    /// Copied without a selection: a whole line, which pastes above the
    /// cursor's line, as in VS Code.
    pub linewise: bool,
}

pub struct Clipboard {
    system: Option<arboard::Clipboard>,
    /// Whether the system clipboard was tried yet: connecting waits for the
    /// first copy or paste.
    tried: bool,
    /// Whether to fall back to OSC 52 (not in tests).
    osc52: bool,
    own: Option<Clip>,
}

impl Clipboard {
    pub fn new() -> Self {
        Self {
            system: None,
            tried: false,
            osc52: true,
            own: None,
        }
    }

    /// Without the system clipboard or the terminal's: for tests.
    #[cfg(test)]
    pub fn detached() -> Self {
        Self {
            system: None,
            tried: true,
            osc52: false,
            own: None,
        }
    }

    fn system(&mut self) -> Option<&mut arboard::Clipboard> {
        if !self.tried {
            self.tried = true;
            self.system = arboard::Clipboard::new().ok();
        }
        self.system.as_mut()
    }

    pub fn copy(&mut self, clip: Clip) {
        let copied = self
            .system()
            .is_some_and(|system| system.set_text(clip.text.clone()).is_ok());
        if !copied && self.osc52 {
            write_osc52(&clip.text);
        }
        self.own = Some(clip);
    }

    /// The system clipboard's text, or VCRust's own copy where it cannot be
    /// read. Text VCRust copied itself keeps its whole-line flag.
    pub fn paste(&mut self) -> Option<Clip> {
        let system = self.system().and_then(|system| system.get_text().ok());
        match (system, &self.own) {
            (Some(text), Some(own)) if text == own.text => Some(own.clone()),
            (Some(text), _) => Some(Clip {
                text,
                linewise: false,
            }),
            (None, own) => own.clone(),
        }
    }
}

/// Asks the terminal to put `text` on the system clipboard (OSC 52).
/// Terminals that do not support it ignore it.
fn write_osc52(text: &str) {
    let mut out = io::stdout();
    let _ = write!(out, "\x1b]52;c;{}\x07", base64(text.as_bytes())).and_then(|()| out.flush());
}

fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, &b)| n | (b as u32) << (16 - 8 * i));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_rfc_4648() {
        for (plain, encoded) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(plain.as_bytes()), encoded);
        }
    }

    #[test]
    fn own_copy_pastes_when_the_system_is_out_of_reach() {
        let mut clipboard = Clipboard::detached();
        assert_eq!(clipboard.paste(), None);
        let clip = Clip {
            text: "line\n".into(),
            linewise: true,
        };
        clipboard.copy(clip.clone());
        assert_eq!(clipboard.paste(), Some(clip));
    }
}
