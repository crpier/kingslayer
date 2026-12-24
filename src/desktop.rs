//! The desktop table: four floating corners and a sheet for everything else.
use super::*;
use ui::Icon;

const PAPER: Color = Color::new(240, 235, 224, 255);
const MIST: Color = Color::new(191, 199, 193, 255);
const QUIET: Color = Color::new(156, 169, 164, 255);
const WHEAT: Color = Color::new(217, 191, 149, 255);
const WARM: Color = Color::new(245, 180, 161, 255);
const INK: Color = Color::new(14, 20, 23, 255);
const SHEET: Color = Color::new(25, 34, 36, 255);
const DIAGRAM: Color = Color::new(32, 43, 45, 255);
const RULE: Color = Color::new(62, 76, 77, 255);
const EDGE: i32 = 28;
const CORNER: i32 = 256;

#[derive(Clone, Copy)]
struct Pointer {
    pos: Vector2,
    click: bool,
}

impl Pointer {
    /// Text is the control; only the hover state needs a backing surface.
    fn label(
        self,
        d: &mut Canvas<'_, '_>,
        area: Rectangle,
        label: &str,
        icon: Option<Icon>,
        tone: Color,
        enabled: bool,
    ) -> bool {
        let hovered = enabled && area.check_collision_point_rec(self.pos);
        if hovered {
            ui::panel(d, area, PAPER.alpha(0.10), Color::BLANK, 6.);
        }
        let color = if !enabled {
            QUIET
        } else if hovered && tone != WARM {
            PAPER
        } else {
            tone
        };
        let extra = if icon.is_some() { 21 } else { 0 };
        let size = (15..=17)
            .rev()
            .find(|&n| d.measure_text(label, n) + extra + 4 <= area.width as i32)
            .unwrap_or(15);
        let width = d.measure_text(label, size) + extra;
        let center = area.y + area.height / 2.;
        let mut x = area.x + (area.width - width as f32) / 2.;
        if let Some(icon) = icon {
            ui::icon(d, icon, Vector2::new(x + 7., center), 15., color);
            x += 21.;
        }
        d.draw_text(
            label,
            x.round() as i32,
            center as i32 - size / 2,
            size,
            color,
        );
        hovered && self.click
    }
}

#[derive(Clone, Copy)]
enum ModalAction {
    Back,
    Child(Modal),
    Tab(Modal),
    Root(Modal),
    Confirm,
    Flip,
    Match,
    Rematch,
}

impl ModalAction {
    fn apply(self, app: &mut App) {
        match self {
            Self::Back => app.back_from_modal(),
            Self::Child(modal) => app.open_match_menu_child(modal),
            Self::Tab(modal) => app.modal = modal,
            Self::Root(modal) => app.set_root_modal(modal),
            Self::Confirm => confirm(app),
            Self::Flip => app.flip = !app.flip,
            Self::Match => {
                app.set_root_modal(Modal::None);
                app.online_action("menu");
            }
            Self::Rematch => app.online_action("rematch"),
        }
    }
}

#[derive(Clone, Copy)]
struct ModalButton {
    area: Rectangle,
    label: &'static str,
    icon: Icon,
    action: ModalAction,
}

impl ModalButton {
    fn draw(
        self,
        d: &mut Canvas<'_, '_>,
        pointer: Pointer,
        tone: Color,
        enabled: bool,
    ) -> Option<ModalAction> {
        pointer
            .label(d, self.area, self.label, Some(self.icon), tone, enabled)
            .then_some(self.action)
    }
}

fn rect(x: i32, y: i32, w: i32, h: i32) -> Rectangle {
    Rectangle::new(x as f32, y as f32, w as f32, h as f32)
}

fn pt(x: i32, y: i32) -> Vector2 {
    Vector2::new(x as f32, y as f32)
}

fn right_text(d: &mut Canvas<'_, '_>, text: &str, right: i32, y: i32, size: i32, color: Color) {
    d.draw_text(text, right - d.measure_text(text, size), y, size, color);
}

fn rule(d: &mut Canvas<'_, '_>, x: i32, y: i32, width: i32) {
    d.draw_line(x, y, x + width, y, RULE);
}

fn match_tool_areas(w: i32) -> [Rectangle; 2] {
    [rect(w - 194, 24, 98, 36), rect(w - 90, 24, 72, 36)]
}

/// Unlike other desktop HUD actions, these buttons must take effect before the tick.
pub(super) fn process_match_tool_click(
    app: &mut App,
    l: Layout,
    point: Vector2,
    pause_key_pressed: bool,
) -> bool {
    if app.modal != Modal::None || app.focus_paused || !app.online_can_input() {
        return false;
    }
    let [pause, menu] = match_tool_areas(l.width);
    if app.game.outcome == Outcome::Playing && pause.check_collision_point_rec(point) {
        if !pause_key_pressed {
            app.toggle_pause();
        }
    } else if menu.check_collision_point_rec(point) {
        app.set_root_modal(Modal::MatchMenu);
    } else {
        return false;
    }
    true
}

fn match_tools(app: &App, d: &mut Canvas<'_, '_>, w: i32, mouse: Vector2, enabled: bool) {
    let playing = app.game.outcome == Outcome::Playing;
    let [pause, menu] = match_tool_areas(w);
    let pointer = Pointer {
        pos: mouse,
        click: false,
    };
    if playing {
        let (label, icon) = if app.paused {
            ("Resume", Icon::Play)
        } else {
            ("Pause", Icon::Pause)
        };
        pointer.label(d, pause, label, Some(icon), PAPER, enabled);
    }
    pointer.label(d, menu, "Menu", Some(Icon::Menu), PAPER, enabled);

    // Show match time, not time spent counting down or sitting in a menu.
    let elapsed = app.game.now().saturating_sub(game::START_DELAY) / 1_000;
    let clock = format!("{:02}:{:02}", elapsed / 60, elapsed % 60);
    let right = w - EDGE;
    ui::icon(
        d,
        Icon::Clock,
        pt(right - d.measure_text(&clock, 19) - 13, 79),
        14.,
        MIST,
    );
    right_text(d, &clock, right, 70, 19, MIST);
    if playing && app.frozen() {
        right_text(d, &status_label(app), right, 93, 15, PAPER);
    }
}

