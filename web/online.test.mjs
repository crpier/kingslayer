import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import vm from 'node:vm';
import * as codec from './codec.js';
import { createInterface } from './interface.js';

const ui = new WebAssembly.Module(readFileSync(new URL('../target/interface.wasm', import.meta.url)));
const module = new WebAssembly.Module(readFileSync(new URL('../target/chess3.wasm', import.meta.url)));
globalThis.Path2D = class {};
const html = readFileSync(new URL('../target/web/index.html', import.meta.url), 'utf8');
const script = readFileSync(new URL('./online.js', import.meta.url), 'utf8');
const room = '9a'.repeat(16);
const origin = 'https://chess3-cea.pages.dev';
const invite = `${origin}/#join=${room}`;
const key = 'chess3.online.seat.v1';
const legacyKey = `chess3.online.v1.${room}`;
const flags = (White = false, Black = false) => ({ White, Black });
const state = (phase, extra = {}) => ({
  type: 'state', v: 1, room, side: 'White', round: 1, phase, connected: flags(true, true),
  ready: flags(true, true), pauseBy: null, rematch: flags(), remainingMs: null, forfeit: null,
  ack: 0, view: phase === 'lobby' ? null : { now: 3100 }, ...extra,
});

let randomCalls = 0;
function web({ url = `${origin}/`, storage = new Map(), legacy = new Map(), navigation = 'navigate', storageDenied = false, stageReady = true, status = 201, deferWasm = false } = {}) {
  const requests = [], sockets = [], timers = new Map();
  let time = 0, nextTimer = 1, readyObserver;
  let boardAvailable = false, boardPresented = false;
  const doc = new EventTarget();
  const win = new EventTarget();
  win.devicePixelRatio = 1;
  win.matchMedia = () => ({ matches: false });
  win.requestAnimationFrame = () => {};
  const event = (type, fields) => Object.assign(new Event(type, { cancelable: true }), fields);
  class Element extends EventTarget {
    attributes = new Map();
    hidden = false;
    open = false;
    textContent = '';
    value = '';
    dataset = {};
    style = {};
    clientWidth = 1000;
    clientHeight = 640;
    constructor(id) { super(); this.id = id; }
    set onclick(fn) { this.addEventListener('click', fn); this.listener = fn; }
    get onclick() { return this.listener; }
    querySelector() {
      const noop = () => {};
      const ctx = new Proxy({ canvas: {}, createLinearGradient: () => ({ addColorStop: noop }) },
        { get: (obj, key) => obj[key] ?? noop });
      return { getContext: () => ctx };
    }
    toggleAttribute(name, on) { if (on) this.attributes.set(name, ''); else this.attributes.delete(name); }
    setAttribute(name, value) {
      if (name === 'data-screen') this.dataset.screen = value;
      this.attributes.set(name, value);
    }
    removeAttribute(name) { this.attributes.delete(name); }
    focus() { doc.activeElement = this; doc.dispatchEvent(new Event('focusin')); }
    select() { this.focus(); this.selected = this.value; }
    contains(node) { return node === this || (node?.id?.startsWith('online-') && node.id !== 'online-status'); }
    showModal() { this.opener = doc.activeElement; this.open = true; }
    close() { this.open = false; (this.opener || doc.body).focus(); }
  }
  const elements = new Map([...html.matchAll(/\bid="([\w-]+)"([^>]*)>/g)]
    .map(([, id, attrs]) => [id, Object.assign(new Element(id), { hidden: /\bhidden\b/.test(attrs) })]));
  const el = (id = '') => elements.get(id ? `online-${id}` : 'online');
  doc.getElementById = id => elements.get(id);
  doc.body = new Element('body');
  elements.get('room').querySelectorAll = () => [...elements.values()].filter(node =>
    node.id.startsWith('online-') && node !== el('panel') && node !== el('status'));
  elements.get('toolbar').clientHeight = 40;
  elements.get('fullscreen').title = 'Enter fullscreen';
  doc.activeElement = doc.body;
  doc.hidden = false;
  doc.hasFocus = () => !doc.hidden;
  const canvas = elements.get('canvas');
  const stage = elements.get('stage');
  stage.dataset.state = stageReady ? 'ready' : 'loading';
  class Socket extends EventTarget {
    static OPEN = 1;
    readyState = 0;
    sent = [];
    constructor(url) {
      super();
      this.url = url;
      this.savedAtDial = JSON.parse(storage.get(key) || 'null')?.token;
      sockets.push(this);
    }
    open() { this.readyState = 1; this.dispatchEvent(new Event('open')); }
    send(json) { this.sent.push(JSON.parse(json)); }
    receive(value) { this.dispatchEvent(event('message', { data: JSON.stringify(value) })); }
    close(code = 1006) { this.readyState = 3; this.dispatchEvent(event('close', { code })); }
  }
  const location = new URL(url);
  doc.baseURI = url;
  const navigator = { onLine: true };
  const engine = codec.instantiate(module);
  const context = vm.createContext({
    window: win, document: doc, location, navigator, URL, WebSocket: Socket, AbortController, TextDecoder,
    MutationObserver: class { constructor(cb) { readyObserver = cb; } observe() {} },
    history: { replaceState(_state, _unused, href) { location.href = href; } },
    crypto: { getRandomValues(bytes) { return bytes.fill(++randomCalls); } },
    Module: {
      panels: createInterface(ui, engine, doc, win, { matches: false }),
      setBoardAvailable(value) { boardAvailable = value; if (!value) boardPresented = false; },
      presentBoard() { if (boardAvailable && stage.dataset.state === 'ready') boardPresented = true; },
    },
    localStorage: {
      getItem: name => legacy.get(name) || null,
      setItem(name, value) { legacy.set(name, value); },
      removeItem: name => legacy.delete(name),
    },
    sessionStorage: {
      getItem: name => storage.get(name) || null,
      setItem(name, value) { if (storageDenied) throw new Error('test storage unavailable'); storage.set(name, value); },
      removeItem: name => storage.delete(name),
    },
    fetch: async (path, options) => {
      requests.push({ path, ...options });
      return { status, json: async () => ({ room }) };
    },
    performance: { now: () => time, getEntriesByType: () => [{ type: navigation }] },
    setTimeout(cb, ms) { const id = nextTimer++; timers.set(id, { at: time + ms, cb }); return id; },
    clearTimeout(id) { timers.delete(id); },
  });
  vm.runInContext(script, context);
  const start = () => context.Module.startOnline(engine);
  if (!deferWasm) start();
  const gateway = context.ChessOnline;
  const drain = () => {
    const messages = [];
    for (let json; (json = gateway.take());) messages.push(JSON.parse(json));
    return messages;
  };
  return {
    requests, sockets, storage, el, doc, win, canvas, stage, location, gateway, drain, navigator, start,
    focusElsewhere: () => elements.get('fullscreen').focus(),
    boardReady() { stage.dataset.state = 'ready'; readyObserver(); },
    boardError(message) { elements.get('interlude-detail').textContent = message; stage.dataset.state = 'error'; readyObserver(); },
    get boardAvailable() { return boardAvailable; },
    get boardPresented() { return boardPresented; },
    escape() { return !el('panel').dispatchEvent(event('cancel')); },
    goHash(hash) { location.hash = hash; win.dispatchEvent(new Event('hashchange')); },
    click(id) { el(id).focus(); el(id).dispatchEvent(new Event('click')); },
    visible(id) { return id === 'panel' ? el(id).open : !el(id).hidden; },
    visibility(hidden) { doc.hidden = hidden; doc.dispatchEvent(new Event('visibilitychange')); },
    advance(ms) {
      const target = time + ms;
      for (;;) {
        const due = [...timers.entries()].sort((a, b) => a[1].at - b[1].at)[0];
        if (!due || due[1].at > target) break;
        timers.delete(due[0]);
        time = due[1].at;
        due[1].cb();
      }
      time = target;
    },
  };
}

