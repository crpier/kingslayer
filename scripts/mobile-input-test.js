// Real browser touch events and rendered pixels, never game-state hooks or keyboard shortcuts.
import { frames } from './rendered-frames.mjs';

export async function auditMobile(page, output, url) {
  const errors = [];
  page.on('pageerror', error => errors.push(String(error)));
  page.on('console', message => { if (message.type() === 'error') errors.push(message.text()); });
  await page.goto(url);
  const canvas = page.locator('#canvas');
  const fullscreen = page.locator('#fullscreen');
  const capture = async name => { await page.waitForTimeout(120); return canvas.screenshot({ path: `${output}/${name}.png`, scale: 'css' }); };
  const tap = async (x, y) => { const box = await canvas.boundingBox(); await page.touchscreen.tap(box.x + x, box.y + y); await page.waitForTimeout(50); };
  const geometry = async () => {
    const box = await canvas.boundingBox();
    const wide = box.width >= 500 && box.width > box.height;
    const board = wide ? { x: 8, y: 8, width: box.width - 264, height: box.height - 16 }
      : { x: 8, y: 64, width: box.width - 16, height: box.height - 176 };
    return { box, wide, board };
  };
  const tilePoint = ({ board }, q, r, flip = false, edge = false) => {
    const radius = Math.min(board.width / 17, board.height / (11 * Math.sqrt(3)));
    const sign = flip ? -1 : 1;
    return [board.x + board.width / 2 + sign * 1.5 * q * radius + (edge ? radius * 0.75 : 0),
      board.y + board.height / 2 + sign * Math.sqrt(3) * (r + q / 2) * radius];
  };
  const point = async (...args) => tilePoint(await geometry(), ...args);
  const tile = async (...args) => tap(...await point(...args));
  const primaryPoint = (index, { box, wide }) => {
    const x = wide ? box.width - 248 : 8;
    const width = wide ? 232 : box.width - 16;
    const bw = (width - 12) / 3;
    return [x + index * (bw + 6) + bw / 2, box.height - 32];
  };
  const primary = async index => tap(...primaryPoint(index, await geometry()));
  const touch = (session, type, touchPoints = []) => session.send('Input.dispatchTouchEvent', { type, touchPoints });
  // Queue public touch events without waiting a browser round trip for each tap.
  // Software rendering can make those round trips slower than a pawn's travel time.
  const cdp = await page.context().newCDPSession(page);
  const fingerAt = (box, [x, y]) => ({ x: box.x + x, y: box.y + y, id: 1 });
  const tapEvents = (box, points) => points.flatMap(point => [
    touch(cdp, 'touchStart', [fingerAt(box, point)]),
    touch(cdp, 'touchEnd'),
  ]);
  const fastTaps = (box, points) => Promise.all(tapEvents(box, points));
  const afterFrame = () => page.evaluate(() => new Promise(resolve => {
    requestAnimationFrame(() => requestAnimationFrame(() => resolve()));
  }));
  const menu = async index => { const { box } = await geometry(); const bw = (box.width - 60) / 3; await tap(24 + index % 3 * (bw + 6) + bw / 2, 92 + Math.floor(index / 3) * 56); };
  const footer = async (index, count, lift = 0) => { const { box } = await geometry(); const bw = (box.width - (count === 4 ? 66 : 54)) / count; await tap(24 + index * (bw + 6) + bw / 2, box.height - (count === 4 ? 46 : 48) - lift); };
  await page.locator('#stage[data-state="ready"]').waitFor({ state: 'attached' });
  await page.locator('#online-offline').tap();
  // The focus hint must not move Online out from under the releasing finger.
  await page.locator('#canvas:focus').waitFor();
  await page.locator('#online').tap();
  await page.locator('#online-panel[data-screen="start"] #online-close').tap();
  await page.locator('#canvas:focus').waitFor();
  // Restore the unfocused start immediately, so the first board tap only
  // restores focus, and the opening countdown is still locked in the capture.
  await fullscreen.focus();
  if (!await fullscreen.evaluate(element => document.activeElement === element)) throw new Error('Fullscreen control did not take initial focus');
  await afterFrame();
  await page.waitForFunction(() => document.getElementById('status').textContent === 'Tap the board to play');
  await capture('unfocused');
  await tap(5, 5); await capture('opening');
  await page.waitForTimeout(3200); await capture('ready');
  const dimensions = await canvas.evaluate(element => ({ css: [element.clientWidth, element.clientHeight], backing: [element.width, element.height], density: window.devicePixelRatio }));
  if (dimensions.backing.some((value, index) => value !== Math.round(dimensions.css[index] * dimensions.density))) throw new Error('Mobile backing resolution mismatch');
  if (await page.evaluate(() => document.documentElement.scrollWidth > window.innerWidth || document.documentElement.scrollHeight > window.innerHeight)) throw new Error('Mobile page overflows the viewport');
  // The starting king is surrounded: available power does not make a blocked piece ready.
  await tile(0, 5); await capture('blocked');
  // Full-hex stationary selection, outside the smaller piece-art picking radius.
  await tile(0, 4, false, true); await capture('selected');
  const finger = fingerAt(await canvas.boundingBox(), await point(0, 3));
  await touch(cdp, 'touchStart', [finger]);
  await touch(cdp, 'touchMove', [{ ...finger, x: finger.x + 40 }]);
  await touch(cdp, 'touchEnd'); await capture('drag-ignored');
  await touch(cdp, 'touchStart', [finger, { ...finger, x: finger.x + 40, id: 2 }]);
  await touch(cdp, 'touchEnd'); await capture('multitouch-ignored');
  await touch(cdp, 'touchStart', [finger]);
  await touch(cdp, 'touchCancel'); await capture('cancel-ignored');
  // Tap a legal destination once to refocus without issuing an order. The
  // second gesture must not submit on finger-down, only on its release.
  await fullscreen.focus();
  if (!await fullscreen.evaluate(element => document.activeElement === element)) throw new Error('Fullscreen control did not take focus');
  await capture('refocus-before');
  await tile(0, 3);
  if (!await canvas.evaluate(element => document.activeElement === element)) throw new Error('Tap did not restore canvas focus');
  await capture('refocus-tap');
  const readyGeometry = await geometry();
  await touch(cdp, 'touchStart', [finger]); await capture('touch-start');
  await Promise.all([touch(cdp, 'touchEnd'), ...tapEvents(readyGeometry.box, [primaryPoint(0, readyGeometry)])]);
  const pausedBefore = await capture('paused-before'); await page.waitForTimeout(500);
  if (!pausedBefore.equals(await capture('paused-after'))) throw new Error('Mobile manual pause changed the canvas');
  // The thumb controls have a 6px gap. Start 2px inside Resume and end 2px
  // inside CPU: Easy: too short to count as a drag, but not the same target.
  const [resumeX, thumbY] = primaryPoint(0, readyGeometry);
  const [quickX] = primaryPoint(1, readyGeometry);
  const boundary = (resumeX + quickX) / 2;
  const from = fingerAt(readyGeometry.box, [boundary - 5, thumbY]);
  const to = fingerAt(readyGeometry.box, [boundary + 5, thumbY]);
  // Observe the actual browser event before the canvas consumes it. This
  // makes the test fail if emulation swallows the motion or release.
  const endpoints = await page.evaluateHandle(() => {
    const xs = [];
    for (const type of ['touchstart', 'touchend']) {
      window.addEventListener(type, event => xs.push(event.changedTouches[0].clientX), { capture: true, once: true });
    }
    return xs;
  });
  await touch(cdp, 'touchStart', [from]);
  await touch(cdp, 'touchMove', [to]);
  await touch(cdp, 'touchEnd');
  const xs = await endpoints.jsonValue();
  await endpoints.dispose();
  if (xs.length !== 2 || Math.abs(xs[0] - from.x) > 1 || Math.abs(xs[1] - to.x) > 1) {
    throw new Error(`Touch did not cross the thumb targets as intended: ${JSON.stringify(xs)}`);
  }
  await capture('cross-control-ignored');
  await primary(1); await capture('cpu-normal'); await primary(1); await capture('cpu-hard'); await primary(1); await capture('cpu-easy');
  await primary(0); await page.waitForTimeout(2600); await capture('bot-playing');
  await primary(2); await capture('menu'); await menu(3); await capture('rules-first');
  await footer(1, 4); await capture('rules-markers');
  await footer(1, 4); await capture('rules-power');
  await footer(1, 4); await capture('rules-collisions');
  for (let i = 0; i < 2; i++) await footer(1, 4);
  await capture('rules-last'); await footer(2, 4); await capture('movement-king');
  for (let i = 0; i < 5; i++) await footer(1, 4);
  await capture('movement-pawn'); await footer(3, 4);
  await menu(5); await capture('promotion'); await menu(0); await menu(2); await capture('flipped');
  await primary(2); await menu(4); await footer(0, 4); await capture('movement-pawn-flipped');
  await footer(3, 4); await menu(2);
  await primary(2); await menu(7); await capture('mode-confirm'); await footer(0, 2);
  await page.waitForTimeout(3200);
  const localGeometry = await geometry();
  const localPoint = (q, r) => tilePoint(localGeometry, q, r, true);
  // The side switch discards remaining taps in its frame. Wait for it to
  // apply before the Black burst, without waiting out White's 1.2s move.
  await fastTaps(localGeometry.box, [localPoint(0, 4), localPoint(0, 3), primaryPoint(1, localGeometry)]);
  await afterFrame();
  await fastTaps(localGeometry.box, [localPoint(0, -4), localPoint(0, -3), primaryPoint(0, localGeometry)]);
  await capture('local-orders');
  await primary(2); await menu(6); await capture('new-confirm'); await footer(1, 2); await menu(2); await capture('new-cancelled');
  // Preserve the paused orders while changing orientation, then exercise touch controls there.
  const original = page.viewportSize();
  await page.setViewportSize({ width: original.height, height: original.width });
  await page.waitForTimeout(250);
  if (original.width === 320) {
    await capture('rotation-too-small');
    await page.setViewportSize(original); await page.waitForTimeout(250);
  }
  await capture('rotated');
  await primary(2); await capture('rotated-menu'); await menu(8); await capture('resign-confirm'); await footer(0, 2);
  // Compare the settled result after its fade with Replay cancellation.
  await frames(page, 850);
  await capture('resigned');
  // A New confirmation opened from Controls must return there even after a result.
  await primary(2); await menu(3); await capture('terminal-new-confirm');
  await footer(1, 2); await capture('terminal-new-cancelled'); await menu(2);
  const replayAction = index => footer(index, 2, 56);
  await primary(0); await capture('replay-confirm');
  // Replay's original position must do nothing once the dialog is already open.
  await afterFrame(); await primary(0); await capture('replay-repeat-ignored');
  await replayAction(1); await capture('replay-cancelled');
  await primary(0); await replayAction(0); await capture('replay');
  await primary(2); await menu(7); await footer(0, 2);
  await page.waitForTimeout(3200);
  await tile(0, 4, true); await tile(0, 3, true);
  await fullscreen.focus();
  const blurBefore = await capture('focus-before'); await page.waitForTimeout(500);
  if (!blurBefore.equals(await capture('focus-after'))) throw new Error('Mobile focus loss changed the canvas');
  await fullscreen.tap();
  await page.waitForFunction(() => document.fullscreenElement === document.body && document.activeElement?.id === 'canvas');
  await capture('fullscreen');
  await page.evaluate(() => document.exitFullscreen()); await canvas.focus();
  await page.setViewportSize({ width: 280, height: 400 }); await page.waitForTimeout(200); await capture('too-small');
  await page.setViewportSize(original); await page.waitForTimeout(200); await capture('restored');
  // In a fresh local game no CPU arrival can replace the selected-piece help.
  // Move six pawns in parallel, try a seventh legal move, and pause in the same
  // batch so both the rejection and the next landing ETA remain visible.
  await primary(2); await menu(7); await footer(0, 2);
  await page.waitForTimeout(3200);
  await tile(0, 4, true); await capture('selected-help');
  const powerGeometry = await geometry();
  const powerPoint = (q, r) => tilePoint(powerGeometry, q, r, true);
  const lanes = [[-1, 4], [1, 3], [-2, 4], [2, 2], [-3, 4], [3, 1]];
  await fastTaps(powerGeometry.box, [
    powerPoint(0, 3), // The selected pawn moves first.
    ...lanes.flatMap(([q, r]) => [powerPoint(q, r), powerPoint(q, r - 1)]),
    primaryPoint(0, powerGeometry),
  ]);
  await capture('power-full');
  // Wait past two pawn legs so an incorrectly deferred order would have arrived.
  await primary(0); await page.waitForTimeout(3200); await capture('power-cleared'); await primary(2);
  // Inspect all six ledger rows, even on devices with a short landscape menu.
  if (powerGeometry.wide) {
    await page.setViewportSize({ width: original.height, height: original.width });
  }
  await capture('power-events');
  await cdp.detach();
  if (errors.length) throw new Error(errors.join('\n'));
  return { output, dimensions, errors, checks: 'countdown lock and preview guidance, touch selection, blocked-piece action, focus-only tap, release-only submission, fast taps, legal move, drag/multitouch/cancel and cross-control drift rejection, CPU reply/levels, pause, rules and marker pages, recent events, both pawn diagrams before/after flip, promotion, local orders for both sides, confirmations/cancel, orientation, Black resignation, terminal New cancellation to Controls, repeated Replay tap rejection, Replay cancellation to result and deliberate confirmation, focus pause, fullscreen, undersized pause, available power and selected cost, landing ETA, six pawn orders, seventh rejection and no queued arrival, high-DPI' };
}
