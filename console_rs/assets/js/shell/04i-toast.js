// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* One short message after an action, at the same place on every screen: window.fdaiToast("저장했습니다.").
       A second message replaces the first. A long one stays longer. The same words twice in a row show once.
       A failure that the reader has to act on belongs into the page (window.fdaiPageProblem), not here.
       { href, label } as the second value adds one link behind the words. */
    (() => {
      let last = "", at = 0, timer = 0;
      window.fdaiToast = (message, link) => {
        const said = String(message ?? "").trim();
        const text = (typeof window.fdaiV1I18n?.t === "function" ? String(window.fdaiV1I18n.t(said)) : said).replace(/([다요])$/, "$1.");
        if (!text || (text === last && Date.now() - at < 800)) return;
        last = text;
        at = Date.now();
        let box = document.getElementById("fdaiToast");
        if (!box) {
          box = document.createElement("div");
          box.id = "fdaiToast";
          box.className = "fdai-toast";
          box.setAttribute("role", "status");
          box.setAttribute("aria-live", "polite");
          document.body.appendChild(box);
        }
        box.textContent = text;
        if (link?.href) {
          const way = document.createElement("a");
          way.href = link.href;
          way.textContent = link.label;
          way.setAttribute("data-i18n-skip", "");
          box.append(" ", way);
        }
        box.hidden = false;
        window.clearTimeout(timer);
        timer = window.setTimeout(() => { box.hidden = true; }, link?.href ? 12000 : Math.min(9000, Math.max(3200, text.length * 80)));
      };
      window.fdaiShowToast = window.fdaiToast;
    })();
