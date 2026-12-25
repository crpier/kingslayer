import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import vm from 'node:vm';
import { instantiate } from '../scripts/inspect-engine.mjs';

const engine = new WebAssembly.Module(readFileSync(new URL('../target/chess3.wasm', import.meta.url)));
const html = readFileSync(new URL('../target/web/index.html', import.meta.url), 'utf8');
const loader = html.match(/<script>([\s\S]*?)<\/script\s*>/i)?.[1];
assert.equal(loader?.trim(), readFileSync(new URL('./host.js', import.meta.url), 'utf8').trim());

function host({ playing = true, fetch = url => Promise.resolve(url), compileStreaming = response => response } = {}) {
  const handlers = new Map();
  const listeners = new Map();
  const register = (id, type, callback, options) => {
    const key = `${id}:${type}`;
    if (!listeners.has(key)) listeners.set(key, []);
    const callbacks = listeners.get(key);
    callbacks.push({ callback, captures: options === true || options?.capture === true });
    handlers.set(key, event => {
      let result;
      for (const { callback } of callbacks.toSorted((a, b) => b.captures - a.captures)) {
        result = callback(event);
        if (event?.stopped) break;
      }
      return result;
    });
  };
  const element = id => ({
    id,
    textContent: '',
    hidden: false,
    dataset: {},
    style: {},
    attributes: new Map(),
    setAttribute(name, value) { this.attributes.set(name, value); },
    hasAttribute(name) { return this.attributes.has(name); },
    removeAttribute(name) { this.attributes.delete(name); },
    toggleAttribute(name, value) { if (value) this.setAttribute(name, ''); else this.removeAttribute(name); },
    clientWidth: 390, clientHeight: 788,
    getBoundingClientRect() { return { left: 0, top: 56, width: this.clientWidth, height: this.clientHeight }; },
    addEventListener(type, callback, options) { register(id, type, callback, options); },
    focus() {
      if (this.inert) return;
      const previous = document.activeElement;
      if (previous === this) return;
      document.activeElement = this;
      handlers.get(`${previous.id}:blur`)?.();
      handlers.get(`${this.id}:focus`)?.();
    },
  });
  const elements = Object.fromEntries(['canvas', 'status', 'fullscreen', 'stage', 'interlude', 'interlude-title', 'interlude-detail', 'retry'].map(id => [id, element(id)]));
  const { canvas, status, stage, fullscreen, interlude, retry } = elements;
  canvas.inert = true;
  status.textContent = 'Loading game…';
  stage.dataset.state = 'loading';
  retry.hidden = true;
  const window = element('window');
  window.matchMedia = () => ({ matches: false });
  window.location = { reloads: 0, reload() { this.reloads++; } };
  Object.assign(stage, { clientWidth: 1000, clientHeight: 640 });
  const document = {
    addEventListener(type, callback, options) { register('document', type, callback, options); },
    activeElement: fullscreen,
    focused: true,
    hidden: false,
    hasFocus() { return this.focused; },
    fullscreenElement: null,
    getElementById(id) { return elements[id]; },
    body: Object.assign(element('body'), { async requestFullscreen() { document.fullscreenElement = this; } }),
    async exitFullscreen() { document.fullscreenElement = null; },
  };
  const context = vm.createContext({ document, window, console, fetch, WebAssembly: { compileStreaming } });
  vm.runInContext(loader, context);
  const { wasm, alloc, announcement, listeners: subscriptions, client, game, log, snapshot } = instantiate(engine);
  const touches = [];
  const browser = context.Module.bindInput({ alloc, announcement, listeners: subscriptions, wasm: {
    ...wasm,
    ui_touch(b, ...args) { touches.push(args); wasm.ui_touch(b, ...args); },
  } });
  const table = alloc(wasm.ui_size()), seat = client();
  const settings = { now: 0, ready: true, online: true, foreground: true };
  seat.event({ ...settings, action: 'navigate' });
  seat.event({ ...settings, action: 'offline' });
  function frame(now) {
    seat.pump(browser, table, false, now, true, true, () => assert.fail('Unexpected offline network action'));
    wasm.ui_browser_frame(browser, table, game, log, 1000, 640, 0, 1, now);
    return snapshot().state.now;
  }
  if (playing) {
    context.Module.onRuntimeInitialized();
    context.Module.setBoardAvailable(true);
    context.Module.presentBoard();
  }
  return { handlers, touches, canvas, status, stage, fullscreen, interlude, retry, document, window, frame,
    touchActive: () => !!wasm.ui_touch_active(browser), module: context.Module };
}
function event(key, extras = {}) {
  return {
    key, stopped: false, prevented: false, cancelable: true,
    stopImmediatePropagation() { this.stopped = true; },
    preventDefault() { this.prevented = true; },
    ...extras,
  };
}

