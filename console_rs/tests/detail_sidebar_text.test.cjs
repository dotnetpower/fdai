// What a detail sidebar says about one item, on every screen that builds its own text. The shipped
// functions run here with a small fake page, in Korean and in English.
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const read = (rel) => fs.readFileSync(path.join(__dirname, "..", rel), "utf8");
const HANGUL = /[가-힣]/;
const DAY = 86400000;
const plain = (v) => JSON.parse(JSON.stringify(v));

function block(src, name) {
  const m = src.match(new RegExp(`// <${name}>([\\s\\S]*?)// </${name}>`));
  assert.ok(m, `${name} block exists`);
  return m[1];
}

function functionSource(src, name) {
  const start = src.indexOf(`function ${name}(`);
  assert.ok(start >= 0, `${name} exists`);
  let depth = 0;
  for (let i = src.indexOf(") {", start) + 2; i < src.length; i += 1) {
    if (src[i] === "{") depth += 1;
    else if (src[i] === "}" && (depth -= 1) === 0) return src.slice(start, i + 1);
  }
  throw new Error(`unterminated ${name}`);
}

const SHARED = `${block(read("templates/shared/rule-text.js"), "fdai-rule-text")}\n${block(read("templates/shared/alert-text.js"), "fdai-alert-text")}\n${block(read("templates/shared/incident-text.js"), "fdai-incident-text")}`;
const OPS_READABLE = read("templates/operations/scripts/16-readable-text.js");
const OPS_DETAIL = read("templates/operations/scripts/17-detail-panels.js");
const textOf = (node) => (node == null ? "" : Array.isArray(node) ? node.map(textOf).join("\n") : typeof node === "string" ? node
  : [node.text, ...(node.kids || []).map(textOf)].filter(Boolean).join("\n"));

/** The operations sidebars. `lang` picks the text of every opsTx(ko, en) pair. */
function loadOps(lang) {
  const el = (tag, opts, ...kids) => {
    const node = { tag, text: opts?.text || "", kids: kids.flat().filter(Boolean) };
    node.prepend = (kid) => node.kids.unshift(kid);
    Object.defineProperty(node, "firstElementChild", { get: () => node.kids[0] });
    return node;
  };
  const rows = (pairs) => el("dl", {}, ...pairs.filter(Boolean).map((r) => el("dt", { text: `${r[0]}: ${r[1]}` })));
  const sandbox = {
    window: { fdaiV1I18n: { t: (ko, en) => (lang === "en" ? en : ko), translate: (ko) => (lang === "en" ? `EN<${ko.length}>` : ko) } },
    domEl: el, mkIcon: () => null, mkBadge: (_tone, text) => el("b", { text }), mkKvGrid: rows, mkTechDetails: rows,
    buildPanelItemUrl: () => "#", iconForResourceType: () => "", hRes: (v) => String(v), hSev: (v) => String(v), hActor: (v) => String(v), hRule: () => "",
    hCleanParens: (v) => String(v), leafResourceName: (v) => String(v).split("/").pop(),
    formatEventClockWithDate: (ms) => new Date(ms).toISOString().slice(0, 16), opsFormatTime: (v) => String(v || "-"),
    opsFormatDurationMs: (ms) => `${ms}ms`, Intl, Date, Number, String, Math,
  };
  const names = ["opsReadScheduledRun", "opsApprovalView", "opsBaselineView", "opsReadCloudFinding", "opsIncidentView", "opsIncidentActs"];
  const readable = ["fdai-ops-readable-text", "fdai-ops-list-logic", "fdai-ops-incident-plan"].map((n) => block(OPS_READABLE, n)).join("\n");
  return vm.runInNewContext(`(() => {${SHARED}\n${readable}\n${OPS_DETAIL}\nreturn { ${names.join(", ")} };})()`, sandbox);
}
const KO = loadOps("ko");
const EN = loadOps("en");

