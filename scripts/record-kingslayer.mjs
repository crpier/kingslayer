// Render the staged browser game at a fixed cadence, including on machines
// where taking screenshots is slower than real time. Only public controls.
import { chromium } from 'playwright';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { mkdir } from 'node:fs/promises';
import { join } from 'node:path';

const output = 'artifacts/kingslayer';
await mkdir(output, { recursive: true });
const fps = 30;
const intro = process.argv.includes('--intro');
const buttons = process.argv.includes('--buttons');
const captures = process.argv.includes('--captures');
const name = captures ? 'captures' : buttons ? 'blood-buttons' : intro ? 'blood-intro' : 'blood-duel';
const browser = await chromium.launch({ executablePath: process.env.WEB_CHROMIUM });
const encoder = spawn('ffmpeg', ['-loglevel', 'error', '-y', '-framerate', String(fps), '-f', 'image2pipe',
  '-vcodec', 'mjpeg', '-i', '-', '-an', '-c:v', 'libx264', '-pix_fmt', 'yuv420p', '-crf', '15',
  '-movflags', '+faststart', join(output, `${name}.mp4`)], { stdio: ['pipe', 'ignore', 'inherit'] });
const closed = once(encoder, 'close');
try {
  const page = await browser.newPage({ viewport: { width: 1280, height: 940 } });
  const errors = [];
  page.on('pageerror', e => errors.push(e));
  page.on('console', m => { if (m.type() === 'error') errors.push(new Error(m.text())); });
  await page.route('**/*', route => {
    const url = new URL(route.request().url());
    if (url.origin !== 'https://kingslayer.test') return route.abort();
    return route.fulfill({ path: `target/web/${url.pathname.slice(1) || 'index.html'}` });
  });
  await page.addInitScript(() => {
    let queue = [];
    const starts = new WeakMap();
    window.requestAnimationFrame = fn => queue.push(fn);
    window.renderAt = time => {
      const current = queue;
      queue = [];
      for (const fn of current) fn(time);
      for (const animation of document.getAnimations()) {
        if (!starts.has(animation)) starts.set(animation, time);
        animation.pause();
        animation.currentTime = time - starts.get(animation);
      }
    };
  });
  await page.goto('https://kingslayer.test/');
  await page.waitForFunction(() => document.querySelector('#stage[data-state="ready"]'), null, { polling: 20 });
  await page.evaluate(() => document.fonts.ready);
  const tick = time => page.evaluate(time => window.renderAt(time), time);
  const shot = async time => {
    await tick(time);
    if (errors.length) throw errors[0];
    const frame = await page.screenshot({ type: 'jpeg', quality: 96 });
    if (!encoder.stdin.write(frame)) await once(encoder.stdin, 'drain');
  };
  if (buttons) await recordButtons(page, shot);
  else await recordMatch(page, shot, tick);
} finally {
  encoder.stdin.end();
  await browser.close();
}
if ((await closed)[0]) throw new Error('Video encoding failed');
console.log(`Recorded ${output}/${name}.mp4`);

async function recordButtons(page, shot) {
  const targets = [
    [35, 275, 653], [65, 275, 565], [91, 275, 565, true],
    [113, 1138, 82], [133, 1220, 82], [148, 1220, 82, true],
    [165, 436, 374], [182, 539, 374], [199, 641, 374], [216, 746, 374],
    [233, 844, 374], [260, 844, 374, true], [280, 760, 597],
    [302, 516, 597], [321, 516, 597, true], [340, 841, 285],
    [360, 841, 285, true], [366, 1010, 420],
  ];
  let i = 0;
  for (let frame = 0; frame < 397; frame++) {
    if (frame === targets[i]?.[0]) {
      const [, x, y, click] = targets[i++];
      if (click) await page.mouse.click(x, y);
      else await page.mouse.move(x, y);
    }
    await shot(frame * 1000 / fps);
  }
}

