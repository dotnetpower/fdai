// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/* FDAI Console: the security check of the subscriptions.
 * Draws the same view inside the vulnerability screen, the approval screen and the change impact screen.
 * What was not measured says so and never shows as 0. The check reports only and changes no resource.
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
    catalogExpanded: false,
  };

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

  /** The counts on the tab of the vulnerability screen and on the closed part of the change impact screen. */
  function syncShieldTabBadge() {
    const badge = document.getElementById("vrViewBadgeShield");
    const line = document.getElementById("blastShieldSummaryBadge");
    if (!badge && !line) return;
    const none = tShield("미측정", "Not measured");
    if ((st.overview?.data || st.overview || {}).measurement_status !== "measured") {
      if (badge) badge.textContent = tShield("미측정", "N/A");
      if (line) line.textContent = st.loaded ? none : tShield("확인 중", "Checking");
      return;
    }
    const groups = guardGroups();
    const places = (list) => list.reduce((n, g) => n + g.items.length, 0);
    const paths = places(groups.filter(isPath));
    const settings = places(groups) - paths;
    if (badge) badge.textContent = count(paths + settings);
    if (line) {
      line.textContent = paths + settings
        ? tShield(`중요 자원까지 닿는 길 ${count(paths)}개 · 보완할 보호 설정 ${count(settings)}개`, `${count(paths)} ways to an important resource · ${count(settings)} settings to improve`)
        : tShield("읽은 범위에서는 막을 곳이 없습니다", "Nothing to close in the part that was read");
    }
  }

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
    "AP-16": { name: ["훔친 계정으로 AI 자원까지 가져가기", "Stolen account used to take over AI resources"], why: ["계정을 훔친 뒤 여러 구독의 AI 자원을 무단으로 쓰는 공격입니다.", "A stolen account is used to run AI resources in several subscriptions."] },
    "AP-17": { name: ["로그인 보호를 피해 가기", "Getting around the sign-in protection"], why: ["다단계 인증이나 조건부 액세스를 피하거나, 막은 뒤에도 남은 로그인으로 계속 접속합니다.", "Multi-factor or conditional access is avoided, or a session keeps working after it should have ended."] },
    "AP-18": { name: ["앱과 관리 ID의 권한 훔치기", "Stealing the permissions of apps and managed identities"], why: ["앱이나 관리 ID에 새 암호나 소유자를 몰래 더해 그 권한을 씁니다.", "A new secret or owner is added to an app or managed identity to use its permissions."] },
    "AP-19": { name: ["AI 서비스를 통한 정보 유출", "Data leaks through AI services"], why: ["AI 서비스의 보호 장치를 피하거나, AI가 읽는 자료를 이용해 정보를 빼냅니다.", "The safeguards of an AI service are avoided, or the data it reads is used to leak information."] },
    "AP-20": { name: ["AI 에이전트와 도구 속이기", "Tricking AI agents and their tools"], why: ["AI 에이전트가 쓰는 도구나 승인 화면을 속여 원하지 않은 일을 하게 합니다.", "The tools or approvals of an AI agent are faked so that it does something unwanted."] },
    "AP-21": { name: ["구독 보호 정책 무력화", "Weakening the guard policies of a subscription"], why: ["구독을 옮기거나 정책에 예외를 넣어 보호를 벗어납니다.", "A subscription is moved or a policy gets an exception, so that the protection no longer applies."] },
    "AP-22": { name: ["서버와 앱을 거쳐 다른 곳으로 옮겨 가기", "Moving on through servers and apps"], why: ["서버 명령 실행, 디스크 복사, 앱 관리 키로 다른 리소스까지 접근합니다.", "Server commands, disk copies, or app keys are used to reach other resources."] },
    "AP-23": { name: ["데이터와 백업 훔치거나 망가뜨리기", "Stealing or destroying data and backups"], why: ["저장소를 잠깐 공개하거나 키를 훔쳐 데이터를 빼내고, 암호화 키나 백업을 지웁니다.", "Storage is opened for a moment or keys are stolen to take data, and encryption keys or backups are deleted."] },
    "AP-24": { name: ["네트워크 차단 피해 가기", "Getting around the network barriers"], why: ["방화벽을 잠깐 열거나 경로와 DNS를 바꿔 차단을 피합니다.", "A firewall is opened for a moment, or routes and DNS are changed, to avoid the barriers."] },
    "AP-25": { name: ["로그를 끄거나 지워 흔적 감추기", "Hiding tracks by turning off or deleting logs"], why: ["로그 수집을 일부만 끄거나 기록을 지워 탐지를 피합니다.", "Part of the log collection is turned off or records are deleted to avoid detection."] },
    "AP-26": { name: ["쿠버네티스와 배포 과정 장악", "Taking over Kubernetes and the deployment process"], why: ["클러스터 관리자 권한, 배포 상태 파일, 외부 패키지를 통해 들어옵니다.", "The way in is cluster admin access, deployment state files, or outside packages."] },
    "AP-27": { name: ["여러 구독으로 번지는 공격", "Attack that spreads over several subscriptions"], why: ["한 구독에서 얻은 권한으로 다른 구독까지 번지고 대응을 방해합니다.", "Permissions from one subscription are used in others, and the response is obstructed."] },
    "AP-28": { name: ["곧 장애로 이어질 설정", "Settings that soon cause an outage"], why: ["인증서 만료, 할당량 부족, 네트워크나 DNS 설정 때문에 서비스가 멈출 수 있습니다.", "An expiring certificate, a used-up quota, or a network or DNS setting can stop the service."] },
    "AP-29": { name: ["앱과 저장소의 놓치기 쉬운 열린 곳", "Easily missed openings of apps and storage"], why: ["앞단 보호를 거치지 않는 접속이나 기본 로그인처럼 눈에 잘 띄지 않는 입구입니다.", "These are entrances that are easy to miss, such as access around the front door or basic sign-in."] },
    "AP-30": { name: ["자동 조치와 승인 과정 악용", "Abuse of automatic actions and approvals"], why: ["자동 복구를 되풀이하게 하거나 승인 요청을 쏟아 내 잘못된 승인을 노립니다.", "Automatic repairs are made to repeat, or many approval requests are sent to get a wrong approval."] },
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
        ref: node || entry.subscription_id || "",
        cut,
        alert: a,
        path: path ? path.split("->").map((s) => s.trim()).filter(Boolean) : [],
      });
    });
    cuts.forEach((cp, node) => {
      if (used.has(node)) return;
      add("other", Number(cp.critical_paths_severed) > 0 ? "critical" : "high", { node, ref: node, name: cp.resource_name || node.split("/").pop(), group: cp.resource_group || "", subscription: names.get(cp.subscription_id) || "", cut: cp, path: [] });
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

  function guardDrawer({ node, ...spec }, trigger) {
    const off = (id) => Boolean(window.fdaiIsPanelDisabled?.(id));
    const onImpact = Boolean(document.querySelector('.panel-view.is-active[data-panel-id="blast-radius"]'));
    const links = [
      off("rules") ? null : { label: tShield("거버넌스 정책 규칙 보기", "Open governance rules"), href: "/governance/rules" },
      off("blast-radius") || onImpact ? null : { label: tShield("영향 범위 분석 보기", "Open impact analysis"), href: "/governance/blast-radius" },
      !node || off("ontology") ? null : { label: tShield("온톨로지에서 연결 보기", "See the links in the ontology"), href: `/governance/ontology?item=${encodeURIComponent(node)}` },
    ].filter(Boolean);
    window.FdaiParts.drawer.open({
      ...spec,
      next: spec.next === null ? null : { ...spec.next, links },
      context: { source_domain: onImpact ? "governance" : "operations", source_panel: onImpact ? "blast-radius" : "vulnerability-risk", entity_kind: "azure_resource", ...spec.context },
    }, trigger);
  }

  function openGuardItem(g, item, trigger) {
    const kind = GUARD_KINDS[g.id];
    const cuts = Number(item.cut?.paths_severed || 0);
    guardDrawer({
      node: item.node,
      title: item.name || guardName(g),
      badge: guardMark(g),
      meta: guardName(g),
      summary: kind?.why ? pairText(kind.why) : shortText(item.alert ? alertBody(item.alert).split(" | ")[0] : tShield(item.cut?.rationale_ko, item.cut?.rationale_en)),
      targets: item.name ? [{ name: item.name, ref: item.ref, type: typeOf(item.node) }] : [],
      facts: [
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
        list: g.items.map((item) => ({ name: item.path.length > 2 && isPath(g) ? `${item.path[0]} → ${item.path[item.path.length - 1]}` : item.name, ref: item.ref, type: typeOf(item.node), onOpen: () => openGuardItem(g, item, true) })),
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
    const line = (l) => ({ name: `${(window.FdaiRights?.is(l.from_id) && tShield(window.FdaiRights.roleKo({ role: l.from_name }), l.from_name)) || l.from_name || "-"} → ${l.to_name || "-"}`, sub: `${l.from_subscription_name || tShield("구독 미확인", "Unknown subscription")} → ${l.to_subscription_name || tShield("구독 미확인", "Unknown subscription")}` });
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
    const scores = (ovData.subscriptions || []).map((s) => s.defense_score_100).filter((n) => Number.isFinite(n));
    guardDrawer({
      title: tShield("점검한 구독", "Subscriptions checked"),
      badge: late || missing || notes.length ? { text: tShield("일부만 점검", "Partly checked"), tone: "human" } : { text: tShield("모두 점검함", "All checked"), tone: "live" },
      summary: [tShield(`구독 ${count(fresh.length)}개의 리소스와 권한을 읽어 점검했습니다.`, `The resources and permissions of ${count(fresh.length)} subscriptions were checked.`), ...notes],
      facts: [
        scores.length ? [tShield("보안 점수 (가장 낮은 구독)", "Security score (lowest subscription)"), tShield(`100점 중 ${Math.min(...scores)}점`, `${Math.min(...scores)} of 100`)] : null,
        [tShield("점검한 리소스", "Resources checked"), Number.isFinite(Number(ovData.total_resources)) ? count(ovData.total_resources) : ""],
        [tShield("수집이 늦은 구독", "Late subscriptions"), tShield(`${count(late)}개`, count(late))],
        [tShield("읽지 못한 구독", "Unread subscriptions"), tShield(`${count(missing)}개`, count(missing))],
      ].filter(Boolean),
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
        sub: drOn ? tShield(`규칙 ${count(rules.length)}개 · 먼저 살펴볼 CVE ${count(cves.length)}개`, `${count(rules.length)} rules · ${count(cves.length)} CVEs to look at first`) : waiting,
        mark: drOn ? { text: tShield("동작 중", "Running"), tone: "live" } : none,
        attr: "dynamic-rules",
        open: (t, self) => guardDrawer({
          title: self.name,
          badge: self.mark,
          summary: drOn ? tShield("새 규칙은 먼저 지켜보기만 하고, 담당자가 승인한 뒤에 사용합니다.", "A new rule only watches first. It is used after a person approves it.") : [waiting + ".", tShield("위협 정보를 받으면 새 규칙과 살펴볼 CVE가 여기에 나옵니다.", "New rules and CVEs appear here once threat information is received.")],
          sections: drOn ? [
            { title: tShield("규칙", "Rules"), count: count(rules.length), list: rules.map((r) => ({ name: tShield(r.title_ko || r.title_en || r.pattern_id, r.title_en || r.pattern_id), badge: { text: ruleState(r)[0], tone: ruleState(r)[1] } })), empty: tShield("새로 만든 규칙이 없습니다.", "No new rules.") },
            { title: tShield("먼저 살펴볼 CVE", "CVEs to look at first"), count: count(cves.length), list: cves.map((c) => ({ name: c })), empty: tShield("없습니다.", "None.") },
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
      sections: found ? [{ title: tShield("문제가 있는 곳", "Where it is"), list: found.items.map((item) => ({ name: item.name, ref: item.ref, type: typeOf(item.node), onOpen: () => openGuardItem(found, item, true) })) }] : [],
      next: found ? { text: pairText(kind?.todo) } : null,
      refs: [[tShield("점검 항목 ID", "Check ID"), sig.id], [tShield("제안된 조치 이름", "Proposed action"), sig.recommended_action_type], [tShield("공격 기법 (MITRE ATT&CK)", "Attack technique (MITRE ATT&CK)"), (sig.mitre_techniques || []).join(", ")], [tShield("원본 설명", "Original text"), kind ? tShield(sig.title_ko || sig.title_en, sig.title_en || sig.title_ko) : ""]],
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
    refresh.setAttribute("data-panel-refresh", "");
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
    if (!window.FdaiParts) return;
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
        host.setAttribute("data-fdai-subscription-shield", pid);
        mountTarget.appendChild(host);
      } else if (pid === "vulnerability-risk" && host.parentElement !== mountTarget) {
        mountTarget.appendChild(host);
      }
      host.className = "fp-stack";
      host.setAttribute("aria-label", tShield("구독 보안 점검", "Subscription security check"));
      // Without its own screen, the whole check stays on the approval screen.
      if (pid === "hil-queue" && !window.fdaiIsPanelDisabled?.("vulnerability-risk")) mountGuardSummary(host);
      else mountGuardView(host);
    });
    syncShieldTabBadge();
  }

  async function refreshAll() {
    // These reads belong to the vulnerability panel; an edition without it answers 403 every time.
    const shieldOff = Boolean(window.fdaiIsPanelDisabled?.("vulnerability-risk"));
    const readShield = (url, key) => (shieldOff ? Promise.resolve(null) : fetchJson(url, key));
    st.loading += 1;
    const [cat, ov, cp, al, hc, dr] = await Promise.all([
      st.catalog ? Promise.resolve(st.catalog) : readShield("/api/v1/subscription-shield/catalog", "cat"),
      readShield("/api/v1/subscription-shield/overview", "ov"),
      readShield("/api/v1/subscription-shield/choke-points", "cp"),
      fetchJson("/api/v1/subscription-shield/inbox-alerts", "al"),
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
    syncShieldTabBadge();
    mountIntoVisiblePanels();
  }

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

  window.addEventListener("fdai:i18n-ready", () => { if (st.loaded) mountIntoVisiblePanels(); });

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", init, { once: true });
  } else {
    init();
  }
})();
