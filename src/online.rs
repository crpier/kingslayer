//! Browser match reconciliation. A snapshot is the only source of resolved play;
//! pending orders and extrapolated motion are distinct, disposable projections.
use crate::game::{Game, Hex, Kind, Move, Outcome, Rejection, START_DELAY, Side, online::Snapshot};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::VecDeque;

// The room broadcasts at 400 ms intervals. Leave headroom for delivery jitter
// without running a dead connection's clock indefinitely.
const MAX_PREDICTION_MS: u64 = 650;
const MAX_BUFFERED: usize = 16;

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub(super) enum Message {
    State(State),
    Block { blocked: bool },
    Offline,
    Error { message: String },
}

#[derive(Deserialize)]
pub(super) struct State {
    pub v: u32,
    pub room: String,
    pub side: Side,
    pub round: u64,
    pub phase: Phase,
    pub forfeit: Option<Side>,
    pub ack: u64,
    pub view: Value,
    pub blocked: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Phase {
    Lobby,
    Playing,
    Paused,
    Reconnecting,
    Finished,
}

#[derive(Serialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub(super) enum Order {
    Move {
        id: u64,
        mv: Move,
    },
    Queue {
        id: u64,
        mv: Move,
    },
    Trim {
        id: u64,
        from: usize,
        expected: Vec<Move>,
    },
}

impl Order {
    pub fn play(game: &Game, id: u64, mut mv: Move, preset: Kind) -> Option<Self> {
        let unit = game.unit(id)?;
        let piece = if unit.marching() {
            unit.planned_piece()
        } else {
            unit.piece
        };
        if piece.kind == Kind::Pawn && !mv.to.add(piece.side.forward()).on_board() {
            mv.promotion = Some(preset);
        }
        if unit.marching() {
            Some(Self::Queue { id, mv })
        } else {
            Some(Self::Move { id, mv })
        }
    }

    fn apply(&self, game: &mut Game, side: Side) -> Result<(), Rejection> {
        let id = match self {
            Self::Move { id, .. } | Self::Queue { id, .. } | Self::Trim { id, .. } => *id,
        };
        if game.outcome != Outcome::Playing {
            return Err(Rejection::Finished);
        }
        if game.now() < START_DELAY {
            return Err(Rejection::Countdown);
        }
        let unit = game
            .unit(id)
            .filter(|unit| unit.piece.side == side)
            .ok_or(Rejection::Illegal)?;
        match self {
            Self::Move { mv, .. } => game.submit(id, *mv),
            Self::Queue { mv, .. } => game.enqueue(id, *mv),
            Self::Trim { from, expected, .. } => {
                // The user selected this suffix of this exact queue. Never
                // reinterpret an old badge/index after a landing or rejection.
                if unit.queued() == expected && game.truncate_queue(id, *from) {
                    Ok(())
                } else {
                    Err(Rejection::Illegal)
                }
            }
        }
    }
}

pub(super) struct Match {
    room: String,
    pub side: Side,
    round: u64,
    pub phase: Phase,
    forfeit: Option<Side>,
    ack: u64,
    // A validated in-memory copy avoids walking a JSON tree on animation frames.
    authority: Snapshot,
    confirmed_at: u64,
    // Last authoritative game plus in-flight and buffered commands, WITHOUT
    // running time. Prediction must not free power, consume a queue entry, or
    // otherwise invent a server-side precondition for an outgoing command.
    orders: Game,
    in_flight: Option<(u64, Order)>,
    buffered: VecDeque<Order>,
    shown_at: u64,
    limit: u64,
    last_failure: Option<(u64, Side, Hex)>,
}

impl Match {
    pub fn new(state: State, game: Game) -> Self {
        let now = game.now();
        let mut online = Self {
            room: state.room,
            side: state.side,
            round: state.round,
            phase: state.phase,
            forfeit: state.forfeit,
            ack: state.ack,
            authority: Snapshot::capture(&game),
            confirmed_at: now,
            orders: game,
            in_flight: None,
            buffered: VecDeque::new(),
            shown_at: now,
            limit: now,
            last_failure: None,
        };
        online.reset_prediction_limit();
        online
    }

