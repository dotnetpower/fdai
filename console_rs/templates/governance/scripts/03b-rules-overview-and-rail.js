    /* Operating Rules B-Layout Overview, Two-Tier Left Sub-Rail & Per-Pane Visual Summary */
    (function initGovRulesOverviewAndRail() {
      const tr = (ko, en) => (typeof isGovEnglishLocale === "function" && isGovEnglishLocale() ? en : ko);
      const fmtNum = (n) => (typeof n === "number" && Number.isFinite(n) ? Number(n).toLocaleString("ko-KR") : "-");
      const pct = (part, total) => (total > 0 ? Math.max(0, Math.min(100, (part / total) * 100)) : 0);

      let fwSummaryCache = null;
      let fwSummaryRequest = null;
      let fwSummarySettled = false;
      let advSummaryCache = null;
      let advSummaryRequest = null;
      let advSummarySettled = false;
      let maturityExpanded = false;
      let fwVisualCollapsed = false;
      let rulesVisualCollapsed = false;
      let hideOutOfScope = false;

      // The first script run ends the static skeleton that the page itself carries.
      document.getElementById("govRulesShell")?.setAttribute("data-rules-ready", "true");

      const fwSummaryPending = () => !fwSummaryCache && !fwSummarySettled;
      const advSummaryPending = () => !advSummaryCache && !advSummarySettled;
      const posturePending = () => !secPostureCache && !secPostureSettled;
      const rulesTotalPending = () => rulesLiveTotal == null && rulesListPending();
      // A counter reads "-" both before its answer and without one; only the first case is loading.
      const railCount = (id, fallback, pending) => {
        const text = document.getElementById(id)?.textContent?.trim() || "";
        return pending && (!text || text === "-") ? GOV_PENDING : (text || fallback);
      };

      const foundText = (n) => (typeof n === "number" ? tr(`탐지 ${fmtNum(n)}`, `${fmtNum(n)} found`) : "");

      const FW_GROUPS = [
        {
          id: "auto",
          labelKo: "실시간 자동 연동",
          labelEn: "Live Auto-Observed",
          defaultOpen: true,
          items: [
            { rail: "fw-msrc", key: "msrc", labelKo: "MSRC 긴급 권고", labelEn: "MSRC Advisories" },
            { rail: "fw-mcsb", key: "mcsb", labelKo: "MCSB 보안", labelEn: "MCSB Security" },
            { rail: "fw-wara", key: "wara", labelKo: "WARA 신뢰성", labelEn: "WARA Reliability" },
            { rail: "fw-caf", key: "caf", labelKo: "CAF 도입", labelEn: "CAF Adoption" }
          ]
        },
        {
          id: "guided",
          labelKo: "인터뷰 · 아키텍처 점검",
          labelEn: "Interview & Architecture",
          defaultOpen: true,
          items: [
            { rail: "fw-waf", key: "waf", labelKo: "WAF 모범 사례", labelEn: "WAF Best Practices" },
            { rail: "fw-alz-review", key: "alz-review", labelKo: "랜딩 존 (ALZ Review)", labelEn: "ALZ Review" },
            { rail: "fw-golive", key: "golive", labelKo: "프로덕션 전환 (Go-Live)", labelEn: "Go-Live Readiness" },
            { rail: "fw-casa", key: "casa", labelKo: "보안 성숙도 (CASA)", labelEn: "CASA Maturity" },
            { rail: "fw-mission-critical", key: "mission-critical", labelKo: "미션 크리티컬 (MC)", labelEn: "Mission-Critical" }
          ]
        },
        {
          id: "planned",
          labelKo: "수동 기준 · 연동 준비",
          labelEn: "Manual / Planned",
          defaultOpen: false,
          items: [
            { rail: "fw-waf-maturity", key: "waf-maturity", labelKo: "아키텍처 성숙도 (WAF)", labelEn: "WAF Maturity" },
            { rail: "fw-finops", key: "finops", labelKo: "FinOps 비용 역량", labelEn: "FinOps Review" },
            { rail: "fw-devops", key: "devops", labelKo: "DevOps 역량 평가", labelEn: "DevOps Capability" }
          ]
        }
      ];

      function buildStackBar(counts, sizeCls, ariaLabel) {
        const total = Math.max(0, (counts.violated || 0) + (counts.compliant || 0) + (counts.pending || 0) + (counts.inactive || 0));
        const bar = mkEl("div", {
          className: `cs-stack-bar${sizeCls ? ` ${sizeCls}` : ""}`,
          role: "img",
          "aria-label": ariaLabel || tr("평가 상태 분포", "Evaluation distribution")
        });
        if (total <= 0) return bar;
        const segs = [
          { cls: "is-violated", val: counts.violated || 0 },
          { cls: "is-compliant", val: counts.compliant || 0 },
          { cls: "is-pending", val: counts.pending || 0 },
          { cls: "is-inactive", val: counts.inactive || 0 }
        ];
        segs.forEach((s) => {
          if (s.val <= 0) return;
          const w = Math.max(2, (s.val / total) * 100);
          const span = mkEl("span", { className: `cs-stack-seg ${s.cls}` });
          span.style.width = `${w.toFixed(1)}%`;
          bar.appendChild(span);
        });
        return bar;
      }

      function findFwStat(key) {
        if (!fwSummaryCache || !Array.isArray(fwSummaryCache.frameworks)) return null;
        return fwSummaryCache.frameworks.find((f) => f.key === key) || null;
      }

      function getCurrentRulesSection(railKey) {
        if (railKey === "rules-overview") return "overview";
        if (railKey === "mandatory-monitoring") return "mandatory";
        if (railKey.startsWith("fw-")) return "frameworks";
        if (railKey.startsWith("sec-")) return "security";
        if (railKey === "adv-waf") return "advisor";
        return "rules";
      }

      function triggerQuickRuleFilter(quickKey) {
        if (activeRail !== "rules-all" && activeRail !== "rules-subscription-shield") {
          activateRulesRail(quickKey === "subscription-shield" ? "rules-subscription-shield" : "rules-all");
        }
        const chip = document.querySelector(`#govRulesQuickChips [data-rule-quick="${quickKey}"]`);
        if (chip) {
          chip.click();
        }
      }

      function triggerRuleCategoryFilter(catVal) {
        if (!activeRail.startsWith("rules-")) {
          activateRulesRail("rules-all");
        }
        const catSel = document.getElementById("govRuleCat");
        if (catSel) {
          catSel.value = catSel.value === catVal ? "all" : catVal;
          catSel.dispatchEvent(new Event("change"));
        }
        renderGovRulesSideRail("rules", activeRail);
      }

      function makeRailItem(label, pillText, pillTone, isActive, onClick) {
        const btn = mkEl("button", {
          type: "button",
          className: `cs-subrail-item${isActive ? " is-active" : ""}`,
          "aria-current": isActive ? "page" : null
        });
        btn.appendChild(mkEl("span", { className: "cs-subrail-item-name" }, label));
        if (pillText !== null && pillText !== undefined && pillText !== "") {
          btn.appendChild(govFillText(mkEl("span", { className: `cs-subrail-pill${pillTone ? ` ${pillTone}` : ""}` }), pillText, "22px"));
        }
        btn.addEventListener("click", onClick);
        return btn;
      }

      function makeRailGroup(title, openDefault, children) {
        const det = mkEl("details", { className: "cs-subrail-group" });
        if (openDefault) det.setAttribute("open", "");
        const sum = mkEl("summary");
        sum.appendChild(mkEl("span", null, title));
        sum.appendChild(mkEl("span", { className: "cs-subrail-group-chevron", "aria-hidden": "true" }, "▸"));
        det.appendChild(sum);
        const list = mkEl("div", { className: "cs-subrail-items" });
        children.forEach((ch) => list.appendChild(ch));
        det.appendChild(list);
        return det;
      }

      // Opens the CVE list with only the CVEs found here, or with the whole published list.
      function openCveView(detectedOnly) {
        selSetItem(null);
        if (activeRail !== "sec-cves") activateRulesRail("sec-cves");
        const set = (id, value) => { const el = document.getElementById(id); if (el) el.value = value; };
        set("govSecCveSearch", "");
        set("govSecCveSev", "all");
        set("govSecCveExploit", "all");
        set("govSecCvePriority", "ALL");
        const detectedEl = document.getElementById("govSecCveRuntimeOnly");
        if (detectedEl) detectedEl.checked = Boolean(detectedOnly);
        loadAndRenderSecurityCves(true);
        renderGovRulesSideRail("security", "sec-cves");
      }
      window.__govOpenCveView = openCveView;
      document.querySelectorAll("[data-sec-cve-view]").forEach((btn) => {
        btn.addEventListener("click", () => openCveView(btn.getAttribute("data-sec-cve-view") === "detected"));
      });
      function syncCveViewChips(railKey) {
        const view = railKey !== "sec-cves" ? "" : document.getElementById("govSecCveRuntimeOnly")?.checked ? "detected" : "all";
        document.querySelectorAll("[data-sec-cve-view]").forEach((btn) => {
          const on = btn.getAttribute("data-sec-cve-view") === view;
          btn.classList.toggle("is-active", on);
          btn.setAttribute("aria-pressed", String(on));
          if (on) btn.setAttribute("aria-current", "page");
          else btn.removeAttribute("aria-current");
        });
      }

      function renderGovRulesSideRail(sectionArg, railKeyArg) {
        const rail = document.getElementById("govRulesSideRail");
        if (!rail) return;
        const rk = railKeyArg || activeRail || "rules-overview";
        const section = sectionArg || getCurrentRulesSection(rk);
        syncCveViewChips(rk);
        clearEl(rail);

        const head = mkEl("div", { className: "cs-subrail-head" });
        const titleMap = {
          overview: tr("운영 규칙 빠른 이동", "Quick Navigation"),
          rules: tr("탐지 규칙 탐색", "Detection Rules"),
          mandatory: tr("필수 관제", "Mandatory Monitoring"),
          frameworks: tr("표준 기준 (12종)", "Frameworks (12)"),
          security: tr("취약점 · 사전 점검", "Vulnerabilities"),
          advisor: tr("Azure 권장 영역", "Advisor Pillars")
        };
        head.appendChild(mkEl("h3", { className: "cs-subrail-title" }, titleMap[section] || titleMap.overview));
        rail.appendChild(head);

        if (section === "overview") {
          const totals = fwSummaryCache?.totals || {};
          const rulesTotal = typeof rulesLiveTotal === "number" ? rulesLiveTotal : (null);
          const items = [
            makeRailItem(tr("통합 요약 홈", "Overview Home"), null, "", true, () => activateRulesRail("rules-overview")),
            makeRailItem(tr("탐지 규칙", "Detection Rules"), rulesTotalPending() ? GOV_PENDING : (foundText(rulesLiveDetectedTotal) || fmtNum(rulesTotal)), rulesLiveDetectedTotal > 0 ? "is-alert" : "", false, () => activateRulesRail("rules-all", { resetFilters: true })),
            makeRailItem(tr("필수 관제", "Mandatory Monitoring"), document.getElementById("govTabCountMandatory")?.textContent?.trim() || "-", "", false, () => activateRulesRail("mandatory-monitoring")),
            makeRailItem(
              tr("표준 기준 평가 12종", "Standard Frameworks"),
              totals.auto_violated > 0 ? tr(`위반 ${fmtNum(totals.auto_violated)}`, `${fmtNum(totals.auto_violated)} fail`) : (fwSummaryPending() ? GOV_PENDING : "12"),
              totals.auto_violated > 0 ? "is-alert" : "",
              false,
              () => activateRulesRail(lastFwRail || "fw-msrc", { resetFilters: true })
            ),
            makeRailItem(
              tr("취약점 · 사전 점검", "CVE & Proactive"),
              posturePending() ? GOV_PENDING : (foundText(secPostureCache?.msrc_csaf?.runtime_detected_unique_cves) || tr("미측정", "N/A")),
              secPostureCache?.msrc_csaf?.runtime_detected_unique_cves > 0 ? "is-alert" : "",
              false,
              () => activateRulesRail("sec-cves", { resetFilters: true })
            ),
            makeRailItem(
              tr("Azure 권장 조치", "Azure Advisor"),
              railCount("govAdvWafCount", "WAF", advSummaryPending()),
              "",
              false,
              () => activateRulesRail("adv-waf", { resetFilters: true })
            )
          ];
          rail.appendChild(makeRailGroup(tr("영역 바로가기", "Core Areas"), true, items));

          const fwCount = (key, field) => {
            const fw = findFwStat(key);
            return fw ? fmtNum(fw[field]) : (fwSummaryPending() ? GOV_PENDING : "-");
          };
          const quickFocus = [
            makeRailItem(
              tr("MSRC 자동 위반", "MSRC Violations"),
              fwCount("msrc", "auto_violated"),
              findFwStat("msrc")?.auto_violated > 0 ? "is-alert" : "",
              false,
              () => openFrameworkStatus("fw-msrc", "auto_violated")
            ),
            makeRailItem(
              tr("MCSB 보안 위반", "MCSB Violations"),
              fwCount("mcsb", "auto_violated"),
              findFwStat("mcsb")?.auto_violated > 0 ? "is-alert" : "",
              false,
              () => openFrameworkStatus("fw-mcsb", "auto_violated")
            ),
            makeRailItem(
              tr("WAF 우선 인터뷰", "WAF Interviews"),
              fwCount("waf", "interview_required"),
              findFwStat("waf")?.interview_required > 0 ? "is-pending" : "",
              false,
              () => activateRulesRail("fw-waf")
            ),
            makeRailItem(
              tr("구독 보안 가드", "Subscription Guard"),
              railCount("govRailCountSubShield", "-", rulesTotalPending()),
              "",
              false,
              () => triggerQuickRuleFilter("subscription-shield")
            )
          ];
          rail.appendChild(makeRailGroup(tr("주요 점검 바로가기", "Focus Views"), true, quickFocus));
          return;
        }

        if (section === "mandatory") {
          window.__govMandatoryMonitoring.railGroups().forEach((group) => {
            rail.appendChild(makeRailGroup(group.title, true, group.items.map((it) => makeRailItem(it.label, it.count, it.tone || "", it.active, it.select))));
          });
          rail.appendChild(mkEl("p", { className: "gov-subrail-note" }, window.__govMandatoryMonitoring.railNote()));
          return;
        }

        if (section === "rules") {
          const actState = document.getElementById("govRuleActState")?.value || "all";
          const curCat = document.getElementById("govRuleCat")?.value || "all";
          const isShield = rk === "rules-subscription-shield";
          const statusItems = [
            makeRailItem(tr("탐지됨", "Violations found"), railCount("govCountDetected", "-", rulesTotalPending()), rulesLiveDetectedTotal > 0 ? "is-alert" : "", !isShield && actState === "detected", () => triggerQuickRuleFilter("detected")),
            makeRailItem(tr("전체 규칙", "All Rules"), railCount("govRailCountAll", "-", rulesTotalPending()), "", !isShield && actState === "all" && curCat === "all", () => triggerQuickRuleFilter("all")),
            makeRailItem(tr("필수 잠금 (긴급·높음)", "Mandatory Lock"), railCount("govCountMandatory", "-", rulesTotalPending()), "", !isShield && actState === "mandatory", () => triggerQuickRuleFilter("mandatory")),
            makeRailItem(tr("선택 활성 (ON)", "Optional Enabled"), railCount("govCountOptionalEnabled", "-", rulesTotalPending()), "", !isShield && actState === "optional|enabled", () => triggerQuickRuleFilter("optional-enabled")),
            makeRailItem(tr("비활성 (OFF)", "Disabled"), railCount("govCountDisabled", "-", rulesTotalPending()), "is-muted", !isShield && actState === "disabled", () => triggerQuickRuleFilter("disabled")),
            makeRailItem(tr("구독 보안 가드", "Subscription Guard"), railCount("govRailCountSubShield", "-", rulesTotalPending()), "", isShield, () => triggerQuickRuleFilter("subscription-shield"))
          ];
          rail.appendChild(makeRailGroup(tr("활성 상태별", "By Activation"), true, statusItems));

          const cats = [
            { val: "보안", ko: "보안", en: "Security" },
            { val: "규정 준수", ko: "규정 준수", en: "Compliance" },
            { val: "SRE", ko: "SRE (복원력)", en: "SRE Resilience" },
            { val: "변경안전", ko: "변경 안전", en: "Change Safety" },
            { val: "비용", ko: "비용", en: "Cost" }
          ];
          const catItems = cats.map((c) => makeRailItem(tr(c.ko, c.en), null, "", curCat === c.val, () => triggerRuleCategoryFilter(c.val)));
          rail.appendChild(makeRailGroup(tr("도메인 분류별", "By Category"), true, catItems));
          return;
        }

        if (section === "frameworks") {
          FW_GROUPS.forEach((grp) => {
            const containsActive = grp.items.some((it) => it.rail === rk);
            const openGroup = grp.defaultOpen || containsActive;
            const children = grp.items.map((it) => {
              const st = findFwStat(it.key);
              let pill = "";
              let tone = "";
              if (st) {
                if (st.auto_violated > 0) {
                  pill = tr(`위반 ${fmtNum(st.auto_violated)}`, `${fmtNum(st.auto_violated)} fail`);
                  tone = "is-alert";
                } else if (grp.id === "planned") {
                  pill = tr("수동", "Manual");
                  tone = "is-muted";
                } else if (st.interview_required > 0) {
                  pill = tr(`인터뷰 ${fmtNum(st.interview_required)}`, `${fmtNum(st.interview_required)} iv`);
                  tone = "is-pending";
                } else {
                  pill = fmtNum(st.total);
                }
              } else {
                const fallbackIdMap = {
                  msrc: "govFwCountMsrc", mcsb: "govFwCountMcsb", wara: "govFwCountWara", caf: "govFwCountCaf",
                  waf: "govFwCountWaf", "alz-review": "govFwCountAlzReview", golive: "govFwCountGolive",
                  casa: "govFwCountCasa", "mission-critical": "govFwCountMissionCritical",
                  "waf-maturity": "govFwCountWafMaturity", finops: "govFwCountFinops", devops: "govFwCountDevops"
                };
                pill = railCount(fallbackIdMap[it.key], "-", fwSummaryPending());
                if (grp.id === "planned") tone = "is-muted";
              }
              return makeRailItem(tr(it.labelKo, it.labelEn), pill, tone, rk === it.rail, () => {
                selSetItem(null);
                activateRulesRail(it.rail);
              });
            });
            rail.appendChild(makeRailGroup(`${tr(grp.labelKo, grp.labelEn)} (${grp.items.length})`, openGroup, children));
          });
          rail.appendChild(mkEl("p", { className: "gov-subrail-note" }, tr(
            "대상 리소스가 없는 기준과 수동 전용 기준은 0점으로 대체하지 않고 정직하게 분리 표시합니다.",
            "Out-of-scope and manual-only controls are separated honestly instead of substituting zeros."
          )));
          return;
        }

        if (section === "security") {
          const rtChecked = Boolean(document.getElementById("govSecCveRuntimeOnly")?.checked);
          const foundCves = secPostureCache?.msrc_csaf?.runtime_detected_unique_cves;
          const secItems = [
            makeRailItem(tr("탐지된 CVE", "Found CVEs"), railCount("govSecCountDetected", "-", posturePending()), foundCves > 0 ? "is-alert" : "", rk === "sec-cves" && rtChecked, () => openCveView(true)),
            makeRailItem(tr("전체 CVE 공개 목록", "All Published CVEs"), railCount("govSecCountCves", "-", posturePending()), "", rk === "sec-cves" && !rtChecked, () => openCveView(false)),
            makeRailItem(tr("사전 보안 점검 (AI)", "Proactive AI Checks"), railCount("govSecCountUnknown", "-", posturePending()), "", rk === "sec-unknown", () => activateRulesRail("sec-unknown")),
            makeRailItem(tr("보안 정책 · 런타임 CVE", "Policies & Runtime"), tr("정책 4종", "4 Policies"), "", rk === "sec-policies", () => activateRulesRail("sec-policies"))
          ];
          rail.appendChild(makeRailGroup(tr("보안 점검 영역", "Security Views"), true, secItems));
          rail.appendChild(mkEl("p", { className: "gov-subrail-note" }, tr(
            "확인된 공식 취약점(CVE·KEV)과 AI 사전 점검 신호(검토 필요)는 절대 합산하지 않고 분리 집계합니다.",
            "Confirmed CVEs/KEVs and AI proactive signals are never summed together."
          )));
          return;
        }

        if (section === "advisor") {
          const advSt = window.fdaiAdvisor?.getState ? window.fdaiAdvisor.getState() : {};
          const sp = new URLSearchParams(window.location.search);
          const curPillar = advSt.pillar || sp.get("adv_pillar") || "all";
          const curView = advSt.advisorView || sp.get("advisor_view") || "";
          const advCache = window.__govAdvisorSummaryCache || {};
          const ovPillars = Array.isArray(advCache.overview?.pillars) ? advCache.overview.pillars : [];
          const findPillar = (id) => ovPillars.find((p) => p.pillar === id);
          const totalActive = advCache.totalActiveRecs != null
            ? tr(`${fmtNum(advCache.totalActiveRecs)}건`, `${fmtNum(advCache.totalActiveRecs)}`)
            : railCount("govAdvWafCount", null, advSummaryPending());

          const pillars = [
            { id: "all", ko: "전체 영역 (5대)", en: "All 5 Pillars" },
            { id: "operational_excellence", ko: "운영 우수성", en: "Operational Excellence" },
            { id: "performance", ko: "성능 효율성", en: "Performance" },
            { id: "security", ko: "보안", en: "Security" },
            { id: "reliability", ko: "신뢰성", en: "Reliability" },
            { id: "cost", ko: "비용 최적화", en: "Cost Optimization" }
          ];
          const advItems = pillars.map((p) => {
            const pObj = p.id === "all" ? null : findPillar(p.id);
            let pill = p.id === "all" ? totalActive : null;
            let tone = "";
            if (pObj) {
              const pct = typeof pObj.score_pct === "number" ? `${pObj.score_pct.toFixed(1)}%` : "-";
              const cnt = Number(pObj.active_recommendations ?? 0);
              pill = `${pct} · ${cnt}`;
              if (typeof pObj.score_pct === "number" && pObj.score_pct < 25) tone = "is-alert";
              else if (typeof pObj.score_pct === "number" && pObj.score_pct < 50) tone = "is-pending";
            }
            const isActive = !curView && curPillar === p.id;
            return makeRailItem(tr(p.ko, p.en), pill, tone, isActive, () => {
              if (window.fdaiAdvisor && typeof window.fdaiAdvisor.setRulesFilter === "function") {
                window.fdaiAdvisor.setRulesFilter({ pillar: p.id, advisorView: "", impact: "all" });
              } else {
                if (window.FdaiUrlState) window.FdaiUrlState.set({ framework: "adv-waf", adv_pillar: p.id === "all" ? null : p.id, advisor_view: null });
                const advPane = document.getElementById("govAdvisorWafPane");
                if (window.fdaiAdvisor && typeof window.fdaiAdvisor.loadRulesPane === "function" && advPane) {
                  window.fdaiAdvisor.loadRulesPane(advPane);
                }
              }
              renderGovRulesSideRail("advisor", "adv-waf");
            });
          });
          rail.appendChild(makeRailGroup(tr("아키텍처 영역 (5대)", "5 Architecture Pillars"), true, advItems));

          const retCnt = advCache.retirementsCount;
          const savCnt = advCache.savingsRecsCount;
          const assCnt = advCache.assessCount;
          const specialItems = [
            makeRailItem(tr("서비스 은퇴 임박", "Service Retirements"), retCnt != null ? `${fmtNum(retCnt)}건` : null, retCnt > 0 ? "is-alert" : "", curView === "retirements", () => {
              if (window.fdaiAdvisor?.setRulesFilter) {
                window.fdaiAdvisor.setRulesFilter({ pillar: "reliability", advisorView: "retirements", impact: "all" });
              }
              renderGovRulesSideRail("advisor", "adv-waf");
            }),
            makeRailItem(tr("비용 절감 항목", "Cost Savings"), savCnt != null ? `${fmtNum(savCnt)}건` : null, "", curView === "savings", () => {
              if (window.fdaiAdvisor?.setRulesFilter) {
                window.fdaiAdvisor.setRulesFilter({ pillar: "cost", advisorView: "savings", impact: "all" });
              }
              renderGovRulesSideRail("advisor", "adv-waf");
            }),
            makeRailItem(tr("워크로드 평가 이력", "Workload Assessments"), assCnt != null ? `${fmtNum(assCnt)}건` : "0건", "is-muted", curView === "assessments", () => {
              if (window.fdaiAdvisor?.setRulesFilter) {
                window.fdaiAdvisor.setRulesFilter({ pillar: "all", advisorView: "assessments", impact: "all" });
              }
              renderGovRulesSideRail("advisor", "adv-waf");
            })
          ];
          rail.appendChild(makeRailGroup(tr("특수 보기", "Special Views"), true, specialItems));
          rail.appendChild(mkEl("p", { className: "gov-subrail-note" }, tr(
            "Azure Service Health는 마지막 전체 조회가 최신일 때만 측정됨으로 표시하며 0 또는 정상으로 대체하지 않습니다.",
            "Azure Service Health is reported as measured only while its last complete read is recent."
          )));
        }
      }

      async function fetchSummaryJson(url) {
        try {
          const live = window.fdaiV1Live;
          if (live && typeof live.fetchJson === "function") return await live.fetchJson(url);
          const r = await fetch(url, { credentials: "same-origin" });
          return { ok: r.ok, data: await r.json().catch(() => null) };
        } catch (_e) {
          return { ok: false, data: null };
        }
      }

      function refreshOverviewParts() {
        if (activeRail === "rules-overview") renderOverviewView(fwSummaryCache);
        renderGovRulesSideRail(getCurrentRulesSection(activeRail), activeRail);
      }

      // Each source draws its own part when it answers, so a slow one never holds back the others.
      function fetchAdvisorSummary(force) {
        if (advSummaryCache && !force) return Promise.resolve(advSummaryCache);
        if (!advSummaryRequest) {
          advSummaryRequest = fetchSummaryJson("/api/v1/advisor/overview").then((res) => {
            advSummaryRequest = null;
            advSummarySettled = true;
            if (res && res.ok && res.data) advSummaryCache = res.data.data || res.data;
            const advCount = document.getElementById("govAdvWafCount");
            const advActive = advSummaryCache?.summary?.active_recommendations;
            if (advCount && advCount.hidden && typeof advActive === "number") {
              advCount.textContent = tr(`${fmtNum(advActive)}건`, fmtNum(advActive));
              advCount.hidden = false;
            }
            refreshOverviewParts();
            return advSummaryCache;
          });
        }
        return advSummaryRequest;
      }

      function fetchFrameworksSummary(force) {
        if (fwSummaryCache && !force) return Promise.resolve(fwSummaryCache);
        if (!fwSummaryRequest) {
          fwSummaryRequest = fetchSummaryJson("/api/v1/governance/frameworks/summary").then((res) => {
            fwSummaryRequest = null;
            fwSummarySettled = true;
            const measured = Boolean(res && res.ok && res.data?.measurement_state === "measured" && res.data?.data);
            if (measured) fwSummaryCache = res.data.data;
            if (measured || !fwSummaryCache) refreshOverviewParts();
            return measured ? fwSummaryCache : null;
          });
        }
        return fwSummaryRequest;
      }

      function renderOverviewView(summaryData) {
        const kpiHost = document.getElementById("govOverviewKpiStrip");
        const fwHost = document.getElementById("govOverviewFwDistList");
        const prioHost = document.getElementById("govOverviewPriorityList");
        const expHost = document.getElementById("govOverviewExpansionList");
        const updEl = document.getElementById("govOverviewUpdatedAt");
        if (!kpiHost || !fwHost || !prioHost || !expHost) return;

        const fwPending = fwSummaryPending();
        const rulesPending = rulesTotalPending();
        const cvePending = posturePending();
        const advPending = advSummaryPending();
        const orPending = (pending, value) => (pending ? GOV_PENDING : value);
        const nowLabel = new Date().toLocaleTimeString("ko-KR", { hour12: false });
        if (updEl) {
          updEl.textContent = summaryData
                ? tr(`실측 집계 완료 · ${nowLabel}`, `Measured · ${nowLabel}`)
                : (fwPending ? tr("실측 집계 불러오는 중...", "Loading measured summary...") : tr("미측정 · 운영 원장 연결 대기", "Not measured"));
        }

        const totals = summaryData?.totals || {};
        const fws = Array.isArray(summaryData?.frameworks) ? summaryData.frameworks : [];
        const known = (value) => (typeof value === "number" ? value : null);
        const rulesTotal = known(rulesLiveTotal);
        const rulesDisabled = known(rulesLiveDisabledTotal);
        // Only Azure evaluates these. They count as off, but nobody can turn them on here.
        const rulesNoEvaluator = known(rulesLiveNoEvaluatorTotal) ?? 0;
        const rulesOptional = rulesDisabled == null ? 0 : Math.max(0, rulesDisabled - rulesNoEvaluator);
        const rulesShield = known(rulesLiveSubShield);
        const rulesLocked = known(rulesLiveLockedMandatory);
        const rulesEvaluated = known(rulesLiveEvaluatedTotal);
        const rulesKnown = rulesTotal != null && rulesTotal > 0 && rulesEvaluated != null;
        const rulesDetected = known(rulesLiveDetectedTotal);
        const rulesWithResult = Math.max(known(rulesLiveWithResultTotal) ?? 0, rulesDetected ?? 0);

        const cveFacts = secPostureCache?.msrc_csaf || {};
        const cveTotal = typeof cveFacts.total_cves === "number" ? cveFacts.total_cves : null;
        const cveRuntime = typeof cveFacts.runtime_detected_unique_cves === "number" ? cveFacts.runtime_detected_unique_cves : null;
        const advScore = advSummaryCache?.overall_score_pct ?? advSummaryCache?.score_pct ?? null;
        const advActive = advSummaryCache?.summary?.active_recommendations ?? advSummaryCache?.active_recommendations ?? advSummaryCache?.active_count ?? null;
        const advSavings = advSummaryCache?.summary?.total_yearly_savings_usd ?? advSummaryCache?.estimated_annual_savings_usd ?? null;

        // 1. 4-Column KPI Strip
        clearEl(kpiHost);
        const kpiSpecs = [
          {
            label: tr("위반이 탐지된 규칙", "Rules with violations"),
            pending: rulesPending,
            val: rulesDetected != null ? fmtNum(rulesDetected) : "-",
            unit: rulesKnown
              ? tr(`평가하는 규칙 ${fmtNum(rulesEvaluated)}건 중`, `of ${fmtNum(rulesEvaluated)} evaluated`)
              : tr("미측정", "N/A"),
            // Only evaluated rules share the bar. The reference rules would shrink it to nothing.
            bar: rulesKnown && rulesDetected != null
              ? { violated: rulesDetected, compliant: rulesWithResult - rulesDetected, pending: Math.max(0, rulesEvaluated - rulesWithResult), inactive: 0 }
              : {},
            meta: [
              { k: tr("전체 규칙", "All rules"), v: orPending(rulesPending, fmtNum(rulesTotal)) },
              { k: tr("참고용", "Reference only"), v: orPending(rulesPending, rulesTotal == null ? "-" : fmtNum(rulesNoEvaluator)) }
            ],
            onClick: () => activateRulesRail("rules-all", { resetFilters: true })
          },
          {
            label: tr("표준 기준 평가", "Standard Frameworks"),
            pending: fwPending,
            val: totals.total_controls ? `${fmtNum(totals.framework_count || 12)}종 · ${fmtNum(totals.total_controls)}` : tr("12종", "12 Frameworks"),
            unit: totals.auto_violated > 0
              ? tr(`위반 ${fmtNum(totals.auto_violated)}`, `${fmtNum(totals.auto_violated)} fail`)
              : (totals.total_controls ? tr("위반 0", "0 fail") : tr("미측정", "N/A")),
            bar: {
              violated: totals.auto_violated || 0,
              ...govFrameworkBar(totals)
            },
            meta: [
              { k: tr("인터뷰 대기", "Interviews"), v: orPending(fwPending, fmtNum(totals.interview_required)) },
              { k: tr("대상 외", "Out of Scope"), v: orPending(fwPending, fmtNum(totals.not_in_scope)) }
            ],
            onClick: () => activateRulesRail(lastFwRail || "fw-msrc", { resetFilters: true })
          },
          {
            label: tr("취약점 · 사전 점검", "CVE & Proactive"),
            pending: cvePending,
            val: cveRuntime != null ? `${fmtNum(cveRuntime)} CVE` : "-",
            unit: cveRuntime != null
              ? tr("내 환경에서 탐지", "found in my environment")
              : tr("내 환경 미측정", "My environment not measured"),
            bar: cveTotal != null && cveRuntime != null
              ? { violated: cveRuntime, compliant: 0, pending: 0, inactive: Math.max(0, cveTotal - cveRuntime) }
              : {},
            meta: [
              { k: tr("공개 목록 전체", "Published CVEs"), v: orPending(cvePending, fmtNum(cveTotal)) },
              { k: tr("구독 보안 가드", "Sub Guard"), v: orPending(rulesPending, rulesShield != null ? tr(`${fmtNum(rulesShield)}건`, fmtNum(rulesShield)) : "-") }
            ],
            onClick: () => activateRulesRail("sec-cves", { resetFilters: true })
          },
          {
            label: tr("Azure 권장 조치", "Azure Advisor"),
            pending: advPending,
            val: typeof advScore === "number" ? `${advScore.toFixed(1)}%` : "-",
            unit: typeof advActive === "number" ? tr(`활성 ${fmtNum(advActive)}건`, `${fmtNum(advActive)} active`) : tr("미측정", "Not measured"),
            bar: typeof advScore === "number"
              ? { violated: 0, compliant: advScore, pending: Math.max(0, 100 - advScore), inactive: 0 }
              : {},
            meta: [
              { k: tr("예상 절감", "Est. Savings"), v: orPending(advPending, typeof advSavings === "number" ? `$${fmtNum(Math.round(advSavings))}/yr` : tr("미측정", "Not measured")) },
              { k: tr("기준", "Scope"), v: "Well-Architected" }
            ],
            onClick: () => activateRulesRail("adv-waf", { resetFilters: true })
          }
        ];

        kpiHost.setAttribute("aria-busy", String(kpiSpecs.some((spec) => spec.pending)));
        kpiSpecs.forEach((spec) => {
          const tile = mkEl("button", { type: "button", className: "cs-kpi-tile" });
          const head = mkEl("div", { className: "cs-kpi-head" });
          head.appendChild(mkEl("span", { className: "cs-kpi-label" }, spec.label));
          head.appendChild(mkEl("span", { className: "cs-kpi-arrow", "aria-hidden": "true" }, "→"));
          tile.appendChild(head);

          const mRow = mkEl("div", { className: "cs-kpi-metric-row" });
          mRow.appendChild(govFillText(mkEl("span", { className: "cs-kpi-val" }), orPending(spec.pending, spec.val), "96px"));
          mRow.appendChild(govFillText(mkEl("span", { className: "cs-kpi-unit" }), orPending(spec.pending, spec.unit), "52px"));
          tile.appendChild(mRow);

          tile.appendChild(buildStackBar(spec.bar, "is-compact", spec.label));

          const meta = mkEl("div", { className: "cs-kpi-meta" });
          spec.meta.forEach((m) => {
            const item = mkEl("span");
            item.appendChild(document.createTextNode(`${m.k} `));
            item.appendChild(govFillText(mkEl("strong"), m.v, "28px"));
            meta.appendChild(item);
          });
          tile.appendChild(meta);
          tile.addEventListener("click", spec.onClick);
          kpiHost.appendChild(tile);
        });

        // 2. 12-Framework Distribution Bars
        clearEl(fwHost);
        fwHost.setAttribute("aria-busy", String(fwPending));
        if (fwPending) {
          // Five main frameworks and the maturity group, as in the loaded list.
          for (let i = 0; i < 6; i += 1) {
            const row = mkEl("div", { className: "gov-fw-dist-row is-pending", "aria-hidden": "true" });
            ["58%", "100%", "64%"].forEach((width) => row.appendChild(govSkelLine(width)));
            fwHost.appendChild(row);
          }
        } else if (!fws.length) {
          fwHost.appendChild(mkEl("p", { className: "cell-muted", style: "margin:4px 0;font-size:12.5px" },
              tr("표준 기준 요약 데이터를 불러오지 못했습니다. 운영 DB 연결을 확인하거나 새로고침하세요.", "Unable to load framework summary. Verify operational database connectivity or refresh.")
          ));
        } else {
          const primaryKeys = ["msrc", "mcsb", "wara", "waf", "caf"];
          const primaryFws = primaryKeys.map((k) => fws.find((f) => f.key === k)).filter(Boolean);
          const maturityFws = fws.filter((f) => !primaryKeys.includes(f.key));

          const appendFwRow = (parent, f) => {
            const row = mkEl("button", { type: "button", className: "gov-fw-dist-row" });
            const nameCol = mkEl("div", { className: "gov-fw-dist-name" });
            nameCol.appendChild(mkEl("span", { className: "gov-fw-dist-label" }, tr(f.title_ko, f.title_en)));
            nameCol.appendChild(mkEl("span", { className: "gov-fw-dist-total" }, `${fmtNum(f.total)}건`));
            row.appendChild(nameCol);

            row.appendChild(buildStackBar({
              violated: f.auto_violated || 0,
              ...govFrameworkBar(f)
            }, "is-tall", `${tr(f.title_ko, f.title_en)} ${fmtNum(f.total)}`));

            const statCol = mkEl("div", { className: "gov-fw-dist-stats" });
            if (f.auto_violated > 0) {
              statCol.appendChild(mkEl("span", { className: "is-alert-txt" }, tr(`위반 ${fmtNum(f.auto_violated)}`, `Fail ${fmtNum(f.auto_violated)}`)));
            }
            if (f.interview_required > 0) {
              statCol.appendChild(mkEl("span", { className: "is-pending-txt" }, tr(`인터뷰 ${fmtNum(f.interview_required)}`, `IV ${fmtNum(f.interview_required)}`)));
            }
            if (f.awaiting_evidence > 0) {
              statCol.appendChild(mkEl("span", null, tr(`증적 ${fmtNum(f.awaiting_evidence)}`, `Evid ${fmtNum(f.awaiting_evidence)}`)));
            }
            if (f.disabled_count > 0) {
              statCol.appendChild(mkEl("span", null, tr(`OFF ${fmtNum(f.disabled_count)}`, `OFF ${fmtNum(f.disabled_count)}`)));
            }
            if (f.not_in_scope > 0) {
              statCol.appendChild(mkEl("span", null, tr(`대상외 ${fmtNum(f.not_in_scope)}`, `OOS ${fmtNum(f.not_in_scope)}`)));
            }
            if (f.total > f.sampled && f.sampled > 0) {
              statCol.appendChild(mkEl("span", null, tr(`(상위 ${fmtNum(f.sampled)})`, `(Top ${fmtNum(f.sampled)})`)));
            }
            row.appendChild(statCol);
            row.addEventListener("click", () => {
              selSetItem(null);
              activateRulesRail(f.rail_key || `fw-${f.key}`);
            });
            parent.appendChild(row);
          };

          primaryFws.forEach((f) => appendFwRow(fwHost, f));

          if (maturityFws.length) {
            const sumM = (field) => maturityFws.reduce((acc, x) => acc + (x[field] || 0), 0);
            const matRow = mkEl("button", {
              type: "button",
              className: "gov-fw-dist-row",
              "aria-expanded": maturityExpanded ? "true" : "false"
            });
            const mName = mkEl("div", { className: "gov-fw-dist-name" });
            mName.appendChild(mkEl("span", { className: "gov-fw-dist-label" }, tr(`성숙도 평가 (${maturityFws.length}종) ${maturityExpanded ? "▾" : "▸"}`, `Maturity Assessments (${maturityFws.length}) ${maturityExpanded ? "▾" : "▸"}`)));
            mName.appendChild(mkEl("span", { className: "gov-fw-dist-total" }, `${fmtNum(sumM("total"))}건`));
            matRow.appendChild(mName);
            matRow.appendChild(buildStackBar({
              violated: sumM("auto_violated"),
              ...govFrameworkBar(Object.fromEntries(GOV_FW_BAR_FIELDS.map((field) => [field, sumM(field)])))
            }, "is-tall", tr("성숙도 평가 7종 분포", "Maturity distribution")));
            const mStats = mkEl("div", { className: "gov-fw-dist-stats" });
            if (sumM("auto_violated") > 0) {
              mStats.appendChild(mkEl("span", { className: "is-alert-txt" }, tr(`위반 ${fmtNum(sumM("auto_violated"))}`, `Fail ${fmtNum(sumM("auto_violated"))}`)));
            }
            mStats.appendChild(mkEl("span", { className: "is-pending-txt" }, tr(`인터뷰 ${fmtNum(sumM("interview_required"))}`, `IV ${fmtNum(sumM("interview_required"))}`)));
            mStats.appendChild(mkEl("span", null, tr(`증적 ${fmtNum(sumM("awaiting_evidence"))}`, `Evid ${fmtNum(sumM("awaiting_evidence"))}`)));
            mStats.appendChild(mkEl("span", null, maturityExpanded ? tr("접기", "Collapse") : tr("7종 펼치기", "Expand 7")));
            matRow.appendChild(mStats);
            matRow.addEventListener("click", () => {
              maturityExpanded = !maturityExpanded;
              renderOverviewView(summaryData);
            });
            fwHost.appendChild(matRow);

            if (maturityExpanded) {
              const subBox = mkEl("div", { className: "gov-fw-maturity-expand" });
              maturityFws.forEach((f) => appendFwRow(subBox, f));
              fwHost.appendChild(subBox);
            }
          }
        }

        // What is known already stays on screen; the placeholders stand for the answers still to come.
        const appendPendingInsights = (host, pending) => {
          host.setAttribute("aria-busy", String(pending));
          if (!pending) return;
          for (let i = host.childElementCount; i < 4; i += 1) {
            const li = mkEl("li", { className: "gov-insight-item is-pending", "aria-hidden": "true" });
            ["62%", "88%"].forEach((width) => li.appendChild(govSkelLine(width)));
            host.appendChild(li);
          }
        };

        // 3. Immediate Action Priorities (Top 5)
        clearEl(prioHost);
        const priorities = [];
        const msrcFw = findFwStat("msrc");
        const mcsbFw = findFwStat("mcsb");
        const wafFw = findFwStat("waf");
        const waraFw = findFwStat("wara");

        if (msrcFw && msrcFw.auto_violated > 0) {
          priorities.push({
            title: tr(`[MSRC] 자동 위반 ${fmtNum(msrcFw.auto_violated)}건 조치 필요`, `[MSRC] ${fmtNum(msrcFw.auto_violated)} auto-detected violations`),
            sub: tr("실제 악용(KEV) 및 런타임 탐지 긴급 보안 권고입니다.", "Active KEV & runtime-detected critical advisories."),
            cta: tr("위반 보기", "View"),
            onClick: () => openFrameworkStatus("fw-msrc", "auto_violated")
          });
        }
        if (mcsbFw && mcsbFw.auto_violated > 0) {
          priorities.push({
            title: tr(`[MCSB] 클라우드 보안 기준 위반 ${fmtNum(mcsbFw.auto_violated)}건`, `[MCSB] ${fmtNum(mcsbFw.auto_violated)} security baseline violations`),
            sub: tr("자동 관측으로 확인된 보안 통제 미준수 항목입니다.", "Auto-observed cloud security control findings."),
            cta: tr("위반 보기", "View"),
            onClick: () => openFrameworkStatus("fw-mcsb", "auto_violated")
          });
        }
        if (wafFw && wafFw.interview_required > 0) {
          priorities.push({
            title: tr(`[WAF] 우선 확인 인터뷰 요청 ${fmtNum(wafFw.interview_required)}건`, `[WAF] ${fmtNum(wafFw.interview_required)} priority interviews`),
            sub: tr("자동 관측이 어려운 조직·비용·아키텍처 기준을 에이전트 인터뷰로 확정합니다.", "Confirm manual architecture controls via agent interview."),
            cta: tr("기준 열기", "Open"),
            onClick: () => activateRulesRail("fw-waf")
          });
        }
        if (rulesShield) priorities.push({
          title: tr(`[구독 보안 가드] 핵심 공격 경로 차단 규칙 ${fmtNum(rulesShield)}건`, `[Subscription Guard] ${fmtNum(rulesShield)} attack-path rules`),
          sub: rulesLocked != null
            ? tr(`긴급·높음 필수 잠금과 절대 잠금 ${fmtNum(rulesLocked)}종을 점검합니다.`, `Critical and high mandatory rules, ${fmtNum(rulesLocked)} of them locked for good.`)
            : tr("긴급·높음 필수 잠금 보안 기준을 점검합니다.", "Critical and high mandatory rules."),
          cta: tr("가드 보기", "Inspect"),
          onClick: () => triggerQuickRuleFilter("subscription-shield")
        });
        if (waraFw && waraFw.disabled_count > 0) {
          priorities.push({
            title: tr(`[WARA] 미활성 신뢰성 기준 ${fmtNum(waraFw.disabled_count)}건 검토`, `[WARA] Review ${fmtNum(waraFw.disabled_count)} disabled reliability rules`),
            sub: tr("구독 워크로드에 필요한 복원력 점검 항목의 활성화 여부를 검토하세요.", "Review optional reliability controls for activation."),
            cta: tr("WARA 열기", "Open"),
            onClick: () => activateRulesRail("fw-wara")
          });
        }

        priorities.slice(0, 5).forEach((p, idx) => {
          const li = mkEl("li", { className: "gov-insight-item" });
          const copy = mkEl("div", { className: "gov-insight-copy" });
          copy.appendChild(mkEl("span", { className: "gov-insight-rank" }, String(idx + 1)));
          const txt = mkEl("div", { className: "gov-insight-text" });
          txt.appendChild(mkEl("span", { className: "gov-insight-title" }, p.title));
          txt.appendChild(mkEl("span", { className: "gov-insight-sub" }, p.sub));
          copy.appendChild(txt);
          li.appendChild(copy);
          const btn = mkEl("button", { type: "button", className: "cs-btn cs-btn-sm", "data-action-surface": "none" }, `${p.cta} →`);
          btn.addEventListener("click", p.onClick);
          li.appendChild(btn);
          prioHost.appendChild(li);
        });
        appendPendingInsights(prioHost, fwPending || rulesPending);

        // 4. Unapplied / Expansion Coverage Card
        clearEl(expHost);
        const plannedFws = fws.filter((f) => f.group === "planned");
        const outOfScopeFw = govBusiestFramework(fws, "not_in_scope");
        const outOfScopeName = outOfScopeFw ? tr(outOfScopeFw.title_ko, outOfScopeFw.title_en) : "";
        const expansionItems = [
          {
            show: rulesOptional > 0,
            dot: "is-inactive",
            title: tr(`선택 활성화 가능한 탐지 규칙 ${fmtNum(rulesOptional)}건`, `${fmtNum(rulesOptional)} optional disabled detection rules`),
            sub: tr("수집 카탈로그의 보통·낮음 규칙은 운영 필요에 따라 개별 활성화할 수 있습니다.", "Medium/low catalog rules can be selectively enabled."),
            cta: tr("비활성 보기", "View OFF"),
            onClick: () => triggerQuickRuleFilter("disabled")
          },
          {
            show: rulesNoEvaluator > 0,
            dot: "is-inactive",
            title: tr(`FDAI가 평가하지 않는 수집 규칙 ${fmtNum(rulesNoEvaluator)}건`, `${fmtNum(rulesNoEvaluator)} collected rules that FDAI does not evaluate`),
            sub: tr("Azure Policy 정의에서 수집한 기준입니다. Azure Policy에 할당해야 준수 여부를 확인할 수 있습니다.", "These come from Azure Policy definitions. Assign the policy in Azure Policy to check them."),
            cta: tr("비활성 보기", "View OFF"),
            onClick: () => triggerQuickRuleFilter("disabled")
          },
          {
            dot: "is-pending",
            show: totals.not_in_scope > 0 && Boolean(outOfScopeFw),
            title: tr(`구독 내 대상 리소스 없음 ${fmtNum(totals.not_in_scope)}건 (정상 제외)`, `${fmtNum(totals.not_in_scope)} out-of-scope controls (excluded)`),
            sub: tr(
              `현재 연결된 구독에 해당 리소스 유형이 없어 자동 제외된 기준입니다. 가장 많은 ${outOfScopeName}에 ${fmtNum(outOfScopeFw?.not_in_scope)}건이 있습니다.`,
              `Excluded because the target Azure resource types are absent. ${outOfScopeName} holds the most, ${fmtNum(outOfScopeFw?.not_in_scope)}.`
            ),
            cta: tr("목록 보기", "View list"),
            onClick: () => openFrameworkStatus(outOfScopeFw.rail_key || `fw-${outOfScopeFw.key}`, "not_in_scope")
          },
          {
            show: plannedFws.length > 0,
            dot: "is-pending",
            title: tr(`수동 전용 · 관측 어댑터 준비 중 (${plannedFws.length}종)`, `Manual-only / Adapter planned (${plannedFws.length})`),
            sub: tr("WAF 성숙도 · FinOps · DevOps 기준은 좌측 접힘 그룹에서 인터뷰·증적 점검으로 시작할 수 있습니다.", "WAF Maturity, FinOps, and DevOps start with guided interviews."),
            cta: tr("FinOps 열기", "Open"),
            onClick: () => activateRulesRail("fw-finops")
          },
          {
            dot: "is-compliant",
            show: waraFw?.disabled_count > 0,
            title: tr(`WARA 규칙 비활성(OFF) ${fmtNum(waraFw?.disabled_count)}건`, `WARA disabled controls: ${fmtNum(waraFw?.disabled_count)}`),
            sub: tr("자동 점검 대상 중 아직 켜지지 않은 신뢰성 기준을 단계적으로 관찰 모드로 전환하세요.", "Gradually enable reliability checks in shadow mode."),
            cta: tr("WARA 보기", "Open WARA"),
            onClick: () => activateRulesRail("fw-wara")
          }
        ];

        expansionItems.filter((e) => e.show).forEach((e) => {
          const li = mkEl("li", { className: "gov-insight-item" });
          const copy = mkEl("div", { className: "gov-insight-copy" });
          const dotWrap = mkEl("span", { className: `cs-stack-dot ${e.dot}`, style: "margin-top:5px" });
          copy.appendChild(dotWrap);
          const txt = mkEl("div", { className: "gov-insight-text" });
          txt.appendChild(mkEl("span", { className: "gov-insight-title" }, e.title));
          txt.appendChild(mkEl("span", { className: "gov-insight-sub" }, e.sub));
          copy.appendChild(txt);
          li.appendChild(copy);
          const btn = mkEl("button", { type: "button", className: "cs-btn cs-btn-sm", "data-action-surface": "none" }, e.cta);
          btn.addEventListener("click", e.onClick);
          li.appendChild(btn);
          expHost.appendChild(li);
        });
        appendPendingInsights(expHost, fwPending || rulesPending);
      }

      function loadAndRenderGovRulesOverview(force) {
        if (force) {
          fwSummarySettled = false;
          advSummarySettled = false;
        }
        const requests = [fetchFrameworksSummary(Boolean(force)), fetchAdvisorSummary(Boolean(force))];
        // The security figures are part of this view, so no other tab has to be opened first.
        if (window.fdaiV1Live && typeof loadLiveSecurityPosture === "function") requests.push(loadLiveSecurityPosture());
        renderOverviewView(fwSummaryCache);
        window.__govMandatoryMonitoring?.loadCount();
        return Promise.all(requests);
      }

      function fillVisualSkeleton(host) {
        clearEl(host);
        const head = mkEl("div", { className: "gov-visual-summary-head is-pending" });
        head.appendChild(govSkelLine("32%"));
        const grid = mkEl("div", { className: "gov-visual-summary-grid is-pending" });
        for (let i = 0; i < 3; i += 1) grid.appendChild(govSkelLine("100%"));
        host.append(head, grid);
      }

      // Per-Framework 3-Column Visual Summary (Above Detail Table)
      function renderGovFrameworkVisualSummary(fwKey, fw, pending = false) {
        const host = document.getElementById("govFwVisualSummary");
        const scopeBtn = document.getElementById("govFwHideOutOfScopeBtn");
        if (!host) return;
        host.setAttribute("aria-busy", String(pending));
        if (pending) {
          host.hidden = false;
          host.setAttribute("data-collapsed", fwVisualCollapsed ? "true" : "false");
          if (scopeBtn) scopeBtn.hidden = true;
          fillVisualSkeleton(host);
          return;
        }
        if (!fw || !Array.isArray(fw.items) || !fw.items.length) {
          clearEl(host);
          host.hidden = true;
          if (scopeBtn) scopeBtn.hidden = true;
          return;
        }
        host.hidden = false;
        host.setAttribute("data-collapsed", fwVisualCollapsed ? "true" : "false");

        const items = fw.items;
        const total = items.length;
        const counts = {
          auto_violated: 0,
          auto_compliant: 0,
          operator_interviewed: 0,
          interview_satisfied: 0,
          interview_required: 0,
          awaiting_evidence: 0,
          not_in_scope: 0,
          auto_observed: 0,
          partially_observed: 0,
          unobservable_manual: 0
        };
        const domCounts = new Map();
        const isEn = typeof isGovEnglishLocale === "function" && isGovEnglishLocale();
        items.forEach((it) => {
          const st = String(it.assessmentState || "");
          if (st in counts) counts[st] += 1;
          else counts.awaiting_evidence += 1;
          if (govFrameworkTierMatches("compliant", it) && st === "operator_interviewed") counts.interview_satisfied += 1;
          const tier = String(it.observationEvidence?.observability_tier || "");
          if (tier === "auto_observed") counts.auto_observed += 1;
          else if (tier === "partially_observed") counts.partially_observed += 1;
          else if (tier === "unobservable_manual") counts.unobservable_manual += 1;
          const dom = isEn ? (it.domainEn || it.domain || "General") : (it.domainKo || it.domain || "일반 기준");
          domCounts.set(dom, (domCounts.get(dom) || 0) + 1);
        });

        if (scopeBtn) {
          const hasOos = counts.not_in_scope > 0;
          scopeBtn.hidden = !hasOos;
          scopeBtn.setAttribute("aria-pressed", hideOutOfScope ? "true" : "false");
          scopeBtn.textContent = hideOutOfScope
            ? tr(`대상 외 숨김 중 (${counts.not_in_scope}건)`, `Hiding OOS (${counts.not_in_scope})`)
            : tr(`대상 외 숨기기 (${counts.not_in_scope}건)`, `Hide OOS (${counts.not_in_scope})`);
        }

        clearEl(host);
        const head = mkEl("div", { className: "gov-visual-summary-head" });
        const meta = mkEl("div", { className: "gov-visual-summary-meta" });
        meta.appendChild(mkEl("strong", null, tr("기준 분포 요약", "Control Summary")));
        meta.appendChild(mkEl("span", null, tr(`표시 기준 ${fmtNum(total)}건`, `${fmtNum(total)} controls`)));
        if (counts.auto_violated > 0) meta.appendChild(mkEl("span", { style: "color:var(--sig-sec-text);font-weight:600" }, tr(`위반 ${fmtNum(counts.auto_violated)}건`, `Violated ${fmtNum(counts.auto_violated)}`)));
        if (counts.interview_required > 0) meta.appendChild(mkEl("span", null, tr(`인터뷰 필요 ${fmtNum(counts.interview_required)}건`, `Interview ${fmtNum(counts.interview_required)}`)));
        if (counts.not_in_scope > 0) meta.appendChild(mkEl("span", null, tr(`대상 리소스 없음 ${fmtNum(counts.not_in_scope)}건`, `Out of scope ${fmtNum(counts.not_in_scope)}`)));
        head.appendChild(meta);

        const toggleBtn = mkEl("button", { type: "button", className: "cs-btn cs-btn-sm", "data-action-surface": "none" },
          fwVisualCollapsed ? tr("요약 펼치기 ▾", "Expand Summary ▾") : tr("요약 접기 ▴", "Collapse Summary ▴")
        );
        toggleBtn.addEventListener("click", () => {
          fwVisualCollapsed = !fwVisualCollapsed;
          host.setAttribute("data-collapsed", fwVisualCollapsed ? "true" : "false");
          toggleBtn.textContent = fwVisualCollapsed ? tr("요약 펼치기 ▾", "Expand Summary ▾") : tr("요약 접기 ▴", "Collapse Summary ▴");
        });
        head.appendChild(toggleBtn);
        host.appendChild(head);

        const grid = mkEl("div", { className: "gov-visual-summary-grid" });
        const curTier = document.getElementById("govFwTierFilter")?.value || "all";
        const curDom = document.getElementById("govFwDomainFilter")?.value || "all";

        // Col 1: Assessment State Distribution (click to cross-filter)
        const col1 = mkEl("div", { className: "gov-vsum-col" });
        col1.appendChild(mkEl("div", { className: "gov-vsum-col-title" }, tr("1. 평가 상태 분포 (클릭 필터)", "1. Status Distribution (Click)")));
        const stList = mkEl("div", { className: "cs-bar-list" });
        const stRows = [
          { label: tr("자동 위반", "Violated"), val: counts.auto_violated, cls: "is-violated", filterVal: "auto_violated" },
          { label: tr("준수 · 완료", "Compliant"), val: counts.auto_compliant + counts.interview_satisfied, cls: "is-compliant", filterVal: "compliant" },
          { label: tr("응답 · 준수 외", "Answered, not met"), val: counts.operator_interviewed - counts.interview_satisfied, cls: "is-pending", filterVal: "interview_open" },
          { label: tr("인터뷰 필요", "Interview"), val: counts.interview_required, cls: "is-pending", filterVal: "interview_required" },
          { label: tr("증적 대기", "Evidence"), val: counts.awaiting_evidence, cls: "is-pending", filterVal: "awaiting_evidence" },
          { label: tr("대상 없음", "Out of Scope"), val: counts.not_in_scope, cls: "is-inactive", filterVal: "not_in_scope" }
        ];
        stRows.forEach((r) => {
          const btn = mkEl("button", {
            type: "button",
            className: `cs-bar-btn${curTier === r.filterVal && r.val > 0 ? " is-active" : ""}`
          });
          btn.appendChild(mkEl("span", { className: "cs-bar-label" }, r.label));
          const track = mkEl("span", { className: "cs-bar-track" });
          const fill = mkEl("span", { className: `cs-bar-fill ${r.cls}` });
          fill.style.width = `${pct(r.val, total).toFixed(1)}%`;
          track.appendChild(fill);
          btn.appendChild(track);
          btn.appendChild(mkEl("span", { className: "cs-bar-num" }, fmtNum(r.val)));
          btn.addEventListener("click", () => {
            const sel = document.getElementById("govFwTierFilter");
            if (!sel || sel.hidden) return;
            sel.value = sel.value === r.filterVal ? "all" : r.filterVal;
            sel.dispatchEvent(new Event("change"));
          });
          stList.appendChild(btn);
        });
        col1.appendChild(stList);
        grid.appendChild(col1);

        // Col 2: Domain Breakdown (click to cross-filter)
        const col2 = mkEl("div", { className: "gov-vsum-col" });
        col2.appendChild(mkEl("div", { className: "gov-vsum-col-title" }, tr("2. 도메인별 항목 (클릭 필터)", "2. By Domain (Click)")));
        const domList = mkEl("div", { className: "cs-bar-list" });
        const sortedDoms = [...domCounts.entries()].sort((a, b) => b[1] - a[1]).slice(0, 5);
        const maxDom = sortedDoms.length ? sortedDoms[0][1] : 1;
        sortedDoms.forEach(([domName, cnt]) => {
          const shortDom = isEn ? domName : String(domName).replace(/\s*\([^)]*\)\s*/g, "").trim();
          const btn = mkEl("button", {
            type: "button",
            className: `cs-bar-btn${curDom === domName ? " is-active" : ""}`
          });
          btn.appendChild(mkEl("span", { className: "cs-bar-label", title: domName }, shortDom || domName));
          const track = mkEl("span", { className: "cs-bar-track" });
          const fill = mkEl("span", { className: "cs-bar-fill is-compliant" });
          fill.style.width = `${pct(cnt, maxDom).toFixed(1)}%`;
          track.appendChild(fill);
          btn.appendChild(track);
          btn.appendChild(mkEl("span", { className: "cs-bar-num" }, fmtNum(cnt)));
          btn.addEventListener("click", () => {
            const sel = document.getElementById("govFwDomainFilter");
            if (!sel) return;
            sel.value = sel.value === domName ? "all" : domName;
            sel.dispatchEvent(new Event("change"));
          });
          domList.appendChild(btn);
        });
        col2.appendChild(domList);
        grid.appendChild(col2);

        // Col 3: Observability Coverage & Next Action
        const col3 = mkEl("div", { className: "gov-vsum-col" });
        col3.appendChild(mkEl("div", { className: "gov-vsum-col-title" }, tr("3. 관측 · 적용 커버리지", "3. Observability Coverage")));
        col3.appendChild(buildStackBar({
          violated: counts.auto_violated,
          compliant: counts.auto_observed,
          pending: counts.partially_observed + counts.unobservable_manual,
          inactive: counts.not_in_scope
        }, "is-compact", tr("관측 커버리지", "Observability coverage")));
        const kvList = mkEl("div", { className: "gov-vsum-kv-list" });
        [
          [tr("자동 관측 완료", "Auto Observed"), `${fmtNum(counts.auto_observed)}건 (${pct(counts.auto_observed, total).toFixed(0)}%)`],
          [tr("일부 속성 관측", "Partially Observed"), `${fmtNum(counts.partially_observed)}건 (${pct(counts.partially_observed, total).toFixed(0)}%)`],
          [tr("수동 · 인터뷰 대상", "Manual / Interview"), `${fmtNum(counts.unobservable_manual)}건 (${pct(counts.unobservable_manual, total).toFixed(0)}%)`],
          [tr("구독 내 대상 없음", "Not in Scope"), `${fmtNum(counts.not_in_scope)}건 (${pct(counts.not_in_scope, total).toFixed(0)}%)`]
        ].forEach(([k, v]) => {
          const kv = mkEl("div", { className: "gov-vsum-kv" });
          kv.appendChild(mkEl("span", null, k));
          kv.appendChild(mkEl("strong", null, v));
          kvList.appendChild(kv);
        });
        col3.appendChild(kvList);

        const acts = mkEl("div", { className: "gov-vsum-actions" });
        if (counts.not_in_scope > 0) {
          const oosQuick = mkEl("button", { type: "button", className: "cs-btn cs-btn-sm", "data-action-surface": "none" },
            hideOutOfScope ? tr("대상 외 다시 보기", "Show OOS") : tr(`대상 외 숨기기 (${counts.not_in_scope}건)`, `Hide OOS (${counts.not_in_scope})`)
          );
          oosQuick.addEventListener("click", () => {
            hideOutOfScope = !hideOutOfScope;
            renderFrameworkMatrix(fwKey);
          });
          acts.appendChild(oosQuick);
        }
        if (acts.childElementCount) col3.appendChild(acts);
        grid.appendChild(col3);

        host.appendChild(grid);
      }

      // Detection Rules 3-Column Visual Summary (Above Rules Table)
      function renderGovRulesVisualSummary() {
        const host = document.getElementById("govRulesVisualSummary");
        if (!host) return;
        const total = typeof rulesLiveTotal === "number" ? rulesLiveTotal : RULES.length;
        const pending = !total && rulesTotalPending();
        host.setAttribute("aria-busy", String(pending));
        const coverageEl = document.getElementById("govRulesCoverage");
        if (coverageEl && !total) {
          clearEl(coverageEl);
          if (pending) coverageEl.appendChild(govSkelLine("64%"));
          coverageEl.hidden = !pending;
        }
        if (!total && !pending) {
          clearEl(host);
          host.hidden = true;
          return;
        }
        host.hidden = false;
        host.setAttribute("data-collapsed", rulesVisualCollapsed ? "true" : "false");
        if (pending) {
          fillVisualSkeleton(host);
          return;
        }

        const enabled = typeof rulesLiveEnabledTotal === "number" ? rulesLiveEnabledTotal : RULES.filter((r) => r.enabled).length;
        const disabled = typeof rulesLiveDisabledTotal === "number" ? rulesLiveDisabledTotal : Math.max(0, total - enabled);
        const mandatory = typeof rulesLiveMandatoryTotal === "number" ? rulesLiveMandatoryTotal : RULES.filter((r) => r.mandatoryActive).length;
        const optEnabled = Math.max(0, enabled - mandatory);
        const locked = typeof rulesLiveLockedMandatory === "number" ? rulesLiveLockedMandatory : null;
        const shield = typeof rulesLiveSubShield === "number" ? rulesLiveSubShield : null;

        const sevFacets = document.getElementById("govRuleActState")?.value === "detected" && rulesLiveDetectedSeverity
          ? rulesLiveDetectedSeverity
          : rulesLiveSeverityFacets;
        const hasLiveSev = typeof sevFacets === "object" && sevFacets !== null;
        const sevCounts = hasLiveSev
          ? {
              긴급: Number(sevFacets.critical || 0),
              높음: Number(sevFacets.high || 0),
              보통: Number(sevFacets.medium || 0),
              낮음: Number(sevFacets.low || 0)
            }
          : { 긴급: 0, 높음: 0, 보통: 0, 낮음: 0 };
        if (!hasLiveSev) {
          RULES.forEach((r) => {
            if (r.severity in sevCounts) sevCounts[r.severity] += 1;
          });
        }
        const sevSampleTotal = Object.values(sevCounts).reduce((a, b) => a + b, 0) || 1;
        const curSev = document.getElementById("govRuleSev")?.value || "all";
        const curAct = document.getElementById("govRuleActState")?.value || "all";

        clearEl(host);
        const head = mkEl("div", { className: "gov-visual-summary-head" });
        const meta = mkEl("div", { className: "gov-visual-summary-meta" });
        meta.appendChild(mkEl("strong", null, tr("탐지 규칙 요약", "Detection Rules Summary")));
        if (typeof rulesLiveDetectedTotal === "number") {
          meta.appendChild(mkEl("span", null, tr(`탐지됨 ${fmtNum(rulesLiveDetectedTotal)}건`, `Violations found ${fmtNum(rulesLiveDetectedTotal)}`)));
        }
        meta.appendChild(mkEl("span", null, tr(`전체 ${fmtNum(total)}건`, `Total ${fmtNum(total)}`)));
        meta.appendChild(mkEl("span", null, tr(`활성 ${fmtNum(enabled)}건 (${pct(enabled, total).toFixed(1)}%)`, `Enabled ${fmtNum(enabled)}`)));
        if (typeof rulesLiveEvaluatedTotal === "number") {
          meta.appendChild(mkEl("span", null, tr(`평가 ${fmtNum(rulesLiveEvaluatedTotal)}건`, `Evaluated ${fmtNum(rulesLiveEvaluatedTotal)}`)));
        }
        meta.appendChild(mkEl("span", null, tr(`필수 잠금 ${fmtNum(mandatory)}건`, `Mandatory ${fmtNum(mandatory)}`)));
        head.appendChild(meta);

        const toggleBtn = mkEl("button", { type: "button", className: "cs-btn cs-btn-sm", "data-action-surface": "none" },
          rulesVisualCollapsed ? tr("요약 펼치기 ▾", "Expand Summary ▾") : tr("요약 접기 ▴", "Collapse Summary ▴")
        );
        toggleBtn.addEventListener("click", () => {
          rulesVisualCollapsed = !rulesVisualCollapsed;
          host.setAttribute("data-collapsed", rulesVisualCollapsed ? "true" : "false");
          toggleBtn.textContent = rulesVisualCollapsed ? tr("요약 펼치기 ▾", "Expand Summary ▾") : tr("요약 접기 ▴", "Collapse Summary ▴");
        });
        head.appendChild(toggleBtn);
        host.appendChild(head);

        const grid = mkEl("div", { className: "gov-visual-summary-grid" });

        // Col 1: Activation status
        const col1 = mkEl("div", { className: "gov-vsum-col" });
        col1.appendChild(mkEl("div", { className: "gov-vsum-col-title" }, tr("1. 활성화 정책 분포 (클릭 필터)", "1. Activation Policy")));
        const actList = mkEl("div", { className: "cs-bar-list" });
        [
          { label: tr("필수 잠금", "Mandatory"), val: mandatory, cls: "is-violated", quick: "mandatory", matchAct: "mandatory" },
          { label: tr("선택 활성", "Enabled"), val: optEnabled, cls: "is-compliant", quick: "optional-enabled", matchAct: "optional|enabled" },
          { label: tr("비활성 (OFF)", "Disabled"), val: disabled, cls: "is-inactive", quick: "disabled", matchAct: "disabled" }
        ].forEach((row) => {
          const btn = mkEl("button", { type: "button", className: `cs-bar-btn${curAct === row.matchAct ? " is-active" : ""}` });
          btn.appendChild(mkEl("span", { className: "cs-bar-label" }, row.label));
          const track = mkEl("span", { className: "cs-bar-track" });
          const fill = mkEl("span", { className: `cs-bar-fill ${row.cls}` });
          fill.style.width = `${Math.max(row.val > 0 ? 3 : 0, pct(row.val, total)).toFixed(1)}%`;
          track.appendChild(fill);
          btn.appendChild(track);
          btn.appendChild(mkEl("span", { className: "cs-bar-num" }, fmtNum(row.val)));
          btn.addEventListener("click", () => triggerQuickRuleFilter(curAct === row.matchAct ? "all" : row.quick));
          actList.appendChild(btn);
        });
        col1.appendChild(actList);
        grid.appendChild(col1);

        // Col 2: Severity distribution (from loaded window)
        const col2 = mkEl("div", { className: "gov-vsum-col" });
        col2.appendChild(mkEl("div", { className: "gov-vsum-col-title" }, tr("2. 심각도별 필터 (클릭 필터)", "2. By Severity")));
        const sevList = mkEl("div", { className: "cs-bar-list" });
        [
          { key: "긴급", label: tr("긴급", "Critical"), cls: "is-violated" },
          { key: "높음", label: tr("높음", "High"), cls: "is-pending" },
          { key: "보통", label: tr("보통", "Medium"), cls: "is-compliant" },
          { key: "낮음", label: tr("낮음", "Low"), cls: "is-inactive" }
        ].forEach((s) => {
          const cnt = sevCounts[s.key] || 0;
          const btn = mkEl("button", { type: "button", className: `cs-bar-btn${curSev === s.key ? " is-active" : ""}` });
          btn.appendChild(mkEl("span", { className: "cs-bar-label" }, s.label));
          const track = mkEl("span", { className: "cs-bar-track" });
          const fill = mkEl("span", { className: `cs-bar-fill ${s.cls}` });
          fill.style.width = `${pct(cnt, sevSampleTotal).toFixed(1)}%`;
          track.appendChild(fill);
          btn.appendChild(track);
          btn.appendChild(mkEl("span", { className: "cs-bar-num" }, fmtNum(cnt)));
          btn.addEventListener("click", () => {
            const sel = document.getElementById("govRuleSev");
            if (!sel) return;
            sel.value = sel.value === s.key ? "all" : s.key;
            sel.dispatchEvent(new Event("change"));
          });
          sevList.appendChild(btn);
        });
        col2.appendChild(sevList);
        grid.appendChild(col2);

        // Col 3: Security Guard & Floor
        const col3 = mkEl("div", { className: "gov-vsum-col" });
        col3.appendChild(mkEl("div", { className: "gov-vsum-col-title" }, tr("3. 핵심 보안 기준 현황", "3. Core Security Floor")));
        col3.appendChild(buildStackBar({ violated: mandatory, compliant: optEnabled, pending: 0, inactive: disabled }, "is-compact", tr("규칙 활성 비율", "Rule activation")));
        const kvList = mkEl("div", { className: "gov-vsum-kv-list" });
        [
          [tr("구독 보안 가드", "Subscription Guard"), shield != null ? `${fmtNum(shield)}건` : tr("미측정", "Not measured")],
          [tr("절대 잠금 보안 바닥", "Constitutional Floor"), locked != null ? `${fmtNum(locked)}종` : tr("미측정", "Not measured")],
          [tr("현재 활성화율", "Activation Rate"), `${pct(enabled, total).toFixed(1)}%`]
        ].forEach(([k, v]) => {
          const kv = mkEl("div", { className: "gov-vsum-kv" });
          kv.appendChild(mkEl("span", null, k));
          kv.appendChild(mkEl("strong", null, v));
          kvList.appendChild(kv);
        });
        col3.appendChild(kvList);
        const acts = mkEl("div", { className: "gov-vsum-actions" });
        const guardBtn = mkEl("button", { type: "button", className: "cs-btn cs-btn-sm", "data-action-surface": "none" }, tr("구독 보안 가드 보기", "Open Guard"));
        guardBtn.addEventListener("click", () => triggerQuickRuleFilter("subscription-shield"));
        acts.appendChild(guardBtn);
        col3.appendChild(acts);
        grid.appendChild(col3);

        host.appendChild(grid);
      }

      // Wire Side Rail Collapse Toggle + Overview Refresh + Out-of-scope Toggle
      const sideToggleBtn = document.getElementById("govRulesSideRailToggleBtn");
      const shell = document.getElementById("govRulesShell");
      const rulesPanel = document.querySelector('.panel-view[data-panel-id="rules"]');
      if (sideToggleBtn && shell && rulesPanel) {
        sideToggleBtn.addEventListener("click", () => {
          const collapsed = shell.getAttribute("data-subrail-collapsed") === "true";
          const nextCollapsed = !collapsed;
          shell.setAttribute("data-subrail-collapsed", nextCollapsed ? "true" : "false");
          rulesPanel.setAttribute("data-side-rail-open", nextCollapsed ? "false" : "true");
          sideToggleBtn.setAttribute("aria-pressed", nextCollapsed ? "false" : "true");
          sideToggleBtn.textContent = nextCollapsed ? tr("좌측 메뉴 펼치기", "Show Menu") : tr("좌측 메뉴 접기", "Hide Menu");
        });
      }

      const refreshBtn = document.getElementById("govOverviewRefreshBtn");
      if (refreshBtn) {
        refreshBtn.addEventListener("click", () => loadAndRenderGovRulesOverview(true));
      }

      const scopeToggleBtn = document.getElementById("govFwHideOutOfScopeBtn");
      if (scopeToggleBtn) {
        scopeToggleBtn.addEventListener("click", () => {
          hideOutOfScope = !hideOutOfScope;
          if (activeRail && activeRail.startsWith("fw-")) {
            renderFrameworkMatrix(activeRail);
          }
        });
      }

      // Expose hooks for 02-rules.js & 03-render-framework-matrix.js
      window.__renderGovRulesSideRail = renderGovRulesSideRail;
      window.fdaiRefreshGovRulesSideRail = () => renderGovRulesSideRail(getCurrentRulesSection(activeRail), activeRail);
      window.__refreshGovRulesOverview = refreshOverviewParts;
      window.__loadAndRenderGovRulesOverview = loadAndRenderGovRulesOverview;
      window.__renderGovFrameworkVisualSummary = renderGovFrameworkVisualSummary;
      window.__renderGovRulesVisualSummary = renderGovRulesVisualSummary;
      window.__govShouldHideOutOfScope = () => hideOutOfScope;
      window.__invalidateGovOverviewCache = () => { fwSummaryCache = null; };

      // Pre-warm summary and initial side rail on load
      const initParams = new URLSearchParams(window.location.search);
      const hasExplicitRulesFilter = Boolean(
        initParams.get("framework") || initParams.get("item") || initParams.get("cat")
        || initParams.get("view") === "mandatory" || initParams.get("sev") || initParams.get("act") || initParams.get("q")
      );
      if (!hasExplicitRulesFilter && (activeGovernancePanelId() === "rules" || window.location.pathname.endsWith("/governance/rules") || window.location.pathname.endsWith("/governance"))) {
        activateRulesRail("rules-overview");
        window.requestAnimationFrame(() => {
          const p = new URLSearchParams(window.location.search);
          if (!p.get("framework") && !p.get("item") && activeGovernancePanelId() === "rules" && activeRail !== "rules-overview") {
            activateRulesRail("rules-overview");
          }
        });
      } else {
        renderGovRulesSideRail(getCurrentRulesSection(activeRail), activeRail);
        fetchFrameworksSummary(false);
        fetchAdvisorSummary(false);
      }
    })();
