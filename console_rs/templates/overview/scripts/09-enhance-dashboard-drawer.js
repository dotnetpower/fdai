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
        const modeLabel = "실시간 기록";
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
        if (headNote) headNote.textContent = "상세 내용";
        const isDash = Boolean(triggerEl.closest('.panel-view[data-panel-id="dashboard"]'));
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
        const rich = createEl("div", "ov-dr-rich");

        /* The other screens of this page open their own details (scripts 11 to 18). */
        if (!isDash) return;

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
            const sFail = drSection("작업 실패, 저하", "", {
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
              const subParts = [typeKo, fr.resource_group || "", window.fdaiSubscriptionName?.(fr.id) || ""].filter(Boolean);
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
              const subParts = [typeKo, sr.resource_group || "", window.fdaiSubscriptionName?.(sr.id) || ""].filter(Boolean);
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
            `진행 장애 ${fmtNum(sig.active_incidents)}건 · 최근 평가 규칙 위반 ${fmtCount(sig.baseline_violated)} · 열린 발견 사항 높음 ${fmtNum(baseSev.high)} · 보통 ${fmtNum(baseSev.medium)} · 분석기 감지 ${fmtNum(analyzerEff)}건 · 코드 보안 이슈 ${fmtNum(sig.code_security_issues)}건`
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
            const sBase = drSection("열린 발견 사항", "", {
              dotColor: "var(--sig-sre)",
              countText: `Azure Policy·Defender 포함 · 높음 ${fmtNum(baseSev.high)} · 보통 ${fmtNum(baseSev.medium)} · 낮음 ${fmtNum(baseSev.low)}`,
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

        // A-3: Requests waiting for approval
        if (itemId === "kpi:human") {
          syncDrawerAskChatPrompt(
            triggerEl,
            panelId,
            itemId,
            `승인 대기 ${fmtNum(hilPendingEff)}건`
          );

          const hilSumEl = document.getElementById("fdaiDrawerBody");
          if (hilSumEl) hilSumEl.hidden = true;
          const figures = (expired, total) => drKpiStrip([
            { label: "승인 대기", value: `${fmtNum(hilPendingEff)}건`, dotColor: "var(--sig-human)", href: "/operations/hil-queue" },
            { label: "시간 만료", value: `${fmtNum(expired)}건`, dotColor: "var(--sig-sre)", href: "/operations/hil-queue" },
            { label: "전체 요청", value: `${fmtNum(total)}건`, dotColor: "var(--cs-text-soft)", href: "/operations/hil-queue" },
          ]);
          let strip = rich.appendChild(figures(null, null));
          const sQueue = drSection("기다리는 요청", "", {
            dotColor: "var(--sig-human)",
            countText: "",
            moreHref: "/operations/hil-queue",
            moreLabel: "대기열 열기",
          });
          const qList = createEl("div", "ov-dr-list");
          qList.appendChild(drLoading("실제 승인 대기열 항목을 불러오는 중"));
          sQueue.appendChild(qList);
          rich.appendChild(sQueue);

          rich.appendChild(drActionsSection([
            { label: "반복되는 승인을 자동 실행으로 바꿀지 검토하기", href: "/governance/promotion-gates" },
          ]));
          mountRichDrawerSlot(rich, false);

          if (ovPanelOff("hil-queue")) {
            qList.replaceChildren(drEditionOffNote("승인 대기열 화면"));
            return;
          }
          const hilData = await fetchDrawerLazyJson("/api/v1/operations/hil-queue?limit=100", signal);
          if (reqId !== drawerRichReqSeq) return;
          const allItems = hilData && Array.isArray(hilData.items) ? hilData.items : [];
          const hItems = allItems.filter((it) => String(it.status || "").toLowerCase() === "pending" && it.expired !== true);
          const queueTotal = typeof hilData?.total_count === "number" ? hilData.total_count : (typeof hilData?.count === "number" ? hilData.count : null);
          if (queueTotal !== null) {
            // The list ends at 100 requests, so the expired ones are counted only when it is complete.
            const expired = allItems.length >= queueTotal ? allItems.filter((it) => it.expired === true || String(it.status || "").toLowerCase() === "expired").length : null;
            const next = figures(expired, queueTotal);
            strip.replaceWith(next);
            strip = next;
          }
          if (hItems.length > 5) drSetSectionCount(sQueue, `${hItems.length}건 중 5건`);
          if (hItems.length) {
            const frag = document.createDocumentFragment();
            hItems.slice(0, 5).forEach((it) => {
              const actKo = ovHumanize.remediationAction(it.action_type || "");
              const target = ovPointTarget({ resource_ref: it.target_resource_ref }, null);
              const name = target?.name || ovHumanize.shortResource(String(it.target_resource_ref || "").split("/").pop() || "") || "대상 리소스";
              const why = opsReasonKo(it.approval_context?.reason) || opsRuleNameKo(it.rule_id);
              const expRaw = (it.approval_context && it.approval_context.expires_at) || it.expires_at || "";
              frag.appendChild(drItemLink({
                icon: window.fdaiResolveAzureIcon(target?.type || "", name),
                title: actKo || opsRuleNameKo(it.rule_id) || "승인 요청",
                sub: [name, why].filter(Boolean).join(" · "),
                subTail: expRaw ? `만료 ${ovHumanize.timestamp(expRaw)}` : "",
                badge: ovHumanize.severity(it.severity || "low"),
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
          const sGuard = drSection("확인이 필요한 안전 점검", "", {
            dotColor: "var(--sig-sre)",
            moreHref: "/overview/control-assurance",
            moreLabel: "전체 보기",
          });
          const gList = createEl("div", "ov-dr-list");
          gList.appendChild(drLoading("안전 가드 평가 현황을 불러오는 중"));
          sGuard.appendChild(gList);
          rich.appendChild(sGuard);

          const sSum = drSection("FDAI가 일한 방식");
          sSum.appendChild(drStatGrid([
            ["지켜보기만 함", `${shPct.toFixed(0)}%`],
            ["직접 실행함", `${enPct.toFixed(0)}%`],
            ["안전 규칙을 벗어난 실행", `${fmtNum(posture.policy_escape_count)}건`],
            ["AI 없이 정해진 규칙으로 판단", `${fmtNum(t0Cnt)}건`],
            ["정책과 리소스 관계까지 확인", `${fmtNum(t1Cnt)}건`],
            ["AI가 추가로 검토", `${fmtNum(t2Cnt)}건`],
          ], { layout: "rows" }));
          rich.appendChild(sSum);

          rich.appendChild(drActionsSection([
            { label: "확인하지 못한 항목의 데이터 연결하기", href: "/settings/integrations" },
            { label: "직접 실행으로 바꿔도 되는지 검토하기", href: "/governance/promotion-gates" },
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
          if (guards.length) drSetSectionCount(sGuard, `확인 필요 ${attentionGuards.length}건 · 정상 ${passCnt}건`);
          if (attentionGuards.length) {
            const frag = document.createDocumentFragment();
            attentionGuards.forEach((g) => {
              const isUnm = g.status !== "fail" && g.status !== "warn";
              const bdg = isUnm ? ovCtrlTx(OV_CTRL_STATES[ovCtrlStateOf(g)].ko, OV_CTRL_STATES[ovCtrlStateOf(g)].en) : (g.status === "fail" ? "위반" : "주의");
              const tone = isUnm ? "neutral" : (g.status === "fail" ? "sec" : "sre");
              frag.appendChild(drItemLink({
                icon: "/azure-icons/monitor.svg",
                title: ovCtrlName(g) || g.code,
                sub: ovCtrlDetail(g) || g.threshold || "",
                badge: bdg,
                tone,
                href: ovBuildItemUrl("control-assurance", `guard:${g.code || ""}`),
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

        // B-1 & B-2: Scatter Point Event
        const isChartProxy = triggerEl.id === "ovGlDrawerProxy";
        if (isChartProxy || triggerEl.classList.contains("scatter-pt")) {
          const pts = Array.isArray(d.scatter_points) ? d.scatter_points : [];
          // The live pulse adds points that the last dashboard snapshot does not hold yet.
          const pt = pts.find((p) => String(p.id || "") === itemId) || (isChartProxy ? triggerEl.ovPoint : null);
          if (pt && ovIsViolationPoint(pt) && !ovIsSignalPoint(pt)) {
            const reading = readPointExtras(pt, signal);
            const target = pt.resource_ref ? null : ovPointTarget(pt, await reading);
            if (reqId !== drawerRichReqSeq) return;
            const finding = ovFindingFromPoint(target ? { ...pt, resource_ref: target.ref, resource_name: target.name, resource_type: target.type } : pt);
            // Without a resource on the point, only the same flow is known to be the same resource.
            const sameSubject = pt.resource_ref
              ? (p) => ovRefKey(p.resource_ref) === ovRefKey(pt.resource_ref)
              : (p) => p.correlation_id === pt.correlation_id;
            const detections = pts
              .filter((p) => ovIsViolationPoint(p) && p.rule_id === pt.rule_id && sameSubject(p))
              .sort((x, y) => Number(y.recorded_epoch_ms || 0) - Number(x.recorded_epoch_ms || 0))
              .map((p) => ovHumanize.localClock(p.recorded_epoch_ms));
            syncDrawerAskChatPrompt(triggerEl, panelId, itemId, ovFindingLeadKo(finding));
            const mounted = mountFindingDrawer(rich, finding, { reqId, signal, detections });
            const extras = await reading;
            if (reqId === drawerRichReqSeq) addPointFlow(rich, pt, extras, pts);
            await mounted;
            return;
          }
          if (pt) {
            await mountPointDrawer(rich, pt, { reqId, signal, points: pts, syncChat: (text) => syncDrawerAskChatPrompt(triggerEl, panelId, itemId, text) });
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
            if (headNote && matchedObs.incident_number) headNote.textContent = `상세 내용 · ${matchedObs.incident_number}`;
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

      document.addEventListener("click", (ev) => {
        if (!(ev.target instanceof Element)) return;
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
      /* R057: Precision AI chat context injection when clicking any [data-open-chat-context] button */
      function buildOverviewChatContextPrompt(triggerBtn) {
        const panelId = resolveActivePanelId();
        const panelEl = document.querySelector(`.panel-view[data-panel-id="${panelId}"]`);
        const panelTitle = panelEl?.getAttribute("data-panel-title") || panelId;
        const scopeLabel = resState.sub && resState.sub !== "all"
          ? `구독 ${ovHumanize.shortSub(resState.sub)}`
          : "전체 구독";
        const modeLabel = "실시간 기록";
        const selItem = ovGetSelectedItem();

        if (panelId === "resources") {
          return `[${panelTitle} · ${scopeLabel}] 문제가 있는 리소스와 그 원인을 요약하고, 무엇부터 확인하면 좋을지 알려 줘.`;
        }
        if (panelId === "operating-outcomes") {
          return `[${panelTitle} · ${ovPeriodLabelKo(outPeriod)} · ${scopeLabel}] 규칙 위반이 많은 항목과 승인 요청을 요약하고, 무엇부터 고치면 좋을지 알려 줘.`;
        }
        if (panelId === "control-assurance") {
          return `[${panelTitle} · ${scopeLabel}] 지켜지지 않은 안전 기준과 승인을 기다리는 조치를 요약하고, 무엇부터 확인하면 좋을지 알려 줘.`;
        }
        if (panelId === "verticals") {
          return `[${panelTitle} · ${ovPeriodLabelKo(outPeriod)} · 선택 영역: ${activeVerticalKey}] 운영 안정성, 보안 · 변경 안전, 비용 관리 영역의 결과를 비교하고, 무엇부터 확인하면 좋을지 알려 줘.`;
        }
        if (panelId === "cost-governance") {
          return `[${panelTitle} · ${scopeLabel} · 보기: ${activeCostSurface}] 이번 달 Azure 비용과 평소보다 늘어난 항목을 요약하고, 줄일 수 있는 비용이 있는지 알려 줘.`;
        }
        if (panelId === "llm-cost") {
          return `[${panelTitle} · ${ovPeriodLabelKo(activeLlmRange)} · ${scopeLabel}] AI를 어디에 얼마나 썼는지, 비용을 줄일 방법이 있는지 설명해 줘.`;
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
        ".ov-dr-stat-val",
        ".ov-dr-item-title",
        ".ov-dr-item-sub",
        ".ov-res-chip-name",
        ".ov-res-chip-meta",
        ".ov-hex-tile-name",
        ".ov-res-band > summary.ov-res-band-head .ov-icon-row > span",
        ".decision-ticker .ticker-text",
        "#tbl-dashboard td.cell-strong .ov-icon-row > span",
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
            syncOverviewEllipsisTooltips(document.getElementById("ovDashAdvisorSlot") || document);
            syncOverviewEllipsisTooltips(document.getElementById("fdaiDrawerBackdrop") || document);
          });
        };
        const ovTipObserver = new MutationObserver(scheduleTipSync);
        ["ovDashAdvisorSlot", "fdaiDrawerBackdrop"].forEach((id) => {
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
          const nextWin = btn.getAttribute("data-chart-win") || DASH_DEFAULT_WINDOW;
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
            window.FdaiUrlState.set({ window: activeDashWindow !== DASH_DEFAULT_WINDOW ? activeDashWindow : null }, { push: changed });
          }
          ovScatterGl.resetZoom();
          window.requestAnimationFrame(() => {
            const winKo = ovPeriodLabelKo(activeDashWindow).replace(/^최근\s*/, "");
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
      /* R074 / R075 / R076: Inline retry */
      document.getElementById("ovLiveRetryBtn")?.addEventListener("click", async (ev) => {
        const btn = ev.currentTarget;
        hideOvErrorCallout();
        await hydrateActivePanel(undefined, { force: true });
        flashBtnFeedback(btn, "재시도 완료 ✓", 1400);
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
      /* R089: Motion-safe scroll behavior helper */
      function ovScrollBehavior() {
        if (document.documentElement.getAttribute("data-reduced-motion") === "true") return "auto";
        if (window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches) return "auto";
        return "smooth";
      }

      /* R085: Sync SVG & WebGL chart styles immediately on light <-> dark theme changes */
      (() => {
        const refreshThemeSvgs = () => {
          clearSvgRenderSig(document.getElementById("ovScatterSvg"));
          ovScatterGl.refreshPalette();
          if (resolveActivePanelId() === "dashboard") {
            ovScatterGl.renderAll(true);
          }
          const p = resolveActivePanelId();
          if (p === "dashboard" && liveDashData) applyLiveDashboard(liveDashData);
          else if (p === "resources" && liveResState.active) renderResourceViews();
          else if (p === "operating-outcomes" && liveOutData) applyLiveOutcomes(liveOutData);
          else if (p === "llm-cost" && liveLlmData) applyLiveLlmCost(liveLlmData);
          else if (p === "control-assurance" && liveCtrlData) applyLiveControlAssurance(liveCtrlData);
          else if (p === "verticals" && liveVertData) applyLiveVerticals(liveVertData);
          else if (p === "cost-governance" && liveCostData) applyLiveCostGovernance(liveCostData);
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
        if (activePanel === "dashboard") {
          const rawWin = (sp.get("window") || "").trim();
          const nextWin = ["15m", "1h", "24h", "7d", "30d"].includes(rawWin) ? rawWin : (resetMissing ? DASH_DEFAULT_WINDOW : null);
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
          const nextChart = ["scatter", "domain"].includes(rawChart) ? rawChart : (resetMissing ? "scatter" : null);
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
          renderResourceViews();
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
          if (liveOutData) applyLiveOutcomes(liveOutData);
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
          const nextVert = OV_VERT_KEYS.includes(rawVert) ? rawVert : (resetMissing ? "resilience" : null);
          if (nextVert) activeVerticalKey = nextVert;
          const pick = (raw, allowed, fallback) => (allowed.includes(raw) ? raw : resetMissing ? fallback : undefined);
          ovVertSetView({ domain: pick((sp.get("vdom") || "").trim(), ["all", "ops", "security", "cost"], "all"), sort: pick((sp.get("vsort") || "").trim(), ["risk", "name"], "risk") }, true);
        }

        // 6. Cost Governance: ?tab= (or ?surface=), ?budget=
        if (activePanel === "cost-governance") {
          const rawTab = (sp.get("tab") || sp.get("surface") || "").trim();
          const nextTab = ["overview", "efficiency", "cases", "outcomes"].includes(rawTab) ? rawTab : (resetMissing ? "overview" : null);
          if (nextTab && activeCostSurface !== nextTab) {
            activeCostSurface = nextTab;
            changed = true;
          }
          const rawBudget = (sp.get("budget") || "").trim();
          const nextBudget = rawBudget || (resetMissing ? "all" : null);
          if (nextBudget && activeCostBudget !== nextBudget) {
            activeCostBudget = nextBudget;
            changed = true;
          }
          ovCostDrawChrome();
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
        }

        return { changed };
      }

      window.addEventListener("hashchange", () => window.requestAnimationFrame(() => {
        const syncAll = syncOverviewViewStateFromUrl({ resetMissing: false });
        hydrateActivePanel(undefined, { force: syncAll.changed });
      }));
      /* R060: Restore panel, URL query filters & ?item= selection cleanly on popstate and fdai:selectionchange */
      function syncSelectionOnHistoryChange() {
        lastAppliedDeepLinkKey = "";
        const activePanel = resolveActivePanelId();
        const item = ovGetSelectedItem();
        if (!item) {
          const bd = document.getElementById("fdaiDrawerBackdrop");
          if (bd && !bd.hidden) {
            document.getElementById("fdaiDrawerClose")?.click();
          }
          return;
        }
        applyDeepLinkSelection(activePanel);
      }
      window.addEventListener("fdai:selectionchange", () => {
        window.requestAnimationFrame(() => syncSelectionOnHistoryChange());
      });
      window.addEventListener("popstate", () => {
        lastAppliedDeepLinkKey = "";
        window.requestAnimationFrame(() => {
          const syncAll = syncOverviewViewStateFromUrl({ resetMissing: true });
          hydrateActivePanel(undefined, { force: syncAll.changed });
          syncSelectionOnHistoryChange();
        });
      });

      /* URL = View State: authoritative URL query restoration on initial load (overrides stale session prefs) */
      syncOverviewViewStateFromUrl({ resetMissing: true });

      /* Initial render: every panel starts as not measured */
      ovTickerEngine.init();
      applyAllPanelsLiveReset("실제 운영 데이터 연결 확인 중...");
      /* C100-026 + W2-025: Keyboard (Enter/Space) drilldown for dashboard KPI cards & control-assurance guard rows */
      document.querySelectorAll('.panel-view[data-panel-id="dashboard"] .kpi-card').forEach((card) => {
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
            if (!document.hidden && !isOverviewChatActive()) {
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
          hydrateActivePanel();
        });
      });
    })();
