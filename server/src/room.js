import { isObject, SEAT_TOKEN, tokenHash } from "./http.js";

const SIDES = ["White", "Black"];
const CLIENT_OPS = new Set(["move", "queue", "trim", "resign"]);
const ROOM_KEY = "room";
const IDLE_SNAPSHOT_MS = 400;
const MOVING_SNAPSHOT_MS = 140;
const LAUNCH_MS = 3000; // Shared engine's START_DELAY; used only for scheduling.
const CHECKPOINT_MS = 10_000;
const WATCHDOG_MS = 60_000;
const GRACE_MS = 30_000;
const MAX_GRACES = 3; // Per side, per round. Further disconnects forfeit immediately.
const HELLO_MS = 5_000;
const LOBBY_TTL_MS = 20 * 60_000;
const FINISHED_TTL_MS = 10 * 60_000;
const PAUSED_TTL_MS = 24 * 60 * 60_000;
const MAX_PENDING = 12;
const MAX_MESSAGE_BYTES = 8_192;
const MESSAGE_BURST = 10;
const MESSAGES_PER_SECOND = 8;
const OPEN = 1;

const systemClock = {
  now: () => Date.now(),
  setTimeout: (callback, ms) => setTimeout(callback, ms),
  clearTimeout: (timer) => clearTimeout(timer),
};

const flags = () => ({ White: false, Black: false });
const emptySeats = () => ({ White: null, Black: null });
const counts = () => ({ White: 0, Black: 0 });
const isActive = (phase) => phase === "playing" || phase === "paused" || phase === "reconnecting";
const encoder = new TextEncoder();

function send(socket, value) {
  if (socket.readyState !== OPEN) return;
  try { socket.send(JSON.stringify(value)); } catch { /* Close/error handles this socket. */ }
}

function close(socket, code, reason) {
  try { socket.close(code, reason); } catch { /* Already closed or closing. */ }
}

// Owns a single room. One serial turn includes authentication, all room changes,
// the durable write, and publication. In particular no second hello can claim
// Black while the first hello is hashing its token or making the claim durable.
export class Room {
  constructor(ctx, createEngine, clock = systemClock) {
    this.ctx = ctx;
    this.storage = ctx.storage;
    this.createEngine = createEngine;
    this.clock = clock;
    this.data = null;
    this.engine = null;
    this.views = null;
    this.gameNow = null;
    this.moving = false;
    this.lastBroadcastAt = null;
    this.sessions = new Map();
    this.seats = emptySeats();
    this.timer = null;
    this.alarmAt = null;
    this.snapshot = false;
    this.ackSocket = null;
    this.dirty = false;
    this.recovering = true;
    this.savedGameAt = null;
    this.tail = ctx.blockConcurrencyWhile(async () => {
      [this.data, this.alarmAt] = await Promise.all([
        this.storage.get(ROOM_KEY), this.storage.getAlarm(),
      ]);
      this.data ??= null;
      this.savedGameAt = this.data?.clockAt ?? null;
      for (const socket of ctx.getWebSockets()) {
        const session = socket.deserializeAttachment();
        if (!session || socket.readyState !== OPEN) continue;
        this.sessions.set(socket, session);
        if (session.side !== null) this.seats[session.side] = socket;
      }
    });
  }

  event(action) {
    const result = this.tail.then(async () => {
      const value = await action();
      await this.flush();
      if (this.snapshot || this.ackSocket) {
        const only = this.snapshot ? null : this.ackSocket;
        this.snapshot = false;
        this.ackSocket = null;
        this.publish(this.clock.now(), only);
      }
      this.scheduleTick();
      return value;
    });
    this.tail = result.catch(() => {});
    return result;
  }

  create(room, whiteHash) {
    return this.event(() => {
      const at = this.clock.now();
      this.maintain(at);
      if (this.data) return false;
      this.data = {
        room, hashes: { White: whiteHash, Black: null }, round: 1, phase: "lobby",
        ready: flags(), rematch: flags(), pauseBy: null, forfeit: null,
        expiresAt: at + LOBBY_TTL_MS, watchAt: null, afterReconnect: null,
        deadlines: emptySeats(), gracesUsed: counts(), checkpoint: null, clockAt: null,
      };
      this.dirty = true;
      return true;
    });
  }

