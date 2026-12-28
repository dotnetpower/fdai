/* FDAI Console — Zero-Bloat In-Place Advisor Integration & Shared Drilldown Drawer
 * Embeds Well-Architected 5-Pillar posture, recommendations, retirements, What-If score,
 * IQL workbooks, alerts, digests, and configuration directly inside the existing 8 domains
 * (65 panels) without adding any new top-level rail menu or redundant page bloat.
 * Invariants: >=12px typography, 0 colored left/top rails, 0 native browser tooltip attrs, AbortController,
 * honest not-measured fidelity, Fail-Closed 7-Safeguard Review+Fix drawer.
 */
(function () {
  "use strict";

  const st = {
    rg: "all",
    pillar: "all",
    viewing: "active",
    impact: "all",
    resourceType: "all",
    sort: "score_desc",
    groupBy: "none",
    riTerm: "P3Y",
    riLookback: 30,
    search: "",
    advisorView: "",
    retirementsOnly: false,
    savingsOnly: false,
    summaryCollapsed: false,
    inFlight: new Map(),
    overview: null,
    score: null,
    simSelected: new Set(),
    activeRule: null,
    detailTab: "active",
    selectedResIds: new Set(),
    expandedResId: null,
    reviewFixPlan: null,
    reviewFixLoading: false,
    pendingConfirm: null,
    statusBanner: "",
    feedbackChoice: "",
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
    if (days < 0) return `지원 종료 ${-days}일 지남`;
    return days === 0 ? "오늘 지원 종료" : `은퇴 D-${days}`;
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
    const rows = events.map((e) => `
      <tr>
        <td><span class="adv-pill">${esc(en ? e.type_label_en : e.type_label_ko)}</span></td>
        <td>${esc(e.title || pick("제목 기록 없음", "Title not recorded"))}<div class="cell-muted">${esc(e.event_id)}</div></td>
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
            <thead><tr><th>${esc(pick("유형", "Type"))}</th><th>${esc(pick("제목", "Title"))}</th><th>${esc(pick("영향 시작", "Impact start"))}</th><th>${esc(pick("마지막 확인", "Last observed"))}</th></tr></thead>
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
  /* Rule texts arrive with internal shorthand; the reader gets the same statement in plain words. */
  const ADV_PLAIN_KO = {
    "A0 무위험 거버넌스 작업: 일괄 자동화 승격 최우선 후보": "서비스에 영향을 주지 않는 작업이라 한꺼번에 처리하기 좋습니다.",
    "완전 무중단 메타데이터 작업": "태그 정보만 바꾸므로 서비스가 멈추지 않습니다.",
    "온톨로지 자동 귀속·FinOps 비용 배부 정확도 100% 및 신속한 장애 에스컬레이션": "비용을 담당 업무별로 정확히 나누고, 장애가 나면 담당자를 바로 찾을 수 있습니다.",
    "동일 워크로드 성능 유지 상태에서 계약 단가(Contractual) 기반 대규모 고정비 절감": "성능은 그대로 두고 약정 단가로 고정 비용을 줄입니다.",
    "선택한 약정 기간(P1Y/P3Y) 및 Lookback(7/30/60일) 분석 결과를 검토해 예약 구매를 승인하세요.": "1년과 3년 약정, 최근 7일·30일·60일 사용량을 비교한 뒤 예약 구매를 승인하세요.",
    "인프라 변경 없음(결제 할인 모델 전환): 가용성/성능 영향 0": "결제 방식만 바뀌므로 가용성과 성능에 영향이 없습니다.",
    "무중단 순수 재무 최적화; 30일 이상 안정 가동 워크로드 기준 P1Y/P3Y 비교 후 재무 승인": "30일 이상 꾸준히 쓴 리소스를 기준으로 1년과 3년 약정을 비교한 뒤 재무 담당자의 승인을 받으세요.",
    "AI 토큰·용량 단가 절감 및 불필요한 추론 전력·탄소 감축": "AI 토큰과 용량 비용, 불필요한 전력 사용을 줄입니다.",
    "배포별 TPM/RPM 할당 한도를 실측 피크에 맞춰 조정하고 T0/T1 결정론적 캐시 적중률을 높이세요.": "배포별 분당 토큰·요청 한도를 실제 최대 사용량에 맞추고, 규칙과 캐시로 먼저 처리하는 비율을 높이세요.",
    "초과 TPM 예약 축소 및 T0/T1 결정론적 우선 처리로 AI 호출 비용 절감": "남는 토큰 한도를 줄이고 규칙으로 먼저 처리하면 AI 호출 비용이 줄어듭니다.",
    "레이트 리밋(429) 방지 안전 마진 30% 유지 필요": "요청 제한 오류(429)가 나지 않도록 한도에 30% 여유를 두세요.",
    "T2 품질 게이트 회귀 없음 확인 후 점진적 라우팅 조정 권고": "답변 품질이 떨어지지 않는지 확인하면서 조금씩 조정하세요.",
    "성능+비용 동시 개선 항목: Freyr 예측 범위 기반 min/max 적용 권고": "성능과 비용이 함께 좋아집니다. 예측한 사용량에 맞춰 최소·최대 노드 수를 정하세요.",
    "D-18 임박 긴급 은퇴 항목: DCR 미연결 작업 영역 즉시 우선 전환": "지원 종료가 다가옵니다. 데이터 수집 규칙(DCR)에 연결되지 않은 작업 영역부터 전환하세요.",
    "기한 엄수 필수 항목: 비용 영향 0, 즉시 Fix PR 및 호출 로그 점검 착수": "기한을 꼭 지켜야 합니다. 비용 영향은 없으니 코드 수정과 호출 로그 점검을 바로 시작하세요.",
    "AI LLMjacking 차단 필수 통제: Audit→Deny 6대 Azure Policy 및 기존 리소스 격리 병행": "AI 계정 도용을 막는 필수 설정입니다. 6가지 Azure Policy를 감사에서 차단으로 바꾸고, 기존 리소스도 함께 격리하세요.",
    "네트워크 핵심 경로 SPOF 제거를 위해 우선 적용 권고": "한 곳이 멈추면 전체가 끊기는 경로를 없애므로 먼저 적용하는 것이 좋습니다.",
    "프로덕션 워크로드는 신뢰성 우선 승인; 임시 CI 워커는 상위 프로비저너 IaC 템플릿 일괄 변경 권고": "운영 VM부터 적용하고, 임시 CI VM은 생성 템플릿에서 한 번에 바꾸는 것이 좋습니다.",
    "정적 시크릿 제거를 위해 Managed Identity 우선 적용, Host Encryption은 ChangeWindow 반영": "저장된 비밀번호를 없애도록 Managed Identity를 먼저 적용하고, 호스트 암호화는 변경 작업 시간에 적용하세요.",
    "프로덕션 컨테이너 앱 환경 우선 적용; 블루/그린 ChangeWindow 수립 필요": "운영 환경부터 적용하고, 새 환경으로 옮길 변경 작업 시간을 잡으세요.",
    "알림 노이즈 방지를 위해 alert-quality SNR 기준과 함께 구성": "불필요한 알림이 늘지 않도록 알림 품질 기준과 함께 설정하세요.",
    "장애 감지 지연(MTTD) 최소화 및 담당 Steward 즉시 에스컬레이션": "장애를 더 빨리 발견하고 담당자에게 바로 알립니다.",
    "이상 탐지 알림 규칙이나 Action Group이 부족하면 리전 장애·할당 실패·성능 저하를 운영자가 사후에 인지하게 됩니다.": "알림 규칙이나 Action Group이 없으면 리전 장애, 할당 실패, 성능 저하를 뒤늦게 알게 됩니다.",
    "무비용·무중단 운영 필수 조치": "비용이 들지 않고 서비스도 멈추지 않으니 꼭 적용하세요.",
  };
  function advPlain(text) {
    const s = String(text ?? "").trim();
    return ADV_PLAIN_KO[s] || s;
  }
  const ADV_TYPE_KO = {
    "compute.vm": "가상 머신 (VM)", "compute.vm-scale-set": "가상 머신 확장 집합", "compute.function": "함수 앱", "compute.container-app": "컨테이너 앱",
    "compute.container-app-job": "컨테이너 앱 작업", "compute.container-app-environment": "컨테이너 앱 환경", "app-service-plan": "App Service 요금제",
    "network.subnet": "서브넷", "network.interface": "네트워크 인터페이스", "network.nat-gateway": "NAT Gateway", "network.cdn-profile": "CDN 프로필",
    "network.virtual-network-gateway": "VNet Gateway", "log-workspace": "Log Analytics 작업 영역", "container-registry": "컨테이너 레지스트리 (ACR)",
    "backup-vault": "백업 볼트", "code-signing-account": "코드 서명 계정", "workflow.logic-app": "Logic App", "secret-store": "Key Vault",
    "kubernetes-node-pool": "AKS 노드 풀", "kubernetes-cluster": "AKS 클러스터", "resource-group": "리소스 그룹", disk: "관리 디스크",
    "event-grid-topic": "Event Grid 토픽", "object-storage": "스토리지 계정", "ai-project": "AI 프로젝트", "llm-model-deployment": "AI 모델 배포",
    "llm-endpoint": "AI 서비스 계정", "postgresql-server": "PostgreSQL 서버",
  };
  const advType = (code) => ADV_TYPE_KO[String(code || "")] || String(window.fdaiHumanizeAzureType?.(code) || code || "");
  const ADV_LINK_KO = {
    contains: ["포함하는 리소스", "속해 있는 곳"], attached_to: ["붙어 있는 대상", "여기에 붙은 리소스"], depends_on: ["필요로 하는 리소스", "이 리소스를 쓰는 곳"],
    emits_to: ["로그를 보내는 곳", "로그를 보내 오는 곳"], authorization_targets: ["권한 대상", "이 리소스에 준 권한"],
    change_targets_resource: ["변경한 대상", "변경 기록"], cost_observation_targets_resource: ["비용 대상", "비용 기록"],
    resource_classified_as: ["리소스 분류", "이 분류의 리소스"], evidence_supports_hypothesis: ["뒷받침하는 원인 후보", "뒷받침하는 근거"],
    evidence_refutes_hypothesis: ["맞지 않는 원인 후보", "맞지 않는 근거"],
  };
  /* Evidence keys worth reading: h = present or missing, b = on or off, v = the recorded value. */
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
    power_state: ["전원 상태", "v"], availability_state: ["전원 상태", "v"], ri_term: ["약정 기간", "v"], savings_plan_term: ["약정 기간", "v"],
    ri_lookback_days: ["사용량을 본 기간", "v", "일"], lookback_days: ["사용량을 본 기간", "v", "일"], configured_low_cpu_threshold_p95: ["CPU 사용률이 낮다고 보는 기준", "v", "%"],
    capacity_tpm_k: ["분당 토큰 한도", "v", "K"], model_name: ["모델", "v"], retentionInDays: ["보존 기간", "v", "일"], retention_days: ["보존 기간", "v", "일"],
    minimalTlsVersion: ["최소 TLS 버전", "v"], minTlsVersion: ["최소 TLS 버전", "v"], minimumTlsVersion: ["최소 TLS 버전", "v"], ftpsState: ["FTP 허용 상태", "v"],
    immutabilityState: ["백업 잠금", "v"], softDeleteState: ["일시 삭제", "v"], retirement_date: ["지원 종료일", "v"], replacement: ["바꿀 대상", "v"], access_tier: ["저장 등급", "v"], addressPrefix: ["주소 범위", "v"],
  };
  const ADV_VALUE_KO = {
    p1y: "1년", p3y: "3년", unavailable: "확인할 수 없음", enabled: "켜짐", disabled: "꺼짐", on: "켜짐", off: "꺼짐", none: "없음", none_linked: "없음", allowall: "모두 허용", allallowed: "모두 허용", attached: "VM에 연결됨", reserved: "VM이 꺼져 있음",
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
    host.innerHTML = `<span><strong style="color:var(--sig-sec-text);">Advisor 요청 오류:</strong> ${esc(msg)}</span><button type="button" class="cs-btn cs-btn-sm" id="advErrCloseBtn">닫기</button>`;
    document.getElementById("advErrCloseBtn")?.addEventListener("click", () => {
      host.hidden = true;
    });
  }

  const ADV_DEFAULT_REASON = "다음 변경 창(ChangeWindow) 승인 반영 예정";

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

  function hasAdvisorDeepLinkParams() {
    try {
      const sp = new URLSearchParams(location.search || "");
      return Boolean(
        sp.get("adv_pillar")
        || sp.get("adv_rule")
        || sp.get("adv_viewing")
        || sp.get("adv_sort")
        || sp.get("advisor_view")
        || sp.get("framework") === "adv-waf"
      );
    } catch (_e) {
      return false;
    }
  }

  function syncAdvisorUrlState() {
    try {
      const sp = new URLSearchParams(location.search || "");
      const put = (k, v, defVal) => {
        if (!v || v === defVal) sp.delete(k);
        else sp.set(k, String(v));
      };
      const pid = activePanelId();
      if (pid === "rules") {
        const host = document.querySelector('.panel-view[data-panel-id="rules"] #govAdvisorWafPane');
        if (host && host.hidden) {
          sp.delete("adv_pillar");
          sp.delete("adv_viewing");
          sp.delete("adv_sort");
          sp.delete("advisor_view");
        } else {
          put("adv_pillar", st.pillar, "all");
          put("adv_viewing", st.viewing, "active");
          put("adv_sort", st.sort, "score_desc");
          put("advisor_view", st.advisorView, "");
        }
      }
      put("adv_rule", st.activeRule?.id || "", "");
      const qs = sp.toString();
      const next = qs ? `${location.pathname}?${qs}` : location.pathname;
      history.replaceState(history.state, "", next);
    } catch (_e) { if (window.__fdaiReportDiag) window.__fdaiReportDiag("advisor", _e); }
  }

  function resetAdvisorRulesFilters() {
    st.pillar = "all";
    st.viewing = "active";
    st.impact = "all";
    st.resourceType = "all";
    st.sort = "score_desc";
    st.groupBy = "none";
    st.search = "";
    st.advisorView = "";
    st.retirementsOnly = false;
    st.savingsOnly = false;
  }

  function hydrateFromUrl() {
    try {
      const sp = new URLSearchParams(location.search || "");
      const pillar = sp.get("adv_pillar");
      const viewing = sp.get("adv_viewing");
      const sort = sp.get("adv_sort");
      const advView = (sp.get("advisor_view") || "").toLowerCase();
      const onAdvisor = sp.get("framework") === "adv-waf" || Boolean(pillar || viewing || sort || advView);
      if (!onAdvisor) {
        resetAdvisorRulesFilters();
        return sp.get("adv_rule") || "";
      }
      st.pillar = pillar || "all";
      st.viewing = viewing || "active";
      st.sort = sort || "score_desc";
      st.advisorView = ["retirements", "assessments", "savings"].includes(advView) ? advView : "";
      st.retirementsOnly = st.advisorView === "retirements";
      st.savingsOnly = st.advisorView === "savings";
      if (st.retirementsOnly && !pillar) {
        st.pillar = "reliability";
      }
      if (st.savingsOnly && !pillar) {
        st.pillar = "cost";
      }
      return sp.get("adv_rule") || "";
    } catch (_e) {
      return "";
    }
  }

  function impactPill(imp) {
    if (imp === "high") return `<span class="adv-pill is-high"><span class="adv-dot is-risk" style="margin:0;"></span>높음</span>`;
    if (imp === "medium") return `<span class="adv-pill is-medium"><span class="adv-dot is-warn" style="margin:0;"></span>보통</span>`;
    return `<span class="adv-pill is-low"><span class="adv-dot" style="margin:0;"></span>낮음</span>`;
  }

  function costPill(tier) {
    const map = {
      no_cost_impact: ["비용 영향 없음", "is-low"],
      low: ["비용 영향 낮음", "is-low"],
      medium: ["비용 영향 보통", "is-medium"],
      high: ["비용 영향 높음", "is-high"],
    };
    const [t, cls] = map[tier] || ["비용 정보 없음", ""];
    return `<span class="adv-pill ${cls}">${t}</span>`;
  }

  function progressHtml(pct, active, total) {
    const p = Math.max(0, Math.min(100, Number(pct || 0)));
    const tone = p >= 75 ? "" : p >= 40 ? "is-warn" : "is-risk";
    return `<div class="adv-progress" data-ut-title="준수 진행률" data-ut-body="${Number(total - active)}/${Number(total)} 준수 (${p}%)"><div class="adv-progress-track"><div class="adv-progress-fill ${tone}" style="width:${p}%"></div></div><span class="adv-progress-label">${Math.round(p)}%</span></div>`;
  }

  function ensureDrawerDom() {
    let scrim = document.getElementById("advSharedDrawerScrim");
    if (scrim) return scrim;
    scrim = document.createElement("div");
    scrim.id = "advSharedDrawerScrim";
    scrim.className = "adv-drawer-scrim";
    scrim.hidden = true;
    scrim.setAttribute("role", "presentation");
    scrim.innerHTML = `
      <section class="adv-drawer" role="dialog" aria-modal="true" aria-labelledby="advSharedDrawerTitle">
        <header class="adv-drawer-head">
          <div class="adv-drawer-head-top">
            <div class="adv-drawer-badges" id="advSharedDrawerBadges"></div>
            <button type="button" class="cs-btn cs-btn-sm adv-drawer-close-btn" id="advSharedCloseBtn" aria-label="상세 패널 닫기">닫기 (Esc)</button>
          </div>
          <div class="adv-drawer-title-block">
            <h2 id="advSharedDrawerTitle">권장사항 상세</h2>
            <div id="advSharedDrawerSub" class="adv-drawer-sub"></div>
          </div>
          <div class="adv-drawer-actions">
            <div class="adv-drawer-actions-btns">
              <button type="button" class="cs-btn cs-btn-sm" id="advSharedOpenInRulesBtn" data-ut-title="거버넌스 규칙 화면에서 보기" data-ut-body="규칙 목록에서 이 규칙을 엽니다.">규칙 화면에서 보기</button>
              <button type="button" class="cs-btn cs-btn-sm" id="advSharedAskBragiBtn" data-ut-title="채팅으로 질문" data-ut-body="채팅창을 열어 비용과 위험을 함께 물어봅니다. 리소스는 바뀌지 않습니다.">Bragi에게 질문</button>
              <button type="button" class="cs-btn cs-btn-sm" id="advSharedCreateAlertBtn" data-ut-title="알림 규칙 생성 화면으로 이동" data-ut-body="이 규칙의 내용을 미리 채운 알림 규칙 만들기 화면으로 이동합니다.">알림 규칙 만들기</button>
            </div>
            <span class="adv-pill" data-ut-title="리소스는 바로 바뀌지 않습니다" data-ut-body="이 화면의 버튼은 Azure 리소스를 바꾸지 않습니다. 실제 변경은 사전 검증과 담당자 승인 또는 코드 변경 요청(PR) 병합을 거칩니다.">조회 전용 · 리소스는 바뀌지 않음</span>
          </div>
        </header>
        <div class="adv-drawer-body" id="advSharedDrawerBody"></div>
      </section>
    `;
    document.body.appendChild(scrim);
    const close = () => {
      scrim.hidden = true;
      returnFocusToOpener();
      st.activeRule = null;
      st.pendingConfirm = null;
      st.statusBanner = "";
      syncAdvisorUrlState();
    };
    document.getElementById("advSharedCloseBtn")?.addEventListener("click", close);
    scrim.addEventListener("click", (e) => { if (e.target === scrim) close(); });
    document.addEventListener("keydown", (e) => {
      if (e.key === "Escape" && !scrim.hidden) close();
    });
    document.getElementById("advSharedAskBragiBtn")?.addEventListener("click", () => {
      const r = st.activeRule;
      const prompt = r
        ? `Advisor 규칙 ${r.id}(${r.title_ko}) 해당 리소스 ${esc(r.active_count)}개를 조치할 때 드는 비용과 위험, 안전한 적용 순서를 알려줘.`
        : "";
      close();
      if (typeof window.fdaiOpenChatWithPrompt === "function") {
        window.fdaiOpenChatWithPrompt(prompt);
      } else {
        location.href = prompt ? `/chat?prompt=${encodeURIComponent(prompt)}` : "/chat";
      }
    });
    document.getElementById("advSharedOpenInRulesBtn")?.addEventListener("click", () => {
      const r = st.activeRule;
      if (!r) return;
      const qs = new URLSearchParams({ framework: "adv-waf", adv_rule: r.id });
      if (r.pillar) qs.set("adv_pillar", r.pillar);
      location.href = `/governance/rules?${qs.toString()}`;
    });
    document.getElementById("advSharedCreateAlertBtn")?.addEventListener("click", () => {
      const r = st.activeRule;
      close();
      const qs = r ? `?adv_alert_rule=${encodeURIComponent(r.id)}&adv_alert_cat=${encodeURIComponent(r.pillar)}` : "";
      location.href = `/operations/alert-quality${qs}`;
    });
    return scrim;
  }

  /* The panel behind can redraw while the drawer is open, so find the opener again by its rule id. */
  function returnFocusToOpener() {
    const { el, id } = st.drawerOpener || {};
    st.drawerOpener = null;
    const target = el && document.contains(el)
      ? el
      : Array.from(document.querySelectorAll("button, a")).find((b) => id && b.closest(".panel-view:not([hidden])")
        && Array.from(b.attributes).some((a) => a.name.startsWith("data-adv") && a.value === id));
    target?.focus?.({ preventScroll: true });
  }

  async function openRuleDrawer(ruleId) {
    if (!ruleId) return;
    const scrim = ensureDrawerDom();
    if (scrim.hidden) {
      const active = document.activeElement;
      st.drawerOpener = { el: active && active !== document.body ? active : null, id: ruleId };
    }
    st.detailTab = "active";
    st.selectedResIds.clear();
    st.expandedResId = null;
    st.reviewFixPlan = null;
    st.reviewFixLoading = false;
    st.pendingConfirm = null;
    st.statusBanner = "";
    st.feedbackChoice = "";
    scrim.hidden = false;
    const openInRulesBtn = document.getElementById("advSharedOpenInRulesBtn");
    if (openInRulesBtn) {
      openInRulesBtn.hidden = activePanelId() === "rules";
    }
    document.getElementById("advSharedDrawerTitle").textContent = "권장 사항을 불러오는 중...";
    document.getElementById("advSharedDrawerBody").innerHTML = `<div style="padding:20px;text-align:center;color:var(--cs-text-soft);font-size:13px;">영향받는 리소스와 조치 방법을 불러오고 있습니다.</div>`;

    const qs = new URLSearchParams({ rg: st.rg, ri_term: st.riTerm, ri_lookback: String(st.riLookback) });
    const data = await fetchJson(`/api/v1/advisor/recommendations/${encodeURIComponent(ruleId)}?${qs}`, null, "adv_detail");
    if (!data || !data.rule) {
      document.getElementById("advSharedDrawerTitle").textContent = "권장사항 조회 실패";
      document.getElementById("advSharedDrawerBody").innerHTML = `<div style="padding:16px;color:var(--cs-text-soft);font-size:13px;">${esc(data?.reason || data?.error || "상세 내용을 불러오지 못했습니다. 잠시 뒤 다시 열어 주세요.")}</div>`;
      return;
    }
    st.activeRule = data.rule;
    syncAdvisorUrlState();
    renderDrawerBody();
  }

  const advIsEn = () => (document.documentElement.lang || "").toLowerCase().startsWith("en");
  const ADV_STEP_KO = { ready: "준비됨", blocked: "막힘", pending_approval: "승인 대기", gated: "승인 후 진행", armed: "실행 후 확인" };

  function renderReviewFixHtml(plan) {
    if (!plan) return "";
    return `
      <div class="adv-tradeoff-box" id="advReviewFixBox" tabindex="-1">
        <div class="adv-tradeoff-head">
          <strong>사전 검증 결과 (대상 ${esc(plan.target_count)}개)</strong>
          <span class="adv-pill ${plan.execution_blocked ? "is-high" : "is-human"}">${plan.execution_blocked ? "적용할 수 없음 · 안전 조건 미충족" : "검증 완료 · 리소스는 바뀌지 않음"}</span>
        </div>
        <div style="font-size:12px;color:var(--cs-text-soft);">실제 변경은 안전 조건 7가지를 모두 채우고 담당자가 승인하거나 코드 변경 요청(PR)이 병합된 뒤에만 이루어집니다.</div>
        <div style="display:flex;flex-direction:column;gap:6px;">
          ${(plan.pantheon_pipeline || []).map((s) => `
            <div class="adv-step-row">
              <span class="adv-step-num">${esc(s.step)}</span>
              <strong>${esc(s.agent)}</strong>
              <span>${esc(advIsEn() ? s.role : s.role_ko || s.role)}: <span style="color:var(--cs-text-soft);">${esc(advPlain(advIsEn() ? s.detail : s.detail_ko || s.detail))}</span></span>
              <span class="adv-pill ${s.status === "blocked" ? "is-high" : s.status === "pending_approval" ? "is-human" : "is-low"}">${esc(ADV_STEP_KO[s.status] || s.status)}</span>
            </div>
          `).join("")}
        </div>
        <div style="font-size:12.5px;font-weight:700;margin-top:4px;">안전 조건 7가지</div>
        <div class="adv-safeguard-grid">
          ${(plan.seven_safeguards || []).map((sg) => `
            <div class="adv-safeguard-item">
              <span class="adv-dot ${sg.satisfied ? "" : "is-risk"}"></span>
              <div><strong>${esc(advIsEn() ? sg.label : sg.label_ko || sg.label)}</strong><div style="color:var(--cs-text-soft);margin-top:2px;">${esc(advIsEn() ? sg.detail : sg.detail_ko || sg.detail)}</div></div>
            </div>
          `).join("")}
        </div>
        <pre class="adv-code-box" data-code-title="수정 코드 초안 (미리보기)">${esc(plan.iac_fix_pr_preview || "")}</pre>
      </div>
    `;
  }

  function renderDrawerBody() {
    const r = st.activeRule;
    if (!r) return;
    document.getElementById("advSharedDrawerBadges").innerHTML = `
      ${impactPill(r.impact)}
      <span class="adv-pill"><span>${esc(advLabel(r.pillar))}</span> · <span>${esc(advLabel(r.subcategory))}</span></span>
      <span class="adv-pill is-human"><span>담당 에이전트</span> ${esc(r.owner_agent)}</span>
      ${r.potential_score_increase_pct > 0 ? `<span class="adv-score-delta-pill"><span>조치하면 점수</span> +${esc(r.potential_score_increase_pct)}%p</span>` : ""}
      ${r.retirement_days_left !== null && r.retirement_days_left !== undefined ? `<span class="adv-dday-pill ${r.retirement_days_left <= 45 ? "is-urgent" : "is-soon"}">${retirementLabel(r.retirement_days_left)} (${esc(r.retirement_date)})</span>` : ""}
    `;
    document.getElementById("advSharedDrawerTitle").textContent = r.title_ko;
    document.getElementById("advSharedDrawerSub").innerHTML = [
      `조치가 필요한 리소스 ${r.active_count}개 (평가 ${r.total_evaluated}개)`, `확인 시각 ${advLocalTime(r.last_refreshed_at)}`,
    ].map((t) => `<span>${esc(t)}</span>`).join(" · ");

    const openInRulesBtn = document.getElementById("advSharedOpenInRulesBtn");
    if (openInRulesBtn) openInRulesBtn.hidden = activePanelId() === "rules";

    const DISP_LABELS = {
      complete: "완료 표시",
      postpone: "14일 연기",
      dismiss: "예외 처리",
      reopen: "다시 열기",
    };

    const techRows = [["규칙 ID", r.id], ["조치 유형", r.action_type_ref], ["조치 위험 등급", r.risk_tier], ["평가 기준", r.waf_ref]].filter(([, v]) => v);
    const filtered = (r.instances || []).filter((i) => i.effective_bucket === st.detailTab);
    const body = document.getElementById("advSharedDrawerBody");
    body.innerHTML = `
      <div class="adv-status-banner" id="advDrawerStatusBanner" role="status" aria-live="polite"${st.statusBanner ? "" : " hidden"}>
        <span>${esc(st.statusBanner)}</span>
        <button type="button" class="cs-btn cs-btn-sm" id="advDismissBannerBtn">확인</button>
      </div>
      <div class="adv-tradeoff-box" data-drawer-block="summary">
        <div class="adv-tradeoff-head"><strong>요약</strong><a class="cs-btn cs-btn-sm" href="${esc(r.learn_more_url)}" target="_blank" rel="noopener">공식 문서 ↗</a></div>
        <div style="font-size:13px;line-height:1.55;">${esc(advPlain(r.description_ko))}</div>
        ${r.benefits_ko ? `<div style="font-size:12.5px;"><strong>조치하면 좋아지는 점</strong><div style="color:var(--cs-text-soft);margin-top:2px;">${esc(advPlain(r.benefits_ko))}</div></div>` : ""}
      </div>
      ${r.remediation_ko ? `
        <div class="adv-tradeoff-box" data-drawer-block="actions">
          <div class="adv-tradeoff-head"><strong>지금 할 일</strong><span class="adv-pill"><span>서비스 중단</span> · <span>${esc(advLabel(r.downtime_class))}</span></span></div>
          <div style="font-size:13px;line-height:1.55;">${esc(advPlain(r.remediation_ko))}</div>
        </div>` : ""}
      <div class="adv-two-col">
        <div class="adv-tradeoff-box">
          <div class="adv-tradeoff-head"><strong>비용</strong>${r.total_yearly_savings_usd > 0 ? `<span class="adv-carbon-pill">추정 연 ${fmtUsd(r.total_yearly_savings_usd)} 절감</span>` : costPill(r.cost_implication_tier)}</div>
          <ul class="adv-tradeoff-list">${(r.cost_factors || []).map((f) => `<li>${esc(advPlain(f))}</li>`).join("")}</ul>
          ${r.total_yearly_carbon_kg_co2e > 0 ? `<div><span class="adv-carbon-pill">탄소 감축: ${esc(r.total_yearly_carbon_kg_co2e)} kgCO2e/년</span></div>` : ""}
        </div>
        <div class="adv-tradeoff-box">
          <div class="adv-tradeoff-head"><strong>적용 전에 확인할 점</strong></div>
          <ul class="adv-tradeoff-list">${[r.reliability_tradeoff_ko, r.odin_verdict_ko].filter(Boolean).map((f) => `<li>${esc(advPlain(f))}</li>`).join("")}</ul>
        </div>
      </div>

      ${(r.cluster_hints || []).length ? `
        <div class="adv-tradeoff-box">
          <div class="adv-tradeoff-head"><strong>같은 원인으로 묶인 리소스</strong><span class="adv-pill is-human">공통 템플릿 한 곳만 고치면 됩니다</span></div>
          ${r.cluster_hints.map((h) => `<div style="font-size:12.5px;color:var(--cs-text-soft);">• <strong>${esc(h.pattern)}</strong> (${esc(h.count)}개): ${esc(h.suggestion)}</div>`).join("")}
        </div>
      ` : ""}

      ${renderReviewFixHtml(st.reviewFixPlan)}

      <div class="adv-tradeoff-box">
        <div class="adv-tradeoff-head">
          <strong>영향받는 리소스</strong>
          <span style="font-size:12px;color:var(--cs-text-soft);">행을 누르면 확인된 설정과 연결된 리소스를 볼 수 있습니다.</span>
        </div>
        <div class="adv-state-tabs" role="tablist">
          ${[
            ["active", "조치 필요", r.active_count],
            ["completed", "완료 · 이상 없음", r.completed_count],
            ["postponed", "연기됨", r.postponed_count],
            ["dismissed", "예외 처리", r.dismissed_count],
          ].map(([k, lbl, cnt]) => `<button type="button" role="tab" class="adv-state-tab ${st.detailTab === k ? "is-active" : ""}" aria-selected="${st.detailTab === k}" data-adv-dtab="${esc(k)}">${esc(lbl)} <span class="adv-state-count">${esc(cnt)}</span></button>`).join("")}
        </div>
        <div class="adv-bulk-bar">
          <span id="advSharedSelCnt">선택 ${st.selectedResIds.size}개</span>
          <div class="adv-inline-bar">
            <input type="text" class="cs-input" id="advSharedReasonInput" value="${esc(st.pendingConfirm?.reason || (window.fdaiV1I18n?.t?.(ADV_DEFAULT_REASON) ?? ADV_DEFAULT_REASON))}" placeholder="연기 또는 예외 사유 (8자 이상)" aria-label="연기 또는 예외 사유" style="min-width:190px;height:30px;font-size:12px;">
            <button type="button" class="cs-btn cs-btn-sm cs-btn-primary" id="advSharedReviewFixBtn" ${st.reviewFixLoading ? "disabled aria-busy=\"true\"" : ""} data-ut-title="사전 검증과 수정 코드 초안" data-ut-body="안전 조건을 확인하고 수정 코드 초안을 만들어 아래에 보여 줍니다. 리소스는 바뀌지 않습니다.">${st.reviewFixLoading ? "사전 검증 중…" : "사전 검증 · Fix PR 초안"}</button>
            <button type="button" class="cs-btn cs-btn-sm" data-adv-disp="complete" data-ut-title="완료로 기록" data-ut-body="선택한 리소스를 완료로 기록합니다. 한 번 더 확인한 뒤 기록하며 Azure 리소스는 바뀌지 않습니다.">완료 표시</button>
            <button type="button" class="cs-btn cs-btn-sm" data-adv-disp="postpone" data-ut-title="14일 연기" data-ut-body="선택한 리소스의 권장 사항을 14일 동안 미룹니다. 사유를 적고 한 번 더 확인해야 합니다.">14일 연기</button>
            <button type="button" class="cs-btn cs-btn-sm" data-adv-disp="dismiss" data-ut-title="예외 처리" data-ut-body="선택한 리소스를 이 규칙의 예외로 기록합니다. 사유를 적고 한 번 더 확인해야 합니다.">예외 처리</button>
            ${st.detailTab !== "active" ? `<button type="button" class="cs-btn cs-btn-sm" data-adv-disp="reopen" data-ut-title="다시 열기" data-ut-body="선택한 리소스를 조치 필요 목록으로 되돌립니다. 한 번 더 확인해야 합니다.">다시 열기</button>` : ""}
          </div>
        </div>
        ${r[`${st.detailTab}_count`] > filtered.length ? `<div style="font-size:12px;color:var(--cs-text-soft);">리소스가 많아 ${esc(filtered.length)}개만 표시합니다.</div>` : ""}
        ${st.pendingConfirm ? `
          <div class="adv-inline-confirm" id="advPendingConfirmBox" role="region" aria-label="기록 전 확인">
            <div class="adv-inline-confirm-head">
              <strong>선택한 리소스 ${st.pendingConfirm.ids.length}개를 기록할까요? → ${esc(DISP_LABELS[st.pendingConfirm.action] || st.pendingConfirm.action)}</strong>
              <span class="adv-pill">상태만 기록 · Azure 리소스는 바뀌지 않음</span>
            </div>
            <div style="color:var(--cs-text-soft);">기록 사유: ${esc(st.pendingConfirm.reason || "(사유 없음)")}</div>
            <div class="adv-inline-confirm-actions">
              <button type="button" class="cs-btn cs-btn-sm cs-btn-primary" id="advConfirmExecBtn">기록하기</button>
              <button type="button" class="cs-btn cs-btn-sm" id="advConfirmCancelBtn">취소</button>
            </div>
          </div>
        ` : ""}
        <div class="adv-inline-table-wrap">
          <table class="adv-inline-table">
            <thead>
              <tr>
                <th style="width:30px;"><input type="checkbox" id="advSharedSelAll" aria-label="리소스 전체 선택"></th>
                <th>리소스</th>
                <th>상태</th>
                <th>리소스 그룹 · 리전</th>
                <th>연결</th>
                <th>조치</th>
              </tr>
            </thead>
            <tbody>
              ${filtered.length ? filtered.map((inst) => {
                const exp = st.expandedResId === inst.resource_id;
                const badge = inst.customer_state === "originally_compliant"
                  ? `<span class="adv-pill is-low">이상 없음</span>`
                  : inst.customer_state === "manually_completed"
                  ? `<span class="adv-pill is-medium">수동 완료</span>`
                  : inst.customer_state === "postponed"
                  ? `<span class="adv-pill is-medium">연기 ~${esc((inst.postponed_until || "").slice(0, 10))}</span>`
                  : inst.customer_state === "dismissed"
                  ? `<span class="adv-pill">예외</span>`
                  : `<span class="adv-pill is-high">조치 필요</span>`;
                return `
                  <tr class="adv-click-row" data-adv-exp="${esc(inst.resource_id)}">
                    <td data-adv-stop-prop="1"><input type="checkbox" class="adv-shared-rcb" value="${esc(inst.resource_id)}" ${st.selectedResIds.has(inst.resource_id) ? "checked" : ""}></td>
                    <td><strong>${esc(inst.resource_name)}</strong><div style="font-size:12px;color:var(--cs-text-soft);"><span>${esc(advType(inst.resource_type))}</span>${inst.environment && inst.environment !== "unspecified" ? ` · <span>환경</span> ${esc(inst.environment)}` : ""}</div></td>
                    <td>${badge}</td>
                    <td>${inst.resource_type === "resource-group" ? esc(inst.location) : `${esc(inst.resource_group)} (${esc(inst.location)})`}</td>
                    <td><span class="adv-pill">${esc(inst.neighbors_count)}개</span></td>
                    <td data-adv-stop-prop="1"><button type="button" class="cs-btn cs-btn-sm" data-adv-sfix="${esc(inst.resource_id)}" ${st.reviewFixLoading ? "disabled" : ""} data-ut-title="이 리소스만 사전 검증" data-ut-body="안전 조건을 확인하고 수정 코드 초안을 만들어 아래에 보여 줍니다. 리소스는 바뀌지 않습니다.">사전 검증</button></td>
                  </tr>
                  ${exp ? `
                    <tr><td colspan="6" style="background:var(--cs-shade);">
                      <div class="adv-two-col">
                        <div><div style="font-size:12px;font-weight:700;margin-bottom:4px;">확인된 설정</div>${advEvidenceRows(inst.evidence).map(([k, v]) => `<div class="drawer-fact-row"><span style="color:var(--cs-text-soft);">${esc(k)}</span><strong style="text-align:right;overflow-wrap:anywhere;">${esc(v)}</strong></div>`).join("") || `<div style="font-size:12px;color:var(--cs-text-soft);">정리해서 보여 줄 설정이 없습니다. 원본 기록을 확인하세요.</div>`}</div>
                        <div><div style="font-size:12px;font-weight:700;margin-bottom:4px;">연결된 리소스와 기록 (${esc(inst.neighbors_count)}개)</div>
                          ${(inst.neighbors || []).length ? `<ul class="adv-tradeoff-list">${inst.neighbors.map((n) => `<li><span>${esc((ADV_LINK_KO[n.link_type] || [])[n.direction === "in" ? 1 : 0] || "연결된 항목")}</span>: <span style="overflow-wrap:anywhere;">${esc(n.target.split("/").pop())}</span></li>`).join("")}</ul>` : `<div style="font-size:12px;color:var(--cs-text-soft);">직접 연결된 리소스가 없습니다.</div>`}
                        </div>
                      </div>
                      <details class="drawer-tech-details" style="margin-top:10px;">
                        <summary><span>원본 기록</span><span class="drawer-tech-hint">펼쳐서 확인</span></summary>
                        <pre class="adv-code-box" data-code-lang="json" data-code-title="${esc(inst.resource_name)}">${esc(JSON.stringify({ resource_id: inst.resource_id, evidence: inst.evidence, neighbors: inst.neighbors }, null, 2))}</pre>
                      </details>
                    </td></tr>
                  ` : ""}
                `;
              }).join("") : `<tr><td colspan="6" style="text-align:center;padding:16px;color:var(--cs-text-soft);">이 상태의 리소스가 없습니다.</td></tr>`}
            </tbody>
          </table>
        </div>
      </div>
      <div class="adv-inline-bar" role="group" aria-label="권장 사항 평가">
        <span style="font-size:12px;color:var(--cs-text-soft);">이 권장 사항이 도움이 됐나요?</span>
        <button type="button" class="cs-btn cs-btn-sm${st.feedbackChoice === "yes" ? " is-active" : ""}" aria-pressed="${st.feedbackChoice === "yes"}" data-adv-fb="yes" data-ut-title="도움이 됨" data-ut-body="평가를 기록해 다음 권장 사항에 반영합니다. 리소스는 바뀌지 않습니다.">도움이 됨</button>
        <button type="button" class="cs-btn cs-btn-sm${st.feedbackChoice === "no" ? " is-active" : ""}" aria-pressed="${st.feedbackChoice === "no"}" data-adv-fb="no" data-ut-title="잘못됨 · 개선 필요" data-ut-body="평가를 기록해 규칙을 고치는 데 씁니다. 리소스는 바뀌지 않습니다.">잘못됨 · 개선 필요</button>
        <span id="advSharedFbMsg" style="font-size:12px;color:var(--sig-live-text);"></span>
      </div>
      <details class="drawer-tech-details" data-drawer-block="evidence">
        <summary><span>추적 참조 ID (${techRows.length}건)</span><span class="drawer-tech-hint">펼쳐서 확인</span></summary>
        <div class="drawer-tech-list">${techRows.map(([k, v]) => `<div class="drawer-tech-row"><span>${esc(k)}</span><code class="cell-mono">${esc(v)}</code></div>`).join("")}</div>
      </details>
    `;

    body.querySelectorAll("[data-adv-dtab]").forEach((b) => {
      b.addEventListener("click", () => {
        st.detailTab = b.getAttribute("data-adv-dtab") || "active";
        st.selectedResIds.clear();
        renderDrawerBody();
      });
    });
    body.querySelectorAll("tr[data-adv-exp]").forEach((tr) => {
      tr.addEventListener("click", () => {
        const id = tr.getAttribute("data-adv-exp");
        st.expandedResId = st.expandedResId === id ? null : id;
        renderDrawerBody();
      });
    });
    body.querySelectorAll(".adv-shared-rcb").forEach((cb) => {
      cb.addEventListener("change", () => {
        if (cb.checked) st.selectedResIds.add(cb.value);
        else st.selectedResIds.delete(cb.value);
        const el = document.getElementById("advSharedSelCnt");
        if (el) el.textContent = `선택 ${st.selectedResIds.size}개`;
      });
    });
    document.getElementById("advSharedSelAll")?.addEventListener("change", (e) => {
      filtered.forEach((i) => {
        if (e.target.checked) st.selectedResIds.add(i.resource_id);
        else st.selectedResIds.delete(i.resource_id);
      });
      renderDrawerBody();
    });
    document.getElementById("advDismissBannerBtn")?.addEventListener("click", () => {
      st.statusBanner = "";
      renderDrawerBody();
    });
    const runFix = async (ids, label) => {
      const targetIds = Array.isArray(ids) && ids.length ? ids : filtered.slice(0, 1).map((i) => i.resource_id);
      if (!targetIds.length) {
        st.statusBanner = "사전 검증할 대상 리소스가 없습니다.";
        renderDrawerBody();
        return;
      }
      st.reviewFixLoading = true;
      st.pendingConfirm = null;
      st.statusBanner = `${label || `${targetIds.length}개 리소스`} 사전 검증과 수정 코드 초안을 만들고 있습니다. 리소스는 바뀌지 않습니다.`;
      renderDrawerBody();
      const plan = await fetchJson(`/api/v1/advisor/recommendations/${encodeURIComponent(r.id)}/review-fix`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ resource_ids: targetIds }),
      }, "adv_review_fix");
      st.reviewFixLoading = false;
      if (plan) {
        st.reviewFixPlan = plan;
        st.statusBanner = `사전 검증을 마쳤습니다. 대상 ${esc(plan.target_count)}개의 수정 코드 초안을 만들었고 리소스는 바뀌지 않았습니다.`;
        renderDrawerBody();
        const box = document.getElementById("advReviewFixBox");
        if (box) {
          box.scrollIntoView({ behavior: "smooth", block: "start" });
          box.focus({ preventScroll: true });
          window.fdaiV1Shimmer?.border?.(box, 1200);
        }
      } else {
        st.statusBanner = "사전 검증 요청을 완료하지 못했습니다. 상단 오류 안내를 확인해 주세요.";
        renderDrawerBody();
      }
    };
    document.getElementById("advSharedReviewFixBtn")?.addEventListener("click", () => {
      const ids = Array.from(st.selectedResIds);
      runFix(ids, ids.length ? `선택 ${ids.length}개 리소스` : "대표 리소스");
    });
    body.querySelectorAll("[data-adv-sfix]").forEach((b) => {
      b.addEventListener("click", () => {
        const rid = b.getAttribute("data-adv-sfix");
        const hit = filtered.find((i) => i.resource_id === rid);
        runFix([rid], hit ? hit.resource_name : "단일 리소스");
      });
    });
    body.querySelectorAll("[data-adv-disp]").forEach((b) => {
      b.addEventListener("click", () => {
        const action = b.getAttribute("data-adv-disp");
        const ids = Array.from(st.selectedResIds);
        if (!ids.length) {
          st.statusBanner = "왼쪽 체크박스에서 기록할 리소스를 1개 이상 선택해 주세요.";
          renderDrawerBody();
          document.getElementById("advSharedSelAll")?.focus();
          return;
        }
        const reason = (document.getElementById("advSharedReasonInput")?.value || "").trim();
        if ((action === "postpone" || action === "dismiss") && reason.length < 8) {
          advShowError("연기하거나 예외로 처리하려면 사유를 8자 이상 적어 주세요.");
          document.getElementById("advSharedReasonInput")?.focus();
          return;
        }
        st.pendingConfirm = { action, ids, reason };
        renderDrawerBody();
        document.getElementById("advPendingConfirmBox")?.scrollIntoView({ behavior: "smooth", block: "nearest" });
      });
    });
    document.getElementById("advConfirmCancelBtn")?.addEventListener("click", () => {
      st.pendingConfirm = null;
      renderDrawerBody();
    });
    document.getElementById("advConfirmExecBtn")?.addEventListener("click", async () => {
      const pending = st.pendingConfirm;
      if (!pending) return;
      const execBtn = document.getElementById("advConfirmExecBtn");
      if (execBtn) { execBtn.disabled = true; execBtn.textContent = "기록 중…"; }
      const ok = await fetchJson(`/api/v1/advisor/recommendations/${encodeURIComponent(r.id)}/disposition`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ resource_ids: pending.ids, action: pending.action, reason: pending.reason, postpone_days: 14 }),
      }, "adv_disp");
      st.pendingConfirm = null;
      if (ok) {
        await openRuleDrawer(r.id);
        st.statusBanner = `${pending.ids.length}개 리소스의 상태를 기록했습니다: ${DISP_LABELS[pending.action] || pending.action}. Azure 리소스는 바뀌지 않았습니다.`;
        renderDrawerBody();
        enhanceActivePanel(true);
      } else {
        renderDrawerBody();
      }
    });
    body.querySelectorAll("[data-adv-fb]").forEach((b) => {
      b.addEventListener("click", async () => {
        const val = b.getAttribute("data-adv-fb");
        const helpful = val === "yes";
        b.disabled = true;
        const res = await fetchJson(`/api/v1/advisor/recommendations/${encodeURIComponent(r.id)}/feedback`, {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ helpful, reason: helpful ? "operator_helpful" : "needs_tuning" }),
        }, "adv_fb");
        b.disabled = false;
        if (res) {
          st.feedbackChoice = val;
          body.querySelectorAll("[data-adv-fb]").forEach((btn) => {
            const on = btn.getAttribute("data-adv-fb") === val;
            btn.classList.toggle("is-active", on);
            btn.setAttribute("aria-pressed", String(on));
          });
          const el = document.getElementById("advSharedFbMsg");
          if (el) el.textContent = `평가를 기록했습니다 (이 규칙의 평가 ${res.total_feedback_for_rule}건)`;
        }
      });
    });
    if (window.fdaiCodeHighlight && typeof window.fdaiCodeHighlight.enhanceAll === "function") {
      window.fdaiCodeHighlight.enhanceAll(body);
    }
  }

  /* ── 1. /overview/dashboard (1-line KPI parity + synced #fdaiDrawer Advisor section + compact bottom disclosure) ── */
  function syncGovCardFooterAndDrawer(govCard, data) {
    if (!govCard || !data) return;
    // Remove any legacy extra second line so all 4 KPI cards keep identical 1-line footer height
    govCard.querySelectorAll("[data-adv-kpi-line]").forEach((el) => el.remove());

    const s = data.summary || {};
    const foots = govCard.querySelectorAll(".kpi-foot span");
    if (foots[1]) {
      const rawNextText = data.measured
        ? `포스처 ${esc(data.overall_score_pct)}% · 은퇴 ${esc(s.active_retirements ?? 0)}건`
        : "포스처 미측정";
      const nextText =
        window.fdaiV1I18n && typeof window.fdaiV1I18n.t === "function"
          ? window.fdaiV1I18n.t(rawNextText)
          : rawNextText;
      if (foots[1].textContent !== nextText) {
        foots[1].textContent = nextText;
      }
      foots[1].setAttribute("data-ut-title", "Advisor 포스처 요약");
      foots[1].setAttribute(
        "data-ut-body",
        data.measured
          ? `종합 ${esc(data.overall_score_pct)}% · 활성 권장 ${esc(s.active_recommendations)}/${s.total_rules_evaluated} · 서비스 은퇴 ${s.active_retirements}건 · 연 추정 절감 ${fmtUsd(s.total_yearly_savings_usd)}`
          : "PostgreSQL 실제 자산 목록 미연결 (미측정 유지)"
      );
    }

    // Merge Advisor facts cleanly into govCard's data-drawer-facts without duplicating
    const baseFacts = (govCard.getAttribute("data-drawer-facts") || "")
      .split(";")
      .filter((p) => p && !p.startsWith("Advisor 포스처|") && !p.startsWith("개선 권장 · 은퇴|"));
    if (data.measured) {
      const pText = (data.pillars || [])
        .map((p) => `${p.label_ko} ${p.measured ? `${esc(p.score_pct)}%` : "미측정"}`)
        .join(" · ");
      baseFacts.push(`Advisor 포스처|${esc(data.overall_score_pct)}% (${pText})`);
      baseFacts.push(
        `개선 권장 · 은퇴|활성 ${esc(s.active_recommendations)}/${s.total_rules_evaluated}규칙 · 은퇴 ${s.active_retirements}건 · 연 추정 절감 ${fmtUsd(s.total_yearly_savings_usd)}`
      );
    } else {
      baseFacts.push("Advisor 포스처|미측정 (not-measured)");
    }
    const mergedFacts = baseFacts.join(";");
    if (govCard.getAttribute("data-drawer-facts") !== mergedFacts) {
      govCard.setAttribute("data-drawer-facts", mergedFacts);
    }
    govCard.setAttribute("data-adv-gov-card", "1");
  }

  function renderAdvisorInSharedOverviewDrawer(isGovCard) {
    const panel = document.querySelector("#fdaiDrawerPanel .drawer-body");
    if (!panel) return;
    let sec = document.getElementById("advOverviewDrawerSection");
    if (!isGovCard || !st.overview) {
      if (sec) sec.hidden = true;
      return;
    }
    if (!sec) {
      sec = document.createElement("div");
      sec.id = "advOverviewDrawerSection";
      sec.className = "adv-tradeoff-box";
      sec.style.marginTop = "12px";
      panel.appendChild(sec);
    }
    sec.hidden = false;
    const data = st.overview;
    const s = data.summary || {};
    const pillarsHtml = (data.pillars || [])
      .map(
        (p) =>
          `<a class="adv-pill" href="/governance/rules?framework=adv-waf&adv_pillar=${encodeURIComponent(p.pillar)}">${esc(p.label_ko)} <strong>${p.measured ? `${esc(p.score_pct)}%` : "미측정"}</strong></a>`
      )
      .join("");
    const qw = (data.quick_wins || []).slice(0, 3);
    sec.innerHTML = `
      <div class="adv-tradeoff-head">
        <strong>Well-Architected Advisor 포스처 (${data.measured ? `${esc(data.overall_score_pct)}%` : "미측정"})</strong>
        <span class="adv-pill ${data.measured ? "is-low" : ""}">활성 ${esc(s.active_recommendations ?? "-")}/${esc(s.total_rules_evaluated ?? "-")} · 은퇴 ${esc(s.active_retirements ?? 0)}건</span>
      </div>
      <div class="adv-inline-bar">${pillarsHtml}</div>
      ${qw.length ? `
        <div style="display:flex;flex-direction:column;gap:6px;margin-top:4px;">
          <div style="font-size:12px;font-weight:700;color:var(--cs-text-soft);">먼저 하면 좋은 개선 항목 (누르면 상세 보기)</div>
          ${qw.map((r) => `
            <button type="button" class="adv-rec-btn" data-adv-drawer-jump="${esc(r.id)}" style="display:flex;align-items:center;justify-content:space-between;gap:8px;padding:7px 10px;border:1px solid var(--cs-hairline);border-radius:6px;background:var(--cs-card);width:100%;">
              <span style="min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">${esc(r.title_ko)}</span>
              <span class="adv-score-delta-pill">+${esc(r.potential_score_increase_pct)}%p</span>
            </button>
          `).join("")}
        </div>
      ` : ""}
      <div class="adv-inline-bar" style="margin-top:4px;">
        <a class="cs-btn cs-btn-sm" href="/overview/verticals">점수 · What-If →</a>
        <a class="cs-btn cs-btn-sm" href="/governance/rules?framework=adv-waf">전체 권장사항 · 은퇴 →</a>
      </div>
    `;
    sec.querySelectorAll("[data-adv-drawer-jump]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const ruleId = btn.getAttribute("data-adv-drawer-jump");
        document.getElementById("fdaiDrawerClose")?.click();
        if (ruleId) openRuleDrawer(ruleId);
      });
    });
  }

  function wireGovCardDrawerBridge(govCard) {
    if (!govCard || govCard.dataset.advBridgeWired === "1") return;
    govCard.dataset.advBridgeWired = "1";

    // Re-sync 1-line footer & drawer facts if overview.html live hydration updates cards[3]
    let syncing = false;
    const obs = new MutationObserver(() => {
      if (syncing || !st.overview) return;
      syncing = true;
      try {
        syncGovCardFooterAndDrawer(govCard, st.overview);
      } finally {
        syncing = false;
      }
    });
    obs.observe(govCard, { childList: true, subtree: true, characterData: true, attributes: true, attributeFilter: ["data-drawer-facts"] });
    window.addEventListener("fdai:locale-change", () => {
      if (st.overview && document.contains(govCard)) {
        syncGovCardFooterAndDrawer(govCard, st.overview);
      }
    });

    // Delegate click across dashboard triggers so #fdaiDrawer always matches the clicked card
    if (!document.body.dataset.advDrawerClickWired) {
      document.body.dataset.advDrawerClickWired = "1";
      document.addEventListener("click", (e) => {
        const trg = e.target instanceof Element ? e.target.closest("[data-drawer-title]") : null;
        if (!trg) return;
        const isGov = trg.getAttribute("data-adv-gov-card") === "1";
        setTimeout(() => renderAdvisorInSharedOverviewDrawer(isGov), 30);
      });
    }
  }

  async function enhanceDashboard(forceRefresh) {
    const panel = document.querySelector('.panel-view[data-panel-id="dashboard"]');
    if (!panel || panel.hidden) return;
    const qs = new URLSearchParams({ rg: st.rg, ri_term: st.riTerm, ri_lookback: String(st.riLookback) });
    if (forceRefresh) qs.set("refresh", "1");
    const data = await fetchJson(`/api/v1/advisor/overview?${qs}`, null, "adv_ov");
    if (!data) return;
    st.overview = data;

    // 1a. Keep all 4 KPI cards at identical 1-line footer height & sync #fdaiDrawer
    const kpiCards = panel.querySelectorAll(".kpi-grid > *");
    const govCard = kpiCards[3];
    if (govCard) {
      syncGovCardFooterAndDrawer(govCard, data);
      wireGovCardDrawerBridge(govCard);
    }

    // 1b. Mount Well-Architected advisor summary inside dashboard right rail (#ovDashAdvisorSlot) when available, else fallback below dashboard grid
    const railSlot = panel.querySelector("#ovDashAdvisorSlot");
    let box = panel.querySelector("#advDashInlineMount");
    if (!box) {
      box = document.createElement("details");
      box.id = "advDashInlineMount";
      box.className = "adv-inline-disclosure";
      if (railSlot) {
        box.open = true;
        railSlot.appendChild(box);
      } else {
        box.style.gridColumn = "1 / -1";
        panel.appendChild(box);
      }
    } else if (railSlot && box.parentElement !== railSlot) {
      box.style.gridColumn = "";
      box.open = true;
      railSlot.appendChild(box);
    }
    const s = data.summary || {};
    const pills = (data.pillars || [])
      .map((p) => `<a class="adv-pill" href="/governance/rules?framework=adv-waf&adv_pillar=${encodeURIComponent(p.pillar)}" data-adv-stop-prop="1"><span>${esc(p.label_ko)}</span><strong>${p.measured ? `${esc(p.score_pct)}%` : "미측정"}</strong></a>`)
      .join(" ");
    const qw = (data.quick_wins || []).slice(0, railSlot ? 3 : 4);
    const sh = data.service_health_status;
    const shUnknown = Boolean(sh) && sh.state !== "measured";
    const shMessage = shUnknown ? (currentLang() === "en" ? sh.message : sh.message_ko) : "";
    const shStateText = shUnknown ? serviceHealthStateText(sh.state, "ko") : "";
    const shNote = shUnknown
      ? `<span class="adv-pill" data-ut-title="Service Health 상태" data-ut-body="${esc(shMessage)}"><span>Service Health</span><strong>${esc(shStateText)}</strong></span>`
      : "";
    if (railSlot) {
      const shortPillarLabel = (p) => {
        const key = String(p.pillar || "").toLowerCase();
        if (key === "cost") return "비용";
        if (key === "security") return "보안";
        if (key === "reliability") return "신뢰성";
        if (key === "operational_excellence") return "운영";
        if (key === "performance") return "성능";
        return String(p.label_ko || key).slice(0, 4);
      };
      const CIRC = 2 * Math.PI * 16; // ~100.53
      const buildRingItem = ({ href, shortLbl, fullTitle, scorePct, measured, activeCnt, evalCnt, bodyText, tone, metaText }) => {
        const pct = measured && typeof scorePct === "number" ? Math.max(0, Math.min(100, scorePct)) : 0;
        const dashOffset = (CIRC * (1 - pct / 100)).toFixed(2);
        const strokeColor = !measured
          ? "var(--cs-hairline)"
          : pct >= 70
            ? "var(--sig-live)"
            : pct >= 40
              ? "var(--sig-auto)"
              : "var(--sig-sre)";
        const centerTxt = measured ? `${Math.round(pct)}%` : "—";
        const valText = measured ? `${esc(scorePct)}%` : "미측정";
        const defaultBody = measured
          ? `${fullTitle} 실측 포스처 점수 ${esc(scorePct)}%${typeof activeCnt === "number" ? ` · 개선 권장 ${esc(activeCnt)}건` : ""}${typeof evalCnt === "number" ? ` (평가 ${esc(evalCnt)}건)` : ""}`
          : (bodyText || "아직 수집된 데이터가 없습니다.");
        const tag = href ? "a" : "div";
        const hrefAttr = href ? ` href="${esc(href)}" data-adv-stop-prop="1"` : ` tabindex="0" role="note"`;
        return `<${tag} class="adv-ring-item${measured ? "" : " is-unmeasured"}"${hrefAttr} data-ut-title="${esc(fullTitle)}" data-ut-val="${esc(valText)}" data-ut-body="${esc(bodyText || defaultBody)}" data-ut-meta="${esc(metaText || (href ? "클릭하여 해당 필러 규칙 보기" : "아직 측정하지 않음"))}" data-ut-tone="${esc(tone || (measured ? (pct >= 70 ? "live" : pct >= 40 ? "auto" : "sre") : "auto"))}">
          <svg class="adv-ring-svg" viewBox="0 0 44 44" aria-hidden="true">
            <circle cx="22" cy="22" r="16" fill="none" stroke="${measured ? "var(--cs-hairline-soft)" : "var(--cs-hairline)"}" stroke-width="${measured ? "3.2" : "1.6"}"${measured ? "" : ' stroke-dasharray="2.5 3.5" stroke-linecap="round"'} />
            ${measured ? `<circle cx="22" cy="22" r="16" fill="none" stroke="${strokeColor}" stroke-width="3.2" stroke-linecap="round" stroke-dasharray="${CIRC.toFixed(2)}" stroke-dashoffset="${dashOffset}" transform="rotate(-90 22 22)" />` : ""}
            <text x="22" y="22.5" text-anchor="middle" dominant-baseline="central" class="adv-ring-val">${esc(centerTxt)}</text>
          </svg>
          <span class="adv-ring-lbl">${esc(shortLbl)}</span>
        </${tag}>`;
      };
      const pillarRings = (data.pillars || []).map((p) => buildRingItem({
        href: `/governance/rules?framework=adv-waf&adv_pillar=${encodeURIComponent(p.pillar)}`,
        shortLbl: shortPillarLabel(p),
        fullTitle: `Well-Architected · ${p.label_ko}`,
        scorePct: p.score_pct,
        measured: Boolean(p.measured),
        activeCnt: p.active_recommendations,
        evalCnt: p.evaluated_count,
      }));
      if (shUnknown) {
        pillarRings.push(buildRingItem({
          href: "",
          shortLbl: "상태",
          fullTitle: "Azure Service Health",
          scorePct: null,
          measured: false,
          bodyText: shMessage,
          tone: "auto",
          metaText: shStateText,
        }));
      }
      box.innerHTML = `
        <summary>
          <span>Well-Architected 개선 권장</span>
          <span class="disc-meta">${data.measured ? `${esc(data.overall_score_pct)}% · 활성 ${esc(s.active_recommendations)}건 · 추정 연 ${fmtUsd(s.total_yearly_savings_usd)}` : "미측정"}</span>
        </summary>
        <div class="adv-inline-body">
          <div class="adv-rail-ring-row" role="list" aria-label="Well-Architected 6대 영역 원형 점수">${pillarRings.join("")}</div>
          <div class="adv-rail-qw-list">
            ${qw.length ? qw.map((r) => `
              <button type="button" class="adv-rail-qw-item" data-adv-open="${esc(r.id)}" data-action-surface="sidebar">
                <span class="adv-rail-qw-title">${esc(r.title_ko)}</span>
                <span class="adv-rail-qw-meta">
                  <span>${esc(r.pillar_label_ko)} · ${esc(r.active_count)}/${esc(r.total_evaluated)}</span>
                  <span class="adv-score-delta-pill">+${esc(r.potential_score_increase_pct)}%p</span>
                </span>
              </button>
            `).join("") : `<div style="font-size:12px;color:var(--cs-text-soft);padding:6px 2px;">활성 Quick-Win 없음 또는 미측정 상태</div>`}
          </div>
          <div class="adv-inline-bar" style="justify-content:space-between;padding-top:2px;">
            <a class="cs-btn cs-btn-sm" href="/overview/verticals">점수 · What-If →</a>
            <div class="adv-inline-bar">
              <a class="cs-btn cs-btn-sm" href="/governance/rules?framework=adv-waf">전체 32규칙 →</a>
              <a class="cs-btn cs-btn-sm" href="/api/v1/advisor/export?format=xlsx">Excel</a>
              <a class="cs-btn cs-btn-sm" href="/api/v1/advisor/export?format=csv">CSV</a>
            </div>
          </div>
        </div>
      `;
    } else {
      box.innerHTML = `
        <summary>
          <span>Well-Architected 개선 권장 · 포스처 요약 (${data.measured ? `${esc(data.overall_score_pct)}% · 활성 ${esc(s.active_recommendations)}건 · 연 추정 절감 ${fmtUsd(s.total_yearly_savings_usd)}` : "미측정"})</span>
          <span class="adv-inline-bar">${pills} ${shNote}</span>
        </summary>
        <div class="adv-inline-body">
          <div class="adv-inline-bar" style="justify-content:space-between;">
            <span style="font-size:12.5px;color:var(--cs-text-soft);">먼저 하면 좋은 개선 항목입니다. 누르면 이유와 조치 방법을 볼 수 있습니다.</span>
            <div class="adv-inline-bar">
              <a class="cs-btn cs-btn-sm" href="/overview/verticals">점수 · What-If →</a>
              <a class="cs-btn cs-btn-sm" href="/governance/rules?framework=adv-waf">전체 32규칙 · 은퇴 →</a>
              <a class="cs-btn cs-btn-sm" href="/api/v1/advisor/export?format=xlsx">Excel</a>
              <a class="cs-btn cs-btn-sm" href="/api/v1/advisor/export?format=csv">CSV</a>
            </div>
          </div>
          <div class="adv-inline-table-wrap">
            <table class="adv-inline-table">
              <thead><tr><th>권장사항 (Quick-Win Top 4)</th><th>필러 · 담당</th><th>활성 리소스</th><th>점수 상승</th><th>비용 파급 / 추정 절감</th></tr></thead>
              <tbody>
                ${qw.length ? qw.map((r) => `
                  <tr class="adv-click-row" data-adv-open="${esc(r.id)}">
                    <td><button type="button" class="adv-rec-btn" data-adv-open="${esc(r.id)}">${esc(r.title_ko)}</button></td>
                    <td><span class="adv-pill">${esc(r.pillar_label_ko)} · ${esc(r.owner_agent)}</span></td>
                    <td><strong>${esc(r.active_count)}</strong> / ${esc(r.total_evaluated)}</td>
                    <td><span class="adv-score-delta-pill">+${esc(r.potential_score_increase_pct)}%p</span></td>
                    <td>${r.total_yearly_savings_usd > 0 ? `<span class="adv-carbon-pill">추정 연 ${fmtUsd(r.total_yearly_savings_usd)}</span>` : costPill(r.cost_implication_tier)}</td>
                  </tr>
                `).join("") : `<tr><td colspan="5" style="text-align:center;color:var(--cs-text-soft);padding:12px;">활성 Quick-Win 없음 또는 미측정 상태</td></tr>`}
              </tbody>
            </table>
          </div>
        </div>
      `;
    }
    bindOpenTriggers(box);
  }

  /* ── 2. /overview/verticals (In-place 5-Pillar Advisor Score + Formula + What-If Simulator) ── */
  async function enhanceVerticals(forceRefresh) {
    const panel = document.querySelector('.panel-view[data-panel-id="verticals"]');
    if (!panel || panel.hidden) return;
    const qs = new URLSearchParams({ rg: st.rg, ri_term: st.riTerm, ri_lookback: String(st.riLookback) });
    if (forceRefresh) qs.set("refresh", "1");
    const data = await fetchJson(`/api/v1/advisor/score?${qs}`, null, "adv_score");
    if (!data) return;
    st.score = data;

    let box = panel.querySelector("#advVertScoreMount");
    if (!box) {
      box = document.createElement("details");
      box.id = "advVertScoreMount";
      box.className = "adv-inline-disclosure";
      box.open = true;
      panel.appendChild(box);
    }
    const measuredPillars = (data.pillars || []).filter((p) => p.measured && p.score_pct !== null);
    const measuredPillarsCount = measuredPillars.length;
    const ranked = (data.ranked_recommendations || []).slice(0, 12);
    const ft = data.formula_transparency || {};
    box.innerHTML = `
      <summary>
        <span>Advisor 5대 필러 점수 · What-If 시뮬레이터 (종합 ${data.measured ? `${esc(data.overall_score_pct)}%` : "미측정"} · 실측 앵커)</span>
        <span class="adv-inline-bar">
          ${(data.pillars || []).map((p) => `<span class="adv-pill">${esc(p.label_ko)} <strong>${p.measured ? `${esc(p.score_pct)}%` : "미측정"}</strong></span>`).join("")}
        </span>
      </summary>
      <div class="adv-inline-body">
        <div class="adv-inline-bar" style="justify-content:space-between;align-items:center;">
          <div class="cs-meta-strip is-compact" aria-label="점수 산식 및 범위 요약">
            <span class="cs-meta-item tone-live"><span class="cs-dot" aria-hidden="true"></span><span class="cs-meta-item-v">실측 가중 점수</span></span>
            <span class="cs-meta-item"><span class="cs-meta-item-k">제외 리소스</span><span class="cs-meta-item-v">${esc(ft.excluded_resources_count ?? 0)}개</span></span>
            <details class="cs-meta-details">
              <summary>산식 상세 ▾</summary>
              <div class="cs-meta-popover" role="region" aria-label="Advisor 점수 산식 상세">
                <div class="cs-meta-popover-title">Advisor 점수 산식 · 범위 상세</div>
                <dl class="cs-meta-kv">
                  <dt>산식 버전</dt><dd class="is-mono">${esc(data.formula_version || "-")}</dd>
                  <dt>심각도 가중치</dt><dd>High 3 · Medium 2 · Low 1</dd>
                  <dt>제외 리소스</dt><dd>${esc(ft.excluded_resources_count ?? 0)}개</dd>
                  ${data.history_notice ? `<dt>이력 안내</dt><dd>${esc(data.history_notice)}</dd>` : ""}
                </dl>
              </div>
            </details>
          </div>
          <strong id="advVertWhatIfOut" style="font-size:13px;color:var(--sig-live-text);">체크박스로 목표 점수 시뮬레이션 (실측 ${measuredPillarsCount}필러)</strong>
        </div>
        <div class="adv-inline-table-wrap">
          <table class="adv-inline-table">
            <thead><tr><th style="width:32px;"></th><th>권장사항 (점수 상승 우선)</th><th>필러</th><th>잠재 점수 상승</th><th>활성 리소스</th><th>추정 절감 / 파급</th></tr></thead>
            <tbody>
              ${ranked.map((r) => `
                <tr class="adv-click-row" data-adv-open="${esc(r.id)}">
                  <td data-adv-stop-prop="1"><input type="checkbox" class="adv-vsim-cb" value="${esc(r.id)}" ${st.simSelected.has(r.id) ? "checked" : ""}></td>
                  <td><button type="button" class="adv-rec-btn" data-adv-open="${esc(r.id)}">${esc(r.title_ko)}</button></td>
                  <td><span class="adv-pill">${esc(r.pillar_label_ko)}</span></td>
                  <td><span class="adv-score-delta-pill">+${esc(r.potential_score_increase_pct)}%p</span></td>
                  <td>${esc(r.active_count)} / ${esc(r.total_evaluated)}</td>
                  <td>${r.total_yearly_savings_usd > 0 ? `<span class="adv-carbon-pill">추정 연 ${fmtUsd(r.total_yearly_savings_usd)}</span>` : costPill(r.cost_implication_tier)}</td>
                </tr>
              `).join("")}
            </tbody>
          </table>
        </div>
      </div>
    `;
    bindOpenTriggers(box);
    const recalc = () => {
      const chosen = (data.ranked_recommendations || []).filter((r) => st.simSelected.has(r.id));
      const out = document.getElementById("advVertWhatIfOut");
      if (!out) return;
      if (!chosen.length || measuredPillarsCount === 0) {
        out.textContent = `선택 0건 · 현재 종합 ${data.overall_score_pct ?? "미측정"}% (실측 ${measuredPillarsCount}필러)`;
        return;
      }
      const pmap = new Map(measuredPillars.map((p) => [p.pillar, Number(p.score_pct)]));
      for (const r of chosen) {
        if (pmap.has(r.pillar)) pmap.set(r.pillar, Math.min(100, pmap.get(r.pillar) + Number(r.potential_score_increase_pct || 0)));
      }
      const next = Array.from(pmap.values()).reduce((a, b) => a + b, 0) / measuredPillarsCount;
      const curr = Number(data.overall_score_pct || 0);
      const sav = chosen.reduce((a, r) => a + Number(r.total_yearly_savings_usd || 0), 0);
      const carb = chosen.reduce((a, r) => a + Number(r.total_yearly_carbon_kg_co2e || 0), 0);
      out.textContent = `선택 ${chosen.length}건 해결 시: 종합 ${curr.toFixed(1)}% → ${next.toFixed(1)}% (+${Math.max(0, next - curr).toFixed(1)}%p) · 추정 연 ${fmtUsd(sav)} · ${carb.toFixed(2)} kgCO2e`;
    };
    box.querySelectorAll(".adv-vsim-cb").forEach((cb) => {
      cb.addEventListener("change", () => {
        if (cb.checked) st.simSelected.add(cb.value);
        else st.simSelected.delete(cb.value);
        recalc();
      });
    });
    recalc();
  }

  /* ── 3. /overview/cost-governance & /overview/llm-cost ── */
  async function enhanceCost(panelId) {
    const panel = document.querySelector(`.panel-view[data-panel-id="${panelId}"]`);
    if (!panel || panel.hidden) return;
    const qs = new URLSearchParams({ pillar: "cost", viewing: "active", ri_term: st.riTerm, ri_lookback: String(st.riLookback) });
    const data = await fetchJson(`/api/v1/advisor/recommendations?${qs}`, null, `adv_${panelId}`);
    if (!data) return;
    const items = panelId === "llm-cost"
      ? (data.items || []).filter((r) => r.id === "adv.cost.llm-capacity-opt")
      : (data.items || []);

    let box = panel.querySelector(`#advInline_${panelId}`);
    if (!box) {
      box = document.createElement("details");
      box.id = `advInline_${panelId}`;
      box.className = "adv-inline-disclosure";
      box.open = true;
      panel.appendChild(box);
    }
    const k = data.kpi || {};
    box.innerHTML = `
      <summary>
        <span>${panelId === "llm-cost" ? "LLM 용량 · 라우팅 최적화 권장사항" : `Advisor 비용 · 탄소 최적화 권장사항 (${items.length}건 · 추정 연 ${fmtUsd(k.total_yearly_savings_usd)} · ${Number(k.total_yearly_carbon_kg_co2e ?? 0)} kgCO2e)`}</span>
        <span class="adv-inline-bar" data-adv-stop-prop="1">
          ${panelId === "cost-governance" ? `
            <select class="cs-select" id="advCostRiSel" aria-label="RI 약정 기간" style="height:28px;font-size:12px;">
              <option value="P3Y" ${st.riTerm === "P3Y" ? "selected" : ""}>RI/SP: 3년 (P3Y)</option>
              <option value="P1Y" ${st.riTerm === "P1Y" ? "selected" : ""}>RI/SP: 1년 (P1Y)</option>
            </select>
            <select class="cs-select" id="advCostLbSel" aria-label="분석 기간" style="height:28px;font-size:12px;">
              <option value="30" ${st.riLookback === 30 ? "selected" : ""}>분석 기간: 30일</option>
              <option value="7" ${st.riLookback === 7 ? "selected" : ""}>분석 기간: 7일</option>
              <option value="60" ${st.riLookback === 60 ? "selected" : ""}>분석 기간: 60일</option>
            </select>
          ` : ""}
        </span>
      </summary>
      <div class="adv-inline-body">
        <div class="adv-inline-table-wrap">
          <table class="adv-inline-table">
            <thead><tr><th>비용 권장사항 (SKU 휴리스틱 추정치 포함)</th><th>영향도</th><th>활성 리소스</th><th>연간 추정 절감</th><th>단가 기준 · 탄소</th></tr></thead>
            <tbody>
              ${items.map((r) => `
                <tr class="adv-click-row" data-adv-open="${esc(r.id)}">
                  <td><button type="button" class="adv-rec-btn" data-adv-open="${esc(r.id)}">${esc(r.title_ko)}</button></td>
                  <td>${impactPill(r.impact)}</td>
                  <td><strong>${esc(r.active_count)}</strong> / ${esc(r.total_evaluated)}</td>
                  <td><strong style="color:var(--sig-live-text);">${fmtUsd(r.total_yearly_savings_usd)}/년</strong></td>
                  <td><span class="adv-pill" title="${esc(r.pricing_basis || "Retail")}">${esc(r.pricing_basis === "Contractual" ? "참고 단가 (약정)" : (r.pricing_basis === "Retail" || !r.pricing_basis ? "참고 단가 (정가)" : r.pricing_basis))}</span> ${r.total_yearly_carbon_kg_co2e > 0 ? `<span class="adv-carbon-pill">${Number(r.total_yearly_carbon_kg_co2e)} kgCO2e</span>` : ""}</td>
                </tr>
              `).join("")}
            </tbody>
          </table>
        </div>
      </div>
    `;
    bindOpenTriggers(box);
    box.querySelector("#advCostRiSel")?.addEventListener("change", (e) => { st.riTerm = e.target.value; enhanceCost(panelId); });
    box.querySelector("#advCostLbSel")?.addEventListener("change", (e) => { st.riLookback = Number(e.target.value || 30); enhanceCost(panelId); });
  }

  /* ── 4. /governance/rules (Unified Well-Architected 5-Pillar Rail Pane — Lazy Loaded on Tab Click) ── */
  async function enhanceGovernanceRules(explicitHost) {
    const panel = document.querySelector('.panel-view[data-panel-id="rules"]');
    if (!panel || panel.hidden) return;
    const host = explicitHost || panel.querySelector("#govAdvisorWafPane");
    if (!host) return;
    if (host.hidden && hasAdvisorDeepLinkParams()) {
      if (typeof window.fdaiActivateGovernanceRulesRail === "function") {
        window.fdaiActivateGovernanceRulesRail("adv-waf", { preserveFilters: true });
      } else {
        const railBtn = panel.querySelector('[data-rule-rail="adv-waf"], [data-rail="adv-waf"], [data-gov-rail="adv-waf"]');
        if (railBtn) railBtn.click();
        else host.hidden = false;
      }
    }
    // Only render into the dedicated rail tab pane (#govAdvisorWafPane) when active; never bolt onto bottom of rules table.
    if (host.hidden) return;

    host.setAttribute("aria-busy", "true");
    const qs = new URLSearchParams({
      rg: st.rg,
      pillar: st.pillar,
      viewing: st.viewing,
      impact: st.impact,
      resource_type: st.resourceType,
      sort: st.sort,
      search: st.search,
      ri_term: st.riTerm,
      ri_lookback: String(st.riLookback),
    });
    const ovQs = new URLSearchParams({ rg: st.rg, ri_term: st.riTerm, ri_lookback: String(st.riLookback) });
    const [recs, assess, ovResp] = await Promise.all([
      fetchJson(`/api/v1/advisor/recommendations?${qs}`, null, "adv_gov_rules"),
      fetchJson("/api/v1/advisor/assessments", null, "adv_gov_assess"),
      st.overview ? Promise.resolve(st.overview) : fetchJson(`/api/v1/advisor/overview?${ovQs}`, null, "adv_gov_ov"),
    ]);
    // A newer request has taken over the pane and will draw it.
    if (!recs && st.inFlight.has("adv_gov_rules")) return;
    host.setAttribute("aria-busy", "false");
    if (!recs) {
      const skeleton = host.querySelector("[data-adv-rules-skeleton]");
      if (skeleton) {
        host.querySelector(".cs-badge")?.remove();
        const note = document.createElement("p");
        note.className = "cell-muted";
        note.textContent = "권장 사항을 불러오지 못했습니다. 잠시 뒤 다시 열어 주세요.";
        skeleton.replaceWith(note);
      }
      return;
    }
    if (host.hidden) return;
    if (ovResp) st.overview = ovResp;
    const ov = st.overview || {};
    const ovSum = ov.summary || {};
    syncAdvisorUrlState();

    const rawItems = recs.items || [];
    let items = rawItems;
    if (st.retirementsOnly) {
      items = items.filter((r) => r.retirement_days_left !== null && r.retirement_days_left !== undefined);
    } else if (st.savingsOnly) {
      items = items.filter((r) => Number(r.total_yearly_savings_usd || 0) > 0);
    }
    const k = recs.kpi || {};
    const assessList = assess?.items || [];
    const totalActiveRecs = typeof ovSum.active_recommendations === "number"
      ? ovSum.active_recommendations
      : Number(k.matching_recommendations ?? rawItems.length);
    const railCnt = document.getElementById("govAdvWafCount");
    if (railCnt) {
      railCnt.textContent = `${Number(totalActiveRecs).toLocaleString("ko-KR")}건`;
      railCnt.hidden = false;
    }

    const totalYearlySavings = Number(ovSum.total_yearly_savings_usd ?? k.total_yearly_savings_usd ?? 0);
    const totalCarbonKg = Number(ovSum.total_yearly_carbon_kg_co2e ?? k.total_yearly_carbon_kg_co2e ?? 0);
    const retirementsCount = typeof ovSum.active_retirements === "number"
      ? ovSum.active_retirements
      : rawItems.filter((r) => r.retirement_days_left !== null && r.retirement_days_left !== undefined).length;
    const savingsRecsCount = Number((ov.pillars || []).find((p) => p.pillar === "cost")?.active_recommendations
      ?? rawItems.filter((r) => Number(r.total_yearly_savings_usd || 0) > 0).length);

    window.__govAdvisorSummaryCache = {
      overview: ov,
      totalActiveRecs,
      retirementsCount,
      savingsRecsCount,
      assessCount: assessList.length,
    };
    if (typeof window.fdaiRefreshGovRulesSideRail === "function") {
      window.fdaiRefreshGovRulesSideRail();
    }

    const impCounts = { high: 0, medium: 0, low: 0 };
    rawItems.forEach((r) => {
      const imp = String(r.impact || "low").toLowerCase();
      if (imp === "high" || imp === "medium" || imp === "low") impCounts[imp] += 1;
    });
    const impTotal = Math.max(1, impCounts.high + impCounts.medium + impCounts.low);

    const pillarsSorted = (ov.pillars || []).slice().sort((a, b) => Number(a.score_pct ?? 100) - Number(b.score_pct ?? 100));
    const pillarBarsHtml = pillarsSorted.map((p) => {
      const pct = typeof p.score_pct === "number" ? Math.max(0, Math.min(100, p.score_pct)) : 0;
      const tone = pct < 30 ? "is-violated" : pct < 60 ? "is-pending" : "is-compliant";
      const isAct = st.pillar === p.pillar && !st.retirementsOnly && !st.savingsOnly;
      const cnt = Number(p.active_recommendations ?? 0);
      return `
        <button type="button" class="cs-bar-btn${isAct ? " is-active" : ""}" data-adv-pillar-btn="${esc(p.pillar)}" aria-pressed="${isAct}">
          <span class="cs-bar-label">${esc(p.label_ko || p.pillar)}</span>
          <span class="cs-bar-track"><span class="cs-bar-fill ${tone}" style="width:${Math.max(4, Math.round(pct))}%"></span></span>
          <span class="cs-bar-num">${pct.toFixed(1)}% · ${esc(cnt)}건</span>
        </button>`;
    }).join("");

    const quickWins = (ov.quick_wins && ov.quick_wins.length ? ov.quick_wins : rawItems).slice(0, 3);
    const qwHtml = quickWins.length
      ? quickWins.map((r) => {
          const sav = Number(r.total_yearly_savings_usd || 0);
          const metric = sav > 0 ? `추정 연 ${fmtUsd(sav)}` : `+${Number(r.potential_score_increase_pct || 0).toFixed(1)}%p`;
          return `
            <button type="button" class="gov-adv-qw-btn" data-adv-open="${esc(r.id)}">
              <span class="gov-adv-qw-title">${esc(r.title_ko)}</span>
              <span class="gov-adv-qw-metric">${esc(metric)}</span>
            </button>`;
        }).join("")
      : `<div class="cell-muted" style="font-size:12px;">표시할 우선 개선 항목이 없습니다.</div>`;

    const pillarLabelMap = {
      all: "전체 5대 영역",
      cost: "비용 최적화",
      security: "보안",
      reliability: "신뢰성",
      operational_excellence: "운영 우수성",
      performance: "성능 효율성",
    };
    const activeScopeTag = st.retirementsOnly
      ? "서비스 은퇴 임박"
      : st.savingsOnly
        ? "비용 절감 항목"
        : (pillarLabelMap[st.pillar] || st.pillar);
    const activeRuleId = (st.activeRule && st.activeRule.id) || (new URLSearchParams(location.search || "").get("adv_rule") || "");

    const viewModes = [
      { id: "active", label: "활성" },
      { id: "completed", label: "완료" },
      { id: "postponed", label: "연기" },
      { id: "dismissed", label: "예외" },
      { id: "all", label: "전체" },
    ];

    host.innerHTML = `
      <div class="card-head gov-pane-compact-head">
        <div>
          <h3 class="card-title">Azure 아키텍처 5대 영역 권장 조치</h3>
          <p class="card-desc">비용·보안·신뢰성·운영·성능 5대 영역의 실측 권장사항과 서비스 은퇴 일정을 확인합니다. 항목 클릭 시 상세 검토 · 조치 패널이 열립니다.</p>
        </div>
        <div class="toolbar-inline">
          <a class="cs-btn cs-btn-sm" href="/api/v1/advisor/export?format=xlsx&pillar=${encodeURIComponent(st.pillar)}">Excel (.xlsx)</a>
          <a class="cs-btn cs-btn-sm" href="/api/v1/advisor/export?format=csv&pillar=${encodeURIComponent(st.pillar)}">CSV 내보내기</a>
          <a class="cs-btn cs-btn-sm" href="/api/v1/advisor/export?format=json&pillar=${encodeURIComponent(st.pillar)}">JSON 내보내기</a>
        </div>
      </div>

      <div class="cs-kpi-strip" aria-label="Azure 권장 조치 핵심 요약" style="margin-bottom:10px;">
        <div class="cs-kpi-tile" style="cursor:default;">
          <div class="cs-kpi-head"><span class="cs-kpi-label">종합 점수</span></div>
          <div class="cs-kpi-metric-row"><strong class="cs-kpi-val">${ov.measured ? `${Number(ov.overall_score_pct ?? 0).toFixed(1)}%` : "미측정"}</strong><span class="cs-kpi-unit">5대 영역</span></div>
          <div class="cs-kpi-meta"><span>실측 리소스 <strong>${Number(ovSum.total_inventory_resources ?? k.evaluated_resources ?? 0).toLocaleString("ko-KR")}개</strong></span></div>
        </div>
        <button type="button" class="cs-kpi-tile${!st.retirementsOnly && !st.savingsOnly && st.pillar === "all" && st.impact === "all" ? " is-active" : ""}" id="advKpiAllBtn">
          <div class="cs-kpi-head"><span class="cs-kpi-label">활성 권장 조치</span><span class="cs-kpi-arrow">전체</span></div>
          <div class="cs-kpi-metric-row"><strong class="cs-kpi-val">${Number(totalActiveRecs).toLocaleString("ko-KR")}건</strong></div>
          <div class="cs-kpi-meta"><span>영향 리소스 <strong>${Number(ovSum.active_resource_findings ?? k.active_resources ?? 0).toLocaleString("ko-KR")}</strong> / ${Number(k.evaluated_resources ?? ovSum.total_inventory_resources ?? 0).toLocaleString("ko-KR")}</span></div>
        </button>
        <button type="button" class="cs-kpi-tile${st.savingsOnly ? " is-active" : ""}" id="advKpiSavingsBtn">
          <div class="cs-kpi-head"><span class="cs-kpi-label">연간 추정 절감</span><span class="cs-kpi-arrow">필터</span></div>
          <div class="cs-kpi-metric-row"><strong class="cs-kpi-val">${totalYearlySavings > 0 ? fmtUsd(totalYearlySavings) : "없음"}</strong></div>
          <div class="cs-kpi-meta"><span>비용 <strong>${savingsRecsCount}건</strong>${totalCarbonKg > 0 ? ` · 탄소 ${totalCarbonKg.toFixed(0)} kg/yr` : ""}</span></div>
        </button>
        <button type="button" class="cs-kpi-tile${st.retirementsOnly ? " is-active" : ""}" id="advKpiRetireBtn">
          <div class="cs-kpi-head"><span class="cs-kpi-label">서비스 은퇴 임박</span><span class="cs-kpi-arrow">필터</span></div>
          <div class="cs-kpi-metric-row"><strong class="cs-kpi-val">${Number(retirementsCount).toLocaleString("ko-KR")}건</strong></div>
          <div class="cs-kpi-meta"><span>클릭해 은퇴 D-Day 항목만 보기</span></div>
        </button>
      </div>

      <section class="gov-visual-summary" id="advVisualSummary" data-collapsed="${st.summaryCollapsed ? "true" : "false"}" aria-label="Azure 권장 조치 분포 요약">
        <div class="gov-visual-summary-head">
          <div class="gov-visual-summary-meta">
            <span>보기 범위 <strong>${esc(activeScopeTag)}</strong></span>
            <span>표시 <strong>${items.length}건</strong></span>
            ${st.impact !== "all" ? `<span>영향도 <strong>${st.impact === "high" ? "높음" : st.impact === "medium" ? "보통" : "낮음"}</strong></span>` : ""}
          </div>
          <button type="button" class="cs-btn cs-btn-sm" id="advToggleSummaryBtn">${st.summaryCollapsed ? "요약 펼치기" : "요약 접기"}</button>
        </div>
        <div class="gov-visual-summary-grid">
          <div class="gov-vsum-col">
            <div class="gov-vsum-col-title"><span>1. 5대 영역 실측 점수 (클릭 필터)</span></div>
            <div class="cs-bar-list">${pillarBarsHtml || `<div class="cell-muted" style="font-size:12px;">영역별 점수 미측정</div>`}</div>
          </div>
          <div class="gov-vsum-col">
            <div class="gov-vsum-col-title"><span>2. 영향도 · 처리 상태</span><span>총 ${rawItems.length}건</span></div>
            <div class="cs-stack-bar is-compact" role="img" aria-label="영향도 분포 높음 ${impCounts.high}건 보통 ${impCounts.medium}건 낮음 ${impCounts.low}건">
              <span class="cs-stack-seg is-violated" style="width:${((impCounts.high / impTotal) * 100).toFixed(1)}%"></span>
              <span class="cs-stack-seg is-pending" style="width:${((impCounts.medium / impTotal) * 100).toFixed(1)}%"></span>
              <span class="cs-stack-seg is-compliant" style="width:${((impCounts.low / impTotal) * 100).toFixed(1)}%"></span>
            </div>
            <div class="cs-bar-list">
              <button type="button" class="cs-bar-btn${st.impact === "high" ? " is-active" : ""}" data-adv-impact-btn="high" aria-pressed="${st.impact === "high"}">
                <span class="cs-bar-label">높음 (High)</span>
                <span class="cs-bar-track"><span class="cs-bar-fill is-violated" style="width:${Math.round((impCounts.high / impTotal) * 100)}%"></span></span>
                <span class="cs-bar-num">${impCounts.high}건</span>
              </button>
              <button type="button" class="cs-bar-btn${st.impact === "medium" ? " is-active" : ""}" data-adv-impact-btn="medium" aria-pressed="${st.impact === "medium"}">
                <span class="cs-bar-label">보통 (Medium)</span>
                <span class="cs-bar-track"><span class="cs-bar-fill is-pending" style="width:${Math.round((impCounts.medium / impTotal) * 100)}%"></span></span>
                <span class="cs-bar-num">${impCounts.medium}건</span>
              </button>
              <button type="button" class="cs-bar-btn${st.impact === "low" ? " is-active" : ""}" data-adv-impact-btn="low" aria-pressed="${st.impact === "low"}">
                <span class="cs-bar-label">낮음 (Low)</span>
                <span class="cs-bar-track"><span class="cs-bar-fill is-compliant" style="width:${Math.round((impCounts.low / impTotal) * 100)}%"></span></span>
                <span class="cs-bar-num">${impCounts.low}건</span>
              </button>
            </div>
            <div class="gov-adv-state-pills" role="group" aria-label="처리 상태 빠른 전환">
              ${viewModes.map((m) => `<button type="button" class="gov-adv-state-pill${st.viewing === m.id ? " is-active" : ""}" data-adv-view-btn="${m.id}" aria-pressed="${st.viewing === m.id}">${m.label}</button>`).join("")}
            </div>
          </div>
          <div class="gov-vsum-col">
            <div class="gov-vsum-col-title"><span>3. 즉시 효과 Top 3 (클릭 상세)</span></div>
            <div class="gov-adv-qw-list">${qwHtml}</div>
          </div>
        </div>
      </section>

      ${serviceHealthSection(ov, currentLang())}

      <div class="gov-adv-filter-bar" role="search" aria-label="Azure 권장 조치 필터">
        <div class="search-wrap">
          <svg class="search-ico" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" aria-hidden="true"><circle cx="7" cy="7" r="4.8"/><path d="M10.7 10.7L14 14"/></svg>
          <input type="search" class="cs-input search-input" id="advGovSearch" value="${esc(st.search)}" placeholder="권장사항 · 은퇴 · 리소스 검색..." aria-label="권장사항 검색">
        </div>
        <select class="cs-select" id="advGovViewSel" aria-label="상태 필터">
          <option value="active" ${st.viewing === "active" ? "selected" : ""}>상태: 활성</option>
          <option value="completed" ${st.viewing === "completed" ? "selected" : ""}>상태: 완료 · 준수</option>
          <option value="postponed" ${st.viewing === "postponed" ? "selected" : ""}>상태: 연기됨</option>
          <option value="dismissed" ${st.viewing === "dismissed" ? "selected" : ""}>상태: 예외 처리</option>
          <option value="all" ${st.viewing === "all" ? "selected" : ""}>상태: 전체</option>
        </select>
        <select class="cs-select" id="advResourceTypeFilter" aria-label="리소스 유형 필터">
          <option value="all">리소스 유형: 전체 (${(recs.resource_types || []).length})</option>
          ${(recs.resource_types || []).map((rt) => `<option value="${esc(rt)}" ${st.resourceType === rt ? "selected" : ""}>${esc(rt)}</option>`).join("")}
        </select>
        <select class="cs-select" id="advSortFilter" aria-label="정렬 기준">
          <option value="score_desc" ${st.sort === "score_desc" ? "selected" : ""}>정렬: 점수 상승순</option>
          <option value="savings_desc" ${st.sort === "savings_desc" ? "selected" : ""}>정렬: 연간 절감순</option>
          <option value="active_desc" ${st.sort === "active_desc" ? "selected" : ""}>정렬: 영향 리소스순</option>
          <option value="impact_desc" ${st.sort === "impact_desc" ? "selected" : ""}>정렬: 영향도순</option>
          <option value="completion_asc" ${st.sort === "completion_asc" ? "selected" : ""}>정렬: 준수율 낮은순</option>
        </select>
        <button type="button" class="cs-btn cs-btn-sm" id="advGovResetBtn">초기화</button>
      </div>

      <div class="table-wrap">
        <table class="cs-table" aria-label="Azure 아키텍처 5대 영역 개선 권장 목록">
          <thead>
            <tr>
              <th>권장사항 (클릭 시 상세 검토 · 조치 패널)</th>
              <th>영향도</th>
              <th>영향 / 평가</th>
              <th>준수율</th>
              <th>점수 상승</th>
              <th>비용 영향 · 추정 절감</th>
            </tr>
          </thead>
          <tbody>
            ${items.length ? items.map((r) => `
              <tr class="gov-rule-row adv-click-row${activeRuleId && activeRuleId === r.id ? " is-selected" : ""}" tabindex="0" aria-selected="${activeRuleId && activeRuleId === r.id ? "true" : "false"}" data-adv-open="${esc(r.id)}">
                <td>
                  <button type="button" class="adv-rec-btn" data-adv-open="${esc(r.id)}">${esc(r.title_ko)}</button>
                  <div class="cell-muted" style="font-size:12px;margin-top:2px;">
                    <span class="cs-badge tone-neutral">${esc(r.pillar_label_ko)}</span> ${esc(r.waf_ref)} · ${esc(r.owner_agent)}
                    ${r.retirement_days_left !== null && r.retirement_days_left !== undefined ? `<span class="adv-dday-pill ${r.retirement_days_left <= 45 ? "is-urgent" : "is-soon"}">${retirementLabel(r.retirement_days_left)}</span>` : ""}
                  </div>
                </td>
                <td>${impactPill(r.impact)}</td>
                <td class="cell-mono"><strong>${esc(r.active_count)}</strong> / ${esc(r.total_evaluated)}</td>
                <td>${progressHtml(r.completion_pct, r.active_count, r.total_evaluated)}</td>
                <td><span class="adv-score-delta-pill">+${esc(r.potential_score_increase_pct)}%p</span></td>
                <td>${r.total_yearly_savings_usd > 0 ? `<span class="adv-carbon-pill">추정 연 ${fmtUsd(r.total_yearly_savings_usd)}</span>` : costPill(r.cost_implication_tier)}</td>
              </tr>
            `).join("") : `<tr><td colspan="6" class="cell-muted" style="text-align:center;padding:16px;">일치하는 권장사항이 없습니다.</td></tr>`}
          </tbody>
        </table>
      </div>

      <details class="adv-inline-disclosure" id="advGovAssessDetails" style="margin-top:12px;"${st.advisorView === "assessments" ? " open" : ""}>
        <summary><span>워크로드 평가 실행 · 이력 (WARA 393 · WAF 59 · 현재 ${assessList.length}건)</span><span class="cs-badge tone-neutral">실측 기반 생성</span></summary>
        <div class="adv-inline-body">
          <form id="advGovAssessForm" class="adv-form-inline">
            <label class="adv-field-inline">평가명<input type="text" name="name" placeholder="예: Q4 핵심 워크로드 WARA 평가" required></label>
            <label class="adv-field-inline">프레임워크<select name="framework"><option value="azure-wara">WARA 393</option><option value="azure-waf">WAF 5대 영역</option><option value="azure-mcsb">MCSB</option><option value="finops">FinOps</option></select></label>
            <label class="adv-field-inline">워크로드<input type="text" name="workload" value="fdai-core-control-plane" required></label>
            <button type="submit" class="cs-btn cs-btn-sm cs-btn-primary">새 평가 생성</button>
          </form>
          ${assessList.length ? `<div class="table-wrap"><table class="cs-table"><thead><tr><th>평가명</th><th>프레임워크</th><th>워크로드</th><th>자동 검증</th><th>실측 점수</th></tr></thead><tbody>${assessList.map((a) => `<tr><td><strong>${esc(a.name)}</strong></td><td><code>${esc(a.framework)}</code></td><td>${esc(a.workload)}</td><td>${esc(a.auto_checked)}규칙 / 탐지 ${esc(a.recommendations_found)}건</td><td><strong>${a.score_pct !== null && a.score_pct !== undefined ? `${esc(a.score_pct)}%` : "미측정"}</strong></td></tr>`).join("")}</tbody></table></div>` : `<div class="cell-muted" style="font-size:12.5px;">아직 생성된 워크로드 평가가 없습니다 (가짜 시드 점수를 표시하지 않습니다).</div>`}
        </div>
      </details>
    `;

    bindOpenTriggers(host);
    host.querySelectorAll("tr.adv-click-row").forEach((tr) => {
      tr.addEventListener("keydown", (ev) => {
        if (ev.key === "Enter" || ev.key === " ") {
          ev.preventDefault();
          const rid = tr.getAttribute("data-adv-open");
          if (rid) openRuleDrawer(rid);
        }
      });
    });
    host.querySelector("#advToggleSummaryBtn")?.addEventListener("click", () => {
      st.summaryCollapsed = !st.summaryCollapsed;
      const box = host.querySelector("#advVisualSummary");
      const btn = host.querySelector("#advToggleSummaryBtn");
      if (box) box.setAttribute("data-collapsed", st.summaryCollapsed ? "true" : "false");
      if (btn) btn.textContent = st.summaryCollapsed ? "요약 펼치기" : "요약 접기";
    });
    host.querySelector("#advKpiAllBtn")?.addEventListener("click", () => {
      st.pillar = "all"; st.impact = "all"; st.retirementsOnly = false; st.savingsOnly = false; st.advisorView = "";
      enhanceGovernanceRules(host);
    });
    host.querySelector("#advKpiSavingsBtn")?.addEventListener("click", () => {
      st.savingsOnly = !st.savingsOnly;
      st.retirementsOnly = false;
      st.advisorView = st.savingsOnly ? "savings" : "";
      st.pillar = st.savingsOnly ? "cost" : "all";
      enhanceGovernanceRules(host);
    });
    host.querySelector("#advKpiRetireBtn")?.addEventListener("click", () => {
      st.retirementsOnly = !st.retirementsOnly;
      st.savingsOnly = false;
      st.advisorView = st.retirementsOnly ? "retirements" : "";
      st.pillar = st.retirementsOnly ? "reliability" : "all";
      enhanceGovernanceRules(host);
    });
    host.querySelectorAll("[data-adv-pillar-btn]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const pid = btn.getAttribute("data-adv-pillar-btn") || "all";
        st.retirementsOnly = false;
        st.savingsOnly = false;
        st.advisorView = "";
        st.pillar = st.pillar === pid ? "all" : pid;
        enhanceGovernanceRules(host);
      });
    });
    host.querySelectorAll("[data-adv-impact-btn]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const imp = btn.getAttribute("data-adv-impact-btn") || "all";
        st.impact = st.impact === imp ? "all" : imp;
        enhanceGovernanceRules(host);
      });
    });
    host.querySelectorAll("[data-adv-view-btn]").forEach((btn) => {
      btn.addEventListener("click", () => {
        st.viewing = btn.getAttribute("data-adv-view-btn") || "active";
        enhanceGovernanceRules(host);
      });
    });
    host.querySelector("#advGovViewSel")?.addEventListener("change", (e) => { st.viewing = e.target.value; enhanceGovernanceRules(host); });
    host.querySelector("#advResourceTypeFilter")?.addEventListener("change", (e) => { st.resourceType = e.target.value; enhanceGovernanceRules(host); });
    host.querySelector("#advSortFilter")?.addEventListener("change", (e) => { st.sort = e.target.value; enhanceGovernanceRules(host); });
    let advSearchTimer = 0;
    host.querySelector("#advGovSearch")?.addEventListener("input", (e) => {
      st.search = e.target.value;
      window.clearTimeout(advSearchTimer);
      advSearchTimer = window.setTimeout(() => enhanceGovernanceRules(host), 220);
    });
    host.querySelector("#advGovResetBtn")?.addEventListener("click", () => {
      st.pillar = "all"; st.viewing = "active"; st.impact = "all"; st.resourceType = "all"; st.sort = "score_desc"; st.search = ""; st.advisorView = ""; st.retirementsOnly = false; st.savingsOnly = false;
      enhanceGovernanceRules(host);
    });
    host.querySelector("#advGovAssessForm")?.addEventListener("submit", async (e) => {
      e.preventDefault();
      const fd = new FormData(e.target);
      const ok = await fetchJson("/api/v1/advisor/assessments", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ name: fd.get("name"), framework: fd.get("framework"), workload: fd.get("workload") }),
      }, "adv_create_assess");
      if (ok) enhanceGovernanceRules(host);
    });
    if (st.advisorView === "assessments") {
      host.querySelector("#advGovAssessDetails")?.scrollIntoView({ behavior: "smooth", block: "nearest" });
    } else if (activeRuleId) {
      const hitRow = host.querySelector(`tr.adv-click-row[data-adv-open="${CSS.escape(activeRuleId)}"]`);
      if (hitRow) hitRow.scrollIntoView({ behavior: "smooth", block: "center" });
    }
  }

  /* ── 5. /governance/ontology (Lazy IQL Workbooks) & /governance/scope (Lazy RG Inclusion/Exclusion) ── */
  async function enhanceOntologyWorkbooks() {
    const panel = document.querySelector('.panel-view[data-panel-id="ontology"]');
    if (!panel || panel.hidden) return;
    let box = panel.querySelector("#advOntoWbMount");
    if (!box) {
      box = document.createElement("details");
      box.id = "advOntoWbMount";
      box.className = "adv-inline-disclosure";
      box.innerHTML = `<summary><span>온톨로지 분석 워크북 · IQL 쿼리 실행기 (열면 로드 · 6대 템플릿)</span><span class="cs-badge tone-neutral">읽기 전용 IQL</span></summary><div class="adv-inline-body"><div class="cell-muted">펼치면 IQL 워크북을 불러옵니다.</div></div>`;
      panel.appendChild(box);
      box.addEventListener("toggle", async () => {
        if (!box.open || box.dataset.loaded === "1") return;
        box.dataset.loaded = "1";
        const wb = await fetchJson("/api/v1/advisor/workbooks", null, "adv_wb");
        if (!wb) { box.dataset.loaded = "0"; return; }
        const body = box.querySelector(".adv-inline-body");
        if (!body) return;
        body.innerHTML = `
          <div class="adv-inline-bar">
            <select class="cs-select" id="advIqlPresetSel" aria-label="워크북 프리셋" style="height:32px;font-size:12.5px;">
              ${(wb.templates || []).map((t) => `<option value="${esc(t.default_iql)}">${esc(t.title)}</option>`).join("")}
            </select>
            <input type="text" class="cs-input" id="advOntoIqlInput" value="pillar == 'reliability' and impact == 'high'" style="flex:1;min-width:220px;height:32px;font-family:var(--cs-font-mono);font-size:12px;">
            <button type="button" class="cs-btn cs-btn-sm cs-btn-primary" id="advOntoIqlRun">IQL 실행</button>
          </div>
          <div class="table-wrap"><table class="cs-table"><thead><tr><th>규칙</th><th>필러</th><th>영향도</th><th>활성 / 평가</th><th>점수 상승</th></tr></thead><tbody id="advOntoIqlTbody"></tbody></table></div>
        `;
        const runIql = async () => {
          const iql = box.querySelector("#advOntoIqlInput")?.value || "";
          const res = await fetchJson("/api/v1/advisor/workbooks/query", {
            method: "POST",
            headers: { "Content-Type": "application/json" },
            body: JSON.stringify({ iql }),
          }, "adv_iql_run");
          if (!res) return;
          const tb = box.querySelector("#advOntoIqlTbody");
          tb.innerHTML = (res.rows || []).map((r) => `
            <tr class="adv-click-row" data-adv-open="${esc(r.id)}">
              <td><button type="button" class="adv-rec-btn" data-adv-open="${esc(r.id)}">${esc(r.title_ko)}</button></td>
              <td><span class="cs-badge tone-neutral">${esc(r.pillar_label_ko)}</span></td>
              <td>${impactPill(r.impact)}</td>
              <td>${esc(r.active_count)} / ${esc(r.total_evaluated)}</td>
              <td><span class="adv-score-delta-pill">+${esc(r.potential_score_increase_pct)}%p</span></td>
            </tr>
          `).join("") || `<tr><td colspan="5" class="cell-muted" style="text-align:center;padding:12px;">일치하는 결과 없음</td></tr>`;
          bindOpenTriggers(tb);
        };
        box.querySelector("#advIqlPresetSel")?.addEventListener("change", (e) => {
          box.querySelector("#advOntoIqlInput").value = e.target.value;
          runIql();
        });
        box.querySelector("#advOntoIqlRun")?.addEventListener("click", runIql);
        runIql();
      });
    }
  }

  async function enhanceScopeConfig() {
    const panel = document.querySelector('.panel-view[data-panel-id="scope"]');
    if (!panel || panel.hidden) return;
    let box = panel.querySelector("#advScopeRgMount");
    if (!box) {
      box = document.createElement("details");
      box.id = "advScopeRgMount";
      box.className = "adv-inline-disclosure";
      box.innerHTML = `<summary><span>Advisor 평가 포함 · 제외 리소스 그룹 설정 (열면 로드)</span><span class="cs-badge tone-neutral">즉시 재평가</span></summary><div class="adv-inline-body"><div class="cell-muted">펼치면 리소스 그룹 포함·제외 설정을 불러옵니다.</div></div>`;
      panel.appendChild(box);
      box.addEventListener("toggle", async () => {
        if (!box.open || box.dataset.loaded === "1") return;
        box.dataset.loaded = "1";
        const cfgData = await fetchJson("/api/v1/advisor/config", null, "adv_scope_cfg");
        if (!cfgData) { box.dataset.loaded = "0"; return; }
        st.lastConfig = cfgData;
        const sumSpan = box.querySelector("summary > span:first-child");
        if (sumSpan) sumSpan.textContent = `Advisor 평가 포함 · 제외 리소스 그룹 설정 (제외 ${cfgData.excluded_resources_count ?? 0}개 리소스)`;
        const body = box.querySelector(".adv-inline-body");
        if (!body) return;
        body.innerHTML = `
          <div class="table-wrap" style="max-height:240px;overflow-y:auto;">
            <table class="cs-table"><thead><tr><th style="width:48px;">포함</th><th>리소스 그룹</th><th>실측 리소스</th></tr></thead>
              <tbody>${(cfgData.resource_groups || []).map((g) => `<tr><td><input type="checkbox" class="adv-scope-rg-cb" value="${esc(g.name)}" ${g.included ? "checked" : ""}></td><td><strong>${esc(g.name)}</strong></td><td>${esc(g.resource_count)}개</td></tr>`).join("")}</tbody>
            </table>
          </div>
          <div class="adv-inline-bar">
            <button type="button" class="cs-btn cs-btn-sm cs-btn-primary" id="advScopeSaveBtn">범위 적용</button>
            <span id="advScopeMsg" style="font-size:12px;color:var(--sig-live-text);"></span>
          </div>
        `;
        box.querySelector("#advScopeSaveBtn")?.addEventListener("click", async () => {
          const excluded = Array.from(box.querySelectorAll(".adv-scope-rg-cb")).filter((c) => !c.checked).map((c) => c.value);
          const next = Object.assign({}, cfgData.config, { excluded_resource_groups: excluded });
          const res = await fetchJson("/api/v1/advisor/config", {
            method: "POST",
            headers: { "Content-Type": "application/json" },
            body: JSON.stringify(next),
          }, "adv_scope_save");
          if (res?.ok) {
            const msg = box.querySelector("#advScopeMsg");
            if (msg) msg.textContent = `적용 완료 (제외 RG ${excluded.length}개 · 세션 오버레이)`;
          }
        });
      });
    }
  }

  /* ── 6. /operations/vulnerability-risk (Security Pillar) & /operations/alert-quality (Advisor Alerts) ── */
  async function enhanceOpsSecurity() {
    const panel = document.querySelector('.panel-view[data-panel-id="vulnerability-risk"]');
    if (!panel || panel.hidden) return;
    const data = await fetchJson("/api/v1/advisor/recommendations?pillar=security&viewing=active", null, "adv_ops_sec");
    if (!data) return;
    const mountTarget = panel.querySelector("#vrViewPaneAdvisor") || panel;
    let box = panel.querySelector("#advOpsSecMount");
    if (!box) {
      box = document.createElement("details");
      box.id = "advOpsSecMount";
      box.className = "adv-inline-disclosure";
      box.open = true;
      mountTarget.appendChild(box);
    } else if (box.parentElement !== mountTarget) {
      mountTarget.appendChild(box);
    }
    const items = data.items || [];
    const tabBadge = document.getElementById("vrViewBadgeAdvisor");
    if (tabBadge) tabBadge.textContent = String(items.length);
    box.innerHTML = `
      <summary><span>Advisor 보안 하드닝 권장사항 (${items.length}건 · 활성 ${esc(data.kpi?.active_resources ?? 0)}/${esc(data.kpi?.evaluated_resources ?? 0)})</span><span class="adv-pill is-human">Forseti · Fix PR</span></summary>
      <div class="adv-inline-body">
        <div class="adv-inline-table-wrap"><table class="adv-inline-table"><thead><tr><th>보안 권장사항</th><th>영향도</th><th>활성 리소스</th><th>준수율</th></tr></thead><tbody>
          ${items.map((r) => `<tr class="adv-click-row" data-adv-open="${esc(r.id)}" tabindex="0"><td><button type="button" class="adv-rec-btn" data-adv-open="${esc(r.id)}">${esc(r.title_ko)}</button></td><td>${impactPill(r.impact)}</td><td><strong>${esc(r.active_count)}</strong> / ${esc(r.total_evaluated)}</td><td>${progressHtml(r.completion_pct, r.active_count, r.total_evaluated)}</td></tr>`).join("")}
        </tbody></table></div>
      </div>
    `;
    bindOpenTriggers(box);
    box.querySelectorAll("tr.adv-click-row[data-adv-open]").forEach((row) => {
      row.addEventListener("click", () => {
        box.querySelectorAll("tr.adv-click-row").forEach((r) => r.classList.toggle("row-active", r === row));
      });
      row.addEventListener("keydown", (ev) => {
        if (ev.key === "Enter" || ev.key === " ") {
          ev.preventDefault();
          box.querySelectorAll("tr.adv-click-row").forEach((r) => r.classList.toggle("row-active", r === row));
          openRuleDrawer(row.getAttribute("data-adv-open"));
        }
      });
    });
  }

  async function enhanceOpsAlerts() {
    const panel = document.querySelector('.panel-view[data-panel-id="alert-quality"]');
    if (!panel || panel.hidden) return;
    const data = await fetchJson("/api/v1/advisor/alerts", null, "adv_ops_alerts");
    if (!data) return;
    let box = panel.querySelector("#advOpsAlertsMount");
    if (!box) {
      box = document.createElement("details");
      box.id = "advOpsAlertsMount";
      box.className = "adv-inline-disclosure";
      box.open = true;
      panel.appendChild(box);
    }
    const sp = new URLSearchParams(location.search || "");
    const preRule = sp.get("adv_alert_rule") || "";
    const preCat = sp.get("adv_alert_cat") || "all";
    box.innerHTML = `
      <summary><span>Advisor 권장사항 · 점수 회귀 · 은퇴 알림 규칙 (${(data.items || []).length}건)</span><span class="adv-pill">Action Group · Steward</span></summary>
      <div class="adv-inline-body">
        <form id="advOpsAlertForm" class="adv-form-inline">
          <label class="adv-field-inline">알림 이름<input type="text" name="name" value="${preRule ? esc(`[Advisor] ${preRule}`) : ""}" placeholder="예: High 신뢰성·은퇴 알림" required></label>
          <label class="adv-field-inline">시그널<select name="signal"><option value="new_recommendation">신규 권장사항</option><option value="score_regression">점수 회귀</option><option value="retirement_approaching">은퇴 임박</option><option value="postpone_expired">연기 만료</option></select></label>
          <label class="adv-field-inline">카테고리<select name="category"><option value="all" ${preCat === "all" ? "selected" : ""}>전체</option><option value="cost" ${preCat === "cost" ? "selected" : ""}>비용</option><option value="security" ${preCat === "security" ? "selected" : ""}>보안</option><option value="reliability" ${preCat === "reliability" ? "selected" : ""}>신뢰성</option><option value="operational_excellence" ${preCat === "operational_excellence" ? "selected" : ""}>운영 우수성</option><option value="performance" ${preCat === "performance" ? "selected" : ""}>성능</option></select></label>
          <label class="adv-field-inline">Action Group<input type="text" name="action_group" value="ag-fdai-sre-stewards" required></label>
          <button type="submit" class="cs-btn cs-btn-sm cs-btn-primary">알림 생성</button>
        </form>
        <div class="adv-inline-table-wrap"><table class="adv-inline-table"><thead><tr><th>알림 이름</th><th>시그널</th><th>카테고리</th><th>Action Group</th><th>상태</th></tr></thead><tbody>
          ${(data.items || []).length ? data.items.map((a) => `<tr><td><strong>${esc(a.name)}</strong></td><td><code>${esc(a.signal)}</code></td><td>${esc(a.category)}</td><td>${esc(a.action_group)}</td><td><span class="adv-pill ${a.enabled ? "is-low" : ""}">${a.enabled ? "활성" : "비활성"}</span></td></tr>`).join("") : `<tr><td colspan="5" style="text-align:center;color:var(--cs-text-soft);padding:12px;">등록된 Advisor 알림 규칙이 없습니다.</td></tr>`}
        </tbody></table></div>
      </div>
    `;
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
      if (ok) enhanceOpsAlerts();
    });
  }

  /* ── 7. /evidence/reports (Recommendation Digests + Persona Preview + CSV/JSON Export) ── */
  async function enhanceEvidenceReports() {
    const panel = document.querySelector('.panel-view[data-panel-id="reports"]');
    if (!panel || panel.hidden) return;
    const data = await fetchJson("/api/v1/advisor/digests", null, "adv_ev_digests");
    if (!data) return;
    let box = panel.querySelector("#advEvDigestsMount");
    if (!box) {
      box = document.createElement("details");
      box.id = "advEvDigestsMount";
      box.className = "adv-inline-disclosure";
      box.open = true;
      panel.appendChild(box);
    }
    box.innerHTML = `
      <summary>
        <span>Advisor 정기 권장사항 다이제스트 (BriefingSubscription · ${(data.items || []).length}건)</span>
        <span class="adv-inline-bar" data-adv-stop-prop="1">
          <a class="cs-btn cs-btn-sm" href="/api/v1/advisor/export?format=xlsx">Excel (.xlsx)</a>
          <a class="cs-btn cs-btn-sm" href="/api/v1/advisor/export?format=csv">CSV 다운로드</a>
          <a class="cs-btn cs-btn-sm" href="/api/v1/advisor/export?format=json">JSON 다운로드</a>
        </span>
      </summary>
      <div class="adv-inline-body">
        <form id="advEvDigestForm" class="adv-form-inline">
          <label class="adv-field-inline">다이제스트 이름<input type="text" name="name" placeholder="예: 주간 경영진 스코어카드" required></label>
          <label class="adv-field-inline">주기<select name="frequency"><option value="weekly">매주</option><option value="biweekly">격주</option><option value="monthly">매월</option></select></label>
          <label class="adv-field-inline">페르소나<select name="persona"><option value="executive">임원 요약</option><option value="engineering">엔지니어 실행 목록</option><option value="finops">FinOps · 탄소</option></select></label>
          <label class="adv-field-inline">타임존<select name="timezone"><option value="Asia/Seoul">Asia/Seoul</option><option value="UTC">UTC</option></select></label>
          <div class="adv-inline-bar"><button type="submit" class="cs-btn cs-btn-sm cs-btn-primary">구독 추가</button><button type="button" class="cs-btn cs-btn-sm" id="advDigestPreviewBtn">미리보기</button></div>
        </form>
        <div id="advEvDigestPrev" class="adv-tradeoff-box" hidden></div>
        <div class="adv-inline-table-wrap"><table class="adv-inline-table"><thead><tr><th>구독명</th><th>주기 · Cron</th><th>페르소나</th><th>다음 발송</th></tr></thead><tbody>
          ${(data.items || []).length ? data.items.map((d) => `<tr><td><strong>${esc(d.name)}</strong></td><td>${esc(d.frequency)} · <code>${esc(d.cron_expression)}</code></td><td><span class="adv-pill is-human">${esc(d.persona)}</span></td><td>${esc(d.next_run_at)}</td></tr>`).join("") : `<tr><td colspan="4" style="text-align:center;color:var(--cs-text-soft);padding:12px;">등록된 정기 다이제스트 구독이 없습니다.</td></tr>`}
        </tbody></table></div>
      </div>
    `;
    box.querySelector("#advDigestPreviewBtn")?.addEventListener("click", () => {
      const fd = new FormData(box.querySelector("#advEvDigestForm"));
      const p = String(fd.get("persona") || "executive");
      const map = {
        executive: "임원 스코어카드: 종합 Advisor 점수 · 5대 필러 변화 · 추정 절감액 · 긴급 은퇴 Top 3",
        engineering: "엔지니어 실행 목록: High 영향도 Fix PR 링크 · 은퇴 D-Day · 7대 안전장치 상태",
        finops: "FinOps · GreenOps 리포트: RI(P1Y/P3Y) · Savings Plan · 고아 디스크 · 탄소(kgCO2e)",
      };
      const prev = box.querySelector("#advEvDigestPrev");
      prev.hidden = false;
      prev.innerHTML = `<strong>페르소나 미리보기 (${esc(p)})</strong><div style="font-size:12.5px;color:var(--cs-text-soft);">${esc(map[p] || map.executive)}</div>`;
    });
    box.querySelector("#advEvDigestForm")?.addEventListener("submit", async (e) => {
      e.preventDefault();
      const fd = new FormData(e.target);
      const ok = await fetchJson("/api/v1/advisor/digests", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          name: fd.get("name"),
          scope: "전체 스코프",
          categories: ["cost", "security", "reliability", "operational_excellence", "performance"],
          frequency: fd.get("frequency"),
          timezone: fd.get("timezone"),
          locale: "ko",
          persona: fd.get("persona"),
          channels: ["Email", "Teams"],
          enabled: true,
        }),
      }, "adv_create_digest");
      if (ok) enhanceEvidenceReports();
    });
  }

  /* ── 8. /settings/runtime (VM Low-CPU Threshold · Lookback · RI Term · Environment Profile) ── */
  async function enhanceSettingsRuntime() {
    const panel = document.querySelector('.panel-view[data-panel-id="settings-runtime"]');
    if (!panel || panel.hidden) return;
    const cfgData = await fetchJson("/api/v1/advisor/config", null, "adv_set_cfg");
    if (!cfgData) return;
    st.lastConfig = cfgData;
    const c = cfgData.config || {};
    let box = panel.querySelector("#advSetRuntimeMount");
    if (!box) {
      box = document.createElement("details");
      box.id = "advSetRuntimeMount";
      box.className = "adv-inline-disclosure";
      box.open = true;
      panel.appendChild(box);
    }
    box.innerHTML = `
      <summary><span>Advisor 평가 임계치 · Right-sizing 정책 (저CPU ${esc(c.low_cpu_threshold_p95 ?? 5)}% · ${esc(c.ri_term || "P3Y")})</span><span class="adv-pill">즉시 반영</span></summary>
      <div class="adv-inline-body">
        <form id="advSetCfgForm" class="adv-form-inline">
          <label class="adv-field-inline">VM 저CPU P95 임계치<select id="advSetLowCpu"><option value="5" ${c.low_cpu_threshold_p95 === 5 ? "selected" : ""}>5%</option><option value="10" ${c.low_cpu_threshold_p95 === 10 ? "selected" : ""}>10%</option><option value="15" ${c.low_cpu_threshold_p95 === 15 ? "selected" : ""}>15%</option><option value="20" ${c.low_cpu_threshold_p95 === 20 ? "selected" : ""}>20%</option></select></label>
          <label class="adv-field-inline">분석 기간<select id="advSetLb"><option value="7" ${c.lookback_days === 7 ? "selected" : ""}>7일</option><option value="14" ${c.lookback_days === 14 ? "selected" : ""}>14일</option><option value="30" ${c.lookback_days === 30 ? "selected" : ""}>30일</option><option value="60" ${c.lookback_days === 60 ? "selected" : ""}>60일</option></select></label>
          <label class="adv-field-inline">기본 RI 약정<select id="advSetRi"><option value="P3Y" ${c.ri_term === "P3Y" ? "selected" : ""}>3년 (P3Y)</option><option value="P1Y" ${c.ri_term === "P1Y" ? "selected" : ""}>1년 (P1Y)</option></select></label>
          <label class="adv-field-inline">환경 프로파일<select id="advSetProf"><option value="balanced" ${c.environment_profile === "balanced" ? "selected" : ""}>균형 (Balanced)</option><option value="prod_strict" ${c.environment_profile === "prod_strict" ? "selected" : ""}>운영 엄격 (Prod Strict)</option><option value="dev_cost_first" ${c.environment_profile === "dev_cost_first" ? "selected" : ""}>개발 비용 우선 (Dev Cost-First)</option></select></label>
          <div class="adv-inline-bar">
            <button type="submit" class="cs-btn cs-btn-sm cs-btn-primary">적용</button>
            <button type="button" class="cs-btn cs-btn-sm" id="advDiscardConfigBtn">변경 취소</button>
          </div>
        </form>
        <div id="advSetCfgMsg" style="font-size:12px;color:var(--sig-live-text);"></div>
      </div>
    `;
    box.querySelector("#advDiscardConfigBtn")?.addEventListener("click", () => enhanceSettingsRuntime());
    box.querySelector("#advSetCfgForm")?.addEventListener("submit", async (e) => {
      e.preventDefault();
      const next = Object.assign({}, c, {
        low_cpu_threshold_p95: Number(box.querySelector("#advSetLowCpu").value || 5),
        lookback_days: Number(box.querySelector("#advSetLb").value || 30),
        ri_term: box.querySelector("#advSetRi").value || "P3Y",
        environment_profile: box.querySelector("#advSetProf").value || "balanced",
      });
      const res = await fetchJson("/api/v1/advisor/config", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(next),
      }, "adv_set_save");
      if (res?.ok) {
        box.querySelector("#advSetCfgMsg").textContent = `적용 완료 (저CPU ${res.config.low_cpu_threshold_p95}% · ${res.config.ri_term} · 세션 오버레이)`;
      }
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
        openRuleDrawer(el.getAttribute("data-adv-open"));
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
    else if (pid === "rules") enhanceGovernanceRules();
    else if (pid === "ontology") enhanceOntologyWorkbooks();
    else if (pid === "scope") enhanceScopeConfig();
    else if (pid === "vulnerability-risk") enhanceOpsSecurity();
    else if (pid === "alert-quality") enhanceOpsAlerts();
    else if (pid === "reports") enhanceEvidenceReports();
    else if (pid === "settings-runtime") enhanceSettingsRuntime();
  }

  function closeAdvisorDrawer() {
    const scrim = document.getElementById("advSharedDrawerScrim");
    if (scrim && !scrim.hidden) scrim.hidden = true;
    st.activeRule = null;
    st.pendingConfirm = null;
    st.statusBanner = "";
  }

  window.fdaiAdvisor = {
    openRule: openRuleDrawer,
    closeDrawer: closeAdvisorDrawer,
    resetRulesFilters: resetAdvisorRulesFilters,
    loadRulesPane: (host) => enhanceGovernanceRules(host),
    setRulesFilter: (patch) => {
      if (!patch || typeof patch !== "object") return;
      if (patch.pillar !== undefined) st.pillar = patch.pillar;
      if (patch.advisorView !== undefined) {
        st.advisorView = patch.advisorView;
        st.retirementsOnly = patch.advisorView === "retirements";
        st.savingsOnly = patch.advisorView === "savings";
      }
      if (patch.impact !== undefined) st.impact = patch.impact;
      if (patch.viewing !== undefined) st.viewing = patch.viewing;
      const host = document.querySelector('.panel-view[data-panel-id="rules"] #govAdvisorWafPane');
      if (host) enhanceGovernanceRules(host);
    },
    getState: () => ({
      pillar: st.pillar,
      advisorView: st.advisorView,
      retirementsOnly: st.retirementsOnly,
      savingsOnly: st.savingsOnly,
      impact: st.impact,
      viewing: st.viewing,
    }),
    refresh: () => enhanceActivePanel(true),
  };

  window.addEventListener("fdai:urlstatechange", () => {
    hydrateFromUrl();
  });
  window.addEventListener("fdai:panelchange", () => setTimeout(() => {
    hydrateFromUrl();
    enhanceActivePanel(false);
  }, 60));
  window.addEventListener("popstate", () => setTimeout(() => {
    const deepRule = hydrateFromUrl();
    enhanceActivePanel(false);
    if (deepRule) openRuleDrawer(deepRule);
  }, 60));
  document.addEventListener("DOMContentLoaded", () => {
    const deepRule = hydrateFromUrl();
    setTimeout(() => {
      enhanceActivePanel(false);
      if (deepRule) openRuleDrawer(deepRule);
    }, 120);
  });
})();