const flush = () => new Promise(resolve => setImmediate(resolve));
const guest = () => {
  const app = web({ url: invite });
  app.click('join');
  const ws = app.sockets[0];
  ws.open();
  return { app, ws };
};

test('fresh page requires an explicit mode choice even after the stage is ready', () => {
  const app = web();
  app.advance(60_000);
  assert.equal(app.stage.dataset.state, 'ready');
  assert.equal(app.el('title').textContent, 'KINGSLAYER');
  for (const id of ['panel', 'create', 'offline']) assert.equal(app.visible(id), true, id);
  for (const id of ['join', 'close', 'ready']) assert.equal(app.visible(id), false, id);
  assert.equal(app.el('create').textContent, 'Play online');
  assert.equal(app.escape(), true);
  app.goHash('');
  assert.equal(app.visible('panel'), true);
  assert.equal(app.boardAvailable, false);
  assert.deepEqual(app.requests, []);
  assert.deepEqual(app.sockets, []);
  assert.deepEqual(Object.keys(app.gateway).sort(), ['control', 'send', 'take']);
  assert.deepEqual(app.drain(), [{ type: 'block', blocked: true }]);
  assert.equal(app.boardPresented, false);
  assert.equal(app.gateway.send({ op: 'move' }), 0);

  app.click('offline');
  assert.equal(app.doc.activeElement, app.canvas);
  assert.equal(app.visible('panel'), false);
  assert.equal(app.visible(), true);
  assert.equal(app.el().textContent, 'Online');
  assert.equal(app.boardAvailable, true);
  assert.equal(app.boardPresented, false);
  assert.deepEqual(app.drain(), [{ type: 'offline' }, { type: 'block', blocked: false }]);
  assert.equal(app.boardPresented, true);
  assert.deepEqual(app.requests, []);
});

