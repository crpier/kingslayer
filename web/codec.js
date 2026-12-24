// Shared by the browser and the Durable Object. Keep JS numbers as doubles
// across the ABI (engine/api.blood), including sub-tick movement.
export const sides = ['White', 'Black'];
const kinds = [null, 'Pawn', 'Knight', 'Bishop', 'Rook', 'Queen', 'King'];
const outcomes = ['Playing', { KingCaptured: 'White' }, { KingCaptured: 'Black' },
  { Resigned: 'White' }, { Resigned: 'Black' }, { Draw: 'Both kings captured simultaneously' },
  { Draw: '3 minutes without a capture or pawn advance' }];
const actions = [null, 'Arrival', 'Capture', 'Interception', 'Overpowered', 'Promotion', 'Dropped'];
const operations = [null, 'move', 'queue', 'trim', 'resign'];
const errors = [null, 'Game over.', 'Wait for the start.', 'Piece already committed or its queue is full.',
  'Not enough power.', 'Illegal move.', 'That piece is not yours.', 'Queue changed. Refresh and try again.'];
const integer = (n, max = Number.MAX_SAFE_INTEGER) => Number.isSafeInteger(n) && n >= 0 && n <= max;
const tile = h => h && Number.isInteger(h.q) && Number.isInteger(h.r)
  && Math.max(Math.abs(h.q), Math.abs(h.r), Math.abs(h.q + h.r)) <= 5;
const validMove = m => tile(m?.from) && tile(m.to) && (m.promotion == null || kinds.slice(2, 6).includes(m.promotion));
const validEvent = (e, i, events) => tile(e?.tile) && sides.includes(e.piece?.side)
  && kinds.indexOf(e.piece.kind) > 0 && (!i || events[i - 1].at <= e.at)
  && (['Arrival', 'Capture', 'Promotion', 'Interception'].includes(e.kind)
      || kinds.indexOf(e.kind?.Overpowered) > 0);
const pack = m => [m.from.q, m.from.r, m.to.q, m.to.r, kinds.indexOf(m.promotion ?? null)];
const hex = (d, i) => ({ q: d[i], r: d[i + 1] });
const move = (d, i) => ({ from: hex(d, i), to: hex(d, i + 2), promotion: kinds[d[i + 4]] });
const piece = (d, i) => ({ side: sides[d[i]], kind: kinds[d[i + 1]] });
const HEADER = 8, STRIDE = 42, CAPACITY = HEADER + STRIDE * 91 + 7 * 455;

export function readCommand(d) {
  const op = operations[d[0]], id = d[1];
  if (op === 'trim') return { op, id, from: d[2], expected: Array.from({ length: d[3] }, (_, j) => move(d, 4 + j * 5)) };
  return { op, id, mv: move(d, 4) };
}

function encodeCommand(d, c) {
  if (!c || typeof c !== 'object' || Array.isArray(c)) return false;
  const op = c.op === 'forfeit' ? 4 : operations.indexOf(c.op);
  const only = (...keys) => Object.keys(c).every(k => k === 'op' || keys.includes(k));
  d[0] = op;
  if (op === 4) return only();
  if (!integer(c.id, 90)) return false;
  d[1] = c.id;
  if (op === 3) {
    if (!only('from', 'id', 'expected') || !integer(c.from, 1) || !Array.isArray(c.expected)
        || c.expected.length > 2 || !c.expected.every(validMove)) return false;
    d.set([c.from, c.expected.length, ...c.expected.flatMap(pack)], 2);
    return true;
  }
  if ((op !== 1 && op !== 2) || !only('id', 'mv') || !validMove(c.mv)) return false;
  d.set(pack(c.mv), 4);
  return true;
}

