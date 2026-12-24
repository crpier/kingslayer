import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { Script, runInNewContext } from 'node:vm';

// Exercise the exact inline engine used by the standalone file.
const html = readFileSync(new URL('./collision-lab.html', import.meta.url), 'utf8');
const scripts = [...html.matchAll(/<script[^>]*>([\s\S]*?)<\/script>/g)];
const { SCENES, RADIUS, HEX_SECONDS, simulate, judge, pose } = runInNewContext(`${scripts[0][1]}\ncollision;`);
const Q = 0, P = 1, none = null;
const close = (x, y) => assert.ok(Math.abs(x - y) < 1e-8, `${x} ≈ ${y}`);
const span = ([a, b]) => Math.hypot(a[0] - b[0], a[1] - b[1]);
const positions = (run, t) => pose(run, 0, t).map(piece => piece.position);
const verdict = run => Array.from(run.results, ({ winner, rule }) => [winner, rule]);
const lives = (run, mode, time) => Array.from(pose(run, mode, time), p => p.alive);

const presets = {
  flank: [
    ['Flank', 'moving', [Q, 'strength'], [P, 'aim']],
    ['Trade', 'moving', [Q, 'strength'], [none, 'matched']],
    ['Too early', 'arrival', [Q, 'stationary'], [Q, 'stationary']],
    ['Miss', null, [none, 'miss'], [none, 'miss']],
  ],
  headOn: [
    ['Too soon', 'arrival', [Q, 'stationary'], [Q, 'stationary']],
    ['Head-on', 'moving', [Q, 'strength'], [none, 'matched']],
    ['Late start', 'moving', [Q, 'strength'], [Q, 'established']],
  ],
  escape: [
    ['Slip away', null, [none, 'miss'], [none, 'miss']],
    ['Last second', 'moving', [Q, 'strength'], [P, 'established']],
    ['Stand still', 'arrival', [P, 'stationary'], [P, 'stationary']],
  ],
};

for (const [key, scene] of Object.entries(SCENES)) {
  test(`${key}: each named timing preset resolves from geometry`, () => {
    assert.deepEqual(Array.from(scene.presets, ([name]) => name), presets[key].map(([name]) => name));
    assert.ok(scene.presets.some(([, ms]) => ms === scene.initial));
    scene.presets.forEach(([name, ms], i) => {
      const [, kind, tactical, momentum] = presets[key][i];
      const run = simulate(scene, ms);
      assert.equal(run.contact?.kind ?? null, kind, name);
      assert.deepEqual(verdict(run), [tactical, momentum], name);
      for (const [mode, [winner, rule]] of [tactical, momentum].entries()) {
        const expected = rule === 'miss' ? [true, true] : [winner === Q, winner === P];
        assert.deepEqual(lives(run, mode, run.review - 0.00001), [true, true]);
        assert.deepEqual(lives(run, mode, run.review), expected);
        assert.deepEqual(lives(run, mode, run.end), expected);
      }
    });
  });
}

test('true tile scale, legal rays and shared playback-independent trajectories', () => {
  assert.equal(HEX_SECONDS, 1.2);
  assert.equal(RADIUS, 0.25);
  const edges = [[1, -1], [1, 0], [0, 1], [-1, 1], [-1, 0], [0, -1]];
  const whiteSteps = [[0, -1], [1, -1], [-1, 0]];
  for (const scene of Object.values(SCENES)) {
    const run = simulate(scene, scene.initial);
    scene.legs.forEach(([a, b], i) => {
      const route = run.routes[i];
      assert.ok((i === Q ? edges : whiteSteps).some(([q, r]) =>
        a[0] + q * route.distance === b[0] && a[1] + r * route.distance === b[1]));
      if (i === P) assert.equal(route.distance, 1);
      close(span([route.origin, route.target]), route.distance);
      close(route.end - route.start, route.distance * 1.2);
    });
    for (let t = 0; t < run.review; t += 0.025) {
      assert.deepEqual(pose(run, 0, t), pose(run, 1, t));
    }
  }
});

test('first moving contact is swept: the flank lands after the crossing and the pawn has better aim', () => {
  const run = simulate(SCENES.flank, 350);
  const { time, aim, travel } = run.contact;
  assert.ok(time > 2.4 && time < run.routes[P].end);
  assert.ok(travel.every(d => d >= 0.5));
  close(span(run.contact.positions), RADIUS);
  assert.ok(span(positions(run, time - 0.0001)) > RADIUS);
  assert.ok(aim[P] - aim[Q] > 0.25);
  assert.ok(span([pose(run, 0, time)[Q].position, pose(run, 0, time + 0.2)[Q].position]) > 0.16);
});

