import { instantiate } from './codec.js';
import { createInterface } from './interface.js';

const reduced = matchMedia('(prefers-reduced-motion: reduce)');
const title = element('asset-title'), scenery = element('asset-scenery');
const chooser = document.querySelector('.title-scene');
const board = canvas.getContext('2d', { alpha: false });
const layer = document.createElement('canvas');
const ctx = layer.getContext('2d', { alpha: false, willReadFrequently: true });

function screen(engine) {
  let pixels;
  const bytes = (p, n) => new Uint8Array(engine.wasm.memory.buffer, p, n);
  return {
    context: background => background ? ctx : board,
    dom_title(show) {
      if (show && !layer.parentNode) chooser.append(layer);
      if (!show && layer.parentNode) layer.remove();
    },
    dom_viewport(w, h, sx, sy) {
      canvas.width = w;
      canvas.height = h;
      board.setTransform(sx, 0, 0, sy, 0, 0);
    },
    dom_upload(p, w, h, hero) {
      layer.width = w;
      layer.height = h;
      ctx.drawImage(hero ? title : scenery, 0, 0, w, h);
      pixels = ctx.getImageData(0, 0, w, h);
      bytes(p, pixels.data.length).set(pixels.data);
    },
    dom_pixels(p, n) {
      pixels.data.set(bytes(p, n));
      ctx.putImageData(pixels, 0, 0);
    },
    dom_backdrop(animated, x, y, w, h, dw, dh) {
      board.imageSmoothingQuality = 'low';
      board.drawImage(animated ? layer : scenery, x, y, w, h, 0, 0, dw, dh);
      board.imageSmoothingQuality = 'high';
    },
  };
}

async function menus() {
  const [[core, ui]] = await Promise.all([
    Module.modules, element('asset-buttons').decode(),
    document.fonts.load('14px Plex'), document.fonts.load('760 128px Bodoni'),
  ]);
  const engine = instantiate(core);
  const panels = Module.panels = createInterface(ui, engine, document, window, reduced, screen(engine));
  const browser = Module.bindInput(engine);
  Module.startOnline(engine);
  const observer = new ResizeObserver(panels.resize);
  observer.observe(document.body);
  observer.observe(element('toolbar'));
  window.addEventListener('resize', panels.resize);
  return { engine, browser, panels };
}

async function boot() {
  const [{ engine, browser, panels }] = await Promise.all([menus(), element('asset-pieces').decode(),
    scenery.decode(), document.fonts.load('14px Adwaita'), document.fonts.load('14px Liberation')]);
  const { wasm, records, alloc } = panels;
  const runtime = alloc(wasm.panel_runtime_size());
  engine.wasm.new_game(engine.game);
  const table = wasm.panel_start(runtime, browser, engine.game, engine.log, engine.buffer,
    Module.isTouchLayout(), scenery.naturalWidth, scenery.naturalHeight);
  function animate(now) {
    try {
      Module.pump(browser, table, false);
      const flags = wasm.panel_step(runtime, records, now, devicePixelRatio, canvas.width, canvas.height,
        Module.isTouchLayout(), canvasHasFocus(), canvas.inert, chooser.parentElement.matches('[open][data-screen="choose"]'),
        !!title.naturalWidth && !document.hidden, reduced.matches);
      if (flags & 1) panels.resize();
      if (flags & 2) {
        Module.pump(browser, table, true);
        wasm.panel_present(runtime, records, reduced.matches);
      }
      requestAnimationFrame(animate);
    } catch (error) {
      console.error(error);
      Module.fail('Game stopped unexpectedly. Reload to retry.');
    }
  }
  Module.onRuntimeInitialized();
  requestAnimationFrame(animate);
}
boot().catch(error => {
  console.error(error);
  Module.fail('Could not load the game. Reload to retry.');
});
