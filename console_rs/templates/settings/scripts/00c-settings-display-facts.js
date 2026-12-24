/* FDAI Console v1 - Settings: pure texts and rules that state what a value really says.
 *
 * Every text is a [ko, en] pair. No DOM access, so tests/settings_display_facts.test.cjs runs it as is.
 */
(function () {
  "use strict";

  // One entry per kind of check. The check that ran decides the text, not the probe id alone.
  const PROBE_TEXT = {
    "kafka.round-trip": [
      ["이벤트 버스(Redpanda) 왕복 점검", "Event bus (Redpanda) round-trip check"],
      ["이벤트 버스에 점검 메시지를 보내고 저장된 위치를 다시 읽습니다.", "Sends a probe message to the event bus and reads its stored position back."],
    ],
    "kafka.round-trip:pg-outbox": [
      ["이벤트 전달 저장소 쓰기 점검", "Event delivery store write check"],
      ["이 설치에는 이벤트 버스가 없습니다. PostgreSQL에 값을 쓸 수 있는지만 확인합니다.", "This installation has no event bus. Only a PostgreSQL write is checked."],
    ],
    "catalog.load": [
      ["보존 정책 · MCP 카탈로그 표 읽기 점검", "Retention policy and MCP catalog table read check"],
      ["두 표를 읽을 수 있는지 확인합니다. 규칙과 온톨로지 내용은 확인하지 않습니다.", "Checks that both tables can be read. Rule and ontology contents are not checked."],
    ],
    "identity.token": [
      ["로그인 인증 설정 점검", "Sign-in configuration check"],
      ["인증 설정 값이 채워져 있는지 확인합니다. 토큰을 실제로 발급하지는 않습니다.", "Checks that the sign-in settings resolve. No token is issued."],
    ],
    "audit.chain": [
      ["운영 이력 표 읽기 점검", "Audit table read check"],
      ["운영 이력 표를 읽을 수 있는지 확인합니다. 해시 연결은 확인하지 않습니다.", "Checks that the audit table can be read. Hash links are not checked."],
    ],
    "audit.chain:hash_links": [
      ["운영 이력 해시 연결 점검", "Audit hash link check"],
      ["가장 최근 기록부터 최대 200건이 앞 기록의 해시와 이어지는지 확인합니다. 기록 내용의 변조는 확인하지 않습니다.", "Checks that up to 200 of the newest records link to the hash before them. Tampering with record contents is not checked."],
    ],
  };

  function probeText(id, probe) {
    const key = String(id || "").trim();
    return PROBE_TEXT[`${key}:${probe?.backend || ""}`] || PROBE_TEXT[`${key}:${probe?.check || ""}`] || PROBE_TEXT[key] || null;
  }

  // Why a row of the readiness card is not "ready". Codes come from discovery-readiness.
  function readinessReason(rawCode) {
    const code = String(rawCode || "").trim();
    const count = (code.match(/\((\d+) /) || [])[1] || "";
    const starts = (prefix) => code.startsWith(prefix);
    if (starts("collector_not_yet_observed")) return ["수집 기록이 아직 없습니다", "The collector has not recorded a result yet"];
    if (starts("graph_permission_not_checked")) return ["비공개 AKS는 없습니다. Entra ID Graph 권한은 확인하지 않았습니다", "No private AKS cluster. Entra ID Graph permissions were not checked"];
    if (starts("entra_or_aks_not_measured")) return ["인벤토리가 정상이 아니어서 확인하지 못했습니다", "Not checked because the inventory is not healthy"];
    if (starts("aks_private_cluster_outbound_connector_required")) return [`비공개 AKS ${count}개에 아웃바운드 커넥터가 필요합니다`, `${count} private AKS cluster(s) need the outbound connector`];
    if (starts("log_analytics_public_query_disabled")) return ["작업 영역이 공용 쿼리를 차단합니다. 비공개 연결이 필요합니다", "The workspace blocks public queries. A private link is required"];
    if (starts("scope_access_lost")) return ["구독 접근 권한이 사라져 마지막 수집 값을 유지합니다", "Scope access was lost. The last collected values are kept"];
    if (starts("partial_domain_coverage")) return ["일부 항목만 수집했습니다", "Only part of this domain was collected"];
    if (code === "collector_degraded") return ["수집기가 정상이 아닙니다", "The collector is not healthy"];
    if (/_query_(failed|error)$/.test(code)) return ["조회에 실패했습니다", "The query failed"];
    return ["수집기가 문제를 알렸습니다", "The collector reported a problem"];
  }

  // The T1 model that answers now. The probe's pick is only a pick until the running process uses it.
  function activeT1Model(payload) {
    const routing = payload?.routing || {};
    const candidates = Array.isArray(routing.candidates) ? routing.candidates : [];
    const known = payload && Object.prototype.hasOwnProperty.call(payload, "bound_deployment");
    const deployment = (known ? payload.bound_deployment : routing.selected_deployment) || null;
    const candidate = candidates.find((c) => c.deployment === deployment) || null;
    return {
      deployment,
      candidate,
      isProbePick: Boolean(deployment) && routing.selected_deployment === deployment,
      measured: isMeasuredT1(candidate),
    };
  }

  function isMeasuredT1(candidate) {
    return Boolean(candidate) && Number(candidate.samples || 0) > 0 && candidate.total_p50_ms != null;
  }

  // Unmeasured candidates are neither healthy nor failed, so they get their own count.
  function t1PoolCounts(candidates) {
    const list = Array.isArray(candidates) ? candidates : [];
    const healthy = list.filter((c) => c.status === "measured" && isMeasuredT1(c) && Number(c.circuit_open_remaining_secs || 0) === 0).length;
    return { healthy, unmeasured: list.filter((c) => !isMeasuredT1(c) && c.status !== "unhealthy").length, total: list.length };
  }

  // Stage 3 of a deployment differs by path; the other stages report this installation as it is now.
  const SIGNATURE_STAGE = {
    hub: ["3단계 · Hub 공개키 서명 · 다이제스트 검증", "hub.msfdai.com 서명 이미지를 배포할 때 검증합니다. 실패해도 소스 빌드로 바꾸지 않습니다."],
    source: ["3단계 · 로컬 소스 이미지 빌드", "이 저장소의 소스로 이미지를 빌드합니다. Hub 서명은 쓰지 않습니다."],
    offline: ["3단계 · 오프라인 묶음 서명 · 체크섬 검증", "반입한 묶음의 공개키 서명과 체크섬을 배포할 때 검증합니다."],
  };

  function signatureStage(path) {
    const [label, detail] = SIGNATURE_STAGE[path] || SIGNATURE_STAGE.hub;
    return { label, detail };
  }

  // Services with no configured address were tried at the local default only: silence there is no fault.
  function serviceHealthText(data) {
    const total = Number(data?.services_total || 0);
    const expected = data?.services_expected == null ? total : Number(data.services_expected);
    const healthy = Number(data?.services_healthy || 0);
    const outside = Math.max(0, total - expected);
    const outsideKo = outside > 0 ? ` · 주소 미설정 ${outside}개` : "";
    if (!(Number(data?.services_measured) > 0)) return `미측정 (${expected}개 서비스 미연결)${outsideKo}`;
    return `${healthy} / ${expected} 정상${outsideKo}`;
  }

  const EDITION_TEXT = {
    "lite-observe-alert": ["Lite (관찰 · 알림)", "Lite (observe and alert)"],
    "standard-sre": ["Standard", "Standard"],
    "full-enterprise": ["Enterprise", "Enterprise"],
  };

  function editionText(id) {
    const key = String(id || "").trim();
    if (!key) return ["지정 없음 (화면 제한 없음)", "Not set (no panel limits)"];
    return EDITION_TEXT[key] || [key, key];
  }

  const LICENSE_OK = ["정상 (특이사항 없음)", "Normal (no notice)"];
  const NOT_MEASURED = ["미측정", "Not measured"];

  function licenseText(licensing) {
    const notice = String(licensing?.notice || "").trim();
    if (!licensing?.observed_at || !notice) return NOT_MEASURED;
    return notice === "none" ? LICENSE_OK : [notice, notice];
  }

  window.fdaiSettingsFacts = {
    probeText, readinessReason, activeT1Model, isMeasuredT1, t1PoolCounts, signatureStage, serviceHealthText, editionText, licenseText,
  };

  // Screens render the Korean text; the locale switch swaps it through this catalog.
  const CATALOG = {
    "3단계 · 로컬 소스 이미지 빌드": "Step 3 · Local source image build",
    "이 저장소의 소스로 이미지를 빌드합니다. Hub 서명은 쓰지 않습니다.": "Builds the image from this repository. No Hub signature is used.",
    "3단계 · 오프라인 묶음 서명 · 체크섬 검증": "Step 3 · Offline bundle signature and checksum check",
    "반입한 묶음의 공개키 서명과 체크섬을 배포할 때 검증합니다.": "The imported bundle's signature and checksum are checked at deployment.",
    "hub.msfdai.com 서명 이미지를 배포할 때 검증합니다. 실패해도 소스 빌드로 바꾸지 않습니다.": "The signed hub.msfdai.com image is checked at deployment. A failure never switches to a source build.",
  };
  Object.values(PROBE_TEXT).concat(Object.values(EDITION_TEXT).map((pair) => [pair]), [[LICENSE_OK]])
    .forEach((pairs) => pairs.forEach(([ko, en]) => { if (ko !== en) CATALOG[ko] = en; }));
  if (window.fdaiV1I18n && typeof window.fdaiV1I18n.registerCatalog === "function") {
    window.fdaiV1I18n.registerCatalog(CATALOG);
  } else {
    (window.__FDAI_I18N_DOMAIN_CATALOGS__ = window.__FDAI_I18N_DOMAIN_CATALOGS__ || []).push(CATALOG);
  }
})();
