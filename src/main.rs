mod board;
mod desktop;
mod game;
mod mobile;
#[cfg(any(target_os = "emscripten", test))]
mod online;
mod platform;
mod ui;
use anyhow::{Context, Result};
use game::{CpuLevel, EventKind, Game, Hex, Kind, Move, Outcome, Piece, Side};
use raylib::prelude::*;
use std::{ffi::CString, path::PathBuf};

const BG: Color = Color::new(0x0d, 0x19, 0x26, 255);
const PANEL: Color = Color::new(0x14, 0x28, 0x3a, 255);
const TEXT: Color = Color::new(0xff, 0xf2, 0xd6, 255);
const MUTED: Color = Color::new(0xac, 0xc1, 0xcf, 255);
const GOLD: Color = Color::new(0xf0, 0xc7, 0x7c, 255);
const ACCENT: Color = Color::new(0x66, 0xe4, 0xbf, 255);
const WARNING: Color = Color::new(0xff, 0x97, 0x88, 255);
const BLUE: Color = Color::new(0x92, 0xbf, 0xff, 255);
const SQRT3: f32 = 1.732_050_8;
const CORNER_WIDTH: f32 = 256.;
const CORNER_HEIGHT: f32 = 128.;
const PIECE_CELL: i32 = 256;
const PIECE_DIAMETER: f32 = 1.4;
const PIECES_PNG: &[u8] = include_bytes!("../assets/pieces.png");
const SCENERY_PNG: &[u8] = include_bytes!("../assets/scenery.png");

fn piece_cell(piece: Piece) -> Rectangle {
    let col = match piece.kind {
        Kind::King => 0,
        Kind::Queen => 1,
        Kind::Rook => 2,
        Kind::Bishop => 3,
        Kind::Knight => 4,
        Kind::Pawn => 5,
    };
    let row = i32::from(piece.side == Side::Black);
    let cell = PIECE_CELL as f32;
    Rectangle::new(col as f32 * cell, row as f32 * cell, cell, cell)
}

// Drawing and text measurement always share the same face and atlas resolution.
struct Canvas<'a, 'b> {
    draw: &'a mut RaylibDrawHandle<'b>,
    font: &'a Font,
    display_font: &'a Font,
    opening_font: &'a Font,
    pieces: &'a Texture2D,
    scenery: &'a Texture2D,
}
impl<'b> std::ops::Deref for Canvas<'_, 'b> {
    type Target = RaylibDrawHandle<'b>;
    fn deref(&self) -> &Self::Target {
        self.draw
    }
}
impl std::ops::DerefMut for Canvas<'_, '_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.draw
    }
}
impl Canvas<'_, '_> {
    fn draw_text(&mut self, text: &str, x: i32, y: i32, size: i32, color: Color) {
        self.draw.draw_text_ex(
            self.font,
            text,
            Vector2::new(x as f32, y as f32),
            size as f32,
            0.,
            color,
        );
    }

    fn measure_text(&self, text: &str, size: i32) -> i32 {
        self.font.measure_text(text, size as f32, 0.).x.ceil() as i32
    }

    fn title(&mut self, text: &str, x: i32, y: i32, size: i32, color: Color) {
        self.draw.draw_text_ex(
            self.display_font,
            text,
            Vector2::new(x as f32, y as f32),
            size as f32,
            0.,
            color,
        );
    }

    fn title_width(&self, text: &str, size: i32) -> i32 {
        self.display_font
            .measure_text(text, size as f32, 0.)
            .x
            .ceil() as i32
    }

    fn countdown_digit(&mut self, digit: char, center: Vector2, size: f32, color: Color) {
        let glyph = self.opening_font.get_glyph_info(digit);
        let ink = self.opening_font.get_glyph_atlas_rec(digit);
        let scale = size / self.opening_font.base_size() as f32;
        let offset = Vector2::new(
            glyph.offsetX as f32 + ink.width * 0.5,
            glyph.offsetY as f32 + ink.height * 0.5,
        ) * scale;
        let mut text = [0; 4];
        // Center the visible ink, not the glyph advance or the font’s line box.
        self.draw.draw_text_ex(
            self.opening_font,
            digit.encode_utf8(&mut text),
            center - offset,
            size,
            0.,
            color,
        );
    }

    fn piece(&mut self, piece: Piece, center: Vector2, radius: f32) {
        let width = PIECE_DIAMETER * radius;
        self.draw.draw_texture_pro(
            self.pieces,
            piece_cell(piece),
            Rectangle::new(center.x - width / 2., center.y - width / 2., width, width),
            Vector2::zero(),
            0.,
            Color::WHITE,
        );
    }

    fn scenery(&mut self, area: Rectangle) {
        let source = scenery_crop(
            self.scenery.width as f32,
            self.scenery.height as f32,
            area.width / area.height,
        );
        self.draw.draw_texture_pro(
            self.scenery,
            source,
            area,
            Vector2::zero(),
            0.,
            Color::WHITE,
        );
    }
}

fn scenery_crop(width: f32, height: f32, aspect: f32) -> Rectangle {
    // Let the illustration flex by up to 15% to hold on to the trees at either edge.
    // Wide views trim the sky first, keeping the near ridge and the distant horizon.
    let w = width.min(height * aspect * 1.15);
    let h = height.min(width / aspect * 1.15);
    // A tall viewport frames the near left peak rather than cropping both peaks out.
    let x_bias = (0.12 + (aspect - 0.48) * 1.6).clamp(0.06, 0.5);
    Rectangle::new((width - w) * x_bias, (height - h) * 0.62, w, h)
}

