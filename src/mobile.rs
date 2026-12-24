//! Touch presentation and controls; all orders still go through the shared App/Game.
use super::*;
use crate::ui::{Icon, Style};

// Near-neutral ink and soft edge washes leave the alpine scene visible.
const INK: Color = Color::new(239, 239, 234, 255);
const SOFT: Color = Color::new(195, 205, 206, 255);
const SHADE: Color = Color::new(11, 17, 21, 255);
const HAIRLINE: Color = Color::new(202, 215, 214, 45);
const TRANSPARENT: Color = Color::new(0, 0, 0, 0);

impl Layout {
    #[cfg(any(target_os = "emscripten", test))]
    pub(super) fn for_touch(w: i32, h: i32) -> Self {
        let landscape = w >= 500 && w > h;
        let board = if landscape {
            Rectangle::new(8., 8., (w - 264).max(1) as f32, (h - 16).max(1) as f32)
        } else {
            Rectangle::new(8., 64., (w - 16).max(1) as f32, (h - 176).max(1) as f32)
        };
        Self {
            center: Vector2::new(board.x + board.width / 2., board.y + board.height / 2.),
            // Radius-five flat-top board: 17 radii wide and 11*sqrt(3) high.
            radius: (board.width / 17.).min(board.height / (11. * SQRT3)),
            panel_x: if landscape { w - 248 } else { 8 },
            width: w,
            height: h,
            touch: true,
            board,
        }
    }
}

fn landscape(l: Layout) -> bool {
    l.width >= 500 && l.width > l.height
}

fn bounds(x: i32, y: i32, w: i32, h: i32) -> Rectangle {
    Rectangle::new(x as f32, y as f32, w as f32, h as f32)
}

fn point(x: i32, y: i32) -> Vector2 {
    Vector2::new(x as f32, y as f32)
}

fn centered(d: &mut Canvas<'_, '_>, text: &str, x: i32, y: i32, size: i32, color: Color) {
    d.draw_text(text, x - d.measure_text(text, size) / 2, y, size, color);
}

fn heading(
    d: &mut Canvas<'_, '_>,
    text: &str,
    (x, y): (i32, i32),
    width: i32,
    size: i32,
    min: i32,
    color: Color,
) {
    let size = (min..=size)
        .rev()
        .find(|&size| d.title_width(text, size) <= width)
        .unwrap_or(min);
    if d.title_width(text, size) <= width {
        d.title(text, x, y, size, color);
    } else {
        fit_line(d, text, x, y, width, size, color);
    }
}

fn lines(text: &str, width: i32, measure: impl Fn(&str) -> i32) -> Vec<String> {
    let mut result = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        let candidate = if line.is_empty() {
            word.into()
        } else {
            format!("{line} {word}")
        };
        if !line.is_empty() && measure(&candidate) > width {
            result.push(std::mem::take(&mut line));
            line.push_str(word);
        } else {
            line = candidate;
        }
    }
    if !line.is_empty() {
        result.push(line);
    }
    result
}

// Scale only when a block does not fit, and return the next line's y so a
// secondary note is drawn only when it actually fits.
fn copy(
    d: &mut Canvas<'_, '_>,
    text: &str,
    (x, y): (i32, i32),
    (width, end): (i32, i32),
    sizes: (i32, i32),
    leading: i32,
    tint: Color,
) -> i32 {
    let (mut size, mut wrapped) = (sizes.1, Vec::new());
    for step in (sizes.1..=sizes.0).rev() {
        size = step;
        wrapped = lines(text, width, |line| d.measure_text(line, size));
        let rows = wrapped.len() as i32;
        if y + rows * size + (rows - 1).max(0) * leading <= end {
            break;
        }
    }
    let rows = ((end - y + leading) / (size + leading)).max(0) as usize;
    let used = rows.min(wrapped.len());
    for (i, line) in wrapped.iter().take(used).enumerate() {
        let line = if i + 1 == rows && wrapped.len() > rows {
            format!("{line} {}", wrapped[i + 1])
        } else {
            line.clone()
        };
        fit_line(
            d,
            &line,
            x,
            y + i as i32 * (size + leading),
            width,
            size,
            tint,
        );
    }
    y + used as i32 * (size + leading)
}

pub(super) fn draw_too_small(d: &mut Canvas<'_, '_>, l: Layout, online: bool) {
    if l.width < 32 || l.height < 32 {
        return;
    }
    let w = (l.width - 24).min(390);
    let x = (l.width - w) / 2;
    let y = (l.height / 2 - 43).max(5);
    d.draw_rectangle(0, 0, l.width, l.height, SHADE.alpha(0.7));
    heading(d, "More room needed", (x, y), w, 28, 16, INK);
    copy(
        d,
        if online {
            "Online play continues. Turn the phone upright or try fullscreen to make room for the board."
        } else {
            "Your game is paused. Turn the phone upright or try fullscreen to make room for the board."
        },
        (x, y + 34),
        (w, l.height - 5),
        (17, 13),
        4,
        SOFT,
    );
}

fn counting_down(app: &App) -> bool {
    !app.frozen() && app.game.outcome == Outcome::Playing && app.game.now() < game::START_DELAY
}

fn power_status(app: &App, side: Side) -> String {
    format!(
        "{}: {}/{} free power",
        side.name(),
        app.game.power_free(side),
        game::POWER_LIMIT
    )
}

fn next_landing(app: &App) -> Option<String> {
    if app.game.outcome != Outcome::Playing {
        return None;
    }
    let eta = |side| {
        (app.game.power_free(side) == 0)
            .then(|| app.landing_times(side).min())
            .flatten()
            .map(seconds_label)
    };
    match (eta(Side::White), eta(Side::Black)) {
        (Some(white), Some(black)) => Some(format!("Next landing: White {white} · Black {black}")),
        (Some(white), None) => Some(format!("Next landing: White {white}")),
        (None, Some(black)) => Some(format!("Next landing: Black {black}")),
        (None, None) => None,
    }
}

fn selected_cost(app: &App) -> Option<String> {
    let unit = app.selected_unit(app.touch_side)?;
    (!unit.marching()).then(|| format!("Cost: {} power", unit.piece.kind.power()))
}

fn touch_notice(app: &App) -> Option<&str> {
    (app.notice_kind != NoticeKind::Guidance && !app.notice.trim().is_empty())
        .then_some(app.notice.as_str())
}

fn touch_detail<'a>(app: &'a App, guidance: &'static str) -> &'a str {
    if app.game.outcome == Outcome::Playing {
        // Freezing play also freezes its notices: a capture or rejected order does
        // not become less relevant just because the user pauses to read it.
        touch_notice(app)
            .filter(|_| {
                // The paused heading no longer shows the selected unit's order.
                app.frozen()
                    || !app
                        .selected_unit(app.touch_side)
                        .is_some_and(|u| app.notice_repeats_travel(u))
            })
            .unwrap_or(guidance)
    } else {
        guidance
    }
}

fn touch_movement(app: &App) -> Option<&'static str> {
    let side = app.touch_side;
    let unit = app.selected_unit(side)?;
    if app.frozen()
        || app.game.outcome != Outcome::Playing
        || unit.marching()
        || app.targets(side).is_empty()
        || app.game.power_free(side) < unit.piece.kind.power()
    {
        return None;
    }
    Some(match unit.piece.kind {
        Kind::King => "Step to any touching tile.",
        Kind::Pawn => "Step to one of three forward tiles.",
        Kind::Knight => "Jump two tiles; pass over pieces.",
        Kind::Bishop => "Walk up to two steps; may turn.",
        Kind::Rook => "Slide in a straight line.",
        Kind::Queen => "Slide straight or walk up to two steps.",
    })
}

fn touch_action(app: &App) -> (String, &'static str) {
    let side = app.touch_side;
    if app.online_side().is_some() {
        if app.modal != Modal::None {
            return ("Match controls".into(), "Menus don't pause online play.");
        }
        if !app.online_can_input() {
            return ("Input unavailable".into(), "Check the online status above.");
        }
    }
    if app.frozen() {
        return (
            format!("{} orders on hold", side.name()),
            if app.modal != Modal::None {
                "Close the menu to return to the board."
            } else if app.focus_paused && app.paused {
                "Tap to refocus, then tap Resume."
            } else if app.focus_paused {
                "Tap here to return to the game."
            } else {
                "Tap Resume to continue."
            },
        );
    }
    let Some(u) = app.selected_unit(side) else {
        return (
            format!("Tap a {} piece", side.name()),
            if counting_down(app) {
                "Preview moves until the start."
            } else {
                "Then tap a marked tile to move."
            },
        );
    };
    let piece = format!("{} {}", side.name(), u.piece.kind.name());
    if let Some(to) = u.waypoints().last() {
        let promotion = u.promoting_to().map_or("", |kind| match kind {
            Kind::Queen => "=Q",
            Kind::Rook => "=R",
            Kind::Bishop => "=B",
            Kind::Knight => "=N",
            _ => "",
        });
        let len = u.queued().len();
        let limit = game::QUEUE_LIMIT;
        let landing = format!(
            "{}{promotion} / {}",
            to.label(),
            seconds_label(u.remaining_ms())
        );
        let heading = if len == 0 {
            format!("{piece} to {landing} · {len}/{limit}")
        } else {
            format!("Lands {landing} · {len}/{limit} queued")
        };
        let can_append = app.can_target(side) && !app.targets(side).is_empty();
        let guidance = match (len, can_append) {
            (0, true) => "Tap a mark to queue a move.",
            (0, false) => "No legal follow-up.",
            (n, _) if n >= limit => "Queue full. Tap a number to trim.",
            (_, true) => "Tap a mark to add; tap a number to trim.",
            (_, false) => "No legal follow-up. Tap a number to trim.",
        };
        return (heading, guidance);
    }
    if app.targets(side).is_empty() {
        (format!("{piece}: No legal moves"), "Tap another piece.")
    } else if app.game.now() < game::START_DELAY {
        (
            format!("{piece}: Wait for start"),
            "Hollow markers preview destinations.",
        )
    } else if !app.can_start(side) {
        (
            format!("{piece}: Not enough power"),
            "Wait or select a mover to queue.",
        )
    } else {
        (
            format!("{piece}: Choose a tile"),
            "Tap a dot to move or a ring to capture.",
        )
    }
}