test('the inline loader starts both Wasm streams before external scripts and shares the compiled modules', async () => {
  assert.ok(html.indexOf(loader) < html.indexOf('<script src='));
  const requests = [], streams = [];
  const { module } = host({
    playing: false,
    fetch(url) {
      const request = Promise.withResolvers();
      requests.push({ ...request, url });
      return request.promise;
    },
    compileStreaming(response) {
      streams.push(response);
      return WebAssembly.compileStreaming(response);
    },
  });
  assert.deepEqual(requests.map(r => r.url), ['chess3.wasm', 'interface.wasm']);
  assert.deepEqual(streams, requests.map(r => r.promise));
  for (const { url, resolve } of requests.toReversed()) {
    resolve(new Response(readFileSync(new URL(`../target/web/${url}`, import.meta.url)), {
      headers: { 'Content-Type': 'application/wasm' },
    }));
  }
  const modules = await module.modules;
  assert.equal(await module.modules, modules);
  assert.equal(WebAssembly.Module.imports(modules[0]).length, 0);
  assert.ok(WebAssembly.Module.imports(modules[1]).some(i => i.name === 'ui_present'));
});

test('an early Wasm failure enables retry while the entry script is still loading', async () => {
  const { module, stage, retry } = host({ playing: false, fetch: () => Promise.reject(Error('offline')) });
  await assert.rejects(module.modules, /offline/);
  assert.equal(stage.dataset.state, 'error');
  assert.equal(retry.hidden, false);
});

