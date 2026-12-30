// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    // Lists of records with a search, filters in the address and one drawer for each row.
    // Included after shared/screen-kit.js. Styles: shared/record-kit.css.
    const rcParam = (name) => window.FdaiUrlState?.getParam?.(name, "") || "";
    /** One filter of a screen kept in the address: rcPick(state, "kind", keys) reads it back. */
    const rcPick = (state, name, allowed, key = name) => {
      const raw = rcParam(key);
      state[name] = !allowed || allowed.includes(raw) ? raw || "all" : "all";
    };
    const rcCount = (shown, all) => (shown === all ? gcTx(`${gcNum(all)}개`, gcNum(all)) : gcTx(`${gcNum(all)}개 중 ${gcNum(shown)}개`, `${gcNum(shown)} of ${gcNum(all)}`));
    const rcHas = (q, ...texts) => !q || texts.join(" ").toLowerCase().includes(q.toLowerCase());
    const rcCode = (data, title, label) => {
      const text = JSON.stringify(data, null, 2);
      const kit = window.FdaiCodeBlock || window.fdaiCodeHighlight;
      return gcEl("details", { className: "drawer-tech-details" }, gcEl("summary", null, label),
        kit?.createBlock ? kit.createBlock(text, "json", { title, maxHeight: "260px", compact: true, copyable: true }) : gcEl("pre", { className: "rc-code" }, text));
    };

    /** A list whose search box stays in place while its rows change: typing Korean breaks off when the box is drawn again. */
    function rcListCard({ title, end, tools, chips, draw, note }) {
      const count = gcEl("span", { className: "fp-count", role: "status" });
      const body = gcEl("div", { className: "rc-body" });
      const rows = gcEl("div", { className: "gc-chip-rows" });
      const card = gcCard(title, { end }, gcEl("div", { className: "gc-tools" }, gcEl("div", { className: "fp-toolbar" }, tools), chips ? rows : null), body, note ? gcEl("p", { className: "gc-note" }, note) : null);
      card.querySelector("h3").after(count);
      const refresh = () => {
        const now = draw();
        count.textContent = now.count;
        if (chips) rows.replaceChildren(...chips());
        body.replaceChildren(...now.body);
      };
      refresh();
      return { card, refresh };
    }
    /** Choices of a filter with the number of rows behind each: rcOptions(all, defs, count). */
    const rcOptions = (all, defs, count) => [["all", all], ...Object.entries(defs).map(([key, def]) => [key, `${gcT(def.name || def)} (${gcNum(count(key))})`])];
    function rcNothing(title, reset) {
      const none = window.FdaiParts.state("empty", { title });
      none.append(window.FdaiParts.button({ label: gcTx("필터 초기화", "Reset filters"), onClick: reset }));
      return none;
    }
