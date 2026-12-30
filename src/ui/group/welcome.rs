//! The welcome page, when no tab is open.

use super::*;

/// No tab open: the cassette (or logo) over the start keys.
pub(super) fn render_welcome(frame: &mut Frame, app: &mut App, area: Rect) {
    let key = |k: &'static str, what: &'static str| {
        Line::from(vec![
            Span::styled(
                format!("{k:>13}  "),
                Style::new().fg(theme::palette().emphasis),
            ),
            Span::styled(
                format!("{what:<16}"),
                Style::new().fg(theme::palette().border),
            ),
        ])
    };
    let keys = vec![
        key("Ctrl+O", "Open a file"),
        key("Ctrl+K Ctrl+O", "Open a folder"),
        key("Ctrl+N", "New file"),
        key("Ctrl+P", "Go to file"),
        key("Ctrl+B", "Toggle sidebar"),
        key("Ctrl+Q", "Eject"),
    ];
    // Read the shelf when the page appears; after the last tab closed, eject:
    // the cassette slides in (`vcrust.ejectAnimation`).
    if app.welcome_since.is_none() {
        app.welcome_recent = app.recent_folders();
        app.welcome_slid = std::mem::take(&mut app.tabs_drawn)
            && crate::settings::current().eject_animation
            && !cassette::still();
    }
    let shown = app
        .welcome_recent
        .len()
        .min(crate::settings::current().recent_folders as usize);
    let since = *app.welcome_since.get_or_insert_with(Instant::now);
    // By room: cassette over shelf, beside it, logo over it, cassette alone,
    // logo alone.
    let keys_h = keys.len() as u16;
    let (w, h) = (area.width, area.height);
    let (cw, ch) = (cassette::WIDTH, cassette::HEIGHT);
    let shelf_h = match shown {
        0 => 0,
        n => n as u16 + 1,
    };
    let shelf = shelf_h > 0;
    let (art, shelf, side) = if shelf && w >= cw && h >= ch + 1 + shelf_h + 1 + keys_h {
        (ch, true, false)
    } else if shelf && w >= 2 * cw + 4 && h >= ch.max(shelf_h) + 1 + keys_h {
        (ch, true, true)
    } else if shelf && w >= cw && h >= 1 + 1 + shelf_h + 1 + keys_h {
        (1, true, false)
    } else if w >= cw && h >= ch + 1 + keys_h {
        (ch, false, false)
    } else {
        (1, false, false)
    };
    let top_h = match (shelf, side) {
        (true, true) => ch.max(shelf_h),
        (true, false) => art + 1 + shelf_h,
        _ => art,
    };
    let [_, middle, _] = Layout::vertical([
        Constraint::Fill(1),
        Constraint::Length(top_h + 1 + keys_h),
        Constraint::Fill(1),
    ])
    .areas(area);
    let [top, _, below] = Layout::vertical([
        Constraint::Length(top_h),
        Constraint::Length(1),
        Constraint::Fill(1),
    ])
    .areas(middle);
    // Art and shelf positions.
    let (art_x, shelf_at) = if side {
        let x = top.x + (top.width - 2 * cw - 4) / 2;
        (x, (x + cw + 4, top.y + (ch - shelf_h.min(ch)) / 2))
    } else {
        let x = top.x + top.width.saturating_sub(cw) / 2;
        (x, (x, top.y + art + 1))
    };
    if shelf {
        app.view.tapes =
            cassette::render_shelf(frame.buffer_mut(), shelf_at, &app.welcome_recent[..shown]);
    }
    let top = Rect::new(top.x, top.y, top.width, art);
    if art == 1 {
        frame.render_widget(Line::from(logo_spans("▶ VCRUST")).centered(), top);
    } else {
        // Still: rewound.
        let still = cassette::still();
        let elapsed = since.elapsed();
        let tape = cassette::Tape::at(if still {
            Duration::ZERO
        } else {
            cassette::tape_time(elapsed, app.welcome_slid)
        });
        match cassette::slide_left(elapsed).filter(|_| app.welcome_slid) {
            // From just above the editor down to its place.
            Some(left) => {
                let way = top.y - area.y + ch;
                let up = (way as f32 * left).round() as u16;
                cassette::render_clipped(frame.buffer_mut(), (art_x, top.y), up, tape, area);
            }
            None => cassette::render(frame.buffer_mut(), (art_x, top.y), tape),
        }
        app.view.welcome_animating = !still;
    }
    frame.render_widget(Paragraph::new(keys).centered(), below);
}