test("a scheduled run says what its recorded state means, and never calls an unknown state done", () => {
  const said = (task, status, extra = {}) => KO.opsReadScheduledRun(task, { raw: { status, started_at: new Date().toISOString(), ...extra } });
  assert.match(said("inventory-snapshot", "active").summary[0], /지금 이 목록을 사용하고 있습니다/);
  assert.match(said("inventory-snapshot", "collecting").summary[0], /아직 끝나지 않았습니다/);
  assert.match(said("inventory-snapshot", "failed").summary[0], /수집하지 못했습니다/);
  assert.match(said("cost-governance-analytics", "disabled").summary[0], /기능이 꺼져 있어.*오류는 아닙니다/);
  assert.match(said("cost-governance-analytics", "partial").summary[0], /일부만 분석/);
  assert.match(said("other", "dispatched").summary[0], /실행을 요청했습니다/);
  assert.match(said("other", "lost").summary[0], /결과를 받지 못했습니다/);
  for (const task of ["inventory-snapshot", "cost-governance-analytics", "other"]) {
    assert.match(said(task, "").summary[0], /기록되지 않았습니다/, task);
    assert.match(said(task, "something-new").summary[0], /기록되지 않았습니다/, task);
  }
});

test("an old resource list says how old it is", () => {
  const old = KO.opsReadScheduledRun("inventory-snapshot", { raw: { status: "active", started_at: new Date(Date.now() - 5 * DAY).toISOString() } });
  assert.match(old.summary[1], /^5일 전 목록/);
  assert.equal(old.steps.length, 1);
});

const approval = (over = {}, raw = {}) => ({
  id: "ap-1", action: "필수 태그 추가", pending: false, expired: false, status: "x", tone: "neutral",
  raw: { target_resource_ref: "resource:s/vm-1", ...raw }, ...over,
});
const approvalText = (ops, over, raw) => { const v = ops.opsApprovalView(approval(over, raw)); return plain([v.summary, v.facts.map((f) => `${f[0]}: ${f[1] || "-"}`), v.safeguards.map((s) => `${s.name}: ${s.sub}`)]).flat().filter(Boolean).join("\n"); };
test("an approval states its real outcome: waiting, expired, approved, closed or rejected", () => {
  const said = (over, raw) => approvalText(KO, over, raw);
  assert.match(said({ pending: true }, { mode: "enforce" }), /결정이 필요합니다\.\n승인하면 실제 리소스가 바뀝니다/);
  assert.match(said({ expired: true }), /기한 안에 결정되지 않아 자동으로 거부/);
  assert.match(said({}, { status: "approved_ready_to_execute" }), /승인되었습니다\.\n아직 실행하지 않았습니다/);
  for (const status of ["resolved", "completed", "closed", "cancelled"]) {
    const text = said({}, { status });
    assert.match(text, /승인이나 거절 없이 종료되었습니다/, status);
    assert.doesNotMatch(text, /거절되었습니다/, status);
  }
  assert.match(said({}, { status: "rejected" }), /요청이 거절되었습니다/);
});

test("an approval does not invent the way back or the number of approvals", () => {
  const waiting = approvalText(KO, { pending: true });
  assert.match(waiting, /되돌리는 방법: 기록 없음/);
  assert.match(waiting, /필요한 승인: -/);
  const known = approvalText(KO, { pending: true }, { quorum_required: 2, rollback_ref: "pr_revert" });
  assert.match(known, /필요한 승인: 2명/);
  assert.match(known, /되돌리는 방법: 변경 요청\(PR\) 되돌리기/);
  assert.doesNotMatch(known, /pr_revert/);
});

test("only a recorded practice mode promises that nothing changes", () => {
  const kind = (raw) => KO.opsApprovalView(approval({ pending: true }, raw)).kindId;
  assert.equal(kind({ mode: "shadow", approval_context: { origin: "agent" } }), "practice");
  assert.equal(kind({ mode: "enforce", approval_context: { origin: "agent" } }), "real");
  assert.notEqual(kind({}), "practice", "a missing mode may be a real change");
  assert.notEqual(kind({ mode: "shadow", approval_context: { origin: "incident-action-launchpad" } }), "practice", "the Core reads the mode of a person's request from the catalog");
});