export function instantiate(module) {
  const wasm = new WebAssembly.Instance(module).exports;
  wasm.__wasm_call_ctors?.();
  function alloc(size) {
    const ptr = wasm.blood_alloc(size, 16) >>> 0;
    if (!ptr) throw new Error('Blood allocation failed');
    return ptr;
  }
  const game = alloc(wasm.game_size()), log = alloc(wasm.log_size()), buffer = alloc(CAPACITY * 8);
  const data = () => new Float64Array(wasm.memory.buffer, buffer, CAPACITY);
  function restore(s) {
    const d = data();
    const outcome = outcomes.findIndex(value => JSON.stringify(value) === JSON.stringify(s.outcome));
    if (![s.units, s.moves, s.recent, s.queue_failures, s.losses].every(Array.isArray)
        || s.version !== 1 || outcome < 0 || !integer(s.now) || s.simulated !== Math.floor(s.now / 20) * 20
        || !integer(s.last_progress, Math.max(3000, s.simulated)) || s.last_progress < 3000 || s.last_progress % 20
        || (!outcome && s.simulated >= s.last_progress + 180000)
        || s.units.length > 91 || s.moves.length > 64 || s.recent.length > 256 || s.queue_failures.length > 2
        || !s.moves.every(m => typeof m === 'string' && m.length <= 128)
        || (s.compact_history_index !== null && !integer(s.compact_history_index, s.moves.length - 1))
        || !s.recent.every(validEvent) || !s.recent.every(e => integer(e.at, s.now))
        || !s.queue_failures.every(([at, side, h], i, list) => integer(at, s.now) && sides.includes(side)
          && tile(h) && (!i || (list[i - 1][0] <= at && list[i - 1][1] !== side)))
        || s.losses.length !== 2 || !s.losses.every(n => integer(n, 91))) throw new Error('Invalid game checkpoint');
    d.set([s.now, s.last_progress, outcome, ...s.losses, s.moves.length, s.units.length, 0]);
    const occupied = new Set();
    let previous = -1;
    for (const [i, u] of s.units.entries()) {
      const { id, anchor, piece, speed, x, y, route, queued } = u;
      const side = sides.indexOf(piece.side), kind = kinds.indexOf(piece.kind), promotion = kinds.indexOf(u.promotion);
      const goal = route.at(-1), key = `${anchor.q},${anchor.r}`;
      if (!integer(id, 90) || id <= previous || side < 0 || kind <= 0 || !tile(anchor)
          || ![x, y].every(n => Number.isFinite(n) && Math.abs(n) <= 16) || promotion < 2 || promotion > 5
          || !Number.isFinite(speed) || speed < 0 || speed > 10 || route.length > 10 || !route.every(tile)
          || queued.length > 2 || !queued.every(validMove) || goal?.q !== u.goal?.q || goal?.r !== u.goal?.r
          || (goal ? !speed : queued.length || occupied.has(key))) throw new Error('Invalid checkpoint piece');
      if (!goal) occupied.add(key);
      previous = id;
      const k = HEADER + i * STRIDE;
      d.set([id, side, kind, anchor.q, anchor.r, x, y, speed, promotion, route.length, queued.length], k);
      route.forEach((h, j) => d.set([h.q, h.r], k + 12 + j * 2));
      queued.forEach((m, j) => d.set(pack(m), k + 32 + j * 5));
    }
    if (wasm.restore(game, buffer, CAPACITY)) throw new Error('Invalid checkpoint power');
  }
  function apply(side, command) {
    if (!sides.includes(side) || !encodeCommand(data(), command)) return 'Invalid command.';
    return errors[wasm.command(game, sides.indexOf(side), buffer, CAPACITY)];
  }
  function showEvents(table, recent) {
    // Send the whole recent batch. A cluster of arrivals can otherwise
    // displace casualties before the renderer sees the first snapshot.
    const d = data();
    recent.forEach(({ at, tile, piece, kind }, i) => {
      const winner = kind.Overpowered;
      d.set([at, tile.q, tile.r, sides.indexOf(piece.side), kinds.indexOf(piece.kind),
        actions.indexOf(winner ? 'Overpowered' : kind), winner ? kinds.indexOf(winner) : 0], i * 7);
    });
    wasm.ui_events(table, buffer, recent.length * 7);
  }
  return { wasm, game, log, buffer, alloc, data, restore, apply, showEvents, snapshot(previous) {
    wasm.snapshot(game, log, buffer, CAPACITY);
    const d = data(), now = d[0];
    const units = [], promotions = [];
    for (let i = 0; i < d[6]; i++) {
      const k = HEADER + STRIDE * i;
      const route = Array.from({ length: d[k + 9] }, (_, j) => hex(d, k + 12 + j * 2));
      units.push({ id: d[k], piece: piece(d, k + 1), anchor: hex(d, k + 3), x: d[k + 5], y: d[k + 6],
        speed: d[k + 7], promotion: kinds[d[k + 8]], route, goal: route.at(-1) ?? null,
        queued: Array.from({ length: d[k + 10] }, (_, j) => move(d, k + 32 + j * 5)) });
      promotions.push(kinds[d[k + 11]]);
    }
    const moves = [...(previous?.moves ?? [])], recent = [...(previous?.recent ?? [])];
    let failures = previous?.queue_failures ?? [], compact = previous?.compact_history_index ?? null;
    let lastImportant = -1;
    for (let i = 0; i < d[7]; i++) {
      const k = HEADER + STRIDE * d[6] + 7 * i;
      const at = d[k], tile = hex(d, k + 1), p = piece(d, k + 3), action = actions[d[k + 5]];
      if (action === 'Dropped') {
        failures = [...failures.filter(f => f[1] !== p.side), [at, p.side, tile]];
        continue;
      }
      const kind = action === 'Overpowered' ? { Overpowered: kinds[d[k + 6]] } : action;
      recent.push({ at, tile, piece: p, kind });
      if (action !== 'Arrival') lastImportant = at;
      if (lastImportant !== at || action !== 'Arrival') compact = moves.length;
      moves.push(message(p, tile, kind));
    }
    if (compact !== null) compact -= Math.max(0, moves.length - 64);
    const state = { version: 1, now, simulated: Math.floor(now / 20) * 20, last_progress: d[1],
      outcome: outcomes[d[2]], losses: [d[3], d[4]], units, moves: moves.slice(-64),
      compact_history_index: compact < 0 ? null : compact, recent: recent.filter(e => now - e.at < 2500).slice(-256),
      queue_failures: failures.filter(f => now - f[0] < 1000) };
    const view = owner => ({ ...state, units: units.map((u, i) => u.piece.side === owner ? u :
      { ...u, queued: [], promotion: promotions[i] }), queue_failures: state.queue_failures.filter(f => f[1] === owner) });
    const finished = d[2] !== 0;
    return { state, views: { White: view('White'), Black: view('Black') }, now, finished,
      moving: !finished && units.some(u => u.route.length) };
  } };
}

function message(p, h, kind) {
  const location = String.fromCharCode(102 + h.q) + (h.r + 6 + Math.min(0, h.q));
  if (kind.Overpowered) return `${p.side === 'White' ? 'Black' : 'White'} ${kind.Overpowered} beat ${p.side} ${p.kind} near ${location}`;
  if (kind === 'Promotion') return `${p.side} promoted to ${p.kind} at ${location}`;
  const action = { Arrival: 'arrived at', Capture: 'captured at', Interception: 'intercepted near' }[kind];
  return `${p.side} ${p.kind} ${action} ${location}`;
}
