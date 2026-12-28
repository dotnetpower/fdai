    /* ---- agent tools: each action FDAI knows and each workflow made of actions ---- */
    const TL_KINDS = { action: ["실행 작업", "Actions", "Action"], workflow: ["자동화 워크플로", "Workflows", "Workflow"] };
    const tlKind = (row) => gcTx(TL_KINDS[row.kind][0], TL_KINDS[row.kind][2]);
    const TL_STATES = {
      ready: { name: ["사용 가능", "Usable"], tone: "live" },
      review: { name: ["검토 필요", "Needs review"], tone: "human" },
      off: { name: ["비활성", "Turned off"], tone: "neutral" },
    };
    /** How much an action changes, from the weakest to the strongest. */
    const TL_EFFECTS = {
      A0: { name: ["읽기만 함", "Reads only"], tone: "neutral" },
      A1: { name: ["표시만 바꿈", "Changes labels only"], tone: "neutral" },
      A2: { name: ["설정을 바꿈", "Changes settings"], tone: "neutral" },
      A3: { name: ["동작에 영향", "Affects running services"], tone: "neutral" },
      A4: { name: ["되돌릴 수 없음", "Cannot be undone"], tone: "human" },
    };
    const TL_FIELDS = {
      ops: ["운영", "Operations"], remediate: ["문제 조치", "Fixing problems"], governance: ["규칙과 권한", "Rules and permissions"], tool: ["외부 도구", "External tools"], workflow: ["자동화 워크플로", "Workflows"],
    };
    const TL_VERBS = {
      update: ["설정 변경", "Change a setting"], attach: ["연결", "Attach"], detach: ["연결 해제", "Detach"], disable: ["끄기", "Turn off"], delete: ["삭제", "Delete"], failover: ["예비로 전환", "Fail over"],
      purge: ["완전히 비우기", "Purge"], create: ["만들기", "Create"], restart: ["재시작", "Restart"], revert: ["되돌리기", "Revert"], rotate: ["교체", "Rotate"], scale: ["크기 조정", "Scale"], enable: ["켜기", "Turn on"], quarantine: ["격리", "Isolate"], tag: ["태그 변경", "Change tags"], read: ["읽기", "Read"],
    };
    const TL_UNDO = {
      pr_revert: ["변경을 만든 PR을 되돌립니다", "Reverts the pull request of the change"], scripted: ["준비된 순서로 이전 설정을 되돌립니다", "Restores the earlier setting with a prepared procedure"],
      snapshot_restore: ["미리 저장한 상태로 복원합니다", "Restores a snapshot taken before"], pitr: ["지정한 시점으로 복원합니다", "Restores to a point in time"], state_forward_only: ["되돌리지 않고 새 상태에서 다시 진행합니다", "Goes on from the new state instead of going back"],
    };
    const TL_AUTONOMY = { enforce_auto: ["승인 없이 할 수 있음", "Allowed without approval"], enforce_hil: ["사람이 승인한 뒤", "After a person approves"], shadow_only: ["관찰만 함", "Observes only"] };
    const TL_REACH = { resource: ["리소스 1개", "One resource"], resource_group: ["리소스 그룹 전체", "The whole resource group"], subscription: ["구독 전체", "The whole subscription"] };
    /** Actions that the shared tables of this page do not name: [Korean name, English name, Korean text, English text]. */
    const TL_WORDS = {
      "remediate.block-ca-named-location": ["공격 IP를 로그인 차단 목록에 추가", "Block attacking addresses at sign-in", "비밀번호 대입 공격이 확인된 IP 대역을 Entra 조건부 액세스의 차단 위치에 추가합니다.", "Adds address ranges of a confirmed password attack to the blocked locations of Entra Conditional Access."],
      "remediate.deploy-security-sensor": ["보안 센서 설치", "Install a security sensor", "Defender 같은 보안 센서가 없는 서버나 워크로드에 센서를 설치합니다.", "Installs a security sensor such as Defender on a workload that has none."],
      "remediate.emergency-patch-workload": ["긴급 보안 패치 적용", "Apply an emergency security patch", "실제 공격에 쓰이는 취약점이 드러난 워크로드에 패치를 적용합니다.", "Patches an exposed workload with a vulnerability that is used in real attacks."],
      "remediate.enforce-ai-mcp-guardrail": ["AI 사용 보호 설정 적용", "Apply the protection of AI use", "AI 모델 게이트웨이에 유해 내용과 프롬프트 공격 차단, 도구 사용 제한을 적용합니다.", "Applies content safety, prompt attack filtering and tool limits to an AI model gateway."],
      "remediate.enforce-ca-mfa-policy": ["다단계 인증 정책 복구", "Restore the multifactor sign-in policy", "바뀌거나 꺼진 Entra 다단계 인증 정책을 원래 설정으로 되돌립니다.", "Restores an Entra multifactor policy that was changed or turned off."],
      "remediate.enforce-edr-hardening-policy": ["단말 보호 정책 적용", "Apply the endpoint protection policy", "보안 센서가 꺼지지 않게 하고 위험한 드라이버를 막는 정책을 적용합니다.", "Keeps the security sensor from being turned off and blocks dangerous drivers."],
      "remediate.remove-rogue-app-credential": ["승인되지 않은 앱 비밀 삭제", "Remove an unapproved app credential", "Entra 앱에 허가 없이 추가된 비밀이나 인증서를 삭제합니다.", "Removes a secret or certificate that was added to an Entra app without approval."],
      "remediate.revoke-entra-sessions": ["침해된 계정 로그인 끊기", "Sign out a compromised account", "침해가 의심되는 Entra 계정의 모든 로그인을 끊습니다.", "Ends every session of an Entra account that may be compromised."],
      "remediate.revoke-oauth-consent": ["과도한 앱 동의 회수", "Revoke an excessive app consent", "승인되지 않았거나 권한이 지나친 Entra 앱 동의를 회수합니다.", "Revokes an Entra app consent that is unapproved or too broad."],
      "tool.block-cicd-deployment-and-rotate-token": [null, null, "신뢰할 수 없는 배포 파이프라인을 막고 배포 토큰을 바꿉니다.", "Blocks an untrusted deployment pipeline and replaces its token."],
      "tool.mde-isolate-machine": [null, null, "Microsoft Defender로 컴퓨터를 네트워크에서 격리합니다.", "Isolates a machine from the network with Microsoft Defender."],
      "tool.purview-dlp-alert": [null, null, "정보 유출이 의심되는 신호를 Microsoft Purview와 보안 담당 절차로 넘깁니다.", "Passes a suspected data leak to Microsoft Purview and the security team."],
      "tool.revoke-developer-deploy-token": [null, null, "규정을 어겼거나 침해된 개발자 단말의 배포 권한을 회수합니다.", "Revokes the deployment credentials of a non-compliant or compromised developer device."],
      "tool.sync-siem-incident": [null, null, "확인된 보안 문제나 처리 결과를 외부 SIEM의 사고 기록과 맞춥니다.", "Brings a confirmed finding or decision in line with the incident in an external SIEM."],
    };
    const tl = { q: "", kind: "all", status: "all", effect: "all", field: "all", agent: "all", page: 1 };

    function tlActionWords(id, category, description) {
      const own = TL_WORDS[id] || [];
      const named = ACTION_TYPE_KO[id];
      const shared = Object.hasOwn(ACTION_NAMES, id) ? ACTION_NAMES[id] : null;
      const ko = named?.[0] || own[0] || shared?.[0] || H.actionTypeKo(id, category, description).title;
      const text = own[2] || named?.[1] || H.actionTypeKo(id, category, description).summary;
      return { title: gcTx(ko, own[1] || shared?.[1] || gcEnglish(ko) || gcKeyWords(id)), text: gcTx(text, own[3] || gcEnglish(text) || String(description || "")) };
    }
    function tlWorkflowWords(name) {
      const words = H.workflowKo(name, "shadow");
      const text = words.summary.replace(/\s*\([^)]*실행 권한 분리\)\s*$/, "");
      return { title: gcNamed(words.title, name), text: gcTx(text, gcEnglish(text) || gcKeyWords(name)) };
    }
    function tlEffectOf(at) {
      const op = String(at.operation || "").toLowerCase();
      if (at.irreversible || ["delete", "purge"].includes(op)) return "A4";
      if (["failover", "quarantine", "rotate", "restart", "revert", "disable"].includes(op)) return "A3";
      if (op === "tag") return "A1";
      return op === "read" ? "A0" : "A2";
    }
    const tlLifecycle = (raw) => (["deprecated", "disabled", "retired"].includes(raw) ? "off" : ["draft", "review"].includes(raw) ? "review" : "ready");
    /** One row for each tool of the answer. */
    function tlRowsOf(data) {
      const actions = (data?.action_types || []).filter((at) => at?.name).map((at) => {
        const words = tlActionWords(at.name, at.category, at.description);
        return { id: at.name, kind: "action", raw: at, ...words, field: TL_FIELDS[at.category] ? at.category : "ops", effect: tlEffectOf(at), state: tlLifecycle(at.lifecycle), version: at.version, agents: inferSkillAgents(`${at.category || ""} ${at.name}`) };
      });
      const byName = new Map(actions.map((a) => [a.id, a]));
      const workflows = (data?.workflows || []).filter((wf) => wf?.workflow_name).map((wf) => {
        const steps = Object.keys(wf.resolved_action_versions || {});
        const effect = steps.map((name) => byName.get(name)?.effect || "A2").sort().pop() || "A0";
        return { id: `workflow:${wf.workflow_name}`, kind: "workflow", raw: wf, ...tlWorkflowWords(wf.workflow_name), field: "workflow", effect, state: tlLifecycle(wf.lifecycle), version: wf.workflow_version, steps, agents: inferSkillAgents(wf.workflow_name) };
      });
      const older = actions.length || workflows.length ? [] : (data?.skills || data?.items || []).filter((sk) => sk?.id || sk?.name).map((sk) => {
        const id = String(sk.id || sk.name);
        return { id, kind: sk.kind === "workflow" ? "workflow" : "action", raw: sk, ...tlActionWords(id, sk.category, sk.description), field: TL_FIELDS[sk.category] ? sk.category : "ops", effect: "A2", state: tlLifecycle(sk.lifecycle || sk.status), version: sk.version, agents: sk.allowed_agents?.length ? sk.allowed_agents : inferSkillAgents(id) };
      });
      return [...actions, ...workflows, ...older];
    }
    const tlScreen = gcScreen({
      id: "skills",
      url: () => PANEL_API_MAP.skills,
      usable(body) {
        const data = body.data;
        if (![data?.action_types, data?.workflows, data?.skills, data?.items].some(Array.isArray)) return null;
        applyLiveSkills(body);
        return data;
      },
      restore() {
        tl.q = rcParam("q");
        tl.page = 1;
        rcPick(tl, "kind", Object.keys(TL_KINDS));
        rcPick(tl, "status", Object.keys(TL_STATES));
        rcPick(tl, "effect", Object.keys(TL_EFFECTS));
        if (tl.effect === "all") rcPick(tl, "effect", Object.keys(TL_EFFECTS), "risk");
        rcPick(tl, "field", Object.keys(TL_FIELDS), "cat");
        const raw = rcParam("agent");
        tl.agent = raw ? rcAgentOf(raw)?.name || "all" : "all";
      },
      draw: tlDraw,
      openLinked: (id) => tlOpen(id),
    });
    const tlRows = () => tlRowsOf(tlScreen.state.data);
    function tlChoose(patch) {
      Object.assign(tl, patch, { page: 1 });
      const set = (v) => (v === "all" ? null : v);
      window.FdaiUrlState?.set({ kind: set(tl.kind), status: set(tl.status), effect: set(tl.effect), cat: set(tl.field), agent: set(tl.agent), q: tl.q.trim() || null }, { push: true });
      gcDraw(tlScreen);
    }
    /** `skip` leaves one filter out, so that its choices keep their counts. */
    const tlShown = (skip) => tlRows().filter((r) => ["kind", "status", "effect", "field", "agent"].every((key) => key === skip || tl[key] === "all" || (key === "agent" ? r.agents.includes(tl.agent) : key === "status" ? r.state === tl.status : r[key] === tl[key])) && rcHas(tl.q.trim(), r.title, r.text, r.id));

    /* ---- the limits of an action in words ---- */
    const tlSpan = (s) => (s >= 3600 ? gcTx(`${s / 3600}시간`, `${s / 3600} h`) : s >= 60 ? gcTx(`${s / 60}분`, `${s / 60} min`) : gcTx(`${s}초`, `${s} s`));
    const TL_PROPERTY = { public_access: ["공용 접근", "Public access"], purge_protection_enabled: ["삭제 방지", "Purge protection"], tde_enabled: ["데이터 암호화", "Data encryption"], os_type: ["운영체제", "Operating system"], vm_agent_ready: ["VM 에이전트", "VM agent"] };
    const TL_VALUE = { true: ["켜짐", "on"], false: ["꺼짐", "off"], enabled: ["켜짐", "on"], linux: ["Linux", "Linux"] };
    const TL_LINK = { emits_to: ["로그를 보내는 곳", "a log destination"], attached_to: ["붙어 있는 리소스", "an attached resource"], depends_on: ["의존하는 리소스", "a resource it depends on"] };
    function tlBefore(c) {
      switch (c.kind) {
        case "graph_fresh_within_seconds": return gcTx(`리소스 정보가 ${tlSpan(c.value)} 안에 확인된 것`, `Resource data checked within ${tlSpan(c.value)}`);
        case "no_conflicting_open_action_on_resource": return gcTx("같은 리소스에 진행 중인 다른 작업이 없을 것", "No other open action on the same resource");
        case "maintenance_window_active": return gcTx("정해진 작업 시간일 것", "Inside a maintenance window");
        case "resource_property_equals": return gcTx(`${gcT(TL_PROPERTY[c.property]) || c.property}: ${gcT(TL_VALUE[c.value]) || c.value}`, `${gcT(TL_PROPERTY[c.property]) || c.property}: ${gcT(TL_VALUE[c.value]) || c.value}`);
        case "link_exists": return gcTx(`${gcT(TL_LINK[c.link_type]) || c.link_type}가 있을 것`.replace("곳가", "곳이"), `There is ${gcT(TL_LINK[c.link_type]) || c.link_type}`);
        case "link_absent": return gcTx(`${gcT(TL_LINK[c.link_type]) || c.link_type}가 없을 것`.replace("곳가", "곳이"), `There is not ${gcT(TL_LINK[c.link_type]) || c.link_type}`);
        default: return gcKeyWords(c.kind);
      }
    }
    function tlStop(c) {
      const span = c.window_seconds ? tlSpan(c.window_seconds) : "";
      switch (c.kind) {
        case "provider_api_error_streak": return Number(c.count) === 1 ? gcTx("Azure 호출이 한 번이라도 실패하면", "One failed Azure call") : gcTx(`Azure 호출이 ${c.count}번 이어서 실패하면`, `${c.count} failed Azure calls in a row`);
        case "time_box_exceeded_seconds": return gcTx(`${tlSpan(c.seconds)} 안에 끝나지 않으면`, `Not done within ${tlSpan(c.seconds)}`);
        case "dependent_resource_degraded": return gcTx("의존하는 리소스에 문제가 생기면", "A dependent resource gets worse");
        case "error_rate_above": return gcTx(`${span} 동안 오류가 ${gcNum(c.threshold * 100)}%를 넘으면`, `Errors above ${gcNum(c.threshold * 100)}% over ${span}`);
        case "latency_p99_above_ms": return gcTx(`${span} 동안 응답(p99)이 ${gcNum(c.threshold)}ms를 넘으면`, `Response time (p99) above ${gcNum(c.threshold)} ms over ${span}`);
        default: return gcKeyWords(c.kind);
      }
    }
    const tlRowLink = (row) => ({ name: row.title, sub: `${tlKind(row)} · ${gcT(TL_EFFECTS[row.effect].name)}`, onOpen: (node) => tlOpen(row.id, node) });
    const tlContext = (row) => ({ source_domain: "agents", source_panel: "skills", entity_kind: "skill", entity_id: row.id });

    function tlOpen(id, trigger) {
      if (!tlScreen.state.data) return false;
      const rows = tlRows();
      const key = String(id || "").toLowerCase();
      const row = rows.find((r) => r.id.toLowerCase() === key) || rows.find((r) => r.id.toLowerCase() === `workflow:${key}`);
      if (!row) return false;
      const raw = row.raw;
      const action = row.kind === "action";
      const auto = [raw.t0_max_autonomy, raw.t1_max_autonomy].includes("enforce_auto");
      const stage = gcTx("실제 변경을 켜기 전에는 관찰만 합니다", "Observes only until real changes are turned on");
      const steps = (row.steps || []).map((name) => rows.find((r) => r.id === name)).filter(Boolean);
      const usedBy = action ? rows.filter((r) => r.steps?.includes(row.id)) : [];
      const reach = raw.blast_radius || {};
      const facts = action ? [
        [gcTx("하는 일", "What it does"), gcT(TL_VERBS[raw.operation]) || gcKeyWords(raw.operation)],
        [gcTx("바꾸는 정도", "How much it changes"), gcT(TL_EFFECTS[row.effect].name)],
        [gcTx("승인", "Approval"), gcT(TL_AUTONOMY[auto ? "enforce_auto" : raw.t0_max_autonomy]), gcTx("기록이 없습니다", "Not recorded")],
        [gcTx("되돌리는 방법", "How it is undone"), gcT(TL_UNDO[raw.rollback_contract]) || gcKeyWords(raw.rollback_contract), gcTx("기록이 없습니다", "Not recorded")],
        [gcTx("한 번에 바꾸는 범위", "Reach of one run"), reach.max_affected_resources ? gcTx(`최대 ${gcNum(reach.max_affected_resources)}개`, `Up to ${gcNum(reach.max_affected_resources)}`) : gcT(TL_REACH[reach.static_bucket]) || (reach.computation === "graph_derived" ? gcTx("연결된 리소스를 보고 그때 계산", "Worked out from the connected resources") : ""), gcTx("기록이 없습니다", "Not recorded")],
        [gcTx("실제 적용 전 관찰", "Observation before real use"), raw.min_shadow_days ? gcTx(`${raw.min_shadow_days}일, ${gcNum(raw.min_shadow_samples)}회 이상, 정확도 ${gcPct(raw.min_accuracy, 1)} 이상`, `${raw.min_shadow_days} days, ${gcNum(raw.min_shadow_samples)} runs, ${gcPct(raw.min_accuracy, 1)} correct or more`) : "", gcTx("정해지지 않았습니다", "Not set")],
      ] : [
        [gcTx("들어 있는 작업", "Actions inside"), row.steps.length ? gcTx(`${row.steps.length}개`, String(row.steps.length)) : gcTx("없음. 조사와 안내만 합니다", "None. It only looks and reports")],
        [gcTx("바꾸는 정도", "How much it changes"), gcT(TL_EFFECTS[row.effect].name)],
        [gcTx("만든 곳", "Made by"), raw.origin === "upstream" ? gcTx("FDAI 기본 제공", "Comes with FDAI") : raw.origin ? gcTx("이 환경에서 만듦", "Made in this environment") : "", gcTx("기록이 없습니다", "Not recorded")],
      ];
      return window.FdaiParts.drawer.open({
        id: row.id,
        title: row.title,
        badge: { text: gcT(TL_STATES[row.state].name), tone: TL_STATES[row.state].tone },
        meta: tlKind(row),
        summary: [row.text, raw.default_mode === "enforce" ? "" : `${stage}.`],
        facts,
        sections: [
          action && (raw.preconditions || []).length ? { title: gcTx("시작하기 전 확인", "Checked before it starts"), count: String(raw.preconditions.length), node: gcEl("ul", { className: "rc-plain" }, raw.preconditions.map((c) => gcEl("li", null, tlBefore(c)))) } : null,
          action && (raw.stop_conditions || []).length ? { title: gcTx("바로 멈추는 때", "When it stops at once"), count: String(raw.stop_conditions.length), node: gcEl("ul", { className: "rc-plain" }, raw.stop_conditions.map((c) => gcEl("li", null, tlStop(c)))) } : null,
          steps.length ? { title: gcTx("들어 있는 작업", "Actions inside"), count: String(steps.length), list: steps.map(tlRowLink) } : null,
          action ? { title: gcTx("이 작업을 쓰는 워크플로", "Workflows that use it"), count: usedBy.length ? String(usedBy.length) : "", list: usedBy.map(tlRowLink), empty: gcTx("이 작업을 쓰는 워크플로가 없습니다.", "No workflow uses it.") } : null,
          { title: gcTx("관련 에이전트", "Related agents"), text: gcTx("도구 이름으로 추정한 것이며 권한이 아닙니다.", "A guess from the name of the tool, not a permission."), node: rcAgentChips(row.agents) },
          { title: gcTx("입력 · 출력 상세 형식", "Settings of the tool"), node: rcCode(raw, gcTx("도구 설정 형식", "Settings of the tool"), gcTx("등록된 설정 보기", "Show the stored settings")) },
        ].filter(Boolean),
        next: {
          text: action ? gcTx("실제로 바꾸게 하려면 자동화 적용 심사에서 켜세요.", "To let it make real changes, turn it on under Automation review.") : gcTx("단계는 워크플로 편집기에서 볼 수 있습니다.", "The steps are in the workflow editor."),
          links: [
            ...gcLinks(action ? { panel: "promotion-gates", label: gcTx("자동화 적용 심사 열기", "Open Automation review"), href: Sel.buildUrl("promotion-gates", raw.name || row.id) } : { panel: "workflow-builder", label: gcTx("워크플로 편집기 열기", "Open the workflow editor"), href: Sel.buildUrl("workflow-builder", raw.workflow_name || row.id) }),
            { label: gcTx("사용법 질문", "Ask how to use it"), onClick: () => askInChat(gcTx(`'${row.title}'(${row.id}) 도구가 하는 일, 승인 조건과 안전하게 쓰는 방법을 설명해 줘.`, `Explain what the tool '${row.title}' (${row.id}) does, what approval it needs and how to use it safely.`)) },
          ],
        },
        refs: [[gcTx("도구 ID", "Tool ID"), raw.name || raw.workflow_name || row.id], [gcTx("버전", "Version"), row.version], [gcTx("정의 ID", "Definition ID"), raw.definition_id], [gcTx("정의 확인값", "Definition hash"), raw.definition_hash]],
        context: tlContext(row),
      }, trigger);
    }

    function tlDraw(st) {
      const parts = window.FdaiParts;
      const host = tlScreen.host();
      const wait = gcWaiting(tlScreen, st, gcTx("도구 목록을 읽지 못했습니다", "The tools could not be read"));
      if (wait) { host.replaceChildren(wait); return; }
      const all = tlRows();
      const tally = (key) => (value) => tlShown(key).filter((r) => (key === "status" ? r.state : r[key]) === value).length;
      const pick = (id, key, label, any, defs) => gcSelect({ id, label, value: tl[key], options: rcOptions(any, defs, tally(key)), onChange: (v) => tlChoose({ [key]: v }) });
      const list = rcListCard({
        title: gcTx("설치된 에이전트 도구", "Installed agent tools"),
        end: gcMore([{ id: "skillExportBtn", label: gcTx("도구 목록 파일 다운로드", "Download the list of tools"), surface: "download", run: () => exportJsonlSafe("fdai-agent-tools.jsonl", tlShown().map((r) => ({ id: r.id, name: r.title, kind: r.kind, description: r.text, state: r.state, effect: gcT(TL_EFFECTS[r.effect].name), version: r.version, settings: r.raw }))) }]),
        tools: [
          gcSearch({ id: "skillSearchInput", label: gcTx("에이전트 도구 검색", "Search the tools"), placeholder: gcTx("도구 이름, 설명, ID 검색", "Search name, text or ID"), value: tl.q, onInput: (q) => { tl.q = q; tl.page = 1; window.FdaiUrlState?.set({ q: q.trim() || null }); list.refresh(); } }),
          pick("skillCatSelect", "field", gcTx("카테고리 필터", "Filter by area"), gcTx("분야 전체", "All areas"), TL_FIELDS),
          pick("skillEffectSelect", "effect", gcTx("바꾸는 정도 필터", "Filter by how much it changes"), gcTx("바꾸는 정도 전체", "Any change"), TL_EFFECTS),
          pick("skillStatusSelect", "status", gcTx("상태 필터", "Filter by state"), gcTx("상태 전체", "Any state"), TL_STATES),
          gcSelect({ id: "skillAgentSelect", label: gcTx("관련 에이전트 필터(추정)", "Filter by related agent (a guess)"), value: tl.agent, options: [["all", gcTx("관련 에이전트 전체", "All related agents")], ...AGENTS.filter((a) => all.some((r) => r.agents.includes(a.name))).map((a) => [a.name, agentTitle(a.name)])], onChange: (v) => tlChoose({ agent: v }) }),
        ],
        chips: () => [parts.chips({ label: gcTx("종류", "Kind"), active: tl.kind, onChange: (v) => tlChoose({ kind: v }), items: [{ key: "all", label: gcTx("전체 도구", "All tools"), count: tlShown("kind").length }, ...Object.entries(TL_KINDS).map(([key, name]) => ({ key, label: gcT(name), count: tally("kind")(key) }))] })],
        draw() {
          const rows = tlShown();
          tl.page = gcPageIn(tl.page, rows.length);
          const table = gcTable({
            id: "skillTable",
            label: gcTx("설치된 에이전트 도구 목록", "Installed agent tools"),
            columns: [gcTx("도구", "Tool"), gcTx("종류", "Kind"), gcTx("바꾸는 정도", "How much it changes"), gcTx("승인", "Approval")],
            rows: gcSlice(rows, tl.page).map((r) => ({
              id: r.id,
              open: (node) => tlOpen(r.id, node),
              cells: [
                gcNameCell(r.title, r.text),
                gcEl("div", { className: "rc-agents" }, tlKind(r), r.state === "ready" ? null : parts.badge(gcT(TL_STATES[r.state].name), TL_STATES[r.state].tone)),
                parts.badge(gcT(TL_EFFECTS[r.effect].name), TL_EFFECTS[r.effect].tone),
                r.kind === "workflow" ? (r.steps?.length ? gcTx("작업마다 다름", "Depends on the action") : gcTx("필요 없음", "Not needed")) : [r.raw.t0_max_autonomy, r.raw.t1_max_autonomy].includes("enforce_auto") ? gcTx("없이 가능", "Not needed") : r.raw.t0_max_autonomy ? gcTx("필요", "Needed") : "",
              ],
            })),
          });
          return {
            count: rcCount(rows.length, all.length),
            body: rows.length ? [table, gcPager(rows.length, tl.page, (p) => { tl.page = p; list.refresh(); })] : [all.length ? rcNothing(gcTx("조건에 맞는 도구가 없습니다", "No tool matches"), () => tlChoose({ q: "", kind: "all", status: "all", effect: "all", field: "all", agent: "all" })) : parts.state("empty", { title: gcTx("설치된 도구가 없습니다", "No tool is installed") })],
          };
        },
      });
      const on = all.filter((r) => r.raw.default_mode === "enforce").length;
      const say = on ? gcTx(`${gcNum(on)}개는 처음부터 실제로 바꾸고, 나머지는 켜기 전까지 관찰만 합니다.`, `${gcNum(on)} make real changes from the start, the others only observe until they are turned on.`) : gcTx("모든 도구는 처음에 관찰만 합니다. 실제로 바꾸게 하는 것은 자동화 적용 심사에서 하나씩 켭니다.", "Every tool starts by observing only. Real changes are turned on one by one under Automation review.");
      const links = gcLinks({ panel: "promotion-gates", label: gcTx("자동화 적용 심사", "Automation review"), href: "/governance/promotion-gates" }, { panel: "capabilities", label: gcTx("지원 기능 목록", "Supported functions"), href: "/agents/capabilities" });
      host.replaceChildren(gcEl("div", { className: "rc-lead" }, gcEl("p", null, say), gcEl("div", { className: "fp-toolbar" }, links.map((l) => parts.button(l)))), list.card);
    }
