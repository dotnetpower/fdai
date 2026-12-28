    /* ---- supported functions: what FDAI can do, which permission it takes and what has to be connected ---- */
    const FN_AREAS = {
      failure: { name: ["복원력 · 장애 대응", "Resilience and incidents"], of: ["chaos", "detection", "incident", "remediation", "response_plan"] },
      security: { name: ["보안 · 감사 · 분석", "Security, audit and analysis"], of: ["investigation", "reporting", "security"] },
      cost: { name: ["비용 · 일정 자동화", "Cost and schedules"], of: ["cost", "scheduling"] },
      knowledge: { name: ["지식 · 자산 목록", "Knowledge and resources"], of: [] },
    };
    const FN_EFFECTS = { read: ["읽기 전용", "Reads only"], change: ["변경 수반", "Makes changes"] };
    const FN_DOES = { read: ["읽기만 합니다", "It only reads"], execute: ["Azure나 연결된 도구를 바꿀 수 있습니다", "It can change Azure or a connected tool"], simulate: ["바꾸지 않고 시험만 합니다", "It only simulates a change"], approve: ["변경을 승인하는 데 씁니다", "It approves changes"] };
    const FN_MODES = { shadow: ["관찰 전용", "Observes only"], enforce: ["승인 후 적용", "Applied after approval"] };
    const FN_ROLES = { owner: ["소유자 권한", "Owner"], approver: ["승인 권한", "Approver"], contributor: ["운영 기여 권한", "Contributor"], reader: ["조회 권한", "Reader"] };
    const FN_WAYS = {
      native: { name: ["기본 제공", "Built in"], text: ["FDAI 안에서 바로 됩니다.", "Works inside FDAI."] },
      "external-binding": { name: ["외부 연결 필요", "Needs a connection"], text: ["외부 도구를 연결해야 쓸 수 있습니다.", "Works only after an external tool is connected."] },
      "safer-alternative": { name: ["안전한 방식으로 제공", "In a safer form"], text: ["직접 실행하는 대신 확인과 승인을 거치는 방식으로 제공합니다.", "Works through checks and approval instead of direct changes."] },
    };
    const fn = { q: "", area: "all", effect: "all", mode: "all", role: "all", way: "all", page: 1 };

    const fnRole = (raw) => (raw === "operator" ? "approver" : FN_ROLES[raw] ? raw : "reader");
    function fnRowOf(c) {
      const words = H.capabilityKo(c.capability_id, c.name, c.summary);
      return {
        id: String(c.capability_id || ""), raw: c,
        name: gcTx(words.name, gcEnglish(words.name) || String(c.name || "")), text: gcTx(words.summary, gcEnglish(words.summary) || String(c.summary || "")),
        area: Object.keys(FN_AREAS).find((k) => FN_AREAS[k].of.includes(c.category)) || "knowledge",
        effect: c.side_effect_class === "read" ? "read" : "change",
        mode: FN_MODES[c.default_mode] ? c.default_mode : "shadow", role: fnRole(c.required_role), way: FN_WAYS[c.parity] ? c.parity : "native",
      };
    }
    const fnScreen = gcScreen({
      id: "capabilities",
      url: () => PANEL_API_MAP.capabilities,
      usable: (body) => (Array.isArray(body.data?.capabilities) ? body.data : null),
      restore() {
        fn.q = rcParam("q");
        fn.page = 1;
        rcPick(fn, "area", Object.keys(FN_AREAS), "cat");
        rcPick(fn, "effect", Object.keys(FN_EFFECTS));
        // The words that older links use.
        const old = rcParam("effect");
        if (old === "mutating") fn.effect = "change";
        else if (old === "read-only") fn.effect = "read";
        rcPick(fn, "mode", Object.keys(FN_MODES), "promo");
        rcPick(fn, "role", Object.keys(FN_ROLES));
        rcPick(fn, "way", Object.keys(FN_WAYS));
      },
      draw: fnDraw,
      openLinked: (id) => fnOpen(id),
    });
    const fnRows = () => (fnScreen.state.data?.capabilities || []).filter((c) => c?.capability_id).map(fnRowOf);
    const FN_KEYS = ["area", "effect", "mode", "role", "way"];
    const fnShown = (skip) => fnRows().filter((r) => FN_KEYS.every((key) => key === skip || fn[key] === "all" || r[key] === fn[key]) && rcHas(fn.q.trim(), r.name, r.text, r.id, (r.raw.tags || []).join(" ")));
    function fnChoose(patch) {
      Object.assign(fn, patch, { page: 1 });
      const set = (v) => (v === "all" ? null : v);
      window.FdaiUrlState?.set({ cat: set(fn.area), effect: set(fn.effect), promo: set(fn.mode), role: set(fn.role), way: set(fn.way), q: fn.q.trim() || null }, { push: true });
      gcDraw(fnScreen);
    }

    function fnOpen(id, trigger) {
      const row = fnRows().find((r) => r.id.toLowerCase() === String(id || "").toLowerCase());
      if (!row) return false;
      const near = fnRows().filter((r) => r.raw.category === row.raw.category && r.id !== row.id);
      const agents = inferSkillAgents(`${row.raw.category || ""} ${row.id}`);
      const source = String(row.raw.official_source || "");
      return window.FdaiParts.drawer.open({
        id: row.id,
        title: row.name,
        badge: { text: gcT(FN_WAYS[row.way].name), tone: row.way === "external-binding" ? "human" : "neutral" },
        meta: gcT(FN_AREAS[row.area].name),
        summary: [row.text, gcT(FN_WAYS[row.way].text)],
        facts: [
          [gcTx("변경 여부", "Changes"), gcT(FN_DOES[row.raw.side_effect_class]), gcTx("기록이 없습니다", "Not recorded")],
          [gcTx("필요한 권한", "Permission needed"), gcT(FN_ROLES[row.role])],
          [gcTx("처음 적용 방식", "How it starts"), gcT(FN_MODES[row.mode])],
          [gcTx("지금 동작하는지", "Working right now"), "", gcTx("이 화면에서는 확인하지 않습니다", "This screen does not check it")],
        ],
        sections: [
          near.length ? { title: gcTx("비슷한 기능", "Similar functions"), count: String(near.length), list: near.map((r) => ({ name: r.name, sub: gcT(FN_EFFECTS[r.effect]), onOpen: (node) => fnOpen(r.id, node) })) } : null,
          { title: gcTx("관련 에이전트", "Related agents"), text: gcTx("기능 이름으로 추정한 것이며 권한이 아닙니다.", "A guess from the name of the function, not a permission."), node: rcAgentChips(agents) },
        ].filter(Boolean),
        next: {
          text: row.way === "external-binding" ? gcTx("외부 도구를 연결했는지 연동 화면에서 확인하세요.", "Check under Integrations that the external tool is connected.") : gcTx("할 일은 없습니다.", "Nothing needs to be done."),
          links: [
            ...gcLinks(
              row.way === "external-binding" ? { panel: "settings-integrations", label: gcTx("외부 연동 열기", "Open Integrations"), href: Sel.buildUrl("settings-integrations") } : null,
              row.effect === "change" ? { panel: "promotion-gates", label: gcTx("자동화 적용 심사 열기", "Open Automation review"), href: "/governance/promotion-gates" } : null,
              { panel: "settings-iam", label: gcTx("접근 권한 확인", "Check access rights"), href: Sel.buildUrl("settings-iam", row.role) },
              { panel: "skills", label: gcTx("에이전트 도구 보기", "Show the agent tools"), href: "/agents/skills" }),
            { label: gcTx("기능 적용 질문", "Ask about this function"), onClick: () => askInChat(gcTx(`'${row.name}'(${row.id}) 기능을 이 환경에서 쓰려면 무엇이 필요한지 설명해 줘.`, `Explain what it takes to use the function '${row.name}' (${row.id}) in this environment.`)) },
            /^https:\/\/learn\.microsoft\.com\//.test(source) ? { label: gcTx("Microsoft 설명서 보기", "Open the Microsoft documentation"), href: source } : null,
          ].filter(Boolean),
        },
        refs: [[gcTx("기능 ID", "Function ID"), row.id], [gcTx("분류", "Category"), row.raw.category], ...(row.raw.evidence_refs || []).map((ref, i) => [gcTx(`구현 위치 ${i + 1}`, `Source file ${i + 1}`), ref])],
        context: { source_domain: "agents", source_panel: "capabilities", entity_kind: "capability", entity_id: row.id },
      }, trigger);
    }

    function fnDraw(st) {
      const parts = window.FdaiParts;
      const host = fnScreen.host();
      const wait = gcWaiting(fnScreen, st, gcTx("지원 기능 목록을 읽지 못했습니다", "The supported functions could not be read"));
      if (wait) { host.replaceChildren(wait); return; }
      const all = fnRows();
      const tally = (key) => (value) => fnShown(key).filter((r) => r[key] === value).length;
      const pick = (id, key, label, any, defs) => gcSelect({ id, label, value: fn[key], options: rcOptions(any, defs, tally(key)), onChange: (v) => fnChoose({ [key]: v }) });
      const areas = () => parts.chips({ label: gcTx("영역", "Area"), active: fn.area, onChange: (v) => fnChoose({ area: v }), items: [{ key: "all", label: gcTx("전체 영역", "All areas"), count: fnShown("area").length }, ...Object.entries(FN_AREAS).map(([key, def]) => ({ key, label: gcT(def.name), count: tally("area")(key) }))] });
      const list = rcListCard({
        title: gcTx("등록된 지원 기능", "Supported functions"),
        end: gcMore([{ id: "capExportBtn", label: gcTx("지원 기능 목록 파일 다운로드", "Download the list of functions"), surface: "download", run: () => exportJsonlSafe("fdai-capabilities.jsonl", fnShown().map((r) => ({ ...r.raw, name: r.name, summary: r.text }))) }]),
        tools: [
          gcSearch({ id: "capSearchInput", label: gcTx("지원 기능 검색", "Search the functions"), placeholder: gcTx("기능 이름, 설명, ID 검색", "Search name, text or ID"), value: fn.q, onInput: (q) => { fn.q = q; fn.page = 1; window.FdaiUrlState?.set({ q: q.trim() || null }); list.refresh(); } }),
          pick("capEffectSelect", "effect", gcTx("변경 영향 필터", "Filter by effect"), gcTx("변경 여부 전체", "Any effect"), FN_EFFECTS),
          pick("capWaySelect", "way", gcTx("제공 방식 필터", "Filter by how it is provided"), gcTx("제공 방식 전체", "Any form"), FN_WAYS),
          pick("capRoleSelect", "role", gcTx("필요 권한 필터", "Filter by permission"), gcTx("권한 전체", "Any permission"), FN_ROLES),
          pick("capModeSelect", "mode", gcTx("적용 단계 필터", "Filter by how it starts"), gcTx("적용 단계 전체", "Any start"), FN_MODES),
        ],
        chips: () => [areas()],
        draw() {
          const rows = fnShown();
          fn.page = gcPageIn(fn.page, rows.length);
          const table = gcTable({
            id: "capTable",
            label: gcTx("등록된 지원 기능 목록", "Supported functions"),
            columns: [gcTx("기능", "Function"), gcTx("영역", "Area"), gcTx("변경 여부", "Changes"), gcTx("필요한 권한", "Permission"), gcTx("제공 방식", "How it is provided")],
            rows: gcSlice(rows, fn.page).map((r) => ({
              id: r.id,
              open: (node) => fnOpen(r.id, node),
              cells: [gcNameCell(r.name, r.text), gcT(FN_AREAS[r.area].name), parts.badge(gcT(FN_EFFECTS[r.effect]), r.effect === "change" ? "human" : "neutral"), gcT(FN_ROLES[r.role]), r.way === "external-binding" ? parts.badge(gcT(FN_WAYS[r.way].name), "human") : gcT(FN_WAYS[r.way].name)],
            })),
          });
          return {
            count: rcCount(rows.length, all.length),
            body: rows.length ? [table, gcPager(rows.length, fn.page, (p) => { fn.page = p; list.refresh(); })] : [all.length ? rcNothing(gcTx("조건에 맞는 기능이 없습니다", "No function matches"), () => fnChoose({ q: "", area: "all", effect: "all", mode: "all", role: "all", way: "all" })) : parts.state("empty", { title: gcTx("등록된 기능이 없습니다", "No function is registered") })],
          };
        },
      });
      const bind = all.filter((r) => r.way === "external-binding").length;
      const links = gcLinks({ panel: "promotion-gates", label: gcTx("자동화 적용 심사", "Automation review"), href: "/governance/promotion-gates" }, { panel: "skills", label: gcTx("에이전트 도구(스킬)", "Agent tools"), href: "/agents/skills" });
      host.replaceChildren(gcEl("div", { className: "rc-lead" }, gcEl("p", null, gcTx(`FDAI가 지원하는 기능입니다. ${gcNum(bind)}개는 외부 도구를 연결해야 쓸 수 있습니다. 지금 동작하는지는 여기서 확인하지 않습니다.`, `What FDAI supports. ${gcNum(bind)} need an external tool to be connected. Whether a function works right now is not checked here.`)), gcEl("div", { className: "fp-toolbar" }, links.map((l) => parts.button(l)))), list.card);
    }
