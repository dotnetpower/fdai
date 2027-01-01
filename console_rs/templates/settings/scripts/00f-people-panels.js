// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/* FDAI Console v1 - Settings: general, AI models, people and access, integrations.
 *
 * Keeps the last answers of these screens, draws their figures and lists with the shared parts
 * (window.FdaiParts) and describes every item for the detail drawer. The scripts that read the APIs
 * hand their answers over: set(name, answer) and fail(name, answer, retry). A screen adds itself with
 * screen(panelId, { draw, describe }); 00g to 00i hold the screens.
 */
(function () {
  "use strict";

  const byId = (id) => document.getElementById(id);
  const parts = () => window.FdaiParts;
  const t = (ko, en) => (parts() ? parts().tx(ko, en) : window.fdaiV1I18n?.t ? window.fdaiV1I18n.t(ko, en) : ko);
  const src = {}; // name: { status: "ready" | "failed", data, error, retry }
  const screens = {}; // panel id: { sources, draw, describe }
  let started = false;

  const data = (name) => (src[name] && src[name].status === "ready" ? src[name].data : null);
  const waiting = (name) => !src[name];
  const failed = (name) => (src[name] && src[name].status === "failed" ? src[name] : null);

  function el(tag, cls, ...kids) {
    const node = document.createElement(tag);
    if (cls) node.className = cls;
    node.append(...kids.filter((k) => k != null && k !== ""));
    return node;
  }

  function figures(id, items) {
    const box = byId(id);
    if (!box) return;
    const node = parts().figures(items);
    items.forEach((f, i) => {
      if (!f.loading) return;
      const value = node.children[i].querySelector(".fp-figure-value");
      value.classList.remove("is-unmeasured");
      value.replaceChildren(el("i", "cs-skeleton sl-figure-wait"));
      value.setAttribute("aria-label", t("확인하는 중", "Checking"));
    });
    box.replaceChildren(node);
  }

  const num = (n) => Number(n).toLocaleString();
  const count = (n) => t(`${num(n)}개`, num(n));
  const duration = (ms) => (ms == null || !Number.isFinite(Number(ms)) ? "" : Number(ms) >= 1000 ? t(`${(ms / 1000).toFixed(1)}초`, `${(ms / 1000).toFixed(1)} s`) : t(`${Math.round(ms)}ms`, `${Math.round(ms)} ms`));
  const when = (raw) => (raw ? window.fdaiSetupView.when(raw) : "");

  /* One line above the screen. It shows only when a read failed; a normal answer needs no notice. */
  function notice(id, text) {
    const node = byId(id);
    if (!node) return;
    node.hidden = !text;
    node.textContent = text || "";
  }

  function draw(panelId) {
    if (started && parts()) screens[panelId]?.draw();
  }
  const drawFor = (name) => Object.keys(screens).filter((id) => screens[id].sources.includes(name)).forEach(draw);

  function set(name, answer) {
    src[name] = { status: "ready", data: answer };
    drawFor(name);
    if (started) parts()?.drawer.freshen(); // an open drawer shows what was just saved
  }
  function fail(name, error, retry) {
    if (src[name] && src[name].status === "ready") return; // the last good answer stays on the screen
    src[name] = { status: "failed", error, retry };
    drawFor(name);
  }

  function screen(panelId, spec) {
    screens[panelId] = spec;
  }

  function start() {
    if (started || !parts()) return;
    started = true;
    Object.keys(screens).forEach(draw);
    ["fdai:locale-change", "fdai:i18n-ready", "fdai:timezone-change"].forEach((name) => window.addEventListener(name, () => Object.keys(screens).forEach(draw)));
    // A link to a folded card opens it.
    const openTarget = () => {
      const id = decodeURIComponent(location.hash.slice(1));
      const target = id && /^[\w-]+$/.test(id) ? byId(id) : null;
      const fold = target?.closest("details.sl-fold");
      if (!fold) return;
      fold.open = true;
      target.scrollIntoView({ block: "start" });
    };
    window.addEventListener("hashchange", openTarget);
    openTarget();
  }

  window.fdaiPeoplePanels = {
    set, fail, screen, notice, figures, el, t, num, count, duration, when, data, waiting, failed,
    redraw: draw,
    parts,
    owns: (panelId) => Boolean(screens[panelId]),
    // What the detail drawer says about an item, or null when its row is described elsewhere.
    describe: (panelId, itemId, row) => (screens[panelId] ? screens[panelId].describe(itemId, row) : null),
  };

  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", start, { once: true });
  else start();
})();
