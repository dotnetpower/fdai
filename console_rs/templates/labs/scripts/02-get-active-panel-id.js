    function getActivePanelId() {
      const visible = document.querySelector(".panel-view[data-panel-id]:not([hidden])");
      return visible ? visible.getAttribute("data-panel-id") : "labs";
    }

    function isLabLiveMode() {
      const htmlMode = document.documentElement.dataset.fdaiDataMode;
      if (htmlMode === "sample") return false;
      if (htmlMode === "live") return true;
      const active = document.querySelector("[data-data-mode].is-active");
      if (active) return active.getAttribute("data-data-mode") === "live";
      if (window.fdaiV1Live && typeof window.fdaiV1Live.isLiveMode === "function") {
        return window.fdaiV1Live.isLiveMode();
      }
      return true;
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
    let currentRenderedMode = null;
    const lastHydratedDigest = {};
    const LAB_HYDRATORS = {};
    const LIVE_EMPTY_RENDERERS = {};
    const SAMPLE_RENDERERS = {};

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

    function switchToSampleMode(toastMsg) {
      const sampleBtn = document.querySelector('[data-data-mode="sample"]');
      if (sampleBtn instanceof HTMLElement) {
        sampleBtn.click();
      } else {
        document.documentElement.dataset.fdaiDataMode = "sample";
        applyDataMode("sample");
      }
      if (toastMsg) toast(toastMsg);
    }

    function setApiErrorBanner(visible, title, desc) {
      const banner = document.getElementById("slApiErrorBanner");
      if (!banner) return;
      if (!visible) {
        banner.hidden = true;
        return;
      }
      setTxt("slApiErrorTitle", title || "실측 데이터를 불러오지 못했습니다");
      setTxt("slApiErrorDesc", desc || "로컬 관측 저장소 연결을 확인한 뒤 다시 시도하거나, Sample 모드에서 예시 데이터를 체험할 수 있습니다.");
      banner.hidden = false;
    }

    document.getElementById("slApiRetryBtn")?.addEventListener("click", (ev) => {
      const pid = getActivePanelId();
      setApiErrorBanner(false);
      refreshLabPanelWithFeedback(ev.currentTarget, pid);
    });
    document.getElementById("slApiSampleBtn")?.addEventListener("click", () => {
      setApiErrorBanner(false);
      switchToSampleMode("Sample 모드로 전환했습니다.");
    });

    function isReducedMotionActive() {
      return document.documentElement.getAttribute("data-reduced-motion") === "true"
        || document.body?.getAttribute("data-reduced-motion") === "true"
        || Boolean(window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches);
    }

    function syncLiveFreshnessStale() {
      if (document.hidden || !isLabLiveMode() || !lastLiveSyncMs) return;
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
      if (!isLabLiveMode()) return;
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
          if (document.hidden || !isLabLiveMode()) return;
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
      if (typeof stopChaosTimer === "function") stopChaosTimer("대기 (300초 상한)");
      labClearAllIntervals();
      abortPendingLabRequests();
    });

    window.addEventListener("online", () => {
      if (!isLabLiveMode()) return;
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
      if (!isLabLiveMode()) {
        setApiErrorBanner(false);
        labSetBusy(targetSection, false);
        labSetBusy(bar, false);
        if (activeProbeController) {
          try { activeProbeController.abort(); } catch (_e) { window.__fdaiReportDiag?.("labs", _e); }
          activeProbeController = null;
        }
        if (badge) {
          setBadge(badge, "tone-human", "Sample 시연 데이터 (lab-sandbox)");
          badge.setAttribute("data-ut-val", "Sample 모드");
          badge.setAttribute("data-ut-body", "Sample 모드에서는 시연용 표본 데이터를 표시합니다. Live 모드로 전환하면 실측 DB/API 데이터를 조회합니다.");
          badge.setAttribute("data-ut-tone", "human");
          badge.setAttribute("data-hydrated-panel", pid);
          badge.setAttribute("data-hydrated-source", "sample");
        }
        return { ok: true, status: 200, data: null, skippedForSample: true };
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
      if (gen !== probeGeneration || panelEpoch !== activePanelEpoch || pid !== getActivePanelId() || !badge || !isLabLiveMode()) return res;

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
            setApiErrorBanner(true, "로컬 관측 데이터베이스 연결 끊김", "로컬 관측 저장소 연결이 복구되면 [다시 시도]를 누르거나, Sample 모드에서 예시 데이터를 확인할 수 있습니다.");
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
          "예제 데이터나 0으로 대체하지 않고 미측정 상태를 유지합니다. [다시 시도]로 재조회하거나 Sample 모드를 체험할 수 있습니다."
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
      if (resolvedId !== "aks-commerce" && typeof chaosTimerId !== "undefined" && chaosTimerId !== null) {
        if (typeof invalidateChaosVerification === "function") {
          invalidateChaosVerification("다른 실험 모듈로 이동하여 모의훈련 타이머를 안전하게 중단했습니다.");
        } else if (typeof stopChaosTimer === "function") {
          stopChaosTimer("대기 (300초 상한)");
        }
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
      if (isLabLiveMode()) {
        if (pendingPanelRender.has(resolvedId)) {
          pendingPanelRender.delete(resolvedId);
          if (typeof LIVE_EMPTY_RENDERERS[resolvedId] === "function") {
            LIVE_EMPTY_RENDERERS[resolvedId]("Live 실측 데이터 조회 중...");
          }
        }
        probePanelApi(resolvedId, buildActiveLabQuery(resolvedId), { force: true });
      } else {
        if (pendingPanelRender.has(resolvedId) || target.getAttribute("data-live-hydrated") !== "sample") {
          pendingPanelRender.delete(resolvedId);
          if (typeof SAMPLE_RENDERERS[resolvedId] === "function") {
            SAMPLE_RENDERERS[resolvedId]();
          }
          target.setAttribute("data-live-hydrated", "sample");
        }
        restoreLabDeepLink(resolvedId);
        probePanelApi(resolvedId);
      }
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
      const mode = isLabLiveMode();
      btn.disabled = true;
      labSetBusy(btn, true);
      btn.textContent = "조회 중...";
      try {
        if (!mode) {
          if (typeof SAMPLE_RENDERERS[pid] === "function") SAMPLE_RENDERERS[pid]();
          restoreLabDeepLink(pid);
          enhanceLabCode(document.querySelector(`.panel-view[data-panel-id="${pid}"]`));
          toast("Sample 시연 화면을 다시 표시했습니다. 실제 검증 실행이나 운영 변경은 하지 않았습니다.");
          return;
        }
        const query = new URLSearchParams(buildActiveLabQuery(pid) || "");
        if (pid === "assurance-twin" && activeTwinPrKey) {
          const review = activeTwinPrMap[activeTwinPrKey]?.reviewKey;
          if (review) query.set("review", review);
        }
        const result = await probePanelApi(pid, query.toString(), { force: true });
        if (pid !== getActivePanelId() || mode !== isLabLiveMode() || result?.aborted) return;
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
      bar.hidden = !isLabLiveMode();
    }

    let lastLabPulseTick = -1;
    let lastLabPulseSig = "";
    let lastLabPulseRefreshMs = 0;
    let pendingPulseWhileHidden = null;

    document.addEventListener("visibilitychange", () => {
      if (!document.hidden && pendingPulseWhileHidden && isLabLiveMode()) {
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
      if (!isLabLiveMode() || !payload || typeof payload !== "object") return;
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
      const expectedMode = isLabLiveMode() ? "live" : "sample";
      const currentHydrated = targetSec ? (targetSec.getAttribute("data-live-hydrated") || "") : "";
      const needsHydration = pendingPanelRender.has(resolved)
        || (expectedMode === "sample"
          ? currentHydrated !== "sample"
          : (!currentHydrated || currentHydrated === "sample"));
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
          if (isLabLiveMode() && !scopeRefreshed) {
            const needsTwinServerFetch = resolved === "assurance-twin" && deepItem && !activeTwinPrMap[deepItem];
            if (needsTwinServerFetch) {
              probePanelApi(resolved, buildActiveLabQuery(resolved), { force: true });
            } else if (itemOrQueryChanged || (ev && ev.type === "popstate")) {
              restoreLabDeepLink(resolved, {
                skipAutoOpen: isLabChatOpen() || (ev && ev.type !== "popstate" && alreadySelectedInPanel)
              });
            }
          } else if (!isLabLiveMode()) {
            restoreLabDeepLink(resolved, { skipAutoOpen: isLabChatOpen() });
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

    /* =====================================================================
       SAMPLE-ONLY DATASETS (Strictly isolated: NEVER rendered in Live mode)
       ===================================================================== */
    const SAMPLE_SUMMARY = {
      countBadge: "7개 모듈 준비됨 (Sample)",
      modules: {
        "aks-commerce": {
          badge: "격리 정상",
          badgeTone: "tone-live",
          sub: "주문·결제·재고 AKS 샘플 서비스 흐름에서 3단계(사전검증→장애주입→즉시복구) 모의훈련을 실행합니다.",
          label: "최근 훈련",
          value: "복구 19초 · 100%",
          utTitle: "AKS 데모 환경 · 장애 모의훈련",
          utVal: "복구 19초",
          utBody: "주문·결제·재고 샘플 서비스 흐름에서 사전검증·장애주입·즉시복구 3단계 훈련을 체험합니다.",
          utTone: "live"
        },
        "assurance-twin": {
          badge: "PR 4건",
          badgeTone: "tone-human",
          sub: "기준선 복제본(#4812) 위에서 정책·PR 변경의 적용 전후 차이와 영향 리소스를 사전 점검합니다.",
          label: "일치율",
          value: "97.2% · 무부작용",
          utTitle: "변경 영향 시뮬레이션 · 적용 전후 비교",
          utVal: "일치율 97.2%",
          utBody: "기준선 복제본(#4812) 위에서 정책·PR 변경의 적용 전후 차이와 영향 리소스를 사전 검증합니다.",
          utTone: "human"
        },
        "forecast-learning": {
          badge: "오차 0.031",
          badgeTone: "tone-live",
          sub: "14일 주기 예측 모델의 정확도 검증 곡선과 요일·시간대별 오차 분포를 점검합니다.",
          label: "선행 경보",
          value: "평균 +5.8분",
          utTitle: "예측 모델 학습 · 정확도 곡선과 시간대 분포",
          utVal: "오차 0.031",
          utBody: "14일 주기 예측 모델의 정확도 검증 곡선과 요일·시간대 84셀 예측 오차 분포를 분석합니다.",
          utTone: "live"
        },
        "conversation-assurance": {
          badge: "환각 0건",
          badgeTone: "tone-live",
          sub: "120문항 한국어/영어 평가 케이스의 근거 충실도·안전 경계 통과율·검토 의견을 심사합니다.",
          label: "근거 충실도",
          value: "98.3% · 통과",
          utTitle: "대화 품질 점검 · 에이전트 응답 심사",
          utVal: "환각 0건",
          utBody: "120문항 평가 케이스의 근거 충실도, 안전 경계 통과율 및 검토 의견을 심사합니다.",
          utTone: "live"
        },
        "context-selection-comparisons": {
          badge: "토큰 -45%",
          badgeTone: "tone-live",
          sub: "기준 정책(A)과 후보 정책(B)의 정확도·토큰 절감·응답 지연·핵심 정보 보존을 나란히 비교합니다.",
          label: "누락 관계",
          value: "0건 (채택 후보)",
          utTitle: "참조 정보 비교 · 정책 A/B 효율 대조",
          utVal: "토큰 -45.2%",
          utBody: "기준 정책(A)과 관계 우선 후보 정책(B)의 정확도·토큰·지연·핵심 정보 보존을 비교합니다.",
          utTone: "live"
        },
        "agent-gateway": {
          badge: "도구 23 · 스킬 7",
          badgeTone: "tone-live",
          sub: "외부 에이전트 연동 카탈로그와 개발 도구용 구현·테스트 프롬프트를 시연합니다.",
          label: "연동 카탈로그 · 이력",
          value: "MCP 23 · A2A 7 (Sample)",
          utTitle: "MCP · A2A 에이전트 연동 · 시연 카탈로그",
          utVal: "MCP 23 · A2A 7",
          utBody: "읽기 전용 격리 환경에서 외부 에이전트 연동 도구·스킬과 프롬프트 생성을 시연합니다.",
          utTone: "live"
        },
        "threat-map": {
          badge: "탐지 18건 (Sample)",
          badgeTone: "tone-sec",
          sub: "리전별 보안 노출 신호와 단계별 자동 방어 시연 데이터를 2D·3D 지도로 확인합니다.",
          label: "보안 탐지 · 활성 신호",
          value: "표본 탐지 18 · 활성 4",
          utTitle: "실시간 위협 탐지 지도 · 시연 데이터",
          utVal: "표본 탐지 18건",
          utBody: "브라우저 격리 시연 모드로 글로벌 위협 궤적과 리전별 보안 노출을 확인합니다.",
          utTone: "sec"
        }
      },
      runs: [
        { run_id: "lab-run-1126-01", display_title: "AKS 주문 서비스 3단계 장애 모의훈련", module_id: "aks-commerce", module_label: "AKS 데모 환경", sandbox_scope: "lab-sandbox", summary: "메모리 초과(OOM) 3단계 훈련 · 자동 복구 19초", side_effects: 0, status_tone: "live", status_label: "통과" },
        { run_id: "lab-run-1126-02", display_title: "AKS 네트워크 정책 완화안 사전 검증", module_id: "assurance-twin", module_label: "변경 영향 시뮬레이션", sandbox_scope: "lab-sandbox", summary: "owner/infra#412 · 신규 탐지 2건 사전 경고 (사전 영향 검증)", side_effects: 0, status_tone: "sre", status_label: "검토 필요" },
        { run_id: "lab-run-1126-03", display_title: "14일 주기 예측 모델 정확도 집계", module_id: "forecast-learning", module_label: "예측 모델 학습", sandbox_scope: "lab-sandbox", summary: "14일 주기 검증 · 평균 오차 0.031 · 완료율 94.2%", side_effects: 0, status_tone: "live", status_label: "양호" },
        { run_id: "lab-run-1125-01", display_title: "관계 그래프 베타 참조 비교 (미수집)", module_id: "context-selection-comparisons", module_label: "참조 정보 비교", sandbox_scope: "lab-sandbox", summary: "평가 실행 시간 초과: 0으로 추정하지 않음", side_effects: 0, status_tone: "neutral", status_label: "미수집" },
        { run_id: "lab-run-1125-02", display_title: "MCP · A2A 연동 카탈로그 응답 점검", module_id: "agent-gateway", module_label: "MCP · A2A 에이전트 연동", sandbox_scope: "lab-sandbox", summary: "MCP 도구 23종 · A2A 스킬 7종 읽기 전용 카탈로그 시연 확인", side_effects: 0, status_tone: "live", status_label: "정상" },
        { run_id: "lab-run-1125-03", display_title: "리전별 위협 노출 신호 시연 점검", module_id: "threat-map", module_label: "실시간 위협 탐지 지도", sandbox_scope: "lab-sandbox", summary: "표본 탐지 18건 · 활성 신호 4건 · 2D·3D 지도 표시 확인", side_effects: 0, status_tone: "sre", status_label: "시연" }
      ]
    };

    const LIVE_DEFAULT_LAUNCHER_SUBS = {
      "aks-commerce": "커머스 서비스 흐름과 상태 변경·장애 모의훈련 안전성을 확인합니다.",
      "assurance-twin": "변경 적용 전후 보안·정책 차이와 영향 리소스를 사전 점검합니다.",
      "forecast-learning": "예측 정확도 검증 곡선과 요일·시간대별 관측 밀도를 분석합니다.",
      "conversation-assurance": "에이전트 응답의 사실 일치도·환각 여부·안전 경계 준수를 심사합니다.",
      "context-selection-comparisons": "기준 정책(A)과 후보 정책(B)의 정확도·토큰 절감·핵심 정보 보존을 비교합니다.",
      "agent-gateway": "외부 에이전트 연동 카탈로그와 개발 도구용 구현·테스트 프롬프트를 검증합니다.",
      "threat-map": "글로벌 공격 궤적과 Azure 리전 보안 노출 현황을 2D·3D 지도로 관측합니다."
    };

    /* --- Panel 2: AKS Commerce (Live read-only vs Sample 3-step chaos rehearsal) --- */
    let activeAksService = "order-fulfillment";
    let chaosVerifiedScenario = null;
    let chaosTimerId = null;
    let chaosRemainingSec = 300;
    let lastTopoTrigger = null;

    const SAMPLE_SERVICE_PROFILES = {
      "order-fulfillment": {
        sub: "시나리오: 주문 처리 (Storefront → Orders API → PostgreSQL / Redis → Audit Monitor)",
        nodes: {
          gateway: { title: "Storefront GW", metric: "지연 14 ms · 200 OK", utTitle: "Storefront GW · Application Gateway", utVal: "지연 14 ms", utBody: "인그레스 트래픽 진입점 · TLS 종단 및 WAF 규칙 정상 적용" },
          orders: { title: "Orders API (AKS)", metric: "파드 3/3 · 142 ms", utTitle: "Orders API · AKS Workload", utVal: "파드 3/3", utBody: "주문·결제 오케스트레이션 서비스 · HPA 3~8 레플리카 준비" },
          postgres: { title: "Orders PostgreSQL", metric: "연결 풀 41% · 정상", utTitle: "Orders PostgreSQL · Durable Store", utVal: "풀 41%", utBody: "주문 원장 PostgreSQL 유연 서버 · 격리 lab-sandbox 전용 스키마" },
          redis: { title: "Session Redis", metric: "적중률 98.4% · 3 ms", utTitle: "Session Redis · Cache", utVal: "적중률 98.4%", utBody: "장바구니·카탈로그 읽기 캐시 · 지연 3 ms 유지" }
        },
        slo1: "목표 99.9% · 실측 99.94% · 잔여 84%",
        slo2: "목표 300 ms · 실측 142 ms · 잔여 76%",
        signals: [
          { id: "slSigPool", name: "db_pool_usage", current: "41.0 %", baseline: "41.0 %", source: "prom-01" },
          { id: "slSigP95", name: "order_p95_ms", current: "142 ms", baseline: "145 ms", source: "otel-02" },
          { id: "slSigErr", name: "orders_error_rate", current: "0.06 %", baseline: "0.05 %", source: "otel-02" },
          { id: null, name: "inventory_replica_lag", current: "데이터 없음 (미수집)", baseline: "데이터 없음 (미수집)", source: "collector_gap" }
        ]
      },
      "catalog-browse": {
        sub: "시나리오: 카탈로그 조회 (Storefront → Catalog API → Redis Cache → Monitor)",
        nodes: {
          gateway: { title: "Storefront GW", metric: "지연 11 ms · 200 OK", utTitle: "Storefront GW · Application Gateway", utVal: "지연 11 ms", utBody: "카탈로그 트래픽 인그레스 · TLS 종단 및 WAF 규칙 정상 적용" },
          orders: { title: "Catalog API (AKS)", metric: "카탈로그 파드 4/4 · 68 ms", utTitle: "Catalog API · AKS Workload", utVal: "파드 4/4", utBody: "카탈로그 읽기 전용 API · HPA 4~10 레플리카 준비" },
          postgres: { title: "Catalog PostgreSQL", metric: "읽기 전용 풀 18% · 정상", utTitle: "Catalog PostgreSQL · Read Replica", utVal: "풀 18%", utBody: "카탈로그 읽기 전용 복제본 · 격리 lab-sandbox 전용 스키마" },
          redis: { title: "Session Redis", metric: "적중률 99.3% · 2 ms", utTitle: "Session Redis · Cache", utVal: "적중률 99.3%", utBody: "카탈로그 읽기 캐시 · 지연 2 ms 유지" }
        },
        slo1: "목표 99.95% · 실측 99.98% · 잔여 92%",
        slo2: "목표 200 ms · 실측 68 ms · 잔여 88%",
        signals: [
          { id: "slSigPool", name: "db_pool_usage", current: "18.0 %", baseline: "18.0 %", source: "prom-01" },
          { id: "slSigP95", name: "catalog_p95_ms", current: "68 ms", baseline: "70 ms", source: "otel-02" },
          { id: "slSigErr", name: "catalog_error_rate", current: "0.02 %", baseline: "0.02 %", source: "otel-02" },
          { id: null, name: "inventory_replica_lag", current: "데이터 없음 (미수집)", baseline: "데이터 없음 (미수집)", source: "collector_gap" }
        ]
      }
    };

    function stopChaosTimer(label) {
      if (chaosTimerId !== null) {
        labClearInterval(chaosTimerId);
        chaosTimerId = null;
      }
      chaosRemainingSec = 300;
      setTxt("slChaosTimer", label || "대기 (300초 상한)");
    }

    function startChaosTimer() {
      stopChaosTimer("300초 남음 (자동 중단 활성)");
      chaosRemainingSec = 300;
      chaosTimerId = labSetInterval(() => {
        if (isLabLiveMode()) {
          stopChaosTimer("대기 (300초 상한)");
          return;
        }
        chaosRemainingSec -= 1;
        if (chaosRemainingSec <= 0) {
          stopChaosTimer("0초 도달 · 자동 롤백 완료");
          performChaosRollback("[Sample 자동 중단] 300초가 지나 시연 화면을 복원했습니다. 실제 리소스 작업이나 독립 검증을 실행하지 않았습니다.");
          return;
        }
        setTxt("slChaosTimer", `${chaosRemainingSec}초 남음 (자동 중단 활성)`);
      }, 1000);
    }

    const SAMPLE_NODE_DRAWER_INFO = {
      gateway: { title: "Storefront GW (Application Gateway)", meta: "예시 데이터 · 외부 요청 진입점", facts: [["역할", "외부 요청 받기"], ["프로토콜", "HTTPS / TLS 1.3"], ["웹 방화벽", "차단 정책 (관찰 전용)"]], body: "외부에서 들어온 요청을 Orders API와 Catalog API로 나눠 보내는 게이트웨이입니다." },
      orders: { title: "Orders API (AKS Workload)", meta: "예시 데이터 · 네임스페이스 commerce-lab", facts: [["실행 중인 파드", "3개 중 3개"], ["자동 확장 상한", "파드 8개"]], body: "주문을 만들고 결제를 진행하는 서비스입니다. 장애 모의훈련에서 메모리 부족과 응답 지연을 시험하는 대상입니다." },
      postgres: { title: "Orders PostgreSQL (Durable)", meta: "예시 데이터 · 주문 데이터베이스", facts: [["최대 연결", "100개"], ["평소 사용률", "41%"], ["운영 구독 연결", "차단됨"]], body: "주문을 저장하는 예시 데이터베이스입니다. 운영 데이터베이스와 네트워크·권한이 분리되어 있습니다." },
      redis: { title: "Session Redis (Cache)", meta: "예시 데이터 · 메모리 캐시", facts: [["적중률", "98.4%"], ["평균 지연", "3 ms"], ["복제본", "없음"]], body: "카탈로그와 세션을 빠르게 읽기 위한 캐시입니다." }
    };
    let LIVE_NODE_DRAWER_INFO = {};

    function openNodeDrawer(nodeKey, triggerEl, opts) {
      let info = null;
      if (isLabLiveMode()) {
        info = LIVE_NODE_DRAWER_INFO[nodeKey] || {
          title: document.querySelector(`[data-topo-node="${nodeKey}"] strong`)?.textContent?.trim() || nodeKey,
          badge: "미측정",
          tone: "tone-neutral",
          meta: "실험 환경 관측",
          facts: [],
          techFacts: [["노드 키", nodeKey], ["서비스 시나리오", activeAksService]],
          body: "이 구성요소의 실측 데이터가 아직 수집되지 않았습니다."
        };
      } else {
        const sample = SAMPLE_NODE_DRAWER_INFO[nodeKey];
        if (sample) {
          info = Object.assign({}, sample, {
            badge: "예시 데이터",
            tone: "tone-human",
            techFacts: [["노드 키", nodeKey], ["서비스 시나리오", activeAksService]]
          });
        }
      }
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

    const SAMPLE_CHAOS_EFFECTS = {
      oom: {
        label: "Pod OOMKill 주입 (orders-api)",
        affected: {
          orders: { cls: "is-err", badge: "tone-sec", text: "OOMKill 재시작", metric: "파드 2/3 · 오류율 6.2%" },
          gateway: { cls: "is-warn", badge: "tone-sre", text: "재시도 증가", metric: "지연 480 ms · 503 일부" }
        },
        slo1: ["tone-sre", "주의", "목표 99.9% · 실측 98.4% · 잔여 24%"],
        slo2: ["tone-sre", "주의", "목표 300 ms · 실측 480 ms · 잔여 31%"],
        signals: { pool: "58.4 %", p95: "480 ms", err: "6.20 %" },
        action: "파드를 다시 시작하고 메모리 한도를 올립니다 (제안만 함)"
      },
      pg: {
        label: "PostgreSQL 연결 풀 포화 (96%)",
        affected: {
          postgres: { cls: "is-err", badge: "tone-sec", text: "풀 포화 96%", metric: "대기 연결 42 · 락 지연" },
          orders: { cls: "is-warn", badge: "tone-sre", text: "의존성 압박", metric: "파드 3/3 · 820 ms" }
        },
        slo1: ["tone-sre", "주의", "목표 99.9% · 실측 99.1% · 잔여 41%"],
        slo2: ["tone-sec", "위반 위험", "목표 300 ms · 실측 820 ms · 잔여 14%"],
        signals: { pool: "96.2 %", p95: "820 ms", err: "0.90 %" },
        action: "데이터베이스 연결 풀을 늘립니다 (제안만 함)"
      },
      latency: {
        label: "네트워크 지연 +400ms 주입",
        affected: {
          gateway: { cls: "is-warn", badge: "tone-sre", text: "지연 +400ms", metric: "지연 414 ms · 타임아웃 경계" },
          orders: { cls: "is-warn", badge: "tone-sre", text: "응답 지연", metric: "파드 3/3 · 548 ms" }
        },
        slo1: ["tone-live", "충족", "목표 99.9% · 실측 99.91% · 잔여 78%"],
        slo2: ["tone-sre", "주의", "목표 300 ms · 실측 548 ms · 잔여 22%"],
        signals: { pool: "44.1 %", p95: "548 ms", err: "0.09 %" },
        action: "실패한 호출을 차단하고 다시 시도합니다 (제안만 함)"
      }
    };

    const step1 = document.getElementById("slChaosStep1");
    const step2 = document.getElementById("slChaosStep2");
    const step3 = document.getElementById("slChaosStep3");
    const chaosScenarioEl = document.getElementById("slChaosScenario");

    function populateChaosScenarioOptions(isSample) {
      if (!chaosScenarioEl) return;
      const frag = document.createDocumentFragment();
      if (isSample) {
        [
          ["oom", "Pod OOMKill 주입 (orders-api)"],
          ["pg", "PostgreSQL 연결 풀 포화 (96%)"],
          ["latency", "네트워크 지연 +400ms 주입"]
        ].forEach(([val, lbl], idx) => {
          const opt = document.createElement("option");
          opt.value = val;
          opt.textContent = lbl;
          if (idx === 0) opt.selected = true;
          frag.appendChild(opt);
        });
        chaosScenarioEl.replaceChildren(frag);
        chaosScenarioEl.disabled = false;
      } else {
        const opt = document.createElement("option");
        opt.value = "";
        opt.textContent = "Live 읽기 전용 관측 중 (Sample 모드에서 시나리오 선택)";
        opt.selected = true;
        frag.appendChild(opt);
        chaosScenarioEl.replaceChildren(frag);
        chaosScenarioEl.disabled = true;
      }
    }

    let activeAksSignalsMap = {};
    let activeAksTransitionsMap = {};

    const SAMPLE_AKS_TRANSITIONS = [
      { transition_id: "sample-tr-01", raw_transition_id: "sample:transition:orders-01", subject: "orders-api", display_state_type: "가용성 상태", state_type: "resource.availability_state", display_from: "성능 저하", from_state: "degraded", display_to: "정상 가용", to_state: "available", completeness_pct: 100.0, recorded_at: "2026-11-26T09:14:22Z" },
      { transition_id: "sample-tr-02", raw_transition_id: "sample:transition:pg-02", subject: "orders-postgresql", display_state_type: "헬스 상태", state_type: "resource.health_state", display_from: "정상 가용", from_state: "available", display_to: "정상 가용", to_state: "available", completeness_pct: 100.0, recorded_at: "2026-11-26T09:10:05Z" }
    ];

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
      const tone = trItem.to_state === "available" || trItem.to_state === "ready" || trItem.to_state === "running"
        ? "tone-live"
        : (trItem.to_state === "degraded" || trItem.to_state === "stopped" ? "tone-sre" : "tone-neutral");
      const compTxt = Number.isFinite(trItem.completeness_pct) ? `${trItem.completeness_pct.toFixed(1)}%` : "미측정";
      const subject = trItem.subject || "관측 대상";
      const recordedAt = H.timestamp(trItem.recorded_at);
      const trSummary = fromKo === toKo
        ? `'${subject}'의 ${stKo}가 '${toKo}'에서 바뀌지 않은 것을 확인했습니다.`
        : `'${subject}'의 ${stKo}가 '${fromKo}'에서 '${toKo}' 상태로 바뀌었습니다.`;
      const trAction = tone === "tone-sre"
        ? "운영 이력에서 원인을 확인하고, 지금은 복구됐는지 실시간 모니터링에서 확인하세요."
        : (tone === "tone-live"
          ? "조치할 일은 없습니다. 정상 상태가 유지되는지만 확인하세요."
          : "상태를 읽지 못한 것일 수 있습니다. 리소스가 실제로 동작하는지 먼저 확인하세요.");
      syncAksInspectorSelection({
        key: `tr:${tid}`,
        title: `${subject} · ${stKo}`,
        badge: `${fromKo} → ${toKo}`,
        tone,
        summary: trSummary,
        metric: `근거 완전성 ${compTxt}`,
        evidence: `기록 시각 ${recordedAt}`,
        action: trAction,
        meta: ""
      });
      openUpgradedDrawer({
        title: `${subject} · ${stKo}`,
        badge: `${fromKo} → ${toKo}`,
        tone,
        meta: "실험 환경 상태 전환",
        summary: trSummary,
        primaryFacts: [
          ["기록 시각", recordedAt],
          ["근거 완전성", compTxt]
        ],
        techFacts: [
          ["전환 ID", trItem.raw_transition_id || tid],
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
          makeCell(`${fromKo} → ${toKo}`, ""),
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

    function syncChaosPanelMode(isSample) {
      const liveCard = document.getElementById("slChaosLiveCard");
      const sampleWrap = document.getElementById("slChaosSampleControls");
      const confirmBox = document.getElementById("slChaosConfirmBox");
      const resetBtn = document.getElementById("slChaosResetBtn");
      if (liveCard) liveCard.hidden = Boolean(isSample);
      if (sampleWrap) sampleWrap.hidden = !isSample;
      if (confirmBox && !isSample) confirmBox.hidden = true;
      if (resetBtn) resetBtn.disabled = !isSample;
      if (isSample && typeof renderChaosImpactPreview === "function") {
        renderChaosImpactPreview(chaosScenarioEl?.value || "oom");
      }
    }

    function setChaosStepProgress(stage) {
      const p1 = document.getElementById("slStepPill1");
      const p2 = document.getElementById("slStepPill2");
      const p3 = document.getElementById("slStepPill3");
      [p1, p2, p3].forEach((p) => { if (p) p.classList.remove("is-done", "is-active"); });
      if (stage === 1) {
        if (p1) p1.classList.add("is-done");
        if (p2) p2.classList.add("is-active");
      } else if (stage === 2) {
        if (p1) p1.classList.add("is-done");
        if (p2) p2.classList.add("is-active");
        if (p3) p3.classList.add("is-active");
      } else if (stage === 3) {
        if (p1) p1.classList.add("is-done");
        if (p2) p2.classList.add("is-done");
        if (p3) p3.classList.add("is-done");
      } else {
        if (p1) p1.classList.add("is-active");
      }
    }

    document.getElementById("slChaosSwitchSampleBtn")?.addEventListener("click", () => {
      switchToSampleMode("Sample 모드로 전환했습니다. 1단계 [사전 검증]부터 장애 모의훈련을 체험할 수 있습니다.");
    });
    document.getElementById("slConvSwitchSampleBtn")?.addEventListener("click", () => {
      switchToSampleMode("Sample 모드로 전환했습니다. 15-판테온 대화 품질 채점표 예시를 확인할 수 있습니다.");
    });

    function setSloDisplay(primaryId, subId, primaryVal, subVal) {
      setTxt(primaryId, primaryVal || "미측정");
      setTxt(subId, subVal || "데이터 없음 (미수집)");
    }

    function resetSampleAksTopo() {
      const profile = SAMPLE_SERVICE_PROFILES[activeAksService] || SAMPLE_SERVICE_PROFILES["order-fulfillment"];
      setTxt("slAksSub", profile.sub);
      document.querySelectorAll("[data-topo-node]").forEach((node) => {
        const key = node.getAttribute("data-topo-node");
        const cfg = profile.nodes[key];
        node.classList.remove("is-warn", "is-err");
        setBadge(node.querySelector("[data-node-badge]"), "tone-live", "준비 완료");
        if (cfg) {
          const strong = node.querySelector("strong");
          if (strong) strong.textContent = cfg.title;
          const m = node.querySelector("[data-node-metric]");
          if (m) m.textContent = cfg.metric;
          node.setAttribute("data-ut-title", cfg.utTitle);
          node.setAttribute("data-ut-val", cfg.utVal);
          node.setAttribute("data-ut-body", cfg.utBody);
          node.setAttribute("data-ut-tone", "live");
        }
      });
      setBadge(document.getElementById("slAksOverallBadge"), "tone-live", "전체 정상");
      setTxt("slSlo1Title", "주문 성공률 SLO");
      setTxt("slSlo2Title", "결제 지연 p95 SLO");
      setPlainBadge(document.getElementById("slSlo1Badge"), "tone-live", "충족");
      const slo1Match = profile.slo1.match(/실측\s*([0-9.]+%)/);
      setSloDisplay("slSlo1Primary", "slSlo1Val", slo1Match ? slo1Match[1] : "99.94%", profile.slo1);
      setPlainBadge(document.getElementById("slSlo2Badge"), "tone-live", "충족");
      const slo2Match = profile.slo2.match(/실측\s*([0-9.]+\s*ms)/);
      setSloDisplay("slSlo2Primary", "slSlo2Val", slo2Match ? slo2Match[1] : "142 ms", profile.slo2);
      setTxt("slAksRollbackLabel", "누적 롤백 성공률");
      setTxt("slAksRollbackStat", "8 / 8 (평균 19초)");
      setTxt("slAksSignalBadge", "prom-01 · otel-02");
      renderAksSignalsTable(profile.signals);
      const gapEl = document.getElementById("slAksGapNote");
      if (gapEl) {
        const strong = document.createElement("strong");
        strong.textContent = "근거 공백 (Evidence Gap): ";
        const code = document.createElement("code");
        code.className = "cell-mono";
        code.textContent = "inventory_replica_lag";
        gapEl.replaceChildren(
          strong,
          code,
          document.createTextNode(": 재고 복제 수집기가 응답하지 않아 값을 알 수 없습니다")
        );
      }
      setBadge(document.getElementById("slAksEffectBadge"), "tone-live", "기준선 정상");
      setTxt("slAksActionName", "없음 (정상 기준선 유지 중)");
      setTxt("slAksEffectText", "모든 격리 노드 정상 확인 완료");
    }

