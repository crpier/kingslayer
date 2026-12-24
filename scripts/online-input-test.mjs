// Run against an already-running web app + Worker: node scripts/online-input-test.mjs
import assert from 'node:assert/strict';
import { mkdir, mkdtemp } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { chromium } from 'playwright';

const url = new URL(process.env.ONLINE_URL || 'http://127.0.0.1:8787/');
const endpoint = new URL('/api/online', url);
endpoint.protocol = url.protocol === 'https:' ? 'wss:' : 'ws:';
const timeout = 15_000;
const secrets = new Set();
const canvas = '#canvas';
const panel = '#online-panel';
const playing = s => s.phase === 'playing';
const countdown = s => playing(s) && s.view?.now < 3000;
const bothConnected = s => s.connected?.White && s.connected?.Black;
const at = (a, b) => a?.q === b.q && a?.r === b.r;
const piece = (s, id) => s.view?.units?.find(u => u.id === id);
const wonByResignation = winner => s => s.phase === 'finished' && s.view?.outcome?.Resigned === winner;

async function until(read, label) {
  const end = performance.now() + timeout;
  do {
    const result = await read();
    if (result !== undefined) return result;
    await delay(15);
  } while (performance.now() < end);
  throw new Error(`Timed out: ${label}`);
}

// Only use real WS traffic as the oracle. No bridge hooks, localStorage reads,
// synthetic server frames, or browser-side helpers that submit game orders.
function observe(page, side) {
  const frames = [];
  const sockets = [];
  let badWire;
  let pageErrors = 0;
  page.on('pageerror', () => { pageErrors++; }); // Raw exception text may contain secrets.
  page.on('websocket', ws => {
    const address = new URL(ws.url());
    if (address.pathname !== endpoint.pathname) return;
    const socket = { room: address.searchParams.get('room') };
    sockets.push(socket);
    if (address.origin !== endpoint.origin || [...address.searchParams.keys()].join() !== 'room' ||
      !/^[a-f0-9]{32}$/.test(socket.room) || address.username || address.password || address.hash) {
      badWire = 'unexpected online WebSocket URL';
    }
    function record(direction, publication) {
      try {
        const raw = publication.payload.toString();
        const body = JSON.parse(raw);
        if (direction === 'sent' && body.type === 'hello') {
          if (typeof body.token === 'string') secrets.add(body.token);
          if (body.v !== 1 || !/^[a-f0-9]{64}$/.test(body.token)) badWire = 'invalid hello';
        } else if ([...secrets].some(token => token && raw.toLowerCase().includes(token.toLowerCase()))) {
          badWire = 'seat secret sent outside hello';
        }
        if (direction === 'sent' && body.type === 'ping') socket.pendingPing = body.nonce;
        if (direction === 'received' && body.type === 'pong' && socket.pendingPing === body.nonce) {
          delete socket.pendingPing;
        }
        if (direction === 'received' && body.type === 'state') {
          if (body.side !== side || body.room !== socket.room || body.v !== 1) badWire = 'incorrect v1 seat state';
          if (body.phase !== 'lobby' && (!Number.isInteger(body.view?.now) || !Array.isArray(body.view?.units))) {
            badWire = 'state missing complete game view';
          }
          if (body.view?.units?.some(u => u.piece.side !== side && u.queued?.length !== 0)) {
            badWire = 'opponent queue leaked';
          }
        }
        frames.push({ direction, body, socket });
      } catch {
        badWire = 'unreadable online frame';
      }
    }
    ws.on('framesent', f => record('sent', f));
    ws.on('framereceived', f => record('received', f));
  });
  const healthy = () => {
    assert.ok(!badWire, `${side}: ${badWire}`);
    assert.ok(pageErrors === 0, `${side}: unhandled page error (${pageErrors})`);
  };
  function wait(direction, match, label, from = 0) {
    let next = from;
    return until(() => {
      healthy();
      while (next < frames.length) {
        const frame = frames[next++];
        if (frame.direction === direction && match(frame.body)) return frame;
      }
    }, `${side}: ${label}`);
  }
  return {
    sockets, healthy,
    mark: () => frames.length,
    find: (direction, match, from) => frames.slice(from).find(f => f.direction === direction && match(f.body))?.body,
    sent: (match, label, from) => wait('sent', match, label, from),
    state: async (match, label, from) => (await wait('received',
      body => body.type === 'state' && match(body), label, from)).body,
  };
}

