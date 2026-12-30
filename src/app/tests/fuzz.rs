//! Random keys, clicks, pastes, resizes and commands, drawn after each: no
//! panics, and every caret inside the text. Ignored, as random commands run
//! terminals, move files to the trash and write settings: run it with
//! `HOME`, `XDG_*_HOME`, `TMPDIR` and `PATH` in a scratch folder, as
//!
//! ```sh
//! env -i HOME=$S XDG_CONFIG_HOME=$S/.config XDG_DATA_HOME=$S/.local/share \
//!     TMPDIR=$S/tmp PATH=$S/bin VCRUST_FUZZ_SEED=7 VCRUST_FUZZ_STEPS=10000 \
//!     target/debug/deps/vcrust-* --ignored --exact \
//!     app::tests::fuzz::random_input_never_panics
//! ```
//!
//! with `git` and `sh` linked in `$S/bin`. `VCRUST_FUZZ_DUMP=<step>` prints
//! the active editor's text and carets before that step; `VCRUST_FUZZ_UNDO`
//! undoes every open file all the way at the end, to the text it opened with;
//! `VCRUST_FUZZ_VARIANT=1` or `2` wraps and splits with a big CRLF file open
//! (other settings each); `VCRUST_FUZZ_PROGRESS` prints every 250th step.

use super::*;

/// Random keys reach real shells in its terminals, which run what they
/// make of them: not in the user's own home, with its shell history and
/// config. Linux: the account's home from `/etc/passwd`.
fn refuse_the_user_s_home() {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::MetadataExt;
        let uid = fs::metadata("/proc/self").map(|m| m.uid()).unwrap_or(0);
        let passwd = fs::read_to_string("/etc/passwd").unwrap_or_default();
        let account_home = passwd.lines().find_map(|line| {
            let fields: Vec<&str> = line.split(':').collect();
            (fields.get(2)?.parse::<u32>().ok()? == uid).then(|| fields.get(5).copied())?
        });
        let home = std::env::var("HOME").unwrap_or_default();
        assert!(
            !home.is_empty() && account_home.is_none_or(|own| own != home.trim_end_matches('/')),
            "run the fuzzer with HOME, XDG_*_HOME, TMPDIR and PATH in a scratch folder (see above)"
        );
    }
}

/// xorshift64*: enough to replay a seed.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[self.below(items.len())]
    }
}

const CHARS: &[char] = &[
    'a', 'b', 'x', ' ', '(', ')', '{', '}', '"', '\'', '/', '*', '<', '>', '.', ':', '\t', 'é',
    '漢', '😀', '\u{301}', '\u{200b}', '0', '9', '-', '_', '#', '!', '?', '`', '%', '\\', '|',
];

const KEYS: &[KeyCode] = &[
    KeyCode::Left,
    KeyCode::Right,
    KeyCode::Up,
    KeyCode::Down,
    KeyCode::Home,
    KeyCode::End,
    KeyCode::PageUp,
    KeyCode::PageDown,
    KeyCode::Backspace,
    KeyCode::Delete,
    KeyCode::Enter,
    KeyCode::Tab,
    KeyCode::BackTab,
    KeyCode::Esc,
    KeyCode::Insert,
];