test('offline choice can precede game loading, but focus waits until the game is ready', () => {
  const app = web({ stageReady: false });
  assert.equal(app.visible('board-status'), true);
  app.click('offline');
  assert.notEqual(app.doc.activeElement, app.canvas);
  app.boardReady();
  assert.equal(app.doc.activeElement, app.canvas);
  assert.equal(app.visible('board-status'), false);
  assert.deepEqual(app.drain(), [{ type: 'block', blocked: true }, { type: 'offline' }, { type: 'block', blocked: false }]);
});

test('runtime errors remain visible from a chooser or invite without revealing the canvas', () => {
  for (const url of [`${origin}/`, invite]) {
    const app = web({ url, stageReady: false });
    app.boardError('Could not load the game. Reload to retry.');
    assert.equal(app.visible('panel'), true);
    assert.equal(app.visible('reload'), true);
    assert.match(app.el('board-status').textContent, /Could not load/);
    assert.equal(app.boardAvailable, false);
  }
});

test('opening and closing online controls over an existing offline board never resets it', () => {
  const app = web();
  app.click('offline');
  app.drain();
  app.click();
  assert.equal(app.visible('panel'), true);
  assert.deepEqual(app.drain(), [{ type: 'block', blocked: true }]);
  app.click('close');
  assert.equal(app.visible('panel'), false);
  assert.equal(app.doc.activeElement, app.canvas);
  assert.deepEqual(app.drain(), [{ type: 'block', blocked: false }]);
  assert.deepEqual(app.requests, []);
});

test('Copy link uses only the invite URL and selects it for manual copying when denied', async () => {
  const app = web();
  app.click('create');
  await flush();
  const [ws] = app.sockets;
  ws.open();
  ws.receive(state('lobby', { connected: flags(true, false), ready: flags() }));
  let copied;
  app.navigator.clipboard = { async writeText(value) { copied = value; } };
  app.click('copy');
  await flush();
  assert.equal(copied, invite);
  assert.equal(app.el('feedback').textContent, 'Invite copied.');
  app.navigator.clipboard = { async writeText() { throw Error('denied'); } };
  app.click('copy');
  await flush();
  assert.equal(app.el('invite').selected, invite);
  assert.equal(app.doc.activeElement, app.el('invite'));
  assert.match(app.el('feedback').textContent, /Link selected/);
});

test('one click creates a private White lobby, which stays up until play or leave, and reload restores its seat', async () => {
  const app = web();
  app.click('create');
  await flush();
  const [{ path, method, headers, body }] = app.requests;
  const { token } = JSON.parse(body);
  assert.match(token, /^[a-f0-9]{64}$/);
  assert.deepEqual(JSON.parse(body), { token });
  assert.equal(path, '/api/online');
  assert.equal(method, 'POST');
  assert.equal(headers['Content-Type'], 'application/json');
  const [ws] = app.sockets;
  assert.equal(ws.savedAtDial, token);
  assert.equal(ws.url, `wss://chess3-cea.pages.dev/api/online?room=${room}`);
  assert.equal(app.location.href, invite);
  assert.deepEqual(ws.sent, []);
  ws.open();
  assert.deepEqual(ws.sent, [{ type: 'hello', v: 1, token }]);
  ws.receive(state('lobby', { connected: flags(true, false), ready: flags() }));
  assert.equal(app.el('invite').value, invite);
  for (const id of ['copy', 'ready', 'link']) assert.equal(app.visible(id), true, id);
  assert.deepEqual(app.drain(), [{ type: 'block', blocked: true }]);
  app.click('ready');
  assert.deepEqual(ws.sent.at(-1), { type: 'ready' });
  assert.equal(app.visible('close'), false);
  app.escape();
  assert.equal(app.location.href, invite);
  assert.equal(ws.readyState, 1);
  assert.equal(app.visible('panel'), true);
  assert.equal(app.boardAvailable, false);
  app.win.dispatchEvent(new Event('pagehide'));
  assert.equal(ws.readyState, 3);
  assert.ok(ws.sent.every(msg => msg.type !== 'leave'));
  const reload = web({ url: app.location.href, storage: app.storage, navigation: 'reload' });
  assert.deepEqual(reload.requests, []);
  assert.equal(reload.location.href, invite);
  reload.sockets[0].open();
  assert.deepEqual(reload.sockets[0].sent, [{ type: 'hello', v: 1, token }]);
});

