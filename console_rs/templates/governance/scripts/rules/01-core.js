// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    // Operating rules screen. The files of this folder are included into one function, so they share
    // these helpers and nothing of them is global. The state of the whole screen lives in `st`.
    const isEn = () => (document.documentElement.lang || "").toLowerCase().startsWith("en");
    const T = (ko, en) => (isEn() ? en : ko);
    /** One entry of a word table: [Korean, English]. */
    const tx = (pair) => (pair ? pair[isEn() ? 1 : 0] : "");
    const HANGUL = /[가-힣]/;
    /** Server text that exists in Korean first. Empty when no English is known, so no Korean leaks. */
    const said = (ko, en) => {
      if (!isEn()) return String(ko || en || "");
      if (en && !HANGUL.test(en)) return String(en);
      const text = ko ? window.fdaiV1I18n?.t?.(String(ko)) || "" : "";
      return HANGUL.test(text) ? "" : text;
    };
    const esc = (s) => String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
    const rich = (s) => esc(s).replace(/`([^`]+)`/g, "<code>$1</code>");
    /**
     * The only way this screen turns text into elements. Values are escaped where they are written, and here
     * everything that could run is taken out as well, so one missed escape cannot run anything.
     */
    const nodesOf = (html) => {
      const body = new DOMParser().parseFromString(`<body>${html}`, "text/html").body;
      body.querySelectorAll("script, style, iframe, object, embed, link, meta, base").forEach((n) => n.remove());
      for (const n of body.querySelectorAll("*")) {
        for (const { name, value } of [...n.attributes]) {
          if (/^on/i.test(name) || name === "srcdoc" || (/^(href|src|action|formaction|xlink:href)$/i.test(name) && !/^(https:\/\/|\/(?!\/)|#|\?)/i.test(value.trim()))) n.removeAttribute(name);
        }
      }
      return [...body.childNodes];
    };
    const num = (n) => Number(n || 0).toLocaleString("en-US");
    /** "3개" in Korean, "3 rules" or "1 rule" in English. */
    const many = (n, one, plural) => `${num(n)} ${Number(n) === 1 ? one : plural || `${one}s`}`;
    const locale = () => T("ko-KR", "en-US");
    const when = (t) => new Date(t).toLocaleString(locale(), { year: "numeric", month: "2-digit", day: "2-digit", hour: "2-digit", minute: "2-digit", hour12: false });
    const dayOf = (t) => new Date(t).toLocaleDateString(locale(), { year: "numeric", month: "long", day: "numeric" });
    const today = () => new Date().toLocaleDateString("sv-SE");
    const ago = (ms) => {
      const m = Math.round((Date.now() - ms) / 60000);
      if (!ms || !(m >= 0)) return "";
      if (m < 1) return T("방금", "just now");
      if (m < 60) return T(`${m}분 전`, `${m} min ago`);
      if (m < 2880) return T(`${Math.round(m / 60)}시간 전`, `${Math.round(m / 60)} h ago`);
      return T(`${Math.round(m / 1440)}일 전`, `${Math.round(m / 1440)} days ago`);
    };

    const PATHS = {
      door: '<path d="M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18ZM3 12h18M12 3c3 3 3 15 0 18M12 3c-3 3-3 15 0 18"/>',
      data: '<path d="M6 11V8a6 6 0 0 1 12 0v3M5 11h14v9H5zM12 15v2"/>',
      log: '<path d="M6 3h9l4 4v14H6zM9 11h7M9 15h7"/>',
      pkg: '<path d="m12 3 8 4.5v9L12 21l-8-4.5v-9zM4 7.5l8 4.5 8-4.5M12 12v9"/>',
      cost: '<path d="M4 6h16v12H4zM4 10h16M8 15h4"/>',
      ops: '<path d="M4 12a8 8 0 0 1 14-5l2 2M20 4v5h-5M20 12a8 8 0 0 1-14 5l-2-2M4 20v-5h5"/>',
      ask: '<path d="M4 5h16v11H9l-5 4zM12 13v.01M10.5 8.6a1.6 1.6 0 1 1 1.5 2.2"/>',
      go: '<path d="m9 6 6 6-6 6"/>', x: '<path d="M6 6l12 12M18 6 6 18"/>',
      book: '<path d="M5 4h11a3 3 0 0 1 3 3v13H8a3 3 0 0 1-3-3zM5 17a3 3 0 0 1 3-3h11"/>',
    };
    const ic = (n) => `<svg viewBox="0 0 24 24" aria-hidden="true">${PATHS[n]}</svg>`;
    const GENERIC = "/azure-icons/resource-graph.svg";
    const SUB_ICON = "/azure-icons/subscriptions.svg";
    const RG_ICON = "/azure-icons/resource-groups.svg";
    /** The Azure icon of a resource, or null when the console has none for this kind. */
    const azIcon = (type, id = "", name = "") => {
      const t = String(type || "");
      const kind = (String(id).split("/providers/").pop().match(/^[a-z][a-z0-9]*\.[^/]+\/[^/]+/i) || [""])[0];
      for (const key of [kind, t]) {
        const url = key && window.fdaiResolveAzureIcon?.(key, name, id);
        if (url && url !== GENERIC) return url;
      }
      return null;
    };
    const pic = (url) => `<img class="rx-az" src="${esc(url)}" alt="" aria-hidden="true">`;

    const SEV = [["critical", ["긴급", "Critical"]], ["high", ["높음", "High"]], ["medium", ["보통", "Medium"]], ["low", ["낮음", "Low"]]];
    const rank = Object.fromEntries(SEV.map(([k], i) => [k, i]));
    const sevName = (k) => tx(Object.fromEntries(SEV)[k]) || String(k || "");
    const PAGE = 50;
    const TABS = [
      ["todo", ["조치할 항목", "To fix"]], ["ask", ["답변할 항목", "To answer"]],
      ["rules", ["탐지 규칙", "Detection rules"]], ["watch", ["필수 관제", "Mandatory monitoring"]],
      ["std", ["표준 기준", "Standards"]], ["vuln", ["취약점", "Vulnerabilities"]],
      ["adv", ["Azure 권장 조치", "Azure recommendations"]],
    ];
    const noFilter = () => ({ use: "all", s: "all", p: "", m: "", src: "", sev: "", d: "", q: "", dead: false, page: 1 });
    const st = {
      tab: "todo", open: null, f: {}, err: {}, all: {},
      theme: "all", sev: null, q: "", view: "issue", filters: false,
      rf: noFilter(), ref: null, rq: "", vv: "", wait: false,
    };
    let root = null;

    // ---- requests ----
    class ApiError extends Error {
      constructor(status, code, message) { super(message || code || String(status)); this.status = status; this.code = code; }
    }
    async function call(path, method = "GET", body, more) {
      const headers = { Accept: "application/json", ...more };
      if (body !== undefined) headers["Content-Type"] = "application/json";
      let response;
      try {
        response = await fetch(path, { method, headers, credentials: "same-origin", body: body === undefined ? undefined : JSON.stringify(body) });
      } catch { throw new ApiError(0, "offline"); }
      const answer = await response.json().catch(() => null);
      if (response.status === 401) window.__fdaiNotifyAuthExpired?.();
      if (!response.ok) {
        const error = answer?.error;
        throw new ApiError(response.status, error?.code || (typeof error === "string" ? error : ""), error?.message);
      }
      return answer || {};
    }
    const GOV = "/api/v1/governance/";
    const ADV = "/api/v1/advisor/";
    /** The payload of an answer. An answer that says it measured nothing is a failure, not an empty list. */
    const read = async (path) => {
      const answer = await call(path), data = answer.data || answer;
      if (data.measurement_status === "not-measured" || data.measured === false) throw new ApiError(503, data.reason || "not_measured");
      return data;
    };
    /** Why a change was not saved, in words of the reader. */
    const whyNot = (e) => {
      if (e.status === 0) return T("콘솔에 연결하지 못했습니다.", "The console could not be reached.");
      if (e.status === 401) return T("로그인한 뒤 다시 시도하세요.", "Sign in and try again.");
      if (/writes_disabled|read_only/.test(e.code)) return T("이 콘솔은 저장이 꺼져 있습니다.", "Saving is turned off in this console.");
      if (e.status === 403) return T("이 계정에는 바꿀 권한이 없습니다.", "This account may not make this change.");
      if (e.code === "work_not_seen") return T("목록이 바뀌었습니다. 화면을 새로 고친 뒤 다시 고르세요.", "The list has changed. Refresh and pick again.");
      if (e.code === "setting_not_accepted") return T("이 값은 쓸 수 없습니다. 형식이 다르거나 범위가 너무 넓습니다.", "This value cannot be used. Its format is wrong or it covers too much.");
      if (e.code === "rule_takes_no_exemption") return T("이 규칙은 예외를 등록할 수 없습니다. 규칙을 끄세요.", "This rule takes no exemption. Turn the rule off instead.");
      if (e.code === "rule_has_no_evaluator") return T("검사 방법이 없는 규칙이라 켤 수 없습니다.", "This rule has no check, so it cannot be turned on.");
      return T("저장하지 못했습니다. 잠시 뒤 다시 시도하세요.", "Not saved. Try again shortly.");
    };
    const toast = (text) => (window.fdaiShowToast || window.fdaiToast)?.(text);
    const failed = () => `<div class="rx-list"><div class="rx-empty">${T("자료를 불러오지 못했습니다.", "The data could not be loaded.")} <button type="button" class="rx-btn" data-job="reload">${T("다시 시도", "Try again")}</button></div></div>`;
    const skel = `<div class="rx-list" aria-busy="true">${'<div class="rx-skel"></div>'.repeat(6)}</div>`;
    const nothing = () => `<div class="rx-empty">${T("조건에 맞는 항목이 없습니다.", "Nothing matches these filters.")}</div>`;
    const subscription = () => window.fdaiResolveActiveSubscription?.() || "all";
    /** Said on the tabs that the subscription selector cannot narrow. */
    const wholeEstate = () => (subscription() === "all" ? "" : `<p class="rx-scope">${T("이 탭은 선택한 구독과 관계없이 전체를 표시합니다.", "This tab covers every subscription, whichever one is selected.")}</p>`);

    // ---- pieces that every tab uses ----
    const hero = (title, text, right) => `<div class="rx-hero${right ? " has-act" : ""}"><div><h2>${title}</h2>${text ? `<p>${text}</p>` : ""}</div>${right ? `<span>${right}</span>` : ""}</div>`;
    const waiting = (title) => `${hero(title)}<br>${skel}`;
    const aside = () => (st.open ? `<aside class="rx-panel" aria-label="${T("상세", "Details")}" tabindex="-1"></aside>` : "");
    const split = (html) => `<div class="rx-main${st.open ? " is-open" : ""}"><div>${html}</div>${aside()}</div>`;
    const option = (value, label, chosen) => `<option value="${esc(value)}"${chosen === value ? " selected" : ""}>${esc(label)}</option>`;
    const chooser = (attribute, key, label, options, chosen) => `<select ${attribute}="${key}" aria-label="${esc(label)}">${option("", label, chosen || "")}${options.map(([v, t]) => option(v, t, chosen)).join("")}</select>`;
    const segment = (label, attribute, options, chosen) => `<span class="rx-seg" role="group" aria-label="${esc(label)}">${options.map(([k, t]) => `<button type="button" ${attribute}="${esc(k)}" aria-pressed="${chosen === k}">${t}</button>`).join("")}</span>`;
    const search = (placeholder, label, value) => `<input class="rx-search" type="search" placeholder="${esc(placeholder)}" aria-label="${esc(label)}" value="${esc(value || "")}">`;
    const menu = (items) => `<details class="rx-menu"><summary class="rx-btn">${T("내보내기", "Export")}</summary><div>${items.map(([a, t]) => (a.startsWith("href") ? `<a ${a}>${t}</a>` : `<button type="button" ${a}>${t}</button>`)).join("")}</div></details>`;
    const row = (o, icon) => `<button type="button" class="rx-row s-${o.sev || "low"}" data-open="${esc(o.id)}" aria-expanded="${st.open === o.id}"><span class="rx-ic">${o.icon ? pic(o.icon) : ic(icon)}</span><span><span class="rx-t">${esc(o.title)}</span>${o.why ? `<span class="rx-s">${esc(o.why)}</span>` : ""}</span><span class="rx-n${o.tone ? ` t-${o.tone}` : ""}">${esc(o.state || "")}</span>${ic("go")}</button>`;
    const pager = (total, page) => {
      const last = Math.ceil(total / PAGE);
      if (last < 2) return "";
      const near = [...new Set([1, page - 1, page, page + 1, last])].filter((p) => p >= 1 && p <= last);
      let prev = 0;
      const buttons = near.map((p) => {
        const gap = p - prev > 1 ? "<i>...</i>" : "";
        prev = p;
        return `${gap}<button type="button" data-page="${p}"${p === page ? ' aria-current="page"' : ""}>${num(p)}</button>`;
      }).join("");
      return `<nav class="rx-pager" aria-label="${T("쪽 이동", "Pages")}"><span>${num((page - 1) * PAGE + 1)}-${num(Math.min(total, page * PAGE))} / ${num(total)}</span><button type="button" data-page="${page - 1}"${page < 2 ? " disabled" : ""}>${T("이전", "Previous")}</button>${buttons}<button type="button" data-page="${page + 1}"${page >= last ? " disabled" : ""}>${T("다음", "Next")}</button></nav>`;
    };
    const download = (name, text, type) => {
      const a = document.createElement("a");
      a.href = URL.createObjectURL(new Blob([text], { type }));
      a.download = name;
      a.click();
      setTimeout(() => URL.revokeObjectURL(a.href), 1000);
    };
    // A leading "=" or "+" would run as a formula when the file is opened in a spreadsheet.
    const csvCell = (v) => `"${String(v ?? "").replace(/^([=+\-@\t])/, "'$1").replace(/"/g, '""')}"`;
    const csv = (name, rows) => download(name, `\ufeff${rows.map((r) => r.map(csvCell).join(",")).join("\r\n")}`, "text/csv");