  open(socket, ip) {
    return this.event(() => {
      const at = this.clock.now();
      this.maintain(at);
      if (!this.data) return 404;
      const pending = [...this.sessions.values()].filter((session) => session.side === null);
      if (pending.length >= MAX_PENDING || pending.filter((session) => session.ip === ip).length >= 4) {
        return 429;
      }
      this.ctx.acceptWebSocket(socket);
      const session = { side: null, helloBy: at + HELLO_MS, ip, ack: 0, credit: MESSAGE_BURST, refillAt: at };
      this.sessions.set(socket, session);
      socket.serializeAttachment(session);
      return 101;
    });
  }

  message(socket, message) {
    return this.event(async () => {
      const at = this.clock.now();
      this.maintain(at);
      const session = this.sessions.get(socket);
      if (!session) return; // Includes sockets superseded by a new hello.
      if (!this.takeCredit(session, at)) {
        this.fatal(socket, "Too many messages. Reconnect to continue.", at);
        return;
      }
      socket.serializeAttachment(session);
      if (typeof message !== "string") {
        this.fatal(socket, "Only JSON text messages are supported.", at, 1003);
        return;
      }
      if (message.length > MAX_MESSAGE_BYTES || encoder.encode(message).byteLength > MAX_MESSAGE_BYTES) {
        this.fatal(socket, "Message is too large.", at, 1009);
        return;
      }
      let body;
      try { body = JSON.parse(message); } catch { /* Handled below. */ }
      if (!isObject(body) || typeof body.type !== "string") {
        if (session.side === null) this.fatal(socket, "Expected a v1 hello message.", at);
        else this.error(socket, "Expected a JSON message with a type.");
        return;
      }
      if (session.side === null) {
        await this.hello(socket, session, body);
      } else {
        this.handle(socket, session, body, at);
      }
    });
  }

  disconnected(socket, code, reason) {
    return this.event(() => {
      const at = this.clock.now();
      this.maintain(at);
      this.drop(socket, at);
      // Acknowledge the peer's close where needed; reserved codes cannot be sent.
      if (code >= 1000 && code < 5000 && ![1004, 1005, 1006, 1015].includes(code)) {
        close(socket, code, reason);
      } else {
        close(socket);
      }
    });
  }

  alarm() {
    return this.event(async () => {
      // The alarm is consumed by the runtime. An intervening event may already
      // have set a new one, so read rather than unconditionally clearing it.
      this.alarmAt = await this.storage.getAlarm();
      const at = this.clock.now();
      this.maintain(at);
      if (this.data?.phase === "playing") this.advance(at);
    });
  }

  takeCredit(session, at) {
    const elapsed = Math.max(0, at - session.refillAt);
    session.credit = Math.min(MESSAGE_BURST, session.credit + elapsed * MESSAGES_PER_SECOND / 1000);
    session.refillAt = Math.max(at, session.refillAt);
    if (session.credit < 1) return false;
    session.credit -= 1;
    return true;
  }

  async hello(socket, session, body) {
    if (body.type !== "hello" || body.v !== 1 || typeof body.token !== "string" || !SEAT_TOKEN.test(body.token)) {
      this.fatal(socket, "Expected a v1 hello with a valid seat token.", this.clock.now());
      return;
    }
    const hash = await tokenHash(body.token);
    const at = this.clock.now();
    this.maintain(at);
    if (!this.sessions.has(socket)) return;
    const r = this.data;
    let side = SIDES.find((seat) => r.hashes[seat] === hash);
    if (!side) {
      if (r.phase !== "lobby" || r.hashes.Black !== null) {
        this.fatal(socket, "Both seats are already claimed.", at);
        return;
      }
      side = "Black";
      r.hashes.Black = hash;
      this.dirty = true;
    }
    if (r.phase === "playing") this.advance(at);
    const previous = this.seats[side];
    if (previous) {
      // Replacing an already-connected seat does not pause the game. Drop its
      // authority before closing so a queued command or close cannot affect it.
      this.sessions.delete(previous);
      if (previous.readyState === OPEN) previous.serializeAttachment(null);
      this.error(previous, "This seat was opened in another connection.", true);
      close(previous, 4001, "Seat replaced");
    }
    session.side = side;
    session.helloBy = null;
    delete session.ip;
    this.seats[side] = socket;
    socket.serializeAttachment(session);
    if (r.phase === "lobby") this.touchLobby(at);
    if (r.phase === "reconnecting" && r.deadlines[side] !== null) {
      r.deadlines[side] = null;
      if (SIDES.every((seat) => this.seats[seat])) {
        r.phase = r.afterReconnect;
        r.afterReconnect = null;
        if (r.phase === "playing") this.playAt(at);
        else r.expiresAt = at + PAUSED_TTL_MS;
      }
      this.dirty = true;
    }
    this.snapshot = true;
  }

