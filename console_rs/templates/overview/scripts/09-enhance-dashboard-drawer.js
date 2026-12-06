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

        /* R052: Unified 5-block standard drawer for all non-dashboard overview panels */
        if (!isDash && !isCtrlGuard) {
          const panelTitle = panelEl?.getAttribute("data-panel-title") || "전체 현황";
          const tone = triggerEl.getAttribute("data-drawer-tone") || "live";
          const badgeTxt = triggerEl.getAttribute("data-drawer-badge") || (isLive ? "실시간 기준" : "모의 표본");
          const rawHref = (triggerEl.getAttribute("data-drawer-href") || "").trim();
          const rawHrefLabel = (triggerEl.getAttribute("data-drawer-href-label") || "관련 화면 열기 →").trim();
          const scopeText = resState.sub && resState.sub !== "all" ? ovHumanize.shortSub(resState.sub) : "전체 구독";

          const sScope = drSection(`${panelTitle} · 근거 및 경계`, badgeTxt);
          sScope.appendChild(drStatGrid([
            ["활성 스코프", scopeText],
            ["데이터 모드", isLive ? "실시간 운영 기록 (Live)" : "모의 시연 표본 (Sample)"],
            ["고유 식별자", itemId || "패널 요약"],
          ]));
          rich.appendChild(sScope);

          /* The fixed safeguard pills repeated on every item; one quiet boundary line replaces them. */
          const toneNote = tone === "sec" ? " · 보안 우선 검토" : tone === "sre" ? " · 안정성 주의" : "";
          rich.appendChild(drBoundaryNote(
            `조회 전용 · 미측정 값은 0으로 대체하지 않습니다${itemId ? " · 공유 링크로 현재 항목을 바로 복원할 수 있습니다" : ""}${toneNote}`
          ));

          const journeyActs = [];
          /* The trigger's own link (rawHref) is the footer jump; drActionsSection promotes it to the primary action. */
          if (panelId === "resources" && itemId) {
            journeyActs.push({ label: "온톨로지 관계도에서 의존성 확인", href: ovBuildItemUrl("ontology", itemId) });
            journeyActs.push({ label: "감사 기록에서 리소스 이력 조회", href: ovBuildItemUrl("audit", itemId) });
          } else if (panelId === "operating-outcomes") {
            journeyActs.push({ label: "운영 규칙 카탈로그에서 조치 권한 조정", href: itemId.startsWith("rule:") ? ovBuildItemUrl("rules", itemId.slice(5)) : "/governance/rules" });
            journeyActs.push({ label: "감사 기록에서 규칙 실행 이력 확인", href: ovBuildItemUrl("audit", itemId || "") });
          } else if (panelId === "verticals") {
            journeyActs.push({ label: "장애 대응 화면에서 연관 이슈 확인", href: "/operations/incidents" });
            journeyActs.push({ label: "자동화 적용 심사 게이트 보기", href: "/governance/promotion-gates" });
          } else if (panelId === "cost-governance") {
            journeyActs.push({ label: "승인 대기열에서 절감 초안 검토", href: "/operations/hil-queue" });
            journeyActs.push({ label: "비용 수집기 연동 상태 확인", href: "/settings/integrations" });
          } else if (panelId === "llm-cost") {
            journeyActs.push({ label: "AI 모델 라우팅 · 예산 설정 열기", href: "/settings/models" });
            journeyActs.push({ label: "감사 기록에서 호출 이력 확인", href: ovBuildItemUrl("audit", itemId || "") });
          } else {
            journeyActs.push({ label: "감사 기록에서 근거 원문 확인", href: ovBuildItemUrl("audit", itemId || "") });
          }
          const dedupActs = [];
          const seenHref = new Set();
          journeyActs.forEach((a) => {
            if (a && a.href && !seenHref.has(a.href)) {
              seenHref.add(a.href);
              dedupActs.push(a);
            }
          });
          if (dedupActs.length || rawHref) {
            rich.appendChild(drActionsSection(dedupActs));
          }
          mountRichDrawerSlot(rich, false);
          return;
        }

        // Control-Assurance 6-guard rich drawer (5-block visual breakdown)
        if (isCtrlGuard) {
          const badgeTxt = triggerEl.getAttribute("data-drawer-badge") || "실측 평가";
          const tone = triggerEl.getAttribute("data-drawer-tone") || "live";
          const pctMatch = badgeTxt.match(/(\d+(?:\.\d+)?)%/);
          const pctVal = pctMatch ? Number(pctMatch[1]) : (tone === "live" ? 100 : 0);
          const color = tone === "sec" ? "var(--sig-sec)" : tone === "sre" ? "var(--sig-sre)" : tone === "live" ? "var(--sig-live)" : "var(--sig-auto)";
          const s1 = drSection("가드 달성률 · 안전 임계 대조", badgeTxt);
          s1.appendChild(drBar([
            { pct: pctVal, color, label: `현재 관측 ${pctMatch ? pctVal.toFixed(1) + "%" : badgeTxt}` },
            { pct: Math.max(0, 100 - pctVal), color: "var(--cs-hairline)", label: "여유 / 미측정 구간" },
          ]));
          const metas = triggerEl.querySelectorAll(".ov-guard-meta span");
          s1.appendChild(drStatGrid([
            ["평가 상태", badgeTxt],
            ["안전 임계치", metas[1] ? metas[1].textContent.replace(/^(?:임계치|Threshold):\s*/i, "") : "엄격 기준 적용"],
            ["관측 근거", metas[0] ? metas[0].textContent.replace(/^(?:관측값|Observed):\s*/i, "") : "운영 이력 실측"],
            ["안전 불변식", "위반 허용치 0 · 즉시 회수 활성"],
          ]));
          rich.appendChild(s1);
          rich.appendChild(drCheckPills("연계 안전장치", [
            { label: "결정론적 가드 상시 평가", color: "var(--sig-live)" },
            { label: "즉시 회수(Recall) 최우선", color: "var(--sig-live)" },
            { label: "운영 이력 2단계 기록", color: "var(--sig-auto)" },
          ]));
          const guardItem = (triggerEl.getAttribute("data-drawer-item-id") || "").trim();
          const guardAuditHref = ovBuildItemUrl("audit", guardItem || "");
          const guardRulesHref = ovBuildItemUrl("rules", guardItem || "");
          rich.appendChild(drActionsSection([
            { label: "운영 규칙 정책에서 가드 기준 확인", href: guardRulesHref },
            { label: "운영 이력에서 가드 평가 근거 확인", href: guardAuditHref },
            { label: "자동화 승격 심사 게이트 검토", href: "/governance/promotion-gates" },
          ]));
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
                else if (window.fdaiV4DataMode && typeof window.fdaiV4DataMode.set === "function") {
                  window.fdaiV4DataMode.set("live");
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
          const dashUrl = `/api/v4/overview/dashboard?subscription=${encodeURIComponent(resState.sub || "all")}&window=${encodeURIComponent(activeDashWindow || "15m")}`;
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
        const scopes = Array.isArray(d.scope_options) ? d.scope_options : [];
        const hilPendingEff = (typeof sig.hil_pending === "number" && sig.hil_pending > 0)
          ? sig.hil_pending
          : ((typeof sig.hil_requested_total === "number" && sig.hil_requested_total > 0)
              ? Math.max(0, sig.hil_requested_total - Number(sig.hil_timeout_total || 0))
              : (typeof sig.hil_pending === "number" ? sig.hil_pending : 0));
        const analyzerEff = Math.max(
          Number(sig.analyzer_findings_count || 0),
          obs.filter((o) => o && (o.assessed_by || o.deep_link_panel === "audit")).length
        );

        // A-1: Observed Azure Resources KPI
        if (itemId === "kpi:resources") {
          const cov = typeof d.coverage_pct === "number" ? d.coverage_pct : 0;
          const failedCnt = Number(d.failed_resources || 0);
          const stoppedCnt = Number(d.stopped_resources || 0);
          const unobsCnt = Number(d.unobserved_resources || 0);
          const failedSamples = Array.isArray(d.failed_resource_samples) ? d.failed_resource_samples : [];
          syncDrawerAskChatPrompt(
            triggerEl,
            panelId,
            itemId,
            `관측 커버리지 ${cov.toFixed(1)}% · 전체 온톨로지 ${fmtNum(d.observed_resources)}개 · Azure 실리소스 ${fmtNum(d.azure_resources)}개 · 실패 ${fmtNum(failedCnt)}건 · 중지 ${fmtNum(stoppedCnt)}건 · 미수집 ${fmtNum(unobsCnt)}건`
          );
          const unobsPct = Math.max(0, 100 - cov);
          const sCov = drSection("관측 커버리지 분포", `${cov.toFixed(1)}%`);
          sCov.appendChild(drBar([
            { pct: cov, color: "var(--sig-live)", label: `수집 완료 ${cov.toFixed(1)}%` },
            { pct: unobsPct, color: "var(--sig-auto)", label: `상태 미수집 ${unobsPct.toFixed(1)}%` },
          ]));
          sCov.appendChild(drStatGrid([
            ["전체 온톨로지", `${fmtNum(d.observed_resources)}개`],
            ["Azure 실리소스", `${fmtNum(d.azure_resources)}개`],
            ["온톨로지 관계 링크", `${fmtNum(d.ontology_links_total)}개`],
            ["실패 · 중지 · 미수집", `실패 ${fmtNum(failedCnt)}건 · 중지 ${fmtNum(stoppedCnt)}건 · 미수집 ${fmtNum(unobsCnt)}건`],
          ]));
          rich.appendChild(sCov);

          if (failedCnt > 0 || failedSamples.length > 0) {
            const sFail = drSection("프로비저닝 실패 리소스 (실측)", `${fmtNum(failedCnt || failedSamples.length)}건`);
            const fList = createEl("div", "ov-dr-list");
            failedSamples.slice(0, 6).forEach((fr) => {
              const rgSuffix = fr.resource_group ? ` (${fr.resource_group})` : "";
              fList.appendChild(drItemLink({
                icon: "/azure-icons/monitor.svg",
                title: `${fr.name || fr.id}${rgSuffix}`,
                sub: `${ovHumanize.resourceType(fr.resource_type || "")} · 상태: ${fr.provisioning_state || "failed"}`,
                badge: "실패",
                tone: "sre",
                href: ovBuildItemUrl("resources", fr.id || "", { status: "failed" }),
              }));
            });
            if (!failedSamples.length) {
              fList.appendChild(createEl("div", "ov-dr-loading", `실패 상태 리소스 ${fmtNum(failedCnt)}건이 감지되었습니다.`));
            }
            sFail.appendChild(fList);
            rich.appendChild(sFail);
          }

          if (scopes.length) {
            const sTop = drSection("리소스 밀집 상위 그룹", `상위 ${Math.min(4, scopes.length)}개`);
            const list = createEl("div", "ov-dr-list");
            const azDen = Math.max(1, Number(d.azure_resources || 1));
            scopes.slice(0, 4).forEach((sc) => {
              const share = ((Number(sc.count || 0) / azDen) * 100).toFixed(1);
              list.appendChild(drItemLink({
                icon: "/azure-icons/resource-groups.svg",
                title: sc.id,
                sub: `Azure 리소스 중 ${share}% 차지 · 클릭 시 리소스 맵 필터`,
                badge: `${fmtNum(sc.count)}개`,
                tone: "live",
                href: ovBuildItemUrl("resources", "", { sub: sc.id }),
              }));
            });
            sTop.appendChild(list);
            rich.appendChild(sTop);
          }

          const sUnobs = drSection("상태 미수집 우선 복구 대상 (Top 3)", unobsCnt > 0 ? "실측 조회" : "0건");
          const unobsList = createEl("div", "ov-dr-list");
          if (unobsCnt > 0) {
            unobsList.appendChild(drLoading("상태 미수집 리소스 상위 항목을 불러오는 중"));
          } else {
            unobsList.appendChild(createEl("div", "ov-dr-loading", "현재 상태 미수집 리소스가 없습니다 (Azure 리소스 속성 100% 수집 완료)."));
          }
          sUnobs.appendChild(unobsList);
          rich.appendChild(sUnobs);

          const resActs = [];
          if (failedCnt > 0) {
            resActs.push({ label: `실패 ${fmtNum(failedCnt)}건 바로 보기`, href: "/overview/resources?status=failed" });
          }
          if (stoppedCnt > 0) {
            resActs.push({ label: `중지 · 비활성 ${fmtNum(stoppedCnt)}건 보기`, href: "/overview/resources?status=stopped" });
          }
          if (unobsCnt > 0) {
            resActs.push({ label: `상태 미수집 ${fmtNum(unobsCnt)}개 리소스만 필터링해 원인 확인`, href: "/overview/resources?status=uncollected" });
          }
          resActs.push({ label: "진단 로그 · 수집기 연동 상태 점검", href: "/settings/environment" });
          rich.appendChild(drActionsSection(resActs));
          mountRichDrawerSlot(rich, false);

          if (unobsCnt > 0) {
            const unobsData = await fetchDrawerLazyJson("/api/v4/overview/resources?status=uncollected&limit=3", signal);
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
              unobsList.replaceChildren(createEl("div", "ov-dr-loading", "현재 상태 미수집 리소스가 없거나 조회할 수 없습니다."));
            }
          }
          return;
        }

        // A-2: Detected Risks KPI
        if (itemId === "kpi:risks") {
          syncDrawerAskChatPrompt(
            triggerEl,
            panelId,
            itemId,
            `진행 인시던트 ${fmtNum(sig.active_incidents)}건(누적 ${fmtNum(sig.total_incidents)}건) · 코드 보안 이슈 ${fmtNum(sig.code_security_issues)}건 · 분석기 감지 ${fmtNum(analyzerEff)}건 · 정책 위반 ${fmtNum(posture.policy_escape_count)}건`
          );
          const sStat = drSection("리스크 유형별 현황", "실측 통합");
          sStat.appendChild(drStatGrid([
            ["진행 중 인시던트", `${fmtNum(sig.active_incidents)}건 (누적 ${fmtNum(sig.total_incidents)}건)`],
            ["코드 보안 이슈", `${fmtNum(sig.code_security_issues)}건`],
            ["분석기 감지 기록", `${fmtNum(analyzerEff)}건`],
            ["안전 정책 위반", `${fmtNum(posture.policy_escape_count)}건 (허용치 0)`],
          ]));
          rich.appendChild(sStat);

          if (obs.length) {
            const sObs = drSection("지금 확인해야 할 운영 리스크", `상위 ${Math.min(3, obs.length)}건`);
            const list = createEl("div", "ov-dr-list");
            obs.slice(0, 3).forEach((o) => {
              const titleTxt = o.deep_link_panel === "incidents"
                ? `${ovHumanize.severity(o.raw_severity || "high")} 인시던트 · ${o.status || "진행 중"}`
                : `${o.target || o.id} · ${o.badge_label || "이상 감지"}`;
              list.appendChild(drItemLink({
                icon: o.icon || "/azure-icons/monitor.svg",
                title: titleTxt,
                sub: `${o.category || "관측"} · ${ovHumanize.timestamp(o.observed_at)}`,
                badge: o.badge_label || o.status || "관측",
                tone: o.tone || "sre",
                href: ovBuildItemUrl(o.deep_link_panel || "incidents", o.deep_link_item || o.id || ""),
              }));
            });
            sObs.appendChild(list);
            rich.appendChild(sObs);
          }

          const sSec = drSection("코드 보안 취약점 최우선 항목 (Top 3)", "실측 조회");
          const secBox = createEl("div", "ov-dr-list");
          secBox.appendChild(drLoading("보안 스캔 심각도 분포와 최우선 CVE를 불러오는 중"));
          sSec.appendChild(secBox);
          rich.appendChild(sSec);

          rich.appendChild(drActionsSection([
            { label: "진행 중인 인시던트 원인(RCA) 및 대응 이력 확인", href: "/operations/incidents" },
            { label: "코드 보안 취약점 치명 · 높음 항목 우선 분류", href: "/operations/code-security" },
          ]));
          mountRichDrawerSlot(rich, false);

          const secData = await fetchDrawerLazyJson("/api/v4/operations/security", signal);
          if (reqId !== drawerRichReqSeq) return;
          const issues = secData && Array.isArray(secData.code_security_issues) ? secData.code_security_issues : [];
          if (issues.length) {
            const counts = { critical: 0, high: 0, medium: 0, low: 0 };
            issues.forEach((it) => {
              const sv = String(it.severity || "low").toLowerCase();
              if (counts[sv] != null) counts[sv] += 1;
            });
            const totI = Math.max(1, issues.length);
            const frag = document.createDocumentFragment();
            frag.appendChild(drBar([
              { pct: (counts.critical / totI) * 100, color: "var(--sig-sec)", label: `치명 ${counts.critical}` },
              { pct: (counts.high / totI) * 100, color: "var(--sig-sre)", label: `높음 ${counts.high}` },
              { pct: (counts.medium / totI) * 100, color: "var(--sig-human)", label: `보통 ${counts.medium}` },
              { pct: (counts.low / totI) * 100, color: "var(--sig-auto)", label: `낮음 ${counts.low}` },
            ]));
            issues.slice(0, 3).forEach((it) => {
              const cve = Array.isArray(it.advisory_ids) && it.advisory_ids.length ? it.advisory_ids[0] : it.issue_id;
              const scanner = Array.isArray(it.producers) && it.producers.length ? it.producers.join(", ") : "보안 스캐너";
              const sevKo = ovHumanize.severity(it.severity || "medium");
              frag.appendChild(drItemLink({
                icon: "/azure-icons/key-vault.svg",
                title: `${cve} · ${it.repo || "저장소"}`,
                sub: `${scanner} 탐지 · ${it.priority || "우선순위"} · 조치 기한 ${it.due_days || "-"}일`,
                badge: sevKo,
                tone: it.severity === "critical" ? "sec" : "sre",
                href: ovBuildItemUrl("code-security", it.issue_id || cve),
              }));
            });
            secBox.replaceChildren(frag);
          } else {
            secBox.replaceChildren(createEl("div", "ov-dr-loading", "현재 상세 코드 보안 이슈 목록이 없습니다."));
          }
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
          const apprN = Number(byOut.approval || 0);
          const defN = Number(byOut.deferred || 0);
          const sumN = Math.max(1, autoN + apprN + defN);
          const sPath = drSection("제어 판단 경로 분포", `총 ${sumN.toLocaleString()}건`);
          sPath.appendChild(drBar([
            { pct: (autoN / sumN) * 100, color: "var(--sig-live)", label: `자동 준수 ${autoN}건 (${Math.round((autoN / sumN) * 100)}%)` },
            { pct: (apprN / sumN) * 100, color: "var(--sig-human)", label: `승인 요청 ${apprN}건 (${Math.round((apprN / sumN) * 100)}%)` },
            { pct: (defN / sumN) * 100, color: "var(--sig-auto)", label: `검토 보류 ${defN}건 (${Math.round((defN / sumN) * 100)}%)` },
          ]));
          const pendingGrid = drStatGrid([
            ["승인 대기 추정", `${fmtNum(hilPendingEff)}건`],
            ["누적 승인 요청", `${fmtNum(sig.hil_requested_total)}건`],
            ["응답 시간 만료", `${fmtNum(sig.hil_timeout_total)}건`],
            ["자동 준수 완료", `${autoN.toLocaleString()}건`],
          ]);
          sPath.appendChild(pendingGrid);
          rich.appendChild(sPath);

          const sQueue = drSection("대기 중인 승인 요청 미리보기 (Top 4)", "실측 조회");
          const qList = createEl("div", "ov-dr-list");
          qList.appendChild(drLoading("실제 승인 대기열 항목을 불러오는 중"));
          sQueue.appendChild(qList);
          rich.appendChild(sQueue);

          const actionsWrap = drActionsSection([
            { label: `대기 중인 ${fmtNum(hilPendingEff)}건 승인 요청 검토 및 결정`, href: "/operations/hil-queue" },
            { label: "반복 승인 규칙의 자동화 승격 심사 검토", href: "/governance/promotion-gates" },
          ]);
          rich.appendChild(actionsWrap);
          mountRichDrawerSlot(rich, false);

          const hilData = await fetchDrawerLazyJson("/api/v4/operations/hil-queue?limit=4", signal);
          if (reqId !== drawerRichReqSeq) return;
          const hItems = hilData && Array.isArray(hilData.items) ? hilData.items : [];
          const queueTotal = hilData && typeof hilData.total_count === "number"
            ? hilData.total_count
            : (hilData && typeof hilData.count === "number" ? hilData.count : hItems.length);
          if (queueTotal > 0) {
            const headMeta = sQueue.querySelector(".ov-dr-sec-head .cell-mono");
            if (headMeta) headMeta.textContent = `대기열 ${queueTotal.toLocaleString()}건 중 상위 ${Math.min(4, hItems.length)}건`;
            if (hilPendingEff <= 0) {
              const firstStatVal = pendingGrid.querySelector(".ov-dr-stat-val");
              if (firstStatVal) firstStatVal.textContent = `${queueTotal.toLocaleString()}건`;
              const firstAct = actionsWrap.querySelector(".ov-dr-action");
              if (firstAct) firstAct.textContent = `대기 중인 ${queueTotal.toLocaleString()}건 승인 요청 검토 및 결정`;
            }
          }
          if (hItems.length) {
            const frag = document.createDocumentFragment();
            hItems.slice(0, 4).forEach((it) => {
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
              frag.appendChild(drItemLink({
                icon: "/azure-icons/virtual-machine.svg",
                title: ruleKo || actKo || ctxSum || "승인 요청",
                sub: ctxSum || `대상: ${resShort} · 조치: ${actKo || "승인 검토"}`,
                badge: `${stKo} · ${sevKo}`,
                tone: it.severity === "critical" || it.severity === "high" ? "sec" : "human",
                href: ovBuildItemUrl("hil-queue", it.approval_id || it.correlation_id || ""),
              }));
            });
            qList.replaceChildren(frag);
          } else {
            qList.replaceChildren(createEl("div", "ov-dr-loading", "현재 대기 중인 승인 요청 항목이 없습니다."));
          }
          return;
        }

        // A-4: Governance Maintenance KPI
        if (itemId === "kpi:governance") {
          const shPct = typeof posture.shadow_share === "number" ? posture.shadow_share * 100 : 100;
          const enPctPrompt = typeof posture.enforce_share === "number" ? posture.enforce_share * 100 : 0;
          syncDrawerAskChatPrompt(
            triggerEl,
            panelId,
            itemId,
            `관찰 ${shPct.toFixed(1)}% · 실행 ${enPctPrompt.toFixed(1)}% · 정책 위반 ${fmtNum(posture.policy_escape_count)}건 · 활성 규칙 ${fmtNum(d.active_rules_count)}개 · 감사 기록 ${fmtNum(posture.event_count)}건`
          );
          const enPct = typeof posture.enforce_share === "number" ? posture.enforce_share * 100 : 0;
          const t0Cnt = typeof byTier.T0 === "number" ? byTier.T0 : (typeof byTier.t0 === "number" ? byTier.t0 : 0);
          const t1Cnt = typeof byTier.T1 === "number" ? byTier.T1 : (typeof byTier.t1 === "number" ? byTier.t1 : 0);
          const t2Cnt = typeof byTier.T2 === "number" ? byTier.T2 : (typeof byTier.t2 === "number" ? byTier.t2 : 0);
          const sMat = drSection("자율성 성숙도 & AI 호출 절감", `감사 ${fmtNum(posture.event_count)}건`);
          sMat.appendChild(drBar([
            { pct: shPct, color: "var(--sig-auto)", label: `관찰(Shadow) ${shPct.toFixed(1)}%` },
            { pct: enPct, color: "var(--sig-live)", label: `실행(Enforce) ${enPct.toFixed(1)}%` },
          ]));
          sMat.appendChild(drStatGrid([
            ["안전 정책 위반", `${fmtNum(posture.policy_escape_count)}건 (허용치 0)`],
            ["활성 운영 규칙", `${fmtNum(d.active_rules_count)}개`],
            ["T0 무토큰 / T1 경량", `T0 ${fmtNum(t0Cnt)} · T1 ${fmtNum(t1Cnt)}`],
            ["T2 심층 추론 호출", `${fmtNum(t2Cnt)}건`],
          ]));
          rich.appendChild(sMat);

          const sGuard = drSection("6대 결정론적 안전 가드 요약", "실측 조회");
          const gList = createEl("div", "ov-dr-list");
          gList.appendChild(drLoading("6대 안전 가드 평가 현황을 불러오는 중"));
          sGuard.appendChild(gList);
          rich.appendChild(sGuard);

          rich.appendChild(drActionsSection([
            { label: "6대 안전 가드 상세 및 벤치마크 검증 확인", href: "/overview/control-assurance" },
            { label: "관찰 → 실행 승격 심사 게이트 검토", href: "/governance/promotion-gates" },
          ]));
          mountRichDrawerSlot(rich, false);

          const ctrlData = await fetchDrawerLazyJson("/api/v4/overview/control-assurance", signal);
          if (reqId !== drawerRichReqSeq) return;
          const guards = ctrlData && Array.isArray(ctrlData.guards) ? ctrlData.guards : [];
          if (guards.length) {
            const frag = document.createDocumentFragment();
            guards.slice(0, 6).forEach((g) => {
              const isUnm = g.status === "not-measured";
              const bdg = isUnm
                ? "미측정"
                : `${g.status === "pass" ? "통과" : "추적"} ${typeof g.value_pct === "number" ? g.value_pct.toFixed(1) + "%" : ""}`.trim();
              const tone = isUnm ? "neutral" : (g.status === "pass" ? "live" : (g.status === "fail" ? "sec" : "sre"));
              frag.appendChild(drItemLink({
                icon: "/azure-icons/monitor.svg",
                title: g.title || g.code,
                sub: g.detail || g.threshold || "",
                badge: bdg,
                tone,
                href: ovBuildItemUrl("control-assurance", `guard:${g.code || ""}`),
              }));
            });
            gList.replaceChildren(frag);
          } else {
            gList.replaceChildren(createEl("div", "ov-dr-loading", "안전 가드 실측 데이터를 불러올 수 없습니다."));
          }
          return;
        }

        // C-3: Security Signal Chip
        if (itemId === "signal:security") {
          const sSec = drSection("보안 취약점 심각도 분포 및 최우선 CVE (Top 4)", `총 ${fmtNum(sig.code_security_issues)}건`);
          const secList = createEl("div", "ov-dr-list");
          secList.appendChild(drLoading("코드 보안 스캔 결과를 불러오는 중"));
          sSec.appendChild(secList);
          rich.appendChild(sSec);

          rich.appendChild(drCheckPills("보안 거버넌스 경계", [
            { label: `안전 정책 위반 ${fmtNum(posture.policy_escape_count)}건`, color: "var(--sig-live)" },
            { label: `활성 보안·운영 규칙 ${fmtNum(d.active_rules_count)}개`, color: "var(--sig-auto)" },
            { label: "무단 변경 차단 유지", color: "var(--sig-live)" },
          ]));
          rich.appendChild(drActionsSection([
            { label: "코드 보안 화면에서 치명 · 높음 취약점 전체 보기", href: "/operations/code-security" },
            { label: "운영 규칙 카탈로그에서 보안 정책 확인", href: "/governance/rules" },
          ]));
          mountRichDrawerSlot(rich, false);

          const secData = await fetchDrawerLazyJson("/api/v4/operations/security", signal);
          if (reqId !== drawerRichReqSeq) return;
          const issues = secData && Array.isArray(secData.code_security_issues) ? secData.code_security_issues : [];
          if (issues.length) {
            const counts = { critical: 0, high: 0, medium: 0, low: 0 };
            issues.forEach((it) => {
              const sv = String(it.severity || "low").toLowerCase();
              if (counts[sv] != null) counts[sv] += 1;
            });
            const totI = Math.max(1, issues.length);
            const frag = document.createDocumentFragment();
            frag.appendChild(drBar([
              { pct: (counts.critical / totI) * 100, color: "var(--sig-sec)", label: `치명 ${counts.critical}` },
              { pct: (counts.high / totI) * 100, color: "var(--sig-sre)", label: `높음 ${counts.high}` },
              { pct: (counts.medium / totI) * 100, color: "var(--sig-human)", label: `보통 ${counts.medium}` },
              { pct: (counts.low / totI) * 100, color: "var(--sig-auto)", label: `낮음 ${counts.low}` },
            ]));
            issues.slice(0, 4).forEach((it) => {
              const cve = Array.isArray(it.advisory_ids) && it.advisory_ids.length ? it.advisory_ids[0] : it.issue_id;
              const scanner = Array.isArray(it.producers) && it.producers.length ? it.producers.join(", ") : "보안 스캐너";
              frag.appendChild(drItemLink({
                icon: "/azure-icons/key-vault.svg",
                title: `${cve} · ${it.repo || "저장소"}`,
                sub: `${scanner} · ${it.priority || "우선순위"} · 조치 기한 ${it.due_days || "-"}일`,
                badge: ovHumanize.severity(it.severity || "medium"),
                tone: it.severity === "critical" ? "sec" : "sre",
                href: ovBuildItemUrl("code-security", it.issue_id || cve),
              }));
            });
            secList.replaceChildren(frag);
          } else {
            secList.replaceChildren(createEl("div", "ov-dr-loading", "표시할 상세 보안 스캔 항목이 없습니다."));
          }
          return;
        }

        // B-1 & B-2: Scatter Point Event
        if (triggerEl.classList.contains("scatter-pt")) {
          const pts = Array.isArray(d.scatter_points) ? d.scatter_points : [];
          const pt = pts.find((p) => String(p.id || "") === itemId);
          if (pt) {
            const ev = buildScatterEventView(pt, pt.series || "auto");
            const sInfo = drSection("사건 핵심 정보", ev.clockKo);
            const statPairs = [
              ["대상 리소스", ev.resDisplay],
              ["발동 규칙 · 원인", ev.causeLine],
              ["제안 · 처리 조치", ev.actionLine],
              ["현재 상태 · 심각도", ev.headerBadge],
              ["담당 주체", ev.actorClean],
              ["발생 시각", ev.timeFullKo],
            ];
            if (typeof pt.risk_score === "number") {
              statPairs.push(["실측 위험도 점수", `${pt.risk_score} / 100`]);
            }
            sInfo.appendChild(drStatGrid(statPairs));
            rich.appendChild(sInfo);

            const isApproval = pt.series === "human" || Boolean(pt.approval_id);
            rich.appendChild(drCheckPills("안전장치 및 실행 경계", [
              { label: ev.modeKo, color: "var(--sig-auto)" },
              { label: isApproval ? "사전 승인 필수" : "자동 관측 기록", color: isApproval ? "var(--sig-human)" : "var(--sig-live)" },
              { label: "감사 해시 체인 검증", color: "var(--sig-live)" },
            ]));

            const acts = [];
            if (pt.approval_id) {
              acts.push({ label: "승인 대기열에서 변경 diff 확인 후 승인 · 반려", href: ovBuildItemUrl("hil-queue", pt.approval_id) });
            }
            if (pt.resource_name) {
              acts.push({ label: `${pt.resource_name} 6축 리소스 상태 확인`, href: ovBuildItemUrl("resources", pt.resource_name) });
            }
            if (pt.correlation_id) {
              acts.push({ label: "같은 추적 흐름(Trace)에서 전후 판단 과정 보기", href: ovBuildItemUrl("trace", pt.correlation_id) });
            }
            acts.push({ label: "운영 이력에서 기록 원문 및 무결성 확인", href: ovBuildItemUrl("audit", pt.id || itemId) });
            rich.appendChild(drActionsSection(acts.slice(0, 3)));
            mountRichDrawerSlot(rich, false);
            return;
          }
        }

        // C-2, D-1, D-2: Recent Observations (Incidents & Analyzer Findings)
        const matchedObs = obs.find((o) => String(o.deep_link_item || o.id || "") === itemId);
        if (matchedObs) {
          const isIncident = matchedObs.deep_link_panel === "incidents";
          if (isIncident) {
            const vertKo = matchedObs.raw_vertical === "resilience"
              ? "복원력 (Resilience)"
              : (matchedObs.raw_vertical === "change_safety" || matchedObs.raw_vertical === "change-safety")
                ? "변경 안전 (Change Safety)"
                : "운영 일반";
            /* The status is shown once, in the "진행 상태" fact below; the section head does not repeat it. */
            const sInc = drSection("인시던트 핵심 상태");
            sInc.appendChild(drStatGrid([
              ["운영 영역", vertKo],
              ["심각도", ovHumanize.severity(matchedObs.raw_severity || "medium")],
              ["진행 상태", matchedObs.status || "관측 중"],
              ["최초 감지 시각", ovHumanize.timestamp(matchedObs.observed_at)],
            ]));
            rich.appendChild(sInc);

            rich.appendChild(drActionsSection([
              { label: "장애 대응 화면에서 인시던트 타임라인 및 RCA 확인", href: ovBuildItemUrl("incidents", itemId) },
              { label: "실행 추적(Trace)에서 연관 판단 워터폴 보기", href: ovBuildItemUrl("trace", itemId) },
            ]));
            mountRichDrawerSlot(rich, false);
            return;
          }

          // D-2: Analyzer Finding (e.g. VMSS Host CPU)
          const rgName = extractRgFromArmPath(matchedObs.id || "") || "확인 필요";
          const resTypeKo = ovHumanize.resourceType(
            String(matchedObs.id || "").toLowerCase().includes("virtualmachinescalesets")
              ? "compute.vm-scale-set"
              : (matchedObs.target || "")
          );
          const sFind = drSection("대상 리소스 컨텍스트", matchedObs.badge_label || "자동 분석");
          sFind.appendChild(drStatGrid([
            ["대상 리소스", matchedObs.target || itemId],
            ["리소스 유형", resTypeKo],
            ["소속 리소스 그룹", rgName],
            ["감지 신호 · 상태", `${matchedObs.badge_label || "이상 감지"} · ${matchedObs.status || "게시됨"}`],
            ["감지 시각", ovHumanize.timestamp(matchedObs.observed_at)],
            ["분석 출처", ovHumanize.actor(matchedObs.assessed_by || "analyzer")],
          ]));
          rich.appendChild(sFind);

          rich.appendChild(drActionsSection([
            { label: `${matchedObs.target || "리소스"} 6축 기록 상태 확인`, href: ovBuildItemUrl("resources", matchedObs.target || itemId) },
            { label: "온톨로지 관계도에서 영향 받는 워크로드 보기", href: ovBuildItemUrl("ontology", matchedObs.id || itemId) },
            { label: "운영 이력에서 분석기 감지 영수증 확인", href: ovBuildItemUrl("audit", matchedObs.id || itemId) },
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
        }
        window.requestAnimationFrame(() => {
          if (!aside.classList.contains("is-float-open") && resolveActivePanelId() === "resources") {
            if (lastResTriggerEl && typeof lastResTriggerEl.focus === "function" && document.contains(lastResTriggerEl)) {
              lastResTriggerEl.focus();
            }
          }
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
        const aside = document.getElementById("ovResInspector");
        if (aside && aside.classList.contains("is-float-open")) {
          handleResInspectorClosed();
        }
      });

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

      function syncOverviewEllipsisTooltips(rootEl) {
        const host = rootEl instanceof Element ? rootEl : document;
        host.querySelectorAll(OV_ELLIPSIS_TIP_SELECTOR).forEach((el) => {
          if (!(el instanceof HTMLElement)) return;
          if (el.hasAttribute("data-ut-tip")) return;
          const fullText = (el.getAttribute("title") || el.textContent || "").replace(/\s+/g, " ").trim();
          if (!fullText) return;
          el.setAttribute("data-ut-tip", fullText);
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
        window.requestAnimationFrame(syncSelectionOnHistoryChange);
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
          syncSelectionOnHistoryChange();
        });
      });

      /* URL = View State: authoritative URL query restoration on initial load (overrides stale session prefs) */
      syncOverviewViewStateFromUrl({ resetMissing: true });

      /* Initial render: strictly isolate Live vs Sample from the very first frame */
      ovTickerEngine.init();
      if (isLiveModeActive()) {
        applyAllPanelsLiveReset("실측 원장 연결 확인 중...");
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
        if (window.fdaiV4Live && typeof window.fdaiV4Live.onPulse === "function") {
          window.fdaiV4Live.onPulse(handleLivePulse);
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