async function recordMatch(page, shot, tick) {
  const key = name => page.keyboard.press(name);
  const black = async (...keys) => {
    for (const k of keys) await key(k === 's' ? 'Space' : `Arrow${k}`);
  };
  const tile = (q, r) => [640 + q * 1.5 * 836 / (11 * Math.sqrt(3)), 490 + 76 * (r + q / 2)];
  const white = (q, r) => page.mouse.click(...tile(q, r));
  const aim = (q, r) => page.mouse.move(...tile(q, r));
  if (intro) {
    for (let i = 0; i < fps * 4; i++) {
      if (i === 100) await page.mouse.move(260, 568);
      await shot(i * 1000 / fps);
    }
  }
  await page.mouse.click(260, 568);
  await tick(4000);
  if (!intro) {
    await key('m');
    await tick(4010);
    await key('Enter');
    await tick(4020);
  }
  // Both pawns intercept in the center. The knights cross in the air,
  // then take a bishop each before White lands on the king.
  const actions = new Map(captures ? [
    [96, () => white(0, 4)], [100, () => black('s')],
    [104, async () => { await white(0, 3); await black('Down', 's'); }],
    [111, async () => { await white(0, 2); await black('Down', 's'); }],
    [118, async () => { await white(0, 1); await black('Down', 's'); }],
    [148, async () => { await white(0, 0); await black('Down', 's'); }],
    [151, () => black('Right', 'Right', 'Right', 'Up', 'Up', 'Up', 'Up', 'Up', 's')],
    [155, () => black('Left', 'Down', 'Down', 's')],
    [160, () => black('Left', 'Down', 'Down', 's')],
    [166, () => black('Left', 'Left', 'Down', 'Down', 's')],
    [171, () => white(-3, 5)], [177, () => white(-2, 3)],
    [182, () => white(-1, 1)], [187, () => white(1, -1)],
    [201, () => black('Left', 'Down', 'Down', 's')],
    [224, () => white(2, -3)], [235, () => black('Down', 'Down', 's')],
    [237, () => aim(0, 0)], [264, () => white(2, -5)],
    [278, () => page.mouse.move(1100, 400)],
    [314, () => white(0, -5)], [318, () => page.mouse.move(1100, 400)],
  ] : [
    [80, () => white(0, 4)], [92, () => aim(0, 3)],
    [98, () => black('s', 'Down')], [104, () => black('s')],
    [105, () => white(0, 3)], [111, () => white(0, 2)], [114, () => black('Down', 's')],
    [118, () => white(0, 1)], [121, () => black('Down', 's')],
    [129, () => white(-3, 5)], [135, () => aim(-2, 3)], [141, () => white(-2, 3)],
    [146, () => black('Right', 'Right', 'Right', 'Up', 'Up', 'Up', 'Up', 's')],
    [151, () => white(-1, 1)], [154, () => black('Left', 'Down', 'Down', 's')],
    [161, () => black('Left', 'Down', 'Down', 's')], [165, () => white(3, 2)],
    [172, () => white(2, 1)], [180, () => white(2, -1)], [187, () => white(2, -3)],
    [192, () => black('Left', 's')], [199, () => black('Down', 's')],
    [207, () => white(0, 1)], [214, () => aim(0, 0)], [219, () => white(0, 0)],
    [221, () => black('Down', 's')], [228, () => aim(-1, 1)],
    [252, () => white(-1, 1)], [261, () => aim(1, -1)], [270, () => white(1, -1)],
    [280, () => white(2, -3)], [293, () => aim(2, -5)], [300, () => white(2, -5)],
    [320, () => aim(0, -5)], [347, () => white(0, -5)], [354, () => page.mouse.move(1100, 400)],
  ]);
  for (let i = 0; i < (intro ? 144 : 448); i++) {
    if (intro && i === 112) await white(0, 4);
    if (intro && i === 130) await white(0, 3);
    if (!intro) await actions.get(i)?.();
    const time = 4020 + i * 1000 / fps;
    if (captures && i < 180) await tick(time);
    else await shot(time);
  }
}