  handle(socket, session, body, at) {
    const r = this.data;
    const { side } = session;
    switch (body.type) {
      case "ping":
        if (Object.hasOwn(body, "nonce")) send(socket, { type: "pong", nonce: body.nonce });
        else this.error(socket, "Ping requires a nonce.");
        break;
      case "ready":
        if (r.phase !== "lobby") {
          this.error(socket, "The lobby is no longer waiting for players.");
        } else if (!r.ready[side]) {
          r.ready[side] = true;
          this.touchLobby(at);
          if (SIDES.every((seat) => r.ready[seat] && this.seats[seat])) this.start(at);
          this.snapshot = true;
        }
        break;
      case "command":
        this.command(socket, session, body, at);
        break;
      case "pause":
        if (r.phase !== "playing") {
          this.error(socket, "A pause can only be requested while playing.");
          break;
        }
        this.advance(at);
        if (r.phase !== "playing") break;
        if (r.pauseBy === null) {
          r.pauseBy = side;
        } else if (r.pauseBy !== side) {
          r.phase = "paused";
          r.watchAt = null;
          r.expiresAt = at + PAUSED_TTL_MS;
        } else {
          break;
        }
        this.dirty = this.snapshot = true;
        break;
      case "resume":
        if (r.phase === "paused") {
          r.phase = "playing";
          r.pauseBy = null;
          this.playAt(at);
          this.snapshot = true;
        } else if (r.phase === "playing" && r.pauseBy === side) {
          this.advance(at);
          r.pauseBy = null;
          this.dirty = this.snapshot = true;
        } else {
          this.error(socket, "You have no pause to resume or cancel.");
        }
        break;
      case "rematch":
        if (r.phase !== "finished") {
          this.error(socket, "A rematch is only available after the round ends.");
        } else if (!r.rematch[side]) {
          r.rematch[side] = true;
          if (SIDES.every((seat) => r.rematch[seat] && this.seats[seat])) {
            r.round++;
            this.start(at);
          }
          this.dirty = this.snapshot = true;
        }
        break;
      case "leave":
        this.leave(socket, side, at);
        break;
      default:
        this.error(socket, "Unknown message type.");
    }
  }

  command(socket, session, body, at) {
    const r = this.data;
    // Clients need the ack before sending dependent orders. Reply immediately
    // (also on rejection); notify the other seat only when the game changes.
    this.ackSocket = socket;
    this.advance(at);
    // Ordered WebSockets use consecutive sequence numbers; no replay on reconnect.
    if (!Number.isSafeInteger(body.seq) || body.seq !== session.ack + 1) {
      this.error(socket, `Expected command sequence ${session.ack + 1}.`);
    } else {
      session.ack = body.seq;
      socket.serializeAttachment(session);
      const command = body.command;
      let error;
      if (!Number.isSafeInteger(body.round) || body.round !== r.round) {
        error = "This command is for a different round.";
      } else if (!isObject(command) || !CLIENT_OPS.has(command.op)) {
        error = "Invalid game command.";
      } else if (r.phase !== "playing" && !(command.op === "resign" && isActive(r.phase))) {
        error = "The game is not playing.";
      } else {
        // WASM validates the command and unit ownership against the authenticated
        // side. Neither the actor nor elapsed time comes from the message.
        const result = this.step(0, session.side, command);
        error = result.error;
        if (!error) this.dirty = this.snapshot = true;
        if (result.finished) this.finish(at);
      }
      if (error) this.error(socket, error);
    }
  }

  leave(socket, side, at) {
    const r = this.data;
    if (r.phase === "lobby" && side === "White") {
      this.destroy("The host closed the lobby.");
      return;
    }
    this.advance(at);
    if (isActive(r.phase)) this.conclude(side, "resign", at);
    if (r.phase === "lobby") {
      // Black deliberately released the seat, as opposed to just refreshing.
      r.hashes.Black = null;
      this.touchLobby(at);
    }
    this.drop(socket, at);
    close(socket, 1000, "Left room");
  }

