  function plainKoreanUiText(raw) {
    if (raw == null) return "";
    let out = String(raw);
    if (!out) return out;
    if (out.trim() === "—") return out.replace("—", "-");
    for (let i = 0; i < PLAIN_KO_RULES.length; i += 1) {
      out = out.replace(PLAIN_KO_RULES[i][0], PLAIN_KO_RULES[i][1]);
    }
    if (out.includes("—")) {
      out = out.replace(/—/g, ": ");
    }
    return out;
  }

  const PLAIN_KO_SKIP_TAGS = new Set(["SCRIPT", "STYLE", "CODE", "PRE", "TEXTAREA", "INPUT", "NOSCRIPT"]);
  const PLAIN_KO_ATTRS = ["data-ut-title", "data-ut-body", "aria-label", "title", "placeholder"];

  function applyPlainKoreanDom(root) {
    if (isEnglishLocale()) return;
    const target = root || document.body;
    if (!target || typeof document.createTreeWalker !== "function") return;
    const walker = document.createTreeWalker(target, NodeFilter.SHOW_TEXT, {
      acceptNode(node) {
        const p = node.parentElement;
        if (!p) return NodeFilter.FILTER_REJECT;
        if (PLAIN_KO_SKIP_TAGS.has(p.tagName)) return NodeFilter.FILTER_REJECT;
        if (p.closest && p.closest("code, pre, .cs-code-block, [data-plain-ko-skip]")) {
          return NodeFilter.FILTER_REJECT;
        }
        return NodeFilter.FILTER_ACCEPT;
      },
    });
    let n;
    while ((n = walker.nextNode())) {
      const orig = n.nodeValue;
      if (!orig || !orig.trim()) continue;
      const next = plainKoreanUiText(orig);
      if (next !== orig) n.nodeValue = next;
    }
    if (target.nodeType === 1) {
      const els = target.querySelectorAll
        ? target.querySelectorAll("[data-ut-title],[data-ut-body],[aria-label],[title],[placeholder]")
        : [];
      for (let i = 0; i < els.length; i += 1) {
        const el = els[i];
        if (el.closest && el.closest("code, pre, .cs-code-block, [data-plain-ko-skip]")) continue;
        for (let j = 0; j < PLAIN_KO_ATTRS.length; j += 1) {
          const attr = PLAIN_KO_ATTRS[j];
          const val = el.getAttribute(attr);
          if (!val) continue;
          const next = plainKoreanUiText(val);
          if (next !== val) el.setAttribute(attr, next);
        }
      }
    }
    if (document.title && document.title.includes("—")) {
      document.title = document.title.replace(/\s*—\s*/g, " · ");
    }
  }

  let plainKoObserverStarted = false;
  let plainKoRaf = 0;
  const plainKoPendingRoots = new Set();
  function flushPlainKoreanPending() {
    plainKoRaf = 0;
    if (isEnglishLocale() || plainKoPendingRoots.size === 0) {
      plainKoPendingRoots.clear();
      return;
    }
    const batch = Array.from(plainKoPendingRoots);
    plainKoPendingRoots.clear();
    if (batch.length > 24) {
      applyPlainKoreanDom(document.body);
      return;
    }
    for (let i = 0; i < batch.length; i += 1) {
      const node = batch[i];
      if (!node || !node.isConnected) continue;
      if (node.nodeType === 1) {
        if (PLAIN_KO_SKIP_TAGS.has(node.tagName)) continue;
        if (node.closest && node.closest("code, pre, .cs-code-block, [data-plain-ko-skip]")) continue;
        applyPlainKoreanDom(node);
      } else if (node.nodeType === 3) {
        const p = node.parentElement;
        if (!p || PLAIN_KO_SKIP_TAGS.has(p.tagName)) continue;
        if (p.closest && p.closest("code, pre, .cs-code-block, [data-plain-ko-skip]")) continue;
        const orig = node.nodeValue;
        if (orig && orig.trim()) {
          const next = plainKoreanUiText(orig);
          if (next !== orig) node.nodeValue = next;
        }
      }
    }
  }
  function bootPlainKoreanDomObserver() {
    if (plainKoObserverStarted || !document.body) return;
    plainKoObserverStarted = true;
    applyPlainKoreanDom(document.body);
    if (typeof MutationObserver === "function") {
      const obs = new MutationObserver((records) => {
        if (isEnglishLocale()) return;
        for (let i = 0; i < records.length; i += 1) {
          const rec = records[i];
          const recTargetEl = rec.target && rec.target.nodeType === 1 ? rec.target : rec.target && rec.target.parentElement;
          if (recTargetEl && recTargetEl.closest && recTargetEl.closest('.chat-turn-agent[data-live="true"] [data-sse-prose]')) {
            continue;
          }
          if (rec.type === "childList" && rec.addedNodes.length > 0) {
            for (let j = 0; j < rec.addedNodes.length; j += 1) {
              const n = rec.addedNodes[j];
              if (n && (n.nodeType === 1 || n.nodeType === 3)) {
                plainKoPendingRoots.add(n);
              }
            }
          }
        }
        if (plainKoPendingRoots.size > 0 && !plainKoRaf) {
          plainKoRaf = window.requestAnimationFrame(flushPlainKoreanPending);
        }
      });
      obs.observe(document.body, { childList: true, subtree: true });
    }
  }

  window.fdaiV1Humanize = {
    resourceType: humanizeResourceType,
    action: humanizeAction,
    remediationAction: humanizeRemediationAction,
    ruleId: humanizeRuleId,
    actor: humanizeActor,
    mode: humanizeMode,
    severity: humanizeSeverity,
    tableName: humanizeTableName,
    timestamp: humanizeTimestamp,
    localClock: humanizeLocalClock,
    eventSummary: humanizeEventSummary,
    cron: humanizeCron,
    shortSubscription: humanizeShortSubscription,
    cleanParens,
    shortResourceId,
    objectType: humanizeObjectType,
    linkType: humanizeLinkType,
    workflowName: humanizeWorkflowName,
    plainKo: plainKoreanUiText,
    applyPlainKoDom: applyPlainKoreanDom,
  };

  function renderGlobalPulsePill(explicitSec) {
    const pill = ensureGlobalPulsePill();
    if (!pill) return;
    const lbl = document.getElementById("fdaiGlobalLivePulseLabel");
    const deltaDot = document.getElementById("fdaiGlobalLivePulseDelta");
    const refreshTip = () => {
      if (window.fdaiTip && typeof window.fdaiTip.refresh === "function") {
        window.fdaiTip.refresh(pill);
      }
    };
    const isLive = () => {
      const active = document.querySelector("[data-data-mode].is-active");
      return !active || active.getAttribute("data-data-mode") === "live";
    };
    if (!isLive()) {
      stopHeartbeatScrollLoop();
      pill.hidden = true;
      return;
    }
    pill.hidden = false;
    pill.setAttribute("aria-pressed", String(globalPulsePaused));
    if (globalPulsePaused) {
      setHeartbeatWaveState(pill, "paused");
      if (deltaDot) deltaDot.hidden = true;
      const rxAge = formatAgeKo(globalLastPulseRxAt);
      const pausedAge = globalLastPulseRxAt ? tUi(rxAge + " 마지막 갱신", "last updated " + rxAge) : tUi("일시정지", "Paused");
      const sr = "실시간 동기화 일시정지 · " + pausedAge;
      if (lbl) lbl.textContent = sr;
      pill.setAttribute("aria-label", sr);
      pill.setAttribute("data-ut-title", "실시간 동기화 일시정지");
      pill.setAttribute("data-ut-val", pausedAge);
      pill.setAttribute(
        "data-ut-body",
        globalLastPulseRxAt
          ? tUi(rxAge + "에 마지막으로 갱신되었습니다. 클릭하면 실시간 동기화를 재개합니다.", "Last updated " + rxAge + ". Click to resume live sync.")
          : "실시간 감지가 일시정지되었습니다. 클릭하면 실시간 동기화를 재개합니다."
      );
      pill.setAttribute("data-ut-meta", "클릭 시 실시간 동기화 재개");
      pill.setAttribute("data-ut-tone", "neutral");
      refreshTip();
      return;
    }
    if (!globalLastPulse) {
      setHeartbeatWaveState(pill, "connecting");
      if (deltaDot) deltaDot.hidden = true;
      const sr = "실시간 연결 확인 중";
      if (lbl) lbl.textContent = sr;
      pill.setAttribute("aria-label", sr);
      pill.setAttribute("data-ut-title", "실시간 연결 확인 중");
      pill.setAttribute("data-ut-val", "대기 중");
      pill.setAttribute("data-ut-body", "운영 원장 실시간 스트림(/api/v1/live/pulse)에 연결하는 중입니다.");
      pill.setAttribute("data-ut-meta", "4초 간격 자동 갱신 · 클릭 시 일시정지");
      pill.setAttribute("data-ut-tone", "neutral");
      refreshTip();
      return;
    }
    const measured = globalLastPulse.measurement_status === "measured" && !globalPulseOffline;
    if (!measured) {
      setHeartbeatWaveState(pill, "offline");
      if (deltaDot) deltaDot.hidden = true;
      const rxAge = formatAgeKo(globalLastPulseRxAt);
      const offAge = globalLastPulseRxAt ? tUi(rxAge + " 확인", "checked " + rxAge) : tUi("미연결", "not connected");
      const sr = "실시간 미연결 · " + offAge;
      if (lbl) lbl.textContent = sr;
      pill.setAttribute("aria-label", sr);
      pill.setAttribute("data-ut-title", "실시간 미연결");
      pill.setAttribute("data-ut-val", offAge);
      pill.setAttribute(
        "data-ut-body",
        "실시간 운영 원장 연결이 응답하지 않습니다. 연결 상태를 점검하거나 다시 시도해 주세요."
      );
      pill.setAttribute("data-ut-meta", "클릭 시 일시정지/재개");
      pill.setAttribute("data-ut-tone", "sre");
      refreshTip();
      return;
    }
    const anchorSec = prefersReducedMotion() && globalLastSignalSec
      ? globalLastSignalSec
      : (explicitSec || Math.floor(Date.now() / 1000));
    globalWaveRenderedSec = anchorSec;
    const wave = buildHeartbeatWavePath(anchorSec);
    setHeartbeatWaveState(pill, "live", wave);
    const seq = globalLastPulse.audit_latest_seq || 0;
    const age = formatAgeKo(globalLastPulseRxAt);
    const deltaAudit = Math.max(0, Number(globalLastPulse.delta_audit) || 0);
    const deltaWm = Math.max(0, Number(globalLastPulse.delta_watermark) || 0);
    const delta = deltaAudit + deltaWm;
    if (deltaDot) deltaDot.hidden = !(delta > 0 || wave.recentEvents > 0);
    const deltaTxt = delta > 0 ? (" · 새 기록 +" + delta + "건") : "";
    const recentSseTxt = wave.recentEvents > 0
      ? (" · 최근 " + PULSE_WAVE_BUCKETS + "초 SSE " + wave.recentEvents.toLocaleString() + "건")
      : (" · 최근 " + PULSE_WAVE_BUCKETS + "초 SSE 0건(연결 핑 정상)");
    const sr = "실시간 연결됨 · " + tUi(age + "에 갱신됨", "updated " + age) + deltaTxt + recentSseTxt;
    const srOut =
      window.fdaiV1I18n && typeof window.fdaiV1I18n.t === "function"
        ? window.fdaiV1I18n.t(sr)
        : sr;
    if (lbl) lbl.textContent = srOut;
    pill.setAttribute("aria-label", srOut);
    const lat = globalLastPulse.db_latency_ms != null ? (globalLastPulse.db_latency_ms + "ms") : "—";
    const resTotal = globalLastPulse.ontology_resources_total != null ? Number(globalLastPulse.ontology_resources_total).toLocaleString() : "—";
    const hil = globalLastPulse.hil_pending != null ? Number(globalLastPulse.hil_pending).toLocaleString() : "—";
    const rawTarget = (globalLastPulse.latest_event && globalLastPulse.latest_event.target) || "";
    const targetKo = rawTarget ? humanizeResourceType(rawTarget) : "운영 원장";
    const tLive = (v) =>
      window.fdaiV1I18n && typeof window.fdaiV1I18n.t === "function"
        ? window.fdaiV1I18n.t(String(v))
        : String(v);
    pill.setAttribute("data-ut-title", tLive("실시간 연결됨"));
    pill.setAttribute("data-ut-val", tUi(age + " 갱신", "Updated " + age));
    pill.setAttribute(
      "data-ut-body",
      tLive(tUi(age + "에 갱신되었습니다", "Updated " + age) + deltaTxt + recentSseTxt + " · 관측 리소스 " + resTotal + "개 · 승인 대기 " + hil + "건 · 최근 관측: " + targetKo)
    );
    pill.setAttribute("data-ut-meta", tLive("원장 #" + seq + " · DB 응답 " + lat + " · 클릭 시 일시정지/재개"));
    pill.setAttribute("data-ut-tone", "live");
    refreshTip();
  }

  function stopGlobalAgeTimer() {
    if (globalAgeTimer) {
      clearInterval(globalAgeTimer);
      globalAgeTimer = null;
    }
  }

  function startGlobalAgeTimer() {
    if (globalAgeTimer || document.visibilityState === "hidden") return;
    globalAgeTimer = setInterval(() => {
      if (globalWaveRafId) return;
      if (document.visibilityState === "hidden") {
        stopGlobalAgeTimer();
        return;
      }
      renderGlobalPulsePill();
    }, 1000);
  }

  function stopGlobalLivePulse() {
    stopHeartbeatScrollLoop();
    stopGlobalAgeTimer();
    if (globalPulseEs) {
      try { globalPulseEs.close(); } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("live", _e); }
      globalPulseEs = null;
    }
    if (globalAgeTimer) {
      clearInterval(globalAgeTimer);
      globalAgeTimer = null;
    }
    if (globalBeatTimer) {
      clearTimeout(globalBeatTimer);
      globalBeatTimer = null;
    }
  }

  function startGlobalLivePulse() {
    const isLive = () => {
      const active = document.querySelector("[data-data-mode].is-active");
      return !active || active.getAttribute("data-data-mode") === "live";
    };
    if (!isLive() || globalPulsePaused) {
      stopGlobalLivePulse();
      renderGlobalPulsePill();
      return;
    }
    ensureGlobalPulsePill();
    renderGlobalPulsePill();
    if (globalPulseEs || typeof window.EventSource !== "function") return;
    try {
      const es = new EventSource("/api/v1/live/pulse");
      es.addEventListener("pulse", (ev) => {
        try {
          const frame = JSON.parse(ev.data);
          const payload = frame && frame.kind === "delta"
            ? Object.assign({}, globalLastPulse || {}, frame)
            : frame;
          globalLastPulse = payload;
          globalLastPulseRxAt = Date.now();
          globalPulseErrorCount = 0;
          globalPulseOffline = false;
          const isMeasured = payload && payload.measurement_status === "measured";
          const deltaAudit = Math.max(0, Number(payload && payload.delta_audit) || 0);
          const deltaWm = Math.max(0, Number(payload && payload.delta_watermark) || 0);
          const deltaTotal = deltaAudit + deltaWm;
          if (isMeasured) {
            recordSseSignal({
              weight: deltaTotal,
              count: deltaTotal,
              isPing: true,
              source: "global-pulse",
              kind: "pulse",
              skipRender: true,
            });
          } else {
            markPulseDisconnected(Math.floor(Date.now() / 1000));
          }
          renderGlobalPulsePill();
          const pill = document.getElementById("fdaiGlobalLivePulse");
          if (pill && isMeasured) {
            triggerBeatFlash(pill, deltaTotal > 0);
          }
          window.dispatchEvent(new CustomEvent("fdai:live-pulse", { detail: payload }));
          for (const cb of pulseListeners) {
            try { cb(payload); } catch (_err) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("live", _err); }
          }
        } catch (_parseErr) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("live", _parseErr); }
      });
      es.onerror = () => {
        globalPulseErrorCount += 1;
        if (globalPulseErrorCount === 2 && typeof fetch === "function") {
          fetch("/api/v1/meta", {
            method: "GET",
            redirect: "manual",
            headers: { Accept: "application/json" }
          })
            .then((r) => {
              if (r && (r.status === 401 || r.type === "opaqueredirect")) {
                if (typeof window.__fdaiNotifyAuthExpired === "function") {
                  window.__fdaiNotifyAuthExpired();
                }
                stopGlobalLivePulse();
              }
            })
            .catch(() => {});
        }
        if (es.readyState === EventSource.CLOSED || globalPulseErrorCount >= 2) {
          globalPulseOffline = true;
          markPulseDisconnected(Math.floor(Date.now() / 1000));
        }
        renderGlobalPulsePill();
      };
      globalPulseEs = es;
      startGlobalAgeTimer();
      if (!window.__fdaiPulseUnloadHooked) {
        window.__fdaiPulseUnloadHooked = true;
        window.addEventListener("pagehide", stopGlobalLivePulse);
        window.addEventListener("beforeunload", stopGlobalLivePulse);
      }
    } catch (_err) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("live", _err); }
  }

  function onPulse(cb) {
    if (typeof cb !== "function") return () => {};
    pulseListeners.add(cb);
    if (globalLastPulse) {
      try { cb(globalLastPulse); } catch (_err) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("live", _err); }
    }
    return () => { pulseListeners.delete(cb); };
  }

  function triggerShimmerClass(el, cls, durationMs) {
    if (!el || !(el instanceof Element)) return;
    el.classList.remove("fdai-shimmer-border", "fdai-shimmer-bg", "fdai-shimmer-pulse");
    void el.offsetWidth;
    el.classList.add(cls);
    const ms = durationMs || 1200;
    if (el._fdaiShimmerTimer) clearTimeout(el._fdaiShimmerTimer);
    el._fdaiShimmerTimer = setTimeout(() => {
      el.classList.remove(cls);
      el._fdaiShimmerTimer = null;
    }, ms);
  }

  window.fdaiV1Shimmer = {
    border: (el, ms) => triggerShimmerClass(el, "fdai-shimmer-border", ms),
    bg: (el, ms) => triggerShimmerClass(el, "fdai-shimmer-bg", ms),
    pulse: (el, ms) => triggerShimmerClass(el, "fdai-shimmer-pulse", ms),
    markStreaming: (el, active) => {
      if (el && el instanceof Element) el.classList.toggle("fdai-live-streaming", Boolean(active));
    },
  };

  /* =========================================================================
     Global Bottom Ticker Bar (All Console v1 Pages)
     - 58+ curated & live-ledger messages, deduplicated across page transitions
     - Vertical slide-up every 5s, pause on hover/focus, compact recent-3 popover
     - Clickable links both inline and inside the hover popover
     ========================================================================= */
  const GLOBAL_TICKER_STATIC_CATALOG = [
    { id: "s01", priority: "highlight", badge: "실측 연동", tone: "live", text: "PostgreSQL 운영 DB와 직접 연동되었습니다. 미수집 항목은 0이나 예제 값으로 대체하지 않습니다." },
    { id: "s02", priority: "info", badge: "운영 원칙", tone: "live", text: "규칙 기반(T0)으로 반복 이벤트를 우선 처리하고, 잔여 모호성만 확인을 거쳐 AI(T1/T2)로 분석합니다.", href: "/governance/trust-routing", linkText: "신뢰 라우팅" },
    { id: "s03", priority: "info", badge: "안전 경계", tone: "sec", text: "모든 상태 변경은 담당자의 명시적 승인이나 사전 위임 없이는 실행되지 않으며, 미응답 항목은 자동 승인되지 않습니다.", href: "/operations/hil-queue", linkText: "승인 대기열" },
    { id: "s04", priority: "info", badge: "7대 안전장치", tone: "live", text: "모든 변경 조치에는 중단 조건·검증 롤백·영향 제한·사전 시뮬레이션·잠금·멱등키·2단계 감사가 적용됩니다.", href: "/overview/control-assurance", linkText: "안전 통제" },
    { id: "s05", priority: "info", badge: "관찰 우선", tone: "auto", text: "신규 자동화 기능은 관찰(Shadow) 모드로 시작하며, 승격 게이트 증거 또는 승인된 전환으로만 실행 단계에 진입합니다.", href: "/governance/promotion-gates", linkText: "승격 심사" },
    { id: "s06", priority: "info", badge: "역할 분리", tone: "human", text: "담당자 승인(Var)과 변경 실행(Thor)의 주체는 항상 분리 기록되어 단일 권한 오남용을 차단합니다.", href: "/agents/pantheon", linkText: "에이전트 구성" },
    { id: "s07", priority: "info", badge: "결과 검증", tone: "live", text: "API 호출 성공이나 요청 접수는 완료로 간주하지 않으며, 독립 관측으로 실제 효과를 검증합니다.", href: "/evidence/audit", linkText: "운영 이력" },
    { id: "s08", priority: "info", badge: "온톨로지", tone: "auto", text: "모든 리소스·관계·근거·조치는 표준 운영 온톨로지에 근거하며, 온톨로지는 의미를 검증하되 권한을 부여하지 않습니다.", href: "/governance/ontology", linkText: "온톨로지" },
    { id: "s09", priority: "info", badge: "인과 분리", tone: "sre", text: "시계열 상관관계와 원인은 엄격히 구분하며, 근거가 부족하거나 오래된 경우 추정 대신 보류·확인을 선택합니다.", href: "/evidence/rca", linkText: "원인 분석" },
    { id: "s10", priority: "info", badge: "시간축 안내", tone: "live", text: "대시보드 차트·툴팁·드로어 시각은 모두 브라우저 로컬 시간대 기준으로 통일되어 표시됩니다.", href: "/overview/dashboard", linkText: "대시보드" },
    { id: "s11", priority: "info", badge: "예측 영역", tone: "auto", text: "실측 예측 모델 결과가 없는 경우 미래(+5m) 예측 구간은 예제 점 없이 미측정 상태로 정직하게 비워둡니다." },
    { id: "s12", priority: "info", badge: "즉시 회수", tone: "sec", text: "이상 징후나 회귀가 감지되면 즉시 회수(Recall)와 자동 강등(Demotion)이 모든 운영자 예외보다 최우선 적용됩니다.", href: "/overview/control-assurance", linkText: "회수 현황" },
    { id: "s13", priority: "info", badge: "기록 위변조 점검", tone: "live", text: "운영 이력은 변경 불가 해시 체인으로 기록되어 사후 변조 점검과 타임라인 재생을 지원합니다.", href: "/evidence/audit", linkText: "운영 이력" },
    { id: "s14", priority: "info", badge: "단축키 팁", tone: "auto", text: "어느 화면에서나 Ctrl+K(⌘K)로 전체 메뉴를 빠르게 검색하고 Ctrl+J로 AI 운영 채팅을 열 수 있습니다." },
    { id: "s15", priority: "info", badge: "링크 공유", tone: "auto", text: "카드·행·산점도 항목을 선택하면 주소창에 고유 ?item= URL이 반영되어 팀원에게 동일 상태를 바로 공유할 수 있습니다." },
    { id: "s16", priority: "info", badge: "Live / Sample", tone: "live", text: "상단 Live / Sample 토글로 실제 PostgreSQL 운영 DB 화면과 교육용 예제 화면을 데이터 혼합 없이 전환할 수 있습니다." },
    { id: "s17", priority: "info", badge: "스코프 필터", tone: "auto", text: "구독·리소스 그룹 필터를 변경하면 대시보드 지표·관측 항목·시계열이 선택한 범위에 맞춰 즉시 재집계됩니다." },
    { id: "s18", priority: "info", badge: "영향 반경", tone: "sre", text: "변경 전 Blast Radius(영향 반경) 시뮬레이션으로 다운스트림 의존성과 동시 장애 위험을 사전에 확인하세요.", href: "/governance/blast-radius", linkText: "영향 반경" },
    { id: "s19", priority: "info", badge: "비용 거버넌스", tone: "auto", text: "미수집 과금·절감 지표는 0원으로 표시하지 않고 미측정으로 유지하며, 확인된 비용 항목만 집계합니다.", href: "/overview/cost-governance", linkText: "비용 거버넌스" },
    { id: "s20", priority: "info", badge: "AI 토큰 절감", tone: "live", text: "규칙 기반(T0) 비중이 높을수록 AI 추론 비용과 응답 지연이 동시에 감소합니다. 모델별 호출 분포를 점검하세요.", href: "/overview/llm-cost", linkText: "AI 모델 비용" },
    { id: "s21", priority: "info", badge: "관측 신선도", tone: "auto", text: "Heimdall 관측 수집기는 리소스 상태의 유효 시각·수집 시각·기록 시각을 분리해 신선도 저하를 즉시 알립니다.", href: "/overview/resources", linkText: "리소스 현황" },
    { id: "s22", priority: "info", badge: "보안 기준선", tone: "sec", text: "구성 드리프트와 보안 기준선 이탈 항목은 구성 기준선 화면에서 정책별 준수 상태와 근거를 함께 확인할 수 있습니다.", href: "/operations/configuration-baselines", linkText: "구성 기준선" },
    { id: "s23", priority: "info", badge: "취약점 위험", tone: "sec", text: "코드·컨테이너 취약점은 실제 노출 경로와 운영 중요도를 함께 평가해 우선순위를 산정합니다.", href: "/operations/vulnerability-risk", linkText: "취약점 위험" },
    { id: "s24", priority: "info", badge: "경보 품질", tone: "sre", text: "중복·노이즈 알림을 억제해 운영자에게 정말 확인이 필요한 신호만 전달합니다. 억제율은 경보 품질에서 확인하세요.", href: "/operations/alert-quality", linkText: "경보 품질" },
    { id: "s25", priority: "info", badge: "탐지 준비도", tone: "auto", text: "장애 시나리오별 탐지 규칙 커버리지와 미연결 텔레메트리 공백은 탐지 준비도 매트릭스에서 점검할 수 있습니다.", href: "/operations/detection-readiness", linkText: "탐지 준비도" },
    { id: "s26", priority: "info", badge: "에이전트 책임", tone: "human", text: "15개 고정 에이전트 역할마다 담당 운영자(Steward)가 지정되어 에스컬레이션과 인수인계 경로가 명확합니다.", href: "/agents/handover", linkText: "담당자 인수인계" },
    { id: "s27", priority: "info", badge: "이벤트 버스", tone: "auto", text: "권한이 수반되는 에이전트 협업은 직접 함수 호출 없이 스키마 검증된 이벤트 버스 pub/sub으로만 전달됩니다.", href: "/agents/agent-activity", linkText: "에이전트 활동" },
    { id: "s28", priority: "info", badge: "운영 성과", tone: "live", text: "자동 처리율·평균 인지 시간·안전 준수 추이는 운영 성과 화면에서 기간별로 비교할 수 있습니다.", href: "/overview/operating-outcomes", linkText: "운영 성과" },
    { id: "s29", priority: "info", badge: "영역별 현황", tone: "auto", text: "복원력(SRE)·변경 안전·비용 거버넌스·보안 4개 영역의 통합 상태는 영역별 현황에서 한눈에 확인할 수 있습니다.", href: "/overview/verticals", linkText: "영역별 현황" },
    { id: "s30", priority: "info", badge: "어드바이저", tone: "live", text: "Well-Architected 5대 축(안정성·보안·비용·운영·성능) 기반 개선 권고사항을 어드바이저 허브에서 검토하세요.", href: "/governance/rules?framework=adv-waf", linkText: "어드바이저" },
    { id: "s31", priority: "info", badge: "규칙 카탈로그", tone: "auto", text: "모든 정책 규칙은 조건·위험 등급·롤백 경로와 함께 버전 관리되며 규칙 카탈로그에서 즉시 조회할 수 있습니다.", href: "/governance/rules", linkText: "규칙 카탈로그" },
    { id: "s32", priority: "info", badge: "아키텍처 맵", tone: "auto", text: "서비스 간 의존 관계와 네트워크·데이터 계층 토폴로지는 아키텍처 맵에서 확대·탐색할 수 있습니다.", href: "/governance/architecture", linkText: "아키텍처 맵" },
    { id: "s33", priority: "info", badge: "스코프 경계", tone: "sec", text: "허용된 구독·리소스 그룹 경계 밖의 리소스는 읽기·변경 대상에서 자동 차단됩니다.", href: "/governance/scope", linkText: "스코프 설정" },
    { id: "s34", priority: "info", badge: "승인 만료 정책", tone: "human", text: "응답 기한이 지난 승인 요청은 자동 실행되지 않고 만료 처리되어 안전하게 종료됩니다.", href: "/operations/hil-queue", linkText: "승인 대기열" },
    { id: "s35", priority: "info", badge: "실시간 펄스", tone: "live", text: "상단 실시간 연결 배지를 클릭하면 SSE 실시간 동기화를 일시정지하거나 즉시 재개할 수 있습니다." },
    { id: "s36", priority: "info", badge: "심각도 기준", tone: "auto", text: "산점도 Y축은 임의 합성 점수가 아닌 실제 심각도 등급(관측·낮음·보통·높음·긴급)을 그대로 반영합니다." },
    { id: "s37", priority: "info", badge: "추적 로그", tone: "auto", text: "특정 사건의 제어 루프 전체 단계와 지연 분포는 분산 추적(Trace) 화면에서 구간별로 확인할 수 있습니다.", href: "/evidence/trace", linkText: "분산 추적" },
    { id: "s38", priority: "info", badge: "보고서 내보내기", tone: "auto", text: "경영진 요약 및 감사 제출용 증적 리포트는 보고서 화면에서 기간별로 생성할 수 있습니다.", href: "/evidence/reports", linkText: "보고서" },
    { id: "s39", priority: "info", badge: "워크플로 점검", tone: "auto", text: "승인 후 실행되는 자동화 워크플로와 사전 드라이런 결과는 워크플로 빌더에서 검증할 수 있습니다.", href: "/governance/workflow-builder", linkText: "워크플로" },
    { id: "s40", priority: "info", badge: "지식 베이스", tone: "auto", text: "런북·장애 대응 절차·아키텍처 문서는 지식 베이스에 인덱싱되어 원인 분석 시 근거로 인용됩니다.", href: "/governance/knowledge", linkText: "지식 베이스" },
    { id: "s41", priority: "info", badge: "대화 검색", tone: "auto", text: "과거 운영자 질의와 AI 판단 근거, 인용된 감사 원장 기록은 대화 검색 화면에서 다시 조회할 수 있습니다.", href: "/evidence/conversation-search", linkText: "대화 검색" },
    { id: "s42", priority: "info", badge: "스케줄러", tone: "auto", text: "주기적 인벤토리 동기화·기준선 점검·비용 집계 작업의 실행 상태는 스케줄러 실행 이력에서 확인하세요.", href: "/operations/scheduler-runs", linkText: "스케줄러 이력" },
    { id: "s43", priority: "info", badge: "백그라운드 작업", tone: "auto", text: "장기 실행되는 수집·분석·검증 파이프라인의 진행 상황과 실패 재시도 내역을 한곳에서 모니터링합니다.", href: "/operations/background-tasks", linkText: "백그라운드 작업" },
    { id: "s44", priority: "info", badge: "비밀 보호", tone: "sec", text: "자격 증명·토큰·고객 식별 정보는 콘솔 화면·로그·티커·채팅 출력에서 자동으로 제외됩니다." },
  ];

  const globalTickerEngine = (() => {
    const STORAGE_KEY = "fdai_v1_ticker_state_v1";
    const CACHE_KEY = "fdai_v1_ticker_dash_cache_v1";
    // 12 s dwell: 5 s rotation read as constant motion and was hard to finish reading.
    const TICKER_INTERVAL_MS = 12000;
    const PRIORITY_RANK = { critical: 0, warn: 1, highlight: 2, info: 3 };

    const seenIds = new Set();
    const priorityQueue = [];
    let recentHistory = [];
    let catalogCursor = 0;
    let currentMsg = null;
    let shownCount = 0;
    let poolDynamicIds = new Set();
    let totalPoolSize = GLOBAL_TICKER_STATIC_CATALOG.length + 14;
    let rotateTimer = null;
    let isHoverPaused = false;
    let mountedBar = null;
    let initialized = false;
    let dashboardIngested = false;

    function safeHref(url) {
      if (!url || typeof url !== "string") return "";
      const t = url.trim();
      // A message about a panel this edition turned off stays readable but carries no link.
      if (t.startsWith("/") && !/^\/[\t\r\n]*[\\/]/.test(t) && !window.fdaiIsHrefDisabled?.(t)) return t;
      return "";
    }

    // Position inside the current message pool. Ids seen in earlier pools (replaced live figures,
    // realtime events) must not push the counter to its maximum and pin it there.
    function countSeenInPool() {
      return GLOBAL_TICKER_STATIC_CATALOG.filter((it) => seenIds.has(it.id)).length
        + Array.from(poolDynamicIds).filter((id) => seenIds.has(id)).length;
    }

    function loadPersistedState() {
      try {
        const raw = window.sessionStorage.getItem(STORAGE_KEY);
        if (!raw) return;
        const parsed = JSON.parse(raw);
        if (Array.isArray(parsed.seenIds)) {
          parsed.seenIds.slice(-120).forEach((id) => {
            if (typeof id === "string" && id && id !== "boot:init") seenIds.add(id);
          });
        }
        if (Array.isArray(parsed.recentHistory)) {
          recentHistory = parsed.recentHistory
            .filter((it) => it && typeof it.id === "string" && typeof it.text === "string")
            .slice(0, 3);
        }
        if (typeof parsed.catalogCursor === "number" && Number.isFinite(parsed.catalogCursor)) {
          catalogCursor = Math.max(0, parsed.catalogCursor % GLOBAL_TICKER_STATIC_CATALOG.length);
        }
      } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("live", _e); }
    }

    function persistState() {
      try {
        window.sessionStorage.setItem(
          STORAGE_KEY,
          JSON.stringify({
            seenIds: Array.from(seenIds).slice(-120),
            recentHistory: recentHistory.slice(0, 3),
            catalogCursor,
          })
        );
      } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("live", _e); }
    }

    function toneClassFor(msg) {
      if (msg.badgeClass) return msg.badgeClass;
      if (msg.tone === "sec" || msg.priority === "critical") return "cs-badge tone-sec";
      if (msg.tone === "sre" || msg.priority === "warn") return "cs-badge tone-sre";
      if (msg.tone === "human") return "cs-badge tone-human";
      if (msg.tone === "live" || msg.priority === "highlight") return "cs-badge tone-live";
      return "cs-badge";
    }

    function setBadge(el, cls, label) {
      if (!el) return;
      el.className = cls;
      const dot = document.createElement("span");
      dot.className = "cs-dot";
      el.replaceChildren(dot, document.createTextNode(label || "운영 안내"));
    }

    function buildTickerShell(hostEl) {
      hostEl.classList.add("principle-bar", "fdai-global-ticker");
      hostEl.setAttribute("role", "note");
      hostEl.setAttribute("aria-label", "실측 연동 상태 및 운영 안내 티커");

      const badge = document.createElement("span");
      badge.className = "cs-badge tone-live fdai-ticker-badge";
      badge.id = hostEl.id === "ovBottomTickerBar" ? "ovBottomTickerBadge" : "fdaiGlobalTickerBadge";
      badge.dataset.tickerRole = "badge";
      setBadge(badge, "cs-badge tone-live fdai-ticker-badge", "실측 안내");

      const viewport = document.createElement("div");
      viewport.className = "fdai-ticker-viewport";
      viewport.tabIndex = 0;
      viewport.setAttribute("aria-label", "운영 안내 티커 (마우스를 올리면 최근 3건 표시 및 일시정지)");

      const track = document.createElement("div");
      track.className = "fdai-ticker-track";
      track.id = hostEl.id === "ovBottomTickerBar" ? "ovBottomTickerTrack" : "fdaiGlobalTickerTrack";
      track.dataset.tickerRole = "track";

      const item = document.createElement("span");
      item.className = "fdai-ticker-item";
      item.id = hostEl.id === "ovBottomTickerBar" ? "ovLiveStateText" : "fdaiGlobalTickerText";
      item.dataset.tickerRole = "text";
      item.textContent = "실시간 운영 원장에서 관측 상태를 확인하고 있습니다.";

      track.appendChild(item);
      viewport.appendChild(track);

      const right = document.createElement("span");
      right.className = "fdai-ticker-right";

      const counter = document.createElement("span");
      counter.className = "fdai-ticker-count";
      counter.id = hostEl.id === "ovBottomTickerBar" ? "ovBottomTickerCounter" : "fdaiGlobalTickerCounter";
      counter.dataset.tickerRole = "counter";
      counter.textContent = `1 / ${totalPoolSize}`;

      const nextBtn = document.createElement("button");
      nextBtn.type = "button";
      nextBtn.className = "fdai-ticker-next";
      nextBtn.id = hostEl.id === "ovBottomTickerBar" ? "ovBottomTickerNextBtn" : "fdaiGlobalTickerNextBtn";
      nextBtn.dataset.tickerRole = "next";
      nextBtn.setAttribute("aria-label", tUi("다음 운영 안내 메시지 보기", "Show next operations notice"));
      nextBtn.textContent = tUi("다음", "Next");

      right.append(counter, nextBtn);

      const popover = document.createElement("div");
      popover.className = "fdai-ticker-popover";
      popover.id = hostEl.id === "ovBottomTickerBar" ? "ovBottomTickerPopover" : "fdaiGlobalTickerPopover";
      popover.dataset.tickerRole = "popover";
      popover.setAttribute("role", "region");
      popover.setAttribute("aria-label", tUi("최근 운영 안내 3건", "Recent 3 operations notices"));

      const popHead = document.createElement("div");
      popHead.className = "fdai-ticker-pop-head";
      const popTitle = document.createElement("span");
      popTitle.textContent = tUi("최근 안내 (3건)", "Recent notices (3)");
      const popHint = document.createElement("span");
      popHint.textContent = tUi("클릭 이동 · 호버 일시정지", "Click to open · Hover to pause");
      popHead.append(popTitle, popHint);

      const popList = document.createElement("div");
      popList.className = "fdai-ticker-pop-list";
      popList.id = hostEl.id === "ovBottomTickerBar" ? "ovBottomTickerHistoryList" : "fdaiGlobalTickerHistoryList";
      popList.dataset.tickerRole = "history";

      popover.append(popHead, popList);
      hostEl.replaceChildren(badge, viewport, right, popover);
      return hostEl;
    }

    function ensureFallbackStyles() {
      if (document.querySelector('link[href*="fdai-console-shared.css"]')) return;
      if (document.getElementById("fdaiTickerFallbackStyle")) return;
      const st = document.createElement("style");
      st.id = "fdaiTickerFallbackStyle";
      st.textContent = [
        ".fdai-global-ticker{position:relative;display:grid;grid-template-columns:auto minmax(0,1fr) auto;align-items:center;gap:10px;padding:8px 16px;margin-top:16px;border-top:1px solid var(--line,#e5e7eb);background:var(--surface,#fff);font-size:12px;color:var(--text-soft,#4b5563);overflow:visible;z-index:25;}",
        ".fdai-ticker-viewport{overflow:hidden;min-width:0;min-height:22px;display:flex;align-items:center;}",
        ".fdai-ticker-track{display:flex;align-items:center;min-width:0;width:100%;}",
        ".fdai-ticker-item{display:inline-flex;align-items:center;gap:8px;min-width:0;max-width:100%;}",
        ".fdai-ticker-text{overflow:hidden;text-overflow:ellipsis;white-space:nowrap;min-width:0;}",
        ".fdai-ticker-right{display:inline-flex;align-items:center;gap:6px;white-space:nowrap;}",
        ".fdai-ticker-next{border:1px solid var(--line,#d1d5db);background:transparent;color:inherit;border-radius:999px;padding:2px 8px;font-size:12px;cursor:pointer;}",
        ".fdai-ticker-popover{position:absolute;left:0;bottom:100%;margin-bottom:4px;width:min(540px,calc(100vw - 40px));padding:6px 8px;border:1px solid var(--line,#d1d5db);border-radius:8px;background:var(--surface,#fff);box-shadow:0 8px 20px rgba(15,23,42,.13);display:grid;gap:4px;overflow:visible;opacity:0;transform:translateY(4px);pointer-events:none;transition:opacity .14s ease,transform .14s ease;z-index:65;}",
        ".fdai-ticker-popover::after{content:'';position:absolute;left:-16px;right:-16px;top:100%;height:18px;}",
        ".fdai-global-ticker:hover .fdai-ticker-popover,.fdai-global-ticker:focus-within .fdai-ticker-popover,.fdai-global-ticker.is-popover-open .fdai-ticker-popover{opacity:1;transform:translateY(0);pointer-events:auto;}",
        ".fdai-ticker-pop-head{display:flex;justify-content:space-between;font-size:12px;font-weight:600;}",
        ".fdai-ticker-pop-list{display:grid;gap:3px;max-height:none;overflow:visible;}",
        ".fdai-ticker-pop-item{display:grid;grid-template-columns:auto minmax(0,1fr) auto;align-items:center;gap:7px;padding:4px 7px;border:1px solid var(--line,#e5e7eb);border-radius:6px;text-decoration:none;color:inherit;font-size:12px;}",
        ".fdai-ticker-pop-text{overflow:hidden;text-overflow:ellipsis;white-space:nowrap;min-width:0;}",
        ".fdai-ticker-pop-item:hover .fdai-ticker-pop-text{white-space:normal;}",
      ].join("");
      document.head.appendChild(st);
    }

    function ensureMountedBar() {
      if (mountedBar && document.body.contains(mountedBar)) return mountedBar;
      ensureFallbackStyles();
      let target = document.getElementById("ovBottomTickerBar");
      if (!target) {
        const candidates = Array.from(document.querySelectorAll("#fdaiMain .principle-bar, .content-wrap > .principle-bar, #fdaiMain .footer-note, .content-wrap > .footer-note"));
        target = candidates.find((el) => !el.closest("[hidden]")) || candidates[0] || null;
      }
      if (!target) {
        const container = document.querySelector("#fdaiMain > .content-wrap") || document.getElementById("fdaiMain") || document.querySelector("main");
        if (!container) return null;
        target = document.createElement("div");
        target.id = "fdaiGlobalTickerBar";
        container.appendChild(target);
      }
      buildTickerShell(target);
      mountedBar = target;

      const pause = () => {
        isHoverPaused = true;
        if (rotateTimer) {
          window.clearTimeout(rotateTimer);
          rotateTimer = null;
        }
      };
      const resume = () => {
        isHoverPaused = false;
        scheduleNext();
      };
      let popoverCloseTimer = null;
      const openPopover = () => {
        if (popoverCloseTimer) {
          window.clearTimeout(popoverCloseTimer);
          popoverCloseTimer = null;
        }
        target.classList.add("is-popover-open");
        pause();
      };
      const scheduleClosePopover = () => {
        if (popoverCloseTimer) window.clearTimeout(popoverCloseTimer);
        popoverCloseTimer = window.setTimeout(() => {
          popoverCloseTimer = null;
          target.classList.remove("is-popover-open");
          resume();
        }, 260);
      };
      target.addEventListener("mouseenter", openPopover);
      target.addEventListener("mouseleave", scheduleClosePopover);
      const popEl = target.querySelector('[data-ticker-role="popover"]');
      if (popEl) {
        popEl.addEventListener("mouseenter", openPopover);
        popEl.addEventListener("mouseleave", scheduleClosePopover);
      }
      target.addEventListener("focusin", openPopover);
      target.addEventListener("focusout", (ev) => {
        if (!target.contains(ev.relatedTarget)) {
          target.classList.remove("is-popover-open");
          resume();
        }
      });
      const nextBtn = target.querySelector('[data-ticker-role="next"]');
      if (nextBtn) {
        nextBtn.addEventListener("click", () => {
          playNext();
        });
      }
      return mountedBar;
    }

    function scheduleNext() {
      if (rotateTimer) {
        window.clearTimeout(rotateTimer);
        rotateTimer = null;
      }
      if (isHoverPaused) return;
      // Reduced motion (OS or Console preference): no auto-rotation; "다음" still advances.
      const reducedMotion = document.documentElement.getAttribute("data-reduced-motion") === "true" ||
        Boolean(window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches);
      if (reducedMotion) return;
      rotateTimer = window.setTimeout(() => {
        rotateTimer = null;
        if (isHoverPaused) return;
        // Do not burn through messages while the tab is in the background.
        if (document.visibilityState === "hidden") { scheduleNext(); return; }
        playNext();
      }, TICKER_INTERVAL_MS);
    }

    function renderHistoryPopover() {
      const bar = ensureMountedBar();
      if (!bar) return;
      const list = bar.querySelector('[data-ticker-role="history"]');
      if (!list) return;
      const frag = document.createDocumentFragment();
      recentHistory.slice(0, 3).forEach((item, idx) => {
        const href = safeHref(item.href);
        const row = document.createElement(href ? "a" : "div");
        row.className = "fdai-ticker-pop-item";
        if (href) row.href = href;
        row.title = item.text;

        const bdg = document.createElement("span");
        setBadge(bdg, toneClassFor(item), item.badge || "운영 안내");

        const txt = document.createElement("span");
        txt.className = "fdai-ticker-pop-text"
          + (item.priority === "critical" ? " is-critical" : item.priority === "warn" ? " is-warn" : item.priority === "highlight" ? " is-highlight" : "");
        txt.textContent = item.text;

        const rightMeta = document.createElement("span");
        rightMeta.className = "fdai-ticker-pop-action";
        rightMeta.textContent = href ? `${item.linkText || "열기"} →` : (idx === 0 ? "현재" : (item.shownAt || ""));

        row.append(bdg, txt, rightMeta);
        frag.appendChild(row);
      });
      list.replaceChildren(frag);
    }

    function renderMessage(msg, recordSeen) {
      const bar = ensureMountedBar();
      if (!bar || !msg) return;
      currentMsg = msg;
      if (recordSeen !== false && msg.id && msg.id !== "boot:init") {
        seenIds.add(msg.id);
        const existingIdx = recentHistory.findIndex((h) => h.id === msg.id);
        if (existingIdx >= 0) recentHistory.splice(existingIdx, 1);
        recentHistory.unshift(Object.assign({}, msg, { shownAt: humanizeLocalClock(Date.now()) }));
        if (recentHistory.length > 3) recentHistory.length = 3;
        persistState();
      }
      shownCount = Math.min(totalPoolSize, Math.max(1, countSeenInPool()));
      renderHistoryPopover();

      const badge = bar.querySelector('[data-ticker-role="badge"]');
      const track = bar.querySelector('[data-ticker-role="track"]');
      const textEl = bar.querySelector('[data-ticker-role="text"]');
      const counter = bar.querySelector('[data-ticker-role="counter"]');

      if (badge) setBadge(badge, `${toneClassFor(msg)} fdai-ticker-badge`, msg.badge || "운영 안내");
      if (counter) counter.textContent = `${shownCount} / ${Math.max(totalPoolSize, shownCount)}`;
      if (textEl) {
        textEl.className = "fdai-ticker-item"
          + (msg.priority === "critical" ? " is-critical" : msg.priority === "warn" ? " is-warn" : msg.priority === "highlight" ? " is-highlight" : "");
        const txtSpan = document.createElement("span");
        txtSpan.className = "fdai-ticker-text";
        txtSpan.textContent = msg.text;
        textEl.replaceChildren(txtSpan);
        const href = safeHref(msg.href);
        if (href && msg.linkText) {
          const a = document.createElement("a");
          a.className = "fdai-ticker-link";
          a.href = href;
          a.textContent = `${msg.linkText} →`;
          textEl.appendChild(a);
        }
      }
      if (msg.priority === "critical") triggerShimmerClass(bar, "fdai-shimmer-pulse", 1150);
      else if (msg.priority === "warn" || msg.priority === "highlight") triggerShimmerClass(bar, "fdai-shimmer-border", 1050);

      if (track) {
        track.classList.remove("is-entering");
        void track.offsetWidth;
        track.classList.add("is-entering");
      }
      scheduleNext();
    }

    function enqueue(msg, interruptIfInfo) {
      if (!msg || !msg.id || !msg.text) return;
      if (seenIds.has(msg.id)) return;
      if (priorityQueue.some((q) => q.id === msg.id)) return;
      priorityQueue.push(msg);
      priorityQueue.sort((a, b) => (PRIORITY_RANK[a.priority] ?? 3) - (PRIORITY_RANK[b.priority] ?? 3));
      if (interruptIfInfo && !isHoverPaused && (!currentMsg || currentMsg.priority === "info" || currentMsg.id === "boot:init")) {
        playNext();
      }
    }

    function pullNextMessage() {
      while (priorityQueue.length) {
        const candidate = priorityQueue.shift();
        if (!seenIds.has(candidate.id)) return candidate;
      }
      const staticLen = GLOBAL_TICKER_STATIC_CATALOG.length;
      for (let tries = 0; tries < staticLen; tries += 1) {
        const item = GLOBAL_TICKER_STATIC_CATALOG[(catalogCursor + tries) % staticLen];
        if (!seenIds.has(item.id)) {
          catalogCursor = (catalogCursor + tries + 1) % staticLen;
          return item;
        }
      }
      GLOBAL_TICKER_STATIC_CATALOG.forEach((it) => seenIds.delete(it.id));
      catalogCursor = 0;
      return GLOBAL_TICKER_STATIC_CATALOG[0];
    }

    function playNext() {
      const next = pullNextMessage();
      if (next) renderMessage(next, true);
    }

    function fmtNum(v) {
      return typeof v === "number" && Number.isFinite(v) ? v.toLocaleString("ko-KR") : "미측정";
    }

    function ingestDashboardData(data) {
      if (!data) return;
      dashboardIngested = true;
      const activeMode = document.querySelector("[data-data-mode].is-active");
      if (activeMode && activeMode.getAttribute("data-data-mode") === "sample") return;

      const sig = data.signals || {};
      const posture = data.posture || {};
      const routing = data.routing || {};
      const byTier = routing.by_tier || {};
      const policyEsc = Number(posture.policy_escape_count || 0);
      const dynamicMsgs = [];

      if (policyEsc > 0) {
        dynamicMsgs.push({
          id: `live:policy-escape:${policyEsc}`,
          priority: "critical",
          badge: "긴급 · 정책 위반",
          tone: "sec",
          text: `안전 정책 위반 ${policyEsc}건이 감지되었습니다. 즉시 안전 통제 현황에서 회수(Recall) 및 감사 원장을 확인하세요.`,
          href: "/overview/control-assurance",
          linkText: "안전 통제",
        });
      } else if (typeof posture.event_count === "number") {
        dynamicMsgs.push({
          id: `live:policy-zero:${posture.event_count}`,
          priority: "highlight",
          badge: "안전 유지",
          tone: "live",
          text: `감사 원장 ${posture.event_count.toLocaleString()}건 전수 대조 결과 안전 정책 위반 0건 불변식이 정상 유지되고 있습니다.`,
          href: "/overview/control-assurance",
          linkText: "안전 통제",
        });
      }
      if (typeof sig.hil_pending_estimate === "number" && sig.hil_pending_estimate > 0) {
        dynamicMsgs.push({
          id: `live:hil-pending:${sig.hil_pending_estimate}`,
          priority: "warn",
          badge: "승인 필요",
          tone: "human",
          text: `운영자 확인이 필요한 사람 승인 요청 ${sig.hil_pending_estimate}건이 대기 중입니다. 승인 대기열에서 변경 내용을 검토하세요.`,
          href: "/operations/hil-queue",
          linkText: "승인 대기열",
        });
      }
      if (typeof sig.hil_expired === "number" && sig.hil_expired > 0) {
        dynamicMsgs.push({
          id: `live:hil-expired:${sig.hil_expired}`,
          priority: "warn",
          badge: "승인 만료",
          tone: "sre",
          text: `응답 시간 만료된 승인 요청이 누적 ${sig.hil_expired}건 있습니다. 반복 규칙은 자동화 승격 심사를 검토하세요.`,
          href: "/governance/promotion-gates",
          linkText: "승격 심사",
        });
      }
      if (typeof sig.open_incidents === "number" && sig.open_incidents > 0) {
        const latestInc = Array.isArray(data.incidents) && data.incidents[0];
        const incId = latestInc && latestInc.id ? String(latestInc.id) : "";
        dynamicMsgs.push({
          id: `live:open-incidents:${sig.open_incidents}:${incId}`,
          priority: "warn",
          badge: "진행 인시던트",
          tone: "sre",
          text: `진행 중인 운영 인시던트 ${sig.open_incidents}건이 추적 중입니다. 원인 분석과 최근 영향 범위를 확인하세요.`,
          href: incId && window.fdaiV1Selection ? window.fdaiV1Selection.buildItemUrl("incidents", incId) : "/operations/incidents",
          linkText: "인시던트",
        });
      }
      if (typeof sig.code_security_findings === "number" && sig.code_security_findings > 0) {
        dynamicMsgs.push({
          id: `live:code-sec:${sig.code_security_findings}`,
          priority: "warn",
          badge: "보안 경고",
          tone: "sec",
          text: `코드 보안 스캔에서 취약점 이슈 ${sig.code_security_findings.toLocaleString()}건이 검출되었습니다. 치명·높음 항목을 우선 분류하세요.`,
          href: "/operations/code-security",
          linkText: "보안 취약점",
        });
      }
      if (typeof data.uncollected_resource_count === "number" && data.uncollected_resource_count > 0) {
        dynamicMsgs.push({
          id: `live:uncollected:${data.uncollected_resource_count}`,
          priority: "highlight",
          badge: "미수집 분리",
          tone: "sre",
          text: `상태 미수집 리소스 ${data.uncollected_resource_count.toLocaleString()}개는 정상이나 0으로 합산하지 않고 별도 분리했습니다.`,
          href: "/overview/resources",
          linkText: "리소스 현황",
        });
      }
      if (typeof data.resource_count === "number") {
        const cov = typeof data.coverage_pct === "number" ? `${data.coverage_pct.toFixed(1)}%` : "미측정";
        dynamicMsgs.push({
          id: `live:inventory:${data.resource_count}:${cov}`,
          priority: "info",
          badge: "관측 현황",
          tone: "live",
          text: `전체 온톨로지 ${data.resource_count.toLocaleString()}개(Azure ${fmtNum(data.azure_resource_count)}개 · 관계 ${fmtNum(data.relationship_count)}개)를 커버리지 ${cov}로 상시 관측 중입니다.`,
          href: "/overview/resources",
          linkText: "리소스 현황",
        });
      }
      if (typeof posture.shadow_ratio_pct === "number") {
        dynamicMsgs.push({
          id: `live:posture:${posture.shadow_ratio_pct}:${posture.enforced_ratio_pct}`,
          priority: "info",
          badge: "자율 경계",
          tone: "auto",
          text: `현재 제어 자세는 관찰(Shadow) ${posture.shadow_ratio_pct}% · 실행(Enforced) ${posture.enforced_ratio_pct ?? 0}%입니다.`,
          href: "/overview/control-assurance",
          linkText: "안전 통제",
        });
      }
      if (typeof byTier.T0 === "number" || typeof byTier.T1 === "number") {
        const t0 = Number(byTier.T0 || 0);
        const t1 = Number(byTier.T1 || 0);
        const t2 = Number(byTier.T2 || 0);
        const total = t0 + t1 + t2;
        const t0Pct = total > 0 ? ((t0 / total) * 100).toFixed(1) : "0.0";
        dynamicMsgs.push({
          id: `live:tier:${t0}:${t1}:${t2}`,
          priority: "highlight",
          badge: "AI 비용 절감",
          tone: "live",
          text: `결정론 T0 규칙 ${t0}건(${t0Pct}%)을 토큰 0으로 처리했고, T1 경량 ${t1}건 · T2 심층 ${t2}건만 선별 호출했습니다.`,
          href: "/overview/llm-cost",
          linkText: "AI 모델 비용",
        });
      }
      if (typeof data.active_rules_count === "number") {
        dynamicMsgs.push({
          id: `live:rules:${data.active_rules_count}`,
          priority: "info",
          badge: "운영 규칙",
          tone: "auto",
          text: `활성 운영 규칙 ${data.active_rules_count.toLocaleString()}개가 상시 평가 중이며, 위험 관문 평가 ${fmtNum(sig.risk_gate_evaluations)}건이 기록되었습니다.`,
          href: "/governance/rules",
          linkText: "규칙 카탈로그",
        });
      }
      if (data.timeline_meta && data.timeline_meta.anchor_at && data.timeline_meta.has_recent_events === false) {
        dynamicMsgs.push({
          id: `live:quiet-window:${data.timeline_meta.anchor_at}`,
          priority: "info",
          badge: "실시간 감시",
          tone: "live",
          text: `최근 15분 신규 이상 이벤트 없이 정상 감시 중입니다. 마지막 원장 기록은 ${humanizeTimestamp(data.timeline_meta.anchor_at)}입니다.`,
          href: "/overview/dashboard",
          linkText: "대시보드",
        });
      }
      if (posture.audit_sample && typeof posture.audit_sample.row_count === "number") {
        dynamicMsgs.push({
          id: `live:audit-sample:${posture.audit_sample.row_count}`,
          priority: "info",
          badge: "원장 무결성",
          tone: "live",
          text: `추가 전용 감사 원장 ${posture.audit_sample.row_count.toLocaleString()}건이 연속 해시 체인으로 기록되어 사후 변조 없이 검증 가능합니다.`,
          href: "/evidence/audit",
          linkText: "감사 원장",
        });
      }

      totalPoolSize = GLOBAL_TICKER_STATIC_CATALOG.length + dynamicMsgs.length;
      poolDynamicIds = new Set(dynamicMsgs.map((m) => m.id));
      dynamicMsgs.forEach((m) => enqueue(m, false));
      if (!currentMsg || currentMsg.id === "boot:init") {
        playNext();
      } else {
        const bar = ensureMountedBar();
        const counter = bar && bar.querySelector('[data-ticker-role="counter"]');
        if (counter) counter.textContent = `${shownCount} / ${Math.max(totalPoolSize, shownCount)}`;
      }
    }

    function pushRealtimeEvent(evSum, seqNum) {
      if (!evSum || !evSum.title) return;
      const actorTxt = evSum.actorKo ? evSum.actorKo.replace(/\s*\(([^)]+)\)/g, " · $1") : tUi("운영 엔진", "Operations engine");
      enqueue({
        id: `live:rt:${seqNum || Date.now()}`,
        priority: "highlight",
        badge: tUi("새 기록 감지", "New event"),
        tone: "live",
        text: tUi(`실시간 새 이벤트 감지: ${evSum.title} (${actorTxt})`, `Live event detected: ${evSum.title} (${actorTxt})`),
        href: seqNum && window.fdaiV1Selection ? window.fdaiV1Selection.buildItemUrl("audit", `audit:${seqNum}`) : "/evidence/audit",
        linkText: tUi("운영 이력", "Operations History"),
      }, true);
    }

    async function hydrateFromBackgroundDashboard() {
      if (dashboardIngested) return;
      const activeMode = document.querySelector("[data-data-mode].is-active");
      if (activeMode && activeMode.getAttribute("data-data-mode") === "sample") return;
      try {
        const cachedRaw = window.sessionStorage.getItem(CACHE_KEY);
        if (cachedRaw) {
          const cached = JSON.parse(cachedRaw);
          if (cached && cached.ts && (Date.now() - cached.ts) < 30000 && cached.data) {
            ingestDashboardData(cached.data);
            return;
          }
        }
      } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("live", _e); }
      try {
        const data = await fetchJsonSafe("/api/v1/overview/dashboard?subscription=all&window=15m");
        if (data && data.measurement_status !== "error") {
          try {
            window.sessionStorage.setItem(CACHE_KEY, JSON.stringify({ ts: Date.now(), data }));
          } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("live", _e); }
          if (!dashboardIngested) ingestDashboardData(data);
        }
      } catch (_err) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("live", _err); }
    }

    function init() {
      if (initialized) return;
      initialized = true;
      loadPersistedState();
      const bar = ensureMountedBar();
      if (!bar) return;

      if (recentHistory.length > 0) {
        renderMessage(recentHistory[0], false);
      } else {
        playNext();
      }

      window.addEventListener("fdai:live-pulse", (ev) => {
        const p = ev && ev.detail;
        if (!p || p.measurement_status !== "measured") return;
        if ((p.delta_audit || 0) > 0 && p.latest_event) {
          const evSum = humanizeEventSummary(p.latest_event);
          pushRealtimeEvent(evSum, p.latest_event.seq || p.audit_latest_seq);
        }
      });

      window.setTimeout(() => {
        if (!dashboardIngested && location.pathname === "/overview/dashboard") {
          hydrateFromBackgroundDashboard();
        }
      }, 750);
    }

    return {
      init,
      enqueue,
      ingestDashboardData,
      pushRealtimeEvent,
      playNext,
      getCatalogSize: () => totalPoolSize,
    };
  })();

  window.fdaiV1Ticker = globalTickerEngine;

  function bootGlobalLiveSubscriptions() {
    hydrateGlobalSubscriptionSelects().catch(() => {});
    startGlobalLivePulse();
    globalTickerEngine.init();
    document.addEventListener("click", (ev) => {
      const btn = ev.target && ev.target.closest ? ev.target.closest("[data-data-mode]") : null;
      if (btn) {
        setTimeout(() => {
          hydrateGlobalSubscriptionSelects().catch(() => {});
          startGlobalLivePulse();
        }, 40);
      }
    });
    window.addEventListener("fdai:locale-change", () => {
      try {
        renderGlobalPulsePill();
      } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("live", _e); }
      hydrateGlobalSubscriptionSelects().catch(() => {});
    });
    window.addEventListener("fdai:data-mode-change", () => {
      hydrateGlobalSubscriptionSelects().catch(() => {});
      startGlobalLivePulse();
    });
    window.addEventListener("fdai:live-pulse", () => {
      try {
        window.dispatchEvent(new CustomEvent("fdai:connection-state", { detail: { state: "online" } }));
        if (window.fdaiRelTime && typeof window.fdaiRelTime.refresh === "function") window.fdaiRelTime.refresh();
      } catch (_e) {}
    });
    document.addEventListener("visibilitychange", () => {
      if (document.visibilityState === "hidden") {
        stopHeartbeatScrollLoop();
        stopGlobalAgeTimer();
        if (globalPulseEs) {
          try { globalPulseEs.close(); } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("live", _e); }
          globalPulseEs = null;
        }
      } else {
        renderGlobalPulsePill();
        syncHeartbeatScrollLoop();
        startGlobalLivePulse();
      }
    });
    window.addEventListener("fdai:session-restored", () => {
      if (document.visibilityState === "hidden") return;
      stopGlobalLivePulse();
      syncHeartbeatScrollLoop();
      startGlobalLivePulse();
    });
    window.addEventListener("beforeunload", stopGlobalLivePulse);
    window.addEventListener("pagehide", stopGlobalLivePulse);
  }
  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", () => {
      bootGlobalLiveSubscriptions();
      bootPlainKoreanDomObserver();
    });
  } else {
    bootGlobalLiveSubscriptions();
    bootPlainKoreanDomObserver();
  }

  // Component-First Action Affordance Primitive ([data-action-surface]) — Single SSOT across all domains + /components
  const ACTION_SURFACE_META = {
    sidebar: {
      pos: "trailing",
      haspopup: "dialog",
      metaKo: "우측 사이드바 열기 · 현재 화면 유지",
      metaEn: "Opens right sidebar · stays on current view",
      bodyKo: "현재 화면을 유지한 채 우측 상세 사이드바를 엽니다.",
      bodyEn: "Opens the detail sidebar on the right without leaving this page.",
    },
    modal: {
      pos: "trailing",
      haspopup: "dialog",
      metaKo: "모달 창 열기 · 확인/입력 팝업",
      metaEn: "Opens modal dialog · confirmation or input",
      bodyKo: "현재 화면 위에 중앙 모달 창을 열어 확인 또는 입력을 진행합니다.",
      bodyEn: "Opens a centered modal dialog above the current page.",
    },
    "modal-expand": {
      pos: "trailing",
      haspopup: "dialog",
      metaKo: "모달 창 열기 (확대 보기형 비교안)",
      metaEn: "Opens modal dialog (expand-icon variant)",
      bodyKo: "모달 창 아이콘 B안(확대 팝업) 표본입니다.",
      bodyEn: "Alternative expand-style modal dialog icon specimen.",
    },
    external: {
      pos: "trailing",
      haspopup: null,
      metaKo: "새 브라우저 탭 열기 · 외부 페이지",
      metaEn: "Opens external page in a new browser tab",
      bodyKo: "현재 콘솔을 유지하고 새 브라우저 탭에서 외부 문서를 엽니다.",
      bodyEn: "Opens the linked destination in a new browser tab.",
    },
    navigate: {
      pos: "trailing",
      haspopup: null,
      metaKo: "콘솔 내 다른 화면으로 이동",
      metaEn: "Navigates to another Console view",
      bodyKo: "현재 화면을 떠나 지정된 콘솔 메뉴 화면으로 이동합니다.",
      bodyEn: "Navigates within the Console to the linked view.",
    },
    menu: {
      pos: "trailing",
      haspopup: "menu",
      metaKo: "하위 메뉴 펼치기",
      metaEn: "Toggles dropdown menu",
      bodyKo: "추가 선택 항목이나 세부 필터 메뉴를 아래로 펼칩니다.",
      bodyEn: "Expands additional choices or filter options in a dropdown menu.",
    },
    download: {
      pos: "leading",
      haspopup: null,
      metaKo: "파일 다운로드 · 운영 리소스 미변경",
      metaEn: "Downloads a file · no resource changes",
      bodyKo: "현재 데이터를 로컬 파일로 내려받습니다. 운영 리소스는 변경하지 않습니다.",
      bodyEn: "Saves the current data as a local file without modifying resources.",
    },
    copy: {
      pos: "leading",
      haspopup: null,
      metaKo: "클립보드 복사 · 상태 미변경",
      metaEn: "Copies to clipboard · no state changes",
      bodyKo: "표시된 텍스트·코드·링크를 클립보드에 복사합니다.",
      bodyEn: "Copies the displayed text, code, or link to the clipboard.",
    },
    chat: {
      pos: "leading",
      haspopup: "dialog",
      metaKo: "채팅 패널 열기 · 현재 맥락 자동 전달",
      metaEn: "Opens chat panel · attaches current context",
      bodyKo: "선택한 항목의 맥락을 담아 채팅 패널을 엽니다.",
      bodyEn: "Opens the chat panel with the current item context attached.",
    },
  };

  function createActionSvg(kind) {
    const NS = "http://www.w3.org/2000/svg";
    const svg = document.createElementNS(NS, "svg");
    svg.setAttribute("viewBox", "0 0 16 16");
    svg.setAttribute("width", "14");
    svg.setAttribute("height", "14");
    svg.setAttribute("fill", "none");
    svg.setAttribute("stroke", "currentColor");
    svg.setAttribute("stroke-width", "1.6");
    svg.setAttribute("stroke-linecap", "round");
    svg.setAttribute("stroke-linejoin", "round");
    svg.setAttribute("aria-hidden", "true");
    const add = (tag, attrs) => {
      const el = document.createElementNS(NS, tag);
      Object.keys(attrs).forEach((k) => el.setAttribute(k, attrs[k]));
      svg.appendChild(el);
      return el;
    };
    if (kind === "sidebar") {
      add("rect", { x: "2", y: "2.5", width: "12", height: "11", rx: "2" });
      add("rect", { x: "10", y: "2.5", width: "4", height: "11", rx: "1", fill: "currentColor", "fill-opacity": "0.22", stroke: "none" });
      add("line", { x1: "10", y1: "2.5", x2: "10", y2: "13.5" });
    } else if (kind === "modal") {
      add("rect", { x: "2", y: "2.5", width: "12", height: "11", rx: "2" });
      add("line", { x1: "2", y1: "6", x2: "14", y2: "6" });
      add("rect", { x: "5", y: "8", width: "6", height: "3.2", rx: "0.8", fill: "currentColor", "fill-opacity": "0.2", "stroke-width": "1.2" });
    } else if (kind === "modal-expand") {
      add("polyline", { points: "9.5 2.5 13.5 2.5 13.5 6.5" });
      add("line", { x1: "9.2", y1: "6.8", x2: "13.5", y2: "2.5" });
      add("polyline", { points: "6.5 13.5 2.5 13.5 2.5 9.5" });
      add("line", { x1: "6.8", y1: "9.2", x2: "2.5", y2: "13.5" });
    } else if (kind === "external") {
      add("path", { d: "M12 8.8v3.4a1.3 1.3 0 0 1-1.3 1.3H3.8a1.3 1.3 0 0 1-1.3-1.3V5.3A1.3 1.3 0 0 1 3.8 4h3.4" });
      add("polyline", { points: "9.5 2.5 13.5 2.5 13.5 6.5" });
      add("line", { x1: "7.2", y1: "8.8", x2: "13.5", y2: "2.5" });
    } else if (kind === "download") {
      add("path", { d: "M8 2.5v7.6" });
      add("polyline", { points: "5 7.4 8 10.4 11 7.4" });
      add("path", { d: "M2.5 11.8v1a1.2 1.2 0 0 0 1.2 1.2h8.6a1.2 1.2 0 0 0 1.2-1.2v-1" });
    } else if (kind === "copy") {
      add("rect", { x: "5.5", y: "5.5", width: "8", height: "8", rx: "1.5" });
      add("path", { d: "M10.5 5.5V3.8A1.3 1.3 0 0 0 9.2 2.5H3.8A1.3 1.3 0 0 0 2.5 3.8v5.4a1.3 1.3 0 0 0 1.3 1.3h1.7" });
    } else if (kind === "check") {
      add("polyline", { points: "3.2 8.4 6.5 11.7 12.8 4.8" });
    } else if (kind === "navigate") {
      add("line", { x1: "3", y1: "8", x2: "12.8", y2: "8" });
      add("polyline", { points: "8.8 4 12.8 8 8.8 12" });
    } else if (kind === "menu") {
      add("polyline", { points: "4 6 8 10 12 6" });
    } else if (kind === "chat") {
      add("path", { d: "M3 3.5h10a1.5 1.5 0 0 1 1.5 1.5v6A1.5 1.5 0 0 1 13 12.5H6.6L3.2 14.3V12.5H3A1.5 1.5 0 0 1 1.5 11V5A1.5 1.5 0 0 1 3 3.5z" });
      add("line", { x1: "5", y1: "7", x2: "11", y2: "7" });
      add("line", { x1: "5", y1: "9.5", x2: "8.8", y2: "9.5" });
    }
    return svg;
  }

  function stripRedundantActionGlyphs(el) {
    // 1. Remove standalone trailing arrow/chevron span inside .insp-action-item (e.g. <span>→</span>)
    const lastEl = el.lastElementChild;
    if (
      lastEl &&
      lastEl.tagName === "SPAN" &&
      !lastEl.classList.contains("cs-act-ico") &&
      !lastEl.classList.contains("cs-act-sr-only") &&
      /^\s*[→↗▾▼↓]\s*$/.test(lastEl.textContent || "")
    ) {
      lastEl.remove();
    }
    // 2. Trim redundant trailing Unicode arrow/chevron from trailing text node (or last text-bearing span)
    const trimNode = (container) => {
      const nodes = Array.from(container.childNodes);
      for (let i = nodes.length - 1; i >= 0; i -= 1) {
        const n = nodes[i];
        if (n.nodeType === 3 && (n.nodeValue || "").trim()) {
          const cleaned = n.nodeValue.replace(/\s*[→↗▾▼↓]\s*$/g, "");
          if (cleaned !== n.nodeValue) n.nodeValue = cleaned;
          return true;
        }
      }
      return false;
    };
    if (!trimNode(el)) {
      const spans = Array.from(el.querySelectorAll(":scope > span:not(.cs-act-ico):not(.cs-act-sr-only):not(.cs-act-write-dot)"));
      if (spans.length) trimNode(spans[spans.length - 1]);
    }
  }

  function isSkippedInPlaceControl(el) {
    if (el.getAttribute("data-action-surface") === "none") return true;
    if (el.closest(".cat-aff-no-auto")) return true;
    if (el.matches(".seg-btn, .hub-tab, .cat-tab, .tree-node-btn, .icon-btn, .search-clear, .cs-ac-clear, .rail-btn, .explorer-link, .explorer-more-btn, .pill-btn, .filter-chip, .chip-btn, .tab-pill, .top-pill, .chat-header-trigger, .fdai-heartbeat-indicator, .cat-pill-chip, .cat-stat-pill, .cat-series-chip, .cat-th-sort-btn, .cat-switch-btn, .kpi-card, .stat-pill, .kanban-card, .ov-guard-row")) {
      return true;
    }
    const role = (el.getAttribute("role") || "").toLowerCase();
    if (role === "tab" || role === "switch" || role === "radio" || role === "option" || role === "checkbox") {
      return true;
    }
    // Never double-decorate buttons that already embed a custom SVG/img icon (unless explicit data-action-surface is set)
    if (el.querySelector(":scope > svg, :scope > img")) return true;
    return false;
  }

  function inferActionSurface(el) {
    if (!(el instanceof Element) || isSkippedInPlaceControl(el)) return null;
    const tag = el.tagName.toLowerCase();
    const id = (el.id || "").toLowerCase();
    const txt = (el.textContent || "").replace(/\s+/g, " ").trim();
    if (!txt || txt.length > 72) return null;

    // 1. External / New Tab
    if (tag === "a" && el.getAttribute("target") === "_blank") return "external";

    // 2. Chat handoff
    if (
      id === "fdaidraweraskchat" ||
      /이 항목.*채팅|채팅으로 질문|이 토론 이어 질문|편대 브리핑|AI에게 물어보기|Ask in chat/i.test(txt)
    ) {
      return "chat";
    }

    // 3. Dropdown / Menu toggle
    if (
      el.getAttribute("aria-haspopup") === "menu" ||
      /^(더보기|컬럼|세부 필터|표시 열|More|Columns)(\s*[▾▼])?$/i.test(txt)
    ) {
      return "menu";
    }

    // 4. File Download / Export (exclude Import / 가져오기)
    if (tag === "a" && el.hasAttribute("download")) return "download";
    if (
      !/(가져오기|불러오기|Import|Upload|업로드)/i.test(txt) &&
      /(내보내기|다운로드|CSV|JSONL|PDF|\.md\b|CycloneDX|Export\b|Download\b)/i.test(txt)
    ) {
      return "download";
    }

    // 5. Clipboard Copy (exclude status badges or "복사됨")
    if (/(^복사$|복사$|\bCopy\b)/i.test(txt) && !/(복사됨|Copied)/i.test(txt)) {
      return "copy";
    }

    // 6. Internal Console Route Navigation (<a> only with real app path)
    if (tag === "a") {
      const href = (el.getAttribute("href") || "").trim();
      if (href.startsWith("/") && !/^\/[\t\r\n]*[\\/]/.test(href) && href !== "#") {
        return "navigate";
      }
    }

    // 7. Right Detail Sidebar / Drawer Triggers across all 8 domains
    if (
      el.hasAttribute("data-adv-open") ||
      el.hasAttribute("data-adv-drawer-jump") ||
      el.hasAttribute("data-drawer-item-id") ||
      el.hasAttribute("data-drawer-title") ||
      el.hasAttribute("data-open-drawer")
    ) {
      return "sidebar";
    }

    return null;
  }

  function enhanceOneActionAffordance(el, opts) {
    if (!(el instanceof Element)) return;
    let surface = el.getAttribute("data-action-surface");
    if (surface === "none") return;
    if (!surface && opts && opts.autoInfer) {
      surface = inferActionSurface(el);
      if (surface) el.setAttribute("data-action-surface", surface);
    }
    if (!surface || !ACTION_SURFACE_META[surface]) return;
    if (el.dataset.csActDecorated === surface && el.querySelector(":scope > .cs-act-ico")) return;

    const meta = ACTION_SURFACE_META[surface];
    const isEn = (document.documentElement.lang || "").toLowerCase().startsWith("en");

    el.querySelectorAll(":scope > .cs-act-ico, :scope > .cs-act-sr-only, :scope > .cs-act-write-dot").forEach((n) => n.remove());
    stripRedundantActionGlyphs(el);

    if (el.getAttribute("data-action-risk") === "write" || el.getAttribute("data-ops-action-kind") === "write") {
      const dot = document.createElement("span");
      dot.className = "cs-act-write-dot";
      dot.setAttribute("aria-hidden", "true");
      el.insertBefore(dot, el.firstChild);
    }

    const icoWrap = document.createElement("span");
    icoWrap.className = "cs-act-ico";
    icoWrap.setAttribute("aria-hidden", "true");
    icoWrap.appendChild(createActionSvg(surface));

    if (meta.pos === "leading") {
      el.insertBefore(icoWrap, el.firstChild);
    } else {
      el.appendChild(icoWrap);
    }

    if (meta.haspopup && !el.hasAttribute("aria-haspopup")) {
      el.setAttribute("aria-haspopup", meta.haspopup);
    }
    if (surface === "menu" && !el.hasAttribute("aria-expanded")) {
      el.setAttribute("aria-expanded", "false");
    }
    if (surface === "external") {
      if (el.tagName.toLowerCase() === "a") {
        const curRel = (el.getAttribute("rel") || "").split(/\s+/).filter(Boolean);
        if (!curRel.includes("noopener")) curRel.push("noopener");
        if (!curRel.includes("noreferrer")) curRel.push("noreferrer");
        el.setAttribute("rel", curRel.join(" "));
      }
      const sr = document.createElement("span");
      sr.className = "cs-act-sr-only";
      sr.style.cssText = "position:absolute;width:1px;height:1px;padding:0;margin:-1px;overflow:hidden;clip-path:inset(50%);white-space:nowrap;border:0;";
      sr.textContent = isEn ? " (opens in new tab)" : " (새 탭에서 열림)";
      el.appendChild(sr);
    }

    const isWriteRisk = el.getAttribute("data-action-risk") === "write" || el.getAttribute("data-ops-action-kind") === "write";
    const riskNote = isWriteRisk
      ? (isEn ? " · Requires confirmation before write" : " · 실행 전 확인 필요")
      : "";
    if (!el.hasAttribute("data-ut-meta")) {
      el.setAttribute("data-ut-meta", (isEn ? meta.metaEn : meta.metaKo) + riskNote);
    }
    if (!el.hasAttribute("data-ut-title")) {
      const lbl = (el.textContent || "").replace(/\s*\(새 탭에서 열림\)\s*|\s*\(opens in new tab\)\s*/g, "").replace(/\s+/g, " ").trim();
      if (lbl) el.setAttribute("data-ut-title", lbl);
    }
    if (!el.hasAttribute("data-ut-body")) {
      el.setAttribute("data-ut-body", isEn ? meta.bodyEn : meta.bodyKo);
    }

    el.dataset.csActDecorated = surface;
  }

  function fdaiEnhanceActionAffordances(scopeEl, opts) {
    const root = scopeEl || document.body;
    if (!root || typeof root.querySelectorAll !== "function") return;
    const autoInfer = !opts || opts.autoInfer !== false;
    const selector = autoInfer
      ? "button.cs-btn, a.cs-btn, a.insp-action-item, button.insp-action-item, button.signal-chip, button.ov-fact-link, button.adv-rail-qw-item, button.adv-rec-btn, button[data-adv-open], button[data-adv-drawer-jump], button[data-drawer-title], button[data-drawer-item-id], a[target='_blank'], a[download], [data-action-surface]"
      : "[data-action-surface]";
    root.querySelectorAll(selector).forEach((el) => enhanceOneActionAffordance(el, { autoInfer }));
  }

  function fdaiSetActionCopied(el, copied) {
    if (!(el instanceof Element)) return;
    const wrap = el.querySelector(":scope > .cs-act-ico");
    el.classList.toggle("is-copied", Boolean(copied));
    if (wrap) {
      wrap.replaceChildren(createActionSvg(copied ? "check" : "copy"));
    }
  }

  window.fdaiEnhanceActionAffordances = fdaiEnhanceActionAffordances;
  window.fdaiActionAffordance = {
    enhance: fdaiEnhanceActionAffordances,
    createIcon: createActionSvg,
    setCopied: fdaiSetActionCopied,
    surfaces: Object.keys(ACTION_SURFACE_META),
  };
  let actionAffordanceTimer = 0;
  const scheduleActionAffordanceHydrate = () => {
    if (actionAffordanceTimer) return;
    actionAffordanceTimer = window.setTimeout(() => {
      actionAffordanceTimer = 0;
      fdaiEnhanceActionAffordances(document.body, { autoInfer: true });
    }, 45);
  };
  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", () => {
      fdaiEnhanceActionAffordances(document.body, { autoInfer: true });
    }, { once: true });
  } else {
    fdaiEnhanceActionAffordances(document.body, { autoInfer: true });
  }
  window.addEventListener("fdai:panelchange", scheduleActionAffordanceHydrate);
  window.addEventListener("fdai:locale-change", () => {
    document.querySelectorAll("[data-cs-act-decorated]").forEach((el) => {
      delete el.dataset.csActDecorated;
      el.removeAttribute("data-ut-meta");
      el.removeAttribute("data-ut-body");
    });
    scheduleActionAffordanceHydrate();
  });
  // Global non-intrusive checkmark feedback on any copy affordance click
  document.addEventListener("click", (ev) => {
    const copyBtn = ev.target && ev.target.closest ? ev.target.closest('[data-action-surface="copy"]') : null;
    if (!copyBtn) return;
    fdaiSetActionCopied(copyBtn, true);
    window.setTimeout(() => fdaiSetActionCopied(copyBtn, false), 1600);
  });
  if (typeof window.MutationObserver === "function") {
    const startAffObserver = () => {
      const target = document.getElementById("fdaiMain") || document.body;
      if (!target) return;
      const mo = new MutationObserver((records) => {
        for (let i = 0; i < records.length; i += 1) {
          const rec = records[i];
          const tEl = rec.target && rec.target.nodeType === 1 ? rec.target : rec.target && rec.target.parentElement;
          if (tEl && tEl.closest && tEl.closest('.chat-turn-agent[data-live="true"] [data-sse-prose]')) {
            continue;
          }
          if (rec.addedNodes && rec.addedNodes.length) {
            scheduleActionAffordanceHydrate();
            return;
          }
        }
      });
      mo.observe(target, { childList: true, subtree: true });
    };
    if (document.readyState === "loading") {
      document.addEventListener("DOMContentLoaded", startAffObserver, { once: true });
    } else {
      startAffObserver();
    }
  }

  window.fdaiV1Live = {
    bootstrap: boot,
    panelContracts: PANEL_CONTRACTS,
    humanize: window.fdaiV1Humanize,
    shimmer: window.fdaiV1Shimmer,
    ticker: window.fdaiV1Ticker,
    fetchJson: fetchJsonSafe,
    openSse: openSseSafe,
    hydratePanel,
    hydrateGlobalSubscriptionSelects,
    onPulse,
    recordSseSignal,
    getPulseWaveSnapshot: () => buildHeartbeatWavePath(Math.floor(Date.now() / 1000)),
    getLastPulse: () => globalLastPulse,
    isPulsePaused: () => globalPulsePaused,
    renderSafeTableRows,
    renderMeasurementBadge,
    renderAuditIntegrityBadge,
    isMandatorySeverity,
    toggleRuleActivation,
    enforceMandatoryRules,
    submitAuditedMutation,
    isLiveMode: () => {
      const active = document.querySelector("[data-data-mode].is-active");
      return !active || active.getAttribute("data-data-mode") === "live";
    }
  };
})();
