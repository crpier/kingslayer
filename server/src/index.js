import { DurableObject } from "cloudflare:workers";
import { createEngine } from "./engine.js";
import {
  allowedOrigin, hex, isUpgrade, json, ONLINE_PATH, problem, readCreateToken,
  RequestProblem, ROOM_ID, SEAT_TOKEN, tokenHash,
} from "./http.js";
import { Room } from "./room.js";

export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    if (url.pathname !== ONLINE_PATH) return problem(404, "Not found.");
    const origin = request.headers.get("Origin");
    if (!allowedOrigin(origin) || origin !== url.origin) {
      return problem(403, "This origin cannot use online play.");
    }

    // CF-Connecting-IP is set by the Cloudflare edge; localhost has a shared fallback.
    const key = request.headers.get("CF-Connecting-IP") || "local";
    if (request.method === "POST") {
      if (url.search) return problem(400, "Unexpected query parameters.");
      if (!(await env.CREATE_LIMIT.limit({ key })).success) {
        return problem(429, "Too many rooms created. Try again shortly.", { "Retry-After": "60" });
      }
      let token;
      try {
        token = await readCreateToken(request);
      } catch (error) {
        if (error instanceof RequestProblem) return problem(error.status, error.message);
        return problem(400, "Could not read the request body.");
      }
      const whiteHash = await tokenHash(token);
      for (let attempt = 0; attempt < 3; attempt++) {
        const room = hex(crypto.getRandomValues(new Uint8Array(16)));
        const response = await env.ROOMS.getByName(room).fetch("https://room.internal/create", {
          method: "PUT",
          body: JSON.stringify({ room, whiteHash }),
        });
        if (response.status === 201) return json({ room }, 201);
        if (response.status !== 409) break;
      }
      return problem(503, "Could not create a room. Try again.");
    }

    if (request.method === "GET") {
      if (!isUpgrade(request)) return problem(426, "A WebSocket upgrade is required.");
      const room = url.searchParams.get("room");
      if (!ROOM_ID.test(room ?? "") || [...url.searchParams].length !== 1) {
        return problem(400, "Invalid room ID.");
      }
      if (!(await env.CONNECT_LIMIT.limit({ key })).success) {
        return problem(429, "Too many connections. Try again shortly.", { "Retry-After": "10" });
      }
      // Return the upgrade directly: rebuilding the response would lose its socket.
      return env.ROOMS.getByName(room).fetch(request);
    }

    return problem(405, "Method not allowed.", { Allow: "GET, POST" });
  },
};

export class OnlineRoom extends DurableObject {
  constructor(ctx, env) {
    super(ctx, env);
    this.room = new Room(ctx, createEngine);
  }

  async fetch(request) {
    const url = new URL(request.url);
    if (request.method === "PUT" && url.pathname === "/create") {
      const { room, whiteHash } = await request.json();
      if (!ROOM_ID.test(room) || !SEAT_TOKEN.test(whiteHash)) return problem(400, "Invalid room.");
      return await this.room.create(room, whiteHash)
        ? new Response(null, { status: 201 })
        : problem(409, "Room already exists.");
    }
    if (request.method === "GET" && url.pathname === ONLINE_PATH && isUpgrade(request)) {
      const [client, server] = Object.values(new WebSocketPair());
      const status = await this.room.open(server, request.headers.get("CF-Connecting-IP") || "local");
      if (status === 404) return problem(404, "Room not found or expired.");
      if (status === 429) return problem(429, "Too many pending connections in this room.");
      return new Response(null, { status: 101, webSocket: client });
    }
    return problem(404, "Not found.");
  }

  webSocketMessage(socket, message) {
    return this.room.message(socket, message);
  }

  webSocketClose(socket, code, reason) {
    return this.room.disconnected(socket, code, reason);
  }

  webSocketError(socket) {
    return this.room.disconnected(socket);
  }

  alarm() {
    return this.room.alarm();
  }
}