test('a static-only deployment fails creation softly and can return to the same offline board', async () => {
  const app = web({ status: 404 });
  app.click('offline');
  app.drain();
  app.click();
  app.click('create');
  await flush();
  assert.equal(app.sockets.length, 0);
  assert.equal(app.location.hash, '');
  assert.match(app.el('feedback').textContent, /unavailable/);
  app.click('close');
  assert.equal(app.doc.activeElement, app.canvas);
});

test('a late creation result cannot reclaim the tab after cancellation or timeout', async () => {
  for (const action of ['cancel', 'timeout']) {
    const app = web();
    app.click('create');
    const [{ signal, mode, cache, redirect }] = app.requests;
    assert.deepEqual([mode, cache, redirect], ['same-origin', 'no-store', 'error']);
    app.advance(11999);
    assert.equal(signal.aborted, false);
    if (action === 'cancel') app.click('offline');
    else app.advance(1);
    assert.equal(signal.aborted, true);
    await flush();
    assert.equal(app.sockets.length, 0);
    assert.equal(app.storage.has(key), false);
    assert.equal(app.location.hash, '');
    if (action === 'timeout') assert.match(app.el('feedback').textContent, /unavailable/);
    else assert.equal(app.boardAvailable, true);
  }
});

test('page restoration redials once; network events are independent of the Online button', () => {
  const { app, ws } = guest();
  ws.receive(state('playing'));
  app.win.dispatchEvent(new Event('pageshow'));
  assert.equal(ws.sent.length, 1);
  app.click();
  assert.equal(app.visible('panel'), true);
  app.click('close');
  app.win.dispatchEvent(new Event('pagehide'));
  app.win.dispatchEvent(new Event('online'));
  app.visibility(false);
  assert.equal(app.sockets.length, 1);
  app.win.dispatchEvent(new Event('pageshow'));
  assert.equal(app.sockets.length, 2);
  app.win.dispatchEvent(new Event('pageshow'));
  assert.equal(app.sockets.length, 2);
});

test('an invite does not claim Black until Join and never connects without saved credentials', () => {
  const app = web({ url: invite });
  assert.equal(app.visible('join'), true);
  assert.deepEqual(app.sockets, []);
  assert.deepEqual(app.requests, []);
  app.click('join');
  const [ws] = app.sockets;
  assert.match(ws.savedAtDial, /^[a-f0-9]{64}$/);
  ws.open();
  assert.deepEqual(ws.sent, [{ type: 'hello', v: 1, token: ws.savedAtDial }]);
  const denied = web({ url: invite, storageDenied: true });
  denied.click('join');
  assert.deepEqual(denied.sockets, []);
  assert.match(denied.el('feedback').textContent, /session storage/);
});