test("a rule over many resources counts the ones it could not judge apart", () => {
  const member = (outcome, name) => ({ outcome, resourceLeaf: name, id: name, rawReasonCode: "https_only_disabled" });
  const group = (members) => JSON.stringify(KO.opsBaselineView({ id: "r", isRuleGroup: true, members, rawRuleRef: "rule:object-storage.https-only.required", tone: "sre", label: "위반" }));
  const mixed = group([member("violated", "a"), member("compliant", "b"), member("abstain", "c")]);
  assert.match(mixed, /판정한 리소스 2개 중 1개가 이 기준을 지키지 않습니다/);
  assert.match(mixed, /1개는 평가에 필요한 정보가 없어 판정을 보류/);
  assert.match(group([member("abstain", "c")]), /판정한 리소스가 아직 없습니다/);
});

test("a posture finding names the problem, the place and one check before the fix", () => {
  const f = KO.opsReadCloudFinding({ signal: "object-storage.private-endpoint.required", resource_ref: "resource:s/st1", observation: "x (no_private_endpoint)" });
  assert.match(f.humanTitle, /\(st1\)$/);
  assert.equal(f.expLabel, "외부 노출");
  assert.ok(f.recommendedSteps.length >= 2 && f.recommendedSteps.length <= 3);
  const whole = KO.opsReadCloudFinding({ signal: "vm.restart", resource_ref: "scope-0123456789ab" });
  assert.equal(whole.place, "Azure 구독 전체");
  assert.match(whole.listHint, /확인된 취약점은 아닙니다/);
  assert.equal(whole.expLabel, "노출 여부 미확인");
});

test("an incident says which resource breaks which rule, and a closed one asks for nothing", () => {
  const cur = { id: "INC-1", title: "HTTPS 전용", summary: "", rawTitle: "object-storage.https-only.required - st1 (https_only_disabled)", ruleId: "object-storage.https-only.required", resourceCount: 1, affectedText: "st1", severity: "높음", tone: "sre", icon: "" };
  const parts = { plan: { inspectOnly: true }, links: [] };
  const say = (ops, item) => { const v = ops.opsIncidentView(item, parts); return { summary: v.summary.join(" "), next: v.next.steps.join(" "), view: v }; };
  const open = say(KO, cur);
  assert.match(open.summary, /st1 리소스가 .+ 지키지 않습니다/);
  assert.match(open.next, /'확인 방법'|'상태 다시 확인'/);
  const closed = say(KO, { ...cur, tone: "live" });
  assert.match(closed.summary, /해결됨으로 기록되어 있습니다/);
  assert.equal(plain(closed.view.next.steps).length, 1);
  const recovered = { ...cur, tone: "live", ending: "provider" };
  assert.match(say(KO, recovered).summary, /Azure에서 복구가 확인되어 종결되었습니다/);
  assert.match(say(EN, recovered).summary, /Azure reported the recovery/);
  const owner = plain(open.view.facts).find((f) => f[0] === "담당자");
  assert.ok(!owner[1] && /정하지 않았습니다/.test(owner[2]), "a missing owner says why it is missing");
});

test("a chain of actions of one account is read step by step, and any other text is not", () => {
  const text = "[actor=ops@example.com; privilege_gain: Microsoft.Authorization/roleAssignments/write on /subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-1/providers/Microsoft.Authorization/roleAssignments/1; credential_read: Microsoft.ContainerService/managedClusters/listClusterAdminCredential/action on /subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-2/providers/Microsoft.ContainerService/managedClusters/aks-1]";
  const acts = plain(EN.opsIncidentActs(text));
  assert.equal(acts.actor, "ops@example.com");
  assert.deepEqual(acts.list.map((a) => [a.stage, a.name, a.place]), [["Gained access", "Assigned a role", "rg-1"], ["Read a key", "Read the AKS credentials", "aks-1"]]);
  assert.equal(KO.opsIncidentActs("A container restarted 5 times"), null);
  assert.equal(KO.opsIncidentActs(""), null);
});

