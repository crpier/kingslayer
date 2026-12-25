import { binding } from './codec.js';

// Synchronous platform operations. Dialog focus changes happen after
// layout returns, since those can dispatch browser events immediately.
export function createInterface(module, engine, doc, win, reduced, screen) {
  const decoder = new TextDecoder(), colors = new Map();
  const color = rgb => {
    if (!colors.has(rgb)) colors.set(rgb, `#${rgb.toString(16).padStart(6, '0')}`);
    return colors.get(rgb);
  };
  const el = key => doc.getElementById(key);
  const images = doc ? [el('asset-pieces'), el('asset-buttons')] : [];
  let ctx, gradient, node, dispatch, visible;
  const target = context => {
    ctx = context;
    ctx.textBaseline = 'middle';
    ctx.lineJoin = 'round';
  };
  const read = (p, n) => decoder.decode(new Uint8Array(wasm.memory.buffer, p, n));
  const copy = (src, dest, bytes) => new Uint8Array(wasm.memory.buffer, dest, bytes)
    .set(new Uint8Array(engine.wasm.memory.buffer, src, bytes));
  const env = {
    ...engine.wasm, ...screen,
    dom_allocate: engine.alloc, dom_bytes: copy, dom_records: copy,
    dom_data: (p, n) => new Float64Array(wasm.memory.buffer, p, n).set(engine.data().subarray(0, n)),
    dom_context: layer => target(screen.context(layer)),
    dom_lighter: () => { ctx.globalCompositeOperation = 'lighter'; },
    dom_select: (p, n) => { node = el(read(p, n)); },
    dom_width: () => node.clientWidth, dom_height: () => node.clientHeight,
    dom_hidden: value => { node.hidden = !!value; },
    dom_session: value => doc.body.toggleAttribute('data-online-room', !!value),
    dom_invite(p, n) {
      const url = n ? new URL(read(p, n), doc.baseURI).href : '';
      if (node.value !== url) node.value = url;
    },
    dom_label(p, n) {
      const label = read(p, n);
      if (node.textContent !== label) node.textContent = label;
    },
    dom_attribute(p, n, v, size) {
      if (size) node.setAttribute(read(p, n), read(v, size));
      else node.removeAttribute(read(p, n));
    },
    dom_bind(p, n) {
      const action = read(p, n);
      node.onclick ??= () => { if (activate(action)) dispatch(action); };
    },
    dom_target(x, y, w, h, disabled) {
      Object.assign(node.style, { left: `${x}px`, top: `${y}px`, width: `${w}px`, height: `${h}px` });
      node.disabled = !!disabled;
    },
    dom_dialog(w, h, portrait) {
      el('online-panel').toggleAttribute('data-portrait', !!portrait);
      Object.assign(el('room').style, { width: `${w}px`, height: `${h}px` });
    },
    dom_active: () => node.matches(':active'), dom_hover: () => node.matches(':hover'),
    dom_focus: () => node.matches(':focus-visible'),
    dom_resize(w, h, density) {
      ctx.canvas.width = w;
      ctx.canvas.height = h;
      target(ctx);
      ctx.setTransform(density, 0, 0, density, 0, 0);
    },
    dom_clear: (w, h) => ctx.clearRect(0, 0, w, h),
    dom_schedule: bar => win.requestAnimationFrame(bar ? toolbar.tick : modal.tick),
    canvas_alpha: a => { ctx.globalAlpha = a; },
    canvas_ink: rgb => { ctx.fillStyle = ctx.strokeStyle = color(rgb); },
    canvas_stroke: w => { ctx.lineWidth = w; ctx.stroke(); },
    canvas_dash: (a, b, offset) => { ctx.setLineDash(a || b ? [a, b] : []); ctx.lineDashOffset = offset; },
    canvas_arc: (x, y, r) => ctx.arc(x, y, r, 0, 2 * Math.PI),
    canvas_radial: (x, y, r) => { gradient = ctx.createRadialGradient(x, y, 0, x, y, r); },
    canvas_linear: w => { gradient = ctx.createLinearGradient(0, 0, w, 0); },
    canvas_stop: (at, rgb, a) => gradient.addColorStop(at, color(rgb) + a.toString(16).padStart(2, '0')),
    canvas_gradient: () => { ctx.fillStyle = gradient; },
    canvas_image: (id, x, y, w, h, dx, dy, dw, dh) => ctx.drawImage(images[id], x, y, w, h, dx, dy, dw, dh),
    canvas_path(p, n, stroke) {
      ctx.lineCap = 'round';
      const path = new Path2D(read(p, n));
      if (stroke) { ctx.lineWidth = stroke; ctx.stroke(path); } else ctx.fill(path);
    },
    canvas_font(p, n, size, weight, align, tracking) {
      ctx.font = `${weight} ${size}px ${read(p, n)}`;
      ctx.letterSpacing = `${tracking}px`;
      ctx.textAlign = ['left', 'center', 'right'][align];
    },
    canvas_text(p, n, x, y, w, stroke) {
      const label = read(p, n);
      ctx.fillText(label, x, y, w);
      if (stroke) { ctx.lineWidth = stroke; ctx.strokeText(label, x, y, w); }
    },
  };
  // --allow-undefined also exposes the toolkit's unused desktop backend.
  // ui.web.Surface must never dispatch to it.
  for (const { name } of WebAssembly.Module.imports(module)) {
    const method = name.match(/^canvas_call_(\w+)$/)?.[1];
    if (method) env[name] = (...args) => ctx[method](...args);
    else if (name.startsWith('blood_ui_') || (!screen && !env[name])) env[name] = () => { throw Error(`Unexpected call: ${name}`); };
  }
  const io = binding(module, 65536, env);
  const { wasm, alloc, put, write } = io;
  function open(id, bar) {
    const handle = wasm.panel_open(1, 1, reduced.matches);
    if (!handle) throw Error('Could not open Blood UI');
    const container = el(id), context = container.querySelector('canvas').getContext('2d');
    const hover = win.matchMedia('(hover: hover)');
    for (const type of ['pointerover', 'pointerout', 'focusin', 'focusout', 'pointerdown', 'pointerup', 'pointercancel']) {
      container.addEventListener(type, () => wasm.panel_invalidate(handle));
    }
    return {
      handle,
      show(fields) {
        target(context);
        if (!wasm.panel_show(handle, performance.now(), bar, win.devicePixelRatio, reduced.matches, ...write(fields))) {
          throw Error('Blood UI rejected the frame');
        }
      },
      tick(now) {
        target(context);
        wasm.panel_tick(handle, now, hover.matches, reduced.matches);
      },
    };
  }
  const records = alloc(wasm.panel_display_size());
  if (!doc) return { ...io, target, records, images };
  const modal = open('room', false), toolbar = open('toolbar', true);
  const status = el('status'), online = el('online-status');
  function activate(key) {
    return !!wasm.panel_press((visible ? modal : toolbar).handle, performance.now(), ...put(key));
  }
  function updateToolbar() {
    toolbar.show({
      screen: 'toolbar', online: el('online').textContent, fullscreen: el('fullscreen').title,
      state: status.dataset.state, notice: status.textContent, session: online.hidden ? '' : online.textContent,
    });
  }
  return {
    updateToolbar, activate, wasm, records, alloc,
    show(fields) {
      visible = fields.screen && fields;
      modal.show(fields);
      updateToolbar();
    },
    resize() { if (visible) modal.show(visible); updateToolbar(); },
    onAction(callback) { dispatch = callback; },
  };
}
