//! Timings for large files: opening, highlighting, typing (against a git
//! base too), scrolling, searching and diffing, through the app as a user
//! drives it.
//!
//! Ignored by default, as they only measure. Run them optimized, one at a
//! time so they don't compete for cores:
//!
//! ```sh
//! cargo test --release perf_ -- --ignored --nocapture --test-threads=1
//! ```

use super::*;

/// Lines in the generated file: about 4 MiB of Rust, under the
/// read-only limit.
const LINES: usize = 100_000;

/// Rust with strings, comments, generics, closures and nesting, so every
/// highlighting rule gets work; `n` makes each block unique.
fn rust_block(n: usize) -> String {
    format!(
        r#"/// Doc comment for item {n}, with `code` and a [link](https://example.com).
#[derive(Debug, Clone, PartialEq)]
pub struct Item{n}<'a, T: Into<String>> {{
    name: &'a str, // trailing comment
    values: Vec<Option<T>>,
}}

impl<'a, T: Into<String> + Clone> Item{n}<'a, T> {{
    pub fn process(&self, limit: usize) -> Result<usize, String> {{
        let total = self.values.iter().filter_map(|v| v.clone()).map(|v| v.into().len()).sum::<usize>();
        if total > limit {{
            return Err(format!("item {n}: {{}} over {{limit}}", total));
        }}
        /* block comment */ Ok(total * 0x{n:x} + {n}_u32 as usize)
    }}
}}

"#
    )
}

/// A file of about `lines` lines.
fn big_rust(lines: usize) -> String {
    let per = rust_block(0).lines().count();
    (0..lines.div_ceil(per)).map(rust_block).collect()
}

/// Prints one timing line: total, and per iteration when there are several.
fn report(what: &str, n: usize, elapsed: Duration) {
    if n == 1 {
        eprintln!("perf {what:<44} {:>10.2?}", elapsed);
    } else {
        eprintln!(
            "perf {what:<44} {:>10.2?} total, {:>10.2?} each (x{n})",
            elapsed,
            elapsed / n as u32
        );
    }
}

/// Times `f` once.
fn time<R>(what: &str, f: impl FnOnce() -> R) -> R {
    let start = Instant::now();
    let result = f();
    report(what, 1, start.elapsed());
    result
}

impl Fixture {
    /// Draws frames until highlighting is done, as the event loop would.
    /// Returns the frame count.
    fn settle(&mut self) -> usize {
        for frame in 1..=100_000 {
            self.terminal
                .draw(|frame| ui::render(frame, &mut self.app))
                .unwrap();
            if !self.app.view.highlight_pending {
                return frame;
            }
        }
        panic!("highlighting never finished");
    }

    /// Draws a frame every [`HIGHLIGHT_FRAME`], as the event loop does, until
    /// the highlighting worker has finished and its lines are shown. Returns
    /// the frame count and the longest frame.
    fn colored(&mut self) -> (usize, Duration) {
        let mut worst = Duration::ZERO;
        for frame in 1..=100_000 {
            let seen = crate::syntax::progress();
            let start = Instant::now();
            self.terminal
                .draw(|frame| ui::render(frame, &mut self.app))
                .unwrap();
            worst = worst.max(start.elapsed());
            if self.app.view.highlight_pending {
                continue;
            }
            if !crate::syntax::busy() && crate::syntax::progress() == seen {
                return (frame, worst);
            }
            std::thread::sleep(HIGHLIGHT_FRAME);
        }
        panic!("highlighting never finished");
    }

    /// The big file, open and drawn, in a 160x50 window.
    fn big(name: &str) -> Self {
        let text = big_rust(LINES);
        let mut f = Self::new(name, &[("big.rs", &text)]);
        f.resize(160, 50);
        f
    }
}

#[test]
#[ignore = "timing; see the module docs"]
fn perf_open_and_first_frame() {
    let mut f = Fixture::big("perf-open");
    eprintln!(
        "perf file: {LINES} lines, {} bytes",
        fs::metadata(f.path("big.rs")).unwrap().len()
    );
    time("open a 4 MiB file", || f.open("big.rs"));
    let frames = time("first screen highlighted", || f.settle());
    eprintln!("perf   ({frames} frames)");
    // Highlighting runs from the top: the end of the file is the worst case.
    // A worker does it, the frames meanwhile staying short.
    f.key(KeyCode::End, KeyModifiers::CONTROL);
    let (frames, worst) = time("jump to the end, highlighted", || f.colored());
    eprintln!("perf   ({frames} frames, the longest {worst:.2?})");
    f.key(KeyCode::Home, KeyModifiers::CONTROL);
    time("jump back to the top", || f.settle());
}

