// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

(function () {
  "use strict";

  const watermark = document.getElementById("fdai-licensing-watermark");
  if (!watermark) return;

  const refreshMs = 60_000;
  const requestMs = 5_000;
  let pending;
  let staleTimer;
  let deadline = 0;

  function raiseWatermark(openingDialog) {
    const visible = watermark.dataset.notice !== "none";
    if (!watermark.showPopover) return;
    try {
      if (watermark.matches(":popover-open")) watermark.hidePopover();
      // Outside a modal dialog the browser makes the watermark inert, even in the top layer.
      const dialog = visible && (openingDialog
        || Array.from(document.querySelectorAll("dialog:modal")).pop());
      const host = dialog || document.body;
      if (watermark.parentElement !== host) host.appendChild(watermark);
      if (!visible) {
        watermark.removeAttribute("popover");
        return;
      }
      watermark.setAttribute("popover", "manual");
      watermark.showPopover();
    } catch (_err) {
      watermark.removeAttribute("popover");
    }
  }

  function render(notice) {
    if (watermark.dataset.notice === notice) return;
    watermark.dataset.notice = notice;
    raiseWatermark();
  }

  async function refresh() {
    if (performance.now() >= deadline) render("not-activated");
    if (pending) return;
    const request = new AbortController();
    pending = request;
    const started = performance.now();
    const timeout = setTimeout(() => request.abort(), requestMs);
    try {
      // Reload bypasses the shared Console GET deduplicator and its in-memory cache.
      const response = await fetch("/api/v1/console/licensing/notice", {
        cache: "reload",
        credentials: "same-origin",
        redirect: "error",
        headers: { Accept: "application/json" },
        signal: request.signal
      });
      const body = response.ok ? await response.json() : null;
      const lifetime = body && Number.isFinite(body.valid_for_ms)
        ? Math.min(body.valid_for_ms, refreshMs + requestMs) : 0;
      const remaining = lifetime - (performance.now() - started);
      if (response.ok && body && typeof body.observed_at === "string" && body.observed_at
          && (body.notice === "none" || body.notice === "evaluation-ended")
          && !request.signal.aborted && remaining > 0) {
        clearTimeout(staleTimer);
        deadline = started + lifetime;
        staleTimer = setTimeout(() => render("not-activated"), remaining);
        render(body.notice);
        return;
      }
    } catch (_err) {
      // Failure cannot retain an earlier entitlement notice.
    } finally {
      clearTimeout(timeout);
      pending = undefined;
    }
    clearTimeout(staleTimer);
    deadline = 0;
    render("not-activated");
  }

  document.addEventListener("fullscreenchange", () => raiseWatermark());
  document.addEventListener("toggle", (event) => {
    if (event.target === watermark) return;
    if (event.target instanceof HTMLDialogElement) {
      raiseWatermark(event.target.matches(":modal") ? event.target : undefined);
    } else if (event.newState === "open") {
      raiseWatermark();
    }
  }, true);
  new MutationObserver(() => {
    if (!watermark.isConnected) raiseWatermark();
  }).observe(document.body, { childList: true, subtree: true });
  document.addEventListener("visibilitychange", () => {
    if (!document.hidden) void refresh();
  });
  window.addEventListener("pagehide", () => {
    if (pending) pending.abort();
    clearTimeout(staleTimer);
    deadline = 0;
    render("not-activated");
  });
  window.addEventListener("pageshow", (event) => {
    if (event.persisted) void refresh();
  });

  raiseWatermark();
  void refresh();
  setInterval(refresh, refreshMs);
}());