test('new invite ignores legacy and opener-cloned credentials, including reload before Join', () => {
  const whiteToken = 'fe'.repeat(32);
  const whiteStorage = new Map([[key, JSON.stringify({ room, token: whiteToken })]]);
  const openerClone = new Map(whiteStorage);
  const legacy = new Map([[legacyKey, whiteToken]]);
  const initial = web({ url: invite, storage: openerClone, legacy });
  assert.equal(initial.visible('join'), true);
  assert.equal(initial.visible('offline'), false);
  assert.equal(initial.sockets.length, 0);
  assert.equal(openerClone.has(key), false);
  const reload = web({ url: invite, storage: openerClone, legacy, navigation: 'reload' });
  assert.equal(reload.visible('join'), true);
  assert.equal(reload.sockets.length, 0);
  assert.equal(reload.requests.length, 0);
  const second = web({ url: invite, storage: new Map(whiteStorage), legacy });
  for (const guest of [reload, second]) {
    guest.click('join');
    guest.sockets[0].open();
    assert.notEqual(guest.sockets[0].sent[0].token, whiteToken);
  }
  assert.notEqual(reload.sockets[0].sent[0].token, second.sockets[0].sent[0].token);
  second.sockets[0].receive(state('lobby', { side: 'Black' }));
  second.click('leave');
  second.click('confirm');
  assert.equal(second.visible('offline'), true);
  assert.equal(second.boardAvailable, false);
  assert.equal(second.location.hash, '');
  assert.equal(JSON.parse(whiteStorage.get(key)).token, whiteToken);
  assert.equal(legacy.get(legacyKey), whiteToken);
  const blackReload = web({ url: invite, storage: openerClone, navigation: 'reload' });
  blackReload.sockets[0].open();
  assert.equal(blackReload.sockets[0].sent[0].token, reload.sockets[0].sent[0].token);
});

test('a hashchange does not inherit the document reload type', () => {
  const token = 'fe'.repeat(32);
  const storage = new Map([[key, JSON.stringify({ room, token })]]);
  const app = web({ url: invite, storage, navigation: 'reload' });
  assert.equal(app.sockets.length, 1);
  app.goHash('');
  assert.equal(app.visible('offline'), true);
  app.goHash(`join=${room}`);
  assert.equal(app.sockets.length, 1);
  assert.equal(app.visible('join'), true);
});

test('a slow Wasm load never extends the lifetime of an opener copy or stale reload', () => {
  for (const navigation of ['navigate', 'reload']) {
    const storage = new Map([[key, JSON.stringify({ room, token: 'fe'.repeat(32) })]]);
    const app = web({ url: invite, storage, navigation, deferWasm: true });
    if (navigation === 'reload') {
      app.goHash('');
      app.goHash(`join=${room}`);
    }
    assert.equal(storage.has(key), false);
    app.start();
    assert.equal(app.sockets.length, 0);
    assert.equal(app.visible('join'), true);
  }
});

test('Black sees its own votes, opponent offers and the correct resignation outcome', () => {
  const { app, ws } = guest();
  ws.receive(state('lobby', { side: 'Black', ready: flags(false, true) }));
  assert.equal(app.el('black').textContent, 'Black · You');
  assert.equal(app.el('black-state').textContent, 'Ready');
  assert.equal(app.el('ready').disabled, true);
  assert.equal(app.visible('link'), false);
  ws.receive(state('playing', { side: 'Black', pauseBy: 'Black' }));
  app.click();
  assert.equal(app.el('resume').textContent, 'Withdraw pause request');
  app.click('resign');
  assert.equal(app.el('title').textContent, 'Resign as Black?');
  assert.match(app.el('detail').textContent, /^White wins/);
  ws.receive(state('finished', { side: 'Black', rematch: flags(true) }));
  app.click();
  assert.equal(app.el('rematch').textContent, 'Accept rematch');
  assert.equal(app.el('rematch').disabled, false);
});

test('backing out of a valid or invalid invite clears the hash without starting offline', () => {
  for (const [url, back] of [[invite, app => app.escape()], [`${origin}/#join=oops`, app => app.click('close')]]) {
    const app = web({ url });
    assert.equal(app.visible('offline'), false);
    back(app);
    assert.equal(app.location.hash, '');
    assert.equal(app.visible('offline'), true);
    assert.equal(app.boardAvailable, false);
    assert.equal(app.sockets.length, 0);
    assert.deepEqual(app.drain(), [{ type: 'block', blocked: true }]);
  }
});

test('only an unchanged lowercase room fragment can be claimed', () => {
  for (const hash of [room.toUpperCase(), `${room}a`, room.slice(1), `${room}&extra`]) {
    const app = web({ url: `${origin}/#join=${hash}` });
    assert.equal(app.visible('join'), false);
    assert.equal(app.sockets.length, 0);
  }
  const app = web({ url: invite });
  app.location.hash = `join=${'f'.repeat(32)}`;
  app.click('join'); // The hashchange event has not arrived yet.
  assert.equal(app.sockets.length, 0);
  assert.equal(app.storage.has(key), false);
});

