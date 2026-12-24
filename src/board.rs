//! The shared table surface and tactical overlays.
use crate::game::{
    BoardEvent, EDGES, EventKind, Game, Hex, Kind, Move, Outcome, Piece, RADIUS, Side, Unit,
};
use crate::{
    ACCENT, App, BLUE, CORNER_HEIGHT, CORNER_WIDTH, Canvas, GOLD, Layout, Modal, PIECE_DIAMETER,
    SQRT3, TEXT, WARNING, piece_cell, seconds_label,
};
use raylib::prelude::*;
use std::{collections::BTreeMap, sync::OnceLock};

const TILE_COLORS: [Color; 3] = [
    Color::new(147, 158, 148, 255), // sage
    Color::new(168, 170, 161, 255), // stone
    Color::new(125, 140, 148, 255), // slate; still light enough for ink pieces
];
const INK: Color = Color::new(12, 21, 30, 255);
const GROUT: Color = Color::new(92, 102, 99, 255);
const PLAN: Color = Color::new(236, 242, 235, 255);
const LEGAL: [Color; 2] = [ACCENT, BLUE];
const WAITING: [Color; 2] = [
    Color::new(172, 197, 181, 255),
    Color::new(179, 192, 212, 255),
];
const COMMITTED: [Color; 2] = [GOLD, BLUE];

// The board is an exact flat-top hex mesh. Store its perimeter in lattice
// coordinates first so adjacent vertices join exactly, even at reentrant corners.
const CORNERS: [(i32, i32); 6] = [(2, 0), (1, 1), (-1, 1), (-2, 0), (-1, -1), (1, -1)];

fn tiles() -> impl Iterator<Item = Hex> {
    (-RADIUS..=RADIUS)
        .flat_map(|q| (-RADIUS..=RADIUS).map(move |r| Hex::new(q, r)))
        .filter(|h| h.on_board())
}

fn exterior(h: Hex, edge: usize) -> bool {
    !h.add(EDGES[(edge + 1) % 6]).on_board()
}

fn lattice((x, y): (i32, i32)) -> Vector2 {
    Vector2::new(x as f32 * 0.5, y as f32 * SQRT3 * 0.5)
}

fn normal(edge: Vector2) -> Vector2 {
    Vector2::new(edge.y, -edge.x).normalized()
}

fn perimeter_walk() -> Vec<Vector2> {
    let mut outline = BTreeMap::new();
    for h in tiles() {
        let vertex = |i: usize| (3 * h.q + CORNERS[i].0, 2 * h.r + h.q + CORNERS[i].1);
        for i in 0..6 {
            if exterior(h, i) {
                outline.insert(vertex(i), vertex((i + 1) % 6));
            }
        }
    }
    let mut current = *outline.first_key_value().unwrap().0;
    let mut walk = Vec::with_capacity(outline.len());
    while let Some(next) = outline.remove(&current) {
        walk.push(lattice(current));
        current = next;
    }
    debug_assert!(outline.is_empty());
    walk
}

struct RimEdge {
    a: Vector2,
    b: Vector2,
    a_miter: Vector2,
    b_miter: Vector2,
    normal: Vector2,
}

fn perimeter() -> &'static [RimEdge] {
    static EDGES: OnceLock<Vec<RimEdge>> = OnceLock::new();
    EDGES.get_or_init(|| {
        let vertices = perimeter_walk();
        let n = vertices.len();
        (0..n)
            .map(|i| {
                let a = vertices[i];
                let b = vertices[(i + 1) % n];
                let outward = normal(b - a);
                let miter = |other: Vector2| (outward + other) / (1. + outward.dot(other));
                RimEdge {
                    a,
                    b,
                    a_miter: miter(normal(a - vertices[(i + n - 1) % n])),
                    b_miter: miter(normal(vertices[(i + 2) % n] - b)),
                    normal: outward,
                }
            })
            .collect()
    })
}

fn quad(d: &mut Canvas<'_, '_>, a: Vector2, b: Vector2, c: Vector2, e: Vector2, tint: Color) {
    let cross = (b.x - a.x) * (e.y - a.y) - (b.y - a.y) * (e.x - a.x);
    // Raylib expects counterclockwise triangles in screen coordinates.
    let strip = if cross < 0. {
        [a, b, e, c]
    } else {
        [a, e, b, c]
    };
    d.draw_triangle_strip(&strip, tint);
}

fn rim_profile(r: f32) -> (f32, f32) {
    ((r * 0.065).clamp(1.0, 3.8), (r * 0.06).clamp(1.0, 3.5))
}

fn surface(d: &mut Canvas<'_, '_>, l: Layout) {
    let r = l.radius;
    let (rim, thickness) = rim_profile(r);
    let drop = Vector2::new(0., thickness);
    let zero = Vector2::zero();
    for edge in perimeter() {
        let a = |outset, offset| l.center + edge.a * r + edge.a_miter * outset + offset;
        let b = |outset, offset| l.center + edge.b * r + edge.b_miter * outset + offset;
        // Feather out the contact shadow beneath the edge.
        for (outset, opacity) in [(rim + 3., 0.12), (rim + 1.5, 0.19)] {
            quad(
                d,
                a(0., zero),
                b(0., zero),
                b(outset, drop * 1.3),
                a(outset, drop * 1.3),
                INK.alpha(opacity),
            );
        }
        if edge.normal.y > 0. {
            quad(
                d,
                a(rim, zero),
                b(rim, zero),
                b(rim, drop),
                a(rim, drop),
                Color::new(58, 60, 56, 255),
            );
        }
    }
    for edge in perimeter() {
        let a = l.center + edge.a * r;
        let b = l.center + edge.b * r;
        let light = -edge.normal.dot(Vector2::new(0.06, 0.10));
        quad(
            d,
            a,
            b,
            b + edge.b_miter * rim,
            a + edge.a_miter * rim,
            Color::new(111, 111, 102, 255).brightness(light),
        );
    }
    for h in tiles() {
        // Slight overlap avoids exposing the illustration at subpixel seams.
        d.draw_poly(l.point(h, false), 6, r + 0.12, 0., GROUT);
    }
}

