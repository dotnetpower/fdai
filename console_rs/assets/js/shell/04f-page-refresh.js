// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* One refresh for every screen. The button sits in the page header ([data-page-refresh]).
       A page tells how its screens read again: window.fdaiPageRefresh = async () => result, where a result with
       ok: false means that the read failed. A screen with a read of its own marks a button [data-panel-refresh]:
       the header presses it, and the button itself is not shown a second time. */
    document.addEventListener("click", (ev) => {
      const btn = ev.target instanceof Element ? ev.target.closest("[data-page-refresh]") : null;
      if (!btn || btn.getAttribute("aria-busy") === "true") return;
      const say = (text) => showToast(text);
      window.FdaiParts.runBusy(btn, async () => {
        const own = [...document.querySelectorAll(".panel-view:not([hidden]) [data-panel-refresh]")].find((b) => !b.disabled);
        const started = Date.now();
        own?.click();
        const result = typeof window.fdaiPageRefresh === "function" ? await window.fdaiPageRefresh() : null;
        // A short answer still shows that the press arrived.
        await new Promise((done) => setTimeout(done, Math.max(0, 350 - (Date.now() - started))));
        if (result && result.ok === false && !result.aborted) say(tUi("불러오지 못했습니다. 잠시 후 다시 시도해 주세요.", "Could not load this. Please try again in a moment."));
        else say(tUi("새 내용으로 바꿨습니다.", "Refreshed."));
      });
    });

    /* The state of the connection in the page header, in the same words on every screen.
       state: checking | live | partial | late | retry | off. detail: one sentence for the tooltip. */
    window.fdaiPageState = (badge, state, detail) => {
      const node = typeof badge === "string" ? document.getElementById(badge) : badge;
      if (!node) return;
      const [tone, ko, en] = {
        checking: ["neutral", "연결 확인 중", "Checking"],
        live: ["live", "실시간", "Live"],
        partial: ["sre", "일부만 연결됨", "Partly connected"],
        late: ["sre", "갱신 지연", "Updates are late"],
        retry: ["sre", "다시 연결 중", "Reconnecting"],
        off: ["neutral", "연결 안 됨", "Not connected"],
      }[state] || ["neutral", "연결 확인 중", "Checking"];
      const text = tUi(ko, en);
      if (node.textContent.trim() !== text || !node.classList.contains(`tone-${tone}`)) {
        ["neutral", "live", "sre", "sec", "human"].forEach((t) => node.classList.toggle(`tone-${t}`, t === tone));
        const dot = document.createElement("span");
        dot.className = "cs-dot";
        node.replaceChildren(dot, document.createTextNode(text));
      }
      if (detail !== undefined) node.setAttribute("data-ut-tip", detail);
    };

    /* Why a read failed, in words a reader can act on and the same on every screen. res: { ok, status, timedOut }.
       The number of the answer stays out of the text; tooltips may carry it. */
    window.fdaiTrouble = (res) => {
      const status = Number(res?.status) || 0;
      const again = tUi("잠시 후 다시 시도해 주세요.", "Please try again in a moment.");
      if (res?.timedOut || status === 408 || status === 504) return `${tUi("답을 기다리다 멈췄습니다.", "The answer took too long.")} ${again}`;
      if (status === 401) return tUi("로그인이 끝났습니다. 다시 로그인해 주세요.", "Your sign-in has ended. Please sign in again.");
      if (status === 403) return tUi("이 내용을 볼 권한이 없습니다.", "You do not have access to this.");
      if (status >= 400) return `${tUi("서버가 답하지 않았습니다.", "The server did not answer.")} ${again}`;
      return `${tUi("서버에 연결할 수 없습니다.", "The server cannot be reached.")} ${again}`;
    };

    /* The one line that says a screen could not be read. It stands above the content of the screen, always in the
       same place and look, with one button to try again. text "" takes it away.
       opts.label and opts.tone change the badge, opts.retry the button ("null" leaves it out), opts.action its name. */
    window.fdaiPageProblem = (panel, text, opts = {}) => {
      const view = typeof panel === "string" ? document.querySelector(`.panel-view[data-panel-id="${CSS.escape(panel)}"]`) : panel;
      if (!view) return null;
      const old = view.querySelector(":scope > .fs-problem");
      if (!text) { old?.remove(); return null; }
      const strip = old || document.createElement("div");
      if (!old) {
        strip.className = "fs-problem";
        strip.setAttribute("role", "status");
        const badge = document.createElement("span");
        const copy = document.createElement("p");
        const again = document.createElement("button");
        again.type = "button";
        again.className = "cs-btn cs-btn-sm";
        again.setAttribute("data-action-surface", "none");
        again.addEventListener("click", (ev) => {
          ev.stopPropagation();
          const own = strip.fdaiRetry;
          if (own) window.FdaiParts.runBusy(again, own);
          else document.querySelector("[data-page-refresh]")?.click();
        });
        strip.append(badge, copy, again);
        view.prepend(strip);
      }
      const [badge, copy, again] = strip.children;
      badge.className = `cs-badge tone-${opts.tone || "sec"}`;
      const dot = document.createElement("span");
      dot.className = "cs-dot";
      badge.replaceChildren(dot, document.createTextNode(opts.label || tUi("불러오지 못함", "Not loaded")));
      if (copy.textContent !== text) copy.textContent = text;
      strip.fdaiRetry = typeof opts.retry === "function" ? opts.retry : null;
      again.textContent = opts.action || tUi("다시 시도", "Try again");
      again.hidden = opts.retry === null;
      return strip;
    };