fn participant(
    app: &mut App,
    d: &mut Canvas<'_, '_>,
    l: Layout,
    side: Side,
    threatened: bool,
    pointer: Pointer,
    enabled: bool,
) {
    let top = (side == Side::Black) != app.flip;
    let x = |n: i32| if top { n } else { l.width - n };
    let y = |n: i32, height: i32| if top { n } else { l.height - n - height };
    let anchor = x(58);

    d.piece(
        Piece {
            side,
            kind: Kind::King,
        },
        pt(x(36), y(42, 0)),
        28.,
    );
    let name = side.name();
    let name_x = if top {
        anchor
    } else {
        anchor - d.title_width(name, 23)
    };
    d.title(name, name_x, y(29, 26), 23, PAPER);
    let online_side = app.online_side();
    if online_side.is_none() && app.ai && side == Side::Black {
        let label = format!("CPU: {}", app.cpu_level.name());
        if pointer.label(
            d,
            rect(x(165) - 49, y(24, 36), 98, 36),
            &label,
            None,
            MIST,
            enabled,
        ) {
            app.cycle_cpu();
        }
    } else {
        let role = match (online_side, app.ai, side) {
            (Some(own), _, side) if own == side => "You",
            (Some(_), _, _) => "Opponent",
            (None, true, _) => "You",
            (None, false, Side::White) => "Mouse",
            (None, false, Side::Black) => "Keyboard",
        };
        let size = 16;
        let role_w = d.measure_text(role, size);
        let role_x = if top { x(132) } else { x(132) - role_w };
        d.draw_text(role, role_x, y(34, 16), size, MIST);
    }

    let free = app.game.power_free(side);
    let row = y(64, 17);
    let left = if top { anchor } else { anchor - 144 };
    let power = format!("Power {free}/{}", game::POWER_LIMIT);
    d.draw_text(&power, left, row, 16, PAPER);
    for i in 0..game::POWER_LIMIT {
        let color = if i < free { WHEAT } else { RULE };
        d.draw_circle(left + 96 + i as i32 * 9, row + 8, 2.5, color);
    }

    let losses = format!("Lost {}", app.game.captured_count(side));
    let context = [
        (losses.as_str(), MIST),
        (" · ", QUIET),
        ("King threatened", WARM),
    ];
    participant_line(
        d,
        &context[..if threatened { 3 } else { 1 }],
        anchor,
        y(87, 17),
        top,
    );
    if let Some(landing) = next_landing(app, side) {
        participant_line(d, &[(&landing, MIST)], anchor, y(108, 17), top);
    }
}

fn next_landing(app: &App, side: Side) -> Option<String> {
    if app.game.outcome != Outcome::Playing {
        return None;
    }
    app.landing_times(side)
        .min()
        .map(|ms| format!("Next landing {}", seconds_label(ms)))
}

fn participant_line(
    d: &mut Canvas<'_, '_>,
    runs: &[(&str, Color)],
    anchor: i32,
    y: i32,
    left: bool,
) {
    let size = 15;
    let width: i32 = runs
        .iter()
        .map(|(text, _)| d.measure_text(text, size))
        .sum();
    let mut x = if left { anchor } else { anchor - width };
    for &(text, color) in runs {
        d.draw_text(text, x, y, size, color);
        x += d.measure_text(text, size);
    }
}

fn hover_label(app: &App, l: Layout, mouse: Vector2, hover: Option<Hex>) -> Option<String> {
    if app.frozen() || !app.online_can_input() || app.modal != Modal::None {
        return None;
    }
    let keyboard = app.online_side().is_none()
        && !app.ai
        && app.inspected == Side::Black
        && (app.black_selected.is_some() || hover.is_none());
    let (side, hex) = if keyboard {
        (Side::Black, app.black_cursor)
    } else {
        (app.pointer_side(), hover?)
    };
    let hit = (!keyboard)
        .then(|| l.pick(&app.game, mouse, app.flip))
        .flatten()
        .and_then(|id| app.game.unit(id))
        .or_else(|| app.stationary_at(hex));
    let hex_name = hex.label();
    if app.targets(side).iter().any(|mv| mv.to == hex) {
        Some(format!("{hex_name} / marked destination"))
    } else if let Some(u) = hit {
        Some(format!(
            "{hex_name} / {} {}",
            u.piece.side.name(),
            u.piece.kind.name()
        ))
    } else {
        Some(format!("Hex {hex_name}"))
    }
}

fn note_lines<'a>(d: &Canvas<'_, '_>, text: &'a str, size: i32) -> Vec<&'a str> {
    let mut lines = Vec::new();
    if text.is_empty() {
        return lines;
    }
    let mut head = 0;
    for (tail, _) in text
        .match_indices(' ')
        .chain(std::iter::once((text.len(), "")))
    {
        if d.measure_text(&text[head..tail], size) > CORNER - EDGE - 4
            && let Some(split) = text[head..tail].rfind(' ')
        {
            lines.push(&text[head..head + split]);
            head += split + 1;
        }
    }
    lines.push(&text[head..]);
    lines
}

impl App {
    pub(super) fn notice_repeats_travel(&self, unit: &game::Unit) -> bool {
        // Friendly routes reserve their destinations, so a marching unit's side,
        // kind and endpoint uniquely identify its successful move announcement.
        self.notice_kind == NoticeKind::Command
            && unit.waypoints().last().is_some_and(|to| {
                self.notice
                    == format!(
                        "{} {} to {}.",
                        unit.piece.side.name(),
                        unit.piece.kind.name(),
                        to.label()
                    )
            })
    }
}

