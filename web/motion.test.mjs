import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { instantiate } from './codec.js';

const module = new WebAssembly.Module(readFileSync(new URL('../target/chess3.wasm', import.meta.url)));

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
    return new Uint8Array(wasm.memory.buffer, canvas, count * 176).slice();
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