fn random_event(rng: &mut Rng, size: (u16, u16)) -> Event {
    let modifiers =
        KeyModifiers::from_bits_truncate([0, 0, 0, 1, 2, 4, 2, 2, 3, 6, 5, 7][rng.below(12)] as u8);
    match rng.below(20) {
        0..=7 => Event::Key(KeyEvent::new(
            KeyCode::Char(rng.pick(CHARS)),
            KeyModifiers::NONE,
        )),
        8..=10 => Event::Key(KeyEvent::new(rng.pick(KEYS), modifiers)),
        11..=12 => {
            let c = (b'a' + rng.below(26) as u8) as char;
            Event::Key(KeyEvent::new(KeyCode::Char(c), modifiers))
        }
        13 => Event::Key(KeyEvent::new(
            KeyCode::F(1 + rng.below(12) as u8),
            modifiers,
        )),
        14..=18 => {
            let button = rng.pick(&[MouseButton::Left, MouseButton::Left, MouseButton::Right]);
            let kind = rng.pick(&[
                MouseEventKind::Down(button),
                MouseEventKind::Up(button),
                MouseEventKind::Drag(button),
                MouseEventKind::Moved,
                MouseEventKind::ScrollDown,
                MouseEventKind::ScrollUp,
            ]);
            Event::Mouse(MouseEvent {
                kind,
                column: rng.below(size.0 as usize + 2) as u16,
                row: rng.below(size.1 as usize + 2) as u16,
                modifiers: KeyModifiers::from_bits_truncate(rng.pick(&[0, 0, 0, 1, 2, 4])),
            })
        }
        _ => Event::Paste(rng.pick(&["x", "a\nb\r\nc", "\t漢😀\n", ""]).to_string()),
    }
}

