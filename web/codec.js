// Browser and Durable Object share this host binding. All protocol values
// are UTF-8 JSON. Only offsets survive a call that can grow Wasm memory.
const decoder = new TextDecoder(), encoder = new TextEncoder();

export function binding(module, capacity, env) {
  const wasm = new WebAssembly.Instance(module, { env }).exports;
  wasm.__wasm_call_ctors?.();
  function alloc(size) {
    const ptr = wasm.blood_alloc(size, 16) >>> 0;
    if (!ptr) throw new Error('Blood allocation failed');
    return ptr;
  }
  const input = alloc(capacity), output = alloc(capacity);
  function put(text) {
    const { read, written } = encoder.encodeInto(text, new Uint8Array(wasm.memory.buffer, input, capacity));
    if (read !== text.length) throw Error('Blood message too large');
    return [input, written];
  }
  const read = n => decoder.decode(new Uint8Array(wasm.memory.buffer, output, n));
  return { wasm, alloc, input, output, capacity, read, put, write: value => put(JSON.stringify(value)) };
}

export function requestPolicy(module) {
  const { wasm, write, read, output, capacity } = binding(module, 4096);
  return event => JSON.parse(read(wasm.room_request(...write(event), output, capacity)));
}

export function instantiate(module) {
  const io = binding(module, 512 * 1024);
  const { wasm, alloc, input, output, capacity, read, write } = io;
  const game = alloc(wasm.game_size()), log = alloc(wasm.log_size()), buffer = alloc(14 * 8);
  const data = () => new Float64Array(wasm.memory.buffer, buffer, 14);
  function client() {
    const handle = wasm.ui_client_open();
    return {
      event: e => JSON.parse(read(wasm.ui_client_event(handle, ...write(e), output, capacity))),
      take: () => read(wasm.ui_client_take(handle, output, capacity)),
      pump(browser, table, local, now, foreground, online, apply) {
        let seq = 0;
        for (;;) {
          const n = wasm.ui_pump(handle, browser, table, game, local, seq, now, foreground, online, output, capacity);
          if (n < 0) throw Error('Invalid game checkpoint');
          if (!n) return;
          seq = apply(JSON.parse(read(n)));
        }
      },
    };
  }
  function server(record) {
    const handle = wasm.room_open(...(record ? write(record) : [input, 0]));
    if (!handle) throw Error('Invalid saved room');
    return event => JSON.parse(read(wasm.room_event(handle, ...write(event), output, capacity)));
  }
  return {
    ...io, game, log, buffer, data, client, server,
    listeners: () => JSON.parse(read(wasm.ui_listeners(output, capacity))),
    announcement: (browser, state) => JSON.parse(read(wasm.ui_announcement(browser, ...write(state), output, capacity))),
  };
}
