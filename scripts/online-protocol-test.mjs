// Run against an already-running Worker: ONLINE_URL=http://127.0.0.1:8787/ node scripts/online-protocol-test.mjs
import assert from 'node:assert/strict';
import { randomBytes } from 'node:crypto';
import { setTimeout as delay } from 'node:timers/promises';
import WebSocket from 'ws'; // Existing Wrangler/Miniflare dependency; supports an explicit Origin.

const api = new URL('/api/online', process.env.ONLINE_URL || 'http://127.0.0.1:8787/');
const origin = api.origin;
const tokens = Array.from({ length: 3 }, () => randomBytes(32).toString('hex'));
const cleanup = [];
const timeout = 15_000;

async function until(read, label, ms = timeout) {
  const end = performance.now() + ms;
  do {
    const result = read();
    if (result !== undefined) return result;
    await delay(15);
  } while (performance.now() < end);
  throw new Error(`Timed out: ${label}`);
}

const hex = r => ({ q: 0, r });
const mv = (from, to, promotion = null) => ({ from: hex(from), to: hex(to), promotion });
const same = (a, b) => a?.q === b.q && a?.r === b.r;
const unit = (state, id) => state.view?.units?.find(u => u.id === id);
const pawn = (state, side, r) => state.view.units.find(u => u.piece.side === side &&
  u.piece.kind === 'Pawn' && same(u.anchor, hex(r)));
const playing = s => s.phase === 'playing';
const countdown = s => playing(s) && s.view.now < 3000;
const started = s => playing(s) && s.view.now >= 3000;
const rejected = frame => frame.type === 'error' && frame.fatal === false &&
  typeof frame.message === 'string' && frame.message.trim().length > 0;

function checkState(s, room, side) {
  assert.ok(s.v === 1 && s.room === room && s.side === side, `${side}: v1 seat and room`);
  assert.ok(Number.isInteger(s.round) && s.round >= 1 && Number.isInteger(s.ack) && s.ack >= 0,
    `${side}: round and ack`);
  assert.ok(['lobby', 'playing', 'paused', 'reconnecting', 'finished'].includes(s.phase), `${side}: valid phase`);
  for (const field of ['connected', 'ready', 'rematch']) {
    assert.ok(['White', 'Black'].every(seat => typeof s[field]?.[seat] === 'boolean'), `${side}: ${field} flags`);
  }
  assert.ok([null, 'White', 'Black'].includes(s.pauseBy) && [null, 'White', 'Black'].includes(s.forfeit),
    `${side}: pauseBy and forfeit markers`);
  assert.ok(s.remainingMs === null || (Number.isFinite(s.remainingMs) && s.remainingMs >= 0), `${side}: grace`);
  if (s.phase === 'lobby') assert.ok(s.view === null, `${side}: no game view in lobby`);
  else {
    assert.ok(Number.isInteger(s.view?.now) && s.view.now >= 0 && Array.isArray(s.view?.units) &&
      s.view.units.length > 0 && s.view.outcome != null, `${side}: complete game view`);
    assert.ok(s.view.units.every(u => u.piece.side === side || u.queued?.length === 0),
      `${side}: opponent queue must not be sent`);
  }
}

