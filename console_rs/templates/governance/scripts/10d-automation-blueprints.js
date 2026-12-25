    /* ── 10d. Automation Blueprints Panel (Governance > Workflow Builder Subtab) ── */
    const SAMPLE_GOV_BLUEPRINTS = [
      {
        id: "bp-sre-01",
        state: "materialized",
        tone: "live",
        stateLabelKo: "승격 완료",
        stateLabelEn: "Promoted",
        titleKo: "AKS 파드 OOMKill 원인 분석 · 롤백 초안",
        titleEn: "AKS Pod OOMKill Root-Cause Analysis & Rollback Draft",
        scope: "prod-core-kr/aks",
        isoKo: "엄격 샌드박스 격리 (60초)",
        isoEn: "Strict Sandbox Isolation (60s)",
        toolsKo: "쿠버네티스 조회, 메트릭 조회",
        toolsEn: "Kubernetes Read, Metrics Read",
        rawTools: "query_inventory, get_pod_logs",
        costKo: "$0.0120/회",
        costEn: "$0.0120/run",
        modeKo: "실제 적용 (Enforce)",
        modeEn: "Enforce",
        confidence: "0.96",
        scheduleKo: "이벤트 기반",
        scheduleEn: "Event-driven"
      },
      {
        id: "bp-sec-04",
        state: "materialized",
        tone: "live",
        stateLabelKo: "승격 완료",
        stateLabelEn: "Promoted",
        titleKo: "Key Vault 만료 방화벽 예외 점검 및 회수 제안",
        titleEn: "Key Vault Expired Firewall Exemption Audit & Revocation Proposal",
        scope: "sec-shared-hub/kv",
        isoKo: "보안 샌드박스 격리 (45초)",
        isoEn: "Security Sandbox Isolation (45s)",
        toolsKo: "접근 권한 조회, 정책 평가",
        toolsEn: "Access Read, Policy Evaluation",
        rawTools: "query_inventory, policy_eval",
        costKo: "$0.0080/회",
        costEn: "$0.0080/run",
        modeKo: "실제 적용 (Enforce)",
        modeEn: "Enforce",
        confidence: "0.94",
        scheduleKo: "매일 02:00 UTC",
        scheduleEn: "Daily 02:00 UTC"
      },
      {
        id: "bp-fin-02",
        state: "draft",
        tone: "neutral",
        stateLabelKo: "초안 · 모의 실행",
        stateLabelEn: "Draft · Shadow",
        titleKo: "야간 유휴 배치 노드 풀 비용 절감 제안",
        titleEn: "Off-Peak Idle Batch Node Pool Cost Optimization Proposal",
        scope: "prod-data-platform/aks",
        isoKo: "조회 전용 격리 (90초)",
        isoEn: "Read-Only Isolation (90s)",
        toolsKo: "비용 조회, 노드 풀 조회",
        toolsEn: "Cost Read, Node Pool Read",
        rawTools: "query_cost, get_resource_state",
        costKo: "$0.0150/회",
        costEn: "$0.0150/run",
        modeKo: "모의 실행 (Shadow)",
        modeEn: "Shadow",
        confidence: "0.88",
        scheduleKo: "주말·야간 점검",
        scheduleEn: "Off-peak Schedule"
      },
      {
        id: "bp-db-07",
        state: "draft",
        tone: "sre",
        stateLabelKo: "심사 대기",
        stateLabelEn: "Pending Review",
        titleKo: "PostgreSQL 연결 풀 포화 대응 사전 검증",
        titleEn: "PostgreSQL Connection Pool Saturation Pre-Check",
        scope: "prod-core-kr/postgres",
        isoKo: "DB 샌드박스 격리 (60초)",
        isoEn: "DB Sandbox Isolation (60s)",
        toolsKo: "DB 통계 조회, 모의 검증",
        toolsEn: "DB Stats Read, Dry-Run Verify",
        rawTools: "get_resource_state, dry_run_verify",
        costKo: "$0.0110/회",
        costEn: "$0.0110/run",
        modeKo: "모의 실행 (Shadow)",
        modeEn: "Shadow",
        confidence: "0.91",
        scheduleKo: "수동 요청 시",
        scheduleEn: "On-demand"
      }
    ];

    const GOV_BLUEPRINTS = [];
    let govBpSourceState = "loading"; // "loading" | "measured" | "not-measured" | "sample"
    let selectedGovBpId = "";

    function govBpIsEn() {
      return typeof isGovEnglishLocale === "function" && isGovEnglishLocale();
    }

    function govBpToolLabel(rawTool, isEn) {
      const k = String(rawTool || "").trim().toLowerCase();
      const mapKo = {
        query_inventory: "인벤토리 조회",
        get_resource_state: "리소스 상태 조회",
        get_pod_logs: "파드 로그 조회",
        list_incidents: "장애 이력 조회",
        read_only: "조회 전용",
        "read-only": "조회 전용",
        policy_eval: "정책 평가",
        query_cost: "비용 조회",
        dry_run_verify: "모의 검증"
      };
      const mapEn = {
        query_inventory: "Inventory Read",
        get_resource_state: "Resource State Read",
        get_pod_logs: "Pod Logs Read",
        list_incidents: "Incident History Read",
        read_only: "Read-Only",
        "read-only": "Read-Only",
        policy_eval: "Policy Evaluation",
        query_cost: "Cost Read",
        dry_run_verify: "Dry-Run Verify"
      };
      if (isEn) return mapEn[k] || String(rawTool || "read-only");
      return mapKo[k] || (typeof hAction === "function" ? hAction(rawTool) : String(rawTool || "조회 전용"));
    }

    function govBpScheduleLabel(rawExpr, rawClass, isEn) {
      const expr = String(rawExpr || "").trim();
      if (expr) {
        if (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.cron === "function") {
          const koCron = window.fdaiV1Humanize.cron(expr);
          if (koCron && koCron !== expr) return koCron;
        }
        return expr;
      }
      const cls = String(rawClass || "").trim();
      if (cls) return isEn ? cls : (typeof hMode === "function" ? hMode(cls) : cls);
      return isEn ? "On-demand" : "수동 요청 시";
    }

    // The proposals carry one English sentence. Known ones get a short name in both languages.
    function govBpTitle(intent, isEn) {
      const s = String(intent || "").trim();
      if (/^Verify daily inventory configuration baseline alignment/i.test(s)) return isEn ? "Daily configuration baseline check" : "일일 설정 기준선 점검";
      if (/^Inspect AKS cluster pod lifecycle/i.test(s)) return isEn ? "AKS cluster readiness check" : "AKS 클러스터 준비 상태 점검";
      return s;
    }

    function govBpDescription(intent, isEn) {
      const s = String(intent || "").trim();
      if (isEn) return s;
      if (/^Verify daily inventory configuration baseline alignment/i.test(s)) return "리소스 설정이 기준선과 같은지 매일 확인하고, 달라진 항목을 보고합니다.";
      if (/^Inspect AKS cluster pod lifecycle/i.test(s)) return "AKS 클러스터의 파드 상태와 분석기 준비 상태를 확인합니다.";
      return "";
    }

    function syncGovBlueprintFilterCounts() {
      const sel = document.getElementById("govBpStateFilter");
      const allEl = document.getElementById("govBpCountAll");
      const proEl = document.getElementById("govBpCountPromoted");
      const drfEl = document.getElementById("govBpCountDraft");
      const isEn = govBpIsEn();
      if (govBpSourceState === "loading" || govBpSourceState === "not-measured") {
        if (allEl) allEl.textContent = "-";
        if (proEl) proEl.textContent = "-";
        if (drfEl) drfEl.textContent = "-";
        if (sel && sel.options.length >= 3) {
          sel.options[0].textContent = isEn ? "Status: All" : "상태: 전체";
          sel.options[1].textContent = isEn ? "Promoted" : "승격 완료";
          sel.options[2].textContent = isEn ? "Draft · Shadow" : "초안 · 관찰 전용";
        }
        return;
      }
      const total = GOV_BLUEPRINTS.length;
      const matCnt = GOV_BLUEPRINTS.filter((x) => x.state === "materialized").length;
      const draftCnt = GOV_BLUEPRINTS.filter((x) => x.state === "draft").length;
      const fmtN = (n) => (typeof govFormatNumber === "function" ? govFormatNumber(n) : String(n));
      if (allEl) allEl.textContent = isEn ? fmtN(total) : `${fmtN(total)}건`;
      if (proEl) proEl.textContent = isEn ? fmtN(matCnt) : `${fmtN(matCnt)}건`;
      if (drfEl) drfEl.textContent = isEn ? fmtN(draftCnt) : `${fmtN(draftCnt)}건`;
      if (sel && sel.options.length >= 3) {
        sel.options[0].textContent = isEn ? `Status: All (${fmtN(total)})` : `상태: 전체 (${fmtN(total)})`;
        sel.options[1].textContent = isEn ? `Promoted (${fmtN(matCnt)})` : `승격 완료 (${fmtN(matCnt)})`;
        sel.options[2].textContent = isEn ? `Draft · Shadow (${fmtN(draftCnt)})` : `초안 · 관찰 전용 (${fmtN(draftCnt)})`;
      }
    }

    function openGovBlueprintDrawer(bp, triggerEl, opts) {
      if (!bp) return;
      const isEn = govBpIsEn();
      selectedGovBpId = bp.id;
      document.querySelectorAll("#govBpCardGrid .gov-bp-card").forEach((el) => {
        el.classList.toggle("is-selected", el.getAttribute("data-bp-id") === bp.id);
      });
      if (!applyingGovernanceUrlState && activeGovernancePanelId() === "automation-blueprints") {
        selSetItem(bp.id);
      }
      const title = isEn ? (bp.titleEn || bp.titleKo) : (bp.titleKo || bp.titleEn);
      const stateLabel = isEn ? (bp.stateLabelEn || bp.stateLabelKo) : (bp.stateLabelKo || bp.stateLabelEn);
      const mode = isEn ? (bp.modeEn || bp.modeKo) : (bp.modeKo || bp.modeEn);
      const iso = isEn ? (bp.isoEn || bp.isoKo) : (bp.isoKo || bp.isoEn);
      const tools = isEn ? (bp.toolsEn || bp.toolsKo) : (bp.toolsKo || bp.toolsEn);
      const cost = isEn ? (bp.costEn || bp.costKo) : (bp.costKo || bp.costEn);
      const fmtBpScope = (rawScope) => {
        const s = String(rawScope || "").trim();
        if (!s) return isEn ? "Not measured" : "미측정";
        return s.replace(/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/gi, (uuid) =>
          (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.shortSubscription === "function")
            ? window.fdaiV1Humanize.shortSubscription(uuid)
            : `${uuid.slice(0, 8)}…`
        );
      };
      if (typeof window.fdaiOpenFloatingDrawer === "function") {
        govPushActivity({ domain: "governance", panel: "automation-blueprints", action: "inspect_blueprint", id: bp.id, title });
        window.fdaiOpenFloatingDrawer({
          title,
          subtitle: isEn ? "Automation proposal" : "자동화 제안",
          badgeText: isEn ? (bp.badgeEn || stateLabel) : (bp.badgeKo || stateLabel),
          badgeTone: bp.tone || "neutral",
          facts: [
            [isEn ? "What it does" : "하는 일", isEn ? bp.descEn : bp.descKo],
            [isEn ? "Schedule" : "실행 주기", isEn ? bp.scheduleEn : bp.scheduleKo],
            [isEn ? "Applies to" : "적용 범위", fmtBpScope(bp.scopeRaw || bp.scope)],
            [isEn ? "Reads with" : "사용하는 도구", tools],
            [isEn ? "Limits" : "실행 한도", isEn ? bp.limitEn : bp.limitKo],
            [isEn ? "Estimated cost" : "예상 비용", cost],
            [isEn ? "Proposed by" : "제안한 에이전트", bp.proposer],
            [isEn ? "Confidence" : "제안 신뢰도", bp.confidence],
            [isEn ? "Last updated" : "마지막 갱신", bp.updatedAtRaw ? hTimestamp(bp.updatedAtRaw) : ""]
          ].filter(([, v]) => v && v !== "-"),
          body: govBlueprintSummary({ state: bp.rawState || bp.state, shadowOnly: bp.shadowOnly !== false }, isEn),
          itemId: bp.id,
          triggerEl: triggerEl || null,
          userGesture: opts && Object.prototype.hasOwnProperty.call(opts, "userGesture") ? opts.userGesture : true,
          techFacts: [
            [isEn ? "Proposal ID" : "제안 ID", bp.id],
            [isEn ? "Schedule expression" : "주기 표현식", bp.scheduleRaw],
            [isEn ? "Tool IDs" : "도구 ID", bp.rawTools],
            [isEn ? "Isolation profile" : "격리 프로필", bp.profileId]
          ].filter(([, v]) => v),
          footerLinks: [
            { label: isEn ? "Open automation runs" : "자동화 실행 현황 보기", href: "/operations/workflow-apps" },
            { label: isEn ? "Open promotion review" : "자동화 적용 심사 보기", href: "/governance/promotion-gates" }
          ]
        });
      }
    }

    function renderGovBlueprints() {
      const grid = document.getElementById("govBpCardGrid");
      if (!grid) return;
      const isEn = govBpIsEn();
      const q = (document.getElementById("govBpSearchInput")?.value || "").trim().toLowerCase();
      const st = document.getElementById("govBpStateFilter")?.value || "all";
      const metaEl = document.getElementById("govBpCountMeta");

      syncGovBlueprintFilterCounts();

      const rows = GOV_BLUEPRINTS.filter((bp) => {
        if (st !== "all" && bp.state !== st) return false;
        if (!q) return true;
        const hay = [
          bp.id, bp.titleKo, bp.titleEn, bp.scope,
          bp.isoKo, bp.isoEn, bp.toolsKo, bp.toolsEn, bp.rawTools
        ].join(" ").toLowerCase();
        return hay.includes(q);
      });

      if (metaEl) {
        if (govBpSourceState === "loading") {
          metaEl.textContent = isEn ? "Loading measured templates..." : "실측 자동화 템플릿 불러오는 중...";
        } else if (govBpSourceState === "not-measured") {
          metaEl.textContent = isEn ? "Not measured · awaiting connection" : "미측정 · 연결 대기";
        } else if (govBpSourceState === "sample") {
          metaEl.textContent = isEn
            ? `Showing ${rows.length} of ${GOV_BLUEPRINTS.length} sample templates`
            : `표본 ${rows.length} / ${GOV_BLUEPRINTS.length}건 표시 중 (Sample)`;
        } else {
          metaEl.textContent = isEn
            ? `Showing ${rows.length} of ${GOV_BLUEPRINTS.length} measured templates`
            : `실측 ${rows.length} / ${GOV_BLUEPRINTS.length}건 표시`;
        }
      }

      clearEl(grid);

      if (!rows.length) {
        const emptyBox = mkEl("div", { className: "gov-bp-empty" });
        let msg = isEn
          ? "No automation templates match the current search or status filter."
          : "검색 또는 상태 필터 조건에 일치하는 자동화 템플릿이 없습니다.";
        let dotColor = "var(--cs-text-soft)";
        if (govBpSourceState === "loading") {
          msg = isEn
            ? "Loading live automation blueprints from the governance ledger..."
            : "실측 자동화 템플릿 카탈로그를 불러오는 중입니다...";
        } else if (govBpSourceState === "not-measured") {
          msg = isEn
            ? "Automation blueprint ledger is unavailable; displayed as Not Measured (never substituted with 0 or sample items)."
            : "자동화 템플릿 원장에 연결할 수 없어 미측정 상태로 표시합니다 (0 또는 표본 데이터로 대체하지 않음).";
          dotColor = "var(--sig-sre)";
        } else if (!GOV_BLUEPRINTS.length) {
          msg = isEn
            ? "No automation blueprint candidates are registered yet in the live ledger."
            : "현재 실측 원장에 등록된 자동화 템플릿 후보가 아직 없습니다.";
          dotColor = "var(--sig-live)";
        }
        const msgRow = mkEl("div", { className: "gov-bp-empty-row" });
        msgRow.appendChild(mkEl("span", { className: "cs-dot", style: `background:${dotColor}` }));
        msgRow.appendChild(mkEl("span", null, msg));
        emptyBox.appendChild(msgRow);

        if (GOV_BLUEPRINTS.length > 0 && (q || st !== "all")) {
          const resetBtn = mkEl("button", { type: "button", className: "cs-btn cs-btn-sm" }, isEn ? "Reset Filters" : "필터 초기화");
          resetBtn.addEventListener("click", () => {
            const inp = document.getElementById("govBpSearchInput");
            const sel = document.getElementById("govBpStateFilter");
            if (inp) inp.value = "";
            if (sel) sel.value = "all";
            if (!applyingGovernanceUrlState && window.FdaiUrlState && activeGovernancePanelId() === "automation-blueprints") {
              window.FdaiUrlState.set({ q: null, state: null }, { push: true });
            }
            renderGovBlueprints();
          });
          emptyBox.appendChild(resetBtn);
        }
        grid.appendChild(emptyBox);
        return;
      }

      const frag = document.createDocumentFragment();
      rows.forEach((bp) => {
        const title = isEn ? (bp.titleEn || bp.titleKo) : (bp.titleKo || bp.titleEn);
        const stateLabel = isEn ? (bp.stateLabelEn || bp.stateLabelKo) : (bp.stateLabelKo || bp.stateLabelEn);
        const mode = isEn ? (bp.modeEn || bp.modeKo) : (bp.modeKo || bp.modeEn);
        const iso = isEn ? (bp.isoEn || bp.isoKo) : (bp.isoKo || bp.isoEn);
        const tools = isEn ? (bp.toolsEn || bp.toolsKo) : (bp.toolsKo || bp.toolsEn);
        const cost = isEn ? (bp.costEn || bp.costKo) : (bp.costKo || bp.costEn);

        const card = mkEl("article", {
          className: `gov-bp-card${selectedGovBpId === bp.id ? " is-selected" : ""}`,
          "data-bp-id": bp.id,
          tabindex: "0"
        });

        const head = mkEl("div", { className: "gov-bp-head" });
        head.appendChild(mkEl("span", { className: "gov-bp-mode cell-muted" }, mode));
        head.appendChild(mkStatusInline(bp.tone || "neutral", stateLabel));
        card.appendChild(head);

        const titleEl = mkEl("h4", { className: "gov-bp-title" });
        govHighlightInto(titleEl, title, q);
        card.appendChild(titleEl);

        const kvList = mkEl("div", { className: "gov-bp-kv-list" });
        const fmtCardScope = (rawScope) => {
          const s = String(rawScope || "").trim();
          if (!s) return isEn ? "Not measured" : "미측정";
          return s.replace(/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/gi, (uuid) =>
            (window.fdaiV1Humanize && typeof window.fdaiV1Humanize.shortSubscription === "function")
              ? window.fdaiV1Humanize.shortSubscription(uuid)
              : `${uuid.slice(0, 8)}…`
          );
        };
        const mkBpKv = (label, value, isCode, tipText) => {
          const row = mkEl("div", { className: "gov-bp-kv" });
          row.appendChild(mkEl("span", { className: "cell-muted" }, label));
          if (isCode) {
            const codeAttrs = { className: "gov-bp-inline-code" };
            if (tipText && tipText !== String(value)) {
              codeAttrs.title = tipText;
              codeAttrs["data-ut-tip"] = tipText;
            }
            row.appendChild(mkEl("code", codeAttrs, String(value)));
          } else {
            row.appendChild(mkEl("strong", null, String(value)));
          }
          return row;
        };
        kvList.appendChild(mkBpKv(isEn ? "Scope" : "적용 범위", fmtCardScope(bp.scope), true, bp.scope || ""));
        kvList.appendChild(mkBpKv(isEn ? "Isolation" : "격리 프로필", iso, false));
        kvList.appendChild(mkBpKv(isEn ? "Allowed Tools" : "허용 도구", tools, false));
        kvList.appendChild(mkBpKv(isEn ? "Est. Cost" : "추정 비용", cost, false));
        card.appendChild(kvList);

        const actions = mkEl("div", { className: "gov-bp-actions" });
        const detailBtn = mkEl("button", {
          type: "button",
          className: "cs-btn cs-btn-sm",
          "data-action-surface": "sidebar"
        }, isEn ? "Details & Isolation" : "상세 · 격리 정책 확인");
        detailBtn.addEventListener("click", (ev) => {
          ev.stopPropagation();
          openGovBlueprintDrawer(bp, detailBtn, { userGesture: true });
        });
        actions.appendChild(detailBtn);

        const editBtn = mkEl("button", {
          type: "button",
          className: "cs-btn cs-btn-sm",
          "data-action-surface": "navigate",
          "aria-label": isEn ? `Open ${title} draft in Workflow Builder` : `${title} 초안을 자동화 편집기에서 열기`
        }, isEn ? "Open Draft in Editor" : "편집기에서 초안 열기");
        editBtn.addEventListener("click", (ev) => {
          ev.stopPropagation();
          if (typeof window.__wfStudioLoadBlueprintDraft === "function") {
            window.__wfStudioLoadBlueprintDraft(bp);
          }
          if (typeof window.fdaiNavigatePanel === "function") {
            window.fdaiNavigatePanel("workflow-builder");
          } else {
            document.querySelector('[data-panel-tab="workflow-builder"]')?.click();
          }
        });
        actions.appendChild(editBtn);

        const copyJsonBtn = mkEl("button", {
          type: "button",
          className: "cs-btn cs-btn-sm",
          "data-action-surface": "copy",
          "aria-label": isEn ? `Copy ${title} specification JSON` : `${title} 명세 JSON 안전 복사`
        }, isEn ? "Copy JSON" : "JSON 복사");
        copyJsonBtn.addEventListener("click", (ev) => {
          ev.stopPropagation();
          govCopyJsonSafe({
            id: bp.id,
            title,
            state: bp.state,
            status_label: stateLabel,
            mode,
            scope: bp.scope,
            isolation_profile: iso,
            allowed_tools: bp.rawTools || tools,
            estimated_cost: cost,
            confidence: bp.confidence
          }, isEn ? "Blueprint Specification JSON" : "자동화 템플릿 명세 JSON", copyJsonBtn);
        });
        actions.appendChild(copyJsonBtn);

        card.appendChild(actions);

        card.addEventListener("click", (ev) => {
          if (ev.target instanceof Element && ev.target.closest("button, a")) return;
          openGovBlueprintDrawer(bp, card, { userGesture: true });
        });
        card.addEventListener("keydown", (ev) => {
          if (ev.key === "Enter" || ev.key === " ") {
            if (ev.target instanceof Element && ev.target.closest("button, a")) return;
            ev.preventDefault();
            openGovBlueprintDrawer(bp, card, { userGesture: true });
          }
        });

        frag.appendChild(card);
      });
      grid.appendChild(frag);
    }

    function hydrateLiveBlueprints(d) {
      const bps = Array.isArray(d?.blueprints)
        ? d.blueprints
        : (Array.isArray(d?.items) ? d.items : []);
      const mapped = bps.map((b, idx) => {
        const stRaw = String(b.state || "draft").toLowerCase();
        const isMat = stRaw === "accepted" || stRaw === "materialized" || Boolean(b.enabled);
        const stKo = stRaw === "accepted"
          ? "승인 완료"
          : (stRaw === "materialized" ? "승격 완료" : (stRaw === "draft" ? "초안" : hMode(b.state)));
        const stEn = stRaw === "accepted"
          ? "Approved"
          : (stRaw === "materialized" ? "Promoted" : (stRaw === "draft" ? "Draft" : String(b.state || "Draft")));
        const rawTools = Array.isArray(b.required_tools) && b.required_tools.length
          ? b.required_tools
          : ["read-only"];
        const toolsKo = rawTools.map((t) => govBpToolLabel(t, false)).join(", ");
        const toolsEn = rawTools.map((t) => govBpToolLabel(t, true)).join(", ");
        const hasCost = typeof b.estimated_cost_microusd === "number" && Number.isFinite(b.estimated_cost_microusd) && b.estimated_cost_microusd > 0;
        const costVal = hasCost ? (b.estimated_cost_microusd / 1_000_000) : null;
        const costFmt = costVal != null
          ? (typeof govFormatNumber === "function" && costVal >= 1 ? govFormatNumber(Number(costVal.toFixed(2))) : costVal.toFixed(4))
          : null;
        const costKo = costFmt != null
          ? `$${costFmt}/회`
          : "미측정 ($0 가정 안 함)";
        const costEn = costFmt != null
          ? `$${costFmt}/run`
          : "Not measured (never assumed $0)";
        const schedKo = govBpScheduleLabel(b.schedule_expression, b.schedule_class, false);
        const schedEn = govBpScheduleLabel(b.schedule_expression, b.schedule_class, true);
        const scopeBase = String(b.resource_scope || "").trim() || "전체 스코프";
        const confPart = b.confidence != null && String(b.confidence).trim() !== ""
          ? String(b.confidence)
          : "-";
        const maxSec = Number(b.isolation_profile?.max_session_seconds || 0);
        const maxCalls = Number(b.isolation_profile?.max_tool_calls || 0);
        const limits = {
          ko: [maxSec ? `최대 ${maxSec >= 60 ? `${Math.round(maxSec / 60)}분` : `${maxSec}초`}` : "", maxCalls ? `도구 호출 ${maxCalls}번` : ""].filter(Boolean).join(" · "),
          en: [maxSec ? `Up to ${maxSec >= 60 ? `${Math.round(maxSec / 60)} min` : `${maxSec} s`}` : "", maxCalls ? `${maxCalls} tool calls` : ""].filter(Boolean).join(" · ")
        };
        const rawTitle = String(b.intent || b.title || b.candidate_id || "자동화 템플릿").trim();
        return {
          id: String(b.candidate_id || b.id || `bp-${idx + 1}`),
          state: isMat ? "materialized" : "draft",
          tone: isMat ? "live" : "sre",
          stateLabelKo: `${stKo} · 신뢰도 ${confPart}`,
          stateLabelEn: `${stEn} · Confidence ${confPart}`,
          badgeKo: stKo,
          badgeEn: stRaw === "expired" ? "Expired" : stEn,
          rawState: stRaw,
          shadowOnly: b.shadow_only !== false,
          scopeRaw: String(b.resource_scope || "").trim(),
          titleKo: govBpTitle(rawTitle, false),
          titleEn: govBpTitle(rawTitle, true),
          descKo: govBpDescription(rawTitle, false),
          descEn: govBpDescription(rawTitle, true),
          limitKo: limits.ko,
          limitEn: limits.en,
          proposer: hActor(b.proposer || ""),
          profileId: String(b.isolation_profile?.profile_id || ""),
          scheduleRaw: String(b.schedule_expression || ""),
          scope: `${scopeBase} · ${schedKo}`,
          isoKo: b.shadow_only !== false ? "관찰 전용 (격리)" : "샌드박스 거버넌스 격리",
          isoEn: b.shadow_only !== false ? "Shadow-Only Isolation" : "Governed Sandbox Isolation",
          toolsKo,
          toolsEn,
          rawTools: rawTools.join(", "),
          costKo,
          costEn,
          modeKo: b.shadow_only !== false ? "관찰 전용 (Shadow)" : "승인 실행",
          modeEn: b.shadow_only !== false ? "Shadow" : "Approved Execution",
          confidence: confPart,
          scheduleKo: schedKo,
          scheduleEn: schedEn,
          updatedAtRaw: b.updated_at || b.evaluated_at || b.created_at || ""
        };
      });
      GOV_BLUEPRINTS.length = 0;
      mapped.forEach((item) => GOV_BLUEPRINTS.push(item));
      govBpSourceState = "measured";
      renderGovBlueprints();
    }

    function applyGovBlueprintsNeutralState(isNotMeasured) {
      GOV_BLUEPRINTS.length = 0;
      selectedGovBpId = "";
      govBpSourceState = isNotMeasured ? "not-measured" : "loading";
      renderGovBlueprints();
    }

    function restoreGovBlueprintsSample() {
      GOV_BLUEPRINTS.length = 0;
      deepClone(SAMPLE_GOV_BLUEPRINTS).forEach((item) => GOV_BLUEPRINTS.push(item));
      govBpSourceState = "sample";
      renderGovBlueprints();
    }

    function wireGovBlueprintsControls() {
      const searchEl = document.getElementById("govBpSearchInput");
      if (searchEl && !searchEl.dataset.govBpWired) {
        searchEl.dataset.govBpWired = "1";
        searchEl.addEventListener("input", govDebounce(() => {
          if (!applyingGovernanceUrlState && window.FdaiUrlState && activeGovernancePanelId() === "automation-blueprints") {
            const v = (searchEl.value || "").trim();
            window.FdaiUrlState.set({ q: v || null });
          }
          renderGovBlueprints();
        }, 220));
        searchEl.addEventListener("keydown", (ev) => {
          if (ev.key === "Escape" && searchEl.value) {
            ev.preventDefault();
            searchEl.value = "";
            if (!applyingGovernanceUrlState && window.FdaiUrlState && activeGovernancePanelId() === "automation-blueprints") {
              window.FdaiUrlState.set({ q: null });
            }
            renderGovBlueprints();
          }
        });
      }
      const stateSel = document.getElementById("govBpStateFilter");
      if (stateSel && !stateSel.dataset.govBpWired) {
        stateSel.dataset.govBpWired = "1";
        stateSel.addEventListener("change", () => {
          if (!applyingGovernanceUrlState && window.FdaiUrlState && activeGovernancePanelId() === "automation-blueprints") {
            const v = stateSel.value || "all";
            window.FdaiUrlState.set({ state: v === "all" ? null : v }, { push: true });
          }
          renderGovBlueprints();
        });
      }
      const jsonlBtn = document.getElementById("govBpExportJsonlBtn");
      if (jsonlBtn && !jsonlBtn.dataset.govBpJsonlWired) {
        jsonlBtn.dataset.govBpJsonlWired = "1";
        jsonlBtn.addEventListener("click", () => {
          const recs = GOV_BLUEPRINTS.map((bp) => ({
            id: bp.id,
            state: bp.state,
            title: govBpIsEn() ? (bp.titleEn || bp.titleKo) : (bp.titleKo || bp.titleEn),
            scope: bp.scope,
            isolation_profile: govBpIsEn() ? (bp.isoEn || bp.isoKo) : (bp.isoKo || bp.isoEn),
            allowed_tools: bp.rawTools || bp.toolsKo,
            estimated_cost: govBpIsEn() ? (bp.costEn || bp.costKo) : (bp.costKo || bp.costEn),
            mode: govBpIsEn() ? (bp.modeEn || bp.modeKo) : (bp.modeKo || bp.modeEn),
            source_mode: govBpSourceState
          }));
          govExportJsonlSafe(recs, "governance-automation-blueprints.jsonl", jsonlBtn);
        });
      }
      const bpChkBtn = document.getElementById("govBpChecklistBtn");
      if (bpChkBtn && !bpChkBtn.dataset.govBpChkWired) {
        bpChkBtn.dataset.govBpChkWired = "1";
        bpChkBtn.addEventListener("click", () => {
          const draftCnt = GOV_BLUEPRINTS.filter((x) => x.state === "draft").length;
          const target = GOV_BLUEPRINTS.find((x) => x.id === selectedGovBpId) || GOV_BLUEPRINTS.find((x) => x.state === "draft") || GOV_BLUEPRINTS[0] || null;
          const lbl = target
            ? `[자동화 템플릿 초안 검토] ${target.titleKo || target.id} (초안 ${govFormatNumber(draftCnt)}건)`
            : `[자동화 템플릿 초안 검토] 등록 카탈로그 상태 확인 (${govBpSourceState})`;
          govAddChecklistItem(lbl, { blueprint_id: target?.id || "", draft_count: draftCnt, source_mode: govBpSourceState }, bpChkBtn);
        });
      }
    }

    wireGovBlueprintsControls();
    if (!isGovernanceLiveMode()) {
      restoreGovBlueprintsSample();
    }
