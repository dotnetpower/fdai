  (function () {
    "use strict";

    let toastTimer = null;
    function showToast(msg) {
      const el = document.getElementById("opsToast");
      const txt = document.getElementById("opsToastMsg");
      if (!el || !txt) return;
      const text = window.fdaiV1I18n && typeof window.fdaiV1I18n.isEn === "function" && window.fdaiV1I18n.isEn()
        ? window.fdaiV1I18n.translate(msg)
        : String(msg ?? "");
      txt.textContent = text;
      el.hidden = false;
      window.clearTimeout(toastTimer);
      toastTimer = window.setTimeout(() => { el.hidden = true; }, 3200);
    }

    function escapeHtml(raw) {
      return String(raw ?? "")
        .replace(/&/g, "&amp;")
        .replace(/</g, "&lt;")
        .replace(/>/g, "&gt;")
        .replace(/"/g, "&quot;")
        .replace(/'/g, "&#39;");
    }

    function safeTone(tone) {
      const t = String(tone || "neutral").toLowerCase();
      return ["live", "sre", "sec", "human", "neutral", "auto"].includes(t) ? t : "neutral";
    }

    function safeIcon(src, fallback) {
      const s = String(src || "");
      if (s.startsWith("/azure-icons/") || s.startsWith("/agent-icons/")) return s;
      return fallback || "/azure-icons/monitor.svg";
    }

    function opsFormatTime(val, opts) {
      if (val == null || val === "") return "-";
      const raw = String(val);
      if (window.fdaiTimezone && typeof window.fdaiTimezone.format === "function") {
        const parsed = typeof val === "number" ? val : Date.parse(raw);
        if (Number.isFinite(parsed)) {
          try {
            const formatted = window.fdaiTimezone.format(val, opts);
            if (formatted) return String(formatted);
          } catch (_e) {
            window.__fdaiReportDiag?.("operations", _e);
          }
        }
      }
      return raw;
    }

    function shortClock(iso) {
      if (iso == null || iso === "") return "-";
      if (window.fdaiTimezone && typeof window.fdaiTimezone.format === "function") {
        const parsed = typeof iso === "number" ? iso : Date.parse(String(iso));
        if (Number.isFinite(parsed)) {
          try {
            const tzOut = window.fdaiTimezone.format(iso, { timeOnly: true });
            if (tzOut) return String(tzOut);
          } catch (_e) {
            window.__fdaiReportDiag?.("operations", _e);
          }
        }
      }
      if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.localClock === "function") {
        const out = window.fdaiV1Humanize.localClock(iso);
        if (out && out !== "--:--:--") return out;
      }
      const d = typeof iso === "number" ? new Date(iso) : new Date(String(iso));
      if (!Number.isNaN(d.getTime())) {
        const pad = (n) => String(n).padStart(2, "0");
        return `${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
      }
      const s = String(iso);
      const m = s.match(/(\d{2}:\d{2}:\d{2})/);
      return m ? m[1] : (s.slice(0, 19) || "-");
    }

    function localTzLabel() {
      const offMin = -new Date().getTimezoneOffset();
      if (offMin === 540) return "KST";
      if (offMin === 0) return "UTC";
      const sign = offMin > 0 ? "+" : "-";
      const absH = Math.floor(Math.abs(offMin) / 60);
      const absM = Math.abs(offMin) % 60;
      return absM ? `UTC${sign}${absH}:${String(absM).padStart(2, "0")}` : `UTC${sign}${absH}`;
    }

    function leafResourceName(raw) {
      const s = String(raw || "").trim();
      if (!s) return "";
      const parts = s.split("/").filter(Boolean);
      const leaf = parts.length ? parts[parts.length - 1] : s;
      return leaf.length > 36 ? `${leaf.slice(0, 32)}…` : leaf;
    }

    function replaceArray(arr, next) {
      arr.splice(0, arr.length, ...next);
    }

    function replaceObj(obj, next) {
      Object.keys(obj).forEach((k) => { delete obj[k]; });
      Object.assign(obj, next);
    }

    function isLiveDataMode() {
      if (window.fdaiV1Live && typeof window.fdaiV1Live.isLiveMode === "function") {
        return window.fdaiV1Live.isLiveMode();
      }
      const active = document.querySelector("[data-data-mode].is-active");
      return !active || active.getAttribute("data-data-mode") === "live";
    }

    let liveKnownSubs = [];
    const hydratedPanels = new Set();
    let lastLiveSseRxAt = 0;
    let lastLiveSseLatencyMs = null;
    let lastLiveSseFrameSig = "";
    let liveSseDroppedCount = 0;
    let liveAgeTimer = null;
    const LIVE_TICKER_ENTRIES = [];

    function isOpsReducedMotion() {
      if (document.documentElement.getAttribute("data-reduced-motion") === "true") return true;
      return Boolean(window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches);
    }

    function formatRelativeSecKo(ms) {
      if (!ms || ms <= 0) return "관측 대기";
      const sec = Math.max(0, Math.floor((Date.now() - ms) / 1000));
      if (sec <= 2) return "방금 전 확인";
      if (sec < 60) return `${sec}초 전 확인`;
      return `${Math.floor(sec / 60)}분 전 확인`;
    }

    function shimmerBorder(el, ms) {
      if (isOpsReducedMotion()) return;
      if (el && window.fdaiV1Shimmer && typeof window.fdaiV1Shimmer.border === "function") {
        window.fdaiV1Shimmer.border(el, ms);
      }
    }
    function shimmerBg(el, ms) {
      if (isOpsReducedMotion()) return;
      if (el && window.fdaiV1Shimmer && typeof window.fdaiV1Shimmer.bg === "function") {
        window.fdaiV1Shimmer.bg(el, ms);
      }
    }
    function shimmerPulse(el, ms) {
      if (isOpsReducedMotion()) return;
      if (el && window.fdaiV1Shimmer && typeof window.fdaiV1Shimmer.pulse === "function") {
        window.fdaiV1Shimmer.pulse(el, ms);
      }
    }
    function setStreamingVisual(on) {
      const active = Boolean(on) && isLiveDataMode() && !livePaused && !isOpsReducedMotion();
      const wallCard = document.getElementById("liveTileWallCard");
      const wall = document.getElementById("liveTileWall");
      if (window.fdaiV1Shimmer && typeof window.fdaiV1Shimmer.markStreaming === "function") {
        window.fdaiV1Shimmer.markStreaming(wallCard, active);
        window.fdaiV1Shimmer.markStreaming(wall, active);
      }
    }

    let liveSseTickCount = 0;
    let liveLastDataFreshness = { latestEventAt: "", events1h: null, events24h: null, events7d: null };
    let liveHeatmapLastNowSlotMs = 0;

    function formatEventClockWithDate(isoOrMs) {
      if (isoOrMs == null || isoOrMs === "") return "-";
      if (window.fdaiTimezone && typeof window.fdaiTimezone.format === "function") {
        const parsed = typeof isoOrMs === "number" ? isoOrMs : Date.parse(String(isoOrMs));
        if (Number.isFinite(parsed)) {
          try {
            const out = window.fdaiTimezone.format(isoOrMs);
            if (out) return String(out);
          } catch (_e) {
            window.__fdaiReportDiag?.("operations", _e);
          }
        }
      }
      const d = typeof isoOrMs === "number" ? new Date(isoOrMs) : new Date(String(isoOrMs));
      if (Number.isNaN(d.getTime())) return shortClock(isoOrMs);
      const now = new Date();
      const hh = String(d.getHours()).padStart(2, "0");
      const mm = String(d.getMinutes()).padStart(2, "0");
      const ss = String(d.getSeconds()).padStart(2, "0");
      const sameDay = d.getFullYear() === now.getFullYear() && d.getMonth() === now.getMonth() && d.getDate() === now.getDate();
      return sameDay ? `${hh}:${mm}:${ss}` : `${d.getMonth() + 1}/${d.getDate()} ${hh}:${mm}:${ss}`;
    }

    function formatEventFreshnessKo(isoOrMs) {
      if (!isoOrMs) return "기록 없음";
      const d = typeof isoOrMs === "number" ? new Date(isoOrMs) : new Date(String(isoOrMs));
      if (Number.isNaN(d.getTime())) return "-";
      const diffSec = Math.max(0, Math.floor((Date.now() - d.getTime()) / 1000));
      if (diffSec < 60) return diffSec < 5 ? "방금 전" : `${diffSec}초 전`;
      const mins = Math.floor(diffSec / 60);
      if (mins < 60) return `${mins}분 전`;
      const hrs = Math.floor(mins / 60);
      if (hrs < 48) return `${hrs}시간 전`;
      const days = Math.floor(hrs / 24);
      return `${days}일 전`;
    }

    function updateLiveDataFreshnessBadge(latestEventAt, events1h, events24h, events7d) {
      liveLastDataFreshness = {
        latestEventAt: latestEventAt || liveLastDataFreshness.latestEventAt || "",
        events1h: typeof events1h === "number" ? events1h : liveLastDataFreshness.events1h,
        events24h: typeof events24h === "number" ? events24h : liveLastDataFreshness.events24h,
        events7d: typeof events7d === "number" ? events7d : liveLastDataFreshness.events7d,
      };
      const badge = document.getElementById("liveDataFreshnessBadge");
      if (!badge) return;
      if (!isLiveDataMode()) {
        badge.className = "cs-badge tone-human";
        badge.replaceChildren(domEl("span", { className: "cs-dot" }), document.createTextNode("Sample 시연 데이터"));
        return;
      }
      const ts = liveLastDataFreshness.latestEventAt;
      if (!ts) {
        badge.className = "cs-badge tone-neutral";
        badge.replaceChildren(domEl("span", { className: "cs-dot" }), document.createTextNode("수집된 운영 활동 없음"));
        return;
      }
      const parsedMs = Date.parse(ts);
      const ageMin = Number.isFinite(parsedMs) ? Math.max(0, Math.floor((Date.now() - parsedMs) / 60000)) : 99999;
      if (ageMin <= 5) {
        const cnt1h = typeof liveLastDataFreshness.events1h === "number" ? `1시간 ${liveLastDataFreshness.events1h.toLocaleString()}건` : "1시간 집계 미수집";
        badge.className = "cs-badge tone-live";
        badge.replaceChildren(
          domEl("span", { className: "cs-dot" }),
          document.createTextNode(`실시간 수신 중 · ${cnt1h} · ${formatEventFreshnessKo(parsedMs)}`)
        );
      } else if (ageMin < 1440) {
        const cnt24h = typeof liveLastDataFreshness.events24h === "number" ? `24시간 ${liveLastDataFreshness.events24h.toLocaleString()}건` : "24시간 집계 미수집";
        badge.className = "cs-badge tone-sre";
        badge.replaceChildren(
          domEl("span", { className: "cs-dot" }),
          document.createTextNode(`최근 활동 ${formatEventFreshnessKo(parsedMs)} · ${cnt24h}`)
        );
      } else {
        badge.className = "cs-badge tone-neutral";
        badge.replaceChildren(
          domEl("span", { className: "cs-dot" }),
          document.createTextNode(`수집기 유휴 · 마지막 기록 ${formatEventClockWithDate(parsedMs)} (${formatEventFreshnessKo(parsedMs)})`)
        );
      }
    }

    function humanizeAuditAction(actionKind, reason) {
      const k = String(actionKind || "").trim().toLowerCase();
      const map = {
        "measurement.control_loop.v1": { badge: "정기 정책 점검", verb: "정기 정책 점검 완료", tone: "live" },
        "control_loop.t0_evaluate": { badge: "자동 정책 점검", verb: "규칙 기반 자동 점검", tone: "sre" },
        "control_loop.t1_evaluate": { badge: "유사 사례 비교", verb: "과거 장애 이력 비교", tone: "live" },
        "control_loop.abstain": { badge: "자동 조치 보류", verb: "안전 기준상 자동 조치 보류", tone: "neutral" },
        "control_loop.compliant": { badge: "정책 준수 확인", verb: "운영 정책 기준 충족 확인", tone: "live" },
        "hil.requested": { badge: "승인 요청", verb: "운영자 승인 대기열 등록", tone: "human" },
        "hil.request.dispatch_unavailable": { badge: "승인 알림 대기", verb: "승인 알림 채널 전달 대기", tone: "sre" },
        "hil.timeout": { badge: "승인 만료", verb: "승인 응답 기한 초과로 자동 거절", tone: "sec" },
        "risk_gate.unified": { badge: "위험 게이트 심사", verb: "통합 위험도 게이트 평가", tone: "sre" },
        "rca.hypothesis": { badge: "원인 분석 가설", verb: "이상 징후 원인 가설 도출", tone: "sre" },
        "observation-campaign.source-transition": { badge: "관측 소스 전환", verb: "관측 수집 소스 상태 변경", tone: "live" },
        "semantic.graph_evidence_refresh": { badge: "연결 관계 갱신", verb: "리소스 연결 관계 최신화", tone: "live" },
        "observer.deployment.refreshed": { badge: "수집기 갱신", verb: "수집 에이전트 배포 상태 갱신", tone: "live" },
        "handover.readiness.observed": { badge: "인수인계 점검", verb: "운영 담당자 준비 상태 확인", tone: "live" },
        "startup_readiness.audit_probe": { badge: "기동 점검", verb: "운영 이력 연결 점검", tone: "live" },
        "audit.record": { badge: "운영 이력 기록", verb: "변경·관측 이력 기록", tone: "live" },
        "runtime.operational-state-recorded": { badge: "상태 변경 기록", verb: "운영 상태 변경 기록 완료", tone: "live" },
      };
      const reasonMap = {
        "no_neighbour_found": "유사 과거 사례 없음",
        "no_rule_matches_resource_and_signal_type": "일치하는 자동 조치 규칙 없음",
        "no_rule_denied": "차단 정책 위반 없음",
        "inventory.resource_changed": "인벤토리 리소스 변경 감지",
        "approval_expired": "승인 유효 시간 만료",
        "current_evidence": "최신 근거 기준 반영",
      };
      const hit = map[k];
      const rawReasonStr = String(reason || "").trim();
      const opaMatch = rawReasonStr.match(/t0_opa_eval:resources=(\d+),open=(\d+),\+(\d+),-(\d+),compliant=(\d+),abstained=(\d+)/i);
      const reasonKey = rawReasonStr.toLowerCase();
      const reasonKo = opaMatch
        ? `${opaMatch[1]}개 평가 · 위반 ${opaMatch[2]}건 (신규 +${opaMatch[3]} · 준수 ${opaMatch[5]} · 보류 ${opaMatch[6]})`
        : (reasonMap[reasonKey] || opsReasonKo(rawReasonStr) || (rawReasonStr ? hRes(rawReasonStr) : ""));
      if (hit) {
        return { badge: hit.badge, verb: hit.verb, tone: hit.tone, reasonKo };
      }
      const isHil = k.includes("hil") || k.includes("approval");
      const isDeny = k.includes("deny") || k.includes("block");
      const actLabel = hAct(actionKind || "관측");
      return {
        badge: isHil ? "승인 요청" : (isDeny ? "정책 차단" : actLabel),
        verb: actLabel,
        tone: isHil ? "human" : (isDeny ? "sec" : "live"),
        reasonKo,
      };
    }

    function humanizeAuditEventForTicker(ev) {
      const evSum = hEvent(ev);
      const seq = ev.seq;
      const id = seq != null ? `audit-${seq}` : `audit-${ev.created_at || Math.random()}`;
      const actInfo = humanizeAuditAction(ev.action_kind, ev.reason);
      const rawResName = ev.resource_name || leafResourceName(ev.target) || "";
      const isPolicyBundle = rawResName === "*.rego"
        || String(ev.target || "").includes("policies/**/*.rego")
        || String(ev.resource_type || "").toLowerCase().includes("policy-bundle")
        || String(ev.reason || "").toLowerCase().includes("t0_opa_eval");
      const isRawTypeKey = Boolean(rawResName && /^[a-z0-9_]+\.[a-z0-9._-]+$/i.test(rawResName));
      const resLeaf = isPolicyBundle ? "" : (rawResName && !isRawTypeKey ? rawResName : "");
      const resTypeKo = isPolicyBundle
        ? "정책·보안 일괄 점검"
        : (ev.resource_type ? hRes(ev.resource_type) : (isRawTypeKey ? hRes(rawResName) : ""));
      const ruleKo = ev.rule_id ? hRule(ev.rule_id) : "";
      const remActKo = ev.action_type ? hAct(ev.action_type) : "";
      const sevKo = ev.severity ? hSev(ev.severity) : "";
      const isHilEv = String(ev.action_kind || "").includes("hil") || Boolean(ev.approval_id);
      const isDenyEv = String(ev.action_kind || "").includes("deny") || String(ev.action_kind || "").includes("block");

      const subjectLabel = resLeaf || resTypeKo || "정기 자동 점검";
      const opaMatch = String(ev.reason || "").match(/t0_opa_eval:resources=(\d+),open=(\d+),\+(\d+),-(\d+),compliant=(\d+),abstained=(\d+)/i);
      let titleText;
      if (opaMatch) {
        const deltaTxt = (Number(opaMatch[3]) > 0 || Number(opaMatch[4]) > 0)
          ? ` · 신규 +${opaMatch[3]}/해소 -${opaMatch[4]}`
          : "";
        titleText = `정책·보안 일괄 점검 · ${opaMatch[1]}개 리소스 (위반 ${opaMatch[2]}${deltaTxt})`;
      } else if (resLeaf && ruleKo) {
        titleText = `${resLeaf} · ${ruleKo}`;
      } else if (actInfo.reasonKo && actInfo.reasonKo !== subjectLabel) {
        titleText = `${subjectLabel} · ${actInfo.reasonKo}`;
      } else if (actInfo.verb && actInfo.verb !== actInfo.badge) {
        titleText = `${subjectLabel} · ${actInfo.verb}`;
      } else {
        titleText = subjectLabel;
      }

      const detailParts = [];
      if (opaMatch) {
        detailParts.push(`준수 ${opaMatch[5]}건 · 추가 확인 필요 ${opaMatch[6]}건`);
      }
      if (remActKo) detailParts.push(`제안 조치: ${remActKo}`);
      if (sevKo && sevKo !== "미측정") detailParts.push(`심각도 ${sevKo}`);
      detailParts.push(evSum.actorKo || hActor(ev.actor));

      const opaDeltaClause = opaMatch && (Number(opaMatch[3]) > 0 || Number(opaMatch[4]) > 0)
        ? ` (신규 +${opaMatch[3]}, 해소 -${opaMatch[4]})`
        : "";
      const descText = opaMatch
        ? `${opaMatch[1]}개 리소스 점검 결과: 준수 ${opaMatch[5]}건 · 위반 ${opaMatch[2]}건${opaDeltaClause} · 추가 확인 필요 ${opaMatch[6]}건`
        : (resLeaf && ruleKo
          ? `${resLeaf} 리소스에서 '${ruleKo}' 기준 위반이 감지되었습니다.${remActKo ? ` 제안 조치: ${remActKo}.` : ""}${sevKo && sevKo !== "미측정" ? ` 심각도: ${sevKo}.` : ""}`
          : `${subjectLabel}에서 '${actInfo.verb}' 단계가 기록되었습니다.${actInfo.reasonKo ? ` 사유: ${actInfo.reasonKo}.` : ""}`);

      return {
        id,
        rawId: ev.approval_id || id,
        auditSeq: seq,
        rawReason: ev.reason || "",
        eventType: ev.event_type || ev.action_kind || "",
        isPolicyBundle,
        rawBadge: ev.action_kind || "event",
        rawTitle: ev.target || ev.resource_type || ev.action_kind || "-",
        eventMs: Date.parse(String(ev.created_at || "")) || 0,
        time: formatEventClockWithDate(ev.created_at),
        humanTime: hTime(ev.created_at),
        tone: isHilEv ? "human" : (isDenyEv ? "sec" : (opaMatch && Number(opaMatch[2]) > 0 ? "sre" : actInfo.tone)),
        badge: isHilEv ? "승인 요청" : (isDenyEv ? "정책 차단" : actInfo.badge),
        title: titleText,
        detail: detailParts.join(" · "),
        description: descText,
        footerLinks: isHilEv && ev.approval_id
          ? [
              { label: "승인 요청에서 바로 검토 →", href: buildPanelItemUrl("hil-queue", ev.approval_id) },
              buildSafeAuditLink(id, ev.target || ev.rule_id || id),
            ]
          : [buildSafeAuditLink(id, ev.target || ev.rule_id || id)],
        techFacts: [
          seq != null ? ["감사 시퀀스", `#${seq}`] : null,
          ev.approval_id
            ? ["승인 요청 ID", ev.approval_id]
            : (ev.rule_id ? ["규칙 ID", ev.rule_id] : null),
        ].filter(Boolean).slice(0, 2),
      };
    }

    function tickLiveRelativeAges() {
      if (!isLiveDataMode() || livePaused || !lastLiveSseRxAt) return;
      const ageTxt = formatRelativeSecKo(lastLiveSseRxAt);
      const clockTxt = shortClock(lastLiveSseRxAt);
      const freshBadge = document.getElementById("liveTileFreshnessBadge");
      if (freshBadge && activePanelId() === "live") {
        freshBadge.className = "cs-badge tone-live";
        freshBadge.replaceChildren(
          domEl("span", { className: "cs-dot" }),
          document.createTextNode(`최근 확인 ${clockTxt} (${ageTxt})`)
        );
        if (typeof lastLiveSseLatencyMs === "number") {
          freshBadge.title = `실시간 응답 ${lastLiveSseLatencyMs >= 1000 ? `${(lastLiveSseLatencyMs / 1000).toFixed(1)}초` : `${Math.round(lastLiveSseLatencyMs)}ms`}`;
        }
      }
      const cntLbl = document.getElementById("liveTickerCountLabel");
      if (cntLbl && activePanelId() === "live" && LIVE_TICKER_ENTRIES.length) {
        cntLbl.textContent = `최근 활동 ${LIVE_TICKER_ENTRIES.length}건 · ${ageTxt}`;
      }
      if (activePanelId() === "live") {
        document.querySelectorAll("#liveTileWall [data-event-ts]").forEach((el) => {
          const ts = el.getAttribute("data-event-ts");
          if (ts) {
            el.textContent = formatEventFreshnessKo(ts);
            el.title = formatEventClockWithDate(ts);
          }
        });
        /* Auto-roll heatmap if current 5m/30m bucket boundary has advanced */
        if (liveHeatmapState.isLive && liveHeatmapLastNowSlotMs > 0) {
          const stepMs = liveHeatmapRange === "day" ? 300000 : 1800000;
          const curSlotMs = Math.floor(Date.now() / stepMs) * stepMs;
          if (curSlotMs > liveHeatmapLastNowSlotMs) {
            renderLiveHeatmap(liveHeatmapState.weekBuckets || [], liveHeatmapState.topTarget, {
              dayBuckets: liveHeatmapState.dayBuckets || [],
              anchorAt: new Date().toISOString(),
              latestEventAt: liveHeatmapState.latestEventAt,
              emptyMessage: liveHeatmapState.emptyMessage,
            });
          }
        }
      }
    }

    function triggerActivePanelShimmer(panelId, isDelta) {
      if (!isLiveDataMode() || livePaused) return;
      const panel = document.querySelector(`.panel-view[data-panel-id="${panelId}"]`);
      if (!panel || panel.hidden) return;
      const strip = panel.querySelector(".ops-coverage-strip, .ops-inline-bar");
      if (strip) {
        if (isDelta) shimmerPulse(strip, 1150);
        else shimmerBorder(strip, 1150);
      }
      const focusSelectors = {
        live: ".ops-tile",
        gpu: ".ops-gpu-node.is-selected, .ops-gpu-node",
        incidents: ".wb-item.is-active, .wb-item",
        "hil-queue": ".wb-item.is-active, .wb-item",
        "code-security": "tr.row-active, #csTableBody tr",
        "vulnerability-risk": "tr.row-active, #vrTableBody tr",
        "configuration-baselines": "tr.row-active, #blTableBody tr",
        "alert-quality": "#aqFindingsTableBody tr",
        "detection-readiness": "#detMatrixBody tr",
        "workflow-apps": ".kanban-card",
        processes: ".ops-dag-node.is-active, .ops-dag-node",
        "scheduler-runs": ".ops-slot-pill.is-active, .ops-slot-pill",
        "background-tasks": "#bgTaskTableBody tr",
        "change-requests": "#chgReqListBody [data-chg-id]",
        "change-calendar": "#chgCalWindowsBody [data-window-id]",
      };
      const sel = focusSelectors[panelId];
      if (!sel) return;
      const hit = panel.querySelector(sel);
      if (hit) {
        if (isDelta) shimmerPulse(hit, 1150);
        else {
          shimmerBorder(hit, 1150);
          shimmerBg(hit, 1100);
        }
      }
    }
    function matchesSub(itemSub) {
      if (currentSub === "all") return true;
      const raw = String(itemSub || "");
      if (raw === currentSub) return true;
      if (currentSub && raw && raw.includes(currentSub)) return true;
      return false;
    }

    function domEl(tag, opts, ...children) {
      const node = document.createElement(tag);
      if (opts && typeof opts === "object") {
        if (opts.className) node.className = opts.className;
        if (opts.id) node.id = opts.id;
        if (opts.text != null) node.textContent = String(opts.text);
        if (opts.type) node.type = opts.type;
        if (opts.value != null) node.value = String(opts.value);
        if (opts.href) node.setAttribute("href", String(opts.href));
        if (opts.src) node.setAttribute("src", String(opts.src));
        if (opts.alt != null) node.setAttribute("alt", String(opts.alt));
        if (opts.style) node.setAttribute("style", String(opts.style));
        if (opts.attrs) {
          Object.entries(opts.attrs).forEach(([k, v]) => {
            if (v != null) node.setAttribute(k, String(v));
          });
        }
        if (opts.on) {
          Object.entries(opts.on).forEach(([ev, fn]) => node.addEventListener(ev, fn));
        }
      }
      children.flat(Infinity).forEach((ch) => {
        if (ch == null || ch === false) return;
        node.appendChild(
          typeof ch === "string" || typeof ch === "number"
            ? document.createTextNode(String(ch))
            : ch
        );
      });
      return node;
    }

    function opsDebounce(fn, waitMs = 220) {
      let timer = null;
      return (...args) => {
        if (timer) clearTimeout(timer);
        timer = setTimeout(() => {
          timer = null;
          fn(...args);
        }, waitMs);
      };
    }

    const OPS_PANEL_RENDERERS = new Map();
    const opsRenderedPanels = new Set();
    function registerPanelRenderer(panelId, renderFn) {
      OPS_PANEL_RENDERERS.set(panelId, renderFn);
    }
    function ensurePanelRendered(panelId) {
      if (!panelId || opsRenderedPanels.has(panelId)) return;
      if (typeof isLiveDataMode === "function" && isLiveDataMode() && typeof hydratedPanels !== "undefined" && !hydratedPanels.has(panelId)) {
        return;
      }
      const fn = OPS_PANEL_RENDERERS.get(panelId);
      if (typeof fn === "function") {
        opsRenderedPanels.add(panelId);
        fn();
      }
    }

    function mkBadge(tone, text, withDot = true) {
      return domEl(
        "span",
        { className: `cs-badge tone-${safeTone(tone)}` },
        withDot ? domEl("span", { className: "cs-dot" }) : null,
        String(text ?? "")
      );
    }

    function mkStatusInline(tone, text, withDot = true) {
      const st = safeTone(tone);
      const dotColor = st === "neutral" ? "var(--cs-text-soft)" : `var(--sig-${st})`;
      return domEl(
        "span",
        { className: "cs-status-inline" },
        withDot ? domEl("span", { className: "cs-dot", style: `background:${dotColor}` }) : null,
        domEl("span", { text: String(text ?? "") })
      );
    }

    function mkIcon(src, cls = "ops-ico-sm", fallback = "/azure-icons/monitor.svg") {
      return domEl("img", { className: cls, src: safeIcon(src, fallback), alt: "" });
    }

    function mkKv(label, value, opts = {}) {
      const rawText = value instanceof Node ? "" : (value == null || value === "" ? "-" : String(value));
      const fullTip = opts.fullValue ? String(opts.fullValue) : rawText;
      const isLong = !(value instanceof Node) && (Boolean(opts.mono) || Boolean(opts.wrap) || rawText.length >= 28 || /[/:_]/.test(rawText));
      const needsTip = !(value instanceof Node) && (Boolean(opts.fullValue) || rawText.includes("…") || rawText.length >= 28);
      const valNode = value instanceof Node
        ? value
        : domEl("strong", {
            className: `${opts.mono ? "ops-mono" : ""}${isLong ? (opts.mono ? " insp-kv-wrap" : "insp-kv-wrap") : ""}`,
            attrs: needsTip ? { "data-ut-tip": fullTip } : undefined,
            text: rawText,
          });
      return domEl("div", { className: `insp-kv${isLong ? " insp-kv-wrap" : ""}` }, domEl("span", { text: label }), valNode);
    }

    function switchToSampleMode() {
      const sampleBtn = document.querySelector('[data-data-mode="sample"]');
      if (sampleBtn instanceof HTMLElement) {
        sampleBtn.click();
      } else if (window.fdaiV1Live && typeof window.fdaiV1Live.setMode === "function") {
        window.fdaiV1Live.setMode("sample");
      }
    }

    function mkEmptyBox(title, body, extraChildren = []) {
      const hasCustomActions = Array.isArray(extraChildren) && extraChildren.length > 0;
      const shouldGuide =
        !hasCustomActions &&
        isLiveDataMode() &&
        /없음|미측정|미연결|미수집/.test(`${title || ""} ${body || ""}`) &&
        !/선택|조회 중/.test(String(title || ""));
      const guideRow = shouldGuide
        ? domEl(
            "div",
            { className: "cs-empty-actions toolbar-inline", style: "margin-top:6px" },
            domEl("button", {
              type: "button",
              className: "cs-btn cs-btn-sm",
              text: "샘플 체험",
              attrs: { "data-no-float-open": "true", "data-action-surface": "none" },
              on: { click: switchToSampleMode },
            }),
            domEl("a", {
              className: "cs-btn cs-btn-sm",
              href: "/settings/scope",
              attrs: { "data-action-surface": "navigate" },
              text: "관제 범위 · 초기 설정 확인",
            })
          )
        : null;
      return domEl(
        "div",
        { className: "cs-empty-state ops-unmeasured fdai-empty-elegant" },
        domEl("strong", { className: "cs-empty-title", text: title }),
        domEl("span", { className: "cs-empty-desc ops-muted", text: body }),
        ...(extraChildren || []),
        guideRow
      );
    }

    function setSelectOptions(selectEl, items, emptyLabel) {
      if (!selectEl) return;
      const frag = document.createDocumentFragment();
      if (!items || !items.length) {
        frag.appendChild(domEl("option", { value: "", text: emptyLabel || "수집된 항목 없음" }));
      } else {
        items.forEach((it) => {
          const attrs = { value: it.value, text: it.label };
          if (it.title) attrs.title = it.title;
          frag.appendChild(domEl("option", attrs));
        });
      }
      selectEl.replaceChildren(frag);
    }

    function captureDomClone(id) {
      const el = document.getElementById(id);
      return el ? el.cloneNode(true) : null;
    }

    function restoreDomClone(id, clonedNode) {
      const el = document.getElementById(id);
      if (!el || !clonedNode) return;
      const frag = document.createDocumentFragment();
      Array.from(clonedNode.childNodes).forEach((ch) => frag.appendChild(ch.cloneNode(true)));
      el.replaceChildren(frag);
    }

    function setHubBadge(id, text, ariaLabel) {
      const el = document.getElementById(id);
      if (!el) return;
      el.textContent = text;
      if (ariaLabel) el.setAttribute("aria-label", ariaLabel);
    }

    /* ---------------- HUMANIZATION & DEEP-LINK SELECTION HELPERS ---------------- */
    const OPS_ACTION_KO = {
      "remediate.tag-add": "리소스 태그 자동 보완",
      "remediate.action": "운영 복구 조치",
      "ops.scale-connection-pool": "DB 연결 풀 확장",
      "ops.flush-cache": "캐시 비우기 및 복구",
      "ops.inspect-oom-pod": "메모리 부족 파드 정밀 점검",
      "ops.tune-alert-evaluation": "알림 평가 임계·주기 조정",
      "net.allow-public-ip": "공용 IP 접근 허용 시도",
      "net.revoke-kv-temp-ip": "Key Vault 만료 임시 IP 회수",
      "provision.aks-outbound-observer": "비공개 AKS 관측 커넥터 배포",
      "obs.aks-pod-health": "AKS 파드 상태 관측",
      "upsert": "리소스 상태 갱신",
      "delete": "리소스 삭제 감지",
      "transition": "운영 상태 전이",
      "hil.requested": "담당자 승인 요청",
      "hil.approval": "담당자 승인 요청",
      "hil.approved": "담당자 승인 완료",
      "hil.rejected": "승인 요청 거절",
      "incident.open": "운영 장애 등록",
      "pantheon.deliberation.sealed": "에이전트 합의 기록 확정",
      "live-pulse": "실시간 관측 갱신",
    };

    const OPS_RESOURCE_KO = {
      "config_drift": "설정 기준 이탈",
      "container_restart": "컨테이너 반복 재시작",
      "vulnerable_dependency": "취약한 패키지 의존성",
      "resource.availability_state": "리소스 가용성 상태",
      "resource.operational_state": "리소스 운영 상태",
      "snapshot_interval_only": "스냅샷 주기 간격 관측",
      "activity-log": "활동 로그 수집기",
      "cost": "비용 거버넌스 수집기",
      "metrics": "메트릭 수집기",
      "inventory": "인벤토리 수집기",
      "ai-agent-telemetry-delta": "AI 에이전트 텔레메트리 수집기",
      "ai_agent_telemetry_delta": "AI 에이전트 텔레메트리 수집기",
      "collector_degraded": "수집기 점검 필요",
      "inventory-provider": "인벤토리 수집기",
      "azure-resource-health": "Azure 리소스 헬스",
      "interface": "네트워크 인터페이스 (NIC)",
      "network.interface": "네트워크 인터페이스 (NIC)",
      "networkinterfaces": "네트워크 인터페이스 (NIC)",
      "disk": "관리 디스크",
      "disks": "관리 디스크",
      "compute.disk": "관리 디스크",
      "subnet": "서브넷 (Subnet)",
      "subnets": "서브넷 (Subnet)",
      "network.subnet": "서브넷 (Subnet)",
      "compute.vm": "가상 머신 (VM)",
      "compute.vm-scale-set": "가상 머신 확장 집합 (VMSS)",
      "compute.container-app-job": "컨테이너 앱 작업",
      "compute.container-app": "컨테이너 앱",
      "network.load-balancer": "로드 밸런서",
      "load-balancer": "로드 밸런서",
      "network.public-ip": "공용 IP 주소",
      "network.nsg": "네트워크 보안 그룹 (NSG)",
      "network.vnet": "가상 네트워크 (VNet)",
      "kubernetes": "쿠버네티스 클러스터",
      "kubernetes.cluster.private-cluster": "비공개 AKS 클러스터",
      "private-cluster": "비공개 AKS 클러스터",
      "aks": "AKS 클러스터",
      "resilience": "복원력 (SRE)",
      "sre": "복원력 (SRE)",
      "security": "보안 · 변경 안전",
      "finops": "비용 거버넌스",
      "origin_thread": "원본 대화 스레드",
      "review-evaluation": "평가 임계치 재검토",
      "retain-protected": "보호 규칙 유지",
      "flapping": "일시 경보 반복 깜빡임",
      "protected": "보호 대상 규칙",
      "delivered": "전송 완료",
      "sent": "전송 완료",
      "closed": "정상 (닫힘)",
      "open": "차단 (열림)",
      "half_open": "재시도 (반열림)",
      "healthy": "정상",
      "degraded": "지연 · 성능 저하",
      "partial": "부분 관측",
      "unreachable": "연결 불가",
      "unavailable": "미수집",
      "unmeasured": "미수집",
      "pg-direct-access": "운영 데이터 저장소",
      "pg_direct_access": "운영 데이터 저장소",
      "configured": "구성됨",
      "active": "활성",
      "superseded": "이전 스냅샷",
      "disabled": "비활성",
      "complete": "완료",
      "completed": "완료",
      "succeeded": "성공",
      "failed": "실패",
      "waiting": "승인 대기",
      "running": "실행 중",
      "shadow": "감시 전용 (Shadow)",
      "enforce": "실제 적용 (Enforce)",
      "draft": "초안",
    };

    function hRes(raw) {
      const s = String(raw || "").trim();
      if (!s) return "관측 대상";
      const low = s.toLowerCase();
      if (OPS_RESOURCE_KO[low]) return OPS_RESOURCE_KO[low];
      if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.resourceType === "function") {
        const mapped = window.fdaiV1Humanize.resourceType(s);
        if (mapped && mapped !== s) return mapped;
      }
      if (low.includes("virtualmachines") || low.includes("compute/vm")) return "가상 머신 (VM)";
      if (low.includes("managedclusters") || low.includes("aks")) return "AKS 클러스터";
      if (low.includes("postgresql") || low.includes("postgres")) return "PostgreSQL 데이터베이스";
      if (low.includes("keyvault") || low.includes("key-vault")) return "Key Vault 보안 저장소";
      if (low.includes("containerapp")) return "컨테이너 앱";
      if (low.includes("storageaccount")) return "스토리지 계정";
      if (low.includes("networksecuritygroup") || low.includes("nsg")) return "네트워크 보안 그룹";
      return s;
    }

    function hAct(raw) {
      const s = String(raw || "").trim();
      if (!s) return "운영 이벤트";
      const low = s.toLowerCase();
      if (low === "provision.aks-outbound-observer") return "비공개 AKS 관측 커넥터 배포";
      if (low.includes("assign") && low.includes("identity")) return "관리 ID 자동 할당";
      if (low.startsWith("remediate.") && window.fdaiV1Humanize && typeof window.fdaiV1Humanize.remediationAction === "function") {
        const rem = window.fdaiV1Humanize.remediationAction(s);
        if (rem && rem !== s) return rem;
      }
      if (OPS_ACTION_KO[low]) return OPS_ACTION_KO[low];
      if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.action === "function") {
        const mapped = window.fdaiV1Humanize.action(s);
        if (mapped && mapped !== s) return mapped;
      }
      return OPS_RESOURCE_KO[low] || s;
    }

    function hSev(raw) {
      const s = String(raw || "").trim();
      if (!s) return "미측정";
      if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.severity === "function") {
        return window.fdaiV1Humanize.severity(s);
      }
      return hMode(s);
    }

    const PANTHEON_ACTOR_KO = {
      odin: "제어 루프 엔진 (Odin)",
      thor: "격리 실행기 (Thor)",
      forseti: "보안 감사 (Forseti)",
      huginn: "인벤토리 수집기 (Huginn)",
      heimdall: "관측 수집기 (Heimdall)",
      vidar: "효과 검증기 (Vidar)",
      var: "승인 중재 (Var)",
      bragi: "대화·보고 서술 (Bragi)",
      saga: "운영 이력 (Saga)",
      mimir: "원인 분석 (Mimir)",
      muninn: "자산 관계 저장소 (Muninn)",
      norns: "예측·선제 경보 (Norns)",
      njord: "비용 거버넌스 (Njord)",
      freyr: "변경 안전·영향 분석 (Freyr)",
      loki: "카오스 복원력 검증 (Loki)",
    };

    function hActor(raw) {
      const s = String(raw || "").trim();
      if (!s) return "FDAI 시스템";
      const low = s.toLowerCase();
      if (low === "system:control-loop" || low === "control-loop" || low === "fdai.core.control_loop") return "제어 루프 자동 요청";
      if (PANTHEON_ACTOR_KO[low]) return PANTHEON_ACTOR_KO[low];

      const tokens = low.split(/[^a-z0-9]+/).filter(Boolean);
      const tokenSet = new Set(tokens);

      // 1. Live runtime `fdai.pantheon.<agent>` and token-delimited 15-agent pantheon IDs
      const pantheonPrefixMatch = low.match(/^fdai\.pantheon\.([a-z0-9_-]+)/);
      if (pantheonPrefixMatch && PANTHEON_ACTOR_KO[pantheonPrefixMatch[1]]) {
        return PANTHEON_ACTOR_KO[pantheonPrefixMatch[1]];
      }
      for (const agentKey of Object.keys(PANTHEON_ACTOR_KO)) {
        if (agentKey === "var") {
          if (
            tokenSet.has("var") &&
            (tokenSet.has("pantheon") || tokenSet.has("fdai") || tokenSet.has("agent") || tokenSet.has("hil"))
          ) {
            return PANTHEON_ACTOR_KO.var;
          }
          continue;
        }
        if (tokenSet.has(agentKey)) return PANTHEON_ACTOR_KO[agentKey];
      }

      // 2. Live runtime `fdai.delivery.*` collectors & adapters
      if (low.startsWith("fdai.delivery.") || (tokenSet.has("fdai") && tokenSet.has("delivery"))) {
        if (tokenSet.has("inventory") || tokenSet.has("arg") || tokenSet.has("resourcegraph")) return "인벤토리 수집기 (Azure)";
        if (tokenSet.has("monitor") || tokenSet.has("metrics") || tokenSet.has("telemetry")) return "메트릭 수집기 (Azure Monitor)";
        if (tokenSet.has("kubernetes") || tokenSet.has("aks") || tokenSet.has("k8s")) return "쿠버네티스 수집기 (AKS)";
        if (tokenSet.has("cost") || tokenSet.has("finops") || tokenSet.has("billing")) return "비용 수집기 (FinOps)";
        if (tokenSet.has("security") || tokenSet.has("defender") || tokenSet.has("trivy") || tokenSet.has("codeql") || tokenSet.has("sast")) return "보안 스캔 수집기";
        if (tokenSet.has("activity") || tokenSet.has("audit") || tokenSet.has("log") || tokenSet.has("logs")) return "활동·감사 로그 수집기";
        if (tokenSet.has("notification") || tokenSet.has("teams") || tokenSet.has("slack") || tokenSet.has("email") || tokenSet.has("webhook")) return "알림 전송 어댑터";
        return "외부 관측 수집기 (Delivery)";
      }

      // 3. Core runtime modules (`fdai.core.*`, `fdai.operator`)
      if (low.startsWith("fdai.core.") || low === "fdai.operator") {
        if (tokenSet.has("hil")) return PANTHEON_ACTOR_KO.var;
        if (tokenSet.has("rca")) return PANTHEON_ACTOR_KO.mimir;
        if (tokenSet.has("operator")) return "운영자 서비스";
        return PANTHEON_ACTOR_KO.odin;
      }

      if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.actor === "function") {
        return window.fdaiV1Humanize.actor(s);
      }
      return s;
    }

    function hCleanParens(raw) {
      const s = String(raw || "");
      if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.cleanParens === "function") {
        return window.fdaiV1Humanize.cleanParens(s);
      }
      return s.replace(/\(([^()]*\([^()]+\)[^()]*)\)/g, "$1").replace(/([가-힣])\(([A-Za-z])/g, "$1 ($2");
    }

    function hSub(raw) {
      const s = String(raw || "").trim();
      if (!s || s === "미지정" || s === "-" || s === "\u2014") return s || "미지정";
      if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.shortSubscription === "function") {
        return window.fdaiV1Humanize.shortSubscription(s);
      }
      const m = s.match(/([0-9a-f]{8})-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/i);
      return m ? `구독 ${m[1]}…` : s;
    }

    function hShortRes(raw) {
      const s = String(raw || "").trim();
      if (!s) return "";
      if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.shortResourceId === "function") {
        return window.fdaiV1Humanize.shortResourceId(s);
      }
      return s;
    }

    function hCron(raw) {
      const s = String(raw || "").trim();
      if (!s) return "일정 미지정";
      const parts = s.split(/\s+/);
      if (parts.length === 5) {
        const [min, hr, dom, mon, dow] = parts;
        if (dom === "*" && mon === "*" && dow === "*") {
          const stepMin = min.match(/^\*\/(\d+)$/);
          if (stepMin && hr === "*") return `${stepMin[1]}분마다 반복`;
          const stepHr = hr.match(/^\*\/(\d+)$/);
          if (stepHr && (min === "0" || min === "00")) return `${stepHr[1]}시간마다 정각`;
          if (/^\d+$/.test(min) && /^\d+$/.test(hr)) {
            return `매일 ${String(hr).padStart(2, "0")}:${String(min).padStart(2, "0")} (UTC)`;
          }
        }
        const dowMap = { "0": "일요일", "1": "월요일", "2": "화요일", "3": "수요일", "4": "목요일", "5": "금요일", "6": "토요일", "7": "일요일" };
        if (dom === "*" && mon === "*" && dowMap[dow] && /^\d+$/.test(min) && /^\d+$/.test(hr)) {
          return `매주 ${dowMap[dow]} ${String(hr).padStart(2, "0")}:${String(min).padStart(2, "0")} (UTC)`;
        }
      }
      if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.cron === "function") {
        const out = window.fdaiV1Humanize.cron(s);
        if (out && out !== s) return out;
      }
      return s;
    }

    const OPS_WORKFLOW_SLUG_KO = {
      "blast-radius-gated-service-restart": "영향 반경 제한 서비스 재시작",
      "change-risk-gated-scale-in": "변경 위험 심사 축소",
      "alert-routing-change": "알림 라우팅 경로 변경",
      "architecture-review": "아키텍처 변경 안전 검토",
      "chaos-detection-validation": "카오스 탐지 정확도 검증",
      "deployment-release-request": "배포 릴리스 승인 요청",
      "dr-failover-drill": "재해 복구(DR) 페일오버 훈련",
      "operational-planning": "운영 계획 수립",
      "planned-vm-start-change": "계획된 가상 머신 시작 변경",
      "predictive-scale": "예측 기반 자동 확장",
      "scheduled-error-triage": "정기 오류 분류 점검",
      "scheduled-gpu-python-task": "정기 GPU Python 분석 작업",
      "security-kpi-followup": "보안 핵심 지표 후속 점검",
      "alert-evaluation-change": "알림 평가 기준 변경",
      "sre4sre-self-debug": "운영 제어 평면 자가 진단",
      "alert-notification-window-change": "알림 발송 시간 창 변경",
      "cost-rightsizing-review": "비용 적정화 검토",
      "configuration-baseline-reconcile": "설정 기준선 이탈 정합화",
      "incident-escalation-triage": "장애 에스컬레이션 분류",
      "inventory-reconciliation": "인벤토리 정합성 대사",
      "key-rotation-approval": "비밀 키 회전 승인 절차",
      "network-policy-hardening": "네트워크 보안 정책 강화",
      "pod-oom-recovery": "파드 메모리 초과 복구",
      "rollback-verification": "롤백 효과 독립 검증",
      "security-patch-triage": "보안 패치 우선순위 분류",
      "cve-feed-sync": "CVE 피드 실시간 동기화 (MSRC · KEV)",
      "tag-compliance-remediation": "필수 태그 기준 준수 보완",
    };

    function humanizeWorkflowSlug(slug) {
      const s = String(slug || "").trim();
      if (!s) return "자동화 워크플로";
      const low = s.toLowerCase();
      if (OPS_WORKFLOW_SLUG_KO[low]) return OPS_WORKFLOW_SLUG_KO[low];
      const tokenMap = {
        blast: "영향", radius: "반경", gated: "게이트", service: "서비스", restart: "재시작",
        change: "변경", risk: "위험", scale: "확장·축소", in: "축소", out: "확장",
        alert: "알림", routing: "라우팅", architecture: "아키텍처", review: "검토",
        chaos: "카오스", detection: "탐지", validation: "검증", deployment: "배포",
        release: "릴리스", request: "요청", cost: "비용", governance: "거버넌스",
        inventory: "인벤토리", snapshot: "스냅샷", analytics: "분석", security: "보안",
        patch: "패치", baseline: "기준선", drift: "이탈", incident: "장애",
        recovery: "복구", rollback: "롤백", compliance: "준수", tag: "태그",
        policy: "정책", backup: "백업", audit: "감사", health: "상태", check: "점검",
        reconcile: "정합화", reconciliation: "정합성 대사", sync: "동기화",
        workflow: "워크플로", automation: "자동화", pod: "파드", node: "노드",
        database: "데이터베이스", storage: "스토리지", network: "네트워크",
      };
      const parts = low.split(/[-_./\s]+/).filter(Boolean);
      const translated = parts.map((p) => tokenMap[p] || p);
      const hasKo = translated.some((t) => /[가-힣]/.test(t));
      return hasKo ? translated.join(" ") : s;
    }

    const OPS_PROBE_KO = {
      "catalog semantic runtime": "시맨틱 카탈로그 런타임",
      "catalog load": "카탈로그 적재 점검",
      "audit log write": "운영 이력 기록 점검",
      "audit hash chain": "운영 이력 해시 체인 점검",
      "postgres connectivity": "PostgreSQL 데이터베이스 연결",
      "database connectivity": "데이터베이스 연결 점검",
      "state store": "상태 저장소 연결 점검",
      "ontology graph": "온톨로지 그래프 적재 점검",
      "inventory snapshot": "인벤토리 스냅샷 정합성",
      "policy engine": "정책 평가 엔진 준비",
      "rule catalog": "규칙 카탈로그 적재",
      "entitlement": "라이선스 · 사용 권한 점검",
      "licensing": "라이선스 상태 점검",
      "event bus": "이벤트 버스 연결 점검",
      "redpanda": "이벤트 브로커 연결 점검",
      "llm provider": "AI 추론 공급자 연결",
      "model routing": "모델 라우팅 설정 점검",
      "rbac": "역할 기반 접근 제어(RBAC) 점검",
      "stewardship": "에이전트 스튜어드십 매핑",
      "telemetry": "텔레메트리 수집 파이프라인",
    };

    function humanizeProbeName(raw) {
      const s = String(raw || "").trim();
      if (!s) return "준비 점검 항목";
      const norm = s.toLowerCase().replace(/[_.-]+/g, " ").replace(/\s+/g, " ").trim();
      if (OPS_PROBE_KO[norm]) return OPS_PROBE_KO[norm];
      for (const [k, v] of Object.entries(OPS_PROBE_KO)) {
        if (norm.includes(k)) return v;
      }
      return hRes(s);
    }

    function humanizeIncidentText(raw, policyDefinitionId = "") {
      const s = String(raw || "").trim();
      if (!s) return "";
      const exact = {
        "Elevated container restart rate on monitored workload": "모니터링 대상 워크로드에서 컨테이너 반복 재시작 급증 감지",
        "Configuration baseline drift reconciled after inventory sync": "리소스 동기화 후 설정 기준선 이탈 자동 복구 완료",
        "Configuration drift verified and reconciled in shadow mode.": "관찰 모드에서 설정 기준선 이탈을 확인하고 정상화했습니다.",
        "change safety": "변경 안전",
        "change-safety": "변경 안전",
        "change_safety": "변경 안전",
      };
      if (exact[s]) return exact[s];
      if (/^Container restart threshold exceeded on\s+/i.test(s)) {
        const tgt = s.replace(/^Container restart threshold exceeded on\s+/i, "").replace(/\.$/, "");
        const leaf = leafResourceName(tgt.replace(/^resource:/i, ""));
        const kindKo = hRes(tgt);
        const label = leaf && kindKo && !kindKo.toLowerCase().includes(leaf.toLowerCase()) ? `${leaf} (${kindKo})` : (kindKo || leaf || tgt);
        return `${label} 대상에서 컨테이너 재시작 임계치를 초과했습니다.`;
      }
      if (/^Container restart loop observed above threshold/i.test(s)) {
        return "임계치를 초과한 컨테이너 반복 재시작 루프가 관측되었습니다.";
      }
      if (/^Configuration baseline drift reconciled/i.test(s)) {
        return "인벤토리 동기화 이후 설정 기준선 이탈이 정상 기준으로 정합화되었습니다.";
      }
      if (/^Verify daily inventory configuration baseline alignment/i.test(s)) {
        return "일일 인벤토리 설정 기준선 일치 여부를 점검하고 이탈 항목을 보고합니다.";
      }
      if (/^Inspect AKS cluster pod lifecycle/i.test(s)) {
        return "AKS 클러스터 파드 수명주기 이상 징후와 재시작 패턴을 점검합니다.";
      }
      if (/^Inventory and analyzer posture verified across\s+(\d+)\s+resources/i.test(s)) {
        const m = s.match(/(\d+)/);
        return `전체 ${m ? Number(m[1]).toLocaleString() : ""}개 리소스의 인벤토리 및 분석기 상태 점검을 완료했습니다.`;
      }
      // Strip trailing redundant scope/resource/count parentheses from incident headlines
      const stripped = s
        .replace(/\s*\(scope-[0-9a-f]{8,}\)\s*$/i, "")
        .replace(/\s*\(\d+\s+resources?\)\s*$/i, "")
        .replace(/\s*\((?:no_diagnostic_settings|no_private_endpoint|https_only_disabled)\)\s*(?:\([^)]+\))?\s*$/i, "")
        .trim();

      const AZURE_POLICY_DEF_KO = {
        "fc9b3da7-8347-4380-8e70-0a0361d8dedd": "Linux VM 컴퓨팅 보안 기준선 준수",
        "fc4d8e41-e223-45ea-9bf5-eada37891d87": "VM·VMSS 호스트 기반 암호화(EncryptionAtHost)",
        "fc5e4038-4584-4632-8c85-c0448d374b2c": "Azure Firewall 보호 구성",
        "013e242c-8828-4970-87b3-ab247555486d": "VM Azure Backup 백업 활성화",
        "090c7b07-b4ed-4561-ad20-e9075f3ccaff": "컨테이너 레지스트리(ACR) 취약점 평가",
        "13a6c84f-49a5-410a-b5df-5b880c3fe009": "Linux VM 신뢰할 수 있는 부팅(Trusted Boot)",
        "3ac7c827-eea2-4bde-acc7-9568cd320efa": "서버 시크릿 노출 점검",
        "501541f7-f7e7-4cd6-868c-4190fdad3ac9": "서버 취약점 평가 적용",
        "630c64f9-8b6b-4c64-b511-6544ceff6fd6": "Linux VM SSH 키 인증 강제",
        "6ba6d016-e7c3-4842-b8f2-4992ebc0d72d": "VM 내 SQL Server 취약점 평가 조치",
        "ae89ebca-1c92-4898-ac2c-9f63decb045c": "VM 게스트 구성(Guest Config) 확장 설치",
        "ca88aadc-6e2b-416c-9de2-5a0f01d1693f": "Linux 디스크 암호화 구성",
        "f85bf3e0-d513-442e-89c3-1784ad63382b": "VM 시스템 보안 업데이트 적용",
      };
      if (!window._fdaiAzurePolicyDefKo) window._fdaiAzurePolicyDefKo = AZURE_POLICY_DEF_KO;
      const knownPolicy = AZURE_POLICY_DEF_KO[String(policyDefinitionId || "").toLowerCase()];
      if (knownPolicy && /^Azure Policy NonCompliant:/i.test(s)) return opsUnmetPolicyKo(knownPolicy);
      if (/^Resolved:/i.test(s)) return opsRuleTitleKo(s, AZURE_POLICY_DEF_KO);

      const policyNonComp = s.match(/^Azure Policy NonCompliant:\s*([0-9a-f-]{8,36})(?:\s*\((\d+)\s+resources?\))?/i);
      if (policyNonComp) {
        const fullId = policyNonComp[1].toLowerCase();
        const shortId = fullId.slice(0, 8);
        const mapped = AZURE_POLICY_DEF_KO[fullId];
        return mapped ? opsUnmetPolicyKo(mapped) : `Azure Policy 정책 비준수 (${shortId}…)`;
      }

      // Common Microsoft Defender for Cloud & Azure security posture recommendations -> natural Korean
      const defenderExact = [
        [/^Microsoft Defender for Storage plan should be enabled with Malware Scanning and Sensitive Data Threat Detection/i, "스토리지용 Defender 플랜(악성코드 검사·민감 데이터 위협 탐지) 비활성화"],
        [/^Microsoft Defender for Storage(?: plan)? should be enabled/i, "스토리지용 Microsoft Defender 보호 플랜 비활성화"],
        [/^Microsoft Defender for servers should be enabled/i, "서버용 Microsoft Defender 보호 플랜 비활성화"],
        [/^Microsoft Defender for open-source relational databases should be enabled/i, "오픈소스 관계형 DB용 Defender 보호 플랜 비활성화"],
        [/^Microsoft Defender for Key Vault should be enabled/i, "Key Vault용 Microsoft Defender 보호 플랜 비활성화"],
        [/^Microsoft Defender for Containers should be enabled/i, "컨테이너용 Microsoft Defender 보호 플랜 비활성화"],
        [/^Microsoft Defender for App Service should be enabled/i, "App Service용 Microsoft Defender 보호 플랜 비활성화"],
        [/^Microsoft Defender for Resource Manager should be enabled/i, "Resource Manager용 Microsoft Defender 보호 플랜 비활성화"],
        [/^Microsoft Defender CSPM should be enabled/i, "Microsoft Defender CSPM(클라우드 보안 태세 관리) 비활성화"],
        [/^Microsoft Defender for SQL should be enabled for unprotected PostgreSQL flexible servers/i, "PostgreSQL 유연한 서버용 SQL Defender 미적용"],
        [/^Microsoft Defender for SQL should be enabled/i, "SQL용 Microsoft Defender 보호 플랜 비활성화"],
        [/^Secure transfer to storage accounts should be enabled/i, "스토리지 계정 보안 전송(HTTPS) 비활성화"],
        [/^Key Vault secrets should have an expiration date/i, "Key Vault 비밀 만료일 미설정"],
        [/^Managed identity should be enabled on web apps/i, "웹 앱 관리 ID(Managed Identity) 비활성화"],
        [/^Linux virtual machines should enable Azure Disk Encryption or EncryptionAtHost\.?/i, "Linux VM 디스크 암호화(ADE·호스트 암호화) 미적용"],
        [/^postgresql-server\.high-availability\s*[\u2014-]\s*/i, "PostgreSQL 서버 고가용성(HA) 비활성화"],
        [/^secret-store\.diagnostic-settings-required\s*[\u2014-]\s*/i, "Key Vault 진단 로그 설정 누락"],
        [/^object-storage\.private-endpoint\.required\s*[\u2014-]\s*/i, "스토리지 계정 프라이빗 엔드포인트 미구성"],
        [/^object-storage\.https-only\.required\s*[\u2014-]\s*/i, "스토리지 계정 HTTPS 전용 전송 비활성화"],
      ];
      const named = stripped.replace(/^Azure Policy NonCompliant:\s*/i, "");
      for (const [rx, ko] of defenderExact) {
        if (rx.test(named)) {
          // Preserve trailing resource name if present like "(kv-fdairh2610-release)" on non-scope titles
          const resTail = stripped.match(/\(([a-z0-9][a-z0-9._-]{2,})\)$/i);
          if (resTail && !/^scope-/i.test(resTail[1]) && !/^\d+\s+resources?$/i.test(resTail[1])) {
            return `${ko} · ${resTail[1]}`;
          }
          return ko;
        }
      }

      // Generic "Microsoft Defender for <X> should be enabled" fallback
      const defGen = stripped.match(/^Microsoft Defender for ([^|(]+?)(?:\s+plan)?\s+should be enabled/i);
      if (defGen) {
        return `${defGen[1].trim()}용 Microsoft Defender 보호 플랜 비활성화`;
      }

      const ruleTitle = opsRuleTitleKo(s, AZURE_POLICY_DEF_KO);
      if (ruleTitle) return ruleTitle;

      const ruleFrag = stripped.replace(/\bRule:\s*defender\.assessment\.([a-z0-9-]+)/gi, (_m, slug) => {
        const words = String(slug).split("-").filter(Boolean);
        if (words.length > 5 && words[words.length - 1].length <= 2) words.pop();
        return `Defender 보안 태세 규칙(${words.join(" ")})`;
      });
      if (ruleFrag !== stripped) return ruleFrag;
      return stripped;
    }

    function formatScopeLabelKo(raw) {
      const s = String(raw || "").trim();
      const m = s.match(/^scope-([0-9a-f]{6,})/i);
      if (m) return `구독 범위 (${m[1].slice(0, 8)})`;
      return s;
    }

    function parseIncidentSummaryParts(rawSummary, titleKo, resLabel, resourceCount) {
      const raw = String(rawSummary || "").trim();
      const parts = raw.split(/\s*\|\s*/).map((p) => p.trim()).filter(Boolean);
      let ruleId = "";
      let ruleLabelKo = "";
      let affectedText = "";
      for (const p of parts) {
        const rm = p.match(/^Rule:\s*(.+)$/i);
        if (rm) {
          ruleId = rm[1].trim();
          if (/^defender\.assessment\./i.test(ruleId)) ruleLabelKo = "Defender 보안 태세 점검";
          else if (/^azure-policy\./i.test(ruleId)) ruleLabelKo = `Azure Policy 정책 점검 (${ruleId.replace(/^azure-policy\./i, "").slice(0, 8)}…)`;
          else if (/^postgresql-server\.high-availability/i.test(ruleId)) ruleLabelKo = "PostgreSQL 고가용성(HA) 기준";
          else if (/^secret-store\.diagnostic-settings/i.test(ruleId)) ruleLabelKo = "Key Vault 진단 설정 기준";
          else if (/^object-storage\.private-endpoint/i.test(ruleId)) ruleLabelKo = "스토리지 프라이빗 엔드포인트 기준";
          else if (/^object-storage\.https-only/i.test(ruleId)) ruleLabelKo = "스토리지 HTTPS 전용 전송 기준";
          else ruleLabelKo = opsRuleNameKo(ruleId) || ruleId;
        }
        const am = p.match(/^Affected\s+resources?\s*\((\d+)\)\s*:\s*(.*)$/i);
        if (am) {
          const cnt = Number(am[1]) || resourceCount || 1;
          const target = formatScopeLabelKo(am[2].trim()) || resLabel;
          affectedText = `${cnt.toLocaleString()}개 대상 (${target})`;
        }
      }
      const hasPipe = parts.length > 1 || /\bRule:/i.test(raw) || /\bAffected\s+resources?/i.test(raw);
      const cntNum = Number(resourceCount) || 1;
      const cleanSummaryKo = hasPipe
        ? `${resLabel}에서 '${titleKo}' 항목이 탐지되었습니다. (영향 대상 ${cntNum.toLocaleString()}건${ruleLabelKo ? ` · ${ruleLabelKo}` : ""})`
        : (humanizeIncidentText(raw) || "실시간 운영 이력에서 확인된 운영 장애입니다.");
      return {
        summaryKo: cleanSummaryKo,
        ruleId,
        ruleLabelKo: ruleLabelKo || "실시간 운영·보안 관측 규칙",
        affectedText: affectedText || `${cntNum.toLocaleString()}개 대상 (${resLabel})`,
      };
    }

    function buildTablePager(totalRows, pageSize, currentPage, onPageChange, opts) {
      const totalPages = Math.max(1, Math.ceil(totalRows / pageSize));
      const safePage = Math.max(1, Math.min(totalPages, currentPage));
      if (typeof window.fdaiRenderTablePager === "function") {
        const host = document.createElement("div");
        window.fdaiRenderTablePager(host, {
          total: totalRows,
          page: safePage,
          pageSize,
          pageSizes: opts?.pageSizes,
          sticky: Boolean(opts?.sticky),
          ariaLabel: opts?.ariaLabel || "테이블 페이지 이동",
          scrollTarget: opts?.scrollTarget || (() => host.closest(".surface-card, .ops-wb-pane, .panel-view")?.querySelector(".ops-toolbar, table, .kanban-board") || host.previousElementSibling),
          onPageChange,
          onPageSizeChange: opts?.onPageSizeChange
        });
        return host;
      }
      const startIdx = totalRows ? (safePage - 1) * pageSize + 1 : 0;
      const endIdx = Math.min(totalRows, safePage * pageSize);
      const prevBtn = domEl("button", {
        type: "button",
        className: "cs-btn cs-btn-sm",
        text: "← 이전",
        attrs: safePage <= 1 ? { disabled: "disabled" } : {},
        on: { click: () => { if (safePage > 1) onPageChange(safePage - 1); } },
      });
      const nextBtn = domEl("button", {
        type: "button",
        className: "cs-btn cs-btn-sm",
        text: "다음 →",
        attrs: safePage >= totalPages ? { disabled: "disabled" } : {},
        on: { click: () => { if (safePage < totalPages) onPageChange(safePage + 1); } },
      });
      return domEl(
        "div",
        { className: "cs-table-pager", attrs: { "aria-label": "테이블 페이지 이동" } },
        domEl("span", {
          text: totalRows
            ? `표시 ${startIdx}–${endIdx} / 전체 ${totalRows.toLocaleString()}건 · ${safePage} / ${totalPages} 페이지`
            : "표시할 항목 0건",
        }),
        domEl(
          "div",
          { className: "cs-table-pager-controls" },
          prevBtn,
          domEl("span", { className: "ops-mono", text: `${safePage} / ${totalPages}` }),
          nextBtn
        )
      );
    }

    function hMode(raw) {
      const s = String(raw || "").trim();
      if (!s) return "미측정";
      const low = s.toLowerCase();
      if (OPS_RESOURCE_KO[low]) return OPS_RESOURCE_KO[low];
      if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.mode === "function") {
        return window.fdaiV1Humanize.mode(s);
      }
      return s;
    }

    function hTime(iso) {
      if (!iso) return "미측정";
      if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.timestamp === "function") {
        return window.fdaiV1Humanize.timestamp(iso);
      }
      return shortClock(iso);
    }

    function hRule(raw) {
      const s = String(raw || "").trim();
      if (!s) return "운영 정책 규칙";
      const stripped = s.replace(/^(rule:|analyzer:)/i, "");
      const known = opsRuleNameKo(stripped);
      if (known) return known;
      const requiredTag = stripped.match(/([a-z0-9_-]+)-tag\.required$/i);
      if (requiredTag) return `필수 ${requiredTag[1]} 태그 기준`;
      if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.ruleId === "function") {
        const mapped = window.fdaiV1Humanize.ruleId(stripped);
        if (mapped && mapped !== stripped && mapped !== stripped.replace(/[._-]+/g, " ")) return mapped;
      }
      const low = s.toLowerCase();
      if (low.includes("aks-outbound-connector") || low.includes("private-cluster-observer") || low.includes("kubernetes.cluster.private-cluster") || low.includes("private-cluster")) {
        return "비공개 AKS 클러스터 관측 커넥터 기준";
      }
      if (low.includes("managed-identity.assigned")) return "가상 머신 관리 ID 할당 기준";
      if (low.includes("container-restart-burst") || low.includes("container_restart")) return "컨테이너 반복 재시작 급증 기준";
      if (low.includes("postgres-storage-threshold")) return "PostgreSQL 스토리지 임계치 기준";
      if (low.includes("no_expired_ip_exception")) return "Key Vault 만료 방화벽 예외 금지 기준";
      if (low.includes("conn_saturation")) return "DB 연결 풀 포화 임계치 기준";
      if (low.includes("transient_latency")) return "캐시 일시 지연 기준";
      if (low.includes("probe_jitter")) return "AKS 헬스 프로브 중복 기준";
      if (low.includes("nightly_cpu")) return "야간 배치 CPU 경보 기준";
      const regoMatch = stripped.match(/^(?:policies\/)?(?:([a-z0-9_-]+)\/)*([a-z0-9_-]+)\.rego$/i);
      if (regoMatch) {
        const domainMap = {
          security: "보안 정책",
          cost: "비용 정책",
          finops: "비용 정책",
          resilience: "복원력 정책",
          sre: "복원력 정책",
          change: "변경 안전 정책",
          governance: "거버넌스 정책",
          compliance: "준수 정책",
          network: "네트워크 정책",
          aks: "AKS 정책",
          kubernetes: "쿠버네티스 정책",
        };
        const domKo = regoMatch[1] ? (domainMap[regoMatch[1].toLowerCase()] || "OPA 정책") : "OPA 정책";
        const stem = regoMatch[2].replace(/[_-]+/g, " ");
        return `${domKo} · ${stem}`;
      }
      return stripped.replace(/[._-]+/g, " ");
    }

    function hMetric(raw) {
      const s = String(raw || "").trim();
      if (!s) return "운영 지표";
      const clean = s.replace(/^metric:/i, "");
      const low = clean.toLowerCase();
      if (low.includes("container.restart") || low.includes("container_restart")) return "컨테이너 재시작 횟수";
      if (low.includes("cpu")) return "CPU 사용률";
      if (low.includes("memory") || low.includes("mem")) return "메모리 사용률";
      if (low.includes("latency")) return "응답 지연 시간";
      if (low.includes("error")) return "오류 발생률";
      if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.action === "function") {
        const mapped = window.fdaiV1Humanize.action(clean);
        if (mapped && mapped !== clean) return mapped;
      }
      return clean.replace(/[._-]+/g, " ");
    }

    function hRunName(raw) {
      const s = String(raw || "").trim();
      if (!s) return "운영 동기화 작업";
      const low = s.toLowerCase();
      if (low.startsWith("inventory.")) return "인벤토리 동기화 작업";
      if (low.startsWith("costrun:")) return "비용 거버넌스 분석 실행";
      if (low.startsWith("deploy-preflight:")) return "배포 환경 사전 점검";
      if (low === "arg") return "Azure Resource Graph 스냅샷";
      if (/^[0-9a-f]{8}-[0-9a-f]{4}-/i.test(s) || /^[0-9a-f]{24,}$/i.test(s)) return "스냅샷 동기화 실행";
      return hRes(s);
    }

    function hProbe(raw) {
      const s = String(raw || "").trim();
      if (!s) return "기동 준비 프로브";
      const low = s.toLowerCase();
      if (low.includes("audit") && low.includes("chain")) return "운영 이력 해시 체인 점검";
      if (low.includes("audit") && low.includes("append")) return "운영 이력 기록 점검";
      if (low.includes("postgres") || low.includes("database") || low.includes("state_store")) return "데이터베이스 연결 점검";
      if (low.includes("event") || low.includes("broker") || low.includes("redpanda")) return "이벤트 버스 연결 점검";
      if (low.includes("scope")) return "모니터링 유효 범위 점검";
      if (low.includes("inventory")) return "인벤토리 스냅샷 점검";
      if (low.includes("auth") || low.includes("entra") || low.includes("rbac")) return "인증·권한(RBAC) 점검";
      return s.replace(/[._:-]+/g, " ");
    }

    function hEvent(ev) {
      if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.eventSummary === "function") {
        return window.fdaiV1Humanize.eventSummary(ev || {});
      }
      const actionKo = hAct(ev?.action_kind || ev?.action);
      const actorKo = hActor(ev?.actor);
      const targetKo = hRes(ev?.target || ev?.resource_type);
      const modeKo = ev?.mode ? hMode(ev.mode) : "";
      return {
        title: targetKo && targetKo !== "관측 대상" ? `${targetKo}: ${actionKo}` : actionKo,
        actorKo,
        actionKo,
        targetKo,
        modeKo,
        description: `${actorKo}에서 ${targetKo} 대상으로 '${actionKo}' 작업을 처리했습니다.`,
        techRows: [],
      };
    }

    function mkSummaryCard(text) {
      return domEl("div", { className: "drawer-summary-card", text: String(text || "") });
    }

    function mkKvGrid(pairs) {
      const valid = (pairs || []).filter((p) => Array.isArray(p) && p[0]);
      if (!valid.length) return null;
      return domEl(
        "div",
        { className: "drawer-kv-grid" },
        ...valid.map(([k, v, fullTip]) => {
          const textVal = v == null || v === "" ? "-" : String(v);
          const tipVal = fullTip ? String(fullTip) : textVal;
          const isLong = textVal.length >= 24 || /[/:_]/.test(textVal);
          const needsTip = Boolean(fullTip) || textVal.includes("…") || textVal.length >= 24;
          return domEl(
            "div",
            { className: "drawer-kv-cell" },
            domEl("dt", { text: k }),
            domEl("dd", {
              className: isLong ? "insp-kv-wrap" : "",
              attrs: needsTip ? { "data-ut-tip": tipVal } : undefined,
              text: textVal,
            })
          );
        })
      );
    }

    function mkTechDetails(pairs) {
      const valid = (pairs || []).filter((p) => Array.isArray(p) && p[0] && p[1] != null && String(p[1]).trim() !== "");
      if (!valid.length) return null;
      return domEl(
        "details",
        { className: "drawer-tech-details" },
        domEl(
          "summary",
          null,
          domEl("span", { text: `추적 참조 ID (${valid.length}건)` }),
          domEl("span", { className: "drawer-tech-hint", text: "펼쳐서 확인" })
        ),
        domEl(
          "div",
          { className: "drawer-tech-list" },
          ...valid.map(([k, v]) => {
            const fullText = String(v);
            return domEl(
              "div",
              { className: "drawer-tech-row" },
              domEl("span", { text: k }),
              domEl("code", { className: "cell-mono insp-kv-wrap", attrs: { "data-ut-tip": fullText }, text: fullText })
            );
          })
        )
      );
    }

    function getUrlSelectedItem() {
      if (window.fdaiV1Selection && typeof window.fdaiV1Selection.getSelectedItem === "function") {
        return window.fdaiV1Selection.getSelectedItem() || "";
      }
      try {
        const sp = new URLSearchParams(location.search || "");
        for (const k of ["item", "seq", "corr", "incident", "hil", "rule", "resource_id", "resource", "id"]) {
          const v = (sp.get(k) || "").trim();
          if (v) return v;
        }
      } catch (_e) { window.__fdaiReportDiag?.("operations", _e); }
      return "";
    }

    function reflectSelectedItemUrl(itemId, opts = {}) {
      if (window.fdaiV1Selection && typeof window.fdaiV1Selection.setSelectedItem === "function") {
        window.fdaiV1Selection.setSelectedItem(itemId, Object.assign({ silent: true }, opts));
      }
    }

    function clearSelectedItemUrl() {
      if (window.fdaiV1Selection && typeof window.fdaiV1Selection.clearSelectedItem === "function") {
        window.fdaiV1Selection.clearSelectedItem({ silent: true });
      }
    }

    function buildPanelItemUrl(panelId, itemId) {
      const encodedItem = itemId ? encodeURIComponent(String(itemId)) : "";
      if (panelId === "onboarding" || panelId === "settings-scope") {
        return encodedItem
          ? `/settings/scope?item=${encodedItem}`
          : "/settings/scope";
      }
      if (panelId === "provision") {
        return encodedItem ? `/settings/provision?item=${encodedItem}` : "/settings/provision";
      }
      if (panelId === "conversation-delivery") {
        return encodedItem
          ? `/settings/integrations?tab=delivery&item=${encodedItem}`
          : "/settings/integrations?tab=delivery";
      }
      if (panelId === "automation-blueprints") {
        return encodedItem
          ? `/governance/automation-blueprints?item=${encodedItem}`
          : "/governance/automation-blueprints";
      }
      if (window.fdaiV1Selection && typeof window.fdaiV1Selection.buildItemUrl === "function") {
        return window.fdaiV1Selection.buildItemUrl(panelId, itemId);
      }
      const q = itemId ? `?item=${encodeURIComponent(String(itemId))}` : "";
      if (["audit", "trace", "rca", "browser-evidence", "conversation-search", "reports"].includes(panelId)) {
        return `/evidence/${panelId}${q}`;
      }
      if (["ontology", "rules", "scope", "architecture", "blast-radius", "promotion-gates", "change-policies", "knowledge", "workflow-builder", "github", "gitlab", "azure-devops"].includes(panelId)) {
        return `/governance/${panelId}${q}`;
      }
      if (["agents", "pantheon", "agent-activity"].includes(panelId)) {
        return `/agents/${panelId}${q}`;
      }
      if (["dashboard", "finops", "control-assurance"].includes(panelId)) {
        return `/overview/${panelId}${q}`;
      }
      if (panelId === "iam" || panelId === "settings-iam") {
        return `/settings/iam${q}`;
      }
      if (["general", "notifications", "models", "integrations", "mcp", "auth"].includes(panelId)) {
        return `/settings/${panelId}${q}`;
      }
      if (["labs", "assurance-twin"].includes(panelId)) {
        return `/labs/${panelId}${q}`;
      }
      if (panelId === "chat") {
        return `/chat${q}`;
      }
      return `/operations/${panelId}${q}`;
    }

    function buildAuditSearchUrl(query) {
      const q = String(query || "").trim();
      return q ? `/evidence/audit?q=${encodeURIComponent(q)}` : "/evidence/audit";
    }

    function isVerifiedAuditItemId(raw) {
      return normalizeAuditItemId(raw) !== "";
    }

    /** Audit search terms: a resource reference is searched by its own name, not by its full path. */
    function auditSearchTerm(raw) {
      const s = String(raw || "").trim();
      return s.includes("/") ? (s.split("/").filter(Boolean).pop() || s) : s;
    }

    function buildSafeAuditHref(rawId, fallbackQuery) {
      const id = String(rawId || "").trim();
      if (isVerifiedAuditItemId(id)) return buildPanelItemUrl("audit", normalizeAuditItemId(id));
      const q = auditSearchTerm(fallbackQuery ?? id);
      return buildAuditSearchUrl(q);
    }

    function buildSafeAuditLink(rawId, fallbackQuery, verifiedLabel) {
      const id = String(rawId || "").trim();
      if (isVerifiedAuditItemId(id)) {
        return { label: verifiedLabel || "운영 이력에서 보기 →", href: buildPanelItemUrl("audit", normalizeAuditItemId(id)) };
      }
      const q = auditSearchTerm(fallbackQuery ?? id);
      return q
        ? { label: "관련 운영 이력 검색 →", href: buildAuditSearchUrl(q) }
        : { label: "운영 이력 전체 보기 →", href: "/evidence/audit" };
    }

    function highlightItemEl(el) {
      if (!el) return;
      if (window.fdaiV1Selection && typeof window.fdaiV1Selection.focusItemElement === "function") {
        window.fdaiV1Selection.focusItemElement(el);
      } else {
        try { el.scrollIntoView({ block: "center", behavior: "smooth" }); } catch (_e) { window.__fdaiReportDiag?.("operations", _e); }
      }
    }

    function flashBtnFeedback(btn, okText = "복사됨 ✓", ms = 1800) {
      if (!btn || !(btn instanceof HTMLElement)) return;
      const orig = btn.dataset.origLabel || btn.textContent || "";
      if (!btn.dataset.origLabel) btn.dataset.origLabel = orig;
      if (btn._fbTimer) clearTimeout(btn._fbTimer);
      btn.textContent = okText;
      btn.classList.add("ops-btn-feedback-ok");
      btn._fbTimer = setTimeout(() => {
        btn.textContent = btn.dataset.origLabel || orig;
        btn.classList.remove("ops-btn-feedback-ok");
        btn._fbTimer = null;
      }, ms);
    }

    function saveOpsViewPref(key, val) {
      try {
        const cur = JSON.parse(window.sessionStorage.getItem("fdai-ops-view-prefs") || "{}");
        cur[key] = val;
        window.sessionStorage.setItem("fdai-ops-view-prefs", JSON.stringify(cur));
      } catch (_e) { window.__fdaiReportDiag?.("operations", _e); }
    }

    function loadOpsViewPref(key, fallback) {
      try {
        const cur = JSON.parse(window.sessionStorage.getItem("fdai-ops-view-prefs") || "{}");
        return Object.prototype.hasOwnProperty.call(cur, key) ? cur[key] : fallback;
      } catch (_e) {
        window.__fdaiReportDiag?.("operations", _e);
        return fallback;
      }
    }

    function opsMaskSecrets(val) {
      if (val === null || val === undefined) return val;
      if (typeof val === "string") {
        return val
          .replace(/(Bearer\s+)[A-Za-z0-9._~+/=-]{8,}/gi, "$1[REDACTED]")
          .replace(/((?:token|secret|password|apikey|api_key|connection_string|sas|sig)\s*[:=]\s*)([^\s,;'"&]+)/gi, "$1[REDACTED]");
      }
      if (Array.isArray(val)) return val.map(opsMaskSecrets);
      if (typeof val === "object") {
        const out = {};
        Object.keys(val).forEach((k) => {
          out[k] = /token|secret|password|passwd|private_key|api_key|apikey|authorization|dsn|connection_string/i.test(k)
            ? "[REDACTED]"
            : opsMaskSecrets(val[k]);
        });
        return out;
      }
      return val;
    }

    async function opsCopyJson(obj, label = "JSON", btn = null) {
      const safeObj = opsMaskSecrets(obj);
      if (typeof window.fdaiCopyJson === "function") {
        try {
          await window.fdaiCopyJson(safeObj, label);
          if (btn) flashBtnFeedback(btn, "복사됨 ✓", 1600);
          return;
        } catch (_e) {
          window.__fdaiReportDiag?.("operations", _e);
        }
      }
      const txt = JSON.stringify(safeObj, null, 2);
      if (typeof window.fdaiCopyText === "function") {
        try {
          await window.fdaiCopyText(txt, label);
          if (btn) flashBtnFeedback(btn, "복사됨 ✓", 1600);
          return;
        } catch (_e) {
          window.__fdaiReportDiag?.("operations", _e);
        }
      }
      try {
        if (navigator.clipboard && navigator.clipboard.writeText) {
          await navigator.clipboard.writeText(txt);
        }
        if (btn) flashBtnFeedback(btn, "복사됨 ✓", 1600);
        showToast(`${label} 복사 완료 (민감 정보 마스킹 적용)`);
      } catch (_e) {
        window.__fdaiReportDiag?.("operations", _e);
      }
    }

    function opsExportTableCsv(tbl, filename) {
      if (!tbl) return;
      if (typeof window.fdaiExportTableCsv === "function") {
        window.fdaiExportTableCsv(tbl, filename);
        return;
      }
      if (window.fdaiV1Table?.exportCsv) {
        window.fdaiV1Table.exportCsv(tbl, filename);
        return;
      }
      const csvLines = Array.from(tbl.querySelectorAll("tr")).map((tr) =>
        Array.from(tr.querySelectorAll("th, td"))
          .map((cell) => `"${String(cell.textContent || "").replace(/"/g, '""').trim()}"`)
          .join(",")
      );
      const blob = new Blob(["\uFEFF" + csvLines.join("\n")], { type: "text/csv;charset=utf-8;" });
      const url = URL.createObjectURL(blob);
      const a = domEl("a", { attrs: { href: url, download: filename } });
      document.body.appendChild(a);
      a.click();
      a.remove();
      setTimeout(() => URL.revokeObjectURL(url), 1000);
    }

    function opsHighlightNode(text, query) {
      const str = String(text ?? "");
      const q = String(query ?? "").trim();
      if (!q) return document.createTextNode(str);
      if (typeof window.fdaiHighlightText === "function") {
        try {
          const node = window.fdaiHighlightText(str, q);
          if (node instanceof Node) return node;
        } catch (_e) {
          window.__fdaiReportDiag?.("operations", _e);
        }
      }
      const frag = document.createDocumentFragment();
      const low = str.toLowerCase();
      const needle = q.toLowerCase();
      let cursor = 0;
      let idx = low.indexOf(needle, cursor);
      while (idx >= 0) {
        if (idx > cursor) frag.appendChild(document.createTextNode(str.slice(cursor, idx)));
        frag.appendChild(domEl("mark", { className: "ops-hl-mark", text: str.slice(idx, idx + q.length) }));
        cursor = idx + q.length;
        idx = low.indexOf(needle, cursor);
      }
      if (cursor < str.length) frag.appendChild(document.createTextNode(str.slice(cursor)));
      return frag;
    }

    function opsSetBusy(el, busy) {
      if (!el) return;
      if (typeof window.fdaiSetBusy === "function") {
        try { window.fdaiSetBusy(el, Boolean(busy)); return; } catch (_e) { window.__fdaiReportDiag?.("operations", _e); }
      }
      el.setAttribute("aria-busy", String(Boolean(busy)));
    }

    function opsPushActivity(action, detail) {
      if (typeof window.fdaiPushActivity === "function") {
        try {
          window.fdaiPushActivity({ domain: "operations", action, detail, at: new Date().toISOString() });
        } catch (_e) {
          window.__fdaiReportDiag?.("operations", _e);
        }
      }
    }

    function opsAttachColumnPicker(tableEl, hostEl, storageKey) {
      if (!tableEl || !hostEl || hostEl.dataset.colPickerReady === "1") return;
      hostEl.dataset.colPickerReady = "1";
      if (typeof window.fdaiAttachColumnPicker === "function") {
        try { window.fdaiAttachColumnPicker(tableEl, hostEl, storageKey); return; } catch (_e) { window.__fdaiReportDiag?.("operations", _e); }
      }
      const headers = Array.from(tableEl.querySelectorAll("thead th"));
      if (headers.length < 2) return;
      const details = domEl("details", { className: "cs-filter-collapse", attrs: { "data-no-float-open": "true" } });
      details.appendChild(domEl("summary", { attrs: { "data-action-surface": "menu" }, text: "컬럼 표시" }));
      const body = domEl("div", { className: "toolbar-inline", style: "flex-wrap:wrap;gap:6px;padding:6px 0" });
      headers.forEach((th, colIdx) => {
        const cb = domEl("input", { type: "checkbox" });
        cb.checked = true;
        cb.addEventListener("change", () => {
          const hide = !cb.checked;
          th.hidden = hide;
          tableEl.querySelectorAll("tbody tr").forEach((tr) => {
            const cell = tr.children[colIdx];
            if (cell) cell.hidden = hide;
          });
        });
        body.appendChild(domEl("label", { className: "ops-inline-flex", style: "font-size:12px;cursor:pointer" }, cb, document.createTextNode(th.textContent?.trim() || `열 ${colIdx + 1}`)));
      });
      details.appendChild(body);
      hostEl.replaceChildren(details);
    }

    const opsNotifiedKeys = new Set();
    function opsNotify(dedupeKey, level, title, body, link = "") {
      if (dedupeKey && opsNotifiedKeys.has(dedupeKey)) return;
      if (dedupeKey) opsNotifiedKeys.add(dedupeKey);
      if (window.fdaiNotifications && typeof window.fdaiNotifications.push === "function") {
        try {
          window.fdaiNotifications.push({ domain: "operations", level: level || "info", title, body, link, at: new Date().toISOString() });
        } catch (_e) {
          window.__fdaiReportDiag?.("operations", _e);
        }
      }
    }

    function opsExportJsonl(rows, filename, btn = null) {
      const safeRows = (Array.isArray(rows) ? rows : []).map((r) => opsMaskSecrets(r));
      try {
        if (typeof window.fdaiExportJsonl === "function") {
          window.fdaiExportJsonl(safeRows, filename);
        } else {
          const text = safeRows.map((r) => JSON.stringify(r)).join("\n");
          const blob = new Blob([text + (text ? "\n" : "")], { type: "application/x-ndjson;charset=utf-8;" });
          const url = URL.createObjectURL(blob);
          const a = domEl("a", { attrs: { href: url, download: filename } });
          document.body.appendChild(a);
          a.click();
          a.remove();
          setTimeout(() => URL.revokeObjectURL(url), 1000);
        }
        if (btn) flashBtnFeedback(btn, "내보냄 ✓", 1600);
        showToast(`${filename} (${safeRows.length}건) JSONL 내보내기 완료`);
      } catch (_e) {
        window.__fdaiReportDiag?.("operations", _e);
      }
    }

    async function opsExportBrief(title, lines, btn = null) {
      const md = [`# ${title}`, ...lines].join("\n");
      try {
        if (typeof window.fdaiExportExecutiveBrief === "function") {
          await window.fdaiExportExecutiveBrief({ title, body: md, domain: "operations" });
        } else if (typeof window.fdaiCopyText === "function") {
          await window.fdaiCopyText(md, title);
        } else if (navigator.clipboard?.writeText) {
          await navigator.clipboard.writeText(md);
        }
        if (btn) flashBtnFeedback(btn, "브리핑 완료 ✓", 1600);
        showToast(`${title} 요약을 준비했습니다.`);
      } catch (_e) {
        window.__fdaiReportDiag?.("operations", _e);
      }
    }

    function opsToggleFocusMode(btn = null) {
      let nextOn = false;
      try {
        if (window.fdaiFocusMode && typeof window.fdaiFocusMode.toggle === "function") {
          const res = window.fdaiFocusMode.toggle();
          nextOn = typeof res === "boolean" ? res : document.getElementById("fdaiShellRoot")?.getAttribute("data-focus-mode") === "1";
        } else {
          const root = document.getElementById("fdaiShellRoot");
          if (root) {
            nextOn = root.getAttribute("data-focus-mode") !== "1";
            if (nextOn) root.setAttribute("data-focus-mode", "1");
            else root.removeAttribute("data-focus-mode");
          }
        }
        if (btn instanceof HTMLElement) {
          btn.classList.toggle("is-active", nextOn);
          btn.setAttribute("aria-pressed", String(nextOn));
        }
        opsPushActivity("focus_mode", nextOn ? "on" : "off");
      } catch (_e) {
        window.__fdaiReportDiag?.("operations", _e);
      }
    }

    function opsFormatNumber(n) {
      const num = Number(n);
      if (!Number.isFinite(num)) return String(n ?? "-");
      if (typeof window.fdaiFormatNumber === "function") {
        try { return String(window.fdaiFormatNumber(num)); } catch (_e) { window.__fdaiReportDiag?.("operations", _e); }
      }
      return num.toLocaleString();
    }

    function opsFormatDurationMs(val) {
      if (val === null || val === undefined || val === "" || val === "-") return "-";
      const raw = String(val).trim();
      const numMatch = raw.match(/^([0-9,]+(?:\.[0-9]+)?)\s*ms$/i);
      const msNum = typeof val === "number" ? val : (numMatch ? Number(numMatch[1].replace(/,/g, "")) : NaN);
      if (!Number.isFinite(msNum)) return raw;
      if (typeof window.fdaiFormatDurationMs === "function") {
        try { return String(window.fdaiFormatDurationMs(msNum)); } catch (_e) { window.__fdaiReportDiag?.("operations", _e); }
      }
      return msNum >= 1000 ? `${(msNum / 1000).toFixed(2)}s` : `${Math.round(msNum)}ms`;
    }

    function opsPrintView(title) {
      try {
        opsPushActivity("print_view", title || "operations");
        if (typeof window.fdaiPrintView === "function") {
          window.fdaiPrintView({ title: title || "FDAI Operations" });
          return;
        }
        window.print();
      } catch (_e) {
        window.__fdaiReportDiag?.("operations", _e);
      }
    }

    function opsAddChecklist(title, meta = {}, btn = null) {
      const text = String(title || "").trim();
      if (!text) return;
      try {
        if (window.fdaiRunbookChecklist && typeof window.fdaiRunbookChecklist.add === "function") {
          window.fdaiRunbookChecklist.add({ domain: "operations", title: text, ...meta, at: new Date().toISOString() });
        } else {
          const key = "fdai-ops-runbook-checklist";
          const cur = JSON.parse(window.localStorage.getItem(key) || "[]");
          cur.unshift({ domain: "operations", title: text, done: false, ...meta, at: new Date().toISOString() });
          window.localStorage.setItem(key, JSON.stringify(cur.slice(0, 50)));
        }
        if (btn) flashBtnFeedback(btn, "체크리스트 추가됨 ✓", 1600);
        opsPushActivity("checklist_add", text);
        showToast(`운영 체크리스트에 추가했습니다: ${text}`);
      } catch (_e) {
        window.__fdaiReportDiag?.("operations", _e);
      }
    }