test("the English sidebars of the operations screens hold no Korean sentence", () => {
  const texts = [
    ...["active", "failed", "collecting", "superseded", ""].map((status) => EN.opsReadScheduledRun("inventory-snapshot", { raw: { status, started_at: "2026-01-01T00:00:00Z" } })),
    ...["disabled", "failed", "partial", "complete", ""].map((status) => EN.opsReadScheduledRun("cost-governance-analytics", { raw: { status } })),
    ...["lost", "claimed", "running", "dispatched", "completed", ""].map((status) => EN.opsReadScheduledRun("other", { raw: { status } })),
  ].flatMap((r) => [...r.summary, ...r.steps, ...r.rows.flat()]);
  for (const text of texts) assert.doesNotMatch(String(text), HANGUL);
  for (const over of [{ pending: true }, { expired: true }, {}]) {
    const summary = approvalText(EN, over);
    assert.doesNotMatch(summary, HANGUL);
  }
});

test("a record of today shows its clock, an older one its date too", () => {
  for (const file of ["templates/operations/scripts/01-toast-timer.js", "templates/settings/scripts/07-provision-and-delivery_parts/part01.js"]) {
    const shortWhen = vm.runInNewContext(`${functionSource(read(file), "shortWhen")};shortWhen`, {
      document: { documentElement: { getAttribute: () => "UTC" } }, Intl, Date, Number, String,
      shortClock: (iso) => (Number.isFinite(Date.parse(iso)) ? `${new Date(iso).toISOString().slice(11, 19)} UTC` : "-"),
    });
    const now = new Date();
    assert.equal(shortWhen(now.toISOString()), `${now.toISOString().slice(11, 19)} UTC`, file);
    assert.match(shortWhen("2020-03-04T05:06:07Z"), /^2020-03-04 05:06$/, file);
    assert.equal(shortWhen(""), "-", file);
  }
});

test("a prepared date text is not read as a date again", () => {
  const src = read("templates/operations/scripts/01-toast-timer.js");
  const format = vm.runInNewContext(`${functionSource(src, "opsFormatTime")};opsFormatTime`, {
    window: { fdaiTimezone: { format: (v) => `year ${new Date(v).getUTCFullYear()}` } }, Date, Number, String,
  });
  for (const text of ["11-04 09:15", "2025-11-04 09:15", "09:15:32 KST", "-"]) assert.equal(format(text), text);
  for (const moment of ["2026-11-04T00:15:32Z", "2026-11-04 00:15:32.5+00", "2026-11-04 00:15:32Z", Date.UTC(2026, 10, 4)]) {
    assert.equal(format(moment), "year 2026", String(moment));
  }
  const scripts = path.join(__dirname, "..", "templates/operations/scripts");
  for (const file of fs.readdirSync(scripts).filter((name) => name.endsWith(".js"))) {
    assert.doesNotMatch(fs.readFileSync(path.join(scripts, file), "utf8"), /opsFormatTime\(\w+\.time\)/, file);
  }
});

test("the private cluster card in Settings sends the request that the server reads", () => {
  const src = read("templates/settings/scripts/07-provision-and-delivery_parts/part01.js");
  const sent = src.match(/"\/api\/v1\/operations\/private-aks\/configure"[\s\S]*?JSON\.stringify\((\{[\s\S]*?\})\),/);
  assert.ok(sent, "the request body exists");
  const body = plain(vm.runInNewContext(`(${sent[1]})`, {
    cl: { cluster_ref: "aks-1", subscription_id: "sub-1", topology: { cluster_ref: "aks-1" } },
    chanSel: { value: "opt-managed-deployment-host" }, placeSel: { value: "explicit_system_fallback" }, rbacSel: { value: "cluster_wide_read_only" },
  }));
  assert.deepEqual(body, {
    topology: { cluster_ref: "aks-1" },
    selection: {
      cluster_ref: "aks-1", selected_option_id: "opt-managed-deployment-host", approve_supporting_provisioning: true,
      approved_target_subscription_id: "sub-1", explicit_run_command_approval: false,
      override_placement_profile: "explicit_system_fallback", system_fallback_approved: true, override_rbac_profile: "cluster_wide_read_only",
    },
    submit_hil_approval: true,
  });
});

const EVIDENCE = (() => {
  const src = read("templates/evidence/scripts/01-item-names.js");
  const names = ["evTargetNameKo", "evFindingName", "evFindingLabel", "evAuditPlain"];
  const readable = block(OPS_READABLE, "fdai-ops-readable-text");
  return vm.runInNewContext(`(() => {${SHARED}\n${readable}\n${names.map((n) => functionSource(src, n)).join("\n")}\nreturn { ${names.join(", ")} };})()`, {
    window: {}, hzRuleId: (v) => v, hzResourceType: (v) => v,
  });
})();

