//! Versioned room checkpoints and private client views. Position is an index of
//! the idle units, so it is rebuilt rather than stored twice on the wire.

#![cfg_attr(not(any(target_arch = "wasm32", test)), allow(dead_code))]

use super::*;

const VERSION: u32 = 1;
const MAX_HISTORY: usize = 64;
const MAX_RECENT: usize = 256;
const BOARD_TILES: usize = (1 + 3 * RADIUS * (RADIUS + 1)) as usize;
// Preserve failures across coalesced room snapshots, but not indefinitely.
const QUEUE_NOTICE_MS: u64 = 1000;
const MAX_SAFE_INTEGER: u64 = (1 << 53) - 1;

#[derive(Deserialize)]
enum WireOutcome {
    Playing,
    KingCaptured(Side),
    Resigned(Side),
    Draw(String),
}

impl<'de> Deserialize<'de> for Outcome {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(match WireOutcome::deserialize(deserializer)? {
            WireOutcome::Playing => Self::Playing,
            WireOutcome::KingCaptured(side) => Self::KingCaptured(side),
            WireOutcome::Resigned(side) => Self::Resigned(side),
            WireOutcome::Draw(reason) => Self::Draw(match reason.as_str() {
                DRAW_KINGS => DRAW_KINGS,
                DRAW_QUIET => DRAW_QUIET,
                _ => return Err(serde::de::Error::custom("unknown draw reason")),
            }),
        })
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Snapshot {
    version: u32,
    now: u64,
    simulated: u64,
    last_progress: u64,
    units: Vec<Unit>,
    losses: [usize; 2],
    moves: Vec<String>,
    outcome: Outcome,
    compact_history_index: Option<usize>,
    recent: VecDeque<BoardEvent>,
    queue_failures: Vec<(u64, Side, Hex)>,
}

impl Snapshot {
    pub(crate) fn capture(game: &Game) -> Self {
        let first = game.moves.len().saturating_sub(MAX_HISTORY);
        Self {
            version: VERSION,
            now: game.now,
            simulated: game.simulated,
            last_progress: game.last_progress,
            units: game.units.clone(),
            losses: game.losses,
            moves: game.moves[first..].to_vec(),
            outcome: game.outcome.clone(),
            compact_history_index: game
                .compact_history_index
                .and_then(|i| i.checked_sub(first)),
            recent: game
                .recent
                .iter()
                .skip(game.recent.len().saturating_sub(MAX_RECENT))
                .copied()
                .collect(),
            queue_failures: game
                .queue_failures
                .iter()
                .copied()
                .filter(|(at, _, _)| game.now - at < QUEUE_NOTICE_MS)
                .collect(),
        }
    }

    #[allow(dead_code)] // Only the standalone engine produces private views.
    pub(crate) fn private_view(&self, side: Side) -> Self {
        let mut view = self.clone();
        for unit in &mut view.units {
            if unit.piece.side != side {
                unit.queued.clear();
                // A committed promotion is visible on the board. The idle
                // preset and any promotion in a queued leg are not.
                unit.promotion = unit.promoting_to().unwrap_or(Kind::Queen);
            }
        }
        view.queue_failures.retain(|(_, owner, _)| *owner == side);
        view
    }