    pub fn same_seat(&self, state: &State) -> bool {
        self.room == state.room && self.side == state.side
    }

    pub fn same_round(&self, state: &State) -> bool {
        self.same_seat(state) && self.round == state.round
    }

    pub fn stale(&self, state: &State, game: &Game) -> bool {
        self.same_seat(state)
            && (state.round < self.round
                || (self.same_round(state) && game.now() < self.confirmed_at))
    }

    /// Apply a full view and acknowledge orders for *this* socket only.
    /// Returns whether any unsent orders no longer describe the current board.
    pub fn reconcile(&mut self, state: State, game: Game) -> bool {
        if state.ack < self.ack || state.blocked || state.phase != Phase::Playing {
            self.in_flight = None;
            self.buffered.clear();
        } else if self
            .in_flight
            .as_ref()
            .is_some_and(|(seq, _)| *seq <= state.ack)
        {
            self.in_flight = None;
        }
        self.ack = state.ack;
        self.phase = state.phase;
        self.forfeit = state.forfeit;
        self.authority = Snapshot::capture(&game);
        self.confirmed_at = game.now();
        self.orders = game;
        self.reset_prediction_limit();
        self.rebase()
    }

    fn authoritative_game(&self) -> Game {
        self.authority
            .clone()
            .restore()
            .expect("previously decoded online view")
    }

    pub fn is_disconnect_forfeit(&self, loser: Side) -> bool {
        self.phase == Phase::Finished && self.forfeit == Some(loser)
    }

    pub fn orders(&self) -> &Game {
        &self.orders
    }

    pub fn interrupt(&mut self) {
        let had_orders = self.in_flight.take().is_some() || !self.buffered.is_empty();
        if had_orders {
            self.buffered.clear();
            self.orders = self.authoritative_game();
        }
    }

    fn rebase(&mut self) -> bool {
        // A state may report newer opponent activity before acknowledging a local
        // command. Keep its sequence, but don't display an order that no longer fits.
        if let Some((_, order)) = &self.in_flight {
            let _ = order.apply(&mut self.orders, self.side);
        }
        let before = self.buffered.len();
        self.buffered
            .retain(|order| order.apply(&mut self.orders, self.side).is_ok());
        before != self.buffered.len()
    }

    pub fn buffer(&mut self, order: Order) -> Result<(), Rejection> {
        if self.buffered.len() >= MAX_BUFFERED {
            return Err(Rejection::Full);
        }
        order.apply(&mut self.orders, self.side)?;
        self.buffered.push_back(order);
        Ok(())
    }

    /// Send only the head of the intent buffer. Follow-ups are responsive on
    /// screen, but dependent commands wait for their predecessor's actual ack.
    /// No command is re-sent on a new socket or round.
    #[cfg_attr(not(target_os = "emscripten"), allow(dead_code))]
    pub fn flush(&mut self, send: impl FnOnce(&Order) -> Option<u64>) -> bool {
        if self.phase != Phase::Playing || self.in_flight.is_some() {
            return true;
        }
        if let Some(order) = self.buffered.pop_front() {
            if let Some(seq) = send(&order).filter(|&seq| seq > self.ack) {
                self.in_flight = Some((seq, order));
            } else {
                self.buffered.clear();
                self.orders = self.authoritative_game();
                return false;
            }
        }
        true
    }

    pub fn take_queue_failure(&mut self) -> Option<(Side, Hex)> {
        let key @ (_, side, hex) = self.orders.take_timed_queue_failure()?;
        if self.last_failure == Some(key) {
            return None;
        }
        self.last_failure = Some(key);
        Some((side, hex))
    }

    fn reset_prediction_limit(&mut self) {
        self.limit = if self.phase == Phase::Playing {
            let limit = self.confirmed_at.saturating_add(MAX_PREDICTION_MS);
            if self.confirmed_at < START_DELAY {
                limit.min(START_DELAY - 1)
            } else {
                limit
            }
        } else {
            self.confirmed_at
        };
        self.shown_at = self.shown_at.clamp(self.confirmed_at, self.limit);
    }