test('startup keeps the loading view until the runtime is ready', () => {
  const { module, status, interlude, retry, stage } = host({ playing: false });
  module.setStatus('Downloading…');
  assert.equal(status.textContent, 'Downloading…');
  assert.equal(status.dataset.state, 'loading');
  module.setStatus(''); // The generated loader can clear progress before initialization.
  assert.equal(interlude.hidden, false);
  assert.equal(retry.hidden, true);
  module.onRuntimeInitialized();
  assert.equal(status.textContent, 'Click the board to play');
  assert.equal(interlude.hidden, true);
  assert.equal(stage.dataset.state, 'ready');
});
test('the stage can be ready without accepting focus or input, and only reveals the new board in its frame', () => {
  const { module, stage, canvas, document, handlers, frame } = host({ playing: false });
  module.onRuntimeInitialized();
  assert.equal(stage.dataset.state, 'ready');
  canvas.focus();
  assert.notEqual(document.activeElement, canvas);
  for (const [type, input] of [['window:keydown', event('Enter')], ['canvas:mousedown', event()], ['canvas:touchstart', event()]]) {
    handlers.get(type)(input);
    assert.equal(input.stopped, true, type);
  }
  module.presentBoard();
  assert.equal(stage.hasAttribute('data-board-painted'), false);
  assert.equal(frame(100), 0);
  module.setBoardAvailable(true);
  assert.equal(frame(800), 0);
  assert.equal(frame(840), 40);
  assert.equal(canvas.inert, false);
  assert.equal(stage.hasAttribute('data-board-painted'), false);
  module.presentBoard();
  assert.equal(stage.hasAttribute('data-board-painted'), true);
  module.setBoardAvailable(false);
  assert.equal(canvas.inert, true);
  assert.equal(stage.hasAttribute('data-board-painted'), false);
});
test('board status follows focus, including tab/window loss and visibility changes', () => {
  const { module, status, canvas, fullscreen, window, document, handlers } = host();
  window.matchMedia = () => ({ matches: true });
  module.onRuntimeInitialized();
  assert.equal(status.textContent, 'Tap the board to play');
  canvas.focus();
  assert.equal(status.textContent, 'Board focused');
  assert.equal(status.dataset.state, 'focused');
  fullscreen.focus();
  assert.equal(status.textContent, 'Tap the board to play');
  canvas.focus();
  document.focused = false;
  handlers.get('window:blur')();
  assert.equal(status.dataset.state, 'ready');
  document.focused = true;
  handlers.get('window:focus')();
  assert.equal(status.dataset.state, 'focused');
  document.hidden = true;
  handlers.get('document:visibilitychange')();
  assert.equal(status.dataset.state, 'ready');
  document.hidden = false;
  handlers.get('document:visibilitychange')();
  assert.equal(status.dataset.state, 'focused');
});
test('fatal load, abort, and frame errors persist across focus and stale progress callbacks', () => {
  for (const [fail, expected] of [
    [module => module.fail('Could not load the game. Reload to retry.'), /could not load/i],
    [module => module.onAbort(), /could not start/],
    [module => { module.onRuntimeInitialized(); module.onAbort(); }, /stopped unexpectedly/],
    [module => { module.onRuntimeInitialized(); module.setStatus('Game stopped unexpectedly. Reload to retry.'); }, /stopped unexpectedly/],
  ]) {
    const { module, status, stage, interlude, retry, canvas, fullscreen, document, window, handlers } = host({ playing: false });
    fail(module);
    assert.match(status.textContent, expected);
    assert.equal(status.dataset.state, 'error');
    assert.equal(stage.dataset.state, 'error');
    assert.equal(interlude.hidden, false);
    assert.equal(retry.hidden, false);
    assert.equal(document.getElementById('interlude-detail').textContent, status.textContent);
    canvas.focus(); fullscreen.focus(); handlers.get('window:blur')();
    module.setStatus('Running...'); module.setStatus(''); module.onRuntimeInitialized();
    assert.match(status.textContent, expected);
    assert.equal(interlude.hidden, false);
    handlers.get('retry:click')();
    assert.equal(window.location.reloads, 1);
  }
});
test('Tab and browser shortcuts escape the game', () => {
  const { handlers, canvas } = host();
  const outside = event('c'); handlers.get('window:keydown')(outside); assert.equal(outside.stopped, true);
  canvas.focus();
  const inside = event('c'); handlers.get('window:keydown')(inside); assert.equal(inside.stopped, false);
  for (const input of [event('Tab'), event('r', { ctrlKey: true }), event('q', { metaKey: true })]) {
    handlers.get('window:keydown')(input); assert.equal(input.stopped, true); assert.equal(input.prevented, false);
  }
});
test('mouse refocus consumes the press before game input, then commands work', () => {
  const { handlers, canvas, document } = host();
  const commands = [];
  canvas.addEventListener('mousedown', event => commands.push(event.button), true);
  const press = button => {
    const input = event('', { button });
    handlers.get('canvas:mousedown')(input);
    return input;
  };
  for (const button of [0, 2]) {
    document.getElementById('fullscreen').focus();
    const refocus = press(button);
    assert.equal(document.activeElement, canvas);
    assert.equal(refocus.stopped, true);
    assert.equal(refocus.prevented, true);
  }
  assert.deepEqual(commands, []);
  assert.equal(press(0).stopped, false);
  assert.deepEqual(commands, [0]);
});
test('local movement keys prevent page scrolling, not ordinary keys', () => {
  const { handlers } = host();
  for (const key of ['ArrowDown', 'ArrowLeft', 'ArrowRight', 'ArrowUp', ' ', 'Backspace']) {
    const keyCode = { ArrowDown: 40, ArrowLeft: 37, ArrowRight: 39, ArrowUp: 38, ' ': 32, Backspace: 8 }[key];
    const input = event(key, { keyCode }); handlers.get('canvas:keydown')(input); assert.equal(input.prevented, true);
  }
  for (const key of ['Tab', 'c']) {
    const input = event(key); handlers.get('canvas:keydown')(input); assert.equal(input.prevented, false);
  }
});
test('fullscreen toggles, restores game focus, and tracks browser-driven exits', async () => {
  const { handlers, document, canvas, fullscreen } = host();
  await handlers.get('fullscreen:click')();
  assert.equal(document.fullscreenElement, document.body);
  assert.equal(document.activeElement, canvas);
  assert.equal(fullscreen.attributes.get('aria-label'), 'Exit fullscreen');
  await handlers.get('fullscreen:click')();
  assert.equal(document.fullscreenElement, null);
  assert.equal(fullscreen.attributes.get('aria-label'), 'Enter fullscreen');
  await handlers.get('fullscreen:click')();
  await document.exitFullscreen();
  handlers.get('document:fullscreenchange')();
  assert.equal(fullscreen.title, 'Enter fullscreen');
});
test('fullscreen rejection stays visible without hiding play and clears after success', async () => {
  const { handlers, document, canvas, fullscreen, status, interlude, module } = host({ playing: false });
  module.onRuntimeInitialized();
  module.setBoardAvailable(true);
  module.presentBoard();
  const request = document.body.requestFullscreen;
  document.body.requestFullscreen = async () => { throw new Error('Denied'); };
  await handlers.get('fullscreen:click')();
  assert.match(status.textContent, /Fullscreen unavailable/);
  assert.equal(status.dataset.state, 'notice');
  assert.equal(interlude.hidden, true);
  canvas.focus(); fullscreen.focus();
  assert.match(status.textContent, /Fullscreen unavailable/);
  document.body.requestFullscreen = request;
  await handlers.get('fullscreen:click')();
  assert.equal(status.textContent, 'Board focused');
});
test('graphics context loss cannot be overwritten by focus or a fullscreen notice', async () => {
  const { handlers, document, status, canvas, module, interlude } = host();
  module.onRuntimeInitialized();
  const lost = event(); handlers.get('canvas:contextlost')(lost);
  assert.equal(lost.prevented, true);
  document.body.requestFullscreen = async () => { throw new Error('Denied'); };
  await handlers.get('fullscreen:click')();
  canvas.focus();
  assert.equal(interlude.hidden, false);
  assert.match(status.textContent, /Graphics context lost/);
});

