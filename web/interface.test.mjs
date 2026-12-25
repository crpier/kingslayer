import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { createInterface as load } from './interface.js';
import { instantiate } from './codec.js';

const module = new WebAssembly.Module(readFileSync(new URL('../target/interface.wasm', import.meta.url)));
// Inspect the retained frame without creating a DOM or scheduling paints.
const engineModule = new WebAssembly.Module(readFileSync(new URL('../target/chess3.wasm', import.meta.url)));
function createInterface(module, engine = instantiate(engineModule)) {
  const { wasm, output, capacity, write, read, put, target, records, images } = load(module, engine);
  const open = (reduced = false) => {
    const handle = wasm.panel_open(1, 1, reduced);
    return {
      layout: (w, h, fields) => JSON.parse(read(wasm.panel_layout(handle, performance.now(), w, h,
        ...write(fields), output, capacity))),
      activate: key => !!wasm.panel_press(handle, performance.now(), ...put(key)),
      paint(ctx, brush, ...args) {
        target(ctx);
        images[1] = brush;
        return wasm.panel_paint(handle, ...args);
      },
      close: () => wasm.panel_close(handle),
    };
  };
  return Object.assign(open, { board(ctx, ptr, count, atlas, brush) {
    target(ctx);
    images[0] = atlas;
    images[1] = brush;
    wasm.panel_records(records, ptr, count);
  } });
}
const chooser = { screen: 'choose', title: 'KINGSLAYER', detail: 'Two kings. No turns. One survivor.', create: 'Play online' };
const lobby = {
  screen: 'lobby', title: 'The lobby', detail: 'Share this link to invite your friend to the Black seat.',
  white: 'White · You', black: 'Black', 'white-state': 'Ready', 'black-state': 'Not connected',
  link: 'show', ready: 'Ready ✓', disabled: 'ready', leave: 'Leave room',
};

function checkTargets(surface, frame) {
  const targets = frame.nodes.filter(item => item.target);
  for (const [i, a] of targets.entries()) {
    assert.ok(a.x >= 0 && a.y >= 0 && a.x + a.w <= frame.width + .01 && a.y + a.h <= frame.height + .01, a.id);
    assert.ok(a.h >= 44 && a.w >= 44, a.id);
    for (const b of targets.slice(0, i)) {
      assert.ok(a.y >= b.y + b.h || a.x >= b.x + b.w, `${a.id} overlaps ${b.id}`);
    }
    assert.equal(surface.activate(a.action), !!a.action && !a.disabled, a.id);
  }
}

test('Blood screens use only graphics/UI imports and route only visible actions', () => {
  const bindings = WebAssembly.Module.imports(module);
  assert.ok(bindings.some(i => i.name === 'canvas_image'));
  for (const i of bindings) {
    assert.equal(i.module, 'env');
    assert.equal(i.kind, 'function');
    assert.match(i.name, /^(canvas_|dom_|blood_ui_|ui_)/);
  }
  const surface = createInterface(module)(true);
  for (const [w, h] of [[1280, 940], [390, 844], [320, 568], [844, 390], [768, 1024]]) {
    const frame = surface.layout(w, h, chooser);
    assert.equal(frame.height, h);
    assert.equal(frame.portrait, w < h);
    assert.deepEqual(frame.nodes.filter(i => i.action).map(i => i.action), ['offline', 'create']);
    assert.equal(frame.nodes.find(i => i.action === 'offline').description, 'Vs CPU or local two-player');
    checkTargets(surface, frame);
    assert.equal(surface.activate('ready'), false);
    const room = surface.layout(w, h, lobby);
    assert.ok(room.nodes.some(i => i.id === 'online-invite' && i.target && !i.action));
    assert.ok(room.nodes.some(p => p.id === 'online-black-state' && p.label === 'Not connected'));
    assert.equal(room.nodes.find(p => p.id === 'online-ready').disabled, true);
    checkTargets(surface, room);
    assert.equal(surface.activate('create'), false);
    checkTargets(surface, surface.layout(w, h, {
      screen: 'match', title: 'Match controls', resume: 'Withdraw pause request',
      resign: 'Resign', leave: 'Leave room', close: 'Back to board',
    }));
  }
  surface.close();
});

