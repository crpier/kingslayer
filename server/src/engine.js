import engineModule from '../../target/chess3.wasm';
import { instantiate } from '../../web/codec.js';

// Wrangler imports compiled Wasm as a WebAssembly.Module. Each room owns
// its instance and buffers; the checkpoint is the only persistent game state.
export function createEngine() {
  const engine = instantiate(engineModule);
  return {
    // state, ms and side come from the room, never from a socket payload.
    // The room must reserve the forfeit command for its disconnect policy.
    step({ state = null, ms, side = null, command = null }) {
      if (!Number.isSafeInteger(ms) || ms < 0) {
        throw new TypeError('Invalid elapsed time.');
      }
      if (state === null) engine.wasm.new_game(engine.game);
      else engine.restore(state);
      engine.wasm.step(engine.game, engine.log, ms);
      const error = command === null ? null : engine.apply(side, command);
      return { ...engine.snapshot(state), error };
    },
  };
}