    /// Build a display frame. The clock keeps its previous head across advancing
    /// snapshots, re-simulating from the snapshot to that same time rather than
    /// playing the same bit of a route repeatedly after every packet.
    pub fn project(&mut self, elapsed: u64) -> Game {
        let desired = self.shown_at.saturating_add(elapsed).min(self.limit);
        let mut game = self.authoritative_game();
        if desired > self.confirmed_at {
            let events = game.moves.len();
            let unresolved = |candidate: &Game| {
                candidate.outcome == Outcome::Playing && candidate.moves.len() == events
            };
            game.advance(desired - self.confirmed_at);
            if !unresolved(&game) {
                // Motion is predictable, resolved play isn't (the opponent may
                // have a hidden follow-up, or move a threatened king). Stop just
                // before the first arrival/combat/promotion/draw until confirmed.
                game = self.authoritative_game();
                let (mut safe, mut unsafe_at) = (self.confirmed_at, desired);
                while unsafe_at - safe > 1 {
                    let mid = safe + (unsafe_at - safe) / 2;
                    let mut candidate = self.authoritative_game();
                    candidate.advance(mid - self.confirmed_at);
                    if unresolved(&candidate) {
                        game = candidate;
                        safe = mid;
                    } else {
                        unsafe_at = mid;
                    }
                }
                self.limit = safe;
            }
        }
        self.shown_at = game.now();
        // Apply pending commands AFTER motion prediction. Optimistic routes and
        // queue badges appear instantly, but a pending start cannot run ahead of
        // its true start time and jump backward upon acknowledgment.
        if let Some((_, order)) = &self.in_flight {
            let _ = order.apply(&mut game, self.side);
        }
        for order in &self.buffered {
            let _ = order.apply(&mut game, self.side);
        }
        game
    }

    pub fn needs_projection(&self, elapsed: u64) -> bool {
        elapsed > 0 && self.shown_at < self.limit
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        App, BoardInput, Layout, Modal, confirm,
        game::{Piece, Position},
    };
    use serde_json::json;

    fn started() -> Game {
        let mut game = Game::default();
        game.advance(START_DELAY);
        game
    }

    fn state(game: &Game, side: Side, ack: u64, round: u64, phase: Phase) -> State {
        State {
            v: 1,
            room: "0123456789abcdef0123456789abcdef".into(),
            side,
            round,
            phase,
            forfeit: None,
            ack,
            blocked: false,
            view: serde_json::to_value(Snapshot::capture(game).private_view(side)).unwrap(),
        }
    }

    fn install(online: &mut Match, game: &Game, ack: u64, phase: Phase) -> bool {
        let state = state(game, online.side, ack, online.round, phase);
        let game = Game::from_view(state.view.clone()).unwrap();
        online.reconcile(state, game)
    }

    fn matching(game: &Game, side: Side) -> Match {
        let state = state(game, side, 0, 1, Phase::Playing);
        let game = Game::from_view(state.view.clone()).unwrap();
        Match::new(state, game)
    }

    fn mv(from: i32, to: i32) -> Move {
        Move {
            from: Hex::new(0, from),
            to: Hex::new(0, to),
            promotion: None,
        }
    }

    fn at(game: &Game, hex: Hex) -> u64 {
        game.units().iter().find(|u| u.anchor == hex).unwrap().id
    }

    #[test]
    fn extrapolates_but_does_not_replay_the_same_motion_after_each_snapshot() {
        let mut server = started();
        let order = mv(4, 3);
        let id = at(&server, order.from);
        server.submit(id, order).unwrap();
        let mut online = matching(&server, Side::White);
        let first = online.project(70);
        assert_ne!(
            first.unit(id).unwrap().axial(),
            server.unit(id).unwrap().axial()
        );
        server.advance(40);
        install(&mut online, &server, 0, Phase::Playing);
        let next = online.project(0);
        assert_eq!(next.now(), first.now());
        assert_eq!(
            next.unit(id).unwrap().axial(),
            first.unit(id).unwrap().axial()
        );
        assert_eq!(
            online.project(30_000).now(),
            server.now() + MAX_PREDICTION_MS
        );
        assert!(!online.needs_projection(20));
        // A stopped phase selects the exact server clock, even after lookahead.
        for phase in [Phase::Paused, Phase::Reconnecting] {
            install(&mut online, &server, 0, phase);
            let stopped = online.project(1000);
            assert_eq!(stopped.now(), server.now());
            assert_eq!(
                stopped.unit(id).unwrap().axial(),
                server.unit(id).unwrap().axial()
            );
        }
        install(&mut online, &server, 0, Phase::Playing);
        assert_eq!(online.project(40).now(), server.now() + 40);
    }

