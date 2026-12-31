// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ---- change policies: what every change has to pass, and the examples of standard changes ---- */
    const PL_MODES = {
      shadow: { tone: "neutral", name: ["관찰만", "Watch only"], say: ["실행하지 않고 어떻게 바꿀지만 기록합니다.", "Nothing runs. Only what would change is recorded."] },
      enforce: { tone: "live", name: ["승인 후 적용", "Applied after approval"], say: ["사람이 승인하면 실제로 적용합니다.", "It is applied once a person approves."] },
    };
    const PL_RISK = {
      A1: ["낮음", "Low"], A2: ["보통 이하", "Medium or lower"], A3: ["높음 이하", "High or lower"],
    };
    /** The built-in examples in plain words. Another template shows its own title. */
    const PL_TEMPLATES = {
      "std.tls-cert-rotation": { icon: "certificate", name: ["TLS 인증서 교체", "TLS certificate rotation"], say: ["만료되기 전에 TLS 인증서를 새 것으로 바꿉니다.", "Replaces a TLS certificate before it expires."] },
      "std.nonprod-autoscale-tuning": { icon: "compute.vm-scale-set", name: ["비운영 환경 자동 확장 조정", "Autoscale tuning outside production"], say: ["운영 환경이 아닌 곳에서 자동 확장의 최소와 최대 개수를 조정합니다.", "Adjusts the lowest and highest number of instances outside production."] },
      "std.change-summary-publish": { icon: "document", name: ["변경 요약 게시", "Change summary publishing"], say: ["끝난 변경의 내용과 결과를 문서로 게시합니다.", "Publishes what a finished change did and how it ended."] },
    };
    const PL_UNDO = {
      "rb.restore-previous-keyvault-secret-version": ["Key Vault의 이전 버전으로 되돌림", "Back to the previous version in Key Vault"],
      "rb.git-revert-hpa-manifest": ["Git의 이전 설정으로 되돌림", "Back to the previous setting in Git"],
      "rb.pr-revert": ["Pull Request를 되돌림", "The pull request is reverted"],
    };
    const PL_GUARDS = {
      stop_condition: { name: ["중지 조건", "Stop condition"], short: ["문제가 보이면 바로 멈춤", "Stops as soon as something goes wrong"], say: ["변경 중에 정해 둔 이상 신호가 나타나면 남은 작업을 멈춥니다. 멈출 조건이 없는 변경은 실행할 수 없습니다.", "The rest of a change stops when a signal set beforehand appears. A change without such a condition cannot run."] },
      tested_rollback: { name: ["확인된 되돌리기", "Tested rollback"], short: ["되돌리는 방법을 미리 확인", "The way back is checked beforehand"], say: ["원래 상태로 되돌리는 방법이 있고, 그 방법이 동작하는지 미리 확인되어야 합니다.", "There has to be a way back to the earlier state, and it has to be known to work."] },
      blast_radius_limit: { name: ["영향 범위 한도", "Impact limit"], short: ["바꿀 수 있는 리소스 수를 제한", "Limits how many resources may change"], say: ["한 번에 바꿀 수 있는 리소스 수를 정해 둡니다. 한도를 넘는 변경은 실행하지 않습니다.", "The number of resources that one change may touch is fixed. A change beyond it does not run."] },
      successful_dry_run: { name: ["사전 점검", "Dry run"], short: ["실제로 바꾸기 전에 결과를 확인", "Checks the result before the real change"], say: ["리소스를 바꾸지 않고 먼저 실행해 보고, 예상한 결과가 나와야 실제로 적용합니다.", "The change is first tried without touching anything. It is applied only when the result is as expected."] },
      logical_target_lock: { name: ["대상 잠금", "Target lock"], short: ["같은 대상을 동시에 바꾸지 않음", "No two changes to one target at once"], say: ["한 대상을 바꾸는 동안 다른 변경이 그 대상을 건드리지 못하게 합니다.", "While a target is being changed, no other change can touch it."] },
      stable_idempotency_key: { name: ["중복 실행 방지", "No double run"], short: ["같은 변경을 두 번 실행하지 않음", "The same change never runs twice"], say: ["같은 요청이 다시 들어와도 한 번만 실행합니다.", "A request that arrives again still runs only once."] },
      two_phase_audit: { name: ["실행 전후 기록", "Record before and after"], short: ["시작하기 전과 끝난 뒤에 모두 기록", "Recorded before it starts and after it ends"], say: ["무엇을 바꿀지 실행 전에 기록하고, 결과를 실행 후에 다시 기록합니다. 기록하지 못하면 실행하지 않습니다.", "What will change is recorded beforehand and the result afterwards. Without the record, the change does not run."] },
    };
    const PL_SERVICES = { github: "GitHub", azure_devops: "Azure DevOps", gitlab: "GitLab", servicenow: "ServiceNow", jira_service_management: "Jira Service Management" };
    const pl = { mode: "all" };

    const plKnown = (tpl) => PL_TEMPLATES[tpl.template_id] || {};
    const plName = (tpl) => gcT(plKnown(tpl).name) || String(tpl.title || "").trim() || gcTx("이름 없는 표준 변경", "Standard change without a name");
    const plMode = (tpl) => PL_MODES[String(tpl.promotion_mode || "shadow").toLowerCase()] || PL_MODES.shadow;
    const plLimit = (tpl) => (Number(tpl.max_blast_radius_resources) > 0 ? gcTx(`최대 ${tpl.max_blast_radius_resources}개`, `Up to ${tpl.max_blast_radius_resources}`) : "");
    const plServices = (list) => (list || []).map((id) => PL_SERVICES[id] || gcKeyWords(id)).join(", ");
    const plRows = () => (plScreen.state.data?.standard_templates || []).filter((tpl) => pl.mode === "all" || plMode(tpl) === PL_MODES[pl.mode]);
    const plContext = (id) => ({ source_domain: "governance", source_panel: "change-policies", entity_kind: "governance_doc", entity_id: id });

    const plScreen = gcScreen({
      id: "change-policies",
      url: () => "/api/v1/changes/policies",
      usable: (body) => (Array.isArray(body.standard_templates) ? body : null),
      restore: () => {
        const mode = window.FdaiUrlState?.getParam?.("mode", "") || "";
        pl.mode = PL_MODES[mode] ? mode : "all";
      },
      draw: plDraw,
      openLinked: plOpenLinked,
    });
    function plChoose(mode) {
      pl.mode = mode;
      window.FdaiUrlState?.set({ mode: mode === "all" ? null : mode }, { push: true });
      plDraw(plScreen.state);
    }

    function plOpenTemplate(tpl, trigger) {
      const mode = plMode(tpl);
      const name = plName(tpl);
      return window.FdaiParts.drawer.open({
        id: `standard-${tpl.template_id}`,
        title: name,
        badge: { text: gcT(mode.name), tone: mode.tone },
        meta: gcTx("표준 변경 예시", "Example of a standard change"),
        summary: [gcT(plKnown(tpl).say), gcT(mode.say)],
        facts: [
          [gcTx("바꿀 수 있는 리소스", "Resources it may change"), plLimit(tpl), gcTx("한도를 정하지 않았습니다", "No limit is set")],
          [gcTx("허용 위험도", "Allowed risk"), gcT(PL_RISK[tpl.max_risk_tier]), gcTx("위험도를 정하지 않았습니다", "No risk is set")],
          [gcTx("필요한 성공률", "Success rate needed"), Number(tpl.min_success_score_pct) > 0 ? gcTx(`${tpl.min_success_score_pct}% 이상`, `${tpl.min_success_score_pct}% or more`) : "", gcTx("기준을 정하지 않았습니다", "No rate is set")],
          [gcTx("사전 점검", "Dry run"), tpl.requires_dry_run ? gcTx("필요함", "Required") : gcTx("필요 없음", "Not required")],
          [gcTx("되돌리는 방법", "Way back"), gcT(PL_UNDO[tpl.rollback_contract_id]) || (tpl.rollback_contract_id ? gcTx("정해져 있음", "Defined") : ""), gcTx("되돌리는 방법이 없습니다", "There is no way back")],
        ],
        sections: [gcDrawerTools(tpl, name, gcTx(`표준 변경 검토: ${name}`, `Review the standard change: ${name}`), { template_id: tpl.template_id })],
        next: {
          text: gcTx("할 일은 없습니다. 이 목록에 있어도 실제 변경은 사람이 승인해야 합니다.", "Nothing needs to be done. A real change still needs a person's approval."),
          links: gcLinks({ panel: "change-requests", label: gcTx("변경 요청 열기", "Open the change requests"), href: "/operations/change-requests" }),
        },
        refs: [[gcTx("표준 변경 코드", "Standard change code"), tpl.template_id], [gcTx("조치 코드", "Action code"), tpl.action_type_id], [gcTx("위험 등급 코드", "Risk code"), tpl.max_risk_tier], [gcTx("되돌리기 코드", "Rollback code"), tpl.rollback_contract_id]],
        context: plContext(String(tpl.template_id)),
      }, trigger);
    }
    function plOpenGuard(id, trigger) {
      const def = PL_GUARDS[id];
      return window.FdaiParts.drawer.open({
        id: `guard-${id}`,
        title: gcT(def.name),
        meta: gcTx("모든 변경에 필요한 안전장치", "Safeguard that every change needs"),
        summary: [gcT(def.say)],
        next: { text: gcTx("할 일은 없습니다.", "Nothing needs to be done."), links: gcLinks({ panel: "promotion-gates", label: gcTx("자동화 적용 심사 열기", "Open the automation review"), href: "/governance/promotion-gates" }) },
        refs: [[gcTx("안전장치 코드", "Safeguard code"), id]],
        context: plContext(id),
      }, trigger);
    }
    function plOpenLinked(id) {
      const data = plScreen.state.data;
      if (!data) return false;
      const key = String(id).replace(/^(standard|guard)-/, "");
      if (id.startsWith("guard-")) return PL_GUARDS[key] ? plOpenGuard(key) : false;
      const tpl = data.standard_templates.find((t) => t.template_id === key);
      return tpl ? plOpenTemplate(tpl) : false;
    }

    const plSummaryLines = (data) => [
      `## ${gcTx("변경 정책 · 표준 카탈로그", "Change policies and standard changes")}`,
      `- ${gcTx("안전장치", "Safeguards")}: ${(data.seven_safeguards || []).map((id) => gcT(PL_GUARDS[id]?.name)).filter(Boolean).join(", ")}`,
      ...plRows().map((tpl) => `- ${plName(tpl)}: ${[gcT(plMode(tpl).name), plLimit(tpl) && gcTx(`리소스 ${plLimit(tpl)}`, `${plLimit(tpl)} resources`)].filter(Boolean).join(", ")}`),
    ];

    function plDraw(st) {
      const host = plScreen.host();
      const parts = window.FdaiParts;
      const wait = gcWaiting(plScreen, st, gcTx("변경 정책을 불러오지 못했습니다", "The change policies could not be read"));
      if (wait) { host.replaceChildren(wait); return; }
      const data = st.data;
      const all = data.standard_templates;
      const rows = plRows();
      const counts = Object.keys(PL_MODES).map((key) => all.filter((tpl) => plMode(tpl) === PL_MODES[key]).length);
      const modes = parts.chips({ label: gcTx("적용 상태 필터", "Filter by state"), active: pl.mode, onChange: plChoose, items: [{ key: "all", label: gcTx("전체", "All"), count: all.length }, ...Object.entries(PL_MODES).map(([key, def], i) => ({ key, label: gcT(def.name), count: counts[i] }))] });
      const more = gcMore([
        { id: "govChgCopyMdBtn", label: gcTx("요약 복사", "Copy summary"), surface: "copy", run: (btn) => govCopyMarkdownSafe(plSummaryLines(data).join("\n"), gcTx("변경 정책 요약", "Summary of the change policies"), btn) },
        { id: "govChgExportJsonlBtn", label: gcTx("목록 내려받기", "Download the list"), surface: "download", run: (btn) => govExportJsonlSafe(rows, "governance-change-policies.jsonl", btn) },
        { id: "govChgCopySummaryBtn", label: gcTx("요약 데이터 복사", "Copy summary data"), surface: "copy", run: (btn) => govCopyJsonSafe({ mode_filter: pl.mode, safeguards_required: data.seven_safeguards, standard_templates: rows }, gcTx("변경 정책 요약", "Summary of the change policies"), btn) },
        { id: "govChgChecklistBtn", label: gcTx("체크리스트에 추가", "Add to checklist"), run: (btn) => govAddChecklistItem(gcTx(`표준 변경 ${rows.length}건의 안전장치 확인`, `Check the safeguards of ${rows.length} standard changes`), { mode: pl.mode, visible_templates: rows.length }, btn) },
        { id: "govChgPrintBtn", label: gcTx("인쇄", "Print"), run: () => govPrintView(gcTx("변경 정책 · 표준 카탈로그", "Change policies and standard changes")) },
      ]);
      const none = parts.state("empty", { title: all.length ? gcTx("조건에 맞는 표준 변경이 없습니다", "No standard change matches") : gcTx("표준 변경이 없습니다", "There is no standard change") });
      if (all.length) none.append(parts.button({ label: gcTx("필터 초기화", "Reset filters"), onClick: () => plChoose("all") }));
      const guards = gcCard(gcTx("모든 변경에 필요한 안전장치", "Safeguards that every change needs"), { count: gcTx(`${(data.seven_safeguards || []).length}가지`, String((data.seven_safeguards || []).length)) },
        gcEl("ul", { className: "fp-list gc-guards" }, (data.seven_safeguards || []).filter((id) => PL_GUARDS[id]).map((id) => gcEl("li", null, parts.row({ title: gcT(PL_GUARDS[id].name), sub: gcT(PL_GUARDS[id].short), onOpen: (node) => plOpenGuard(id, node) })))));
      const examples = gcCard(gcTx("표준 변경 예시", "Examples of standard changes"), { count: rows.length === all.length ? gcTx(`${all.length}건`, String(all.length)) : gcTx(`${all.length}건 중 ${rows.length}건`, `${rows.length} of ${all.length}`) },
        gcEl("div", { className: "gc-tools" }, gcEl("div", { className: "fp-toolbar" }, modes, more)),
        rows.length ? gcEl("ul", { className: "fp-list", id: "govStdTemplateList" }, rows.map((tpl) => gcEl("li", null, parts.row({
          title: plName(tpl),
          sub: gcT(plKnown(tpl).say) || (tpl.action_type_id ? gcNamed(hAction(tpl.action_type_id), tpl.action_type_id) : ""),
          badge: parts.badge(gcT(plMode(tpl).name), plMode(tpl).tone),
          onOpen: (node) => plOpenTemplate(tpl, node),
        })))) : none,
        gcEl("p", { className: "gc-note" }, gcTx("콘솔에 들어 있는 참고용 예시입니다. 여기에 있어도 자동으로 승인되지 않습니다.", "These come with the Console for reference. Being listed here approves nothing.")));
      const fact = (label, value) => gcEl("div", { className: "gc-fact" }, gcEl("dt", null, label), gcEl("dd", null, value || gcTx("기록 없음", "Not recorded")));
      const limits = all.map((tpl) => Number(tpl.max_blast_radius_resources)).filter((n) => n > 0);
      const rates = all.map((tpl) => Number(tpl.min_success_score_pct)).filter((n) => n > 0);
      const rules = gcCard(gcTx("승인과 보류", "Approval and holds"), {},
        gcEl("dl", { className: "gc-facts" },
          fact(gcTx("실제 변경의 승인", "Approval of real changes"), gcTx("항상 사람이 FDAI에서", "Always a person, in FDAI")),
          fact(gcTx("ServiceNow · Jira 승인", "ServiceNow and Jira approval"), gcTx("FDAI 승인을 대신하지 않음", "Does not replace it")),
          fact(gcTx("긴급 · 높음 장애 대응 중", "During a critical or high incident"), gcTx("긴급 변경 외에는 보류", "Held, except emergency changes")),
          fact(gcTx("한 번에 바꾸는 리소스", "Resources per change"), limits.length ? gcTx(`최대 ${Math.max(...limits)}개`, `Up to ${Math.max(...limits)}`) : ""),
          fact(gcTx("필요한 성공률", "Success rate needed"), rates.length ? gcTx(`${Math.min(...rates)}% 이상`, `${Math.min(...rates)}% or more`) : "")),
        gcEl("div", { className: "fp-toolbar" }, gcLinks(
          { panel: "change-requests", label: gcTx("변경 요청", "Change requests"), href: "/operations/change-requests" },
          { panel: "change-calendar", label: gcTx("변경 일정", "Change calendar"), href: "/operations/change-calendar" }).map((l) => parts.button(l))));
      const bridges = gcCard(gcTx("연결할 수 있는 서비스", "Services that can be connected"), {},
        gcEl("dl", { className: "gc-facts" },
          fact(gcTx("배포 도구", "Deployment tools"), plServices(data.cicd_gates)),
          fact(gcTx("업무 관리 도구", "Service desks"), plServices(data.itsm_bridges))),
        gcEl("div", { className: "fp-toolbar" }, gcLinks({ panel: "integrations", label: gcTx("연동 설정", "Integration settings"), href: "/settings/integrations" }).map((l) => parts.button(l))));
      host.replaceChildren(gcEl("div", { className: "fp-split" }, gcEl("div", { className: "fp-stack" }, examples, guards), gcEl("div", { className: "fp-stack" }, rules, bridges)));
    }