struct MovePreview {
    id: u64,
    piece: Piece, // Kind on arrival, including the hovered order's promotion.
    from: Hex,
    to: Hex,
    waypoints: Vec<Hex>,
    duration_ms: u64,
    follow_up: bool,
}

impl MovePreview {
    fn ghost_visible(&self, game: &Game) -> bool {
        // A return to this mover's vacated tile can still be rehearsed, but
        // never put a ghost over an actual enemy (especially a king).
        game.units()
            .iter()
            .all(|u| u.id == self.id || u.tile() != self.to)
    }
}

fn desktop_keyboard(app: &App) -> bool {
    app.online_side().is_none() && !app.ai
}

fn hovered_order(app: &App, l: Layout, hover: Option<Hex>) -> Option<MovePreview> {
    if l.touch || !app.online_can_input() || app.modal != Modal::None {
        return None;
    }
    // Only the local Black player rehearses from the keyboard cursor; don't
    // let its parked position pop up during White play or any online match.
    let black_cursor =
        (desktop_keyboard(app) && app.inspected == Side::Black).then_some(app.black_cursor);
    [(app.pointer_side(), hover), (Side::Black, black_cursor)]
        .into_iter()
        .find_map(|(side, target)| {
            let to = target?;
            if !app.can_target(side) {
                return None;
            }
            let u = app.selected_unit(side)?;
            let choice = app.promotion[side_index(side)];
            let mv = *app
                .targets(side)
                .iter()
                .find(|m| m.to == to && m.promotion.is_none_or(|kind| kind == choice))?;
            let (waypoints, duration_ms) = app.game.preview(u.id, mv)?;
            let mut piece = u.planned_piece();
            if let Some(kind) = mv.promotion {
                piece.kind = kind;
            }
            Some(MovePreview {
                id: u.id,
                piece,
                from: mv.from,
                to,
                waypoints,
                duration_ms,
                follow_up: u.marching(),
            })
        })
}

fn side_index(side: Side) -> usize {
    usize::from(side == Side::Black)
}

struct Dashes {
    width: f32,
    pace: f32,
    end: f32,
    tint: Color,
}

impl Dashes {
    fn segment(&self, d: &mut Canvas<'_, '_>, from: Vector2, to: Vector2) {
        let delta = to - from;
        let count = (delta.length() / self.pace).round().max(1.) as i32;
        let step = delta / count as f32;
        for i in 0..count {
            let a = from + step * (i as f32 + 0.14);
            let b = from + step * (i as f32 + self.end);
            d.draw_line_ex(a, b, self.width + 1.8, INK.alpha(0.82));
            d.draw_line_ex(a, b, self.width, self.tint);
        }
    }
}

fn dashed_path(d: &mut Canvas<'_, '_>, l: Layout, flip: bool, preview: &MovePreview) {
    let style = Dashes {
        width: (l.radius * 0.044).clamp(1.5, 2.8),
        pace: (l.radius * 0.34).clamp(9., 16.),
        end: 0.81,
        tint: PLAN.alpha(0.93),
    };
    let mut from = l.point(preview.from, flip);
    for &tile in &preview.waypoints {
        let to = l.point(tile, flip);
        style.segment(d, from, to);
        from = to;
    }
}

fn queued_legs(selected: [Option<&Unit>; 2]) -> impl Iterator<Item = (Side, usize, Move)> + '_ {
    selected
        .into_iter()
        .flatten()
        .filter(|u| u.marching())
        .flat_map(|u| {
            u.queued()
                .iter()
                .copied()
                .enumerate()
                .map(move |(i, mv)| (u.piece.side, i, mv))
        })
}

fn queue_segment(l: Layout, flip: bool, side: Side, index: usize, mv: Move) -> (Vector2, Vector2) {
    let from = l.point(mv.from, flip);
    let to = l.point(mv.to, flip);
    // Use the same perpendicular even on the return trip. Separate both
    // numbered legs and both players, leaving committed travel at the center.
    let across = normal(if mv.from < mv.to {
        to - from
    } else {
        from - to
    });
    let spacing = (l.radius * 0.19).max(3.3);
    let sign = if side == Side::White { 1. } else { -1. };
    let offset = across * (spacing * (index + 1) as f32 * sign);
    (from + offset, to + offset)
}

pub(super) fn queue_badge(l: Layout, flip: bool, side: Side, tile: Hex) -> (Vector2, f32) {
    // The lower corners leave pieces, the lateral committed arrowheads, and
    // the king's warning badge at the upper right unobscured.
    let sign = if (side == Side::Black) != flip {
        1.
    } else {
        -1.
    };
    let r = l.radius;
    let center = l.point(tile, flip) + Vector2::new(sign * 0.46, 0.54) * r;
    (center, (r * 0.17).clamp(5.5, 8.5))
}

fn draw_queue_badge(d: &mut Canvas<'_, '_>, l: Layout, flip: bool, side: Side, i: usize, to: Hex) {
    let (p, r) = queue_badge(l, flip, side, to);
    let text = if i == 0 { "1" } else { "2" };
    let size = (r * 1.65).round().max(10.) as i32;
    d.draw_circle_v(p, r + 0.9, INK);
    d.draw_circle_v(p, r, LEGAL[side_index(side)]);
    d.draw_text(
        text,
        (p.x - d.measure_text(text, size) as f32 / 2.).round() as i32,
        (p.y - size as f32 / 2.).round() as i32,
        size,
        INK,
    );
}

fn capture_target(app: &App, u: &Unit, to: Hex) -> bool {
    // Occupants taken by earlier legs are gone in the append projection.
    app.game.position.pieces.contains_key(&to)
        && (!u.marching()
            || (u.waypoints().last() != Some(to) && u.queued().iter().all(|mv| mv.to != to)))
}

fn ghost_piece(d: &mut Canvas<'_, '_>, piece: Piece, p: Vector2, r: f32) {
    let atlas = d.pieces;
    let size = PIECE_DIAMETER * r;
    d.draw_texture_pro(
        atlas,
        piece_cell(piece),
        Rectangle::new(p.x - size / 2., p.y - size / 2., size, size),
        Vector2::zero(),
        0.,
        Color::WHITE.alpha(0.54),
    );
}