fn feedback_notes<'a>(app: &'a App, selected: Option<&game::Unit>) -> [(&'a str, Color); 2] {
    let paused = app.modal == Modal::None && (app.paused || app.focus_paused);
    let guidance = if app.online_side().is_some() && (paused || !app.online_can_input()) {
        "Check the online status above."
    } else if paused && app.focus_paused {
        if app.paused {
            "Refocus, then press P to resume."
        } else if cfg!(target_os = "emscripten") {
            "Click the board to refocus."
        } else {
            "Refocus this window to continue."
        }
    } else if paused {
        "Press P or click Resume."
    } else if app.notice_kind == NoticeKind::Guidance {
        match selected.map(|u| app.piece_state(u)) {
            None => "Select a piece, then a mark.",
            Some("committed") => "",
            Some("blocked") => "No legal moves. Try another piece.",
            Some("waiting") if app.game.now() >= game::START_DELAY => {
                "Wait for power, or select a mover to queue."
            }
            Some("waiting") => "Preview only. Orders open at the start.",
            _ => "Choose a marked hex.",
        }
    } else {
        ""
    };
    let notice = if app.notice_kind == NoticeKind::Guidance
        || selected.is_some_and(|u| app.notice_repeats_travel(u))
    {
        ""
    } else {
        app.notice.as_str()
    };
    let tint = match app.notice_kind {
        NoticeKind::Countdown | NoticeKind::Rejection => WARM,
        NoticeKind::Arrival | NoticeKind::MajorEvent => PAPER,
        _ => MIST,
    };
    // Pausing adds guidance without replacing the notice the player stopped to read.
    [(guidance, MIST), (notice, tint)]
}

fn mover_status(app: &App, unit: &game::Unit) -> Option<String> {
    let travel = app.travel_hint(unit)?;
    let len = unit.queued().len();
    let travel = if len == 0 {
        travel
    } else {
        travel.replacen("To ", "Landing ", 1)
    };
    Some(format!("{travel} · {len}/{} queued", game::QUEUE_LIMIT))
}

fn queue_guidance(app: &App, selected: Option<&game::Unit>) -> [&'static str; 2] {
    let Some(unit) = selected.filter(|u| u.marching()) else {
        return ["", ""];
    };
    if !app.orders_open() || !app.online_can_input() || app.modal != Modal::None {
        return ["", ""];
    }
    let side = unit.piece.side;
    let pointer = side == app.pointer_side();
    let len = unit.queued().len();
    let append = if len >= game::QUEUE_LIMIT {
        "Queue full."
    } else if app.targets(side).is_empty() {
        "No legal follow-up."
    } else if app.can_target(side) && pointer {
        "Click a mark to queue."
    } else if app.can_target(side) {
        "Space on a mark to queue."
    } else {
        ""
    };
    let undo = if len == 0 {
        ""
    } else if pointer {
        "Right-click a number to trim."
    } else {
        "Space on a number to trim."
    };
    [append, undo]
}

fn replay_button(l: Layout, online: bool) -> ModalButton {
    let (width, label, action) = if online {
        (116, "Rematch", ModalAction::Rematch)
    } else {
        (101, "Replay", ModalAction::Root(Modal::NewGame))
    };
    ModalButton {
        area: rect(19, l.height - 42, width, 34),
        label,
        icon: Icon::New,
        action,
    }
}

fn feedback(
    app: &mut App,
    d: &mut Canvas<'_, '_>,
    l: Layout,
    pointer: Pointer,
    hover: Option<Hex>,
    enabled: bool,
) {
    let h = l.height;
    if app.game.outcome != Outcome::Playing {
        if let Some(action) =
            replay_button(l, app.online_side().is_some()).draw(d, pointer, WHEAT, enabled)
        {
            action.apply(app);
        }
        return;
    }

    let selected = app.selected_unit(app.inspected);
    let state = selected.map(|u| app.piece_state(u));
    let paused = app.modal == Modal::None && (app.paused || app.focus_paused);
    let idle = selected.is_none() && !paused && app.notice_kind == NoticeKind::Guidance;
    let mut y = if idle { h - 82 } else { h - 109 };
    if let (Some(u), Some(state)) = (selected, state) {
        let label = format!("{} {} ({state})", u.piece.side.name(), u.piece.kind.name());
        let size = (16..=19)
            .rev()
            .find(|&n| d.measure_text(&label, n) <= CORNER - EDGE - 4)
            .unwrap_or(16);
        d.draw_text(&label, EDGE, y, size, PAPER);
        y += 24;
        if !u.marching() {
            let cost = format!("Power {}", u.piece.kind.power());
            d.draw_text(&cost, EDGE, y, 15, MIST);
            y += 18;
        }
    } else if idle {
        d.draw_text("Capture the enemy king.", EDGE, y, 18, PAPER);
        y += 23;
    }

    let travel = selected.and_then(|u| mover_status(app, u));
    let notes = feedback_notes(app, selected);
    let lines_at = |size| {
        std::iter::once((travel.as_deref().unwrap_or(""), MIST))
            .chain(notes)
            .flat_map(|(text, tint)| {
                note_lines(d, text, size)
                    .into_iter()
                    .map(move |line| (line, tint))
            })
            .collect::<Vec<_>>()
    };
    let (size, lines) = (14..=16)
        .rev()
        .find_map(|size| {
            let lines = lines_at(size);
            (y + lines.len() as i32 * (size + 4) <= h - 5).then_some((size, lines))
        })
        .unwrap_or_else(|| (14, lines_at(14)));
    for (line, tint) in lines {
        d.draw_text(line, EDGE, y, size, tint);
        y += size + 4;
    }

    // Travel and play feedback are always shown before optional queue coaching
    // and hover details. Keep the existing inspector and its corner footprint.
    let hover = hover_label(app, l, pointer.pos, hover);
    for line in queue_guidance(app, selected)
        .into_iter()
        .chain(hover.as_deref())
    {
        let lines = note_lines(d, line, 15);
        if y + lines.len() as i32 * 18 <= h - 3 {
            for line in lines {
                d.draw_text(line, EDGE, y, 15, MIST);
                y += 18;
            }
        }
    }
}

pub(super) fn draw(
    app: &mut App,
    d: &mut Canvas<'_, '_>,
    l: Layout,
    mouse: Vector2,
    click: bool,
    hover: Option<Hex>,
    danger: [bool; 2],
) {
    let modal_before = app.modal;
    let input = app.online_can_input();
    let enabled = modal_before == Modal::None && !app.focus_paused && input;
    let pointer = Pointer { pos: mouse, click };
    match_tools(app, d, l.width, mouse, enabled);
    for (i, side) in [Side::White, Side::Black].into_iter().enumerate() {
        participant(app, d, l, side, danger[i], pointer, enabled);
    }
    feedback(app, d, l, pointer, hover, enabled);
    if app.modal != Modal::None {
        dialog(
            app,
            d,
            l,
            Pointer {
                click: input && click && modal_before == app.modal,
                ..pointer
            },
        );
    }
}

fn dialog(app: &mut App, d: &mut Canvas<'_, '_>, l: Layout, pointer: Pointer) {
    d.draw_rectangle(0, 0, l.width, l.height, INK.alpha(0.71));
    let action = match app.modal {
        Modal::MatchMenu => match_menu(app, d, l, pointer),
        Modal::Help | Modal::Movement | Modal::Controls => guide(app, d, l, pointer),
        Modal::NewGame | Modal::Mode | Modal::Resign(_) => confirmation(app, d, l, pointer),
        Modal::None => None,
    };
    // Finish the old sheet before navigating. The destination never sees this click.
    if let Some(action) = action {
        action.apply(app);
    }
}

fn dialog_frame(d: &mut Canvas<'_, '_>, x: i32, y: i32, w: i32, h: i32) {
    ui::panel(
        d,
        rect(x - 5, y + 7, w + 10, h + 4),
        INK.alpha(0.52),
        Color::BLANK,
        12.,
    );
    ui::panel(d, rect(x, y, w, h), SHEET, RULE, 9.);
}

const MATCH_MENU_SIZE: (i32, i32) = (560, 500);

fn match_menu_buttons(x: i32, y: i32) -> [ModalButton; 5] {
    [
        (20, 77, "New", Icon::New, ModalAction::Child(Modal::NewGame)),
        (101, 84, "Mode", Icon::Mode, ModalAction::Child(Modal::Mode)),
        (187, 72, "Flip", Icon::Flip, ModalAction::Flip),
        (
            299,
            93,
            "Rules",
            Icon::Book,
            ModalAction::Child(Modal::Help),
        ),
        (
            397,
            140,
            "Shortcuts",
            Icon::Menu,
            ModalAction::Child(Modal::Controls),
        ),
    ]
    .map(|(offset, width, label, icon, action)| ModalButton {
        area: rect(x + offset, y + 115, width, 36),
        label,
        icon,
        action,
    })
}

fn menu_buttons(x: i32, y: i32, online: bool) -> impl Iterator<Item = ModalButton> {
    match_menu_buttons(x, y)
        .into_iter()
        .filter_map(move |button| match (online, button.action) {
            (true, ModalAction::Child(Modal::NewGame)) => Some(ModalButton {
                area: rect(x + 20, y + 115, 145, 36),
                label: "Match",
                icon: Icon::Menu,
                action: ModalAction::Match,
            }),
            (true, ModalAction::Child(Modal::Mode)) => None,
            _ => Some(button),
        })
}

fn resign_button(x: i32, y: i32, single_side: bool, side: Side) -> ModalButton {
    let (offset, label) = match (single_side, side) {
        (true, _) => (389, "Resign"),
        (false, Side::White) => (389, "Resign White"),
        (false, Side::Black) => (233, "Resign Black"),
    };
    ModalButton {
        area: rect(x + offset, y + 442, 148, 36),
        label,
        icon: Icon::Flag,
        action: ModalAction::Child(Modal::Resign(side)),
    }
}

fn menu_resign_buttons(
    x: i32,
    y: i32,
    online_side: Option<Side>,
    ai: bool,
) -> impl Iterator<Item = ModalButton> {
    let buttons = if let Some(side) = online_side {
        [Some(resign_button(x, y, true, side)), None]
    } else {
        [
            Some(resign_button(x, y, ai, Side::White)),
            (!ai).then(|| resign_button(x, y, ai, Side::Black)),
        ]
    };
    buttons.into_iter().flatten()
}

fn match_menu_close(x: i32, y: i32, resume: bool) -> ModalButton {
    let (label, icon) = if resume {
        ("Resume", Icon::Play)
    } else {
        ("Close", Icon::Close)
    };
    ModalButton {
        area: rect(x + 422, y + 25, 110, 38),
        label,
        icon,
        action: ModalAction::Back,
    }
}

fn match_menu(
    app: &mut App,
    d: &mut Canvas<'_, '_>,
    l: Layout,
    pointer: Pointer,
) -> Option<ModalAction> {
    let (w, h) = MATCH_MENU_SIZE;
    let (x, y) = ((l.width - w) / 2, (l.height - h) / 2);
    dialog_frame(d, x, y, w, h);
    d.title("Match menu", x + EDGE, y + 26, 34, PAPER);
    let online_side = app.online_side();
    let online = online_side.is_some();
    let playing = app.game.outcome == Outcome::Playing;
    let context = if let Some(side) = online_side {
        let note = if playing {
            "Menus don't pause play"
        } else {
            "Finished"
        };
        format!("Online · You: {} / {note}", side.name())
    } else {
        let mode = if app.ai {
            format!("Solo · CPU {}", app.cpu_level.name())
        } else {
            "Local · Two players".into()
        };
        let state = if playing { "Paused" } else { "Finished" };
        format!("{mode} / {state}")
    };
    d.draw_text(&context, x + EDGE, y + 72, 16, MIST);
    let resume = !online && playing && !app.paused && !app.focus_paused;
    let mut action = match_menu_close(x, y, resume).draw(d, pointer, PAPER, true);
    rule(d, x + EDGE, y + 103, w - EDGE * 2);

    for button in menu_buttons(x, y, online) {
        action = action.or(button.draw(d, pointer, PAPER, true));
    }

    promotion(app, d, x, y, pointer);
    rule(d, x + EDGE, y + 247, w - EDGE * 2);
    history(app, d, x + EDGE, y + 262, w - EDGE * 2);
    if playing {
        rule(d, x + EDGE, y + 427, w - EDGE * 2);
        for button in menu_resign_buttons(x, y, online_side, app.ai) {
            action = action.or(button.draw(d, pointer, WARM, true));
        }
    }
    action
}

fn history(app: &App, d: &mut Canvas<'_, '_>, x: i32, y: i32, width: i32) {
    d.title("Recent history", x, y, 25, PAPER);
    if app.game.moves.is_empty() {
        d.draw_text("No arrivals or captures yet.", x, y + 40, 16, MIST);
        return;
    }
    let caption = format!("{} recorded", app.game.moves.len());
    right_text(d, &caption, x + width, y + 8, 15, MIST);
    for (i, entry) in app.game.moves.iter().rev().take(5).enumerate() {
        let tone = if i == 0 { PAPER } else { MIST };
        fit_line(d, entry, x, y + 39 + i as i32 * 23, width, 16, tone);
    }
}

fn choose_promotion(app: &mut App, side: Side, kind: Kind) {
    app.promotion[usize::from(side == Side::Black)] = kind;
    app.game.set_promotion(side, kind);
    app.feedback(format!("{} promotion preset: {}", side.name(), kind.name()));
}

fn promotion(app: &mut App, d: &mut Canvas<'_, '_>, x: i32, y: i32, pointer: Pointer) {
    d.title("Pawn promotion", x + EDGE, y + 175, 25, PAPER);
    if let Some(side) = app.online_side().or(app.ai.then_some(Side::White)) {
        for (i, kind) in Kind::PROMOTIONS.into_iter().enumerate() {
            let cx = x + 330 + i as i32 * 54;
            let area = rect(cx - 24, y + 178, 48, 44);
            let hovered = area.check_collision_point_rec(pointer.pos);
            if hovered {
                ui::panel(d, area, PAPER.alpha(0.10), Color::BLANK, 6.);
            }
            if hovered && pointer.click {
                choose_promotion(app, side, kind);
            }
            d.piece(Piece { side, kind }, pt(cx, y + 200), 28.);
        }
        let selected = app.promotion[usize::from(side == Side::Black)];
        let index = Kind::PROMOTIONS
            .iter()
            .position(|&k| k == selected)
            .unwrap_or_default();
        let cx = x + 330 + index as i32 * 54;
        d.draw_line(cx - 10, y + 223, cx + 10, y + 223, WHEAT);
        d.draw_text(
            &format!("{} · {}", side.name(), selected.name()),
            x + EDGE,
            y + 209,
            16,
            MIST,
        );
    } else {
        for (i, side) in [Side::White, Side::Black].into_iter().enumerate() {
            let kind = app.promotion[i];
            let label = format!("{}: {}", side.name(), kind.name());
            if pointer.label(
                d,
                rect(x + 220 + i as i32 * 158, y + 179, 150, 42),
                &label,
                Some(Icon::Next),
                PAPER,
                true,
            ) {
                let next = Kind::PROMOTIONS
                    .iter()
                    .position(|&k| k == kind)
                    .unwrap_or_default()
                    + 1;
                choose_promotion(app, side, Kind::PROMOTIONS[next % Kind::PROMOTIONS.len()]);
            }
        }
    }
}

const GUIDE_SIZE: (i32, i32) = (784, 568);

fn guide_back(x: i32, y: i32) -> ModalButton {
    ModalButton {
        area: rect(x + GUIDE_SIZE.0 - 134, y + 30, 110, 36),
        label: "Back [Esc]",
        icon: Icon::Back,
        action: ModalAction::Back,
    }
}

fn guide_tabs(body: i32, y: i32) -> [(Modal, ModalButton); 3] {
    [
        (0, Modal::Help, "Game rules", Icon::Book, 136),
        (144, Modal::Movement, "Piece movement", Icon::Star, 166),
        (318, Modal::Controls, "Shortcuts", Icon::Menu, 130),
    ]
    .map(|(offset, page, label, icon, width)| {
        (
            page,
            ModalButton {
                area: rect(body + offset, y + 92, width, 34),
                label,
                icon,
                action: ModalAction::Tab(page),
            },
        )
    })
}

fn guide(app: &App, d: &mut Canvas<'_, '_>, l: Layout, pointer: Pointer) -> Option<ModalAction> {
    let (w, h) = GUIDE_SIZE;
    let (x, y) = ((l.width - w) / 2, (l.height - h) / 2);
    let (body, width) = (x + 24, w - 48);
    dialog_frame(d, x, y, w, h);
    let title = match app.modal {
        Modal::Movement => "How the pieces move",
        Modal::Controls => "Game controls",
        _ => "The Hex Chess field guide",
    };
    d.title(title, body, y + 31, 39, PAPER);
    let mut action = guide_back(x, y).draw(d, pointer, MIST, true);
    for (page, button) in guide_tabs(body, y) {
        let ink = if page == app.modal { PAPER } else { MIST };
        action = action.or(button.draw(d, pointer, ink, true));
        if page == app.modal {
            let left = button.area.x as i32;
            let width = button.area.width as i32;
            d.draw_line(left + 18, y + 130, left + width - 18, y + 130, MIST);
        }
    }
    rule(d, body, y + 136, width);
    match app.modal {
        Modal::Help => rules(d, body, y + 148, width),
        Modal::Movement => movement(d, body, y + 148, width, app.flip),
        Modal::Controls => shortcuts(d, body, y + 148, width, app.online_side().is_some()),
        _ => {}
    }
    action
}

fn rules(d: &mut Canvas<'_, '_>, x: i32, y: i32, w: i32) {
    for (side, offset) in [(Side::White, 100), (Side::Black, w - 100)] {
        d.piece(
            Piece {
                side,
                kind: Kind::King,
            },
            pt(x + offset, y + 54),
            46.,
        );
    }
    let title = "Capture the enemy king";
    d.title(
        title,
        x + (w - d.title_width(title, 34)) / 2,
        y + 19,
        34,
        PAPER,
    );
    for (offset, line) in [
        (62, "Three seconds to preview. Then both sides play."),
        (84, "King threats warn you; your reply is up to you."),
    ] {
        d.draw_text(
            line,
            x + (w - d.measure_text(line, 16)) / 2,
            y + offset,
            16,
            MIST,
        );
    }

    let principles = [
        (
            "Six power per side",
            "Power is both travel cost and combat strength. The corner shows how much is still free. See Piece movement for costs.",
        ),
        (
            "Moves are committed",
            "Queue two steps; they reserve no lanes or power. Trim at a number. The queue drops if the next step cannot start.",
        ),
        (
            "Land or intercept",
            "Stationary foes fall at waypoints. Stronger movers win; both fall in a tie. Airborne knights avoid contact.",
        ),
        (
            "Promotion and timing",
            "Pawns promote at the far rim. Set your choice with 1–4. Steps and jumps take 1.2s; a king step takes 0.8s.",
        ),
    ];
    let width = (w - 36) / 2;
    for (i, (title, body)) in principles.into_iter().enumerate() {
        let cx = x + i as i32 % 2 * (width + 36);
        let cy = y + 130 + i as i32 / 2 * 113;
        rule(d, cx, cy, width);
        d.title(title, cx, cy + 12, 24, PAPER);
        wrapped(d, body, cx, cy + 44, width - 8, 16, MIST);
    }
    rule(d, x, y + 362, w);
    d.draw_text(
        "Draw: both kings fall at once, or three active minutes pass without a capture or pawn advance.",
        x, y + 376, 15, MIST,
    );
}

fn movement(d: &mut Canvas<'_, '_>, x: i32, y: i32, w: i32, flipped: bool) {
    let direction = if flipped {
        "White pawns face down; Black pawns face up."
    } else {
        "White pawns face up; Black pawns face down."
    };
    let sage = Color::new(166, 203, 181, 255);
    d.draw_circle(x + 6, y + 9, 3.5, sage);
    d.draw_text(
        "Dots mark legal destinations on an empty board.",
        x + 18,
        y,
        15,
        MIST,
    );
    right_text(d, direction, x + w, y, 15, MIST);
    let cards = [
        (Kind::King, "One touching tile", "Any direction"),
        (
            Kind::Bishop,
            "Walk one or two steps",
            "May turn; cannot jump",
        ),
        (
            Kind::Knight,
            "Jump to the second ring",
            "Ignores intervening pieces",
        ),
        (
            Kind::Rook,
            "Slide along a straight row",
            "Stop at the first piece",
        ),
        (
            Kind::Queen,
            "Rook slides + bishop walks",
            "Long slides or short walks",
        ),
        (
            Kind::Pawn,
            "One step into the front fan",
            "Moves and captures alike",
        ),
    ];
    let width = (w - 24) / 3;
    for (i, (kind, first, second)) in cards.into_iter().enumerate() {
        let cx = x + i as i32 % 3 * (width + 12);
        let cy = y + 26 + i as i32 / 3 * 190;
        rule(d, cx, cy, width);
        d.title(kind.name(), cx + 13, cy + 7, 23, PAPER);
        let power = format!("Power {}", kind.power());
        right_text(d, &power, cx + width - 13, cy + 12, 15, MIST);
        let side = if i % 2 == 0 || kind == Kind::Pawn {
            Side::White
        } else {
            Side::Black
        };
        let center = pt(cx + width / 2, cy + 82);
        miniature(d, center, Piece { side, kind }, flipped, sage);
        d.draw_text(first, cx + 13, cy + 141, 16, PAPER);
        d.draw_text(second, cx + 13, cy + 161, 15, MIST);
    }
}

fn miniature(d: &mut Canvas<'_, '_>, center: Vector2, piece: Piece, flipped: bool, sage: Color) {
    let origin = Hex::new(0, 0);
    let position = game::Position {
        pieces: [(origin, piece)].into_iter().collect(),
    };
    let reach = position.legal_from(origin);
    let (rings, r) = if matches!(piece.kind, Kind::Queen | Kind::Rook) {
        (5, 5.25)
    } else {
        (3, 8.20)
    };
    let direction = if flipped { -1. } else { 1. };
    for q in -rings..=rings {
        for r_axial in -rings..=rings {
            let tile = Hex::new(q, r_axial);
            if tile.distance(origin) > rings {
                continue;
            }
            let p = center
                + Vector2::new(1.5 * q as f32, SQRT3 * (r_axial as f32 + q as f32 / 2.))
                    * r
                    * direction;
            let legal = reach.iter().any(|mv| mv.to == tile);
            let fill = if tile == origin {
                WHEAT.alpha(0.34)
            } else if legal {
                sage.alpha(0.25)
            } else {
                DIAGRAM
            };
            d.draw_poly(p, 6, r - 0.4, 0., fill);
            if legal {
                d.draw_circle_v(p, (r * 0.24).max(1.4), sage);
            }
        }
    }
    d.piece(piece, center, if rings == 5 { 11. } else { 15. });
}

fn shortcuts(d: &mut Canvas<'_, '_>, x: i32, y: i32, w: i32, online: bool) {
    let half = (w - 12) / 2;
    let groups: &[(&str, &[(&str, &str)])] = if online {
        &[(
            "Your side / mouse",
            &[
                ("Click", "Select, move or queue"),
                ("Right click", "Trim from a number, or deselect"),
                ("1-4", "Set your promotion preset"),
                ("R", "Ask to resign your side"),
            ],
        )]
    } else {
        &[
            (
                "White / mouse",
                &[
                    ("Click", "Select, move or queue"),
                    ("Right click", "Trim from a number, or deselect"),
                    ("Backspace", "Solo: undo last queued move"),
                    ("1-4", "Set the promotion preset"),
                    ("R", "Ask to resign as White"),
                ],
            ),
            (
                "Black / local keyboard",
                &[
                    ("Arrows , .", "Move the cursor in six directions"),
                    ("Space", "Select, move or queue"),
                    ("Space", "At a number: trim from this move"),
                    ("Backspace", "Undo last step or deselect"),
                    ("Shift + 1-4", "Set the promotion preset"),
                    ("Shift + R", "Ask to resign as Black"),
                ],
            ),
        ]
    };
    for (i, &(title, entries)) in groups.iter().enumerate() {
        let cx = x + i as i32 * (half + 12);
        d.title(title, cx + 4, y + 13, 26, PAPER);
        rule(d, cx + 4, y + 49, half - 12);
        for (j, &(key, action)) in entries.iter().enumerate() {
            key_line(d, cx + 4, y + 63 + j as i32 * 29, 94, key, action);
        }
    }
    let yy = y + 230;
    rule(d, x, yy, w);
    d.title("Match shortcuts", x + 4, yy + 13, 26, PAPER);
    let shortcuts: &[(&str, &str)] = if online {
        &[
            ("P", "Request a pause"),
            ("F", "Flip the board"),
            ("H", "Open the field guide"),
            ("Esc", "Close / clear selection"),
            ("Enter", "Confirm a dialog"),
        ]
    } else {
        &[
            ("P", "Pause / resume"),
            ("F", "Flip the board"),
            ("N", "New game"),
            ("H", "Open the field guide"),
            ("C", "Cycle CPU level"),
            ("M", "Switch mode"),
            ("Esc", "Close / clear selection"),
            ("Enter", "Confirm a dialog"),
            (
                "Q",
                if cfg!(target_os = "emscripten") {
                    "Pause (browser)"
                } else {
                    "Quit the game"
                },
            ),
        ]
    };
    for (i, &(key, legend)) in shortcuts.iter().enumerate() {
        let cx = x + 4 + (i % 3) as i32 * (w / 3);
        key_line(d, cx, yy + 53 + (i / 3) as i32 * 26, 63, key, legend);
    }
    let note = if online {
        "Menus and focus loss don't pause online play. Both players must agree to pause."
    } else {
        "Opening a menu or leaving the window pauses play."
    };
    d.draw_text(note, x + 4, yy + 144, 15, MIST);
}

fn key_line(d: &mut Canvas<'_, '_>, x: i32, y: i32, width: i32, key: &str, action: &str) {
    d.draw_text(key, x, y, 16, PAPER);
    d.draw_text(action, x + width, y, 16, MIST);
}

const CONFIRMATION_SIZE: (i32, i32) = (538, 299);

fn confirmation_buttons(x: i32, y: i32, danger: bool) -> [ModalButton; 2] {
    [
        ModalButton {
            area: rect(x + 29, y + 240, 171, 37),
            label: "Cancel [Esc]",
            icon: Icon::Back,
            action: ModalAction::Back,
        },
        ModalButton {
            area: rect(x + CONFIRMATION_SIZE.0 - 210, y + 240, 181, 37),
            label: "Confirm [Enter]",
            icon: if danger { Icon::Flag } else { Icon::Check },
            action: ModalAction::Confirm,
        },
    ]
}

fn confirmation(
    app: &App,
    d: &mut Canvas<'_, '_>,
    l: Layout,
    pointer: Pointer,
) -> Option<ModalAction> {
    let (w, h) = CONFIRMATION_SIZE;
    let (x, y) = ((l.width - w) / 2, (l.height - h) / 2);
    dialog_frame(d, x, y, w, h);
    let (title, body, icon) = match app.modal {
        Modal::Mode if app.ai => (
            "Switch to local play?",
            "Start a match for two. White uses the mouse; Black uses the keyboard.",
            Icon::Mode,
        ),
        Modal::Mode => (
            "Switch to solo play?",
            "Start a new match as White against the CPU at its current level.",
            Icon::Cpu,
        ),
        Modal::Resign(Side::White) => (
            "Resign White?",
            "Black wins by resignation and the match ends immediately.",
            Icon::Flag,
        ),
        Modal::Resign(Side::Black) => (
            "Resign Black?",
            "White wins by resignation and the match ends immediately.",
            Icon::Flag,
        ),
        _ => (
            "Start a new game?",
            "Clear the board and move history. Your mode, CPU level and orientation stay the same.",
            Icon::New,
        ),
    };
    let danger = matches!(app.modal, Modal::Resign(_));
    let tone = if danger { WARM } else { PAPER };
    ui::icon(d, icon, pt(x + 45, y + 55), 25., tone);
    d.title(title, x + 29, y + 90, 38, PAPER);
    wrapped(d, body, x + 31, y + 145, w - 62, 18, MIST);
    rule(d, x + 29, y + 222, w - 58);
    let [cancel, confirm] = confirmation_buttons(x, y, danger);
    cancel
        .draw(d, pointer, MIST, true)
        .or(confirm.draw(d, pointer, tone, true))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn click_button(app: &mut App, buttons: impl IntoIterator<Item = ModalButton>, x: i32, y: i32) {
        let button = buttons
            .into_iter()
            .find(|b| b.area.check_collision_point_rec(pt(x, y)))
            .expect("click should hit a button");
        button.action.apply(app);
    }

    fn origin(l: Layout, size: (i32, i32)) -> (i32, i32) {
        ((l.width - size.0) / 2, (l.height - size.1) / 2)
    }

    fn pending_king_capture(l: Layout) -> App {
        let mut app = App::new();
        app.ai = false;
        let pieces = [
            (Hex::new(0, 5), Side::White, Kind::King),
            (Hex::new(0, -5), Side::Black, Kind::King),
            (Hex::new(0, -4), Side::White, Kind::Queen),
        ]
        .into_iter()
        .map(|(hex, side, kind)| (hex, Piece { side, kind }))
        .collect();
        app.game = Game::new(game::Position { pieces });
        app.game.advance(game::START_DELAY);
        for r in [-4, -5] {
            dispatch_desktop_click(&mut app, l, l.point(Hex::new(0, r), false), false, false);
        }
        app.game.advance(1199);
        app
    }

    #[test]
    fn online_menu_replaces_offline_controls_and_offers_only_own_resignation() {
        let buttons = menu_buttons(0, 0, true).collect::<Vec<_>>();
        assert_eq!(
            buttons.iter().map(|b| b.label).collect::<Vec<_>>(),
            ["Match", "Flip", "Rules", "Shortcuts"]
        );
        assert!(matches!(buttons[0].action, ModalAction::Match));
        for side in [Side::White, Side::Black] {
            let mut resign = menu_resign_buttons(0, 0, Some(side), false);
            let button = resign.next().unwrap();
            assert_eq!(button.label, "Resign");
            assert!(matches!(button.action, ModalAction::Child(Modal::Resign(own)) if own == side));
            assert!(resign.next().is_none());
        }
        assert_eq!(menu_resign_buttons(0, 0, None, false).count(), 2);
    }

    #[test]
    fn online_result_control_votes_instead_of_opening_a_new_game() {
        let l = Layout::new(1000, 640);
        let online = replay_button(l, true);
        assert_eq!(online.label, "Rematch");
        assert!(matches!(online.action, ModalAction::Rematch));
        let offline = replay_button(l, false);
        assert_eq!(offline.label, "Replay");
        assert!(matches!(offline.action, ModalAction::Root(Modal::NewGame)));
    }

    #[test]
    fn pause_and_menu_consume_clicks_before_a_due_king_capture() {
        let l = Layout::new(1280, 900);
        for (x, expected_modal, expected_manual_pause) in
            [(1135, Modal::None, true), (1226, Modal::MatchMenu, false)]
        {
            let mut app = pending_king_capture(l);
            let now = app.game.now();
            let selected = app.selected;
            assert_eq!(app.game.outcome, Outcome::Playing);
            assert!(!dispatch_desktop_click(
                &mut app,
                l,
                pt(x, 42),
                false,
                false
            ));
            app.update(0.002);
            assert_eq!(app.game.now(), now);
            assert_eq!(app.game.outcome, Outcome::Playing);
            assert_eq!(app.selected, selected);
            assert_eq!(app.modal, expected_modal);
            assert_eq!(app.paused, expected_manual_pause);

            if expected_manual_pause {
                assert!(!dispatch_desktop_click(
                    &mut app,
                    l,
                    pt(x, 42),
                    false,
                    false
                ));
            } else {
                // Resume belongs to the drawn sheet, not the pre-tick match tools.
                assert!(dispatch_desktop_click(
                    &mut app,
                    l,
                    pt(820, 244),
                    false,
                    false
                ));
                app.update(0.002);
                assert_eq!(app.game.now(), now);
                assert_eq!(app.game.outcome, Outcome::Playing);
                let (mx, my) = origin(l, MATCH_MENU_SIZE);
                click_button(&mut app, [match_menu_close(mx, my, true)], 820, 244);
                assert_eq!(app.modal, Modal::None);
                assert_eq!(app.selected, selected);
                assert_eq!(app.game.now(), now);
            }
            app.update(0.002);
            assert_eq!(app.game.outcome, Outcome::KingCaptured(Side::White));
        }
    }

    #[test]
    fn coincident_p_and_pause_click_toggle_only_once() {
        let l = Layout::new(1280, 900);
        let mut app = pending_king_capture(l);
        app.toggle_pause(); // P runs before pointer dispatch.
        assert!(!dispatch_desktop_click(
            &mut app,
            l,
            pt(1135, 42),
            false,
            true
        ));
        app.update(0.002);
        assert!(app.paused);
        assert_eq!(app.game.outcome, Outcome::Playing);
    }

    #[test]
    fn guide_back_and_escape_remember_menu_origin_across_tabs() {
        let l = Layout::new(1280, 900);
        let (mx, my) = origin(l, MATCH_MENU_SIZE);
        let (gx, gy) = origin(l, GUIDE_SIZE);
        for (opening_x, opening_page) in [(700, Modal::Help), (820, Modal::Controls)] {
            let mut app = App::new();
            app.toggle_pause();
            assert!(!dispatch_desktop_click(
                &mut app,
                l,
                pt(1226, 42),
                false,
                false
            ));
            click_button(&mut app, match_menu_buttons(mx, my), opening_x, 333);
            assert_eq!(app.modal, opening_page);
            for (x, page) in [
                (480, Modal::Movement),
                (650, Modal::Controls),
                (340, Modal::Help),
            ] {
                click_button(&mut app, guide_tabs(gx + 24, gy).map(|(_, b)| b), x, 275);
                assert_eq!(app.modal, page);
            }
            if opening_page == Modal::Help {
                click_button(&mut app, [guide_back(gx, gy)], 950, 215);
            } else {
                app.escape();
            }
            assert_eq!(app.modal, Modal::MatchMenu);
            app.update(0.05);
            assert_eq!(app.game.now(), 0);
            app.escape();
            assert_eq!(app.modal, Modal::None);
            assert!(app.paused);

            app.set_root_modal(Modal::Help); // H opens the guide directly.
            click_button(&mut app, guide_tabs(gx + 24, gy).map(|(_, b)| b), 480, 275);
            assert_eq!(app.modal, Modal::Movement);
            click_button(&mut app, [guide_back(gx, gy)], 950, 215);
            assert_eq!(app.modal, Modal::None);
            app.set_root_modal(Modal::Help);
            app.escape();
            assert_eq!(app.modal, Modal::None);
        }
    }

    #[test]
    fn confirmation_cancel_returns_to_its_opener_and_confirm_clears_the_parent() {
        let l = Layout::new(1280, 900);
        let (mx, my) = origin(l, MATCH_MENU_SIZE);
        let (cx, cy) = origin(l, CONFIRMATION_SIZE);
        for child in [
            Modal::NewGame,
            Modal::Mode,
            Modal::Resign(Side::White),
            Modal::Resign(Side::Black),
        ] {
            let mut app = App::new();
            app.ai = false;
            app.toggle_pause();
            let danger = matches!(child, Modal::Resign(_));
            let open_child = |app: &mut App| {
                match child {
                    Modal::NewGame => click_button(app, match_menu_buttons(mx, my), 420, 333),
                    Modal::Mode => click_button(app, match_menu_buttons(mx, my), 500, 333),
                    Modal::Resign(side) => click_button(
                        app,
                        [resign_button(mx, my, app.ai, side)],
                        if side == Side::White { 820 } else { 670 },
                        660,
                    ),
                    _ => unreachable!(),
                }
                assert_eq!(app.modal, child);
            };
            assert!(!dispatch_desktop_click(
                &mut app,
                l,
                pt(1226, 42),
                false,
                false
            ));
            open_child(&mut app);
            click_button(&mut app, confirmation_buttons(cx, cy, danger), 480, 558);
            assert_eq!(app.modal, Modal::MatchMenu);
            open_child(&mut app);
            app.escape();
            assert_eq!(app.modal, Modal::MatchMenu);
            assert!(app.paused);
            app.escape();

            if let Modal::Resign(side) = child {
                app.request_resign(side); // R opens confirmation directly.
            } else {
                app.set_root_modal(child); // N and M open confirmation directly.
            }
            assert_eq!(app.modal, child);
            click_button(&mut app, confirmation_buttons(cx, cy, danger), 480, 558);
            assert_eq!(app.modal, Modal::None);
            assert!(app.paused);

            assert!(!dispatch_desktop_click(
                &mut app,
                l,
                pt(1226, 42),
                false,
                false
            ));
            open_child(&mut app);
            click_button(&mut app, confirmation_buttons(cx, cy, danger), 790, 558);
            assert_eq!(app.modal, Modal::None);
            assert!(!app.paused);
            app.back_from_modal();
            assert_eq!(app.modal, Modal::None);
            if let Modal::Resign(side) = child {
                assert_eq!(app.game.outcome, Outcome::Resigned(side.other()));
                click_button(&mut app, [replay_button(l, false)], 66, 875);
                assert_eq!(app.modal, Modal::NewGame);
                click_button(&mut app, confirmation_buttons(cx, cy, false), 480, 558);
                assert_eq!(app.modal, Modal::None);
                assert_eq!(app.game.outcome, Outcome::Resigned(side.other()));
            } else {
                assert_eq!(app.ai, child == Modal::Mode);
                assert_eq!(app.game.now(), 0);
            }
        }
    }

    #[test]
    fn matching_order_notice_leaves_the_live_promotion_eta() {
        let mut app = App::new();
        app.ai = false;
        let pieces = [
            (Hex::new(0, 5), Side::White, Kind::King),
            (Hex::new(0, -5), Side::Black, Kind::King),
            (Hex::new(-2, -2), Side::White, Kind::Pawn),
            (Hex::new(0, 4), Side::White, Kind::Pawn),
        ]
        .into_iter()
        .map(|(hex, side, kind)| (hex, Piece { side, kind }))
        .collect();
        app.game = Game::new(game::Position { pieces });
        app.game.advance(game::START_DELAY);
        app.promotion[0] = Kind::Knight;
        app.click_hex(Some(Hex::new(-2, -2)));
        app.click_hex(Some(Hex::new(-2, -3)));
        let id = app.selected.unwrap();
        assert_eq!(app.notice_kind, NoticeKind::Command);
        assert_eq!(app.notice, "White Pawn to d1.");
        assert_eq!(feedback_notes(&app, None)[1].0, app.notice);
        for (elapsed, eta) in [(0., "1.2s"), (0.5, "0.7s")] {
            app.update(elapsed);
            let unit = app.game.unit(id).unwrap();
            assert_eq!(feedback_notes(&app, Some(unit))[1].0, "");
            assert_eq!(
                app.travel_hint(unit).unwrap(),
                format!("To d1 / {eta} / promotes to Knight")
            );
        }

        app.click_hex(Some(Hex::new(0, 4)));
        app.click_hex(Some(Hex::new(0, 3)));
        let first = app.game.unit(id);
        assert_eq!(feedback_notes(&app, first)[1].0, "White Pawn to f9.");
        app.cycle_cpu();
        assert_eq!(
            feedback_notes(&app, app.game.unit(id))[1].0,
            "CPU set to Normal."
        );
    }

    #[test]
    fn desktop_mover_coaches_its_queue_and_times_only_the_current_leg() {
        let mut app = App::new();
        app.ai = false;
        app.game.advance(game::START_DELAY);
        app.click_hex(Some(Hex::new(0, 4)));
        app.click_hex(Some(Hex::new(0, 3)));
        let selected = app.selected_unit(Side::White);
        assert_eq!(
            queue_guidance(&app, selected),
            ["Click a mark to queue.", ""]
        );
        assert_eq!(
            mover_status(&app, selected.unwrap()).as_deref(),
            Some("To f9 / 1.2s · 0/2 queued")
        );
        assert_eq!(
            next_landing(&app, Side::White).as_deref(),
            Some("Next landing 1.2s")
        );

        app.click_hex(Some(Hex::new(0, 2)));
        app.click_hex(Some(Hex::new(0, 1)));
        let selected = app.selected_unit(Side::White);
        assert_eq!(
            queue_guidance(&app, selected),
            ["Queue full.", "Right-click a number to trim."]
        );
        assert_eq!(
            mover_status(&app, selected.unwrap()).as_deref(),
            Some("Landing f9 / 1.2s · 2/2 queued")
        );
        assert_eq!(
            next_landing(&app, Side::White).as_deref(),
            Some("Next landing 1.2s")
        );
        assert_eq!(next_landing(&app, Side::Black), None);

        app.update(0.5);
        app.paused = true;
        let selected = app.selected_unit(Side::White);
        assert_eq!(queue_guidance(&app, selected), ["", ""]);
        assert_eq!(
            mover_status(&app, selected.unwrap()).as_deref(),
            Some("Landing f9 / 0.7s · 2/2 queued")
        );
        assert_eq!(
            next_landing(&app, Side::White).as_deref(),
            Some("Next landing 0.7s")
        );
    }

    #[test]
    fn next_landing_is_the_soonest_leg_even_when_all_power_is_spent() {
        let queen = Hex::new(-3, 0);
        let bishop = Hex::new(2, 1);
        let pieces = [
            (Hex::new(0, 5), Side::White, Kind::King),
            (Hex::new(0, -5), Side::Black, Kind::King),
            (queen, Side::White, Kind::Queen),
            (bishop, Side::White, Kind::Bishop),
        ]
        .into_iter()
        .map(|(hex, side, kind)| (hex, Piece { side, kind }))
        .collect();
        let mut app = App::new();
        app.ai = false;
        app.game = Game::new(game::Position { pieces });
        assert_eq!(next_landing(&app, Side::White), None);
        app.game.advance(game::START_DELAY);
        for hex in [queen, Hex::new(-3, 3), bishop, Hex::new(2, -1)] {
            app.click_hex(Some(hex));
        }
        assert_eq!(app.game.active(Side::White), 2);
        assert_eq!(app.game.power_free(Side::White), 0);
        assert_eq!(
            next_landing(&app, Side::White).as_deref(),
            Some("Next landing 2.4s")
        );
        app.update(2.4);
        assert_eq!(app.game.power_free(Side::White), 2);
        assert_eq!(
            next_landing(&app, Side::White).as_deref(),
            Some("Next landing 1.2s")
        );
    }

    #[test]
    fn desktop_pause_keeps_rejection_and_combat_notices_with_resume_guidance() {
        let mut app = App::new();
        app.click_hex(Some(Hex::new(0, 4)));
        app.toggle_pause();
        for (kind, message, tint) in [
            (
                NoticeKind::Rejection,
                "White: Not enough power. Nothing queued.",
                WARM,
            ),
            (
                NoticeKind::MajorEvent,
                "Black Rook beat White Pawn near f6.",
                PAPER,
            ),
        ] {
            app.notice_kind = kind;
            app.notice = message.into();
            app.focus_paused = false;
            assert_eq!(
                feedback_notes(&app, app.selected_unit(app.inspected)),
                [("Press P or click Resume.", MIST), (message, tint)]
            );
            app.focus_paused = true;
            assert_eq!(
                feedback_notes(&app, app.selected_unit(app.inspected)),
                [("Refocus, then press P to resume.", MIST), (message, tint)]
            );
        }
    }
}