#[test]
#[ignore]
fn random_input_never_panics() {
    refuse_the_user_s_home();
    let seed: u64 = std::env::var("VCRUST_FUZZ_SEED")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(1);
    let steps: usize = std::env::var("VCRUST_FUZZ_STEPS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(3000);
    let mut fx = Fixture::with_git(
        &format!("fuzz-{seed}"),
        &[
            ("main.rs", RUST),
            ("notes.md", "# Title\n\n- item\n\n```rust\nfn x() {}\n```\n"),
            ("data.json", "{\"a\": [1, 2, {\"b\": null}]}\n"),
            ("wide.txt", "漢字 😀 e\u{301}\ttab\r\nline\r\n"),
            ("dir/inner.py", "def f():\n    return 1\n"),
            (
                ".vscode/launch.json",
                r#"{"configurations": [
                    {"name": "Good", "type": "mock", "request": "launch",
                     "program": "${workspaceFolder}/prog"},
                    {"name": "Arrays", "type": "mock", "request": "launch",
                     "program": "${workspaceFolder}/arrays"}]}"#,
            ),
        ],
    )
    .expect("git")
    .with_mock_lsp();
    // Other settings and a bigger, CRLF file shown, split, by variant.
    let variant: usize = std::env::var("VCRUST_FUZZ_VARIANT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    if variant > 0 {
        let big: String = (0..3000)
            .map(|i| format!("    line {i} {{ (\"x\") }} 漢\t// TODO {i}\r\n"))
            .collect();
        std::fs::write(fx.path("big.rs"), big).unwrap();
        settings::apply(match variant {
            1 => settings::Settings {
                word_wrap: "on".into(),
                render_whitespace: "all".into(),
                line_numbers: "relative".into(),
                tab_size: 3,
                insert_spaces: false,
                ..Default::default()
            },
            _ => settings::Settings {
                word_wrap: "bounded".into(),
                word_wrap_column: 7,
                minimap: true,
                sticky_scroll: true,
                smooth_scrolling: false,
                cursor_surrounding_lines: 5,
                ..Default::default()
            },
        });
    }
    // The mock debug adapter, for any type.
    fx.app.dap.set_configs(vec![crate::dap::mock::config()]);
    fx.open("main.rs");
    if variant > 0 {
        fx.app.run_command(crate::commands::Command::SplitEditor);
        fx.open("big.rs");
        fx.open("wide.txt");
    }
    let commands = crate::commands::Command::ALL;
    let mut rng = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let mut size = (100u16, 30u16);
    let mut log: Vec<String> = Vec::new();
    let mut debugging = 0;
    let mut first: std::collections::HashMap<PathBuf, (usize, String)> = Default::default();
    for step in 0..steps {
        // Each open file's text when it was first seen open, with nothing to
        // undo (not one saved as, renamed, or open again).
        let open: Vec<PathBuf> = fx
            .app
            .workspace
            .docs()
            .iter()
            .filter_map(|ed| ed.buffer.path().map(Path::to_path_buf))
            .collect();
        first.retain(|path, _| open.contains(path));
        for ed in fx.app.workspace.docs() {
            if let Some(path) = ed.buffer.path().filter(|_| ed.undo_empty()) {
                first
                    .entry(path.to_path_buf())
                    .or_insert_with(|| (step, ed.buffer.contents()));
            }
        }
        if rng.below(150) == 0 {
            size = (
                rng.pick(&[1, 5, 20, 40, 80, 100, 200]),
                rng.pick(&[1, 3, 8, 15, 30, 60]),
            );
            fx.resize(size.0, size.1);
            log.push(format!("{step}: resize {size:?}"));
        }
        // Every feature, not only those keys reach.
        let command = (rng.below(25) == 0).then(|| rng.pick(&commands));
        if step % 250 == 0 && std::env::var("VCRUST_FUZZ_PROGRESS").is_ok() {
            eprintln!("PROGRESS step {step} at {:?}", std::time::Instant::now());
        }
        let event = random_event(&mut rng, size);
        match command {
            Some(command) => log.push(format!("{step}: command {command:?}")),
            None => log.push(format!("{step}: {event:?}")),
        }
        if std::env::var("VCRUST_FUZZ_DUMP").is_ok_and(|d| d == step.to_string())
            && let Some(ed) = fx.app.workspace.active()
        {
            let carets: Vec<_> = ed.carets().iter().map(|c| (c.cursor, c.anchor)).collect();
            eprintln!(
                "DUMP {:?} cursor {:?} anchor {:?} carets {carets:?}\n{:?}",
                ed.buffer.name(),
                ed.cursor(),
                ed.selection(),
                ed.buffer.contents()
            );
        }
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            fx.app.track_blame();
            fx.app.sync_lsp();
            fx.app.track_code_actions();
            fx.app.ask_code_actions();
            match command {
                Some(command) => fx.app.run_command(command),
                None => {
                    let _ = fx.app.handle(AppEvent::Input(event));
                }
            }
            // Files are browsed in its own folder only: no other is to be
            // edited and saved.
            let away = |quick: &crate::quick::QuickOpen| {
                quick
                    .browsed_folder()
                    .is_some_and(|folder| !folder.starts_with(&fx.root))
            };
            if fx.app.quick.as_ref().is_some_and(away) {
                fx.app.quick = None;
            }
            while let Ok(event) = fx.events.try_recv() {
                let _ = fx.app.handle(event);
            }
            if rng.below(10) == 0 {
                fx.app.show_hover();
            }
            // Bursts of events are handled before one draw: clicks land on
            // what was drawn before.
            if rng.below(10) >= 3 {
                fx.terminal
                    .draw(|frame| ui::render(frame, &mut fx.app))
                    .unwrap();
            }
        }));
        let invalid = fx.app.workspace.active().and_then(|ed| {
            let lines = ed.buffer.len_lines();
            ed.invalid_position()
                .map(|what| format!("{what} in {lines} lines"))
        });
        if let Some(what) = invalid {
            let tail = log[log.len().saturating_sub(25)..].join("\n");
            panic!("seed {seed}: {what} after step {step}; last events:\n{tail}");
        }
        if result.is_err() {
            let tail = log[log.len().saturating_sub(25)..].join("\n");
            panic!("seed {seed} panicked at step {step}; last events:\n{tail}");
        }
        debugging += usize::from(fx.app.dap.state().is_some());
        if fx.app.should_quit {
            fx.app.should_quit = false;
        }
    }
    eprintln!("seed {seed}: {debugging} of {steps} steps debugging");
    // Undone all the way, each is as it was.
    if std::env::var("VCRUST_FUZZ_UNDO").is_ok() {
        for ed in fx.app.workspace.docs_mut() {
            let Some((since, text)) = ed.buffer.path().and_then(|p| first.get(p)).cloned() else {
                continue;
            };
            let mut undone = 0;
            while ed.undo() && undone < 100_000 {
                undone += 1;
            }
            assert_eq!(
                ed.buffer.contents(),
                text,
                "seed {seed}: {} undone {undone} times, open since step {since}",
                ed.buffer.name()
            );
        }
    }
}
