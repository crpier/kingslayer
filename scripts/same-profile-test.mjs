// Run against an already-running web app + Worker: node scripts/same-profile-test.mjs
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
const dialog = page => page.locator('#online-panel[open]');
const button = (page, name) => page.locator(`#online-${name}`);
const board = page => page.locator('#canvas');
const readyStage = page => page.locator('#stage[data-state="ready"]').waitFor({ state: 'attached' });
const bothConnected = state => state.connected?.White && state.connected?.Black;
const live = state => state.phase === 'playing' && state.round === 1 && bothConnected(state) && state.view?.now >= 3000;

async function until(read, label) {
  const end = performance.now() + timeout;
  do {
    const result = read();
    if (result) return result;
    await delay(20);
  } while (performance.now() < end);
  throw new Error(`Timed out: ${label}`);
}

// Observe the real sockets before navigating. Store credentials only in memory
// and keep assertions boolean so failures cannot print the compared tokens.
function observe(page, label, side) {
  page.setDefaultTimeout(timeout);
  const sockets = [];
  let badWire = false, pageErrors = 0;
  page.on('pageerror', () => { pageErrors++; });
  page.on('websocket', ws => {
    const socket = { states: [], errors: [], closed: false, left: false };
    sockets.push(socket);
    try {
      const address = new URL(ws.url());
      socket.room = address.searchParams.get('room');
      if (`${address.origin}${address.pathname}` !== endpoint.href || address.username || address.password ||
          address.hash || [...address.searchParams.keys()].join() !== 'room' || !/^[a-f0-9]{32}$/.test(socket.room)) badWire = true;
    } catch { badWire = true; }
    function record(frame, sent) {
      try {
        const body = JSON.parse(frame.payload.toString());
        if (sent && body.type === 'hello') {
          if (typeof body.token === 'string') secrets.add(body.token);
          if (socket.token || body.v !== 1 || typeof body.token !== 'string' || !/^[a-f0-9]{64}$/.test(body.token)) badWire = true;
          socket.token = body.token;
        } else if (sent && body.type === 'leave') socket.left = true;
        else if (!sent && body.type === 'error') socket.errors.push(body);
        else if (!sent && body.type === 'state') {
          if (body.v !== 1 || body.room !== socket.room || body.side !== side) badWire = true;
          socket.states.push(body);
        }
      } catch { badWire = true; }
    }
    ws.on('framesent', f => record(f, true));
    ws.on('framereceived', f => record(f, false));
    ws.on('close', () => { socket.closed = true; });
  });
  const healthy = () => {
    assert.ok(!badWire, `${label}: unexpected socket, hello, or seat state`);
    assert.ok(pageErrors === 0, `${label}: unhandled page error`);
  };
  const wait = (read, description) => until(() => { healthy(); return read(); }, `${label}: ${description}`);
  return {
    page, label, sockets, healthy, wait,
    hello: index => wait(() => sockets[index]?.token && sockets[index], 'online hello'),
    state: (socket, predicate, from = 0) => wait(() => socket.states.slice(from).find(predicate), 'expected room state'),
  };
}

async function front(page) {
  await page.bringToFront();
  await page.waitForFunction(() => !document.hidden && document.hasFocus());
}

async function shot(page, output, name) {
  const publicSurface = await page.evaluate(() => [location.href, document.documentElement.outerHTML,
    ...Array.from(document.querySelectorAll('input, textarea'), element => element.value)].join('\n').toLowerCase());
  assert.ok([...secrets].every(token => !token || !publicSurface.includes(token.toLowerCase())),
    'A seat credential is present in the URL or DOM');
  await page.screenshot({ path: join(output, `${name}.png`), scale: 'css' });
}

async function chooser(client) {
  const { page, label, sockets } = client;
  await dialog(page).waitFor({ state: 'visible' });
  await button(page, 'offline').waitFor({ state: 'visible' });
  await button(page, 'create').waitFor({ state: 'visible' });
  await readyStage(page);
  await board(page).waitFor({ state: 'hidden' });
  const fits = await page.evaluate(() => ['offline', 'create'].every(mode => {
    const choice = document.getElementById(`online-${mode}`);
    const { left, top, right, bottom } = choice.getBoundingClientRect();
    return !choice.disabled && left >= 0 && top >= 0 && right <= innerWidth && bottom <= innerHeight;
  }));
  assert.ok(fits, `${label}: both choices are actionable together in the viewport`);
  assert.ok(!new URL(page.url()).hash, `${label}: chooser has no invite hash`);
  assert.ok(sockets.length === 0, `${label}: chooser hasn't connected`);
  client.healthy();
}