fn travel_timing(app: &App) -> Option<&'static str> {
    let side = app.touch_side;
    let unit = app.selected_unit(side)?;
    if !app.can_start(side) || app.targets(side).is_empty() || unit.marching() {
        return None;
    }
    Some(match unit.piece.kind {
        Kind::King => "0.8s per step",
        Kind::Knight => "Jump: 1.2s",
        _ => "1.2s per step",
    })
}

fn player_status(app: &App, d: &mut Canvas<'_, '_>, side: Side, x: i32, y: i32, width: i32) {
    d.piece(
        Piece {
            side,
            kind: Kind::King,
        },
        point(x + 8, y + 8),
        12.,
    );
    let ink = if app.touch_side == side { INK } else { SOFT };
    let label = power_status(app, side);
    let size = (11..=15)
        .rev()
        .find(|&size| d.measure_text(&label, size) <= width - 21)
        .unwrap_or(11);
    fit_line(d, &label, x + 21, y, width - 21, size, ink);
}

fn board_bottom(l: Layout) -> i32 {
    (l.center.y + l.radius * 5.5 * SQRT3).ceil() as i32
}

fn context_area(l: Layout) -> Rectangle {
    let end = l.height - 59;
    if landscape(l) {
        let x = l.panel_x + 8;
        let y = (end - 120).max(103);
        bounds(x, y, l.width - 16 - x, end - y)
    } else {
        let y = (board_bottom(l) + 4).max(end - 91);
        let width = (l.width - 24).min(560);
        bounds((l.width - width) / 2, y, width, end - y)
    }
}

fn context_type(height: i32, wide: bool) -> (i32, i32, usize) {
    let (title, body) = if height < 64 {
        (16, 13)
    } else if wide {
        (19, 14)
    } else {
        (22, 14)
    };
    let rows = ((height - title + 1) / (body + 2)).max(0) as usize;
    (title, body, rows)
}

fn draw_context(app: &App, d: &mut Canvas<'_, '_>, area: Rectangle, wide: bool) {
    let (x, y, w, h) = (
        area.x as i32,
        area.y as i32,
        area.width as i32,
        area.height as i32,
    );
    let (title_size, body_size, max_rows) = context_type(h, wide);
    let pitch = body_size + 2;
    let title_gap = title_size + 1;
    let (hint, guidance) = touch_action(app);
    let detail = touch_detail(app, guidance);
    let notice = (detail != guidance).then_some(detail);
    let important = matches!(
        app.notice_kind,
        NoticeKind::MajorEvent | NoticeKind::Rejection
    );
    let notice_ink = if important { WARNING } else { INK };
    let movement = touch_movement(app);
    let timing = travel_timing(app);
    let landing = next_landing(app);

    let mut rows = Vec::with_capacity(max_rows);
    let mut add = |text: &str, tint| {
        let room = max_rows - rows.len();
        if room == 0 {
            return;
        }
        let text = if room == 1 && text.contains(" intercepted. ") && d.measure_text(text, 12) > w {
            "Pieces intercepted. See Recent events in Menu."
        } else {
            text
        };
        let size = (12..=body_size)
            .rev()
            .find(|&size| d.measure_text(text, size) <= w)
            .unwrap_or(if room == 1 { 11 } else { body_size });
        let wrapped = lines(text, w, |line| d.measure_text(line, size));
        for (i, line) in wrapped.iter().take(room).enumerate() {
            if i + 1 == room && wrapped.len() > room {
                rows.push((format!("{line} {}", wrapped[i + 1]), size, tint));
            } else {
                rows.push((line.clone(), size, tint));
            }
        }
    };
    // Preserve captures, promotions and rejections before spending rows on hints.
    if important && let Some(notice) = notice {
        add(notice, notice_ink);
    }
    if app.frozen()
        && let Some(landing) = &landing
    {
        add(landing, SOFT);
    }
    add(guidance, SOFT);
    if wide && let Some(timing) = timing {
        add(timing, INK);
    }
    if let Some(movement) = movement {
        add(movement, SOFT);
    }
    if !important && let Some(notice) = notice {
        add(notice, notice_ink);
    }
    if !app.frozen()
        && let Some(landing) = &landing
    {
        add(landing, SOFT);
    }

    // One timing line shares the compact portrait heading; the legal tap
    // instruction and the piece's movement hint get their own full-width rows.
    let timing = timing.filter(|_| !wide);
    let time_w = timing.map_or(0, |time| d.measure_text(time, body_size));
    let content_height =
        title_gap + rows.len() as i32 * pitch - if rows.is_empty() { 0 } else { 2 };
    let ty = y + (h - content_height - if h >= 64 { 4 } else { 0 }).max(0);
    let piece = (!app.frozen() && app.game.outcome == Outcome::Playing)
        .then(|| app.selected_unit(app.touch_side))
        .flatten()
        .map(|unit| unit.piece);
    let inset = if let Some(piece) = piece {
        d.piece(piece, point(x + 8, ty + title_size / 2), 13.);
        22
    } else {
        0
    };
    if let Some(time) = timing {
        d.draw_text(time, x + w - time_w, ty + 2, body_size, INK);
    }
    heading(
        d,
        &hint,
        (x + inset, ty),
        w - inset - if timing.is_some() { time_w + 8 } else { 0 },
        title_size,
        14,
        INK,
    );
    for (i, (text, size, tint)) in rows.into_iter().enumerate() {
        fit_line(
            d,
            &text,
            x,
            ty + title_gap + i as i32 * pitch,
            w,
            size,
            tint,
        );
    }
}

fn tap_targets(l: Layout) -> [Rectangle; 3] {
    let (x, width) = if landscape(l) {
        (l.panel_x, 232)
    } else {
        (8, l.width - 16)
    };
    let width = (width - 12) as f32 / 3.;
    std::array::from_fn(|i| {
        Rectangle::new(
            x as f32 + i as f32 * (width + 6.),
            (l.height - 56) as f32,
            width,
            48.,
        )
    })
}

