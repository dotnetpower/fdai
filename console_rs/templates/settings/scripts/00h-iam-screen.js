// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/* FDAI Console v1 - Settings: what the people and access screen shows and what its detail drawer says.
 * 04b reads /api/v1/settings/iam and hands the answer over; the buttons drawn here are wired in 02a and 05. */
(function () {
  "use strict";

  const P = window.fdaiPeoplePanels;
  const { t, el, num, data, waiting, failed } = P;
  const byId = (id) => document.getElementById(id);
  const list = (v) => (Array.isArray(v) ? v : []);
  const text = (v) => String(v ?? "").trim();
  const low = (v) => text(v).toLowerCase();
  const people = (n) => t(`${num(n)}명`, num(n));
  const times = (n) => t(`${num(n)}건`, num(n));

  const ROLES = {
    Owner: ["소유자", "Owner", "역할과 운영 정책을 관리하고, 운영 조치를 승인합니다.", "Manages roles and policies, and approves actions."],
    Approver: ["승인자", "Approver", "운영 조치를 승인하고 긴급 중단을 합니다.", "Approves actions and can stop them in an emergency."],
    Contributor: ["엔지니어", "Contributor", "변경 초안과 요청을 만듭니다. 승인은 할 수 없습니다.", "Makes drafts and change requests, but cannot approve."],
    Reader: ["조회자", "Reader", "모든 화면과 이력을 보기만 합니다.", "Only views the screens and the history."],
    Viewer: ["조회자", "Reader", "모든 화면과 이력을 보기만 합니다.", "Only views the screens and the history."],
    Operator: ["운영자", "Operator", "운영 작업을 합니다.", "Works on operations."],
    BreakGlass: ["비상 계정", "Emergency account", "비상시에만 쓰는 계정입니다. 평소 승인은 할 수 없습니다.", "An account for emergencies only. It cannot approve daily work."],
  };
  const roleKey = (raw) => Object.keys(ROLES).find((k) => low(k) === low(raw)) || text(raw);
  const roleName = (raw) => (ROLES[roleKey(raw)] ? t(ROLES[roleKey(raw)][0], ROLES[roleKey(raw)][1]) : text(raw));
  const roleText = (raw) => (ROLES[roleKey(raw)] ? t(ROLES[roleKey(raw)][2], ROLES[roleKey(raw)][3]) : "");

  const AGENTS = {
    odin: ["Odin", "총괄 조정", "Lead Orchestration"], thor: ["Thor", "격리 실행", "Isolated Execution"], forseti: ["Forseti", "정책 판정", "Policy Judgment"],
    huginn: ["Huginn", "원천 수집", "Source Ingestion"], heimdall: ["Heimdall", "이상 감지", "Anomaly Detection"], var: ["Var", "승인 중재", "Approval Mediation"],
    vidar: ["Vidar", "복구 검증", "Recovery Verification"], bragi: ["Bragi", "대화 서술", "Dialogue Narration"], saga: ["Saga", "운영 이력", "Audit Ledger"],
    mimir: ["Mimir", "규칙 관리", "Rule Management"], norns: ["Norns", "회고 학습", "Retrospective Learning"], muninn: ["Muninn", "기억 저장", "Memory Store"],
    njord: ["Njord", "비용 자문", "Cost Advisory"], freyr: ["Freyr", "용량 예측", "Capacity Forecasting"], loki: ["Loki", "카오스 검증", "Chaos Verification"],
  };
  const agentOf = (raw) => AGENTS[low(raw).split(".").pop()];
  const agentJob = (raw) => (agentOf(raw) ? t(agentOf(raw)[1], agentOf(raw)[2]) : "");

  const isId = (v) => /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(text(v));
  const shortId = (v) => (isId(v) ? `${text(v).slice(0, 8)}…${text(v).slice(-4)}` : text(v));
  const when = (v) => P.when(v);

  // Account ID -> name, from every record in the answer. An older record holds only the ID.
  let namesOf = null;
  function names() {
    const d = facts();
    if (namesOf?.d === d) return namesOf.map;
    const map = new Map();
    const add = (id, ...found) => {
      const name = found.map(text).find((v) => v && !isId(v));
      if (isId(id) && name && !map.has(low(id))) map.set(low(id), name);
    };
    [d?.self?.principal, ...list(d?.session_principals)].forEach((p) => add(p?.subject_id, p?.display_name, p?.username));
    list(d?.managed_users).concat(list(d?.revoked_users)).forEach((u) => { add(u.subject_id, u.display_name); add(u.assigned_by, u.assigned_by_name); });
    list(d?.access_requests).concat(list(d?.pending_requests), list(d?.recorded_decisions).map((r) => r.decision || {})).forEach((r) => {
      add(r.requester_subject_id, r.requester_name, r.requester_username);
      add(r.target_subject_id, r.target_name, r.target_username);
      add(r.actor_subject_id, r.actor_name);
    });
    list(d?.pantheon_stewards).forEach((s) => ["primary", "backup", "escalation"].forEach((k) => add(s[k]?.assignee_id, s[k]?.assignee_name)));
    namesOf = { d, map };
    return map;
  }
  // The names in the record come first. An ID alone says that it is one, because nobody knows people by it.
  function nameOf(id, ...recorded) {
    const name = recorded.map(text).find((v) => v && !isId(v)) || names().get(low(id));
    return name || (isId(id) ? t(`이름을 모르는 계정 (${shortId(id)})`, `Account without a name (${shortId(id)})`) : text(id));
  }
  // The email under a name, unless the name already is the email.
  const mailOf = (name, ...found) => found.map(text).find((v) => v.includes("@") && low(v) !== low(name)) || "";

  function scopeName(raw) {
    const s = text(raw);
    if (!s || low(s) === "subscription") return t("구독 전체", "Whole subscription");
    const group = s.match(/\/resourceGroups\/([^/]+)/i)?.[1] || (s.startsWith("/") ? "" : s);
    if (isId(s)) return t(`구독 ${s.slice(0, 8)}`, `Subscription ${s.slice(0, 8)}`);
    return group ? t(`리소스 그룹 ${group}`, `Resource group ${group}`) : s;
  }
  const audit = (id) => ({ label: t("운영 이력", "Audit history"), href: window.fdaiV1Selection?.buildItemUrl ? window.fdaiV1Selection.buildItemUrl("audit", id || null) : "/evidence/audit" });

  function resolveSelfTopRole(principal) {
    if (text(principal?.role)) return roleKey(principal.role);
    const roles = list(principal?.roles).map(roleKey);
    return ["Owner", "Approver", "Contributor", "Reader"].find((r) => roles.includes(r)) || roles[0] || "";
  }

  const answer = () => data("iam");
  const facts = () => answer()?.data || null;
  const storeDown = () => Boolean(answer() && (answer().db_degraded || (answer().db_connected === false && answer().source === "operator-service")));
  // The server leaves out records about other people unless the viewer is an Owner.
  const ownerOnly = () => facts()?.owner_only_hidden === true;
  const OWNER_ONLY = () => t("소유자만 볼 수 있습니다", "Only an Owner can see this");
  const STORE_DOWN = () => ({ title: t("권한 저장소에 연결하지 못했습니다", "The access store could not be reached"), text: t("요청이 없다는 뜻이 아닙니다. 시스템 상태 진단에서 저장소 연결을 확인하세요.", "This does not mean that there is nothing. Check the store in System health.") });

  /* ---------- What the answer says ---------- */

  // One person signs in and also has a role here: that is one row, not two.
  function accounts() {
    const d = facts();
    if (!d) return [];
    const out = list(d.managed_users).map((u) => ({ id: text(u.subject_id), name: nameOf(u.subject_id, u.display_name), role: roleKey(u.role || "Reader"), scope: u.scope, kind: u.principal_kind === "group" ? "group" : "user", managed: u, effective: u.effective === true }));
    list(d.session_principals).forEach((s) => {
      const ids = [low(s.subject_id), low(s.username)].filter(Boolean);
      const known = out.find((a) => a.kind === "user" && ids.includes(low(a.id)));
      if (known) known.session = s;
      else out.unshift({ id: text(s.subject_id || s.username), name: nameOf(s.subject_id, s.display_name, s.username), role: resolveSelfTopRole(s), scope: s.scope, kind: "user", session: s });
    });
    // A saved role only limits. What the signed-in person may do comes with the sign-in.
    const me = d.self?.principal;
    const mine = me && out.find((a) => a.kind === "user" && [low(me.subject_id), low(me.username)].filter(Boolean).includes(low(a.id)));
    if (mine) {
      mine.session = mine.session || me;
      mine.self = true;
      const real = resolveSelfTopRole(me);
      if (real && mine.managed && real !== mine.role) mine.recorded = mine.role;
      mine.role = real || mine.role;
    }
    return out.sort((a, b) => Number(Boolean(b.session)) - Number(Boolean(a.session)));
  }
  const recordedOnly = (a) => (a.effective
    ? t(`${roleName(a.recorded)}까지 허용했지만 Entra의 역할이 더 낮음`, `Up to ${roleName(a.recorded)} is allowed, but the role in Entra is lower`)
    : t(`${roleName(a.recorded)}로 기록했지만 적용되지 않음`, `Recorded as ${roleName(a.recorded)}, not in effect`));
  // What a saved role means for a person whose sign-in this Console does not see right now.
  const limitNote = (a) => {
    if (!a.managed || a.self) return "";
    if (a.effective) return t("최대 이 역할까지 사용", "At most this role");
    return a.kind === "group" ? t("기록만 있음. 그룹의 역할은 Entra에서 정합니다", "Only a record. The role of a group is set in Entra")
      : a.scope && a.scope !== "subscription" ? t("기록만 있음. 리소스 그룹마다 다른 역할은 줄 수 없습니다", "Only a record. A role cannot differ by resource group")
      : t("기록만 있음. 역할을 다시 저장하면 적용됩니다", "Only a record. Save the role again to apply it");
  };
  const roleCell = (a) => {
    const name = roleName(a.role) || t("확인 안 됨", "Not confirmed");
    const note = a.recorded ? recordedOnly(a) : limitNote(a);
    return note ? el("div", "", el("span", "", name), el("div", "cell-muted", note)) : name;
  };
  const accountItem = (a) => `${a.managed ? "user" : "session"}:${a.id}`;
  const accountState = (a) => (a.session ? { text: t("지금 접속 중", "Signed in now"), tone: "live" } : a.kind === "group" ? { text: t("Entra 그룹", "Entra group"), tone: "neutral" } : { text: t("등록됨", "Registered"), tone: "neutral" });
  const accountScope = (a) => (a.session?.subscription_name && !a.managed ? t(`구독 ${a.session.subscription_name}`, `Subscription ${a.session.subscription_name}`) : scopeName(a.scope));

  // The history writes one agent under two names ("Forseti", "fdai.pantheon.forseti").
  function actors() {
    const found = new Map();
    list(facts()?.observed_actors).forEach((a) => {
      const raw = text(a.actor) || "system";
      const agent = agentOf(raw);
      const key = agent ? agent[0] : raw;
      const hit = found.get(key) || { key, agent: Boolean(agent), raws: [], events: 0, last: "" };
      hit.raws.push(raw);
      hit.events += Number(a.events || 0);
      if (text(a.last_seen) > hit.last) hit.last = text(a.last_seen);
      found.set(key, hit);
    });
    return [...found.values()].sort((a, b) => b.events - a.events);
  }
  const actorName = (a) => (a.agent ? a.key : isId(a.key) ? nameOf(a.key) : window.fdaiV1Humanize?.actor && !a.key.includes("@") ? window.fdaiV1Humanize.actor(a.key) : a.key);
  const actorJob = (a) => (a.agent ? agentJob(a.key) : a.key.includes("@") || isId(a.key) ? t("사람 계정", "Account of a person") : t("시스템 계정", "System account"));

  const person = (duty) => (duty?.assignee_id ? nameOf(duty.assignee_id, duty.assignee_name) : "");
  function ownerState(s) {
    if (person(s.primary) && person(s.backup)) return { text: t("충분", "Covered"), tone: "live" };
    if (person(s.primary) || person(s.backup)) return { text: t("한 명뿐", "One person only"), tone: "sre" };
    if (s.no_owner_needed) return { text: t("따로 두지 않음", "None needed"), tone: "neutral" };
    return { text: t("담당자 없음", "No owner"), tone: "neutral" };
  }

  /* ---------- Screen ---------- */

  const badge = (s) => P.parts().badge(s.text, s.tone);
  function button(label, attrs, cls = "") {
    const btn = el("button", `cs-btn cs-btn-sm ${cls}`.trim(), label);
    btn.type = "button";
    Object.entries(attrs).forEach(([k, v]) => btn.setAttribute(k, v));
    return btn;
  }
  function tableRow(id, cells, aliases) {
    const tr = el("tr", "sl-selectable");
    tr.setAttribute("data-sl-item-id", id);
    if (aliases?.length) tr.setAttribute("data-sl-item-aliases", aliases.join("\n"));
    tr.tabIndex = 0;
    tr.append(...cells.map(([content, cls]) => el("td", cls || "", content)));
    return tr;
  }
  const whole = (span, node) => {
    const td = el("td", "", node);
    td.colSpan = span;
    return el("tr", "", td);
  };
  const setText = (id, value) => { const node = byId(id); if (node) node.textContent = value; };
  const actions = (...kids) => el("div", "sl-iam-row-actions", ...kids);

  // What to show instead of rows, or null when there is an answer to draw.
  function instead(rows) {
    if (failed("iam")) return P.parts().failure(failed("iam").error, failed("iam").retry);
    return waiting("iam") ? P.parts().loading(rows) : null;
  }

  function goTab(key) {
    document.querySelector(`[data-iam-subtab="iam-${key}"]`)?.click();
  }

  function drawFigures() {
    const d = facts(), wait = waiting("iam");
    const me = d?.self?.principal;
    const all = accounts();
    const online = all.filter((a) => a.session).length;
    const pending = list(d?.pending_requests).length;
    const stewards = list(d?.pantheon_stewards);
    const without = stewards.filter((s) => !person(s.primary) && !s.no_owner_needed).length;
    const mine = all.find((a) => a.session && [low(me?.subject_id), low(me?.username)].includes(low(a.session.subject_id || a.session.username)) || [low(me?.subject_id), low(me?.username)].includes(low(a.id)));
    const role = me ? resolveSelfTopRole(me) : "";
    P.figures("slIamFigures", [
      { label: t("내 역할", "My role"), loading: wait, value: role ? roleName(role) : "", note: mine?.recorded ? recordedOnly(mine) : me ? shortId(me.username || me.display_name || me.subject_id) : "", onOpen: mine ? (trigger) => openItem(accountItem(mine), trigger) : undefined },
      { label: t("사용자와 그룹", "People and groups"), loading: wait, value: d && !storeDown() && !ownerOnly() ? all.length : "", unit: t("개", ""), note: !d ? "" : ownerOnly() ? OWNER_ONLY() : t(`지금 접속 ${people(online)}`, `${people(online)} signed in now`), onOpen: d ? () => goTab("actors") : undefined },
      { label: t("검토할 권한 요청", "Requests to review"), loading: wait, value: d && !storeDown() && !ownerOnly() ? pending : "", unit: t("건", ""), alert: pending > 0, note: !d ? "" : ownerOnly() ? OWNER_ONLY() : pending ? t("승인하거나 반려해 주세요", "Approve or decline them") : t("기다리는 요청 없음", "Nothing is waiting"), onOpen: d ? () => goTab("requests") : undefined },
      { label: t("담당자 없는 에이전트", "Agents without an owner"), loading: wait, value: stewards.length ? `${without} / ${stewards.length}` : "", note: !stewards.length ? "" : without ? t("책임지는 사람을 적어 둘 수 있습니다", "You can record who is responsible") : t("모두 담당자가 있음", "All have an owner"), onOpen: stewards.length ? () => goTab("assignments") : undefined },
    ]);
  }

  // Roles that the answer has and the list lacks, so that every row can be found with the filter.
  function drawRoleFilter(rows) {
    const select = byId("slIamRoleFilter");
    rows.map((a) => (a.role === "Viewer" ? "Reader" : a.role)).filter(Boolean).forEach((role) => {
      if (!select || [...select.options].some((o) => o.value === role)) return;
      const option = el("option", "", roleName(role));
      option.value = role;
      select.append(option);
    });
  }

  function drawAccounts() {
    const body = byId("slIamUserTbody");
    if (!body) return;
    const other = instead(2);
    setText("slIamUsersTitle", "");
    if (other) return void body.replaceChildren(whole(5, other));
    const rows = accounts();
    if (!rows.length) return void body.replaceChildren(whole(5, storeDown() ? P.parts().state("error", STORE_DOWN()) : P.parts().state("empty", { title: t("등록된 사람이 없습니다", "Nobody is registered"), text: t("'역할 부여'로 첫 사람을 등록하세요.", "Register the first person with 'Give a role'.") })));
    setText("slIamUsersTitle", ownerOnly() ? "" : P.count(rows.length));
    drawRoleFilter(rows);
    body.replaceChildren(...rows.map((a) => {
      // Nobody changes the own role: an Owner could not take it back.
      const tools = a.self ? el("span", "cell-muted", t("다른 소유자만 변경", "Only another Owner")) : actions(button(a.managed ? t("역할 변경", "Change role") : t("역할 등록", "Register role"), { "data-iam-quick-assign-user": a.managed ? a.id : text(a.session.username) || a.id, "data-iam-quick-name": a.name, "data-iam-quick-kind": a.kind, "data-iam-quick-role": a.role }));
      if (a.managed && !a.self) tools.append(button(t("회수", "Remove"), { "data-iam-revoke-user": a.id, "data-iam-revoke-name": a.name, "data-iam-revoke-role": a.role }, "sl-iam-row-revoke"));
      const tr = tableRow(accountItem(a), [[a.name, "cell-strong"], [roleCell(a)], [accountScope(a), "cell-muted"], [badge(accountState(a))], [tools]], [`user:${a.id}`, `session:${a.id}`]);
      tr.setAttribute("data-iam-role", a.role);
      if (a.session) tr.setAttribute("data-iam-session", "1");
      return tr;
    }));
  }

  function drawActors() {
    const body = byId("slIamActorTbody");
    if (!body) return;
    const other = instead(3);
    const total = facts()?.audit_log_total;
    setText("slIamAuditTotal", total == null || storeDown() ? "" : t(`운영 이력 ${times(total)}`, `${times(total)} records in the audit history`));
    if (other) return void body.replaceChildren(whole(5, other));
    const rows = actors();
    if (!rows.length) return void body.replaceChildren(whole(5, storeDown() ? P.parts().state("error", STORE_DOWN()) : ownerOnly() ? P.parts().state("empty", { title: OWNER_ONLY() }) : P.parts().state("empty", { title: t("아직 활동 기록이 없습니다", "No activity was recorded yet") })));
    body.replaceChildren(...rows.map((a) => {
      const assign = a.agent
        ? button(t("담당자 배정", "Assign an owner"), { "data-iam-quick-assign-steward": a.key })
        : button(t("역할 부여", "Give a role"), { "data-iam-quick-assign-user": a.raws[0], "data-iam-quick-name": actorName(a), "data-iam-quick-kind": "user", "data-iam-quick-role": "Approver" });
      return tableRow(`actor:${a.raws[0]}`, [[actorName(a), "cell-strong"], [actorJob(a), "cell-muted"], [num(a.events), "cell-num"], [when(a.last) || "-", "cell-muted"], [actions(assign)]], a.raws.slice(1).map((r) => `actor:${r}`));
    }));
  }

  function drawStewards() {
    const body = byId("slIamStewardTbody");
    if (!body) return;
    const other = instead(4);
    setText("slIamStewardCoverageSummary", "");
    if (other) return void body.replaceChildren(whole(6, other));
    const rows = list(facts()?.pantheon_stewards);
    if (!rows.length) return void body.replaceChildren(whole(6, P.parts().state("empty", { title: ownerOnly() ? OWNER_ONLY() : t("담당자 정보가 없습니다", "There is no owner information") })));
    const owned = rows.filter((s) => person(s.primary)).length;
    setText("slIamStewardCoverageSummary", t(`${rows.length}개 중 ${owned}개 배정`, `${owned} of ${rows.length} assigned`));
    const none = () => t("없음", "None");
    body.replaceChildren(...rows.map((s) => {
      const agent = text(s.agent);
      const tools = actions(button(t("배정", "Assign"), { "data-iam-quick-assign-steward": agent }));
      const mine = ["primary", "backup", "escalation"].find((k) => s[k]?.source === "console-assignment");
      if (mine) tools.append(button(t("해제", "Remove"), { "data-iam-revoke-steward": agent, "data-iam-revoke-duty": mine }, "sl-iam-row-revoke"));
      const name = el("span", "sl-two-line", el("strong", "", agent), el("small", "", agentJob(agent)));
      return tableRow(`steward:${agent}`, [[name], ...["primary", "backup", "escalation"].map((k) => [person(s[k]) || none(), person(s[k]) ? "" : "cell-muted"]), [badge(ownerState(s))], [tools]]);
    }));
  }

  /* ---------- Access requests ---------- */

  const DEFAULT_REASON = "Self-service Reader access request submitted from Console sign-in gate.";
  const reasonOf = (r) => (text(r.reason) === DEFAULT_REASON ? t("로그인 화면에서 직접 보낸 조회 권한 요청입니다.", "Sent from the sign-in page to view the Console.") : text(r.reason));
  function readRequest(r) {
    const me = low(r.actor_subject_id || facts()?.self?.principal?.subject_id);
    const target = text(r.target_subject_id), requester = text(r.requester_subject_id);
    const own = Boolean(r.self_owned) || Boolean(me && [low(target), low(requester)].includes(me));
    const same = Boolean(target && low(target) === low(requester));
    const who = target || requester ? nameOf(target || requester, r.target_name, r.target_username) : t("이름 없음", "Unnamed");
    const by = requester ? nameOf(requester, r.requester_name, r.requester_username) : "";
    return {
      id: text(r.request_id || r.id), role: roleKey(r.requested_role || r.role || "Reader"), target, requester, own,
      who, same, mail: mailOf(who, r.target_username, target),
      by: same ? t("본인", "Themselves") : by, byMail: same ? "" : mailOf(by, r.requester_username, requester),
      from: low(r.source) === "console-access-gate" || text(r.request_id).startsWith("req-iam-self-") ? t("로그인 화면", "Sign-in page") : t("콘솔", "Console"),
      scope: scopeName(r.scope), at: when(r.created_at), reason: reasonOf(r),
      actor: text(r.actor_subject_id || facts()?.self?.principal?.subject_id) || "console-v1-operator",
      state: own ? { text: t("내 요청", "Your own request"), tone: "neutral" } : { text: t("검토 대기", "Waiting for review"), tone: "human" },
    };
  }

  // The chosen text becomes the recorded reason.
  function presets(r) {
    const role = roleName(r.role);
    return [
      ["approve", t("신원과 필요 범위 확인", "Identity and need checked"), t(`대상 계정의 신원과 최소 권한 범위를 확인하여 ${role} 권한을 승인합니다.`, `Approved the ${role} role after checking the identity and the least scope needed.`)],
      r.role === "Reader"
        ? ["approve", t("조회 업무에 필요", "Needed to view"), t("운영 현황 조회 업무에 필요하여 조회자 권한을 승인합니다.", "Approved the Reader role because the work needs a view of operations.")]
        : ["approve", t("당직 업무에 필요", "Needed on call"), t(`당직과 운영 대응에 필요하여 ${role} 권한을 승인합니다.`, `Approved the ${role} role because on-call work needs it.`)],
      ["reject", t("필요보다 넓은 권한", "More than needed"), t("현재 업무에 필요한 범위보다 넓어 권한 요청을 반려합니다.", "Declined because the request is wider than the current work needs.")],
      ["reject", t("이유나 범위 보완", "Reason or scope unclear"), t("요청 이유와 범위를 구체적으로 보완한 뒤 다시 요청해 주세요.", "Declined. Please send it again with a clearer reason and scope.")],
    ];
  }

  function requestCard(raw) {
    const r = readRequest(raw);
    const box = el("article", "sl-iam-req-card sl-selectable");
    Object.entries({ "data-iam-req": r.id, "data-iam-role": r.role, "data-sl-item-id": `iam-req:${r.id}`, "data-iam-actor": r.actor, "data-iam-requester": r.requester, "data-iam-target": r.target }).forEach(([k, v]) => { if (v) box.setAttribute(k, v); });
    box.tabIndex = 0;
    const mark = badge(r.state);
    mark.setAttribute("data-iam-req-badge", "");
    box.append(el("div", "sl-iam-req-top", el("div", "sl-iam-req-headline", el("strong", "sl-iam-req-subject", r.who), el("span", "sl-iam-role-pill", roleName(r.role))), mark));
    box.append(el("p", "sl-soft", [r.mail, r.same ? t("본인이 요청", "Asked for themselves") : r.by && t(`요청한 사람 ${r.by}`, `Requested by ${r.by}`), r.scope, r.from, r.at].filter(Boolean).join(" · ")));
    box.append(el("p", "sl-req-reason", r.reason || t("이유를 적지 않았습니다.", "No reason was given.")));
    if (r.own) {
      box.append(el("p", "sl-soft", t("본인 요청은 본인이 처리할 수 없습니다. 다른 소유자에게 검토를 부탁하세요.", "You cannot decide on your own request. Ask another Owner to review it.")));
      return box;
    }
    const chips = el("div", "sl-iam-quick-row", ...presets(r).map(([kind, label, reason]) => {
      const chip = el("button", "sl-iam-chip", label);
      chip.type = "button";
      Object.entries({ "data-iam-quick-reason": r.id, "data-iam-quick-kind": kind, "data-iam-quick-text": reason }).forEach(([k, v]) => chip.setAttribute(k, v));
      return chip;
    }));
    const input = el("input", "cs-input");
    const hintId = `slIamHint_${r.id.replace(/[^a-zA-Z0-9_-]/g, "_")}`;
    input.type = "text";
    input.maxLength = 500;
    input.placeholder = t("검토 이유 (선택)", "Reason for the decision (optional)");
    input.setAttribute("data-iam-reason", r.id);
    input.setAttribute("aria-describedby", hintId);
    input.setAttribute("aria-label", t(`${r.who} 요청의 검토 이유 (선택)`, `Reason for the decision on ${r.who} (optional)`));
    const hint = el("span", "sl-soft", t("반려할 때 이유를 적으면 요청한 사람에게 도움이 됩니다.", "When you decline, a reason helps the person who asked."));
    hint.id = hintId;
    const decide = (decision, label, cls) => button(label, { "data-iam-decide": decision, "data-iam-id": r.id, "data-action-risk": "write" }, cls);
    const host = el("div", "sl-iam-confirm-host");
    host.setAttribute("data-iam-confirm-host", r.id);
    box.append(el("div", "sl-iam-review-zone", chips, input, el("div", "sl-iam-action-bar", hint, el("div", "toolbar-inline", decide("reject", t("반려", "Decline"), "sl-iam-btn-reject"), decide("approve", t("승인", "Approve"), "cs-btn-accent sl-iam-btn-approve"))), host));
    return box;
  }

  function drawRequests() {
    const box = byId("slIamInboxList");
    if (!box) return;
    const rows = list(facts()?.pending_requests);
    const tab = byId("slIamReqTabCount");
    if (tab) {
      tab.hidden = !(rows.length || storeDown());
      tab.textContent = storeDown() ? "!" : String(rows.length);
      tab.classList.toggle("is-warn", storeDown());
    }
    setText("slIamPendingCount", rows.length ? times(rows.length) : "");
    const other = instead(2);
    if (other) return void box.replaceChildren(other);
    if (storeDown()) return void box.replaceChildren(P.parts().state("error", STORE_DOWN()));
    if (ownerOnly()) return void box.replaceChildren(P.parts().state("empty", { title: OWNER_ONLY(), text: t("요청한 사람과 이유는 소유자에게만 보입니다.", "Who asked and why is shown to Owners only.") }));
    if (!rows.length) return void box.replaceChildren(P.parts().state("empty", { title: t("검토할 요청이 없습니다", "There is nothing to review") }));
    // A redraw keeps the reasons that someone is typing.
    const typed = new Map([...box.querySelectorAll("[data-iam-reason]")].map((i) => [i.getAttribute("data-iam-reason"), i.value]).filter(([, v]) => v));
    box.replaceChildren(...rows.map(requestCard));
    box.querySelectorAll("[data-iam-reason]").forEach((input) => {
      const value = typed.get(input.getAttribute("data-iam-reason"));
      if (!value) return;
      input.value = value;
      input.dispatchEvent(new Event("input", { bubbles: true }));
    });
  }

  function readDecision(rec) {
    const d = rec.decision || {};
    const ok = d.decision === "approve";
    return { id: text(d.request_id || rec.key), ok, who: nameOf(d.target_subject_id, d.target_name, d.target_username), target: text(d.target_subject_id), by: nameOf(d.actor_subject_id, d.actor_name), actor: text(d.actor_subject_id), at: when(rec.recorded_at), reason: text(d.reason), state: ok ? { text: t("승인", "Approved"), tone: "live" } : { text: t("반려", "Declined"), tone: "neutral" } };
  }

  function drawHistory() {
    const box = byId("slIamHistoryList");
    if (!box) return;
    const rows = list(facts()?.recorded_decisions).map(readDecision);
    setText("slIamHistoryCount", rows.length ? times(rows.length) : "");
    const other = instead(2);
    if (other) return void box.replaceChildren(other);
    if (storeDown() || ownerOnly() || !rows.length) return void box.replaceChildren(P.parts().state(storeDown() ? "error" : "empty", storeDown() ? STORE_DOWN() : { title: ownerOnly() ? OWNER_ONLY() : t("처리한 요청이 없습니다", "No request was decided yet") }));
    const node = P.parts().list(rows.map((r) => ({ badge: badge(r.state), title: r.who || r.id, sub: [t(`검토한 사람 ${r.by || "-"}`, `Reviewed by ${r.by || "-"}`), r.reason].filter(Boolean).join(" · "), end: r.at, onOpen: (trigger) => openItem(`iam-req:${r.id}`, trigger) })));
    node.querySelectorAll(".fp-row").forEach((row, i) => row.setAttribute("data-sl-item-id", `iam-req:${rows[i].id}`));
    box.replaceChildren(node);
  }

  function draw() {
    const f = failed("iam");
    P.notice("slIamBadge", f ? t("권한 정보를 불러오지 못했습니다. 지금은 바꿀 수 없습니다.", "The access information could not be loaded. It cannot be changed now.") : storeDown() ? t("권한 저장소에 연결하지 못했습니다. 사람과 요청이 빠져 있을 수 있습니다.", "The access store could not be reached. People and requests may be missing.") : "");
    drawFigures();
    drawAccounts();
    drawActors();
    drawStewards();
    drawRequests();
    drawHistory();
    const ready = facts()?.assignment_readiness;
    setText("slIamStewardReadiness", ready?.cases_total ? t(`인수인계 ${times(ready.cases_total)}`, `${times(ready.cases_total)} handovers`) : "");
    window.dispatchEvent(new CustomEvent("fdai:iam-drawn")); // the filters in 02a run again
    window.fdaiSettingsDeploymentIdentities?.redraw?.();
  }

  /* ---------- Detail drawer ---------- */

  // Presses the button of the row behind the drawer.
  const press = (selector) => () => {
    P.parts().drawer.close();
    document.querySelector(selector)?.click();
  };
  const q = (v) => String(v).replace(/["\\]/g, "\\$&");

  // A change that is possible although nothing has to be done. "지금 할 일" has no button then.
  const change = (...links) => (links.length ? [{ title: t("바꾸기", "Change"), node: el("div", "toolbar-inline sl-wrap", ...links.map((l) => P.parts().button(l))) }] : []);

  function describeAccount(id) {
    const a = accounts().find((x) => [low(x.id), low(x.session?.username)].includes(id));
    if (!a) return null;
    const u = a.managed;
    const method = a.session ? (a.session.auth_source === "azure-cli" ? t("Azure CLI 로그인", "Azure CLI sign-in") : t("Entra ID 로그인", "Entra ID sign-in")) : "";
    const notHere = t("콘솔에서 배정한 역할이 아님", "the role was not given in the Console");
    const access = facts()?.human_access_enabled;
    return {
      title: a.name,
      badge: accountState(a),
      meta: a.kind === "group" ? t("Entra 보안 그룹", "Entra security group") : t("사람 계정", "Account of a person"),
      summary: a.role ? t(`${roleName(a.role)} 역할입니다. ${roleText(a.role)}`, `Has the ${roleName(a.role)} role. ${roleText(a.role)}`) : t("역할을 확인하지 못했습니다.", "The role could not be confirmed."),
      facts: [
        [t("역할", "Role"), roleName(a.role), t("로그인 정보에 역할이 없음", "the sign-in carries no role")],
        ...(a.recorded ? [[t("기록한 역할", "Recorded role"), recordedOnly(a)]] : []),
        ...(limitNote(a) ? [[t("적용", "Effect"), limitNote(a)]] : []),
        [t("범위", "Scope"), accountScope(a)],
        [t("로그인 방법", "Sign-in"), method, t("지금 접속하지 않음", "not signed in now")],
        [t("역할을 준 사람", "Given by"), u ? nameOf(u.assigned_by, u.assigned_by_name) : "", u ? t("기록되지 않음", "not recorded") : notHere],
        [t("바뀐 시각", "Changed"), when(u?.updated_at), u ? t("기록되지 않음", "not recorded") : notHere],
        [t("준 이유", "Reason"), text(u?.justification), u ? t("적지 않음", "none given") : notHere],
        ...(a.session ? [[t("사람의 콘솔 사용", "Console use by people"), access == null ? "" : access ? t("켜짐", "On") : t("꺼짐", "Off"), t("설정을 읽지 못함", "the setting was not read")]] : []),
      ],
      next: { text: a.self ? t("할 일은 없습니다. 내 역할은 다른 소유자만 바꿀 수 있습니다.", "Nothing needs to be done. Only another Owner can change your role.") : t("할 일은 없습니다. 역할을 낮추거나 회수하면 바로 적용됩니다.", "Nothing needs to be done. A lower or removed role applies at once."), links: [audit(text(a.session?.username) || a.id)] },
      sections: a.self ? [] : change({ label: u ? t("역할 변경", "Change role") : t("역할 등록", "Register role"), onClick: press(`#slIamUserTbody [data-sl-item-id="${q(accountItem(a))}"] [data-iam-quick-assign-user]`) }, ...(u ? [{ label: t("역할 회수", "Remove the role"), onClick: press(`#slIamUserTbody [data-sl-item-id="${q(accountItem(a))}"] [data-iam-revoke-user]`) }] : [])),
      refs: [[t("계정 ID", "Account ID"), a.id], [t("테넌트 ID", "Tenant ID"), a.session?.tenant_id]],
      context: { entity_kind: "setting", actor: a.name },
    };
  }

  function describeActor(id) {
    const a = actors().find((x) => x.raws.some((r) => low(r) === id) || low(x.key) === id);
    if (!a) return null;
    const s = a.agent ? list(facts()?.pantheon_stewards).find((x) => text(x.agent) === a.key) : null;
    const nobody = t("배정하지 않음", "nobody is assigned");
    const open = a.agent && !person(s?.primary) && !s?.no_owner_needed;
    const offer = a.agent ? [{ label: t("담당자 배정", "Assign an owner"), onClick: press(`#slIamActorTbody [data-iam-quick-assign-steward="${q(a.key)}"]`) }] : isId(a.key) || a.key.includes("@") ? [{ label: t("역할 부여", "Give a role"), onClick: press(`#slIamActorTbody [data-iam-quick-assign-user="${q(a.raws[0])}"]`) }] : [];
    return {
      title: actorName(a),
      badge: { text: a.agent ? t("에이전트", "Agent") : actorJob(a), tone: "neutral" },
      meta: actorJob(a),
      summary: t(`운영 이력에 ${times(a.events)}을 남겼습니다.`, `Left ${times(a.events)} records in the audit history.`),
      facts: [
        [t("남긴 기록", "Records"), times(a.events)],
        [t("마지막 활동", "Last activity"), when(a.last), t("시각이 기록되지 않음", "no time was recorded")],
        ...(a.agent ? [[t("주 담당", "Main owner"), person(s?.primary), nobody], [t("예비 담당", "Backup owner"), person(s?.backup), nobody]] : []),
      ],
      next: { text: open ? t("책임지는 사람을 적어 두세요. 알림이 가거나 권한이 생기지는 않습니다.", "Record who is responsible. This sends no alerts and gives no permission.") : t("할 일은 없습니다.", "Nothing needs to be done."), links: [...(open ? offer : []), audit(a.raws[0]), ...(a.agent ? [{ label: t("에이전트 상태", "Agent status"), href: "/agents" }] : [])] },
      sections: open ? [] : change(...offer),
      refs: [[t("이력에 적힌 이름", "Name in the history"), a.raws.join(", ")]],
      context: { entity_kind: a.agent ? "agent" : "setting", actor: a.raws[0] },
    };
  }

  function describeSteward(id) {
    const s = list(facts()?.pantheon_stewards).find((x) => low(x.agent) === id);
    if (!s) return null;
    const agent = text(s.agent);
    const state = ownerState(s);
    const nobody = t("배정하지 않음", "nobody is assigned");
    const missing = [!person(s.primary) && t("주 담당", "main owner"), !person(s.backup) && t("예비 담당", "backup owner")].filter(Boolean);
    const open = missing.length > 0 && !s.no_owner_needed;
    const assign = { label: t("담당자 배정", "Assign an owner"), onClick: press(`#slIamStewardTbody [data-iam-quick-assign-steward="${q(agent)}"]`) };
    return {
      title: agent,
      badge: state,
      meta: [t("에이전트 담당자", "Agent owner"), agentJob(agent)].filter(Boolean).join(" · "),
      summary: !missing.length ? t("주 담당과 예비 담당이 모두 있습니다.", "Both the main and the backup owner are set.") : missing.length === 2 ? s.no_owner_needed ? t("담당자를 따로 두지 않는 에이전트입니다.", "This agent needs no owner of its own.") : t("책임지는 사람이 정해지지 않았습니다.", "Nobody is recorded as responsible.") : t(`${missing[0]}이 정해지지 않았습니다.`, `There is no ${missing[0]}.`),
      facts: [
        [t("주 담당", "Main owner"), person(s.primary), nobody],
        [t("예비 담당", "Backup owner"), person(s.backup), nobody],
        [t("상위 보고 대상", "Next contact"), person(s.escalation), nobody],
      ],
      next: { text: open ? t("책임지는 사람을 적어 두세요. 알림이 가거나 권한이 생기지는 않습니다.", "Record who is responsible. This sends no alerts and gives no permission.") : t("할 일은 없습니다.", "Nothing needs to be done."), links: [...(open ? [assign] : []), audit(agent)] },
      sections: open ? [] : change(assign),
      refs: ["primary", "backup", "escalation"].filter((k) => s[k]?.assignee_id && s[k].assignee_name).map((k) => [t({ primary: "주 담당 ID", backup: "예비 담당 ID", escalation: "상위 보고 대상 ID" }[k], { primary: "Main owner ID", backup: "Backup owner ID", escalation: "Next contact ID" }[k]), s[k].assignee_id]),
      context: { entity_kind: "agent", actor: agent },
    };
  }

  function describeRequest(id) {
    const raw = list(facts()?.pending_requests).find((r) => low(r.request_id || r.id) === id);
    if (raw) {
      const r = readRequest(raw);
      return {
        title: r.who,
        badge: r.state,
        meta: t(`${roleName(r.role)} 권한 요청`, `Request for the ${roleName(r.role)} role`),
        summary: r.reason || t("요청 이유를 적지 않았습니다.", "No reason was given."),
        facts: [
          [t("요청한 역할", "Role"), roleName(r.role)],
          [t("이 역할이 하는 일", "What it can do"), roleText(r.role)],
          [t("범위", "Scope"), r.scope],
          ...(r.mail ? [[t("이메일", "Email"), r.mail]] : []),
          [t("요청한 사람", "Requested by"), [r.by, r.byMail].filter(Boolean).join(" · "), t("기록되지 않음", "not recorded")],
          [t("요청한 곳", "Sent from"), r.from],
          [t("요청한 시각", "Requested at"), r.at, t("기록되지 않음", "not recorded")],
        ],
        next: r.own ? { text: t("다른 소유자에게 검토를 부탁하세요.", "Ask another Owner to review it."), links: [audit(r.id)] } : { text: t("누구인지와 필요한 역할이 맞는지 확인하고 승인하거나 반려하세요.", "Check who it is and whether the role fits, then approve or decline."), links: [{ label: t("검토하기", "Review it"), onClick: () => { P.parts().drawer.close(); byId("slIamInboxList")?.querySelector(`[data-iam-reason="${q(r.id)}"]`)?.focus(); } }, audit(r.id)] },
        refs: [[t("요청 ID", "Request ID"), r.id], [t("대상 계정 ID", "Account ID"), r.target], [t("요청자 계정 ID", "Requester ID"), r.requester]],
        context: { entity_kind: "change_request", actor: r.requester || r.target },
      };
    }
    const rec = list(facts()?.recorded_decisions).map(readDecision).find((r) => low(r.id) === id);
    if (!rec) return null;
    return {
      title: rec.who || rec.id,
      badge: rec.state,
      meta: t("처리한 권한 요청", "Decided access request"),
      summary: rec.reason || t("검토한 사람이 이유를 적지 않았습니다.", "The reviewer gave no reason."),
      facts: [
        [t("결과", "Decision"), rec.state.text],
        [t("검토한 사람", "Reviewed by"), rec.by, t("기록되지 않음", "not recorded")],
        [t("처리한 시각", "Decided at"), rec.at, t("기록되지 않음", "not recorded")],
      ],
      next: rec.ok ? { text: t("Entra ID에서 이 사람에게 앱 역할이 있어야 로그인할 수 있습니다.", "The person can sign in once the app role is assigned in Entra ID."), links: [...(rec.target ? [{ label: t("계정 ID 복사", "Copy the account ID"), onClick: () => copy(rec.target) }] : []), { label: t("Azure 권한 보기", "Azure permissions"), onClick: () => { P.parts().drawer.close(); goTab("azure"); } }, audit(rec.id)] } : { text: t("할 일은 없습니다.", "Nothing needs to be done."), links: [audit(rec.id)] },
      refs: [[t("요청 ID", "Request ID"), rec.id], [t("대상 계정 ID", "Account ID"), rec.target], [t("검토자 계정 ID", "Reviewer ID"), rec.actor]],
      context: { entity_kind: "change_request", actor: rec.actor },
    };
  }

  async function copy(value) {
    let ok = false;
    try { await navigator.clipboard.writeText(value); ok = true; } catch (_e) { /* told below */ }
    window.fdaiAnnounce?.(ok ? t("복사했습니다", "Copied") : t("복사하지 못했습니다", "Could not copy"));
    return ok;
  }

  const groups = () => list(answer()?.azure_iam_groups?.groups).concat(list(facts()?.iam?.azure_iam_groups?.groups));
  function describeGroup(id, row) {
    const g = groups().find((x) => x.id === id);
    const cells = [...(row?.cells || [])].map((c) => c.textContent.trim());
    if (!cells.length) return null;
    const unread = t("등급 정의를 읽지 못함", "the definition was not read");
    return {
      title: cells[0],
      badge: g ? (g.allows_write ? { text: t("변경 가능", "Can change"), tone: "sre" } : { text: t("읽기만", "Read only"), tone: "live" }) : undefined,
      meta: t("Azure 권한 등급", "Azure permission level"),
      summary: cells[1],
      facts: [
        [t("쓰는 에이전트", "Used by"), cells[2]],
        [t("범위", "Scope"), cells[3]],
        [t("허용한 작업", "Allowed operations"), g ? P.count(list(g.actions).length + list(g.data_actions).length) : "", unread],
        [t("막은 작업", "Blocked operations"), g ? P.count(list(g.not_actions).length + list(g.not_data_actions).length) : "", unread],
        [t("운영 환경에서 사용", "In production"), g ? (g.default_production_eligible ? t("가능", "Allowed") : t("불가", "Not allowed")) : "", unread],
      ],
      next: { text: t("할 일은 없습니다.", "Nothing needs to be done."), links: [{ label: t("관제 범위", "Monitoring scope"), href: "/settings/scope" }, audit()] },
      refs: [[t("Azure 역할 이름", "Azure role name"), g?.role_name_template], [t("허용한 작업", "Allowed operations"), list(g?.actions).join(", ")], [t("막은 작업", "Blocked operations"), list(g?.not_actions).join(", ")]],
    };
  }

  function describeHumanRole(id, row) {
    const cells = [...(row?.cells || [])].map((c) => c.textContent.trim());
    if (!cells.length) return null;
    const role = { readers: "Reader", contributors: "Contributor", approvers: "Approver", owners: "Owner", "break-glass": "BreakGlass" }[id];
    return {
      title: cells[0],
      badge: { text: cells[3], tone: ["approvers", "owners"].includes(id) ? "live" : "neutral" },
      meta: t("사람 역할", "Role of a person"),
      summary: roleText(role),
      facts: [[t("Entra 그룹", "Entra group"), cells[1]], [t("권장 Azure 권한", "Suggested Azure permission"), cells[2]], [t("승인", "Approvals"), cells[3]]],
      next: { text: t("이 역할을 주려면 Entra에서 위 그룹에 사람을 넣으세요.", "To give this role, add the person to the group above in Entra."), links: [{ label: t("관제 범위", "Monitoring scope"), href: "/settings/scope" }, audit()] },
    };
  }

  function describeRule(id) {
    const on = { text: t("항상 켜짐", "Always on"), tone: "live" };
    const meta = t("끌 수 없는 안전 규칙", "Safety rule that cannot be turned off");
    if (id === "approver-executor-split") return { title: t("승인하는 사람과 실행하는 계정 분리", "Approving and running are separate"), badge: on, meta, summary: t("사람이 승인하고 실행은 격리된 계정이 하므로, 한 계정만으로는 운영 환경을 바꿀 수 없습니다.", "A person approves and an isolated account runs the action, so no single account can change production."), next: null };
    if (id === "no-self-approval") return { title: t("본인 요청은 본인이 승인할 수 없음", "Nobody approves their own request"), badge: on, meta, summary: t("권한이나 조치를 요청한 사람은 그 요청을 승인할 수 없습니다. 화면과 서버에서 모두 막습니다.", "Whoever asks for access or an action cannot approve it. The screen and the server both block it."), next: null };
    return null;
  }

  function describe(itemId, row) {
    const [, kind, id] = /^([a-z-]+):(.+)$/i.exec(low(itemId)) || [];
    if (!kind) return null;
    if (kind === "user" || kind === "session") return describeAccount(id);
    if (kind === "actor") return describeActor(id);
    if (kind === "steward") return describeSteward(id);
    if (kind === "iam-req") return describeRequest(id);
    if (kind === "azure-group") return describeGroup(id, row || document.querySelector(`[data-sl-item-id="${q(itemId)}"]`));
    if (kind === "human-role") return describeHumanRole(id, row || document.querySelector(`[data-sl-item-id="${q(itemId)}"]`));
    if (kind === "iam-policy") return describeRule(id);
    return window.fdaiSettingsDeploymentIdentities?.describe?.(itemId) || null;
  }

  function openItem(id, trigger) {
    const view = describe(id);
    if (view) P.parts().drawer.open({ id, ...view }, trigger);
  }

  P.screen("settings-iam", { sources: ["iam"], draw, describe });
})();
