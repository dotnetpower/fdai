    function renderFrameworkMatrix(fwKey) {
      const set = (id, text) => { const el = document.getElementById(id); if (el) el.textContent = text; };
      const tbody = document.getElementById("govFwTbody");
      const sumEl = document.getElementById("govFwSummaryText");
      if (isGovernanceLiveMode() && !loadedLiveFrameworks.has(fwKey)) {
        set("govFwTitle", "프레임워크 기준 평가 (Live 실측 조회 중...)");
        set("govFwDesc", "프레임워크 통제 기준을 조회하고 있습니다.");
        set("govFwCount", "조회 중...");
        if (sumEl) sumEl.textContent = "실측 프레임워크 기준 불러오는 중...";
        if (tbody) {
          clearEl(tbody);
          const tr = mkEl("tr");
          tr.appendChild(mkEl("td", { colspan: "5", style: "text-align:center;color:var(--cs-text-soft);padding:20px" }, "프레임워크 통제 항목을 불러오는 중..."));
          tbody.appendChild(tr);
        }
        return;
      }
      const fw = FRAMEWORKS[fwKey];
      if (!fw) return;
      set("govFwTitle", fw.title);
      const fwDescEl = document.getElementById("govFwDesc");
      if (fwDescEl) {
        if (fw.metaStrip && typeof window.fdaiRenderMetaStrip === "function") {
          window.fdaiRenderMetaStrip(fwDescEl, fw.metaStrip);
        } else {
          fwDescEl.textContent = fw.desc || "";
        }
      }
      if (sumEl) {
        if (Array.isArray(fw.summaryItems) && fw.summaryItems.length && typeof window.fdaiRenderMetaStrip === "function") {
          window.fdaiRenderMetaStrip(sumEl, { compact: true, items: fw.summaryItems });
        } else {
          sumEl.textContent = fw.summaryText || String(fw.summary || "").replace(/<[^>]*>/g, "");
        }
      }

      const isEn = isGovEnglishLocale();
      const fwDisplayTitle = (it) => (isEn ? (it.titleEn || it.title || it.id) : (it.titleKo || it.title || it.id));
      const fwDisplayDomain = (it) => (isEn ? (it.domainEn || it.domain || "General") : (it.domainKo || it.domain || "일반 기준"));
      const domSel = document.getElementById("govFwDomainFilter");
      const tierSel = document.getElementById("govFwTierFilter");
      const ivBtn = document.getElementById("govFwAgentInterviewBtn");
      const isCsa = Boolean(fw.isCsaAssessment);
      const hasObsOrIv = isCsa || fw.items.some((it) => Boolean(it.observationEvidence || it.interviewRequest));
      if (tierSel) tierSel.hidden = !hasObsOrIv;
      if (ivBtn) {
        const pendingItems = fw.items.filter((it) =>
          isCsa
            ? (it.assessmentState === "interview_required" || it.assessmentState === "awaiting_evidence")
            : it.assessmentState === "interview_required"
        );
        const showIvBtn = isCsa || pendingItems.length > 0;
        ivBtn.hidden = !showIvBtn;
        if (showIvBtn) {
          const pendingCnt = pendingItems.length;
          ivBtn.textContent = pendingCnt > 0 ? `에이전트 인터뷰 (${pendingCnt}건 미식별)` : "에이전트 인터뷰 재검토";
          if (ivBtn.__fdaiClickHandler) ivBtn.removeEventListener("click", ivBtn.__fdaiClickHandler);
          ivBtn.__fdaiClickHandler = () => {
            const pending = pendingItems.slice(0, 5);
            const lines = pending.map((it, i) => `${i + 1}. [${it.id}] ${it.titleKo || it.title} (영역: ${it.domainKo || it.domain}, 담당: ${it.ownerSlot || "governance-owner"}, 선택지 ${(it.choices || []).length}개)`);
            const prompt = [
              `[아키텍처 평가 에이전트 인터뷰 요청: ${fw.title}]`,
              `현재 구독에서 자동 관측으로 확정되지 않은 미식별 문항에 대해 사용자 인터뷰를 진행해 주세요.`,
              `원칙: 한 번에 1~2문항씩 쉬운 한국어로 질문하고, 사용자의 답변을 공식 선택지 코드로 구조화해 확인을 받은 뒤 요약해 주세요. 자동 측정되지 않은 값을 임의로 추정하거나 통과 처리하지 마세요.`,
              ``,
              `우선 인터뷰 대상 문항 (상위 ${pending.length}건):`,
              ...lines
            ].join("\n");
            if (typeof window.fdaiOpenChatWithPrompt === "function") {
              window.fdaiOpenChatWithPrompt(prompt);
            }
          };
          ivBtn.addEventListener("click", ivBtn.__fdaiClickHandler);
        }
      }
      const domCacheKey = `${fwKey}:${isEn ? "en" : "ko"}`;
      if (domSel && domSel.getAttribute("data-fw-loaded") !== domCacheKey) {
        const domains = [...new Set(fw.items.map((it) => fwDisplayDomain(it)))];
        clearEl(domSel);
        domSel.appendChild(mkEl("option", { value: "all" }, isEn ? "Domain: All" : "도메인: 전체"));
        domains.forEach((d) => domSel.appendChild(mkEl("option", { value: d }, d)));
        domSel.setAttribute("data-fw-loaded", domCacheKey);
        if (tierSel) tierSel.value = "all";
      }
      const domVal = domSel?.value || "all";
      const tierVal = (hasObsOrIv && tierSel) ? (tierSel.value || "all") : "all";
      const q = (document.getElementById("govFwSearch")?.value || "").trim().toLowerCase();
      {
        const fwChips = [];
        if (domVal !== "all") fwChips.push({ label: `도메인: ${domVal}`, onRemove: () => { if (domSel) domSel.value = "all"; renderFrameworkMatrix(fwKey); } });
        if (tierVal !== "all") fwChips.push({ label: `방식/상태: ${tierVal}`, onRemove: () => { if (tierSel) tierSel.value = "all"; renderFrameworkMatrix(fwKey); } });
        if (q) fwChips.push({ label: `검색: ${q}`, onRemove: () => { const i = document.getElementById("govFwSearch"); if (i) i.value = ""; renderFrameworkMatrix(fwKey); } });
        renderActiveFilterBar("govFwActiveFilters", fwChips, () => {
          if (domSel) domSel.value = "all";
          if (tierSel) tierSel.value = "all";
          const i = document.getElementById("govFwSearch"); if (i) i.value = "";
          renderFrameworkMatrix(fwKey);
        });
      }
      const rows = fw.items.filter((it) => {
        const dLbl = fwDisplayDomain(it);
        if (domVal !== "all" && dLbl !== domVal) return false;
        if (tierVal === "auto_violated" && it.assessmentState !== "auto_violated") return false;
        if (tierVal === "interview_required" && it.assessmentState !== "interview_required" && it.assessmentState !== "awaiting_evidence") return false;
        if (tierVal === "operator_interviewed" && it.assessmentState !== "operator_interviewed") return false;
        if (tierVal === "automated" && it.automationTier !== "automated") return false;
        if (tierVal === "semi_automated" && it.automationTier !== "semi_automated") return false;
        if (tierVal === "manual_evidence" && it.automationTier !== "manual_evidence") return false;
        if (tierVal === "in_scope" && it.inScope === false) return false;
        if (tierVal === "not_in_scope" && it.assessmentState !== "not_in_scope") return false;
        if (tierVal !== "not_in_scope" && typeof window.__govShouldHideOutOfScope === "function" && window.__govShouldHideOutOfScope() && it.assessmentState === "not_in_scope") return false;
        if (q && !(it.id + " " + (it.titleKo || it.title || "") + " " + (it.titleEn || "") + " " + dLbl).toLowerCase().includes(q)) return false;
        return true;
      });
      if (typeof window.__renderGovFrameworkVisualSummary === "function") {
        window.__renderGovFrameworkVisualSummary(fwKey, fw);
      }
      set("govFwCount", fw.notMeasured ? "미측정" : `기준 ${rows.length}건`);
      if (!tbody) return;
      if (window.__govFwLastKey !== `${domCacheKey}|${domVal}|${tierVal}|${q}`) {
        window.__govFwLastKey = `${domCacheKey}|${domVal}|${tierVal}|${q}`;
        window.__govFwPage = 1;
      }
      const fwPageSize = Number(window.__govFwPageSize || 25);
      const fwTotalPages = Math.max(1, Math.ceil(rows.length / fwPageSize));
      const fwPage = Math.max(1, Math.min(fwTotalPages, Number(window.__govFwPage || 1)));
      window.__govFwPage = fwPage;
      clearEl(tbody);
      if (!rows.length) {
        const tr = mkEl("tr");
        tr.appendChild(mkEl("td", { colspan: "5", style: "text-align:center;color:var(--cs-text-soft);padding:20px" }, fw.emptyMessage || "일치하는 기준 항목이 없습니다."));
        tbody.appendChild(tr);
        const fwPager = document.getElementById("govFwPager");
        if (fwPager) fwPager.hidden = true;
        if (fw.notMeasured) clearRuleInspector("프레임워크 기준 미측정", fw.emptyMessage || "프레임워크 원장에 연결할 수 없습니다.");
        return;
      }
      const fwStart = (fwPage - 1) * fwPageSize;
      const fwSlice = rows.slice(fwStart, fwStart + fwPageSize);
      const frag = document.createDocumentFragment();
      fwSlice.forEach((it, idx) => {
        const dispTitle = fwDisplayTitle(it);
        const dispDomain = fwDisplayDomain(it);
        const tr = mkEl("tr", {
          className: `gov-rule-row${idx === 0 ? " is-selected" : ""}`,
          "data-select-fw-ctrl": it.id,
          "data-fdai-nav-row": "1",
          tabindex: "0"
        });
        const td1 = mkEl("td");
        td1.appendChild(mkEl("span", { className: "gov-rule-title" }, dispTitle));
        td1.appendChild(mkEl("span", { className: "gov-rule-id" }, it.id));
        tr.appendChild(td1);
        tr.appendChild(mkEl("td", { className: "cell-muted" }, dispDomain));
        tr.appendChild(mkEl("td", { style: "font-variant-numeric:tabular-nums" }, it.cov));
        const td4 = mkEl("td");
        td4.appendChild(mkStatusInline(it.tone || "neutral", it.status));
        tr.appendChild(td4);
        const td5 = mkEl("td");
        const chipWrap = mkEl("div", { className: "gov-chip-wrap" });
        if (it.citing && it.citing.length) {
          it.citing.slice(0, 3).forEach((rid) => {
            chipWrap.appendChild(mkEl("button", { type: "button", className: "gov-chip-btn", "data-jump-rule": rid }, rid));
          });
        } else {
          chipWrap.appendChild(mkEl("span", { className: "cell-muted" }, "수동 검토"));
        }
        td5.appendChild(chipWrap);
        tr.appendChild(td5);
        frag.appendChild(tr);
      });
      tbody.appendChild(frag);
      const fwPager = document.getElementById("govFwPager");
      if (fwPager && typeof window.fdaiRenderTablePager === "function") {
        window.fdaiRenderTablePager(fwPager, {
          total: rows.length,
          page: fwPage,
          pageSize: fwPageSize,
          pageSizes: [25, 50, 100],
          itemUnit: "개 기준",
          sticky: true,
          hideWhenSinglePage: true,
          ariaLabel: "표준 기준 평가 목록 페이지 이동",
          onPageChange: (nextPage) => {
            window.__govFwPage = nextPage;
            renderFrameworkMatrix(fwKey);
            const fwAnchor = document.getElementById("govFwToolbar");
            if (fwAnchor && typeof window.fdaiFastScrollTo === "function") {
              window.fdaiFastScrollTo(fwAnchor, { block: "start" });
            } else {
              fwAnchor?.scrollIntoView({ behavior: "smooth", block: "start" });
            }
          },
          onPageSizeChange: (nextSize) => {
            window.__govFwPageSize = nextSize;
            window.__govFwPage = 1;
            renderFrameworkMatrix(fwKey);
          }
        });
      }
      renderInspectorControl(fwKey, fwSlice[0]);
    }

    function governanceRulesRailKey(rawKey) {
      const key = String(rawKey || "").trim().toLowerCase().replace(/^fw-/, "");
      const aliases = {
        "azure-mcsb": "mcsb",
        "azure-caf": "caf",
        "azure-waf": "waf",
        "best-practice": "waf",
        best_practice: "waf",
        bestpractices: "waf",
        "azure-wara": "wara",
        "azure-casa": "casa",
        "alz": "alz-review",
        "azure-alz-review": "alz-review",
        "go-live": "golive",
        "azure-waf-golive": "golive",
        "mission_critical": "mission-critical",
        "mc": "mission-critical",
        "waf_maturity": "waf-maturity",
        "maturity": "waf-maturity",
        "finops-review": "finops",
        "devops-capability": "devops"
      };
      const canonical = aliases[key] || key;
      if (canonical === "overview" || canonical === "rules-overview") return "rules-overview";
      return /^(mcsb|caf|waf|wara|msrc|casa|alz-review|golive|mission-critical|waf-maturity|finops|devops)$/.test(canonical) ? `fw-${canonical}` : canonical;
    }

    let lastFwRail = "fw-mcsb";
    let lastSecRail = "sec-cves";

    function syncRulesTopSectionTabs(railKey) {
      const section = railKey === "rules-overview"
        ? "overview"
        : railKey === "mandatory-monitoring"
        ? "mandatory"
        : railKey.startsWith("fw-")
          ? "frameworks"
          : railKey.startsWith("sec-")
            ? "security"
            : railKey === "adv-waf"
              ? "advisor"
              : "rules";
      document.querySelectorAll("#govRulesTopNav [data-rules-section]").forEach((tab) => {
        const on = tab.getAttribute("data-rules-section") === section;
        tab.classList.toggle("is-active", on);
        tab.setAttribute("aria-selected", on ? "true" : "false");
      });
      const subNav = document.getElementById("govRulesSubNav");
      if (subNav) {
        let anySubVisible = false;
        subNav.querySelectorAll("[data-subnav-section]").forEach((strip) => {
          const show = strip.getAttribute("data-subnav-section") === section;
          strip.hidden = !show;
          if (show) anySubVisible = true;
        });
        subNav.hidden = !anySubVisible;
      }
      if (typeof syncRulesStickyHeaderOffset === "function") {
        window.requestAnimationFrame(syncRulesStickyHeaderOffset);
      }
    }

    function syncRulesStickyHeaderOffset() {
      const panel = document.querySelector('.panel-view[data-panel-id="rules"]');
      const nav = document.getElementById("govRulesTopNav");
      if (!panel || !nav) return;
      const h = Math.ceil(nav.getBoundingClientRect().height || 0);
      if (h > 0) {
        panel.style.setProperty("--gov-sticky-nav-h", `${h}px`);
      }
    }

    (function wireRulesStickyHeader() {
      const panel = document.querySelector('.panel-view[data-panel-id="rules"]');
      const main = document.getElementById("fdaiMain") || document.querySelector(".main-canvas");
      const nav = document.getElementById("govRulesTopNav");
      const topBtn = document.getElementById("govRulesScrollTopBtn");
      if (!panel || !nav) return;
      const getScrollY = () => Math.max(panel.scrollTop || 0, main ? (main.scrollTop || 0) : 0);
      const onScroll = () => {
        if (panel.hidden) return;
        const y = getScrollY();
        nav.classList.toggle("is-scrolled", y > 8);
        if (topBtn) topBtn.hidden = y < 180;
      };
      panel.addEventListener("scroll", onScroll, { passive: true });
      if (main) main.addEventListener("scroll", onScroll, { passive: true });
      if (topBtn) {
        topBtn.addEventListener("click", () => {
          if (typeof window.fdaiFastScrollTo === "function") {
            if (panel.scrollTop > 0) window.fdaiFastScrollTo(panel, { top: 0 });
            if (main && main.scrollTop > 0) window.fdaiFastScrollTo(main, { top: 0 });
          } else {
            if (panel.scrollTop > 0) panel.scrollTo({ top: 0, behavior: "smooth" });
            if (main && main.scrollTop > 0) main.scrollTo({ top: 0, behavior: "smooth" });
          }
        });
      }
      if (typeof ResizeObserver === "function") {
        const ro = new ResizeObserver(() => syncRulesStickyHeaderOffset());
        ro.observe(nav);
      }
      syncRulesStickyHeaderOffset();
      onScroll();
    })();

    function rulesSectionOfRail(railKey) {
      const rk = String(railKey || "");
      if (rk === "rules-overview") return "overview";
      if (rk === "mandatory-monitoring") return "mandatory";
      if (rk.startsWith("fw-")) return "frameworks";
      if (rk.startsWith("sec-")) return "security";
      if (rk === "adv-waf") return "advisor";
      return "rules";
    }

    function resetGovernanceSectionFilters(section) {
      if (section === "security") {
        const sEl = document.getElementById("govSecCveSearch");
        const sevEl = document.getElementById("govSecCveSev");
        const expEl = document.getElementById("govSecCveExploit");
        const priEl = document.getElementById("govSecCvePriority");
        const rtEl = document.getElementById("govSecCveRuntimeOnly");
        if (sEl) sEl.value = "";
        if (sevEl) sevEl.value = "all";
        if (expEl) expEl.value = "all";
        if (priEl) priEl.value = "ALL";
        if (rtEl) rtEl.checked = false;
        if (typeof secCveOffset !== "undefined") secCveOffset = 0;
        lastSecRail = "sec-cves";
      } else if (section === "mandatory") {
        window.__govMandatoryMonitoring?.resetFilters();
      } else if (section === "advisor") {
        if (window.fdaiAdvisor && typeof window.fdaiAdvisor.resetRulesFilters === "function") {
          window.fdaiAdvisor.resetRulesFilters();
        }
      } else if (section === "frameworks") {
        const fq = document.getElementById("govFwSearch");
        const fd = document.getElementById("govFwDomainFilter");
        const ft = document.getElementById("govFwTierFilter");
        if (fq) fq.value = "";
        if (fd) fd.value = "all";
        if (ft) ft.value = "all";
        window.__govFwLimit = 15;
      } else if (section === "rules") {
        const rq = document.getElementById("govRuleSearch");
        if (rq) rq.value = "";
        ["govRuleCat", "govRuleSev", "govRuleSrc", "govRuleMode", "govRuleActState"].forEach((id) => {
          const el = document.getElementById(id);
          if (el) el.value = "all";
        });
        window.__govShieldFamilyFilter = "all";
      }
    }

    function activateRulesRail(railKey, opts) {
      railKey = governanceRulesRailKey(railKey);
      let legacyActState = null;
      if (railKey === "rules-active") {
        railKey = "rules-all";
        legacyActState = "enabled";
      } else if (railKey === "rules-collected") {
        railKey = "rules-all";
        legacyActState = "disabled";
      }
      const prevSection = rulesSectionOfRail(activeRail);
      const nextSection = rulesSectionOfRail(railKey);
      const preserveFilters = Boolean(opts && opts.preserveFilters);
      const resetFilters = Boolean(opts && opts.resetFilters);
      const sectionChanged = prevSection !== nextSection;
      if (!applyingGovernanceUrlState && !preserveFilters && (sectionChanged || resetFilters)) {
        if (sectionChanged) resetGovernanceSectionFilters(prevSection);
        resetGovernanceSectionFilters(nextSection);
      }
      const railChanged = activeRail !== railKey;
      activeRail = railKey;
      if (railKey.startsWith("fw-")) lastFwRail = railKey;
      if (railKey.startsWith("sec-")) lastSecRail = railKey;
      syncRulesTopSectionTabs(railKey);
      document.querySelectorAll("[data-rule-rail]").forEach((btn) => {
        if (btn.closest("#govRulesQuickChips")) return;
        const on = btn.getAttribute("data-rule-rail") === railKey;
        btn.classList.toggle("is-active", on);
        if (on) {
          btn.setAttribute("aria-current", "page");
          if (btn.hasAttribute("aria-pressed")) btn.setAttribute("aria-pressed", "true");
        } else {
          btn.removeAttribute("aria-current");
          if (btn.hasAttribute("aria-pressed")) btn.setAttribute("aria-pressed", "false");
        }
      });
      const fwMorePop = document.getElementById("govCsaAssessmentsGroup");
      const fwMoreSummary = document.getElementById("govFwMaturitySummary");
      const fwMoreLabel = document.getElementById("govFwMaturitySummaryLabel");
      if (fwMorePop && fwMoreSummary && fwMoreLabel) {
        const activeMaturityBtn = fwMorePop.querySelector(`[data-rule-rail="${railKey}"]`);
        const isMaturityActive = Boolean(activeMaturityBtn);
        fwMoreSummary.classList.toggle("is-active", isMaturityActive);
        if (isMaturityActive) {
          const nameSpan = activeMaturityBtn.querySelector("span:first-child");
          fwMoreLabel.textContent = nameSpan ? nameSpan.textContent : "성숙도 평가 (7종)";
          fwMorePop.removeAttribute("open");
        } else {
          fwMoreLabel.textContent = "성숙도 평가 (7종)";
        }
      }
      const overviewPane = document.getElementById("govRulesOverviewPane");
      const catPane = document.getElementById("govRulesCatalogPane");
      const fwPane = document.getElementById("govFrameworkPane");
      const secPane = document.getElementById("govSecurityVulnPane");
      const advPane = document.getElementById("govAdvisorWafPane");
      const wasNonRulesPane = Boolean(catPane?.hidden);
      const loadAdvisor = railChanged || resetFilters || Boolean(advPane?.hidden);
      const isOverview = railKey === "rules-overview";
      const isFw = railKey.startsWith("fw-");
      const isSec = railKey.startsWith("sec-");
      const isAdv = railKey === "adv-waf";
      const isMon = railKey === "mandatory-monitoring";
      const monPane = document.getElementById("govMandatoryPane");
      if (monPane) monPane.hidden = !isMon;
      if (!isMon) window.__govMandatoryMonitoring?.hide();
      const policyBanner = document.getElementById("govMandatoryPolicyBanner");
      if (policyBanner) policyBanner.hidden = isOverview || isFw || isSec || isAdv || isMon;
      if (overviewPane) overviewPane.hidden = !isOverview;
      if (catPane) catPane.hidden = isOverview || isFw || isSec || isAdv || isMon;
      if (typeof window.__syncGovSubShieldHostVisibility === "function") {
        window.__syncGovSubShieldHostVisibility(railKey);
      }
      if (fwPane) fwPane.hidden = !isFw;
      if (secPane) secPane.hidden = !isSec;
      if (advPane) advPane.hidden = !isAdv;
      if (!isAdv && window.fdaiAdvisor && typeof window.fdaiAdvisor.closeDrawer === "function") window.fdaiAdvisor.closeDrawer();
      const railUrlPatch = { framework: isOverview ? null : (isFw ? railKey.replace(/^fw-/, "") : (railKey === "rules-all" ? "rules-all" : railKey)) };
      railUrlPatch.view = null;
      if (!isMon) railUrlPatch.control = null;
      if (!isAdv || resetFilters) Object.assign(railUrlPatch, { adv_pillar: null, adv_rule: null, adv_viewing: null, adv_sort: null, advisor_view: null });
      if (!isSec || resetFilters) Object.assign(railUrlPatch, { sec_q: null, sec_sev: null, sec_exp: null, sec_pri: null, sec_rt: null, sec_page: null, sec_limit: null });
      else if (railKey !== "sec-cves") Object.assign(railUrlPatch, { sec_page: null, sec_limit: null });
      if (!isFw || resetFilters) Object.assign(railUrlPatch, { fw_q: null, fw_domain: null, fw_tier: null });
      if (isOverview || isFw || isSec || isAdv || isMon || resetFilters) {
        Object.assign(railUrlPatch, { q: null, cat: null, sev: null, src: null, mode: null, act: null, shield_family: null });
      }
      if (isOverview || isFw || isSec || isAdv || isMon) {
        if (!applyingGovernanceUrlState && window.FdaiUrlState && activeGovernancePanelId() === "rules") {
          applyingGovernanceUrlState = true;
          try { window.FdaiUrlState.set(railUrlPatch); } finally { applyingGovernanceUrlState = false; }
        }
      }
      if (typeof window.__renderGovRulesSideRail === "function") {
        const secName = isOverview ? "overview" : (isFw ? "frameworks" : (isSec ? "security" : (isAdv ? "advisor" : (isMon ? "mandatory" : "rules"))));
        window.__renderGovRulesSideRail(secName, railKey);
      }
      if (isOverview) {
        if (activeGovernancePanelId() === "rules" && typeof window.__loadAndRenderGovRulesOverview === "function") {
          window.__loadAndRenderGovRulesOverview(false);
        }
      } else if (isFw) {
        renderFrameworkMatrix(railKey);
        if (typeof loadLiveFramework === "function") {
          loadLiveFramework(railKey, false);
        }
      } else if (isSec) {
        if (typeof renderSecurityGovernanceView === "function") {
          renderSecurityGovernanceView(railKey, {
            preserveOffset: Boolean(applyingGovernanceUrlState) && !resetFilters,
            preserveItem: Boolean(applyingGovernanceUrlState)
          });
        }
      } else if (isMon) {
        window.__govMandatoryMonitoring.show();
      } else if (isAdv) {
        if (loadAdvisor && window.fdaiAdvisor && typeof window.fdaiAdvisor.loadRulesPane === "function" && advPane) {
          window.fdaiAdvisor.loadRulesPane(advPane);
        }
      } else {
        const catSel = document.getElementById("govRuleCat");
        const srcSel = document.getElementById("govRuleSrc");
        const actSel = document.getElementById("govRuleActState");
        const resetSecurityCategory = catSel && catSel.value === "보안" && railKey !== "rules-security" && railKey !== "rules-subscription-shield";
        const resetSubShieldSource = srcSel && srcSel.value === "Subscription Shield" && railKey !== "rules-subscription-shield";
        const legacyApplied = legacyActState != null && actSel && actSel.value !== legacyActState;
        if (legacyActState != null && actSel) {
          actSel.value = legacyActState;
        }
        if (railKey === "rules-security") {
          if (catSel) catSel.value = "보안";
          if (srcSel && srcSel.value === "Subscription Shield") srcSel.value = "all";
          if (actSel) actSel.value = "all";
        } else if (railKey === "rules-subscription-shield") {
          if (catSel) catSel.value = "보안";
          if (srcSel) srcSel.value = "Subscription Shield";
          if (actSel) actSel.value = "all";
        } else {
          if (resetSecurityCategory) catSel.value = "all";
          if (resetSubShieldSource) srcSel.value = "all";
        }
        syncRulesFacetUrl(railUrlPatch);
        if (isGovernanceLiveMode() && typeof fetchLiveRulesPage === "function"
          && (railChanged || resetFilters || wasNonRulesPane || resetSecurityCategory || resetSubShieldSource || legacyApplied || (RULES.length === 0 && !rulesInfLoading))) {
          fetchLiveRulesPage({
            reset: true,
            origin: "",
            category: (railKey === "rules-security" || railKey === "rules-subscription-shield") ? "security" : "",
            framework: railKey === "rules-subscription-shield" ? "subscription-shield" : ""
          });
        }
        renderRulesTable();
      }
      if (railChanged && !applyingGovernanceUrlState) {
        const panel = document.querySelector('.panel-view[data-panel-id="rules"]');
        const main = document.getElementById("fdaiMain") || document.querySelector(".main-canvas");
        if (panel && panel.scrollTop > 0) panel.scrollTop = 0;
        if (main && main.scrollTop > 0) main.scrollTop = 0;
      }
    }

    window.fdaiActivateGovernanceRulesRail = activateRulesRail;
    document.querySelectorAll("#govRulesTopNav [data-rules-section]").forEach((tab) => {
      tab.addEventListener("click", () => {
        const sec = tab.getAttribute("data-rules-section") || "rules";
        selSetItem(null);
        if (sec === "overview") {
          activateRulesRail("rules-overview");
        } else if (sec === "mandatory") {
          activateRulesRail("mandatory-monitoring");
        } else if (sec === "frameworks") {
          activateRulesRail(lastFwRail || "fw-mcsb", { resetFilters: true });
        } else if (sec === "security") {
          activateRulesRail("sec-cves", { resetFilters: true });
        } else if (sec === "advisor") {
          activateRulesRail("adv-waf", { resetFilters: true });
        } else {
          activateRulesRail("rules-all", { resetFilters: true });
        }
      });
    });
    document.querySelectorAll("[data-rule-rail]").forEach((btn) => {
      if (btn.closest("#govRulesQuickChips") || btn.hasAttribute("data-rules-section")) return;
      btn.addEventListener("click", () => {
        selSetItem(null);
        activateRulesRail(btn.getAttribute("data-rule-rail") || "rules-all");
      });
    });
    function syncRulesFacetUrl(extraPatch) {
      if (applyingGovernanceUrlState || !window.FdaiUrlState || activeGovernancePanelId() !== "rules") return;
      const g = (id) => document.getElementById(id)?.value || "all";
      const qVal = (document.getElementById("govRuleSearch")?.value || "").trim();
      applyingGovernanceUrlState = true;
      try {
        window.FdaiUrlState.set({
          ...(extraPatch || {}),
          q: qVal || null,
          cat: g("govRuleCat") === "all" ? null : g("govRuleCat"),
          sev: g("govRuleSev") === "all" ? null : g("govRuleSev"),
          src: g("govRuleSrc") === "all" ? null : g("govRuleSrc"),
          mode: g("govRuleMode") === "all" ? null : g("govRuleMode"),
          act: g("govRuleActState") === "all" ? null : g("govRuleActState")
        });
      } finally {
        applyingGovernanceUrlState = false;
      }
    }
    ["govRuleSearch", "govRuleCat", "govRuleSev", "govRuleSrc", "govRuleMode", "govRuleActState"].forEach((id) => {
      const el = document.getElementById(id);
      if (el) {
        if (el.tagName === "INPUT") {
          el.addEventListener("input", govDebounce(() => {
            if (isGovernanceLiveMode() && typeof fetchLiveRulesPage === "function") {
              fetchLiveRulesPage({ reset: true });
            } else {
              renderRulesTable();
            }
          }, 260));
        } else {
          el.addEventListener("change", () => {
            syncRulesFacetUrl();
            if (isGovernanceLiveMode() && typeof fetchLiveRulesPage === "function") {
              fetchLiveRulesPage({ reset: true });
            } else {
              renderRulesTable();
            }
          });
        }
      }
    });
    function syncRuleQuickChipsAndFilterBadge() {
      const qVal = (document.getElementById("govRuleSearch")?.value || "").trim();
      const cat = document.getElementById("govRuleCat")?.value || "all";
      const sev = document.getElementById("govRuleSev")?.value || "all";
      const src = document.getElementById("govRuleSrc")?.value || "all";
      const mode = document.getElementById("govRuleMode")?.value || "all";
      const actState = document.getElementById("govRuleActState")?.value || "all";
      const advActActive = actState !== "all" && !["mandatory", "optional|enabled", "disabled"].includes(actState);
      const advCnt = [src !== "all", mode !== "all", advActActive].filter(Boolean).length;
      const advBadge = document.getElementById("govRuleAdvFilterCount");
      if (advBadge) {
        advBadge.textContent = String(advCnt);
        advBadge.hidden = advCnt === 0;
      }
      const resetBtn = document.getElementById("govRuleReset");
      if (resetBtn) {
        const anyFilter = Boolean(
          qVal || cat !== "all" || sev !== "all" || src !== "all" || mode !== "all" || actState !== "all" || activeRail !== "rules-all"
        );
        resetBtn.hidden = !anyFilter;
      }
      let activeQuick = "";
      if (activeRail === "rules-subscription-shield" || (src === "Subscription Shield" && sev === "all" && mode === "all" && actState === "all")) {
        activeQuick = "subscription-shield";
      } else if (cat === "all" && sev === "all" && src === "all" && mode === "all" && actState === "all") {
        activeQuick = "all";
      } else if (actState === "mandatory" && cat === "all" && sev === "all" && src === "all" && mode === "all") {
        activeQuick = "mandatory";
      } else if (actState === "optional|enabled" && cat === "all" && sev === "all" && src === "all" && mode === "all") {
        activeQuick = "optional-enabled";
      } else if (actState === "disabled" && cat === "all" && sev === "all" && src === "all" && mode === "all") {
        activeQuick = "disabled";
      }
      document.querySelectorAll("#govRulesQuickChips [data-rule-quick]").forEach((chip) => {
        const on = chip.getAttribute("data-rule-quick") === activeQuick;
        chip.classList.toggle("is-active", on);
        chip.setAttribute("aria-pressed", on ? "true" : "false");
        if (on) chip.setAttribute("aria-current", "page");
        else chip.removeAttribute("aria-current");
      });
    }

    function relocateRulesFloatReopenBtn() {
      const panel = document.querySelector('.panel-view[data-panel-id="rules"]');
      const host = document.getElementById("govRulesDetailBtnHost");
      if (!panel || !host) return;
      const btn = panel.querySelector('.cs-float-reopen-btn[data-float-open-target="rules"]');
      if (!btn) return;
      if (btn.parentElement !== host) {
        host.appendChild(btn);
      }
      const labelKo = "상세";
      const targetTxt = isGovEnglishLocale() && window.fdaiV1I18n && typeof window.fdaiV1I18n.t === "function"
        ? window.fdaiV1I18n.t(labelKo, "Details")
        : labelKo;
      if (btn.textContent !== targetTxt) {
        btn.textContent = targetTxt;
      }
    }

    document.addEventListener("click", (e) => {
      if (!(e.target instanceof Element)) return;
      ["govMandatoryPolicyBanner", "govRulesGlossary", "govRuleAdvFilters", "govCsaAssessmentsGroup", "govRulesExportMenu"].forEach((id) => {
        const det = document.getElementById(id);
        if (det && det.hasAttribute("open") && !det.contains(e.target)) {
          det.removeAttribute("open");
        }
      });
    });

    document.getElementById("govRulesQuickChips")?.addEventListener("click", (e) => {
      if (!(e.target instanceof Element)) return;
      const chip = e.target.closest("[data-rule-quick]");
      if (!chip) return;
      const key = chip.getAttribute("data-rule-quick") || "all";
      selSetItem(null);
      if (key === "subscription-shield") {
        const nextRail = activeRail === "rules-subscription-shield" ? "rules-all" : "rules-subscription-shield";
        activateRulesRail(nextRail);
        syncRulesFacetUrl();
        return;
      }
      const setVal = (id, v) => { const el = document.getElementById(id); if (el) el.value = v; };
      setVal("govRuleSearch", "");
      setVal("govRuleCat", "all");
      setVal("govRuleSev", "all");
      setVal("govRuleSrc", "all");
      setVal("govRuleMode", "all");
      setVal("govRuleActState", "all");
      if (key === "mandatory") {
        setVal("govRuleActState", "mandatory");
      } else if (key === "optional-enabled") {
        setVal("govRuleActState", "optional|enabled");
      } else if (key === "disabled") {
        setVal("govRuleActState", "disabled");
      }
      let urlPatch = null;
      if (activeRail !== "rules-all") {
        activeRail = "rules-all";
        syncRulesTopSectionTabs("rules-all");
        if (typeof window.__syncGovSubShieldHostVisibility === "function") {
          window.__syncGovSubShieldHostVisibility("rules-all");
        }
        urlPatch = { framework: null };
      }
      syncRulesFacetUrl(urlPatch);
      renderRulesTable();
      if (isGovernanceLiveMode() && typeof fetchLiveRulesPage === "function") {
        fetchLiveRulesPage({
          reset: true,
          origin: "",
          category: "",
          framework: ""
        });
      }
    });

    document.getElementById("govRuleReset")?.addEventListener("click", () => {
      ["govRuleSearch", "govFwSearch", "govSecCveSearch"].forEach((id) => {
        const el = document.getElementById(id);
        if (el) el.value = "";
      });
      ["govRuleCat", "govRuleSev", "govRuleSrc", "govRuleMode", "govRuleActState", "govFwDomainFilter", "govFwTierFilter", "govSecCveSev", "govSecCveExploit"].forEach((id) => {
        const el = document.getElementById(id);
        if (el) el.value = "all";
      });
      const secPriEl = document.getElementById("govSecCvePriority");
      if (secPriEl) secPriEl.value = "ALL";
      const secRtEl = document.getElementById("govSecCveRuntimeOnly");
      if (secRtEl) secRtEl.checked = false;
      window.__govShieldFamilyFilter = "all";
      document.querySelectorAll("#govRulesQuickChips [data-rule-quick]").forEach((btn) => {
        const isAll = btn.getAttribute("data-rule-quick") === "all";
        btn.classList.toggle("is-active", isAll);
        btn.setAttribute("aria-pressed", String(isAll));
      });
      if (window.FdaiUrlState && activeGovernancePanelId() === "rules") {
        window.FdaiUrlState.set({
          q: null, cat: null, sev: null, src: null, mode: null, act: null,
          framework: null, fw_q: null, fw_domain: null, fw_tier: null,
          shield_family: null, sec_q: null, sec_sev: null, sec_exp: null, sec_pri: null, sec_rt: null, sec_page: null, sec_limit: null
        });
      }
      if (typeof activeRail === "string" && activeRail !== "rules-all" && typeof activateRulesRail === "function") {
        activateRulesRail("rules-all");
      } else if (isGovernanceLiveMode() && typeof fetchLiveRulesPage === "function") {
        fetchLiveRulesPage({ reset: true });
      }
      syncRulesFacetUrl();
      renderRulesTable();
      document.getElementById("govRuleSearch")?.focus();
    });
    const syncFwFilterUrl = () => {
      if (applyingGovernanceUrlState || !window.FdaiUrlState || activeGovernancePanelId() !== "rules") return;
      const d = document.getElementById("govFwDomainFilter")?.value || "all";
      const t = document.getElementById("govFwTierFilter")?.value || "all";
      const q = (document.getElementById("govFwSearch")?.value || "").trim();
      window.FdaiUrlState.set({
        fw_domain: d === "all" ? null : d,
        fw_tier: t === "all" ? null : t,
        fw_q: q || null
      });
    };
    ["govFwDomainFilter", "govFwTierFilter", "govFwSearch"].forEach((id) => {
      const el = document.getElementById(id);
      if (el) {
        if (el.tagName === "INPUT") {
          el.addEventListener("input", govDebounce(() => { syncFwFilterUrl(); renderFrameworkMatrix(activeRail); }, 220));
        } else {
          el.addEventListener("change", () => { syncFwFilterUrl(); renderFrameworkMatrix(activeRail); });
        }
      }
    });

    document.getElementById("govRulesTbody")?.addEventListener("click", (e) => {
      const target = e.target;
      if (!(target instanceof Element)) return;
      const toggleBtn = target.closest("[data-toggle-rule]");
      if (!toggleBtn) return;
      e.preventDefault();
      e.stopPropagation();
      const rid = toggleBtn.getAttribute("data-toggle-rule") || "";
      const rule = RULES.find((r) => r.id === rid);
      if (rule) {
        toggleRuleActivation(rid, !rule.enabled, "", toggleBtn);
      }
    });

    document.getElementById("govRulesWorkbench")?.addEventListener("click", (e) => {
      const target = e.target;
      if (!(target instanceof Element)) return;
      if (target.closest("[data-toggle-rule]")) return;
      const jumpRuleBtn = target.closest("[data-jump-rule]");
      if (jumpRuleBtn) {
        e.stopPropagation();
        const rid = jumpRuleBtn.getAttribute("data-jump-rule");
        const found = RULES.find((r) => r.id === rid);
        if (found) {
          selectedRuleId = found.id;
          activateRulesRail("rules-all");
          renderInspectorRule(found);
        }
        return;
      }
      const jumpFwBtn = target.closest("[data-jump-fw]");
      if (jumpFwBtn) {
        e.stopPropagation();
        const fk = jumpFwBtn.getAttribute("data-jump-fw");
        if (fk) activateRulesRail(fk);
        return;
      }
      const ruleRow = target.closest("[data-select-rule]");
      if (ruleRow) {
        const rid = ruleRow.getAttribute("data-select-rule");
        const found = RULES.find((r) => r.id === rid);
        if (found) {
          document.querySelectorAll("#govRulesTbody tr").forEach((tr) => {
            tr.classList.toggle("is-selected", tr === ruleRow);
            tr.setAttribute("aria-selected", String(tr === ruleRow));
          });
          renderInspectorRule(found);
          if (activeGovernancePanelId() === "rules") selSetItem(found.id);
        }
        return;
      }
      const fwRow = target.closest("[data-select-fw-ctrl]");
      if (fwRow) {
        const cid = fwRow.getAttribute("data-select-fw-ctrl");
        const fw = FRAMEWORKS[activeRail];
        const ctrl = fw?.items.find((it) => it.id === cid);
        if (ctrl) {
          document.querySelectorAll("#govFwTbody tr").forEach((tr) => tr.classList.toggle("is-selected", tr === fwRow));
          renderInspectorControl(activeRail, ctrl);
          if (activeGovernancePanelId() === "rules") selSetItem(`${activeRail}:${ctrl.id}`);
        }
      }
    });

    document.getElementById("inspQuickToggleBtn")?.addEventListener("click", (ev) => {
      const rule = RULES.find((r) => r.id === selectedRuleId);
      if (!rule) return;
      const memo = (document.getElementById("inspActReason")?.value || "").trim();
      toggleRuleActivation(rule.id, !rule.enabled, memo, ev.currentTarget);
    });

    document.getElementById("govEnforceMandatoryBtn")?.addEventListener("click", async (ev) => {
      const btn = ev.currentTarget;
      if (btn?.disabled) return;
      const epoch = governanceDataEpoch;
      const origTxt = btn.textContent;
      const accepted = await confirmGovernanceAction(btn, "필수 규칙 일괄 활성화 검토",
        isGovernanceLiveMode() ? "운영 원장의 긴급·높음 규칙을 일괄 활성화합니다. 서버 권한 검증 후 저장 응답을 확인하고 실측 목록을 다시 조회합니다." : "Sample의 긴급·높음 표본만 활성화합니다. 운영 요청은 보내지 않습니다.",
        () => epoch === governanceDataEpoch);
      if (!accepted || btn.disabled) return;
      btn.disabled = true;
      btn.textContent = "저장 상태 확인 중...";
      try {
        if (!isGovernanceLiveMode()) {
          RULES.forEach((r) => { if (isMandatorySeverity(r.severity)) { r.enabled = true; normalizeRuleActivation(r); } });
          renderRulesTable();
          showRuleToggleToast("Sample 필수 규칙 표시 변경 · 운영 요청 없음", "neutral");
          return;
        }
        const resp = await fetch("/api/v1/governance/rules/enforce-mandatory", {
          method: "POST",
          headers: {
            Accept: "application/json",
            "x-fdai-operator-token": "console-local-session",
            "x-fdai-actor": "console-v1-operator"
          }
        });
        const data = await resp.json();
        if (!resp.ok || !governanceMutationPersisted(data)) throw new Error("Mandatory rule persistence was not confirmed.");
        if (epoch !== governanceDataEpoch) return;
        window.__govRulesPageCache?.clear();
        await probeGovernanceApi("rules", true);
        showRuleToggleToast("일괄 저장 응답 수신 · 실측 목록 재조회 요청됨 (전체 적용 판정과 구분)", "neutral");
      } catch (error) {
        console.error("Governance mandatory rule synchronization could not be verified.", error);
        showRuleToggleToast("일괄 변경 완료를 확인하지 못했습니다. 원장을 새로 조회해 저장 여부를 확인하세요.", "sec");
      } finally {
        btn.textContent = origTxt;
        btn.disabled = false;
      }
    });

    const actReason = document.getElementById("inspActReason");
    const actLen = document.getElementById("inspActLen");
    const actBtn = document.getElementById("inspActSubmitBtn");
    const actFb = document.getElementById("inspActFeedback");
    function isValidReason(text) {
      const cleaned = text.replace(/\s+/g, " ").trim();
      return cleaned.length >= 20 && new Set(cleaned.replace(/\s/g, "")).size >= 4;
    }
    actReason?.addEventListener("input", () => {
      const raw = actReason.value.trim();
      if (actLen) actLen.textContent = String(raw.length);
      if (actBtn) actBtn.disabled = !isValidReason(raw);
    });
    actBtn?.addEventListener("click", () => {
      if (!actReason) return;
      const reason = actReason.value.replace(/\s+/g, " ").trim();
      if (!isValidReason(reason)) return;
      openGovernanceChatDraft(`규칙 ${selectedRuleId}의 활성 상태 변경 제안 초안을 검토해 주세요.\n사유: ${reason}\n실행·제출하지 말고 근거, 영향 범위, 승인 요건과 롤백 절차만 정리해 주세요.`, "inspActFeedback");
    });

    bindRowKeyboardActivation("govRulesTbody", "[data-select-rule]");
    bindRowKeyboardActivation("govFwTbody", "[data-select-fw-ctrl]");
    renderRulesTable();

    /* ── 2. Scope Draft Builder ───────────────────────────────────────────── */
    const SAMPLE_SCOPE_ENTRIES = [{ axis: "action", state: "included", subscription: "prod-core-kr", resource_group: "rg-orders-staging" }];
    const scopeEntries = deepClone(SAMPLE_SCOPE_ENTRIES);
    const MAX_SCOPE_DRAFT_ENTRIES = 50;
    const RG_NAME_PATTERN = /^[a-zA-Z0-9._()-]{1,90}$/;
    function setScopeFeedback(message, isWarn) {
      const fb = document.getElementById("scopeDraftFeedback");
      if (!fb) return;
      fb.textContent = message;
      fb.style.color = isWarn ? "var(--sig-sec-text)" : "var(--sig-live-text)";
      fb.hidden = !message;
    }
    function renderScopeJson() {
      const payload = JSON.stringify({ schema: "fdai.scope-draft.v1", mode: "proposal_only", entries: scopeEntries }, null, 2);
      const pre = document.getElementById("scopeDraftJson");
      const cnt = document.getElementById("scopeDraftCount");
      const cp = document.getElementById("scopeDraftCopyBtn");
      const listEl = document.getElementById("scopeDraftPreviewList");
      if (pre) renderGovCodeHost(pre, payload, "json", "PR 제출용 관리 범위 초안");
      if (cnt) cnt.textContent = String(scopeEntries.length);
      if (cp) cp.setAttribute("data-copy-text", payload);
      if (listEl) {
        clearEl(listEl);
        if (!scopeEntries.length) {
          const li = mkEl("li", { className: "gov-timeline-item" });
          li.appendChild(mkEl("strong", null, "추가된 관리 범위 초안 없음"));
          li.appendChild(mkEl("span", { className: "cell-muted" }, "위에서 적용 축과 구독·리소스 그룹을 선택해 초안을 추가하세요."));
          listEl.appendChild(li);
        } else {
          scopeEntries.forEach((it) => {
            const axisKo = it.axis === "monitoring" ? "관측 축" : "조치 축";
            const stateKo = it.state === "excluded" ? "제외 (차단)" : "포함 (허용)";
            const li = mkEl("li", { className: "gov-timeline-item" });
            li.appendChild(mkEl("strong", null, `${axisKo} · ${stateKo}`));
            li.appendChild(mkEl("span", { className: "cell-muted" }, `${it.subscription || "구독 미지정"}${it.resource_group ? ` / ${it.resource_group}` : " (구독 전체)"}`));
            listEl.appendChild(li);
          });
        }
      }
    }
    document.getElementById("scopeDraftRg")?.addEventListener("input", (ev) => {
      const el = ev.currentTarget;
      const val = (el.value || "").trim();
      const bad = Boolean(val) && !RG_NAME_PATTERN.test(val);
      el.setAttribute("aria-invalid", bad ? "true" : "false");
      if (bad) setScopeFeedback("리소스 그룹 이름은 영문·숫자·._()- 만 허용되며 최대 90자입니다.", true);
      else setScopeFeedback("", false);
    });
    document.getElementById("scopeDraftAddBtn")?.addEventListener("click", () => {
      const axis = document.getElementById("scopeDraftAxis")?.value || "action";
      const state = document.getElementById("scopeDraftState")?.value || "included";
      const sub = document.getElementById("scopeDraftSub")?.value || "prod-core-kr";
      const rg = (document.getElementById("scopeDraftRg")?.value || "").trim();
      if (rg && !RG_NAME_PATTERN.test(rg)) {
        setScopeFeedback("리소스 그룹 이름은 영문·숫자·._()- 만 허용되며 최대 90자입니다.", true);
        return;
      }
      if (scopeEntries.length >= MAX_SCOPE_DRAFT_ENTRIES) {
        setScopeFeedback(`범위 초안은 최대 ${MAX_SCOPE_DRAFT_ENTRIES}건까지 추가할 수 있습니다.`, true);
        return;
      }
      const dup = scopeEntries.some((it) => it.axis === axis && it.state === state && it.subscription === sub && (it.resource_group || "") === rg);
      if (dup) {
        setScopeFeedback("동일한 구독·리소스 그룹 항목이 이미 초안에 포함되어 있습니다.", true);
        return;
      }
      scopeEntries.push({ axis, state, subscription: sub, ...(rg ? { resource_group: rg } : {}) });
      renderScopeJson();
      setScopeFeedback(`초안에 추가되었습니다 (현재 ${scopeEntries.length}건 · PR 제출 전용).`, false);
    });
    document.getElementById("scopeDraftClearBtn")?.addEventListener("click", async (ev) => {
      const epoch = governanceDataEpoch;
      const draft = JSON.stringify(scopeEntries);
      const accepted = await confirmGovernanceAction(ev.currentTarget, "로컬 범위 초안 초기화",
        `현재 작성한 ${scopeEntries.length}개 항목을 삭제합니다. 이 화면의 미저장 초안만 바뀌며 운영 범위는 변경되지 않습니다.`,
        () => epoch === governanceDataEpoch && JSON.stringify(scopeEntries) === draft);
      if (!accepted) return;
      scopeEntries.length = 0;
      renderScopeJson();
      setScopeFeedback("범위 초안이 초기화되었습니다.", false);
    });
    renderScopeJson();

    /* ── 3. Architecture Real-DB Network Path BFS & Dynamic Scope Controls ── */
    let selectedArchNodeId = null;
    let archNodesById = new Map();
    let archCurrentNodes = [];
    let archCurrentEdges = [];
    let archCurrentScope = "all";
    let archActiveEdgeFilters = new Set(["traffic", "pe", "peering", "security"]);

    function truncateAsciiEllipsis(raw, maxLen) {
      let s = String(raw || "");
      if (isGovEnglishLocale() && s && window.fdaiV1I18n && typeof window.fdaiV1I18n.translate === "function") {
        s = window.fdaiV1I18n.translate(s);
      }
      const limit = Math.max(4, Number(maxLen || 16));
      let units = 0;
      let out = "";
      for (const ch of s) {
        const w = ch.charCodeAt(0) > 127 ? 1.75 : 1;
        if (units + w > limit) {
          return `${out.trimEnd()}…`;
        }
        out += ch;
        units += w;
      }
      return s;
    }

    function updateArchPath(syncUrl) {
      const srcId = document.getElementById("archPathSrc")?.value || "";
      const dstId = document.getElementById("archPathDst")?.value || "";
      const badge = document.getElementById("archPathBadge");
      const box = document.getElementById("archPathSteps");
      if (syncUrl && window.FdaiUrlState && activeGovernancePanelId() === "architecture") {
        window.FdaiUrlState.set({ view: "netpath", src: srcId || null, dst: dstId || null });
      }
      const setPathBadge = (tone, txt) => {
        if (!badge) return;
        clearEl(badge);
        badge.className = "cs-status-inline";
        badge.appendChild(mkStatusInline(tone, txt));
      };
      const mkLineageStep = (titleTxt, subTxt, rtype) => {
        const d = mkEl("div", { className: "lineage-step" });
        const head = mkEl("strong", { className: "gov-res-cell" });
        if (rtype) {
          head.appendChild(mkEl("img", { src: safeAssetPath(iconForResourceType(rtype)), width: "16", height: "16", alt: "" }));
        }
        head.appendChild(document.createTextNode(titleTxt));
        d.appendChild(head);
        d.appendChild(mkEl("span", { className: "cell-muted" }, subTxt));
        return d;
      };
      if (!srcId || !dstId || !archNodesById.has(srcId) || !archNodesById.has(dstId)) {
        setPathBadge("neutral", "실측 리소스 선택 대기");
        if (box) {
          clearEl(box);
          box.appendChild(mkLineageStep("출발 및 도착 리소스를 선택하세요", "현재 스코프의 온톨로지 연결 관계 위에서 최단 경로를 계산합니다."));
        }
        return;
      }
      if (srcId === dstId) {
        const n = archNodesById.get(srcId);
        setPathBadge("live", "동일 리소스 (0-Hop)");
        if (box) {
          clearEl(box);
          box.appendChild(mkLineageStep(`${n.display_name || n.name} · ${hResourceType(n.resource_type)}`, n.resource_group || n.location || "관측됨"));
        }
        return;
      }
      // Build undirected adjacency over real ontology_link edges[]
      const adj = new Map();
      archCurrentEdges.forEach((e) => {
        if (!adj.has(e.source)) adj.set(e.source, []);
        if (!adj.has(e.target)) adj.set(e.target, []);
        adj.get(e.source).push({ to: e.target, link_type: e.link_type, dir: "out" });
        adj.get(e.target).push({ to: e.source, link_type: e.link_type, dir: "in" });
      });
      const visited = new Set([srcId]);
      const parent = new Map();
      const queue = [srcId];
      let found = false;
      while (queue.length && !found) {
        const cur = queue.shift();
        const nbrs = adj.get(cur) || [];
        for (const edge of nbrs) {
          if (visited.has(edge.to)) continue;
          visited.add(edge.to);
          parent.set(edge.to, { prev: cur, link_type: edge.link_type, dir: edge.dir });
          if (edge.to === dstId) {
            found = true;
            break;
          }
          queue.push(edge.to);
        }
      }
      const srcNode = archNodesById.get(srcId);
      const dstNode = archNodesById.get(dstId);
      if (!found) {
        setPathBadge("neutral", "관측된 직접/경유 링크 없음");
        if (box) {
          clearEl(box);
          box.appendChild(mkLineageStep(`출발: ${srcNode.display_name || srcNode.name} · ${hResourceType(srcNode.resource_type)}`, srcNode.resource_group || srcNode.location || "-"));
          box.appendChild(mkEl("div", { className: "lineage-arrow" }, "✕ 현재 스코프의 온톨로지 연결 관계에서 경로가 관측되지 않았습니다"));
          box.appendChild(mkLineageStep(`도착: ${dstNode.display_name || dstNode.name} · ${hResourceType(dstNode.resource_type)}`, dstNode.resource_group || dstNode.location || "-"));
        }
        return;
      }
      const chain = [];
      let cur = dstId;
      while (cur !== srcId) {
        const step = parent.get(cur);
        chain.unshift({ nodeId: cur, via: step.link_type, dir: step.dir });
        cur = step.prev;
      }
      chain.unshift({ nodeId: srcId, via: null, dir: null });
      const hops = chain.length - 1;
      setPathBadge("live", `실측 연결 경로 확인 (${hops}-Hop)`);
      if (box) {
        clearEl(box);
        chain.forEach((step, idx) => {
          const n = archNodesById.get(step.nodeId) || { name: step.nodeId, resource_type: "Resource", resource_group: "", location: "" };
          if (step.via) {
            const arrow = step.dir === "out" ? "↓" : "↑";
            box.appendChild(mkEl("div", { className: "lineage-arrow" }, `${arrow} 연결 관계: ${hLinkType(step.via)}`));
          }
          box.appendChild(mkLineageStep(
            `${idx + 1}. ${n.display_name || n.name} · ${hResourceType(n.resource_type)}`,
            `${n.resource_group || n.subscription || "-"} · ${n.location || "global"} · Rev #${String(n.revision ?? 1)}`,
            n.resource_type
          ));
        });
      }
    }
    document.getElementById("archPathSrc")?.addEventListener("change", () => updateArchPath(true));
    document.getElementById("archPathDst")?.addEventListener("change", () => updateArchPath(true));

    document.getElementById("archScopeSelect")?.addEventListener("change", async (e) => {
      const nextScope = e.target.value || "all";
      archCurrentScope = nextScope;
      selectedArchNodeId = null;
      window.__archLastDeepLinkedKey = "";
      window.__archLastFetchedItem = "";
      if (window.FdaiUrlState && activeGovernancePanelId() === "architecture") {
        window.FdaiUrlState.set({ scope: nextScope === "all" ? null : nextScope, node: null, item: null }, { push: true });
      }
      panelStates.delete("architecture");
      await probeGovernanceApi("architecture", true);
    });

    /* ── 4. Blast Radius Affected List synced to 1/2/3-Hop buttons ────────── */
    let lastBlastPayload = null;
    function applyBlastHopSelection(hop) {
      const panel = document.querySelector(".panel-view[data-panel-id='blast-radius']");
      if (!panel) return;
      panel.setAttribute("data-active-hop", String(hop));
      panel.querySelectorAll("[data-hop-btn]").forEach((b) => {
        const on = Number(b.getAttribute("data-hop-btn") || "1") === hop;
        b.classList.toggle("is-active", on);
        b.setAttribute("aria-pressed", on ? "true" : "false");
      });
      if (typeof window.__govRenderBlastSvg === "function") {
        window.__govRenderBlastSvg(hop);
      }
      panel.querySelectorAll("[data-hop-ring]").forEach((el) => {
        const r = Number(el.getAttribute("data-hop-ring") || "1");
        el.style.opacity = r <= hop ? "1" : "0.26";
      });
      let shown = 0;
      document.querySelectorAll("#tbl-blast-affected tbody tr").forEach((tr) => {
        const rHop = Number(tr.getAttribute("data-blast-hop") || "1");
        const vis = rHop <= hop;
        tr.hidden = !vis;
        if (vis) shown += 1;
      });
      const h1 = Number(lastBlastPayload?.hop_1 ?? 0);
      const h2 = Number(lastBlastPayload?.hop_2 ?? 0);
      const h3 = Number(lastBlastPayload?.hop_3 ?? 0);
      const cumCount = lastBlastPayload
        ? (hop === 1 ? h1 : (hop === 2 ? h1 + h2 : h1 + h2 + h3))
        : shown;
      const lbl = document.getElementById("govBlastListLabel");
      const cnt = document.getElementById("govBlastListCount");
      if (lbl) {
        lbl.textContent = lastBlastPayload
          ? hCleanParens(`${hop}단계 이내 표시 · 누적 ${cumCount.toLocaleString("ko-KR")}개`)
          : `${hop}단계 이내 표시`;
      }
      if (cnt) {
        clearEl(cnt);
        cnt.appendChild(mkStatusInline("live", lastBlastPayload
          ? `표시 ${shown}개 · ${hop}단계 누적 ${cumCount.toLocaleString("ko-KR")}개`
          : `표시 ${shown}개 리소스`));
      }
      const blastInspScope = document.getElementById("blastDetailInspector")
        || document.querySelector('body > aside.wb-col-inspector[data-blast-inspector="1"]')
        || panel;
      const statusEl = blastInspScope.querySelector("[data-ginsp-status]");
      if (statusEl && lastBlastPayload) {
        statusEl.textContent = `선택 ${hop}단계 (누적 ${cumCount.toLocaleString("ko-KR")}개) · 1단계 ${h1} · 2단계 ${h2} · 3단계 ${h3}`;
      }
    }
    document.querySelector(".panel-view[data-panel-id='blast-radius']")?.addEventListener("click", (e) => {
      if (!(e.target instanceof Element)) return;
      const btn = e.target.closest("[data-hop-btn]");
      if (!btn) return;
      const hop = Number(btn.getAttribute("data-hop-btn") || "1");
      applyBlastHopSelection(hop);
      if (!applyingGovernanceUrlState && window.FdaiUrlState && activeGovernancePanelId() === "blast-radius") {
        window.FdaiUrlState.set({ hop: hop === 1 ? null : String(hop) }, { push: true });
      }
    });

    /* ── 4b. Explicit Ontology & Architecture Graph-View Button Handlers ─── */
    document.querySelectorAll('.panel-view[data-panel-id="ontology"] [data-graph-view-btn]').forEach((btn) => {
      btn.addEventListener("click", () => {
        const v = btn.getAttribute("data-graph-view-btn") || "instance";
        const panel = document.querySelector('.panel-view[data-panel-id="ontology"]');
        if (!panel) return;
        if (typeof window.fdaiCloseFloatingDrawer === "function") {
          window.fdaiCloseFloatingDrawer(true);
        }
        panel.setAttribute("data-active-graph-view", v);
        panel.querySelectorAll("[data-graph-view-btn]").forEach((b) => {
          const on = b === btn;
          b.classList.toggle("is-active", on);
          b.setAttribute("aria-selected", String(on));
        });
        const ontoGrid = panel.querySelector("[data-onto-grid]");
        if (ontoGrid) {
          ontoGrid.hidden = (v === "knowledge" || v === "lineage");
          const hideTree = (v === "schema" || v === "semantic");
          ontoGrid.setAttribute("data-onto-hide-tree", hideTree ? "true" : "false");
          const instTreeAside = ontoGrid.querySelector("aside.graph-tree");
          if (instTreeAside) instTreeAside.hidden = hideTree;
        }
        panel.querySelectorAll("[data-graph-view-pane]").forEach((p) => {
          p.hidden = p.getAttribute("data-graph-view-pane") !== v;
        });
        if (window.FdaiUrlState && activeGovernancePanelId() === "ontology") {
          const tabAlias = v === "instance" ? "instances" : (v === "knowledge" ? "graph" : v);
          const curItem = String(window.FdaiUrlState.get().item || "");
          const urlPatch = { tab: tabAlias };
          if ((v !== "lineage" && curItem.startsWith("lin:")) || (v !== "knowledge" && curItem.startsWith("kg:"))) {
            urlPatch.item = null;
          }
          window.FdaiUrlState.set(urlPatch, { push: true });
        }
        const foot = panel.querySelector(".graph-canvas-foot span");
        if (foot) {
          const labelMap = {
            instance: "인스턴스 관계 그래프 활성 · 실시간 관측 리소스 기준",
            knowledge: "온톨로지 지식 그래프 활성 · 대상 유형 / 관계 유형 탐색",
            lineage: "Foundry+ 5단계 포렌식 데이터 계통 활성 · 원천 → 스냅샷 → 운영 이력",
            schema: "1-Hop 스키마 뷰 활성 · 대상 유형 ↔ 관계 유형 관계 정의",
            semantic: "시맨틱 맵 활성 · 4계층 운영 개념 및 허용 관계 분포"
          };
          foot.textContent = labelMap[v] || labelMap.instance;
        }
        if (v === "semantic" && ontoGrid) {
          const inspScope = (typeof getOntologyInspectorAside === "function" ? getOntologyInspectorAside() : null) || ontoGrid;
          const nEl = inspScope.querySelector("[data-ginsp-name]");
          const tEl = inspScope.querySelector("[data-ginsp-type]");
          const sEl = inspScope.querySelector("[data-ginsp-status]");
          if (nEl) nEl.textContent = "시맨틱 온톨로지 4계층 맵";
          if (tEl) tEl.textContent = "시맨틱 도메인 맵 (운영 원장 실측)";
          if (sEl) sEl.textContent = "의미 검증 전용 · 권한 부여 없음";
        }
        if (isGovernanceLiveMode() && typeof ensureOntologyTabHydrated === "function") {
          ensureOntologyTabHydrated(v);
        }
        if (typeof syncOntoRailToggle === "function") {
          syncOntoRailToggle(v);
        }
      });
    });

    function syncOntoRailToggle(viewKey) {
      const panel = document.querySelector('.panel-view[data-panel-id="ontology"]');
      const btn = document.getElementById("ontoRailToggleBtn");
      if (!panel || !btn) return;
      const v = viewKey || panel.getAttribute("data-active-graph-view") || "instance";
      const hasRail = v === "instance" || v === "lineage";
      btn.hidden = !hasRail;
      if (!hasRail) return;
      const host = v === "lineage"
        ? panel.querySelector(".lin-workbench")
        : panel.querySelector("[data-onto-grid]");
      const collapsed = host?.getAttribute("data-rail-collapsed") === "true";
      btn.setAttribute("aria-expanded", String(!collapsed));
      btn.textContent = collapsed ? "탐색기" : "탐색기 접기";
    }
    document.getElementById("ontoRailToggleBtn")?.addEventListener("click", (ev) => {
      ev.stopPropagation();
      const panel = document.querySelector('.panel-view[data-panel-id="ontology"]');
      if (!panel) return;
      const v = panel.getAttribute("data-active-graph-view") || "instance";
      const host = v === "lineage"
        ? panel.querySelector(".lin-workbench")
        : panel.querySelector("[data-onto-grid]");
      if (!host) return;
      const nextCollapsed = host.getAttribute("data-rail-collapsed") !== "true";
      host.setAttribute("data-rail-collapsed", nextCollapsed ? "true" : "false");
      syncOntoRailToggle(v);
      if (v === "lineage" && typeof scheduleLineageRender === "function") {
        window.requestAnimationFrame(() => scheduleLineageRender());
      }
    });
    syncOntoRailToggle("instance");
    // Clicking any empty canvas area in Ontology Studio immediately dismisses the floating right sidebar (unless explicitly pin-docked).
    document.querySelector('.panel-view[data-panel-id="ontology"]')?.addEventListener("click", (ev) => {
      if (!(ev.target instanceof Element)) return;
      const inCanvas = ev.target.closest(".onto-inst-canvas-frame, #fdaiOntologyKgViewport, [data-graph-view-pane='schema']");
      if (!inCanvas) return;
      if (ev.target.closest("g.graph-node, .svg-edge-group, button, a, input, select, textarea, details, summary, .cs-canvas-hud, .cs-canvas-popover, .onto-inst-overlay-top, #ontoSchemaControlBar, .cs-zoom-badge")) return;
      if (typeof window.fdaiCloseFloatingDrawer === "function" && !document.body.classList.contains("has-docked-inspector")) {
        window.fdaiCloseFloatingDrawer(true);
      }
    });

    function switchArchViewMode(v, syncUrl) {
      const panel = document.querySelector('.panel-view[data-panel-id="architecture"]');
      if (!panel) return;
      const paneKey = v === "netpath" ? "netpath" : "topo";
      panel.setAttribute("data-active-arch-view", paneKey);
      panel.querySelectorAll("[data-graph-view-btn]").forEach((b) => {
        const on = b.getAttribute("data-graph-view-btn") === paneKey;
        b.classList.toggle("is-active", on);
        b.setAttribute("aria-selected", String(on));
      });
      panel.querySelectorAll("[data-graph-view-pane]").forEach((p) => {
        p.hidden = p.getAttribute("data-graph-view-pane") !== paneKey;
      });
      if (syncUrl && window.FdaiUrlState && activeGovernancePanelId() === "architecture") {
        window.FdaiUrlState.set({ view: paneKey === "netpath" ? "netpath" : "topology" }, { push: true });
      }
      if (paneKey === "netpath") {
        updateArchPath(false);
        const nEl = panel.querySelector("[data-ginsp-name]");
        const sEl = panel.querySelector("[data-ginsp-status]");
        const badgeTxt = document.getElementById("archPathBadge")?.textContent?.trim() || "경로 추적 활성";
        if (nEl) nEl.textContent = "네트워크 경로 추적 (Source → Target)";
        if (sEl) sEl.textContent = badgeTxt;
      } else if (selectedArchNodeId && archNodesById.has(selectedArchNodeId)) {
        selectArchNode(selectedArchNodeId, { updateUrl: false });
      }
    }

    document.querySelectorAll('.panel-view[data-panel-id="architecture"] [data-graph-view-btn]').forEach((btn) => {
      btn.addEventListener("click", () => {
        const v = btn.getAttribute("data-graph-view-btn") || "topo";
        switchArchViewMode(v, true);
      });
    });

    /* ── 5. Promotion Gates 4-Evidence Checklist & Recall ─────────────────── */
    const PROMOS = {
      "aks-scale": {
        name: "aks.nodepool_autoscale · 4대 증거 체크리스트",
        badge: "승격 준비 완료",
        tone: "live",
        checks: [
          ["1. 정책 위반 0건 (Rego 불변식)", "0건 · 통과", "live"],
          ["2. 드라이런 사전 검증", "120/120 통과", "live"],
          ["3. 테스트된 롤백 시간", "18초 검증 완료", "live"],
          ["4. 최소 관찰 표본 · 기간", "120/50건 · 18.5/14일", "live"]
        ],
        recallNote: "4대 증거를 모두 충족해 승격 검토 PR 생성이 가능합니다. Enforce 전환 후에도 회귀 시 즉시 회수(Recall)가 최우선 작동합니다."
      },
      "kv-revoke": {
        name: "kv.firewall_temp_revoke · 4대 증거 체크리스트",
        badge: "조건 미충족 차단",
        tone: "sre",
        checks: [
          ["1. 정책 위반 0건 (Rego 불변식)", "0건 · 통과", "live"],
          ["2. 드라이런 사전 검증", "12/12 통과", "live"],
          ["3. 테스트된 롤백 시간", "9초 검증 완료", "live"],
          ["4. 최소 관찰 표본 · 기간", "12/30건 · 9.2/14일 (미달)", "sre"]
        ],
        recallNote: "최소 표본 30건 및 관찰 14일 요건을 채우지 못해 모의 검증(Shadow)에 유지됩니다."
      },
      "redis-flush": {
        name: "redis.stale_key_evict · 4대 증거 체크리스트",
        badge: "자동 적용 중 (Enforce)",
        tone: "live",
        checks: [
          ["1. 정책 위반 0건 (Rego 불변식)", "0건 · 유지 중", "live"],
          ["2. 드라이런 사전 검증", "84/84 통과", "live"],
          ["3. 테스트된 롤백 시간", "즉시 복구 검증", "live"],
          ["4. 최소 관찰 표본 · 기간", "84/50건 · 30/14일 완료", "live"]
        ],
        recallNote: "현재 자동 적용(Enforce)으로 운영 중입니다. 이상 감지 시 아래 버튼으로 즉시 회수(Recall) 강등을 요청할 수 있습니다."
      },
      "aks-drain": {
        name: "aks.spot_node_drain · 4대 증거 체크리스트",
        badge: "즉시 회수 활성 (Recall)",
        tone: "sec",
        checks: [
          ["1. 정책 위반 / 회귀 감시", "PDB 대기 초과 1건 (차단)", "sec"],
          ["2. 드라이런 사전 검증", "재검증 필요", "sre"],
          ["3. 테스트된 롤백 시간", "노드 uncordon 12초", "live"],
          ["4. 즉시 회수(Recall) 우선 규칙", "활성 (Shadow 강등 유지)", "sec"]
        ],
        recallNote: "즉시 회수(Recall)가 발동되어 예외 승인보다 우선해 모의 검증(Shadow)으로 강등된 상태입니다."
      }
    };
    const SAMPLE_PROMOS = deepClone(PROMOS);
    let activePromoId = "aks-scale";
    function renderPromoDetail(pid) {
      const p = PROMOS[pid];
      if (!p) return;
      activePromoId = pid;
      const n = document.getElementById("promoDetailName");
      const b = document.getElementById("promoDetailBadge");
      const ul = document.getElementById("promoChecklist");
      const note = document.getElementById("promoRecallNote");
      const fb = document.getElementById("promoActionFeedback");
      if (n) n.textContent = p.name;
      setBadgeEl(b, p.tone, p.badge, true);
      if (ul) {
        clearEl(ul);
        (p.checks || []).forEach(([label, val, tone]) => {
          const li = mkEl("li", { className: "gov-check-item" });
          li.appendChild(mkEl("span", null, label));
          li.appendChild(mkEl("span", { className: `cs-badge tone-${tone || "neutral"}` }, val));
          ul.appendChild(li);
        });
      }
      if (note) note.textContent = p.recallNote;
      if (fb) fb.hidden = true;
      const promoCard = document.getElementById("promoChecklist")?.closest(".insp-card");
      renderInspectorTechDetails(promoCard, [["조치 유형 ID", pid]], "promoTechDetails");
    }
    document.getElementById("govPromotionWorkbench")?.addEventListener("click", (e) => {
      if (!(e.target instanceof Element)) return;
      const cardBtn = e.target.closest("[data-promo-id]");
      if (cardBtn) {
        document.querySelectorAll("#govPromoList [data-promo-id]").forEach((b) => b.classList.toggle("is-active", b === cardBtn));
        const pid = cardBtn.getAttribute("data-promo-id") || "";
        renderPromoDetail(pid);
        if (pid && activeGovernancePanelId() === "promotion-gates") selSetItem(pid);
        return;
      }
      const filterBtn = e.target.closest("[data-promo-filter]");
      if (filterBtn) {
        const f = filterBtn.getAttribute("data-promo-filter") || "all";
        document.querySelectorAll("#govPromotionWorkbench [data-promo-filter]").forEach((b) => {
          const on = b === filterBtn;
          b.classList.toggle("is-active", on);
          b.setAttribute("aria-pressed", on ? "true" : "false");
        });
        document.querySelectorAll("#govPromoList [data-promo-id]").forEach((card) => {
          card.hidden = f !== "all" && card.getAttribute("data-promo-state") !== f;
        });
        if (!applyingGovernanceUrlState && window.FdaiUrlState && activeGovernancePanelId() === "promotion-gates") {
          window.FdaiUrlState.set({ gate_state: f === "all" ? null : f }, { push: true });
        }
      }
    });
    let promoRecallArmKey = "";
    document.getElementById("promoRecallBtn")?.addEventListener("click", async (ev) => {
      if (promoRecallArmKey) return;
      const target = activePromoId;
      const epoch = governanceDataEpoch;
      if (!PROMOS[target]) {
        showRuleToggleToast("검토할 실측 항목을 먼저 선택하세요.", "sre");
        return;
      }
      promoRecallArmKey = target;
      const accepted = await confirmGovernanceAction(ev.currentTarget, `${target} · 회수 요청 초안 검토`,
        "실제 회수는 Enforce 자동화를 중단하고 Shadow로 강등하는 정책 변경입니다. 이 버튼은 채팅에 검토 초안만 준비하며 실제 강등·제출·감사 기록은 수행하지 않습니다.",
        () => epoch === governanceDataEpoch && activePromoId === target && promoRecallArmKey === target);
      promoRecallArmKey = "";
      if (!accepted) return;
      openGovernanceChatDraft(`조치 ${target}의 Recall 요청 초안을 검토해 주세요.\n실행하거나 제출하지 말고 근거, 자동화 중단 영향, Shadow 강등, 승인 요건, 롤백 및 독립 검증 절차를 정리해 주세요.`, "promoActionFeedback");
    });
    document.getElementById("promoPrBtn")?.addEventListener("click", () => {
      openGovernanceChatDraft(`조치 ${activePromoId}의 승격 검토 PR 절차와 부족한 증거를 설명해 주세요. PR 생성, 승인, Enforce 승격은 실행하지 마세요.`, "promoActionFeedback");
    });
    renderPromoDetail("aks-scale");

    /* ── 6. Workflow Builder Template Switcher ────────────────────────────── */
    const WF_TEMPLATES = {
      "pg-pool": {
        name: "draft-pg-pool-advisory.yaml",
        n1: "pg_pool ≥ 90%",
        n2: "고위험(A3) 판정",
        n3: "침묵 시 자동 거부",
        n4: "Shadow 잠금",
        yaml: `name: draft-pg-pool-advisory\nmode: shadow # 모의 검증(Shadow) 잠금: 자동화 적용 심사 통과 전 실제 변경 차단\ntrigger: pg_pool_utilization >= 90% for 5m\nguard: Forseti.evaluate_policy(risk_class=A3, max_policy_escapes=0)\napproval: Var.require_human(role=sre_lead, quorum=1, no_self_approval=true, timeout=15m)\naction: Thor.execute_isolated(action_type=pg.adjust_pool_size, rollback_sec=18)\nverify: Vidar.verify_independent_metrics + Saga.seal_audit`
      },
      "aks-scale": {
        name: "draft-aks-predictive-scale.yaml",
        n1: "cpu_5m ≥ 90%",
        n2: "중위험(A2) 판정",
        n3: "SRE Lead 승인",
        n4: "Shadow 잠금",
        yaml: `name: draft-aks-predictive-scale\nmode: shadow # 모의 검증(Shadow) 잠금\ntrigger: freyr.cpu_5m_pct >= 90% and huginn.node_cpu_p95 >= 85%\nguard: Forseti.evaluate_policy(risk_class=A2, blast_radius_max_nodes=2)\napproval: Var.require_human(role=sre_lead, quorum=1, no_self_approval=true, timeout=10m)\naction: Thor.execute_isolated(action_type=aks.nodepool_autoscale, rollback_sec=24)\nverify: Vidar.verify_pod_readiness + Saga.seal_audit`
      },
      "kv-revoke": {
        name: "draft-kv-expired-acl-revoke.yaml",
        n1: "acl_expired > 0",
        n2: "보안(A3) 판정",
        n3: "보안 담당자 승인",
        n4: "Shadow 잠금",
        yaml: `name: draft-kv-expired-acl-revoke\nmode: shadow # 모의 검증(Shadow) 잠금\ntrigger: keyvault.ip_acl.expired_count > 0\nguard: Forseti.evaluate_policy(risk_class=A3, framework=MCSB-NS-02)\napproval: Var.require_human(role=security_owner, quorum=1, no_self_approval=true, timeout=15m)\naction: Thor.execute_isolated(action_type=kv.firewall_temp_revoke, rollback_sec=9)\nverify: Vidar.verify_private_endpoint_reachability + Saga.seal_audit`
      }
    };
    const SAMPLE_WF_TEMPLATES = deepClone(WF_TEMPLATES);
    let LIVE_WF_TEMPLATES = {};
    let localWorkflowDraftActive = false;
    function showWfValidation(msg) {
      const box = document.getElementById("wfValidationStatus");
      if (!box) return;
      box.textContent = msg;
      box.hidden = !msg;
    }
    function applyWfTemplate(key) {
      localWorkflowDraftActive = false;
      const pool = isGovernanceLiveMode() ? LIVE_WF_TEMPLATES : SAMPLE_WF_TEMPLATES;
      const tpl = pool[key];
      const set = (id, text) => { const el = document.getElementById(id); if (el) el.textContent = text; };
      if (!tpl) {
        set("wfActiveName", "워크플로 없음");
        renderGovCodeHost("wfYamlPreview", "# 선택된 워크플로가 없습니다.", "yaml", "워크플로 YAML 정의", "360px");
        showWfValidation("");
        return;
      }
      if (typeof window.__wfStudioLoadFromTemplate === "function") {
        window.__wfStudioLoadFromTemplate(tpl);
        const wfTitleKo = String(tpl.displayTitle || hWorkflowName(tpl.name || key || ""));
        showWfValidation(`템플릿 · ${wfTitleKo} ${isGovernanceLiveMode() ? "저장된" : "샘플"} 정의 로드 완료 · Shadow 잠금 유지`);
        return;
      }
      const wfName = String(tpl.name || tpl.file || key || "draft-shadow.yaml");
      const wfTitleKo = String(tpl.displayTitle || hWorkflowName(wfName));
      const n1 = String(tpl.n1 || "Heimdall 트리거");
      const n2 = String(tpl.n2 || "Forseti 정책 가드");
      const n3 = String(tpl.n3 || "Var 담당자 승인 필수");
      const n4 = String(tpl.n4 || "Shadow 잠금");
      const yamlBody = String(tpl.yaml || `name: ${wfName}\nmode: shadow`);
      set("wfActiveName", wfTitleKo);
      set("wfNode1Sub", n1);
      set("wfNode2Sub", n2);
      set("wfNode3Sub", n3);
      set("wfNode4Sub", n4);
      renderGovCodeHost("wfYamlPreview", yamlBody, "yaml", "워크플로 YAML 정의", "360px");
      if (isGovernanceLiveMode()) {
        const panel = document.querySelector('.panel-view[data-panel-id="workflow-builder"]');
        const dryBtn = document.getElementById("wfDryRunBtn");
        const prBtn = document.getElementById("wfPrGuideBtn");
        const stepsList = Array.isArray(tpl.steps) ? tpl.steps : [];
        const wfMode = String(tpl.mode || "shadow");
        setBadgeEl(document.getElementById("wfModeBadge"), wfMode === "shadow" ? "human" : "live", wfMode === "shadow" ? "Shadow 잠금" : wfMode, true);
        setBadgeEl(document.getElementById("wfDryRunBadge"), "neutral", "사전 검증(Dry-Run) 미측정", true);
        if (dryBtn) {
          ["data-drawer-title", "data-drawer-meta", "data-drawer-facts", "data-drawer-body"].forEach((attr) => dryBtn.removeAttribute(attr));
          dryBtn.setAttribute("data-ut-body", `${wfName}의 저장된 정의를 읽기 전용으로 확인합니다. 실제 Dry-Run이나 정책·안전장치 검증은 실행하지 않습니다.`);
        }
        if (prBtn) {
          ["data-drawer-title", "data-drawer-meta", "data-drawer-facts", "data-drawer-body"].forEach((attr) => prBtn.removeAttribute(attr));
          prBtn.setAttribute("data-ut-body", `${wfName}의 PR 검토 절차를 채팅 초안에 준비합니다. 파일 저장, PR 생성, 승인, 배포는 실행하지 않습니다.`);
        }
        if (panel) {
          const tree = panel.querySelector(".graph-tree");
          if (tree) {
            clearEl(tree);
            tree.appendChild(mkEl("div", { className: "tree-group-lbl" }, `실DB 워크플로 단계 (${stepsList.length}단계)`));
            const stages = [
              { label: `1. 트리거 (${n1})`, type: "Trigger Node", status: `mode=${wfMode}`, lineage: "Heimdall 관측 입력", note: `실DB 정의 ${wfName}의 진입 조건입니다.`, dot: "var(--sig-live)" },
              { label: `2. Forseti 가드 (${n2})`, type: "Policy Guard Node", status: "정책·영향 반경 검증", lineage: "Rego 정책 + 영향 반경 검증", note: tpl.antiScope || "고위험 변경은 자동 실행을 차단하고 담당자 승인 관문으로 분기합니다.", dot: "var(--sig-sre)" },
              { label: `3. Var 승인 관문`, type: "담당자 승인 관문", status: "명시적 승인 필수", lineage: "승인자 ≠ 실행자 분리", note: "운영자의 명시적 승인 없이는 4단계 실행으로 진행하지 않습니다.", dot: "var(--sig-human)" },
              { label: `4. 실행 (${n4})`, type: "Action Node", status: wfMode, lineage: stepsList.join(" → ") || "Shadow 잠금", note: "자동화 적용 심사 통과 전까지 Shadow 모드로 잠금 유지됩니다.", dot: "var(--sig-auto)" },
              { label: "5. Vidar · Saga 검증", type: "Verification + Audit", status: "독립 관측 · 감사 봉인", lineage: "실행 후 독립 지표 확인", note: "API 성공 응답이 아닌 독립 관측으로 효과를 검증하고 운영 이력에 기록합니다.", dot: "var(--sig-live)" }
            ];
            stages.forEach((st, sIdx) => {
              const b = mkEl("button", {
                type: "button",
                className: `tree-node-btn${sIdx === 1 ? " is-active" : ""}`,
                "data-ut-tip": `${st.label} · ${st.status}`,
                "data-gnode-name": st.label,
                "data-gnode-type": st.type,
                "data-gnode-status": st.status,
                "data-gnode-lineage": st.lineage,
                "data-gnode-note": st.note
              });
              b.appendChild(mkEl("span", null, st.label));
              b.appendChild(mkEl("span", { className: "cs-dot", style: `background:${st.dot}` }));
              tree.appendChild(b);
            });
          }
          const setF = (sel, v) => { const el = panel.querySelector(sel); if (el) el.textContent = String(v); };
          setF("[data-ginsp-name]", `2. 정책·위험 가드 (${tpl.displayTitle || wfName})`);
          setF("[data-ginsp-type]", `자동화 워크플로 · ${hMode(tpl.origin || "upstream")}`);
          setF("[data-ginsp-status]", `${hMode(wfMode)} · ${stepsList.length}단계`);
          setF("[data-ginsp-lineage]", stepsList.map((s) => hAction(s)).join(" → ") || "관찰 전용 (Shadow)");
          setF("[data-ginsp-note]", tpl.antiScope || "모든 신규 및 미승격 워크플로는 관찰 전용(Shadow) 모드로 잠금 유지되며 담당자 승인 없이는 실행되지 않습니다.");
          const wfNoteCard = panel.querySelector("[data-ginsp-note]")?.closest(".insp-card");
          renderInspectorTechDetails(wfNoteCard, [
            ["워크플로 파일", wfName],
            ["정의 ID", tpl.definitionId || ""],
            ["원본 모드", wfMode],
            ["원본 소유자", tpl.owner || "system"],
            ["원본 단계 키", stepsList.join(", ")]
          ], "wfTechDetails");
        }
      }
      showWfValidation(`템플릿 · ${wfTitleKo} ${isGovernanceLiveMode() ? "저장된" : "샘플"} 정의 조회 · 실행·승인·Dry-Run 미검증`);
    }
    (function wireWorkflowNodeDeepLinks() {
      const wfPanel = document.querySelector('.panel-view[data-panel-id="workflow-builder"]');
      if (!wfPanel || wfPanel.dataset.wfSvgWired) return;
      wfPanel.dataset.wfSvgWired = "1";
      const handleWfNodePick = (nodeEl) => {
        if (!nodeEl) return;
        // 3-way sync: SVG DAG node <-> Left stage tree <-> Right inspector (R067)
        const stageIdx = nodeEl.getAttribute("data-wf-stage");
        const svgNodes = Array.from(wfPanel.querySelectorAll("svg g.graph-node"));
        const treeBtns = Array.from(wfPanel.querySelectorAll(".graph-tree .tree-node-btn"));
        const resolvedIdx = stageIdx != null
          ? Number(stageIdx)
          : (treeBtns.indexOf(nodeEl) >= 0 ? treeBtns.indexOf(nodeEl) : svgNodes.indexOf(nodeEl));
        if (resolvedIdx >= 0) {
          svgNodes.forEach((g, i) => g.classList.toggle("is-selected", i === resolvedIdx));
          treeBtns.forEach((b, i) => b.classList.toggle("is-active", i === resolvedIdx));
        }
        const name = nodeEl.getAttribute("data-gnode-name") || "워크플로 단계";
        const type = nodeEl.getAttribute("data-gnode-type") || "단계 노드";
        const status = nodeEl.getAttribute("data-gnode-status") || "Shadow 잠금";
        const lineage = nodeEl.getAttribute("data-gnode-lineage") || "5단계 순차 관문";
        const note = nodeEl.getAttribute("data-gnode-note") || "모의 검증(Shadow) 범위에서 정책·승인 경계를 검증합니다.";
        const curWfKey = document.getElementById("wfTemplateSelect")?.value || "default";
        const nodeSlug = name.replace(/[^a-zA-Z0-9가-힣]+/g, "-").replace(/^-|-$/g, "").slice(0, 32) || "node";
        if (activeGovernancePanelId() === "workflow-builder") {
          selSetItem(`wf:${curWfKey}:${nodeSlug}`);
        }
        const setF = (sel, v) => { const el = wfPanel.querySelector(sel); if (el) el.textContent = hCleanParens(String(v)); };
        setF("[data-ginsp-name]", name);
        setF("[data-ginsp-type]", type);
        setF("[data-ginsp-status]", status);
        setF("[data-ginsp-lineage]", lineage);
        setF("[data-ginsp-note]", `${note} (안전장치: 중지 조건 · 롤백 · 영향 반경 · 드라이런 · 잠금 · 멱등키 · 2단계 감사 적용)`);
        const noteCard = wfPanel.querySelector("[data-ginsp-note]")?.closest(".insp-card");
        const yamlTxt = getGovernanceCodeSource(document.getElementById("wfYamlPreview"));
        renderInspectorTechDetails(noteCard, [
          ["워크플로 키", curWfKey],
          ["노드 식별자", nodeSlug],
          ["YAML 미리보기", yamlTxt.slice(0, 180)]
        ], "wfNodeTechDetails");
        shimmerBorder(wfPanel.querySelector("aside.wb-col-inspector .insp-card"), 900);
      };
      wfPanel.addEventListener("click", (e) => {
        if (!(e.target instanceof Element)) return;
        const gNode = e.target.closest("svg g.graph-node, .graph-tree .tree-node-btn");
        if (!gNode) return;
        // Delegate interactive Workflow Builder Studio nodes/tree items to 10c-workflow-studio.js (single source of truth)
        if (gNode.hasAttribute("data-wf-step-idx") || gNode.closest("#wfStepTreeList")) return;
        handleWfNodePick(gNode);
      });
    })();
    let wfLastSelectedTemplateKey = document.getElementById("wfTemplateSelect")?.value || "pg-pool";
    document.getElementById("wfTemplateSelect")?.addEventListener("change", async (e) => {
      const sel = e.target;
      const val = sel.value;
      if (val === "local-draft") {
        wfLastSelectedTemplateKey = val;
        return;
      }
      if (localWorkflowDraftActive && typeof window.__wfStudioConfirmSwitch === "function") {
        const proceed = await window.__wfStudioConfirmSwitch(sel, val, wfLastSelectedTemplateKey);
        if (!proceed) {
          sel.value = wfLastSelectedTemplateKey;
          return;
        }
        localWorkflowDraftActive = false;
      }
      wfLastSelectedTemplateKey = val;
      applyWfTemplate(val);
      if (val && activeGovernancePanelId() === "workflow-builder") selSetItem(val);
    });
    document.getElementById("wfDryRunBtn")?.addEventListener("click", () => {
      if (typeof window.__wfStudioValidate === "function") {
        window.__wfStudioValidate();
        return;
      }
      const yaml = document.getElementById("wfYamlPreview");
      if (!yaml || !getGovernanceCodeSource(yaml).trim()) {
        showWfValidation("선택된 정의가 없습니다. 먼저 워크플로 또는 로컬 초안을 선택하세요.");
        return;
      }
      yaml.hidden = false;
      enhanceGovernanceCode(yaml);
      setBadgeEl(document.getElementById("wfDryRunBadge"), "neutral", "사전 검증(Dry-Run) 미측정", true);
      showWfValidation("정의 원문을 읽기 전용으로 표시했습니다. Dry-Run·정책·롤백·7대 안전장치 검증은 실행하지 않았으며 통과 증거가 아닙니다.");
    });
    document.getElementById("wfNewDraftBtn")?.addEventListener("click", async (ev) => {
      const epoch = governanceDataEpoch;
      const yamlEl = document.getElementById("wfYamlPreview");
      const previous = getGovernanceCodeSource(yamlEl);
      const accepted = await confirmGovernanceAction(ev.currentTarget, "새 로컬 Shadow 초안 만들기",
        "현재 편집 내용을 새 Shadow 초안으로 초기화합니다. 운영 워크플로와 저장소 파일은 변경하지 않습니다.",
        () => epoch === governanceDataEpoch && getGovernanceCodeSource(yamlEl) === previous);
      if (!accepted) return;
      if (typeof window.__wfStudioNewBlankDraft === "function") {
        window.__wfStudioNewBlankDraft();
        const select = document.getElementById("wfTemplateSelect");
        if (select) {
          if (!select.querySelector('option[value="local-draft"]')) select.appendChild(mkEl("option", { value: "local-draft" }, "새 Shadow 초안 (미저장)"));
          select.value = "local-draft";
        }
        showWfValidation("새 Shadow 초안을 생성했습니다. 좌측에서 단계를 추가·편집하고 '초안 저장 (Shadow)'으로 원장에 기록할 수 있습니다.");
        return;
      }
      localWorkflowDraftActive = true;
      const nameEl = document.getElementById("wfActiveName");
      if (nameEl) nameEl.textContent = "draft-untitled-shadow.yaml";
      if (yamlEl) {
        yamlEl.textContent = "name: draft-untitled-shadow\nmode: shadow # 모의 검증(Shadow) 잠금\ntrigger: <조건을 선택하거나 AI 편집 보조로 작성하세요>\nsteps: [Heimdall.detect -> Forseti.guard -> Var.require_human -> Thor.execute -> Vidar.verify]";
        yamlEl.hidden = false;
        enhanceGovernanceCode(yamlEl);
      }
      const select = document.getElementById("wfTemplateSelect");
      if (select) {
        if (!select.querySelector('option[value="local-draft"]')) select.appendChild(mkEl("option", { value: "local-draft" }, "로컬 초안 (미저장)"));
        select.value = "local-draft";
      }
      const panel = document.querySelector('.panel-view[data-panel-id="workflow-builder"]');
      const graph = panel?.querySelector(".graph-canvas");
      if (graph) graph.hidden = true;
      const tree = panel?.querySelector(".graph-tree");
      if (tree) tree.replaceChildren(mkEl("p", { className: "cell-muted" }, "로컬 초안은 아직 실행 그래프로 검증되지 않았습니다."));
      panel?.querySelectorAll("[data-ginsp-name], [data-ginsp-type], [data-ginsp-status], [data-ginsp-lineage], [data-ginsp-note]").forEach((el) => { el.textContent = "로컬 미저장 초안 · 정책 검증 및 승인 전 · 운영 상태 변경 없음"; });
      setBadgeEl(document.getElementById("wfModeBadge"), "neutral", "로컬 Shadow 초안 (미저장)", true);
      setBadgeEl(document.getElementById("wfDryRunBadge"), "neutral", "사전 검증(Dry-Run) 미측정", true);
      showWfValidation("로컬 초안을 만들었습니다. 파일 저장·PR 생성·배포는 실행하지 않았으며 Shadow 설정도 아직 승인·검증되지 않았습니다.");
    });
    document.getElementById("wfPrGuideBtn")?.addEventListener("click", () => {
      openGovernanceChatDraft(`현재 워크플로의 검토 PR 절차를 설명해 주세요.\n${getGovernanceCodeSource(document.getElementById("wfYamlPreview"))}\n파일 저장, PR 생성, 승인, 배포는 실행하지 마세요.`, "wfValidationStatus");
    });

    /* ── 7. Documents 3-Pane Live Markdown/OCR Preview ────────────────────── */
    const DOCS = [
      {
        id: "doc-lz",
        name: "azure-landing-zone-v4.pdf",
        version: "v4 · 2026-11-24",
        collection: "arch-guides",
        chunksCount: 88,
        cites24h: 11,
        status: "색인 완료",
        tone: "live",
        hash: "sha256:7c2e9f4a10b8",
        extract: "OCR + 구조화 섹션 파싱 (88청크)",
        onto: ["vnet-prod-kr", "prod-gw-kr", "MCSB-NS-02"],
        chunks: [
          { loc: "p.14 · 섹션 3.2 사설 네트워크 경계", text: "모든 운영 PaaS(PostgreSQL, Key Vault, Redis)는 공용 엔드포인트를 비활성화하고 snet-pe 비공개 연결(Private Endpoint)로만 통신한다." },
          { loc: "p.29 · 섹션 5.1 임시 예외 만료", text: "긴급 작업을 위해 부여된 임시 방화벽 예외는 최대 24시간을 초과할 수 없으며 만료 즉시 회수 승인 요청을 생성한다." }
        ]
      },
      {
        id: "doc-aks",
        name: "aks-failover-runbook.md",
        version: "v3 · 2026-11-25",
        collection: "sre-runbooks",
        chunksCount: 42,
        cites24h: 14,
        status: "색인 완료",
        tone: "live",
        hash: "sha256:3b8a1d4f92c0",
        extract: "Markdown 헤더 분할 (42청크)",
        onto: ["prod-aks-02", "RULE-SRE-014", "WARA-AKS-04"],
        chunks: [
          { loc: "§ 2.1 CPU 포화 5분 전 대응 절차", text: "Freyr 예측 지표가 90%를 초과하고 nodepool-user CPU가 85% 이상 5분 지속되면 Huginn 진단 스냅샷을 확보한 뒤 HPA 및 노드 확장을 검토한다." },
          { loc: "§ 3.2 롤백 중단 조건", text: "확장 직후 30초 내 Pod Pending 비율이나 5xx 오류율이 상승하면 즉시 이전 노드 수로 롤백하고 Vidar 독립 검증을 재수행한다." }
        ]
      },
      {
        id: "doc-dr",
        name: "dr-failover-guide-2026.docx",
        version: "v2 · 2026-11-20",
        collection: "sre-runbooks",
        chunksCount: 34,
        cites24h: 5,
        status: "색인 완료",
        tone: "live",
        hash: "sha256:8e1c4a0d55f7",
        extract: "DOCX 단락 추출 (34청크)",
        onto: ["pg-orders-kr", "RULE-SRE-022", "WARA-PG-02"],
        chunks: [
          { loc: "p.6 · PostgreSQL 연결 풀 증설 체크", text: "pg-orders-kr 연결 풀이 90%에 도달하면 먼저 장기 유휴 트랜잭션을 확인하고, 최대 연결 수 증설 전 1-Hop 영향 서비스(orders-api, billing-api) 재연결 시간을 검증한다." }
        ]
      },
      {
        id: "doc-handover",
        name: "oncall-handover-checklist.pdf",
        version: "v1 · 2026-11-25",
        collection: "handover",
        chunksCount: 19,
        cites24h: 3,
        status: "OCR 검토 중",
        tone: "sre",
        hash: "sha256:5d2f0e9a61b3",
        extract: "OCR 처리 중 (19청크 추출)",
        onto: ["kv-prod-kr", "prod-aks-02"],
        chunks: [
          { loc: "p.2 · 야간 교대 인수인계 항목", text: "미해결 고위험(A3) 승인 요청 #8841, 만료된 Key Vault 임시 예외 2건, Shadow 모의 검증 중인 비용 규칙 상태를 교대 담당자에게 전달한다." }
        ]
      }
    ];
    const SAMPLE_DOCS = deepClone(DOCS);
    let activeDocCol = "all";
    let selectedDocId = DOCS[0].id;
    let docsLiveStatusText = "";
