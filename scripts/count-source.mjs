// Count first-party application sources once, before compilation. The static
// pages come from pages/*.blood; their embedded loader comes from web/host.js.
import { readdirSync, readFileSync } from 'node:fs';

function count(dir, extension) {
  let total = 0;
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    if (!entry.isFile() || !entry.name.endsWith(extension)) continue;
    if (/^(package\.blood|.*_tests\.blood|.*\.test\.js)$/.test(entry.name)) continue;
    const lines = readFileSync(`${dir}/${entry.name}`, 'utf8').split('\n');
    total += lines.filter(line => !/^\s*(?:\/\/|$)/.test(line)).length;
  }
  return total;
}

const engine = count('engine', '.blood');
const ui = count('interface', '.blood');
const native = count('native', '.blood');
const pages = count('pages', '.blood');
const browser = count('web', '.js');
const worker = count('server/src', '.js') + count('functions/api', '.js');
const blood = engine + ui + native + pages;
const js = browser + worker;
console.log(`Blood: ${blood} (engine ${engine}, interface ${ui}, native ${native}, pages ${pages})`);
console.log(`JavaScript: ${js} (browser/shared ${browser}, Worker/Pages ${worker})`);
console.log(`Blood share of production source: ${(100 * blood / (blood + js)).toFixed(2)}%`);
