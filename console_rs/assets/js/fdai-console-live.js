/* FDAI Console v4 — XSS-Safe Full-Stack Live Hydration Engine (65 panels).
   Uses textContent / DOM element creation exclusively (zero untrusted innerHTML).
   Preserves honest not-measured semantics in Live mode without leaking mockup values. */
(function () {
  "use strict";

  const PANEL_CONTRACTS = {
    "dashboard": { domain: "overview", endpoint: "/api/v4/overview/dashboard", virtualized: false },
    "dashboard-v2": { domain: "overview", endpoint: "/api/v4/overview/resources", virtualized: true },
    "operating-outcomes": { domain: "overview", endpoint: "/api/v4/overview/outcomes", virtualized: false },
    "control-assurance": { domain: "overview", endpoint: "/api/v4/overview/control-assurance", virtualized: false },
    "verticals": { domain: "overview", endpoint: "/api/v4/overview/verticals", virtualized: false },
    "cost-governance": { domain: "overview", endpoint: "/api/v4/overview/cost-governance", virtualized: false },
    "llm-cost": { domain: "overview", endpoint: "/api/v4/overview/llm-cost", virtualized: false },
    "live": { domain: "operations", endpoint: "/api/v4/operations/live", virtualized: false },
    "gpu": { domain: "operations", endpoint: "/api/v4/operations/gpu", virtualized: false },
    "incidents": { domain: "operations", endpoint: "/api/v4/operations/incidents", virtualized: true },
    "code-security": { domain: "operations", endpoint: "/api/v4/operations/security", virtualized: false },
    "vulnerability-risk": { domain: "operations", endpoint: "/api/v4/operations/security", virtualized: false },
    "configuration-baselines": { domain: "operations", endpoint: "/api/v4/operations/baselines", virtualized: false },
    "hil-queue": { domain: "operations", endpoint: "/api/v4/operations/hil-queue", virtualized: false },
    "alert-quality": { domain: "operations", endpoint: "/api/v4/operations/alert-quality", virtualized: false },
    "detection-readiness": { domain: "operations", endpoint: "/api/v4/operations/detection-readiness", virtualized: false },
    "conversation-delivery": { domain: "settings", endpoint: "/api/v4/operations/conversation-delivery", virtualized: false },
    "workflow-apps": { domain: "operations", endpoint: "/api/v4/operations/workflow-apps", virtualized: false },
    "automation-blueprints": { domain: "governance", endpoint: "/api/v4/operations/automation-blueprints", virtualized: false },
    "processes": { domain: "operations", endpoint: "/api/v4/operations/processes", virtualized: false },
    "scheduler-runs": { domain: "operations", endpoint: "/api/v4/operations/scheduler-runs", virtualized: false },
    "background-tasks": { domain: "operations", endpoint: "/api/v4/operations/background-tasks", virtualized: false },
    "scheduled-continuations": { domain: "operations", endpoint: "/api/v4/operations/scheduled-continuations", virtualized: false },
    "provision": { domain: "settings", endpoint: "/api/v4/operations/provision", virtualized: false },
    "onboarding": { domain: "settings", endpoint: "/api/v4/operations/onboarding", virtualized: false },
    "change-requests": { domain: "operations", endpoint: "/api/v4/changes/requests", virtualized: false },
    "change-calendar": { domain: "operations", endpoint: "/api/v4/changes/calendar", virtualized: false },
    "agents": { domain: "agents", endpoint: "/api/v4/agents/summary", virtualized: false },
    "pantheon": { domain: "agents", endpoint: "/api/v4/agents/pantheon", virtualized: false },
    "handover": { domain: "agents", endpoint: "/api/v4/agents/handover", virtualized: false },
    "agent-activity": { domain: "agents", endpoint: "/api/v4/agents/activity", virtualized: true },
    "skills": { domain: "agents", endpoint: "/api/v4/agents/skills", virtualized: false },
    "capabilities": { domain: "agents", endpoint: "/api/v4/agents/capabilities", virtualized: false },
    "rules": { domain: "governance", endpoint: "/api/v4/governance/rules", virtualized: true },
    "trust-routing": { domain: "governance", endpoint: "/api/v4/governance/trust-routing", virtualized: false },
    "ontology": { domain: "governance", endpoint: "/api/v4/governance/ontology/instances", virtualized: true },
    "scope": { domain: "governance", endpoint: "/api/v4/governance/scope", virtualized: false },
    "architecture": { domain: "governance", endpoint: "/api/v4/governance/architecture", virtualized: true },
    "blast-radius": { domain: "governance", endpoint: "/api/v4/governance/blast-radius", virtualized: true },
    "promotion-gates": { domain: "governance", endpoint: "/api/v4/governance/promotion-gates", virtualized: false },
    "workflow-builder": { domain: "governance", endpoint: "/api/v4/governance/workflows", virtualized: false },
    "knowledge": { domain: "governance", endpoint: "/api/v4/governance/knowledge", virtualized: false },
    "github": { domain: "governance", endpoint: "/api/v4/governance/knowledge/github", virtualized: false },
    "gitlab": { domain: "governance", endpoint: "/api/v4/governance/knowledge/gitlab", virtualized: false },
    "azure-devops": { domain: "governance", endpoint: "/api/v4/governance/knowledge/azure-devops", virtualized: false },
    "documents": { domain: "governance", endpoint: "/api/v4/governance/documents", virtualized: false },
    "audit": { domain: "evidence", endpoint: "/api/v4/evidence/audit", virtualized: true },
    "trace": { domain: "evidence", endpoint: "/api/v4/evidence/trace", virtualized: true },
    "rca": { domain: "evidence", endpoint: "/api/v4/evidence/rca", virtualized: false },
    "browser-evidence": { domain: "evidence", endpoint: "/api/v4/evidence/browser-evidence", virtualized: false },
    "conversation-search": { domain: "evidence", endpoint: "/api/v4/evidence/conversations", virtualized: true },
    "reports": { domain: "evidence", endpoint: "/api/v4/evidence/reports", virtualized: false },
    "settings-general": { domain: "settings", endpoint: "/api/v4/settings/general", virtualized: false },
    "settings-environment": { domain: "settings", endpoint: "/api/v4/settings/environment", virtualized: false },
    "settings-provision": { domain: "settings", endpoint: "/api/v4/operations/provision", virtualized: false },
    "settings-models": { domain: "settings", endpoint: "/api/v4/settings/models", virtualized: false },
    "settings-runtime": { domain: "settings", endpoint: "/api/v4/settings/runtime", virtualized: false },
    "settings-iam": { domain: "settings", endpoint: "/api/v4/settings/iam", virtualized: false },
    "settings-integrations": { domain: "settings", endpoint: "/api/v4/settings/integrations", virtualized: false },
    "settings-diagnostics": { domain: "settings", endpoint: "/api/v4/settings/diagnostics", virtualized: false },
    "settings-memory": { domain: "settings", endpoint: "/api/v4/settings/memory", virtualized: false },
    "labs": { domain: "labs", endpoint: "/api/v4/labs/summary", virtualized: false },
    "aks-commerce": { domain: "labs", endpoint: "/api/v4/labs/aks-commerce", virtualized: false },
    "assurance-twin": { domain: "labs", endpoint: "/api/v4/labs/assurance-twin", virtualized: false },
    "forecast-learning": { domain: "labs", endpoint: "/api/v4/labs/forecast-learning", virtualized: false },
    "conversation-assurance": { domain: "labs", endpoint: "/api/v4/labs/conversation-assurance", virtualized: false },
    "context-selection-comparisons": { domain: "labs", endpoint: "/api/v4/labs/context-comparisons", virtualized: false },
    "command-deck-chat": { domain: "chat", endpoint: "/api/v4/chat/sessions", virtualized: false },
  };

  function createTextNodeEl(tag, className, text) {
    const el = document.createElement(tag);
    if (className) el.className = className;
    el.textContent = text == null ? "" : String(text);
    return el;
  }

  function renderMeasurementBadge(container, status, reason) {
    if (!container) return;
    container.replaceChildren();
    const isMeasured = status === "measured";
    const badge = createTextNodeEl(
      "span",
      isMeasured ? "cs-badge tone-live" : "cs-badge tone-neutral",
      isMeasured ? "PostgreSQL 실측 연결됨" : ("미측정 (" + (reason || "not-measured") + ")")
    );
    container.appendChild(badge);
  }

  function renderSafeTableRows(tbody, items, columns) {
    if (!tbody) return;
    const frag = document.createDocumentFragment();
    for (const item of items) {
      const tr = document.createElement("tr");
      for (const col of columns) {
        const val = item && Object.prototype.hasOwnProperty.call(item, col) ? item[col] : "";
        tr.appendChild(createTextNodeEl("td", "", val == null ? "—" : String(val)));
      }
      frag.appendChild(tr);
    }
    tbody.replaceChildren(frag);
  }

  const inflightGetMap = new Map();
  const shortGetCache = new Map();
  const SHORT_GET_TTL_MS = 1500;
  const activeSseSet = new Set();

  // Global diagnostic ring-buffer (C100-018) shared across all 8 domains
  const diagErrors = [];
  window.__fdaiLastLiveErrors = diagErrors;
  window.__fdaiReportDiag = function fdaiReportDiag(scope, err) {
    try {
      const msg = err && typeof err === "object" && err.message ? String(err.message) : String(err || "unknown");
      diagErrors.push({ ts: new Date().toISOString(), scope: String(scope || "console"), message: msg.slice(0, 240) });
      if (diagErrors.length > 20) diagErrors.shift();
    } catch (_e) {
      // Diagnostic logging must never throw
    }
  };

  if (typeof window !== "undefined" && !window.__fdaiSseCleanupWired) {
    window.__fdaiSseCleanupWired = true;
    window.addEventListener("pagehide", () => {
      for (const es of activeSseSet) {
        try { es.close(); } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("live", _e); }
      }
      activeSseSet.clear();
    });
  }

  // Global API latency telemetry tracker (W2-003)
  const perfSamples = [];
  const perfStats = { samples: perfSamples, slowCount: 0, lastMs: 0, maxMs: 0, p50Ms: 0 };
  window.__fdaiPerfMetrics = perfStats;
  function recordApiLatency(url, ms, status) {
    const dur = Math.max(0, Math.round(Number(ms) || 0));
    perfStats.lastMs = dur;
    if (dur > perfStats.maxMs) perfStats.maxMs = dur;
    if (dur >= 3000) {
      perfStats.slowCount += 1;
      window.__fdaiReportDiag("slow-api", `${url} took ${dur}ms (status=${status})`);
    }
    perfSamples.push({ ts: Date.now(), url: String(url || "").slice(0, 120), ms: dur, status: Number(status) || 0 });
    if (perfSamples.length > 50) perfSamples.shift();
    const sorted = perfSamples.map((s) => s.ms).sort((a, b) => a - b);
    perfStats.p50Ms = sorted.length ? sorted[Math.floor(sorted.length / 2)] : 0;
  }

  async function fetchJsonSafe(url, opts) {
    const o = opts || {};
    const method = String(o.method || "GET").toUpperCase();
    const cacheable = method === "GET" && !o.fresh && !o.signal;
    if (cacheable) {
      const hit = shortGetCache.get(url);
      if (hit && (Date.now() - hit.ts) < SHORT_GET_TTL_MS) {
        return hit.res;
      }
      if (inflightGetMap.has(url)) {
        return inflightGetMap.get(url);
      }
    }
    const runner = (async () => {
      const startedAt = typeof performance !== "undefined" && typeof performance.now === "function" ? performance.now() : Date.now();
      let timeoutId = null;
      let localCtrl = null;
      const fetchOpts = Object.assign({ headers: { Accept: "application/json" } }, o);
      if (!fetchOpts.signal && typeof AbortController === "function" && Number(o.timeoutMs) > 0) {
        localCtrl = new AbortController();
        fetchOpts.signal = localCtrl.signal;
        timeoutId = window.setTimeout(() => localCtrl.abort(), Number(o.timeoutMs));
      }
      try {
        const resp = await fetch(url, fetchOpts);
        const data = await resp.json().catch(() => null);
        const elapsed = (typeof performance !== "undefined" && typeof performance.now === "function" ? performance.now() : Date.now()) - startedAt;
        recordApiLatency(url, elapsed, resp.status);
        const res = { ok: resp.ok, status: resp.status, data };
        if (cacheable && res.ok) {
          shortGetCache.set(url, { ts: Date.now(), res });
          if (shortGetCache.size > 64) {
            const firstKey = shortGetCache.keys().next().value;
            if (firstKey) shortGetCache.delete(firstKey);
          }
        }
        return res;
      } catch (err) {
        const elapsed = (typeof performance !== "undefined" && typeof performance.now === "function" ? performance.now() : Date.now()) - startedAt;
        recordApiLatency(url, elapsed, 0);
        if (!err || err.name !== "AbortError") {
          window.__fdaiReportDiag("live-fetch", `${url}: ${err && err.message ? err.message : err}`);
        }
        return { ok: false, status: 0, data: null };
      } finally {
        if (timeoutId) window.clearTimeout(timeoutId);
        if (cacheable) inflightGetMap.delete(url);
      }
    })();
    if (cacheable) inflightGetMap.set(url, runner);
    return runner;
  }

  async function hydratePanel(panelId, queryParams) {
    const spec = PANEL_CONTRACTS[panelId];
    if (!spec) return { ok: false, reason: "unknown_panel" };
    const qs = queryParams ? ("?" + new URLSearchParams(queryParams).toString()) : "";
    const res = await fetchJsonSafe(spec.endpoint + qs);
    const root = document.querySelector('.panel-view[data-panel-id="' + panelId + '"]');
    if (root) {
      const statusHost = root.querySelector("[data-live-status-host]");
      const status = res.data && res.data.measurement_status ? res.data.measurement_status : "not-measured";
      const reason = res.data && res.data.reason ? res.data.reason : (res.ok ? "empty" : "http_" + res.status);
      renderMeasurementBadge(statusHost, status, reason);
    }
    return res;
  }

  async function submitAuditedMutation(endpoint, method, payload, bearerToken, idempotencyKey) {
    const headers = {
      "Content-Type": "application/json",
      Accept: "application/json",
      "Idempotency-Key": idempotencyKey || ("idem-" + Date.now())
    };
    if (bearerToken) headers.Authorization = "Bearer " + bearerToken;
    return fetchJsonSafe(endpoint, {
      method: method || "PATCH",
      headers,
      body: JSON.stringify(payload || {})
    });
  }

  function isMandatorySeverity(severity) {
    const s = String(severity || "").trim().toLowerCase();
    return s === "critical" || s === "high" || s === "sev1" || s === "sev2" || s === "p0" || s === "p1" || s === "긴급" || s === "높음";
  }

  async function toggleRuleActivation(ruleId, enabled, severity, reason, bearerToken) {
    if (!enabled && isMandatorySeverity(severity)) {
      return { ok: false, status: 409, data: { error: "mandatory_severity_cannot_be_disabled", rule_id: ruleId, severity } };
    }
    return submitAuditedMutation(
      "/api/v4/governance/rules/" + encodeURIComponent(ruleId) + "/activation",
      "PATCH",
      { enabled: !!enabled, severity: String(severity || "medium"), reason: String(reason || "") },
      bearerToken,
      "rule-act-" + ruleId + "-" + Date.now()
    );
  }

  async function enforceMandatoryRules(bearerToken) {
    return submitAuditedMutation(
      "/api/v4/governance/rules/enforce-mandatory",
      "POST",
      {},
      bearerToken,
      "rule-enforce-mandatory-" + Date.now()
    );
  }

  function renderAuditIntegrityBadge(container, auditIntegrity) {
    if (!container) return;
    container.replaceChildren();
    const verified = auditIntegrity && auditIntegrity.status === "verified";
    const gaps = auditIntegrity && typeof auditIntegrity.current_link_gap_count === "number" ? auditIntegrity.current_link_gap_count : null;
    const text = verified
      ? ("원장 무결성: 검증됨 · 결손 " + (gaps == null ? 0 : gaps) + "건")
      : (gaps == null ? "원장 무결성: 미측정" : ("원장 무결성 주의 · 결손 " + gaps + "건"));
    container.appendChild(createTextNodeEl("span", verified ? "cs-badge tone-live" : "cs-badge tone-neutral", text));
  }

  const boot = window.__FDAI_V4_BOOTSTRAP__ || {};

  function inferDomainSseSignal(parsed, rawText, frameIndex, lastRaw) {
    if (frameIndex <= 1) {
      return { isPing: true, weight: 0.6, count: 1, kind: "snapshot" };
    }
    if (typeof rawText === "string" && rawText === lastRaw) {
      return { isPing: true, weight: 0, count: 0, kind: "keepalive" };
    }
    if (!parsed || typeof parsed !== "object") {
      return { isPing: true, weight: 0, count: 0, kind: "ping" };
    }
    const kind = String(parsed.type || parsed.kind || parsed.event || "").toLowerCase();
    if (kind === "heartbeat" || kind === "keepalive" || kind === "ping") {
      return { isPing: true, weight: 0, count: 0, kind };
    }
    const numDelta = (Number(parsed.delta) || 0)
      + (Number(parsed.delta_audit) || 0)
      + (Number(parsed.delta_watermark) || 0);
    if (
      parsed.delta != null
      || parsed.delta_audit != null
      || parsed.delta_watermark != null
    ) {
      const clamped = Math.max(0, Math.min(50, numDelta));
      return { isPing: true, weight: clamped, count: clamped, kind: kind || "delta" };
    }
    if (Array.isArray(parsed.new_events)) {
      const n = Math.min(20, parsed.new_events.length);
      return { isPing: true, weight: n, count: n, kind: kind || "events" };
    }
    return { isPing: true, weight: 1, count: 1, kind: kind || "frame" };
  }

  function openSseSafe(url, onMessage, onError) {
    if (typeof window.EventSource !== "function") return null;
    try {
      const es = new EventSource(url);
      activeSseSet.add(es);
      const origClose = es.close.bind(es);
      es.close = () => {
        activeSseSet.delete(es);
        return origClose();
      };
      let frameIndex = 0;
      let lastRaw = null;
      let backoffMs = 1500;
      const trackFrameSignal = (ev) => {
        backoffMs = 1500;
        frameIndex += 1;
        let parsed = ev.data;
        try {
          parsed = JSON.parse(ev.data);
        } catch (err) {
          window.__fdaiReportDiag("sse-parse", err);
        }
        const sig = inferDomainSseSignal(parsed, ev.data, frameIndex, lastRaw);
        lastRaw = ev.data;
        recordSseSignal({
          weight: sig.weight,
          count: sig.count,
          isPing: sig.isPing,
          source: String(url || "sse"),
          kind: sig.kind,
        });
        return parsed;
      };
      ["snapshot", "tick", "heartbeat"].forEach((evName) => {
        es.addEventListener(evName, (ev) => {
          trackFrameSignal(ev);
        });
      });
      if (typeof onMessage === "function") {
        es.onmessage = (ev) => {
          const parsed = trackFrameSignal(ev);
          onMessage(parsed, ev);
        };
      }
      es.onerror = (ev) => {
        backoffMs = Math.min(15000, backoffMs * 2);
        window.__fdaiReportDiag("sse-error", `${url} (next_backoff=${backoffMs}ms)`);
        if (typeof onError === "function") onError(ev);
      };
      return es;
    } catch (err) {
      window.__fdaiReportDiag("sse-open", err);
      return null;
    }
  }

  const savedSubOptions = new WeakMap();
  let subHydrateSeq = 0;

  async function hydrateGlobalSubscriptionSelects() {
    const seq = ++subHydrateSeq;
    const selects = Array.from(
      document.querySelectorAll(
        'select[aria-label="Azure 구독 필터"], select[aria-label="Azure Subscription Filter"], select[data-scope-select="subscription"]'
      )
    );
    if (!selects.length) return;
    const tSub = (v) =>
      window.fdaiV4I18n && typeof window.fdaiV4I18n.t === "function"
        ? window.fdaiV4I18n.t(String(v))
        : String(v);
    const isLive = () => {
      const active = document.querySelector("[data-data-mode].is-active");
      return !active || active.getAttribute("data-data-mode") === "live";
    };
    for (const sel of selects) {
      if (!savedSubOptions.has(sel)) {
        savedSubOptions.set(
          sel,
          Array.from(sel.options).map((o) => ({ value: o.value, text: o.textContent || "" }))
        );
      }
    }
    if (!isLive()) {
      for (const sel of selects) {
        const orig = savedSubOptions.get(sel) || [];
        const frag = document.createDocumentFragment();
        for (const item of orig) {
          const opt = document.createElement("option");
          opt.value = item.value;
          opt.textContent = tSub(item.text);
          frag.appendChild(opt);
        }
        sel.replaceChildren(frag);
      }
      return;
    }
    // Clear sample subscription options immediately in Live mode before fetching
    for (const sel of selects) {
      const hasSample = Array.from(sel.options).some((o) =>
        o.value === "prod-core-kr" || o.value === "prod-data-platform" || o.value === "sec-shared-hub"
      );
      if (hasSample) {
        const loadingOpt = document.createElement("option");
        loadingOpt.value = "all";
        loadingOpt.textContent = tSub("구독: 실측 구독 조회 중...");
        sel.replaceChildren(loadingOpt);
      }
    }
    const res = await fetchJsonSafe("/api/v4/overview/summary");
    if (seq !== subHydrateSeq || !isLive()) return;
    const subs = res && res.ok && res.data && res.data.data && Array.isArray(res.data.data.subscriptions)
      ? res.data.data.subscriptions
      : null;
    if (!subs || !subs.length) {
      for (const sel of selects) {
        const emptyOpt = document.createElement("option");
        emptyOpt.value = "all";
        emptyOpt.textContent = tSub("구독: 연결된 실측 구독 없음 (미측정)");
        sel.replaceChildren(emptyOpt);
      }
      return;
    }
    for (const sel of selects) {
      const prevVal = sel.value || "all";
      const frag = document.createDocumentFragment();
      const allOpt = document.createElement("option");
      allOpt.value = "all";
      allOpt.textContent = tSub("구독: 전체 연결 구독 (" + subs.length + " · 실DB)");
      frag.appendChild(allOpt);
      for (const s of subs) {
        const opt = document.createElement("option");
        opt.value = String(s.id || "");
        opt.textContent = tSub("구독: " + String(s.label || s.id || ""));
        frag.appendChild(opt);
      }
      sel.replaceChildren(frag);
      if (Array.from(sel.options).some((o) => o.value === prevVal)) {
        sel.value = prevVal;
      } else {
        sel.value = "all";
      }
    }
  }

  let globalPulseEs = null;
  let globalPulsePaused = false;
  let globalPulseOffline = false;
  let globalPulseErrorCount = 0;
  let globalLastPulse = null;
  let globalLastPulseRxAt = 0;
  let globalLastSignalSec = 0;
  let globalAgeTimer = null;
  let globalBeatTimer = null;
  let globalWaveRenderQueued = false;
  let globalWaveLastRenderMs = 0;
  let globalWaveRafId = 0;
  let globalWaveLastRafMs = 0;
  let globalWaveRenderedSec = 0;
  let globalLastWavePath = "";
  const pulseListeners = new Set();

  const HEARTBEAT_SVG_NS = "http://www.w3.org/2000/svg";
  const PULSE_WAVE_BUCKETS = 12;
  const PULSE_WAVE_VB_W = 114;
  const PULSE_WAVE_VB_H = 28;
  const PULSE_WAVE_PAD_X = 2;
  const PULSE_WAVE_MID_Y = 15;
  const PULSE_WAVE_STEP = (PULSE_WAVE_VB_W - PULSE_WAVE_PAD_X * 2) / PULSE_WAVE_BUCKETS;
  const PULSE_WAVE_BRIDGE_SEC = 5;
  const PULSE_WAVE_RAF_MIN_MS = 80;
  const PULSE_WAVE_STORAGE_KEY = "fdai_v4_live_wave_v1";
  const pulseWaveMap = new Map();

  const HEARTBEAT_PATHS = {
    connecting: "M 2 15 Q 29.5 11 57 15 T 112 15",
    paused: "M 2 15 L 47 15 M 67 15 L 112 15",
    offline: "M 2 15 L 47 15 M 67 15 L 112 15",
  };

  function prefersReducedMotion() {
    try {
      return Boolean(
        window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches
      );
    } catch (_e) {
      return false;
    }
  }

  function isLiveDataModeActive() {
    const active = document.querySelector("[data-data-mode].is-active");
    return !active || active.getAttribute("data-data-mode") === "live";
  }

  function prunePulseWave(nowSec) {
    const minSec = nowSec - PULSE_WAVE_BUCKETS - 2;
    for (const sec of pulseWaveMap.keys()) {
      if (sec < minSec) pulseWaveMap.delete(sec);
    }
  }

  function loadPulseWaveFromSession() {
    try {
      const raw = window.sessionStorage && window.sessionStorage.getItem(PULSE_WAVE_STORAGE_KEY);
      if (!raw) return;
      const parsed = JSON.parse(raw);
      if (!Array.isArray(parsed)) return;
      const nowSec = Math.floor(Date.now() / 1000);
      const minSec = nowSec - PULSE_WAVE_BUCKETS;
      for (const item of parsed) {
        if (!item || typeof item !== "object") continue;
        const sec = Math.floor(Number(item.sec) || 0);
        if (sec < minSec || sec > nowSec + 1) continue;
        pulseWaveMap.set(sec, {
          sec,
          connected: Boolean(item.connected),
          ping: Boolean(item.ping),
          events: Math.max(0, Number(item.events) || 0),
          intensity: Math.max(0, Number(item.intensity) || 0),
        });
        if (item.connected && sec > globalLastSignalSec) {
          globalLastSignalSec = sec;
        }
      }
    } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("live", _e); }
  }

  function savePulseWaveToSession() {
    try {
      if (!window.sessionStorage) return;
      const nowSec = Math.floor(Date.now() / 1000);
      prunePulseWave(nowSec);
      const rows = Array.from(pulseWaveMap.values())
        .filter((b) => b.sec >= nowSec - PULSE_WAVE_BUCKETS)
        .sort((a, b) => a.sec - b.sec)
        .slice(-PULSE_WAVE_BUCKETS);
      window.sessionStorage.setItem(PULSE_WAVE_STORAGE_KEY, JSON.stringify(rows));
    } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("live", _e); }
  }

  loadPulseWaveFromSession();

  function formatSvgNum(v) {
    return (Math.round(v * 100) / 100).toString();
  }

  function triggerBeatFlash(pill, strong) {
    if (!pill || prefersReducedMotion()) return;
    pill.classList.add("is-beat");
    if (strong) {
      triggerShimmerClass(pill, "fdai-shimmer-pulse", 1150);
    }
    if (globalBeatTimer) clearTimeout(globalBeatTimer);
    globalBeatTimer = setTimeout(() => {
      pill.classList.remove("is-beat");
      globalBeatTimer = null;
    }, strong ? 420 : 280);
  }

  function markPulseDisconnected(sec) {
    const s = Math.floor(Number(sec) || Math.floor(Date.now() / 1000));
    pulseWaveMap.set(s, {
      sec: s,
      connected: false,
      ping: false,
      events: 0,
      intensity: 0,
    });
    savePulseWaveToSession();
  }

  function recordSseSignal(opts) {
    if (globalPulsePaused || !isLiveDataModeActive()) return;
    const cfg = opts && typeof opts === "object" ? opts : {};
    const nowMs = Date.now();
    const nowSec = Math.floor(nowMs / 1000);
    const weight = Math.max(0, Number(cfg.weight) || 0);
    const count = Math.max(0, Number(cfg.count != null ? cfg.count : weight) || 0);
    const isPing = Boolean(cfg.isPing);
    if (!isPing && weight <= 0 && count <= 0) return;

    prunePulseWave(nowSec);
    const existing = pulseWaveMap.get(nowSec) || {
      sec: nowSec,
      connected: true,
      ping: false,
      events: 0,
      intensity: 0,
    };
    existing.connected = true;
    if (isPing) existing.ping = true;
    existing.events += count;
    existing.intensity += weight;
    pulseWaveMap.set(nowSec, existing);
    globalLastSignalSec = nowSec;
    savePulseWaveToSession();

    if (cfg.skipRender) return;
    const pill = document.getElementById("fdaiGlobalLivePulse");
    if (!pill || !globalLastPulse || globalLastPulse.measurement_status !== "measured" || globalPulseOffline) {
      return;
    }
    const elapsed = nowMs - globalWaveLastRenderMs;
    if (elapsed >= 120) {
      globalWaveLastRenderMs = nowMs;
      renderGlobalPulsePill();
      if (weight > 0) triggerBeatFlash(pill, weight >= 1);
    } else if (!globalWaveRenderQueued) {
      globalWaveRenderQueued = true;
      setTimeout(() => {
        globalWaveRenderQueued = false;
        globalWaveLastRenderMs = Date.now();
        renderGlobalPulsePill();
      }, 120);
    }
  }

  function buildHeartbeatWavePath(anchorSec) {
    const nowSec = Math.floor(Number(anchorSec) || Math.floor(Date.now() / 1000));
    const startSec = nowSec - (PULSE_WAVE_BUCKETS - 1);
    const usableW = PULSE_WAVE_VB_W - PULSE_WAVE_PAD_X * 2;
    const step = usableW / PULSE_WAVE_BUCKETS;
    const midY = PULSE_WAVE_MID_Y;

    const observedSecs = [];
    for (let s = startSec - PULSE_WAVE_BRIDGE_SEC; s <= nowSec; s += 1) {
      const slot = pulseWaveMap.get(s);
      if (slot && slot.connected) observedSecs.push(s);
    }

    const isStreamHealthy = Boolean(
      globalLastPulse && globalLastPulse.measurement_status === "measured" && !globalPulseOffline
    );
    const latestObservedSec = observedSecs.length ? observedSecs[observedSecs.length - 1] : 0;

    function isSlotConnected(sec) {
      const slot = pulseWaveMap.get(sec);
      if (slot) return Boolean(slot.connected);
      if (!observedSecs.length) return false;
      let prev = -1;
      let next = -1;
      for (let i = 0; i < observedSecs.length; i += 1) {
        const obs = observedSecs[i];
        if (obs < sec) prev = obs;
        else if (obs > sec) {
          next = obs;
          break;
        }
      }
      if (prev >= 0 && next >= 0 && (next - prev) <= PULSE_WAVE_BRIDGE_SEC) {
        return true;
      }
      if (isStreamHealthy && prev >= 0 && (sec - prev) <= PULSE_WAVE_BRIDGE_SEC && (nowSec - latestObservedSec) <= PULSE_WAVE_BRIDGE_SEC) {
        return true;
      }
      return false;
    }

    const slots = [];
    for (let i = -1; i <= PULSE_WAVE_BUCKETS; i += 1) {
      const sec = startSec + i;
      const isFutureLead = i === PULSE_WAVE_BUCKETS;
      const slot = isFutureLead ? null : pulseWaveMap.get(sec);
      const connected = isFutureLead
        ? Boolean(isStreamHealthy && latestObservedSec > 0 && (nowSec - latestObservedSec) <= PULSE_WAVE_BRIDGE_SEC)
        : isSlotConnected(sec);
      const intensity = slot ? Math.max(0, Number(slot.intensity) || 0) : 0;
      const events = slot ? Math.max(0, Number(slot.events) || 0) : 0;
      const ping = Boolean(slot && slot.ping);
      slots.push({
        i,
        sec,
        inViewport: i >= 0 && i < PULSE_WAVE_BUCKETS,
        connected,
        intensity,
        events,
        ping,
        hasBeat: connected && !isFutureLead && (intensity > 0 || ping),
        x0: PULSE_WAVE_PAD_X + i * step,
        x1: PULSE_WAVE_PAD_X + (i + 1) * step,
      });
    }

    const parts = [];
    let penDown = false;
    let cursorX = PULSE_WAVE_PAD_X - step;
    let hasData = false;
    let headX = PULSE_WAVE_PAD_X;
    let headY = midY;
    let recentEvents = 0;
    let recentIntensity = 0;
    let recentPings = 0;

    for (let idx = 0; idx < slots.length; idx += 1) {
      const s = slots[idx];
      if (!s.connected) {
        penDown = false;
        continue;
      }

      if (s.inViewport) {
        hasData = true;
        if (s.events > 0) recentEvents += s.events;
        if (s.intensity > 0) recentIntensity += s.intensity;
        if (s.ping) recentPings += 1;
      }

      if (!penDown) {
        parts.push("M " + formatSvgNum(s.x0) + " " + formatSvgNum(midY));
        cursorX = s.x0;
        penDown = true;
      }

      if (s.hasBeat) {
        const xc = (s.x0 + s.x1) * 0.5;
        const prevSlot = idx > 0 ? slots[idx - 1] : null;
        const nextSlot = idx + 1 < slots.length ? slots[idx + 1] : null;
        const canExpandL = Boolean(prevSlot && prevSlot.connected && !prevSlot.hasBeat);
        const canExpandR = Boolean(nextSlot && nextSlot.connected && !nextSlot.hasBeat);
        const halfL = canExpandL ? step * 0.88 : step * 0.48;
        const halfR = canExpandR ? step * 0.88 : step * 0.48;
        const minX = Math.max(PULSE_WAVE_PAD_X - step, cursorX);
        const maxX = Math.min(PULSE_WAVE_VB_W - PULSE_WAVE_PAD_X + step, canExpandR ? nextSlot.x1 - step * 0.12 : s.x1);
        const pStart = Math.max(minX, xc - halfL);
        const pEnd = Math.max(pStart + 4.5, Math.min(maxX, xc + halfR));
        const w = pEnd - pStart;

        if (pStart > cursorX + 0.05) {
          parts.push("L " + formatSvgNum(pStart) + " " + formatSvgNum(midY));
        }

        const isEvent = s.intensity > 0;
        const rAmp = isEvent
          ? Math.min(13.4, 9.8 + 1.65 * Math.log2(1 + s.intensity))
          : 9.2;
        const sDip = isEvent
          ? Math.min(10.4, rAmp * 0.76)
          : 5.4;
        const qDip = Math.min(3.6, rAmp * 0.24);
        const pWave = isEvent ? Math.min(2.2, 1.3 + rAmp * 0.06) : 1.4;
        const tWave = isEvent ? Math.min(3.2, 1.8 + rAmp * 0.10) : 2.1;

        parts.push(
          "L " + formatSvgNum(pStart + w * 0.11) + " " + formatSvgNum(midY - pWave),
          "L " + formatSvgNum(pStart + w * 0.22) + " " + formatSvgNum(midY),
          "L " + formatSvgNum(pStart + w * 0.34) + " " + formatSvgNum(midY + qDip),
          "L " + formatSvgNum(pStart + w * 0.48) + " " + formatSvgNum(midY - rAmp),
          "L " + formatSvgNum(pStart + w * 0.62) + " " + formatSvgNum(midY + sDip),
          "L " + formatSvgNum(pStart + w * 0.74) + " " + formatSvgNum(midY),
          "L " + formatSvgNum(pStart + w * 0.87) + " " + formatSvgNum(midY - tWave),
          "L " + formatSvgNum(pEnd) + " " + formatSvgNum(midY)
        );
        cursorX = pEnd;
        if (s.inViewport) {
          headX = Math.min(PULSE_WAVE_VB_W - PULSE_WAVE_PAD_X, Math.max(s.x1, pEnd));
        }
        if (s.x1 > cursorX + 0.05 && !(nextSlot && nextSlot.hasBeat)) {
          parts.push("L " + formatSvgNum(s.x1) + " " + formatSvgNum(midY));
          cursorX = s.x1;
        }
      } else {
        const nextSlot = idx + 1 < slots.length ? slots[idx + 1] : null;
        const targetX = (nextSlot && nextSlot.connected && nextSlot.hasBeat)
          ? Math.max(cursorX, (nextSlot.x0 + nextSlot.x1) * 0.5 - step * 0.88)
          : s.x1;
        if (targetX > cursorX + 0.05) {
          parts.push("L " + formatSvgNum(targetX) + " " + formatSvgNum(midY));
          cursorX = targetX;
        }
        if (s.inViewport) {
          headX = Math.min(PULSE_WAVE_VB_W - PULSE_WAVE_PAD_X, cursorX);
        }
      }

      headY = midY;
    }

    if (hasData && isStreamHealthy && latestObservedSec > 0 && (nowSec - latestObservedSec) <= PULSE_WAVE_BRIDGE_SEC) {
      headX = PULSE_WAVE_VB_W - PULSE_WAVE_PAD_X;
    }

    return {
      path: parts.join(" "),
      headX,
      headY,
      hasData,
      recentEvents: Math.round(recentEvents),
      recentIntensity: Math.round(recentIntensity * 10) / 10,
      recentPings,
      lastConnectedSec: latestObservedSec,
    };
  }

  function formatAgeKo(rxMs) {
    if (!rxMs) return "연결 중";
    const sec = Math.max(0, Math.floor((Date.now() - rxMs) / 1000));
    if (sec < 60) return sec + "초 전";
    const min = Math.floor(sec / 60);
    const rem = sec % 60;
    if (min < 60) return rem > 0 ? (min + "분 " + rem + "초 전") : (min + "분 전");
    return Math.floor(min / 60) + "시간 전";
  }

  function createHeartbeatSvg() {
    const svg = document.createElementNS(HEARTBEAT_SVG_NS, "svg");
    svg.setAttribute("class", "fdai-heartbeat-svg");
    svg.setAttribute("viewBox", "0 0 " + PULSE_WAVE_VB_W + " " + PULSE_WAVE_VB_H);
    svg.setAttribute("width", String(PULSE_WAVE_VB_W));
    svg.setAttribute("height", String(PULSE_WAVE_VB_H));
    svg.setAttribute("aria-hidden", "true");
    svg.setAttribute("focusable", "false");

    const defs = document.createElementNS(HEARTBEAT_SVG_NS, "defs");
    const clip = document.createElementNS(HEARTBEAT_SVG_NS, "clipPath");
    clip.setAttribute("id", "fdaiHbViewportClip");
    const clipRect = document.createElementNS(HEARTBEAT_SVG_NS, "rect");
    clipRect.setAttribute("x", String(PULSE_WAVE_PAD_X));
    clipRect.setAttribute("y", "0");
    clipRect.setAttribute("width", String(PULSE_WAVE_VB_W - PULSE_WAVE_PAD_X * 2));
    clipRect.setAttribute("height", String(PULSE_WAVE_VB_H));
    clip.appendChild(clipRect);
    defs.appendChild(clip);

    const base = document.createElementNS(HEARTBEAT_SVG_NS, "line");
    base.setAttribute("class", "fdai-heartbeat-baseline");
    base.setAttribute("x1", "0");
    base.setAttribute("y1", String(PULSE_WAVE_MID_Y));
    base.setAttribute("x2", String(PULSE_WAVE_VB_W));
    base.setAttribute("y2", String(PULSE_WAVE_MID_Y));

    const traceGroup = document.createElementNS(HEARTBEAT_SVG_NS, "g");
    traceGroup.setAttribute("class", "fdai-heartbeat-trace-group");
    traceGroup.setAttribute("clip-path", "url(#fdaiHbViewportClip)");

    const traceScroll = document.createElementNS(HEARTBEAT_SVG_NS, "g");
    traceScroll.setAttribute("class", "fdai-heartbeat-trace-scroll");

    const traceBg = document.createElementNS(HEARTBEAT_SVG_NS, "path");
    traceBg.setAttribute("class", "fdai-heartbeat-trace-bg");
    traceBg.setAttribute("pathLength", "100");
    traceBg.setAttribute("d", HEARTBEAT_PATHS.connecting);

    const trace = document.createElementNS(HEARTBEAT_SVG_NS, "path");
    trace.setAttribute("class", "fdai-heartbeat-trace");
    trace.setAttribute("pathLength", "100");
    trace.setAttribute("d", HEARTBEAT_PATHS.connecting);

    traceScroll.append(traceBg, trace);
    traceGroup.appendChild(traceScroll);

    const headHalo = document.createElementNS(HEARTBEAT_SVG_NS, "circle");
    headHalo.setAttribute("class", "fdai-heartbeat-head-halo");
    headHalo.setAttribute("cx", String(PULSE_WAVE_VB_W - PULSE_WAVE_PAD_X));
    headHalo.setAttribute("cy", String(PULSE_WAVE_MID_Y));
    headHalo.setAttribute("r", "4");
    headHalo.setAttribute("hidden", "");

    const head = document.createElementNS(HEARTBEAT_SVG_NS, "circle");
    head.setAttribute("class", "fdai-heartbeat-head");
    head.setAttribute("cx", String(PULSE_WAVE_VB_W - PULSE_WAVE_PAD_X));
    head.setAttribute("cy", String(PULSE_WAVE_MID_Y));
    head.setAttribute("r", "2.1");
    head.setAttribute("hidden", "");

    const pauseGlyph = document.createElementNS(HEARTBEAT_SVG_NS, "path");
    pauseGlyph.setAttribute("class", "fdai-heartbeat-glyph fdai-heartbeat-glyph-pause");
    pauseGlyph.setAttribute("d", "M 53.5 10 L 53.5 20 M 60.5 10 L 60.5 20");

    const offlineGlyph = document.createElementNS(HEARTBEAT_SVG_NS, "path");
    offlineGlyph.setAttribute("class", "fdai-heartbeat-glyph fdai-heartbeat-glyph-offline");
    offlineGlyph.setAttribute("d", "M 52.5 10.5 L 61.5 19.5 M 61.5 10.5 L 52.5 19.5");

    svg.append(defs, base, traceGroup, headHalo, head, pauseGlyph, offlineGlyph);
    svg._hbRefs = { traceBg, trace, traceScroll, head, headHalo };
    return svg;
  }

  function getHeartbeatRefs(pill) {
    if (!pill) return null;
    if (pill._hbRefs) return pill._hbRefs;
    const svg = pill.querySelector(".fdai-heartbeat-svg");
    if (svg && svg._hbRefs) {
      pill._hbRefs = svg._hbRefs;
      return pill._hbRefs;
    }
    const refs = {
      traceBg: pill.querySelector(".fdai-heartbeat-trace-bg"),
      trace: pill.querySelector(".fdai-heartbeat-trace"),
      traceScroll: pill.querySelector(".fdai-heartbeat-trace-scroll"),
      head: pill.querySelector(".fdai-heartbeat-head"),
      headHalo: pill.querySelector(".fdai-heartbeat-head-halo"),
    };
    pill._hbRefs = refs;
    return refs;
  }

  function stopHeartbeatScrollLoop() {
    if (globalWaveRafId) {
      try { window.cancelAnimationFrame(globalWaveRafId); } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("live", _e); }
      globalWaveRafId = 0;
    }
  }

  function canRunSmoothHeartbeatLoop() {
    if (typeof window.requestAnimationFrame !== "function") return false;
    if (document.visibilityState === "hidden") return false;
    if (globalPulsePaused || !isLiveDataModeActive() || prefersReducedMotion()) return false;
    if (!globalLastPulse || globalLastPulse.measurement_status !== "measured" || globalPulseOffline) return false;
    return Boolean(document.getElementById("fdaiGlobalLivePulse"));
  }

  function stepHeartbeatScrollFrame(ts) {
    globalWaveRafId = 0;
    if (!canRunSmoothHeartbeatLoop()) return;
    if (ts - globalWaveLastRafMs >= PULSE_WAVE_RAF_MIN_MS) {
      globalWaveLastRafMs = ts;
      const nowMs = Date.now();
      const nowSec = Math.floor(nowMs / 1000);
      if (nowSec !== globalWaveRenderedSec) {
        globalWaveRenderedSec = nowSec;
        renderGlobalPulsePill(nowSec);
      }
      const pill = document.getElementById("fdaiGlobalLivePulse");
      const refs = getHeartbeatRefs(pill);
      if (refs && refs.traceScroll) {
        const frac = (nowMs - nowSec * 1000) / 1000;
        const dx = -(frac * PULSE_WAVE_STEP);
        refs.traceScroll.style.transform = "translate3d(" + dx.toFixed(2) + "px,0,0)";
      }
    }
    if (canRunSmoothHeartbeatLoop()) {
      globalWaveRafId = window.requestAnimationFrame(stepHeartbeatScrollFrame);
    }
  }

  function syncHeartbeatScrollLoop() {
    if (!canRunSmoothHeartbeatLoop()) {
      stopHeartbeatScrollLoop();
      return;
    }
    if (!globalWaveRafId) {
      globalWaveLastRafMs = 0;
      globalWaveRafId = window.requestAnimationFrame(stepHeartbeatScrollFrame);
    }
  }

  function setHeartbeatWaveState(pill, state, waveSnapshot) {
    if (!pill) return;
    pill.classList.toggle("is-connecting", state === "connecting");
    pill.classList.toggle("is-paused", state === "paused");
    pill.classList.toggle("is-offline", state === "offline");
    pill.dataset.hbState = state;
    const refs = getHeartbeatRefs(pill);
    if (!refs) return;
    const { traceBg, trace, traceScroll, head, headHalo } = refs;

    if (state === "live") {
      const pathStr = (waveSnapshot && waveSnapshot.path) || "";
      if (pathStr) globalLastWavePath = pathStr;
      if (traceBg) traceBg.setAttribute("d", pathStr);
      if (trace) trace.setAttribute("d", pathStr);
      if (traceScroll && prefersReducedMotion()) {
        traceScroll.style.transform = "translate3d(0,0,0)";
      }
      const showHead = Boolean(waveSnapshot && waveSnapshot.hasData);
      for (const dot of [head, headHalo]) {
        if (!dot) continue;
        if (showHead) {
          dot.setAttribute("cx", formatSvgNum(waveSnapshot.headX));
          dot.setAttribute("cy", formatSvgNum(waveSnapshot.headY));
          dot.removeAttribute("hidden");
        } else {
          dot.setAttribute("hidden", "");
        }
      }
      syncHeartbeatScrollLoop();
      return;
    }

    stopHeartbeatScrollLoop();
    if (head) head.setAttribute("hidden", "");
    if (headHalo) headHalo.setAttribute("hidden", "");
    if (traceScroll && state !== "paused") {
      traceScroll.style.transform = "translate3d(0,0,0)";
    }
    const fallbackPath = state === "paused" && globalLastWavePath
      ? globalLastWavePath
      : (HEARTBEAT_PATHS[state] || HEARTBEAT_PATHS.connecting);
    if (traceBg) traceBg.setAttribute("d", fallbackPath);
    if (trace) trace.setAttribute("d", fallbackPath);
  }

  function ensureGlobalPulsePill() {
    let pill = document.getElementById("fdaiGlobalLivePulse");
    if (pill) return pill;
    const modeGroup =
      document.querySelector('[role="group"][aria-label="데이터 모드"], [role="group"][aria-label="Data mode"]') ||
      document.querySelector("[data-data-mode]")?.closest('[role="group"]');
    if (!modeGroup || !modeGroup.parentElement) return null;
    pill = document.createElement("button");
    pill.type = "button";
    pill.id = "fdaiGlobalLivePulse";
    pill.className = "fdai-live-pulse-pill fdai-heartbeat-indicator is-connecting";
    pill.setAttribute("aria-live", "polite");
    pill.setAttribute("aria-pressed", "false");
    pill.setAttribute("aria-label", "실시간 연결 확인 중");
    pill.setAttribute("data-ut-title", "실시간 연결 확인 중");
    pill.setAttribute("data-ut-val", "대기 중");
    pill.setAttribute("data-ut-body", "운영 원장 실시간 스트림(/api/v4/live/pulse)에 연결하는 중입니다.");
    pill.setAttribute("data-ut-meta", "4초 간격 자동 갱신 · 클릭 시 일시정지");
    pill.setAttribute("data-ut-tone", "neutral");
    const svg = createHeartbeatSvg();
    const deltaDot = document.createElement("span");
    deltaDot.id = "fdaiGlobalLivePulseDelta";
    deltaDot.className = "fdai-heartbeat-delta-dot";
    deltaDot.hidden = true;
    const lbl = document.createElement("span");
    lbl.id = "fdaiGlobalLivePulseLabel";
    lbl.className = "cs-sr-only";
    lbl.textContent = "실시간 연결 확인 중";
    pill.append(svg, deltaDot, lbl);
    pill.addEventListener("pointerenter", () => renderGlobalPulsePill());
    pill.addEventListener("focus", () => renderGlobalPulsePill());
    pill.addEventListener("click", () => {
      globalPulsePaused = !globalPulsePaused;
      if (globalPulsePaused) {
        stopGlobalLivePulse();
        renderGlobalPulsePill();
      } else {
        startGlobalLivePulse();
      }
    });
    modeGroup.insertAdjacentElement("afterend", pill);
    return pill;
  }

  const RESOURCE_TYPE_KO = {
    "compute.container-app-job": "컨테이너 앱 작업",
    "compute.container-app": "컨테이너 앱",
    "compute.kubernetes-cluster": "AKS 쿠버네티스 클러스터",
    "kubernetes-cluster": "AKS 쿠버네티스 클러스터",
    "compute.virtual-machine": "가상 머신 (VM)",
    "compute.virtual-machine-scale-set": "가상 머신 확장 집합 (VMSS)",
    "compute.vm-scale-set": "가상 머신 확장 집합 (VMSS)",
    "compute.vm": "가상 머신 (VM)",
    "compute.app-service": "App Service 웹 앱",
    "compute.function-app": "Azure Function 앱",
    "database.postgresql-flexible": "PostgreSQL 데이터베이스",
    "postgresql-flexible": "PostgreSQL 데이터베이스",
    "database.sql-database": "Azure SQL 데이터베이스",
    "database.cosmos-db": "Cosmos DB",
    "cache.redis": "Redis 캐시",
    "cache-redis": "Redis 캐시",
    "network.network-security-group": "네트워크 보안 그룹 (NSG)",
    "network-security-group": "네트워크 보안 그룹 (NSG)",
    "network.application-gateway": "애플리케이션 게이트웨이",
    "network.firewall": "Azure 방화벽",
    "firewall": "Azure 방화벽",
    "network.virtual-network": "가상 네트워크 (VNet)",
    "network.vnet": "가상 네트워크 (VNet)",
    "network.load-balancer": "부하 분산 장치",
    "network.private-endpoint": "프라이빗 엔드포인트",
    "security.key-vault": "Key Vault (키 보관소)",
    "key-vault": "Key Vault (키 보관소)",
    "storage.storage-account": "스토리지 계정",
    "data-storage": "스토리지 계정",
    "messaging.service-bus": "Service Bus 메시지 브로커",
    "monitoring.log-analytics": "Log Analytics 작업 영역",
    "ai.openai": "Azure OpenAI 서비스",
    "container.registry": "컨테이너 레지스트리 (ACR)",
  };

  const ACTION_KIND_KO = {
    "hil.requested": "담당자 승인 요청 생성",
    "hil.approved": "담당자 승인 완료",
    "hil.rejected": "담당자 승인 반려",
    "hil.timeout": "승인 요청 기한 만료",
    "hil.expired": "승인 요청 기한 만료",
    "measurement.control_loop.v1": "운영 제어 루프 관측 완료",
    "measurement.control_loop": "운영 제어 루프 관측 완료",
    "control_loop.t0_evaluate": "T0 OPA 정책 규칙 평가",
    "control_loop.t1_evaluate": "과거 유사 사례 비교 평가",
    "control_loop.abstain": "근거 부족으로 조치 보류",
    "control_loop.compliant": "정책 준수 확인 완료",
    "analyzer.finding.detected": "정책·이상 항목 탐지",
    "inventory.observer.sync": "인벤토리 동기화",
    "observation_campaign.run": "정기 관측 캠페인",
    "observation_campaign.completed": "정기 관측 캠페인",
    "risk_gate.unified": "통합 위험 게이트 평가",
    "rca.hypothesis": "원인 분석 가설 도출",
    "action.executed": "자동 조치 실행 완료",
    "action.denied": "정책에 의해 조치 차단",
    "action.blocked": "정책에 의해 조치 차단",
    "action.dry_run": "사전 드라이런 검증 완료",
    "action.rolled_back": "자동 롤백 완료",
    "container.restart": "컨테이너 재시작",
    "policy.evaluated": "운영 정책 평가",
    "policy.required": "필수 정책 검증",
    "policy.violation": "운영 정책 위반 감지",
    "incident.opened": "운영 이상(장애) 감지",
    "incident.detected": "운영 이상(장애) 감지",
    "incident.resolved": "운영 이상 해결 완료",
    "inventory.observed": "리소스 인벤토리 목록 갱신",
    "inventory.upsert": "리소스 상태 정보 갱신",
    "security.finding": "보안 취약점·기준선 항목 발견",
    "promotion.approved": "자동화 승격 승인",
    "promotion.recalled": "자동화 즉시 회수",
    "conversation.delivered": "운영 알림 메시지 전송",
  };

  const ACTOR_KO = {
    "fdai.measurement": "상태 모니터링 (Heimdall)",
    "fdai.core.hil_resume": "승인 관리 (Var)",
    "fdai.core.control_loop": "운영 제어 (Odin)",
    "fdai.core.rca": "원인 분석 (Mimir)",
    "fdai.scope-draft.v1": "관리 범위 초안",
    "fdai.policy": "정책·보안 점검 (Forseti)",
    "fdai.forseti": "정책·보안 점검 (Forseti)",
    "fdai.executor": "작업 실행 (Thor)",
    "fdai.inventory": "자산 수집 (Huginn)",
    "fdai.huginn": "자산 수집 (Huginn)",
    "fdai.ontology": "자산 관계 저장소 (Muninn)",
    "fdai.muninn": "자산 관계 저장소 (Muninn)",
    "fdai.audit": "운영 이력 관리 (Saga)",
    "fdai.saga": "운영 이력 관리 (Saga)",
    "fdai.operator": "운영자 서비스",
    "fdai.pantheon.odin": "운영 제어 (Odin)",
    "fdai.pantheon.thor": "작업 실행 (Thor)",
    "fdai.pantheon.forseti": "정책·보안 점검 (Forseti)",
    "fdai.pantheon.huginn": "자산 수집 (Huginn)",
    "fdai.pantheon.heimdall": "상태 모니터링 (Heimdall)",
    "fdai.pantheon.var": "승인 관리 (Var)",
    "fdai.pantheon.vidar": "독립 효과 검증 (Vidar)",
    "fdai.pantheon.bragi": "알림·대화 안내 (Bragi)",
    "fdai.pantheon.saga": "운영 이력 관리 (Saga)",
    "fdai.pantheon.mimir": "원인 분석 (Mimir)",
    "fdai.pantheon.norns": "학습·예측 분석 (Norns)",
    "fdai.pantheon.muninn": "자산 관계 저장소 (Muninn)",
    "fdai.pantheon.njord": "비용 거버넌스 (Njord)",
    "fdai.pantheon.freyr": "용량·예측 관리 (Freyr)",
    "fdai.pantheon.loki": "카오스 복원력 검증 (Loki)",
    "fdai.delivery.azure_inventory_observer": "자산 수집 (Huginn)",
    "fdai.delivery.azure_log_observer": "상태 모니터링 (Heimdall)",
    "fdai.delivery.rule_evaluator": "원인 분석 (Mimir)",
    "fdai.delivery.ontology_projection": "자산 관계 저장소 (Muninn)",
    "fdai.delivery.observation_campaign": "상태 모니터링 (Heimdall)",
  };

  const MODE_STATE_KO = {
    "shadow": "관찰 전용 (Shadow)",
    "enforce": "자동 적용 (Enforce)",
    "dry_run": "사전 검증 (Dry-run)",
    "advisory": "권고 모드",
    "in_progress": "대응 진행 중",
    "open": "확인 필요",
    "resolved": "해결 완료",
    "closed": "종료됨",
    "pending": "승인 대기 중",
    "approved": "승인됨",
    "rejected": "반려됨",
    "timeout": "기한 만료",
    "expired": "기한 만료",
    "running": "정상 실행 중",
    "stopped": "중지됨",
    "degraded": "성능 저하",
    "healthy": "정상",
    "critical": "긴급",
    "high": "높음",
    "medium": "보통",
    "low": "낮음",
    "measured": "실측 연결됨",
    "not-measured": "미측정",
  };

  function humanizeResourceType(raw) {
    const s = String(raw || "").trim();
    if (!s) return "관측 대상";
    const key = s.toLowerCase();
    if (key === "policies/**/*.rego" || key.endsWith(".rego")) return "전체 정책 규칙 (OPA Rego)";
    if (RESOURCE_TYPE_KO[key]) return RESOURCE_TYPE_KO[key];
    for (const [k, label] of Object.entries(RESOURCE_TYPE_KO)) {
      if (key.endsWith("." + k) || key.includes(k)) return label;
    }
    if (/^[a-z0-9_.-]+$/i.test(s) && (s.includes(".") || s.includes("-") || s.includes("_"))) {
      const tail = s.split("/").pop().split(".").pop();
      return tail.replace(/[-_]+/g, " ");
    }
    return s;
  }

  const TABLE_NAME_KO = {
    "audit_log": "운영 이력",
    "ontology_resource": "연결된 자산 목록",
    "inventory_observation_journal": "자산 상태 기록",
    "operator_incident_projection": "장애 대응 이력",
    "conversation_outbound_delivery": "알림 전송 이력",
    "document_knowledge_source": "운영 지식 문서",
  };

  function humanizeTableName(raw) {
    const s = String(raw || "").trim();
    if (!s) return "운영 이력";
    return TABLE_NAME_KO[s.toLowerCase()] || s;
  }

  function humanizeAction(raw) {
    const s = String(raw || "").trim();
    if (!s) return "운영 이벤트 기록";
    const key = s.toLowerCase();
    if (ACTION_KIND_KO[key]) return ACTION_KIND_KO[key];
    if (/^inventory\.[0-9a-f]{8,}$/i.test(key)) return "자산 목록 동기화 작업";
    if (key.startsWith("observation_campaign.") || key.startsWith("observation_campaign:")) return "정기 관측 캠페인";
    if (key.startsWith("control_loop.")) return "운영 제어 루프 평가";
    if (key.startsWith("analyzer.finding")) return "정책·이상 항목 탐지";
    if (key.startsWith("risk_gate.")) return "통합 위험 게이트 평가";
    if (key.startsWith("rca.")) return "원인 분석 가설 도출";
    if (key.startsWith("hil.")) return "담당자 승인 절차 이벤트";
    if (key.startsWith("measurement.")) return "운영 상태 측정 기록";
    if (key.startsWith("incident.")) return "장애·이상 대응 이벤트";
    if (key.startsWith("security.") || key.startsWith("code_security.")) return "보안 점검 이벤트";
    if (key.startsWith("policy.") || key.startsWith("rule.")) return "운영 정책 평가 이벤트";
    if (key.startsWith("inventory.") || key.startsWith("ontology.")) return "리소스 상태 갱신";
    if (key.startsWith("container.")) return "컨테이너 운영 이벤트";
    if (key.startsWith("action.")) return "운영 조치 처리";
    return s;
  }

  function humanizeActor(raw) {
    const s = String(raw || "").trim();
    if (!s) return "FDAI 시스템";
    const key = s.toLowerCase();
    if (ACTOR_KO[key]) return ACTOR_KO[key];
    const tokens = key.split(/[^a-z0-9]+/).filter(Boolean);
    const hasTok = (tok) => tokens.includes(tok);
    if (hasTok("odin") || key.includes("control_loop")) return "운영 제어 (Odin)";
    if (hasTok("thor") || hasTok("executor")) return "작업 실행 (Thor)";
    if (hasTok("forseti") || hasTok("policy")) return "정책·보안 점검 (Forseti)";
    if (
      hasTok("huginn")
      || key.includes("azure_inventory_observer")
      || key.includes("inventory_observer")
      || key.includes("inventory_delta")
      || key.includes("event_collector")
      || hasTok("inventory")
    ) return "자산 수집 (Huginn)";
    if (
      hasTok("heimdall")
      || key.includes("observation_campaign")
      || key.includes("azure_log_observer")
      || hasTok("measurement")
      || hasTok("observation")
    ) return "상태 모니터링 (Heimdall)";
    if (hasTok("var") || hasTok("hil") || key.includes("hil_resume") || key.includes("risk_gate")) return "승인 관리 (Var)";
    if (hasTok("vidar") || key.includes("effect_verif")) return "독립 효과 검증 (Vidar)";
    if (hasTok("bragi") || hasTok("narrator") || hasTok("handover")) return "알림·대화 안내 (Bragi)";
    if (hasTok("saga") || hasTok("audit") || hasTok("auditor")) return "운영 이력 관리 (Saga)";
    if (hasTok("mimir") || hasTok("rca") || key.includes("rule_evaluator")) return "원인 분석 (Mimir)";
    if (hasTok("norns") || hasTok("learner")) return "학습·예측 분석 (Norns)";
    if (hasTok("muninn") || hasTok("ontology") || key.includes("ontology_projection")) return "자산 관계 저장소 (Muninn)";
    if (hasTok("njord") || hasTok("finops")) return "비용 거버넌스 (Njord)";
    if (hasTok("freyr") || hasTok("capacity") || hasTok("forecast")) return "용량·예측 관리 (Freyr)";
    if (hasTok("loki") || hasTok("chaos")) return "카오스 복원력 검증 (Loki)";
    if (key.includes("console-operator") || key.includes("console-v4-operator")) return "운영자 (Console)";
    return s;
  }

  function humanizeMode(raw) {
    const s = String(raw || "").trim();
    if (!s) return "미측정";
    const key = s.toLowerCase();
    return MODE_STATE_KO[key] || s;
  }

  const MONTHS_EN_SHORT = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

  function humanizeTimestamp(isoOrMs) {
    const en = isEnglishLocale();
    if (isoOrMs == null || isoOrMs === "") return en ? "Not measured" : "미측정";
    const d = typeof isoOrMs === "number" ? new Date(isoOrMs) : new Date(String(isoOrMs));
    if (Number.isNaN(d.getTime())) return String(isoOrMs);
    const pad = (n) => String(n).padStart(2, "0");
    if (en) {
      return `${MONTHS_EN_SHORT[d.getMonth()]} ${d.getDate()} ${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
    }
    return `${d.getMonth() + 1}월 ${d.getDate()}일 ${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
  }

  function humanizeEventSummary(ev) {
    const rawActor = String(ev?.actor || "").trim();
    const rawAction = String(ev?.action_kind || ev?.action || "").trim();
    const rawTarget = String(ev?.target || ev?.resource_type || "").trim();
    const rawMode = String(ev?.mode || ev?.status || "").trim();
    const actorKo = humanizeActor(rawActor);
    const actionKo = humanizeAction(rawAction);
    const targetKo = humanizeResourceType(rawTarget);
    const modeKo = rawMode ? humanizeMode(rawMode) : "";
    const title = rawTarget && targetKo !== "관측 대상"
      ? `${targetKo}: ${actionKo}`
      : actionKo;
    const description = `${actorKo}에서 ${targetKo} 대상으로 '${actionKo}' 작업을 처리했습니다.${modeKo ? ` 현재 실행 모드는 ${modeKo}입니다.` : ""}`;
    const techRows = [];
    if (ev?.id) techRows.push(["항목 식별자", String(ev.id)]);
    if (rawAction) techRows.push(["원본 액션 키", rawAction]);
    if (rawActor) techRows.push(["원본 행위자", rawActor]);
    if (rawTarget) techRows.push(["원본 대상 키", rawTarget]);
    if (rawMode) techRows.push(["원본 모드", rawMode]);
    return { title, actorKo, actionKo, targetKo, modeKo, description, techRows };
  }

  const RULE_ID_KO = {
    "compute.vm.environment-tag.required": "가상 머신 필수 environment 태그 기준",
    "compute.vm-scale-set.zone-redundancy": "가상 머신 확장 집합(VMSS) 가용성 영역 이중화 기준",
    "disk.snapshot-policy.required": "디스크 스냅샷 정책 필수 기준",
    "network.nsg.open-ssh": "NSG 공용 SSH 포트 차단 기준",
    "security.key-vault.public-access": "Key Vault 공용 접근 차단 기준",
    "kubernetes.cluster.private-cluster": "AKS 비공개 클러스터 구성 기준",
    "object-storage.private-endpoint.required": "스토리지 프라이빗 엔드포인트 필수 기준",
  };

  const REMEDIATION_ACTION_KO = {
    "remediate.tag-add": "필수 태그 자동 추가",
    "remediate.tag-update": "리소스 태그 보정",
    "remediate.scale-out": "노드 풀 확장",
    "remediate.restart": "워크로드 재시작",
    "remediate.revoke-access": "임시 접근 권한 회수",
    "remediate.restrict-network": "네트워크 접근 제한",
  };

  function humanizeRuleId(raw) {
    const s = String(raw || "").trim();
    if (!s) return "";
    const key = s.toLowerCase();
    if (RULE_ID_KO[key]) return RULE_ID_KO[key];
    if (key.includes("private-cluster")) return "AKS 비공개 클러스터 구성 기준";
    if (key.includes("private-endpoint")) return "프라이빗 엔드포인트 필수 기준";
    if (key.includes("environment-tag")) return "필수 environment 태그 기준";
    if (key.includes("snapshot")) return "디스크 스냅샷 정책 기준";
    if (key.includes("zone-redundancy")) return "가용성 영역 이중화 기준";
    if (key.includes("ddos")) return "DDoS 보호 정책 기준";
    if (key.includes("public-access")) return "공용 접근 차단 기준";
    if (key.includes("tag")) return "리소스 태그 정책 기준";
    return s.replace(/[._-]+/g, " ");
  }

  function humanizeRemediationAction(raw) {
    const s = String(raw || "").trim();
    if (!s) return "";
    const key = s.toLowerCase();
    if (REMEDIATION_ACTION_KO[key]) return REMEDIATION_ACTION_KO[key];
    if (key.startsWith("remediate.")) {
      return key.slice("remediate.".length).replace(/[._-]+/g, " ") + " 조치";
    }
    return humanizeAction(s);
  }

  function humanizeLocalClock(isoOrMs) {
    if (isoOrMs == null || isoOrMs === "") return "--:--:--";
    const d = typeof isoOrMs === "number" ? new Date(isoOrMs) : new Date(String(isoOrMs));
    if (Number.isNaN(d.getTime())) return String(isoOrMs);
    const pad = (n) => String(n).padStart(2, "0");
    return `${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
  }

  function humanizeSeverity(raw) {
    const k = String(raw || "").trim().toLowerCase();
    if (k === "critical" || k === "sev1" || k === "p0") return "긴급";
    if (k === "high" || k === "sev2" || k === "p1") return "높음";
    if (k === "medium" || k === "moderate" || k === "sev3" || k === "p2") return "보통";
    if (k === "low" || k === "sev4" || k === "p3") return "낮음";
    if (k === "info" || k === "informational") return "정보";
    return raw ? String(raw) : "미측정";
  }

  function isEnglishLocale() {
    const p = readBrowserPrefs();
    if (p.lang === "en" || p.lang === "ko") return p.lang === "en";
    const docLang = String(document.documentElement.lang || "ko").trim().toLowerCase();
    return docLang === "en" || docLang.startsWith("en-");
  }

  function humanizeCron(raw) {
    const s = String(raw || "").trim();
    const en = isEnglishLocale();
    if (!s) return en ? "Schedule not configured" : "일정 미설정";
    const parts = s.split(/\s+/);
    if (parts.length !== 5) return s;
    const [min, hour, dom, mon, dow] = parts;
    if (min === "*" && hour === "*" && dom === "*" && mon === "*" && dow === "*") {
      return en ? "Every minute" : "매분 실행";
    }
    if (/^\*\/(\d+)$/.test(min) && hour === "*" && dom === "*" && mon === "*" && dow === "*") {
      return en ? `Every ${RegExp.$1} min` : `매 ${RegExp.$1}분마다`;
    }
    if (/^\d+$/.test(min) && hour === "*" && dom === "*" && mon === "*" && dow === "*") {
      if (en) return min === "0" ? "Hourly (:00)" : `Hourly (:${String(min).padStart(2, "0")})`;
      return min === "0" ? "매시간 정각" : `매시간 ${min}분`;
    }
    if (/^\d+$/.test(min) && /^\d+$/.test(hour) && dom === "*" && mon === "*") {
      const hh = String(Number(hour)).padStart(2, "0");
      const mm = String(Number(min)).padStart(2, "0");
      if (dow === "*") return en ? `Daily ${hh}:${mm} (UTC)` : `매일 ${hh}:${mm} (UTC)`;
      if (dow === "1-5") return en ? `Weekdays ${hh}:${mm} (UTC)` : `평일 ${hh}:${mm} (UTC)`;
      if (en) {
        const dowEn = { "0": "Sun", "1": "Mon", "2": "Tue", "3": "Wed", "4": "Thu", "5": "Fri", "6": "Sat", "7": "Sun" };
        if (dowEn[dow]) return `Weekly ${dowEn[dow]} ${hh}:${mm} (UTC)`;
      } else {
        const dowMap = { "0": "일", "1": "월", "2": "화", "3": "수", "4": "목", "5": "금", "6": "토", "7": "일" };
        if (dowMap[dow]) return `매주 ${dowMap[dow]}요일 ${hh}:${mm} (UTC)`;
      }
    }
    return s;
  }

  function humanizeShortSubscription(raw) {
    const s = String(raw || "").trim();
    const en = isEnglishLocale();
    if (!s) return en ? "No subscription" : "구독 미지정";
    const m = s.match(/([0-9a-f]{8})-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/i);
    if (m) return en ? `Sub ${m[1]}…` : `구독 ${m[1]}…`;
    if (s.length > 18) return `${s.slice(0, 12)}…`;
    return s;
  }

  function cleanParens(raw) {
    let s = String(raw || "");
    // Collapse redundant outer parens wrapping inner parens: "(가상 머신 (VM))" -> "가상 머신 (VM)"
    s = s.replace(/\(([^()]*\([^()]+\)[^()]*)\)/g, "$1");
    // Ensure consistent spacing before parenthetical English tags: "모의 실행(Shadow)" -> "모의 실행 (Shadow)"
    s = s.replace(/([가-힣])\(([A-Za-z])/g, "$1 ($2");
    return s.replace(/\s{2,}/g, " ").trim();
  }

  function shortResourceId(raw) {
    const s = String(raw || "").trim();
    if (!s) return "";
    // Collapse long 24+ hex hash chunks in Azure disk/worker names
    const collapsed = s.replace(/([a-z0-9-]+?)[-_]([0-9a-f]{16,})([_-][a-z0-9-]+)?/gi, (_m, pre, _h, post) => {
      return `${pre}…${post ? post.replace(/^[_-]/, "") : ""}`;
    });
    return collapsed.length > 42 ? `${collapsed.slice(0, 26)}…${collapsed.slice(-10)}` : collapsed;
  }

  const BROWSER_PREFS_KEY = "fdai-console-browser-prefs";
  function readBrowserPrefs() {
    try {
      const parsed = JSON.parse(localStorage.getItem(BROWSER_PREFS_KEY) || "{}");
      return parsed && typeof parsed === "object" ? parsed : {};
    } catch (_e) {
      return {};
    }
  }
  function applyBrowserPrefs(prefs) {
    const p = prefs || readBrowserPrefs();
    const root = document.documentElement;
    if (typeof p.reducedMotion === "boolean") {
      if (p.reducedMotion) root.setAttribute("data-reduced-motion", "true");
      else root.removeAttribute("data-reduced-motion");
    }
    if (typeof p.lang === "string" && (p.lang === "ko" || p.lang === "en")) {
      root.lang = p.lang;
      root.setAttribute("data-locale", p.lang);
      if (window.fdaiV4I18n && typeof window.fdaiV4I18n.apply === "function") {
        window.fdaiV4I18n.apply(p.lang);
      }
    }
  }
  function writeBrowserPrefs(patch) {
    const next = Object.assign({}, readBrowserPrefs(), patch || {});
    try { localStorage.setItem(BROWSER_PREFS_KEY, JSON.stringify(next)); } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("live", _e); }
    applyBrowserPrefs(next);
    window.dispatchEvent(new CustomEvent("fdai:browser-prefs-change", { detail: next }));
    return next;
  }
  applyBrowserPrefs();
  window.fdaiV4Prefs = {
    key: BROWSER_PREFS_KEY,
    get: readBrowserPrefs,
    set: writeBrowserPrefs,
    apply: applyBrowserPrefs,
  };

  function humanizeObjectType(raw) {
    const s = String(raw || "").trim();
    if (!s) return "객체";
    const map = {
      Resource: "클라우드 리소스",
      Workload: "워크로드",
      Subscription: "구독",
      ResourceGroup: "리소스 그룹",
      Incident: "장애 인시던트",
      Alert: "운영 알림",
      Rule: "운영 규칙",
      Policy: "거버넌스 정책",
      Approval: "승인 요청",
      Authorization: "권한 부여",
      AuthorizationObject: "권한 부여 객체",
      AccessGrant: "접근 권한 부여",
      ConfigurationBaseline: "설정 기준선",
      ConfigurationDrift: "설정 이탈",
      AuditEntry: "감사 기록",
      Workflow: "자동화 워크플로",
      ActionType: "작업 유형",
      KnowledgeDocument: "운영 지식 문서",
      Evidence: "증거 아티팩트",
    };
    if (map[s]) return map[s];
    const clean = s.replace(/([a-z])([A-Z])/g, "$1 $2").replace(/[_.-]+/g, " ");
    return map[clean.replace(/\s+/g, "")] || clean;
  }

  function humanizeLinkType(raw) {
    const s = String(raw || "").trim();
    if (!s) return "연결";
    const key = s.toLowerCase().replace(/[\s-]+/g, "_");
    const map = {
      belongs_to: "소속됨",
      contains: "포함",
      depends_on: "의존",
      connects_to: "연결됨",
      routes_to: "트래픽 전달",
      attached_to: "연결 부착",
      attests_grant: "권한 검증",
      based_on: "근거 기반",
      evaluates: "규칙 평가",
      governs: "정책 적용",
      targets: "대상 지정",
      triggers: "트리거",
      mitigates: "완화 조치",
      protected_by: "보안 보호",
      monitors: "모니터링",
      ontology_link: "온톨로지 연결",
    };
    return map[key] || s.replace(/[_-]+/g, " ");
  }

  function humanizeWorkflowName(raw) {
    const s = String(raw || "").trim();
    if (!s) return "자동화 작업";
    const key = s.toLowerCase().replace(/\.v\d[\w.-]*\.ya?ml$/i, "").replace(/\.ya?ml$/i, "");
    const map = {
      "blast-radius-gated-service-restart": "영향 반경 제한 서비스 재시작",
      "change-risk-gated-scale-in": "변경 위험 심사 축소",
      "alert-routing-change": "알림 라우팅 변경",
      "alert-evaluation-change": "알림 평가 기준 변경",
      "architecture-review": "아키텍처 검토",
      "chaos-detection-validation": "카오스 탐지 검증",
      "inventory-snapshot": "인벤토리 스냅샷 수집",
      "cost-governance-analytics": "비용 거버넌스 분석",
      "configuration-remediation": "설정 이탈 시정",
      "certificate-rotation": "인증서 교체",
      "rollback-rehearsal": "롤백 사전 리허설",
    };
    return map[key] || s.replace(/[-_]+/g, " ");
  }

  const PLAIN_KO_RULES = [
    [/추가\s*전용\s*감사\s*원장/g, "변경 불가 운영 이력"],
    [/추가\s*전용\s*원장/g, "변경 불가 운영 이력"],
    [/감사\s*원장/g, "운영 이력"],
    [/승인\s*대기함\s*\(HIL\)/g, "승인 대기함"],
    [/사람\s*승인\s*대기\s*\(HIL\)/g, "담당자 승인 대기"],
    [/사람\s*승인\s*대기열/g, "담당자 승인 대기열"],
    [/사람\s*승인\s*대기/g, "담당자 승인 대기"],
    [/사람\s*승인\s*요청/g, "담당자 승인 요청"],
    [/사람\s*승인/g, "담당자 승인"],
    [/승인\s*요청\s*큐\s*\(Var\s+HIL\s*·\s*CAB\)/g, "승인 대기함 (변경 승인)"],
    [/\(Var\s+HIL\)/g, "(담당자 승인)"],
    [/Var\s+HIL\s*승인\s*대기/g, "담당자 승인 대기"],
    [/Var\s+HIL/g, "담당자 승인"],
    [/HIL\s*승인\s*필수/g, "담당자 승인 필수"],
    [/HIL\s*승인/g, "담당자 승인"],
    [/기한부\s*HIL\s*예외/g, "기한부 담당자 승인 예외"],
    [/카오스\s*HIL/g, "카오스 담당자 승인"],
    [/HIL\s*필수/g, "담당자 승인 필수"],
    [/Intent\+HIL/g, "요청·담당자 승인"],
    [/승인\s*요청\s*\(HIL-(\d+)\)/g, "승인 요청 #$1"],
    [/\s*\(HIL\)/g, ""],
    [/\bHIL\b/g, "담당자 승인"],
    [/조회\s*전용\s*실측\s*투영/g, "실제 운영 데이터 기준 (읽기 전용)"],
    [/실시간\s*운영\s*(?:데이터베이스|DB)\s*읽기\s*전용\s*투영/g, "실제 운영 데이터 (읽기 전용)"],
    [/읽기\s*전용\s*투영/g, "읽기 전용 조회"],
    [/조회\s*전용\s*투영/g, "읽기 전용 조회"],
    [/실측\s*투영/g, "실제 운영 데이터"],
    [/관측\s*사각지대/g, "아직 수집되지 않은 항목"],
    [/근거\s*성격/g, "데이터 출처 구분"],
    [/근거\s*기준\s*시각/g, "확인 시각"],
    [/근거\s*원천\s*교차\s*검증/g, "관련 화면 바로가기"],
    [/근거\s*원천/g, "관련 데이터 출처"],
    [/근거\s*및\s*영향/g, "사유 및 영향"],
    [/근거\s*부족\s*보류/g, "판단 보류 (정보 부족)"],
    [/부분\s*근거/g, "일부 항목 미수집"],
    [/전체\s*근거\s*준비됨/g, "전체 항목 수집 완료"],
    [/근거\s*확정/g, "원인 확인 완료"],
    [/웹\s*수집\s*아티팩트/g, "웹 수집 자료"],
    [/보관\s*아티팩트/g, "보관 자료"],
    [/상태\s*전이/g, "상태 변경 이력"],
    [/결정론적/g, "규칙 기반"],
    [/\s+—\s+/g, ": "],
  ];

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

  window.fdaiV4Humanize = {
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
      const pausedAge = globalLastPulseRxAt ? (formatAgeKo(globalLastPulseRxAt) + " 마지막 갱신") : "일시정지";
      const sr = "실시간 동기화 일시정지 · " + pausedAge;
      if (lbl) lbl.textContent = sr;
      pill.setAttribute("aria-label", sr);
      pill.setAttribute("data-ut-title", "실시간 동기화 일시정지");
      pill.setAttribute("data-ut-val", pausedAge);
      pill.setAttribute(
        "data-ut-body",
        globalLastPulseRxAt
          ? (formatAgeKo(globalLastPulseRxAt) + "에 마지막으로 갱신되었습니다. 클릭하면 실시간 동기화를 재개합니다.")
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
      pill.setAttribute("data-ut-body", "운영 원장 실시간 스트림(/api/v4/live/pulse)에 연결하는 중입니다.");
      pill.setAttribute("data-ut-meta", "4초 간격 자동 갱신 · 클릭 시 일시정지");
      pill.setAttribute("data-ut-tone", "neutral");
      refreshTip();
      return;
    }
    const measured = globalLastPulse.measurement_status === "measured" && !globalPulseOffline;
    if (!measured) {
      setHeartbeatWaveState(pill, "offline");
      if (deltaDot) deltaDot.hidden = true;
      const offAge = globalLastPulseRxAt ? (formatAgeKo(globalLastPulseRxAt) + " 확인") : "미연결";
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
    const sr = "실시간 연결됨 · " + age + "에 갱신됨" + deltaTxt + recentSseTxt;
    const srOut =
      window.fdaiV4I18n && typeof window.fdaiV4I18n.t === "function"
        ? window.fdaiV4I18n.t(sr)
        : sr;
    if (lbl) lbl.textContent = srOut;
    pill.setAttribute("aria-label", srOut);
    const lat = globalLastPulse.db_latency_ms != null ? (globalLastPulse.db_latency_ms + "ms") : "—";
    const resTotal = globalLastPulse.ontology_resources_total != null ? Number(globalLastPulse.ontology_resources_total).toLocaleString() : "—";
    const hil = globalLastPulse.hil_pending != null ? Number(globalLastPulse.hil_pending).toLocaleString() : "—";
    const rawTarget = (globalLastPulse.latest_event && globalLastPulse.latest_event.target) || "";
    const targetKo = rawTarget ? humanizeResourceType(rawTarget) : "운영 원장";
    const tLive = (v) =>
      window.fdaiV4I18n && typeof window.fdaiV4I18n.t === "function"
        ? window.fdaiV4I18n.t(String(v))
        : String(v);
    pill.setAttribute("data-ut-title", tLive("실시간 연결됨"));
    pill.setAttribute("data-ut-val", tLive(age + " 갱신"));
    pill.setAttribute(
      "data-ut-body",
      tLive(age + "에 갱신되었습니다" + deltaTxt + recentSseTxt + " · 관측 리소스 " + resTotal + "개 · 승인 대기 " + hil + "건 · 최근 관측: " + targetKo)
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
      const es = new EventSource("/api/v4/live/pulse");
      es.addEventListener("pulse", (ev) => {
        try {
          const payload = JSON.parse(ev.data);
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
        if (es.readyState === EventSource.CLOSED || globalPulseErrorCount >= 2) {
          globalPulseOffline = true;
          markPulseDisconnected(Math.floor(Date.now() / 1000));
        }
        renderGlobalPulsePill();
      };
      globalPulseEs = es;
      startGlobalAgeTimer();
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

  window.fdaiV4Shimmer = {
    border: (el, ms) => triggerShimmerClass(el, "fdai-shimmer-border", ms),
    bg: (el, ms) => triggerShimmerClass(el, "fdai-shimmer-bg", ms),
    pulse: (el, ms) => triggerShimmerClass(el, "fdai-shimmer-pulse", ms),
    markStreaming: (el, active) => {
      if (el && el instanceof Element) el.classList.toggle("fdai-live-streaming", Boolean(active));
    },
  };

  /* =========================================================================
     Global Bottom Ticker Bar (All Console v4 Pages)
     - 58+ curated & live-ledger messages, deduplicated across page transitions
     - Vertical slide-up every 5s, pause on hover/focus, compact recent-3 popover
     - Clickable links both inline and inside the hover popover
     ========================================================================= */
  const GLOBAL_TICKER_STATIC_CATALOG = [
    { id: "s01", priority: "highlight", badge: "실측 연동", tone: "live", text: "로컬 PostgreSQL 실측 원장과 직접 연동되었습니다. 미수집 필드는 0이나 예제 값으로 대체하지 않습니다." },
    { id: "s02", priority: "info", badge: "운영 원칙", tone: "live", text: "결정론 규칙(T0)으로 반복 이벤트를 우선 처리하고, 잔여 모호성만 근거 검증을 거쳐 AI(T1/T2)로 분석합니다.", href: "/governance/trust-routing", linkText: "신뢰 라우팅" },
    { id: "s03", priority: "info", badge: "안전 경계", tone: "sec", text: "모든 상태 변경은 담당자의 명시적 승인이나 사전 위임 없이는 실행되지 않으며, 미응답 항목은 자동 승인되지 않습니다.", href: "/operations/hil-queue", linkText: "승인 대기열" },
    { id: "s04", priority: "info", badge: "7대 안전장치", tone: "live", text: "모든 변경 조치에는 중단 조건·검증 롤백·영향 제한·사전 시뮬레이션·잠금·멱등키·2단계 감사가 적용됩니다.", href: "/overview/control-assurance", linkText: "안전 통제" },
    { id: "s05", priority: "info", badge: "관찰 우선", tone: "auto", text: "신규 자동화 기능은 관찰(Shadow) 모드로 시작하며, 승격 게이트 증거 또는 승인된 전환으로만 실행 단계에 진입합니다.", href: "/governance/promotion-gates", linkText: "승격 심사" },
    { id: "s06", priority: "info", badge: "역할 분리", tone: "human", text: "사람 승인자(Var)와 변경 실행자(Thor)의 정체성은 항상 분리 기록되어 단일 권한 오남용을 차단합니다.", href: "/agents/pantheon", linkText: "에이전트 구성" },
    { id: "s07", priority: "info", badge: "결과 검증", tone: "live", text: "API 호출 성공이나 요청 접수는 완료로 간주하지 않으며, 독립된 권위 관측으로 실제 효과를 검증합니다.", href: "/evidence/audit", linkText: "감사 원장" },
    { id: "s08", priority: "info", badge: "온톨로지", tone: "auto", text: "모든 리소스·관계·근거·조치는 표준 운영 온톨로지에 근거하며, 온톨로지는 의미를 검증하되 권한을 부여하지 않습니다.", href: "/governance/ontology", linkText: "온톨로지" },
    { id: "s09", priority: "info", badge: "인과 분리", tone: "sre", text: "시계열 상관관계와 원인은 엄격히 구분하며, 근거가 부족하거나 오래된 경우 추정 대신 보류·확인을 선택합니다.", href: "/evidence/rca", linkText: "원인 분석" },
    { id: "s10", priority: "info", badge: "시간축 안내", tone: "live", text: "대시보드 차트·툴팁·드로어 시각은 모두 브라우저 로컬 시간대 기준으로 통일되어 표시됩니다.", href: "/overview/dashboard", linkText: "대시보드" },
    { id: "s11", priority: "info", badge: "예측 영역", tone: "auto", text: "실측 예측 모델 결과가 없는 경우 미래(+5m) 예측 구간은 예제 점 없이 미측정 상태로 정직하게 비워둡니다." },
    { id: "s12", priority: "info", badge: "즉시 회수", tone: "sec", text: "이상 징후나 회귀가 감지되면 즉시 회수(Recall)와 자동 강등(Demotion)이 모든 운영자 예외보다 최우선 적용됩니다.", href: "/overview/control-assurance", linkText: "회수 현황" },
    { id: "s13", priority: "info", badge: "감사 무결성", tone: "live", text: "감사 원장은 추가 전용(Append-only) 해시 체인으로 기록되어 사후 변조 검증과 타임라인 재생을 지원합니다.", href: "/evidence/audit", linkText: "감사 원장" },
    { id: "s14", priority: "info", badge: "단축키 팁", tone: "auto", text: "어느 화면에서나 Ctrl+K(⌘K)로 전체 메뉴를 빠르게 검색하고 Ctrl+J로 AI 운영 채팅을 열 수 있습니다." },
    { id: "s15", priority: "info", badge: "링크 공유", tone: "auto", text: "카드·행·산점도 항목을 선택하면 주소창에 고유 ?item= URL이 반영되어 팀원에게 동일 상태를 바로 공유할 수 있습니다." },
    { id: "s16", priority: "info", badge: "Live / Sample", tone: "live", text: "상단 Live / Sample 토글로 실측 PostgreSQL 원장 화면과 교육용 예제 화면을 데이터 혼합 없이 전환할 수 있습니다." },
    { id: "s17", priority: "info", badge: "스코프 필터", tone: "auto", text: "구독·리소스 그룹 필터를 변경하면 대시보드 지표·관측 항목·시계열이 선택한 범위에 맞춰 즉시 재집계됩니다." },
    { id: "s18", priority: "info", badge: "영향 반경", tone: "sre", text: "변경 전 Blast Radius(영향 반경) 시뮬레이션으로 다운스트림 의존성과 동시 장애 위험을 사전에 확인하세요.", href: "/governance/blast-radius", linkText: "영향 반경" },
    { id: "s19", priority: "info", badge: "비용 거버넌스", tone: "auto", text: "미수집 과금·절감 지표는 0원으로 표시하지 않고 미측정으로 유지하며, 확인된 비용 항목만 집계합니다.", href: "/overview/cost-governance", linkText: "비용 거버넌스" },
    { id: "s20", priority: "info", badge: "AI 토큰 절감", tone: "live", text: "결정론 규칙(T0) 비중이 높을수록 AI 추론 비용과 응답 지연이 동시에 감소합니다. 모델별 호출 분포를 점검하세요.", href: "/overview/llm-cost", linkText: "AI 모델 비용" },
    { id: "s21", priority: "info", badge: "관측 신선도", tone: "auto", text: "Heimdall 관측 수집기는 리소스 상태의 유효 시각·수집 시각·기록 시각을 분리해 신선도 저하를 즉시 알립니다.", href: "/overview/dashboard-v2", linkText: "리소스 현황" },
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
    const STORAGE_KEY = "fdai_v4_ticker_state_v1";
    const CACHE_KEY = "fdai_v4_ticker_dash_cache_v1";
    const TICKER_INTERVAL_MS = 5000;
    const PRIORITY_RANK = { critical: 0, warn: 1, highlight: 2, info: 3 };

    const seenIds = new Set();
    const priorityQueue = [];
    let recentHistory = [];
    let catalogCursor = 0;
    let currentMsg = null;
    let shownCount = 0;
    let totalPoolSize = GLOBAL_TICKER_STATIC_CATALOG.length + 14;
    let rotateTimer = null;
    let isHoverPaused = false;
    let mountedBar = null;
    let initialized = false;
    let dashboardIngested = false;

    function safeHref(url) {
      if (!url || typeof url !== "string") return "";
      const t = url.trim();
      if (t.startsWith("/") && !t.startsWith("//")) return t;
      return "";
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
      nextBtn.setAttribute("aria-label", "다음 운영 안내 메시지 보기");
      nextBtn.textContent = "다음";

      right.append(counter, nextBtn);

      const popover = document.createElement("div");
      popover.className = "fdai-ticker-popover";
      popover.id = hostEl.id === "ovBottomTickerBar" ? "ovBottomTickerPopover" : "fdaiGlobalTickerPopover";
      popover.dataset.tickerRole = "popover";
      popover.setAttribute("role", "region");
      popover.setAttribute("aria-label", "최근 운영 안내 3건");

      const popHead = document.createElement("div");
      popHead.className = "fdai-ticker-pop-head";
      const popTitle = document.createElement("span");
      popTitle.textContent = "최근 안내 (3건)";
      const popHint = document.createElement("span");
      popHint.textContent = "클릭 이동 · 호버 일시정지";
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
        ".fdai-ticker-popover{position:absolute;left:0;bottom:calc(100% + 6px);width:min(540px,calc(100vw - 40px));padding:6px 8px;border:1px solid var(--line,#d1d5db);border-radius:8px;background:var(--surface,#fff);box-shadow:0 8px 20px rgba(15,23,42,.13);display:grid;gap:4px;opacity:0;transform:translateY(4px);pointer-events:none;transition:opacity .14s ease,transform .14s ease;z-index:65;}",
        ".fdai-ticker-popover::after{content:'';position:absolute;left:0;right:0;top:100%;height:10px;}",
        ".fdai-global-ticker:hover .fdai-ticker-popover,.fdai-global-ticker:focus-within .fdai-ticker-popover{opacity:1;transform:translateY(0);pointer-events:auto;}",
        ".fdai-ticker-pop-head{display:flex;justify-content:space-between;font-size:12px;font-weight:600;}",
        ".fdai-ticker-pop-list{display:grid;gap:3px;}",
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
      target.addEventListener("mouseenter", pause);
      target.addEventListener("mouseleave", resume);
      target.addEventListener("focusin", pause);
      target.addEventListener("focusout", (ev) => {
        if (!target.contains(ev.relatedTarget)) resume();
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
      rotateTimer = window.setTimeout(() => {
        rotateTimer = null;
        if (!isHoverPaused) playNext();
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
      shownCount = Math.min(totalPoolSize, Math.max(1, seenIds.size));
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
          href: incId && window.fdaiV4Selection ? window.fdaiV4Selection.buildItemUrl("incidents", incId) : "/operations/incidents",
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
          href: "/overview/dashboard-v2",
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
          href: "/overview/dashboard-v2",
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
      const actorTxt = evSum.actorKo ? evSum.actorKo.replace(/\s*\(([^)]+)\)/g, " · $1") : "운영 엔진";
      enqueue({
        id: `live:rt:${seqNum || Date.now()}`,
        priority: "highlight",
        badge: "새 기록 감지",
        tone: "live",
        text: `실시간 새 이벤트 감지: ${evSum.title} (${actorTxt})`,
        href: seqNum && window.fdaiV4Selection ? window.fdaiV4Selection.buildItemUrl("audit", `audit:${seqNum}`) : "/evidence/audit",
        linkText: "감사 원장",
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
        const data = await fetchJsonSafe("/api/v4/overview/dashboard?subscription=all&window=15m");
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
        if (!dashboardIngested) hydrateFromBackgroundDashboard();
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

  window.fdaiV4Ticker = globalTickerEngine;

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
      } else {
        renderGlobalPulsePill();
        syncHeartbeatScrollLoop();
        if (globalPulseEs) startGlobalAgeTimer();
      }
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

  window.fdaiV4Live = {
    bootstrap: boot,
    panelContracts: PANEL_CONTRACTS,
    humanize: window.fdaiV4Humanize,
    shimmer: window.fdaiV4Shimmer,
    ticker: window.fdaiV4Ticker,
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