function socket(room, label, requestOrigin = origin) {
  const url = new URL(api);
  url.protocol = api.protocol === 'https:' ? 'wss:' : 'ws:';
  url.searchParams.set('room', room);
  const ws = new WebSocket(url, { origin: requestOrigin, handshakeTimeout: timeout });
  cleanup.push(ws);
  const frames = [];
  let badFrame = false;
  let failed = false;
  let upgraded = false;
  let status;
  ws.on('open', () => { upgraded = true; });
  ws.on('error', () => { failed = true; });
  ws.on('unexpected-response', (_request, response) => {
    status = response.statusCode;
    response.resume();
    ws.terminate();
  });
  ws.on('message', data => {
    try {
      const raw = data.toString();
      if (tokens.some(token => raw.toLowerCase().includes(token))) {
        badFrame = true;
        return;
      }
      const frame = JSON.parse(raw);
      if (label === 'White' || label === 'Black') {
        if (frame.type === 'state') checkState(frame, room, label);
      }
      frames.push(frame);
    } catch (error) {
      // Validation errors below are our own fixed labels; don't include the payload.
      badFrame = error instanceof assert.AssertionError ? error.message : true;
    }
  });
  const healthy = () => assert.ok(!badFrame, `${label}: ${typeof badFrame === 'string' ? badFrame : 'invalid frame or secret in payload'}`);
  function wait(match, what, from = 0) {
    let next = from;
    return until(() => {
      healthy();
      while (next < frames.length) {
        const frame = frames[next++];
        if (match(frame)) return frame;
      }
      assert.ok(ws.readyState !== WebSocket.CLOSED, `${label}: closed before ${what}`);
    }, `${label}: ${what}`);
  }
  return {
    frames, healthy,
    mark: () => frames.length,
    send: frame => ws.send(JSON.stringify(frame)),
    close: () => ws.close(),
    closed: () => until(() => ws.readyState === WebSocket.CLOSED ? true : undefined, `${label}: socket closed`),
    hello: (token, v = 1) => ws.send(JSON.stringify({ type: 'hello', v, token })),
    opened: () => until(() => {
      assert.ok(!failed && status === undefined, `${label}: WebSocket upgrade failed`);
      if (upgraded) return true;
    }, `${label}: WebSocket upgrade`),
    denied: () => until(() => {
      assert.ok(!upgraded, `${label}: upgraded with an unapproved Origin`);
      if (status !== undefined) return status;
    }, `${label}: HTTP rejection`),
    wait,
    state: (match, what, from) => wait(f => f.type === 'state' && match(f), what, from),
  };
}

const cmd = (peer, seq, command, round = 1) => peer.send({ type: 'command', round, seq, command });
async function rejectCommand(peer, seq, command, label, round = 1) {
  const mark = peer.mark();
  cmd(peer, seq, command, round);
  const [, state] = await Promise.all([
    peer.wait(rejected, `${label}: nonfatal error`, mark),
    peer.state(s => s.ack === seq, `${label}: ack ${seq}`, mark),
  ]);
  return state;
}