fn tag_position(
    l: Layout,
    destination: Vector2,
    approach: Vector2,
    size: Vector2,
    pieces: &[(Vector2, f32)],
) -> Option<Rectangle> {
    // Hex vertices sit between sprites. Try those pockets first, favouring the
    // far side of the destination rather than laying the tag over the route.
    let half = size / 2.;
    let (w, h) = (l.width as f32, l.height as f32);
    [1., 1.24, 1.48]
        .into_iter()
        .flat_map(|reach| {
            CORNERS
                .map(lattice)
                .map(move |direction| (reach, direction))
        })
        .filter_map(|(reach, direction)| {
            let center = destination + direction * l.radius * reach;
            let top_left = center - half;
            let end = center + half;
            if top_left.x < 6.
                || top_left.y < 6.
                || end.x > w - 6.
                || end.y > h - 6.
                || ((top_left.x <= CORNER_WIDTH || end.x >= w - CORNER_WIDTH)
                    && (top_left.y <= CORNER_HEIGHT || end.y >= h - CORNER_HEIGHT))
            {
                return None;
            }
            let overlap = pieces
                .iter()
                .map(|(p, radius)| {
                    let dx = ((center.x - p.x).abs() - half.x).max(0.);
                    let dy = ((center.y - p.y).abs() - half.y).max(0.);
                    (radius - dx.hypot(dy)).max(0.)
                })
                .sum::<f32>();
            let penalty = overlap * 4. + reach * 2. - direction.dot(approach);
            Some((
                penalty,
                Rectangle::new(top_left.x, top_left.y, size.x, size.y),
            ))
        })
        .min_by(|(a, _), (b, _)| a.total_cmp(b))
        .map(|(_, rect)| rect)
}

fn draw_eta(
    d: &mut Canvas<'_, '_>,
    app: &App,
    l: Layout,
    preview: &MovePreview,
    selected: [Option<&Unit>; 2],
) {
    let mut label = seconds_label(preview.duration_ms);
    if preview.follow_up {
        label.push_str(" leg");
    }
    let size = (l.radius * 0.29).clamp(12., 17.) as i32;
    let dimensions = Vector2::new(d.measure_text(&label, size) as f32 + 10., size as f32 + 5.);
    let to = l.point(preview.to, app.flip);
    let via = preview
        .waypoints
        .iter()
        .rev()
        .nth(1)
        .copied()
        .unwrap_or(preview.from);
    let approach = (to - l.point(via, app.flip)).normalized();
    let mut pieces: Vec<_> = app
        .game
        .units()
        .iter()
        .map(|u| {
            let (q, r) = u.axial();
            let radius = if u.marching() { 0.72 } else { 0.58 } * l.radius;
            (l.fractional(q, r, app.flip), radius)
        })
        .collect();
    // Protect both the ghost/capture ring and the cursor at the destination.
    pieces.push((to, l.radius * 0.72));
    pieces.extend(queued_legs(selected).map(|(side, _, mv)| queue_badge(l, app.flip, side, mv.to)));
    if let Some(rect) = tag_position(l, to, approach, dimensions, &pieces) {
        d.draw_rectangle_rounded(rect, 0.45, 6, Color::new(26, 34, 34, 248));
        d.draw_text(
            &label,
            (rect.x + 5.).round() as i32,
            (rect.y + 2.5).round() as i32,
            size,
            PLAN,
        );
    }
}

const SIDES: [Side; 2] = [Side::White, Side::Black];

fn shown_selections(app: &App, l: Layout) -> [Option<&Unit>; 2] {
    SIDES.map(|side| {
        let shows_side = if let Some(own) = app.online_side() {
            own == side
        } else {
            (!l.touch || app.touch_side == side) && (side == Side::White || !app.ai)
        };
        app.selected_unit(side).filter(|_| shows_side)
    })
}

