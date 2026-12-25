# KINGSLAYER

The browser and Cloudflare Worker load the same Blood WebAssembly module. The offline Linux host depends on the same engine through `workspace.blood`. Keep desktop FFI in `native/` so the engine stays import-free.

- Keep rules and the 20 ms simulation in `engine/`. Use presentation time for effects so hit stop, reduced motion and frame rate cannot change match outcomes.
- When changing drawing commands, keep `engine/drawing.blood`, `interface/canvas.blood` (Canvas 2D) and `native/paint.blood` (Cairo) in sync. `web/interface.js` copies active records between Wasm memories. Keep picking and layout in logical pixels.
- For online changes, preserve the v1 checkpoints and private per-seat queues. See [the wire protocol](README.md#online-wire-protocol-v1).
- Run `npm test` from the repository root. Run `npm run build:native` separately after drawing or ABI changes. Concurrent Blood builds can fail with “source was superseded by a newer owner”.
- For visual changes, see [browser verification](README.md#offline-headless-browser-verification) and [native verification](README.md#verification). Use `node scripts/record-kingslayer.mjs --captures` after a web build to review impacts in motion.
- For a requested release, follow [Deploy KINGSLAYER](README.md#deploy-kingslayer). Keep site names, domains and deployment IDs in ignored local configuration.
