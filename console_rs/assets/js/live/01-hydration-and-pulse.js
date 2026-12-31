// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/* FDAI Console v1 — XSS-Safe Full-Stack Live Hydration Engine (65 panels).
   Uses textContent / DOM element creation exclusively (zero untrusted innerHTML).
   Preserves honest not-measured semantics in Live mode without leaking mockup values. */
(function () {
  "use strict";

  function tUi(ko, en) {
    if (window.fdaiV1I18n && typeof window.fdaiV1I18n.t === "function") {
      return window.fdaiV1I18n.t(ko, en);
    }
    let lang = "";
    try {
      const parsed = JSON.parse(localStorage.getItem("fdai-console-browser-prefs") || "{}");
      if (parsed && (parsed.lang === "en" || parsed.lang === "ko")) lang = parsed.lang;
    } catch (_e) { /* ignore storage restrictions */ }
    if (!lang) {
      lang = (window.fdaiV1Prefs && window.fdaiV1Prefs.lang) ||
        (document.documentElement && document.documentElement.lang) || "ko";
    }
    return String(lang).toLowerCase().startsWith("en") ? en : ko;
  }

  const PANEL_CONTRACTS = {
    "dashboard": { domain: "overview", endpoint: "/api/v1/overview/dashboard", virtualized: false },
    "resources": { domain: "overview", endpoint: "/api/v1/overview/resources", virtualized: true },
    "operating-outcomes": { domain: "overview", endpoint: "/api/v1/overview/outcomes", virtualized: false },
    "control-assurance": { domain: "overview", endpoint: "/api/v1/overview/control-assurance", virtualized: false },
    "verticals": { domain: "overview", endpoint: "/api/v1/overview/verticals", virtualized: false },
    "cost-governance": { domain: "overview", endpoint: "/api/v1/overview/cost-governance", virtualized: false },
    "llm-cost": { domain: "overview", endpoint: "/api/v1/overview/llm-cost", virtualized: false },
    "live": { domain: "operations", endpoint: "/api/v1/operations/live", virtualized: false },
    "change-history": { domain: "operations", endpoint: "/api/v1/operations/change-history", virtualized: false },
    "gpu": { domain: "operations", endpoint: "/api/v1/operations/gpu", virtualized: false },
    "incidents": { domain: "operations", endpoint: "/api/v1/operations/incidents", virtualized: true },
    "code-security": { domain: "operations", endpoint: "/api/v1/operations/security", virtualized: false },
    "vulnerability-risk": { domain: "operations", endpoint: "/api/v1/operations/security", virtualized: false },
    "configuration-baselines": { domain: "operations", endpoint: "/api/v1/operations/baselines", virtualized: false },
    "threat-map": { domain: "labs", endpoint: "/api/v1/operations/threat-map", virtualized: false },
    "hil-queue": { domain: "operations", endpoint: "/api/v1/operations/hil-queue", virtualized: false },
    "alert-quality": { domain: "operations", endpoint: "/api/v1/operations/alert-quality", virtualized: false },
    "detection-readiness": { domain: "operations", endpoint: "/api/v1/operations/detection-readiness", virtualized: false },
    "conversation-delivery": { domain: "settings", endpoint: "/api/v1/operations/conversation-delivery", virtualized: false },
    "workflow-apps": { domain: "operations", endpoint: "/api/v1/operations/workflow-apps", virtualized: false },
    "automation-blueprints": { domain: "governance", endpoint: "/api/v1/operations/automation-blueprints", virtualized: false },
    "processes": { domain: "operations", endpoint: "/api/v1/operations/processes", virtualized: false },
    "scheduler-runs": { domain: "operations", endpoint: "/api/v1/operations/scheduler-runs", virtualized: false },
    "background-tasks": { domain: "operations", endpoint: "/api/v1/operations/background-tasks", virtualized: false },
    "scheduled-continuations": { domain: "operations", endpoint: "/api/v1/operations/scheduled-continuations", virtualized: false },
    "provision": { domain: "settings", endpoint: "/api/v1/operations/provision", virtualized: false },
    "onboarding": { domain: "settings", endpoint: "/api/v1/operations/onboarding", virtualized: false },
    "change-requests": { domain: "operations", endpoint: "/api/v1/changes/requests", virtualized: false },
    "change-calendar": { domain: "operations", endpoint: "/api/v1/changes/calendar", virtualized: false },
    "agents": { domain: "agents", endpoint: "/api/v1/agents/summary", virtualized: false },
    "pantheon": { domain: "agents", endpoint: "/api/v1/agents/pantheon", virtualized: false },
    "handover": { domain: "agents", endpoint: "/api/v1/agents/handover", virtualized: false },
    "agent-activity": { domain: "agents", endpoint: "/api/v1/agents/activity", virtualized: true },
    "skills": { domain: "agents", endpoint: "/api/v1/agents/skills", virtualized: false },
    "capabilities": { domain: "agents", endpoint: "/api/v1/agents/capabilities", virtualized: false },
    "rules": { domain: "governance", endpoint: "/api/v1/governance/rules", virtualized: true },
    "trust-routing": { domain: "governance", endpoint: "/api/v1/governance/trust-routing", virtualized: false },
    "ontology": { domain: "governance", endpoint: "/api/v1/governance/ontology/instances", virtualized: true },
    "scope": { domain: "governance", endpoint: "/api/v1/governance/scope", virtualized: false },
    "architecture": { domain: "governance", endpoint: "/api/v1/governance/architecture/map", virtualized: true },
    "blast-radius": { domain: "governance", endpoint: "/api/v1/governance/blast-radius", virtualized: true },
    "promotion-gates": { domain: "governance", endpoint: "/api/v1/governance/promotion-gates", virtualized: false },
    "workflow-builder": { domain: "governance", endpoint: "/api/v1/governance/workflows", virtualized: false },
    "knowledge": { domain: "governance", endpoint: "/api/v1/governance/knowledge", virtualized: false },
    "repositories": { domain: "governance", endpoint: "/api/v1/governance/knowledge", virtualized: false },
    "documents": { domain: "governance", endpoint: "/api/v1/governance/documents", virtualized: false },
    "audit": { domain: "evidence", endpoint: "/api/v1/evidence/audit", virtualized: true },
    "trace": { domain: "evidence", endpoint: "/api/v1/evidence/trace", virtualized: true },
    "rca": { domain: "evidence", endpoint: "/api/v1/evidence/rca", virtualized: false },
    "browser-evidence": { domain: "evidence", endpoint: "/api/v1/evidence/browser-evidence", virtualized: false },
    "conversation-search": { domain: "evidence", endpoint: "/api/v1/evidence/conversations", virtualized: true },
    "reports": { domain: "evidence", endpoint: "/api/v1/evidence/reports", virtualized: false },
    "settings-general": { domain: "settings", endpoint: "/api/v1/settings/general", virtualized: false },
    "settings-environment": { domain: "settings", endpoint: "/api/v1/settings/environment", virtualized: false },
    "settings-provision": { domain: "settings", endpoint: "/api/v1/operations/provision", virtualized: false },
    "settings-scope": { domain: "settings", endpoint: "/api/v1/settings/azure-scope", virtualized: false },
    "settings-models": { domain: "settings", endpoint: "/api/v1/settings/models", virtualized: false },
    "settings-runtime": { domain: "settings", endpoint: "/api/v1/settings/runtime", virtualized: false },
    "settings-iam": { domain: "settings", endpoint: "/api/v1/settings/iam", virtualized: false },
    "settings-integrations": { domain: "settings", endpoint: "/api/v1/settings/integrations", virtualized: false },
    "settings-diagnostics": { domain: "settings", endpoint: "/api/v1/settings/diagnostics", virtualized: false },
    "settings-memory": { domain: "settings", endpoint: "/api/v1/settings/memory", virtualized: false },
    "labs": { domain: "labs", endpoint: "/api/v1/labs/summary", virtualized: false },
    "aks-commerce": { domain: "labs", endpoint: "/api/v1/labs/aks-commerce", virtualized: false },
    "assurance-twin": { domain: "labs", endpoint: "/api/v1/labs/assurance-twin", virtualized: false },
    "forecast-learning": { domain: "labs", endpoint: "/api/v1/labs/forecast-learning", virtualized: false },
    "conversation-assurance": { domain: "labs", endpoint: "/api/v1/labs/conversation-assurance", virtualized: false },
    "context-selection-comparisons": { domain: "labs", endpoint: "/api/v1/labs/context-comparisons", virtualized: false },
    "command-deck-chat": { domain: "chat", endpoint: "/api/v1/chat/sessions", virtualized: false },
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
      isMeasured
        ? tUi("PostgreSQL 실측 연결됨", "PostgreSQL live connected")
        : tUi("미측정 (" + (reason || "not-measured") + ")", "Not measured (" + (reason || "not-measured") + ")")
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

  let authExpiredBannerShown = false;
  function clearAuthSessionExpiredBanner() {
    if (!authExpiredBannerShown) return;
    authExpiredBannerShown = false;
    const existing = document.getElementById("fdaiSessionExpiredBanner");
    if (existing && existing.parentNode) existing.parentNode.removeChild(existing);
  }
  function notifyAuthSessionExpired() {
    if (authExpiredBannerShown || typeof document === "undefined" || !document.body) return;
    authExpiredBannerShown = true;
    const isKo = (document.documentElement.lang || "").toLowerCase().startsWith("ko");
    const banner = document.createElement("div");
    banner.id = "fdaiSessionExpiredBanner";
    banner.setAttribute("role", "alert");
    banner.style.cssText =
      "position:fixed;top:12px;left:50%;transform:translateX(-50%);z-index:99999;" +
      "display:flex;align-items:center;gap:12px;padding:10px 16px;border-radius:10px;" +
      "background:#1e293b;color:#f8fafc;border:1px solid #f59e0b;box-shadow:0 8px 24px rgba(0,0,0,.35);font-size:13px;";
    const msg = document.createElement("span");
    msg.textContent = isKo
      ? "인증 세션이 만료되었습니다. 다시 로그인해 주세요."
      : "Your sign-in session has expired. Please sign in again.";
    const link = document.createElement("a");
    const nextUri = encodeURIComponent(window.location.pathname + window.location.search);
    link.href = "/.auth/login/aad?post_login_redirect_uri=" + nextUri;
    link.textContent = isKo ? "다시 로그인" : "Sign in again";
    link.style.cssText =
      "padding:5px 12px;border-radius:6px;background:#f59e0b;color:#0f172a;font-weight:600;text-decoration:none;";
    const dismiss = document.createElement("button");
    dismiss.type = "button";
    dismiss.textContent = "×";
    dismiss.setAttribute("aria-label", isKo ? "닫기" : "Dismiss");
    dismiss.style.cssText =
      "background:transparent;border:none;color:#cbd5e1;font-size:16px;cursor:pointer;padding:0 4px;";
    dismiss.addEventListener("click", clearAuthSessionExpiredBanner);
    banner.appendChild(msg);
    banner.appendChild(link);
    banner.appendChild(dismiss);
    document.body.appendChild(banner);
    window.dispatchEvent(new CustomEvent("fdai:auth-session-expired"));
  }
  window.__fdaiNotifyAuthExpired = notifyAuthSessionExpired;

  async function fetchJsonSafe(url, opts) {
    const o = opts || {};
    const method = String(o.method || "GET").toUpperCase();
    const cacheable = method === "GET" && !o.fresh && !o.signal;
    if (cacheable) {
      const hit = shortGetCache.get(url);
      // The fetch wrapper in shell.rs records each write; an answer from before it is out of date.
      const lastWriteAt = Number(window.__fdaiLastApiWriteAt) || 0;
      if (hit && hit.began > lastWriteAt && (Date.now() - hit.ts) < SHORT_GET_TTL_MS) {
        return hit.res;
      }
      if (inflightGetMap.has(url) && inflightGetMap.get(url).began > lastWriteAt) {
        return inflightGetMap.get(url).runner;
      }
    }
    const began = Date.now();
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
        if (resp.status === 401 || resp.type === "opaqueredirect") {
          notifyAuthSessionExpired();
        } else if (resp.ok) {
          clearAuthSessionExpiredBanner();
        }
        const data = await resp.json().catch(() => null);
        const elapsed = (typeof performance !== "undefined" && typeof performance.now === "function" ? performance.now() : Date.now()) - startedAt;
        recordApiLatency(url, elapsed, resp.status);
        const res = { ok: resp.ok, status: resp.status, data };
        if (cacheable && res.ok) {
          shortGetCache.set(url, { ts: Date.now(), began, res });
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
        if (cacheable && inflightGetMap.get(url)?.began === began) inflightGetMap.delete(url);
      }
    })();
    if (cacheable) inflightGetMap.set(url, { began, runner });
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

  function renderAuditIntegrityBadge(container, auditIntegrity) {
    if (!container) return;
    container.replaceChildren();
    const verified = auditIntegrity && auditIntegrity.status === "verified";
    // A gap count next to "unavailable" was never counted.
    const checked = auditIntegrity && auditIntegrity.status !== "unavailable" && auditIntegrity.status !== "not-measured";
    const gaps = checked && typeof auditIntegrity.current_link_gap_count === "number" ? auditIntegrity.current_link_gap_count : null;
    const text = verified
      ? tUi(
          "운영 이력 무결성: 검증됨 · 결손 " + (gaps == null ? 0 : gaps) + "건",
          "History integrity: verified · " + (gaps == null ? 0 : gaps) + " gap(s)"
        )
      : (gaps == null
          ? tUi("운영 이력 무결성: 미측정", "History integrity: not measured")
          : tUi(
              "운영 이력 무결성 주의 · 결손 " + gaps + "건",
              "History integrity warning · " + gaps + " gap(s)"
            ));
    container.appendChild(createTextNodeEl("span", verified ? "cs-badge tone-live" : "cs-badge tone-neutral", text));
  }

  const boot = window.__FDAI_V1_BOOTSTRAP__ || {};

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
      window.fdaiV1I18n && typeof window.fdaiV1I18n.t === "function"
        ? window.fdaiV1I18n.t(String(v))
        : String(v);
    for (const sel of selects) {
      if (!savedSubOptions.has(sel)) {
        savedSubOptions.set(
          sel,
          Array.from(sel.options).map((o) => ({ value: o.value, text: o.textContent || "" }))
        );
      }
    }
    const res = await fetchJsonSafe("/api/v1/overview/summary");
    if (seq !== subHydrateSeq) return;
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
      allOpt.textContent = tSub("구독: 전체 (" + subs.length + ")");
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
  const PULSE_WAVE_STORAGE_KEY = "fdai_v1_live_wave_v1";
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

  let pulseWaveSaveTimer = 0;
  let pulseWaveLastSaveMs = 0;
  function savePulseWaveToSessionNow() {
    if (pulseWaveSaveTimer) {
      window.clearTimeout(pulseWaveSaveTimer);
      pulseWaveSaveTimer = 0;
    }
    try {
      if (!window.sessionStorage) return;
      const nowSec = Math.floor(Date.now() / 1000);
      prunePulseWave(nowSec);
      const rows = Array.from(pulseWaveMap.values())
        .filter((b) => b.sec >= nowSec - PULSE_WAVE_BUCKETS)
        .sort((a, b) => a.sec - b.sec)
        .slice(-PULSE_WAVE_BUCKETS);
      window.sessionStorage.setItem(PULSE_WAVE_STORAGE_KEY, JSON.stringify(rows));
      pulseWaveLastSaveMs = Date.now();
    } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("live", _e); }
  }

  function savePulseWaveToSession() {
    const now = Date.now();
    if (now - pulseWaveLastSaveMs >= 1000) {
      savePulseWaveToSessionNow();
      return;
    }
    if (!pulseWaveSaveTimer) {
      pulseWaveSaveTimer = window.setTimeout(
        savePulseWaveToSessionNow,
        Math.max(100, 1000 - (now - pulseWaveLastSaveMs))
      );
    }
  }
  window.addEventListener("pagehide", savePulseWaveToSessionNow);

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
    if (globalPulsePaused) return;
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
    if (!rxMs) return tUi("연결 중", "Connecting");
    const sec = Math.max(0, Math.floor((Date.now() - rxMs) / 1000));
    if (sec < 60) return tUi(sec + "초 전", sec + "s ago");
    const min = Math.floor(sec / 60);
    const rem = sec % 60;
    if (min < 60) {
      return rem > 0
        ? tUi(min + "분 " + rem + "초 전", min + "m " + rem + "s ago")
        : tUi(min + "분 전", min + "m ago");
    }
    return tUi(Math.floor(min / 60) + "시간 전", Math.floor(min / 60) + "h ago");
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
    if (globalPulsePaused || prefersReducedMotion()) return false;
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
    const pillSlot = document.getElementById("fdaiGlobalLivePulseSlot");
    if (!pillSlot || !pillSlot.parentElement) return null;
    pill = document.createElement("button");
    pill.type = "button";
    pill.id = "fdaiGlobalLivePulse";
    pill.className = "fdai-live-pulse-pill fdai-heartbeat-indicator is-connecting";
    // The pill re-labels every ~4 s; announcing each beat floods screen readers. Its
    // aria-label stays current for focus, and connection failures use the conn banner.
    pill.setAttribute("aria-live", "off");
    pill.setAttribute("aria-pressed", "false");
    pill.setAttribute("aria-label", tUi("실시간 연결 확인 중", "Checking live connection"));
    pill.setAttribute("data-ut-title", tUi("실시간 연결 확인 중", "Checking live connection"));
    pill.setAttribute("data-ut-val", tUi("대기 중", "Connecting"));
    pill.setAttribute("data-ut-body", tUi("운영 이력 실시간 스트림(/api/v1/live/pulse)에 연결하는 중입니다.", "Connecting to the live operations history stream (/api/v1/live/pulse)."));
    pill.setAttribute("data-ut-meta", tUi("4초 간격 자동 갱신 · 클릭 시 일시정지", "Auto-refreshes every 4s · Click to pause"));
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
    pillSlot.replaceWith(pill);
    return pill;
  }

  const RESOURCE_TYPE_KO = {
    "policy-bundle": "정책 규칙 묶음",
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
    "network.waf-policy": "WAF 정책",
    "network.front-door-waf-policy": "WAF 정책",
    "nosql-database": "Azure Cosmos DB",
    "observability.dashboard-service": "Azure Managed Grafana",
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
    "resource-group": "리소스 그룹",
    "subscription": "Azure 구독",
    "network.interface": "네트워크 인터페이스",
    "network.subnet": "서브넷",
    "network.public-ip": "공용 IP 주소",
    "network.nat-gateway": "NAT 게이트웨이",
    "network.route-table": "라우팅 테이블",
    "network.bastion-host": "Bastion 호스트",
    "network.firewall-policy": "방화벽 정책",
    "network.private-dns-zone": "프라이빗 DNS 영역",
    "object-storage": "스토리지 계정",
    "secret-store": "키 자격 증명 모음 (Key Vault)",
    "postgresql-server": "PostgreSQL 서버",
    "disk": "관리 디스크",
    "managed-identity": "관리 ID",
    "authorization.role-assignment": "RBAC 역할 할당",
    "observability.log-workspace": "로그 분석 작업 영역",
    "observability.application-insights": "앱 성능 모니터링",
    "observability.data-collection-rule": "데이터 수집 규칙",
    "observability.action-group": "알림 작업 그룹",
    "microsoft.app/containerapps": "컨테이너 앱",
    "microsoft.app/jobs": "컨테이너 앱 작업",
    "microsoft.app/managedenvironments": "컨테이너 앱 환경",
    "microsoft.cognitiveservices/accounts": "AI 서비스",
    "microsoft.compute/virtualmachines": "가상 머신 (VM)",
    "microsoft.containerregistry/registries": "컨테이너 레지스트리 (ACR)",
    "microsoft.containerservice/managedclusters": "AKS 쿠버네티스 클러스터",
    "microsoft.dbforpostgresql/flexibleservers": "PostgreSQL 데이터베이스",
    "microsoft.eventhub/namespaces": "이벤트 허브",
    "microsoft.keyvault/vaults": "Key Vault (키 보관소)",
    "microsoft.network/virtualnetworks": "가상 네트워크 (VNet)",
    "microsoft.storage/storageaccounts": "스토리지 계정",
    "resource": "운영 리소스",
    "azure.resource": "운영 리소스",
  };

  const ACTION_KIND_KO = {
    "agent.event": "로그 신호 수신",
    "agent.anomaly": "평소와 다르다고 판단",
    "agent.drift": "변경 감지",
    "agent.prospective-lineage": "예상 결과를 미리 기록",
    "agent.action_run.planned": "조치 계획 작성",
    "agent.rollback": "되돌릴 방법 확인",
    "agent.action_run.awaiting_approval": "사람에게 승인 요청",
    "agent.action_run.recommended": "권장 조치로 안내",
    "agent.action_run.superseded": "이유가 사라져 조치 취소",
    "agent.context-index": "사례를 닫고 보관",
    "agent.handoff-escalation": "사람에게 알림",
    "agent.agent-health": "에이전트 상태 변화",
    "agent.state-snapshot": "전체 현황 저장",
    "agent.resilience-score": "복원력 점수 계산",
    "agent.chaos-experiment": "장애 시험 제안",
    "agent.capacity-forecast": "용량 부족 예측",
    "agent.verdict": "지난 판정 다시 확인",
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
    "promotion.approved": "자동화 실제 적용 승인",
    "promotion.recalled": "자동화 즉시 회수",
    "conversation.delivered": "운영 알림 메시지 전송",
  };

  const ACTOR_KO = {
    "fdai.measurement": "이상 감지 (Heimdall)",
    "fdai.core.hil_resume": "승인 중재 (Var)",
    "fdai.core.control_loop": "총괄 조정 (Odin)",
    "fdai.core.rca": "규칙 관리 (Mimir)",
    "fdai.scope-draft.v1": "관리 범위 초안",
    "fdai.policy": "정책 판정 (Forseti)",
    "fdai.forseti": "정책 판정 (Forseti)",
    "fdai.executor": "작업 실행 (Thor)",
    "fdai.inventory": "원천 수집 (Huginn)",
    "fdai.huginn": "원천 수집 (Huginn)",
    "fdai.ontology": "기억 저장 (Muninn)",
    "fdai.muninn": "기억 저장 (Muninn)",
    "fdai.audit": "운영 이력 (Saga)",
    "fdai.saga": "운영 이력 (Saga)",
    "fdai.operator": "운영자 서비스",
    "fdai.pantheon.odin": "총괄 조정 (Odin)",
    "fdai.pantheon.thor": "작업 실행 (Thor)",
    "fdai.pantheon.forseti": "정책 판정 (Forseti)",
    "fdai.pantheon.huginn": "원천 수집 (Huginn)",
    "fdai.pantheon.heimdall": "이상 감지 (Heimdall)",
    "fdai.pantheon.var": "승인 중재 (Var)",
    "fdai.pantheon.vidar": "복구 검증 (Vidar)",
    "fdai.pantheon.bragi": "대화 서술 (Bragi)",
    "fdai.pantheon.saga": "운영 이력 (Saga)",
    "fdai.pantheon.mimir": "규칙 관리 (Mimir)",
    "fdai.pantheon.norns": "회고 학습 (Norns)",
    "fdai.pantheon.muninn": "기억 저장 (Muninn)",
    "fdai.pantheon.njord": "비용 자문 (Njord)",
    "fdai.pantheon.freyr": "용량 예측 (Freyr)",
    "fdai.pantheon.loki": "카오스 검증 (Loki)",
    "fdai.delivery.azure_inventory_observer": "원천 수집 (Huginn)",
    "fdai.delivery.azure_log_observer": "이상 감지 (Heimdall)",
    "fdai.delivery.rule_evaluator": "규칙 관리 (Mimir)",
    "fdai.delivery.ontology_projection": "기억 저장 (Muninn)",
    "fdai.delivery.observation_campaign": "이상 감지 (Heimdall)",
    "policy bundle": "정책 번들",
    "policy-bundle": "정책 번들",
    "policy_bundle": "정책 번들",
  };

  const MODE_STATE_KO = {
    "shadow": "관찰 전용 (Shadow)",
    "enforce": "승인 후 적용 (Enforce)",
    "dry_run": "사전 검증 (Dry-run)",
    "advisory": "권장 모드",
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
    "failed": "점검 실패",
    "violated": "위반 탐지",
    "satisfied": "충족",
    "compliant": "준수",
    "unverified": "확인 필요",
    "not_applicable": "해당 없음",
    "mitigated": "완화 적용",
    "unknown": "미측정",
  };

  function extractResourceTypeFromScopeRef(raw) {
    const cleaned = String(raw || "").trim().replace(/^resource:/i, "");
    const low = cleaned.toLowerCase();
    const isRef = low.startsWith("scope-")
      || low.includes("/providers/")
      || low.includes("/resource-group/")
      || low.includes("/resourcegroups/")
      || low.startsWith("/subscriptions/")
      || low.includes("/subscription/");
    if (!isRef) return "";
    if (low.includes("/virtualmachinescalesets/")) return "compute.vm-scale-set";
    if (low.includes("/virtualmachines/") && low.includes("/extensions/")) return "compute.vm-extension";
    if (low.includes("/virtualmachines/")) return "compute.vm";
    if (low.includes("/managedclusters/")) return "kubernetes-cluster";
    if (low.includes("/registries/") && low.includes("containerregistry")) return "container.registry";
    if (low.includes("/networksecuritygroups/")) return "network.network-security-group";
    if (low.includes("/networkinterfaces/")) return "network.interface";
    if (low.includes("/virtualnetworks/") && low.includes("/subnets/")) return "network.subnet";
    if (low.includes("/virtualnetworks/")) return "network.vnet";
    if (low.includes("/publicipaddresses/")) return "network.public-ip";
    if (low.includes("/privateendpoints/")) return "network.private-endpoint";
    if (low.includes("/privatednszones/")) return "network.private-dns-zone";
    if (low.includes("/loadbalancers/")) return "network.load-balancer";
    if (low.includes("/natgateways/")) return "network.nat-gateway";
    if (low.includes("/routetables/")) return "network.route-table";
    if (low.includes("/bastionhosts/")) return "network.bastion-host";
    if (low.includes("webapplicationfirewallpolicies/")) return "network.waf-policy";
    if (low.includes("/applicationgateways/")) return "network.application-gateway";
    if (low.includes("/azurefirewalls/")) return "network.firewall";
    if (low.includes("/firewallpolicies/")) return "network.firewall-policy";
    if (low.includes("/vaults/")) return "secret-store";
    if (low.includes("/storageaccounts/")) return "object-storage";
    if (low.includes("/flexibleservers/")) return "postgresql-server";
    if (low.includes("/disks/")) return "disk";
    if (low.includes("/containerapps/")) return "compute.container-app";
    if (low.includes("/jobs/")) return "compute.container-app-job";
    if (low.includes("/workspaces/") && low.includes("operationalinsights")) return "observability.log-workspace";
    if (low.includes("/components/") && low.includes("microsoft.insights")) return "observability.application-insights";
    if (low.includes("/datacollectionrules/")) return "observability.data-collection-rule";
    if (low.includes("/actiongroups/")) return "observability.action-group";
    if (low.includes("/userassignedidentities/")) return "managed-identity";
    if (low.includes("/roleassignments/")) return "authorization.role-assignment";
    if (!low.includes("/providers/") && (low.includes("/resource-group/") || low.includes("/resourcegroups/"))) {
      return "resource-group";
    }
    if (!low.includes("/providers/") && !low.includes("/resource-group/") && !low.includes("/resourcegroups/")
      && (low.includes("/subscription/") || low.startsWith("/subscriptions/"))) {
      return "subscription";
    }
    return "resource";
  }

  function humanizeResourceType(raw) {
    const s = String(raw || "").trim();
    if (!s) return "관측 대상";
    const product = window.fdaiProducts?.label(s);
    if (product) return product;
    const inferredFromRef = extractResourceTypeFromScopeRef(s);
    const inferredName = inferredFromRef && (window.fdaiResourceKindName?.(inferredFromRef, "ko") || RESOURCE_TYPE_KO[inferredFromRef]);
    if (inferredName) return inferredName;
    const key = s.replace(/^resource:/i, "").toLowerCase();
    if (key === "policies/**/*.rego" || key.endsWith(".rego")) return "전체 정책 규칙 (OPA Rego)";
    const known = window.fdaiResourceKindName?.(key, "ko");
    if (known) return known;
    if (RESOURCE_TYPE_KO[key]) return RESOURCE_TYPE_KO[key];
    for (const [k, label] of Object.entries(RESOURCE_TYPE_KO)) {
      if (key.endsWith("." + k) || key.includes(k)) return label;
    }
    if (/^microsoft\.[\w.]+\//i.test(s)) return "기타 Azure 리소스";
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
    if (key.startsWith("action.") || key.startsWith("agent.action_run.")) return "운영 조치 처리";
    if (key.startsWith("agent.")) return "에이전트 기록";
    return s;
  }

  /** Text for a person's account: the email, or the start of an ID that has no known name.
   *  Empty when `raw` is not a person's account. */
  function humanizeAccount(raw) {
    const s = String(raw || "").trim();
    if (/^[^\s/:@]+@[^\s/:@]+\.[^\s/:@]+$/.test(s)) return s;
    if (!/^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i.test(s)) return "";
    return isEnglishLocale() ? `Account without a known name (${s.slice(0, 8)}…)` : `이름을 모르는 계정 (${s.slice(0, 8)}…)`;
  }

  function humanizeActor(raw) {
    const s = String(raw || "").trim();
    if (!s) return "FDAI 시스템";
    const account = humanizeAccount(s);
    if (account) return account;
    const key = s.toLowerCase();
    if (ACTOR_KO[key]) return ACTOR_KO[key];
    const tokens = key.split(/[^a-z0-9]+/).filter(Boolean);
    const hasTok = (tok) => tokens.includes(tok);
    if (hasTok("odin") || key.includes("control_loop")) return "총괄 조정 (Odin)";
    if (hasTok("thor") || hasTok("executor")) return "작업 실행 (Thor)";
    if (hasTok("forseti") || hasTok("policy")) return "정책 판정 (Forseti)";
    if (
      hasTok("huginn")
      || key.includes("azure_inventory_observer")
      || key.includes("inventory_observer")
      || key.includes("inventory_delta")
      || key.includes("event_collector")
      || hasTok("inventory")
    ) return "원천 수집 (Huginn)";
    if (
      hasTok("heimdall")
      || key.includes("observation_campaign")
      || key.includes("azure_log_observer")
      || hasTok("measurement")
      || hasTok("observation")
    ) return "이상 감지 (Heimdall)";
    if (hasTok("var") || hasTok("hil") || key.includes("hil_resume") || key.includes("risk_gate")) return "승인 중재 (Var)";
    if (hasTok("vidar") || key.includes("effect_verif")) return "복구 검증 (Vidar)";
    if (hasTok("bragi") || hasTok("narrator") || hasTok("handover")) return "대화 서술 (Bragi)";
    if (hasTok("saga") || hasTok("audit") || hasTok("auditor")) return "운영 이력 (Saga)";
    if (hasTok("mimir") || hasTok("rca") || key.includes("rule_evaluator")) return "규칙 관리 (Mimir)";
    if (hasTok("norns") || hasTok("learner")) return "회고 학습 (Norns)";
    if (hasTok("muninn") || hasTok("ontology") || key.includes("ontology_projection")) return "기억 저장 (Muninn)";
    if (hasTok("njord") || hasTok("finops")) return "비용 자문 (Njord)";
    if (hasTok("freyr") || hasTok("capacity") || hasTok("forecast")) return "용량 예측 (Freyr)";
    if (hasTok("loki") || hasTok("chaos")) return "카오스 검증 (Loki)";
    if (key.includes("console-operator") || key.includes("console-v1-operator")) return "운영자 (Console)";
    return s;
  }

  function humanizeMode(raw) {
    const s = String(raw || "").trim().replace(/^PowerState\//i, "");
    if (!s) return "미측정";
    const key = s.toLowerCase();
    if (MODE_STATE_KO[key]) return MODE_STATE_KO[key];
    const extraState = {
      available: "정상 가용",
      degraded: "성능 저하",
      unavailable: "사용 불가",
      healthy: "정상",
      unhealthy: "비정상",
      unknown: "미확인",
    };
    return extraState[key] || s;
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
    // A target without a Korean name is an internal key, so it stays in the reference rows only.
    const title = rawTarget && targetKo !== "관측 대상" && /[가-힣]/.test(targetKo)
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
    "remediate.tag-add": "태그 추가",
    "remediate.tag-update": "리소스 태그 보정",
    "remediate.scale-out": "노드 풀 확장",
    "remediate.restart": "워크로드 재시작",
    "remediate.revoke-access": "임시 접근 권한 회수",
    "remediate.restrict-network": "네트워크 접근 제한",
    "remediate.restrict-network-access": "네트워크 접근 제한",
    "remediate.enable-diagnostic-settings": "진단 로그 켜기",
    "remediate.enable-backup-protection": "백업 보호 켜기",
    "remediate.right-size-role": "과도한 역할 권한 줄이기",
    "remediate.enable-zone-redundancy": "가용성 영역 이중화 켜기",
    "remediate.enable-rbac": "역할 기반 접근 켜기",
    "remediate.enable-encryption": "암호화 켜기",
    "remediate.set-tls-policy": "HTTPS와 TLS 보안 연결만 허용",
    "remediate.rotate-secret": "비밀 값 교체",
    "remediate.enable-tde": "데이터베이스 암호화 켜기",
    "remediate.enable-purge-protection": "영구 삭제 방지 켜기",
    "remediate.disable-public-access": "공개 접근 끄기",
    "remediate.apply-patch": "보안 패치 적용",
    "remediate.upgrade-package": "패키지 버전 업그레이드",
    "ops.restart-service": "서비스 재시작",
    "ops.apply-patch": "보안 패치 적용",
    "ops.upgrade-version": "고정 버전 업그레이드",
    "ops.isolate-workload": "워크로드 네트워크 격리",
    "ops.scale-out": "처리 용량 늘리기",
    "tool.run-chaos-experiment": "장애 대응 실험 실행",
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
    if (key.includes("purge-protection")) return "Key Vault 영구 삭제 보호 기준";
    if (key.includes("diagnostic-settings") || key.includes("diagnostic_settings")) return "진단 로그·관측 설정 필수 기준";
    if (key.includes("high-availability") || key.includes("high_availability")) return "데이터베이스 고가용성 구성 기준";
    if (key.includes("managed-identity") || key.includes("managed_identity")) return "관리 ID 할당 필수 기준";
    if (key.includes("network-policy") || key.includes("network_policy")) return "클러스터 네트워크 정책 기준";
    if (key.includes("soft-delete") || key.includes("soft_delete")) return "소프트 삭제 보호 기준";
    if (/(^|[^a-z])tags?([^a-z]|$)/.test(key)) return "리소스 태그 정책 기준";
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
    if (/^\d+$/.test(min) && /^\*\/(\d+)$/.test(hour) && dom === "*" && mon === "*" && dow === "*") {
      const hStep = RegExp.$1;
      if (en) return min === "0" ? `Every ${hStep}h (:00)` : `Every ${hStep}h (:${String(min).padStart(2, "0")})`;
      return min === "0" ? `매 ${hStep}시간마다 (정각)` : `매 ${hStep}시간마다 (${min}분)`;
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
    const known = window.fdaiSubscriptionName?.(s);
    if (known) return known;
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
      if (window.fdaiV1I18n && typeof window.fdaiV1I18n.apply === "function") {
        window.fdaiV1I18n.apply(p.lang);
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
  window.fdaiV1Prefs = {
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
      ConfigurationBaseline: "기준 설정",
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
      "blast-radius-gated-service-restart": "영향 범위를 확인한 서비스 재시작",
      "change-risk-gated-scale-in": "변경 위험을 확인한 규모 축소",
      "alert-routing-change": "알림 받는 곳 변경",
      "alert-evaluation-change": "알림 평가 기준 변경",
      "architecture-review": "아키텍처 검토",
      "chaos-detection-validation": "장애 실험으로 탐지 확인",
      "inventory-snapshot": "인벤토리 스냅샷 수집",
      "cost-governance-analytics": "비용 거버넌스 분석",
      "configuration-remediation": "설정 이탈 시정",
      "certificate-rotation": "인증서 교체",
      "rollback-rehearsal": "롤백 사전 리허설",
      "deployment-release-request": "배포 요청",
      "dr-failover-drill": "재해 복구 전환 훈련",
      "operational-planning": "운영 계획",
      "planned-vm-start-change": "가상 머신 시작 예약",
      "predictive-scale": "예측 확장",
      "scheduled-error-triage": "정기 오류 분류",
      "scheduled-gpu-python-task": "정기 GPU Python 작업",
      "security-kpi-followup": "보안 지표 후속 조치",
      "sre4sre-self-debug": "FDAI 자체 점검",
      "alert-notification-window-change": "알림 보내는 시간 변경",
      "cost-rightsizing-review": "비용 적정화 검토",
      "configuration-baseline-reconcile": "기준과 달라진 설정 정합화",
      "incident-escalation-triage": "장애 에스컬레이션 분류",
      "inventory-reconciliation": "인벤토리 정합성 대사",
      "key-rotation-approval": "비밀 키 회전 승인 절차",
      "network-policy-hardening": "네트워크 보안 정책 강화",
      "pod-oom-recovery": "파드 메모리 초과 복구",
      "rollback-verification": "롤백 효과 독립 검증",
      "security-patch-triage": "보안 패치 우선순위 분류",
      "cve-feed-sync": "CVE 피드 실시간 동기화 (MSRC · KEV)",
      "tag-compliance-remediation": "필수 태그 기준 준수 보완",
      "blast-radius-gated-service-change": "영향 범위를 확인한 서비스 변경",
      "draft-pg-pool-advisory": "PostgreSQL 연결 풀 증설 초안",
      "aks-nodepool-autoscale": "AKS 노드 풀 예측 확장",
      "kv-firewall-temp-revoke": "Key Vault 임시 예외 회수",
    };
    return map[key] || s.replace(/[-_]+/g, " ");
  }

  /* A rule records which of its signs it saw as `name=true`. Readers need only the signs that were seen. */
  const SEEN_SIGNS = [
    [/^(?:토큰급증|token spike|token_spike)=true$/, "토큰 급증", "token spike"],
    [/^(?:요청급증|request spike|req_spike)=true$/, "요청 급증", "request spike"],
    [/^(?:새IP|new IP|new_ip)=true$/, "처음 보는 IP", "new IP"],
    [/^(?:새호출자|new caller|new_caller)=true$/, "처음 보는 호출자", "new caller"],
    [/^(?:비허용(?:호출자)?|not allowed|caller not allowed)=true$/, "허용하지 않은 호출자", "caller not allowed"],
    [/^MI=true$/, "관리 ID", "managed identity"],
    [/^(?:직전역할할당|role assigned just before)=true$/, "직전에 역할 할당", "role assigned just before"],
    [/^(?:Stopped앱|app was stopped)=true$/, "중지된 앱", "app was stopped"],
    [/^(?:심야00~06KST|night 00-06 KST)=true$/, "심야 0~6시", "night 00-06 KST"],
    [/^(?:특권역할|privileged role)=true$/, "강한 권한의 역할", "privileged role"],
    [/^(?:허용호출자|allowed caller)=false$/, "허용하지 않은 호출자", "caller not allowed"],
    [/^(?:주간KST|daytime KST)=false$/, "근무 시간 밖", "outside working hours"],
    [/^(?:구독승인|subscription approved)=false$/, "승인되지 않은 구독", "subscription not approved"],
    [/^(?:리전승인|region approved)=false$/, "승인되지 않은 리전", "region not approved"],
    [/^(?:VNet강제해제|VNet routing turned off)=true$/, "VNet 경로 해제", "VNet routing turned off"],
  ];
  function seenSigns(text) {
    const en = !/[가-힣]/.test(text);
    return String(text).replace(/\s*\(((?:[^()]|\([^()]*\))*=(?:true|false)(?:[^()]|\([^()]*\))*)\)/g, (whole, inner) => {
      const kept = [];
      for (const part of inner.split(/,\s*/)) {
        const sign = SEEN_SIGNS.find(([form]) => form.test(part));
        const failed = part.match(/^401\/429=(\d+)\/(\d+)$/);
        const count = part.match(/^(?:10분내(?:호출|반복)?|(?:calls |repeats )?in 10 minutes)=(\d+)회?$/);
        if (sign) kept.push(sign[en ? 2 : 1]);
        else if (failed) {
          if (failed[1] !== "0") kept.push(en ? `${failed[1]} sign-in errors (401)` : `인증 오류 ${failed[1]}건`);
          if (failed[2] !== "0") kept.push(en ? `${failed[2]} rate limit errors (429)` : `사용량 한도 초과 ${failed[2]}건`);
        } else if (count) kept.push(en ? `${count[1]} in 10 minutes` : `10분 안에 ${count[1]}회`);
        else if (!/=(?:true|false)$|^(?:가중점수|weighted score)=/.test(part)) kept.push(part);
      }
      return kept.length ? ` (${kept.join(", ")})` : "";
    });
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
    // An identifier such as HIL-INC-1a2b has to stay as it is stored.
    [/\bHIL\b(?!-[0-9A-Za-z])/g, "담당자 승인"],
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

