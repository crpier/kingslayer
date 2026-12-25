import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { instantiate } from '../scripts/inspect-engine.mjs';

const module = new WebAssembly.Module(readFileSync(new URL('../target/chess3.wasm', import.meta.url)));

test('the browser repaints once after a fractional resize and shares one layer across scenes', () => {
  const engine = instantiate(module);
  const { wasm, alloc, buffer, game, log } = engine;
  const browser = alloc(wasm.ui_browser_size()), table = alloc(wasm.ui_size());
  const a = alloc(wasm.ui_canvas_size()), b = alloc(wasm.ui_canvas_size());
  wasm.ui_browser_init(browser);
  wasm.new_game(game);
  wasm.ui_reset(table, 0, 0);
  wasm.ui_frame(table, game, log, 1001, 641, 0, 1, 0, 0);
  const layer = (title, now, reduced = false) => wasm.ui_layer(browser, a, buffer, 3, false, title, now, true, true, reduced);
  assert.equal(layer(true, 0), 2);
  assert.equal(engine.data()[0], 1408);
  assert.equal(wasm.ui_layer_bytes(false), 1408 * 792 * 8);
  assert.equal(layer(true, 39), 0);
  assert.equal(layer(true, 40), 1);
  assert.equal(layer(true, 80, true), -1);
  assert.ok(wasm.ui_present(browser, table, game, a, b, 0));
  assert.equal(layer(false, 80), 2);
  assert.equal(engine.data()[0], 896);
  assert.equal(layer(false, 100), 0);
  assert.equal(layer(true, 100), 2);
  assert.equal(wasm.ui_present(browser, table, game, b, a, 0), 0);
  assert.equal(wasm.ui_viewport(browser, buffer, 4, 1001, 641, 1.25, 1001, 641), 1);
  assert.deepEqual([...engine.data().slice(0, 4)], [1251, 801, 1251 / 1001, 801 / 641]);
  assert.ok(wasm.ui_present(browser, table, game, b, a, 0));
  assert.equal(wasm.ui_present(browser, table, game, a, b, 0), 0);
  assert.ok(wasm.ui_present(browser, table, game, a, b, 1));
  assert.equal(layer(false, 100), -1);
});

test('title lights track the eclipse and reuse the board buffer without changing the match', () => {
  const engine = instantiate(module);
  const { wasm, alloc, game } = engine;
  const a = alloc(wasm.ui_canvas_size()), b = alloc(wasm.ui_canvas_size());
  wasm.new_game(game);
  const before = engine.snapshot().state;
  for (const t of [0, 0.04, 29.8, 900]) {
    assert.equal(wasm.ui_title(a, t), 65);
    const f = new Float32Array(wasm.memory.buffer, a, 65 * 32);
    assert.equal(f[2], Math.fround(1190 + Math.cos(t * .43) * 214));
    assert.equal(f[3], Math.fround(264 + Math.sin(t * .43) * 213));
    assert.ok(Math.abs(f[2] + f[34] - 2380) < .001);
    assert.ok(Math.abs(f[3] + f[35] - 528) < .001);
    for (let i = 64; i < f.length; i += 32) assert.ok(f[i + 4] >= 0 && f[i + 4] <= 2.1);
    wasm.ui_title(b, t);
    assert.equal(wasm.ui_changed(a, b), 0);
    wasm.ui_title(b, t + .04);
    assert.equal(wasm.ui_changed(a, b), 1);
  }
  assert.deepEqual(engine.snapshot().state, before);
});

test('smoke and water move while the king and source image stay fixed', () => {
  const { wasm, alloc } = instantiate(module);
  const w = 512, h = 288, n = w * h;
  const ptr = alloc(n * 8);
  const source = new Uint32Array(wasm.memory.buffer, ptr, n);
  for (let i = 0; i < n; i++) source[i] = 0xff000000 | (i * 37 & 0xffffff);
  const original = source.slice();
  function sample(time, title) {
    wasm.ui_flow(ptr, n * 2, w, h, time, Number(title));
    return new Uint32Array(wasm.memory.buffer, ptr + n * 4, n).slice();
  }
  const first = sample(0, true), second = sample(1, true);
  const king = 125 * w + 380;
  assert.equal(first[king], original[king]);
  assert.equal(second[king], original[king]);
  assert.notEqual(first[265 * w + 380], second[265 * w + 380]);
  assert.notEqual(first[120 * w + 255], second[120 * w + 255]);
  assert.notEqual(sample(0, false)[100 * w + 50], sample(1, false)[100 * w + 50]);
  assert.deepEqual(sample(0, true), first);
  assert.deepEqual(source, original);
});

