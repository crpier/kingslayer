export const ONLINE_PATH = "/api/online";
export const ROOM_ID = /^[a-f0-9]{32}$/;
export const SEAT_TOKEN = /^[a-f0-9]{64}$/;
export const CREATE_BYTES = 256;

export function isObject(value) {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

export function allowedOrigin(origin) {
  return typeof origin === "string" && (
    origin === "https://kingslayer.crispier.me" ||
    origin === "https://chess3.crispier.me" ||
    /^https:\/\/(?:[a-z0-9-]+\.)*chess3-cea\.pages\.dev$/.test(origin) ||
    /^http:\/\/(?:localhost|127\.0\.0\.1):[0-9]{1,5}$/.test(origin)
  );
}

export function json(value, status = 200, headers = {}) {
  return Response.json(value, {
    status,
    headers: { "Cache-Control": "no-store", ...headers },
  });
}

export function problem(status, message, headers) {
  return json({ message }, status, headers);
}

export function isUpgrade(request) {
  return request.headers.get("Upgrade")?.toLowerCase() === "websocket";
}

export class RequestProblem extends Error {
  constructor(status, message) {
    super(message);
    this.status = status;
  }
}

// Check the length while streaming as Content-Length can be missing.
export async function readCreateToken(request) {
  if (request.headers.get("Content-Type")?.split(";")[0].trim().toLowerCase() !== "application/json") {
    throw new RequestProblem(415, "Expected application/json.");
  }
  if (Number(request.headers.get("Content-Length")) > CREATE_BYTES) {
    throw new RequestProblem(413, "Request body is too large.");
  }
  if (!request.body) throw new RequestProblem(400, "Expected a room creation token.");
  const reader = request.body.getReader();
  const bytes = new Uint8Array(CREATE_BYTES);
  let length = 0;
  try {
    for (;;) {
      const { value, done } = await reader.read();
      if (done) break;
      if (length + value.byteLength > CREATE_BYTES) {
        void reader.cancel().catch(() => {});
        throw new RequestProblem(413, "Request body is too large.");
      }
      bytes.set(value, length);
      length += value.byteLength;
    }
  } finally {
    reader.releaseLock();
  }
  let body;
  try {
    body = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes.subarray(0, length)));
  } catch {
    throw new RequestProblem(400, "Expected a JSON body.");
  }
  if (!isObject(body) || typeof body.token !== "string" || !SEAT_TOKEN.test(body.token)) {
    throw new RequestProblem(400, "Expected a 64-digit lowercase hexadecimal token.");
  }
  return body.token;
}

export function hex(bytes) {
  return Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");
}

export async function tokenHash(token) {
  return hex(new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(token))));
}
