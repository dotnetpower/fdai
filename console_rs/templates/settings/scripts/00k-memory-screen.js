// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/* FDAI Console v1 - Settings: what the operations notes screen shows and what its detail drawer says.
 * 04 reads /api/v1/settings/memory and hands the answer over; 03 and 05 send the requests. */
(function () {
  "use strict";

  const P = window.fdaiPeoplePanels;
  const { t, el, num, data, failed, waiting } = P;
  const byId = (id) => document.getElementById(id);
  const list = (v) => (Array.isArray(v) ? v : []);
  const text = (v) => String(v ?? "").trim();
  const notes = (n) => t(`${num(n)}건`, num(n));
  const link = (id) => ({ label: t("리소스 관계 보기", "Open the resource map"), href: window.fdaiV1Selection?.buildItemUrl ? window.fdaiV1Selection.buildItemUrl("ontology", id || null) : "/governance/ontology" });
  const answer = () => data("memory");
  const items = () => list(answer()?.items);
  const days = (it) => (typeof it.expires_days === "number" ? it.expires_days : null);

  const KINDS = { subscription: ["구독", "Subscription"], "resource-group": ["리소스 그룹", "Resource group"], resource: ["리소스", "Resource"] };
  const kindName = (raw) => (KINDS[text(raw)] ? t(...KINDS[text(raw)]) : text(raw));
  function target(it) {
    const ref = text(it.scope_ref);
    if (!ref || ref === "subscription") return t("구독 전체", "Whole subscription");
    return ref.split("/").pop();
  }
  const about = (it) => (text(it.scope) === "subscription" ? target(it) : `${kindName(it.scope)} · ${target(it)}`);
  function left(it) {
    const n = days(it);
    if (n == null) return { text: t("기한 없음", "No limit"), tone: "neutral" };
    if (n <= 0) return { text: t("기한 지남", "Expired"), tone: "sre" };
    return { text: t(`${num(n)}일 남음`, n === 1 ? "1 day left" : `${num(n)} days left`), tone: n <= 7 ? "sre" : "live" };
  }

  /** What became of the target since the note was written: gone, or changed later. */
  const gone = (it) => it.target_state?.missing === true;
  function targetState(it) {
    const s = it.target_state;
    if (!s) return "";
    if (s.missing) return s.gone_at ? t(`대상이 ${P.when(s.gone_at)}에 삭제됨`, `What it is about was deleted ${P.when(s.gone_at)}`) : t("이 이름의 대상이 지금 목록에 없음", "Nothing of this name is in the inventory now");
    return t(`남긴 뒤 설정 변경 ${num(s.changes)}건, 마지막 ${P.when(s.changed_at)}`, `Changed ${num(s.changes)} times since it was written, last ${P.when(s.changed_at)}`);
  }

  /* ---------- Words of the retention rules: [Korean, English] ---------- */
  const RECORDS = {
    change_hint: ["바뀐 것 같다는 신호", "Signs of a change"],
    confirmed_tombstone: ["삭제가 확인된 리소스", "Resources confirmed as deleted"],
    tombstone_candidate: ["삭제된 것으로 보이는 리소스", "Resources that look deleted"],
    full_observation: ["리소스 전체 조회 결과", "Full resource reads"],
    partial_observation: ["리소스 일부 조회 결과", "Partial resource reads"],
    relationship_observation: ["리소스 사이의 관계", "Relations between resources"],
    oi16_synthetic_full_observation: ["개발용 시험 기록", "Test records for development"],
    audit_log: ["운영 이력", "Audit history"],
    operator_memory: ["운영 메모", "Operations notes"],
    incident_evidence: ["장애 분석 근거", "Incident evidence"],
  };
  const WAYS = {
    retain: ["삭제하지 않음", "Never deleted"],
    partition_purge: ["기간별로 묶어 삭제", "Deleted period by period"],
    soft_delete: ["숨긴 뒤 나중에 삭제", "Hidden first, deleted later"],
    hard_delete: ["완전히 삭제", "Deleted for good"],
    crypto_shred: ["암호 키를 없애 못 읽게 함", "Made unreadable by removing the key"],
  };
  const REASONS = {
    "safety-hold-unconfigured": ["보관 기간을 정하기 전이라 지우지 않음", "Kept because no period is set yet"],
    "oi16-dev-synthetic-certification": ["개발용 시험", "Testing during development"],
  };
  const STORES = {
    "unconfigured-retain": ["정하지 않음 (계속 보관)", "Not set (kept)"],
    "dev-synthetic-ephemeral": ["임시 보관", "Temporary"],
    "hot-only": ["빠른 저장소", "Fast storage"],
    "warm-archive": ["중간 저장소", "Middle storage"],
    "cold-archive": ["장기 저장소", "Long-term storage"],
  };
  const word = (map, raw) => (map[text(raw)] ? t(...map[text(raw)]) : text(raw).replace(/[_-]+/g, " "));
  const period = (seconds) => {
    const s = Number(seconds);
    return s > 0 ? t(`${num(Math.max(1, Math.round(s / 86400)))}일`, `${num(Math.max(1, Math.round(s / 86400)))} days`) : "";
  };

  /* ---------- Notes ---------- */
  function chosen() {
    const scope = byId("slMemoryScope")?.value || "all";
    const expiry = byId("slMemoryExpiryFilter")?.value || "all";
    const q = text(byId("slMemorySearch")?.value).toLowerCase();
    return items().filter((it) => {
      const n = days(it);
      return (scope === "all" || text(it.scope) === scope)
        && (expiry === "all" || (expiry === "soon") === (n != null && n <= 7))
        && (!q || `${text(it.body)} ${target(it)} ${text(it.scope_ref)}`.toLowerCase().includes(q));
    });
  }
  const filtered = () => (byId("slMemoryScope")?.value || "all") !== "all" || (byId("slMemoryExpiryFilter")?.value || "all") !== "all" || Boolean(text(byId("slMemorySearch")?.value));

  function button(label, cls, ...attrs) {
    const node = el("button", `cs-btn cs-btn-sm${cls ? ` ${cls}` : ""}`, label);
    node.type = "button";
    attrs.forEach(([name, value]) => node.setAttribute(name, value));
    return node;
  }

  function noteRow(it) {
    const id = text(it.memory_id);
    const state = left(it);
    const row = el("div", "settings-row sl-selectable sl-note",
      el("div", "", el("strong", "", text(it.body) || t("내용 없음", "No text")), el("div", "wb-item-sub", [about(it), gone(it) ? targetState(it) : ""].filter(Boolean).join(" · "))));
    row.tabIndex = 0;
    row.setAttribute("data-mem-row", "");
    row.setAttribute("data-mem-id", id);
    row.setAttribute("data-sl-item-id", `memory:${id}`);
    const confirm = el("span", "sl-inline-confirm",
      el("p", "", t("이 메모를 삭제할까요? 삭제한 기록은 운영 이력에 남습니다.", "Delete this note? The deletion stays in the audit history.")),
      button(t("삭제", "Delete"), "cs-btn-accent", ["data-mem-del-yes", ""], ["data-action-risk", "write"]),
      button(t("취소", "Cancel"), "", ["data-mem-del-no", ""], ["data-action-surface", "none"]));
    confirm.setAttribute("data-mem-del-confirm", "");
    confirm.hidden = true;
    row.append(el("div", "toolbar-inline", gone(it) ? P.parts().badge(t("확인 필요", "Check"), "sre") : null, P.parts().badge(state.text, state.tone),
      days(it) == null ? null : button(t("14일 연장", "Add 14 days"), "", ["data-mem-extend", ""], ["data-action-risk", "write"]),
      button(t("삭제", "Delete"), "", ["data-mem-del-ask", ""], ["data-action-surface", "none"]), confirm));
    return row;
  }

  function openForm(kind, ref) {
    const box = byId("slMemoryCreateBox");
    if (!box) return;
    if (kind) {
      byId("slMemCreateScope").value = kind;
      drawTargets();
      const field = byId(kind === "resource" ? "slMemCreateResource" : "slMemCreateScopeRef");
      if (field && ref) field.value = ref;
    }
    box.open = true;
    box.scrollIntoView({ block: "nearest" });
    byId("slMemCreateBody")?.focus();
  }

  function drawNotes() {
    const box = byId("slMemoryList");
    if (!box) return;
    const count = byId("slMemoryCount");
    const size = byId("slMemorySizeBadge");
    if (count) count.textContent = "";
    if (size) size.textContent = "";
    if (waiting("memory")) return box.replaceChildren(P.parts().loading(3));
    if (!answer()) return box.replaceChildren(P.parts().failure(failed("memory").error, failed("memory").retry));
    const all = items();
    const shown = chosen();
    if (count) count.textContent = shown.length === all.length ? notes(all.length) : t(`${num(all.length)}건 중 ${num(shown.length)}건`, `${num(shown.length)} of ${num(all.length)}`);
    if (size) {
      const bytes = all.reduce((sum, it) => sum + new TextEncoder().encode(text(it.body)).length, 0);
      size.textContent = t(`메모 크기 ${window.fdaiFormatBytes ? window.fdaiFormatBytes(bytes) : `${bytes} B`}`, `Size of the notes ${window.fdaiFormatBytes ? window.fdaiFormatBytes(bytes) : `${bytes} B`}`);
    }
    if (shown.length) return box.replaceChildren(el("div", "sl-rows", ...shown.map(noteRow)));
    const empty = filtered() && all.length
      ? P.parts().state("empty", { title: t("조건에 맞는 메모가 없습니다", "No note matches") })
      : P.parts().state("empty", { title: t("저장한 메모가 없습니다", "No notes yet"), text: t("정기 작업 시간이나 주의할 점처럼, 다음 담당자가 알아야 할 내용을 남겨 두세요. AI 채팅도 답할 때 함께 봅니다.", "Write down what the next person should know, such as regular jobs or things to watch out for. The AI chat uses the notes in its answers.") });
    empty.id = "slMemoryEmpty";
    empty.append(filtered() && all.length ? button(t("필터 초기화", "Clear filters"), "", ["data-sl-memory-reset", ""]) : button(t("첫 메모 남기기", "Write the first note"), "cs-btn-accent", ["data-sl-memory-new", ""]));
    box.replaceChildren(empty);
  }

  /** The choices follow the kind of target: one subscription, the known resource groups, or a typed resource. */
  function drawTargets() {
    const kind = byId("slMemCreateScope")?.value || "subscription";
    const field = byId("slMemCreateScopeRefField");
    const select = byId("slMemCreateScopeRef");
    if (!field || !select) return;
    field.hidden = kind !== "resource-group";
    byId("slMemCreateResourceField").hidden = kind !== "resource";
    byId("slMemCreateScopeRefLabel").textContent = t("어느 리소스 그룹인가요", "Which resource group");
    const before = select.value;
    const groups = list(answer()?.available_scopes).filter((s) => s.kind === "resource-group").map((s) => text(s.value));
    select.replaceChildren(...(groups.length ? groups : [""]).map((name) => {
      const option = el("option", "", name || t("불러온 리소스 그룹이 없음", "No resource group was read"));
      option.value = name;
      return option;
    }));
    if (groups.includes(before)) select.value = before;
  }

  function createTarget() {
    const kind = byId("slMemCreateScope")?.value || "subscription";
    const ref = kind === "subscription" ? "subscription" : text(byId(kind === "resource" ? "slMemCreateResource" : "slMemCreateScopeRef")?.value);
    return { scope: kind, scope_ref: ref };
  }

  /* ---------- Other cards ---------- */
  const resources = () => list(answer()?.observed_ontology_scopes);
  function resourceName(sc) {
    const name = text(sc.resource_name || sc.resource_id);
    // A role assignment is named by a GUID, which says nothing on its own.
    const role = /(?:^|\/)([^/]+)\/providers\/microsoft\.authorization\/roleassignments\/[^/]+$/i.exec(text(sc.resource_id));
    return role ? t(`${role[1]}의 역할 할당`, `Role assignment on ${role[1]}`) : name;
  }
  const isGroup = (sc) => text(sc.resource_group) === text(sc.resource_name);

  function drawResources() {
    const box = byId("slMemoryRefList");
    const count = byId("slMemoryRefCount");
    if (!box || !count) return;
    const rows = resources();
    count.textContent = answer() ? t(`전체 ${num(answer().ontology_resources_count ?? rows.length)}개 중 최근 ${num(rows.length)}개`, `Latest ${num(rows.length)} of ${num(answer().ontology_resources_count ?? rows.length)}`) : "";
    box.replaceChildren(P.parts().list(rows.map((sc) => ({
      title: resourceName(sc),
      sub: isGroup(sc) ? t("리소스 그룹", "Resource group") : text(sc.resource_group),
      end: P.when(sc.updated_at),
      onOpen: (trigger) => open(`memory-scope:${text(sc.resource_id)}`, trigger),
    })), { empty: { title: t("읽은 리소스가 없습니다", "No resource was read") } }));
    box.querySelectorAll(".fp-row").forEach((node, i) => node.setAttribute("data-sl-item-id", `memory-scope:${text(rows[i].resource_id)}`));
  }

  function drawRules() {
    const body = byId("slRetentionPolicyBody");
    if (!body) return;
    const rows = list(answer()?.retention_policies);
    byId("slRetentionPolicyCountBadge").textContent = answer() ? t(`${num(rows.length)}개`, num(rows.length)) : "";
    const modal = byId("slMemModalRetCount");
    if (modal) modal.textContent = answer() ? t(`${num(rows.length)}개`, num(rows.length)) : t("미측정", "Not measured");
    if (!rows.length) {
      const cell = el("td", "cell-muted", answer() ? t("정한 보관 규칙이 없습니다.", "No rule is set.") : t("보관 규칙을 불러오지 못했습니다.", "The rules could not be read."));
      cell.colSpan = 4;
      return body.replaceChildren(el("tr", "", cell));
    }
    body.replaceChildren(...rows.map((p) => {
      const tr = el("tr", "sl-selectable", el("td", "cell-strong", word(RECORDS, p.fact_family)), el("td", "", word(WAYS, p.deletion_method)), el("td", "cell-muted", word(REASONS, p.purpose)), el("td", "cell-muted", word(STORES, p.archive_class)));
      tr.tabIndex = 0;
      tr.setAttribute("data-sl-item-id", `retention:${text(p.policy_id)}`);
      return tr;
    }));
  }

  const MERGE = { draft: ["검토 전", "To review"], approved: ["합치기로 함", "Accepted"], promoted: ["합침", "Merged"], rejected: ["합치지 않음", "Not merged"], rolled_back: ["되돌림", "Undone"] };
  function drawMerged() {
    const box = byId("slMemoryCompactionBody");
    if (!box) return;
    const rows = list(answer()?.compactions);
    byId("slMemoryCompactionSummary").textContent = answer() ? notes(rows.length) : "";
    box.replaceChildren(rows.length
      ? P.parts().list(rows.map((c) => ({ badge: P.parts().badge(word(MERGE, c.state) || t("기록됨", "Recorded"), "neutral"), title: target(c), sub: kindName(c.scope), end: P.when(c.created_at) })))
      : P.parts().state("empty", { title: answer() ? t("합친 메모가 없습니다", "No notes were merged") : t("기록을 불러오지 못했습니다", "The records could not be read") }));
  }

  function drawFigures() {
    const all = items();
    const soon = all.filter((it) => days(it) != null && days(it) > 0 && days(it) <= 7).length;
    const over = all.filter((it) => days(it) === 0).length;
    const latest = all.map((it) => text(it.created_at)).sort().pop();
    const loading = waiting("memory");
    const value = (n) => (answer() ? num(n) : "");
    P.figures("slMemoryFigures", [
      { label: t("저장한 메모", "Notes"), loading, value: value(all.length), unit: t("건", "") },
      { label: t("7일 안에 끝나는 메모", "Ending within 7 days"), loading, value: value(soon), unit: t("건", ""), alert: soon > 0 },
      { label: t("기한이 지난 메모", "Expired"), loading, value: value(over), unit: t("건", ""), alert: over > 0, note: over ? t("연장하거나 삭제하세요", "Extend or delete them") : "" },
      { label: t("마지막 메모", "Latest note"), loading, value: answer() ? (latest ? P.when(latest) : t("없음", "None")) : "" },
    ]);
  }

  function draw() {
    drawFigures();
    drawNotes();
    drawTargets();
    drawResources();
    drawRules();
    drawMerged();
  }

  /* ---------- Drawer ---------- */
  function open(id, trigger) {
    const view = describe(id);
    if (view) P.parts().drawer.open({ id, ...view }, trigger);
  }

  function describeNote(key) {
    const it = items().find((x) => text(x.memory_id).toLowerCase() === key.toLowerCase());
    if (!it) return null;
    const state = left(it);
    return {
      title: text(it.body).length > 60 ? `${text(it.body).slice(0, 60)}…` : text(it.body),
      badge: state,
      meta: about(it),
      summary: text(it.body),
      facts: [[t("대상", "About"), target(it)], [t("대상 종류", "Kind"), kindName(it.scope)], [t("남은 기한", "Time left"), state.text], [t("남긴 때", "Written"), P.when(it.created_at)], it.target_state ? [t("대상의 지금", "Its target now"), targetState(it)] : null].filter(Boolean),
      next: {
        text: gone(it) ? t("대상이 없으면 이 메모를 삭제하고, 이름이 바뀌었으면 새 이름으로 다시 남기세요.", "Delete this note if its target is gone. If the name changed, write it again with the new name.") : days(it) == null ? t("필요 없어지면 목록에서 삭제하세요.", "Delete it in the list when it is no longer needed.") : days(it) <= 7 ? t("계속 필요하면 목록에서 14일 연장하고, 아니면 삭제하세요.", "Add 14 days in the list if you still need it. Otherwise delete it.") : t("할 일은 없습니다.", "Nothing needs to be done."),
        links: text(it.scope) === "subscription" || gone(it) ? [] : [link(text(it.scope_ref))],
      },
      refs: [[t("메모 ID", "Note ID"), it.memory_id], [t("대상 원본 값", "Stored target"), it.scope_ref]],
    };
  }

  function describeResource(key) {
    const sc = resources().find((x) => [x.resource_id, x.resource_name].some((v) => text(v).toLowerCase() === key.toLowerCase()));
    if (!sc) return null;
    const name = text(sc.resource_name);
    const mine = items().filter((it) => text(it.scope_ref).toLowerCase() === name.toLowerCase());
    return {
      title: resourceName(sc),
      badge: { text: mine.length ? t(`메모 ${num(mine.length)}건`, `${num(mine.length)} notes`) : t("메모 없음", "No notes"), tone: "neutral" },
      summary: t("최근에 정보가 바뀐 리소스입니다. 기억해 둘 내용이 있으면 메모를 남기세요.", "This resource changed recently. Write a note if there is something to remember."),
      facts: [isGroup(sc) ? null : [t("리소스 그룹", "Resource group"), text(sc.resource_group)], [t("정보가 바뀐 때", "Changed"), P.when(sc.updated_at)]].filter(Boolean),
      sections: mine.length ? [{ title: t("이 리소스의 메모", "Notes on this resource"), list: mine.map((it) => ({ name: text(it.body), sub: left(it).text })) }] : [],
      next: { links: [{ label: t("메모 남기기", "Write a note"), onClick: () => { P.parts().drawer.close(); openForm(isGroup(sc) ? "resource-group" : "resource", name); } }, link(text(sc.resource_id))] },
      refs: [[t("리소스 ID", "Resource ID"), sc.resource_id], [t("기록 버전", "Record version"), sc.revision]],
    };
  }

  function describeRule(key) {
    const p = list(answer()?.retention_policies).find((x) => text(x.policy_id).toLowerCase() === key.toLowerCase());
    if (!p) return null;
    const keeps = text(p.deletion_method) === "retain";
    const none = keeps ? t("지우지 않으므로 기간이 없음", "not deleted, so there is no period") : t("기간을 정하지 않음", "no period is set");
    return {
      title: word(RECORDS, p.fact_family),
      badge: { text: word(WAYS, p.deletion_method), tone: "neutral" },
      summary: keeps ? t("이 기록은 자동으로 지우지 않고 계속 보관합니다.", "This record is never deleted automatically.") : Number(p.hot_retention_seconds) > 0 || Number(p.warm_retention_seconds) > 0 ? t("보관 기간이 끝나면 지웁니다.", "It is deleted when its period ends.") : t("지울 수 있는 기록이지만 보관 기간을 정하지 않았습니다.", "It may be deleted, but no period is set."),
      facts: [[t("이유", "Reason"), word(REASONS, p.purpose)], [t("보관 위치", "Storage"), word(STORES, p.archive_class)], [t("빠른 저장소에 두는 기간", "Time in fast storage"), period(p.hot_retention_seconds), none], [t("중간 저장소에 두는 기간", "Time in middle storage"), period(p.warm_retention_seconds), none], [t("규칙을 정한 때", "Rule set"), P.when(p.recorded_at)]],
      next: null,
      refs: [[t("규칙 ID", "Rule ID"), p.policy_id], [t("기록 코드", "Record code"), p.fact_family]],
    };
  }

  function describe(id) {
    const m = /^(memory|memory-scope|retention):(.+)$/i.exec(id);
    return m ? { memory: describeNote, "memory-scope": describeResource, retention: describeRule }[m[1].toLowerCase()](m[2]) : null;
  }

  byId("slMemCreateScope")?.addEventListener("change", drawTargets);
  document.addEventListener("click", (ev) => {
    if (ev.target?.closest?.("#slMemoryNewBtn, [data-sl-memory-new]")) openForm();
  });

  window.fdaiMemoryScreen = {
    drawNotes,
    target: createTarget,
    exportRows: () => chosen().map((it) => ({ id: it.memory_id, scope: it.scope, scope_ref: it.scope_ref, body: it.body, days_remaining: days(it), created_at: it.created_at })),
  };
  P.screen("settings-memory", { sources: ["memory"], draw, describe });
})();
