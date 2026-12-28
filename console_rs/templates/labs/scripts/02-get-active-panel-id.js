    function getActivePanelId() {
      const visible = document.querySelector(".panel-view[data-panel-id]:not([hidden])");
      return visible ? visible.getAttribute("data-panel-id") : "labs";
    }

    function syncLabTabsChrome() {
      const pid = getActivePanelId();
      document.querySelectorAll("#slLabTabs [data-lab-tab]").forEach((btn) => {
        const on = btn.getAttribute("data-lab-tab") === pid;
        btn.classList.toggle("is-active", on);
        btn.setAttribute("aria-selected", String(on));
        btn.setAttribute("tabindex", on ? "0" : "-1");
      });
      const railLabs = document.getElementById("railLabsBtn");
      const railSettings = document.getElementById("railSettingsBtn");
      if (railLabs) railLabs.classList.add("is-active");
      if (railSettings) railSettings.classList.remove("is-active");
    }

    /* Generation counter & payload digest guard eliminate races and pulse jitter */
    let probeGeneration = 0;
    const lastHydratedDigest = {};
    const LAB_HYDRATORS = {};
    const LIVE_EMPTY_RENDERERS = {};

    function syncDisclosureBodies(rootEl) {
      const scope = rootEl || document.getElementById("fdaiMain") || document;
      scope.querySelectorAll("details").forEach((det) => {
        const apply = () => {
          Array.from(det.children).forEach((ch) => {
            if (ch.tagName && ch.tagName.toLowerCase() === "summary") return;
            ch.hidden = !det.open;
          });
        };
        apply();
        if (!det.dataset.slToggleGuarded) {
          det.dataset.slToggleGuarded = "1";
          det.addEventListener("toggle", apply);
        }
      });
    }

    function syncTableColumnAlignment(rootEl) {
      const scope = rootEl || document.getElementById("fdaiMain") || document;
      scope.querySelectorAll("table.cs-table").forEach((tbl) => {
        const ths = Array.from(tbl.querySelectorAll("thead tr:first-child th"));
        if (!ths.length) return;
        const numIdx = new Set();
        ths.forEach((th, idx) => {
          if (th.classList.contains("sl-table-num")) numIdx.add(idx);
        });
        tbl.querySelectorAll("tbody tr").forEach((tr) => {
          const tds = Array.from(tr.children).filter((el) => el.tagName && el.tagName.toLowerCase() === "td");
          if (tds.length !== ths.length) return;
          tds.forEach((td, idx) => {
            td.classList.toggle("sl-table-num", numIdx.has(idx));
            if (!numIdx.has(idx)) {
              const txt = (td.textContent || "").trim();
              if (txt.length > 26 && !td.hasAttribute("title") && !td.querySelector(".cs-badge, .cs-status-inline")) {
                td.title = txt;
              }
            }
          });
        });
      });
    }

    function enhancePanelTips(pid) {
      const activeSection = pid
        ? document.querySelector(`.panel-view[data-panel-id="${pid}"]`)
        : document.getElementById("fdaiMain");
      syncDisclosureBodies(activeSection);
      syncTableColumnAlignment(activeSection);
      if (typeof syncLabsLocaleAwareElements === "function") syncLabsLocaleAwareElements(activeSection);
      if (!(window.fdaiTip && typeof window.fdaiTip.enhance === "function")) return;
      if (activeSection) window.fdaiTip.enhance(activeSection);
    }

    let activeProbeController = null;
    let activePanelEpoch = 0;
    let lastActivatedLabPanel = null;
    let lastLiveSyncMs = 0;
    const lastHydratedAt = {};
    const pendingPanelRender = new Set();

    function setApiErrorBanner(visible, title, desc) {
      const banner = document.getElementById("slApiErrorBanner");
      if (!banner) return;
      if (!visible) {
        banner.hidden = true;
        return;
      }
      setTxt("slApiErrorTitle", title || "실측 데이터를 불러오지 못했습니다");
      setTxt("slApiErrorDesc", desc || "로컬 관측 저장소 연결을 확인한 뒤 다시 시도하세요.");
      banner.hidden = false;
    }

    document.getElementById("slApiRetryBtn")?.addEventListener("click", (ev) => {
      const pid = getActivePanelId();
      setApiErrorBanner(false);
      refreshLabPanelWithFeedback(ev.currentTarget, pid);
    });

    function isReducedMotionActive() {
      return document.documentElement.getAttribute("data-reduced-motion") === "true"
        || document.body?.getAttribute("data-reduced-motion") === "true"
        || Boolean(window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches);
    }

    function syncLiveFreshnessStale() {
      if (document.hidden || !lastLiveSyncMs) return;
      const ageSec = Math.floor((Date.now() - lastLiveSyncMs) / 1000);
      const syncBtn = document.getElementById("slLiveSyncNowBtn");
      if (ageSec >= 45) {
        const badge = document.getElementById("slLivePulseBadge");
        const bar = document.getElementById("slLiveBoundaryBar");
        if (badge) setBadge(badge, "tone-sre", "동기화 지연 (Stale)");
        if (bar) bar.setAttribute("data-pulse-status", "stale");
        setTxt("slLivePulseText", `마지막 동기화 후 ${ageSec}초 경과 · 우측 버튼으로 즉시 갱신`);
        if (syncBtn) syncBtn.hidden = false;
      } else if (syncBtn && !syncBtn.hidden) {
        syncBtn.hidden = true;
      }
    }
    const liveFreshnessTimerId = labSetInterval(syncLiveFreshnessStale, 15000);

    function updateLastProbeReltime(isoTs, probeOk) {
      const el = document.getElementById("slLastProbeTime");
      const retryBtn = document.getElementById("slLiveProbeRetryBtn");
      const stamp = isoTs || new Date().toISOString();
      if (el) {
        el.setAttribute("data-live-reltime", stamp);
        el.setAttribute("data-fdai-reltime", stamp);
        el.setAttribute("datetime", stamp);
        el.dataset.tzClockOnly = "1";
        labStampTzEl(el, stamp, probeOk ? "최근 확인 " : "확인 실패 ", "");
      }
      if (retryBtn) retryBtn.hidden = Boolean(probeOk);
    }

    document.getElementById("slLiveSyncNowBtn")?.addEventListener("click", (ev) =>
      refreshLabPanelWithFeedback(ev.currentTarget, getActivePanelId()));
    document.getElementById("slLiveProbeRetryBtn")?.addEventListener("click", (ev) =>
      refreshLabPanelWithFeedback(ev.currentTarget, getActivePanelId()));

    const labPanelAbortHooks = [];
    function registerLabPanelAbort(fn) {
      if (typeof fn === "function") labPanelAbortHooks.push(fn);
    }
    function abortPendingLabRequests() {
      if (activeProbeController) {
        try { activeProbeController.abort(); } catch (_e) { window.__fdaiReportDiag?.("labs", _e); }
        activeProbeController = null;
      }
      labPanelAbortHooks.forEach((fn) => {
        try { fn(); } catch (_e) { window.__fdaiReportDiag?.("labs", _e); }
      });
    }

    window.addEventListener("offline", () => {
      abortPendingLabRequests();
      const badge = document.getElementById("slLivePulseBadge");
      const bar = document.getElementById("slLiveBoundaryBar");
      const syncBtn = document.getElementById("slLiveSyncNowBtn");
      if (badge) setBadge(badge, "tone-sre", "연결 재시도 대기");
      if (bar) bar.setAttribute("data-pulse-status", "offline");
      setTxt("slLivePulseText", "네트워크 연결이 끊어졌습니다 · 복구 시 자동 재동기화됩니다.");
      if (syncBtn) syncBtn.hidden = false;
    });

    let labsAutoRefreshTimerId = null;
    let labsAutoRefreshMs = 0;

    function applyLabsRefreshInterval(ms) {
      if (labsAutoRefreshTimerId !== null) {
        labClearInterval(labsAutoRefreshTimerId);
        labsAutoRefreshTimerId = null;
      }
      const intervalMs = Number(ms || 0);
      labsAutoRefreshMs = Number.isFinite(intervalMs) && intervalMs >= 5000 ? intervalMs : 0;
      if (labsAutoRefreshMs > 0) {
        labsAutoRefreshTimerId = labSetInterval(() => {
          if (document.hidden) return;
          if (typeof isLabInteractiveSurfaceBusy === "function" && isLabInteractiveSurfaceBusy()) return;
          const pid = getActivePanelId();
          probePanelApi(pid, buildActiveLabQuery(pid), { fromPulse: true, skipDeepLink: true });
        }, labsAutoRefreshMs);
      }
    }

    window.addEventListener("fdai:refresh-interval-change", (ev) => {
      const nextMs = Number(ev?.detail?.ms ?? ev?.detail?.intervalMs ?? 0);
      applyLabsRefreshInterval(nextMs);
    });
    if (window.fdaiRefreshControl && typeof window.fdaiRefreshControl.getMs === "function") {
      try {
        applyLabsRefreshInterval(window.fdaiRefreshControl.getMs());
      } catch (_e) {
        window.__fdaiReportDiag?.("labs", _e);
      }
    }

    window.addEventListener("pagehide", () => {
      labClearInterval(liveFreshnessTimerId);
      if (labsAutoRefreshTimerId !== null) {
        labClearInterval(labsAutoRefreshTimerId);
        labsAutoRefreshTimerId = null;
      }
      if (typeof toastTimer === "number" || toastTimer) {
        window.clearTimeout(toastTimer);
        toastTimer = null;
      }
      labClearAllIntervals();
      abortPendingLabRequests();
    });

    window.addEventListener("online", () => {
      const pid = getActivePanelId();
      const syncBtn = document.getElementById("slLiveSyncNowBtn");
      if (syncBtn) syncBtn.hidden = true;
      probePanelApi(pid, buildActiveLabQuery(pid), { force: true });
    });

    async function probePanelApi(pid, querySuffix, opts) {
      const gen = ++probeGeneration;
      const panelEpoch = activePanelEpoch;
      const badge = document.getElementById("slLiveStatusBadge");
      const targetSection = document.querySelector(`.panel-view[data-panel-id="${pid}"]`);
      const bar = document.getElementById("slLiveBoundaryBar");
      const isCatalogPanel = String(pid || "").startsWith("components-");
      document.body.classList.toggle("is-labs-catalog-view", isCatalogPanel);
      if (isCatalogPanel) {
        setApiErrorBanner(false);
        labSetBusy(targetSection, false);
        labSetBusy(bar, false);
        if (badge) {
          setBadge(badge, "tone-live", "디자인 시스템 · 표준 카탈로그");
          badge.setAttribute("data-ut-val", "표준 컴포넌트");
          badge.setAttribute("data-ut-body", "Calm Slate 디자인 시스템의 1:1 실측 UI 표본과 툴팁·버튼 동작을 검증하는 화면입니다.");
          badge.setAttribute("data-ut-tone", "live");
          badge.setAttribute("data-hydrated-panel", pid);
          badge.setAttribute("data-hydrated-source", "catalog");
        }
        if (typeof window.fdaiInitLabsComponentPanel === "function") {
          window.fdaiInitLabsComponentPanel(pid);
        }
        return { ok: true, status: 200, data: null, skippedForCatalog: true };
      }

      const base = LAB_API_MAP[pid] || LAB_API_MAP.labs;
      const url = querySuffix ? `${base}?${querySuffix}` : base;
      const digestKey = `${pid}::${querySuffix || ""}`;
      if (!(opts && opts.force) && lastHydratedAt[digestKey] && (Date.now() - lastHydratedAt[digestKey] < 1500)) {
        return { ok: true, status: 200, data: null, skippedCached: true };
      }
      if (activeProbeController) {
        try { activeProbeController.abort(); } catch (_e) { window.__fdaiReportDiag?.("labs", _e); }
      }
      const controller = typeof AbortController === "function" ? new AbortController() : null;
      activeProbeController = controller;
      let timedOut = false;
      const timeoutId = controller ? window.setTimeout(() => {
        timedOut = true;
        try { controller.abort(); } catch (_e) { window.__fdaiReportDiag?.("labs", _e); }
      }, 8000) : null;
      labSetBusy(targetSection, true);
      labSetBusy(bar, true);
      if (badge) {
        badge.setAttribute("data-hydrated-panel", "loading");
        badge.setAttribute("data-hydrated-source", "pending");
      }
      let res;
      try {
        const useCustomAbort = Boolean(controller && !(window.fdaiV1Live && typeof window.fdaiV1Live.fetchJson === "function"));
        if (!useCustomAbort && window.fdaiV1Live && typeof window.fdaiV1Live.fetchJson === "function") {
          res = await window.fdaiV1Live.fetchJson(url, controller ? { signal: controller.signal } : undefined);
        } else {
          const r = await fetch(url, {
            headers: { Accept: "application/json" },
            signal: controller ? controller.signal : undefined
          });
          if (!r.ok) res = { ok: false, status: r.status, data: null };
          else res = { ok: true, status: r.status, data: await r.json() };
        }
      } catch (err) {
        if (err && err.name === "AbortError" && !timedOut) {
          return { ok: false, status: 0, data: null, aborted: true };
        }
        res = { ok: false, status: 0, data: null, timedOut };
      } finally {
        if (timeoutId !== null) window.clearTimeout(timeoutId);
        if (activeProbeController === controller) activeProbeController = null;
        labSetBusy(targetSection, false);
        labSetBusy(bar, false);
      }
      if (res && res.aborted) return res;
      if (gen !== probeGeneration || panelEpoch !== activePanelEpoch || pid !== getActivePanelId() || !badge) return res;

      const activeSection = document.querySelector(`.panel-view[data-panel-id="${pid}"]`);
      if (res.ok && res.data) {
        const state = res.data.measurement_status || res.data.measurement_state || "not-measured";
        const scope = res.data.isolation?.sandbox_scope || "lab-sandbox";
        const src = res.data.source || "operator-service";
        const reasonCode = res.data.reason_code || "none";
        if (state === "measured" && res.data.data && typeof res.data.data === "object") {
          setApiErrorBanner(false);
          lastLiveSyncMs = Date.now();
          updateLastProbeReltime(new Date().toISOString(), true);
          const pulseBadge = document.getElementById("slLivePulseBadge");
          const syncNowBtn = document.getElementById("slLiveSyncNowBtn");
          if (pulseBadge) setBadge(pulseBadge, "tone-live", "실시간 관측 중");
          if (bar) bar.setAttribute("data-pulse-status", "live");
          if (syncNowBtn) syncNowBtn.hidden = true;
          setTxt("slLivePulseText", "실시간 관측 연결됨 · 최신 동기화 완료");
          if (pid === "threat-map" && window.fdaiThreatMapEngine && typeof window.fdaiThreatMapEngine.refreshAll === "function") {
            window.fdaiThreatMapEngine.refreshAll();
          }
          const srcLabel = src === "postgres-direct" ? "로컬 실측 연결" : "실측 연결";
          const scopeLabel = scope === "lab-sandbox" ? "읽기 전용" : scope;
          setBadge(badge, "tone-live", `Live · ${srcLabel} (${scopeLabel})`);
          badge.setAttribute("data-sandbox-scope", scope);
          badge.setAttribute("data-ut-val", `${srcLabel} (${scopeLabel})`);
          badge.setAttribute("data-ut-body", `실제 관측 데이터 소스에서 최신 실험실 상태를 수신했습니다.`);
          badge.setAttribute("data-ut-meta", `연결 상태: ${srcLabel} · 격리 범위: 읽기 전용`);
          badge.setAttribute("data-ut-tone", "live");
          lastHydratedAt[digestKey] = Date.now();
          pendingPanelRender.delete(pid);
          let nextDigest = "";
          try { nextDigest = JSON.stringify(res.data.data); } catch (_e) { nextDigest = String(Date.now()); }
          const unchanged = !(opts && opts.force) && !(opts && opts.skipRebuild) && lastHydratedDigest[digestKey] === nextDigest;
          const suppressPulseDom = Boolean(opts && opts.fromPulse) && isLabInteractiveSurfaceBusy();
          if (!unchanged && !suppressPulseDom && typeof LAB_HYDRATORS[pid] === "function") {
            const preservedItem = requestedLabItem(pid)
              || (pid === "assurance-twin" ? activeTwinPrKey : null)
              || (pid === "forecast-learning" ? activeForecastItemId : null)
              || (pid === "conversation-assurance" ? activeConvId : null)
              || (pid === "context-selection-comparisons" ? activeAbRunId : null);
            lastHydratedDigest[digestKey] = nextDigest;
            LAB_HYDRATORS[pid](res.data.data, res.data, opts || {});
            enhanceLabCode(activeSection);
            if (pid === getActivePanelId() && !(opts && opts.skipDeepLink)) {
              restoreLabDeepLink(pid, {
                fallbackItem: (pid === "assurance-twin" && activeTwinPrKey) || preservedItem,
                fromPulse: Boolean(opts && opts.fromPulse),
                skipFocus: Boolean(opts && opts.fromPulse),
                skipAutoOpen: Boolean(opts && opts.fromPulse)
              });
            }
            if (opts && opts.fromPulse) {
              shimmerActivePanelOnPulse(true);
            }
          }
          syncStreamingIndicators(true);
          if (activeSection) activeSection.setAttribute("data-live-hydrated", src);
          badge.setAttribute("data-hydrated-panel", pid);
          badge.setAttribute("data-hydrated-source", src);
          if (!unchanged && !suppressPulseDom) {
            enhancePanelTips(pid);
          }
        } else {
          syncStreamingIndicators(false);
          const isDbDown = reasonCode === "postgres_unreachable" || reasonCode === "db_unreachable";
          const rawReason = String(res.data.reason || "").trim();
          const isOptionalSourceMissing = /projection unavailable|HTTP 404|HTTP 503|not_found/i.test(rawReason) || reasonCode === "upstream_unavailable";
          const reasonMsg = isDbDown
            ? "로컬 관측 데이터베이스에 연결할 수 없습니다"
            : (pid === "assurance-twin" && isOptionalSourceMissing
              ? "아직 수집된 사전 검증 기록이 없습니다. 위 시뮬레이터로 변경 영향을 바로 점검할 수 있습니다."
              : (reasonCode === "upstream_unreachable" || /operator-service|offline|unreachable/i.test(rawReason)
                ? "운영 API 미연결"
                : (/unauthenticated|unauthorized|401|403/i.test(rawReason)
                  ? "운영 API 인증 필요"
                  : (/timeout|timed out/i.test(rawReason)
                    ? "운영 API 응답 시간 초과"
                    : (rawReason && !/[A-Za-z]{4,}/.test(rawReason) ? rawReason : "아직 수집된 실측 데이터가 없습니다")))));
          if (isDbDown) {
            setApiErrorBanner(true, "로컬 관측 데이터베이스 연결 끊김", "로컬 관측 저장소 연결이 복구되면 [다시 시도]를 누르세요.");
            updateLastProbeReltime(new Date().toISOString(), false);
          } else {
            setApiErrorBanner(false);
            updateLastProbeReltime(new Date().toISOString(), true);
          }
          const nmScopeLabel = scope === "lab-sandbox" ? "읽기 전용" : scope;
          setBadge(badge, "tone-neutral", `Live · 데이터 없음 (${nmScopeLabel})`);
          badge.setAttribute("data-ut-val", "미측정");
          badge.setAttribute("data-ut-body", `${reasonMsg} · 실측 데이터 수신 대기`);
          badge.setAttribute("data-ut-meta", `사유 코드: ${reasonCode}`);
          badge.setAttribute("data-ut-tone", "neutral");
          delete lastHydratedDigest[`${pid}::${querySuffix || ""}`];
          if (typeof LIVE_EMPTY_RENDERERS[pid] === "function") {
            LIVE_EMPTY_RENDERERS[pid](reasonMsg);
          }
          if (activeSection) activeSection.setAttribute("data-live-hydrated", "not-measured");
          badge.setAttribute("data-hydrated-panel", pid);
          badge.setAttribute("data-hydrated-source", "not-measured");
          enhancePanelTips(pid);
        }
      } else {
        updateLastProbeReltime(new Date().toISOString(), false);
        setApiErrorBanner(
          true,
          res && res.timedOut ? "실험실 실측 조회 시간이 초과되었습니다 (8초)" : "실험실 실측 API 응답을 받지 못했습니다",
          "예제 데이터나 0으로 대체하지 않고 미측정 상태를 유지합니다. [다시 시도]로 다시 조회하세요."
        );
        setBadge(badge, "tone-neutral", "Live: 미측정");
        badge.setAttribute("data-ut-val", "미측정");
        badge.setAttribute("data-ut-body", "실측 API 응답을 받을 수 없어 예제 대신 미측정으로 표시합니다.");
        badge.setAttribute("data-ut-meta", `요청 경로: ${url}`);
        badge.setAttribute("data-ut-tone", "neutral");
        delete lastHydratedDigest[`${pid}::${querySuffix || ""}`];
        if (typeof LIVE_EMPTY_RENDERERS[pid] === "function") {
          LIVE_EMPTY_RENDERERS[pid]("아직 수집된 실측 기록이 없습니다");
        }
        if (activeSection) activeSection.setAttribute("data-live-hydrated", "not-measured");
        badge.setAttribute("data-hydrated-panel", pid);
        badge.setAttribute("data-hydrated-source", "not-measured");
        enhancePanelTips(pid);
      }
      return res;
    }

    function activateLabPanel(pid) {
      if (pid && pid.startsWith("settings-")) {
        window.location.href = Sel.buildUrl(pid, "");
        return;
      }
      const targetId = LAB_IDS.has(pid) ? pid : "labs";
      const views = document.querySelectorAll(".panel-view[data-panel-id]");
      let target = document.querySelector(`.panel-view[data-panel-id="${targetId}"]`);
      if (!target) target = views[0];
      if (!target) return;
      const resolvedId = target.getAttribute("data-panel-id") || "labs";
      if (lastActivatedLabPanel && lastActivatedLabPanel !== resolvedId) {
        abortPendingLabRequests();
      }
      lastActivatedLabPanel = resolvedId;
      activePanelEpoch += 1;
      const title = target.getAttribute("data-panel-title") || "실험실 개요";
      const summary = target.getAttribute("data-panel-summary") || "";
      views.forEach((v) => { v.hidden = v !== target; });
      setTxt("activePanelTitle", title);
      if (summary) setTxt("activePanelSubtitle", summary);
      const ctxText = `개발 전용 실험실 / ${title}`;
      setTxt("chatCtxBadge", ctxText);
      setTxt("chatInspContext", ctxText);
      if (summary) setTxt("chatInspSummary", `${title} 컨텍스트 요약: ${summary} (격리 범위: lab-sandbox · 부작용 0건)`);
      syncLabTabsChrome();
      window.requestAnimationFrame(() => {
        window.dispatchEvent(new Event("resize"));
        enhancePanelTips(resolvedId);
      });
      if (pendingPanelRender.has(resolvedId)) {
        pendingPanelRender.delete(resolvedId);
        if (typeof LIVE_EMPTY_RENDERERS[resolvedId] === "function") {
          LIVE_EMPTY_RENDERERS[resolvedId]("Live 실측 데이터 조회 중...");
        }
      }
      probePanelApi(resolvedId, buildActiveLabQuery(resolvedId), { force: true });
    }

    function navigateToLabPanel(pid, itemId) {
      if (!pid) return;
      if (pid.startsWith("settings-")) {
        window.location.href = Sel.buildUrl(pid, itemId || "");
        return;
      }
      const resolved = LAB_IDS.has(pid) ? pid : "labs";
      const cleanUrl = Sel.buildUrl(resolved, itemId || "");
      if (location.pathname + location.search !== cleanUrl || location.hash) {
        try { history.pushState({ panelId: resolved, itemId: itemId || null }, "", cleanUrl); } catch (_e) { window.__fdaiReportDiag?.("labs", _e); }
      }
      activateLabPanel(resolved);
    }

    /* Event delegation for all module launchers and tab triggers */
    const mainCanvasEl = document.getElementById("fdaiMain");
    if (mainCanvasEl) {
      mainCanvasEl.addEventListener("click", (ev) => {
        const navEl = ev.target instanceof Element ? ev.target.closest("[data-sl-nav], [data-lab-tab]") : null;
        if (!navEl) return;
        if (navEl.tagName === "A" && (ev.metaKey || ev.ctrlKey || ev.shiftKey || ev.altKey || ev.button !== 0)) return;
        if (navEl.tagName === "A") ev.preventDefault();
        const pid = navEl.getAttribute("data-sl-nav") || navEl.getAttribute("data-lab-tab");
        if (pid) {
          document.querySelectorAll("#slLauncherGrid .sl-launcher-card[data-sl-nav]").forEach((c) => {
            c.setAttribute("aria-pressed", String(c.getAttribute("data-sl-nav") === pid));
          });
          navigateToLabPanel(pid);
          window.fdaiAnnounce?.(`${pid} 실험 패널로 이동했습니다.`);
        }
      });
    }

    /* WAI-ARIA tablist keyboard navigation (ArrowLeft / ArrowRight / Home / End) */
    const labTabsList = Array.from(document.querySelectorAll("#slLabTabs [data-lab-tab]"));
    labTabsList.forEach((tab, idx) => {
      tab.addEventListener("keydown", (ev) => {
        let nextIdx = -1;
        if (ev.key === "ArrowRight") nextIdx = (idx + 1) % labTabsList.length;
        else if (ev.key === "ArrowLeft") nextIdx = (idx - 1 + labTabsList.length) % labTabsList.length;
        else if (ev.key === "Home") nextIdx = 0;
        else if (ev.key === "End") nextIdx = labTabsList.length - 1;
        if (nextIdx >= 0) {
          ev.preventDefault();
          const nextTab = labTabsList[nextIdx];
          nextTab.focus();
          const pid = nextTab.getAttribute("data-lab-tab");
          if (pid) navigateToLabPanel(pid);
        }
      });
    });

    async function refreshLabPanelWithFeedback(btn, pid) {
      if (btn.disabled || btn.getAttribute("aria-busy") === "true") return;
      const origTxt = btn.textContent;
      btn.disabled = true;
      labSetBusy(btn, true);
      btn.textContent = "조회 중...";
      try {
        const query = new URLSearchParams(buildActiveLabQuery(pid) || "");
        if (pid === "assurance-twin" && activeTwinPrKey) {
          const review = activeTwinPrMap[activeTwinPrKey]?.reviewKey;
          if (review) query.set("review", review);
        }
        const result = await probePanelApi(pid, query.toString(), { force: true });
        if (pid !== getActivePanelId() || result?.aborted) return;
        const measured = result?.ok && (result.data?.measurement_status || result.data?.measurement_state) === "measured";
        toast(measured ? "실측 기록을 다시 조회했습니다. 운영 변경은 하지 않았습니다."
          : result?.ok ? "조회했지만 실측 기록이 없습니다."
            : "기록을 조회하지 못했습니다. 연결 상태와 오류 안내를 확인하세요.");
      } finally {
        btn.disabled = btn.id === "slTwinReloadBtn" && !activeTwinPrKey;
        labSetBusy(btn, false);
        btn.textContent = origTxt;
      }
    }
    document.getElementById("slLabsRefreshBtn")?.addEventListener("click", (ev) =>
      refreshLabPanelWithFeedback(ev.currentTarget, getActivePanelId()));
    document.getElementById("slTwinReloadBtn")?.addEventListener("click", (ev) =>
      refreshLabPanelWithFeedback(ev.currentTarget, "assurance-twin"));

    function syncLiveBoundaryBarVisibility() {
      const bar = document.getElementById("slLiveBoundaryBar");
      if (!bar) return;
      bar.hidden = false;
    }

    let lastLabPulseTick = -1;
    let lastLabPulseSig = "";
    let lastLabPulseRefreshMs = 0;
    let pendingPulseWhileHidden = null;

    document.addEventListener("visibilitychange", () => {
      if (!document.hidden && pendingPulseWhileHidden) {
        const queued = pendingPulseWhileHidden;
        pendingPulseWhileHidden = null;
        handleLabLivePulse(queued);
      }
    });

    function buildActiveLabQuery(pid) {
      const parts = [];
      if (pid === "aks-commerce") {
        parts.push(`service_id=${encodeURIComponent(activeAksService || "order-fulfillment")}`);
      }
      const sub = getGlobalSubscriptionFilter();
      const scope = labUrlParam("scope");
      const subscription = labUrlParam("sub") || labUrlParam("subscription");
      if (scope && scope !== "all") parts.push(`scope=${encodeURIComponent(scope)}`);
      if (subscription && subscription !== "all") parts.push(`subscription=${encodeURIComponent(subscription)}`);
      if (!scope && !subscription && sub) parts.push(`subscription=${encodeURIComponent(sub)}`);
      if (pid === "assurance-twin") {
        const review = labUrlParam("review") || requestedLabItem(pid);
        const reviewKey = activeTwinPrMap[review]?.reviewKey || review;
        if (reviewKey) parts.push(`review=${encodeURIComponent(reviewKey)}`);
      }
      if (pid === "forecast-learning") {
        const period = document.getElementById("slForecastPeriodFilter")?.value || labUrlParam("period");
        const model = document.getElementById("slForecastModelFilter")?.value || labUrlParam("model");
        if (period && period !== "14d") parts.push(`period=${encodeURIComponent(period)}`);
        if (model && model !== "all") parts.push(`model=${encodeURIComponent(model)}`);
      }
      return parts.length ? parts.join("&") : undefined;
    }

    function handleLabLivePulse(payload) {
      syncLiveBoundaryBarVisibility();
      if (!payload || typeof payload !== "object") return;
      if (document.hidden) {
        pendingPulseWhileHidden = payload;
        return;
      }
      const bar = document.getElementById("slLiveBoundaryBar");
      const badge = document.getElementById("slLivePulseBadge");
      if (!bar || !badge) return;

      const tickNum = typeof payload.tick === "number" ? payload.tick : null;
      if (tickNum !== null && tickNum === lastLabPulseTick) return;
      const pulseSig = [
        payload.measurement_status || "",
        payload.ontology_resources_total ?? "",
        payload.audit_latest_seq ?? "",
        payload.journal_watermark ?? "",
        payload.delta_audit ?? 0,
        payload.delta_watermark ?? 0
      ].join("|");
      if (pulseSig && pulseSig === lastLabPulseSig && !Number(payload.delta_audit || 0) && !Number(payload.delta_watermark || 0)) {
        if (tickNum !== null) lastLabPulseTick = tickNum;
        return;
      }
      lastLabPulseSig = pulseSig;
      if (tickNum !== null) lastLabPulseTick = tickNum;

      const status = payload.measurement_status || "not-measured";
      const dbLat = typeof payload.db_latency_ms === "number" ? `${payload.db_latency_ms}ms` : "미측정";
      const deltaAudit = Number(payload.delta_audit || 0);
      const deltaWm = Number(payload.delta_watermark || 0);
      const hasDelta = deltaAudit > 0 || deltaWm > 0;
      const ontTxt = payload.ontology_resources_total != null ? `${Number(payload.ontology_resources_total).toLocaleString()}건` : "미측정";
      const cloudResCnt = typeof lastLabsSummaryData?.cloud_resource_count === "number" ? lastLabsSummaryData.cloud_resource_count : null;
      const scopeSummaryTxt = cloudResCnt != null
        ? `관측 리소스 ${cloudResCnt.toLocaleString()}개 (전체 항목 ${ontTxt})`
        : `전체 항목 ${ontTxt}`;
      const techMeta = [
        payload.audit_latest_seq != null ? `운영 이력 순번 #${payload.audit_latest_seq}` : null,
        payload.journal_watermark != null ? `동기화 기준 #${payload.journal_watermark}` : null,
        tickNum !== null ? `확인 #${tickNum}` : null
      ].filter(Boolean).join(" · ");

      bar.setAttribute("data-pulse-status", status);
      bar.setAttribute("data-pulse-tick", tickNum !== null ? String(tickNum) : "0");
      bar.setAttribute("data-ut-title", "실시간 관측 상태 (읽기 전용 격리)");
      bar.setAttribute("data-ut-val", status === "measured" ? `응답 ${dbLat}` : "미측정");
      bar.setAttribute("data-ut-body", status === "measured"
        ? `${scopeSummaryTxt} 기준으로 실험실 데이터가 자동 동기화됩니다. 운영 환경과는 완전히 격리되어 있습니다.`
        : "로컬 관측 기록 연결을 기다리는 중입니다.");
      if (techMeta) bar.setAttribute("data-ut-meta", techMeta);
      bar.setAttribute("data-ut-tone", status === "measured" ? "live" : "neutral");
      bar.classList.add("is-pulse-beat");
      window.setTimeout(() => { bar.classList.remove("is-pulse-beat"); }, 320);

      if (status === "measured") {
        lastLiveSyncMs = Date.now();
        const syncBtn = document.getElementById("slLiveSyncNowBtn");
        if (syncBtn) syncBtn.hidden = true;
        const syncIso = payload.emitted_at || payload.timestamp || new Date().toISOString();
        const pulseTxtEl = document.getElementById("slLivePulseText");
        setBadge(badge, "tone-live", hasDelta ? "실시간 변경 감지" : "실시간 관측 중");
        if (pulseTxtEl) {
          pulseTxtEl.dataset.tzClockOnly = "1";
          labStampTzEl(
            pulseTxtEl,
            syncIso,
            hasDelta ? "새 관측 변경 감지 · 동기화 " : "실시간 관측 연결됨 · 동기화 ",
            ` · 응답 ${dbLat}`
          );
        }
        const rightMeta = hasDelta
          ? `변경 +${deltaAudit + deltaWm}건 반영 · ${scopeSummaryTxt} · 읽기 전용 격리`
          : `${scopeSummaryTxt} · 읽기 전용 격리 · 운영 변경 없음`;
        setTxt("slLivePulseMeta", rightMeta);
        syncStreamingIndicators(true);
        const busySurface = isLabInteractiveSurfaceBusy();
        if (!busySurface) {
          if (hasDelta) {
            Shim.pulse(bar);
            Shim.pulse(badge);
          } else {
            Shim.border(bar);
            Shim.border(badge);
          }
        }
        if (hasDelta && !busySurface) {
          const now = Date.now();
          if (now - lastLabPulseRefreshMs >= 60000) {
            lastLabPulseRefreshMs = now;
            const pid = getActivePanelId();
            probePanelApi(pid, buildActiveLabQuery(pid), { skipDeepLink: true, fromPulse: true });
          }
        }
      } else {
        setBadge(badge, "tone-neutral", "실시간 관측 미측정");
        setTxt(
          "slLivePulseText",
          "실시간 관측 미측정 · 로컬 관측 기록 연결 대기 중"
        );
        setTxt("slLivePulseMeta", "읽기 전용 격리 · 운영 변경 없음");
        syncStreamingIndicators(false);
      }
    }

    window.addEventListener("fdai:live-pulse", (ev) => {
      handleLabLivePulse(ev && ev.detail ? ev.detail : null);
    });

    const panelObserver = new MutationObserver(syncLabTabsChrome);
    document.querySelectorAll(".panel-view[data-panel-id]").forEach((el) => {
      panelObserver.observe(el, { attributes: true, attributeFilter: ["hidden"] });
    });

    let lastLabUrlItemSig = "";
    const syncLabFromUrl = (ev) => {
      if (isWritingLabUrlState) return;
      const scopeRefreshed = syncGlobalSubscriptionScope(true);
      const evPid = ev && ev.detail && typeof ev.detail.panelId === "string" ? ev.detail.panelId : "";
      const pid = evPid && LAB_IDS.has(evPid)
        ? evPid
        : (typeof window.fdaiResolvePanelFromLocation === "function"
          ? window.fdaiResolvePanelFromLocation()
          : (location.pathname.split("/")[2] || "labs"));
      if (pid && pid.startsWith("settings-")) {
        window.location.href = Sel.buildUrl(pid, "");
        return;
      }
      const resolved = LAB_IDS.has(pid) ? pid : "labs";
      if (ev && ev.type === "popstate") {
        if (typeof resetAutoOpenedDeepLinkForPanel === "function") resetAutoOpenedDeepLinkForPanel(resolved);
        applyLabUrlFiltersToDom(resolved);
        if (resolved === "labs" && typeof filterSummaryRuns === "function") filterSummaryRuns();
        if (resolved === "assurance-twin" && typeof filterTwinRows === "function") filterTwinRows();
        if (resolved === "conversation-assurance" && typeof filterConv === "function") filterConv();
        if (resolved === "context-selection-comparisons" && typeof filterAbRows === "function") filterAbRows();
      }
      const targetSec = document.querySelector(`.panel-view[data-panel-id="${resolved}"]`);
      const currentHydrated = targetSec ? (targetSec.getAttribute("data-live-hydrated") || "") : "";
      const needsHydration = pendingPanelRender.has(resolved)
        || !currentHydrated;
      const deepItem = requestedLabItem(resolved);
      const urlItemSig = `${resolved}|${deepItem}|${labUrlParam("q")}`;
      const itemOrQueryChanged = urlItemSig !== lastLabUrlItemSig;
      lastLabUrlItemSig = urlItemSig;
      const alreadySelectedInPanel = Boolean(deepItem) && (
        (resolved === "assurance-twin" && (deepItem === activeTwinPrKey || deepItem === activeTwinPrMap[activeTwinPrKey]?.reviewKey))
        || (resolved === "conversation-assurance" && deepItem === activeConvId)
        || (resolved === "context-selection-comparisons" && deepItem === activeAbRunId)
        || (resolved === "forecast-learning" && deepItem === activeForecastItemId)
        || (deepItem === labDrawerItemId)
      );
      if (resolved === lastActivatedLabPanel && resolved === getActivePanelId() && !needsHydration) {
        if (deepItem || labUrlParam("q")) {
          if (ev && ev.type === "fdai:urlstatechange" && !scopeRefreshed && (!itemOrQueryChanged || alreadySelectedInPanel)) {
            return;
          }
          if (!scopeRefreshed) {
            const needsTwinServerFetch = resolved === "assurance-twin" && deepItem && !activeTwinPrMap[deepItem];
            if (needsTwinServerFetch) {
              probePanelApi(resolved, buildActiveLabQuery(resolved), { force: true });
            } else if (itemOrQueryChanged || (ev && ev.type === "popstate")) {
              restoreLabDeepLink(resolved, {
                skipAutoOpen: isLabChatOpen() || (ev && ev.type !== "popstate" && alreadySelectedInPanel)
              });
            }
          }
        } else {
          const bd = document.getElementById("fdaiDrawerBackdrop");
          if (bd && !bd.hidden) {
            labDrawerItemId = null;
            bd.hidden = true;
          }
        }
        return;
      }
      activateLabPanel(resolved);
    };
    window.addEventListener("hashchange", syncLabFromUrl);
    window.addEventListener("popstate", syncLabFromUrl);
    window.addEventListener("fdai:panelchange", syncLabFromUrl);
    window.addEventListener("fdai:urlstatechange", syncLabFromUrl);

    const LIVE_DEFAULT_LAUNCHER_SUBS = {
      "aks-commerce": "커머스 서비스 흐름과 상태 변경을 관측합니다.",
      "assurance-twin": "변경 적용 전후 보안·정책 차이와 영향 리소스를 사전 점검합니다.",
      "forecast-learning": "예측 정확도 검증 곡선과 요일·시간대별 관측 밀도를 분석합니다.",
      "conversation-assurance": "에이전트 응답의 사실 일치도·환각 여부·안전 경계 준수를 심사합니다.",
      "context-selection-comparisons": "기준 정책(A)과 후보 정책(B)의 정확도·토큰 절감·핵심 정보 보존을 비교합니다.",
      "agent-gateway": "외부 에이전트 연동 카탈로그와 개발 도구용 구현·테스트 프롬프트를 검증합니다.",
      "threat-map": "글로벌 공격 궤적과 Azure 리전 보안 노출 현황을 2D·3D 지도로 관측합니다."
    };

    /* --- Panel 2: AKS Commerce (read-only observation) --- */
    let activeAksService = "order-fulfillment";
    let lastTopoTrigger = null;

    let LIVE_NODE_DRAWER_INFO = {};

    function openNodeDrawer(nodeKey, triggerEl, opts) {
      let info = null;
      info = LIVE_NODE_DRAWER_INFO[nodeKey] || {
        title: document.querySelector(`[data-topo-node="${nodeKey}"] strong`)?.textContent?.trim() || nodeKey,
        badge: "미측정",
        tone: "tone-neutral",
        meta: "실험 환경 관측",
        facts: [],
        techFacts: [["노드 키", nodeKey], ["서비스 시나리오", activeAksService]],
        body: "이 구성요소의 실측 데이터가 아직 수집되지 않았습니다."
      };
      if (!info) return;
      const nodeFactsTxt = Array.isArray(info.facts)
        ? info.facts.slice(0, 2).map(([k, v]) => `${k}: ${v}`).join(" · ")
        : (info.badge || "관측됨");
      const nodeAction = info.tone === "tone-sre" || info.tone === "tone-sec"
        ? "상태 이상이 있습니다. 연관 신호와 상태 전환 기록을 먼저 확인하세요."
        : (info.tone === "tone-neutral"
          ? "실측 값이 없습니다. 수집기가 연결되어 있는지 확인하세요."
          : "아키텍처 맵에서 앞뒤로 연결된 구성요소를 함께 확인하세요.");
      syncAksInspectorSelection({
        key: `node:${nodeKey}`,
        title: info.title,
        badge: info.badge || "관측됨",
        tone: info.tone || "tone-live",
        summary: info.body,
        metric: nodeFactsTxt || "미측정",
        evidence: info.meta || "실험 환경 관측",
        action: nodeAction,
        meta: ""
      });
      openUpgradedDrawer({
        title: info.title,
        badge: info.badge || "관측됨",
        tone: info.tone || "tone-live",
        meta: info.meta,
        summary: info.body,
        primaryFacts: info.facts,
        techFacts: info.techFacts,
        nextStep: nodeAction,
        itemId: nodeKey,
        skipUrl: !!(opts && opts.skipUrl),
        href: Sel.buildUrl("architecture", nodeKey),
        hrefLabel: "아키텍처 맵에서 보기 →",
        triggerEl: triggerEl || document.querySelector(`[data-topo-node="${nodeKey}"]`)
      });
    }

    let lastAksSelection = null;

    function syncAksInspectorSelection(sel) {
      if (!sel) return;
      lastAksSelection = sel;
      setTxt("slAksSelectedTitle", sel.title || "선택된 관측 항목");
      setBadge(document.getElementById("slAksSelectedBadge"), sel.tone || "tone-neutral", sel.badge || "관측됨");
      setTxt("slAksSelectedSummary", sel.summary || "");
      setTxt("slAksSelectedMetric", sel.metric || sel.badge || "미측정");
      setTxt("slAksSelectedEvidence", sel.evidence || sel.meta || "실측 관측 출처 확인");
      setTxt("slAksSelectedAction", sel.action || "근거 원장과 연관 리소스 상태를 함께 확인하세요.");
      setTxt("slAksSelectedMeta", sel.meta || "");
      const metaLine = document.getElementById("slAksSelectedMeta");
      if (metaLine) metaLine.hidden = !sel.meta;
      const insp = document.getElementById("slAksInspector");
      if (insp) {
        insp.dataset.selectedItem = String(sel.key || sel.title || "");
        if (!isReducedMotionActive()) Shim.border(insp);
      }
    }

    document.getElementById("slAksAskChatBtn")?.addEventListener("click", () => {
      if (typeof window.fdaiOpenChatWithPrompt !== "function") {
        toast("채팅 연동이 아직 준비되지 않았습니다. 잠시 후 다시 시도하세요.");
        return;
      }
      const sel = lastAksSelection;
      const title = sel?.title || document.getElementById("slAksSelectedTitle")?.textContent?.trim() || "AKS 데모 환경";
      const metric = sel?.metric || document.getElementById("slAksSelectedMetric")?.textContent?.trim() || "미측정";
      const evidence = sel?.evidence || document.getElementById("slAksSelectedEvidence")?.textContent?.trim() || "";
      const summary = sel?.summary || document.getElementById("slAksSelectedSummary")?.textContent?.trim() || "";
      const prompt = `[실험실 · AKS 데모 환경] '${title}' [실측 지표: ${metric}${evidence ? ` · 근거: ${evidence}` : ""}] · ${summary} 원장 근거와 권장 조치를 분석해 줘. (실험 환경 읽기 전용)`;
      window.fdaiOpenChatWithPrompt(prompt, {
        autoSend: true,
        focusContext: {
          source_domain: "labs",
          source_panel: "aks-commerce",
          entity_id: sel?.key || "",
          display_title: title,
          raw_reason: evidence
        }
      });
    });

    document.querySelectorAll("[data-topo-node]").forEach((node) => {
      node.addEventListener("click", () => {
        document.querySelectorAll("[data-topo-node]").forEach((n) => {
          n.setAttribute("aria-pressed", String(n === node));
        });
        openNodeDrawer(node.getAttribute("data-topo-node"), node);
      });
    });


    let activeAksSignalsMap = {};
    let activeAksTransitionsMap = {};

    function openAksSignalDrawer(sig, triggerEl, opts) {
      if (!sig) return;
      const isGap = sig.source === "collector_gap";
      const label = sig.display_name || H.signalName(sig.name);
      const srcLabel = sig.display_source || H.sourceLabel(sig.source);
      const itemId = `sig:${sig.name}`;
      // Live rows carry a related count or a note in this field; only a bare value is a baseline.
      const refTxt = String(sig.baseline || "").trim();
      const isBaseline = /^[\d<>≤≥~.+-]/.test(refTxt);
      const refLabel = isBaseline ? "직전 기준선" : "참고";
      const curTxt = sig.current || "미측정";
      const sigSummary = isGap
        ? `'${label}' 수집기가 응답하지 않아 값을 알 수 없습니다. 0이라는 뜻이 아닙니다.`
        : (isBaseline
          ? `'${label}' 현재 값은 ${curTxt}, 직전 기준선은 ${refTxt}입니다.`
          : `'${label}' 현재 값은 ${curTxt}입니다.`);
      const sigAction = isGap
        ? "수집기 연결을 복구한 뒤 다시 측정하세요."
        : "실시간 모니터링에서 값이 어떻게 변하는지 확인하세요.";
      syncAksInspectorSelection({
        key: itemId,
        title: label,
        badge: isGap ? "미수집" : (sig.current || "관측됨"),
        tone: isGap ? "tone-neutral" : "tone-live",
        summary: sigSummary,
        metric: isGap ? "미수집" : `현재 ${curTxt}${refTxt ? ` / ${refLabel} ${refTxt}` : ""}`,
        evidence: `출처 ${srcLabel}`,
        action: sigAction,
        meta: ""
      });
      openUpgradedDrawer({
        title: label,
        badge: isGap ? "미수집" : "관측됨",
        tone: isGap ? "tone-neutral" : "tone-live",
        meta: "실험 환경 관측 신호",
        summary: sigSummary,
        primaryFacts: isGap
          ? [["수집 출처", srcLabel]]
          : [["현재 값", curTxt], [refLabel, refTxt], ["수집 출처", srcLabel]],
        techFacts: [["지표 키", sig.name || ""]],
        nextStep: sigAction,
        itemId,
        skipUrl: !!(opts && opts.skipUrl),
        href: Sel.buildUrl("live", ""),
        hrefLabel: "실시간 모니터링에서 보기 →",
        triggerEl
      });
    }

    function openAksTransitionDrawer(trItem, triggerEl, opts) {
      if (!trItem) return;
      const tid = trItem.transition_id || "transition";
      const stKo = trItem.display_state_type || H.action(trItem.state_type);
      const fromKo = trItem.display_from || H.mode(trItem.from_state);
      const toKo = trItem.display_to || H.mode(trItem.to_state);
      const change = trItem.change_text || "";
      const move = change || `${fromKo} → ${toKo}`;
      const tone = trItem.to_state === "available" || trItem.to_state === "ready" || trItem.to_state === "running"
        ? "tone-live"
        : (trItem.to_state === "degraded" || trItem.to_state === "stopped" ? "tone-sre" : "tone-neutral");
      const compTxt = Number.isFinite(trItem.completeness_pct) ? `${trItem.completeness_pct.toFixed(1)}%` : "미측정";
      const subject = trItem.subject || "관측 대상";
      const recordedAt = H.timestamp(trItem.recorded_at);
      const trSummary = change
        ? `${subject}에서 ${change} 기록을 찾았습니다.`
        : fromKo === toKo
        ? `'${subject}'의 ${stKo}가 '${toKo}'에서 바뀌지 않은 것을 확인했습니다.`
        : `'${subject}'의 ${stKo}가 '${fromKo}'에서 '${toKo}' 상태로 바뀌었습니다.`;
      const trAction = change
        ? "예정된 변경인지 운영 이력에서 확인하세요."
        : tone === "tone-sre"
        ? "운영 이력에서 원인을 확인하고, 지금은 복구됐는지 실시간 모니터링에서 확인하세요."
        : (tone === "tone-live"
          ? "조치할 일은 없습니다. 정상 상태가 유지되는지만 확인하세요."
          : "상태를 읽지 못한 것일 수 있습니다. 리소스가 실제로 동작하는지 먼저 확인하세요.");
      syncAksInspectorSelection({
        key: `tr:${tid}`,
        title: `${subject} · ${stKo}`,
        badge: move,
        tone,
        summary: trSummary,
        metric: change ? `변경한 주체 ${trItem.changed_by || "알 수 없음"}` : `근거 완전성 ${compTxt}`,
        evidence: `기록 시각 ${recordedAt}`,
        action: trAction,
        meta: ""
      });
      openUpgradedDrawer({
        title: `${subject} · ${stKo}`,
        badge: move,
        tone,
        meta: change ? "리소스 변경 기록" : "실험 환경 상태 전환",
        summary: trSummary,
        primaryFacts: [
          ["기록 시각", recordedAt],
          change ? ["변경한 주체", trItem.changed_by || "알 수 없음"] : ["근거 완전성", compTxt]
        ],
        techFacts: [
          [change ? "변경 기록 ID" : "전환 ID", trItem.raw_transition_id || tid],
          ["상태 유형 키", trItem.state_type || ""]
        ],
        nextStep: trAction,
        itemId: `tr:${tid}`,
        skipUrl: !!(opts && opts.skipUrl),
        href: Sel.buildUrl("audit", ""),
        hrefLabel: "운영 이력에서 보기 →",
        triggerEl
      });
    }

    function renderAksSignalsTable(rows) {
      const sigTbody = document.querySelector("#slAksSignalTable tbody");
      if (!sigTbody) return;
      activeAksSignalsMap = {};
      if (!Array.isArray(rows) || rows.length === 0) {
        renderEmptyTableRow(sigTbody, 4, "수집된 관측 신호 데이터가 없습니다 (미측정).");
        return;
      }
      const frag = document.createDocumentFragment();
      rows.forEach((s) => {
        const sigKey = String(s.name || "");
        if (sigKey) activeAksSignalsMap[sigKey] = s;
        const tr = document.createElement("tr");
        tr.tabIndex = 0;
        tr.style.cursor = "pointer";
        tr.setAttribute("data-sig-name", sigKey);
        const isGap = s.source === "collector_gap";
        const label = s.display_name || H.signalName(s.name);
        const srcLabel = s.display_source || H.sourceLabel(s.source);
        const nameCell = makeCell(label, "cell-strong");
        if (s.name) {
          nameCell.setAttribute("data-ut-title", label);
          nameCell.setAttribute("data-ut-val", s.current || "미측정");
          nameCell.setAttribute("data-ut-body", `기준선: ${s.baseline || "미측정"} · 출처: ${srcLabel}`);
          nameCell.setAttribute("data-ut-meta", `원본 지표 키: ${s.name} · 원본 출처: ${s.source || "-"}`);
          nameCell.setAttribute("data-ut-tone", isGap ? "neutral" : "live");
        }
        const curCell = makeCell(s.current, isGap ? "cell-muted" : "sl-num-cell");
        if (s.id) curCell.id = s.id;
        tr.append(
          nameCell,
          curCell,
          makeCell(s.baseline, isGap ? "cell-muted" : "sl-num-cell"),
          makeCell(srcLabel, "")
        );
        frag.appendChild(tr);
      });
      sigTbody.replaceChildren(frag);
    }

    delegateTableRows("slAksSignalTable", "data-sig-name", (tr, sigName) => {
      document.querySelectorAll("#slAksSignalTable tbody tr").forEach((r) => {
        const on = r === tr;
        r.classList.toggle("sl-row-selected", on);
        r.setAttribute("aria-selected", String(on));
      });
      const sig = activeAksSignalsMap[sigName];
      if (sig) openAksSignalDrawer(sig, tr);
    });

    function renderAksTransitionsTable(transitions, emptyMsg) {
      const tbody = document.querySelector("#slAksTransTable tbody");
      const badgeEl = document.getElementById("slAksTransBadge");
      if (!tbody) return;
      activeAksTransitionsMap = {};
      if (!Array.isArray(transitions) || transitions.length === 0) {
        setPlainBadge(badgeEl, "tone-neutral", "미측정 (0건)");
        renderEmptyTableRow(tbody, 5, emptyMsg || "수집된 상태 전환 기록이 없습니다 (미측정).");
        return;
      }
      setPlainBadge(badgeEl, "tone-live", `실측 ${transitions.length}건`);
      const frag = document.createDocumentFragment();
      transitions.forEach((item, idx) => {
        const tid = item.transition_id || `tr-${idx}`;
        activeAksTransitionsMap[tid] = item;
        const stKo = item.display_state_type || H.action(item.state_type);
        const fromKo = item.display_from || H.mode(item.from_state);
        const toKo = item.display_to || H.mode(item.to_state);
        const compTxt = Number.isFinite(item.completeness_pct) ? `${item.completeness_pct.toFixed(1)}%` : "미측정";
        const tr = document.createElement("tr");
        tr.tabIndex = 0;
        tr.style.cursor = "pointer";
        tr.setAttribute("data-trans-id", tid);
        const tsCell = makeCell(H.timestamp(item.recorded_at), "cell-mono");
        if (item.recorded_at) labStampTzEl(tsCell, item.recorded_at, "", "");
        tr.append(
          makeCell(item.subject || "-", "cell-strong"),
          makeCell(stKo, ""),
          makeCell(item.change_text || `${fromKo} → ${toKo}`, ""),
          makeCell(compTxt, "cell-mono"),
          tsCell
        );
        frag.appendChild(tr);
      });
      tbody.replaceChildren(frag);
    }

    delegateTableRows("slAksTransTable", "data-trans-id", (tr, tid) => {
      document.querySelectorAll("#slAksTransTable tbody tr").forEach((r) => {
        const on = r === tr;
        r.classList.toggle("sl-row-selected", on);
        r.setAttribute("aria-selected", String(on));
      });
      const item = activeAksTransitionsMap[tid];
      if (item) openAksTransitionDrawer(item, tr);
    });

    function setSloDisplay(primaryId, subId, primaryVal, subVal) {
      setTxt(primaryId, primaryVal || "미측정");
      setTxt(subId, subVal || "데이터 없음 (미수집)");
    }

