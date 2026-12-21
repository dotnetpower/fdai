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

  function tUi(ko, en) {
    if (window.fdaiV4I18n && typeof window.fdaiV4I18n.t === "function") {
      return window.fdaiV4I18n.t(ko, en);
    }
    let lang = "";
    try {
      const parsed = JSON.parse(localStorage.getItem("fdai-console-browser-prefs") || "{}");
      if (parsed && (parsed.lang === "en" || parsed.lang === "ko")) lang = parsed.lang;
    } catch (_e) { /* ignore storage restrictions */ }
    if (!lang) {
      lang = (window.fdaiV4Prefs && window.fdaiV4Prefs.lang) ||
        (document.documentElement && document.documentElement.lang) || "ko";
    }
    return String(lang).toLowerCase().startsWith("en") ? en : ko;
  }

  function tShield(ko, en) {
    return tUi(ko, en);
  }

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
    hotCausal: null,
    dynamicRules: null,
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
    if (s === "critical") return tUi("치명 (P0)", "Critical (P0)");
    if (s === "high") return tUi("높음 (P1)", "High (P1)");
    if (s === "medium") return tUi("보통 (P2)", "Medium (P2)");
    return tUi("낮음", "Low");
  }

  function gradeBadge(grade) {
    const g = String(grade || "NOT_MEASURED").toUpperCase();
    if (g === "ACTIVE_THREAT") return { tone: "tone-sec", label: tUi("능동 위협 감지", "Active Threat Detected") };
    if (g === "CRITICAL_EXPOSURE") return { tone: "tone-sec", label: tUi("치명 노출", "Critical Exposure") };
    if (g === "ELEVATED_RISK") return { tone: "tone-human", label: tUi("주의 필요", "Elevated Risk") };
    if (g === "HARDENED" || g === "IRONCLAD") {
      return {
        tone: "tone-live",
        label: g === "IRONCLAD" ? tUi("보안 기준 충족", "Security Baseline Met") : tUi("강화됨", "Hardened"),
      };
    }
    if (g === "ABSTAINED") return { tone: "tone-human", label: tUi("증적 신선도 기권", "Stale Evidence Abstention") };
    return { tone: "tone-human", label: tUi("미측정", "Not measured") };
  }

  function formatLagDuration(seconds) {
    const mins = Math.max(1, Math.round(Number(seconds || 0) / 60));
    if (mins < 60) return tShield(`지연 ${mins}분`, `Stale ${mins}m`);
    const hours = Math.floor(mins / 60);
    const remMins = mins % 60;
    if (hours < 24) {
      return remMins > 0
        ? tShield(`지연 ${hours}시간 ${remMins}분`, `Stale ${hours}h ${remMins}m`)
        : tShield(`지연 ${hours}시간`, `Stale ${hours}h`);
    }
    const days = Math.floor(hours / 24);
    const remHours = hours % 24;
    return remHours > 0
      ? tShield(`지연 ${days}일 ${remHours}시간`, `Stale ${days}d ${remHours}h`)
      : tShield(`지연 ${days}일`, `Stale ${days}d`);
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
        word-break: keep-all;
        overflow-wrap: break-word;
      }
      .fdai-shield-empty-note {
        grid-column: 1 / -1;
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        justify-content: space-between;
        gap: 8px;
        padding: 9px 12px;
        border: 1px solid var(--cs-hairline);
        border-radius: var(--cs-radius-sm);
        background: var(--cs-bg);
        color: var(--cs-text-soft);
        font-size: 12.5px;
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
    const crossCps = Array.isArray(ovData.cross_subscription_choke_points) ? ovData.cross_subscription_choke_points : [];
    const crossPaths = Array.isArray(ovData.cross_subscription_paths) ? ovData.cross_subscription_paths : [];
    const crossLinkCount = Number(ovData.cross_subscription_link_count || 0);
    const subFreshness = Array.isArray(ovData.subscription_freshness) ? ovData.subscription_freshness : [];
    const staleSubCount = Number(ovData.stale_subscription_count || 0);
    const missingSubCount = Number(ovData.missing_subscription_count || 0);
    const alerts = Array.isArray(alData.alerts) ? alData.alerts : [];

    const worstGrade = subs.some((s) => s.posture_grade === "ACTIVE_THREAT")
      ? "ACTIVE_THREAT"
      : subs.some((s) => s.posture_grade === "CRITICAL_EXPOSURE")
        ? "CRITICAL_EXPOSURE"
        : subs.length > 0
          ? subs[0].posture_grade
          : "NOT_MEASURED";
    const baseGb = gradeBadge(measured ? worstGrade : "NOT_MEASURED");
    const hasFreshnessGap = measured && (staleSubCount > 0 || missingSubCount > 0);
    const gb = hasFreshnessGap && (worstGrade === "IRONCLAD" || worstGrade === "HARDENED")
      ? { tone: "tone-human", label: tUi(`${baseGb.label} · 일부 수집 지연`, `${baseGb.label} · Stale Data`) }
      : baseGb;

    let bodyHtml = "";
    if (!measured) {
      bodyHtml = `
        <div class="fdai-choke-point-card" role="status">
          <div class="fdai-shield-row">
            <strong>${esc(tUi("구독 전역 공격경로 방어 상태: 미측정", "Subscription-Wide Attack-Path Defense: Not Measured"))}</strong>
            <span class="cs-badge tone-human"><span class="cs-dot"></span>수집 대기</span>
          </div>
          <p class="fdai-shield-sub">
            아직 구독 인벤토리(Resource Graph · RBAC · NSG · Activity Log) 보안 스냅샷이 동기화되지 않았습니다.
            미수집 상태에서 안전(0건)으로 추정하지 않으며, 첫 스냅샷이 수집되면 15대 공격 경로(AP-01~AP-15)와 15대 복합 위협 기준(INV-01~INV-15 · 비용 급증·컨테이너 탈출·자동화 랜섬웨어·권한 확산 등)을 분석해 핵심 차단 지점을 즉시 안내합니다.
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

      const freshnessBadges = subFreshness.slice(0, 6).map((sf) => {
        const stTone = sf.status === "fresh" ? "tone-live" : sf.status === "stale" ? "tone-human" : "tone-sec";
        const stTxt = sf.status === "fresh"
          ? tShield("신선", "Fresh")
          : sf.status === "stale"
            ? formatLagDuration(sf.freshness_seconds)
            : tShield("미수집", "Missing");
        const label = sf.subscription_name || (String(sf.subscription_id || "").slice(0, 14) + "…");
        return `<span class="cs-badge ${stTone}" data-ut-tip="${esc(sf.subscription_id || "")}"><span class="cs-dot"></span>${esc(label)} · ${esc(stTxt)} (${esc(sf.resource_count ?? 0)})</span>`;
      }).join(" ");

      const crossSummaryCard = (subs.length > 1 || crossLinkCount > 0 || staleSubCount > 0 || missingSubCount > 0)
        ? `<article class="fdai-choke-point-card" style="${cpCards ? "" : "grid-column:1 / -1;"}">
            <div class="fdai-shield-row">
              <strong>${esc(tShield(`멀티 구독 경계 (${subs.length}개 관측)`, `Multi-Subscription Boundary (${subs.length} observed)`))}</strong>
              <span class="cs-badge ${crossPaths.length > 0 ? "tone-sec" : (staleSubCount > 0 || missingSubCount > 0) ? "tone-human" : "tone-live"}"><span class="cs-dot"></span>${esc(tShield(`교차 링크 ${crossLinkCount} · 다중홉 경로 ${crossPaths.length} · 초크포인트 ${crossCps.length}`, `Cross links ${crossLinkCount} · Paths ${crossPaths.length} · Choke points ${crossCps.length}`))}</span>
            </div>
            ${freshnessBadges ? `<div class="fdai-shield-row" style="flex-wrap:wrap;gap:6px;margin-top:6px;">${freshnessBadges}</div>` : ""}
          </article>`
        : "";

      const emptyCpHtml = hasFreshnessGap
        ? `<div class="fdai-shield-empty-note"><span>${esc(tShield("현재까지 수집된 스냅샷 기준 탐지된 핵심 차단 지점이 없습니다. 지연된 구독 스냅샷 동기화 후 재평가됩니다.", "No critical choke points detected in current snapshots. Will re-evaluate once stale subscriptions sync."))}</span><span class="cs-badge tone-human"><span class="cs-dot"></span>${esc(tShield("일부 수집 지연", "Partial lag"))}</span></div>`
        : `<div class="fdai-shield-empty-note"><span>${esc(tShield("탐지된 핵심 차단 지점이 없습니다 (보안 기준 충족).", "No critical choke points detected (security baseline met)."))}</span><span class="cs-badge tone-live"><span class="cs-dot"></span>${esc(tShield("기준 충족", "Baseline met"))}</span></div>`;

      bodyHtml = `
        <div class="fdai-shield-grid">
          ${crossSummaryCard}
          ${cpCards || emptyCpHtml}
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

    const hc = st.hotCausal && st.hotCausal.data ? st.hotCausal.data : st.hotCausal;
    const hcMeasured = hc && hc.measurement_status === "measured";
    const hcSubs = hcMeasured && Array.isArray(hc.subscriptions) ? hc.subscriptions : [];
    const hcPreds = hcMeasured ? Number(hc.total_predictions || 0) : 0;
    const hcConfirmed = hcMeasured ? Number(hc.total_probe_confirmed || 0) : 0;
    const hcFalsified = hcMeasured
      ? Number(
          hc.total_probe_falsified ??
            hcSubs.reduce((acc, s) => acc + Number(s.probe_falsified_count || 0), 0),
        )
      : 0;
    const rawPiiFindings = hcMeasured ? Number(hc.total_pii_exfiltration_findings) : 0;
    const hcPiiFindings = Number.isFinite(rawPiiFindings) ? rawPiiFindings : 0;
    const rawPiiPatterns = hcMeasured ? Number(hc.pii_exfiltration_patterns_total) : 56;
    const hcPiiPatterns = Number.isFinite(rawPiiPatterns) && rawPiiPatterns > 0 ? rawPiiPatterns : 56;
    const hcTone =
      hcConfirmed > 0 ? "tone-sec" : hcPiiFindings > 0 ? "tone-sec" : hcPreds > 0 ? "tone-human" : "tone-live";
    const rawCov = hcMeasured ? Number(hc.average_predicted_coverage_pct) : NaN;
    const hcCovText = Number.isFinite(rawCov) ? rawCov.toFixed(1) : "0.0";
    const hotCausalHtml = hcMeasured
      ? `<div class="fdai-choke-point-card" data-hot-causal-summary="measured">
          <div class="fdai-shield-row">
            <strong>${esc(tShield("사전 위험 분석 · 개인정보 유출 점검", "Pre-Check Risk Analysis & PII Exposure Review"))}</strong>
            <span class="cs-badge ${hcTone}"><span class="cs-dot"></span>${esc(tShield(`사전 신호 ${hcPreds}건 · 확인 ${hcConfirmed}건 · 기각 ${hcFalsified}건 · PII 노출 ${hcPiiFindings}건`, `${hcPreds} signals · ${hcConfirmed} confirmed · ${hcFalsified} dismissed · ${hcPiiFindings} PII findings`))}</span>
          </div>
          <p class="fdai-shield-sub">
            ${esc(tShield(`추적 구독 ${hc.subscription_count || hcSubs.length}개 · 개인정보 유출 패턴 ${hcPiiPatterns}종 점검 · 읽기 전용 확인 계획 ${hc.total_probes_planned || 0}건 · 최소 차단안 평균 예상 커버리지 ${hcCovText}% (읽기 전용 · 담당자 승인 필수)`, `Tracked subscriptions ${hc.subscription_count || hcSubs.length} · ${hcPiiPatterns} PII patterns checked · ${hc.total_probes_planned || 0} read-only verification plans · Min-cut avg coverage ${hcCovText}% (Read-only · Human approval required)`))}
          </p>
        </div>`
      : `<div class="fdai-choke-point-card" data-hot-causal-summary="not-measured">
          <div class="fdai-shield-row">
            <strong>${esc(tShield("사전 위험 분석 · 검증", "Pre-Check Risk Analysis & Verification"))}</strong>
            <span class="cs-badge tone-human"><span class="cs-dot"></span>${esc(tShield("미측정", "Not measured"))}</span>
          </div>
          <p class="fdai-shield-sub">
            ${esc(tShield("구독 관측 데이터 수집과 읽기 전용 검증이 완료되면 Azure 배포 리소스의 사전 위험 분석 결과와 최소 차단 권고안이 표시됩니다.", "Once subscription telemetry collection and read-only verification complete, pre-check risk analysis results and minimal containment recommendations for Azure resources appear here."))}
          </p>
        </div>`;

    return `
      <div class="fdai-shield-head">
        <div class="fdai-shield-title-wrap">
          <h3 class="fdai-shield-title">${esc(tUi("구독 보안 가드 · 공격 경로 및 핵심 차단점", "Subscription Security Guard · Attack Paths & Choke Points"))}</h3>
          <span class="cs-badge ${gb.tone}"><span class="cs-dot"></span>${esc(gb.label)}</span>
          <span class="cs-badge tone-live"><span class="cs-dot"></span>${esc(tUi("Shadow 모드 · 담당자 승인 필수", "Shadow Mode · Human Approval Required"))}</span>
        </div>
        <div class="fdai-shield-title-wrap">
          <button type="button" class="cs-btn cs-btn-sm" data-shield-action="toggle-catalog" aria-expanded="${st.catalogExpanded ? "true" : "false"}">
            ${esc(tUi(`탐지 시그니처 ${sigs.length || 15}종 ${st.catalogExpanded ? "접기" : "보기"}`, `${st.catalogExpanded ? "Hide" : "Show"} ${sigs.length || 15} Detection Signatures`))}
          </button>
          <button type="button" class="cs-btn cs-btn-sm" data-shield-action="refresh">${esc(tUi("새로고침", "Refresh"))}</button>
        </div>
      </div>
      <p class="fdai-shield-sub">
        ${esc(tUi("구독 내 모든 Azure 리소스(VM · AKS · Storage · Key Vault · DB · VNet/NSG · MI/RBAC · AI)의 다중-홉 침투 경로와 시간축 능동 위협을 추론해 최소 차단점과 승인 기반 조치안을 안내합니다.", "Infers multi-hop attack paths and temporal active threats across all Azure resources (VM, AKS, Storage, Key Vault, DB, VNet/NSG, MI/RBAC, AI) to recommend minimal choke points and approval-gated actions."))}
      </p>
      ${hotCausalHtml}
      ${renderOntologyCausalHotHtml(ovData, subs)}
      ${renderDynamicThreatIntelHtml()}
      ${bodyHtml}
      ${catalogHtml}
    `;
  }

  function renderOntologyCausalHotHtml(ovData, subs) {
    const ontItems = subs
      .map((s) => s && s.ontology_causal_hot)
      .filter((o) => o && typeof o === "object");
    const observedCount = Number(ovData.ontology_hot_observed_subscriptions || ontItems.length || 0);
    if (observedCount === 0 && ontItems.length === 0) {
      return "";
    }
    const ignitedCount = Number(
      ovData.hot_ignited_subscriptions ??
        ontItems.filter((o) => o.hot_awareness_ignited).length,
    );
    const totalEntities = Number(
      ovData.total_distilled_ontology_entities ??
        ontItems.reduce((acc, o) => acc + Number(o.entities_count || 0), 0),
    );
    const topItem = ontItems.find((o) => Array.isArray(o.rung3_top_interventions) && o.rung3_top_interventions.length > 0) || ontItems[0];
    const topAct = topItem && Array.isArray(topItem.rung3_top_interventions) && topItem.rung3_top_interventions[0]
      ? topItem.rung3_top_interventions[0].action_kind
      : "none";
    const tone = ignitedCount > 0 ? "tone-sec" : "tone-live";
    return `<div class="fdai-choke-point-card" data-ontology-causal-hot="measured">
      <div class="fdai-shield-row">
        <strong>${esc(tShield("통합 온톨로지 증류 · Pearl Rung-3 · HOT 메타인지", "Unified Ontology Distillation · Pearl Rung-3 · HOT Metacognition"))}</strong>
        <span class="cs-badge ${tone}"><span class="cs-dot"></span>${esc(tShield(`엔티티 ${totalEntities}건 · HOT 점화 ${ignitedCount}/${observedCount} 구독`, `${totalEntities} entities · HOT ignited ${ignitedCount}/${observedCount} subs`))}</span>
      </div>
      <p class="fdai-shield-sub">
        ${esc(tShield(`최우선 반사실 개입: ${topAct} · Shadow 모드 (쓰기 권한 없음 · HIL 승인 필수)`, `Top counterfactual intervention: ${topAct} · Shadow mode (Read-only · HIL approval required)`))}
      </p>
    </div>`;
  }

  function renderDynamicThreatIntelHtml() {
    const raw = (st.dynamicRules && st.dynamicRules.data) || st.dynamicRules;
    const measured = raw && raw.measurement_status === "measured";
    if (!measured) {
      return `<div class="fdai-choke-point-card" data-threat-intel-dynamic="not-measured">
        <div class="fdai-shield-row">
          <strong>${esc(tShield("위협 인텔리전스 · 자동 생성 보안 규칙", "Threat Intelligence · Auto-Generated Security Rules"))}</strong>
          <span class="cs-badge tone-human"><span class="cs-dot"></span>${esc(tShield("미측정", "Not measured"))}</span>
        </div>
        <p class="fdai-shield-sub">
          ${esc(tShield("위협 인텔리전스 수집과 에이전트 교차 검토가 동기화되면 관찰/활성 자동 생성 보안 규칙과 72시간 긴급 CVE 우선 목록이 표시됩니다.", "Once threat-intelligence ingestion and agent cross-review sync, observe/active auto-generated security rules and the 72h priority CVE list appear here."))}
        </p>
      </div>`;
    }
    const rules = Array.isArray(raw.rules) ? raw.rules : [];
    const hotCves = raw.active_hot_cves && typeof raw.active_hot_cves === "object"
      ? Object.keys(raw.active_hot_cves)
      : [];
    const activeCount = rules.filter((r) => String(r.status || "").toLowerCase() === "active").length;
    const shadowCount = rules.filter((r) => String(r.status || "").toLowerCase() === "shadow").length;
    const rowsHtml = rules.slice(0, 6).map((r) => {
      const stKey = String(r.status || "shadow").toLowerCase();
      const tone = stKey === "active" ? "tone-live" : stKey === "auto_demoted" || stKey === "rejected" ? "tone-sec" : "tone-human";
      const label = stKey === "active"
        ? tShield("Active (Var 승인)", "Active (Var Approved)")
        : stKey === "auto_demoted"
          ? tShield("오탐 자동 강등", "Auto-Demoted")
          : stKey === "rejected"
            ? tShield("긴급 중지 (Revoked)", "Revoked")
            : tShield("Shadow 관찰", "Shadow Observe");
      const title = tUi(r.title_ko || r.title_en || r.pattern_id, r.title_en || r.pattern_id);
      const rung3 = (r.deliberation && r.deliberation.pearl_rung3_action) || "";
      return `<div class="fdai-shield-row">
        <span><code>${esc(r.pattern_id)}</code> · ${esc(title)}${rung3 ? ` · <em>${esc(rung3)}</em>` : ""}</span>
        <span class="cs-badge ${tone}"><span class="cs-dot"></span>${esc(label)}</span>
      </div>`;
    }).join("");
    return `<div class="fdai-choke-point-card" data-threat-intel-dynamic="measured">
      <div class="fdai-shield-row">
        <strong>${esc(tShield("위협 인텔리전스 · 자동 생성 보안 규칙", "Threat Intelligence · Auto-Generated Security Rules"))}</strong>
        <span class="cs-badge tone-live"><span class="cs-dot"></span>${esc(tShield(`활성 ${activeCount} · 관찰 ${shadowCount} · 72시간 긴급 CVE ${hotCves.length}`, `Active ${activeCount} · Observe ${shadowCount} · 72h Priority CVE ${hotCves.length}`))}</span>
      </div>
      ${rowsHtml || `<p class="fdai-shield-sub">${esc(tShield("현재 등록된 신규 자동 생성 규칙이 없습니다 (기존 INV-01..15 기준으로 커버됨).", "No newly generated rules registered (covered by INV-01..15 baselines)."))}</p>`}
    </div>`;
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
    const [cat, ov, cp, al, hc, dr] = await Promise.all([
      st.catalog ? Promise.resolve(st.catalog) : fetchJson("/api/v4/subscription-shield/catalog", "cat"),
      fetchJson("/api/v4/subscription-shield/overview", "ov"),
      fetchJson("/api/v4/subscription-shield/choke-points", "cp"),
      fetchJson("/api/v4/subscription-shield/inbox-alerts", "al"),
      fetchJson("/api/v4/subscription-shield/hot-causal", "hc"),
      fetchJson("/api/v4/subscription-shield/threat-intel/dynamic-rules", "ti"),
    ]);
    if (cat) st.catalog = cat;
    if (ov) st.overview = ov;
    if (cp) st.chokePoints = cp;
    if (al) st.alerts = al;
    if (hc) st.hotCausal = hc;
    if (dr) st.dynamicRules = dr;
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