// Two rAFs give the Wasm loop a chance to process input/snapshots before the
// next trusted event, including when software rendering slows the page down.
async function frame(page) {
  await page.evaluate(ms => new Promise((resolve, reject) => {
    const guard = setTimeout(() => reject(new Error('No rendered animation frame')), ms);
    requestAnimationFrame(() => requestAnimationFrame(() => { clearTimeout(guard); resolve(); }));
  }), timeout);
}

async function client(browser, side, touch, output) {
  const viewport = touch ? { width: 390, height: 844 } : { width: 1280, height: 940 };
  const context = await browser.newContext({ viewport, hasTouch: touch, isMobile: touch });
  const page = await context.newPage();
  page.setDefaultTimeout(timeout);
  const wire = observe(page, side);
  const button = name => page.locator(`#online${name ? `-${name}` : ''}`);
  const front = async () => {
    await page.bringToFront();
    await page.waitForFunction(() => !document.hidden && document.hasFocus());
    await frame(page);
    // Foregrounding can briefly block actions while the client verifies its
    // connection. Wait for the real heartbeat if one was sent on this switch.
    await until(() => {
      wire.healthy();
      if (wire.sockets.at(-1)?.pendingPing === undefined) return true;
    }, `${side}: foreground heartbeat`);
  };
  const activate = name => touch ? button(name).tap() : button(name).click();
  const click = async name => { await front(); await activate(name); };
  const control = async name => {
    await front();
    if (!await button(name).isVisible() && !await page.locator(panel).isVisible()) await activate();
    await activate(name);
  };
  const unblocked = async (mayRefocus = false) => {
    await front();
    await page.locator(panel).waitFor({ state: 'hidden' });
    await page.locator(canvas).waitFor({ state: 'visible' });
    // If the match started while this tab was in the background, the browser
    // may have restored focus to the strip instead. Click the empty margin.
    if (mayRefocus && !await page.locator('#canvas:focus').count()) {
      const box = await page.locator(canvas).boundingBox();
      assert.ok(box, `${side}: canvas bounds for focus`);
      if (touch) await page.touchscreen.tap(box.x + 5, box.y + 5);
      else await page.mouse.click(box.x + 5, box.y + 5);
    }
    await page.waitForFunction(() => document.activeElement?.id === 'canvas');
    await frame(page);
  };
  async function shot(stage) {
    await page.bringToFront();
    // Sanity-check the visible surface before saving it, without reading storage.
    wire.healthy();
    const safe = await page.evaluate(tokens => {
      const publicText = [location.href, document.body.innerText,
        ...[...document.querySelectorAll('input:not([type="hidden"])')].map(e => e.value)].join('\n').toLowerCase();
      return tokens.every(token => !token || !publicText.includes(token.toLowerCase()));
    }, [...secrets]);
    assert.ok(safe, `${side}: possible seat secret on screenshot surface`);
    await frame(page);
    const path = join(output, `${side.toLowerCase()}-${stage}.png`);
    await page.screenshot({ path, scale: 'css' });
    console.log(path);
  }
  function renderPoint(box, tile, badge = false) {
    // Desktop geometry from queue-input-test.mjs; portrait board from
    // mobile-input-test.js. Black uses the rotated board (own pieces below).
    const { width: w, height: h } = box;
    const r = Math.min((w - (touch ? 16 : 320)) / 17, (h - (touch ? 176 : 64)) / (11 * Math.sqrt(3)));
    const sign = side === 'Black' ? -1 : 1;
    return [box.x + w / 2 + sign * 1.5 * tile.q * r - (badge ? .46 * r : 0),
      box.y + (touch ? 64 + (h - 176) / 2 : h / 2) + sign * Math.sqrt(3) * (tile.r + tile.q / 2) * r + (badge ? .54 * r : 0)];
  }
  async function order(tiles, badge = false) {
    await front();
    const box = await page.locator(canvas).boundingBox();
    assert.ok(box, `${side}: game canvas is visible`);
    for (const tile of tiles) {
      const [x, y] = renderPoint(box, tile, badge);
      if (touch) await page.touchscreen.tap(x, y);
      else {
        const button = badge ? 'right' : 'left';
        await page.mouse.move(x, y);
        await page.mouse.down({ button });
        try { await frame(page); }
        finally { await page.mouse.up({ button }); }
      }
      await frame(page);
    }
  }
  return { page, wire, click, control, unblocked, shot, order, button };
}