  maintain(at) {
    for (const [socket, session] of this.sessions) {
      if (session.side === null && at >= session.helloBy) {
        this.fatal(socket, "Timed out waiting for hello.", at);
      }
    }
    const r = this.data;
    if (!r) return;
    if (r.expiresAt !== null && at >= r.expiresAt) {
      this.destroy("This room has expired.");
      return;
    }
    if (this.recovering) {
      this.recovering = false;
      // Normal hibernation preserves socket attachments. After a restart where
      // sockets really are gone, freeze at the stored checkpoint and recover
      // missing seats without simulating an unwitnessed period of play.
      for (const side of SIDES) {
        if (!this.seats[side]) this.seatGone(side, at);
      }
    }
    if (r.phase === "reconnecting") {
      const loser = SIDES.filter((side) => r.deadlines[side] !== null && r.deadlines[side] <= at)
        .sort((a, b) => r.deadlines[a] - r.deadlines[b])[0];
      if (loser) this.conclude(loser, "forfeit", at);
    }
    if (r.phase === "playing" && r.watchAt <= at) {
      r.watchAt = at + WATCHDOG_MS;
      this.dirty = true;
    }
  }

  drop(socket, at) {
    const session = this.sessions.get(socket);
    if (!session) return;
    this.sessions.delete(socket);
    const { side } = session;
    if (!side || this.seats[side] !== socket) return;
    this.seats[side] = null;
    this.advance(at);
    this.seatGone(side, at);
    this.snapshot = true;
  }

  seatGone(side, at) {
    const r = this.data;
    if (r.phase === "lobby") {
      if (r.ready[side]) {
        r.ready[side] = false;
        this.dirty = true;
      }
    } else if (r.phase === "finished") {
      if (r.rematch[side]) {
        r.rematch[side] = false;
        this.dirty = true;
      }
    } else if (isActive(r.phase) && r.deadlines[side] === null) {
      if (r.gracesUsed[side] >= MAX_GRACES) {
        this.conclude(side, "forfeit", at);
        return;
      }
      if (r.phase !== "reconnecting") {
        r.afterReconnect = r.phase;
        r.phase = "reconnecting";
        r.watchAt = null;
        // The grace deadline supersedes a paused-room inactivity deadline.
        r.expiresAt = null;
      }
      r.gracesUsed[side]++;
      r.deadlines[side] = at + GRACE_MS;
      this.dirty = this.snapshot = true;
    }
  }

  touchLobby(at) {
    this.data.expiresAt = at + LOBBY_TTL_MS;
    this.dirty = true;
  }

  playAt(at) {
    const r = this.data;
    r.clockAt = at;
    r.watchAt = at + WATCHDOG_MS;
    r.expiresAt = null;
    this.dirty = true;
  }

  start(at) {
    const r = this.data;
    r.checkpoint = null;
    r.phase = "playing";
    r.pauseBy = r.forfeit = r.afterReconnect = null;
    r.deadlines = emptySeats();
    r.gracesUsed = counts();
    r.rematch = flags();
    this.step(0);
    this.playAt(at);
  }

  finish(at) {
    const r = this.data;
    r.phase = "finished";
    r.pauseBy = r.afterReconnect = r.watchAt = null;
    r.deadlines = emptySeats();
    r.expiresAt = at + FINISHED_TTL_MS;
    this.dirty = this.snapshot = true;
  }

  conclude(side, op, at) {
    const result = this.step(0, side, { op });
    if (!result.finished) throw new Error("Engine did not finish the round.");
    if (op === "forfeit") this.data.forfeit = side;
    this.finish(at);
  }

  step(ms, side = null, command = null) {
    const r = this.data;
    this.engine ??= this.createEngine();
    const result = this.engine.step({ state: r.checkpoint, ms, side, command });
    r.checkpoint = result.state;
    this.views = result.views;
    this.gameNow = result.now;
    this.moving = result.moving;
    return result;
  }

