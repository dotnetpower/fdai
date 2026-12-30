// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Runs before every other script, because a request without a session can break a sign-in.
// Easy Auth answers a page request without a session with a new sign-in cookie, which replaces the
// one of a sign-in that is under way in another tab of the same browser. A script request gets a
// plain 403 without a cookie, so every request of this origin names itself as one.
(function () {
  "use strict";
  if (typeof window.fetch !== "function" || window.__fdaiSessionEnded !== undefined) return;
  const send = window.fetch.bind(window);
  const streams = new Set();
  window.__fdaiSessionEnded = false;

  // An open stream would connect again by itself, without the header. The pages open theirs again
  // on "fdai:session-restored".
  function closeStreams() {
    for (const stream of streams) {
      if (stream.readyState === 2) continue;
      stream.close();
      stream.dispatchEvent(new Event("error"));
    }
    streams.clear();
  }

  window.fetch = async function (input, init) {
    const request = input instanceof Request ? input : null;
    const url = new URL(request ? request.url : String(input), document.baseURI);
    if (url.origin !== window.location.origin) return send(input, init);
    const headers = new Headers((init && init.headers) || (request && request.headers) || undefined);
    if (!headers.has("X-Requested-With")) headers.set("X-Requested-With", "XMLHttpRequest");
    const response = await send(input, Object.assign({}, init, { headers }));
    // The Console itself never refuses a request without saying what the answer holds.
    const ended = response.status === 403
      && !response.headers.has("Content-Type")
      && response.headers.has("x-ms-middleware-request-id");
    if (ended) {
      window.__fdaiSessionEnded = true;
      closeStreams();
      if (typeof window.__fdaiNotifyAuthExpired === "function") window.__fdaiNotifyAuthExpired();
      return new Response(null, { status: 401, statusText: "Unauthorized" });
    }
    if (response.ok && window.__fdaiSessionEnded) {
      window.__fdaiSessionEnded = false;
      window.dispatchEvent(new Event("fdai:session-restored"));
    }
    return response;
  };

  // A live stream cannot carry the header, so none opens once the session has ended.
  if (typeof window.EventSource !== "function") return;
  window.EventSource = new Proxy(window.EventSource, {
    construct(Source, args) {
      if (!window.__fdaiSessionEnded) {
        for (const old of streams) if (old.readyState === 2) streams.delete(old);
        const stream = Reflect.construct(Source, args);
        streams.add(stream);
        return stream;
      }
      const closed = new EventTarget();
      Object.assign(closed, { url: String(args[0]), readyState: Source.CLOSED, close() {} });
      closed.addEventListener("error", (event) => {
        if (typeof closed.onerror === "function") closed.onerror(event);
      });
      setTimeout(() => closed.dispatchEvent(new Event("error")), 0);
      return closed;
    }
  });
})();