test('room controls follow votes and phase; sequenced commands and errors reach the game in order', () => {
  const { app, ws } = guest();
  ws.receive(state('lobby'));
  ws.receive(state('playing'));
  assert.deepEqual(app.drain().map(({ type, blocked }) => [type, blocked]),
    [['block', true], ['block', false], ['state', false]]);
  assert.equal(app.visible('panel'), false);
  const move = { op: 'move', id: 32, mv: { from: {}, to: {}, promotion: null } };
  assert.equal(app.gateway.send(move), 1);
  assert.deepEqual(ws.sent.at(-1), { type: 'command', round: 1, seq: 1, command: move });
  ws.receive({ type: 'error', message: 'Illegal move.', fatal: false });
  ws.receive(state('playing', { ack: 1 }));
  ws.receive(state('playing', { ack: 1, view: { now: 3600 } }));
  assert.deepEqual(app.drain().map(msg => [msg.type, msg.message ?? msg.view.now]),
    [['error', 'Illegal move.'], ['state', 3100], ['state', 3600]]);
  app.gateway.control('pause');
  assert.deepEqual(ws.sent.at(-1), { type: 'pause' });
  ws.receive(state('playing', { pauseBy: 'White', ack: 1 }));
  assert.match(app.el('status').textContent, /Pause requested/);
  app.gateway.control('pause');
  assert.deepEqual(ws.sent.at(-1), { type: 'resume' });
  ws.receive(state('playing', { pauseBy: 'Black', ack: 1 }));
  app.gateway.control('menu');
  assert.equal(app.el('pause').textContent, 'Accept pause');
  assert.equal(app.gateway.send(move), 0);
  app.click('pause');
  assert.deepEqual(ws.sent.at(-1), { type: 'pause' });
  ws.receive(state('paused', { pauseBy: 'Black', ack: 1 }));
  assert.equal(app.el('title').textContent, 'Match paused');
  assert.equal(app.visible('panel'), true);
  app.click('resume');
  assert.deepEqual(ws.sent.at(-1), { type: 'resume' });
  ws.receive(state('playing', { ack: 1 }));
  assert.equal(app.visible('panel'), false);
  assert.equal(app.doc.activeElement, app.canvas);
  app.click();
  app.click('resign');
  assert.equal(ws.sent.at(-1).type, 'resume');
  app.click('confirm');
  assert.deepEqual(ws.sent.at(-1), { type: 'command', round: 1, seq: 2, command: { op: 'resign' } });
  ws.receive(state('finished', { ack: 2 }));
  assert.equal(app.visible('panel'), false);
  app.gateway.control('rematch');
  assert.deepEqual(ws.sent.at(-1), { type: 'rematch' });
  ws.receive(state('finished', { ack: 2, rematch: flags(true) }));
  assert.match(app.el('status').textContent, /Rematch offered/);
  ws.receive(state('playing', { ack: 2, round: 2, view: { now: 0 } }));
  assert.equal(app.gateway.send(move), 3);
  assert.deepEqual(ws.sent.at(-1), { type: 'command', round: 2, seq: 3, command: move });
  app.click();
  app.click('leave');
  assert.equal(ws.sent.at(-1).type, 'command');
  app.click('confirm');
  assert.deepEqual(ws.sent.at(-1), { type: 'leave' });
  assert.equal(app.location.hash, '');
  assert.equal(app.storage.has(key), false);
  assert.equal(app.visible('offline'), true);
  assert.equal(app.boardAvailable, false);
  assert.deepEqual(app.drain().slice(-2), [{ type: 'offline' }, { type: 'block', blocked: true }]);
});

test('reconnect discards the old command sequence and foreground verifies liveness', () => {
  const { app, ws } = guest();
  ws.receive(state('playing'));
  assert.equal(app.gateway.send({ op: 'move' }), 1);
  app.drain();
  ws.close();
  assert.equal(app.visible('panel'), true);
  assert.deepEqual(app.drain(), [{ type: 'block', blocked: true }]);
  app.advance(499);
  assert.equal(app.sockets.length, 1);
  app.advance(1);
  const [, next] = app.sockets;
  next.open();
  assert.deepEqual(next.sent, ws.sent.slice(0, 1));
  assert.equal(app.gateway.send({ op: 'move' }), 0);
  ws.receive(state('playing', { ack: 1 }));
  assert.equal(app.gateway.take(), '');
  next.receive(state('playing'));
  assert.equal(app.visible('panel'), false);
  assert.equal(app.gateway.send({ op: 'trim' }), 1);
  assert.equal(next.sent.at(-1).seq, 1);
  app.visibility(true);
  app.advance(30_000);
  assert.equal(app.sockets.length, 2);
  app.visibility(false);
  const ping = next.sent.at(-1);
  assert.equal(ping.type, 'ping');
  assert.equal(app.gateway.send({ op: 'trim' }), 0);
  next.receive({ type: 'pong', nonce: ping.nonce + 1 });
  assert.equal(app.gateway.send({ op: 'trim' }), 0);
  next.receive({ type: 'pong', nonce: ping.nonce });
  assert.equal(app.gateway.send({ op: 'trim' }), 2);
  app.advance(10_000); // A later silent half-open socket gives way to another dial.
  assert.equal(app.visible('panel'), true);
  app.advance(500);
  assert.equal(app.sockets.length, 3);
});