test('changing timing can reverse a flank or miss the crossing altogether', () => {
  const tooSoon = simulate(SCENES.flank, -260);
  assert.equal(tooSoon.contact.kind, 'moving');
  assert.deepEqual(verdict(tooSoon), [[Q, 'strength'], [Q, 'aim']]);
  const miss = simulate(SCENES.flank, 700);
  assert.equal(miss.contact, null);
  assert.ok(miss.nearest.distance > RADIUS);
});

test('head-on aim ties; exactly half a hex is established, one tick later is fresh', () => {
  const boundary = simulate(SCENES.headOn, 2100);
  close(boundary.contact.travel[P], 0.5);
  boundary.contact.aim.forEach(a => close(a, 1));
  assert.deepEqual(verdict(boundary), [[Q, 'strength'], [none, 'matched']]);
  assert.deepEqual(verdict(simulate(SCENES.headOn, 2110)), [[Q, 'strength'], [Q, 'established']]);
});

test('launch timing distinguishes a parked arrival from moving contact inside the radius', () => {
  const parked = simulate(SCENES.escape, 0);
  close(parked.contact.time, 1.2);
  close(span(parked.contact.positions), 0);
  assert.deepEqual(verdict(parked), [[P, 'stationary'], [P, 'stationary']]);
  assert.ok(span(positions(parked, 1.1)) < RADIUS);
  assert.deepEqual(lives(parked, 0, 1.1), [true, true]);

  const launch = simulate(SCENES.escape, -100);
  close(launch.contact.time, launch.routes[Q].start);
  close(launch.contact.travel[Q], 0);
  assert.deepEqual(verdict(launch), [[Q, 'strength'], [P, 'established']]);
});

test('a stationary capture at a waypoint stops the sliding winner in both modes', () => {
  const run = simulate(SCENES.flank, -370);
  assert.equal(run.contact.kind, 'arrival');
  close(run.contact.time, 2.4);
  close(span([run.contact.positions[Q], pose(run, 0, run.end)[Q].position]), 0);
  close(span([run.contact.positions[Q], pose(run, 1, run.end)[Q].position]), 0);
  assert.ok(span([run.routes[Q].target, pose(run, 0, run.end)[Q].position]) > 0.99);
});

test('equal strength, two fresh movers and the strict aim margin all trade', () => {
  const moving = { kind: 'moving', travel: [0.2, 0.1], aim: [1, 0] };
  assert.equal(judge(moving, 'tactical', [1, 1]).rule, 'equal');
  assert.equal(judge(moving, 'momentum').rule, 'fresh');
  assert.equal(judge(moving, 'momentum').winner, null);
  const established = { kind: 'moving', travel: [0.6, 0.6], aim: [0.75, 0.50] };
  assert.equal(judge(established, 'momentum').rule, 'matched');
  assert.equal(judge({ ...established, aim: [0.75, 0.49] }, 'momentum').winner, Q);
  assert.equal(judge({ ...established, aim: [0.49, 0.75] }, 'momentum').winner, P);
});

test('all selectable timings produce valid decisions and finite coordinates', () => {
  for (const scene of Object.values(SCENES)) {
    const [min, max] = scene.range;
    for (let ms = min; ms <= max; ms += 10) {
      const run = simulate(scene, ms);
      assert.ok(run.review >= 0 && run.review < run.end);
      assert.ok(positions(run, run.end).flat().every(Number.isFinite));
      if (run.contact?.kind === 'moving') {
        assert.ok(span(run.contact.positions) <= RADIUS + 1e-8);
        assert.ok(run.routes.every(r => r.start <= run.review && run.review < r.end));
      } else if (run.contact) close(span(run.contact.positions), 0);
      else assert.ok(Number.isFinite(run.nearest.time));
    }
  }
});

test('standalone document ships two inline scripts and the two embedded pieces', () => {
  assert.equal(scripts.length, 2);
  scripts.forEach(([, source]) => new Script(source));
  assert.equal((html.match(/data:image\/webp;base64,/g) ?? []).length, 2);
  assert.doesNotMatch(html, /<(?:script|img)\b[^>]*\bsrc=|<link\b|https?:\/\//i);
  assert.ok(Buffer.byteLength(html) < 480_000);
});