test('focus and visibility interruptions reset the resumed frame clock', () => {
  const { handlers, frame } = host();
  let time = 100;
  assert.equal(frame(time), 0);
  for (const type of ['window:blur', 'canvas:blur', 'document:visibilitychange']) {
    const before = frame(time += 40);
    handlers.get(type)();
    assert.equal(frame(time += 1000), before);
    assert.equal(frame(time += 40), before + 40);
  }
});

test('canvas CSS dimensions remain logical pixels across backing resize', () => {
  assert.match(html, /canvas\s*\{[^}]*width: 100%; height: 100%;/);
  const { wasm, alloc, buffer, data } = instantiate(engine);
  const browser = alloc(wasm.ui_browser_size());
  wasm.ui_browser_init(browser);
  let w = 1280, h = 900;
  for (const [width, height, density] of [[1000, 640, 2], [1200, 800, 2], [999, 641, 1.25]]) {
    wasm.ui_viewport(browser, buffer, 4, width, height, density, w, h);
    [w, h] = data();
    assert.deepEqual([...data().slice(0, 4)], [Math.round(width * density), Math.round(height * density), w / width, h / height]);
    wasm.ui_viewport(browser, buffer, 4, width, height, density, w, h);
    assert.equal(data()[0], 0, 'unchanged backing bitmap must not be cleared');
  }
});

function touchEvent(touches, changedTouches = touches) { return event('', { touches, changedTouches }); }
const finger = (x, y, identifier = 1) => ({ identifier, clientX: x, clientY: y });

test('a refocus tap never queues or reaches the game, even on a fine-pointer layout', () => {
  for (const coarse of [true, false]) {
    const { window, handlers, touches, canvas, document } = host();
    window.matchMedia = () => ({ matches: coarse });
    const canvasEvents = [];
    for (const type of ['touchstart', 'touchend']) {
      canvas.addEventListener(type, () => canvasEvents.push(type), { capture: true });
    }
    const tap = () => {
      const start = touchEvent([finger(100, 156)]);
      handlers.get('canvas:touchstart')(start);
      handlers.get('canvas:touchend')(touchEvent([], [finger(100, 156)]));
      return start;
    };
    assert.equal(tap().prevented, true);
    assert.equal(document.activeElement, canvas);
    assert.equal(touches.length, 0);
    assert.deepEqual(canvasEvents, []);
    assert.equal(tap().prevented, coarse);
    assert.equal(touches.length, coarse ? 2 : 0);
    assert.deepEqual(canvasEvents, coarse ? [] : ['touchstart', 'touchend']);
  }
});

