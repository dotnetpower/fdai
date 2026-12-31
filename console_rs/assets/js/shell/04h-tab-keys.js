// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* One keyboard for every row of tabs (role=tablist with role=tab), so that no screen needs its own.
         Tab            goes to the chosen tab, and with the next press past the row
         Left, Right    choose the neighbour (Up and Down when the row stands upright), Home and End the outer ones
       The focus stays on the chosen tab, also when the screen draws the row again.
       A screen with its own keys keeps them: this only acts when nothing has moved yet.
       Checked by console_rs/tests/screen_standard_browser.check.cjs. */
    (() => {
      const tabsOf = (list) => [...list.querySelectorAll("[role=tab]")].filter((tab) =>
        tab.closest("[role=tablist]") === list && !tab.disabled && tab.getClientRects().length > 0);
      const chosen = (tabs) => tabs.find((tab) => tab.getAttribute("aria-selected") === "true");
      const lists = () => [...document.querySelectorAll("[role=tablist]")].filter((list) => list.getClientRects().length > 0);
      let plan = null, turn = 0;

      function oneStop() {
        for (const list of lists()) {
          const tabs = tabsOf(list);
          const stop = tabs.find((tab) => tab === document.activeElement) || chosen(tabs) || tabs[0];
          tabs.forEach((tab) => { const at = tab === stop ? 0 : -1; if (tab.tabIndex !== at) tab.tabIndex = at; });
        }
      }

      window.addEventListener("pointerdown", () => { turn += 1; }, true);
      window.addEventListener("keydown", (ev) => {
        plan = null;
        turn += 1;
        if (ev.key === "Tab") { oneStop(); return; }
        if (ev.altKey || ev.ctrlKey || ev.metaKey || ev.shiftKey || ev.isComposing) return;
        const tab = ev.target.closest?.("[role=tab]");
        const list = tab?.closest("[role=tablist]");
        if (!list) return;
        const tabs = tabsOf(list), at = tabs.indexOf(tab);
        const upright = list.getAttribute("aria-orientation") === "vertical";
        const to = { [upright ? "ArrowDown" : "ArrowRight"]: at + 1, [upright ? "ArrowUp" : "ArrowLeft"]: at - 1,
          Home: 0, End: tabs.length - 1 }[ev.key];
        if (at < 0 || tabs.length < 2 || to === undefined) return;
        plan = { tab, list, place: lists().indexOf(list), next: tabs[(to + tabs.length) % tabs.length], was: chosen(tabs) };
      }, true);

      window.addEventListener("keydown", (ev) => {
        const p = plan;
        plan = null;
        if (!p) return;
        const untouched = !ev.defaultPrevented && p.list.isConnected && document.activeElement === p.tab
          && chosen(tabsOf(p.list)) === p.was;
        ev.preventDefault();
        if (untouched && p.next !== p.tab) { p.next.focus(); p.next.click(); }
        // A screen that draws its tabs again, also a moment later with new data, loses the focus. It goes back
        // to the chosen tab, unless the reader has moved on.
        const until = performance.now() + 1500, mine = ++turn;
        const back = () => {
          if (mine !== turn) return;
          if (!document.activeElement || document.activeElement === document.body) {
            const list = p.list.isConnected ? p.list : (p.list.id && document.getElementById(p.list.id)) || lists()[p.place];
            if (list) chosen(tabsOf(list))?.focus({ preventScroll: true });
          }
          if (performance.now() < until) requestAnimationFrame(back);
        };
        back();
      });
    })();
