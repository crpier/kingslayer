import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { instantiate } from '../scripts/inspect-engine.mjs';

const module = new WebAssembly.Module(readFileSync(new URL('../target/chess3.wasm', import.meta.url)));
const move = (r, op = 'move') => ({
  op, id: 18, mv: { from: { q: 0, r }, to: { q: 0, r: r - 1 }, promotion: null },
});
function start() {
  const e = instantiate(module);
  e.wasm.new_game(e.game);
  e.wasm.step(e.game, e.log, 3000);
  return e;
}

test('one self-contained Wasm engine runs in independent rooms', () => {
  assert.deepEqual(WebAssembly.Module.imports(module), []);
  const a = start(), b = start();
  assert.equal(a.apply('White', move(4)), null);
  assert.equal(a.snapshot().moving, true);
  assert.equal(b.snapshot().moving, false);
  assert.equal(a.apply('Black', { op: 'resign' }), null);
  assert.deepEqual(a.snapshot().state.outcome, { Resigned: 'White' });
  assert.equal(b.snapshot().finished, false);
});

test('v1 checkpoint resumes between ticks, keeps follow-ups private and preserves event history', () => {
  const a = start(), b = start();
  assert.equal(a.apply('White', move(4)), null);
  assert.equal(a.apply('White', move(3, 'queue')), null);
  a.wasm.step(a.game, a.log, 729);
  const { state, views } = a.snapshot();
  assert.equal(state.simulated, 3720);
  assert.deepEqual(views.White.units[18].queued, [move(3).mv]);
  assert.deepEqual(views.Black.units[18].queued, []);
  b.restore(JSON.parse(JSON.stringify(state)));
  assert.deepEqual(b.snapshot().state, state);
  a.wasm.step(a.game, a.log, 1671);
  b.wasm.step(b.game, b.log, 471);
  const landed = b.snapshot(state).state;
  assert.deepEqual(landed.units[18].goal, { q: 0, r: 2 });
  b.restore(landed);
  b.wasm.step(b.game, b.log, 1200);
  assert.deepEqual(b.snapshot(landed), a.snapshot(state));
  assert.deepEqual(b.snapshot(landed).state.moves, ['White Pawn arrived at f9', 'White Pawn arrived at f8']);
});

test('foreign orders, stale trims and malformed inputs leave the plan intact', () => {
  const e = start();
  assert.match(e.apply('Black', move(4)), /not yours/);
  assert.equal(e.apply('White', move(4)), null);
  assert.equal(e.apply('White', move(3, 'queue')), null);
  const before = e.snapshot();
  const trim = { op: 'trim', id: 18, from: 0, expected: [move(2).mv] };
  assert.match(e.apply('White', trim), /Queue changed/);
  assert.match(e.apply('White', move(27)), /Invalid/);
  assert.match(e.apply('White', { op: 'resign', side: 'Black' }), /Invalid/);
  assert.deepEqual(e.snapshot(), before);
  assert.equal(e.apply('White', { ...trim, expected: [move(3).mv] }), null);
  assert.deepEqual(e.snapshot().state.units[18].queued, []);
});

test('reject corrupt clock, events, unit IDs and aggregate moving power before use', () => {
  const e = start();
  const { state } = e.snapshot();
  assert.throws(() => e.restore({ ...state, simulated: 3200 }), /checkpoint/);
  assert.throws(() => e.restore({ ...state, recent: [{ at: 0, tile: { q: 8, r: 0 } }] }), /checkpoint/);
  assert.throws(() => e.restore({ ...state, units: state.units.toReversed() }), /checkpoint/);
  const units = structuredClone(state.units);
  for (const u of units.filter(u => u.piece.side === 'White' && u.piece.kind === 'Pawn').slice(0, 7)) {
    u.speed = 1;
    u.goal = { q: u.anchor.q, r: u.anchor.r - 1 };
    u.route = [u.goal];
  }
  assert.throws(() => e.restore({ ...state, units }), /power/);
  assert.deepEqual(e.snapshot().state, state);
});

test('checkpoint validation rejects invalid occupancy, movement and clocks atomically', () => {
  const e = start();
  e.apply('White', move(4));
  e.apply('White', move(3, 'queue'));
  const { state } = e.snapshot();
  for (const corrupt of [
    s => { s.units[1].anchor = s.units[0].anchor; },
    s => { s.units[18].route[0].q = s.units[18].goal.q = 5; },
    s => { s.units[18].queued[0].to.r = -6; },
    s => { s.units[18].queued[0].promotion = 'King'; },
    s => { s.units[18].speed = 0; },
    s => { s.units[18].piece.side = 'Unknown'; },
    s => { s.units[18].x = 17; },
    s => { s.last_progress = 2980; },
    s => { s.now = s.simulated = 3020; s.last_progress = 3001; },
    s => { s.now = s.simulated = 183000; },
  ]) {
    const invalid = structuredClone(state);
    corrupt(invalid);
    assert.throws(() => e.restore(invalid), /checkpoint/);
    assert.deepEqual(e.snapshot().state, state);
  }
});

test('v1 history includes the winning side and tile for a moving interception', () => {
  const e = start();
  const { state } = e.snapshot();
  const tile = r => ({ q: 0, r });
  function unit(kind, r) {
    const side = r > 0 ? 'White' : 'Black';
    const u = state.units.find(u => u.piece.kind === kind && u.piece.side === side);
    return { ...u, anchor: tile(r), x: 0, y: r };
  }
  state.units = [unit('King', 5), unit('King', -5), unit('Queen', 2), unit('Rook', -2)].sort((a, b) => a.id - b.id);
  e.restore(state);
  for (const { piece, id, anchor } of state.units) {
    if (piece.kind === 'King') continue;
    const mv = { from: anchor, to: tile(-anchor.r), promotion: null };
    assert.equal(e.apply(piece.side, { op: 'move', id, mv }), null);
  }
  e.wasm.step(e.game, e.log, 2500);
  assert.deepEqual(e.snapshot().state.moves, ['White Queen beat Black Rook near f6']);
});

test('v1 queue failures stay private, expire, and reject malformed tuples atomically', () => {
  const e = start();
  const { state } = e.snapshot();
  const white = [2220, 'White', { q: 0, r: 4 }], black = [2800, 'Black', { q: -1, r: 2 }];
  state.queue_failures = [white, black];
  e.restore(state);
  const { views } = e.snapshot(state);
  assert.deepEqual(views.White.queue_failures, [white]);
  assert.deepEqual(views.Black.queue_failures, [black]);
  for (const bad of [[white, white], [black, white], [[]], [[3100, 'White', white[2]]], [[2100, 'Blue', white[2]]]]) {
    assert.throws(() => e.restore({ ...state, queue_failures: bad }), /checkpoint/);
  }
  e.wasm.step(e.game, e.log, 220);
  assert.deepEqual(e.snapshot(state).state.queue_failures, [black]);
});
