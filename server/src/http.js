export const SEAT_TOKEN = /^[a-f0-9]{64}$/;
export const hex = bytes => Array.from(bytes, byte => byte.toString(16).padStart(2, "0")).join("");
export const tokenHash = async token =>
  hex(new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(token))));

export function routeRequest(policy, request, env) {
  const url = new URL(request.url), origin = request.headers.get("Origin"), room = url.searchParams.get("room");
  return policy({
    site: env.SITE_ORIGIN, previews: env.PREVIEW_HOST,
    endpoint: url.pathname === "/api/online", method: request.method.length <= 8 ? request.method : "",
    origin: origin === url.origin && origin.length <= 512 ? origin : "",
    upgrade: request.headers.get("Upgrade")?.toLowerCase() === "websocket",
    query: !!url.search, count: url.searchParams.size, room: room?.length === 32 ? room : "",
  });
}

// Keep raw credentials out of Wasm. Breaking async iteration cancels the stream.
export async function readCreateToken(policy, { headers, body }) {
  const plan = policy({ stage: "headers", body: !!body,
    json: headers.get("Content-Type")?.split(";")[0].trim().toLowerCase() === "application/json",
    length: Math.min(Number(headers.get("Content-Length")) || 0, Number.MAX_SAFE_INTEGER) });
  if (plan.status) return plan;
  const bytes = new Uint8Array(plan.capacity);
  let length = 0, token;
  try {
    for await (const chunk of body) {
      if (length + chunk.byteLength > bytes.length) return policy({ stage: "overflow" });
      bytes.set(chunk, length);
      length += chunk.byteLength;
    }
  } catch { return policy({ stage: "stream" }); }
  try { token = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes.subarray(0, length)))?.token; }
  catch { return policy({ stage: "syntax" }); }
  if (typeof token !== "string" || !SEAT_TOKEN.test(token)) return policy({ stage: "invalid" });
  return { ...plan, token };
}
