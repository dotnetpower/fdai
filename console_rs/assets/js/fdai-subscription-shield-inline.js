/* FDAI Console — Subscription-Wide Security Guard & Choke Point Inline Widget
 * Integrates subscription-wide multi-hop attack-path alerts and minimal Choke Point
 * recommendations into existing Operations (vulnerability-risk / hil-queue)
 * and Governance (blast-radius) panels without adding any 9th top-level rail menu.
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

  function tShield(ko, en) {
    return tUi(ko, en);
  }

  function alertTitle(a) {
    const en = a.title_en || a.title || "";
    return tShield(a.title_ko || en, en || a.title_ko || "");
  }

  function alertBody(a) {
    return tShield(a.body_ko || a.body_en || "", a.body_en || a.body_ko || "");
  }

  function crossPathCount(ovData) {
    const listed = Array.isArray(ovData.cross_subscription_paths) ? ovData.cross_subscription_paths.length : 0;
    return Number(ovData.cross_subscription_path_count ?? listed);
  }

  /** What the attack path search could not see, one sentence per cause. */
  function coverageNotes(ovData) {
    const notes = [];
    if (ovData.truncated === true) {
      notes.push(tShield("환경이 커서 일부 리소스나 경로를 계산하지 못했습니다. 표시된 수보다 공격 경로가 더 있을 수 있습니다.", "This environment is too large to evaluate completely. There can be more attack paths than shown."));
    }
    const unread = Number(ovData.unread_role_count || 0);
    if (unread > 0) {
      notes.push(tShield(`역할 할당 ${unread}개는 권한 내용을 아직 읽지 못해 공격 경로 계산에서 빠졌습니다.`, `The permissions of ${unread} role assignments are not read yet, so the attack paths leave them out.`));
    }
    const shortened = Number(ovData.shortened_role_count || 0);
    if (shortened > 0) {
      notes.push(tShield(`역할 할당 ${shortened}개는 접근할 수 있는 리소스가 많아 10개씩만 경로로 표시했습니다.`, `${shortened} role assignments can open many resources, so the paths name only 10 for each.`));
    }
    return notes;
  }

  // The worst posture of any subscription. A path between subscriptions is in no single score.
  function worstPostureGrade(subs, crossPaths) {
    const order = ["ACTIVE_THREAT", "CRITICAL_EXPOSURE", "ELEVATED_RISK", "ABSTAINED", "HARDENED", "IRONCLAD"];
    const ranks = subs.map((s) => order.indexOf(s.posture_grade)).filter((rank) => rank >= 0);
    if (crossPaths > 0) ranks.push(order.indexOf("ELEVATED_RISK"));
    return ranks.length > 0 ? order[Math.min(...ranks)] : "NOT_MEASURED";
  }

  // How many entries there are. The server sends the severest ones and the count of all.
  function entryCount(payload, list, count) {
    const sent = Array.isArray(payload?.[list]) ? payload[list].length : 0;
    return Math.max(sent, Number(payload?.[count] || 0));
  }

  const TARGET_PANELS = new Set([
    "vulnerability-risk",
    "hil-queue",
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
    loading: 0,
    shared: null,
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
      .fdai-shield-clickable {
        cursor: pointer;
        transition: border-color 120ms ease, background-color 120ms ease;
      }
      .fdai-shield-clickable:hover,
      .fdai-shield-clickable:focus-visible {
        border-color: var(--cs-text-soft);
        background: var(--cs-hover-tint, var(--cs-shade));
        outline: none;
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
    const crossCpTotal = entryCount(ovData, "cross_subscription_choke_points", "cross_subscription_choke_point_count");
    const crossPaths = crossPathCount(ovData);
    const notes = coverageNotes(ovData);
    const truncated = notes.length > 0;
    const crossLinkCount = Number(ovData.cross_subscription_link_count || 0);
    const subFreshness = Array.isArray(ovData.subscription_freshness) ? ovData.subscription_freshness : [];
    const staleSubCount = Number(ovData.stale_subscription_count || 0);
    const missingSubCount = Number(ovData.missing_subscription_count || 0);
    const alerts = Array.isArray(alData.alerts) ? alData.alerts : [];
    const alertCount = entryCount(alData, "alerts", "alert_count");

    const worstGrade = worstPostureGrade(subs, crossPaths);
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
            <span class="cs-badge tone-human"><span class="cs-dot"></span>${esc(tShield("수집 대기", "Waiting for data"))}</span>
          </div>
          <p class="fdai-shield-sub">
            아직 구독 인벤토리(Resource Graph · RBAC · NSG · Activity Log) 보안 스냅샷이 동기화되지 않았습니다.
            미수집 상태에서 안전(0건)으로 추정하지 않으며, 첫 스냅샷이 수집되면 15대 공격 경로(AP-01~AP-15)와 15대 복합 위협 기준(INV-01~INV-15 · 비용 급증·컨테이너 탈출·자동화 랜섬웨어·권한 확산 등)을 분석해 핵심 차단 지점을 즉시 안내합니다.
          </p>
        </div>
      `;
    } else {
      const shownCps = [
        ...cps.map((entry, idx) => [entry.choke_point || entry, `cp:${idx}`]),
        ...crossCps.map((cp) => [{
          ...cp,
          rationale_ko: "구독 경계를 넘는 공격 경로가 지나는 지점입니다.",
          rationale_en: "Attack paths between subscriptions pass through this resource.",
        }, "boundary:0"]),
      ];
      const cpCards = shownCps.slice(0, 4).map(([cp, detail]) => {
        const tone = (cp.critical_paths_severed || 0) > 0 ? "tone-sec" : "tone-human";
        return `
          <article class="fdai-choke-point-card fdai-shield-clickable" data-shield-detail="${esc(detail)}" tabindex="0" role="button">
            <div class="fdai-shield-row">
              <strong>${esc(cp.resource_name || cp.node_id)}</strong>
              <span class="cs-badge ${tone}"><span class="cs-dot"></span>${esc(tShield(`경로 ${cp.paths_severed}건 차단`, `Severs ${cp.paths_severed} paths`))}</span>
            </div>
            <p class="fdai-shield-sub">${esc(tUi(cp.rationale_ko || cp.rationale_en, cp.rationale_en || cp.rationale_ko))}</p>
            <div class="fdai-shield-row">
              <span class="fdai-shield-code">${esc(cp.recommended_action_type)}</span>
              <span class="cs-badge tone-human"><span class="cs-dot"></span>${esc(tShield("담당자 승인 필요", "Approval required"))}</span>
            </div>
          </article>
        `;
      }).join("");

      const alertRows = alerts.slice(0, 5).map((entry, idx) => {
        const a = entry.alert || entry;
        return `
          <article class="fdai-choke-point-card fdai-shield-clickable" data-shield-detail="alert:${idx}" tabindex="0" role="button">
            <div class="fdai-shield-row">
              <strong>${esc(alertTitle(a))}</strong>
              <span class="cs-badge ${severityTone(a.severity)}"><span class="cs-dot"></span>${esc(severityLabelKo(a.severity))}</span>
            </div>
            <p class="fdai-shield-sub">${esc(alertBody(a))}</p>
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

      const crossSummaryCard = (subs.length > 1 || truncated || crossLinkCount > 0 || staleSubCount > 0 || missingSubCount > 0)
        ? `<article class="fdai-choke-point-card fdai-shield-clickable" data-shield-detail="boundary:0" tabindex="0" role="button" style="${cpCards ? "" : "grid-column:1 / -1;"}">
            <div class="fdai-shield-row">
              <strong>${esc(tShield(`멀티 구독 경계 (${subs.length}개 관측)`, `Multi-Subscription Boundary (${subs.length} observed)`))}</strong>
              <span class="cs-badge ${crossPaths > 0 ? "tone-sec" : (staleSubCount > 0 || missingSubCount > 0 || truncated) ? "tone-human" : "tone-live"}"><span class="cs-dot"></span>${esc(tShield(`교차 링크 ${crossLinkCount} · 다중홉 경로 ${crossPaths} · 초크포인트 ${crossCpTotal}`, `Cross links ${crossLinkCount} · Paths ${crossPaths} · Choke points ${crossCpTotal}`))}</span>
            </div>
            ${notes.map((note) => `<p class="fdai-shield-sub">${esc(note)}</p>`).join("")}
            ${freshnessBadges ? `<div class="fdai-shield-row" style="flex-wrap:wrap;gap:6px;margin-top:6px;">${freshnessBadges}</div>` : ""}
          </article>`
        : "";

      const emptyCpHtml = hasFreshnessGap
        ? `<div class="fdai-shield-empty-note fdai-shield-clickable" data-shield-detail="boundary:0" tabindex="0" role="button"><span>${esc(tShield("현재까지 수집된 스냅샷 기준 탐지된 핵심 차단 지점이 없습니다. 지연된 구독 스냅샷 동기화 후 재평가됩니다.", "No critical choke points detected in current snapshots. Will re-evaluate once stale subscriptions sync."))}</span><span class="cs-badge tone-human"><span class="cs-dot"></span>${esc(tShield("일부 수집 지연", "Partial lag"))}</span></div>`
        : truncated
          ? `<div class="fdai-shield-empty-note"><span>${esc(tShield("계산한 범위에서는 핵심 차단 지점이 없습니다.", "No critical choke points in the evaluated part."))}</span><span class="cs-badge tone-human"><span class="cs-dot"></span>${esc(tShield("일부만 계산", "Partly evaluated"))}</span></div>`
        : `<div class="fdai-shield-empty-note fdai-shield-clickable" data-shield-detail="boundary:0" tabindex="0" role="button"><span>${esc(tShield("탐지된 핵심 차단 지점이 없습니다 (보안 기준 충족).", "No critical choke points detected (security baseline met)."))}</span><span class="cs-badge tone-live"><span class="cs-dot"></span>${esc(tShield("기준 충족", "Baseline met"))}</span></div>`;

      bodyHtml = `
        <div class="fdai-shield-grid">
          ${crossSummaryCard}
          ${cpCards || emptyCpHtml}
        </div>
        ${alertRows ? `<div class="fdai-shield-list">${alertRows}</div>` : ""}
        ${alertCount > 5 ? `<p class="fdai-shield-sub">${esc(tShield(`경보 ${alertCount}건 중 심각한 5건을 표시했습니다.`, `Showing the 5 most severe of ${alertCount} alerts.`))}</p>` : ""}
      `;
    }

    const catalogHtml = st.catalogExpanded
      ? `<div class="fdai-shield-catalog">
          ${sigs.map((s, idx) => `
            <div class="fdai-shield-sig fdai-shield-clickable" data-shield-detail="sig:${idx}" tabindex="0" role="button">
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
      ? `<div class="fdai-choke-point-card fdai-shield-clickable" data-hot-causal-summary="measured" data-shield-detail="hot-causal:0" tabindex="0" role="button">
          <div class="fdai-shield-row">
            <strong>${esc(tShield("사전 위험 분석 · 개인정보 유출 점검", "Pre-Check Risk Analysis & PII Exposure Review"))}</strong>
            <span class="cs-badge ${hcTone}"><span class="cs-dot"></span>${esc(tShield(`사전 신호 ${hcPreds}건 · 확인 ${hcConfirmed}건 · 기각 ${hcFalsified}건 · PII 노출 ${hcPiiFindings}건`, `${hcPreds} signals · ${hcConfirmed} confirmed · ${hcFalsified} dismissed · ${hcPiiFindings} PII findings`))}</span>
          </div>
          <p class="fdai-shield-sub">
            ${esc(tShield(`추적 구독 ${hc.subscription_count || hcSubs.length}개 · 개인정보 유출 패턴 ${hcPiiPatterns}종 점검 · 읽기 전용 확인 계획 ${hc.total_probes_planned || 0}건 · 최소 차단안 평균 예상 커버리지 ${hcCovText}% (읽기 전용 · 담당자 승인 필수)`, `Tracked subscriptions ${hc.subscription_count || hcSubs.length} · ${hcPiiPatterns} PII patterns checked · ${hc.total_probes_planned || 0} read-only verification plans · Min-cut avg coverage ${hcCovText}% (Read-only · Human approval required)`))}
          </p>
        </div>`
      : `<div class="fdai-choke-point-card fdai-shield-clickable" data-hot-causal-summary="not-measured" data-shield-detail="hot-causal:0" tabindex="0" role="button">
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
    return `<div class="fdai-choke-point-card fdai-shield-clickable" data-ontology-causal-hot="measured" data-shield-detail="ontology:0" tabindex="0" role="button">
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
      return `<div class="fdai-choke-point-card fdai-shield-clickable" data-threat-intel-dynamic="not-measured" data-shield-detail="dynamic-rules:0" tabindex="0" role="button">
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
    return `<div class="fdai-choke-point-card fdai-shield-clickable" data-threat-intel-dynamic="measured" data-shield-detail="dynamic-rules:0" tabindex="0" role="button">
      <div class="fdai-shield-row">
        <strong>${esc(tShield("위협 인텔리전스 · 자동 생성 보안 규칙", "Threat Intelligence · Auto-Generated Security Rules"))}</strong>
        <span class="cs-badge tone-live"><span class="cs-dot"></span>${esc(tShield(`활성 ${activeCount} · 관찰 ${shadowCount} · 72시간 긴급 CVE ${hotCves.length}`, `Active ${activeCount} · Observe ${shadowCount} · 72h Priority CVE ${hotCves.length}`))}</span>
      </div>
      ${rowsHtml || `<p class="fdai-shield-sub">${esc(tShield("현재 등록된 신규 자동 생성 규칙이 없습니다 (기존 INV-01..15 기준으로 커버됨).", "No newly generated rules registered (covered by INV-01..15 baselines)."))}</p>`}
    </div>`;
  }

  function syncShieldTabBadge() {
    const badge = document.getElementById("vrViewBadgeShield");
    if (!badge) return;
    const ovData = st.overview?.data || st.overview || {};
    if (ovData.measurement_status !== "measured") {
      badge.textContent = tShield("미측정", "N/A");
      return;
    }
    badge.textContent = count(guardGroups().reduce((n, g) => n + g.items.length, 0));
  }

  function openShieldDetailDrawer(detailKey, triggerEl) {
    if (typeof window.fdaiOpenFloatingDrawer !== "function") return;
    const [kind, idxRaw] = String(detailKey || "").split(":");
    const idx = Number(idxRaw || 0);
    const ovData = st.overview?.data || st.overview || {};
    const cpData = st.chokePoints?.data || st.chokePoints || {};
    const alData = st.alerts?.data || st.alerts || {};
    const sigs = st.catalog?.catalog?.signatures || [];
    const subs = Array.isArray(ovData.subscriptions) ? ovData.subscriptions : [];
    const subFreshness = Array.isArray(ovData.subscription_freshness) ? ovData.subscription_freshness : [];
    const cps = Array.isArray(cpData.choke_points) ? cpData.choke_points : [];
    const cpTotal = entryCount(cpData, "choke_points", "choke_point_count")
      + entryCount(ovData, "cross_subscription_choke_points", "cross_subscription_choke_point_count");
    const alerts = Array.isArray(alData.alerts) ? alData.alerts : [];
    const hc = st.hotCausal && st.hotCausal.data ? st.hotCausal.data : st.hotCausal;
    const dr = (st.dynamicRules && st.dynamicRules.data) || st.dynamicRules;

    let opts = null;
    if (kind === "cp" && cps[idx]) {
      const cp = cps[idx].choke_point || cps[idx];
      const tone = (cp.critical_paths_severed || 0) > 0 ? "sec" : "human";
      opts = {
        title: cp.resource_name || cp.node_id || tShield("핵심 차단점", "Choke Point"),
        subtitle: tShield("구독 보안 가드 · 최소 차단점 권고 (Shadow 모드 · HIL 승인 필수)", "Subscription Security Guard · Minimal Choke Point"),
        badgeText: tShield(`경로 ${cp.paths_severed ?? 0}건 차단`, `${cp.paths_severed ?? 0} paths severed`),
        badgeTone: tone,
        body: tUi(cp.rationale_ko || cp.rationale_en, cp.rationale_en || cp.rationale_ko) || tShield("다중-홉 공격 경로 차단을 위한 최소 개입 지점입니다.", "Minimal intervention point to sever multi-hop attack paths."),
        facts: [
          [tShield("대상 리소스", "Target Resource"), String(cp.resource_name || cp.node_id || "-")],
          [tShield("차단 가능 경로", "Paths Severed"), `${cp.paths_severed ?? 0}${tShield("건", "")}`],
          [tShield("치명 경로 차단", "Critical Paths"), `${cp.critical_paths_severed ?? 0}${tShield("건", "")}`],
          [tShield("권장 조치 유형", "Recommended Action"), String(cp.recommended_action_type || "-")],
          [tShield("실행 거버넌스", "Governance"), tShield("Shadow 모드 · 담당자(HIL) 승인 필수", "Shadow mode · HIL approval required")],
        ],
        askChatPrompt: `구독 보안 가드 핵심 차단점 '${cp.resource_name || cp.node_id}' (${cp.recommended_action_type || "-"})의 공격 경로 차단 근거와 안전한 승인 실행 계획을 설명해 줘.`,
      };
    } else if (kind === "alert" && alerts[idx]) {
      const a = alerts[idx].alert || alerts[idx];
      opts = {
        title: alertTitle(a) || tShield("구독 보안 경보", "Subscription Security Alert"),
        subtitle: tShield("구독 보안 가드 · 시간축 능동 위협 경보", "Subscription Security Guard · Active Threat Alert"),
        badgeText: severityLabelKo(a.severity),
        badgeTone: severityTone(a.severity).replace("tone-", ""),
        body: alertBody(a),
        facts: [
          [tShield("심각도", "Severity"), severityLabelKo(a.severity)],
          ...(a.subscription_id ? [[tShield("구독", "Subscription"), String(a.subscription_id)]] : []),
          [tShield("실행 모드", "Mode"), tShield("읽기 전용 탐지 · 자동 변경 없음", "Read-only detection · Zero autonomous mutation")],
        ],
        askChatPrompt: `구독 보안 경보 '${alertTitle(a)}'의 침투 경로와 우선 차단 조치를 설명해 줘.`,
      };
    } else if (kind === "sig" && sigs[idx]) {
      const s = sigs[idx];
      opts = {
        title: `${s.id} · ${s.title_ko || s.title_en || ""}`,
        subtitle: tShield("구독 보안 가드 · 공격 경로 탐지 시그니처", "Subscription Security Guard · Detection Signature"),
        badgeText: severityLabelKo(s.severity),
        badgeTone: severityTone(s.severity).replace("tone-", ""),
        body: s.description_ko || s.description_en || s.title_ko || s.title_en || "",
        facts: [
          [tShield("시그니처 ID", "Signature ID"), String(s.id || "-")],
          [tShield("심각도", "Severity"), severityLabelKo(s.severity)],
          [tShield("권장 조치 액션", "Recommended Action"), String(s.recommended_action_type || "-")],
          [tShield("승인 정책", "Approval Policy"), tShield("Shadow 모드 · 담당자 승인 필수", "Shadow mode · Human approval required")],
        ],
        askChatPrompt: `구독 보안 가드 탐지 시그니처 ${s.id} (${s.title_ko || s.title_en})의 탐지 조건과 차단 조치(${s.recommended_action_type})를 설명해 줘.`,
      };
    } else if (kind === "boundary") {
      const subFacts = subFreshness.slice(0, 6).map((sf) => {
        const label = sf.subscription_name || String(sf.subscription_id || "-");
        const stTxt = sf.status === "fresh"
          ? tShield("신선", "Fresh")
          : sf.status === "stale"
            ? formatLagDuration(sf.freshness_seconds)
            : tShield("미수집", "Missing");
        return [label, `${stTxt} · ${sf.resource_count ?? 0}${tShield("개 리소스", " resources")}`];
      });
      const staleCnt = Number(ovData.stale_subscription_count || 0);
      const missingCnt = Number(ovData.missing_subscription_count || 0);
      opts = {
        title: tShield(`멀티 구독 경계 분석 (${subs.length}개 구독)`, `Multi-Subscription Boundary (${subs.length} subscriptions)`),
        subtitle: tShield("Resource Graph · RBAC · NSG · Activity Log 스냅샷 신선도 및 교차 경로", "Snapshot freshness & cross-subscription paths"),
        badgeText: crossPathCount(ovData) > 0
          ? tShield("공격 경로 있음", "Attack paths found")
          : coverageNotes(ovData).length > 0
            ? tShield("일부만 계산", "Partly evaluated")
            : staleCnt > 0 || missingCnt > 0 ? tShield("일부 수집 지연", "Partial lag") : tShield("기준 충족", "Baseline met"),
        badgeTone: crossPathCount(ovData) > 0 ? "sec" : coverageNotes(ovData).length > 0 || staleCnt > 0 || missingCnt > 0 ? "human" : "live",
        body: tShield(
          `관측 대상 ${subs.length}개 구독에서 교차 링크 ${Number(ovData.cross_subscription_link_count || 0)}건, 다중-홉 경로 ${crossPathCount(ovData)}건, 핵심 차단점 ${cpTotal}건이 평가되었습니다. 수집이 지연된 구독은 동기화 완료 후 자동으로 재평가됩니다.`,
          `Evaluated ${subs.length} subscriptions with ${Number(ovData.cross_subscription_link_count || 0)} cross links, ${crossPathCount(ovData)} multi-hop paths, and ${cpTotal} choke points.`
        ),
        facts: [
          [tShield("관측 구독 수", "Observed Subscriptions"), `${subs.length}${tShield("개", "")}`],
          [tShield("수집 지연 구독", "Stale Subscriptions"), `${staleCnt}${tShield("개", "")}`],
          [tShield("미수집 구독", "Missing Subscriptions"), `${missingCnt}${tShield("개", "")}`],
          ...subFacts,
        ],
        askChatPrompt: "현재 구독 보안 가드의 멀티 구독 스냅샷 지연 원인과 교차 공격 경로 점검 상태를 분석해 줘.",
      };
    } else if (kind === "hot-causal") {
      const measured = hc && hc.measurement_status === "measured";
      opts = {
        title: tShield("사전 위험 분석 · 개인정보 유출 점검", "Pre-Check Risk Analysis & PII Exposure Review"),
        subtitle: tShield("읽기 전용 사전 검증 · 담당자 승인 필수", "Read-only pre-check verification"),
        badgeText: measured ? tShield(`사전 신호 ${Number(hc.total_predictions || 0)}건`, `${Number(hc.total_predictions || 0)} signals`) : tShield("미측정", "Not measured"),
        badgeTone: measured ? "live" : "human",
        body: measured
          ? tShield(
              `추적 구독 ${hc.subscription_count || 0}개에서 개인정보 유출 패턴 ${hc.pii_exfiltration_patterns_total || 56}종을 점검했으며, 사전 신호 ${hc.total_predictions || 0}건(확인 ${hc.total_probe_confirmed || 0}건 · 기각 ${hc.total_probe_falsified || 0}건)과 PII 노출 ${hc.total_pii_exfiltration_findings || 0}건이 집계되었습니다.`,
              `Checked ${hc.pii_exfiltration_patterns_total || 56} PII patterns across ${hc.subscription_count || 0} subscriptions.`
            )
          : tShield("구독 관측 데이터 수집과 읽기 전용 검증이 완료되면 사전 위험 분석 결과와 최소 차단 권고안이 표시됩니다.", "Waiting for subscription telemetry collection and read-only verification."),
        facts: measured
          ? [
              [tShield("추적 구독", "Tracked Subscriptions"), `${hc.subscription_count || 0}${tShield("개", "")}`],
              [tShield("사전 신호 / 확인", "Predictions / Confirmed"), `${hc.total_predictions || 0} / ${hc.total_probe_confirmed || 0}`],
              [tShield("PII 노출 탐지", "PII Findings"), `${hc.total_pii_exfiltration_findings || 0}${tShield("건", "")}`],
              [tShield("읽기 전용 검증 계획", "Planned Probes"), `${hc.total_probes_planned || 0}${tShield("건", "")}`],
            ]
          : [[tShield("측정 상태", "Status"), tShield("미측정 (수집 대기)", "Not measured")]],
        askChatPrompt: "구독 보안 가드의 사전 위험 분석 및 개인정보 유출(PII) 점검 현황을 요약해 줘.",
      };
    } else if (kind === "ontology" || kind === "dynamic-rules") {
      const isRules = kind === "dynamic-rules";
      const measured = isRules
        ? Boolean(dr && dr.measurement_status === "measured")
        : Boolean(ovData && ovData.measurement_status === "measured");
      const rules = isRules && Array.isArray(dr?.rules) ? dr.rules : [];
      opts = {
        title: isRules
          ? tShield("위협 인텔리전스 · 자동 생성 보안 규칙", "Threat Intelligence · Auto-Generated Security Rules")
          : tShield("통합 온톨로지 증류 · Pearl Rung-3 · HOT 메타인지", "Unified Ontology Distillation · Pearl Rung-3"),
        subtitle: tShield("Shadow 관찰 경계 · 담당자 승인 없이 자동 변경 없음", "Shadow observation boundary"),
        badgeText: measured ? tShield("실측 연결됨", "Measured") : tShield("미측정", "Not measured"),
        badgeTone: measured ? "live" : "human",
        body: isRules
          ? tShield(
              measured
                ? `현재 자동 생성 규칙 ${rules.length}건이 등록되어 있으며 모든 신규 규칙은 Shadow 관찰 모드로 시작해 담당자 승인 후 활성화됩니다.`
                : "위협 인텔리전스 수집과 에이전트 교차 검토가 동기화되면 자동 생성 보안 규칙과 72시간 긴급 CVE 우선 목록이 표시됩니다.",
              "Auto-generated security rules start in Shadow observe mode and require human approval."
            )
          : tShield("온톨로지 엔티티와 반사실 개입 후보를 읽기 전용으로 증류해 최우선 차단 지점을 도출합니다.", "Read-only ontology distillation for counterfactual intervention candidates."),
        facts: isRules
          ? [
              [tShield("측정 상태", "Measurement"), measured ? tShield("실측", "Measured") : tShield("미측정", "Not measured")],
              [tShield("등록 규칙 수", "Registered Rules"), `${rules.length}${tShield("건", "")}`],
            ]
          : [[tShield("관측 구독", "Observed Subs"), `${subs.length}${tShield("개", "")}`]],
        askChatPrompt: isRules
          ? "위협 인텔리전스 기반 자동 생성 보안 규칙의 현재 상태와 활성화 절차를 설명해 줘."
          : "구독 보안 가드의 통합 온톨로지 증류 및 최우선 반사실 개입 결과를 설명해 줘.",
      };
    }
    if (!opts) return;
    window.fdaiOpenFloatingDrawer(
      Object.assign(
        {
          userGesture: true,
          triggerEl: triggerEl || null,
          source_domain: "operations",
          source_panel: "vulnerability-risk",
          footerLinks: [
            { href: "/governance/rules", label: tShield("거버넌스 정책 규칙 보기", "View Governance Rules") },
            { href: "/governance/blast-radius", label: tShield("영향 범위 분석 보기", "View Blast Radius") },
          ],
        },
        opts
      )
    );
  }

  /* ---------------- VIEW INSIDE THE VULNERABILITY SCREEN ----------------
   * Uses the shared parts. The other panels keep the compact card above. */

  /** Plain names of the checks. `path` marks a way in or a live attack; the rest are settings to improve. */
  const GUARD_KINDS = {
    "AP-01": { path: true, name: ["인터넷에서 중요 자원까지 닿는 길", "Way from the internet to an important resource"], why: ["밖에서 들어올 수 있는 곳에서 권한을 따라가면 중요한 자원까지 닿습니다.", "From a place that is open to the outside, permissions lead to an important resource."], todo: ["입구의 공용 접근을 끄거나, 중간에 있는 ID의 권한을 줄이세요.", "Turn off public access at the entrance, or reduce the permissions of the identity on the way."] },
    "AP-02": { name: ["중요 자원의 삭제 보호 없음", "Important resource without delete protection"], why: ["지워지면 되살릴 수 없습니다. Key Vault는 영구 삭제 보호가 꺼져 있습니다.", "Once deleted it cannot be recovered. For Key Vault, purge protection is off."], todo: ["Key Vault의 영구 삭제 보호나 삭제 잠금을 켜세요. 영구 삭제 보호는 켠 뒤에 끌 수 없습니다.", "Turn on Key Vault purge protection or a delete lock. Purge protection cannot be turned off again."] },
    "AP-03": { path: true, name: ["권한을 스스로 높일 수 있는 길", "Way to raise one's own permissions"], why: ["이 권한이 있으면 자신에게 더 높은 권한을 줄 수 있습니다.", "Whoever holds this permission can grant themselves more."], todo: ["권한을 줄 수 있는 역할을 거두거나 조건을 붙이세요.", "Remove the role that can grant permissions, or add a condition to it."] },
    "AP-04": { name: ["구독 보호 정책 없음", "Subscription without guard policies"], why: ["위험한 설정을 막는 Azure Policy나 Defender for Cloud가 없습니다.", "Azure Policy deny rules or Defender for Cloud are missing."], todo: ["차단 정책을 할당하고 Defender for Cloud를 켜세요.", "Assign deny policies and turn on Defender for Cloud."] },
    "AP-05": { name: ["앱 하나에 관리 ID 여러 개", "Several managed identities on one app"], why: ["이 앱이 뚫리면 연결된 관리 ID의 권한을 한꺼번에 잃습니다.", "If this app is taken over, the permissions of every attached identity are lost at once."], todo: ["앱에 꼭 필요한 관리 ID만 남기고 나머지는 떼어 내세요.", "Keep only the identities the app needs and detach the others."] },
    "AP-06": { name: ["인터넷으로 나가는 통신 제한 없음", "Unrestricted outbound internet"], why: ["민감한 앱이 아무 주소로나 통신할 수 있습니다.", "A sensitive workload can connect to any address."], todo: ["나갈 수 있는 주소를 방화벽이나 네트워크 규칙으로 제한하세요.", "Limit the allowed destinations with a firewall or network rules."] },
    "AP-07": { name: ["암호나 키로 로그인 허용", "Sign-in with a password or key allowed"], why: ["유출되면 누구나 쓸 수 있는 고정 암호나 키로 접속할 수 있습니다.", "A fixed password or key, which anyone can use once leaked, is accepted."], todo: ["Entra ID 로그인으로 옮긴 뒤 관리자 계정이나 로컬 키를 끄세요.", "Move to Entra ID sign-in, then turn off the admin account or the local keys."] },
    "AP-08": { name: ["로그 하루 수집량 제한", "Daily cap on log collection"], why: ["한도를 넘으면 그날 남은 감사 로그가 기록되지 않습니다.", "Once the cap is reached, the audit logs of the rest of the day are not kept."], todo: ["한도가 평소 수집량보다 충분히 큰지 확인하고, 한도에 가까워지면 알리게 하세요.", "Check that the cap is well above the normal volume, and add an alert before it is reached."] },
    "AP-09": { name: ["감사 기록 변경 방지 잠금 없음", "Audit records can be changed"], why: ["감사 기록을 저장한 곳에 변경 불가 정책이 잠겨 있지 않습니다.", "The immutability policy of the audit storage is not locked."], todo: ["변경 불가 정책을 정하고 잠그세요.", "Set an immutability policy and lock it."] },
    "AP-10": { name: ["확인되지 않은 컨테이너나 서버 실행", "Unverified container or host"], why: ["서명하지 않은 이미지나 보안 부팅이 없는 서버가 높은 권한으로 실행됩니다.", "An unsigned image, or a host without Trusted Launch, runs with high permissions."], todo: ["서명된 이미지만 허용하고 신뢰할 수 있는 시작을 켜세요.", "Allow only signed images and turn on Trusted Launch."] },
    "AP-11": { name: ["정책 제한 없는 넓은 쓰기 권한", "Broad write access without policy limits"], why: ["보안 설정을 우회해 바꿀 수 있는 넓은 권한이 있습니다.", "The permission is broad enough to change settings around the security controls."], todo: ["권한 범위를 줄이거나 Azure Policy로 막으세요.", "Narrow the scope, or limit it with Azure Policy."] },
    "AP-12": { path: true, name: ["보안 설정 변경 직후 비정상 데이터 접근", "Unusual data access right after a security change"] },
    "AP-13": { path: true, name: ["미끼 자격 증명 사용", "Decoy credential used"] },
    "AP-14": { path: true, name: ["AI에 대한 명령 주입 시도", "Prompt injection attempt"] },
    "AP-15": { path: true, name: ["승인되지 않은 AI 배포나 과다 호출", "Unapproved AI deployment or excessive calls"] },
  };

  const pairText = (pair) => (pair ? tShield(pair[0], pair[1]) : "");
  const shortText = (raw) => String(raw || "").replace(/\s*\((?:DET-[^)]*)\)\s*$/, "").replace(/`/g, "");
  const count = (n) => Number(n || 0).toLocaleString();
  const typeOf = (nodeId) => String(nodeId || "").split("/providers/").pop().split("/").slice(0, 2).join("/");

  /** One entry per check, with every resource that has the problem. */
  function guardGroups() {
    const cpData = st.chokePoints?.data || st.chokePoints || {};
    const alData = st.alerts?.data || st.alerts || {};
    const names = new Map((st.overview?.data?.subscriptions || []).map((s) => [s.subscription_id, s.subscription_name]));
    const cuts = new Map((Array.isArray(cpData.choke_points) ? cpData.choke_points : []).map((e) => {
      const cp = e.choke_point || e;
      return [cp.node_id, { ...cp, subscription_id: e.subscription_id }];
    }));
    const groups = new Map();
    const add = (id, severity, item) => {
      if (!groups.has(id)) groups.set(id, { id, severity, items: [] });
      groups.get(id).items.push(item);
    };
    const used = new Set();
    (Array.isArray(alData.alerts) ? alData.alerts : []).forEach((entry) => {
      const a = entry.alert || entry;
      if (a.from_id && a.to_id) return; // links between subscriptions have their own list
      const id = (String(a.title_en || a.title_ko || a.title || "").match(/\[((?:AP|INV)-\d+)\]/) || [])[1] || String(a.rule_id || a.title_en || "other");
      const node = (a.top_choke_points || [])[0] || "";
      const cut = cuts.get(node);
      if (cut) used.add(node);
      const path = (String(a.body_en || "").match(/\| Path: ([^|]+)/) || [])[1];
      add(id, a.severity, {
        node,
        name: cut?.resource_name || node.split("/").pop() || shortText(alertTitle(a)).split(/[:：]\s*/).pop(),
        group: cut?.resource_group || (node.match(/\/resource-group\/([^/]+)/) || [])[1] || "",
        subscription: names.get(entry.subscription_id) || "",
        cut,
        alert: a,
        path: path ? path.split("->").map((s) => s.trim()).filter(Boolean) : [],
      });
    });
    cuts.forEach((cp, node) => {
      if (used.has(node)) return;
      add("other", Number(cp.critical_paths_severed) > 0 ? "critical" : "high", { node, name: cp.resource_name || node.split("/").pop(), group: cp.resource_group || "", subscription: names.get(cp.subscription_id) || "", cut: cp, path: [] });
    });
    const rank = { critical: 0, high: 1, medium: 2, low: 3 };
    return Array.from(groups.values()).sort((a, b) => Number(isPath(b)) - Number(isPath(a)) || (rank[a.severity] ?? 4) - (rank[b.severity] ?? 4) || b.items.length - a.items.length);
  }

  const isPath = (g) => Boolean(GUARD_KINDS[g.id]?.path) || /^INV-/.test(g.id);

  function guardName(g) {
    if (GUARD_KINDS[g.id]) return pairText(GUARD_KINDS[g.id].name);
    const sig = (st.catalog?.catalog?.signatures || []).find((s) => s.id === g.id);
    if (sig) return shortText(tShield(sig.title_ko || sig.title_en, sig.title_en || sig.title_ko));
    if (g.id === "other") return tShield("막으면 경로가 끊기는 곳", "Places that cut a path when closed");
    return shortText(g.items[0]?.alert ? alertTitle(g.items[0].alert) : g.id);
  }

  const guardMark = (g) => (isPath(g)
    ? { text: { critical: tShield("긴급", "Critical"), high: tShield("높음", "High"), medium: tShield("보통", "Medium") }[g.severity] || tShield("확인 필요", "To check"), tone: { critical: "critical", high: "sre" }[g.severity] || "neutral" }
    : { text: tShield("설정 보완", "Setting to improve"), tone: "human" });

  function guardDrawer(spec, trigger) {
    const off = (id) => Boolean(window.fdaiIsPanelDisabled?.(id));
    const links = [
      off("rules") ? null : { label: tShield("거버넌스 정책 규칙 보기", "Open governance rules"), href: "/governance/rules" },
      off("blast-radius") ? null : { label: tShield("영향 범위 분석 보기", "Open impact analysis"), href: "/governance/blast-radius" },
    ].filter(Boolean);
    window.FdaiParts.drawer.open({
      ...spec,
      next: spec.next === null ? null : { ...spec.next, links },
      context: { source_domain: "operations", source_panel: "vulnerability-risk", entity_kind: "azure_resource", ...spec.context },
    }, trigger);
  }

  function openGuardItem(g, item, trigger) {
    const kind = GUARD_KINDS[g.id];
    const cuts = Number(item.cut?.paths_severed || 0);
    guardDrawer({
      title: item.name || guardName(g),
      badge: guardMark(g),
      meta: guardName(g),
      summary: kind?.why ? pairText(kind.why) : shortText(item.alert ? alertBody(item.alert).split(" | ")[0] : tShield(item.cut?.rationale_ko, item.cut?.rationale_en)),
      targets: item.name ? [{ name: item.name, type: typeOf(item.node), sub: [item.group, item.subscription].filter(Boolean).join(" · ") }] : [],
      facts: [
        [tShield("리소스 그룹", "Resource group"), item.group],
        [tShield("구독", "Subscription"), item.subscription],
        isPath(g) ? [tShield("여기를 막으면", "Closing this"), cuts ? tShield(`길 ${count(cuts)}개가 끊김`, `Cuts ${count(cuts)} ${cuts === 1 ? "way" : "ways"}`) : "", tShield("다른 곳을 막는 편이 더 효과가 큽니다", "Another place on the way cuts more")] : null,
        [tShield("기록된 심각도", "Recorded severity"), { critical: tShield("긴급", "Critical"), high: tShield("높음", "High"), medium: tShield("보통", "Medium"), low: tShield("낮음", "Low") }[g.severity]],
      ].filter(Boolean),
      sections: item.path.length > 1 ? [{ title: isPath(g) ? tShield("닿는 순서", "Order of the way") : tShield("연결된 것", "What is linked"), list: item.path.map((name, i) => ({ name: isPath(g) ? `${i + 1}. ${name}` : name })) }] : [],
      next: { text: kind?.todo ? pairText(kind.todo) : tShield("대상의 설정과 최근 변경을 확인하세요.", "Check the settings and recent changes of the target.") },
      refs: [
        [tShield("점검 항목 ID", "Check ID"), /^(?:AP|INV)-/.test(g.id) ? g.id : ""],
        [tShield("제안된 조치 이름", "Proposed action"), item.cut?.recommended_action_type || (item.alert?.proposed_action_types || [])[0]],
        [tShield("대상 리소스 ID", "Target resource ID"), item.node],
        [tShield("원본 설명", "Original text"), item.alert ? alertBody(item.alert) : ""],
      ],
      context: { raw_reason: item.alert ? alertBody(item.alert) : "" },
      ask: tShield(`구독 보안 점검에서 '${item.name}'에 '${guardName(g)}' 문제가 나왔어. 근거와 안전하게 고치는 순서를 설명해 줘.`, `The subscription security check found "${guardName(g)}" on "${item.name}". Explain the evidence and a safe order to fix it.`),
    }, trigger);
  }

  function openGuardGroup(g, trigger) {
    if (g.items.length === 1) return openGuardItem(g, g.items[0], trigger);
    const kind = GUARD_KINDS[g.id];
    const n = g.items.length;
    guardDrawer({
      title: guardName(g),
      badge: guardMark(g),
      meta: tShield(`${count(n)}건`, `${count(n)} items`),
      summary: [kind?.why ? pairText(kind.why) : "", tShield(`같은 문제가 ${count(n)}곳에 있습니다.`, `The same problem is in ${count(n)} places.`)].filter(Boolean),
      sections: [{
        title: tShield("문제가 있는 곳", "Where it is"),
        count: tShield(`${count(n)}곳`, count(n)),
        list: g.items.map((item) => ({ name: item.path.length > 2 && isPath(g) ? `${item.path[0]} → ${item.path[item.path.length - 1]}` : item.name, type: typeOf(item.node), sub: [item.group, item.subscription].filter(Boolean).join(" · "), onOpen: () => openGuardItem(g, item, true) })),
      }],
      next: { text: kind?.todo ? pairText(kind.todo) : "" },
      refs: [[tShield("점검 항목 ID", "Check ID"), /^(?:AP|INV)-/.test(g.id) ? g.id : ""]],
      context: { entity_kind: "policy_evaluation", raw_reason: g.id },
      ask: tShield(`구독 보안 점검의 '${guardName(g)}' 문제가 ${n}곳에 있어. 무엇부터 고치면 되는지 알려 줘.`, `The subscription security check found "${guardName(g)}" in ${n} places. What should be fixed first?`),
    }, trigger);
  }

  function openGuardLinks(ovData, trigger) {
    const links = Array.isArray(ovData.cross_subscription_links) ? ovData.cross_subscription_links : [];
    const total = Math.max(links.length, Number(ovData.cross_subscription_link_count || 0));
    const line = (l) => ({ name: `${l.from_name || "-"} → ${l.to_name || "-"}`, sub: `${l.from_subscription_name || tShield("구독 미확인", "Unknown subscription")} → ${l.to_subscription_name || tShield("구독 미확인", "Unknown subscription")}` });
    const roles = links.filter((l) => l.link_type === "attached_to");
    const rest = links.filter((l) => l.link_type !== "attached_to");
    const num = (n) => tShield(`${count(n)}개`, count(n));
    const paths = crossPathCount(ovData);
    guardDrawer({
      title: tShield("구독 사이의 연결", "Links between subscriptions"),
      badge: paths ? { text: tShield(`공격에 쓰일 길 ${count(paths)}개`, `${count(paths)} ways in`), tone: "sre" } : { text: tShield("공격에 쓰일 길 없음", "No way in"), tone: "live" },
      summary: [
        tShield(`한 구독의 권한이나 네트워크가 다른 구독의 리소스와 이어진 곳이 ${count(total)}개 있습니다.`, `${count(total)} permissions or networks of one subscription lead to a resource in another.`),
        paths ? "" : tShield("그중 중요한 자원까지 닿는 길은 찾지 못했습니다.", "None of them reaches an important resource."),
      ].filter(Boolean),
      sections: [
        roles.length ? { title: tShield("다른 구독의 ID가 가진 역할", "Roles held by an identity of another subscription"), count: num(roles.length), list: roles.map(line) } : null,
        rest.length ? { title: tShield("네트워크와 그 밖의 연결", "Network and other links"), count: num(rest.length), list: rest.map(line) } : null,
      ].filter(Boolean),
      next: { text: tShield("모르는 연결이 있으면 역할 할당이나 네트워크 연결을 지우세요.", "If a link is unknown to you, remove the role assignment or the network link.") },
      context: { raw_reason: "links between subscriptions" },
      ask: tShield("구독 사이의 역할과 네트워크 연결 가운데 확인이 필요한 것을 알려 줘.", "Which roles and network links between subscriptions need a check?"),
    }, trigger);
  }

  function openGuardScope(ovData, trigger) {
    const fresh = Array.isArray(ovData.subscription_freshness) ? ovData.subscription_freshness : [];
    const late = Number(ovData.stale_subscription_count || 0);
    const missing = Number(ovData.missing_subscription_count || 0);
    const notes = coverageNotes(ovData);
    guardDrawer({
      title: tShield("점검한 구독", "Subscriptions checked"),
      badge: late || missing || notes.length ? { text: tShield("일부만 점검", "Partly checked"), tone: "human" } : { text: tShield("모두 점검함", "All checked"), tone: "live" },
      summary: [tShield(`구독 ${count(fresh.length)}개의 리소스와 권한을 읽어 점검했습니다.`, `The resources and permissions of ${count(fresh.length)} subscriptions were checked.`), ...notes],
      facts: [
        [tShield("점검한 리소스", "Resources checked"), Number.isFinite(Number(ovData.total_resources)) ? count(ovData.total_resources) : ""],
        [tShield("수집이 늦은 구독", "Late subscriptions"), tShield(`${count(late)}개`, count(late))],
        [tShield("읽지 못한 구독", "Unread subscriptions"), tShield(`${count(missing)}개`, count(missing))],
      ],
      sections: [{ title: tShield("구독", "Subscriptions"), count: tShield(`${count(fresh.length)}개`, count(fresh.length)), list: fresh.map((s) => ({
        name: s.subscription_name || s.subscription_id || tShield("이름 미확인", "Unknown name"),
        sub: tShield(`리소스 ${count(s.resource_count)}개`, `${count(s.resource_count)} resources`),
        badge: s.status === "fresh" ? { text: tShield("최신", "Up to date"), tone: "live" } : s.status === "stale" ? { text: formatLagDuration(s.freshness_seconds), tone: "human" } : { text: tShield("읽지 못함", "Not read"), tone: "sre" },
      })) }],
      next: late || missing ? { text: tShield("읽지 못한 구독의 읽기 권한과 수집 상태를 확인하세요.", "Check the read permission and the collection of the subscriptions that were not read.") } : null,
      context: { entity_kind: "observer_source" },
      ask: tShield("구독 보안 점검의 수집 상태와 빠진 범위를 알려 줘.", "Tell me the collection state of the subscription security check and what is missing."),
    }, trigger);
  }

  /** The three analyses that run beside the checks. Each says plainly when it has not run. */
  function guardExtras(ovData) {
    const hc = st.hotCausal?.data || st.hotCausal || {};
    const dr = st.dynamicRules?.data || st.dynamicRules || {};
    const hcOn = hc.measurement_status === "measured";
    const drOn = dr.measurement_status === "measured";
    const rules = Array.isArray(dr.rules) ? dr.rules : [];
    const cves = dr.active_hot_cves && typeof dr.active_hot_cves === "object" ? Object.keys(dr.active_hot_cves) : [];
    const ruleState = (r) => ({ active: [tShield("사용 중", "In use"), "live"], shadow: [tShield("지켜보는 중", "Watching"), "human"], auto_demoted: [tShield("오탐으로 내림", "Demoted"), "neutral"], rejected: [tShield("중지", "Stopped"), "neutral"] }[String(r.status || "shadow").toLowerCase()] || [tShield("지켜보는 중", "Watching"), "human"]);
    const onto = (ovData.subscriptions || []).map((s) => s.ontology_causal_hot).filter((o) => o && typeof o === "object");
    const waiting = tShield("아직 실행된 결과가 없습니다", "No result yet");
    const pii = Number(hc.total_pii_exfiltration_findings || 0);
    const none = { text: tShield("미측정", "Not measured"), tone: "neutral" };
    return [
      {
        name: tShield("앞으로 위험해질 수 있는 곳 · 개인정보 유출 점검", "Possible future risks and personal data leaks"),
        sub: hcOn ? tShield(`미리 본 신호 ${count(hc.total_predictions)}건 · 확인 ${count(hc.total_probe_confirmed)}건 · 개인정보 노출 ${count(pii)}건`, `${count(hc.total_predictions)} early signals · ${count(hc.total_probe_confirmed)} confirmed · ${count(pii)} personal data findings`) : waiting,
        mark: hcOn ? { text: pii ? tShield("확인 필요", "To check") : tShield("이상 없음", "Clear"), tone: pii ? "sre" : "live" } : none,
        attr: "hot-causal",
        open: (t, self) => guardDrawer({
          title: self.name,
          badge: self.mark,
          summary: hcOn ? tShield(`구독 ${count(hc.subscription_count)}개에서 개인정보 유출 방식 ${count(hc.pii_exfiltration_patterns_total)}가지를 점검했습니다.`, `${count(hc.pii_exfiltration_patterns_total)} ways to leak personal data were checked in ${count(hc.subscription_count)} subscriptions.`) : [waiting + ".", tShield("문제가 없다는 뜻이 아닙니다.", "This does not mean that nothing is wrong.")],
          facts: hcOn ? [
            [tShield("미리 본 신호", "Early signals"), count(hc.total_predictions)],
            [tShield("확인된 신호", "Confirmed"), count(hc.total_probe_confirmed)],
            [tShield("아닌 것으로 확인", "Dismissed"), count(hc.total_probe_falsified)],
            [tShield("개인정보 노출", "Personal data findings"), count(pii)],
            [tShield("남은 확인 계획", "Checks planned"), count(hc.total_probes_planned)],
          ] : [],
          next: hcOn && !pii && !Number(hc.total_probe_confirmed) ? null : { text: hcOn ? tShield("확인된 신호의 대상부터 접근 권한을 확인하세요.", "Start with the access permissions of the confirmed targets.") : tShield("구독 수집이 끝나면 자동으로 실행됩니다.", "It runs by itself after the subscriptions are collected.") },
          context: { entity_kind: "capability" },
          ask: tShield("구독 보안의 사전 위험 분석과 개인정보 유출 점검 상태를 요약해 줘.", "Summarize the early risk analysis and the personal data leak check."),
        }, t),
      },
      {
        name: tShield("새 위협에 맞춰 만든 규칙", "Rules made for new threats"),
        sub: drOn ? tShield(`규칙 ${count(rules.length)}개 · 72시간 안에 살펴볼 CVE ${count(cves.length)}개`, `${count(rules.length)} rules · ${count(cves.length)} CVEs to look at within 72 hours`) : waiting,
        mark: drOn ? { text: tShield("동작 중", "Running"), tone: "live" } : none,
        attr: "dynamic-rules",
        open: (t, self) => guardDrawer({
          title: self.name,
          badge: self.mark,
          summary: drOn ? tShield("새 규칙은 먼저 지켜보기만 하고, 담당자가 승인한 뒤에 사용합니다.", "A new rule only watches first. It is used after a person approves it.") : [waiting + ".", tShield("위협 정보를 받으면 새 규칙과 살펴볼 CVE가 여기에 나옵니다.", "New rules and CVEs appear here once threat information is received.")],
          sections: drOn ? [
            { title: tShield("규칙", "Rules"), count: count(rules.length), list: rules.map((r) => ({ name: tShield(r.title_ko || r.title_en || r.pattern_id, r.title_en || r.pattern_id), badge: { text: ruleState(r)[0], tone: ruleState(r)[1] } })), empty: tShield("새로 만든 규칙이 없습니다.", "No new rules.") },
            { title: tShield("72시간 안에 살펴볼 CVE", "CVEs to look at within 72 hours"), count: count(cves.length), list: cves.map((c) => ({ name: c })), empty: tShield("없습니다.", "None.") },
          ] : [],
          next: drOn && !cves.length ? null : { text: drOn ? tShield("쓰고 있는 제품의 CVE인지 확인하세요.", "Check whether the CVEs affect the products you use.") : tShield("위협 정보 수집이 켜져 있는지 확인하세요.", "Check that threat information is collected.") },
          context: { entity_kind: "rule" },
          ask: tShield("위협 정보로 만든 보안 규칙의 상태와 사용 절차를 설명해 줘.", "Explain the rules made from threat information and how they are put to use."),
        }, t),
      },
      onto.length ? {
        name: tShield("리소스 관계로 찾은 우선 조치", "First actions from the resource map"),
        sub: tShield(`리소스 ${count(ovData.total_distilled_ontology_entities ?? onto.reduce((n, o) => n + Number(o.entities_count || 0), 0))}개의 관계를 살펴봄`, `Relations of ${count(ovData.total_distilled_ontology_entities ?? onto.reduce((n, o) => n + Number(o.entities_count || 0), 0))} resources checked`),
        mark: onto.some((o) => o.hot_awareness_ignited) ? { text: tShield("확인 필요", "To check"), tone: "sre" } : { text: tShield("이상 없음", "Clear"), tone: "live" },
        attr: "ontology",
        open: (t, self) => guardDrawer({
          title: self.name,
          badge: self.mark,
          summary: tShield("리소스의 연결 관계를 따라가며, 하나를 고쳤을 때 위험이 가장 많이 줄어드는 곳을 찾습니다. 직접 바꾸지는 않습니다.", "It follows the links between resources and looks for the single change that lowers the risk most. It changes nothing by itself."),
          facts: [[tShield("살펴본 구독", "Subscriptions"), count(onto.length)]],
          refs: onto.flatMap((o) => (o.rung3_top_interventions || []).slice(0, 3).map((x) => [tShield("제안된 조치 이름", "Proposed action"), x.action_kind])),
          next: { text: tShield("위 목록의 항목부터 처리하세요.", "Start with the items in the list above.") },
          context: { entity_kind: "capability" },
          ask: tShield("구독 보안에서 리소스 관계로 찾은 우선 조치를 설명해 줘.", "Explain the first actions found from the resource map."),
        }, t),
      } : null,
    ].filter(Boolean);
  }

  function openGuardCheck(sig, trigger) {
    const kind = GUARD_KINDS[sig.id];
    const found = guardGroups().find((g) => g.id === sig.id);
    guardDrawer({
      title: kind ? pairText(kind.name) : shortText(tShield(sig.title_ko || sig.title_en, sig.title_en || sig.title_ko)),
      badge: found ? { text: tShield(`찾은 곳 ${count(found.items.length)}개`, `Found in ${count(found.items.length)} places`), tone: "sre" } : { text: tShield("찾은 것 없음", "Nothing found"), tone: "neutral" },
      summary: [kind?.why ? pairText(kind.why) : shortText(tShield(sig.title_ko || sig.title_en, sig.title_en || sig.title_ko)), tShield("FDAI가 점검하는 공격 방식의 설명입니다.", "This describes one kind of attack that FDAI checks for.")],
      sections: found ? [{ title: tShield("문제가 있는 곳", "Where it is"), list: found.items.map((item) => ({ name: item.name, type: typeOf(item.node), sub: item.group, onOpen: () => openGuardItem(found, item, true) })) }] : [],
      next: found ? { text: pairText(kind?.todo) } : null,
      refs: [[tShield("점검 항목 ID", "Check ID"), sig.id], [tShield("제안된 조치 이름", "Proposed action"), sig.recommended_action_type], [tShield("공격 기법 (MITRE ATT&CK)", "Attack technique (MITRE ATT&CK)"), (sig.mitre_techniques || []).join(", ")]],
      context: { entity_kind: "rule", raw_reason: sig.id },
      ask: tShield(`구독 보안 점검 항목 ${sig.id}의 탐지 조건과 막는 방법을 설명해 줘.`, `Explain what the subscription security check ${sig.id} looks for and how to block it.`),
    }, trigger);
  }

  function mountGuardView(host) {
    const parts = window.FdaiParts;
    const make = (tag, cls, ...kids) => {
      const node = document.createElement(tag);
      if (cls) node.className = cls;
      node.append(...kids.filter((k) => k !== null && k !== undefined && k !== ""));
      return node;
    };
    const ovData = st.overview?.data || st.overview || {};
    const measured = ovData.measurement_status === "measured";
    const refresh = parts.button({ label: tShield("새로고침", "Refresh"), onClick: refreshAll });
    refresh.classList.add("is-end");
    refresh.setAttribute("data-shield-refresh", "");
    const body = (node) => make("div", "fp-card-body", node);
    if (!measured) {
      const waiting = !st.loaded;
      host.replaceChildren(parts.card({
        title: tShield("먼저 막을 곳", "What to close first"),
        body: body(waiting
          ? parts.loading(5, tShield("구독 보안 점검 결과를 읽는 중", "Reading the subscription security check"))
          : parts.state("unavailable", {
            title: tShield("아직 점검한 결과가 없습니다", "No check result yet"),
            text: tShield("문제가 없다는 뜻이 아닙니다. 구독의 리소스와 권한을 읽으면 결과가 나옵니다.", "This does not mean that nothing is wrong. Results appear after the resources and permissions are read."),
            onRetry: refreshAll,
          })),
      }));
      return;
    }
    const groups = guardGroups();
    const paths = groups.filter(isPath).reduce((n, g) => n + g.items.length, 0);
    const settings = groups.filter((g) => !isPath(g)).reduce((n, g) => n + g.items.length, 0);
    const links = Number(ovData.cross_subscription_link_count || 0);
    const fresh = Array.isArray(ovData.subscription_freshness) ? ovData.subscription_freshness : [];
    const gaps = Number(ovData.stale_subscription_count || 0) + Number(ovData.missing_subscription_count || 0) + coverageNotes(ovData).length;
    const toList = () => document.getElementById("vrGuardList")?.scrollIntoView({ block: "start", behavior: "smooth" });
    const figures = parts.figures([
      { label: tShield("중요 자원까지 닿는 길", "Ways to an important resource"), value: paths, note: paths ? tShield("먼저 막으세요", "Close these first") : tShield("찾은 것 없음", "None found"), alert: paths > 0, onOpen: paths ? toList : undefined },
      { label: tShield("보완할 보호 설정", "Settings to improve"), value: settings, note: settings ? tShield("바로 뚫린다는 뜻은 아님", "Not an open door by itself") : tShield("찾은 것 없음", "None found"), onOpen: settings ? toList : undefined },
      { label: tShield("구독 사이의 연결", "Links between subscriptions"), value: links, note: links ? tShield("모르는 연결인지 확인", "Check for unknown links") : tShield("없음", "None"), onOpen: links ? (t) => openGuardLinks(ovData, t) : undefined },
      { label: tShield("점검한 구독", "Subscriptions checked"), value: Math.max(fresh.length, Number(ovData.subscription_count || 0)), note: gaps ? tShield("일부는 다 읽지 못함", "Some were not read completely") : tShield(`리소스 ${count(ovData.total_resources)}개`, `${count(ovData.total_resources)} resources`), alert: gaps > 0, onOpen: (t) => openGuardScope(ovData, t) },
    ]);
    const mark = (box, attr, keys) => {
      box.querySelectorAll(".fp-row").forEach((row, i) => row.setAttribute(attr, keys[i]));
      return box;
    };
    const list = groups.length
      ? mark(parts.list(groups.map((g) => {
        const m = guardMark(g);
        const kind = GUARD_KINDS[g.id];
        return { badge: parts.badge(m.text, m.tone), title: guardName(g), sub: kind?.why ? pairText(kind.why) : "", end: tShield(`${count(g.items.length)}곳`, `${count(g.items.length)} ${g.items.length === 1 ? "place" : "places"}`), onOpen: (t) => openGuardGroup(g, t) };
      })), "data-shield-group", groups.map((g) => g.id))
      : parts.state("empty", { title: gaps ? tShield("읽은 범위에서는 막을 곳이 없습니다", "Nothing to close in the part that was read") : tShield("막을 곳이 없습니다", "Nothing to close") });
    const card = parts.card({
      title: tShield("먼저 막을 곳", "What to close first"),
      count: groups.length ? tShield(`${count(paths + settings)}곳 · ${count(groups.length)}가지`, `${count(paths + settings)} places · ${count(groups.length)} kinds`) : "",
      body: body(list),
    });
    card.id = "vrGuardList";
    card.querySelector(".fp-card-head").append(refresh);
    const extras = guardExtras(ovData);
    const extraCard = parts.card({
      title: tShield("함께 하는 분석", "Other analyses"),
      body: body(mark(parts.list(extras.map((x) => ({ badge: parts.badge(x.mark.text, x.mark.tone), title: x.name, sub: x.sub, onOpen: (t) => x.open(t, x) }))), "data-shield-extra", extras.map((x) => x.attr))),
    });
    const sigs = st.catalog?.catalog?.signatures || [];
    const fold = make("details", "ops-fold", make("summary", "", tShield(`점검하는 공격 방식 ${count(sigs.length)}가지`, `${count(sigs.length)} kinds of attack that are checked`)),
      make("p", "ops-note", tShield("찾은 문제의 수가 아니라, FDAI가 살펴보는 항목의 목록입니다.", "This is the list of what FDAI looks for, not the number of problems.")),
      parts.list(sigs.map((s) => ({ title: GUARD_KINDS[s.id] ? pairText(GUARD_KINDS[s.id].name) : shortText(tShield(s.title_ko || s.title_en, s.title_en || s.title_ko)), onOpen: (t) => openGuardCheck(s, t) }))));
    fold.open = st.catalogExpanded;
    fold.addEventListener("toggle", () => { st.catalogExpanded = fold.open; });
    host.replaceChildren(figures, card, extraCard, ...(sigs.length ? [fold] : []), make("p", "ops-note", tShield("FDAI는 결과를 알려 주기만 하며, 담당자가 승인하기 전에는 리소스를 바꾸지 않습니다.", "FDAI only reports. It changes no resource before a person approves.")));
  }

  /** The first places to close, for a screen about something else. The whole check has its own screen. */
  function mountGuardSummary(host) {
    const parts = window.FdaiParts;
    const ovData = st.overview?.data || st.overview || {};
    const title = tShield("구독에서 먼저 막을 곳", "What to close first in the subscriptions");
    const body = (...nodes) => {
      const box = document.createElement("div");
      box.className = "fp-card-body";
      box.append(...nodes);
      return box;
    };
    const line = (text) => {
      const p = document.createElement("p");
      p.className = "ops-note";
      p.style.marginBottom = "10px";
      p.textContent = text;
      return p;
    };
    if (ovData.measurement_status !== "measured") {
      host.replaceChildren(parts.card({ title, body: body(st.loaded
        ? parts.state("unavailable", { title: tShield("아직 보안을 점검한 결과가 없습니다", "No security check result yet"), text: tShield("문제가 없다는 뜻이 아닙니다.", "This does not mean that nothing is wrong."), onRetry: refreshAll })
        : parts.loading(3, tShield("구독 보안 점검 결과를 읽는 중", "Reading the subscription security check"))) }));
      return;
    }
    const groups = guardGroups();
    const shown = groups.slice(0, 3);
    const places = groups.reduce((n, g) => n + g.items.length, 0);
    const list = shown.length
      ? parts.list(shown.map((g) => {
        const m = guardMark(g);
        const kind = GUARD_KINDS[g.id];
        return { badge: parts.badge(m.text, m.tone), title: guardName(g), sub: kind?.why ? pairText(kind.why) : "", end: tShield(`${count(g.items.length)}곳`, `${count(g.items.length)} ${g.items.length === 1 ? "place" : "places"}`), onOpen: (t) => openGuardGroup(g, t) };
      }))
      : parts.state("empty", { title: tShield("읽은 범위에서는 막을 곳이 없습니다", "Nothing to close in the part that was read") });
    const card = parts.card({
      title,
      count: places ? tShield(`${count(places)}곳 · ${count(groups.length)}가지`, `${count(places)} places · ${count(groups.length)} kinds`) : "",
      body: body(line(tShield("위의 승인 요청과는 별개로, FDAI가 구독의 권한과 네트워크를 점검해 찾은 위험입니다.", "Apart from the requests above: risks that FDAI found in the permissions and networks of the subscriptions.")), list),
    });
    const all = document.createElement("a");
    all.className = "cs-btn is-end";
    all.href = "/operations/vulnerability-risk?view=shield";
    all.setAttribute("data-action-surface", "navigate");
    all.textContent = groups.length > shown.length ? tShield(`${count(groups.length)}가지 모두 보기`, `See all ${count(groups.length)}`) : tShield("점검 화면 열기", "Open the check");
    card.querySelector(".fp-card-head").append(all);
    host.replaceChildren(card);
  }

  function mountIntoVisiblePanels() {
    ensureStyles();
    const panels = document.querySelectorAll(".panel-view[data-panel-id]");
    panels.forEach((panel) => {
      const pid = panel.getAttribute("data-panel-id") || "";
      if (!TARGET_PANELS.has(pid)) return;
      const mountTarget = pid === "vulnerability-risk"
        ? (panel.querySelector("#vrViewPaneShield") || panel)
        : panel;
      let host = panel.querySelector("[data-fdai-subscription-shield]");
      if (!host) {
        host = document.createElement("section");
        host.className = "fdai-shield-card";
        host.setAttribute("data-fdai-subscription-shield", pid);
        host.setAttribute("aria-label", "구독 보안 가드 공격 경로 및 핵심 차단점");
        mountTarget.appendChild(host);
      } else if (host.parentElement !== mountTarget) {
        mountTarget.appendChild(host);
      }
      if (pid === "vulnerability-risk" && window.FdaiParts) {
        host.className = "fp-stack";
        host.setAttribute("aria-label", tShield("구독 보안 점검", "Subscription security check"));
        mountGuardView(host);
      } else if (pid === "hil-queue" && window.FdaiParts) {
        host.className = "fp-stack";
        host.setAttribute("aria-label", tShield("구독 보안 점검", "Subscription security check"));
        // Without its own screen, the whole check stays here.
        if (window.fdaiIsPanelDisabled?.("vulnerability-risk")) mountGuardView(host);
        else mountGuardSummary(host);
      } else {
        host.innerHTML = renderCardHtml();
      }
    });
    syncShieldTabBadge();
  }

  // For a screen that draws the same data itself, so that it does not read it a second time.
  // Waits for the read in progress. `null` when nothing was read, or an answer is missing or not
  // measured; the screen then asks on its own.
  async function readAnswers() {
    let shared = null;
    let answers = null;
    while (shared !== st.shared) {
      shared = st.shared;
      answers = await shared;
    }
    if (!answers) return null;
    const [ov, cp, al] = answers.map((answer) => answer?.data || answer || {});
    if (ov.measurement_status !== "measured" || !Array.isArray(cp.choke_points) || !Array.isArray(al.alerts)) return null;
    return {
      ...ov,
      choke_points: cp.choke_points,
      choke_point_count: cp.choke_point_count ?? ov.choke_point_count,
      alerts: al.alerts,
      alert_count: al.alert_count ?? ov.alert_count,
    };
  }
  window.fdaiSubscriptionShieldAnswers = readAnswers;

  async function refreshAll() {
    // These reads belong to the vulnerability panel; an edition without it answers 403 every time.
    const shieldOff = Boolean(window.fdaiIsPanelDisabled?.("vulnerability-risk"));
    const readShield = (url, key) => (shieldOff ? Promise.resolve(null) : fetchJson(url, key));
    st.loading += 1;
    const reads = [
      readShield("/api/v1/subscription-shield/overview", "ov"),
      readShield("/api/v1/subscription-shield/choke-points", "cp"),
      fetchJson("/api/v1/subscription-shield/inbox-alerts", "al"),
    ];
    st.shared = Promise.all(reads);
    const [cat, ov, cp, al, hc, dr] = await Promise.all([
      st.catalog ? Promise.resolve(st.catalog) : readShield("/api/v1/subscription-shield/catalog", "cat"),
      ...reads,
      readShield("/api/v1/subscription-shield/hot-causal", "hc"),
      fetchJson("/api/v1/subscription-shield/threat-intel/dynamic-rules", "ti"),
    ]);
    st.loading -= 1;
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
    if (btn) {
      const action = btn.getAttribute("data-shield-action");
      if (action === "toggle-catalog") {
        st.catalogExpanded = !st.catalogExpanded;
        mountIntoVisiblePanels();
      } else if (action === "refresh") {
        refreshAll();
      }
      return;
    }
    const detailCard = ev.target && ev.target.closest && ev.target.closest("[data-shield-detail]");
    if (detailCard) {
      openShieldDetailDrawer(detailCard.getAttribute("data-shield-detail"), detailCard);
    }
  });
  document.addEventListener("keydown", (ev) => {
    if (ev.key !== "Enter" && ev.key !== " ") return;
    const detailCard = ev.target && ev.target.closest && ev.target.closest("[data-shield-detail]");
    if (!detailCard) return;
    ev.preventDefault();
    openShieldDetailDrawer(detailCard.getAttribute("data-shield-detail"), detailCard);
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
    if (!st.loaded && !st.loading) {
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

  document.addEventListener("fdai:i18n-ready", () => { if (st.loaded) mountIntoVisiblePanels(); });

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", init, { once: true });
  } else {
    init();
  }
})();
