// Local target/web only. Trusted Chromium input and rendered PNGs; no Wasm state hooks.
import assert from 'node:assert/strict';
import { mkdir, mkdtemp, readFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { join, resolve } from 'node:path';
import { chromium } from 'playwright';
import { frames } from './rendered-frames.mjs';

const root = new URL('../target/web/', import.meta.url);
const assets = new Map(await Promise.all([
  ['/', 'index.html', 'text/html'],
  ['/online.js', 'online.js', 'text/javascript'],
  ['/chess3.js', 'chess3.js', 'text/javascript'],
  ['/chess3.wasm', 'chess3.wasm', 'application/wasm'],
  ['/interface.wasm', 'interface.wasm', 'application/wasm'],
  ['/interface.js', 'interface.js', 'text/javascript'],
  ['/codec.js', 'codec.js', 'text/javascript'],
  ...['pieces.png', 'buttons.png', 'scenery.png'].map(file => [`/${file}`, file, 'image/png']),
  ['/title.webp', 'title.webp', 'image/webp'],
  ...['AdwaitaSans-Regular.ttf', 'LiberationSerif-Bold.ttf', 'BodoniModa.ttf', 'IBMPlexMono-Medium.ttf'].map(file => [`/${file}`, file, 'font/ttf']),
].map(async ([route, file, type]) => [route, { type, body: await readFile(new URL(file, root)) }])));

// Inspect the rendered screen captures.
// Compare two opaque patches (head and base) to the starting White pawn.
async function verifyBoard(page, shots, points, badges, radius, finalTile) {
  const { initial, queued, settled, changes, contrast } = await page.evaluate(async ({ images, points, badges, radius }) => {
    async function decode(data) {
      const png = new Blob([Uint8Array.from(atob(data), c => c.charCodeAt(0))], { type: 'image/png' });
      const image = await createImageBitmap(png);
      const ctx = new OffscreenCanvas(image.width, image.height).getContext('2d');
      ctx.drawImage(image, 0, 0);
      image.close();
      return ctx;
    }
    const [before, planned, after] = await Promise.all(images.map(decode));
    function patch(ctx, [x, y], halfWidth, top, bottom) {
      const left = Math.round(x - halfWidth * radius);
      const right = Math.round(x + halfWidth * radius);
      const start = Math.round(y + top * radius);
      const end = Math.round(y + bottom * radius);
      return ctx.getImageData(left, start, right - left, end - start).data;
    }
    function average(data) {
      const rgb = [0, 0, 0];
      for (let i = 0; i < data.length; i += 4) {
        for (let c = 0; c < 3; c++) rgb[c] += data[i + c];
      }
      return rgb.map(sum => sum / (data.length / 4));
    }
    // Sample the same fractional area on every tile. On a phone, rounding
    // both edges can include a whole extra row of the pawn's dark outline.
    const sample = new OffscreenCanvas(24, 12).getContext('2d', { willReadFrequently: true });
    function mean(ctx, [x, y], halfWidth, top, bottom) {
      sample.drawImage(ctx.canvas, x - halfWidth * radius, y + top * radius,
        2 * halfWidth * radius, (bottom - top) * radius, 0, 0, 24, 12);
      return average(sample.getImageData(0, 0, 24, 12).data);
    }
    const signatures = ctx => Object.fromEntries(Object.entries(points).map(([name, p]) => [name, [
      ...mean(ctx, p, 0.15, -0.36, -0.23),
      ...mean(ctx, p, 0.22, 0.24, 0.34),
    ]]));
    // Look at the badges, away from the tile centers and dashed legs.
    const changes = ['f8', 'f7'].map(name => {
      const crop = ctx => patch(ctx, badges[name], 0.12, -0.12, 0.12);
      const old = crop(before), next = crop(planned);
      let changed = 0;
      for (let i = 0; i < old.length; i += 4) {
        if ([0, 1, 2].some(c => Math.abs(old[i + c] - next[i + c]) > 15)) changed++;
      }
      return changed;
    });
    // Both the charcoal body and the light rim should survive downsampling.
    // Sample the central Black pawn and its neighbor on a lighter tile.
    const contrast = [points.f2, points.g2].map(point => {
      const pixels = patch(before, point, 0.5, -0.58, 0.58);
      let dark = 0, light = 0;
      for (let i = 0; i < pixels.length; i += 4) {
        const luma = 0.2126 * pixels[i] + 0.7152 * pixels[i + 1] + 0.0722 * pixels[i + 2];
        if (luma < 35) dark++;
        if (luma > 155) light++;
      }
      return Math.min(dark, light) / (pixels.length / 4);
    });
    return { initial: signatures(before), queued: signatures(planned), settled: signatures(after), changes, contrast };
  }, { images: shots.map(png => png.toString('base64')), points, badges, radius });

  const template = initial.f10;
  assert.ok(contrast.every(fraction => fraction > 0.1),
    `Expected distinct dark bodies and bright edges on both Black pawns: ${contrast}`);
  const isPawn = sample => sample.every((value, i) => Math.abs(value - template[i]) < 22);
  assert.ok(template[0] > 145 && template[0] - template[2] > 18 && template[4] > 130 && isPawn(initial.e9),
    'Expected the starting White pawn at f10 (q=0, r=4), matching its neighboring White pawn');
  for (const tile of ['f9', 'f8', 'f7', 'g8', 'g7']) {
    assert.ok(!isPawn(initial[tile]), `Expected no White pawn on initial ${tile}`);
  }
  for (const tile of ['f8', 'f7']) assert.ok(!isPawn(queued[tile]), `Expected a badge, not a pawn, at ${tile}`);
  assert.ok(changes.every(n => n >= 6), `Both queue badges should be visible; changed pixels at f8/f7: ${changes}`);
  for (const tile of ['f10', 'f9', 'f8', 'f7', 'g8', 'g7']) {
    assert.equal(isPawn(settled[tile]), tile === finalTile,
      `Expected the settled White pawn only at ${finalTile}; pixel signature at ${tile}: ${settled[tile].map(Math.round)}`);
  }
}

async function runCase(browser, url, output, touch) {
  const name = touch ? 'touch' : 'desktop';
  // The desktop canvas matches the native 1280×900 startup size below the header.
  const viewport = touch ? { width: 844, height: 480 } : { width: 1280, height: 940 };
  const page = await browser.newPage({ viewport, hasTouch: touch, isMobile: touch });
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  try {
    await page.goto(url);
    await page.locator('#stage[data-state="ready"]').waitFor({ state: 'attached' });
    const offline = page.locator('#online-offline');
    if (touch) await offline.tap();
    else await offline.click();
    // Keep the first input below a focus-only press, even though offline
    // mode now focuses the board when chosen.
    const fullscreen = page.locator('#fullscreen');
    await fullscreen.focus();
    assert.ok(await fullscreen.evaluate(element => document.activeElement === element), 'Fullscreen control took initial focus');
    await frames(page);
    await page.waitForFunction(touch => document.querySelector('#status').textContent ===
      (touch ? 'Tap the board to play' : 'Click the board to play'), touch);
    const box = await page.locator('#canvas').boundingBox();
    assert.ok(box, 'The game canvas is visible');
    const { x, y, width: w, height: h } = box;
    const [bw, bh] = touch ? [w - 264, h - 16] : [w - 320, h - 64];
    const radius = Math.min(bw / 17, bh / (11 * Math.sqrt(3)));
    const tile = (q, r) => [(touch ? 8 + bw / 2 : w / 2) + 1.5 * q * radius,
      h / 2 + Math.sqrt(3) * (r + q / 2) * radius];
    const points = { f2: tile(0, -4), g2: tile(1, -4), e9: tile(-1, 4), f10: tile(0, 4), f9: tile(0, 3), f8: tile(0, 2),
      f7: tile(0, 1), g8: tile(1, 2), g7: tile(1, 1) };
    // White's badge is drawn inside the lower-left of the destination hex.
    const badges = Object.fromEntries(['f8', 'f7'].map(name => {
      const [px, py] = points[name];
      return [name, [px - 0.46 * radius, py + 0.54 * radius]];
    }));
    const tap = ([px, py]) => page.touchscreen.tap(x + px, y + py);
    const click = async ([px, py], button = 'left') => {
      await page.mouse.move(x + px, y + py);
      await page.mouse.down({ button });
      await frames(page); // Deliver the press and release in separate frames.
      await page.mouse.up({ button });
      await frames(page);
    };
    const key = async key => {
      await page.keyboard.down(key);
      await frames(page);
      await page.keyboard.up(key);
    };
    const thumb = i => tap([w - 248 + i * ((232 - 12) / 3 + 6) + (232 - 12) / 6, h - 32]);
    const order = touch ? tap : click;
    const pause = async () => {
      if (touch) await thumb(0);
      else await key('p');
      await frames(page);
    };
    const shot = stage => page.screenshot({ clip: box, scale: 'css', path: join(output, `${name}-${stage}.png`) });

    await order([5, 5]); // First press only focuses the canvas.
    await page.waitForFunction(() => document.activeElement?.id === 'canvas');
    if (touch) {
      await thumb(2); // Game controls → Mode → Confirm.
      await frames(page);
      const menuCell = (w - 60) / 3;
      await tap([24 + menuCell + 6 + menuCell / 2, 204]);
      await frames(page);
      await tap([24 + (w - 54) / 4, h - 48]);
    } else {
      await key('m');
      await key('Enter');
    }
    await frames(page, 3400); // Local match, after the 3 s countdown.
    const initial = await shot('initial');
    for (const target of ['f10', 'f9', 'f8', 'f7']) await order(points[target]);
    // Freeze just for evidence; a slow compositor cannot spend the whole
    // committed leg taking the screenshot. All edits below are in live play.
    await pause();
    const queued = await shot('queued-two');
    await pause();
    if (touch) {
      // Tap #1 to remove BOTH queued orders, then queue two on a different file.
      await tap(badges.f8);
      await tap(points.g8);
      await tap(points.g7);
    } else {
      // Right-click #2: #1 must survive and run automatically, but #2 must not.
      await click(badges.f7, 'right');
      await page.mouse.move(x + 5, y + 5);
    }
    // No more gameplay commands. Even the longer touch branch is 3 × 1.2 s.
    await frames(page, 4700);
    const settled = await shot('settled');
    const finalTile = touch ? 'g7' : 'f8';
    await verifyBoard(page, [initial, queued, settled], points, badges, radius, finalTile);
    assert.deepEqual(errors, [], `${name} page errors`);
    console.log(`${name}: rendered both queued destinations and settled White pawn at ${finalTile}`);
  } finally {
    await page.context().close();
  }
}

await mkdir('artifacts/web', { recursive: true });
const output = await mkdtemp(resolve('artifacts/web/queue-'));
console.log(`Queue input captures: ${output}`);
const server = createServer((request, response) => {
  const asset = assets.get(request.url.split('?')[0]);
  if (!asset) return response.writeHead(404).end();
  response.writeHead(200, { 'Content-Type': asset.type, 'Cache-Control': 'no-store' }).end(asset.body);
});
await new Promise((resolve, reject) => {
  server.once('error', reject);
  server.listen(0, '127.0.0.1', resolve);
});
let browser;
try {
  browser = await chromium.launch({
    headless: true, executablePath: process.env.WEB_CHROMIUM || undefined,
    args: ['--use-angle=swiftshader', '--enable-unsafe-swiftshader'],
  });
  const url = `http://127.0.0.1:${server.address().port}/`;
  for (const touch of [false, true]) await runCase(browser, url, output, touch);
} finally {
  try { await browser?.close(); }
  finally { await new Promise(resolve => server.close(resolve)); }
}