async function run() {
  const [hostToken, guestToken, strangerToken] = tokens;
  const creation = await fetch(api, {
    method: 'POST', headers: { 'Content-Type': 'application/json', Origin: origin },
    body: JSON.stringify({ token: hostToken }), signal: AbortSignal.timeout(timeout), redirect: 'error',
  });
  assert.ok(creation.status === 201, `Room creation: expected HTTP 201, got ${creation.status}`);
  const body = await creation.text();
  assert.ok(!body.toLowerCase().includes(hostToken), 'Room creation does not echo the host secret');
  const { room } = JSON.parse(body);
  assert.ok(typeof room === 'string' && /^[a-f0-9]{32}$/.test(room), 'Server returned a valid room ID');

  const denied = socket(room, 'unapproved origin', 'https://not-chess.invalid');
  const status = await denied.denied();
  assert.ok(status >= 400 && status < 500, 'Unapproved Origin must receive a client-error HTTP response');

  const white = socket(room, 'White');
  await white.opened();
  await delay(150); // Intentional silence check on an open but unauthenticated socket.
  white.healthy();
  assert.ok(white.frames.length === 0, 'No frames before hello');
  white.hello(hostToken);
  const lobby = await white.state(s => s.phase === 'lobby', 'host lobby state');
  assert.ok(lobby.round === 1 && lobby.ack === 0 && lobby.connected.White && !lobby.connected.Black &&
    !lobby.ready.White && !lobby.ready.Black, 'Fresh host lobby flags');

  const wrongVersion = socket(room, 'wrong version');
  await wrongVersion.opened();
  wrongVersion.hello(strangerToken, 2);
  await wrongVersion.wait(f => f.type === 'error' && f.fatal === true, 'fatal version rejection');
  await wrongVersion.closed();
  assert.ok(wrongVersion.frames.every(f => f.type !== 'state'), 'Wrong protocol version disclosed no game state');

  let black = socket(room, 'Black');
  await black.opened();
  black.hello(guestToken);
  await Promise.all([white, black].map(peer => peer.state(s => s.phase === 'lobby' && s.connected.White && s.connected.Black,
    'both seats connected')));
  const extra = socket(room, 'extra client');
  await extra.opened();
  extra.hello(strangerToken);
  await extra.wait(f => f.type === 'error' && f.fatal === true, 'fatal extra-client rejection');
  await extra.closed();
  assert.ok(extra.frames.every(f => f.type !== 'state'), 'Unknown third client disclosed no game state');

  black.send({ type: 'ping', nonce: 'protocol-probe' });
  await black.wait(f => f.type === 'pong' && f.nonce === 'protocol-probe', 'pong echoes nonce');
  white.send({ type: 'ready' });
  await black.state(s => s.phase === 'lobby' && s.ready.White && !s.ready.Black, 'only White ready');
  black.send({ type: 'ready' });
  const [opening] = await Promise.all([white, black].map(peer => peer.state(countdown, 'round-one countdown')));
  const w = pawn(opening, 'White', 4);
  const b = pawn(opening, 'Black', -4);
  assert.ok(w && b && w.id !== b.id, 'Starting pawns have distinct shared IDs');
  const wMove = { op: 'move', id: w.id, mv: mv(4, 3) };
  const bMove = { op: 'move', id: b.id, mv: mv(-4, -3) };
  await rejectCommand(white, 1, wMove, 'move during countdown');
  await Promise.all([white, black].map(peer => peer.state(started, 'countdown ended')));

  await rejectCommand(white, 2, bMove, 'other seat move');
  await rejectCommand(white, 3, { ...wMove, mv: { ...wMove.mv, to: { q: 2147483647, r: 2147483647 } } },
    'off-board coordinates');
  await rejectCommand(white, 4, { ...wMove, mv: mv(4, 3, 'King') }, 'invalid promotion');
  // Submit simultaneously, then use a long flank route for queue assertions.
  // Acks arrive immediately, but the long move gives the test time to check the queue before it starts draining.
  const flank = r => ({ q: -5, r });
  const rook = opening.view.units.find(u => u.piece.side === 'White' && u.piece.kind === 'Rook' &&
    same(u.anchor, { q: -4, r: 5 }));
  assert.ok(rook, 'Starting flank rook');
  const order = (op, from, to) => ({ op, id: rook.id, mv: { from, to, promotion: null } });
  cmd(white, 5, order('move', rook.anchor, flank(5)));
  cmd(black, 1, bMove);
  const reachedLane = s => same(unit(s, rook.id)?.anchor, flank(5)) && same(unit(s, b.id)?.anchor, hex(-3));
  await Promise.all([white, black].map(peer => peer.state(reachedLane, 'both simultaneous orders settle')));
  const next = order('queue', flank(0), flank(2));
  const last = order('queue', flank(2), flank(3));
  const wm = white.mark(), bm = black.mark();
  cmd(white, 6, order('move', flank(5), flank(0)));
  cmd(white, 7, next);
  cmd(white, 8, last);
  const queued = await white.state(s => s.ack === 8 && unit(s, rook.id)?.queued.length === 2, 'two private queued legs', wm);
  const staleTrim = await rejectCommand(white, 9, { op: 'trim', id: rook.id, from: 0, expected: [next.mv] }, 'stale trim');
  assert.ok(unit(staleTrim, rook.id)?.queued.length === 2, 'Stale trim leaves queue intact');
  cmd(white, 10, { op: 'trim', id: rook.id, from: 1, expected: [next.mv, last.mv] });
  await white.state(s => s.ack === 10 && unit(s, rook.id)?.queued.length === 1 &&
    same(unit(s, rook.id).queued[0].to, next.mv.to), 'valid trim removes only suffix', wm);
  await black.state(s => s.ack === 1 && s.view.now >= queued.view.now && unit(s, rook.id)?.queued.length === 0,
    'observer processed own move but has no White queue', bm);
  const settled = s => same(unit(s, rook.id)?.anchor, flank(2)) && same(unit(s, b.id)?.anchor, hex(-3)) &&
    unit(s, rook.id)?.queued.length === 0;
  const whiteLanded = await white.state(settled, 'the kept queue leg settles', wm);
  await black.state(s => s.view.now >= whiteLanded.view.now && settled(s), 'Black sees the same landing', bm);

  const replay = white.mark();
  cmd(white, 10, { op: 'resign' });
  await white.wait(rejected, 'duplicate seq rejected', replay);
  white.send({ type: 'pause' });
  const offered = await white.state(s => playing(s) && s.pauseBy === 'White', 'still playing after duplicate seq', replay);
  assert.ok(offered.ack === 10 && offered.view.outcome === 'Playing', 'Replay did not advance ack or resign seat');
  const cancel = black.mark();
  white.send({ type: 'resume' });
  await black.state(s => playing(s) && s.pauseBy === null, 'proposer can cancel pause vote', cancel);

  const disconnect = white.mark();
  black.close();
  const waiting = await white.state(s => s.phase === 'reconnecting' && !s.connected.Black, 'Black disconnect pauses', disconnect);
  assert.ok(waiting.remainingMs > 0 && waiting.remainingMs <= 30_000 && settled(waiting), 'Reconnect grace preserves board');
  const frozen = await rejectCommand(white, 11, order('move', flank(2), flank(3)), 'move during reconnect');
  assert.ok(frozen.phase === 'reconnecting' && frozen.view.now === waiting.view.now && settled(frozen),
    'Game time stays frozen during reconnect');
  black = socket(room, 'Black');
  await black.opened();
  black.hello(guestToken);
  const resumed = await black.state(s => playing(s) && s.connected.White && s.connected.Black, 'same token resumes Black');
  assert.ok(resumed.ack === 0 && resumed.round === 1 && settled(resumed), 'Reconnect resets only the socket sequence');
  await white.state(s => playing(s) && s.connected.Black && settled(s), 'White sees return', disconnect);

  cmd(black, 1, { op: 'resign' });
  await Promise.all([white, black].map(peer => peer.state(s => s.phase === 'finished' && s.view.outcome?.Resigned === 'White',
    'White wins when Black resigns')));
  white.send({ type: 'rematch' });
  await black.state(s => s.phase === 'finished' && s.rematch.White && !s.rematch.Black, 'one rematch vote');
  black.send({ type: 'rematch' });
  const [secondWhite, secondBlack] = await Promise.all([white, black].map(peer => peer.state(s => s.round === 2 && countdown(s),
    'fresh countdown in round two')));
  assert.ok(secondWhite.ack === 11 && secondBlack.ack === 1 && !secondWhite.rematch.White && !secondWhite.rematch.Black &&
    same(unit(secondWhite, rook.id)?.anchor, rook.anchor), 'Rematch resets board/votes, not socket seq');
  const stale = await rejectCommand(white, 12, { op: 'resign' }, 'old round command');
  assert.ok(stale.round === 2 && stale.phase === 'playing' && stale.view.outcome === 'Playing', 'Old round cannot mutate new game');
  white.send({ type: 'leave' });
  await black.state(s => s.round === 2 && s.phase === 'finished' && s.view.outcome?.Resigned === 'Black',
    'Black wins by resignation when White leaves');
  for (const peer of [white, black, wrongVersion, extra]) peer.healthy();
  console.log('Online v1 protocol passed: authentication, origins, roles, countdown, orders, private queues, stale commands, reconnect, rematch, leave');
}

try {
  await run();
} catch (error) {
  // Never emit frame dumps, response bodies, or untrusted errors containing credentials.
  const message = error instanceof SyntaxError ? 'Invalid JSON in room creation response' : String(error.message);
  console.error(`Online protocol failed: ${message.replace(/[a-f0-9]{64}/gi, '[redacted]')}`);
  process.exitCode = 1;
} finally {
  for (const ws of cleanup) ws.terminate();
}
