      function syncDrawerAskChatPrompt(triggerEl, panelId, itemId, detailSummary) {
        const askBtn = document.getElementById("fdaiDrawerAskChat");
        if (!askBtn) return;
        const panelEl = triggerEl ? triggerEl.closest(".panel-view[data-panel-id]") : null;
        const panelTitle = panelEl?.getAttribute("data-panel-title") || panelId || "전체 현황";
        const title = (triggerEl?.getAttribute("data-drawer-title") || document.getElementById("fdaiDrawerTitle")?.textContent || "선택 항목").trim();
        const meta = (triggerEl?.getAttribute("data-drawer-meta") || document.getElementById("fdaiDrawerMeta")?.textContent || "").trim();
        const scopeLabel = resState.sub && resState.sub !== "all"
          ? `구독 ${ovHumanize.shortSub(resState.sub)}`
          : "전체 구독";
        const modeLabel = isLiveModeActive() ? "실시간 기록" : "모의 표본";
        const rawFacts = (triggerEl?.getAttribute("data-drawer-facts") || "").trim();
        const factSnippet = detailSummary
          ? detailSummary.trim()
          : rawFacts
              .split(";")
              .map((pair) => pair.trim())
              .filter(Boolean)
              .slice(0, 4)
              .map((pair) => pair.replace("|", ": "))
              .join(" · ");
        const hint = factSnippet ? ` [핵심 근거: ${factSnippet}]` : "";
        const idTag = itemId ? ` (ID: ${itemId})` : "";
        askBtn.dataset.askPrompt = `[전체 현황 · ${panelTitle} · ${scopeLabel} · ${modeLabel}] '${title}'${idTag}${meta ? ` (${meta})` : ""}${hint} 항목의 실측 원장 근거, 영향 범위, 우선 점검할 다음 조치를 요약해 줘.`;
      }

      async function enhanceDashboardDrawer(triggerEl) {
        if (!triggerEl) return;
        lastDrawerTriggerEl = triggerEl;
        const resetSummaryEl = document.getElementById("fdaiDrawerBody");
        if (resetSummaryEl) resetSummaryEl.hidden = false;
        const headNote = document.querySelector("#fdaiDrawerPanel .ov-drawer-boundary-note");
        if (headNote) headNote.textContent = "실측 상세";
        const isDash = Boolean(triggerEl.closest('.panel-view[data-panel-id="dashboard"]'));
        const isCtrlGuard = Boolean(triggerEl.closest('.panel-view[data-panel-id="control-assurance"]') && triggerEl.hasAttribute("data-guard-code"));
        const panelEl = triggerEl.closest(".panel-view[data-panel-id]");
        const panelId = panelEl ? panelEl.getAttribute("data-panel-id") : "";
        if (!panelId) return;
        const bd = document.getElementById("fdaiDrawerBackdrop");
        if (!bd || bd.hidden) return;

        const reqId = ++drawerRichReqSeq;
        if (drawerRichAbort) drawerRichAbort.abort();
        drawerRichAbort = typeof AbortController === "function" ? new AbortController() : null;
        const signal = drawerRichAbort ? drawerRichAbort.signal : undefined;

        const itemId = (triggerEl.getAttribute("data-drawer-item-id") || "").trim();
        syncDrawerAskChatPrompt(triggerEl, panelId, itemId, "");
        if (itemId && (panelId === "dashboard" || panelId === "resources")
          && window.FdaiUrlState && typeof window.FdaiUrlState.set === "function") {
          window.FdaiUrlState.set({ item: itemId }, { push: false });
        }
        const isLive = isLiveModeActive();
        const rich = createEl("div", "ov-dr-rich");

        /* Practical TO-BE drawers for the 6 non-dashboard overview panels (zero filler/tech-dump/duplication) */
        const humanizeDrawerText = (raw) => {
          const s = String(raw == null ? "" : raw);
          if (!s) return "";
          return s
            .replace(/inventory\.resource_changed/gi, "리소스 변경 감지")
            .replace(/\bresource_changed\b/gi, "리소스 변경 감지")
            .replace(/\bpolicy_evaluated\b/gi, "정책 평가")
            .replace(/\bconfig_drift\b/gi, "구성 변경 감지")
            .replace(/\bstate_transition\b/gi, "상태 전이")
            .replace(/\bcontrol_plane\b/gi, "제어 플레인")
            .replace(/\bt1\.embedding\b/gi, "임베딩 분류")
            .replace(/\bt2\.reasoner\.primary\b/gi, "심층 추론")
            .replace(/\b(?:compute|network|authorization|observability|workflow)\.[a-z0-9._-]+\b/gi, (m) => ovHumanize.resourceType(m));
        };
        if (!isDash && !isCtrlGuard) {
          const rawHref = (triggerEl.getAttribute("data-drawer-href") || "").trim();
          const journeyActs = [];

          if (panelId === "resources" && itemId) {
            const pool = typeof activeResourceList === "function" ? activeResourceList() : [];
            const res = pool.find((r) => r && String(r.id || "") === itemId);
            if (res) {
              const axes = res.axes || {};
              const sRes = drSection("6축 핵심 상태 요약", res.statusLabel || "관측");
              const resRows = [
                ["리소스 그룹", res.rg || res.resource_group || "미지정"],
                ["운영 · 프로비저닝", `${axes.operation || "-"} · ${axes.provisioning || "-"}`],
                ["서빙 · 가용성", `${axes.serving || "-"} · ${axes.availability || "-"}`],
                ["관측 신선도", humanizeResourceAxis("observation", res)],
              ];
              if (res.lineage) resRows.push(["연결 워크로드", res.lineage]);
              const tagTxt = typeof resourceTagsText === "function" ? resourceTagsText(res) : "";
              if (tagTxt && tagTxt !== "-") resRows.push(["주요 태그", tagTxt]);
              sRes.appendChild(drStatGrid(resRows));
              rich.appendChild(sRes);
            }
            journeyActs.push({ label: "온톨로지 관계도에서 의존성 확인", href: ovBuildItemUrl("ontology", itemId) });
            journeyActs.push({ label: "감사 기록에서 리소스 이력 조회", href: ovBuildItemUrl("audit", itemId) });
          } else if (panelId === "operating-outcomes") {
            const od = liveOutData || {};
            const rules = Array.isArray(od.rule_outcomes) ? od.rule_outcomes : [];
            if (itemId.startsWith("outcome-kpi:")) {
              const auto = od.autonomy || {};
              const totals = ovRuleTotals(lastOutcomeRows);
              if (itemId.startsWith("outcome-kpi:detected:")) {
                const byDom = { sre: 0, sec: 0, cfg: 0, cost: 0 };
                rules.forEach((r) => { byDom[r.domain] = (byDom[r.domain] || 0) + ovEffectiveDetected(r); });
                const sDom = drSection("영역별 규칙 평가 분포", `${rules.length}개 실측 규칙`);
                sDom.appendChild(drStatGrid([
                  ["SRE 안정성", `${fmtNum(byDom.sre)}건`],
                  ["보안 점검", `${fmtNum(byDom.sec)}건`],
                  ["설정 · 변경", `${fmtNum(byDom.cfg)}건`],
                  ["비용 거버넌스", `${fmtNum(byDom.cost)}건`],
                ]));
                rich.appendChild(sDom);
              } else if (itemId.startsWith("outcome-kpi:alerts:")) {
                const sAl = drSection("확인·승인 필요 현황", `정상·억제율 ${totals.passPct !== null ? `${totals.passPct.toFixed(1)}%` : "미측정"}`);
                sAl.appendChild(drStatGrid([
                  ["규칙 위반", `${fmtNum(totals.violated)}건 / 점검 ${fmtNum(totals.checked)}건`],
                  ["담당자 승인 요청", `${fmtNum(od.hil_requested)}건 (만료 ${fmtNum(od.hil_timeout)}건)`],
                  ["위험 관문 평가", `${fmtNum(od.risk_gate_evaluations)}건`],
                  ["100건당 사람 개입", typeof auto.human_touchpoints_per_100 === "number" ? `${auto.human_touchpoints_per_100.toFixed(1)}건` : "미측정"],
                ]));
                rich.appendChild(sAl);
              } else {
                const den = Math.max(1, totals.checked);
                const sPr = drSection("규칙 점검 판정 분포", totals.checked ? `총 ${fmtNum(totals.checked)}건` : "미측정");
                sPr.appendChild(drBar([
                  { pct: (totals.compliant / den) * 100, color: "var(--sig-live)", label: `준수 ${fmtNum(totals.compliant)}건` },
                  { pct: (totals.violated / den) * 100, color: "var(--sig-sre)", label: `확인·승인 필요 ${fmtNum(totals.violated)}건` },
                  { pct: (totals.abstained / den) * 100, color: "var(--sig-auto)", label: `판정 보류 ${fmtNum(totals.abstained)}건` },
                ]));
                rich.appendChild(sPr);
              }
              const topViol = lastOutcomeRows.filter((r) => Number(r.violated || 0) > 0).slice(0, 3);
              if (topViol.length) {
                const sTopR = drSection("위반 · 승인 요청 상위 규칙", `${topViol.length}건`);
                const rList = createEl("div", "ov-dr-list");
                topViol.forEach((r) => {
                  const ruleTitle = r.name && !/^[a-z0-9_.:/-]+$/i.test(String(r.name).trim())
                    ? humanizeDrawerText(r.name)
                    : ovHumanize.ruleId(String(r.name || r.id || "").replace(/^rule:/i, ""));
                  rList.appendChild(drItemLink({
                    icon: r.domain === "sec" ? "/azure-icons/key-vault.svg" : "/azure-icons/monitor.svg",
                    title: ruleTitle || humanizeDrawerText(r.id),
                    sub: `평가 ${fmtNum(r.evaluated)}건 · 준수 ${fmtNum(r.compliant)}건 · 보류 ${fmtNum(r.abstained)}건`,
                    badge: `위반 ${fmtNum(r.violated)}건`,
                    tone: r.domain === "sec" ? "sec" : "sre",
                    href: r.href || ovBuildItemUrl("rules", r.id || ""),
                  }));
                });
                sTopR.appendChild(rList);
                rich.appendChild(sTopR);
              }
              journeyActs.push({ label: "승인 대기열 검토", href: "/operations/hil-queue" });
              journeyActs.push({ label: "운영 규칙 권한 조정", href: "/governance/rules" });
            } else {
              const rawRuleId = itemId.replace(/^(?:top-rule|rule):/, "");
              const matchedRule = rules.find((r) => String(r.id || r.name || "") === rawRuleId);
              if (matchedRule) {
                const evN = Math.max(1, Number(matchedRule.evaluated || 0));
                const sRule = drSection("규칙 평가 결과 상세", `준수율 ${((Number(matchedRule.compliant || 0) / evN) * 100).toFixed(1)}%`);
                sRule.appendChild(drBar([
                  { pct: (Number(matchedRule.compliant || 0) / evN) * 100, color: "var(--sig-live)", label: `준수 ${fmtNum(matchedRule.compliant)}` },
                  { pct: (Number(matchedRule.violated || 0) / evN) * 100, color: "var(--sig-sre)", label: `위반·승인 ${fmtNum(matchedRule.violated)}` },
                  { pct: (Number(matchedRule.abstained || 0) / evN) * 100, color: "var(--sig-auto)", label: `보류 ${fmtNum(matchedRule.abstained)}` },
                ]));
                sRule.appendChild(drStatGrid([
                  ["대상 유형", ovHumanize.resourceType(matchedRule.resource || matchedRule.name || "-")],
                  ["평가 건수", `${fmtNum(matchedRule.evaluated)}건`],
                  ["위반 · 승인 요청", `${fmtNum(matchedRule.violated)}건`],
                  ["준수 · 보류", `준수 ${fmtNum(matchedRule.compliant)}건 · 보류 ${fmtNum(matchedRule.abstained)}건`],
                ]));
                rich.appendChild(sRule);
              }
              journeyActs.push({ label: "감사 기록에서 규칙 실행 이력 확인", href: ovBuildItemUrl("audit", "", { q: rawRuleId.replace(/^rule:/, "") }) });
              journeyActs.push({ label: "승인 대기열 확인", href: "/operations/hil-queue" });
            }
          } else if (panelId === "control-assurance") {
            const cd = liveCtrlData || {};
            const cSig = cd.intervention_signals || {};
            const cCat = cd.catalog_counts || {};
            const cPath = cd.control_path || {};
            const sUn = drSection("귀속 · 통제 대조 결과", "실측");
            sUn.appendChild(drStatGrid([
              ["미귀속 상태 변경", `${fmtNum(cSig.unattributed_count)}건`],
              ["기준선 규칙 위반", typeof cSig.baseline_violated === "number" ? `${fmtNum(cSig.baseline_violated)}건` : "미측정"],
              ["승인 대기 요청", `${fmtNum(cSig.hil_pending)}건`],
              ["활성 규칙 · 통제", `규칙 ${fmtNum(cCat.rules)}개 · 통제 ${fmtNum(cCat.framework_controls)}개`],
            ]));
            rich.appendChild(sUn);
            if (typeof cPath.total === "number" && cPath.total > 0) {
              const sCp = drSection("제어 판단 경로 분포", `총 ${fmtNum(cPath.total)}건`);
              sCp.appendChild(drBar([
                { pct: Number(cPath.auto_pct || 0), color: "var(--sig-live)", label: `자동 준수 ${fmtNum(cPath.auto)}건` },
                { pct: Number(cPath.approval_pct || 0), color: "var(--sig-human)", label: `승인 요청 ${fmtNum(cPath.approval)}건` },
                { pct: Number(cPath.deferred_pct || 0), color: "var(--sig-auto)", label: `보류 ${fmtNum(cPath.deferred)}건` },
              ]));
              rich.appendChild(sCp);
            }
            journeyActs.push({ label: "온톨로지 태그 · 귀속 점검", href: "/governance/ontology" });
            journeyActs.push({ label: "승인 대기열 검토", href: "/operations/hil-queue" });
          } else if (panelId === "verticals") {
            const vd = liveVertData || {};
            const vKey = itemId.replace(/^vertical:/, "");
            const vObj = (vd.verticals && vd.verticals[vKey]) || null;
            if (vObj) {
              const sV = drSection("영역 핵심 운영 지표", "최근 30일");
              const vRows = [
                ["관측 이벤트", `${fmtNum(vObj.observed_events)}건`],
                ["규칙 준수 · 자동", `${fmtNum(vObj.compliant_or_auto)}건 (${fmtPct(vObj.auto_rate_pct)})`],
                ["위반 규칙", `${fmtNum(vObj.violated_rules)}건`],
              ];
              if (vKey === "resilience") {
                vRows.push(["진행 장애", `${fmtNum(vObj.open_risks)}건 (누적 ${fmtNum(vObj.incidents_total)}건)`]);
              } else if (vKey === "change-safety") {
                vRows.push(["안전 정책 위반", `${fmtNum(vObj.policy_escapes)}건`]);
              } else if (vKey === "cost-governance") {
                vRows.push(["수집기 상태", vObj.collector_status_label_ko || vObj.collector_status || "미측정"]);
                if (typeof vObj.t0_savings_pct === "number") vRows.push(["AI 호출 없이 처리", `${vObj.t0_savings_pct.toFixed(1)}%`]);
              }
              sV.appendChild(drStatGrid(vRows));
              rich.appendChild(sV);
            } else {
              const sUnattr = drSection("영역 귀속 현황", fmtPct(vd.attribution_rate_pct));
              sUnattr.appendChild(drStatGrid([
                ["귀속 완료 이벤트", `${fmtNum(vd.attributed_events)}건`],
                ["미귀속 이벤트", `${fmtNum(vd.unattributed_events)}건`],
                ["전체 감사 이벤트", `${fmtNum(vd.event_count)}건`],
              ]));
              rich.appendChild(sUnattr);
            }
            const sItems = drSection(
              vKey === "resilience"
                ? "우선 점검 · 진행 장애 및 실패 리소스"
                : vKey === "change-safety"
                  ? "우선 점검 · 기준선 규칙 위반 (Top 4)"
                  : vKey === "cost-governance"
                    ? "우선 점검 · 비용 수집"
                    : "확인할 내용",
              "실측"
            );
            const vList = createEl("div", "ov-dr-list");
            if (vKey === "unattributed") {
              vList.appendChild(createEl("div", "ov-dr-loading", Number(vd.unattributed_events || 0) > 0
                ? `어느 영역에도 속하지 않은 이벤트가 ${fmtNum(vd.unattributed_events)}건 있습니다. 감사 기록에서 출처를 확인하세요.`
                : "모든 이벤트가 담당 영역에 연결되어 있습니다."));
            } else {
              vList.appendChild(drLoading("영역별 실제 점검 대상 항목을 불러오는 중"));
            }
            sItems.appendChild(vList);
            rich.appendChild(sItems);

            if (vKey === "resilience") {
              journeyActs.push({ label: "실패 리소스 바로 점검", href: "/overview/resources?status=failed" });
              journeyActs.push({ label: "승인 대기열 확인", href: "/operations/hil-queue" });
            } else if (vKey === "change-safety") {
              journeyActs.push({ label: "기준선 규칙 위반 전체 보기", href: "/governance/rules" });
              journeyActs.push({ label: "코드 보안 이슈 확인", href: "/operations/code-security" });
            } else if (vKey === "cost-governance") {
              journeyActs.push({ label: "비용 수집기 연동 설정", href: "/settings/integrations" });
              journeyActs.push({ label: "AI 모델 비용 상세 보기", href: "/overview/llm-cost" });
            } else {
              journeyActs.push({ label: "감사 기록에서 귀속 이력 확인", href: "/evidence/audit" });
            }

            const dedupVertActs = [];
            const seenVert = new Set();
            if (rawHref) seenVert.add(rawHref);
            journeyActs.forEach((a) => {
              if (a && a.href && !seenVert.has(a.href)) {
                seenVert.add(a.href);
                dedupVertActs.push(a);
              }
            });
            if (dedupVertActs.length) rich.appendChild(drActionsSection(dedupVertActs.slice(0, 2)));
            mountRichDrawerSlot(rich, false);

            if (vKey !== "unattributed") {
              const dashSnap = liveDashData || await fetchDrawerLazyJson("/api/v1/overview/dashboard", signal);
              if (reqId !== drawerRichReqSeq) return;
              const frag = document.createDocumentFragment();
              if (vKey === "resilience" && dashSnap) {
                const openIncs = (Array.isArray(dashSnap.recent_observations) ? dashSnap.recent_observations : [])
                  .filter((o) => o && o.deep_link_panel === "incidents" && !["resolved", "closed"].includes(String(o.raw_status || "").toLowerCase()));
                openIncs.slice(0, 2).forEach((o) => {
                  frag.appendChild(drIncidentItem(o));
                });
                const failedS = Array.isArray(dashSnap.failed_resource_samples) ? dashSnap.failed_resource_samples : [];
                failedS.slice(0, 3).forEach((fr) => {
                  frag.appendChild(drItemLink({
                    icon: window.fdaiResolveAzureIcon(fr.resource_type, fr.name),
                    title: `${fr.name || fr.id}${fr.resource_group ? ` (${fr.resource_group})` : ""}`,
                    sub: `${ovHumanize.resourceType(fr.resource_type || "")} · 프로비저닝 실패`,
                    badge: "실패",
                    tone: "sre",
                    href: ovBuildItemUrl("resources", fr.id || "", { status: "failed" }),
                  }));
                });
              } else if (vKey === "change-safety" && dashSnap) {
                const topB = dashSnap.top_baseline_findings && Array.isArray(dashSnap.top_baseline_findings.items)
                  ? dashSnap.top_baseline_findings.items
                  : [];
                topB.slice(0, 4).forEach((bf) => {
                  const sevRaw = String(bf.severity || "low").toLowerCase();
                  const refs = Array.isArray(bf.sample_resources) && bf.sample_resources.length
                    ? `대상: ${bf.sample_resources.slice(0, 3).join(", ")}`
                    : (bf.summary || "");
                  frag.appendChild(drItemLink({
                    icon: "/azure-icons/key-vault.svg",
                    title: ovHumanize.ruleId(bf.rule_id || "") || bf.rule_id || "규칙 위반",
                    sub: refs,
                    badge: `${ovHumanize.severity(sevRaw)} · ${fmtNum(bf.count)}건`,
                    tone: sevRaw === "critical" || sevRaw === "high" ? "sec" : "sre",
                    href: ovBuildItemUrl("rules", bf.rule_id || ""),
                  }));
                });
              } else if (vKey === "cost-governance") {
                const cgSnap = liveCostData || await fetchDrawerLazyJson("/api/v1/overview/cost-governance", signal);
                if (reqId !== drawerRichReqSeq) return;
                const invGrps = cgSnap && Array.isArray(cgSnap.inventory_groups) ? cgSnap.inventory_groups : [];
                const collecting = !!(cgSnap && cgSnap.collector_available);
                if (!collecting) {
                  frag.appendChild(drItemLink({
                    icon: "/azure-icons/monitor.svg",
                    title: "비용 수집기 연결",
                    sub: "연결하기 전에는 청구 금액과 절감액을 측정하지 않습니다.",
                    badge: "꺼짐",
                    tone: "human",
                    href: "/settings/integrations",
                  }));
                }
                (collecting ? invGrps.slice(0, 3) : []).forEach((g) => {
                  frag.appendChild(drItemLink({
                    icon: "/azure-icons/resource-groups.svg",
                    title: g.group || "전역 스코프",
                    sub: "비용 수집 중",
                    badge: `${fmtNum(g.resource_count)}개`,
                    tone: "live",
                    href: ovBuildItemUrl("resources", "", { rg: g.group || "" }),
                  }));
                });
              }
              if (frag.childNodes.length) {
                vList.replaceChildren(frag);
              } else {
                vList.replaceChildren(createEl("div", "ov-dr-loading", "현재 이 영역에서 즉시 조치가 필요한 항목이 없습니다."));
              }
            }
            return;
          } else if (panelId === "cost-governance") {
            const cgd = liveCostData || {};
            const cgSum = cgd.summary || {};
            const llmRef = cgd.llm_cross_reference || {};
            const invGrps = Array.isArray(cgd.inventory_groups) ? cgd.inventory_groups : [];
            if (itemId.startsWith("cost-scope:")) {
              const grpName = itemId.slice("cost-scope:".length);
              const hit = invGrps.find((g) => g && g.group === grpName);
              const sGrp = drSection("리소스 그룹 비용 관측 상태", cgd.collector_available ? "수집 활성" : "수집기 비활성");
              sGrp.appendChild(drStatGrid([
                ["관측 리소스 수", hit ? `${fmtNum(hit.resource_count)}개` : "실측 확인"],
                ["청구 금액 (FOCUS)", cgd.collector_available ? "매핑 중" : "미수집"],
                ["AI 모델 교차 비용", `${fmtUsd(llmRef.cost_usd)} (${fmtNum(llmRef.invocations)}회)`],
              ]));
              rich.appendChild(sGrp);
              journeyActs.push({ label: "비용 수집기 연동 설정", href: "/settings/integrations" });
            } else {
              const sRun = drSection("비용 분석 실행 요약", cgd.collector_available ? "수집 활성" : "수집기 비활성");
              sRun.appendChild(drStatGrid([
                ["관측 · 권고 건수", `관측 ${fmtNum(cgSum.observation_count)}건 · 권고 ${fmtNum(cgSum.recommendation_count)}건`],
                ["완료 / 비활성 실행", `완료 ${fmtNum(cgSum.completed_runs)}회 · 비활성 ${fmtNum(cgSum.disabled_runs)}회`],
                ["AI 모델 누적 비용", `${fmtUsd(llmRef.cost_usd)} (${fmtNum(llmRef.total_tokens)} 토큰)`],
              ]));
              rich.appendChild(sRun);
              if (invGrps.length) {
                const sInv = drSection("관측 리소스 상위 그룹", `상위 ${Math.min(3, invGrps.length)}개`);
                const iList = createEl("div", "ov-dr-list");
                invGrps.slice(0, 3).forEach((g) => {
                  iList.appendChild(drItemLink({
                    icon: "/azure-icons/resource-groups.svg",
                    title: g.group || "전역 스코프",
                    sub: "",
                    badge: `${fmtNum(g.resource_count)}개`,
                    tone: "live",
                    href: ovBuildItemUrl("resources", "", { rg: g.group || "" }),
                  }));
                });
                sInv.appendChild(iList);
                rich.appendChild(sInv);
              }
              journeyActs.push({ label: "AI 모델 비용 상세 보기", href: "/overview/llm-cost" });
            }
          } else if (panelId === "llm-cost") {
            const ld = liveLlmData || {};
            const models = Array.isArray(ld.models) ? ld.models : [];
            const buckets = Array.isArray(ld.buckets) ? ld.buckets : [];
            const cacheHit = typeof ld.prompt_cache_hit_rate === "number" ? `${ld.prompt_cache_hit_rate.toFixed(1)}%` : "미측정";
            const t0Pct = typeof ld.t0_share_pct === "number" ? ld.t0_share_pct : 0;
            const t1Pct = typeof ld.t1_share_pct === "number" ? ld.t1_share_pct : 0;
            const t2Pct = typeof ld.t2_share_pct === "number" ? ld.t2_share_pct : 0;

            const sTier = drSection("T0 · T1 · T2 호출 비중 및 캐시 효율", `총 ${fmtNum(ld.total_invocations)}회`);
            sTier.appendChild(drBar([
              { pct: t0Pct, color: "var(--sig-live)", label: `T0 무토큰 ${t0Pct.toFixed(1)}%` },
              { pct: t1Pct, color: "var(--sig-auto)", label: `T1 경량 ${t1Pct.toFixed(1)}%` },
              { pct: t2Pct, color: "var(--sig-human)", label: `T2 심층 ${t2Pct.toFixed(1)}%` },
            ]));
            const modelKey = itemId === "llm:T0:deterministic-rules" ? "" : itemId.split(":").slice(2).join(":");
            const curMod = modelKey ? models.find((x) => x && x.model_key === modelKey) : null;
            const totCost = Number(ld.total_cost_usd || 0);
            const shareCost = curMod && totCost > 0 ? `${((Number(curMod.cost_total_usd || 0) / totCost) * 100).toFixed(1)}%` : "-";
            const llmRows = curMod
              ? [
                  ["입력 / 출력 토큰", `${fmtNum(curMod.prompt_tokens)} / ${fmtNum(curMod.completion_tokens)}`],
                  ["호출당 평균 토큰", curMod.invocations > 0 ? `${Math.round(Number(curMod.total_tokens || 0) / curMod.invocations).toLocaleString()} tok` : "-"],
                  ["전체 AI 비용 비중", `${fmtUsd(curMod.cost_total_usd)} (${shareCost})`],
                  ["프롬프트 캐시 적중률", cacheHit],
                ]
              : [
                  ["T0 무토큰 처리", `${fmtNum(ld.t0_invocations)}회 (${fmtPct(ld.t0_share_pct)})`],
                  ["T1 / T2 LLM 호출", `T1 ${fmtNum(ld.t1_invocations)}회 · T2 ${fmtNum(ld.t2_invocations)}회`],
                  ["기간 총 AI 비용", `${fmtUsd(ld.total_cost_usd)} (${fmtNum(ld.total_tokens)} 토큰)`],
                  ["프롬프트 캐시 적중률", cacheHit],
                ];
            sTier.appendChild(drStatGrid(llmRows));
            rich.appendChild(sTier);

            if (models.length) {
              const sModList = drSection("활성 모델별 토큰 · 비용 분포", `${models.length}개 모델`);
              const mList = createEl("div", "ov-dr-list");
              models.slice(0, 4).forEach((m) => {
                const isT2 = String(m.tier || "").toUpperCase() === "T2";
                const mCap = humanizeDrawerText(m.capability_id || "control_plane");
                mList.appendChild(drItemLink({
                  icon: isT2 ? "/azure-icons/ai-foundry.svg" : "/azure-icons/azure-openai.svg",
                  title: `${m.model_key} (${String(m.tier || "T1").toUpperCase()})`,
                  sub: `${mCap} · ${fmtNum(m.invocations)}회 · 입력 ${fmtNum(m.prompt_tokens)} / 출력 ${fmtNum(m.completion_tokens)} tok`,
                  badge: fmtUsd(m.cost_total_usd),
                  tone: isT2 ? "human" : "live",
                  href: "/settings/models",
                }));
              });
              sModList.appendChild(mList);
              rich.appendChild(sModList);
            }

            const peakBuckets = [...buckets]
              .map((b) => ({
                b,
                tok: Number(b.t1_tokens || 0) + Number(b.t2_tokens || 0),
                calls: Number(b.t1_invocations || 0) + Number(b.t2_invocations || 0),
              }))
              .filter((x) => x.tok > 0 || x.calls > 0)
              .sort((a, b) => b.tok - a.tok)
              .slice(0, 3);
            if (peakBuckets.length) {
              const sPeak = drSection("토큰 소비 상위 구간 (Top 3)", `전체 ${buckets.length}구간`);
              const pList = createEl("div", "ov-dr-list");
              peakBuckets.forEach(({ b, tok, calls }) => {
                const lbl = b.bucket_at ? ovHumanize.localClock(b.bucket_at) : String(b.label || "-");
                pList.appendChild(drItemLink({
                  icon: "/azure-icons/monitor.svg",
                  title: `${lbl} · ${tok.toLocaleString()} 토큰`,
                  sub: `T1 ${fmtNum(b.t1_invocations)}회 (${fmtNum(b.t1_tokens)} tok) · T2 ${fmtNum(b.t2_invocations)}회 (${fmtNum(b.t2_tokens)} tok)`,
                  badge: `${calls}회`,
                  tone: Number(b.t2_invocations || 0) > 0 ? "human" : "live",
                  href: ovBuildItemUrl("audit", itemId || ""),
                }));
              });
              sPeak.appendChild(pList);
              rich.appendChild(sPeak);
            }

            journeyActs.push({ label: "AI 모델 라우팅 · 예산 설정", href: "/settings/models" });
            journeyActs.push({ label: "호출 감사 이력 확인", href: ovBuildItemUrl("audit", itemId || "") });
          }

          const dedupActs = [];
          const seenHref = new Set();
          if (rawHref) seenHref.add(rawHref);
          journeyActs.forEach((a) => {
            if (a && a.href && !seenHref.has(a.href)) {
              seenHref.add(a.href);
              dedupActs.push(a);
            }
          });
          if (dedupActs.length) {
            rich.appendChild(drActionsSection(dedupActs.slice(0, 2)));
          }
          mountRichDrawerSlot(rich, false);
          return;
        }

        // Control-Assurance 6-guard rich drawer (guard evidence + catalog & control path + immediate actions)
        if (isCtrlGuard) {
          const badgeTxt = triggerEl.getAttribute("data-drawer-badge") || "실측 평가";
          const tone = triggerEl.getAttribute("data-drawer-tone") || "live";
          const rawHref = (triggerEl.getAttribute("data-drawer-href") || "").trim();
          const isUnmeasured = tone === "neutral" || badgeTxt.includes("미측정");
          const pctMatch = badgeTxt.match(/(\d+(?:\.\d+)?)%/);
          const pctVal = pctMatch ? Number(pctMatch[1]) : (isUnmeasured ? 0 : (tone === "live" ? 100 : 0));
          const color = tone === "sec" ? "var(--sig-sec)" : tone === "sre" ? "var(--sig-sre)" : tone === "live" ? "var(--sig-live)" : "var(--sig-auto)";
          const s1 = drSection("측정 결과", badgeTxt);
          if (!isUnmeasured) {
            s1.appendChild(drBar([
              { pct: pctVal, color, label: `현재 ${pctMatch ? pctVal.toFixed(1) + "%" : badgeTxt}` },
              { pct: Math.max(0, 100 - pctVal), color: "var(--cs-hairline)", label: "" },
            ]));
          }
          const cSig = (liveCtrlData || {}).intervention_signals || {};
          const guardCode = (triggerEl.getAttribute("data-drawer-item-id") || "").replace(/^guard:/, "").trim();
          const guardLive = ((liveCtrlData || {}).guards || []).find((g) => g && g.code === guardCode);
          const metas = triggerEl.querySelectorAll(".ov-guard-meta span");
          const gRows = isUnmeasured
            ? [["현재 상태", (guardLive && guardLive.detail_ko) || "아직 측정하지 않았습니다"]]
            : [
                ["통과 기준", metas[1] ? metas[1].textContent.replace(/^(?:(?:임계치|기준|Threshold|Baseline|Criterion|Target):|As of)\s*/i, "") : ""],
                ["확인한 내용", metas[0] ? metas[0].textContent.replace(/^(?:관측값|Observed):\s*/i, "") : ""],
              ].filter((r) => r[1]);
          if (gRows.length) s1.appendChild(drStatGrid(gRows, { layout: "rows" }));
          rich.appendChild(s1);

          const sNext = drSection("지금 할 일", isUnmeasured ? "수집기 연동 필요" : "");
          const nList = createEl("div", "ov-dr-list");
          if (isUnmeasured) {
            nList.appendChild(drItemLink({
              icon: "/azure-icons/monitor.svg",
              title: "Azure FOCUS 비용 수집기 연결",
              sub: "연결하면 실제 청구 금액과 대조를 시작합니다.",
              badge: "연동 설정",
              tone: "sre",
              href: "/settings/integrations",
            }));
          } else {
            if (guardCode === "blast_radius_limit_guard" && typeof cSig.hil_pending === "number" && cSig.hil_pending > 0) {
              nList.appendChild(drItemLink({
                icon: "/azure-icons/virtual-machine.svg",
                title: `승인 대기 요청 ${fmtNum(cSig.hil_pending)}건 검토`,
                sub: "고위험 변경 승인 대기열에서 diff와 위험 관문 결과를 확인합니다.",
                badge: `${fmtNum(cSig.hil_pending)}건`,
                tone: "human",
                href: "/operations/hil-queue",
              }));
            }
            if (guardCode === "policy_escape_zero_guard" && typeof cSig.baseline_violated === "number" && cSig.baseline_violated > 0) {
              nList.appendChild(drItemLink({
                icon: "/azure-icons/key-vault.svg",
                title: `기준선 규칙 위반 ${fmtNum(cSig.baseline_violated)}건 확인`,
                sub: "운영 규칙 카탈로그에서 우선 조치할 위반 규칙을 점검합니다.",
                badge: `${fmtNum(cSig.baseline_violated)}건`,
                tone: "sec",
                href: "/governance/rules",
              }));
            }
          }
          if (nList.childNodes.length) {
            sNext.appendChild(nList);
            rich.appendChild(sNext);
          }

          const guardItem = (triggerEl.getAttribute("data-drawer-item-id") || "").trim();
          const guardActs = isUnmeasured
            ? [
                { label: "비용 거버넌스 현황 보기", href: "/overview/cost-governance" },
                { label: "운영 규칙 카탈로그 확인", href: "/governance/rules" },
              ]
            : [
                { label: "운영 규칙 정책에서 기준 확인", href: ovBuildItemUrl("rules", guardItem || "") },
                { label: "자동화 승격 심사 게이트", href: "/governance/promotion-gates" },
              ];
          const dedupGuardActs = guardActs.filter((a) => a.href && a.href !== rawHref).slice(0, 2);
          if (dedupGuardActs.length) {
            rich.appendChild(drActionsSection(dedupGuardActs));
          }
          mountRichDrawerSlot(rich, false);
          return;
        }

        // Category E: Sample forecast diamond
        if (!isLive && triggerEl.classList.contains("forecast-marker")) {
          const sec = drSection("Sample 시연 예측 안내", "시뮬레이션");
          sec.appendChild(drCheckPills("예측 경계 (Sample 전용)", [
            { label: "Sample 시연 시나리오", color: "var(--sig-human)" },
            { label: "Live 모드에서는 미측정 분리", color: "var(--sig-live)" },
          ]).querySelector(".ov-dr-pills"));
          rich.appendChild(sec);
          rich.appendChild(drActionsSection([
            {
              label: "Live 모드로 전환해 실제 관측 원장 확인",
              onClick: () => {
                document.getElementById("fdaiDrawerClose")?.click();
                const liveBtn = document.querySelector('[data-data-mode="live"]');
                if (liveBtn) liveBtn.click();
                else if (window.fdaiV1DataMode && typeof window.fdaiV1DataMode.set === "function") {
                  window.fdaiV1DataMode.set("live");
                }
              },
            },
            { label: "장애 대응 화면에서 실측 인시던트 확인", href: "/operations/incidents" },
          ]));
          mountRichDrawerSlot(rich, true);
          return;
        }

        if (!isLive) {
          if (itemId && itemId.startsWith("kpi:")) {
            const rawFacts = (triggerEl.getAttribute("data-drawer-facts") || "")
              .split(";")
              .map((p) => p.split("|").map((s) => s.trim()))
              .filter((p) => p.length >= 2 && p[0]);
            const sSample = drSection("핵심 관측 지표 (모의 표본)", "Sample");
            if (rawFacts.length) {
              sSample.appendChild(drStatGrid(rawFacts.slice(0, 4)));
            }
            rich.appendChild(sSample);
            rich.appendChild(drBoundaryNote("모의 시연 표본 기준 요약입니다. 실시간 운영 원장을 확인하려면 상단에서 Live 모드로 전환하세요."));
            const sampleActs = itemId === "kpi:resources"
              ? [{ label: "리소스 현황에서 6축 상태 확인", href: "/overview/resources" }, { label: "환경 · 수집기 연동 점검", href: "/settings/environment" }]
              : itemId === "kpi:risks"
                ? [{ label: "장애 대응 화면에서 인시던트 확인", href: "/operations/incidents" }, { label: "코드 보안 취약점 점검", href: "/operations/code-security" }]
                : itemId === "kpi:human"
                  ? [{ label: "승인 대기열에서 변경 요청 검토", href: "/operations/hil-queue" }, { label: "자동화 승격 심사 확인", href: "/governance/promotion-gates" }]
                  : [{ label: "6대 결정론적 안전 가드 확인", href: "/overview/control-assurance" }, { label: "운영 이력 원장 확인", href: "/evidence/audit" }];
            rich.appendChild(drActionsSection(sampleActs));
            mountRichDrawerSlot(rich, false);
          }
          return;
        }
        if (!liveDashData) {
          const dashUrl = `/api/v1/overview/dashboard?subscription=${encodeURIComponent(resState.sub || "all")}&window=${encodeURIComponent(activeDashWindow || "15m")}`;
          const loadedDash = await fetchDrawerLazyJson(dashUrl, signal);
          if (reqId !== drawerRichReqSeq || !loadedDash) return;
          liveDashData = loadedDash;
        }

        const d = liveDashData;
        const sig = d.signals || {};
        const posture = d.posture || {};
        const routing = d.routing || {};
        const byOut = routing.by_outcome || {};
        const byTier = routing.by_tier || {};
        const obs = Array.isArray(d.recent_observations) ? d.recent_observations : [];
        const scopes = Array.isArray(d.top_resource_groups) ? d.top_resource_groups : [];
        // A measured 0 means nothing is waiting; estimate from the audit totals only without a count.
        const hilPendingEff = typeof sig.hil_pending === "number"
          ? sig.hil_pending
          : ((typeof sig.hil_requested_total === "number" && sig.hil_requested_total > 0)
              ? Math.max(0, sig.hil_requested_total - Number(sig.hil_timeout_total || 0))
              : 0);
        const analyzerEff = Math.max(
          Number(sig.analyzer_findings_count || 0),
          obs.filter((o) => o && (o.assessed_by || o.deep_link_panel === "audit")).length
        );

        // A-1: Observed Azure Resources KPI (Editorial 0-Nesting redesign)
        if (itemId === "kpi:resources") {
          const cov = typeof d.coverage_pct === "number" ? d.coverage_pct : 0;
          const azTot = Number(d.azure_resources || 0);
          const obsTot = Number(d.observed_resources || 0);
          const failedCnt = Number(d.failed_resources || 0);
          const stoppedCnt = Number(d.stopped_resources || 0);
          const unobsCnt = Number(d.unobserved_resources || 0);
          const statelessCnt = Number(d.stateless_resources || 0);
          const knownRest = failedCnt + stoppedCnt + unobsCnt + statelessCnt;
          const healthyCnt = typeof d.succeeded_resources === "number"
            ? Math.max(0, d.succeeded_resources - statelessCnt)
            : Math.max(0, azTot - knownRest);
          // Resources in a transitional state (updating, creating) are neither healthy nor failed.
          const otherCnt = Math.max(0, azTot - knownRest - healthyCnt);
          const failedSamples = Array.isArray(d.failed_resource_samples) ? d.failed_resource_samples : [];
          const stoppedSamples = Array.isArray(d.stopped_resource_samples) ? d.stopped_resource_samples : [];
          const failNames = failedSamples.slice(0, 4).map((fr) => fr.name || fr.id).filter(Boolean).join(", ");

          // Synchronize header counts & coverage badge tone with live dashboard snapshot
          const metaHost = document.getElementById("fdaiDrawerMeta");
          if (metaHost && (azTot > 0 || obsTot > 0)) {
            const bdg = metaHost.querySelector(".cs-badge");
            if (bdg) {
              setBadgeWithDot(bdg, "cs-badge tone-live", `수집률 ${cov.toFixed(1)}%`);
            }
            const restText = `Azure 리소스 ${fmtNum(azTot)}개 · 온톨로지 객체 ${fmtNum(obsTot)}개`;
            const spans = Array.from(metaHost.children).filter((ch) => !ch.classList.contains("cs-badge"));
            if (spans.length) {
              spans[0].textContent = restText;
            } else {
              metaHost.appendChild(createEl("span", "", restText));
            }
          }
          const summaryEl = document.getElementById("fdaiDrawerBody");
          if (summaryEl) summaryEl.hidden = true;

          syncDrawerAskChatPrompt(
            triggerEl,
            panelId,
            itemId,
            `수집률 ${cov.toFixed(1)}% · Azure 리소스 ${fmtNum(azTot)}개 · 정상 ${fmtNum(healthyCnt)}개 · 상태 미제공 ${fmtNum(statelessCnt)}개 · 실패 ${fmtNum(failedCnt)}건${failNames ? ` (${failNames})` : ""} · 중지 ${fmtNum(stoppedCnt)}건 · 미수집 ${fmtNum(unobsCnt)}건`
          );

          const azDenBar = Math.max(1, azTot);
          rich.appendChild(drKpiStrip(
            [
              { label: "정상 가동", value: fmtNum(healthyCnt), dotColor: "var(--sig-live)", href: "/overview/resources" },
              { label: "상태 미제공", value: fmtNum(statelessCnt), dotColor: "var(--cs-hairline)" },
              { label: "실패", value: fmtNum(failedCnt), dotColor: "var(--sig-sec)", tone: failedCnt > 0 ? "alert" : "", targetId: failedCnt > 0 ? "ovDrSecFailed" : "" },
              { label: "중지", value: fmtNum(stoppedCnt), dotColor: "var(--cs-text-soft)", targetId: stoppedCnt > 0 ? "ovDrSecStopped" : "" },
              ...(otherCnt + unobsCnt > 0 ? [{ label: "기타 · 미수집", value: fmtNum(otherCnt + unobsCnt), dotColor: "var(--sig-human)" }] : []),
            ],
            [
              { pct: (healthyCnt / azDenBar) * 100, color: "var(--sig-live)" },
              { pct: (statelessCnt / azDenBar) * 100, color: "var(--cs-hairline)" },
              { pct: (failedCnt / azDenBar) * 100, color: "var(--sig-sec)" },
              { pct: (stoppedCnt / azDenBar) * 100, color: "var(--cs-text-soft)" },
              { pct: ((otherCnt + unobsCnt) / azDenBar) * 100, color: "var(--sig-human)" },
            ]
          ));

          if (failedCnt > 0 || failedSamples.length > 0) {
            const totalFail = failedCnt || failedSamples.length;
            const sFail = drSection("프로비저닝 실패", "", {
              id: "ovDrSecFailed",
              dotColor: "var(--sig-sec)",
              countText: `${fmtNum(totalFail)}건`,
              moreHref: "/overview/resources?status=failed",
              moreLabel: "전체 보기",
            });
            const fList = createEl("div", "ov-dr-list");
            const shownFail = failedSamples.slice(0, 6);
            shownFail.forEach((fr) => {
              const parsed = drParentChildName(fr.id, fr.name);
              const typeKo = ovHumanize.resourceType(fr.resource_type || "") || "Azure 리소스";
              const subParts = [typeKo, fr.resource_group || ""].filter(Boolean);
              fList.appendChild(drItemLink({
                icon: window.fdaiResolveAzureIcon(fr.resource_type, fr.name),
                parentPrefix: parsed.parent,
                title: parsed.name,
                sub: subParts.join(" · "),
                href: ovBuildItemUrl("resources", fr.id || "", { status: "failed" }),
              }));
            });
            if (!shownFail.length) {
              fList.appendChild(drState(createEl("div", "ov-dr-loading", `실패 상태 리소스 ${fmtNum(totalFail)}건이 감지되었습니다.`), "info"));
            } else if (totalFail > shownFail.length) {
              const moreRow = createEl("a", "ov-dr-more-row", `외 ${fmtNum(totalFail - shownFail.length)}건 더 보기`);
              moreRow.href = "/overview/resources?status=failed";
              moreRow.setAttribute("data-action-surface", "navigate");
              fList.appendChild(moreRow);
            }
            sFail.appendChild(fList);
            rich.appendChild(sFail);
          }

          if (stoppedCnt > 0 || stoppedSamples.length > 0) {
            const totalStop = stoppedCnt || stoppedSamples.length;
            const sStop = drSection("중지된 리소스", "", {
              id: "ovDrSecStopped",
              dotColor: "var(--cs-text-soft)",
              countText: `${fmtNum(totalStop)}건`,
              moreHref: "/overview/resources?status=stopped",
              moreLabel: "전체 보기",
            });
            const stList = createEl("div", "ov-dr-list");
            const shownStop = stoppedSamples.slice(0, 5);
            shownStop.forEach((sr) => {
              const parsed = drParentChildName(sr.resource_id || sr.id, sr.name);
              const typeKo = ovHumanize.resourceType(sr.resource_type || "") || "Azure 리소스";
              const subParts = [typeKo, sr.resource_group || ""].filter(Boolean);
              stList.appendChild(drItemLink({
                icon: window.fdaiResolveAzureIcon(sr.resource_type, sr.name),
                parentPrefix: parsed.parent,
                title: parsed.name,
                sub: subParts.join(" · "),
                href: ovBuildItemUrl("resources", sr.resource_id || sr.name || "", { status: "stopped" }),
              }));
            });
            if (!shownStop.length) {
              stList.appendChild(drState(createEl("div", "ov-dr-loading", `중지된 리소스 ${fmtNum(totalStop)}건이 관측되었습니다.`), "info"));
            } else if (totalStop > shownStop.length) {
              const moreRow = createEl("a", "ov-dr-more-row", `외 ${fmtNum(totalStop - shownStop.length)}건 더 보기`);
              moreRow.href = "/overview/resources?status=stopped";
              moreRow.setAttribute("data-action-surface", "navigate");
              stList.appendChild(moreRow);
            }
            sStop.appendChild(stList);
            rich.appendChild(sStop);
          }

          if (scopes.length) {
            const sTop = drSection("주요 리소스 그룹", "", {
              countText: `상위 ${Math.min(3, scopes.length)}개`,
              moreHref: "/overview/resources",
              moreLabel: "리소스 맵",
            });
            const list = createEl("div", "ov-dr-list");
            const azDen = Math.max(1, azTot);
            scopes.slice(0, 3).forEach((sc) => {
              const pctNum = (Number(sc.count || 0) / azDen) * 100;
              list.appendChild(drItemLink({
                icon: "/azure-icons/resource-groups.svg",
                title: sc.id,
                sub: `전체의 ${pctNum.toFixed(1)}%`,
                rightLabel: `${fmtNum(sc.count)}개`,
                sharePct: pctNum,
                href: ovBuildItemUrl("resources", "", { sub: sc.id }),
              }));
            });
            sTop.appendChild(list);
            rich.appendChild(sTop);
          }

          let unobsList = null;
          if (unobsCnt > 0) {
            const sUnobs = drSection("상태 미수집 리소스", "", {
              countText: `${fmtNum(unobsCnt)}건`,
              moreHref: "/overview/resources?status=uncollected",
              moreLabel: "전체 보기",
            });
            unobsList = createEl("div", "ov-dr-list");
            unobsList.appendChild(drLoading("상태 미수집 리소스 상위 항목을 불러오는 중"));
            sUnobs.appendChild(unobsList);
            rich.appendChild(sUnobs);
          }

          mountRichDrawerSlot(rich, false);

          if (unobsCnt > 0 && unobsList) {
            const unobsData = await fetchDrawerLazyJson("/api/v1/overview/resources?status=uncollected&limit=3", signal);
            if (reqId !== drawerRichReqSeq) return;
            const unobsItems = unobsData && (
              Array.isArray(unobsData.items) && unobsData.items.length
                ? unobsData.items
                : (Array.isArray(unobsData.resources) ? unobsData.resources : [])
            );
            if (Array.isArray(unobsItems) && unobsItems.length) {
              const frag = document.createDocumentFragment();
              unobsItems.slice(0, 3).forEach((r) => {
                frag.appendChild(drItemLink({
                  icon: r.icon || "/azure-icons/monitor.svg",
                  title: r.name || r.id,
                  sub: `${ovHumanize.resourceType(r.resource_type || r.type)} · ${r.rg || r.resource_group || r.sub || "스코프 미지정"}`,
                  badge: "상태 미수집",
                  tone: "neutral",
                  href: ovBuildItemUrl("resources", r.id, { status: "uncollected" }),
                }));
              });
              unobsList.replaceChildren(frag);
            } else {
              unobsList.replaceChildren(drState(createEl("div", "ov-dr-loading", "현재 상태 미수집 리소스가 없거나 조회할 수 없습니다."), "unavailable"));
            }
          }
          return;
        }

        // A-2: Detected Risks KPI
        if (itemId === "kpi:risks") {
          const topBase = d.top_baseline_findings && typeof d.top_baseline_findings === "object"
            ? d.top_baseline_findings
            : { items: [], severity_counts: {} };
          const topBaseItems = Array.isArray(topBase.items) ? topBase.items : [];
          const baseSev = topBase.severity_counts || {};
          const openIncidents = obs.filter((o) => o && o.deep_link_panel === "incidents" && !["resolved", "closed"].includes(String(o.raw_status || "").toLowerCase()));
          const analyzerRows = obs.filter((o) => o && o.assessed_by);
          const byClass = sig.by_class || {};
          syncDrawerAskChatPrompt(
            triggerEl,
            panelId,
            itemId,
            `진행 장애 ${fmtNum(sig.active_incidents)}건 · 최근 평가 규칙 위반 ${fmtCount(sig.baseline_violated)} · 열린 위반 항목 높음 ${fmtNum(baseSev.high)} · 보통 ${fmtNum(baseSev.medium)} · 분석기 감지 ${fmtNum(analyzerEff)}건 · 코드 보안 이슈 ${fmtNum(sig.code_security_issues)}건`
          );

          const riskSumEl = document.getElementById("fdaiDrawerBody");
          if (riskSumEl) riskSumEl.hidden = true;
          rich.appendChild(drKpiStrip([
            { label: "진행 장애", value: typeof sig.active_incidents === "number" ? `${fmtNum(sig.active_incidents)}건` : "미측정", dotColor: "var(--sig-sec)", tone: sig.active_incidents > 0 ? "alert" : "", href: "/operations/incidents" },
            { label: "최근 평가 위반", value: fmtCount(sig.baseline_violated), dotColor: "var(--sig-sre)", href: "/governance/rules" },
            { label: "코드 보안", value: fmtCount(sig.code_security_issues), dotColor: "var(--cs-text-soft)", href: "/operations/code-security" },
          ]));
          if (openIncidents.length) {
            const sInc = drSection("진행 중인 장애", "", {
              dotColor: "var(--sig-sec)",
              countText: `전체 ${fmtNum(sig.active_incidents)}건 중 최근 ${Math.min(3, openIncidents.length)}건`,
              moreHref: "/operations/incidents",
              moreLabel: "전체 보기",
            });
            const iList = createEl("div", "ov-dr-list");
            openIncidents.slice(0, 3).forEach((o) => {
              iList.appendChild(drIncidentItem(o));
            });
            sInc.appendChild(iList);
            rich.appendChild(sInc);
          }

          if (topBaseItems.length) {
            const sBase = drSection("열린 위반 항목", "", {
              dotColor: "var(--sig-sre)",
              countText: `높음 ${fmtNum(baseSev.high)} · 보통 ${fmtNum(baseSev.medium)} · 낮음 ${fmtNum(baseSev.low)}`,
              moreHref: "/governance/rules",
              moreLabel: "전체 보기",
            });
            const bList = createEl("div", "ov-dr-list");
            topBaseItems.slice(0, 5).forEach((bf) => bList.appendChild(drBaselineFindingLink(bf)));
            sBase.appendChild(bList);
            rich.appendChild(sBase);
          }

          if (analyzerRows.length || typeof byClass.open_findings === "number" || Number(sig.code_security_issues || 0) > 0) {
            const sOther = drSection("추가 감지 요약", "실측");
            const summaryRows = [];
            if (typeof byClass.open_security_signs === "number") summaryRows.push(["보안 의심 징후", `${fmtNum(byClass.open_security_signs)}건`]);
            if (typeof byClass.open_anomalies === "number") summaryRows.push(["이상 징후", `${fmtNum(byClass.open_anomalies)}건`]);
            if (typeof byClass.open_findings === "number") summaryRows.push(["발견 사항", `${fmtNum(byClass.open_findings)}건 (취약점 ${fmtNum(byClass.open_vulnerabilities)}건 포함)`]);
            if (analyzerRows.length) summaryRows.push(["자동 분석 감지", `${fmtNum(analyzerRows.length)}건`]);
            if (typeof sig.code_security_issues === "number" && sig.code_security_issues > 0) {
              summaryRows.push(["코드 보안 스캔", `발견 이슈 ${fmtNum(sig.code_security_issues)}건`]);
            }
            sOther.appendChild(drStatGrid(summaryRows, { layout: "rows" }));
            rich.appendChild(sOther);
          }

          rich.appendChild(drActionsSection([
            { label: "기준선 규칙 위반 전체 보기", href: "/governance/rules" },
            { label: "코드 보안 이슈 우선 분류", href: "/operations/code-security" },
          ]));
          mountRichDrawerSlot(rich, false);
          return;
        }

        // A-3 & C-1: Human Approval Needed KPI / Signal Chip
        if (itemId === "kpi:human" || itemId === "signal:hil") {
          const autoN = Number(byOut.auto || 0);
          syncDrawerAskChatPrompt(
            triggerEl,
            panelId,
            itemId,
            `승인 대기 ${fmtNum(hilPendingEff)}건 · 누적 요청 ${fmtNum(sig.hil_requested_total)}건 · 시간 만료 ${fmtNum(sig.hil_timeout_total)}건 · 자동 준수 ${autoN.toLocaleString()}건`
          );

          const hilSumEl = document.getElementById("fdaiDrawerBody");
          if (hilSumEl) hilSumEl.hidden = true;
          rich.appendChild(drKpiStrip([
            { label: "승인 대기", value: `${fmtNum(hilPendingEff)}건`, dotColor: "var(--sig-human)", href: "/operations/hil-queue" },
            { label: "누적 요청", value: `${fmtNum(sig.hil_requested_total)}건`, dotColor: "var(--cs-text-soft)", href: "/operations/hil-queue" },
            { label: "자동 준수", value: `${fmtNum(autoN)}건`, dotColor: "var(--sig-live)", href: "/overview/control-assurance" },
          ]));
          const sQueue = drSection("승인 요청 기록", "", {
            dotColor: "var(--sig-human)",
            countText: `${fmtNum(hilPendingEff)}건`,
            moreHref: "/operations/hil-queue",
            moreLabel: "대기열 열기",
          });
          const qList = createEl("div", "ov-dr-list");
          qList.appendChild(drLoading("실제 승인 대기열 항목을 불러오는 중"));
          sQueue.appendChild(qList);
          rich.appendChild(sQueue);

          rich.appendChild(drActionsSection([
            { label: "반복 승인 규칙의 자동화 승격 심사", href: "/governance/promotion-gates" },
          ]));
          mountRichDrawerSlot(rich, false);

          if (ovPanelOff("hil-queue")) {
            qList.replaceChildren(drEditionOffNote("승인 대기열 화면"));
            return;
          }
          const hilData = await fetchDrawerLazyJson("/api/v1/operations/hil-queue?limit=5", signal);
          if (reqId !== drawerRichReqSeq) return;
          const hItems = hilData && Array.isArray(hilData.items) ? hilData.items : [];
          const queueTotal = hilData && typeof hilData.total_count === "number"
            ? hilData.total_count
            : (hilData && typeof hilData.count === "number" ? hilData.count : hItems.length);
          if (queueTotal > 0) {
            const waiting = typeof hilData.pending_count === "number" ? hilData.pending_count : hilPendingEff;
            drSetSectionCount(sQueue, `대기 ${waiting.toLocaleString()}건 · 전체 ${queueTotal.toLocaleString()}건`);
          }
          if (hItems.length) {
            const frag = document.createDocumentFragment();
            hItems.slice(0, 5).forEach((it) => {
              const ruleKo = ovHumanize.ruleId(it.rule_id || "");
              const actKo = ovHumanize.remediationAction(it.action_type || "");
              const ctxSum = it.approval_context && typeof it.approval_context.summary === "string"
                ? it.approval_context.summary.trim()
                : "";
              const resRaw = String(it.target_resource_ref || "").split("/").pop() || "대상 리소스";
              const resShort = ovHumanize.shortResource(resRaw) || resRaw;
              const sevKo = ovHumanize.severity(it.severity || "low");
              const rawSt = String(it.status || "").trim().toLowerCase();
              const stKo = rawSt === "approved_ready_to_execute"
                ? "승인 완료 · 실행 대기"
                : (approvalStatusLabelKo(it.status) || "승인 대기");
              const expRaw = (it.approval_context && it.approval_context.expires_at) || it.expires_at || "";
              frag.appendChild(drItemLink({
                icon: "/azure-icons/virtual-machine.svg",
                title: ruleKo || actKo || ctxSum || "승인 요청",
                sub: ctxSum || `대상: ${resShort} · 조치: ${actKo || "승인 검토"}`,
                // The expiry keeps its own non-truncating tail so a long context never hides it.
                subTail: expRaw ? `만료 ${ovHumanize.timestamp(expRaw)}` : "",
                badge: `${stKo} · ${sevKo}`,
                tone: it.severity === "critical" || it.severity === "high" ? "sec" : "human",
                href: ovBuildItemUrl("hil-queue", it.approval_id || it.correlation_id || ""),
              }));
            });
            qList.replaceChildren(frag);
          } else if (hilData) {
            qList.replaceChildren(drState(createEl("div", "ov-dr-loading", "현재 대기 중인 승인 요청 항목이 없습니다."), "empty"));
          } else {
            // A failed queue read is not an empty queue: say so instead of implying nothing is waiting.
            qList.replaceChildren(drState(createEl("div", "ov-dr-loading", "승인 대기열을 불러올 수 없습니다."), "unavailable"));
          }
          return;
        }

        // A-4: Governance Maintenance KPI
        if (itemId === "kpi:governance") {
          const shPct = typeof posture.shadow_share === "number" ? posture.shadow_share * 100 : 100;
          const enPct = typeof posture.enforce_share === "number" ? posture.enforce_share * 100 : 0;
          const t0Cnt = typeof byTier.T0 === "number" ? byTier.T0 : (typeof byTier.t0 === "number" ? byTier.t0 : 0);
          const t1Cnt = typeof byTier.T1 === "number" ? byTier.T1 : (typeof byTier.t1 === "number" ? byTier.t1 : 0);
          const t2Cnt = typeof byTier.T2 === "number" ? byTier.T2 : (typeof byTier.t2 === "number" ? byTier.t2 : 0);
          syncDrawerAskChatPrompt(
            triggerEl,
            panelId,
            itemId,
            `관찰 ${shPct.toFixed(1)}% · 실행 ${enPct.toFixed(1)}% · 안전 정책 이탈 ${fmtNum(posture.policy_escape_count)}건 · 활성 규칙 ${fmtNum(d.active_rules_count)}개 · T0 ${fmtNum(t0Cnt)} / T1 ${fmtNum(t1Cnt)} / T2 ${fmtNum(t2Cnt)}`
          );

          const govSumEl = document.getElementById("fdaiDrawerBody");
          if (govSumEl) govSumEl.hidden = true;
          // Execution mode is a neutral operating state, not a warning: it uses the automation signal, not the caution one.
          rich.appendChild(drKpiStrip(
            [
              { label: "관찰 모드", value: `${shPct.toFixed(0)}%`, dotColor: "var(--sig-live)", href: "/governance/promotion-gates" },
              { label: "실행 모드", value: `${enPct.toFixed(0)}%`, dotColor: "var(--sig-auto)", href: "/governance/promotion-gates" },
              { label: "활성 규칙", value: `${fmtNum(d.active_rules_count)}개`, dotColor: "var(--cs-text-soft)", href: "/governance/rules" },
            ],
            [
              { pct: shPct, color: "var(--sig-live)" },
              { pct: enPct, color: "var(--sig-auto)" },
            ]
          ));
          const sGuard = drSection("주의 · 미측정 통제", "", {
            dotColor: "var(--sig-sre)",
            moreHref: "/overview/control-assurance",
            moreLabel: "전체 보기",
          });
          const gList = createEl("div", "ov-dr-list");
          gList.appendChild(drLoading("안전 가드 평가 현황을 불러오는 중"));
          sGuard.appendChild(gList);
          rich.appendChild(sGuard);

          const sSum = drSection("자율성 단계 · AI 호출 절감", "실측 요약");
          sSum.appendChild(drStatGrid([
            ["자율성 모드", `관찰 ${shPct.toFixed(0)}% · 실행 ${enPct.toFixed(0)}% (정책 이탈 ${fmtNum(posture.policy_escape_count)}건)`],
            ["AI 호출 티어", `T0 ${fmtNum(t0Cnt)} · T1 ${fmtNum(t1Cnt)} · T2 ${fmtNum(t2Cnt)}`],
          ], { layout: "rows" }));
          rich.appendChild(sSum);

          rich.appendChild(drActionsSection([
            { label: "수집기 연동 · 미측정 해소 설정", href: "/settings/integrations" },
            { label: "관찰 → 실행 승격 심사 게이트", href: "/governance/promotion-gates" },
          ]));
          mountRichDrawerSlot(rich, false);

          if (ovPanelOff("control-assurance")) {
            gList.replaceChildren(drEditionOffNote("안전 통제 현황 화면"));
            return;
          }
          const ctrlData = await fetchDrawerLazyJson("/api/v1/overview/control-assurance", signal);
          if (reqId !== drawerRichReqSeq) return;
          const guards = ctrlData && Array.isArray(ctrlData.guards) ? ctrlData.guards : [];
          const attentionGuards = guards.filter((g) => g && g.status !== "pass");
          const passCnt = guards.length - attentionGuards.length;
          // The section has a "more" link and no initial count chip, so the summary needs the chip created for it.
          if (guards.length) drSetSectionCount(sGuard, `주의·미측정 ${attentionGuards.length}건 · 정상 ${passCnt}건`);
          if (attentionGuards.length) {
            const frag = document.createDocumentFragment();
            attentionGuards.forEach((g) => {
              const isUnm = g.status === "not-measured";
              const bdg = isUnm ? "미측정" : (g.status === "fail" ? "위반" : "주의");
              const tone = isUnm ? "neutral" : (g.status === "fail" ? "sec" : "sre");
              frag.appendChild(drItemLink({
                icon: "/azure-icons/monitor.svg",
                title: g.title || g.code,
                sub: g.detail_ko || g.detail || g.threshold || "",
                badge: bdg,
                tone,
                href: isUnm ? "/settings/integrations" : ovBuildItemUrl("control-assurance", `guard:${g.code || ""}`),
              }));
            });
            gList.replaceChildren(frag);
          } else if (guards.length) {
            gList.replaceChildren(drState(createEl("div", "ov-dr-loading", `전체 안전 가드 ${guards.length}건 모두 정상 통과 상태입니다.`), "ok"));
          } else {
            gList.replaceChildren(drState(createEl("div", "ov-dr-loading", "안전 가드 실측 데이터를 불러올 수 없습니다."), "unavailable"));
          }
          return;
        }

        // C-3: Baseline Findings Signal Chip (recent evaluation + open findings)
        if (itemId === "signal:security") {
          const topBase = d.top_baseline_findings && typeof d.top_baseline_findings === "object"
            ? d.top_baseline_findings
            : { items: [], severity_counts: {} };
          const topBaseItems = Array.isArray(topBase.items) ? topBase.items : [];
          const baseSev = topBase.severity_counts || {};
          const totViol = sig.baseline_violated;
          const openRead = typeof baseSev.high === "number";
          syncDrawerAskChatPrompt(
            triggerEl,
            panelId,
            itemId,
            `최근 평가 규칙 위반 ${fmtCount(totViol)} · 열린 위반 항목 높음 ${fmtNum(baseSev.high)} · 보통 ${fmtNum(baseSev.medium)} · 낮음 ${fmtNum(baseSev.low)} · 코드 보안 이슈 ${fmtNum(sig.code_security_issues)}건`
          );

          const openTot = Number(baseSev.high || 0) + Number(baseSev.medium || 0) + Number(baseSev.low || 0);
          const denom = Math.max(1, openTot);
          const sBase = drSection("열린 위반 항목 심각도 · 우선 조치 (Top 5)", openRead ? `열린 항목 ${fmtNum(openTot)}건` : "미측정");
          sBase.appendChild(drBoundaryNote(`열린 항목은 아직 해소되지 않은 위반 기록 전체입니다. 가장 최근 평가에서 위반으로 판정된 건수는 ${fmtCount(totViol)}입니다.`));
          sBase.appendChild(drBar([
            { pct: (Number(baseSev.high || 0) / denom) * 100, color: "var(--sig-sec)", label: `높음 ${fmtNum(baseSev.high)}` },
            { pct: (Number(baseSev.medium || 0) / denom) * 100, color: "var(--sig-sre)", label: `보통 ${fmtNum(baseSev.medium)}` },
            { pct: (Number(baseSev.low || 0) / denom) * 100, color: "var(--sig-auto)", label: `낮음 ${fmtNum(baseSev.low)}` },
          ]));
          const bList = createEl("div", "ov-dr-list");
          if (topBaseItems.length) {
            topBaseItems.slice(0, 5).forEach((bf) => bList.appendChild(drBaselineFindingLink(bf)));
          } else {
            bList.appendChild(createEl("div", "ov-dr-loading", openRead ? "현재 열린 기준선 규칙 위반 항목이 없습니다." : "미측정"));
          }
          sBase.appendChild(bList);
          rich.appendChild(sBase);

          if (typeof sig.code_security_issues === "number" && sig.code_security_issues > 0) {
            rich.appendChild(drBoundaryNote(`참고: 별도 코드 보안 스캔 이슈 ${fmtNum(sig.code_security_issues)}건이 감지되었습니다.`));
          }
          rich.appendChild(drActionsSection([
            { label: `코드 보안 이슈 ${fmtNum(sig.code_security_issues)}건 보기`, href: "/operations/code-security" },
          ]));
          mountRichDrawerSlot(rich, false);
          return;
        }

        // B-1 & B-2: Scatter Point Event
        const isChartProxy = triggerEl.id === "ovGlDrawerProxy";
        if (isChartProxy || triggerEl.classList.contains("scatter-pt")) {
          const pts = Array.isArray(d.scatter_points) ? d.scatter_points : [];
          // The live pulse adds points that the last dashboard snapshot does not hold yet.
          const pt = pts.find((p) => String(p.id || "") === itemId) || (isChartProxy ? triggerEl.ovPoint : null);
          if (pt && ovIsViolationPoint(pt)) {
            const finding = ovFindingFromPoint(pt);
            const detections = pts
              .filter((p) => ovIsViolationPoint(p) && p.rule_id === pt.rule_id && ovRefKey(p.resource_ref) === ovRefKey(pt.resource_ref))
              .sort((x, y) => Number(y.recorded_epoch_ms || 0) - Number(x.recorded_epoch_ms || 0))
              .map((p) => ovHumanize.localClock(p.recorded_epoch_ms));
            syncDrawerAskChatPrompt(triggerEl, panelId, itemId, ovFindingLeadKo(finding));
            await mountFindingDrawer(rich, finding, { reqId, signal, detections });
            return;
          }
          if (pt) {
            const ev = buildScatterEventView(pt, pt.series || "auto");
            const sInfo = drSection("사건 핵심 정보", ev.clockKo);
            const statPairs = [
              ["대상 리소스", ev.resDisplay],
              ["원인 · 규칙", ev.causeLine],
              ["제안 · 처리 조치", ev.actionLine],
              ["상태 · 심각도", ev.headerBadge],
              ["발생 시각", ev.timeFullKo],
            ];
            if (pt.approval_id && pt.expires_at) {
              statPairs.push(["승인 만료", ovHumanize.timestamp(pt.expires_at)]);
            }
            if (typeof pt.risk_score === "number") {
              statPairs.push(["실측 위험도", `${pt.risk_score} / 100`]);
            }
            sInfo.appendChild(drStatGrid(statPairs));
            rich.appendChild(sInfo);

            const acts = [];
            if (pt.resource_name) {
              acts.push({ label: `${pt.resource_name} 6축 상태 확인`, href: ovBuildItemUrl("resources", pt.resource_name) });
            }
            if (pt.correlation_id) {
              acts.push({ label: "실행 추적(Trace) 보기", href: ovBuildItemUrl("trace", pt.correlation_id) });
            }
            if (acts.length) rich.appendChild(drActionsSection(acts.slice(0, 2)));
            mountRichDrawerSlot(rich, false);
            return;
          }
        }

        // C-2, D-1, D-2: Recent Observations (Incidents & Analyzer Findings)
        const matchedObs = obs.find((o) => String(o.deep_link_item || o.id || "") === itemId);
        if (matchedObs) {
          if (matchedObs.alert) {
            syncDrawerAskChatPrompt(triggerEl, panelId, itemId, ovSignText(matchedObs).lead);
            mountSignDrawer(rich, matchedObs);
            return;
          }
          if (matchedObs.observation_class === "finding") {
            syncDrawerAskChatPrompt(triggerEl, panelId, itemId, ovFindingLeadKo(matchedObs));
            await mountFindingDrawer(rich, matchedObs, { reqId, signal, moreHref: ovBuildItemUrl("rules", itemId) });
            return;
          }
          if (matchedObs.deep_link_panel === "incidents") {
            if (headNote && matchedObs.incident_number) headNote.textContent = `실측 상세 · ${matchedObs.incident_number}`;
            syncDrawerAskChatPrompt(triggerEl, panelId, itemId, ovFindingLeadKo(matchedObs));
            await mountFindingDrawer(rich, matchedObs, { reqId, signal, moreHref: ovBuildItemUrl("incidents", itemId) });
            return;
          }

          // D-2: Analyzer Finding (e.g. VMSS Host CPU)
          const rgName = extractRgFromArmPath(matchedObs.id || "") || "확인 필요";
          const resTypeKo = ovHumanize.resourceType(
            String(matchedObs.id || "").toLowerCase().includes("virtualmachinescalesets")
              ? "compute.vm-scale-set"
              : (matchedObs.target || "")
          );
          const sameSig = obs.filter((o) => o && o.raw_signal && o.raw_signal === matchedObs.raw_signal);
          const sigPos = sameSig.length > 1
            ? `동일 신호 ${sameSig.length}건 중 ${sameSig.findIndex((o) => o.id === matchedObs.id) + 1}번째`
            : (matchedObs.badge_label || "자동 분석");
          const sFind = drSection("대상 리소스 컨텍스트", sigPos);
          sFind.appendChild(drStatGrid([
            ["대상 리소스", matchedObs.target || itemId],
            ["유형 · 리소스 그룹", `${resTypeKo} · ${rgName}`],
            ["감지 신호 · 상태", `${matchedObs.badge_label || "이상 감지"} · ${matchedObs.status || "게시됨"}`],
            ["감지 시각", ovHumanize.timestamp(matchedObs.observed_at)],
          ]));
          rich.appendChild(sFind);

          rich.appendChild(drActionsSection([
            { label: `${matchedObs.target || "리소스"} 6축 상태 확인`, href: ovBuildItemUrl("resources", "", { q: matchedObs.target || "" }) },
            { label: "온톨로지 의존성 보기", href: ovBuildItemUrl("ontology", matchedObs.id || itemId) },
          ]));
          mountRichDrawerSlot(rich, false);
        }
      }

      document.addEventListener("click", (ev) => {
        if (!(ev.target instanceof Element)) return;
        const trigger = ev.target.closest(".panel-view[data-panel-id] [data-drawer-title]");
        if (!trigger) return;
        window.requestAnimationFrame(() => enhanceDashboardDrawer(trigger));
      });
      document.addEventListener("keydown", (ev) => {
        if (ev.key !== "Enter" && ev.key !== " ") return;
        if (!(ev.target instanceof Element)) return;
        const trigger = ev.target.closest(".panel-view[data-panel-id] [data-drawer-title]");
        if (!trigger || trigger.tagName === "BUTTON" || trigger.tagName === "A") return;
        window.requestAnimationFrame(() => enhanceDashboardDrawer(trigger));
      });

      /* R056: When inline inspector (#ovResInspector) closes via close button or Escape, mark dismissed and restore trigger focus */
      function handleResInspectorClosed() {
        const aside = document.getElementById("ovResInspector");
        if (!aside) return;
        const curItem = ovGetSelectedItem();
        if (curItem && typeof markOverviewDeepLinkDismissed === "function") {
          markOverviewDeepLinkDismissed("resources", curItem);
          // The address follows the panel, so a reload does not reopen what was closed.
          ovClearSelectedItem();
        }
        window.requestAnimationFrame(() => {
          if (aside.classList.contains("is-float-open") || resolveActivePanelId() !== "resources") return;
          // The list may have been redrawn since the panel opened, so look the opener up again.
          const opener = lastResTriggerEl && document.contains(lastResTriggerEl)
            ? lastResTriggerEl
            : Array.from(document.querySelectorAll("#ovResourceWorkbench [data-res-select]"))
              .find((el) => el.getAttribute("data-res-select") === resState.selectedId);
          opener?.focus?.();
        });
      }
      document.addEventListener("click", (ev) => {
        if (!(ev.target instanceof Element)) return;
        if (ev.target.closest("#ovResInspector [data-float-close]")) {
          handleResInspectorClosed();
        }
        if (ev.target.closest("#fdaiDrawerClose, #fdaiDrawerDismiss") || ev.target.id === "fdaiDrawerBackdrop") {
          if (typeof markOverviewDeepLinkDismissed === "function") {
            markOverviewDeepLinkDismissed(resolveActivePanelId(), ovGetSelectedItem());
          }
          highlightDashboardItem("");
        }
      });
      document.addEventListener("keydown", (ev) => {
        if (ev.key !== "Escape") return;
        const bd = document.getElementById("fdaiDrawerBackdrop");
        if (bd && !bd.hidden && typeof markOverviewDeepLinkDismissed === "function") {
          markOverviewDeepLinkDismissed(resolveActivePanelId(), ovGetSelectedItem());
        }
        highlightDashboardItem("");
      });
      /* The shell closes the panel on Escape before a bubbling listener here can see it open. */
      document.addEventListener("keydown", (ev) => {
        const aside = document.getElementById("ovResInspector");
        if (ev.key !== "Escape" || !aside || !aside.classList.contains("is-float-open")) return;
        window.requestAnimationFrame(() => {
          if (!aside.classList.contains("is-float-open")) handleResInspectorClosed();
        });
      }, true);

      /* R057: Precision AI chat context injection when clicking any [data-open-chat-context] button */
      function buildOverviewChatContextPrompt(triggerBtn) {
        const panelId = resolveActivePanelId();
        const panelEl = document.querySelector(`.panel-view[data-panel-id="${panelId}"]`);
        const panelTitle = panelEl?.getAttribute("data-panel-title") || panelId;
        const scopeLabel = resState.sub && resState.sub !== "all"
          ? `구독 ${ovHumanize.shortSub(resState.sub)}`
          : "전체 구독";
        const modeLabel = isLiveModeActive() ? "실시간 기록" : "모의 표본";
        const selItem = ovGetSelectedItem();

        if (panelId === "resources") {
          const rName = document.getElementById("ovInspName")?.textContent?.trim();
          const rBadge = document.getElementById("ovInspBadge")?.textContent?.trim();
          const rAxisOp = document.getElementById("ovInspAxisOp")?.textContent?.trim();
          if (rName && rName !== "선택된 실측 리소스 없음") {
            return `[${panelTitle} · ${scopeLabel} · ${modeLabel}] 선택 리소스 '${rName}' (상태: ${rBadge || "관측"}, 운영: ${rAxisOp || "-"})의 6축 기록 상태 근거와 권장 점검 항목을 요약해 줘.`;
          }
        }
        if (panelId === "operating-outcomes") {
          return `[${panelTitle} · ${ovPeriodLabelKo(outPeriod)} · ${scopeLabel}] 기간별 규칙 탐지, 사람 핵심 알림 정밀도, 조치 권한별 자율 해결 성과를 요약하고 개선 포인트를 알려 줘.`;
        }
        if (panelId === "control-assurance") {
          return `[${panelTitle} · ${scopeLabel}] 현재 6대 결정론적 안전 가드 평가 결과와 사람 개입이 필요한 최우선 항목을 설명해 줘.`;
        }
        if (panelId === "verticals") {
          const activeVert = document.querySelector("[data-vert-key].is-selected")?.getAttribute("data-vert-key") || "resilience";
          return `[${panelTitle} · ${ovPeriodLabelKo(outPeriod)} · 선택 영역: ${activeVert}] 복원력·변경 안전·비용 거버넌스 3대 영역의 성과 비교와 미귀속 항목 원인을 분석해 줘.`;
        }
        if (panelId === "cost-governance") {
          return `[${panelTitle} · ${scopeLabel} · 보기: ${activeCostSurface}] 현재 관측 비용·예산 가드·유휴 절감 후보와 미수집 비용 원천 복구 우선순위를 정리해 줘.`;
        }
        if (panelId === "llm-cost") {
          return `[${panelTitle} · ${ovPeriodLabelKo(activeLlmRange)} · ${scopeLabel}] T0/T1/T2 호출 비중과 모델 배포별 토큰 소비·비용 최적화 포인트를 분석해 줘.`;
        }
        if (selItem) {
          return `[${panelTitle} · ${scopeLabel} · 선택 항목: ${selItem}] 해당 항목의 발생 근거, 영향 범위, 권장 다음 조치를 설명해 줘.`;
        }
        const btnHint = triggerBtn?.textContent?.trim();
        return `[${panelTitle} · ${scopeLabel} · ${modeLabel}] 현재 화면에서 가장 시급한 리스크·승인 대기·운영 근거 상태를 핵심만 요약해 줘.${btnHint && btnHint !== "이 화면 질문하기" ? ` (${btnHint})` : ""}`;
      }

      function openOverviewChat(promptText) {
        const clean = String(promptText || "").trim();
        if (typeof window.fdaiOpenChatWithPrompt === "function") {
          window.fdaiOpenChatWithPrompt(clean, { autoSend: false });
          return;
        }
        window.setTimeout(() => {
          const inp = document.getElementById("chatInput");
          if (inp && clean) {
            inp.value = clean;
            inp.dispatchEvent(new Event("input", { bubbles: true }));
            inp.focus();
          }
        }, 60);
      }

      const OV_ELLIPSIS_TIP_SELECTOR = [
        ".adv-rail-qw-title",
        ".ov-dr-stat-val",
        ".ov-dr-item-title",
        ".ov-dr-item-sub",
        ".ov-res-chip-name",
        ".ov-res-chip-meta",
        ".ov-hex-tile-name",
        ".ov-res-band > summary.ov-res-band-head .ov-icon-row > span:not(.ov-res-band-chev)",
        ".decision-ticker .ticker-text",
        "#tbl-dashboard td.cell-strong .ov-icon-row > span",
        "#ovInspName",
        "#ovInspType",
      ].join(", ");

      // Ellipsis-capable labels never get a blanket tooltip. They only carry the [data-ut-trunc] marker:
      // the shell tooltip engine shows the full text on hover/focus while scrollWidth > clientWidth.
      function syncOverviewEllipsisTooltips(rootEl) {
        const host = rootEl instanceof Element ? rootEl : document;
        host.querySelectorAll(OV_ELLIPSIS_TIP_SELECTOR).forEach((el) => {
          if (!(el instanceof HTMLElement)) return;
          if (el.hasAttribute("data-ut-tip") || el.hasAttribute("data-ut-title")) return;
          const shown = (el.textContent || "").replace(/\s+/g, " ").trim();
          const nativeTitle = (el.getAttribute("title") || "").replace(/\s+/g, " ").trim();
          if (nativeTitle && nativeTitle !== shown) {
            // A title that says more than the visible text is supplementary: keep it as the clipped-state text.
            el.setAttribute("data-ut-trunc", nativeTitle);
          } else if (shown && !el.hasAttribute("data-ut-trunc")) {
            el.setAttribute("data-ut-trunc", "");
          }
          if (nativeTitle) el.removeAttribute("title");
        });
      }

      if (typeof MutationObserver === "function") {
        let ovTipRaf = 0;
        const scheduleTipSync = () => {
          if (ovTipRaf) return;
          ovTipRaf = window.requestAnimationFrame(() => {
            ovTipRaf = 0;
            syncOverviewEllipsisTooltips(document.getElementById("ovDashRightRail") || document);
            syncOverviewEllipsisTooltips(document.getElementById("fdaiDrawerBackdrop") || document);
            syncOverviewEllipsisTooltips(document.getElementById("ovResInspector") || document);
          });
        };
        const ovTipObserver = new MutationObserver(scheduleTipSync);
        ["ovDashRightRail", "fdaiDrawerBackdrop", "ovResInspector"].forEach((id) => {
          const target = document.getElementById(id);
          if (target) ovTipObserver.observe(target, { childList: true, subtree: true, characterData: true });
        });
        syncOverviewEllipsisTooltips(document);
      }

      document.addEventListener("click", (ev) => {
        if (!(ev.target instanceof Element)) return;
        const chatBtn = ev.target.closest("[data-open-chat-context]");
        if (!chatBtn) return;
        ev.preventDefault();
        openOverviewChat(buildOverviewChatContextPrompt(chatBtn));
      });

      document.getElementById("ovLiveRefreshBtn")?.addEventListener("click", async (ev) => {
        const btn = ev.currentTarget;
        await hydrateActivePanel(undefined, { force: true });
        flashBtnFeedback(btn, "갱신 완료 ✓", 1500);
        if (window.fdaiShowToast) window.fdaiShowToast("현재 패널의 실시간 운영 기록을 새로고침했습니다.");
      });
      document.querySelectorAll("[data-panel-tab], [data-hub-trigger], [data-jump-panel]").forEach((btn) => {
        btn.addEventListener("click", () => {
          window.requestAnimationFrame(() => {
            syncResFiltersFromUrl({ resetMissing: false });
            hydrateActivePanel();
          });
        });
      });
      window.addEventListener("fdai:panelchange", () => {
        lastAppliedDeepLinkKey = "";
        window.requestAnimationFrame(() => {
          const syncAll = syncOverviewViewStateFromUrl({ resetMissing: false });
          hydrateActivePanel(undefined, { force: syncAll.changed });
          if (!isLiveModeActive()) {
            renderResourceViews();
            applyDeepLinkSelection(resolveActivePanelId());
          }
        });
      });
      document.querySelectorAll('.panel-view[data-panel-id="dashboard"] [data-chart-mode]').forEach((btn) => {
        btn.addEventListener("click", () => {
          const mode = btn.getAttribute("data-chart-mode") || "scatter";
          const changed = activeDashChartMode !== mode;
          activeDashChartMode = mode;
          saveOvViewPrefs({ dashChartMode: mode });
          if (window.FdaiUrlState && typeof window.FdaiUrlState.set === "function") {
            window.FdaiUrlState.set({ chart: mode !== "scatter" ? mode : null, view: null }, { push: changed });
          }
          const card = btn.closest(".chart-panel");
          if (card) {
            card.setAttribute("data-active-chart-mode", mode);
            card.querySelectorAll("[data-chart-mode]").forEach((b) => {
              const on = b === btn;
              b.classList.toggle("is-active", on);
              b.setAttribute("aria-selected", String(on));
              b.setAttribute("aria-pressed", String(on));
            });
            card.querySelectorAll("[data-chart-view]").forEach((box) => {
              box.hidden = box.getAttribute("data-chart-view") !== mode;
            });
          }
          updateDashboardChartSummary();
          if (mode === "scatter") {
            window.requestAnimationFrame(() => {
              ovScatterGl.renderAll(true);
              if (!dashPulsePaused && ovScatterGl.canSlide()) startDashSlidingTimer();
            });
          }
        });
      });

      document.querySelectorAll("[data-chart-win]").forEach((btn) => {
        btn.addEventListener("click", () => {
          const nextWin = btn.getAttribute("data-chart-win") || "15m";
          const changed = activeDashWindow !== nextWin;
          activeDashWindow = nextWin;
          dashAxisScaleMode = "window";
          document.querySelectorAll("[data-chart-win]").forEach((b) => {
            const on = b === btn;
            b.classList.toggle("is-active", on);
            b.setAttribute("aria-pressed", String(on));
          });
          saveOvViewPrefs({ dashWindow: activeDashWindow });
          if (window.FdaiUrlState && typeof window.FdaiUrlState.set === "function") {
            window.FdaiUrlState.set({ window: activeDashWindow !== "15m" ? activeDashWindow : null }, { push: changed });
          }
          ovScatterGl.resetZoom();
          window.requestAnimationFrame(() => {
            if (!isLiveModeActive()) {
              ovScatterGl.setSampleData();
              return;
            }
            const winKo = ovPeriodLabelKo(activeDashWindow).replace(/^최근\s*/, "");
            const sum = document.querySelector('.panel-view[data-panel-id="dashboard"] [data-chart-summary]');
            if (sum) sum.textContent = `실시간 기록(${winKo}) 조회 중...`;
            setScatterGlLoading(true, `${winKo} 실시간 관측 데이터를 불러오는 중...`);
            hydrateActivePanel("dashboard", { force: true });
          });
        });
      });
      document.querySelectorAll('.panel-view[data-panel-id="dashboard"] [data-series-toggle]').forEach((btn) => {
        btn.addEventListener("click", () => {
          window.requestAnimationFrame(() => ovScatterGl.renderAll(false));
        });
      });
      document.querySelectorAll("[data-cost-surface]").forEach((btn) => {
        btn.addEventListener("click", () => {
          const nextSurface = btn.getAttribute("data-cost-surface") || "overview";
          const changed = activeCostSurface !== nextSurface;
          activeCostSurface = nextSurface;
          saveOvViewPrefs({ costSurface: activeCostSurface });
          if (window.FdaiUrlState && typeof window.FdaiUrlState.set === "function") {
            window.FdaiUrlState.set({ tab: activeCostSurface !== "overview" ? activeCostSurface : null, surface: null }, { push: changed });
          }
          if (isLiveModeActive()) {
            hydrateActivePanel("cost-governance", { force: true });
          }
        });
      });
      document.getElementById("ovCostBudgetSelect")?.addEventListener("change", (ev) => {
        activeCostBudget = ev.target.value || "all";
        if (window.FdaiUrlState && typeof window.FdaiUrlState.set === "function" && resolveActivePanelId() === "cost-governance") {
          window.FdaiUrlState.set({ budget: activeCostBudget !== "all" ? activeCostBudget : null });
        }
        applySubFilter(activeCostBudget, { fromCost: true });
      });
      /* R074 / R075 / R076: Inline retry, 2-step Sample switch confirmation, and authoritative fdai:data-mode-change isolation */
      document.getElementById("ovLiveRetryBtn")?.addEventListener("click", async (ev) => {
        const btn = ev.currentTarget;
        hideOvErrorCallout();
        const confirmBar = document.getElementById("ovSampleSwitchConfirm");
        if (confirmBar) confirmBar.hidden = true;
        await hydrateActivePanel(undefined, { force: true });
        flashBtnFeedback(btn, "재시도 완료 ✓", 1400);
      });
      document.getElementById("ovLiveSwitchSampleBtn")?.addEventListener("click", () => {
        const confirmBar = document.getElementById("ovSampleSwitchConfirm");
        if (confirmBar) {
          confirmBar.hidden = !confirmBar.hidden;
          if (!confirmBar.hidden) document.getElementById("ovSampleConfirmApplyBtn")?.focus();
        } else {
          switchToSampleMode();
        }
      });
      document.getElementById("ovSampleConfirmApplyBtn")?.addEventListener("click", () => {
        const confirmBar = document.getElementById("ovSampleSwitchConfirm");
        if (confirmBar) confirmBar.hidden = true;
        switchToSampleMode();
        if (window.fdaiShowToast) window.fdaiShowToast("모의(Sample) 체험 모드로 전환했습니다.");
      });
      document.getElementById("ovSampleConfirmCancelBtn")?.addEventListener("click", () => {
        const confirmBar = document.getElementById("ovSampleSwitchConfirm");
        if (confirmBar) confirmBar.hidden = true;
        document.getElementById("ovLiveSwitchSampleBtn")?.focus();
      });

      let lastSyncedDataMode = null;
      const SAMPLE_ONLY_SUBS = new Set(["prod-core-kr", "prod-data-platform", "sec-shared-hub"]);
      function handleDataModeTransition() {
        const curLive = isLiveModeActive();
        if (lastSyncedDataMode === curLive) return;
        lastSyncedDataMode = curLive;
        if (curLive) {
          // Reset Sample-only subscriptions & stale Live caches so Sample never pollutes Live queries
          if (SAMPLE_ONLY_SUBS.has(resState.sub)) {
            resState.sub = "all";
            if (globalSub) globalSub.value = "all";
            if (resSub) resSub.value = "all";
          }
          if (SAMPLE_ONLY_SUBS.has(activeCostBudget)) {
            activeCostBudget = "all";
            if (costBudgetSel) costBudgetSel.value = "all";
          }
          liveDashData = null;
          liveOutData = null;
          liveVertDetails = null;
          liveLlmData = null;
          liveResState.active = false;
          liveResState.items = [];
          liveResState.offset = 0;
          liveHydratedPanels.clear();
          if (typeof lastPanelDataSig !== "undefined" && lastPanelDataSig) lastPanelDataSig.clear();
          lastAppliedDeepLinkKey = "";
          lastHydratedUrl = "";
          lastHydratedAt = 0;
          updateResActiveFilterChip();
          applyAllPanelsLiveReset("실시간 운영 기록 조회 중...");
          hydrateActivePanel(undefined, { force: true });
          if (lastPulsePayload && !dashPulsePaused) {
            applyLivePulseToDashboard(lastPulsePayload);
          }
        } else {
          hydrateActivePanel(undefined, { force: true });
        }
        renderLivePulseMeta();
      }
      window.addEventListener("fdai:data-mode-change", () => {
        window.requestAnimationFrame(handleDataModeTransition);
      });
      document.addEventListener("click", (ev) => {
        const modeBtn = ev.target && ev.target.closest ? ev.target.closest("[data-data-mode]") : null;
        if (modeBtn) {
          window.requestAnimationFrame(handleDataModeTransition);
        }
      });
      /* W8-040 & W8-042: Delegated rehydrate & one-click row copy chip handlers (DOM API textContent only) */
      document.addEventListener("click", (ev) => {
        if (!(ev.target instanceof Element)) return;
        const rehydrateBtn = ev.target.closest("[data-ov-rehydrate]");
        if (rehydrateBtn) {
          const targetPanel = rehydrateBtn.getAttribute("data-ov-rehydrate") || undefined;
          hydrateActivePanel(targetPanel, { force: true });
          if (typeof window.fdaiAnnounce === "function") {
            window.fdaiAnnounce("선택한 패널 데이터를 다시 조회합니다.");
          }
          return;
        }
        const copyBtn = ev.target.closest("[data-ov-copy-text]");
        if (copyBtn) {
          ev.stopPropagation();
          const txt = copyBtn.getAttribute("data-ov-copy-text") || "";
          if (!txt) return;
          if (typeof window.fdaiCopyChip === "function") {
            window.fdaiCopyChip(copyBtn, txt);
          } else if (typeof window.fdaiCopyText === "function") {
            window.fdaiCopyText(txt, "항목 요약");
            flashBtnFeedback(copyBtn, "복사됨", 1200);
          } else if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
            navigator.clipboard.writeText(txt).then(() => {
              flashBtnFeedback(copyBtn, "복사됨", 1200);
              if (window.fdaiShowToast) window.fdaiShowToast("요약을 클립보드에 복사했습니다.");
            }).catch((_e) => { window.__fdaiReportDiag?.("overview", _e); });
          }
          if (typeof window.fdaiAnnounce === "function") {
            window.fdaiAnnounce("행 요약을 클립보드에 복사했습니다.");
          }
        }
      });
      if (window.fdaiTableNav && typeof window.fdaiTableNav.attach === "function") {
        ["tbl-cost-eff", "tbl-llm-models"].forEach((tid) => {
          const el = document.getElementById(tid);
          if (el) window.fdaiTableNav.attach(el);
        });
      }
      /* R089: Motion-safe scroll behavior helper */
      function ovScrollBehavior() {
        if (document.documentElement.getAttribute("data-reduced-motion") === "true") return "auto";
        if (window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches) return "auto";
        return "smooth";
      }

      /* R085: Sync SVG & WebGL chart styles immediately on light <-> dark theme changes */
      (() => {
        const refreshThemeSvgs = () => {
          ["ovScatterSvg", "ovOutcomeTrendSvg", "ovCostTrendSvg", "ovLlmTrendSvg"].forEach((id) => {
            clearSvgRenderSig(document.getElementById(id));
          });
          clearSvgRenderSig(document.querySelector('[data-chart-view="stacked"] svg'));
          ovScatterGl.refreshPalette();
          if (resolveActivePanelId() === "dashboard") {
            ovScatterGl.renderAll(true);
          }
          const p = resolveActivePanelId();
          if (isLiveModeActive()) {
            if (p === "dashboard" && liveDashData) applyLiveDashboard(liveDashData);
            else if (p === "resources" && liveResState.active) renderResourceViews();
            else if (p === "operating-outcomes" && liveOutData) applyLiveOutcomes(liveOutData);
            else if (p === "llm-cost" && liveLlmData) applyLiveLlmCost(liveLlmData);
          } else {
            if (p === "operating-outcomes" && typeof renderOutcomeTrend === "function") renderOutcomeTrend();
            else if (p === "cost-governance" && typeof renderCostTrend === "function") renderCostTrend(activeCostBudget);
            else if (p === "llm-cost" && typeof renderLlmRange === "function") renderLlmRange(activeLlmRange);
          }
        };
        if (typeof MutationObserver === "function") {
          const obs = new MutationObserver((muts) => {
            if (muts.some((m) => m.attributeName === "data-theme")) {
              window.requestAnimationFrame(refreshThemeSvgs);
            }
          });
          obs.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
        }
        window.addEventListener("fdai:theme-change", () => window.requestAnimationFrame(refreshThemeSvgs));
        window.addEventListener("fdai:locale-change", () => {
          window.requestAnimationFrame(() => {
            refreshThemeSvgs();
            const bd = document.getElementById("fdaiDrawerBackdrop");
            if (bd && !bd.hidden && lastDrawerTriggerEl) {
              enhanceDashboardDrawer(lastDrawerTriggerEl);
            }
          });
        });
      })();

      /* URL = View State bidirectional restoration across all 7 overview panels */
      function syncOverviewViewStateFromUrl(opts) {
        const o = opts || {};
        const resetMissing = Boolean(o.resetMissing);
        const resSync = syncResFiltersFromUrl({ resetMissing });
        let changed = Boolean(resSync && resSync.changed);
        let sp;
        try {
          sp = new URLSearchParams(location.search || "");
        } catch (_e) {
          return { changed };
        }
        const activePanel = resolveActivePanelId();

        // 1. Dashboard: ?window=, ?chart= (or ?view=)
        if (activePanel === "verticals" && typeof applyVerticalDomainFilter === "function") {
          const rawVdom = (sp.get("vdom") || "").trim();
          applyVerticalDomainFilter(rawVdom || (resetMissing ? "all" : ""), { fromUrl: true });
        }
        if (activePanel === "dashboard") {
          const rawWin = (sp.get("window") || "").trim();
          const nextWin = ["1m", "15m", "1h", "24h", "7d", "30d"].includes(rawWin) ? rawWin : (resetMissing ? "15m" : null);
          if (nextWin && activeDashWindow !== nextWin) {
            activeDashWindow = nextWin;
            changed = true;
          }
          document.querySelectorAll("[data-chart-win]").forEach((b) => {
            const on = b.getAttribute("data-chart-win") === activeDashWindow;
            b.classList.toggle("is-active", on);
            b.setAttribute("aria-pressed", String(on));
          });

          const rawChart = (sp.get("chart") || sp.get("view") || "").trim();
          const nextChart = ["scatter", "stacked", "domain"].includes(rawChart) ? rawChart : (resetMissing ? "scatter" : null);
          if (nextChart && activeDashChartMode !== nextChart) {
            activeDashChartMode = nextChart;
            changed = true;
          }
          const dashCard = document.querySelector('.panel-view[data-panel-id="dashboard"] .chart-panel');
          if (dashCard) {
            dashCard.setAttribute("data-active-chart-mode", activeDashChartMode);
            dashCard.querySelectorAll("[data-chart-mode]").forEach((b) => {
              const on = b.getAttribute("data-chart-mode") === activeDashChartMode;
              b.classList.toggle("is-active", on);
              b.setAttribute("aria-selected", String(on));
              b.setAttribute("aria-pressed", String(on));
            });
            dashCard.querySelectorAll("[data-chart-view]").forEach((box) => {
              box.hidden = box.getAttribute("data-chart-view") !== activeDashChartMode;
            });
          }
          updateDashboardChartSummary();
        }

        // 2. Dashboard-v2 (Resource Status): ?view=, ?lens= (status/sub/type/q/page handled in syncResFiltersFromUrl)
        if (activePanel === "resources") {
          const rawView = (sp.get("view") || "").trim();
          const nextView = ["cluster", "hex", "list"].includes(rawView) ? rawView : (resetMissing ? "cluster" : null);
          if (nextView && resState.view !== nextView) {
            resState.view = nextView;
            changed = true;
          }
          document.querySelectorAll("[data-res-view]").forEach((b) => {
            const on = b.getAttribute("data-res-view") === resState.view;
            b.classList.toggle("is-active", on);
            b.setAttribute("aria-selected", String(on));
            b.setAttribute("aria-pressed", String(on));
          });

          const rawLens = (sp.get("lens") || "").trim();
          const nextLens = rawLens && LENS_NAMES[rawLens] ? rawLens : (resetMissing ? "resource" : null);
          if (nextLens && resState.lens !== nextLens) {
            resState.lens = nextLens;
            changed = true;
          }
          document.querySelectorAll("[data-res-lens]").forEach((b) => {
            const on = b.getAttribute("data-res-lens") === resState.lens;
            b.classList.toggle("is-active", on);
            b.setAttribute("aria-pressed", String(on));
          });
          renderResourceViews();
          updateResViewChrome();
        }

        // 3. Operating Outcomes: ?period=, ?domain=, ?q=
        if (activePanel === "operating-outcomes") {
          const rawPeriod = (sp.get("period") || "").trim();
          const nextPeriod = ["1d", "7d", "30d", "90d"].includes(rawPeriod) ? rawPeriod : (resetMissing ? "30d" : null);
          if (nextPeriod && outPeriod !== nextPeriod) {
            outPeriod = nextPeriod;
            changed = true;
          }
          document.querySelectorAll("[data-out-period]").forEach((b) => {
            const on = b.getAttribute("data-out-period") === outPeriod;
            b.classList.toggle("is-active", on);
            b.setAttribute("aria-pressed", String(on));
          });

          const rawDom = (sp.get("domain") || "").trim();
          const nextDom = ["all", "sre", "sec", "cfg", "cost"].includes(rawDom) ? rawDom : (resetMissing ? "all" : null);
          if (nextDom && outDomain !== nextDom) {
            outDomain = nextDom;
            changed = true;
          }
          const domGroup = document.getElementById("ovOutcomeDomainGroup");
          if (domGroup) domGroup.setAttribute("data-active-domain", outDomain);
          document.querySelectorAll("[data-out-domain]").forEach((b) => {
            const on = b.getAttribute("data-out-domain") === outDomain;
            b.classList.toggle("is-active", on);
            b.setAttribute("aria-pressed", String(on));
          });

          const hasOutQ = sp.has("q");
          const nextOutQ = hasOutQ ? String(sp.get("q") || "").trim() : (resetMissing ? "" : null);
          if (nextOutQ !== null && outSearch !== nextOutQ) {
            outSearch = nextOutQ;
            changed = true;
          }
          const outInp = document.getElementById("ovOutcomeRuleSearch");
          if (outInp && outInp.value !== outSearch) outInp.value = outSearch;
          updateOutcomeFilterChrome();
          if (!isLiveModeActive()) renderOutcomeTrend();
          else if (liveOutData) applyLiveOutcomes(liveOutData);
        }

        // 5. Verticals: ?vertical= (and compat ?item=vertical:*), ?period=
        if (activePanel === "verticals") {
          const rawPeriod = (sp.get("period") || "").trim();
          if (["1d", "7d", "30d", "90d"].includes(rawPeriod) && outPeriod !== rawPeriod) {
            outPeriod = rawPeriod;
            changed = true;
          }
          const rawItem = (sp.get("item") || "").trim();
          const rawVert = (sp.get("vertical") || (rawItem.startsWith("vertical:") ? rawItem.slice("vertical:".length) : "")).trim();
          const nextVert = ["resilience", "change-safety", "cost-governance"].includes(rawVert) ? rawVert : (resetMissing ? "resilience" : null);
          if (nextVert) {
            if (activeVerticalKey !== nextVert) changed = true;
            activeVerticalKey = nextVert;
            document.querySelectorAll("[data-vert-key]").forEach((b) => {
              const on = b.getAttribute("data-vert-key") === activeVerticalKey;
              b.classList.toggle("is-selected", on);
              b.setAttribute("aria-selected", String(on));
              b.setAttribute("aria-pressed", String(on));
            });
            renderVerticalDetail(activeVerticalKey, false);
          }
        }

        // 6. Cost Governance: ?tab= (or ?surface=), ?budget=
        if (activePanel === "cost-governance") {
          const rawTab = (sp.get("tab") || sp.get("surface") || "").trim();
          const nextTab = ["overview", "efficiency", "cases", "outcomes"].includes(rawTab) ? rawTab : (resetMissing ? "overview" : null);
          if (nextTab && activeCostSurface !== nextTab) {
            activeCostSurface = nextTab;
            changed = true;
          }
          document.querySelectorAll("[data-cost-surface]").forEach((b) => {
            const on = b.getAttribute("data-cost-surface") === activeCostSurface;
            b.classList.toggle("is-active", on);
            b.setAttribute("aria-selected", String(on));
          });
          document.querySelectorAll("[data-cost-pane]").forEach((p) => {
            p.hidden = p.getAttribute("data-cost-pane") !== activeCostSurface;
          });

          const rawBudget = (sp.get("budget") || sp.get("sub") || "").trim();
          const nextBudget = rawBudget || (resetMissing ? "all" : null);
          if (nextBudget && activeCostBudget !== nextBudget) {
            activeCostBudget = nextBudget;
            changed = true;
          }
          const bSel = document.getElementById("ovCostBudgetSelect");
          if (bSel) ensureSelectValue(bSel, activeCostBudget, "스코프");
          if (!isLiveModeActive()) renderCostTrend(activeCostBudget);
        }

        // 7. LLM Cost: ?range=
        if (activePanel === "llm-cost") {
          const rawRange = (sp.get("range") || "").trim();
          const nextRange = ["24h", "7d", "30d"].includes(rawRange) ? rawRange : (resetMissing ? "30d" : null);
          if (nextRange && activeLlmRange !== nextRange) {
            activeLlmRange = nextRange;
            changed = true;
          }
          document.querySelectorAll("[data-llm-range]").forEach((b) => {
            const on = b.getAttribute("data-llm-range") === activeLlmRange;
            b.classList.toggle("is-active", on);
            b.setAttribute("aria-pressed", String(on));
          });
          if (!isLiveModeActive()) renderLlmRange(activeLlmRange);
        }

        return { changed };
      }

      window.addEventListener("hashchange", () => window.requestAnimationFrame(() => {
        const syncAll = syncOverviewViewStateFromUrl({ resetMissing: false });
        hydrateActivePanel(undefined, { force: syncAll.changed });
      }));
      /* R060: Restore panel, URL query filters & ?item= selection cleanly on popstate and fdai:selectionchange */
      function syncSelectionOnHistoryChange(fromHistory) {
        lastAppliedDeepLinkKey = "";
        const activePanel = resolveActivePanelId();
        const item = ovGetSelectedItem();
        if (!item) {
          const bd = document.getElementById("fdaiDrawerBackdrop");
          if (bd && !bd.hidden) {
            document.getElementById("fdaiDrawerClose")?.click();
          }
          if (document.getElementById("ovResInspector")?.classList.contains("is-float-open")) {
            window.fdaiCloseFloatingDrawer?.(true);
          }
          return;
        }
        const fromJump = Boolean(fromHistory) && !isOverviewChatActive();
        // Back/Forward may reload the list first. Keep the target so the panel opens after the reload.
        if (fromJump && activePanel === "resources") pendingJumpResource = { id: item, ts: Date.now() };
        applyDeepLinkSelection(activePanel, { fromJump });
      }
      window.addEventListener("fdai:selectionchange", () => {
        window.requestAnimationFrame(() => syncSelectionOnHistoryChange(false));
      });
      window.addEventListener("popstate", () => {
        lastAppliedDeepLinkKey = "";
        window.requestAnimationFrame(() => {
          const syncAll = syncOverviewViewStateFromUrl({ resetMissing: true });
          if (isLiveModeActive()) {
            hydrateActivePanel(undefined, { force: syncAll.changed });
          } else {
            renderResourceViews();
          }
          syncSelectionOnHistoryChange(true);
        });
      });

      /* URL = View State: authoritative URL query restoration on initial load (overrides stale session prefs) */
      syncOverviewViewStateFromUrl({ resetMissing: true });

      /* Initial render: strictly isolate Live vs Sample from the very first frame */
      ovTickerEngine.init();
      if (isLiveModeActive()) {
        applyAllPanelsLiveReset("실제 운영 데이터 연결 확인 중...");
      } else {
        restoreSampleSnapshot();
      }
      /* C100-026 + W2-025: Keyboard (Enter/Space) drilldown for dashboard KPI cards & control-assurance guard rows */
      document.querySelectorAll('.panel-view[data-panel-id="dashboard"] .kpi-card, .panel-view[data-panel-id="control-assurance"] .ov-guard-row').forEach((card) => {
        card.addEventListener("keydown", (ev) => {
          if (ev.key !== "Enter" && ev.key !== " ") return;
          /* Native buttons/links already activate from the keyboard, and the shell opens
             [data-drawer-title] items itself. A synthetic click here would not count as a user
             gesture, so the keyboard-opened panel could not be closed with Back. */
          if (card.matches("button, a[href]") || card.hasAttribute("data-drawer-title")) return;
          ev.preventDefault();
          card.click();
        });
      });
      /* W2-030: Inline retry button in live banner */
      document.getElementById("ovLiveInlineRetryBtn")?.addEventListener("click", () => {
        hydrateActivePanel(undefined, { force: true });
      });
      /* W4-025 + W7-021: Sync overview periodic refresh with fdai:refresh-interval-change & pagehide cleanup */
      let ovCustomRefreshTimer = null;
      const clearOvCustomRefreshTimer = () => {
        if (ovCustomRefreshTimer) {
          window.clearInterval(ovCustomRefreshTimer);
          ovCustomRefreshTimer = null;
        }
      };
      window.addEventListener("pagehide", clearOvCustomRefreshTimer);
      window.addEventListener("fdai:refresh-interval-change", (ev) => {
        clearOvCustomRefreshTimer();
        const rawMs = ev && ev.detail ? (ev.detail.ms ?? ev.detail.intervalMs ?? 0) : 0;
        const ms = Number(rawMs);
        if (Number.isFinite(ms) && ms >= 5000) {
          ovCustomRefreshTimer = window.setInterval(() => {
            if (!document.hidden && isLiveModeActive() && !isOverviewChatActive()) {
              hydrateActivePanel(undefined, { silent: true });
            }
          }, ms);
        }
      });

      /* W6-022: Re-render KST/UTC timestamps immediately on fdai:timezone-change */
      window.addEventListener("fdai:timezone-change", () => {
        ovRefreshAllTimestamps();
        if (resolveActivePanelId() === "dashboard" && typeof ovScatterGl?.renderAll === "function") {
          ovScatterGl.renderAll(false);
        }
      });

      window.addEventListener("DOMContentLoaded", () => {
        if (window.fdaiV1Live && typeof window.fdaiV1Live.onPulse === "function") {
          window.fdaiV1Live.onPulse(handleLivePulse);
        }
        window.requestAnimationFrame(() => {
          syncOverviewViewStateFromUrl({ resetMissing: false });
          if (isLiveModeActive()) {
            hydrateActivePanel();
          } else {
            restoreSampleSnapshot();
            applyDeepLinkSelection(resolveActivePanelId());
          }
        });
      });
    })();
