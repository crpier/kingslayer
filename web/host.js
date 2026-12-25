'use strict';
const element = id => document.getElementById(id);
const canvas = element('canvas'), stage = element('stage'), status = element('status');
const fullscreen = element('fullscreen'), interlude = element('interlude'), retry = element('retry');
const canvasHasFocus = () => !document.hidden && document.hasFocus() && document.activeElement === canvas;
const focusCanvas = () => { if (!canvas.inert) canvas.focus({ preventScroll: true }); };
let engine, wasm, browser, active = false;

function update(action, progress = '') {
  if (!engine || stage.dataset.state === 'error') return;
  const view = engine.announcement(browser, { action, progress, focused: canvasHasFocus(),
    touch: Module.isTouchLayout(), fullscreen: !!document.fullscreenElement });
  if (view.failure) return Module.fail(view.message);
  if (view.active !== active) {
    document.body.toggleAttribute('data-board-active', active = view.active);
    if (!active) stage.removeAttribute('data-board-painted');
  }
  canvas.inert = view.inert;
  if (view.ready && !interlude.hidden) {
    stage.dataset.state = 'ready';
    interlude.hidden = true;
  }
  fullscreen.setAttribute('aria-label', fullscreen.title = view.fullscreen);
  status.dataset.state = view.state;
  if (status.textContent !== view.message) status.textContent = view.message;
  Module.panels?.updateToolbar();
}

var Module = {
  canvas,
  // Start both streams from the inline loader, before any external scripts.
  modules: Promise.all(['chess3.wasm', 'interface.wasm'].map(async url => WebAssembly.compileStreaming(fetch(url)))),
  bindInput(runtime) {
    engine = runtime;
    wasm = engine.wasm;
    browser = engine.alloc(wasm.ui_browser_size());
    wasm.ui_browser_init(browser);
    const targets = { window, canvas, document };
    for (const { target, event, op, action, capture } of engine.listeners()) {
      targets[target].addEventListener(event, action ? () => update(action) : e => input(op, e),
        { capture, passive: false });
    }
    return browser;
  },
  isTouchLayout: () => window.matchMedia('(pointer: coarse)').matches,
  setBoardAvailable(value) { if (active !== value) update(value ? 'enable' : 'disable'); },
  presentBoard() { if (!canvas.inert && wasm.ui_reveal(browser)) stage.setAttribute('data-board-painted', ''); },
  onRuntimeInitialized: () => update('ready'),
  setStatus: message => update('progress', message),
  onAbort: () => engine ? update('abort') : Module.fail('Game could not start. Reload to retry.'),
  // This fallback must work even when neither Wasm module loads.
  fail(message) {
    if (stage.dataset.state === 'error') return;
    stage.dataset.state = status.dataset.state = 'error';
    canvas.inert = true;
    element('interlude-title').textContent = 'The board is unavailable';
    element('interlude-detail').textContent = status.textContent = message;
    retry.hidden = interlude.hidden = false;
  },
};
retry.addEventListener('click', () => window.location.reload());
// A stream can fail before the entry module has loaded and started awaiting it.
Module.modules.catch(() => Module.fail('Could not load the game. Reload to retry.'));
canvas.addEventListener('contextlost', e => {
  e.preventDefault();
  Module.fail('Graphics context lost. Reload to resume playing.');
});

function input(op, e = {}) {
  const r = canvas.getBoundingClientRect();
  const route = wasm.ui_input(browser, op, canvas.inert, canvasHasFocus(), !!e.touches && Module.isTouchLayout(),
    e.button, e.clientX - r.left, e.clientY - r.top, e.touches?.length, e.keyCode,
    e.key === 'Tab' || e.ctrlKey || e.metaKey, e.shiftKey, e.repeat);
  if ((route & 1) && e.cancelable) e.preventDefault();
  if (route & 2) e.stopImmediatePropagation();
  if (route & 4) focusCanvas();
  if (route & 8) for (const t of e.changedTouches.length ? e.changedTouches : [{}]) {
    wasm.ui_touch(browser, route >> 4, e.touches.length, t.identifier, t.clientX, t.clientY,
      r.left, r.top, r.width ? canvas.clientWidth / r.width : 0, r.height ? canvas.clientHeight / r.height : 0);
  }
}
fullscreen.addEventListener('click', async () => {
  if (Module.panels && !Module.panels.activate('fullscreen')) return;
  try {
    if (document.fullscreenElement) await document.exitFullscreen();
    else await document.body.requestFullscreen();
    update('fullscreen');
    focusCanvas();
  } catch { update('denied'); }
});
