  (function () {
    "use strict";

    const LAB_IDS = new Set([
      "labs",
      "aks-commerce",
      "assurance-twin",
      "forecast-learning",
      "conversation-assurance",
      "context-selection-comparisons",
      "agent-gateway",
      "threat-map",
      "components-overview",
      "components-drawer",
      "components-actions",
      "components-data",
      "components-chat",
      "components-visuals"
    ]);

    const LAB_API_MAP = {
      "labs": "/api/v1/labs/summary",
      "aks-commerce": "/api/v1/labs/aks-commerce",
      "assurance-twin": "/api/v1/labs/assurance-twin",
      "forecast-learning": "/api/v1/labs/forecast-learning",
      "conversation-assurance": "/api/v1/labs/conversation-assurance",
      "context-selection-comparisons": "/api/v1/labs/context-comparisons",
      "agent-gateway": "/api/v1/labs/agent-gateway/summary",
      "threat-map": "/api/v1/operations/threat-map"
    };

    /* Safe DOM helpers: zero innerHTML assignment across all labs interactions */
    const SVG_NS = "http://www.w3.org/2000/svg";

    function safeAssetSrc(src, fallback) {
      if (typeof src === "string" && src.startsWith("/") && !/^\/[\t\r\n]*[\\/]/.test(src)) {
        return src;
      }
      return fallback || "/azure-icons/monitor.svg";
    }

    function setBadge(el, toneCls, text) {
      if (!el) return;
      const base = el.classList.contains("cs-status-inline") ? "cs-status-inline" : "cs-badge";
      el.className = `${base} ${toneCls || "tone-neutral"}`;
      const dot = document.createElement("span");
      dot.className = "cs-dot";
      el.replaceChildren(dot, document.createTextNode(text == null ? "미측정" : String(text)));
    }

    function setPlainBadge(el, toneCls, text) {
      if (!el) return;
      if (el.classList.contains("cs-status-inline")) {
        setBadge(el, toneCls, text);
        return;
      }
      el.className = `cs-badge ${toneCls || "tone-neutral"}`;
      el.textContent = text == null ? "미측정" : String(text);
    }

    function makeBadgeSpan(toneCls, text, withDot) {
      const span = document.createElement("span");
      span.className = `cs-badge ${toneCls || "tone-neutral"}`;
      if (withDot) {
        const dot = document.createElement("span");
        dot.className = "cs-dot";
        span.append(dot, document.createTextNode(text == null ? "미측정" : String(text)));
      } else {
        span.textContent = text == null ? "미측정" : String(text);
      }
      return span;
    }

    function makeInlineStatusSpan(toneCls, text) {
      const span = document.createElement("span");
      span.className = `cs-status-inline ${toneCls || "tone-neutral"}`;
      const dot = document.createElement("span");
      dot.className = "cs-dot";
      span.append(dot, document.createTextNode(text == null ? "미측정" : String(text)));
      return span;
    }

    const TABLE_ROW_CAP = 8;
    const tableExpandedState = { runs: false, twin: false, conv: false, ab: false };

    function debounce(fn, waitMs) {
      let timer = null;
      return function (...args) {
        if (timer !== null) window.clearTimeout(timer);
        timer = window.setTimeout(() => {
          timer = null;
          fn.apply(this, args);
        }, waitMs);
      };
    }

    function delegateTableRows(tableId, rowAttr, onActivate) {
      const tbody = document.querySelector(`#${tableId} tbody`);
      if (!tbody || tbody.dataset.slRowDelegated) return;
      tbody.dataset.slRowDelegated = "1";
      const invoke = (ev) => {
        const tr = ev.target instanceof Element ? ev.target.closest(`tr[${rowAttr}]`) : null;
        if (!tr || !tbody.contains(tr)) return;
        const val = tr.getAttribute(rowAttr);
        if (val != null) onActivate(tr, val);
      };
      tbody.addEventListener("click", invoke);
      tbody.addEventListener("keydown", (ev) => {
        const tr = ev.target instanceof Element ? ev.target.closest(`tr[${rowAttr}]`) : null;
        if (!tr || !tbody.contains(tr)) return;
        if (ev.key === "ArrowDown" || ev.key === "ArrowUp" || ev.key === "Home" || ev.key === "End") {
          const visRows = Array.from(tbody.querySelectorAll(`tr[${rowAttr}]`)).filter((r) => !r.hidden);
          const idx = visRows.indexOf(tr);
          if (idx < 0 || !visRows.length) return;
          ev.preventDefault();
          const nextIdx = ev.key === "ArrowDown"
            ? Math.min(visRows.length - 1, idx + 1)
            : (ev.key === "ArrowUp" ? Math.max(0, idx - 1) : (ev.key === "Home" ? 0 : visRows.length - 1));
          visRows[nextIdx]?.focus();
          return;
        }
        if (ev.key !== "Enter" && ev.key !== " ") return;
        ev.preventDefault();
        const val = tr.getAttribute(rowAttr);
        if (val != null) onActivate(tr, val);
      });
    }

    function flashButtonMicroFeedback(btnEl, doneText, durationMs) {
      if (!btnEl) return;
      const prev = btnEl.dataset.slOrigLabel || btnEl.textContent || "";
      btnEl.dataset.slOrigLabel = prev;
      btnEl.textContent = doneText || "복사됨 ✓";
      btnEl.disabled = true;
      window.setTimeout(() => {
        btnEl.textContent = btnEl.dataset.slOrigLabel || prev;
        btnEl.disabled = false;
      }, durationMs || 1800);
    }

    function safeNavHref(href) {
      if (typeof href !== "string") return "";
      const s = href.trim();
      if (!s) return "";
      if (s.startsWith("/") && !/^\/[\t\r\n]*[\\/]/.test(s)) return s;
      try {
        const u = new URL(s);
        if (u.protocol === "http:" || u.protocol === "https:") return u.href;
      } catch (_e) { window.__fdaiReportDiag?.("labs", _e); }
      return "";
    }

    function csvCellSafe(val) {
      const raw = String(val == null ? "" : val).replace(/[\r\n]+/g, " ").trim();
      const neutralized = /^[\t\r\s]*[=+\-@]/.test(raw) ? `'${raw}` : raw;
      return `"${neutralized.replace(/"/g, '""')}"`;
    }

    const labTrackedIntervals = new Set();

    function labSetInterval(fn, ms) {
      const id = window.setInterval(fn, ms);
      labTrackedIntervals.add(id);
      return id;
    }

    function labClearInterval(id) {
      if (id == null) return;
      window.clearInterval(id);
      labTrackedIntervals.delete(id);
    }

    function labClearAllIntervals() {
      Array.from(labTrackedIntervals).forEach((id) => {
        window.clearInterval(id);
        labTrackedIntervals.delete(id);
      });
    }

    function labAddChecklistItem(title, detail, triggerBtn, panelId) {
      const pid = panelId || (typeof getActivePanelId === "function" ? getActivePanelId() : "labs");
      const label = detail ? `${String(title || "실험실 점검")} · ${String(detail)}` : String(title || "실험실 점검");
      const cleanLabel = label.slice(0, 220);
      if (window.fdaiRunbookChecklist && typeof window.fdaiRunbookChecklist.add === "function") {
        try {
          window.fdaiRunbookChecklist.add(cleanLabel, pid);
          if (triggerBtn) flashButtonMicroFeedback(triggerBtn, "등록됨 ✓", 1600);
          labPushActivity("checklist-add", cleanLabel, pid);
          return true;
        } catch (_e) {
          window.__fdaiReportDiag?.("labs", _e);
        }
      }
      try {
        const key = "fdai_runbook_checklist_v1";
        const prev = JSON.parse(localStorage.getItem(key) || "[]");
        const arr = Array.isArray(prev) ? prev : [];
        arr.unshift({
          id: `chk-${Date.now().toString(36)}`,
          text: cleanLabel,
          panel: pid,
          href: `${location.pathname}${location.search}`,
          done: false,
          createdAt: new Date().toISOString()
        });
        localStorage.setItem(key, JSON.stringify(arr.slice(0, 40)));
        if (triggerBtn) flashButtonMicroFeedback(triggerBtn, "등록됨 ✓", 1600);
        labPushActivity("checklist-add", cleanLabel, pid);
        toast(`운영 체크리스트에 항목을 추가했습니다: ${String(title || "점검 항목")}`);
        return true;
      } catch (_e) {
        window.__fdaiReportDiag?.("labs", _e);
        toast("체크리스트 등록에 실패했습니다.");
        return false;
      }
    }

    function labGetTimezone() {
      if (window.fdaiTimezone && typeof window.fdaiTimezone.get === "function") {
        try {
          const tz = String(window.fdaiTimezone.get() || "").toUpperCase();
          if (tz === "UTC" || tz === "KST") return tz;
        } catch (_e) { window.__fdaiReportDiag?.("labs", _e); }
      }
      const attr = String(document.documentElement.getAttribute("data-timezone") || "").toUpperCase();
      if (attr === "UTC" || attr === "KST") return attr;
      try {
        const stored = String(localStorage.getItem("fdai_timezone_v1") || "").toUpperCase();
        if (stored === "UTC" || stored === "KST") return stored;
      } catch (_e) { window.__fdaiReportDiag?.("labs", _e); }
      return "KST";
    }

    function labFormatTimestamp(raw, opts) {
      if (!raw) return "미측정";
      if (window.fdaiTimezone && typeof window.fdaiTimezone.format === "function") {
        try {
          const out = window.fdaiTimezone.format(raw, opts);
          if (out) return String(out);
        } catch (_e) { window.__fdaiReportDiag?.("labs", _e); }
      }
      const d = raw instanceof Date ? raw : new Date(raw);
      if (Number.isNaN(d.getTime())) return String(raw);
      const tz = labGetTimezone();
      const pad = (n) => String(n).padStart(2, "0");
      const shifted = tz === "UTC" ? d : new Date(d.getTime() + 9 * 3600 * 1000);
      const hhmmss = `${pad(shifted.getUTCHours())}:${pad(shifted.getUTCMinutes())}:${pad(shifted.getUTCSeconds())}`;
      if (opts && opts.clockOnly) return `${hhmmss} (${tz})`;
      const ymd = `${shifted.getUTCFullYear()}-${pad(shifted.getUTCMonth() + 1)}-${pad(shifted.getUTCDate())}`;
      return `${ymd} ${hhmmss} (${tz})`;
    }

    function labStampTzEl(el, iso, prefix, suffix) {
      if (!el || !iso) return;
      const cleanIso = String(iso);
      el.setAttribute("data-tz-iso", cleanIso);
      if (prefix !== undefined) el.dataset.tzPrefix = String(prefix);
      if (suffix !== undefined) el.dataset.tzSuffix = String(suffix);
      el.setAttribute("title", cleanIso);
      const pre = el.dataset.tzPrefix || "";
      const suf = el.dataset.tzSuffix || "";
      const clockOnly = el.dataset.tzClockOnly === "1";
      el.textContent = `${pre}${labFormatTimestamp(cleanIso, clockOnly ? { clockOnly: true } : undefined)}${suf}`;
    }

    function refreshLabsTimezoneElements() {
      const tz = labGetTimezone();
      document.querySelectorAll("#fdaiMain [data-tz-iso]").forEach((el) => {
        const iso = el.getAttribute("data-tz-iso");
        if (!iso) return;
        const pre = el.dataset.tzPrefix || "";
        const suf = el.dataset.tzSuffix || "";
        const clockOnly = el.dataset.tzClockOnly === "1";
        el.textContent = `${pre}${labFormatTimestamp(iso, clockOnly ? { clockOnly: true } : undefined)}${suf}`;
      });
      const auditTimeTh = document.querySelector("#agAuditTable thead th:nth-child(2)");
      if (auditTimeTh) auditTimeTh.textContent = `시각 (${tz})`;
    }

    window.addEventListener("fdai:timezone-change", () => {
      refreshLabsTimezoneElements();
    });

    function labFormatNumber(val, maxFrac) {
      if (typeof window.fdaiFormatNumber === "function") {
        try { return window.fdaiFormatNumber(val, maxFrac); } catch (_e) { window.__fdaiReportDiag?.("labs", _e); }
      }
      if (val === null || val === undefined || val === "") return "미측정";
      const n = Number(val);
      if (!Number.isFinite(n)) return "미측정";
      return n.toLocaleString("ko-KR", { maximumFractionDigits: maxFrac == null ? 2 : maxFrac });
    }

    function labFormatPercent(val, decimals) {
      if (typeof window.fdaiFormatPercent === "function") {
        try { return window.fdaiFormatPercent(val, decimals); } catch (_e) { window.__fdaiReportDiag?.("labs", _e); }
      }
      if (val === null || val === undefined || val === "") return "미측정";
      const n = Number(val);
      if (!Number.isFinite(n)) return "미측정";
      return `${n.toFixed(decimals == null ? 1 : decimals)}%`;
    }

    function labFormatBytes(bytes) {
      if (typeof window.fdaiFormatBytes === "function") {
        try { return window.fdaiFormatBytes(bytes); } catch (_e) { window.__fdaiReportDiag?.("labs", _e); }
      }
      const n = Number(bytes);
      if (!Number.isFinite(n) || n < 0) return "미측정";
      if (n < 1024) return `${Math.round(n)} B`;
      if (n < 1048576) return `${(n / 1024).toFixed(1)} KB`;
      return `${(n / 1048576).toFixed(2)} MB`;
    }

    function labToggleFocusMode(triggerBtn) {
      let active = false;
      if (window.fdaiFocusMode && typeof window.fdaiFocusMode.toggle === "function") {
        try {
          active = Boolean(window.fdaiFocusMode.toggle());
        } catch (_e) {
          window.__fdaiReportDiag?.("labs", _e);
        }
      } else {
        const root = document.getElementById("fdaiShellRoot");
        if (root) {
          active = root.getAttribute("data-focus-mode") !== "1";
          if (active) root.setAttribute("data-focus-mode", "1");
          else root.removeAttribute("data-focus-mode");
        }
      }
      if (triggerBtn) {
        triggerBtn.classList.toggle("is-active", active);
        triggerBtn.setAttribute("aria-pressed", String(active));
      }
      return active;
    }

    function labAppendScratchpadSnapshot(title, summary, triggerBtn) {
      if (window.fdaiScratchpad && typeof window.fdaiScratchpad.appendSnapshot === "function") {
        try {
          window.fdaiScratchpad.appendSnapshot(title, summary);
          if (triggerBtn) flashButtonMicroFeedback(triggerBtn, "추가됨 ✓", 1600);
          return true;
        } catch (_e) {
          window.__fdaiReportDiag?.("labs", _e);
        }
      }
      try {
        const key = "fdai_operator_scratchpad_v1";
        const prev = String(localStorage.getItem(key) || "");
        const block = `\n## [${new Date().toISOString()}] ${String(title || "실험실 스냅샷")}\n- Path: \`${location.pathname}${location.search}\`\n- Summary: ${String(summary || "").trim()}\n`;
        localStorage.setItem(key, (prev.trimEnd() + "\n" + block).trimStart().slice(0, 32000));
        if (triggerBtn) flashButtonMicroFeedback(triggerBtn, "추가됨 ✓", 1600);
        labPushActivity("메모장 스냅샷 추가", String(title || "실험실 스냅샷"));
        toast("운영자 메모장에 스냅샷을 추가했습니다.");
        return true;
      } catch (_e) {
        window.__fdaiReportDiag?.("labs", _e);
        toast("메모장 스냅샷 저장에 실패했습니다.");
        return false;
      }
    }

    function labPrintView() {
      if (typeof window.fdaiPrintView === "function") {
        try {
          window.fdaiPrintView();
          return;
        } catch (_e) {
          window.__fdaiReportDiag?.("labs", _e);
        }
      }
      if (typeof window.print === "function") window.print();
    }

    function labFormatDurationMs(ms) {
      if (typeof window.fdaiFormatDurationMs === "function") {
        try { return window.fdaiFormatDurationMs(ms); } catch (_e) { window.__fdaiReportDiag?.("labs", _e); }
      }
      const n = Number(ms);
      if (!Number.isFinite(n) || n < 0) return "미측정";
      if (n < 1000) return `${Math.round(n)}ms`;
      if (n < 60000) return `${(n / 1000).toFixed(2)}s`;
      return `${Math.floor(n / 60000)}m ${Math.round((n % 60000) / 1000)}s`;
    }

    function labNotify(title, body, tone, href) {
      const payload = {
        title: String(title || "실험실 알림"),
        body: String(body || ""),
        tone: String(tone || "neutral"),
        href: String(href || `${location.pathname}${location.search}`)
      };
      if (!Array.isArray(window.__fdaiLabsNotifications)) window.__fdaiLabsNotifications = [];
      window.__fdaiLabsNotifications.unshift(Object.assign({ ts: new Date().toISOString() }, payload));
      if (window.__fdaiLabsNotifications.length > 30) window.__fdaiLabsNotifications.length = 30;
      if (window.fdaiNotifications && typeof window.fdaiNotifications.push === "function") {
        try {
          window.fdaiNotifications.push(payload);
        } catch (_e) {
          window.__fdaiReportDiag?.("labs", _e);
        }
      }
    }

    function labExportJsonl(rowsOrTable, filenamePrefix, triggerBtn) {
      const stamp = new Date().toISOString().slice(0, 10);
      const filename = `fdai-labs-${filenamePrefix}-${stamp}.jsonl`;
      if (typeof window.fdaiExportJsonl === "function") {
        try {
          const ok = window.fdaiExportJsonl(rowsOrTable, filename);
          if (ok && triggerBtn) flashButtonMicroFeedback(triggerBtn, "내보냄 ✓", 1800);
          return ok;
        } catch (_e) {
          window.__fdaiReportDiag?.("labs", _e);
        }
      }
      let records = [];
      if (Array.isArray(rowsOrTable)) {
        records = rowsOrTable;
      } else {
        const tbl = typeof rowsOrTable === "string" ? document.querySelector(rowsOrTable) : rowsOrTable;
        if (tbl) {
          const headers = Array.from(tbl.querySelectorAll("thead tr:first-child th")).map((th, i) => (th.textContent || "").trim() || `col_${i + 1}`);
          tbl.querySelectorAll("tbody tr").forEach((tr) => {
            if ((tr.hidden && tr.dataset.slCapped !== "1") || tr.querySelector("td[colspan]")) return;
            const cells = Array.from(tr.children).filter((c) => c.tagName === "TD");
            if (!cells.length) return;
            const obj = {};
            cells.forEach((td, i) => { obj[headers[i] || `col_${i + 1}`] = (td.textContent || "").trim(); });
            records.push(obj);
          });
        }
      }
      if (!records.length) {
        toast("내보낼 JSONL 항목이 없습니다.");
        return false;
      }
      const text = records.map((r) => JSON.stringify(r)).join("\n") + "\n";
      const blob = new Blob([text], { type: "application/x-ndjson;charset=utf-8;" });
      const href = URL.createObjectURL(blob);
      const a = document.createElement("a");
      a.href = href;
      a.download = filename;
      document.body.appendChild(a);
      a.click();
      a.remove();
      window.setTimeout(() => URL.revokeObjectURL(href), 1500);
      if (triggerBtn) flashButtonMicroFeedback(triggerBtn, "내보냄 ✓", 1800);
      labPushActivity("JSONL 내보내기", `${filename} (${records.length}건)`);
      toast(`JSONL 파일(${records.length}건)을 내보냈습니다.`);
      return true;
    }

    function labCopyText(text, triggerBtn, label) {
      const content = String(text == null ? "" : text);
      if (!content) return;
      const onDone = () => {
        if (triggerBtn) flashButtonMicroFeedback(triggerBtn, "복사됨 ✓", 1600);
      };
      if (typeof window.fdaiCopyText === "function") {
        try {
          const out = window.fdaiCopyText(content, label || "텍스트");
          if (out && typeof out.then === "function") {
            out.then((ok) => { if (ok !== false) onDone(); }, (err) => window.__fdaiReportDiag?.("labs", err));
          } else {
            onDone();
          }
          return;
        } catch (_e) {
          window.__fdaiReportDiag?.("labs", _e);
        }
      }
      if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
        navigator.clipboard.writeText(content).then(() => {
          onDone();
          toast(`${label || "내용"} 복사 완료`);
        }, (err) => {
          window.__fdaiReportDiag?.("labs", err);
          toast("클립보드 복사에 실패했습니다.");
        });
      } else {
        try {
          const ta = document.createElement("textarea");
          ta.value = content;
          ta.style.position = "fixed";
          ta.style.opacity = "0";
          document.body.appendChild(ta);
          ta.select();
          document.execCommand("copy");
          ta.remove();
          onDone();
          toast(`${label || "내용"} 복사 완료`);
        } catch (_e) {
          window.__fdaiReportDiag?.("labs", _e);
          toast("클립보드 복사에 실패했습니다.");
        }
      }
    }

    function labSetBusy(el, busy) {
      if (!el) return;
      const isBusy = Boolean(busy);
      el.classList.toggle("sl-busy-surface", isBusy);
      if (typeof window.fdaiSetBusy === "function") {
        try {
          window.fdaiSetBusy(el, isBusy);
          return;
        } catch (_e) {
          window.__fdaiReportDiag?.("labs", _e);
        }
      }
      el.setAttribute("aria-busy", isBusy ? "true" : "false");
    }

    function labPushActivity(action, detail, panelId) {
      const pid = panelId || (typeof getActivePanelId === "function" ? getActivePanelId() : "labs");
      const href = `${location.pathname}${location.search}`;
      const entry = {
        domain: "labs",
        panel: pid,
        action: String(action || "event"),
        detail: String(detail || ""),
        href,
        at: new Date().toISOString()
      };
      if (!Array.isArray(window.__fdaiLabsActivity)) window.__fdaiLabsActivity = [];
      window.__fdaiLabsActivity.push(entry);
      if (window.__fdaiLabsActivity.length > 50) window.__fdaiLabsActivity.shift();
      if (typeof window.fdaiPushActivity === "function") {
        try {
          window.fdaiPushActivity(entry.action, entry.detail, href);
        } catch (_e) {
          window.__fdaiReportDiag?.("labs", _e);
        }
      }
    }

    function labSaveCurrentView(triggerBtn) {
      const pid = typeof getActivePanelId === "function" ? getActivePanelId() : "labs";
      const title = document.getElementById("activePanelTitle")?.textContent?.trim() || "실험실 개요";
      const url = `${location.pathname}${location.search}`;
      const viewTitle = `실험실 · ${title}`;
      if (window.fdaiSavedViews && typeof window.fdaiSavedViews.save === "function") {
        try {
          window.fdaiSavedViews.save(viewTitle, url);
          if (triggerBtn) flashButtonMicroFeedback(triggerBtn, "저장됨 ✓", 1600);
          labPushActivity("saved-view", `${viewTitle} (${url})`, pid);
          return;
        } catch (_e) {
          window.__fdaiReportDiag?.("labs", _e);
        }
      }
      try {
        const key = "fdai_saved_views_v1";
        const prev = JSON.parse(localStorage.getItem(key) || "[]");
        const arr = Array.isArray(prev) ? prev.filter((v) => v && v.url !== url) : [];
        arr.unshift({ id: `labs:${pid}:${Date.now()}`, name: viewTitle, panel: pid, url, savedAt: new Date().toISOString() });
        localStorage.setItem(key, JSON.stringify(arr.slice(0, 16)));
        if (triggerBtn) flashButtonMicroFeedback(triggerBtn, "저장됨 ✓", 1600);
        labPushActivity("saved-view", `${viewTitle} (${url})`, pid);
        toast(`현재 보기(${viewTitle})를 저장했습니다.`);
      } catch (_e) {
        window.__fdaiReportDiag?.("labs", _e);
        toast("보기 저장에 실패했습니다.");
      }
    }

    function labHighlightText(el, query) {
      if (!el) return;
      const q = String(query || "").trim();
      if (typeof window.fdaiHighlightText === "function") {
        try {
          window.fdaiHighlightText(el, q);
          return;
        } catch (_e) {
          window.__fdaiReportDiag?.("labs", _e);
        }
      }
      if (el.dataset.slOrigTxt === undefined) {
        el.dataset.slOrigTxt = el.textContent || "";
      }
      const raw = el.dataset.slOrigTxt || "";
      if (!q) {
        if (el.querySelector("mark.sl-search-hl, mark.fdai-hl")) el.textContent = raw;
        return;
      }
      const lower = raw.toLowerCase();
      const needle = q.toLowerCase();
      if (!lower.includes(needle)) {
        if (el.querySelector("mark.sl-search-hl, mark.fdai-hl")) el.textContent = raw;
        return;
      }
      const frag = document.createDocumentFragment();
      let pos = 0;
      while (pos < raw.length) {
        const idx = lower.indexOf(needle, pos);
        if (idx < 0) {
          frag.appendChild(document.createTextNode(raw.slice(pos)));
          break;
        }
        if (idx > pos) frag.appendChild(document.createTextNode(raw.slice(pos, idx)));
        const mark = document.createElement("mark");
        mark.className = "sl-search-hl fdai-hl";
        mark.textContent = raw.slice(idx, idx + needle.length);
        frag.appendChild(mark);
        pos = idx + needle.length;
      }
      el.replaceChildren(frag);
    }

    function labAttachColumnPicker(tableId, btnId) {
      const tbl = document.getElementById(tableId);
      const btn = document.getElementById(btnId);
      if (!tbl || !btn || btn.dataset.slColPickerWired) return;
      btn.dataset.slColPickerWired = "1";
      if (typeof window.fdaiAttachColumnPicker === "function") {
        try {
          const attached = window.fdaiAttachColumnPicker(tbl, tableId, btn.parentElement);
          if (attached) {
            btn.hidden = true;
            return;
          }
        } catch (_e) {
          window.__fdaiReportDiag?.("labs", _e);
        }
      }
      const wrap = document.createElement("span");
      wrap.className = "sl-col-picker-wrap";
      btn.parentNode?.insertBefore(wrap, btn);
      wrap.appendChild(btn);
      const pop = document.createElement("div");
      pop.className = "sl-col-picker-pop";
      pop.setAttribute("role", "menu");
      pop.hidden = true;
      wrap.appendChild(pop);

      const hiddenCols = new Set();
      const applyColVisibility = () => {
        const rows = tbl.querySelectorAll("tr");
        rows.forEach((tr) => {
          const cells = Array.from(tr.children).filter((c) => c.tagName === "TH" || c.tagName === "TD");
          if (cells.length <= 1 && cells[0]?.hasAttribute("colspan")) return;
          cells.forEach((c, idx) => {
            c.classList.toggle("sl-col-hidden", hiddenCols.has(idx));
          });
        });
      };
      const buildOptions = () => {
        const ths = Array.from(tbl.querySelectorAll("thead tr:first-child th"));
        const frag = document.createDocumentFragment();
        ths.forEach((th, idx) => {
          const lbl = document.createElement("label");
          lbl.className = "sl-col-picker-opt";
          const cb = document.createElement("input");
          cb.type = "checkbox";
          cb.checked = !hiddenCols.has(idx);
          cb.setAttribute("aria-label", `${(th.textContent || "").trim()} 컬럼 표시`);
          cb.addEventListener("change", () => {
            if (!cb.checked && ths.length - hiddenCols.size <= 1) {
              cb.checked = true;
              return;
            }
            if (cb.checked) hiddenCols.delete(idx);
            else hiddenCols.add(idx);
            applyColVisibility();
          });
          const sp = document.createElement("span");
          sp.textContent = (th.textContent || "").trim() || `컬럼 ${idx + 1}`;
          lbl.append(cb, sp);
          frag.appendChild(lbl);
        });
        pop.replaceChildren(frag);
      };
      const closePop = () => {
        pop.hidden = true;
        btn.setAttribute("aria-expanded", "false");
      };
      btn.addEventListener("click", (ev) => {
        ev.stopPropagation();
        const willOpen = pop.hidden;
        if (willOpen) buildOptions();
        pop.hidden = !willOpen;
        btn.setAttribute("aria-expanded", String(willOpen));
      });
      document.addEventListener("click", (ev) => {
        if (!pop.hidden && !wrap.contains(ev.target)) closePop();
      });
      document.addEventListener("keydown", (ev) => {
        if (ev.key === "Escape" && !pop.hidden) {
          closePop();
          btn.focus();
        }
      });
      tbl.addEventListener("sl:table-sorted", applyColVisibility);
    }

    function labCopyJson(payload, triggerBtn, doneMsg) {
      let text = "";
      try {
        text = typeof payload === "string" ? payload : JSON.stringify(payload ?? {}, null, 2);
      } catch (_e) {
        window.__fdaiReportDiag?.("labs", _e);
        toast("JSON 직렬화에 실패했습니다.");
        return;
      }
      const onDone = () => {
        if (triggerBtn) flashButtonMicroFeedback(triggerBtn, "복사됨 ✓", 1600);
        if (doneMsg) toast(doneMsg);
      };
      if (typeof window.fdaiCopyJson === "function") {
        try {
          const out = window.fdaiCopyJson(payload, doneMsg);
          if (out && typeof out.then === "function") {
            out.then(onDone, (err) => {
              window.__fdaiReportDiag?.("labs", err);
              toast("JSON 복사에 실패했습니다.");
            });
          } else {
            onDone();
          }
          return;
        } catch (_e) {
          window.__fdaiReportDiag?.("labs", _e);
        }
      }
      if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
        navigator.clipboard.writeText(text).then(onDone, (err) => {
          window.__fdaiReportDiag?.("labs", err);
          toast("클립보드 복사에 실패했습니다.");
        });
      } else {
        try {
          const ta = document.createElement("textarea");
          ta.value = text;
          ta.style.position = "fixed";
          ta.style.opacity = "0";
          document.body.appendChild(ta);
          ta.select();
          document.execCommand("copy");
          ta.remove();
          onDone();
        } catch (_e) {
          window.__fdaiReportDiag?.("labs", _e);
          toast("클립보드 복사에 실패했습니다.");
        }
      }
    }

    function exportTableToCsv(tableId, filenamePrefix, triggerBtn) {
      const tbl = document.getElementById(tableId);
      if (!tbl) return;
      const headers = Array.from(tbl.querySelectorAll("thead tr:first-child th")).map((th) => th.textContent || "");
      const bodyRows = Array.from(tbl.querySelectorAll("tbody tr")).filter((tr) => (!tr.hidden || tr.dataset.slCapped === "1") && !tr.querySelector("td[colspan]"));
      if (!bodyRows.length) {
        toast("내보낼 표시 데이터가 없습니다.");
        return;
      }
      const rows = [headers];
      bodyRows.forEach((tr) => {
        const cols = Array.from(tr.children)
          .filter((el) => el.tagName && el.tagName.toLowerCase() === "td")
          .map((td) => td.textContent || "");
        rows.push(cols);
      });
      const stamp = new Date().toISOString().slice(0, 10);
      const filename = `fdai-labs-${filenamePrefix}-${stamp}.csv`;
      if (typeof window.fdaiExportTableCsv === "function") {
        const ok = window.fdaiExportTableCsv(rows, filename);
        if (ok) flashButtonMicroFeedback(triggerBtn, "내보냄 ✓", 1800);
        return;
      }
      const lines = rows.map((r) => r.map(csvCellSafe).join(","));
      const blob = new Blob(["\uFEFF" + lines.join("\r\n")], { type: "text/csv;charset=utf-8;" });
      const url = URL.createObjectURL(blob);
      const a = document.createElement("a");
      a.href = url;
      a.download = filename;
      document.body.appendChild(a);
      a.click();
      a.remove();
      window.setTimeout(() => URL.revokeObjectURL(url), 1000);
      flashButtonMicroFeedback(triggerBtn, "내보냄 ✓", 1800);
      toast(`${bodyRows.length}건 CSV 내보내기를 완료했습니다.`);
    }

    function initSortableTables() {
      document.querySelectorAll("#fdaiMain table.cs-table").forEach((tbl) => {
        const thead = tbl.querySelector("thead");
        const tbody = tbl.querySelector("tbody");
        if (!thead || !tbody || thead.dataset.slSortBound) return;
        thead.dataset.slSortBound = "1";
        thead.querySelectorAll("th[data-sortable]").forEach((th) => {
          if (!th.hasAttribute("tabindex")) th.tabIndex = 0;
        });
        const doSort = (th) => {
          const allTh = Array.from(thead.querySelectorAll("tr:first-child th"));
          const colIdx = allTh.indexOf(th);
          if (colIdx < 0) return;
          const sortType = th.getAttribute("data-sortable") || "text";
          const nextDir = th.getAttribute("aria-sort") === "ascending" ? "descending" : "ascending";
          allTh.forEach((h) => {
            if (h.hasAttribute("data-sortable")) h.setAttribute("aria-sort", h === th ? nextDir : "none");
          });
          const rows = Array.from(tbody.querySelectorAll("tr")).filter((r) => !r.querySelector("td[colspan]"));
          if (rows.length < 2) return;
          const parseNum = (s) => {
            const m = String(s || "").replace(/,/g, "").match(/-?[0-9]+(?:\.[0-9]+)?/);
            return m ? Number(m[0]) : Number.NEGATIVE_INFINITY;
          };
          rows.sort((a, b) => {
            const ta = (a.children[colIdx]?.textContent || "").trim();
            const tb = (b.children[colIdx]?.textContent || "").trim();
            const cmp = sortType === "num"
              ? parseNum(ta) - parseNum(tb)
              : ta.localeCompare(tb, window.fdaiV1I18n && window.fdaiV1I18n.isEn && window.fdaiV1I18n.isEn() ? "en" : "ko");
            return nextDir === "ascending" ? cmp : -cmp;
          });
          const frag = document.createDocumentFragment();
          rows.forEach((r) => frag.appendChild(r));
          tbody.replaceChildren(frag);
          tbl.dispatchEvent(new CustomEvent("sl:table-sorted", { bubbles: true }));
        };
        thead.addEventListener("click", (ev) => {
          const th = ev.target instanceof Element ? ev.target.closest("th[data-sortable]") : null;
          if (th) doSort(th);
        });
        thead.addEventListener("keydown", (ev) => {
          if (ev.key !== "Enter" && ev.key !== " ") return;
          const th = ev.target instanceof Element ? ev.target.closest("th[data-sortable]") : null;
          if (!th) return;
          ev.preventDefault();
          doSort(th);
        });
      });
    }

    const LAB_FILTER_STORAGE_KEY = "fdai.labs.filters.v1";

    function saveLabFilterState() {
      try {
        const snap = {
          runModule: activeRunModuleFilter,
          twinFilter: activeTwinVerdictFilter,
          twinSearch: document.getElementById("slTwinSearch")?.value || "",
          convFilter: document.getElementById("slConvFilter")?.value || "all",
          convSearch: document.getElementById("slConvSearch")?.value || "",
          abFilter: document.getElementById("slAbFilter")?.value || "all",
          abSearch: document.getElementById("slAbSearch")?.value || "",
          aksService: activeAksService || "order-fulfillment"
        };
        window.sessionStorage?.setItem(LAB_FILTER_STORAGE_KEY, JSON.stringify(snap));
      } catch (_e) { window.__fdaiReportDiag?.("labs", _e); }
    }

    let isWritingLabUrlState = false;

    function setLabUrlParams(patch) {
      if (!patch || typeof patch !== "object") return;
      isWritingLabUrlState = true;
      try {
        if (window.FdaiUrlState && typeof window.FdaiUrlState.set === "function") {
          window.FdaiUrlState.set(patch, { push: false });
        } else {
          const url = new URL(location.href);
          let changed = false;
          Object.keys(patch).forEach((k) => {
            const v = patch[k];
            if (v === null || v === undefined || v === "") {
              if (url.searchParams.has(k)) {
                url.searchParams.delete(k);
                changed = true;
              }
            } else {
              const s = String(v);
              if (url.searchParams.get(k) !== s) {
                url.searchParams.set(k, s);
                changed = true;
              }
            }
          });
          if (changed) {
            const safeHash = (url.hash && !/^#tab=/i.test(url.hash)) ? url.hash : "";
            history.replaceState({}, "", `${url.pathname}${url.search}${safeHash}`);
          }
        }
      } catch (_e) { window.__fdaiReportDiag?.("labs", _e); } finally {
        isWritingLabUrlState = false;
      }
    }

    function applyLabUrlFiltersToDom(pid) {
      const activePid = pid || getActivePanelId();
      const sp = new URLSearchParams(location.search || "");
      const q = (sp.get("q") || "").trim();

      if (activePid === "labs") {
        const mod = (sp.get("module") || "").trim();
        if (mod) {
          activeRunModuleFilter = mod;
          document.querySelectorAll("#slRunsFilterGroup [data-run-filter]").forEach((c) => {
            const on = c.getAttribute("data-run-filter") === activeRunModuleFilter;
            c.classList.toggle("is-active", on);
            c.setAttribute("aria-pressed", String(on));
          });
        }
      } else if (activePid === "aks-commerce") {
        const svc = (sp.get("service") || sp.get("service_id") || "").trim();
        if (svc === "order-fulfillment" || svc === "catalog-browse") {
          activeAksService = svc;
          document.querySelectorAll("[data-aks-service]").forEach((b) => {
            const on = b.getAttribute("data-aks-service") === activeAksService;
            b.classList.toggle("is-active", on);
            b.setAttribute("aria-pressed", String(on));
          });
        }
        const chaos = (sp.get("chaos") || "").trim();
        const chaosSel = document.getElementById("slChaosScenario");
        if (chaos && chaosSel && Array.from(chaosSel.options).some((o) => o.value === chaos)) {
          chaosSel.value = chaos;
        }
      } else if (activePid === "assurance-twin") {
        const v = (sp.get("verdict") || "").trim();
        if (v) {
          activeTwinVerdictFilter = v;
          document.querySelectorAll("#slTwinFilterGroup [data-twin-filter]").forEach((c) => {
            const on = c.getAttribute("data-twin-filter") === activeTwinVerdictFilter;
            c.classList.toggle("is-active", on);
            c.setAttribute("aria-pressed", String(on));
          });
        }
        const twinS = document.getElementById("slTwinSearch");
        if (twinS && sp.has("q")) twinS.value = q;
        if (typeof restoreSimControlsFromUrl === "function") restoreSimControlsFromUrl();
      } else if (activePid === "forecast-learning") {
        const period = (sp.get("period") || "").trim();
        const perSel = document.getElementById("slForecastPeriodFilter");
        if (perSel && period && Array.from(perSel.options).some((o) => o.value === period)) {
          perSel.value = period;
        }
        const model = (sp.get("model") || "").trim();
        const modSel = document.getElementById("slForecastModelFilter");
        if (modSel && model && Array.from(modSel.options).some((o) => o.value === model)) {
          modSel.value = model;
        }
        if (typeof syncForecastFilterView === "function") syncForecastFilterView();
      } else if (activePid === "conversation-assurance") {
        const v = (sp.get("verdict") || "").trim();
        const convF = document.getElementById("slConvFilter");
        const mappedSel = v === "abstain" ? "review" : v;
        if (convF && mappedSel && Array.from(convF.options).some((o) => o.value === mappedSel)) convF.value = mappedSel;
        if (typeof syncConvVerdictChipsDom === "function") syncConvVerdictChipsDom(v || (convF ? convF.value : "all"));
        if (typeof setConvFailFirstMode === "function") setConvFailFirstMode(sp.get("sort") === "fail-first", { skipUrl: true, skipFilter: true });
        const convS = document.getElementById("slConvSearch");
        if (convS && sp.has("q")) convS.value = q;
      } else if (activePid === "context-selection-comparisons") {
        const st = (sp.get("status") || "").trim();
        const abF = document.getElementById("slAbFilter");
        if (abF && st && Array.from(abF.options).some((o) => o.value === st)) abF.value = st;
        const abS = document.getElementById("slAbSearch");
        if (abS && sp.has("q")) abS.value = q;
      } else if (activePid === "agent-gateway") {
        if (typeof agRestoreFromUrl === "function") agRestoreFromUrl();
      }
    }

    function restoreLabFilterState() {
      try {
        const raw = window.sessionStorage?.getItem(LAB_FILTER_STORAGE_KEY);
        if (raw) {
          const snap = JSON.parse(raw);
          if (snap && typeof snap === "object") {
            if (typeof snap.runModule === "string") {
              activeRunModuleFilter = snap.runModule;
              document.querySelectorAll("#slRunsFilterGroup [data-run-filter]").forEach((c) => {
                const on = c.getAttribute("data-run-filter") === activeRunModuleFilter;
                c.classList.toggle("is-active", on);
                c.setAttribute("aria-pressed", String(on));
              });
            }
            if (typeof snap.twinFilter === "string") {
              activeTwinVerdictFilter = snap.twinFilter;
              document.querySelectorAll("#slTwinFilterGroup [data-twin-filter]").forEach((c) => {
                const on = c.getAttribute("data-twin-filter") === activeTwinVerdictFilter;
                c.classList.toggle("is-active", on);
                c.setAttribute("aria-pressed", String(on));
              });
            }
            const twinS = document.getElementById("slTwinSearch");
            if (twinS && typeof snap.twinSearch === "string") twinS.value = snap.twinSearch;
            const convS = document.getElementById("slConvSearch");
            if (convS && typeof snap.convSearch === "string") convS.value = snap.convSearch;
            const convF = document.getElementById("slConvFilter");
            if (convF && typeof snap.convFilter === "string") convF.value = snap.convFilter;
            const abS = document.getElementById("slAbSearch");
            if (abS && typeof snap.abSearch === "string") abS.value = snap.abSearch;
            const abF = document.getElementById("slAbFilter");
            if (abF && typeof snap.abFilter === "string") abF.value = snap.abFilter;
            if (snap.aksService === "order-fulfillment" || snap.aksService === "catalog-browse") {
              activeAksService = snap.aksService;
              document.querySelectorAll("[data-aks-service]").forEach((b) => {
                const on = b.getAttribute("data-aks-service") === activeAksService;
                b.classList.toggle("is-active", on);
                b.setAttribute("aria-pressed", String(on));
              });
            }
          }
        }
      } catch (_e) { window.__fdaiReportDiag?.("labs", _e); }
      // URL query parameters always take precedence over sessionStorage for canonical reload restoration.
      applyLabUrlFiltersToDom(getActivePanelId());
    }

    function updateActiveFilterChip(btnId, activeCount) {
      const btn = document.getElementById(btnId);
      if (!btn) return;
      if (activeCount > 0) {
        btn.hidden = false;
        btn.textContent = `활성 필터 ${activeCount}건 · 초기화`;
      } else {
        btn.hidden = true;
      }
    }

    function applyTableRowCap(matchedRows, key, isFiltered, barId, textId, btnId, unitLabel) {
      const bar = document.getElementById(barId);
      const txtEl = document.getElementById(textId);
      const btn = document.getElementById(btnId);
      const totalMatched = matchedRows.length;
      matchedRows.forEach((tr) => {
        delete tr.dataset.slCapped;
      });
      if (isFiltered || totalMatched <= TABLE_ROW_CAP) {
        if (bar) bar.hidden = true;
        return totalMatched;
      }
      const expanded = Boolean(tableExpandedState[key]);
      let shown = totalMatched;
      if (!expanded) {
        matchedRows.forEach((tr, idx) => {
          if (idx >= TABLE_ROW_CAP) {
            tr.hidden = true;
            tr.dataset.slCapped = "1";
          }
        });
        shown = TABLE_ROW_CAP;
      }
      if (bar) bar.hidden = false;
      if (txtEl) {
        txtEl.textContent = expanded
          ? `전체 ${totalMatched}${unitLabel} 표시 중`
          : `상위 ${TABLE_ROW_CAP}${unitLabel} 우선 표시 · 전체 ${totalMatched}${unitLabel}`;
      }
      if (btn) {
        btn.textContent = expanded ? "간략히 보기" : `더보기 (+${totalMatched - TABLE_ROW_CAP}${unitLabel})`;
      }
      return shown;
    }

    function makeCell(text, cls) {
      const td = document.createElement("td");
      if (cls) td.className = cls;
      td.textContent = text == null ? "-" : String(text);
      return td;
    }

    function renderEmptyTableRow(tbody, colSpan, message) {
      if (!tbody) return;
      const tr = document.createElement("tr");
      const td = document.createElement("td");
      td.colSpan = colSpan;
      td.className = "cell-muted";
      const box = document.createElement("div");
      box.className = "fdai-empty-elegant";
      box.setAttribute("role", "status");
      box.textContent = message || "수집된 데이터 없음 (미측정)";
      td.appendChild(box);
      tr.appendChild(td);
      tbody.replaceChildren(tr);
    }

    function cleanParens(text) {
      let s = String(text == null ? "" : text);
      let prev = "";
      let guard = 0;
      while (s !== prev && guard < 4) {
        prev = s;
        s = s.replace(/\(([^()]*)\(([^()]*)\)([^()]*)\)/g, (_, a, b, c) => {
          const parts = [a.trim(), b.trim(), c.trim()].filter(Boolean);
          return parts.length ? `(${parts.join(" · ")})` : "";
        });
        guard += 1;
      }
      return s.replace(/\(\s*\)/g, "").replace(/\s{2,}/g, " ").trim();
    }

    function redactMachineIds(text) {
      let s = String(text == null ? "" : text);
      s = s.replace(/\b[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}\b/gi, (m) => `식별자 ${m.slice(0, 6)}…`);
      s = s.replace(/\bsha256:[0-9a-f]{12,}\b/gi, (m) => `무결성 해시 ${m.slice(7, 13)}…`);
      s = s.replace(/\b[0-9a-f]{24,}\b/gi, (m) => `해시 ${m.slice(0, 6)}…`);
      return s;
    }

    function humanizeSlugLabel(text) {
      let s = String(text == null ? "" : text);
      const slugPrefixes = [
        [/\b(log-[a-z0-9-]{4,})\b/gi, "로그 작업 영역"],
        [/\b(kv-[a-z0-9-]{4,})\b/gi, "키 보관소"],
        [/\b(aks-[a-z0-9-]{4,})\b/gi, "AKS 클러스터"],
        [/\b(vnet-[a-z0-9-]{4,})\b/gi, "가상 네트워크"],
        [/\b(nsg-[a-z0-9-]{4,})\b/gi, "네트워크 보안 그룹"]
      ];
      slugPrefixes.forEach(([re, label]) => {
        s = s.replace(re, (match) => `${label}(${match.length > 16 ? `${match.slice(0, 14)}…` : match})`);
      });
      return s;
    }

    function humanizeDisplayText(val) {
      if (val == null) return "-";
      const raw = String(val);
      return cleanParens(humanizeSlugLabel(redactMachineIds(raw)));
    }

    function setTxt(id, val) {
      const el = document.getElementById(id);
      if (!el) return;
      if (val == null) {
        el.textContent = "-";
        el.removeAttribute("data-ut-tip");
        return;
      }
      const rawStr = String(val);
      const preserveRaw = el.tagName === "CODE" || Boolean(el.closest(".drawer-tech-details"));
      const rendered = preserveRaw ? rawStr : humanizeDisplayText(val);
      el.textContent = rendered;
      if (
        rawStr &&
        rawStr !== "-" &&
        (el.closest(".insp-card, .drawer-tech-details, .drawer-kv-grid, .drawer-summary-card") ||
          rendered.includes("…") ||
          rendered.includes("..."))
      ) {
        el.setAttribute("data-ut-tip", rawStr);
      } else {
        el.removeAttribute("data-ut-tip");
      }
    }

    function isNeutralDiffLine(line) {
      const s = String(line || "");
      return /온톨로지 기준선|등록 정책 규칙|평가 정책 규칙|최근 7일 기준선 준수|기준선 준수|기준선 신호|평가 주체|대상 규칙|대상 리소스 유형|운영 차단 여부:\s*없음|최근 갱신|기록 시각|평가 시각|baseline_snapshot|rule_violations:\s*0|blocks_action:\s*false|회귀 0건|호환 유지|소유자 태그 보강|태그 규격 일관화|candidate_diff/i.test(s);
    }

    function renderDiffLines(container, cls, lines, emptyMsg) {
      if (!container) return;
      const frag = document.createDocumentFragment();
      if (!Array.isArray(lines) || lines.length === 0) {
        const div = document.createElement("div");
        div.className = "cell-muted";
        div.textContent = emptyMsg || "수집된 데이터 없음";
        frag.appendChild(div);
      } else {
        frag.appendChild(createLabCodeBlock(lines.map(String).join("\n"), "diff",
          cls === "diff-line-del" ? "적용 전 기록" : "적용 후 기록"));
      }
      container.replaceChildren(frag);
    }

    function createLabCodeBlock(src, langHint, title) {
      const hl = window.FdaiCodeBlock || window.fdaiCodeHighlight;
      if (hl) {
        const text = String(src ?? "");
        const trimmed = text.trim();
        if (!langHint && typeof hl.renderRichContent === "function" && /```|(^|\n)\s{0,3}(?:#{1,3}\s|[-*]\s)/.test(trimmed)) {
          const rich = hl.renderRichContent(text, { title, copyable: false, compact: true });
          if (rich) return rich;
        }
        if (typeof hl.createBlock === "function") {
          return hl.createBlock(text, langHint, { title, copyable: false });
        }
      }
      // Deferred shared scripts enhance this plain-text block once the API is ready.
      const pre = document.createElement("pre");
      pre.className = "cs-code-pre ed-hl";
      pre.setAttribute("data-lab-code", "pending");
      pre.setAttribute("data-code-lang", langHint || "");
      pre.setAttribute("data-code-title", title || "");
      pre.textContent = src;
      return pre;
    }

    function enhanceLabCode(root) {
      const hl = window.FdaiCodeBlock || window.fdaiCodeHighlight;
      if (hl && typeof hl.enhanceAll === "function") {
        const scope = root || document.getElementById("fdaiMain");
        scope.querySelectorAll('pre[data-lab-code="pending"]').forEach((pre) => {
          pre.replaceWith(createLabCodeBlock(pre.textContent, pre.getAttribute("data-code-lang"), pre.getAttribute("data-code-title")));
        });
        hl.enhanceAll(scope);
      }
    }

    function installLabButtonTooltips(root) {
      document.querySelectorAll('[data-float-open-target]').forEach((button) => {
        if (!button.closest('[data-float-inspector="panel"]')) return;
        const panel = Array.from(document.querySelectorAll(".panel-view")).find((section) =>
          section.dataset.panelId === button.getAttribute("data-float-open-target"));
        const toolbar = panel && Array.from(panel.querySelectorAll(".card-head .toolbar-inline"))
          .find((host) => !host.closest('[data-float-inspector="panel"]'));
        if (toolbar) toolbar.appendChild(button);
      });
      (root || document.getElementById("fdaiMain")).querySelectorAll("button").forEach((button) => {
        const label = button.getAttribute("aria-label") || button.textContent.trim();
        if (!button.hasAttribute("data-ut-title")) button.setAttribute("data-ut-title", label);
        if (button.hasAttribute("data-ut-body")) return;
        let body = "이 화면의 표시 상태만 변경합니다. 운영 리소스에는 영향을 주지 않습니다.";
        if (/Reset|ActiveFilter/.test(button.id)) body = "현재 패널의 검색어와 필터만 초기화합니다. 기록과 운영 리소스는 변경하지 않습니다.";
        else if (/Copy/.test(button.id)) body = "클립보드 권한이 허용되면 현재 항목을 복사합니다. 실패 시 안내하며 서버 기록은 변경하지 않습니다.";
        else if (/Csv/.test(button.id)) body = "현재 표시된 행만 CSV로 내려받습니다. 서버 기록과 운영 리소스는 변경하지 않습니다.";
        else if (/Refresh|Retry|Sync/.test(button.id)) body = "읽기 전용 API를 다시 조회합니다. 조회 결과가 없거나 실패하면 해당 상태를 안내합니다.";
        else if (/More/.test(button.id)) body = "이미 조회한 목록의 표시 개수를 늘리거나 줄입니다. 기록은 변경하지 않습니다.";
        else if (/Chat/.test(button.id) || button.hasAttribute("data-open-chat-context")) body = "현재 화면이나 항목을 채팅에 전달합니다. 질문 작성만 도우며 자동 제출하지 않습니다.";
        button.setAttribute("data-ut-body", body);
      });
    }

    function renderTwinResources(container, items, emptyMsg) {
      if (!container) return;
      const frag = document.createDocumentFragment();
      if (!Array.isArray(items) || items.length === 0) {
        const note = document.createElement("div");
        note.className = "sl-unmeasured-note";
        note.textContent = emptyMsg || "수집된 영향 리소스 데이터가 없습니다 (미측정).";
        frag.appendChild(note);
        container.replaceChildren(frag);
        return;
      }
      items.forEach((r) => {
        const row = document.createElement("div");
        row.className = "settings-row";
        row.tabIndex = 0;
        row.setAttribute("role", "button");
        row.style.cursor = "pointer";

        const pair = document.createElement("div");
        pair.className = "sl-icon-pair";
        const img = document.createElement("img");
        img.className = "sl-az-ico";
        img.src = safeAssetSrc(r.ico, "/azure-icons/monitor.svg");
        img.alt = "";
        const copy = document.createElement("div");
        const strong = document.createElement("strong");
        strong.textContent = r.name || "-";
        const sub = document.createElement("div");
        sub.className = "wb-item-sub";
        sub.textContent = r.sub || "";
        copy.append(strong, sub);
        pair.append(img, copy);

        const badge = document.createElement("span");
        badge.className = `cs-badge ${r.cls || "tone-neutral"}`;
        badge.textContent = r.sev || "미측정";

        const openResDrawer = () => {
          const curTwin = activeTwinPrKey ? activeTwinPrMap[activeTwinPrKey] : null;
          openUpgradedDrawer({
            triggerEl: row,
            itemId: activeTwinPrKey || r.name || "",
            skipUrl: true,
            title: r.name || "영향받는 리소스",
            badge: r.sev || "미측정",
            tone: r.cls || "tone-neutral",
            meta: "변경 영향 분석",
            summary: curTwin
              ? `사전 검증 '${curTwin.displayRef || activeTwinPrKey}'의 영향 범위에 포함된 리소스입니다.`
              : "사전 검증의 영향 범위에 포함된 리소스입니다.",
            primaryFacts: [
              ["리소스 정보", r.sub || ""],
              ["검증 판정", curTwin?.verdict || ""],
              ["탐지 내용", curTwin?.afterCount || ""]
            ],
            techFacts: [
              ["검증 ID", activeTwinPrKey || ""],
              ["기준 스냅샷", curTwin?.rev || ""]
            ],
            href: Sel.buildUrl("ontology", r.name || ""),
            hrefLabel: "온톨로지 보기 →"
          });
        };
        row.addEventListener("click", openResDrawer);
        row.addEventListener("keydown", (ev) => {
          if (ev.key === "Enter" || ev.key === " ") {
            ev.preventDefault();
            openResDrawer();
          }
        });

        row.append(pair, badge);
        frag.appendChild(row);
      });
      container.replaceChildren(frag);
    }

    /* --- Shared Humanizer & Deep-Link Selection Adapters --- */
    const H = {
      resourceType(raw) {
        if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.resourceType === "function") {
          return window.fdaiV1Humanize.resourceType(raw);
        }
        return String(raw || "관측 대상");
      },
      action(raw) {
        if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.action === "function") {
          return window.fdaiV1Humanize.action(raw);
        }
        return String(raw || "운영 이벤트");
      },
      actor(raw) {
        if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.actor === "function") {
          return window.fdaiV1Humanize.actor(raw);
        }
        return String(raw || "FDAI 시스템");
      },
      mode(raw) {
        const key = String(raw || "").trim().toLowerCase();
        if (key === "shadow") return "관찰 전용";
        if (key === "enforce") return "실제 적용";
        if (key === "advisory") return "권고 모드";
        if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.mode === "function") {
          return window.fdaiV1Humanize.mode(raw);
        }
        return raw ? String(raw) : "미측정";
      },
      timestamp(raw) {
        if (!raw) return "미측정";
        return labFormatTimestamp(raw);
      },
      localClock(raw) {
        return labFormatTimestamp(raw || new Date().toISOString(), { clockOnly: true });
      },
      ruleId(raw) {
        if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.ruleId === "function") {
          return window.fdaiV1Humanize.ruleId(raw);
        }
        return String(raw || "");
      },
      remediationAction(raw) {
        const s = String(raw || "").trim();
        if (!s || s.toLowerCase() === "none") return "수동 검토 (자동 조치 없음)";
        if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.remediationAction === "function") {
          return window.fdaiV1Humanize.remediationAction(s);
        }
        return s;
      },
      severity(raw) {
        if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.severity === "function") {
          return window.fdaiV1Humanize.severity(raw);
        }
        return String(raw || "정보");
      },
      localizeIsoTimestamps(raw) {
        const txt = String(raw || "");
        if (!txt) return txt;
        return txt.replace(/\b\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d+)?Z\b/g, (iso) => labFormatTimestamp(iso));
      },
      signalName(raw) {
        const map = {
          transition_batches: "상태 전환 관측 배치",
          state_transitions_recent: "최근 상태 전환 횟수",
          ontology_resources: "온톨로지 관측 리소스",
          inventory_replica_lag: "재고 복제 지연",
          db_pool_usage: "DB 연결 풀 사용률",
          order_p95_ms: "주문 응답 지연 (p95)",
          catalog_p95_ms: "카탈로그 응답 지연 (p95)",
          orders_error_rate: "주문 오류율",
          catalog_error_rate: "카탈로그 오류율"
        };
        return map[raw] || H.resourceType(raw);
      },
      sourceLabel(raw) {
        const s = String(raw || "").trim();
        if (!s) return "미측정";
        if (s === "collector_gap") return "수집기 미응답";
        if (s.startsWith("postgres:operational_state")) return "로컬 상태 원장";
        if (s.startsWith("postgres:ontology")) return "온톨로지 그래프";
        if (s === "prom-01") return "메트릭 수집기 (Prometheus)";
        if (s === "otel-02") return "트레이스 수집기 (OTel)";
        return s;
      },
      mechanism(raw) {
        const map = {
          kubernetes_dependency_evaluation_provider: "쿠버네티스 의존성 평가",
          reasoning_model_completion_compatibility: "추론 모델 호환성 검증",
          kubernetes_webhook_failure_source_candidate: "웹훅 장애 원인 후보 분석",
          kubernetes_direct_admission_condition_evidence: "직접 어드미션 조건 근거",
          kubernetes_bounded_evidence_budgeting: "제한 근거 예산 제어"
        };
        return map[raw] || String(raw || "보정 구간").replace(/_/g, " ");
      },
      humanizeResourceTokens(raw) {
        let txt = String(raw || "");
        if (!txt) return txt;
        const tokenPat = /\b(?:compute|network|storage|database|security|identity|cache|container|kubernetes-cluster|managed-identity)\.[a-z0-9._-]+\b|\b(?:kubernetes-cluster|managed-identity)\b/gi;
        return txt.replace(tokenPat, (match) => {
          const lower = match.toLowerCase();
          if (lower === "compute.vm-scale-set" || lower.startsWith("compute.vm-scale-set.")) {
            const label = H.resourceType("compute.vm-scale-set");
            return lower === "compute.vm-scale-set" ? label : `${label} 정책`;
          }
          if (lower === "kubernetes-cluster" || lower.startsWith("kubernetes-cluster.")) {
            const label = H.resourceType("kubernetes-cluster");
            return lower === "kubernetes-cluster" ? label : `${label} 정책`;
          }
          if (lower === "managed-identity" || lower.startsWith("managed-identity.")) {
            const label = H.resourceType("managed-identity");
            return lower === "managed-identity" ? label : `${label} 정책`;
          }
          return H.resourceType(match);
        });
      }
    };

    const Sel = {
      get() {
        if (window.fdaiV1Selection && typeof window.fdaiV1Selection.getSelectedItem === "function") {
          return window.fdaiV1Selection.getSelectedItem();
        }
        try {
          return (new URLSearchParams(location.search || "").get("item") || "").trim();
        } catch (_e) {
          return "";
        }
      },
      set(itemId, opts) {
        if (window.fdaiV1Selection && typeof window.fdaiV1Selection.setSelectedItem === "function") {
          window.fdaiV1Selection.setSelectedItem(itemId, opts || {});
          return;
        }
        try {
          const url = new URL(location.href);
          if (itemId) url.searchParams.set("item", String(itemId));
          else url.searchParams.delete("item");
          history.replaceState({}, "", `${url.pathname}${url.search}${url.hash}`);
        } catch (_e) { window.__fdaiReportDiag?.("labs", _e); }
      },
      clear(opts) {
        if (window.fdaiV1Selection && typeof window.fdaiV1Selection.clearSelectedItem === "function") {
          window.fdaiV1Selection.clearSelectedItem(opts || {});
          return;
        }
        Sel.set(null, opts);
      },
      buildUrl(panelId, itemId, extra) {
        if (window.fdaiV1Selection && typeof window.fdaiV1Selection.buildItemUrl === "function") {
          return window.fdaiV1Selection.buildItemUrl(panelId, itemId, extra);
        }
        const destinations = {
          "ontology": "/governance/ontology", "rules": "/governance/rules",
          "architecture": "/governance/architecture", "audit": "/evidence/audit",
          "conversation-search": "/evidence/conversation-search", "live": "/operations/live",
          "llm-cost": "/overview/llm-cost", "settings-models": "/settings/models",
          "settings-general": "/settings/general"
        };
        const base = typeof window.fdaiPanelUrl === "function" ? window.fdaiPanelUrl(panelId)
          : destinations[panelId] || (panelId === "labs" ? "/labs" : `/labs/${encodeURIComponent(panelId)}`);
        const params = new URLSearchParams();
        if (itemId) params.set("item", String(itemId));
        Object.entries(extra || {}).forEach(([key, value]) => {
          if (value != null && value !== "") params.set(key, String(value));
        });
        return params.size ? `${base}?${params}` : base;
      },
      focus(el) {
        if (!el) return;
        if (window.fdaiV1Selection && typeof window.fdaiV1Selection.focusItemElement === "function") {
          window.fdaiV1Selection.focusItemElement(el);
          return;
        }
        try { el.scrollIntoView({ block: "center", behavior: "smooth" }); } catch (_e) { window.__fdaiReportDiag?.("labs", _e); }
      }
    };

    const Shim = {
      border(el, ms) {
        if (window.fdaiV1Shimmer && typeof window.fdaiV1Shimmer.border === "function") {
          window.fdaiV1Shimmer.border(el, ms);
        }
      },
      bg(el, ms) {
        if (window.fdaiV1Shimmer && typeof window.fdaiV1Shimmer.bg === "function") {
          window.fdaiV1Shimmer.bg(el, ms);
        }
      },
      pulse(el, ms) {
        if (window.fdaiV1Shimmer && typeof window.fdaiV1Shimmer.pulse === "function") {
          window.fdaiV1Shimmer.pulse(el, ms);
        }
      },
      markStreaming(el, on) {
        if (window.fdaiV1Shimmer && typeof window.fdaiV1Shimmer.markStreaming === "function") {
          window.fdaiV1Shimmer.markStreaming(el, on);
        }
      }
    };

    function createTopoLiveRingSvg() {
      const svg = document.createElementNS(SVG_NS, "svg");
      svg.setAttribute("class", "sl-topo-live-svg");
      svg.setAttribute("viewBox", "0 0 16 16");
      svg.setAttribute("aria-hidden", "true");
      const core = document.createElementNS(SVG_NS, "circle");
      core.setAttribute("cx", "8");
      core.setAttribute("cy", "8");
      core.setAttribute("r", "3");
      core.setAttribute("fill", "var(--sig-live)");
      const ring = document.createElementNS(SVG_NS, "circle");
      ring.setAttribute("class", "fdai-svg-live-ring");
      ring.setAttribute("cx", "8");
      ring.setAttribute("cy", "8");
      ring.setAttribute("r", "4.5");
      svg.append(core, ring);
      return svg;
    }

    function setTopoLiveRings(active) {
      document.querySelectorAll("[data-topo-node]").forEach((node) => {
        node.querySelectorAll(".sl-topo-live-svg").forEach((s) => s.remove());
        if (!active) return;
        const badge = node.querySelector("[data-node-badge]");
        const isObserved = badge && badge.classList.contains("tone-live");
        const pair = node.querySelector(".sl-icon-pair");
        if (isObserved && pair) {
          pair.appendChild(createTopoLiveRingSvg());
        }
      });
    }

    function syncStreamingIndicators(isLiveMeasured) {
      const bar = document.getElementById("slLiveBoundaryBar");
      Shim.markStreaming(bar, isLiveMeasured);
      const pid = getActivePanelId();
      const panelTargets = {
        "labs": document.getElementById("slLauncherGrid"),
        "aks-commerce": document.getElementById("slAksTopo"),
        "assurance-twin": document.getElementById("slTwinInspector"),
        "forecast-learning": document.getElementById("slForecastInspector"),
        "conversation-assurance": document.getElementById("slConvDetail"),
        "context-selection-comparisons": document.getElementById("slAbSummaryStrip")
      };
      Object.entries(panelTargets).forEach(([id, el]) => {
        if (el) Shim.markStreaming(el, isLiveMeasured && id === pid);
      });
      setTopoLiveRings(isLiveMeasured && isLabLiveMode());
    }

    function shimmerActivePanelOnPulse(hasDelta) {
      const pid = getActivePanelId();
      const statusBadge = document.getElementById("slLiveStatusBadge");
      if (statusBadge) {
        if (hasDelta) Shim.pulse(statusBadge);
        else Shim.border(statusBadge);
      }
      if (pid === "labs") {
        const firstRow = document.querySelector("#slRecentRunsTable tbody tr[data-run-id]");
        if (firstRow) Shim.bg(firstRow);
        if (hasDelta) {
          document.querySelectorAll("#slLauncherGrid .sl-launcher-card").forEach((c) => Shim.border(c));
        }
      } else if (pid === "aks-commerce") {
        document.querySelectorAll("[data-topo-node]").forEach((n) => {
          if (n.querySelector("[data-node-badge].tone-live")) Shim.border(n);
        });
        const firstSig = document.querySelector("#slAksSignalTable tbody tr[data-sig-name]");
        if (firstSig && hasDelta) Shim.bg(firstSig);
        const firstTr = document.querySelector("#slAksTransTable tbody tr[data-trans-id]");
        if (firstTr) Shim.bg(firstTr);
      } else if (pid === "assurance-twin") {
        Shim.border(document.getElementById("slTwinRevisionPill"));
        if (hasDelta) Shim.pulse(document.getElementById("slTwinVerdict"));
        const selRow = document.querySelector("#slTwinPrTable tbody tr.sl-row-selected");
        if (selRow) Shim.bg(selRow);
      } else if (pid === "forecast-learning") {
        Shim.border(document.getElementById("slForecastCalBadge"));
        if (hasDelta) Shim.pulse(document.getElementById("slForecastInspector"));
        const selCell = document.querySelector("#slForecastHeatmap .sl-hm-cell.is-selected");
        if (selCell) Shim.bg(selCell);
      } else if (pid === "conversation-assurance") {
        Shim.border(document.getElementById("slConvTopBadge1"));
        const firstCase = document.querySelector("#slConvTable tbody tr[data-conv-id]");
        if (firstCase && hasDelta) Shim.bg(firstCase);
      } else if (pid === "context-selection-comparisons") {
        Shim.border(document.getElementById("slAbHeaderBadge"));
        if (hasDelta) Shim.pulse(document.getElementById("slAbSummaryStrip"));
        const selAb = document.querySelector("#slAbTable tbody tr.sl-row-selected");
        if (selAb) Shim.bg(selAb);
      }
    }

    function updateLabChatContext(panelTitle, itemLabel, itemSummary) {
      const baseTitle = panelTitle || document.getElementById("activePanelTitle")?.textContent || "실험실";
      const ctxBadge = itemLabel ? `개발 전용 실험실 / ${baseTitle} · ${itemLabel}` : `개발 전용 실험실 / ${baseTitle}`;
      setTxt("chatCtxBadge", ctxBadge);
      setTxt("chatInspContext", ctxBadge);
      if (itemSummary) {
        setTxt("chatInspSummary", `${baseTitle}${itemLabel ? ` (${itemLabel})` : ""}: ${itemSummary}`);
      }
    }

    function getGlobalSubscriptionFilter() {
      const s = labUrlParam("scope") || labUrlParam("sub") || labUrlParam("subscription");
      return s !== "all" ? s : "";
    }

    function isLabChatOpen() {
      if (typeof window.fdaiIsChatOpen === "function" && window.fdaiIsChatOpen()) return true;
      const sb = document.getElementById("fdaiChatSidebar");
      if (sb && !sb.hidden) return true;
      return Boolean(labUrlParam("chat"));
    }

    function isLabInteractiveSurfaceBusy() {
      if (isLabChatOpen()) return true;
      if (document.querySelector('[data-float-inspector="panel"].is-float-open')) return true;
      const bd = document.getElementById("fdaiDrawerBackdrop");
      if (bd && !bd.hidden) return true;
      if (document.querySelector('[role="dialog"]:not([hidden])')) {
        const dlg = document.querySelector('[role="dialog"]:not([hidden])');
        if (dlg && !dlg.closest("[hidden]")) return true;
      }
      const ae = document.activeElement;
      if (ae && (ae.tagName === "INPUT" || ae.tagName === "TEXTAREA" || ae.tagName === "SELECT" || ae.isContentEditable)) {
        return true;
      }
      return false;
    }

    function labUrlParam(key) {
      return String(window.FdaiUrlState && typeof window.FdaiUrlState.getParam === "function"
        ? window.FdaiUrlState.getParam(key, "")
        : new URLSearchParams(location.search || "").get(key) || "").trim();
    }

    function clearLabSearchParam() {
      if (!new URLSearchParams(location.search).has("q")) return;
      if (window.FdaiUrlState && typeof window.FdaiUrlState.set === "function") {
        window.FdaiUrlState.set({ q: null });
      } else {
        const url = new URL(location.href);
        url.searchParams.delete("q");
        history.replaceState({}, "", `${url.pathname}${url.search}${url.hash}`);
        window.dispatchEvent(new Event("fdai:urlstatechange"));
      }
    }

    function requestedLabItem(pid) {
      return labUrlParam("item") || labUrlParam("review") || Sel.get() || "";
    }

    let lastSyncedSubFilter = "";
    let isRestoringLabScopeSelect = false;
    const observedLabScopeSelects = new WeakSet();
    function restoreLabScopeSelects() {
      if (isRestoringLabScopeSelect) return false;
      isRestoringLabScopeSelect = true;
      try {
      const requested = getGlobalSubscriptionFilter();
      let changed = false;
      document.querySelectorAll('select[aria-label="Azure 구독 필터"], select[aria-label="Azure Subscription Filter"]').forEach((select) => {
        if (!observedLabScopeSelects.has(select)) {
          observedLabScopeSelects.add(select);
          new MutationObserver(() => {
            if (isRestoringLabScopeSelect) return;
            if (restoreLabScopeSelects()) refreshLabScopePanel();
          }).observe(select, { childList: true, subtree: true });
          select.addEventListener("change", () => {
            const value = select.value;
            const scope = value.startsWith("rg:") || Boolean(select.selectedOptions[0]?.dataset.labRequestedScope);
            if (window.FdaiUrlState && typeof window.FdaiUrlState.set === "function") {
              window.FdaiUrlState.set({
                scope: scope && value !== "all" ? value : null,
                sub: !scope && value !== "all" ? value : null,
                subscription: null
              });
            }
          });
        }
        // Shared hydration replaces options asynchronously. Never select a sample option in Live.
        if (isLabLiveMode() && Array.from(select.options).some((option) =>
          /조회 중|Loading|Fetching/i.test(option.textContent || "") || ["prod-core-kr", "prod-data-platform", "sec-shared-hub"].includes(option.value))) return;
        const normalize = (value) => String(value || "").replace(/^rg:/i, "").toLowerCase();
        let option = Array.from(select.options).find((item) => item.value === (requested || "all"))
          || (requested ? Array.from(select.options).find((item) => normalize(item.value) === normalize(requested)) : null);
        if (!option && requested) {
          // This is a requested filter, not an observed subscription or measurement.
          option = document.createElement("option");
          option.value = requested;
          option.textContent = `범위: URL 요청 (${requested})`;
          option.dataset.labRequestedScope = labUrlParam("scope") ? "1" : "";
          select.appendChild(option);
        }
        if (option && select.value !== option.value) {
          select.value = option.value;
          changed = true;
        }
      });
      return changed;
      } finally {
        isRestoringLabScopeSelect = false;
      }
    }

    function refreshLabScopePanel() {
      if (isLabLiveMode()) {
        const pid = getActivePanelId();
        probePanelApi(pid, buildActiveLabQuery(pid), { force: true });
      }
    }

    function syncGlobalSubscriptionScope(triggerRefresh) {
      const sub = getGlobalSubscriptionFilter();
      const signature = [labUrlParam("scope"), labUrlParam("sub"), labUrlParam("subscription")].join("|");
      const selectionChanged = restoreLabScopeSelects();
      const hintEl = document.getElementById("slScopeHint");
      if (hintEl) {
        hintEl.textContent = sub
          ? `범위 요청: ${humanizeDisplayText(sub)} · 실험실 원장은 범위별 필터 미지원`
          : "읽기 전용 운영 DB · 운영 리소스 무변경";
      }
      const changed = signature !== lastSyncedSubFilter;
      lastSyncedSubFilter = signature;
      if (triggerRefresh && (changed || selectionChanged)) {
        refreshLabScopePanel();
        return isLabLiveMode();
      }
      return false;
    }

    async function copyLabText(text, triggerBtn, successMessage) {
      if (!navigator.clipboard || typeof navigator.clipboard.writeText !== "function") {
        toast("이 브라우저에서는 클립보드 복사를 사용할 수 없습니다.");
        return false;
      }
      if (triggerBtn) {
        triggerBtn.disabled = true;
        triggerBtn.setAttribute("aria-busy", "true");
      }
      try {
        await navigator.clipboard.writeText(text);
        if (triggerBtn) flashButtonMicroFeedback(triggerBtn, "복사됨 ✓", 1800);
        toast(successMessage);
        return true;
      } catch (error) {
        console.warn("Labs clipboard write failed.", error.name);
        toast("복사하지 못했습니다. 브라우저의 클립보드 권한을 확인하세요.");
        return false;
      } finally {
        if (triggerBtn) {
          triggerBtn.disabled = false;
          triggerBtn.removeAttribute("aria-busy");
        }
      }
    }

    function copyItemDeepLink(panelId, itemId, triggerBtn) {
      const rel = Sel.buildUrl(panelId, itemId || "");
      const full = new URL(rel, location.origin).href;
      return copyLabText(full, triggerBtn,
        itemId ? "선택한 항목의 고유 URL을 복사했습니다." : "현재 화면 URL을 복사했습니다.");
    }

    function renderTechList(container, rows) {
      if (!container) return;
      const frag = document.createDocumentFragment();
      const valid = (Array.isArray(rows) ? rows : []).filter((r) => Array.isArray(r) && r[0]);
      if (valid.length === 0) {
        const row = document.createElement("div");
        row.className = "drawer-tech-row";
        const sp = document.createElement("span");
        sp.textContent = "기술 항목";
        const code = document.createElement("code");
        code.className = "cell-mono";
        code.textContent = "-";
        row.append(sp, code);
        frag.appendChild(row);
      } else {
        valid.forEach(([k, v, langHint]) => {
          const row = document.createElement("div");
          row.className = "drawer-tech-row";
          const sp = document.createElement("span");
          sp.textContent = String(k);
          const structured = v !== null && typeof v === "object";
          const src = structured ? JSON.stringify(v, null, 2) : (v == null || v === "" ? "-" : String(v));
          const block = structured || langHint || src.includes("\n") || /^\s*[\[{]/.test(src)
            || /^(?:az|kubectl|terraform|psql|bash)\s/.test(src);
          const code = block ? createLabCodeBlock(src, structured ? "json" : langHint || "", String(k))
            : document.createElement("code");
          if (!block) {
            code.className = "cell-mono";
            code.textContent = src;
            if (src && src !== "-") code.setAttribute("data-ut-tip", src);
          }
          row.append(sp, code);
          frag.appendChild(row);
        });
      }
      container.replaceChildren(frag);
    }

    let labDrawerTrigger = null;
    let labDrawerItemId = null;

    function openUpgradedDrawer(cfg) {
      const bd = document.getElementById("fdaiDrawerBackdrop");
      const titleEl = document.getElementById("fdaiDrawerTitle");
      const metaEl = document.getElementById("fdaiDrawerMeta");
      const bodyEl = document.getElementById("fdaiDrawerBody");
      const factsEl = document.getElementById("fdaiDrawerFacts");
      const foot = bd?.querySelector(".drawer-foot");
      if (!bd) return;

      labDrawerTrigger = cfg.triggerEl || null;
      labDrawerItemId = cfg.itemId ? String(cfg.itemId).trim() : null;
      if (labDrawerItemId && !cfg.skipUrl) {
        Sel.set(labDrawerItemId, { push: false });
      }

      const prose = typeof window.fdaiDetailProse === "function" ? window.fdaiDetailProse : (v) => String(v || "");
      const drawerTitle = prose(cfg.title) || "상세 보기";
      const summaryText = prose(cfg.summary);
      const nextStep = prose(cfg.nextStep);
      const plan = window.fdaiPlanDetailFacts(cfg.primaryFacts, { title: drawerTitle });
      const techFacts = [...(Array.isArray(cfg.techFacts) ? cfg.techFacts : []), ...plan.tech]
        .filter((r, i, all) => Array.isArray(r) && r[1] != null && !/^(?:|-)$/.test(String(r[1]).trim())
          && all.findIndex((x) => String(x[1]) === String(r[1])) === i);

      if (titleEl) titleEl.textContent = drawerTitle;
      if (metaEl) {
        const mFrag = document.createDocumentFragment();
        if (cfg.badge) {
          mFrag.appendChild(makeBadgeSpan(cfg.tone || "tone-neutral", cfg.badge, true));
        }
        if (cfg.meta) {
          const sp = document.createElement("span");
          sp.textContent = prose(cfg.meta);
          mFrag.appendChild(sp);
        }
        metaEl.replaceChildren(mFrag);
      }
      if (bodyEl) {
        bodyEl.className = summaryText ? "drawer-summary-card" : "drawer-desc";
        bodyEl.textContent = summaryText;
        bodyEl.hidden = !summaryText;
        // Reading order: what it is, then the facts.
        if (factsEl && bodyEl.parentNode === factsEl.parentNode) bodyEl.parentNode.insertBefore(bodyEl, factsEl);
      }
      if (factsEl) {
        const frag = document.createDocumentFragment();
        const primary = plan.facts.filter(([, v]) => v !== summaryText && v !== cfg.meta && v !== cfg.badge);
        if (primary.length > 0) {
          const grid = document.createElement("div");
          grid.className = "drawer-kv-grid";
          primary.forEach(([k, v]) => {
            const cell = document.createElement("div");
            cell.className = v.length >= 26 ? "drawer-kv-cell is-full" : "drawer-kv-cell";
            const dt = document.createElement("dt");
            dt.textContent = k;
            const dd = document.createElement("dd");
            dd.textContent = v;
            dd.setAttribute("data-ut-tip", v);
            cell.append(dt, dd);
            grid.appendChild(cell);
          });
          frag.appendChild(grid);
        }
        if (cfg.codePayload && cfg.codePayload.src) {
          frag.appendChild(
            createLabCodeBlock(
              cfg.codePayload.src,
              cfg.codePayload.lang || "json",
              cfg.codePayload.title || "검증 페이로드"
            )
          );
        }
        if (nextStep) {
          const next = document.createElement("section");
          next.className = "drawer-next-actions";
          next.setAttribute("data-drawer-block", "actions");
          const head = document.createElement("h4");
          head.className = "drawer-block-title";
          head.textContent = "지금 할 일";
          const step = document.createElement("p");
          step.className = "drawer-desc";
          step.textContent = nextStep;
          next.append(head, step);
          frag.appendChild(next);
        }
        if (techFacts.length > 0) {
          const details = document.createElement("details");
          details.className = "drawer-tech-details";
          details.setAttribute("data-drawer-block", "evidence");
          const sum = document.createElement("summary");
          const label = document.createElement("span");
          label.textContent = `추적 참조 ID (${techFacts.length}건)`;
          const hint = document.createElement("span");
          hint.className = "drawer-tech-hint";
          hint.textContent = "펼쳐서 확인";
          sum.append(label, hint);
          const list = document.createElement("div");
          list.className = "drawer-tech-list";
          renderTechList(list, techFacts);
          details.append(sum, list);
          frag.appendChild(details);
        }
        factsEl.replaceChildren(frag);
      }

      if (foot) {
        let copyBtn = document.getElementById("fdaiDrawerCopyLink");
        if (!copyBtn) {
          copyBtn = document.createElement("button");
          copyBtn.type = "button";
          copyBtn.id = "fdaiDrawerCopyLink";
          copyBtn.className = "cs-btn cs-btn-sm";
          copyBtn.setAttribute("data-action-surface", "copy");
          copyBtn.textContent = "링크 복사";
          copyBtn.addEventListener("click", () => {
            copyItemDeepLink(getActivePanelId(), labDrawerItemId || Sel.get());
          });
          foot.prepend(copyBtn);
        }
        copyBtn.hidden = !labDrawerItemId;

        let jmp = document.getElementById("fdaiDrawerJump");
        if (!jmp) {
          jmp = document.createElement("a");
          jmp.id = "fdaiDrawerJump";
          jmp.className = "cs-btn cs-btn-sm cs-btn-accent";
          jmp.setAttribute("data-action-surface", "navigate");
          foot.prepend(jmp);
        }
        const safeHref = safeNavHref(cfg.href);
        if (safeHref) {
          jmp.href = safeHref;
          jmp.textContent = cfg.hrefLabel || "관련 상세 화면 열기 →";
          jmp.hidden = false;
        } else {
          jmp.hidden = true;
        }
      }

      const askBtn = document.getElementById("fdaiDrawerAskChat");
      if (askBtn) {
        const panelTitle = document.getElementById("activePanelTitle")?.textContent?.trim() || "실험실";
        const factSummary = plan.facts.length
          ? plan.facts.slice(0, 4).map(([k, v]) => `${k}: ${v}`).join(" · ")
          : "";
        askBtn.dataset.askPrompt = `[실험실 · ${panelTitle}] '${cfg.title || labDrawerItemId || "선택 항목"}'${cfg.meta ? ` (${cfg.meta})` : ""}${factSummary ? ` [관측 수치: ${factSummary}]` : ""} · ${cfg.summary || ""} 실측 원장 근거와 권장 조치를 분석해 줘. (운영 리소스 무영향 · 샌드박스 읽기 전용)`;
      }

      bd.hidden = false;
      enhanceLabCode(bd);
      installLabButtonTooltips(bd);
      updateLabChatContext(
        document.getElementById("activePanelTitle")?.textContent || "실험실",
        cfg.title || labDrawerItemId || "",
        cfg.summary || cfg.meta || ""
      );
      document.getElementById("fdaiDrawerClose")?.focus();
    }

    function closeLabDrawerCleanup() {
      const bd = document.getElementById("fdaiDrawerBackdrop");
      if (bd) bd.hidden = true;
      if (labDrawerItemId) {
        if (typeof window.fdaiMarkDeepLinkInspectorDismissed === "function") {
          window.fdaiMarkDeepLinkInspectorDismissed(getActivePanelId(), labDrawerItemId);
        }
        labDrawerItemId = null;
        Sel.clear({ clearCompat: false });
      }
      if (labDrawerTrigger && typeof labDrawerTrigger.focus === "function") {
        labDrawerTrigger.focus();
        labDrawerTrigger = null;
      }
    }
    document.getElementById("fdaiDrawerClose")?.addEventListener("click", closeLabDrawerCleanup);
    document.getElementById("fdaiDrawerDismiss")?.addEventListener("click", closeLabDrawerCleanup);
    document.getElementById("fdaiDrawerAskChat")?.addEventListener("click", () => {
      labDrawerItemId = null;
      labDrawerTrigger = null;
    });
    document.getElementById("fdaiDrawerBackdrop")?.addEventListener("click", (ev) => {
      if (ev.target === ev.currentTarget) closeLabDrawerCleanup();
    });

    function bindRowKeyActivation(row, handler) {
      row.addEventListener("keydown", (ev) => {
        if (ev.key === "Enter" || ev.key === " ") {
          ev.preventDefault();
          handler();
        }
      });
    }

    let toastTimer = null;
    function toast(msg) {
      let el = document.getElementById("fdaiToast");
      if (!el) {
        el = document.createElement("div");
        el.id = "fdaiToast";
        el.className = "fdai-toast";
        el.setAttribute("role", "status");
        el.setAttribute("aria-live", "polite");
        document.body.appendChild(el);
      }
      el.textContent = msg;
      el.hidden = false;
      window.fdaiAnnounce?.(String(msg || ""));
      if (toastTimer) window.clearTimeout(toastTimer);
      toastTimer = window.setTimeout(() => { el.hidden = true; }, 2800);
    }

