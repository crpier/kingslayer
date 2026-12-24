'use strict';
const canvas = document.getElementById('canvas');
const status = document.getElementById('status');
const stage = document.getElementById('stage');
const interlude = document.getElementById('interlude');
const interludeTitle = document.getElementById('interlude-title');
const interludeDetail = document.getElementById('interlude-detail');
const retry = document.getElementById('retry');
const fullscreen = document.getElementById('fullscreen');
const readyMessage = () => Module.isTouchLayout() ? 'Tap the board to play' : 'Click the board to play';
const canvasHasFocus = () => !document.hidden && document.hasFocus() && document.activeElement === canvas;
const loadingMessage = 'Loading game…';
const stoppedMessage = 'Game stopped unexpectedly. Reload to retry.';
let isReady = false;
let boardAvailable = false;
let progress = '';
let fatalError = '';
let fullscreenNotice = '';

function renderStatus(focused = canvasHasFocus()) {
  let state = focused ? 'focused' : 'ready';
  let message = focused ? 'Board focused' : readyMessage();
  if (fatalError) [state, message] = ['error', fatalError];
  else if (fullscreenNotice) [state, message] = ['notice', fullscreenNotice];
  else if (!isReady || progress) [state, message] = ['loading', progress || loadingMessage];
  if (status.dataset.state !== state) status.dataset.state = state;
  if (status.textContent !== message) status.textContent = message;
}

function syncBoardGate() {
  canvas.inert = !boardAvailable || !isReady || !!fatalError;
}

var Module = {
  canvas,
  resetFrameClock: true,
  setBoardAvailable(available) {
    if (available === boardAvailable) return;
    boardAvailable = available;
    document.body.toggleAttribute('data-board-active', available);
    if (!available) stage.removeAttribute('data-board-painted');
    syncBoardGate();
    clearTouchInput();
    Module.resetFrameClock = true;
  },
  presentBoard() {
    // The animation loop calls this before drawing. Don't reveal the
    // previous frame (a paused or stale online board) while the inbox drains.
    if (!canvas.inert && !stage.hasAttribute('data-board-painted')) stage.setAttribute('data-board-painted', '');
  },
  touchTaps: [],
  takeTouchTap(heap, index) {
    const tap = Module.touchTaps.shift();
    if (!tap) return 0;
    heap.set(tap, index);
    return 1;
  },
  cancelTouchGesture() { touchStart = null; },
  isTouchLayout: () => window.matchMedia('(pointer: coarse)').matches,
  syncCanvasCssSize() {
    canvas.style.width = `${stage.clientWidth}px`;
    canvas.style.height = `${stage.clientHeight}px`;
  },
  setStatus(message) {
    // Retain the old loader's error hook for cached clients.
    if (message === stoppedMessage) return Module.fail(message);
    if (fatalError) return;
    progress = message === 'Running...' ? 'Preparing the board…' : message;
    renderStatus();
  },
  fail(message) {
    if (fatalError) return;
    fatalError = message;
    syncBoardGate();
    interludeTitle.textContent = 'The board is unavailable';
    interludeDetail.textContent = message;
    retry.hidden = false;
    stage.dataset.state = 'error';
    interlude.hidden = false;
    renderStatus();
  },
  print: (...args) => console.log(...args),
  printErr: (...args) => console.error(...args),
  onRuntimeInitialized() {
    if (fatalError) return;
    isReady = true;
    progress = '';
    syncBoardGate();
    stage.dataset.state = 'ready';
    interlude.hidden = true;
    renderStatus();
  },
  onAbort() {
    Module.fail(isReady ? stoppedMessage : 'Game could not start. Reload to retry.');
  }
};
retry.addEventListener('click', () => window.location.reload());
for (const target of [window, canvas]) {
  target.addEventListener('focus', () => renderStatus());
  target.addEventListener('blur', () => renderStatus(false));
}
document.addEventListener('visibilitychange', () => renderStatus());
// Keep Tab and browser shortcuts out of the game's keyboard handler.
for (const type of ['keydown', 'keypress']) {
  window.addEventListener(type, event => {
    if (canvas.inert || document.activeElement !== canvas || event.key === 'Tab' || event.ctrlKey || event.metaKey) {
      event.stopImmediatePropagation();
    }
  }, true);
}
// Visibility changes can suspend animation callbacks before the game observes lost focus.
// Remember the interruption so the first resumed frame discards all elapsed wall time.
const resetClock = () => { Module.resetFrameClock = true; };
window.addEventListener('blur', resetClock);
document.addEventListener('visibilitychange', resetClock);
canvas.addEventListener('blur', resetClock);
const focusCanvas = () => { if (!canvas.inert) canvas.focus({ preventScroll: true }); };
const consume = event => {
  if (event.cancelable) event.preventDefault();
  event.stopImmediatePropagation();
};
// Consume the first press before it can issue a move.
canvas.addEventListener('mousedown', event => {
  if (canvas.inert) return consume(event);
  if (canvasHasFocus()) return;
  consume(event);
  focusCanvas();
}, true);

