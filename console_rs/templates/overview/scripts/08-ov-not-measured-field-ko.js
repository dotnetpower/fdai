// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

      function ovNotMeasuredFieldKo(raw) {
        const key = String(raw || "").trim().toLowerCase();
        if (!key) return "";
        if (OV_NOT_MEASURED_KO[key]) return OV_NOT_MEASURED_KO[key];
        const clean = key.replace(/^missing_source:/, "");
        if (OV_NOT_MEASURED_KO[clean]) return OV_NOT_MEASURED_KO[clean];
        return clean.replace(/[._-]+/g, " ");
      }

      function showOvErrorCallout(title, badgeText, badgeTone, desc) {
        window.fdaiPageProblem(resolveActivePanelId(), desc || title, {
          label: badgeText,
          tone: badgeTone || "neutral",
        });
      }

      function hideOvErrorCallout() {
        window.fdaiPageProblem(resolveActivePanelId(), "");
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
          applyLivePanelEmptyState(panelId, window.FdaiParts.tx("받은 내용을 화면에 표시하지 못했습니다.", "The answer could not be shown."));
          showOvErrorCallout(
            "",
            window.FdaiParts.tx("불러오지 못함", "Not loaded"),
            "sec",
            window.FdaiParts.tx("받은 내용 일부를 화면에 표시하지 못했습니다. 다시 시도해 주세요.", "Part of the answer could not be shown. Please try again.")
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
          badge: badgeLabel || "안내",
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

      /** The connected state in one word. Its tooltip says where the data comes from and how old it is. */
      function setLiveBadge() {
        setBadgeWithDot(document.getElementById("ovLiveStateBadge"), "cs-badge tone-live", "실시간");
      }

      async function hydrateActivePanel(forcedPanelId, opts) {
        const forceFetch = Boolean(opts && opts.force);
        const silent = Boolean(opts && opts.silent);
        const fromPulse = Boolean(opts && opts.fromPulse);
        const banner = document.getElementById("ovLiveHydrationBanner");
        const badge = document.getElementById("ovLiveStateBadge");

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
        if (!silent) {
          setPanelBusy(true);
          if (panelId === "dashboard") {
            const wKo = ovPeriodLabelKo(activeDashWindow || "15m").replace(/^최근\s*/, "");
            setScatterGlLoading(true, `${wKo} 실시간 관측 데이터를 불러오는 중...`);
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
        }

        if (!res.ok || !res.data) {
          if (silent) return;
          lastHydratedUrl = "";
          lastHydratedAt = 0;
          const isTimeout = Boolean(res && (res.timedOut || res.status === 408));
          const errHeadline = window.FdaiParts.tx("불러오지 못했습니다", "Could not load this");
          const errDesc = window.fdaiTrouble(res);
          applyLivePanelEmptyState(panelId, errDesc);
          window.fdaiPageState(badge, "off");
          showOvErrorCallout(errHeadline, window.FdaiParts.tx("불러오지 못함", "Not loaded"), "sec", errDesc, "");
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
        if (panelId === "resources") stampPanelTs("ovResViewBadge", "갱신 ");
        else if (panelId === "llm-cost") stampPanelTs("ovLlmWindowText", " · 집계 ");
        const mState = env.measurement_status || env.measurement_state || "not-measured";
        const nextSig = (mState === "measured" || mState === "partial") ? computeOverviewDataSig(panelId, mState, env) : "";
        const unchangedSilent = Boolean((silent || fromPulse) && nextSig && lastPanelDataSig.get(panelId) === nextSig);
        if (mState === "measured") {
          hideOvErrorCallout();
          if (unchangedSilent) {
            syncStreamingContainers(!dashPulsePaused);
          } else if (applyLivePanelData(panelId, env, { fromPulse, silent })) {
            lastPanelDataSig.set(panelId, nextSig);
            setLiveBadge();
            setBottomTickerMessage(
              "실제 기록을 실시간으로 보여 줍니다. 모으지 못한 값은 비워 둡니다.",
              "연결됨",
              "cs-badge tone-live"
            );
            syncStreamingContainers(!dashPulsePaused);
            if (!silent && !fromPulse) triggerActivePanelLiveShimmer(panelId, true);
          }
        } else if (mState === "partial") {
          hideOvErrorCallout();
          if (unchangedSilent) {
            syncStreamingContainers(!dashPulsePaused);
          } else if (applyLivePanelData(panelId, env, { fromPulse, silent })) {
            lastPanelDataSig.set(panelId, nextSig);
            const missingKo = Array.isArray(env.not_measured_fields) && env.not_measured_fields.length
              ? env.not_measured_fields.map(ovNotMeasuredFieldKo).filter(Boolean).slice(0, 3).join(", ")
              : "";
            const missingNote = missingKo ? ` · 미수집 분리: ${missingKo}` : "";
            setBadgeWithDot(badge, "cs-badge tone-sre", "일부만 연결됨");
            const metaEl = document.getElementById("ovLivePulseMeta");
            if (metaEl && missingKo) {
              lastPulseMetaText = `부분 관측 (${ovHumanize.localClock(lastHydratedAt)})${missingNote}`;
              metaEl.textContent = lastPulseMetaText;
            }
            setBottomTickerMessage(
              `일부 수집기만 연결되었습니다${missingNote}. 모으지 못한 값은 합계에 넣지 않습니다.`,
              "일부 연결",
              "cs-badge tone-sre"
            );
            ovAuthBlocked = false;
            syncStreamingContainers(!dashPulsePaused);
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
          applyLivePanelEmptyState(panelId, window.fdaiTrouble({ status: 401 }));
          setBadgeWithDot(badge, "cs-badge tone-human", "로그인 필요");
          showOvErrorCallout(
            "",
            "로그인 필요",
            "human",
            window.fdaiTrouble({ status: 401 })
          );
          setBottomTickerMessage(
            window.fdaiTrouble({ status: 401 }),
            "로그인 필요",
            "cs-badge tone-human"
          );
        } else {
          applyLivePanelEmptyState(panelId, window.FdaiParts.tx("아직 모은 자료가 없습니다.", "Nothing has been collected yet."));
          window.fdaiPageState(badge, "off");
          showOvErrorCallout(
            "",
            window.FdaiParts.tx("아직 데이터 없음", "No data yet"),
            "neutral",
            window.FdaiParts.tx("아직 모은 자료가 없습니다. 연동 화면에서 수집 상태를 확인해 주세요.", "Nothing has been collected yet. Check the collection on the integrations screen.")
          );
          setBottomTickerMessage(
            window.FdaiParts.tx("아직 모은 자료가 없습니다.", "Nothing has been collected yet."),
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
          document.getElementById("ovResourceWorkbench"),
        ].forEach((el) => ovShimmer.markStreaming(el, on));
      }

      function triggerActivePanelLiveShimmer(panelId, isDataChange) {
        if (dashPulsePaused || document.hidden) return;
        /* R091: Respect reduced-motion and throttle shimmer to prevent distracting flicker on idle heartbeats */
        if (typeof ovScrollBehavior === "function" && ovScrollBehavior() === "auto") return;
        const now = Date.now();
        if (!isDataChange) {
          if (now - lastIdleBadgePulseAt < 20000) return;
          lastIdleBadgePulseAt = now;
          const activeSec = document.querySelector(`.panel-view[data-panel-id="${panelId || resolveActivePanelId()}"]`);
          const quietBadge = activeSec?.querySelector("[data-stream-badge], #ovResViewBadge");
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
          if (chartCard) (isDataChange ? ovShimmer.pulse(chartCard, 1150) : ovShimmer.border(chartCard, 1100));
          if (streamBadge) ovShimmer.pulse(streamBadge, 1100);
          if (ticker) ovShimmer.pulse(ticker, 1150);
          if (isDataChange) {
            cards.forEach((c) => ovShimmer.border(c, 1100));
          } else {
            cards.forEach((c) => c.dataset.ovTile === "resources" && ovShimmer.border(c, 1050));
          }
          const firstRow = sec.querySelector("#tbl-dashboard tbody tr:not(.empty-row)");
          if (firstRow && isDataChange) ovShimmer.bg(firstRow, 1100);
        } else if (activeId === "resources") {
          ovShimmer.border(document.getElementById("ovResStatStrip"), 1100);
          ovShimmer.pulse(document.getElementById("ovResViewBadge"), 1050);
          const firstChip = sec.querySelector(".ov-res-chip, .ov-hex-tile, #ovResListPane tbody tr");
          if (firstChip && isDataChange) ovShimmer.bg(firstChip, 1100);
        } else if (activeId === "operating-outcomes") {
          const firstRule = document.querySelector("#ovOutcomeRuleTbody tr:not(.empty-row)");
          if (firstRule && isDataChange) ovShimmer.bg(firstRule, 1100);
        } else if (activeId === "control-assurance" || activeId === "verticals" || activeId === "cost-governance") {
          const first = sec.querySelector("tbody tr:not(.empty-row), .fp-row");
          if (first && isDataChange) ovShimmer.bg(first, 1100);
        } else if (activeId === "llm-cost") {
          ovShimmer.border(sec.querySelector('section[data-ov-section="token-trend"]'), 1100);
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

        // Bounded memory. The first read alone holds up to 2,000 audit records plus the inventory changes.
        const nextPts = pts.concat(appended);
        if (nextPts.length > 4000) {
          nextPts.splice(0, nextPts.length - 4000);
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
        const isStale = !dashPulsePaused && refTs > 0 && ageSec >= 90;

        if (ovSseDisconnected) {
          nextText = "네트워크 또는 실시간 스트림 연결 끊김 · 자동 재연결 대기";
          setBadgeWithDot(stateBadge, "cs-badge tone-sre", "다시 연결 중");
        } else if (dashPulsePaused) {
          nextText = "실시간 관측 일시정지 (재개 시 즉시 동기화)";
          ovStaleWarnActive = false;
        } else if (isStale) {
          /* R079: Honest freshness warning when sync is stale >= 90s */
          const mins = Math.max(1, Math.floor(ageSec / 60));
          nextText = `${mins}분 동안 새 내용을 받지 못했습니다. 새로고침을 눌러 주세요.`;
          if (!ovStaleWarnActive) {
            ovStaleWarnActive = true;
            setBadgeWithDot(stateBadge, "cs-badge tone-sre", "갱신 지연");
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
            setBadgeWithDot(stateBadge, "cs-badge tone-sre", `관측 ${obsAgeMin}분 지연`);
          } else if (ovStaleWarnActive) {
            ovStaleWarnActive = false;
            setLiveBadge();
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
          stateBadge?.setAttribute("data-ut-tip", nextText);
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

        // Pulse figures cover the whole estate. With a scope selected, the resource and incident
        // cards keep the scoped values from the dashboard API.
        const scoped = Boolean(resState.sub && resState.sub !== "all");
        const sig = liveDashData?.signals;
        if (!scoped && typeof payload.azure_resources_total === "number") {
          const card = sec.querySelector('[data-ov-tile="resources"]');
          const valEl = card?.querySelector(".kpi-val");
          const nextTxt = payload.azure_resources_total.toLocaleString();
          if (valEl && valEl.textContent !== nextTxt) {
            valEl.textContent = nextTxt;
            ovShimmer.pulse(card, 1150);
          }
        }
        if (sig && !scoped && typeof payload.open_incidents === "number" && sig.active_incidents !== payload.open_incidents) {
          sig.active_incidents = payload.open_incidents;
          renderDashboardTodo(liveDashData);
        }
        if (typeof payload.hil_pending === "number") {
          if (sig && sig.hil_pending !== payload.hil_pending) {
            sig.hil_pending = payload.hil_pending;
            renderDashboardTodo(liveDashData);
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
            const verbKo = latestLin.mutation_kind === "delete" ? "삭제 감지" : "상태 확인";
            if (tText) {
              tText.textContent = `${subjShort} ${verbKo}`;
            }
            if (dWm > 0 && typeof ovTickerEngine !== "undefined" && ovTickerEngine && typeof ovTickerEngine.pushRealtimeEvent === "function") {
              ovTickerEngine.pushRealtimeEvent(
                { actorKo: "리소스 감지", title: `${subjShort} ${verbKo}` },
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
            // The same words as the point of this record in the chart above.
            evSum.title = OV_POINT_KIND[latestEv.action_kind]?.[1] || evSum.title;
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
        if (!payload || typeof payload !== "object") return;
        const key = `${payload.tick || ""}:${payload.audit_latest_seq || ""}:${payload.journal_watermark || ""}:${payload.delta_audit || ""}`;
        if (key === lastPulseKey) return;
        /* R092: Honest dropped-frame & reconnect recovery tracking */
        if (ovSseDisconnected) {
          ovSseDisconnected = false;
          setLiveBadge();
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

        const activePanel = resolveActivePanelId();
        // A changed resource is drawn at once by ovFollowResources. This is about the other records.
        const changed = Number(payload.delta_audit || 0) > 0 || (Number(payload.delta_watermark || 0) > 0 && !["dashboard", "resources"].includes(activePanel));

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
          if (activePanel === "resources") return;
          lastAutoRefreshAt = now;
          hydrateActivePanel(undefined, { force: true, silent: true, fromPulse: true });
        }
      }

      window.addEventListener("fdai:live-pulse", (ev) => {
        if (ev && ev.detail) handleLivePulse(ev.detail);
      });

      /** A state changed: draws the open screen again, also behind a detail panel or the chat, during a search
          and on a later page. It waits only while someone is typing or choosing on this screen. */
      async function ovFollowResources() {
        const panel = resolveActivePanelId();
        if (!["dashboard", "resources"].includes(panel)) return true;
        if (dashPulsePaused || inFlightHydrateUrl) return false;
        const at = document.activeElement;
        const editing = at && at.closest?.(".panel-view") && (at.tagName === "SELECT" || (at.tagName === "INPUT" && !(at.id === "ovResSearch" && at.value.trim() === String(resState.query || "").trim())));
        if (editing) return false;
        const chart = panel === "dashboard" && typeof ovScatterGl !== "undefined" && ovScatterGl?.getStats?.();
        dashKeepChart = Boolean(chart && (chart.userPinnedArchive || chart.zoom > 1.02));
        const before = lastHydratedAt;
        try { await hydrateActivePanel(panel, { force: true, silent: true, fromPulse: true }); } finally { dashKeepChart = false; }
        return lastHydratedAt > before;
      }
      document.addEventListener("DOMContentLoaded", () => window.FdaiFresh?.on(ovFollowResources));
      window.addEventListener("fdai:sse-status", (ev) => {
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
        ovSseDisconnected = true;
        syncStreamingContainers(false);
        renderLivePulseMeta();
      });
      window.addEventListener("online", () => {
        ovSseDisconnected = false;
        renderLivePulseMeta();
        hydrateActivePanel(undefined, { force: true });
      });
      const ovPulseMetaTimer = window.setInterval(() => {
        if (document.hidden) return;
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
            syncStreamingContainers(!dashPulsePaused);
            if (dashPulsePaused) {
              stopDashSlidingTimer();
              ovScatterGl.renderAll(true);
            } else {
              if (ovScatterGl.canSlide()) startDashSlidingTimer();
              if (liveDashData) renderLiveDashboardScatter(liveDashData);
            }
            const streamBadge = document.querySelector('.panel-view[data-panel-id="dashboard"] [data-stream-badge]');
            if (streamBadge) {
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
      ["#tbl-dashboard tbody"].forEach((sel) => {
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

      /* 9. Reads for the details of a dashboard item, kept for a short time */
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

      let lastDrawerTriggerEl = null;

      function extractRgFromArmPath(rawPath) {
        const m = String(rawPath || "").match(/\/resource-group\/([^/]+)/i) || String(rawPath || "").match(/\/resourceGroups\/([^/]+)/i);
        return m ? m[1] : "";
      }