    #[test]
    fn committed_motion_stays_continuous_across_400ms_snapshot_gaps() {
        let mut server = started();
        let first = mv(4, 3);
        let id = at(&server, first.from);
        server.submit(id, first).unwrap();
        let mut online = matching(&server, Side::White);
        let mut last_r = 4.;
        // Step across two snapshot arrivals. Deliver each a frame behind the
        // client's visual head, as happens with a real network and RAF timing.
        for _ in 0..2 {
            for _ in 0..10 {
                let shown = online.project(40);
                let (_, r) = shown.unit(id).unwrap().axial();
                assert!(r < last_r, "the mover stalled between room snapshots");
                last_r = r;
            }
            let ahead = online.project(20);
            last_r = ahead.unit(id).unwrap().axial().1;
            server.advance(400);
            install(&mut online, &server, 0, Phase::Playing);
            let corrected = online.project(0);
            assert_eq!(corrected.now(), ahead.now());
            assert_eq!(
                corrected.unit(id).unwrap().axial().1,
                last_r,
                "packet rewound a committed move"
            );
        }
        assert_eq!(online.project(20).now(), START_DELAY + 860);
    }

    #[test]
    fn countdown_does_not_unlock_until_an_authoritative_view() {
        let mut server = Game::default();
        server.advance(START_DELAY - 100);
        let mut online = matching(&server, Side::White);
        let id = at(&server, Hex::new(0, 4));
        let first = mv(4, 3);
        assert_eq!(online.project(600).now(), START_DELAY - 1);
        assert_eq!(
            online.buffer(Order::Move { id, mv: first }),
            Err(Rejection::Countdown)
        );
        server.advance(100);
        install(&mut online, &server, 0, Phase::Playing);
        assert!(online.buffer(Order::Move { id, mv: first }).is_ok());
    }

    #[test]
    fn a_predicted_capture_never_hides_a_king_or_shows_a_result() {
        let mut server = Game::new(Position {
            pieces: [
                (
                    Hex::new(-5, 5),
                    Piece {
                        side: Side::White,
                        kind: Kind::King,
                    },
                ),
                (
                    Hex::new(0, 2),
                    Piece {
                        side: Side::White,
                        kind: Kind::Rook,
                    },
                ),
                (
                    Hex::new(0, 1),
                    Piece {
                        side: Side::Black,
                        kind: Kind::King,
                    },
                ),
            ]
            .into(),
        });
        server.advance(START_DELAY);
        let mover = at(&server, Hex::new(0, 2));
        let king = at(&server, Hex::new(0, 1));
        server.submit(mover, mv(2, 1)).unwrap();
        server.advance(1140);
        let mut online = matching(&server, Side::White);
        let predicted = online.project(MAX_PREDICTION_MS);
        assert!(predicted.now() > server.now());
        assert_eq!(predicted.outcome, Outcome::Playing);
        assert!(predicted.unit(king).is_some());
        assert!(predicted.moves.is_empty());
        server.advance(100);
        assert_eq!(server.outcome, Outcome::KingCaptured(Side::White));
        install(&mut online, &server, 0, Phase::Finished);
        assert_eq!(online.project(1000).outcome, server.outcome);
    }