async function captureChooser(client, output, name) {
  await client.page.goto(url.href, { waitUntil: 'domcontentloaded' });
  await chooser(client);
  await shot(client.page, output, `${name}-chooser`);
  await client.page.keyboard.press('Escape');
  await delay(3250); // Longer than the opening countdown; Escape must not start a match.
  await chooser(client);
  await shot(client.page, output, `${name}-chooser-after-3s`);
}

async function captureMobile(browser, output) {
  for (const [orientation, viewport] of [
    ['portrait', { width: 390, height: 844 }],
    ['landscape', { width: 844, height: 390 }],
  ]) {
    const emulation = await browser.newContext({ viewport, hasTouch: true, isMobile: true, deviceScaleFactor: 2 });
    try {
      await captureChooser(observe(await emulation.newPage(), orientation), output, `mobile-${orientation}`);
    } finally { await emulation.close(); }
  }
}

async function openFrom(opener, label, side) {
  await front(opener);
  // Chromium clones the opener's sessionStorage into this new tab. Keep the
  // opener and start in about:blank so we can observe the first invite request.
  const [page] = await Promise.all([
    opener.waitForEvent('popup'),
    opener.evaluate(() => { window.open('about:blank', '_blank'); }),
  ]);
  assert.ok(page.context() === opener.context(), `${label}: same browser context`);
  return observe(page, label, side);
}

async function inviteLanding(client, invite, navigation, output, capture) {
  const { page, label, sockets } = client;
  await front(page);
  if (navigation === 'reload') await page.reload({ waitUntil: 'domcontentloaded' });
  else await page.goto(invite, { waitUntil: 'domcontentloaded' });
  await dialog(page).waitFor({ state: 'visible' });
  const join = button(page, 'join');
  await join.waitFor({ state: 'visible' });
  assert.ok(/^Join as Black$/i.test((await join.innerText()).trim()) && await join.isEnabled(), `${label}: explicit Black join`);
  assert.ok(await page.evaluate(type => window.opener !== null && performance.getEntriesByType('navigation')[0]?.type === type,
    navigation), `${label}: expected navigation type and retained opener`);
  await readyStage(page);
  await board(page).waitFor({ state: 'hidden' });
  if (capture) await shot(page, output, capture);
  // Allow a delayed auto-connection to surface, then recheck the prompt.
  await delay(650);
  client.healthy();
  assert.ok(page.url() === invite && await join.isVisible() && sockets.length === 0,
    `${label}: ${navigation} must stay on the invitation without opening a socket`);
}

function intact(client, socket, count) {
  client.healthy();
  assert.ok(client.sockets.length === count && client.sockets.at(-1) === socket &&
    !socket.closed && !socket.left && !socket.errors.some(error => error.fatal), `${client.label}: original seat connection still live`);
}

async function playingShot(client, output, name) {
  await front(client.page);
  await dialog(client.page).waitFor({ state: 'hidden' });
  await board(client.page).waitFor({ state: 'visible' });
  await readyStage(client.page);
  await shot(client.page, output, name);
}

async function reloadSeat(client, oldSocket, peer, peerSocket, invite, output) {
  const { page, label } = client;
  const peerMark = peerSocket.states.length;
  const before = oldSocket.states.at(-1).view.now;
  await front(page);
  await page.reload({ waitUntil: 'domcontentloaded' });
  const fresh = await client.hello(1);
  assert.ok(fresh !== oldSocket && fresh.token === oldSocket.token && fresh.room === oldSocket.room,
    `${label}: reload reconnects to its own seat on a new socket`);
  assert.ok(!oldSocket.left && page.url() === invite, `${label}: reload neither leaves nor changes the invitation URL`);
  await Promise.all([
    client.state(fresh, s => live(s) && s.view.now >= before),
    peer.state(peerSocket, s => live(s) && s.view.now >= before, peerMark),
  ]);
  await playingShot(client, output, `${label}-playing-reloaded`);
  intact(client, fresh, 2);
  return fresh;
}

