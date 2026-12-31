// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    // The screens that list stored records: conversations and collected web pages.
    // They draw through shared/screen-kit.js and shared/record-kit.js.
    const gcPage = {
      en: () => evTx("ko", "en") === "en",
      svg: (tag, attrs) => mkSvg(tag, attrs),
      debounce,
      when: (raw, opts) => window.fdaiTimezone?.format?.(raw, opts) || safeFormatTimezone(raw, "full"),
      async fetch(slot, url) {
        const res = await liveFetchJson(url, slot);
        // A status of 200 with "not-measured" means that the server could not read the records.
        const unread = res?.data?.measurement_state === "not-measured";
        return unread ? { ...res, ok: false, status: 0 } : res;
      },
      panel: () => activeEvidencePanelId(),
      status(id, state) {
        livePanelStatus[id] = state;
        if (id === activeEvidencePanelId()) window.fdaiPageState("evLiveBridgeBadge", state === "measured" ? "live" : state === "not-measured" ? "off" : "checking");
      },
      copy: (data, label, btn) => copyText(JSON.stringify(data, null, 2), gcTx(`${label} 복사함`, `${label} copied`), btn),
      todo: (title, meta, btn) => safeAddChecklistItem(title, meta?.detail || "", meta, btn),
      icon: () => "",
    };
    /* @include: shared/screen-kit.js */
    /* @include: shared/record-kit.js */
    /** The number of a record in the address of an older link: "conv:abc" is "abc". */
    const rcBareId = (raw) => String(raw || "").trim().replace(/^(conv|conversation|session|delivery|artifact|browser|capture|be):/i, "");
