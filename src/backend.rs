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

use std::io::Stdout;

use ratatui::{
    Terminal,
    backend::{Backend, ClearType, CrosstermBackend, WindowSize},
    buffer::Cell,
    layout::{Position, Size},
};

/// The terminal VCRust draws to.
pub type Screen = Terminal<Anchored<CrosstermBackend<Stdout>>>;

/// A backend whose runs of cells end after each unsure one.
#[derive(Debug)]
pub struct Anchored<B>(pub B);

impl<B: Backend> Backend for Anchored<B> {
    type Error = B::Error;

    fn draw<'a, I>(&mut self, content: I) -> Result<(), Self::Error>
    where
        I: Iterator<Item = (u16, u16, &'a Cell)>,
    {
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
                self.0.draw(run.drain(..))?;
            }
            // Its neighbour first, so a terminal drawing it two wide shows
            // it whole over that cell rather than have the neighbour cut it.
            if let Some(&next) = cells.get(i).filter(|n| (n.0, n.1) == (x + 1, y)) {
                self.0.draw(std::iter::once(next))?;
                i += 1;
            }
            self.0.draw(std::iter::once((x, y, cell)))?;
        }
        if run.is_empty() {
            Ok(())
        } else {
            self.0.draw(run.into_iter())
        }
    }

    fn append_lines(&mut self, n: u16) -> Result<(), Self::Error> {
        self.0.append_lines(n)
    }

    fn hide_cursor(&mut self) -> Result<(), Self::Error> {
        self.0.hide_cursor()
    }

    fn show_cursor(&mut self) -> Result<(), Self::Error> {
        self.0.show_cursor()
    }

    fn get_cursor_position(&mut self) -> Result<Position, Self::Error> {
        self.0.get_cursor_position()
    }

    fn set_cursor_position<P: Into<Position>>(&mut self, position: P) -> Result<(), Self::Error> {
        self.0.set_cursor_position(position)
    }

    fn clear(&mut self) -> Result<(), Self::Error> {
        self.0.clear()
    }

    fn clear_region(&mut self, clear_type: ClearType) -> Result<(), Self::Error> {
        self.0.clear_region(clear_type)
    }

    fn size(&self) -> Result<Size, Self::Error> {
        self.0.size()
    }

    fn window_size(&mut self) -> Result<WindowSize, Self::Error> {
        self.0.window_size()
    }

    fn flush(&mut self) -> Result<(), Self::Error> {
        self.0.flush()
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
        let backend = Anchored(CrosstermBackend::new(out.clone()));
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

    /// A terminal that draws `✍` two wide, as kitty: `日` stands in for it.
    fn as_kitty(out: &Out, parser: &mut vt100::Parser) {
        let written = String::from_utf8(std::mem::take(&mut *out.0.borrow_mut())).unwrap();
        parser.process(written.replace('✍', "日").as_bytes());
    }

    #[test]
    fn a_wider_drawn_symbol_shifts_nothing_after_it() {
        let out = Out::default();
        let backend = Anchored(CrosstermBackend::new(out.clone()));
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