fn same_control(rect: Rectangle, press: Vector2, release: Vector2) -> bool {
    rect.check_collision_point_rec(press) && rect.check_collision_point_rec(release)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PrimaryAction {
    Pause,
    Replay,
    Rematch,
}

impl PrimaryAction {
    fn for_match(playing: bool, online: bool) -> Self {
        match (playing, online) {
            (true, _) => Self::Pause,
            (false, true) => Self::Rematch,
            (false, false) => Self::Replay,
        }
    }

    fn apply(self, app: &mut App) {
        match self {
            Self::Pause => app.toggle_pause(),
            Self::Replay => {
                app.open_touch_confirmation(Modal::NewGame, TouchConfirmationOpener::Replay)
            }
            Self::Rematch => app.online_action("rematch"),
        }
    }

    fn display(self, paused: bool) -> (&'static str, Icon) {
        match self {
            Self::Pause if paused => ("Resume", Icon::Play),
            Self::Pause => ("Pause", Icon::Pause),
            Self::Replay => ("Replay", Icon::New),
            Self::Rematch => ("Rematch", Icon::New),
        }
    }
}

pub(super) fn process_taps(
    app: &mut App,
    l: Layout,
    taps: &[(Vector2, Vector2)],
) -> Option<Vector2> {
    if !app.online_can_input() {
        return None;
    }
    if app.modal != Modal::None {
        // Only a gesture within one enabled control may reach the modal, and
        // only for a modal that was already open when this batch began.
        let release = taps.iter().find_map(|&(press, release)| {
            modal_accepts_tap(app, l, press, release).then_some(release)
        });
        if release.is_some() {
            #[cfg(target_os = "emscripten")]
            platform::cancel_touch_gesture();
        }
        return release;
    }

    let [primary, quick, menu] = tap_targets(l);
    let online = app.online_side().is_some();
    for &(press, release) in taps {
        if same_control(primary, press, release) {
            PrimaryAction::for_match(app.game.outcome == Outcome::Playing, online).apply(app);
        } else if same_control(quick, press, release) {
            if online {
                app.online_action("menu");
            } else if app.ai {
                app.cycle_cpu();
            } else {
                app.touch_side = app.touch_side.other();
                app.inspected = app.touch_side;
                app.clear_selection();
                app.feedback(format!(
                    "Controlling {}. Orders stay in motion.",
                    app.touch_side.name()
                ));
            }
        } else if same_control(menu, press, release) {
            app.set_root_modal(Modal::Controls);
        } else {
            if l.accepts_board_point(press)
                && l.accepts_board_point(release)
                && l.hex(press, app.flip) == l.hex(release, app.flip)
            {
                app.click_at(l, release);
            }
            continue;
        }
        // A field action changes the input context. Drop the rest of the batch
        // and any held press that began before the action took effect.
        #[cfg(target_os = "emscripten")]
        platform::cancel_touch_gesture();
        break;
    }
    None
}

fn field_control(
    d: &mut Canvas<'_, '_>,
    rect: Rectangle,
    label: &str,
    glyph: Option<Icon>,
    style: Style,
    mouse: Vector2,
    enabled: bool,
) {
    let hovered = enabled && rect.check_collision_point_rec(mouse);
    let (face, ink) = match style {
        _ if !enabled => (SHADE.alpha(0.35), SOFT.alpha(0.65)),
        Style::Primary => (Color::new(217, 224, 218, 255), SHADE),
        Style::Secondary => (Color::new(36, 48, 52, 225), INK),
        Style::Quiet => (Color::new(24, 34, 39, 170), INK),
        Style::Danger => (Color::new(66, 41, 42, 170), WARNING),
    };
    ui::panel(
        d,
        rect,
        if hovered {
            face.lerp(Color::WHITE, 0.13)
        } else {
            face
        },
        TRANSPARENT,
        11.,
    );

    let room = rect.width as i32 - if rect.width < 80. { 4 } else { 10 };
    let min_size = if rect.width < 80. { 10 } else { 12 };
    let size = (min_size..=16)
        .rev()
        .find(|&size| d.measure_text(label, size) <= room)
        .unwrap_or(min_size);
    let label_w = d.measure_text(label, size);
    let icon_w = if glyph.is_some() && label_w + 20 <= room {
        20
    } else {
        0
    };
    let cx = (rect.x + rect.width * 0.5).round() as i32;
    let cy = (rect.y + rect.height * 0.5).round() as i32;
    let left = cx - (label_w.min(room) + icon_w) / 2;
    if icon_w != 0
        && let Some(glyph) = glyph
    {
        ui::icon(d, glyph, point(left + 7, cy), 14., ink);
    }
    fit_line(
        d,
        label,
        left + icon_w,
        cy - size / 2,
        room - icon_w,
        size,
        ink,
    );
}

pub(super) fn draw_panel(
    app: &mut App,
    d: &mut Canvas<'_, '_>,
    l: Layout,
    mouse: Vector2,
    _click: bool,
    danger: [bool; 2],
) {
    let wide = landscape(l);
    let playing = app.game.outcome == Outcome::Playing;
    let online_side = app.online_side();
    let online = online_side.is_some();
    let header_w = if wide { 224 } else { (l.width - 24).min(560) };
    let x = if wide {
        l.panel_x + 8
    } else {
        (l.width - header_w) / 2
    };
    let end = x + header_w;
    if wide {
        let edge = (l.board.x + l.board.width) as i32;
        // A feathered wash begins outside the reserved board area. Nothing
        // divides the scenery into a board image and a dashboard.
        d.draw_rectangle_gradient_h(
            edge,
            0,
            l.width - edge,
            l.height,
            TRANSPARENT,
            SHADE.alpha(0.72),
        );
    } else {
        let edge = board_bottom(l);
        d.draw_rectangle_gradient_v(0, 0, l.width, 64, SHADE.alpha(0.57), TRANSPARENT);
        d.draw_rectangle_gradient_v(
            0,
            edge,
            l.width,
            l.height - edge,
            TRANSPARENT,
            SHADE.alpha(0.79),
        );
    }

    let context = context_area(l);
    if playing {
        let status = status_label(app);
        let header_y = if wide { 13 } else { 4 };
        let title_w = if let Some(side) = online_side.or(app.ai.then_some(Side::White)) {
            let identity = format!("You: {}", side.name());
            let label_w = d.measure_text(&identity, 13);
            d.draw_text(&identity, end - label_w, header_y + 4, 13, SOFT);
            header_w - label_w - 8
        } else {
            header_w
        };
        heading(
            d,
            &status,
            (x, header_y),
            title_w,
            if wide { 22 } else { 20 },
            15,
            INK,
        );
        let warning = match danger {
            [true, true] => Some("Both kings under threat"),
            [true, false] => Some("White king under threat"),
            [false, true] => Some("Black king under threat"),
            _ => None,
        };
        let y = if wide { 40 } else { 25 };
        let mut objective_w = header_w;
        if let Some(cost) = selected_cost(app) {
            let cost_w = d.measure_text(&cost, 13);
            d.draw_text(&cost, end - cost_w, y, 13, INK);
            objective_w -= cost_w + 8;
        }
        let objective = warning.unwrap_or("Capture the enemy king");
        let size = (11..=13)
            .rev()
            .find(|&size| d.measure_text(objective, size) <= objective_w)
            .unwrap_or(11);
        fit_line(
            d,
            objective,
            x,
            y,
            objective_w,
            size,
            if warning.is_some() { WARNING } else { SOFT },
        );
        for (i, side) in [Side::White, Side::Black].into_iter().enumerate() {
            let i = i as i32;
            let col = (header_w - 6) / 2;
            let (dx, y, w) = if wide {
                (0, 61 + i * 19, header_w)
            } else {
                (i * (col + 6), 43, col)
            };
            player_status(app, d, side, x + dx, y, w);
        }
        draw_context(app, d, context, wide);
    } else {
        fit_line(
            d,
            if online {
                "Tap Rematch to vote for another game."
            } else {
                "Tap Replay for a fresh board."
            },
            context.x as i32,
            l.height - 78,
            context.width as i32,
            13,
            SOFT,
        );
    }

    // Keep the original tap targets (including their gaps) in both orientations.
    let [primary_target, quick_target, menu_target] = tap_targets(l);
    let enabled = app.modal == Modal::None && app.online_can_input();
    let (primary, icon) = PrimaryAction::for_match(playing, online).display(app.paused);
    field_control(
        d,
        primary_target,
        primary,
        Some(icon),
        if !playing || app.paused {
            Style::Primary
        } else {
            Style::Secondary
        },
        mouse,
        enabled,
    );
    let quick = if online {
        "Match".into()
    } else if app.ai {
        format!("CPU: {}", app.cpu_level.name())
    } else {
        format!("Touch: {}", app.touch_side.name())
    };
    field_control(d, quick_target, &quick, None, Style::Quiet, mouse, enabled);
    field_control(
        d,
        menu_target,
        "Menu",
        Some(Icon::Menu),
        Style::Quiet,
        mouse,
        enabled,
    );
}

const RULES: [(&str, &str); 6] = [
    (
        "Win by capturing the king",
        "Preview only for the first 3 seconds. Then both sides play together. Capture the enemy king to win; simultaneous king captures draw. A king threat is a warning, not a forced response.",
    ),
    (
        "Read the board markers",
        "White targets are mint; Black targets are blue. Dots mark empty destinations; rings mark captures. Hollow marks preview moves that must wait. Committed paths are gold for White, blue for Black. A selected mover's dashed, numbered paths show its queue.",
    ),
    (
        "Power and follow-ups",
        "Each side has 6 power. Moving costs: Pawn 1; Knight, Bishop, King 2; Rook 3; Queen 4. A mover can queue two follow-ups, but they reserve no power. At landing, the next move must be legal and affordable, at the new cost after promotion. If not, the rest are dropped.",
    ),
    (
        "Capture and interception",
        "When enemy movers collide, higher power wins and keeps its route and queue. Equal power: both are lost. Knights are safe from moving collisions while airborne. A stationary enemy is captured only at its occupied tile, regardless of power. Steps take 1.2s, king steps 0.8s, knight jumps 1.2s.",
    ),
    (
        "Movement and promotion",
        "Tap Movement to see each piece's destinations. Only committed moves reserve friendly lanes. Pawns promote at the far rim. In Menu, tap Promote to cycle the preset for future orders; it does not change moves already set.",
    ),
    (
        "Touch, local play and pause",
        "Tap a piece, then a mark to move or queue. Tap a numbered tile to remove it and later steps. Deselecting leaves orders intact. Touch: White / Black switches local control. Pause, menus and focus loss freeze play. Drags and multi-touch don't issue orders.",
    ),
];

const MOVEMENT: [Kind; 6] = [
    Kind::King,
    Kind::Bishop,
    Kind::Knight,
    Kind::Rook,
    Kind::Queen,
    Kind::Pawn,
];

fn draw_rules(d: &mut Canvas<'_, '_>, page: usize, area: Rectangle, online: bool) {
    let (heading, body) = if online && page == RULES.len() - 1 {
        (
            "Touch and online play",
            "Tap your piece, then a mark to move or queue. Tap a number to trim that step and later ones. Menus and focus loss don't pause play. Both players must agree to pause. Drags and multi-touch don't issue orders.",
        )
    } else {
        RULES[page]
    };
    let (x, y, w, h) = (
        area.x as i32,
        area.y as i32,
        area.width as i32,
        area.height as i32,
    );
    let cw = (w - 24).min(568);
    let cx = x + (w - cw) / 2;
    let compact = h < 155;
    let size = if compact {
        22
    } else if w >= 460 {
        27
    } else {
        23
    };
    let mut row_y = y + if compact { 8 } else { 13 };
    for line in lines(heading, cw, |line| d.title_width(line, size)) {
        d.title(&line, cx, row_y, size, INK);
        row_y += size + 3;
    }
    copy(
        d,
        body,
        (cx, row_y + if compact { 8 } else { 12 }),
        (cw, y + h - 10),
        if compact { (16, 13) } else { (18, 15) },
        if compact { 3 } else { 5 },
        SOFT,
    );
}

fn draw_movement(d: &mut Canvas<'_, '_>, kind: Kind, flip: bool, area: Rectangle) {
    let (x, y, w, h) = (
        area.x as i32,
        area.y as i32,
        area.width as i32,
        area.height as i32,
    );
    let description = kind.movement();
    let next = copy(
        d,
        description,
        (x + 3, y + 1),
        (w - 6, y + 47),
        (17, 15),
        3,
        INK,
    );
    let top = next + 4;
    let bottom = y + h - 23;
    let col = (w - 8) / 2;
    let origin = Hex::new(0, 0);
    for (i, side) in [Side::White, Side::Black].into_iter().enumerate() {
        let start = x + i as i32 * (col + 8);
        let tint = if side == Side::White { ACCENT } else { BLUE };
        let center_x = start + col / 2;
        let team = if kind == Kind::Pawn {
            let faces_up = (side == Side::White) != flip;
            format!("{}: {}", side.name(), if faces_up { "up" } else { "down" })
        } else {
            side.name().into()
        };
        centered(d, &team, center_x, top + 8, 15, INK);
        let field_y = top + 27;
        let radius = ((bottom - 7 - field_y) as f32 / (7. * SQRT3))
            .min((col - 11) as f32 / 11.)
            .min(25.);
        if radius <= 1. {
            continue;
        }
        let piece = Piece { side, kind };
        let position = game::Position {
            pieces: [(origin, piece)].into_iter().collect(),
        };
        let legal = position.legal_from(origin);
        let center = point(center_x, (field_y + bottom - 7) / 2);
        let sign = if flip { -1. } else { 1. };
        for q in -3..=3 {
            for r in -3..=3 {
                let tile = Hex::new(q, r);
                if tile.distance(origin) > 3 {
                    continue;
                }
                let point = center
                    + Vector2::new(1.5 * q as f32, SQRT3 * (r as f32 + q as f32 / 2.))
                        * radius
                        * sign;
                let lit = legal.iter().any(|mv| mv.to == tile);
                let shade = [
                    Color::new(47, 60, 63, 255),
                    Color::new(39, 50, 54, 255),
                    Color::new(54, 65, 65, 255),
                ][(q - r).rem_euclid(3) as usize];
                d.draw_poly(
                    point,
                    6,
                    radius - 0.55,
                    0.,
                    if tile == origin {
                        Color::new(93, 103, 99, 255)
                    } else {
                        shade
                    },
                );
                if tile == origin {
                    d.draw_poly_lines_ex(point, 6, radius - 0.84, 0., 1., HAIRLINE);
                } else if lit {
                    d.draw_circle_v(point, (radius * 0.4).max(2.6), BG);
                    d.draw_circle_v(point, (radius * 0.25).max(1.6), tint);
                }
            }
        }
        d.piece(piece, center, radius * 1.1);
    }
    centered(
        d,
        "Dots show moves on an empty board.",
        x + w / 2,
        bottom + 6,
        14,
        SOFT,
    );
}

fn menu_history_events(game: &Game, height: i32) -> &[String] {
    // Two entries need the heading, two 15 px lines, and the leading and gap.
    if height < 25 + 15 + 3 + 3 + 15 {
        game.compact_history_event()
            .map_or(&[], std::slice::from_ref)
    } else {
        &game.moves
    }
}

fn draw_menu_history(d: &mut Canvas<'_, '_>, app: &App, x: i32, mut y: i32, width: i32, end: i32) {
    if end - y < 15 {
        return;
    }
    let events = menu_history_events(&app.game, end - y);
    let latest = events.last().map(String::as_str);
    let line_w = width - 18;
    if end - y < 44 {
        let short = format!("Recent events: {}", latest.unwrap_or("None yet"));
        fit_line(d, &short, x, y, width, 14, INK);
        return;
    }
    d.title("Recent events", x, y + 3, 18, INK);
    y += 25;
    if latest.is_none() {
        d.draw_text("No arrivals or captures yet.", x, y, 14, SOFT);
        y += 22;
    } else {
        for event in events.iter().rev().take(6) {
            if y + 15 > end {
                break;
            }
            d.draw_circle(x + 4, y + 7, 1.5, SOFT);
            y = copy(
                d,
                event,
                (x + 14, y),
                (line_w, (y + 35).min(end)),
                (15, 14),
                3,
                INK,
            ) + 3;
        }
    }
    if let Some(notice) = touch_notice(app).filter(|notice| latest != Some(*notice))
        && end - y >= 57
    {
        d.draw_line(x, y + 3, x + width, y + 3, HAIRLINE);
        d.draw_text("Latest update", x, y + 12, 13, SOFT);
        copy(d, notice, (x, y + 29), (width, end), (15, 14), 3, INK);
    }
}

// Use the very same rectangles for drawing and validating both touch endpoints.
fn modal_area(l: Layout) -> Rectangle {
    bounds(12, 12, l.width - 24, l.height - 24)
}

fn controls_targets(area: Rectangle) -> [Rectangle; 9] {
    let bw = (area.width - 36.) / 3.;
    std::array::from_fn(|i| {
        Rectangle::new(
            area.x + 12. + (i % 3) as f32 * (bw + 6.),
            area.y + 56. + (i / 3) as f32 * 56.,
            bw,
            48.,
        )
    })
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum MenuControl {
    Flip,
    Clear,
    Back,
    New,
    Mode,
    Match,
    Rules,
    Movement,
    Promote,
    Resign,
}

impl MenuControl {
    fn enabled(self, app: &App) -> bool {
        self != Self::Resign || app.game.outcome == Outcome::Playing
    }
}

fn menu_controls(area: Rectangle, online: bool) -> impl Iterator<Item = (MenuControl, Rectangle)> {
    use MenuControl::*;
    let controls = if online {
        [
            Some(Flip),
            Some(Clear),
            Some(Back),
            Some(Match),
            Some(Rules),
            Some(Movement),
            Some(Promote),
            Some(Resign),
            None,
        ]
    } else {
        [
            Flip, Clear, Back, New, Mode, Rules, Movement, Promote, Resign,
        ]
        .map(Some)
    };
    controls
        .into_iter()
        .zip(controls_targets(area))
        .filter_map(|(control, rect)| control.map(|control| (control, rect)))
}

fn guide_targets(area: Rectangle) -> [Rectangle; 4] {
    let bw = (area.width - 42.) / 4.;
    std::array::from_fn(|i| {
        Rectangle::new(
            area.x + 12. + i as f32 * (bw + 6.),
            area.y + area.height - 56.,
            bw,
            44.,
        )
    })
}

fn confirmation_targets(
    area: Rectangle,
    opener: Option<TouchConfirmationOpener>,
) -> [Rectangle; 2] {
    let bw = (area.width - 30.) / 2.;
    // Leave 24 px between both actions and the entire underlying Replay target.
    let lift = if opener == Some(TouchConfirmationOpener::Replay) {
        56.
    } else {
        0.
    };
    let y = area.y + area.height - 60. - lift;
    [
        Rectangle::new(area.x + 12., y, bw, 48.),
        Rectangle::new(area.x + 18. + bw, y, bw, 48.),
    ]
}

fn modal_accepts_tap(app: &App, l: Layout, press: Vector2, release: Vector2) -> bool {
    let area = modal_area(l);
    let same = |rect| same_control(rect, press, release);
    match app.modal {
        Modal::Controls | Modal::MatchMenu => menu_controls(area, app.online_side().is_some())
            .any(|(control, rect)| control.enabled(app) && same(rect)),
        Modal::Help | Modal::Movement => guide_targets(area).into_iter().any(same),
        Modal::NewGame | Modal::Mode | Modal::Resign(_) => {
            confirmation_targets(area, app.touch_confirmation_opener)
                .into_iter()
                .any(same)
        }
        Modal::None => false,
    }
}

fn menu_history_bounds(area: Rectangle) -> (i32, i32, Option<i32>) {
    let top = area.y as i32 + 245;
    let end = area.y as i32 + area.height as i32 - 12;
    if end - top >= 114 {
        (top, end - 31, Some(end))
    } else {
        (top, end + 4, None)
    }
}

fn show_controls(
    app: &mut App,
    d: &mut Canvas<'_, '_>,
    area: Rectangle,
    mouse: Vector2,
    click: bool,
) {
    let (x, y, w) = (area.x as i32, area.y as i32, area.width as i32);
    let own = app.online_side();
    let player = own.unwrap_or(app.touch_side);
    let side = usize::from(player == Side::Black);
    let preset = app.promotion[side];
    let promotion = format!(
        "Promote: {}",
        match preset {
            Kind::Queen => "Q",
            Kind::Rook => "R",
            Kind::Bishop => "B",
            Kind::Knight => "N",
            _ => "?",
        }
    );
    use MenuControl::*;
    for (control, rect) in menu_controls(area, own.is_some()) {
        let (text, icon, style) = match control {
            Flip => ("Flip", Icon::Flip, Style::Secondary),
            Clear => ("Clear", Icon::Close, Style::Quiet),
            Back => ("Back", Icon::Back, Style::Primary),
            New => ("New", Icon::New, Style::Secondary),
            Mode => ("Mode", Icon::Mode, Style::Secondary),
            Match => ("Match", Icon::Menu, Style::Secondary),
            Rules => ("Rules", Icon::Book, Style::Secondary),
            Movement => ("Movement", Icon::Star, Style::Secondary),
            Promote => (promotion.as_str(), Icon::Crown, Style::Secondary),
            Resign => ("Resign", Icon::Flag, Style::Danger),
        };
        if ui::control(
            d,
            rect,
            text,
            Some(icon),
            style,
            mouse,
            click,
            control.enabled(app),
        ) {
            match control {
                Flip => app.flip = !app.flip,
                Clear => {
                    app.clear_selection();
                    app.feedback("Selection cleared. Existing orders still finish.");
                }
                Back => app.set_root_modal(Modal::None),
                New => {
                    app.open_touch_confirmation(Modal::NewGame, TouchConfirmationOpener::Controls)
                }
                Mode => app.open_touch_confirmation(Modal::Mode, TouchConfirmationOpener::Controls),
                Match => {
                    app.set_root_modal(Modal::None);
                    app.online_action("menu");
                }
                Rules => {
                    app.modal = Modal::Help;
                    app.help_page = 0;
                }
                Movement => {
                    app.modal = Modal::Movement;
                    app.help_page = 0;
                }
                Promote => {
                    let next = (Kind::PROMOTIONS
                        .iter()
                        .position(|kind| *kind == preset)
                        .unwrap()
                        + 1)
                        % 4;
                    app.promotion[side] = Kind::PROMOTIONS[next];
                    app.game.set_promotion(player, app.promotion[side]);
                    app.feedback(format!(
                        "{} promotion preset: {}",
                        player.name(),
                        app.promotion[side].name()
                    ));
                }
                Resign => app.open_touch_confirmation(
                    Modal::Resign(player),
                    TouchConfirmationOpener::Controls,
                ),
            }
        }
    }

    let text = format!(
        "{} next promotion: {}",
        player.name(),
        app.promotion[side].name()
    );
    let pro_y = y + 224;
    d.draw_text(&text, x + 12, pro_y, 15, SOFT);
    let (top, history_end, footer_end) = menu_history_bounds(area);
    draw_menu_history(d, app, x + 12, top, w - 24, history_end);
    if let Some(end) = footer_end {
        let note = if own.is_some() {
            if app.game.outcome == Outcome::Playing {
                "Menus don't pause online play."
            } else {
                "Vote for a rematch from the board."
            }
        } else if app.game.outcome != Outcome::Playing {
            "The match is complete. Replay from the board."
        } else if app.paused {
            "Orders resume when you tap Resume."
        } else if app.focus_paused {
            "Orders resume when the board is in focus again."
        } else {
            "Orders resume when you return to the board."
        };
        d.draw_line(x + 12, end - 25, x + w - 12, end - 25, HAIRLINE);
        centered(d, note, x + w / 2, end - 18, 12, SOFT);
    }
}

fn show_guide(app: &mut App, d: &mut Canvas<'_, '_>, area: Rectangle, mouse: Vector2, click: bool) {
    let (x, y, w, h) = (
        area.x as i32,
        area.y as i32,
        area.width as i32,
        area.height as i32,
    );
    let targets = guide_targets(area);
    let bw = targets[0].width;
    let nav_y = y + h - 56;
    let rules = app.modal == Modal::Help;
    let pages = if rules { RULES.len() } else { MOVEMENT.len() };
    let page = app.help_page % pages;
    let content_w = (w - 24).min(if rules { 700 } else { 672 });
    let content = bounds(x + (w - content_w) / 2, y + 55, content_w, nav_y - y - 74);
    if rules {
        draw_rules(d, page, content, app.online_side().is_some());
    } else {
        draw_movement(d, MOVEMENT[page], app.flip, content);
    }
    for i in 0..pages {
        let at = point(
            x + w / 2 + i as i32 * 11 - (pages as i32 - 1) * 11 / 2,
            nav_y - 9,
        );
        d.draw_circle_v(
            at,
            if i == page { 3. } else { 2. },
            if i == page { INK } else { HAIRLINE },
        );
    }
    for (i, ((text, glyph, style), rect)) in [
        ("Prev", Icon::Back, Style::Quiet),
        ("Next", Icon::Next, Style::Primary),
        if rules {
            (
                if bw < 72. { "Moves" } else { "Movement" },
                Icon::Star,
                Style::Secondary,
            )
        } else {
            ("Rules", Icon::Book, Style::Secondary)
        },
        ("Back", Icon::Close, Style::Quiet),
    ]
    .into_iter()
    .zip(targets)
    .enumerate()
    {
        if ui::control(d, rect, text, Some(glyph), style, mouse, click, true) {
            match i {
                0 => app.help_page = (page + pages - 1) % pages,
                1 => app.help_page = (page + 1) % pages,
                2 => {
                    app.modal = if rules { Modal::Movement } else { Modal::Help };
                    app.help_page = 0;
                }
                3 => app.modal = Modal::Controls,
                _ => unreachable!(),
            }
        }
    }
}

fn cancel_confirmation(app: &mut App) {
    let parent = match app.touch_confirmation_opener {
        Some(TouchConfirmationOpener::Replay | TouchConfirmationOpener::ResultShortcut) => {
            Modal::None
        }
        Some(TouchConfirmationOpener::Controls) | None => Modal::Controls,
    };
    app.set_root_modal(parent);
}

fn show_confirmation(
    app: &mut App,
    d: &mut Canvas<'_, '_>,
    area: Rectangle,
    mouse: Vector2,
    click: bool,
) {
    let (x, y, w) = (area.x as i32, area.y as i32, area.width as i32);
    let modal = app.modal;
    let body = match modal {
        Modal::Mode if app.ai => "Both players share the board. The Touch button chooses which side to control. Switching starts a fresh game.".into(),
        Modal::Mode => "You play White against the Black CPU. Switching starts a fresh game.".into(),
        Modal::Resign(side) => format!(
            "{} will resign. {} wins immediately, and all orders stop.",
            side.name(),
            side.other().name()
        ),
        Modal::NewGame => "The current board and move history will be cleared.".into(),
        Modal::None | Modal::Controls | Modal::MatchMenu | Modal::Help | Modal::Movement => unreachable!(),
    };
    let cw = (w - 40).min(440);
    let cx = x + (w - cw) / 2;
    let [confirm_target, cancel_target] = confirmation_targets(area, app.touch_confirmation_opener);
    let body_top = y + 58;
    let body_end = confirm_target.y as i32 - 8;
    copy(
        d,
        &body,
        (cx, body_top + (body_end - body_top) / 4),
        (cw, body_end),
        (19, 15),
        5,
        INK,
    );

    if ui::control(
        d,
        confirm_target,
        "Confirm",
        Some(Icon::Check),
        if matches!(modal, Modal::Resign(_)) {
            Style::Danger
        } else {
            Style::Primary
        },
        mouse,
        click,
        true,
    ) {
        confirm(app);
    }
    if ui::control(
        d,
        cancel_target,
        "Cancel",
        Some(Icon::Close),
        Style::Secondary,
        mouse,
        click,
        true,
    ) {
        cancel_confirmation(app);
    }
}

pub(super) fn draw_modal(
    app: &mut App,
    d: &mut Canvas<'_, '_>,
    l: Layout,
    mouse: Vector2,
    click: bool,
) {
    let (title, state) = match app.modal {
        Modal::Controls | Modal::MatchMenu => (
            "Game controls".into(),
            if app.game.outcome != Outcome::Playing {
                "Game over".into()
            } else if app.online_side().is_some() && !app.paused {
                "Play continues".into()
            } else {
                "Paused".into()
            },
        ),
        Modal::Help => (
            format!("Rules / {} of {}", app.help_page + 1, RULES.len()),
            String::new(),
        ),
        Modal::Movement => (
            MOVEMENT[app.help_page % MOVEMENT.len()].name().into(),
            format!("Movement / {} of {}", app.help_page + 1, MOVEMENT.len()),
        ),
        Modal::NewGame => ("Start a new game?".into(), String::new()),
        Modal::Mode => ("Switch mode?".into(), String::new()),
        Modal::Resign(side) => (format!("Resign {}?", side.name()), String::new()),
        Modal::None => return,
    };
    let area = modal_area(l);
    let (x, y, w) = (area.x as i32, area.y as i32, area.width as i32);
    d.draw_rectangle(0, 0, l.width, l.height, SHADE.alpha(0.6));
    ui::panel(d, area, SHADE.alpha(0.96), TRANSPARENT, 12.);
    let state_w = d.measure_text(&state, 14);
    let state_x = x + w - 12 - state_w;
    if !state.is_empty() {
        d.draw_text(&state, state_x, y + 19, 14, SOFT);
    }
    heading(d, &title, (x + 12, y + 11), state_x - x - 20, 27, 19, INK);
    d.draw_line(x + 12, y + 48, x + w - 12, y + 48, HAIRLINE);

    let click = click && app.online_can_input();
    match app.modal {
        Modal::Controls | Modal::MatchMenu => show_controls(app, d, area, mouse, click),
        Modal::Help | Modal::Movement => show_guide(app, d, area, mouse, click),
        Modal::NewGame | Modal::Mode | Modal::Resign(_) => {
            show_confirmation(app, d, area, mouse, click)
        }
        Modal::None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn tap(at: Vector2) -> (Vector2, Vector2) {
        (at, at)
    }

    fn tile_tap(l: Layout, q: i32, r: i32) -> (Vector2, Vector2) {
        tap(l.point(Hex::new(q, r), false))
    }

    fn center(rect: Rectangle) -> Vector2 {
        Vector2::new(rect.x + rect.width / 2., rect.y + rect.height / 2.)
    }

    const PAWN_LANES: [(i32, i32); 7] = [(0, 4), (-1, 4), (1, 3), (-2, 4), (2, 2), (-3, 4), (3, 1)];

    fn pawn_lane(l: Layout, side: Side, index: usize) -> [(Vector2, Vector2); 2] {
        let (q, r) = PAWN_LANES[index];
        let sign = -side.forward().r;
        [
            tile_tap(l, q * sign, r * sign),
            tile_tap(l, q * sign, (r - 1) * sign),
        ]
    }

    #[test]
    fn online_menu_has_match_controls_but_no_offline_actions() {
        let area = modal_area(Layout::for_touch(390, 844));
        let controls = menu_controls(area, true)
            .map(|(control, _)| control)
            .collect::<Vec<_>>();
        assert_eq!(
            controls,
            [
                MenuControl::Flip,
                MenuControl::Clear,
                MenuControl::Back,
                MenuControl::Match,
                MenuControl::Rules,
                MenuControl::Movement,
                MenuControl::Promote,
                MenuControl::Resign,
            ]
        );
    }

    #[test]
    fn touch_primary_can_vote_for_a_rematch_only_after_online_play_finishes() {
        assert_eq!(PrimaryAction::for_match(true, true), PrimaryAction::Pause);
        assert_eq!(
            PrimaryAction::for_match(false, true),
            PrimaryAction::Rematch
        );
        assert_eq!(
            PrimaryAction::for_match(false, false),
            PrimaryAction::Replay
        );
    }

    #[test]
    fn a_tap_at_2999ms_previews_but_never_becomes_a_move_at_the_bell() {
        let l = Layout::for_touch(320, 512);
        let mut app = App::new();
        app.game.advance(2999);
        assert_eq!(
            touch_action(&app),
            ("Tap a White piece".into(), "Preview moves until the start.")
        );
        assert_eq!(power_status(&app, Side::White), "White: 6/6 free power");
        assert_eq!(power_status(&app, Side::Black), "Black: 6/6 free power");
        assert_eq!(next_landing(&app), None);
        assert!(!app.can_start(Side::White));
        app.paused = true;
        assert_eq!(power_status(&app, Side::White), "White: 6/6 free power");
        app.paused = false;
        app.focus_paused = true;
        assert_eq!(power_status(&app, Side::Black), "Black: 6/6 free power");
        app.focus_paused = false;

        assert_eq!(
            process_taps(&mut app, l, &[tile_tap(l, 0, 4), tile_tap(l, 0, 3)]),
            None
        );
        assert_eq!(app.game.now(), 2999);
        assert_eq!(
            app.selected_unit(Side::White).unwrap().tile(),
            Hex::new(0, 4)
        );
        assert_eq!(app.notice_kind, NoticeKind::Countdown);
        assert!(app.game.orders().is_empty());

        app.update(0.002);
        assert!(app.game.now() >= game::START_DELAY);
        assert_eq!(power_status(&app, Side::White), "White: 6/6 free power");
        assert!(app.game.orders().is_empty());
        assert_eq!(touch_action(&app).0, "White Pawn: Choose a tile",);
        process_taps(&mut app, l, &[tile_tap(l, 0, 3)]);
        assert_eq!(app.game.active(Side::White), 1);
    }

    #[test]
    fn buffered_board_taps_share_the_pre_update_clock_with_a_landing_due() {
        let l = Layout::for_touch(320, 512);
        let mut app = App::new();
        app.ai = false;
        app.game.advance(game::START_DELAY);
        let orders: Vec<_> = (0..6).flat_map(|i| pawn_lane(l, Side::White, i)).collect();
        process_taps(&mut app, l, &orders);
        assert_eq!(app.game.now(), game::START_DELAY);
        assert_eq!(app.game.active(Side::White), 6);
        assert_eq!(app.game.power_free(Side::White), 0);
        // One millisecond until the simulation steps and the pawns land.
        app.game.advance(1199);
        assert_eq!(app.landing_times(Side::White).min(), Some(20));

        let [select, target] = pawn_lane(l, Side::White, 6);
        process_taps(&mut app, l, &[select, target]);
        assert_eq!(app.game.now(), game::START_DELAY + 1199);
        assert_eq!(app.game.active(Side::White), 6);
        assert_eq!(app.notice, "White: Not enough power. Nothing queued.");
        app.update(0.002);
        assert!(app.game.orders().is_empty());
        assert_eq!(app.game.power_free(Side::White), 6);
        assert_eq!(
            app.selected_unit(Side::White).unwrap().tile(),
            Hex::new(3, 1)
        );
        process_taps(&mut app, l, &[target]);
        assert_eq!(app.game.active(Side::White), 1);
    }

    #[test]
    fn a_short_drag_across_a_hex_edge_cannot_submit_a_legal_move() {
        let l = Layout::for_touch(320, 512);
        let mut app = App::new();
        app.game.advance(game::START_DELAY);
        let from = Hex::new(0, 4);
        let to = Hex::new(0, 3);
        process_taps(&mut app, l, &[tile_tap(l, 0, 4)]);
        assert!(app.targets(Side::White).iter().any(|mv| mv.to == to));
        let edge = (l.point(from, false) + l.point(to, false)) * 0.5;
        let press = edge + Vector2::new(0., 0.25);
        let release = edge - Vector2::new(0., 0.25);
        assert_eq!(l.hex(press, false), Some(from));
        assert_eq!(l.hex(release, false), Some(to));
        process_taps(&mut app, l, &[(press, release)]);
        assert!(app.game.orders().is_empty());
        assert_eq!(app.selected_unit(Side::White).unwrap().tile(), from);

        process_taps(&mut app, l, &[(release - Vector2::new(0., 2.), release)]);
        assert_eq!(app.game.active(Side::White), 1);
    }

    #[test]
    fn a_short_drag_across_the_field_control_gap_activates_neither_control() {
        let l = Layout::for_touch(320, 512);
        let mut app = App::new();
        app.ai = false;
        let [primary, quick, _] = tap_targets(l);
        let press = point(103, 480);
        let release = point(113, 480);
        assert!(primary.check_collision_point_rec(press));
        assert!(quick.check_collision_point_rec(release));
        assert_eq!(process_taps(&mut app, l, &[(press, release)]), None);
        assert!(!app.paused);
        assert_eq!(app.touch_side, Side::White);
        assert_eq!(app.modal, Modal::None);
    }

    #[test]
    fn pause_resume_and_side_switch_discard_taps_from_the_old_context() {
        let l = Layout::for_touch(320, 512);
        let mut app = App::new();
        app.ai = false;
        app.game.advance(game::START_DELAY);
        let [primary, quick, _] = tap_targets(l).map(|rect| tap(center(rect)));
        let white = tile_tap(l, 0, 4);
        let black = tile_tap(l, 0, -4);
        process_taps(&mut app, l, &[primary, primary, quick, white]);
        assert!(app.paused);
        assert_eq!(app.touch_side, Side::White);
        assert!(app.selected.is_none());

        process_taps(&mut app, l, &[primary, white, tile_tap(l, 0, 3)]);
        assert!(!app.paused);
        assert!(app.selected.is_none());
        assert!(app.game.orders().is_empty());

        process_taps(&mut app, l, &[quick, black, tile_tap(l, 0, -3), quick]);
        assert_eq!(app.touch_side, Side::Black);
        assert!(app.black_selected.is_none());
        assert!(app.game.orders().is_empty());
        process_taps(&mut app, l, &[black, tile_tap(l, 0, -3)]);
        assert_eq!(app.game.active(Side::Black), 1);
    }

    #[test]
    fn a_batch_cannot_open_a_menu_then_act_on_it_and_modal_controls_validate_both_endpoints() {
        let l = Layout::for_touch(320, 512);
        let mut app = App::new();
        let menu = center(tap_targets(l)[2]);
        let [flip, clear, back, new, ..] = controls_targets(modal_area(l));
        let confirm =
            center(confirmation_targets(modal_area(l), Some(TouchConfirmationOpener::Controls))[0]);

        assert_eq!(
            process_taps(&mut app, l, &[tap(menu), tap(center(new)), tap(confirm)]),
            None
        );
        assert_eq!(app.modal, Modal::Controls);
        assert_eq!(app.game.now(), 0);

        let from = Vector2::new(flip.x + flip.width - 1., center(flip).y);
        let to = Vector2::new(clear.x + 1., from.y);
        assert!((to - from).length() < 12.);
        assert!(flip.check_collision_point_rec(from));
        assert!(clear.check_collision_point_rec(to));
        assert_eq!(process_taps(&mut app, l, &[(from, to)]), None);
        assert!(!app.flip);
        assert_eq!(
            process_taps(
                &mut app,
                l,
                &[tap(center(back)), tap(center(new)), tap(confirm)]
            ),
            Some(center(back))
        );
        assert_eq!(
            app.modal,
            Modal::Controls,
            "draw receives only the validated Back tap"
        );
    }

    #[test]
    fn terminal_replay_requires_its_own_confirmation_tap_and_cancel_keeps_the_match() {
        let l = Layout::for_touch(320, 512);
        let mut app = App::new();
        app.game.advance(game::START_DELAY);
        app.click_hex(Some(Hex::new(0, 4)));
        app.click_hex(Some(Hex::new(0, 3)));
        app.game.advance(1217);
        app.game.resign(Side::White);
        app.clear_selection();
        let played_at = app.game.now();
        let history = app.game.moves.clone();
        assert!(!history.is_empty());
        let replay = center(tap_targets(l)[0]);
        let [yes, no] = confirmation_targets(modal_area(l), Some(TouchConfirmationOpener::Replay));
        let confirm_tap = tap(center(yes));
        let cancel_tap = tap(center(no));

        assert_eq!(process_taps(&mut app, l, &[tap(replay), confirm_tap]), None);
        assert_eq!(app.modal, Modal::NewGame);
        assert_eq!(app.game.outcome, Outcome::Resigned(Side::Black));
        assert_eq!(app.game.now(), played_at);

        // The modal is already open for this next tap, so the batch guard
        // alone cannot protect it from a repeat press at the Replay position.
        assert_eq!(process_taps(&mut app, l, &[tap(replay)]), None);
        assert_eq!(app.modal, Modal::NewGame);
        assert_eq!(app.game.moves, history);

        let from = Vector2::new(yes.x + yes.width - 1., center(yes).y);
        let to = Vector2::new(no.x + 1., from.y);
        assert!((to - from).length() < 12.);
        assert_eq!(process_taps(&mut app, l, &[(from, to)]), None);
        assert_eq!(
            process_taps(&mut app, l, &[cancel_tap, confirm_tap, tile_tap(l, 0, 4)]),
            Some(cancel_tap.1)
        );
        cancel_confirmation(&mut app);
        assert_eq!(app.modal, Modal::None);
        assert_eq!(app.game.outcome, Outcome::Resigned(Side::Black));
        assert_eq!(app.game.now(), played_at);
        assert_eq!(app.game.moves, history);
        assert!(app.touch_confirmation_opener.is_none());
        assert!(app.selected.is_none());

        assert_eq!(process_taps(&mut app, l, &[tap(replay)]), None);
        assert_eq!(
            process_taps(&mut app, l, &[confirm_tap]),
            Some(confirm_tap.1)
        );
        confirm(&mut app);
        assert_eq!(app.modal, Modal::None);
        assert_eq!(app.game.outcome, Outcome::Playing);
        assert_eq!(app.game.now(), 0);
        assert!(app.game.moves.is_empty());
        assert!(app.touch_confirmation_opener.is_none());
    }

    #[test]
    fn terminal_menu_new_cancel_returns_to_controls_not_the_result() {
        let l = Layout::for_touch(320, 512);
        let mut app = App::new();
        app.game.resign(Side::White);
        let [replay, _, menu] = tap_targets(l).map(|rect| tap(center(rect)));
        let [_, _, back, new, ..] = controls_targets(modal_area(l)).map(|rect| tap(center(rect)));
        assert_eq!(process_taps(&mut app, l, &[menu]), None);
        assert_eq!(app.modal, Modal::Controls);
        assert_eq!(process_taps(&mut app, l, &[new]), Some(new.1));
        app.open_touch_confirmation(Modal::NewGame, TouchConfirmationOpener::Controls);
        let [_, cancel] = confirmation_targets(modal_area(l), app.touch_confirmation_opener);
        assert_eq!(
            process_taps(&mut app, l, &[tap(center(cancel))]),
            Some(center(cancel))
        );
        cancel_confirmation(&mut app);
        assert_eq!(app.modal, Modal::Controls);
        assert_eq!(app.game.outcome, Outcome::Resigned(Side::Black));
        assert!(app.touch_confirmation_opener.is_none());

        assert_eq!(process_taps(&mut app, l, &[back]), Some(back.1));
        app.set_root_modal(Modal::None);
        assert_eq!(process_taps(&mut app, l, &[replay]), None);
        cancel_confirmation(&mut app);
        assert_eq!(app.modal, Modal::None);
        assert_eq!(app.game.outcome, Outcome::Resigned(Side::Black));
    }

    #[test]
    fn replay_actions_clear_the_full_opener_and_menu_confirm_clears_its_openers() {
        for (w, h) in [
            (320, 443),
            (320, 512),
            (390, 788),
            (768, 968),
            (502, 283),
            (844, 334),
            (1014, 712),
            (1600, 500),
        ] {
            let l = Layout::for_touch(w, h);
            assert!(l.usable(), "{w}x{h}");
            let area = modal_area(l);
            let [replay, ..] = tap_targets(l);
            for action in confirmation_targets(area, Some(TouchConfirmationOpener::Replay)) {
                assert!(action.y + action.height <= replay.y - 24., "{w}x{h}");
            }
            let [confirm, ..] = confirmation_targets(area, Some(TouchConfirmationOpener::Controls));
            for opener in [3, 4, 8] {
                // New, Mode, Resign
                assert!(
                    !confirm.check_collision_recs(&controls_targets(area)[opener]),
                    "{w}x{h}"
                );
            }
        }
    }

    #[test]
    fn short_landscape_menu_keeps_capture_visible_after_the_event_expires() {
        let area = modal_area(Layout::for_touch(844, 334));
        let (top, end, footer) = menu_history_bounds(area);
        assert_eq!(end - top, 57);
        assert!(footer.is_none());

        let from = Hex::new(0, 0);
        let to = Hex::new(1, 0);
        let mut game = Game::new(game::Position {
            pieces: [
                (Hex::new(0, 5), Side::White, Kind::King),
                (Hex::new(0, -5), Side::Black, Kind::King),
                (from, Side::White, Kind::Rook),
                (to, Side::Black, Kind::Pawn),
            ]
            .into_iter()
            .map(|(hex, side, kind)| (hex, Piece { side, kind }))
            .collect(),
        });
        assert!(menu_history_events(&game, end - top).is_empty());
        assert!(menu_history_events(&game, 43).is_empty());
        game.advance(game::START_DELAY);
        let mover = game.units().iter().find(|u| u.tile() == from).unwrap().id;
        game.submit(
            mover,
            Move {
                from,
                to,
                promotion: None,
            },
        )
        .unwrap();
        game.advance(1200);
        assert_eq!(
            game.recent_events()
                .map(|event| event.kind)
                .collect::<Vec<_>>(),
            [EventKind::Capture, EventKind::Arrival],
        );
        assert_eq!(menu_history_events(&game, end - top), &game.moves[..1]);
        game.advance(2500);
        assert_eq!(game.recent_events().count(), 0);
        assert_eq!(menu_history_events(&game, end - top), &game.moves[..1]);
        assert_eq!(menu_history_events(&game, 43), &game.moves[..1]);
        assert_eq!(menu_history_events(&game, 61), &game.moves);
    }

    #[test]
    fn touch_board_and_centers_fit_phone_and_tablet_in_both_orientations() {
        for (w, h) in [(390, 788), (320, 512), (844, 334), (768, 968), (1024, 712)] {
            let l = Layout::for_touch(w, h);
            assert!(l.usable(), "{w}x{h}");
            for flip in [false, true] {
                for q in -5..=5 {
                    for r in -5..=5 {
                        let tile = Hex::new(q, r);
                        if !tile.on_board() {
                            continue;
                        }
                        let p = l.point(tile, flip);
                        assert!(
                            p.x - l.radius >= l.board.x - 0.01
                                && p.x + l.radius <= l.board.x + l.board.width + 0.01
                        );
                        assert!(
                            p.y - l.radius * SQRT3 / 2. >= l.board.y - 0.01
                                && p.y + l.radius * SQRT3 / 2. <= l.board.y + l.board.height + 0.01
                        );
                        assert_eq!(l.hex(p, flip), Some(tile));
                    }
                }
            }
        }
    }
    #[test]
    fn context_fits_tap_and_movement_guidance_outside_the_board_at_minimum_size() {
        for (w, h) in [
            (320, 443),
            (320, 512),
            (390, 788),
            (502, 283),
            (844, 334),
            (768, 968),
        ] {
            let l = Layout::for_touch(w, h);
            let area = context_area(l);
            let wide = landscape(l);
            let (_, _, rows) = context_type(area.height as i32, wide);
            assert!(l.usable(), "{w}x{h}");
            assert!(rows >= if wide { 4 } else { 2 }, "{w}x{h}");
            if wide {
                assert!(area.x > l.board.x + l.board.width);
            } else {
                assert!(area.y > board_bottom(l) as f32);
            }
            for target in tap_targets(l) {
                assert_eq!(target.y, (h - 56) as f32);
                assert_eq!(target.height, 48.);
                assert!(area.y + area.height < target.y);
                for x in [target.x, target.x + target.width] {
                    for y in [target.y, target.y + target.height] {
                        assert!(!l.accepts_board_point(Vector2::new(x, y)), "{w}x{h}");
                    }
                }
            }
        }
    }

    #[test]
    fn touch_action_distinguishes_blocked_preview_ready_and_committed() {
        let mut app = App::new();
        let tap = |app: &mut App, hex| {
            app.click_pointer_for(Side::White, None, Some(hex), BoardInput::Tap)
        };
        tap(&mut app, Hex::new(0, 5));
        assert_eq!(
            touch_action(&app),
            ("White King: No legal moves".into(), "Tap another piece.")
        );
        assert_eq!(touch_movement(&app), None);
        assert_eq!(selected_cost(&app).as_deref(), Some("Cost: 2 power"));
        tap(&mut app, Hex::new(0, 4));
        assert_eq!(selected_cost(&app).as_deref(), Some("Cost: 1 power"));
        assert_eq!(
            touch_action(&app),
            (
                "White Pawn: Wait for start".into(),
                "Hollow markers preview destinations."
            )
        );
        assert_eq!(
            touch_movement(&app),
            Some("Step to one of three forward tiles.")
        );
        assert_eq!(travel_timing(&app), None);
        app.game.advance(game::START_DELAY);
        assert_eq!(
            touch_action(&app),
            (
                "White Pawn: Choose a tile".into(),
                "Tap a dot to move or a ring to capture."
            )
        );
        assert_eq!(travel_timing(&app), Some("1.2s per step"));
        let unit = app.selected_unit(Side::White).unwrap();
        for &dest in app.targets(Side::White) {
            let (steps, ms) = app.game.preview(unit.id, dest).unwrap();
            assert_eq!(ms, 1_200 * steps.len() as u64);
        }
        app.paused = true;
        assert_eq!(travel_timing(&app), None);
        app.paused = false;
        assert_eq!(
            touch_movement(&app),
            Some("Step to one of three forward tiles.")
        );
        tap(&mut app, Hex::new(0, 3));
        let (heading, guidance) = touch_action(&app);
        assert_eq!(heading, "White Pawn to f9 / 1.2s · 0/2");
        assert_eq!(guidance, "Tap a mark to queue a move.");
        assert_eq!(touch_notice(&app), Some("White Pawn to f9."));
        assert_eq!(touch_detail(&app, guidance), guidance);
        assert_eq!(touch_movement(&app), None);
        assert_eq!(travel_timing(&app), None);
        assert_eq!(selected_cost(&app), None);
        assert_eq!(power_status(&app, Side::White), "White: 5/6 free power");
        assert_eq!(next_landing(&app), None);
        app.update(0.5);
        assert_eq!(touch_action(&app).0, "White Pawn to f9 / 0.7s · 0/2");
        app.paused = true;
        assert_eq!(
            touch_detail(&app, touch_action(&app).1),
            "White Pawn to f9."
        );
    }

    #[test]
    fn touch_uses_its_own_guidance_without_dropping_play_notices() {
        let mut app = App::new();
        app.sync_notice();
        let (_, guidance) = touch_action(&app);
        assert_eq!(
            touch_detail(&app, guidance),
            "Preview moves until the start."
        );
        assert_eq!(touch_notice(&app), None);
        for kind in [
            NoticeKind::Command,
            NoticeKind::Countdown,
            NoticeKind::Rejection,
            NoticeKind::Arrival,
            NoticeKind::MajorEvent,
        ] {
            app.notice_kind = kind;
            app.notice = "Visible feedback".into();
            assert_eq!(touch_detail(&app, guidance), "Visible feedback");
            assert_eq!(touch_notice(&app), Some("Visible feedback"));
        }
        app.paused = true;
        let (_, guidance) = touch_action(&app);
        assert_eq!(guidance, "Tap Resume to continue.");
        for notice in [
            "White Knight and Black Bishop intercepted. Both lost.",
            "Black Rook beat White Pawn near f6",
        ] {
            app.notice = notice.into();
            assert_eq!(touch_detail(&app, guidance), notice);
        }
        app.focus_paused = true;
        assert_eq!(touch_action(&app).1, "Tap to refocus, then tap Resume.");
        app.modal = Modal::MatchMenu;
        assert_eq!(
            touch_action(&app).1,
            "Close the menu to return to the board."
        );
    }

    #[test]
    fn result_banner_leaves_replay_and_other_touch_controls_uncovered() {
        for (w, h) in [(320, 443), (502, 283), (844, 390)] {
            let l = Layout::for_touch(w, h);
            assert!(l.usable());
            let banner = ui::ResultBanner::area(l);
            assert!(banner.y + banner.height < (l.height - 78) as f32);
            for control in tap_targets(l) {
                assert!(!banner.check_collision_recs(&control));
            }
        }
    }

    #[test]
    fn touch_black_can_queue_at_zero_free_power_and_trim_without_redirecting() {
        let mut app = App::new();
        let l = Layout::for_touch(320, 512);
        app.ai = false;
        app.touch_side = Side::Black;
        app.game.advance(game::START_DELAY);
        let id = app
            .game
            .units()
            .iter()
            .find(|u| u.tile() == Hex::new(0, -4))
            .unwrap()
            .id;
        process_taps(&mut app, l, &[tile_tap(l, 0, -4), tile_tap(l, 0, -3)]);
        assert_eq!(app.black_selected, Some(id));
        assert_eq!(app.game.active(Side::Black), 1);
        let (_, guidance) = touch_action(&app);
        assert_eq!(touch_detail(&app, guidance), guidance);
        app.touch_side = Side::White;
        assert_eq!(touch_detail(&app, touch_action(&app).1), app.notice);
        app.touch_side = Side::Black;

        // The unmarked hex is not a legal follow-up and cannot change the active leg.
        process_taps(&mut app, l, &[tile_tap(l, 0, -1)]);
        assert_eq!(app.notice_kind, NoticeKind::Rejection);
        assert_eq!(touch_detail(&app, guidance), app.notice);
        assert!(app.selected_unit(Side::Black).unwrap().queued().is_empty());
        assert_eq!(
            app.selected_unit(Side::Black).unwrap().waypoints().last(),
            Some(Hex::new(0, -3))
        );

        let mut orders: Vec<_> = (1..6).flat_map(|i| pawn_lane(l, Side::Black, i)).collect();
        orders.push(tile_tap(l, 0, -4));
        process_taps(&mut app, l, &orders);
        assert_eq!(app.black_selected, Some(id));
        assert_eq!(power_status(&app, Side::Black), "Black: 0/6 free power");
        assert_eq!(
            next_landing(&app).as_deref(),
            Some("Next landing: Black 1.2s")
        );
        assert!(app.can_target(Side::Black));
        process_taps(&mut app, l, &[tile_tap(l, 0, -2)]);
        assert_eq!(
            touch_action(&app),
            (
                "Lands f3 / 1.2s · 1/2 queued".into(),
                "Tap a mark to add; tap a number to trim.",
            )
        );
        process_taps(&mut app, l, &[tile_tap(l, 0, -1)]);
        assert_eq!(app.game.active(Side::Black), 6);
        assert_eq!(power_status(&app, Side::Black), "Black: 0/6 free power");
        assert_eq!(
            next_landing(&app).as_deref(),
            Some("Next landing: Black 1.2s")
        );
        assert_eq!(
            touch_action(&app),
            (
                "Lands f3 / 1.2s · 2/2 queued".into(),
                "Queue full. Tap a number to trim.",
            )
        );
        process_taps(&mut app, l, &[tile_tap(l, 0, -2)]);
        let unit = app.selected_unit(Side::Black).unwrap();
        assert!(unit.queued().is_empty());
        assert_eq!(unit.waypoints().last(), Some(Hex::new(0, -3)));
        assert_eq!(power_status(&app, Side::Black), "Black: 0/6 free power");
        assert_eq!(
            next_landing(&app).as_deref(),
            Some("Next landing: Black 1.2s")
        );
    }

    #[test]
    fn touch_both_sides_allow_six_pawns_but_never_queue_the_seventh() {
        let l = Layout::for_touch(320, 512);
        let mut app = App::new();
        app.ai = false;
        app.game.advance(game::START_DELAY);
        for side in [Side::White, Side::Black] {
            app.touch_side = side;
            let orders: Vec<_> = (0..7).flat_map(|i| pawn_lane(l, side, i)).collect();
            process_taps(&mut app, l, &orders);
            assert_eq!(app.game.active(side), 6);
            let rejection = format!("{}: Not enough power. Nothing queued.", side.name());
            assert_eq!(app.notice, rejection);
            assert_eq!(
                power_status(&app, side),
                format!("{}: 0/6 free power", side.name())
            );
            assert_eq!(
                touch_action(&app),
                (
                    format!("{} Pawn: Not enough power", side.name()),
                    "Wait or select a mover to queue."
                )
            );
            assert_eq!(touch_movement(&app), None);
            assert_eq!(travel_timing(&app), None);
            let [_, target] = pawn_lane(l, side, 6);
            process_taps(&mut app, l, &[target; 100]);
            assert_eq!(app.game.active(side), 6);
            assert_eq!(app.notice, rejection);
        }
        assert_eq!(app.game.orders().len(), 12);
        app.update(0.5);
        assert_eq!(
            next_landing(&app).as_deref(),
            Some("Next landing: White 0.7s · Black 0.7s")
        );
        app.update(0.8);
        assert!(app.game.orders().is_empty());
        assert_eq!(next_landing(&app), None);
        assert_eq!(power_status(&app, Side::White), "White: 6/6 free power");
        assert_eq!(power_status(&app, Side::Black), "Black: 6/6 free power");
        app.update(5.);
        assert!(app.game.orders().is_empty());
        assert_eq!(app.game.moves.len(), 12);
        for side in [Side::White, Side::Black] {
            let sign = -side.forward().r;
            assert!(
                app.game
                    .units()
                    .iter()
                    .any(|u| u.piece.side == side && u.tile() == Hex::new(3 * sign, sign))
            );
        }
    }

    #[test]
    fn touch_shows_cost_and_rejects_an_expensive_piece_with_power_still_free() {
        let l = Layout::for_touch(320, 512);
        let mut app = App::new();
        app.ai = false;
        app.game = Game::new(game::Position {
            pieces: [
                (Hex::new(0, 5), Side::White, Kind::King),
                (Hex::new(0, -5), Side::Black, Kind::King),
                (Hex::new(-2, 3), Side::White, Kind::Queen),
                (Hex::new(0, 3), Side::White, Kind::Pawn),
                (Hex::new(2, 2), Side::White, Kind::Rook),
            ]
            .into_iter()
            .map(|(hex, side, kind)| (hex, Piece { side, kind }))
            .collect(),
        });
        app.game.advance(game::START_DELAY);
        process_taps(
            &mut app,
            l,
            &[
                tile_tap(l, -2, 3),
                tile_tap(l, -2, 2),
                tile_tap(l, 0, 3),
                tile_tap(l, 0, 2),
                tile_tap(l, 2, 2),
            ],
        );
        assert_eq!(app.game.active(Side::White), 2);
        assert_eq!(power_status(&app, Side::White), "White: 1/6 free power");
        assert_eq!(selected_cost(&app).as_deref(), Some("Cost: 3 power"));
        assert_eq!(touch_action(&app).0, "White Rook: Not enough power");
        assert_eq!(touch_movement(&app), None);
        assert_eq!(travel_timing(&app), None);
        assert!(
            app.targets(Side::White)
                .iter()
                .any(|mv| mv.to == Hex::new(2, 1))
        );
        process_taps(&mut app, l, &[tile_tap(l, 2, 1)]);
        assert_eq!(app.notice, "White: Not enough power. Nothing queued.");
        assert_eq!(app.game.orders().len(), 2);
    }

    #[test]
    fn touch_cannot_control_cpu_or_issue_orders_while_paused() {
        let mut app = App::new();
        app.game.advance(game::START_DELAY);
        let black = app
            .game
            .units()
            .iter()
            .find(|u| u.tile() == Hex::new(0, -4))
            .unwrap()
            .id;
        app.click_pointer_for(
            Side::Black,
            Some(black),
            Some(Hex::new(0, -4)),
            BoardInput::Tap,
        );
        assert!(app.black_selected.is_none());
        app.ai = false;
        app.paused = true;
        app.click_pointer_for(
            Side::Black,
            Some(black),
            Some(Hex::new(0, -4)),
            BoardInput::Tap,
        );
        app.click_pointer_for(Side::Black, None, Some(Hex::new(0, -3)), BoardInput::Tap);
        assert!(app.black_selected.is_none());
        assert!(app.game.orders().is_empty());
    }
}
