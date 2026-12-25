'use strict';
(() => {
  // Only this closure sees the seat token. Clear opener-cloned storage
  // synchronously, even if the Wasm download fails or navigation interrupts it.
  const key = 'chess3.online.seat.v1', endpoint = '/api/online';
  // Keep one extra character so an overlong invite cannot become valid.
  const fragment = () => location.hash.slice(0, 39);
  const forget = () => { seat = null; try { sessionStorage.removeItem(key); } catch {} };
  let seat;
  try {
    if (performance.getEntriesByType('navigation')[0]?.type === 'reload') {
      const saved = JSON.parse(sessionStorage.getItem(key));
      if (typeof saved?.room === 'string' && /^[a-f0-9]{32}$/.test(saved.room) && location.hash === `#join=${saved.room}` &&
          typeof saved.token === 'string' && /^[a-f0-9]{64}$/.test(saved.token)) seat = saved;
    }
  } catch {}
  if (!seat) forget();

  const el = id => document.getElementById(id);
  const panel = el('online-panel'), field = el('online-invite'), canvas = el('canvas'), stage = el('stage');
  let client, socket, timer, pending, focusFrom;
  let board = false, focusBoard = false;
  function setHash(room) {
    const url = new URL(location.href);
    url.hash = room ? `join=${room}` : '';
    if (url.href !== location.href) history.replaceState(history.state, '', url.href);
  }
  const token = () => Array.from(crypto.getRandomValues(new Uint8Array(32)), b => b.toString(16).padStart(2, '0')).join('');
  function claim(room, secret) {
    try { secret ??= token(); } catch { return dispatch('random'); }
    const next = { room, token: secret };
    try { sessionStorage.setItem(key, JSON.stringify(next)); }
    catch { return dispatch('storage'); }
    seat = next;
    setHash(room);
    dispatch('claimed', room);
  }
  async function create(options) {
    const request = pending = new AbortController();
    let room, secret;
    try {
      secret = token();
      const response = await fetch(endpoint, { ...options, body: JSON.stringify({ token: secret }), signal: request.signal });
      if (response.status === 201) ({ room } = await response.json());
    } catch { /* Report a generic failure, never a request body. */ }
    if (pending !== request) return;
    pending = null;
    dispatch('created', typeof room === 'string' ? room.slice(0, 33) : '', secret);
  }
  function write(text) {
    if (socket?.readyState !== WebSocket.OPEN) return false;
    try { socket.send(text); return true; } catch { return false; }
  }
  function connect(path) {
    const old = socket;
    socket = null;
    old?.close();
    if (!path) return;
    try { socket = new WebSocket(location.origin.replace(/^http/, 'ws') + path); }
    catch { return dispatch('lost'); }
    const ws = socket;
    ws.addEventListener('open', () => {
      if (socket === ws && !write(JSON.stringify({ type: 'hello', v: 1, token: seat.token }))) dispatch('lost');
    });
    ws.addEventListener('message', ({ data }) => {
      if (socket !== ws || typeof data !== 'string' || data.length > 200000) return;
      let frame;
      try { frame = JSON.parse(data); } catch { return; }
      if (frame?.type === 'error' && typeof frame.message === 'string') {
        frame.message = frame.message.replaceAll(seat.token, '[redacted]').slice(0, 512);
      }
      dispatch('frame', JSON.stringify(frame));
    });
    ws.addEventListener('close', e => { if (socket === ws) dispatch('closed', String(e.code)); });
    ws.addEventListener('error', () => { if (socket === ws) dispatch('lost'); });
  }

  function restoreFocus() {
    if (!focusFrom) return;
    const op = Module.panels.wasm.panel_return(panel.open, document.activeElement === focusFrom,
      document.activeElement === document.body, focusBoard, document.hasFocus());
    if (op !== 1) focusFrom = null;
    if (op === 2) canvas.focus({ preventScroll: true });
  }
  function render({ fields, focus_title, focus_board }) {
    const active = document.activeElement;
    const owned = active === document.body || active === canvas || panel.contains(active);
    focusBoard = focus_board;
    Module.panels.show(fields);
    const op = Module.panels.wasm.panel_focus(!!fields.screen, panel.open, owned, focus_title, active?.hidden || active?.disabled);
    if (op & 1) { focusFrom = null; panel.showModal(); }
    if (op & 2) panel.close();
    if (op & 4) focusFrom = document.activeElement;
    if (op & 8) {
      panel.scrollTop = 0;
      el('online-title').focus({ preventScroll: true });
    }
    restoreFocus();
  }

  function dispatch(action, value = '', secret) {
    if (!client) return 0;
    const state = stage.dataset.state;
    return apply(client.event({ action, value, now: performance.now(), ready: state === 'ready',
      board_error: state === 'error' ? el('interlude-detail').textContent : '',
      foreground: !document.hidden, online: navigator.onLine !== false }), secret);
  }
  function apply(fx, secret) {
    clearTimeout(timer);
    if (fx.wait >= 0) timer = setTimeout(() => dispatch('timer'), fx.wait);
    if (fx.send && !write(fx.send) && !fx.leave) return dispatch('lost');
    if (fx.forget) forget();
    if (fx.leave) setHash('');
    if (fx.cancel) { pending?.abort(); pending = null; }
    Module.setBoardAvailable(board = fx.board);
    render(fx);
    if (fx.socket !== null) connect(fx.socket);
    if (fx.create) create(fx.create);
    if (fx.copy) copy();
    if (fx.reload) location.reload();
    if (fx.select) field.select();
    if (fx.claim) claim(fx.claim, secret);
    return fx.seq;
  }

  async function copy() {
    const current = seat;
    let result = 'copied';
    try { await navigator.clipboard.writeText(field.value); }
    catch { result = 'selected'; }
    if (seat === current) dispatch(result);
  }
  panel.addEventListener('cancel', e => { e.preventDefault(); dispatch('close'); });
  document.addEventListener('focusin', restoreFocus);
  window.addEventListener('focus', restoreFocus);
  document.addEventListener('visibilitychange', () => dispatch('visibilitychange'));
  new MutationObserver(() => dispatch('refresh')).observe(stage, { attributeFilter: ['data-state'] });
  for (const type of ['pagehide', 'pageshow', 'online', 'offline']) window.addEventListener(type, () => dispatch(`window:${type}`));
  window.addEventListener('hashchange', () => client ? dispatch('navigate', fragment()) : forget());
  Module.startOnline = engine => {
    client = engine.client();
    Module.panels.onAction(id => dispatch(id, id === 'join' ? fragment() : ''));
    Module.pump = (browser, table, local) => {
      client.pump(browser, table, local, performance.now(), !document.hidden, navigator.onLine !== false, apply);
      if (!local && board) Module.presentBoard();
    };
    globalThis.ChessOnline = Object.freeze({
      take() {
        const text = client.take();
        if (!text && board) Module.presentBoard();
        return text;
      },
      send: command => command && typeof command === 'object' && !Array.isArray(command) ?
        dispatch('order', JSON.stringify(command)) : 0,
      control(action) { if (['menu','pause','rematch','resign','leave'].includes(action)) dispatch(action); },
    });
    if (seat && location.hash === `#join=${seat.room}`) dispatch('claimed', seat.room);
    else dispatch('navigate', fragment());
  };
})();