    #[test]
    fn rapid_orders_retain_pending_ui_but_send_only_after_the_predecessors_ack() {
        for (side, sign) in [(Side::White, 1), (Side::Black, -1)] {
            let mut server = started();
            let [first, second, third] = [
                mv(4 * sign, 3 * sign),
                mv(3 * sign, 2 * sign),
                mv(2 * sign, sign),
            ];
            let id = at(&server, first.from);
            let mut online = matching(&server, side);
            online.buffer(Order::Move { id, mv: first }).unwrap();
            assert!(online.flush(|order| {
                assert_eq!(
                    serde_json::to_value(order).unwrap(),
                    json!({"op":"move","id":id,"mv":first})
                );
                Some(1)
            }));
            let pending = online.project(100);
            assert!(pending.unit(id).unwrap().marching());
            assert_eq!(
                pending.unit(id).unwrap().axial(),
                server.unit(id).unwrap().axial()
            );
            online.buffer(Order::Queue { id, mv: second }).unwrap();
            assert!(!install(&mut online, &server, 0, Phase::Playing));
            assert_eq!(online.project(0).unit(id).unwrap().queued(), &[second]);
            online.buffer(Order::Queue { id, mv: third }).unwrap();
            assert_eq!(
                online.project(16).unit(id).unwrap().queued(),
                &[second, third]
            );
            assert!(online.flush(|_| panic!("a preceding move has not been acknowledged")));

            server.advance(100);
            server.submit(id, first).unwrap();
            assert!(!install(&mut online, &server, 1, Phase::Playing));
            assert!(online.flush(|order| {
                assert_eq!(
                    serde_json::to_value(order).unwrap(),
                    json!({"op":"queue","id":id,"mv":second})
                );
                order.apply(&mut server, side).unwrap();
                Some(2)
            }));
            assert!(!install(&mut online, &server, 2, Phase::Playing));
            assert!(online.flush(|order| {
                order.apply(&mut server, side).unwrap();
                Some(3)
            }));
            assert!(!install(&mut online, &server, 3, Phase::Playing));
            assert!(online.flush(|_| panic!("an acknowledged order must never be resent")));
            assert_eq!(server.unit(id).unwrap().queued(), &[second, third]);
        }
    }

    #[test]
    fn rejected_move_cancels_the_unsendable_follow_up() {
        let server = started();
        let id = at(&server, Hex::new(0, 4));
        let mut online = matching(&server, Side::White);
        online.buffer(Order::Move { id, mv: mv(4, 3) }).unwrap();
        online.flush(|_| Some(1));
        online.buffer(Order::Queue { id, mv: mv(3, 2) }).unwrap();
        assert!(install(&mut online, &server, 1, Phase::Playing));
        assert!(online.flush(|_| panic!("the rejected move never started")));
        assert!(!online.project(0).unit(id).unwrap().marching());
    }

    #[test]
    fn landing_and_queue_consumption_never_turn_an_old_trim_into_a_different_edit() {
        let mut server = started();
        let id = at(&server, Hex::new(0, 4));
        server.submit(id, mv(4, 3)).unwrap();
        server.enqueue(id, mv(3, 2)).unwrap();
        server.advance(1140);
        let mut online = matching(&server, Side::White);
        online.buffer(Order::Queue { id, mv: mv(2, 1) }).unwrap();
        online.flush(|order| {
            order.apply(&mut server, Side::White).unwrap();
            Some(1)
        });
        let shown = online.project(100);
        assert_eq!(shown.unit(id).unwrap().queued(), &[mv(3, 2), mv(2, 1)]);
        let trim = Order::Trim {
            id,
            from: 0,
            expected: shown.unit(id).unwrap().queued().to_vec(),
        };
        assert_eq!(
            serde_json::to_value(&trim).unwrap(),
            json!({"op":"trim","id":id,"from":0,"expected":[mv(3,2),mv(2,1)]})
        );
        online.buffer(trim).unwrap();
        server.advance(100);
        assert_eq!(server.unit(id).unwrap().queued(), &[mv(2, 1)]);
        assert!(install(&mut online, &server, 1, Phase::Playing));
        assert!(online.flush(|_| panic!("a consumed entry invalidates the exact expected queue")));
        assert_eq!(online.project(0).unit(id).unwrap().queued(), &[mv(2, 1)]);
    }

