import { SEAT_TOKEN, tokenHash } from "./http.js";
import { instantiate } from "../../web/codec.js";

const systemClock = { now: () => Date.now(), setTimeout, clearTimeout };
const encoder = new TextEncoder();

// Bound work before parsing. A hello crosses the Wasm boundary only as a
// digest; no client-supplied field can become a host action or socket ID.
async function frame(message) {
  if (typeof message !== "string") return { action: "binary" };
  if (message.length > 8192 || encoder.encode(message).length > 8192) return { action: "oversize" };
  let body;
  try { body = JSON.parse(message); } catch { return { action: "message" }; }
  if (typeof body?.type !== "string") return { action: "message" };
  if (body.type !== "hello") return { action: "message", value: JSON.stringify(body) };
  const valid = body.v === 1 && typeof body.token === "string" && SEAT_TOKEN.test(body.token);
  return { action: "message", value: '{"type":"hello"}', digest: valid ? await tokenHash(body.token) : "" };
}

export class Room {
  sockets = new Map();
  ids = new WeakMap();
  next = 0;
  timer = null;

  constructor(ctx, module, clock = systemClock) {
    this.ctx = ctx;
    this.clock = clock;
    this.storage = ctx.storage;
    this.tail = ctx.blockConcurrencyWhile(async () => {
      const [record, alarm] = await Promise.all([this.storage.get("room"), this.storage.getAlarm()]);
      const peers = [];
      for (const socket of ctx.getWebSockets()) {
        const session = socket.deserializeAttachment();
        if (session && socket.readyState === 1) peers.push({ id: this.register(socket), session });
      }
      this.run = instantiate(module).server(record && { record, peers, alarm });
    });
  }

  register(socket) {
    const id = ++this.next;
    this.ids.set(socket, id);
    this.sockets.set(id, socket);
    return id;
  }

  // Serialize hashing, simulation and storage. Publish only after the
  // durable write completes; a failed write invalidates this live instance.
  event(event, socket, message) {
    this.tail = this.tail.then(async () => {
      if (event.action === "alarm") event.alarm = await this.storage.getAlarm();
      if (event.action === "message") event = await frame(message);
      const id = event.action === "open" ? this.next + 1 : this.ids.get(socket) ?? 0;
      const fx = this.run({ ...event, id, now: this.clock.now() });
      const writes = [];
      if (fx.closed) writes.push(this.storage.deleteAll());
      if (fx.save) writes.push(this.storage.put("room", fx.save));
      if (fx.set_alarm) writes.push(fx.alarm === null ? this.storage.deleteAlarm() : this.storage.setAlarm(fx.alarm));
      if (writes.length) await Promise.all(writes);
      if (fx.status === 101) {
        this.ctx.acceptWebSocket(socket);
        this.register(socket);
      }
      if (fx.attachment && socket.readyState === 1) socket.serializeAttachment(fx.attachment);
      for (const { id, close, code, text, reason } of fx.packets) {
        const ws = this.sockets.get(id);
        if (!ws) continue;
        if (text) try { ws.send(text); } catch { /* Runtime reports socket errors. */ }
        if (!close) continue;
        this.sockets.delete(id);
        if (ws.readyState === 1) ws.serializeAttachment(null);
        try { code ? ws.close(code, reason) : ws.close(); } catch { /* Already closing. */ }
      }
      if (fx.set_timer) {
        this.clock.clearTimeout(this.timer);
        if (fx.tick !== null) this.timer = this.clock.setTimeout(() => {
          void this.event({ action: "tick", timer: fx.tick }).catch(() => console.error("Online room tick failed."));
        }, Math.max(0, fx.tick - this.clock.now()));
      }
      return fx.status;
    });
    return this.tail.catch(error => {
      this.ctx.abort?.("Room update failed.");
      throw error;
    });
  }

  create(room, digest) { return this.event({ action: "create", value: room, digest }); }
  open(socket, ip) { return this.event({ action: "open", value: ip }, socket); }
  message(socket, message) { return this.event({ action: "message" }, socket, message); }
  alarm() { return this.event({ action: "alarm" }); }

  disconnected(socket, code, reason) { return this.event({ action: "disconnect", code, value: reason }, socket); }
}
