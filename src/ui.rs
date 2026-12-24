use crate::{App, Canvas, GOLD, Layout, Modal, Outcome, WARNING};
use raylib::prelude::*;

#[derive(Debug, PartialEq, Eq)]
pub(super) struct ResultBanner {
    title: String,
    reason: String,
}

impl ResultBanner {
    pub(super) fn visible(app: &App) -> Option<Self> {
        if app.modal != Modal::None {
            return None;
        }
        let (title, reason) = match app.game.outcome {
            Outcome::Playing => return None,
            Outcome::KingCaptured(winner) => (
                format!("{} wins!", winner.name()),
                format!("{} king captured.", winner.other().name()),
            ),
            Outcome::Resigned(winner) => {
                let loser = winner.other();
                let reason = "resigned";
                #[cfg(any(target_os = "emscripten", test))]
                let reason = if app
                    .online
                    .as_ref()
                    .is_some_and(|online| online.is_disconnect_forfeit(loser))
                {
                    "disconnected"
                } else {
                    reason
                };
                (
                    format!("{} wins!", winner.name()),
                    format!("{} {reason}.", loser.name()),
                )
            }
            Outcome::Draw(reason) => ("Draw".into(), format!("{reason}.")),
        };
        Some(Self { title, reason })
    }

    pub(super) fn area(l: Layout) -> Rectangle {
        let (max_width, height) = if l.touch { (320, 88) } else { (404, 112) };
        let width = (l.width - 32).min(max_width);
        // The touch board can be offset to leave room for the HUD. Center on the viewport.
        Rectangle::new(
            (l.width - width) as f32 * 0.5,
            (l.height - height) as f32 * 0.5,
            width as f32,
            height as f32,
        )
    }

    pub(super) fn draw(&self, d: &mut Canvas<'_, '_>, l: Layout) {
        let area = Self::area(l);
        panel(d, area, Color::new(19, 28, 32, 255), GOLD.alpha(0.55), 12.);

        let cx = l.width / 2;
        let y = area.y as i32 + 10;
        let (title_size, reason_size, gap) = if l.touch { (42, 15, 6) } else { (60, 18, 5) };
        let reason_size = (12..=reason_size)
            .rev()
            .find(|&size| d.measure_text(&self.reason, size) <= area.width as i32 - 24)
            .unwrap_or(12);
        d.title(
            &self.title,
            cx - d.title_width(&self.title, title_size) / 2,
            y,
            title_size,
            Color::new(250, 247, 237, 255),
        );
        d.draw_text(
            &self.reason,
            cx - d.measure_text(&self.reason, reason_size) / 2,
            y + title_size + gap,
            reason_size,
            Color::new(226, 225, 219, 255),
        );
    }
}

#[cfg(test)]
mod result_tests {
    use super::*;
    use crate::{
        Side,
        game::{Game, online::Snapshot},
    };
    use serde_json::json;

    #[test]
    fn result_copy_identifies_the_winner_and_cause() {
        let mut app = App::new();
        for (outcome, title, reason) in [
            (
                Outcome::KingCaptured(Side::White),
                "White wins!",
                "Black king captured.",
            ),
            (
                Outcome::KingCaptured(Side::Black),
                "Black wins!",
                "White king captured.",
            ),
            (
                Outcome::Resigned(Side::White),
                "White wins!",
                "Black resigned.",
            ),
            (
                Outcome::Resigned(Side::Black),
                "Black wins!",
                "White resigned.",
            ),
            (
                Outcome::Draw("Both kings captured simultaneously"),
                "Draw",
                "Both kings captured simultaneously.",
            ),
            (
                Outcome::Draw("3 minutes without a capture or pawn advance"),
                "Draw",
                "3 minutes without a capture or pawn advance.",
            ),
        ] {
            app.game.outcome = outcome;
            let banner = ResultBanner::visible(&app).unwrap();
            assert_eq!(banner.title, title);
            assert_eq!(banner.reason, reason);
        }
    }

