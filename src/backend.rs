//! The terminal backend: crossterm's, placing the cursor again after any cell
//! whose width terminals may not agree on.
//!
//! ratatui writes a run of changed cells with one cursor move, trusting the
//! terminal to advance by each symbol's width as `unicode-width` counts it.
//! Terminals and fonts disagree on symbols and emoji: kitty draws `✍` two
//! cells wide, `unicode-width` counts one. The rest of the run then lands a
//! column right, over the scrollbar and the frame, and stays there: ratatui
//! won't redraw cells it thinks unchanged. Moved to after such a cell, the
//! next one is where ratatui thinks; at worst the symbol is clipped.
//!
//! Each frame is also one synchronized update (mode 2026: the terminal shows
//! it whole), with the cursor hidden while cells are written and shown only
//! once back on the caret: else a frame changing a cell on every row (the
//! column highlight) shows the cursor running down the rows.

use std::io::{Stdout, Write};

use ratatui::{
    Terminal,
    backend::{Backend, ClearType, CrosstermBackend, WindowSize},
    buffer::Cell,
    layout::{Position, Size},
};

/// The terminal VCRust draws to.
pub type Screen = Terminal<Anchored<CrosstermBackend<Stdout>>>;

/// Begins and ends a synchronized update; terminals without one ignore it.
const BEGIN_SYNC: &[u8] = b"\x1b[?2026h";
const END_SYNC: &[u8] = b"\x1b[?2026l";

/// A backend whose runs of cells end after each unsure one, drawing each
/// frame as one update.
#[derive(Debug)]
pub struct Anchored<B> {
    inner: B,
    /// Cells were written since the last flush.
    in_frame: bool,
    /// The cursor is to show once placed.
    show: bool,
}

impl<B> Anchored<B> {
    pub fn new(inner: B) -> Self {
        Self {
            inner,
            in_frame: false,
            show: false,
        }
    }
}

