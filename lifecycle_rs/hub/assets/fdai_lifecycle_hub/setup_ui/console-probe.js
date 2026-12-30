// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Runs in a hidden frame of the setup wizard and reports whether this browser reaches the new
// installation. The answer stays unreadable (no-cors): only "an answer came back" is known.
(() => {
  const { origin } = document.body.dataset;
  const report = ok => window.parent.postMessage({ fdaiConsoleProbe: ok ? "ok" : "fail" }, window.location.origin);
  if (!origin) { report(false); return; }
  fetch(`${origin}/healthz`, { mode: "no-cors", cache: "no-store", credentials: "omit", signal: AbortSignal.timeout(12000) })
    .then(() => report(true), () => report(false));
})();
