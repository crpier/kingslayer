import assert from "node:assert/strict";
import { test } from "node:test";
import { allowedOrigin, readCreateToken, tokenHash } from "./http.js";
import { Room } from "./room.js";

const ROOM = "d".repeat(32);
const WHITE = "a".repeat(64);
const BLACK = "b".repeat(64);
const STRANGER = "c".repeat(64);

class Socket {
  readyState = 1;
  frames = [];
  attachment = null;
  serializeAttachment(value) { this.attachment = structuredClone(value); }
  deserializeAttachment() { return structuredClone(this.attachment); }
  send(text) { this.frames.push(JSON.parse(text)); }
  close() { this.readyState = 3; }
  get state() { return this.frames.findLast((frame) => frame.type === "state"); }
  get errors() { return this.frames.filter((frame) => frame.type === "error"); }
}

// A deterministic engine double isolates room behavior from Rust move legality.
function createEngine() {
  return {
    step({ state, ms, side, command }) {
      const next = structuredClone(state ?? { now: 0, outcome: "Playing", order: null, landAt: 0 });
      next.now += ms;
      let error = null;
      if (command?.op === "move") {
        if (next.now < 3000) error = "Countdown is still running.";
        else {
          next.order = { actor: side, id: command.id };
          next.landAt = next.now + 190;
        }
      }
      if (["resign", "forfeit"].includes(command?.op)) {
        next.outcome = { Resigned: side === "White" ? "Black" : "White" };
      }
      const views = Object.fromEntries(["White", "Black"].map((seat) => [seat, {
        now: next.now, outcome: next.outcome,
        order: next.order?.actor === seat ? next.order : null,
      }]));
      return {
        state: next, views, now: next.now, finished: next.outcome !== "Playing",
        moving: next.now < next.landAt, error,
      };
    },
  };
}

async function fixture({ start = false } = {}) {
  const sockets = [];
  const db = { room: undefined, alarmAt: null, puts: 0 };
  const storage = {
    async get() { return structuredClone(db.room); },
    async put(key, value) { assert.equal(key, "room"); db.room = structuredClone(value); db.puts++; },
    async deleteAll() { db.room = undefined; },
    async getAlarm() { return db.alarmAt; },
    async setAlarm(at) { db.alarmAt = at; },
    async deleteAlarm() { db.alarmAt = null; },
  };
  const ctx = {
    blockConcurrencyWhile: (callback) => callback(),
    getWebSockets: () => sockets,
    acceptWebSocket: (socket) => sockets.push(socket),
    storage,
  };
  let now = 1_000_000;
  const timers = new Map();
  let nextTimer = 0;
  const clock = {
    now: () => now,
    setTimeout(callback, ms) { timers.set(++nextTimer, { callback, at: now + ms }); return nextTimer; },
    clearTimeout(timer) { timers.delete(timer); },
  };
  let room = new Room(ctx, createEngine, clock);
  assert.equal(await room.create(ROOM, await tokenHash(WHITE)), true);

  const rig = {
    db,
    get room() { return room; },
    get ticks() { return timers.size; },
    wake() { timers.clear(); room = new Room(ctx, createEngine, clock); },
    jump(ms) { now += ms; },
    async tick(ms) {
      now += ms;
      for (const [id, timer] of [...timers]) {
        if (timer.at > now) continue;
        timers.delete(id);
        timer.callback();
      }
      await room.tail;
    },
    async alarm(ms) {
      now += ms;
      assert.ok(db.alarmAt !== null && db.alarmAt <= now, "a durable alarm must be due");
      db.alarmAt = null;
      await room.alarm();
    },
    async open(token, ip = "local") {
      const socket = new Socket();
      assert.equal(await room.open(socket, ip), 101);
      if (token) await this.hello(socket, token);
      return socket;
    },
    async hello(socket, token) { return this.send(socket, "hello", { v: 1, token }); },
    async send(socket, type, fields) { return room.message(socket, JSON.stringify({ type, ...fields })); },
    async disconnect(socket) { socket.close(); await room.disconnected(socket, 1000, ""); },
  };
  if (start) {
    rig.white = await rig.open(WHITE);
    rig.black = await rig.open(BLACK);
    await rig.send(rig.white, "ready");
    await rig.send(rig.black, "ready");
  }
  return rig;
}

const cmd = (rig, socket, seq, command, round = 1) => rig.send(socket, "command", { seq, round, command });

test("hello gates disclosure, serializes the Black claim, and persists only hashed tokens", async () => {
  const rig = await fixture();
  const white = await rig.open(WHITE);
  const black = await rig.open();
  const stranger = await rig.open();
  assert.deepEqual(black.frames, []);
  assert.deepEqual(stranger.frames, []);
  assert.equal(white.state.view, null);
  await Promise.all([rig.hello(black, BLACK), rig.hello(stranger, STRANGER)]);
  assert.equal(black.state.side, "Black");
  assert.deepEqual(stranger.errors.map(({ fatal }) => fatal), [true]);
  assert.equal(stranger.state, undefined);
  assert.deepEqual(white.state.connected, { White: true, Black: true });
  assert.deepEqual(rig.db.room.hashes, { White: await tokenHash(WHITE), Black: await tokenHash(BLACK) });
});