impl<B: Backend + Write> Backend for Anchored<B>
where
    B::Error: From<std::io::Error>,
{
    type Error = B::Error;

    fn draw<'a, I>(&mut self, content: I) -> Result<(), Self::Error>
    where
        I: Iterator<Item = (u16, u16, &'a Cell)>,
    {
        // A frame starts with its cells (ratatui writes them first).
        if !self.in_frame {
            self.in_frame = true;
            self.inner.write_all(BEGIN_SYNC)?;
            self.inner.hide_cursor()?;
        }
        let cells: Vec<_> = content.collect();
        let mut run = Vec::new();
        let mut i = 0;
        while i < cells.len() {
            let (x, y, cell) = cells[i];
            i += 1;
            if !unsure(cell.symbol()) {
                run.push(cells[i - 1]);
                continue;
            }
            // Each draw starts with a move to its first cell.
            if !run.is_empty() {
                self.inner.draw(run.drain(..))?;
            }
            // Its neighbour first, so a terminal drawing it two wide shows
            // it whole over that cell rather than have the neighbour cut it.
            if let Some(&next) = cells.get(i).filter(|n| (n.0, n.1) == (x + 1, y)) {
                self.inner.draw(std::iter::once(next))?;
                i += 1;
            }
            self.inner.draw(std::iter::once((x, y, cell)))?;
        }
        if run.is_empty() {
            Ok(())
        } else {
            self.inner.draw(run.into_iter())
        }
    }

    fn append_lines(&mut self, n: u16) -> Result<(), Self::Error> {
        self.inner.append_lines(n)
    }

    fn hide_cursor(&mut self) -> Result<(), Self::Error> {
        self.show = false;
        self.inner.hide_cursor()
    }

    /// In a frame, once the cursor is placed: ratatui shows it first.
    fn show_cursor(&mut self) -> Result<(), Self::Error> {
        if self.in_frame {
            self.show = true;
            return Ok(());
        }
        self.inner.show_cursor()
    }

    fn get_cursor_position(&mut self) -> Result<Position, Self::Error> {
        self.inner.get_cursor_position()
    }

    fn set_cursor_position<P: Into<Position>>(&mut self, position: P) -> Result<(), Self::Error> {
        self.inner.set_cursor_position(position)?;
        if std::mem::take(&mut self.show) {
            self.inner.show_cursor()?;
        }
        Ok(())
    }

    fn clear(&mut self) -> Result<(), Self::Error> {
        self.inner.clear()
    }

    fn clear_region(&mut self, clear_type: ClearType) -> Result<(), Self::Error> {
        self.inner.clear_region(clear_type)
    }

    fn size(&self) -> Result<Size, Self::Error> {
        self.inner.size()
    }

    fn window_size(&mut self) -> Result<WindowSize, Self::Error> {
        self.inner.window_size()
    }

    fn flush(&mut self) -> Result<(), Self::Error> {
        if std::mem::take(&mut self.show) {
            self.inner.show_cursor()?;
        }
        if std::mem::take(&mut self.in_frame) {
            self.inner.write_all(END_SYNC)?;
        }
        Backend::flush(&mut self.inner)
    }
}

/// A symbol terminals may draw wider or narrower than ratatui counts it:
/// anything from U+2000 on (symbols, emoji, icons, CJK) but box drawing and
/// block elements, which the frame is made of and which all draw one wide.
/// Escapes (links, undercurl) are ASCII, so pass.
fn unsure(symbol: &str) -> bool {
    symbol
        .chars()
        .any(|c| c >= '\u{2000}' && !('\u{2500}'..='\u{259F}').contains(&c))
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, io::Write, rc::Rc};

    use ratatui::{Terminal, TerminalOptions, Viewport, backend::CrosstermBackend, layout::Rect};

    use super::*;

    #[test]
    fn unsure_symbols_are_symbols_and_emoji() {
        for sure in ["a", "é", "│", "▐", "━", "█", ""] {
            assert!(!unsure(sure), "{sure}");
        }
        for unsure_one in ["✍", "⚠", "📼", "日", "\u{e5ff}", "•", "→"] {
            assert!(unsure(unsure_one), "{unsure_one}");
        }
    }

    #[derive(Clone, Default)]
    struct Out(Rc<RefCell<Vec<u8>>>);

    impl Write for Out {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.borrow_mut().extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn the_cursor_moves_again_after_an_unsure_symbol() {
        let out = Out::default();
        let backend = Anchored::new(CrosstermBackend::new(out.clone()));
        let options = TerminalOptions {
            viewport: Viewport::Fixed(Rect::new(0, 0, 6, 1)),
        };
        let mut terminal = Terminal::with_options(backend, options).unwrap();
        terminal
            .draw(|frame| {
                frame.render_widget("a✍bc", frame.area());
            })
            .unwrap();
        let written = String::from_utf8(out.0.borrow().clone()).unwrap();
        // `b` first, then `✍` back at column 2, then `c` with a move of its
        // own to column 4 (1-based `CSI 1;4H`).
        let (b, pen, c) = (
            written.find('b').unwrap(),
            written.find('✍').unwrap(),
            written.find('c').unwrap(),
        );
        assert!(b < pen && pen < c, "{written:?}");
        let between = &written[pen..c];
        assert!(between.contains("\x1b[1;4H"), "{written:?}");
    }

    #[test]
    fn a_frame_is_one_update_with_the_cursor_shown_only_on_the_caret() {
        let out = Out::default();
        let backend = Anchored::new(CrosstermBackend::new(out.clone()));
        let options = TerminalOptions {
            viewport: Viewport::Fixed(Rect::new(0, 0, 6, 3)),
        };
        let mut terminal = Terminal::with_options(backend, options).unwrap();
        terminal
            .draw(|frame| {
                frame.render_widget("a\nb\nc", frame.area());
                frame.set_cursor_position((4, 1));
            })
            .unwrap();
        let written = String::from_utf8(out.0.borrow().clone()).unwrap();
        let at = |needle: &str| written.rfind(needle).expect(needle);
        assert!(written.starts_with("\x1b[?2026h\x1b[?25l"), "{written:?}");
        assert!(written.ends_with("\x1b[?2026l"), "{written:?}");
        // Cells, then the move to the caret, then shown.
        assert!(at("c") < at("\x1b[2;5H"), "{written:?}");
        assert!(at("\x1b[2;5H") < at("\x1b[?25h"), "{written:?}");
        assert_eq!(written.matches("\x1b[?25h").count(), 1, "{written:?}");

        // Outside a frame (leaving), at once.
        out.0.borrow_mut().clear();
        terminal.show_cursor().unwrap();
        assert_eq!(
            String::from_utf8(out.0.borrow().clone()).unwrap(),
            "\x1b[?25h"
        );
    }

    /// A terminal that draws `✍` two wide, as kitty: `日` stands in for it.
    fn as_kitty(out: &Out, parser: &mut vt100::Parser) {
        let written = String::from_utf8(std::mem::take(&mut *out.0.borrow_mut())).unwrap();
        parser.process(written.replace('✍', "日").as_bytes());
    }

    #[test]
    fn a_wider_drawn_symbol_shifts_nothing_after_it() {
        let out = Out::default();
        let backend = Anchored::new(CrosstermBackend::new(out.clone()));
        let options = TerminalOptions {
            viewport: Viewport::Fixed(Rect::new(0, 0, 8, 1)),
        };
        let mut terminal = Terminal::with_options(backend, options).unwrap();
        let one = std::num::NonZeroU16::MIN;
        let mut parser = vt100::Parser::new(one, std::num::NonZeroU16::new(8).unwrap(), 0);
        for text in ["xxxxxxx│", "a✍ bcde│"] {
            terminal
                .draw(|frame| frame.render_widget(text, frame.area()))
                .unwrap();
            as_kitty(&out, &mut parser);
        }
        // The symbol whole over the blank after it, the rest where it was.
        assert_eq!(parser.screen().contents(), "a日bcde│");
    }
}