async function command(client, op, id, label, from, expectedMove) {
  const { body } = await client.wire.sent(f => f.type === 'command' && f.command?.op === op, label, from);
  assert.ok(body.round === 1 && Number.isInteger(body.seq) && body.seq > 0, `${label}: v1 command envelope`);
  if (id !== undefined) assert.ok(body.command.id === id, `${label}: correct stable unit ID`);
  if (expectedMove) {
    const move = body.command.mv;
    assert.ok(at(move?.from, expectedMove[0]) && at(move?.to, expectedMove[1]) && move.promotion === null,
      `${label}: intended from, to and promotion`);
  }
  return body;
}

async function run(browser, output) {
  const white = await client(browser, 'White', false, output);
  const black = await client(browser, 'Black', true, output);
  const both = (match, label, marks = [0, 0]) => Promise.all([white, black].map((seat, i) => seat.wire.state(match, label, marks[i])));
  const marks = () => [white.wire.mark(), black.wire.mark()];
  await white.page.goto(url.href, { waitUntil: 'domcontentloaded' });
  await white.page.locator(panel).waitFor({ state: 'visible' });
  await white.button('offline').waitFor({ state: 'visible' });
  await white.click('create');
  const hostLobby = await white.wire.state(s => s.phase === 'lobby' && s.connected.White && !s.connected.Black, 'private host lobby');
  const hostHello = await white.wire.sent(f => f.type === 'hello', 'host hello');
  const inviteInput = white.button('invite');
  await inviteInput.waitFor({ state: 'visible' });
  const expectedInvite = new URL(`/#join=${hostLobby.room}`, url).href;
  const invite = await until(async () => {
    const value = await inviteInput.inputValue();
    if (value) return value;
  }, 'invite populated');
  assert.ok(invite === expectedInvite, 'Invite is same-origin and contains only the room in the join hash');
  assert.ok(new URL(white.page.url()).hash === new URL(invite).hash, 'Host refresh URL preserves the room hash');
  await white.shot('lobby');

  await black.page.goto(invite, { waitUntil: 'domcontentloaded' });
  await black.button('join').waitFor({ state: 'visible' });
  assert.ok(black.wire.sockets.length === 0, 'Invite landing must not claim Black before Join');
  await black.click('join');
  await both(s => s.phase === 'lobby' && bothConnected(s), 'both seats in lobby');
  const guestHello = await black.wire.sent(f => f.type === 'hello', 'guest hello');
  assert.ok(guestHello.body.token !== hostHello.body.token, 'Seats have independent secrets');
  await black.shot('lobby');
  await white.click('ready');
  await black.wire.state(s => s.phase === 'lobby' && s.ready.White && !s.ready.Black, 'one Ready vote');
  await black.click('ready');
  const opening = await both(s => countdown(s) && s.round === 1 && s.ready.White && s.ready.Black, 'round-one countdown');
  await black.shot('opening');
  await both(s => playing(s) && s.view.now >= 3000, 'countdown ended');
  await white.unblocked(true);
  await black.unblocked();

  const blackStart = { q: 0, r: -4 }, blackEnd = { q: 0, r: -3 };
  const rookStart = { q: -4, r: 5 }, rookLane = { q: -5, r: 5 }, rookEnd = { q: -5, r: 0 };
  const queuedEnd = { q: -5, r: 2 };
  const pawn = opening[1].view.units.find(u => u.piece.side === 'Black' && u.piece.kind === 'Pawn' && at(u.anchor, blackStart));
  const rook = opening[0].view.units.find(u => u.piece.side === 'White' && u.piece.kind === 'Rook' && at(u.anchor, rookStart));
  assert.ok(pawn && rook, 'Both views contain the intended starting units');
  let [w, b] = marks();
  await black.order([blackStart, blackEnd]);
  await command(black, 'move', pawn.id, 'Black portrait touch move', b, [blackStart, blackEnd]);
  await white.order([rookStart, rookLane]);
  await command(white, 'move', rook.id, 'White mouse move', w, [rookStart, rookLane]);
  const positioned = s => at(piece(s, rook.id)?.anchor, rookLane) && at(piece(s, pawn.id)?.anchor, blackEnd);
  await both(positioned, 'both initial moves observed by both seats', [w, b]);
  await white.shot('play');
  await black.shot('play');

  // Use the six-second flank route rather than racing a pawn's 1.2 s leg.
  // The chosen queue destination is on the return route and has a visible badge.
  [w, b] = marks();
  await white.order([rookEnd]); // The previously moved rook is still selected.
  const long = await command(white, 'move', rook.id, 'White long move', w, [rookLane, rookEnd]);
  await white.wire.state(s => s.ack === long.seq, 'long move acknowledged', w);
  await frame(white.page);
  await white.order([queuedEnd]);
  const queued = await command(white, 'queue', rook.id, 'White queue from canvas', w, [rookEnd, queuedEnd]);
  const ownerView = await white.wire.state(s => s.ack === queued.seq && piece(s, rook.id)?.queued.length === 1 &&
    at(piece(s, rook.id).queued[0].to, queuedEnd), 'owner sees queued leg', w);
  await black.wire.state(s => s.view.now >= ownerView.view.now && piece(s, rook.id)?.queued.length === 0,
    'Black sees contemporaneous view without White queued leg', b);
  await white.shot('queued');
  await white.order([queuedEnd], true);
  const trim = await command(white, 'trim', rook.id, 'right-click queue badge', w);
  assert.ok(trim.command.from === 0 && trim.command.expected?.length === 1 &&
    at(trim.command.expected[0].to, queuedEnd), 'Trim sends zero-based suffix and expected queue');
  await white.wire.state(s => s.ack === trim.seq && piece(s, rook.id)?.queued.length === 0, 'trim applied', w);
  const settled = s => at(piece(s, rook.id)?.anchor, rookEnd) && at(piece(s, pawn.id)?.anchor, blackEnd);
  await both(settled, 'trimmed route lands on the same board for both seats', [w, b]);

  let after = marks();
  await white.control('pause');
  await both(s => playing(s) && s.pauseBy === 'White', 'White pause proposal is not yet a pause', after);
  await white.click('close'); // Dismiss White's manually opened Match panel.
  await black.control('pause');
  const paused = await both(s => s.phase === 'paused', 'Black accepts pause', after);
  assert.ok(paused[0].view.now === paused[1].view.now, 'Both seats receive the same frozen game clock');
  await black.shot('paused');
  after = marks();
  await white.control('resume');
  await both(s => playing(s) && s.pauseBy === null && settled(s), 'White resumes for both seats', after);
  await white.unblocked();
  if (await black.button('close').isVisible()) await black.click('close');

  after = marks();
  await black.page.bringToFront();
  await black.page.reload({ waitUntil: 'domcontentloaded' });
  const rehello = await black.wire.sent(f => f.type === 'hello', 'automatic Black reconnect hello', after[1]);
  assert.ok(rehello.socket !== guestHello.socket && rehello.body.token === guestHello.body.token,
    'Reload opened a fresh socket and reused the saved Black identity');
  assert.ok(!black.wire.find('sent', f => f.type === 'leave', after[1]), 'Reload does not explicitly leave');
  const liveBoard = s => playing(s) && bothConnected(s) && settled(s);
  const resumed = await black.wire.state(liveBoard, 'reload preserves the seat and board', after[1]);
  assert.ok(resumed.round === 1 && resumed.ack === 0, 'Reconnected socket starts with a fresh ack');
  await white.wire.state(s => liveBoard(s) && s.view.now >= resumed.view.now, 'White sees the board after reload', after[0]);
  // The new hello may replace the old socket before the close is processed;
  // the protocol test forces a full disconnect independently of this race.
  const waiting = white.wire.find('received', f => f.type === 'state' && f.phase === 'reconnecting', after[0]);
  if (waiting) assert.ok(!waiting.connected.Black && waiting.remainingMs > 0 && waiting.remainingMs <= 30_000,
    'Observed disconnect has a bounded grace period');
  await black.unblocked(true);

  after = marks();
  await black.control('resign');
  await black.button('confirm').waitFor({ state: 'visible' });
  const resignConfirm = black.wire.mark();
  await black.click('confirm');
  await command(black, 'resign', undefined, 'confirmed DOM resignation', resignConfirm);
  await both(wonByResignation('White'), 'both seats see White win when Black resigns', after);
  for (const seat of [white, black]) {
    await seat.page.locator(panel).waitFor({ state: 'hidden' });
    await seat.shot('result');
  }

  after = marks();
  await white.control('rematch');
  await both(s => s.phase === 'finished' && s.rematch.White && !s.rematch.Black, 'one rematch vote is pending', after);
  await black.control('rematch');
  await both(s => s.round === 2 && countdown(s) && !s.rematch.White && !s.rematch.Black &&
    at(piece(s, rook.id)?.anchor, rookStart) && at(piece(s, pawn.id)?.anchor, blackStart), 'fresh board and countdown in round two', after);
  await black.shot('rematch');

  after = marks();
  await white.control('leave');
  await white.button('confirm').waitFor({ state: 'visible' });
  const leaveConfirm = white.wire.mark();
  await white.click('confirm');
  await white.wire.sent(f => f.type === 'leave', 'confirmed leave message', leaveConfirm);
  await black.wire.state(s => s.round === 2 && wonByResignation('Black')(s), 'Black sees a resignation win when White leaves', after[1]);
  await white.page.waitForFunction(() => !location.hash);
  await white.page.locator(panel).waitFor({ state: 'visible' });
  await white.button('offline').waitFor({ state: 'visible' });
  await white.button('create').waitFor({ state: 'visible' });
  white.wire.healthy();
  black.wire.healthy();
}

let browser;
let output;
try {
  const base = resolve('artifacts/ux/online');
  await mkdir(base, { recursive: true });
  output = await mkdtemp(join(base, 'run-'));
  console.log(`Online input captures: ${output}`);
  browser = await chromium.launch({
    headless: true, executablePath: process.env.WEB_CHROMIUM || undefined,
    args: ['--disable-renderer-backgrounding',
      '--disable-background-timer-throttling'],
  });
  await run(browser, output);
  console.log('Online input passed: desktop White and portrait Black, live canvas orders, private queue/trim, pause, reload, resignation, rematch, leave');
} catch (error) {
  let message = String(error.message);
  for (const token of secrets) {
    if (token) message = message.replaceAll(token, '[redacted]');
  }
  console.error(`Online input failed: ${message.replace(/[a-f0-9]{64}/gi, '[redacted]')}`);
  process.exitCode = 1;
} finally {
  await browser?.close();
}
