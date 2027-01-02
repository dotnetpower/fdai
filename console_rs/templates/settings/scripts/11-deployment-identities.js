// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/* FDAI Console v1 - Settings: the Azure accounts that FDAI uses, compared with what they should have.
 * Missing permissions and those that are not needed open the setup window, where an Owner changes them
 * with their own Azure sign-in. */
(function () {
  "use strict";

  const P = window.fdaiPeoplePanels;
  const { t, el, num } = P;
  const byId = (id) => document.getElementById(id);
  const list = (v) => (Array.isArray(v) ? v : []);
  const FEW = 10;
  const COLUMNS = 6;
  const state = { mode: "live", category: "all", statusFilter: "all", subscriptionId: "all", query: "", payload: null, error: null, all: false, abort: null };
  const isEn = () => (document.documentElement.lang || "").toLowerCase().startsWith("en");
  const badge = (s) => P.parts().badge(s.text, s.tone);
  const setText = (id, value) => { const node = byId(id); if (node) node.textContent = value; };

  async function copyText(text) {
    const clean = String(text || "").trim();
    let ok = false;
    try { await navigator.clipboard.writeText(clean); ok = Boolean(clean); } catch (_e) { /* told below */ }
    window.fdaiAnnounce?.(ok ? t("복사했습니다", "Copied") : t("복사하지 못했습니다", "Could not copy"));
    return ok;
  }

  /* ---------- Words ---------- */

  // rank: what needs a look comes first.
  function statusOf(code) {
    return {
      over_privileged: { rank: 0, tone: "sec", text: t("금지된 권한 있음", "Forbidden permission") },
      missing_roles: { rank: 1, tone: "sre", text: t("필요한 권한 없음", "Permission missing") },
      scope_escalated: { rank: 2, tone: "sre", text: t("범위가 너무 넓음", "Scope too wide") },
      unexpected_roles: { rank: 3, tone: "sre", text: t("설계에 없는 권한", "Not in the design") },
      verified: { rank: 4, tone: "live", text: t("설계와 같음", "Matches the design") },
      no_identity_required: { rank: 5, tone: "live", text: t("권한이 필요 없음", "Needs no permission") },
      not_deployed: { rank: 7, tone: "neutral", text: t("배포 안 됨", "Not deployed") },
    }[code] || { rank: 6, tone: "neutral", text: t("미측정", "Not measured") };
  }
  const diffOf = (code) => ({
    satisfied: { text: t("있음", "Granted"), tone: "live" },
    scope_escalated: { text: t("범위가 너무 넓음", "Scope too wide"), tone: "sre" },
    missing_required: { text: t("없음", "Missing"), tone: "sec" },
    optional_not_assigned: { text: t("선택 (쓰지 않음)", "Optional (not used)"), tone: "neutral" },
    forbidden: { text: t("금지된 권한", "Forbidden"), tone: "sec" },
    unexpected: { text: t("설계에 없음", "Not in the design"), tone: "sre" },
  }[code] || { text: t("미측정", "Not measured"), tone: "neutral" });

  // Why this installation needs no role on a Key Vault, or why it cannot be told.
  const NOT_USED = {
    no_key_vault: ["필요 없음 (Key Vault 없음)", "Not needed (no Key Vault)"],
    key_vault_access_policy: ["확인 불가 (Key Vault 접근 정책 사용)", "Cannot be checked (Key Vault uses access policies)"],
  };
  const SCOPES = {
    subscription: ["구독", "Subscription"], target_subscriptions: ["관제하는 구독", "Watched subscriptions"], app_resource_group: ["FDAI 리소스 그룹", "FDAI resource group"],
    target_resource_group: ["대상 리소스 그룹", "Target resource group"], ops_resource_group: ["운영 리소스 그룹", "Operations resource group"], dr_resource_group: ["재해 복구 리소스 그룹", "Recovery resource group"],
    log_analytics_workspace: ["Log Analytics 작업 영역", "Log Analytics workspace"], container_registry: ["컨테이너 레지스트리", "Container registry"], key_vault: ["Key Vault", "Key Vault"],
    key_vault_secret: ["Key Vault 비밀값 하나", "One Key Vault secret"], event_hubs_topic: ["Event Hubs 토픽", "Event Hubs topic"], azure_openai: ["Azure OpenAI", "Azure OpenAI"], aks_cluster: ["AKS 클러스터", "AKS cluster"],
    document_storage: ["문서 저장소", "Document storage"], document_intelligence: ["Document Intelligence", "Document Intelligence"], communication_service: ["메일 발송 서비스", "Email service"],
    case_history_storage: ["사례 저장소", "Case storage"], state_storage_account: ["Terraform 상태 저장소", "Terraform state storage"], source_postgres_server: ["원본 데이터베이스", "Source database"],
    watched_scope: ["관제하는 범위", "Watched scope"], management_group_or_target_subscriptions: ["관제하는 관리 그룹이나 구독", "Watched management group or subscriptions"], core_identity: ["판단 서비스의 관리 ID", "Identity of the Core service"],
    storage_account: ["저장 계정", "Storage account"], storage_container: ["저장 계정의 컨테이너 하나", "One container of a storage account"], mail_connection: ["메일 연결", "Mail connection"],
    virtual_machine: ["VM 하나", "One VM"], forbidden: ["금지", "Forbidden"], unplanned: ["설계에 없음", "Not in the design"],
  };
  const scopeName = (kind) => (SCOPES[kind] ? t(...SCOPES[kind]) : String(kind || ""));
  const categoryName = (id) => {
    const known = { console_api: ["콘솔", "Console"], observation_log_read: ["관측과 비용", "Watching and cost"], resource_mutation_thor: ["조치 실행", "Carrying out actions"], deploy_runner: ["배포", "Deployment"], platform_internal: ["내부 작업", "Internal work"] }[id];
    return known ? t(...known) : String(id || "");
  };
  // An assignment shows as the name of the resource that it reaches.
  function assignedTo(scope) {
    const s = String(scope || "");
    const parts = s.split("/").filter(Boolean);
    if (!parts.length) return "";
    if (/^managementGroups$/i.test(parts[parts.length - 2])) return t(`관리 그룹 ${parts[parts.length - 1]}`, `Management group ${parts[parts.length - 1]}`);
    if (parts.length <= 2) return t("구독 전체", "Whole subscription");
    if (/resourceGroups$/i.test(parts[parts.length - 2])) return t(`리소스 그룹 ${parts[parts.length - 1]}`, `Resource group ${parts[parts.length - 1]}`);
    return parts[parts.length - 1];
  }
  const nameOf = (item) => String((isEn() ? item.display_name_en : item.display_name_ko) || item.name_pattern || item.id);
  const roleNames = (rows) => [...new Set(list(rows).map((r) => r.role_name).filter(Boolean))];
  const measured = () => Boolean(state.payload?.db_measured) && state.payload.mode !== "blueprint";
  // The update agent changes FDAI itself, never what FDAI watches.
  const canChange = (item) => (item.identity_kind === "none" ? t("없음", "None") : item.entry_id === "installed-agent" ? t("FDAI만 변경", "Only FDAI itself") : item.allows_target_write ? t("승인 후 가능", "After approval") : t("읽기만", "Read only"));

  /* ---------- Real accounts ---------- */

  // One entry for each managed identity that exists in Azure. The design tells what it is for.
  const accountsOf = (items) => items.flatMap((item) => list(item.observed_instances).map((i) => ({ item, i, id: list(item.observed_instances).length > 1 ? `${item.id}|${low(i.principal_id || i.name)}` : item.id })));
  const low = (v) => String(v || "").toLowerCase();
  const subscriptionName = (ref) => window.fdaiSubscriptionName?.(ref) || "";
  const refOf = (i) => i.resource_id || i.subscription_id || "";
  const placeOf = (i) => subscriptionName(refOf(i)) || subscriptionName(i.subscription_id);
  // The Azure portal opens the account itself. Its menu "Azure role assignments" lists every permission.
  const portalOf = (i) => P.parts().portal(i.resource_id, "overview", P.data("iam")?.data?.self?.principal?.tenant_id);
  const PORTAL = () => t("Azure Portal에서 권한 확인", "Check the permissions in the Azure portal");
  const PORTAL_HINT = () => t("열린 화면의 왼쪽 메뉴에서 'Azure 역할 할당'을 누르면 이 계정의 모든 권한이 나옵니다.", "On the page that opens, “Azure role assignments” in the left menu lists every permission of this account.");
  const ICON = () => window.fdaiResolveAzureIcon?.("managed-identity", "", "") || "";

  /* ---------- Permissions to give or take back ---------- */

  const gaps = () => window.fdaiAccessGaps;
  const gapRow = (r) => ({ badge: badge(gaps().badgeOf(r)), title: gaps().roleText(r), sub: gaps().words(r.effect), end: gaps().account(r), onOpen: (trigger) => gaps().openRow(r, trigger) });

  function drawGaps() {
    const kit = gaps();
    if (!kit) return;
    const { data, failure } = kit.state();
    const missing = kit.missing();
    // What the design allows can be taken back in the drawer of the account. Here stands what should go.
    const extra = list(data?.removable).filter((r) => !["console", "optional"].includes(r.reason));
    const fill = (id, rows) => {
      const card = byId(`${id}Card`), box = byId(`${id}Body`);
      if (!card || !box) return;
      card.hidden = !rows.length;
      setText(`${id}Count`, rows.length ? P.count(rows.length) : "");
      box.replaceChildren(...(rows.length ? [P.parts().list(rows.map(gapRow), { page: FEW })] : []));
    };
    fill("slIamIdMissing", missing);
    fill("slIamIdExtra", extra);
    const all = byId("slIamIdGiveAllBtn");
    if (all) all.hidden = !(data?.may_change && data.can_sign_in && list(data.missing).length > 1);
    if (!data && failure) {
      byId("slIamIdMissingCard").hidden = false;
      byId("slIamIdMissingBody").replaceChildren(P.parts().failure(failure, () => kit.refresh()));
    }
  }

  // The permissions of one account that can be changed, for its drawer.
  function gapsOf(instances) {
    const data = gaps()?.state().data;
    const ids = new Set(instances.map((i) => low(i.principal_id)));
    return [...list(data?.missing), ...list(data?.removable)].filter((r) => list(r.parts).some((p) => ids.has(String(p.principal).toLowerCase())));
  }

  /* ---------- Screen ---------- */

  const alertsOf = (d) => list(d.identities).filter((i) => statusOf(i.verification_status).rank < 4).length;

  function drawFigures() {
    const d = state.payload, sum = d?.summary || {}, wait = !d && !state.error;
    const alerts = d && measured() ? sum.alert_identities_count ?? alertsOf(d) : null;
    const inUse = d && measured() ? sum.observed_fdai_mi_count ?? accountsOf(list(d.identities)).length : null;
    const strange = d && measured() ? Number(sum.unmatched_high_priv_count || 0) : null;
    const used = sum.max_subscription_role_assignments ?? sum.total_subscription_role_assignments;
    P.figures("slIamIdFigures", [
      { label: t("Azure에 있는 계정", "Accounts in Azure"), loading: wait, value: inUse ?? "", unit: t("개", ""), note: inUse == null ? "" : t(`구독 ${num(list(sum.distinct_subscriptions).length)}개`, `in ${num(list(sum.distinct_subscriptions).length)} subscriptions`) },
      { label: t("확인할 계정", "Accounts to check"), loading: wait, value: alerts ?? "", unit: t("개", ""), alert: alerts > 0, note: alerts == null ? "" : alerts ? t("권한이 설계와 다름", "Permissions differ from the design") : t("모두 설계와 같음", "All match the design") },
      { label: t("권한이 큰 미등록 관리 ID", "Unknown identities with wide permissions"), loading: wait, value: strange ?? "", unit: t("개", ""), alert: strange > 0, note: strange == null ? "" : strange ? t("설계에 없는데 변경 권한이 있음", "They can change resources but are not in the design") : t("없음", "None") },
      { label: t("역할 할당", "Role assignments"), loading: wait, value: measured() && used != null ? num(used) : "", alert: Number(sum.role_assignment_utilization_pct) >= 80, note: measured() && used != null ? [t(`구독 한도 ${num(sum.role_assignment_limit ?? 4000)}개 중 가장 많은 구독`, `Fullest subscription, limit ${num(sum.role_assignment_limit ?? 4000)}`), sum.role_assignments_truncated ? t("일부만 읽음", "read in part") : ""].filter(Boolean).join(" · ") : "" },
    ]);
  }

  // The same five checks that the server decides, in plain words.
  function checkText(inv) {
    const s = state.payload.summary || {};
    const known = {
      zero_console_mi: [t("정적 웹 호스팅에는 관리 ID가 없어야 함", "A static web host has no managed identity"), inv.status === "pass" ? t("연결된 관리 ID가 없습니다.", "No managed identity is attached.") : ""],
      single_target_writer: [t("정해진 실행기만 변경할 수 있어야 함", "Only the planned runner can change resources"), s.over_privileged_count == null ? "" : s.over_privileged_count ? t(`금지된 권한을 가진 계정이 ${s.over_privileged_count}개 있습니다.`, `${s.over_privileged_count} accounts have a forbidden permission.`) : t("금지된 권한을 가진 FDAI 계정이 없습니다.", "No FDAI account has a forbidden permission.")],
      zero_scope_escalations: [t("권한 범위가 설계보다 넓지 않아야 함", "No permission reaches further than planned"), s.scope_escalated_count == null ? "" : s.scope_escalated_count ? t(`설계보다 넓은 범위를 가진 계정이 ${s.scope_escalated_count}개 있습니다.`, `${s.scope_escalated_count} accounts reach further than planned.`) : t("모두 설계한 범위 안에 있습니다.", "All stay within the planned scope.")],
      zero_unmatched_high_priv: [t("모르는 관리 ID에 큰 권한이 없어야 함", "No unknown identity has wide permissions"), s.unmatched_high_priv_count == null ? "" : s.unmatched_high_priv_count ? t(`설계에 없는데 변경 권한을 가진 관리 ID가 ${s.unmatched_high_priv_count}개 있습니다.`, `${s.unmatched_high_priv_count} identities outside the design can change resources.`) : t("해당하는 관리 ID가 없습니다.", "There is none.")],
      rbac_quota_headroom: [t("역할 할당 한도에 여유가 있어야 함", "Room is left for role assignments"), s.max_subscription_role_assignments == null ? "" : t(`가장 많은 구독이 ${num(s.role_assignment_limit ?? 4000)}개 중 ${num(s.max_subscription_role_assignments)}개를 씁니다.`, `The fullest subscription uses ${num(s.max_subscription_role_assignments)} of ${num(s.role_assignment_limit ?? 4000)}.`)],
    }[inv.id];
    return { title: known ? known[0] : isEn() ? inv.title_en : inv.title_ko, sub: measured() && known?.[1] ? known[1] : known && !measured() ? t("실제 권한을 읽은 뒤 확인합니다.", "Checked once the real permissions are read.") : isEn() ? inv.detail_en : inv.detail_ko };
  }

  function drawChecks() {
    const box = byId("slIamIdInvariantsGrid");
    if (!box) return;
    const d = state.payload;
    const at = d?.evidence_freshness?.last_synced_at_utc;
    const bad = list(d?.security_invariants).filter((inv) => inv.status === "fail" || inv.status === "warn").length;
    setText("slIamIdFreshnessBadge", !d ? "" : [!measured() ? t("미측정", "Not measured") : bad ? t(`확인할 것 ${num(bad)}개`, `${num(bad)} to check`) : t("모두 정상", "All OK"), d.posture_score_100 != null && measured() ? t(`안전 점수 ${d.posture_score_100}/100`, `Safety score ${d.posture_score_100}/100`) : "", at ? t(`${P.when(at)} 기준`, `As of ${P.when(at)}`) : ""].filter(Boolean).join(" · "));
    const fold = byId("slIamIdReadinessCard");
    if (fold && bad && !state.checksOpened) { state.checksOpened = true; fold.open = true; }
    if (!d) return void box.replaceChildren(state.error ? P.parts().failure(state.error, () => hydrate()) : P.parts().loading(3));
    const order = { fail: 0, warn: 1, pass: 3 };
    const rows = list(d.security_invariants).slice().sort((a, b) => (order[a.status] ?? 2) - (order[b.status] ?? 2));
    const mark = (s) => (s === "pass" ? { text: t("정상", "OK"), tone: "live" } : s === "warn" ? { text: t("주의", "Attention"), tone: "sre" } : s === "fail" ? { text: t("확인 필요", "Check"), tone: "sec" } : { text: t("미측정", "Not measured"), tone: "neutral" });
    box.replaceChildren(P.parts().list(rows.map((inv) => ({ badge: badge(mark(inv.status)), ...checkText(inv) })), { empty: t("점검 결과가 없습니다", "There is no result") }));
  }

  function shownItems() {
    const q = state.query.trim().toLowerCase();
    return list(state.payload?.identities)
      .filter((item) => !q || [item.id, item.display_name_ko, item.display_name_en, item.name_pattern, categoryName(item.category), ...list(item.assigned_agents), ...roleNames(item.expected_roles), ...roleNames(item.actual_assignments), ...list(item.observed_instances).flatMap((i) => [i.name, i.principal_id, i.resource_group, i.subscription_id])].join(" ").toLowerCase().includes(q))
      .map((item, i) => [item, i])
      .sort((a, b) => statusOf(a[0].verification_status).rank - statusOf(b[0].verification_status).rank || a[1] - b[1])
      .map(([item]) => item);
  }

  function accountCell(name, small, icon) {
    const box = el("span", "sl-two-line sl-account", P.parts().resource({ name, icon }));
    if (small) box.append(el("small", "", small));
    return el("td", "", box);
  }

  function accountRow({ item, i, id }) {
    const roles = roleNames(i.roles).map(roleName), href = portalOf(i);
    const tr = el("tr", "sl-selectable");
    tr.setAttribute("data-sl-item-id", `iam-identity:${id}`);
    tr.setAttribute("data-iam-identity-id", item.id);
    tr.tabIndex = 0;
    const place = el("td", "", el("span", "sl-two-line", el("span", "", placeOf(i) || t("구독 이름 확인 안 됨", "Subscription not known")), el("small", "", i.resource_group || "")));
    const has = el("td", "", el("span", "sl-two-line", el("span", "", roles.length ? t(`역할 ${roles.length}개`, `${roles.length} ${roles.length === 1 ? "role" : "roles"}`) : t("없음", "None")), el("small", "", roles.length > 2 ? t(`${roles.slice(0, 2).join(", ")} 외 ${roles.length - 2}개`, `${roles.slice(0, 2).join(", ")} and ${roles.length - 2} more`) : roles.join(", "))));
    has.title = roles.join(", ");
    const portal = href ? P.parts().button({ label: "Azure Portal", href, hint: PORTAL_HINT() }) : "-";
    if (href) {
      portal.classList.add("cs-btn-sm");
      portal.target = "_blank";
      portal.rel = "noopener noreferrer";
      portal.setAttribute("aria-label", t(`${i.name}의 권한을 Azure Portal에서 확인`, `Check the permissions of ${i.name} in the Azure portal`));
    }
    const change = el("td", "cell-muted", canChange(item));
    change.dataset.label = t("변경 권한", "Can change");
    tr.append(accountCell(i.name, nameOf(item), ICON()), place, change, has, el("td", "", badge(statusOf(item.verification_status))), el("td", "", portal));
    return tr;
  }

  // Before the deployment there is no account yet, so the design stands in the list.
  function designRow(item) {
    const needed = roleNames(item.expected_roles);
    const tr = el("tr", "sl-selectable");
    tr.setAttribute("data-sl-item-id", `iam-identity:${item.id}`);
    tr.setAttribute("data-iam-identity-id", item.id);
    tr.tabIndex = 0;
    tr.append(accountCell(nameOf(item), item.name_pattern, ICON()), el("td", "cell-muted", categoryName(item.category)), el("td", "cell-muted", canChange(item)), el("td", "", needed.length ? t(`${needed.length}개 필요`, `${needed.length} needed`) : t("없음", "None")), el("td", "", badge(statusOf(item.verification_status))), el("td", "", "-"));
    return tr;
  }

  function drawTable() {
    const body = byId("slIamIdentitiesTbody");
    if (!body) return;
    const whole = (node) => {
      const td = el("td", "", node);
      td.colSpan = COLUMNS;
      body.replaceChildren(el("tr", "", td));
    };
    const d = state.payload;
    setText("slIamIdTotalCount", "");
    drawNotDeployed();
    if (!d) return void whole(state.error ? P.parts().failure(state.error, () => hydrate()) : P.parts().loading(3));
    const items = shownItems(), rows = measured() ? accountsOf(items).map((a) => () => accountRow(a)) : items.map((item) => () => designRow(item));
    setText("slIamIdTotalCount", P.count(rows.length));
    if (!rows.length) return void whole(P.parts().state("empty", { title: t("조건에 맞는 계정이 없습니다", "No account matches") }));
    const shown = state.all || rows.length <= FEW + 2 ? rows : rows.slice(0, FEW);
    body.replaceChildren(...shown.map((make) => make()));
    if (shown.length < rows.length) {
      const more = el("button", "fp-more", t(`모두 보기 (남은 ${rows.length - shown.length}개)`, `Show all (${rows.length - shown.length} more)`));
      more.type = "button";
      more.addEventListener("click", () => { state.all = true; drawTable(); });
      const td = el("td", "sl-more-cell", more);
      td.colSpan = COLUMNS;
      body.append(el("tr", "", td));
    }
  }

  // Planned accounts that do not exist in Azure. They are no problem, so they stay folded.
  function drawNotDeployed() {
    const fold = byId("slIamIdPlannedWrap"), box = byId("slIamIdPlannedBody");
    if (!fold || !box) return;
    const rows = measured() ? shownItems().filter((item) => !list(item.observed_instances).length) : [];
    fold.hidden = !rows.length;
    setText("slIamIdPlannedCount", rows.length ? P.count(rows.length) : "");
    if (state.statusFilter === "not_deployed" && rows.length) fold.open = true;
    if (!rows.length) return void box.replaceChildren();
    box.replaceChildren(P.parts().list(rows.map((item) => {
      const needed = roleNames(item.expected_roles).length;
      return { title: nameOf(item), sub: [categoryName(item.category), needed ? t(`배포하면 권한 ${needed}개 부여`, `${needed} permissions on deployment`) : t("권한이 필요 없음", "Needs no permission")].join(" · "), onOpen: (trigger) => openItem(`iam-identity:${low(item.id)}`, trigger) };
    }), { page: FEW }));
  }

  const riskOf = (u) => (u.risk_level === "critical" ? { text: t("큰 권한", "Wide permissions"), tone: "sec" } : u.risk_level === "warning" ? { text: t("확인 필요", "Check"), tone: "sre" } : { text: t("참고", "For information"), tone: "neutral" });
  const strangeKey = (u) => String(u.principal_id || u.name || "").toLowerCase();

  function drawUnmatched() {
    const wrap = byId("slIamIdUnmatchedWrap"), box = byId("slIamIdUnmatchedBody");
    if (!wrap || !box) return;
    const rank = { critical: 0, warning: 1 };
    const rows = list(state.payload?.unmatched_fdai_identities).slice().sort((a, b) => (rank[a.risk_level] ?? 2) - (rank[b.risk_level] ?? 2));
    wrap.hidden = !rows.length;
    setText("slIamIdUnmatchedMeta", P.count(rows.length));
    if (!rows.length) return void box.replaceChildren();
    const node = P.parts().list(rows.map((u) => ({ badge: badge(riskOf(u)), title: u.name, sub: list(u.observed_roles).map(roleName).join(", ") || t("역할 없음", "No role"), end: [u.resource_group, subscriptionName(u.subscription_id)].filter(Boolean).join(" · "), onOpen: (trigger) => openItem(`iam-unmatched:${strangeKey(u)}`, trigger) })), { page: FEW });
    box.replaceChildren(node);
  }

  // What FDAI can do in a subscription, as one word. A cell with a missing permission opens that permission.
  function abilityCell(of) {
    const shown = of && { yes: { text: t("됨", "Yes"), tone: "live" }, part: { text: t("일부", "In part"), tone: "sre" }, no: { text: t("안 됨", "No"), tone: "neutral" } }[of.state];
    if (!shown) return el("td", "cell-muted", "-");
    const row = gaps()?.missing().find((r) => list(of.missing).includes(r.key));
    if (!row) return el("td", "", badge(shown));
    const button = P.parts().button({ label: `${shown.text} · ${t("권한 주기", "Give")}`, onClick: () => gaps().openRow(row, button) });
    return el("td", "", button);
  }

  function drawSubscriptions() {
    const wrap = byId("slIamIdSubMatrixWrap"), body = byId("slIamIdSubMatrixBody");
    const kit = gaps()?.state().data;
    const can = list(kit?.subscriptions);
    const counted = list(state.payload?.per_subscription_matrix);
    // Every watched subscription has a line, also one in which no identity of FDAI stands.
    const named = new Set(counted.map((r) => low(r.subscription_id)));
    const rows = [...counted, ...(state.subscriptionId === "all" ? can : []).filter((s) => !named.has(low(s.id))).map((s) => ({ subscription_id: s.id }))];
    if (wrap && body) {
      wrap.hidden = !rows.length;
      setText("slIamIdSubMatrixMeta", P.count(rows.length));
      // On a computer FDAI reads with the sign-in of the person, so its own accounts say nothing about it.
      setText("slIamIdSubNote", t("이 컴퓨터에서는 FDAI가 로그인한 사람의 권한으로 읽어서 할 수 있는 일을 표시하지 않습니다.", "On this computer FDAI reads with the sign-in of the person, so what it can do is not shown."));
      byId("slIamIdSubNote").hidden = !kit || list(kit.subscriptions).length > 0 || kit.subscriptions === undefined;
      setText("slIamIdUseText", t("지난 90일의 변경 기록이 다 채워지지 않아, 쓰지 않는 변경 권한을 모두 찾지는 못했습니다.", "The changes of the last 90 days are not complete, so not every unused permission could be found."));
      byId("slIamIdUseNote").hidden = kit?.use_is_known !== false;
      // What does not work comes first, because the list can hold many subscriptions.
      const ofRow = (r) => can.find((s) => low(s.id) === low(r.subscription_id));
      const open = (r) => ["read", "logs", "cost"].filter((key) => ofRow(r)?.[key] && ofRow(r)[key].state !== "yes").length;
      rows.sort((a, b) => open(b) - open(a));
      const shown = state.allSubscriptions || rows.length <= FEW + 2 ? rows : rows.slice(0, FEW);
      body.replaceChildren(...shown.map((r) => {
        const on = state.subscriptionId === r.subscription_id;
        const tr = el("tr", `sl-selectable${on ? " is-selected" : ""}`);
        tr.tabIndex = 0;
        tr.setAttribute("data-sub-matrix-id", r.subscription_id);
        tr.setAttribute("aria-selected", String(on));
        const of = ofRow(r);
        const bad = [[r.over_privileged_identities, t("금지된 권한", "forbidden")], [r.missing_role_identities, t("권한 없음", "missing")], [r.scope_escalated_identities, t("넓은 범위", "too wide")], [r.unmatched_high_priv_count, t("미등록 큰 권한", "unknown and wide")]].filter(([n]) => n).map(([n, word]) => `${word} ${num(n)}`);
        const quota = { text: `${num(r.role_assignment_count ?? 0)} / ${num(r.role_assignment_limit ?? 4000)}`, tone: r.quota_status === "critical" ? "sec" : r.quota_status === "warning" ? "sre" : "neutral" };
        tr.append(el("td", "", subscriptionName(r.subscription_id) || of?.name || r.subscription_id), ...["read", "logs", "cost", "change"].map((key) => abilityCell(of?.[key])), ...(r.role_assignment_count == null ? [el("td", "cell-muted", "-"), el("td", "cell-muted", "-"), el("td", "cell-muted", "-")] : [el("td", "cell-num", num(r.observed_mi_count ?? 0)), el("td", "", badge(quota)), el("td", "cell-muted", bad.length ? bad.join(" · ") : t("확인할 것 없음", "Nothing to check"))]));
        return tr;
      }));
      if (shown.length < rows.length) {
        const more = el("button", "fp-more", t(`모두 보기 (남은 ${rows.length - shown.length}개)`, `Show all (${rows.length - shown.length} more)`));
        more.type = "button";
        more.addEventListener("click", () => { state.allSubscriptions = true; drawSubscriptions(); });
        const td = el("td", "sl-more-cell", more);
        td.colSpan = 8;
        body.append(el("tr", "", td));
      }
    }
    const select = byId("slIamIdSubFilter");
    if (!select) return;
    const ids = list(state.payload?.summary?.distinct_subscriptions);
    const option = (value, label) => Object.assign(el("option", "", label), { value });
    select.replaceChildren(option("all", t("모든 구독", "All subscriptions")), ...ids.map((id) => option(id, subscriptionName(id) || id)));
    select.value = ids.includes(state.subscriptionId) ? state.subscriptionId : "all";
  }

  function draw() {
    if (!P.parts()) return;
    const d = state.payload;
    P.notice("slIamIdStatusBanner", d?.mode === "blueprint" ? t("배포 전 설계입니다. 실제 권한과는 비교하지 않았습니다.", "This is the design before deployment. It was not compared with real permissions.") : d && !d.db_measured ? t("Azure 구독의 권한을 아직 읽지 못해 설계한 권한만 보여 드립니다.", "The permissions in Azure were not read yet, so only the design is shown.") : "");
    drawFigures();
    drawGaps();
    drawChecks();
    drawTable();
    drawUnmatched();
    drawSubscriptions();
  }

  /* ---------- Detail drawer ---------- */

  function command(title, text) {
    if (!text) return null;
    const pre = el("pre", "fp-copy-text", text);
    const btn = P.parts().button({ label: t("명령 복사", "Copy the command"), onClick: async () => { const ok = await copyText(text); btn.textContent = ok ? t("복사했습니다", "Copied") : t("복사하지 못했습니다", "Could not copy"); } });
    return { title, node: el("div", "sl-command", pre, btn) };
  }

  // A role without a name comes back as an id. The id stays under the references of Azure, not in the text.
  const roleName = (name) => (/^Custom\/Role/i.test(name) ? t("사용자 지정 역할", "Custom role") : name);

  // One line for each role, however many places it is assigned at.
  function compared(item) {
    const merged = new Map();
    list(item.role_diff_rows).forEach((r) => {
      const key = `${r.status}|${r.role_name}|${r.expected_scope_kind}`;
      const row = merged.get(key) || { ...r, places: new Set() };
      list(r.actual_scopes).map(assignedTo).filter(Boolean).forEach((place) => row.places.add(place));
      merged.set(key, row);
    });
    const order = ["forbidden", "missing_required", "scope_escalated", "unexpected", "satisfied"];
    const rank = (r) => (order.indexOf(r.status) + 1 || 9);
    return [...merged.values()].sort((a, b) => rank(a) - rank(b)).map((r) => {
      const places = [...r.places], few = places.slice(0, 3).join(", ");
      const where = places.length > 3 ? t(`${few} 외 ${places.length - 3}곳`, `${few} and ${places.length - 3} more`) : few;
      const planned = r.kind === "expected";
      const pending = item.verification_status === "not_deployed" && r.status === "missing_required";
      return {
        name: roleName(r.role_name),
        granted: !["missing_required", "optional_not_assigned"].includes(r.status),
        purpose: planned ? (isEn() ? r.purpose_en : r.purpose_ko) : "",
        badge: NOT_USED[r.optional_flag] && r.status === "optional_not_assigned" ? { text: t(...NOT_USED[r.optional_flag]), tone: "neutral" } : pending ? { text: t("배포하면 부여", "Granted on deployment"), tone: "neutral" } : diffOf(r.status),
        sub: [planned ? (isEn() ? r.purpose_en : r.purpose_ko) : "", planned ? t(`설계 ${scopeName(r.expected_scope_kind)}`, `Planned: ${scopeName(r.expected_scope_kind)}`) : "", where ? t(`실제 ${where}`, `Actual: ${where}`) : ""].filter(Boolean).join(" · "),
      };
    });
  }

  // The Console may not read roles in Entra, such as Cloud Application Administrator. No identity of FDAI needs one.
  const entraCheck = (instances) => instances.filter((i) => i.principal_id).slice(0, 20)
    .map((i) => `az rest --method get --url "https://graph.microsoft.com/v1.0/roleManagement/directory/roleAssignments?\\$filter=principalId eq '${i.principal_id}'&\\$expand=roleDefinition" --query "value[].roleDefinition.displayName"`).join("\n");

  // The permissions of an account. One that can be changed opens where an Owner gives it or takes it back.
  function permissionRows(item, changeable) {
    const left = [...changeable], sameRole = (r, name) => low(gaps().roleText(r)) === low(name);
    const edit = (r) => ({ onOpen: (trigger) => gaps().openRow(r, trigger) });
    const act = (r) => (r.change === "revoke" ? t("눌러서 회수", "Press to take it back") : t("눌러서 처리", "Press to solve it"));
    const rows = compared(item).flatMap((row) => {
      const hits = row.granted === false ? left.filter((r) => r.change !== "revoke" && sameRole(r, row.name)) : left.filter((r) => r.change === "revoke" && sameRole(r, row.name));
      if (!hits.length) return [row];
      hits.forEach((r) => left.splice(left.indexOf(r), 1));
      return hits.map((r) => ({ ...row, sub: [hits.length > 1 ? row.purpose : row.sub, hits.length > 1 ? gaps().words(r.place) : "", act(r)].filter(Boolean).join(" · "), ...edit(r) }));
    });
    return [...left.map((r) => ({ name: gaps().roleText(r), badge: gaps().badgeOf(r), sub: [gaps().words(r.place), gaps().words(r.effect), act(r)].filter(Boolean).join(" · "), ...edit(r) })), ...rows];
  }

  // Commands are for an administrator who checks without the portal, so they stay folded.
  function commandsFold(commands) {
    const shown = commands.filter(Boolean);
    if (!shown.length) return null;
    const fold = el("details", "sl-commands", el("summary", "", t("명령 보기", "Show the commands")), ...shown.map((c) => el("div", "", el("p", "ov-dr-text is-soft", c.title), c.node)));
    return { title: t("명령으로 확인하기", "Check with commands"), node: fold };
  }

  function describeIdentity(key) {
    const [id, principal] = key.split("|");
    const item = list(state.payload?.identities).find((i) => low(i.id) === id);
    if (!item) return null;
    const all = list(item.observed_instances);
    const mine = principal ? all.filter((i) => low(i.principal_id || i.name) === principal) : all;
    const real = mine.length === 1 ? mine[0] : null;
    const status = statusOf(item.verification_status);
    const missing = list(item.missing_required_roles), wide = list(item.scope_escalations), extra = list(item.unexpected_roles), bad = list(item.forbidden_hits);
    const problem = [
      bad.length ? t(`금지된 권한이 있습니다: ${roleNames(bad).join(", ")}.`, `It has a forbidden permission: ${roleNames(bad).join(", ")}.`) : "",
      missing.length ? t(`필요한 권한이 없습니다: ${missing.join(", ")}.`, `A needed permission is missing: ${missing.join(", ")}.`) : "",
      wide.length ? t(`설계보다 넓은 범위의 권한이 있습니다: ${roleNames(wide).join(", ")}.`, `A permission reaches further than planned: ${roleNames(wide).join(", ")}.`) : "",
      extra.length ? t(`설계에 없는 권한이 있습니다: ${roleNames(extra).map(roleName).join(", ")}.`, `Permissions outside the design: ${roleNames(extra).map(roleName).join(", ")}.`) : "",
    ].filter(Boolean);
    // The installer gives these again. A line that starts with # is a note, not a command.
    const repair = String(item.remediation_cli || "").startsWith("#") ? "" : item.remediation_cli;
    const changeable = gapsOf(mine), rows = permissionRows(item, changeable);
    const urgent = changeable.filter((r) => !["console", "optional"].includes(r.reason));
    const href = real ? portalOf(real) : "";
    // The link stands above the permissions in every state, because "지금 할 일" has no button when all is well.
    const portal = href ? P.parts().button({ label: PORTAL(), href }) : null;
    if (portal) Object.assign(portal, { target: "_blank", rel: "noopener noreferrer" });
    const what = isEn() ? item.summary_en : item.summary_ko;
    return {
      title: real ? real.name : nameOf(item),
      badge: status,
      meta: [real ? nameOf(item) : "", t("관리 ID", "Managed identity")].filter(Boolean).join(" · "),
      summary: problem.length ? [problem.join(" "), what] : what,
      targets: mine.map((i) => ({ name: i.name, icon: ICON(), ref: refOf(i) })),
      next: status.rank >= 4 ? null
        : urgent.length === 1 ? { text: gaps().words(urgent[0].effect), links: [{ label: urgent[0].change === "revoke" ? t(`${gaps().roleText(urgent[0])} 권한 회수하기`, `Take back ${gaps().roleText(urgent[0])}`) : t(`${gaps().roleText(urgent[0])} 권한 처리하기`, `Solve ${gaps().roleText(urgent[0])}`), onClick: () => gaps().openRow(urgent[0], byId("slIamIdentitiesTbody")) }] }
        : urgent.length ? { text: t("아래 권한 목록에서 바꿀 권한을 누르세요. 소유자가 본인의 Azure 로그인으로 처리합니다.", "Press the permission to change in the list below. An Owner does it with their own Azure sign-in.") }
        : !repair ? { text: t("Hub에서 업데이트를 다시 실행하면 설치 프로그램이 부족한 권한을 다시 확인하고, 주지 못한 권한을 이 화면에 알려 줍니다.", "Run the update in the Hub again. The installer checks the permissions again and lists here what it could not give.") }
        : { text: t("권한 관리자가 아래 '명령으로 확인하기'의 명령을 검토한 뒤 직접 실행하세요.", "An administrator reviews the command under “Check with commands” and runs it.") },
      facts: [
        [t("변경 권한", "Can change"), canChange(item)],
        [t("하는 일", "What it does"), categoryName(item.category)],
        [t("쓰는 에이전트", "Used by"), list(item.assigned_agents).join(", ")],
        [t("가지면 안 되는 역할", "Must not have"), list(item.forbidden_roles).join(", "), t("정하지 않음", "none was set")],
      ],
      sections: [
        { title: t("Azure에서 확인", "Check in Azure"), text: PORTAL_HINT(), node: portal && el("div", "toolbar-inline", portal), hidden: !portal },
        { title: t("권한", "Permissions"), count: rows.length || undefined, list: rows, empty: item.identity_kind === "none" ? t("권한이 필요 없습니다.", "It needs no permission.") : t("받은 권한이 없습니다.", "It holds no permission.") },
        { title: t("따로 쓰는 이유", "Why it is separate"), text: isEn() ? item.separation_rationale_en : item.separation_rationale_ko },
        commandsFold([
          command(t("이 계정의 권한 보기", "Show the permissions of this account"), item.verify_cli),
          command(t("Entra 관리자 역할 보기 (결과가 비어 있어야 정상)", "Show administrator roles in Entra (an empty result is right)"), entraCheck(mine)),
          command(t("고치기 (검토한 뒤 직접 실행)", "Fix it (review it and run it yourself)"), repair),
        ]),
      ].filter((s) => s && !s.hidden && (s.text || s.node || s.list?.length || s.empty)),
      refs: [[t("이름 규칙", "Name pattern"), item.name_pattern], [t("Terraform 위치", "Terraform source"), item.terraform_module], [t("켜는 설정", "Setting that turns it on"), item.enable_flag], ...mine.flatMap((i) => [[t("주체 ID", "Principal ID"), i.principal_id], [t("클라이언트 ID", "Client ID"), i.client_id]])],
      context: { entity_kind: "setting", actor: real ? real.name : item.name_pattern },
    };
  }

  function describeUnmatched(id) {
    const u = list(state.payload?.unmatched_fdai_identities).find((x) => strangeKey(x) === id);
    if (!u) return null;
    return {
      title: u.name,
      badge: riskOf(u),
      meta: t("설계에 없는 관리 ID", "Managed identity not in the design"),
      targets: [{ name: u.name, icon: ICON(), ref: refOf(u) }],
      summary: u.risk_level === "critical" ? t("이름은 FDAI 계정처럼 보이지만 설계에 없고, 리소스를 바꿀 수 있는 큰 권한이 있습니다.", "It is named like an FDAI account but is not in the design, and it has wide permissions.") : t("이름은 FDAI 계정처럼 보이지만 설계에 없습니다.", "It is named like an FDAI account but is not in the design."),
      facts: [[t("역할", "Roles"), list(u.observed_roles).map(roleName).join(", "), t("할당한 역할이 없음", "no role is assigned")]],
      sections: [commandsFold([command(t("이 계정의 권한 보기", "Show the permissions of this account"), u.verify_cli)])].filter(Boolean),
      next: { steps: [t("누가 만든 관리 ID인지 확인하세요.", "Find out who created it."), t("쓰지 않으면 Azure에서 권한을 회수하거나 지우세요.", "If nobody uses it, remove its permissions or delete it in Azure.")], links: portalOf(u) ? [{ label: PORTAL(), href: portalOf(u) }] : [] },
      refs: [[t("주체 ID", "Principal ID"), u.principal_id]],
      context: { entity_kind: "azure_resource", actor: u.name },
    };
  }

  function describe(itemId) {
    const [, kind, id] = /^(iam-identity|iam-unmatched):(.+)$/i.exec(String(itemId).toLowerCase()) || [];
    return kind === "iam-identity" ? describeIdentity(id) : kind === "iam-unmatched" ? describeUnmatched(id) : null;
  }
  function openItem(id, trigger) {
    const view = describe(id);
    if (view) P.parts().drawer.open({ id, ...view }, trigger);
  }

  /* ---------- Reading ---------- */

  function buildQueryParams() {
    const p = new URLSearchParams({ mode: state.mode });
    if (state.category !== "all") p.set("category", state.category);
    if (state.statusFilter !== "all") p.set("status", state.statusFilter);
    if (state.subscriptionId !== "all") p.set("subscription_id", state.subscriptionId);
    const q = state.query.trim();
    if (q) p.set("q", q);
    return p.toString();
  }

  async function hydrate() {
    if (!byId("slIamIdentitiesTbody")) return;
    state.abort?.abort();
    const controller = new AbortController();
    state.abort = controller;
    gaps()?.refresh();
    try {
      const params = new URLSearchParams(buildQueryParams());
      params.delete("q"); // the search runs on this page
      const resp = await fetch(`/api/v1/settings/iam/identities?${params}`, { credentials: "same-origin", headers: { Accept: "application/json" }, signal: controller.signal });
      if (!resp.ok) throw Object.assign(new Error("identities"), { status: resp.status });
      const found = (await resp.json()).deployment_identities;
      if (state.abort !== controller) return;
      if (!found) throw new Error("identities");
      state.payload = found;
      state.error = null;
    } catch (err) {
      if (err?.name === "AbortError" || state.abort !== controller) return;
      state.error = err;
      state.payload = null; // an old answer under a new filter would be wrong
    }
    draw();
  }

  // A messenger links to one missing permission. It opens once, when the list is there.
  let asked = new URLSearchParams(location.search).get("right") || "";
  function openAsked() {
    const kit = gaps();
    if (!asked || kit?.state().data?.missing === undefined) return;
    const key = asked;
    asked = "";
    const row = [...kit.missing(), ...(kit.state().data.removable || [])].find((r) => r.key === key);
    if (row) kit.openRow(row, byId("slIamIdMissingCard"));
    else window.fdaiToast?.(t("이 권한은 이미 주었거나 목록에서 빠졌습니다.", "This permission was given already or is no longer on the list."));
  }

  function bindEvents() {
    const on = (id, event, fn) => byId(id)?.addEventListener(event, fn);
    gaps()?.onChange(() => { if (P.parts()) { drawGaps(); drawSubscriptions(); openAsked(); } });
    on("slIamIdGiveAllBtn", "click", () => gaps()?.openWindow());
    const refetch = (key, value) => { state[key] = value || "all"; state.all = false; hydrate(); };
    on("slIamIdModeSelect", "change", (ev) => { state.mode = ev.target.value || "live"; hydrate(); });
    on("slIamIdRefreshBtn", "click", () => hydrate());
    on("slIamIdExportCsvBtn", "click", () => { window.location.href = `/api/v1/settings/iam/identities/export?format=csv&${buildQueryParams()}`; });
    on("slIamIdExportJsonBtn", "click", () => { window.location.href = `/api/v1/settings/iam/identities/export?format=json&${buildQueryParams()}`; });
    on("slIamIdSearch", "input", (ev) => { state.query = ev.target.value || ""; drawTable(); });
    on("slIamIdStatusFilter", "change", (ev) => refetch("statusFilter", ev.target.value));
    on("slIamIdSubFilter", "change", (ev) => refetch("subscriptionId", ev.target.value));
    const pickSubscription = (ev) => {
      const id = ev.target?.closest?.("tr[data-sub-matrix-id]")?.getAttribute("data-sub-matrix-id");
      if (!id || ev.target.closest("button") || (ev.type === "keydown" && ev.key !== "Enter" && ev.key !== " ")) return;
      ev.preventDefault();
      refetch("subscriptionId", state.subscriptionId === id ? "all" : id);
    };
    on("slIamIdSubMatrixBody", "click", pickSubscription);
    on("slIamIdSubMatrixBody", "keydown", pickSubscription);
    on("slIamIdFilterBar", "click", (ev) => {
      const chip = ev.target?.closest?.("[data-iam-id-cat]");
      if (!chip) return;
      document.querySelectorAll("#slIamIdFilterBar [data-iam-id-cat]").forEach((c) => c.setAttribute("aria-pressed", String(c === chip)));
      refetch("category", chip.getAttribute("data-iam-id-cat"));
    });
    on("slIamIdCopyDigestBtn", "click", async (ev) => {
      const btn = ev.currentTarget;
      const ok = await copyText(state.payload?.audit_digest_sha256);
      btn.textContent = ok ? t("복사했습니다", "Copied") : t("복사하지 못했습니다", "Could not copy");
      window.setTimeout(() => { btn.textContent = t("감사용 확인값 복사", "Copy the audit checksum"); }, 1600);
    });
    document.querySelector('[data-iam-subtab="iam-identities"]')?.addEventListener("click", () => { if (!state.payload) hydrate(); });
    draw();
    named();
  }

  // Subscription names can arrive after the accounts.
  const named = () => window.fdaiSubscriptionsRead?.().then(() => { if (state.payload && P.parts()) draw(); });
  window.fdaiSettingsDeploymentIdentities = { hydrate, describe, redraw: draw };
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", bindEvents, { once: true });
  else bindEvents();
})();