// Queue both endpoints of completed single-finger taps so Blood can verify
// that both hit the same target, including fast taps between frames.
let touchStart = null;
let touchRefocus = false;
function canvasPoint(touch) {
  const rect = canvas.getBoundingClientRect();
  if (rect.width <= 0 || rect.height <= 0) return null;
  return [
    (touch.clientX - rect.left) * canvas.clientWidth / rect.width,
    (touch.clientY - rect.top) * canvas.clientHeight / rect.height,
  ];
}
for (const type of ['touchstart', 'touchmove', 'touchend', 'touchcancel']) {
  canvas.addEventListener(type, event => {
    if (canvas.inert) return consume(event);
    const refocus = type === 'touchstart' && !canvasHasFocus();
    if (!refocus && !touchRefocus && !Module.isTouchLayout()) return;
    consume(event);
    if (refocus) {
      touchRefocus = true;
      touchStart = null;
      focusCanvas();
    }
    if (touchRefocus) {
      if (event.touches.length === 0) touchRefocus = false;
      return;
    }
    if (type === 'touchstart') {
      touchStart = null;
      if (event.touches.length === 1) {
        const touch = event.touches[0];
        const press = canvasPoint(touch);
        if (press) touchStart = { id: touch.identifier, x: touch.clientX, y: touch.clientY, press };
      }
    } else if (type === 'touchcancel') {
      touchStart = null;
    } else if (touchStart) {
      const touch = Array.from(event.changedTouches).find(touch => touch.identifier === touchStart.id);
      if (!touch) return;
      if (Math.hypot(touch.clientX - touchStart.x, touch.clientY - touchStart.y) > 12) touchStart = null;
      if (type === 'touchend' && touchStart) {
        if (event.touches.length === 0 && Module.touchTaps.length < 16) {
          const release = canvasPoint(touch);
          if (release) Module.touchTaps.push([...touchStart.press, ...release]);
        }
        touchStart = null;
      }
    }
  }, { capture: true, passive: false });
}
const clearTouchInput = () => { touchStart = null; touchRefocus = false; Module.touchTaps.length = 0; };
window.addEventListener('blur', clearTouchInput);
document.addEventListener('visibilitychange', clearTouchInput);
window.addEventListener('resize', clearTouchInput);
canvas.addEventListener('blur', clearTouchInput);
canvas.addEventListener('contextmenu', event => event.preventDefault());
// Keep local-play controls from scrolling the page. Tab remains available to leave the game.
canvas.addEventListener('keydown', event => {
  if (['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown', ' ', 'Backspace'].includes(event.key)) {
    event.preventDefault();
  }
});
function syncFullscreenControl() {
  const label = document.fullscreenElement ? 'Exit fullscreen' : 'Enter fullscreen';
  fullscreen.setAttribute('aria-label', label);
  fullscreen.title = label;
  fullscreenNotice = '';
  renderStatus();
}
document.addEventListener('fullscreenchange', syncFullscreenControl);
fullscreen.addEventListener('click', async () => {
  try {
    if (document.fullscreenElement) await document.exitFullscreen();
    else await document.body.requestFullscreen();
    syncFullscreenControl();
    focusCanvas();
  } catch {
    fullscreenNotice = 'Fullscreen unavailable. Keep playing here.';
    renderStatus();
  }
});
canvas.addEventListener('contextlost', event => {
  event.preventDefault();
  Module.fail('Graphics context lost. Reload to resume playing.');
});