test("commands ack immediately; ambient ticks use elapsed time and accelerate at launch and while moving", async () => {
  const rig = await fixture({ start: true });
  const { white, black } = rig;
  assert.equal(white.state.view.now, 0);
  const before = rig.db.puts;
  await rig.tick(1370);
  await rig.tick(440);
  assert.equal(white.state.view.now, 1810);
  assert.equal(rig.db.puts, before);
  const blackFrames = black.frames.length;
  await cmd(rig, white, 1, { op: "move", id: 3 });
  assert.match(white.errors.at(-1).message, /countdown/i);
  assert.equal(white.state.ack, 1);
  assert.equal(black.frames.length, blackFrames);
  await rig.tick(1000);
  assert.equal(white.state.view.now, 2810);
  await rig.tick(189);
  assert.equal(white.state.view.now, 2810);
  await rig.tick(1);
  assert.equal(white.state.view.now, 3000);
  await cmd(rig, white, 2, { op: "forfeit" });
  assert.match(white.errors.at(-1).message, /invalid/i);
  assert.equal(white.state.ack, 2);
  await cmd(rig, white, 3, { op: "move", id: 4, side: "Black", ms: 14_000 });
  assert.equal(white.state.ack, 3);
  assert.equal(black.state.ack, 0);
  assert.deepEqual(white.state.view.order, { actor: "White", id: 4 });
  assert.equal(black.state.view.order, null);
  assert.equal(black.state.view.now, 3000);
  const afterCommand = rig.db.puts;
  await rig.tick(139);
  assert.equal(white.state.view.now, 3000);
  await rig.tick(1);
  assert.equal(white.state.view.now, 3140);
  assert.equal(rig.db.puts, afterCommand);
  const frames = white.frames.length;
  await cmd(rig, white, 3, { op: "resign" });
  assert.match(white.errors.at(-1).message, /sequence 4/);
  assert.equal(white.frames.length, frames + 2); // Error and current state, no tick.
  assert.equal(white.state.phase, "playing");
  assert.equal(white.state.ack, 3);
});

test("pause and reconnect freeze time; stale sockets cannot mutate or pause a replacement", async () => {
  const rig = await fixture({ start: true });
  const { white, black } = rig;
  rig.jump(100);
  await rig.send(white, "pause");
  assert.equal(white.state.pauseBy, "White");
  await rig.send(white, "resume");
  assert.equal(white.state.pauseBy, null);
  await rig.send(black, "pause");
  await rig.send(white, "pause");
  assert.equal(white.state.phase, "paused");
  assert.equal(rig.ticks, 0);
  await rig.tick(5000);
  assert.equal(white.state.view.now, 100);
  await rig.disconnect(black);
  assert.equal(white.state.phase, "reconnecting");
  assert.equal(white.state.remainingMs, 30_000);
  await rig.tick(2600);
  const newBlack = await rig.open(BLACK);
  assert.equal(newBlack.state.phase, "paused");
  assert.equal(newBlack.state.view.now, 100);
  assert.equal(newBlack.state.ack, 0);
  await rig.send(newBlack, "resume");
  await rig.tick(410);
  assert.equal(white.state.view.now, 510);
  const replacement = await rig.open(BLACK);
  assert.equal(replacement.state.phase, "playing");
  await cmd(rig, newBlack, 1, { op: "resign" });
  await rig.disconnect(newBlack);
  await rig.tick(400);
  assert.equal(replacement.state.phase, "playing");
  assert.equal(replacement.state.ack, 0);
});

test("checkpoint and grace alarm survive wake; rematch resets views but not socket acks", async () => {
  const rig = await fixture({ start: true });
  const { white, black } = rig;
  await rig.tick(3300);
  await cmd(rig, white, 1, { op: "move", id: 18 });
  await rig.disconnect(black);
  const frozen = white.state.view.now;
  assert.equal(white.state.ack, 1);
  assert.equal(white.state.phase, "reconnecting");
  assert.equal(rig.ticks, 0);
  rig.wake();
  await rig.alarm(30_000);
  assert.equal(white.state.phase, "finished");
  assert.equal(white.state.forfeit, "Black");
  assert.deepEqual(white.state.view.outcome, { Resigned: "White" });
  assert.equal(white.state.view.now, frozen);
  assert.deepEqual(white.state.view.order, { actor: "White", id: 18 });
  const returned = await rig.open(BLACK);
  await rig.send(white, "rematch");
  await rig.send(returned, "rematch");
  assert.deepEqual(white.state.rematch, { White: false, Black: false });
  assert.equal(white.state.round, 2);
  assert.equal(white.state.ack, 1);
  assert.equal(white.state.forfeit, null);
  assert.equal(white.state.view.now, 0);
  await cmd(rig, white, 2, { op: "resign" }, 1);
  assert.match(white.errors.at(-1).message, /round/i);
  await rig.send(white, "leave");
  assert.equal(returned.state.phase, "finished");
  assert.equal(returned.state.forfeit, null);
  await rig.alarm(10 * 60_000);
  assert.equal(rig.db.room, undefined);
  assert.equal(returned.readyState, 3);
});