    #[test]
    fn queue_failure_is_reported_once_across_snapshots() {
        let mut server = started();
        let side = Side::White;
        let tile = Hex::new(0, 2);
        let failure = Some((side, tile));
        let mut online = matching(&server, side);
        let first = server.now();
        for (elapsed, at, expected) in [
            (0, first, failure),
            (400, first, None),
            (400, first, None),
            (400, first + 1200, failure),
        ] {
            server.advance(elapsed);
            let mut frame = state(&server, side, 0, 1, Phase::Playing);
            frame.view["queue_failures"] = json!([(at, side, tile)]);
            let game = Game::from_view(frame.view.clone()).unwrap();
            assert!(!online.reconcile(frame, game));
            assert_eq!(online.take_queue_failure(), expected);
        }
    }

    #[test]
    fn promotion_is_explicit_for_both_seats_even_without_an_engine_preset() {
        let mut game = Game::new(Position {
            pieces: [
                (
                    Hex::new(-5, 5),
                    Piece {
                        side: Side::White,
                        kind: Kind::King,
                    },
                ),
                (
                    Hex::new(5, -5),
                    Piece {
                        side: Side::Black,
                        kind: Kind::King,
                    },
                ),
                (
                    Hex::new(0, -4),
                    Piece {
                        side: Side::White,
                        kind: Kind::Pawn,
                    },
                ),
                (
                    Hex::new(0, 4),
                    Piece {
                        side: Side::Black,
                        kind: Kind::Pawn,
                    },
                ),
            ]
            .into(),
        });
        game.advance(START_DELAY);
        for (side, sign) in [(Side::White, -1), (Side::Black, 1)] {
            let id = at(&game, Hex::new(0, 4 * sign));
            let order = Order::play(&game, id, mv(4 * sign, 5 * sign), Kind::Knight).unwrap();
            assert_eq!(
                serde_json::to_value(&order).unwrap()["mv"]["promotion"],
                "Knight"
            );
            assert_eq!(
                order.apply(&mut game, side.other()),
                Err(Rejection::Illegal)
            );
            order.apply(&mut game, side).unwrap();
            assert_eq!(game.unit(id).unwrap().promoting_to(), Some(Kind::Knight));
        }
    }

    #[test]
    fn app_routes_desktop_and_touch_to_the_seat_and_blocks_offline_shortcuts() {
        for (side, sign) in [(Side::White, 1), (Side::Black, -1)] {
            for layout in [Layout::new(1280, 900), Layout::for_touch(390, 844)] {
                let server = started();
                let mut app = App::new();
                let st = state(&server, side, 0, 1, Phase::Playing);
                let packet = json!({"type":"state","v":1,"room":st.room,"round":1,"side":side,"phase":"playing",
                    "ack":0,"view":st.view,"blocked":false,"connected":{"White":true,"Black":true}});
                assert!(app.online_message(serde_json::from_value(packet).unwrap()));
                assert_eq!(app.online_side(), Some(side));
                assert_eq!(app.pointer_side(), side);
                assert_eq!(app.touch_side, side);
                assert_eq!(app.inspected, side);
                assert_eq!(app.flip, side == Side::Black);
                assert!(!app.ai);
                let order = mv(4 * sign, 3 * sign);
                let id = at(&server, order.from);
                app.click_side(side, Some(order.from));
                app.click_pointer_for(
                    side.other(),
                    None,
                    Some(Hex::new(0, -4 * sign)),
                    BoardInput::Mouse,
                );
                assert!(app.selected_unit(side).is_none());
                assert!(app.selected_unit(side.other()).is_none());
                app.click_at(layout, layout.point(order.from, app.flip));
                app.click_at(layout, layout.point(order.to, app.flip));
                assert!(app.game.unit(id).unwrap().marching());
                assert_eq!(
                    app.online
                        .as_ref()
                        .unwrap()
                        .orders()
                        .unit(id)
                        .unwrap()
                        .waypoints()
                        .last(),
                    Some(order.to)
                );
                app.set_root_modal(Modal::Mode);
                app.reset();
                app.request_resign(side.other());
                app.toggle_pause();
                assert_eq!(app.modal, Modal::None);
                assert!(!app.paused);
                app.set_root_modal(Modal::MatchMenu);
                assert!(!app.orders_open());
                app.update(0.05);
                assert!(
                    app.game.now() > START_DELAY,
                    "a canvas menu is not a shared pause"
                );
                app.set_root_modal(Modal::None);
                app.request_resign(side);
                confirm(&mut app);
                assert_eq!(
                    app.game.outcome,
                    Outcome::Playing,
                    "resignation needs an authoritative result"
                );
                assert_eq!(app.modal, Modal::None);
            }
        }
    }

