import { instantiate, readCommand, sides } from './codec.js';

const surface = Module.canvas;
const context = surface.getContext('2d', { alpha: false });
const decoder = new TextDecoder();
const colors = new Map();
function color(rgb) {
  if (!colors.has(rgb)) colors.set(rgb, `#${rgb.toString(16).padStart(6, '0')}`);
  return colors.get(rgb);
}
async function image(src) {
  const asset = new Image();
  asset.src = src;
  await asset.decode();
  return asset;
}
async function font(name, src) {
  const face = await new FontFace(name, `url(${src})`).load();
  document.fonts.add(face);
}

// Keep the smoke independent of display density. The same Blood sampler
// deforms the original art in both hosts. Reuse its scratch space when
// switching between the title and the board.
function backdrop(engine, scenery, reduced) {
  const { wasm, alloc } = engine;
  const chooser = document.querySelector('.title-scene');
  const layer = document.createElement('canvas');
  const ctx = layer.getContext('2d', { alpha: false, willReadFrequently: true });
  const title = new Image();
  title.src = 'title.webp';
  const width = matchMedia('(pointer: coarse)').matches ? 1024 : 1408;
  let ptr, source, last, output;
  function warp(asset, seconds) {
    if (asset === source && last === seconds) return layer;
    const hero = asset === title;
    if (asset !== source) {
      ptr ??= alloc(width * width * 9 / 16 * 8);
      layer.width = hero ? width : width > 1024 ? 896 : 640;
      layer.height = layer.width * 9 / 16;
      ctx.drawImage(asset, 0, 0, layer.width, layer.height);
      output = ctx.getImageData(0, 0, layer.width, layer.height);
      new Uint8Array(wasm.memory.buffer, ptr, output.data.length).set(output.data);
      source = asset;
    }
    const bytes = output.data.length;
    wasm.ui_flow(ptr, bytes / 2, layer.width, layer.height, seconds, Number(hero));
    output.data.set(new Uint8Array(wasm.memory.buffer, ptr + bytes, bytes));
    ctx.putImageData(output, 0, 0);
    last = seconds;
    return layer;
  }
  function animateTitle(now) {
    if (reduced.matches || !chooser.parentElement.matches('[open][data-screen="choose"]')) {
      if (layer.parentNode) layer.remove();
      return;
    }
    if (!title.naturalWidth || document.hidden) return;
    const time = Math.floor(now / 40) / 25;
    if (source === title && time === last) return;
    warp(title, time);
    // Two hot points skim the edge of the painted eclipse.
    ctx.save();
    ctx.scale(width / 1600, width / 1600);
    ctx.globalCompositeOperation = 'lighter';
    for (let i = 0; i < 2; i++) {
      const a = i * Math.PI + time * .43;
      const x = 1190 + Math.cos(a) * 214, y = 264 + Math.sin(a) * 213;
      const glow = ctx.createRadialGradient(x, y, 0, x, y, 77);
      glow.addColorStop(0, '#ff7154ba');
      glow.addColorStop(.14, '#ff231652');
      glow.addColorStop(1, '#db001000');
      ctx.fillStyle = glow;
      ctx.fillRect(x - 77, y - 77, 154, 154);
    }
    for (let i = 0; i < 63; i++) {
      const f = (time / (5 + i % 7) + i * .618) % 1;
      const x = 718 + (i * 197 % 864) + 32 * Math.sin(i + f * 5);
      const y = 709 - f * (340 + i * 123 % 380);
      const size = Math.sin(Math.PI * f) * (1 + i % 3 * .55);
      ctx.fillStyle = i % 3 ? '#f23925b0' : '#ffae75bf';
      ctx.fillRect(x, y, size, size * 2.4);
    }
    ctx.restore();
    if (!layer.parentNode) chooser.append(layer);
  }
  return { animateTitle, scene: seconds => seconds == null ? scenery : warp(scenery, seconds) };
}