test('touch bindings forward fractional positions and CSS scale to Blood in FIFO order', () => {
  const { window, handlers, touches, canvas } = host(); window.matchMedia = () => ({ matches: true });
  canvas.focus();
  canvas.width = 780; canvas.height = 1576;
  canvas.getBoundingClientRect = () => ({ left: 20, top: 56, width: 780, height: 1576 });
  const start = touchEvent([finger(220.5, 257.5)]); handlers.get('canvas:touchstart')(start);
  assert.equal(start.prevented, true); assert.equal(start.stopped, true);
  const end = touchEvent([], [finger(225.5, 260.5)]);
  handlers.get('canvas:touchend')(end);
  assert.equal(end.prevented, true); assert.equal(end.stopped, true);
  handlers.get('canvas:touchstart')(touchEvent([finger(320, 356)]));
  handlers.get('canvas:touchend')(touchEvent([], [finger(320, 356)]));

  assert.deepEqual(touches, [
    [0, 1, 1, 220.5, 257.5, 20, 56, .5, .5], [2, 0, 1, 225.5, 260.5, 20, 56, .5, .5],
    [0, 1, 1, 320, 356, 20, 56, .5, .5], [2, 0, 1, 320, 356, 20, 56, .5, .5],
  ]);
});

test('a change of input context can cancel an in-progress press before it is released', () => {
  const { window, handlers, touches, canvas, touchActive } = host(); window.matchMedia = () => ({ matches: true });
  canvas.focus();
  handlers.get('canvas:touchstart')(touchEvent([finger(100, 156)]));
  assert.equal(touchActive(), true);
  handlers.get('window:resize')();
  assert.equal(touchActive(), false);
  touches.length = 0;
  const end = touchEvent([], [finger(101, 156)]);
  handlers.get('canvas:touchend')(end);
  assert.equal(end.prevented, true);
  assert.deepEqual(touches.map(t => t[0]), [2]);
  handlers.get('canvas:touchstart')(touchEvent([finger(100, 156)]));
  handlers.get('canvas:touchend')(touchEvent([], [finger(101, 156)]));
  assert.deepEqual(touches.map(t => t[0]), [2, 0, 2]);
});

test('drags, multi-touch and cancellations reach the gesture recognizer', () => {
  const { window, handlers, touches, canvas } = host(); window.matchMedia = () => ({ matches: true });
  canvas.focus();
  const send = (type, touches, changed = touches) => handlers.get(`canvas:${type}`)(touchEvent(touches, changed));
  send('touchstart', [finger(100, 156)]); send('touchmove', [finger(130, 156)]); send('touchend', [], [finger(100, 156)]);
  assert.deepEqual(touches.map(t => t[0]), [0, 1, 2]);
  send('touchstart', [finger(100, 156)]); send('touchstart', [finger(100, 156), finger(200, 156, 2)], [finger(200, 156, 2)]);
  send('touchend', [finger(200, 156, 2)], [finger(100, 156)]); send('touchend', [], [finger(200, 156, 2)]);
  assert.deepEqual(touches.slice(-4).map(t => t.slice(0, 3)), [[0, 1, 1], [0, 2, 2], [2, 1, 1], [2, 0, 2]]);
  send('touchstart', [finger(100, 156)]); send('touchcancel', [], [finger(100, 156)]); send('touchend', [], [finger(100, 156)]);
  assert.equal(touches.at(-2)[0], 3);
});

test('touch input is cleared on interruptions; focused desktop events reach the game', () => {
  const { window, handlers, module, touches, canvas, touchActive } = host();
  canvas.focus();
  const mouseLayoutTouch = touchEvent([finger(100, 156)]); handlers.get('canvas:touchstart')(mouseLayoutTouch);
  assert.equal(mouseLayoutTouch.prevented, false); assert.equal(mouseLayoutTouch.stopped, false);
  window.matchMedia = () => ({ matches: true });
  for (let i = 0; i < 20; i++) {
    handlers.get('canvas:touchstart')(touchEvent([finger(100, 156)]));
    handlers.get('canvas:touchend')(touchEvent([], [finger(100, 156)]));
  }
  assert.equal(touches.length, 40);
  for (const type of ['window:blur', 'document:visibilitychange', 'window:resize', 'canvas:blur']) {
    handlers.get('canvas:touchstart')(touchEvent([finger(10, 10)]));
    assert.equal(touchActive(), true);
    handlers.get(type)(); assert.equal(touchActive(), false);
  }
  module.onRuntimeInitialized(); assert.equal(module.canvas.id, 'canvas');
});