test('background snapshots coalesce without losing ack, error, phase, or rematch transitions', () => {
  const { app, ws } = guest();
  ws.receive(state('playing'));
  app.drain();
  app.visibility(true);
  const burst = (phase, first, extra = {}) => {
    let latest;
    for (let i = 0; i < 2000; i++) {
      latest = state(phase, { view: { now: first + i }, ...extra });
      if (phase === 'reconnecting') latest.remainingMs = 2000 - i;
      ws.receive(latest);
    }
    return { ...latest, blocked: true };
  };
  const beforeAck = burst('playing', 4000);
  const afterAck = burst('playing', 6000, { ack: 1 });
  const error = { type: 'error', message: 'Illegal move.' };
  ws.receive(error);
  const afterError = burst('playing', 8000, { ack: 1 });
  const vote = burst('playing', 10_000, { ack: 1, pauseBy: 'Black' });
  const disconnected = { ack: 1, connected: flags(true, false) };
  const reconnecting = burst('reconnecting', 12_000, disconnected);
  const forfeited = { ...disconnected, forfeit: 'Black' };
  const finished = burst('finished', 14_000, forfeited);
  assert.equal(app.el('status').textContent, 'White · Black disconnected');
  const rematch = burst('finished', 16_000, { ...forfeited, rematch: flags(true) });
  assert.equal(app.el('status').textContent, 'White · Rematch offered');
  const nextRound = burst('playing', 0, { round: 2, ack: 1 });
  app.visibility(false);
  ws.receive({ type: 'pong', nonce: ws.sent.at(-1).nonce });
  assert.deepEqual(app.drain(), [
    { type: 'block', blocked: true }, beforeAck, afterAck, error, afterError, vote,
    reconnecting, finished, rematch, nextRound, { type: 'block', blocked: false },
  ]);
});

test('a hidden disconnect separates pending snapshots even with the same phase and ack', () => {
  const { app, ws } = guest();
  ws.receive(state('playing'));
  app.drain();
  app.visibility(true);
  const lastOld = state('playing', { view: { now: 9999 } });
  for (let now = 8000; now <= 9999; now++) ws.receive(state('playing', { view: { now } }));
  ws.close();
  app.visibility(false);
  const [, next] = app.sockets;
  next.open();
  app.visibility(true);
  for (let now = 10_000; now <= 11_999; now++) next.receive(state('playing', { view: { now } }));
  ws.receive(state('playing', { view: { now: 99_999 } }));
  app.visibility(false);
  next.receive({ type: 'pong', nonce: next.sent.at(-1).nonce });
  const pending = app.drain();
  assert.equal(pending.length, 4);
  assert.deepEqual(pending, [
    { type: 'block', blocked: true }, { ...lastOld, blocked: true },
    { ...state('playing', { view: { now: 11_999 } }), blocked: true }, { type: 'block', blocked: false },
  ]);
});

test('snapshots coalesce when the foreground board fails to load', () => {
  const app = web({ url: invite, stageReady: false });
  app.click('join');
  const [ws] = app.sockets;
  ws.open();
  app.stage.dataset.state = 'error';
  for (let now = 1; now <= 4000; now++) ws.receive(state('playing', { view: { now } }));
  const pending = app.drain();
  assert.equal(pending.length, 3);
  assert.deepEqual(pending, [
    { type: 'block', blocked: true }, { type: 'block', blocked: false },
    { ...state('playing', { view: { now: 4000 } }), blocked: false },
  ]);
});

