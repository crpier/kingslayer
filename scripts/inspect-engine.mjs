// Extra ABI probes used by deterministic tests and capture tooling.
import { instantiate as load } from '../web/codec.js';

export function instantiate(module) {
  const engine = load(module);
  const { wasm, game, log, input, output, capacity, write, read } = engine;
  return {
    ...engine,
    restore(s) {
      const error = wasm.restore(game, ...write(s));
      if (error) throw Error(error === 4 ? 'Invalid checkpoint power' : 'Invalid game checkpoint');
    },
    apply: (side, cmd) => read(wasm.command(game, ['White', 'Black'].indexOf(side), ...write(cmd), output, capacity)) || null,
    showEvents: (table, recent) => wasm.ui_events(table, ...write(recent)),
    snapshot: previous => JSON.parse(read(wasm.snapshot(game, log,
      ...(previous ? write(previous) : [input, 0]), output, capacity))),
  };
}