test("a fourth disconnect in the same round forfeits; close is not an explicit lobby leave", async () => {
  const rig = await fixture({ start: true });
  let black = rig.black;
  for (let i = 0; i < 3; i++) {
    await rig.disconnect(black);
    assert.equal(rig.white.state.phase, "reconnecting");
    black = await rig.open(BLACK);
  }
  await rig.disconnect(black);
  assert.equal(rig.white.state.forfeit, "Black");

  const lobby = await fixture();
  const white = await lobby.open(WHITE);
  await lobby.send(white, "ready");
  await lobby.disconnect(white);
  assert.equal(lobby.db.room.ready.White, false);
  const guest = await lobby.open(BLACK);
  const host = await lobby.open(WHITE);
  await lobby.send(host, "leave");
  assert.equal(lobby.db.room, undefined);
  assert.match(guest.errors.at(-1).message, /host closed/i);
});

test("pending authentication and inactive lobbies expire without periodic ticks", async () => {
  const rig = await fixture();
  const pending = await rig.open();
  assert.equal(rig.ticks, 0);
  rig.wake();
  await rig.alarm(5000);
  assert.equal(pending.state, undefined);
  assert.equal(pending.errors.at(-1).fatal, true);
  await rig.alarm(20 * 60_000 - 5000);
  assert.equal(rig.db.room, undefined);
  assert.equal(rig.db.alarmAt, null);
});

test("hostile frames and per-IP pending connections are bounded", async () => {
  const rig = await fixture();
  const pending = await Promise.all(Array.from({ length: 4 }, () => rig.open()));
  assert.equal(await rig.room.open(new Socket(), "local"), 429);
  const fromAnotherIP = await rig.open(null, "another IP");
  await rig.room.message(fromAnotherIP, JSON.stringify({ type: "hello", v: 1, token: "😀".repeat(2200) }));
  assert.match(fromAnotherIP.errors.at(-1).message, /too large/i);
  assert.equal(fromAnotherIP.state, undefined);
  await rig.hello(pending[0], WHITE);
  for (let nonce = 0; nonce < 10; nonce++) await rig.send(pending[0], "ping", { nonce });
  assert.deepEqual(pending[0].frames.filter(({ type }) => type === "pong").map(({ nonce }) => nonce),
    Array.from({ length: 9 }, (_, i) => i));
  assert.match(pending[0].errors.at(-1).message, /too many/i);
  assert.equal(pending[0].readyState, 3);
});

test("the playing watchdog recovers missing sockets without playing through downtime", async () => {
  const rig = await fixture({ start: true });
  await rig.tick(11_000);
  // Model a runtime restart that lost one socket without dispatching its close.
  rig.black.close();
  rig.wake();
  await rig.alarm(49_000);
  assert.equal(rig.white.state.phase, "reconnecting");
  assert.equal(rig.white.state.remainingMs, 30_000);
  assert.equal(rig.white.state.view.now, 11_000);
  assert.equal(rig.ticks, 0);
});

test("origin allowlist and streamed create-body guard", async () => {
  for (const origin of ["https://kingslayer.crispier.me", "https://chess3.crispier.me", "https://chess3-cea.pages.dev", "https://preview.chess3-cea.pages.dev", "http://localhost:8787", "http://127.0.0.1:8787"]) {
    assert.equal(allowedOrigin(origin), true);
  }
  for (const origin of [null, "null", "http://localhost", "http://localhost.bad:8787", "https://chess3-cea.pages.dev.bad", "http://chess3.crispier.me", "https://foo.pages.dev", "https://chess3.crispier.me:8443", "http://kingslayer.crispier.me", "https://kingslayer.crispier.me.bad"]) {
    assert.equal(allowedOrigin(origin), false);
  }
  const post = (body, contentType = "application/json") => new Request("https://chess3.crispier.me/api/online", {
    method: "POST", headers: { "Content-Type": contentType }, body,
  });
  assert.equal(await readCreateToken(post(JSON.stringify({ token: WHITE }), "application/json; charset=utf-8")), WHITE);
  await assert.rejects(readCreateToken(post(JSON.stringify({ token: WHITE.toUpperCase() }))), { status: 400 });
  await assert.rejects(readCreateToken(post(JSON.stringify({ token: WHITE }), "text/plain")), { status: 415 });
  await assert.rejects(readCreateToken(post(" ".repeat(300))), { status: 413 });
});