pub(super) fn draw(
    app: &App,
    d: &mut Canvas<'_, '_>,
    l: Layout,
    hover: Option<Hex>,
    danger: [bool; 2],
) {
    let r = l.radius;
    let point = |h| l.point(h, app.flip);
    let position = |u: &Unit| {
        let (q, r) = u.axial();
        l.fractional(q, r, app.flip)
    };
    let selected = shown_selections(app, l);
    let input = app.online_can_input() && app.modal == Modal::None;
    // Idle pieces need enough power; a follow-up is only a plan, so its
    // targets remain ready even with no power free.
    let ready = SIDES.map(|side| input && app.can_target(side));
    let threats = |h| {
        app.game
            .position
            .pieces
            .get(&h)
            .is_some_and(|p| p.kind == Kind::King && danger[usize::from(p.side == Side::Black)])
    };
    let preview = hovered_order(app, l, hover);
    let ghost = preview
        .as_ref()
        .filter(|order| order.ghost_visible(&app.game));
    surface(d, l);
    let face = r - (r * 0.021).clamp(0.43, 1.4);
    for h in tiles() {
        let p = point(h);
        let index = (h.q - h.r).rem_euclid(3) as usize;
        let v = (p - l.center) / r;
        let mut color = TILE_COLORS[index].brightness(-0.003 * (v.x + v.y));
        if threats(h) {
            color = color.lerp(Color::new(169, 82, 77, 255), 0.65);
        } else if !l.touch && input && !app.frozen() && hover == Some(h) {
            color = color.lerp(PLAN, 0.17);
        }
        d.draw_poly(p, 6, face, 0., color);
    }

    for (tile, effect) in effects(&app.game) {
        draw_effect(d, point(tile), r, effect);
    }
    // These are links between ordered destinations, not reserved lanes.
    // Only the hovered append uses live planned waypoints, just like an idle
    // preview. A queued bend can take a different lane when it executes.
    for (side, i, mv) in queued_legs(selected) {
        let (from, to) = queue_segment(l, app.flip, side, i, mv);
        Dashes {
            width: (r * 0.038).clamp(1.35, 2.4),
            pace: (r * 0.32).clamp(6.5, 13.),
            end: 0.65,
            tint: WAITING[side_index(side)].alpha(0.90),
        }
        .segment(d, from, to);
    }

    let moving = || app.game.units().iter().filter(|u| u.marching());
    // Lay all dark cases before their colored cores, keeping crossings legible.
    let route_width = (r * 0.07).max(1.7);
    for casing in [true, false] {
        for u in moving() {
            let tint = COMMITTED[usize::from(u.piece.side == Side::Black)];
            let (width, color) = if casing {
                (route_width + 2.4, INK)
            } else {
                (route_width, tint)
            };
            // Physical positions are canonical; anchors are just waypoints.
            let mut from = position(u);
            for h in u.waypoints() {
                let to = point(h);
                d.draw_line_ex(from, to, width, color);
                d.draw_circle_v(to, width / 2., color);
                from = to;
            }
        }
    }

    // Put the narrow dashes over the route lines so even a shared lane keeps
    // its rehearsal; the gaps show the live line. Every piece draws above both.
    if let Some(preview) = &preview {
        dashed_path(d, l, app.flip, preview);
    }
    for u in app.game.units().iter().filter(|u| !u.marching()) {
        let p = position(u);
        let side = side_index(u.piece.side);
        if selected[side].is_some_and(|s| s.id == u.id) {
            selection(d, p, r, LEGAL[side]);
        }
        d.piece(u.piece, p, r);
    }

    let mut pocket_targets = Vec::new();
    for h in tiles() {
        let p = point(h);
        let targets = SIDES.map(|side| {
            selected[side_index(side)]
                .filter(|_| app.targets(side).iter().any(|m| m.to == h))
                .map(|u| capture_target(app, u, h))
        });
        for (i, capture) in targets.into_iter().enumerate() {
            let Some(capture) = capture else { continue };
            if ghost.is_some_and(|g| g.to == h && side_index(g.piece.side) == i) {
                continue;
            }
            let other = targets[1 - i];
            let right = (i == 1) != app.flip;
            let sign = if right { 1. } else { -1. };
            let tint = if ready[i] { LEGAL[i] } else { WAITING[i] };
            if !capture
                && selected[i].is_some_and(Unit::marching)
                && app.game.units().iter().any(|u| u.tile() == h)
            {
                // A projected-empty target can still have real art at its
                // center: a prior capture or the selected mover now leaving.
                pocket_targets.push((p + Vector2::new(sign * 0.32, -0.61) * r, ready[i], tint));
                continue;
            }
            let offset = if !capture && other == Some(false) {
                Vector2::new(sign * 0.30, 0.) * r
            } else {
                Vector2::zero()
            };
            let case = match (capture, other) {
                (true, Some(true)) => Target::SharedCapture { right },
                (true, _) => Target::Capture,
                (false, _) => Target::Empty,
            };
            legal_target(d, p + offset, r, case, ready[i], tint);
        }
    }

    if let Some(ghost) = ghost {
        ghost_piece(d, ghost.piece, point(ghost.to), r);
    }

    // Movers sit above stationary art and legal markers, including while crossing.
    for u in moving() {
        let p = position(u);
        let tint = COMMITTED[usize::from(u.piece.side == Side::Black)];
        d.draw_circle_v(p, r * 0.71, Color::new(79, 91, 94, 247));
        ring(d, p, r * 0.67, (r * 0.065).max(1.25), tint);
        d.piece(u.piece, p, r);
    }

    for (p, ready, tint) in pocket_targets {
        legal_target(d, p, r, Target::Empty, ready, tint);
    }

    for u in moving() {
        if let Some(goal) = u.waypoints().last() {
            let side = usize::from(u.piece.side == Side::Black);
            // Opposing orders can share a destination. Their arrowheads sit on
            // opposite rims, not in the middle where a piece could hide them.
            endpoint(d, point(goal), r, COMMITTED[side], (side == 1) != app.flip);
        }
    }

    // Selection belongs to the piece, not its route or a stationary preview.
    // Draw these above all committed art, even when two orders cross.
    for u in selected.into_iter().flatten().filter(|u| u.marching()) {
        selection(d, position(u), r, LEGAL[side_index(u.piece.side)]);
    }

    for (side, i, mv) in queued_legs(selected) {
        draw_queue_badge(d, l, app.flip, side, i, mv.to);
    }

    for &tile in app
        .game
        .position
        .pieces
        .keys()
        .filter(|&&tile| threats(tile))
    {
        warning(d, point(tile), r);
    }
    if !l.touch && desktop_keyboard(app) && !app.frozen() && app.game.outcome == Outcome::Playing {
        let p = point(app.black_cursor);
        // Small lateral brackets leave the tile center free for orders and danger.
        for x in [-1., 1.] {
            let tip = p + Vector2::new(x * r * 0.93, 0.);
            for y in [-1., 1.] {
                let end = p + Vector2::new(x * r * 0.78, y * r * 0.23);
                outlined_line(d, tip, end, (r * 0.06).max(1.4), BLUE);
            }
        }
    }
    if let Some(preview) = &preview {
        draw_eta(d, app, l, preview, selected);
    }
}

fn ring(d: &mut Canvas<'_, '_>, p: Vector2, r: f32, width: f32, color: Color) {
    d.draw_ring(p, r - width / 2., r + width / 2., 0., 360., 40, color);
}

enum Target {
    Empty,
    Capture,
    SharedCapture { right: bool },
}

fn legal_target(
    d: &mut Canvas<'_, '_>,
    p: Vector2,
    r: f32,
    target: Target,
    ready: bool,
    tint: Color,
) {
    let width = (r * if ready { 0.082 } else { 0.06 }).max(1.45);
    if matches!(target, Target::Empty) {
        let radius = (r * 0.144).max(3.0);
        if ready {
            d.draw_circle_v(p, radius + 1.2, INK);
            d.draw_circle_v(p, radius, tint);
        } else {
            ring(d, p, radius, width + 2., INK);
            ring(d, p, radius, width, tint);
        }
        return;
    }
    let radius = r * 0.71;
    let slices: &[(f32, f32)] = match (target, ready) {
        (Target::SharedCapture { right: true }, true) => &[(-84., 84.)],
        (Target::SharedCapture { right: false }, true) => &[(96., 264.)],
        (Target::SharedCapture { right: true }, false) => &[(-72., -18.), (18., 72.)],
        (Target::SharedCapture { right: false }, false) => &[(108., 162.), (198., 252.)],
        (_, true) => &[(0., 360.)],
        (_, false) => &[(18., 72.), (108., 162.), (198., 252.), (288., 342.)],
    };
    for (w, color) in [(width + 2., INK), (width, tint)] {
        for &(start, end) in slices {
            let segments = ((end - start) / 8.).ceil() as i32;
            d.draw_ring(
                p,
                radius - w * 0.5,
                radius + w * 0.5,
                start,
                end,
                segments,
                color,
            );
        }
    }
}