    #[test]
    fn online_backspace_trims_only_the_assigned_queue_for_both_seats() {
        let mut server = started();
        let mut ids = Vec::new();
        for sign in [1, -1] {
            let id = at(&server, Hex::new(0, 4 * sign));
            server.submit(id, mv(4 * sign, 3 * sign)).unwrap();
            server.enqueue(id, mv(3 * sign, 2 * sign)).unwrap();
            ids.push(id);
        }
        for (seat_index, side) in [Side::White, Side::Black].into_iter().enumerate() {
            let mut app = App::new();
            app.online_message(Message::State(state(&server, side, 0, 1, Phase::Playing)));
            let id = ids[seat_index];
            app.select(side, Some(id));
            app.inspected = side.other();
            app.set_root_modal(Modal::MatchMenu);
            app.backspace();
            assert_eq!(app.game.unit(id).unwrap().queued().len(), 1);
            app.set_root_modal(Modal::None);
            let expected = app.game.unit(id).unwrap().queued().to_vec();
            app.backspace();
            assert!(app.game.unit(id).unwrap().queued().is_empty());
            assert_eq!(app.selected_unit(side).unwrap().id, id);
            assert!(app.online.as_mut().unwrap().flush(|order| {
                assert_eq!(
                    serde_json::to_value(order).unwrap(),
                    json!({"op":"trim","id":id,"from":0,"expected":expected})
                );
                Some(1)
            }));
        }
        // The private opponent queue is not exposed or affected on the client.
        assert!(
            ids.into_iter()
                .all(|id| server.unit(id).unwrap().queued().len() == 1)
        );
    }

    #[test]
    fn app_drops_sequences_on_disconnect_and_restores_fresh_cpu_on_leave() {
        let mut server = started();
        let mut app = App::new();
        let side = Side::Black;
        app.online_message(Message::State(state(&server, side, 0, 1, Phase::Playing)));
        let first = mv(-4, -3);
        let id = at(&server, first.from);
        assert!(app.play(id, first));
        assert!(app.online.as_mut().unwrap().flush(|_| Some(1)));
        assert!(app.play(id, mv(-3, -2)));
        assert!(app.online_message(Message::Block { blocked: true }));
        assert!(!app.online_can_input());
        let before = app.game.now();
        app.update(0.5);
        assert_eq!(app.game.now(), before);
        assert!(!app.play(id, first));
        assert!(
            app.online
                .as_mut()
                .unwrap()
                .flush(|_| panic!("cannot retry across sockets"))
        );
        server.advance(20);
        app.online_message(Message::State(state(
            &server,
            side,
            0,
            1,
            Phase::Reconnecting,
        )));
        assert!(!app.online_can_input());
        app.online_message(Message::State(state(&server, side, 0, 1, Phase::Playing)));
        assert!(app.online_can_input());
        assert!(app.play(id, first));
        assert!(app.online.as_mut().unwrap().flush(|_| Some(1)));
        app.online_message(Message::State(state(
            &Game::default(),
            side,
            1,
            2,
            Phase::Playing,
        )));
        assert_eq!(app.game.now(), 0);
        assert_eq!(app.online_side(), Some(side));
        assert!(
            app.online
                .as_mut()
                .unwrap()
                .flush(|_| panic!("rematch clears pending orders"))
        );
        assert!(!app.online_message(Message::State(state(&server, side, 1, 1, Phase::Playing))));
        app.online_message(Message::Offline);
        assert!(app.online_side().is_none());
        assert!(app.online_can_input());
        assert!(app.ai);
        assert!(!app.flip);
        assert_eq!(app.game.now(), 0);
    }
}