    #[test]
    fn online_result_identifies_a_matching_disconnect_forfeit() {
        let frame = |game: &Game, phase| {
            json!({
                "type": "state", "v": 1, "room": "room", "side": Side::White,
                "round": 1, "phase": phase, "ack": 0, "blocked": false,
                "view": Snapshot::capture(game).private_view(Side::White),
            })
        };
        let mut game = Game::default();
        let playing = frame(&game, "playing");
        game.resign(Side::Black);
        let finished = frame(&game, "finished");

        for already_joined in [false, true] {
            let mut app = App::new();
            if already_joined {
                assert!(app.online_message(serde_json::from_value(playing.clone()).unwrap()));
            }
            for (forfeit, reason) in [
                (Some(json!(Side::Black)), "Black disconnected."),
                (None, "Black resigned."),
                (Some(json!(Side::White)), "Black resigned."),
                (Some(json!(null)), "Black resigned."),
            ] {
                let mut packet = finished.clone();
                if let Some(forfeit) = forfeit {
                    packet["forfeit"] = forfeit;
                }
                app.online_message(serde_json::from_value(packet).unwrap());
                assert_eq!(app.game.outcome, Outcome::Resigned(Side::White));
                let banner = ResultBanner::visible(&app).unwrap();
                assert_eq!(banner.title, "White wins!");
                assert_eq!(banner.reason, reason);
            }
        }
    }

    #[test]
    fn result_returns_after_dismissing_a_modal_but_not_after_replay() {
        let mut app = App::new();
        assert_eq!(ResultBanner::visible(&app), None);
        app.game.resign(Side::Black);
        let result = ResultBanner::visible(&app);
        assert!(result.is_some());
        for modal in [
            Modal::MatchMenu,
            Modal::Controls,
            Modal::Help,
            Modal::Movement,
            Modal::NewGame,
            Modal::Mode,
        ] {
            app.set_root_modal(modal);
            assert_eq!(ResultBanner::visible(&app), None);
            app.back_from_modal();
            assert_eq!(ResultBanner::visible(&app), result);
        }
        app.reset();
        assert_eq!(ResultBanner::visible(&app), None);
    }

