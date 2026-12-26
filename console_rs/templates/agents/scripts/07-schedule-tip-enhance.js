    function scheduleTipEnhance() {
      if (tipEnhanceQueued) return;
      tipEnhanceQueued = true;
      window.requestAnimationFrame(() => {
        tipEnhanceQueued = false;
        document.querySelectorAll(".panel-view, #fdaiDrawerPanel").forEach(enhanceAgentsSurface);
        if (window.fdaiTip && typeof window.fdaiTip.enhance === "function") {
          window.fdaiTip.enhance(document);
        }
      });
    }
    document.addEventListener("click", (ev) => {
      const button = ev.target instanceof Element ? ev.target.closest("button, [role='button']") : null;
      if (!button || button.disabled || !button.closest(".panel-view, #fdaiDrawerPanel")) return;
      button.classList.add("ag-action-pressed");
      window.setTimeout(() => button.classList.remove("ag-action-pressed"), 350);
    }, { capture: true, passive: true });

    // Pure-Rust v1 Live API & SSE Hydration (6 panels PostgreSQL-direct + strict Live/Sample isolation)
    const SAMPLE_TRAJECTORIES_SNAPSHOT = JSON.parse(JSON.stringify(TRAJECTORIES));
    const SAMPLE_SKILLS_SNAPSHOT = JSON.parse(JSON.stringify(SKILLS));
    const SAMPLE_CAPABILITIES_SNAPSHOT = JSON.parse(JSON.stringify(CAPABILITIES));
    const SAMPLE_HO_CHECKS_SNAPSHOT = JSON.parse(JSON.stringify(hoState.checks));

    let agentsSse = null;
    let agentsSseErrors = 0;
    let agentsSseManualPaused = false;
    let liveSummaryCache = null;
    let liveHydrateSeq = 0;
    let lastPulseKey = "";
    let lastObservedAuditSeq = 0;
    let pulseRefreshInFlight = false;
    let lastPulseRefreshAt = 0;
    const pulseTimers = new Map();
    const PANEL_API_MAP = {
      agents: "/api/v1/agents/summary",
      pantheon: "/api/v1/agents/pantheon",
      handover: "/api/v1/agents/handover",
      "agent-activity": "/api/v1/agents/activity",
      skills: "/api/v1/agents/skills",
      capabilities: "/api/v1/agents/capabilities"
    };
    const panelMeasurementState = {};

    function clearAllPulseTimers() {
      pulseTimers.forEach((timer) => window.clearTimeout(timer));
      pulseTimers.clear();
      AGENTS.forEach((a) => { a.justPulsed = false; });
    }

    function resetToLiveBlankState() {
      clearAllPulseTimers();
      liveSummaryCache = null;
      lastPulseKey = "";
      resetObserverTelemetryState();
      liveRecentActiveAgents.clear();
      agentRecentCache.clear();
      liveRecentBriefings.length = 0;
      syncStreamingContainers(false);
      Object.keys(panelMeasurementState).forEach((k) => { delete panelMeasurementState[k]; });

      // Keep immutable 15-agent Pantheon static definitions; clear all runtime & steward sample fields
      AGENTS.forEach((a, idx) => {
        const base = SAMPLE_AGENTS_SNAPSHOT[idx] || a;
        a.status = "unobserved";
        a.statusLabel = "미측정";
        a.tone = "neutral";
        a.work = "실측 데이터 확인 중 (수집된 데이터 없음)";
        a.incident = "-";
        a.incidentLabel = "-";
        a.rawIncidentKey = "";
        a.since = "-";
        a.observed = false;
        a.liveEventCount = null;
        a.liveDirectCount = null;
        a.liveAttributedCount = null;
        a.liveModes = [];
        a.liveRecentActions = [];
        a.liveRecentItems = null;
        a.justPulsed = false;
        a.stewardMeasured = false;
        a.isAutonomousOnly = base.name === "Loki";
        a.primary = "미측정";
        a.backup = "";
        a.sla = "—";
        a.proposal = false;
      });

      TRAJECTORIES.splice(0, TRAJECTORIES.length);
      actState.activityMeasured = false;
      actState.heatmapMeasured = false;
      actState.liveHeatmap = null;
      actState.liveHeatmapTz = null;
      actState.hmSlotFilter = null;
      actState.batchRuleFilter = null;
      actState.quickFilter = "all";
      actState.logPaused = false;
      const pauseBtnLive = document.getElementById("actLogPauseBtn");
      if (pauseBtnLive) {
        pauseBtnLive.setAttribute("aria-pressed", "false");
        pauseBtnLive.textContent = i18nText("스트림 일시정지");
      }
      actState.corrFilter = "all";
      actState.selectedCorr = "";
      actState.selectedStepId = "";

      SKILLS.splice(0, SKILLS.length);
      skillState.measured = false;
      skillState.selected = "";
      skillState.visibleLimit = 12;
      Object.keys(panelLastError).forEach((k) => { delete panelLastError[k]; });

      CAPABILITIES.splice(0, CAPABILITIES.length);
      capState.measured = false;
      capState.selected = "";

      hoState.measured = false;
      hoState.editing = null;
      hoState.checks = [];
      hoState.checksByAgent = {};
      hoState.findingsByAgent = {};
      hoState.overrides = {};
      hoState.baseStewards = {};
      hoState.revision = null;
      hoState.revisionLabel = "미측정";
      hoState.lastSaved = "미측정";
      hoState.memos = liveHoMemos;
      const editBox = document.getElementById("hoEditBox");
      if (editBox) {
        editBox.hidden = true;
        editBox.removeAttribute("data-editing-agent");
      }
      const editErr = document.getElementById("hoEditError");
      if (editErr) {
        editErr.hidden = true;
        editErr.textContent = "";
      }
      renderHoDirtyBar();

      syncLiveStatStrip("not-measured");
      updateLiveBoundaryBadge("not-measured", "실측 데이터 확인 중...");
      setBadgeTextSafe(document.getElementById("actLiveBadge"), "neutral", "Live · 활동 원장 확인 중...");
      setBadgeTextSafe(document.getElementById("skillLiveBadge"), "neutral", "Live · 도구 카탈로그 확인 중... · 권한 승격: 해당 없음");
      setBadgeTextSafe(document.getElementById("capLiveBadge"), "neutral", "Live · 지원 기능 카탈로그 확인 중... · 실행 권한 부여: 0건");
      updateSkillFacetCounts();
      updateCapFacetCounts();

      renderAgentsPanel();
      highlightOrgNode(orgState.selected);
      renderOrgInspector(orgState.selected);
      renderHandoverTable();
      renderHandoverChecklist();
      renderActivityPanel();
      renderSkillsPanel();
      renderCapabilitiesPanel();
      hydrateAgentNodeTooltips();
      renderLivePopoverList();
    }

    function applyNotMeasuredPanel(panelId, reason) {
      if (!isLiveModeNow()) return;
      panelLastError[panelId] = reason || "not-measured";
      const detail = reason ? `미측정 (${humanizeErrorReason(reason)})` : "실측 원장 연결 대기";
      if (panelId === "agents" || panelId === "pantheon") {
        AGENTS.forEach((a) => {
          a.status = "unobserved";
          a.statusLabel = "미측정";
          a.tone = "neutral";
          a.work = "수집된 실측 활동 데이터가 없습니다 (미측정)";
          a.incident = "-";
          a.since = "-";
          a.observed = false;
          a.liveEventCount = null;
          a.liveModes = [];
          a.liveRecentActions = [];
        });
        updateLiveBoundaryBadge("not-measured", detail);
        renderAgentsPanel();
        renderOrgInspector(orgState.selected);
        hydrateAgentNodeTooltips();
      } else if (panelId === "handover") {
        hoState.measured = false;
        hoState.checks = [];
        hoState.revision = null;
        hoState.revisionLabel = "미측정";
        hoState.lastSaved = "미측정";
        AGENTS.forEach((a) => {
          a.stewardMeasured = false;
          a.primary = "미측정";
          a.backup = "";
          a.sla = "—";
          a.proposal = false;
        });
        renderHandoverTable();
        renderHandoverChecklist();
        renderOrgInspector(orgState.selected);
        hydrateAgentNodeTooltips();
      } else if (panelId === "agent-activity") {
        TRAJECTORIES.splice(0, TRAJECTORIES.length);
        actState.activityMeasured = false;
        actState.heatmapMeasured = false;
        actState.liveHeatmap = null;
        actState.liveHeatmapTz = null;
        actState.corrFilter = "all";
        actState.selectedCorr = "";
        actState.selectedStepId = "";
        setBadgeTextSafe(document.getElementById("actLiveBadge"), "neutral", `Live · ${detail}`);
        renderActivityPanel();
      } else if (panelId === "skills") {
        SKILLS.splice(0, SKILLS.length);
        skillState.measured = false;
        skillState.selected = "";
        setBadgeTextSafe(document.getElementById("skillLiveBadge"), "neutral", `Live · ${detail} · 권한 승격: 해당 없음`);
        renderSkillsPanel();
      } else if (panelId === "capabilities") {
        CAPABILITIES.splice(0, CAPABILITIES.length);
        capState.measured = false;
        capState.selected = "";
        updateCapFacetCounts();
        setBadgeTextSafe(document.getElementById("capLiveBadge"), "neutral", `Live · ${detail} · 실행 권한 부여: 0건`);
        renderCapabilitiesPanel();
      }
    }

    // Initial boot: fail-closed Live state (never render sample data before Live probe resolves)
    applyInitialAgentContext();
    syncAgStatusButtons();
    if (isLiveModeNow()) {
      resetToLiveBlankState();
    } else {
      hydrateAgentNodeTooltips();
      renderAgentsPanel();
      highlightOrgNode(orgState.selected);
      renderOrgInspector(orgState.selected);
      renderHandoverTable();
      renderHandoverChecklist();
      renderActivityPanel();
      renderSkillsPanel();
      renderCapabilitiesPanel();
    }

    function mapActorToPantheon(actor, actionKind) {
      const rawActor = String(actor || "").trim();
      if (!rawActor) return null;
      const direct = AGENTS.find((a) => a.name.toLowerCase() === rawActor.toLowerCase() || a.id === rawActor.toLowerCase());
      if (direct) return direct.name;
      const low = rawActor.toLowerCase();
      const kind = String(actionKind || "").trim().toLowerCase();
      if (low.startsWith("fdai.pantheon.")) {
        const slug = low.slice("fdai.pantheon.".length).split(".")[0];
        const hit = AGENTS.find((a) => a.name.toLowerCase() === slug || a.id === slug);
        if (hit) return hit.name;
      }
      if (low === "fdai.core.control_loop") return "Forseti";
      if (low === "fdai.delivery.observation_campaign" || low.startsWith("fdai.delivery.observation_campaign:")) {
        const suffix = low.startsWith("fdai.delivery.observation_campaign:")
          ? low.slice("fdai.delivery.observation_campaign:".length)
          : "";
        if (suffix === "inventory" || suffix === "activity-log" || kind.includes("inventory") || kind.includes("activity-log")) return "Huginn";
        if (suffix === "rules" || kind.includes("rules")) return "Forseti";
        if (suffix === "cost" || kind.includes("cost")) return "Njord";
        if (suffix === "recovery" || kind.includes("recovery")) return "Vidar";
        return "Heimdall";
      }
      if (low === "fdai.measurement") return "Heimdall";
      if (low === "fdai.delivery.azure_log_observer") {
        if (kind.startsWith("azure.monitor.") || kind.startsWith("azure.log_analytics.") || kind.includes("resourcehealth")) {
          return "Heimdall";
        }
        return "Huginn";
      }
      if (low === "fdai.delivery.rule_evaluator") return "Mimir";
      if (low === "fdai.delivery.azure_inventory_observer" || low === "fdai.delivery.inventory_delta") return "Huginn";
      if (low === "fdai.delivery.ontology_projection" || low === "fdai.ontology.writer") return "Muninn";
      if (low === "fdai.core.rca") return "Norns";
      if (low === "fdai.core.hil_resume" || low === "fdai.core.hil_resume.load_control") return "Var";
      if (low === "handover-readiness-observer" || low === "runtime.startup") return "Odin";
      if (low === "fdai-aks-observer-provision-executor") {
        if (kind.includes("image.verify") || kind.includes("security")) return "Vidar";
        return "Thor";
      }
      if (low === "local-console-operator") {
        if (kind.startsWith("hil.")) return "Var";
        if (kind.includes("plan.")) return "Odin";
        return "Saga";
      }
      if (low === "console-v1-operator") {
        return kind.startsWith("hil.") ? "Var" : "Saga";
      }
      if (low === "fdai.system") {
        if (kind.startsWith("mimir.")) return "Mimir";
        if (kind.startsWith("decision-evidence.")) return "Muninn";
        if (kind.startsWith("observer.")) return "Huginn";
        return "Odin";
      }
      if (kind.startsWith("hil.")) return "Var";
      if (kind.startsWith("aks_observer.image.verify")) return "Vidar";
      if (kind.startsWith("aks_observer.bundle.") || kind.startsWith("aks_observer.job.")) return "Thor";
      if (kind.startsWith("aks_observer.plan.")) return "Odin";
      if (kind.startsWith("azure.resource_graph.") || kind.startsWith("inventory.")) return "Huginn";
      if (kind.startsWith("ontology.")) return "Muninn";
      if (kind.startsWith("settings.")) return "Saga";
      return null;
    }

    function updateLivePulseBanner(mode, text, meta, beat) {
      const targets = [
        {
          banner: document.getElementById("agLivePulseBanner"),
          textEl: document.getElementById("agLivePulseText"),
          metaEl: document.getElementById("agLivePulseMeta"),
          dotEl: document.getElementById("agLivePulseDot")
        },
        {
          banner: document.getElementById("actLivePulseBanner"),
          textEl: document.getElementById("actLivePulseText"),
          metaEl: document.getElementById("actLivePulseMeta"),
          dotEl: document.getElementById("actLivePulseDot")
        }
      ];
      targets.forEach(({ banner, textEl, metaEl, dotEl }) => {
        if (!banner) return;
        if (textEl) textEl.textContent = String(text || "");
        if (metaEl && meta !== undefined) metaEl.textContent = String(meta || "");
        if (dotEl) {
          dotEl.classList.toggle("is-live", mode === "measured");
          dotEl.style.background = mode === "measured"
            ? "var(--sig-live)"
            : mode === "sample"
              ? "var(--sig-human)"
              : "var(--cs-text-soft)";
        }
        if (mode === "measured") {
          if (beat) {
            Shimmer.pulse(banner, 1150);
          } else {
            Shimmer.border(banner, 900);
          }
        }
      });
    }

    function shimmerActivitySurface(isNewDelta) {
      if (!isLiveModeNow()) return;
      const badge = document.getElementById("actLiveBadge");
      const viewBadge = document.getElementById("actViewStatus");
      if (isNewDelta) {
        Shimmer.pulse(badge, 1150);
        Shimmer.pulse(viewBadge, 1150);
        Shimmer.pulse(document.getElementById("actPhaseBar"), 1100);
        Shimmer.pulse(document.querySelector("#actTrajList .wb-item.is-active") || document.querySelector("#actTrajList .wb-item"), 1150);
        Shimmer.pulse(document.querySelector("#actSwimLanes .ag-swim-bar.is-selected") || document.querySelector("#actSwimLanes .ag-swim-bar"), 1150);
        Shimmer.pulse(document.querySelector("#actLiveLogBody tr"), 1150);
      } else {
        Shimmer.bg(badge, 950);
        const activePane = actState.view === "livelog"
          ? document.getElementById("actPaneLiveLog")
          : actState.view === "heatmap"
            ? document.getElementById("actPaneHeatmap")
            : actState.view === "deliberations"
              ? document.getElementById("actPaneDeliberations")
              : document.querySelector("#actPaneSwimlane .ag-swim-wrap");
        Shimmer.border(activePane, 900);
      }
    }

    function pulseAgentSurface(agentName, latestEvent) {
      if (!isLiveModeNow()) return;
      const a = AGENT_MAP[agentName];
      if (!a) return;
      liveRecentActiveAgents.add(agentName);
      const rawAction = latestEvent && latestEvent.action_kind ? String(latestEvent.action_kind) : "";
      const actionKo = rawAction ? H.action(rawAction) : (a.incidentLabel || a.incident);
      const createdAt = latestEvent && (latestEvent.created_at_ms || latestEvent.created_at)
        ? H.timestamp(latestEvent.created_at_ms || latestEvent.created_at)
        : a.since;
      a.observed = true;
      a.since = createdAt || a.since;
      if (rawAction) {
        a.rawIncidentKey = rawAction;
        a.incident = actionKo;
        a.incidentLabel = actionKo;
      }
      if (a.status === "unobserved" || a.status === "idle") {
        a.status = "working";
        a.statusLabel = "작업 중";
        a.tone = "sre";
      }
      a.justPulsed = true;
      if (pulseTimers.has(agentName)) {
        window.clearTimeout(pulseTimers.get(agentName));
      }

      // Soft visual shimmer in place (no full DOM rebuild or layout jump)
      const selectors = [
        `#agRosterList [data-ag-pick="${CSS.escape(agentName)}"]`,
        `#agConstellationSvg [data-ag-node="${CSS.escape(agentName)}"]`,
        `#agOrgSvg [data-org-node="${CSS.escape(agentName)}"]`,
        `#agPaneCards [data-ag-card="${CSS.escape(agentName)}"]`,
        `#agTableBody [data-ag-row="${CSS.escape(agentName)}"]`
      ];
      selectors.forEach((sel) => {
        document.querySelectorAll(sel).forEach((el) => {
          el.classList.add(el.tagName === "TR" ? "ag-table-row-pulsing" : "is-pulsing");
          if (el.tagName !== "g") {
            Shimmer.pulse(el, 1150);
          }
        });
      });
      const cardSince = document.querySelector(`[data-ag-card-since="${CSS.escape(agentName)}"]`);
      if (cardSince && createdAt) cardSince.textContent = createdAt;
      syncConstellationSvgModeAndDots();

      const timer = window.setTimeout(() => {
        a.justPulsed = false;
        pulseTimers.delete(agentName);
        selectors.forEach((sel) => {
          document.querySelectorAll(sel).forEach((el) => {
            el.classList.remove("is-pulsing", "ag-table-row-pulsing");
          });
        });
      }, 1400);
      pulseTimers.set(agentName, timer);
    }

    async function refreshOnAuditDelta() {
      const live = window.fdaiV1Live;
      if (!live || !isLiveModeNow() || document.hidden) return;
      // Suppress background DOM refreshes while Chat, Inspector/Drawer, or an Input is active
      if (isInteractiveOverlayOrInputBusy()) return;
      const now = Date.now();
      if (pulseRefreshInFlight || now - lastPulseRefreshAt < 8000) return;
      const curPid = activePanelId();
      // Catalog panels (pantheon/handover/skills/capabilities) must NOT refetch on every 10s delta_audit
      if (CATALOG_PANEL_IDS.has(curPid)) return;
      if (curPid === "agent-activity" && actState.view === "deliberations") return;
      const tasks = [];
      if (curPid === "agents") {
        tasks.push(probePanelEndpoint("agents", { force: true, fromPulse: true }));
      } else if (curPid === "agent-activity" && !actState.logPaused) {
        tasks.push(probeActivityWithFilters({ shimmerDelta: false, fromPulse: true }));
      }
      if (tasks.length === 0) return;
      pulseRefreshInFlight = true;
      lastPulseRefreshAt = now;
      try {
        await Promise.all(tasks);
      } finally {
        pulseRefreshInFlight = false;
      }
    }

    let liveSyncTimer = null;
    let lastLiveSyncMeta = { rxAt: 0, auditTotal: null, latencyMs: null };

    function formatRelativeSecKo(rxAtMs) {
      if (!rxAtMs) return "확인 중";
      const sec = Math.max(0, Math.floor((Date.now() - rxAtMs) / 1000));
      if (sec <= 2) return "방금 전";
      if (sec < 60) return `${sec}초 전`;
      return `${Math.floor(sec / 60)}분 전`;
    }

    function renderLivePopoverList() {
      const listEl = document.getElementById("agLivePopoverList");
      if (!listEl) return;
      const frag = document.createDocumentFragment();
      if (!isLiveModeNow()) {
        frag.appendChild(createEl("div", {
          style: "font-size:12px;color:var(--cs-text-soft);padding:6px 4px",
          text: "Sample 모드에서는 실시간 스트림이 일시정지됩니다."
        }));
        listEl.replaceChildren(frag);
        return;
      }
      if (liveRecentBriefings.length === 0) {
        frag.appendChild(createEl("div", {
          style: "font-size:12px;color:var(--cs-text-soft);padding:6px 4px",
          text: "실시간 판테온 활동 수신 대기 중입니다."
        }));
        listEl.replaceChildren(frag);
        return;
      }
      liveRecentBriefings.slice(0, 3).forEach((item) => {
        const btn = createEl("button", {
          type: "button",
          className: "ag-live-pop-item",
          onClick: () => {
            if (item.agent && AGENT_MAP[item.agent]) {
              agState.selected = item.agent;
              Sel.syncIfActive("agents", AGENT_MAP[item.agent].id);
              renderAgentsPanel();
              openSafeAgentDrawer(AGENT_MAP[item.agent]);
            }
          }
        },
          createEl("span", { className: "cs-dot", style: `background:${statusDotColor(item.status || "working")}` }),
          createEl("span", { text: item.text }),
          createEl("span", { className: "cell-mono", style: "font-size:12px;color:var(--cs-text-soft)", text: `${item.clock} →` })
        );
        frag.appendChild(btn);
      });
      listEl.replaceChildren(frag);
    }

    function pushLiveBriefing(agentName, headline) {
      if (!headline) return;
      const label = agentName ? `${agentName} · ${headline}` : headline;
      if (liveRecentBriefings[0] && liveRecentBriefings[0].text === label) {
        liveRecentBriefings[0].clock = H.localClock(Date.now());
      } else {
        liveRecentBriefings.unshift({
          agent: agentName || "",
          status: (agentName && AGENT_MAP[agentName]) ? AGENT_MAP[agentName].status : "working",
          text: label,
          clock: H.localClock(Date.now())
        });
        if (liveRecentBriefings.length > 6) liveRecentBriefings.length = 6;
      }
      renderLivePopoverList();
    }

    function resetObserverTelemetryState() {
      observerTelemetryState.cycleSeq = 0;
      observerTelemetryState.lanes = { arm_fast: null, arg_deep: null };
      observerTelemetryState.recentCycles = [];
      observerTelemetryState.lastRxAt = 0;
      observerTelemetryState.lastCycleKey = "";
      renderObserverTelemetryStrip(false);
    }

    function normalizeObserverCycle(raw) {
      if (!raw || typeof raw !== "object") return null;
      const lane = String(raw.lane || raw.last_sync_lane || "arm-fast").trim() || "arm-fast";
      const completedMs = Number(raw.completed_epoch_ms || raw.last_completed_epoch_ms || raw.synced_epoch_ms || 0)
        || parseEventEpochMs(raw.completed_at || raw.last_completed_at || raw.synced_at || raw.emitted_at)
        || 0;
      const completedAt = String(raw.completed_at || raw.last_completed_at || raw.synced_at || raw.emitted_at || "");
      const ins = Number(raw.inserted_count || 0);
      const upd = Number(raw.updated_count || 0);
      const del = Number(raw.deleted_count || 0);
      const deltaTotal = raw.delta_total != null ? Number(raw.delta_total) : (ins + upd + del);
      return {
        seq: Number(raw.seq || raw.cycle_seq || 0),
        lane,
        completed_at: completedAt,
        completed_epoch_ms: completedMs,
        duration_ms: Number(raw.duration_ms || raw.last_duration_ms || 0),
        subscriptions_observed: Number(raw.subscriptions_observed || 0),
        observed_resources_count: Number(raw.observed_resources_count || 0),
        observed_resource_groups_count: Number(raw.observed_resource_groups_count || 0),
        inserted_count: ins,
        updated_count: upd,
        deleted_count: del,
        delta_total: deltaTotal,
        db_azure_resources_total: raw.db_azure_resources_total != null ? Number(raw.db_azure_resources_total) : null,
        status: String(raw.status || raw.last_status || "ok")
      };
    }

    function formatObserverLaneSummary(rec) {
      if (!rec || !rec.completed_epoch_ms) return "대기 중";
      const age = formatRelativeSecKo(rec.completed_epoch_ms);
      const dur = rec.duration_ms > 0 ? ` · ${formatElapsedMs(rec.duration_ms)}` : "";
      const deltaTxt = rec.delta_total > 0 ? `변경 +${rec.delta_total}건` : "변화 0";
      return `${age} · ${rec.observed_resources_count.toLocaleString()}건 · ${deltaTxt}${dur}`;
    }

    function renderObserverTelemetryClock() {
      if (!isLiveModeNow()) return;
      const armRec = observerTelemetryState.lanes.arm_fast;
      const argRec = observerTelemetryState.lanes.arg_deep;
      const latestMs = Math.max(
        armRec ? (armRec.completed_epoch_ms || 0) : 0,
        argRec ? (argRec.completed_epoch_ms || 0) : 0
      );
      if (!latestMs) return;
      const staleThresholdSec = Math.max(30, (observerTelemetryState.fastIntervalSecs || 5) * 4);
      const elapsedSec = Math.max(0, Math.floor((Date.now() - latestMs) / 1000));
      const isStale = elapsedSec >= staleThresholdSec;
      const armTxt = armRec ? formatObserverLaneSummary(armRec) : "대기 중";
      const argTxt = argRec ? formatObserverLaneSummary(argRec) : "대기 중";
      [["agObsDot", "agObsArmMeta", "agObsArgMeta"], ["actObsDot", "actObsArmMeta", "actObsArgMeta"]].forEach(([dotId, armId, argId]) => {
        const dotEl = document.getElementById(dotId);
        if (dotEl) dotEl.classList.toggle("is-stale", isStale);
        const armEl = document.getElementById(armId);
        if (armEl) armEl.textContent = i18nText(armTxt);
        const argEl = document.getElementById(argId);
        if (argEl) argEl.textContent = i18nText(argTxt);
      });
    }

    function renderObserverSparkline(container, cycles) {
      if (!container) return;
      const recent = (cycles || []).slice(0, 16).reverse();
      if (recent.length === 0) {
        container.replaceChildren();
        return;
      }
      const maxDur = Math.max(200, ...recent.map((c) => Number(c.duration_ms || 0)));
      const frag = document.createDocumentFragment();
      recent.forEach((c) => {
        const isArg = c.lane === "arg-deep";
        const hasDelta = Number(c.delta_total || 0) > 0;
        const ratio = c.duration_ms > 0 ? Math.max(0.28, Math.min(1, c.duration_ms / maxDur)) : (isArg ? 0.85 : 0.45);
        const hPx = Math.round(5 + ratio * 13);
        const laneKo = isArg ? "ARG 심층" : "ARM 고속";
        const tip = `${laneKo} #${c.seq || "—"} · ${H.localClock(c.completed_epoch_ms)} · 관측 ${c.observed_resources_count.toLocaleString()}건 · ${hasDelta ? `변경 ${c.delta_total}건` : "변화 0"}${c.duration_ms > 0 ? ` (${formatElapsedMs(c.duration_ms)})` : ""}`;
        frag.appendChild(createEl("span", {
          className: `ag-obs-spark-bar${isArg ? " is-arg" : ""}${hasDelta ? " is-delta" : ""}`,
          style: `height:${hPx}px`,
          attrs: { title: i18nText(tip) }
        }));
      });
      container.replaceChildren(frag);
    }

    function renderObserverTelemetryStrip(pingNow) {
      const show = isLiveModeNow() && (observerTelemetryState.recentCycles.length > 0 || observerTelemetryState.lanes.arm_fast || observerTelemetryState.lanes.arg_deep);
      const agStrip = document.getElementById("agObserverStrip");
      const actDet = document.getElementById("actObserverDetails");
      if (agStrip) agStrip.hidden = !show;
      if (actDet) actDet.hidden = !show || actState.view === "deliberations";
      if (!show) return;

      const seqLabel = observerTelemetryState.cycleSeq > 0 ? `#${observerTelemetryState.cycleSeq.toLocaleString()}` : `#${observerTelemetryState.recentCycles.length}`;
      ["agObsSeq", "actObsSeq"].forEach((id) => {
        const el = document.getElementById(id);
        if (el) el.textContent = seqLabel;
      });
      renderObserverTelemetryClock();
      renderObserverSparkline(document.getElementById("agObsSpark"), observerTelemetryState.recentCycles);
      renderObserverSparkline(document.getElementById("actObsSpark"), observerTelemetryState.recentCycles);

      if (pingNow) {
        ["agObsDot", "actObsDot"].forEach((id) => {
          const d = document.getElementById(id);
          if (!d) return;
          d.classList.remove("is-ping");
          void d.offsetWidth;
          d.classList.add("is-ping");
        });
      }

      const hintEl = document.getElementById("actObsHint");
      if (hintEl) {
        hintEl.textContent = i18nText(`최근 스캔 ${observerTelemetryState.recentCycles.length}회`);
      }

      const listEl = document.getElementById("actObserverCyclesList");
      if (listEl) {
        const frag = document.createDocumentFragment();
        observerTelemetryState.recentCycles.slice(0, 24).forEach((c) => {
          const isArg = c.lane === "arg-deep";
          const laneLbl = isArg ? "ARG 심층 조회" : "ARM 고속 확인";
          const deltaLbl = c.delta_total > 0
            ? `변경 +${c.delta_total}건 (+${c.inserted_count}/~${c.updated_count}/-${c.deleted_count})`
            : "변화 없음 (0건)";
          const summaryTxt = `리소스 ${c.observed_resources_count.toLocaleString()}건 스캔 · ${deltaLbl}`;
          frag.appendChild(createEl("div", { className: "ag-obs-cycle-row" },
            createEl("span", { className: "cell-mono", text: c.seq > 0 ? `#${c.seq}` : "—" }),
            createEl("span", { className: "cell-mono", text: c.completed_epoch_ms ? H.localClock(c.completed_epoch_ms) : "—" }),
            createEl("strong", { text: laneLbl }),
            createEl("span", { text: summaryTxt }),
            createEl("span", { className: "cell-mono", style: "text-align:right", text: c.duration_ms > 0 ? formatElapsedMs(c.duration_ms) : "—" })
          ));
        });
        listEl.replaceChildren(frag);
        applyDomainI18nSync(listEl);
      }
      if (agStrip) applyDomainI18nSync(agStrip);
      if (actDet) applyDomainI18nSync(actDet);
    }

    function buildObserverScanLogRows() {
      if (!isLiveModeNow() || !observerTelemetryState.recentCycles.length) return [];
      return observerTelemetryState.recentCycles.map((c, idx) => {
        const isArg = c.lane === "arg-deep";
        const hasDelta = Number(c.delta_total || 0) > 0;
        const durTxt = c.duration_ms > 0 ? ` · ${formatElapsedMs(c.duration_ms)}` : "";
        const headline = isArg ? "Azure Resource Graph 심층 조회" : "Azure ARM 고속 상태 확인";
        const deltaTxt = hasDelta
          ? `변경 ${c.delta_total}건 (+${c.inserted_count}/~${c.updated_count}/-${c.deleted_count})`
          : "변경 없음 (0건)";
        const summary = `구독 ${c.subscriptions_observed || 1}개 · 리소스 ${c.observed_resources_count.toLocaleString()}건 관측 · ${deltaTxt}${durTxt}`;
        const seqId = c.seq > 0 ? `scan-${c.seq}` : `scan-${c.completed_epoch_ms || idx}`;
        return {
          id: seqId,
          isObserverScan: true,
          agent: "Huginn",
          lane: "ingest",
          time: c.completed_epoch_ms ? H.timestamp(c.completed_epoch_ms) : (c.completed_at || "—"),
          topic: isArg ? "azure.resource_graph.poll" : "azure.arm.fast_poll",
          actionLabel: headline,
          headline,
          target: isArg ? "azure-resource-graph" : "azure-arm-control-plane",
          targetLabel: isArg ? "ARG 심층 스캔" : "ARM 고속 스캔",
          summary,
          humanSummary: summary,
          dur: "shadow",
          modeShortLabel: "관찰 전용",
          result: hasDelta ? `변경 ${c.delta_total}건` : "변화 0 · 정상",
          tone: hasDelta ? "sre" : "live",
          severityLabel: "",
          payload: { created_at_ms: c.completed_epoch_ms || 0 },
          traj: {
            id: `observer:${c.lane}`,
            displayLabel: c.seq > 0 ? `연속 감시 #${c.seq}` : "연속 감시"
          }
        };
      });
    }

    function ingestObserverTelemetry(rawTelemetry, opts) {
      if (!isLiveModeNow() || !rawTelemetry || typeof rawTelemetry !== "object") return;
      const options = opts || {};
      let incomingCycles = [];
      let topSeq = Number(observerTelemetryState.cycleSeq || 0);

      if (rawTelemetry.snapshot && typeof rawTelemetry.snapshot === "object") {
        // Direct core-control-plane InventoryStreamEvent payload (Stage 2 sub-second relay)
        const snap = rawTelemetry.snapshot;
        if (snap.fast_interval_secs) observerTelemetryState.fastIntervalSecs = Number(snap.fast_interval_secs);
        if (snap.interval_secs) observerTelemetryState.intervalSecs = Number(snap.interval_secs);
        if (Number(snap.cycle_seq || 0) > topSeq) topSeq = Number(snap.cycle_seq);
        if (snap.lanes && typeof snap.lanes === "object") {
          const arm = normalizeObserverCycle(snap.lanes.arm_fast);
          const arg = normalizeObserverCycle(snap.lanes.arg_deep);
          if (arm && (!observerTelemetryState.lanes.arm_fast || arm.completed_epoch_ms >= observerTelemetryState.lanes.arm_fast.completed_epoch_ms)) {
            observerTelemetryState.lanes.arm_fast = arm;
          }
          if (arg && (!observerTelemetryState.lanes.arg_deep || arg.completed_epoch_ms >= observerTelemetryState.lanes.arg_deep.completed_epoch_ms)) {
            observerTelemetryState.lanes.arg_deep = arg;
          }
        }
        if (Array.isArray(snap.recent_cycles) && snap.recent_cycles.length > 0) {
          incomingCycles = snap.recent_cycles.map(normalizeObserverCycle).filter(Boolean);
        } else {
          const single = normalizeObserverCycle({
            seq: snap.cycle_seq,
            lane: rawTelemetry.lane || snap.last_sync_lane,
            completed_at: snap.last_completed_at || rawTelemetry.emitted_at,
            completed_epoch_ms: snap.last_completed_epoch_ms,
            duration_ms: snap.last_duration_ms,
            subscriptions_observed: snap.subscriptions_observed,
            observed_resources_count: snap.observed_resources_count,
            observed_resource_groups_count: snap.observed_resource_groups_count,
            inserted_count: snap.inserted_count,
            updated_count: snap.updated_count,
            deleted_count: snap.deleted_count,
            delta_total: rawTelemetry.delta_total,
            db_azure_resources_total: snap.db_azure_resources_total,
            status: snap.last_status
          });
          if (single) incomingCycles = [single];
        }
      } else {
        // state_kv inventory_telemetry object from /summary, /activity, /stream
        if (rawTelemetry.fast_interval_secs) observerTelemetryState.fastIntervalSecs = Number(rawTelemetry.fast_interval_secs);
        if (rawTelemetry.interval_secs) observerTelemetryState.intervalSecs = Number(rawTelemetry.interval_secs);
        if (Number(rawTelemetry.cycle_seq || 0) > topSeq) topSeq = Number(rawTelemetry.cycle_seq);
        if (rawTelemetry.lanes && typeof rawTelemetry.lanes === "object") {
          const arm = normalizeObserverCycle(rawTelemetry.lanes.arm_fast);
          const arg = normalizeObserverCycle(rawTelemetry.lanes.arg_deep);
          if (arm && (!observerTelemetryState.lanes.arm_fast || arm.completed_epoch_ms >= observerTelemetryState.lanes.arm_fast.completed_epoch_ms)) {
            observerTelemetryState.lanes.arm_fast = arm;
          }
          if (arg && (!observerTelemetryState.lanes.arg_deep || arg.completed_epoch_ms >= observerTelemetryState.lanes.arg_deep.completed_epoch_ms)) {
            observerTelemetryState.lanes.arg_deep = arg;
          }
        }
        if (Array.isArray(rawTelemetry.recent_cycles) && rawTelemetry.recent_cycles.length > 0) {
          incomingCycles = rawTelemetry.recent_cycles.map(normalizeObserverCycle).filter(Boolean);
        }
      }

      if (incomingCycles.length > 0) {
        const mergedMap = new Map();
        [...incomingCycles, ...observerTelemetryState.recentCycles].forEach((c) => {
          if (!c) return;
          const k = c.seq > 0 ? `seq:${c.seq}` : `${c.lane}:${c.completed_epoch_ms}`;
          if (!mergedMap.has(k)) mergedMap.set(k, c);
          if (c.lane === "arg-deep") {
            if (!observerTelemetryState.lanes.arg_deep || c.completed_epoch_ms >= observerTelemetryState.lanes.arg_deep.completed_epoch_ms) {
              observerTelemetryState.lanes.arg_deep = c;
            }
          } else if (c.lane === "arm-fast") {
            if (!observerTelemetryState.lanes.arm_fast || c.completed_epoch_ms >= observerTelemetryState.lanes.arm_fast.completed_epoch_ms) {
              observerTelemetryState.lanes.arm_fast = c;
            }
          }
        });
        observerTelemetryState.recentCycles = Array.from(mergedMap.values())
          .sort((a, b) => (b.completed_epoch_ms - a.completed_epoch_ms) || (b.seq - a.seq))
          .slice(0, 24);
      }

      const newest = observerTelemetryState.recentCycles[0] || null;
      if (newest && newest.seq > topSeq) topSeq = newest.seq;
      observerTelemetryState.cycleSeq = topSeq;
      observerTelemetryState.lastRxAt = Date.now();
      ensureLiveSyncClock();

      const nextKey = newest ? `${newest.seq}:${newest.lane}:${newest.completed_epoch_ms}` : "";
      const isNewCycle = Boolean(nextKey && nextKey !== observerTelemetryState.lastCycleKey);
      if (nextKey) observerTelemetryState.lastCycleKey = nextKey;

      renderObserverTelemetryStrip(isNewCycle && options.pulse !== false);

      if (isNewCycle && newest && options.pulse !== false) {
        const huginn = AGENT_MAP.Huginn;
        if (huginn && huginn.status !== "stopped" && newest.completed_epoch_ms) {
          huginn.lastSeenEpochMs = newest.completed_epoch_ms;
          huginn.since = H.timestamp(newest.completed_epoch_ms);
          huginn.status = "working";
          huginn.statusLabel = "작업 중";
          huginn.tone = "sre";
          huginn.observed = true;
        }
        const laneKo = newest.lane === "arg-deep" ? "ARG 심층 조회" : "ARM 고속 확인";
        const headline = `${laneKo} (${newest.observed_resources_count.toLocaleString()}건 · ${newest.delta_total > 0 ? `변경 ${newest.delta_total}건` : "변화 0"})`;
        pulseAgentSurface("Huginn", { action_kind: newest.lane === "arg-deep" ? "azure.resource_graph.observe" : "inventory.observer.sync" });
        if (newest.delta_total > 0) {
          pulseAgentSurface("Muninn", { action_kind: "ontology.resource.projected" });
          refreshOnAuditDelta();
        }
        updateLivePulseBanner(
          "measured",
          `실시간 감시 중 · Huginn · ${headline}`,
          undefined,
          true
        );
        pushLiveBriefing("Huginn", headline);
        if (activePanelId() === "agent-activity" && actState.view === "livelog" && actState.includeScans && !actState.logPaused) {
          renderActivityPanel();
        }
      }
    }

    document.getElementById("agObsOpenLiveLogBtn")?.addEventListener("click", () => {
      actState.includeScans = true;
      writeSessionPref("fdai:agents:actView", "livelog");
      jumpToTab("agent-activity");
      // Opening the panel resets the view from the URL, so choose the log after it, in both places.
      actState.view = "livelog";
      syncAgentUrlParams({ view: "livelog" }, { pathname: "/agents/agent-activity" });
      renderActivityPanel();
    });

    function renderLiveSyncClockMeta() {
      if (!isLiveModeNow()) return;
      renderObserverTelemetryClock();
      if (!lastLiveSyncMeta.rxAt) return;
      const nowClock = H.localClock(Date.now());
      const tzLabel = getLocalTzLabel();
      const elapsedSec = Math.max(0, Math.floor((Date.now() - lastLiveSyncMeta.rxAt) / 1000));
      const isStale = elapsedSec >= 30;
      const ageTxt = isStale ? `지연 (${formatRelativeSecKo(lastLiveSyncMeta.rxAt)})` : formatRelativeSecKo(lastLiveSyncMeta.rxAt);
      const totalTxt = lastLiveSyncMeta.auditTotal != null ? `누적 관측 ${Number(lastLiveSyncMeta.auditTotal).toLocaleString()}건` : "실시간 연결됨";
      const latTxt = lastLiveSyncMeta.latencyMs != null ? ` · DB 응답 ${Number(lastLiveSyncMeta.latencyMs)}ms` : "";
      const agMetaEl = document.getElementById("agLivePulseMeta");
      const agBannerEl = document.getElementById("agLivePulseBanner");
      const fullSyncTitle = `${totalTxt} · 동기화 ${ageTxt} (${nowClock} ${tzLabel})${latTxt}`;
      if (agMetaEl) agMetaEl.textContent = ageTxt;
      if (agBannerEl) {
        agBannerEl.title = fullSyncTitle;
        agBannerEl.classList.toggle("is-stale", isStale);
      }
      const actMetaEl = document.getElementById("actLivePulseMeta");
      const actBannerEl = document.getElementById("actLivePulseBanner");
      if (actMetaEl) actMetaEl.textContent = ageTxt;
      if (actBannerEl) {
        actBannerEl.title = fullSyncTitle;
        actBannerEl.classList.toggle("is-stale", isStale);
      }
    }

    function ensureLiveSyncClock() {
      if (liveSyncTimer || !isLiveModeNow()) return;
      liveSyncTimer = trackAgentsInterval(window.setInterval(renderLiveSyncClockMeta, 1000));
    }
    function stopLiveSyncClock() {
      if (liveSyncTimer) {
        clearTrackedAgentsInterval(liveSyncTimer);
        liveSyncTimer = null;
      }
      lastLiveSyncMeta.rxAt = 0;
    }

    function handleLivePulse(payload) {
      const live = window.fdaiV1Live;
      if (!live || !isLiveModeNow() || document.hidden || !payload || typeof payload !== "object") return;
      const ms = payload.measurement_status || payload.measurement_state || "not-measured";
      const seq = Number(payload.audit_latest_seq || (payload.latest_event && payload.latest_event.seq) || 0);
      const delta = Number(payload.delta_audit || 0);
      const tick = Number(payload.tick || 0);
      const key = `${tick}:${seq}:${delta}:${ms}`;
      if (key === lastPulseKey) return;
      lastPulseKey = key;

      if (ms !== "measured") {
        syncStreamingContainers(false);
        stopLiveSyncClock();
        updateLivePulseBanner(
          "not-measured",
          "실시간 판테온 동기화 대기 (미측정)",
          "저장소 연결 대기",
          false
        );
        return;
      }

      syncStreamingContainers(true);
      const ev = payload.latest_event && typeof payload.latest_event === "object" ? payload.latest_event : null;
      const rawActor = ev && ev.actor ? String(ev.actor) : "";
      const rawAction = ev && ev.action_kind ? String(ev.action_kind) : "";
      const canonAgent = mapActorToPantheon(rawActor, rawAction);
      const copy = H.composeIncidentCopy({
        agent: canonAgent || "",
        actor: rawActor,
        action_kind: rawAction,
        target: ev && ev.target ? ev.target : "",
        target_resource_name: ev && ev.target_resource_name ? ev.target_resource_name : "",
        rule_id: ev && ev.rule_id ? ev.rule_id : "",
        remediation_action: ev && ev.remediation_action ? ev.remediation_action : "",
        severity: ev && ev.severity ? ev.severity : ""
      });
      const actorShort = canonAgent || H.actor(rawActor || "");
      const deltaSuffix = delta > 0 ? ` · 새 기록 +${delta.toLocaleString()}건` : "";

      const seqAdvanced = lastObservedAuditSeq > 0 && seq > lastObservedAuditSeq;
      if (seq > lastObservedAuditSeq) {
        lastObservedAuditSeq = seq;
      }
      const isNewDelta = delta > 0 || seqAdvanced;
      if (isNewDelta && canonAgent) {
        liveRecentActiveAgents.add(canonAgent);
      }

      lastLiveSyncMeta = {
        rxAt: Date.now(),
        auditTotal: payload.audit_total != null ? Number(payload.audit_total) : null,
        latencyMs: payload.db_latency_ms != null ? Number(payload.db_latency_ms) : null
      };
      ensureLiveSyncClock();

      updateLivePulseBanner(
        "measured",
        `실시간 동기화 중 · ${actorShort} · ${copy.headline}${deltaSuffix}`,
        undefined,
        isNewDelta
      );
      if (isNewDelta) {
        pushLiveBriefing(canonAgent || actorShort, copy.headline);
      }
      renderLiveSyncClockMeta();

      syncConstellationSvgModeAndDots();
      const overlayBusy = isInteractiveOverlayOrInputBusy();
      if (isNewDelta && !overlayBusy) {
        Shimmer.bg(document.getElementById("agLiveBoundaryBadge"), 900);
      }
      if (isNewDelta && !overlayBusy && canonAgent && ev && activePanelId() === "agents") {
        pulseAgentSurface(canonAgent, ev);
      }
      if (isNewDelta && !overlayBusy) {
        refreshOnAuditDelta();
      }
    }

    function isZeroPlaceholderPrincipal(id) {
      return /^0{8}-0{4}-0{4}-0{4}-0{12}$/.test(String(id || "").trim());
    }

    function shortPrincipal(id) {
      const raw = String(id || "").trim();
      if (!raw) return "";
      if (isZeroPlaceholderPrincipal(raw)) return "미지정 (담당자 등록 필요)";
      if (raw.length > 24) return `${raw.slice(0, 8)}…${raw.slice(-4)}`;
      return raw;
    }

    function inferSkillAgents(nameOrCat) {
      const low = String(nameOrCat || "").toLowerCase();
      if (low.includes("chaos") || low.includes("fault")) return ["Loki", "Forseti", "Var"];
      if (low.includes("cost") || low.includes("scale") || low.includes("capacity")) return ["Njord", "Freyr", "Forseti"];
      if (low.includes("alert") || low.includes("triage") || low.includes("observ")) return ["Huginn", "Heimdall", "Forseti"];
      if (low.includes("security") || low.includes("exemption") || low.includes("governance") || low.includes("rule")) return ["Mimir", "Forseti", "Saga"];
      if (low.includes("restart") || low.includes("failover") || low.includes("vm") || low.includes("deploy")) return ["Thor", "Var", "Vidar"];
      if (low.includes("debug") || low.includes("review") || low.includes("plan")) return ["Odin", "Norns", "Bragi"];
      return ["Odin", "Forseti", "Saga"];
    }

    function mapCapabilityCategory(rawCat) {
      const c = String(rawCat || "").toLowerCase();
      if (["chaos", "detection", "incident", "remediation", "response_plan"].includes(c)) return "resilience";
      if (["investigation", "reporting", "security"].includes(c)) return "security";
      if (["cost", "scheduling"].includes(c)) return "cost";
      return "inventory";
    }

    function normalizeRoleName(rawRole) {
      const r = String(rawRole || "reader").trim().toLowerCase();
      if (r === "owner") return "Owner";
      if (r === "approver" || r === "operator") return "Approver";
      if (r === "contributor") return "Contributor";
      return "Reader";
    }

    function statusMetaForLive(status) {
      if (status === "working") return { status: "working", label: "작업 중", tone: "sre" };
      if (status === "watching") return { status: "watching", label: "감시 중", tone: "live" };
      if (status === "idle") return { status: "idle", label: "대기", tone: "neutral" };
      if (status === "stopped") return { status: "stopped", label: "멈춤", tone: "sec" };
      return { status: "unobserved", label: "상태 미확인", tone: "neutral" };
    }

    function syncSseButton() {
      const btn = document.getElementById("agSseToggleBtn");
      const chip = document.getElementById("agLivePulseBanner");
      const isLive = isLiveModeNow();
      if (chip) chip.setAttribute("aria-pressed", String(Boolean(agentsSse) && isLive));
      if (!btn) return;
      if (!isLive) {
        btn.textContent = "Sample 모드 (스트림 비활성)";
        return;
      }
      if (agentsSseState === "paused") {
        btn.textContent = "일시정지됨 · 클릭하여 재개";
      } else if (agentsSseState === "stopped") {
        btn.textContent = "재연결 중단 · 클릭하여 복구";
      } else if (agentsSseState === "reconnecting") {
        btn.textContent = `재연결 시도 중 (${agentsSseErrors}/3)`;
      } else if (Boolean(agentsSse)) {
        btn.textContent = "실시간 연결 중 · 클릭 해제";
      } else {
        btn.textContent = "연결 대기 · 클릭 재연결";
      }
    }

    function closeAgentsSse(nextState) {
      if (agentsSse && typeof agentsSse.close === "function") {
        agentsSse.close();
      }
      agentsSse = null;
      if (nextState) agentsSseState = nextState;
      else if (agentsSseState === "connected") agentsSseState = "idle";
      syncStreamingContainers(false);
      stopLiveSyncClock();
      syncSseButton();
    }

    let lastAgentsSseSig = "";
    let agentsSsePausedByHidden = false;
    const scheduleSyncClockRender = rafThrottle(renderLiveSyncClockMeta);

    function openAgentsSse() {
      const live = window.fdaiV1Live;
      if (!live || !isLiveModeNow() || typeof live.openSse !== "function") return;
      if (document.hidden) {
        agentsSsePausedByHidden = true;
        return;
      }
      if (agentsSse) return;
      agentsSseErrors = 0;
      const onStateEv = (ev) => {
        if (!isLiveModeNow() || document.hidden) return;
        agentsSseErrors = 0;
        try {
          const payload = typeof ev === "string" ? JSON.parse(ev) : (ev && ev.data ? JSON.parse(ev.data) : ev);
          const ms = payload && (payload.measurement_status || payload.measurement_state) || "not-measured";
          const active = payload && payload.active_agents && typeof payload.active_agents === "object"
            ? payload.active_agents
            : null;
          const total = active && active.audit_total;
          const seq = Number(active && active.latest_seq || 0);
          const delta = Number(payload && payload.delta_audit || 0);
          const latencyMs = payload && payload.db_latency_ms != null
            ? payload.db_latency_ms
            : (active && active.db_latency_ms != null ? active.db_latency_ms : null);
          const sseSig = `${ms}:${seq}:${total ?? ""}:${delta}`;
          // Skip full DOM/SVG churn when heartbeat carries no new audit delta
          if (sseSig === lastAgentsSseSig && delta === 0 && ms === "measured") {
            lastLiveSyncMeta = {
              rxAt: Date.now(),
              auditTotal: total != null ? Number(total) : lastLiveSyncMeta.auditTotal,
              latencyMs: latencyMs != null ? Number(latencyMs) : lastLiveSyncMeta.latencyMs
            };
            ensureLiveSyncClock();
            scheduleSyncClockRender();
            return;
          }
          lastAgentsSseSig = sseSig;
          const detail = ms === "measured"
            ? (total != null ? `실측 연결됨 (누적 ${Number(total).toLocaleString()}건)` : "실시간 스트림 연결됨")
            : "실측 원장 연결 대기";
          updateLiveBoundaryBadge(ms, detail);
          syncStreamingContainers(ms === "measured");
          if (ms === "measured" && active) {
            if (active.inventory_telemetry) {
              ingestObserverTelemetry(active.inventory_telemetry, { pulse: true });
            }
            if (Array.isArray(active.active_agents_recent)) {
              liveRecentActiveAgents.clear();
              active.active_agents_recent.forEach((nm) => {
                if (AGENT_MAP[nm]) liveRecentActiveAgents.add(nm);
              });
            }
            const latestRec = Array.isArray(active.recent) && active.recent[0] ? active.recent[0] : null;
            const seqAdvanced = lastObservedAuditSeq > 0 && seq > lastObservedAuditSeq;
            if (seq > lastObservedAuditSeq) lastObservedAuditSeq = seq;
            const isNewDelta = delta > 0 || seqAdvanced;
            if (latestRec) {
              const canon = mapActorToPantheon(latestRec.canonical_agent || latestRec.actor, latestRec.action_kind);
              if (isNewDelta && canon) {
                liveRecentActiveAgents.add(canon);
                pulseAgentSurface(canon, latestRec);
              }
              const copy = H.composeIncidentCopy({
                agent: canon || "",
                actor: latestRec.actor || "",
                action_kind: latestRec.action_kind || "",
                target: latestRec.target || "",
                target_resource_name: latestRec.target_resource_name || "",
                rule_id: latestRec.rule_id || "",
                remediation_action: latestRec.remediation_action || "",
                severity: latestRec.severity || ""
              });
              const actorShort = canon || H.actor(latestRec.actor || "");
              const deltaTxt = delta > 0 ? ` · 새 기록 +${delta.toLocaleString()}건` : "";
              lastLiveSyncMeta = {
                rxAt: Date.now(),
                auditTotal: total != null ? Number(total) : null,
                latencyMs: latencyMs != null ? Number(latencyMs) : null
              };
              ensureLiveSyncClock();
              updateLivePulseBanner(
                "measured",
                `실시간 동기화 중 · ${actorShort} · ${copy.headline}${deltaTxt}`,
                undefined,
                isNewDelta
              );
              pushLiveBriefing(canon || actorShort, copy.headline);
              renderLiveSyncClockMeta();
            }
            syncConstellationSvgModeAndDots();
            if (!isInteractiveOverlayOrInputBusy()) {
              if (isNewDelta) {
                Shimmer.bg(document.getElementById("agLiveBoundaryBadge"), 900);
                refreshOnAuditDelta();
              } else if (!actState.logPaused && activePanelId() === "agent-activity" && actState.view !== "deliberations" && TRAJECTORIES.length === 0 && Array.isArray(active.recent) && active.recent.length > 0) {
                probeActivityWithFilters({ shimmerDelta: false, fromPulse: true });
              }
            }
          }
        } catch (_e) { window.__fdaiReportDiag?.("agents", _e); }
      };
      agentsSse = live.openSse("/api/v1/agents/stream", (msg) => {
        agentsSseState = "connected";
        syncSseButton();
        onStateEv(msg);
      }, () => {
        agentsSseErrors += 1;
        syncStreamingContainers(false);
        if (agentsSseErrors >= 3) {
          updateLiveBoundaryBadge("not-measured", "SSE 재연결 중단 · 클릭하여 복구");
          updateLivePulseBanner("not-measured", "스트림 중단 · 클릭하여 재연결", "복구 대기", false);
          closeAgentsSse("stopped");
        } else {
          agentsSseState = "reconnecting";
          updateLiveBoundaryBadge("not-measured", `SSE 재연결 시도 중 (${agentsSseErrors}/3)`);
          syncSseButton();
        }
      });
      const onObserverPulseEv = (ev) => {
        if (!isLiveModeNow() || document.hidden) return;
        agentsSseErrors = 0;
        try {
          const payload = typeof ev === "string" ? JSON.parse(ev) : (ev && ev.data ? JSON.parse(ev.data) : ev);
          if (payload && payload.observer_event) {
            lastLiveSyncMeta.rxAt = Date.now();
            ensureLiveSyncClock();
            ingestObserverTelemetry(payload.observer_event, { pulse: true });
          }
        } catch (_e) { window.__fdaiReportDiag?.("agents", _e); }
      };
      if (agentsSse) {
        agentsSseState = "connected";
        agentsSse.addEventListener("agents-snapshot", onStateEv);
        agentsSse.addEventListener("agents-heartbeat", onStateEv);
        agentsSse.addEventListener("agents-observer-pulse", onObserverPulseEv);
        agentsSse.addEventListener("agents-stream-end", () => closeAgentsSse("idle"));
        syncStreamingContainers(true);
      }
      syncSseButton();
    }

    function syncLiveStatStrip(measurementState, liveCounts) {
      const isLive = isLiveModeNow();
      document.querySelectorAll("[data-ag-quick-status]").forEach((pill) => {
        const valEl = pill.querySelector(".stat-pill-v");
        if (!valEl) return;
        const key = pill.getAttribute("data-ag-quick-status") || "";
        const sampleVal = (pill.getAttribute("data-sample-val") || "").replace(/개$/, "");
        if (!isLive) {
          valEl.textContent = sampleVal || String(AGENTS.filter((a) => a.status === key).length);
        } else if (measurementState === "measured" && liveCounts && typeof liveCounts[key] === "number") {
          valEl.textContent = String(liveCounts[key]);
        } else if (measurementState === "measured") {
          valEl.textContent = String(AGENTS.filter((a) => a.status === key).length);
        } else {
          valEl.textContent = "-";
        }
      });
    }

    function updateLiveBoundaryBadge(state, detail, liveCounts) {
      const badge = document.getElementById("agLiveBoundaryBadge");
      syncLiveStatStrip(state, liveCounts);
      syncSseButton();
      if (!badge) return;
      const isLive = isLiveModeNow();
      if (!isLive) {
        badge.textContent = "Sample 모드 · 표본 데이터";
        return;
      }
      if (state === "measured") {
        badge.textContent = `Live · ${detail || "실측 연결됨"}`;
      } else {
        badge.textContent = `Live · 미측정 (${detail || "DB/상위 미연결"})`;
      }
    }

    function restoreSampleData() {
      clearAllPulseTimers();
      resetObserverTelemetryState();
      liveRecentActiveAgents.clear();
      agentRecentCache.clear();
      liveRecentBriefings.length = 0;
      panelLastFetchedAt.clear();
      lastAgentsSseSig = "";
      lastConstellationSig = "";
      Object.keys(panelLastError).forEach((k) => { delete panelLastError[k]; });
      Object.keys(panelMeasurementState).forEach((k) => { delete panelMeasurementState[k]; });
      syncStreamingContainers(false);
      stopLiveSyncClock();
      liveHydrateSeq += 1;
      activityReqSeq += 1;
      AGENTS.splice(0, AGENTS.length, ...JSON.parse(JSON.stringify(SAMPLE_AGENTS_SNAPSHOT)));
      AGENTS.forEach((a) => {
        a.stewardMeasured = true;
        AGENT_MAP[a.name] = a;
      });
      TRAJECTORIES.splice(0, TRAJECTORIES.length, ...JSON.parse(JSON.stringify(SAMPLE_TRAJECTORIES_SNAPSHOT)));
      SKILLS.splice(0, SKILLS.length, ...JSON.parse(JSON.stringify(SAMPLE_SKILLS_SNAPSHOT)));
      CAPABILITIES.splice(0, CAPABILITIES.length, ...JSON.parse(JSON.stringify(SAMPLE_CAPABILITIES_SNAPSHOT)));

      hoState.measured = true;
      hoState.editing = null;
      hoState.revision = 4;
      hoState.revisionLabel = "리비전 #4";
      hoState.lastSaved = "19:30:00";
      hoState.memos = JSON.parse(JSON.stringify(SAMPLE_HO_MEMOS));
      hoState.checks = JSON.parse(JSON.stringify(SAMPLE_HO_CHECKS_SNAPSHOT));
      hoState.checksByAgent = {};
      hoState.findingsByAgent = {};
      hoState.baseStewards = {};
      AGENTS.forEach((a) => {
        hoState.baseStewards[a.name] = { primary: a.primary, backup: a.backup, sla: a.sla, proposal: a.proposal, stewardMeasured: a.stewardMeasured, isPlaceholderSteward: Boolean(a.isPlaceholderSteward) };
      });
      applyHoOverridesFromStorage();
      const editBox = document.getElementById("hoEditBox");
      if (editBox) {
        editBox.hidden = true;
        editBox.removeAttribute("data-editing-agent");
      }
      const editErr = document.getElementById("hoEditError");
      if (editErr) {
        editErr.hidden = true;
        editErr.textContent = "";
      }

      actState.activityMeasured = true;
      actState.heatmapMeasured = false;
      actState.liveHeatmap = null;
      actState.liveHeatmapTz = null;
      actState.hmSlotFilter = null;
      actState.batchRuleFilter = null;
      actState.quickFilter = "all";
      actState.logPaused = false;
      const pauseBtnSample = document.getElementById("actLogPauseBtn");
      if (pauseBtnSample) {
        pauseBtnSample.setAttribute("aria-pressed", "false");
        pauseBtnSample.textContent = i18nText("스트림 일시정지");
      }
      actState.corrFilter = "all";
      actState.selectedCorr = TRAJECTORIES[0] ? TRAJECTORIES[0].id : "";
      actState.selectedStepId = (TRAJECTORIES[0] && TRAJECTORIES[0].steps[0]) ? TRAJECTORIES[0].steps[0].id : "";

      skillState.measured = true;
      skillState.selected = SKILLS[0] ? SKILLS[0].id : "";
      skillState.visibleLimit = 20;

      capState.measured = true;
      capState.selected = CAPABILITIES[0] ? CAPABILITIES[0].id : "";

      setBadgeTextSafe(document.getElementById("skillLiveBadge"), "neutral", "권한 승격: 해당 없음 · Sample 표본 6건");
      setBadgeTextSafe(document.getElementById("capLiveBadge"), "neutral", "선언 6건 · 변경 수반 3건 · 실행 권한 부여: 0건 (Sample)");
      setBadgeTextSafe(document.getElementById("actLiveBadge"), "live", "비인가 호출 0건 · SHA-256 검증 (Sample)");
      updateSkillFacetCounts();
      updateCapFacetCounts();

      renderAgentsPanel();
      highlightOrgNode(orgState.selected);
      renderOrgInspector(orgState.selected);
      renderHandoverTable();
      renderHandoverChecklist();
      renderActivityPanel();
      renderSkillsPanel();
      renderCapabilitiesPanel();
      hydrateAgentNodeTooltips();
      applyDeepLinkFromUrl({ focus: true });
    }

    function applyLiveAgentsSummary(payload, opts) {
      if (!isLiveModeNow()) return;
      const fromPulse = Boolean(opts && opts.fromPulse);
      const data = payload && (payload.data || payload.live_activity);
      if (!data || typeof data !== "object") {
        applyNotMeasuredPanel("agents", "empty_summary");
        return;
      }
      const pActObj = data.pantheon_activity && typeof data.pantheon_activity === "object" ? data.pantheon_activity : {};
      const nextSig = `${data.audit_total || 0}|${data.audit_7d_total || 0}|${data.latest_audit_at || ""}|${JSON.stringify(data.status_counts || {})}|${Object.keys(pActObj).sort().map((k) => { const r = pActObj[k] || {}; return `${k}:${r.status || ""}:${r.event_count || 0}:${r.event_count_7d || 0}:${r.last_seen_at || ""}`; }).join(",")}`;
      if (fromPulse && panelLastDataSig.get("agents") === nextSig) {
        return;
      }
      panelLastDataSig.set("agents", nextSig);
      panelMeasurementState.agents = "measured";
      panelMeasurementState.pantheon = "measured";
      liveSummaryCache = data;
      const pAct = data.pantheon_activity || {};
      const tzLabel = getLocalTzLabel();
      const recent24hSet = new Set();
      AGENTS.forEach((a) => {
        const rec = pAct[a.name];
        if (!rec) {
          a.status = "unobserved";
          a.statusLabel = "미측정";
          a.tone = "neutral";
          a.observed = false;
          a.liveEventCount = null;
          a.liveEventCount7d = null;
          a.lastSeenEpochMs = 0;
          a.recent24h = false;
          a.liveModes = [];
          a.liveRecentActions = [];
          a.since = "-";
          a.incident = "-";
          a.workHeadline = "";
          a.work = "수집된 실측 활동 데이터가 없습니다 (미측정)";
          return;
        }
        const meta = statusMetaForLive(rec.status);
        a.status = meta.status;
        a.statusLabel = meta.label;
        a.tone = meta.tone;
        a.observed = rec.observed !== false;
        a.liveEventCount = Number(rec.event_count || 0);
        a.liveEventCount7d = rec.event_count_7d != null ? Number(rec.event_count_7d) : null;
        a.recent24h = Boolean(rec.recent_24h);
        if (a.recent24h) recent24hSet.add(a.name);
        a.liveModes = Array.isArray(rec.modes) ? rec.modes : [];
        a.liveRecentActions = Array.isArray(rec.top_actions) ? rec.top_actions : [];
        if (a.liveEventCount > 0) {
          const tsMs = parseEventEpochMs(rec);
          a.lastSeenEpochMs = tsMs != null ? tsMs : 0;
          a.since = tsMs != null ? H.timestamp(tsMs) : (rec.last_seen_at ? H.timestamp(rec.last_seen_at) : "-");
          a.rawIncidentKey = rec.latest_action_kind || "";
          const copy = H.composeIncidentCopy({
            agent: a.name,
            action_kind: rec.latest_action_kind || "",
            target_resource_name: rec.latest_target_name || "",
            rule_id: rec.latest_rule_id || "",
            remediation_action: rec.latest_remediation_action || "",
            severity: rec.latest_severity || "",
            mode: a.liveModes[0] || ""
          });
          a.incidentLabel = copy.targetDisplay
            ? `${copy.targetDisplay}${copy.sevKo ? ` · ${copy.sevKo}` : ""}`
            : (copy.ruleKo || copy.actionKo);
          a.incident = a.incidentLabel;
          a.workHeadline = copy.targetDisplay || copy.ruleKo || copy.remedKo ? copy.headline : copy.actionKo;
          a.liveDirectCount = Number(rec.direct_event_count || 0);
          a.liveAttributedCount = Number(rec.attributed_event_count || 0);
          const modeLabel = a.liveModes.length ? a.liveModes.map((mv) => H.modeShort(mv)).join(" · ") : "기록 없음";
          a.work = copy.targetDisplay || copy.ruleKo || copy.remedKo
            ? `${copy.headline} · 누적 ${a.liveEventCount.toLocaleString()}건 (${modeLabel})`
            : `누적 관측 ${a.liveEventCount.toLocaleString()}건 · ${copy.actionKo} · ${modeLabel}`;
        } else {
          const handled = Number(rec.handled_event_count_7d || 0);
          a.lastSeenEpochMs = 0;
          a.since = handled && rec.last_handled_epoch_ms ? H.timestamp(rec.last_handled_epoch_ms) : "기록 없음";
          a.rawIncidentKey = "";
          a.incidentLabel = handled ? "조치가 필요한 일 없음" : "활동 없음 · 대기";
          a.incident = a.incidentLabel;
          a.liveDirectCount = 0;
          a.liveAttributedCount = 0;
          a.workHeadline = "";
          a.work = handled
            ? `최근 7일 동안 이벤트 ${handled.toLocaleString()}건을 확인했고, 기록할 조치는 없었습니다.`
            : "최근 관측된 활동이 없어 대기 중입니다.";
        }
      });
      if (recent24hSet.size > 0) {
        liveRecentActiveAgents.clear();
        recent24hSet.forEach((nm) => liveRecentActiveAgents.add(nm));
      }
      // On initial Live load (before any manual selection or deep-link), focus the most recently active agent
      const hasItemDeepLink = Boolean(new URLSearchParams(window.location.search).get("item"));
      const freshest = [...AGENTS]
        .filter((x) => (x.liveEventCount || 0) > 0)
        .sort((x, y) => ((y.lastSeenEpochMs || 0) - (x.lastSeenEpochMs || 0)) || ((y.liveEventCount || 0) - (x.liveEventCount || 0)))[0];
      if (!agState.userPicked && !hasItemDeepLink && freshest) {
        agState.selected = freshest.name;
      }
      if (!orgState.userPicked && !hasItemDeepLink && freshest) {
        orgState.selected = freshest.name;
      }
      const auditTotal = Number(data.audit_total || 0);
      const orgBadge = document.getElementById("orgInvariantBadge");
      if (orgBadge && data.status_counts) {
        const wCnt = recent24hSet.size;
        const latestRel = data.latest_audit_at ? formatRelativeAgeKo(data.latest_audit_at) : "";
        setBadgeTextSafe(
          orgBadge,
          "live",
          `승인(Var) ≠ 실행(Thor) · 38종 전담 · 24h 활성 ${wCnt}명${latestRel ? ` · 최신 ${latestRel}` : ""}`
        );
      }
      const latestRelForPulse = data.latest_audit_at ? formatRelativeAgeKo(data.latest_audit_at) : "";
      updateLiveBoundaryBadge(
        "measured",
        `실측 연결됨 (누적 ${auditTotal.toLocaleString()}건)`,
        data.status_counts
      );
      if (agentsSseState !== "paused" && agentsSseState !== "stopped") {
        const pulseTextEl = document.getElementById("agLivePulseText");
        const curPulseTxt = pulseTextEl ? String(pulseTextEl.textContent || "").trim() : "";
        if (!curPulseTxt || curPulseTxt.includes("확인 중") || curPulseTxt === "실시간 스트림") {
          updateLivePulseBanner(
            "measured",
            `실시간 연동됨 · 누적 ${auditTotal.toLocaleString()}건`,
            latestRelForPulse ? `최신 ${latestRelForPulse}` : "동기화됨",
            false
          );
        }
      }
      if (data.inventory_telemetry) {
        ingestObserverTelemetry(data.inventory_telemetry, { pulse: false });
      }
      renderAgentsPanel();
      highlightOrgNode(orgState.selected);
      renderOrgInspector(orgState.selected);
      if (hoState.measured || activePanelId() === "handover") {
        renderHandoverChecklist();
      }
      if (skillState.measured && activePanelId() === "skills") {
        renderSkillsPanel();
      }
      hydrateAgentNodeTooltips();
      applyDomainI18nSync(document.querySelector('[data-panel-id="agents"]'));
      applyDomainI18nSync(document.querySelector('[data-panel-id="pantheon"]'));
      // Seed hover popover with the most recently active agents on first summary load
      if (liveRecentBriefings.length === 0) {
        const topActive = AGENTS
          .filter((x) => (x.liveEventCount || 0) > 0)
          .sort((x, y) => ((y.lastSeenEpochMs || 0) - (x.lastSeenEpochMs || 0)) || ((y.liveEventCount || 0) - (x.liveEventCount || 0)))
          .slice(0, 3);
        topActive.reverse().forEach((x) => {
          pushLiveBriefing(x.name, x.incidentLabel || x.work);
        });
      }
      if (!fromPulse) {
        Shimmer.bg(document.getElementById("agLivePulseBanner"), 950);
        tryResolvePendingDeepLink("agents", opts);
        tryResolvePendingDeepLink("pantheon", opts);
      }
    }

    let pantheonReqSeq = 0;
    let pantheonAbortCtrl = null;
    async function fetchPantheonAgentLive(agentName) {
      const live = window.fdaiV1Live;
      if (!live || !isLiveModeNow() || typeof live.fetchJson !== "function") return;
      if (pantheonAbortCtrl) {
        try { pantheonAbortCtrl.abort(); } catch (_e) { window.__fdaiReportDiag?.("agents", _e); }
      }
      const ctrl = typeof AbortController === "function" ? new AbortController() : null;
      pantheonAbortCtrl = ctrl;
      const myPanSeq = ++pantheonReqSeq;
      const mySeq = liveHydrateSeq;
      const slug = safeAgentSlug(agentName);
      let res;
      try {
        res = await live.fetchJson(
          `/api/v1/agents/pantheon/${encodeURIComponent(slug)}`,
          ctrl ? { signal: ctrl.signal } : undefined
        );
      } catch (_err) {
        return;
      }
      if ((ctrl && ctrl.signal.aborted) || myPanSeq !== pantheonReqSeq || mySeq !== liveHydrateSeq || !isLiveModeNow()) return;
      if (!res.ok || !res.data) return;
      const ms = res.data.measurement_status || res.data.measurement_state;
      if (ms !== "measured" || !res.data.live_activity) return;
      const la = res.data.live_activity;
      const a = AGENT_MAP[agentName];
      if (!a) return;
      a.liveEventCount = Number(la.event_count || 0);
      a.observed = la.observed !== false;
      const tsMs = parseEventEpochMs(la);
      if (tsMs != null) a.lastSeenEpochMs = tsMs;
      a.since = tsMs != null ? H.timestamp(tsMs) : (la.last_seen_at ? H.timestamp(la.last_seen_at) : "기록 없음");
      a.liveModes = Array.isArray(la.modes) ? la.modes : [];
      if (Array.isArray(la.items)) {
        const recentItems = la.items.slice(0, 5);
        a.liveRecentItems = recentItems;
        agentRecentCache.set(agentName, { ts: Date.now(), items: recentItems });
      }
      if (orgState.selected === agentName) {
        renderOrgInspector(agentName, { skipFetch: true });
      }
      if (agState.selected === agentName) {
        renderAgentsInspector(agentName, { skipFetch: true });
      }
    }

    function applyLiveHandover(payload, opts) {
      if (!isLiveModeNow()) return;
      const fromPulse = Boolean(opts && opts.fromPulse);
      const data = payload && payload.data;
      if (!data || typeof data !== "object" || !data.map || !Array.isArray(data.map.agents)) {
        applyNotMeasuredPanel("handover", "stewardship_projection_missing");
        return;
      }
      const nextSig = `${data.updated_at || ""}|${data.map.agents.length}|${(data.coverage && Array.isArray(data.coverage.findings)) ? data.coverage.findings.length : 0}`;
      if (fromPulse && panelLastDataSig.get("handover") === nextSig) return;
      panelLastDataSig.set("handover", nextSig);
      const findings = Array.isArray(data.coverage && data.coverage.findings) ? data.coverage.findings : [];
      const findingByAgent = new Map();
      findings.forEach((f) => {
        if (f && f.agent) {
          const arr = findingByAgent.get(f.agent) || [];
          arr.push(f);
          findingByAgent.set(f.agent, arr);
        }
      });

      const hopSec = Number(data.map.hop_timeout_seconds || 900);
      const hopMin = Math.max(1, Math.round(hopSec / 60));

      const seenAgents = new Set();
      data.map.agents.forEach((entry) => {
        const a = AGENT_MAP[entry.name];
        if (!a) return;
        seenAgents.add(entry.name);
        const stewards = Array.isArray(entry.stewards) ? entry.stewards : [];
        const prim = stewards.find((s) => s.duty === "primary") || stewards[0];
        const bkp = stewards.find((s) => s.duty === "backup") || stewards[1];
        a.stewardMeasured = true;
        a.isAutonomousOnly = Boolean(entry.autonomous);
        const primIsPlaceholder = Boolean(prim && isZeroPlaceholderPrincipal(prim.id));
        const bkpIsPlaceholder = Boolean(bkp && isZeroPlaceholderPrincipal(bkp.id));
        a.isPlaceholderSteward = primIsPlaceholder;
        if (entry.autonomous && !prim) {
          a.primary = "자율 운영 예외 (담당자 승인 필수)";
          a.backup = "";
        } else {
          a.primary = prim ? shortPrincipal(prim.id) : "미지정";
          a.backup = bkp && !bkpIsPlaceholder ? shortPrincipal(bkp.id) : "";
        }
        a.sla = (entry.escalation_sla && String(entry.escalation_sla).trim()) ? String(entry.escalation_sla).trim() : `${hopMin}분 내 2차 호출`;
        const agFindings = findingByAgent.get(entry.name) || [];
        a.proposal = primIsPlaceholder || agFindings.some((f) => f.code === "backup_missing" || f.severity === "warning" || f.severity === "warn" || f.severity === "error");
      });
      AGENTS.forEach((a) => {
        if (!seenAgents.has(a.name)) {
          a.stewardMeasured = false;
          a.isPlaceholderSteward = false;
          a.primary = "미측정";
          a.backup = "";
          a.sla = "-";
          a.proposal = false;
        }
      });

      hoState.identityHealthStatus = String((data.identity_health && data.identity_health.status) || "");
      const maintArr = Array.isArray(data.map && data.map.maintainers) ? data.map.maintainers : [];
      hoState.maintainersUnassigned = maintArr.length === 0 || maintArr.every((id) => isZeroPlaceholderPrincipal(id));
      hoState.findingsByAgent = {};
      findingByAgent.forEach((arr, agName) => {
        hoState.findingsByAgent[agName] = arr;
      });
      hoState.baseStewards = {};
      AGENTS.forEach((a) => {
        hoState.baseStewards[a.name] = { primary: a.primary, backup: a.backup, sla: a.sla, proposal: a.proposal, stewardMeasured: a.stewardMeasured, isPlaceholderSteward: Boolean(a.isPlaceholderSteward) };
      });
      const prevOverrides = hoState.overrides && typeof hoState.overrides === "object"
        ? JSON.parse(JSON.stringify(hoState.overrides))
        : {};
      const prevMemos = hoState.memos && typeof hoState.memos === "object"
        ? Object.assign({}, hoState.memos)
        : {};
      hoState.checksByAgent = {};
      hoState.measured = true;
      hoState.memos = liveHoMemos;
      hoState.revision = null;
      hoState.revisionLabel = "실측 동기화됨";
      const updatedMs = parseEventEpochMs(data.updated_at);
      hoState.lastSaved = updatedMs != null
        ? H.timestamp(updatedMs)
        : (data.updated_at ? H.timestamp(data.updated_at) : "미측정");
      applyHoOverridesFromStorage();
      // Preserve in-memory dirty overrides/memos when localStorage is unavailable or mid-edit
      Object.assign(hoState.memos, prevMemos);
      if (Object.keys(prevOverrides).length > 0) {
        Object.entries(prevOverrides).forEach(([nm, ov]) => {
          if (!hoState.overrides[nm] && ov && AGENT_MAP[nm]) {
            hoState.overrides[nm] = ov;
            const a = AGENT_MAP[nm];
            a.stewardMeasured = true;
            a.isPlaceholderSteward = false;
            a.primary = ov.primary || a.primary;
            a.backup = ov.backup != null ? ov.backup : a.backup;
            a.sla = ov.sla || a.sla;
            a.proposal = true;
          }
        });
        renderHoDirtyBar();
      }

      renderHandoverTable();
      renderHandoverChecklist();
      renderAgentsInspector(agState.selected, { skipFetch: true });
      renderOrgInspector(orgState.selected, { skipFetch: true });
      hydrateAgentNodeTooltips();
      if (!fromPulse) {
        Shimmer.bg(document.getElementById("hoFilterSummary"), 950);
        tryResolvePendingDeepLink("handover", opts);
      }
    }

    // <act-heatmap>
    /* The heatmap shows today and the six days before it. Rows are weekdays, Monday first. */
    function actSlotWindow(nowMs, di, si) {
      const now = new Date(nowMs);
      const back = ((now.getDay() + 6) % 7 - di + 7) % 7;
      const at = (hour) => new Date(now.getFullYear(), now.getMonth(), now.getDate() - back, hour).getTime();
      return { fromMs: at(si * 2), toMs: at(si * 2 + 2) };
    }

    /* "future" and "before-first" slots have no data. Only a "measured" slot can hold a real 0. */
    function actSlotState(slot, nowMs, firstRecordMs) {
      if (slot.fromMs > nowMs) return "future";
      if (!(firstRecordMs > 0) || slot.toMs <= firstRecordMs) return "before-first";
      return "measured";
    }

    function actBucketGrid(buckets, nowMs) {
      const grid = Array.from({ length: 7 }, () => Array(12).fill(0));
      buckets.forEach((b) => {
        const ms = b && b.bucket_utc ? new Date(b.bucket_utc).getTime() : NaN;
        if (Number.isNaN(ms)) return;
        const d = new Date(ms);
        const di = (d.getDay() + 6) % 7;
        const si = Math.floor(d.getHours() / 2);
        const slot = actSlotWindow(nowMs, di, si);
        // The same weekday one week ago is not on the grid.
        if (ms < slot.fromMs || ms >= slot.toMs) return;
        grid[di][si] += Number(b.count || 0);
      });
      return grid;
    }

    /* How much of the matching history the loaded records cover. */
    function actCoverage(loaded, total, max) {
      const all = Math.max(Number(total) || 0, loaded);
      return { loaded, total: all, partial: loaded < all, canLoadMore: loaded < all && loaded < max, max };
    }
    // </act-heatmap>

    function actCurrentCoverage() {
      const loaded = Number(actState.returnedRecordCount) || 0;
      const slot = actState.hmSlotFilter;
      const total = slot && slot.count != null ? slot.count : actState.totalRecordCount;
      return actCoverage(loaded, total, Number(actState.recordMax) || loaded);
    }

    function actCoverageText(cov) {
      const n = (v) => v.toLocaleString();
      return cov.partial ? `최신 ${n(cov.loaded)}건 / 전체 ${n(cov.total)}건` : `${n(cov.total)}건`;
    }

    function reloadActivityRecords() {
      if (window.fdaiV1Live && isLiveModeNow() && typeof probeActivityWithFilters === "function") {
        probeActivityWithFilters();
      }
    }

    function createActLoadMoreEl(cov) {
      if (!cov.partial) return null;
      if (!cov.canLoadMore) {
        return createEl("p", { className: "card-desc", style: "margin:6px 8px", text: `한 번에 최신 ${cov.max.toLocaleString()}건까지 표시합니다. 더 오래된 기록은 히트맵에서 시간대를 선택하거나 감사 로그에서 확인하세요.` });
      }
      return createEl("button", {
        type: "button",
        className: "cs-btn cs-btn-sm",
        id: "actLoadOlderBtn",
        style: "width:calc(100% - 8px);margin:4px;justify-content:center",
        attrs: { "data-no-float-open": "true" },
        text: `이전 기록 더 불러오기 (${actCoverageText(cov)})`,
        onClick: () => {
          actState.fetchLimit = Math.min(cov.max, (Number(actState.fetchLimit) || 120) * 3);
          actState.visibleLimit += 12;
          reloadActivityRecords();
        }
      });
    }

    function buildLiveHeatmap(data) {
      if (Array.isArray(data.heatmap_buckets)) {
        return { grid: actBucketGrid(data.heatmap_buckets, Date.now()), tz: getLocalTzLabel() };
      }
      if (Array.isArray(data.heatmap) && data.heatmap.length === 7) {
        // Shift UTC 7x12 buckets into browser local timezone so KST/local clock matches
        const offsetHours = -new Date().getTimezoneOffset() / 60;
        const slotShift = Math.round(offsetHours / 2);
        const shifted = Array.from({ length: 7 }, () => Array(12).fill(0));
        for (let di = 0; di < 7; di += 1) {
          const row = Array.isArray(data.heatmap[di]) ? data.heatmap[di] : [];
          for (let si = 0; si < 12; si += 1) {
            const cnt = Number(row[si] || 0);
            if (cnt <= 0) continue;
            const totalSlot = (di * 12 + si + slotShift + 84 * 4) % 84;
            const ndi = Math.floor(totalSlot / 12);
            const nsi = totalSlot % 12;
            shifted[ndi][nsi] += cnt;
          }
        }
        return { grid: shifted, tz: getLocalTzLabel() };
      }
      return null;
    }

