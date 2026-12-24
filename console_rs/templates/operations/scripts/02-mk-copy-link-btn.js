    function mkCopyLinkBtn(panelId, itemId) {
      return domEl("button", {
        type: "button",
        className: "cs-btn cs-btn-sm",
        attrs: { "data-action-surface": "copy" },
        text: "링크 복사",
        on: {
          click: (ev) => {
            if (itemId) reflectSelectedItemUrl(itemId);
            const shareUrl = itemId
              ? new URL(buildPanelItemUrl(panelId, itemId), location.origin).href
              : location.href;
            if (navigator.clipboard?.writeText) navigator.clipboard.writeText(shareUrl).catch((_e) => { window.__fdaiReportDiag?.("operations", _e); });
            flashBtnFeedback(ev.currentTarget, "복사됨 ✓", 1800);
            showToast("현재 항목의 고유 URL을 복사했습니다.");
          },
        },
      });
    }

    function matchesDeepLinkToken(query, candidates) {
      const q = String(query || "").trim().toLowerCase();
      if (!q) return false;
      const qNorm = q.replace(/^(audit-|seq-|hil-|inc-|#)/i, "");
      for (const raw of (candidates || [])) {
        if (raw == null) continue;
        const c = String(raw).trim().toLowerCase();
        if (!c) continue;
        if (c === q || c === qNorm) return true;
        const cNorm = c.replace(/^(audit-|seq-|hil-|inc-|#)/i, "");
        if (cNorm && (cNorm === q || cNorm === qNorm)) return true;
        if (q.length >= 4 && c.includes(q)) return true;
        if (qNorm.length >= 4 && c.includes(qNorm)) return true;
      }
      return false;
    }

    function clearDeepLinkNotFound(panelId) {
      const panel = document.querySelector(`.panel-view[data-panel-id="${panelId}"]`);
      if (!panel) return;
      panel.querySelector("[data-deeplink-not-found]")?.remove();
    }

    function showDeepLinkNotFound(panelId, missingId) {
      const panel = document.querySelector(`.panel-view[data-panel-id="${panelId}"]`);
      if (!panel || !missingId) return;
      clearDeepLinkNotFound(panelId);
      const panelTitle = panel.getAttribute("data-panel-title") || panelId;
      const msg = panelId === "hil-queue"
        ? `지정한 항목(${missingId})을 현재 승인 대기열에서 찾지 못했습니다. 이미 처리·만료되었거나 다른 운영 화면의 항목일 수 있습니다.`
        : `지정한 항목(${missingId})을 현재 ${panelTitle} 목록에서 찾지 못했습니다. 최근 관측 범위를 벗어났거나 다른 화면의 항목일 수 있습니다.`;
      const banner = mkEmptyBox(
        `요청한 항목을 찾을 수 없음 (${missingId})`,
        msg,
        [
          domEl(
            "div",
            { className: "toolbar-inline" },
            domEl("a", { className: "cs-btn cs-btn-sm cs-btn-accent", href: buildSafeAuditHref(missingId, missingId), attrs: { "data-action-surface": "navigate" }, text: "운영 이력에서 찾기" }),
            domEl("button", {
              type: "button",
              className: "cs-btn cs-btn-sm",
              attrs: { "data-action-surface": "none" },
              text: "선택 해제",
              on: { click: () => { clearSelectedItemUrl(); clearDeepLinkNotFound(panelId); } },
            })
          ),
        ]
      );
      banner.setAttribute("data-deeplink-not-found", "1");
      panel.prepend(banner);
    }

    const opsPendingConfirms = new WeakSet();
    const opsPendingConfirmScopes = new WeakSet();
    const opsPaintedCode = new WeakMap();

    function setOpsActionHint(button, kind, impact) {
      if (!button) return;
      button.setAttribute("data-ops-action-kind", kind);
      button.setAttribute("data-ut-title", kind === "write" ? "대상·영향 확인 후 요청" : "조회·초안 검토 (즉시 리소스 변경 없음)");
      button.setAttribute("data-ut-body", impact);
      if (kind === "write") button.setAttribute("data-no-float-open", "true");
    }

    function confirmOpsAction({ button, target, impact, reason = "", snapshot = () => "", liveOnly = false }) {
      if (!button || opsPendingConfirms.has(button)) return Promise.resolve(false);
      if (!button.isConnected) {
        showToast("화면이 갱신되어 요청을 확인할 수 없습니다. 현재 항목에서 다시 검토해 주세요.");
        return Promise.resolve(false);
      }
      if (liveOnly && !isLiveDataMode()) {
        showToast("Sample 모드에서는 실제 작업을 요청할 수 없습니다.");
        return Promise.resolve(false);
      }
      const panel = button.closest(".panel-view");
      const scope = button.closest("form") || panel || button.parentElement;
      if (opsPendingConfirmScopes.has(scope)) {
        showToast("이 화면에서 다른 요청을 확인 중입니다. 먼저 확인하거나 취소해 주세요.");
        return Promise.resolve(false);
      }
      const initial = `${isLiveDataMode()}:${activePanelId()}:${snapshot()}`;
      const wasDisabled = button.disabled;
      const bar = domEl("div", { className: "adv-inline-confirm", attrs: { role: "group", "aria-label": "작업 요청 최종 확인", "data-no-float-open": "true" } });
      const title = domEl("strong", { text: `대상 확인: ${target}` });
      const description = domEl("p", { className: "ops-muted", text: `${impact}${reason ? ` 사유: ${reason}` : ""}${isLiveDataMode() ? "" : " Sample 시연이며 실제 원장·리소스는 변경하지 않습니다."}` });
      const proceed = domEl("button", { type: "button", className: "cs-btn cs-btn-accent", attrs: { "data-action-surface": "modal", "data-action-risk": "write" }, text: "확인 후 요청" });
      const cancel = domEl("button", { type: "button", className: "cs-btn", attrs: { "data-action-surface": "none" }, text: "취소" });
      setOpsActionHint(proceed, "write", impact);
      const actions = domEl("div", { className: "adv-inline-confirm-actions" }, proceed, cancel);
      bar.append(domEl("div", { className: "adv-inline-confirm-head" }, title, actions), description);
      button.parentElement.insertAdjacentElement("afterend", bar);
      button.disabled = true;
      opsPendingConfirms.add(button);
      opsPendingConfirmScopes.add(scope);
      return new Promise((resolve) => {
        let settled = false;
        const finish = (approved, notice = "") => {
          if (settled) return;
          settled = true;
          clearTimeout(timer);
          scope.removeEventListener("input", invalidate);
          scope.removeEventListener("change", invalidate);
          window.removeEventListener("fdai:panelchange", invalidate);
          window.removeEventListener("fdai:data-mode-change", invalidate);
          window.removeEventListener("popstate", invalidate);
          document.removeEventListener("keydown", cancelOnEscape);
          bar.remove();
          opsPendingConfirms.delete(button);
          opsPendingConfirmScopes.delete(scope);
          button.disabled = wasDisabled;
          if (notice) showToast(notice);
          if (button.isConnected) button.focus();
          resolve(approved);
        };
        const invalidate = () => finish(false, "입력·대상·모드가 변경되어 확인을 취소했습니다.");
        const cancelOnEscape = (event) => { if (event.key === "Escape") finish(false); };
        const timer = setTimeout(() => finish(false, "확인 유효 시간이 지났습니다. 대상을 다시 확인해 주세요."), 120000);
        scope.addEventListener("input", invalidate);
        scope.addEventListener("change", invalidate);
        window.addEventListener("fdai:panelchange", invalidate);
        window.addEventListener("fdai:data-mode-change", invalidate);
        window.addEventListener("popstate", invalidate);
        document.addEventListener("keydown", cancelOnEscape);
        cancel.addEventListener("click", () => finish(false));
        proceed.addEventListener("click", () => {
          const current = `${isLiveDataMode()}:${activePanelId()}:${snapshot()}`;
          if (!button.isConnected || button.closest("[hidden]") || panel?.hidden || current !== initial) {
            finish(false, "대상이나 입력이 변경되었습니다. 다시 확인해 주세요.");
            return;
          }
          finish(true);
        });
        proceed.focus();
      });
    }

    function createOpsCodeBlock(source, lang, title, opts) {
      const cb = window.FdaiCodeBlock || window.fdaiCodeHighlight;
      if (cb?.createBlock) {
        return cb.createBlock(source, lang, Object.assign({ title }, opts || {}));
      }
      return domEl("div", null, domEl("p", { text: "구문 표시기 미연결: 원본 코드만 표시합니다." }), domEl("pre", { text: source }));
    }

    function enhanceOpsPresentation(root) {
      if (!root?.querySelectorAll) return;
      const cb = window.FdaiCodeBlock || window.fdaiCodeHighlight;
      if (cb?.enhanceAll) {
        cb.enhanceAll(root);
      }
      if (cb?.paint || cb?.highlightElement) {
        root.querySelectorAll("pre, .cs-source-code, .diff-line-del, .diff-line-add").forEach((node) => {
          if (node.closest(".cs-code-block") && (node.dataset.hlDone === "1" || node.classList.contains("ed-hl"))) return;
          // Already painted. The translator may have changed the text since, and painting that would lose the Korean original.
          if (node.matches(".diff-line-del, .diff-line-add") && node.querySelector(':scope > span[class^="hl-"]')) return;
          const source = node.textContent || "";
          if (!source || opsPaintedCode.get(node) === source) return;
          if (node.dataset.hlDone === "1" && node.dataset.hlSourceLen === String(source.length) && node.querySelector('span[class^="hl-"]')) {
            opsPaintedCode.set(node, source);
            return;
          }
          const rawHint = node.getAttribute("data-code-lang") || node.getAttribute("data-ops-code-lang")
            || (node.matches(".diff-line-del, .diff-line-add") ? "diff" : "");
          const hint = rawHint === "log" ? "prompt" : rawHint;
          if (node.tagName === "PRE") {
            const showLineNumbers = source.split("\n").length >= 3;
            if (cb.highlightElement) {
              cb.highlightElement(node, hint, { inline: true, lineNumbers: showLineNumbers });
            } else {
              const code = domEl("code");
              cb.paint(code, source, hint, { lineNumbers: showLineNumbers });
              node.replaceChildren(code);
              node.classList.add("cs-code-pre", "ed-hl");
              if (showLineNumbers) node.classList.add("has-lines");
              node.dataset.hlDone = "1";
            }
            node.dataset.hlSourceLen = String(source.length);
          } else if (cb.paint) {
            cb.paint(node, source, hint, { lineNumbers: false });
            node.classList.add("ed-hl");
          }
          opsPaintedCode.set(node, source);
        });
      }
      root.querySelectorAll("button").forEach((button) => {
        if (!button.hasAttribute("data-ops-action-kind") && !button.hasAttribute("data-ut-body")) {
          setOpsActionHint(button, "read", "화면 보기·필터·복사·초안 검토 기능입니다. 클릭해도 실제 리소스를 즉시 변경하지 않습니다.");
        }
      });
    }

    window.fdaiOpsSafety = { confirm: confirmOpsAction, hint: setOpsActionHint, isLiveMode: isLiveDataMode };

    function openDetailDrawer(title, meta, facts, body, opts = {}) {
      const primaryFacts = [];
      const hasExplicitTech = Array.isArray(opts.techFacts);
      const techFacts = hasExplicitTech ? [...opts.techFacts] : [];
      (facts || []).forEach(([k, v]) => {
        if (!k || v == null) return;
        const valStr = String(v).trim();
        if (!valStr || valStr === "-") return;
        const isTech = /식별자|원본|해시|sha256|다이제스트|시퀀스|멱등|리비전|키|ID|URI|correlation/i.test(String(k || ""));
        if (isTech && !hasExplicitTech) techFacts.push([k, valStr]);
        else primaryFacts.push([k, valStr]);
      });
      const itemId = opts.itemId ? String(opts.itemId).trim() : "";
      if (itemId) reflectSelectedItemUrl(itemId);
      const footerLinks = Array.isArray(opts.footerLinks)
        ? opts.footerLinks
        : [buildSafeAuditLink(itemId, itemId)];

      const resolvedAskPrompt = opts.askChatPrompt || `${title} 항목의 실측 상태·원인 근거와 권장 조치를 쉽게 설명해 줘.`;
      const resolvedFocusContext = opts.focusContext && typeof opts.focusContext === "object"
        ? opts.focusContext
        : {
            source_domain: "operations",
            source_panel: typeof activePanelId === "function" ? activePanelId() : "",
            entity_id: itemId,
            display_title: title,
            raw_reason: opts.rawReason || meta || "",
          };
      if (typeof window.fdaiOpenFloatingDrawer === "function") {
        window.fdaiOpenFloatingDrawer({
          title,
          subtitle: meta,
          badgeText: opts.badgeText || "운영 상세",
          badgeTone: opts.badgeTone || "live",
          body,
          facts: primaryFacts,
          techFacts,
          itemId: itemId || undefined,
          footerLinks,
          focusContext: resolvedFocusContext,
          rawReason: opts.rawReason || "",
          askChatPrompt: resolvedAskPrompt,
        });
        return;
      }
      const bd = document.getElementById("fdaiDrawerBackdrop");
      const t = document.getElementById("fdaiDrawerTitle");
      const m = document.getElementById("fdaiDrawerMeta");
      const b = document.getElementById("fdaiDrawerBody");
      const f = document.getElementById("fdaiDrawerFacts");
      const askBtn = document.getElementById("fdaiDrawerAskChat");
      if (t) t.textContent = title;
      if (m) m.textContent = meta;
      if (b) {
        b.className = body ? "drawer-summary-card" : "drawer-desc";
        b.textContent = body || "";
      }
      if (f) {
        const nodes = [];
        const grid = mkKvGrid(primaryFacts);
        if (grid) nodes.push(grid);
        const tech = mkTechDetails(techFacts);
        if (tech) nodes.push(tech);
        f.replaceChildren(...nodes);
      }
      if (askBtn) {
        askBtn.dataset.askPrompt = resolvedAskPrompt;
      }
      if (bd) bd.hidden = false;
      document.getElementById("fdaiDrawerClose")?.focus();
    }

    const closeLegacyDrawer = () => {
      const bd = document.getElementById("fdaiDrawerBackdrop");
      if (bd) bd.hidden = true;
    };
    document.getElementById("fdaiDrawerClose")?.addEventListener("click", closeLegacyDrawer);
    document.getElementById("fdaiDrawerDismiss")?.addEventListener("click", closeLegacyDrawer);
    document.getElementById("fdaiDrawerBackdrop")?.addEventListener("click", (ev) => {
      if (ev.target === ev.currentTarget) closeLegacyDrawer();
    });
    document.addEventListener("keydown", (ev) => {
      if (ev.key === "Escape") {
        const bd = document.getElementById("fdaiDrawerBackdrop");
        if (bd && !bd.hidden) closeLegacyDrawer();
        if (typeof window.fdaiCloseFloatingDrawer === "function") window.fdaiCloseFloatingDrawer();
      }
    });

    /* ---------------- 1. LIVE: GitHub-Style Fine-Grained Heatmap (48 cols × 10px) ---------------- */
    const HM_DAYS = ["월", "화", "수", "목", "금", "토", "일"];
    const HM_DAY_SUBMINS = ["+00m", "+05m", "+10m", "+15m", "+20m", "+25m"];
    const HM_SLOTS_48 = Array.from({ length: 48 }, (_, i) => {
      const h = Math.floor(i / 2);
      const m = (i % 2) * 30;
      return `${String(h).padStart(2, "0")}:${String(m).padStart(2, "0")}`;
    });
    const hmGrid = document.getElementById("liveHeatmapGrid");
    const hmReadout = document.getElementById("liveHeatmapReadout");
    let liveHeatmapRange = "week";
    let liveHeatmapState = {
      isLive: false,
      weekBuckets: null,
      dayBuckets: null,
      topTarget: null,
      anchorAt: "",
      emptyMessage: "",
    };

    function sampleHmCount(range, r, c) {
      const hour = Math.floor(c / 2);
      if (range === "day") {
        const peak = (hour >= 9 && hour <= 19) ? 2 : (hour >= 6 && hour <= 22 ? 1 : 0);
        const wave = ((r * 13 + c * 7) % 11);
        if (peak === 0 && wave < 7) return 0;
        return Math.max(0, peak * 4 + (wave - 4) * 2);
      }
      const isWknd = r >= 5;
      const work = (!isWknd && hour >= 9 && hour <= 19) ? 3 : (hour >= 7 && hour <= 21 ? 1 : 0);
      const wave = ((r * 11 + c * 5) % 12);
      if (work === 0 && wave < 7) return 0;
      return Math.max(0, work * 8 + (wave - 4) * 4);
    }

    function computeGhLevel(total, maxTotal) {
      if (total <= 0 || maxTotal <= 0) return 0;
      if (maxTotal <= 4) return Math.min(4, total);
      const ratio = Math.log1p(total) / Math.log1p(maxTotal);
      if (ratio <= 0.25) return 1;
      if (ratio <= 0.52) return 2;
      if (ratio <= 0.78) return 3;
      return 4;
    }

    function renderLiveHeatmap(liveBuckets, topTarget, opts = {}) {
      if (!hmGrid) return;
      const isLiveData = Array.isArray(liveBuckets);
      liveHeatmapState = {
        isLive: isLiveData,
        weekBuckets: isLiveData ? liveBuckets : null,
        dayBuckets: isLiveData && Array.isArray(opts.dayBuckets) ? opts.dayBuckets : (isLiveData ? liveHeatmapState.dayBuckets : null),
        topTarget: topTarget ?? liveHeatmapState.topTarget,
        anchorAt: opts.anchorAt != null ? opts.anchorAt : (isLiveData ? liveHeatmapState.anchorAt : ""),
        latestEventAt: opts.latestEventAt != null ? opts.latestEventAt : (isLiveData ? liveHeatmapState.latestEventAt : ""),
        emptyMessage: opts.emptyMessage || "",
      };

      const range = liveHeatmapRange === "day" ? "day" : "week";
      const tzLabel = localTzLabel();
      const rawDayBuckets = isLiveData && Array.isArray(liveHeatmapState.dayBuckets) ? liveHeatmapState.dayBuckets : [];
      const dayHasFresh = rawDayBuckets.some((b) => (Number(b?.total) || 0) > 0);
      const weekHasData = isLiveData && liveBuckets.some((b) => (Number(b?.total) || 0) > 0);
      const usingLastActiveDay = isLiveData && range === "day" && !dayHasFresh && weekHasData;
      const stepMs = (range === "day" && !usingLastActiveDay) ? 300000 : 1800000; /* 5m or 30m */
      const rowCount = usingLastActiveDay ? 1 : (range === "day" ? 6 : 7);
      const colCount = 48;
      const parsedAnchor = liveHeatmapState.anchorAt ? Date.parse(liveHeatmapState.anchorAt) : NaN;
      let nowMs = Number.isFinite(parsedAnchor) && Math.abs(Date.now() - parsedAnchor) < 300000
        ? parsedAnchor
        : Date.now();
      if (usingLastActiveDay) {
        const latestSlotMs = liveBuckets
          .map((b) => (b && b.slot_utc ? Date.parse(String(b.slot_utc)) : NaN))
          .filter((ms) => Number.isFinite(ms))
          .reduce((mx, ms) => Math.max(mx, ms), 0);
        const parsedLatest = liveHeatmapState.latestEventAt ? Date.parse(liveHeatmapState.latestEventAt) : NaN;
        nowMs = latestSlotMs > 0 ? latestSlotMs : (Number.isFinite(parsedLatest) ? parsedLatest : nowMs);
      }
      const nowSlotStartMs = Math.floor(nowMs / stepMs) * stepMs;
      liveHeatmapLastNowSlotMs = nowSlotStartMs;

      const hmTitleEl = document.getElementById("liveHeatmapTitle");
      const hmDescEl = document.getElementById("liveHeatmapDesc");
      const hmBadgeEl = document.getElementById("liveHeatmapBadge");
      const hmSummaryEl = document.getElementById("liveHeatmapSummaryText");
      const hmKpiEl = document.getElementById("liveHeatmapKpiRow");
      const hmDailyEl = document.getElementById("liveHeatmapDailyBars");

      document.querySelectorAll("[data-hm-range]").forEach((btn) => {
        const on = btn.getAttribute("data-hm-range") === range;
        btn.classList.toggle("is-active", on);
        btn.setAttribute("aria-selected", String(on));
      });

      const isCalendarWeek = range === "week" && !usingLastActiveDay;
      const todayMidnightMs = (() => {
        const d = new Date(nowMs);
        d.setHours(0, 0, 0, 0);
        return d.getTime();
      })();
      const bucketByEpoch = new Map();
      let maxTotal = 0;
      let sumTotal = 0;
      let sumHil = 0;
      let sumDeny = 0;
      let activeCells = 0;
      const windowStartMs = isCalendarWeek
        ? (todayMidnightMs - (rowCount - 1) * 86400000)
        : (nowSlotStartMs - (rowCount * colCount - 1) * stepMs);
      const windowEndMs = nowSlotStartMs + stepMs;

      if (isLiveData) {
        const sourceList = (range === "day" && !usingLastActiveDay) ? rawDayBuckets : liveBuckets;
        sourceList.forEach((b) => {
          if (!b || !b.slot_utc) return;
          const tMs = Date.parse(String(b.slot_utc));
          if (!Number.isFinite(tMs)) return;
          const slotKey = Math.floor(tMs / stepMs) * stepMs;
          if (slotKey < windowStartMs || slotKey >= windowEndMs) return;
          const prev = bucketByEpoch.get(slotKey) || { total: 0, shadow: 0, hil: 0, deny: 0 };
          const addTot = Number(b.total) || 0;
          const addHil = Number(b.hil) || 0;
          const addDeny = Number(b.deny) || 0;
          prev.total += addTot;
          prev.shadow += Number(b.shadow) || 0;
          prev.hil += addHil;
          prev.deny += addDeny;
          if (prev.total > maxTotal) maxTotal = prev.total;
          sumTotal += addTot;
          sumHil += addHil;
          sumDeny += addDeny;
          bucketByEpoch.set(slotKey, prev);
        });
        activeCells = Array.from(bucketByEpoch.values()).filter((v) => v.total > 0).length;
      } else {
        for (let r = 0; r < rowCount; r += 1) {
          const rowStart = isCalendarWeek
            ? (todayMidnightMs - (rowCount - 1 - r) * 86400000)
            : (nowSlotStartMs - ((rowCount - 1 - r) * colCount + (colCount - 1)) * stepMs);
          for (let c = 0; c < colCount; c += 1) {
            if (isCalendarWeek && (rowStart + c * stepMs) > nowSlotStartMs) continue;
            const cnt = sampleHmCount(range, r, c);
            if (cnt > 0) activeCells += 1;
            if (cnt > maxTotal) maxTotal = cnt;
            sumTotal += cnt;
            if (cnt >= 18) sumHil += Math.max(1, Math.floor(cnt / 12));
            if (cnt >= 28) sumDeny += 1;
          }
        }
      }

      const fmtClock = (ms) => {
        const d = new Date(ms);
        return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
      };
      const fmtDayDow = (ms) => {
        const d = new Date(ms);
        const dowKo = ["일", "월", "화", "수", "목", "금", "토"][d.getDay()];
        return `${d.getMonth() + 1}/${d.getDate()} ${dowKo}`;
      };
      const nowSlotEndTxt = fmtClock(nowSlotStartMs + stepMs);
      const nowSlotStartTxt = fmtClock(nowSlotStartMs);

      const hasActiveData = sumTotal > 0;
      if (hmTitleEl) {
        hmTitleEl.textContent = usingLastActiveDay
          ? `운영 활동 밀도 · 마지막 활동 24시간 (30분 · ${tzLabel})`
          : (range === "day"
            ? `운영 활동 밀도 · 최근 24시간 (5분 · ${tzLabel})`
            : `운영 활동 밀도 · 최근 7일 (30분 · ${tzLabel})`);
      }
      if (hmDescEl) {
        hmDescEl.textContent = isLiveData
          ? (usingLastActiveDay
              ? `최근 24시간 신규 활동은 0건이며, 마지막 기록(${fmtDayDow(nowSlotStartMs)} ${nowSlotStartTxt}) 기준 24시간 활동 분포를 표시합니다.`
              : (range === "day"
                ? `최근 24시간을 5분 단위로 표시합니다 (${nowSlotStartTxt}–${nowSlotEndTxt} 강조 칸이 현재 구간).`
                : `최근 7일간 00:00–23:30 시간대별 운영 활동 분포 (${tzLabel} 기준 · 강조 칸이 현재 구간).`))
          : "Sample 시연 데이터 · 강조 칸이 현재 시각 기준입니다.";
      }
      if (hmBadgeEl) {
        hmBadgeEl.className = `cs-badge tone-${!isLiveData ? "human" : (usingLastActiveDay ? "sre" : (hasActiveData ? "live" : "neutral"))}`;
        hmBadgeEl.replaceChildren(
          domEl("span", { className: "cs-dot" }),
          document.createTextNode(!isLiveData ? "Sample" : (usingLastActiveDay ? `최근 24h 0건 · ${fmtDayDow(nowSlotStartMs)} 기준` : (hasActiveData ? `${tzLabel} 현재 기준` : `${tzLabel} 최근 0건`)))
        );
      }
      if (hmSummaryEl) {
        const unitTxt = usingLastActiveDay
          ? "마지막 활동 24시간 · 30분 단위"
          : (range === "day" ? "최근 24시간 · 5분 단위" : "최근 7일 · 30분 단위");
        const lastDbNote = isLiveData && !hasActiveData && liveHeatmapState.latestEventAt
          ? ` · 마지막 기록 ${formatEventClockWithDate(liveHeatmapState.latestEventAt)} (${formatEventFreshnessKo(liveHeatmapState.latestEventAt)})`
          : (usingLastActiveDay
            ? ` · 기준 ${fmtDayDow(nowSlotStartMs)} ${nowSlotStartTxt}`
            : ` · 현재 구간 ${nowSlotStartTxt}–${nowSlotEndTxt}`);
        hmSummaryEl.textContent = isLiveData
          ? (hasActiveData ? `${unitTxt} · 활성 ${activeCells}구간 · 총 ${sumTotal.toLocaleString()}건${lastDbNote}` : `${unitTxt} · 신규 활동 0건${lastDbNote}`)
          : `${unitTxt} · 시연 총 ${sumTotal.toLocaleString()}건 · 현재 구간 ${nowSlotStartTxt}`;
      }

      const peakTarget = isLiveData ? (topTarget || "-") : "prod-aks-02";
      const frag = document.createDocumentFragment();
      /* Top X-axis header: 8 groups of 6 columns = 48 columns */
      frag.appendChild(domEl("span", { className: "ops-hm-col-lbl" }));
      const nowColIdx = isCalendarWeek ? Math.max(0, Math.min(colCount - 1, Math.floor((nowSlotStartMs - todayMidnightMs) / stepMs))) : (colCount - 1);
      const nowGroupIdx = Math.floor(nowColIdx / 6);
      for (let g = 0; g < 8; g += 1) {
        const c = g * 6;
        const isNowGroup = isCalendarWeek ? (g === nowGroupIdx) : (g === 7);
        const lastRowSlotMs = isCalendarWeek
          ? (todayMidnightMs + c * stepMs)
          : (nowSlotStartMs - (colCount - 1 - c) * stepMs);
        const lblText = isCalendarWeek
          ? `${String(g * 3).padStart(2, "0")}:00`
          : (g === 7
            ? (usingLastActiveDay ? `종료 ${nowSlotStartTxt}` : `현재 ${nowSlotStartTxt}`)
            : ((range === "day" && !usingLastActiveDay) ? `+${g * 30}분` : fmtClock(lastRowSlotMs)));
        frag.appendChild(domEl("span", {
          className: `ops-hm-col-lbl${isNowGroup ? " is-now-lbl" : ""}`,
          style: "grid-column:span 6",
          text: lblText,
        }));
      }

      let bestReadout = null;
      let nowReadout = null;
      const rowSummaries = [];
      for (let r = 0; r < rowCount; r += 1) {
        const rowStartSlotMs = isCalendarWeek
          ? (todayMidnightMs - (rowCount - 1 - r) * 86400000)
          : (nowSlotStartMs - ((rowCount - 1 - r) * colCount + (colCount - 1)) * stepMs);
        const isLastRow = r === rowCount - 1;
        const rowLbl = usingLastActiveDay
          ? fmtDayDow(nowSlotStartMs)
          : (range === "day"
            ? `${fmtClock(rowStartSlotMs)}~`
            : (isLastRow ? "오늘" : fmtDayDow(rowStartSlotMs)));
        let rowTotal = 0;
        frag.appendChild(domEl("span", {
          className: `ops-hm-row-lbl${isLastRow ? " is-today-lbl" : ""}`,
          text: rowLbl,
        }));

        for (let c = 0; c < colCount; c += 1) {
          const slotMs = rowStartSlotMs + c * stepMs;
          const isFutureCell = isCalendarWeek && slotMs > nowSlotStartMs;
          const isNowCell = !usingLastActiveDay && (isCalendarWeek ? (isLastRow && slotMs === nowSlotStartMs) : (isLastRow && c === colCount - 1));
          let total = 0;
          let hil = 0;
          let deny = 0;
          let auto = 0;

          if (!isFutureCell) {
            if (isLiveData) {
              const entry = bucketByEpoch.get(slotMs) || { total: 0, shadow: 0, hil: 0, deny: 0 };
              total = entry.total;
              hil = entry.hil;
              deny = entry.deny;
              auto = Math.max(0, total - hil - deny);
            } else {
              total = sampleHmCount(range, r, c);
              hil = total >= 18 ? Math.max(1, Math.floor(total / 12)) : 0;
              deny = total >= 28 ? 1 : 0;
              auto = Math.max(0, total - hil - deny);
            }
            rowTotal += total;
          }

          const lv = isFutureCell ? 0 : computeGhLevel(total, maxTotal);
          const slotRangeTxt = `${fmtDayDow(slotMs)} ${fmtClock(slotMs)}–${fmtClock(slotMs + stepMs)}`;
          const nowPrefix = isNowCell ? "[현재 구간] " : "";
          // Lite has no approval flow, so its counts do not name one.
          const splitTxt = isLiteOpsMode() && !hil
            ? `자동 점검 ${auto} · 차단 ${deny}`
            : `자동 점검 ${auto} · 승인 ${hil} · 차단 ${deny}`;
          const label = isFutureCell
            ? `${slotRangeTxt} (${tzLabel}) · 예정 구간`
            : `${nowPrefix}${slotRangeTxt} (${tzLabel}) · 총 ${total.toLocaleString()}건 (${splitTxt})`;
          const utTitle = `${nowPrefix}${slotRangeTxt} (${tzLabel})`;
          const utVal = isFutureCell ? "예정 구간" : `총 ${total.toLocaleString()}건`;
          const utMeta = isFutureCell
            ? "아직 도달하지 않은 시간대입니다."
            : `${splitTxt}${peakTarget && peakTarget !== "-" ? ` · ${peakTarget}` : ""}`;
          const utTone = isFutureCell ? "neutral" : (deny > 0 ? "sec" : (hil > 0 ? "human" : (total > 0 || isNowCell ? "live" : "neutral")));

          if (!isFutureCell && (!bestReadout || total > bestReadout.total)) {
            bestReadout = { total, label, slotShort: `${fmtDayDow(slotMs)} ${fmtClock(slotMs)}`, peak: peakTarget };
          }
          if (isNowCell) {
            nowReadout = { total, label, peak: peakTarget };
          }

          const btn = domEl("div", {
            className: `hm-cell-btn hm-gh-${lv}${isFutureCell ? " is-future" : ""}${isNowCell ? " is-now" : ""}`,
            attrs: {
              role: "gridcell",
              tabindex: (isNowCell || (usingLastActiveDay && c === colCount - 1)) ? "0" : "-1",
              "data-hm-label": label,
              "data-hm-peak": peakTarget || "-",
              "data-hm-now": isNowCell ? "1" : "",
              "data-ut-title": utTitle,
              "data-ut-val": utVal,
              "data-ut-meta": utMeta,
              "data-ut-tone": utTone,
              "aria-label": label,
            },
          });
          frag.appendChild(btn);
        }
        rowSummaries.push({ label: rowLbl, total: rowTotal });
      }

      hmGrid.replaceChildren(frag);
      if (hmKpiEl) {
        const autoTotal = Math.max(0, sumTotal - sumHil - sumDeny);
        const mkHmKpi = (lbl, val, sub) => domEl(
          "div",
          { className: "ops-hm-kpi" },
          domEl("span", { className: "ops-hm-kpi-lbl", text: lbl }),
          domEl("strong", { className: "ops-hm-kpi-val", text: val }),
          domEl("span", { className: "ops-hm-kpi-sub", text: sub })
        );
        hmKpiEl.replaceChildren(
          mkHmKpi(usingLastActiveDay ? "마지막 활동일" : (range === "day" ? "최근 24시간" : "최근 7일 활동"), `${sumTotal.toLocaleString()}건`, `활성 ${activeCells}구간`),
          mkHmKpi("자동 점검", `${autoTotal.toLocaleString()}건`, "수집·정기 정책 점검"),
          isLiteOpsMode() && !sumHil
            ? mkHmKpi("정책 차단", `${sumDeny.toLocaleString()}건`, "기간 내 정책 차단")
            : mkHmKpi("승인 · 차단", `${sumHil.toLocaleString()} / ${sumDeny.toLocaleString()}`, "기간 내 승인 요청·차단"),
          mkHmKpi("최대 집중 구간", bestReadout && bestReadout.total > 0 ? `${bestReadout.total.toLocaleString()}건` : "0건", bestReadout && bestReadout.total > 0 ? (bestReadout.slotShort || "-") : "최근 활동 없음")
        );
      }
      if (hmDailyEl) {
        let barSeries = rowSummaries;
        if (usingLastActiveDay) {
          barSeries = [];
          for (let g = 0; g < 6; g += 1) {
            let gSum = 0;
            const gStart = windowStartMs + g * 8 * stepMs;
            for (let k = 0; k < 8; k += 1) {
              gSum += (bucketByEpoch.get(gStart + k * stepMs)?.total || 0);
            }
            barSeries.push({ label: `${fmtClock(gStart)}`, total: gSum });
          }
        }
        const maxRow = Math.max(1, ...barSeries.map((x) => x.total));
        hmDailyEl.style.gridTemplateColumns = `repeat(${Math.max(1, barSeries.length)}, minmax(0, 1fr))`;
        hmDailyEl.replaceChildren(
          ...barSeries.map((x) => {
            const pct = x.total > 0 ? Math.max(14, Math.round((x.total / maxRow) * 100)) : 6;
            return domEl(
              "div",
              { className: "ops-hm-day-col", attrs: { title: `${x.label}: ${x.total.toLocaleString()}건` } },
              domEl("div", { className: "ops-hm-day-bar-wrap" }, domEl("span", { className: `ops-hm-day-bar${x.total === 0 ? " is-zero" : ""}`, style: `height:${pct}%` })),
              domEl("span", { className: "ops-hm-day-cnt", text: x.total > 0 ? x.total.toLocaleString() : "0" }),
              domEl("span", { className: "ops-hm-day-lbl", text: x.label })
            );
          })
        );
      }
      if (!hmGrid.dataset.delegatedBound) {
        hmGrid.dataset.delegatedBound = "1";
        let hmTipRaf = 0;
        let lastSelectedCell = null;
        const activateHmCell = (cell, ev) => {
          if (!cell) return;
          if (lastSelectedCell && lastSelectedCell !== cell) lastSelectedCell.classList.remove("is-selected");
          cell.classList.add("is-selected");
          lastSelectedCell = cell;
          const lbl = cell.getAttribute("data-hm-label") || "";
          const pk = cell.getAttribute("data-hm-peak") || "-";
          if (hmReadout && lbl) {
            hmReadout.replaceChildren(
              domEl("span", null, domEl("strong", { text: lbl })),
              domEl("span", { className: "ops-muted", text: `주요 대상: ${pk}` })
            );
          }
          if (window.fdaiTip) {
            const clientX = ev && typeof ev.clientX === "number" ? ev.clientX : 0;
            const clientY = ev && typeof ev.clientY === "number" ? ev.clientY : 0;
            if (hmTipRaf) cancelAnimationFrame(hmTipRaf);
            hmTipRaf = requestAnimationFrame(() => {
              hmTipRaf = 0;
              if (!cell.isConnected) return;
              const rect = cell.getBoundingClientRect();
              window.fdaiTip.show({
                title: cell.getAttribute("data-ut-title") || "",
                val: cell.getAttribute("data-ut-val") || "",
                meta: cell.getAttribute("data-ut-meta") || "",
                tone: cell.getAttribute("data-ut-tone") || "neutral",
                x: clientX > 0 ? clientX : rect.left + rect.width / 2,
                y: clientY > 0 ? clientY : rect.top,
              });
            });
          }
        };
        hmGrid.addEventListener("mouseover", (ev) => {
          const cell = ev.target instanceof Element ? ev.target.closest(".hm-cell-btn") : null;
          if (cell) activateHmCell(cell, ev);
        }, { passive: true });
        hmGrid.addEventListener("focusin", (ev) => {
          const cell = ev.target instanceof Element ? ev.target.closest(".hm-cell-btn") : null;
          if (cell) activateHmCell(cell, ev);
        });
        hmGrid.addEventListener("click", (ev) => {
          const cell = ev.target instanceof Element ? ev.target.closest(".hm-cell-btn") : null;
          if (cell) activateHmCell(cell, ev);
        });
        hmGrid.addEventListener("keydown", (ev) => {
          if (ev.key !== "Enter" && ev.key !== " ") return;
          const cell = ev.target instanceof Element ? ev.target.closest(".hm-cell-btn") : null;
          if (cell) {
            ev.preventDefault();
            activateHmCell(cell, ev);
          }
        });
        hmGrid.addEventListener("mouseleave", () => {
          if (hmTipRaf) { cancelAnimationFrame(hmTipRaf); hmTipRaf = 0; }
          window.fdaiTip?.hide?.();
        }, { passive: true });
        hmGrid.addEventListener("focusout", (ev) => {
          if (!hmGrid.contains(ev.relatedTarget)) window.fdaiTip?.hide?.();
        });
      }
      if (hmReadout) {
        if (isLiveData && !hasActiveData) {
          const emptyMsg = range === "day" && liveHeatmapState.latestEventAt
            ? `최근 24시간 신규 활동 0건 · 마지막 DB 기록 ${formatEventClockWithDate(liveHeatmapState.latestEventAt)} (${formatEventFreshnessKo(liveHeatmapState.latestEventAt)})`
            : (opts.emptyMessage || `현재(${nowSlotStartTxt}) 기준 수집된 운영 활동 이력이 없습니다 (0건)`);
          const actionNode = range === "day" && Array.isArray(liveHeatmapState.weekBuckets) && liveHeatmapState.weekBuckets.length
            ? domEl("button", {
                type: "button",
                className: "cs-btn cs-btn-sm",
                text: "최근 7일 활동 보기 →",
                on: {
                  click: () => {
                    liveHeatmapRange = "week";
                    renderLiveHeatmap(liveHeatmapState.weekBuckets || [], liveHeatmapState.topTarget, {
                      dayBuckets: liveHeatmapState.dayBuckets || [],
                      anchorAt: liveHeatmapState.anchorAt,
                      latestEventAt: liveHeatmapState.latestEventAt,
                      emptyMessage: liveHeatmapState.emptyMessage,
                    });
                  },
                },
              })
            : domEl("span", { className: "ops-muted", text: `현재 구간: ${nowSlotStartTxt}–${nowSlotEndTxt}` });
          hmReadout.replaceChildren(
            domEl("span", null, domEl("strong", { text: emptyMsg })),
            actionNode
          );
        } else if (bestReadout && bestReadout.total > 0) {
          hmReadout.replaceChildren(
            domEl("span", null, domEl("strong", { text: bestReadout.label })),
            domEl("span", { className: "ops-muted", text: `현재 구간 ${nowSlotStartTxt} · 주요 대상: ${bestReadout.peak || "-"}` })
          );
        } else if (nowReadout) {
          hmReadout.replaceChildren(
            domEl("span", null, domEl("strong", { text: nowReadout.label })),
            domEl("span", { className: "ops-muted", text: `주요 대상: ${nowReadout.peak || "-"}` })
          );
        }
      }
    }

    document.querySelectorAll("[data-hm-range]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const nextRange = btn.getAttribute("data-hm-range") === "day" ? "day" : "week";
        if (liveHeatmapRange === nextRange) return;
        liveHeatmapRange = nextRange;
        if (liveHeatmapState.isLive) {
          renderLiveHeatmap(liveHeatmapState.weekBuckets || [], liveHeatmapState.topTarget, {
            dayBuckets: liveHeatmapState.dayBuckets || [],
            anchorAt: liveHeatmapState.anchorAt,
            latestEventAt: liveHeatmapState.latestEventAt,
            emptyMessage: liveHeatmapState.emptyMessage,
          });
        } else {
          renderLiveHeatmap(null, null);
        }
        shimmerBorder(hmGrid, 900);
      });
    });
    /* deferred via registerPanelRenderer("live") (Wave 4 R040) */

    const LIVE_TILES = [
      { id: "evt-9917", kind: "control", filter: "hil", sub: "prod-core-kr", tier: "T1", mode: "A3-H · SHADOW", tone: "human", status: "승인 요청", title: "ops.scale-connection-pool", target: "pg-orders-kr", icon: "/azure-icons/postgresql.svg", agent: "Var", agentIcon: "/agent-icons/var.svg", stage: 3, reason: "연결 풀 92% 포화 및 p95 응답 1.8초 초과" },
      { id: "evt-9928", kind: "control", filter: "control", sub: "prod-core-kr", tier: "T0", mode: "A2 · ENFORCE", tone: "live", status: "자동 처리 완료", title: "ops.flush-cache", target: "kr-central-redis", icon: "/azure-icons/cache-redis.svg", agent: "Odin", agentIcon: "/agent-icons/odin.svg", stage: 5, reason: "일시적 캐시 지연(142ms) 감지 후 회복 확인" },
      { id: "evt-9921", kind: "control", filter: "deny", sub: "sec-shared-hub", tier: "T2", mode: "A4 · 차단", tone: "sec", status: "정책 차단", title: "net.allow-public-ip", target: "kv-prod-kr", icon: "/azure-icons/key-vault.svg", agent: "Forseti", agentIcon: "/agent-icons/forseti.svg", stage: 4, reason: "Key Vault 공용 네트워크 노출 금지 정책 위반" },
      { id: "evt-9904", kind: "control", filter: "control", sub: "prod-core-kr", tier: "T1", mode: "A1 · 조사", tone: "sre", status: "원인 조사 중", title: "ops.inspect-oom-pod", target: "prod-aks-02", icon: "/azure-icons/kubernetes-services.svg", agent: "Mimir", agentIcon: "/agent-icons/mimir.svg", stage: 2, reason: "결제 파드 OOMKill 10분 내 4회 반복" },
      { id: "obs-410", kind: "source", filter: "source", sub: "prod-core-kr", tier: "관측", mode: "READ-ONLY", tone: "live", status: "측정 완료 (142건)", title: "AKS 파드 상태 원천 관측", target: "prod-core-kr / prod-aks-02", icon: "/azure-icons/kubernetes-services.svg", agent: "Huginn", agentIcon: "/agent-icons/huginn.svg", stage: 5, reason: "클러스터 파드 142개 정상 수집 완료" },
      { id: "obs-408", kind: "source", filter: "source", sub: "prod-data-platform", tier: "관측", mode: "READ-ONLY", tone: "neutral", status: "미수집 (지연)", title: "WAF 진단 로그 원천 관측", target: "prod-data-platform / afd-edge-kr", icon: "/azure-icons/waf-policy.svg", agent: "Heimdall", agentIcon: "/agent-icons/heimdall.svg", stage: 2, reason: "진단 로그 스트림 42초 지연" },
    ];
    let liveFilter = "all";
    let liveHealthFilter = "all";
    let liveTileQuery = "";
    let currentSub = "all";
    let liveTilesExpanded = false;
    const LIVE_TILE_INITIAL_LIMIT = 9;
    function matchesLiveHealth(item) {
      if (liveHealthFilter === "all") return true;
      const tone = safeTone(item.tone);
      const isOpenInc = String(item.id || "").startsWith("inc:") && tone !== "live";
      if (liveHealthFilter === "healthy") return tone === "live";
      if (liveHealthFilter === "error") return isOpenInc || tone === "sec";
      if (liveHealthFilter === "warn") return !isOpenInc && (tone === "sre" || tone === "human");
      if (liveHealthFilter === "unmeasured") return tone === "neutral";
      return true;
    }
    function updateLiveLastUpdatedKst() {
      const el = document.getElementById("liveLastUpdatedKst");
      const nowIso = new Date().toISOString();
      if (el) {
        const tzClock = window.fdaiTimezone && typeof window.fdaiTimezone.format === "function"
          ? window.fdaiTimezone.format(nowIso, { timeOnly: true })
          : "";
        const clock = tzClock
          || (window.fdaiV1Humanize?.localClock
            ? `${window.fdaiV1Humanize.localClock(nowIso)} KST`
            : `${new Intl.DateTimeFormat("ko-KR", { timeZone: "Asia/Seoul", hour12: false, hour: "2-digit", minute: "2-digit", second: "2-digit" }).format(new Date())} KST`);
        el.setAttribute("data-live-reltime", nowIso);
        el.className = "cs-badge tone-live";
        el.replaceChildren(domEl("span", { className: "cs-dot" }), document.createTextNode(`마지막 갱신 ${clock}`));
      }
      const healthEl = document.getElementById("liveHealthSummary");
      if (healthEl) {
        const scoped = LIVE_TILES.filter((item) => matchesSub(item.sub));
        const activeIncTiles = scoped.filter((item) => String(item.id || "").startsWith("inc:") && item.tone !== "live").length;
        const criticalOtherTiles = scoped.filter((item) => !String(item.id || "").startsWith("inc:") && safeTone(item.tone) === "sec").length;
        const dbActiveInc = isLiveDataMode() && typeof liveActiveIncidentCount === "number" ? liveActiveIncidentCount : 0;
        const errCnt = Math.max(dbActiveInc, activeIncTiles) + criticalOtherTiles;
        const warnCnt = scoped.filter((item) => {
          if (String(item.id || "").startsWith("inc:")) return false;
          const t = safeTone(item.tone);
          return t === "sre" || t === "human";
        }).length;
        const tone = errCnt > 0 ? "sec" : (warnCnt > 0 ? "sre" : "live");
        healthEl.className = `cs-badge tone-${tone}`;
        healthEl.replaceChildren(domEl("span", { className: "cs-dot" }), document.createTextNode(`진행 장애 ${errCnt} · 주의 ${warnCnt}`));
        if (errCnt > 0 || warnCnt >= 2) {
          opsNotify(
            `live-spike:${errCnt}:${warnCnt}`,
            errCnt > 0 ? "critical" : "warning",
            "실시간 모니터링 이상 급증 감지",
            `현재 장애 ${errCnt}건 · 주의 ${warnCnt}건이 관측되었습니다.`,
            "/operations/live"
          );
        }
      }
    }
    function renderLiveTiles() {
      const wall = document.getElementById("liveTileWall");
      if (!wall) return;
      updateLiveLastUpdatedKst();
      const q = liveTileQuery.trim().toLowerCase();
      const rows = LIVE_TILES.filter((item) => {
        const subOk = matchesSub(item.sub);
        const fOk = liveFilter === "all" || item.kind === liveFilter || item.filter === liveFilter;
        const qOk = !q || `${item.humanTitle || item.title} ${item.targetHuman || item.target} ${item.reason || ""} ${item.agent || ""} ${item.status || ""}`.toLowerCase().includes(q);
        return subOk && fOk && matchesLiveHealth(item) && qOk;
      });
      if (!rows.length) {
        const emptyMsg = !LIVE_TILES.length && isLiveDataMode()
          ? "수집된 실시간 제어 루프·원천 관측 이벤트가 없습니다."
          : "선택한 필터·구독 조건에 일치하는 실시간 항목이 없습니다.";
        const resetBtn = LIVE_TILES.length
          ? domEl("button", {
              type: "button",
              className: "cs-btn cs-btn-sm",
              id: "liveResetTiles",
              text: "필터 초기화",
              attrs: { "data-no-float-open": "true" },
              on: {
                click: () => {
                  liveFilter = "all";
                  liveHealthFilter = "all";
                  liveTileQuery = "";
                  const tileSearch = document.getElementById("liveTileSearchInput");
                  if (tileSearch) tileSearch.value = "";
                  currentSub = "all";
                  const subSel = document.getElementById("opsSubFilter");
                  if (subSel) subSel.value = "all";
                  document.querySelectorAll("[data-live-filter]").forEach((b) => b.classList.toggle("is-active", b.getAttribute("data-live-filter") === "all"));
                  document.querySelectorAll("[data-live-health]").forEach((b) => {
                    const on = b.getAttribute("data-live-health") === "all";
                    b.classList.toggle("is-active", on);
                    b.setAttribute("aria-pressed", String(on));
                  });
                  renderLiveTiles();
                  showToast("실시간 모니터링 필터를 초기화했습니다.");
                },
              },
            })
          : null;
        wall.replaceChildren(domEl("div", { className: "cs-empty-state ops-wb-empty", style: "grid-column:1/-1" }, domEl("span", { text: emptyMsg }), resetBtn));
        return;
      }
      const visibleRows = liveTilesExpanded ? rows : rows.slice(0, LIVE_TILE_INITIAL_LIMIT);
      const frag = document.createDocumentFragment();
      visibleRows.forEach((t) => {
        const tone = safeTone(t.tone);
        const stage = Math.max(1, Math.min(5, Number(t.stage) || 1));
        const tileTitle = t.humanTitle || t.title;
        const targetLabel = String(t.targetHuman || t.target || "").trim();
        const rawReason = String(t.reason || "").trim();
        const descText = (targetLabel && (tileTitle.includes(targetLabel) || rawReason.startsWith(targetLabel)))
          ? (rawReason || targetLabel)
          : (targetLabel && rawReason ? `${targetLabel} · ${rawReason}` : (rawReason || targetLabel));
        const tileBtn = domEl(
          "button",
          {
            type: "button",
            className: "ops-tile",
            attrs: { "data-tile-id": t.id, "data-fdai-nav-row": "1" },
          },
          domEl(
            "div",
            { className: "ops-tile-head" },
            domEl("span", { className: "ops-tile-tier-txt", text: `${t.tier} · ${hCleanParens(t.mode)}` }),
            mkStatusInline(tone, t.status, true)
          ),
          domEl(
            "div",
            { className: "ops-tile-title-row" },
            mkIcon(t.icon, "ops-ico", "/azure-icons/monitor.svg"),
            domEl("span", { className: "ops-tile-title", attrs: { title: tileTitle } }, opsHighlightNode(tileTitle, liveTileQuery))
          ),
          domEl("div", { className: "ops-tile-desc", attrs: { title: descText } }, opsHighlightNode(descText, liveTileQuery)),
          domEl(
            "div",
            { className: "ops-tile-meta" },
            domEl("span", { className: "ops-tile-agent" }, mkIcon(t.agentIcon, "ops-ico-sm", "/agent-icons/heimdall.svg"), domEl("span", { className: "ops-tile-agent-name", attrs: { title: hActor(t.agent) }, text: hActor(t.agent) })),
            domEl(
              "span",
              { className: "ops-tile-right-meta" },
              isLiveDataMode() && t.eventAt
                ? domEl("span", {
                    className: "ops-tile-freshness",
                    attrs: { "data-event-ts": String(t.eventAt), title: formatEventClockWithDate(t.eventAt) },
                    text: formatEventFreshnessKo(t.eventAt),
                  })
                : null
            )
          )
        );
        frag.appendChild(tileBtn);
      });
      if (rows.length > LIVE_TILE_INITIAL_LIMIT) {
        const rem = rows.length - LIVE_TILE_INITIAL_LIMIT;
        frag.appendChild(
          domEl(
            "div",
            { className: "ops-more-row" },
            domEl("button", {
              type: "button",
              className: "cs-btn cs-btn-sm",
              id: "liveTileExpandBtn",
              text: liveTilesExpanded ? `상위 ${LIVE_TILE_INITIAL_LIMIT}건만 보기` : `나머지 ${rem}건 모두 펼치기 (전체 ${rows.length}건)`,
            })
          )
        );
      }
      wall.replaceChildren(frag);
      if (!wall.dataset.delegatedBound) {
        wall.dataset.delegatedBound = "1";
        wall.addEventListener("click", (ev) => {
          if (!(ev.target instanceof Element)) return;
          if (ev.target.closest("#liveTileExpandBtn")) {
            liveTilesExpanded = !liveTilesExpanded;
            renderLiveTiles();
            return;
          }
          const btn = ev.target.closest("[data-tile-id]");
          if (!btn) return;
          const tid = btn.getAttribute("data-tile-id");
          const t = LIVE_TILES.find((x) => x.id === tid);
          if (!t) return;
          const tone = safeTone(t.tone);
          const tileTitle = t.humanTitle || t.title;
          clearDeepLinkNotFound("live");
          const inferredKind = t.entityKind
            || (t.filter === "hil"
              ? "hil_approval"
              : (String(t.status || "").includes("삭제")
                ? "deleted_resource"
                : (t.kind === "source"
                  ? "observer_source"
                  : (String(t.id || "").startsWith("inc:") ? "incident" : "audit_event"))));
          const jumpLinks = t.filter === "hil"
            ? [{ label: "승인 요청에서 보기 →", href: buildPanelItemUrl("hil-queue", t.rawId || t.id) }]
            : inferredKind === "policy_evaluation"
              ? [
                  { label: "운영 규칙에서 보기 →", href: buildPanelItemUrl("rules", "") },
                  buildSafeAuditLink(t.rawId || t.id, t.target || t.title || t.id),
                ]
              : t.kind === "control" && String(t.id || "").startsWith("inc:")
                ? [{ label: "장애 대응에서 보기 →", href: buildPanelItemUrl("incidents", t.rawId || t.id) }]
                : [buildSafeAuditLink(t.rawId || t.id, t.target || t.title || t.id)];
          const tileAskPrompt = inferredKind === "policy_evaluation"
            ? `${tileTitle} 결과의 주요 위반 규칙·신규 위반(+1) 내용과 보류 사유, 권장 조치를 쉽게 설명해 줘.`
            : (inferredKind === "deleted_resource"
              ? `${tileTitle} 삭제 감지 이력과 직전 리소스 구성·영향 범위를 쉽게 설명해 줘.`
              : `${tileTitle} 항목의 현재 상태와 권장 조치를 쉽게 설명해 줘.`);
          const liveFacts = [
            ["대상 리소스", t.targetHuman || t.target],
            t.sub && t.sub !== "-" ? ["구독 범위", hSub(t.sub)] : null,
            t.eventAt ? ["확인 시각", `${formatEventClockWithDate(t.eventAt)} (${formatEventFreshnessKo(t.eventAt)})`] : null,
            ["분류 · 운영 모드", `${t.tier} · ${hCleanParens(t.mode)}`],
          ].filter(Boolean);
          const liveTechFacts = inferredKind === "observer_source"
            ? []
            : [
                Number.isFinite(Number(t.auditSeq)) ? ["이력 번호", `#${t.auditSeq}`] : null,
                (t.rawTarget && t.rawTarget !== (t.targetHuman || t.target))
                  ? ["리소스 ID", t.rawTarget]
                  : (t.rawId && t.rawId !== t.id ? ["추적 ID", t.rawId] : null),
              ].filter(Boolean).slice(0, 2);
          openDetailDrawer(
            tileTitle,
            `담당 ${hActor(t.agent)} · ${hCleanParens(t.mode)}`,
            liveFacts,
            t.reason || `${tileTitle} 실측 관측 이벤트입니다.`,
            {
              itemId: t.id,
              badgeText: t.status,
              badgeTone: tone,
              rawReason: t.rawReason || "",
              askChatPrompt: tileAskPrompt,
              focusContext: {
                source_domain: "operations",
                source_panel: "live",
                entity_kind: inferredKind,
                entity_id: String(t.rawTarget || t.rawId || t.id || ""),
                audit_seq: Number.isFinite(Number(t.auditSeq)) ? Number(t.auditSeq) : null,
                event_type: String(t.eventType || t.rawAction || ""),
                actor: String(t.agent || ""),
                display_title: tileTitle,
                observed_at: String(t.eventAt || ""),
                raw_reason: String(t.rawReason || ""),
              },
              techFacts: liveTechFacts,
              footerLinks: jumpLinks,
            }
          );
        });
      }
    }
    document.querySelectorAll("[data-live-filter]").forEach((btn) => {
      btn.addEventListener("click", () => {
        liveFilter = btn.getAttribute("data-live-filter") || "all";
        document.querySelectorAll("[data-live-filter]").forEach((b) => b.classList.toggle("is-active", b === btn));
        renderLiveTiles();
      });
    });
    document.querySelectorAll("[data-live-health]").forEach((btn) => {
      btn.addEventListener("click", () => {
        liveHealthFilter = btn.getAttribute("data-live-health") || "all";
        document.querySelectorAll("[data-live-health]").forEach((b) => {
          const on = b === btn;
          b.classList.toggle("is-active", on);
          b.setAttribute("aria-pressed", String(on));
        });
        renderLiveTiles();
      });
    });
    const liveSearchInp = document.getElementById("liveTileSearchInput");
    const liveSearchDebounced = opsDebounce(() => renderLiveTiles(), 180);
    liveSearchInp?.addEventListener("input", () => {
      liveTileQuery = liveSearchInp.value || "";
      liveSearchDebounced();
    });
    liveSearchInp?.addEventListener("keydown", (e) => {
      if (e.key === "Escape") {
        e.preventDefault();
        liveSearchInp.value = "";
        liveTileQuery = "";
        renderLiveTiles();
      }
    });
    document.getElementById("liveFocusModeBtn")?.addEventListener("click", (ev) => {
      opsToggleFocusMode(ev.currentTarget);
    });
    // Focus mode can also end from the shell (Esc), which emits no event.
    const focusRoot = document.getElementById("fdaiShellRoot");
    if (focusRoot && typeof MutationObserver === "function") {
      new MutationObserver(() => {
        const on = focusRoot.getAttribute("data-focus-mode") === "1";
        const focusBtn = document.getElementById("liveFocusModeBtn");
        focusBtn?.classList.toggle("is-active", on);
        focusBtn?.setAttribute("aria-pressed", String(on));
      }).observe(focusRoot, { attributes: true, attributeFilter: ["data-focus-mode"] });
    }
    const savedLiveView = loadOpsViewPref("liveTileView", "flow");
    if (savedLiveView === "queue") {
      document.getElementById("liveTileWall")?.setAttribute("data-view", "queue");
      document.querySelectorAll("[data-live-view]").forEach((b) => {
        const on = b.getAttribute("data-live-view") === "queue";
        b.classList.toggle("is-active", on);
        b.setAttribute("aria-pressed", String(on));
      });
    }
    document.querySelectorAll("[data-live-view]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const v = btn.getAttribute("data-live-view") || "flow";
        saveOpsViewPref("liveTileView", v);
        document.querySelectorAll("[data-live-view]").forEach((b) => {
          const on = b === btn;
          b.classList.toggle("is-active", on);
          b.setAttribute("aria-pressed", String(on));
        });
        document.getElementById("liveTileWall")?.setAttribute("data-view", v);
      });
    });
    document.getElementById("liveTickerToggle")?.addEventListener("click", (e) => {
      const btn = e.currentTarget;
      const list = document.getElementById("liveTickerList");
      const open = btn.getAttribute("aria-expanded") === "true";
      btn.setAttribute("aria-expanded", String(!open));
      btn.textContent = open ? "펼치기" : "접기";
      if (list) list.hidden = open;
    });
    /* deferred via registerPanelRenderer("live") (Wave 4 R040) */

    /* ---------------- 2. GPU RACK MATRIX ---------------- */
    const GPU_NODES = [
      { id: "gpu-node-kr-01", model: "NVIDIA A100 80GB", sub: "prod-core-kr", connected: true, tone: "sre", status: "고부하 주의", vram: 79.1, vramGiB: "63.3 / 80 GiB", util: 82, temp: 68, power: 312, powerMax: 400, queue: 14, finding: "VRAM 점유 80% 임계 근접 (추론 배치 집중)", pipeline: "Heimdall → 이벤트 버스 → 알림 검증 완료", action: "조치 없음 · 모의 실행 (Shadow) 관찰 중" },
      { id: "gpu-node-kr-02", model: "NVIDIA A100 80GB", sub: "prod-core-kr", connected: true, tone: "live", status: "정상", vram: 58.0, vramGiB: "46.4 / 80 GiB", util: 61, temp: 61, power: 248, powerMax: 400, queue: 4, finding: "이상 징후 없음", pipeline: "Heimdall → 이벤트 버스 → 정상", action: "최근 24시간 개입 없음" },
      { id: "gpu-node-kr-03", model: "NVIDIA H100 80GB", sub: "prod-data-platform", connected: true, tone: "live", status: "정상", vram: 44.5, vramGiB: "35.6 / 80 GiB", util: 49, temp: 57, power: 295, powerMax: 700, queue: 2, finding: "이상 징후 없음", pipeline: "Huginn → 이벤트 버스 → 정상", action: "최근 24시간 개입 없음" },
      { id: "gpu-lab-west-01", model: "NVIDIA A100 80GB", sub: "prod-data-platform", connected: false, tone: "neutral", status: "미연결 (데이터 없음)", vram: null, vramGiB: "데이터 없음 (미수집)", util: null, temp: null, power: null, powerMax: 400, queue: null, finding: "dcgm-exporter 수집기가 아직 연결되지 않았습니다. 미수집 값은 0으로 대체하지 않습니다.", pipeline: "수집기 대기 중 (연결 필요)", action: "초기 설정에서 관측 수집기 연결 필요" },
    ];
    let selectedGpuId = GPU_NODES[0].id;
    function renderGpu() {
      const grid = document.getElementById("gpuRackGrid");
      const detail = document.getElementById("gpuDetailPane");
      if (!grid || !detail) return;
      const visibleNodes = GPU_NODES.filter((n) => matchesSub(n.sub));
      if (!visibleNodes.length) {
        const isLiveEmpty = !GPU_NODES.length && isLiveDataMode();
        const emptyMsg = isLiveEmpty
          ? "수집된 GPU 관측 노드가 없습니다 (미측정)."
          : `선택한 구독(${currentSub})에 등록된 GPU 노드가 없습니다.`;
        const resetBtn = GPU_NODES.length
          ? domEl("button", {
              type: "button",
              className: "cs-btn cs-btn-sm",
              id: "gpuResetSub",
              text: "전체 구독 복원",
              on: {
                click: () => {
                  currentSub = "all";
                  const sel = document.getElementById("opsSubFilter");
                  if (sel) sel.value = "all";
                  renderLiveTiles();
                  renderGpu();
                  renderIncidents();
                  renderHilQueue();
                },
              },
            })
          : null;
        grid.replaceChildren(domEl("div", { className: "cs-empty-state ops-wb-empty fdai-empty-elegant", style: "grid-column:1/-1" }, domEl("span", { text: emptyMsg }), resetBtn));
        replaceInspectorBody(
          detail,
          mkEmptyBox(
            "선택 가능한 GPU 노드 없음",
            isLiveEmpty
              ? "GPU 관측 수집기(dcgm-exporter / nvidia-smi)에서 보고된 실시간 데이터가 없습니다. 미수집 값은 0으로 표시하지 않습니다."
              : "구독 필터를 전체로 복원하거나 초기 설정에서 GPU 수집기를 연결하세요."
          )
        );
        return;
      }
      if (!visibleNodes.some((n) => n.id === selectedGpuId)) selectedGpuId = visibleNodes[0].id;
      const frag = document.createDocumentFragment();
      visibleNodes.forEach((n) => {
        const sel = n.id === selectedGpuId ? " is-selected" : "";
        const tone = safeTone(n.tone);
        const hasVram = typeof n.vram === "number" && Number.isFinite(n.vram);
        const hasUtil = typeof n.util === "number" && Number.isFinite(n.util);
        const hasTemp = typeof n.temp === "number" && Number.isFinite(n.temp);
        const hasPower = typeof n.power === "number" && Number.isFinite(n.power);
        const hasPowerMax = typeof n.powerMax === "number" && Number.isFinite(n.powerMax) && n.powerMax > 0;
        const vramNum = hasVram ? Math.max(0, Math.min(100, n.vram)) : null;
        const utilNum = hasUtil ? Math.max(0, Math.min(100, n.util)) : null;
        const tempTxt = hasTemp ? `${n.temp}°C` : "온도 미측정";
        const powerTxt = hasPower ? (hasPowerMax ? `${n.power}W/${n.powerMax}W` : `${n.power}W`) : "전력 미측정";
        const queueTxt = typeof n.queue === "number" ? `대기열 ${n.queue}건` : "대기열 미측정";

        const displayName = n.displayName || n.id;
        const hostLabel = n.hostLabel || n.sub || "-";
        if (!n.connected) {
          frag.appendChild(
            domEl(
              "button",
              {
                type: "button",
                className: `ops-gpu-node is-unconnected${sel}`,
                attrs: {
                  "data-gpu-id": n.id,
                  "data-ut-title": `${displayName} · 미연결`,
                  "data-ut-val": "미측정",
                  "data-ut-meta": `${n.model} · 수집기 연결 대기`,
                  "data-ut-tone": "neutral",
                },
                on: {
                  click: (e) => {
                    selectedGpuId = n.id;
                    clearDeepLinkNotFound("gpu");
                    reflectSelectedItemUrl(n.id);
                    renderGpu();
                    openInlineInspectorPane(detail, e.currentTarget);
                  },
                },
              },
              domEl(
                "div",
                { className: "ops-tile-head" },
                domEl("span", { className: "ops-inline-flex" }, mkIcon("/azure-icons/vm-scale-sets.svg", "ops-ico"), domEl("strong", { text: displayName })),
                mkBadge("neutral", n.status, true)
              ),
              domEl("div", { className: "ops-muted", text: `${n.model} · ${hostLabel}` }),
              mkEmptyBox(
                n.isStopped ? "VM 중지됨 (실시간 지표 미측정)" : "데이터 없음 (미측정)",
                n.disconnectedNotice || "dcgm-exporter 연결 대기 중입니다. 우측에서 수집기 연결 가이드를 확인하세요.",
                [domEl("span", { className: "ops-muted", text: "선택 시 우측 상세 패널에서 연결 가이드를 확인합니다." })]
              )
            )
          );
          return;
        }

        const vramLabel = hasVram ? `${vramNum}% (${n.vramGiB || "-"})` : (n.vramGiB || "미측정");
        const utilLabel = `${hasUtil ? utilNum + "%" : "미측정"} · ${tempTxt} · ${powerTxt}`;
        frag.appendChild(
          domEl(
            "button",
            {
              type: "button",
              className: `ops-gpu-node${sel}`,
              attrs: {
                "data-gpu-id": n.id,
                "data-ut-title": `${displayName} · ${n.status}`,
                "data-ut-val": `VRAM ${hasVram ? vramNum + "%" : "미측정"} · GPU ${hasUtil ? utilNum + "%" : "미측정"}`,
                "data-ut-meta": `${tempTxt} · ${powerTxt} · ${queueTxt}`,
                "data-ut-tone": tone,
              },
              on: {
                click: (e) => {
                  selectedGpuId = n.id;
                  clearDeepLinkNotFound("gpu");
                  reflectSelectedItemUrl(n.id);
                  renderGpu();
                  openInlineInspectorPane(detail, e.currentTarget);
                },
              },
            },
            domEl(
              "div",
              { className: "ops-tile-head" },
              domEl("span", { className: "ops-inline-flex" }, mkIcon("/azure-icons/vm-scale-sets.svg", "ops-ico"), domEl("strong", { text: displayName })),
              mkBadge(tone, n.status, true)
            ),
            domEl("div", { className: "ops-muted", text: `${n.model} · ${hostLabel}` }),
            domEl(
              "div",
              {
                className: "ops-gauge-row",
                attrs: {
                  "data-ut-title": `${displayName} · VRAM 점유`,
                  "data-ut-val": vramLabel,
                  "data-ut-meta": `경고 임계선 85% · 범위 ${hostLabel}`,
                  "data-ut-tone": hasVram && vramNum >= 75 ? "sre" : (hasVram ? "live" : "neutral"),
                },
              },
              domEl("div", { className: "ops-gauge-head" }, domEl("span", { text: "VRAM 점유 (임계 85%)" }), domEl("strong", { text: vramLabel })),
              domEl(
                "div",
                { className: `ops-meter-track${hasVram ? "" : " cs-track-unmeasured"}` },
                hasVram ? domEl("div", { className: `ops-meter-fill ${vramNum >= 75 ? "is-sre" : ""}`, style: `width:${vramNum}%` }) : null,
                domEl("span", { className: "ops-meter-threshold", style: "left:85%" })
              )
            ),
            domEl(
              "div",
              {
                className: "ops-gauge-row",
                attrs: {
                  "data-ut-title": `${displayName} · GPU 사용률`,
                  "data-ut-val": `${hasUtil ? utilNum + "%" : "미측정"} · ${tempTxt}`,
                  "data-ut-meta": `전력 ${powerTxt} · 임계선 90%`,
                  "data-ut-tone": hasUtil && utilNum >= 80 ? "sre" : (hasUtil ? "live" : "neutral"),
                },
              },
              domEl("div", { className: "ops-gauge-head" }, domEl("span", { text: "GPU 사용률 · 온도 · 전력" }), domEl("strong", { text: utilLabel })),
              domEl(
                "div",
                { className: `ops-meter-track${hasUtil ? "" : " cs-track-unmeasured"}` },
                hasUtil ? domEl("div", { className: `ops-meter-fill ${utilNum >= 80 ? "is-sre" : ""}`, style: `width:${utilNum}%` }) : null,
                domEl("span", { className: "ops-meter-threshold", style: "left:90%" })
              )
            )
          )
        );
      });
      grid.replaceChildren(frag);

      const cur = visibleNodes.find((x) => x.id === selectedGpuId) || visibleNodes[0];
      const curTone = safeTone(cur.tone);
      const curTemp = typeof cur.temp === "number" ? `${cur.temp}°C` : "미측정";
      const curPow = typeof cur.power === "number"
        ? (typeof cur.powerMax === "number" && cur.powerMax > 0 ? `${cur.power}W / ${cur.powerMax}W` : `${cur.power}W`)
        : "미측정";
      const curTempPow = (typeof cur.temp !== "number" && typeof cur.power !== "number") ? "데이터 없음 (미측정)" : `${curTemp} · ${curPow}`;

      const detailChildren = [
        domEl(
          "div",
          { className: "card-head" },
          domEl("div", null, domEl("h3", { className: "card-title", text: `${cur.displayName || cur.id} · ${cur.model || "GPU"}` }), domEl("p", { className: "card-desc", text: `호스트 ${cur.hostLabel || hRes(cur.sub)}` })),
          domEl("div", { className: "toolbar-inline" }, mkBadge(curTone, cur.status, true), mkCopyLinkBtn("gpu", cur.id))
        ),
        mkSummaryCard(cur.finding || "이상 징후 없이 정상 관측 중입니다."),
        mkKvGrid([
          ["VRAM 사용량", cur.vramGiB || "미측정"],
          ["GPU 사용률", typeof cur.util === "number" ? `${cur.util}%` : "미측정"],
          ["온도 / 전력", curTempPow],
          ["추론 대기열", typeof cur.queue === "number" ? `${cur.queue}건` : "미측정"],
        ]),
        domEl(
          "div",
          { className: "insp-card" },
          domEl("div", { className: "insp-title", text: "수집기 상태 · 권장 조치" }),
          cur.pipeline && cur.pipeline !== "-" ? mkKv("수집 파이프라인", cur.pipeline) : null,
          mkKv("권장 조치", (cur.action && cur.action !== "-") ? cur.action : (cur.connected ? "정상 관측 유지" : "수집기(dcgm-exporter) 연결 또는 VM 기동 확인"))
        ),
        (() => {
          const isNvidiaNode = String(cur.gpuVendor || "").toUpperCase() === "NVIDIA"
            || String(cur.model || "").toLowerCase().includes("nvidia");
          if (!isNvidiaNode) return null;
          const nvSum = window.__opsNvidiaCveSummary || null;
          const assess = cur.cveAssessment || null;
          const totalCves = nvSum ? Number(nvSum.total_cves || 0) : 0;
          const critCnt = nvSum ? Number(nvSum.critical_count || 0) : 0;
          const highCnt = nvSum ? Number(nvSum.high_count || 0) : 0;
          const kevCnt = nvSum ? Number(nvSum.kev_count || 0) : 0;
          const assessStatus = assess ? String(assess.assessment_status || "") : "";
          const vulnList = assess && Array.isArray(assess.vulnerable_cves) ? assess.vulnerable_cves : [];
          const prov = cur.driverProvenance || (assess && assess.driver_provenance) || null;
          const tierLabelMap = {
            tier0_defender_arg: "Tier 0 · Defender for Cloud ARG (Zero-Touch)",
            tier1_log_analytics: "Tier 1 · Azure Monitor Log Analytics (Zero-Touch)",
            tier2_dcgm_prometheus: "Tier 2 · DCGM Exporter / Prometheus (읽기 전용)",
            tier3_arm_extension_signal: "Tier 3 · ARM VM 확장 보조신호 (1.x ≠ 커널 드라이버, 패치 판정 불가)",
            tier4_opt_in_hitl_probe: "Tier 4 · Opt-In 승인 1줄 읽기 전용 조회",
          };
          const tierKey = prov && prov.source_tier ? String(prov.source_tier) : "";
          const provenanceLabel = tierLabelMap[tierKey] || "수집 출처 대기 중 (Zero-Touch 읽기 전용 기본)";
          const conflicts = prov && Array.isArray(prov.conflicting_sources) ? prov.conflicting_sources : [];
          const conflictDetail = conflicts.length
            ? conflicts.map((s) => `${s.source_provider || s.source_tier}: ${s.driver_version || "?"}`).join(" vs ")
            : "";
          const statusLabel = assessStatus === "conflicting_evidence"
            ? `출처 불일치 (안전 보류 · 수동 확인 필요: ${conflictDetail || "다중 소스 버전 상이"})`
            : assessStatus === "stale_driver_evidence"
              ? "관측 만료 (24시간 TTL 초과 · 신규 수집 대기)"
              : assessStatus === "extension_signal_only_unmeasured"
                ? `ARM 확장(${prov && prov.extension_version ? prov.extension_version : "설치됨"})만 확인됨 · 커널 드라이버 버전 미측정 (패치 판정 불가)`
                : assessStatus === "vulnerable_driver_branch"
                  ? `취약 드라이버 브랜치 확인 (${vulnList.length}건: ${vulnList.slice(0, 3).join(", ")})`
                  : assessStatus === "patched_driver_branch"
                    ? `패치 브랜치 확인 (${Number(assess.patched_checked_count || 0)}건 대조 통과)`
                    : assessStatus === "driver_version_unmeasured"
                      ? "Azure NVIDIA GPU VM 식별됨 · 드라이버 버전 미측정 (Zero-Touch 수집기 연결 또는 Opt-In Dry-Run 확인)"
                      : totalCves > 0
                        ? "드라이버 브랜치 수동 확인 필요"
                        : "NVIDIA CVE 피드 동기화 대기 중 (거버넌스에서 실시간 동기화 실행)";
          const vmTouchLabel = prov && prov.vm_touched
            ? "승인 후 1줄 읽기 전용 조회 (원시 출력 미보관)"
            : "VM 직접 접근 없음 (Zero-Touch · 자동 패치/재부팅 차단)";
          const topList = nvSum && Array.isArray(nvSum.top_cves) ? nvSum.top_cves.slice(0, 3) : [];
          return domEl(
            "div",
            { className: "insp-card" },
            domEl("div", { className: "insp-title", text: "NVIDIA GPU 드라이버 CVE 점검 · 안전 프로비넌스" }),
            cur.vmSize ? mkKv("Azure VM SKU", `${cur.vmSize}${cur.osType ? ` (${cur.osType})` : ""}`) : null,
            mkKv("드라이버 버전", cur.driverVersion ? `${cur.driverVersion}${cur.cudaVersion ? ` · CUDA ${cur.cudaVersion}` : ""}` : "미측정 (실측 전 패치 단정 금지)"),
            mkKv("수집 계층 · 출처", provenanceLabel),
            mkKv("안전 보증", vmTouchLabel),
            mkKv("동기화 NVIDIA CVE", totalCves > 0 ? `${totalCves.toLocaleString("ko-KR")}건 (치명 ${critCnt} · 높음 ${highCnt}${kevCnt > 0 ? ` · KEV ${kevCnt}` : ""})` : "0건 (피드 동기화 필요)"),
            mkKv("인식론 대조 상태", statusLabel),
            ...topList.map((c) => mkKv(c.cve_id || "CVE", `${String(c.severity || "").toUpperCase()} (CVSS ${Number(c.cvss_base_score || 0).toFixed(1)}) · ${c.primary_product_name || "NVIDIA GPU Driver"}`)),
            domEl(
              "div",
              { className: "toolbar-inline", style: "margin-top:8px;flex-wrap:wrap;gap:6px;" },
              domEl("a", {
                className: "cs-btn cs-btn-sm",
                attrs: { href: (nvSum && nvSum.governance_cve_url) || "/governance/rules?view=security&search=NVIDIA" },
                text: "거버넌스 NVIDIA GPU CVE 전체 보기",
              }),
              domEl("button", {
                type: "button",
                className: "cs-btn cs-btn-sm",
                attrs: { "data-action-surface": "sidebar" },
                text: "안전 조회 미리보기 (Dry-Run)",
                on: {
                  click: async () => {
                    try {
                      const res = await fetch("/api/v1/operations/gpu/driver-probe/dry-run", {
                        method: "POST",
                        headers: { "Content-Type": "application/json" },
                        body: JSON.stringify({ targets: [cur.id] }),
                      });
                      const data = await res.json();
                      const plan = data && data.plan ? data.plan : {};
                      const cmds = plan.whitelisted_commands && typeof plan.whitelisted_commands === "object"
                        ? Object.values(plan.whitelisted_commands)[0]
                        : "nvidia-smi --query-gpu=driver_version,name --format=csv,noheader";
                      const denials = Array.isArray(plan.denial_reasons) && plan.denial_reasons.length
                        ? plan.denial_reasons.join(" | ")
                        : "승인 대기 가능 (Opt-In 활성화됨)";
                      openDetailDrawer(
                        "Tier 4 안전 드라이버 조회 미리보기 (Dry-Run)",
                        `대상 노드: ${cur.displayName || cur.id} · VM 접근 없음`,
                        [
                          ["실행 여부", "Dry-Run 미리보기 전용 (VM 명령 미실행)"],
                          ["Opt-In 정책", plan.opt_in_enabled ? "활성화됨 (승인 필요)" : "기본 OFF (Zero-Touch 보호 중)"],
                          ["고정 1줄 명령", String(cmds || "nvidia-smi --query-gpu=driver_version,name --format=csv,noheader")],
                          ["안전 제한", `타임아웃 최대 ${plan.timeout_secs || 15}초 · 쿨다운 1시간 · 배치 상한 ${plan.max_blast_radius_vms || 5}대`],
                          ["중지 VM 보호", Array.isArray(plan.skipped_stopped_targets) && plan.skipped_stopped_targets.length ? `자동 제외 (${plan.skipped_stopped_targets.join(", ")})` : "중지 VM 깨우지 않음"],
                          ["드라이버/재부팅", "자동 패치 금지 · 재부팅 금지 · 원시 stdout 미보관"],
                          ["Dry-Run Digest", plan.dry_run_digest || "-"],
                          ["가드 판정", denials],
                        ],
                        "실제 VM에서 조회를 수행하려면 Opt-In 정책을 명시적으로 켜고, Dry-Run Digest에 대해 실행자와 분리된 인간 승인자가 승인해야 합니다. 자동 패치나 재부팅은 수행하지 않습니다.",
                        { itemId: cur.id, badgeText: "Dry-Run · 읽기 전용", badgeTone: "live", techFacts: [], footerLinks: [] }
                      );
                    } catch (_err) {
                      openDetailDrawer(
                        "Tier 4 안전 드라이버 조회 미리보기",
                        `대상 노드: ${cur.displayName || cur.id}`,
                        [["상태", "Dry-Run API 조회 실패 (VM 변경 없음)"]],
                        "네트워크 또는 백엔드 연결을 확인해 주세요.",
                        { itemId: cur.id, badgeText: "오류", badgeTone: "neutral", techFacts: [], footerLinks: [] }
                      );
                    }
                  },
                },
              })
            )
          );
        })(),
        cur.connected && (cur.rawResourceRef || cur.id)
          ? mkTechDetails([["대상 리소스 ID", cur.rawResourceRef || cur.id]])
          : null,
      ].filter(Boolean);
      if (!cur.connected) {
        detailChildren.push(
          domEl("button", {
            type: "button",
            className: "cs-btn cs-btn-accent",
            id: "gpuConnectGuideBtn",
            attrs: { "data-action-surface": "sidebar" },
            text: "수집기(dcgm-exporter) 연결 가이드 열기",
            on: {
              click: () => {
                openDetailDrawer(
                  "dcgm-exporter 수집기 연결 가이드",
                  `대상 노드: ${cur.displayName || cur.id}`,
                  [
                    ["대상 GPU 노드", cur.displayName || cur.id],
                    ["현재 상태", cur.status || "미연결"],
                    ["1단계", "클러스터에 dcgm-exporter DaemonSet 배포"],
                    ["2단계", "Prometheus / Azure Monitor 스크래핑 연결"],
                    ["3단계", "초기 설정 화면에서 수집기 프로브 재확인"],
                  ],
                  `${cur.displayName || cur.id} 노드의 GPU 메트릭 수집기가 연결되지 않아 지표가 미측정 상태입니다. 연결 후 60초 이내에 VRAM·온도·전력 지표가 반영됩니다.`,
                  {
                    itemId: cur.id,
                    badgeText: "수집기 가이드",
                    badgeTone: "neutral",
                    techFacts: [],
                    footerLinks: [{ label: "초기 설정으로 이동 →", href: "/settings/scope" }],
                  }
                );
              },
            },
          }),
          domEl("button", {
            type: "button",
            className: "cs-btn",
            attrs: { "data-action-surface": "navigate" },
            text: "초기 설정 체크리스트로 이동",
            on: {
              click: () => {
                location.href = "/settings/scope";
              },
            },
          })
        );
      } else {
        detailChildren.push(
          domEl("button", {
            type: "button",
            className: "cs-btn",
            attrs: { "data-action-surface": "chat" },
            text: "이 GPU 노드 추세 AI 질문하기",
            on: {
              click: () => openChatWithPrompt(
                `${selectedGpuId} GPU 노드의 실측 추세와 이상 징후를 설명해 줘.`,
                {
                  source_domain: "operations",
                  source_panel: "gpu",
                  entity_kind: "azure_resource",
                  entity_id: String(selectedGpuId || ""),
                  display_title: `${selectedGpuId} GPU 노드`,
                }
              ),
            },
          })
        );
      }
      replaceInspectorBody(detail, ...detailChildren);
    }
