// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    const GOV_BLUEPRINTS = [];
    let govBpSourceState = "loading"; // "loading" | "measured" | "not-measured"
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
      if (/^Verify daily inventory configuration baseline alignment/i.test(s)) return isEn ? "Daily configuration baseline check" : "일일 기준 설정 점검";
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

    let govBpWorkflows = [];
    const govBpTx = (ko, en) => window.FdaiParts.tx(ko, en);
    const govBpCount = (n) => govBpTx(`${Number(n).toLocaleString()}개`, Number(n).toLocaleString());
    /** The value in the reader's language. */
    const govBpPick = (bp, key) => (govBpIsEn() ? bp[`${key}En`] || bp[`${key}Ko`] : bp[`${key}Ko`] || bp[`${key}En`]) || "";
    const govBpScope = (bp) => bp.scopeRaw.replace(/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/gi, (id) => window.fdaiV1Humanize?.shortSubscription?.(id) || id);
    const govBpWorkflowName = (w) => (govBpIsEn() ? hWorkflowNameEn(w.name) : hWorkflowName(w.name));

    /** Runs `draw` once the shared parts are there. They load after this script. */
    function govBpWithParts(draw) {
      if (window.FdaiParts) draw();
      else document.addEventListener("DOMContentLoaded", draw, { once: true });
    }

    function openGovBlueprintInEditor(bp) {
      window.FdaiParts.drawer.closeThen(() => {
        window.__wfStudioLoadBlueprintDraft?.(bp);
        if (typeof window.fdaiNavigatePanel === "function") window.fdaiNavigatePanel("workflow-builder");
        else document.querySelector('[data-panel-tab="workflow-builder"]')?.click();
      });
    }

    function openGovBlueprintDrawer(bp, trigger) {
      selectedGovBpId = bp.id;
      const title = govBpPick(bp, "title");
      const approved = bp.state === "materialized";
      return window.FdaiParts.drawer.open({
        id: bp.id,
        title,
        badge: { text: govBpPick(bp, "badge"), tone: approved ? "live" : "neutral" },
        summary: [govBpPick(bp, "desc"), govBlueprintSummary({ state: bp.rawState || bp.state, shadowOnly: bp.shadowOnly !== false }, govBpIsEn())].filter(Boolean).join(" "),
        facts: [
          [govBpTx("실행 주기", "Schedule"), govBpPick(bp, "schedule")],
          [govBpTx("적용 범위", "Applies to"), govBpScope(bp) || null, govBpTx("범위를 정하지 않았습니다", "No scope is set")],
          [govBpTx("사용하는 도구", "Tools"), govBpPick(bp, "tools")],
          [govBpTx("실행 한도", "Limits"), govBpPick(bp, "limit") || null, govBpTx("정한 한도가 없습니다", "No limit is set")],
          [govBpTx("예상 비용", "Estimated cost"), bp.hasCost ? govBpPick(bp, "cost") : null, govBpTx("아직 계산하지 않았습니다", "Not calculated yet")],
          [govBpTx("제안 신뢰도", "Confidence"), bp.confidence === "-" ? null : bp.confidence, govBpTx("기록이 없습니다", "No record")],
          [govBpTx("제안한 에이전트", "Proposed by"), bp.proposer],
          [govBpTx("마지막 갱신", "Last updated"), bp.updatedAtRaw ? hTimestamp(bp.updatedAtRaw) : null, govBpTx("기록이 없습니다", "No record")],
        ],
        next: {
          text: bp.rawState === "expired" ? govBpTx("다시 쓰려면 편집기에서 새 초안으로 만드세요.", "To use it again, make a new draft in the editor.")
            : approved ? govBpTx("실행 현황에서 결과를 확인하세요.", "Check its results among the automation runs.")
              : govBpTx("편집기에서 단계를 확인한 뒤 적용 심사를 요청하세요.", "Check the steps in the editor, then ask for the review."),
          links: [
            { label: govBpTx("편집기에서 초안 열기", "Open the draft in the editor"), onClick: () => openGovBlueprintInEditor(bp) },
            { label: govBpTx("자동화 적용 심사 보기", "Open the automation review"), href: "/governance/promotion-gates" },
            { label: govBpTx("자동화 실행 현황 보기", "Open the automation runs"), href: "/operations/workflow-apps" },
            { label: govBpTx("JSON 복사", "Copy JSON"), onClick: (ev) => govCopyJsonSafe(govBpExport(bp), govBpTx("자동화 템플릿 명세 JSON", "Automation template JSON"), ev?.currentTarget || null) },
          ],
        },
        refs: [[govBpTx("제안 ID", "Proposal ID"), bp.id], [govBpTx("주기 표현식", "Schedule expression"), bp.scheduleRaw], [govBpTx("도구 ID", "Tool IDs"), bp.rawTools], [govBpTx("격리 프로필", "Isolation profile"), bp.profileId]],
        context: { entity_kind: "workflow" },
      }, trigger);
    }

    /** One proposal as data, for the copy and the export. */
    const govBpExport = (bp) => ({
      id: bp.id, state: bp.rawState, title: govBpPick(bp, "title"), scope: bp.scopeRaw, schedule: bp.scheduleRaw, allowed_tools: bp.rawTools,
      isolation_profile: bp.profileId, observe_only: bp.shadowOnly, estimated_cost: bp.hasCost ? govBpPick(bp, "cost") : null, confidence: bp.confidence === "-" ? null : bp.confidence,
    });

    function clearGovBlueprintFilters() {
      document.getElementById("govBpSearchInput").value = "";
      document.getElementById("govBpStateFilter").value = "all";
      if (activeGovernancePanelId() === "automation-blueprints") window.FdaiUrlState?.set({ q: null, state: null });
      renderGovBlueprints();
    }

    function renderGovBlueprints() {
      govBpWithParts(() => {
        const grid = document.getElementById("govBpCardGrid");
        if (!grid) return;
        const parts = window.FdaiParts;
        const q = (document.getElementById("govBpSearchInput")?.value || "").trim().toLowerCase();
        const state = document.getElementById("govBpStateFilter")?.value || "all";
        const meta = document.getElementById("govBpCountMeta");
        const builtIn = document.getElementById("govBpBuiltIn");
        const builtInCount = document.getElementById("govBpBuiltInCount");
        if (govBpSourceState !== "measured") {
          const waiting = govBpSourceState === "loading";
          const put = (host) => host.replaceChildren(waiting ? parts.loading(4) : parts.state("unavailable", { text: govBpTx("자동화 템플릿을 불러오지 못했습니다.", "The automation templates could not be read."), onRetry: () => probeGovernanceApi("automation-blueprints", true) }));
          put(grid);
          put(builtIn);
          meta.textContent = "";
          builtInCount.textContent = "";
          return;
        }
        const rows = GOV_BLUEPRINTS.filter((bp) => (state === "all" || bp.state === state)
          && (!q || [bp.id, bp.titleKo, bp.titleEn, bp.scopeRaw, bp.toolsKo, bp.toolsEn, bp.rawTools].join(" ").toLowerCase().includes(q)));
        meta.textContent = rows.length === GOV_BLUEPRINTS.length ? govBpCount(rows.length) : govBpTx(`${GOV_BLUEPRINTS.length}개 중 ${rows.length}개`, `${rows.length} of ${GOV_BLUEPRINTS.length}`);
        if (rows.length) {
          grid.replaceChildren(parts.list(rows.map((bp) => ({
            badge: { text: govBpPick(bp, "badge"), tone: bp.state === "materialized" ? "live" : "neutral" },
            title: govBpPick(bp, "title"),
            sub: [govBpPick(bp, "schedule"), govBpScope(bp)].filter(Boolean).join(" · "),
            onOpen: (el) => openGovBlueprintDrawer(bp, el instanceof Element ? el : null),
          }))));
        } else if (GOV_BLUEPRINTS.length) {
          grid.replaceChildren(parts.state("empty", { title: govBpTx("조건에 맞는 자동화가 없습니다", "No automation matches") }), parts.button({ label: govBpTx("필터 초기화", "Clear the filters"), onClick: clearGovBlueprintFilters }));
        } else {
          grid.replaceChildren(parts.state("empty", { title: govBpTx("제안된 자동화가 없습니다", "Nothing is proposed yet"), text: govBpTx("같은 운영 작업이 반복되면 FDAI가 자동화를 제안합니다.", "FDAI proposes an automation when the same work repeats.") }));
        }
        const flows = govBpWorkflows.filter((w) => !q || `${w.name} ${govBpWorkflowName(w)}`.toLowerCase().includes(q));
        builtInCount.textContent = govBpCount(flows.length);
        builtIn.replaceChildren(parts.list(flows.map((w) => ({
          title: govBpWorkflowName(w),
          sub: w.lifecycle === "shadow" ? govBpTx("결과만 관찰함", "Observes only") : hMode(w.lifecycle),
          href: `/governance/workflow-builder?item=${encodeURIComponent(`wf:${w.name}`)}`,
        })), { empty: { title: q ? govBpTx("조건에 맞는 자동화가 없습니다", "No automation matches") : govBpTx("기본 제공 자동화가 없습니다", "There is no built-in automation") } }));
      });
    }

    function hydrateLiveBlueprints(d) {
      const bps = Array.isArray(d?.blueprints)
        ? d.blueprints
        : (Array.isArray(d?.items) ? d.items : []);
      const mapped = bps.map((b, idx) => {
        const stRaw = String(b.state || "draft").toLowerCase();
        const isMat = stRaw === "accepted" || stRaw === "materialized" || Boolean(b.enabled);
        const stKo = stRaw === "accepted"
          ? "승인됨"
          : (stRaw === "materialized" ? "적용됨" : (stRaw === "draft" ? "승인 전" : stRaw === "expired" ? "기한 지남" : hMode(b.state)));
        const stEn = stRaw === "accepted"
          ? "Approved"
          : (stRaw === "materialized" ? "In use" : (stRaw === "draft" ? "Not approved" : String(b.state || "Draft")));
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
          toolsKo,
          toolsEn,
          rawTools: rawTools.join(", "),
          hasCost,
          costKo,
          costEn,
          confidence: confPart,
          scheduleKo: schedKo,
          scheduleEn: schedEn,
          updatedAtRaw: b.updated_at || b.evaluated_at || b.created_at || ""
        };
      });
      GOV_BLUEPRINTS.length = 0;
      mapped.forEach((item) => GOV_BLUEPRINTS.push(item));
      govBpWorkflows = Array.isArray(d?.workflows) ? d.workflows : [];
      govBpSourceState = "measured";
      renderGovBlueprints();
      govBpWithParts(() => window.FdaiParts.drawer.syncLink());
    }

    function applyGovBlueprintsNeutralState(isNotMeasured) {
      GOV_BLUEPRINTS.length = 0;
      selectedGovBpId = "";
      govBpSourceState = isNotMeasured ? "not-measured" : "loading";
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
          const recs = GOV_BLUEPRINTS.map(govBpExport);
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
    govBpWithParts(() => {
      window.addEventListener("fdai:i18n-ready", renderGovBlueprints);
      window.FdaiParts.drawer.onLink("automation-blueprints", (raw) => {
        const hit = GOV_BLUEPRINTS.find((bp) => bp.id.toLowerCase() === String(raw).toLowerCase());
        return hit ? openGovBlueprintDrawer(hit) : false;
      });
    });
