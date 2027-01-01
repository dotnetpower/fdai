// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/* Dashboard: what is still not connected, for the people who can connect it. It is not shown when everything is
 * connected, when nothing could be read, or after a person hid it. A complete setup is asked again once a day. */
(function () {
  "use strict";
  const KEY = "fdai-setup-card";
  const DAY = 24 * 60 * 60 * 1000;
  const kept = () => { try { return JSON.parse(localStorage.getItem(KEY) || "{}") || {}; } catch (_e) { return {}; } };
  const keep = (value) => { try { localStorage.setItem(KEY, JSON.stringify(value)); } catch (_e) { /* the card comes back next time */ } };
  const box = () => document.getElementById("ovDashSetup");
  let got = null;

  function draw() {
    const node = box(), kit = window.fdaiSetupStart, P = window.FdaiParts;
    if (!node || !got) return;
    const states = kit.judge(got);
    const left = Object.keys(states).filter((key) => ["off", "part"].includes(states[key].state));
    node.hidden = !left.length || !kit.mayChange(got) || Boolean(kept().hidden);
    if (node.hidden) return;
    const rows = left.map((key) => ({ title: kit.name(key), sub: states[key].line, badge: states[key].state === "part" ? P.badge(P.tx("일부만", "Partly"), "sre") : P.badge(P.tx("연결 안 함", "Not connected"), "neutral"), href: `${kit.URL}&open=${key}` }));
    document.getElementById("ovDashSetupList").replaceChildren(P.list(rows));
  }

  async function read() {
    const node = box(), last = kept();
    if (!node || !window.fdaiSetupStart || last.hidden || Date.now() - (last.complete || 0) < DAY || node.closest(".panel-view")?.hidden) return;
    got = await window.fdaiSetupStart.load();
    if (Object.values(window.fdaiSetupStart.judge(got)).every((s) => s.state === "on")) keep({ complete: Date.now() });
    draw();
  }

  function start() {
    if (!box()) return;
    document.getElementById("ovDashSetupHide")?.addEventListener("click", () => {
      keep({ hidden: true });
      box().hidden = true;
      window.fdaiToast?.(window.FdaiParts.tx("숨겼습니다. 설정의 'FDAI 준비하기'에서 언제든 볼 수 있습니다.", "Hidden. “Get FDAI ready” in the settings always shows it."));
    });
    window.addEventListener("fdai:locale-change", draw);
    window.setTimeout(read, 2500); // the numbers of the dashboard come first
  }
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", start, { once: true });
  else start();
})();