async function run(browser, output) {
  await captureMobile(browser, output);
  const context = await browser.newContext({ viewport: { width: 1280, height: 940 } });
  try {
    const white = observe(await context.newPage(), 'white', 'White');
    await captureChooser(white, output, 'desktop');
    await button(white.page, 'create').click();
    const host = await white.hello(0);
    const lobby = await white.state(host, s => s.phase === 'lobby' && s.connected.White && !s.connected.Black);
    const link = button(white.page, 'invite');
    await link.waitFor({ state: 'visible' });
    await button(white.page, 'copy').waitFor({ state: 'visible' });
    await button(white.page, 'ready').waitFor({ state: 'visible' });
    const invite = await link.inputValue();
    assert.ok(invite === new URL(`/#join=${lobby.room}`, url).href && white.page.url() === invite,
      'Only the room ID appears in the invitation and address');
    await shot(white.page, output, 'white-lobby');

    const black = await openFrom(white.page, 'black', 'Black');
    await inviteLanding(black, invite, 'navigate', output, 'black-invite');
    await inviteLanding(black, invite, 'reload', output, 'black-invite-reloaded-before-join');
    intact(white, host, 1);
    await button(black.page, 'join').click();
    const guest = await black.hello(0);
    assert.ok(host.token !== guest.token, 'Same-profile White and Black use different actual credentials');
    const joined = s => s.phase === 'lobby' && bothConnected(s);
    await Promise.all([white.state(host, joined), black.state(guest, joined)]);
    await button(black.page, 'ready').waitFor({ state: 'visible' });
    await shot(black.page, output, 'black-lobby');
    intact(white, host, 1);

    await front(white.page);
    await button(white.page, 'ready').click();
    await black.state(guest, s => joined(s) && s.ready.White && !s.ready.Black);
    await front(black.page);
    await button(black.page, 'ready').click();
    await Promise.all([white.state(host, live), black.state(guest, live)]);
    await playingShot(white, output, 'white-playing');
    await playingShot(black, output, 'black-playing');

    // A third tab opened from Black inherits its origin and storage too, but
    // cannot take either seat or overwrite the credentials used below.
    const extra = await openFrom(black.page, 'third tab');
    await inviteLanding(extra, invite, 'navigate', output);
    await button(extra.page, 'join').click();
    const rejected = await extra.hello(0);
    assert.ok(rejected.token !== host.token && rejected.token !== guest.token,
      'The third tab sends neither occupied seat credential');
    await extra.wait(() => rejected.errors.some(error => error.fatal && /both seats are already claimed/i.test(error.message)),
      'room rejects an additional seat');
    await extra.wait(() => rejected.closed, 'rejected socket closes');
    await extra.page.waitForFunction(() => /both seats are already claimed/i.test(document.querySelector('#online-detail')?.textContent));
    await shot(extra.page, output, 'third-tab-rejected');
    await Promise.all([white.state(host, live, host.states.length), black.state(guest, live, guest.states.length)]);
    intact(white, host, 1);
    intact(black, guest, 1);
    extra.healthy();
    assert.ok(extra.sockets.length === 1 && rejected.states.length === 0, 'Third tab never saw an authenticated seat state');

    const restoredWhite = await reloadSeat(white, host, black, guest, invite, output);
    intact(black, guest, 1);
    await reloadSeat(black, guest, white, restoredWhite, invite, output);
    intact(white, restoredWhite, 2);
  } finally { await context.close(); }
}

let browser;
try {
  const base = resolve('artifacts/ux/tabs');
  await mkdir(base, { recursive: true });
  const output = await mkdtemp(join(base, 'run-'));
  console.log(`Same-profile evidence: ${output}`);
  browser = await chromium.launch({
    headless: true, executablePath: process.env.WEB_CHROMIUM || undefined,
    args: ['--disable-renderer-backgrounding',
      '--disable-background-timer-throttling'],
  });
  await run(browser, output);
  console.log('Same-profile input passed: chooser stays idle, invites require Join even after a pre-Join reload, both seats survive their own reload, and a third tab is rejected');
} catch (error) {
  let message = String(error.message);
  for (const token of secrets) {
    if (token) message = message.replaceAll(token, '[redacted]');
  }
  console.error(`Same-profile input failed: ${message.replace(/[a-f0-9]{64}/gi, '[redacted]')}`);
  process.exitCode = 1;
} finally { await browser?.close(); }
