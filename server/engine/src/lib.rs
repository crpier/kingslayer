#[allow(dead_code)] // The standalone engine uses only the room-facing subset of these rules.
#[path = "../../../src/game.rs"]
mod game;

use game::{
    Game, Kind, Move, Outcome, QUEUE_LIMIT, Rejection, START_DELAY, Side, online::Snapshot,
};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use std::cell::RefCell;

const MAX_FRAME: usize = 128 * 1024;
const MAX_SAFE_INTEGER: u64 = (1 << 53) - 1;

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", deny_unknown_fields)]
enum Command {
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
    Resign {},
    // Only the room may submit this command, after checking disconnect policy.
    Forfeit {},
}

#[derive(Deserialize)]
struct Request<'a> {
    state: Option<Snapshot>,
    ms: u64,
    #[serde(borrow)]
    side: Option<&'a RawValue>,
    #[serde(borrow)]
    command: Option<&'a RawValue>,
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct Views {
    white: Snapshot,
    black: Snapshot,
}

#[derive(Serialize)]
struct Step {
    state: Snapshot,
    views: Views,
    now: u64,
    finished: bool,
    moving: bool,
    error: Option<&'static str>,
}

fn reject(reason: Rejection) -> &'static str {
    match reason {
        Rejection::Finished => "Game over.",
        Rejection::Countdown => "Wait for the start.",
        Rejection::Committed => "Piece already committed or its queue is full.",
        Rejection::Full => "Not enough power.",
        Rejection::Illegal => "Illegal move.",
    }
}

fn check_move(
    game: &Game,
    side: Side,
    id: u64,
    mv: Move,
    queued: bool,
) -> Result<(), &'static str> {
    let unit = game
        .unit(id)
        .filter(|unit| unit.piece.side == side)
        .ok_or("That piece is not yours.")?;
    if !mv.from.on_board() || !mv.to.on_board() || mv.from == mv.to {
        return Err("Illegal move coordinates.");
    }
    let piece = if queued {
        unit.planned_piece()
    } else {
        unit.piece
    };
    let promotes = piece.kind == Kind::Pawn && !mv.to.add(side.forward()).on_board();
    match (promotes, mv.promotion) {
        (true, Some(kind)) if Kind::PROMOTIONS.contains(&kind) => Ok(()),
        (true, _) => Err("Choose a valid promotion piece."),
        (false, None) => Ok(()),
        (false, Some(_)) => Err("This move cannot promote."),
    }
}

fn apply(game: &mut Game, side: Side, command: Command) -> Result<(), &'static str> {
    if game.outcome != Outcome::Playing {
        return Err(reject(Rejection::Finished));
    }
    if game.now() < START_DELAY && !matches!(command, Command::Resign {} | Command::Forfeit {}) {
        return Err(reject(Rejection::Countdown));
    }
    match command {
        Command::Resign {} | Command::Forfeit {} => game.resign(side),
        Command::Move { id, mv } => {
            check_move(game, side, id, mv, false)?;
            game.submit(id, mv).map_err(reject)?;
        }
        Command::Queue { id, mv } => {
            check_move(game, side, id, mv, true)?;
            game.enqueue(id, mv).map_err(reject)?;
        }
        Command::Trim { id, from, expected } => {
            let unit = game
                .unit(id)
                .filter(|unit| unit.piece.side == side)
                .ok_or("That piece is not yours.")?;
            if from >= QUEUE_LIMIT || from >= expected.len() || unit.queued() != expected {
                return Err("Queue changed. Refresh and try again.");
            }
            if !game.truncate_queue(id, from) {
                return Err("Queue changed. Refresh and try again.");
            }
        }
    }
    Ok(())
}

fn step(input: &[u8]) -> Result<Step, &'static str> {
    let request: Request = serde_json::from_slice(input).map_err(|_| "Invalid engine request.")?;
    if request.ms > MAX_SAFE_INTEGER {
        return Err("Invalid elapsed time.");
    }
    let mut game = match request.state {
        Some(checkpoint) => checkpoint.restore()?,
        None => Game::default(),
    };
    game.advance(request.ms);
    let error = request.command.and_then(|command| {
        let Some(side) = request
            .side
            .and_then(|side| serde_json::from_str::<Side>(side.get()).ok())
        else {
            return Some("A seated player is required.");
        };
        let Ok(command) = serde_json::from_str(command.get()) else {
            return Some("Invalid command.");
        };
        apply(&mut game, side, command).err()
    });
    let now = game.now();
    let finished = game.outcome != Outcome::Playing;
    let moving = !finished && game.units().iter().any(|unit| unit.marching());
    let state = Snapshot::capture(&game);
    let views = Views {
        white: state.private_view(Side::White),
        black: state.private_view(Side::Black),
    };
    Ok(Step {
        state,
        views,
        now,
        finished,
        moving,
        error,
    })
}

// Only the two owned, reusable vectors back the raw ABI. JS writes the request
// bytes after engine_input, then copies the result before the next engine call.
#[derive(Default)]
struct Buffers {
    input: Vec<u8>,
    output: Vec<u8>,
}

thread_local! {
    static BUFFERS: RefCell<Buffers> = RefCell::default();
}

#[unsafe(no_mangle)]
extern "C" fn engine_input(len: usize) -> *mut u8 {
    BUFFERS.with_borrow_mut(|buffers| {
        if len == 0 || len > MAX_FRAME {
            return std::ptr::null_mut();
        }
        buffers.input.resize(len, 0);
        buffers.input.as_mut_ptr()
    })
}

#[derive(Serialize)]
struct Fatal {
    fatal: &'static str,
}

#[unsafe(no_mangle)]
extern "C" fn engine_step() -> *const u8 {
    BUFFERS.with_borrow_mut(|buffers| {
        buffers.output.clear();
        let serialized = match step(&buffers.input) {
            Ok(result) => serde_json::to_writer(&mut buffers.output, &result),
            Err(fatal) => serde_json::to_writer(&mut buffers.output, &Fatal { fatal }),
        };
        if serialized.is_err() {
            buffers.output.clear();
            return std::ptr::null();
        }
        buffers.output.as_ptr()
    })
}

#[unsafe(no_mangle)]
extern "C" fn engine_output_len() -> usize {
    BUFFERS.with_borrow(|buffers| buffers.output.len())
}

#[cfg(test)]
mod tests;
