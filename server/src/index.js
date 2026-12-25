import { DurableObject } from "cloudflare:workers";
import engineModule from "../../target/chess3.wasm";
import { requestPolicy } from "../../web/codec.js";
import { hex, readCreateToken, routeRequest, tokenHash } from "./http.js";
import { Room } from "./room.js";

const policy = requestPolicy(engineModule);
const address = request => request.headers.get("CF-Connecting-IP") || "local";
const reply = ({ status, headers, message, room }) =>
  Response.json(message ? { message } : { room }, { status, headers });

export default {
  async fetch(request, env) {
    const route = routeRequest(policy, request, env);
    if (route.status) return reply(route);
    if (!(await env[route.limit].limit({ key: address(request) })).success) {
      return reply(policy({ stage: "limited", method: request.method }));
    }
    if (route.room) return env.ROOMS.getByName(route.room).fetch(request);
    let plan = await readCreateToken(policy, request);
    if (plan.status) return reply(plan);
    const digest = await tokenHash(plan.token);
    while (plan.attempt) {
      const room = hex(crypto.getRandomValues(new Uint8Array(16)));
      const result = await env.ROOMS.getByName(room).create(room, digest);
      plan = policy({ stage: "created", attempt: plan.attempt, room, result });
    }
    return reply(plan);
  },
};

export class OnlineRoom extends DurableObject {
  constructor(ctx, env) {
    super(ctx, env);
    this.room = new Room(ctx, engineModule);
  }
  create(room, digest) { return this.room.create(room, digest); }
  async fetch(request) {
    const route = routeRequest(policy, request, this.env);
    if (!route.room) return reply(route.status ? route : policy({ stage: "missing" }));
    const [client, server] = Object.values(new WebSocketPair());
    const result = await this.room.open(server, address(request));
    const plan = policy({ stage: "upgrade", result });
    return plan.status === 101 ? new Response(null, { status: 101, webSocket: client }) : reply(plan);
  }
  webSocketMessage(socket, message) { return this.room.message(socket, message); }
  webSocketClose(socket, code, reason) { return this.room.disconnected(socket, code, reason); }
  webSocketError(socket) { return this.room.disconnected(socket); }
  alarm() { return this.room.alarm(); }
}
