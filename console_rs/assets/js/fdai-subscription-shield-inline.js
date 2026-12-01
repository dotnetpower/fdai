/* FDAI Console — Subscription-Wide Security Guard & Choke Point Inline Widget
 * Integrates subscription-wide multi-hop attack-path alerts and minimal Choke Point
 * recommendations into existing Operations (vulnerability-risk / hil-queue)
 * and Governance (rules / blast-radius) panels without adding any 9th top-level rail menu.
 *
 * UI Invariants:
 * - Quiet neutral 1px card borders only (zero colored left/top accent borders or rails).
 * - Localized semantic dots/badges (tone-sec / tone-human / tone-live).
 * - >= 12px typography, Light & Dark CSS variables, zero native title attributes.
 * - Honest `not-measured` fidelity (never fabricates `0` when uncollected/offline).
 * - Strict Shadow Mode & HIL Approval disclosure (zero autonomous mutation).
 */
(function () {
  "use strict";

  const TARGET_PANELS = new Set([
    "vulnerability-risk",
    "hil-queue",
    "rules",
    "blast-radius",
  ]);

  const st = {
    catalog: null,
    overview: null,
    chokePoints: null,
    alerts: null,
    inFlight: new Map(),
    loaded: false,
    catalogExpanded: false,
  };

  const esc = (s) =>
    String(s ?? "").replace(/[&<>"']/g, (c) => ({
      "&": "&amp;",
      "<": "&lt;",
      ">": "&gt;",
      '"': "&quot;",
      "'": "&#39;",
    }[c]));

  function severityTone(sev) {
    const s = String(sev || "").toLowerCase();
    if (s === "critical" || s === "high") return "tone-sec";
    if (s === "medium") return "tone-human";
    return "tone-live";
  }

  function severityLabelKo(sev) {
    const s = String(sev || "").toLowerCase();
    if (s === "critical") return "치명 (P0)";
    if (s === "high") return "높음 (P1)";
    if (s === "medium") return "보통 (P2)";
    return "낮음";
  }

  function gradeBadge(grade) {
    const g = String(grade || "NOT_MEASURED").toUpperCase();
    if (g === "ACTIVE_THREAT") return { tone: "tone-sec", label: "능동 위협 감지" };
    if (g === "CRITICAL_EXPOSURE") return { tone: "tone-sec", label: "치명 노출" };
    if (g === "ELEVATED_RISK") return { tone: "tone-human", label: "주의 필요" };
    if (g === "HARDENED" || g === "IRONCLAD") return { tone: "tone-live", label: g === "IRONCLAD" ? "보안 기준 충족" : "강화됨" };
    if (g === "ABSTAINED") return { tone: "tone-human", label: "증적 신선도 기권" };
    return { tone: "tone-human", label: "미측정 (not-measured)" };
  }

  async function fetchJson(url, slotKey) {
    const prev = st.inFlight.get(slotKey);
    if (prev) {
      try { prev.abort(); } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("fdai-subscription-shield-inline", _e); }
    }
    const ctrl = new AbortController();
    st.inFlight.set(slotKey, ctrl);
    try {
      const res = await fetch(url, {
        method: "GET",
        headers: { Accept: "application/json" },
        signal: ctrl.signal,
      });
      if (res.status === 429 || res.status === 503) {
        const retryHdr = Number(res.headers.get("Retry-After") || "0");
        const backoffMs = Number.isFinite(retryHdr) && retryHdr > 0 ? retryHdr * 1000 : 15000;
        return { measurement_status: "not-measured", error: `HTTP ${res.status}`, backoffMs };
      }
      if (!res.ok) return { measurement_status: "not-measured", error: `HTTP ${res.status}` };
      return await res.json();
    } catch (err) {
      if (err && err.name === "AbortError") return null;
      return { measurement_status: "not-measured", error: "network_unavailable" };
    } finally {
      if (st.inFlight.get(slotKey) === ctrl) st.inFlight.delete(slotKey);
    }
  }

  function ensureStyles() {
    if (document.getElementById("fdaiSubShieldInlineStyles")) return;
    const style = document.createElement("style");
    style.id = "fdaiSubShieldInlineStyles";
    style.textContent = `
      .fdai-shield-card {
        display: grid;
        gap: 12px;
        margin-top: 14px;
        padding: 16px;
        border: 1px solid var(--cs-hairline);
        border-radius: var(--cs-radius);
        background: var(--cs-card);
        color: var(--cs-text);
        font-size: 13px;
        min-width: 0;
      }
      .fdai-shield-head {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        justify-content: space-between;
        gap: 10px;
      }
      .fdai-shield-title-wrap {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 8px;
      }
      .fdai-shield-title {
        margin: 0;
        font-size: 14px;
        font-weight: 700;
        color: var(--cs-text);
      }
      .fdai-shield-sub {
        margin: 0;
        font-size: 12.5px;
        color: var(--cs-text-soft);
        line-height: 1.5;
      }
      .fdai-shield-grid {
        display: grid;
        grid-template-columns: repeat(auto-fit, minmax(260px, 1fr));
        gap: 10px;
        min-width: 0;
      }
      .fdai-choke-point-card {
        display: grid;
        gap: 6px;
        padding: 12px;
        border: 1px solid var(--cs-hairline);
        border-radius: var(--cs-radius-sm);
        background: var(--cs-bg);
        min-width: 0;
      }
      .fdai-shield-row {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        justify-content: space-between;
        gap: 8px;
      }
      .fdai-shield-code {
        font-family: var(--cs-mono, ui-monospace, monospace);
        font-size: 12px;
        color: var(--cs-text-soft);
      }
      .fdai-shield-list {
        display: grid;
        gap: 8px;
      }
      .fdai-shield-catalog {
        display: grid;
        grid-template-columns: repeat(auto-fill, minmax(240px, 1fr));
        gap: 8px;
        padding-top: 8px;
        border-top: 1px solid var(--cs-hairline-soft);
      }
      .fdai-shield-sig {
        display: grid;
        gap: 4px;
        padding: 10px;
        border: 1px solid var(--cs-hairline-soft);
        border-radius: var(--cs-radius-sm);
        background: var(--cs-bg);
        font-size: 12px;
      }
    `;
    document.head.appendChild(style);
  }

  function renderCardHtml() {
    const ovData = st.overview?.data || st.overview || {};
    const cpData = st.chokePoints?.data || st.chokePoints || {};
    const alData = st.alerts?.data || st.alerts || {};
    const sigs = st.catalog?.catalog?.signatures || [];

    const measured = ovData.measurement_status === "measured";
    const subs = Array.isArray(ovData.subscriptions) ? ovData.subscriptions : [];
    const cps = Array.isArray(cpData.choke_points) ? cpData.choke_points : [];
    const alerts = Array.isArray(alData.alerts) ? alData.alerts : [];

    const worstGrade = subs.some((s) => s.posture_grade === "ACTIVE_THREAT")
      ? "ACTIVE_THREAT"
      : subs.some((s) => s.posture_grade === "CRITICAL_EXPOSURE")
        ? "CRITICAL_EXPOSURE"
        : subs.length > 0
          ? subs[0].posture_grade
          : "NOT_MEASURED";
    const gb = gradeBadge(measured ? worstGrade : "NOT_MEASURED");

    let bodyHtml = "";
    if (!measured) {
      bodyHtml = `
        <div class="fdai-choke-point-card" role="status">
          <div class="fdai-shield-row">
            <strong>구독 전역 공격경로 방어 상태: 미측정 (not-measured)</strong>
            <span class="cs-badge tone-human"><span class="cs-dot"></span>수집 대기</span>
          </div>
          <p class="fdai-shield-sub">
            아직 구독 인벤토리(Resource Graph · RBAC · NSG · Activity Log) 보안 스냅샷이 동기화되지 않았습니다.
            미수집 상태에서 안전(0건)으로 추정하지 않으며, 첫 스냅샷 유입 시 14대 공격경로(AP-01~AP-14)와 최소 차단점(Choke Point)을 즉시 추론해 경고합니다.
          </p>
        </div>
      `;
    } else {
      const cpCards = cps.slice(0, 4).map((entry) => {
        const cp = entry.choke_point || entry;
        const tone = (cp.critical_paths_severed || 0) > 0 ? "tone-sec" : "tone-human";
        return `
          <article class="fdai-choke-point-card">
            <div class="fdai-shield-row">
              <strong>${esc(cp.resource_name || cp.node_id)}</strong>
              <span class="cs-badge ${tone}"><span class="cs-dot"></span>경로 ${esc(cp.paths_severed)}건 차단</span>
            </div>
            <p class="fdai-shield-sub">${esc(cp.rationale_ko || cp.rationale_en)}</p>
            <div class="fdai-shield-row">
              <span class="fdai-shield-code">${esc(cp.recommended_action_type)}</span>
              <span class="cs-badge tone-human"><span class="cs-dot"></span>HIL 승인 필요</span>
            </div>
          </article>
        `;
      }).join("");

      const alertRows = alerts.slice(0, 5).map((entry) => {
        const a = entry.alert || entry;
        return `
          <article class="fdai-choke-point-card">
            <div class="fdai-shield-row">
              <strong>${esc(a.title_ko || a.title_en)}</strong>
              <span class="cs-badge ${severityTone(a.severity)}"><span class="cs-dot"></span>${esc(severityLabelKo(a.severity))}</span>
            </div>
            <p class="fdai-shield-sub">${esc(a.body_ko || a.body_en)}</p>
          </article>
        `;
      }).join("");

      bodyHtml = `
        <div class="fdai-shield-grid">
          ${cpCards || '<div class="fdai-choke-point-card"><span>탐지된 Choke Point가 없습니다 (IRONCLAD).</span></div>'}
        </div>
        ${alertRows ? `<div class="fdai-shield-list">${alertRows}</div>` : ""}
      `;
    }

    const catalogHtml = st.catalogExpanded
      ? `<div class="fdai-shield-catalog">
          ${sigs.map((s) => `
            <div class="fdai-shield-sig">
              <div class="fdai-shield-row">
                <strong>${esc(s.id)}</strong>
                <span class="cs-badge ${severityTone(s.severity)}"><span class="cs-dot"></span>${esc(severityLabelKo(s.severity))}</span>
              </div>
              <div>${esc(s.title_ko || s.title_en)}</div>
              <div class="fdai-shield-code">${esc(s.recommended_action_type)}</div>
            </div>
          `).join("")}
        </div>`
      : "";

    return `
      <div class="fdai-shield-head">
        <div class="fdai-shield-title-wrap">
          <h3 class="fdai-shield-title">구독 보안 가드 · 공격 경로 및 핵심 차단점</h3>
          <span class="cs-badge ${gb.tone}"><span class="cs-dot"></span>${esc(gb.label)}</span>
          <span class="cs-badge tone-live"><span class="cs-dot"></span>Shadow 모드 · 담당자 승인 필수</span>
        </div>
        <div class="fdai-shield-title-wrap">
          <button type="button" class="cs-btn cs-btn-sm" data-shield-action="toggle-catalog" aria-expanded="${st.catalogExpanded ? "true" : "false"}">
            탐지 시그니처 ${esc(sigs.length || 14)}종 ${st.catalogExpanded ? "접기" : "보기"}
          </button>
          <button type="button" class="cs-btn cs-btn-sm" data-shield-action="refresh">새로고침</button>
        </div>
      </div>
      <p class="fdai-shield-sub">
        구독 내 모든 Azure 리소스(VM · AKS · Storage · Key Vault · DB · VNet/NSG · MI/RBAC · AI)의 다중-홉 침투 경로와 시간축 능동 위협을 추론해 최소 차단점과 승인 기반 조치안을 안내합니다.
      </p>
      ${bodyHtml}
      ${catalogHtml}
    `;
  }

  function mountIntoVisiblePanels() {
    ensureStyles();
    const panels = document.querySelectorAll(".panel-view[data-panel-id]");
    panels.forEach((panel) => {
      const pid = panel.getAttribute("data-panel-id") || "";
      if (!TARGET_PANELS.has(pid)) return;
      let host = panel.querySelector(".fdai-shield-card[data-fdai-subscription-shield]");
      if (!host) {
        host = document.createElement("section");
        host.className = "fdai-shield-card";
        host.setAttribute("data-fdai-subscription-shield", pid);
        host.setAttribute("aria-label", "구독 보안 가드 공격 경로 및 핵심 차단점");
        panel.appendChild(host);
      }
      host.innerHTML = renderCardHtml();
    });
  }

  async function refreshAll() {
    const [cat, ov, cp, al] = await Promise.all([
      st.catalog ? Promise.resolve(st.catalog) : fetchJson("/api/v4/subscription-shield/catalog", "cat"),
      fetchJson("/api/v4/subscription-shield/overview", "ov"),
      fetchJson("/api/v4/subscription-shield/choke-points", "cp"),
      fetchJson("/api/v4/subscription-shield/inbox-alerts", "al"),
    ]);
    if (cat) st.catalog = cat;
    if (ov) st.overview = ov;
    if (cp) st.chokePoints = cp;
    if (al) st.alerts = al;
    st.loaded = true;
    mountIntoVisiblePanels();
  }

  document.addEventListener("click", (ev) => {
    const btn = ev.target && ev.target.closest && ev.target.closest("[data-shield-action]");
    if (!btn) return;
    const action = btn.getAttribute("data-shield-action");
    if (action === "toggle-catalog") {
      st.catalogExpanded = !st.catalogExpanded;
      mountIntoVisiblePanels();
    } else if (action === "refresh") {
      refreshAll();
    }
  });

  function activeTargetPanelVisible() {
    const panels = document.querySelectorAll(".panel-view[data-panel-id]");
    for (let i = 0; i < panels.length; i += 1) {
      const p = panels[i];
      const pid = p.getAttribute("data-panel-id") || "";
      if (!TARGET_PANELS.has(pid)) continue;
      if (p.classList.contains("is-active") || (!p.hidden && window.getComputedStyle(p).display !== "none")) {
        return true;
      }
    }
    return false;
  }

  function ensureLoadedWhenVisible() {
    if (!activeTargetPanelVisible()) return;
    mountIntoVisiblePanels();
    if (!st.loaded) {
      refreshAll();
    }
  }

  function init() {
    const hasTarget = Array.from(document.querySelectorAll(".panel-view[data-panel-id]"))
      .some((el) => TARGET_PANELS.has(el.getAttribute("data-panel-id") || ""));
    if (!hasTarget) return;
    ensureLoadedWhenVisible();
    window.addEventListener("popstate", () => window.setTimeout(ensureLoadedWhenVisible, 60));
    window.addEventListener("fdai:panel-change", ensureLoadedWhenVisible);
    document.addEventListener("click", (ev) => {
      if (ev.target && ev.target.closest && ev.target.closest("[data-panel-link], .sub-nav-item, .explorer-item")) {
        window.setTimeout(ensureLoadedWhenVisible, 80);
      }
    });
  }

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", init, { once: true });
  } else {
    init();
  }
})();
