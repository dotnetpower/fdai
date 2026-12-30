// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    // The sheet: everything of one tab on one page, grouped by subject, with a mark for the state of each thing.
    // Its bar has the states with their numbers on the left, and search and filters on the right. The states and the
    // search dim what does not match and leave it in place. A filter of the menu takes it off the sheet.
    const dot = (tone) => `<i class="sh-dot is-${tone}"></i>`;
    const SEV_TONE = { critical: "now", high: "warn", medium: "mid", low: "low" };
    const nameList = (names, most = 2) => `${names.slice(0, most).map(esc).join(", ")}${names.length > most ? T(` 외 ${num(names.length - most)}개`, ` and ${num(names.length - most)} more`) : ""}`;
    const groupBy = (list, key) => {
      const groups = new Map();
      for (const o of list) { const k = key(o); if (!groups.has(k)) groups.set(k, []); groups.get(k).push(o); }
      return [...groups];
    };
    /** One thing of a sheet: `{ id, tone, title, n }`. `state` and `why` are said when the pointer rests on it. */
    const cell = (o) => `<button type="button" class="sh-cell is-${o.tone}${o.dim ? " is-dim" : ""}" data-open="${esc(o.id)}" aria-expanded="${st.open === o.id}" title="${esc([o.title, o.state, o.why].filter(Boolean).join("\n"))}">${dot(o.tone)}<span>${esc(o.title)}</span><em>${esc(o.n || "")}</em></button>`;
    const FIRST_CELLS = 12;
    /** `groups` is a list of `{ key, name, note, list }`. A long group shows its first things, the matches before the others. */
    function sheet(groups) {
      const filled = groups.filter((g) => g.list.length);
      if (!filled.some((g) => g.list.some((o) => !o.dim))) return `<div class="rx-list">${nothing()}</div>`;
      return `<div class="sh-sheet">${filled.map((g, i) => {
        const first = [...g.list].sort((a, b) => Boolean(a.dim) - Boolean(b.dim)).slice(0, FIRST_CELLS), hidden = g.list.some((o) => o.id === st.open) && !first.some((o) => o.id === st.open);
        const list = st.all[`s:${g.key}`] || g.list.length <= FIRST_CELLS + 2 || hidden ? g.list : first, rest = g.list.length - list.length;
        return `<section style="--glide:sheet-${i}"><h3>${esc(g.name)}${g.note ? `<small>${esc(g.note)}</small>` : ""}</h3>${list.map(cell).join("")}${rest ? `<button type="button" class="sh-more" data-sheet-more="${esc(g.key)}">${T(`${num(rest)}개 더 보기`, `Show ${num(rest)} more`)}</button>` : ""}</section>`;
      }).join("")}</div>`;
    }
    /** The states of a sheet: `[key, tone, name, number]`. A click shows one of them, a second click all again. */
    const legend = (label, items, attribute, picked) => `<div class="sh-legend" role="group" aria-label="${esc(label)}">${items.filter(([k, , , n]) => n || picked === k).map(([k, tone, name, n]) => `<button type="button" ${attribute(k)} aria-pressed="${picked === k}">${dot(tone)}${name}<b>${num(n)}</b></button>`).join("")}</div>`;
    /** The less used filters, behind one button that says how many are set. It stays open while a filter is chosen. */
    const filterMenu = (html, set) => { const n = set.filter(Boolean).length; return `<details class="rx-menu rx-filter"${st.filters ? " open" : ""}><summary class="rx-btn is-quiet">${T("필터", "Filters")}${n ? `<em>${n}</em>` : ""}</summary><div>${html}</div></details>`; };
    const bar = (left, ...tools) => `<div class="sh-bar">${left}<span class="sh-tools">${tools.join("")}</span></div>`;

    let glides = 0;
    /** Opening and closing a detail moves the sheet to its new place instead of jumping. */
    function glide(run) {
      const top = document.documentElement;
      if (!document.startViewTransition || matchMedia("(prefers-reduced-motion:reduce)").matches) return run();
      const mine = (glides += 1), over = () => { if (mine === glides) top.classList.remove("rx-glide"); };
      top.classList.add("rx-glide");
      const move = document.startViewTransition(run);
      // A second click ends the first movement early. That is no error.
      move.ready.catch(() => {});
      move.finished.then(over, over);
      return undefined;
    }