test("a history record that found nothing is not called a problem", () => {
  const rec = (note) => ({ title: "t", action: "control_loop.t0_evaluate", ruleId: "object-storage.https-only.required", targetLabel: "st1", summaryNote: `평가했습니다. ${note}` });
  assert.equal(EVIDENCE.evAuditPlain(rec("compliant")).summary, "st1에서 위반을 찾지 못했습니다.");
  assert.equal(EVIDENCE.evAuditPlain(rec("abstain")).summary, "st1에 대한 정보가 부족해 판단을 보류했습니다.");
  assert.match(EVIDENCE.evAuditPlain(rec("https_only_disabled")).summary, /^st1에서 확인된 문제: /);
  assert.match(EVIDENCE.evAuditPlain(rec("")).summary, /점검을 마쳤습니다/);
  assert.equal(EVIDENCE.evAuditPlain(rec("compliant")).action, "점검만 함");
});

test("a finding title gives the rule, the target and how many more there are", () => {
  const one = EVIDENCE.evFindingName("object-storage.https-only.required - st1 (https_only_disabled)");
  assert.equal(one.known, true);
  assert.equal(one.target, "st1");
  assert.ok(one.reason);
  assert.equal(EVIDENCE.evFindingName("object-storage.https-only.required - st1", "Affected resources (3): st1, st2, st3").target, "st1 외 2개");
  const unknown = EVIDENCE.evFindingName("Something else happened");
  assert.deepEqual([unknown.known, unknown.name], [false, "Something else happened"]);
  assert.equal(EVIDENCE.evTargetNameKo("scope-0123456789ab"), "연결된 Azure 구독");
});

const GOV = vm.runInNewContext(`${read("templates/governance/scripts/02c-governance-list-facts.js")}\n;({ govTrustSummaries, govBlastSummaryKo })`);
test("the decision path counts say when AI was not needed, and give no number without records", () => {
  const none = plain(GOV.govTrustSummaries({ total: 0 }));
  assert.equal(new Set(none).size, 1);
  assert.match(none[0], /아직 수집된 판단 기록이 없어/);
  const rules = plain(GOV.govTrustSummaries({ total: 1200, t0: 1190, t1: 10, t2: 0, abstain: 3 }));
  assert.match(rules[0], /1,200건 중 1,190건/);
  assert.match(rules[2], /AI 추론까지 넘어간 판단이 없습니다/);
  assert.match(rules[3], /근거가 부족한 3건은 실행하지 않고 보류/);
});

test("the change impact says what is affected, or that no link is confirmed", () => {
  assert.match(GOV.govBlastSummaryKo({ isTarget: true, total: 0 }), /영향이 확인되지 않았습니다/);
  assert.match(GOV.govBlastSummaryKo({ isTarget: true, total: 12, direct: 4, needsApproval: true }), /12개가 .*4개부터 .*승인을 받아야/);
  assert.match(GOV.govBlastSummaryKo({ hop: 2, parent: "vnet-a", children: 3 }), /^vnet-a에 연결되어 .*2단계.*3개가 더/);
});

const LABS = read("templates/labs/scripts/03-invalidate-chaos-verificatio.js");
test("a pre-check states its verdict and whether it changed anything", () => {
  const names = ["twinIsMissing", "twinVerdictKo", "twinUnmeasured", "twinIsShadow", "twinSummaryText", "twinRecommendation"];
  const twin = vm.runInNewContext(`${names.map((n) => functionSource(LABS, n)).join("\n")};({ ${names.join(", ")} })`);
  assert.match(twin.twinSummaryText({ verdict: "차단 (deny)", mode: "shadow" }), /'차단'입니다\. 관찰만 하는 규칙이라/);
  assert.match(twin.twinSummaryText({ verdict: "통과", mode: "enforce" }), /실제로 적용하는 규칙이라/);
  assert.match(twin.twinSummaryText({ verdict: "등록되지 않은 리뷰" }), /저장된 목록에 없습니다/);
  // A rule that was never evaluated must not read as passed.
  for (const verdict of ["미수집", "미측정", ""]) {
    assert.match(twin.twinSummaryText({ verdict }), /문제가 없다는 뜻이 아닙니다/, verdict);
    assert.match(twin.twinRecommendation({ verdict }), /통과로 보지 마세요/, verdict);
  }
});