fn outlined_line(d: &mut Canvas<'_, '_>, a: Vector2, b: Vector2, width: f32, color: Color) {
    d.draw_line_ex(a, b, width + 2., INK);
    d.draw_line_ex(a, b, width, color);
}

fn selection(d: &mut Canvas<'_, '_>, p: Vector2, r: f32, color: Color) {
    let width = (r * 0.075).max(1.55);
    for y in [-1., 1.] {
        let a = p + Vector2::new(-r * 0.34, y * r * 0.73);
        let b = p + Vector2::new(r * 0.34, y * r * 0.73);
        let lip = Vector2::new(r * 0.09, -y * r * 0.09);
        for (w, tint) in [(width + 2., INK), (width, color)] {
            d.draw_line_ex(a, b, w, tint);
            d.draw_line_ex(a, a - Vector2::new(lip.x, -lip.y), w, tint);
            d.draw_line_ex(b, b + lip, w, tint);
        }
    }
}

fn endpoint(d: &mut Canvas<'_, '_>, p: Vector2, r: f32, color: Color, right: bool) {
    // Triangle winding stays counterclockwise on either side of the tile.
    let sign = if right { 1. } else { -1. };
    for (tip, base, half_height, tint) in [(0.38, 0.83, 0.27, INK), (0.50, 0.76, 0.17, color)] {
        d.draw_triangle(
            p + Vector2::new(sign * r * tip, 0.),
            p + Vector2::new(sign * r * base, sign * r * half_height),
            p + Vector2::new(sign * r * base, -sign * r * half_height),
            tint,
        );
    }
}

