      function ovNotMeasuredFieldKo(raw) {
        const key = String(raw || "").trim().toLowerCase();
        if (!key) return "";
        if (OV_NOT_MEASURED_KO[key]) return OV_NOT_MEASURED_KO[key];
        const clean = key.replace(/^missing_source:/, "");
        if (OV_NOT_MEASURED_KO[clean]) return OV_NOT_MEASURED_KO[clean];
        return clean.replace(/[._-]+/g, " ");
      }

      function showOvErrorCallout(title, badgeText, badgeTone, desc, statusMeta) {
        const box = document.getElementById("ovLiveErrorCallout");
        if (!box) return;
        const t = document.getElementById("ovLiveErrorTitle");
        const b = document.getElementById("ovLiveErrorBadge");
        const d = document.getElementById("ovLiveErrorDesc");
        const m = document.getElementById("ovLiveErrorStatusMeta");
        const inlineRetry = document.getElementById("ovLiveInlineRetryBtn");
        if (t && title) t.textContent = title;
        if (b && badgeText) setBadgeWithDot(b, `cs-badge ${badgeTone ? "tone-" + badgeTone : ""}`.trim(), badgeText);
        if (d && desc) d.textContent = desc;
        if (m) {
          if (statusMeta) {
            m.textContent = statusMeta;
            m.hidden = false;
          } else {
            m.textContent = "";
            m.hidden = true;
          }
        }
        if (inlineRetry) inlineRetry.hidden = false;
        box.hidden = false;
      }

      function hideOvErrorCallout() {
        const box = document.getElementById("ovLiveErrorCallout");
        if (box) box.hidden = true;
        const confirmBar = document.getElementById("ovSampleSwitchConfirm");
        if (confirmBar) confirmBar.hidden = true;
        const m = document.getElementById("ovLiveErrorStatusMeta");
        if (m) { m.textContent = ""; m.hidden = true; }
        const inlineRetry = document.getElementById("ovLiveInlineRetryBtn");
        if (inlineRetry) inlineRetry.hidden = true;
      }

      function applyLivePanelData(panelId, envelope, opts) {
        const data = envelope && envelope.data;
        if (!data || typeof data !== "object") return false;
        const prevFromPulse = currentHydrationFromPulse;
        currentHydrationFromPulse = Boolean(opts && opts.fromPulse);
        try {
          switch (panelId) {
            case "dashboard":
              applyLiveDashboard(data);
              break;
            case "resources":
              applyLiveResources(data);
              break;
            case "operating-outcomes":
              applyLiveOutcomes(data);
              break;
            case "control-assurance":
              applyLiveControlAssurance(data);
              break;
            case "verticals":
              applyLiveVerticals(data);
              break;
            case "cost-governance":
              applyLiveCostGovernance(data);
              break;
            case "llm-cost":
              applyLiveLlmCost(data);
              break;
            default:
              break;
          }
          return true;
        } catch (_renderErr) {
          /* R080: Graceful Degradation - never crash UI on unexpected partial schema */
          applyLivePanelEmptyState(panelId, "실측 응답 형식을 해석하는 중 일시 오류가 발생했습니다");
          showOvErrorCallout(
            "일부 실측 데이터를 안전하게 표시할 수 없습니다",
            "부분 복구 대기",
            "sre",
            "응답 구조 이상으로 화면을 안전하게 미측정 상태로 격리했습니다. [다시 시도]를 눌러 재조회하세요."
          );
          return false;
        } finally {
          currentHydrationFromPulse = prevFromPulse;
        }
      }

      /* Delegate bottom ticker to shared window.fdaiV1Ticker (/assets/fdai-console-live.js) */
      const ovTickerEngine = (() => {
        const pending = [];
        function flush() {
          if (!window.fdaiV1Ticker) return false;
          while (pending.length) {
            const [fn, args] = pending.shift();
            try { window.fdaiV1Ticker[fn](...args); } catch (_e) { window.__fdaiReportDiag?.("overview", _e); }
          }
          return true;
        }
        function call(fn, ...args) {
          if (window.fdaiV1Ticker && typeof window.fdaiV1Ticker[fn] === "function") {
            flush();
            return window.fdaiV1Ticker[fn](...args);
          }
          pending.push([fn, args]);
          return undefined;
        }
        document.addEventListener("DOMContentLoaded", () => {
          flush();
        });
        return {
          init: () => call("init"),
          enqueue: (msg, interrupt) => call("enqueue", msg, interrupt),
          playNext: () => call("playNext"),
          ingestDashboardData: (data) => call("ingestDashboardData", data),
          pushRealtimeEvent: (evSum, seqNum) => call("pushRealtimeEvent", evSum, seqNum),
        };
      })();

      function setBottomTickerMessage(message, badgeLabel, badgeClass, priority) {
        const key = `status:${badgeLabel || "info"}:${String(message || "").slice(0, 36)}`;
        ovTickerEngine.enqueue({
          id: key,
          priority: priority || (badgeClass && badgeClass.includes("tone-sec") ? "critical" : badgeClass && (badgeClass.includes("tone-sre") || badgeClass.includes("tone-human")) ? "warn" : "highlight"),
          badge: badgeLabel || "실측 안내",
          badgeClass: badgeClass || "cs-badge tone-live",
          text: String(message || ""),
        }, true);
      }

      let inFlightHydrateUrl = "";
      let lastHydratedUrl = "";
      let lastHydratedAt = 0;
      const lastPanelDataSig = new Map();

      function computeOverviewDataSig(panelId, mState, env) {
        try {
          return `${panelId}|${mState}|${JSON.stringify(env && env.data ? env.data : null)}`;
        } catch (_e) {
          return `${panelId}|${mState}|${Date.now()}`;
        }
      }

      function isOverviewOverlayOrInputActive() {
        if (typeof isOverviewChatActive === "function" && isOverviewChatActive()) return true;
        const resInsp = document.getElementById("ovResInspector");
        if (resInsp && resInsp.classList.contains("is-float-open")) return true;
        const drawerBd = document.getElementById("fdaiDrawerBackdrop");
        if (drawerBd && !drawerBd.hidden) return true;
        const floatDr = document.getElementById("fdaiFloatDrawer");
        if (floatDr && !floatDr.hidden) return true;
        if (document.querySelector('[role="dialog"]:not([hidden])')) return true;
        const ae = document.activeElement;
        if (ae && (ae.tagName === "INPUT" || ae.tagName === "TEXTAREA" || ae.tagName === "SELECT" || ae.isContentEditable)) {
          return true;
        }
        return false;
      }

      async function hydrateActivePanel(forcedPanelId, opts) {
        const forceFetch = Boolean(opts && opts.force);
        const silent = Boolean(opts && opts.silent);
        const fromPulse = Boolean(opts && opts.fromPulse);
        const banner = document.getElementById("ovLiveHydrationBanner");
        const badge = document.getElementById("ovLiveStateBadge");
        const isLive = isLiveModeActive();

        if (!isLive) {
          liveReqSeq += 1;
          inFlightHydrateUrl = "";
          if (liveAbortCtrl) { liveAbortCtrl.abort(); liveAbortCtrl = null; }
          const refreshBtn = document.getElementById("ovLiveRefreshBtn");
          if (refreshBtn) {
            refreshBtn.disabled = false;
            refreshBtn.textContent = "새로고침";
          }
          if (banner) {
            banner.hidden = true;
            banner.setAttribute("data-hydration-state", "sample");
            banner.setAttribute("data-hydrated-panel", "");
          }
          setBottomTickerMessage(
            "현재 모의(Sample) 시연 데이터 모드를 표시 중입니다. 운영 근거 링크는 실시간 기록을 기준으로 열립니다.",
            "모의 모드",
            "cs-badge tone-human"
          );
          restoreSampleSnapshot();
          return;
        }
        if (banner) banner.hidden = false;

        const panelId = forcedPanelId || resolveActivePanelId();
        ensurePanelLiveReset(panelId, "실시간 운영 기록 조회 중...");
        const url = endpointForPanel(panelId);
        const nowTs = Date.now();
        // R035 + C100-034: Skip duplicate in-flight same-URL requests, abort stale panel fetches immediately
        if (!forceFetch && (url === inFlightHydrateUrl || (url === lastHydratedUrl && (nowTs - lastHydratedAt) < 600))) {
          return;
        }
        if (liveAbortCtrl) {
          try { liveAbortCtrl.abort(); } catch (_e) { window.__fdaiReportDiag?.("overview", _e); }
          liveAbortCtrl = null;
        }
        if (inFlightHydrateUrl && inFlightHydrateUrl !== url) {
          inFlightHydrateUrl = "";
        }
        inFlightHydrateUrl = url;

        const reqId = ++liveReqSeq;
        liveAbortCtrl = typeof AbortController === "function" ? new AbortController() : null;

        const panelEl = document.querySelector(`.panel-view[data-panel-id="${panelId}"]`);
        const setPanelBusy = (busy) => {
          if (!panelEl) return;
          if (typeof window.fdaiSetBusy === "function") {
            window.fdaiSetBusy(panelEl, busy);
          } else {
            panelEl.setAttribute("aria-busy", String(Boolean(busy)));
          }
          panelEl.querySelectorAll(".surface-card").forEach((c) => {
            if (typeof window.fdaiSetBusy === "function") window.fdaiSetBusy(c, busy);
            else c.setAttribute("aria-busy", String(Boolean(busy)));
          });
        };
        const refreshBtn = document.getElementById("ovLiveRefreshBtn");
        if (!silent) {
          setPanelBusy(true);
          if (panelId === "dashboard") {
            const wKo = ovPeriodLabelKo(activeDashWindow || "15m").replace(/^최근\s*/, "");
            setScatterGlLoading(true, `${wKo} 실시간 관측 데이터를 불러오는 중...`);
          }
          if (refreshBtn) {
            refreshBtn.disabled = true;
            refreshBtn.textContent = "갱신 중…";
          }
          if (banner) {
            banner.setAttribute("data-hydration-state", "loading");
            banner.setAttribute("data-hydrated-panel", "");
          }
        }

        const res = await fetchOverviewJson(url, liveAbortCtrl ? liveAbortCtrl.signal : undefined);
        if (inFlightHydrateUrl === url) inFlightHydrateUrl = "";
        if (reqId !== liveReqSeq) {
          if (!silent) {
            setPanelBusy(false);
            if (panelId === "dashboard") setScatterGlLoading(false);
          }
          return;
        }
        if (!silent) {
          setPanelBusy(false);
          if (panelId === "dashboard") setScatterGlLoading(false);
          if (refreshBtn) {
            refreshBtn.disabled = false;
            refreshBtn.textContent = "새로고침";
          }
        }

        if (!res.ok || !res.data) {
          if (silent) return;
          lastHydratedUrl = "";
          lastHydratedAt = 0;
          const isTimeout = Boolean(res && (res.timedOut || res.status === 408));
          const isServerErr = Boolean(res && res.status >= 500);
          const errHeadline = isTimeout
            ? "실시간 운영 기록 조회 시간이 초과되었습니다 (12초)"
            : isServerErr
              ? `운영 서비스 응답 일시 오류 (${res.status})`
              : "운영 데이터 저장소 연결을 확인할 수 없습니다";
          const errDesc = isTimeout
            ? "응답 지연으로 요청을 안전하게 중단했습니다. 예제나 0으로 대체하지 않고 미측정 상태로 유지합니다."
            : "연결이 복구될 때까지 미측정 상태를 정직하게 표시합니다. [다시 시도]하거나 모의(Sample) 모드로 화면을 먼저 둘러볼 수 있습니다.";
          applyLivePanelEmptyState(panelId, `${errHeadline} (미측정)`);
          setBadgeWithDot(badge, "cs-badge tone-sre", isTimeout ? "Live 응답 지연" : "Live 연결 오류");
          const statusCodeTxt = res && res.status ? `HTTP ${res.status}` : (isTimeout ? "TIMEOUT(12s)" : "NETWORK_ERR");
          showOvErrorCallout(
            errHeadline,
            isTimeout ? "시간 초과" : (isServerErr ? `HTTP ${res.status}` : "연결 끊김"),
            "sre",
            errDesc,
            `응답 상태: ${statusCodeTxt} · 대상 패널: ${panelId} · 시각: ${new Date().toLocaleTimeString()}`
          );
          setBottomTickerMessage(errDesc, isTimeout ? "응답 지연" : "미측정", "cs-badge tone-sre");
          if (banner) {
            banner.setAttribute("data-hydration-state", "error");
            banner.setAttribute("data-hydrated-panel", panelId);
          }
          return;
        }

        const env = res.data;
        lastHydratedUrl = url;
        lastHydratedAt = Date.now();
        lastAutoRefreshAt = lastHydratedAt;
        const isoNow = new Date(lastHydratedAt).toISOString();
        const fmtNow = ovFormatTimestamp(isoNow);
        const pulseMetaEl = document.getElementById("ovLivePulseMeta");
        if (pulseMetaEl) {
          pulseMetaEl.setAttribute("data-live-reltime", isoNow);
          pulseMetaEl.setAttribute("data-ov-ts", isoNow);
          pulseMetaEl.setAttribute("data-ov-ts-prefix", "갱신 ");
          pulseMetaEl.textContent = `갱신 ${fmtNow}`;
        }
        const dashUpdEl = document.getElementById("ovDashLastUpdated");
        if (dashUpdEl) {
          dashUpdEl.setAttribute("data-live-reltime", isoNow);
          dashUpdEl.setAttribute("data-ov-ts", isoNow);
          dashUpdEl.setAttribute("data-ov-ts-prefix", "갱신 ");
          dashUpdEl.textContent = `갱신 ${fmtNow}`;
        }
        /* W6-024/026/028/029: Stamp timezone-aware evaluation/aggregation timestamps per panel */
        const stampPanelTs = (elId, prefix) => {
          const el = document.getElementById(elId);
          if (!el) return;
          let tsSpan = el.querySelector("[data-ov-ts]");
          if (!tsSpan) {
            tsSpan = createEl("span", "ov-num-cell");
            tsSpan.style.marginLeft = "6px";
            el.appendChild(tsSpan);
          }
          tsSpan.setAttribute("data-ov-ts", isoNow);
          tsSpan.setAttribute("data-ov-ts-prefix", prefix);
          tsSpan.textContent = `${prefix}${fmtNow}`;
        };
        if (panelId === "resources") stampPanelTs("ovResViewBadge", "· ");
        else if (panelId === "control-assurance") stampPanelTs("ovCtrlGuardMeta", "· 평가 ");
        else if (panelId === "cost-governance") stampPanelTs("ovCostSourceMeta", " · 집계 ");
        else if (panelId === "llm-cost") stampPanelTs("ovLlmWindowText", " · 집계 ");
        const mState = env.measurement_status || env.measurement_state || "not-measured";
        const srcName = env.source === "postgres-direct" ? "실시간 운영 기록" : (env.source || "운영 서비스");
        const nextSig = (mState === "measured" || mState === "partial") ? computeOverviewDataSig(panelId, mState, env) : "";
        const unchangedSilent = Boolean((silent || fromPulse) && nextSig && lastPanelDataSig.get(panelId) === nextSig);
        if (mState === "measured") {
          hideOvErrorCallout();
          if (unchangedSilent) {
            syncStreamingContainers(isLiveModeActive() && !dashPulsePaused);
          } else if (applyLivePanelData(panelId, env, { fromPulse, silent })) {
            lastPanelDataSig.set(panelId, nextSig);
            setBadgeWithDot(badge, "cs-badge tone-live", `Live 실측 연동 · ${srcName}`);
            setBottomTickerMessage(
              "실시간 운영 원장과 직접 연동되었습니다. 미수집 필드는 0이나 예제 값으로 대체하지 않습니다.",
              "실측 연동",
              "cs-badge tone-live"
            );
            syncStreamingContainers(isLiveModeActive() && !dashPulsePaused);
            if (!silent && !fromPulse) triggerActivePanelLiveShimmer(panelId, true);
          }
        } else if (mState === "partial") {
          hideOvErrorCallout();
          if (unchangedSilent) {
            syncStreamingContainers(isLiveModeActive() && !dashPulsePaused);
          } else if (applyLivePanelData(panelId, env, { fromPulse, silent })) {
            lastPanelDataSig.set(panelId, nextSig);
            const missingKo = Array.isArray(env.not_measured_fields) && env.not_measured_fields.length
              ? env.not_measured_fields.map(ovNotMeasuredFieldKo).filter(Boolean).slice(0, 3).join(", ")
              : "";
            const missingNote = missingKo ? ` · 미수집 분리: ${missingKo}` : "";
            setBadgeWithDot(badge, "cs-badge tone-sre", "Live 부분 실측");
            const metaEl = document.getElementById("ovLivePulseMeta");
            if (metaEl && missingKo) {
              lastPulseMetaText = `부분 관측 (${ovHumanize.localClock(lastHydratedAt)})${missingNote}`;
              metaEl.textContent = lastPulseMetaText;
            }
            setBottomTickerMessage(
              `일부 수집기만 실측 연결되었습니다${missingNote}. 미측정 항목은 0이나 예제 값으로 합산하지 않습니다.`,
              "부분 실측",
              "cs-badge tone-sre"
            );
            ovAuthBlocked = false;
            syncStreamingContainers(isLiveModeActive() && !dashPulsePaused);
            if (!silent && !fromPulse) triggerActivePanelLiveShimmer(panelId, false);
          }
        } else if (env.auth_required === true) {
          ovAuthBlocked = true;
          if (env.upstream_status === 403 || env.code === "no_fdai_app_role") {
            if (typeof env.access_request_url === "string" && env.access_request_url.startsWith("/") && !/^\/[\t\r\n]*[\\/]/.test(env.access_request_url)) {
              window.location.replace(env.access_request_url);
              return;
            }
            window.location.replace("/access-required");
            return;
          }
          const st = env.upstream_status ? `HTTP ${env.upstream_status}` : "401";
          applyLivePanelEmptyState(panelId, `로그인 필요 (${st}) · 실측 데이터 보호됨`);
          setBadgeWithDot(badge, "cs-badge tone-human", "로그인 필요");
          showOvErrorCallout(
            `Microsoft Entra ID 다시 로그인이 필요합니다 (${st})`,
            "로그인 필요",
            "human",
            "인증이 복구될 때까지 운영 지표를 미측정 상태로 보호합니다."
          );
          setBottomTickerMessage(
            `다시 로그인이 필요합니다(${st}). 인증 확인 전까지 운영 수치를 표시하지 않습니다.`,
            "로그인 필요",
            "cs-badge tone-human"
          );
        } else {
          const reason = env.reason ? ` (${env.reason})` : "";
          applyLivePanelEmptyState(panelId, `실측 수집기 오프라인 또는 미구성${reason}`);
          setBadgeWithDot(badge, "cs-badge", "Live 미측정");
          showOvErrorCallout(
            "연결된 실측 수집기가 없거나 오프라인 상태입니다",
            "미측정",
            "",
            `실측 데이터가 수집되지 않아 0이나 예제 값으로 대체하지 않았습니다${reason}. 수집기 연동을 설정하거나 모의(Sample) 모드로 화면을 체험할 수 있습니다.`
          );
          setBottomTickerMessage(
            `실측 수집기가 오프라인 또는 미구성 상태입니다${reason}. 예제 데이터나 0으로 대체하지 않고 미측정 상태로 표시합니다.`,
            "미측정",
            "cs-badge"
          );
        }
        if (banner) {
          banner.setAttribute("data-hydration-state", "ready");
          banner.setAttribute("data-hydrated-panel", panelId);
        }
        if (window.fdaiV1I18n && typeof window.fdaiV1I18n.isEn === "function" && window.fdaiV1I18n.isEn()) {
          const applyFn = typeof window.fdaiV1I18n.applyLocale === "function"
            ? window.fdaiV1I18n.applyLocale
            : (typeof window.fdaiV1I18n.apply === "function" ? window.fdaiV1I18n.apply : null);
          if (applyFn) {
            if (banner) applyFn("en", banner);
            if (panelEl) applyFn("en", panelEl);
          }
        }
      }

      /* 8. Real-Time Live Pulse Subscription & Shimmer Emphasis (/api/v1/live/pulse) */
      let dashPulsePaused = false;
      let lastPulseKey = "";
      let lastPulsePayload = null;
      let lastPulseRxAt = 0;
      let lastAutoRefreshAt = 0;
      let lastShimmerAt = 0;
      let lastIdleBadgePulseAt = 0;
      let lastPulseTick = null;
      let ovDroppedPulseCount = 0;
      let ovSseDisconnected = false;

      const ovShimmer = {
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
        markStreaming(el, active) {
          if (window.fdaiV1Shimmer && typeof window.fdaiV1Shimmer.markStreaming === "function") {
            window.fdaiV1Shimmer.markStreaming(el, active);
          }
        },
      };

      let lastStreamingActive = null;
      function syncStreamingContainers(active) {
        const on = Boolean(active);
        if (lastStreamingActive === on) return;
        lastStreamingActive = on;
        [
          document.getElementById("ovLiveHydrationBanner"),
          document.querySelector('.panel-view[data-panel-id="dashboard"] .chart-panel'),
          document.querySelector('#ovResourceWorkbench .surface-card'),
          document.querySelector('.panel-view[data-panel-id="operating-outcomes"] .surface-card'),
          document.querySelector('.panel-view[data-panel-id="control-assurance"] .ov-banner'),
          document.querySelector('.panel-view[data-panel-id="verticals"] .ov-evidence-bar'),
          document.querySelector('.panel-view[data-panel-id="cost-governance"] .ov-evidence-bar'),
          document.querySelector('.panel-view[data-panel-id="llm-cost"] .ov-evidence-bar'),
        ].forEach((el) => ovShimmer.markStreaming(el, on));
      }

      function triggerActivePanelLiveShimmer(panelId, isDataChange) {
        if (!isLiveModeActive() || dashPulsePaused || document.hidden) return;
        /* R091: Respect reduced-motion and throttle shimmer to prevent distracting flicker on idle heartbeats */
        if (typeof ovScrollBehavior === "function" && ovScrollBehavior() === "auto") return;
        const now = Date.now();
        if (!isDataChange) {
          if (now - lastIdleBadgePulseAt < 20000) return;
          lastIdleBadgePulseAt = now;
          const activeSec = document.querySelector(`.panel-view[data-panel-id="${panelId || resolveActivePanelId()}"]`);
          const quietBadge = activeSec?.querySelector("[data-stream-badge], #ovResViewBadge, #ovOutRuleCountBadge, #ovLlmTotalBadge");
          if (quietBadge) ovShimmer.pulse(quietBadge, 900);
          return;
        }
        if (now - lastShimmerAt < 2500) return;
        lastShimmerAt = now;
        const activeId = panelId || resolveActivePanelId();
        const banner = document.getElementById("ovLiveHydrationBanner");
        if (banner && !banner.hidden) ovShimmer.bg(banner, 950);

        const sec = document.querySelector(`.panel-view[data-panel-id="${activeId}"]`);
        if (!sec || sec.hidden) return;

        if (activeId === "dashboard") {
          const chartCard = sec.querySelector(".chart-panel");
          const streamBadge = sec.querySelector("[data-stream-badge]");
          const ticker = sec.querySelector(".decision-ticker");
          const cards = sec.querySelectorAll(".kpi-grid > .kpi-card");
          const sigChips = sec.querySelectorAll(".signal-rail .signal-chip");
          if (chartCard) (isDataChange ? ovShimmer.pulse(chartCard, 1150) : ovShimmer.border(chartCard, 1100));
          if (streamBadge) ovShimmer.pulse(streamBadge, 1100);
          if (ticker) ovShimmer.pulse(ticker, 1150);
          if (isDataChange) {
            cards.forEach((c) => ovShimmer.border(c, 1100));
            sigChips.forEach((chip) => ovShimmer.bg(chip, 1050));
          } else {
            if (cards[0]) ovShimmer.border(cards[0], 1050);
            if (sigChips[0]) ovShimmer.bg(sigChips[0], 1000);
          }
          const firstRow = sec.querySelector("#tbl-dashboard tbody tr:not(.empty-row)");
          if (firstRow && isDataChange) ovShimmer.bg(firstRow, 1100);
        } else if (activeId === "resources") {
          ovShimmer.border(document.getElementById("ovResStatStrip"), 1100);
          ovShimmer.pulse(document.getElementById("ovResViewBadge"), 1050);
          ovShimmer.border(document.getElementById("ovResInspector"), 1100);
          const firstChip = sec.querySelector(".ov-res-chip, .ov-hex-tile, #ovResListPane tbody tr");
          if (firstChip && isDataChange) ovShimmer.bg(firstChip, 1100);
        } else if (activeId === "operating-outcomes") {
          ovShimmer.bg(sec.querySelector(".ov-evidence-bar"), 1050);
          ovShimmer.pulse(document.getElementById("ovOutRuleCountBadge"), 1050);
          const kpis = sec.querySelectorAll(".kpi-grid > .kpi-card");
          if (isDataChange) kpis.forEach((c) => ovShimmer.border(c, 1100));
          else if (kpis[0]) ovShimmer.border(kpis[0], 1050);
          const firstRule = document.querySelector("#ovOutcomeRuleTbody tr:not(.empty-row)");
          if (firstRule && isDataChange) ovShimmer.bg(firstRule, 1100);
        } else if (activeId === "control-assurance") {
          ovShimmer.pulse(sec.querySelector(".ov-banner"), 1150);
          ovShimmer.border(sec.querySelector('section[data-ov-section="maturity"], section[aria-label*="성숙도"]'), 1100);
          const firstGuard = sec.querySelector(".ov-guard-list .ov-guard-row");
          if (firstGuard) ovShimmer.bg(firstGuard, 1050);
          const firstAside = sec.querySelector("aside .ov-inspector-card");
          if (firstAside && isDataChange) ovShimmer.border(firstAside, 1100);
        } else if (activeId === "verticals") {
          ovShimmer.bg(sec.querySelector(".ov-evidence-bar"), 1050);
          ovShimmer.pulse(sec.querySelector(".ov-vertical-card.is-selected"), 1150);
          ovShimmer.border(sec.querySelector('section[data-ov-section="selected-vertical"], section[aria-label*="선택 영역"]'), 1100);
        } else if (activeId === "cost-governance") {
          ovShimmer.bg(sec.querySelector(".ov-evidence-bar"), 1050);
          ovShimmer.border(sec.querySelector('[data-cost-pane="overview"] .surface-card'), 1100);
          const firstCard = sec.querySelector('[data-cost-pane="overview"] .kanban-card, #tbl-cost-eff tbody tr:not(.empty-row)');
          if (firstCard) ovShimmer.bg(firstCard, 1050);
        } else if (activeId === "llm-cost") {
          ovShimmer.bg(sec.querySelector(".ov-evidence-bar"), 1050);
          ovShimmer.pulse(document.getElementById("ovLlmTotalBadge"), 1100);
          ovShimmer.border(sec.querySelector('section[data-ov-section="token-trend"], section[aria-label*="토큰 추이"]'), 1100);
          const firstRow = sec.querySelector("#tbl-llm-models tbody tr:not(.empty-row)");
          if (firstRow && isDataChange) ovShimmer.bg(firstRow, 1100);
        }
      }

      function classifyPulseEventSeries(actionKind) {
        const k = String(actionKind || "").trim().toLowerCase();
        if (k.startsWith("hil.")) return { series: "human", severity: k === "hil.timeout" ? "medium" : "low", severity_band: k === "hil.timeout" ? 2 : 1 };
        if (k.includes("escape") || k.includes("policy_violation")) {
          return { series: "sec", severity: "critical", severity_band: 4 };
        }
        if (k.includes("security")) {
          return { series: "sec", severity: "high", severity_band: 3 };
        }
        if (k === "risk_gate.unified" || k === "mimir.rule-source.observed") {
          return { series: "sec", severity: "medium", severity_band: 2 };
        }
        if (k === "rca.hypothesis") {
          return { series: "sre", severity: "medium", severity_band: 2 };
        }
        if (
          k === "control_loop.abstain"
          || k === "control_loop.t0_evaluate"
          || k === "control_loop.t1_evaluate"
          || k === "control_loop.t2_evaluate"
          || k.startsWith("observation-campaign.")
          || k.startsWith("observation_campaign.")
          || k === "analyzer.finding.detected"
        ) {
          return {
            series: "sre",
            severity: k === "analyzer.finding.detected" ? "medium" : "low",
            severity_band: k === "analyzer.finding.detected" ? 2 : 1,
          };
        }
        return { series: "auto", severity: "info", severity_band: 0 };
      }

      function appendRealtimePulseEventToScatter(payload) {
        if (!payload || payload.measurement_status !== "measured") return false;
        const nowTick = Date.now();
        liveWatchTicks.push({ ts: nowTick });
        if (liveWatchTicks.length > 60) liveWatchTicks.shift();

        if (!liveDashData) return false;
        const pts = Array.isArray(liveDashData.scatter_points) ? liveDashData.scatter_points : [];
        const existingIds = new Set();
        const existingSeqs = new Set();
        for (let i = 0; i < pts.length; i += 1) {
          const p = pts[i];
          if (!p) continue;
          if (p.id) existingIds.add(String(p.id));
          if (p.seq != null && Number.isFinite(Number(p.seq))) existingSeqs.add(Number(p.seq));
        }

        const appended = [];

        // 1. Append new audit_log event if unseen
        const latestEv = payload.latest_event && typeof payload.latest_event === "object" ? payload.latest_event : null;
        if (latestEv && latestEv.seq) {
          const newId = `audit:${latestEv.seq}`;
          if (!existingIds.has(newId) && !existingSeqs.has(Number(latestEv.seq))) {
            const cls = classifyPulseEventSeries(latestEv.action_kind);
            const recAt = String(latestEv.created_at || new Date().toISOString());
            const parsedMs = Date.parse(recAt);
            const rawTarget = String(latestEv.target || "").trim();
            appended.push({
              id: newId,
              seq: Number(latestEv.seq),
              source_table: "audit_log",
              series: cls.series,
              risk_score: null,
              severity: cls.severity,
              severity_band: cls.severity_band,
              offset_ratio: 0.99,
              recorded_at: recAt,
              recorded_epoch_ms: Number.isNaN(parsedMs) ? nowTick : parsedMs,
              time_label: ovHumanize.localClock(Number.isNaN(parsedMs) ? nowTick : parsedMs),
              actor: String(latestEv.actor || "fdai"),
              action_kind: String(latestEv.action_kind || "audit.record"),
              target: rawTarget,
              resource_name: rawTarget,
              resource_type: rawTarget,
              rule_id: "",
              action_type: "",
              approval_status: String(latestEv.action_kind || "").startsWith("hil.") ? "pending" : null,
              mode: "shadow",
              tier: "",
              deep_link_panel: "audit",
              deep_link_item: newId,
              href: ovBuildItemUrl("audit", newId),
            });
            existingIds.add(newId);
            if (ovScatterGl && typeof ovScatterGl.markFreshEvent === "function") {
              ovScatterGl.markFreshEvent(newId);
            }
          }
        }

        // 2. Append newly observed Azure inventory journal deltas (resource groups, resources, deletions)
        const journalBatch = Array.isArray(payload.recent_journal_events)
          ? payload.recent_journal_events
          : (payload.latest_lineage && payload.latest_lineage.watermark
              ? [payload.latest_lineage]
              : []);
        const winMs = windowDurationMs(activeDashWindow || "15m");
        const minWindowMs = nowTick - Math.max(winMs, 15 * 60 * 1000);
        for (let i = 0; i < journalBatch.length; i += 1) {
          const je = journalBatch[i];
          if (!je || !je.watermark) continue;
          const jId = `journal:${je.watermark}`;
          if (existingIds.has(jId)) continue;
          const obsAt = String(je.observed_at || new Date().toISOString());
          const obsMs = Number.isFinite(Number(je.observed_epoch_ms)) && Number(je.observed_epoch_ms) > 0
            ? Number(je.observed_epoch_ms)
            : (Number.isNaN(Date.parse(obsAt)) ? nowTick : Date.parse(obsAt));
          if (obsMs < minWindowMs && Number(payload.delta_watermark || 0) <= 0) continue;
          const subjRef = String(je.subject_ref || "").trim();
          const shortSubj = subjRef.split("/").pop() || jId;
          const subjType = String(je.subject_type || "").trim() || (subjRef.includes("/resource-group/") ? "resource-group" : "resource");
          const mkind = String(je.mutation_kind || "upsert").trim();
          const dlItem = subjRef || jId;
          appended.push({
            id: jId,
            seq: null,
            source_table: "inventory_observation_journal",
            series: "auto",
            risk_score: null,
            severity: "info",
            severity_band: 0,
            offset_ratio: 0.99,
            recorded_at: obsAt,
            recorded_epoch_ms: obsMs,
            time_label: ovHumanize.localClock(obsMs),
            actor: String(je.source_identity || "fdai.delivery.azure_inventory_observer"),
            action_kind: `inventory.${mkind}`,
            target: shortSubj,
            resource_name: shortSubj,
            resource_ref: subjRef,
            resource_type: subjType,
            rule_id: "",
            action_type: "",
            approval_status: null,
            mode: "shadow",
            tier: "T0",
            deep_link_panel: "ontology",
            deep_link_item: dlItem,
            href: ovBuildItemUrl("ontology", dlItem),
          });
          existingIds.add(jId);
          if (ovScatterGl && typeof ovScatterGl.markFreshEvent === "function") {
            ovScatterGl.markFreshEvent(dlItem);
          }
        }

        if (!appended.length) {
          if (dashTimelineMode !== "live") {
            const ringGroup = document.getElementById("ovScatterLiveRing");
            if (ringGroup) {
              const clones = Array.from(ringGroup.childNodes).map((n) => n.cloneNode(true));
              ringGroup.replaceChildren(...clones);
            }
          }
          return false;
        }

        // Fixed-capacity ring buffer (max 2000 points) to guarantee bounded memory
        const nextPts = pts.concat(appended);
        if (nextPts.length > 2000) {
          nextPts.splice(0, nextPts.length - 2000);
        }
        liveDashData.scatter_points = nextPts;
        if (dashTimelineMode === "live" || Number(payload.delta_watermark || 0) > 0 || Number(payload.delta_audit || 0) > 0) {
          liveDashData.has_recent_events = true;
          if (!liveDashData.timeline_meta || typeof liveDashData.timeline_meta !== "object") {
            liveDashData.timeline_meta = { window: activeDashWindow || "15m" };
          }
          liveDashData.timeline_meta.has_recent_events = true;
          liveDashData.timeline_meta.server_now_epoch_ms = Date.now();
          dashTimelineMode = "live";
        }
        renderLiveDashboardScatter(liveDashData);
        updateDashboardChartSummary();
        return true;
      }

      function formatPulseAge(rxAt) {
        if (!rxAt) return "연결 중";
        const sec = Math.max(0, Math.floor((Date.now() - rxAt) / 1000));
        if (sec <= 2) return "방금 전";
        if (sec < 60) return `${sec}초 전`;
        return `${Math.floor(sec / 60)}분 전`;
      }

      let lastPulseMetaText = "";
      let ovStaleWarnActive = false;
      function renderLivePulseMeta() {
        if (document.hidden) return;
        const metaEl = document.getElementById("ovLivePulseMeta");
        const stateBadge = document.getElementById("ovLiveStateBadge");
        if (!metaEl) return;
        let nextText = "";
        const refTs = Math.max(lastPulseRxAt || 0, lastHydratedAt || 0);
        const ageSec = refTs ? Math.max(0, Math.floor((Date.now() - refTs) / 1000)) : 0;
        const isStale = isLiveModeActive() && !dashPulsePaused && refTs > 0 && ageSec >= 90;

        if (!isLiveModeActive()) {
          nextText = "";
          ovStaleWarnActive = false;
        } else if (ovSseDisconnected) {
          nextText = "네트워크 또는 실시간 스트림 연결 끊김 · 자동 재연결 대기";
          setBadgeWithDot(stateBadge, "cs-badge tone-sre", "SSE 재연결 중");
        } else if (dashPulsePaused) {
          nextText = "실시간 관측 일시정지 (재개 시 즉시 동기화)";
          ovStaleWarnActive = false;
        } else if (isStale) {
          /* R079: Honest freshness warning when sync is stale >= 90s */
          const mins = Math.max(1, Math.floor(ageSec / 60));
          nextText = `마지막 동기화 ${ovHumanize.localClock(refTs)} (KST) · ${mins}분 경과: 새로고침 권장`;
          if (!ovStaleWarnActive) {
            ovStaleWarnActive = true;
            setBadgeWithDot(stateBadge, "cs-badge tone-sre", "동기화 지연 (Stale)");
          }
        } else if (lastPulsePayload && lastPulsePayload.measurement_status === "measured") {
          const latestObsIso = (lastPulsePayload.latest_event && lastPulsePayload.latest_event.recorded_at)
            || (typeof liveDashSnapshot === "object" && liveDashSnapshot && liveDashSnapshot.last_recorded_at)
            || "";
          const obsMs = latestObsIso ? Date.parse(latestObsIso) : NaN;
          const obsAgeMin = Number.isFinite(obsMs) ? Math.max(0, Math.floor((Date.now() - obsMs) / 60000)) : 0;
          const isObsDelayed = Number.isFinite(obsMs) && obsAgeMin >= 15;
          if (isObsDelayed) {
            ovStaleWarnActive = true;
            setBadgeWithDot(stateBadge, "cs-badge tone-sre", `Live 실측 연동 · 관측 ${obsAgeMin}분 지연`);
          } else if (ovStaleWarnActive) {
            ovStaleWarnActive = false;
            setBadgeWithDot(stateBadge, "cs-badge tone-live", "Live 실측 연동 · 실시간 운영 기록");
          }
          const dAudit = Number(lastPulsePayload.delta_audit || 0);
          const dWm = Number(lastPulsePayload.delta_watermark || 0);
          const deltaNote = dAudit > 0
            ? `새 기록 +${dAudit}건`
            : dWm > 0
              ? `리소스 갱신 +${dWm}건`
              : "동기화 완료";
          const dropNote = ovDroppedPulseCount > 0 ? ` · 누락 프레임 ${ovDroppedPulseCount}건 보정` : "";
          const obsDelayNote = isObsDelayed ? ` · 마지막 수집 ${obsAgeMin}분 전 (수집기 확인 필요)` : "";
          nextText = `${isObsDelayed ? "관측 지연" : "실시간 관측 중"} · ${deltaNote}${dropNote} · ${formatPulseAge(lastPulseRxAt)}${obsDelayNote}`;
        }
        if (refTs > 0) {
          const iso = new Date(refTs).toISOString();
          if (metaEl.getAttribute("data-fdai-reltime") !== iso) {
            metaEl.setAttribute("data-fdai-reltime", iso);
            metaEl.setAttribute("datetime", iso);
          }
        }
        if (nextText !== lastPulseMetaText) {
          lastPulseMetaText = nextText;
          metaEl.textContent = nextText;
        }
      }

      let ovAuthBlocked = false;
      let lastPulseDashSig = "";
      function applyLivePulseToDashboard(payload) {
        if (ovAuthBlocked || !payload || payload.measurement_status !== "measured") return;
        const dAuditCheck = Number(payload.delta_audit || 0);
        const dWmCheck = Number(payload.delta_watermark || 0);
        const dashSig = `${payload.ontology_resources_total}:${payload.azure_resources_total}:${payload.hil_pending}:${payload.open_incidents}:${payload.audit_latest_seq}:${payload.journal_watermark}:${dAuditCheck}:${dWmCheck}:${dashTimelineMode}`;
        if (dAuditCheck === 0 && dWmCheck === 0 && dashTimelineMode !== "live" && dashSig === lastPulseDashSig) {
          return;
        }
        lastPulseDashSig = dashSig;
        const sec = document.querySelector('.panel-view[data-panel-id="dashboard"]');
        if (!sec) return;
        const cards = sec.querySelectorAll(".kpi-grid > .kpi-card");

        // Pulse figures cover the whole estate. With a scope selected, the resource and incident
        // cards keep the scoped values from the dashboard API.
        const scoped = Boolean(resState.sub && resState.sub !== "all");
        if (typeof payload.azure_resources_total === "number" && cards[0]) {
          const valEl = scoped ? null : cards[0].querySelector('[data-ov-kpi="resources"]');
          const nextTxt = `${payload.azure_resources_total.toLocaleString()}개`;
          if (valEl && valEl.textContent !== nextTxt) {
            valEl.textContent = nextTxt;
            ovShimmer.pulse(cards[0], 1150);
          }
        }
        if (typeof payload.open_incidents === "number" && cards[1] && !scoped) {
          const valEl = cards[1].querySelector('[data-ov-kpi="risks"]');
          const nextTxt = `${payload.open_incidents.toLocaleString()}건`;
          if (valEl && valEl.textContent !== nextTxt) {
            valEl.textContent = nextTxt;
            ovShimmer.pulse(cards[1], 1150);
          }
          const foots = cards[1].querySelectorAll(".kpi-foot span");
          const footTxt = `진행 장애 ${payload.open_incidents.toLocaleString()}건`;
          if (foots[0] && foots[0].textContent !== footTxt) {
            foots[0].textContent = footTxt;
          }
        }
        if (typeof payload.hil_pending === "number") {
          const el = sec.querySelector('[data-ov-kpi="human"]');
          const nextTxt = `${payload.hil_pending.toLocaleString()}건`;
          if (el && el.textContent !== nextTxt) {
            el.textContent = nextTxt;
            if (cards[2]) ovShimmer.pulse(cards[2], 1150);
          }
          const ctrlHil = document.getElementById("ovCtrlHilCount");
          if (ctrlHil) ctrlHil.textContent = `${payload.hil_pending.toLocaleString()}건 →`;
        }
        if (typeof payload.audit_total === "number" && cards[3]) {
          const foots = cards[3].querySelectorAll(".kpi-foot span");
          if (foots[1]) {
            const parts = foots[1].textContent.split("·");
            const prefix = parts.length > 1 ? `${parts[0].trim()} · ` : "";
            const nextAudit = `${prefix}감사 ${payload.audit_total.toLocaleString()}건${scoped ? " (전체 범위)" : ""}`;
            if (foots[1].textContent !== nextAudit) {
              foots[1].textContent = nextAudit;
              ovShimmer.pulse(cards[3], 1150);
            }
          }
        }

        const dAudit = Number(payload.delta_audit || 0);
        const dWm = Number(payload.delta_watermark || 0);
        const streamBadge = sec.querySelector("[data-stream-badge]");
        if (streamBadge) {
          setBadgeWithDot(
            streamBadge,
            dashPulsePaused ? "cs-badge" : "cs-badge tone-live",
            dashPulsePaused ? "관측 일시정지" : ((dAudit > 0 || dWm > 0) ? "실시간 갱신됨" : "실시간 관측 중")
          );
        }

        const latestEv = payload.latest_event && typeof payload.latest_event === "object" ? payload.latest_event : null;
        const latestLin = payload.latest_lineage && typeof payload.latest_lineage === "object" ? payload.latest_lineage : null;
        const ticker = sec.querySelector(".decision-ticker");
        if (ticker && (latestEv || latestLin)) {
          const tMono = ticker.querySelector(".ov-num-cell, .cell-mono");
          const tBadge = ticker.querySelector(".cs-badge");
          const tText = ticker.querySelector(".ticker-text");
          const tLink = ticker.querySelector("a.cs-btn");
          const linNewer = Boolean(
            latestLin && latestLin.subject_ref && (
              dWm > 0 || !latestEv || (
                latestLin.observed_at && latestEv.created_at
                && Date.parse(latestLin.observed_at) > Date.parse(latestEv.created_at)
              )
            )
          );
          if (linNewer && latestLin) {
            if (tMono && latestLin.observed_at) {
              tMono.textContent = ovHumanize.timestamp(latestLin.observed_at);
            }
            setBadgeWithDot(tBadge, "cs-badge tone-live", dWm > 0 ? "리소스 감지" : "리소스 관측");
            const subjShort = String(latestLin.subject_ref || "").split("/").pop() || "관측 대상";
            const verbKo = latestLin.mutation_kind === "delete" ? "삭제 감지" : "실시간 관측";
            if (tText) {
              tText.textContent = `Heimdall · Azure ${subjShort} ${verbKo}`;
            }
            if (dWm > 0 && typeof ovTickerEngine !== "undefined" && ovTickerEngine && typeof ovTickerEngine.pushRealtimeEvent === "function") {
              ovTickerEngine.pushRealtimeEvent(
                { actorKo: "Heimdall", title: `Azure ${subjShort} ${verbKo}` },
                `wm:${latestLin.watermark || payload.journal_watermark}`
              );
            }
            if (tLink && latestLin.subject_ref) {
              tLink.setAttribute("href", ovBuildItemUrl("ontology", latestLin.subject_ref));
            }
          } else if (latestEv) {
            if (tMono && latestEv.created_at) {
              tMono.textContent = ovHumanize.timestamp(latestEv.created_at);
            }
            const evSum = ovHumanize.eventSummary(latestEv);
            const actorClean = evSum.actorKo.replace(/\s*\(([^)]+)\)/g, " · $1");
            const rawKind = String(latestEv.action_kind || "").toLowerCase();
            const badgeTone = rawKind.startsWith("hil.")
              ? "tone-human"
              : (rawKind.includes("risk_gate") || rawKind.includes("security") || rawKind.includes("escape"))
                ? "tone-sec"
                : (rawKind.includes("rca") || rawKind.includes("abstain"))
                  ? "tone-sre"
                  : "tone-live";
            setBadgeWithDot(tBadge, `cs-badge ${badgeTone}`, dAudit > 0 ? "새 기록 감지" : "최근 기록");
            if (tText) {
              tText.textContent = `${actorClean}: ${evSum.title}`;
            }
            if (dAudit > 0) {
              ovTickerEngine.pushRealtimeEvent(evSum, latestEv.seq || payload.audit_latest_seq);
            }
            if (tLink && (latestEv.seq || payload.audit_latest_seq)) {
              const seqNum = latestEv.seq || payload.audit_latest_seq;
              tLink.setAttribute("href", ovBuildItemUrl("audit", `audit:${seqNum}`));
            }
          } else if (latestLin) {
            setBadgeWithDot(tBadge, "cs-badge tone-live", "리소스 갱신");
            const subjShort = String(latestLin.subject_ref || "").split("/").pop() || "관측 대상";
            const subjKo = ovHumanize.resourceType(subjShort);
            const srcKo = ovHumanize.actor(latestLin.source_identity || "inventory");
            if (tText) {
              tText.textContent = `${srcKo} · ${subjKo} 상태 갱신 기록`;
            }
            if (tLink && latestLin.subject_ref) {
              tLink.setAttribute("href", ovBuildItemUrl("ontology", latestLin.subject_ref));
            }
          }
        }

        appendRealtimePulseEventToScatter(payload);
      }

      let ovMissedPulseWhileHidden = false;

      function handleLivePulse(payload) {
        if (!payload || typeof payload !== "object" || !isLiveModeActive()) return;
        const key = `${payload.tick || ""}:${payload.audit_latest_seq || ""}:${payload.journal_watermark || ""}:${payload.delta_audit || ""}`;
        if (key === lastPulseKey) return;
        /* R092: Honest dropped-frame & reconnect recovery tracking */
        if (ovSseDisconnected) {
          ovSseDisconnected = false;
          setBadgeWithDot(document.getElementById("ovLiveStateBadge"), "cs-badge tone-live", "Live 실측 연동 · 스트림 복구됨");
        }
        const curTick = Number(payload.tick);
        if (Number.isFinite(curTick) && curTick > 0) {
          if (lastPulseTick !== null && curTick > lastPulseTick + 1) {
            ovDroppedPulseCount += (curTick - lastPulseTick - 1);
          }
          lastPulseTick = curTick;
        }
        if (typeof payload.dropped_frames === "number" && payload.dropped_frames > 0) {
          ovDroppedPulseCount = Math.max(ovDroppedPulseCount, payload.dropped_frames);
        }
        lastPulseKey = key;
        lastPulsePayload = payload;
        lastPulseRxAt = Date.now();

        if (document.hidden) {
          const changedHidden = Number(payload.delta_audit || 0) > 0 || Number(payload.delta_watermark || 0) > 0;
          if (changedHidden) ovMissedPulseWhileHidden = true;
          return;
        }

        renderLivePulseMeta();
        if (dashPulsePaused) {
          syncStreamingContainers(false);
          return;
        }

        syncStreamingContainers(true);
        if (typeof ovScatterGl !== "undefined" && ovScatterGl && typeof ovScatterGl.pushLivePulse === "function") {
          ovScatterGl.pushLivePulse(payload);
        }
        applyLivePulseToDashboard(payload);

        const changed = Number(payload.delta_audit || 0) > 0 || Number(payload.delta_watermark || 0) > 0;
        const activePanel = resolveActivePanelId();

        // Never trigger full panel re-fetch/re-render while chat, inspector, drawer, modal, or input focus is active.
        if (isOverviewOverlayOrInputActive()) {
          return;
        }

        // Dashboard scatter already receives incremental SSE points via pushLivePulse + applyLivePulseToDashboard.
        // Static/aggregate panels use >= 60s cooldown so background pulses never cause periodic visual flicker.
        const now = Date.now();
        const cooldownMs = activePanel === "dashboard" ? 30000 : 60000;
        if (changed && now - lastAutoRefreshAt >= cooldownMs) {
          if (activePanel === "dashboard" && liveDashData) {
            const glStats = (typeof ovScatterGl !== "undefined" && ovScatterGl && typeof ovScatterGl.getStats === "function")
              ? ovScatterGl.getStats()
              : null;
            if (glStats && (glStats.userPinnedArchive || glStats.zoom > 1.02)) {
              return;
            }
          }
          if (activePanel === "resources" && (resState.query || liveResState.offset > 0)) {
            return;
          }
          lastAutoRefreshAt = now;
          hydrateActivePanel(undefined, { force: true, silent: true, fromPulse: true });
        }
      }

      window.addEventListener("fdai:live-pulse", (ev) => {
        if (ev && ev.detail) handleLivePulse(ev.detail);
      });
      window.addEventListener("fdai:sse-status", (ev) => {
        if (!isLiveModeActive()) return;
        const st = String(ev?.detail?.status || ev?.detail?.state || "").toLowerCase();
        if (st === "reconnecting" || st === "error" || st === "closed" || st === "disconnected") {
          ovSseDisconnected = true;
          syncStreamingContainers(false);
          renderLivePulseMeta();
        } else if (st === "open" || st === "connected") {
          const wasDown = ovSseDisconnected;
          ovSseDisconnected = false;
          renderLivePulseMeta();
          if (wasDown) hydrateActivePanel(undefined, { force: true, silent: Boolean(liveDashData) });
        }
      });
      window.addEventListener("offline", () => {
        if (!isLiveModeActive()) return;
        ovSseDisconnected = true;
        syncStreamingContainers(false);
        renderLivePulseMeta();
      });
      window.addEventListener("online", () => {
        if (!isLiveModeActive()) return;
        ovSseDisconnected = false;
        renderLivePulseMeta();
        hydrateActivePanel(undefined, { force: true });
      });
      const ovPulseMetaTimer = window.setInterval(() => {
        if (document.hidden || !isLiveModeActive()) return;
        renderLivePulseMeta();
      }, 1000);
      const cleanupOvPulseMetaTimer = () => {
        window.clearInterval(ovPulseMetaTimer);
      };
      window.addEventListener("beforeunload", cleanupOvPulseMetaTimer);
      window.addEventListener("pagehide", cleanupOvPulseMetaTimer);

      // R037: Pause periodic sliding timer when backgrounded; resume quietly on return
      document.addEventListener("visibilitychange", () => {
        if (document.hidden) {
          stopDashSlidingTimer();
        } else if (!dashPulsePaused) {
          if (isLiveModeActive()) {
            renderLivePulseMeta();
            if (ovMissedPulseWhileHidden) {
              ovMissedPulseWhileHidden = false;
              hydrateActivePanel(undefined, { force: true, silent: Boolean(liveDashData) });
            } else if (resolveActivePanelId() === "dashboard" && liveDashData) {
              if (ovScatterGl.canSlide()) {
                renderLiveDashboardScatter(liveDashData);
                startDashSlidingTimer();
              } else {
                ovScatterGl.renderAll(true);
              }
            }
          } else if (resolveActivePanelId() === "dashboard" && ovScatterGl.canSlide()) {
            ovScatterGl.renderAll(true);
            startDashSlidingTimer();
          }
        }
      });

      // R038: Passive rAF-throttled resize listener (zero layout thrash)
      let ovResizeRaf = 0;
      window.addEventListener("resize", () => {
        if (ovResizeRaf) return;
        ovResizeRaf = window.requestAnimationFrame(() => {
          ovResizeRaf = 0;
          if (document.hidden) return;
          if (resolveActivePanelId() === "dashboard") {
            ovScatterGl.renderAll(true);
          }
        });
      }, { passive: true });

      document.querySelectorAll("[data-chart-pause]").forEach((btn) => {
        btn.addEventListener("click", () => {
          window.requestAnimationFrame(() => {
            dashPulsePaused = btn.getAttribute("aria-pressed") === "true";
            renderLivePulseMeta();
            syncStreamingContainers(isLiveModeActive() && !dashPulsePaused);
            if (dashPulsePaused) {
              stopDashSlidingTimer();
              ovScatterGl.renderAll(true);
            } else if (isLiveModeActive()) {
              if (ovScatterGl.canSlide()) startDashSlidingTimer();
              if (liveDashData) renderLiveDashboardScatter(liveDashData);
            } else if (!isLiveModeActive() && ovScatterGl.canSlide()) {
              startDashSlidingTimer();
            }
            const streamBadge = document.querySelector('.panel-view[data-panel-id="dashboard"] [data-stream-badge]');
            if (streamBadge && isLiveModeActive()) {
              if (dashPulsePaused) {
                setBadgeWithDot(streamBadge, "cs-badge", "관측 일시정지");
              } else if (lastPulsePayload) {
                applyLivePulseToDashboard(lastPulsePayload);
              }
            }
          });
        });
      });

      // Full-row click & keyboard (Enter/Space) responsiveness for all dynamic overview tables
      ["#tbl-dashboard tbody", "#tbl-llm-models tbody", "#tbl-ov-verticals tbody", "#ovOutcomeRuleTable tbody", "#tbl-cost-eff tbody"].forEach((sel) => {
        const tbody = document.querySelector(sel);
        if (!tbody) return;
        const triggerRow = (tr) => {
          if (!tr) return;
          if (tr.hasAttribute("data-drawer-title")) {
            tr.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true }));
            return;
          }
          tr.querySelector("button[data-drawer-title]")?.click();
        };
        tbody.addEventListener("click", (e) => {
          if (!(e.target instanceof Element)) return;
          const tr = e.target.closest("tr:not(.empty-row)");
          if (sel === "#tbl-dashboard tbody" && tr) {
            const btn = tr.querySelector("button[data-drawer-item-id]");
            const itemId = btn?.getAttribute("data-drawer-item-id") || "";
            if (itemId) highlightDashboardItem(itemId);
          }
          if (e.target.closest("button, a")) return;
          if (tr && !tr.hasAttribute("data-drawer-title")) {
            tr.querySelector("button[data-drawer-title]")?.click();
          }
        });
        tbody.addEventListener("keydown", (e) => {
          if (e.key !== "Enter" && e.key !== " ") return;
          if (!(e.target instanceof Element)) return;
          if (e.target.closest("button, a")) return;
          const tr = e.target.closest("tr:not(.empty-row)");
          if (!tr) return;
          e.preventDefault();
          triggerRow(tr);
        });
      });

      /* 9. Rich Operator-First Dashboard Drawer (5-block visual hierarchy + cached lazy live enrichment) */
      let drawerRichReqSeq = 0;
      let drawerRichAbort = null;
      const drawerLazyCache = new Map();
      const DRAWER_CACHE_TTL_MS = 30000;

      async function fetchDrawerLazyJson(url, signal) {
        const cached = drawerLazyCache.get(url);
        if (cached && Date.now() - cached.at < DRAWER_CACHE_TTL_MS) {
          return cached.data;
        }
        const res = await fetchOverviewJson(url, signal);
        if (!res.ok || !res.data) return null;
        const payload = res.data.data || res.data;
        drawerLazyCache.set(url, { at: Date.now(), data: payload });
        return payload;
      }

      function drSection(title, rightText, opts) {
        const o = opts || {};
        const sec = createEl("section", "ov-dr-section");
        if (o.id) sec.id = o.id;
        const head = createEl("div", "ov-dr-sec-head");
        const titleWrap = createEl("span", "ov-dr-sec-title");
        if (o.dotColor) {
          const dot = createEl("span", "ov-dr-sec-dot");
          dot.style.background = o.dotColor;
          dot.setAttribute("aria-hidden", "true");
          titleWrap.appendChild(dot);
        }
        titleWrap.appendChild(document.createTextNode(title));
        if (o.countText) {
          titleWrap.appendChild(createEl("span", "ov-dr-sec-count", o.countText));
        }
        head.appendChild(titleWrap);
        if (o.moreHref && o.moreLabel) {
          const more = createEl("a", "ov-dr-sec-link", o.moreLabel);
          more.href = safeRouteHref(o.moreHref, "/overview/dashboard");
          more.setAttribute("data-action-surface", "navigate");
          head.appendChild(more);
        } else if (rightText) {
          head.appendChild(createEl("span", "ov-dr-sec-meta", rightText));
        }
        sec.appendChild(head);
        return sec;
      }

      function drKpiStrip(cells, barSegments) {
        const sec = createEl("section", "ov-dr-section ov-dr-strip-sec");
        const grid = createEl("div", "ov-dr-kpi-strip");
        grid.style.gridTemplateColumns = `repeat(${Math.max(1, cells.length)}, minmax(0, 1fr))`;
        cells.forEach((c) => {
          const cell = createEl(c.targetId || c.href ? (c.href ? "a" : "button") : "div", "ov-dr-kpi-cell");
          if (c.href) {
            cell.href = safeRouteHref(c.href, "/overview/dashboard");
            cell.setAttribute("data-action-surface", "navigate");
          } else if (c.targetId) {
            cell.type = "button";
            cell.addEventListener("click", () => {
              document.getElementById(c.targetId)?.scrollIntoView({ behavior: "smooth", block: "start" });
            });
          }
          const lbl = createEl("span", "ov-dr-kpi-label");
          if (c.dotColor) {
            const d = createEl("span", "ov-dr-sec-dot");
            d.style.background = c.dotColor;
            d.setAttribute("aria-hidden", "true");
            lbl.appendChild(d);
          }
          lbl.appendChild(document.createTextNode(c.label));
          // Exception-first summary: an alert value is emphasised, a zero value recedes, the unit stays quiet.
          // textContent is unchanged ("3건"); only the unit is wrapped for typography.
          const valText = String(c.value == null ? "" : c.value);
          const valParts = valText.match(/^([+-]?[\d.,]+)(\s*[^\d\s.,].*)$/);
          const isZero = /^[+-]?0+(?:[.,]0+)?$/.test(valParts ? valParts[1] : valText.trim());
          const val = createEl("strong", `ov-dr-kpi-val${c.tone ? " is-" + c.tone : ""}${isZero && !c.tone ? " is-zero" : ""}`);
          if (valParts) {
            val.append(document.createTextNode(valParts[1]), createEl("span", "ov-dr-kpi-unit", valParts[2]));
          } else {
            val.textContent = valText;
          }
          cell.append(lbl, val);
          grid.appendChild(cell);
        });
        sec.appendChild(grid);
        if (Array.isArray(barSegments) && barSegments.length) {
          const bar = createEl("div", "ov-dr-bar ov-dr-bar-thin");
          // Decorative proportion only: the same values are already readable in the cells above.
          bar.setAttribute("aria-hidden", "true");
          barSegments.forEach((seg) => {
            const pct = Math.max(0, Math.min(100, Number(seg.pct || 0)));
            if (pct > 0) {
              const s = document.createElement("span");
              s.style.width = `${pct}%`;
              s.style.background = seg.color || "var(--sig-live)";
              bar.appendChild(s);
            }
          });
          sec.appendChild(bar);
        }
        return sec;
      }

      function drParentChildName(rawId, fallbackName) {
        const cleanName = String(fallbackName || "").trim();
        const idStr = String(rawId || "");
        const segs = idStr.split("/").filter(Boolean);
        const provIdx = segs.findIndex((s) => s.toLowerCase() === "providers");
        if (provIdx >= 0 && segs.length >= provIdx + 6) {
          const parentName = segs[provIdx + 3];
          const childName = segs[segs.length - 1];
          if (parentName && childName && parentName.toLowerCase() !== childName.toLowerCase()) {
            return { parent: parentName, name: cleanName || childName };
          }
        }
        return { parent: "", name: cleanName || (segs.length ? segs[segs.length - 1] : "리소스") };
      }

      function drBar(segments) {
        const wrap = document.createDocumentFragment();
        const bar = createEl("div", "ov-dr-bar");
        const leg = createEl("div", "ov-dr-bar-legend");
        segments.forEach((seg) => {
          const pct = Math.max(0, Math.min(100, Number(seg.pct || 0)));
          if (pct > 0) {
            const span = document.createElement("span");
            span.style.width = `${pct}%`;
            span.style.background = seg.color || "var(--sig-live)";
            bar.appendChild(span);
          }
          if (!seg.label) return; // the remainder segment has nothing to explain
          const li = createEl("span", "ov-dr-legend-item");
          const dot = createEl("span", "cs-dot");
          dot.style.background = seg.color || "var(--sig-live)";
          li.append(dot, document.createTextNode(seg.label));
          leg.appendChild(li);
        });
        wrap.append(bar, leg);
        return wrap;
      }

      // opts.layout === "rows" renders quiet label/value lines instead of boxed tiles (same DOM, one modifier class).
      function drStatGrid(stats, opts) {
        const grid = createEl("div", "ov-dr-stat-grid");
        if (opts && opts.layout === "rows") grid.classList.add("is-rows");
        stats.forEach(([label, val]) => {
          const box = createEl("div", "ov-dr-stat");
          const valText = val || "-";
          const valEl = createEl("strong", "ov-dr-stat-val", valText);
          // Tooltip only while the value is actually clipped (shell tooltip engine: [data-ut-trunc]).
          if (val) valEl.setAttribute("data-ut-trunc", "");
          box.append(createEl("span", "ov-dr-stat-label", label), valEl);
          grid.appendChild(box);
        });
        return grid;
      }

      function drItemLink(opts) {
        const a = createEl("a", "ov-dr-item");
        a.href = safeRouteHref(opts.href, "/overview/dashboard");
        a.setAttribute("data-action-surface", "navigate");
        const rowMain = createEl("div", "ov-dr-item-row");
        const left = createEl("div", "ov-dr-item-left");
        if (opts.icon) {
          const ico = createEl("img", "ov-az-ico ov-dr-ico-sm");
          ico.src = safeRouteHref(opts.icon, "/azure-icons/monitor.svg");
          ico.alt = "";
          ico.setAttribute("aria-hidden", "true");
          left.appendChild(ico);
        }
        const copy = createEl("div", "ov-dr-item-copy");
        const ttlText = opts.title || "항목";
        const ttl = createEl("span", "ov-dr-item-title");
        if (opts.parentPrefix) {
          ttl.append(
            createEl("span", "ov-dr-item-parent", `${opts.parentPrefix} / `),
            document.createTextNode(ttlText)
          );
        } else {
          ttl.textContent = ttlText;
        }
        // No blanket title/data-ut-tip: the full text appears only when the ellipsis actually clips it.
        ttl.setAttribute("data-ut-trunc", "");
        copy.appendChild(ttl);
        if (opts.sub && opts.subTail) {
          // subTail (e.g. an expiry) never truncates: only the leading context ellipsizes.
          // textContent stays identical to the single-string form: `${sub} · ${subTail}`.
          const sub = createEl("span", "ov-dr-item-sub has-tail");
          const tail = createEl("span", "ov-dr-item-sub-tail");
          tail.append(document.createTextNode(" · "), createEl("span", "ov-dr-item-sub-tail-text", opts.subTail));
          sub.append(createEl("span", "ov-dr-item-sub-main", opts.sub), tail);
          sub.setAttribute("data-ut-trunc", "");
          copy.appendChild(sub);
        } else if (opts.sub || opts.subTail) {
          const subText = opts.sub || opts.subTail;
          const sub = createEl("span", "ov-dr-item-sub", subText);
          sub.setAttribute("data-ut-trunc", "");
          copy.appendChild(sub);
        }
        left.appendChild(copy);
        const right = createEl("div", "ov-dr-item-right");
        if (opts.badge) {
          const b = createEl("span", `cs-badge ${opts.tone ? "tone-" + opts.tone : ""}`.trim());
          setBadgeWithDot(b, `cs-badge ${opts.tone ? "tone-" + opts.tone : ""}`.trim(), opts.badge);
          right.appendChild(b);
        } else if (opts.rightLabel) {
          right.appendChild(createEl("span", "ov-dr-item-metric", opts.rightLabel));
        }
        // Glyph is drawn by the shared drawer kit (CSS mask), so the node carries no text arrow.
        const chev = createEl("span", "ov-dr-item-chev");
        chev.setAttribute("aria-hidden", "true");
        right.appendChild(chev);
        rowMain.append(left, right);
        a.appendChild(rowMain);
        if (typeof opts.sharePct === "number" && Number.isFinite(opts.sharePct)) {
          const track = createEl("div", "ov-dr-share-track");
          const fill = createEl("span", "ov-dr-share-fill");
          fill.style.width = `${Math.max(2, Math.min(100, opts.sharePct))}%`;
          track.appendChild(fill);
          a.appendChild(track);
        }
        return a;
      }

      // <ov-drawer-blocks>
      // Dashboard detail drawer block contract:
      //   1 head (shell) -> 2 key facts -> 3 next actions (1 primary + max 2 secondary) -> 4 one collapsed evidence block.
      // Nothing is dropped: actions beyond the visible limit and the JSON snapshot move into block 4.
      const DR_MAX_SECONDARY_ACTIONS = 2;
      const DR_ACTION_FALLBACK_HREF = "/overview/dashboard";

      function drNormalizeHref(raw) {
        const s = String(raw == null ? "" : raw).trim();
        if (!s) return "";
        try {
          const u = new URL(s, "http://fdai.invalid");
          const qs = Array.from(u.searchParams.entries())
            .map(([k, v]) => `${k}=${v}`)
            .sort()
            .join("&");
          const path = u.pathname.replace(/\/+$/, "") || "/";
          return `${path}?${qs}${u.hash}`;
        } catch (_e) {
          return s;
        }
      }

      function drCleanActionLabel(label) {
        return String(label == null ? "" : label).replace(/\s*→\s*$/, "").trim();
      }

      // Pure planner. `jump` is the shell footer link ({label, href}) when the trigger declares one.
      function planDrawerActions(actions, jump) {
        const seen = new Set();
        const list = [];
        (Array.isArray(actions) ? actions : []).forEach((act) => {
          if (!act) return;
          const label = drCleanActionLabel(act.label);
          if (!label) return;
          if (typeof act.onClick === "function") {
            list.push({ label, href: "", onClick: act.onClick, key: "" });
            return;
          }
          const href = safeRouteHref(act.href, DR_ACTION_FALLBACK_HREF);
          const key = drNormalizeHref(href);
          if (seen.has(key)) return;
          seen.add(key);
          list.push({ label, href, onClick: null, key });
        });
        let primary = null;
        // An unsafe or empty jump target is never promoted (safeRouteHref would swap in a fallback).
        const jumpRaw = String(jump && jump.href ? jump.href : "").trim();
        const jumpHref = jumpRaw && safeRouteHref(jumpRaw, DR_ACTION_FALLBACK_HREF) === jumpRaw ? jumpRaw : "";
        const jumpKey = jumpHref ? drNormalizeHref(jumpHref) : "";
        if (jumpKey) {
          const idx = list.findIndex((a) => a.key === jumpKey);
          const jumpLabel = drCleanActionLabel(jump.label);
          if (idx >= 0) {
            primary = list.splice(idx, 1)[0];
            if (jumpLabel) primary.label = jumpLabel;
          } else {
            primary = { label: jumpLabel || "관련 상세 화면 열기", href: jumpHref, onClick: null, key: jumpKey };
          }
        } else if (list.length) {
          primary = list.shift();
        }
        return {
          primary,
          secondary: list.slice(0, DR_MAX_SECONDARY_ACTIONS),
          overflow: list.slice(DR_MAX_SECONDARY_ACTIONS),
          primaryFromJump: Boolean(jumpKey),
        };
      }

      function readDrawerJump() {
        const jmp = document.getElementById("fdaiDrawerJump");
        if (!jmp) return null;
        if (jmp.hidden && jmp.getAttribute("data-drawer-merged") !== "1") return null;
        const href = (jmp.getAttribute("href") || "").trim();
        if (!href) return null;
        return { label: jmp.textContent || "", href };
      }

      function drActionNode(act, className) {
        const node = createEl(act.onClick ? "button" : "a", className);
        if (act.onClick) {
          node.type = "button";
          node.setAttribute("data-action-surface", "none");
          node.addEventListener("click", act.onClick);
        } else {
          node.href = act.href;
          node.setAttribute("data-action-surface", "navigate");
        }
        node.append(createEl("span", "ov-dr-action-label", act.label));
        return node;
      }

      function drActionsSection(actions) {
        const plan = planDrawerActions(actions, readDrawerJump());
        const sec = drSection("바로가기");
        sec.setAttribute("data-drawer-block", "actions");
        const list = createEl("div", "ov-dr-actions");
        if (plan.primary) list.appendChild(drActionNode(plan.primary, "ov-dr-action is-primary"));
        plan.secondary.forEach((act) => list.appendChild(drActionNode(act, "ov-dr-action")));
        sec.appendChild(list);
        sec.hidden = !plan.primary && !plan.secondary.length;
        sec.ovOverflowActions = plan.overflow.map((act) => drActionNode(act, "ov-dr-action is-overflow"));
        sec.ovPrimaryFromJump = plan.primaryFromJump;
        return sec;
      }

      // Skeleton placeholder for lazily loaded drawer sections (no spinner text; label stays accessible).
      // Two row-shaped placeholders approximate the list rows that replace them, so the section keeps its height.
      function drLoading(label) {
        const box = createEl("div", "ov-dr-loading ov-dr-skeleton");
        box.setAttribute("role", "status");
        box.setAttribute("aria-live", "polite");
        box.setAttribute("aria-busy", "true");
        box.setAttribute("aria-label", label || "불러오는 중");
        [["is-med", "is-short"], ["is-short", "is-med"]].forEach((mods) => {
          const row = createEl("span", "ov-dr-skel-row");
          row.setAttribute("aria-hidden", "true");
          mods.forEach((mod) => {
            const bar = createEl("span", `cs-skeleton cs-skel-line ${mod}`);
            bar.setAttribute("aria-hidden", "true");
            row.appendChild(bar);
          });
          box.appendChild(row);
        });
        return box;
      }

      // Adds a content-local state cue to a readable status line (the text node itself is untouched).
      // kind: "empty" (nothing to show), "ok" (verified good), "info" (a count without sample rows),
      // "unavailable" (source missing; neutral, never error styling).
      function drState(node, kind) {
        if (!node) return node;
        node.classList.add("ov-dr-state", `is-${kind || "empty"}`);
        return node;
      }

      // Sets the count chip beside a section title, creating it when the section was built without one.
      function drSetSectionCount(sec, text) {
        const title = sec ? sec.querySelector(".ov-dr-sec-title") : null;
        if (!title) return;
        let count = title.querySelector(".ov-dr-sec-count");
        if (!text) {
          if (count) count.remove();
          return;
        }
        if (!count) {
          count = createEl("span", "ov-dr-sec-count");
          title.appendChild(count);
        }
        count.textContent = text;
      }

      // One quiet line replaces the boundary boilerplate that used to repeat on every item.
      function drBoundaryNote(text) {
        const note = createEl("p", "ov-dr-note", text);
        note.setAttribute("data-drawer-block", "note");
        return note;
      }

      function drCheckPills(title, pills) {
        const sec = drSection(title);
        const wrap = createEl("div", "ov-dr-pills");
        pills.forEach((p) => {
          const el = createEl("span", "ov-dr-pill");
          const dot = createEl("span", "cs-dot");
          dot.style.background = p.color || "var(--sig-live)";
          el.append(dot, document.createTextNode(p.label));
          wrap.appendChild(el);
        });
        sec.appendChild(wrap);
        return sec;
      }

      function parseKvPairsAttr(raw) {
        const out = {};
        String(raw || "")
          .split(";")
          .map((s) => s.trim())
          .filter(Boolean)
          .forEach((entry) => {
            const idx = entry.indexOf("|");
            if (idx > 0) {
              const k = entry.slice(0, idx).trim();
              const v = entry.slice(idx + 1).trim();
              if (k) out[k] = v;
            }
          });
        return out;
      }

      let lastDrawerTriggerEl = null;

      function drEvidenceExtra(className, title, metaText) {
        const wrap = createEl("div", `ov-dr-evidence-extra ${className}`.trim());
        const head = createEl("div", "ov-dr-evidence-head");
        head.appendChild(createEl("span", "", title));
        if (metaText) head.appendChild(createEl("span", "disc-meta", metaText));
        wrap.appendChild(head);
        return wrap;
      }

      function mountRichDrawerSlot(richRoot, keepDefaultGrid) {
        const factsHost = document.getElementById("fdaiDrawerFacts");
        if (!factsHost) return;
        const oldRich = factsHost.querySelector("#ovDrawerRichSlot");
        if (oldRich && oldRich !== richRoot) oldRich.remove();
        // Mount can run more than once per open (locale switch, live refresh): never stack extras.
        Array.from(factsHost.querySelectorAll(".ov-dr-evidence-extra")).forEach((node) => node.remove());
        const kvGrid = factsHost.querySelector(".drawer-kv-grid");
        if (kvGrid) kvGrid.hidden = !keepDefaultGrid;
        richRoot.id = "ovDrawerRichSlot";

        // Block 3: a single "next actions" section, always after the facts.
        let actionsSec = richRoot.querySelector('[data-drawer-block="actions"]');
        // A finding drawer links from its section heads, so its one primary action stays in the footer.
        if (!actionsSec && !richRoot.ovKeepFooterJump && readDrawerJump()) {
          actionsSec = drActionsSection([]);
        }
        if (actionsSec) richRoot.appendChild(actionsSec);
        // Block 2: everything else in the rich slot is key-fact content.
        Array.from(richRoot.children).forEach((child) => {
          if (child !== actionsSec && !child.hasAttribute("data-drawer-block")) {
            child.setAttribute("data-drawer-block", "facts");
          }
        });
        // The footer jump link is merged into the primary action so one destination is shown once.
        const jumpEl = document.getElementById("fdaiDrawerJump");
        if (jumpEl && actionsSec && !actionsSec.hidden && actionsSec.ovPrimaryFromJump) {
          jumpEl.hidden = true;
          jumpEl.setAttribute("data-drawer-merged", "1");
        }

        // Block 4: collapsed tracking IDs (Principle B) or overflow actions only (no auto-generated JSON dump).
        const extras = [];
        const overflow = actionsSec && Array.isArray(actionsSec.ovOverflowActions) ? actionsSec.ovOverflowActions : [];
        if (overflow.length) {
          const more = drEvidenceExtra("ov-dr-more-actions", "추가 이동 경로");
          const list = createEl("div", "ov-dr-actions");
          overflow.forEach((node) => list.appendChild(node));
          more.appendChild(list);
          extras.push(more);
        }

        let evidence = factsHost.querySelector(".drawer-tech-details");
        if (extras.length) {
          if (!evidence) {
            evidence = createEl("details", "drawer-tech-details");
            evidence.setAttribute("data-ov-created", "1");
            const sum = createEl("summary");
            sum.append(createEl("span", "", ""), createEl("span", "drawer-tech-hint", "펼쳐서 확인"));
            evidence.appendChild(sum);
          }
          evidence.setAttribute("data-drawer-block", "evidence");
          const sumLabel = evidence.querySelector("summary span");
          if (sumLabel) sumLabel.textContent = "추적 참조 · 추가 이동";
          extras.forEach((node) => evidence.appendChild(node));
        } else if (evidence && evidence.getAttribute("data-ov-created") === "1") {
          evidence.remove();
          evidence = null;
        } else if (evidence) {
          const sumLabel = evidence.querySelector("summary span");
          if (sumLabel) sumLabel.textContent = richRoot.ovKeepFooterJump ? "추적 정보" : "추적 참조 ID";
        }

        if (evidence) {
          if (evidence.parentNode !== factsHost) factsHost.appendChild(evidence);
          factsHost.insertBefore(richRoot, evidence);
        } else {
          factsHost.appendChild(richRoot);
        }
        if (window.fdaiCodeHighlight && typeof window.fdaiCodeHighlight.enhanceAll === "function") {
          window.fdaiCodeHighlight.enhanceAll(document.getElementById("fdaiDrawerPanel") || richRoot);
        }
      }
      // </ov-drawer-blocks>

      function extractRgFromArmPath(rawPath) {
        const m = String(rawPath || "").match(/\/resource-group\/([^/]+)/i) || String(rawPath || "").match(/\/resourceGroups\/([^/]+)/i);
        return m ? m[1] : "";
      }

