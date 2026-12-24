//! Rendering-independent rules for the documented Hex Chess house variant.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

#[path = "game/online.rs"]
pub(crate) mod online;

pub const RADIUS: i32 = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CpuLevel {
    Easy,
    Normal,
    Hard,
}
impl CpuLevel {
    pub fn name(self) -> &'static str {
        match self {
            Self::Easy => "Easy",
            Self::Normal => "Normal",
            Self::Hard => "Hard",
        }
    }
    pub fn next(self) -> Self {
        match self {
            Self::Easy => Self::Normal,
            Self::Normal => Self::Hard,
            Self::Hard => Self::Easy,
        }
    }
    pub fn decision_seconds(self) -> f32 {
        match self {
            Self::Easy => 2.4,
            Self::Normal => 1.5,
            Self::Hard => 0.65,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Hex {
    pub q: i32,
    pub r: i32,
}
impl Hex {
    pub const fn new(q: i32, r: i32) -> Self {
        Self { q, r }
    }
    pub fn add(self, d: Self) -> Self {
        Self::new(self.q + d.q, self.r + d.r)
    }
    pub fn scale(self, n: i32) -> Self {
        Self::new(self.q * n, self.r * n)
    }
    pub fn distance(self, other: Self) -> i32 {
        let (q, r) = (self.q - other.q, self.r - other.r);
        q.abs().max(r.abs()).max((q + r).abs())
    }
    pub fn on_board(self) -> bool {
        // Short-circuit before summing, so malformed integer coordinates cannot overflow.
        (-RADIUS..=RADIUS).contains(&self.q)
            && (-RADIUS..=RADIUS).contains(&self.r)
            && (-RADIUS..=RADIUS).contains(&(self.q + self.r))
    }
    pub fn label(self) -> String {
        format!(
            "{}{}",
            (b'a' + (self.q + 5) as u8) as char,
            self.r - (-5).max(-5 - self.q) + 1
        )
    }
}
pub const EDGES: [Hex; 6] = [
    Hex::new(1, -1),
    Hex::new(1, 0),
    Hex::new(0, 1),
    Hex::new(-1, 1),
    Hex::new(-1, 0),
    Hex::new(0, -1),
];
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Side {
    White,
    Black,
}
impl Side {
    pub fn other(self) -> Self {
        if self == Self::White {
            Self::Black
        } else {
            Self::White
        }
    }
    pub fn name(self) -> &'static str {
        if self == Self::White {
            "White"
        } else {
            "Black"
        }
    }
    pub fn forward(self) -> Hex {
        Hex::new(0, if self == Self::White { -1 } else { 1 })
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Kind {
    Pawn,
    Knight,
    Bishop,
    Rook,
    Queen,
    King,
}
impl Kind {
    pub const PROMOTIONS: [Self; 4] = [Self::Queen, Self::Rook, Self::Bishop, Self::Knight];
    pub fn power(self) -> usize {
        match self {
            Self::Pawn => 1,
            Self::Knight | Self::Bishop | Self::King => 2,
            Self::Rook => 3,
            Self::Queen => 4,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Pawn => "Pawn",
            Self::Knight => "Knight",
            Self::Bishop => "Bishop",
            Self::Rook => "Rook",
            Self::Queen => "Queen",
            Self::King => "King",
        }
    }
    pub fn movement(self) -> &'static str {
        match self {
            Self::King => "One touching tile in any direction.",
            Self::Pawn => "One step into the forward fan; move or capture alike.",
            Self::Knight => "Jump exactly two tiles away; ignore intervening pieces.",
            Self::Bishop => "Walk up to two touching steps. May turn; cannot jump.",
            Self::Rook => "Slide along a straight row; stop at the first piece.",
            Self::Queen => "Rook slides or a short two-step bishop walk.",
        }
    }
    fn value(self) -> i32 {
        match self {
            Self::Pawn => 100,
            Self::Knight => 320,
            Self::Bishop => 350,
            Self::Rook => 500,
            Self::Queen => 950,
            Self::King => 20000,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Piece {
    pub side: Side,
    pub kind: Kind,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Move {
    pub from: Hex,
    pub to: Hex,
    pub promotion: Option<Kind>,
}
const DRAW_KINGS: &str = "Both kings captured simultaneously";
const DRAW_QUIET: &str = "3 minutes without a capture or pawn advance";

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub enum Outcome {
    Playing,
    KingCaptured(Side),
    Resigned(Side),
    Draw(&'static str),
}
#[derive(Clone, PartialEq, Eq)]
pub struct Position {
    pub pieces: BTreeMap<Hex, Piece>,
}
impl Position {
    pub fn initial() -> Self {
        let mut pieces = BTreeMap::new();
        let back = [
            Kind::Rook,
            Kind::Knight,
            Kind::Bishop,
            Kind::Queen,
            Kind::King,
            Kind::Bishop,
            Kind::Knight,
            Kind::Bishop,
            Kind::Rook,
        ];
        for (i, kind) in back.into_iter().enumerate() {
            let q = i as i32 - 4;
            let r = 5.min(5 - q);
            for (side, sign) in [(Side::White, 1), (Side::Black, -1)] {
                pieces.insert(Hex::new(q * sign, r * sign), Piece { side, kind });
                pieces.insert(
                    Hex::new(q * sign, (r - 1) * sign),
                    Piece {
                        side,
                        kind: Kind::Pawn,
                    },
                );
            }
        }
        Self { pieces }
    }
}

impl Position {
    fn rays(&self, from: Hex, dirs: &[Hex]) -> Vec<Hex> {
        let mut result = vec![];
        for &dir in dirs {
            let mut h = from.add(dir);
            while h.on_board() {
                result.push(h);
                if self.pieces.contains_key(&h) {
                    break;
                }
                h = h.add(dir);
            }
        }
        result
    }
    fn walks(&self, from: Hex) -> Vec<Hex> {
        let mut result = BTreeSet::new();
        for dir in EDGES {
            let mid = from.add(dir);
            if !mid.on_board() {
                continue;
            }
            result.insert(mid);
            if self.pieces.contains_key(&mid) {
                continue;
            }
            for next in EDGES {
                let to = mid.add(next);
                if to != from && to.on_board() {
                    result.insert(to);
                }
            }
        }
        result.into_iter().collect()
    }
    pub fn legal_from(&self, from: Hex) -> Vec<Move> {
        let Some(piece) = self.pieces.get(&from) else {
            return vec![];
        };
        let mut targets = match piece.kind {
            Kind::Rook => self.rays(from, &EDGES),
            Kind::Bishop => self.walks(from),
            Kind::Queen => [self.rays(from, &EDGES), self.walks(from)].concat(),
            Kind::King => EDGES.iter().map(|&d| from.add(d)).collect(),
            Kind::Knight => (0..6)
                .flat_map(|i| {
                    [
                        from.add(EDGES[i].scale(2)),
                        from.add(EDGES[i]).add(EDGES[(i + 1) % 6]),
                    ]
                })
                .collect(),
            Kind::Pawn => {
                let sign = if piece.side == Side::White { 1 } else { -1 };
                [Hex::new(0, -1), Hex::new(1, -1), Hex::new(-1, 0)]
                    .into_iter()
                    .map(|d| from.add(d.scale(sign)))
                    .collect()
            }
        };
        targets
            .retain(|h| h.on_board() && !self.pieces.get(h).is_some_and(|p| p.side == piece.side));
        targets.sort_unstable();
        targets.dedup();
        targets
            .into_iter()
            .flat_map(|to| {
                let promotes = piece.kind == Kind::Pawn && !to.add(piece.side.forward()).on_board();
                if promotes {
                    Kind::PROMOTIONS
                        .into_iter()
                        .map(|kind| Move {
                            from,
                            to,
                            promotion: Some(kind),
                        })
                        .collect::<Vec<_>>()
                } else {
                    vec![Move {
                        from,
                        to,
                        promotion: None,
                    }]
                }
            })
            .collect()
    }
    fn path(&self, mv: Move) -> VecDeque<Hex> {
        let kind = self.pieces[&mv.from].kind;
        if kind == Kind::Knight {
            return VecDeque::from([mv.to]);
        }
        for dir in EDGES {
            for n in 1..=10 {
                if mv.from.add(dir.scale(n)) == mv.to {
                    return (1..=n).map(|i| mv.from.add(dir.scale(i))).collect();
                }
            }
        }
        // The only remaining geometry is a two-step bishop bend.
        let via = EDGES
            .into_iter()
            .map(|d| mv.from.add(d))
            .find(|h| h.on_board() && !self.pieces.contains_key(h) && h.distance(mv.to) == 1)
            .expect("legal bend has a clear path");
        VecDeque::from([via, mv.to])
    }
    pub fn attacked(&self, h: Hex, by: Side) -> bool {
        self.pieces
            .iter()
            .filter(|(_, p)| p.side == by)
            .any(|(&from, _)| self.legal_from(from).iter().any(|m| m.to == h))
    }
    pub fn in_check(&self, side: Side) -> bool {
        self.pieces
            .iter()
            .find(|(_, p)| p.side == side && p.kind == Kind::King)
            .is_some_and(|(&h, _)| self.attacked(h, side.other()))
    }
}
pub const START_DELAY: u64 = 3000;
pub const POWER_LIMIT: usize = 6;
pub const QUEUE_LIMIT: usize = 2;
const STEP: u64 = 20;
const QUIET: u64 = 180_000;
const ROOT3: f64 = 1.7320508075688772;
// Collision is a close crossing of centers, not the broad edges of artwork.
// A quarter tile lets a lateral escape succeed without an instant response.
const CONTACT: f64 = 0.25;
fn point(h: Hex) -> (f64, f64) {
    (h.q as f64 * ROOT3 / 2., h.r as f64 + h.q as f64 / 2.)
}
fn distance(a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Unit {
    pub id: u64,
    pub anchor: Hex,
    pub piece: Piece,
    pub x: f64,
    pub y: f64,
    route: VecDeque<Hex>,
    goal: Option<Hex>,
    queued: Vec<Move>,
    speed: f64,
    promotion: Kind,
}
impl Unit {
    pub fn axial(&self) -> (f32, f32) {
        let q = self.x * 2. / ROOT3;
        (q as f32, (self.y - q / 2.) as f32)
    }
    pub fn tile(&self) -> Hex {
        let q = self.x * 2. / ROOT3;
        let r = self.y - q / 2.;
        let s = -q - r;
        let (mut iq, mut ir, is) = (q.round(), r.round(), s.round());
        let (dq, dr, ds) = ((q - iq).abs(), (r - ir).abs(), (s - is).abs());
        if dq > dr && dq > ds {
            iq = -ir - is;
        } else if dr > ds {
            ir = -iq - is;
        }
        Hex::new(iq as i32, ir as i32)
    }
    pub fn marching(&self) -> bool {
        !self.route.is_empty()
    }
    /// The promotion committed with this pawn's current destination, not its preset.
    pub fn promoting_to(&self) -> Option<Kind> {
        if self.piece.kind != Kind::Pawn {
            return None;
        }
        self.goal
            .filter(|h| !h.add(self.piece.side.forward()).on_board())
            .map(|_| self.promotion)
    }
    pub fn queued(&self) -> &[Move] {
        &self.queued
    }
    /// The piece after all committed and queued promotions, assuming successful landings.
    pub fn planned_piece(&self) -> Piece {
        let kind = self
            .queued
            .iter()
            .rev()
            .find_map(|mv| mv.promotion)
            .or_else(|| self.promoting_to())
            .unwrap_or(self.piece.kind);
        Piece { kind, ..self.piece }
    }
    /// Planned travel for the current leg; captures or death can end it earlier.
    pub fn remaining_ms(&self) -> u64 {
        if !self.marching() {
            return 0;
        }
        let mut previous = self.pos();
        let mut remaining = 0.;
        for &h in &self.route {
            let next = point(h);
            remaining += distance(previous, next);
            previous = next;
        }
        // Avoid adding a whole tick for floating-point noise at exact boundaries.
        ((remaining / self.speed / (STEP as f64 / 1000.) - 1e-8)
            .ceil()
            .max(0.) as u64)
            * STEP
    }
    pub fn waypoints(&self) -> impl Iterator<Item = Hex> + '_ {
        self.route.iter().copied()
    }
    fn pos(&self) -> (f64, f64) {
        (self.x, self.y)
    }
    fn airborne(&self) -> bool {
        self.piece.kind == Kind::Knight
            && self
                .goal
                .is_some_and(|h| distance(self.pos(), point(h)) > CONTACT)
    }
}
#[cfg(test)]
#[derive(Clone, Copy)]
pub struct Order {
    pub mv: Move,
    pub piece: Piece,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rejection {
    Finished,
    Countdown,
    Committed,
    Full,
    Illegal,
}

const EVENT_WINDOW_MS: u64 = 2_500;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EventKind {
    Arrival,
    Capture,
    Interception,
    /// A weaker mover fell; the payload is the winning kind.
    Overpowered(Kind),
    Promotion,
}

/// A resolved board change. For a capture or moving clash, the piece is the casualty.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardEvent {
    pub at: u64,
    pub tile: Hex,
    pub kind: EventKind,
    pub piece: Piece,
}
impl BoardEvent {
    pub fn message(&self) -> String {
        let side = self.piece.side.name();
        let piece = self.piece.kind.name();
        let tile = self.tile.label();
        let action = match self.kind {
            EventKind::Arrival => "arrived at",
            EventKind::Capture => "captured at",
            EventKind::Interception => "intercepted near",
            EventKind::Overpowered(winner) => {
                let enemy = self.piece.side.other().name();
                let winner = winner.name();
                return format!("{enemy} {winner} beat {side} {piece} near {tile}");
            }
            EventKind::Promotion => return format!("{side} promoted to {piece} at {tile}"),
        };
        format!("{side} {piece} {action} {tile}")
    }

    fn record(self, moves: &mut Vec<String>, recent: &mut VecDeque<Self>) {
        moves.push(self.message());
        recent.push_back(self);
    }
}

struct MovePlan {
    mv: Move,
    route: VecDeque<Hex>,
    // Seconds, as used to compute simulation speed.
    duration: f64,
}

/// Each side can commit up to six power at once. A mover's power is also
/// its strength in a clash. Movement has no ramp-up or cooldown.
pub struct Game {
    pub position: Position,
    pub moves: Vec<String>,
    pub outcome: Outcome,
    // Presentation only; points into the full log even after recent events expire.
    compact_history_index: Option<usize>,
    recent: VecDeque<BoardEvent>,
    units: Vec<Unit>,
    // Most recent failure per seat, in resolution order. Offline takes the
    // overall latest; room views expose only their own seat's failure.
    queue_failures: Vec<(u64, Side, Hex)>,
    now: u64,
    simulated: u64,
    last_progress: u64,
    losses: [usize; 2],
}
fn index(side: Side) -> usize {
    usize::from(side == Side::Black)
}
impl Default for Game {
    fn default() -> Self {
        Self::new(Position::initial())
    }
}
impl Game {
    pub fn new(position: Position) -> Self {
        let units = position
            .pieces
            .iter()
            .enumerate()
            .map(|(id, (&anchor, &piece))| {
                let (x, y) = point(anchor);
                Unit {
                    id: id as u64,
                    anchor,
                    piece,
                    x,
                    y,
                    route: VecDeque::new(),
                    goal: None,
                    queued: vec![],
                    speed: 0.,
                    promotion: Kind::Queen,
                }
            })
            .collect();
        let mut g = Self {
            position,
            units,
            queue_failures: vec![],
            moves: vec![],
            outcome: Outcome::Playing,
            compact_history_index: None,
            recent: VecDeque::new(),
            now: 0,
            simulated: 0,
            last_progress: START_DELAY,
            losses: [0; 2],
        };
        g.refresh_outcome();
        g
    }
    pub fn now(&self) -> u64 {
        self.now
    }
    /// Resolved changes from the last 2.5 seconds of game time, oldest first.
    pub fn recent_events(&self) -> impl Iterator<Item = &BoardEvent> {
        self.recent.iter()
    }
    pub(crate) fn compact_history_event(&self) -> Option<&String> {
        self.compact_history_index.and_then(|i| self.moves.get(i))
    }
    pub fn units(&self) -> &[Unit] {
        &self.units
    }
    pub fn unit(&self, id: u64) -> Option<&Unit> {
        self.units.iter().find(|u| u.id == id)
    }
    pub fn captured_count(&self, side: Side) -> usize {
        self.losses[index(side)]
    }
    fn committed_threat_at(&self, side: Side, h: Hex) -> bool {
        self.units
            .iter()
            .any(|enemy| enemy.piece.side != side && enemy.route.contains(&h))
    }
    /// Advisory danger includes committed attacks removed from the static board.
    /// It never rejects an escape or changes capture resolution.
    pub fn king_in_danger(&self, side: Side) -> bool {
        if self.outcome != Outcome::Playing {
            return false;
        }
        self.position.in_check(side)
            || self
                .units
                .iter()
                .filter(|u| u.piece.side == side && u.piece.kind == Kind::King && !u.marching())
                .any(|king| self.committed_threat_at(side, king.anchor))
    }
    pub fn active(&self, side: Side) -> usize {
        self.movers(side).count()
    }
    pub fn power_used(&self, side: Side) -> usize {
        self.movers(side).map(|u| u.piece.kind.power()).sum()
    }
    pub fn power_free(&self, side: Side) -> usize {
        POWER_LIMIT - self.power_used(side)
    }
    fn movers(&self, side: Side) -> impl Iterator<Item = &Unit> {
        self.units
            .iter()
            .filter(move |u| u.piece.side == side && u.marching())
    }
    #[cfg(test)]
    pub fn orders(&self) -> Vec<Order> {
        self.units
            .iter()
            .filter_map(|u| {
                u.goal.map(|to| Order {
                    mv: Move {
                        from: u.anchor,
                        to,
                        promotion: u.promoting_to(),
                    },
                    piece: u.piece,
                })
            })
            .collect()
    }
    fn planning(&self, side: Side, exclude_route: Option<u64>) -> Position {
        let mut pieces: BTreeMap<Hex, Piece> = self
            .units
            .iter()
            .filter(|u| !u.marching())
            .map(|u| (u.anchor, u.piece))
            .collect();
        // Reservations must dominate newly arrived enemies, regardless of unit ID.
        // Otherwise a new enemy can accidentally reopen an already committed lane
        // and let two friendly movers land on the same square.
        for u in self
            .units
            .iter()
            .filter(|u| u.piece.side == side && u.marching() && Some(u.id) != exclude_route)
        {
            for &h in &u.route {
                pieces.insert(h, u.piece);
            }
        }
        Position { pieces }
    }
    pub fn legal_from(&self, id: u64) -> Vec<Move> {
        let Some(u) = self.unit(id) else {
            return vec![];
        };
        if self.outcome != Outcome::Playing || u.marching() {
            return vec![];
        }
        self.planning(u.piece.side, None).legal_from(u.anchor)
    }
    /// Normal targets for an idle piece, or projected append targets for a mover.
    pub fn targets(&self, id: u64) -> Vec<Move> {
        if self.unit(id).is_some_and(Unit::marching) {
            self.append_position(id)
                .map_or_else(|_| vec![], |(_, from, position)| position.legal_from(from))
        } else {
            self.legal_from(id)
        }
    }
    fn append_position(&self, id: u64) -> Result<(&Unit, Hex, Position), Rejection> {
        if self.outcome != Outcome::Playing {
            return Err(Rejection::Finished);
        }
        if self.now < START_DELAY {
            return Err(Rejection::Countdown);
        }
        let u = self.unit(id).ok_or(Rejection::Illegal)?;
        let mut from = u.goal.ok_or(Rejection::Illegal)?;
        if u.queued.len() >= QUEUE_LIMIT {
            return Err(Rejection::Committed);
        }
        let mut position = self.planning(u.piece.side, Some(id));
        // Assume this plan reaches its destinations. Captured enemies stay gone
        // after we leave a tile, but other friendly reservations stay in place.
        for to in std::iter::once(from).chain(u.queued.iter().map(|mv| mv.to)) {
            if position
                .pieces
                .get(&to)
                .is_some_and(|p| p.side != u.piece.side)
            {
                position.pieces.remove(&to);
            }
            from = to;
        }
        position.pieces.insert(from, u.planned_piece());
        Ok((u, from, position))
    }
    fn append_plan(&self, id: u64, mv: Move) -> Result<MovePlan, Rejection> {
        let (u, from, position) = self.append_position(id)?;
        if mv.from != from {
            return Err(Rejection::Illegal);
        }
        Self::move_plan(&position, mv, u.promotion)
    }
    fn plan(&self, id: u64, mv: Move) -> Result<MovePlan, Rejection> {
        if self.outcome != Outcome::Playing {
            return Err(Rejection::Finished);
        }
        if self.now < START_DELAY {
            return Err(Rejection::Countdown);
        }
        let u = self
            .unit(id)
            .filter(|u| u.anchor == mv.from)
            .ok_or(Rejection::Illegal)?;
        if u.marching() {
            return Err(Rejection::Committed);
        }
        if u.piece.kind.power() > self.power_free(u.piece.side) {
            return Err(Rejection::Full);
        }
        Self::move_plan(&self.planning(u.piece.side, None), mv, u.promotion)
    }
    fn move_plan(
        planning: &Position,
        mut mv: Move,
        promotion: Kind,
    ) -> Result<MovePlan, Rejection> {
        if !mv.to.on_board() {
            return Err(Rejection::Illegal);
        }
        let piece = planning.pieces[&mv.from];
        if piece.kind == Kind::Pawn
            && !mv.to.add(piece.side.forward()).on_board()
            && mv.promotion.is_none()
        {
            mv.promotion = Some(promotion);
        }
        if !planning.legal_from(mv.from).contains(&mv) {
            return Err(Rejection::Illegal);
        }
        let route = planning.path(mv);
        let duration = match piece.kind {
            Kind::King => 0.8,
            Kind::Knight => 1.2,
            _ => route.len() as f64 * 1.2,
        };
        Ok(MovePlan {
            mv,
            route,
            duration,
        })
    }
    /// Planned waypoints (excluding the origin) and travel time for a new
    /// commitment or an appended move. Combat may change the result.
    pub(crate) fn preview(&self, id: u64, mv: Move) -> Option<(Vec<Hex>, u64)> {
        let plan = if self.unit(id).is_some_and(Unit::marching) {
            self.append_plan(id, mv)
        } else {
            self.plan(id, mv)
        }
        .ok()?;
        Some((plan.route.into(), (plan.duration * 1000.).round() as u64))
    }
    pub fn enqueue(&mut self, id: u64, mv: Move) -> Result<(), Rejection> {
        let plan = self.append_plan(id, mv)?;
        self.units
            .iter_mut()
            .find(|u| u.id == id)
            .unwrap()
            .queued
            .push(plan.mv);
        Ok(())
    }
    /// Remove future moves starting at the given zero-based index, inclusive.
    pub fn truncate_queue(&mut self, id: u64, from: usize) -> bool {
        let Some(u) = self
            .units
            .iter_mut()
            .find(|u| u.id == id && from < u.queued.len())
        else {
            return false;
        };
        u.queued.truncate(from);
        true
    }
    /// The most recent automatic continuation that could not start.
    pub fn take_queue_failure(&mut self) -> Option<(Side, Hex)> {
        self.take_timed_queue_failure()
            .map(|(_, side, hex)| (side, hex))
    }
    /// A stable game-time identity lets online clients deduplicate a notice
    /// when a room sends the same failure in multiple private snapshots.
    pub(crate) fn take_timed_queue_failure(&mut self) -> Option<(u64, Side, Hex)> {
        let failure = self.queue_failures.pop();
        self.queue_failures.clear();
        failure
    }
    pub fn submit(&mut self, id: u64, mv: Move) -> Result<(), Rejection> {
        let MovePlan {
            mv,
            route,
            duration,
        } = self.plan(id, mv)?;
        let mut previous = point(mv.from);
        let mut length = 0.;
        for &h in &route {
            let p = point(h);
            length += distance(previous, p);
            previous = p;
        }
        let u = self.units.iter_mut().find(|u| u.id == id).unwrap();
        u.route = route;
        u.goal = Some(mv.to);
        u.speed = length / duration;
        if let Some(kind) = mv.promotion {
            u.promotion = kind;
        }
        self.position.pieces.remove(&mv.from);
        Ok(())
    }
    pub fn set_promotion(&mut self, side: Side, kind: Kind) {
        if Kind::PROMOTIONS.contains(&kind) {
            for u in &mut self.units {
                if u.piece.side == side && !u.marching() {
                    u.promotion = kind;
                }
            }
        }
    }
    pub fn advance(&mut self, ms: u64) {
        if self.outcome != Outcome::Playing {
            return;
        }
        let target = self.now.saturating_add(ms);
        while target - self.simulated >= STEP {
            // With no movers or pending plans, only the quiet-draw boundary can
            // change an idle board. Skip empty ticks, including the countdown.
            if self
                .units
                .iter()
                .all(|u| !u.marching() && u.queued.is_empty())
            {
                self.simulated = (target / STEP * STEP).min(self.last_progress + QUIET);
                self.now = self.simulated;
                self.refresh_outcome();
                if self.outcome != Outcome::Playing {
                    self.expire_events();
                    return;
                }
                break;
            }
            self.simulated += STEP;
            self.now = self.simulated;
            let promoted = if self.now > START_DELAY {
                self.tick()
            } else {
                Vec::new()
            };
            self.refresh_outcome();
            if self.outcome != Outcome::Playing {
                self.expire_events();
                return;
            }
            self.continue_queues(&promoted);
        }
        self.now = target;
        self.expire_events();
    }
    fn expire_events(&mut self) {
        let first = self
            .recent
            .partition_point(|event| self.now - event.at >= EVENT_WINDOW_MS);
        if first > 0 {
            self.recent.drain(..first);
        }
    }
    fn tick(&mut self) -> Vec<u64> {
        let log_start = self.moves.len();
        let snapshot = self.units.clone();
        let dt = STEP as f64 / 1000.;
        for u in &mut self.units {
            if let Some(&next) = u.route.front() {
                let p = point(next);
                let d = distance(u.pos(), p);
                let step = (u.speed * dt).min(d);
                if d > 0.000001 {
                    u.x += (p.0 - u.x) * step / d;
                    u.y += (p.1 - u.y) * step / d;
                }
            }
        }
        let mut casualties = vec![None; snapshot.len()];
        let mut captures = vec![];
        // Compare all moving contacts against the same snapshot. Sweeping
        // prevents a tick's movement from skipping a crossing.
        for i in 0..snapshot.len() {
            for j in i + 1..snapshot.len() {
                let (a, b) = (&snapshot[i], &snapshot[j]);
                if a.piece.side == b.piece.side || (!a.marching() && !b.marching()) {
                    continue;
                }
                let (pa, pb) = (self.units[i].pos(), self.units[j].pos());
                let old = (a.x - b.x, a.y - b.y);
                let delta = ((pa.0 - pb.0) - old.0, (pa.1 - pb.1) - old.1);
                let len = delta.0 * delta.0 + delta.1 * delta.1;
                let t = if len > 0. {
                    (-(old.0 * delta.0 + old.1 * delta.1) / len).clamp(0., 1.)
                } else {
                    0.
                };
                if (old.0 + t * delta.0).hypot(old.1 + t * delta.1) > CONTACT {
                    continue;
                }
                match (a.marching(), b.marching()) {
                    (true, true) => {
                        if a.airborne() || b.airborne() {
                            continue;
                        }
                        for (victim, own, rival) in [(i, a, b), (j, b, a)] {
                            let power = rival.piece.kind.power();
                            match power.cmp(&own.piece.kind.power()) {
                                std::cmp::Ordering::Less => {}
                                std::cmp::Ordering::Equal => {
                                    casualties[victim].get_or_insert(EventKind::Interception);
                                }
                                std::cmp::Ordering::Greater => {
                                    // Attribute one loss to the strongest opponent;
                                    // pair order breaks a tie between equally strong rivals.
                                    if !matches!(casualties[victim], Some(EventKind::Overpowered(kind)) if kind.power() >= power)
                                    {
                                        casualties[victim] =
                                            Some(EventKind::Overpowered(rival.piece.kind));
                                    }
                                }
                            }
                        }
                    }
                    (true, false)
                        if a.route.front() == Some(&b.anchor)
                            && distance(pa, point(b.anchor)) < 0.00001 =>
                    {
                        captures.push((i, j));
                    }
                    (false, true)
                        if b.route.front() == Some(&a.anchor)
                            && distance(pb, point(a.anchor)) < 0.00001 =>
                    {
                        captures.push((j, i));
                    }
                    _ => {}
                }
            }
        }
        // Only a survivor can complete a capture at the occupied waypoint.
        // A newly arrived blocker stops a slide rather than being passed through.
        for (attacker, victim) in captures {
            if casualties[attacker].is_none() {
                casualties[victim] = Some(EventKind::Capture);
                let h = snapshot[victim].anchor;
                self.units[attacker].route.truncate(1);
                self.units[attacker].goal = Some(h);
            }
        }
        let mut casualties = casualties.into_iter();
        self.units.retain(|u| {
            let Some(kind) = casualties.next().unwrap() else {
                return true;
            };
            self.losses[index(u.piece.side)] += 1;
            self.last_progress = self.now;
            BoardEvent {
                at: self.now,
                tile: u.tile(),
                kind,
                piece: u.piece,
            }
            .record(&mut self.moves, &mut self.recent);
            false
        });
        let mut promoted = Vec::new();
        for u in &mut self.units {
            if let Some(&next) = u.route.front()
                && distance(u.pos(), point(next)) < 0.00001
            {
                (u.x, u.y) = point(next);
                u.anchor = next;
                u.route.pop_front();
                if u.piece.kind == Kind::Pawn {
                    self.last_progress = self.now;
                }
                if u.route.is_empty() {
                    u.goal = None;
                    if u.piece.kind == Kind::Pawn
                        && !u.anchor.add(u.piece.side.forward()).on_board()
                    {
                        u.piece.kind = u.promotion;
                        if !u.queued.is_empty() {
                            promoted.push(u.id);
                        }
                        BoardEvent {
                            at: self.now,
                            tile: u.anchor,
                            kind: EventKind::Promotion,
                            piece: u.piece,
                        }
                        .record(&mut self.moves, &mut self.recent);
                    }
                    BoardEvent {
                        at: self.now,
                        tile: u.anchor,
                        kind: EventKind::Arrival,
                        piece: u.piece,
                    }
                    .record(&mut self.moves, &mut self.recent);
                }
            }
        }
        let logged = self.moves.len() - log_start;
        if logged > 0 {
            // Consider only this tick. Typed recent events mirror its log entries.
            let offset = self
                .recent
                .iter()
                .rev()
                .take(logged)
                .position(|event| event.kind != EventKind::Arrival)
                .unwrap_or(0);
            self.compact_history_index = Some(self.moves.len() - 1 - offset);
        }
        self.position.pieces = self
            .units
            .iter()
            .filter(|u| !u.marching())
            .map(|u| (u.anchor, u.piece))
            .collect();
        promoted
    }
    fn continue_queues(&mut self, promoted: &[u64]) {
        // All landings and deaths have returned their power. Try unchanged-cost
        // continuations before promoted ones can spend extra power. Within each
        // group, original ID order keeps contested continuations deterministic.
        for just_promoted in [false, true] {
            for i in 0..self.units.len() {
                let u = &self.units[i];
                if !u.marching()
                    && let Some(&next) = u.queued.first()
                    && promoted.contains(&u.id) == just_promoted
                {
                    if self.submit(u.id, next).is_ok() {
                        self.units[i].queued.remove(0);
                    } else {
                        let side = self.units[i].piece.side;
                        self.queue_failures.retain(|(_, owner, _)| *owner != side);
                        self.queue_failures.push((self.now, side, next.to));
                        self.units[i].queued.clear();
                    }
                }
            }
        }
    }
    fn clear_queues(&mut self) {
        for u in &mut self.units {
            u.queued.clear();
        }
    }
    fn refresh_outcome(&mut self) {
        let has = |s| {
            self.units
                .iter()
                .any(|u| u.piece.side == s && u.piece.kind == Kind::King)
        };
        self.outcome = match (has(Side::White), has(Side::Black)) {
            (false, false) => Outcome::Draw(DRAW_KINGS),
            (false, true) => Outcome::KingCaptured(Side::Black),
            (true, false) => Outcome::KingCaptured(Side::White),
            _ if self.now >= self.last_progress + QUIET => Outcome::Draw(DRAW_QUIET),
            _ => Outcome::Playing,
        };
        if self.outcome != Outcome::Playing {
            self.clear_queues();
        }
    }
    pub fn resign(&mut self, side: Side) {
        if self.outcome == Outcome::Playing {
            self.outcome = Outcome::Resigned(side.other());
            self.clear_queues();
        }
    }
    fn affordable_orders(&self, side: Side) -> impl Iterator<Item = (u64, Move)> + '_ {
        let free = self.power_free(side);
        self.units
            .iter()
            .filter(move |u| u.piece.side == side && !u.marching() && u.piece.kind.power() <= free)
            .flat_map(|u| self.legal_from(u.id).into_iter().map(move |m| (u.id, m)))
    }
    /// Easy voluntarily uses one mover and short, varied legal moves without tactical scoring.
    /// Normal and Hard share the tactical policy; their reaction cadence differs.
    pub fn cpu_move(&self, side: Side, level: CpuLevel) -> Option<(u64, Move)> {
        if level != CpuLevel::Easy {
            return self.ai_move(side);
        }
        if self.now < START_DELAY || self.outcome != Outcome::Playing || self.active(side) > 0 {
            return None;
        }
        let choices: Vec<_> = self
            .affordable_orders(side)
            .filter(|(_, m)| m.from.distance(m.to) <= 2)
            .collect();
        if choices.is_empty() {
            return None;
        }
        let choice =
            (self.now / STEP).wrapping_add(self.moves.len() as u64 * 17) % choices.len() as u64;
        Some(choices[choice as usize])
    }
    pub fn ai_move(&self, side: Side) -> Option<(u64, Move)> {
        if self.now < START_DELAY || self.outcome != Outcome::Playing {
            return None;
        }
        self.affordable_orders(side).max_by_key(|(_, m)| {
            let piece = self.position.pieces[&m.from];
            let mut next = self.position.clone();
            next.pieces.remove(&m.from);
            next.pieces.insert(m.to, piece);
            let capture = self
                .units
                .iter()
                .filter(|u| !u.marching() && u.anchor == m.to)
                .map(|u| u.piece.kind.value())
                .sum::<i32>();
            if self
                .position
                .pieces
                .get(&m.to)
                .is_some_and(|p| p.kind == Kind::King)
            {
                return i32::MAX / 2;
            }
            let danger = if next.attacked(m.to, side.other()) {
                piece.kind.value() / 2
            } else {
                0
            };
            let incoming = next.pieces.iter().any(|(&h, p)| {
                p.side == side && p.kind == Kind::King && self.committed_threat_at(side, h)
            });
            let safety = if next.in_check(side) || incoming {
                -20000
            } else {
                0
            };
            let variety = (m.from.q * 17
                + m.from.r * 31
                + m.to.q * 43
                + m.to.r * 13
                + self.moves.len() as i32 * 7)
                .rem_euclid(23);
            capture - danger + safety + variety + m.promotion.map_or(0, |k| k.value() - 100)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture(extra: &[(i32, i32, Side, Kind)]) -> Game {
        let mut pieces = BTreeMap::from([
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
        ]);
        for &(q, r, side, kind) in extra {
            pieces.insert(Hex::new(q, r), Piece { side, kind });
        }
        let mut g = Game::new(Position { pieces });
        g.advance(START_DELAY);
        g
    }
    fn mv(from: (i32, i32), to: (i32, i32)) -> Move {
        Move {
            from: Hex::new(from.0, from.1),
            to: Hex::new(to.0, to.1),
            promotion: None,
        }
    }
    fn id(g: &Game, side: Side, h: Hex) -> u64 {
        g.units
            .iter()
            .find(|u| u.piece.side == side && u.anchor == h)
            .unwrap()
            .id
    }
    fn command(
        g: &mut Game,
        side: Side,
        from: (i32, i32),
        to: (i32, i32),
    ) -> Result<(), Rejection> {
        g.submit(id(g, side, Hex::new(from.0, from.1)), mv(from, to))
    }
    fn state(g: &Game) -> Vec<(u64, Hex, f64, f64, bool)> {
        g.units
            .iter()
            .map(|u| (u.id, u.anchor, u.x, u.y, u.marching()))
            .collect()
    }
    #[test]
    fn easy_cpu_uses_one_mover_while_harder_levels_use_remaining_power() {
        let mut g = Game::default();
        assert!(g.cpu_move(Side::Black, CpuLevel::Easy).is_none());
        g.advance(START_DELAY);
        let (id, mv) = g.cpu_move(Side::Black, CpuLevel::Easy).unwrap();
        assert!(g.legal_from(id).contains(&mv));
        g.submit(id, mv).unwrap();
        assert!(g.cpu_move(Side::Black, CpuLevel::Easy).is_none());
        assert!(g.cpu_move(Side::Black, CpuLevel::Normal).is_some());
        assert!(g.cpu_move(Side::Black, CpuLevel::Hard).is_some());
        g.advance(2400);
        assert_eq!(g.active(Side::Black), 0);
        assert!(g.cpu_move(Side::Black, CpuLevel::Easy).is_some());
        g.resign(Side::Black);
        assert!(g.cpu_move(Side::Black, CpuLevel::Easy).is_none());
    }
    #[test]
    fn each_side_can_move_six_pawns_but_not_seven_and_landing_refunds_power() {
        let mut g = Game::default();
        assert_eq!(g.power_free(Side::White), 6); // Capacity is independent of the countdown.
        assert_eq!(
            command(&mut g, Side::White, (0, 4), (0, 3)),
            Err(Rejection::Countdown)
        );
        g.advance(START_DELAY);
        for q in -3..=2 {
            let r = 4 - q.max(0);
            command(&mut g, Side::White, (q, r), (q, r - 1)).unwrap();
        }
        let before = state(&g);
        for _ in 0..1000 {
            assert_eq!(
                command(&mut g, Side::White, (-4, 4), (-4, 3)),
                Err(Rejection::Full)
            );
        }
        assert_eq!(state(&g), before);
        assert_eq!(g.active(Side::White), 6);
        assert_eq!(g.power_used(Side::White), 6);
        assert_eq!(g.power_free(Side::White), 0);
        assert_eq!(g.power_free(Side::Black), 6);
        for q in -3..=2 {
            let r = 4 - q.max(0);
            command(&mut g, Side::Black, (-q, -r), (-q, 1 - r)).unwrap();
        }
        assert_eq!(g.orders().len(), 12);
        assert_eq!(g.power_used(Side::Black), 6);
        g.advance(1199);
        assert_eq!(g.power_free(Side::White), 0);
        assert_eq!(g.power_free(Side::Black), 0);
        g.advance(1);
        assert_eq!(g.active(Side::White), 0);
        assert_eq!(g.active(Side::Black), 0);
        assert_eq!(g.power_free(Side::White), 6);
        assert_eq!(g.power_free(Side::Black), 6);
        command(&mut g, Side::White, (0, 3), (0, 2)).unwrap(); // No cooldown.
    }
    #[test]
    fn an_unaffordable_capture_is_still_geometric_and_ai_ranks_only_affordable_orders() {
        let mut g = fixture(&[
            (0, -4, Side::White, Kind::Queen),
            (3, 0, Side::White, Kind::Rook),
            (2, 1, Side::White, Kind::Bishop),
            (-2, 1, Side::White, Kind::Pawn),
        ]);
        let capture = mv((0, -4), (0, -5));
        let queen = id(&g, Side::White, capture.from);
        let pawn = id(&g, Side::White, Hex::new(-2, 1));
        assert_eq!(g.ai_move(Side::White), Some((queen, capture)));
        command(&mut g, Side::White, (3, 0), (3, -2)).unwrap();
        command(&mut g, Side::White, (2, 1), (2, 2)).unwrap();
        assert_eq!(g.power_free(Side::White), 1);
        assert!(g.legal_from(queen).contains(&capture));
        assert!(g.targets(queen).contains(&capture));
        assert_eq!(g.preview(queen, capture), None);
        assert_eq!(g.submit(queen, capture), Err(Rejection::Full));
        for level in [CpuLevel::Normal, CpuLevel::Hard] {
            let (mover, next) = g.cpu_move(Side::White, level).unwrap();
            assert_eq!(mover, pawn);
            assert!(g.preview(mover, next).is_some());
        }
        let (mover, next) = g.ai_move(Side::White).unwrap();
        g.submit(mover, next).unwrap();
        assert_eq!(g.power_free(Side::White), 0);
        assert_eq!(g.ai_move(Side::White), None);
    }
    #[test]
    fn commitment_cannot_be_cancelled_or_redirected_by_spam() {
        let mut a = fixture(&[(0, 3, Side::White, Kind::Rook)]);
        let mut b = fixture(&[(0, 3, Side::White, Kind::Rook)]);
        command(&mut a, Side::White, (0, 3), (0, 0)).unwrap();
        command(&mut b, Side::White, (0, 3), (0, 0)).unwrap();
        let mover = id(&b, Side::White, Hex::new(0, 3));
        for _ in 0..100 {
            for _ in 0..10 {
                let from = b.unit(mover).unwrap().anchor;
                assert_eq!(
                    b.submit(
                        mover,
                        Move {
                            from,
                            to: Hex::new(-2, 3),
                            promotion: None
                        }
                    ),
                    Err(Rejection::Committed)
                );
            }
            a.advance(20);
            b.advance(20);
        }
        assert_eq!(state(&a), state(&b));
        assert_eq!(a.orders()[0].mv.to, Hex::new(0, 0));
    }
    #[test]
    fn queue_edits_are_bounded_and_do_not_change_the_committed_leg() {
        let mut g = fixture(&[(0, 0, Side::White, Kind::Rook)]);
        let first = mv((0, 0), (2, 0));
        let back = mv((2, 0), (0, 0));
        let onward = mv((0, 0), (0, -1));
        let mover = id(&g, Side::White, first.from);
        assert_eq!(g.targets(mover), g.legal_from(mover));
        assert_eq!(g.enqueue(mover, first), Err(Rejection::Illegal));
        assert!(!g.truncate_queue(mover, 0));
        g.submit(mover, first).unwrap();
        g.advance(1200); // The mover's physical anchor is now (1, 0).
        let before = state(&g);
        let eta = g.unit(mover).unwrap().remaining_ms();
        assert!(g.legal_from(mover).is_empty());
        assert_eq!(g.enqueue(mover, first), Err(Rejection::Illegal));
        assert!(g.targets(mover).contains(&back));
        assert_eq!(
            g.preview(mover, back),
            Some((vec![Hex::new(1, 0), back.to], 2400))
        );
        g.enqueue(mover, back).unwrap();
        assert!(g.targets(mover).contains(&onward));
        assert_eq!(g.preview(mover, onward), Some((vec![onward.to], 1200)));
        g.enqueue(mover, onward).unwrap();
        assert_eq!(g.unit(mover).unwrap().queued(), &[back, onward]);
        assert_eq!(
            g.enqueue(mover, mv((0, -1), (0, -2))),
            Err(Rejection::Committed)
        );
        assert!(g.targets(mover).is_empty());
        assert_eq!(g.preview(mover, mv((0, -1), (0, -2))), None);
        assert_eq!(
            g.submit(mover, mv((1, 0), (1, 1))),
            Err(Rejection::Committed)
        );
        assert!(!g.truncate_queue(mover, QUEUE_LIMIT));
        assert!(g.truncate_queue(mover, 1));
        assert_eq!(g.unit(mover).unwrap().queued(), &[back]);
        assert!(g.truncate_queue(mover, 0));
        assert!(g.unit(mover).unwrap().queued().is_empty());
        assert_eq!(state(&g), before);
        let u = g.unit(mover).unwrap();
        assert_eq!((u.goal, u.remaining_ms()), (Some(first.to), eta));
        g.advance(6000);
        assert_eq!(g.unit(mover).unwrap().anchor, first.to);
        assert_eq!(g.active(Side::White), 0);
        assert_eq!(g.enqueue(mover, back), Err(Rejection::Illegal));
        assert_eq!(g.take_queue_failure(), None);
    }
    #[test]
    fn queueing_requires_a_committed_piece_in_active_play() {
        let mut g = Game::default();
        let first = mv((0, 4), (0, 3));
        let next = mv((0, 3), (0, 2));
        let mover = id(&g, Side::White, first.from);
        assert!(g.targets(mover).contains(&first)); // Allow opening preselection.
        assert_eq!(g.enqueue(mover, first), Err(Rejection::Countdown));
        g.advance(START_DELAY);
        g.submit(mover, first).unwrap();
        g.enqueue(mover, next).unwrap();
        g.resign(Side::Black);
        g.advance(10_000);
        let u = g.unit(mover).unwrap();
        assert_eq!(u.goal, Some(first.to));
        assert!(u.queued().is_empty());
        assert!(g.targets(mover).is_empty());
        assert_eq!(g.preview(mover, next), None);
        assert_eq!(g.enqueue(mover, next), Err(Rejection::Finished));
        assert!(!g.truncate_queue(mover, 0));
    }
    #[test]
    fn projected_captures_clear_previously_occupied_tiles_on_return() {
        let mut g = fixture(&[
            (0, 0, Side::White, Kind::Rook),
            (2, 0, Side::Black, Kind::Pawn),
            (2, 2, Side::Black, Kind::Pawn),
        ]);
        let first = mv((0, 0), (2, 0));
        let second = mv((2, 0), (2, 2));
        let back = mv((2, 2), (2, -2));
        let mover = id(&g, Side::White, first.from);
        g.submit(mover, first).unwrap();
        g.enqueue(mover, second).unwrap();
        assert!(g.targets(mover).contains(&back));
        assert_eq!(
            g.preview(mover, back),
            Some(((-2..2).rev().map(|r| Hex::new(2, r)).collect(), 4800))
        );
        g.enqueue(mover, back).unwrap();
        assert_eq!(g.captured_count(Side::Black), 0);
        g.advance(9600);
        assert_eq!(g.captured_count(Side::Black), 2);
        assert_eq!(g.unit(mover).unwrap().anchor, back.to);
        assert_eq!(g.take_queue_failure(), None);
    }
    #[test]
    fn simultaneous_continuations_reserve_lanes_in_unit_id_order() {
        for reverse in [false, true] {
            let mut g = fixture(&[
                (-2, 0, Side::White, Kind::Rook),
                (0, -2, Side::White, Kind::Rook),
            ]);
            let first = mv((-2, 0), (-1, 0));
            let second = mv((0, -2), (0, -1));
            let a = id(&g, Side::White, first.from);
            let b = id(&g, Side::White, second.from);
            let mut plans = [
                (a, first, mv((-1, 0), (0, 0))),
                (b, second, mv((0, -1), (0, 0))),
            ];
            if reverse {
                plans.reverse();
            }
            for (id, first, _) in plans {
                g.submit(id, first).unwrap();
            }
            for (id, _, next) in plans {
                assert_eq!(g.active(Side::White), 2);
                assert_eq!(g.power_free(Side::White), 0);
                assert!(g.targets(id).contains(&next));
                assert!(g.preview(id, next).is_some());
                g.enqueue(id, next).unwrap();
            }
            g.enqueue(b, mv((0, 0), (0, 1))).unwrap();
            let idle = mv((0, 5), (0, 4));
            let king = id(&g, Side::White, idle.from);
            assert!(g.targets(king).contains(&idle));
            assert_eq!(g.enqueue(king, idle), Err(Rejection::Illegal));
            assert_eq!(g.submit(king, idle), Err(Rejection::Full));
            g.advance(1200);
            assert_eq!(g.unit(a).unwrap().goal, Some(Hex::new(0, 0)));
            assert_eq!(g.unit(a).unwrap().remaining_ms(), 1200);
            assert_eq!(g.unit(b).unwrap().anchor, second.to);
            assert!(!g.unit(b).unwrap().marching());
            assert!(g.unit(b).unwrap().queued().is_empty());
            assert_eq!(g.take_queue_failure(), Some((Side::White, Hex::new(0, 0))));
            assert_eq!(g.take_queue_failure(), None);
        }
    }
    #[test]
    fn continuation_targets_the_same_tile_whether_an_enemy_leaves_or_arrives() {
        for enemy_arrives in [false, true] {
            let (origin, destination) = if enemy_arrives {
                ((2, -1), (2, 0))
            } else {
                ((2, 0), (2, 1))
            };
            let mut g = fixture(&[
                (0, 0, Side::White, Kind::Rook),
                (origin.0, origin.1, Side::Black, Kind::Pawn),
            ]);
            let first = mv((0, 0), (1, 0));
            let next = mv((1, 0), (2, 0));
            let mover = id(&g, Side::White, first.from);
            g.submit(mover, first).unwrap();
            g.enqueue(mover, next).unwrap();
            command(&mut g, Side::Black, origin, destination).unwrap();
            g.advance(1200);
            assert_eq!(g.unit(mover).unwrap().goal, Some(next.to));
            assert_eq!(g.captured_count(Side::Black), 0);
            g.advance(1200);
            assert_eq!(g.unit(mover).unwrap().anchor, next.to);
            assert_eq!(g.captured_count(Side::Black), usize::from(enemy_arrives));
            assert_eq!(g.take_queue_failure(), None);
        }
    }
    #[test]
    fn continuation_recomputes_a_bishop_bend_after_simultaneous_landings() {
        let mut g = fixture(&[
            (0, 0, Side::White, Kind::Bishop),
            (3, 1, Side::White, Kind::Knight),
        ]);
        let first = mv((0, 0), (0, 1));
        let next = mv((0, 1), (1, 2));
        let bishop = id(&g, Side::White, first.from);
        g.submit(bishop, first).unwrap();
        assert_eq!(
            g.preview(bishop, next),
            Some((vec![Hex::new(1, 1), next.to], 2400))
        );
        g.enqueue(bishop, next).unwrap();
        command(&mut g, Side::White, (3, 1), (1, 1)).unwrap();
        g.advance(1200);
        assert_eq!(
            g.unit(bishop).unwrap().waypoints().collect::<Vec<_>>(),
            [Hex::new(0, 2), next.to]
        );
        g.advance(2400);
        assert_eq!(g.unit(bishop).unwrap().anchor, next.to);
        assert_eq!(g.take_queue_failure(), None);
    }
    #[test]
    fn newly_blocked_destination_or_path_discards_the_entire_queue() {
        // Friendly occupancy blocks the destination; an enemy on an interior
        // waypoint blocks the path but must not be used as a new destination.
        for (r, side) in [(-3, Side::White), (-2, Side::Black)] {
            let mut g = fixture(&[(0, 0, Side::White, Kind::Rook), (4, r, side, Kind::Knight)]);
            let first = mv((0, 0), (2, 0));
            let next = mv((2, 0), (2, -3));
            let rook = id(&g, Side::White, first.from);
            g.submit(rook, first).unwrap();
            g.enqueue(rook, next).unwrap();
            g.enqueue(rook, mv((2, -3), (1, -3))).unwrap();
            command(&mut g, side, (4, r), (2, r)).unwrap();
            g.advance(1200);
            assert_eq!(g.unit(rook).unwrap().queued().len(), 2);
            assert_eq!(g.take_queue_failure(), None);
            g.advance(1200);
            let u = g.unit(rook).unwrap();
            assert_eq!(u.anchor, first.to);
            assert!(!u.marching());
            assert!(u.queued().is_empty());
            assert_eq!(g.take_queue_failure(), Some((Side::White, next.to)));
            command(&mut g, side, (2, r), (4, r)).unwrap();
            g.advance(6000);
            assert_eq!(g.unit(rook).unwrap().anchor, first.to);
            assert_eq!(g.losses, [0, 0]);
            assert_eq!(g.take_queue_failure(), None);
        }
    }
    #[test]
    fn adjacent_idle_pieces_do_not_fight_or_move_automatically() {
        let mut g = fixture(&[
            (0, 0, Side::White, Kind::Pawn),
            (1, 0, Side::Black, Kind::Pawn),
            (0, 2, Side::White, Kind::Rook),
            (-1, 0, Side::Black, Kind::Bishop),
        ]);
        let before = state(&g);
        g.advance(20000);
        assert_eq!(state(&g), before);
        assert!(g.moves.is_empty());
        assert!(g.orders().is_empty());
    }
    #[test]
    fn off_board_and_extreme_destinations_are_rejected_without_mutating_the_game() {
        let mut g = fixture(&[
            (0, 0, Side::White, Kind::Pawn),
            (2, 0, Side::Black, Kind::Pawn),
        ]);
        let before = state(&g);
        for side in [Side::White, Side::Black] {
            let from = if side == Side::White {
                Hex::new(0, 0)
            } else {
                Hex::new(2, 0)
            };
            let mover = id(&g, side, from);
            for to in [
                Hex::new(i32::MAX, i32::MAX),
                Hex::new(i32::MIN, i32::MIN),
                Hex::new(i32::MIN, 0),
                Hex::new(0, i32::MIN),
                Hex::new(0, i32::MAX),
                Hex::new(6, 0),
                Hex::new(5, 1),
            ] {
                assert_eq!(
                    g.submit(
                        mover,
                        Move {
                            from,
                            to,
                            promotion: None
                        }
                    ),
                    Err(Rejection::Illegal)
                );
                assert!(!to.on_board());
                assert_eq!(state(&g), before);
            }
        }
    }
    #[test]
    fn every_piece_has_its_own_chess_geometry() {
        let center = Hex::new(0, 0);
        for (kind, count, power) in [
            (Kind::King, 6, 2),
            (Kind::Pawn, 3, 1),
            (Kind::Bishop, 18, 2),
            (Kind::Knight, 12, 2),
            (Kind::Rook, 30, 3),
            (Kind::Queen, 36, 4),
        ] {
            assert_eq!(kind.power(), power);
            let p = Position {
                pieces: [(
                    center,
                    Piece {
                        side: Side::White,
                        kind,
                    },
                )]
                .into_iter()
                .collect(),
            };
            let moves = p.legal_from(center);
            assert_eq!(moves.len(), count, "{}", kind.name());
            for m in moves {
                match kind {
                    Kind::Pawn | Kind::King => assert_eq!(center.distance(m.to), 1),
                    Kind::Bishop => assert!(center.distance(m.to) <= 2),
                    Kind::Knight => assert_eq!(center.distance(m.to), 2),
                    _ => {}
                }
            }
        }
    }
    #[test]
    fn a_pawn_captures_a_stationary_queen_only_at_the_occupied_waypoint() {
        let mut g = fixture(&[
            (0, 0, Side::White, Kind::Pawn),
            (0, -1, Side::Black, Kind::Queen),
        ]);
        command(&mut g, Side::White, (0, 0), (0, -1)).unwrap();
        g.advance(1199);
        assert_eq!(g.captured_count(Side::Black), 0);
        assert_eq!(g.power_free(Side::White), 5);
        g.advance(1);
        assert_eq!(g.captured_count(Side::Black), 1);
        assert_eq!(g.power_free(Side::White), 6);
        assert_eq!(g.position.pieces[&Hex::new(0, -1)].kind, Kind::Pawn);
        let event = g.recent_events().next().unwrap();
        assert_eq!(event.kind, EventKind::Capture);
        assert_eq!(event.piece.kind, Kind::Queen);
        command(&mut g, Side::White, (0, -1), (0, -2)).unwrap();
    }
    #[test]
    fn resolved_events_share_the_game_clock_and_age_out_without_trimming_the_log() {
        let mut g = fixture(&[
            (0, 0, Side::White, Kind::Rook),
            (1, 0, Side::Black, Kind::Pawn),
            (2, 0, Side::White, Kind::Pawn),
        ]);
        command(&mut g, Side::White, (0, 0), (1, 0)).unwrap();
        g.advance(1199);
        assert_eq!(g.recent_events().count(), 0);
        g.advance(1);
        let captured = Hex::new(1, 0);
        let landed_at = g.now();
        assert_eq!(
            g.recent_events()
                .map(|event| (event.kind, event.tile, event.at))
                .collect::<Vec<_>>(),
            [
                (EventKind::Capture, captured, landed_at),
                (EventKind::Arrival, captured, landed_at)
            ]
        );
        assert_eq!(g.compact_history_event(), Some(&g.moves[0]));
        command(&mut g, Side::White, (2, 0), (2, -1)).unwrap();
        g.advance(1200);
        assert_eq!(
            g.recent_events()
                .map(BoardEvent::message)
                .collect::<Vec<_>>(),
            g.moves
        );
        assert_eq!(g.compact_history_event(), Some(&g.moves[2]));
        g.advance(EVENT_WINDOW_MS - 1200 - 1);
        assert_eq!(g.recent_events().count(), 3);
        g.advance(1);
        let event = g.recent_events().next().unwrap();
        assert_eq!(g.recent_events().count(), 1);
        assert_eq!((event.tile, event.at), (Hex::new(2, -1), landed_at + 1200));
        g.advance(1200);
        assert_eq!(g.recent_events().count(), 0);
        assert_eq!(g.moves.len(), 3);
        assert_eq!(g.compact_history_event(), Some(&g.moves[2]));
    }
    #[test]
    fn opposing_crossings_are_symmetric_and_dead_pieces_cannot_resurrect() {
        for reverse in [false, true] {
            let mut g = fixture(&[
                (-1, 0, Side::White, Kind::Rook),
                (1, 0, Side::Black, Kind::Rook),
            ]);
            let mut orders = [
                (Side::White, (-1, 0), (0, 0)),
                (Side::Black, (1, 0), (0, 0)),
            ];
            if reverse {
                orders.reverse();
            }
            for (side, from, to) in orders {
                command(&mut g, side, from, to).unwrap();
            }
            g.advance(5000);
            assert_eq!(g.losses, [1, 1]);
            assert_eq!(g.units.len(), 2);
            assert!(g.orders().is_empty());
        }
    }
    #[test]
    fn unequal_clashes_refund_only_the_loser_and_leave_the_winners_route_and_queue_unchanged() {
        let extra = [
            (1, 0, Side::Black, Kind::Rook),
            (0, 1, Side::White, Kind::Pawn),
        ];
        let first = mv((1, 0), (-2, 0));
        let next = mv((-2, 0), (-2, -1));
        let third = mv((-2, -1), (-1, -1));
        let mut unopposed = fixture(&extra);
        let rook = id(&unopposed, Side::Black, first.from);
        let pawn = id(&unopposed, Side::White, Hex::new(0, 1));
        unopposed.submit(rook, first).unwrap();
        unopposed.advance(1200);
        let expected = unopposed.unit(rook).unwrap();
        for reverse in [false, true] {
            let mut g = fixture(&extra);
            let mut orders = [(rook, first), (pawn, mv((0, 1), (0, 0)))];
            if reverse {
                orders.reverse();
            }
            for (id, order) in orders {
                g.submit(id, order).unwrap();
            }
            g.enqueue(rook, next).unwrap();
            g.enqueue(rook, third).unwrap();
            g.enqueue(pawn, mv((0, 0), (0, -1))).unwrap();
            assert_eq!(g.power_free(Side::White), 5);
            assert_eq!(g.power_free(Side::Black), 3);
            g.advance(1200);
            assert_eq!(g.losses, [1, 0]);
            assert!(g.unit(pawn).is_none());
            assert_eq!(g.power_free(Side::White), 6);
            assert_eq!(g.power_free(Side::Black), 3);
            let u = g.unit(rook).unwrap();
            assert_eq!((u.pos(), u.speed), (expected.pos(), expected.speed));
            assert_eq!((u.goal, u.remaining_ms()), (Some(first.to), 2400));
            assert!(u.waypoints().eq(expected.waypoints()));
            assert_eq!(u.queued(), &[next, third]);
            let events = g.recent_events().collect::<Vec<_>>();
            assert_eq!(events.len(), 1);
            assert_eq!(events[0].kind, EventKind::Overpowered(Kind::Rook));
            assert_eq!(events[0].piece.kind, Kind::Pawn);
            assert_eq!(events[0].message(), "Black Rook beat White Pawn near f6");
            assert_eq!(g.compact_history_event(), Some(&g.moves[0]));
            g.advance(2400);
            assert_eq!(g.unit(rook).unwrap().goal, Some(next.to));
            assert_eq!(g.unit(rook).unwrap().queued(), &[third]);
            assert_eq!(g.power_free(Side::Black), 3);
            g.advance(2400);
            assert_eq!(g.unit(rook).unwrap().anchor, third.to);
            assert_eq!(g.power_free(Side::Black), 6);
            assert_eq!(g.take_queue_failure(), None);
        }
    }
    #[test]
    fn equal_power_trades_even_between_different_ranks() {
        let mut g = fixture(&[(1, -4, Side::White, Kind::Bishop)]);
        command(&mut g, Side::White, (1, -4), (1, -5)).unwrap();
        g.advance(400);
        command(&mut g, Side::Black, (0, -5), (1, -5)).unwrap();
        g.advance(800);
        assert_eq!(g.losses, [1, 1]);
        assert_eq!(g.power_free(Side::White), 6);
        assert_eq!(g.power_free(Side::Black), 6);
        assert_eq!(g.outcome, Outcome::KingCaptured(Side::White));
        assert_eq!(g.recent_events().count(), 2);
        assert!(g.recent_events().all(|e| e.kind == EventKind::Interception));
    }
    #[test]
    fn losing_a_moving_king_to_a_stronger_piece_ends_the_game() {
        let mut g = fixture(&[(1, -4, Side::White, Kind::Queen)]);
        let queen = id(&g, Side::White, Hex::new(1, -4));
        command(&mut g, Side::White, (1, -4), (1, -5)).unwrap();
        g.advance(400);
        command(&mut g, Side::Black, (0, -5), (1, -5)).unwrap();
        g.advance(800);
        assert_eq!(g.outcome, Outcome::KingCaptured(Side::White));
        assert_eq!(g.losses, [0, 1]);
        assert!(g.unit(queen).unwrap().marching());
        let events: Vec<_> = g.recent_events().collect();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].piece.kind, Kind::King);
        assert_eq!(events[0].kind, EventKind::Overpowered(Kind::Queen));
        assert_eq!(g.power_free(Side::Black), 6);
        assert_eq!(g.power_free(Side::White), 2);
    }
    #[test]
    fn simultaneous_unequal_clashes_resolve_before_the_royal_result() {
        let extra = [
            (1, -4, Side::White, Kind::Queen),
            (-1, 4, Side::Black, Kind::Rook),
        ];
        let mut a = fixture(&extra);
        let mut b = fixture(&extra);
        for (g, reverse) in [(&mut a, false), (&mut b, true)] {
            let mut attacks = [
                (Side::White, (1, -4), (1, -5)),
                (Side::Black, (-1, 4), (-1, 5)),
            ];
            let mut escapes = [
                (Side::Black, (0, -5), (1, -5)),
                (Side::White, (0, 5), (-1, 5)),
            ];
            if reverse {
                attacks.reverse();
                escapes.reverse();
            }
            for (side, from, to) in attacks {
                command(g, side, from, to).unwrap();
            }
            g.advance(400);
            for (side, from, to) in escapes {
                command(g, side, from, to).unwrap();
            }
        }
        a.advance(800);
        for _ in 0..160 {
            b.advance(5);
        }
        assert_eq!(
            a.outcome,
            Outcome::Draw("Both kings captured simultaneously")
        );
        assert_eq!(a.outcome, b.outcome);
        assert_eq!(a.losses, [1, 1]);
        assert_eq!(a.power_used(Side::White), 4);
        assert_eq!(a.power_used(Side::Black), 3);
        let events: Vec<_> = a.recent_events().collect();
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].at, events[1].at);
        assert_eq!(events[0].kind, EventKind::Overpowered(Kind::Queen));
        assert_eq!(events[1].kind, EventKind::Overpowered(Kind::Rook));
        assert_eq!(state(&a), state(&b));
        assert_eq!(a.now(), b.now());
        assert!(a.recent_events().eq(b.recent_events()));
    }
    #[test]
    fn friendly_destinations_and_bishop_paths_are_reserved() {
        let mut g = fixture(&[
            (0, 0, Side::White, Kind::Bishop),
            (3, -1, Side::White, Kind::Rook),
        ]);
        command(&mut g, Side::White, (0, 0), (2, -1)).unwrap();
        assert_eq!(
            command(&mut g, Side::White, (3, -1), (2, -1)),
            Err(Rejection::Illegal)
        );
        assert_eq!(g.active(Side::White), 1);
    }
    #[test]
    fn newly_arrived_enemy_does_not_reopen_a_reserved_friendly_lane() {
        let mut g = fixture(&[
            (0, 0, Side::White, Kind::Rook),
            (-2, 3, Side::White, Kind::Rook),
            (2, 3, Side::Black, Kind::Knight),
        ]);
        command(&mut g, Side::White, (0, 0), (0, 4)).unwrap();
        command(&mut g, Side::Black, (2, 3), (0, 3)).unwrap();
        g.advance(1200);
        assert_eq!(g.position.pieces[&Hex::new(0, 3)].side, Side::Black);
        assert_eq!(
            command(&mut g, Side::White, (-2, 3), (0, 3)),
            Err(Rejection::Illegal)
        );
        g.advance(3600);
        assert_eq!(
            g.position.pieces.len(),
            g.units.iter().filter(|u| !u.marching()).count()
        );
    }
    #[test]
    fn intervening_blockers_stop_walks_but_not_knight_jumps() {
        let mut p = Position {
            pieces: [
                (
                    Hex::new(0, 0),
                    Piece {
                        side: Side::White,
                        kind: Kind::Bishop,
                    },
                ),
                (
                    Hex::new(1, 0),
                    Piece {
                        side: Side::White,
                        kind: Kind::Pawn,
                    },
                ),
                (
                    Hex::new(1, -1),
                    Piece {
                        side: Side::Black,
                        kind: Kind::Pawn,
                    },
                ),
            ]
            .into_iter()
            .collect(),
        };
        assert!(!p.legal_from(Hex::new(0, 0)).contains(&mv((0, 0), (2, -1))));
        p.pieces.get_mut(&Hex::new(0, 0)).unwrap().kind = Kind::Knight;
        assert!(p.legal_from(Hex::new(0, 0)).contains(&mv((0, 0), (2, -1))));
    }
    #[test]
    fn knight_vaults_a_stationary_enemy_without_capturing_it() {
        let mut g = fixture(&[
            (0, 0, Side::White, Kind::Knight),
            (0, 1, Side::Black, Kind::Pawn),
        ]);
        command(&mut g, Side::White, (0, 0), (0, 2)).unwrap();
        g.advance(2000);
        assert_eq!(g.losses, [0, 0]);
        assert_eq!(
            g.unit(id(&g, Side::White, Hex::new(0, 2))).unwrap().anchor,
            Hex::new(0, 2)
        );
    }
    #[test]
    fn knights_ignore_moving_clashes_in_the_air_but_use_power_near_landing() {
        let mut g = fixture(&[
            (0, 0, Side::White, Kind::Knight),
            (1, 1, Side::Black, Kind::Rook),
        ]);
        command(&mut g, Side::Black, (1, 1), (-1, 1)).unwrap();
        g.advance(600);
        command(&mut g, Side::White, (0, 0), (0, 2)).unwrap();
        g.advance(600);
        let knight = id(&g, Side::White, Hex::new(0, 0));
        assert!(distance(g.unit(knight).unwrap().pos(), point(Hex::new(0, 1))) < 0.00001);
        assert_eq!(g.losses, [0, 0]);
        g.advance(1200);
        assert_eq!(g.unit(knight).unwrap().anchor, Hex::new(0, 2));
        assert_eq!(g.losses, [0, 0]);

        let mut g = fixture(&[
            (0, 0, Side::White, Kind::Knight),
            (1, 2, Side::Black, Kind::Rook),
        ]);
        command(&mut g, Side::White, (0, 0), (0, 2)).unwrap();
        command(&mut g, Side::Black, (1, 2), (0, 2)).unwrap();
        g.advance(1200);
        assert_eq!(g.losses, [1, 0]);
        assert_eq!(g.position.pieces[&Hex::new(0, 2)].kind, Kind::Rook);
        let event = g.recent_events().next().unwrap();
        assert_eq!(event.kind, EventKind::Overpowered(Kind::Rook));
        assert_eq!(event.piece.kind, Kind::Knight);
    }
    #[test]
    fn vacated_knight_origin_can_be_occupied_without_losing_identity() {
        let mut g = fixture(&[
            (0, 0, Side::White, Kind::Knight),
            (0, -1, Side::Black, Kind::King),
        ]);
        g.units.retain(|u| u.anchor != Hex::new(0, -5));
        g.position.pieces.remove(&Hex::new(0, -5));
        let knight = id(&g, Side::White, Hex::new(0, 0));
        command(&mut g, Side::White, (0, 0), (0, 2)).unwrap();
        command(&mut g, Side::Black, (0, -1), (0, 0)).unwrap();
        g.advance(800);
        assert!(g.unit(knight).unwrap().marching());
        assert_eq!(g.position.pieces[&Hex::new(0, 0)].side, Side::Black);
        g.advance(400);
        assert!(g.unit(knight).is_some());
        assert_eq!(g.position.pieces.len(), 3);
    }
    #[test]
    fn king_escape_is_physical_not_a_health_check() {
        let mut g = fixture(&[(0, -3, Side::White, Kind::Rook)]);
        command(&mut g, Side::White, (0, -3), (0, -5)).unwrap();
        command(&mut g, Side::Black, (0, -5), (1, -5)).unwrap();
        g.advance(3000);
        assert_eq!(g.outcome, Outcome::Playing);
        assert_eq!(g.losses, [0, 0]);
    }
    #[test]
    fn simultaneous_king_crossing_draws_and_freezes_the_game() {
        let mut g = Game::new(Position {
            pieces: [
                (
                    Hex::new(0, 0),
                    Piece {
                        side: Side::White,
                        kind: Kind::King,
                    },
                ),
                (
                    Hex::new(1, 0),
                    Piece {
                        side: Side::Black,
                        kind: Kind::King,
                    },
                ),
            ]
            .into_iter()
            .collect(),
        });
        g.advance(START_DELAY);
        command(&mut g, Side::White, (0, 0), (1, 0)).unwrap();
        command(&mut g, Side::Black, (1, 0), (0, 0)).unwrap();
        g.advance(2000);
        assert_eq!(
            g.outcome,
            Outcome::Draw("Both kings captured simultaneously")
        );
        let before = state(&g);
        let now = g.now();
        g.advance(10000);
        assert_eq!(state(&g), before);
        assert_eq!(g.now(), now);
    }
    #[test]
    fn bot_takes_a_winning_king_capture_even_if_the_square_is_defended() {
        let mut g = Game::new(Position {
            pieces: [
                (
                    Hex::new(0, 0),
                    Piece {
                        side: Side::White,
                        kind: Kind::King,
                    },
                ),
                (
                    Hex::new(1, 0),
                    Piece {
                        side: Side::Black,
                        kind: Kind::King,
                    },
                ),
                (
                    Hex::new(2, 0),
                    Piece {
                        side: Side::Black,
                        kind: Kind::Queen,
                    },
                ),
            ]
            .into_iter()
            .collect(),
        });
        g.advance(START_DELAY);
        let (_, m) = g.ai_move(Side::White).unwrap();
        assert_eq!(m.to, Hex::new(1, 0));
    }
    #[test]
    fn promotion_is_committed_with_the_move() {
        let mut g = fixture(&[(-2, -2, Side::White, Kind::Pawn)]);
        let mover = id(&g, Side::White, Hex::new(-2, -2));
        g.submit(
            mover,
            Move {
                from: Hex::new(-2, -2),
                to: Hex::new(-2, -3),
                promotion: Some(Kind::Knight),
            },
        )
        .unwrap();
        assert_eq!(g.orders()[0].mv.promotion, Some(Kind::Knight));
        g.set_promotion(Side::White, Kind::Queen);
        assert_eq!(g.unit(mover).unwrap().promoting_to(), Some(Kind::Knight));
        g.advance(1200);
        assert_eq!(g.unit(mover).unwrap().piece.kind, Kind::Knight);
        let events: Vec<_> = g.recent_events().collect();
        assert_eq!(events[0].kind, EventKind::Promotion);
        assert_eq!(events[0].tile, Hex::new(-2, -3));
        assert_eq!(events[0].at, g.now());
        assert!(events[0].message().contains("promoted to Knight"));
        assert_eq!(g.moves[0], events[0].message());
        assert_eq!(events[1].kind, EventKind::Arrival);
        assert_eq!(g.compact_history_event(), Some(&g.moves[0]));
        g.advance(EVENT_WINDOW_MS);
        assert_eq!(g.recent_events().count(), 0);
        assert_eq!(g.compact_history_event(), Some(&g.moves[0]));
    }
    #[test]
    fn continuations_use_both_queued_and_committed_promotion_choices() {
        for already_committed in [false, true] {
            let mut g = fixture(&[(-2, -1, Side::White, Kind::Pawn)]);
            let first = mv((-2, -1), (-2, -2));
            let promote = Move {
                promotion: Some(Kind::Knight),
                ..mv((-2, -2), (-2, -3))
            };
            let jump = mv((-2, -3), (0, -3));
            let pawn = id(&g, Side::White, first.from);
            g.submit(pawn, first).unwrap();
            if already_committed {
                g.advance(1200);
                g.submit(pawn, promote).unwrap();
            } else {
                assert_eq!(
                    g.enqueue(
                        pawn,
                        Move {
                            promotion: Some(Kind::King),
                            ..promote
                        }
                    ),
                    Err(Rejection::Illegal)
                );
                assert!(g.targets(pawn).contains(&promote));
                g.enqueue(pawn, promote).unwrap();
                assert_eq!(g.unit(pawn).unwrap().promoting_to(), None);
            }
            assert_eq!(g.unit(pawn).unwrap().piece.kind, Kind::Pawn);
            assert_eq!(g.unit(pawn).unwrap().planned_piece().kind, Kind::Knight);
            assert!(g.targets(pawn).contains(&jump));
            assert_eq!(g.preview(pawn, jump), Some((vec![jump.to], 1200)));
            g.enqueue(pawn, jump).unwrap();
            g.set_promotion(Side::White, Kind::Queen);
            if !already_committed {
                g.advance(1200);
            }
            assert_eq!(g.unit(pawn).unwrap().promoting_to(), Some(Kind::Knight));
            assert_eq!(g.unit(pawn).unwrap().queued(), &[jump]);
            g.advance(1200);
            assert_eq!(g.unit(pawn).unwrap().piece.kind, Kind::Knight);
            assert_eq!(g.unit(pawn).unwrap().goal, Some(jump.to));
            let promoted: Vec<_> = g
                .recent_events()
                .filter(|e| e.kind == EventKind::Promotion)
                .collect();
            assert_eq!(promoted.len(), 1);
            assert_eq!((promoted[0].tile, promoted[0].at), (promote.to, g.now()));
            g.advance(1200);
            assert_eq!(g.unit(pawn).unwrap().anchor, jump.to);
            assert_eq!(g.take_queue_failure(), None);
        }
    }
    #[test]
    fn a_promoting_pawn_still_clashes_as_a_pawn_before_landing() {
        let mut g = fixture(&[
            (-2, -2, Side::White, Kind::Pawn),
            (-1, -3, Side::Black, Kind::Bishop),
        ]);
        let pawn = id(&g, Side::White, Hex::new(-2, -2));
        command(&mut g, Side::White, (-2, -2), (-2, -3)).unwrap();
        assert_eq!(g.unit(pawn).unwrap().promoting_to(), Some(Kind::Queen));
        command(&mut g, Side::Black, (-1, -3), (-2, -3)).unwrap();
        g.advance(1200);
        assert!(g.unit(pawn).is_none());
        assert_eq!(g.position.pieces[&Hex::new(-2, -3)].kind, Kind::Bishop);
        let events: Vec<_> = g.recent_events().collect();
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].kind, EventKind::Overpowered(Kind::Bishop));
        assert_eq!(events[0].piece.kind, Kind::Pawn);
        assert_eq!(events[1].kind, EventKind::Arrival);
    }
    #[test]
    fn promotion_changes_the_cost_only_when_the_next_leg_starts() {
        for (kind, continues) in [(Kind::Bishop, true), (Kind::Rook, false)] {
            let mut g = fixture(&[
                (-2, -2, Side::White, Kind::Pawn),
                (3, -2, Side::White, kind),
            ]);
            let promote = mv((-2, -2), (-2, -3));
            let next = mv((-2, -3), (-1, -3));
            let pawn = id(&g, Side::White, promote.from);
            command(&mut g, Side::White, (3, -2), (3, 0)).unwrap();
            g.submit(pawn, promote).unwrap();
            assert_eq!(g.unit(pawn).unwrap().promoting_to(), Some(Kind::Queen));
            assert_eq!(g.power_used(Side::White), 1 + kind.power());
            assert!(g.preview(pawn, next).is_some());
            g.enqueue(pawn, next).unwrap();
            g.enqueue(pawn, mv((-1, -3), (-1, -2))).unwrap();
            assert_eq!(g.power_used(Side::White), 1 + kind.power());
            g.advance(1200);
            let u = g.unit(pawn).unwrap();
            assert_eq!(u.piece.kind, Kind::Queen);
            assert_eq!(u.anchor, promote.to);
            if continues {
                assert_eq!(u.goal, Some(next.to));
                assert_eq!(u.queued().len(), 1);
                assert_eq!(g.power_used(Side::White), 6);
                assert_eq!(g.take_queue_failure(), None);
            } else {
                assert!(!u.marching());
                assert!(u.queued().is_empty());
                assert_eq!(g.power_used(Side::White), 3);
                assert_eq!(g.take_queue_failure(), Some((Side::White, next.to)));
                g.advance(1200);
                assert!(!g.unit(pawn).unwrap().marching()); // No automatic retry.
                g.submit(pawn, next).unwrap();
                assert_eq!(g.power_used(Side::White), 4);
            }
        }
    }
    #[test]
    fn simultaneous_promotions_do_not_take_power_from_an_existing_continuation() {
        for (first_kind, first_continues) in [(Kind::Queen, false), (Kind::Bishop, true)] {
            for reverse in [false, true] {
                let mut g = fixture(&[
                    (-3, -1, Side::White, Kind::Pawn),
                    (-2, -2, Side::White, Kind::Pawn),
                    (2, 0, Side::White, Kind::Rook),
                ]);
                let mut plans = [
                    (
                        Move {
                            promotion: Some(first_kind),
                            ..mv((-3, -1), (-3, -2))
                        },
                        mv((-3, -2), (-3, -1)),
                    ),
                    (
                        Move {
                            promotion: Some(Kind::Knight),
                            ..mv((-2, -2), (-2, -3))
                        },
                        mv((-2, -3), (0, -3)),
                    ),
                    (mv((2, 0), (3, 0)), mv((3, 0), (4, 0))),
                ];
                let [a, b, rook] = plans.map(|(first, _)| id(&g, Side::White, first.from));
                assert!(a < b && b < rook);
                if reverse {
                    plans.reverse();
                }
                for (first, next) in plans {
                    let mover = id(&g, Side::White, first.from);
                    g.submit(mover, first).unwrap();
                    g.enqueue(mover, next).unwrap();
                }
                assert_eq!(g.power_used(Side::White), 5);
                g.advance(1200);
                assert_eq!(g.unit(rook).unwrap().goal, Some(Hex::new(4, 0)));
                assert_eq!(g.unit(a).unwrap().piece.kind, first_kind);
                assert_eq!(g.unit(b).unwrap().piece.kind, Kind::Knight);
                assert_eq!(g.unit(a).unwrap().marching(), first_continues);
                assert_eq!(g.unit(b).unwrap().marching(), !first_continues);
                assert_eq!(g.power_used(Side::White), 5);
                let failed = if first_continues {
                    Hex::new(0, -3)
                } else {
                    Hex::new(-3, -1)
                };
                assert_eq!(g.take_queue_failure(), Some((Side::White, failed)));
            }
        }
    }
    #[test]
    fn previews_match_committed_waypoints_and_actual_arrivals() {
        let ray: &[(i32, i32)] = &[(1, 0), (2, 0), (3, 0)];
        for (kind, from, to, expected_route, duration) in [
            (Kind::King, (0, 5), (0, 4), &[(0, 4)][..], 800),
            (Kind::Knight, (0, 0), (2, 0), &[(2, 0)][..], 1200),
            (Kind::Pawn, (0, 0), (0, -1), &[(0, -1)][..], 1200),
            (Kind::Bishop, (0, 0), (1, 1), &[(0, 1), (1, 1)][..], 2400),
            (Kind::Rook, (0, 0), (3, 0), ray, 3600),
            (Kind::Queen, (0, 0), (3, 0), ray, 3600),
        ] {
            let mut extra = vec![];
            if kind != Kind::King {
                extra.push((from.0, from.1, Side::White, kind));
            }
            if kind == Kind::Bishop {
                extra.push((1, 0, Side::White, Kind::Pawn)); // Force the other bend.
            } else if kind == Kind::Queen {
                extra.push((to.0, to.1, Side::Black, Kind::Pawn)); // Capture on arrival.
            }
            let mut g = fixture(&extra);
            let mv = mv(from, to);
            let mover = id(&g, Side::White, mv.from);
            let before = state(&g);
            let position = g.position.pieces.clone();
            let (route, eta) = g.preview(mover, mv).unwrap();
            assert_eq!(
                route,
                expected_route
                    .iter()
                    .map(|&(q, r)| Hex::new(q, r))
                    .collect::<Vec<_>>(),
                "{kind:?}"
            );
            assert_eq!(route.last(), Some(&mv.to));
            assert_eq!(eta, duration);
            assert_eq!(state(&g), before);
            assert_eq!(g.position.pieces, position);
            assert_eq!(g.now(), START_DELAY);
            assert!(g.moves.is_empty());
            assert_eq!(g.recent_events().count(), 0);

            g.submit(mover, mv).unwrap();
            let u = g.unit(mover).unwrap();
            assert_eq!(u.waypoints().collect::<Vec<_>>(), route);
            assert_eq!(u.remaining_ms(), eta);
            assert!(g.preview(mover, mv).is_none());
            g.advance(duration - 20);
            assert_eq!(g.unit(mover).unwrap().remaining_ms(), 20);
            assert_eq!(g.active(Side::White), 1, "{kind:?}");
            g.advance(20);
            assert_eq!(g.unit(mover).unwrap().remaining_ms(), 0);
            assert_eq!(g.active(Side::White), 0, "{kind:?}");
            assert_eq!(g.position.pieces[&Hex::new(to.0, to.1)].kind, kind);
        }
    }
    #[test]
    fn preview_respects_countdown_reservations_capacity_and_finish() {
        let mut g = Game::default();
        let first = mv((0, 4), (0, 3));
        let first_id = id(&g, Side::White, first.from);
        assert_eq!(g.preview(first_id, first), None);
        g.advance(START_DELAY);
        assert_eq!(g.preview(first_id, first), Some((vec![first.to], 1200)));
        assert_eq!(g.preview(first_id, mv((0, 4), (0, 5))), None);
        g.submit(first_id, first).unwrap();
        let second = mv((1, 3), (1, 2));
        let second_id = id(&g, Side::White, second.from);
        assert_eq!(g.preview(second_id, mv((1, 3), (0, 3))), None);
        g.submit(second_id, second).unwrap();
        for q in [-4, -3, -2, 2] {
            let r = 4 - q.max(0);
            command(&mut g, Side::White, (q, r), (q, r - 1)).unwrap();
        }
        assert_eq!(g.power_free(Side::White), 0);
        let third = mv((-1, 4), (-1, 3));
        let third_id = id(&g, Side::White, third.from);
        assert!(g.legal_from(third_id).contains(&third));
        assert_eq!(g.preview(third_id, third), None);
        g.advance(1200);
        assert_eq!(g.preview(third_id, third), Some((vec![third.to], 1200)));
        g.resign(Side::Black);
        assert_eq!(g.preview(third_id, third), None);
    }
    #[test]
    fn winning_capture_leaves_the_attacker_landed_and_no_order_in_flight() {
        let mut g = fixture(&[(0, -4, Side::White, Kind::Queen)]);
        let queen = id(&g, Side::White, Hex::new(0, -4));
        command(&mut g, Side::White, (0, -4), (0, -5)).unwrap();
        g.enqueue(queen, mv((0, -5), (1, -5))).unwrap();
        g.advance(1180);
        assert_eq!(g.outcome, Outcome::Playing);
        g.advance(20);
        assert_eq!(g.outcome, Outcome::KingCaptured(Side::White));
        assert_eq!(g.unit(queen).unwrap().pos(), point(Hex::new(0, -5)));
        assert!(g.unit(queen).unwrap().queued().is_empty());
        assert_eq!(g.active(Side::White), 0);
        assert!(g.orders().is_empty());
        assert_eq!(g.take_queue_failure(), None);
        let resolved: Vec<_> = g.recent_events().copied().collect();
        assert_eq!(resolved[0].kind, EventKind::Capture);
        assert_eq!(resolved[0].at, g.now());
        g.advance(2 * EVENT_WINDOW_MS);
        assert_eq!(g.now(), resolved[0].at);
        assert!(g.recent_events().eq(resolved.iter()));
    }
    #[test]
    fn fixed_step_chunking_does_not_change_chained_moves_or_captures() {
        let extra = [
            (-2, 0, Side::White, Kind::Rook),
            (2, 0, Side::Black, Kind::Pawn),
        ];
        let mut a = fixture(&extra);
        let mut b = fixture(&extra);
        let rook = id(&a, Side::White, Hex::new(-2, 0));
        let second = mv((0, 0), (2, 0));
        let third = mv((2, 0), (2, 1));
        for g in [&mut a, &mut b] {
            g.submit(rook, mv((-2, 0), (0, 0))).unwrap();
            g.enqueue(rook, second).unwrap();
            g.enqueue(rook, third).unwrap();
            assert_eq!(g.unit(rook).unwrap().remaining_ms(), 2400);
        }
        a.advance(6125);
        for _ in 0..480 {
            b.advance(5);
        }
        assert_eq!(b.active(Side::White), 1);
        assert_eq!(b.unit(rook).unwrap().goal, Some(second.to));
        assert_eq!(b.unit(rook).unwrap().queued(), &[third]);
        for _ in 0..480 {
            b.advance(5);
        }
        assert_eq!(b.active(Side::White), 1);
        assert_eq!(b.unit(rook).unwrap().goal, Some(third.to));
        assert_eq!(b.unit(rook).unwrap().remaining_ms(), 1200);
        assert!(!b.position.pieces.contains_key(&second.to));
        assert_eq!(
            b.recent_events()
                .find(|e| e.kind == EventKind::Capture)
                .unwrap()
                .at,
            START_DELAY + 4800
        );
        for _ in 0..265 {
            b.advance(5);
        }
        assert_eq!(a.now(), b.now());
        assert_eq!(a.captured_count(Side::Black), 1);
        assert_eq!(a.active(Side::White), 0);
        assert_eq!(a.unit(rook).unwrap().anchor, third.to);
        assert_eq!(a.recent_events().last().unwrap().at, START_DELAY + 6000);
        assert_eq!(state(&a), state(&b));
        assert_eq!(a.moves, b.moves);
        assert!(a.recent_events().eq(b.recent_events()));
        assert_eq!(a.take_queue_failure(), None);
        assert_eq!(b.take_queue_failure(), None);
    }
    #[test]
    fn bots_never_exceed_power_and_preserve_material_and_unique_stationary_cells() {
        let mut g = Game::default();
        g.advance(START_DELAY);
        for _ in 0..1000 {
            for side in [Side::White, Side::Black] {
                if let Some((id, m)) = g.ai_move(side) {
                    g.submit(id, m).unwrap();
                }
                assert!(g.power_used(side) <= POWER_LIMIT);
            }
            g.advance(100);
            assert_eq!(
                g.position.pieces.len(),
                g.units.iter().filter(|u| !u.marching()).count()
            );
            assert_eq!(g.units.len() + g.losses.iter().sum::<usize>(), 36);
            for u in &g.units {
                assert!(u.tile().on_board());
                assert!(u.x.is_finite() && u.y.is_finite());
            }
        }
        assert!(!g.moves.is_empty());
    }
    #[test]
    fn corner_king_can_evade_a_committed_attack_after_a_half_second_response() {
        for target in [(-1, -4), (1, -5)] {
            let mut g = fixture(&[(0, -4, Side::White, Kind::Queen)]);
            let king = id(&g, Side::Black, Hex::new(0, -5));
            command(&mut g, Side::White, (0, -4), (0, -5)).unwrap();
            g.advance(500);
            command(&mut g, Side::Black, (0, -5), target).unwrap();
            g.advance(800);
            assert_eq!(g.outcome, Outcome::Playing, "escape={target:?}");
            assert_eq!(g.unit(king).unwrap().anchor, Hex::new(target.0, target.1));
            assert_eq!(g.captured_count(Side::Black), 0);
        }
    }
    #[test]
    fn full_power_clearance_maneuver_creates_a_royal_escape_without_castling_rules() {
        let mut g = fixture(&[
            (0, -4, Side::White, Kind::Queen),
            (1, -5, Side::Black, Kind::Queen),
            (-1, -4, Side::Black, Kind::Bishop),
        ]);
        let king = id(&g, Side::Black, Hex::new(0, -5));
        let queen = id(&g, Side::Black, Hex::new(1, -5));
        command(&mut g, Side::White, (0, -4), (0, -5)).unwrap();
        g.advance(500);
        assert_eq!(
            command(&mut g, Side::Black, (0, -5), (1, -5)),
            Err(Rejection::Illegal)
        );
        command(&mut g, Side::Black, (1, -5), (1, -4)).unwrap();
        command(&mut g, Side::Black, (0, -5), (1, -5)).unwrap();
        assert_eq!(g.active(Side::Black), 2);
        assert_eq!(g.power_free(Side::Black), 0);
        assert_eq!(
            command(&mut g, Side::Black, (-1, -4), (-1, -3)),
            Err(Rejection::Full)
        );
        g.advance(800);
        assert_eq!(g.outcome, Outcome::Playing);
        assert_eq!(g.unit(king).unwrap().anchor, Hex::new(1, -5));
        assert!(g.unit(queen).unwrap().marching());
        assert_eq!(g.position.pieces[&Hex::new(1, -5)].kind, Kind::King);
        assert_eq!(g.units.len(), 5);
    }
    #[test]
    fn interception_log_uses_physical_location_instead_of_old_waypoints() {
        let mut g = fixture(&[
            (0, 0, Side::White, Kind::Rook),
            (0, 4, Side::Black, Kind::Rook),
        ]);
        command(&mut g, Side::White, (0, 0), (0, 4)).unwrap();
        command(&mut g, Side::Black, (0, 4), (0, 0)).unwrap();
        let white = id(&g, Side::White, Hex::new(0, 0));
        let black = id(&g, Side::Black, Hex::new(0, 4));
        g.enqueue(white, mv((0, 4), (-1, 4))).unwrap();
        g.enqueue(black, mv((0, 0), (1, 0))).unwrap();
        g.advance(3000);
        assert!(g.unit(white).is_none());
        assert!(g.unit(black).is_none());
        assert_eq!(g.take_queue_failure(), None);
        let tile = Hex::new(0, 2);
        let location = tile.label();
        let events: Vec<_> = g.recent_events().collect();
        assert_eq!(events.len(), 2);
        assert!(events.iter().all(|event| {
            event.kind == EventKind::Interception && event.tile == tile && event.at < g.now()
        }));
        assert_eq!(g.moves.len(), 2);
        assert!(
            g.moves
                .iter()
                .all(|line| line.contains("intercepted near") && line.ends_with(&location))
        );
        assert_eq!(g.captured_count(Side::White), 1);
        assert_eq!(g.captured_count(Side::Black), 1);
    }
    #[test]
    fn late_blocker_stops_a_slide_at_capture_and_releases_the_unused_lane() {
        let mut g = fixture(&[
            (0, 0, Side::White, Kind::Rook),
            (2, 3, Side::Black, Kind::Knight),
        ]);
        let rook = id(&g, Side::White, Hex::new(0, 0));
        command(&mut g, Side::White, (0, 0), (0, 4)).unwrap();
        let next = mv((0, 4), (1, 4));
        g.enqueue(rook, next).unwrap();
        g.enqueue(rook, mv((1, 4), (1, 3))).unwrap();
        command(&mut g, Side::Black, (2, 3), (0, 3)).unwrap();
        g.advance(3580);
        assert_eq!(g.captured_count(Side::Black), 0);
        assert_eq!(g.active(Side::White), 1);
        g.advance(20);
        assert_eq!(g.captured_count(Side::Black), 1);
        assert_eq!(g.unit(rook).unwrap().anchor, Hex::new(0, 3));
        assert_eq!(g.active(Side::White), 0);
        assert!(g.unit(rook).unwrap().waypoints().next().is_none());
        assert!(g.unit(rook).unwrap().queued().is_empty());
        assert_eq!(g.take_queue_failure(), Some((Side::White, next.to)));
        command(&mut g, Side::White, (0, 5), (0, 4)).unwrap();
        g.advance(800);
        assert_eq!(g.unit(rook).unwrap().anchor, Hex::new(0, 3));
    }
    #[test]
    fn seeded_mixed_play_preserves_material_reservations_and_board_projection() {
        for seed in 1..=24 {
            let mut random = seed as u64;
            let mut roll = || {
                random = random
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                random >> 32
            };
            let mut g = Game::default();
            g.advance(START_DELAY);
            for turn in 0..1500 {
                if g.outcome != Outcome::Playing {
                    break;
                }
                let sides = if roll() % 2 == 0 {
                    [Side::White, Side::Black]
                } else {
                    [Side::Black, Side::White]
                };
                for side in sides {
                    let ready: Vec<u64> = g
                        .units
                        .iter()
                        .filter(|u| {
                            u.piece.side == side
                                && !u.marching()
                                && u.piece.kind.power() <= g.power_free(side)
                        })
                        .map(|u| u.id)
                        .collect();
                    if !ready.is_empty() {
                        let mover = ready[roll() as usize % ready.len()];
                        let moves = g.legal_from(mover);
                        if !moves.is_empty() {
                            g.submit(mover, moves[roll() as usize % moves.len()])
                                .unwrap();
                        }
                    }
                    assert!(g.power_used(side) <= POWER_LIMIT, "seed={seed} turn={turn}");
                    let mut reserved = BTreeSet::new();
                    for u in g.units.iter().filter(|u| u.piece.side == side) {
                        for &h in &u.route {
                            assert!(
                                reserved.insert(h),
                                "shared friendly lane: seed={seed} turn={turn} tile={h:?}"
                            );
                        }
                    }
                }
                g.advance([20, 40, 100, 200][roll() as usize % 4]);
                let stationary: Vec<_> = g.units.iter().filter(|u| !u.marching()).collect();
                assert_eq!(
                    g.position.pieces.len(),
                    stationary.len(),
                    "seed={seed} turn={turn}"
                );
                let expected: BTreeMap<_, _> =
                    stationary.iter().map(|u| (u.anchor, u.piece)).collect();
                assert_eq!(g.position.pieces, expected, "seed={seed} turn={turn}");
                assert_eq!(g.units.len() + g.losses.iter().sum::<usize>(), 36);
                assert_eq!(
                    g.units.iter().map(|u| u.id).collect::<BTreeSet<_>>().len(),
                    g.units.len()
                );
                assert!(
                    g.units
                        .iter()
                        .all(|u| u.x.is_finite() && u.y.is_finite() && u.tile().on_board())
                );
            }
        }
    }
    #[test]
    fn bot_defends_against_an_incoming_king_capture_instead_of_grabbing_material() {
        let mut g = fixture(&[
            (0, -3, Side::White, Kind::Queen),
            (3, -3, Side::Black, Kind::Rook),
            (3, -2, Side::White, Kind::Pawn),
        ]);
        command(&mut g, Side::White, (0, -3), (0, -5)).unwrap();
        let (mover, mv) = g.ai_move(Side::Black).unwrap();
        assert_eq!(g.unit(mover).unwrap().piece.kind, Kind::King);
        assert!(!g.committed_threat_at(Side::Black, mv.to));
        g.submit(mover, mv).unwrap();
        g.advance(800);
        assert_eq!(g.outcome, Outcome::Playing);
        assert!(!g.king_in_danger(Side::Black));
    }
    #[test]
    fn king_warning_survives_attack_commitment_but_allows_an_escape() {
        let mut g = fixture(&[(0, 3, Side::Black, Kind::Rook)]);
        assert!(g.king_in_danger(Side::White));
        command(&mut g, Side::Black, (0, 3), (0, 5)).unwrap();
        assert!(!g.position.in_check(Side::White));
        assert!(g.king_in_danger(Side::White));
        command(&mut g, Side::White, (0, 5), (1, 4)).unwrap();
        g.advance(800);
        assert!(!g.king_in_danger(Side::White));
        assert_eq!(g.outcome, Outcome::Playing);
    }
    #[test]
    fn quiet_draw_preempts_a_same_tick_continuation() {
        let mut g = fixture(&[(0, 0, Side::White, Kind::Rook)]);
        g.advance(QUIET - 1200);
        let first = mv((0, 0), (1, 0));
        let rook = id(&g, Side::White, first.from);
        g.submit(rook, first).unwrap();
        g.enqueue(rook, mv((1, 0), (2, 0))).unwrap();
        g.advance(2400);
        assert!(matches!(g.outcome, Outcome::Draw(_)));
        assert_eq!(g.now(), START_DELAY + QUIET);
        let u = g.unit(rook).unwrap();
        assert_eq!(u.anchor, first.to);
        assert!(!u.marching());
        assert!(u.queued().is_empty());
        assert_eq!(g.take_queue_failure(), None);
    }
    #[test]
    fn quiet_draw_and_resignation_freeze_without_passive_combat() {
        let mut g = fixture(&[]);
        g.advance(QUIET - 20);
        assert_eq!(g.outcome, Outcome::Playing);
        g.advance(20);
        assert!(matches!(g.outcome, Outcome::Draw(_)));
        let mut g = fixture(&[]);
        g.resign(Side::White);
        let now = g.now();
        g.advance(10000);
        assert_eq!(g.now(), now);
        assert_eq!(g.outcome, Outcome::Resigned(Side::Black));
    }
}