test('toolbar and modal keep independent action routes, including after a focus change', () => {
  const open = createInterface(module);
  const bar = open(), modal = open();
  const labels = { screen: 'toolbar', online: 'Online', fullscreen: 'Enter fullscreen', notice: '' };
  const first = bar.layout(320, 56, labels);
  assert.deepEqual(first, bar.layout(320, 56, labels));
  modal.layout(320, 568, { ...chooser, disabled: 'create' });
  checkTargets(bar, first);
  const changed = bar.layout(320, 56, { ...labels, notice: 'Tap the board to play' });
  assert.deepEqual(changed.nodes, first.nodes);
  assert.equal(modal.activate('create'), false);
  assert.equal(modal.activate('offline'), true);
  assert.equal(bar.activate('offline'), false);
  modal.close();
  assert.equal(bar.activate('fullscreen'), true);
  bar.close();
});

test('board commands and labels cross Wasm memories after the engine grows', () => {
  const engine = instantiate(engineModule);
  const { wasm, alloc, game, log } = engine;
  const table = alloc(wasm.ui_size()), display = alloc(wasm.ui_canvas_size());
  const ui = createInterface(module, engine);
  const text = [], sprites = [];
  const ctx = {
    beginPath() {}, moveTo() {}, lineTo() {}, closePath() {}, fill() {}, stroke() {},
    fillRect() {}, roundRect() {}, arc() {},
    createRadialGradient() { return { addColorStop() {} }; },
    drawImage(atlas) { sprites.push(atlas); },
    fillText(label) { text.push(label); },
  };
  wasm.new_game(game);
  wasm.ui_reset(table, 0, 0);
  function paint() {
    text.length = sprites.length = 0;
    wasm.ui_frame(table, game, log, 1280, 900, 0, 1, 0, 0);
    const count = wasm.ui_draw(display, table, game);
    ui.board(ctx, display, count, 'pieces', 'buttons');
    assert.equal(sprites.filter(id => id === 'pieces').length, 38); // 36 pieces and two HUD kings
    assert.ok(sprites.includes('buttons'));
    assert.ok(text.includes('CPU: Easy') && text.includes('Pause'));
  }
  paint();
  assert.ok(text.includes('Get ready'));
  wasm.memory.grow(1);
  wasm.step(game, log, 3100);
  paint();
  assert.ok(!text.includes('Get ready'));
});

test('Blood drives the Canvas brush clip over 180 ms and honors reduced motion immediately', t => {
  const paths = [], text = [], images = [], edge = [];
  const old = globalThis.Path2D;
  t.after(() => { if (old) globalThis.Path2D = old; else delete globalThis.Path2D; });
  globalThis.Path2D = class { constructor(svg) { paths.push(svg); } };
  const ctx = {
    save() {}, restore() {}, translate() {}, scale() {}, stroke() {}, fill() {},
    beginPath() {}, moveTo() {}, clip() {}, strokeText() {}, fillRect() {},
    createLinearGradient() { return { addColorStop() {} }; },
    fillText(label) { text.push(label); },
    drawImage(...args) { images.push(args); },
    lineTo(x, y) { edge.push([x, y]); },
  };
  const surface = createInterface(module)();
  const frame = surface.layout(1280, 940, chooser);
  const offline = 1 << frame.nodes.findIndex(n => n.action === 'offline');
  const paint = (ms, hot, reduce = false) => {
    images.length = edge.length = 0;
    return !!surface.paint(ctx, 'atlas', ms, hot, 0, reduce);
  };
  assert.equal(paint(0, offline), true);
  assert.ok(text.includes('KINGSLAYER') && paths.length > 0);
  assert.equal(images.length, 2);
  assert.equal(paint(90, offline), true);
  assert.equal(images.length, 3);
  assert.equal(images[1][2], images[0][2] + 384);
  const middle = edge[0][0];
  assert.ok(middle > 0);
  assert.equal(paint(180, offline), false);
  assert.equal(edge[0][0], middle * 2);
  assert.equal(paint(181, 0, true), false);
  assert.equal(images.length, 2);
  assert.equal(edge.length, 0);
  surface.close();
});