  advance(at) {
    const r = this.data;
    if (r?.phase !== "playing" || at <= r.clockAt) return;
    const result = this.step(at - r.clockAt);
    r.clockAt = at;
    if (result.finished) this.finish(at);
    else if (at - this.savedGameAt >= CHECKPOINT_MS) this.dirty = true;
  }

  scheduleTick() {
    const r = this.data;
    if (r?.phase !== "playing") {
      if (this.timer) this.clock.clearTimeout(this.timer.handle);
      this.timer = null;
      this.lastBroadcastAt = null;
      return;
    }
    // Commands already send full snapshots on success. Between them, send at
    // a faster cadence only while pieces are moving, and don't wait out a full
    // idle interval at launch. All ticks still advance by actual elapsed time.
    const now = this.clock.now();
    const interval = this.moving ? MOVING_SNAPSHOT_MS : IDLE_SNAPSHOT_MS;
    let at = (this.lastBroadcastAt ?? now) + interval;
    if (this.gameNow !== null && this.gameNow < LAUNCH_MS) {
      at = Math.min(at, r.clockAt + LAUNCH_MS - this.gameNow);
    }
    if (this.timer?.at === at) return;
    if (this.timer) this.clock.clearTimeout(this.timer.handle);
    const timer = { at };
    this.timer = timer;
    timer.handle = this.clock.setTimeout(() => {
      void this.event(() => {
        if (this.timer !== timer) return;
        this.timer = null;
        const at = this.clock.now();
        this.maintain(at);
        if (this.data?.phase === "playing") {
          this.advance(at);
          this.snapshot = true;
        }
      }).catch(() => {
        // Never emit request bodies, tokens, or engine checkpoints to logs.
        console.error("Online room tick failed.");
      });
    }, Math.max(0, at - now));
  }

  async flush() {
    const r = this.data;
    const deadlines = [r?.expiresAt, r?.watchAt, r?.deadlines.White, r?.deadlines.Black];
    for (const session of this.sessions.values()) deadlines.push(session.helloBy);
    const desired = Math.min(...deadlines.filter(Number.isFinite));
    const alarmAt = Number.isFinite(desired) ? desired : null;
    const pending = [];
    if (this.dirty) {
      pending.push(r ? this.storage.put(ROOM_KEY, r) : this.storage.deleteAll());
    }
    if (alarmAt !== this.alarmAt) {
      pending.push(alarmAt === null ? this.storage.deleteAlarm() : this.storage.setAlarm(alarmAt));
    }
    if (pending.length) await Promise.all(pending);
    if (this.dirty) this.savedGameAt = r?.clockAt ?? null;
    this.dirty = false;
    this.alarmAt = alarmAt;
  }

  publish(at, only) {
    const r = this.data;
    const connected = { White: !!this.seats.White, Black: !!this.seats.Black };
    if (!r || (!connected.White && !connected.Black)) return;
    if (!only && r.phase === "playing") this.lastBroadcastAt = r.clockAt;
    // A zero-elapsed read reconstructs private views after waking from hibernation.
    if (r.phase !== "lobby" && this.views === null) this.step(0);
    const remainingMs = r.phase === "reconnecting"
      ? Math.max(0, Math.min(...Object.values(r.deadlines).filter(Number.isFinite)) - at)
      : null;
    for (const side of SIDES) {
      const socket = this.seats[side];
      if (!socket || (only && socket !== only)) continue;
      send(socket, {
        type: "state", v: 1, room: r.room, side, round: r.round, phase: r.phase,
        connected, ready: r.ready, pauseBy: r.pauseBy, rematch: r.rematch,
        remainingMs, forfeit: r.forfeit, ack: this.sessions.get(socket).ack,
        view: r.phase === "lobby" ? null : this.views[side],
      });
    }
  }

  error(socket, message, fatal = false) {
    send(socket, { type: "error", message, fatal });
  }

  fatal(socket, message, at, code = 1008) {
    this.error(socket, message, true);
    this.drop(socket, at);
    close(socket, code, "Online protocol error");
  }

  destroy(message) {
    for (const socket of this.sessions.keys()) {
      // Even at expiry, unauthenticated sockets learn no seat or game data.
      this.error(socket, message, true);
      close(socket, 4004, "Room closed");
    }
    this.sessions.clear();
    this.seats = emptySeats();
    this.views = this.engine = this.data = this.gameNow = null;
    this.moving = false;
    this.dirty = true;
  }
}
