// Check the actual public deployment against the local release, without credentials.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readFile } from 'node:fs/promises';

const args = process.argv.slice(2);
const config = args[0]?.endsWith('.local.json') ? args.shift() : undefined;
const target = args[0] || process.env.WEB_URL ||
  (config && JSON.parse(await readFile(config, 'utf8')).vars?.SITE_ORIGIN);
assert.ok(target, 'Pass a site URL or set WEB_URL or vars.SITE_ORIGIN in the local Worker configuration.');
const base = new URL(target);
assert.equal(base.protocol, 'https:', 'Deployment checks require HTTPS');
if (!base.pathname.endsWith('/')) base.pathname += '/';
const files = ['index.html', 'online.js', 'chess3.js', 'chess3.wasm', 'codec.js',
  'interface.js', 'interface.wasm',
  'pieces.png', 'buttons.png', 'scenery.png', 'title.webp', 'BodoniModa.ttf', 'IBMPlexMono-Medium.ttf',
  'AdwaitaSans-Regular.ttf', 'LiberationSerif-Bold.ttf', 'font-license.txt'];
const assets = [];
const hash = bytes => createHash('sha256').update(bytes).digest('hex');
for (const file of files) {
  const url = new URL(file === 'index.html' ? './' : file, base);
  const response = await fetch(url, { signal: AbortSignal.timeout(30_000), cache: 'no-store' });
  assert.equal(response.status, 200, `${url}: unexpected HTTP status`);
  assert.equal(new URL(response.url).origin, base.origin, 'Unexpected cross-origin redirect');
  const bytes = Buffer.from(await response.arrayBuffer());
  assert.equal(hash(bytes), hash(await readFile(`target/web/${file}`)), `${file}: deployed bytes differ from local build`);
  assert.equal(response.headers.get('x-content-type-options'), 'nosniff');
  assert.match(response.headers.get('cache-control') || '', /must-revalidate/);
  const mime = response.headers.get('content-type')?.split(';')[0];
  if (file.endsWith('.wasm')) assert.equal(mime, 'application/wasm');
  if (file.endsWith('.js')) assert.match(mime || '', /^(text|application)\/javascript$/);
  assets.push({ file, bytes: bytes.length, sha256: hash(bytes) });
}
const missing = await fetch(new URL('__deployment_check_missing__', base), { signal: AbortSignal.timeout(30_000) });
assert.equal(missing.status, 404, 'Missing assets must not return the game HTML with status 200');
const http = new URL(base);
http.protocol = 'http:';
const redirect = await fetch(http, { redirect: 'manual', signal: AbortSignal.timeout(30_000) });
assert.ok([301, 302, 307, 308].includes(redirect.status), 'HTTP must redirect to HTTPS');
assert.equal(new URL(redirect.headers.get('location'), http).protocol, 'https:');
console.log(JSON.stringify({ url: base.href, assets, checks: 'HTTPS, redirect, MIME, release hashes, revalidation, nosniff, real 404' }, null, 2));
