// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/* FDAI Console v1 - Settings: pure texts and rules that state what a value really says.
 *
 * Every text is a [ko, en] pair. No DOM access, so tests/settings_display_facts.test.cjs runs it as is.
 */
(function () {
  "use strict";

  // One entry per kind of check. The check that ran decides the text, not the probe id alone.
  const PROBE_TEXT = {
    "agent-events.store": [
      ["에이전트 이벤트 저장소 점검", "Agent event store check"],
      ["에이전트가 주고받는 이벤트를 PostgreSQL에서 읽고 쓸 수 있는지 확인합니다.", "Checks that the events between agents can be read and written in PostgreSQL."],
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

  // PostgreSQL reports its size in MB ("1772 MB"); a value past 1 GB reads better in GB.
  function sizeText(raw) {
    return String(raw == null ? "" : raw).replace(/\b(\d{4,}) MB\b/g, (whole, mb) =>
      (Number(mb) >= 1024 ? `${(Number(mb) / 1024).toFixed(1)} GB` : whole));
  }

  // What to say about one alert delivery. Each cause needs its own evidence in the recorded error.
  const DELIVERY_CAUSES = [
    [/telegram_token_rejected/,
      ["Telegram이 봇 토큰을 받아들이지 않아 전달되지 않았습니다.", "Telegram does not accept the bot token, so the alert was not delivered."],
      ["Telegram 설정에서 봇 토큰을 다시 저장하세요.", "Save the bot token again in the Telegram settings."]],
    [/telegram_chat_(?:not_found|forbidden|moved)/,
      ["봇이 정해 둔 채팅에 글을 쓸 수 없어 전달되지 않았습니다.", "The bot cannot write in the chosen chat, so the alert was not delivered."],
      ["그룹이나 채널에 봇이 있는지 확인하고, Telegram 설정에서 채팅을 다시 고르세요.", "Check that the bot is in the group or channel, then choose the chat again in the Telegram settings."]],
    [/telegram_unreachable/,
      ["api.telegram.org에 연결하지 못해 전달되지 않았습니다.", "api.telegram.org could not be reached, so the alert was not delivered."],
      ["방화벽에서 api.telegram.org를 허용했는지 확인하세요.", "Check that the firewall allows api.telegram.org."]],
    [/WorkflowTriggerIsNotEnabled|trigger is not enabled|state 'Suspended'/i,
      ["알림을 받는 Teams 워크플로가 꺼져 있어 전달되지 않았습니다.", "The Teams workflow that receives alerts is turned off, so the alert was not delivered."],
      ["Power Automate에서 알림용 워크플로를 다시 켜세요.", "Turn the alert workflow back on in Power Automate."]],
    [/\b(?:http )?40[13]\b|unauthori[sz]ed|forbidden/i,
      ["받는 서비스가 접근을 거부해 전달되지 않았습니다.", "The receiving service refused access, so the alert was not delivered."],
      ["외부 연동 설정에서 채널의 주소와 인증 값을 확인하세요.", "Check the channel address and credentials in the integration settings."]],
    [/\b(?:http )?(?:404|410)\b|not found/i,
      ["알림을 받을 주소를 찾을 수 없어 전달되지 않았습니다.", "The receiving address was not found, so the alert was not delivered."],
      ["외부 연동 설정에서 웹훅 주소가 맞는지 확인하세요.", "Check the webhook address in the integration settings."]],
    [/\b(?:http )?429\b|too many requests/i,
      ["짧은 시간에 요청이 많아 받는 서비스가 알림을 거절했습니다.", "The receiving service rejected the alert because of too many requests."],
      ["잠시 뒤 다음 알림이 정상으로 전달되는지 확인하세요.", "Check that the next alert is delivered after a short wait."]],
    [/webhook_transport_error/,
      ["받는 주소에 연결하지 못해 전달되지 않았습니다.", "The receiving address could not be reached, so the alert was not delivered."],
      ["방화벽에서 이 채널의 주소를 열었는지 확인하세요.", "Check that the firewall allows the address of this channel."]],
    [/timed? ?out|timeout/i,
      ["받는 서비스가 제시간에 응답하지 않아 전달을 확인하지 못했습니다.", "The receiving service did not answer in time, so delivery is not confirmed."],
      ["받는 서비스의 상태를 확인하세요.", "Check the status of the receiving service."]],
    [/\bhttp[ _]5\d\d\b/i,
      ["받는 서비스에 오류가 생겨 전달되지 않았습니다.", "The receiving service had an error, so the alert was not delivered."],
      ["받는 서비스의 상태를 확인하세요.", "Check the status of the receiving service."]],
  ];
  // Teams gives these codes a meaning of its own.
  const TEAMS_CAUSES = [
    [/WorkflowTriggerIsNotEnabled|trigger is not enabled|state 'Suspended'/i,
      ["알림을 받는 Teams 워크플로가 꺼져 있습니다.", "The Teams workflow that receives the alerts is turned off."],
      ["Teams의 워크플로 앱에서 내 워크플로를 열고, 이 워크플로의 ··· 메뉴에서 켜기를 누르세요.", "Open the Workflows app in Teams, find this workflow and choose Turn on in its ... menu."]],
    [/\b(?:http[ _])?40[13]\b|unauthori[sz]ed|forbidden|AuthorizationFailed/i,
      ["Teams가 이 주소로 보내는 것을 거부했습니다.", "Teams refused a message to this address."],
      ["주소 끝이 잘렸거나 로그인이 필요한 템플릿으로 만든 주소입니다. 설명이 '누구나'로 시작하는 '채널에 웹후크 알림 보내기'로 주소를 새로 만들어 모두 붙여넣으세요.", "The end of the address is missing, or its template needs a sign-in. Create a new address with 'Send webhook alerts to a channel', whose description says anyone, and paste all of it."]],
    [/\b(?:http[ _])?(?:404|410)\b|not ?found/i,
      ["이 주소의 Teams 워크플로를 찾을 수 없습니다.", "The Teams workflow of this address was not found."],
      ["워크플로가 삭제됐거나 만든 사람이 조직을 떠났을 수 있습니다. 주소를 새로 만들어 저장하세요.", "The workflow may be deleted, or its owner may have left. Create a new address and save it."]],
    [/webhook_transport_error/,
      ["Teams 주소에 연결하지 못했습니다.", "The Teams address could not be reached."],
      ["Teams 설정에서 연결 확인을 누르면 방화벽과 DNS 중 어디에서 막혔는지 보여 줍니다.", "Press Check the connection in the Teams settings to see whether the firewall or DNS stops it."]],
  ];
  const DELIVERY_OTHER = {
    recorded: [["알림이 전달되지 않았습니다. 기록된 오류는 아래 추적 정보에 있습니다.", "The alert was not delivered. The recorded error is in the tracking section below."],
      ["추적 정보의 오류 내용을 확인한 뒤 외부 연동 설정을 점검하세요.", "Read the error in the tracking section, then check the integration settings."]],
    unrecorded: [["알림이 전달되지 않았습니다. 실패 이유는 기록되지 않았습니다.", "The alert was not delivered. No reason was recorded."],
      ["외부 연동 설정에서 채널 연결을 확인하세요.", "Check the channel connection in the integration settings."]],
    delivered: [["알림이 정상으로 전달되었습니다.", "The alert was delivered."], null],
    waiting: [["알림을 아직 전달하는 중입니다.", "The alert is still being delivered."], null],
  };
  const DELIVERY_STATE = {
    delivered: ["전달 완료", "Delivered", "live"],
    failed: ["전달 실패", "Delivery failed", "sec"],
    waiting: ["전달 중", "In progress", "sre"],
  };

  function deliveryText(record) {
    const rec = record || {};
    const state = String(rec.state || "").toLowerCase();
    const error = [rec.last_error_code, rec.http_status != null ? `HTTP ${rec.http_status}` : "", rec.error_detail].filter(Boolean).join(" ");
    const kind = state === "delivered" || state === "sent" ? "delivered"
      : (state === "failed" || state === "dlq" || rec.last_error_code ? "failed" : "waiting");
    const known = String(rec.channel_kind || "").toLowerCase() === "teams" ? TEAMS_CAUSES.concat(DELIVERY_CAUSES) : DELIVERY_CAUSES;
    const cause = kind === "failed" ? known.find(([pattern]) => pattern.test(error)) : null;
    const [summary, next] = cause ? cause.slice(1)
      : DELIVERY_OTHER[kind === "failed" ? (rec.last_error_code || rec.error_detail ? "recorded" : "unrecorded") : kind];
    const channel = String(rec.channel_kind || "").trim();
    const name = channel ? channel.charAt(0).toUpperCase() + channel.slice(1).toLowerCase() : "";
    const what = String(rec.conversation_id || "").startsWith("alert:") ? "경보 알림" : "알림";
    const [status, , tone] = DELIVERY_STATE[kind];
    return { title: `${name ? `${name} ` : ""}${what} · ${status}`, status, state: DELIVERY_STATE[kind].slice(0, 2), tone, summary, next };
  }

  window.fdaiSettingsFacts = {
    sizeText, deliveryText, probeText, readinessReason, activeT1Model, isMeasuredT1, t1PoolCounts, signatureStage, serviceHealthText, editionText, licenseText,
  };

  // Screens render the Korean text; the locale switch swaps it through this catalog.
  const CATALOG = {
    "3단계 · 로컬 소스 이미지 빌드": "Step 3 · Local source image build",
    "이 저장소의 소스로 이미지를 빌드합니다. Hub 서명은 쓰지 않습니다.": "Builds the image from this repository. No Hub signature is used.",
    "3단계 · 오프라인 묶음 서명 · 체크섬 검증": "Step 3 · Offline bundle signature and checksum check",
    "반입한 묶음의 공개키 서명과 체크섬을 배포할 때 검증합니다.": "The imported bundle's signature and checksum are checked at deployment.",
    "hub.msfdai.com 서명 이미지를 배포할 때 검증합니다. 실패해도 소스 빌드로 바꾸지 않습니다.": "The signed hub.msfdai.com image is checked at deployment. A failure never switches to a source build.",
  };
  const DELIVERY_PAIRS = TEAMS_CAUSES.concat(DELIVERY_CAUSES).map((entry) => entry.slice(1)).concat(Object.values(DELIVERY_OTHER), [Object.values(DELIVERY_STATE)])
    .map((pairs) => pairs.filter(Boolean));
  Object.values(PROBE_TEXT).concat(DELIVERY_PAIRS, Object.values(EDITION_TEXT).map((pair) => [pair]), [[LICENSE_OK]])
    .forEach((pairs) => pairs.forEach(([ko, en]) => { if (ko !== en) CATALOG[ko] = en; }));
  if (window.fdaiV1I18n && typeof window.fdaiV1I18n.registerCatalog === "function") {
    window.fdaiV1I18n.registerCatalog(CATALOG);
  } else {
    (window.__FDAI_I18N_DOMAIN_CATALOGS__ = window.__FDAI_I18N_DOMAIN_CATALOGS__ || []).push(CATALOG);
  }
})();
