// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

  /* Readable wording. Raw signals stay in the tracking section; these build what a person reads. */
  function tmIsEn() {
    return (document.documentElement.lang || "").toLowerCase().indexOf("en") === 0;
  }

  /* English of Korean text that a shared catalog already translates (rule names, finding reasons). */
  function tmCatalogText(ko) {
    if (!ko || !tmIsEn()) return ko || "";
    var engine = window.fdaiV1I18n;
    return engine && typeof engine.translate === "function" ? engine.translate(ko) : ko;
  }

  function tmZoneName() {
    var tz = window.fdaiTimezone;
    return tz && typeof tz.get === "function" ? tz.get() : "Asia/Seoul";
  }

  /* Clock in the console timezone. The date is added when the event is not from today. */
  function tmTime(raw) {
    var d = raw instanceof Date ? raw : new Date(String(raw || ""));
    if (isNaN(d.getTime())) return String(raw || "");
    var zone = tmZoneName();
    var dayOf = function (x) {
      return new Intl.DateTimeFormat("en-CA", { timeZone: zone, year: "numeric", month: "2-digit", day: "2-digit" }).format(x);
    };
    var clock = new Intl.DateTimeFormat("en-GB", { timeZone: zone, hour: "2-digit", minute: "2-digit", second: "2-digit", hour12: false }).format(d);
    var day = dayOf(d);
    return day === dayOf(new Date()) ? clock : day.slice(5) + " " + clock.slice(0, 5);
  }

  function tmTimeWithZone(raw) {
    return tmTime(raw) + (tmZoneName() === "UTC" ? " UTC" : " KST");
  }

  var TM_TYPE_TEXT = {
    "microsoft.compute/restorepointcollections": ["디스크 복원 지점", "Disk restore point"],
    "microsoft.cdn/profiles": ["Front Door 프로필", "Front Door profile"],
    "microsoft.managedidentity/userassignedidentities": ["관리 ID", "Managed identity"],
    "microsoft.network/loadbalancers": ["부하 분산 장치", "Load balancer"],
    "microsoft.security/pricings": ["Defender 플랜", "Defender plan"]
  };

  /* Split an Azure resource path into the name, type and group a person recognizes. */
  function tmResource(raw) {
    var path = String(raw || "").trim();
    var out = { name: path, type: "", group: "", raw: path };
    if (path.indexOf("/") < 0 && !/^scope-[0-9a-f]+$/i.test(path)) return out;
    var group = path.match(/\/resource-?groups?\/([^/]+)/i);
    if (group) out.group = group[1];
    /* A role assignment has no name of its own: name the resource it grants access to. */
    var target = path.replace(/\/providers\/microsoft\.authorization\/roleassignments\/[^/]+$/i, "");
    var at = target.toLowerCase().lastIndexOf("/providers/");
    if (at < 0) {
      out.name = group ? group[1] : tUi("구독 전체", "Whole subscription");
      out.type = group ? tUi("리소스 그룹", "Resource group") : tUi("구독", "Subscription");
      return out;
    }
    var seg = target.slice(at + 11).split("/");
    var type = (seg[0] + "/" + (seg[1] || "")).toLowerCase();
    var names = [];
    for (var i = 2; i < seg.length; i += 2) if (seg[i]) names.push(seg[i]);
    /* A deleted vault sits under its location, which is not part of its name. */
    if ((seg[1] || "").toLowerCase() === "locations" && names.length > 1) names.shift();
    out.name = names.join(" / ") || target;
    var known = TM_TYPE_TEXT[type];
    if (known) out.type = tUi(known[0], known[1]);
    else if (typeof window.fdaiHumanizeAzureType === "function") out.type = tmCatalogText(window.fdaiHumanizeAzureType(type));
    return out;
  }

  /* The resource a detection is about. The stored path names it best; some sources only give a name. */
  function tmTarget(ev) {
    var target = tmResource(String(ev.resourceRef || "").indexOf("/") >= 0 ? ev.resourceRef : ev.resource);
    if (/^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i.test(target.name)) target.name = tUi("이름을 확인하지 못한 계정", "Account without a known name");
    return target;
  }

  function tmHubName(name) {
    return /^Global \/ Control Plane$/i.test(String(name || "")) ? tUi("전역 서비스", "Global services") : String(name || "");
  }

  var TM_CATEGORY_TEXT = {
    exploit: ["노출과 취약점", "Exposure and weakness"],
    malware: ["악성코드", "Malware"],
    phishing: ["계정과 권한", "Accounts and access"],
    ddos: ["트래픽 폭주", "Traffic flood"]
  };
  function tmCategory(cat) {
    var t = TM_CATEGORY_TEXT[cat];
    return t ? tUi(t[0], t[1]) : "";
  }

  function tmSeverity(sev) {
    var t = { critical: ["치명", "Critical"], high: ["높음", "High"], medium: ["보통", "Medium"], low: ["낮음", "Low"] }[String(sev || "").toLowerCase()];
    return t ? tUi(t[0], t[1]) : "";
  }

  function tmSeverityTone(sev) {
    var s = String(sev || "").toLowerCase();
    return s === "critical" ? "sec" : s === "high" ? "sre" : "neutral";
  }

  /* Where a detection came from, in words. The stored value names a program. */
  function tmSourceName(raw) {
    var v = String(raw || "");
    if (v === "airgapped-ingest") return tUi("직접 보낸 로그", "Logs sent in directly");
    if (/inventory_observer/.test(v)) return tUi("Azure 리소스 점검", "Azure resource check");
    if (/t0_opa/.test(v)) return tUi("운영 규칙 점검", "Rule check");
    if (v.indexOf("code-security:") === 0) return tUi("코드 보안 · ", "Code security · ") + v.slice(14);
    var country = typeof COUNTRY_KO_LABELS === "object" ? COUNTRY_KO_LABELS[v] : "";
    return country && !tmIsEn() ? country : v || tUi("기록 없음", "No record");
  }

  /* What each kind of log shows. The stored label lists product names. */
  var TM_CHANNEL_TEXT = {
    posture_ontology: ["Azure 설정 점검", "Azure settings"],
    code_security: ["코드 보안", "Code security"],
    ddos_volumetric: ["네트워크 트래픽", "Network traffic"],
    l7_waf_http: ["웹 요청", "Web requests"],
    entra_identity: ["계정과 활동 로그", "Account and activity logs"],
    defender_xdr: ["서버 보안", "Server security"],
    k8s_supply_chain: ["Kubernetes와 빌드", "Kubernetes and builds"],
    ai_llm_mcp: ["AI 사용", "AI use"]
  };
  function tmChannel(c) {
    var t = TM_CHANNEL_TEXT[c.id];
    return t ? tUi(t[0], t[1]) : tUi(c.label_ko || c.id, c.label_en || c.id);
  }

  var TM_CHANNEL_LOGS = {
    ddos_volumetric: ["NetFlow · 방화벽 로그", "NetFlow and firewall logs"],
    l7_waf_http: ["WAF · 웹 서버 로그", "WAF and web server logs"],
    entra_identity: ["클라우드 활동 · 로그인 로그", "Cloud activity and sign-in logs"],
    defender_xdr: ["EDR · 서버 보안 로그", "EDR and server security logs"],
    k8s_supply_chain: ["Kubernetes 감사 · 빌드 로그", "Kubernetes audit and build logs"],
    ai_llm_mcp: ["AI 게이트웨이 로그", "AI gateway logs"]
  };

  /* What is expected of the operator, from the recorded state and tier only. */
  function tmActionLabel(ev) {
    if (ev.state === "resolved") return tUi("해결됨", "Resolved");
    if (ev.tier === "T0") return ev.synthetic ? tUi("자동 차단", "Auto-blocked") : tUi("규칙 평가", "Rule check");
    if (ev.tier === "T1") return tUi("추가 검토", "Further review");
    if (ev.tier === "T2") return tUi("담당자 검토", "Operator review");
    return tUi("확인 필요", "Needs review");
  }

  var TM_METRIC_TEXT = {
    RunsStarted: ["실행 시작 수", "Runs started"],
    RequestCount: ["요청 수", "Request count"],
    Requests: ["요청 수", "Request count"],
    Transactions: ["트랜잭션 수", "Transactions"],
    SuccessfulPullCount: ["이미지 가져오기 수", "Image pulls"],
    ServiceApiHit: ["API 호출 수", "API calls"],
    PacketCount: ["패킷 수", "Packet count"]
  };

  var TM_SIM_TEXT = {
    "SQL Injection (CVE-2026-1842)": "SQL 삽입 공격 시도 (CVE-2026-1842)",
    "K8s API RBAC Escalation Probe": "Kubernetes API 권한 상승 시도",
    "SSRF IMDS Metadata Probe": "서버 요청 위조로 메타데이터 조회 시도",
    "OpenSSH Pre-Auth RCE Attempt": "OpenSSH 인증 전 원격 코드 실행 시도",
    "Ransomware C2 Beacon Callback": "랜섬웨어 제어 서버 통신",
    "Cryptominer Container Drop": "컨테이너에 암호화폐 채굴기 설치",
    "Botnet Mirai Variant Scanner": "Mirai 변종 봇넷 스캔",
    "Entra ID Token Replay Attempt": "Entra ID 토큰 재사용 시도",
    "OAuth Consent Phishing Hook": "OAuth 동의 피싱",
    "Key Vault Secret Credential Spray": "Key Vault 비밀 대상 자격 증명 대입",
    "L7 HTTP/2 Rapid Reset Flood": "HTTP/2 Rapid Reset 폭주 공격",
    "WAF Edge Rate-Limit Surge": "WAF 요청 한도 초과 급증"
  };

  function tmRuleText(kind, value) {
    var api = window.fdaiLabsRuleText;
    return api && typeof api[kind] === "function" ? api[kind](value) || "" : "";
  }

  /* The kind of a detection, read from its recorded name. */
  function tmKind(vector) {
    var v = String(vector || "").replace(/^\[shadow\]\s*/i, "").replace(/^Activity Threat [A-Z0-9-]+:\s*/i, "").trim();
    var m = v.match(/^Critical Azure Monitor stress on (.+)$/i);
    if (m) return { id: "metric", metric: m[1] };
    m = v.match(/^Azure Policy NonCompliant:\s*(.+)$/i) || v.match(/^azure-policy\.(.+)$/i);
    if (m) return { id: "policy", policy: m[1] };
    m = v.match(/^defender\.assessment\.(.+)$/i);
    if (m) return { id: "posture", words: m[1].replace(/-/g, " ") };
    m = v.match(/^defender\.cve\.(CVE-[\d-]+)$/i);
    if (m) return { id: "cve", cve: m[1].toUpperCase() };
    m = v.match(/^Required Defender for Cloud Standard plans missing:\s*(.+)$/i);
    if (m) return { id: "plans", plans: m[1].split(/\s*,\s*/) };
    m = v.match(/^One caller deleted (\d+) distinct resources within (\d+) minutes/i);
    if (m) return { id: "massDelete", count: m[1], minutes: m[2] };
    m = v.match(/^Correlated high-risk key enumeration \((.*)\)$/i);
    if (m) return { id: "keyList", detail: m[1], count: (m[1].match(/count_10m=(\d+)/) || [])[1] || "" };
    m = v.match(/^Defender for Cloud pricing changed to `*([^`]*)`*/i);
    if (m) return { id: "pricing", level: m[1].trim() };
    m = v.match(/^Weekly App Service config drift \((.*)\)$/i);
    if (m) return { id: "appDrift", detail: m[1].replace(/`/g, "") };
    m = v.match(/^Azure Service Health (?:Active Outage|\w+):\s*(.+)$/i);
    if (m) return { id: "serviceHealth", notice: m[1] };
    m = v.match(/^Outbound internet egress anomaly \(dest=`?([^`,)]+)(?:`?, bytes=(\d+))?/i);
    if (m) return { id: "egress", dest: m[1], bytes: m[2] };
    if (/^Monitoring\/diagnostic defense evasion/i.test(v)) return { id: "logStop" };
    if (/^(?:Cloud VPC Peering|Virtual Network Peering or Transit Route)/i.test(v)) return { id: "peering" };
    if (/^Log store or data collection rule deleted or purged/i.test(v)) return { id: "logDelete" };
    if (/^Azure ResourceHealth Unavailable/i.test(v)) return { id: "resourceHealth" };
    if (/^Unauthorized Shadow AI Endpoint/i.test(v)) return { id: "shadowAi" };
    if (/^AI Service Protection Settings/i.test(v)) return { id: "aiGuard" };
    m = v.match(/^Unapproved AOAI model or capacity deployed \(model=`*([^`,)]*)/i);
    if (m) return { id: "aiModel", model: m[1] };
    if (/^Disk or snapshot export link issued/i.test(v)) return { id: "diskLink" };
    if (/^Key Vault or managed HSM deleted or purged/i.test(v)) return { id: "vaultDelete" };
    if (/^Storage account key\/SAS operation/i.test(v)) return { id: "sasCaller" };
    if (/Role Escalation$/i.test(v)) return { id: "role" };
    if (/Account SAS Token Exfiltration$/i.test(v)) return { id: "sas" };
    if (/^Federated Identity Credential/i.test(v)) return { id: "federated" };
    if (/^Code Security Finding$/i.test(v)) return { id: "code" };
    if (Object.prototype.hasOwnProperty.call(TM_SIM_TEXT, v)) return { id: "sim", name: v };
    var rule = tmRuleText("name", v);
    if (rule) return { id: "rule", rule: rule };
    return { id: "other", name: v };
  }

  function tmMetricName(metric) {
    var t = TM_METRIC_TEXT[metric];
    return t ? tUi(t[0], t[1]) : metric;
  }

  /* The Korean sentence that the rule recorded, without the stored fields after it. A rule records its
   * short name only in English. */
  function tmSaid(observation) {
    var text = String(observation || "").replace(/\s*\[[^\[\]]*=[^\]]*\]\s*$/, "").replace(/\s*\(`?[\w.]+(?:\/[\w.]+)+`?\)/g, "").replace(/`/g, "").replace(/\.$/, "").trim();
    return /[가-힣]/.test(text) ? text : "";
  }

  function tmVectorLabel(vector, observation) {
    var k = tmKind(vector);
    switch (k.id) {
      case "metric": return tUi("지표 위험 신호 · ", "Metric alert · ") + tmMetricName(k.metric);
      case "policy": {
        var policyName = tmRuleText("policy", k.policy);
        return policyName ? tmCatalogText(policyName.replace(/\s*준수$/, "") + " 미준수") : tUi("Azure Policy 미준수", "Azure Policy not met");
      }
      case "posture": {
        var said = tmRuleText("posture", k.words);
        var named = said ? tmCatalogText(said) : tUi("Defender 권장 사항 미충족", "");
        /* The id is the recorded sentence, cut after 56 characters. */
        return named && !(tmIsEn() && /[가-힣]/.test(named)) ? named
          : k.words.charAt(0).toUpperCase() + k.words.slice(1) + (k.words.length >= 54 ? "…" : "");
      }
      case "cve": return tUi(k.cve + " 취약점", k.cve + " vulnerability");
      case "plans": return tUi("필수 Defender 플랜 꺼짐", "Required Defender plans are off");
      case "massDelete": return tUi("짧은 시간에 리소스 대량 삭제", "Many resources deleted in a short time");
      case "keyList": return tUi("키 목록 반복 조회", "Repeated key listing");
      case "pricing": return tUi("Defender 플랜 등급 변경", "Defender plan tier changed");
      case "vaultDelete": return tUi("Key Vault 삭제", "Key Vault deleted");
      case "egress": return tUi("평소와 다른 바깥 통신 · ", "Unusual outbound traffic · ") + k.dest;
      case "logDelete": return tUi("로그 저장소 삭제", "Log store deleted");
      case "logStop": return tUi("로그 수집 설정 변경 (기록 숨기기 의심)", "Log collection changed (possible hiding of traces)");
      case "peering": return tUi("가상 네트워크 연결 추가 또는 변경", "Virtual network peering added or changed");
      case "diskLink": return tUi("디스크 내보내기 링크 발급", "Disk export link issued");
      case "appDrift": return tUi("App Service 설정이 기준과 다름", "App Service settings differ from the baseline");
      case "serviceHealth": return tUi("Azure 서비스 공지", "Azure service notice");
      case "resourceHealth": return tUi("리소스 사용 불가 보고", "Resource reported unavailable");
      case "shadowAi": return tUi("승인되지 않은 AI 모델 배포 의심", "Possible unapproved AI model deployment");
      case "aiModel": return tUi("승인되지 않은 AI 모델 배포", "Unapproved AI model deployment") + (k.model ? " · " + k.model : "");
      case "aiGuard": return tUi("AI 서비스의 보호 설정 변경", "AI service protection settings changed");
      case "sasCaller": return tUi("허용 목록 밖 계정의 스토리지 키 사용", "Storage key used by an account not on the allow list");
      case "role": return tUi("역할 할당 추가 (권한 상승 의심)", "Role assignment added (possible escalation)");
      case "sas": return tUi("스토리지 SAS 발급 (유출 의심)", "Storage SAS issued (possible data theft)");
      case "federated": return tUi("외부 로그인 신뢰 추가 (백도어 의심)", "Federated sign-in trust added (possible backdoor)");
      case "code": return tUi("코드 보안 탐지", "Code security finding");
      case "sim": return tUi(TM_SIM_TEXT[k.name], k.name);
      case "rule": return tmCatalogText(k.rule + " 미준수");
      default: {
        var name = k.name.replace(/`/g, "");
        name = window.fdaiV1Humanize?.seenSigns?.(name) || name;
        return name ? tUi(tmSaid(observation) || name, name) : tUi("보안 탐지", "Security detection");
      }
    }
  }

  /* One-paragraph summary and next step for a detection. Only recorded facts are used. */
  function tmExplain(ev) {
    var k = tmKind(ev.vector);
    var target = tmTarget(ev);
    var name = target.name;
    /* Quotes mark a real resource name; "whole subscription" is a description. */
    var q = target.raw.toLowerCase().indexOf("/providers/") < 0 && target.type ? name : "'" + name + "'";
    var seen = String(ev.observation || "");
    var done = ev.state === "resolved";
    var activityLog = tUi("활동 로그에서 작업한 계정을 확인하고, 승인되지 않은 작업이면 되돌리세요.", "Check who did this in the activity log, and undo it if it was not approved.");
    switch (k.id) {
      case "metric": {
        var stress = (seen.match(/normalized stress=([\d.]+)/i) || [])[1];
        return {
          summary: tUi(q + "의 " + tmMetricName(k.metric) + " 지표가 위험 수준에 도달했습니다." + (done ? " 지금은 해결된 상태입니다." : ""),
            tmMetricName(k.metric) + " on " + q + " reached the critical level." + (done ? " It is resolved now." : "")),
          facts: stress ? [[tUi("부하 수준 (1.00이 최대)", "Load level (1.00 is the maximum)"), stress]] : [],
          next: done
            ? tUi("지금 할 일은 없습니다. 같은 신호가 반복되면 지표 추이를 확인하세요.", "Nothing to do now. If it repeats, check the metric trend.")
            : tUi("리소스의 지표 추이를 확인해 부하가 계속되는지 살펴보세요.", "Check the metric trend to see whether the load continues.")
        };
      }
      case "policy": {
        var policy = tmRuleText("policy", k.policy);
        return {
          summary: policy
            ? tUi("구독이 '" + policy + "' 정책을 지키지 않고 있습니다.", "The subscription does not meet the policy '" + tmCatalogText(policy) + "'.")
            : tUi("구독이 Azure Policy 1건을 지키지 않고 있습니다.", "The subscription does not meet one Azure Policy."),
          next: tUi("취약점 · 노출 위험 화면에서 정책 내용과 대상 리소스를 확인하세요.", "Check the policy and the affected resources in Vulnerabilities & Exposure Risk.")
        };
      }
      case "cve":
        return {
          summary: tUi(q + "에서 알려진 취약점 " + k.cve + "이(가) 확인됐습니다.", "The known vulnerability " + k.cve + " was found on " + q + "."),
          next: tUi("취약점 · 노출 위험 화면에서 고쳐진 버전과 대상 리소스를 확인하세요.", "Check the fixed version and the affected resources in Vulnerabilities & Exposure Risk.")
        };
      case "plans":
        return {
          summary: tUi("필수 Defender for Cloud 플랜 " + k.plans.length + "개가 꺼져 있습니다.", k.plans.length + " required Defender for Cloud plans are off."),
          facts: [[tUi("꺼진 플랜", "Plans that are off"), k.plans.join(", ")]],
          next: tUi("비용을 확인한 뒤 꺼진 플랜을 켜세요.", "Check the cost, then turn on the missing plans.")
        };
      case "logStop":
        return {
          summary: tUi(q + "의 로그 수집 설정이 바뀌었습니다. 공격자가 흔적을 숨길 때도 같은 변경을 합니다.", "The log collection settings of " + q + " changed. Attackers make the same change to hide their traces."),
          next: activityLog
        };
      case "peering":
        return {
          summary: tUi(q + "에 다른 가상 네트워크와의 연결이 추가되거나 바뀌었습니다. 의도하지 않은 연결이면 데이터가 밖으로 나갈 수 있습니다.", "A connection to another virtual network was added to or changed on " + q + ". If it is not intended, data can leave through it."),
          next: activityLog
        };
      case "massDelete":
        return {
          summary: tUi("한 계정이 " + k.minutes + "분 안에 서로 다른 리소스 " + k.count + "개를 삭제했습니다.", "One account deleted " + k.count + " different resources within " + k.minutes + " minutes."),
          next: tUi("작업한 계정에 계획된 삭제였는지 확인하세요. 아니라면 계정 권한을 먼저 회수하세요.", "Ask the account owner whether this was planned. If not, remove the account's access first.")
        };
      case "keyList":
        return {
          summary: tUi(q + "의 키 목록을 10분 동안 " + (k.count ? k.count + "회" : "여러 번") + " 조회했습니다.", "The keys of " + q + " were listed " + (k.count ? k.count + " times" : "several times") + " in 10 minutes.")
            + (/prior_rbac=false/.test(k.detail) && /two_hop=false/.test(k.detail) && /new_ip=false/.test(k.detail)
              ? tUi(" 새 IP나 직전 권한 변경은 없었습니다.", " There was no new IP address and no recent permission change.") : ""),
          next: tUi("자동화 작업이 조회한 것인지 확인하고, 아니라면 키를 교체하세요.", "Check whether an automated job did this. If not, rotate the keys.")
        };
      case "pricing":
        return {
          summary: tUi("Defender '" + name + "' 플랜의 등급이 바뀌었습니다. ", "The tier of the Defender plan '" + name + "' changed. ")
            + (k.level ? tUi("바뀐 등급은 " + k.level + "입니다.", "The new tier is " + k.level + ".") : tUi("바뀐 등급은 기록되지 않았습니다.", "The new tier was not recorded.")),
          next: tUi("Azure Portal의 Defender for Cloud에서 현재 등급을 확인하세요.", "Check the current tier in Defender for Cloud in the Azure portal.")
        };
      case "vaultDelete":
        if (/purge\/action/i.test(ev.vector)) {
          return {
            summary: tUi("Key Vault " + q + "의 영구 삭제가 기록됐습니다. 영구 삭제한 Key Vault는 복구할 수 없습니다.", "The permanent deletion (purge) of Key Vault " + q + " was recorded. A purged Key Vault cannot be recovered."),
            next: tUi("작업한 계정에 계획된 작업이었는지 확인하고, 이 Key Vault를 쓰던 서비스를 점검하세요.", "Ask the account owner whether this was planned, and check the services that used this Key Vault.")
          };
        }
        return {
          summary: tUi("Key Vault " + q + "의 삭제가 기록됐습니다.", "The deletion of Key Vault " + q + " was recorded."),
          next: tUi("계획된 삭제가 아니라면 소프트 삭제 보존 기간 안에 복구하세요.", "If this was not planned, recover it within the soft-delete retention period.")
        };
      case "appDrift":
        return {
          summary: tUi("주간 점검에서 " + q + " 앱의 설정이 기준과 다른 것으로 확인됐습니다.", "The weekly check found that the settings of the app " + q + " differ from the baseline."),
          facts: k.detail ? [[tUi("확인된 설정", "Settings found"), k.detail]] : [],
          next: tUi("앱의 배포 방식과 SCM 기본 인증 설정을 확인하고, 의도한 값이 아니면 되돌리세요.", "Check how the app is deployed and its SCM basic authentication setting. Restore them if the values are not intended.")
        };
      case "serviceHealth":
        return {
          summary: tUi("Azure가 이 구독에 서비스 공지를 보냈습니다. 침입 신호는 아닙니다.", "Azure sent a service notice for this subscription. It is not a sign of an intrusion."),
          facts: [[tUi("공지 제목 (원문)", "Notice title"), k.notice]],
          next: tUi("Azure Portal의 Service Health에서 내 리소스가 영향을 받는지 확인하세요.", "Check in Service Health in the Azure portal whether your resources are affected.")
        };
      case "resourceHealth":
        return {
          summary: tUi("Azure가 " + q + "를 사용할 수 없는 상태로 보고했습니다. 침입 신호는 아닙니다.", "Azure reported that " + q + " is unavailable. It is not a sign of an intrusion."),
          next: tUi("일부러 중지한 것인지 확인하고, 아니라면 Azure Portal의 리소스 상태에서 원인을 확인하세요.", "Check whether it was stopped on purpose. If not, see the cause under Resource health in the Azure portal.")
        };
      case "aiGuard":
        return {
          summary: tUi(q + "의 AI 보호 설정이 바뀌거나 지워졌습니다.", "AI protection settings on " + q + " were changed or removed."),
          next: activityLog
        };
      case "shadowAi":
        return {
          summary: tUi(q + "에서 승인되지 않은 AI 엔드포인트나 모델 배포로 의심되는 작업이 탐지됐습니다.", "An action on " + q + " looks like an unapproved AI endpoint or model deployment."),
          next: activityLog
        };
      case "egress":
        return {
          summary: tUi(q + "에서 '" + k.dest + "' 주소로 나가는 통신이 평소와 달라 탐지됐습니다.", "Traffic from " + q + " to '" + k.dest + "' differed from the usual pattern."),
          facts: [[tUi("통신한 주소", "Address contacted"), k.dest]].concat(k.bytes ? [[tUi("보낸 데이터", "Data sent"), k.bytes === "0" ? tUi("이 로그에는 전송량이 없음", "The log has no size") : Number(k.bytes).toLocaleString("en-US") + tUi("바이트", " bytes")]] : []),
          next: tUi("이 서버가 써야 하는 주소인지 확인하고, 아니라면 방화벽에서 막으세요.", "Check whether this server needs the address. If not, block it in the firewall.")
        };
      case "logDelete":
        return {
          summary: tUi("로그 저장소 " + q + "의 삭제가 기록됐습니다. 저장소가 없으면 그 뒤의 활동을 확인할 수 없습니다.", "The deletion of the log store " + q + " was recorded. Without it, later activity cannot be checked."),
          next: activityLog
        };
      case "diskLink":
        return {
          summary: tUi("승인 목록에 없는 계정이 " + q + "의 내보내기 링크를 발급했습니다. 링크가 있으면 디스크 내용을 내려받을 수 있습니다.", "An account that is not on the approved list issued an export link for " + q + ". Anyone with the link can download the disk contents."),
          next: tUi("백업 같은 예상한 작업인지 확인하고, 아니라면 링크를 바로 취소하세요.", "Check whether this was expected, such as a backup. If not, revoke the link now.")
        };
      case "sasCaller":
        return {
          summary: tUi("허용 목록에 없는 계정이 " + q + "의 키 또는 SAS를 요청했습니다.", "An account that is not on the allow list requested a key or SAS for " + q + "."),
          next: tUi("정상 계정이면 허용 목록에 추가하고, 아니라면 스토리지 키를 교체하세요.", "Add the account to the allow list if it is expected. If not, rotate the storage keys.")
        };
      case "role":
        return {
          summary: tUi(q + "에 역할 할당이 추가됐습니다. 권한 상승에 쓰일 수 있는 작업이라 확인이 필요합니다.", "A role assignment was added on " + q + ". It can be used to gain higher access, so it needs a check."),
          next: activityLog
        };
      case "sas":
        return {
          summary: tUi(q + "에서 계정 SAS 발급이 호출됐습니다. 데이터 유출에 쓰일 수 있는 작업이라 확인이 필요합니다.", "An account SAS was issued for " + q + ". It can be used to take data out, so it needs a check."),
          next: tUi("발급한 계정이 예상한 계정인지 확인하고, 아니라면 스토리지 키를 교체하세요.", "Check whether the account that issued it is expected. If not, rotate the storage keys.")
        };
      case "federated":
        return {
          summary: tUi("관리 ID " + q + "에 외부 로그인 신뢰가 추가됐습니다. 외부 시스템이 비밀번호 없이 이 ID를 쓸 수 있게 됩니다.", "A federated sign-in trust was added to managed identity " + q + ". It lets an outside system use this identity without a password."),
          next: activityLog
        };
      case "code":
        return {
          summary: tUi("저장소 " + q + "의 코드 보안 검사에서 나온 항목입니다. 파일과 수정 방법은 코드 보안 화면에 있습니다.", "This came from the code security scan of repository " + q + ". The file and the fix are in Code Security."),
          next: tUi("코드 보안 화면에서 해당 파일과 수정 방법을 확인하세요.", "Check the file and the fix in Code Security.")
        };
      case "posture":
      case "rule": {
        var reason = tmCatalogText(tmRuleText("reason", (seen.match(/\(([a-z0-9_:. -]+)\)\s*$/i) || [])[1]));
        return {
          summary: tUi(q + "에서 기준을 지키지 않은 설정이 확인됐습니다.", "A setting on " + q + " does not meet the standard.")
            + (reason ? tUi(" 확인된 내용: ", " Found: ") + reason + "." : ""),
          next: tUi("취약점 · 노출 위험 화면에서 고치는 방법을 확인하세요.", "Check how to fix it in Vulnerabilities & Exposure Risk.")
        };
      }
      case "sim":
        return {
          summary: tUi("시뮬레이션 예시입니다. " + (COUNTRY_KO_LABELS[ev.originCode] || ev.originCountry || "외부") + "에서 " + q + " 방향으로 들어오는 공격을 가정한 것으로, 실제 리소스와 방화벽은 바뀌지 않습니다.",
            "This is a simulation example. It shows an attack from " + (ev.originCountry || "outside") + " toward " + q + ". No real resource or firewall changes."),
          next: tUi("실제 탐지를 보려면 시뮬레이션을 끄세요.", "Turn off the simulation to see real detections.")
        };
      default:
        return {
          summary: tUi(q + "에서 보안 신호가 탐지됐습니다.", "A security signal was detected on " + q + "."),
          next: tUi("취약점 · 노출 위험 화면에서 자세한 내용을 확인하세요.", "Check the details in Vulnerabilities & Exposure Risk.")
        };
    }
  }

  function mountThreatMap(rootEl, opts) {
    if (!rootEl || rootEl.dataset.tmMounted === "1") return null;
    rootEl.dataset.tmMounted = "1";

    var cfg = Object.assign({
      specimen: false,
      stageSelector: "[data-tm-stage]",
      webglSelector: "[data-tm-webgl]",
      hudSelector: "[data-tm-hud]",
      tooltipSelector: "[data-tm-tooltip]"
    }, opts || {});

    var stageEl = rootEl.querySelector(cfg.stageSelector);
    var glCanvas = rootEl.querySelector(cfg.webglSelector);
    var hudCanvas = rootEl.querySelector(cfg.hudSelector);
    var tooltipEl = rootEl.querySelector(cfg.tooltipSelector);
    if (!stageEl || !glCanvas || !hudCanvas) return null;

    var hudCtx = hudCanvas.getContext("2d");
    var prefersReducedMotion = Boolean(window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches);
    var renderer = createWebGLRenderer(glCanvas);
    var fallback2d = renderer ? null : glCanvas.getContext("2d");

    var st = {
      specimen: Boolean(cfg.specimen),
      simulationOn: Boolean(cfg.specimen),
      liveMeasured: false,
      liveStatusNote: "",
      liveEvents: [],
      observedHubs: [],
      highRiskCount: 0,
      hilPendingCount: null,
      tierSource: "ontology_finding",
      liveExposureCount: 0,
      liveTrajectoryCount: 0,
      lastPulseRefreshMs: 0,
      paused: false,
      burstMode: false,
      projMode: "flat",
      morph: 0,
      targetMorph: 0,
      autoRotate: true,
      zoom: 1.0,
      panX: 0,
      panY: 0,
      rotLon: -108,
      rotLat: 18,
      subFilter: "all",
      filters: { exploit: true, malware: true, phishing: true, ddos: true },
      rankTab: "targets",
      auditRecords: [],
      eventCache: new Map(),
      feedHovering: false,
      lastFeedSig: "",
      lastRankSig: "",
      lastAuditSig: "",
      totalAttacks: 0,
      tierCounts: { T0: 0, T1: 0, T2: 0 },
      catCounts: { exploit: 0, malware: 0, phishing: 0, ddos: 0 },
      originCounts: new Map(),
      targetCounts: new Map(),
      vectorCounts: new Map(),
      vectorSaid: new Map(),
      activeArcs: [],
      impacts: [],
      recentFeed: [],
      auditHistory: [],
      selectedEventId: null,
      eventSeq: 1,
      fps: 60,
      evPerSec: 0,
      engine: renderer ? "WebGL2" : "2D Canvas",
      stageW: 640,
      stageH: 400,
      dpr: 1,
      isDragging: false,
      dragMoved: false,
      dragX: 0,
      dragY: 0,
      sparkTotal: [12, 14, 13, 16, 15, 18, 17, 19]
    };

    var engineBadgeEl = rootEl.querySelector("[data-tm-engine-badge]");
    if (engineBadgeEl) {
      engineBadgeEl.textContent = renderer ? tUi("WebGL2 가속", "WebGL2") : tUi("2D Canvas 폴백", "2D Fallback");
    }

    function projectGeo(lon, lat, alt) {
      var w = st.stageW, h = st.stageH;
      var aspect = w / Math.max(h, 1);
      var flatX = (lon / 180) * 0.93 * st.zoom + st.panX;
      var flatY = ((lat - 10) / 72) * 0.88 * st.zoom + st.panY + alt * 0.26 * st.zoom;
      var phi = lat * DEG;
      var lam = (lon + st.rotLon) * DEG;
      var r = 1.0 + alt * 0.28;
      var gx = r * Math.cos(phi) * Math.sin(lam);
      var gy = r * Math.sin(phi);
      var gz = r * Math.cos(phi) * Math.cos(lam);
      var tilt = st.rotLat * DEG;
      var cosT = Math.cos(tilt), sinT = Math.sin(tilt);
      var ry = gy * cosT - gz * sinT;
      var rz = gy * sinT + gz * cosT;
      var sc = 0.78 * st.zoom;
      var m = st.morph;
      var ndcX = flatX * (1 - m) + ((gx * sc) / aspect) * m;
      var ndcY = flatY * (1 - m) + (ry * sc) * m;
      var depth = (1 - m) + m * rz;
      return {
        ndcX: ndcX,
        ndcY: ndcY,
        px: (ndcX * 0.5 + 0.5) * w,
        py: (0.5 - ndcY * 0.5) * h,
        depth: depth
      };
    }

    function sampleArc(ev, t) {
      var lon = ev.srcLon + (ev.dstLon - ev.srcLon) * t;
      var lat = ev.srcLat + (ev.dstLat - ev.srcLat) * t;
      var alt = Math.sin(Math.PI * t) * ev.peakAlt;
      return projectGeo(lon, lat, alt);
    }

    function resizeCanvases() {
      var rect = stageEl.getBoundingClientRect();
      if (rect.width < 10 || rect.height < 10) return;
      st.stageW = Math.max(280, Math.floor(rect.width));
      st.stageH = Math.max(240, Math.floor(rect.height));
      st.dpr = Math.min(window.devicePixelRatio || 1, 2);
      glCanvas.width = Math.floor(st.stageW * st.dpr);
      glCanvas.height = Math.floor(st.stageH * st.dpr);
      hudCanvas.width = Math.floor(st.stageW * st.dpr);
      hudCanvas.height = Math.floor(st.stageH * st.dpr);
      if (renderer) renderer.gl.viewport(0, 0, glCanvas.width, glCanvas.height);
    }

    function getDisplayHubs() {
      /* The built-in hubs are drawing examples for the component page. A live map with no
         observed hub shows none. */
      if (!st.specimen) return st.observedHubs;
      return st.subFilter === "all"
        ? AZURE_HUBS
        : AZURE_HUBS.filter(function (h) { return h.sub === st.subFilter; });
    }

    function getDisplayOriginNodes() {
      var byCode = new Map();
      if (!st.simulationOn) {
        (st.observedOrigins || []).forEach(function (o) {
          if (typeof o.lon !== "number" || typeof o.lat !== "number") return;
          byCode.set(o.code, {
            code: o.code,
            country: o.country || o.code,
            lon: o.lon,
            lat: o.lat,
            count: Number(o.count || 0),
            isRef: false
          });
        });
      } else {
        st.activeArcs.forEach(function (ev) {
          if (!ev.originCode || typeof ev.srcLon !== "number" || typeof ev.srcLat !== "number") return;
          var prev = byCode.get(ev.originCode);
          if (prev) {
            prev.count += 1;
          } else {
            byCode.set(ev.originCode, {
              code: ev.originCode,
              country: ev.originCountry || ev.originCode,
              lon: ev.srcLon,
              lat: ev.srcLat,
              count: 1,
              isRef: false
            });
          }
        });
      }
      if (st.showGlobalRefCountries) {
        GLOBAL_REF_COUNTRIES.forEach(function (ref) {
          if (!byCode.has(ref.code)) byCode.set(ref.code, ref);
        });
      }
      return Array.from(byCode.values());
    }

    function resetCounters() {
      st.totalAttacks = 0;
      st.highRiskCount = 0;
      st.resolvedCount = 0;
      st.criticalCount = 0;
      st.highRiskResolvedCount = 0;
      st.hilPendingCount = null;
      st.liveExposureCount = 0;
      st.liveTrajectoryCount = 0;
      st.tierCounts = { T0: 0, T1: 0, T2: 0 };
      st.catCounts = { exploit: 0, malware: 0, phishing: 0, ddos: 0 };
      st.originCounts = new Map();
      st.targetCounts = new Map();
      st.vectorCounts = new Map();
      st.activeArcs = [];
      st.impacts = [];
      st.recentFeed = [];
      st.auditHistory = [];
      st.selectedEventId = null;
      st.lastFeedSig = "";
      st.lastRankSig = "";
      st.lastAuditSig = "";
      st.lastCovSig = "";
      st.lastHubsSig = "";
      st.lastSparkLive = false;
    }

    function cacheEvent(ev) {
      if (!ev || !ev.id) return;
      st.eventCache.set(ev.id, ev);
      if (st.eventCache.size > 256) {
        var oldest = st.eventCache.keys().next().value;
        if (oldest) st.eventCache.delete(oldest);
      }
    }

    function recordEvent(ev, now) {
      ev.createdAt = now;
      ev.impacted = false;
      cacheEvent(ev);
      st.activeArcs.push(ev);
      if (st.activeArcs.length > 64) st.activeArcs.shift();
      st.totalAttacks += 1;
      st.catCounts[ev.cat] = (st.catCounts[ev.cat] || 0) + 1;
      st.tierCounts[ev.tier] = (st.tierCounts[ev.tier] || 0) + 1;
      st.originCounts.set(ev.originCode, (st.originCounts.get(ev.originCode) || 0) + 1);
      st.targetCounts.set(ev.hubName, (st.targetCounts.get(ev.hubName) || 0) + 1);
      st.vectorCounts.set(ev.vector, (st.vectorCounts.get(ev.vector) || 0) + 1);
      st.vectorSaid.set(ev.vector, ev.observation);
      st.recentFeed.unshift(ev);
      if (st.recentFeed.length > 18) st.recentFeed.pop();
      st.auditHistory.unshift(ev);
      if (st.auditHistory.length > 12) st.auditHistory.pop();
    }

    function spawnSyntheticAttack(now) {
      var weights = [
        { k: "exploit", w: 34 },
        { k: "ddos", w: 28 },
        { k: "malware", w: 23 },
        { k: "phishing", w: 15 }
      ].filter(function (x) { return st.filters[x.k]; });
      if (!weights.length) return;

      var hubs = st.subFilter === "all"
        ? AZURE_HUBS
        : AZURE_HUBS.filter(function (h) { return h.sub === st.subFilter; });
      if (!hubs.length) return;

      var sumW = weights.reduce(function (a, b) { return a + b.w; }, 0);
      var r = Math.random() * sumW;
      var cat = weights[0].k;
      for (var i = 0; i < weights.length; i++) {
        r -= weights[i].w;
        if (r <= 0) { cat = weights[i].k; break; }
      }
      var origin = ORIGIN_NODES[Math.floor(Math.random() * ORIGIN_NODES.length)];
      var hub = hubs[Math.floor(Math.random() * hubs.length)];
      var pool = SYNTHETIC_CATALOG[cat];
      var tpl = pool[Math.floor(Math.random() * pool.length)];
      var resource = hub.resources[Math.floor(Math.random() * hub.resources.length)];
      var dist = Math.hypot(hub.lon - origin.lon, hub.lat - origin.lat);

      recordEvent({
        id: "SIM-" + String(st.eventSeq++).padStart(5, "0"),
        ts: tmTime(new Date()),
        at: new Date().toISOString(),
        category: cat,
        duration: prefersReducedMotion ? 2600 : (1650 + Math.floor(Math.random() * 1200)),
        cat: cat,
        tone: CAT_TONE[cat],
        vector: tpl.name,
        mitre: tpl.mitre,
        agent: tpl.agent,
        tier: tpl.tier,
        originCode: origin.code,
        originCountry: origin.country,
        srcLon: origin.lon + (Math.random() - 0.5) * 4,
        srcLat: origin.lat + (Math.random() - 0.5) * 3,
        srcIp: origin.ipPrefix + (10 + Math.floor(Math.random() * 230)),
        hubId: hub.id,
        hubCode: hub.code,
        hubName: hub.name,
        subscription: hub.sub,
        resource: resource,
        dstLon: hub.lon,
        dstLat: hub.lat,
        peakAlt: Math.min(0.95, 0.24 + dist / 240),
        telemetryKind: "live_trajectory",
        synthetic: true,
        weight: 1 + Math.floor(Math.random() * (st.burstMode ? 8 : 3))
      }, now);
    }

    function openDetailInspector(title, meta, facts, body, focusCoords, extraOpts) {
      if (st.specimen) {
        var readout = rootEl.querySelector("[data-tm-readout]");
        if (readout) {
          readout.innerHTML = "<span>" + tUi("선택 항목", "Selected") + ": <strong>" + escHtml(title) + "</strong> · " + escHtml(meta) + "</span><span>" + escHtml(body) + "</span>";
        }
        return;
      }
      var opts2 = extraOpts || {};
      var mark = (opts2.badges || []).filter(function (b) { return b && b.label; });
      var link = opts2.id && st.linkedItem === opts2.id;
      if (window.FdaiParts) {
        window.FdaiParts.drawer.open({
          id: opts2.id || "",
          title: title,
          badge: mark[0] ? { text: mark[0].label, tone: mark[0].tone } : null,
          meta: [tUi("실험", "Experiment")].concat(mark.slice(1).map(function (b) { return b.label; }), meta || []).join(" · "),
          summary: body || "",
          facts: (facts || []).filter(function (kv) { return kv && kv[1] != null && String(kv[1]) !== ""; }),
          sections: Array.isArray(opts2.items) ? [{
            title: opts2.itemsTitle || tUi("관련 탐지", "Related detections"),
            empty: opts2.emptyText || tUi("표시할 항목이 없습니다.", "Nothing to show."),
            list: opts2.items.map(function (it) {
              return { name: it.title, sub: [it.sub, it.meta].filter(Boolean).join(" · "), badge: it.badge ? { text: it.badge, tone: it.tone } : null, onOpen: it.onOpen };
            })
          }] : [],
          next: opts2.next || opts2.href ? { text: opts2.next || "", links: opts2.href ? [{ label: opts2.hrefLabel, href: opts2.href }] : [] } : undefined,
          refs: opts2.techRows || [],
          ask: tUi("[실시간 위협 탐지] '" + title + "' 항목의 근거와 지금 할 일을 설명해 줘. ", "[Threat detection] Explain the evidence and the next step for '" + title + "'. ") + (body || ""),
          context: { source_domain: "labs", source_panel: "threat-map", entity_kind: "metric" }
        }, link ? null : document.activeElement);
      }
      if (focusCoords) {
        if (st.projMode === "globe") {
          st.rotLon = -focusCoords.lon;
          st.rotLat = Math.max(-45, Math.min(45, focusCoords.lat * 0.6));
          st.autoRotate = false;
          var rotBtn = rootEl.querySelector("[data-tm-rotate]");
          if (rotBtn) rotBtn.setAttribute("aria-pressed", "false");
        } else {
          st.zoom = 1.35;
          st.panX = Math.max(-0.55, Math.min(0.55, -(focusCoords.lon / 180) * 0.65));
          st.panY = Math.max(-0.42, Math.min(0.42, -((focusCoords.lat - 10) / 72) * 0.55));
        }
      }
    }

    function linkExposure() {
      return {
        href: "/operations/vulnerability-risk",
        hrefLabel: tUi("취약점 · 노출 위험", "Vulnerabilities & Exposure Risk")
      };
    }

    function countOf(n) {
      return Number(n || 0).toLocaleString("en-US") + tUi("건", "");
    }

    function isSevere(ev) {
      return ev.severity === "critical" || ev.severity === "high";
    }

    /* The severity, or that it is resolved. */
    function tmStateBadge(ev) {
      var row = detectionRow(ev);
      return '<span class="cs-badge tone-' + escHtml(row.tone) + '">' + escHtml(row.badge) + "</span>";
    }

    /* One detection as a list row: its name, what it needs, where it is and when. */
    function detectionRow(ev) {
      return {
        title: tmVectorLabel(ev.vector, ev.observation),
        tone: ev.state === "resolved" ? "live" : ev.severity ? tmSeverityTone(ev.severity) : ev.tone,
        badge: ev.state === "resolved" || !ev.severity ? tmActionLabel(ev) : tmSeverity(ev.severity),
        sub: tmTarget(ev).name + " · " + tmHubName(ev.hubName),
        meta: ev.ts,
        onOpen: function () { openEventDetail(ev); }
      };
    }

    /* The server sends the first detections only, but it counts all of them. */
    function tmListTitle(ko, en, listed, total) {
      if (total <= listed) return tUi(ko, en);
      var shown = Number(listed).toLocaleString("en-US");
      var all = Number(total).toLocaleString("en-US");
      return tUi(ko + " (" + all + "건 중 " + shown + "건)", en + " (" + shown + " of " + all + ")");
    }

    /* Counts by region. With hubs, their complete counts are used instead of the listed events. */
    function regionsOf(events, countKey) {
      var byName = {};
      var hubs = countKey && !st.countRegionsFromEvents ? st.observedHubs || [] : [];
      hubs.forEach(function (h) { if (h[countKey] > 0) { var n = tmHubName(h.name); byName[n] = (byName[n] || 0) + h[countKey]; } });
      if (!hubs.length) events.forEach(function (ev) { var n = tmHubName(ev.hubName); byName[n] = (byName[n] || 0) + 1; });
      return Object.keys(byName).sort(function (a, b) { return byName[b] - byName[a]; }).slice(0, 3)
        .map(function (n) { return n + " " + countOf(byName[n]); }).join(", ");
    }

    function openKpiSidebar(kind) {
      var sim = st.simulationOn;
      var modeBadge = sim
        ? { tone: "human", label: tUi("시뮬레이션 예시", "Simulation") }
        : { tone: "live", label: tUi("실제 탐지", "Live") };
      var totalTier = st.tierCounts.T0 + st.tierCounts.T1 + st.tierCounts.T2;
      var events = sim ? st.recentFeed : st.liveEvents;
      var now = tmTimeWithZone(new Date());
      var simNote = tUi(" 실제 탐지가 아닙니다.", " These are not real detections.");
      var simNext = tUi("실제 탐지를 보려면 시뮬레이션을 끄세요.", "Turn off the simulation to see real detections.");

      if (!sim && !st.liveMeasured) {
        openDetailInspector(
          tUi("보안 탐지 수집 대기", "Waiting for security detections"),
          "",
          [],
          tUi("아직 보안 탐지를 수집하지 못해 이 수치를 알 수 없습니다.", "Security detections have not been collected yet, so this number is unknown."),
          null,
          { id: "kpi:" + kind, badges: [{ tone: "neutral", label: tUi("미측정", "Not measured") }], next: tUi("설정의 연동 화면에서 수집 상태를 확인하세요.", "Check the collection status in Settings, Integrations.") }
        );
        return;
      }

      if (kind === "t1" || kind === "t2") {
        var stepCount = kind === "t1" ? st.tierCounts.T1 : st.tierCounts.T2;
        var stepRows = events.filter(function (ev) { return ev.tier === (kind === "t1" ? "T1" : "T2"); });
        openDetailInspector(
          kind === "t1" ? tUi("추가 검토", "Further review") : tUi("담당자 검토", "Operator review"),
          now,
          [
            [tUi("이 단계에서 끝난 판단", "Decisions made at this step"), countOf(stepCount)],
            [tUi("전체 판단", "All decisions"), countOf(totalTier)],
            [tUi("비율", "Share"), totalTier > 0 ? ((stepCount / totalTier) * 100).toFixed(1) + "%" : ""]
          ],
          kind === "t1"
            ? tUi("규칙만으로 판단하지 못해 한 번 더 살펴본 신호입니다.", "Rules alone could not decide on these signals, so they were checked again.")
            : tUi("사람이 확인하도록 넘긴 신호입니다. 승인 요청이 만들어졌다는 뜻은 아닙니다.", "These signals were handed to a person. It does not mean that an approval request exists."),
          null,
          {
            id: "kpi:" + kind,
            badges: [modeBadge],
            next: stepRows.length ? tUi("아래 탐지에서 원인을 확인하세요.", "Check the cause in the detections below.") : tUi("지금 할 일은 없습니다.", "Nothing to do now."),
            itemsTitle: tUi("이 단계로 추정한 최근 탐지", "Recent detections placed at this step by name"),
            items: stepRows.slice(0, 8).map(detectionRow),
            emptyText: tUi("이 단계의 최근 탐지가 없습니다.", "No recent detections at this step.")
          }
        );
        return;
      }

      if (kind === "total") {
        var resolved = sim ? 0 : st.resolvedCount;
        var open = Math.max(0, st.totalAttacks - resolved);
        openDetailInspector(
          tUi("확인이 필요한 탐지", "Detections that need a check"),
          now,
          sim
            ? [
                [tUi("예시 탐지", "Example detections"), countOf(st.totalAttacks)],
                [tUi("지금 표시 중인 공격", "Attacks on the map"), countOf(st.activeArcs.length)],
                [tUi("예시에 쓰는 리전", "Regions in the example"), String(getDisplayHubs().length) + tUi("곳", "")]
              ]
            : [
                [tUi("확인이 필요한 탐지", "Needs a check"), countOf(open)],
                [tUi("해결된 탐지", "Resolved"), countOf(resolved)],
                [tUi("치명 · 높음", "Critical and high"), countOf(st.highRiskCount)],
                [tUi("밖에서 들어온 공격", "Attacks from outside"), countOf(st.liveTrajectoryCount)],
                [tUi("가장 많은 리전", "Regions with the most"), regionsOf(events, "findingCount")]
              ],
          sim
            ? tUi("시뮬레이션 예시 " + countOf(st.totalAttacks) + "을 보여 주고 있습니다.", "The map is showing " + countOf(st.totalAttacks) + " simulated detections.") + simNote
            : tUi("보안 탐지 " + countOf(st.totalAttacks) + "이 기록돼 있고, 이 중 " + countOf(open) + "을 확인해야 합니다.", countOf(st.totalAttacks) + " security detections are recorded, and " + countOf(open) + " need a check."),
          null,
          Object.assign({
            id: "kpi:total",
            badges: [modeBadge],
            next: sim ? simNext : open > 0 ? tUi("치명 등급 탐지부터 확인하세요.", "Start with the critical detections.") : tUi("지금 할 일은 없습니다.", "Nothing to do now."),
            itemsTitle: sim ? tUi("최근 탐지", "Recent detections") : tmListTitle("최근 탐지", "Recent detections", Math.min(8, events.length), st.totalAttacks),
            items: events.slice(0, 8).map(detectionRow)
          }, linkExposure())
        );
      } else if (kind === "blocked") {
        var enforced = st.tierMode === "enforced";
        var split = st.tierBreakdown || {};
        var checked = sim ? st.tierCounts.T0 : typeof split.t0_shadow === "number" ? split.t0_shadow : st.tierCounts.T0;
        /* Checks made in enforced mode. A check that found nothing is included, so this is not a block count. */
        var applied = !sim && typeof split.t0_enforced === "number" ? split.t0_enforced : 0;
        var ruleRows = sim
          ? events.filter(function (ev) { return ev.tier === "T0"; }).map(detectionRow)
          : (st.auditRecords || []).filter(function (a) { return a.tier === "T0"; }).map(function (a) {
              return {
                title: tmResource(a.target).name || tUi("대상 없음", "No target"),
                tone: a.mode === "enforce" ? "sec" : "live",
                badge: a.mode === "enforce" ? tUi("실제 적용", "Enforced") : tUi("관찰 전용", "Observe only"),
                sub: /t0_evaluate/.test(String(a.action_kind)) ? tUi("규칙 평가", "Rule check") : String(a.action_kind || ""),
                meta: tmTime(a.created_at)
              };
            });
        openDetailInspector(
          sim ? tUi("규칙 평가와 차단", "Rule checks and blocks") : tUi("규칙만으로 끝난 판단", "Settled by rules alone"),
          now,
          sim
            ? [
                [tUi("자동 차단으로 표시한 예시", "Shown as auto-blocked"), countOf(checked)],
                [tUi("전체 예시", "All examples"), countOf(totalTier)]
              ]
            : [
                [tUi("관찰 전용으로 평가", "Checked in observe-only mode"), countOf(checked)],
                [tUi("실제 적용 상태로 평가", "Checked in enforced mode"), countOf(applied)],
                [tUi("규칙만으로 끝난 비율", "Settled by rules alone"), totalTier > 0 ? ((st.tierCounts.T0 / totalTier) * 100).toFixed(1) + "%" : ""],
                [tUi("실행 방식", "Mode"), enforced ? tUi("실제 적용", "Enforced") : tUi("관찰 전용", "Observe only")]
              ],
          sim
            ? tUi("시뮬레이션 예시 " + countOf(totalTier) + " 중 " + countOf(checked) + "을 규칙이 자동 차단한 것으로 보여 줍니다.", "The simulation shows " + countOf(checked) + " of " + countOf(totalTier) + " examples as blocked by rules.") + simNote
            : enforced
              ? tUi("규칙으로 " + countOf(checked + applied) + "을 평가했습니다. 지금은 규칙을 실제로 적용합니다. 이 중 몇 건을 차단했는지는 따로 집계하지 않습니다.", "Rules checked " + countOf(checked + applied) + " signals. Rules are enforced now. How many of them were blocked is not counted.")
              : tUi("규칙으로 " + countOf(checked + applied) + "을 평가했습니다. 지금은 관찰 전용이라 차단하거나 리소스를 바꾸지 않습니다.", "Rules checked " + countOf(checked + applied) + " signals. The mode is observe only, so nothing is blocked and no resource changes."),
          null,
          {
            id: "kpi:blocked",
            badges: [modeBadge],
            next: sim ? simNext : enforced
              ? tUi("최근 규칙 평가 기록에서 잘못 판정한 정상 요청이 있는지 확인하세요.", "Check the recent rule checks for valid requests that were judged wrongly.")
              : tUi("평가 결과가 맞는지 살펴본 뒤 규칙 화면에서 실제 적용 여부를 정하세요.", "Review the results, then decide in Rules whether to enforce them."),
            itemsTitle: tUi("최근 규칙 평가", "Recent rule checks"),
            items: ruleRows,
            emptyText: tUi("최근 규칙 평가 기록이 없습니다.", "No recent rule checks."),
            href: "/governance/rules",
            hrefLabel: tUi("운영 규칙", "Rules")
          }
        );
      } else if (kind === "highrisk") {
        var severe = events.filter(sim ? function (ev) { return ev.tier === "T1"; } : isSevere);
        var severeOpen = severe.filter(function (ev) { return ev.state !== "resolved"; });
        var openCount = Math.max(0, st.highRiskCount - st.highRiskResolvedCount);
        openDetailInspector(
          tUi("치명·높음 탐지", "Critical and high detections"),
          now,
          sim
            ? [[tUi("격리를 검토할 예시", "Examples for isolation review"), countOf(st.tierCounts.T1)]]
            : [
                [tUi("치명", "Critical"), countOf(st.criticalCount)],
                [tUi("높음", "High"), countOf(st.highRiskCount - st.criticalCount)],
                [tUi("가장 많은 리전", "Regions with the most"), regionsOf(severe, "highRiskCount")]
              ],
          sim
            ? tUi("시뮬레이션에서 격리를 검토할 예시 " + countOf(st.tierCounts.T1) + "입니다.", "The simulation has " + countOf(st.tierCounts.T1) + " examples for isolation review.") + simNote
            : tUi("치명 · 높음 등급 탐지가 " + countOf(st.highRiskCount) + " 있습니다. 이 중 " + countOf(openCount) + "이 아직 열려 있습니다.", "There are " + countOf(st.highRiskCount) + " critical or high detections, and " + countOf(openCount) + " are still open."),
          null,
          Object.assign({
            id: "kpi:highrisk",
            badges: [modeBadge],
            next: sim ? simNext : severeOpen.length
              ? tUi("치명 등급부터 원인과 영향을 확인하세요. 격리는 담당자가 승인해야 실행합니다.", "Start with the critical ones and check the cause and the impact. Isolation runs only after a person approves it.")
              : tUi("지금 할 일은 없습니다.", "Nothing to do now."),
            itemsTitle: sim ? tUi("치명·높음 탐지 목록", "Critical and high list") : tmListTitle("치명·높음 탐지 목록", "Critical and high list", Math.min(8, severeOpen.length), openCount),
            items: (sim ? severe : severeOpen.slice().sort(function (a, b) { return (b.severity === "critical") - (a.severity === "critical"); })).slice(0, 8).map(detectionRow),
            emptyText: tUi("치명·높음 탐지가 없습니다.", "No critical or high detections.")
          }, linkExposure())
        );
      } else if (kind === "approval") {
        var waiting = events.filter(function (ev) { return ev.tier === "T2"; });
        var waitCount = sim ? st.tierCounts.T2 : st.hilPendingCount;
        var toQueue = { href: "/operations/hil-queue", hrefLabel: tUi("승인 대기함", "Approval Queue") };
        openDetailInspector(
          tUi("담당자 승인 대기", "Waiting for approval"),
          now,
          sim
            ? [[tUi("승인을 기다리는 예시", "Examples waiting for approval"), countOf(waitCount)]]
            : [
                [tUi("승인을 기다리는 요청", "Requests waiting for approval"), waitCount === null ? tUi("미측정", "Not measured") : countOf(waitCount)],
                [tUi("담당자 검토로 분류한 탐지", "Detections marked for operator review"), countOf(waiting.length)]
              ],
          sim
            ? tUi("시뮬레이션에서 담당자 승인을 기다리는 예시 " + countOf(waitCount) + "입니다.", "The simulation has " + countOf(waitCount) + " examples waiting for approval.") + simNote
            : waitCount === null
              ? tUi("승인 대기 건수를 읽지 못했습니다.", "The number of waiting approvals could not be read.")
              : waitCount > 0
              ? tUi("승인이나 거절을 기다리는 요청이 " + countOf(waitCount) + " 있습니다. 승인하기 전에는 실행하지 않습니다.", countOf(waitCount) + (waitCount === 1 ? " request is" : " requests are") + " waiting for a decision. Nothing runs before the approval.")
              : tUi("지금 승인을 기다리는 요청은 없습니다.", "No request is waiting for approval now."),
          null,
          Object.assign({
            id: "kpi:approval",
            badges: [modeBadge],
            next: sim ? simNext : waitCount === null
              ? tUi("승인 대기함에서 직접 확인하세요.", "Check the approval queue directly.")
              : waitCount > 0
              ? tUi("승인 대기함에서 요청 내용을 확인하고 승인하거나 거절하세요.", "Read the requests in the approval queue, then approve or reject them.")
              : tUi("지금 할 일은 없습니다.", "Nothing to do now."),
            itemsTitle: sim ? tUi("승인을 기다리는 예시", "Examples waiting for approval") : tUi("담당자 검토로 분류한 최근 탐지 (승인 요청 아님)", "Recent detections marked for operator review (not approval requests)"),
            items: waiting.slice(0, 8).map(detectionRow),
            emptyText: tUi("담당자 검토로 분류한 탐지가 없습니다.", "No detection is marked for operator review.")
          }, toQueue)
        );
      }
    }

    function openEventDetail(ev) {
      st.selectedEventId = ev.id;
      syncFullUi();
      var told = tmExplain(ev);
      var kind = tmKind(ev.vector).id;
      var res = tmTarget(ev);
      var caller = (String(ev.observation || "").match(/caller=([^;\]]+)/i) || [])[1];
      var facts = [
        [kind === "massDelete" ? tUi("삭제된 리소스 중 하나", "One of the deleted resources") : tUi("대상 리소스", "Resource"), res.name],
        [tUi("리소스 종류", "Resource type"), kind === "code" ? tUi("코드 저장소", "Code repository") : res.type],
        [tUi("리소스 그룹", "Resource group"), res.group && res.group !== res.name ? res.group : ""],
        [tUi("구독", "Subscription"), window.FdaiParts ? window.FdaiParts.where.nameOf(res.raw) || window.FdaiParts.where.nameOf(ev.subscription) : ""],
        [tUi("리전", "Region"), tmHubName(ev.hubName)],
        [tUi("유형 (추정)", "Type (estimated)"), ev.category ? tmCategory(ev.category) : ""],
        [tUi("출발지", "Origin"), ev.srcIp ? (tUi(COUNTRY_KO_LABELS[ev.originCode] || ev.originCountry || "", ev.originCountry || "") + " " + ev.srcIp).trim() : ""],
        [tUi("작업한 계정", "Account"), caller && caller.indexOf("@") > 0 ? caller.trim() : ""],
        [tUi("필요한 조치", "Needed"), ev.state === "resolved" ? "" : tmActionLabel(ev)]
      ].concat(told.facts || []);
      openDetailInspector(
        tmVectorLabel(ev.vector, ev.observation),
        tmTimeWithZone(ev.at),
        facts,
        told.summary,
        { lon: ev.dstLon, lat: ev.dstLat },
        Object.assign({
          badges: [
            ev.synthetic ? { tone: "human", label: tUi("시뮬레이션 예시", "Simulation") } : ev.state === "resolved" ? { tone: "live", label: tUi("해결됨", "Resolved") } : null,
            ev.severity ? { tone: tmSeverityTone(ev.severity), label: tmSeverity(ev.severity) } : null
          ],
          id: "ev:" + ev.id,
          next: told.next,
          techRows: [
            [tUi("탐지 ID", "Detection ID"), ev.id],
            [tUi("원본 탐지 이름", "Recorded name"), ev.vector],
            [tUi("작업한 계정 ID", "Account ID"), caller && caller.indexOf("@") < 0 ? caller.trim() : ""],
            [tUi("규칙 ID", "Rule ID"), ev.ruleId !== ev.vector ? ev.ruleId : ""],
            ["MITRE ATT&CK", ev.mitre],
            [tUi("원본 관측 내용", "Recorded observation"), ev.observation],
            [tUi("리소스 경로", "Resource path"), ev.resourceRef || (res.raw !== res.name ? res.raw : "")],
            [tUi("구독", "Subscription"), ev.subscription !== ev.resource ? ev.subscription : ""],
            [tUi("수집 출처", "Source"), ev.sourceTable]
          ]
        }, kind === "code"
          ? { href: "/operations/code-security", hrefLabel: tUi("코드 보안", "Code Security") }
          : linkExposure())
      );
    }

    /* Selection-safe UI text helper: never replaces identical text or active selection ranges */
    function isUserSelectingText() {
      if (st.pointerDownInText) return true;
      var sel = window.getSelection ? window.getSelection() : null;
      if (!sel || sel.isCollapsed || !sel.rangeCount) return false;
      var anchor = sel.anchorNode;
      return Boolean(anchor && rootEl.contains(anchor));
    }

    function setText(sel, val) {
      var str = String(val == null ? "" : val);
      rootEl.querySelectorAll(sel).forEach(function (el) {
        if (el.textContent !== str) el.textContent = str;
      });
    }

    function openHubInspector(h) {
      var events = (st.simulationOn ? st.recentFeed : st.liveEvents).filter(function (ev) { return ev.hubCode === h.code; });
      var found = Math.max(events.length, st.simulationOn ? 0 : Number(h.findingCount || 0));
      var open = events.filter(function (ev) { return ev.state !== "resolved"; });
      /* Findings are open and sent worst first, so a detection that is not listed still needs a check. */
      var openCount = found - (events.length - open.length);
      var severeCount = Math.max(events.filter(isSevere).length, st.countRegionsFromEvents ? 0 : Number(h.highRiskCount || 0));
      var name = tmHubName(h.name);
      var subs = String(h.sub || "").split(/\s*,\s*/).filter(function (s) { return s && s !== "all"; });
      var counted = typeof h.resourceCount === "number";
      openDetailInspector(
        name,
        h.provider && h.provider !== "Global" ? h.provider : "",
        [
          [tUi("살펴보는 리소스", "Resources watched"), counted ? h.resourceCount.toLocaleString("en-US") + tUi("개", "") : h.resources.length + tUi("개 (예시)", " (example)")],
          [tUi("보안 탐지", "Detections"), countOf(found)],
          [tUi("치명 · 높음", "Critical and high"), st.simulationOn ? "" : countOf(severeCount)],
          [tUi("구독", "Subscriptions"), subs.length ? subs.length + tUi("개", "") : ""]
        ],
        st.simulationOn
          ? tUi("시뮬레이션에서 이 리전으로 들어온 예시 공격은 최근 " + countOf(found) + "입니다. 실제 탐지가 아닙니다.", "The simulation sent " + countOf(found) + " recent example attacks to this region. These are not real detections.")
          : found > 0
            ? tUi("이 리전에서 보안 탐지 " + countOf(found) + "이 기록됐고, " + countOf(openCount) + "을 확인해야 합니다.", countOf(found) + " security detections are recorded in this region, and " + countOf(openCount) + " need a check.")
            : tUi("이 리전에서 나온 보안 탐지가 없습니다.", "There are no security detections in this region."),
        { lon: h.lon, lat: h.lat },
        Object.assign({
          id: "hub:" + h.code,
          badges: [found > 0 ? { tone: "sec", label: tUi("탐지 있음", "Detections found") } : { tone: "live", label: tUi("탐지 없음", "No detections") }],
          next: st.simulationOn
            ? tUi("실제 탐지를 보려면 시뮬레이션을 끄세요.", "Turn off the simulation to see real detections.")
            : openCount > 0 && !events.length ? tUi("취약점 · 노출 위험 화면에서 확인하세요.", "Check them on the Vulnerabilities and Exposure screen.")
            : openCount > 0 ? tUi("아래 탐지부터 확인하세요.", "Start with the detections below.") : tUi("지금 할 일은 없습니다.", "Nothing to do now."),
          itemsTitle: !events.length ? tUi("이 리전의 탐지", "Detections in this region") : tmListTitle("이 리전의 탐지", "Detections in this region", Math.min(8, (open.length ? open : events).length), open.length ? openCount : found),
          items: (open.length ? open : events).slice(0, 8).map(detectionRow),
          /* The map lists only the most severe detections of all regions, so a region can have some and list none. */
          emptyText: found > 0
            ? tUi("더 심각한 다른 리전의 탐지가 먼저 표시돼 이 목록에는 없습니다.", "More severe detections of other regions come first, so none are listed here.")
            : tUi("이 리전에서 나온 탐지가 없습니다.", "No detections in this region."),
          techRows: [[tUi("리전 코드", "Region code"), h.code]].concat(subs.map(function (s) { return [tUi("구독", "Subscription"), s]; }))
        }, linkExposure())
      );
    }

    function drawSpark(sel, vals, colorVar) {
      var svg = rootEl.querySelector(sel);
      if (!svg || !vals || vals.length < 2) return;
      var min = Math.min.apply(null, vals);
      var max = Math.max.apply(null, vals);
      var span = Math.max(max - min, 0.01);
      var pts = vals.map(function (v, i) {
        var x = 4 + (i / (vals.length - 1)) * 172;
        var y = 24 - ((v - min) / span) * 18;
        return x.toFixed(1) + "," + y.toFixed(1);
      });
      svg.innerHTML = '<path d="M' + pts[0] + ' L' + pts.join(" L") + ' L176,27 L4,27 Z" fill="var(' + escHtml(colorVar) + ')" fill-opacity="0.14"/><polyline fill="none" stroke="var(' + escHtml(colorVar) + ')" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" points="' + pts.join(" ") + '"/>';
    }

    function syncOverlayState() {
      var overlay = rootEl.querySelector("[data-tm-live-overlay]");
      if (!overlay) return;
      if (st.simulationOn) {
        overlay.hidden = true;
        return;
      }
      if (!st.liveMeasured) {
        overlay.hidden = false;
        setText("[data-tm-overlay-title]", st.answered ? tUi("보안 탐지를 읽지 못했습니다", "Security detections could not be read") : tUi("불러오는 중", "Loading"));
        setText("[data-tm-overlay-desc]", st.liveStatusNote || tUi(
          st.answered ? "새로고침을 눌러 다시 시도하세요. 탐지가 0건이라는 뜻이 아닙니다." : "보안 탐지를 읽고 있습니다.",
          st.answered ? "Press Refresh to try again. It does not mean that there are no detections." : "Reading the security detections."
        ));
      } else if (st.liveEvents.length === 0) {
        overlay.hidden = false;
        setText("[data-tm-overlay-title]", tUi("기록된 보안 탐지가 없습니다", "No security detections are recorded"));
        setText("[data-tm-overlay-desc]", tUi(
          "수집하지 않는 로그에서 생긴 일은 여기에 나오지 않습니다. 위에서 수집 중인 로그를 확인하세요.",
          "Events in logs that are not collected do not appear here. Check above which logs are collected."
        ));
      } else {
        overlay.hidden = true;
      }
    }

    function syncFullUi() {
      var activeArcCount = st.activeArcs.filter(function (e) { return e.telemetryKind !== "exposure_surface"; }).length;
      var activeExpCount = st.simulationOn ? 0 : st.liveExposureCount;
      var pillLabel = st.simulationOn || activeArcCount > 0
        ? tUi("밖에서 들어온 공격 " + countOf(activeArcCount), "Attacks from outside: " + activeArcCount)
        : !st.liveMeasured ? (st.answered ? tUi("미측정", "Not measured") : tUi("불러오는 중", "Loading"))
        : tUi("탐지 " + countOf(activeExpCount), "Detections: " + countOf(activeExpCount));
      setText("[data-tm-active-pill]", pillLabel);
      setText("[data-tm-proj-badge]", (st.projMode === "flat" ? tUi("평면", "Flat") : tUi("지구본", "Globe")) + " " + st.zoom.toFixed(1) + tUi("배", "x"));
      var clockText = tmTimeWithZone(new Date());
      setText("[data-tm-clock]", clockText);
      setText("[data-tm-fps]", st.engine + " · " + st.fps + " FPS" + (st.simulationOn ? " · " + st.evPerSec.toFixed(1) + " ev/s" : ""));

      var enabledCats = Object.keys(st.filters).filter(function (k) { return st.filters[k]; }).length;
      var dispHubs = getDisplayHubs();
      var dispOrigins = getDisplayOriginNodes().filter(function (o) { return !o.isRef; });
      var filterTxt = tUi("유형 " + enabledCats + "개 · 리전 " + dispHubs.length + "곳", enabledCats + " types · " + dispHubs.length + " regions")
        + (dispOrigins.length ? tUi(" · 들어온 나라 " + dispOrigins.length + "곳", " · " + dispOrigins.length + " origin countries") : "");
      setText("[data-tm-filter-summary]", filterTxt);

      ["exploit", "malware", "phishing", "ddos"].forEach(function (ck) {
        setText('[data-tm-cat-count="' + ck + '"]', String(st.catCounts[ck] || 0));
      });

      var hubFoot = rootEl.querySelector("[data-tm-hubs-footer]");
      if (hubFoot && dispHubs.length > 0) {
      /* Regions are counted from the newest records only, so their sum can be smaller than the total. */
      var inRegions = dispHubs.reduce(function (n, h) { return n + Number(h.findingCount || 0); }, 0);
      var regionShare = !st.simulationOn && inRegions > 0 && inRegions < st.totalAttacks
        ? tUi(" · 전체 " + countOf(st.totalAttacks) + " 중 최근 " + countOf(inRegions) + "을 리전별로 셈", " · the newest " + countOf(inRegions) + " of " + countOf(st.totalAttacks) + " are counted by region")
        : "";
        setText("[data-tm-hubs-count]", tUi(dispHubs.length + "곳", dispHubs.length + (dispHubs.length === 1 ? " region" : " regions")) + regionShare);
        var hubsSig = dispHubs.map(function (h) { return (h.provider || "") + ":" + h.code + ":" + (h.findingCount || 0) + ":" + (h.resourceCount || 0); }).join("|");
        if (hubsSig !== st.lastHubsSig) {
          st.lastHubsSig = hubsSig;
          hubFoot.innerHTML = dispHubs.map(function (h) {
            var prov = h.provider || "Global";
            var fCnt = Number(h.findingCount || 0);
            var statCls = fCnt > 0 ? "tm-hub-stat has-findings" : "tm-hub-stat";
            var statTxt = fCnt > 0 ? tUi("탐지 " + countOf(fCnt), fCnt.toLocaleString("en-US") + " found") : tUi("탐지 없음", "None found");
            return '<div class="tm-hub-chip" role="button" tabindex="0" data-tm-hub-code="' + escHtml(h.code) + '" data-no-float-open="true">' +
              '<span class="tm-hub-prov">' + escHtml(prov) + '</span>' +
              '<span class="tm-hub-name">' + escHtml(tmHubName(h.name)) + '</span>' +
              '<span class="tm-hub-code">' + escHtml(h.code) + '</span>' +
              '<span class="' + statCls + '"><span class="tm-hub-stat-dot" aria-hidden="true"></span>' + escHtml(statTxt) + '</span>' +
              '</div>';
          }).join("");
        }
      }

      if (st.specimen) return;

      syncOverlayState();

      var isLiveUnmeasured = !st.simulationOn && !st.liveMeasured;
      rootEl.querySelectorAll("[data-tm-kpi-btn]").forEach(function (btn) { btn.disabled = isLiveUnmeasured && !st.answered; });
      var totalTier = st.tierCounts.T0 + st.tierCounts.T1 + st.tierCounts.T2;

      if (isLiveUnmeasured) {
        var unread = st.answered ? tUi("미측정", "Not measured") : tUi("불러오는 중", "Loading");
        ["total", "blocked", "highrisk", "approval"].forEach(function (k) { setText("[data-tm-kpi-" + k + "]", unread); });
        ["rate", "hr-foot", "t0-foot"].forEach(function (k) { setText("[data-tm-kpi-" + k + "]", ""); });
        setText("[data-tm-cov-summary]", unread);
        var sp0 = rootEl.querySelector("[data-tm-spark-total]");
        if (sp0) sp0.innerHTML = '<line x1="4" y1="22" x2="176" y2="22" stroke="var(--cs-hairline)" stroke-width="1.5" stroke-dasharray="3 3"/>';
      } else {
        var openAll = Math.max(0, st.totalAttacks - (st.resolvedCount || 0));
        var openSevere = Math.max(0, st.highRiskCount - (st.highRiskResolvedCount || 0));
        setText("[data-tm-kpi-total]", countOf(openAll));
        setText("[data-tm-kpi-rate]", tUi("밖에서 들어온 공격 " + countOf(st.liveTrajectoryCount), "Attacks from outside: " + countOf(st.liveTrajectoryCount)));
        setText("[data-tm-kpi-hr-foot]", tUi("해결된 " + countOf(st.highRiskResolvedCount || 0) + "은 뺐습니다.", countOf(st.highRiskResolvedCount || 0) + " resolved are not counted."));
        var hasEvents = totalTier > 0;
        var t0Pct = hasEvents ? (st.tierCounts.T0 / totalTier) * 100 : 0;
        var t1Pct = hasEvents ? (st.tierCounts.T1 / totalTier) * 100 : 0;
        var t2Pct = hasEvents ? (st.tierCounts.T2 / totalTier) * 100 : 0;
        setText("[data-tm-kpi-blocked]", hasEvents ? (t0Pct.toFixed(1) + "%") : tUi("미측정", "Not measured"));
        if (!(st.surfaceCoverage || []).length) setText("[data-tm-cov-summary]", tUi("미측정", "Not measured"));
        setText("[data-tm-kpi-highrisk]", countOf(openSevere));
        setText("[data-tm-kpi-approval]", st.simulationOn
          ? countOf(st.tierCounts.T2)
          : st.hilPendingCount === null ? tUi("미측정", "Not measured") : countOf(st.hilPendingCount));
        setText("[data-tm-kpi-t0-foot]", hasEvents
          ? tUi("전체 판단 " + countOf(totalTier) + " 중 " + countOf(st.tierCounts.T0), countOf(st.tierCounts.T0) + " of " + countOf(totalTier) + " decisions")
          : tUi("기록된 판단이 없습니다.", "No decisions are recorded."));

        var covHost = rootEl.querySelector("[data-tm-cov-pills]");
        if (covHost && Array.isArray(st.surfaceCoverage) && st.surfaceCoverage.length) {
          var obsCnt = st.surfaceCoverage.filter(function (c) { return c.status === "observed"; }).length;
          setText("[data-tm-cov-summary]", tUi(st.surfaceCoverage.length + "가지 중 " + obsCnt + "가지를 받고 있습니다.", obsCnt + " of " + st.surfaceCoverage.length + " kinds arrive."));
          var covSig = st.surfaceCoverage.map(function (c) { return c.id + ":" + c.status + ":" + c.signal_count; }).join("|");
          if (covSig !== st.lastCovSig) {
            st.lastCovSig = covSig;
            covHost.innerHTML = st.surfaceCoverage.map(function (c) {
              var obs = c.status === "observed";
              var lbl = tmChannel(c);
              var cntTxt = obs ? countOf(c.signal_count) : tUi("미수집", "Not collected");
              return '<button type="button" class="tm-cov-pill ' + (obs ? "is-observed" : "is-blind") + '" data-tm-cov-id="' + escHtml(c.id) + '" data-no-float-open="true">' +
                '<span class="tm-cov-dot" aria-hidden="true"></span><span>' + escHtml(lbl) + '</span><span class="tm-cov-pill-cnt">' + escHtml(cntTxt) + "</span></button>";
            }).join("");
          }
        }

        var b0 = rootEl.querySelector("[data-tm-tier-b0]");
        var b1 = rootEl.querySelector("[data-tm-tier-b1]");
        var b2 = rootEl.querySelector("[data-tm-tier-b2]");
        if (b0) b0.style.width = t0Pct.toFixed(1) + "%";
        if (b1) b1.style.width = t1Pct.toFixed(1) + "%";
        if (b2) b2.style.width = t2Pct.toFixed(1) + "%";
        setText("[data-tm-tier-p0]", hasEvents ? (t0Pct.toFixed(1) + "%") : "-");
        setText("[data-tm-tier-p1]", hasEvents ? (t1Pct.toFixed(1) + "%") : "-");
        setText("[data-tm-tier-p2]", hasEvents ? (t2Pct.toFixed(1) + "%") : "-");
        if (st.simulationOn) {
          st.lastSparkLive = false;
          drawSpark("[data-tm-spark-total]", st.sparkTotal, "--sig-sec");
        } else if (!st.lastSparkLive) {
          st.lastSparkLive = true;
          var spLive = rootEl.querySelector("[data-tm-spark-total]");
          if (spLive) spLive.innerHTML = '<line x1="4" y1="22" x2="176" y2="22" stroke="var(--sig-live)" stroke-width="1.6" stroke-opacity="0.55"/>';
        }
      }

      /* Live Feed Table (signature-gated + hover-frozen so rows never unmount mid-click) */
      var feedBody = rootEl.querySelector("[data-tm-feed-body]");
      if (feedBody && !st.feedHovering) {
        var visible = st.recentFeed.filter(function (ev) {
          return st.filters[ev.cat];
        });
        setText("[data-tm-feed-count]", isLiveUnmeasured ? "" : tUi("최근 " + countOf(visible.length), "Latest " + visible.length));
        var feedSig = (isLiveUnmeasured ? "U" + Boolean(st.answered) : "M") + "|" + (st.selectedEventId || "") + "|" + visible.map(function (ev) { return ev.id; }).join(",");
        if (feedSig !== st.lastFeedSig) {
          st.lastFeedSig = feedSig;
          if (!visible.length) {
            feedBody.innerHTML = '<tr><td colspan="3" style="text-align:center;color:var(--cs-text-soft);padding:18px 10px">' +
              escHtml(isLiveUnmeasured
                ? (st.answered ? tUi("보안 탐지를 읽지 못했습니다.", "Security detections could not be read.") : tUi("불러오는 중입니다.", "Loading."))
                : tUi("고른 유형의 최근 탐지가 없습니다.", "No recent detections of the chosen types.")) +
              "</td></tr>";
          } else {
            feedBody.innerHTML = visible.map(function (ev) {
              var cls = ev.id === st.selectedEventId ? " class=\"is-selected\"" : "";
              var targetName = tmTarget(ev).name;
              var vectorName = tmVectorLabel(ev.vector, ev.observation);
              var routeText = ev.telemetryKind === "live_trajectory" && ev.originCode
                ? (tUi(COUNTRY_KO_LABELS[ev.originCode] || ev.originCode, ev.originCountry || ev.originCode) + tUi("에서 ", " to ") + targetName)
                : (targetName + " · " + tmHubName(ev.hubName));
              return "<tr data-tm-ev-id=\"" + escHtml(ev.id) + "\" data-no-float-open=\"true\" tabindex=\"0\"" + cls + ">" +
                "<td class=\"ops-mono\" style=\"white-space:nowrap;color:var(--cs-text-soft)\">" + escHtml(ev.ts) + "</td>" +
                "<td><span class=\"tm-feed-target\" title=\"" + escHtml(vectorName) + "\">" + escHtml(vectorName) + "</span><span class=\"tm-feed-sub\" title=\"" + escHtml(routeText) + "\">" + escHtml(routeText) + "</span></td>" +
                "<td style=\"white-space:nowrap\">" + tmStateBadge(ev) + "</td>" +
                "</tr>";
            }).join("");
          }
        }
      }

      /* Rankings (signature-gated) */
      var rankHost = rootEl.querySelector("[data-tm-rank-list]");
      if (rankHost) {
        var entries = [];
        var barColor = "var(--sig-sec)";
        if (st.rankTab === "origins") {
          entries = Array.from(st.originCounts.entries()).sort(function (a, b) { return b[1] - a[1]; }).slice(0, 5).map(function (kv, idx) {
            var node = ORIGIN_NODES.find(function (n) { return n.code === kv[0]; });
            return { badge: node ? kv[0] : "0" + (idx + 1), label: node ? tUi(COUNTRY_KO_LABELS[kv[0]] || node.country, node.country) : tmSourceName(kv[0]), val: kv[1] };
          });
        } else if (st.rankTab === "targets") {
          barColor = "var(--sig-live)";
          entries = Array.from(st.targetCounts.entries()).sort(function (a, b) { return b[1] - a[1]; }).slice(0, 5).map(function (kv) {
            var hub = dispHubs.find(function (h) { return h.name === kv[0]; }) || (st.specimen ? AZURE_HUBS.find(function (h) { return h.name === kv[0]; }) : null);
            return { badge: hub ? hub.code : "AZ", label: tmHubName(kv[0]), val: kv[1] };
          });
        } else {
          barColor = "var(--sig-sre)";
          /* Two stored names can mean the same detection. */
          var byLabel = new Map();
          // fdai-ignore: fdai-ql/hot-causal-zero-shot-proto-pollution reason=byLabel is a Map, so no name reaches a prototype
          st.vectorCounts.forEach(function (n, name) { var l = tmVectorLabel(name, st.vectorSaid.get(name)); byLabel.set(l, (byLabel.get(l) || 0) + n); });
          entries = Array.from(byLabel.entries()).sort(function (a, b) { return b[1] - a[1]; }).slice(0, 5).map(function (kv, idx) {
            return { badge: "0" + (idx + 1), label: kv[0], val: kv[1] };
          });
        }
        var rankSig = st.rankTab + "|" + (isLiveUnmeasured ? Boolean(st.answered) : "M") + "|" + entries.map(function (e) { return e.label + ":" + e.val; }).join(",");
        if (rankSig !== st.lastRankSig) {
          st.lastRankSig = rankSig;
          if (!entries.length) {
            rankHost.innerHTML = '<div class="ops-muted">' + escHtml(isLiveUnmeasured ? (st.answered ? tUi("미측정", "Not measured") : tUi("불러오는 중", "Loading")) : tUi("집계한 탐지가 없습니다.", "No detections are counted.")) + "</div>";
          } else {
            var maxVal = Math.max.apply(null, entries.map(function (e) { return e.val; }).concat([1]));
            rankHost.innerHTML = entries.map(function (e) {
              var pct = Math.round((e.val / maxVal) * 100);
              return '<div class="tm-rank-row"><span class="tm-rank-name"><span class="tm-rank-code">' + escHtml(e.badge) + "</span><span>" + escHtml(e.label) + '</span></span><span class="tm-rank-val">' + countOf(e.val) + '</span><div class="tm-bar-track"><div class="tm-bar-fill" style="width:' + pct + "%;background:" + barColor + '"></div></div></div>';
            }).join("");
          }
        }
      }

      /* Audit Table (signature-gated + hover-frozen) */
      var auditBody = rootEl.querySelector("[data-tm-audit-body]");
      if (auditBody && !st.feedHovering) {
        setText("[data-tm-audit-count]", isLiveUnmeasured ? "" : tUi("최근 " + countOf(st.auditHistory.length), "Latest " + st.auditHistory.length));
        var auditSig = st.auditHistory.map(function (ev) { return ev.id; }).join(",");
        if (auditSig !== st.lastAuditSig) {
          st.lastAuditSig = auditSig;
          if (!st.auditHistory.length) {
            auditBody.innerHTML = '<tr><td colspan="7" style="text-align:center;color:var(--cs-text-soft);padding:14px">' +
              escHtml(isLiveUnmeasured ? tUi("보안 탐지를 읽지 못했습니다.", "Security detections could not be read.") : tUi("최근 탐지가 없습니다.", "No recent detections.")) + "</td></tr>";
          } else {
            auditBody.innerHTML = st.auditHistory.map(function (ev) {
              var srcLabel = ev.srcIp ? (ev.originCode ? (ev.srcIp + " (" + ev.originCode + ")") : ev.srcIp) : tUi("기록 없음", "No record");
              return "<tr data-tm-ev-id=\"" + escHtml(ev.id) + "\" data-no-float-open=\"true\" tabindex=\"0\">" +
                "<td class=\"ops-mono\">" + escHtml(ev.ts) + "</td>" +
                "<td>" + escHtml(tmCategory(ev.category) || tUi("기타", "Other")) + "</td>" +
                "<td><strong>" + escHtml(tmVectorLabel(ev.vector, ev.observation)) + "</strong></td>" +
                "<td class=\"ops-mono\">" + escHtml(srcLabel) + "</td>" +
                "<td><strong>" + escHtml(tmTarget(ev).name) + "</strong><span class=\"tm-feed-sub\" title=\"" + escHtml(ev.subscription || "") + "\">" + escHtml(((window.fdaiV1Humanize && typeof window.fdaiV1Humanize.shortSubscription === "function") ? window.fdaiV1Humanize.shortSubscription(ev.subscription) : ev.subscription) + " · " + tmHubName(ev.hubName)) + "</span></td>" +
                "<td>" + escHtml(ev.agent || tUi("기록 없음", "No record")) + "</td>" +
                "<td>" + tmStateBadge(ev) + "</td>" +
                "</tr>";
            }).join("");
          }
        }
      }
    }

    /* Live Hydration from dedicated GET /api/v1/operations/threat-map */
    function mapBackendEvent(item, idx) {
      var cat = CAT_TONE[item.category] ? item.category : "exploit";
      var tsRaw = String(item.detected_at || "");
      var hasTrajectory = item.telemetry_kind === "live_trajectory" && typeof item.origin_lon === "number" && typeof item.origin_lat === "number";
      return {
        id: String(item.id || ("LIVE-" + String(idx + 1).padStart(4, "0"))),
        ts: tmTime(tsRaw),
        at: tsRaw,
        /* The recorded attack type; other alert classes only borrow a color on the map. */
        category: CAT_TONE[item.category] ? item.category : "",
        severity: String(item.severity || "").toLowerCase(),
        state: String(item.state || "").toLowerCase(),
        ruleId: String(item.rule_id || ""),
        resourceRef: String(item.resource_ref || ""),
        duration: 2400,
        cat: cat,
        tone: String(item.state || "").toLowerCase() === "resolved" ? "live" : CAT_TONE[cat],
        vector: String(item.vector || item.rule_id || "Security Finding"),
        mitre: String(item.mitre || ""),
        observation: String(item.observation || ""),
        sourceTable: String(item.source_table || "ontology_finding"),
        agent: String(item.agent || ""),
        tier: String(item.tier || ""),
        telemetryKind: hasTrajectory ? "live_trajectory" : "exposure_surface",
        originCode: item.origin_code || null,
        originCountry: item.origin_country || null,
        originNetworkClass: item.origin_network_class || null,
        geoPrecision: item.geo_precision || null,
        srcLon: hasTrajectory ? item.origin_lon : null,
        srcLat: hasTrajectory ? item.origin_lat : null,
        srcIp: item.origin_ip || null,
        hubCode: String(item.hub_code || "GLB"),
        hubName: String(item.hub_name || "Global / Control Plane"),
        hubProvider: String(item.hub_provider || ""),
        subscription: String(item.subscription || "subscription"),
        resource: String(item.resource || "azure-resource"),
        dstLon: typeof item.dst_lon === "number" ? item.dst_lon : 0.0,
        dstLat: typeof item.dst_lat === "number" ? item.dst_lat : 22.0,
        peakAlt: 0.48,
        synthetic: false,
        weight: 1
      };
    }

    /* Several parts of the page ask for the same list when the screen opens. One answer serves them all. */
    var lastAsk = { qs: null, at: 0 };

    function hydrateLiveData(force) {
      if (st.specimen || st.simulationOn) return;
      var qs = (st.subFilter && st.subFilter !== "all")
        ? ("?subscription=" + encodeURIComponent(st.subFilter))
        : "";
      var askedAt = Date.now();
      if (force !== true && lastAsk.qs === qs && askedAt - lastAsk.at < 3000) return;
      lastAsk = { qs: qs, at: askedAt };
      fetch("/api/v1/operations/threat-map" + qs, { headers: { Accept: "application/json" } })
        .then(function (r) { return r.ok ? r.json() : null; })
        .catch(function () { return null; })
        .then(function (resp) {
          if (!resp) lastAsk.at = 0;
          if (st.simulationOn) return;
          var body = (resp && resp.data && typeof resp.data === "object") ? resp.data : resp;
          st.answered = true;
          var measured = Boolean(resp && resp.measurement_status === "measured") || Boolean(body && body.measurement_status === "measured");
          st.liveMeasured = measured;
          if (!measured || !body) {
            st.liveStatusNote = (resp && resp.reason) ? String(resp.reason) : "";
            st.observedHubs = [];
            st.liveEvents = [];
            resetCounters();
            st.lastCovSig = "";
            syncFullUi();
            return;
          }

          var rawHubs = Array.isArray(body.observed_hubs) ? body.observed_hubs : [];
          st.observedHubs = rawHubs.map(function (h) {
            return {
              id: String(h.region || h.code || "global"),
              code: String(h.code || "GLB"),
              provider: String(h.provider || "Global"),
              countryCode: String(h.country_code || "GLB"),
              name: String(h.name || h.region || "Cloud Region"),
              sub: Array.isArray(h.subscriptions) && h.subscriptions.length ? h.subscriptions.join(", ") : "all",
              lon: typeof h.lon === "number" ? h.lon : 0,
              lat: typeof h.lat === "number" ? h.lat : 22,
              resourceCount: Number(h.resource_count || 0),
              findingCount: Number(h.finding_count || 0),
              highRiskCount: Number(h.high_risk_count || 0),
              resources: Array.isArray(h.resources) && h.resources.length ? h.resources : [String(h.resource_count || 0) + " resources"]
            };
          });
          st.observedOrigins = Array.isArray(body.observed_origins) ? body.observed_origins : [];

          var rawEvents = Array.isArray(body.events) ? body.events : [];
          st.liveEvents = rawEvents.map(mapBackendEvent);
          resetCounters();

          var sum = body.summary || {};
          st.totalAttacks = Number(sum.total_detections != null ? sum.total_detections : st.liveEvents.length);
          st.liveTrajectoryCount = Number(sum.live_trajectories || 0);
          st.liveExposureCount = Number(sum.exposure_surface != null ? sum.exposure_surface : st.liveEvents.length);
          st.highRiskCount = Number(sum.high_risk_count || 0);
          st.resolvedCount = Number(sum.resolved_count || 0);
          st.criticalCount = Number(sum.critical_count || 0);
          st.highRiskResolvedCount = Number(sum.high_risk_resolved_count || 0);
          st.hilPendingCount = typeof sum.hil_pending_count === "number" ? sum.hil_pending_count : null;
          if (sum.tier_counts) {
            st.tierCounts.T0 = Number(sum.tier_counts.T0 || 0);
            st.tierCounts.T1 = Number(sum.tier_counts.T1 || 0);
            st.tierCounts.T2 = Number(sum.tier_counts.T2 || 0);
          }
          if (sum.category_counts) {
            st.catCounts.exploit = Number(sum.category_counts.exploit || 0);
            st.catCounts.malware = Number(sum.category_counts.malware || 0);
            st.catCounts.phishing = Number(sum.category_counts.phishing || 0);
            st.catCounts.ddos = Number(sum.category_counts.ddos || 0);
          }
          /* The per-region counts skip code security. When the full list is here, count from it so that the
             chip, the ranking and the opened region agree. */
          st.countRegionsFromEvents = st.liveEvents.length > 0 && st.liveEvents.length === st.totalAttacks;
          if (st.countRegionsFromEvents) {
            st.observedHubs.forEach(function (h) {
              h.findingCount = st.liveEvents.filter(function (ev) { return ev.hubCode === h.code; }).length;
            });
          }
          st.tierMode = String(sum.tier_mode || "shadow_evaluation");
          st.tierBreakdown = sum.tier_breakdown || null;
          st.surfaceCoverage = Array.isArray(body.surface_coverage) ? body.surface_coverage : [];
          st.geoipEngine = body.geoip_engine || null;
          st.ruleCatalogSummary = body.threat_signature_catalog || null;
          st.auditRecords = Array.isArray(body.audit_history) ? body.audit_history : [];

          var rankings = body.rankings || {};
          (rankings.origins || []).forEach(function (x) { st.originCounts.set(String(x.label), Number(x.count || 0)); });
          if (st.countRegionsFromEvents) {
            st.observedHubs.forEach(function (h) { if (h.findingCount > 0) st.targetCounts.set(h.name, h.findingCount); });
          } else {
            (rankings.targets || []).forEach(function (x) { st.targetCounts.set(String(x.label), Number(x.count || 0)); });
          }
          (rankings.vectors || []).forEach(function (x) { st.vectorCounts.set(String(x.label), Number(x.count || 0)); });

          var now = performance.now();
          st.liveEvents.forEach(cacheEvent);
          st.recentFeed = st.liveEvents.slice(0, 18);
          st.auditHistory = st.liveEvents.slice(0, 12);
          st.liveEvents.forEach(function (ev, i) {
            if (ev.telemetryKind === "live_trajectory") {
              st.activeArcs.push(Object.assign({}, ev, { createdAt: now - i * 180, impacted: false }));
            }
          });
          syncFullUi();
          if (window.FdaiParts) window.FdaiParts.drawer.onLink("threat-map", openLinkedItem);
        });
    }

    /* Opens the item that the address names. */
    function openLinkedItem(id) {
      if (!st.liveMeasured) return false;
      var at = String(id).indexOf(":");
      var kind = String(id).slice(0, at);
      var key = String(id).slice(at + 1);
      st.linkedItem = String(id);
      if (kind === "kpi") openKpiSidebar(key);
      else if (kind === "ev") { var ev = st.eventCache.get(key) || st.liveEvents.find(function (e) { return e.id === key; }); if (ev) openEventDetail(ev); }
      else if (kind === "hub") { var hub = getDisplayHubs().find(function (x) { return x.code === key; }); if (hub) openHubInspector(hub); }
      else if (kind === "log") { var pill = Array.from(rootEl.querySelectorAll("button[data-tm-cov-id]")).find(function (b) { return b.getAttribute("data-tm-cov-id") === key; }); if (pill) pill.click(); }
      else if (id === "rules") { var rb = rootEl.querySelector("[data-tm-rules-btn]"); if (rb) rb.click(); }
      st.linkedItem = "";
      return true;
    }

    function renderFrame(now, palette) {
      if (renderer) {
        var gl = renderer.gl;
        var progs = renderer.programs;
        var bufs = renderer.buffers;
        gl.clearColor(palette.bg[0], palette.bg[1], palette.bg[2], 1.0);
        gl.clear(gl.COLOR_BUFFER_BIT);
        var aspect = st.stageW / Math.max(st.stageH, 1);

        // 1. Graticule
        gl.useProgram(progs.grid);
        gl.uniform1f(gl.getUniformLocation(progs.grid, "uMorph"), st.morph);
        gl.uniform1f(gl.getUniformLocation(progs.grid, "uZoom"), st.zoom);
        gl.uniform2f(gl.getUniformLocation(progs.grid, "uPan"), st.panX, st.panY);
        gl.uniform2f(gl.getUniformLocation(progs.grid, "uRot"), st.rotLon, st.rotLat);
        gl.uniform1f(gl.getUniformLocation(progs.grid, "uAspect"), aspect);
        gl.uniform4fv(gl.getUniformLocation(progs.grid, "uColor"), palette.grid);
        gl.bindBuffer(gl.ARRAY_BUFFER, bufs.grid);
        var gLoc = gl.getAttribLocation(progs.grid, "aLonLat");
        gl.enableVertexAttribArray(gLoc);
        gl.vertexAttribPointer(gLoc, 2, gl.FLOAT, false, 0, 0);
        gl.drawArrays(gl.LINES, 0, GRATICULE_VERTS.length / 2);

        // 2. Continent Dots
        gl.useProgram(progs.dots);
        gl.uniform1f(gl.getUniformLocation(progs.dots, "uMorph"), st.morph);
        gl.uniform1f(gl.getUniformLocation(progs.dots, "uZoom"), st.zoom);
        gl.uniform2f(gl.getUniformLocation(progs.dots, "uPan"), st.panX, st.panY);
        gl.uniform2f(gl.getUniformLocation(progs.dots, "uRot"), st.rotLon, st.rotLat);
        gl.uniform1f(gl.getUniformLocation(progs.dots, "uAspect"), aspect);
        gl.uniform1f(gl.getUniformLocation(progs.dots, "uDpr"), st.dpr);
        gl.uniform4fv(gl.getUniformLocation(progs.dots, "uInnerColor"), palette.landInner);
        gl.uniform4fv(gl.getUniformLocation(progs.dots, "uCoastColor"), palette.landCoast);
        gl.bindBuffer(gl.ARRAY_BUFFER, bufs.dots);
        var dLoc = gl.getAttribLocation(progs.dots, "aDot");
        gl.enableVertexAttribArray(dLoc);
        gl.vertexAttribPointer(dLoc, 3, gl.FLOAT, false, 0, 0);
        gl.drawArrays(gl.POINTS, 0, WORLD_DOTS.length / 3);

        // 3. Ribbons & Sprites
        var ribbonFloats = [];
        var spriteFloats = [];
        var pxToNdcX = 2.0 / st.stageW;
        var pxToNdcY = 2.0 / st.stageH;

        for (var i = 0; i < st.activeArcs.length; i++) {
          var ev = st.activeArcs[i];
          if (!st.filters[ev.cat]) continue;
          if (st.subFilter !== "all" && ev.subscription !== st.subFilter) continue;
          var progress = (now - ev.createdAt) / ev.duration;
          if (progress > 1.38) continue;
          var headT = Math.min(progress, 1.0);
          var tailT = Math.max(0.0, progress - 0.38);
          if (headT <= tailT) continue;
          var col = palette.cat[ev.cat] || palette.cat.exploit;
          var isSel = ev.id === st.selectedEventId;
          var baseHalfW = isSel ? 4.8 : 3.2;
          var steps = 20;
          var prevPt = null;
          for (var s = 0; s <= steps; s++) {
            var frac = s / steps;
            var t = tailT + (headT - tailT) * frac;
            var pt = sampleArc(ev, t);
            var nPt = s < steps ? sampleArc(ev, tailT + (headT - tailT) * ((s + 1) / steps)) : pt;
            var dx = s < steps ? (nPt.px - pt.px) : (pt.px - (prevPt ? prevPt.px : pt.px - 1));
            var dy = s < steps ? (nPt.py - pt.py) : (pt.py - (prevPt ? prevPt.py : pt.py));
            var len = Math.hypot(dx, dy) || 1;
            var nx = -dy / len, ny = dx / len;
            var taper = Math.pow(frac, 0.7);
            var hw = baseHalfW * (0.35 + 0.65 * taper);
            var df = pt.depth < -0.05 ? 0.16 : 1.0;
            var alpha = taper * (progress > 1.0 ? Math.max(0, 1.0 - (progress - 1.0) / 0.38) : 0.94) * df;
            var ox = nx * hw * pxToNdcX;
            var oy = -ny * hw * pxToNdcY;
            if (s === 0 && ribbonFloats.length > 0) {
              var li = ribbonFloats.length - 7;
              ribbonFloats.push(ribbonFloats[li], ribbonFloats[li+1], 0, 0, 0, 0, 0, pt.ndcX + ox, pt.ndcY + oy, 0, 0, 0, 0, 0);
            }
            ribbonFloats.push(
              pt.ndcX + ox, pt.ndcY + oy, col[0], col[1], col[2], alpha, 1.0,
              pt.ndcX - ox, pt.ndcY - oy, col[0], col[1], col[2], alpha, -1.0
            );
            prevPt = pt;
          }
          if (progress <= 1.02) {
            var hp = sampleArc(ev, headT);
            spriteFloats.push(hp.ndcX, hp.ndcY, isSel ? 18.0 : 12.5, col[0], col[1], col[2], 0.96 * (hp.depth < -0.05 ? 0.16 : 1.0), 0.0);
          }
          if (progress >= 1.0 && !ev.impacted) {
            ev.impacted = true;
            st.impacts.push({ lon: ev.dstLon, lat: ev.dstLat, cat: ev.cat, start: now, duration: 920 });
            if (st.impacts.length > 32) st.impacts.shift();
          }
        }

        if (ribbonFloats.length > 0) {
          gl.useProgram(progs.ribbon);
          gl.bindBuffer(gl.ARRAY_BUFFER, bufs.ribbon);
          gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(ribbonFloats), gl.DYNAMIC_DRAW);
          var rStride = 7 * 4;
          var rPos = gl.getAttribLocation(progs.ribbon, "aPos");
          var rCol = gl.getAttribLocation(progs.ribbon, "aColor");
          var rSide = gl.getAttribLocation(progs.ribbon, "aSide");
          gl.enableVertexAttribArray(rPos);
          gl.vertexAttribPointer(rPos, 2, gl.FLOAT, false, rStride, 0);
          gl.enableVertexAttribArray(rCol);
          gl.vertexAttribPointer(rCol, 4, gl.FLOAT, false, rStride, 8);
          gl.enableVertexAttribArray(rSide);
          gl.vertexAttribPointer(rSide, 1, gl.FLOAT, false, rStride, 24);
          gl.drawArrays(gl.TRIANGLE_STRIP, 0, ribbonFloats.length / 7);
        }

        for (var j = st.impacts.length - 1; j >= 0; j--) {
          var imp = st.impacts[j];
          var ip = (now - imp.start) / imp.duration;
          if (ip >= 1.0) { st.impacts.splice(j, 1); continue; }
          var ipt = projectGeo(imp.lon, imp.lat, 0);
          var ic = palette.cat[imp.cat] || palette.cat.exploit;
          spriteFloats.push(ipt.ndcX, ipt.ndcY, 12.0 + ip * 42.0, ic[0], ic[1], ic[2], (1.0 - ip) * 0.85 * (ipt.depth < -0.05 ? 0.15 : 1.0), 1.0);
        }

        var pulse = 0.5 + 0.5 * Math.sin(now * 0.004);
        var activeHubs = getDisplayHubs();
        for (var h = 0; h < activeHubs.length; h++) {
          var hub = activeHubs[h];
          var hpt = projectGeo(hub.lon, hub.lat, 0);
          var hasFindings = !st.simulationOn && Number(hub.findingCount || 0) > 0;
          var hc = hasFindings ? palette.cat.exploit : palette.cat.ddos;
          spriteFloats.push(hpt.ndcX, hpt.ndcY, (hasFindings ? 17.0 : 14.5) + pulse * 3.5, hc[0], hc[1], hc[2], 0.94 * (hpt.depth < -0.05 ? 0.2 : 1.0), 2.0);
          if (hasFindings && !prefersReducedMotion) {
            var ringPhase = ((now * 0.00055) + h * 0.27) % 1.0;
            spriteFloats.push(hpt.ndcX, hpt.ndcY, 18.0 + ringPhase * 42.0, hc[0], hc[1], hc[2], (1.0 - ringPhase) * 0.72 * (hpt.depth < -0.05 ? 0.15 : 1.0), 1.0);
          }
        }

        var activeOriginNodes = getDisplayOriginNodes();
        for (var oi = 0; oi < activeOriginNodes.length; oi++) {
          var orig = activeOriginNodes[oi];
          var opt = projectGeo(orig.lon, orig.lat, 0);
          var oc = orig.isRef ? palette.cat.phishing : palette.cat.exploit;
          var alphaO = orig.isRef ? 0.62 : 0.92;
          spriteFloats.push(opt.ndcX, opt.ndcY, (orig.isRef ? 10.5 : 14.0) + pulse * 2.4, oc[0], oc[1], oc[2], alphaO * (opt.depth < -0.05 ? 0.15 : 1.0), 2.0);
        }

        if (spriteFloats.length > 0) {
          gl.useProgram(progs.sprite);
          gl.uniform1f(gl.getUniformLocation(progs.sprite, "uDpr"), st.dpr);
          gl.bindBuffer(gl.ARRAY_BUFFER, bufs.sprite);
          gl.bufferData(gl.ARRAY_BUFFER, new Float32Array(spriteFloats), gl.DYNAMIC_DRAW);
          var sStride = 8 * 4;
          var sPos = gl.getAttribLocation(progs.sprite, "aPos");
          var sSz = gl.getAttribLocation(progs.sprite, "aSize");
          var sCol = gl.getAttribLocation(progs.sprite, "aColor");
          var sKind = gl.getAttribLocation(progs.sprite, "aKind");
          gl.enableVertexAttribArray(sPos);
          gl.vertexAttribPointer(sPos, 2, gl.FLOAT, false, sStride, 0);
          gl.enableVertexAttribArray(sSz);
          gl.vertexAttribPointer(sSz, 1, gl.FLOAT, false, sStride, 8);
          gl.enableVertexAttribArray(sCol);
          gl.vertexAttribPointer(sCol, 4, gl.FLOAT, false, sStride, 12);
          gl.enableVertexAttribArray(sKind);
          gl.vertexAttribPointer(sKind, 1, gl.FLOAT, false, sStride, 28);
          gl.drawArrays(gl.POINTS, 0, spriteFloats.length / 8);
        }
      } else if (fallback2d) {
        var ctx = fallback2d;
        ctx.save();
        ctx.setTransform(st.dpr, 0, 0, st.dpr, 0, 0);
        ctx.fillStyle = palette.bgCss;
        ctx.fillRect(0, 0, st.stageW, st.stageH);
        for (var di = 0; di < WORLD_DOTS.length; di += 3) {
          var dp = projectGeo(WORLD_DOTS[di], WORLD_DOTS[di + 1], 0);
          if (dp.depth < -0.1) continue;
          ctx.fillStyle = WORLD_DOTS[di + 2] > 0.5 ? (palette.isDark ? "rgba(117,153,191,0.9)" : "rgba(92,115,143,0.9)") : (palette.isDark ? "rgba(71,99,132,0.75)" : "rgba(153,173,196,0.75)");
          ctx.fillRect(dp.px - 1, dp.py - 1, 2.2, 2.2);
        }
        st.activeArcs.forEach(function (ev) {
          if (!st.filters[ev.cat]) return;
          var p = (now - ev.createdAt) / ev.duration;
          if (p > 1.35) return;
          ctx.strokeStyle = palette.cssCat[ev.cat];
          ctx.lineWidth = 2;
          ctx.beginPath();
          var hT = Math.min(p, 1.0), tT = Math.max(0, p - 0.36);
          for (var s = 0; s <= 16; s++) {
            var pt = sampleArc(ev, tT + (hT - tT) * (s / 16));
            if (s === 0) ctx.moveTo(pt.px, pt.py); else ctx.lineTo(pt.px, pt.py);
          }
          ctx.stroke();
        });
        ctx.restore();
      }

      /* 2D HUD Overlay: Globe rim + Azure Hub Labels */
      hudCtx.save();
      hudCtx.setTransform(st.dpr, 0, 0, st.dpr, 0, 0);
      hudCtx.clearRect(0, 0, st.stageW, st.stageH);
      if (st.morph > 0.05) {
        var r = 0.78 * st.zoom * (st.stageH * 0.5);
        hudCtx.beginPath();
        hudCtx.arc(st.stageW * 0.5, st.stageH * 0.5, r, 0, Math.PI * 2);
        hudCtx.strokeStyle = palette.isDark ? "rgba(45,212,191," + (0.24 * st.morph).toFixed(3) + ")" : "rgba(15,118,110," + (0.20 * st.morph).toFixed(3) + ")";
        hudCtx.lineWidth = 1.25;
        hudCtx.stroke();
      }
      hudCtx.font = "600 11.5px 'Segoe UI', 'Noto Sans KR', sans-serif";
      hudCtx.textBaseline = "middle";
      var placedBoxes = [];
      getDisplayHubs().forEach(function (hub) {
        var pt = projectGeo(hub.lon, hub.lat, 0);
        if (pt.depth < 0.05) return;
        var hasFindings = !st.simulationOn && Number(hub.findingCount || 0) > 0;
        var label = hasFindings ? (hub.code + " · " + hub.findingCount) : hub.code;
        var w = hudCtx.measureText(label).width + 12;
        var x = pt.px + (hub.dx || 10);
        var y = pt.py + (hub.dy || -10);
        for (var pi = 0; pi < placedBoxes.length; pi++) {
          var b = placedBoxes[pi];
          if (x < b.x + b.w + 4 && x + w + 4 > b.x && Math.abs(y - b.y) < 20) {
            y = b.y + 21;
          }
        }
        placedBoxes.push({ x: x, y: y, w: w });
        hudCtx.fillStyle = palette.isDark ? "rgba(17,23,32,0.88)" : "rgba(255,255,255,0.92)";
        hudCtx.strokeStyle = hasFindings
          ? (palette.isDark ? "rgba(217,98,117,0.68)" : "rgba(166,52,70,0.58)")
          : (palette.isDark ? "rgba(45,212,191,0.42)" : "rgba(15,118,110,0.36)");
        hudCtx.lineWidth = 1;
        hudCtx.beginPath();
        if (hudCtx.roundRect) hudCtx.roundRect(x, y - 9, w, 18, 3); else hudCtx.rect(x, y - 9, w, 18);
        hudCtx.fill();
        hudCtx.stroke();
        hudCtx.fillStyle = palette.text;
        hudCtx.fillText(label, x + 6, y + 0.5);
      });
      getDisplayOriginNodes().forEach(function (orig) {
        var opt2 = projectGeo(orig.lon, orig.lat, 0);
        if (opt2.depth < 0.05) return;
        var koName = COUNTRY_KO_LABELS[orig.code] || orig.country || orig.code;
        var oLabel = orig.isRef
          ? (orig.code + " · " + tUi(koName, orig.country || orig.code))
          : (orig.code + " · " + tUi(koName, orig.country || orig.code) + (orig.count > 0 ? (" (" + orig.count + ")") : ""));
        var ow = hudCtx.measureText(oLabel).width + 12;
        var ox = opt2.px + 10;
        var oy = opt2.py - 10;
        for (var pi2 = 0; pi2 < placedBoxes.length; pi2++) {
          var b2 = placedBoxes[pi2];
          if (ox < b2.x + b2.w + 4 && ox + ow + 4 > b2.x && Math.abs(oy - b2.y) < 20) {
            oy = b2.y + 21;
          }
        }
        placedBoxes.push({ x: ox, y: oy, w: ow });
        hudCtx.fillStyle = palette.isDark ? "rgba(17,23,32,0.86)" : "rgba(255,255,255,0.92)";
        hudCtx.strokeStyle = orig.isRef
          ? (palette.isDark ? "rgba(148,163,184,0.45)" : "rgba(100,116,139,0.45)")
          : (palette.isDark ? "rgba(245,158,11,0.72)" : "rgba(180,83,9,0.62)");
        hudCtx.lineWidth = 1;
        hudCtx.beginPath();
        if (hudCtx.roundRect) hudCtx.roundRect(ox, oy - 9, ow, 18, 3); else hudCtx.rect(ox, oy - 9, ow, 18);
        hudCtx.fill();
        hudCtx.stroke();
        hudCtx.fillStyle = orig.isRef ? (palette.isDark ? "#cbd5e1" : "#475569") : palette.text;
        hudCtx.fillText(oLabel, ox + 6, oy + 0.5);
      });
      hudCtx.restore();
    }

    function hitTest(clientX, clientY) {
      var rect = stageEl.getBoundingClientRect();
      var mx = clientX - rect.left, my = clientY - rect.top;
      var hubs = getDisplayHubs();
      for (var h = 0; h < hubs.length; h++) {
        var hub = hubs[h];
        var pt = projectGeo(hub.lon, hub.lat, 0);
        if (pt.depth < 0) continue;
        if (Math.hypot(pt.px - mx, pt.py - my) < 18) return { kind: "hub", hub: hub, px: pt.px, py: pt.py };
      }
      var origins = getDisplayOriginNodes();
      for (var o = 0; o < origins.length; o++) {
        var orig = origins[o];
        var opt3 = projectGeo(orig.lon, orig.lat, 0);
        if (opt3.depth < 0) continue;
        if (Math.hypot(opt3.px - mx, opt3.py - my) < 18) return { kind: "origin", origin: orig, px: opt3.px, py: opt3.py };
      }
      var now = performance.now();
      for (var i = st.activeArcs.length - 1; i >= 0; i--) {
        var ev = st.activeArcs[i];
        if (!st.filters[ev.cat]) continue;
        var prog = Math.min(1.0, (now - ev.createdAt) / ev.duration);
        for (var s = 0; s <= 5; s++) {
          var pt2 = sampleArc(ev, Math.max(0, prog - s * 0.06));
          if (pt2.depth < 0) continue;
          if (Math.hypot(pt2.px - mx, pt2.py - my) < 14) return { kind: "event", ev: ev, px: pt2.px, py: pt2.py };
        }
      }
      return null;
    }

    function showTooltip(hit, mx, my) {
      if (!tooltipEl) return;
      if (!hit) { tooltipEl.hidden = true; return; }
      if (hit.kind === "hub") {
        var hub = hit.hub;
        var provLabel = hub.provider || "Cloud";
        var extraRow = (typeof hub.resourceCount === "number" && hub.resourceCount > 0)
          ? ("<span>" + escHtml(tUi("리소스 · 탐지", "Resources · Findings")) + "</span><strong>" + Number(hub.resourceCount).toLocaleString() + " / " + Number(hub.findingCount || 0) + "</strong>")
          : ("<span>" + escHtml(tUi("리소스", "Resources")) + "</span><strong>" + escHtml(hub.resources.join(", ")) + "</strong>");
        tooltipEl.innerHTML = '<div class="tm-tooltip-head"><span>' + escHtml(tmHubName(hub.name)) + '</span><span class="cs-badge ' + (Number(hub.findingCount || 0) > 0 ? "tone-sec" : "tone-live") + '"><span class="cs-dot"></span>' + escHtml(hub.code) + '</span></div>' +
          '<div class="tm-tooltip-grid"><span>' + escHtml(tUi("구독/범위", "Scope")) + "</span><strong>" + escHtml(hub.sub) + "</strong>" + extraRow + "</div>";
      } else if (hit.kind === "origin") {
        var orig = hit.origin;
        var koN = COUNTRY_KO_LABELS[orig.code] || orig.country || orig.code;
        tooltipEl.innerHTML = '<div class="tm-tooltip-head"><span>' + escHtml(tUi(koN + " (" + orig.code + ")", (orig.country || orig.code) + " (" + orig.code + ")")) + '</span><span class="cs-badge ' + (orig.isRef ? "tone-neutral" : "tone-sec") + '"><span class="cs-dot"></span>' + escHtml(orig.isRef ? tUi("위치 참고", "Reference") : tUi("공격이 들어온 곳", "Origin")) + '</span></div>' +
          '<div class="tm-tooltip-grid"><span>' + escHtml(tUi("탐지 건수", "Detections")) + "</span><strong>" + Number(orig.count || 0) + tUi("건", "") + "</strong><span>" + escHtml(tUi("좌표", "Coords")) + "</span><strong>" + orig.lat.toFixed(1) + "°, " + orig.lon.toFixed(1) + "°</strong></div>";
      } else {
        var ev = hit.ev;
        var origTip = ev.srcIp ? ((ev.originCountry ? (ev.originCountry + " ") : "") + "(" + ev.srcIp + ")") : tUi("외부 IP 없음", "No outside IP");
        tooltipEl.innerHTML = '<div class="tm-tooltip-head"><span>' + escHtml(tmVectorLabel(ev.vector, ev.observation)) + '</span><span class="cs-badge tone-' + escHtml(ev.tone) + '"><span class="cs-dot"></span>' + escHtml(tmActionLabel(ev)) + '</span></div>' +
          '<div class="tm-tooltip-grid"><span>' + escHtml(tUi("출발지", "Origin")) + "</span><strong>" + escHtml(origTip) + "</strong><span>" + escHtml(tUi("대상", "Target")) + "</span><strong>" + escHtml(tmTarget(ev).name + " · " + tmHubName(ev.hubName)) + "</strong></div>";
      }
      tooltipEl.style.left = Math.min(st.stageW - 270, Math.max(12, mx + 14)) + "px";
      tooltipEl.style.top = Math.min(st.stageH - 120, Math.max(12, my + 14)) + "px";
      tooltipEl.hidden = false;
    }

    /* Pointer & Wheel Controls */
    stageEl.addEventListener("pointerdown", function (e) {
      if (e.target.closest("button")) return;
      st.isDragging = true;
      st.dragMoved = false;
      st.dragX = e.clientX;
      st.dragY = e.clientY;
      stageEl.classList.add("is-dragging");
      try { stageEl.setPointerCapture(e.pointerId); } catch (_err) {}
    });
    stageEl.addEventListener("pointermove", function (e) {
      var rect = stageEl.getBoundingClientRect();
      var mx = e.clientX - rect.left, my = e.clientY - rect.top;
      if (st.isDragging) {
        var dx = e.clientX - st.dragX, dy = e.clientY - st.dragY;
        if (Math.hypot(dx, dy) > 3) st.dragMoved = true;
        st.dragX = e.clientX; st.dragY = e.clientY;
        if (st.projMode === "globe") {
          st.rotLon = (st.rotLon + dx * 0.35) % 360;
          st.rotLat = Math.max(-65, Math.min(65, st.rotLat + dy * 0.25));
        } else {
          st.panX = Math.max(-1.2, Math.min(1.2, st.panX + (dx / st.stageW) * 2.0));
          st.panY = Math.max(-0.9, Math.min(0.9, st.panY - (dy / st.stageH) * 2.0));
        }
        if (tooltipEl) tooltipEl.hidden = true;
        return;
      }
      showTooltip(hitTest(e.clientX, e.clientY), mx, my);
    });
    stageEl.addEventListener("pointerup", function (e) {
      if (!st.isDragging) return;
      st.isDragging = false;
      stageEl.classList.remove("is-dragging");
      if (!st.dragMoved) {
        var hit = hitTest(e.clientX, e.clientY);
        if (hit && hit.kind === "event") openEventDetail(hit.ev);
        else if (hit && hit.kind === "origin") {
          var o = hit.origin;
          var koNameO = COUNTRY_KO_LABELS[o.code] || o.country || o.code;
          var origEvs = (st.simulationOn ? st.recentFeed : st.liveEvents).filter(function (ev) { return ev.originCode === o.code; });
          var originName = tUi(koNameO, o.country || o.code);
          openDetailInspector(
            tUi(originName + "에서 들어온 공격", "Attacks from " + originName),
            "",
            [
              [tUi("탐지된 공격", "Attacks detected"), countOf(origEvs.length)],
              [tUi("주로 향한 리전", "Regions targeted most"), regionsOf(origEvs)]
            ],
            origEvs.length
              ? tUi(originName + "에서 들어온 공격 " + countOf(origEvs.length) + "이 탐지됐습니다." + (st.simulationOn ? " 시뮬레이션 예시이며 실제 탐지가 아닙니다." : ""), countOf(origEvs.length) + " attacks came from " + originName + "." + (st.simulationOn ? " This is a simulation, not a real detection." : ""))
              : tUi("이 나라에서 들어온 공격은 없습니다. 지도에서 위치를 가늠하는 기준점입니다.", "No attack came from this country. It is a reference point on the map."),
            { lon: o.lon, lat: o.lat },
            {
              id: "origin:" + o.code,
              badges: [origEvs.length > 0 ? { tone: "sec", label: tUi("공격 탐지", "Attacks found") } : { tone: "neutral", label: tUi("공격 없음", "No attacks") }],
              next: st.simulationOn ? tUi("실제 탐지를 보려면 시뮬레이션을 끄세요.", "Turn off the simulation to see real detections.")
                : origEvs.length ? tUi("정상 사용자가 있는 나라인지 확인한 뒤 차단 여부를 정하세요.", "Check whether you have valid users in this country, then decide whether to block it.") : "",
              itemsTitle: tUi("이 나라에서 들어온 공격", "Attacks from this country"),
              items: origEvs.slice(0, 8).map(detectionRow),
              emptyText: tUi("탐지된 공격이 없습니다.", "No attacks detected."),
              techRows: [[tUi("국가 코드", "Country code"), o.code]]
            }
          );
        } else if (hit && hit.kind === "hub") {
          openHubInspector(hit.hub);
        }
      }
    });
    stageEl.addEventListener("pointerleave", function () { if (tooltipEl) tooltipEl.hidden = true; });
    stageEl.addEventListener("wheel", function (e) {
      if (!e.ctrlKey && !e.metaKey) { window.FdaiParts?.zoomFlash(stageEl); return; }
      e.preventDefault(); window.FdaiParts?.zoomKnown();
      st.zoom = Math.max(0.8, Math.min(3.2, st.zoom * (e.deltaY < 0 ? 1.12 : 0.89)));
      syncFullUi();
    }, { passive: false });

    /* Scoped Controls Wiring */
    rootEl.querySelectorAll("[data-tm-proj]").forEach(function (btn) {
      btn.addEventListener("click", function () {
        rootEl.querySelectorAll("[data-tm-proj]").forEach(function (b) {
          b.classList.remove("is-active");
          b.setAttribute("aria-selected", "false");
        });
        btn.classList.add("is-active");
        btn.setAttribute("aria-selected", "true");
        st.projMode = btn.getAttribute("data-tm-proj");
        st.targetMorph = st.projMode === "globe" ? 1.0 : 0.0;
        var rotBtn = rootEl.querySelector("[data-tm-rotate]");
        if (rotBtn) rotBtn.hidden = st.projMode !== "globe";
        st.panX = 0; st.panY = 0;
        syncFullUi();
      });
    });

    var rotBtn = rootEl.querySelector("[data-tm-rotate]");
    if (rotBtn) rotBtn.addEventListener("click", function () {
      st.autoRotate = !st.autoRotate;
      rotBtn.setAttribute("aria-pressed", String(st.autoRotate));
    });

    rootEl.querySelectorAll("[data-tm-cat]").forEach(function (btn) {
      btn.addEventListener("click", function () {
        var cat = btn.getAttribute("data-tm-cat");
        st.filters[cat] = !st.filters[cat];
        btn.setAttribute("aria-pressed", String(st.filters[cat]));
        syncFullUi();
      });
    });

    rootEl.querySelectorAll("[data-tm-rank-tab]").forEach(function (btn) {
      btn.addEventListener("click", function () {
        rootEl.querySelectorAll("[data-tm-rank-tab]").forEach(function (b) {
          b.classList.remove("is-active");
          b.setAttribute("aria-selected", "false");
        });
        btn.classList.add("is-active");
        btn.setAttribute("aria-selected", "true");
        st.rankTab = btn.getAttribute("data-tm-rank-tab");
        syncFullUi();
      });
    });

    var zIn = rootEl.querySelector("[data-tm-zoom-in]");
    var zOut = rootEl.querySelector("[data-tm-zoom-out]");
    // This file can start before the shared parts.
    var addZoomNote = function () { if (zOut && window.FdaiParts) zOut.before(window.FdaiParts.zoomNote()); };
    if (window.FdaiParts) addZoomNote(); else document.addEventListener("DOMContentLoaded", addZoomNote);
    var zReset = rootEl.querySelector("[data-tm-zoom-reset]");
    if (zIn) zIn.addEventListener("click", function () { st.zoom = Math.min(3.2, st.zoom * 1.2); syncFullUi(); });
    if (zOut) zOut.addEventListener("click", function () { st.zoom = Math.max(0.8, st.zoom / 1.2); syncFullUi(); });
    if (zReset) zReset.addEventListener("click", function () { st.zoom = 1.0; st.panX = 0; st.panY = 0; st.rotLon = -108; st.rotLat = 18; syncFullUi(); });

    var geoRefBtn = rootEl.querySelector("[data-tm-geo-ref]");
    if (geoRefBtn) geoRefBtn.addEventListener("click", function () {
      st.showGlobalRefCountries = !st.showGlobalRefCountries;
      geoRefBtn.setAttribute("aria-pressed", String(st.showGlobalRefCountries));
      geoRefBtn.textContent = st.showGlobalRefCountries ? tUi("주요 국가 숨기기", "Hide Countries") : tUi("주요 국가 표시", "Show Countries");
      syncFullUi();
    });

    var pauseBtn = rootEl.querySelector("[data-tm-pause]");
    if (pauseBtn) pauseBtn.addEventListener("click", function () {
      st.paused = !st.paused;
      pauseBtn.setAttribute("aria-pressed", String(st.paused));
      pauseBtn.textContent = st.paused ? tUi("재개", "Resume") : tUi("일시정지", "Pause");
    });

    var burstBtn = rootEl.querySelector("[data-tm-burst]");
    if (burstBtn) burstBtn.addEventListener("click", function () {
      st.burstMode = !st.burstMode;
      burstBtn.setAttribute("aria-pressed", String(st.burstMode));
    });

    rootEl.querySelectorAll("[data-tm-kpi-btn]").forEach(function (btn) {
      btn.addEventListener("click", function () {
        openKpiSidebar(btn.getAttribute("data-tm-kpi-btn"));
      });
    });

    var subSel = document.getElementById("opsGlobalSubFilter");
    if (subSel && !st.specimen) {
      subSel.addEventListener("change", function () {
        st.subFilter = subSel.value || "all";
        if (!st.simulationOn) hydrateLiveData();
        else syncFullUi();
      });
    }

    var rulesBtn = rootEl.querySelector("[data-tm-rules-btn]");
    if (rulesBtn) {
      rulesBtn.addEventListener("click", function () {
        fetch("/api/v1/operations/threat-map/rules", { headers: { Accept: "application/json" } })
          .then(function (r) { return r.ok ? r.json() : null; })
          .catch(function () { return null; })
          .then(function (resp) {
            var sum = (resp && resp.summary) || st.ruleCatalogSummary || {};
            var rules = (resp && Array.isArray(resp.rules)) ? resp.rules : [];
            var total = Number(sum.total_rules || rules.length);
            var bySev = sum.by_severity || {};
            var byFramework = sum.by_framework || {};
            openDetailInspector(
              tUi("위협 탐지 규칙", "Threat detection rules"),
              "",
              [[tUi("치명", "Critical"), bySev.critical], [tUi("높음", "High"), bySev.high], [tUi("보통", "Medium"), bySev.medium]]
                .filter(function (kv) { return typeof kv[1] === "number"; })
                .map(function (kv) { return [kv[0], kv[1].toLocaleString("en-US") + tUi("종", "")]; })
                .concat(Object.keys(byFramework).map(function (k) { return [k, byFramework[k] + tUi("종", "")]; })),
              total > 0
                ? tUi("콘솔에 내장된 위협 탐지 규칙은 " + total + "종입니다. 외부 인터넷 연결 없이 동작합니다.", "The console has " + total + " built-in threat detection rules. They work without an internet connection.")
                : tUi("위협 탐지 규칙을 불러오지 못했습니다.", "The threat detection rules could not be loaded."),
              null,
              {
                id: "rules",
                next: total > 0
                  ? tUi("규칙은 로그가 들어온 영역에서만 동작합니다. 위쪽 '탐지에 쓰는 로그'에서 미수집 항목을 확인하세요.", "Rules work only where logs arrive. Check 'Logs used for detection' above for kinds that are not collected.")
                  : tUi("잠시 후 다시 열어 보세요.", "Open it again in a moment."),
                itemsTitle: tUi("규칙 예시", "Example rules"),
                items: rules.slice(0, 8).map(function (r) {
                  return { title: r.title, tone: tmSeverityTone(r.severity), badge: tmSeverity(r.severity), sub: r.framework, meta: r.rule_id };
                })
              }
            );
          });
      });
    }

    var refreshBtn = rootEl.querySelector("[data-tm-refresh]");
    if (refreshBtn) {
      refreshBtn.addEventListener("click", function () {
        if (!st.simulationOn) hydrateLiveData(true);
        else syncFullUi();
      });
    }

    var exportBtn = rootEl.querySelector("[data-tm-export]");
    if (exportBtn) {
      exportBtn.addEventListener("click", function () {
        var payload = {
          generated_at_utc: new Date().toISOString(),
          mode: st.simulationOn ? "simulation_preview" : "live_measured",
          execution_authority: false,
          engine: st.engine,
          projection: st.projMode,
          subscription_scope: st.subFilter,
          total_detections: st.totalAttacks,
          tier_counts: st.tierCounts,
          observed_hubs: getDisplayHubs(),
          recent_events: st.recentFeed.slice(0, 18)
        };
        var blob = new Blob([JSON.stringify(payload, null, 2)], { type: "application/json" });
        var url = URL.createObjectURL(blob);
        var a = document.createElement("a");
        a.href = url;
        a.download = "fdai-threat-map-snapshot.json";
        a.click();
        URL.revokeObjectURL(url);
      });
    }

    window.addEventListener("fdai:live-pulse", function () {
      if (st.specimen || st.simulationOn || st.paused || document.hidden) return;
      var nowMs = Date.now();
      if (nowMs - st.lastPulseRefreshMs < 15000) return;
      st.lastPulseRefreshMs = nowMs;
      hydrateLiveData();
    });

    var feedWrapEl = rootEl.querySelector(".tm-feed-wrap");
    if (feedWrapEl) {
      feedWrapEl.addEventListener("mouseenter", function () { st.feedHovering = true; });
      feedWrapEl.addEventListener("mouseleave", function () { st.feedHovering = false; syncFullUi(); });
      feedWrapEl.addEventListener("pointerdown", function () { st.feedHovering = true; });
    }

    function selectRowEvent(tr) {
      if (!tr) return;
      var id = tr.getAttribute("data-tm-ev-id");
      if (!id) return;
      var ev = st.eventCache.get(id)
        || st.recentFeed.find(function (x) { return x.id === id; })
        || st.liveEvents.find(function (x) { return x.id === id; })
        || st.auditHistory.find(function (x) { return x.id === id; });
      if (!ev) return;
      rootEl.querySelectorAll("tr[data-tm-ev-id].is-selected").forEach(function (r) { r.classList.remove("is-selected"); });
      tr.classList.add("is-selected");
      openEventDetail(ev);
    }

    rootEl.addEventListener("pointerdown", function (e) {
      if (!e.target.closest("[data-tm-stage]")) st.pointerDownInText = true;
    });
    window.addEventListener("pointerup", function () {
      if (st.pointerDownInText) st.pointerDownInText = false;
    });

    rootEl.addEventListener("click", function (e) {
      var selTxt = window.getSelection ? String(window.getSelection()).trim() : "";
      if (selTxt.length > 0) return;
      var hubChip = e.target.closest("[data-tm-hub-code]");
      if (hubChip) {
        e.stopPropagation();
        var hc = hubChip.getAttribute("data-tm-hub-code");
        var hubObj = getDisplayHubs().find(function (x) { return x.code === hc; });
        if (hubObj) openHubInspector(hubObj);
        return;
      }
      var covBtn = e.target.closest("button[data-tm-cov-id]");
      if (covBtn) {
        e.stopPropagation();
        var cid = covBtn.getAttribute("data-tm-cov-id");
        var cov = (st.surfaceCoverage || []).find(function (c) { return c.id === cid; });
        if (cov) {
          var obs = cov.status === "observed";
          var logs = TM_CHANNEL_LOGS[cov.id];
          var bySurface = (st.ruleCatalogSummary && st.ruleCatalogSummary.by_surface) || {};
          openDetailInspector(
            tmChannel(cov),
            "",
            [
              [tUi("들어온 신호", "Signals received"), obs ? countOf(cov.signal_count) : tUi("미수집", "Not collected")],
              [tUi("탐지 규칙", "Detection rules"), typeof bySurface[cov.id] === "number" ? bySurface[cov.id] + tUi("종", "") : ""],
              [tUi("필요한 로그", "Logs needed"), !obs && logs ? tUi(logs[0], logs[1]) : ""]
            ],
            obs
              ? tUi("이 영역의 신호 " + countOf(cov.signal_count) + "을 받아 살펴보고 있습니다.", "This area is being watched. " + countOf(cov.signal_count) + " signals have been received.")
              : tUi("아직 들어온 로그가 없어 이 영역의 위협은 볼 수 없습니다.", "No logs have arrived yet, so threats in this area cannot be seen."),
            null,
            {
              id: "log:" + cov.id,
              badges: [{ tone: obs ? "live" : "neutral", label: obs ? tUi("수집 중", "Collecting") : tUi("미수집", "Not collected") }],
              next: obs
                ? tUi("지금 할 일은 없습니다.", "Nothing to do now.")
                : tUi("이 로그를 수집 API로 보내면 탐지가 시작됩니다. 인터넷 연결은 필요하지 않습니다.", "Send these logs to the collection API to start detection. No internet connection is needed."),
              techRows: [
                [tUi("채널 ID", "Channel ID"), cov.id],
                [tUi("수집 API", "Collection API"), "POST " + (cov.ingest_endpoint || "/api/v1/operations/threat-map/ingest")],
                [tUi("사내 IP 대역 파일 설정", "Internal IP range file setting"), "FDAI_OFFLINE_GEOIP_PATH"]
              ]
            }
          );
        }
        return;
      }
      var tr = e.target.closest("tr[data-tm-ev-id]");
      if (!tr) return;
      e.stopPropagation();
      selectRowEvent(tr);
    });

    rootEl.addEventListener("keydown", function (e) {
      if (e.key !== "Enter" && e.key !== " ") return;
      var hubChip = e.target.closest && e.target.closest("[data-tm-hub-code]");
      if (hubChip) {
        e.preventDefault();
        e.stopPropagation();
        var hubObj = getDisplayHubs().find(function (x) { return x.code === hubChip.getAttribute("data-tm-hub-code"); });
        if (hubObj) openHubInspector(hubObj);
        return;
      }
      var tr = e.target.closest && e.target.closest("tr[data-tm-ev-id]");
      if (!tr) return;
      e.preventDefault();
      e.stopPropagation();
      selectRowEvent(tr);
    });

    /* Visibility & Resize Observers */
    if (typeof ResizeObserver !== "undefined") {
      new ResizeObserver(resizeCanvases).observe(stageEl);
    }
    window.addEventListener("resize", resizeCanvases);
    window.addEventListener("fdai:panel-change", function (ev) {
      if (!st.specimen && ev && ev.detail && ev.detail.panelId === "threat-map") {
        setTimeout(function () {
          resizeCanvases();
          if (!st.simulationOn) hydrateLiveData();
          syncFullUi();
        }, 40);
      }
    });

    /* Animation Loop (Auto-pauses when hidden or panel inactive) */
    var lastFrame = performance.now();
    var lastSpawn = 0;
    var lastUiTick = 0;
    var framesInSec = 0;
    var fpsStamp = performance.now();

    function isVisibleOnScreen() {
      if (document.hidden) return false;
      var panel = rootEl.closest(".panel-view");
      if (panel && panel.hidden) return false;
      var rect = stageEl.getBoundingClientRect();
      return rect.width > 10 && rect.height > 10;
    }

    function tick(now) {
      requestAnimationFrame(tick);
      if (!isVisibleOnScreen()) {
        lastFrame = now;
        return;
      }
      var dt = Math.min(0.05, (now - lastFrame) / 1000);
      lastFrame = now;

      st.morph += (st.targetMorph - st.morph) * Math.min(1, dt * 7.5);
      if (Math.abs(st.targetMorph - st.morph) < 0.002) st.morph = st.targetMorph;

      if (st.projMode === "globe" && st.autoRotate && !st.paused && !st.isDragging && !prefersReducedMotion) {
        st.rotLon = (st.rotLon + dt * 9.5) % 360;
      }

      var spawnMs = st.burstMode ? 120 : (prefersReducedMotion ? 900 : 360);
      if (!st.paused && now - lastSpawn >= spawnMs) {
        lastSpawn = now;
        if (st.simulationOn) {
          spawnSyntheticAttack(now);
          if (st.burstMode) spawnSyntheticAttack(now);
        } else if (st.liveEvents.length > 0) {
          var liveTrajs = st.liveEvents.filter(function (e) { return e.telemetryKind === "live_trajectory"; });
          if (liveTrajs.length > 0) {
            var liveEv = liveTrajs[Math.floor(Math.random() * liveTrajs.length)];
            st.activeArcs.push(Object.assign({}, liveEv, { createdAt: now, impacted: false }));
            if (st.activeArcs.length > 32) st.activeArcs.shift();
          }
        }
      }

      st.activeArcs = st.activeArcs.filter(function (ev) { return (now - ev.createdAt) / ev.duration <= 1.38; });
      renderFrame(now, readThemePalette());

      framesInSec += 1;
      if (now - fpsStamp >= 1000) {
        st.fps = Math.min(60, Math.round((framesInSec * 1000) / (now - fpsStamp)));
        st.evPerSec = st.paused ? 0 : (st.simulationOn ? (st.burstMode ? 14.4 : 3.1) : 0);
        framesInSec = 0;
        fpsStamp = now;
      }
      if (now - lastUiTick >= 700) {
        lastUiTick = now;
        if (st.simulationOn) {
          st.sparkTotal.shift();
          st.sparkTotal.push(Math.max(4, Math.round(st.evPerSec * 12 + (Math.random() * 6 - 3))));
        }
        if (!isUserSelectingText()) syncFullUi();
      }
    }

    resizeCanvases();
    if (st.simulationOn) {
      var bootNow = performance.now();
      for (var bi = 0; bi < (st.specimen ? 10 : 12); bi++) spawnSyntheticAttack(bootNow - bi * 170);
    } else {
      hydrateLiveData();
    }
    syncFullUi();
    requestAnimationFrame(tick);

    return {
      refresh: function () { resizeCanvases(); if (!st.simulationOn) hydrateLiveData(); syncFullUi(); }
    };
  }

  var mountedInstances = [];

  function autoMountAll() {
    var catRoot = document.getElementById("catThreatMapCard");
    if (catRoot) {
      var inst1 = mountThreatMap(catRoot, { specimen: true });
      if (inst1) mountedInstances.push(inst1);
    }
    var opsRoot = document.getElementById("opsThreatMapRoot");
    if (opsRoot) {
      var inst2 = mountThreatMap(opsRoot, { specimen: false });
      if (inst2) mountedInstances.push(inst2);
    }
  }

  function refreshAll() {
    mountedInstances.forEach(function (inst) {
      if (inst && typeof inst.refresh === "function") inst.refresh();
    });
  }

  window.fdaiThreatMapEngine = { mount: mountThreatMap, autoMountAll: autoMountAll, refreshAll: refreshAll };

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", autoMountAll);
  } else {
    autoMountAll();
  }
})();
