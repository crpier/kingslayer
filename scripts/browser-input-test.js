import { frames } from './rendered-frames.mjs';

// Run this function against the locally served game with Playwright (scripts/audit-web.mjs).
// Only public input and rendered canvas captures; no production game-state test hooks.
export async function auditBrowser(page, output, url, density = 1) {
  const errors = [];
  page.on('pageerror', error => errors.push(String(error)));
  page.on('console', message => { if (message.type() === 'error') errors.push(message.text()); });
  await page.setViewportSize({ width: 1280, height: 1000 });
  await page.goto(url);
  const canvas = page.locator('#canvas');
  const fullscreen = page.locator('#fullscreen');
  await page.locator('#stage[data-state="ready"]').waitFor({ state: 'attached' });
  await page.locator('#online-offline').click();
  // Offline starts focused. Blur it immediately to retain the locked start
  // and test a real focus-only first press before the countdown runs.
  await fullscreen.focus();
  if (!await fullscreen.evaluate(element => document.activeElement === element)) throw new Error('Fullscreen control did not take initial focus');
  await page.evaluate(() => new Promise(resolve => {
    requestAnimationFrame(() => requestAnimationFrame(() => resolve()));
  }));
  await page.waitForFunction(() => document.getElementById('status').textContent === 'Click the board to play');
  const initialResolution = await canvas.evaluate(element => ({
    backing: [element.width, element.height],
    css: [element.clientWidth, element.clientHeight],
    density: window.devicePixelRatio,
  }));
  if (initialResolution.backing.some((value, index) => value !== Math.round(initialResolution.css[index] * density))) {
    throw new Error(`Canvas is not rendering at device resolution: ${JSON.stringify(initialResolution)}`);
  }
  const capture = async name => {
    await page.waitForTimeout(100);
    return canvas.screenshot({ path: `${output}/${name}.png`, scale: 'css' });
  };
  // Allow the rendered game to see both edges of an input even on a slow renderer.
  const key = async name => { await page.keyboard.press(name, { delay: 75 }); await page.waitForTimeout(40); };
  const clickAt = async (x, y) => {
    await page.mouse.click(x, y, { delay: 75 });
    await page.waitForTimeout(40);
  };
  const canvasBox = async () => {
    const box = await canvas.boundingBox();
    if (!box) throw new Error('Game canvas is not visible');
    return box;
  };
  const tilePoint = async (q, r) => {
    const { x, y, width, height } = await canvasBox();
    const sqrt3 = Math.sqrt(3);
    const radius = Math.max(8, Math.min((width - 320) / 17, (height - 64) / (11 * sqrt3)));
    return [x + width / 2 + 1.5 * q * radius, y + height / 2 + sqrt3 * (r + q / 2) * radius];
  };
  const tile = async (q, r) => clickAt(...await tilePoint(q, r));
  const dialogClick = async (w, h, dx, dy) => {
    const { x, y, width, height } = await canvasBox();
    await clickAt(x + Math.floor((width - w) / 2) + dx, y + Math.floor((height - h) / 2) + dy);
  };
  const matchMenuClick = (dx, dy) => dialogClick(560, 500, dx, dy);
  const captureMenu = async name => {
    // Keep hover identical across returns so an exact comparison checks both
    // the sheet and the order/timer visible behind it.
    const { x, y } = await canvasBox();
    await page.mouse.move(x + 8, y + 8);
    await frames(page, 190); // Let the menu's 180 ms entrance settle.
    return capture(name);
  };
  await capture('unfocused');
  // Focus without selecting, then let the opening countdown finish.
  await canvas.click({ position: { x: 20, y: 150 } });
  if (await page.locator('#status').getAttribute('data-state') !== 'focused') throw new Error('Utility strip did not show board focus');
  await capture('opening');
  await page.waitForTimeout(3200);
  await tile(0, 4);
  await capture('selected');
  await canvas.screenshot({ path: `${output}/selected-device.png`, scale: 'device' });
  if (await page.evaluate(() => document.documentElement.scrollWidth > window.innerWidth || document.documentElement.scrollHeight > window.innerHeight)) {
    throw new Error('Desktop page overflows the viewport');
  }
  await page.screenshot({ path: `${output}/desktop-full.png`, fullPage: true, scale: 'css' });
  // Hover the marked f9 without clicking. The ETA previews the move; no piece is moving yet.
  await page.mouse.move(...await tilePoint(0, 3));
  await capture('hover-preview');
  // Move focus, not fullscreen state. The same marked destination must only
  // issue an order on the second click; paused-before captures that order.
  await fullscreen.focus();
  if (!await fullscreen.evaluate(element => document.activeElement === element)) throw new Error('Fullscreen control did not take focus');
  if (await page.locator('#status').getAttribute('data-state') !== 'ready') throw new Error('Utility strip did not show lost board focus');
  await tile(0, 3);
  if (!await canvas.evaluate(element => document.activeElement === element)) throw new Error('Mouse click did not restore canvas focus');
  await capture('refocus-click');
  await tile(0, 3);
  await key('p');
  const before = await capture('paused-before');
  await page.waitForTimeout(500);
  const after = await capture('paused-after');
  if (!before.equals(after)) throw new Error('Manual pause changed the rendered canvas');
  // Resume and open the menu in one input burst so opening the Match Menu
  // must do its own freezing, without spending the remaining travel time on
  // separate input round trips at 2× density with software rendering.
  const menuBox = await canvasBox();
  await page.mouse.move(menuBox.x + menuBox.width - 54, menuBox.y + 42);
  await Promise.all([page.keyboard.down('p'), page.mouse.down()]);
  await page.waitForTimeout(75);
  await Promise.all([page.keyboard.up('p'), page.mouse.up()]);
  const menuBefore = await captureMenu('match-menu');
  await page.waitForTimeout(1250);
  const assertMenuReturn = async (name, action) => {
    if (!menuBefore.equals(await captureMenu(name))) throw new Error(`${action} did not preserve the frozen Match Menu`);
  };
  await assertMenuReturn('match-menu-held', 'Waiting');
  await matchMenuClick(345, 133); await capture('menu-rules');
  await dialogClick(784, 568, 705, 48); await assertMenuReturn('menu-rules-back', 'Rules Back');
  await matchMenuClick(58, 133); await capture('menu-confirm');
  await dialogClick(538, 299, 114, 258); await assertMenuReturn('menu-confirm-cancel', 'Confirmation Cancel');
  await matchMenuClick(58, 133); await capture('menu-confirm-again');
  await key('Escape'); await assertMenuReturn('menu-confirm-escape', 'Confirmation Escape');
  await matchMenuClick(492, 200);
  await capture('promotion-knight');
  await matchMenuClick(477, 44);
  await capture('promotion-applied');
  await page.waitForTimeout(2600);
  await capture('bot-playing');
  await key('c'); await capture('cpu-normal');
  await key('c'); await capture('cpu-hard');
  const { x, y } = await canvasBox();
  await clickAt(x + 165, y + 42); await capture('cpu-easy');
  await key('h'); await capture('rules'); await key('Escape');
  // Restart into local mode; both sides get their normal controls.
  await key('m'); await key('Enter');
  await page.waitForTimeout(3200);
  await tile(0, 4); await tile(0, 3);
  await key('Space'); await key('ArrowDown'); await key('Space');
  await key('p'); await capture('local-orders');
  // A real Tab key must move focus out of the game.
  await key('Tab');
  if (await canvas.evaluate(element => document.activeElement === element)) throw new Error('Tab trapped canvas focus');
  // Pause manually remains set until refocus; Q/C typed off-canvas must not change the game.
  const focusedBefore = await capture('blur-before');
  await key('c'); await key('q');
  await page.waitForTimeout(400);
  const focusedAfter = await capture('blur-after');
  if (!focusedBefore.equals(focusedAfter)) throw new Error('Off-canvas keys changed the game');
  await canvas.focus(); await key('p');
  // Tab during running play freezes both active orders, not merely manual-pause state.
  await key('Tab');
  const lostBefore = await capture('focus-before');
  await page.waitForTimeout(500);
  const lostAfter = await capture('focus-after');
  if (!lostBefore.equals(lostAfter)) throw new Error('Focus loss changed the rendered canvas');
  await canvas.focus(); await key('h'); await key('Escape');
  // 640 CSS pixels of board plus the 40px browser strip.
  await page.setViewportSize({ width: 1000, height: 680 });
  await page.waitForTimeout(300); await capture('minimum');
  const dimensions = await canvas.evaluate(element => [element.width, element.height, element.clientWidth, element.clientHeight]);
  if (dimensions[2] !== 1000 || dimensions[3] !== 640 || dimensions[0] !== Math.round(dimensions[2] * density) || dimensions[1] !== Math.round(dimensions[3] * density)) {
    throw new Error(`Canvas resize mismatch: ${dimensions}`);
  }
  await page.setViewportSize({ width: 900, height: 600 });
  await page.waitForTimeout(300); await capture('too-small');
  await page.setViewportSize({ width: 1280, height: 1000 });
  await page.waitForTimeout(200);
  await key('q'); await capture('q-paused'); await key('p');
  // Fullscreen requires real user input rather than an untrusted DOM click.
  await fullscreen.click();
  await page.waitForTimeout(400);
  if (!await page.evaluate(() => document.fullscreenElement === document.body)) throw new Error('Fullscreen did not start');
  await capture('fullscreen');
  await page.evaluate(() => document.exitFullscreen());
  await page.waitForTimeout(200); await canvas.focus();
  await key('p'); await capture('finished');
  // Moving between differently scaled displays / changing browser zoom must update
  // the backing resolution even if the CSS viewport dimensions are unchanged.
  const cdp = await page.context().newCDPSession(page);
  await cdp.send('Emulation.setDeviceMetricsOverride', {
    width: 1280, height: 1000, deviceScaleFactor: 1.25, mobile: false,
  });
  await page.waitForFunction(() => {
    const canvas = document.getElementById('canvas');
    return canvas.width === Math.round(canvas.clientWidth * 1.25)
      && canvas.height === Math.round(canvas.clientHeight * 1.25);
  });
  const changedResolution = await canvas.evaluate(element => [element.width, element.height, element.clientWidth, element.clientHeight]);
  await canvas.focus(); await key('n'); await key('Enter');
  await page.waitForTimeout(3200);
  await tile(0, 4); await capture('density-changed-selected');
  await tile(0, 3); await key('p'); await capture('density-changed-move');
  await cdp.detach();
  if (errors.length) throw new Error(errors.join('\n'));
  return { output, initialResolution, dimensions, changedResolution, errors, checks: 'load, selection, hover ETA with no order, focus-only click, move, manual pause, match menu freeze through rules and confirmation returns, normal resume, promotion, CPU reply, CPU levels, rules, local controls, Tab, off-canvas keys, focus pause, resize, Q, fullscreen, live fractional DPI change' };
}
