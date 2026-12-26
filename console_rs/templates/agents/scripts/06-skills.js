    /* =======================================================================
       5. SKILLS PANEL (2-Column Master-Detail Tool Catalog)
       ======================================================================= */
    const SKILLS = [
      {
        id: "observe.azure.aks_metrics", version: "1.2.0", publisher: "fdai.builtin",
        status: "eligible", statusLabel: "적격", tone: "live",
        summary: "Azure AKS 클러스터·노드풀 CPU/메모리 시계열 메트릭을 읽기 전용으로 조회합니다.",
        allowedAgents: ["Huginn", "Heimdall", "Freyr"],
        requiredTools: ["azure_monitor_query", "inventory_read"], missingTools: [],
        sha256: "a8f3c19044bd72e0119a4f88c2d09e11",
        schema: { subscription_id: "string (UUID)", cluster_ref: "string", window_minutes: "integer (1..60)" },
        rules: ["rule-aks-scale-01", "test_skills_aks_metrics.py"]
      },
      {
        id: "ground.inventory.snapshot", version: "1.4.1", publisher: "fdai.builtin",
        status: "eligible", statusLabel: "적격", tone: "live",
        summary: "구독 내 리소스 온톨로지 스냅샷과 수집 신선도를 조회하여 근거를 제공합니다.",
        allowedAgents: ["Muninn", "Bragi", "Heimdall"],
        requiredTools: ["ontology_snapshot_read"], missingTools: [],
        sha256: "b192de7100c9f4421a8e03bc119a870c",
        schema: { scope_ref: "string", include_relationships: "boolean", max_age_sec: "integer" },
        rules: ["rule-inv-freshness-02", "test_ontology_snapshot.py"]
      },
      {
        id: "propose.aks.scale_nodepool", version: "1.1.0", publisher: "fdai.resilience",
        status: "eligible", statusLabel: "적격", tone: "live",
        summary: "AKS 노드풀 확장 제안 페이로드와 사전 검증(Dry-Run) 계획 초안을 생성합니다. 직접 실행하지 않습니다.",
        allowedAgents: ["Forseti", "Odin"],
        requiredTools: ["blast_radius_read", "policy_guard_eval"], missingTools: [],
        sha256: "c4490a81f2e3b7718802ad91c55e014f",
        schema: { cluster_ref: "string", target_count: "integer (1..20)", dry_run_required: "true (fixed)" },
        rules: ["rule-aks-scale-01", "test_blast_radius_guard.py"]
      },
      {
        id: "analyze.finops.idle_resources", version: "2.0.3", publisher: "fdai.cost",
        status: "eligible", statusLabel: "적격", tone: "live",
        summary: "미연결 디스크와 저사용 SKU 비용 이상을 분석하고 월간 절감 추정치를 산출합니다.",
        allowedAgents: ["Njord", "Bragi"],
        requiredTools: ["cost_ledger_read", "inventory_read"], missingTools: [],
        sha256: "d019f7c488e21a6091bc4430ee19a212",
        schema: { billing_period: "YYYY-MM", min_idle_days: "integer (7..90)" },
        rules: ["rule-cost-idle-01", "test_cost_governance.py"]
      },
      {
        id: "inspect.waf.diagnostics", version: "0.9.4", publisher: "fdai.security",
        status: "blocked", statusLabel: "진단 필요", tone: "sre",
        summary: "WAF 정책 차단 로그와 임시 예외 만료 현황을 진단합니다. 필수 커넥터 도구 연결이 필요합니다.",
        allowedAgents: ["Heimdall", "Forseti"],
        requiredTools: ["azure_waf_logs_reader", "policy_guard_eval"], missingTools: ["azure_waf_logs_reader"],
        sha256: "e881bc0912fa7703c1140d88b219f401",
        schema: { waf_policy_id: "string", lookback_hours: "integer (1..72)" },
        rules: ["sec-waf-03", "test_waf_diagnostics.py"]
      },
      {
        id: "rehearse.chaos.fault_probe", version: "0.8.0", publisher: "fdai.resilience",
        status: "disabled", statusLabel: "비활성", tone: "neutral",
        summary: "격리된 개발 테스트 범위 전용 장애 주입 프로브입니다. 운영 환경에서는 비활성 잠금됩니다.",
        allowedAgents: ["Loki"],
        requiredTools: ["isolated_chaos_harness"], missingTools: ["isolated_chaos_harness"],
        sha256: "f120a944bc18e3017d8900aa12bc409e",
        schema: { test_scope_id: "string (isolated_only)", stop_condition: "object (required)" },
        rules: ["chaos-scope-lock-01", "test_chaos_scope_guard.py"]
      }
    ];

    const skillState = {
      facet: "all",
      kind: "all",
      risk: "all",
      category: "all",
      agent: "all",
      q: "",
      selected: SKILLS[0].id,
      visibleLimit: 12,
      measured: false
    };

    function inferSkillRiskTier(sk) {
      if (!sk) return "A0";
      const explicit = String(sk.riskTier || sk.risk_class || sk.riskClass || "").trim().toUpperCase();
      if (/^A[0-4]$/.test(explicit)) return explicit;
      const sch = sk.schema && typeof sk.schema === "object" ? sk.schema : {};
      const op = String(sk.operation || sch.operation || "").trim().toLowerCase();
      const irreversible = Boolean(sk.irreversible || sch.irreversible);
      if (irreversible || op === "delete" || op === "purge" || op === "destroy") return "A4";
      if (["failover", "quarantine", "rotate", "restart", "revert", "disable"].includes(op)) return "A3";
      if (["create", "update", "scale", "enable", "attach", "detach", "execute"].includes(op)) return "A2";
      if (["tag", "notify", "ticket"].includes(op)) return "A1";
      if (op === "read") return "A0";
      if (sk.kind === "workflow" || String(sk.id || "").startsWith("workflow:")) return "A2";
      const raw = `${sk.id || ""} ${sk.summary || ""}`.toLowerCase();
      if (raw.includes("delete") || raw.includes("destroy") || raw.includes("purge") || raw.includes("a4")) return "A4";
      if (raw.includes("chaos") || raw.includes("rehearse") || raw.includes("fault") || raw.includes("mutate") || raw.includes("restart") || raw.includes("a3")) return "A3";
      if (raw.includes("propose") || raw.includes("scale") || raw.includes("a2")) return "A2";
      if (raw.includes("tag") || raw.includes("notify") || raw.includes("ticket") || raw.includes("a1")) return "A1";
      return "A0";
    }

    function updateSkillFacetCounts() {
      const liveMode = isLiveModeNow();
      const measured = !liveMode || skillState.measured;
      const setTxt = (id, n) => { const el = document.getElementById(id); if (el) el.textContent = measured ? String(n) : "-"; };
      setTxt("skillFacetAllCnt", SKILLS.length);
      setTxt("skillFacetEligibleCnt", SKILLS.filter((s) => s.status === "eligible").length);
      setTxt("skillFacetBlockedCnt", SKILLS.filter((s) => s.status === "blocked").length);
      setTxt("skillFacetDisabledCnt", SKILLS.filter((s) => s.status === "disabled").length);
      setTxt("skillKindAllCnt", SKILLS.length);
      setTxt("skillKindWfCnt", SKILLS.filter((s) => (s.kind || (String(s.id || "").startsWith("workflow:") ? "workflow" : "action_type")) === "workflow").length);
      setTxt("skillKindAtCnt", SKILLS.filter((s) => (s.kind || (String(s.id || "").startsWith("workflow:") ? "workflow" : "action_type")) === "action_type").length);
      setTxt("skillRiskAllCnt", SKILLS.length);
      let readOnlyCnt = 0;
      ["A0", "A1", "A2", "A3", "A4"].forEach((tier) => {
        const c = SKILLS.filter((s) => inferSkillRiskTier(s) === tier).length;
        if (tier === "A0") readOnlyCnt = c;
        setTxt(`skillRisk${tier}Cnt`, c);
      });
      const riskSummaryEl = document.getElementById("skillRiskSummaryLine");
      if (riskSummaryEl) {
        const a4Cnt = SKILLS.filter((s) => inferSkillRiskTier(s) === "A4").length;
        const approvalCnt = Math.max(0, SKILLS.length - readOnlyCnt - a4Cnt);
        setBadgeTextSafe(
          riskSummaryEl,
          measured ? (a4Cnt > 0 ? "sre" : approvalCnt > 0 ? "human" : "live") : "neutral",
          measured ? `읽기(A0) ${readOnlyCnt} · 승인 필요(A1~A3) ${approvalCnt} · 비가역·차단(A4) ${a4Cnt}` : "위험등급 미측정"
        );
      }

      const catSel = document.getElementById("skillCategoryFilter");
      if (catSel) {
        const prev = skillState.category || "all";
        const cats = new Map();
        SKILLS.forEach((s) => {
          const c = s.categoryLabel || H.category(s.publisher);
          cats.set(c, (cats.get(c) || 0) + 1);
        });
        const frag = document.createDocumentFragment();
        const allOpt = document.createElement("option");
        allOpt.value = "all";
        allOpt.textContent = `카테고리: 전체 (${SKILLS.length})`;
        frag.appendChild(allOpt);
        Array.from(cats.entries()).sort((a, b) => b[1] - a[1]).forEach(([catName, cnt]) => {
          const opt = document.createElement("option");
          opt.value = catName;
          opt.textContent = `${catName} (${cnt})`;
          frag.appendChild(opt);
        });
        catSel.replaceChildren(frag);
        catSel.value = cats.has(prev) ? prev : "all";
        if (catSel.value !== prev) skillState.category = "all";
      }
    }

    function filterSkillsByAgent(agentName) {
      skillState.agent = skillState.agent === agentName ? "all" : agentName;
      skillState.visibleLimit = 20;
      const agSelEl = document.getElementById("skillAgentFilter");
      if (agSelEl) agSelEl.value = skillState.agent;
      renderSkillsPanel();
      showLocalToast(skillState.agent === "all" ? "허용 에이전트 필터를 해제했습니다." : `${agentName} 허용 도구만 표시합니다.`);
    }

    function renderSkillsPanel() {
      const liveMode = isLiveModeNow();
      const measured = !liveMode || skillState.measured;

      const agSel = document.getElementById("skillAgentFilter");
      const curLang = (window.fdaiV1I18n && typeof window.fdaiV1I18n.getLang === "function")
        ? window.fdaiV1I18n.getLang()
        : (document.documentElement.lang || "ko");
      if (agSel && (agSel.options.length === 0 || agSel.dataset.i18nLang !== curLang)) {
        const frag = document.createDocumentFragment();
        const allOpt = document.createElement("option");
        allOpt.value = "all";
        allOpt.textContent = "허용 에이전트: 전체";
        frag.appendChild(allOpt);
        AGENTS.forEach((a) => {
          const opt = document.createElement("option");
          opt.value = a.name;
          opt.textContent = `${a.name} · ${a.shortRole}`;
          frag.appendChild(opt);
        });
        agSel.replaceChildren(frag);
        agSel.dataset.i18nLang = curLang;
        agSel.value = skillState.agent;
      }

      updateSkillFacetCounts();

      const q = skillState.q.trim().toLowerCase();
      const list = SKILLS.filter((sk) => {
        const kind = sk.kind || (String(sk.id || "").startsWith("workflow:") ? "workflow" : "action_type");
        const catLabel = sk.categoryLabel || H.category(sk.publisher);
        const riskTier = inferSkillRiskTier(sk);
        if (skillState.facet !== "all" && sk.status !== skillState.facet) return false;
        if (skillState.kind !== "all" && kind !== skillState.kind) return false;
        if (skillState.risk !== "all" && riskTier !== skillState.risk) return false;
        if (skillState.category !== "all" && catLabel !== skillState.category) return false;
        if (skillState.agent !== "all" && !sk.allowedAgents.includes(skillState.agent)) return false;
        if (!q) return true;
        return `${sk.id} ${sk.displayTitle || ""} ${catLabel} ${riskTier} ${sk.summary} ${sk.allowedAgents.join(" ")} ${sk.requiredTools.join(" ")}`.toLowerCase().includes(q);
      });
      if (list.length > 0 && !list.some((s) => s.id === skillState.selected)) {
        skillState.selected = list[0].id;
      } else if (list.length === 0) {
        skillState.selected = "";
      }

      // Ensure selected item (e.g. from deep link) is within visible page
      const selIdx = list.findIndex((s) => s.id === skillState.selected);
      if (selIdx >= skillState.visibleLimit) {
        skillState.visibleLimit = Math.ceil((selIdx + 1) / 12) * 12;
      }
      const visibleList = list.slice(0, skillState.visibleLimit);

      const cnt = document.getElementById("skillListCount");
      if (cnt) {
        cnt.textContent = measured
          ? (visibleList.length < list.length
              ? `${visibleList.length} / ${list.length}개 표시 (전체 ${SKILLS.length}개)`
              : `${list.length} / ${SKILLS.length}개 표시`)
          : "미측정 (수집된 데이터 없음)";
      }
      const matchBadge = document.getElementById("skillMatchBadge");
      if (matchBadge) {
        const hasFilter = skillState.facet !== "all" || skillState.kind !== "all" || skillState.risk !== "all"
          || skillState.category !== "all" || skillState.agent !== "all" || Boolean(skillState.q.trim());
        matchBadge.hidden = !measured || !hasFilter;
        if (measured && hasFilter) {
          matchBadge.textContent = `일치 ${list.length} / ${SKILLS.length}건`;
        }
      }

      const listEl = document.getElementById("skillListBody");
      if (listEl) {
        const frag = document.createDocumentFragment();
        if (list.length === 0) {
          frag.appendChild(createEmptyStateEl({
            title: !measured
              ? "수집된 에이전트 도구 목록이 없습니다 (미측정)"
              : (SKILLS.length === 0 ? "등록된 에이전트 도구가 없습니다." : "조건에 일치하는 도구가 없습니다."),
            desc: !measured ? humanizeErrorReason(panelLastError.skills) : "필터를 초기화하면 전체 등록 도구 목록을 다시 볼 수 있습니다.",
            actionLabel: SKILLS.length > 0 ? "필터 초기화" : "",
            onAction: SKILLS.length > 0 ? () => document.getElementById("skillFilterResetBtn")?.click() : null,
            retryPanelId: !measured ? "skills" : ""
          }));
        } else {
          visibleList.forEach((sk) => {
            const fullAgentsTitle = `허용 에이전트 (${sk.allowedAgents.length}명): ${sk.allowedAgents.join(", ")}`;
            const agentsRow = createEl("span", {
              style: "display:inline-flex;align-items:center;gap:4px;flex-wrap:wrap",
              attrs: { title: fullAgentsTitle }
            });
            sk.allowedAgents.slice(0, 2).forEach((nm) => {
              agentsRow.appendChild(createEl("span", { className: "ag-agent-tag" },
                createIconEl(nm, "ag-icon ag-icon-sm"),
                createEl("span", { text: nm })
              ));
            });
            if (sk.allowedAgents.length > 2) {
              agentsRow.appendChild(createEl("span", {
                className: "ag-agent-tag",
                text: `+${sk.allowedAgents.length - 2}`
              }));
            }
            const displayTitle = sk.displayTitle || sk.id;
            const catLabel = sk.categoryLabel || H.category(sk.publisher);

            const btn = createEl("div", {
              className: `ag-cat-row ag-cat-row-compact ag-cat-item${sk.id === skillState.selected ? " is-active is-selected" : ""}`,
              attrs: {
                "aria-selected": String(sk.id === skillState.selected),
                role: "button",
                tabindex: "0",
                "data-pick-skill": sk.id,
                "data-item-id": sk.id,
                "data-ut-title": displayTitle,
                "data-ut-val": `${sk.statusLabel} · ${catLabel}`,
                "data-ut-body": sk.summary,
                "data-ut-meta": `허용: ${sk.allowedAgents.join(", ")} · 권한 승격: 해당 없음`,
                "data-ut-tone": safeTone(sk.tone)
              },
              onClick: (ev) => {
                if (ev.target instanceof Element && ev.target.closest("button[data-no-float-open]")) return;
                skillState.selected = sk.id;
                Sel.syncIfActive("skills", sk.id);
                renderSkillsPanel();
                Shimmer.border(document.getElementById("skillDetailInspector"), 850);
                openDomainInspector("skillDetailInspector", ev.currentTarget);
              },
              onKeyDown: (ev) => {
                if (ev.key !== "Enter" && ev.key !== " ") return;
                ev.preventDefault();
                skillState.selected = sk.id;
                Sel.syncIfActive("skills", sk.id);
                renderSkillsPanel();
                Shimmer.border(document.getElementById("skillDetailInspector"), 850);
                openDomainInspector("skillDetailInspector", ev.currentTarget);
              }
            },
              createEl("div", { className: "ag-cat-row-head" },
                createEl("strong", { attrs: { title: displayTitle } }, renderHighlightedNode(displayTitle, skillState.q)),
                createStatusInlineEl(sk.tone, sk.statusLabel)
              ),
              createEl("div", { className: "ag-cat-row-sub", attrs: { title: sk.summary } }, renderHighlightedNode(sk.summary, skillState.q)),
              createEl("div", { className: "ag-cat-row-foot" },
                agentsRow,
                createEl("span", { text: catLabel })
              )
            );
            frag.appendChild(btn);
          });

          if (list.length > visibleList.length) {
            const rem = list.length - visibleList.length;
            const step = Math.min(12, rem);
            frag.appendChild(createEl("button", {
              type: "button",
              className: "cs-btn cs-btn-sm",
              id: "skillLoadMoreBtn",
              style: "justify-self:center;margin-top:4px",
              attrs: { "data-no-float-open": "true" },
              text: `더 보기 (+${step}건 · 남은 ${rem}건)`,
              onClick: () => {
                skillState.visibleLimit += 12;
                renderSkillsPanel();
              }
            }));
          }
        }
        listEl.replaceChildren(frag);
        applyDomainI18nSync(document.querySelector('[data-panel-id="skills"]'));
      }

      const sk = SKILLS.find((s) => s.id === skillState.selected) || list[0] || null;
      const inspHost = document.getElementById("skillDetailInspector");
      if (!sk) {
        setInspectorContent(inspHost, createEl("div", { className: "insp-card" },
          createSummaryCallout(!measured
            ? "수집된 에이전트 도구 목록이 없습니다 (미측정)."
            : "표시할 도구(스킬)를 선택해 주세요.")
        ));
        return;
      }

      const allowedWrap = createEl("div", { className: "ag-code-chips" });
      sk.allowedAgents.forEach((nm) => {
        allowedWrap.appendChild(createEl("button", {
          type: "button",
          className: "ag-agent-chip-btn",
          attrs: { "data-action-surface": "none" },
          onClick: () => filterSkillsByAgent(nm)
        },
          createIconEl(nm, "ag-icon ag-icon-sm"),
          createEl("span", { text: nm })
        ));
      });

      const riskTier = inferSkillRiskTier(sk);
      const isReadOnlySkill = riskTier === "A0";
      const sch = sk.schema && typeof sk.schema === "object" ? sk.schema : {};
      const missingVal = sk.missingTools && sk.missingTools.length
        ? createBadgeEl("sre", `${sk.missingTools.length}건 확인 필요`)
        : "모두 준비됨";
      const SCOPE_KO = { global: "전역 (모든 구독)", any: "전체 환경", resource_group: "리소스 그룹 범위", subscription: "구독 범위", tenant: "테넌트 범위" };
      const OP_KO = {
        read: "조회", update: "변경", create: "생성", delete: "삭제", execute: "실행",
        attach: "연결", detach: "분리", disable: "비활성화", enable: "활성화",
        failover: "장애 조치 전환", purge: "완전 삭제", restart: "재시작",
        revert: "이전 상태 복원", rotate: "자격 증명 순환", scale: "규모 조정",
        quarantine: "격리", tag: "태그 지정"
      };
      const ROLLBACK_KO = {
        pr_revert: "PR 되돌리기", snapshot_restore: "스냅샷 복구",
        scripted: "자동 복구 스크립트", required: "검증 복구 필수",
        irreversible: "되돌릴 수 없음 (비가역)", none: "비변경 (복구 불필요)"
      };
      const scopeRaw = String(sk.kind === "workflow" ? (sch.visibility || "global") : (sch.env_scope || "any")).toLowerCase();
      const opRaw = String(sch.operation || "read").toLowerCase();
      const opOrModeVal = sk.kind === "workflow"
        ? `${SCOPE_KO[scopeRaw] || scopeRaw} · ${H.modeShort(sch.lifecycle || "shadow")}`
        : `${SCOPE_KO[scopeRaw] || scopeRaw} · ${OP_KO[opRaw] || opRaw}`;
      const rollbackRaw = (sk.requiredTools || []).find((t) => String(t).startsWith("rollback:"));
      const rollbackKey = rollbackRaw ? String(rollbackRaw).slice("rollback:".length) : "";
      const rollbackKo = ROLLBACK_KO[rollbackKey] || (sch.irreversible ? "되돌릴 수 없음 (비가역)" : "사전 모의 검증 · 복구 절차 필수");
      const approvalOrPathVal = sk.kind === "workflow"
        ? (isReadOnlySkill ? "승인 없이 조회" : "담당자 승인 후 적용")
        : `${sch.irreversible ? "소유자 명시적 승인 필수" : (Array.isArray(sch.hil_tiers) && sch.hil_tiers.length ? "담당자 승인 필요" : "사전 검토 필요")} · ${rollbackKo}`;
      const allowedActivitySum = (sk.allowedAgents || []).reduce((acc, nm) => {
        const ag = AGENT_MAP[nm];
        if (ag && typeof ag.liveEventCount7d === "number") {
          acc.has7d = true;
          acc.sum7d += ag.liveEventCount7d;
        }
        if (ag && typeof ag.liveEventCount === "number") {
          acc.hasAll = true;
          acc.sumAll += ag.liveEventCount;
        }
        return acc;
      }, { has7d: false, sum7d: 0, hasAll: false, sumAll: 0 });
      const recentUsageVal = isLiveModeNow()
        ? (allowedActivitySum.has7d
            ? `최근 7일 ${allowedActivitySum.sum7d.toLocaleString()}건`
            : allowedActivitySum.hasAll
              ? `누적 ${allowedActivitySum.sumAll.toLocaleString()}건`
              : "집계 조회 중")
        : "예시 표본";

      const relatedItems = sk.kind === "workflow"
        ? Object.keys(sch.resolved_action_versions || {}).map((actKey) => {
            const match = SKILLS.find((x) => x.id === actKey);
            return { id: actKey, label: (match && match.displayTitle) || actKey, clickable: Boolean(match) };
          })
        : SKILLS.filter((w) => w.kind === "workflow" && w.schema && w.schema.resolved_action_versions && Object.prototype.hasOwnProperty.call(w.schema.resolved_action_versions, sk.id))
            .map((w) => ({ id: w.id, label: w.displayTitle || w.id, clickable: true }));

      const relatedWrap = createEl("div", { className: "ag-code-chips" });
      if (relatedItems.length > 0) {
        relatedItems.forEach((rel) => {
          if (rel.clickable) {
            relatedWrap.appendChild(createEl("button", {
              type: "button",
              className: "ag-agent-chip-btn",
              attrs: { "data-action-surface": "none", title: rel.id },
              text: rel.label,
              onClick: () => {
                skillState.selected = rel.id;
                Sel.syncIfActive("skills", rel.id);
                renderSkillsPanel();
              }
            }));
          } else {
            relatedWrap.appendChild(createEl("code", { className: "ag-code-chip", text: rel.label }));
          }
        });
      } else {
        relatedWrap.appendChild(createEl("span", { style: "font-size:12px;color:var(--cs-text-soft)", text: "직접 연결된 워크플로 없음" }));
      }

      const schemaJson = JSON.stringify(sch, null, 2);
      const codeMod = window.FdaiCodeBlock || window.fdaiCodeHighlight;
      const schemaBlock = codeMod && typeof codeMod.createBlock === "function"
        ? codeMod.createBlock(schemaJson, "json", { title: "도구 설정 형식", maxHeight: "260px", compact: true, copyable: true })
        : createAgentCodeBlock(schemaJson, "json", "도구 설정 형식");
      const schemaDetails = document.createElement("details");
      schemaDetails.className = "drawer-tech-details";
      schemaDetails.appendChild(createEl("summary", null,
        createEl("span", { text: "입력 · 출력 상세 형식" }),
        createEl("span", { className: "drawer-tech-hint", text: "펼쳐서 확인" })
      ));
      const schemaList = createEl("div", { className: "drawer-tech-list" }, schemaBlock);
      schemaDetails.appendChild(schemaList);

      const primaryNavLink = createEl("a", {
        className: "cs-btn cs-btn-sm cs-btn-accent",
        attrs: { "data-action-surface": "navigate" },
        href: Sel.buildUrl(sk.kind === "workflow" ? "workflow-builder" : "promotion-gates", sk.id),
        text: sk.kind === "workflow" ? "워크플로 편집기 열기" : "자동화 승격 심사"
      });
      const secCopyBtn = createEl("button", {
        type: "button", className: "cs-btn cs-btn-sm", id: "skillCopyJsonBtn",
        attrs: { "data-action-surface": "copy", "aria-label": `${sk.id} 설정 형식 복사` },
        text: "설정 형식 복사",
        onClick: (ev) => {
          if (typeof window.fdaiCopyJson === "function") {
            window.fdaiCopyJson(sch, ev.currentTarget);
          } else {
            copyText(schemaJson, "도구 설정 형식", ev.currentTarget);
          }
        }
      });
      const secAskBtn = createEl("button", {
        type: "button", className: "cs-btn cs-btn-sm",
        attrs: { "data-action-surface": "chat" },
        text: "사용법 질문",
        onClick: () => askInChat(`'${sk.displayTitle || sk.id}'(${sk.id}, 위험등급 ${riskTier}) 도구의 입력 파라미터, 승인 요건, 안전한 운영 활용 절차를 설명해 줘.`)
      });

      nameInspector(inspHost, sk.displayTitle || sk.id);
      setInspectorContent(inspHost, [
        createEl("div", { className: "insp-card" },
          createEl("div", { style: "display:flex;justify-content:space-between;align-items:flex-start;gap:8px" },
            createEl("div", null,
              createEl("div", { className: "insp-title", text: "요약" }),
              createEl("strong", { style: "font-size:14.5px", text: sk.displayTitle || sk.id })
            ),
            createBadgeEl(sk.tone, sk.statusLabel)
          ),
          // The mode in the closing parentheses is listed below, so the sentence stays plain here.
          createSummaryCallout(String(sk.summary || "").replace(/\s*\([^()]*실행 권한 분리\)$/, "")),
          createKvGridEl([
            ["분야", sk.categoryLabel || H.category(sk.publisher)],
            ["위험등급", createBadgeEl(isReadOnlySkill ? "live" : (riskTier === "A4" || riskTier === "A3" ? "sec" : "human"), `${riskTier} · ${isReadOnlySkill ? "읽기 전용" : "변경 수반"}`)],
            ["적용 범위 · 모드", opOrModeVal],
            ["승인 조건", approvalOrPathVal],
            ["필요한 도구", missingVal],
            ["허용 에이전트의 전체 활동", recentUsageVal]
          ])
        ),
        createEl("div", { className: "ag-dr-section cs-dr-section cs-subpanel" },
          createEl("div", { className: "ag-dr-sec-head" },
            createEl("span", { className: "cs-dr-section-title", text: `허용 에이전트 (${sk.allowedAgents.length}) · 누르면 목록을 걸러 봅니다` })
          ),
          allowedWrap
        ),
        createEl("div", { className: "ag-dr-section cs-dr-section cs-subpanel" },
          createEl("div", { className: "ag-dr-sec-head" },
            createEl("span", { className: "cs-dr-section-title", text: sk.kind === "workflow" ? `포함 실행 작업 (${relatedItems.length})` : `연계 워크플로 (${relatedItems.length})` })
          ),
          relatedWrap
        ),
        createEl("div", { className: "insp-card cs-subpanel" },
          createEl("div", { className: "insp-title", text: "더 확인할 곳" }),
          createEl("div", { className: "ag-insp-action-bar" }, primaryNavLink, secCopyBtn, secAskBtn)
        ),
        createTechDetailsEl([[sk.kind === "workflow" ? "워크플로 ID" : "작업 유형 ID", sk.id], ["버전", sk.version]], null, "추적 정보"),
        schemaDetails
      ]);
    }

    document.querySelectorAll("[data-skill-facet]").forEach((btn) => {
      btn.addEventListener("click", () => {
        skillState.facet = btn.getAttribute("data-skill-facet") || "all";
        skillState.visibleLimit = 20;
        syncAgentUrlParams({ status: skillState.facet });
        document.querySelectorAll("[data-skill-facet]").forEach((b) => b.classList.toggle("is-active", b === btn));
        renderSkillsPanel();
      });
    });
    document.querySelectorAll("[data-skill-kind]").forEach((btn) => {
      btn.addEventListener("click", () => {
        skillState.kind = btn.getAttribute("data-skill-kind") || "all";
        skillState.visibleLimit = 20;
        syncAgentUrlParams({ kind: skillState.kind });
        document.querySelectorAll("[data-skill-kind]").forEach((b) => b.classList.toggle("is-active", b === btn));
        renderSkillsPanel();
      });
    });
    document.querySelectorAll("[data-skill-risk]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const nextRisk = btn.getAttribute("data-skill-risk") || "all";
        skillState.risk = (nextRisk !== "all" && skillState.risk === nextRisk) ? "all" : nextRisk;
        skillState.visibleLimit = 20;
        syncAgentUrlParams({ risk: skillState.risk === "all" ? null : skillState.risk });
        document.querySelectorAll("[data-skill-risk]").forEach((b) => {
          const on = b.getAttribute("data-skill-risk") === skillState.risk;
          b.classList.toggle("is-active", on);
          b.setAttribute("aria-pressed", String(on));
        });
        renderSkillsPanel();
      });
    });
    document.getElementById("skillCategoryFilter")?.addEventListener("change", (e) => {
      skillState.category = e.target.value || "all";
      skillState.visibleLimit = 12;
      syncAgentUrlParams({ cat: skillState.category });
      renderSkillsPanel();
    });
    document.getElementById("skillAgentFilter")?.addEventListener("change", (e) => {
      skillState.agent = e.target.value || "all";
      skillState.visibleLimit = 12;
      syncAgentUrlParams({ agent: skillState.agent });
      renderSkillsPanel();
    });
    const skSearch = document.getElementById("skillSearchInput");
    const skClear = document.getElementById("skillSearchClear");
    const debouncedSkSearch = debounce(() => { syncAgentUrlParams({ q: skillState.q.trim() }); renderSkillsPanel(); }, 220);
    skSearch?.addEventListener("input", () => {
      skillState.q = skSearch.value;
      skillState.visibleLimit = 12;
      if (skClear) skClear.hidden = !skillState.q;
      debouncedSkSearch();
    });
    skClear?.addEventListener("click", () => {
      if (skSearch) { skSearch.value = ""; skillState.q = ""; skillState.visibleLimit = 12; skClear.hidden = true; skSearch.focus(); }
      syncAgentUrlParams({ q: null });
      renderSkillsPanel();
    });
    document.getElementById("skillExportJsonlBtn")?.addEventListener("click", (ev) => {
      const list = SKILLS.map((sk) => ({
        id: sk.id, version: sk.version, publisher: sk.publisher,
        status: sk.status, risk_tier: inferSkillRiskTier(sk),
        allowed_agents: sk.allowedAgents || [], required_tools: sk.requiredTools || [],
        missing_tools: sk.missingTools || []
      }));
      exportJsonlSafe("fdai-agent-skills.jsonl", list);
      pushAgentsActivity("skills.export.jsonl", `${list.length}건`);
      flashButtonFeedback(ev.currentTarget, "내보냄 ✓", 1800);
      showLocalToast(`에이전트 도구 목록 ${list.length}건을 파일로 다운로드했습니다.`);
    });

    /* =======================================================================
       6. CAPABILITIES PANEL (2-Column Master-Detail + 5-State Matrix)
       ======================================================================= */
    const CAPABILITIES = [
      {
        id: "cap.resilience.aks_scale", name: "AKS 노드풀 확장 제안", category: "resilience",
        effect: "mutating", effectLabel: "변경 수반", requiredRole: "Approver", defaultMode: "shadow",
        promotionStage: "Shadow → 심사 대기 (Enforce 미승격)",
        summary: "포화 예측된 AKS 노드풀의 안전한 증설 계획을 생성하고 담당자 승인 후 격리 실행 경로로 전달합니다.",
        agents: ["Freyr", "Forseti", "Var", "Thor", "Vidar"],
        states: {
          declared: { label: "선언됨", tone: "live" },
          runtime: { label: "데이터 없음 (미수집)", tone: "neutral" },
          binding: { label: "데이터 없음 (미수집)", tone: "neutral" },
          role: { label: "요구 역할 충족 (Approver)", tone: "live" },
          execution: { label: "권한 부여 없음 (승인 필수)", tone: "human" }
        },
        schema: { target_resource: "AKSNodePool", max_blast_radius: 1, rollback_required: true, approval: "explicit_human" },
        evidence: ["rule-aks-scale-01", "test_aks_scale_safeguards.py", "promotion-gate#aks-01"]
      },
      {
        id: "cap.resilience.redis_probe", name: "Redis 지연 이상 감지 및 독립 검증", category: "resilience",
        effect: "read-only", effectLabel: "읽기 전용", requiredRole: "Reader", defaultMode: "enforce",
        promotionStage: "Enforce 적용됨 (읽기 전용 관측)",
        summary: "Redis 응답 지연 급증을 탐지하고 회복 여부를 독립 관측 채널로 검증합니다.",
        agents: ["Huginn", "Heimdall", "Vidar"],
        states: {
          declared: { label: "선언됨", tone: "live" },
          runtime: { label: "관측 연결됨", tone: "live" },
          binding: { label: "이벤트 버스 바인딩됨", tone: "live" },
          role: { label: "요구 역할 충족 (Reader)", tone: "live" },
          execution: { label: "권한 부여 없음 (조회 전용)", tone: "neutral" }
        },
        schema: { cache_ref: "RedisCache", probe_interval_sec: 30, independent_check: true },
        evidence: ["rule-redis-latency-02", "test_redis_independent_verify.py"]
      },
      {
        id: "cap.security.kv_exception_revoke", name: "Key Vault 만료 예외 회수 제안", category: "security",
        effect: "mutating", effectLabel: "변경 수반", requiredRole: "Approver", defaultMode: "shadow",
        promotionStage: "Shadow 모의 검증 중",
        summary: "유효 기간이 지난 Key Vault 방화벽 임시 IP 예외를 식별해 회수 승인 요청을 생성합니다.",
        agents: ["Heimdall", "Mimir", "Forseti", "Var"],
        states: {
          declared: { label: "선언됨", tone: "live" },
          runtime: { label: "데이터 없음 (미수집)", tone: "neutral" },
          binding: { label: "데이터 없음 (미수집)", tone: "neutral" },
          role: { label: "요구 역할 충족 (Approver)", tone: "live" },
          execution: { label: "권한 부여 없음 (승인 필수)", tone: "human" }
        },
        schema: { vault_ref: "KeyVault", expired_before: "RFC3339", dry_run: true },
        evidence: ["sec-kv-04", "test_kv_exception_policy.py"]
      },
      {
        id: "cap.security.waf_inspection", name: "WAF 진단 로그 정책 점검", category: "security",
        effect: "read-only", effectLabel: "읽기 전용", requiredRole: "Reader", defaultMode: "shadow",
        promotionStage: "미연결 (커넥터 설정 대기)",
        summary: "WAF 차단 규칙과 진단 로그 정합성을 분석합니다. 현재 진단 로그 커넥터가 연결되지 않았습니다.",
        agents: ["Huginn", "Heimdall"],
        states: {
          declared: { label: "선언됨", tone: "live" },
          runtime: { label: "데이터 없음 (미수집)", tone: "neutral" },
          binding: { label: "미연결 (커넥터 대기)", tone: "sre" },
          role: { label: "요구 역할 충족 (Reader)", tone: "live" },
          execution: { label: "권한 부여 없음", tone: "neutral" }
        },
        schema: { waf_policy_ref: "WAFPolicy", diagnostic_source: "required" },
        evidence: ["sec-waf-03", "test_waf_connector_preflight.py"]
      },
      {
        id: "cap.cost.idle_disk_advisory", name: "유휴 디스크 비용 절감 자문", category: "cost",
        effect: "mutating", effectLabel: "변경 수반", requiredRole: "Owner", defaultMode: "shadow",
        promotionStage: "Shadow 자문 전용 (삭제 미승격)",
        summary: "장기 미연결 디스크를 식별해 절감 추정액과 스냅샷 보존 후 정리 제안을 작성합니다.",
        agents: ["Muninn", "Njord", "Forseti"],
        states: {
          declared: { label: "선언됨", tone: "live" },
          runtime: { label: "자문 관측 중", tone: "live" },
          binding: { label: "데이터 없음 (미수집)", tone: "neutral" },
          role: { label: "역할 확인 필요 (Owner)", tone: "sre" },
          execution: { label: "권한 부여 없음 (Owner 승인 필요)", tone: "human" }
        },
        schema: { min_unattached_days: 14, backup_snapshot_required: true },
        evidence: ["rule-cost-idle-01", "test_cost_governance_projection.py"]
      },
      {
        id: "cap.inventory.ontology_read", name: "표준 운영 온톨로지 스냅샷 조회", category: "inventory",
        effect: "read-only", effectLabel: "읽기 전용", requiredRole: "Reader", defaultMode: "enforce",
        promotionStage: "Enforce 적용됨 (읽기 전용)",
        summary: "구독 내 리소스 관계와 신선도 메타데이터를 표준 운영 온톨로지 형식으로 조회합니다.",
        agents: ["Huginn", "Muninn", "Bragi"],
        states: {
          declared: { label: "선언됨", tone: "live" },
          runtime: { label: "관측 연결됨 (99.2%)", tone: "live" },
          binding: { label: "이벤트 버스 바인딩됨", tone: "live" },
          role: { label: "요구 역할 충족 (Reader)", tone: "live" },
          execution: { label: "권한 부여 없음 (조회 전용)", tone: "neutral" }
        },
        schema: { subscription_id: "string", resource_types: "string[]", freshness_sla_sec: 300 },
        evidence: ["rule-inv-freshness-02", "test_ontology_read_contract.py"]
      }
    ];

    const capState = { cat: "all", effect: "all", promo: "all", role: "all", agent: "all", status: "all", q: "", selected: CAPABILITIES[0].id, visibleLimit: 10, measured: false };

    function renderCapabilitiesPanel() {
      const liveMode = isLiveModeNow();
      const measured = !liveMode || capState.measured;

      const setPromoCnt = (id, n) => { const el = document.getElementById(id); if (el) el.textContent = measured ? String(n) : "-"; };
      const isEnforceCap = (c) => {
        const m = `${c.defaultMode || ""} ${c.promotionStage || ""}`.toLowerCase();
        return m.includes("enforce") && !m.includes("미승격");
      };
      const enforceCount = CAPABILITIES.filter(isEnforceCap).length;
      const shadowCount = CAPABILITIES.length - enforceCount;
      setPromoCnt("capPromoAllCnt", CAPABILITIES.length);
      const enfEl = document.getElementById("capPromoEnforceCnt");
      if (enfEl) enfEl.textContent = measured && CAPABILITIES.length > 0 ? `${enforceCount} (${fmtAgentsPct(enforceCount, CAPABILITIES.length)})` : "-";
      const shEl = document.getElementById("capPromoShadowCnt");
      if (shEl) shEl.textContent = measured && CAPABILITIES.length > 0 ? `${shadowCount} (${fmtAgentsPct(shadowCount, CAPABILITIES.length)})` : "-";

      const q = capState.q.trim().toLowerCase();
      const list = CAPABILITIES.filter((c) => {
        if (!matchesCapabilityFilters(c)) return false;
        if (capState.cat !== "all" && c.category !== capState.cat) return false;
        if (capState.effect !== "all" && c.effect !== capState.effect) return false;
        if (capState.promo !== "all") {
          const modeRaw = `${c.defaultMode || ""} ${c.promotionStage || ""}`.toLowerCase();
          const isEnforce = modeRaw.includes("enforce") && !modeRaw.includes("미승격");
          if (capState.promo === "enforce" && !isEnforce) return false;
          if (capState.promo === "shadow" && isEnforce) return false;
        }
        if (capState.role !== "all" && c.requiredRole !== capState.role) return false;
        if (!q) return true;
        return `${c.id} ${c.name} ${c.summary} ${c.category} ${c.requiredRole}`.toLowerCase().includes(q);
      });
      if (list.length > 0 && !list.some((c) => c.id === capState.selected)) {
        capState.selected = list[0].id;
      } else if (list.length === 0) {
        capState.selected = "";
      }

      // Ensure selected item (e.g. from ?item= deep link) is visible within current page
      const selCapIdx = list.findIndex((c) => c.id === capState.selected);
      if (selCapIdx >= capState.visibleLimit) {
        capState.visibleLimit = Math.ceil((selCapIdx + 1) / 10) * 10;
      }
      const visibleList = list.slice(0, capState.visibleLimit);

      const cnt = document.getElementById("capListCount");
      if (cnt) {
        cnt.textContent = measured
          ? (visibleList.length < list.length
              ? `${visibleList.length} / ${list.length}건 표시 (전체 ${CAPABILITIES.length}건)`
              : `${list.length} / ${CAPABILITIES.length}건 표시`)
          : "미측정 (수집된 데이터 없음)";
      }
      const capMatchBadge = document.getElementById("capMatchBadge");
      if (capMatchBadge) {
        const hasCapFilter = capState.cat !== "all" || capState.effect !== "all" || capState.promo !== "all"
          || capState.role !== "all" || capState.agent !== "all" || capState.status !== "all" || Boolean(capState.q.trim());
        capMatchBadge.hidden = !measured || !hasCapFilter;
        if (measured && hasCapFilter) {
          capMatchBadge.textContent = `일치 ${list.length} / ${CAPABILITIES.length}건`;
        }
      }

      const listEl = document.getElementById("capListBody");
      if (listEl) {
        const frag = document.createDocumentFragment();
        if (list.length === 0) {
          frag.appendChild(createEmptyStateEl({
            title: !measured
              ? "수집된 지원 기능 목록이 없습니다 (미측정)"
              : (CAPABILITIES.length === 0 ? "등록된 지원 기능이 없습니다." : "조건에 일치하는 지원 기능이 없습니다."),
            desc: !measured ? humanizeErrorReason(panelLastError.capabilities) : "필터를 초기화하면 전체 등록 지원 기능을 다시 볼 수 있습니다.",
            actionLabel: CAPABILITIES.length > 0 ? "필터 초기화" : "",
            onAction: CAPABILITIES.length > 0 ? () => document.getElementById("capFilterResetBtn")?.click() : null,
            retryPanelId: !measured ? "capabilities" : ""
          }));
        } else {
          visibleList.forEach((c) => {
            const effTone = c.effect === "mutating" ? "human" : "live";
            const catKo = H.category(c.rawCategory || c.category);
            const modeKo = H.modeShort(c.defaultMode);
            const roleKo = H.role(c.requiredRole);
            const miniSummary = [
              `등록: ${(c.states.declared && c.states.declared.label) || "미측정"}`,
              `동작: ${(c.states.runtime && c.states.runtime.label) || "미측정"}`,
              `연결: ${(c.states.binding && c.states.binding.label) || "미측정"}`,
              `권한: ${(c.states.role && c.states.role.label) || "미측정"}`,
              `실행: ${(c.states.execution && c.states.execution.label) || "미측정"}`
            ].join(" · ");
            const miniDots = createEl("span", {
              className: "ag-cap-mini-dots",
              attrs: {
                title: miniSummary,
                "data-ut-title": `${c.name} · 5단계 준비 점검`,
                "data-ut-val": c.effectLabel,
                "data-ut-body": miniSummary,
                "data-ut-tone": effTone
              }
            },
              ...[c.states.declared, c.states.runtime, c.states.binding, c.states.role, c.states.execution].map((st, idx) => {
                const names = ["등록", "동작", "연결", "권한", "실행"];
                return createEl("span", {
                  className: `ag-cap-mini-dot tone-${safeTone(st && st.tone)}`,
                  attrs: { title: `${names[idx]}: ${(st && st.label) || "미측정"}` }
                });
              })
            );
            const btn = createEl("button", {
              type: "button",
              className: `ag-cat-row ag-cat-row-compact ag-cat-item${c.id === capState.selected ? " is-active is-selected" : ""}`,
              attrs: {
                "aria-selected": String(c.id === capState.selected),
                "data-pick-cap": c.id,
                "data-item-id": c.id,
                "data-ut-title": c.name,
                "data-ut-val": `${c.effectLabel} · ${roleKo}`,
                "data-ut-body": c.summary,
                "data-ut-meta": `${catKo} · 기본 모드: ${modeKo} (클릭하여 상세 보기)`,
                "data-ut-tone": effTone
              },
              onClick: (ev) => {
                capState.selected = c.id;
                Sel.syncIfActive("capabilities", c.id);
                renderCapabilitiesPanel();
                const freshBtn = document.querySelector(`button.ag-cat-row[data-pick-cap="${CSS.escape(c.id)}"]`) || ev.currentTarget;
                Shimmer.border(document.getElementById("capDetailInspector"), 850);
                openDomainInspector("capDetailInspector", freshBtn, { userGesture: true });
              }
            },
              createEl("div", { className: "ag-cat-row-head" },
                createEl("strong", { attrs: { title: c.name }, text: c.name }),
                createStatusInlineEl(effTone, c.effectLabel)
              ),
              createEl("div", { className: "ag-cat-row-sub", attrs: { title: c.summary }, text: c.summary }),
              createEl("div", { className: "ag-cat-row-foot" },
                createEl("span", { style: "display:inline-flex;align-items:center;gap:8px" }, miniDots, createEl("span", { text: catKo })),
                createEl("span", { text: `${roleKo} · ${modeKo}` })
              )
            );
            frag.appendChild(btn);
          });
          if (list.length > visibleList.length) {
            const rem = list.length - visibleList.length;
            const step = Math.min(10, rem);
            frag.appendChild(createEl("button", {
              type: "button",
              className: "cs-btn cs-btn-sm",
              id: "capLoadMoreBtn",
              style: "justify-self:center;margin-top:4px",
              attrs: { "data-no-float-open": "true" },
              text: `더 보기 (+${step}건 · 남은 ${rem}건)`,
              onClick: () => {
                capState.visibleLimit += 10;
                renderCapabilitiesPanel();
              }
            }));
          }
        }
        listEl.replaceChildren(frag);
        applyDomainI18nSync(document.querySelector('[data-panel-id="capabilities"]'));
      }

      const cap = CAPABILITIES.find((c) => c.id === capState.selected) || list[0] || null;
      const inspHost = document.getElementById("capDetailInspector");
      if (!cap) {
        setInspectorContent(inspHost, createEl("div", { className: "insp-card" },
          createSummaryCallout(!measured
            ? "수집된 지원 기능 목록이 없습니다 (미측정)."
            : "표시할 지원 기능을 선택해 주세요.")
        ));
        return;
      }

      const gateSpecs = [
        ["등록", cap.states.declared],
        ["동작", cap.states.runtime],
        ["연결", cap.states.binding],
        ["권한", cap.states.role],
        ["실행", cap.states.execution]
      ];
      const gateStepper = createEl("div", { className: "cs-stepper" });
      gateSpecs.forEach(([shortLbl, st], idx) => {
        if (idx > 0) gateStepper.appendChild(createEl("span", { className: "cs-step-sep", attrs: { "aria-hidden": "true" }, text: "→" }));
        const tone = safeTone(st && st.tone);
        const dotBg = tone === "live" ? "var(--sig-live)" : tone === "human" ? "var(--sig-human)" : tone === "sre" ? "var(--sig-sre)" : "var(--cs-text-soft)";
        gateStepper.appendChild(createEl("span", {
          className: `cs-step${tone === "live" ? " is-done" : ""}`,
          attrs: { "data-ut-tip": `${shortLbl}: ${(st && st.label) || "미측정"}` }
        }, createEl("span", { className: "cs-dot", style: `background:${dotBg}` }), createEl("span", { text: `${shortLbl} · ${(st && st.label) || "미측정"}` })));
      });

      const agentsWrap = createEl("div", { className: "ag-code-chips" });
      cap.agents.forEach((nm) => {
        const slug = safeAgentSlug(nm);
        agentsWrap.appendChild(createEl("a", {
          className: "ag-agent-chip-btn",
          attrs: { "data-action-surface": "navigate" },
          href: Sel.buildUrl("agents", slug)
        },
          createIconEl(nm, "ag-icon ag-icon-sm"),
          createEl("span", { text: `${nm} →` })
        ));
      });

      const rawCatLow = String(cap.rawCategory || cap.category || "").toLowerCase();
      const capAgentsSet = new Set(cap.agents || []);
      const relatedAll = (typeof SKILLS !== "undefined" && Array.isArray(SKILLS))
        ? SKILLS.filter((sk) => {
            const pubLow = String(sk.publisher || "").toLowerCase();
            if (rawCatLow && pubLow.includes(rawCatLow)) return true;
            return Array.isArray(sk.allowedAgents) && sk.allowedAgents.some((ag) => capAgentsSet.has(ag));
          })
        : [];
      const relatedSkills = relatedAll.slice(0, 4);
      const relatedWrap = createEl("div", { className: "ag-code-chips" });
      if (relatedSkills.length > 0) {
        relatedSkills.forEach((sk) => {
          relatedWrap.appendChild(createEl("button", {
            type: "button",
            className: "ag-agent-chip-btn",
            attrs: { "data-action-surface": "navigate", title: sk.id },
            text: sk.displayTitle || sk.id,
            onClick: () => {
              skillState.selected = sk.id;
              renderSkillsPanel();
              jumpToTab("skills");
              Sel.set(sk.id);
            }
          }));
        });
        if (relatedAll.length > relatedSkills.length) {
          relatedWrap.appendChild(createEl("span", { style: "font-size:12px;color:var(--cs-text-soft);font-variant-numeric:tabular-nums", text: `외 ${relatedAll.length - relatedSkills.length}건` }));
        }
      } else {
        relatedWrap.appendChild(createEl("span", { style: "font-size:12px;color:var(--cs-text-soft)", text: "직접 연결된 도구·워크플로 없음" }));
      }

      const approvalText = cap.effect === "mutating"
        ? `${H.role(cap.requiredRole)} · 승인 필수`
        : `${H.role(cap.requiredRole)} · 자동 조회`;

      const primaryPromoLink = createEl("a", {
        className: "cs-btn cs-btn-sm cs-btn-accent",
        attrs: { "data-action-surface": "navigate" },
        href: `/governance/promotion-gates?item=${encodeURIComponent(cap.id)}`,
        text: "자동화 승격 심사"
      });
      const secIamLink = createEl("a", {
        className: "cs-btn cs-btn-sm",
        attrs: { "data-action-surface": "navigate" },
        href: Sel.buildUrl("settings-iam", cap.requiredRole),
        text: "접근 권한 확인"
      });
      const secAskBtn = createEl("button", {
        type: "button", className: "cs-btn cs-btn-sm",
        attrs: { "data-action-surface": "chat" },
        text: "기능 적용 질문",
        onClick: () => {
          const promptText = `'${cap.name}'(${cap.id}) 지원 기능의 변경 영향(${cap.effectLabel}), 승인 요건(${approvalText}), 현재 환경 적용 가능성을 설명해 줘.`;
          const fc = {
            source_domain: "agents",
            source_panel: "capabilities",
            entity_kind: "capability",
            entity_id: String(cap.id || ""),
            display_title: String(cap.name || ""),
            raw_reason: `${H.category(cap.rawCategory || cap.category)} · ${cap.effectLabel} · ${approvalText}`
          };
          if (typeof window.fdaiAskChatWithContext === "function") {
            window.fdaiAskChatWithContext(promptText, fc);
          } else {
            askInChat(promptText);
          }
        }
      });

      nameInspector(inspHost, cap.name);
      setInspectorContent(inspHost, [
        createEl("div", { className: "insp-card" },
          createEl("div", { style: "display:flex;justify-content:space-between;align-items:flex-start;gap:8px" },
            createEl("div", null,
              createEl("div", { className: "insp-title", text: "요약" }),
              createEl("h4", { style: "margin:0;font-size:15px", text: cap.name })
            ),
            createBadgeEl(cap.effect === "mutating" ? "human" : "live", cap.effectLabel)
          ),
          createSummaryCallout(cap.summary || "등록된 지원 기능입니다."),
          createKvGridEl([
            ["분야", H.category(cap.rawCategory || cap.category)],
            ["필요한 권한", approvalText],
            ["동작 모드", H.modeShort(cap.defaultMode)],
            ["관련 도구 · 워크플로", skillState.measured || !isLiveModeNow() ? `${relatedAll.length}건` : "조회 중"]
          ])
        ),
        createEl("div", { className: "ag-dr-section cs-dr-section cs-subpanel" },
          createEl("div", { className: "ag-dr-sec-head" },
            createEl("span", { className: "cs-dr-section-title", text: "준비 상태" })
          ),
          gateStepper
        ),
        createEl("div", { className: "ag-dr-section cs-dr-section cs-subpanel" },
          createEl("div", { className: "ag-dr-sec-head" },
            createEl("span", { className: "cs-dr-section-title", text: `참여 에이전트 (${cap.agents.length}) · 관련 도구` })
          ),
          agentsWrap,
          createEl("div", { style: "margin-top:6px" }, relatedWrap)
        ),
        createEl("div", { className: "insp-card cs-subpanel" },
          createEl("div", { className: "insp-title", text: "더 확인할 곳" }),
          createEl("div", { className: "ag-insp-action-bar" }, primaryPromoLink, secIamLink, secAskBtn)
        ),
        createTechDetailsEl([["기능 ID", cap.id]], null, "추적 정보")
      ]);
    }

    function syncCapEffectUi(effectVal) {
      const sel = document.getElementById("capEffectFilter");
      if (sel) sel.value = effectVal;
      document.querySelectorAll("[data-cap-effect-tab]").forEach((b) => {
        const on = b.getAttribute("data-cap-effect-tab") === effectVal;
        b.classList.toggle("is-active", on);
        b.setAttribute("aria-pressed", String(on));
      });
    }

    document.querySelectorAll("[data-cap-cat]").forEach((btn) => {
      btn.addEventListener("click", () => {
        capState.cat = btn.getAttribute("data-cap-cat") || "all";
        capState.visibleLimit = 10;
        syncAgentUrlParams({ cat: capState.cat });
        document.querySelectorAll("[data-cap-cat]").forEach((b) => b.classList.toggle("is-active", b === btn));
        renderCapabilitiesPanel();
      });
    });
    document.querySelectorAll("[data-cap-effect-tab]").forEach((btn) => {
      btn.addEventListener("click", () => {
        capState.effect = btn.getAttribute("data-cap-effect-tab") || "all";
        capState.visibleLimit = 10;
        syncAgentUrlParams({ effect: capState.effect });
        syncCapEffectUi(capState.effect);
        renderCapabilitiesPanel();
      });
    });
    document.querySelectorAll("[data-cap-promo]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const nextPromo = btn.getAttribute("data-cap-promo") || "all";
        capState.promo = (nextPromo !== "all" && capState.promo === nextPromo) ? "all" : nextPromo;
        capState.visibleLimit = 10;
        syncAgentUrlParams({ promo: capState.promo === "all" ? null : capState.promo });
        document.querySelectorAll("[data-cap-promo]").forEach((b) => {
          const on = b.getAttribute("data-cap-promo") === capState.promo;
          b.classList.toggle("is-active", on);
          b.setAttribute("aria-pressed", String(on));
        });
        renderCapabilitiesPanel();
      });
    });
    document.getElementById("capEffectFilter")?.addEventListener("change", (e) => {
      capState.effect = e.target.value || "all";
      capState.visibleLimit = 10;
      syncAgentUrlParams({ effect: capState.effect });
      syncCapEffectUi(capState.effect);
      renderCapabilitiesPanel();
    });
    document.getElementById("capRoleFilter")?.addEventListener("change", (e) => {
      capState.role = e.target.value || "all";
      capState.visibleLimit = 10;
      syncAgentUrlParams({ role: capState.role });
      renderCapabilitiesPanel();
    });
    const capSearch = document.getElementById("capSearchInput");
    const capClear = document.getElementById("capSearchClear");
    const debouncedCapSearch = debounce(() => { syncAgentUrlParams({ q: capState.q.trim() }); renderCapabilitiesPanel(); }, 220);
    capSearch?.addEventListener("input", () => {
      capState.q = capSearch.value;
      capState.visibleLimit = 10;
      if (capClear) capClear.hidden = !capState.q;
      debouncedCapSearch();
    });
    capSearch?.addEventListener("keydown", (e) => {
      if (e.key === "Escape" && capSearch.value) {
        e.preventDefault();
        capSearch.value = "";
        capState.q = "";
        capState.visibleLimit = 10;
        if (capClear) capClear.hidden = true;
        syncAgentUrlParams({ q: null });
        renderCapabilitiesPanel();
      }
    });
    capClear?.addEventListener("click", () => {
      if (capSearch) { capSearch.value = ""; capState.q = ""; capState.visibleLimit = 10; capClear.hidden = true; capSearch.focus(); }
      syncAgentUrlParams({ q: null });
      renderCapabilitiesPanel();
    });
    document.getElementById("capExportJsonlBtn")?.addEventListener("click", (ev) => {
      const list = CAPABILITIES.map((c) => ({
        id: c.id, name: c.name, category: c.category,
        effect: c.effect, required_role: c.requiredRole,
        default_mode: c.defaultMode, promotion_stage: c.promotionStage || "",
        agents: c.agents || []
      }));
      exportJsonlSafe("fdai-agent-capabilities.jsonl", list);
      pushAgentsActivity("capabilities.export.jsonl", `${list.length}건`);
      flashButtonFeedback(ev.currentTarget, "내보냄 ✓", 1800);
      showLocalToast(`지원 기능 목록 ${list.length}건을 파일로 다운로드했습니다.`);
    });

    let pendingDeepLinkItem = "";
    let pendingDeepLinkPanel = "";
    let pendingDeepLinkOpenDrawer = false;
    let pendingDeepLinkNeedsFocus = false;

    function findAgentByToken(raw) {
      const tok = String(raw || "").trim().replace(/^agent:/i, "").toLowerCase();
      if (!tok) return null;
      return AGENTS.find((a) => a.id === tok || a.name.toLowerCase() === tok) || null;
    }

    function matchesActivityFilters(tr) {
      const status = actState.status.toLowerCase();
      if (status !== "all") {
        const vals = [tr.status, tr.outcome, tr.tone, ...(tr.steps || []).map((s) => `${s.outcome || ""} ${s.result || ""} ${s.tone || ""}`)]
          .map((value) => String(value || "").toLowerCase());
        if (status === "ok") {
          const okHit = tr.tone === "live" || vals.some((v) => v.includes("ok") || v.includes("완료") || v.includes("정상") || v.includes("pass"));
          if (!okHit) return false;
        } else if (status === "pending") {
          const pendHit = tr.tone === "human" || vals.some((v) => v.includes("hil") || v.includes("대기") || v.includes("pending") || v.includes("review") || v.includes("검토"));
          if (!pendHit) return false;
        } else if (status === "attention") {
          const attHit = tr.tone === "sre" || tr.tone === "sec" || vals.some((v) => v.includes("deny") || v.includes("abstain") || v.includes("block") || v.includes("fail") || v.includes("차단") || v.includes("주의") || v.includes("높음") || v.includes("긴급"));
          if (!attHit) return false;
        } else if (!vals.some((v) => v === status)) {
          return false;
        }
      }
      if (globalSubScope === "all") return true;
      const scope = globalSubScope.toLowerCase().replace(/\/+$/, "");
      return tr.steps.some((s) => {
        const ref = String(s.targetRef || s.target || "").toLowerCase().replace(/\/+$/, "");
        return ref === scope || ref.startsWith(`${scope}/`) || ref.startsWith(`/subscriptions/${scope}/`);
      });
    }

    function matchesCapabilityFilters(c) {
      if (capState.agent !== "all" && !c.agents.includes(capState.agent)) return false;
      return capState.status === "all" || [c.status, c.lifecycle, c.defaultMode]
        .some((value) => String(value || "").toLowerCase() === capState.status);
    }

    function markDeepLinkSelection(selector, attribute, value) {
      let selected = null;
      document.querySelectorAll(selector).forEach((el) => {
        const on = el.getAttribute(attribute) === value;
        el.classList.toggle("is-selected", on);
        el.setAttribute("aria-selected", String(on));
        if (on && !el.closest("[hidden]")) selected = el;
      });
      return selected;
    }

    function syncAgentFilterControls() {
      const values = {
        hoSearchInput: hoState.q, hoFilterSelect: hoState.filter,
        actSearchInput: actState.q, actAgentSelect: actState.agent,
        skillSearchInput: skillState.q, skillAgentFilter: skillState.agent,
        capSearchInput: capState.q
      };
      Object.entries(values).forEach(([id, value]) => {
        const el = document.getElementById(id);
        if (el) el.value = value;
      });
      [["hoSearchClear", hoState.q], ["actSearchClear", actState.q],
        ["skillSearchClear", skillState.q], ["capSearchClear", capState.q]].forEach(([id, value]) => {
        const el = document.getElementById(id);
        if (el) el.hidden = !value;
      });
      document.querySelectorAll("[data-skill-facet]").forEach((el) => {
        el.classList.toggle("is-active", el.getAttribute("data-skill-facet") === skillState.facet);
      });
    }

    function syncAgentFiltersToUrl(clearItem) {
      const panel = activePanelId();
      const state = {
        handover: [hoState.agent, hoState.q, hoState.filter],
        "agent-activity": [actState.agent, actState.q, actState.status],
        skills: [skillState.agent, skillState.q, skillState.facet],
        capabilities: [capState.agent, capState.q, capState.status]
      }[panel];
      if (!state) return;
      const url = new URL(location.href);
      ["agent", "q", "status"].forEach((key, i) => {
        if (state[i] && state[i] !== "all") url.searchParams.set(key, state[i]);
        else url.searchParams.delete(key);
      });
      const itemAgent = findAgentByToken(url.searchParams.get("item"));
      if (clearItem || (itemAgent && state[0] !== "all" && itemAgent.name !== state[0])) url.searchParams.delete("item");
      const preserveDelibPath = panel === "agent-activity" && (actState.view === "deliberations" || isDelibPathLocation());
      if (!preserveDelibPath) {
        url.pathname = `/agents/${panel}`;
      }
      url.hash = "";
      const nextHref = `${url.pathname}${url.search}`;
      if (nextHref !== `${location.pathname}${location.search}`) {
        history.replaceState(history.state, "", nextHref);
      }
      pendingDeepLinkItem = url.searchParams.get("item") || url.searchParams.get("agent") || "";
      pendingDeepLinkPanel = panel;
      pendingDeepLinkOpenDrawer = false;
      pendingDeepLinkNeedsFocus = false;
    }

    function renderActiveAgentPanel(panel) {
      if (panel === "agents") renderAgentsPanel();
      else if (panel === "pantheon") { highlightOrgNode(orgState.selected); renderOrgInspector(orgState.selected); }
      else if (panel === "handover") { renderHandoverTable(); renderHandoverChecklist(); }
      else if (panel === "agent-activity") renderActivityPanel();
      else if (panel === "skills") renderSkillsPanel();
      else if (panel === "capabilities") renderCapabilitiesPanel();
    }

    function applyDeepLinkFromUrl(opts) {
      const options = opts || {};
      const panel = options.panel || activePanelId();
      const rawItem = options.item != null ? String(options.item).trim() : Sel.get();
      if (!rawItem) return false;
      const fromPulse = Boolean(options.fromPulse);
      if (fromPulse) return false;
      const shouldFocus = options.focus !== false;
      const shouldOpenDrawer = Boolean(options.openDrawer);
      const dlKey = `${panel}::${rawItem.toLowerCase()}`;
      const suppressed = shouldSuppressAutoInspector(panel, rawItem, { fromPulse, auto: options.userGesture !== true, source: "deeplink" });
      const canAutoOpen = shouldFocus && !suppressed && (options.forceOpen === true || !autoOpenedDeepLinkKeys.has(dlKey));
      if (pendingDeepLinkItem !== rawItem || pendingDeepLinkPanel !== panel) pendingDeepLinkNeedsFocus = true;
      pendingDeepLinkItem = rawItem;
      pendingDeepLinkPanel = panel;
      pendingDeepLinkOpenDrawer = shouldOpenDrawer;

      if (panel === "agents") {
        const found = findAgentByToken(rawItem);
        if (!found) return false;
        agState.selected = found.name;
        renderAgentsPanel();
        markDeepLinkSelection("#agRosterList [data-ag-pick]", "data-ag-pick", found.name);
        markDeepLinkSelection("#agConstellationSvg [data-ag-node]", "data-ag-node", found.name);
        markDeepLinkSelection("#agPaneCards [data-ag-card]", "data-ag-card", found.name);
        markDeepLinkSelection("#agTableBody [data-ag-row]", "data-ag-row", found.name);
        if (shouldFocus) {
          const targetEl = document.querySelector(`#agRosterList [data-ag-pick="${CSS.escape(found.name)}"]`)
            || document.querySelector(`#agConstellationSvg [data-ag-node="${CSS.escape(found.name)}"]`)
            || document.querySelector(`#agPaneCards [data-ag-card="${CSS.escape(found.name)}"]`)
            || document.querySelector(`#agTableBody [data-ag-row="${CSS.escape(found.name)}"]`);
          Sel.focus(targetEl);
        }
        if (canAutoOpen) {
          autoOpenedDeepLinkKeys.add(dlKey);
          if (shouldOpenDrawer) {
            openSafeAgentDrawer(found, { auto: true, source: "deeplink" });
          } else {
            openDomainInspector("agInspector", document.querySelector("#agRosterList .is-selected"), {
              auto: true, source: "deeplink", panel: "agents", item: rawItem
            });
          }
        }
        pendingDeepLinkNeedsFocus = false;
        return true;
      }

      if (panel === "pantheon") {
        const found = findAgentByToken(rawItem);
        if (!found) return false;
        orgState.selected = found.name;
        highlightOrgNode(found.name);
        renderOrgInspector(found.name);
        if (isLiveModeNow() && typeof fetchPantheonAgentLive === "function") {
          fetchPantheonAgentLive(found.name);
        }
        if (shouldFocus) {
          const node = document.querySelector(`#agOrgSvg [data-org-node="${CSS.escape(found.name)}"]`);
          Sel.focus(node);
          if (canAutoOpen) {
            autoOpenedDeepLinkKeys.add(dlKey);
            openDomainInspector("agOrgInspector", node, {
              auto: true, source: "deeplink", panel: "pantheon", item: rawItem
            });
          }
        }
        pendingDeepLinkNeedsFocus = false;
        return true;
      }

      if (panel === "handover") {
        const found = findAgentByToken(rawItem);
        if (!found) return false;
        hoState.agent = found.name;
        hoState.target = found.name;
        renderHandoverTable();
        renderHandoverChecklist();
        if (shouldFocus) {
          const row = document.querySelector(`#hoTableBody [data-ho-row="${CSS.escape(found.name)}"]`);
          Sel.focus(row);
        }
        pendingDeepLinkNeedsFocus = false;
        return true;
      }

      if (panel === "agent-activity") {
        if (/^delib-/i.test(rawItem)) {
          actState.view = "deliberations";
          if (typeof delibState === "object" && delibState) {
            delibState.selectedId = rawItem;
          }
          renderActivityPanel();
          if (typeof loadDeliberationDetail === "function") {
            loadDeliberationDetail(rawItem);
          }
          pendingDeepLinkNeedsFocus = false;
          return true;
        }
        const agMatch = findAgentByToken(rawItem);
        if (agMatch) {
          actState.agent = agMatch.name;
          actState.view = "swimlane";
          const sel = document.getElementById("actAgentSelect");
          if (sel) sel.value = agMatch.name;
          renderActivityPanel();
          const match = TRAJECTORIES.find((tr) => tr.id === actState.selectedCorr
            && matchesActivityFilters(tr) && tr.steps.some((s) => s.agent === agMatch.name));
          if (match) {
            actState.selectedCorr = match.id;
            const step = match.steps.find((s) => s.id === actState.selectedStepId && s.agent === agMatch.name)
              || match.steps.find((s) => s.agent === agMatch.name);
            actState.selectedStepId = step.id;
          }
          renderActivityPanel();
          const selected = markDeepLinkSelection("#actSwimLanes [data-pick-step]", "data-pick-step", actState.selectedStepId);
          if (match) renderPayloadInspector(match.steps.find((s) => s.id === actState.selectedStepId), match);
          else if (canAutoOpen && new URLSearchParams(location.search).get("item")) {
            // `?agent=` is only a filter. Open the drawer for an agent that was linked as the item.
            autoOpenedDeepLinkKeys.add(dlKey);
            openSafeAgentDrawer(agMatch, { auto: true, source: "deeplink" });
          }
          if (shouldFocus) Sel.focus(selected);
          if (canAutoOpen && match) {
            autoOpenedDeepLinkKeys.add(dlKey);
            openDomainInspector("actPayloadInspector", selected, {
              auto: true, source: "deeplink", panel: "agent-activity", item: rawItem
            });
          }
          if (match) pendingDeepLinkNeedsFocus = false;
          return true;
        }
        let targetCorr = rawItem;
        let targetStep = "";
        if (rawItem.includes("::")) {
          const parts = rawItem.split("::");
          targetCorr = parts[0] || "";
          targetStep = parts.slice(1).join("::");
        }
        let matchedTraj = TRAJECTORIES.find((tr) => tr.id.toLowerCase() === targetCorr.toLowerCase());
        if (!matchedTraj) {
          matchedTraj = TRAJECTORIES.find((tr) => tr.steps.some((s) => s.id.toLowerCase() === rawItem.toLowerCase() || String(s.seq || "") === rawItem));
          if (matchedTraj && !targetStep) {
            const hitStep = matchedTraj.steps.find((s) => s.id.toLowerCase() === rawItem.toLowerCase() || String(s.seq || "") === rawItem);
            if (hitStep) targetStep = hitStep.id;
          }
        }
        if (!matchedTraj) {
          pendingDeepLinkItem = rawItem;
          pendingDeepLinkPanel = "agent-activity";
          pendingDeepLinkOpenDrawer = shouldOpenDrawer;
          return false;
        }
        actState.selectedCorr = matchedTraj.id;
        if (actState.stepMode === "multi" && (!matchedTraj.steps || matchedTraj.steps.length < 2)) {
          actState.stepMode = "all";
          document.querySelectorAll("[data-act-step-mode]").forEach((b) => {
            const on = b.getAttribute("data-act-step-mode") === "all";
            b.classList.toggle("is-active", on);
            b.setAttribute("aria-pressed", String(on));
          });
        }
        if (actState.corrFilter !== "all" && actState.corrFilter !== matchedTraj.id) actState.corrFilter = "all";
        if (actState.agent !== "all" && !matchedTraj.steps.some((s) => s.agent === actState.agent)) actState.agent = "all";
        actState.quickFilter = "all";
        actState.hmSlotFilter = null;
        actState.batchRuleFilter = null;
        const matchedStep = targetStep && matchedTraj.steps.find((s) => s.id.toLowerCase() === targetStep.toLowerCase());
        actState.selectedStepId = matchedStep
          ? matchedStep.id
          : (matchedTraj.steps[0] ? matchedTraj.steps[0].id : "");
        actState.view = "swimlane";
        renderActivityPanel();
        markDeepLinkSelection("#actSwimLanes [data-pick-step]", "data-pick-step", actState.selectedStepId);
        if (shouldFocus) {
          const el = document.querySelector(`#actSwimLanes [data-pick-step="${CSS.escape(actState.selectedStepId)}"]`)
            || document.querySelector(`#actTrajList [data-pick-traj="${CSS.escape(matchedTraj.id)}"]`);
          Sel.focus(el);
          // Only open the floating step payload inspector when deep-linking directly to a specific step (cid::step)
          if (canAutoOpen && targetStep && matchedStep) {
            autoOpenedDeepLinkKeys.add(dlKey);
            openDomainInspector("actPayloadInspector", el, {
              auto: true, source: "deeplink", panel: "agent-activity", item: rawItem
            });
          }
        }
        pendingDeepLinkNeedsFocus = false;
        return true;
      }

      if (panel === "skills") {
        const agent = findAgentByToken(rawItem);
        if (agent) skillState.agent = agent.name;
        if (agent) renderSkillsPanel();
        const token = agent ? skillState.selected : rawItem;
        const tokLow = String(token || "").toLowerCase();
        const normTok = tokLow.replace(/[^a-z0-9]/g, "");
        const hit = SKILLS.find((s) => String(s.id || "").toLowerCase() === tokLow)
          || SKILLS.find((s) => String(s.id || "").toLowerCase().includes(tokLow)
            || String(s.displayTitle || "").toLowerCase().includes(tokLow)
            || (normTok.length >= 4 && String(s.id || "").toLowerCase().replace(/[^a-z0-9]/g, "").includes(normTok)));
        if (!hit) {
          pendingDeepLinkItem = rawItem;
          pendingDeepLinkPanel = "skills";
          pendingDeepLinkOpenDrawer = shouldOpenDrawer;
          if (agent && canAutoOpen) {
            autoOpenedDeepLinkKeys.add(dlKey);
            openSafeAgentDrawer(agent, { auto: true, source: "deeplink" });
          }
          return false;
        }
        if (!agent) {
          if (skillState.facet !== "all" && hit.status !== skillState.facet) skillState.facet = "all";
          const hitKind = hit.kind || (String(hit.id || "").startsWith("workflow:") ? "workflow" : "action_type");
          if (skillState.kind !== "all" && hitKind !== skillState.kind) skillState.kind = "all";
          const hitCat = hit.categoryLabel || H.category(hit.publisher);
          if (skillState.category !== "all" && hitCat !== skillState.category) skillState.category = "all";
          if (skillState.agent !== "all" && !hit.allowedAgents.includes(skillState.agent)) skillState.agent = "all";
        }
        skillState.selected = hit.id;
        // Ensure pagination limit includes the deep-linked item so DOM element exists & opens inspector
        const hitIdx = SKILLS.findIndex((s) => s.id === hit.id);
        if (hitIdx >= 0 && typeof skillState.visibleLimit === "number" && hitIdx >= skillState.visibleLimit) {
          skillState.visibleLimit = hitIdx + 12;
        }
        renderSkillsPanel();
        syncAgentFilterControls();
        markDeepLinkSelection("#skillListBody [data-pick-skill]", "data-pick-skill", skillState.selected);
        if (shouldFocus) {
          const el = document.querySelector(`#skillListBody [data-pick-skill="${CSS.escape(hit.id)}"]`);
          Sel.focus(el);
          if (canAutoOpen) {
            autoOpenedDeepLinkKeys.add(dlKey);
            openDomainInspector("skillDetailInspector", el, {
              auto: true, source: "deeplink", panel: "skills", item: rawItem
            });
          }
        }
        pendingDeepLinkNeedsFocus = false;
        return true;
      }

      if (panel === "capabilities") {
        const agent = findAgentByToken(rawItem);
        if (agent) capState.agent = agent.name;
        if (agent) renderCapabilitiesPanel();
        const token = agent ? capState.selected : rawItem;
        const tokLow = String(token || "").toLowerCase();
        const normTok = tokLow.replace(/[^a-z0-9]/g, "");
        const hit = CAPABILITIES.find((c) => String(c.id || "").toLowerCase() === tokLow)
          || CAPABILITIES.find((c) => String(c.id || "").toLowerCase().includes(tokLow)
            || String(c.name || "").toLowerCase().includes(tokLow)
            || (normTok.length >= 4 && String(c.id || "").toLowerCase().replace(/[^a-z0-9]/g, "").includes(normTok)));
        if (!hit) {
          pendingDeepLinkItem = rawItem;
          pendingDeepLinkPanel = "capabilities";
          pendingDeepLinkOpenDrawer = shouldOpenDrawer;
          if (agent && canAutoOpen) {
            autoOpenedDeepLinkKeys.add(dlKey);
            openSafeAgentDrawer(agent, { auto: true, source: "deeplink" });
          }
          return false;
        }
        if (!agent) {
          if (capState.cat !== "all" && hit.category !== capState.cat) capState.cat = "all";
          if (capState.effect !== "all" && hit.effect !== capState.effect) capState.effect = "all";
          if (capState.role !== "all" && hit.requiredRole !== capState.role) capState.role = "all";
          if (capState.agent !== "all" && !hit.agents.includes(capState.agent)) capState.agent = "all";
        }
        capState.selected = hit.id;
        const capHitIdx = CAPABILITIES.findIndex((c) => c.id === hit.id);
        if (capHitIdx >= 0 && typeof capState.visibleLimit === "number" && capHitIdx >= capState.visibleLimit) {
          capState.visibleLimit = capHitIdx + 10;
        }
        renderCapabilitiesPanel();
        syncAgentFilterControls();
        markDeepLinkSelection("#capListBody [data-pick-cap]", "data-pick-cap", capState.selected);
        if (shouldFocus) {
          const el = document.querySelector(`#capListBody [data-pick-cap="${CSS.escape(hit.id)}"]`);
          Sel.focus(el);
          if (canAutoOpen) {
            autoOpenedDeepLinkKeys.add(dlKey);
            openDomainInspector("capDetailInspector", el, {
              auto: true, source: "deeplink", panel: "capabilities", item: rawItem
            });
          }
        }
        pendingDeepLinkNeedsFocus = false;
        return true;
      }

      return false;
    }

    function tryResolvePendingDeepLink(panelId, opts) {
      if (opts && opts.fromPulse) return;
      const targetPanel = activePanelId();
      if (targetPanel !== panelId) return;
      if (pendingDeepLinkItem && pendingDeepLinkPanel === panelId && pendingDeepLinkNeedsFocus) {
        applyDeepLinkFromUrl({
          panel: panelId,
          item: pendingDeepLinkItem,
          focus: true,
          openDrawer: pendingDeepLinkOpenDrawer
        });
        return;
      }
      const currentUrlItem = Sel.get();
      if (currentUrlItem) {
        const dlKey = `${panelId}::${currentUrlItem.toLowerCase()}`;
        if (!autoOpenedDeepLinkKeys.has(dlKey) && !shouldSuppressAutoInspector(panelId, currentUrlItem, opts)) {
          applyDeepLinkFromUrl({ panel: panelId, item: currentUrlItem, focus: true, openDrawer: false });
        }
      }
    }

    function applyInitialAgentContext() {
      const searchParams = new URLSearchParams(location.search || "");
      const panel = activePanelId();
      const rawItem = (searchParams.get("item") || searchParams.get("agent") || "").trim();
      const found = findAgentByToken(rawItem);
      const explicitAgent = findAgentByToken(searchParams.get("agent"));
      const agent = explicitAgent || found;
      const name = agent ? agent.name : "all";
      const q = searchParams.get("q") || "";
      const status = (searchParams.get("status") || "all").toLowerCase();
      const rawView = (searchParams.get("view") || searchParams.get("tab") || "").trim().toLowerCase();
      const pathDelibId = typeof parseDelibPathSessionId === "function" ? parseDelibPathSessionId() : "";
      const bootDelibId = (window.__FDAI_V1_BOOTSTRAP__
        && ((window.__FDAI_V1_BOOTSTRAP__.extra && window.__FDAI_V1_BOOTSTRAP__.extra.deliberationSessionId)
          || window.__FDAI_V1_BOOTSTRAP__.deliberationSessionId)) || "";
      const rawDelib = (pathDelibId || bootDelibId || searchParams.get("delib") || searchParams.get("session_id") || searchParams.get("session") || "").trim();
      const isDelibPath = typeof isDelibPathLocation === "function" && isDelibPathLocation();
      const rawDtab = (searchParams.get("dtab") || "").trim().toLowerCase();
      const rawCad = (searchParams.get("cad") || "").trim().toLowerCase();
      const rawCalib = searchParams.get("calib");
      const rawDq = searchParams.get("dq") || "";

      if (panel === "agents") {
        agState.view = ["constellation", "table", "cards"].includes(rawView) ? rawView : "constellation";
        agState.status = ["all", "active", "working", "watching", "idle", "stopped", "unobserved"].includes(status) ? status : "all";
        const rawLayer = (searchParams.get("layer") || "all").toLowerCase();
        agState.layer = ["all", "governance", "pipeline", "domain"].includes(rawLayer) ? rawLayer : "all";
        const rawRole = (searchParams.get("role") || "all").toLowerCase();
        agState.roleGroup = ["all", "observe", "reason", "safety", "execute", "audit"].includes(rawRole) ? rawRole : "all";
        const rawSort = (searchParams.get("sort") || "").toLowerCase();
        if (rawSort === "org" || rawSort === "activity") agState.sort = rawSort;
        agState.q = q;
        const agSearchEl = document.getElementById("agSearchInput");
        if (agSearchEl) agSearchEl.value = agState.q;
        const agClearEl = document.getElementById("agSearchClear");
        if (agClearEl) agClearEl.hidden = !agState.q;
        const agLayerEl = document.getElementById("agLayerSelect");
        if (agLayerEl) agLayerEl.value = agState.layer;
        if (typeof syncAgViewTabs === "function") syncAgViewTabs();
        if (typeof syncAgStatusButtons === "function") syncAgStatusButtons();
        if (typeof syncAgRoleGroupButtons === "function") syncAgRoleGroupButtons();
      } else if (panel === "pantheon") {
        const rawBranch = (searchParams.get("branch") || "all").toLowerCase();
        orgState.branch = ["all", "forseti", "thor", "staff"].includes(rawBranch) ? rawBranch : "all";
        orgState.q = q;
        const orgSearchEl = document.getElementById("orgResourceSearch");
        if (orgSearchEl) orgSearchEl.value = orgState.q;
        const orgClearEl = document.getElementById("orgResourceClear");
        if (orgClearEl) orgClearEl.hidden = !orgState.q;
        document.querySelectorAll("[data-org-branch]").forEach((b) => {
          const on = b.getAttribute("data-org-branch") === orgState.branch;
          b.classList.toggle("is-active", on);
          b.setAttribute("aria-pressed", String(on));
        });
      } else if (panel === "handover") {
        hoState.agent = name;
        hoState.q = q;
        const rawHoFilter = (searchParams.get("filter") || status || "all").toLowerCase();
        hoState.filter = ["all", "risk", "unassigned", "safe", "proposal", "complete", "custom"].includes(rawHoFilter) ? rawHoFilter : "all";
        const hoSearchEl = document.getElementById("hoSearchInput");
        if (hoSearchEl) hoSearchEl.value = hoState.q;
        const hoClearEl = document.getElementById("hoSearchClear");
        if (hoClearEl) hoClearEl.hidden = !hoState.q;
        const hoFilterEl = document.getElementById("hoFilterSelect");
        if (hoFilterEl) hoFilterEl.value = hoState.filter;
      } else if (panel === "agent-activity") {
        actState.agent = name;
        actState.q = q;
        actState.status = status;
        const actStatusEl = document.getElementById("actStatusSelect");
        if (actStatusEl) actStatusEl.value = ["all", "ok", "pending", "attention"].includes(actState.status) ? actState.status : "all";
        const rawCorr = (searchParams.get("corr") || "all").trim();
        actState.corrFilter = rawCorr || "all";
        const rawLane = (searchParams.get("lane") || "all").trim().toLowerCase();
        actState.logLane = rawLane || "all";
        const actSearchEl = document.getElementById("actSearchInput");
        if (actSearchEl) actSearchEl.value = actState.q;
        const actClearEl = document.getElementById("actSearchClear");
        if (actClearEl) actClearEl.hidden = !actState.q;
        document.querySelectorAll("[data-log-lane]").forEach((b) => {
          const on = (b.getAttribute("data-log-lane") || "all") === actState.logLane;
          b.classList.toggle("is-active", on);
          b.setAttribute("aria-pressed", String(on));
        });
        const viewAlias = {
          swimlane: "swimlane",
          trajectory: "swimlane",
          logs: "livelog",
          log: "livelog",
          livelog: "livelog",
          heatmap: "heatmap",
          deliberations: "deliberations",
          deliberation: "deliberations"
        };
        if (isDelibPath || rawDelib || /^delib-/i.test(rawItem)) {
          actState.view = "deliberations";
          if (typeof delibState === "object" && delibState) {
            if (rawDelib || /^delib-/i.test(rawItem)) {
              delibState.selectedId = rawDelib || rawItem;
            }
            if (["all", "morning", "weekly", "monthly", "situational"].includes(rawCad)) {
              delibState.cadFilter = rawCad;
            }
            if (rawCalib === "1" || rawCalib === "true") {
              delibState.showCalibration = true;
            }
            if (rawDq) {
              delibState.searchQ = rawDq;
              const dqEl = document.getElementById("delibSearchInput");
              if (dqEl) dqEl.value = rawDq;
            }
            if (["policy", "run", "prompts", "drafts"].includes(rawDtab)) {
              delibState.pendingDtab = rawDtab;
            } else if (typeof closeDelibDrawer === "function" && delibState.drawerMode) {
              closeDelibDrawer({ skipUrlSync: true });
            }
          }
        } else if (rawView && viewAlias[rawView]) {
          actState.view = viewAlias[rawView];
          if (actState.view === "deliberations" && typeof delibState === "object" && delibState) {
            if (["all", "morning", "weekly", "monthly", "situational"].includes(rawCad)) {
              delibState.cadFilter = rawCad;
            }
            if (rawCalib === "1" || rawCalib === "true") {
              delibState.showCalibration = true;
            }
            if (rawDq) {
              delibState.searchQ = rawDq;
              const dqEl = document.getElementById("delibSearchInput");
              if (dqEl) dqEl.value = rawDq;
            }
            if (["policy", "run", "prompts", "drafts"].includes(rawDtab)) {
              delibState.pendingDtab = rawDtab;
            }
          }
        } else {
          actState.view = "swimlane";
        }
      } else if (panel === "skills") {
        skillState.agent = name;
        skillState.q = q;
        skillState.facet = ["all", "eligible", "diagnose", "blocked"].includes(status) ? status : "all";
        const rawKind = (searchParams.get("kind") || "all").toLowerCase();
        skillState.kind = ["all", "workflow", "action_type"].includes(rawKind) ? rawKind : "all";
        const rawRisk = (searchParams.get("risk") || "all").toUpperCase();
        skillState.risk = ["ALL", "A0", "A1", "A2", "A3", "A4"].includes(rawRisk) ? (rawRisk === "ALL" ? "all" : rawRisk) : "all";
        skillState.category = searchParams.get("cat") || "all";
        const skSearchEl = document.getElementById("skillSearchInput");
        if (skSearchEl) skSearchEl.value = skillState.q;
        const skClearEl = document.getElementById("skillSearchClear");
        if (skClearEl) skClearEl.hidden = !skillState.q;
        const skCatEl = document.getElementById("skillCategoryFilter");
        if (skCatEl) skCatEl.value = skillState.category;
        document.querySelectorAll("[data-skill-facet]").forEach((b) => b.classList.toggle("is-active", (b.getAttribute("data-skill-facet") || "all") === skillState.facet));
        document.querySelectorAll("[data-skill-kind]").forEach((b) => b.classList.toggle("is-active", (b.getAttribute("data-skill-kind") || "all") === skillState.kind));
        document.querySelectorAll("[data-skill-risk]").forEach((b) => {
          const on = (b.getAttribute("data-skill-risk") || "all") === skillState.risk;
          b.classList.toggle("is-active", on);
          b.setAttribute("aria-pressed", String(on));
        });
      } else if (panel === "capabilities") {
        capState.agent = name;
        capState.q = q;
        capState.status = status;
        capState.cat = searchParams.get("cat") || "all";
        capState.effect = searchParams.get("effect") || "all";
        const rawPromo = (searchParams.get("promo") || "all").toLowerCase();
        capState.promo = ["all", "shadow", "enforce"].includes(rawPromo) ? rawPromo : "all";
        document.querySelectorAll("[data-cap-promo]").forEach((b) => {
          const on = (b.getAttribute("data-cap-promo") || "all") === capState.promo;
          b.classList.toggle("is-active", on);
          b.setAttribute("aria-pressed", String(on));
        });
        capState.role = searchParams.get("role") || "all";
        const capSearchEl = document.getElementById("capSearchInput");
        if (capSearchEl) capSearchEl.value = capState.q;
        const capClearEl = document.getElementById("capSearchClear");
        if (capClearEl) capClearEl.hidden = !capState.q;
        const capRoleEl = document.getElementById("capRoleFilter");
        if (capRoleEl) capRoleEl.value = capState.role;
        document.querySelectorAll("[data-cap-cat]").forEach((b) => b.classList.toggle("is-active", (b.getAttribute("data-cap-cat") || "all") === capState.cat));
        if (typeof syncCapEffectUi === "function") syncCapEffectUi(capState.effect);
      }
      syncGlobalSubscriptionScope();
      syncAgentFilterControls();
      if (pendingDeepLinkItem !== rawItem || pendingDeepLinkPanel !== panel) pendingDeepLinkNeedsFocus = Boolean(rawItem);
      pendingDeepLinkItem = rawItem;
      pendingDeepLinkPanel = panel;
      pendingDeepLinkOpenDrawer = panel === "agents";
      if (found) {
        agState.selected = found.name;
        orgState.selected = found.name;
        hoState.target = found.name;
      }
    }

    let tipEnhanceQueued = false;
