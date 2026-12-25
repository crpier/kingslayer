import assert from "node:assert/strict";
import { test } from "node:test";
import { readFileSync } from "node:fs";
import { readCreateToken, routeRequest, tokenHash } from "./http.js";
import { requestPolicy } from "../../web/codec.js";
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
  close(code, reason) { this.readyState = 3; this.code = code; this.reason = reason; }
  get state() { return this.frames.findLast((frame) => frame.type === "state"); }
  get errors() { return this.frames.filter((frame) => frame.type === "error"); }
}

// Exercise the production room and simulation with a deterministic host clock.
const module = new WebAssembly.Module(readFileSync(new URL("../../target/chess3.wasm", import.meta.url)));
const pawn = (r = 4) => ({ op: r === 4 ? "move" : "queue", id: 18,
  mv: { from: { q: 0, r }, to: { q: 0, r: r - 1 }, promotion: null } });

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
  let room = new Room(ctx, module, clock);
  assert.equal(await room.create(ROOM, await tokenHash(WHITE)), 201);

  const rig = {
    db, storage,
    get room() { return room; },
    get ticks() { return timers.size; },
    get scheduled() { return timers.values().next().value; },
    wake() { timers.clear(); room = new Room(ctx, module, clock); },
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

test("disconnect replies echo usable close codes and omit reserved codes and reasons", async () => {
  const rig = await fixture();
  for (const code of [1000, 1005, 1006, 1015, 4000, undefined]) {
    const socket = await rig.open();
    await rig.room.disconnected(socket, code, "closing");
    const echo = code === 1000 || code === 4000;
    assert.equal(socket.readyState, 3);
    assert.equal(socket.code, echo ? code : undefined);
    assert.equal(socket.reason, echo ? "closing" : undefined);
    assert.equal(socket.attachment, null);
  }
});

test("a cancelled tick cannot advance a resumed round or replace its new deadline", async () => {
  const rig = await fixture({ start: true });
  const cancelled = rig.scheduled;
  await rig.send(rig.white, "pause");
  await rig.send(rig.black, "pause");
  assert.equal(rig.ticks, 0);
  rig.jump(1000);
  await rig.send(rig.white, "resume");
  const current = rig.scheduled;
  assert.notEqual(current.at, cancelled.at);
  const count = rig.white.frames.length;
  rig.jump(1200);
  cancelled.callback();
  await rig.room.tail;
  assert.equal(rig.scheduled, current);
  assert.equal(rig.white.frames.length, count);
  await rig.tick(0);
  assert.equal(rig.white.state.view.now, 1200);
});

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
  await cmd(rig, white, 1, pawn());
  assert.match(white.errors.at(-1).message, /wait for the start/i);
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
  await rig.send(white, "command", { round: 1, seq: 3, command: pawn(), side: "Black", ms: 14_000 });
  assert.equal(white.state.ack, 3);
  assert.equal(black.state.ack, 0);
  assert.deepEqual(white.state.view.units[18].goal, pawn().mv.to);
  assert.equal(white.state.view.units[18].piece.side, "White");
  assert.deepEqual(black.state.view.units[18].queued, []);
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
  await cmd(rig, white, 1, pawn());
  await cmd(rig, white, 2, pawn(3));
  assert.deepEqual(white.state.view.units[18].queued, [pawn(3).mv]);
  assert.deepEqual(black.state.view.units[18].queued, []);
  await rig.disconnect(black);
  const frozen = white.state.view.now;
  assert.equal(white.state.ack, 2);
  assert.equal(white.state.phase, "reconnecting");
  assert.equal(rig.ticks, 0);
  rig.wake();
  await rig.alarm(30_000);
  assert.equal(white.state.phase, "finished");
  assert.equal(white.state.forfeit, "Black");
  assert.deepEqual(white.state.view.outcome, { Resigned: "White" });
  assert.equal(white.state.view.now, frozen);
  assert.deepEqual(white.state.view.units[18].queued, []);
  const returned = await rig.open(BLACK);
  await rig.send(white, "rematch");
  await rig.send(returned, "rematch");
  assert.deepEqual(white.state.rematch, { White: false, Black: false });
  assert.equal(white.state.round, 2);
  assert.equal(white.state.ack, 2);
  assert.equal(white.state.forfeit, null);
  assert.equal(white.state.view.now, 0);
  await cmd(rig, white, 3, { op: "resign" }, 1);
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

test("a hibernating room restores private plans and publishes only the authenticated view", async () => {
  const rig = await fixture({ start: true });
  await rig.tick(3100);
  await cmd(rig, rig.white, 1, pawn());
  await cmd(rig, rig.white, 2, pawn(3));
  await rig.send(rig.white, "pause");
  await rig.send(rig.black, "pause");
  assert.deepEqual(rig.db.room.checkpoint.units[18].queued, [pawn(3).mv]);
  rig.wake();
  await rig.send(rig.black, "resume");
  assert.equal(rig.white.state.phase, "playing");
  assert.equal(rig.white.state.ack, 2);
  assert.deepEqual(rig.white.state.view.units[18].queued, [pawn(3).mv]);
  assert.deepEqual(rig.black.state.view.units[18].queued, []);
  await cmd(rig, rig.white, 3, { op: "resign", side: "Black", ms: 14_000 });
  assert.match(rig.white.errors.at(-1).message, /invalid/i);
  assert.equal(rig.white.state.view.now, 3100);
  assert.equal(rig.white.state.phase, "playing");
  await rig.tick(2400);
  for (const socket of [rig.white, rig.black]) {
    assert.deepEqual(socket.state.view.units[18].anchor, { q: 0, r: 2 });
  }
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

test("pending slots and staggered hello alarms survive hibernation", async () => {
  const rig = await fixture();
  const first = await rig.open(null, "A");
  rig.jump(1000);
  const rest = [];
  for (const ip of ["A", "B", "C"]) {
    for (let i = ip === "A" ? 1 : 0; i < 4; i++) rest.push(await rig.open(null, ip));
  }
  rig.wake();
  assert.equal(await rig.room.open(new Socket(), "D"), 429);
  await rig.alarm(4000);
  assert.equal(first.code, 1008);
  assert.equal(rig.db.alarmAt, 1_006_000);
  const white = await rig.open(WHITE, "A");
  assert.equal(white.state.side, "White");
  await rig.alarm(1000);
  assert.ok(rest.every(s => s.code === 1008 && !s.state));
  assert.equal(white.readyState, 1);
});

test("a v1 attachment without an IP restores credit and releases Black on explicit leave", async () => {
  const rig = await fixture();
  const white = await rig.open(WHITE);
  const black = await rig.open(BLACK);
  delete white.attachment.ip;
  delete black.attachment.ip;
  rig.wake();
  await rig.send(black, "leave");
  assert.equal(black.code, 1000);
  assert.equal(rig.db.room.hashes.Black, null);
  assert.equal(white.state.connected.Black, false);
  const guest = await rig.open(STRANGER);
  assert.equal(guest.state.side, "Black");
  assert.equal(rig.db.room.hashes.Black, await tokenHash(STRANGER));
  for (let i = 0; i < 9; i++) await rig.send(white, "ping", { nonce: i });
  rig.jump(125);
  await rig.send(white, "ping", { nonce: 9 });
  assert.equal(white.frames.at(-1).nonce, 9);
  await rig.send(white, "ping", { nonce: 10 });
  assert.equal(white.code, 1008);
});

test("private state and acknowledgements wait for durable writes", async () => {
  const rig = await fixture({ start: true });
  await rig.tick(3100);
  const counts = [rig.white.frames.length, rig.black.frames.length];
  const put = rig.storage.put;
  const entered = Promise.withResolvers(), release = Promise.withResolvers();
  rig.storage.put = async (...args) => { entered.resolve(); await release.promise; return put(...args); };
  const move = cmd(rig, rig.white, 1, pawn());
  await entered.promise;
  assert.deepEqual([rig.white.frames.length, rig.black.frames.length], counts);
  assert.equal(rig.white.attachment.ack, 0);
  release.resolve();
  await move;
  assert.equal(rig.white.state.ack, 1);
  assert.equal(rig.white.attachment.ack, 1);
  rig.storage.put = async () => { throw Error("Write failed"); };
  await assert.rejects(cmd(rig, rig.white, 2, pawn(3)), /Write failed/);
  assert.equal(rig.white.state.ack, 1);
  assert.equal(rig.white.attachment.ack, 1);
  assert.deepEqual(rig.db.room.checkpoint.units[18].queued, []);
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
  const policy = requestPolicy(module);
  const configured = { site: "https://game.example", previews: "builds.example" };
  const allowedOrigin = (origin, settings = configured) => policy({
    endpoint: true, method: "POST", origin: origin ?? "", ...settings,
  }).status === 0;
  for (const origin of ["http://localhost:8787", "http://127.0.0.1:8787"]) {
    assert.equal(allowedOrigin(origin, {}), true);
  }
  for (const origin of [configured.site, "https://builds.example", "https://branch.builds.example"]) {
    assert.equal(allowedOrigin(origin), true, origin);
    assert.equal(allowedOrigin(origin, {}), false, origin);
  }
  assert.equal(allowedOrigin("https://branch.builds.example", { site: configured.site }), false);
  for (const origin of [null, "null", "http://localhost", "http://localhost.bad:8787", "https://builds.example.bad",
    "https://otherbuilds.example", "https://branch..builds.example", "http://game.example", "https://game.example:8443",
    "https://game.example.bad", "https://sub.game.example", "https://unrelated.example"]) {
    assert.equal(allowedOrigin(origin), false, String(origin));
  }
  const post = (body, contentType = "application/json") => new Request(`${configured.site}/api/online`, {
    method: "POST", headers: { "Content-Type": contentType }, body,
  });
  const read = request => readCreateToken(policy, request);
  assert.equal((await read(post(JSON.stringify({ token: WHITE }), "application/json; charset=utf-8"))).token, WHITE);
  assert.equal((await read(post(JSON.stringify({ token: WHITE.toUpperCase() })))).status, 400);
  assert.equal((await read(post(JSON.stringify({ token: WHITE }), "text/plain"))).status, 415);
  assert.equal((await read(post(" ".repeat(300)))).status, 413);
  assert.equal((await read(post(new Uint8Array([0xff])))).status, 400);
  const large = post("{}");
  large.headers.set("Content-Length", "257");
  assert.equal((await read(large)).status, 413);
  assert.equal(large.bodyUsed, false);
  const broken = post("{}");
  await broken.text();
  assert.equal((await read(broken)).status, 400);
});

test("Blood bounds room creation retries and selects public response headers", async () => {
  const policy = requestPolicy(module);
  const response = (result, attempt) => policy({ stage: "created", room: ROOM, result, attempt });
  assert.equal(response(409, 1).attempt, 2);
  assert.equal(response(409, 2).attempt, 3);
  assert.equal(response(409, 3).status, 503);
  assert.equal(response(500, 1).status, 503);
  assert.equal(response(201, 3).room, ROOM);
  assert.equal(response(201, 1).headers["Cache-Control"], "no-store");
  for (const [method, backoff] of [["GET", "10"], ["POST", "60"]]) {
    const limited = policy({ stage: "limited", method });
    assert.equal(limited.status, 429);
    assert.equal(limited.headers["Retry-After"], backoff);
  }
  const { room } = await fixture();
  assert.equal(await room.create(ROOM, "bad"), 400);
  assert.equal(await room.create(ROOM, await tokenHash(WHITE)), 409);
});

test("the public endpoint selects a limit only after validating the exact origin, method and query", () => {
  const policy = requestPolicy(module);
  const site = "https://branch.builds.example";
  const env = { SITE_ORIGIN: "https://game.example", PREVIEW_HOST: "builds.example" };
  const route = (method, query, origin = site, upgrade = true) => routeRequest(policy,
    new Request(`${site}/api/online${query}`, { method, headers: { Origin: origin, Upgrade: upgrade ? "WebSocket" : "" } }), env);
  const query = `?room=${ROOM}`;
  assert.equal(route("POST", "").limit, "CREATE_LIMIT");
  assert.equal(route("GET", query).limit, "CONNECT_LIMIT");
  assert.equal(route("GET", query).room, ROOM);
  assert.equal(route("POST", query).status, 400);
  assert.equal(route("PUT", "").status, 405);
  assert.equal(route("GET", query, site, false).status, 426);
  assert.equal(route("GET", query, env.SITE_ORIGIN).status, 403);
  for (const bad of [query.toUpperCase(), `${query}&room=${ROOM}`, `${query}&extra`, `?room=${"g".repeat(32)}`]) {
    assert.equal(route("GET", bad).status, 400);
  }
});