#[test]
#[ignore = "timing; see the module docs"]
fn perf_typing() {
    let mut f = Fixture::big("perf-typing");
    f.open("big.rs");
    f.settle();
    let n = 200;

    // At the top every edit invalidates the highlighting below.
    let start = Instant::now();
    for c in "let x = 1; ".chars().cycle().take(n) {
        f.press(KeyCode::Char(c));
        f.settle();
    }
    report("type at the top, a frame per key", n, start.elapsed());

    f.key(KeyCode::End, KeyModifiers::CONTROL);
    f.colored();
    let start = Instant::now();
    for c in "let y = 2; ".chars().cycle().take(n) {
        f.press(KeyCode::Char(c));
        f.settle();
    }
    report("type at the end, a frame per key", n, start.elapsed());

    let start = Instant::now();
    for _ in 0..n {
        f.press(KeyCode::Enter);
        f.settle();
    }
    report("Enter at the end, a frame per key", n, start.elapsed());

    let start = Instant::now();
    for _ in 0..n {
        f.ctrl('z');
    }
    f.settle();
    report("undo, one frame at the end", n, start.elapsed());
}

#[test]
#[ignore = "timing; see the module docs"]
fn perf_scrolling() {
    let mut f = Fixture::big("perf-scroll");
    f.open("big.rs");
    f.settle();
    let n = 500;

    let start = Instant::now();
    for _ in 0..n {
        f.press(KeyCode::PageDown);
        f.settle();
    }
    report("Page Down, a frame per key", n, start.elapsed());

    f.app.workspace.active_mut().unwrap().set_wrap(Some(40));
    let start = Instant::now();
    for _ in 0..n {
        f.press(KeyCode::PageDown);
        f.settle();
    }
    report(
        "Page Down wrapped at 40, a frame per key",
        n,
        start.elapsed(),
    );
}

#[test]
#[ignore = "timing; see the module docs"]
fn perf_search_and_diff() {
    let text = big_rust(LINES);
    let buffer = crate::buffer::Buffer::from_str(&text);
    let n = 20;

    let start = Instant::now();
    let mut hits = 0;
    for _ in 0..n {
        hits = buffer.find_all("process", usize::MAX).len();
    }
    report(
        &format!("find all of a word ({hits} hits)"),
        n,
        start.elapsed(),
    );

    let start = Instant::now();
    for _ in 0..n {
        hits = buffer.whole_words("total", usize::MAX).len();
    }
    report(
        &format!("whole-word occurrences ({hits} hits)"),
        n,
        start.elapsed(),
    );

    // A change every thousand lines, as against a git base.
    let edited: String = text
        .lines()
        .enumerate()
        .map(|(i, line)| match i % 1000 {
            0 => format!("{line} // changed\n"),
            _ => format!("{line}\n"),
        })
        .collect();
    let hunks = time("diff against a scattered edit", || {
        crate::diff::hunks(&text, &edited)
    });
    eprintln!("perf   ({} hunks)", hunks.len());
}

#[test]
#[ignore = "timing; see the module docs"]
fn perf_typing_against_a_git_base() {
    let mut f = Fixture::big("perf-typing-git");
    f.open("big.rs");
    let text = big_rust(LINES);
    let edited: String = text
        .lines()
        .enumerate()
        .map(|(i, line)| match i % 1000 {
            0 => format!("{line} // changed\n"),
            _ => format!("{line}\n"),
        })
        .collect();
    f.app
        .workspace
        .active_mut()
        .unwrap()
        .set_git_base(Some(edited));
    f.settle();
    f.key(KeyCode::End, KeyModifiers::CONTROL);
    f.colored();
    let n = 100;
    let start = Instant::now();
    for c in "let y = 2; ".chars().cycle().take(n) {
        f.press(KeyCode::Char(c));
        f.settle();
    }
    report("type at the end with a git base", n, start.elapsed());
}