// Draw records are defined in engine/drawing.blood. No board coordinates,
// hit tests, game state or text layout live in the canvas adapter.
function paint(memory, ptr, count, atlas, buttons, background, width, height) {
  const ctx = context;
  const header = new DataView(memory.buffer, ptr, 28);
  const scenery = background.scene(header.getUint32(0, true) === 8 ? header.getFloat32(24, true) : null);
  const aspect = width / height;
  const sw = Math.min(scenery.width, scenery.height * aspect * 1.15);
  const sh = Math.min(scenery.height, scenery.width / aspect * 1.15);
  ctx.imageSmoothingQuality = 'low';
  ctx.drawImage(scenery, (scenery.width - sw) / 2, (scenery.height - sh) / 2, sw, sh, 0, 0, width, height);
  ctx.imageSmoothingQuality = 'high';
  const words = new Uint32Array(memory.buffer, ptr, count * 44);
  const coords = new Float32Array(memory.buffer, ptr, count * 44);
  ctx.textBaseline = 'middle';
  ctx.lineJoin = 'round';
  for (let i = 0; i < words.length; i += 44) {
    const op = words[i], rgb = words[i + 1], x = coords[i + 2], y = coords[i + 3];
    const w = coords[i + 4], h = coords[i + 5], size = coords[i + 6];
    if (op === 8) continue;
    if (op === 9) {
      ctx.globalAlpha = size;
      ctx.fillStyle = color(rgb);
      ctx.fillRect(x, y, w, h);
      ctx.globalAlpha = 1;
      continue;
    }
    if (op === 20) {
      const col = rgb % 3, sw = col === 2 ? 512 : 256;
      if (size < 1) {
        ctx.save();
        const edge = x + w * size * 1.1;
        ctx.beginPath();
        ctx.moveTo(x, y);
        ctx.lineTo(edge, y);
        ctx.lineTo(edge - w * .09, y + h * .39);
        ctx.lineTo(edge, y + h * .32);
        ctx.lineTo(edge - w * .10, y + h * .70);
        ctx.lineTo(edge - w * .03, y + h * .62);
        ctx.lineTo(edge - w * .09, y + h);
        ctx.lineTo(x, y + h);
        ctx.clip();
      }
      ctx.drawImage(buttons, col * 256, Math.floor(rgb / 3) * 128, sw, 128, x, y, w, h);
      if (size < 1) ctx.restore();
      continue;
    }
    if (op === 21) {
      const part = words[i + 7];
      ctx.save();
      ctx.translate(x, y);
      ctx.rotate(h);
      ctx.globalAlpha = size;
      if (part) {
        const edge = part === 1 ? -w / 2 : w / 2;
        ctx.beginPath();
        ctx.moveTo(-w / 2, edge);
        ctx.lineTo(-w / 2, w * .286);
        ctx.lineTo(w / 2, -w * .286);
        ctx.lineTo(w / 2, edge);
        ctx.clip();
      }
      ctx.drawImage(atlas, (rgb % 6) * 256, Math.floor(rgb / 6) * 256, 256, 256, -w / 2, -w / 2, w, w);
      ctx.restore();
      continue;
    }
    if (op === 4) {
      ctx.drawImage(atlas, (rgb % 6) * 256, Math.floor(rgb / 6) * 256, 256, 256, x - w / 2, y - w / 2, w, w);
      continue;
    }
    if (op === 7) {
      const glow = ctx.createRadialGradient(x, y, 0, x, y, w);
      glow.addColorStop(0, color(rgb));
      glow.addColorStop(1, color(rgb) + '00');
      ctx.globalAlpha = size;
      ctx.fillStyle = glow;
      ctx.fillRect(x - w, y - w, 2 * w, 2 * w);
      ctx.globalAlpha = 1;
      continue;
    }
    ctx.fillStyle = color(rgb);
    if (op === 19) {
      const length = Math.hypot(w - x, h - y);
      if (!length) continue;
      const dx = (y - h) * size / (2 * length), dy = (w - x) * size / (2 * length);
      ctx.beginPath();
      ctx.moveTo(x + dx, y + dy);
      ctx.lineTo(x - dx, y - dy);
      ctx.lineTo(w, h);
      ctx.fill();
      continue;
    }
    if (op >= 10) {
      ctx.textAlign = ['left', 'center', 'right'][(op - 10) % 3];
      ctx.font = `${size}px ${op >= 16 ? 'Plex' : op >= 13 ? 'Liberation' : 'Adwaita'}`;
      const text = new Uint8Array(memory.buffer, ptr + (i + 8) * 4, words[i + 7]);
      ctx.fillText(decoder.decode(text), x, y, w);
      continue;
    }
    ctx.beginPath();
    if (op === 1) ctx.roundRect(x, y, w, h, size);
    if (op === 2) {
      const dy = w * Math.sqrt(3) / 2;
      ctx.moveTo(x + w, y);
      ctx.lineTo(x + w / 2, y + dy);
      ctx.lineTo(x - w / 2, y + dy);
      ctx.lineTo(x - w, y);
      ctx.lineTo(x - w / 2, y - dy);
      ctx.lineTo(x + w / 2, y - dy);
      ctx.closePath();
    }
    if (op === 3) ctx.arc(x, y, w, 0, 2 * Math.PI);
    if (op === 5 || op === 6) {
      ctx.moveTo(x, y);
      ctx.lineTo(w, h);
      if (op === 6) {
        const period = Math.hypot(w - x, h - y) / 5;
        ctx.setLineDash([period * .65, period * .35]);
        ctx.lineDashOffset = -period * .175;
      }
    }
    if (size && op !== 1) {
      ctx.lineWidth = size;
      ctx.strokeStyle = ctx.fillStyle;
      ctx.stroke();
      if (op === 6) { ctx.setLineDash([]); ctx.lineDashOffset = 0; }
    } else ctx.fill();
  }
}