    pub(crate) fn restore(self) -> Result<Game, &'static str> {
        if self.version != VERSION {
            return Err("Unsupported game snapshot version.");
        }
        if self.now > MAX_SAFE_INTEGER
            || self.simulated != self.now / STEP * STEP
            || self.last_progress < START_DELAY
            || !self.last_progress.is_multiple_of(STEP)
            || self.last_progress > self.simulated.max(START_DELAY)
            || (self.outcome == Outcome::Playing && self.simulated >= self.last_progress + QUIET)
        {
            return Err("Invalid game snapshot clock.");
        }
        if self.moves.len() > MAX_HISTORY
            || self.moves.iter().any(|message| message.len() > 128)
            || self
                .compact_history_index
                .is_some_and(|i| i >= self.moves.len())
            || self.recent.len() > MAX_RECENT
            || self
                .recent
                .iter()
                .any(|ev| ev.at > self.now || !ev.tile.on_board())
            || !self.recent.iter().map(|ev| ev.at).is_sorted()
            || self.queue_failures.len() > 2
            || self
                .queue_failures
                .windows(2)
                .any(|p| p[0].0 > p[1].0 || p[0].1 == p[1].1)
            || self
                .queue_failures
                .iter()
                .any(|(at, _, tile)| *at > self.now || !tile.on_board())
            || self.losses.iter().any(|&count| count > BOARD_TILES)
        {
            return Err("Invalid game snapshot history.");
        }
        if self.units.len() > BOARD_TILES
            || self.units.windows(2).any(|pair| pair[0].id >= pair[1].id)
        {
            return Err("Invalid game snapshot unit IDs.");
        }
        let mut pieces = BTreeMap::new();
        let mut power = [0; 2];
        for unit in &self.units {
            if unit.id >= BOARD_TILES as u64
                || !unit.anchor.on_board()
                || !(-16. ..=16.).contains(&unit.x)
                || !(-16. ..=16.).contains(&unit.y)
                || !(0. ..=10.).contains(&unit.speed)
                || !Kind::PROMOTIONS.contains(&unit.promotion)
                || unit.route.len() > 2 * RADIUS as usize
                || unit.route.iter().any(|h| !h.on_board())
                || unit.goal.as_ref() != unit.route.back()
                || unit.queued.len() > QUEUE_LIMIT
                || unit.queued.iter().any(|mv| {
                    !mv.from.on_board()
                        || !mv.to.on_board()
                        || mv
                            .promotion
                            .is_some_and(|kind| !Kind::PROMOTIONS.contains(&kind))
                })
            {
                return Err("Invalid game snapshot unit.");
            }
            if unit.marching() {
                power[index(unit.piece.side)] += unit.piece.kind.power();
                if unit.speed <= 0. || power[index(unit.piece.side)] > POWER_LIMIT {
                    return Err("Invalid game snapshot movement.");
                }
            } else if !unit.queued.is_empty() || pieces.insert(unit.anchor, unit.piece).is_some() {
                return Err("Invalid game snapshot position.");
            }
        }
        Ok(Game {
            position: Position { pieces },
            units: self.units,
            losses: self.losses,
            moves: self.moves,
            outcome: self.outcome,
            compact_history_index: self.compact_history_index,
            recent: self.recent,
            queue_failures: self.queue_failures,
            now: self.now,
            simulated: self.simulated,
            last_progress: self.last_progress,
        })
    }
}