test('live ambient motion freezes on pause and reduced motion preserves game state', () => {
  const engine = instantiate(module);
  const { wasm, alloc, game, log, buffer } = engine;
  const table = alloc(wasm.ui_size()), canvas = alloc(wasm.ui_canvas_size());
  wasm.new_game(game);
  wasm.ui_reset(table, 0, 0);
  wasm.step(game, log, 4000);
  function render() {
    wasm.ui_frame(table, game, log, 1280, 900, 0, 1, 0, 64);
    const count = wasm.ui_draw(canvas, table, game);
    return new Uint8Array(wasm.memory.buffer, canvas, count * 128).slice();
  }
  const first = render();
  assert.notDeepEqual(first, render());
  wasm.ui_key(table, game, buffer, 14, 80, 0);
  assert.deepEqual(render(), render());
  wasm.ui_key(table, game, buffer, 14, 80, 0);
  const before = engine.snapshot().state;
  wasm.ui_reduce_motion(table, 1);
  assert.deepEqual(render(), render());
  const after = engine.snapshot().state;
  assert.equal(after.now, before.now + 128);
  assert.deepEqual(after.units, before.units);
});

test('online losses survive a busy snapshot, pause, and play once per round', () => {
  const { wasm, alloc, game, log, showEvents } = instantiate(module);
  const table = alloc(wasm.ui_size()), canvas = alloc(wasm.ui_canvas_size());
  wasm.new_game(game);
  wasm.step(game, log, 4000);
  wasm.ui_reset(table, 1, 1);
  const event = (side, kind, at = 4000) => ({
    at, tile: { q: 0, r: 0 }, piece: { side, kind: 'Pawn' }, kind,
  });
  const recent = [
    event('White', 'Capture', 3500),
    event('Black', 'Interception'), event('White', 'Interception'),
    ...Array(6).fill(event('White', 'Arrival')),
  ];
  function render(ms, paused = false) {
    wasm.ui_state(table, Number(paused), 0, 4000, 0);
    showEvents(table, recent);
    wasm.ui_frame(table, game, log, 390, 844, 1, 1, 0, ms);
    const n = wasm.ui_draw(canvas, table, game);
    assert.ok(n < 1536);
    const words = new Uint32Array(wasm.memory.buffer, canvas, n * 32);
    const fragments = [];
    for (let i = 0; i < words.length; i += 32) {
      if (words[i] === 21) fragments.push(Array.from(words.slice(i + 1, i + 32)));
    }
    return fragments;
  }
  const contact = render(0);
  assert.deepEqual(contact.map(d => d[0]), [5, 5, 11, 11]);
  assert.deepEqual(render(60), contact);
  const split = render(80);
  assert.notDeepEqual(split, contact);
  assert.deepEqual(render(500, true), split);
  assert.deepEqual(render(500), []);
  showEvents(table, []);
  assert.deepEqual(render(0), []);
  wasm.ui_reset(table, 1, 1);
  assert.deepEqual(render(0), contact);
  wasm.ui_reduce_motion(table, 1);
  assert.deepEqual(render(0), []);
});

test('new snapshots advance the match while an unrelated mover holds and resumes smoothly', () => {
  const engine = instantiate(module);
  const { wasm, alloc, game, log, restore, showEvents } = engine;
  const table = alloc(wasm.ui_size()), canvas = alloc(wasm.ui_canvas_size());
  wasm.new_game(game);
  wasm.step(game, log, 4000);
  wasm.ui_reset(table, 1, 0);
  const { state } = engine.snapshot();
  const pawn = state.units.find(u => u.anchor.q === 0 && u.anchor.r === 4);
  // Keep the pawn's original ID as the snapshot removes earlier units.
  state.units = [pawn];
  pawn.goal = { q: 0, r: 3 };
  pawn.route = [pawn.goal];
  pawn.speed = 1 / 1.2;
  state.recent = [{ at: 4000, tile: { q: 2, r: 0 }, piece: { side: 'Black', kind: 'Rook' }, kind: 'Capture' }];
  function render(ms) {
    state.now = state.simulated = 4000 + ms;
    pawn.y = 4 - ms / 1200;
    restore(state);
    wasm.ui_state(table, 0, 0, state.now, 0);
    showEvents(table, state.recent);
    wasm.ui_frame(table, game, log, 1280, 900, 0, 1, 0, 20);
    const n = wasm.ui_draw(canvas, table, game);
    const words = new Uint32Array(wasm.memory.buffer, canvas, n * 32);
    const coords = new Float32Array(wasm.memory.buffer, canvas, n * 32);
    for (let i = 0; i < words.length; i += 32) {
      if (words[i] === 4 && words[i + 1] === 5) return coords[i + 3];
    }
    assert.fail('missing pawn sprite');
  }
  const contact = render(0);
  for (let ms = 20; ms <= 80; ms += 20) assert.equal(render(ms), contact);
  let prev = contact;
  for (let ms = 100; ms <= 700; ms += 20) {
    const y = render(ms);
    assert.ok(prev > y && prev - y <= 1.48, `unexpected step ${prev - y}px at ${ms}ms`);
    prev = y;
  }
  assert.ok(Math.abs(prev - (contact - 76 * 700 / 1200)) < 0.001);
});