test('an undrained inbox is bounded and retains the latest snapshot during an error flood', () => {
  const { app, ws } = guest();
  ws.receive(state('playing'));
  app.drain();
  const error = { type: 'error', message: 'Illegal move.' };
  ws.receive(error);
  for (let now = 3101; now <= 7100; now++) ws.receive(state('playing', { view: { now } }));
  const backlog = app.drain();
  assert.ok(backlog.length <= 64);
  assert.deepEqual(backlog[0], error);
  assert.deepEqual(backlog.at(-1), { ...state('playing', { view: { now: 7100 } }), blocked: false });
  assert.ok(backlog.slice(1).every((s, i, snapshots) => !i || s.view.now > snapshots[i - 1].view.now));

  const reconnecting = state('reconnecting', { connected: flags(true, false), remainingMs: 1800 });
  ws.receive(reconnecting);
  const finished = state('finished', { connected: flags(true, false), forfeit: 'Black' });
  ws.receive(finished);
  for (let i = 0; i < 4000; i++) ws.receive({ type: 'error', message: `Error ${i}` });
  const afterFinish = app.drain();
  assert.ok(afterFinish.length <= 64);
  assert.deepEqual(afterFinish.slice(0, 4), [
    { type: 'block', blocked: true }, { ...reconnecting, blocked: true },
    { type: 'block', blocked: false }, { ...finished, blocked: false },
  ]);
  assert.deepEqual(afterFinish.at(-1), { type: 'error', message: 'Error 3999' });
});

test('hard overflow of distinct transitions keeps the reset, input gate, notice, and newest snapshot', () => {
  const { app, ws } = guest();
  ws.receive(state('playing'));
  app.drain();
  app.gateway.control('leave');
  app.click('confirm');
  app.location.hash = `join=${room}`;
  app.win.dispatchEvent(new Event('hashchange'));
  app.click('join');
  const [, next] = app.sockets;
  next.open();
  next.receive(state('playing'));
  const error = { type: 'error', message: 'Illegal move.' };
  next.receive(error);
  for (let ack = 1; ack <= 4000; ack++) next.receive(state('playing', { ack }));
  const pending = app.drain();
  assert.ok(pending.length <= 64);
  assert.deepEqual(pending.slice(0, 4), [
    { type: 'offline' }, { type: 'block', blocked: true }, { type: 'block', blocked: false }, error,
  ]);
  assert.deepEqual(pending.at(-1), { ...state('playing', { ack: 4000 }), blocked: false });
});

test('pauses and disconnects block, but terminal states always uncover the board', () => {
  const { app, ws } = guest();
  ws.receive(state('playing'));
  ws.receive(state('reconnecting', { connected: flags(true, false), remainingMs: 1800 }));
  assert.equal(app.visible('panel'), true);
  assert.match(app.el('detail').textContent, /2 seconds/);
  app.advance(1000);
  assert.match(app.el('detail').textContent, /1 second/);
  ws.receive(state('finished', { connected: flags(true, false), forfeit: 'Black' }));
  assert.equal(app.visible('panel'), false);
  ws.receive({ type: 'error', message: 'Room expired.', fatal: true });
  assert.equal(app.visible('panel'), false);
  app.advance(60_000);
  assert.equal(app.sockets.length, 1);
  app.click();
  assert.match(app.el('detail').textContent, /expired/);
});

test('focus may wait for a loaded board or foreground tab, without stealing later focus', () => {
  const app = web({ url: invite, stageReady: false });
  app.click('join');
  const [ws] = app.sockets;
  ws.open();
  app.visibility(true);
  ws.receive(state('playing'));
  assert.notEqual(app.doc.activeElement, app.canvas);
  app.boardReady();
  app.visibility(false);
  assert.equal(app.doc.activeElement, app.canvas);
  const other = web({ url: invite, stageReady: false });
  other.click('join');
  other.sockets[0].open();
  other.sockets[0].receive(state('playing'));
  other.focusElsewhere();
  other.boardReady();
  assert.equal(other.doc.activeElement.id, 'fullscreen');
});

test('fatal errors do not retry and seats cannot leak into game error notices', () => {
  const { app, ws } = guest();
  ws.receive(state('playing'));
  app.drain();
  ws.receive({ type: 'error', message: `Rejected: ${ws.savedAtDial}`, fatal: false });
  assert.deepEqual(app.drain(), [{ type: 'error', message: 'Rejected: [redacted]' }]);
  ws.receive({ type: 'error', message: 'This seat was opened in another connection.', fatal: true });
  assert.equal(app.visible('panel'), true);
  assert.equal(app.gateway.send({ op: 'move' }), 0);
  app.advance(60_000);
  assert.equal(app.sockets.length, 1);
});