impl Game {
    /// Restore the rendering and planning state supplied to one room seat.
    /// A private view omits the opponent's plans and is not authoritative.
    pub fn from_view(view: serde_json::Value) -> Result<Self, String> {
        serde_json::from_value::<Snapshot>(view)
            .map_err(|error| error.to_string())?
            .restore()
            .map_err(str::to_owned)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn game_with_plans() -> Game {
        let mut game = Game::default();
        game.advance(START_DELAY);
        for (side, r, sign) in [(Side::White, 4, 1), (Side::Black, -4, -1)] {
            let id = game
                .units()
                .iter()
                .find(|u| u.anchor == Hex::new(0, r))
                .unwrap()
                .id;
            game.set_promotion(side, Kind::Knight);
            let move_to = |offset: i32| Move {
                from: Hex::new(0, r - offset * sign),
                to: Hex::new(0, r - (offset + 1) * sign),
                promotion: None,
            };
            game.submit(id, move_to(0)).unwrap();
            game.enqueue(id, move_to(1)).unwrap();
            game.enqueue(id, move_to(2)).unwrap();
        }
        game
    }

    #[test]
    fn checkpoint_replay_preserves_subtick_motion_and_continuations() {
        let mut control = game_with_plans();
        let mut replay = game_with_plans();
        for elapsed in [1, 872, 326, 1, 1207, 1192, 1, 1750, 1000000] {
            control.advance(elapsed);
            replay.advance(elapsed);
            let encoded = serde_json::to_string(&Snapshot::capture(&replay)).unwrap();
            assert_eq!(
                encoded,
                serde_json::to_string(&Snapshot::capture(&control)).unwrap()
            );
            replay = serde_json::from_str::<Snapshot>(&encoded)
                .unwrap()
                .restore()
                .unwrap();
            for (a, b) in replay.units().iter().zip(control.units()) {
                assert_eq!(
                    (a.x.to_bits(), a.y.to_bits(), a.speed.to_bits()),
                    (b.x.to_bits(), b.y.to_bits(), b.speed.to_bits())
                );
            }
        }
        assert_eq!(replay.outcome, Outcome::Draw(DRAW_QUIET));
        assert_eq!(replay.moves.len(), 6);
    }

    #[test]
    fn private_views_restore_own_queue_failure_and_preset_for_each_seat() {
        let mut game = game_with_plans();
        game.advance(529);
        let failures = [
            (3500, Side::White, Hex::new(1, 0)),
            (3520, Side::Black, Hex::new(-1, 0)),
        ];
        game.queue_failures.extend(failures);
        let checkpoint = Snapshot::capture(&game);
        for (at, side, tile) in failures {
            let mut view =
                Game::from_view(serde_json::to_value(checkpoint.private_view(side)).unwrap())
                    .unwrap();
            assert_eq!(view.take_timed_queue_failure(), Some((at, side, tile)));
            assert_eq!(view.take_queue_failure(), None);
            assert_eq!(view.now(), game.now());
            assert_eq!(view.position.pieces, game.position.pieces);
            for (original, observed) in game.units().iter().zip(view.units()) {
                assert_eq!(original.id, observed.id);
                assert_eq!(original.piece, observed.piece);
                assert_eq!(original.remaining_ms(), observed.remaining_ms());
                if observed.piece.side == side {
                    assert_eq!(original.queued(), observed.queued());
                    assert_eq!(original.promotion, observed.promotion);
                    assert_eq!(game.targets(original.id), view.targets(observed.id));
                } else {
                    assert!(observed.queued().is_empty());
                    assert_eq!(observed.promotion, Kind::Queen);
                }
            }
        }
        assert_eq!(
            checkpoint.restore().unwrap().take_timed_queue_failure(),
            Some(failures[1])
        );
        game.advance(400);
        assert_eq!(
            Snapshot::capture(&game)
                .private_view(Side::White)
                .restore()
                .unwrap()
                .take_timed_queue_failure(),
            Some(failures[0])
        );
        game.advance(QUEUE_NOTICE_MS);
        assert!(Snapshot::capture(&game).queue_failures.is_empty());
    }

    #[test]
    fn committed_promotion_remains_public_even_with_a_private_next_leg() {
        let pawn = Piece {
            side: Side::White,
            kind: Kind::Pawn,
        };
        let king = |side| Piece {
            side,
            kind: Kind::King,
        };
        let origin = Hex::new(1, -4);
        let mut game = Game::new(Position {
            pieces: BTreeMap::from([
                (origin, pawn),
                (Hex::new(0, 5), king(Side::White)),
                (Hex::new(0, -5), king(Side::Black)),
            ]),
        });
        game.advance(START_DELAY);
        let id = game.units().iter().find(|u| u.anchor == origin).unwrap().id;
        let to = Hex::new(1, -5);
        game.submit(
            id,
            Move {
                from: origin,
                to,
                promotion: Some(Kind::Knight),
            },
        )
        .unwrap();
        game.enqueue(
            id,
            Move {
                from: to,
                to: origin.add(Hex::new(0, 1)),
                promotion: None,
            },
        )
        .unwrap();
        let other = Snapshot::capture(&game)
            .private_view(Side::Black)
            .restore()
            .unwrap();
        let observed = other.unit(id).unwrap();
        assert_eq!(observed.promoting_to(), Some(Kind::Knight));
        assert!(observed.queued().is_empty());
    }

    #[test]
    fn history_cap_and_snapshot_checks() {
        let game = Game {
            moves: (0..1000).map(|i| format!("Event {i}")).collect(),
            compact_history_index: Some(998),
            ..Game::default()
        };
        let snapshot = Snapshot::capture(&game);
        let mut view = serde_json::to_value(snapshot).unwrap();
        let restored = Game::from_view(view.clone()).unwrap();
        assert_eq!(restored.moves.len(), MAX_HISTORY);
        assert_eq!(restored.moves.last().unwrap(), "Event 999");
        assert_eq!(restored.compact_history_event().unwrap(), "Event 998");
        view["units"][0]["anchor"]["q"] = json!(i32::MAX);
        assert!(Game::from_view(view).is_err());
        let mut view = serde_json::to_value(Snapshot::capture(&game)).unwrap();
        view["now"] = json!(u64::MAX);
        assert!(Game::from_view(view).is_err());
    }
}