async function boot() {
  const [module, atlas, scenery, buttons] = await Promise.all([
    WebAssembly.compileStreaming(fetch('chess3.wasm')), image('pieces.png'), image('scenery.png'), image('buttons.png'),
    font('Adwaita', 'AdwaitaSans-Regular.ttf'), font('Liberation', 'LiberationSerif-Bold.ttf'),
    document.fonts.load('14px Plex'),
  ]);
  const reduced = matchMedia('(prefers-reduced-motion: reduce)');
  const engine = instantiate(module);
  const background = backdrop(engine, scenery, reduced);
  const { wasm, game, log, buffer, alloc } = engine;
  const table = alloc(wasm.ui_size()), display = alloc(wasm.ui_canvas_size());
  // Idle and paused frames normally have identical drawing commands. Keep
  // the existing pixels, especially on high-density software canvases.
  const painted = new Uint32Array(wasm.ui_canvas_size() / 4);
  let paintedLength = 0;
  function unchanged(count) {
    const words = new Uint32Array(wasm.memory.buffer, display, count * 44);
    if (paintedLength === words.length && !words.some((v, i) => painted[i] !== v)) return true;
    painted.set(words);
    paintedLength = words.length;
    return false;
  }
  const inputs = [];
  let blocked = true, state = null, pending = [], previous = 0, elapsed = 0;
  function reset() {
    state = null;
    pending = [];
    blocked = false;
    wasm.new_game(game);
    wasm.ui_reset(table, 0, 0);
    Module.resetFrameClock = true;
  }
  reset();
  function flush() {
    if (!pending.length || pending[0].seq) return;
    pending[0].seq = ChessOnline.send(pending[0].command);
    if (!pending[0].seq) {
      pending = [];
      engine.restore(state.view);
    }
  }
  function reconcile(s) {
    if (!s.view) return;
    const same = state && state.room === s.room && state.side === s.side && state.round === s.round;
    if (same && s.view.now < state.view.now) return;
    if (!same) {
      wasm.ui_reset(table, 1, sides.indexOf(s.side));
      inputs.length = Module.touchTaps.length = 0;
    }
    blocked = s.blocked;
    if (!same || blocked || s.ack < state.ack || s.phase !== 'playing') pending = [];
    else if (pending[0]?.seq <= s.ack) pending.shift();
    state = s;
    engine.restore(s.view);
    // Keep an acknowledged snapshot separate from speculative local orders.
    // Revalidate each dependent intent before sending the next one.
    pending = pending.filter(item => !engine.apply(s.side, item.command) || item.seq);
    const failure = s.view.queue_failures.length ? 8 : 0;
    wasm.ui_state(table, Number(s.phase !== 'playing'), failure, s.view.now, Number(!!s.forfeit));
    engine.showEvents(table, s.view.recent);
    flush();
  }
  function receive() {
    let json;
    while ((json = ChessOnline.take())) {
      const msg = JSON.parse(json);
      if (msg.type === 'offline') reset();
      if (msg.type === 'state') reconcile(msg);
      if (msg.type === 'error' && state) wasm.ui_state(table, Number(state.phase !== 'playing'), 5, state.view.now, Number(!!state.forfeit));
      if (msg.type === 'block') {
        blocked = msg.blocked;
        if (blocked) {
          inputs.length = Module.touchTaps.length = 0;
          pending = [];
          if (state) engine.restore(state.view);
        }
      }
    }
  }
  const point = e => {
    const box = surface.getBoundingClientRect();
    return [e.clientX - box.left, e.clientY - box.top];
  };
  surface.addEventListener('mousedown', e => {
    if (e.button !== 0 && e.button !== 2) return;
    const p = point(e);
    inputs.push([e.button === 2 ? 2 : 1, ...p, ...p]);
  });
  let hover;
  surface.addEventListener('mousemove', e => { hover = point(e); });
  surface.addEventListener('mouseleave', () => { hover = [-1000, -1000]; });
  surface.addEventListener('keydown', e => {
    if (!e.repeat || e.key.startsWith('Arrow')) inputs.push([e.keyCode, Number(e.shiftKey)]);
  });
  surface.addEventListener('blur', () => { inputs.length = 0; });

  function frame(now) {
    receive();
    background.animateTitle(now);
    const width = stage.clientWidth, height = stage.clientHeight;
    const density = Math.max(1, Math.min(4, devicePixelRatio));
    const w = Math.round(width * density), h = Math.round(height * density);
    if (surface.width !== w || surface.height !== h) {
      surface.width = w;
      surface.height = h;
      paintedLength = 0;
      context.setTransform(w / width, 0, 0, h / height, 0, 0);
    }
    const focused = canvasHasFocus();
    elapsed = !focused || blocked || Module.resetFrameClock ? 0 : elapsed + Math.min(100, now - previous);
    previous = now;
    Module.resetFrameClock = false;
    if (!width || !height || surface.inert) return;
    const delta = Math.floor(elapsed);
    elapsed -= delta;
    wasm.ui_frame(table, game, log, width, height, Number(Module.isTouchLayout()), Number(focused), Number(blocked), delta);
    if (hover) {
      wasm.ui_pointer(table, game, buffer, 14, 0, ...hover, ...hover);
      hover = null;
    }
    for (const tap of Module.touchTaps.splice(0)) inputs.push([1, ...tap]);
    for (const event of inputs.splice(0)) {
      if (!focused || blocked || pending.length >= 16) break;
      const result = event.length === 2 ? wasm.ui_key(table, game, buffer, 14, ...event)
        : wasm.ui_pointer(table, game, buffer, 14, ...event);
      if (result === 1) {
        pending.push({ command: readCommand(engine.data()), seq: 0 });
        flush();
      }
      if (result >= 2 && result <= 4) ChessOnline.control(['pause', 'menu', 'rematch'][result - 2]);
      if (result === 5) break;
    }
    wasm.ui_reduce_motion(table, Number(reduced.matches));
    const count = wasm.ui_draw(display, table, game);
    if (!unchanged(count)) paint(wasm.memory, display, count, atlas, buttons, background, width, height);
  }
  function animate(now) {
    try { frame(now); }
    catch (error) {
      console.error(error);
      Module.fail('Game stopped unexpectedly. Reload to retry.');
      return;
    }
    requestAnimationFrame(animate);
  }
  Module.onRuntimeInitialized();
  requestAnimationFrame(animate);
}
boot().catch(error => {
  console.error(error);
  Module.fail('Could not load the game. Reload to retry.');
});