#[derive(Clone, Copy)]
struct Layout {
    center: Vector2,
    radius: f32,
    panel_x: i32,
    width: i32,
    height: i32,
    touch: bool,
    board: Rectangle,
}
impl Layout {
    fn usable(self) -> bool {
        if self.touch {
            self.width >= 320 && self.radius >= 14. && self.height >= 280
        } else {
            self.width >= 1000 && self.height >= 640
        }
    }
    fn new(w: i32, h: i32) -> Self {
        Self {
            center: Vector2::new(w as f32 / 2., h as f32 / 2.),
            radius: ((w - 320) as f32 / 17.)
                .min((h - 64) as f32 / (11. * SQRT3))
                .max(8.),
            panel_x: 0,
            width: w,
            height: h,
            touch: false,
            board: Rectangle::new(0., 0., w as f32, h as f32),
        }
    }
    fn desktop_corner(self, p: Vector2) -> bool {
        (p.x <= CORNER_WIDTH || p.x >= self.width as f32 - CORNER_WIDTH)
            && (p.y <= CORNER_HEIGHT || p.y >= self.height as f32 - CORNER_HEIGHT)
    }
    fn accepts_board_point(self, p: Vector2) -> bool {
        self.board.check_collision_point_rec(p) && (self.touch || !self.desktop_corner(p))
    }
    fn pointer_target(
        self,
        game: &Game,
        p: Vector2,
        flip: bool,
    ) -> Option<(Option<u64>, Option<Hex>)> {
        if !self.accepts_board_point(p) {
            return None;
        }
        let hit = self.pick(game, p, flip);
        let tile = self.hex(p, flip);
        (self.touch || tile.is_some() || hit.is_some()).then_some((hit, tile))
    }
    fn point(self, h: Hex, flip: bool) -> Vector2 {
        let sign = if flip { -1. } else { 1. };
        self.center
            + Vector2::new(1.5 * h.q as f32, SQRT3 * (h.r as f32 + h.q as f32 / 2.))
                * self.radius
                * sign
    }
    fn fractional(self, q: f32, r: f32, flip: bool) -> Vector2 {
        self.center
            + Vector2::new(1.5 * q, SQRT3 * (r + q / 2.))
                * self.radius
                * if flip { -1. } else { 1. }
    }
    fn pick(self, game: &Game, p: Vector2, flip: bool) -> Option<u64> {
        game.units()
            .iter()
            .filter_map(|u| {
                let (q, r) = u.axial();
                let distance = (self.fractional(q, r, flip) - p).length();
                (distance < self.radius * 0.6).then_some((distance, u.id))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, h)| h)
    }
    fn hex(self, p: Vector2, flip: bool) -> Option<Hex> {
        let sign = if flip { -1. } else { 1. };
        let p = (p - self.center) / self.radius * sign;
        let q = p.x * 2. / 3.;
        let r = -p.x / 3. + p.y / SQRT3;
        let s = -q - r;
        let (mut iq, mut ir, is) = (q.round(), r.round(), s.round());
        let (dq, dr, ds) = ((q - iq).abs(), (r - ir).abs(), (s - is).abs());
        if dq > dr && dq > ds {
            iq = -ir - is;
        } else if dr > ds {
            ir = -iq - is;
        }
        let h = Hex::new(iq as i32, ir as i32);
        h.on_board().then_some(h)
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum Modal {
    None,
    MatchMenu,
    Help,
    Movement,
    Controls,
    NewGame,
    Mode,
    Resign(Side),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TouchConfirmationOpener {
    Controls,
    Replay,
    ResultShortcut,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NoticeKind {
    Guidance,
    Command,
    Countdown,
    Rejection,
    Arrival,
    MajorEvent,
    Outcome,
}
struct CommandFeedback {
    text: String,
    kind: NoticeKind,
    at: u64,
    remaining: f32,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum BoardInput {
    Mouse,
    Tap,
    BadgeTap,
    Cursor,
}

struct App {
    game: Game,
    #[cfg(any(target_os = "emscripten", test))]
    online: Option<online::Match>,
    #[cfg(any(target_os = "emscripten", test))]
    online_dom_blocked: bool,
    selected: Option<u64>,
    legal: Vec<Move>,
    black_selected: Option<u64>,
    black_legal: Vec<Move>,
    black_cursor: Hex,
    inspected: Side,
    touch_side: Side,
    help_page: usize,
    promotion: [Kind; 2],
    ai: bool,
    cpu_level: CpuLevel,
    flip: bool,
    modal: Modal,
    return_to_match_menu: bool,
    touch_confirmation_opener: Option<TouchConfirmationOpener>,
    paused: bool,
    focus_paused: bool,
    ai_wait: f32,
    fraction_ms: f64,
    notice: String,
    notice_kind: NoticeKind,
    command: Option<CommandFeedback>,
    ignore_events_through: Option<u64>,
    last_touch_order: Option<(u64, Hex, u64)>,
}
impl App {
    fn new() -> Self {
        Self {
            game: Game::default(),
            #[cfg(any(target_os = "emscripten", test))]
            online: None,
            #[cfg(any(target_os = "emscripten", test))]
            online_dom_blocked: false,
            selected: None,
            legal: vec![],
            black_selected: None,
            black_legal: vec![],
            black_cursor: Hex::new(0, -4),
            inspected: Side::White,
            touch_side: Side::White,
            help_page: 0,
            promotion: [Kind::Queen; 2],
            ai: true,
            cpu_level: CpuLevel::Easy,
            flip: false,
            modal: Modal::None,
            return_to_match_menu: false,
            touch_confirmation_opener: None,
            paused: false,
            focus_paused: false,
            ai_wait: 0.,
            fraction_ms: 0.,
            notice: "You play White. Select a piece, then a marked hex.".into(),
            notice_kind: NoticeKind::Guidance,
            command: None,
            ignore_events_through: None,
            last_touch_order: None,
        }
    }
    fn online_side(&self) -> Option<Side> {
        #[cfg(any(target_os = "emscripten", test))]
        if let Some(online) = &self.online {
            return Some(online.side);
        }
        None
    }
    fn pointer_side(&self) -> Side {
        self.online_side().unwrap_or(Side::White)
    }
    fn online_can_input(&self) -> bool {
        #[cfg(any(target_os = "emscripten", test))]
        {
            !self.online_dom_blocked
                && self.online.as_ref().is_none_or(|online| {
                    matches!(
                        online.phase,
                        online::Phase::Playing | online::Phase::Finished
                    )
                })
        }
        #[cfg(not(any(target_os = "emscripten", test)))]
        true
    }
    fn online_action(&mut self, action: &str) {
        if self.online_side().is_none() || !self.online_can_input() {
            return;
        }
        let playing = self.game.outcome == Outcome::Playing;
        if (action == "rematch" && playing) || (matches!(action, "pause" | "resign") && !playing) {
            return;
        }
        #[cfg(any(target_os = "emscripten", test))]
        if action == "resign"
            && let Some(online) = &mut self.online
        {
            // Do not send a buffered gameplay command after the resignation.
            online.interrupt();
            self.project_online(0);
        }
        #[cfg(target_os = "emscripten")]
        platform::online_control(action);
        #[cfg(not(target_os = "emscripten"))]
        let _ = action;
    }
    #[cfg(any(target_os = "emscripten", test))]
    fn online_message(&mut self, message: online::Message) -> bool {
        let could_input = self.online_can_input();
        let mut context_changed = false;
        match message {
            online::Message::State(mut state) => {
                if state.v != 1 || state.phase == online::Phase::Lobby {
                    return false;
                }
                let Ok(game) = Game::from_view(std::mem::take(&mut state.view)) else {
                    self.block_online_input();
                    self.set_command(NoticeKind::Rejection, "Invalid match snapshot.");
                    return true;
                };
                if (state.phase == online::Phase::Finished) != (game.outcome != Outcome::Playing) {
                    self.block_online_input();
                    return true;
                }
                if self
                    .online
                    .as_ref()
                    .is_some_and(|online| online.stale(&state, &game))
                {
                    return false;
                }
                self.online_dom_blocked = state.blocked;
                self.paused = state.phase == online::Phase::Paused;
                self.focus_paused = false;
                let mut canceled = false;
                if let Some(online) = self
                    .online
                    .as_mut()
                    .filter(|online| online.same_round(&state))
                {
                    canceled = online.reconcile(state, game);
                } else {
                    let same_seat = self
                        .online
                        .as_ref()
                        .is_some_and(|online| online.same_seat(&state));
                    self.ai = false;
                    self.touch_side = state.side;
                    self.inspected = state.side;
                    if !same_seat {
                        self.flip = state.side == Side::Black;
                        self.promotion = [Kind::Queen; 2];
                    }
                    self.set_root_modal(Modal::None);
                    self.selected = None;
                    self.black_selected = None;
                    self.command = None;
                    self.ignore_events_through = None;
                    self.last_touch_order = None;
                    self.fraction_ms = 0.;
                    self.online = Some(online::Match::new(state, game));
                    context_changed = true;
                }
                if self
                    .online
                    .as_ref()
                    .is_some_and(|online| online.phase == online::Phase::Finished)
                {
                    // A canvas dialog opened during live play mustn't obscure the result.
                    // For repeats of an already finished state, preserve a user-opened menu.
                    if self.game.outcome == Outcome::Playing {
                        self.set_root_modal(Modal::None);
                        self.clear_selection();
                    }
                }
                let failure = self
                    .online
                    .as_mut()
                    .and_then(online::Match::take_queue_failure);
                self.project_online(0);
                if let Some((side, tile)) = failure {
                    self.queue_failed(side, tile);
                } else if canceled {
                    self.set_command(
                        NoticeKind::Rejection,
                        "The board changed. Some unsent orders were canceled.",
                    );
                }
            }
            online::Message::Block { blocked } => {
                if blocked {
                    self.block_online_input();
                    context_changed = true;
                } else {
                    self.online_dom_blocked = false;
                }
            }
            online::Message::Offline => {
                *self = Self::new();
                context_changed = true;
            }
            online::Message::Error { message } => {
                if self.online_side().is_some() {
                    self.set_command(NoticeKind::Rejection, message);
                }
            }
        }
        context_changed || could_input != self.online_can_input()
    }
    #[cfg(any(target_os = "emscripten", test))]
    fn block_online_input(&mut self) {
        self.online_dom_blocked = true;
        // A block can be a socket loss even if the previous server phase was
        // Playing. Never retain client sequences or unsent edits across it.
        if let Some(online) = &mut self.online {
            online.interrupt();
            self.project_online(0);
        }
        self.last_touch_order = None;
    }
    #[cfg(any(target_os = "emscripten", test))]
    fn project_online(&mut self, elapsed: u64) {
        if let Some(online) = &mut self.online {
            self.game = online.project(elapsed);
            let side = online.side;
            self.game
                .set_promotion(side, self.promotion[usize::from(side == Side::Black)]);
            self.refresh_selection();
            self.sync_notice();
        }
    }
    #[cfg(target_os = "emscripten")]
    fn flush_online(&mut self) {
        if self.online_can_input()
            && let Some(online) = &mut self.online
            && !online.flush(platform::send_online)
        {
            self.project_online(0);
            self.set_command(
                NoticeKind::Rejection,
                "Could not send orders. Check your connection.",
            );
        }
    }
    fn pause_label(&self) -> Option<&'static str> {
        #[cfg(any(target_os = "emscripten", test))]
        if let Some(online) = &self.online {
            return match online.phase {
                online::Phase::Paused => Some("Paused"),
                online::Phase::Reconnecting => Some("Reconnecting"),
                _ => None,
            };
        }
        if self.paused {
            Some("Paused")
        } else if self.modal != Modal::None {
            Some("Paused: menu")
        } else if self.focus_paused {
            Some("Paused: focus lost")
        } else {
            None
        }
    }
    fn frozen(&self) -> bool {
        self.pause_label().is_some()
    }
    fn orders_open(&self) -> bool {
        self.online_can_input()
            && self.modal == Modal::None
            && !self.frozen()
            && self.game.outcome == Outcome::Playing
            && self.game.now() >= game::START_DELAY
    }
    fn controls_side(&self, side: Side) -> bool {
        self.online_side()
            .map_or(!self.ai || side == Side::White, |assigned| assigned == side)
    }
    fn can_start(&self, side: Side) -> bool {
        let cost = self.selected_unit(side).map_or(1, |u| u.piece.kind.power());
        self.online_side().is_none_or(|assigned| side == assigned)
            && self.orders_open()
            && self.game.power_free(side) >= cost
    }
    fn can_target(&self, side: Side) -> bool {
        self.online_side().is_none_or(|assigned| side == assigned)
            && self.selected_unit(side).is_some_and(|u| {
                if u.marching() {
                    self.orders_open() && u.queued().len() < game::QUEUE_LIMIT
                } else {
                    self.can_start(side)
                }
            })
    }
    /// Time left on each current leg. A follow-up can keep using power after landing.
    fn landing_times(&self, side: Side) -> impl Iterator<Item = u64> + '_ {
        self.game
            .units()
            .iter()
            .filter(move |u| u.piece.side == side && u.marching())
            .map(game::Unit::remaining_ms)
    }
    fn travel_hint(&self, u: &game::Unit) -> Option<String> {
        let to = u.waypoints().last()?;
        Some(format!(
            "To {} / {}{}",
            to.label(),
            seconds_label(u.remaining_ms()),
            u.promoting_to().map_or_else(String::new, |kind| format!(
                " / promotes to {}",
                kind.name()
            ))
        ))
    }
    fn piece_state(&self, u: &game::Unit) -> &'static str {
        if u.marching() {
            return "committed";
        }
        let side = u.piece.side;
        let blocked = if self.selected_unit(side).is_some_and(|s| s.id == u.id) {
            self.targets(side).is_empty()
        } else {
            self.game.legal_from(u.id).is_empty()
        };
        if blocked {
            "blocked"
        } else if !self.orders_open() || self.game.power_free(side) < u.piece.kind.power() {
            "waiting"
        } else {
            "ready"
        }
    }
    fn clear_selection(&mut self) {
        self.selected = None;
        self.black_selected = None;
        self.refresh_selection();
        self.selection_changed();
    }
    fn set_root_modal(&mut self, modal: Modal) {
        if let Some(side) = self.online_side()
            && (matches!(modal, Modal::NewGame | Modal::Mode)
                || matches!(modal, Modal::Resign(other) if side != other))
        {
            return;
        }
        self.modal = modal;
        self.return_to_match_menu = false;
        self.touch_confirmation_opener = None;
    }
    fn open_match_menu_child(&mut self, modal: Modal) {
        debug_assert_eq!(self.modal, Modal::MatchMenu);
        self.set_root_modal(modal);
        self.return_to_match_menu = true;
    }
    fn open_touch_confirmation(&mut self, modal: Modal, opener: TouchConfirmationOpener) {
        self.set_root_modal(modal);
        self.touch_confirmation_opener = Some(opener);
    }
    fn back_from_modal(&mut self) {
        let parent = if self.return_to_match_menu {
            Modal::MatchMenu
        } else {
            Modal::None
        };
        self.set_root_modal(parent);
    }
    fn escape(&mut self) {
        if self.modal == Modal::None {
            self.clear_selection();
        } else {
            self.back_from_modal();
        }
    }
    fn toggle_pause(&mut self) {
        if self.modal == Modal::None && self.game.outcome == Outcome::Playing {
            if self.online_side().is_some() {
                self.online_action("pause");
            } else {
                self.paused = !self.paused;
            }
        }
    }
    fn request_resign(&mut self, side: Side) {
        if self.online_can_input()
            && self.modal == Modal::None
            && self.game.outcome == Outcome::Playing
        {
            self.set_root_modal(Modal::Resign(side));
        }
    }
    fn reset(&mut self) {
        if self.online_side().is_some() {
            return;
        }
        let (ai, flip, cpu_level) = (self.ai, self.flip, self.cpu_level);
        *self = Self::new();
        self.ai = ai;
        self.flip = flip;
        self.cpu_level = cpu_level;
        self.sync_notice();
    }
    fn cycle_cpu(&mut self) {
        if self.online_side().is_some() {
            return;
        }
        self.cpu_level = self.cpu_level.next();
        self.ai_wait = 0.;
        self.feedback(format!("CPU set to {}.", self.cpu_level.name()));
    }
    fn feedback(&mut self, text: impl Into<String>) {
        self.set_command(NoticeKind::Command, text);
    }
    fn set_command(&mut self, kind: NoticeKind, text: impl Into<String>) {
        self.command = Some(CommandFeedback {
            text: text.into(),
            kind,
            at: self.game.now(),
            remaining: 1.5,
        });
        self.sync_notice();
    }
    fn reject(&mut self, side: Side, reason: game::Rejection) {
        let (kind, text) = match reason {
            game::Rejection::Countdown => {
                (NoticeKind::Countdown, "Wait for the start. Nothing queued.")
            }
            game::Rejection::Committed => (
                NoticeKind::Rejection,
                "Queue full. Remove a queued move first.",
            ),
            game::Rejection::Full => (NoticeKind::Rejection, "Not enough power. Nothing queued."),
            game::Rejection::Illegal => (
                NoticeKind::Rejection,
                "Unmarked hex. Choose a marked destination.",
            ),
            game::Rejection::Finished => (NoticeKind::Outcome, "Game over."),
        };
        self.set_command(kind, format!("{}: {text}", side.name()));
    }
    fn interception_notice(&self, event: &game::BoardEvent) -> String {
        // Group equal trades on this tick only. One-sided clashes have their own notice.
        // The log still gives each casualty its own location.
        let mut losses: Vec<_> = self
            .game
            .recent_events()
            .filter(|loss| loss.kind == EventKind::Interception && loss.at == event.at)
            .map(|loss| loss.piece)
            .collect();
        losses.sort_unstable_by_key(|p| (p.side, p.kind));
        let names: Vec<_> = losses
            .iter()
            .map(|p| format!("{} {}", p.side.name(), p.kind.name()))
            .collect();
        match names.as_slice() {
            [a, b] => format!("{a} and {b} intercepted. Both lost."),
            [first @ .., last] if first.len() > 1 => {
                format!("{}, and {last} intercepted. All lost.", first.join(", "))
            }
            _ => event.message(),
        }
    }
    fn sync_notice(&mut self) {
        let recent = self
            .game
            .recent_events()
            .filter(|event| self.ignore_events_through.is_none_or(|at| event.at > at))
            .max_by_key(|event| {
                // On a tie, surface the multi-piece interception before a single loss.
                (
                    event.kind != EventKind::Arrival,
                    event.at,
                    event.kind == EventKind::Interception,
                )
            });
        let major = recent.filter(|event| event.kind != EventKind::Arrival);
        if self.command.as_ref().is_some_and(|command| {
            command.kind == NoticeKind::Command
                && (major.is_some() || recent.is_some_and(|event| event.at > command.at))
        }) {
            self.command = None;
        }
        let held = self.command.as_ref();
        let rejection = held.filter(|command| command.kind != NoticeKind::Command);
        // Terminal state wins. A rejection must stay visible; combat and promotion
        // outrank ordinary arrivals and successful commands.
        let (kind, text) = match self.game.outcome {
            Outcome::KingCaptured(side) => (
                NoticeKind::Outcome,
                format!("{} wins! Enemy king captured.", side.name()),
            ),
            Outcome::Resigned(side) => (
                NoticeKind::Outcome,
                format!("{} wins! {} resigned.", side.name(), side.other().name()),
            ),
            Outcome::Draw(reason) => (NoticeKind::Outcome, format!("Draw: {reason}.")),
            Outcome::Playing => {
                if let Some(command) = rejection {
                    (command.kind, command.text.clone())
                } else if let Some(event) = major {
                    let message = match event.kind {
                        EventKind::Interception => self.interception_notice(event),
                        _ => event.message(),
                    };
                    (NoticeKind::MajorEvent, message)
                } else if let Some(command) = held {
                    (command.kind, command.text.clone())
                } else if let Some(event) = recent {
                    (NoticeKind::Arrival, event.message())
                } else {
                    let guidance = match self.selected_unit(self.inspected) {
                        Some(u) if u.marching() => {
                            if u.queued().len() >= game::QUEUE_LIMIT {
                                "Queue full. Remove a queued move to edit the plan."
                            } else if self.targets(self.inspected).is_empty() {
                                "No legal follow-up destinations."
                            } else {
                                "Choose a marked hex to queue a follow-up."
                            }
                        }
                        Some(_) if self.targets(self.inspected).is_empty() => {
                            "No legal destinations. Select another piece."
                        }
                        Some(_) if self.game.now() < game::START_DELAY => {
                            "Moves locked until start."
                        }
                        Some(u) if self.game.power_free(u.piece.side) < u.piece.kind.power() => {
                            "Not enough power to move this piece."
                        }
                        Some(_) => "Choose a marked hex to move.",
                        None if self.ai => "You play White. Select a piece, then a marked hex.",
                        None => "Select your piece, then choose a marked hex.",
                    };
                    (NoticeKind::Guidance, guidance.into())
                }
            }
        };
        self.notice_kind = kind;
        self.notice = text;
    }
    fn play(&mut self, id: u64, mv: Move) -> bool {
        let Some(unit) = self.game.unit(id) else {
            return false;
        };
        let piece = unit.piece;
        let marching = unit.marching();
        #[cfg(any(target_os = "emscripten", test))]
        if self.online_side().is_some() {
            if !self.controls_side(piece.side)
                || !self.online_can_input()
                || self.modal != Modal::None
            {
                return false;
            }
            let preset = self.promotion[usize::from(piece.side == Side::Black)];
            let Some(order) = online::Order::play(&self.game, id, mv, preset) else {
                return false;
            };
            if self.buffer_online_order(piece.side, order) {
                self.feedback(format!(
                    "{}: Order pending at {}.",
                    piece.side.name(),
                    mv.to.label()
                ));
                return true;
            }
            return false;
        }
        let result = if marching {
            self.game.enqueue(id, mv)
        } else {
            self.game.submit(id, mv)
        };
        match result {
            Ok(()) => {
                self.refresh_selection();
                if marching {
                    self.feedback(format!("{}: Queued {}.", piece.side.name(), mv.to.label()));
                } else {
                    self.feedback(format!(
                        "{} {} to {}.",
                        piece.side.name(),
                        piece.kind.name(),
                        mv.to.label()
                    ));
                }
                true
            }
            Err(reason) => {
                self.reject(piece.side, reason);
                false
            }
        }
    }
    #[cfg(any(target_os = "emscripten", test))]
    fn buffer_online_order(&mut self, side: Side, order: online::Order) -> bool {
        let Some(online) = &mut self.online else {
            return false;
        };
        match online.buffer(order) {
            Ok(()) => {
                self.project_online(0);
                true
            }
            Err(reason) => {
                self.reject(side, reason);
                false
            }
        }
    }
    fn truncate_queue(&mut self, side: Side, from: usize) -> bool {
        if !self.orders_open() || !self.controls_side(side) {
            return false;
        }
        let Some(unit) = self.selected_unit(side) else {
            return false;
        };
        let Some(mv) = unit.queued().get(from).copied() else {
            return false;
        };
        #[cfg(any(target_os = "emscripten", test))]
        if self.online_side().is_some() {
            let order = online::Order::Trim {
                id: unit.id,
                from,
                expected: unit.queued().to_vec(),
            };
            if self.buffer_online_order(side, order) {
                self.feedback(format!(
                    "{}: Queue edit pending at {}.",
                    side.name(),
                    mv.to.label()
                ));
                return true;
            }
            return false;
        }
        if !self.game.truncate_queue(unit.id, from) {
            return false;
        }
        self.inspected = side;
        self.refresh_selection();
        self.feedback(format!(
            "{}: Queue trimmed at {}.",
            side.name(),
            mv.to.label()
        ));
        true
    }
    fn queued_index(&self, side: Side, tile: Hex) -> Option<usize> {
        self.selected_unit(side)?
            .queued()
            .iter()
            .position(|mv| mv.to == tile)
    }
    fn backspace(&mut self) {
        if !self.online_can_input()
            || self.modal != Modal::None
            || self.frozen()
            || self.game.outcome != Outcome::Playing
        {
            return;
        }
        // Online the shortcut always trims the assigned side's queue. Offline
        // it belongs to Black in local play, or White in solo play.
        let online = self.online_side();
        let side = online.unwrap_or(if self.ai { Side::White } else { Side::Black });
        let last = self
            .selected_unit(side)
            .and_then(|u| u.queued().len().checked_sub(1));
        if let Some(last) = last {
            self.truncate_queue(side, last);
        } else if online.is_none() && side == Side::Black {
            self.select(Side::Black, None);
        }
    }
    fn click_hex(&mut self, hex: Option<Hex>) {
        self.click_side(Side::White, hex);
    }
    fn click_at(&mut self, l: Layout, point: Vector2) {
        if let Some((hit, tile)) = l.pointer_target(&self.game, point, self.flip) {
            let (side, input) = if l.touch {
                let side = self.online_side().unwrap_or(self.touch_side);
                let on_badge = tile.is_some_and(|tile| {
                    let (center, radius) = board::queue_badge(l, self.flip, side, tile);
                    (point - center).length() <= radius
                });
                let input = if on_badge {
                    BoardInput::BadgeTap
                } else {
                    BoardInput::Tap
                };
                (side, input)
            } else {
                (self.pointer_side(), BoardInput::Mouse)
            };
            self.click_pointer_for(side, hit, tile, input);
        }
    }
    fn right_click_at(&mut self, l: Layout, point: Vector2) {
        if l.touch || !self.online_can_input() || self.modal != Modal::None || self.frozen() {
            return;
        }
        let side = self.pointer_side();
        if let Some((_, tile)) = l.pointer_target(&self.game, point, self.flip) {
            if let Some(from) = tile.and_then(|tile| self.queued_index(side, tile)) {
                self.truncate_queue(side, from);
            } else {
                self.select(side, None);
            }
        }
    }
    fn selection_slot(&mut self, side: Side) -> &mut Option<u64> {
        if side == Side::White {
            &mut self.selected
        } else {
            &mut self.black_selected
        }
    }
    fn selected_unit(&self, side: Side) -> Option<&game::Unit> {
        match side {
            Side::White => self.selected,
            Side::Black => self.black_selected,
        }
        .and_then(|id| self.game.unit(id))
    }
    fn targets(&self, side: Side) -> &[Move] {
        match side {
            Side::White => &self.legal,
            Side::Black => &self.black_legal,
        }
    }
    fn selection_changed(&mut self) {
        // Don't bring an old event or command back after the user changes context.
        self.ignore_events_through = Some(self.game.now());
        self.command = None;
        self.last_touch_order = None;
        self.sync_notice();
    }
    fn select(&mut self, side: Side, id: Option<u64>) {
        let selected = self.selection_slot(side);
        let next = id.filter(|id| Some(*id) != *selected);
        if *selected != next || self.inspected != side {
            *self.selection_slot(side) = next;
            self.inspected = side;
            self.refresh_selection();
            self.selection_changed();
        }
    }
    fn stationary_at(&self, tile: Hex) -> Option<&game::Unit> {
        self.game
            .units()
            .iter()
            .find(|u| !u.marching() && u.anchor == tile)
    }
    fn click_side(&mut self, side: Side, tile: Option<Hex>) {
        let cursor_unit = tile.and_then(|h| {
            self.stationary_at(h).or_else(|| {
                self.game
                    .units()
                    .iter()
                    .find(|u| u.marching() && u.tile() == h)
            })
        });
        self.click_pointer_for(side, cursor_unit.map(|u| u.id), tile, BoardInput::Cursor);
    }
    /// Physical hits carry stable identity, not a vacated or shared waypoint key.
    fn click_pointer_for(
        &mut self,
        side: Side,
        hit: Option<u64>,
        tile: Option<Hex>,
        input: BoardInput,
    ) {
        if !self.controls_side(side)
            || !self.online_can_input()
            || (self.online_side().is_some() && input == BoardInput::Cursor)
            || self.modal != Modal::None
            || self.frozen()
            || self.game.outcome != Outcome::Playing
        {
            return;
        }
        let selected = self.selected_unit(side).map(|u| u.id);
        let hit_unit = hit
            .and_then(|id| self.game.unit(id))
            .or_else(|| tile.and_then(|h| self.stationary_at(h)))
            .map(|u| (u.id, u.piece.side));
        let friendly = hit_unit.and_then(|(id, hit_side)| (hit_side == side).then_some(id));
        let tap = matches!(input, BoardInput::Tap | BoardInput::BadgeTap);
        let trim = tile
            .filter(|_| tap || (input == BoardInput::Cursor && side == Side::Black))
            .and_then(|tile| self.queued_index(side, tile));
        // A quick second tap mustn't undo a new queue entry or act through a
        // just-removed badge. Other tiles stay responsive in the same frame.
        let repeated_tap = tap
            && self.last_touch_order.is_some_and(|(id, hex, at)| {
                selected == Some(id)
                    && tile == Some(hex)
                    && self.game.now().saturating_sub(at) < 250
            });
        // Space edits the queued hex itself. Touch gives that priority only to
        // the number, so the center of another friendly piece still selects it.
        let queue_first = match input {
            BoardInput::BadgeTap => trim.is_some() || repeated_tap,
            BoardInput::Cursor => trim.is_some(),
            BoardInput::Mouse | BoardInput::Tap => false,
        };
        if !queue_first && let Some(id) = friendly.filter(|&id| Some(id) != selected) {
            self.select(side, Some(id));
            return;
        }
        if repeated_tap {
            return;
        }
        if tap {
            self.last_touch_order = None;
        }
        if let (Some(id), Some(tile), Some(from)) = (selected, tile, trim) {
            if self.truncate_queue(side, from) && tap {
                self.last_touch_order = Some((id, tile, self.game.now()));
            }
            return;
        }
        let choice = self.promotion[usize::from(side == Side::Black)];
        let marked = self
            .targets(side)
            .iter()
            .copied()
            .find(|m| Some(m.to) == tile && m.promotion.is_none_or(|kind| kind == choice));
        // The clicked hex is the only destination, even if an enemy sprite
        // extends into it. An unmarked hit on the selected piece deselects.
        if let (Some(mv), Some(id)) = (marked, selected) {
            self.inspected = side;
            if self.play(id, mv) && tap {
                self.last_touch_order = Some((id, mv.to, self.game.now()));
            }
            return;
        }
        if let Some(id) = friendly {
            self.select(side, Some(id));
        } else if tile.is_none() && hit_unit.is_none() {
            self.select(side, None);
        } else if let Some(unit) = self.selected_unit(side) {
            if unit.queued().len() >= game::QUEUE_LIMIT {
                self.reject(side, game::Rejection::Committed);
            } else if !unit.marching() && self.targets(side).is_empty() {
                self.set_command(
                    NoticeKind::Rejection,
                    format!(
                        "{}: No legal destinations. Select another piece.",
                        side.name()
                    ),
                );
            } else {
                self.reject(side, game::Rejection::Illegal);
            }
        } else {
            self.set_command(
                NoticeKind::Rejection,
                format!("Select a {} piece first.", side.name()),
            );
        }
    }
    fn refresh_selection(&mut self) {
        self.selected = self.selected.filter(|&id| {
            self.game
                .unit(id)
                .is_some_and(|u| u.piece.side == Side::White)
        });
        self.black_selected = self.black_selected.filter(|&id| {
            self.game
                .unit(id)
                .is_some_and(|u| u.piece.side == Side::Black)
        });
        let legality = &self.game;
        #[cfg(any(target_os = "emscripten", test))]
        let legality = self.online.as_ref().map_or(legality, online::Match::orders);
        self.legal = self
            .selected
            .map_or_else(Vec::new, |id| legality.targets(id));
        self.black_legal = self
            .black_selected
            .map_or_else(Vec::new, |id| legality.targets(id));
    }
    fn queue_failed(&mut self, side: Side, tile: Hex) {
        self.set_command(
            NoticeKind::Rejection,
            format!(
                "{}: Queued move to {} failed. Plan cleared.",
                side.name(),
                tile.label()
            ),
        );
    }
    fn tick_feedback(&mut self, dt: f32) {
        if let Some(command) = &mut self.command {
            command.remaining -= dt;
            if command.remaining <= 0.
                || self.game.outcome != Outcome::Playing
                || (command.kind == NoticeKind::Countdown && self.game.now() >= game::START_DELAY)
            {
                self.command = None;
            }
        }
    }
    fn update(&mut self, dt: f32) {
        #[cfg(any(target_os = "emscripten", test))]
        if let Some(online) = &self.online {
            if !self.online_dom_blocked && online.phase == online::Phase::Playing {
                self.fraction_ms += dt as f64 * 1000.;
                let ms = self.fraction_ms.floor() as u64;
                self.fraction_ms -= ms as f64;
                if online.needs_projection(ms) {
                    self.project_online(ms);
                }
                self.tick_feedback(dt);
                self.sync_notice();
            }
            // Canvas menus and keyboard focus are local presentation only.
            return;
        }
        if self.frozen() || !self.online_can_input() {
            return;
        }
        self.fraction_ms += dt as f64 * 1000.;
        let ms = self.fraction_ms.floor() as u64;
        self.fraction_ms -= ms as f64;
        self.game.advance(ms);
        self.tick_feedback(dt);
        if self.ai && self.game.outcome == Outcome::Playing && self.game.now() >= game::START_DELAY
        {
            self.ai_wait += dt;
            if self.ai_wait >= self.cpu_level.decision_seconds() {
                self.ai_wait = 0.;
                if let Some((id, mv)) = self.game.cpu_move(Side::Black, self.cpu_level) {
                    let _ = self.game.submit(id, mv);
                }
            }
        }
        self.refresh_selection();
        if let Some((side, tile)) = self.game.take_queue_failure() {
            self.queue_failed(side, tile);
        } else {
            self.sync_notice();
        }
    }
}

fn wrapped(
    d: &mut Canvas<'_, '_>,
    text: &str,
    x: i32,
    mut y: i32,
    width: i32,
    size: i32,
    color: Color,
) {
    let mut line = String::new();
    for word in text.split_whitespace() {
        let candidate = if line.is_empty() {
            word.into()
        } else {
            format!("{line} {word}")
        };
        if d.measure_text(&candidate, size) > width && !line.is_empty() {
            d.draw_text(&line, x, y, size, color);
            y += size + 6;
            line = word.into();
        } else {
            line = candidate;
        }
    }
    d.draw_text(&line, x, y, size, color);
}
fn fit_line(
    d: &mut Canvas<'_, '_>,
    text: &str,
    x: i32,
    y: i32,
    width: i32,
    size: i32,
    color: Color,
) {
    if d.measure_text(text, size) <= width {
        d.draw_text(text, x, y, size, color);
        return;
    }
    let room = width - d.measure_text("...", size);
    let mut label = text.to_owned();
    while !label.is_empty() && d.measure_text(&label, size) > room {
        label.pop();
    }
    label.push_str("...");
    d.draw_text(&label, x, y, size, color);
}
fn seconds_label(ms: u64) -> String {
    format!("{:.1}s", ms.div_ceil(100) as f64 / 10.)
}
fn status_label(app: &App) -> String {
    if let Some(label) = app.pause_label() {
        label.into()
    } else if app.game.now() < game::START_DELAY {
        "Get ready".into()
    } else {
        let elapsed = (app.game.now() - game::START_DELAY) / 1000;
        format!("Live / {:02}:{:02}", elapsed / 60, elapsed % 60)
    }
}
fn draw_too_small(d: &mut Canvas<'_, '_>, l: Layout, online: bool) {
    let width = (l.width - 24).clamp(1, 442);
    let height = 216;
    let x = (l.width - width) / 2;
    let y = ((l.height - height) / 2).max(12);
    let center = l.width / 2;
    ui::panel(
        d,
        Rectangle::new(x as f32, y as f32, width as f32, height as f32),
        PANEL,
        GOLD.alpha(0.55),
        14.,
    );
    ui::crest(d, Vector2::new(center as f32, (y + 35) as f32), 17.);
    let title = "More room needed";
    let size = if width >= 286 { 32 } else { 23 };
    d.title(
        title,
        center - d.title_width(title, size) / 2,
        y + 61,
        size,
        TEXT,
    );
    d.draw_line(x + 24, y + 110, x + width - 24, y + 110, GOLD.alpha(0.27));
    wrapped(
        d,
        if online {
            "Online play continues. Widen the window to at least 1000 x 640 to return to the board."
        } else {
            "Your game is paused. Widen the window to at least 1000 x 640 to return to the board."
        },
        x + 24,
        y + 129,
        (width - 48).max(1),
        17,
        MUTED,
    );
}

const TWILIGHT_INK: Color = Color::new(12, 14, 17, 255);
const COUNTDOWN_IVORY: Color = Color::new(250, 247, 237, 255);
const COUNTDOWN_COPY: Color = Color::new(226, 225, 219, 255);

fn draw_playfield(d: &mut Canvas<'_, '_>, l: Layout) {
    d.clear_background(TWILIGHT_INK);
    if l.width <= 0 || l.height <= 0 {
        return;
    }
    let viewport = Rectangle::new(0., 0., l.width as f32, l.height as f32);
    d.scenery(viewport);
    d.draw_rectangle_rec(viewport, TWILIGHT_INK.alpha(0.33));
    if !l.touch {
        // Protect the small corner labels without boxing them in or hiding the skyline.
        for (x, y) in [(0, 0), (l.width, 0), (0, l.height), (l.width, l.height)] {
            d.draw_circle_gradient(x, y, 392., TWILIGHT_INK.alpha(0.86), Color::BLANK);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Opening {
    Counting(u64),
    Paused,
    FocusLost,
    PausedWithoutFocus,
}

impl Opening {
    fn visible(app: &App) -> Option<Self> {
        if app.modal != Modal::None || app.game.outcome != Outcome::Playing {
            return None;
        }
        let remaining = game::START_DELAY.saturating_sub(app.game.now());
        if remaining == 0 {
            return None;
        }
        Some(match (app.paused, app.focus_paused) {
            (true, true) => Self::PausedWithoutFocus,
            (true, false) => Self::Paused,
            (false, true) => Self::FocusLost,
            (false, false) => Self::Counting(remaining),
        })
    }

    fn digit(ms: u64) -> char {
        char::from_digit(ms.div_ceil(1000) as u32, 10).expect("single-digit opening countdown")
    }
}

fn draw_opening(d: &mut Canvas<'_, '_>, l: Layout, opening: Opening) {
    let center = l.center;
    let r = l.radius;
    let ring = (r * 2.55).clamp(44., 180.);
    let scrim = (r * 5.9).clamp(106., 370.);
    let (x, y) = (center.x.round() as i32, center.y.round() as i32);
    // Feather the scrim into the playing surface; the outer tiles stay legible.
    d.draw_circle_gradient(x, y, scrim, TWILIGHT_INK.alpha(0.98), Color::BLANK);
    d.draw_circle_gradient(x, y, ring * 2.4, TWILIGHT_INK.alpha(0.82), Color::BLANK);
    let bright = match opening {
        Opening::Counting(_) => 0.25,
        _ => 0.15,
    };
    d.draw_ring(
        center,
        ring - 0.5,
        ring + 0.5,
        0.,
        360.,
        128,
        COUNTDOWN_IVORY.alpha(bright),
    );

    let caption_size = (r * 0.39).clamp(14., 19.) as i32;
    let caption = match opening {
        Opening::Counting(remaining) => {
            // Raylib measures angles clockwise, starting on the right. The arc
            // drains toward twelve o’clock using the whole remaining match delay.
            let start = 270. - 360. * remaining as f32 / game::START_DELAY as f32;
            d.draw_ring(
                center,
                ring - 1.,
                ring + 1.,
                start,
                270.,
                128,
                COUNTDOWN_IVORY,
            );
            let size = (ring * 1.65).round();
            d.countdown_digit(Opening::digit(remaining), center, size, COUNTDOWN_IVORY);
            let title_size = (r * 0.56).clamp(17., 25.) as i32;
            let title = "Get ready";
            d.title(
                title,
                x - d.title_width(title, title_size) / 2,
                y - ring.round() as i32 - title_size - 7,
                title_size,
                COUNTDOWN_IVORY,
            );
            "Moves locked until start"
        }
        paused => {
            let (title, instruction) = match paused {
                Opening::Paused => ("Paused", "Resume to continue"),
                Opening::FocusLost => ("Focus lost", "Refocus to continue"),
                Opening::PausedWithoutFocus => ("Paused", "Refocus, then resume"),
                Opening::Counting(_) => unreachable!(),
            };
            let size = (ring * 0.38).clamp(17., 47.) as i32;
            d.title(
                title,
                x - d.title_width(title, size) / 2,
                y - size / 2,
                size,
                COUNTDOWN_IVORY,
            );
            instruction
        }
    };
    let label_x = x - d.measure_text(caption, caption_size) / 2;
    let label_y = y + ring.round() as i32 + 8;
    // The small caption can reach a light tile beyond the scrim on touch.
    for (dx, dy) in [(-1, 0), (1, 0), (0, 1)] {
        d.draw_text(
            caption,
            label_x + dx,
            label_y + dy,
            caption_size,
            TWILIGHT_INK.alpha(0.65),
        );
    }
    d.draw_text(caption, label_x, label_y, caption_size, COUNTDOWN_COPY);
}

fn dispatch_desktop_click(
    app: &mut App,
    l: Layout,
    point: Vector2,
    keyboard_modal_changed: bool,
    pause_key_pressed: bool,
) -> bool {
    if !app.online_can_input() {
        return false;
    }
    if !keyboard_modal_changed
        && desktop::process_match_tool_click(app, l, point, pause_key_pressed)
    {
        // Match tools consume the click before the board or the draw-time controls see it.
        return false;
    }
    if app.modal == Modal::None {
        app.click_at(l, point);
    }
    !keyboard_modal_changed
}

fn draw(
    app: &mut App,
    d: &mut Canvas<'_, '_>,
    l: Layout,
    mouse: Vector2,
    desktop_click: bool,
    touch_modal_tap: Option<Vector2>,
) {
    draw_playfield(d, l);
    if !l.usable() {
        if l.touch {
            mobile::draw_too_small(d, l, app.online_side().is_some());
        } else {
            draw_too_small(d, l, app.online_side().is_some());
        }
        return;
    }

    let hover = if app.online_can_input()
        && !app.frozen()
        && app.modal == Modal::None
        && l.accepts_board_point(mouse)
    {
        l.hex(mouse, app.flip)
    } else {
        None
    };
    let danger = [
        app.game.king_in_danger(Side::White),
        app.game.king_in_danger(Side::Black),
    ];
    board::draw(app, d, l, hover, danger);
    let opening_on_board = Opening::visible(app).is_some();
    let result = ui::ResultBanner::visible(app);
    if l.touch {
        mobile::draw_panel(app, d, l, mouse, false, danger);
    } else {
        desktop::draw(app, d, l, mouse, desktop_click, hover, danger);
    }
    // Require visibility both before and after HUD input so a dialog never
    // shares a frame with the countdown or result, even on a desktop modal click.
    if opening_on_board && let Some(opening) = Opening::visible(app) {
        draw_opening(d, l, opening);
    }
    if app.modal == Modal::None
        && let Some(result) = result
    {
        result.draw(d, l);
    }
    if l.touch && app.modal != Modal::None {
        mobile::draw_modal(
            app,
            d,
            l,
            touch_modal_tap.unwrap_or(mouse),
            touch_modal_tap.is_some(),
        );
    }
}
fn confirm(app: &mut App) {
    if let Some(side) = app.online_side() {
        if app.online_can_input()
            && app.modal == Modal::Resign(side)
            && app.game.outcome == Outcome::Playing
        {
            app.online_action("resign");
            app.set_root_modal(Modal::None);
        }
        return;
    }
    match app.modal {
        Modal::NewGame => app.reset(),
        Modal::Mode => {
            app.ai = !app.ai;
            app.reset();
        }
        Modal::Resign(resigned) => {
            app.game.resign(resigned);
            app.clear_selection();
            app.paused = false;
            app.set_root_modal(Modal::None);
        }
        Modal::None | Modal::MatchMenu | Modal::Help | Modal::Movement | Modal::Controls => {}
    }
}
fn bounded_viewport(requested: (i32, i32), actual: (i32, i32)) -> (i32, i32) {
    (requested.0.min(actual.0), requested.1.min(actual.1))
}
struct Face {
    standard: Font,
    #[cfg(target_os = "emscripten")]
    high_density: Font,
}
impl Face {
    fn atlas(thread: &RaylibThread, data: &[u8], size: i32, glyphs: &mut [i32]) -> Result<Font> {
        // Pass the codepoint count, not the UTF-8 byte length. FONT_DEFAULT uses
        // raylib's coverage (antialiased) raster, unlike FONT_BITMAP's 1-bit mask.
        let font = unsafe {
            Font::from_raw(raylib::ffi::LoadFontFromMemory(
                c".ttf".as_ptr(),
                data.as_ptr(),
                data.len() as i32,
                size,
                glyphs.as_mut_ptr(),
                glyphs.len() as i32,
            ))
        };
        anyhow::ensure!(
            font.is_font_valid() && font.base_size() == size,
            "Font atlas is not valid"
        );
        font.texture()
            .set_texture_filter(thread, TextureFilter::TEXTURE_FILTER_BILINEAR);
        Ok(font)
    }

    fn load(thread: &RaylibThread, data: &[u8], size: i32) -> Result<Self> {
        let mut glyphs: Vec<i32> = (32..=126).collect();
        glyphs.extend("°×·–—‘’“”…←↑→↓".chars().map(|ch| ch as i32));
        Ok(Self {
            standard: Self::atlas(thread, data, size, &mut glyphs)?,
            #[cfg(target_os = "emscripten")]
            high_density: Self::atlas(thread, data, size * 2, &mut glyphs)?,
        })
    }

    fn at_density(&self, _density: f32) -> &Font {
        // Sample close to the rendered pixel size. An oversized atlas with bilinear
        // minification skips stroke coverage on ordinary displays; a tiny atlas
        // would blur the same stroke when the browser backs the canvas at 2x or more.
        #[cfg(target_os = "emscripten")]
        if _density > 1.5 {
            return &self.high_density;
        }
        &self.standard
    }
}

fn load_piece_atlas(rl: &mut RaylibHandle, thread: &RaylibThread) -> Result<Texture2D> {
    let mut image = Image::load_image_from_mem(".png", PIECES_PNG).context("Decode piece atlas")?;
    anyhow::ensure!(
        (image.width(), image.height()) == (6 * PIECE_CELL, 2 * PIECE_CELL),
        "Piece atlas must be a 6 x 2 grid of 256px cells"
    );
    // Pad on the right so WebGL can generate mipmaps without changing the cell UVs.
    image.resize_canvas(8 * PIECE_CELL, 2 * PIECE_CELL, 0, 0, Color::BLANK);
    let mut texture = rl
        .load_texture_from_image(thread, &image)
        .context("Upload piece atlas")?;
    texture.gen_texture_mipmaps();
    texture.set_texture_filter(thread, TextureFilter::TEXTURE_FILTER_TRILINEAR);
    Ok(texture)
}

fn load_scenery(rl: &mut RaylibHandle, thread: &RaylibThread) -> Result<Texture2D> {
    let image = Image::load_image_from_mem(".png", SCENERY_PNG).context("Decode alpine scenery")?;
    let texture = rl
        .load_texture_from_image(thread, &image)
        .context("Upload alpine scenery")?;
    texture.set_texture_filter(thread, TextureFilter::TEXTURE_FILTER_BILINEAR);
    Ok(texture)
}

// Fields drop in declaration order: GPU assets must die before the window/context.
// Keeping this owner intact also prevents closure capture order from reversing cleanup.
struct Renderer {
    font: Face,
    display_font: Face,
    opening_font: Font,
    pieces: Texture2D,
    scenery: Texture2D,
    rl: RaylibHandle,
    thread: RaylibThread,
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let demo = args.iter().any(|s| s == "--demo");
    let capture_on_demand = args.iter().any(|s| s == "--capture-on-demand");
    let capture = args
        .iter()
        .position(|s| s == "--capture-dir")
        .map(|i| {
            args.get(i + 1)
                .context("--capture-dir needs a path")
                .map(PathBuf::from)
        })
        .transpose()?;
    anyhow::ensure!(
        !capture_on_demand || capture.is_some(),
        "--capture-on-demand requires --capture-dir"
    );
    if let Some(path) = &capture {
        std::fs::create_dir_all(path)?;
    }
    // A logical viewport lets us audit compact layouts without changing desktop settings.
    let audit_size = args
        .iter()
        .position(|s| s == "--audit-size")
        .map(|i| -> Result<(i32, i32)> {
            anyhow::ensure!(demo, "--audit-size requires --demo");
            let size = args.get(i + 1).context("--audit-size needs WIDTHxHEIGHT")?;
            let (w, h) = size.split_once('x').context("Use WIDTHxHEIGHT")?;
            let (w, h): (i32, i32) = (w.parse()?, h.parse()?);
            anyhow::ensure!(w >= 1000 && h >= 740, "Minimum audit size is 1000x740");
            Ok((w, h))
        })
        .transpose()?;
    let (mut rl, thread) = raylib::init()
        .size(1280, 900)
        .title("Hex Chess")
        .resizable()
        .msaa_4x()
        .build();
    #[cfg(not(target_os = "emscripten"))]
    rl.set_window_min_size(1000, 640);
    #[cfg(not(target_os = "emscripten"))]
    rl.set_target_fps(60);
    #[cfg(target_os = "emscripten")]
    rl.set_target_fps(0); // requestAnimationFrame supplies browser pacing; never sleep in a callback.
    rl.set_exit_key(None);
    let pieces = load_piece_atlas(&mut rl, &thread)?;
    let scenery = load_scenery(&mut rl, &thread)?;
    let font = Face::load(
        &thread,
        include_bytes!("../assets/fonts/AdwaitaSans-Regular.ttf"),
        26,
    )
    .context("Load interface font")?;
    let serif = include_bytes!("../assets/fonts/LiberationSerif-Bold.ttf");
    let display_font = Face::load(&thread, serif, 48).context("Load display font")?;
    let mut digits = std::array::from_fn::<_, 10, _>(|n| b'0' as i32 + n as i32);
    let opening_font =
        Face::atlas(&thread, serif, 192, &mut digits).context("Load countdown font")?;
    let mut app = App::new();
    let mut frame = 0;
    let mut undersized_frames = 0;
    #[cfg(target_os = "emscripten")]
    let mut last_frame_at = std::time::Instant::now();
    #[cfg(target_os = "emscripten")]
    let mut previously_focused = false;
    #[cfg(target_os = "emscripten")]
    let mut synced_framebuffer = None;
    let mut renderer = Renderer {
        font,
        display_font,
        opening_font,
        pieces,
        scenery,
        rl,
        thread,
    };
    platform::run_frames(move || {
        let Renderer {
            font,
            display_font,
            opening_font,
            pieces,
            scenery,
            rl,
            thread,
        } = &mut renderer;
        #[cfg(not(target_os = "emscripten"))]
        if rl.window_should_close() {
            return Ok(false);
        }
        #[cfg(target_os = "emscripten")]
        let viewport = platform::viewport();
        #[cfg(target_os = "emscripten")]
        {
            let size @ (w, h) = viewport.framebuffer();
            if synced_framebuffer != Some(size)
                || size != (rl.get_screen_width(), rl.get_screen_height())
            {
                // Raylib's browser resize callback bypasses GLFW. If the target may
                // match GLFW's cached size, force a change so GLFW updates the viewport.
                if synced_framebuffer.is_none() || synced_framebuffer == Some(size) {
                    rl.set_window_size(w + 1, h);
                }
                rl.set_window_size(w, h);
                // GLFW may rewrite inline CSS while changing its backing dimensions.
                platform::sync_canvas_css_size();
                synced_framebuffer = Some(size);
            }
        }
        #[cfg(not(target_os = "emscripten"))]
        let actual = (rl.get_screen_width(), rl.get_screen_height());
        #[cfg(target_os = "emscripten")]
        let actual = (viewport.width, viewport.height);
        let (w, h) = audit_size.map_or(actual, |requested| bounded_viewport(requested, actual));
        #[cfg(not(target_os = "emscripten"))]
        let l = Layout::new(w, h);
        #[cfg(target_os = "emscripten")]
        let l = if viewport.touch {
            Layout::for_touch(w, h)
        } else {
            Layout::new(w, h)
        };
        #[cfg(not(target_os = "emscripten"))]
        let focused = rl.is_window_focused();
        #[cfg(target_os = "emscripten")]
        let focused = platform::focused();
        #[cfg(not(target_os = "emscripten"))]
        let dt = rl.get_frame_time().min(0.1);
        #[cfg(target_os = "emscripten")]
        let (dt, online_dt) = {
            let now = std::time::Instant::now();
            let elapsed = now.duration_since(last_frame_at).as_secs_f32();
            last_frame_at = now;
            // A hidden tab may stop callbacks entirely. Never count that gap on refocus,
            // nor use Raylib's EndDrawing time (which reports the gap one frame late).
            let reset_clock = platform::take_clock_reset();
            let dt = if focused && previously_focused && !reset_clock {
                elapsed.min(0.1)
            } else {
                0.
            };
            previously_focused = focused;
            (dt, if reset_clock { 0. } else { elapsed.min(0.1) })
        };
        #[cfg(target_os = "emscripten")]
        let mut online_context_changed = false;
        #[cfg(target_os = "emscripten")]
        if !demo {
            while let Some(text) = platform::take_online() {
                if let Ok(message) = serde_json::from_str(&text) {
                    online_context_changed |= app.online_message(message);
                }
            }
            if online_context_changed || !app.online_can_input() {
                platform::cancel_touch_gesture();
            }
        }
        #[cfg(not(target_os = "emscripten"))]
        let online_context_changed = false;
        let dt = if demo { 1. / 60. } else { dt };
        app.focus_paused = !demo && !focused && app.online_side().is_none();
        let input_focused = focused && !online_context_changed && app.online_can_input();
        if l.touch {
            // Only the desktop Match menu has this back destination.
            app.return_to_match_menu = false;
        }
        let mouse = rl.get_mouse_position();
        #[cfg(target_os = "emscripten")]
        let mouse = mouse / viewport.density;
        let click =
            (!demo && rl.is_mouse_button_pressed(MouseButton::MOUSE_BUTTON_LEFT)).then_some(mouse);
        let mut taps = Vec::new();
        #[cfg(target_os = "emscripten")]
        while let Some(tap) = platform::take_touch_tap() {
            taps.push(tap);
        }
        let mut keyboard_modal_changed = false;
        let mut pause_key_pressed = false;
        if input_focused && app.online_side().is_none() && rl.is_key_pressed(KeyboardKey::KEY_Q) {
            #[cfg(not(target_os = "emscripten"))]
            return Ok(false);
            #[cfg(target_os = "emscripten")]
            if app.modal == Modal::None && app.game.outcome == Outcome::Playing {
                app.paused = true;
            }
        }
        if input_focused && rl.is_key_pressed(KeyboardKey::KEY_ESCAPE) {
            keyboard_modal_changed = app.modal != Modal::None;
            app.escape();
        }
        if input_focused && l.usable() && rl.is_key_pressed(KeyboardKey::KEY_ENTER) {
            let before = app.modal;
            confirm(&mut app);
            keyboard_modal_changed |= app.modal != before;
        }
        if input_focused && app.modal == Modal::None && l.usable() {
            let local = app.online_side().is_none();
            pause_key_pressed = rl.is_key_pressed(KeyboardKey::KEY_P);
            if pause_key_pressed {
                app.toggle_pause();
            }
            if rl.is_key_pressed(KeyboardKey::KEY_F) {
                app.flip = !app.flip;
            }
            if local && rl.is_key_pressed(KeyboardKey::KEY_N) {
                // Preserve touch Cancel's return to the result without lifting this footer.
                if l.touch && app.game.outcome != Outcome::Playing {
                    app.open_touch_confirmation(
                        Modal::NewGame,
                        TouchConfirmationOpener::ResultShortcut,
                    );
                } else {
                    app.set_root_modal(Modal::NewGame);
                }
            }
            if local && app.ai && rl.is_key_pressed(KeyboardKey::KEY_C) {
                app.cycle_cpu();
            }
            if local && rl.is_key_pressed(KeyboardKey::KEY_M) {
                app.set_root_modal(Modal::Mode);
            }
            if rl.is_key_pressed(KeyboardKey::KEY_H) {
                app.set_root_modal(Modal::Help);
            }
            let shortcut_side = app.online_side().unwrap_or_else(|| {
                if !app.ai
                    && (rl.is_key_down(KeyboardKey::KEY_LEFT_SHIFT)
                        || rl.is_key_down(KeyboardKey::KEY_RIGHT_SHIFT))
                {
                    Side::Black
                } else {
                    Side::White
                }
            });
            if rl.is_key_pressed(KeyboardKey::KEY_R) {
                app.request_resign(shortcut_side);
            }
            for (key, kind) in [
                KeyboardKey::KEY_ONE,
                KeyboardKey::KEY_TWO,
                KeyboardKey::KEY_THREE,
                KeyboardKey::KEY_FOUR,
            ]
            .into_iter()
            .zip(Kind::PROMOTIONS)
            {
                if rl.is_key_pressed(key) {
                    app.promotion[usize::from(shortcut_side == Side::Black)] = kind;
                    app.game.set_promotion(shortcut_side, kind);
                    app.feedback(format!(
                        "{} promotion preset: {}",
                        shortcut_side.name(),
                        kind.name()
                    ));
                }
            }
            if local && !app.ai && !app.frozen() && app.game.outcome == Outcome::Playing {
                for (key, delta) in [
                    (KeyboardKey::KEY_LEFT, Hex::new(-1, 0)),
                    (KeyboardKey::KEY_RIGHT, Hex::new(1, 0)),
                    (KeyboardKey::KEY_UP, Hex::new(0, -1)),
                    (KeyboardKey::KEY_DOWN, Hex::new(0, 1)),
                    (KeyboardKey::KEY_COMMA, Hex::new(-1, 1)),
                    (KeyboardKey::KEY_PERIOD, Hex::new(1, -1)),
                ] {
                    if rl.is_key_pressed(key) || rl.is_key_pressed_repeat(key) {
                        let delta = if app.flip { delta.scale(-1) } else { delta };
                        let next = app.black_cursor.add(delta);
                        if next.on_board() {
                            app.black_cursor = next;
                        }
                    }
                }
                if rl.is_key_pressed(KeyboardKey::KEY_SPACE) {
                    app.click_side(Side::Black, Some(app.black_cursor));
                }
            }
            if rl.is_key_pressed(KeyboardKey::KEY_BACKSPACE) {
                app.backspace();
            }
            keyboard_modal_changed |= app.modal != Modal::None;
        }
        #[cfg(target_os = "emscripten")]
        if l.touch && keyboard_modal_changed {
            // A press that began before the keyboard changed screens cannot
            // activate the new screen on a later release, either.
            platform::cancel_touch_gesture();
        }
        let mut desktop_draw_click = false;
        let mut touch_modal_tap = None;
        if input_focused && !demo && l.usable() {
            if l.touch {
                if !keyboard_modal_changed {
                    taps.extend(click.map(|p| (p, p)));
                    if !taps.is_empty() {
                        touch_modal_tap = mobile::process_taps(&mut app, l, &taps);
                    }
                }
            } else if let Some(point) = click {
                desktop_draw_click = dispatch_desktop_click(
                    &mut app,
                    l,
                    point,
                    keyboard_modal_changed,
                    pause_key_pressed,
                );
            }
            if !keyboard_modal_changed
                && rl.is_mouse_button_pressed(MouseButton::MOUSE_BUTTON_RIGHT)
            {
                app.right_click_at(l, mouse);
            }
        }
        if demo && l.usable() {
            demo_step(&mut app, frame);
        }
        if demo && !l.usable() {
            undersized_frames += 1;
            anyhow::ensure!(
                undersized_frames < 300,
                "Demo needs a window at least 1000x640. Widen the window and retry."
            );
        }
        #[cfg(target_os = "emscripten")]
        app.flush_online();
        #[cfg(target_os = "emscripten")]
        if app.online_side().is_some() {
            app.update(if online_context_changed {
                0.
            } else {
                online_dt
            });
        } else if l.usable() {
            app.update(dt);
        }
        #[cfg(not(target_os = "emscripten"))]
        if l.usable() {
            app.update(dt);
        }
        {
            let mut d = rl.begin_drawing(thread);
            #[cfg(target_os = "emscripten")]
            unsafe {
                // Draw in logical CSS coordinates into the larger device-pixel framebuffer.
                // Use the raw mode pair here to retain Canvas's shared drawing/font interface.
                raylib::ffi::BeginMode2D(
                    Camera2D {
                        offset: Vector2::zero(),
                        target: Vector2::zero(),
                        rotation: 0.,
                        zoom: viewport.density,
                    }
                    .into(),
                );
            }
            #[cfg(not(target_os = "emscripten"))]
            let density = 1.;
            #[cfg(target_os = "emscripten")]
            let density = viewport.density;
            let mut canvas = Canvas {
                draw: &mut d,
                font: font.at_density(density),
                display_font: display_font.at_density(density),
                opening_font,
                pieces,
                scenery,
            };
            let mouse = if demo {
                demo_pointer(&app, l, frame)
            } else {
                mouse
            };
            draw(
                &mut app,
                &mut canvas,
                l,
                mouse,
                desktop_draw_click,
                touch_modal_tap,
            );
            if demo && l.usable() {
                let fixture = match frame {
                    900..=1139 => Some("Audit fixture: promotion (artificial position)"),
                    1140..=1619 => Some("Audit fixture: king capture (artificial position)"),
                    1650.. => Some("Audit fixture: moving clash (artificial position)"),
                    _ => None,
                };
                if let Some(label) = fixture {
                    let x = (w - canvas.measure_text(label, 13)) / 2;
                    canvas.draw_text(label, x, h - 20, 13, COUNTDOWN_COPY.alpha(0.8));
                }
            }
            #[cfg(target_os = "emscripten")]
            unsafe {
                raylib::ffi::EndMode2D()
            };
        }
        if let Some(path) = &capture
            && ((!capture_on_demand && frame % 3 == 0)
                || (capture_on_demand && rl.is_key_pressed(KeyboardKey::KEY_F10)))
        {
            let filename = CString::new(
                path.join(format!("frame-{:04}.png", frame / 3))
                    .to_string_lossy()
                    .as_bytes(),
            )?;
            unsafe {
                let mut image = raylib::ffi::LoadImageFromScreen();
                if audit_size.is_some() {
                    // ImageFromImage does not bounds-check; ImageCrop does. A compositor
                    // resize can happen between reading the window size and GPU readback.
                    raylib::ffi::ImageCrop(
                        &mut image,
                        Rectangle::new(0., 0., w as f32, h as f32).into(),
                    );
                }
                let saved = raylib::ffi::ExportImage(image, filename.as_ptr());
                raylib::ffi::UnloadImage(image);
                anyhow::ensure!(saved, "Could not save screenshot");
            }
        }
        if !demo || l.usable() {
            frame += 1;
        }
        Ok(!(demo && frame >= 1800))
    })
}
fn demo_pointer(app: &App, l: Layout, frame: u32) -> Vector2 {
    let destination = Hex::new(0, 3);
    if !l.touch
        && (205..=229).contains(&frame)
        && app.selected.is_some()
        && app.legal.iter().any(|mv| mv.to == destination)
    {
        l.point(destination, app.flip)
    } else {
        Vector2::new(-1., -1.)
    }
}

/// Deterministic rendered audit, including clearly labelled artificial rule fixtures.
fn demo_step(app: &mut App, frame: u32) {
    match frame {
        200 => app.click_hex(Some(Hex::new(0, 4))),
        230 => app.click_hex(Some(Hex::new(0, 3))),
        240 => app.click_hex(Some(Hex::new(1, 3))),
        260 => app.click_hex(Some(Hex::new(1, 2))),
        400 => {
            let source = app
                .game
                .position
                .pieces
                .iter()
                .find(|(_, p)| p.side == Side::White && p.kind == Kind::Knight)
                .map(|(&h, _)| h);
            app.click_hex(source);
        }
        430 => {
            if let Some(m) = app.legal.first().copied() {
                app.click_hex(Some(m.to));
            }
        }
        540 => app.flip = true,
        630 => {
            app.flip = false;
            app.modal = Modal::Help;
        }
        720 => app.modal = Modal::Movement,
        810 => {
            app.modal = Modal::None;
            app.paused = true;
        }
        870 => app.paused = false,
        900 => {
            app.ai = false;
            app.clear_selection();
            app.game = Game::new(game::Position {
                pieces: [
                    (
                        Hex::new(4, 0),
                        Piece {
                            side: Side::White,
                            kind: Kind::King,
                        },
                    ),
                    (
                        Hex::new(0, -5),
                        Piece {
                            side: Side::Black,
                            kind: Kind::King,
                        },
                    ),
                    (
                        Hex::new(-2, -2),
                        Piece {
                            side: Side::White,
                            kind: Kind::Pawn,
                        },
                    ),
                    (
                        Hex::new(-1, -3),
                        Piece {
                            side: Side::Black,
                            kind: Kind::Rook,
                        },
                    ),
                ]
                .into_iter()
                .collect(),
            });
            app.game.advance(game::START_DELAY);
            app.selection_changed();
        }
        960 => app.click_hex(Some(Hex::new(-2, -2))),
        1000 => app.click_hex(Some(Hex::new(-2, -3))),
        1140 => {
            app.clear_selection();
            app.game = Game::new(game::Position {
                pieces: [
                    (
                        Hex::new(0, -5),
                        Piece {
                            side: Side::Black,
                            kind: Kind::King,
                        },
                    ),
                    (
                        Hex::new(0, -2),
                        Piece {
                            side: Side::White,
                            kind: Kind::King,
                        },
                    ),
                    (
                        Hex::new(0, -4),
                        Piece {
                            side: Side::White,
                            kind: Kind::Queen,
                        },
                    ),
                    (
                        Hex::new(-2, -2),
                        Piece {
                            side: Side::White,
                            kind: Kind::Rook,
                        },
                    ),
                ]
                .into_iter()
                .collect(),
            });
            app.game.advance(game::START_DELAY);
            app.selection_changed();
        }
        1160 => app.click_hex(Some(Hex::new(0, -4))),
        1180 => app.click_hex(Some(Hex::new(0, -5))),
        1560 => app.modal = Modal::NewGame,
        1620 => confirm(app),
        1650 => {
            app.reset();
            app.ai = false;
            let white = Hex::new(0, 1);
            let black = Hex::new(1, 0);
            let goal = Hex::new(0, 0);
            app.game = Game::new(game::Position {
                pieces: [
                    (Hex::new(0, 5), Side::White, Kind::King),
                    (Hex::new(0, -5), Side::Black, Kind::King),
                    (white, Side::White, Kind::Pawn),
                    (black, Side::Black, Kind::Rook),
                ]
                .into_iter()
                .map(|(hex, side, kind)| (hex, Piece { side, kind }))
                .collect(),
            });
            app.game.advance(game::START_DELAY);
            app.click_side(Side::White, Some(white));
            app.click_side(Side::White, Some(goal));
            app.click_side(Side::Black, Some(black));
            app.click_side(Side::Black, Some(goal));
        }
        _ => {}
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    #[test]
    fn pause_reason_is_explicit_and_matches_the_simulation_gate() {
        let mut app = App::new();
        for mask in 0..8 {
            app.paused = mask & 1 != 0;
            app.modal = if mask & 2 != 0 {
                Modal::Help
            } else {
                Modal::None
            };
            app.focus_paused = mask & 4 != 0;
            assert_eq!(app.frozen(), mask != 0);
            assert_eq!(
                app.pause_label(),
                if mask & 1 != 0 {
                    Some("Paused")
                } else if mask & 2 != 0 {
                    Some("Paused: menu")
                } else if mask & 4 != 0 {
                    Some("Paused: focus lost")
                } else {
                    None
                }
            );
            assert_eq!(status_label(&app), app.pause_label().unwrap_or("Get ready"));
        }
    }
    #[test]
    fn live_clock_excludes_the_countdown() {
        let mut app = App::new();
        app.ai = false;
        app.game.advance(game::START_DELAY - 1);
        assert_eq!(status_label(&app), "Get ready");
        app.game.advance(1);
        assert_eq!(status_label(&app), "Live / 00:00");
        app.game.advance(999);
        assert_eq!(status_label(&app), "Live / 00:00");
        app.game.advance(1);
        assert_eq!(status_label(&app), "Live / 00:01");
        app.toggle_pause();
        app.update(10.);
        assert_eq!(status_label(&app), "Paused");
        app.toggle_pause();
        assert_eq!(status_label(&app), "Live / 00:01");
        app.game.advance(59_000);
        assert_eq!(status_label(&app), "Live / 01:00");
    }
    #[test]
    fn opening_counts_ceiling_seconds_and_disappears_at_start() {
        let mut app = App::new();
        for (elapsed, digit) in [
            (0, '3'),
            (999, '3'),
            (1000, '2'),
            (1999, '2'),
            (2000, '1'),
            (2999, '1'),
        ] {
            app.game.advance(elapsed - app.game.now());
            let remaining = game::START_DELAY - elapsed;
            assert_eq!(Opening::visible(&app), Some(Opening::Counting(remaining)));
            assert_eq!(Opening::digit(remaining), digit);
            assert!(!app.can_start(Side::White));
        }
        app.game.advance(1);
        assert_eq!(Opening::visible(&app), None);
        assert!(app.can_start(Side::White));
    }

    #[test]
    fn opening_stops_for_pause_focus_and_menu_without_losing_preselection() {
        let mut app = App::new();
        app.ai = false;
        let l = Layout::new(1000, 640);
        let source = l.point(Hex::new(0, 4), false);
        let destination = l.point(Hex::new(0, 3), false);
        app.click_at(l, source);
        let selected = app.selected.unwrap();
        assert!(!app.can_target(Side::White));
        assert!(
            app.targets(Side::White)
                .iter()
                .any(|mv| mv.to == Hex::new(0, 3))
        );
        app.click_at(l, destination);
        assert!(app.game.orders().is_empty());
        app.update(0.125);
        assert_eq!(Opening::visible(&app), Some(Opening::Counting(2875)));

        app.toggle_pause();
        assert_eq!(Opening::visible(&app), Some(Opening::Paused));
        app.focus_paused = true;
        assert_eq!(Opening::visible(&app), Some(Opening::PausedWithoutFocus));
        app.modal = Modal::MatchMenu;
        assert_eq!(Opening::visible(&app), None);
        app.update(5.);
        app.click_at(l, destination);
        assert_eq!(app.game.now(), 125);
        assert_eq!(app.selected, Some(selected));
        assert!(app.game.orders().is_empty());

        app.escape();
        assert_eq!(Opening::visible(&app), Some(Opening::PausedWithoutFocus));
        app.toggle_pause();
        assert_eq!(Opening::visible(&app), Some(Opening::FocusLost));
        app.update(5.);
        assert_eq!(app.game.now(), 125);
        app.focus_paused = false;
        app.update(0.125);
        assert_eq!(Opening::visible(&app), Some(Opening::Counting(2750)));
        app.update(2.75);
        assert_eq!(Opening::visible(&app), None);
        assert_eq!(app.selected, Some(selected));
        assert!(app.game.orders().is_empty());
        app.click_at(l, destination);
        assert_eq!(app.game.orders().len(), 1);
    }

    #[test]
    fn all_tile_centers_round_trip_both_orientations() {
        for (w, h) in [(1280, 900), (1024, 768), (1600, 1000)] {
            let l = Layout::new(w, h);
            for q in -5..=5 {
                for r in -5..=5 {
                    let hex = Hex::new(q, r);
                    if hex.on_board() {
                        for flip in [false, true] {
                            assert_eq!(l.hex(l.point(hex, flip), flip), Some(hex));
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn centered_board_preserves_gutters_and_corner_control_clearance() {
        for (w, h) in [
            (1000, 640),
            (1000, 740),
            (1000, 1900),
            (1280, 900),
            (1920, 640),
            (1920, 1080),
            (2560, 1440),
        ] {
            let l = Layout::new(w, h);
            let (w, h) = (w as f32, h as f32);
            assert_eq!(l.center, Vector2::new(w / 2., h / 2.));
            assert_eq!(l.board, Rectangle::new(0., 0., w, h));
            assert!((l.radius - ((w - 320.) / 17.).min((h - 64.) / (11. * SQRT3))).abs() < 0.001);
            for q in -5..=5 {
                for r in -5..=5 {
                    let hex = Hex::new(q, r);
                    if !hex.on_board() {
                        continue;
                    }
                    let p = l.point(hex, false);
                    let min_x = (p.x.min(w - p.x)) - l.radius;
                    let min_y = (p.y.min(h - p.y)) - SQRT3 * l.radius / 2.;
                    assert!(
                        min_x >= 159.99 && min_y >= 31.99,
                        "gutter at {w}x{h}: {hex:?}"
                    );
                    assert!(
                        min_x > CORNER_WIDTH || min_y > CORNER_HEIGHT,
                        "corner overlap at {w}x{h}: {hex:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn desktop_pointer_leaves_selection_and_orders_untouched_in_corners_and_scenery() {
        let mut app = App::new();
        app.game.advance(game::START_DELAY);
        let l = Layout::new(1000, 640);
        app.click_at(l, l.point(Hex::new(0, 4), false));
        let selected = app.selected.unwrap();
        for point in [
            (128., 64.),
            (872., 64.),
            (128., 576.),
            (872., 576.),
            (256., 128.),
            (744., 512.),
            (128., 320.),
            (500., 12.),
            (-1., -1.),
        ] {
            let point = Vector2::new(point.0, point.1);
            assert_eq!(l.pointer_target(&app.game, point, app.flip), None);
            app.click_at(l, point);
            assert_eq!(app.selected, Some(selected));
            assert!(app.game.orders().is_empty());
        }
        app.click_at(l, l.point(Hex::new(0, 3), false));
        assert_eq!(app.game.orders().len(), 1);
    }
    #[test]
    fn undersized_windows_pause_instead_of_shrinking_the_board() {
        assert!(!Layout::new(623, 680).usable());
        assert!(!Layout::new(1200, 600).usable());
        assert!(Layout::new(1000, 640).usable());
    }
    #[test]
    fn audit_viewport_tracks_compositor_resize() {
        assert_eq!(bounded_viewport((1000, 740), (1256, 680)), (1000, 680));
        assert_eq!(bounded_viewport((1000, 740), (1256, 1378)), (1000, 740));
        assert_eq!(bounded_viewport((1000, 740), (800, 600)), (800, 600));
    }
    #[test]
    fn scenery_fills_each_view_without_sampling_outside_its_image() {
        let (width, height) = (1260., 960.);
        for (w, h) in [(940., 900.), (1580., 900.), (572., 375.), (320., 760.)] {
            let aspect = w / h;
            let src = scenery_crop(width, height, aspect);
            assert!(src.x >= 0. && src.x + src.width <= width);
            assert!(src.y >= 0. && src.y + src.height <= height);
            let squeeze = (src.width / src.height) / aspect;
            assert!((1. / 1.151..=1.151).contains(&squeeze));
        }
    }
    #[test]
    fn piece_atlas_cells_have_art_and_keep_a_ten_percent_hex_inset() {
        let image = Image::load_image_from_mem(".png", PIECES_PNG).unwrap();
        assert_eq!((image.width(), image.height()), (1536, 512));
        let pixels = image.get_image_data();
        let half = PIECE_CELL as f32 / 2.;
        for (row, side) in [Side::White, Side::Black].into_iter().enumerate() {
            for (col, kind) in [
                Kind::King,
                Kind::Queen,
                Kind::Rook,
                Kind::Bishop,
                Kind::Knight,
                Kind::Pawn,
            ]
            .into_iter()
            .enumerate()
            {
                let piece = Piece { side, kind };
                let cell = piece_cell(piece);
                assert_eq!(cell.x, (col as i32 * PIECE_CELL) as f32);
                assert_eq!(cell.y, (row as i32 * PIECE_CELL) as f32);
                assert_eq!(
                    (cell.width, cell.height),
                    (PIECE_CELL as f32, PIECE_CELL as f32)
                );
                let mut art_pixels = 0;
                for y in 0..PIECE_CELL {
                    for x in 0..PIECE_CELL {
                        let offset = (cell.y as i32 + y) * image.width() + cell.x as i32 + x;
                        let alpha = pixels[offset as usize].a;
                        if alpha == 0 {
                            continue;
                        }
                        art_pixels += usize::from(alpha > 128);
                        // Check the outer corner of every nontransparent pixel, including shadows.
                        let inset = |v: i32| (v as f32 + 0.5 - half).abs() + 0.5;
                        let (x, y) = (inset(x), inset(y));
                        assert!(
                            x.max(y) <= 0.9 * half,
                            "Insufficient cell padding: {piece:?}"
                        );
                        let scale = PIECE_DIAMETER / PIECE_CELL as f32;
                        assert!(
                            y * scale <= SQRT3 / 2. * 0.9 && (x + y / SQRT3) * scale <= 0.9,
                            "Art leaves the hex inset: {piece:?}"
                        );
                    }
                }
                assert!(art_pixels >= 4_096, "Missing piece art: {piece:?}");
            }
        }
    }
    fn fixture_app() -> App {
        let mut app = App::new();
        app.ai = false;
        app.game = Game::new(game::Position {
            pieces: [
                (
                    Hex::new(0, 5),
                    Piece {
                        side: Side::White,
                        kind: Kind::King,
                    },
                ),
                (
                    Hex::new(0, -5),
                    Piece {
                        side: Side::Black,
                        kind: Kind::King,
                    },
                ),
                (
                    Hex::new(0, 3),
                    Piece {
                        side: Side::White,
                        kind: Kind::Rook,
                    },
                ),
                (
                    Hex::new(2, -3),
                    Piece {
                        side: Side::Black,
                        kind: Kind::Rook,
                    },
                ),
                (
                    Hex::new(1, 2),
                    Piece {
                        side: Side::White,
                        kind: Kind::Pawn,
                    },
                ),
            ]
            .into_iter()
            .collect(),
        });
        app.game.advance(game::START_DELAY);
        app
    }
    #[test]
    fn local_orders_and_pause_preserve_both_players() {
        let mut app = fixture_app();
        app.click_hex(Some(Hex::new(0, 3)));
        app.click_hex(Some(Hex::new(0, 0)));
        app.click_hex(Some(Hex::new(1, 2)));
        app.click_hex(Some(Hex::new(1, 1)));
        app.click_side(Side::Black, Some(Hex::new(2, -3)));
        app.click_side(Side::Black, Some(Hex::new(2, 0)));
        assert_eq!(app.game.orders().len(), 3);
        let before = app
            .game
            .units()
            .iter()
            .map(|u| (u.id, u.x, u.y))
            .collect::<Vec<_>>();
        app.modal = Modal::Help;
        app.update(10.);
        assert_eq!(
            before,
            app.game
                .units()
                .iter()
                .map(|u| (u.id, u.x, u.y))
                .collect::<Vec<_>>()
        );
        app.modal = Modal::None;
        app.update(0.2);
        assert_ne!(
            before,
            app.game
                .units()
                .iter()
                .map(|u| (u.id, u.x, u.y))
                .collect::<Vec<_>>()
        );
    }
    #[test]
    fn pointer_hits_are_physical_and_selection_tracks_identity() {
        for (w, h) in [(1000, 640), (1280, 900), (1600, 1000)] {
            for flip in [false, true] {
                let mut app = fixture_app();
                let source = Hex::new(0, 3);
                app.click_hex(Some(source));
                let id = app.selected.unwrap();
                app.click_hex(Some(Hex::new(0, 0)));
                app.update(0.6);
                let l = Layout::new(w, h);
                let empty = l.point(source, flip);
                assert_eq!(l.pick(&app.game, empty, flip), None);
                app.selected = None;
                app.click_pointer_for(Side::White, None, l.hex(empty, flip), BoardInput::Mouse);
                assert!(app.selected.is_none());
                let u = app.game.unit(id).unwrap();
                let (q, r) = u.axial();
                let body = l.fractional(q, r, flip);
                app.click_pointer_for(
                    Side::White,
                    l.pick(&app.game, body, flip),
                    l.hex(body, flip),
                    BoardInput::Mouse,
                );
                assert_eq!(app.selected, Some(id));
                app.update(0.6);
                assert_eq!(app.selected, Some(id));
                assert_ne!(app.game.unit(id).unwrap().anchor, source);
            }
        }
    }
    #[test]
    fn landing_times_track_planned_travel_and_freeze_with_pause() {
        let mut app = fixture_app();
        app.click_hex(Some(Hex::new(0, 3)));
        app.click_hex(Some(Hex::new(0, 0)));
        app.update(0.4);
        app.click_hex(Some(Hex::new(1, 2)));
        app.click_hex(Some(Hex::new(1, 1)));
        let read_landings = |app: &App| {
            let mut travel = app.landing_times(Side::White).collect::<Vec<_>>();
            travel.sort_unstable();
            travel
        };
        let before = read_landings(&app);
        assert_eq!(before, [1_200, 3_200]);
        assert_eq!(app.game.power_free(Side::White), 2);
        app.toggle_pause();
        app.update(3.);
        assert_eq!(read_landings(&app), before);
        assert_eq!(app.game.power_free(Side::White), 2);
        app.toggle_pause();
        app.update(1.31);
        assert_eq!(read_landings(&app), [1_900]);
        assert_eq!(app.game.power_free(Side::White), 3);
    }
    #[test]
    fn edge_click_uses_the_hex_and_does_not_redirect_to_an_overlapping_enemy() {
        let marked = Hex::new(0, 1);
        let unmarked = Hex::new(1, 0);
        for (from, to, should_order) in [(unmarked, marked, true), (marked, unmarked, false)] {
            for flip in [false, true] {
                let mut app = fixture_app();
                let mut position = app.game.position.clone();
                let enemy = position.pieces.remove(&Hex::new(2, -3)).unwrap();
                position.pieces.insert(from, enemy);
                app.game = Game::new(position);
                app.game.advance(game::START_DELAY);
                app.click_side(Side::Black, Some(from));
                let enemy_id = app.black_selected.unwrap();
                app.click_side(Side::Black, Some(to));
                app.update(0.4);
                app.click_hex(Some(Hex::new(0, 3)));
                assert!(app.legal.iter().any(|m| m.to == marked));
                assert!(!app.legal.iter().any(|m| m.to == unmarked));

                let l = Layout::new(1000, 640);
                let center = l.point(to, flip);
                let click = center + (l.point(from, flip) - center) * 0.48;
                assert_eq!(app.game.unit(enemy_id).unwrap().tile(), from);
                assert_eq!(l.hex(click, flip), Some(to));
                let hit = l.pick(&app.game, click, flip);
                assert_eq!(hit, Some(enemy_id));
                app.click_pointer_for(Side::White, hit, l.hex(click, flip), BoardInput::Mouse);
                let order = app
                    .game
                    .orders()
                    .into_iter()
                    .find(|o| o.piece.side == Side::White);
                assert_eq!(order.map(|o| o.mv.to), should_order.then_some(marked));
                assert_eq!(app.black_selected, Some(enemy_id));
                if !should_order {
                    assert_eq!(app.notice_kind, NoticeKind::Rejection);
                    assert!(app.notice.contains("Choose a marked destination"));
                }
            }
        }
    }
    #[test]
    fn unmarked_enemy_feedback_depends_on_the_current_selection() {
        let mut app = fixture_app();
        let enemy = Some(Hex::new(2, -3));
        app.click_hex(enemy);
        assert_eq!(app.notice, "Select a White piece first.");

        app.click_hex(Some(Hex::new(0, 3)));
        let selected = app.selected.unwrap();
        app.click_hex(enemy);
        assert_eq!(
            app.notice,
            "White: Unmarked hex. Choose a marked destination."
        );
        assert_eq!(app.selected, Some(selected));
        assert!(app.game.orders().is_empty());

        app.click_hex(Some(Hex::new(0, 0)));
        app.click_hex(enemy);
        assert_eq!(
            app.notice,
            "White: Unmarked hex. Choose a marked destination."
        );
        assert_eq!(app.selected, Some(selected));
        assert!(app.game.unit(selected).unwrap().queued().is_empty());
        assert_eq!(app.game.orders()[0].mv.to, Hex::new(0, 0));
    }
    #[test]
    fn stationary_piece_can_be_selected_by_its_hex_edge_and_never_switches_side_on_miss() {
        let mut app = fixture_app();
        let l = Layout::new(1000, 640);
        let tile = Hex::new(0, 3);
        let click = l.point(tile, false) + Vector2::new(l.radius * 0.84, 0.);
        assert_eq!(l.pick(&app.game, click, false), None);
        assert_eq!(l.hex(click, false), Some(tile));
        app.click_pointer_for(Side::White, None, l.hex(click, false), BoardInput::Mouse);
        let white = app.selected.unwrap();
        assert_eq!(app.game.unit(white).unwrap().anchor, tile);
        app.click_side(Side::Black, Some(Hex::new(2, -3)));
        assert_eq!(app.inspected, Side::Black);
        app.click_pointer_for(Side::White, None, Some(Hex::new(2, -3)), BoardInput::Mouse);
        assert_eq!(app.inspected, Side::Black);
        app.select(Side::Black, None);
        assert!(app.selected_unit(app.inspected).is_none());
        assert_eq!(app.selected, Some(white));
    }
    #[test]
    fn blocked_piece_is_not_ready_even_with_enough_power() {
        let mut app = App::new();
        app.game.advance(game::START_DELAY);
        app.click_hex(Some(Hex::new(0, 5)));
        assert!(app.can_start(Side::White));
        assert!(app.targets(Side::White).is_empty());
        let selected = app.selected_unit(Side::White).unwrap();
        assert_eq!(selected.piece.kind, Kind::King);
        assert_eq!(app.piece_state(selected), "blocked");
        assert!(app.notice.contains("No legal destinations"));
        app.click_hex(Some(Hex::new(0, 0)));
        assert_eq!(app.notice_kind, NoticeKind::Rejection);
        assert!(app.notice.contains("No legal destinations"));
    }
    #[test]
    fn opening_rejection_does_not_outlive_the_countdown() {
        let mut app = App::new();
        app.game.advance(game::START_DELAY - 40);
        app.click_hex(Some(Hex::new(0, 4)));
        app.click_hex(Some(Hex::new(0, 3)));
        assert_eq!(app.notice_kind, NoticeKind::Countdown);
        assert!(app.game.orders().is_empty());
        app.update(0.1);
        assert_eq!(app.notice_kind, NoticeKind::Guidance);
        assert!(app.can_start(Side::White));
        assert!(app.game.orders().is_empty());
    }
    #[test]
    fn capture_beats_same_tick_arrival_and_command_without_resurfacing_after_selection() {
        let mut app = fixture_app();
        let mut position = app.game.position.clone();
        position.pieces.insert(
            Hex::new(0, 2),
            Piece {
                side: Side::Black,
                kind: Kind::Pawn,
            },
        );
        app.game = Game::new(position);
        app.game.advance(game::START_DELAY);
        app.click_hex(Some(Hex::new(0, 3)));
        app.click_hex(Some(Hex::new(0, 2)));
        assert_eq!(app.notice_kind, NoticeKind::Command);
        app.update(1.2);
        assert_eq!(app.notice_kind, NoticeKind::MajorEvent);
        assert!(app.notice.contains("Black Pawn captured"));
        assert!(app.game.moves.last().unwrap().contains("arrived"));
        app.click_hex(Some(Hex::new(1, 2)));
        app.update(0.2);
        assert_eq!(app.notice_kind, NoticeKind::Guidance);
        assert!(
            app.game
                .recent_events()
                .any(|e| e.kind == EventKind::Capture)
        );
    }
    #[test]
    fn overpowering_outranks_a_later_arrival_then_expires_from_feedback() {
        let mut app = fixture_app();
        let mut position = app.game.position.clone();
        let enemy = position.pieces.remove(&Hex::new(2, -3)).unwrap();
        position.pieces.insert(Hex::new(0, 1), enemy);
        position.pieces.get_mut(&Hex::new(0, 3)).unwrap().kind = Kind::Pawn;
        app.game = Game::new(position);
        app.game.advance(game::START_DELAY);
        app.click_hex(Some(Hex::new(0, 3)));
        app.click_hex(Some(Hex::new(0, 2)));
        app.click_side(Side::Black, Some(Hex::new(0, 1)));
        app.click_side(Side::Black, Some(Hex::new(0, 2)));
        app.update(0.2);
        app.click_hex(Some(Hex::new(1, 2)));
        app.click_hex(Some(Hex::new(1, 1)));
        assert_eq!(app.notice_kind, NoticeKind::Command);
        app.update(1.21);
        assert_eq!(app.notice_kind, NoticeKind::MajorEvent);
        let tile = Hex::new(0, 2).label();
        let clash = format!("Black Rook beat White Pawn near {tile}");
        assert_eq!(app.notice, clash);
        assert_eq!(
            app.game.moves,
            [
                clash,
                format!("Black Rook arrived at {tile}"),
                format!("White Pawn arrived at {}", Hex::new(1, 1).label()),
            ],
        );
        assert_eq!(app.game.captured_count(Side::White), 1);
        assert_eq!(app.game.captured_count(Side::Black), 0);
        app.update(2.6);
        assert_eq!(app.notice_kind, NoticeKind::Guidance);
    }
    #[test]
    fn interception_feedback_groups_all_losses_on_one_tick_but_not_across_ticks() {
        for delay in [0., 0.25] {
            let mut app = fixture_app();
            let pieces = [
                (Hex::new(0, 5), Side::White, Kind::King),
                (Hex::new(0, -5), Side::Black, Kind::King),
                (Hex::new(-2, 1), Side::White, Kind::Bishop),
                (Hex::new(-2, -1), Side::Black, Kind::Bishop),
                (Hex::new(2, 1), Side::White, Kind::Rook),
                (Hex::new(2, -1), Side::Black, Kind::Rook),
            ];
            app.game = Game::new(game::Position {
                pieces: pieces
                    .into_iter()
                    .map(|(hex, side, kind)| (hex, Piece { side, kind }))
                    .collect(),
            });
            app.game.advance(game::START_DELAY);
            for q in [-2, 2] {
                app.click_side(Side::White, Some(Hex::new(q, 1)));
                app.click_side(Side::White, Some(Hex::new(q, 0)));
                app.click_side(Side::Black, Some(Hex::new(q, -1)));
                app.click_side(Side::Black, Some(Hex::new(q, 0)));
                if q == -2 {
                    app.update(delay);
                }
            }
            app.update(1.2);
            assert_eq!(app.notice_kind, NoticeKind::MajorEvent);
            assert_eq!(
                app.notice,
                if delay == 0. {
                    "White Bishop, White Rook, Black Bishop, and Black Rook intercepted. All lost."
                } else {
                    "White Rook and Black Rook intercepted. Both lost."
                },
            );
            assert_eq!(app.game.moves.len(), 4);
            for q in [-2, 2] {
                assert_eq!(
                    app.game
                        .moves
                        .iter()
                        .filter(|line| line.ends_with(&Hex::new(q, 0).label()))
                        .count(),
                    2,
                );
            }
        }
    }
    #[test]
    fn demo_points_at_the_desktop_destination_only_before_the_order() {
        let mut app = App::new();
        let desktop = Layout::new(1280, 900);
        let touch = Layout::for_touch(390, 844);
        for frame in 0..=230 {
            demo_step(&mut app, frame);
            app.update(1. / 60.);
            let hover = demo_pointer(&app, desktop, frame);
            assert_eq!(demo_pointer(&app, touch, frame), Vector2::new(-1., -1.));
            if (205..=229).contains(&frame) {
                assert_eq!(desktop.hex(hover, app.flip), Some(Hex::new(0, 3)));
                assert!(app.selected.is_some());
                assert_eq!(app.game.active(Side::White), 0);
            } else {
                assert_eq!(hover, Vector2::new(-1., -1.));
            }
        }
        assert_eq!(app.game.active(Side::White), 1);
    }

    #[test]
    fn demo_new_game_is_followed_by_a_fresh_clash_that_the_rook_survives() {
        let mut app = App::new();
        for frame in 0..1800 {
            demo_step(&mut app, frame);
            app.update(1. / 60.);
            match frame {
                1560 => assert_eq!(app.modal, Modal::NewGame),
                1620 => {
                    assert_eq!(app.modal, Modal::None);
                    assert!(app.game.now() < game::START_DELAY);
                    assert!(app.game.position == game::Position::initial());
                    assert!(app.game.moves.is_empty());
                }
                1650 => {
                    for side in [Side::White, Side::Black] {
                        assert_eq!(app.game.active(side), 1);
                        assert!(app.selected_unit(side).unwrap().marching());
                    }
                }
                1710 => {
                    let rook = app.selected_unit(Side::Black).unwrap();
                    assert_eq!(rook.piece.kind, Kind::Rook);
                    assert!(rook.marching());
                    assert_eq!(rook.waypoints().last(), Some(Hex::new(0, 0)));
                    assert_eq!(app.game.power_free(Side::White), game::POWER_LIMIT);
                    assert_eq!(app.game.power_used(Side::Black), Kind::Rook.power());
                    assert!(app.selected.is_none());
                }
                1734 => {
                    // This is the final combat screenshot in scripts/record-demo.sh.
                    assert_eq!(app.notice_kind, NoticeKind::MajorEvent);
                    assert_eq!(app.notice, "Black Rook beat White Pawn near f6");
                    assert_eq!(app.game.moves.len(), 2);
                    let mut events = app.game.recent_events();
                    let loss = events.next().unwrap();
                    assert_eq!(loss.kind, EventKind::Overpowered(Kind::Rook));
                    assert_eq!(
                        loss.piece,
                        Piece {
                            side: Side::White,
                            kind: Kind::Pawn
                        }
                    );
                    assert!(app.game.now() - loss.at < 1000);
                    let arrival = events.next().unwrap();
                    assert_eq!(arrival.kind, EventKind::Arrival);
                    assert!(events.next().is_none());
                    let rook = app.selected_unit(Side::Black).unwrap();
                    assert_eq!(rook.piece, arrival.piece);
                    assert_eq!(rook.anchor, Hex::new(0, 0));
                    assert!(!rook.marching());
                    assert!(app.selected.is_none());
                }
                _ => {}
            }
        }
    }
    #[test]
    fn escape_only_closes_dialog_until_pressed_again_and_terminal_state_cannot_pause_or_resign() {
        let mut app = fixture_app();
        app.click_hex(Some(Hex::new(0, 3)));
        app.click_side(Side::Black, Some(Hex::new(2, -3)));
        let selections = (app.selected, app.black_selected);
        app.modal = Modal::Help;
        app.escape();
        assert_eq!(app.modal, Modal::None);
        assert_eq!((app.selected, app.black_selected), selections);
        app.escape();
        assert_eq!((app.selected, app.black_selected), (None, None));
        app.toggle_pause();
        app.request_resign(Side::Black);
        confirm(&mut app);
        assert_eq!(app.notice, "White wins! Black resigned.");
        assert!(!app.paused);
        app.toggle_pause();
        app.request_resign(Side::White);
        assert!(!app.paused);
        assert_eq!(app.modal, Modal::None);
        assert_eq!(app.game.outcome, Outcome::Resigned(Side::White));
    }
    #[test]
    fn over_budget_feedback_is_historical_after_landing_and_returning_from_menu() {
        for (side, sign) in [(Side::White, 1), (Side::Black, -1)] {
            let mut app = App::new();
            app.ai = false;
            app.game.advance(game::START_DELAY);
            let h = |q, r| Hex::new(q, r).scale(sign);
            for q in -2..=2 {
                let r = 4.min(4 - q);
                app.click_side(side, Some(h(q, r)));
                app.click_side(side, Some(h(q, r - 1)));
            }
            app.update(1.125);
            assert_eq!(app.game.active(side), 5);
            assert_eq!(app.game.power_free(side), 1);
            app.select(side, None);
            assert!(app.can_start(side));
            app.click_side(side, Some(h(3, 1)));
            assert_eq!(app.selected_unit(side).unwrap().piece.kind, Kind::Pawn);
            assert!(app.can_start(side));
            app.click_side(side, Some(h(-3, 5)));
            let knight = app.selected_unit(side).unwrap();
            assert_eq!(knight.piece.kind, Kind::Knight);
            assert_eq!(app.piece_state(knight), "waiting");
            assert!(app.targets(side).iter().any(|mv| mv.to == h(-5, 5)));
            assert!(!app.can_start(side));
            assert!(!app.can_target(side));
            assert!(app.can_start(side.other()));
            app.click_side(side, Some(h(-5, 5)));
            let rejected = app.notice.clone();
            assert_eq!(app.notice_kind, NoticeKind::Rejection);
            assert_eq!(
                rejected,
                format!("{}: Not enough power. Nothing queued.", side.name())
            );
            assert_eq!(app.game.active(side), 5);
            app.update(0.125);
            assert_eq!(app.game.active(side), 0);
            assert_eq!(app.game.power_free(side), game::POWER_LIMIT);
            app.modal = Modal::Controls;
            let paused_at = app.game.now();
            app.update(5.);
            assert_eq!(app.game.now(), paused_at);
            assert!(!app.can_start(side));
            app.escape();
            assert!(app.can_start(side));
            assert!(app.can_target(side));
            assert_eq!(app.piece_state(app.selected_unit(side).unwrap()), "ready");
            assert_eq!(app.notice, rejected);
            app.update(1.25);
            assert_eq!(app.notice, rejected);
            app.update(0.125);
            assert_ne!(app.notice, rejected);
            assert!(app.notice.contains("arrived"));
            assert_eq!(app.game.active(side), 0); // No rejected command executes later.
        }
    }
    #[test]
    fn winning_capture_overrides_held_rejection_feedback() {
        let mut app = App::new();
        app.ai = false;
        let mut position = game::Position {
            pieces: BTreeMap::new(),
        };
        for (h, side, kind) in [
            (Hex::new(0, 5), Side::White, Kind::King),
            (Hex::new(0, -5), Side::Black, Kind::King),
            (Hex::new(0, -4), Side::White, Kind::Queen),
        ] {
            position.pieces.insert(h, Piece { side, kind });
        }
        app.game = Game::new(position);
        app.game.advance(game::START_DELAY);
        app.click_hex(Some(Hex::new(0, -4)));
        app.click_hex(Some(Hex::new(0, -5)));
        app.click_hex(Some(Hex::new(-4, 4)));
        assert_eq!(app.notice_kind, NoticeKind::Rejection);
        app.update(1.2);
        assert_eq!(app.game.outcome, Outcome::KingCaptured(Side::White));
        assert_eq!(app.notice_kind, NoticeKind::Outcome);
        assert_eq!(app.notice, "White wins! Enemy king captured.");
        assert!(app.command.is_none());
        let terminal = app.notice.clone();
        app.update(2.);
        assert_eq!(app.notice, terminal);
    }
    #[test]
    fn promotion_feedback_shows_the_committed_choice_not_a_changed_preset() {
        let mut app = App::new();
        app.ai = false;
        let pieces = [
            (
                Hex::new(0, 5),
                Piece {
                    side: Side::White,
                    kind: Kind::King,
                },
            ),
            (
                Hex::new(0, -5),
                Piece {
                    side: Side::Black,
                    kind: Kind::King,
                },
            ),
            (
                Hex::new(-2, -2),
                Piece {
                    side: Side::White,
                    kind: Kind::Pawn,
                },
            ),
        ]
        .into_iter()
        .collect();
        app.game = Game::new(game::Position { pieces });
        app.game.advance(game::START_DELAY);
        app.promotion[0] = Kind::Knight;
        app.game.set_promotion(Side::White, Kind::Knight);
        app.click_hex(Some(Hex::new(-2, -2)));
        app.click_hex(Some(Hex::new(-2, -3)));
        let pawn = app.selected.unwrap();
        app.promotion[0] = Kind::Queen;
        app.game.set_promotion(Side::White, Kind::Queen);
        assert!(
            app.travel_hint(app.game.unit(pawn).unwrap())
                .unwrap()
                .ends_with("promotes to Knight")
        );
        app.update(1.2);
        assert_eq!(app.game.unit(pawn).unwrap().piece.kind, Kind::Knight);
        assert_eq!(app.notice_kind, NoticeKind::MajorEvent);
        assert!(app.notice.contains("promoted to Knight"));
    }
    #[test]
    fn illegal_follow_up_feedback_keeps_selection_and_the_committed_move() {
        let mut app = fixture_app();
        let source = Hex::new(0, 3);
        app.click_hex(Some(source));
        let id = app.selected.unwrap();
        let target = Hex::new(0, 0);
        app.click_hex(Some(target));
        app.update(3.59);
        app.click_pointer_for(Side::White, None, Some(Hex::new(-2, 3)), BoardInput::Mouse);
        let rejected = app.notice.clone();
        assert_eq!(
            rejected,
            "White: Unmarked hex. Choose a marked destination."
        );
        assert_eq!(app.game.orders()[0].mv.to, target);
        assert_eq!(app.selected, Some(id));
        app.update(0.02);
        let unit = app.selected_unit(Side::White).unwrap();
        assert_eq!(unit.anchor, target);
        assert_eq!(app.piece_state(unit), "ready");
        assert_eq!(app.notice, rejected);
        app.update(1.5);
        assert_eq!(app.notice_kind, NoticeKind::Arrival);
        assert!(app.game.orders().is_empty());
    }
    #[test]
    fn mover_can_append_at_full_budget_without_changing_its_order_or_eta() {
        let mut app = fixture_app();
        let mut position = app.game.position.clone();
        position.pieces.get_mut(&Hex::new(1, 2)).unwrap().kind = Kind::Rook;
        app.game = Game::new(position);
        app.game.advance(game::START_DELAY);
        let rook = Hex::new(0, 3);
        let landing = Hex::new(0, 0);
        let first = Hex::new(0, -1);
        let second = Hex::new(0, -2);
        app.click_hex(Some(rook));
        let id = app.selected.unwrap();
        app.click_hex(Some(landing));
        app.update(3.);
        app.click_hex(Some(Hex::new(1, 2)));
        app.click_hex(Some(Hex::new(1, 1)));
        app.click_hex(Some(rook)); // Vacated origin cannot select the rook.
        assert_ne!(app.selected, Some(id));
        let l = Layout::new(1280, 900);
        let unit = app.game.unit(id).unwrap();
        let (q, r) = unit.axial();
        app.click_at(l, l.fractional(q, r, false));
        let committed = app.game.unit(id).unwrap().waypoints().collect::<Vec<_>>();
        let eta = app.travel_hint(app.game.unit(id).unwrap());
        let landings = app.landing_times(Side::White).collect::<Vec<_>>();

        assert_eq!(app.selected, Some(id));
        assert_eq!(app.game.power_free(Side::White), 0);
        assert!(!app.can_start(Side::White));
        assert!(app.can_target(Side::White));
        assert!(
            app.targets(Side::White)
                .iter()
                .any(|mv| mv.from == landing && mv.to == first)
        );
        app.click_at(l, l.point(first, false));
        assert!(
            app.targets(Side::White)
                .iter()
                .any(|mv| mv.from == first && mv.to == second)
        );
        app.click_at(l, l.point(second, false));
        assert!(app.targets(Side::White).is_empty());
        assert!(!app.can_target(Side::White));
        app.click_at(l, l.point(Hex::new(0, -3), false));
        assert_eq!(app.notice, "White: Queue full. Remove a queued move first.");
        let unit = app.game.unit(id).unwrap();
        assert_eq!(
            unit.queued().iter().map(|mv| mv.to).collect::<Vec<_>>(),
            [first, second]
        );
        assert_eq!(unit.waypoints().collect::<Vec<_>>(), committed);
        assert_eq!(app.travel_hint(unit), eta);
        assert_eq!(app.landing_times(Side::White).collect::<Vec<_>>(), landings);
        assert_eq!(app.game.power_free(Side::White), 0);
        assert_eq!(app.piece_state(unit), "committed");

        app.update(0.61);
        let unit = app.game.unit(id).unwrap();
        assert_eq!(unit.anchor, landing);
        assert_eq!(unit.waypoints().last(), Some(first));
        assert_eq!(unit.queued()[0].to, second);
        assert_eq!(app.selected, Some(id));
        assert_eq!(app.game.active(Side::White), 2);
        assert_eq!(app.game.power_free(Side::White), 0);
        assert!(!app.can_start(Side::White));
        assert!(app.can_target(Side::White));
    }

    #[test]
    fn desktop_right_click_edits_white_queue_and_otherwise_deselects() {
        let mut app = fixture_app();
        let l = Layout::new(1280, 900);
        let landing = Hex::new(0, 0);
        let first = Hex::new(0, -1);
        let second = Hex::new(0, -2);
        for tile in [Hex::new(0, 3), landing, first, second] {
            app.click_at(l, l.point(tile, false));
        }
        let id = app.selected.unwrap();
        app.right_click_at(l, Vector2::new(30., 30.));
        assert_eq!(app.selected, Some(id));
        assert_eq!(app.game.unit(id).unwrap().queued().len(), 2);
        app.right_click_at(l, l.point(second, false));
        assert_eq!(app.selected, Some(id));
        assert_eq!(app.game.unit(id).unwrap().queued()[0].to, first);
        assert_eq!(app.game.unit(id).unwrap().queued().len(), 1);
        app.click_at(l, l.point(second, false));
        app.right_click_at(l, l.point(first, false));
        assert!(app.game.unit(id).unwrap().queued().is_empty());
        app.click_at(l, l.point(first, false));
        app.right_click_at(l, l.point(landing, false));
        assert_eq!(app.selected, None);
        let rook = app.game.unit(id).unwrap();
        assert_eq!(rook.queued()[0].to, first);
        assert_eq!(rook.waypoints().last(), Some(landing));
    }

    #[test]
    fn touch_double_taps_do_not_undo_or_readd_orders() {
        let l = Layout::for_touch(390, 844);
        for (side, source, landing, first, second) in [
            (
                Side::White,
                Hex::new(0, 3),
                Hex::new(0, 0),
                Hex::new(0, -1),
                Hex::new(0, -2),
            ),
            (
                Side::Black,
                Hex::new(2, -3),
                Hex::new(2, 0),
                Hex::new(2, 1),
                Hex::new(2, 2),
            ),
        ] {
            let mut app = fixture_app();
            app.touch_side = side;
            let tap = |tile| {
                let point = l.point(tile, false);
                (point, point)
            };
            mobile::process_taps(
                &mut app,
                l,
                &[
                    tap(source),
                    tap(landing),
                    tap(landing),
                    tap(first),
                    tap(first),
                ],
            );
            let id = app.selected_unit(side).unwrap().id;
            assert_eq!(app.game.unit(id).unwrap().queued().len(), 1);
            assert_eq!(app.game.unit(id).unwrap().queued()[0].to, first);
            app.update(0.125);
            mobile::process_taps(&mut app, l, &[tap(first), tap(second)]);
            assert_eq!(app.game.unit(id).unwrap().queued().len(), 2);
            mobile::process_taps(&mut app, l, &[tap(first), tap(first)]);
            assert_eq!(app.selected_unit(side).unwrap().id, id);
            assert!(app.game.unit(id).unwrap().queued().is_empty());
            assert_eq!(app.game.unit(id).unwrap().waypoints().last(), Some(landing));
        }
    }

    #[test]
    fn space_and_backspace_edit_only_their_own_side_even_at_full_budget() {
        let mut app = fixture_app();
        let mut position = app.game.position.clone();
        for (side, r) in [(Side::White, 2), (Side::Black, -2)] {
            position.pieces.insert(
                Hex::new(-3, r),
                Piece {
                    side,
                    kind: Kind::Rook,
                },
            );
        }
        app.game = Game::new(position);
        app.game.advance(game::START_DELAY);
        for (side, sign) in [(Side::White, 1), (Side::Black, -1)] {
            app.click_side(side, Some(Hex::new(-3, 2 * sign)));
            app.click_side(side, Some(Hex::new(-3, sign)));
            assert_eq!(app.game.power_used(side), 3);
        }
        let white_first = Hex::new(0, -1);
        let black_first = Hex::new(2, 1);
        let black_second = Hex::new(2, 2);
        for tile in [Hex::new(0, 3), Hex::new(0, 0), white_first] {
            app.click_hex(Some(tile));
        }
        for tile in [
            Hex::new(2, -3),
            Hex::new(2, 0),
            black_first,
            black_second,
            black_first,
        ] {
            app.click_side(Side::Black, Some(tile));
        }
        let white = app.selected.unwrap();
        let black = app.black_selected.unwrap();
        assert_eq!(app.game.power_free(Side::White), 0);
        assert_eq!(app.game.power_free(Side::Black), 0);
        assert!(app.game.unit(black).unwrap().queued().is_empty());
        for tile in [black_first, black_second] {
            app.click_side(Side::Black, Some(tile));
        }
        app.inspected = Side::White;
        app.backspace();
        assert_eq!(app.game.unit(black).unwrap().queued().len(), 1);
        assert_eq!(app.game.unit(black).unwrap().queued()[0].to, black_first);
        assert_eq!(app.game.unit(white).unwrap().queued()[0].to, white_first);
        app.backspace();
        assert_eq!(app.black_selected, Some(black));
        app.backspace();
        assert_eq!(app.black_selected, None);
        assert_eq!(app.selected, Some(white));

        app.ai = true;
        app.backspace();
        assert!(app.game.unit(white).unwrap().queued().is_empty());
        assert_eq!(app.selected, Some(white));
    }

    fn occupied_queues(occupant_side: Side) -> (App, Hex) {
        let mut app = fixture_app();
        let mut position = app.game.position.clone();
        let blocked = Hex::new(1, 0);
        let pawn_start = blocked.add(occupant_side.other().forward());
        position.pieces.remove(&Hex::new(1, 2));
        position.pieces.insert(
            pawn_start,
            Piece {
                side: occupant_side,
                kind: Kind::Pawn,
            },
        );
        app.game = Game::new(position);
        app.game.advance(game::START_DELAY);
        for (side, q, r, second_q) in [(Side::White, 0, 3, 2), (Side::Black, 2, -3, 0)] {
            for tile in [
                Hex::new(q, r),
                Hex::new(q, 0),
                blocked,
                Hex::new(second_q, 0),
            ] {
                app.click_side(side, Some(tile));
            }
            assert_eq!(app.selected_unit(side).unwrap().queued().len(), 2);
        }
        let mover = app.selected_unit(occupant_side).unwrap().id;
        app.click_side(occupant_side, Some(pawn_start));
        app.click_side(occupant_side, Some(blocked));
        app.update(1.25);
        assert_eq!(
            app.stationary_at(blocked).unwrap().piece.side,
            occupant_side
        );
        app.select(occupant_side, Some(mover));
        (app, blocked)
    }

    #[test]
    fn touch_badge_trims_occupied_queue_for_controlling_side_only() {
        let l = Layout::for_touch(390, 844);
        for side in [Side::White, Side::Black] {
            let (mut app, blocked) = occupied_queues(side);
            app.touch_side = side;
            let mover = app.selected_unit(side).unwrap().id;
            let (badge, _) = board::queue_badge(l, app.flip, side, blocked);
            // No sprite hit at the number; the friendly piece is the tile fallback.
            assert_eq!(l.pick(&app.game, badge, app.flip), None);
            let other_hex = l.point(blocked.add(side.forward()), app.flip);
            mobile::process_taps(&mut app, l, &[(other_hex, badge)]);
            assert_eq!(app.selected_unit(side).unwrap().id, mover);
            assert_eq!(app.selected_unit(side).unwrap().queued().len(), 2);

            mobile::process_taps(&mut app, l, &[(badge, badge)]);
            assert_eq!(app.selected_unit(side).unwrap().id, mover);
            assert!(app.selected_unit(side).unwrap().queued().is_empty());
            assert_eq!(app.selected_unit(side.other()).unwrap().queued().len(), 2);

            mobile::process_taps(&mut app, l, &[(badge, badge)]);
            assert_eq!(app.selected_unit(side).unwrap().id, mover);
        }
    }

    #[test]
    fn black_space_trims_occupied_queue_before_selecting_occupant() {
        let (mut app, blocked) = occupied_queues(Side::Black);
        let mover = app.black_selected.unwrap();
        let pawn = app.stationary_at(blocked).unwrap().id;
        app.inspected = Side::White;

        app.click_side(Side::Black, Some(blocked));
        assert_eq!(app.black_selected, Some(mover));
        assert!(app.game.unit(mover).unwrap().queued().is_empty());
        assert_eq!(app.selected_unit(Side::White).unwrap().queued().len(), 2);

        app.backspace();
        app.click_side(Side::Black, Some(blocked));
        assert_eq!(app.black_selected, Some(pawn));
    }

    #[test]
    fn queue_edits_are_frozen_by_pause_focus_menu_and_game_over() {
        let mut app = fixture_app();
        app.ai = true;
        let l = Layout::new(1280, 900);
        let tap = Layout::for_touch(390, 844);
        let first = Hex::new(0, -1);
        let second = Hex::new(0, -2);
        for tile in [Hex::new(0, 3), Hex::new(0, 0), first] {
            app.click_at(l, l.point(tile, false));
        }
        let id = app.selected.unwrap();
        for mode in 0..4 {
            app.paused = mode == 0;
            app.focus_paused = mode == 1;
            app.modal = if mode == 2 { Modal::Help } else { Modal::None };
            // Preserve a selected unit while simulating the UI's terminal gate.
            if mode == 3 {
                app.game.outcome = Outcome::Resigned(Side::White);
            }
            assert!(!app.can_target(Side::White));
            app.click_at(l, l.point(second, false));
            app.right_click_at(l, l.point(first, false));
            app.click_at(tap, board::queue_badge(tap, app.flip, Side::White, first).0);
            app.backspace();
            assert_eq!(app.selected, Some(id));
            assert_eq!(app.game.unit(id).unwrap().queued().len(), 1);
            assert_eq!(app.game.unit(id).unwrap().queued()[0].to, first);
        }
    }

    #[test]
    fn friendly_piece_on_queued_tile_remains_selectable_and_failed_plan_is_reported() {
        let mut app = fixture_app();
        let mut position = app.game.position.clone();
        let pawn = position.pieces.remove(&Hex::new(1, 2)).unwrap();
        position.pieces.insert(Hex::new(1, 1), pawn);
        app.game = Game::new(position);
        app.game.advance(game::START_DELAY);
        let rook_start = Hex::new(0, 3);
        let landing = Hex::new(0, 0);
        let blocked = Hex::new(1, 0);
        app.click_hex(Some(rook_start));
        let rook = app.selected.unwrap();
        for tile in [landing, blocked, Hex::new(2, 0)] {
            app.click_hex(Some(tile));
        }
        assert_eq!(app.game.unit(rook).unwrap().queued().len(), 2);
        app.click_hex(Some(Hex::new(1, 1)));
        let pawn = app.selected.unwrap();
        app.click_hex(Some(blocked));
        app.update(1.25);

        let l = Layout::for_touch(390, 844);
        let unit = app.game.unit(rook).unwrap();
        let (q, r) = unit.axial();
        app.click_at(l, l.fractional(q, r, false));
        assert_eq!(app.selected, Some(rook));
        app.click_at(l, l.point(blocked, false));
        assert_eq!(app.selected, Some(pawn));
        assert_eq!(app.game.unit(rook).unwrap().queued().len(), 2);

        app.update(2.4);
        assert_eq!(app.notice_kind, NoticeKind::Rejection);
        assert_eq!(
            app.notice,
            format!(
                "White: Queued move to {} failed. Plan cleared.",
                blocked.label()
            )
        );
        let unit = app.game.unit(rook).unwrap();
        assert!(unit.queued().is_empty());
        assert_eq!(unit.anchor, landing);
        assert!(!unit.marching());
        assert!(app.game.take_queue_failure().is_none());
    }

    #[test]
    fn promotion_can_clear_a_queue_that_no_longer_fits_the_power_budget() {
        let mut app = App::new();
        app.ai = false;
        let pawn = Hex::new(0, -4);
        let promotion = Hex::new(0, -5);
        let first = Hex::new(0, -3);
        app.game = Game::new(game::Position {
            pieces: [
                (Hex::new(0, 5), Side::White, Kind::King),
                (Hex::new(4, -5), Side::Black, Kind::King),
                (Hex::new(2, 1), Side::White, Kind::Rook),
                (pawn, Side::White, Kind::Pawn),
            ]
            .into_iter()
            .map(|(h, side, kind)| (h, Piece { side, kind }))
            .collect(),
        });
        app.game.advance(game::START_DELAY);
        for tile in [
            Hex::new(2, 1),
            Hex::new(2, -2),
            pawn,
            promotion,
            first,
            pawn,
        ] {
            app.click_hex(Some(tile));
        }
        assert_eq!(app.game.power_used(Side::White), 4);
        assert_eq!(app.selected_unit(Side::White).unwrap().queued().len(), 2);

        app.update(1.21);
        let queen = app.selected_unit(Side::White).unwrap();
        assert_eq!(queen.piece.kind, Kind::Queen);
        assert_eq!(queen.anchor, promotion);
        assert!(queen.queued().is_empty());
        assert_eq!(app.game.power_free(Side::White), 3);
        assert_eq!(app.piece_state(queen), "waiting");
        assert!(!app.can_target(Side::White));
        assert_eq!(app.notice_kind, NoticeKind::Rejection);
        assert_eq!(
            app.notice,
            format!(
                "White: Queued move to {} failed. Plan cleared.",
                first.label()
            )
        );
        assert!(app.game.take_queue_failure().is_none());

        app.update(2.5);
        assert!(app.game.orders().is_empty());
        assert_eq!(app.selected_unit(Side::White).unwrap().anchor, promotion);
        assert!(app.can_start(Side::White));
    }

    #[test]
    fn easy_cpu_gives_time_to_think_and_level_changes_preserve_the_game() {
        let mut app = App::new();
        app.game.advance(game::START_DELAY);
        app.update(2.39);
        assert_eq!(app.game.active(Side::Black), 0);
        app.update(0.02);
        assert_eq!(app.game.active(Side::Black), 1);
        let order = app.game.orders()[0];
        let now = app.game.now();
        app.cycle_cpu();
        assert_eq!(app.cpu_level, CpuLevel::Normal);
        assert_eq!(app.game.now(), now);
        assert_eq!(app.game.orders()[0].mv, order.mv);
        assert_eq!(app.ai_wait, 0.);
        app.paused = true;
        app.update(10.);
        assert_eq!(app.game.now(), now);
        assert_eq!(app.ai_wait, 0.);
        app.reset();
        assert_eq!(app.cpu_level, CpuLevel::Normal);
        assert_eq!(app.game.now(), 0);
    }
    #[test]
    fn focus_pause_and_bot_respect_the_power_budget() {
        for level in [CpuLevel::Easy, CpuLevel::Normal, CpuLevel::Hard] {
            let mut app = App::new();
            app.cpu_level = level;
            app.focus_paused = true;
            app.update(10.);
            assert_eq!(app.game.now(), 0);
            app.focus_paused = false;
            for _ in 0..450 {
                app.update(0.02);
                assert!(app.game.power_used(Side::Black) <= game::POWER_LIMIT);
                if level == CpuLevel::Easy {
                    assert!(app.game.active(Side::Black) <= 1);
                }
            }
            assert!(!app.game.moves.is_empty(), "{level:?}");
        }
    }
}
