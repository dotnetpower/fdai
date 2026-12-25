      function ensurePanelLiveReset(panelId, reasonText) {
        if (!panelId || livePanelResetDone.has(panelId)) return;
        livePanelResetDone.add(panelId);
        applyLivePanelEmptyState(panelId, reasonText || "실시간 운영 기록 조회 중...");
      }

      function applyAllPanelsLiveReset(reasonText) {
        livePanelResetDone.clear();
        const activeId = resolveActivePanelId();
        ensurePanelLiveReset(activeId, reasonText);
      }

      function resolveActivePanelId() {
        const visible = document.querySelector(".panel-view[data-panel-id]:not([hidden])");
        if (visible) return visible.getAttribute("data-panel-id") || "dashboard";
        const pathMatch = (location.pathname || "").match(/^\/overview\/([a-z0-9-]+)/i);
        if (pathMatch) return pathMatch[1];
        return "dashboard";
      }

      function endpointForPanel(panelId) {
        const subQ = resState.sub && resState.sub !== "all" ? `&subscription=${encodeURIComponent(resState.sub)}` : "";
        switch (panelId) {
          case "dashboard":
            return `/api/v1/overview/dashboard?subscription=${encodeURIComponent(resState.sub)}&window=${encodeURIComponent(activeDashWindow)}`;
          case "resources": {
            const p = new URLSearchParams();
            p.set("subscription", resState.sub || "all");
            if (resState.rg && resState.rg !== "all") {
              p.set("rg", resState.rg);
            }
            p.set("resource_type", resState.type || "all");
            p.set("status", resState.status || "all");
            if (resState.env && resState.env !== "all") {
              p.set("env", resState.env);
            }
            p.set("lens", resState.lens || "resource");
            p.set("limit", String(liveResState.limit));
            p.set("offset", String(liveResState.offset));
            if (liveResState.sort) {
              p.set("sort", liveResState.sort.key);
              p.set("dir", liveResState.sort.dir);
            }
            if (resState.query && resState.query.trim()) {
              p.set("search", resState.query.trim());
            }
            return `/api/v1/overview/resources?${p.toString()}`;
          }
          case "operating-outcomes":
            return `/api/v1/overview/outcomes?period=${encodeURIComponent(outPeriod)}&metric=auto-resolution${subQ}`;
          case "control-assurance":
            return subQ ? `/api/v1/overview/control-assurance?subscription=${encodeURIComponent(resState.sub)}` : "/api/v1/overview/control-assurance";
          case "verticals":
            return `/api/v1/overview/verticals?period=${encodeURIComponent(outPeriod)}${subQ}`;
          case "cost-governance":
            return `/api/v1/overview/cost-governance?surface=${encodeURIComponent(activeCostSurface)}&budget=${encodeURIComponent(activeCostBudget)}${subQ}`;
          case "llm-cost":
            return `/api/v1/overview/llm-cost?range=${encodeURIComponent(activeLlmRange)}${subQ}`;
          default:
            return "/api/v1/overview/summary";
        }
      }

      /* R074: Timeout-guarded JSON fetcher (12s ceiling; zero infinite spinners) */
      async function fetchOverviewJson(url, externalSignal) {
        const timeoutMs = 12000;
        const localCtrl = typeof AbortController === "function" ? new AbortController() : null;
        let timedOut = false;
        let timerId = null;
        const onExternalAbort = () => { if (localCtrl) localCtrl.abort(); };
        if (externalSignal) {
          if (externalSignal.aborted) {
            return { ok: false, status: 0, aborted: true, timedOut: false, data: null };
          }
          externalSignal.addEventListener("abort", onExternalAbort, { once: true });
        }
        if (localCtrl) {
          timerId = window.setTimeout(() => {
            timedOut = true;
            localCtrl.abort();
          }, timeoutMs);
        }
        const sig = localCtrl ? localCtrl.signal : externalSignal;
        try {
          if (window.fdaiV1Live && typeof window.fdaiV1Live.fetchJson === "function") {
            const r = await window.fdaiV1Live.fetchJson(url, sig ? { signal: sig } : {});
            if (timedOut) return { ok: false, status: 408, timedOut: true, data: null };
            return r;
          }
          const resp = await fetch(url, Object.assign({ headers: { Accept: "application/json" } }, sig ? { signal: sig } : {}));
          if (!resp.ok) return { ok: false, status: resp.status, timedOut: false, data: null };
          return { ok: true, status: resp.status, timedOut: false, data: await resp.json() };
        } catch (_err) {
          return {
            ok: false,
            status: timedOut ? 408 : 0,
            aborted: Boolean(externalSignal && externalSignal.aborted),
            timedOut,
            data: null,
          };
        } finally {
          if (timerId) window.clearTimeout(timerId);
          if (externalSignal) externalSignal.removeEventListener("abort", onExternalAbort);
        }
      }

      let liveDashData = null;
      let activeDashChartMode = "scatter";

      let dashTimelineMode = "live";
      let dashTimelineUserChoice = null;
      let dashAxisScaleMode = "window";
      let dashSlidingTimer = null;
      const liveWatchTicks = [];

      function formatAxisTick(ms, spanMs) {
        if (!Number.isFinite(ms)) return "";
        const dt = new Date(ms);
        const pad = (n) => String(n).padStart(2, "0");
        if (spanMs >= 6 * 3600 * 1000) {
          return `${pad(dt.getMonth() + 1)}/${pad(dt.getDate())} ${pad(dt.getHours())}:${pad(dt.getMinutes())}`;
        }
        if (spanMs >= 10 * 60 * 1000) {
          return `${pad(dt.getHours())}:${pad(dt.getMinutes())}`;
        }
        if (spanMs >= 15 * 1000) {
          return `${pad(dt.getHours())}:${pad(dt.getMinutes())}:${pad(dt.getSeconds())}`;
        }
        const tenths = Math.floor(dt.getMilliseconds() / 100);
        return `${pad(dt.getHours())}:${pad(dt.getMinutes())}:${pad(dt.getSeconds())}.${tenths}`;
      }

      function setScatterGlLoading(on, labelText) {
        const overlay = document.getElementById("ovGlLoadingOverlay");
        const txt = document.getElementById("ovGlLoadingText");
        if (!overlay) return;
        if (labelText && txt) txt.textContent = labelText;
        overlay.hidden = !on;
      }

      function stopDashSlidingTimer() {
        if (dashSlidingTimer) {
          window.cancelAnimationFrame(dashSlidingTimer);
          dashSlidingTimer = null;
        }
      }

      function startDashSlidingTimer() {
        if (dashSlidingTimer || document.hidden || dashPulsePaused) return;
        if (typeof ovScatterGl === "undefined" || !ovScatterGl || typeof ovScatterGl.canSlide !== "function" || !ovScatterGl.canSlide()) {
          return;
        }
        const step = (ts) => {
          dashSlidingTimer = null;
          if (document.hidden || dashPulsePaused || !ovScatterGl.canSlide()) {
            return;
          }
          if (resolveActivePanelId() === "dashboard" && activeDashChartMode === "scatter") {
            ovScatterGl.tickLiveClock(ts);
          }
          dashSlidingTimer = window.requestAnimationFrame(step);
        };
        dashSlidingTimer = window.requestAnimationFrame(step);
      }
      window.addEventListener("beforeunload", stopDashSlidingTimer);

      function windowDurationMs(win) {
        if (win === "1m") return 60 * 1000;
        if (win === "1h") return 60 * 60 * 1000;
        if (win === "24h") return 24 * 60 * 60 * 1000;
        if (win === "7d") return 7 * 24 * 60 * 60 * 1000;
        if (win === "30d") return 30 * 24 * 60 * 60 * 1000;
        return 15 * 60 * 1000;
      }

      function approvalStatusLabelKo(raw) {
        const k = String(raw || "").trim().toLowerCase();
        if (k === "pending") return "승인 대기";
        if (k === "expired" || k === "timeout") return "승인 만료";
        if (k === "approved") return "승인 완료";
        if (k === "rejected" || k === "denied") return "승인 거부";
        return "";
      }

      function buildScatterEventView(pt, sKey) {
        const isViolation = ovIsViolationPoint(pt);
        const finding = isViolation ? ovFindingFromPoint(pt) : null;
        const ruleKo = pt.rule_id ? (opsRuleNameKo(pt.rule_id) || ovHumanize.ruleId(pt.rule_id)) : "";
        const remedyKo = pt.action_type ? ovHumanize.remediationAction(pt.action_type) : "";
        const actionKo = ovHumanize.action(pt.action_kind || "audit.record");
        const resTypeKo = pt.resource_type ? ovHumanize.resourceType(pt.resource_type) : "";
        const resName = String(pt.resource_name || "").trim();
        const actorClean = ovHumanize.actor(pt.actor || "").replace(/\s*\(([^)]+)\)/g, " · $1");
        const modeKo = ovHumanize.mode(pt.mode || "shadow").replace(/\s*\(([^)]+)\)/g, "");
        const sevKo = ovHumanize.severity(pt.severity || "info");
        const apprKo = approvalStatusLabelKo(pt.approval_status);
        const statusKo = apprKo || (isViolation ? "규칙 위반" : "") || (
          sKey === "human" ? "승인 요청"
            : sKey === "sec" ? "위험 관문"
              : sKey === "sre" ? "이상 주의"
                : "관측 완료"
        );
        const epochVal = typeof pt.recorded_epoch_ms === "number" ? pt.recorded_epoch_ms : pt.recorded_at;
        const clockKo = ovHumanize.localClock(epochVal);
        const timeFullKo = ovHumanize.timestamp(epochVal);

        let resDisplay = "대상 리소스 미지정";
        if (resName && resTypeKo && resName.toLowerCase() !== String(pt.resource_type || "").toLowerCase()) {
          resDisplay = `${resName} · ${resTypeKo}`;
        } else if (resName) {
          resDisplay = resName;
        } else if (resTypeKo) {
          resDisplay = resTypeKo;
        }

        let title = "";
        if (finding) {
          title = ovFindingTitleKo(finding);
        } else if (ruleKo && remedyKo) {
          title = `${ruleKo}: ${remedyKo} ${statusKo}`;
        } else if (ruleKo) {
          title = `${ruleKo}: ${statusKo}`;
        } else if (remedyKo) {
          title = `${resTypeKo || resName || "운영 리소스"}: ${remedyKo}`;
        } else {
          title = `${resTypeKo || resName || "운영 리소스"}: ${actionKo}`;
        }

        const causeLine = (isViolation && opsReasonKo(pt.reason)) || ruleKo || pt.reason || actionKo;
        const actionLine = remedyKo || actionKo;
        const headerBadge = isViolation ? `${sevKo} · ${statusKo}` : `${statusKo} · ${sevKo}`;
        const tipHeaderVal = `${headerBadge} · ${clockKo}`;
        // Concise 1-line summary (structured KV rows come automatically from data-drawer-facts without duplication)
        const tipBody = `${actorClean} · ${modeKo} 모드에서 기록됨`;
        const drawerBody = finding ? ovFindingLeadKo(finding) : `${actorClean}가 ${resDisplay} 대상으로 '${causeLine}' 사유에 따라 '${actionLine}' 작업을 '${statusKo}' 상태로 기록했습니다. 현재 실행 모드는 ${modeKo}입니다.`;
        const tipStr = `${clockKo} · ${headerBadge} · ${title}`;

        return {
          title,
          headerBadge,
          tipHeaderVal,
          tipBody,
          drawerBody,
          tipStr,
          resDisplay,
          causeLine,
          actionLine,
          statusKo,
          sevKo,
          actorClean,
          modeKo,
          clockKo,
          timeFullKo,
        };
      }

      function ensureTimelineModeControl() {
        const bar = document.getElementById("ovTimelineModeBar");
        if (bar) bar.hidden = true;
      }

      /* WebGL 1/2 Post-it Layered Particle Telemetry Flow Renderer (with 2D fallback + Smart Magnetic Ctrl+Scroll Zoom/Pan + Minimap) */
      const ovScatterGl = (() => {
        const STAGE_H = 332;
        const PAD_LEFT = 50;
        const PAD_TOP = 28;
        const PAD_BOTTOM = 50;
        const PAD_RIGHT = 10;
        const MAX_ZOOM = 200;
        const MAX_GL_POINTS = 2048;
        const FLOATS_PER_VERT = 11; // x, y, u, v, r, g, b, a, shape, tilt, state
        const FRESH_SETTLE_MS = 1200;
        const SHAPE_MAP = { auto: 0, sre: 1, sec: 2, human: 3 };
        const SIZE_MAP = { auto: 6.4, sre: 7.4, sec: 7.6, human: 7.8 };
        const TONE_MAP = { auto: "auto", sre: "sre", sec: "sec", human: "human" };

        const st = {
          initialized: false,
          gl: null,
          program: null,
          buf: null,
          vertBuf: new Float32Array(MAX_GL_POINTS * 6 * FLOATS_PER_VERT),
          contextListenersBound: false,
          hudCleared: true,
          attrs: {},
          uniforms: {},
          width: 820,
          height: STAGE_H,
          dpr: 1,
          zoom: 1,
          viewStartMs: Date.now() - 15 * 60 * 1000,
          viewEndMs: Date.now(),
          baseStartMs: Date.now() - 15 * 60 * 1000,
          baseEndMs: Date.now(),
          isLiveSliding: true,
          isSampleMode: false,
          userPinnedArchive: false,
          archiveAnchorMs: null,
          archiveRecordCount: 0,
          followNow: true,
          serverClockOffsetMs: 0,
          clockBaseEpochMs: Date.now(),
          clockBasePerfMs: performance.now(),
          lastPerfTs: 0,
          sampleSimNowMs: Date.now(),
          winMs: 15 * 60 * 1000,
          winLabel: "15m",
          dbPoints: [],
          pulsePoints: [],
          points: [],
          pointsVer: 0,
          staggerKey: "",
          screenPts: [],
          forecastPts: [],
          freshRipples: new Map(),
          lastGridTickMs: 0,
          lastMinimapTickMs: 0,
          emptyReason: "",
          hoveredIdx: -1,
          selectedId: "",
          hoverX: null,
          hoverY: null,
          dragging: false,
          dragStartX: 0,
          dragOrigStart: 0,
          dragOrigEnd: 0,
          dragMoved: false,
          wheelHintTimer: null,
          palette: null,
          gridDirty: true,
        };

        function parseCssColor(cssVal, fallback) {
          const raw = String(cssVal || "").trim() || fallback;
          const mHex = raw.match(/^#([0-9a-f]{6}|[0-9a-f]{3})$/i);
          if (mHex) {
            let h = mHex[1];
            if (h.length === 3) h = h[0] + h[0] + h[1] + h[1] + h[2] + h[2];
            return [
              parseInt(h.slice(0, 2), 16) / 255,
              parseInt(h.slice(2, 4), 16) / 255,
              parseInt(h.slice(4, 6), 16) / 255,
              1,
            ];
          }
          const mRgb = raw.match(/rgba?\(\s*([\d.]+)\s*,\s*([\d.]+)\s*,\s*([\d.]+)(?:\s*,\s*([\d.]+))?\s*\)/i);
          if (mRgb) {
            return [
              Number(mRgb[1]) / 255,
              Number(mRgb[2]) / 255,
              Number(mRgb[3]) / 255,
              mRgb[4] != null ? Number(mRgb[4]) : 1,
            ];
          }
          return [0.35, 0.55, 0.52, 1];
        }

        function refreshPalette() {
          const cs = window.getComputedStyle(document.documentElement);
          const get = (v, fb) => (cs.getPropertyValue(v) || "").trim() || fb;
          const isDark = document.documentElement.getAttribute("data-theme") === "dark";
          st.palette = {
            isDark,
            cardStr: get("--cs-card", isDark ? "#131922" : "#ffffff"),
            hairlineStr: get("--cs-hairline", isDark ? "#283241" : "#dde3ea"),
            hairlineSoftStr: get("--cs-hairline-soft", isDark ? "#1f2733" : "#edf1f5"),
            textStr: get("--cs-text", isDark ? "#e6edf5" : "#111827"),
            textSoftStr: get("--cs-text-soft", isDark ? "#94a3b8" : "#64748b"),
            liveStr: get("--sig-live", "#0f766e"),
            liveTextStr: get("--sig-live-text", "#0f766e"),
            seriesStr: {
              auto: get("--sig-auto", "#5a9a92"),
              sre: get("--sig-sre", "#c86d18"),
              sec: get("--sig-sec", "#a63446"),
              human: get("--sig-human", "#6d28d9"),
            },
            seriesRgba: {
              auto: parseCssColor(get("--sig-auto", "#5a9a92"), "#5a9a92"),
              sre: parseCssColor(get("--sig-sre", "#c86d18"), "#c86d18"),
              sec: parseCssColor(get("--sig-sec", "#a63446"), "#a63446"),
              human: parseCssColor(get("--sig-human", "#6d28d9"), "#6d28d9"),
            },
            kindStr: {
              live_pulse: isDark ? "#78a9a4" : "#77a8a2",
              rg_upsert: isDark ? "#38bdf8" : "#0284c7",
              res_compute: isDark ? "#34d399" : "#10b981",
              res_network: isDark ? "#2dd4bf" : "#0d9488",
              res_identity: isDark ? "#818cf8" : "#4f46e5",
              res_other: isDark ? "#4eb8ad" : "#149184",
              res_delete: isDark ? "#fb7185" : "#dc5a47",
              sre_forecast: isDark ? "#f5b841" : "#d98816",
              sre_anomaly: isDark ? "#f08c2e" : "#c85a11",
              sec_block: isDark ? "#f43f5e" : "#b91c3a",
              sec_observe: isDark ? "#e26d80" : "#a63446",
              human_pending: isDark ? "#a78bfa" : "#6d28d9",
              human_expired: isDark ? "#9ca3c9" : "#7c6fa6",
            },
            kindRgba: {
              live_pulse: parseCssColor(isDark ? "#78a9a4" : "#77a8a2", "#77a8a2"),
              rg_upsert: parseCssColor(isDark ? "#38bdf8" : "#0284c7", "#0284c7"),
              res_compute: parseCssColor(isDark ? "#34d399" : "#10b981", "#10b981"),
              res_network: parseCssColor(isDark ? "#2dd4bf" : "#0d9488", "#0d9488"),
              res_identity: parseCssColor(isDark ? "#818cf8" : "#4f46e5", "#4f46e5"),
              res_other: parseCssColor(isDark ? "#4eb8ad" : "#149184", "#149184"),
              res_delete: parseCssColor(isDark ? "#fb7185" : "#dc5a47", "#dc5a47"),
              sre_forecast: parseCssColor(isDark ? "#f5b841" : "#d98816", "#d98816"),
              sre_anomaly: parseCssColor(isDark ? "#f08c2e" : "#c85a11", "#c85a11"),
              sec_block: parseCssColor(isDark ? "#f43f5e" : "#b91c3a", "#b91c3a"),
              sec_observe: parseCssColor(isDark ? "#e26d80" : "#a63446", "#a63446"),
              human_pending: parseCssColor(isDark ? "#a78bfa" : "#6d28d9", "#6d28d9"),
              human_expired: parseCssColor(isDark ? "#9ca3c9" : "#7c6fa6", "#7c6fa6"),
            },
            rimRgba: parseCssColor(get("--cs-card", isDark ? "#131922" : "#ffffff"), "#ffffff"),
            focusRgba: parseCssColor(get("--cs-text", isDark ? "#e6edf5" : "#111827"), "#111827"),
          };
          st.gridDirty = true;
        }

        function resolvePointVisual(pt, pal) {
          const raw = (pt && pt.raw) || {};
          const sKey = (pt && pt.sKey) || "auto";
          const kind = String(raw.action_kind || "").toLowerCase();
          const rtype = String(raw.resource_type || "").toLowerCase();
          const srcTbl = String(raw.source_table || "").toLowerCase();
          const refPath = String(raw.resource_ref || raw.deep_link_item || "").toLowerCase();

          // 1. Real-time SSE heartbeat pulse (quiet small dot so actual resource/risk notes stand out)
          if (pt.isLivePulse || srcTbl === "live_sse_pulse" || kind === "sse.live_pulse") {
            return {
              shape: 0,
              r: 4.5,
              rgba: pal.kindRgba.live_pulse,
              cssStr: pal.kindStr.live_pulse,
              tiltScale: 0,
              kindLabel: "실시간 관제 핑 (●)",
            };
          }

          // 2. Azure inventory deletions (coral horizontal capsule post-it)
          if (kind === "inventory.delete") {
            return {
              shape: 5,
              r: 7.0,
              rgba: pal.kindRgba.res_delete,
              cssStr: pal.kindStr.res_delete,
              tiltScale: 0.75,
              kindLabel: "Azure 리소스 삭제 감지 (▬)",
            };
          }

          // 3. Azure inventory upserts/observations differentiated by resource domain & shape
          if (srcTbl === "inventory_observation_journal" || kind.startsWith("inventory.")) {
            const isRg = rtype === "resource-group"
              || rtype === "subscription"
              || rtype.includes("resourcegroups")
              || (refPath.includes("/resource-group/") && !refPath.includes("/providers/"));
            if (isRg) {
              return {
                shape: 6,
                r: 7.3,
                rgba: pal.kindRgba.rg_upsert,
                cssStr: pal.kindStr.rg_upsert,
                tiltScale: 1.0,
                kindLabel: "Azure 리소스 그룹 관측 (❏)",
              };
            }
            if (
              rtype.startsWith("compute.")
              || rtype.startsWith("kubernetes")
              || rtype.includes("container")
              || rtype.includes("virtualmachine")
              || rtype.startsWith("microsoft.compute/")
              || rtype.startsWith("microsoft.app/")
              || rtype.startsWith("microsoft.web/")
            ) {
              return {
                shape: 4,
                r: 6.9,
                rgba: pal.kindRgba.res_compute,
                cssStr: pal.kindStr.res_compute,
                tiltScale: 0.85,
                kindLabel: "컴퓨트 · 컨테이너 관측 (⬡)",
              };
            }
            if (
              rtype.startsWith("network.")
              || rtype.startsWith("microsoft.network/")
              || rtype === "disk"
              || rtype.includes("storage")
              || rtype.includes("sql")
              || rtype.includes("postgres")
              || rtype.includes("dbfor")
            ) {
              return {
                shape: 4,
                r: 6.7,
                rgba: pal.kindRgba.res_network,
                cssStr: pal.kindStr.res_network,
                tiltScale: 0.85,
                kindLabel: "네트워크 · 스토리지 관측 (⬡)",
              };
            }
            if (
              rtype.startsWith("authorization.")
              || rtype.startsWith("governance.")
              || rtype.startsWith("microsoft.authorization/")
              || rtype.includes("identity")
              || rtype.includes("secret")
              || rtype.includes("vault")
            ) {
              return {
                shape: 4,
                r: 6.7,
                rgba: pal.kindRgba.res_identity,
                cssStr: pal.kindStr.res_identity,
                tiltScale: 0.85,
                kindLabel: "권한 · 보안 · 거버넌스 관측 (⬡)",
              };
            }
            return {
              shape: 4,
              r: 6.7,
              rgba: pal.kindRgba.res_other,
              cssStr: pal.kindStr.res_other,
              tiltScale: 0.85,
              kindLabel: rtype.startsWith("observability.")
                ? "관측 · 메트릭 · 로그 갱신 (⬡)"
                : "Azure 리소스 상태 갱신 (⬡)",
            };
          }

          // 4. SRE anomaly vs forecast/RCA (triangle with warm-gold vs deep-amber tint)
          if (sKey === "sre") {
            const isForecast = kind.includes("rca") || kind.includes("forecast") || kind.includes("predict");
            return {
              shape: 1,
              r: 7.5,
              rgba: isForecast ? pal.kindRgba.sre_forecast : pal.kindRgba.sre_anomaly,
              cssStr: isForecast ? pal.kindStr.sre_forecast : pal.kindStr.sre_anomaly,
              tiltScale: 1.0,
              kindLabel: isForecast ? "SRE 원인 분석 · 예측 (▲)" : "SRE 이상 감지 (▲)",
            };
          }

          // 5. Security finding vs hard policy block/escape (diamond with crimson vs rose tint)
          if (sKey === "sec") {
            const isBlock = kind.includes("escape") || kind.includes("policy_violation") || kind.includes("deny") || kind.includes("block");
            return {
              shape: 2,
              r: 7.7,
              rgba: isBlock ? pal.kindRgba.sec_block : pal.kindRgba.sec_observe,
              cssStr: isBlock ? pal.kindStr.sec_block : pal.kindStr.sec_observe,
              tiltScale: 1.0,
              kindLabel: isBlock ? "보안 정책 차단 · 위반 (◆)" : "잠재 보안 취약점 (◆)",
            };
          }

          // 6. Human approval pending vs timeout/expired (rounded square post-it)
          if (sKey === "human") {
            const isExpired = kind.includes("timeout") || String(raw.approval_status || "").toLowerCase() === "expired";
            return {
              shape: 3,
              r: 7.8,
              rgba: isExpired ? pal.kindRgba.human_expired : pal.kindRgba.human_pending,
              cssStr: isExpired ? pal.kindStr.human_expired : pal.kindStr.human_pending,
              tiltScale: 1.0,
              kindLabel: isExpired ? "사람 승인 만료 (■)" : "사람 승인 · 확인 필요 (■)",
            };
          }

          // 7. Default automated control-loop audit event (circle)
          return {
            shape: 0,
            r: SIZE_MAP.auto,
            rgba: pal.seriesRgba.auto,
            cssStr: pal.seriesStr.auto,
            tiltScale: 0,
            kindLabel: "자율 제어 · 자동 처리 (●)",
          };
        }

        function initWebGL(canvas) {
          const gl = canvas.getContext("webgl2", { alpha: true, antialias: true, premultipliedAlpha: true })
            || canvas.getContext("webgl", { alpha: true, antialias: true, premultipliedAlpha: true });
          if (!gl) return null;

          const vsSrc = `
            attribute vec2 aPos;
            attribute vec2 aUv;
            attribute vec4 aColor;
            attribute float aShape;
            attribute float aTilt;
            attribute float aState;
            uniform vec2 uRes;
            varying vec2 vUv;
            varying vec4 vColor;
            varying float vShape;
            varying vec2 vCS;
            varying float vState;
            void main() {
              vec2 zeroToOne = aPos / uRes;
              vec2 clip = zeroToOne * 2.0 - 1.0;
              gl_Position = vec4(clip.x, -clip.y, 0.0, 1.0);
              vUv = aUv;
              vColor = aColor;
              vShape = aShape;
              vCS = vec2(cos(aTilt), sin(aTilt));
              vState = aState;
            }
          `;

          // Pure shadow-layered post-it SDF shader: zero outer rim/ring, 2-tier physical contact + ambient drop shadow, precomputed rotation
          const fsSrc = `
            precision mediump float;
            varying vec2 vUv;
            varying vec4 vColor;
            varying float vShape;
            varying vec2 vCS;
            varying float vState;
            uniform float uShadowAlpha;

            vec2 rotCS(vec2 p, vec2 cs) {
              return vec2(cs.x * p.x - cs.y * p.y, cs.y * p.x + cs.x * p.y);
            }

            float sdCircle(vec2 p, float r) {
              return length(p) - r;
            }

            float sdBox(vec2 p, vec2 b, float r) {
              vec2 q = abs(p) - b + vec2(r);
              return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r;
            }

            float sdDiamond(vec2 p, float r) {
              vec2 rp = vec2((p.x - p.y) * 0.70710678, (p.x + p.y) * 0.70710678);
              return sdBox(rp, vec2(r * 0.76), r * 0.16);
            }

            float sdTriangle(vec2 p, float r) {
              const float k = 1.7320508;
              vec2 q = vec2(abs(p.x), -p.y + r * 0.14);
              q.x -= r * 0.92;
              q.y += r * 0.92 / k;
              if (q.x + k * q.y > 0.0) q = vec2(q.x - k * q.y, -k * q.x - q.y) * 0.5;
              q.x -= clamp(q.x, -2.0 * r * 0.92, 0.0);
              return -length(q) * sign(q.y) - r * 0.12;
            }

            // Rounded hexagon post-it (Azure resource upsert/update; zero trig)
            float sdHexagon(vec2 p, float r) {
              const vec3 k = vec3(-0.866025404, 0.5, 0.577350269);
              float hr = r * 0.80;
              vec2 q = abs(p);
              q -= 2.0 * min(dot(k.xy, q), 0.0) * k.xy;
              q -= vec2(clamp(q.x, -k.z * hr, k.z * hr), hr);
              return length(q) * sign(q.y) - r * 0.13;
            }

            // Horizontal rounded capsule post-it (Azure resource deletion; zero trig)
            float sdPill(vec2 p, float r) {
              return sdBox(p, vec2(r * 1.04, r * 0.62), r * 0.44);
            }

            // Chamfered top-right sticky-note folder card (Azure resource group; zero trig)
            float sdStickyNote(vec2 p, float r) {
              float box = sdBox(p, vec2(r * 0.92, r * 0.80), r * 0.16);
              float cut = (p.x - p.y - r * 1.18) * 0.70710678;
              return max(box, cut);
            }

            float evalShape(vec2 p, float shapeId, float r) {
              if (shapeId < 0.5) return sdCircle(p, r);
              if (shapeId < 1.5) return sdTriangle(p, r);
              if (shapeId < 2.5) return sdDiamond(p, r);
              if (shapeId < 3.5) return sdBox(p, vec2(r * 0.86), r * 0.22);
              if (shapeId < 4.5) return sdHexagon(p, r);
              if (shapeId < 5.5) return sdPill(p, r);
              return sdStickyNote(p, r);
            }

            void main() {
              // vState: 0.0 = settled post-it, 0.05..0.55 = newly arriving settle lift, 1.0 = hover, 2.0 = selected
              float lift = clamp(vState * 0.55, 0.0, 1.0);
              float isElevated = step(0.6, vState);
              float baseR = mix(0.41, 0.45, isElevated);

              // Lift note slightly toward top-left while shadows cast deeper to bottom-right
              vec2 bodyShift = vec2(-0.042, -0.052) * lift;
              vec2 contactShift = vec2(0.030, 0.046) + vec2(0.018, 0.026) * lift;
              vec2 ambientShift = vec2(0.115, 0.165) + vec2(0.075, 0.105) * lift;

              vec2 pBody = rotCS(vUv - bodyShift, vCS);
              vec2 pContact = rotCS(vUv - contactShift, vCS);
              vec2 pAmbient = rotCS(vUv - ambientShift, vCS);

              float dBody = evalShape(pBody, vShape, baseR);
              float dContact = evalShape(pContact, vShape, baseR * 0.99);
              float dAmbient = evalShape(pAmbient, vShape, baseR * (1.03 + 0.04 * lift));

              // Tier 1: Tight contact shadow right beneath overlapping paper edge (separates stacked notes naturally without any outline)
              float contactA = exp(-max(dContact, 0.0) * mix(16.0, 11.5, lift))
                * smoothstep(0.22, -0.04, dContact)
                * (uShadowAlpha * mix(0.95, 0.72, lift));

              // Tier 2: Soft diffused ambient drop shadow for 3D sticky-note elevation
              float ambientA = exp(-max(dAmbient, 0.0) * mix(7.6, 5.4, lift))
                * smoothstep(0.54, -0.05, dAmbient)
                * (uShadowAlpha * mix(0.92, 1.38, lift));

              float shadowA = clamp(contactA + ambientA * (1.0 - contactA * 0.55), 0.0, 0.88);
              float fillMask = smoothstep(0.024, -0.022, dBody);

              // Top-left paper light & bottom-right subtle corner curl shading (pure surface depth, no outer outline)
              float paperGrad = clamp((-pBody.x * 0.42 - pBody.y * 0.58) * 0.24, -0.10, 0.13);
              float edgeBevel = smoothstep(-0.09, -0.01, dBody) * (-0.045 + 0.09 * clamp(-pBody.x - pBody.y, 0.0, 1.0));
              float liftGlow = 0.055 * lift;
              vec3 litCol = clamp(vColor.rgb + vec3(paperGrad + edgeBevel + liftGlow), 0.0, 1.0);

              // Premultiplied alpha composite: deep cool shadow -> lifted post-it paper body
              vec4 outCol = vec4(0.03 * shadowA, 0.05 * shadowA, 0.11 * shadowA, shadowA);
              vec4 bodyLayer = vec4(litCol * fillMask, fillMask);
              outCol = bodyLayer + outCol * (1.0 - bodyLayer.a);
              outCol *= vColor.a;
              if (outCol.a < 0.004) discard;
              gl_FragColor = outCol;
            }
          `;

          const compile = (type, src) => {
            const sh = gl.createShader(type);
            gl.shaderSource(sh, src);
            gl.compileShader(sh);
            if (!gl.getShaderParameter(sh, gl.COMPILE_STATUS)) {
              gl.deleteShader(sh);
              return null;
            }
            return sh;
          };
          const vs = compile(gl.VERTEX_SHADER, vsSrc);
          const fs = compile(gl.FRAGMENT_SHADER, fsSrc);
          if (!vs || !fs) return null;
          const prog = gl.createProgram();
          gl.attachShader(prog, vs);
          gl.attachShader(prog, fs);
          gl.linkProgram(prog);
          if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) {
            gl.deleteProgram(prog);
            return null;
          }
          st.program = prog;
          st.buf = gl.createBuffer();
          // Pre-allocate fixed-capacity GPU VBO once; subsequent frames use zero-alloc bufferSubData.
          gl.bindBuffer(gl.ARRAY_BUFFER, st.buf);
          gl.bufferData(gl.ARRAY_BUFFER, st.vertBuf.byteLength, gl.DYNAMIC_DRAW);
          if (!st.contextListenersBound) {
            st.contextListenersBound = true;
            canvas.addEventListener("webglcontextlost", (ev) => {
              ev.preventDefault();
              st.gl = null;
              st.program = null;
              st.buf = null;
            }, false);
            canvas.addEventListener("webglcontextrestored", () => {
              st.gl = initWebGL(canvas);
              renderAll(true);
            }, false);
          }
          st.attrs = {
            aPos: gl.getAttribLocation(prog, "aPos"),
            aUv: gl.getAttribLocation(prog, "aUv"),
            aColor: gl.getAttribLocation(prog, "aColor"),
            aShape: gl.getAttribLocation(prog, "aShape"),
            aTilt: gl.getAttribLocation(prog, "aTilt"),
            aState: gl.getAttribLocation(prog, "aState"),
          };
          st.uniforms = {
            uRes: gl.getUniformLocation(prog, "uRes"),
            uShadowAlpha: gl.getUniformLocation(prog, "uShadowAlpha"),
          };
          gl.enable(gl.BLEND);
          gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
          return gl;
        }

        function getPlotGeom() {
          const w = st.width;
          const h = st.height;
          const xLeft = PAD_LEFT;
          const xRight = w - PAD_RIGHT;
          // Narrow the +5m forecast lane while no forecast model is connected.
          const divFrac = st.forecastPts && st.forecastPts.length ? 0.79 : 0.86;
          const xDiv = Math.round(xLeft + (xRight - xLeft) * divFrac);
          const yTop = PAD_TOP;
          const yBot = h - PAD_BOTTOM;
          const bandStep = (yBot - yTop) / 4;
          const bandY = [
            yBot - 10,
            yBot - bandStep,
            yBot - bandStep * 2,
            yBot - bandStep * 3,
            yTop + 8,
          ];
          return { w, h, xLeft, xDiv, xRight, yTop, yBot, bandY };
        }

        function activeSeriesSet() {
          const set = new Set();
          document.querySelectorAll('.panel-view[data-panel-id="dashboard"] [data-series-toggle]').forEach((btn) => {
            if (btn.getAttribute("aria-pressed") !== "false") {
              set.add(btn.getAttribute("data-series-toggle"));
            }
          });
          return set.size ? set : new Set(["auto", "sre", "sec", "human"]);
        }

        function resizeCanvases() {
          const stage = document.getElementById("ovScatterGlStage");
          if (!stage) return false;
          const rect = stage.getBoundingClientRect();
          const w = Math.max(320, Math.round(rect.width || 820));
          const h = Math.max(240, Math.round(rect.height || STAGE_H));
          const dpr = Math.min(2, window.devicePixelRatio || 1);
          const changed = w !== st.width || h !== st.height || dpr !== st.dpr;
          st.width = w;
          st.height = h;
          st.dpr = dpr;
          ["ovScatterGridCanvas", "ovScatterWebglCanvas", "ovScatterHudCanvas"].forEach((id) => {
            const c = document.getElementById(id);
            if (!c) return;
            const pw = Math.round(w * dpr);
            const ph = Math.round(h * dpr);
            if (c.width !== pw || c.height !== ph) {
              c.width = pw;
              c.height = ph;
            }
          });
          const mm = document.getElementById("ovScatterMinimapCanvas");
          if (mm) {
            const mw = Math.round(w * dpr);
            const mh = Math.round(14 * dpr);
            if (mm.width !== mw || mm.height !== mh) {
              mm.width = mw;
              mm.height = mh;
            }
          }
          if (changed) st.gridDirty = true;
          return changed;
        }

        function updateZoomChrome() {
          const badge = document.getElementById("ovGlZoomBadge");
          const resetBtn = document.getElementById("ovGlZoomReset");
          const glCanvas = document.getElementById("ovScatterWebglCanvas");
          if (badge) {
            badge.textContent = st.zoom >= 10 ? `${Math.round(st.zoom)}×` : `${st.zoom.toFixed(1)}×`;
          }
          // Keep the button's space: "+" must not move under the pointer after the first click.
          if (resetBtn) resetBtn.style.visibility = st.zoom <= 1.02 ? "hidden" : "visible";
          if (glCanvas) {
            glCanvas.classList.toggle("is-zoomed", st.zoom > 1.02);
            glCanvas.classList.toggle("is-panning", st.dragging);
          }
        }

        function formatClockHms(ms) {
          if (!Number.isFinite(ms)) return "--:--:--";
          const d = new Date(ms);
          const pad = (n) => String(n).padStart(2, "0");
          return `${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
        }

        function pickNiceTickStepMs(spanMs, plotW) {
          const targetTicks = Math.max(3, Math.min(7, Math.floor(plotW / 120)));
          const rawStep = spanMs / targetTicks;
          const steps = [
            200, 500,
            1000, 2000, 5000, 10000, 15000, 30000,
            60000, 120000, 180000, 300000, 600000, 900000, 1800000,
            3600000, 7200000, 14400000, 21600000, 43200000, 86400000,
          ];
          for (let i = 0; i < steps.length; i += 1) {
            if (steps[i] >= rawStep) return steps[i];
          }
          return 86400000;
        }

        function drawGridLayer(perfNow) {
          const canvas = document.getElementById("ovScatterGridCanvas");
          if (!canvas) return;
          const ctx = canvas.getContext("2d");
          if (!ctx) return;
          if (!st.palette) refreshPalette();
          const pal = st.palette;
          const g = getPlotGeom();
          const plotW = Math.max(1, g.xDiv - g.xLeft);

          ctx.save();
          ctx.scale(st.dpr, st.dpr);
          ctx.clearRect(0, 0, g.w, g.h);

          // Future (+5m) diagonal hatch region
          ctx.save();
          ctx.beginPath();
          ctx.rect(g.xDiv, g.yTop, g.xRight - g.xDiv, g.yBot - g.yTop);
          ctx.clip();
          ctx.strokeStyle = pal.liveStr;
          ctx.globalAlpha = 0.12;
          ctx.lineWidth = 1.2;
          for (let x = g.xDiv - (g.yBot - g.yTop); x < g.xRight + 24; x += 10) {
            ctx.beginPath();
            ctx.moveTo(x, g.yBot);
            ctx.lineTo(x + (g.yBot - g.yTop), g.yTop);
            ctx.stroke();
          }
          ctx.restore();

          const ovCanvasTr = (ko, en) => (
            window.fdaiV1I18n && typeof window.fdaiV1I18n.t === "function"
              ? window.fdaiV1I18n.t(ko, en)
              : ko
          );

          // Horizontal severity lanes
          const labels = [
            ovCanvasTr("관측", "Observed"),
            ovCanvasTr("낮음", "Low"),
            ovCanvasTr("보통", "Medium"),
            ovCanvasTr("높음", "High"),
            ovCanvasTr("긴급", "Critical"),
          ];
          const laneYs = [g.yBot, g.yBot - (g.yBot - g.yTop) * 0.25, g.yBot - (g.yBot - g.yTop) * 0.5, g.yBot - (g.yBot - g.yTop) * 0.75, g.yTop];
          ctx.font = '12px "Pretendard", -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif';
          ctx.textBaseline = "middle";
          laneYs.forEach((y, i) => {
            ctx.save();
            ctx.strokeStyle = i === 0 ? pal.hairlineStr : pal.hairlineSoftStr;
            ctx.lineWidth = 1;
            if (i > 0) ctx.setLineDash([3, 3]);
            ctx.beginPath();
            ctx.moveTo(g.xLeft, Math.round(y) + 0.5);
            ctx.lineTo(g.xRight, Math.round(y) + 0.5);
            ctx.stroke();
            ctx.restore();

            ctx.fillStyle = pal.textSoftStr;
            ctx.textAlign = "right";
            ctx.fillText(labels[i], g.xLeft - 8, y, g.xLeft - 10);
          });

          // Time-anchored sliding vertical gridlines & KST labels (glides smoothly left with particles at 60fps)
          const spanMs = Math.max(500, st.viewEndMs - st.viewStartMs);
          const stepMs = pickNiceTickStepMs(spanMs, plotW);
          const halfStepMs = stepMs / 2;
          const tickY = g.yBot + 20;
          const firstTick = Math.ceil(st.viewStartMs / stepMs) * stepMs;
          const rightLabelReserve = (st.isLiveSliding && st.followNow) ? 104 : 132;

          ctx.save();
          ctx.beginPath();
          ctx.rect(g.xLeft, g.yTop, plotW, g.h - g.yTop);
          ctx.clip();
          ctx.font = '12px "Pretendard", -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif';
          ctx.textBaseline = "middle";
          ctx.textAlign = "center";

          // Subtle half-step sub-gridlines to keep continuous leftward 60fps motion visibly legible
          if (halfStepMs >= 500) {
            const firstHalf = Math.ceil(st.viewStartMs / halfStepMs) * halfStepMs;
            for (let tMs = firstHalf; tMs < st.viewEndMs; tMs += halfStepMs) {
              if (Math.abs((tMs % stepMs)) < 1) continue;
              const tx = g.xLeft + ((tMs - st.viewStartMs) / spanMs) * plotW;
              if (tx < g.xLeft - 1 || tx > g.xDiv - 2) continue;
              const leftAlpha = Math.max(0, Math.min(1, (tx - g.xLeft) / 28));
              const rightLineAlpha = Math.max(0, Math.min(1, (g.xDiv - tx) / 14));
              ctx.save();
              ctx.strokeStyle = pal.hairlineSoftStr;
              ctx.globalAlpha = 0.42 * leftAlpha * rightLineAlpha;
              ctx.lineWidth = 1;
              ctx.setLineDash([1, 5]);
              ctx.beginPath();
              ctx.moveTo(tx, g.yTop);
              ctx.lineTo(tx, g.yBot);
              ctx.stroke();
              ctx.restore();
            }
          }

          for (let tMs = firstTick; tMs < st.viewEndMs; tMs += stepMs) {
            const tx = g.xLeft + ((tMs - st.viewStartMs) / spanMs) * plotW;
            if (tx < g.xLeft - 1 || tx > g.xDiv - 2) continue;
            const leftAlpha = Math.max(0, Math.min(1, (tx - g.xLeft) / 28));
            const rightLineAlpha = Math.max(0, Math.min(1, (g.xDiv - tx) / 14));

            ctx.save();
            ctx.strokeStyle = pal.hairlineSoftStr;
            ctx.globalAlpha = 0.9 * leftAlpha * rightLineAlpha;
            ctx.lineWidth = 1;
            ctx.setLineDash([2, 4]);
            ctx.beginPath();
            ctx.moveTo(tx, g.yTop);
            ctx.lineTo(tx, g.yBot);
            ctx.stroke();
            ctx.restore();

            // Fade tick labels smoothly before reaching either plot edge or the pinned right label
            const rightLabelAlpha = Math.max(0, Math.min(1, ((g.xDiv - rightLabelReserve) - tx) / 30));
            const lblAlpha = leftAlpha * rightLabelAlpha;
            if (lblAlpha > 0.04) {
              ctx.save();
              ctx.globalAlpha = lblAlpha;
              ctx.fillStyle = pal.textSoftStr;
              ctx.fillText(formatAxisTick(tMs, spanMs), tx, tickY);
              ctx.restore();
            }
          }
          ctx.restore();

          // Live / Anchor right divider line (+ subtle breathing intake pulse while live sliding)
          const activeSliding = st.isLiveSliding && st.followNow && !dashPulsePaused;
          ctx.save();
          ctx.strokeStyle = activeSliding ? pal.liveStr : pal.textSoftStr;
          ctx.lineWidth = activeSliding ? 1.5 : 1.25;
          ctx.setLineDash([4, 3]);
          ctx.beginPath();
          ctx.moveTo(g.xDiv + 0.5, g.yTop);
          ctx.lineTo(g.xDiv + 0.5, g.yBot);
          ctx.stroke();
          if (activeSliding) {
            const tNow = typeof perfNow === "number" ? perfNow : performance.now();
            const pulse = 0.5 + 0.5 * Math.sin(tNow * 0.0045);
            ctx.setLineDash([]);
            ctx.fillStyle = pal.liveStr;
            ctx.globalAlpha = 0.16 + 0.14 * pulse;
            ctx.beginPath();
            ctx.arc(g.xDiv + 0.5, g.yTop + 2, 5.5 + pulse * 2.0, 0, Math.PI * 2);
            ctx.fill();
            ctx.globalAlpha = 0.95;
            ctx.beginPath();
            ctx.arc(g.xDiv + 0.5, g.yTop + 2, 2.8, 0, Math.PI * 2);
            ctx.fill();
          }
          ctx.restore();

          // Pinned right-edge clock label (always HH:MM:SS for NOW while live-sliding, honest anchor label when user pinned archive)
          const rightLbl = (st.isLiveSliding && st.followNow)
            ? `${ovCanvasTr("현재", "NOW")} ${formatClockHms(st.viewEndMs)}`
            : (st.userPinnedArchive
                ? `${ovCanvasTr("마지막 기록", "Last record")} ${formatClockHms(st.viewEndMs)}`
                : formatAxisTick(st.viewEndMs, spanMs));
          ctx.fillStyle = (st.isLiveSliding && st.followNow) ? pal.liveTextStr : pal.textStr;
          ctx.font = '600 12px "Pretendard", -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif';
          ctx.textAlign = "right";
          ctx.fillText(rightLbl, g.xDiv - 4, tickY);

          // Future header & honest not-measured state
          const fMid = (g.xDiv + g.xRight) / 2;
          ctx.textAlign = "center";
          ctx.fillStyle = pal.liveTextStr;
          ctx.font = '600 12px "Pretendard", -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif';
          ctx.fillText(ovCanvasTr("미래 예측 (+5m)", "Forecast (+5m)"), fMid, g.yTop + 42);
          if (!st.forecastPts.length) {
            const midY = (g.yTop + g.yBot) / 2;
            ctx.fillStyle = pal.textSoftStr;
            ctx.font = '600 12.5px "Pretendard", -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif';
            ctx.fillText(ovCanvasTr("예측 데이터 없음", "No forecast data"), fMid, midY - 6);
            ctx.font = '12px "Pretendard", -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif';
            ctx.fillText(ovCanvasTr("예측 모델 연결 대기", "Waiting for model"), fMid, midY + 13, g.xRight - g.xDiv - 6);
          }
          ctx.fillStyle = pal.textSoftStr;
          ctx.font = '12px "Pretendard", -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif';
          ctx.textAlign = "center";
          ctx.fillText(ovCanvasTr("+5분 (미측정)", "+5m (Not measured)"), fMid, tickY);

          ctx.restore();
          st.gridDirty = false;
        }

        function ensurePointStagger(spanMs) {
          // Time-invariant stagger offsets quantized to discrete power-of-2 time tiers:
          // guarantees particles glide smoothly leftward with zero bucket-boundary jitter.
          const rawBucketMs = Math.max(100, spanMs / 64);
          const bucketMs = Math.pow(2, Math.round(Math.log2(rawBucketMs)));
          const key = `${st.pointsVer}:${bucketMs}`;
          if (st.staggerKey === key) return;
          st.staggerKey = key;
          const colOcc = new Map();
          for (let i = 0; i < st.points.length; i += 1) {
            const pt = st.points[i];
            const tBucket = Math.floor(pt.epochMs / bucketMs);
            const cKey = `${tBucket}:${pt.band}`;
            const occ = colOcc.get(cKey) || 0;
            colOcc.set(cKey, occ + 1);
            const ring = occ === 0 ? 0 : ((occ % 2 === 1 ? 1 : -1) * Math.ceil(occ / 2));
            pt.offX = occ === 0 ? 0 : (((occ % 5) - 2) * 2.2);
            pt.offY = Math.max(-18, Math.min(18, ring * 4.6));
          }
        }

        function computeScreenPoints() {
          const g = getPlotGeom();
          if (!st.palette) refreshPalette();
          const pal = st.palette;
          const spanMs = Math.max(500, st.viewEndMs - st.viewStartMs);
          ensurePointStagger(spanMs);
          const enabledSeries = activeSeriesSet();
          const out = [];
          const plotW = Math.max(1, g.xDiv - g.xLeft);
          // Long windows (24h/7d/30d) pack thousands of markers into the same width; shrink
          // markers and stagger offsets with on-screen density so clusters stay readable.
          let inView = 0;
          for (let idx = 0; idx < st.points.length; idx += 1) {
            const pt = st.points[idx];
            if (!enabledSeries.has(pt.sKey)) continue;
            const ratio = (pt.epochMs - st.viewStartMs) / spanMs;
            if (ratio >= 0 && ratio <= 1) inView += 1;
          }
          const densityScale = Math.max(0.45, Math.min(1, Math.sqrt((plotW / 6) / Math.max(1, inView))));

          for (let idx = 0; idx < st.points.length; idx += 1) {
            const pt = st.points[idx];
            if (!enabledSeries.has(pt.sKey)) continue;
            const ratio = (pt.epochMs - st.viewStartMs) / spanMs;
            if (ratio < -0.04 || ratio > 1.04) continue;
            const vis = resolvePointVisual(pt, pal);
            const cx = g.xLeft + ratio * plotW + (pt.offX || 0) * densityScale;
            const r = vis.r * densityScale;
            const padMargin = r * 2.5;
            if (cx < g.xLeft - padMargin || cx > g.xDiv + padMargin) continue;
            const cy = Math.max(g.yTop + 10, Math.min(g.yBot - 8, g.bandY[pt.band] + (pt.offY || 0) * densityScale));
            const leftFade = Math.max(0, Math.min(1, (cx - (g.xLeft - 4)) / 24));
            const rightFade = Math.max(0, Math.min(1, ((g.xDiv + 8) - cx) / 14));
            const alpha = leftFade * rightFade;
            if (alpha <= 0.01) continue;
            const seed = Number(pt.seq || idx + 1);
            const tilt = vis.tiltScale > 0 ? (((seed % 7) - 3) * 0.032 * vis.tiltScale) : 0;
            out.push({
              pt,
              idx,
              cx,
              cy,
              r,
              alpha,
              shape: vis.shape,
              rgba: vis.rgba,
              cssStr: vis.cssStr,
              kindLabel: vis.kindLabel,
              tilt,
            });
          }
          st.screenPts = out;
        }

        function drawWebglParticles() {
          const canvas = document.getElementById("ovScatterWebglCanvas");
          if (!canvas) return;
          if (!st.palette) refreshPalette();
          const pal = st.palette;

          if (!st.gl) {
            drawParticles2dFallback(canvas);
            return;
          }
          const gl = st.gl;
          gl.disable(gl.SCISSOR_TEST);
          gl.viewport(0, 0, canvas.width, canvas.height);
          gl.clearColor(0, 0, 0, 0);
          gl.clear(gl.COLOR_BUFFER_BIT);

          if (!st.screenPts.length) return;

          // Clip strictly to the plot horizontal band [xLeft..xDiv] so particles glide seamlessly in/out
          const g = getPlotGeom();
          const dpr = st.dpr;
          gl.enable(gl.SCISSOR_TEST);
          gl.scissor(
            Math.max(0, Math.floor(g.xLeft * dpr)),
            0,
            Math.max(1, Math.ceil((g.xDiv - g.xLeft) * dpr)),
            canvas.height
          );

          // Zero-allocation direct write into pre-allocated vertex buffer:
          // Pass 1: normal & settling notes chronologically; Pass 2: selected, then hovered on top.
          const verts = st.vertBuf;
          let ptr = 0;
          let vertCount = 0;
          const totalPts = st.screenPts.length;
          const startIdx = totalPts > MAX_GL_POINTS ? (totalPts - MAX_GL_POINTS) : 0;
          const nowMs = st.freshRipples.size > 0 ? Date.now() : 0;
          if (nowMs > 0) {
            st.freshRipples.forEach((birthMs, id) => {
              if (nowMs - birthMs > FRESH_SETTLE_MS) st.freshRipples.delete(id);
            });
          }

          const pushQuad = (sp, state) => {
            if (vertCount >= MAX_GL_POINTS * 6) return;
            const col = sp.rgba || pal.seriesRgba[sp.pt.sKey] || pal.seriesRgba.auto;
            const half = (sp.r * (state >= 0.6 ? 2.55 : 2.30)) * dpr;
            const cx = sp.cx * dpr;
            const cy = sp.cy * dpr;
            const r = col[0], gr = col[1], b = col[2], a = col[3] * (sp.alpha ?? 1);
            const shape = sp.shape, tilt = sp.tilt;
            // 2 triangles (6 vertices) unrolled to avoid per-vertex array allocation
            verts[ptr++] = cx - half; verts[ptr++] = cy - half; verts[ptr++] = -1; verts[ptr++] = -1; verts[ptr++] = r; verts[ptr++] = gr; verts[ptr++] = b; verts[ptr++] = a; verts[ptr++] = shape; verts[ptr++] = tilt; verts[ptr++] = state;
            verts[ptr++] = cx + half; verts[ptr++] = cy - half; verts[ptr++] =  1; verts[ptr++] = -1; verts[ptr++] = r; verts[ptr++] = gr; verts[ptr++] = b; verts[ptr++] = a; verts[ptr++] = shape; verts[ptr++] = tilt; verts[ptr++] = state;
            verts[ptr++] = cx - half; verts[ptr++] = cy + half; verts[ptr++] = -1; verts[ptr++] =  1; verts[ptr++] = r; verts[ptr++] = gr; verts[ptr++] = b; verts[ptr++] = a; verts[ptr++] = shape; verts[ptr++] = tilt; verts[ptr++] = state;
            verts[ptr++] = cx - half; verts[ptr++] = cy + half; verts[ptr++] = -1; verts[ptr++] =  1; verts[ptr++] = r; verts[ptr++] = gr; verts[ptr++] = b; verts[ptr++] = a; verts[ptr++] = shape; verts[ptr++] = tilt; verts[ptr++] = state;
            verts[ptr++] = cx + half; verts[ptr++] = cy - half; verts[ptr++] =  1; verts[ptr++] = -1; verts[ptr++] = r; verts[ptr++] = gr; verts[ptr++] = b; verts[ptr++] = a; verts[ptr++] = shape; verts[ptr++] = tilt; verts[ptr++] = state;
            verts[ptr++] = cx + half; verts[ptr++] = cy + half; verts[ptr++] =  1; verts[ptr++] =  1; verts[ptr++] = r; verts[ptr++] = gr; verts[ptr++] = b; verts[ptr++] = a; verts[ptr++] = shape; verts[ptr++] = tilt; verts[ptr++] = state;
            vertCount += 6;
          };

          let selIdx = -1;
          for (let sIdx = startIdx; sIdx < totalPts; sIdx += 1) {
            const sp = st.screenPts[sIdx];
            if (sIdx === st.hoveredIdx) continue;
            if (st.selectedId && sp.pt.itemId === st.selectedId) {
              selIdx = sIdx;
              continue;
            }
            let settleState = 0;
            if (nowMs > 0 && st.freshRipples.size > 0) {
              const birthMs = st.freshRipples.get(sp.pt.itemId);
              if (birthMs) {
                const t = Math.max(0, Math.min(1, (nowMs - birthMs) / FRESH_SETTLE_MS));
                const ease = (1 - t) * (1 - t);
                settleState = 0.05 + ease * 0.50;
              }
            }
            pushQuad(sp, settleState);
          }
          if (selIdx >= 0) pushQuad(st.screenPts[selIdx], 2.0);
          if (st.hoveredIdx >= startIdx && st.hoveredIdx < totalPts) {
            pushQuad(st.screenPts[st.hoveredIdx], 1.0);
          }

          if (vertCount === 0) {
            gl.disable(gl.SCISSOR_TEST);
            return;
          }

          gl.useProgram(st.program);
          gl.bindBuffer(gl.ARRAY_BUFFER, st.buf);
          gl.bufferSubData(gl.ARRAY_BUFFER, 0, verts.subarray(0, ptr));

          const stride = FLOATS_PER_VERT * 4;
          const bindAttr = (loc, size, offsetFloats) => {
            if (loc < 0) return;
            gl.enableVertexAttribArray(loc);
            gl.vertexAttribPointer(loc, size, gl.FLOAT, false, stride, offsetFloats * 4);
          };
          bindAttr(st.attrs.aPos, 2, 0);
          bindAttr(st.attrs.aUv, 2, 2);
          bindAttr(st.attrs.aColor, 4, 4);
          bindAttr(st.attrs.aShape, 1, 8);
          bindAttr(st.attrs.aTilt, 1, 9);
          bindAttr(st.attrs.aState, 1, 10);

          gl.uniform2f(st.uniforms.uRes, canvas.width, canvas.height);
          gl.uniform1f(st.uniforms.uShadowAlpha, pal.isDark ? 0.62 : 0.36);

          gl.drawArrays(gl.TRIANGLES, 0, vertCount);
          gl.disable(gl.SCISSOR_TEST);
        }

        function drawParticles2dFallback(canvas) {
          const ctx = canvas.getContext("2d");
          if (!ctx) return;
          const pal = st.palette;
          const g = getPlotGeom();
          ctx.save();
          ctx.scale(st.dpr, st.dpr);
          ctx.clearRect(0, 0, st.width, st.height);
          ctx.beginPath();
          ctx.rect(g.xLeft, 0, Math.max(1, g.xDiv - g.xLeft), g.h);
          ctx.clip();
          st.screenPts.forEach((sp, sIdx) => {
            const isHov = sIdx === st.hoveredIdx;
            const isSel = Boolean(st.selectedId && sp.pt.itemId === st.selectedId);
            const elevated = isHov || isSel;
            const r = sp.r * (elevated ? 1.12 : 1);
            ctx.save();
            ctx.globalAlpha = sp.alpha ?? 1;
            ctx.translate(sp.cx - (elevated ? 1.1 : 0), sp.cy - (elevated ? 1.3 : 0));
            ctx.rotate(sp.tilt);
            ctx.shadowColor = pal.isDark ? "rgba(0,0,0,0.62)" : "rgba(15,23,42,0.34)";
            ctx.shadowBlur = elevated ? 9 : 5;
            ctx.shadowOffsetX = elevated ? 3.2 : 2.0;
            ctx.shadowOffsetY = elevated ? 4.4 : 2.8;
            ctx.fillStyle = sp.cssStr || pal.seriesStr[sp.pt.sKey] || pal.seriesStr.auto;
            ctx.beginPath();
            if (sp.shape === 0) ctx.arc(0, 0, r * 0.85, 0, Math.PI * 2);
            else if (sp.shape === 1) {
              ctx.moveTo(0, -r);
              ctx.lineTo(r * 0.95, r * 0.78);
              ctx.lineTo(-r * 0.95, r * 0.78);
              ctx.closePath();
            } else if (sp.shape === 2) {
              ctx.moveTo(0, -r);
              ctx.lineTo(r, 0);
              ctx.lineTo(0, r);
              ctx.lineTo(-r, 0);
              ctx.closePath();
            } else if (sp.shape === 3) {
              ctx.roundRect ? ctx.roundRect(-r * 0.82, -r * 0.82, r * 1.64, r * 1.64, r * 0.22) : ctx.rect(-r * 0.8, -r * 0.8, r * 1.6, r * 1.6);
            } else if (sp.shape === 4) {
              const hr = r * 0.92;
              for (let k = 0; k < 6; k += 1) {
                const ang = (Math.PI / 3) * k - Math.PI / 6;
                const hx = Math.cos(ang) * hr;
                const hy = Math.sin(ang) * hr;
                if (k === 0) ctx.moveTo(hx, hy);
                else ctx.lineTo(hx, hy);
              }
              ctx.closePath();
            } else if (sp.shape === 5) {
              ctx.roundRect ? ctx.roundRect(-r * 1.0, -r * 0.56, r * 2.0, r * 1.12, r * 0.56) : ctx.rect(-r * 1.0, -r * 0.55, r * 2.0, r * 1.1);
            } else {
              const w = r * 0.9, h = r * 0.78, cut = r * 0.42;
              ctx.moveTo(-w, -h);
              ctx.lineTo(w - cut, -h);
              ctx.lineTo(w, -h + cut);
              ctx.lineTo(w, h);
              ctx.lineTo(-w, h);
              ctx.closePath();
            }
            ctx.fill();
            ctx.restore();
          });
          ctx.restore();
        }

        function drawHudLayer() {
          const canvas = document.getElementById("ovScatterHudCanvas");
          if (!canvas) return;
          const g = getPlotGeom();
          const hasEmpty = !st.screenPts.length;
          const hasCrosshair = st.hoverX !== null && st.hoverX >= g.xLeft && st.hoverX <= g.xDiv;
          // Dirty-flag fast skip: 0 canvas draws when HUD has nothing active and is already clear
          if (!hasEmpty && !hasCrosshair) {
            if (st.hudCleared) return;
            const ctx0 = canvas.getContext("2d");
            if (ctx0) {
              ctx0.save();
              ctx0.setTransform(1, 0, 0, 1, 0, 0);
              ctx0.clearRect(0, 0, canvas.width, canvas.height);
              ctx0.restore();
            }
            st.hudCleared = true;
            return;
          }
          const ctx = canvas.getContext("2d");
          if (!ctx) return;
          if (!st.palette) refreshPalette();
          const pal = st.palette;
          st.hudCleared = false;

          ctx.save();
          ctx.scale(st.dpr, st.dpr);
          ctx.clearRect(0, 0, g.w, g.h);

          // Empty state message (distinguish zoomed empty gap vs truly 0 events in window)
          if (hasEmpty) {
            const ovHudTr = (ko, en) => (
              window.fdaiV1I18n && typeof window.fdaiV1I18n.t === "function"
                ? window.fdaiV1I18n.t(ko, en)
                : ko
            );
            const pMid = (g.xLeft + g.xDiv) / 2;
            const midY = (g.yTop + g.yBot) / 2;
            ctx.textAlign = "center";
            ctx.textBaseline = "middle";
            ctx.fillStyle = pal.textSoftStr;
            ctx.font = '600 13px "Pretendard", -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif';
            const winKo = ovPeriodLabelKo(st.winLabel).replace(/^최근\s*/, "");
            if (st.points.length > 0 && st.zoom > 1.02) {
              ctx.fillText(ovHudTr("현재 확대 구간에는 기록된 이벤트가 없습니다", "No recorded events in the current zoomed range"), pMid, midY - 8);
              ctx.font = '12px "Pretendard", -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif';
              ctx.fillText(ovHudTr("좌·우 이벤트 이동 버튼이나 하단 미니맵 또는 [초기화]를 이용해 이동하세요.", "Use the prev/next event buttons, the minimap below, or [Reset] to navigate."), pMid, midY + 13);
            } else {
              const emptyMsg = st.emptyReason || `최근 ${winKo} 구간에 기록된 관제 이벤트가 없습니다`;
              ctx.fillText(ovHudTr(emptyMsg), pMid, midY - 8);
              ctx.font = '12px "Pretendard", -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif';
              ctx.fillText(ovHudTr("Live 모드에서는 예제 산점도를 표시하지 않으며 실시간 이벤트를 감시 중입니다.", "Sample scatter points are hidden in Live mode while monitoring live events."), pMid, midY + 13);
            }
          }

          // Smooth vertical crosshair + exact cursor KST time pill
          if (hasCrosshair) {
            const hx = Math.round(st.hoverX) + 0.5;
            ctx.save();
            ctx.strokeStyle = pal.textSoftStr;
            ctx.globalAlpha = 0.65;
            ctx.lineWidth = 1;
            ctx.setLineDash([3, 3]);
            ctx.beginPath();
            ctx.moveTo(hx, g.yTop);
            ctx.lineTo(hx, g.yBot);
            ctx.stroke();
            ctx.restore();

            const frac = (st.hoverX - g.xLeft) / Math.max(1, g.xDiv - g.xLeft);
            const cursorMs = st.viewStartMs + frac * (st.viewEndMs - st.viewStartMs);
            const spanMs = Math.max(500, st.viewEndMs - st.viewStartMs);
            const lbl = formatAxisTick(cursorMs, Math.min(spanMs, 60 * 1000));
            ctx.font = '600 12px "JetBrains Mono", ui-monospace, monospace';
            const tw = Math.ceil(ctx.measureText(lbl).width) + 12;
            const px = Math.max(g.xLeft + 2, Math.min(g.xDiv - tw - 2, st.hoverX - tw / 2));
            const py = g.yBot + 6;
            ctx.fillStyle = pal.textStr;
            ctx.beginPath();
            ctx.roundRect ? ctx.roundRect(px, py, tw, 20, 4) : ctx.rect(px, py, tw, 20);
            ctx.fill();
            ctx.fillStyle = pal.cardStr;
            ctx.textAlign = "center";
            ctx.textBaseline = "middle";
            ctx.fillText(lbl, px + tw / 2, py + 10.5);
          }

          ctx.restore();
        }

        function drawMinimap() {
          const mm = document.getElementById("ovScatterMinimapCanvas");
          if (!mm) return;
          const ctx = mm.getContext("2d");
          if (!ctx) return;
          if (!st.palette) refreshPalette();
          const pal = st.palette;
          const g = getPlotGeom();
          const plotW = Math.max(1, g.xDiv - g.xLeft);
          const baseSpan = Math.max(1000, st.baseEndMs - st.baseStartMs);
          const enabledSeries = activeSeriesSet();

          ctx.save();
          ctx.scale(st.dpr, st.dpr);
          ctx.clearRect(0, 0, st.width, 14);
