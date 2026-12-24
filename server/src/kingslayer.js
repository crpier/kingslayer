import online from "./index.js";
export { OnlineRoom } from "./index.js";

// Keep HTTPS enforcement scoped to this Worker, independent of zone settings.
export default {
  fetch(request, env) {
    const url = new URL(request.url);
    if (url.protocol === "http:" && url.hostname === "kingslayer.crispier.me") {
      url.protocol = "https:";
      return Response.redirect(url, 308);
    }
    if (url.pathname.startsWith("/api/")) return online.fetch(request, env);
    return env.ASSETS.fetch(request);
  },
};
