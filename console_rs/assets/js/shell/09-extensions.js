// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

          "## Key Signals & KPIs",
        ].filter((l) => l !== "");
        const kpis = activePanel ? Array.from(activePanel.querySelectorAll(".kpi-card, .sl-venue-item, .insp-kv")).slice(0, 12) : [];
        if (kpis.length) {
          kpis.forEach((k) => {
            const txt = (k.textContent || "").replace(/\s+/g, " ").trim();
            if (txt) lines.push(`- ${txt}`);
          });
        } else {
          lines.push("- (No summary KPI cards visible in current panel)");
        }
        const md = lines.join("\n") + "\n";
        const blob = new Blob([md], { type: "text/markdown;charset=utf-8;" });
        const href = URL.createObjectURL(blob);
        const a = document.createElement("a");
        a.href = href;
        const fname = `${(panelFromLocation() || "console").replace(/[^a-zA-Z0-9_-]/g, "_")}-brief.md`;
        a.download = fname;
        document.body.appendChild(a);
        a.click();
        a.remove();
        window.setTimeout(() => URL.revokeObjectURL(href), 2000);
        window.fdaiPushActivity(tUi("Executive Brief 내보내기", "Executive Brief Export"), fname);
        window.fdaiToast(tUi("현재 화면 브리핑(.md)을 내보냈습니다.", "Executive Brief (.md) exported."));
        return md;
      } catch (err) {
        window.__fdaiReportDiag("brief-export", err);
        return "";
      }
    };

    // W4-004 & W4-019: Global Notification Center with deduplication clustering (Ctrl+Shift+N)
    const notifStore = [];
    let notifBd = null;
    const notifTrigger = document.getElementById("fdaiNotifTrigger");
    const notifCount = document.getElementById("fdaiNotifCount");
    const notifPreview = document.getElementById("fdaiNotifPreview");
    const notifPreviewList = document.getElementById("fdaiNotifPreviewList");
    const notifCenterButton = document.getElementById("fdaiNotifOpenCenter");
    let notifModalReturnFocus = null;
    const NOTIF_READ = "fdai:notice-read:";
    const readNotice = (key) => {
      try { return localStorage.getItem(NOTIF_READ + key) || ""; } catch (_e) { return ""; }
    };
    const rememberRead = (entry) => {
      if (!entry.stateKey) return;
      try { localStorage.setItem(NOTIF_READ + entry.reviewKey, entry.stateKey); } catch (_e) { /* storage can be off */ }
    };
    const reviewNotifications = () => notifStore.filter((n) => n.reviewKey);
    const visibleNotifications = () => notifStore;
    // The stored alerts of 01f-inbox.js. Everything else in this list lives only on the open page.
    const inbox = () => window.fdaiInbox;
    const renderNotifBadge = () => {
      if (!notifTrigger || !notifCount) return;
      const unread = reviewNotifications().filter((n) => n.unread).length + (inbox()?.unreadCount() || 0);
      notifCount.hidden = unread === 0;
      notifCount.textContent = unread > 99 ? "99+" : unread ? String(unread) : "";
      notifCount.classList.toggle("is-critical", Boolean(inbox()?.hasCritical()));
      notifTrigger.setAttribute("aria-label", unread
        ? tUi(`알림: 읽지 않은 알림 ${unread}건`, `Notifications: ${unread} unread`)
        : tUi("알림", "Notifications"));
    };
    const makeReviewRow = (entry) => {
      const row = document.createElement("button");
      row.type = "button";
      row.className = "fdai-notif-item fdai-notif-review" + (entry.unread ? " is-unread" : "");
      row.setAttribute("aria-haspopup", "dialog");
      row.dataset.notifReviewKey = entry.reviewKey;
      const body = document.createElement("span");
      body.className = "fdai-notif-body";
      const title = document.createElement("span");
      title.className = "fdai-notif-title";
      title.textContent = entry.title;
      const detail = document.createElement("span");
      detail.className = "fdai-notif-desc";
      detail.textContent = entry.body;
      const readState = document.createElement("span");
      readState.className = "fdai-notif-read-state";
      readState.textContent = entry.unread ? tUi("읽지 않음", "Unread") : tUi("읽음", "Read");
      body.append(title, detail);
      row.append(body, readState);
      row.addEventListener("click", () => {
        if (!entry.openReview()) return;
        entry.unread = false;
        rememberRead(entry);
        if (notifPreview?.matches(":popover-open")) notifPreview.hidePopover();
        if (notifBd && !notifBd.hidden) closeNotifModal();
        renderNotifBadge();
      });
      return row;
    };
    const renderNotifPreview = () => {
      if (!notifPreviewList) return;
      const keyOf = (el) => el?.dataset.notifReviewKey || el?.dataset.inboxKey;
      const focusedKey = keyOf(document.activeElement);
      const close = () => notifPreview?.hidePopover();
      // Notices of this page first: there are few of them, and only the Console itself can tell them.
      const rows = [
        ...reviewNotifications().map((entry) => () => makeReviewRow(entry)),
        ...(inbox()?.unread() || []).map((row) => () => inbox().rowNode(row, close)),
      ].slice(0, 5).map((make) => make());
      const failure = inbox()?.failureNode() || "";
      notifPreviewList.replaceChildren(...rows, ...(failure ? [failure] : []));
      if (!rows.length) {
        if (!failure) {
          const empty = document.createElement("p");
          empty.className = "fdai-notif-preview-empty";
          empty.textContent = inbox()?.isLoading() ? tUi("알림을 읽고 있습니다.", "Reading the alerts.") : tUi("새 알림이 없습니다.", "No new notifications.");
          notifPreviewList.append(empty);
        }
        if (focusedKey) notifCenterButton?.focus();
        return;
      }
      if (focusedKey) {
        const row = Array.from(notifPreviewList.children).find((el) => keyOf(el) === focusedKey);
        (row || notifCenterButton)?.focus({ preventScroll: true });
      }
    };
    const refreshOpenNotifPreview = () => {
      if (notifPreview?.matches(":popover-open")) renderNotifPreview();
    };
    const closeNotifModal = () => {
      if (notifBd) notifBd.hidden = true;
      notifModalReturnFocus?.focus();
      notifModalReturnFocus = null;
    };
    const renderNotifModalBody = () => {
      const host = document.getElementById("fdaiNotifList");
      if (!host) return;
      const focusedKey = host.contains(document.activeElement) ? document.activeElement.dataset.inboxKey : "";
      const top = host.scrollTop;
      const entries = visibleNotifications();
      const stored = inbox()?.rows() || [];
      const failure = inbox()?.failureNode() || "";
      const group = (title, count) => {
        const head = document.createElement("h4");
        head.className = "fdai-inbox-group";
        head.textContent = count ? `${title} ${count}` : title;
        return head;
      };
      const lines = (rows) => rows.map((row) => inbox().rowNode(row, closeNotifModal));
      const fresh = stored.filter((row) => row.unread > 0);
      const read = stored.filter((row) => !(row.unread > 0));
      host.replaceChildren(...(failure ? [failure] : []));
      if (fresh.length) host.append(group(tUi("새 알림", "New"), fresh.length), ...lines(fresh));
      if (read.length) host.append(group(tUi("읽은 알림", "Read"), read.length), ...lines(read));
      const rest = inbox()?.restNode() || "";
      if (rest) host.append(rest);
      if (!stored.length && !entries.length && !failure) {
        const empty = document.createElement("div");
        empty.className = "fdai-activity-meta";
        empty.textContent = inbox()?.isLoading() ? tUi("알림을 읽고 있습니다.", "Reading the alerts.") : tUi("새 알림이 없습니다.", "No new notifications.");
        host.prepend(empty);
      }
      if (focusedKey) Array.from(host.children).find((el) => el.dataset.inboxKey === focusedKey)?.focus({ preventScroll: true });
      host.scrollTop = top;
      if (!entries.length) return;
      host.append(group(tUi("콘솔 안내", "Notices of this Console"), entries.length));
      entries.forEach((n) => {
        if (n.reviewKey) {
          host.appendChild(makeReviewRow(n));
          return;
        }
        const row = document.createElement("div");
        row.className = "fdai-notif-item" + (n.unread ? " is-unread" : "");
        const body = document.createElement("div");
        body.className = "fdai-notif-body";
        const title = document.createElement("div");
        title.className = "fdai-notif-title";
        const dot = document.createElement("span");
        dot.className = "cs-dot";
        dot.setAttribute("aria-hidden", "true");
        const tSpan = document.createElement("span");
        tSpan.textContent = n.count > 1 ? `${n.title} (×${n.count})` : n.title;
        title.append(dot, tSpan);
        body.appendChild(title);
        if (n.body) {
          const desc = document.createElement("div");
          desc.className = "fdai-notif-desc";
          desc.textContent = n.body;
          body.appendChild(desc);
        }
        const meta = document.createElement("span");
        meta.className = "fdai-activity-meta";
        meta.textContent = formatRelTimeKo(n.updatedAt) || n.updatedAt.slice(11, 19);
        row.append(body, meta);
        if (n.href && n.href.startsWith("/") && !/^\/[\t\r\n]*[\\/]/.test(n.href)) {
          row.style.cursor = "pointer";
          row.addEventListener("click", () => {
            n.unread = false;
            renderNotifBadge();
            closeNotifModal();
            location.href = n.href;
          });
        }
        host.appendChild(row);
      });
    };
    window.fdaiNotifications = {
      push(input) {
        const obj = typeof input === "string" ? { title: input } : (input || {});
        const title = String(obj.title || "").trim();
        if (!title) return null;
        const body = String(obj.body || "");
        const href = typeof obj.href === "string" && obj.href.startsWith("/") && !/^\/[\t\r\n]*[\\/]/.test(obj.href)
          && !obj.href.includes("\\") && !/[\u0000-\u001f\u007f]/.test(obj.href) ? obj.href : "";
        const reviewKey = typeof obj.reviewKey === "string" ? obj.reviewKey : "";
        const openReview = typeof obj.openReview === "function" ? obj.openReview : null;
        if (reviewKey && (!openReview)) return null;
        const nowIso = new Date().toISOString();
        // With a state key, a notice that was read stays read on every page until its state changes.
        const stateKey = reviewKey ? String(obj.stateKey || "") : "";
        const isRead = Boolean(stateKey) && readNotice(reviewKey) === stateKey;
        const existing = reviewKey
          ? notifStore.find((x) => x.reviewKey === reviewKey)
          : notifStore.find((x) => !x.reviewKey && x.title === title && x.body === body);
        if (existing) {
          if (reviewKey) {
            if (existing.stateKey !== stateKey) {
              Object.assign(existing, { stateKey, unread: !isRead });
              renderNotifBadge();
            }
            if (existing.title !== title.slice(0, 120) || existing.body !== body.slice(0, 280) || existing.openReview !== openReview) {
              Object.assign(existing, { title: title.slice(0, 120), body: body.slice(0, 280), openReview, updatedAt: nowIso });
              refreshOpenNotifPreview();
              if (notifBd && !notifBd.hidden) renderNotifModalBody();
            }
            return existing;
          }
          existing.count += 1;
          existing.unread = true;
          existing.updatedAt = nowIso;
          if (notifBd && !notifBd.hidden) renderNotifModalBody();
          return existing;
        }
        const entry = {
          id: "ntf-" + Date.now().toString(36),
          title: title.slice(0, 120),
          body: body.slice(0, 280),
          tone: String(obj.tone || "neutral"),
          href,
          reviewKey,
          stateKey,
          openReview,
          count: 1,
          unread: !isRead,
          updatedAt: nowIso,
        };
        notifStore.unshift(entry);
        if (notifStore.length > 40) {
          const oldestPassive = notifStore.findLastIndex((n) => !n.reviewKey);
          notifStore.splice(oldestPassive < 0 ? 40 : oldestPassive, 1);
        }
        renderNotifBadge();
        if (reviewKey) refreshOpenNotifPreview();
        if (notifBd && !notifBd.hidden) renderNotifModalBody();
        return entry;
      },
      removeReview(key) {
        if (!key) return;
        const index = notifStore.findIndex((entry) => entry.reviewKey === key);
        if (index < 0) return;
        notifStore.splice(index, 1);
        renderNotifBadge();
        refreshOpenNotifPreview();
        if (notifBd && !notifBd.hidden) renderNotifModalBody();
      },
      list() { return visibleNotifications().slice(); },
      unreadCount() { return visibleNotifications().filter((x) => x.unread).length; },
      markAllRead() {
        visibleNotifications().forEach((x) => { x.unread = false; rememberRead(x); });
        inbox()?.markAllRead();
        renderNotifBadge();
        renderNotifModalBody();
      },
      clear() {
        notifStore.length = 0;
        renderNotifBadge();
        refreshOpenNotifPreview();
        renderNotifModalBody();
      },
      openModal(returnFocus = null) {
        if (notifPreview?.matches(":popover-open")) notifPreview.hidePopover();
        if (!notifBd) {
          notifBd = document.createElement("div");
          notifBd.id = "fdaiNotifBackdrop";
          notifBd.className = "fdai-kbd-backdrop";
          notifBd.hidden = true;
          const modal = document.createElement("div");
          modal.className = "fdai-diag-modal";
          modal.setAttribute("role", "dialog");
          modal.setAttribute("aria-modal", "true");
          modal.setAttribute("aria-labelledby", "fdaiNotifTitle");
          const head = document.createElement("div");
          head.className = "fdai-kbd-head";
          const h3 = document.createElement("h3");
          h3.id = "fdaiNotifTitle";
          h3.textContent = tUi("알림함", "Notification Center");
          const acts = document.createElement("div");
          acts.className = "toolbar-inline";
          const readBtn = document.createElement("button");
          readBtn.type = "button";
          readBtn.className = "cs-btn cs-btn-sm";
          readBtn.textContent = tUi("모두 읽음", "Mark all read");
          readBtn.addEventListener("click", () => window.fdaiNotifications.markAllRead());
          const closeBtn = document.createElement("button");
          closeBtn.type = "button";
          closeBtn.className = "cs-btn cs-btn-sm";
          closeBtn.textContent = tUi("닫기 (Esc)", "Close (Esc)");
          closeBtn.addEventListener("click", closeNotifModal);
          acts.append(readBtn, closeBtn);
          head.append(h3, acts);
          const list = document.createElement("div");
          list.id = "fdaiNotifList";
          list.className = "fdai-notif-list";
          modal.append(head, list);
          notifBd.appendChild(modal);
          notifBd.addEventListener("click", (e) => { if (e.target === notifBd) closeNotifModal(); });
          document.body.appendChild(notifBd);
        }
        if (!notifBd.hidden) { closeNotifModal(); return; }
        notifModalReturnFocus = returnFocus;
        renderNotifModalBody();
        notifBd.hidden = false;
        if (returnFocus) notifBd.querySelector("button")?.focus();
      },
    };
    inbox()?.onChange(() => {
      renderNotifBadge();
      refreshOpenNotifPreview();
      if (notifBd && !notifBd.hidden) renderNotifModalBody();
    });
    notifPreview?.addEventListener("beforetoggle", (event) => {
      if (event.newState === "open") renderNotifPreview();
    });
    notifCenterButton?.addEventListener("click", () => window.fdaiNotifications.openModal(notifTrigger));
    window.addEventListener("fdai:locale-change", () => {
      const label = tUi("알림", "Notifications");
      if (notifTrigger) notifTrigger.title = label;
      if (notifCenterButton) notifCenterButton.textContent = tUi("전체 알림", "All notifications");
      const title = document.getElementById("fdaiNotifPreviewTitle");
      if (title) title.textContent = label;
      renderNotifBadge();
      refreshOpenNotifPreview();
    });
    window.addEventListener("offline", () => {
      window.fdaiNotifications.push({
        title: tUi("네트워크 연결 단절", "Network Disconnected"),
        body: tUi("콘솔 서버와의 연결이 끊겼습니다. 복구 시 자동 재연결됩니다.", "Lost connection to console server."),
        tone: "sre",
      });
    });
    window.addEventListener("online", () => {
      window.fdaiNotifications.push({
        title: tUi("네트워크 연결 복구", "Network Reconnected"),
        body: tUi("실시간 스트림과 운영 데이터를 다시 동기화합니다.", "Resyncing live telemetry."),
        tone: "live",
      });
    });
    document.addEventListener("keydown", (e) => {
      if (e.key === "Escape" && notifBd && !notifBd.hidden) {
        e.preventDefault();
        closeNotifModal();
      } else if ((e.ctrlKey || e.metaKey) && e.shiftKey && String(e.key || "").toLowerCase() === "n") {
        e.preventDefault();
        window.fdaiNotifications.openModal();
      }
    });

    // W4-010: Universal Server Search helper wired for /api/v1/console/search
    window.fdaiUniversalSearch = async function fdaiUniversalSearch(query, limit) {
      try {
        const q = String(query || "").trim().slice(0, 128);
        const r = await fetch(`/api/v1/console/search?q=${encodeURIComponent(q)}&limit=${Number(limit) || 12}`, {
          headers: { Accept: "application/json" },
        });
        if (!r.ok) return { query: q, count: 0, items: [] };
        return await r.json();
      } catch (err) {
        window.__fdaiReportDiag("universal-search", err);
        return { query: "", count: 0, items: [] };
      }
    };

    /* === FDAI Console v1 Wave 5 Enterprise Suite (W5-004..016) === */
    // W5-007: Locale-aware number / percent / currency formatters (never fabricate 0 for unmeasured)
    const activeLocTag = () => (window.fdaiV1I18n && typeof window.fdaiV1I18n.isEn === "function" && window.fdaiV1I18n.isEn() ? "en-US" : "ko-KR");
    window.fdaiFormatNumber = function fdaiFormatNumber(val, maxFrac) {
      if (val === null || val === undefined || val === "") return tUi("미측정", "Not measured");
      const n = Number(val);
      if (!Number.isFinite(n)) return tUi("미측정", "Not measured");
      try {
        return new Intl.NumberFormat(activeLocTag(), { maximumFractionDigits: maxFrac == null ? 2 : maxFrac }).format(n);
      } catch (_e) { return String(n); }
    };
    window.fdaiFormatPercent = function fdaiFormatPercent(val, decimals) {
      if (val === null || val === undefined || val === "") return tUi("미측정", "Not measured");
      const n = Number(val);
      if (!Number.isFinite(n)) return tUi("미측정", "Not measured");
      const d = decimals == null ? 1 : decimals;
      return `${n.toFixed(d)}%`;
    };
    window.fdaiFormatCurrency = function fdaiFormatCurrency(val, currency) {
      if (val === null || val === undefined || val === "") return tUi("미측정", "Not measured");
      const n = Number(val);
      if (!Number.isFinite(n)) return tUi("미측정", "Not measured");
      const cur = String(currency || "USD").toUpperCase();
      try {
        return new Intl.NumberFormat(activeLocTag(), { style: "currency", currency: cur, maximumFractionDigits: cur === "KRW" ? 0 : 2 }).format(n);
      } catch (_e) { return `${cur} ${n.toFixed(2)}`; }
    };

    // W5-015: Wrap fdaiCopyText to record copy activity in session log
    if (typeof window.fdaiCopyText === "function" && !window.fdaiCopyText.__w5Wrapped) {
      const origCopy = window.fdaiCopyText;
      const wrappedCopy = async function (text, label) {
        const ok = await origCopy(text, label);
        if (ok) window.fdaiPushActivity(tUi("클립보드 복사", "Copied to Clipboard"), String(label || "text").slice(0, 80));
        return ok;
      };
      wrappedCopy.__w5Wrapped = true;
      window.fdaiCopyText = wrappedCopy;
    }

    // W5-014: Global clean print helper
    window.fdaiPrintView = function fdaiPrintView() {
      ["fdaiCmdBackdrop", "fdaiKbdBackdrop", "fdaiDiagBackdrop", "fdaiActivityBackdrop", "fdaiNotifBackdrop", "fdaiScratchBackdrop"].forEach((id) => {
        const el = document.getElementById(id);
        if (el) el.hidden = true;
      });
      window.fdaiPushActivity(tUi("화면 인쇄", "Print View"), document.getElementById("activePanelTitle")?.textContent?.trim() || panelFromLocation());
      if (typeof window.print === "function") window.print();
    };

    // W5-006: Focus / Presentation Mode (Ctrl+Shift+F)
    let focusExitBtn = null;
    const ensureFocusExitBtn = () => {
      if (focusExitBtn) return focusExitBtn;
      focusExitBtn = document.createElement("button");
      focusExitBtn.type = "button";
      focusExitBtn.id = "fdaiFocusExitBtn";
      focusExitBtn.className = "fdai-focus-exit-btn";
      focusExitBtn.hidden = true;
      focusExitBtn.textContent = tUi("집중 모드 종료 (Esc)", "Exit Focus Mode (Esc)");
      focusExitBtn.addEventListener("click", () => window.fdaiFocusMode.exit());
      document.body.appendChild(focusExitBtn);
      return focusExitBtn;
    };
    window.fdaiFocusMode = {
      isActive() { return document.getElementById("fdaiShellRoot")?.getAttribute("data-focus-mode") === "1"; },
      enter() {
        const root = document.getElementById("fdaiShellRoot");
        if (root) root.setAttribute("data-focus-mode", "1");
        ensureFocusExitBtn().hidden = false;
        window.fdaiPushActivity(tUi("집중 모드 시작", "Entered Focus Mode"), panelFromLocation());
        window.fdaiToast(tUi("집중 모드가 활성화되었습니다. Esc로 종료할 수 있습니다.", "Focus mode enabled. Press Esc to exit."));
        return true;
      },
      exit() {
        const root = document.getElementById("fdaiShellRoot");
        if (root) root.removeAttribute("data-focus-mode");
        if (focusExitBtn) focusExitBtn.hidden = true;
        return false;
      },
      toggle() { return this.isActive() ? this.exit() : this.enter(); },
    };

    // W5-005: Operator Scratchpad (Ctrl+Shift+S, localStorage persisted, snapshot append + .md export)
    const SCRATCH_KEY = "fdai_operator_scratchpad_v1";
    let scratchBd = null;
    const readScratch = () => {
      try { return String(localStorage.getItem(SCRATCH_KEY) || ""); } catch (err) { window.__fdaiReportDiag("scratch-read", err); return ""; }
    };
    const writeScratch = (text) => {
      try { localStorage.setItem(SCRATCH_KEY, String(text || "").slice(0, 32000)); } catch (err) { window.__fdaiReportDiag("scratch-write", err); }
    };
    window.fdaiScratchpad = {
      getText() { return readScratch(); },
      setText(txt) {
        writeScratch(txt);
        const ta = document.getElementById("fdaiScratchTa");
        if (ta && ta.value !== txt) ta.value = txt;
      },
      appendSnapshot(customTitle, customSummary) {
        const title = String(customTitle || document.getElementById("activePanelTitle")?.textContent?.trim() || panelFromLocation() || "Snapshot");
        const stamp = new Date().toISOString();
        const block = `\n## [${stamp}] ${title}\n- Path: \`${location.pathname}${location.search}\`\n${customSummary ? `- Summary: ${String(customSummary).trim()}\n` : ""}`;
        const next = (readScratch().trimEnd() + "\n" + block).trimStart();
        this.setText(next);
        window.fdaiPushActivity(tUi("메모장 스냅샷 추가", "Scratchpad Snapshot"), title);
        window.fdaiToast(tUi("운영자 메모장에 스냅샷을 추가했습니다.", "Snapshot added to Operator Scratchpad."));
        return next;
      },
      exportMarkdown() {
        const content = readScratch().trim() || `# FDAI Operator Scratchpad\n\n- Captured: ${new Date().toISOString()}\n`;
        const blob = new Blob([content + "\n"], { type: "text/markdown;charset=utf-8;" });
        const href = URL.createObjectURL(blob);
        const a = document.createElement("a");
        a.href = href;
        a.download = "fdai-operator-scratchpad.md";
        document.body.appendChild(a);
        a.click();
        a.remove();
        window.setTimeout(() => URL.revokeObjectURL(href), 2000);
        window.fdaiPushActivity(tUi("메모장 마크다운 내보내기", "Scratchpad Export"), "fdai-operator-scratchpad.md");
        window.fdaiToast(tUi("메모장을 마크다운(.md)으로 내보냈습니다.", "Scratchpad exported as Markdown."));
        return true;
      },
      openModal() {
        if (!scratchBd) {
          scratchBd = document.createElement("div");
          scratchBd.id = "fdaiScratchBackdrop";
          scratchBd.className = "fdai-kbd-backdrop";
          scratchBd.hidden = true;
          const modal = document.createElement("div");
          modal.className = "fdai-diag-modal";
          modal.setAttribute("role", "dialog");
          modal.setAttribute("aria-modal", "true");
          modal.setAttribute("aria-labelledby", "fdaiScratchTitle");
          const head = document.createElement("div");
          head.className = "fdai-kbd-head";
          const h3 = document.createElement("h3");
          h3.id = "fdaiScratchTitle";
          h3.textContent = tUi("운영자 빠른 메모장", "Operator Scratchpad");
          const acts = document.createElement("div");
          acts.className = "toolbar-inline";
          const snapBtn = document.createElement("button");
          snapBtn.type = "button";
          snapBtn.className = "cs-btn cs-btn-sm";
          snapBtn.textContent = tUi("현재 화면 스냅샷 삽입", "Insert Page Snapshot");
          snapBtn.addEventListener("click", () => window.fdaiScratchpad.appendSnapshot());
          const expBtn = document.createElement("button");
          expBtn.type = "button";
          expBtn.className = "cs-btn cs-btn-sm";
          expBtn.textContent = tUi(".md 내보내기", "Export .md");
          expBtn.addEventListener("click", () => window.fdaiScratchpad.exportMarkdown());
          const closeBtn = document.createElement("button");
          closeBtn.type = "button";
          closeBtn.className = "cs-btn cs-btn-sm";
          closeBtn.textContent = tUi("닫기 (Esc)", "Close (Esc)");
          closeBtn.addEventListener("click", () => { scratchBd.hidden = true; });
          acts.append(snapBtn, expBtn, closeBtn);
          head.append(h3, acts);
          const ta = document.createElement("textarea");
          ta.id = "fdaiScratchTa";
          ta.className = "fdai-scratchpad-ta";
          ta.setAttribute("aria-label", tUi("운영자 메모 입력", "Operator scratchpad notes"));
          ta.setAttribute("maxlength", "32000");
          ta.placeholder = tUi("장애 조사 메모, 승인 확인 사항, 추적 ID 등을 기록하세요 (브라우저 자동 저장)...", "Record triage notes, approval checks, trace IDs (auto-saved locally)...");
          const meta = document.createElement("div");
          meta.className = "fdai-scratchpad-meta";
          const charLbl = document.createElement("span");
          charLbl.id = "fdaiScratchChars";
          const clrBtn = document.createElement("button");
          clrBtn.type = "button";
          clrBtn.className = "cs-btn cs-btn-sm";
          clrBtn.textContent = tUi("비우기", "Clear");
          clrBtn.addEventListener("click", () => { window.fdaiScratchpad.setText(""); charLbl.textContent = "0 / 32,000"; });
          meta.append(charLbl, clrBtn);
          ta.addEventListener("input", () => {
            writeScratch(ta.value);
            charLbl.textContent = `${ta.value.length} / 32,000`;
          });
          modal.append(head, ta, meta);
          scratchBd.appendChild(modal);
          scratchBd.addEventListener("click", (e) => { if (e.target === scratchBd) scratchBd.hidden = true; });
          document.body.appendChild(scratchBd);
        }
        if (!scratchBd.hidden) { scratchBd.hidden = true; return; }
        const ta = document.getElementById("fdaiScratchTa");
        const ch = document.getElementById("fdaiScratchChars");
        const cur = readScratch();
        if (ta) ta.value = cur;
        if (ch) ch.textContent = `${cur.length} / 32,000`;
        scratchBd.hidden = false;
        if (ta) ta.focus();
      },
    };

    // W5-004: Workspace Profile Backup / Restore with strict schema & open-redirect validation
    window.fdaiWorkspaceProfile = {
      buildSnapshot() {
        return {
          schema: "fdai-console-workspace-profile/v1",
          exported_at: new Date().toISOString(),
          theme: localStorage.getItem("fdai_console_theme_v1") || "light",
          density: localStorage.getItem("fdai_console_density_v1") || "comfortable",
          font_scale: window.fdaiFontScale ? window.fdaiFontScale.get() : "100",
          refresh_interval: window.fdaiRefreshControl ? window.fdaiRefreshControl.get() : "30s",
          pinned_panels: (() => { try { return JSON.parse(localStorage.getItem("fdai_pinned_panels_v1") || "[]"); } catch (_e) { return []; } })(),
          saved_views: window.fdaiSavedViews ? window.fdaiSavedViews.list() : [],
        };
      },
      exportProfile() {
        const snap = this.buildSnapshot();
        const blob = new Blob([JSON.stringify(snap, null, 2) + "\n"], { type: "application/json;charset=utf-8;" });
        const href = URL.createObjectURL(blob);
        const a = document.createElement("a");
        a.href = href;
        a.download = "fdai-workspace-profile.json";
        document.body.appendChild(a);
        a.click();
        a.remove();
        window.setTimeout(() => URL.revokeObjectURL(href), 2000);
        window.fdaiPushActivity(tUi("워크스페이스 설정 백업", "Workspace Profile Backup"), "fdai-workspace-profile.json");
        window.fdaiToast(tUi("워크스페이스 환경설정을 JSON으로 백업했습니다.", "Workspace profile exported as JSON."));
        return snap;
      },
      importProfile(rawJson) {
        try {
          const parsed = typeof rawJson === "string" ? JSON.parse(rawJson) : rawJson;
          if (!parsed || typeof parsed !== "object" || parsed.schema !== "fdai-console-workspace-profile/v1") {
            return { ok: false, reason: "invalid_schema" };
          }
          if (["light", "dark", "system"].includes(parsed.theme) && typeof window.fdaiSetTheme === "function") {
            window.fdaiSetTheme(parsed.theme);
          }
          if (["comfortable", "compact"].includes(parsed.density)) {
            applyDensity(parsed.density);
          }
          if (["100", "110", "120"].includes(String(parsed.font_scale)) && window.fdaiFontScale) {
            applyFontScale(String(parsed.font_scale));
          }
          if (["15s", "30s", "60s", "paused"].includes(parsed.refresh_interval)) {
            localStorage.setItem("fdai_refresh_interval_v1", parsed.refresh_interval);
          }
          if (Array.isArray(parsed.pinned_panels)) {
            const safePins = parsed.pinned_panels.filter((p) => typeof p === "string" && /^[a-z0-9-]+$/.test(p)).slice(0, 8);
            localStorage.setItem("fdai_pinned_panels_v1", JSON.stringify(safePins));
          }
          if (Array.isArray(parsed.saved_views)) {
            const safeViews = parsed.saved_views
              .filter((v) => v && typeof v.id === "string" && typeof v.name === "string" && typeof v.url === "string" && v.url.startsWith("/") && !/^\/[\t\r\n]*[\\/]/.test(v.url))
              .slice(0, 16)
              .map((v) => ({ id: v.id.slice(0, 32), name: v.name.slice(0, 64), url: v.url.slice(0, 512), panel: String(v.panel || "").slice(0, 64), density: v.density === "compact" ? "compact" : "comfortable", savedAt: String(v.savedAt || "") }));
            localStorage.setItem("fdai_saved_views_v1", JSON.stringify(safeViews));
          }
          window.fdaiPushActivity(tUi("워크스페이스 설정 복원", "Workspace Profile Restored"), parsed.exported_at || "imported");
          window.fdaiToast(tUi("워크스페이스 환경설정이 복원되었습니다.", "Workspace profile restored."));
          return { ok: true };
        } catch (err) {
          window.__fdaiReportDiag("profile-import", err);
          return { ok: false, reason: "parse_error" };
        }
      },
      promptImport() {
        const inp = document.createElement("input");
        inp.type = "file";
        inp.accept = ".json,application/json";
        inp.addEventListener("change", () => {
          const f = inp.files && inp.files[0];
          if (!f) return;
          const reader = new FileReader();
          reader.onload = () => {
            const res = window.fdaiWorkspaceProfile.importProfile(String(reader.result || ""));
            if (!res.ok) window.fdaiToast(tUi("유효하지 않은 환경설정 파일입니다.", "Invalid workspace profile file."));
          };
          reader.readAsText(f);
        });
        inp.click();
      },
    };

    document.addEventListener("keydown", (e) => {
      if (e.key === "Escape") {
        if (scratchBd && !scratchBd.hidden) { e.preventDefault(); scratchBd.hidden = true; return; }
        if (window.fdaiFocusMode.isActive()) { e.preventDefault(); window.fdaiFocusMode.exit(); return; }
      }
      if ((e.ctrlKey || e.metaKey) && e.shiftKey) {
        const k = String(e.key || "").toLowerCase();
        if (k === "s") { e.preventDefault(); window.fdaiScratchpad.openModal(); }
        else if (k === "f") { e.preventDefault(); window.fdaiFocusMode.toggle(); }
      }
    });

    // W5-016 & W6-004..018: Wave 6 Multi-Tab Sync, Shift Handover, Timezone, High Contrast & Unified Console API
    // W6-006: Global Timezone Controller (KST <-> UTC, localStorage persisted)
    const TZ_KEY = "fdai_console_tz_v1";
    const readTz = () => {
      try { return localStorage.getItem(TZ_KEY) === "UTC" ? "UTC" : "Asia/Seoul"; } catch (_e) { return "Asia/Seoul"; }
    };
    window.fdaiTimezone = {
      get() { return readTz(); },
      label() { return readTz() === "UTC" ? "UTC" : "KST"; },
      set(tz, opts) {
        const next = String(tz || "").toUpperCase() === "UTC" ? "UTC" : "Asia/Seoul";
        try { localStorage.setItem(TZ_KEY, next); } catch (err) { window.__fdaiReportDiag("tz-save", err); }
        document.documentElement.setAttribute("data-fdai-tz", next);
        window.dispatchEvent(new CustomEvent("fdai:timezone-change", { detail: { timezone: next, label: next === "UTC" ? "UTC" : "KST" } }));
        if (typeof window.fdaiRefreshRelativeTimes === "function") window.fdaiRefreshRelativeTimes();
        if (!(opts && opts.silent)) {
          if (window.fdaiTabSync) window.fdaiTabSync.post({ kind: "tz", value: next });
          window.fdaiPushActivity(tUi("시간대 전환", "Timezone Changed"), next);
          window.fdaiToast(next === "UTC" ? tUi("표시 시간대가 UTC로 전환되었습니다.", "Timezone switched to UTC.") : tUi("표시 시간대가 KST (Asia/Seoul)로 전환되었습니다.", "Timezone switched to KST (Asia/Seoul)."));
        }
        return next;
      },
      toggle() { return this.set(readTz() === "UTC" ? "Asia/Seoul" : "UTC"); },
      format(isoOrMs, opts) {
        if (isoOrMs === null || isoOrMs === undefined || isoOrMs === "") return tUi("미측정", "Not measured");
        const d = typeof isoOrMs === "number" ? new Date(isoOrMs) : new Date(String(isoOrMs));
        if (Number.isNaN(d.getTime())) return String(isoOrMs);
        const tz = readTz();
        const timeOnly = Boolean(opts && opts.timeOnly);
        try {
          const fmtOpts = timeOnly
            ? { timeZone: tz, hour: "2-digit", minute: "2-digit", second: "2-digit", hour12: false }
            : { timeZone: tz, year: "numeric", month: "2-digit", day: "2-digit", hour: "2-digit", minute: "2-digit", second: "2-digit", hour12: false };
          const formatted = new Intl.DateTimeFormat(activeLocTag(), fmtOpts).format(d);
          return `${formatted} ${tz === "UTC" ? "UTC" : "KST"}`;
        } catch (_e) {
          return d.toISOString();
        }
      },
    };
    document.documentElement.setAttribute("data-fdai-tz", readTz());

    // W6-007: Global High Contrast Controller (normal <-> high, WCAG AAA)
    const CONTRAST_KEY = "fdai_console_contrast_v1";
    const applyContrast = (mode, opts) => {
      const m = mode === "high" ? "high" : "normal";
      if (m === "high") document.documentElement.setAttribute("data-contrast", "high");
      else document.documentElement.removeAttribute("data-contrast");
      try { localStorage.setItem(CONTRAST_KEY, m); } catch (err) { window.__fdaiReportDiag("contrast-save", err); }
      if (!(opts && opts.silent)) {
        if (window.fdaiTabSync) window.fdaiTabSync.post({ kind: "contrast", value: m });
        window.fdaiPushActivity(tUi("대비 모드 전환", "Contrast Changed"), m);
        window.fdaiToast(m === "high" ? tUi("고대비 모드(WCAG AAA)가 활성화되었습니다.", "High Contrast mode (WCAG AAA) enabled.") : tUi("표준 대비 모드로 복귀했습니다.", "Switched to Standard contrast."));
      }
      return m;
    };
    try {
      if (localStorage.getItem(CONTRAST_KEY) === "high") applyContrast("high", { silent: true });
    } catch (err) { window.__fdaiReportDiag("contrast-init", err); }
    window.fdaiContrast = {
      get() { return document.documentElement.getAttribute("data-contrast") === "high" ? "high" : "normal"; },
      set(mode) { return applyContrast(mode); },
      toggle() { return applyContrast(this.get() === "high" ? "normal" : "high"); },
    };

    // W6-004 & W6-011 & W6-018: Multi-Tab Real-Time Sync (BroadcastChannel + storage fallback)
    const TAB_SYNC_CH = "fdai_console_sync_v1";
    const TAB_ID = "tab-" + Math.random().toString(36).slice(2, 10);
    let bc = null;
    try {
      if (typeof window.BroadcastChannel === "function") {
        bc = new BroadcastChannel(TAB_SYNC_CH);
      }
    } catch (err) { window.__fdaiReportDiag("broadcast-init", err); }
    const handleSyncMsg = (msg) => {
      if (!msg || typeof msg !== "object" || msg.sender === TAB_ID) return;
      if (msg.kind === "theme" && typeof window.fdaiSetTheme === "function") window.fdaiSetTheme(msg.value);
      else if (msg.kind === "density") applyDensity(msg.value);
      else if (msg.kind === "fontScale") applyFontScale(msg.value);
      else if (msg.kind === "contrast") applyContrast(msg.value, { silent: true });
      else if (msg.kind === "tz") window.fdaiTimezone.set(msg.value, { silent: true });
      window.dispatchEvent(new CustomEvent("fdai:tab-sync", { detail: msg }));
    };
    if (bc) {
      bc.onmessage = (ev) => handleSyncMsg(ev && ev.data);
      window.addEventListener("pagehide", () => { try { bc.close(); } catch (_e) {} });
    }
    window.addEventListener("storage", (ev) => {
      if (!ev || !ev.key) return;
      if (ev.key === THEME_KEY && ev.newValue) handleSyncMsg({ kind: "theme", value: ev.newValue, sender: "storage" });
      else if (ev.key === DENSITY_KEY && ev.newValue) handleSyncMsg({ kind: "density", value: ev.newValue, sender: "storage" });
      else if (ev.key === FONT_SCALE_KEY && ev.newValue) handleSyncMsg({ kind: "fontScale", value: ev.newValue, sender: "storage" });
      else if (ev.key === CONTRAST_KEY && ev.newValue) handleSyncMsg({ kind: "contrast", value: ev.newValue, sender: "storage" });
      else if (ev.key === TZ_KEY && ev.newValue) handleSyncMsg({ kind: "tz", value: ev.newValue, sender: "storage" });
    });
    window.fdaiTabSync = {
      channelName: TAB_SYNC_CH,
      tabId: TAB_ID,
      supported: Boolean(bc),
      post(payload) {
        const msg = Object.assign({ sender: TAB_ID, ts: Date.now() }, payload || {});
        if (bc) {
          try { bc.postMessage(msg); } catch (err) { window.__fdaiReportDiag("broadcast-post", err); }
        }
        return msg;
      },
      broadcastPreferences() {
        const snap = {
          kind: "preferences_bundle",
          theme: document.documentElement.getAttribute("data-theme-pref") || "light",
          density: document.getElementById("fdaiShellRoot")?.getAttribute("data-density") || "comfortable",
          fontScale: window.fdaiFontScale ? window.fdaiFontScale.get() : "100",
          contrast: window.fdaiContrast.get(),
          tz: window.fdaiTimezone.get(),
        };
        this.post(snap);
        window.fdaiToast(tUi("열려있는 모든 콘솔 탭에 환경설정을 동기화했습니다.", "Preferences synced across all open console tabs."));
        return snap;
      },
    };

    // W6-005 & W6-017: Shift Handover Package Generator (.md, secret-redacted)
    const redactMarkdownSecrets = (raw) => String(raw || "")
      .replace(/Bearer\s+[A-Za-z0-9._-]{12,}/gi, "Bearer ***REDACTED***")
      .replace(/((?:token|secret|password|api[_-]?key)\s*[:=]\s*)([^\s,;]+)/gi, "$1***REDACTED***");
    window.fdaiShiftHandover = {
      generateMarkdown() {
        const tzNow = window.fdaiTimezone.format(Date.now());
        const notifs = window.fdaiNotifications ? window.fdaiNotifications.list() : [];
        const acts = Array.isArray(window.__fdaiActivityLog) ? window.__fdaiActivityLog.slice(0, 15) : [];
        const perf = window.__fdaiPerfMetrics || { p50Ms: 0, maxMs: 0, slowCount: 0 };
        const errs = Array.isArray(window.__fdaiLastLiveErrors) ? window.__fdaiLastLiveErrors.slice(-5) : [];
        const scratch = window.fdaiScratchpad ? window.fdaiScratchpad.getText().trim() : "";
        let pins = [];
        try { pins = JSON.parse(localStorage.getItem("fdai_pinned_panels_v1") || "[]"); } catch (_e) {}
        const lines = [
          "# FDAI Shift Handover Package",
          "",
          `- **Generated At**: ${tzNow}`,
          `- **Active Screen**: \`${location.pathname}${location.search}\``,
          `- **Runtime Latency**: p50 ${perf.p50Ms}ms · max ${perf.maxMs}ms · slow(>3s) ${perf.slowCount}`,
          `- **Pinned Views**: ${Array.isArray(pins) && pins.length ? pins.map((p) => `\`${p}\``).join(", ") : "(none)"}`,
          "",
          "## 1. Active Notifications (" + notifs.length + ")",
          ...(notifs.length ? notifs.map((n) => `- [${n.unread ? "UNREAD" : "read"}] **${n.title}**${n.count > 1 ? ` (×${n.count})` : ""}${n.body ? ` — ${n.body}` : ""}`) : ["- (No active notifications)"]),
          "",
          "## 2. Operator Scratchpad Notes",
          scratch ? scratch : "_(No scratchpad notes recorded)_",
          "",
          "## 3. Recent Session Activity (" + acts.length + ")",
          ...(acts.length ? acts.map((a) => `- \`${window.fdaiTimezone.format(a.ts)}\` **${a.title}**${a.detail ? ` — ${a.detail}` : ""}`) : ["- (No recorded session actions)"]),
          "",
          "## 4. Recent Runtime Diagnostics (" + errs.length + ")",
          ...(errs.length ? errs.map((e) => `- \`${e.scope}\`: ${e.message}`) : ["- 0 recent runtime diagnostics"]),
        ];
        return redactMarkdownSecrets(lines.join("\n") + "\n");
      },
      download() {
        const md = this.generateMarkdown();
        const blob = new Blob([md], { type: "text/markdown;charset=utf-8;" });
        const href = URL.createObjectURL(blob);
        const a = document.createElement("a");
        a.href = href;
        const stamp = new Date().toISOString().slice(0, 16).replace(/[:T]/g, "-");
        a.download = `fdai-shift-handover-${stamp}.md`;
        document.body.appendChild(a);
        a.click();
        a.remove();
        window.setTimeout(() => URL.revokeObjectURL(href), 2000);
        window.fdaiPushActivity(tUi("교대근무 핸드오버 생성", "Shift Handover Generated"), a.download);
        window.fdaiToast(tUi("교대근무 핸드오버 패키지(.md)를 다운로드했습니다.", "Shift Handover package (.md) downloaded."));
        return md;
      },
    };

    // W6-012: Extend workspaceProfile snapshot/import with contrast & timezone
    if (window.fdaiWorkspaceProfile) {
      const origSnap = window.fdaiWorkspaceProfile.buildSnapshot.bind(window.fdaiWorkspaceProfile);
      const origImp = window.fdaiWorkspaceProfile.importProfile.bind(window.fdaiWorkspaceProfile);
      window.fdaiWorkspaceProfile.buildSnapshot = () => Object.assign(origSnap(), {
        contrast: window.fdaiContrast.get(),
        timezone: window.fdaiTimezone.get(),
      });
      window.fdaiWorkspaceProfile.importProfile = (raw) => {
        const res = origImp(raw);
        if (res && res.ok) {
          try {
            const p = typeof raw === "string" ? JSON.parse(raw) : raw;
            if (p && (p.contrast === "high" || p.contrast === "normal")) applyContrast(p.contrast, { silent: true });
            if (p && (p.timezone === "UTC" || p.timezone === "Asia/Seoul")) window.fdaiTimezone.set(p.timezone, { silent: true });
          } catch (_e) {}
        }
        return res;
      };
    }

    document.addEventListener("keydown", (e) => {
      if ((e.ctrlKey || e.metaKey) && e.shiftKey) {
        const k = String(e.key || "").toLowerCase();
        if (k === "h") { e.preventDefault(); window.fdaiShiftHandover.download(); }
        else if (k === "t" && !isTypingTarget(e.target)) { e.preventDefault(); window.fdaiTimezone.toggle(); }
      }
    });

    /* === FDAI Console v1 Wave 7 On-Call War Room, Checklist, Storage Doctor & Clipboard History === */
    // W7-007 & W7-017: Redacted Clipboard History (max 10 items)
    const clipHistory = [];
    let clipBd = null;
    const renderClipModalBody = () => {
      const host = document.getElementById("fdaiClipList");
      if (!host) return;
      host.replaceChildren();
      if (!clipHistory.length) {
        const empty = document.createElement("div");
        empty.className = "fdai-activity-meta";
        empty.textContent = tUi("최근 복사한 항목이 없습니다.", "No clipboard history yet.");
        host.appendChild(empty);
        return;
      }
      clipHistory.forEach((item) => {
        const row = document.createElement("div");
        row.className = "fdai-clip-item";
        const top = document.createElement("div");
        top.style.cssText = "display:flex;align-items:center;justify-content:space-between;gap:8px";
        const lbl = document.createElement("strong");
        lbl.textContent = `${item.label} · ${window.fdaiTimezone.format(item.ts, { timeOnly: true })}`;
        const recopy = document.createElement("button");
        recopy.type = "button";
        recopy.className = "cs-btn cs-btn-sm";
        recopy.textContent = tUi("다시 복사", "Copy again");
        recopy.addEventListener("click", () => window.fdaiCopyText(item.text, item.label));
        top.append(lbl, recopy);
        const prev = document.createElement("div");
        prev.className = "fdai-clip-preview";
        prev.textContent = item.text.slice(0, 260);
        row.append(top, prev);
        host.appendChild(row);
      });
    };
    window.fdaiClipboardHistory = {
      record(text, label) {
        const safe = redactMarkdownSecrets(String(text || "")).slice(0, 4000);
        if (!safe.trim()) return;
        clipHistory.unshift({ ts: Date.now(), label: String(label || "text").slice(0, 60), text: safe });
        if (clipHistory.length > 10) clipHistory.length = 10;
        if (clipBd && !clipBd.hidden) renderClipModalBody();
      },
      list() { return clipHistory.slice(); },
      clear() { clipHistory.length = 0; renderClipModalBody(); },
      openModal() {
        if (!clipBd) {
          clipBd = document.createElement("div");
          clipBd.id = "fdaiClipBackdrop";
          clipBd.className = "fdai-kbd-backdrop";
          clipBd.hidden = true;
          const modal = document.createElement("div");
          modal.className = "fdai-diag-modal";
          modal.setAttribute("role", "dialog");
          modal.setAttribute("aria-modal", "true");
          modal.setAttribute("aria-labelledby", "fdaiClipTitle");
          const head = document.createElement("div");
          head.className = "fdai-kbd-head";
          const h3 = document.createElement("h3");
          h3.id = "fdaiClipTitle";
          h3.textContent = tUi("최근 복사 이력 (시크릿 자동 마스킹)", "Clipboard History (Secret Redacted)");
          const closeBtn = document.createElement("button");
          closeBtn.type = "button";
          closeBtn.className = "cs-btn cs-btn-sm";
          closeBtn.textContent = tUi("닫기 (Esc)", "Close (Esc)");
          closeBtn.addEventListener("click", () => { clipBd.hidden = true; });
          head.append(h3, closeBtn);
          const list = document.createElement("div");
          list.id = "fdaiClipList";
          list.className = "fdai-activity-list";
          modal.append(head, list);
          clipBd.appendChild(modal);
          clipBd.addEventListener("click", (e) => { if (e.target === clipBd) clipBd.hidden = true; });
          document.body.appendChild(clipBd);
        }
        if (!clipBd.hidden) { clipBd.hidden = true; return; }
        renderClipModalBody();
        clipBd.hidden = false;
      },
    };
    if (typeof window.fdaiCopyText === "function" && !window.fdaiCopyText.__w7Wrapped) {
      const prevCopy = window.fdaiCopyText;
      const wrappedCopyW7 = async function (text, label) {
        const ok = await prevCopy(text, label);
        if (ok) window.fdaiClipboardHistory.record(text, label);
        return ok;
      };
      wrappedCopyW7.__w7Wrapped = true;
      window.fdaiCopyText = wrappedCopyW7;
    }

    // W7-006 & W7-016: Browser Storage Hygiene & Quota Doctor
    let storBd = null;
    window.fdaiStorageDoctor = {
      inspect() {
        const scan = (store) => {
          const items = [];
          let totalBytes = 0;
          try {
            for (let i = 0; i < store.length; i += 1) {
              const k = store.key(i);
              if (!k || !k.toLowerCase().includes("fdai")) continue;
              const v = store.getItem(k) || "";
              const bytes = (k.length + v.length) * 2;
              totalBytes += bytes;
              items.push({ key: k, bytes });
            }
          } catch (err) { window.__fdaiReportDiag("storage-inspect", err); }
          items.sort((a, b) => b.bytes - a.bytes);
          return { count: items.length, bytes: totalBytes, items };
        };
        const loc = scan(localStorage);
        const ses = scan(sessionStorage);
        return {
          local: loc,
          session: ses,
          total_keys: loc.count + ses.count,
          total_bytes: loc.bytes + ses.bytes,
          total_human: window.fdaiFormatBytes(loc.bytes + ses.bytes),
        };
      },
      clearTransientCaches() {
        let removed = 0;
        const transientKeys = ["fdai_recent_panels_v1", "fdai_v1_live_wave_v1"];
        transientKeys.forEach((k) => {
          try {
            if (sessionStorage.getItem(k) !== null) { sessionStorage.removeItem(k); removed += 1; }
          } catch (_e) {}
        });
        window.fdaiPushActivity(tUi("임시 캐시 정리", "Cleared Transient Caches"), `${removed} keys`);
        window.fdaiToast(tUi(`임시 세션 캐시 ${removed}건을 정리했습니다.`, `Cleared ${removed} transient cache entries.`));
        return removed;
      },
      openModal() {
        if (!storBd) {
          storBd = document.createElement("div");
          storBd.id = "fdaiStorBackdrop";
          storBd.className = "fdai-kbd-backdrop";
          storBd.hidden = true;
          const modal = document.createElement("div");
          modal.className = "fdai-diag-modal";
          modal.setAttribute("role", "dialog");
          modal.setAttribute("aria-modal", "true");
          modal.setAttribute("aria-labelledby", "fdaiStorTitle");
          const head = document.createElement("div");
          head.className = "fdai-kbd-head";
          const h3 = document.createElement("h3");
          h3.id = "fdaiStorTitle";
          h3.textContent = tUi("브라우저 스토리지 진단 · 캐시 관리", "Browser Storage Doctor");
          const acts = document.createElement("div");
          acts.className = "toolbar-inline";
          const clrBtn = document.createElement("button");
          clrBtn.type = "button";
          clrBtn.className = "cs-btn cs-btn-sm";
          clrBtn.textContent = tUi("임시 캐시 정리", "Clear Transient Caches");
          clrBtn.addEventListener("click", () => {
            window.fdaiStorageDoctor.clearTransientCaches();
            const pre = document.getElementById("fdaiStorPre");
            if (pre) pre.textContent = JSON.stringify(window.fdaiStorageDoctor.inspect(), null, 2);
          });
          const closeBtn = document.createElement("button");
          closeBtn.type = "button";
          closeBtn.className = "cs-btn cs-btn-sm";
          closeBtn.textContent = tUi("닫기 (Esc)", "Close (Esc)");
          closeBtn.addEventListener("click", () => { storBd.hidden = true; });
          acts.append(clrBtn, closeBtn);
          head.append(h3, acts);
          const pre = document.createElement("pre");
          pre.id = "fdaiStorPre";
          pre.className = "fdai-diag-pre";
          modal.append(head, pre);
          storBd.appendChild(modal);
          storBd.addEventListener("click", (e) => { if (e.target === storBd) storBd.hidden = true; });
          document.body.appendChild(storBd);
        }
        if (!storBd.hidden) { storBd.hidden = true; return; }
        const pre = document.getElementById("fdaiStorPre");
        if (pre) pre.textContent = JSON.stringify(window.fdaiStorageDoctor.inspect(), null, 2);
        storBd.hidden = false;
      },
    };

    // W7-005 & W7-011: Runbook Checklist (Ctrl+Shift+L, localStorage persisted, integrated into Shift Handover)
    const CHECKLIST_KEY = "fdai_runbook_checklist_v1";
    let chkBd = null;
    const readChecklist = () => {
      try {
        const arr = JSON.parse(localStorage.getItem(CHECKLIST_KEY) || "[]");
        return Array.isArray(arr) ? arr.filter((x) => x && typeof x.id === "string" && typeof x.title === "string").slice(0, 40) : [];
      } catch (_e) { return []; }
    };
    const writeChecklist = (arr) => {
      try { localStorage.setItem(CHECKLIST_KEY, JSON.stringify(arr.slice(0, 40))); } catch (err) { window.__fdaiReportDiag("checklist-save", err); }
    };
    const renderChecklistModal = () => {
      const host = document.getElementById("fdaiChecklistBody");
      const summary = document.getElementById("fdaiChecklistSummary");
      if (!host) return;
      const items = readChecklist();
      const doneCnt = items.filter((x) => x.done).length;
      if (summary) summary.textContent = `${doneCnt} / ${items.length} (${items.length ? Math.round((doneCnt / items.length) * 100) : 0}%)`;
      host.replaceChildren();
      if (!items.length) {
        const empty = document.createElement("div");
        empty.className = "fdai-activity-meta";
        empty.textContent = tUi("등록된 운영 체크리스트 항목이 없습니다.", "No runbook checklist items yet.");
        host.appendChild(empty);
        return;
      }
      items.forEach((it) => {
        const row = document.createElement("div");
        row.className = "fdai-checklist-item" + (it.done ? " is-done" : "");
        const left = document.createElement("label");
        left.style.cssText = "display:inline-flex;align-items:center;gap:8px;cursor:pointer;min-width:0";
        const cb = document.createElement("input");
        cb.type = "checkbox";
        cb.checked = Boolean(it.done);
        cb.addEventListener("change", () => window.fdaiRunbookChecklist.toggle(it.id));
        const sp = document.createElement("span");
        sp.textContent = it.title;
        left.append(cb, sp);
        const del = document.createElement("button");
        del.type = "button";
        del.className = "cs-btn cs-btn-sm";
        del.textContent = tUi("삭제", "Remove");
        del.addEventListener("click", () => window.fdaiRunbookChecklist.remove(it.id));
        row.append(left, del);
        host.appendChild(row);
      });
    };
    window.fdaiRunbookChecklist = {
      list() { return readChecklist(); },
      progress() {
        const items = readChecklist();
        const done = items.filter((x) => x.done).length;
        return { total: items.length, done, pct: items.length ? Math.round((done / items.length) * 100) : 0 };
      },
      add(title, href) {
        const clean = String(title || "").trim().slice(0, 160);
        if (!clean) return null;
        const safeHref = typeof href === "string" && href.startsWith("/") && !/^\/[\t\r\n]*[\\/]/.test(href) ? href : (location.pathname + location.search);
        const entry = { id: "chk-" + Date.now().toString(36) + Math.random().toString(36).slice(2, 5), title: clean, href: safeHref, done: false, createdAt: new Date().toISOString() };
        const next = [entry, ...readChecklist()].slice(0, 40);
        writeChecklist(next);
        if (chkBd && !chkBd.hidden) renderChecklistModal();
        if (window.fdaiWarRoom) window.fdaiWarRoom.syncCounts();
        window.fdaiPushActivity(tUi("체크리스트 추가", "Checklist Added"), clean, safeHref);
        window.fdaiToast(tUi("운영 체크리스트에 항목을 추가했습니다.", "Added item to Runbook Checklist."));
        // The list opens nowhere on the page itself, so the message leads to it.
        const toast = document.getElementById("fdaiToast");
        if (toast && (!chkBd || chkBd.hidden)) {
          const show = document.createElement("button");
          show.type = "button";
          show.className = "cs-btn cs-btn-sm";
          show.style.cssText = "margin-left:12px;pointer-events:auto";
          show.textContent = tUi("목록 보기", "Show list");
          show.addEventListener("click", () => { if (!chkBd || chkBd.hidden) window.fdaiRunbookChecklist.openModal(); });
          toast.append(show);
        }
        return entry;
      },
      toggle(id) {
        const next = readChecklist().map((x) => (x.id === id ? Object.assign({}, x, { done: !x.done }) : x));
        writeChecklist(next);
        renderChecklistModal();
        if (window.fdaiWarRoom) window.fdaiWarRoom.syncCounts();
        return true;
      },
      remove(id) {
        writeChecklist(readChecklist().filter((x) => x.id !== id));
        renderChecklistModal();
        if (window.fdaiWarRoom) window.fdaiWarRoom.syncCounts();
        return true;
      },
      clear() {
        writeChecklist([]);
        renderChecklistModal();
        if (window.fdaiWarRoom) window.fdaiWarRoom.syncCounts();
      },
      openModal() {
        if (!chkBd) {
          chkBd = document.createElement("div");
          chkBd.id = "fdaiChecklistBackdrop";
          chkBd.className = "fdai-kbd-backdrop";
          chkBd.hidden = true;
          const modal = document.createElement("div");
          modal.className = "fdai-diag-modal";
          modal.setAttribute("role", "dialog");
          modal.setAttribute("aria-modal", "true");
          modal.setAttribute("aria-labelledby", "fdaiChkTitle");
          const head = document.createElement("div");
          head.className = "fdai-kbd-head";
          const h3 = document.createElement("h3");
          h3.id = "fdaiChkTitle";
          h3.textContent = tUi("운영 체크리스트", "Runbook Checklist");
          const sum = document.createElement("span");
          sum.id = "fdaiChecklistSummary";
          sum.className = "fdai-activity-meta";
          const closeBtn = document.createElement("button");
          closeBtn.type = "button";
          closeBtn.className = "cs-btn cs-btn-sm";
          closeBtn.textContent = tUi("닫기 (Esc)", "Close (Esc)");
          closeBtn.addEventListener("click", () => { chkBd.hidden = true; });
          const right = document.createElement("div");
          right.className = "toolbar-inline";
          right.append(sum, closeBtn);
          head.append(h3, right);
          const form = document.createElement("form");
          form.noValidate = true;
          form.style.cssText = "display:flex;gap:8px";
          const inp = document.createElement("input");
          inp.type = "text";
          inp.id = "fdaiChecklistInput";
          inp.className = "cs-input";
          inp.maxLength = 160;
          inp.style.flex = "1";
          inp.setAttribute("aria-label", tUi("체크리스트 항목 입력", "Checklist item"));
          inp.placeholder = tUi("점검할 운영 항목을 입력하고 Enter...", "Add an operational check and press Enter...");
          const addBtn = document.createElement("button");
          addBtn.type = "submit";
          addBtn.className = "cs-btn cs-btn-sm";
          addBtn.textContent = tUi("추가", "Add");
          form.append(inp, addBtn);
          form.addEventListener("submit", (e) => {
            e.preventDefault();
            if (inp.value.trim()) {
              window.fdaiRunbookChecklist.add(inp.value.trim());
              inp.value = "";
            }
          });
          const body = document.createElement("div");
          body.id = "fdaiChecklistBody";
          body.className = "fdai-checklist-list";
          modal.append(head, form, body);
          chkBd.appendChild(modal);
          chkBd.addEventListener("click", (e) => { if (e.target === chkBd) chkBd.hidden = true; });
          document.body.appendChild(chkBd);
        }
        if (!chkBd.hidden) { chkBd.hidden = true; return; }
        renderChecklistModal();
        chkBd.hidden = false;
        document.getElementById("fdaiChecklistInput")?.focus();
      },
    };

    // W7-011: Append Runbook Checklist section into Shift Handover markdown
    if (window.fdaiShiftHandover) {
      const origGen = window.fdaiShiftHandover.generateMarkdown.bind(window.fdaiShiftHandover);
      window.fdaiShiftHandover.generateMarkdown = () => {
        const base = origGen();
        const items = window.fdaiRunbookChecklist.list();
        const prog = window.fdaiRunbookChecklist.progress();
        const lines = [
          "",
          `## 5. Runbook Checklist (${prog.done}/${prog.total} · ${prog.pct}%)`,
          ...(items.length ? items.map((x) => `- [${x.done ? "x" : " "}] ${x.title}`) : ["- (No checklist items)"]),
        ];
        return redactMarkdownSecrets(base.trimEnd() + "\n" + lines.join("\n") + "\n");
      };
    }

    // W7-004 & W7-012: Global On-Call War Room Bar (Ctrl+Shift+W, Calm Slate neutral, pagehide timer cleanup)
    const WARROOM_KEY = "fdai_war_room_v1";
    let warBar = null;
    let warClockId = null;
    const ensureWarBar = () => {
      if (warBar) return warBar;
      warBar = document.createElement("div");
      warBar.id = "fdaiWarRoomBar";
      warBar.className = "fdai-warroom-bar";
      warBar.setAttribute("role", "region");
      warBar.setAttribute("aria-label", tUi("온콜 워룸 상단 바", "On-Call War Room Bar"));
      warBar.hidden = true;
      const left = document.createElement("div");
      left.className = "fdai-warroom-group";
      const tag = document.createElement("span");
      tag.className = "cs-badge tone-neutral";
      tag.textContent = tUi("온콜 워룸", "War Room");
      const clock = document.createElement("strong");
      clock.id = "fdaiWarClock";
      clock.className = "cell-mono";
      const stats = document.createElement("span");
      stats.id = "fdaiWarStats";
      left.append(tag, clock, stats);
      const right = document.createElement("div");
      right.className = "fdai-warroom-group";
      const mkLink = (lbl, href) => {
        const a = document.createElement("a");
        a.className = "cs-btn cs-btn-sm";
        a.href = href;
        a.textContent = lbl;
        return a;
      };
      const chkBtn = document.createElement("button");
      chkBtn.type = "button";
      chkBtn.className = "cs-btn cs-btn-sm";
      chkBtn.textContent = tUi("체크리스트", "Checklist");
      chkBtn.addEventListener("click", () => window.fdaiRunbookChecklist.openModal());
      const hoBtn = document.createElement("button");
      hoBtn.type = "button";
      hoBtn.className = "cs-btn cs-btn-sm";
      hoBtn.textContent = tUi("핸드오버 (.md)", "Handover (.md)");
      hoBtn.addEventListener("click", () => window.fdaiShiftHandover.download());
      const exitBtn = document.createElement("button");
      exitBtn.type = "button";
      exitBtn.className = "cs-btn cs-btn-sm";
      exitBtn.textContent = tUi("종료", "Exit");
      exitBtn.addEventListener("click", () => window.fdaiWarRoom.disable());
      right.append(mkLink(tUi("장애 대응", "Incidents"), "/operations/incidents"), mkLink(tUi("승인 요청", "Approvals"), "/operations/hil-queue"), chkBtn, hoBtn, exitBtn);
      warBar.append(left, right);
      const topbar = document.getElementById("fdaiTopbar");
      if (topbar && topbar.parentElement) topbar.insertAdjacentElement("afterend", warBar);
      else document.body.insertBefore(warBar, document.body.firstChild);
      return warBar;
    };
    const updateWarClock = () => {
      const c = document.getElementById("fdaiWarClock");
      if (c) c.textContent = window.fdaiTimezone.format(Date.now(), { timeOnly: true });
    };
    window.fdaiWarRoom = {
      isActive() { return document.getElementById("fdaiShellRoot")?.getAttribute("data-war-room") === "1"; },
      syncCounts() {
        const s = document.getElementById("fdaiWarStats");
        if (!s) return;
        const unread = window.fdaiNotifications ? window.fdaiNotifications.unreadCount() : 0;
        const prog = window.fdaiRunbookChecklist.progress();
        s.textContent = tUi(`미읽음 알림 ${unread}건 · 체크리스트 ${prog.done}/${prog.total}`, `${unread} unread · Checklist ${prog.done}/${prog.total}`);
      },
      enable(opts) {
        ensureWarBar().hidden = false;
        document.getElementById("fdaiShellRoot")?.setAttribute("data-war-room", "1");
        try { localStorage.setItem(WARROOM_KEY, "1"); } catch (_e) {}
        updateWarClock();
        this.syncCounts();
        if (!warClockId) warClockId = window.setInterval(() => { if (document.visibilityState !== "hidden") updateWarClock(); }, 1000);
        if (!(opts && opts.silent)) {
          window.fdaiPushActivity(tUi("온콜 워룸 활성화", "War Room Enabled"), panelFromLocation());
          window.fdaiToast(tUi("온콜 워룸 상단 바가 활성화되었습니다.", "On-Call War Room bar enabled."));
        }
        return true;
      },
      disable() {
        if (warBar) warBar.hidden = true;
        document.getElementById("fdaiShellRoot")?.removeAttribute("data-war-room");
        try { localStorage.removeItem(WARROOM_KEY); } catch (_e) {}
        if (warClockId) { window.clearInterval(warClockId); warClockId = null; }
        return false;
      },
      toggle() { return this.isActive() ? this.disable() : this.enable(); },
    };
    window.addEventListener("pagehide", () => { if (warClockId) { window.clearInterval(warClockId); warClockId = null; } });
    try {
      // War Room bar retired (Option A): clear any stale persisted flag and attribute on load.
      localStorage.removeItem(WARROOM_KEY);
      document.getElementById("fdaiShellRoot")?.removeAttribute("data-war-room");
    } catch (_e) {}

    // W7-013: Extend workspaceProfile with runbook_checklist & war_room
    if (window.fdaiWorkspaceProfile) {
      const origSnapW6 = window.fdaiWorkspaceProfile.buildSnapshot.bind(window.fdaiWorkspaceProfile);
      const origImpW6 = window.fdaiWorkspaceProfile.importProfile.bind(window.fdaiWorkspaceProfile);
      window.fdaiWorkspaceProfile.buildSnapshot = () => Object.assign(origSnapW6(), {
        war_room: window.fdaiWarRoom.isActive(),
        runbook_checklist: window.fdaiRunbookChecklist.list(),
      });
      window.fdaiWorkspaceProfile.importProfile = (raw) => {
        const res = origImpW6(raw);
        if (res && res.ok) {
          try {
            const p = typeof raw === "string" ? JSON.parse(raw) : raw;
            if (p && typeof p.war_room === "boolean") {
              if (p.war_room) window.fdaiWarRoom.enable({ silent: true });
              else window.fdaiWarRoom.disable();
            }
            if (p && Array.isArray(p.runbook_checklist)) {
              const safeChk = p.runbook_checklist
                .filter((x) => x && typeof x.id === "string" && typeof x.title === "string")
                .slice(0, 40)
                .map((x) => ({ id: x.id.slice(0, 32), title: x.title.slice(0, 160), href: typeof x.href === "string" && x.href.startsWith("/") && !/^\/[\t\r\n]*[\\/]/.test(x.href) ? x.href : "/", done: Boolean(x.done), createdAt: String(x.createdAt || "") }));
              writeChecklist(safeChk);
            }
          } catch (_e) {}
        }
        return res;
      };
    }

    document.addEventListener("keydown", (e) => {
      if (e.key === "Escape") {
        if (chkBd && !chkBd.hidden) { e.preventDefault(); chkBd.hidden = true; return; }
        if (storBd && !storBd.hidden) { e.preventDefault(); storBd.hidden = true; return; }
        if (clipBd && !clipBd.hidden) { e.preventDefault(); clipBd.hidden = true; return; }
      }
      if ((e.ctrlKey || e.metaKey) && e.shiftKey) {
        const k = String(e.key || "").toLowerCase();
        if (k === "l" && !isTypingTarget(e.target)) { e.preventDefault(); window.fdaiRunbookChecklist.openModal(); }
      }
    });

    // === FDAI Console v1 Wave 8 Perfection & Elegance Runtime (W8-021..W8-029) ===
    (() => {
      // W8-027: Global screen-reader polite live announcer
      const ensureAnnouncer = () => {
        let node = document.getElementById("fdaiSrAnnouncer");
        if (!node && document.body) {
          node = document.createElement("div");
          node.id = "fdaiSrAnnouncer";
          node.className = "fdai-sr-announcer";
          node.setAttribute("role", "status");
          node.setAttribute("aria-live", "polite");
          node.setAttribute("aria-atomic", "true");
          document.body.appendChild(node);
        }
        return node;
      };
      let w8AnnounceClearId = null;
      window.fdaiAnnounce = function fdaiAnnounce(message) {
        const msg = String(message || "").trim();
        if (!msg) return;
        const node = ensureAnnouncer();
        if (!node) return;
        node.textContent = "";
        window.requestAnimationFrame(() => {
          node.textContent = msg;
        });
        if (w8AnnounceClearId) window.clearTimeout(w8AnnounceClearId);
        w8AnnounceClearId = window.setTimeout(() => {
          if (node) node.textContent = "";
        }, 4000);
      };

      // W8-026: DOM-only Empty State & Copy Chip factories (zero innerHTML)
      window.fdaiEmptyState = {
        create(opts) {
          const cfg = opts || {};
          const wrap = document.createElement("div");
          wrap.className = cfg.error ? "fdai-error-recover" : "fdai-empty-elegant";
          wrap.setAttribute("role", cfg.error ? "alert" : "status");
          const title = document.createElement("p");
          title.className = cfg.error ? "fdai-error-recover-title" : "fdai-empty-elegant-title";
          title.textContent = cfg.title || tUi("아직 수집되지 않은 항목", "No measured items yet");
          wrap.appendChild(title);
          if (cfg.description) {
            const desc = document.createElement("p");
            desc.className = cfg.error ? "fdai-error-recover-desc" : "fdai-empty-elegant-desc";
            desc.textContent = String(cfg.description);
            wrap.appendChild(desc);
          }
          if (typeof cfg.onRetry === "function") {
            const btn = document.createElement("button");
            btn.type = "button";
            btn.className = "cs-btn cs-btn-sm";
            btn.textContent = cfg.retryLabel || tUi("다시 조회", "Retry");
            btn.addEventListener("click", cfg.onRetry);
            wrap.appendChild(btn);
          }
          return wrap;
        },
      };

      window.fdaiCopyChip = {
        create(opts) {
          const cfg = opts || {};
          const btn = document.createElement("button");
          btn.type = "button";
          btn.className = "fdai-copy-chip";
          const val = String(cfg.value || "");
          btn.setAttribute("data-copy-value", val);
          btn.setAttribute("aria-label", cfg.ariaLabel || tUi("값 복사", "Copy value"));
          btn.textContent = cfg.label || val;
          return btn;
        },
      };
      document.addEventListener("click", (ev) => {
        const target = ev.target && ev.target.closest ? ev.target.closest(".fdai-copy-chip[data-copy-value]") : null;
        if (!target) return;
        const val = target.getAttribute("data-copy-value") || "";
        if (!val) return;
        if (typeof window.fdaiCopyText === "function") {
          window.fdaiCopyText(val, tUi("식별자를 클립보드에 복사했습니다.", "Copied identifier to clipboard."));
        } else if (navigator.clipboard && navigator.clipboard.writeText) {
          navigator.clipboard.writeText(val).catch(() => {});
        }
        target.classList.add("is-copied");
        window.fdaiAnnounce(tUi("복사되었습니다.", "Copied to clipboard."));
        window.setTimeout(() => target.classList.remove("is-copied"), 1500);
      });

      // W8-021: Global Keyboard Table Row Navigation (j / k / Enter / Home / End / Esc)
      let w8ActiveTableRow = null;
      const isRowVisible = (tr) => {
        if (!tr || !tr.isConnected) return false;
        const panel = tr.closest(".panel-view, section[data-panel], [data-panel-view]");
        if (panel && (panel.hidden || panel.classList.contains("hidden") || getComputedStyle(panel).display === "none")) return false;
        const rect = tr.getBoundingClientRect();
        return rect.width > 0 && rect.height > 0;
      };
      const collectNavRows = () => {
        const explicit = Array.from(document.querySelectorAll("tbody tr[data-fdai-nav-row='1']")).filter(isRowVisible);
        if (explicit.length > 0) return explicit;
        return Array.from(document.querySelectorAll(".table-wrap table tbody tr, table.cs-table tbody tr")).filter(isRowVisible);
      };
      const focusTableRow = (row) => {
        if (w8ActiveTableRow && w8ActiveTableRow !== row) w8ActiveTableRow.classList.remove("fdai-row-focused");
        w8ActiveTableRow = row || null;
        if (!w8ActiveTableRow) return false;
        w8ActiveTableRow.classList.add("fdai-row-focused");
        if (!w8ActiveTableRow.hasAttribute("tabindex")) w8ActiveTableRow.setAttribute("tabindex", "0");
        try { w8ActiveTableRow.scrollIntoView({ block: "nearest", behavior: "auto" }); } catch (_e) {}
        try { w8ActiveTableRow.focus({ preventScroll: true }); } catch (_e) {}
        return true;
      };
      window.fdaiTableNav = {
        step(delta) {
          const rows = collectNavRows();
          if (rows.length === 0) return false;
          const idx = w8ActiveTableRow ? rows.indexOf(w8ActiveTableRow) : -1;
          const nextIdx = idx < 0 ? (delta > 0 ? 0 : rows.length - 1) : Math.max(0, Math.min(rows.length - 1, idx + delta));
          return focusTableRow(rows[nextIdx]);
        },
        focusFirst() {
          const rows = collectNavRows();
          return rows.length > 0 ? focusTableRow(rows[0]) : false;
        },
        focusLast() {
          const rows = collectNavRows();
          return rows.length > 0 ? focusTableRow(rows[rows.length - 1]) : false;
        },
        activate() {
          if (!w8ActiveTableRow || !w8ActiveTableRow.isConnected) return false;
          const primary = w8ActiveTableRow.querySelector("button:not(:disabled), a[href]");
          if (primary) { primary.click(); return true; }
          w8ActiveTableRow.click();
          return true;
        },
        clear() {
          if (w8ActiveTableRow) w8ActiveTableRow.classList.remove("fdai-row-focused");
          w8ActiveTableRow = null;
        },
        getActiveRow: () => w8ActiveTableRow,
      };

      // W8-022: Two-Stroke Domain Quick Chords (g + o/p/a/g/e/c/l/s)
      const CHORD_ROUTES = [
        { key: "o", labelKo: "전체 현황", labelEn: "Overview", path: "/overview/dashboard" },
        { key: "p", labelKo: "운영", labelEn: "Operations", path: "/operations/live" },
        { key: "a", labelKo: "에이전트", labelEn: "Agents", path: "/agents" },
        { key: "g", labelKo: "거버넌스", labelEn: "Governance", path: "/governance/rules" },
        { key: "e", labelKo: "감사 · 이력", labelEn: "Evidence", path: "/evidence/audit" },
        { key: "c", labelKo: "채팅", labelEn: "Chat", path: "/chat" },
        { key: "l", labelKo: "실험실", labelEn: "Labs", path: "/labs" },
        { key: "s", labelKo: "설정", labelEn: "Settings", path: "/settings/general" },
      ];
      let w8ChordArmed = false;
      let w8ChordTimerId = null;
      let w8ChordHud = null;
      const ensureChordHud = () => {
        if (w8ChordHud && w8ChordHud.isConnected) return w8ChordHud;
        if (!document.body) return null;
        const hud = document.createElement("div");
        hud.id = "fdaiChordHud";
        hud.className = "fdai-chord-hud";
        hud.hidden = true;
        hud.setAttribute("role", "status");
        const head = document.createElement("div");
        head.style.fontWeight = "600";
        head.textContent = tUi("빠른 도메인 이동 (g + 키)", "Quick Domain Jump (g + key)");
        hud.appendChild(head);
        const grid = document.createElement("div");
        grid.className = "fdai-chord-grid";
        for (const item of CHORD_ROUTES) {
          const row = document.createElement("div");
          row.className = "fdai-chord-item";
          const k = document.createElement("kbd");
          k.className = "fdai-chord-key";
          k.textContent = item.key;
          const lbl = document.createElement("span");
          lbl.textContent = tUi(item.labelKo, item.labelEn);
          row.appendChild(k);
          row.appendChild(lbl);
          grid.appendChild(row);
        }
        hud.appendChild(grid);
        document.body.appendChild(hud);
        w8ChordHud = hud;
        return hud;
      };
      const disarmChord = () => {
        w8ChordArmed = false;
        if (w8ChordTimerId) { window.clearTimeout(w8ChordTimerId); w8ChordTimerId = null; }
        if (w8ChordHud) w8ChordHud.hidden = true;
      };
      window.fdaiQuickChord = {
        routes: CHORD_ROUTES.slice(),
        arm() {
          w8ChordArmed = true;
          const hud = ensureChordHud();
          if (hud) hud.hidden = false;
          if (w8ChordTimerId) window.clearTimeout(w8ChordTimerId);
          w8ChordTimerId = window.setTimeout(disarmChord, 1900);
        },
        disarm: disarmChord,
        isArmed: () => w8ChordArmed,
      };

      // W8-023: Smart Relative Time auto-updater (<time data-fdai-reltime="...">)
      const formatRelativeTimeKoEn = (isoStr) => {
        const ts = Date.parse(String(isoStr || ""));
        if (!Number.isFinite(ts)) return null;
        const diffSec = Math.round((Date.now() - ts) / 1000);
        if (Math.abs(diffSec) < 45) return tUi("방금 전", "just now");
        const absMin = Math.round(Math.abs(diffSec) / 60);
        if (absMin < 60) return diffSec >= 0 ? tUi(`${absMin}분 전`, `${absMin}m ago`) : tUi(`${absMin}분 후`, `in ${absMin}m`);
        const absHr = Math.round(absMin / 60);
        if (absHr < 24) return diffSec >= 0 ? tUi(`${absHr}시간 전`, `${absHr}h ago`) : tUi(`${absHr}시간 후`, `in ${absHr}h`);
        const absDay = Math.round(absHr / 24);
        return diffSec >= 0 ? tUi(`${absDay}일 전`, `${absDay}d ago`) : tUi(`${absDay}일 후`, `in ${absDay}d`);
      };
      const refreshRelTimes = () => {
        const nodes = document.querySelectorAll("[data-fdai-reltime]");
        for (const el of nodes) {
          const iso = el.getAttribute("data-fdai-reltime") || el.getAttribute("datetime") || "";
          const label = formatRelativeTimeKoEn(iso);
          if (!label) continue;
          if (el.textContent !== label) el.textContent = label;
          const exact = window.fdaiTimezone && typeof window.fdaiTimezone.format === "function" ? window.fdaiTimezone.format(iso) : iso;
          if (exact && el.getAttribute("title") !== exact) el.setAttribute("title", exact);
        }
      };
      window.fdaiRelTime = {
        refresh: refreshRelTimes,
        format: formatRelativeTimeKoEn,
      };
      refreshRelTimes();

      // W8-024: Connection Resilience & Offline Recovery Guard
      let w8ConnBanner = null;
      const ensureConnBanner = () => {
        if (w8ConnBanner && w8ConnBanner.isConnected) return w8ConnBanner;
        const topbar = document.querySelector(".topbar");
        if (!topbar || !topbar.parentNode) return null;
        const bar = document.createElement("div");
        bar.id = "fdaiConnBanner";
        bar.className = "fdai-conn-banner";
        bar.hidden = true;
        bar.setAttribute("role", "status");
        bar.setAttribute("aria-live", "polite");
        const left = document.createElement("div");
        left.style.display = "inline-flex";
        left.style.alignItems = "center";
        left.style.gap = "8px";
        const dot = document.createElement("span");
        dot.className = "fdai-conn-dot";
        dot.setAttribute("aria-hidden", "true");
        const msg = document.createElement("span");
        msg.id = "fdaiConnMsg";
        left.appendChild(dot);
        left.appendChild(msg);
        const retry = document.createElement("button");
        retry.type = "button";
        retry.className = "cs-btn cs-btn-xs";
        retry.textContent = tUi("지금 다시 연결", "Reconnect now");
        retry.addEventListener("click", () => { window.fdaiConnectionGuard.checkNow(); });
        bar.appendChild(left);
        bar.appendChild(retry);
        topbar.parentNode.insertBefore(bar, topbar.nextSibling);
        w8ConnBanner = bar;
        return bar;
      };
      const setConnBannerState = (state, message) => {
        const bar = ensureConnBanner();
        if (!bar) return;
        const msgEl = document.getElementById("fdaiConnMsg");
        bar.setAttribute("data-state", state);
        if (state === "online") {
          bar.hidden = true;
        } else {
          if (msgEl) msgEl.textContent = message;
          bar.hidden = false;
        }
      };
      window.fdaiConnectionGuard = {
        getState: () => (navigator.onLine ? "online" : "offline"),
        setState: setConnBannerState,
        async checkNow() {
          try {
            const res = await fetch("/healthz", { cache: "no-store" });
            if (res.ok) {
              setConnBannerState("online", "");
              window.fdaiAnnounce(tUi("콘솔 서버 연결이 정상입니다.", "Console server connection is healthy."));
              if (typeof window.fdaiToast === "function") window.fdaiToast(tUi("콘솔 서버 연결 정상", "Console server connected"));
              return true;
            }
          } catch (_e) {}
          setConnBannerState("degraded", tUi("콘솔 서버와 연결이 일시적으로 불안정합니다. 자동 재연결을 시도합니다.", "Connection to console server is degraded. Retrying automatically."));
          return false;
        },
      };
      window.addEventListener("offline", () => {
        setConnBannerState("offline", tUi("네트워크 오프라인 상태입니다. 연결이 복구되면 자동으로 동기화됩니다.", "You are offline. Live updates will resume automatically."));
        window.fdaiAnnounce(tUi("네트워크 연결이 끊어졌습니다.", "Network offline."));
      });
      window.addEventListener("online", () => {
        setConnBannerState("online", "");
        window.fdaiAnnounce(tUi("네트워크 연결이 복구되었습니다.", "Network connection restored."));
      });
      window.addEventListener("fdai:connection-state", (ev) => {
        const d = (ev && ev.detail) || {};
        if (d.state === "degraded") {
          setConnBannerState("degraded", d.message || tUi("실시간 스트림 재연결 중입니다.", "Reconnecting live stream."));
        } else if (d.state === "online") {
          setConnBannerState("online", "");
        }
      });

      // W8-028: Recent Panels MRU History (up to 8 entries)
      const RECENT_PANELS_KEY = "fdai-console-recent-panels-v8";
      const readRecentPanels = () => {
        try {
          const raw = JSON.parse(localStorage.getItem(RECENT_PANELS_KEY) || "[]");
          return Array.isArray(raw) ? raw.filter((x) => x && typeof x.path === "string" && x.path.startsWith("/") && !/^\/[\t\r\n]*[\\/]/.test(x.path)).slice(0, 8) : [];
        } catch (_e) { return []; }
      };
      const recordCurrentPanelVisit = () => {
        try {
          const path = location.pathname;
          if (!path || !path.startsWith("/") || /^\/[\t\r\n]*[\\/]/.test(path)) return;
          const title = (document.querySelector(".page-title, h1")?.textContent || document.title || path).trim().slice(0, 80);
          const list = readRecentPanels().filter((x) => x.path !== path);
          list.unshift({ path, title, visitedAt: new Date().toISOString() });
          localStorage.setItem(RECENT_PANELS_KEY, JSON.stringify(list.slice(0, 8)));
        } catch (_e) {}
      };
      recordCurrentPanelVisit();
      window.fdaiRecentPanels = {
        list: readRecentPanels,
        record: recordCurrentPanelVisit,
        openModal() {
          const items = readRecentPanels();
          if (items.length === 0) {
            if (typeof window.fdaiToast === "function") window.fdaiToast(tUi("최근 방문 기록이 없습니다.", "No recent panel visits yet."));
            return;
          }
          let bd = document.getElementById("fdaiRecentPanelsModal");
          if (!bd) {
            bd = document.createElement("div");
            bd.id = "fdaiRecentPanelsModal";
            bd.className = "fdai-modal-backdrop";
            const dlg = document.createElement("section");
            dlg.className = "fdai-modal";
            dlg.setAttribute("role", "dialog");
            dlg.setAttribute("aria-modal", "true");
            const h = document.createElement("h3");
            h.textContent = tUi("최근 방문 패널 (MRU)", "Recently Visited Panels");
            const ul = document.createElement("div");
            ul.id = "fdaiRecentPanelsList";
            ul.className = "fdai-checklist-list";
            const closeBtn = document.createElement("button");
            closeBtn.type = "button";
            closeBtn.className = "cs-btn cs-btn-sm";
            closeBtn.style.marginTop = "12px";
            closeBtn.textContent = tUi("닫기", "Close");
            closeBtn.addEventListener("click", () => { bd.hidden = true; });
            dlg.appendChild(h);
            dlg.appendChild(ul);
            dlg.appendChild(closeBtn);
            bd.appendChild(dlg);
            bd.addEventListener("click", (ev) => { if (ev.target === bd) bd.hidden = true; });
            document.body.appendChild(bd);
          }
          const ul = document.getElementById("fdaiRecentPanelsList");
          if (ul) {
            ul.textContent = "";
            for (const it of items) {
              const a = document.createElement("a");
              a.className = "fdai-checklist-item";
              a.href = it.path;
              const left = document.createElement("span");
              left.textContent = it.title || it.path;
              const right = document.createElement("time");
              right.setAttribute("data-fdai-reltime", it.visitedAt || "");
              right.textContent = formatRelativeTimeKoEn(it.visitedAt) || it.path;
              a.appendChild(left);
              a.appendChild(right);
              ul.appendChild(a);
            }
          }
          bd.hidden = false;
        },
      };
