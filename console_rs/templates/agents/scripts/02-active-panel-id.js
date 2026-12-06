    function parseDelibPathSessionId() {
      const m = (location.pathname || "").match(/^\/agents\/deliberations\/([^/?#]+)\/?$/i);
      return m ? decodeURIComponent(m[1]) : "";
    }

    function isDelibPathLocation() {
      return /^\/agents\/deliberations(?:\/[^/?#]+)?\/?$/i.test(location.pathname || "");
    }

    function isDelibCanonicalRouteSupported() {
      if (isDelibPathLocation()) return true;
      const boot = window.__FDAI_V4_BOOTSTRAP__;
      return Boolean(
        boot && (
          boot.deliberationCanonicalRoutes
          || (boot.extra && boot.extra.deliberationCanonicalRoutes)
        )
      );
    }

    function activePanelId() {
      if (isDelibPathLocation()) return "agent-activity";
      if (typeof window.fdaiResolvePanelFromLocation === "function") {
        const resolved = window.fdaiResolvePanelFromLocation();
        if (resolved && PANEL_API_MAP[resolved]) return resolved;
      }
      const m = (location.hash || "").match(/tab=([a-z0-9-]+)/i);
      if (m && PANEL_API_MAP[m[1]]) return m[1];
      const parts = (location.pathname || "").replace(/\/+$/, "").split("/").filter(Boolean);
      if (parts[0] === "agents" && parts[1] && PANEL_API_MAP[parts[1]]) return parts[1];
      return "agents";
    }

    function syncAgentUrlParams(patch, opts) {
      const options = opts || {};
      try {
        const normalized = {};
        Object.entries(patch || {}).forEach(([k, v]) => {
          normalized[k] = (v == null || v === "" || v === "all" || v === false) ? null : String(v);
        });
        if (!options.pathname && window.FdaiUrlState && typeof window.FdaiUrlState.set === "function") {
          window.FdaiUrlState.set(normalized, { push: Boolean(options.push) });
          return;
        }
        const url = new URL(location.href);
        if (options.pathname) {
          url.pathname = options.pathname;
        }
        Object.entries(normalized).forEach(([k, v]) => {
          if (v == null) {
            url.searchParams.delete(k);
          } else {
            url.searchParams.set(k, v);
          }
        });
        const nextUrl = `${url.pathname}${url.search}`;
        const curUrl = `${location.pathname}${location.search}`;
        if (nextUrl === curUrl) return;
        const panelId = activePanelId();
        if (options.push) {
          history.pushState({ panelId }, "", nextUrl);
        } else {
          history.replaceState({ panelId }, "", nextUrl);
        }
      } catch (_e) { window.__fdaiReportDiag?.("agents", _e); }
    }

    function syncDelibUrl(sessionId, opts) {
      const options = opts || {};
      const cleanId = String(sessionId || "").trim();
      const useCanonicalPath = isDelibCanonicalRouteSupported();
      const patch = Object.assign({}, options.extra || {});
      if (useCanonicalPath) {
        const nextPath = cleanId
          ? `/agents/deliberations/${encodeURIComponent(cleanId)}`
          : "/agents/deliberations";
        patch.view = null;
        patch.tab = null;
        patch.delib = null;
        syncAgentUrlParams(patch, { pathname: nextPath, push: Boolean(options.push) });
      } else {
        patch.view = "deliberations";
        patch.tab = null;
        patch.delib = cleanId || null;
        syncAgentUrlParams(patch, { pathname: "/agents/agent-activity", push: Boolean(options.push) });
      }
    }

    const Sel = {
      api() {
        return window.fdaiV4Selection && typeof window.fdaiV4Selection === "object"
          ? window.fdaiV4Selection
          : null;
      },
      get() {
        const sp = new URLSearchParams(location.search || "");
        return (sp.get("item") || sp.get("agent") || "").trim();
      },
      set(itemId, opts) {
        pendingDeepLinkItem = String(itemId || "");
        pendingDeepLinkPanel = activePanelId();
        pendingDeepLinkOpenDrawer = false;
        pendingDeepLinkNeedsFocus = false;
        const api = this.api();
        if (api && typeof api.setSelectedItem === "function") {
          api.setSelectedItem(itemId, opts || {});
          return;
        }
        try {
          const url = new URL(location.href);
          if (itemId) url.searchParams.set("item", String(itemId));
          else url.searchParams.delete("item");
          history.replaceState(null, "", `${url.pathname}${url.search}${url.hash}`);
        } catch (_e) { window.__fdaiReportDiag?.("agents", _e); }
      },
      syncIfActive(panelId, itemId, opts) {
        if (!itemId) return;
        if (activePanelId() === panelId) {
          this.set(itemId, opts);
        }
      },
      buildUrl(panelId, itemId, extra) {
        if (["agents", "pantheon", "handover", "agent-activity", "skills", "capabilities"].includes(panelId)) {
          const url = new URL(panelId === "agents" ? "/agents" : `/agents/${panelId}`, location.origin);
          if (itemId) url.searchParams.set("item", String(itemId));
          const current = new URLSearchParams(location.search);
          const scope = current.get("sub") || current.get("subscription") || current.get("scope");
          if (scope) url.searchParams.set("sub", scope);
          Object.entries(extra || {}).forEach(([key, value]) => {
            if (value != null && value !== "") url.searchParams.set(key, String(value));
          });
          return `${url.pathname}${url.search}`;
        }
        const api = this.api();
        if (api && typeof api.buildItemUrl === "function") {
          return api.buildItemUrl(panelId, itemId, extra);
        }
        const canonicalFallback = {
          "hil-queue": "/operations/hil-queue",
          approvals: "/operations/hil-queue",
          audit: "/evidence/audit",
          trace: "/evidence/trace",
          rules: "/governance/rules",
          ontology: "/governance/ontology",
          "promotion-gates": "/governance/promotion-gates",
          deliberations: "/agents/agent-activity?view=deliberations"
        };
        const base = canonicalFallback[panelId] || `/${panelId}`;
        const url = new URL(base, location.origin);
        if (itemId) url.searchParams.set("item", String(itemId));
        Object.entries(extra || {}).forEach(([key, value]) => {
          if (value != null && value !== "") url.searchParams.set(key, String(value));
        });
        return `${url.pathname}${url.search}`;
      },
      copyLink(panelId, itemId, label, triggerBtn) {
        const rel = this.buildUrl(panelId, itemId);
        const full = new URL(rel, location.origin).href;
        return copyText(full, label || "고유 링크", triggerBtn);
      },
      focus(el) {
        if (!el) return;
        const listBox = typeof el.closest === "function" ? el.closest(".wb-list-body") : null;
        if (listBox) {
          const boxRect = listBox.getBoundingClientRect();
          const elRect = el.getBoundingClientRect();
          const delta = (elRect.top - boxRect.top) - (boxRect.height / 2) + (elRect.height / 2);
          listBox.scrollTop = Math.max(0, listBox.scrollTop + delta);
          el.classList.add("is-deeplink-focus");
          setTimeout(() => el.classList.remove("is-deeplink-focus"), 1600);
          return;
        }
        const api = this.api();
        if (api && typeof api.focusItemElement === "function") {
          api.focusItemElement(el);
          return;
        }
        try { el.scrollIntoView({ block: "center", behavior: "smooth" }); } catch (_e) { window.__fdaiReportDiag?.("agents", _e); }
      }
    };

    function createCopyLinkBtn(panelId, itemId, label) {
      return createEl("button", {
        type: "button",
        className: "cs-btn cs-btn-sm",
        attrs: { "data-action-surface": "copy" },
        text: "고유 링크 복사",
        onClick: (ev) => {
          Sel.copyLink(panelId, itemId, label, ev.currentTarget);
        }
      });
    }

    const Shimmer = {
      api() {
        return (window.fdaiV4Shimmer && typeof window.fdaiV4Shimmer === "object")
          ? window.fdaiV4Shimmer
          : (window.fdaiV4Live && window.fdaiV4Live.shimmer) || null;
      },
      fallbackTrigger(el, cls, ms) {
        if (!el || !(el instanceof Element)) return;
        const dur = typeof ms === "number" && ms > 0 ? ms : 1150;
        el.classList.remove("fdai-shimmer-border", "fdai-shimmer-bg", "fdai-shimmer-pulse");
        void el.offsetWidth;
        el.classList.add(cls);
        if (el._agShimmerTimer) window.clearTimeout(el._agShimmerTimer);
        el._agShimmerTimer = window.setTimeout(() => {
          el.classList.remove(cls);
          el._agShimmerTimer = null;
        }, dur);
      },
      border(el, ms) {
        if (!el) return;
        const api = this.api();
        if (api && typeof api.border === "function") api.border(el, ms);
        else this.fallbackTrigger(el, "fdai-shimmer-border", ms);
      },
      bg(el, ms) {
        if (!el) return;
        const api = this.api();
        if (api && typeof api.bg === "function") api.bg(el, ms);
        else this.fallbackTrigger(el, "fdai-shimmer-bg", ms);
      },
      pulse(el, ms) {
        if (!el) return;
        const api = this.api();
        if (api && typeof api.pulse === "function") api.pulse(el, ms);
        else this.fallbackTrigger(el, "fdai-shimmer-pulse", ms);
      },
      markStreaming(el, active) {
        if (!el) return;
        const api = this.api();
        if (api && typeof api.markStreaming === "function") api.markStreaming(el, active);
        else if (el instanceof Element) el.classList.toggle("fdai-live-streaming", Boolean(active));
      }
    };

    const liveRecentActiveAgents = new Set();
    const liveRecentBriefings = [];

    function syncStreamingContainers(active) {
      const on = Boolean(active) && isLiveModeNow();
      const ids = [
        "agLivePulseBanner",
        "actLivePulseBanner",
        "actPaneSwimlane",
        "actPaneLiveLog",
        "actPaneHeatmap"
      ];
      ids.forEach((id) => {
        const el = document.getElementById(id);
        if (el) Shimmer.markStreaming(el, on && !(id === "actPaneLiveLog" && actState.logPaused));
      });
    }

    function setBadgeTextSafe(el, tone, text) {
      if (!el) return;
      if (el.classList.contains("cs-status-inline") || ["actViewStatus", "actLiveBadge", "hoChecklistBadge", "hoFilterSummary", "skillLiveBadge", "capLiveBadge", "orgInvariantBadge"].includes(el.id)) {
        setStatusInlineSafe(el, tone, text);
        return;
      }
      el.className = `cs-badge tone-${safeTone(tone)}`;
      el.replaceChildren();
      const dot = document.createElement("span");
      dot.className = "cs-dot";
      el.appendChild(dot);
      el.appendChild(document.createTextNode(String(text || "")));
    }

    const AGENT_HANDOFF_GRAPH = {
      Odin: { upstream: ["Forseti", "Heimdall", "Norns"], downstream: ["Thor", "Saga", "Mimir", "Muninn"] },
      Huginn: { upstream: [], downstream: ["Heimdall", "Muninn"] },
      Heimdall: { upstream: ["Huginn", "Freyr"], downstream: ["Forseti", "Odin", "Vidar"] },
      Forseti: { upstream: ["Heimdall", "Njord", "Freyr", "Mimir"], downstream: ["Var", "Odin", "Saga"] },
      Var: { upstream: ["Forseti", "Loki"], downstream: ["Thor", "Bragi", "Saga"] },
      Thor: { upstream: ["Var", "Odin"], downstream: ["Vidar", "Saga"] },
      Vidar: { upstream: ["Thor", "Heimdall"], downstream: ["Saga", "Norns"] },
      Bragi: { upstream: ["Odin", "Var", "Muninn"], downstream: ["Saga"] },
      Njord: { upstream: ["Muninn"], downstream: ["Forseti", "Bragi"] },
      Freyr: { upstream: ["Huginn", "Heimdall"], downstream: ["Forseti"] },
      Loki: { upstream: ["Forseti"], downstream: ["Var", "Vidar", "Saga"] },
      Mimir: { upstream: ["Norns", "Odin"], downstream: ["Forseti"] },
      Muninn: { upstream: ["Huginn", "Odin"], downstream: ["Heimdall", "Njord", "Bragi"] },
      Saga: { upstream: ["Forseti", "Var", "Thor", "Vidar", "Odin"], downstream: ["Norns"] },
      Norns: { upstream: ["Saga", "Vidar"], downstream: ["Mimir", "Odin"] }
    };

    const agentRecentCache = new Map();
    let agentDetailReqSeq = 0;

    function getPantheonTotalEvents() {
      if (liveSummaryCache && typeof liveSummaryCache.audit_total === "number" && liveSummaryCache.audit_total > 0) {
        return liveSummaryCache.audit_total;
      }
      return AGENTS.reduce((acc, a) => acc + (typeof a.liveEventCount === "number" ? a.liveEventCount : 0), 0);
    }

    function getMaxAgentEvents() {
      let mx = 0;
      AGENTS.forEach((a) => {
        if (typeof a.liveEventCount === "number" && a.liveEventCount > mx) mx = a.liveEventCount;
      });
      return mx;
    }

    let agentDetailAbortCtrl = null;
    async function fetchAgentRecentEvents(agentName) {
      const live = window.fdaiV4Live;
      if (!live || !isLiveModeNow() || typeof live.fetchJson !== "function") return;
      const a = AGENT_MAP[agentName];
      if (!a) return;
      const cached = agentRecentCache.get(agentName);
      if (cached && (Date.now() - cached.ts) < 30000) {
        a.liveRecentItems = cached.items;
        return;
      }
      if (agentDetailAbortCtrl) {
        try { agentDetailAbortCtrl.abort(); } catch (_e) { window.__fdaiReportDiag?.("agents", _e); }
      }
      const ctrl = typeof AbortController === "function" ? new AbortController() : null;
      agentDetailAbortCtrl = ctrl;
      const mySeq = ++agentDetailReqSeq;
      const myHydrate = liveHydrateSeq;
      let res;
      try {
        res = await live.fetchJson(
          `/api/v4/agents/pantheon/${encodeURIComponent(a.id)}`,
          ctrl ? { signal: ctrl.signal } : undefined
        );
      } catch (_err) {
        return;
      }
      if ((ctrl && ctrl.signal.aborted) || mySeq !== agentDetailReqSeq || myHydrate !== liveHydrateSeq || !isLiveModeNow()) return;
      if (!res.ok || !res.data) return;
      const ms = res.data.measurement_status || res.data.measurement_state;
      if (ms !== "measured" || !res.data.live_activity) return;
      const la = res.data.live_activity;
      const items = Array.isArray(la.items) ? la.items.slice(0, 4) : [];
      agentRecentCache.set(agentName, { ts: Date.now(), items });
      a.liveRecentItems = items;
      if (la.event_count != null) a.liveEventCount = Number(la.event_count);
      if (Array.isArray(la.modes)) a.liveModes = la.modes;
      const tsMs = parseEventEpochMs(la);
      if (tsMs != null) a.since = H.timestamp(tsMs);
      if (agState.selected === agentName) {
        renderAgentsInspector(agentName, { skipFetch: true });
        renderCanvasSummaryCard(agentName);
      }
      const bd = document.getElementById("fdaiDrawerBackdrop");
      if (bd && !bd.hidden && bd.getAttribute("data-drawer-agent") === agentName) {
        openSafeAgentDrawer(a, { skipFetch: true });
      }
    }

    function formatRelativeAgeKo(tsInput) {
      const ms = typeof tsInput === "number" ? tsInput : parseEventEpochMs(tsInput);
      if (ms == null || ms <= 0) return "";
      const diffSec = Math.max(0, Math.round((Date.now() - ms) / 1000));
      if (diffSec < 60) return "방금 전";
      const diffMin = Math.floor(diffSec / 60);
      if (diffMin < 60) return `${diffMin}분 전`;
      const diffHr = Math.floor(diffMin / 60);
      if (diffHr < 24) return `${diffHr}시간 전`;
      const diffDay = Math.floor(diffHr / 24);
      if (diffDay === 1) return "어제";
      return `${diffDay}일 전`;
    }

    function buildRichAgentBlocks(a, opts) {
      const options = opts || {};
      const liveMode = isLiveModeNow();
      const totalAll = getPantheonTotalEvents();
      const evCount = typeof a.liveEventCount === "number" ? a.liveEventCount : null;
      const sharePct = (evCount != null && totalAll > 0) ? Math.round((evCount / totalAll) * 1000) / 10 : null;
      const modeVal = a.liveModes && a.liveModes.length
        ? a.liveModes.map((mv) => H.modeShort(mv)).join(" · ")
        : (liveMode ? (evCount != null ? "기록 없음" : "미측정") : "Sample 표본");
      const stewardPrimary = liveMode && !a.stewardMeasured ? "미측정" : a.primary;
      const stewardBackup = liveMode && !a.stewardMeasured
        ? "미측정"
        : (a.backup || (a.name === "Loki" || a.isAutonomousOnly ? "자율 예외 (승인 필요)" : "미지정"));

      const blocks = [];

      // Block 1: 3-second operator briefing
      const sharePhrase = sharePct != null && evCount > 0
        ? `전체 판테온 활동의 ${sharePct}% (${evCount.toLocaleString()} / ${totalAll.toLocaleString()}건)를 처리 중입니다. `
        : (liveMode && (a.status === "idle" || a.status === "unobserved")
            ? "현재 대기 또는 미확인 상태입니다: 작업 이력에서 과거 기록을 보거나 담당자·인수인계에서 백업 체계를 점검하세요. "
            : "");
      blocks.push(createSummaryCallout(`${sharePhrase}${a.work} · ${a.separation}`));

      // Block 2: Activity Share Gauge & Runtime Mode (shared .cs-dr-* primitives + honest unmeasured state)
      const isMeterUnmeasured = liveMode && evCount == null;
      const gaugeFillPct = sharePct != null ? Math.max(evCount > 0 ? 4 : 0, Math.min(100, sharePct)) : (liveMode ? 0 : (a.status === "working" ? 68 : a.status === "watching" ? 36 : 8));
      const eventValText = evCount != null
        ? (evCount > 0 ? `${evCount.toLocaleString()}건 (${sharePct != null ? `${sharePct}%` : "실측"})` : "활동 0건 · 대기")
        : (liveMode ? "미측정" : "Sample 표본");
      const gaugeBar = createEl("div", {
        className: `cs-dr-meter${isMeterUnmeasured ? " is-unmeasured" : ""}`,
        attrs: {
          "data-ut-title": `${a.name} 활동 비중`,
          "data-ut-val": isMeterUnmeasured ? "미측정" : `${gaugeFillPct}%`,
          "data-ut-body": isMeterUnmeasured
            ? "운영 이력 활동량이 아직 수집되지 않아 0%로 대체하지 않습니다."
            : `전체 판테온 활동 대비 ${a.name} 처리 비중 (${eventValText})`,
          "data-ut-tone": isMeterUnmeasured ? "neutral" : safeTone(a.tone)
        }
      },
        isMeterUnmeasured
          ? null
          : createEl("div", { className: "cs-dr-meter-bar", style: `width:${gaugeFillPct}%;background:${statusDotColor(a.status)}` })
      );
      blocks.push(createEl("div", { className: "ag-dr-section cs-dr-section" },
        createEl("div", { className: "ag-dr-sec-head" },
          createEl("span", { className: "cs-dr-section-title", text: "활동 비중 및 실행 모드" }),
          createEl("span", { className: "cell-mono", text: eventValText })
        ),
        gaugeBar,
        createEl("div", { className: "ag-dr-bar-legend" },
          createEl("span", { text: `모드: ${modeVal}` }),
          createEl("span", { text: `최근 관측: ${a.observed && a.since ? a.since : "미측정"}` })
        )
      ));

      // Block 3: Top Recent Observed Events (deduplicated consecutive repeats + relative age + deep links)
      let recentRows = [];
      if (liveMode) {
        if (Array.isArray(a.liveRecentItems)) {
          const grouped = [];
          a.liveRecentItems.slice(0, 20).forEach((r) => {
            const copy = H.composeIncidentCopy({
              agent: a.name,
              actor: r.actor || a.name,
              action_kind: r.action_kind || "",
              target_resource_name: r.target_resource_name || "",
              target: r.target_resource_ref || "",
              rule_id: r.rule_id || "",
              remediation_action: r.remediation_action || "",
              severity: r.severity || "",
              mode: r.mode || ""
            });
            const rawSummary = r.summary && String(r.summary).trim() ? String(r.summary).trim() : "";
            const isKoreanRichSummary = rawSummary && /[가-힣]/.test(rawSummary);
            const explicitTitle = isKoreanRichSummary ? rawSummary : copy.headline;
            const cid = (r.correlation_id && String(r.correlation_id).trim()) ? String(r.correlation_id).trim() : `audit-seq-${r.seq || 0}`;
            const badge = copy.sevKo || H.stage(r.stage || r.mode || "recorded");
            const tsVal = r.created_at_ms || r.created_at;
            const rel = formatRelativeAgeKo(tsVal);
            const tsLabel = H.timestamp(tsVal);
            const dedupKey = `${explicitTitle}|${badge}`;
            const existing = grouped.find((g) => g.dedupKey === dedupKey);
            if (existing) {
              existing.repeatCount += 1;
              return;
            }
            grouped.push({
              dedupKey,
              repeatCount: 1,
              title: explicitTitle,
              sub: `${rel ? `${rel} · ` : ""}${tsLabel} · ${copy.modeShort}`,
              badge,
              tone: copy.sevKo === "긴급" || copy.sevKo === "높음" ? "sre" : "live",
              href: Sel.buildUrl("agent-activity", `${cid}::seq-${r.seq || 0}`)
            });
          });
          recentRows = grouped.slice(0, 4).map((g) => ({
            title: g.repeatCount > 1 ? `${g.title} (×${g.repeatCount})` : g.title,
            sub: g.sub,
            badge: g.badge,
            tone: g.tone,
            href: g.href
          }));
        } else if (!options.skipFetch) {
          fetchAgentRecentEvents(a.name);
        }
      } else {
        recentRows = TRAJECTORIES.flatMap((tr) => tr.steps.filter((s) => s.agent === a.name).map((s) => ({
          title: `${s.target}: ${s.result}`,
          sub: `${s.time} · ${s.topic}`,
          badge: s.tier,
          tone: s.tone,
          href: Sel.buildUrl("agent-activity", `${tr.id}::${s.id}`)
        }))).slice(0, 4);
      }

      const evList = createEl("div", { className: "ag-dr-event-list" });
      if (recentRows.length > 0) {
        recentRows.forEach((ev) => {
          evList.appendChild(createEl("a", { className: "ag-dr-event-row cs-dr-event-row", href: ev.href },
            createEl("div", { style: "min-width:0;display:grid;gap:2px" },
              createEl("span", { className: "ag-dr-event-title", attrs: { title: ev.title }, text: ev.title }),
              createEl("span", { className: "ag-dr-event-sub", attrs: { title: ev.sub }, text: ev.sub })
            ),
            createStatusInlineEl(ev.tone, `${ev.badge} →`)
          ));
        });
      } else {
        const emptyMsg = liveMode
          ? (evCount === 0
              ? "최근 기록된 활동이 없어 대기 중입니다."
              : (Array.isArray(a.liveRecentItems) ? "표시할 상세 사건 기록이 없습니다." : "최근 실측 사건을 불러오는 중..."))
          : "Sample 표본 이력에 이 에이전트 단계가 없습니다.";
        evList.appendChild(createEl("p", {
          className: "insp-summary",
          style: "color:var(--cs-text-soft);margin:0",
          text: emptyMsg
        }));
      }
      blocks.push(createEl("div", { className: "ag-dr-section cs-dr-section cs-subpanel" },
        createEl("div", { className: "ag-dr-sec-head" },
          createEl("span", { className: "cs-dr-section-title", text: `최근 실측 사건 (Top ${Math.max(recentRows.length, 3)})` }),
          createEl("a", {
            href: Sel.buildUrl("agent-activity", "", { agent: a.name }),
            style: "font-size:12px;color:var(--cs-text-soft);text-decoration:none",
            text: "전체 이력 →"
          })
        ),
        evList
      ));

      // Block 4: Handoff Collaboration Chain & Accountability Steward
      const graph = AGENT_HANDOFF_GRAPH[a.name] || { upstream: [], downstream: [] };
      const chainWrap = createEl("div", { className: "ag-handoff-chain cs-handoff-chain" });
      const pickPeer = (peerName) => {
        const peer = AGENT_MAP[peerName];
        if (!peer) return;
        const activePid = activePanelId();
        if (activePid === "pantheon") {
          if (window.fdaiTip && typeof window.fdaiTip.hide === "function") window.fdaiTip.hide();
          orgState.selected = peer.name;
          orgState.userPicked = true;
          Sel.syncIfActive("pantheon", peer.id);
          highlightOrgNode(peer.name);
          renderOrgInspector(peer.name);
          if (isLiveModeNow() && typeof fetchPantheonAgentLive === "function") {
            fetchPantheonAgentLive(peer.name);
          }
        } else {
          agState.selected = peer.name;
          Sel.syncIfActive("agents", peer.id);
          renderAgentsPanel();
          const bd = document.getElementById("fdaiDrawerBackdrop");
          if (bd && !bd.hidden) openSafeAgentDrawer(peer);
        }
      };
      if (graph.upstream.length) {
        graph.upstream.slice(0, 3).forEach((nm) => {
          chainWrap.appendChild(createEl("button", {
            type: "button", className: "ag-handoff-chip", text: nm,
            onClick: () => pickPeer(nm)
          }));
        });
        chainWrap.appendChild(createEl("span", { text: "→" }));
      }
      chainWrap.appendChild(createEl("span", { className: "ag-handoff-chip is-current", text: a.name }));
      if (graph.downstream.length) {
        chainWrap.appendChild(createEl("span", { text: "→" }));
        graph.downstream.slice(0, 3).forEach((nm) => {
          chainWrap.appendChild(createEl("button", {
            type: "button", className: "ag-handoff-chip", text: nm,
            onClick: () => pickPeer(nm)
          }));
        });
      }
      blocks.push(createEl("div", { className: "ag-dr-section cs-dr-section cs-subpanel" },
        createEl("div", { className: "ag-dr-sec-head" },
          createEl("span", { className: "cs-dr-section-title", text: "협력 핸드오프 및 담당자" }),
          createEl("span", { text: a.branchLabel })
        ),
        chainWrap,
        createKvEl("주 / 백업 담당자", `${stewardPrimary} / ${stewardBackup}`)
      ));

      // Block 5: Next Recommended Actions + Collapsible Technical Details
      const techRows = [
        ["에이전트 식별자", a.id],
        ["역할 정의", a.role],
        ["보고 상위", a.reportsTo],
        ["권한 경계", a.authority],
        ["소유 리소스 유형", `${a.owns.length}종`],
        ["구독 토픽", a.subscribes.join(", ")],
        ["발행 토픽", a.publishes.join(", ")]
      ];
      if (a.rawIncidentKey) techRows.push(["최신 원본 액션 키", a.rawIncidentKey]);
      if (a.liveDirectCount != null) {
        techRows.push(["원장 집계 내역", `직접 ${Number(a.liveDirectCount).toLocaleString()}건 · 귀속 ${Number(a.liveAttributedCount || 0).toLocaleString()}건`]);
      }
      const techDetails = createTechDetailsEl(techRows, [
        createEl("div", { style: "margin-top:4px" },
          createEl("span", { style: "font-size:12px;color:var(--cs-text-soft);display:block;margin-bottom:4px", text: `담당 리소스 유형 (${a.owns.length})` }),
          createCodeChipsEl(a.owns)
        )
      ]);
      if (techDetails) blocks.push(techDetails);

      return blocks;
    }

    function buildAgentChatPrompt(a) {
      if (!a) return "현재 에이전트 현황을 요약해 줘.";
      const liveMode = isLiveModeNow();
      const evTxt = typeof a.liveEventCount === "number"
        ? `최근 7일 활동 ${a.liveEventCount.toLocaleString()}건`
        : (liveMode ? "활동량 미측정" : "표본 기준");
      const ownsKo = a.owns.slice(0, 3).map((r) => H.objectType(r)).join(", ");
      const scopeNote = globalSubScope && globalSubScope !== "all" ? ` [구독 범위: ${globalSubScope}]` : "";
      return cleanParens(
        `${a.name}(${a.shortRole}) 에이전트 현황을 분석해 줘.${scopeNote} 현재 상태: ${a.statusLabel}(${evTxt}), 최근 사건: "${a.work}", 전담 영역: ${ownsKo}, 권한 경계: ${a.authority}. 다음 확인 사항과 안전 절차를 알려 줘.`
      );
    }

    function isInteractiveOverlayOrInputBusy() {
      if (typeof window.fdaiIsChatOpen === "function" && window.fdaiIsChatOpen()) return true;
      const chatSb = document.getElementById("fdaiChatSidebar");
      if (chatSb && !chatSb.hidden) return true;
      const dr = document.getElementById("fdaiDrawerBackdrop");
      if (dr && !dr.hidden) return true;
      const ddr = document.getElementById("delibDrawerBackdrop");
      if (ddr && !ddr.hidden) return true;
      const fdr = document.getElementById("fdaiFloatDrawer");
      if (fdr && !fdr.hidden) return true;
      if (document.querySelector(".wb-col-inspector.is-float-open")) return true;
      const dwb = document.getElementById("delibWorkbench");
      if (dwb && dwb.classList.contains("is-brief-force-open")) return true;
      const ae = document.activeElement;
      if (ae && ae instanceof HTMLElement) {
        const tag = ae.tagName;
        if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" || ae.isContentEditable) return true;
      }
      return false;
    }

    function shouldSuppressAutoInspector(panelId, itemId, opts) {
      if (opts && (opts.fromPulse === true || opts.source === "background")) return true;
      if (typeof window.fdaiIsChatOpen === "function" && window.fdaiIsChatOpen()) return true;
      const chatSb = document.getElementById("fdaiChatSidebar");
      if (chatSb && !chatSb.hidden) return true;
      try {
        const sp = new URLSearchParams(location.search || "");
        if (sp.has("chat")) return true;
      } catch (_e) { window.__fdaiReportDiag?.("agents", _e); }
      if (typeof window.fdaiIsDeepLinkInspectorSuppressed === "function"
          && window.fdaiIsDeepLinkInspectorSuppressed(panelId, itemId)) {
        return true;
      }
      return false;
    }

    let lastAgentDrawerTrigger = null;
    function closeSafeAgentDrawer(opts) {
      const bd = document.getElementById("fdaiDrawerBackdrop");
      if (!bd || bd.hidden) return;
      const closedAgent = bd.getAttribute("data-drawer-agent") || "";
      const closedObj = closedAgent ? AGENT_MAP[closedAgent] : null;
      if (typeof window.fdaiMarkDeepLinkInspectorDismissed === "function") {
        const tok = (closedObj && closedObj.id) || Sel.get() || closedAgent;
        if (tok) window.fdaiMarkDeepLinkInspectorDismissed("agents", tok);
      }
      bd.hidden = true;
      bd.removeAttribute("data-drawer-agent");
      const askBtnClose = document.getElementById("fdaiDrawerAskChat");
      if (askBtnClose) delete askBtnClose.dataset.askPrompt;
      if (!opts || opts.clearSelection !== false) {
        if (window.fdaiV4Selection && typeof window.fdaiV4Selection.clearSelectedItem === "function") {
          window.fdaiV4Selection.clearSelectedItem();
        } else if (window.FdaiUrlState && typeof window.FdaiUrlState.set === "function") {
          window.FdaiUrlState.set({ item: null });
        }
      }
      const trigger = lastAgentDrawerTrigger;
      lastAgentDrawerTrigger = null;
      if (trigger && trigger instanceof HTMLElement && document.contains(trigger)) {
        try { trigger.focus(); } catch (_e) { window.__fdaiReportDiag?.("agents", _e); }
      }
    }

    let activeDrawerAgent = null;
    function openSafeAgentDrawer(a, opts) {
      if (!a) return;
      activeDrawerAgent = a;
      if (opts && (opts.auto === true || opts.fromPulse === true || opts.source === "deeplink")) {
        if (shouldSuppressAutoInspector("agents", a.id || a.name, opts)) return;
      }
      lastAgentDrawerTrigger = (opts && opts.triggerEl instanceof HTMLElement)
        ? opts.triggerEl
        : (document.activeElement instanceof HTMLElement ? document.activeElement : null);
      Sel.syncIfActive("agents", a.id);
      const floatScrim = document.getElementById("fdaiFloatDrawerScrim");
      if (floatScrim && !floatScrim.hidden) floatScrim.click();
      const bd = document.getElementById("fdaiDrawerBackdrop");
      const t = document.getElementById("fdaiDrawerTitle");
      const m = document.getElementById("fdaiDrawerMeta");
      const b = document.getElementById("fdaiDrawerBody");
      const f = document.getElementById("fdaiDrawerFacts");
      const foot = document.querySelector("#fdaiDrawerPanel .drawer-foot");
      if (!bd) return;
      bd.setAttribute("data-drawer-agent", a.name);
      if (t) t.textContent = `${a.name} · ${a.shortRole}`;
      if (m) {
        m.replaceChildren(
          createBadgeEl(a.tone, a.statusLabel),
          createEl("span", { text: `${a.branchLabel} · ${a.layerLabel}` })
        );
      }
      if (b) {
        b.hidden = true;
        b.textContent = "";
      }
      if (f) {
        f.replaceChildren(...buildRichAgentBlocks(a, opts));
      }

      if (foot) {
        let copyBtn = document.getElementById("fdaiDrawerCopyLink");
        if (!copyBtn) {
          copyBtn = createEl("button", { type: "button", id: "fdaiDrawerCopyLink", className: "cs-btn cs-btn-sm", attrs: { "data-action-surface": "copy" }, text: "링크 복사" });
          foot.prepend(copyBtn);
        }
        copyBtn.hidden = false;
        if (copyBtn.dataset.fdaiBound !== "1") {
          copyBtn.dataset.fdaiBound = "1";
          copyBtn.addEventListener("click", (ev) => {
            const cur = activeDrawerAgent;
            if (!cur) return;
            Sel.copyLink("agents", cur.id, `${cur.name} 고유 링크`, ev.currentTarget);
          });
        }

        let jmp = document.getElementById("fdaiDrawerJump");
        if (!jmp) {
          jmp = createEl("a", { id: "fdaiDrawerJump", className: "cs-btn cs-btn-sm cs-btn-accent", attrs: { "data-action-surface": "navigate" } });
          foot.prepend(jmp);
        }
        jmp.href = Sel.buildUrl("agent-activity", "", { agent: a.name });
        jmp.textContent = `${a.name} 작업 이력 보기`;
        jmp.hidden = false;
      }

      const askBtn = document.getElementById("fdaiDrawerAskChat");
      if (askBtn) {
        askBtn.dataset.askPrompt = buildAgentChatPrompt(a);
      }

      bd.hidden = false;
      applyDomainI18nSync(bd);
      document.getElementById("fdaiDrawerClose")?.focus();
    }

    const ALLOWED_TONES = new Set(["live", "sre", "human", "sec", "neutral", "auto"]);
    const ALLOWED_PHASE_STATES = new Set(["done", "attention", "pending"]);

    function safeTone(tone) {
      return ALLOWED_TONES.has(tone) ? tone : "neutral";
    }

    function safePhaseState(state) {
      return ALLOWED_PHASE_STATES.has(state) ? state : "pending";
    }

    function safeAgentSlug(name) {
      const a = AGENT_MAP[name];
      if (a) return a.id;
      const hit = AGENTS.find((item) => item.id === String(name || "").toLowerCase() || item.name.toLowerCase() === String(name || "").toLowerCase());
      return hit ? hit.id : "odin";
    }

    function statusDotColor(status) {
      if (status === "working") return "var(--sig-sre)";
      if (status === "watching") return "var(--sig-live)";
      if (status === "idle") return "var(--sig-human)";
      return "var(--cs-text-soft)";
    }

    function i18nText(koText) {
      if (window.fdaiV4I18n && typeof window.fdaiV4I18n.t === "function") {
        return window.fdaiV4I18n.t(koText);
      }
      return String(koText ?? "");
    }

    function applyDomainI18nSync(rootEl) {
      if (!rootEl) return;
      if (window.fdaiV4I18n && typeof window.fdaiV4I18n.isEn === "function" && window.fdaiV4I18n.isEn() && typeof window.fdaiV4I18n.apply === "function") {
        window.fdaiV4I18n.apply("en", rootEl);
      }
    }

    function showLocalToast(msg) {
      let el = document.getElementById("fdaiToast");
      if (!el) {
        el = document.createElement("div");
        el.id = "fdaiToast";
        el.className = "fdai-toast";
        el.setAttribute("role", "status");
        el.setAttribute("aria-live", "polite");
        document.body.appendChild(el);
      }
      el.textContent = i18nText(msg);
      el.hidden = false;
      window.clearTimeout(window.__agToastTimer);
      window.__agToastTimer = window.setTimeout(() => { el.hidden = true; }, 2600);
    }

    function flashButtonFeedback(btn, okText = "복사됨 ✓", durationMs = 1800) {
      if (!(btn instanceof HTMLElement)) return;
      if (!btn.__fbOriginalChildren) btn.__fbOriginalChildren = Array.from(btn.childNodes);
      btn.textContent = i18nText(okText);
      btn.classList.add("is-feedback-ok");
      if (btn.__fbTimer) window.clearTimeout(btn.__fbTimer);
      btn.__fbTimer = window.setTimeout(() => {
        btn.replaceChildren(...btn.__fbOriginalChildren);
        btn.__fbOriginalChildren = null;
        btn.classList.remove("is-feedback-ok");
        btn.__fbTimer = null;
      }, durationMs);
    }

    function exportCsvSafe(filename, headers, rows) {
      const translateCell = (val) => {
        if (typeof val === "string" && window.fdaiV4I18n && typeof window.fdaiV4I18n.isEn === "function" && window.fdaiV4I18n.isEn()) {
          return window.fdaiV4I18n.t(val);
        }
        return val;
      };
      const escCell = (val) => {
        let s = String(translateCell(val) ?? "").replace(/\r?\n/g, " ");
        if (/^[=+\-@\t\r]/.test(s)) s = `'${s}`;
        return /[",]/.test(s) ? `"${s.replace(/"/g, '""')}"` : s;
      };
      const lines = [headers.map(escCell).join(",")];
      (rows || []).forEach((r) => lines.push(r.map(escCell).join(",")));
      const blob = new Blob([`\uFEFF${lines.join("\r\n")}`], { type: "text/csv;charset=utf-8;" });
      const url = URL.createObjectURL(blob);
      const a = document.createElement("a");
      a.href = url;
      a.download = filename;
      document.body.appendChild(a);
      a.click();
      a.remove();
      window.setTimeout(() => URL.revokeObjectURL(url), 1000);
    }

    async function copyText(text, label, triggerBtn) {
      if (!navigator.clipboard || typeof navigator.clipboard.writeText !== "function") {
        showLocalToast("이 브라우저에서는 클립보드에 접근할 수 없습니다. 코드를 선택해 직접 복사하세요.");
        return false;
      }
      try {
        await navigator.clipboard.writeText(String(text));
      } catch (_error) {
        console.warn("FDAI agents clipboard write failed.");
        showLocalToast(`${label} 복사에 실패했습니다. 브라우저의 클립보드 권한을 확인하세요.`);
        return false;
      }
      if (triggerBtn) flashButtonFeedback(triggerBtn, "복사됨 ✓", 1800);
      showLocalToast(`${label} 복사 완료`);
      return true;
    }

    function jumpToTab(panelId) {
      if(window.fdaiNavigatePanel)window.fdaiNavigatePanel(panelId);else location.href=panelId === "agents" ? "/agents" : `/agents/${panelId}`;
      const btn = document.querySelector(`[data-panel-tab="${panelId}"], [data-hub-trigger="${panelId}"]`);
      if (btn) btn.click();
    }

    function askInChat(promptText) {
      const localizedPrompt = i18nText(promptText);
      if (typeof window.fdaiOpenChatWithPrompt !== "function" || window.fdaiOpenChatWithPrompt(localizedPrompt) === false) {
        showLocalToast("채팅 입력창을 열 수 없습니다. 콘솔의 채팅 연결 상태를 확인하세요.");
        return false;
      }
      showLocalToast("채팅에 질문 초안을 열었습니다. 내용을 확인한 뒤 전송하세요.");
      return true;
    }

    /* =======================================================================
       1. AGENTS PANEL (Constellation / Table / Cards + 15-Agent Inspector)
       ======================================================================= */
    function readSessionPref(key, fallback) {
      try {
        const v = window.sessionStorage.getItem(key);
        return v != null ? v : fallback;
      } catch (_e) {
        return fallback;
      }
    }
    function writeSessionPref(key, val) {
      try { window.sessionStorage.setItem(key, String(val)); } catch (_e) { window.__fdaiReportDiag?.("agents", _e); }
    }

    const AGENT_ROLE_GROUP_MAP = {
      Huginn: "observe", Heimdall: "observe", Muninn: "observe", Freyr: "observe",
      Odin: "reason", Mimir: "reason", Norns: "reason", Njord: "reason", Bragi: "reason",
      Forseti: "safety", Var: "safety", Loki: "safety",
      Thor: "execute",
      Vidar: "audit", Saga: "audit"
    };

    const agState = {
      view: ["constellation", "table", "cards"].includes(readSessionPref("fdai:agents:view", "constellation"))
        ? readSessionPref("fdai:agents:view", "constellation")
        : "constellation",
      status: "all",
      layer: "all",
      roleGroup: "all",
      q: "",
      selected: "Odin",
      userPicked: false,
      sort: readSessionPref("fdai:agents:sort", "org"),
      showFlow: true,
      idleCardsCollapsed: readSessionPref("fdai:agents:idleCollapsed", "1") !== "0"
    };

    function filteredAgents() {
      const q = agState.q.trim().toLowerCase();
      return AGENTS.filter((a) => {
        if (agState.status === "active") {
          if (a.status !== "working" && a.status !== "watching") return false;
        } else if (agState.status !== "all" && a.status !== agState.status) {
          return false;
        }
        if (agState.layer !== "all" && a.layer !== agState.layer) return false;
        if (agState.roleGroup !== "all" && AGENT_ROLE_GROUP_MAP[a.name] !== agState.roleGroup) return false;
        if (!q) return true;
        return `${a.name} ${a.role} ${a.shortRole} ${a.work} ${a.owns.join(" ")}`.toLowerCase().includes(q);
      });
    }

    function setInspectorContent(insp, nodes) {
      if (!insp) return null;
      const list = (Array.isArray(nodes) ? nodes : [nodes]).filter((n) => n instanceof Node);
      let body = insp.querySelector(":scope > .ag-insp-body");
      if (!body) {
        body = document.createElement("div");
        body.className = "ag-insp-body";
      }
      body.replaceChildren(...list);
      if (typeof window.fdaiSetInlineInspectorContent === "function") {
        window.fdaiSetInlineInspectorContent(insp, [body]);
      } else {
        const head = insp.querySelector(":scope > .cs-float-inline-head");
        if (head) insp.replaceChildren(head, body);
        else insp.replaceChildren(body);
      }
      applyDomainI18nSync(insp);
      return body;
    }

    function openDomainInspector(inspId, triggerEl, opts) {
      const aside = document.getElementById(inspId);
      if (!aside) return;
      if (opts && (opts.auto === true || opts.fromPulse === true || opts.source === "deeplink")) {
        if (shouldSuppressAutoInspector(opts.panel || activePanelId(), opts.item, opts)) return;
      }
      if (typeof window.fdaiOpenInlineInspector === "function") {
        window.fdaiOpenInlineInspector(aside, triggerEl, opts);
      }
    }

    function hydrateAgentNodeTooltips() {
      const liveMode = isLiveModeNow();
      document.querySelectorAll("#agConstellationSvg [data-ag-node]").forEach((node) => {
        const nm = node.getAttribute("data-ag-node") || "";
        const a = AGENT_MAP[nm];
        if (!a) return;
        const ownsKoTip = a.owns.slice(0, 3).map((r) => H.objectType(r)).join(", ") + (a.owns.length > 3 ? ` 외 ${a.owns.length - 3}종` : "");
        node.setAttribute("data-ut-title", `${a.name} · ${a.shortRole}`);
        node.setAttribute("data-ut-val", a.statusLabel);
        node.setAttribute("data-ut-body", `${a.work} (상위: ${a.reportsTo})`);
        node.setAttribute("data-ut-meta", `전담 영역: ${ownsKoTip} · 클릭하여 우측 상세 열기`);
        node.setAttribute("data-ut-tone", safeTone(a.tone));
      });
      document.querySelectorAll("#agConstellationEdges [data-edge]").forEach((edge) => {
        const pair = (edge.getAttribute("data-edge") || "").split(",");
        if (pair.length !== 2) return;
        const isCollab = edge.classList.contains("is-collab");
        const isStaff = edge.classList.contains("is-staff");
        edge.setAttribute("data-ut-title", isCollab ? `인시던트 협력: ${pair[0]} → ${pair[1]}` : `보고 연결: ${pair[0]} ↔ ${pair[1]}`);
        edge.setAttribute("data-ut-val", isCollab ? (liveMode ? "중앙 이벤트 통로" : "예제 장애 협업") : isStaff ? "직속 스태프" : "중앙 이벤트 통로");
        edge.setAttribute("data-ut-body", isCollab ? "예제 장애 대응 중 중앙 이벤트 통로로 작업을 넘기는 경로입니다." : "에이전트끼리 직접 호출하지 않고 검증된 중앙 이벤트 통로로만 협력합니다.");
        edge.setAttribute("data-ut-tone", isCollab ? "sre" : "auto");
      });
      document.querySelectorAll("#agOrgSvg [data-org-node]").forEach((node) => {
        const nm = node.getAttribute("data-org-node") || "";
        const a = AGENT_MAP[nm];
        if (!a) return;
        const stewardMeta = liveMode && !a.stewardMeasured
          ? "담당자: 미측정 · 클릭하여 계약 확인"
          : `주 담당: ${a.primary} · 백업: ${a.backup || (a.name === "Loki" || a.isAutonomousOnly ? "자율 예외" : "미지정")} · 클릭하여 계약 확인`;
        node.setAttribute("data-ut-title", `${a.name} · ${a.role}`);
        node.setAttribute("data-ut-val", a.branchLabel);
        node.setAttribute("data-ut-body", `${a.separation} · ${a.authority}`);
        node.setAttribute("data-ut-meta", stewardMeta);
        node.setAttribute("data-ut-tone", safeTone(a.tone));
      });
      document.querySelectorAll("#agOrgEdges [data-org-edge]").forEach((edge) => {
        const pair = (edge.getAttribute("data-org-edge") || "").split(",");
        if (pair.length !== 2) return;
        const isStaff = edge.classList.contains("is-staff");
        edge.setAttribute("data-ut-title", `조직 보고 경로: ${pair[0]} → ${pair[1]}`);
        edge.setAttribute("data-ut-val", isStaff ? "Odin 직속" : "3개 운영 분기");
        edge.setAttribute("data-ut-body", "고정된 역할 정의를 지키며 중앙 이벤트 통로로만 협력합니다.");
        edge.setAttribute("data-ut-tone", "auto");
      });
    }

    function renderAgentsInspector(name, opts) {
      const a = AGENT_MAP[name] || AGENTS[0];
      const cardHead = createEl("div", { className: "insp-card" },
        createEl("div", { className: "ag-insp-head" },
          createEl("span", { className: "ag-avatar ag-avatar-lg" }, createIconEl(a.name, "ag-icon ag-icon-lg")),
          createEl("div", null,
            createEl("h4", { text: `${a.name} · ${a.shortRole}` }),
            createEl("p", { text: `${a.branchLabel} · ${a.layerLabel}` })
          )
        ),
        createEl("div", { style: "display:flex;align-items:center;justify-content:space-between;gap:8px" },
          createBadgeEl(a.tone, a.statusLabel),
          createEl("span", { className: "cell-mono", style: "font-size:12px;color:var(--cs-text-soft)", text: a.observed && a.since ? a.since : "미측정" })
        ),
        (() => {
          const latestCorr = (Array.isArray(a.liveRecentItems) && a.liveRecentItems[0] && a.liveRecentItems[0].correlation_id)
            ? String(a.liveRecentItems[0].correlation_id).trim()
            : "";
          const chipRow = createEl("div", { className: "ag-copy-chip-row" });
          const makeCopyChip = (label, rawVal) => createEl("button", {
            type: "button",
            className: "fdai-copy-chip",
            attrs: { "data-copy-value": rawVal, "aria-label": `${label} 복사: ${rawVal}`, title: `${label} 클릭하여 복사` },
            onClick: (ev) => {
              copyText(rawVal, label, ev.currentTarget);
              window.fdaiAnnounce?.(`${label} ${rawVal} 복사됨`);
            }
          },
            createEl("span", { className: "fdai-copy-chip-k", text: label }),
            createEl("code", { className: "fdai-copy-chip-v", text: rawVal })
          );
          chipRow.appendChild(makeCopyChip("에이전트 ID", a.id || a.name.toLowerCase()));
          if (latestCorr) {
            chipRow.appendChild(makeCopyChip("추적 ID", latestCorr));
          }
          return chipRow;
        })()
      );

      const richBlocks = buildRichAgentBlocks(a, opts);

      const btnDrawer = createEl("button", {
        type: "button", className: "insp-action-item",
        attrs: { "data-action-surface": "sidebar" },
        onClick: () => openSafeAgentDrawer(a)
      }, createEl("span", { text: "자세히 보기" }));

      const btnOrg = createEl("button", {
        type: "button", className: "insp-action-item",
        attrs: { "data-action-surface": "navigate" },
        onClick: () => {
          orgState.selected = a.name;
          renderOrgInspector(a.name);
          highlightOrgNode(a.name);
          if (isLiveModeNow() && typeof fetchPantheonAgentLive === "function") {
            fetchPantheonAgentLive(a.name);
          }
          jumpToTab("pantheon");
          Sel.set(a.id);
        }
      }, createEl("span", { text: "역할 · 3개 분기 협력 구조 보기" }));

      const btnAct = createEl("button", {
        type: "button", className: "insp-action-item",
        attrs: { "data-action-surface": "navigate" },
        onClick: () => {
          actState.agent = a.name;
          const sel = document.getElementById("actAgentSelect");
          if (sel) sel.value = a.name;
          renderActivityPanel();
          if (isLiveModeNow() && typeof probeActivityWithFilters === "function") {
            probeActivityWithFilters();
          }
          jumpToTab("agent-activity");
          Sel.set(a.id);
        }
      }, createEl("span", { text: `${a.name} 작업 이력 전체 보기` }));

      const btnHo = createEl("button", {
        type: "button", className: "insp-action-item",
        attrs: { "data-action-surface": "navigate" },
        onClick: () => {
          hoState.target = a.name;
          const sel = document.getElementById("hoTargetSelect");
          if (sel) sel.value = a.name;
          renderHandoverChecklist();
          jumpToTab("handover");
          Sel.set(a.id);
        }
      }, createEl("span", { text: "담당자 · 단독 담당 위험 점검" }));

      const btnAudit = createEl("a", {
        className: "insp-action-item",
        attrs: { "data-action-surface": "navigate" },
        href: Sel.buildUrl("audit", a.id)
      }, createEl("span", { text: "운영 이력 증적 보기" }));

      const btnCross = ["Var", "Thor", "Forseti"].includes(a.name)
        ? createEl("a", {
            className: "insp-action-item",
            attrs: { "data-action-surface": "navigate" },
            href: Sel.buildUrl("hil-queue", a.id)
          }, createEl("span", { text: "승인 요청 대기열 보기" }))
        : createEl("a", {
            className: "insp-action-item",
            attrs: { "data-action-surface": "navigate" },
            href: Sel.buildUrl("ontology", a.owns[0] || a.id)
          }, createEl("span", { text: "온톨로지 담당 영역 보기" }));

      const copySpecBtn = createEl("button", {
        type: "button", className: "cs-btn cs-btn-sm",
        attrs: { "data-action-surface": "copy", "aria-label": `${a.name} 스펙 JSON 복사` },
        text: "스펙 JSON 복사",
        onClick: (ev) => {
          const specPayload = {
            id: a.id, name: a.name, role: a.role, shortRole: a.shortRole,
            branch: a.branch, layer: a.layer, roleGroup: AGENT_ROLE_GROUP_MAP[a.name] || "reason",
            status: a.status, reportsTo: a.reportsTo, owns: a.owns, llm: a.llm
          };
          if (typeof window.fdaiCopyJson === "function") {
            window.fdaiCopyJson(specPayload, ev.currentTarget);
          } else {
            copyText(JSON.stringify(specPayload, null, 2), `${a.name} 스펙 JSON`, ev.currentTarget);
          }
        }
      });

      const addCheckBtn = createEl("button", {
        type: "button", className: "cs-btn cs-btn-sm",
        attrs: { "data-action-surface": "none", "aria-label": `${a.name} 점검 항목을 운영 체크리스트에 추가` },
        text: "체크리스트 추가",
        onClick: (ev) => {
          addAgentsChecklistItem(
            `[에이전트] ${a.name} (${a.statusLabel}) 상태 점검`,
            `${a.shortRole} · 최근 작업: ${a.work || "미측정"}`,
            ev.currentTarget
          );
        }
      });

      const btnRow = createEl("div", { style: "display:flex;gap:6px;flex-wrap:wrap" },
        createCopyLinkBtn("agents", a.id, `${a.name} 고유 링크`),
        copySpecBtn,
        addCheckBtn,
        createEl("button", {
          type: "button", className: "cs-btn cs-btn-accent cs-btn-sm",
          attrs: { "data-action-surface": "chat" },
          text: `${a.name} 질문하기`,
          onClick: () => askInChat(buildAgentChatPrompt(a))
        })
      );

      const cardActions = createEl("div", { className: "insp-card cs-subpanel" },
        createEl("div", { className: "insp-title", text: "권장 다음 행동 · 공유" }),
        btnAct, btnOrg, btnHo, btnAudit, btnCross, btnDrawer, btnRow
      );

      setInspectorContent(document.getElementById("agInspector"), [cardHead, ...richBlocks, cardActions]);
    }

    function renderCanvasSummaryCard(name) {
      const host = document.getElementById("agCanvasSummaryCard");
      if (!host) return;
      const a = AGENT_MAP[name] || AGENTS[0];
      const evTxt = typeof a.liveEventCount === "number"
        ? `작업 이력 ${a.liveEventCount.toLocaleString()}건`
        : "작업 이력 보기";
      const left = createEl("div", { className: "ag-canvas-summary-left" },
        createEl("span", { className: "ag-avatar" }, createIconEl(a.name)),
        createEl("div", { className: "ag-canvas-summary-copy" },
          createEl("div", { className: "ag-canvas-summary-top" },
            createEl("strong", { text: `${a.name} · ${a.shortRole}` }),
            createBadgeEl(a.tone, a.statusLabel),
            createEl("span", { style: "font-size:12px;color:var(--cs-text-soft)", text: a.observed && a.since ? `최근 ${a.since}` : "미측정" })
          ),
          createEl("span", { className: "ag-canvas-summary-line", attrs: { title: a.work }, text: a.work })
        )
      );
      const actions = createEl("div", { className: "ag-canvas-summary-actions" },
        createEl("button", {
          type: "button", className: "cs-btn cs-btn-sm", attrs: { "data-action-surface": "navigate" }, text: evTxt,
          onClick: () => {
            actState.agent = a.name;
            const sel = document.getElementById("actAgentSelect");
            if (sel) sel.value = a.name;
            renderActivityPanel();
            if (isLiveModeNow() && typeof probeActivityWithFilters === "function") {
              probeActivityWithFilters();
            }
            jumpToTab("agent-activity");
            Sel.set(a.id);
          }
        }),
        createEl("button", {
          type: "button", className: "cs-btn cs-btn-accent cs-btn-sm", attrs: { "data-action-surface": "sidebar" }, text: "상세 보기",
          onClick: () => openSafeAgentDrawer(a)
        })
      );
      host.replaceChildren(left, actions);
    }

    let lastConstellationSig = "";
    function syncConstellationSvgModeAndDots(force) {
      const liveMode = isLiveModeNow();
      const sig = `${liveMode ? 1 : 0}|${agState.showFlow ? 1 : 0}|${[...liveRecentActiveAgents].sort().join(",")}|${AGENTS.map((a) => `${a.status}:${a.observed ? 1 : 0}:${a.liveEventCount ?? ""}`).join(";")}`;
      if (!force && sig === lastConstellationSig) return;
      lastConstellationSig = sig;
      document.querySelectorAll("#agConstellationEdges [data-sample-only-edge]").forEach((edge) => {
        edge.style.display = liveMode ? "none" : "";
      });
      const legend = document.getElementById("agConstellationLegend");
      if (legend) {
        legend.textContent = liveMode
          ? "실선: 보고 연결 · 흐르는 선: 실측 활성 경로 · 점선 테두리: 미관측 또는 상태 미확인 (0 대체 금지)"
          : "실선: 보고 연결 · 주황 점선: 활성 인시던트(INC-2026-441) 협력 · 점선 테두리: 상태 미확인 (Sample)";
      }
      AGENTS.forEach((a) => {
        const dot = document.querySelector(`#agConstellationSvg [data-ag-status-dot="${CSS.escape(a.name)}"]`);
        if (dot) {
          dot.setAttribute("fill", statusDotColor(a.status));
        }
        const orgDot = document.querySelector(`#agOrgSvg [data-org-status-dot="${CSS.escape(a.name)}"]`);
        if (orgDot) {
          orgDot.setAttribute("fill", statusDotColor(a.status));
        }
        const orgNode = document.querySelector(`#agOrgSvg [data-org-node="${CSS.escape(a.name)}"]`);
        if (orgNode) {
          const orgRect = orgNode.querySelector(".ag-node-box");
          if (orgRect) {
            if (!a.observed || a.status === "unobserved") {
              orgRect.setAttribute("stroke-dasharray", "4 3");
            } else if (a.name !== "Loki") {
              orgRect.removeAttribute("stroke-dasharray");
            }
          }
          orgNode.classList.toggle("is-idle-node", a.status === "idle" || a.status === "unobserved");
          let orgCntText = orgNode.querySelector("text[data-org-count]");
          const showOrgCnt = typeof a.liveEventCount === "number" && a.liveEventCount > 0;
          if (showOrgCnt && orgRect) {
            if (!orgCntText) {
              orgCntText = document.createElementNS("http://www.w3.org/2000/svg", "text");
              orgCntText.setAttribute("data-org-count", a.name);
              orgCntText.setAttribute("font-size", "12");
              orgCntText.setAttribute("font-weight", "600");
              orgCntText.setAttribute("text-anchor", "end");
              orgCntText.setAttribute("fill", "var(--cs-text-soft)");
              orgCntText.setAttribute("pointer-events", "none");
              orgNode.appendChild(orgCntText);
            }
            // Place count on Row 1 immediately left of status dot so Row 2 role text owns full width
            const ox = Number(orgRect.getAttribute("x") || 0) + Number(orgRect.getAttribute("width") || 176) - 20;
            const oy = Number(orgRect.getAttribute("y") || 0) + 23;
            orgCntText.setAttribute("x", String(ox));
            orgCntText.setAttribute("y", String(oy));
            const ov = Number(a.liveEventCount);
            orgCntText.textContent = ov >= 1000 ? `${(ov / 1000).toFixed(1)}k` : String(ov);
          } else if (orgCntText) {
            orgCntText.remove();
          }
          const isOrgLive = liveMode && (liveRecentActiveAgents.has(a.name) || Boolean(a.justPulsed));
          let orgRing = orgNode.querySelector("rect.fdai-svg-live-ring");
          if (isOrgLive && orgRect) {
            if (!orgRing) {
              orgRing = document.createElementNS("http://www.w3.org/2000/svg", "rect");
              orgRing.setAttribute("class", "fdai-svg-live-ring");
              orgRing.setAttribute("x", String(Number(orgRect.getAttribute("x") || 0) - 3));
              orgRing.setAttribute("y", String(Number(orgRect.getAttribute("y") || 0) - 3));
              orgRing.setAttribute("width", String(Number(orgRect.getAttribute("width") || 176) + 6));
              orgRing.setAttribute("height", String(Number(orgRect.getAttribute("height") || 54) + 6));
              orgRing.setAttribute("rx", "6");
              orgRing.setAttribute("pointer-events", "none");
              orgNode.insertBefore(orgRing, orgRect);
            }
          } else if (orgRing) {
            orgRing.remove();
          }
        }
        const node = document.querySelector(`#agConstellationSvg [data-ag-node="${CSS.escape(a.name)}"]`);
        if (node) {
          const rect = node.querySelector(".ag-node-box");
          if (rect) {
            if (!a.observed || a.status === "unobserved") {
              rect.setAttribute("stroke-dasharray", "4 3");
            } else {
              rect.removeAttribute("stroke-dasharray");
            }
          }
          const isIdle = a.status === "idle" || a.status === "unobserved";
          node.classList.toggle("is-idle-node", isIdle);

          // Live event count on Row 1 immediately left of status dot (Row 2 role label owns full box width in KO/EN)
          let cntText = node.querySelector("text[data-ag-count]");
          const showCnt = typeof a.liveEventCount === "number" && a.liveEventCount > 0;
          if (showCnt && rect) {
            if (!cntText) {
              cntText = document.createElementNS("http://www.w3.org/2000/svg", "text");
              cntText.setAttribute("data-ag-count", a.name);
              cntText.setAttribute("font-size", "12");
              cntText.setAttribute("font-weight", "600");
              cntText.setAttribute("text-anchor", "end");
              cntText.setAttribute("fill", "var(--cs-text-soft)");
              cntText.setAttribute("pointer-events", "none");
              node.appendChild(cntText);
            }
            const rx = Number(rect.getAttribute("x") || 0) + Number(rect.getAttribute("width") || 192) - 20;
            const ry = Number(rect.getAttribute("y") || 0) + 24;
            cntText.setAttribute("x", String(rx));
            cntText.setAttribute("y", String(ry));
            const nVal = Number(a.liveEventCount);
            cntText.textContent = nVal >= 1000 ? `${(nVal / 1000).toFixed(1)}k` : String(nVal);
          } else if (cntText) {
            cntText.remove();
          }

          const isStreamingActive = liveMode && (liveRecentActiveAgents.has(a.name) || Boolean(a.justPulsed));
          let ring = node.querySelector("rect.fdai-svg-live-ring");
          if (isStreamingActive && rect) {
            if (!ring) {
              ring = document.createElementNS("http://www.w3.org/2000/svg", "rect");
              ring.setAttribute("class", "fdai-svg-live-ring");
              ring.setAttribute("x", String(Number(rect.getAttribute("x") || 0) - 3));
              ring.setAttribute("y", String(Number(rect.getAttribute("y") || 0) - 3));
              ring.setAttribute("width", String(Number(rect.getAttribute("width") || 192) + 6));
              ring.setAttribute("height", String(Number(rect.getAttribute("height") || 56) + 6));
              ring.setAttribute("rx", "6");
              ring.setAttribute("pointer-events", "none");
              node.insertBefore(ring, rect);
            }
          } else if (ring) {
            ring.remove();
          }
        }
      });

      // Highlight active control-loop paths only when both endpoints are observed and at least one is genuinely active recently
      document.querySelectorAll("#agConstellationEdges .ag-edge-line:not(.is-collab)").forEach((edge) => {
        const pair = (edge.getAttribute("data-edge") || "").split(",");
        const a1 = AGENT_MAP[pair[0]];
        const a2 = AGENT_MAP[pair[1]];
        const a1Live = Boolean(a1 && (liveRecentActiveAgents.has(a1.name) || a1.status === "working" || a1.justPulsed));
        const a2Live = Boolean(a2 && (liveRecentActiveAgents.has(a2.name) || a2.status === "working" || a2.justPulsed));
        const bothActive = Boolean(
          agState.showFlow && liveMode && a1 && a2
          && ((a1.liveEventCount || 0) > 0 && (a2.liveEventCount || 0) > 0)
          && (a1Live || a2Live)
        );
        edge.classList.toggle("is-active-flow", bothActive);
      });
    }