    #[test]
    fn banner_is_centered_in_the_viewport_not_the_touch_board() {
        for l in [
            Layout::new(1001, 641),
            Layout::for_touch(320, 443),
            Layout::for_touch(845, 391),
        ] {
            assert!(l.usable());
            let area = ResultBanner::area(l);
            let center = Vector2::new(l.width as f32 * 0.5, l.height as f32 * 0.5);
            assert_eq!(area.x + area.width * 0.5, center.x);
            assert_eq!(area.y + area.height * 0.5, center.y);
            assert!(area.x >= 16. && area.y >= 16.);
            if l.touch {
                assert_ne!(center, l.center);
            }
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Icon {
    Pause,
    Play,
    Flip,
    New,
    Mode,
    Book,
    Flag,
    Cpu,
    Clock,
    Close,
    Back,
    Check,
    Menu,
    Next,
    Star,
    Crown,
}

#[derive(Clone, Copy)]
pub(crate) enum Style {
    Primary,
    Secondary,
    Danger,
    Quiet,
}

pub(crate) fn panel(
    d: &mut Canvas<'_, '_>,
    rect: Rectangle,
    fill: Color,
    edge: Color,
    radius: f32,
) {
    let short_side = rect.width.min(rect.height);
    if short_side <= 0. {
        return;
    }
    let radius = radius.clamp(0., short_side * 0.5);
    if fill.a != 0 {
        d.draw_rectangle_rounded(rect, 2. * radius / short_side, 8, fill);
    }
    if edge.a != 0 {
        if radius <= 1. || short_side <= 2. {
            d.draw_rectangle_lines_ex(rect, 1., edge);
        } else {
            // Raylib's rounded outline grows outward from its rectangle. Inset it
            // so the visible edge and the caller's layout/hit area stay aligned.
            let inside =
                Rectangle::new(rect.x + 1., rect.y + 1., rect.width - 2., rect.height - 2.);
            let roundness = 2. * (radius - 1.) / (short_side - 2.);
            d.draw_rectangle_rounded_lines_ex(inside, roundness, 8, 1., edge);
        }
    }
}

// DrawTriangle expects counter-clockwise winding in screen space (positive y down).
fn triangle(d: &mut Canvas<'_, '_>, a: Vector2, b: Vector2, c: Vector2, ink: Color) {
    let cross = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
    if cross < 0. {
        d.draw_triangle(a, b, c, ink);
    } else if cross > 0. {
        d.draw_triangle(a, c, b, ink);
    }
}

fn stroke(d: &mut Canvas<'_, '_>, points: &[Vector2], width: f32, ink: Color) {
    for ends in points.windows(2) {
        d.draw_line_ex(ends[0], ends[1], width, ink);
    }
    // Subpixel octagonal caps close the gaps between segment quads without
    // tessellating a full-resolution circle at every join.
    for &point in points {
        d.draw_poly(point, 8, width * 0.5, 0., ink);
    }
}

fn star(d: &mut Canvas<'_, '_>, center: Vector2, x_radius: f32, y_radius: f32, ink: Color) {
    let points = [
        (0., -1.),
        (0.24, -0.24),
        (1., 0.),
        (0.24, 0.24),
        (0., 1.),
        (-0.24, 0.24),
        (-1., 0.),
        (-0.24, -0.24),
    ];
    let at = |(x, y)| center + Vector2::new(x * x_radius, y * y_radius);
    for i in 0..points.len() {
        triangle(
            d,
            center,
            at(points[i]),
            at(points[(i + 1) % points.len()]),
            ink,
        );
    }
}

pub(crate) fn crest(d: &mut Canvas<'_, '_>, center: Vector2, radius: f32) {
    if radius <= 0. {
        return;
    }
    // Flat-top observatory seal: a struck gilt rim around a midnight enamel field.
    let hex = |r: f32| {
        const A: f32 = 0.866_025_4;
        [
            (-0.5, -A),
            (0.5, -A),
            (1., 0.),
            (0.5, A),
            (-0.5, A),
            (-1., 0.),
        ]
        .map(|(x, y)| center + Vector2::new(x * r, y * r))
    };
    let outer = hex(radius);
    let inner = hex(radius * 0.89);
    let enamel = Color::new(21, 43, 58, 255);
    let pale_gold = Color::new(255, 223, 157, 255);
    let old_gold = Color::new(166, 115, 61, 255);
    for i in 0..outer.len() {
        let j = (i + 1) % outer.len();
        let facet = match i {
            0 | 5 => pale_gold,
            2 | 3 => old_gold,
            _ => GOLD,
        };
        triangle(d, center, inner[i], inner[j], enamel);
        triangle(d, outer[i], outer[j], inner[j], facet);
        triangle(d, outer[i], inner[j], inner[i], facet);
    }

    let at = |x, y| center + Vector2::new(x * radius, y * radius);
    if radius >= 18. {
        let hairline = Color::new(144, 110, 67, 255);
        let inset = hex(radius * 0.77);
        for (a, b) in [(5, 0), (1, 2), (3, 4)] {
            d.draw_line_ex(inset[a], inset[b], 0.65, hairline);
        }
    }
    let width = (radius * 0.091).max(0.9);
    stroke(
        d,
        &[
            at(-0.48, -0.14),
            at(-0.23, 0.00),
            at(0., -0.23),
            at(0.23, 0.00),
            at(0.48, -0.14),
            at(0.35, 0.27),
            at(-0.35, 0.27),
            at(-0.48, -0.14),
        ],
        width,
        GOLD,
    );
    stroke(d, &[at(-0.29, 0.43), at(0.29, 0.43)], width, pale_gold);
    star(d, at(0., -0.51), radius * 0.15, radius * 0.18, pale_gold);
}

// The glyphs share a 16-unit square and consistent optical stroke weight.
struct Pen {
    center: Vector2,
    scale: f32,
    ink: Color,
}

impl Pen {
    fn at(&self, (x, y): (f32, f32)) -> Vector2 {
        self.center + Vector2::new(x - 8., y - 8.) * self.scale
    }

    fn width(&self) -> f32 {
        (1.38 * self.scale).max(0.8)
    }

    fn line<const N: usize>(&self, d: &mut Canvas<'_, '_>, points: [(f32, f32); N]) {
        stroke(
            d,
            &points.map(|point| self.at(point)),
            self.width(),
            self.ink,
        );
    }

    fn arc(&self, d: &mut Canvas<'_, '_>, radius: f32, start: f32, end: f32) {
        let radius = radius * self.scale;
        let half = self.width() * 0.5;
        d.draw_ring(
            self.center,
            (radius - half).max(0.),
            radius + half,
            start,
            end,
            28,
            self.ink,
        );
        if end - start < 360. {
            for angle in [start, end] {
                let (sin, cos) = angle.to_radians().sin_cos();
                d.draw_circle_v(
                    self.center + Vector2::new(cos, sin) * radius,
                    half,
                    self.ink,
                );
            }
        }
    }
}

pub(crate) fn icon(d: &mut Canvas<'_, '_>, icon: Icon, center: Vector2, size: f32, color: Color) {
    if size <= 0. || color.a == 0 {
        return;
    }
    let p = Pen {
        center,
        scale: size / 16.,
        ink: color,
    };
    match icon {
        Icon::Pause => {
            p.line(d, [(5.6, 3.), (5.6, 13.)]);
            p.line(d, [(10.4, 3.), (10.4, 13.)]);
        }
        Icon::Play => triangle(
            d,
            p.at((5., 2.5)),
            p.at((13.5, 8.)),
            p.at((5., 13.5)),
            color,
        ),
        Icon::Flip => {
            p.line(d, [(2.4, 5.), (13.6, 5.)]);
            p.line(d, [(10.6, 2.2), (13.6, 5.), (10.6, 7.8)]);
            p.line(d, [(13.6, 11.), (2.4, 11.)]);
            p.line(d, [(5.4, 8.2), (2.4, 11.), (5.4, 13.8)]);
        }
        Icon::New => {
            p.arc(d, 5.3, -48., 252.);
            p.line(d, [(9.3, 2.8), (11.55, 4.06), (12., 1.4)]);
            p.line(d, [(6.2, 8.5), (9.8, 8.5)]);
            p.line(d, [(8., 6.7), (8., 10.3)]);
        }
        Icon::Mode => {
            p.line(d, [(2.4, 8.), (5.9, 8.), (9.3, 4.2), (13.6, 4.2)]);
            p.line(d, [(5.9, 8.), (9.3, 11.8), (13.6, 11.8)]);
            p.line(d, [(11.8, 2.4), (13.6, 4.2), (11.8, 6.)]);
            p.line(d, [(11.8, 10.), (13.6, 11.8), (11.8, 13.6)]);
        }
        Icon::Book => {
            p.line(
                d,
                [
                    (8., 4.2),
                    (5.3, 3.),
                    (2., 3.2),
                    (2., 11.6),
                    (5.3, 11.4),
                    (8., 12.8),
                    (10.7, 11.4),
                    (14., 11.6),
                    (14., 3.2),
                    (10.7, 3.),
                    (8., 4.2),
                    (8., 12.8),
                ],
            );
        }
        Icon::Flag => {
            p.line(
                d,
                [
                    (3.2, 13.9),
                    (3.2, 2.6),
                    (6.2, 2.),
                    (10.3, 3.8),
                    (13.4, 3.2),
                    (13.4, 9.2),
                    (10.3, 9.8),
                    (6.2, 8.),
                    (3.2, 8.6),
                ],
            );
        }
        Icon::Cpu => {
            p.line(d, [(4., 4.), (12., 4.), (12., 12.), (4., 12.), (4., 4.)]);
            for x in [6.25, 9.75] {
                p.line(d, [(x, 1.8), (x, 4.)]);
                p.line(d, [(x, 12.), (x, 14.2)]);
                p.line(d, [(1.8, x), (4., x)]);
                p.line(d, [(12., x), (14.2, x)]);
            }
            d.draw_circle_v(p.center, 1.05 * p.scale, color);
        }
        Icon::Clock => {
            p.arc(d, 5.65, 0., 360.);
            p.line(d, [(8., 4.7), (8., 8.), (10.45, 9.4)]);
        }
        Icon::Close => {
            p.line(d, [(4., 4.), (12., 12.)]);
            p.line(d, [(12., 4.), (4., 12.)]);
        }
        Icon::Back => {
            p.line(d, [(12.8, 8.), (3.2, 8.)]);
            p.line(d, [(7.2, 4.1), (3.2, 8.), (7.2, 11.9)]);
        }
        Icon::Check => p.line(d, [(2.9, 8.1), (6.5, 11.5), (13.3, 4.5)]),
        Icon::Menu => {
            p.line(d, [(2.8, 4.2), (13.2, 4.2)]);
            p.line(d, [(2.8, 8.), (10.5, 8.)]);
            p.line(d, [(2.8, 11.8), (13.2, 11.8)]);
        }
        Icon::Next => {
            p.line(d, [(3.2, 8.), (12.8, 8.)]);
            p.line(d, [(8.8, 4.1), (12.8, 8.), (8.8, 11.9)]);
        }
        Icon::Star => star(d, center, 5.5 * p.scale, 6.4 * p.scale, color),
        Icon::Crown => {
            p.line(
                d,
                [
                    (2., 5.5),
                    (5.1, 7.2),
                    (8., 3.1),
                    (10.9, 7.2),
                    (14., 5.5),
                    (12.5, 11.1),
                    (3.5, 11.1),
                    (2., 5.5),
                ],
            );
            p.line(d, [(4.1, 13.4), (11.9, 13.4)]);
        }
    }
}

struct Finish {
    face: Color,
    edge: Color,
    label: Color,
    glyph: Color,
}

impl Finish {
    fn control(style: Style, hovered: bool, enabled: bool) -> Self {
        const INK: Color = Color::new(24, 27, 30, 255);
        const IVORY: Color = Color::new(241, 238, 228, 255);
        const ASH: Color = Color::new(197, 200, 201, 255);

        let (face, edge, label, glyph) = if !enabled {
            let muted = Color::new(129, 132, 134, 255);
            (INK, Color::new(53, 56, 59, 255), muted, muted)
        } else {
            match (style, hovered) {
                (Style::Primary, true) => (IVORY, IVORY, INK, INK),
                (Style::Primary, false) => {
                    let linen = Color::new(221, 216, 203, 255);
                    (linen, linen, INK, INK)
                }
                (Style::Secondary, true) => (
                    Color::new(57, 61, 64, 255),
                    Color::new(127, 131, 135, 255),
                    IVORY,
                    IVORY,
                ),
                (Style::Secondary, false) => (
                    Color::new(36, 40, 44, 255),
                    Color::new(80, 84, 89, 255),
                    IVORY,
                    ASH,
                ),
                (Style::Danger, true) => (
                    Color::new(60, 42, 43, 255),
                    Color::new(163, 100, 95, 255),
                    WARNING,
                    WARNING,
                ),
                (Style::Danger, false) => (
                    Color::new(43, 34, 36, 255),
                    Color::new(111, 73, 71, 255),
                    WARNING,
                    WARNING,
                ),
                (Style::Quiet, true) => (INK, ASH.alpha(0.55), IVORY, IVORY),
                (Style::Quiet, false) => (INK.alpha(0.72), ASH.alpha(0.25), ASH, ASH),
            }
        };
        Self {
            face,
            edge,
            label,
            glyph,
        }
    }
}

// Keep this shared control available to HUDs that don't need a custom chip.
#[allow(dead_code, clippy::too_many_arguments)]
pub(crate) fn control(
    d: &mut Canvas<'_, '_>,
    rect: Rectangle,
    label: &str,
    glyph: Option<Icon>,
    style: Style,
    mouse: Vector2,
    click: bool,
    enabled: bool,
) -> bool {
    let hovered = enabled && rect.check_collision_point_rec(mouse);
    let finish = Finish::control(style, hovered, enabled);
    let radius = 7_f32.min(rect.width.min(rect.height) * 0.5);
    panel(d, rect, finish.face, finish.edge, radius);

    let center = Vector2::new(rect.x + rect.width * 0.5, rect.y + rect.height * 0.5);
    let icon_size = (rect.height * 0.52).min(18.);
    if label.is_empty() {
        if let Some(glyph) = glyph {
            icon(
                d,
                glyph,
                center,
                (rect.width - 6.).min(rect.height - 6.).min(22.),
                finish.glyph,
            );
        }
    } else {
        let padding = (rect.width * 0.09).clamp(4., 10.);
        let room = (rect.width - 2. * padding).floor() as i32;
        let mut size = (rect.height * 0.45).round().min(17.) as i32;
        if size >= 10 && room > 0 {
            let mut width = d.measure_text(label, size);
            while size > 12 && width > room {
                size -= 1;
                width = d.measure_text(label, size);
            }

            // The label gets first claim on the width. Never shrink it to make
            // room for an icon, or let a very long label bleed out of the hit area.
            let mut shortened = String::new();
            let label = if width > room {
                if d.measure_text("...", size) <= room {
                    shortened.push_str(label);
                    while shortened.pop().is_some() {
                        let prefix = shortened.len();
                        shortened.push_str("...");
                        width = d.measure_text(&shortened, size);
                        if width <= room {
                            break;
                        }
                        shortened.truncate(prefix);
                    }
                } else {
                    width = 0;
                }
                shortened.as_str()
            } else {
                label
            };

            let glyph = glyph.filter(|_| {
                shortened.is_empty() && width > 0 && width as f32 + icon_size + 6. <= room as f32
            });
            let extra = if glyph.is_some() { icon_size + 6. } else { 0. };
            let left = center.x - (width as f32 + extra) * 0.5;
            if let Some(glyph) = glyph {
                icon(
                    d,
                    glyph,
                    Vector2::new(left + icon_size * 0.5, center.y),
                    icon_size,
                    finish.glyph,
                );
            }
            if !label.is_empty() {
                d.draw_text(
                    label,
                    (left + extra).round() as i32,
                    (center.y - size as f32 * 0.5).round() as i32,
                    size,
                    finish.label,
                );
            }
        }
    }
    hovered && click
}
