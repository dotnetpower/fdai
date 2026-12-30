// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    // The screens that keep a record rather than a live state: owners, tools and supported functions.
    // They draw through shared/screen-kit.js. The other screens of this page read the owners and the tools too.
    /** The word tables of this page start out in Korean; the kit asks for both languages. */
    const gcPage = {
      en: isEnUi,
      svg(tag, attrs) {
        const node = document.createElementNS("http://www.w3.org/2000/svg", tag);
        Object.entries(attrs || {}).forEach(([name, value]) => node.setAttribute(name, String(value)));
        return node;
      },
      debounce,
      when: (raw, opts) => window.fdaiTimezone?.format?.(raw, opts) || formatLocalTime(raw, { withDate: true }),
      async fetch(slot, url) {
        panelAbortCtrls.get(slot)?.abort();
        const ctrl = new AbortController();
        panelAbortCtrls.set(slot, ctrl);
        try {
          const res = await fetch(url, { signal: ctrl.signal, headers: { Accept: "application/json" } });
          return { ok: res.ok, status: res.status, data: await res.json().catch(() => null) };
        } catch (_err) {
          return { ok: false, status: 0, data: null, aborted: ctrl.signal.aborted };
        } finally {
          if (panelAbortCtrls.get(slot) === ctrl) panelAbortCtrls.delete(slot);
        }
      },
      panel: () => activePanelId(),
      status(id, state, _source, at) {
        panelMeasurementState[id] = state;
        if (at) panelLastFetchedAt.set(id, at);
      },
      copy: (data, label, btn) => copyText(JSON.stringify(data, null, 2), label, btn),
      todo: (title, meta, btn) => addAgentsChecklistItem(title, meta?.detail || "", btn),
      icon: () => "",
    };
    /* @include: shared/screen-kit.js */
    /* @include: shared/record-kit.js */

    /** `?agent=thor` or `?item=thor` of an older link. */
    const rcAgentOf = (raw) => {
      const id = String(raw || "").trim().replace(/^agent:/i, "").toLowerCase();
      return AGENTS.find((a) => a.id === id || a.name.toLowerCase() === id) || null;
    };
    const rcAgentChips = (names) => gcEl("div", { className: "rc-agents" }, names.map((name) => AGENT_MAP[name]).filter(Boolean).map((a) => gcEl("a", { className: "cs-btn cs-btn-sm", href: Sel.buildUrl("agents", a.id), "data-action-surface": "navigate" }, gcEl("img", { src: `/agent-icons/${a.id}.svg`, alt: "" }), a.name)));
