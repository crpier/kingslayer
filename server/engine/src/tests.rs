use super::*;
use crate::game::{Hex, Piece, Position};
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn run(state: Option<&Snapshot>, ms: u64, side: Value, command: Value) -> Step {
    let input =
        serde_json::to_vec(&json!({"state": state, "ms": ms, "side": side, "command": command}))
            .unwrap();
    step(&input).unwrap()
}

fn unit_id(game: &Game, from: Hex) -> u64 {
    game.units()
        .iter()
        .find(|unit| unit.anchor == from)
        .unwrap()
        .id
}

fn order(op: &str, id: u64, from: Hex, to: Hex, promotion: Option<Kind>) -> Value {
    json!({"op": op, "id": id, "mv": Move { from, to, promotion }})
}

#[test]
fn wire_round_trip_both_seats_and_finish_only_after_advancing() {
    let start = step(br#"{"state":null,"ms":0}"#).unwrap();
    assert_eq!(
        (start.now, start.moving, start.finished, start.error),
        (0, false, false, None)
    );
    let mut room = start;
    for (side, r, sign, elapsed) in [(Side::White, 4, -1, 2999), (Side::Black, -4, 1, 0)] {
        let origin = Hex::new(0, r);
        let landing = origin.add(Hex::new(0, sign));
        let id = unit_id(&Game::default(), origin);
        let command = order("move", id, origin, landing, None);
        let denied = run(Some(&room.state), elapsed, json!(side), command.clone());
        if side == Side::White {
            assert_eq!(denied.error, Some("Wait for the start."));
            assert_eq!(denied.now, 2999);
        } else {
            assert!(denied.error.is_none());
        }
        room = if side == Side::White {
            run(Some(&denied.state), 1, json!(side), command)
        } else {
            denied
        };
        assert_eq!(
            (room.now, room.moving, room.error),
            (START_DELAY, true, None)
        );
        let queue = order("queue", id, landing, landing.add(Hex::new(0, sign)), None);
        room = run(Some(&room.state), 0, json!(side), queue.clone());
        let wire = serde_json::to_value(&room).unwrap();
        for seat in [side, side.other()] {
            let view = &wire["views"][seat.name()];
            assert_eq!(view["units"][id as usize]["id"], json!(id));
            assert_eq!(view["units"][id as usize]["piece"]["side"], json!(side));
            assert_eq!(view["units"][id as usize]["anchor"], json!(origin));
            assert_eq!(view["now"], START_DELAY);
            assert_eq!(view["outcome"], "Playing");
            let restored = Game::from_view(view.clone()).unwrap();
            let queued = restored.unit(id).unwrap().queued();
            if seat == side {
                assert_eq!(json!(queued), json!([queue["mv"]]));
            } else {
                assert!(queued.is_empty());
            }
        }
    }
    let caught_up = run(Some(&room.state), 1200, Value::Null, Value::Null);
    let authority = caught_up.state.clone().restore().unwrap();
    assert_eq!(authority.moves.len(), 2);
    assert_eq!(caught_up.now, 4200);
    assert!(caught_up.moving);
    for (op, side) in [("resign", Side::White), ("forfeit", Side::Black)] {
        let ended = run(Some(&caught_up.state), 1200, json!(side), json!({"op": op}));
        let wire = serde_json::to_value(&ended).unwrap();
        assert_eq!(
            (ended.now, ended.finished, ended.moving, ended.error),
            (5400, true, false, None)
        );
        assert_eq!(
            wire["views"]["Black"]["outcome"],
            json!({"Resigned": side.other()})
        );
        assert_eq!(ended.state.clone().restore().unwrap().moves.len(), 4);
        let after = run(
            Some(&ended.state),
            12000,
            json!(side),
            json!({"op": "resign"}),
        );
        assert_eq!(after.now, 5400);
        assert_eq!(after.error, Some("Game over."));
    }
}

#[test]
fn hostile_commands_reject_without_rewinding_elapsed_time_or_mutating_pieces() {
    let initial = Game::default();
    let origin = Hex::new(0, 4);
    let to = Hex::new(0, 3);
    let id = unit_id(&initial, origin);
    let initial = Snapshot::capture(&initial);
    let valid = order("move", id, origin, to, None);
    let with = |key: &str, value: Value| {
        let mut command = valid.clone();
        command[key] = value;
        command
    };
    let command_with_to = |q: Value, r: Value| {
        let mut command = valid.clone();
        command["mv"]["to"] = json!({"q":q,"r":r});
        command
    };
    let baseline = run(Some(&initial), 3001, Value::Null, Value::Null);
    let state = serde_json::to_value(baseline.state).unwrap();
    for (side, cmd) in [
        (Value::Null, valid.clone()),
        (json!("Visitor"), valid.clone()),
        (json!("Black"), valid.clone()),
        (json!("White"), with("id", json!(-1))),
        (json!("White"), with("id", json!(3.5))),
        (json!("White"), with("id", json!(u64::MAX))),
        (json!("White"), with("id", Value::Null)),
        (
            json!("White"),
            command_with_to(json!(i32::MAX), json!(i32::MAX)),
        ),
        (
            json!("White"),
            command_with_to(json!(i32::MIN), json!(i32::MIN)),
        ),
        (json!("White"), command_with_to(json!(i64::MAX), json!(0))),
        (json!("White"), command_with_to(json!(0.1), json!(0))),
        (
            json!("White"),
            order("move", id, Hex::new(i32::MIN, i32::MAX), to, None),
        ),
        (
            json!("White"),
            order("move", id, origin, Hex::new(0, 1), None),
        ),
        (
            json!("White"),
            order("move", id, origin, to, Some(Kind::Pawn)),
        ),
        (
            json!("White"),
            order("move", id, origin, to, Some(Kind::Knight)),
        ),
        (
            json!("White"),
            json!({"op": "Move", "id": id, "mv": valid["mv"]}),
        ),
        (
            json!("White"),
            json!({"op": "queue", "id": id, "mv": valid["mv"]}),
        ),
        (
            json!("White"),
            json!({"op": "trim", "id": id, "from": -1, "expected": []}),
        ),
        (
            json!("White"),
            json!({"op": "trim", "id": id, "from": u64::MAX, "expected": []}),
        ),
        (json!("White"), json!({"op": "resign", "side": "Black"})),
        (json!("White"), json!("resign")),
    ] {
        let result = run(Some(&initial), 3001, side.clone(), cmd.clone());
        assert!(result.error.is_some(), "accepted {cmd} as {side}");
        assert_eq!(result.now, 3001);
        assert_eq!(
            state,
            serde_json::to_value(result.state).unwrap(),
            "changed state with {cmd} as {side}"
        );
    }
    for request in [
        br#"{"ms":-1}"#.as_ref(),
        br#"{"ms":1.5}"#,
        br#"{"ms":9007199254740992}"#,
    ] {
        assert!(step(request).is_err());
    }
    let long_idle = run(None, MAX_SAFE_INTEGER, Value::Null, Value::Null);
    assert!(long_idle.finished);
    assert_eq!(long_idle.now, START_DELAY + 180_000);
}

#[test]
fn trim_requires_the_full_live_queue_owned_by_the_actor() {
    let origin = Hex::new(0, 4);
    let hop = Hex::new(0, -1);
    let id = unit_id(&Game::default(), origin);
    let first = order("move", id, origin, origin.add(hop), None);
    let second = order("queue", id, origin.add(hop), origin.add(hop.scale(2)), None);
    let third = order(
        "queue",
        id,
        origin.add(hop.scale(2)),
        origin.add(hop.scale(3)),
        None,
    );
    let frame = run(None, START_DELAY, json!("White"), first);
    let frame = run(Some(&frame.state), 0, json!("White"), second.clone());
    let frame = run(Some(&frame.state), 0, json!("White"), third.clone());
    let trim = |index, sequence: Value| json!({"op": "trim", "id": id, "from": index, "expected": sequence});
    let both = json!([second["mv"], third["mv"]]);
    assert!(
        run(Some(&frame.state), 0, json!("Black"), trim(0, both.clone()))
            .error
            .is_some()
    );
    assert!(
        run(Some(&frame.state), 0, json!("White"), trim(2, both.clone()))
            .error
            .is_some()
    );
    assert!(
        run(
            Some(&frame.state),
            0,
            json!("White"),
            trim(0, json!([second["mv"]]))
        )
        .error
        .is_some()
    );
    assert!(
        run(
            Some(&frame.state),
            0,
            json!("White"),
            trim(0, json!([third["mv"], second["mv"]]))
        )
        .error
        .is_some()
    );
    let success = run(
        Some(&frame.state),
        1199,
        json!("White"),
        trim(1, both.clone()),
    );
    assert_eq!(success.error, None);
    let view = success.views.white.restore().unwrap();
    assert_eq!(
        json!(view.unit(id).unwrap().queued()),
        json!([second["mv"]])
    );
    let stale = run(Some(&frame.state), 1200, json!("White"), trim(0, both));
    assert!(stale.error.is_some());
    let view = stale.views.white.restore().unwrap();
    assert_eq!(view.unit(id).unwrap().anchor, origin.add(hop));
    assert_eq!(json!(view.unit(id).unwrap().queued()), json!([third["mv"]]));
}

#[test]
fn simultaneous_queue_failures_remain_private_across_room_steps() {
    let mut pieces = BTreeMap::new();
    let mut plans = Vec::new();
    for (side, sign) in [(Side::White, 1), (Side::Black, -1)] {
        pieces.insert(
            Hex::new(0, 5 * sign),
            Piece {
                side,
                kind: Kind::King,
            },
        );
        let conflict = Hex::new(-2, 2).scale(sign);
        for (origin, midway) in [
            (Hex::new(-4, 2), Hex::new(-3, 2)),
            (Hex::new(-2, 0), Hex::new(-2, 1)),
        ] {
            let (origin, midway) = (origin.scale(sign), midway.scale(sign));
            pieces.insert(
                origin,
                Piece {
                    side,
                    kind: Kind::Rook,
                },
            );
            plans.push((side, origin, midway, conflict));
        }
    }
    let initial = Game::new(Position { pieces });
    let mut frame = run(
        Some(&Snapshot::capture(&initial)),
        START_DELAY,
        Value::Null,
        Value::Null,
    );
    for (side, from, middle, goal) in plans {
        let id = unit_id(&initial, from);
        frame = run(
            Some(&frame.state),
            0,
            json!(side),
            order("move", id, from, middle, None),
        );
        assert_eq!(frame.error, None);
        frame = run(
            Some(&frame.state),
            0,
            json!(side),
            order("queue", id, middle, goal, None),
        );
        assert_eq!(frame.error, None);
    }
    for ms in [1200, 0, 400] {
        frame = run(Some(&frame.state), ms, Value::Null, Value::Null);
        for (view, side, sign) in [
            (&frame.views.white, Side::White, 1),
            (&frame.views.black, Side::Black, -1),
        ] {
            let mut view = view.clone().restore().unwrap();
            assert_eq!(
                view.take_timed_queue_failure(),
                Some((4200, side, Hex::new(-2, 2).scale(sign)))
            );
            assert!(view.take_queue_failure().is_none());
        }
    }
    frame = run(Some(&frame.state), 600, Value::Null, Value::Null);
    assert!(
        frame
            .views
            .white
            .restore()
            .unwrap()
            .take_queue_failure()
            .is_none()
    );
    assert!(
        frame
            .views
            .black
            .restore()
            .unwrap()
            .take_queue_failure()
            .is_none()
    );
}

#[test]
fn rule_power_limit_and_explicit_promotion_apply_to_network_orders() {
    let mut frame = run(None, START_DELAY, Value::Null, Value::Null);
    let initial = Game::default();
    for q in -4i32..=2 {
        let from = Hex::new(q, 4 - q.max(0));
        let to = from.add(Hex::new(0, -1));
        let id = unit_id(&initial, from);
        frame = run(
            Some(&frame.state),
            0,
            json!("White"),
            order("move", id, from, to, None),
        );
        assert_eq!(frame.error, (q == 2).then_some("Not enough power."));
    }
    let king = |side| Piece {
        side,
        kind: Kind::King,
    };
    let pawn = |side| Piece {
        side,
        kind: Kind::Pawn,
    };
    let mut game = Game::new(Position {
        pieces: BTreeMap::from([
            (Hex::new(0, 5), king(Side::White)),
            (Hex::new(0, -5), king(Side::Black)),
            (Hex::new(1, -3), pawn(Side::White)),
            (Hex::new(-1, 4), pawn(Side::Black)),
        ]),
    });
    game.advance(START_DELAY);
    let state = Snapshot::capture(&game);
    let from = Hex::new(1, -3);
    let middle = Hex::new(1, -4);
    let promotion_tile = Hex::new(1, -5);
    let white = unit_id(&game, from);
    let pre_promotion = run(
        Some(&state),
        0,
        json!("White"),
        order("move", white, from, middle, None),
    );
    assert!(pre_promotion.error.is_none());
    let black_from = Hex::new(-1, 4);
    let black_to = Hex::new(-1, 5);
    let black = unit_id(&game, black_from);
    assert!(
        run(
            Some(&state),
            0,
            json!("Black"),
            order("move", black, black_from, black_to, None)
        )
        .error
        .is_some()
    );
    let black_promotion = run(
        Some(&pre_promotion.state),
        0,
        json!("Black"),
        order("move", black, black_from, black_to, Some(Kind::Rook)),
    );
    assert!(black_promotion.error.is_none());
    for invalid in [None, Some(Kind::King)] {
        assert!(
            run(
                Some(&black_promotion.state),
                0,
                json!("White"),
                order("queue", white, middle, promotion_tile, invalid)
            )
            .error
            .is_some()
        );
    }
    let planned = run(
        Some(&black_promotion.state),
        0,
        json!("White"),
        order("queue", white, middle, promotion_tile, Some(Kind::Knight)),
    );
    assert!(planned.error.is_none());
    let white_jump = promotion_tile.add(Hex::new(0, 2));
    let extension = run(
        Some(&planned.state),
        0,
        json!("White"),
        order("queue", white, promotion_tile, white_jump, None),
    );
    assert!(extension.error.is_none());
    let resolved = run(Some(&extension.state), 3600, Value::Null, Value::Null);
    let resolved = resolved.state.restore().unwrap();
    assert_eq!(resolved.unit(white).unwrap().piece.kind, Kind::Knight);
    assert_eq!(resolved.unit(white).unwrap().anchor, white_jump);
    assert_eq!(resolved.unit(black).unwrap().piece.kind, Kind::Rook);
}
