export function onRequest({ request, env }) {
  if (!env.ONLINE) return new Response("Online play is unavailable.", { status: 503 });
  return env.ONLINE.fetch(request);
}
