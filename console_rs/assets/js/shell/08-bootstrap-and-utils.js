  function fdaiRenderInlineCodeText(targetEl, rawText) {
    if (!(targetEl instanceof Element)) return;
    const text = String(rawText ?? "");
    const frag = document.createDocumentFragment();
    const re = /`([^`\n]+)`/g;
    let last = 0;
    let m;
    while ((m = re.exec(text)) !== null) {
      if (m.index > last) frag.appendChild(document.createTextNode(text.slice(last, m.index)));
      const code = document.createElement("code");
      code.className = "cs-inline-code";
      code.textContent = m[1];
      frag.appendChild(code);
      last = m.index + m[0].length;
    }
    if (last < text.length) frag.appendChild(document.createTextNode(text.slice(last)));
    targetEl.replaceChildren(frag);
  }

  window.fdaiCodeHighlight = {
    resolveLang: fdaiResolveCodeLang,
    unwrapFence: fdaiUnwrapCodeFence,
    paint: fdaiPaintHighlight,
    highlightElement: fdaiHighlightElement,
    createBlock: fdaiCreateCodeBlock,
    createRichMarkdownBlock: fdaiCreateRichMarkdownBlock,
    renderMarkdown: fdaiRenderMarkdownSnippet,
    renderRichContent: fdaiRenderRichContent,
    renderInlineMarkdown: fdaiRenderInlineMarkdown,
    enhanceAll: fdaiEnhanceCodeBlocks,
    renderInlineCode: fdaiRenderInlineCodeText,
  };
  window.FdaiCodeBlock = window.fdaiCodeHighlight;
  window.fdaiRenderInlineCodeText = fdaiRenderInlineCodeText;

  window.fdaiOpenChatWithPrompt = function fdaiOpenChatWithPrompt(promptText, opts) {
    const clean = String(promptText || "").trim();
    const autoSend = Boolean(opts && opts.autoSend);
    let focusContext = opts && typeof opts.focusContext === "object" ? opts.focusContext : null;
    if (!focusContext && clean && typeof currentPanelId === "string" && currentPanelId) {
      const quoted = clean.match(/'([^']{2,100})'/);
      const inferredTitle = quoted ? quoted[1].trim() : (typeof currentPanelTitle === "string" ? currentPanelTitle : "");
      if (inferredTitle) {
        focusContext = {
          source_domain: typeof activeDomain === "string" ? activeDomain : "",
          source_panel: currentPanelId,
          entity_kind: typeof inferFocusEntityKind === "function" ? inferFocusEntityKind(currentPanelId, inferredTitle, "") : "panel",
          entity_id: "",
          display_title: inferredTitle,
          raw_reason: `${typeof activeDomainLabel === "string" ? activeDomainLabel : ""} · ${typeof currentPanelTitle === "string" ? currentPanelTitle : ""}`.trim(),
        };
      }
    }
    const trigger = document.getElementById("fdaiChatTrigger") || document.querySelector("[data-open-chat-context]");
    if (typeof closeDrawer === "function") closeDrawer({ viaUi: false });
    if (typeof closeFloatingDrawer === "function") closeFloatingDrawer(false);
    if (typeof toggleChatSidebar === "function" && document.getElementById("chatInput")) {
      const wasSidebarClosed = !chatOpen;
      toggleChatSidebar(true);
      if (autoSend && clean && typeof appendUserAndAgentTurn === "function") {
        const inp = document.getElementById("chatInput");
        if (inp) {
          inp.value = "";
          inp.dispatchEvent(new Event("input", { bubbles: true }));
        }
        appendUserAndAgentTurn(clean, { focusContext: focusContext || undefined, freshSession: wasSidebarClosed });
        return true;
      }
      window.__fdaiPendingPrefillFocus = focusContext || null;
      window.__fdaiPendingPrefillText = clean || "";
      if (focusContext && typeof setChatFocusIndicator === "function") setChatFocusIndicator(focusContext);
      window.setTimeout(() => {
        const input = document.getElementById("chatInput") || document.querySelector("textarea[data-chat-input]");
        if (input) {
          if (clean) input.value = clean;
          input.dispatchEvent(new Event("input", { bubbles: true }));
          input.focus();
        }
      }, 90);
      return true;
    }
    if (trigger) {
      trigger.click();
      window.setTimeout(() => {
        const input = document.getElementById("chatInput") || document.querySelector("textarea[data-chat-input]");
        if (input) {
          if (clean) input.value = clean;
          input.dispatchEvent(new Event("input", { bubbles: true }));
          input.focus();
        }
      }, 120);
      return true;
    }
    location.href = clean ? `/chat?prompt=${encodeURIComponent(clean)}` : "/chat";
    return false;
  };

  // Keep controls that lead to a panel this edition turned off out of reach. Links rendered later by
  // live hydration are covered by the observer. A link that carries information of its own (KPI card,
  // table row) keeps its content and only stops being a link; a link inside a sentence becomes plain text, so
  // the sentence keeps its words, also while a streamed answer still fades in; a plain action is hidden.
  function wireEditionAvailability() {
    const PANEL_ATTRS = ["data-sl-nav", "data-jump-panel", "data-hub-trigger", "data-panel-tab", "data-edition-needs"];
    const CONTROL_SELECTOR = PANEL_ATTRS.map((a) => `[${a}]`).join(",");
    const isInformative = (a) => Boolean(a.querySelector("strong, b, .kpi-value, [data-ov-kpi], .kpi-foot, td, h2, h3"));
    const isInSentence = (a) => [...(a.parentNode?.childNodes || [])].some((n) => (n.nodeType === 3 || n.classList?.contains("ed-fresh")) && /\p{L}/u.test(n.textContent));
    const gate = (el) => {
      if (el.matches("a[href]")) {
        if (!window.fdaiIsHrefDisabled(el.getAttribute("href"))) {
          el.removeAttribute("data-edition-hidden");
          return;
        }
        if (!isInformative(el) && isInSentence(el)) {
          const label = el.cloneNode(true);
          label.querySelectorAll("[aria-hidden='true']").forEach((n) => n.remove());
          el.replaceWith(label.textContent.trim());
          return;
        }
        if (!isInformative(el)) {
          el.setAttribute("data-edition-hidden", "");
          return;
        }
        el.removeAttribute("href");
        el.setAttribute("data-edition-unlinked", "");
        return;
      }
      const pid = PANEL_ATTRS.map((a) => el.getAttribute(a)).find(Boolean);
      if (pid && window.fdaiIsPanelDisabled(pid)) el.setAttribute("data-edition-hidden", "");
      else el.removeAttribute("data-edition-hidden");
    };
    const selector = `a[href],${CONTROL_SELECTOR}`;
    const sweep = (root) => {
      if (root.matches?.(selector)) gate(root);
      root.querySelectorAll?.(selector).forEach(gate);
    };
    sweep(document);
    new MutationObserver((records) => {
      records.forEach((rec) => {
        if (rec.type === "attributes") {
          if (rec.target.matches(selector)) gate(rec.target);
          return;
        }
        rec.addedNodes.forEach((n) => { if (n.nodeType === 1) sweep(n); });
      });
    }).observe(document.body, { subtree: true, childList: true, attributes: true, attributeFilter: ["href", ...PANEL_ATTRS] });
  }

  window.activatePanel = activatePanel;
  if (STENCIL_ACTIVE) {
    document.querySelectorAll(".panel-view[data-panel-id]").forEach((el) => {
      const pid = el.getAttribute("data-panel-id");
      if (pid && !isStencilPanelEnabled(pid)) el.hidden = true;
    });
    document.querySelectorAll("[data-tab], [data-panel], [data-target-panel]").forEach((el) => {
      const pid = el.getAttribute("data-tab") || el.getAttribute("data-panel") || el.getAttribute("data-target-panel");
      if (pid && !isStencilPanelEnabled(pid)) el.hidden = true;
    });
    wireEditionAvailability();
  }
  const initialPanel = panelFromLocation();
  if (initialPanel && isStencilPanelEnabled(initialPanel) && document.querySelector(`.panel-view[data-panel-id="${initialPanel}"]`)) {
    navigatePanel(initialPanel, true);
  } else {
    const first = Array.from(document.querySelectorAll(".panel-view[data-panel-id]"))
      .find((el) => isStencilPanelEnabled(el.getAttribute("data-panel-id")));
    if (first) navigatePanel(first.getAttribute("data-panel-id"), true);
  }
  fdaiEnhanceCodeBlocks(document);

  /* === FDAI Console v1 Global 112-Upgrade Suite (C100-007..016) === */
  (() => {
    const tUi = (ko, en) => (window.fdaiV1I18n && typeof window.fdaiV1I18n.t === "function" ? window.fdaiV1I18n.t(ko, en) : ko);

    // Fallback diagnostic ring buffer if shell loads before live.js
    if (typeof window.__fdaiReportDiag !== "function") {
      const ring = (window.__fdaiLastLiveErrors = window.__fdaiLastLiveErrors || []);
      window.__fdaiReportDiag = function (scope, err) {
        try {
          const msg = err && typeof err === "object" && err.message ? String(err.message) : String(err || "unknown");
          ring.push({ ts: new Date().toISOString(), scope: String(scope || "shell"), message: msg.slice(0, 240) });
          if (ring.length > 20) ring.shift();
        } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("shell", _e); }
      };
    }

    // C100-011: Record recent visited panels in sessionStorage (max 5)
    const recordRecentPanel = (pid) => {
      if (!pid || typeof pid !== "string") return;
      try {
        const key = "fdai_recent_panels_v1";
        const prev = JSON.parse(sessionStorage.getItem(key) || "[]");
        const next = [pid, ...(Array.isArray(prev) ? prev.filter((x) => x !== pid && typeof x === "string") : [])].slice(0, 5);
        sessionStorage.setItem(key, JSON.stringify(next));
      } catch (err) {
        window.__fdaiReportDiag("recent-panels", err);
      }
    };
    recordRecentPanel(panelFromLocation());
    window.addEventListener("fdai:panel-change", (ev) => {
      const pid = ev && ev.detail && ev.detail.panelId;
      if (pid) recordRecentPanel(pid);
    });

    // C100-016: Skip to main content accessibility link
    if (!document.getElementById("fdaiSkipMainLink")) {
      const mainEl = document.getElementById("fdaiMain");
      if (mainEl) {
        if (!mainEl.hasAttribute("tabindex")) mainEl.setAttribute("tabindex", "-1");
        const skip = document.createElement("a");
        skip.id = "fdaiSkipMainLink";
        skip.className = "fdai-skip-link";
        skip.href = "#fdaiMain";
        skip.textContent = tUi("본문으로 바로가기", "Skip to main content");
        document.body.insertBefore(skip, document.body.firstChild);
      }
    }

    // C100-015: Accessible global toast helper with duplicate debounce
    let lastToastMsg = "";
    let lastToastAt = 0;
    const origToast = typeof window.fdaiToast === "function" ? window.fdaiToast : null;
    window.fdaiToast = function fdaiAccessibleToast(msg) {
      const text = String(msg || "").trim();
      if (!text) return;
      const now = Date.now();
      if (text === lastToastMsg && (now - lastToastAt) < 800) return;
      lastToastMsg = text;
      lastToastAt = now;
      if (origToast) {
        origToast(text);
      } else {
        let el = document.getElementById("fdaiToast");
        if (!el) {
          el = document.createElement("div");
          el.id = "fdaiToast";
          el.className = "cs-toast";
          document.body.appendChild(el);
        }
        el.textContent = text;
        el.classList.add("show");
        window.setTimeout(() => el.classList.remove("show"), 3200);
      }
      const toastEl = document.getElementById("fdaiToast");
      if (toastEl) {
        toastEl.setAttribute("role", "status");
        toastEl.setAttribute("aria-live", "polite");
      }
    };

    // C100-013: FdaiUrlState.copyCanonicalLink() helper
    if (window.FdaiUrlState && typeof window.FdaiUrlState.copyCanonicalLink !== "function") {
      window.FdaiUrlState.copyCanonicalLink = async function copyCanonicalLink(extraPatch) {
        try {
          const url = new URL(location.href);
          if (extraPatch && typeof extraPatch === "object") {
            Object.entries(extraPatch).forEach(([k, v]) => {
              if (v === null || v === undefined || v === "") url.searchParams.delete(k);
              else url.searchParams.set(k, String(v));
            });
          }
          const finalUrl = url.toString();
          if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
            await navigator.clipboard.writeText(finalUrl);
          }
          window.fdaiToast(tUi("현재 화면 딥링크가 복사되었습니다.", "Deep link copied to clipboard."));
          return finalUrl;
        } catch (err) {
          window.__fdaiReportDiag("copy-link", err);
          return location.href;
        }
      };
    }

    // C100-014: Safe CSV Export utility with UTF-8 BOM & Formula Injection defense
    const sanitizeCsvCell = (raw) => {
      let s = String(raw == null ? "" : raw).replace(/\r?\n/g, " ").trim();
      if (/^[=+\-@\t\r]/.test(s)) s = "'" + s;
      if (/[",]/.test(s)) s = '"' + s.replace(/"/g, '""') + '"';
      return s;
    };
    window.fdaiExportTableCsv = function fdaiExportTableCsv(tableOrRows, filename) {
      try {
        const lines = [];
        if (Array.isArray(tableOrRows)) {
          tableOrRows.forEach((row) => {
            if (Array.isArray(row)) lines.push(row.map(sanitizeCsvCell).join(","));
          });
        } else {
          const tableEl = typeof tableOrRows === "string" ? document.querySelector(tableOrRows) : tableOrRows;
          if (!tableEl) return false;
          tableEl.querySelectorAll("tr").forEach((tr) => {
            if (tr.hidden || tr.style.display === "none") return;
            const cells = Array.from(tr.querySelectorAll("th, td"))
              .filter((c) => !c.hasAttribute("data-csv-skip"))
              .map((c) => sanitizeCsvCell(c.textContent || ""));
            if (cells.length) lines.push(cells.join(","));
          });
        }
        if (!lines.length) {
          window.fdaiToast(tUi("내보낼 데이터가 없습니다.", "No rows available to export."));
          return false;
        }
        const blob = new Blob(["\uFEFF" + lines.join("\r\n")], { type: "text/csv;charset=utf-8;" });
        const href = URL.createObjectURL(blob);
        const a = document.createElement("a");
        a.href = href;
        a.download = String(filename || "fdai-export.csv").replace(/[^a-zA-Z0-9._-]/g, "_");
        document.body.appendChild(a);
        a.click();
        a.remove();
        window.setTimeout(() => URL.revokeObjectURL(href), 2000);
        window.fdaiToast(tUi("CSV 파일을 내보냈습니다.", "CSV exported."));
        return true;
      } catch (err) {
        window.__fdaiReportDiag("csv-export", err);
        return false;
      }
    };

    // C100-009: Network offline/online resilience banner
    let connBanner = null;
    const ensureConnBanner = () => {
      if (connBanner) return connBanner;
      connBanner = document.createElement("div");
      connBanner.id = "fdaiConnBanner";
      connBanner.className = "fdai-conn-banner";
      connBanner.setAttribute("role", "status");
      connBanner.setAttribute("aria-live", "polite");
      connBanner.hidden = true;
      const left = document.createElement("div");
      left.className = "fdai-conn-banner-left";
      const dot = document.createElement("span");
      dot.className = "cs-dot";
      dot.setAttribute("aria-hidden", "true");
      const text = document.createElement("span");
      text.id = "fdaiConnBannerText";
      text.textContent = tUi("네트워크 연결이 일시적으로 끊겼습니다. 복구되면 자동으로 재연결됩니다.", "Network connection lost. Reconnecting automatically once restored.");
      left.append(dot, text);
      const retryBtn = document.createElement("button");
      retryBtn.type = "button";
      retryBtn.className = "cs-btn cs-btn-sm";
      retryBtn.textContent = tUi("지금 다시 연결", "Reconnect now");
      retryBtn.addEventListener("click", () => {
        window.dispatchEvent(new CustomEvent("fdai:visibility-sync", { detail: { reason: "manual-reconnect" } }));
        fetch("/healthz", { cache: "no-store" })
          .then((r) => {
            if (r.ok) {
              connBanner.hidden = true;
              window.fdaiToast(tUi("콘솔 서버에 다시 연결되었습니다.", "Reconnected to console server."));
            }
          })
          .catch((err) => window.__fdaiReportDiag("reconnect", err));
      });
      connBanner.append(left, retryBtn);
      const topbar = document.getElementById("fdaiTopbar");
      if (topbar && topbar.parentElement) {
        topbar.insertAdjacentElement("afterend", connBanner);
      } else {
        document.body.insertBefore(connBanner, document.body.firstChild);
      }
      return connBanner;
    };
    window.addEventListener("offline", () => {
      const b = ensureConnBanner();
      b.hidden = false;
    });
    window.addEventListener("online", () => {
      if (connBanner) connBanner.hidden = true;
      window.dispatchEvent(new CustomEvent("fdai:visibility-sync", { detail: { reason: "online" } }));
    });

    // C100-010: Tab visibility sleep/resume sync
    document.addEventListener("visibilitychange", () => {
      if (document.visibilityState === "visible") {
        window.dispatchEvent(new CustomEvent("fdai:visibility-sync", { detail: { reason: "tab-visible" } }));
      }
    });

    // C100-012: the shared drawer focus trap and trigger focus restoration live in one place:
    // FdaiDetailPanelKit.trapTabKey (document keydown) plus openDrawerFrom/closeDrawer. A second
    // observer here used to move the initial focus off the close button and re-focus a hidden one.

    // C100-007 & C100-008: Keyboard shortcuts modal (?) & Vim-style 2-key jump (g + o/p/a/v/e/s/l)
    let kbdBackdrop = null;
    let lastFocusBeforeKbd = null;
    const isTypingTarget = (el) => {
      if (!(el instanceof Element)) return false;
      const tag = el.tagName;
      if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return true;
      return Boolean(el.closest("[contenteditable='true']"));
    };
    const closeKbdModal = () => {
      if (!kbdBackdrop || kbdBackdrop.hidden) return;
      kbdBackdrop.hidden = true;
      if (lastFocusBeforeKbd && document.contains(lastFocusBeforeKbd)) {
        lastFocusBeforeKbd.focus();
      }
      lastFocusBeforeKbd = null;
    };
    const openKbdModal = () => {
      if (!kbdBackdrop) {
        kbdBackdrop = document.createElement("div");
        kbdBackdrop.id = "fdaiKbdBackdrop";
        kbdBackdrop.className = "fdai-kbd-backdrop";
        kbdBackdrop.hidden = true;
        const modal = document.createElement("div");
        modal.className = "fdai-kbd-modal";
        modal.setAttribute("role", "dialog");
        modal.setAttribute("aria-modal", "true");
        modal.setAttribute("aria-labelledby", "fdaiKbdTitle");
        const head = document.createElement("div");
        head.className = "fdai-kbd-head";
        const h3 = document.createElement("h3");
        h3.id = "fdaiKbdTitle";
        h3.textContent = tUi("키보드 단축키 가이드", "Keyboard Shortcuts");
        const closeBtn = document.createElement("button");
        closeBtn.type = "button";
        closeBtn.className = "cs-btn cs-btn-sm";
        closeBtn.textContent = tUi("닫기 (Esc)", "Close (Esc)");
        closeBtn.addEventListener("click", closeKbdModal);
        head.append(h3, closeBtn);
        const grid = document.createElement("div");
        grid.className = "fdai-kbd-grid";
        const shortcuts = [
          [tUi("통합 검색 (리소스 · 메뉴 · 액션)", "Unified Search (Resources · Menus · Actions)"), ["Ctrl", "K"]],
          [tUi("AI 채팅 열기/닫기", "Toggle AI Chat"), ["Ctrl", "J"]],
          [tUi("설정 열기", "Open Settings"), ["Ctrl", ","]],
          [tUi("단축키 가이드 열기/닫기", "Keyboard Shortcuts"), ["?"]],
          [tUi("전체 현황으로 이동", "Go to Overview"), ["g", "o"]],
          [tUi("운영으로 이동", "Go to Operations"), ["g", "p"]],
          [tUi("에이전트로 이동", "Go to Agents"), ["g", "a"]],
          [tUi("거버넌스로 이동", "Go to Governance"), ["g", "v"]],
          [tUi("감사 · 이력으로 이동", "Go to Evidence"), ["g", "e"]],
          [tUi("설정으로 이동", "Go to Settings"), ["g", "s"]],
          [tUi("실험실로 이동", "Go to Labs"), ["g", "l"]],
          [tUi("글로벌 진단 콘솔", "Runtime Diagnostics"), ["Ctrl", "Shift", "D"]],
          [tUi("통합 알림 센터", "Notification Center"), ["Ctrl", "Shift", "N"]],
          [tUi("현재 화면 핀 고정/해제", "Pin Current View"), ["Ctrl", "Shift", "P"]],
          [tUi("현재 화면 딥링크 복사", "Copy Deep Link"), ["Ctrl", "Shift", "C"]],
          [tUi("보기 밀도 전환", "Toggle View Density"), ["Ctrl", "Shift", "M"]],
          [tUi("운영자 빠른 메모장", "Operator Scratchpad"), ["Ctrl", "Shift", "S"]],
          [tUi("집중 · 프레젠테이션 모드", "Focus / Presentation Mode"), ["Ctrl", "Shift", "F"]],
          [tUi("교대근무 핸드오버 리포트", "Shift Handover Report"), ["Ctrl", "Shift", "H"]],
          [tUi("시간대 전환 (KST ↔ UTC)", "Toggle Timezone (KST/UTC)"), ["Ctrl", "Shift", "T"]],
          [tUi("온콜 워룸 상단 바", "On-Call War Room Bar"), ["Ctrl", "Shift", "W"]],
          [tUi("운영 체크리스트", "Runbook Checklist"), ["Ctrl", "Shift", "L"]],
          [tUi("열린 모달/드로어 닫기", "Close Modal / Drawer"), ["Esc"]],
        ];
        shortcuts.forEach(([label, keys]) => {
          const row = document.createElement("div");
          row.className = "fdai-kbd-row";
          const lbl = document.createElement("span");
          lbl.textContent = label;
          const kwrap = document.createElement("span");
          kwrap.className = "fdai-kbd-keys";
          keys.forEach((k) => {
            const kbd = document.createElement("kbd");
            kbd.className = "fdai-kbd-key";
            kbd.textContent = k;
            kwrap.appendChild(kbd);
          });
          row.append(lbl, kwrap);
          grid.appendChild(row);
        });
        modal.append(head, grid);
        kbdBackdrop.appendChild(modal);
        kbdBackdrop.addEventListener("click", (e) => {
          if (e.target === kbdBackdrop) closeKbdModal();
        });
        document.body.appendChild(kbdBackdrop);
      }
      if (!kbdBackdrop.hidden) {
        closeKbdModal();
        return;
      }
      lastFocusBeforeKbd = document.activeElement instanceof HTMLElement ? document.activeElement : null;
      kbdBackdrop.hidden = false;
      const closeEl = kbdBackdrop.querySelector("button");
      if (closeEl instanceof HTMLElement) closeEl.focus();
    };
    window.fdaiOpenShortcutsModal = openKbdModal;

    let gChordTimer = null;
    let gChordArmed = false;
    const G_DESTS = {
      o: "/overview/dashboard",
      p: "/operations/live",
      a: "/agents",
      v: "/governance/rules",
      e: "/evidence/audit",
      s: "/settings/general",
      l: "/labs",
    };
    document.addEventListener("keydown", (e) => {
      if (e.key === "Escape" && kbdBackdrop && !kbdBackdrop.hidden) {
        e.preventDefault();
        closeKbdModal();
        return;
      }
      if (e.ctrlKey || e.metaKey || e.altKey || isTypingTarget(e.target)) return;
      if (e.key === "?") {
        e.preventDefault();
        openKbdModal();
        return;
      }
      const low = String(e.key || "").toLowerCase();
      if (gChordArmed && G_DESTS[low]) {
        e.preventDefault();
        gChordArmed = false;
        if (gChordTimer) window.clearTimeout(gChordTimer);
        location.href = G_DESTS[low];
        return;
      }
      if (low === "g") {
        gChordArmed = true;
        if (gChordTimer) window.clearTimeout(gChordTimer);
        gChordTimer = window.setTimeout(() => { gChordArmed = false; }, 1000);
      } else {
        gChordArmed = false;
      }
    });

    /* === FDAI Console v1 Wave 2 Enterprise Suite (W2-001..016) === */
    // W2-005: Safe clipboard text copy with HTTP fallback
    window.fdaiCopyText = async function fdaiCopyText(text, label) {
      const clean = String(text == null ? "" : text);
      try {
        if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
          await navigator.clipboard.writeText(clean);
        } else {
          const ta = document.createElement("textarea");
          ta.value = clean;
          ta.setAttribute("readonly", "");
          ta.style.cssText = "position:fixed;left:-9999px;top:0";
          document.body.appendChild(ta);
          ta.select();
          document.execCommand("copy");
          ta.remove();
        }
        window.fdaiToast(
          label
            ? tUi(`${label} 복사 완료`, `${label} copied`)
            : tUi("클립보드에 복사되었습니다.", "Copied to clipboard.")
        );
        return true;
      } catch (err) {
        window.__fdaiReportDiag("copy-text", err);
        return false;
      }
    };

    // W2-006: Secret-redacted JSON copy utility
    const SECRET_KEY_RE = /(?:token|secret|password|passwd|authorization|api[_-]?key|bearer|cookie|credential|private[_-]?key|connection[_-]?string|dsn)/i;
    function redactForCopy(val, depth) {
      if (depth > 8 || val == null) return val;
      if (typeof val === "string") {
        return /^Bearer\s+[A-Za-z0-9._-]{12,}/i.test(val) ? "Bearer ***REDACTED***" : val;
      }
      if (Array.isArray(val)) return val.map((x) => redactForCopy(x, depth + 1));
      if (typeof val === "object") {
        const out = {};
        Object.keys(val).forEach((k) => {
          out[k] = SECRET_KEY_RE.test(k) ? "***REDACTED***" : redactForCopy(val[k], depth + 1);
        });
        return out;
      }
      return val;
    }
    window.fdaiCopyJson = function fdaiCopyJson(obj, label) {
      try {
        const safe = redactForCopy(obj, 0);
        return window.fdaiCopyText(JSON.stringify(safe, null, 2), label || "JSON");
      } catch (err) {
        window.__fdaiReportDiag("copy-json", err);
        return Promise.resolve(false);
      }
    };

    // W2-002: View density toggle (comfortable <-> compact) persisted in localStorage
    const DENSITY_KEY = "fdai_console_density_v1";
    const applyDensity = (mode) => {
      const m = mode === "compact" ? "compact" : "comfortable";
      const root = document.getElementById("fdaiShellRoot");
      if (root) root.setAttribute("data-density", m);
      document.documentElement.setAttribute("data-fdai-density", m);
      try { localStorage.setItem(DENSITY_KEY, m); } catch (err) { window.__fdaiReportDiag("density", err); }
      return m;
    };
    try {
      const savedDensity = localStorage.getItem(DENSITY_KEY);
      if (savedDensity === "compact") applyDensity("compact");
    } catch (err) {
      window.__fdaiReportDiag("density-init", err);
    }
    window.fdaiToggleDensity = function fdaiToggleDensity() {
      const cur = document.getElementById("fdaiShellRoot")?.getAttribute("data-density") || "comfortable";
      const next = applyDensity(cur === "compact" ? "comfortable" : "compact");
      window.fdaiToast(
        next === "compact"
          ? tUi("조밀(Compact) 보기 밀도로 전환되었습니다.", "Switched to Compact density.")
          : tUi("기본(Comfortable) 보기 밀도로 전환되었습니다.", "Switched to Comfortable density.")
      );
      return next;
    };

    // W2-007: Global pin bookmark toggle (max 8 in localStorage)
    window.fdaiTogglePinCurrentPanel = function fdaiTogglePinCurrentPanel() {
      const pid = panelFromLocation();
      if (!pid) return false;
      try {
        const key = "fdai_pinned_panels_v1";
        const prev = JSON.parse(localStorage.getItem(key) || "[]");
        const arr = Array.isArray(prev) ? prev.filter((x) => typeof x === "string") : [];
        const exists = arr.includes(pid);
        const next = exists ? arr.filter((x) => x !== pid) : [pid, ...arr].slice(0, 8);
        localStorage.setItem(key, JSON.stringify(next));
        window.fdaiToast(
          exists
            ? tUi("현재 화면 핀 고정을 해제했습니다.", "Unpinned current view.")
            : tUi("현재 화면을 커맨드 팔레트 상단에 고정했습니다.", "Pinned current view to Command Palette.")
        );
        return !exists;
      } catch (err) {
        window.__fdaiReportDiag("pin-toggle", err);
        return false;
      }
    };

    // W2-008: Relative time updater engine (30s tick + KST tooltip)
    function formatRelTimeKo(iso) {
      const ts = Date.parse(String(iso || ""));
      if (!Number.isFinite(ts)) return "";
      const diffSec = Math.max(0, Math.floor((Date.now() - ts) / 1000));
      if (diffSec < 45) return tUi("방금 전", "just now");
      const min = Math.floor(diffSec / 60);
      if (min < 60) return tUi(`${min}분 전`, `${min}m ago`);
      const hr = Math.floor(min / 60);
      if (hr < 24) return tUi(`${hr}시간 전`, `${hr}h ago`);
      const d = Math.floor(hr / 24);
      return tUi(`${d}일 전`, `${d}d ago`);
    }
    function refreshRelativeTimes() {
      document.querySelectorAll("[data-live-reltime]").forEach((el) => {
        const iso = el.getAttribute("data-live-reltime");
        const rel = formatRelTimeKo(iso);
        if (!rel) return;
        el.textContent = rel;
        if (!el.getAttribute("title") && iso) el.setAttribute("title", iso);
      });
    }
    refreshRelativeTimes();
    const relTimeIntervalId = window.setInterval(() => {
      if (document.visibilityState !== "hidden") {
        refreshRelativeTimes();
        if (window.fdaiRelTime && typeof window.fdaiRelTime.refresh === "function") {
          window.fdaiRelTime.refresh();
        }
      }
    }, 30000);
    window.addEventListener("pagehide", () => { try { window.clearInterval(relTimeIntervalId); } catch (_e) {} });
    window.fdaiRefreshRelativeTimes = refreshRelativeTimes;

    // W2-004, W2-009, W2-010: Global a11y/security DOM hygiene (aria-sort, target=_blank rel, button type, img fallback)
    function applyGlobalDomHygiene(root) {
      const scope = root || document;
      scope.querySelectorAll('a[target="_blank"]').forEach((a) => {
        const cur = String(a.getAttribute("rel") || "");
        if (!cur.includes("noopener")) {
          a.setAttribute("rel", (cur ? cur + " " : "") + "noopener noreferrer");
        }
      });
      scope.querySelectorAll("button:not([type])").forEach((b) => {
        if (!b.closest("form")) b.setAttribute("type", "button");
      });
      scope.querySelectorAll("select:not([aria-label])").forEach((s) => {
        s.setAttribute("aria-label", s.getAttribute("name") || "선택");
      });
      scope.querySelectorAll("svg:not([aria-hidden]):not([aria-label]):not([role])").forEach((svg) => {
        svg.setAttribute("aria-hidden", "true");
      });
      scope.querySelectorAll("table:not([aria-label]):not([aria-labelledby])").forEach((tbl) => {
        tbl.setAttribute("aria-label", "운영 데이터 표");
      });
      scope.querySelectorAll('input[type="search"]:not([maxlength]), input[type="text"]:not([maxlength])').forEach((inp) => {
        inp.setAttribute("maxlength", "200");
      });
      scope.querySelectorAll('input[type="search"]:not([autocomplete])').forEach((inp) => {
        inp.setAttribute("autocomplete", "off");
        inp.setAttribute("spellcheck", "false");
      });
      scope.querySelectorAll("img:not([decoding])").forEach((img) => {
        img.setAttribute("decoding", "async");
        if (!img.hasAttribute("loading")) img.setAttribute("loading", "lazy");
      });
      scope.querySelectorAll("button:not([aria-label]):not([aria-labelledby])").forEach((b) => {
        if (!(b.textContent || "").trim()) {
          b.setAttribute("aria-label", b.getAttribute("title") || b.getAttribute("data-tip") || "작업 버튼");
        }
      });
      scope.querySelectorAll("table[data-sortable] th[data-sort-key]").forEach((th) => {
        if (!th.hasAttribute("scope")) th.setAttribute("scope", "col");
        if (!th.hasAttribute("tabindex")) th.setAttribute("tabindex", "0");
        if (!th.hasAttribute("aria-sort")) th.setAttribute("aria-sort", "none");
        if (!th.dataset.fdaiSortKeyWired) {
          th.dataset.fdaiSortKeyWired = "1";
          th.addEventListener("keydown", (e) => {
            if (e.key === "Enter" || e.key === " ") {
              e.preventDefault();
              th.click();
            }
          });
        }
      });
    }
    applyGlobalDomHygiene(document);

    // W2-016: Global runtime error & unhandledrejection diagnostic boundary
    if (!window.__fdaiGlobalErrBoundaryWired) {
      window.__fdaiGlobalErrBoundaryWired = true;
      window.addEventListener("error", (ev) => {
        if (ev && ev.message) window.__fdaiReportDiag("window-error", ev.message);
      });
      window.addEventListener("unhandledrejection", (ev) => {
        window.__fdaiReportDiag("unhandled-rejection", ev && ev.reason ? ev.reason : "rejected");
      });
    }

    // W2-001: Global Diagnostics Console Modal (Ctrl+Shift+D, 100% DOM API)
    let diagBd = null;
    const closeDiagModal = () => {
      if (diagBd) diagBd.hidden = true;
    };
    const openDiagModal = async () => {
      if (!diagBd) {
        diagBd = document.createElement("div");
        diagBd.id = "fdaiDiagBackdrop";
        diagBd.className = "fdai-kbd-backdrop";
        diagBd.hidden = true;
        const modal = document.createElement("div");
        modal.className = "fdai-diag-modal";
        modal.setAttribute("role", "dialog");
        modal.setAttribute("aria-modal", "true");
        modal.setAttribute("aria-labelledby", "fdaiDiagTitle");
        const head = document.createElement("div");
        head.className = "fdai-kbd-head";
        const h3 = document.createElement("h3");
        h3.id = "fdaiDiagTitle";
        h3.textContent = tUi("글로벌 런타임 진단 콘솔", "Global Runtime Diagnostics");
        const actions = document.createElement("div");
        actions.className = "toolbar-inline";
        const copyBtn = document.createElement("button");
        copyBtn.type = "button";
        copyBtn.id = "fdaiDiagCopyBtn";
        copyBtn.className = "cs-btn cs-btn-sm";
        copyBtn.textContent = tUi("진단 JSON 복사", "Copy Diagnostics JSON");
        const closeBtn = document.createElement("button");
        closeBtn.type = "button";
        closeBtn.className = "cs-btn cs-btn-sm";
        closeBtn.textContent = tUi("닫기 (Esc)", "Close (Esc)");
        closeBtn.addEventListener("click", closeDiagModal);
        actions.append(copyBtn, closeBtn);
        head.append(h3, actions);
        const kpis = document.createElement("div");
        kpis.id = "fdaiDiagKpis";
        kpis.className = "fdai-diag-kpis";
        const pre = document.createElement("pre");
        pre.id = "fdaiDiagPre";
        pre.className = "fdai-diag-pre";
        modal.append(head, kpis, pre);
        diagBd.appendChild(modal);
        diagBd.addEventListener("click", (e) => { if (e.target === diagBd) closeDiagModal(); });
        document.body.appendChild(diagBd);
      }
      if (!diagBd.hidden) {
        closeDiagModal();
        return;
      }
      diagBd.hidden = false;
      let serverSnap = null;
      try {
        const r = await fetch("/api/v1/health/diagnostics", { headers: { Accept: "application/json" } });
        if (r.ok) serverSnap = await r.json();
      } catch (err) {
        window.__fdaiReportDiag("diag-fetch", err);
      }
      const perf = window.__fdaiPerfMetrics || { p50Ms: 0, maxMs: 0, slowCount: 0, samples: [] };
      const errs = Array.isArray(window.__fdaiLastLiveErrors) ? window.__fdaiLastLiveErrors : [];
      const payload = {
        captured_at: new Date().toISOString(),
        panel: panelFromLocation(),
        density: document.getElementById("fdaiShellRoot")?.getAttribute("data-density") || "comfortable",
        online: navigator.onLine,
        api_latency: { p50_ms: perf.p50Ms, max_ms: perf.maxMs, slow_over_3s: perf.slowCount, samples: perf.samples.length },
        server: serverSnap || { status: "unreachable" },
        recent_diagnostics: errs.slice(-10),
      };
      const kpisEl = document.getElementById("fdaiDiagKpis");
      if (kpisEl) {
        kpisEl.replaceChildren();
        const items = [
          [tUi("서버 상태", "Server"), serverSnap ? `OK (${serverSnap.uptime_seconds}s)` : tUi("미연결", "Offline")],
          [tUi("API p50 지연", "API p50"), `${perf.p50Ms}ms`],
          [tUi("최대 지연", "Max Latency"), `${perf.maxMs}ms`],
          [tUi("최근 진단 로그", "Diagnostics"), `${errs.length}건`],
        ];
        items.forEach(([lbl, val]) => {
          const box = document.createElement("div");
          box.className = "fdai-diag-kpi";
          const s = document.createElement("span");
          s.textContent = lbl;
          const st = document.createElement("strong");
          st.textContent = val;
          box.append(s, st);
          kpisEl.appendChild(box);
        });
      }
      const preEl = document.getElementById("fdaiDiagPre");
      if (preEl) preEl.textContent = JSON.stringify(payload, null, 2);
      const cpBtn = document.getElementById("fdaiDiagCopyBtn");
      if (cpBtn) cpBtn.onclick = () => window.fdaiCopyJson(payload, tUi("진단 리포트", "Diagnostics"));
    };
    window.fdaiOpenDiagnosticsModal = openDiagModal;
    document.addEventListener("keydown", (e) => {
      if (e.key === "Escape" && diagBd && !diagBd.hidden) {
        e.preventDefault();
        closeDiagModal();
      } else if ((e.ctrlKey || e.metaKey) && e.shiftKey && String(e.key || "").toLowerCase() === "d") {
        e.preventDefault();
        openDiagModal();
      } else if ((e.ctrlKey || e.metaKey) && e.shiftKey && String(e.key || "").toLowerCase() === "p") {
        e.preventDefault();
        window.fdaiTogglePinCurrentPanel();
      } else if ((e.ctrlKey || e.metaKey) && e.shiftKey && String(e.key || "").toLowerCase() === "m") {
        e.preventDefault();
        window.fdaiToggleDensity();
      } else if ((e.ctrlKey || e.metaKey) && e.shiftKey && String(e.key || "").toLowerCase() === "c" && !isTypingTarget(e.target)) {
        e.preventDefault();
        if (window.FdaiUrlState && typeof window.FdaiUrlState.copyCanonicalLink === "function") {
          window.FdaiUrlState.copyCanonicalLink();
        }
      }
    });

    /* === FDAI Console v1 Wave 3 Enterprise Suite (W3-001..008, W3-019) === */
    // W3-007: Session Activity Feed (max 30 items) & Modal
    const activityLog = [];
    window.__fdaiActivityLog = activityLog;
    window.fdaiPushActivity = function fdaiPushActivity(title, detail, href) {
      try {
        activityLog.unshift({
          ts: new Date().toISOString(),
          title: String(title || "활동"),
          detail: String(detail || ""),
          href: String(href || (location.pathname + location.search)),
        });
        if (activityLog.length > 30) activityLog.length = 30;
      } catch (err) {
        window.__fdaiReportDiag("activity-push", err);
      }
    };
    let actBd = null;
    window.fdaiOpenActivityModal = function fdaiOpenActivityModal() {
      if (!actBd) {
        actBd = document.createElement("div");
        actBd.id = "fdaiActivityBackdrop";
        actBd.className = "fdai-kbd-backdrop";
        actBd.hidden = true;
        const modal = document.createElement("div");
        modal.className = "fdai-diag-modal";
        modal.setAttribute("role", "dialog");
        modal.setAttribute("aria-modal", "true");
        modal.setAttribute("aria-labelledby", "fdaiActTitle");
        const head = document.createElement("div");
        head.className = "fdai-kbd-head";
        const h3 = document.createElement("h3");
        h3.id = "fdaiActTitle";
        h3.textContent = tUi("최근 세션 활동 로그", "Recent Session Activity");
        const closeBtn = document.createElement("button");
        closeBtn.type = "button";
        closeBtn.className = "cs-btn cs-btn-sm";
        closeBtn.textContent = tUi("닫기 (Esc)", "Close (Esc)");
        closeBtn.addEventListener("click", () => { actBd.hidden = true; });
        head.append(h3, closeBtn);
        const list = document.createElement("div");
        list.id = "fdaiActivityList";
        list.className = "fdai-activity-list";
        modal.append(head, list);
        actBd.appendChild(modal);
        actBd.addEventListener("click", (e) => { if (e.target === actBd) actBd.hidden = true; });
        document.body.appendChild(actBd);
      }
      if (!actBd.hidden) { actBd.hidden = true; return; }
      const listEl = document.getElementById("fdaiActivityList");
      if (listEl) {
        listEl.replaceChildren();
        if (!activityLog.length) {
          const empty = document.createElement("div");
          empty.className = "fdai-activity-meta";
          empty.textContent = tUi("아직 기록된 세션 활동이 없습니다.", "No session activity recorded yet.");
          listEl.appendChild(empty);
        } else {
          activityLog.forEach((it) => {
            const row = document.createElement("div");
            row.className = "fdai-activity-item";
            const left = document.createElement("div");
            const strong = document.createElement("strong");
            strong.textContent = it.title;
            left.appendChild(strong);
            if (it.detail) {
              const sub = document.createElement("div");
              sub.className = "fdai-activity-meta";
              sub.textContent = it.detail;
              left.appendChild(sub);
            }
            const right = document.createElement("span");
            right.className = "fdai-activity-meta";
            right.textContent = formatRelTimeKo(it.ts) || it.ts.slice(11, 19);
            row.append(left, right);
            listEl.appendChild(row);
          });
        }
      }
      actBd.hidden = false;
    };
    document.addEventListener("keydown", (e) => {
      if (e.key === "Escape" && actBd && !actBd.hidden) {
        e.preventDefault();
        actBd.hidden = true;
      }
    });

    // W3-001: Saved Views engine (localStorage max 16)
    const SAVED_VIEWS_KEY = "fdai_saved_views_v1";
    const readSavedViews = () => {
      try {
        const parsed = JSON.parse(localStorage.getItem(SAVED_VIEWS_KEY) || "[]");
        return Array.isArray(parsed) ? parsed.filter((x) => x && typeof x.id === "string" && typeof x.url === "string").slice(0, 16) : [];
      } catch (err) { window.__fdaiReportDiag("saved-views-read", err); return []; }
    };
    const writeSavedViews = (arr) => {
      try { localStorage.setItem(SAVED_VIEWS_KEY, JSON.stringify(arr.slice(0, 16))); } catch (err) { window.__fdaiReportDiag("saved-views-write", err); }
    };
    window.fdaiSavedViews = {
      list() { return readSavedViews(); },
      save(name, customUrl) {
        const cleanName = String(name || "").trim() || `${panelFromLocation() || "view"} (${new Date().toLocaleTimeString("ko-KR", { hour: "2-digit", minute: "2-digit" })})`;
        const url = String(customUrl || (location.pathname + location.search));
        const item = {
          id: "sv-" + Date.now().toString(36),
          name: cleanName.slice(0, 64),
          url,
          panel: panelFromLocation(),
          density: document.getElementById("fdaiShellRoot")?.getAttribute("data-density") || "comfortable",
          savedAt: new Date().toISOString(),
        };
        const next = [item, ...readSavedViews().filter((x) => x.name !== item.name)].slice(0, 16);
        writeSavedViews(next);
        window.fdaiPushActivity(tUi("보기 프리셋 저장", "Saved View"), `${item.name} (${url})`, url);
        window.fdaiToast(tUi(`보기 프리셋 '${item.name}' 저장됨`, `Saved view '${item.name}'`));
        return item;
      },
      promptSave() {
        const defaultName = `${document.getElementById("activePanelTitle")?.textContent?.trim() || panelFromLocation() || "화면"} 보기`;
        const entered = typeof window.prompt === "function" ? window.prompt(tUi("저장할 보기 프리셋 이름을 입력하세요:", "Enter a name for this saved view:"), defaultName) : defaultName;
        if (entered === null) return null;
        return this.save(entered || defaultName);
      },
      apply(id) {
        const target = readSavedViews().find((x) => x.id === id);
        if (!target) return false;
        const safeUrl = (typeof target.url === "string" && target.url.startsWith("/") && !/^\/[\t\r\n]*[\\/]/.test(target.url))
          ? target.url
          : "/overview/dashboard";
        if (target.density) applyDensity(target.density);
        window.fdaiPushActivity(tUi("보기 프리셋 적용", "Applied Saved View"), target.name, safeUrl);
        location.href = safeUrl;
        return true;
      },
      remove(id) {
        const next = readSavedViews().filter((x) => x.id !== id);
        writeSavedViews(next);
        return true;
      },
    };

    // W3-002: Table Column Visibility Picker (100% DOM API, localStorage persisted)
    window.fdaiAttachColumnPicker = function fdaiAttachColumnPicker(tableOrSel, storageKey, mountHost) {
      try {
        const tbl = typeof tableOrSel === "string" ? document.querySelector(tableOrSel) : tableOrSel;
        if (!tbl || tbl.dataset.fdaiColPickerAttached === "1") return null;
        const headers = Array.from(tbl.querySelectorAll("thead th"));
        if (headers.length < 2) return null;
        tbl.dataset.fdaiColPickerAttached = "1";
        const key = "fdai_colvis_" + String(storageKey || tbl.id || panelFromLocation() || "tbl").replace(/[^a-zA-Z0-9_-]/g, "_");
        let hiddenCols = new Set();
        try {
          const saved = JSON.parse(localStorage.getItem(key) || "[]");
          if (Array.isArray(saved)) hiddenCols = new Set(saved.map(Number).filter(Number.isFinite));
        } catch (err) { window.__fdaiReportDiag("col-picker-read", err); }
        const syncCols = () => {
          tbl.querySelectorAll("tr").forEach((tr) => {
            Array.from(tr.children).forEach((cell, idx) => {
              cell.style.display = hiddenCols.has(idx) ? "none" : "";
            });
          });
          try { localStorage.setItem(key, JSON.stringify(Array.from(hiddenCols))); } catch (err) { window.__fdaiReportDiag("col-picker-save", err); }
        };
        const wrap = document.createElement("span");
        wrap.className = "fdai-col-picker-wrap";
        const btn = document.createElement("button");
        btn.type = "button";
        btn.className = "cs-btn cs-btn-sm";
        btn.setAttribute("aria-expanded", "false");
        btn.textContent = tUi("컬럼 표시", "Columns");
        const pop = document.createElement("div");
        pop.className = "fdai-col-picker-pop";
        pop.hidden = true;
        headers.forEach((th, idx) => {
          const lbl = document.createElement("label");
          lbl.className = "fdai-col-picker-item";
          const cb = document.createElement("input");
          cb.type = "checkbox";
          cb.checked = !hiddenCols.has(idx);
          cb.addEventListener("change", () => {
            if (cb.checked) hiddenCols.delete(idx);
            else if (headers.length - hiddenCols.size > 1) hiddenCols.add(idx);
            else cb.checked = true;
            syncCols();
          });
          const span = document.createElement("span");
          span.textContent = (th.textContent || "").trim() || `Col ${idx + 1}`;
          lbl.append(cb, span);
          pop.appendChild(lbl);
        });
        btn.addEventListener("click", (e) => {
          e.stopPropagation();
          const open = pop.hidden;
          pop.hidden = !open;
          btn.setAttribute("aria-expanded", open ? "true" : "false");
        });
        document.addEventListener("click", (e) => {
          if (!pop.hidden && !wrap.contains(e.target)) {
            pop.hidden = true;
            btn.setAttribute("aria-expanded", "false");
          }
        });
        wrap.addEventListener("keydown", (e) => {
          if (e.key === "Escape" && !pop.hidden) {
            e.preventDefault();
            e.stopPropagation();
            pop.hidden = true;
            btn.setAttribute("aria-expanded", "false");
            btn.focus();
          }
        });
        wrap.append(btn, pop);
        wrap.setAttribute("data-col-picker-key", key);
        const host = mountHost || tbl.closest(".surface-card")?.querySelector(".toolbar-inline");
        if (host) {
          host.querySelectorAll(".fdai-col-picker-wrap").forEach((oldWrap) => {
            const oldKey = oldWrap.getAttribute("data-col-picker-key");
            if (!oldKey || oldKey === key) oldWrap.remove();
          });
          host.appendChild(wrap);
        }
        if (hiddenCols.size) syncCols();
        return { wrap, syncCols };
      } catch (err) {
        window.__fdaiReportDiag("col-picker", err);
        return null;
      }
    };

    // W3-003: Non-destructive DOM text highlighter (100% DocumentFragment, zero innerHTML)
    // Supports both (textString, query) -> DocumentFragment and (element, query) -> in-place TreeWalker highlight
    function buildHighlightFragment(rawText, q) {
      const frag = document.createDocumentFragment();
      const text = String(rawText == null ? "" : rawText);
      const toks = String(q || "").trim().split(/\s+/).filter(Boolean).map((t) => t.toLowerCase());
      if (!toks.length) {
        frag.appendChild(document.createTextNode(text));
        return frag;
      }
      const low = text.toLowerCase();
      const ranges = [];
      toks.forEach((tok) => {
        let p = 0;
        let hit = low.indexOf(tok, p);
        while (hit !== -1) {
          ranges.push([hit, hit + tok.length]);
          p = hit + tok.length;
          hit = low.indexOf(tok, p);
        }
      });
      if (!ranges.length) {
        frag.appendChild(document.createTextNode(text));
        return frag;
      }
      ranges.sort((a, b) => a[0] - b[0]);
      const merged = [ranges[0]];
      for (let i = 1; i < ranges.length; i += 1) {
        const prev = merged[merged.length - 1];
        if (ranges[i][0] <= prev[1]) prev[1] = Math.max(prev[1], ranges[i][1]);
        else merged.push(ranges[i]);
      }
      let cur = 0;
      merged.forEach(([st, en]) => {
        if (st > cur) frag.appendChild(document.createTextNode(text.slice(cur, st)));
        const mk = document.createElement("mark");
        mk.className = "fdai-hl";
        mk.textContent = text.slice(st, en);
        frag.appendChild(mk);
        cur = en;
      });
      if (cur < text.length) frag.appendChild(document.createTextNode(text.slice(cur)));
      return frag;
    }

    function unwrapHighlightMarks(root) {
      const marks = root.querySelectorAll("mark.fdai-hl");
      if (!marks.length) return;
      marks.forEach((mk) => {
        const parent = mk.parentNode;
        if (!parent) return;
        parent.replaceChild(document.createTextNode(mk.textContent || ""), mk);
      });
      if (typeof root.normalize === "function") root.normalize();
    }

    window.fdaiHighlightText = function fdaiHighlightText(el, query) {
      if (el == null) return;
      const q = String(query || "").trim();
      if (typeof el === "string") {
        return buildHighlightFragment(el, q);
      }
      if (!(el instanceof Node) || el.nodeType !== 1) return;
      unwrapHighlightMarks(el);
      if (!q) return;
      const qToks = q.split(/\s+/).filter(Boolean).map((t) => t.toLowerCase());
      if (!qToks.length) return;
      const walker = document.createTreeWalker(el, NodeFilter.SHOW_TEXT, {
        acceptNode(node) {
          const parent = node.parentElement;
          if (!parent) return NodeFilter.FILTER_REJECT;
          const tag = parent.tagName;
          if (tag === "SCRIPT" || tag === "STYLE" || tag === "TEXTAREA" || tag === "INPUT" || tag === "SELECT" || tag === "OPTION") {
            return NodeFilter.FILTER_REJECT;
          }
          if (parent.classList.contains("fdai-hl")) return NodeFilter.FILTER_REJECT;
          if (parent.closest("a.cs-btn, button.cs-btn")) return NodeFilter.FILTER_REJECT;
          const valLow = (node.nodeValue || "").toLowerCase();
          return qToks.some((tk) => valLow.includes(tk)) ? NodeFilter.FILTER_ACCEPT : NodeFilter.FILTER_SKIP;
        },
      });
      const hits = [];
      let cur = walker.nextNode();
      while (cur) {
        hits.push(cur);
        cur = walker.nextNode();
      }
      hits.forEach((textNode) => {
        const frag = buildHighlightFragment(textNode.nodeValue || "", q);
        if (textNode.parentNode) textNode.parentNode.replaceChild(frag, textNode);
      });
    };

    // W3-004: Global aria-busy helper
    window.fdaiSetBusy = function fdaiSetBusy(target, busy) {
      const el = typeof target === "string" ? document.querySelector(target) : target;
      if (!el) return;
      el.setAttribute("aria-busy", busy ? "true" : "false");
    };

    // W3-005: Global Unsaved Changes Guard
    const dirtyKeys = new Set();
    window.fdaiUnsavedGuard = {
      markDirty(key) { if (key) dirtyKeys.add(String(key)); },
      clear(key) { if (key) dirtyKeys.delete(String(key)); else dirtyKeys.clear(); },
      isDirty() { return dirtyKeys.size > 0; },
      keys() { return Array.from(dirtyKeys); },
    };
    window.addEventListener("beforeunload", (e) => {
      if (dirtyKeys.size > 0) {
        e.preventDefault();
        e.returnValue = "";
      }
    });

    // W3-006: Global Theme Controller (light | dark | system)
    const THEME_KEY = "fdai_console_theme_v1";
    function resolveEffectiveTheme(mode) {
      if (mode === "dark" || mode === "light") return mode;
      try {
        return window.matchMedia && window.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
      } catch (_e) { return "light"; }
    }
    window.fdaiSetTheme = function fdaiSetTheme(mode) {
      const m = (mode === "dark" || mode === "light" || mode === "system") ? mode : "light";
      const eff = resolveEffectiveTheme(m);
      document.documentElement.setAttribute("data-theme", eff);
      document.documentElement.setAttribute("data-theme-pref", m);
      try { localStorage.setItem(THEME_KEY, m); } catch (err) { window.__fdaiReportDiag("theme-save", err); }
      return eff;
    };
    window.fdaiToggleTheme = function fdaiToggleTheme() {
      const cur = document.documentElement.getAttribute("data-theme") || "light";
      const next = window.fdaiSetTheme(cur === "dark" ? "light" : "dark");
      window.fdaiPushActivity(tUi("테마 전환", "Theme switched"), next);
      window.fdaiToast(next === "dark" ? tUi("다크 모드로 전환되었습니다.", "Switched to Dark mode.") : tUi("라이트 모드로 전환되었습니다.", "Switched to Light mode."));
      return next;
    };
    try {
      const savedTheme = localStorage.getItem(THEME_KEY);
      if (savedTheme === "dark" || savedTheme === "light" || savedTheme === "system") {
        window.fdaiSetTheme(savedTheme);
      }
    } catch (err) {
      window.__fdaiReportDiag("theme-init", err);
    }

    // W3-008: Table Multi-Row Selection helper (with Shift range selection)
    window.fdaiTableSelection = function fdaiTableSelection(tableOrSel) {
      const tbl = typeof tableOrSel === "string" ? document.querySelector(tableOrSel) : tableOrSel;
      if (!tbl) return null;
      let lastIdx = -1;
      const boxes = () => Array.from(tbl.querySelectorAll('tbody input[type="checkbox"]'));
      tbl.addEventListener("click", (e) => {
        const cb = e.target;
        if (!(cb instanceof HTMLInputElement) || cb.type !== "checkbox" || !cb.closest("tbody")) return;
        const all = boxes();
        const curIdx = all.indexOf(cb);
        if (e.shiftKey && lastIdx !== -1 && curIdx !== -1) {
          const [lo, hi] = [Math.min(lastIdx, curIdx), Math.max(lastIdx, curIdx)];
          for (let i = lo; i <= hi; i += 1) all[i].checked = cb.checked;
        }
        lastIdx = curIdx;
      });
      return {
        selectedValues: () => boxes().filter((c) => c.checked).map((c) => c.value),
        clear: () => boxes().forEach((c) => { c.checked = false; }),
      };
    };

    // W3-019: Wrap fdaiExportTableCsv to log session activity automatically
    if (typeof window.fdaiExportTableCsv === "function" && !window.fdaiExportTableCsv.__w3Wrapped) {
      const origCsv = window.fdaiExportTableCsv;
      const wrappedCsv = function (tableOrRows, filename) {
        const ok = origCsv(tableOrRows, filename);
        if (ok) window.fdaiPushActivity(tUi("CSV 내보내기", "CSV Export"), String(filename || "fdai-export.csv"));
        return ok;
      };
      wrappedCsv.__w3Wrapped = true;
      window.fdaiExportTableCsv = wrappedCsv;
    }

    /* === FDAI Console v1 Wave 4 Enterprise Suite (W4-004..019) === */
    // W4-018: Common byte & duration formatters
    window.fdaiFormatBytes = function fdaiFormatBytes(bytes) {
      const n = Number(bytes);
      if (!Number.isFinite(n) || n < 0) return tUi("미측정", "Not measured");
      if (n < 1024) return `${Math.round(n)} B`;
      const units = ["KB", "MB", "GB", "TB"];
      let v = n / 1024;
      let u = 0;
      while (v >= 1024 && u < units.length - 1) { v /= 1024; u += 1; }
      return `${v >= 100 ? v.toFixed(0) : v.toFixed(1)} ${units[u]}`;
    };
    window.fdaiFormatDurationMs = function fdaiFormatDurationMs(ms) {
      const n = Number(ms);
      if (!Number.isFinite(n) || n < 0) return tUi("미측정", "Not measured");
      if (n < 1000) return `${Math.round(n)}ms`;
      if (n < 60000) return `${(n / 1000).toFixed(2)}s`;
      const m = Math.floor(n / 60000);
      const s = Math.round((n % 60000) / 1000);
      return `${m}m ${s}s`;
    };

    // W4-006: Global Font Scale Accessibility Controller (100% / 110% / 120%)
    const FONT_SCALE_KEY = "fdai_font_scale_v1";
    const FONT_SCALES = ["100", "110", "120"];
    const applyFontScale = (scale) => {
      const s = FONT_SCALES.includes(String(scale)) ? String(scale) : "100";
      if (s === "100") document.documentElement.removeAttribute("data-font-scale");
      else document.documentElement.setAttribute("data-font-scale", s);
      try { localStorage.setItem(FONT_SCALE_KEY, s); } catch (err) { window.__fdaiReportDiag("font-scale-save", err); }
      return s;
    };
    try {
      const savedFs = localStorage.getItem(FONT_SCALE_KEY);
      if (savedFs && FONT_SCALES.includes(savedFs)) applyFontScale(savedFs);
    } catch (err) { window.__fdaiReportDiag("font-scale-init", err); }
    window.fdaiFontScale = {
      get() { return document.documentElement.getAttribute("data-font-scale") || "100"; },
      set(val) {
        const next = applyFontScale(val);
        window.fdaiPushActivity(tUi("폰트 크기 변경", "Font scale changed"), `${next}%`);
        window.fdaiToast(tUi(`글꼴 크기가 ${next}%로 설정되었습니다.`, `Font scale set to ${next}%.`));
        return next;
      },
      cycle() {
        const cur = this.get();
        const idx = FONT_SCALES.indexOf(cur);
        return this.set(FONT_SCALES[(idx + 1) % FONT_SCALES.length]);
      },
    };

    // W4-005: Global Auto-Refresh Interval Controller (15s / 30s / 60s / paused)
    const REFRESH_KEY = "fdai_refresh_interval_v1";
    const REFRESH_MODES = ["30s", "15s", "60s", "paused"];
    window.fdaiRefreshControl = {
      get() {
        try {
          const v = localStorage.getItem(REFRESH_KEY);
          return REFRESH_MODES.includes(v) ? v : "30s";
        } catch (err) { window.__fdaiReportDiag("refresh-read", err); return "30s"; }
      },
      getMs() {
        const m = this.get();
        if (m === "15s") return 15000;
        if (m === "30s") return 30000;
        if (m === "60s") return 60000;
        return 0;
      },
      set(mode) {
        const next = REFRESH_MODES.includes(String(mode)) ? String(mode) : "30s";
        try { localStorage.setItem(REFRESH_KEY, next); } catch (err) { window.__fdaiReportDiag("refresh-save", err); }
        window.dispatchEvent(new CustomEvent("fdai:refresh-interval-change", { detail: { mode: next, ms: this.getMs() } }));
        window.fdaiPushActivity(tUi("새로고침 주기 변경", "Refresh interval changed"), next);
        window.fdaiToast(
          next === "paused"
            ? tUi("자동 새로고침이 일시정지되었습니다.", "Auto-refresh paused.")
            : tUi(`자동 새로고침 주기가 ${next}로 설정되었습니다.`, `Auto-refresh interval set to ${next}.`)
        );
        return next;
      },
      cycle() {
        const cur = this.get();
        const idx = REFRESH_MODES.indexOf(cur);
        return this.set(REFRESH_MODES[(idx + 1) % REFRESH_MODES.length]);
      },
    };

    // W4-007 & W4-015 & W5-008: Secret-Redacted JSONL Export utility (defensive argument-order normalization)
    window.fdaiExportJsonl = function fdaiExportJsonl(rowsOrTable, filename) {
      try {
        if (typeof rowsOrTable === "string" && Array.isArray(filename)) {
          const tmp = rowsOrTable;
          rowsOrTable = filename;
          filename = tmp;
        }
        let records = [];
        if (Array.isArray(rowsOrTable)) {
          records = rowsOrTable.map((r) => redactForCopy(r, 0));
        } else {
          const tbl = typeof rowsOrTable === "string" ? document.querySelector(rowsOrTable) : rowsOrTable;
          if (tbl) {
            const headers = Array.from(tbl.querySelectorAll("thead th")).map((th, i) => (th.textContent || "").trim() || `col_${i + 1}`);
            tbl.querySelectorAll("tbody tr").forEach((tr) => {
              if (tr.hidden || tr.style.display === "none") return;
              const cells = Array.from(tr.querySelectorAll("td"));
              if (!cells.length) return;
              const obj = {};
              cells.forEach((td, i) => { obj[headers[i] || `col_${i + 1}`] = (td.textContent || "").trim(); });
              records.push(redactForCopy(obj, 0));
            });
          }
        }
        if (!records.length) {
          window.fdaiToast(tUi("내보낼 JSONL 항목이 없습니다.", "No items available to export as JSONL."));
          return false;
        }
        const text = records.map((r) => JSON.stringify(r)).join("\n") + "\n";
        const blob = new Blob([text], { type: "application/x-ndjson;charset=utf-8;" });
        const href = URL.createObjectURL(blob);
        const a = document.createElement("a");
        a.href = href;
        const safeName = String(filename || `${panelFromLocation() || "fdai"}-export.jsonl`).replace(/[^a-zA-Z0-9._-]/g, "_");
        a.download = safeName.endsWith(".jsonl") ? safeName : `${safeName}.jsonl`;
        document.body.appendChild(a);
        a.click();
        a.remove();
        window.setTimeout(() => URL.revokeObjectURL(href), 2000);
        window.fdaiPushActivity(tUi("JSONL 내보내기", "JSONL Export"), `${safeName} (${records.length}건)`);
        window.fdaiToast(tUi(`JSONL 파일(${records.length}건)을 내보냈습니다.`, `Exported ${records.length} rows to JSONL.`));
        return true;
      } catch (err) {
        window.__fdaiReportDiag("jsonl-export", err);
        return false;
      }
    };

    // Shared Metadata Summary Strip & Provenance Popover (.cs-meta-strip)
    window.fdaiFormatRevisionDate = function fdaiFormatRevisionDate(rawRev) {
      const s = String(rawRev || "").trim();
      if (!s) return "";
      const liveDate = s.match(/live\((\d{4}-\d{2}-\d{2})\)/i);
      if (liveDate) return liveDate[1];
      const isoDates = s.match(/\d{4}-\d{2}-\d{2}/g);
      if (isoDates && isoDates.length) return isoDates[isoDates.length - 1];
      const ym = s.match(/\b(\d{4}-\d{2})\b/);
      if (ym) return ym[1];
      return s.length > 24 ? `${s.slice(0, 22)}…` : s;
    };

    if (!document.documentElement.dataset.fdaiMetaStripEvents) {
      document.documentElement.dataset.fdaiMetaStripEvents = "1";
      document.addEventListener("click", (ev) => {
        const target = ev.target;
        document.querySelectorAll("details.cs-meta-details[open]").forEach((det) => {
          if (!(target instanceof Node) || !det.contains(target)) det.open = false;
        });
      });
      document.addEventListener("keydown", (ev) => {
        if (ev.key !== "Escape") return;
        document.querySelectorAll("details.cs-meta-details[open]").forEach((det) => { det.open = false; });
      });
    }

    window.fdaiRenderMetaStrip = function fdaiRenderMetaStrip(hostEl, cfg) {
      if (!hostEl) return null;
      const opt = cfg && typeof cfg === "object" ? cfg : {};
      hostEl.textContent = "";
      const strip = document.createElement("div");
      strip.className = `cs-meta-strip${opt.compact ? " is-compact" : ""}`;
      if (opt.ariaLabel) strip.setAttribute("aria-label", String(opt.ariaLabel));
      if (opt.lead) {
        const leadEl = document.createElement("span");
        leadEl.className = "cs-meta-lead";
        leadEl.textContent = String(opt.lead);
        strip.appendChild(leadEl);
      }
      const items = Array.isArray(opt.items) ? opt.items : [];
      items.forEach((it) => {
        if (!it || (!it.label && !it.value)) return;
        const isLink = Boolean(it.href);
        const isBtn = !isLink && typeof it.onClick === "function";
        const el = document.createElement(isLink ? "a" : (isBtn ? "button" : "span"));
        if (isBtn) el.type = "button";
        if (isLink) {
          el.href = String(it.href);
          el.setAttribute("data-action-surface", "navigate");
        }
        el.className = `cs-meta-item${it.tone ? ` tone-${it.tone}` : ""}`;
        if (it.title) el.setAttribute("data-ut-tip", String(it.title));
        if (it.dot) {
          const dot = document.createElement("span");
          dot.className = "cs-dot";
          dot.setAttribute("aria-hidden", "true");
          el.appendChild(dot);
        }
        if (it.label) {
          const k = document.createElement("span");
          k.className = "cs-meta-item-k";
          k.textContent = String(it.label);
          el.appendChild(k);
        }
        if (it.value !== undefined && it.value !== null && String(it.value) !== "") {
          const v = document.createElement("span");
          v.className = `cs-meta-item-v${it.mono ? " is-mono" : ""}`;
          v.textContent = String(it.value);
          el.appendChild(v);
        }
        if (isBtn) el.addEventListener("click", it.onClick);
        strip.appendChild(el);
      });
      const detailRows = Array.isArray(opt.details)
        ? opt.details.filter((row) => Array.isArray(row) && row.length >= 2 && row[1] !== undefined && row[1] !== null && String(row[1]).trim() !== "")
        : [];
      if (detailRows.length) {
        const det = document.createElement("details");
        det.className = "cs-meta-details";
        const sum = document.createElement("summary");
        sum.textContent = `${opt.detailsLabel || tUi("세부 출처", "Source details")} ▾`;
        det.appendChild(sum);
        const pop = document.createElement("div");
        pop.className = "cs-meta-popover";
        pop.setAttribute("role", "region");
        pop.setAttribute("aria-label", opt.detailsTitle || tUi("데이터 출처 · 버전 상세", "Data Source & Version Details"));
        const pTitle = document.createElement("div");
        pTitle.className = "cs-meta-popover-title";
        pTitle.textContent = opt.detailsTitle || tUi("데이터 출처 · 버전 상세", "Data Source & Version Details");
        pop.appendChild(pTitle);
        const dl = document.createElement("dl");
        dl.className = "cs-meta-kv";
        detailRows.forEach((row) => {
          const dt = document.createElement("dt");
          dt.textContent = String(row[0]);
          const dd = document.createElement("dd");
          if (row[2] === true) dd.className = "is-mono";
          dd.textContent = String(row[1]);
          dl.append(dt, dd);
        });
        pop.appendChild(dl);
        det.appendChild(pop);
        strip.appendChild(det);
      }
      hostEl.appendChild(strip);
      return strip;
    };

    const fastScrollCancelMap = typeof WeakMap === "function" ? new WeakMap() : null;

    function resolveFastScrollContainer(el) {
      let cur = el && el.parentElement;
      while (cur && cur !== document.body && cur !== document.documentElement) {
        const st = window.getComputedStyle(cur);
        const oy = st ? st.overflowY : "";
        if ((oy === "auto" || oy === "scroll" || oy === "overlay") && cur.scrollHeight > cur.clientHeight + 2) {
          return cur;
        }
        cur = cur.parentElement;
      }
      return document.scrollingElement || document.documentElement;
    }

    window.fdaiFastScrollTo = function fdaiFastScrollTo(target, opts) {
      if (!target) return;
      const opt = opts && typeof opts === "object" ? opts : {};
      const isDirectTop = typeof opt.top === "number" && Number.isFinite(opt.top);
      const container = isDirectTop ? target : resolveFastScrollContainer(target);
      if (!container) return;

      const isRootScroller =
        container === document.scrollingElement ||
        container === document.documentElement ||
        container === document.body;
      const curTop = isRootScroller
        ? (window.scrollY || container.scrollTop || 0)
        : (container.scrollTop || 0);
      const maxTop = Math.max(0, (container.scrollHeight || 0) - (container.clientHeight || window.innerHeight || 0));

      let targetTop;
      if (isDirectTop) {
        targetTop = Math.max(0, Math.min(maxTop, opt.top));
      } else {
        const elRect = target.getBoundingClientRect();
        const cRect = isRootScroller
          ? { top: 0, bottom: window.innerHeight || document.documentElement.clientHeight || 0 }
          : container.getBoundingClientRect();
        let offsetTop = typeof opt.offsetTop === "number" && Number.isFinite(opt.offsetTop)
          ? opt.offsetTop
          : ((parseFloat(window.getComputedStyle(target).scrollMarginTop) || 0) + 10);
        if (opt.offsetTop == null) {
          const panel = typeof target.closest === "function" ? target.closest(".panel-view") : null;
          const stickyNav = panel ? panel.querySelector(".gov-rules-nav-bar") : null;
          if (stickyNav && container.contains(stickyNav)) {
            const navStyle = window.getComputedStyle(stickyNav);
            if (navStyle && navStyle.position === "sticky") {
              offsetTop += Math.ceil(stickyNav.getBoundingClientRect().height || 0);
            }
          }
        }
        const viewTop = cRect.top + offsetTop;
        const block = opt.block === "start" ? "start" : "nearest";
        if (block === "nearest") {
          if (elRect.top >= viewTop && elRect.bottom <= cRect.bottom) return;
          if (elRect.top < viewTop) {
            targetTop = curTop + (elRect.top - viewTop);
          } else {
            targetTop = curTop + (elRect.bottom - cRect.bottom);
          }
        } else {
          targetTop = curTop + (elRect.top - viewTop);
        }
        targetTop = Math.max(0, Math.min(maxTop, Math.round(targetTop)));
      }

      const delta = targetTop - curTop;
      const dist = Math.abs(delta);
      if (dist < 2) return;

      const prevCancel = fastScrollCancelMap ? fastScrollCancelMap.get(container) : null;
      if (typeof prevCancel === "function") prevCancel();

      const applyTop = (y) => {
        if (isRootScroller) {
          window.scrollTo({ top: y, behavior: "auto" });
        } else {
          container.scrollTop = y;
        }
      };

      const reduced = Boolean(
        window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches
      );
      if (reduced || typeof window.requestAnimationFrame !== "function") {
        applyTop(targetTop);
        return;
      }

      const durationMs =
        typeof opt.durationMs === "number" && Number.isFinite(opt.durationMs) && opt.durationMs > 0
          ? opt.durationMs
          : Math.max(110, Math.min(230, Math.round(110 + dist * 0.045)));
      let startTime = 0;
      let rafId = 0;
      let stopped = false;

      const onUserInterrupt = (ev) => {
        if (ev && ev.type === "keydown") {
          const k = ev.key;
          if (k !== "ArrowUp" && k !== "ArrowDown" && k !== "PageUp" && k !== "PageDown" && k !== "Home" && k !== "End" && k !== " ") {
            return;
          }
        }
        cleanup();
      };

      const cleanup = () => {
        if (stopped) return;
        stopped = true;
        if (rafId) window.cancelAnimationFrame(rafId);
        window.removeEventListener("wheel", onUserInterrupt, { passive: true });
        window.removeEventListener("touchstart", onUserInterrupt, { passive: true });
        window.removeEventListener("keydown", onUserInterrupt);
        if (fastScrollCancelMap && fastScrollCancelMap.get(container) === cleanup) {
          fastScrollCancelMap.delete(container);
        }
      };

      if (fastScrollCancelMap) fastScrollCancelMap.set(container, cleanup);
      window.addEventListener("wheel", onUserInterrupt, { passive: true });
      window.addEventListener("touchstart", onUserInterrupt, { passive: true });
      window.addEventListener("keydown", onUserInterrupt);

      const step = (now) => {
        if (stopped) return;
        const ts = typeof now === "number" ? now : Date.now();
        if (!startTime) startTime = ts;
        const t = Math.min(1, Math.max(0, (ts - startTime) / durationMs));
        const eased = 1 - Math.pow(1 - t, 3);
        applyTop(curTop + delta * eased);
        if (t < 1) {
          rafId = window.requestAnimationFrame(step);
        } else {
          cleanup();
        }
      };
      rafId = window.requestAnimationFrame(step);
    };

    function buildTablePagerTokens(currentPage, totalPages) {
      if (totalPages <= 7) {
        const all = [];
        for (let i = 1; i <= totalPages; i += 1) all.push(i);
        return all;
      }
      if (currentPage <= 4) {
        return [1, 2, 3, 4, 5, "…", totalPages];
      }
      if (currentPage >= totalPages - 3) {
        return [1, "…", totalPages - 4, totalPages - 3, totalPages - 2, totalPages - 1, totalPages];
      }
      return [1, "…", currentPage - 1, currentPage, currentPage + 1, "…", totalPages];
    }

    function ensureTablePagerKeyboardListener() {
      if (window.__fdaiTablePagerKbdWired) return;
      window.__fdaiTablePagerKbdWired = true;
      document.addEventListener("keydown", (ev) => {
        if (!ev.altKey || ev.ctrlKey || ev.metaKey || ev.shiftKey) return;
        if (ev.key !== "ArrowLeft" && ev.key !== "ArrowRight") return;
        const active = document.activeElement;
        if (active && (active.tagName === "INPUT" || active.tagName === "TEXTAREA" || active.tagName === "SELECT" || active.isContentEditable)) {
          return;
        }
        const candidates = Array.from(document.querySelectorAll('.cs-table-pager[data-pager-kbd="1"]'));
        const host = candidates.find((el) => !el.hidden && el.offsetParent !== null && el.getAttribute("aria-busy") !== "true");
        if (!host || typeof host.__fdaiPagerStep !== "function") return;
        const delta = ev.key === "ArrowLeft" ? -1 : 1;
        if (host.__fdaiPagerStep(delta)) {
          ev.preventDefault();
        }
      });
    }

    window.fdaiRenderTablePager = function fdaiRenderTablePager(hostEl, cfg) {
      if (!hostEl) return null;
      const opt = cfg && typeof cfg === "object" ? cfg : {};
      const total = Math.max(0, Number(opt.total || 0));
      const pageSize = Math.max(1, Number(opt.pageSize || 25));
      const totalPages = total > 0 ? Math.max(1, Math.ceil(total / pageSize)) : 1;
      const currentPage = total > 0 ? Math.max(1, Math.min(totalPages, Math.floor(Number(opt.page || 1)))) : 1;
      const pageSizes = Array.isArray(opt.pageSizes) && opt.pageSizes.length > 1
        ? opt.pageSizes.map((n) => Math.max(1, Number(n))).filter((n, idx, arr) => Number.isFinite(n) && arr.indexOf(n) === idx)
        : null;
      const loading = Boolean(opt.loading);
      const onPageChange = typeof opt.onPageChange === "function" ? opt.onPageChange : null;
      const onPageSizeChange = typeof opt.onPageSizeChange === "function" ? opt.onPageSizeChange : null;
      const minSelectableSize = pageSizes ? Math.min.apply(null, pageSizes) : pageSize;

      hostEl.classList.add("cs-table-pager");
      hostEl.classList.toggle("is-sticky", Boolean(opt.sticky));
      hostEl.setAttribute("role", "navigation");
      hostEl.setAttribute("aria-label", String(opt.ariaLabel || tUi("테이블 페이지 이동", "Table pagination")));
      hostEl.setAttribute("aria-busy", loading ? "true" : "false");

      if (opt.hideWhenSinglePage && total <= minSelectableSize && totalPages <= 1) {
        hostEl.textContent = "";
        hostEl.hidden = true;
        hostEl.removeAttribute("data-pager-kbd");
        hostEl.__fdaiPagerStep = null;
        return hostEl;
      }

      hostEl.hidden = false;
      hostEl.textContent = "";

      const fmtN = (n) => Number(n || 0).toLocaleString(document.documentElement.lang === "en" ? "en-US" : "ko-KR");
      const unitKo = opt.itemUnit != null ? String(opt.itemUnit) : tUi("건", " items");
      const startIdx = total > 0 ? ((currentPage - 1) * pageSize) + 1 : 0;
      const endIdx = total > 0 ? Math.min(total, currentPage * pageSize) : 0;

      const meta = document.createElement("div");
      meta.className = "cs-table-pager-meta";

      const summary = document.createElement("span");
      summary.className = "cs-table-pager-summary";
      summary.setAttribute("aria-live", "polite");
      if (total > 0) {
        const prefix = document.createTextNode(tUi("표시 ", "Showing "));
        const rangeStrong = document.createElement("strong");
        rangeStrong.textContent = `${fmtN(startIdx)}–${fmtN(endIdx)}`;
        const mid = document.createTextNode(` / ${tUi("전체 ", "of ")}${fmtN(total)}${unitKo}`);
        summary.append(prefix, rangeStrong, mid);
        if (opt.contextLabel) {
          summary.appendChild(document.createTextNode(` (${String(opt.contextLabel)})`));
        }
      } else {
        summary.textContent = tUi(`표시 0 / 전체 0${unitKo}`, `Showing 0 / 0${unitKo}`);
      }
      meta.appendChild(summary);

      if (pageSizes && onPageSizeChange) {
        const sizeWrap = document.createElement("label");
        sizeWrap.className = "cs-table-pager-size";
        const sel = document.createElement("select");
        sel.setAttribute("aria-label", tUi("페이지당 표시 건수", "Items per page"));
        sel.disabled = loading;
        const sizesWithCur = pageSizes.includes(pageSize) ? pageSizes : [...pageSizes, pageSize].sort((a, b) => a - b);
        sizesWithCur.forEach((sz) => {
          const o = document.createElement("option");
          o.value = String(sz);
          o.textContent = `${sz}${tUi("건씩", " / page")}`;
          if (sz === pageSize) o.selected = true;
          sel.appendChild(o);
        });
        sel.addEventListener("change", () => {
          const nextSz = Number(sel.value);
          if (Number.isFinite(nextSz) && nextSz > 0 && nextSz !== pageSize) {
            onPageSizeChange(nextSz);
          }
        });
        sizeWrap.appendChild(sel);
        meta.appendChild(sizeWrap);
      }

      hostEl.appendChild(meta);

      const controls = document.createElement("div");
      controls.className = "cs-table-pager-controls";

      const goTo = (targetPage) => {
        if (!onPageChange || loading) return;
        const clamped = Math.max(1, Math.min(totalPages, Math.floor(Number(targetPage) || 1)));
        if (clamped === currentPage) return;
        onPageChange(clamped);
        if (opt.scrollTarget && typeof window.fdaiFastScrollTo === "function") {
          window.requestAnimationFrame(() => {
            const resolved =
              typeof opt.scrollTarget === "function"
                ? opt.scrollTarget()
                : typeof opt.scrollTarget === "string"
                  ? document.querySelector(opt.scrollTarget)
                  : opt.scrollTarget;
            if (resolved) {
              window.fdaiFastScrollTo(resolved, { block: opt.scrollBlock || "nearest" });
            }
          });
        }
      };

      const mkBtn = (label, ariaLabel, target, disabled, isActive) => {
        const b = document.createElement("button");
        b.type = "button";
        b.className = `cs-pager-btn${isActive ? " is-active" : ""}`;
        b.setAttribute("data-action-surface", "none");
        b.textContent = label;
        if (ariaLabel) b.setAttribute("aria-label", ariaLabel);
        if (isActive) b.setAttribute("aria-current", "page");
        b.disabled = Boolean(disabled || loading || !onPageChange);
        if (!b.disabled && target != null) {
          b.addEventListener("click", () => goTo(target));
        }
        return b;
      };

      if (totalPages > 5) {
        controls.appendChild(mkBtn("«", tUi("첫 페이지", "First page"), 1, currentPage <= 1, false));
      }
      controls.appendChild(mkBtn("‹", tUi("이전 페이지", "Previous page"), currentPage - 1, currentPage <= 1, false));

      const tokens = buildTablePagerTokens(currentPage, totalPages);
      tokens.forEach((tok) => {
        if (tok === "…") {
          const sp = document.createElement("span");
          sp.className = "cs-pager-ellipsis";
          sp.setAttribute("aria-hidden", "true");
          sp.textContent = "…";
          controls.appendChild(sp);
        } else {
          controls.appendChild(
            mkBtn(
              String(tok),
              tUi(`${tok}페이지로 이동`, `Go to page ${tok}`),
              tok,
              false,
              tok === currentPage
            )
          );
        }
      });

      controls.appendChild(mkBtn("›", tUi("다음 페이지", "Next page"), currentPage + 1, currentPage >= totalPages, false));
      if (totalPages > 5) {
        controls.appendChild(mkBtn("»", tUi("마지막 페이지", "Last page"), totalPages, currentPage >= totalPages, false));
      }

      const showJump = opt.showJump !== undefined ? Boolean(opt.showJump) : totalPages >= 6;
      if (showJump && onPageChange) {
        const jumpWrap = document.createElement("form");
        jumpWrap.className = "cs-pager-jump";
        jumpWrap.setAttribute("aria-label", tUi("페이지 직접 이동", "Jump to page"));
        const inp = document.createElement("input");
        inp.type = "number";
        inp.className = "cs-pager-jump-input";
        inp.min = "1";
        inp.max = String(totalPages);
        inp.step = "1";
        inp.value = String(currentPage);
        inp.disabled = loading;
        inp.setAttribute("aria-label", tUi(`페이지 번호 입력 (1~${fmtN(totalPages)})`, `Enter page number (1 to ${fmtN(totalPages)})`));
        const totalSpan = document.createElement("span");
        totalSpan.className = "cs-pager-jump-total";
        totalSpan.textContent = `/ ${fmtN(totalPages)}`;
        const submitJump = (ev) => {
          if (ev) ev.preventDefault();
          const parsed = Math.floor(Number(inp.value));
          if (!Number.isFinite(parsed)) {
            inp.value = String(currentPage);
            return;
          }
          const clamped = Math.max(1, Math.min(totalPages, parsed));
          inp.value = String(clamped);
          if (clamped !== currentPage) goTo(clamped);
        };
        jumpWrap.addEventListener("submit", submitJump);
        const goBtn = document.createElement("button");
        goBtn.type = "submit";
        goBtn.className = "cs-pager-btn";
        goBtn.setAttribute("data-action-surface", "none");
        goBtn.textContent = tUi("이동", "Go");
        goBtn.disabled = loading;
        jumpWrap.append(inp, totalSpan, goBtn);
        controls.appendChild(jumpWrap);
      }

      hostEl.appendChild(controls);

      if (opt.keyboardNav !== false && onPageChange && totalPages > 1) {
        ensureTablePagerKeyboardListener();
        hostEl.setAttribute("data-pager-kbd", "1");
        hostEl.__fdaiPagerStep = (delta) => {
          const next = currentPage + delta;
          if (next < 1 || next > totalPages) return false;
          goTo(next);
          return true;
        };
      } else {
        hostEl.removeAttribute("data-pager-kbd");
        hostEl.__fdaiPagerStep = null;
      }

      return hostEl;
    };

    // W4-008: Executive Brief Markdown Export for current view
    window.fdaiExportExecutiveBrief = function fdaiExportExecutiveBrief() {
      try {
        const title = (document.getElementById("activePanelTitle")?.textContent || document.title || "FDAI Console").trim();
        const sub = (document.getElementById("activePanelSubtitle")?.textContent || "").trim();
        const activePanel = document.querySelector(".panel-view:not([hidden])") || document.getElementById("fdaiMain");
        const lines = [
          `# ${title} — Executive Operations Brief`,
          "",
          `- **Captured At**: ${new Date().toISOString()}`,
          `- **Canonical Path**: \`${location.pathname}${location.search}\``,
          sub ? `- **Summary**: ${sub}` : "",
          "",
