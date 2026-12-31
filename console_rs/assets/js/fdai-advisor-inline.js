// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/* Azure recommendations inside the existing screens: the score on the dashboard, the areas on the results
 * screen, the savings on the cost screens, and one detail drawer. The operating rules screen owns the full list
 * and every decision about a recommendation, so the drawer leads there.
 */
(function () {
  "use strict";

  const st = {
    rg: "all",
    riTerm: "P3Y",
    riLookback: 30,
    inFlight: new Map(),
    overview: null,
    score: null,
    simSelected: new Set(),
    lastConfig: null,
  };

  const esc = (s) =>
    String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", "\"": "&quot;", "'": "&#39;" }[c]));
  // <adv-display-labels>
  const ADV_LABELS_KO = {
    cost: "비용", reliability: "신뢰성", security: "보안", performance: "성능", operational_excellence: "운영 우수성",
    network_and_encryption: "네트워크 · 암호화", availability_zones: "가용성 영역", data_protection: "데이터 보호",
    service_retirement: "서비스 지원 종료", ai_and_identity_governance: "AI · ID 거버넌스", orphan_cleanup: "미사용 리소스 정리",
    observability: "관측성", networking: "네트워크", commitments: "사용량 약정", supply_chain: "공급망",
    storage_and_registry: "스토리지 · 레지스트리", right_sizing: "크기 최적화", network_resilience: "네트워크 복원력",
    monitoring_and_alerts: "모니터링 · 알림", identity_and_compute: "ID · 컴퓨트", governance_and_tagging: "거버넌스 · 태그",
    backup_and_dr: "백업 · 재해 복구", autoscaling: "자동 확장", ai_finops: "AI 비용 관리",
    zero_downtime: "중단 없음", low_risk_network_cutover: "짧은 네트워크 전환", restart_required: "재시작 필요", redeploy_required: "재배포 필요",
  };
  /* Unknown codes stay readable instead of showing the raw snake_case value. */
  function advLabel(code) {
    const key = String(code || "").trim();
    return ADV_LABELS_KO[key.toLowerCase()] || key.replace(/_/g, " ") || "미지정";
  }
  function advLocalTime(iso) {
    const d = new Date(String(iso || ""));
    if (!iso || Number.isNaN(d.getTime())) return "미측정";
    const pad = (n) => String(n).padStart(2, "0");
    return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
  }
  /* A date that already passed reads as overdue, never as a negative countdown. */
  function retirementLabel(daysLeft) {
    const days = Math.trunc(Number(daysLeft));
    if (days < 0) return [`${-days}일 지남`, `${-days} days ago`];
    return days === 0 ? ["오늘", "Today"] : [`${days}일 남음`, `${days} days left`];
  }
  // </adv-display-labels>
  // <adv-service-health>
  const SH_STATE_TEXT = {
    measured: ["측정됨", "Measured"],
    stale: ["갱신 지연", "Out of date"],
    degraded: ["일부 누락", "Partly missing"],
    "not-measured": ["미측정", "Not measured"],
  };
  function serviceHealthStateText(state, lang) {
    const pair = SH_STATE_TEXT[state] || SH_STATE_TEXT["not-measured"];
    return pair[lang === "en" ? 1 : 0];
  }
  /* Events arrive ordered by the API. The note stays for every state so an empty list is never read as healthy. */
  function serviceHealthSection(data, lang) {
    const status = data?.service_health_status;
    if (!status) return "";
    const en = lang === "en";
    const pick = (ko, english) => (en ? english : ko);
    const events = data.service_health_events || [];
    const when = (iso) => (iso ? advLocalTime(iso) : "-");
    /* Azure does not always say which resources are affected. That is not "none". */
    const affects = (e) => {
      const known = Number(e.affected?.resource_count) || 0;
      const subs = (e.subscriptions || []).length;
      return [
        pick(`구독 ${subs}개`, `${subs} ${subs === 1 ? "subscription" : "subscriptions"}`),
        known ? pick(`리소스 ${known}개`, `${known} ${known === 1 ? "resource" : "resources"}`) : pick("리소스는 알 수 없음", "resources not known"),
      ].join(" · ");
    };
    const rows = events.map((e) => `
      <tr>
        <td><span class="adv-pill">${esc(en ? e.type_label_en : e.type_label_ko)}</span></td>
        <td>${esc(e.title || pick("제목 기록 없음", "Title not recorded"))}<div class="cell-muted">${esc(e.event_id)}</div></td>
        <td>${esc(affects(e))}</td>
        <td>${esc(when(e.impact_start_time))}</td>
        <td>${esc(when(e.observed_at))}</td>
      </tr>`).join("");
    const hidden = Math.max(0, Number(status.active_count || 0) - events.length);
    return `
      <section class="gov-visual-summary" data-adv-service-health data-i18n-skip aria-label="Azure Service Health">
        <div class="gov-visual-summary-head">
          <div class="gov-visual-summary-meta">
            <span><strong>Azure Service Health</strong></span>
            <span>${esc(serviceHealthStateText(status.state, lang))}</span>
            <span>${esc(pick("마지막 전체 조회", "Last complete read"))} ${esc(when(status.last_complete_read_at))}</span>
          </div>
        </div>
        ${rows ? `<div class="adv-inline-table-wrap">
          <table class="adv-inline-table">
            <thead><tr><th>${esc(pick("유형", "Type"))}</th><th>${esc(pick("제목", "Title"))}</th><th>${esc(pick("영향 범위", "Affects"))}</th><th>${esc(pick("영향 시작", "Impact start"))}</th><th>${esc(pick("마지막 확인", "Last observed"))}</th></tr></thead>
            <tbody>${rows}</tbody>
          </table>
        </div>` : ""}
        ${hidden ? `<div class="cell-muted">${esc(pick(`표시하지 않은 이벤트 ${hidden}건`, `${hidden} more not listed`))}</div>` : ""}
        <div class="gov-adv-note-line">${esc(en ? status.message : status.message_ko)}</div>
      </section>`;
  }
  // </adv-service-health>
  const currentLang = () => (document.documentElement.lang === "en" ? "en" : "ko");
  // fdai-ignore: fdai-ql/client-dom-sink-unsafe reason=serviceHealthSection escapes every value with esc
  window.addEventListener("fdai:locale-change", () => {
    const el = document.querySelector("[data-adv-service-health]");
    if (el && st.overview) el.outerHTML = serviceHealthSection(st.overview, currentLang()); // fdai-ignore: fdai-ql/client-dom-sink-unsafe reason=serviceHealthSection escapes every value with esc
  });
  const fmtUsd = (n) => (n && n > 0 ? "$" + Number(n).toLocaleString("en-US") : "-");

  function advShowError(msg) {
    let host = document.getElementById("advInlineErrorToast");
    if (!host) {
      host = document.createElement("div");
      host.id = "advInlineErrorToast";
      host.setAttribute("role", "alert");
      host.setAttribute("aria-live", "assertive");
      host.style.cssText =
        "position:fixed;bottom:18px;right:18px;z-index:160;max-width:440px;padding:10px 14px;border:1px solid var(--sig-sec);border-radius:8px;background:var(--cs-card);color:var(--cs-text);box-shadow:var(--cs-shadow-lg);font-size:12.5px;display:flex;gap:10px;align-items:center;justify-content:space-between;";
      document.body.appendChild(host);
    }
    host.hidden = false;
    host.innerHTML = `<span><strong style="color:var(--sig-sec-text);">불러오지 못했습니다.</strong> ${esc(msg)}</span><button type="button" class="cs-btn cs-btn-sm" id="advErrCloseBtn">닫기</button>`;
    document.getElementById("advErrCloseBtn")?.addEventListener("click", () => {
      host.hidden = true;
    });
  }

  /** The server sends each rule name in Korean and English, so English mode never guesses one. */
  function registerEnglishTitles(value, found) {
    const pairs = found || {};
    if (value && typeof value === "object") {
      if (value.title_ko && value.title_en) pairs[value.title_ko] = value.title_en;
      Object.values(value).forEach((v) => registerEnglishTitles(v, pairs));
    }
    if (!found && Object.keys(pairs).length) window.fdaiV1I18n?.registerCatalog?.(pairs);
  }

  async function fetchJson(url, opts, slotKey) {
    const key = slotKey || url.split("?")[0];
    if (!opts || !opts.method || opts.method === "GET") {
      const prev = st.inFlight.get(key);
      if (prev) {
        try { prev.abort(); } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("advisor", _e); }
      }
    }
    const ctrl = new AbortController();
    st.inFlight.set(key, ctrl);
    try {
      const res = await fetch(url, Object.assign({}, opts || {}, { signal: ctrl.signal }));
      const ct = res.headers.get("content-type") || "";
      const data = ct.includes("application/json") ? await res.json() : { error: await res.text() };
      if (!res.ok) {
        const msg = data?.error || `HTTP ${res.status}`;
        advShowError(msg);
        throw new Error(msg);
      }
      registerEnglishTitles(data);
      return data;
    } catch (err) {
      if (err && err.name === "AbortError") return null;
      advShowError(err?.message || "네트워크 오류가 발생했습니다.");
      return null;
    } finally {
      if (st.inFlight.get(key) === ctrl) st.inFlight.delete(key);
    }
  }

  const LINK = "advisor:";
  /** The item that the address asks for. The operating rules screen opens it in its own list. */
  function linkedRule() {
    const sp = new URLSearchParams(location.search || "");
    const item = sp.get("item") || "";
    return activePanelId() === "rules" ? "" : sp.get("adv_rule") || (item.startsWith(LINK) ? item.slice(LINK.length) : "");
  }

  const tx = (ko, en) => window.FdaiParts.tx(ko, en);
  const said = (text) => tx(String(text || ""), "") || window.fdaiV1I18n?.translate?.(String(text || "")) || String(text || "");
  const AREAS = {
    cost: ["비용", "Cost"], security: ["보안", "Security"], reliability: ["안정성", "Reliability"],
    operational_excellence: ["운영", "Operations"], performance: ["성능", "Performance"],
  };
  const areaName = (key) => (AREAS[key] ? tx(...AREAS[key]) : advLabel(key));
  const DOWNTIME = {
    zero_downtime: ["없음", "None"], low_risk_network_cutover: ["네트워크를 바꾸는 동안 잠깐", "Briefly, while the network changes"],
    restart_required: ["다시 시작하는 동안", "During the restart"], redeploy_required: ["다시 배포하는 동안", "During the redeployment"],
  };
  const COST_EFFECT = { no_cost_impact: ["추가 비용 없음", "No extra cost"], low: ["비용이 조금 늘어남", "Slightly higher cost"], medium: ["비용이 늘어남", "Higher cost"], high: ["비용이 많이 늘어남", "Much higher cost"] };
  const points = (rule) => Math.round(Number(rule.potential_score_increase_pct) || 0);
  const gainText = (rule) => (points(rule) > 0 ? tx(`${areaName(rule.pillar)} 점수 +${points(rule)}점`, `${areaName(rule.pillar)} score +${points(rule)}`) : "");
  const countText = (n) => tx(`리소스 ${Number(n || 0).toLocaleString()}개`, `${Number(n || 0).toLocaleString()} ${Number(n) === 1 ? "resource" : "resources"}`);
  const rulesHref = (id) => `/governance/rules?tab=adv${id ? `&item=${encodeURIComponent(id)}` : ""}`;
  /** A purchase or a smaller size saves money. What was not calculated is never shown as "no effect". */
  function costText(rule) {
    if (rule.total_yearly_savings_usd > 0) return tx(`1년에 ${fmtUsd(rule.total_yearly_savings_usd)} 절감 예상`, `Saves about ${fmtUsd(rule.total_yearly_savings_usd)} a year`);
    if (rule.pillar === "cost") return tx("절감액 미측정", "Savings not measured");
    return COST_EFFECT[rule.cost_implication_tier] ? tx(...COST_EFFECT[rule.cost_implication_tier]) : "";
  }

  const ADV_LINK_KO = {
    contains: ["포함하는 리소스", "속해 있는 곳"], attached_to: ["붙어 있는 대상", "여기에 붙은 리소스"], depends_on: ["필요로 하는 리소스", "이 리소스를 쓰는 곳"],
    emits_to: ["로그를 보내는 곳", "로그를 보내 오는 곳"], authorization_targets: ["권한 대상", "이 리소스에 준 권한"],
    change_targets_resource: ["변경한 대상", "변경 기록"], cost_observation_targets_resource: ["비용 대상", "비용 기록"],
    resource_classified_as: ["리소스 분류", "이 분류의 리소스"], evidence_supports_hypothesis: ["뒷받침하는 원인 후보", "뒷받침하는 근거"],
    evidence_refutes_hypothesis: ["맞지 않는 원인 후보", "맞지 않는 근거"],
  };
  /* Evidence keys worth reading: h = present or missing, b = on or off, v = the recorded value.
     The reservation term and the look-back days are settings that no calculation uses, so they are left out. */
  const ADV_EVIDENCE_KO = {
    has_alert_or_action_group: ["알림 규칙 또는 알림 그룹", "h"], has_env_tag: ["환경 태그", "h"], has_workload_tag: ["업무 태그", "h"], tag_count: ["태그 수", "v"],
    has_nat_gateway: ["NAT Gateway 연결", "h"], hasPrivateEndpoint: ["Private Endpoint 연결", "h"], health_probe_detected: ["상태 확인(Health Probe)", "h"],
    appInsightsConfiguration_present: ["Application Insights 연결", "h"], dcr_in_same_rg: ["같은 리소스 그룹의 데이터 수집 규칙(DCR)", "h"], wafPolicyLinked: ["WAF 정책 연결", "h"],
    has_shutdown_schedule: ["자동 종료 예약", "h"], enableAcceleratedNetworking: ["가속 네트워킹", "b"], enableAutoScaling: ["자동 확장", "b"],
    retention_policy_enabled: ["보존 정책", "b"], blob_soft_delete_enabled: ["Blob 일시 삭제", "b"], encryption_at_host_enabled: ["호스트 암호화", "b"],
    zone_redundant: ["영역 중복", "b"], zoneRedundant: ["영역 중복", "b"], zrs_redundant: ["영역 중복 저장(ZRS)", "b"], adminUserEnabled: ["관리자 계정 로그인", "b"],
    allowInsecure: ["암호화하지 않은 HTTP 허용", "b"], externalIngress: ["외부 공개 접속", "b"], vnetInternal: ["내부 전용 네트워크", "b"], httpsOnly: ["HTTPS만 허용", "b"],
    diagnosticSettingsEnabled: ["진단 로그", "b"], publicNetworkAccess: ["공용 네트워크 접근", "v"], networkAccessPolicy: ["네트워크 접근 정책", "v"],
    identity_type: ["관리 ID", "v"], zones: ["가용성 영역", "v"], disk_zones: ["디스크의 가용성 영역", "v"], attached_vm_zones: ["VM의 가용성 영역", "v"], attached_vm: ["연결된 VM", "v"],
    disk_state: ["디스크 상태", "v"], disk_size_gb: ["디스크 크기", "v", " GB"], sku: ["요금 등급", "v"], sku_name: ["요금 등급", "v"], sku_tier: ["요금 등급", "v"], vmSize: ["VM 크기", "v"], count: ["노드 수", "v"],
    power_state: ["전원 상태", "v"], availability_state: ["전원 상태", "v"],
    configured_low_cpu_threshold_p95: ["CPU 사용률이 낮다고 보는 기준", "v", "%"],
    capacity_tpm_k: ["분당 토큰 한도", "v", "K"], model_name: ["모델", "v"], retentionInDays: ["보존 기간", "v", "일"], retention_days: ["보존 기간", "v", "일"],
    minimalTlsVersion: ["최소 TLS 버전", "v"], minTlsVersion: ["최소 TLS 버전", "v"], minimumTlsVersion: ["최소 TLS 버전", "v"], ftpsState: ["FTP 허용 상태", "v"],
    immutabilityState: ["백업 잠금", "v"], softDeleteState: ["일시 삭제", "v"], retirement_date: ["지원 종료일", "v"], replacement: ["바꿀 대상", "v"], access_tier: ["저장 등급", "v"], addressPrefix: ["주소 범위", "v"],
  };
  const ADV_VALUE_KO = {
    unavailable: "확인할 수 없음", enabled: "켜짐", disabled: "꺼짐", on: "켜짐", off: "꺼짐", none: "없음", none_linked: "없음", allowall: "모두 허용", allallowed: "모두 허용", attached: "VM에 연결됨", reserved: "VM이 꺼져 있음",
    "powerstate/running": "실행 중", "powerstate/deallocated": "중지됨(할당 해제)", systemassigned: "시스템 할당", "systemassigned, userassigned": "시스템 할당, 사용자 할당", userassigned: "사용자 할당",
  };
  /* [label, value] rows of the recorded settings behind one finding. The full record stays in the collapsed block. */
  function advEvidenceRows(evidence) {
    const seen = new Set();
    return Object.entries(evidence || {}).map(([key, raw]) => {
      const [label, kind, unit] = ADV_EVIDENCE_KO[key] || [];
      if (!label || seen.has(label) || raw === null || raw === "") return null;
      seen.add(label);
      if (typeof raw === "boolean") return [label, kind === "h" ? (raw ? "있음" : "없음") : (raw ? "켜짐" : "꺼짐")];
      if (Array.isArray(raw)) return [label, raw.length ? raw.join(", ") : "지정 안 됨"];
      return [label, `${ADV_VALUE_KO[String(raw).toLowerCase()] || raw}${unit || ""}`];
    }).filter(Boolean);
  }
  /** Linked resources by name. Records such as a change or a cost have no name, so they are only counted. */
  function linkRows(neighbors) {
    const groups = new Map();
    (neighbors || []).forEach((n) => {
      const label = (ADV_LINK_KO[n.link_type] || [])[n.direction === "in" ? 1 : 0] || "연결된 항목";
      const group = groups.get(label) || { names: [], count: 0 };
      group.count += 1;
      const target = String(n.target || "");
      const name = target.split("/").pop();
      if (/\/providers\/|\/resource-?groups?\//i.test(target) && !/^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i.test(name)) group.names.push(name);
      groups.set(label, group);
    });
    return [...groups].map(([label, { names, count }]) => {
      const shown = names.slice(0, 5);
      const rest = count - shown.length;
      return [label, [...shown, rest ? (shown.length ? tx(`그 밖에 ${rest}건`, `${rest} more`) : tx(`${rest}건`, String(rest))) : ""].filter(Boolean).join(", ")];
    });
  }

  /** What was read from Azure for one resource. It opens inside the list, so the reader keeps the place. */
  function foundSettings(inst) {
    const box = document.createElement("details");
    box.className = "adv-found";
    const head = document.createElement("summary");
    head.append(window.FdaiParts.resource({ name: inst.resource_name, type: inst.resource_type, ref: inst.resource_id }));
    box.append(head);
    const part = (title, rows) => {
      if (!rows.length) return;
      const dl = document.createElement("dl");
      rows.forEach(([label, value]) => {
        const [dt, dd] = [document.createElement("dt"), document.createElement("dd")];
        dt.textContent = said(label);
        dd.textContent = said(value);
        dl.append(dt, dd);
      });
      const heading = document.createElement("strong");
      heading.textContent = title;
      box.append(heading, dl);
    };
    box.addEventListener("toggle", () => {
      if (!box.open || box.childElementCount > 1) return;
      part(tx("확인된 설정", "Settings found"), advEvidenceRows(inst.evidence));
      part(tx("연결된 리소스와 기록", "Linked resources and records"), linkRows(inst.neighbors));
      if (box.childElementCount === 1) part(tx("확인된 설정", "Settings found"), [[tx("기록", "Record"), tx("기록 없음", "Not recorded")]]);
    });
    return box;
  }

  function foundSection(open) {
    if (!open.length) return null;
    const box = document.createElement("div");
    open.slice(0, 20).forEach((inst) => box.append(foundSettings(inst)));
    return { title: tx("리소스별 확인 결과", "Findings per resource"), count: open.length > 20 ? tx("앞의 20개", "First 20") : "", node: box };
  }

  const ruleTitle = (rule) => tx(rule.title_ko, rule.title_en || rule.title_ko);
  const resourceItem = (inst) => ({ name: inst.resource_name, type: inst.resource_type, ref: inst.resource_id, sub: "" });

  function ruleView(rule) {
    const open = (rule.instances || []).filter((i) => i.effective_bucket === "active");
    const total = Number(rule.active_count) || 0;
    const rest = total - open.length;
    const days = rule.retirement_days_left;
    return {
      title: ruleTitle(rule),
      badge: total ? { text: tx("조치 필요", "Needs action"), tone: "sre" } : { text: tx("이상 없음", "No finding"), tone: "live" },
      meta: areaName(rule.pillar),
      summary: said(rule.description_ko),
      next: total ? { text: said(rule.remediation_ko), links: [
        { label: tx("조치 계획 보고 처리하기", "Open the plan and decide"), href: rulesHref(rule.id) },
        { label: tx("알림 만들기", "Create an alert"), href: `/operations/alert-quality?adv_alert_rule=${encodeURIComponent(rule.id)}&adv_alert_cat=${encodeURIComponent(rule.pillar)}` },
      ] } : null,
      facts: [
        [tx("고칠 리소스", "Resources to fix"), tx(`${total.toLocaleString()}개 (확인한 ${Number(rule.total_evaluated || 0).toLocaleString()}개 중)`, `${total.toLocaleString()} of ${Number(rule.total_evaluated || 0).toLocaleString()} checked`)],
        [tx("고치면", "After the fix"), gainText(rule)],
        [tx("서비스 중단", "Interruption"), DOWNTIME[rule.downtime_class] ? tx(...DOWNTIME[rule.downtime_class]) : ""],
        [tx("비용", "Cost"), costText(rule)],
        ...(days === null || days === undefined ? [] : [[tx("지원 종료", "End of support"), `${tx(...retirementLabel(days))} (${rule.retirement_date})`]]),
        [tx("확인 시각", "Checked"), advLocalTime(rule.last_refreshed_at)],
      ],
      sections: [
        { title: tx("이점", "Benefit"), text: said(rule.benefits_ko) },
        { title: tx("주의", "Be careful"), text: said(rule.reliability_tradeoff_ko) },
        { title: tx("조언", "Advice"), text: said(rule.odin_verdict_ko) },
        ...((rule.cluster_hints || []).length ? [{ title: tx("같은 원인", "Common cause"), list: rule.cluster_hints.map((h) => ({ name: String(h.pattern || ""), sub: `${countText(h.count)} · ${said(h.suggestion)}` })) }] : []),
        {
          title: tx("대상 리소스", "Affected resources"), count: tx(`${total.toLocaleString()}개`, total.toLocaleString()), list: open.map(resourceItem),
          link: rest > 0 ? { label: tx(`나머지 ${rest.toLocaleString()}개 보기`, `Show the other ${rest.toLocaleString()}`), href: rulesHref(rule.id) } : null,
        },
        ...[foundSection(open)].filter(Boolean),
        { title: tx("공식 문서", "Documentation"), node: rule.learn_more_url ? window.FdaiParts.link("Microsoft Learn", rule.learn_more_url) : null },
      ],
      refs: [[tx("규칙 ID", "Rule ID"), rule.id], [tx("평가 기준", "Based on"), rule.waf_ref], [tx("조치 유형", "Kind of action"), rule.action_type_ref], [tx("조치 위험 등급", "Risk level of the action"), rule.risk_tier]],
      ask: tx(`"${ruleTitle(rule)}" 권장 사항을 적용할 때 드는 비용과 위험, 안전한 순서를 알려줘.`, `What are the cost, the risks and the safe order for applying "${ruleTitle(rule)}"?`),
      context: { entity_kind: "azure_recommendation" },
    };
  }

  const knownRule = (id) => [...(st.overview?.quick_wins || []), ...(st.score?.ranked_recommendations || [])].find((r) => r.id === id);

  /** One recommendation in the drawer of the shell. It shows the row at once and reads the rest. */
  function openRule(id, trigger) {
    if (!id) return false;
    const known = knownRule(id);
    return window.FdaiParts.drawer.open({
      id: `${LINK}${id}`,
      title: known ? ruleTitle(known) : tx("Azure 권장 사항", "Azure recommendation"),
      meta: known ? areaName(known.pillar) : "",
      pending: [tx("대상 리소스", "Affected resources")],
      load: async (signal) => {
        const data = await window.FdaiParts.fetchJson(`/api/v1/advisor/recommendations/${encodeURIComponent(id)}?rg=${encodeURIComponent(st.rg)}`, { signal });
        registerEnglishTitles(data);
        return ruleView(data.rule);
      },
    }, trigger);
  }

  /* ── 1. /overview/dashboard ── */
  async function enhanceDashboard(forceRefresh) {
    const panel = document.querySelector('.panel-view[data-panel-id="dashboard"]');
    if (!panel || panel.hidden) return;
    const qs = new URLSearchParams({ rg: st.rg, ri_term: st.riTerm, ri_lookback: String(st.riLookback) });
    if (forceRefresh) qs.set("refresh", "1");
    const data = await fetchJson(`/api/v1/advisor/overview?${qs}`, null, "adv_ov");
    if (!data) return;
    st.overview = data;

    const slot = panel.querySelector("#ovDashAdvisorSlot");
    if (!slot) return;
    let box = panel.querySelector("#advDashInlineMount");
    if (!box) {
      box = document.createElement("section");
      box.id = "advDashInlineMount";
      box.className = "surface-card ov-dash-card ov-wa";
      box.setAttribute("aria-labelledby", "advDashTitle");
      slot.appendChild(box);
    }
    const pillars = (data.pillars || []).slice().sort((a, b) => Number(b.measured) - Number(a.measured) || a.score_pct - b.score_pct);
    const bars = pillars.map((p) => {
      const pct = p.measured ? Math.max(0, Math.min(100, Number(p.score_pct) || 0)) : 0;
      return `<a class="${p.measured ? "" : "is-unmeasured"}" href="/governance/rules?framework=adv-waf&adv_pillar=${encodeURIComponent(p.pillar)}" data-ut-title="${esc(areaName(p.pillar))}" data-ut-body="${p.measured ? esc(tx(`권장 사항 ${p.active_recommendations}건`, `${p.active_recommendations} recommendations`)) : "아직 수집된 데이터가 없습니다."}">
          <span>${esc(areaName(p.pillar))}</span>
          <span class="ov-wa-track" aria-hidden="true"><i class="${pct < 50 ? "is-low" : ""}" style="width:${pct}%"></i></span>
          <strong>${p.measured ? Math.round(pct) : "미측정"}</strong>
        </a>`;
    });
    const sh = data.service_health_status;
    if (sh && sh.state !== "measured") {
      const note = currentLang() === "en" ? sh.message : sh.message_ko;
      bars.push(`<div class="is-unmeasured" tabindex="0" role="note" data-ut-title="Azure Service Health" data-ut-body="${esc(note)}"><span>서비스 상태</span><span></span><strong>${esc(serviceHealthStateText(sh.state, "ko"))}</strong></div>`);
    }
    const recs = (data.quick_wins || []).slice(0, 4).map((r) => `
        <button type="button" class="ov-wa-rec" data-adv-open="${esc(r.id)}">
          <span><strong>${esc(r.title_ko)}</strong><small>${esc(countText(r.active_count))}</small></span>
          <em>${esc(gainText(r))}</em>
        </button>`).join("");
    const active = data.summary?.active_recommendations;
    // A refresh must not close an open export menu.
    if (box.querySelector(".ov-wa-export[open]")) return;
    box.innerHTML = `
      <div class="ov-dash-card-head">
        <h3 class="card-title" id="advDashTitle">Well-Architected 점수</h3>
        <strong class="ov-wa-score">${data.measured ? esc(tx(`${data.overall_score_pct}점`, String(data.overall_score_pct))) : "미측정"}</strong>
      </div>
      <div class="ov-wa-bars">${bars.join("")}</div>
      <h4>점수를 가장 많이 올리는 조치</h4>
      ${recs || `<p class="ov-dash-note">${data.measured ? "지금 권장하는 조치가 없습니다." : "아직 측정하지 못했습니다"}</p>`}
      <div class="ov-wa-foot">
        <a class="cs-btn cs-btn-sm" href="${rulesHref()}">${active ? `권장 사항 ${esc(active)}건 모두 보기` : "권장 사항 모두 보기"}</a>
        ${window.fdaiIsHrefDisabled?.("/api/v1/advisor/export") ? "" : `<details class="ov-wa-export">
          <summary class="cs-btn cs-btn-sm">내보내기</summary>
          <div><a href="/api/v1/advisor/export?format=xlsx">Excel</a><a href="/api/v1/advisor/export?format=csv">CSV</a></div>
        </details>`}
      </div>
    `;
    bindOpenTriggers(box);
  }

  /* ── 2. /overview/verticals ── */
  /** The expected score of the picked recommendations, from the same rule as the score itself. */
  // <adv-expected-score>
  function expectedScore(pillars, picked) {
    const now = new Map(pillars.filter((p) => p.measured && p.score_pct !== null).map((p) => [p.pillar, Number(p.score_pct)]));
    if (!now.size) return null;
    const mean = (values) => values.reduce((a, b) => a + b, 0) / values.length;
    const then = new Map(now);
    picked.forEach((r) => { if (then.has(r.pillar)) then.set(r.pillar, Math.min(100, then.get(r.pillar) + Number(r.potential_score_increase_pct || 0))); });
    return { now: mean([...now.values()]), then: mean([...then.values()]) };
  }
  // </adv-expected-score>

  function hostCard(panel, id, after) {
    let box = panel.querySelector(`#${id}`);
    if (!box) {
      box = document.createElement("div");
      box.id = id;
      if (after) after.after(box);
      else panel.appendChild(box);
    }
    return box;
  }

  async function enhanceVerticals(forceRefresh) {
    const panel = document.querySelector('.panel-view[data-panel-id="verticals"]');
    if (!panel || panel.hidden) return;
    const box = hostCard(panel, "advVertScoreMount");
    enhanceRecommendationSearch(panel);
    const { card, figures, loading, failure, row, state } = window.FdaiParts;
    const title = tx("점수를 올리는 조치", "Actions that raise the score");
    if (!box.childElementCount) box.replaceChildren(card({ title, body: loading(4) }));
    if (forceRefresh || !st.score) {
      try {
        const data = await window.FdaiParts.fetchJson(`/api/v1/advisor/score${forceRefresh ? "?refresh=1" : ""}`);
        registerEnglishTitles(data);
        st.score = data;
      } catch (err) {
        box.replaceChildren(card({ title, body: failure(err, () => enhanceVerticals(true)) }));
        return;
      }
    }
    const data = st.score;
    const rules = (data.ranked_recommendations || []).filter((r) => Number(r.active_count) > 0);
    st.simSelected.forEach((id) => { if (!rules.some((r) => r.id === id)) st.simSelected.delete(id); });

    const said = document.createElement("p");
    said.className = "adv-expected";
    said.setAttribute("role", "status");
    const recalc = () => {
      const picked = rules.filter((r) => st.simSelected.has(r.id));
      const s = expectedScore(data.pillars || [], picked);
      if (!s) said.textContent = tx("아직 점수를 측정하지 못했습니다.", "The score has not been measured yet.");
      else if (!picked.length) said.textContent = tx("항목을 고르면 조치한 뒤의 예상 점수를 보여 줍니다.", "Pick items to see the expected score after the fix.");
      else said.textContent = tx(`고른 ${picked.length}건을 조치하면 전체 점수가 ${s.now.toFixed(1)}점에서 ${s.then.toFixed(1)}점으로 오를 것으로 예상합니다.`, `Fixing the ${picked.length} picked items is expected to raise the overall score from ${s.now.toFixed(1)} to ${s.then.toFixed(1)}.`);
    };
    const list = document.createElement("ul");
    list.className = "fp-list";
    const PAGE = 10;
    const add = (from) => rules.slice(from, from + PAGE).forEach((r) => {
      const li = document.createElement("li");
      li.className = "adv-pick-row";
      const pick = document.createElement("label");
      const cb = document.createElement("input");
      cb.type = "checkbox";
      cb.checked = st.simSelected.has(r.id);
      cb.setAttribute("aria-label", tx(`예상 점수에 넣기: ${ruleTitle(r)}`, `Add to the expected score: ${ruleTitle(r)}`));
      cb.addEventListener("change", () => { if (cb.checked) st.simSelected.add(r.id); else st.simSelected.delete(r.id); recalc(); });
      pick.append(cb);
      li.append(pick, row({ title: ruleTitle(r), sub: [countText(r.active_count), costText(r)].filter(Boolean).join(" · "), end: gainText(r), onOpen: (node) => openRule(r.id, node) }));
      list.append(li);
    });
    add(0);
    const totals = figures([
        { label: tx("Well-Architected 점수", "Well-Architected score"), value: data.measured ? Number(data.overall_score_pct).toFixed(1) : "", unit: tx("점", ""), note: tx("측정한 분야의 평균", "Mean of the measured areas") },
        ...(data.pillars || []).map((p) => ({
          label: areaName(p.pillar), value: p.measured ? Number(p.score_pct).toFixed(1) : "", unit: tx("점", ""),
          note: tx(`권장 사항 ${p.active_recommendations}건`, `${p.active_recommendations} ${Number(p.active_recommendations) === 1 ? "recommendation" : "recommendations"}`),
          href: `/governance/rules?framework=adv-waf&adv_pillar=${encodeURIComponent(p.pillar)}`,
        })),
      ]);
    const body = rules.length ? [said, list] : [state("empty", { title: tx("지금 조치할 권장 사항이 없습니다", "No recommendation needs action") })];
    if (rules.length > PAGE) {
      const more = document.createElement("button");
      more.type = "button";
      more.className = "fp-more";
      const label = () => { const left = rules.length - list.childElementCount; more.hidden = left <= 0; more.textContent = tx(`${Math.min(PAGE, left)}건 더 보기 (남은 ${left}건)`, `Show ${Math.min(PAGE, left)} more (${left} left)`); };
      more.addEventListener("click", () => { add(list.childElementCount); label(); });
      label();
      body.push(more);
    }
    box.className = "fp-stack";
    box.replaceChildren(totals, card({ title, count: tx(`${rules.length}건`, String(rules.length)), link: { label: tx("모두 처리하기", "Work on all"), href: rulesHref() }, body }));
    recalc();
  }

  /* ── 3. /overview/cost-governance & /overview/llm-cost ── */
  async function enhanceCost(panelId) {
    const panel = document.querySelector(`.panel-view[data-panel-id="${panelId}"]`);
    if (!panel || panel.hidden) return;
    const box = hostCard(panel, `advInline_${panelId}`, panel.querySelector('[data-cost-pane="efficiency"] > .fp-card'));
    const { card, list, loading, failure } = window.FdaiParts;
    const ai = panelId === "llm-cost";
    const title = ai ? tx("AI 용량 권장 사항", "AI capacity recommendations") : tx("Azure 비용 권장 사항", "Azure cost recommendations");
    if (!box.childElementCount && !ai) box.replaceChildren(card({ title, body: loading(3) }));
    let rules;
    try {
      const data = await window.FdaiParts.fetchJson("/api/v1/advisor/recommendations?pillar=cost&viewing=active");
      registerEnglishTitles(data);
      rules = (data.items || []).filter((r) => Number(r.active_count) > 0 && (!ai || r.id === "adv.cost.llm-capacity-opt"));
    } catch (err) {
      box.replaceChildren(card({ title, body: failure(err, () => enhanceCost(panelId)) }));
      return;
    }
    if (ai && !rules.length) { box.replaceChildren(); return; }
    box.replaceChildren(card({
      title,
      count: tx(`${rules.length}건`, String(rules.length)),
      link: { label: tx("모두 처리하기", "Work on all"), href: "/governance/rules?framework=adv-waf&adv_pillar=cost" },
      body: list(rules.map((r) => ({ title: ruleTitle(r), sub: countText(r.active_count), end: costText(r), onOpen: (node) => openRule(r.id, node) })), { empty: tx("지금 줄일 수 있는 비용이 없습니다", "No savings to make right now") }),
    }));
  }

  /* ── Find recommendations with a condition, below the list of all of them. It was on the ontology screen, where the
     bar at the bottom covered it. ── */
  const PRESETS = {
    "wb-reliability-az": ["안정성", "Reliability"], "wb-service-retirement": ["지원 종료", "End of support"], "wb-cost-carbon": ["비용", "Cost"],
    "wb-cross-pillar-tradeoff": ["추가 비용 없음", "No extra cost"], "wb-security-hardening": ["보안", "Security"], "wb-agent-automation": ["수정 코드 제안 가능", "Fix can be proposed as code"],
  };
  function enhanceRecommendationSearch(panel) {
    const { card, chips, list, loading, failure, button } = window.FdaiParts;
    const existing = document.getElementById("advRecSearch");
    const box = existing || document.createElement("details");
    if (existing && existing.dataset.lang === currentLang()) return;
    const wasOpen = Boolean(existing?.open);
    box.id = "advRecSearch";
    box.className = "adv-search";
    box.dataset.lang = currentLang();
    const head = document.createElement("summary");
    head.textContent = tx("조건으로 권장 사항 찾기", "Find recommendations with a condition");
    const body = document.createElement("div");
    box.replaceChildren(head, body);
    if (!existing) panel.append(box);

    const result = document.createElement("div");
    result.setAttribute("aria-live", "polite");
    const input = document.createElement("input");
    input.type = "text";
    input.className = "cs-input";
    input.maxLength = 500;
    input.spellcheck = false;
    input.setAttribute("aria-label", tx("조건", "Condition"));
    input.addEventListener("input", () => body.querySelectorAll(".fp-chip").forEach((c) => c.setAttribute("aria-pressed", "false")));
    let turn = 0;
    const run = async () => {
      const mine = ++turn;
      result.replaceChildren(loading(3));
      try {
        const res = await fetch("/api/v1/advisor/workbooks/query", { method: "POST", headers: { "Content-Type": "application/json", Accept: "application/json" }, body: JSON.stringify({ iql: input.value.trim() }) });
        if (!res.ok) throw Object.assign(new Error(`HTTP ${res.status}`), { status: res.status });
        const data = await res.json();
        if (mine !== turn) return;
        registerEnglishTitles(data);
        const rows = data.rows || [];
        result.replaceChildren(card({
          title: tx("찾은 권장 사항", "Recommendations found"), count: tx(`${rows.length}건`, String(rows.length)),
          body: list(rows.map((r) => ({
            title: ruleTitle(r), sub: [areaName(r.pillar), tx(`고칠 리소스 ${Number(r.active_count).toLocaleString()}개 / 확인 ${Number(r.total_evaluated).toLocaleString()}개`, `${Number(r.active_count).toLocaleString()} to fix of ${Number(r.total_evaluated).toLocaleString()} checked`)].join(" · "),
            end: gainText(r), onOpen: (node) => openRule(r.id, node),
          })), { empty: tx("조건에 맞는 권장 사항이 없습니다", "No recommendation matches") }),
        }));
      } catch (err) {
        if (mine === turn) result.replaceChildren(failure(err, run));
      }
    };
    const start = async () => {
      if (!box.open || box.dataset.ready === box.dataset.lang) return;
      box.dataset.ready = box.dataset.lang;
      body.replaceChildren(loading(3));
      let templates;
      try {
        templates = (await window.FdaiParts.fetchJson("/api/v1/advisor/workbooks")).templates || [];
      } catch (err) {
        box.dataset.ready = "";
        body.replaceChildren(failure(err, start));
        return;
      }
      const form = document.createElement("form");
      form.className = "adv-search-form";
      form.append(input, button({ label: tx("찾기", "Find"), onClick: run }));
      form.addEventListener("submit", (e) => { e.preventDefault(); run(); });
      const hint = document.createElement("p");
      hint.className = "fp-figure-note";
      hint.textContent = tx("예: pillar == 'security' and active_count >= 5", "Example: pillar == 'security' and active_count >= 5");
      input.value = templates[0]?.default_iql || "";
      body.replaceChildren(chips({
        label: tx("자주 쓰는 조건", "Common conditions"), active: templates[0]?.id,
        items: templates.map((t) => ({ key: t.id, label: PRESETS[t.id] ? tx(...PRESETS[t.id]) : said(t.title) })),
        onChange: (key) => { input.value = templates.find((t) => t.id === key)?.default_iql || ""; run(); },
      }), form, hint, result);
      run();
    };
    box.ontoggle = start;
    if (wasOpen) start();
  }

  /* One card below a screen, built again on every call unless someone is working in it. */
  function settingsCard(panel, id, { title, count, body }) {
    const old = panel.querySelector(`#${id}`);
    if (old?.contains(document.activeElement)) return null;
    const box = document.createElement("div");
    box.id = id;
    const inner = document.createElement("div");
    inner.className = "fp-card-body";
    // fdai-ignore: fdai.js.inner-html reason=every caller escapes names, and the rest is text and numbers from this file
    inner.innerHTML = body;
    box.append(window.FdaiParts.card({ title, count, body: inner }));
    if (old) old.replaceWith(box);
    else panel.appendChild(box);
    return box;
  }

  /* Saves the evaluation settings and says in `note` whether they were kept. */
  async function saveAdvisorConfig(change, note, button) {
    const tx = (ko, en) => (advIsEn() ? en : ko);
    button.disabled = true;
    note.textContent = tx("저장하는 중입니다", "Saving");
    // The stored values are read first, so that this form does not undo a change of the other one.
    const now = await fetchJson("/api/v1/advisor/config", null, "adv_cfg_before_save");
    const res = now?.config && await fetchJson("/api/v1/advisor/config", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ ...now.config, ...(typeof change === "function" ? change(now.config) : change) }),
    }, "adv_cfg_save");
    button.disabled = false;
    note.textContent = !res?.ok
      ? tx("저장하지 못했습니다. 바꿀 권한이 있는지 확인해 주세요.", "Not saved. Check whether you may change this.")
      : res.persisted
        ? tx("저장했습니다. 권장 사항에 바로 반영됩니다.", "Saved. The recommendations follow at once.")
        : tx("이 콘솔이 다시 시작될 때까지만 적용됩니다. 데이터베이스가 연결되지 않아 저장하지 못했습니다.", "Applies only until this console restarts, because no database is connected.");
    return Boolean(res?.ok);
  }

  /* ── 4. /governance/scope ── */
  async function enhanceScopeConfig() {
    const panel = document.querySelector('.panel-view[data-panel-id="scope"]');
    if (!panel || panel.hidden || !window.FdaiParts) return;
    const data = await fetchJson("/api/v1/advisor/config", null, "adv_scope_cfg");
    if (!data) return;
    st.lastConfig = data;
    const tx = (ko, en) => (advIsEn() ? en : ko);
    const num = (n) => Number(n || 0).toLocaleString();
    const groups = data.resource_groups || [];
    const out = groups.filter((g) => !g.included).length;
    const box = settingsCard(panel, "advScopeRgMount", {
      title: tx("권장 사항에서 뺄 리소스 그룹", "Resource groups left out of recommendations"),
      count: out ? tx(`${num(groups.length)}개 중 ${num(out)}개 뺌`, `${num(out)} of ${num(groups.length)} left out`) : tx(`${num(groups.length)}개 모두 확인 중`, `All ${num(groups.length)} are checked`),
      body: `
        <details class="ops-fold">
          <summary>${tx("리소스 그룹 고르기", "Choose resource groups")}</summary>
          <p class="cell-muted">${tx("선택을 해제한 그룹은 권장 사항과 점수에서 빠집니다. 감지와 알림은 그대로 동작합니다.", "A group without a check mark is left out of recommendations and scores. Detection and alerts keep working.")}</p>
          <div class="table-wrap" style="max-height:280px;overflow-y:auto;">
            <table class="cs-table"><thead><tr><th style="width:56px;">${tx("포함", "Include")}</th><th>${tx("리소스 그룹", "Resource group")}</th><th style="text-align:right;">${tx("리소스", "Resources")}</th></tr></thead>
              <tbody>${groups.map((g) => `<tr><td><input type="checkbox" class="adv-scope-rg-cb" aria-label="${esc(g.name)}" value="${esc(g.name)}" ${g.included ? "checked" : ""}></td><td>${esc(g.name)}</td><td style="text-align:right;">${num(g.resource_count)}</td></tr>`).join("")}</tbody>
            </table>
          </div>
          <div class="adv-inline-bar" style="margin-top:12px;">
            <button type="button" class="cs-btn cs-btn-sm cs-btn-primary" id="advScopeSaveBtn">${tx("저장", "Save")}</button>
            <span id="advScopeMsg" class="cell-muted" role="status"></span>
          </div>
        </details>`,
    });
    box?.querySelector("#advScopeSaveBtn").addEventListener("click", (e) => {
      const listed = Array.from(box.querySelectorAll(".adv-scope-rg-cb"));
      // A group that is excluded but has no resource now is not in the list and stays excluded.
      const names = new Set(listed.map((c) => c.value.toLowerCase()));
      const hidden = (data.config?.excluded_resource_groups || []).filter((g) => !names.has(String(g).toLowerCase()));
      const excluded = hidden.concat(listed.filter((c) => !c.checked).map((c) => c.value));
      saveAdvisorConfig({ excluded_resource_groups: excluded }, box.querySelector("#advScopeMsg"), e.currentTarget);
    });
  }

  /* ── 6. /operations/vulnerability-risk (Security Pillar) & /operations/alert-quality (Advisor Alerts) ── */
  async function enhanceOpsSecurity() {
    const panel = document.querySelector('.panel-view[data-panel-id="vulnerability-risk"]');
    if (!panel || panel.hidden) return;
    const data = await fetchJson("/api/v1/advisor/recommendations?pillar=security&viewing=active", null, "adv_ops_sec");
    const mountTarget = panel.querySelector("#vrViewPaneAdvisor") || panel;
    if (!data) {
      // A read that was replaced by a newer one also ends here, so an earlier list stays.
      if (window.FdaiParts && !panel.querySelector("#advOpsSecMount") && !st.inFlight.has("adv_ops_sec")) mountTarget.replaceChildren(window.FdaiParts.state("error", { onRetry: enhanceOpsSecurity }));
      return;
    }
    let box = panel.querySelector("#advOpsSecMount");
    if (!box) {
      box = document.createElement("div");
      box.id = "advOpsSecMount";
      mountTarget.replaceChildren(box);
    } else if (box.parentElement !== mountTarget) {
      mountTarget.appendChild(box);
    }
    const items = (data.items || []).filter((r) => Number(r.active_count) > 0 || !Number(r.total_evaluated));
    const tabBadge = document.getElementById("vrViewBadgeAdvisor");
    if (tabBadge) tabBadge.textContent = String(items.length);
    const parts = window.FdaiParts;
    if (!parts) return;
    const num = (n) => Number(n || 0).toLocaleString();
    const impact = { high: [tx("높음", "High"), "sre"], medium: [tx("보통", "Medium"), "neutral"], low: [tx("낮음", "Low"), "neutral"] };
    const rank = { high: 0, medium: 1, low: 2 };
    const rows = items.slice().sort((x, y) => (rank[x.impact] ?? 3) - (rank[y.impact] ?? 3) || Number(y.active_count) - Number(x.active_count));
    const list = parts.list(rows.map((r) => ({
      badge: parts.badge(...(impact[r.impact] || impact.low)),
      title: tx(r.title_ko, r.title_en || r.title_ko),
      sub: tx(`평가한 ${num(r.total_evaluated)}개 중 ${num(r.active_count)}개를 고쳐야 함`, `${num(r.active_count)} of ${num(r.total_evaluated)} resources need a change`),
      end: tx(`${num(r.active_count)}개`, num(r.active_count)),
      onOpen: (node) => {
        box.querySelectorAll(".fp-row").forEach((row) => row.classList.toggle("row-active", row === node));
        openRule(r.id, node);
      },
    })), { empty: tx("고칠 보안 권장 사항이 없습니다", "No security recommendation to apply") });
    list.querySelectorAll(".fp-row").forEach((row, i) => row.setAttribute("data-adv-rec", rows[i].id));
    const body = document.createElement("div");
    body.className = "fp-card-body";
    body.append(list);
    const evaluated = Number(data.kpi?.evaluated_resources || 0);
    box.replaceChildren(parts.card({
      title: tx("고칠 보안 권장 사항", "Security recommendations to apply"),
      count: tx(`${num(items.length)}가지 · 리소스 ${num(data.kpi?.active_resources)}개${evaluated ? ` (평가 ${num(evaluated)}개)` : ""}`, `${num(items.length)} kinds · ${num(data.kpi?.active_resources)} resources${evaluated ? ` (${num(evaluated)} checked)` : ""}`),
      body,
    }));
  }

  async function enhanceOpsAlerts() {
    const panel = document.querySelector('.panel-view[data-panel-id="alert-quality"]');
    if (!panel || panel.hidden) return;
    const data = await fetchJson("/api/v1/advisor/alerts", null, "adv_ops_alerts");
    if (!data) return;
    const parts = window.FdaiParts;
    if (!parts) return;
    const signals = { new_recommendation: tx("새 권장 사항", "New recommendation"), score_regression: tx("점수 하락", "Score drop"), retirement_approaching: tx("서비스 종료 임박", "Service retirement ahead"), postpone_expired: tx("연기 기간 만료", "Postponement ended") };
    const categories = { all: tx("모든 분야", "Every area"), cost: tx("비용", "Cost"), security: tx("보안", "Security"), reliability: tx("안정성", "Reliability"), operational_excellence: tx("운영", "Operations"), performance: tx("성능", "Performance") };
    let box = panel.querySelector("#advOpsAlertsMount");
    // A refresh must not empty a form that someone is filling in.
    if (box?.contains(document.activeElement)) return;
    const wasOpen = Boolean(box?.querySelector("details")?.open);
    if (!box) {
      box = document.createElement("div");
      box.id = "advOpsAlertsMount";
      panel.appendChild(box);
    }
    const sp = new URLSearchParams(location.search || "");
    const preRule = sp.get("adv_alert_rule") || "";
    const preCat = sp.get("adv_alert_cat") || "all";
    const items = data.items || [];
    const options = (map, chosen) => Object.entries(map).map(([value, label]) => `<option value="${value}" ${value === chosen ? "selected" : ""}>${esc(label)}</option>`).join("");
    const body = document.createElement("div");
    body.className = "fp-card-body";
    body.append(parts.list(items.map((a) => ({
      badge: parts.badge(a.enabled ? tx("사용", "On") : tx("꺼짐", "Off"), a.enabled ? "live" : "neutral"),
      title: String(a.name || ""),
      sub: [signals[a.signal] || a.signal, categories[a.category] || a.category, a.action_group].filter(Boolean).join(" · "),
    })), { empty: tx("만든 알림이 없습니다", "No alert has been created"), page: 10 }));
    const fold = document.createElement("details");
    fold.className = "ops-fold";
    fold.open = wasOpen || Boolean(preRule);
    // fdai-ignore: fdai.js.inner-html reason=the name and the choices are escaped, and the rest is text from this file
    fold.innerHTML = `
      <summary>${tx("새 알림 만들기", "Create an alert")}</summary>
      <form id="advOpsAlertForm" class="adv-form-inline">
        <label class="adv-field-inline">${tx("알림 이름", "Alert name")}<input type="text" name="name" value="${preRule ? esc(`[Advisor] ${preRule}`) : ""}" placeholder="${tx("예: 안정성 권장 사항 알림", "Example: reliability recommendations")}" required></label>
        <label class="adv-field-inline">${tx("알릴 때", "When")}<select name="signal">${options(signals, "new_recommendation")}</select></label>
        <label class="adv-field-inline">${tx("분야", "Area")}<select name="category">${options(categories, preCat)}</select></label>
        <label class="adv-field-inline">${tx("받을 곳 (Action Group)", "Action Group")}<input type="text" name="action_group" value="ag-fdai-sre-stewards" required></label>
        <button type="submit" class="cs-btn cs-btn-sm cs-btn-primary">${tx("알림 만들기", "Create alert")}</button>
      </form>`;
    body.append(fold);
    box.replaceChildren(parts.card({
      title: tx("Azure Advisor 권장 사항 알림", "Azure Advisor recommendation alerts"),
      count: tx(`${items.length}건`, String(items.length)),
      body,
    }));
    box.querySelector("#advOpsAlertForm")?.addEventListener("submit", async (e) => {
      e.preventDefault();
      const fd = new FormData(e.target);
      const ok = await fetchJson("/api/v1/advisor/alerts", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          name: fd.get("name"),
          signal: fd.get("signal"),
          scope: "전체 스코프",
          category: fd.get("category"),
          subcategory: "all",
          impact: "high",
          rule_id: preRule || null,
          action_group: fd.get("action_group"),
          channels: ["Teams", "Email"],
          enabled: true,
        }),
      }, "adv_create_alert");
      if (!ok) return;
      document.activeElement?.blur?.();
      enhanceOpsAlerts();
    });
  }

  /* ── 7. /evidence/reports: the recommendations as a file. Nothing sends them regularly, so no
     subscription is offered here. ── */
  async function enhanceEvidenceReports() {
    const panel = document.querySelector('.panel-view[data-panel-id="reports"]');
    if (!panel || panel.hidden || !window.FdaiParts) return;
    const tx = (ko, en) => (advIsEn() ? en : ko);
    const lang = advIsEn() ? "en" : "ko";
    const file = (format, label) => `<a class="cs-btn cs-btn-sm" href="/api/v1/advisor/export?format=${format}&lang=${lang}" download>${label}</a>`;
    settingsCard(panel, "advEvDigestsMount", {
      title: tx("권장 사항 전체 목록", "Full list of recommendations"),
      body: `<div class="adv-inline-bar">${file("xlsx", tx("Excel로 받기", "Download as Excel"))}${file("csv", tx("CSV로 받기", "Download as CSV"))}${file("json", tx("JSON으로 받기", "Download as JSON"))}</div>`,
    });
  }

  /* ── 8. /settings/runtime: only the two settings that change a recommendation. ── */
  async function enhanceSettingsRuntime() {
    const panel = document.querySelector('.panel-view[data-panel-id="settings-runtime"]');
    if (!panel || panel.hidden || !window.FdaiParts) return;
    const data = await fetchJson("/api/v1/advisor/config", null, "adv_set_cfg");
    if (!data) return;
    st.lastConfig = data;
    const c = data.config || {};
    const tx = (ko, en) => (advIsEn() ? en : ko);
    const everyVm = Number(c.low_cpu_threshold_p95) >= 10;
    const devRelaxed = c.environment_profile === "dev_cost_first";
    const option = (value, label, chosen) => `<option value="${value}" ${chosen ? "selected" : ""}>${label}</option>`;
    const box = settingsCard(panel, "advSetRuntimeMount", {
      title: tx("권장 사항 기준", "Recommendation settings"),
      body: `
        <form id="advSetCfgForm" class="adv-form-inline">
          <label class="adv-field-inline">${tx("자동 종료 예약이 없는 가상 머신", "Virtual machines without a shutdown schedule")}<select id="advSetLowCpu">
            ${option("some", tx("개발용과 꺼진 것만 알림", "Report development and stopped ones"), !everyVm)}
            ${option("all", tx("모두 알림", "Report all of them"), everyVm)}</select></label>
          <label class="adv-field-inline">${tx("개발 환경의 가용성 영역 권장", "Availability zone advice for development")}<select id="advSetProf">
            ${option("on", tx("알림", "Report"), !devRelaxed)}
            ${option("off", tx("알리지 않음", "Do not report"), devRelaxed)}</select></label>
          <div class="adv-inline-bar"><button type="submit" class="cs-btn cs-btn-sm cs-btn-primary">${tx("저장", "Save")}</button><span id="advSetCfgMsg" class="cell-muted" role="status"></span></div>
        </form>`,
    });
    box?.querySelector("#advSetCfgForm").addEventListener("submit", (e) => {
      e.preventDefault();
      const wantsAll = box.querySelector("#advSetLowCpu").value === "all";
      const wantsRelaxed = box.querySelector("#advSetProf").value === "off";
      // A stored value stays unless the choice behind it changed.
      const change = (now) => ({
        low_cpu_threshold_p95: wantsAll === (Number(now.low_cpu_threshold_p95) >= 10) ? now.low_cpu_threshold_p95 : wantsAll ? 10 : 5,
        environment_profile: wantsRelaxed === (now.environment_profile === "dev_cost_first") ? now.environment_profile : wantsRelaxed ? "dev_cost_first" : "balanced",
      });
      saveAdvisorConfig(change, box.querySelector("#advSetCfgMsg"), e.target.querySelector("button[type=submit]"));
    });
  }

  if (!window.__fdaiAdvStopPropWired) {
    window.__fdaiAdvStopPropWired = true;
    document.addEventListener("click", (e) => {
      const t = e.target;
      if (t instanceof Element && t.closest("[data-adv-stop-prop]")) {
        e.stopPropagation();
      }
    });
  }

  function bindOpenTriggers(root) {
    if (!root) return;
    root.querySelectorAll("[data-adv-open]").forEach((el) => {
      el.addEventListener("click", (e) => {
        e.stopPropagation();
        openRule(el.getAttribute("data-adv-open"), el);
      });
    });
  }

  function activePanelId() {
    const el = document.querySelector(".panel-view[data-panel-id]:not([hidden])");
    return el ? el.getAttribute("data-panel-id") : "";
  }

  function enhanceActivePanel(forceRefresh) {
    const pid = activePanelId();
    if (pid === "dashboard") enhanceDashboard(forceRefresh);
    else if (pid === "verticals") enhanceVerticals(forceRefresh);
    else if (pid === "cost-governance" || pid === "llm-cost") enhanceCost(pid);
    else if (pid === "scope") enhanceScopeConfig();
    else if (pid === "vulnerability-risk") enhanceOpsSecurity();
    else if (pid === "alert-quality") enhanceOpsAlerts();
    else if (pid === "reports") enhanceEvidenceReports();
    else if (pid === "settings-runtime") enhanceSettingsRuntime();
  }

  window.fdaiAdvisor = {
    openRule,
    refresh: () => enhanceActivePanel(true),
  };

  window.addEventListener("fdai:locale-change", () => { if (["dashboard", "verticals", "cost-governance", "llm-cost"].includes(activePanelId())) enhanceActivePanel(false); });
  window.addEventListener("fdai:i18n-ready", () => { if (document.getElementById("advOpsSecMount")) enhanceOpsSecurity(); if (document.getElementById("advOpsAlertsMount")) enhanceOpsAlerts(); if (["scope", "reports", "settings-runtime"].includes(activePanelId())) enhanceActivePanel(false); });
  window.addEventListener("fdai:panelchange", () => setTimeout(() => {
    enhanceActivePanel(false);
  }, 60));
  window.addEventListener("popstate", () => setTimeout(() => {
    const deepRule = linkedRule();
    enhanceActivePanel(false);
    if (deepRule) openRule(deepRule);
  }, 60));
  document.addEventListener("DOMContentLoaded", () => {
    const deepRule = linkedRule();
    setTimeout(() => {
      enhanceActivePanel(false);
      if (deepRule) openRule(deepRule);
    }, 120);
  });
})();