function loadThreatMap(lang) {
  const src = read("assets/js/threat-map/02-engine-and-ui.js");
  const names = ["tmRuleText", "tmKind", "tmMetricName", "tmExplain"];
  return vm.runInNewContext(`${names.map((n) => functionSource(src, n)).join("\n")};tmExplain`, {
    window: {}, TM_SIM_TEXT: {}, TM_METRIC_TEXT: { cpu: ["CPU 사용률", "CPU usage"] },
    tUi: (ko, en) => (lang === "en" ? en : ko), tmCatalogText: (v) => v,
    tmTarget: () => ({ raw: "/subscriptions/x/providers/y/vm-1", name: "vm-1", type: "" }),
  });
}
test("a security detection explains itself, and a resolved one asks for nothing", () => {
  const ko = loadThreatMap("ko");
  const metric = { vector: "Critical Azure Monitor stress on cpu", observation: "normalized stress=0.97" };
  assert.match(ko(metric).summary, /'vm-1'의 CPU 사용률 지표가 위험 수준에 도달했습니다\.$/);
  assert.deepEqual(plain(ko(metric).facts)[0][1], "0.97");
  assert.match(ko({ ...metric, state: "resolved" }).next, /지금 할 일은 없습니다/);
  const vault = { vector: "Key Vault or managed HSM deleted or purged" };
  assert.match(ko(vault).summary, /삭제가 기록됐습니다/);
  assert.match(ko({ vector: `${vault.vector} purge/action` }).summary, /영구 삭제한 Key Vault는 복구할 수 없습니다/);
  const notice = ko({ vector: "Azure Service Health Active Outage: Action required: X", state: "open" });
  assert.match(notice.summary, /침입 신호는 아닙니다/);
  assert.deepEqual(plain(notice.facts), [["공지 제목 (원문)", "Action required: X"]]);
  const en = loadThreatMap("en");
  for (const vector of [metric.vector, vault.vector, "One caller deleted 12 distinct resources within 5 minutes", "Azure Policy NonCompliant: abc", "Defender for Cloud pricing changed to `Free`",
    "[shadow] Weekly App Service config drift (A=``, b=false)", "Azure Service Health Active Outage: X", "Azure ResourceHealth Unavailable (Unavailable)", "Unauthorized Shadow AI Endpoint / Model Deployment Exfiltration"]) {
    const out = en({ vector });
    assert.doesNotMatch(`${out.summary} ${out.next}`, HANGUL, vector);
  }
});

test("key facts carry words: empty rows go away and raw ids move to the references", () => {
  const code = block(read("assets/js/shell/02-chat-drawer.js"), "fdai-detail-facts");
  const planDetailFacts = vm.runInNewContext(`${code}\n;planDetailFacts`);
  const id = "11111111-2222-3333-4444-555555555555";
  const rows = [["방식", "shadow"], ["비어 있음", "-"], ["제목", "T"], ["방식", "shadow"], ["추적", id], ["대상", `/subscriptions/${id}/resourceGroups/rg/vm-1`]];
  const out = plain(planDetailFacts(rows, { title: "T" }));
  assert.deepEqual(out.facts, [["방식", "관찰 전용"], ["대상", "vm-1"]]);
  assert.deepEqual(out.tech.map((r) => r[0]), ["추적", "대상"]);
  assert.deepEqual(plain(planDetailFacts([["Mode", "shadow"]], { isEn: true })).facts, [["Mode", "Observe only"]]);
});

test("a subscription ID is not shown as the name of a target", () => {
  const src = read("templates/evidence/scripts/01-item-names.js");
  const nameOf = vm.runInNewContext(`(() => {${functionSource(src, "evTargetNameKo")}\nreturn evTargetNameKo;})()`);
  assert.equal(nameOf("00000000-0000-0000-0000-000000000000"), "연결된 Azure 구독", "a subscription ID is not a name");
  assert.equal(nameOf("vm-1"), "vm-1");
});