fn warning(d: &mut Canvas<'_, '_>, p: Vector2, r: f32) {
    d.draw_poly_lines_ex(p, 6, r * 0.94, 0., (r * 0.12).max(2.), INK);
    d.draw_poly_lines_ex(p, 6, r * 0.92, 0., (r * 0.065).max(1.35), WARNING);
    let badge = p + Vector2::new(r * 0.47, -r * 0.53);
    d.draw_circle_v(badge, r * 0.20 + 1., INK);
    d.draw_circle_v(badge, r * 0.20, WARNING);
    d.draw_line_ex(
        badge + Vector2::new(0., -r * 0.11),
        badge + Vector2::new(0., r * 0.02),
        (r * 0.07).max(1.2),
        INK,
    );
    d.draw_circle_v(
        badge + Vector2::new(0., r * 0.10),
        (r * 0.035).max(0.65),
        INK,
    );
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Effect {
    kind: EventKind,
    progress: f32,
}
impl Effect {
    fn priority(self) -> u8 {
        match self.kind {
            EventKind::Arrival => 0,
            EventKind::Capture => 1,
            EventKind::Interception | EventKind::Overpowered(_) => 2,
            EventKind::Promotion => 3,
        }
    }
    fn at(event: &BoardEvent, now: u64) -> Option<Self> {
        let duration = match event.kind {
            EventKind::Arrival => 400,
            EventKind::Capture => 900,
            EventKind::Interception | EventKind::Overpowered(_) => 1_000,
            EventKind::Promotion => 1_200,
        };
        let elapsed = now.saturating_sub(event.at);
        (elapsed < duration).then_some(Self {
            kind: event.kind,
            progress: elapsed as f32 / duration as f32,
        })
    }
}

fn effects(game: &Game) -> BTreeMap<Hex, Effect> {
    let mut by_tile = BTreeMap::new();
    for event in game.recent_events() {
        if let Some(effect) = Effect::at(event, game.now()) {
            let visible = by_tile.entry(event.tile).or_insert(effect);
            // E.g. a capture emits both a casualty and a landing. Animate once.
            if effect.priority() >= visible.priority() {
                *visible = effect;
            }
        }
    }
    by_tile
}

fn draw_effect(d: &mut Canvas<'_, '_>, p: Vector2, r: f32, effect: Effect) {
    let intensity = 1. - effect.progress;
    // A one-sided clash contracts without the X reserved for a mutual loss.
    let spread = r * if matches!(effect.kind, EventKind::Overpowered(_)) {
        0.85 - effect.progress * 0.25
    } else {
        0.60 + effect.progress * 0.20
    };
    let color = match effect.kind {
        EventKind::Arrival => TEXT,
        EventKind::Capture => WARNING,
        EventKind::Interception | EventKind::Overpowered(_) => GOLD,
        EventKind::Promotion => Color::new(220, 184, 255, 255),
    };
    let width = (r * 0.09).max(1.6);
    if effect.kind == EventKind::Arrival {
        ring(d, p, spread, width + 1.8, INK.alpha(0.6 * intensity));
        ring(d, p, spread, width, color.alpha(intensity));
        return;
    }
    d.draw_poly(p, 6, r - 1., 0., color.alpha(intensity * 0.32));
    ring(d, p, spread, width + 1.8, INK.alpha(intensity));
    ring(d, p, spread, width, color.alpha(intensity));
    // Interception leaves the crossed lanes empty; stamp the collision in place.
    if effect.kind == EventKind::Interception {
        for x in [-1., 1.] {
            let ray = Vector2::new(x, 1.) * r * 0.27;
            d.draw_line_ex(p - ray, p + ray, width + 2., INK.alpha(intensity));
            d.draw_line_ex(p - ray, p + ray, width, color.alpha(intensity));
        }
    } else if effect.kind == EventKind::Promotion {
        for ray in [
            Vector2::new(1., 0.),
            Vector2::new(-1., 0.),
            Vector2::new(0., 1.),
            Vector2::new(0., -1.),
        ] {
            let star = p + ray * spread;
            d.draw_poly(star, 4, r * 0.14, 0., INK.alpha(intensity));
            d.draw_poly(star, 4, r * 0.095, 0., color.alpha(intensity));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::{Position, START_DELAY, online::Snapshot};
    use crate::online;

    #[test]
    fn rim_follows_every_exposed_edge_and_stays_within_the_touch_gutter() {
        let rim = perimeter();
        let exposed: usize = tiles()
            .map(|h| (0..6).filter(|&i| exterior(h, i)).count())
            .sum();
        assert_eq!(rim.len(), exposed);
        assert_eq!(rim.len(), (6 * (2 * RADIUS + 1)) as usize);
        for (a, b) in rim.iter().zip(rim.iter().cycle().skip(1)) {
            assert_eq!(a.b, b.a);
            assert!(((a.b - a.a).length() - 1.).abs() < 0.00001);
            assert!((a.b_miter - b.a_miter).length() < 0.00001);
            assert!((a.a_miter.dot(a.normal) - 1.).abs() < 0.00001);
        }
        for (w, h) in [(320, 512), (390, 844), (780, 360)] {
            let l = Layout::for_touch(w, h);
            let (rim_width, drop) = rim_profile(l.radius);
            for e in rim {
                let p = l.center + e.a * l.radius + e.a_miter * (rim_width + 3.);
                assert!(p.x > 0. && p.x < (l.board.x + l.board.width + 8.));
                assert!(p.y > l.board.y - 8.);
                assert!(p.y + drop * 1.3 < l.board.y + l.board.height + 8.);
            }
        }
    }

    #[test]
    fn previews_follow_live_desktop_input_and_never_appear_for_touch() {
        let mut app = App::new();
        app.ai = false;
        let l = Layout::new(1000, 640);
        let white_target = Hex::new(0, 3);
        let black_target = Hex::new(0, -3);
        let white = app.stationary_at(Hex::new(0, 4)).unwrap().id;
        let black = app.stationary_at(Hex::new(0, -4)).unwrap().id;
        app.select(Side::White, Some(white));
        app.select(Side::Black, Some(black));
        app.black_cursor = black_target;
        assert!(hovered_order(&app, l, Some(white_target)).is_none()); // Countdown.

        app.game.advance(START_DELAY);
        let keyboard = hovered_order(&app, l, None).unwrap();
        assert_eq!(
            (keyboard.piece.side, keyboard.to),
            (Side::Black, black_target)
        );
        let mouse = hovered_order(&app, l, Some(white_target)).unwrap();
        assert_eq!((mouse.piece.side, mouse.to), (Side::White, white_target));
        assert!(hovered_order(&app, Layout::for_touch(780, 360), Some(white_target)).is_none());

        app.inspected = Side::White;
        assert!(hovered_order(&app, l, None).is_none());
        assert!(hovered_order(&app, l, Some(black_target)).is_none());
        app.inspected = Side::Black;
        app.ai = true;
        assert!(hovered_order(&app, l, None).is_none());

        for (paused, focus_paused, modal) in [
            (true, false, Modal::None),
            (false, true, Modal::None),
            (false, false, Modal::Help),
            (false, false, Modal::MatchMenu),
        ] {
            app.paused = paused;
            app.focus_paused = focus_paused;
            app.modal = modal;
            assert!(hovered_order(&app, l, Some(white_target)).is_none());
        }
        app.modal = Modal::None;
        app.game.resign(Side::Black);
        assert!(hovered_order(&app, l, Some(white_target)).is_none());
    }

    #[test]
    fn online_black_previews_only_pointer_targets_and_hides_other_selections() {
        let mut app = App::new();
        let mut game = Game::default();
        game.advance(START_DELAY);
        assert!(app.online_message(online::Message::State(online::State {
            v: 1,
            room: "room".into(),
            side: Side::Black,
            round: 1,
            phase: online::Phase::Playing,
            forfeit: None,
            ack: 0,
            view: serde_json::to_value(Snapshot::capture(&game).private_view(Side::Black)).unwrap(),
            blocked: false,
        })));
        let l = Layout::new(1000, 640);
        let black_target = Hex::new(0, -3);
        let black = app.stationary_at(Hex::new(0, -4)).unwrap().id;
        let white = app.stationary_at(Hex::new(0, 4)).unwrap().id;
        app.select(Side::Black, Some(black));
        app.black_cursor = black_target;
        app.selected = Some(white); // Even a stale opponent selection must not draw.
        assert!(!desktop_keyboard(&app));
        assert!(hovered_order(&app, l, None).is_none());
        let preview = hovered_order(&app, l, Some(black_target)).unwrap();
        assert_eq!(
            (preview.piece.side, preview.to),
            (Side::Black, black_target)
        );
        for layout in [l, Layout::for_touch(390, 844)] {
            let [other, own] = shown_selections(&app, layout);
            assert!(other.is_none());
            assert_eq!(own.unwrap().id, black);
        }
        app.set_root_modal(Modal::MatchMenu);
        assert!(!app.frozen());
        assert!(hovered_order(&app, l, Some(black_target)).is_none());
        app.set_root_modal(Modal::None);
        app.online_message(online::Message::Block { blocked: true });
        assert!(hovered_order(&app, l, Some(black_target)).is_none());
    }

    #[test]
    fn full_power_still_allows_hovering_an_append_after_the_existing_plan() {
        let mut app = App::new();
        app.game.advance(START_DELAY);
        let from = Hex::new(0, 4);
        let first = Hex::new(0, 3);
        let second = Hex::new(0, 2);
        let third = Hex::new(0, 1);
        let id = app.stationary_at(from).unwrap().id;
        let order = |from, to| Move {
            from,
            to,
            promotion: None,
        };
        app.game.submit(id, order(from, first)).unwrap();
        app.game.enqueue(id, order(first, second)).unwrap();
        let l = Layout::new(1000, 640);
        for q in [-3, -2, -1, 1, 2] {
            let r = 4.min(4 - q);
            let from = Hex::new(q, r);
            let other = app.stationary_at(from).unwrap().id;
            if q == 2 {
                // The knight still has legal targets, but one free power is not enough.
                let knight = app.stationary_at(Hex::new(-3, 5)).unwrap().id;
                let target = Hex::new(-5, 5);
                app.select(Side::White, Some(knight));
                assert_eq!(app.game.power_free(Side::White), 1);
                assert!(app.targets(Side::White).iter().any(|mv| mv.to == target));
                assert!(hovered_order(&app, l, Some(target)).is_none());
            }
            app.game
                .submit(other, order(from, Hex::new(q, r - 1)))
                .unwrap();
        }
        app.select(Side::White, Some(id));

        assert_eq!(app.game.power_free(Side::White), 0);
        assert_eq!(app.game.active(Side::White), 6);
        assert_eq!(
            app.landing_times(Side::White).collect::<Vec<_>>(),
            [1200; 6]
        );
        assert!(!app.can_start(Side::White));
        assert!(app.can_target(Side::White));
        let preview = hovered_order(&app, l, Some(third)).unwrap();
        assert!(preview.follow_up);
        assert_eq!((preview.from, preview.to), (second, third));
        assert_eq!(preview.waypoints, [third]);
        assert_eq!(preview.duration_ms, 1200);
        assert!(hovered_order(&app, l, Some(first)).is_none());

        app.focus_paused = true;
        assert!(hovered_order(&app, l, Some(third)).is_none());
        app.focus_paused = false;
        app.game.enqueue(id, order(second, third)).unwrap();
        app.refresh_selection();
        assert!(!app.can_target(Side::White));
        assert!(hovered_order(&app, l, Some(Hex::new(0, 0))).is_none());
    }

    #[test]
    fn preview_ghost_uses_the_hovered_promotion_and_then_the_planned_piece() {
        let mut app = App::new();
        let from = Hex::new(0, -3);
        let first = Hex::new(0, -4);
        let promotion = Hex::new(0, -5);
        let next = Hex::new(1, -4); // A bent knight jump; never a pawn move.
        app.game = Game::new(Position {
            pieces: [
                (
                    Hex::new(0, 5),
                    Piece {
                        side: Side::White,
                        kind: Kind::King,
                    },
                ),
                (
                    Hex::new(4, -5),
                    Piece {
                        side: Side::Black,
                        kind: Kind::King,
                    },
                ),
                (
                    from,
                    Piece {
                        side: Side::White,
                        kind: Kind::Pawn,
                    },
                ),
            ]
            .into_iter()
            .collect(),
        });
        app.game.advance(START_DELAY);
        let id = app.stationary_at(from).unwrap().id;
        app.game
            .submit(
                id,
                Move {
                    from,
                    to: first,
                    promotion: None,
                },
            )
            .unwrap();
        app.select(Side::White, Some(id));
        app.promotion[0] = Kind::Knight;
        let l = Layout::new(1000, 640);
        let preview = hovered_order(&app, l, Some(promotion)).unwrap();
        assert_eq!(preview.piece.kind, Kind::Knight);
        assert!(preview.ghost_visible(&app.game));

        app.game
            .enqueue(
                id,
                Move {
                    from: first,
                    to: promotion,
                    promotion: Some(Kind::Knight),
                },
            )
            .unwrap();
        app.promotion[0] = Kind::Bishop; // Changing the preset doesn't rewrite the plan.
        app.refresh_selection();
        let preview = hovered_order(&app, l, Some(next)).unwrap();
        assert_eq!(preview.piece.kind, Kind::Knight);
        assert_eq!(preview.from, promotion);
        assert_eq!(preview.waypoints, [next]);
        assert_eq!(preview.duration_ms, 1200);
        assert_eq!(app.game.unit(id).unwrap().piece.kind, Kind::Pawn);
    }

    #[test]
    fn returning_to_a_planned_capture_is_not_a_second_capture_or_a_ghost_over_the_enemy() {
        let mut app = App::new();
        let from = Hex::new(-1, 0);
        let taken = Hex::new(0, 0);
        let next = Hex::new(0, 1);
        let king = Hex::new(1, 1);
        app.game = Game::new(Position {
            pieces: [
                (
                    Hex::new(0, 5),
                    Piece {
                        side: Side::White,
                        kind: Kind::King,
                    },
                ),
                (
                    king,
                    Piece {
                        side: Side::Black,
                        kind: Kind::King,
                    },
                ),
                (
                    from,
                    Piece {
                        side: Side::White,
                        kind: Kind::Rook,
                    },
                ),
                (
                    taken,
                    Piece {
                        side: Side::Black,
                        kind: Kind::Pawn,
                    },
                ),
            ]
            .into_iter()
            .collect(),
        });
        app.game.advance(START_DELAY);
        let id = app.stationary_at(from).unwrap().id;
        let order = |from, to| Move {
            from,
            to,
            promotion: None,
        };
        app.game.submit(id, order(from, taken)).unwrap();
        app.select(Side::White, Some(id));
        let l = Layout::new(1000, 640);
        let returning = hovered_order(&app, l, Some(from)).unwrap();
        assert_eq!(app.game.unit(id).unwrap().tile(), from);
        assert!(returning.ghost_visible(&app.game));

        app.game.enqueue(id, order(taken, next)).unwrap();
        app.refresh_selection();
        let u = app.selected_unit(Side::White).unwrap();
        let preview = hovered_order(&app, l, Some(taken)).unwrap();
        assert!(!capture_target(&app, u, taken));
        assert!(!preview.ghost_visible(&app.game));
        let preview = hovered_order(&app, l, Some(king)).unwrap();
        assert!(capture_target(&app, u, king));
        assert!(!preview.ghost_visible(&app.game));
    }

    #[test]
    fn queue_art_follows_both_selections_on_desktop_and_the_touch_side_on_mobile() {
        let mut app = App::new();
        app.ai = false;
        app.game.advance(START_DELAY);
        for (side, sign) in [(Side::White, 1), (Side::Black, -1)] {
            let id = app.stationary_at(Hex::new(0, sign * 4)).unwrap().id;
            let leg = |n| Move {
                from: Hex::new(0, sign * n),
                to: Hex::new(0, sign * (n - 1)),
                promotion: None,
            };
            app.game.submit(id, leg(4)).unwrap();
            app.game.enqueue(id, leg(3)).unwrap();
            app.select(side, Some(id));
        }
        let desktop = Layout::new(1000, 640);
        let touch = Layout::for_touch(320, 512);
        assert_eq!(queued_legs(shown_selections(&app, desktop)).count(), 2);
        for side in SIDES {
            app.touch_side = side;
            let legs: Vec<_> = queued_legs(shown_selections(&app, touch)).collect();
            assert_eq!(legs.len(), 1);
            assert_eq!((legs[0].0, legs[0].1), (side, 0));
        }
        let white = app.selected_unit(Side::White).unwrap().id;
        app.select(Side::White, None);
        assert_eq!(queued_legs(shown_selections(&app, desktop)).count(), 1);
        assert_eq!(app.game.unit(white).unwrap().queued().len(), 1);
    }

    #[test]
    fn badges_stay_on_their_hex_and_return_paths_keep_distinct_lanes_when_flipped() {
        let from = Hex::new(0, 0);
        let to = Hex::new(0, 2);
        let first = Move {
            from,
            to,
            promotion: None,
        };
        let returning = Move {
            from: to,
            to: from,
            promotion: None,
        };
        for l in [
            Layout::for_touch(320, 512),
            Layout::for_touch(780, 360),
            Layout::new(1000, 640),
        ] {
            for flip in [false, true] {
                for h in tiles() {
                    let (white, w) = queue_badge(l, flip, Side::White, h);
                    let (black, b) = queue_badge(l, flip, Side::Black, h);
                    assert_eq!(l.hex(white, flip), Some(h));
                    assert_eq!(l.hex(black, flip), Some(h));
                    assert!((white - black).length() > w + b);
                }
                let (a, _) = queue_segment(l, flip, Side::White, 0, first);
                let (_, b) = queue_segment(l, flip, Side::White, 1, returning);
                let (c, _) = queue_segment(l, flip, Side::Black, 0, first);
                let center = l.point(from, flip);
                assert!((a - center).length() >= 3.2);
                assert!((a - b).length() >= 3.2);
                assert!((a - c).length() >= 6.4);
                assert!((a - center).dot(b - center) > 0.);
                assert!((a - center).dot(c - center) < 0.);
            }
        }
    }

    #[test]
    fn eta_stays_inside_viewport_and_outside_corner_hud_at_every_destination() {
        for (w, h) in [
            (1000, 640),
            (1280, 900),
            (1100, 1800),
            (1500, 1400),
            (3200, 900),
        ] {
            let l = Layout::new(w, h);
            for to in tiles() {
                let p = l.point(to, false);
                let dimensions = Vector2::new(49., 22.);
                let approach = Vector2::new(0.5, SQRT3 / 2.);
                let rect =
                    tag_position(l, p, approach, dimensions, &[(p, l.radius * 0.72)]).unwrap();
                assert!(rect.x >= 6. && rect.x + rect.width <= w as f32 - 6.);
                assert!(rect.y >= 6. && rect.y + rect.height <= h as f32 - 6.);
                assert!(
                    (rect.x >= 256. && rect.x + rect.width <= w as f32 - 256.)
                        || (rect.y >= 128. && rect.y + rect.height <= h as f32 - 128.)
                );
                assert!(!rect.check_collision_point_rec(p));
            }
        }
    }

    #[test]
    fn overpower_effect_survives_the_winners_landing() {
        let pawn = Hex::new(0, 1);
        let rook = Hex::new(1, 0);
        let tile = Hex::new(0, 0);
        let mut game = Game::new(Position {
            pieces: [
                (Hex::new(0, 5), (Side::White, Kind::King)),
                (Hex::new(0, -5), (Side::Black, Kind::King)),
                (pawn, (Side::White, Kind::Pawn)),
                (rook, (Side::Black, Kind::Rook)),
            ]
            .into_iter()
            .map(|(h, (side, kind))| (h, Piece { side, kind }))
            .collect(),
        });
        game.advance(START_DELAY);
        for from in [pawn, rook] {
            let id = game.units().iter().find(|u| u.anchor == from).unwrap().id;
            game.submit(
                id,
                Move {
                    from,
                    to: tile,
                    promotion: None,
                },
            )
            .unwrap();
        }
        game.advance(1_200);
        assert_eq!(
            game.recent_events().last().unwrap().kind,
            EventKind::Arrival
        );
        assert_eq!(
            effects(&game)[&tile].kind,
            EventKind::Overpowered(Kind::Rook)
        );
        game.advance(1_000);
        assert!(effects(&game).is_empty());
    }

    #[test]
    fn capture_effect_takes_priority_over_landing_and_freezes_with_the_game() {
        let from = Hex::new(0, 0);
        let tile = Hex::new(1, 0);
        let mut app = App::new();
        app.ai = false;
        app.game = Game::new(Position {
            pieces: [
                (Hex::new(0, 5), (Side::White, Kind::King)),
                (Hex::new(0, -5), (Side::Black, Kind::King)),
                (from, (Side::White, Kind::Rook)),
                (tile, (Side::Black, Kind::Pawn)),
            ]
            .into_iter()
            .map(|(h, (side, kind))| (h, Piece { side, kind }))
            .collect(),
        });
        app.game.advance(START_DELAY);
        let id = app
            .game
            .units()
            .iter()
            .find(|u| u.anchor == from)
            .unwrap()
            .id;
        app.game
            .submit(
                id,
                Move {
                    from,
                    to: tile,
                    promotion: None,
                },
            )
            .unwrap();
        app.game.advance(1500);
        assert_eq!(app.game.recent_events().count(), 2);
        let before = effects(&app.game);
        assert_eq!(before[&tile].kind, EventKind::Capture);
        assert!((0. ..1.).contains(&before[&tile].progress));

        for (paused, focus_paused, modal) in [
            (true, false, Modal::None),
            (false, true, Modal::None),
            (false, false, Modal::Help),
        ] {
            app.paused = paused;
            app.focus_paused = focus_paused;
            app.modal = modal;
            app.update(1.);
            assert_eq!(effects(&app.game), before);
        }
        app.modal = Modal::None;
        app.update(0.3);
        assert!(effects(&app.game)[&tile].progress > before[&tile].progress);
        app.update(0.3);
        assert!(effects(&app.game).is_empty());
        assert_eq!(app.game.recent_events().count(), 2);
    }
}
