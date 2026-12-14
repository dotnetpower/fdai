/**
 * History API client router for unique deck URLs (`/decks/:deckId?slide=N&view=single|grid`).
 * Preserves active deck, slide index, and view mode across browser refreshes and Back/Forward navigation.
 */

export function parseRoute(loc = window.location) {
  const pathname = String(loc?.pathname ?? "/");
  const match = pathname.match(/^\/decks\/([^/]+)\/?$/);
  if (!match) {
    return { view: "home", deckId: null, slideIndex: 0, viewMode: "single" };
  }
  const deckId = decodeURIComponent(match[1]);
  const params = new URLSearchParams(loc?.search ?? "");
  const rawSlide = Number(params.get("slide") ?? "1");
  const slideIndex = Number.isFinite(rawSlide) && rawSlide >= 1 ? Math.floor(rawSlide) - 1 : 0;
  const viewMode = params.get("view") === "grid" ? "grid" : "single";
  return { view: "editor", deckId, slideIndex, viewMode };
}

function buildDeckUrl(deckId, { slideIndex = 0, viewMode = "single" } = {}) {
  const params = new URLSearchParams();
  if (slideIndex > 0) params.set("slide", String(slideIndex + 1));
  if (viewMode === "grid") params.set("view", "grid");
  const qs = params.toString();
  return `/decks/${encodeURIComponent(deckId)}${qs ? `?${qs}` : ""}`;
}

export function navigateToHome({ replace = false } = {}) {
  const target = "/";
  if (window.location.pathname === "/" && !window.location.search) return;
  if (replace) window.history.replaceState({ view: "home" }, "", target);
  else window.history.pushState({ view: "home" }, "", target);
}

export function navigateToDeck(deckId, { slideIndex = 0, viewMode = "single", replace = false } = {}) {
  if (!deckId) return;
  const target = buildDeckUrl(deckId, { slideIndex, viewMode });
  const current = `${window.location.pathname}${window.location.search}`;
  if (current === target) return;
  const stateObj = { view: "editor", deckId, slideIndex, viewMode };
  if (replace) window.history.replaceState(stateObj, "", target);
  else window.history.pushState(stateObj, "", target);
}

export function syncSlideUrl(deckId, slideIndex = 0, viewMode = "single") {
  if (!deckId) return;
  navigateToDeck(deckId, { slideIndex, viewMode, replace: true });
}

export function watchPopState(handler) {
  const listener = () => handler(parseRoute());
  window.addEventListener("popstate", listener);
  return () => window.removeEventListener("popstate", listener);
}
