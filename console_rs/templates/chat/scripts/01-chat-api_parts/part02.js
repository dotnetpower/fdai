    function openDetailDrawer(opts) {
      if (!drawerBackdropEl || !drawerTitleEl || !drawerBodyEl) return;
      state.lastFocusBeforeDrawer = document.activeElement instanceof HTMLElement ? document.activeElement : null;
      drawerTitleEl.textContent = opts.title || "상세 정보";
      if (drawerMetaEl) drawerMetaEl.textContent = opts.meta || "";
      drawerBodyEl.textContent = "";
      const panel = document.getElementById("fdaiDrawerPanel");
      panel?.setAttribute("role", opts.onConfirmAction ? "alertdialog" : "dialog");
      panel?.removeAttribute("aria-describedby");

      if (opts.summary) {
        const card = el("div", "drawer-summary-card");
        card.id = "fdaiDrawerSummary";
        panel?.setAttribute("aria-describedby", card.id);
        card.appendChild(el("p", "", opts.summary));
        drawerBodyEl.appendChild(card);
      }

      if (Array.isArray(opts.kv) && opts.kv.length) {
        const grid = el("div", "drawer-kv-grid");
        opts.kv.forEach(([k, v]) => {
          const cell = el("div", "drawer-kv-item");
          cell.appendChild(el("span", "drawer-kv-k", k));
          cell.appendChild(el("strong", "drawer-kv-v", v));
          grid.appendChild(cell);
        });
        drawerBodyEl.appendChild(grid);
      }

      if (typeof opts.onResetAction === "function") {
        const resetActionBtn = el("button", "cs-btn cs-btn-sm", opts.resetActionLabel || "전체 관측 범위로 재설정");
        resetActionBtn.type = "button";
        resetActionBtn.setAttribute("data-action-surface", "none");
        resetActionBtn.setAttribute("data-ut-title", "조회 범위 재설정");
        resetActionBtn.setAttribute("data-ut-body", "조회 범위만 전체로 돌립니다. 대화나 질문은 삭제하지 않습니다.");
        resetActionBtn.addEventListener("click", () => {
          opts.onResetAction();
          closeDetailDrawer();
        });
        drawerBodyEl.appendChild(resetActionBtn);
      }

      if (typeof opts.onConfirmAction === "function") {
        const confirmBtn = el("button", "cs-btn", opts.confirmActionLabel || "확인");
        confirmBtn.id = "cdConfirmAction";
        confirmBtn.type = "button";
        confirmBtn.setAttribute("data-action-surface", "none");
        confirmBtn.setAttribute("data-action-risk", "write");
        confirmBtn.setAttribute("data-ut-title", opts.confirmActionLabel || "변경 확인");
        confirmBtn.setAttribute("data-ut-body", "위에 설명된 변경만 확인하고 실행합니다. 닫기나 Esc는 변경을 취소합니다.");
        confirmBtn.addEventListener("click", () => {
          confirmBtn.disabled = true;
          closeDetailDrawer();
          opts.onConfirmAction();
        }, { once: true });
        drawerBodyEl.appendChild(confirmBtn);
      }

      if (Array.isArray(opts.secondaryActions) && opts.secondaryActions.length) {
        const secWrap = el("div", "cd-insp-focus-actions");
        opts.secondaryActions.forEach((act, idx) => {
          if (idx >= 2 || !act || !act.label) return;
          if (act.href) {
            const a = el("a", "cs-btn cs-btn-sm", act.label);
            a.href = safeInternalHref(act.href, "/chat");
            a.setAttribute("data-action-surface", "navigate");
            secWrap.appendChild(a);
          } else if (typeof act.onClick === "function") {
            const b = el("button", "cs-btn cs-btn-sm", act.label);
            b.type = "button";
            b.setAttribute("data-action-surface", "none");
            b.addEventListener("click", () => {
              closeDetailDrawer();
              act.onClick();
            });
            secWrap.appendChild(b);
          }
        });
        if (secWrap.childElementCount) drawerBodyEl.appendChild(secWrap);
      }

      if (opts.evidenceCode) {
        const det = el("details", "drawer-tech-details");
        det.appendChild(el("summary", "", chatT("근거 코드 보기", "View evidence code")));
        const rawCode = typeof opts.evidenceCode === "string" ? opts.evidenceCode : JSON.stringify(opts.evidenceCode, null, 2);
        det.appendChild(createChatCodeBlock(rawCode, opts.codeLanguage || (typeof opts.evidenceCode === "string" ? "" : "json"), chatT("근거 요약", "Evidence summary")));
        drawerBodyEl.appendChild(det);
      }

      if (drawerDeepLinkEl) {
        if (opts.actionHref) {
          drawerDeepLinkEl.href = safeInternalHref(opts.actionHref, "/chat");
          drawerDeepLinkEl.setAttribute("data-action-surface", "navigate");
          drawerDeepLinkEl.textContent = (opts.actionLabel || "해당 화면으로 이동").replace(/\s*→\s*$/, "");
          drawerDeepLinkEl.hidden = false;
        } else {
          drawerDeepLinkEl.hidden = true;
        }
      }

      drawerBackdropEl.hidden = false;
      document.getElementById("fdaiDrawerClose")?.focus();
    }

    function closeDetailDrawer() {
      if (drawerBackdropEl) drawerBackdropEl.hidden = true;
      const target = state.lastFocusBeforeDrawer;
      state.lastFocusBeforeDrawer = null;
      if (target && document.contains(target)) {
        try { target.focus(); } catch (_e) { window.__fdaiReportDiag?.("chat", _e); }
      } else {
        inputEl?.focus();
      }
    }

    document.getElementById("fdaiDrawerClose")?.addEventListener("click", closeDetailDrawer);
    document.getElementById("fdaiDrawerDismiss")?.addEventListener("click", closeDetailDrawer);
    drawerBackdropEl?.addEventListener("click", (ev) => {
      if (ev.target === drawerBackdropEl) closeDetailDrawer();
    });

    function setStageStatus(label, tone, isTransient) {
      if (!stageStatusBadgeEl) return;
      if (!isTransient) {
        state.prevStageStatus = { label: String(label || ""), tone: tone || "tone-neutral" };
      }
      stageStatusBadgeEl.className = "cd-status-inline " + (tone || "tone-neutral");
      stageStatusBadgeEl.textContent = "";
      stageStatusBadgeEl.appendChild(el("span", "cs-dot"));
      stageStatusBadgeEl.appendChild(el("span", "", label));
    }

    function markMetricsUnmeasured() {
      ["kpiResourcesVal", "kpiIncidentsVal", "kpiHilVal", "kpiAuditVal"].forEach((id) => {
        const node = document.getElementById(id);
        if (node && (node.textContent === "확인 중" || node.textContent === "Checking" || node.textContent === "미측정" || node.textContent === "Not measured" || !node.textContent)) {
          node.textContent = chatT("미측정", "Not measured");
        }
      });
    }

    function syncThreadNotice(turnCount) {
      if (!threadNoticeEl || !threadNoticeTextEl) return;
      const n = Number(turnCount || 0);
      state.lastTurnCount = n;
      if (n >= 8) {
        threadNoticeTextEl.textContent = chatT(
          "저장된 대화 " + n + "턴 · 위로 스크롤해 이전 질문을 확인하거나 하단 버튼으로 최신 답변으로 이동하세요.",
          n + " saved turns · Scroll up for earlier questions or use the bottom button to jump to the latest answer.",
        );
        threadNoticeEl.hidden = false;
      } else {
        threadNoticeEl.hidden = true;
      }
    }

    const LIVE_PULSE_COOLDOWN_MS = 10000;

    function isUserInteractingInChat() {
      if (state.streaming || state.pendingDelete || state.renamingSessionId) return true;
      if (drawerBackdropEl && !drawerBackdropEl.hidden) return true;
      if (slashPopoverEl && !slashPopoverEl.hidden) return true;
      if (
        document.querySelector(
          ".fdai-agui-lightbox:not([hidden]), .fdai-support-modal:not([hidden]), .fdai-support-backdrop:not([hidden]), [role='dialog']:not([hidden])",
        )
      ) {
        return true;
      }
      const active = document.activeElement;
      if (active && (active === inputEl || active === sessionSearchEl)) return true;
      if (active && active instanceof HTMLElement && ["INPUT", "TEXTAREA", "SELECT"].includes(active.tagName)) {
        if (workspaceEl && workspaceEl.contains(active)) return true;
      }
      if (inputEl && String(inputEl.value || "").trim().length > 0) return true;
      return false;
    }

    // <welcome-metrics>
    /* The start card is labelled "open incidents", so only an open count may fill it. "Observed resources" counts
       Azure resources, as the dashboard does, not every ontology object. */
    function mergeWelcomeMetrics(base, patch) {
      const merged = base && typeof base === "object" ? Object.assign({}, base) : {};
      if (!patch || typeof patch !== "object") return merged;
      const pickFinite = (val) => (val != null && val !== "" && Number.isFinite(Number(val)) ? Number(val) : null);
      const res = pickFinite(patch.azure_resources_total);
      const incs = pickFinite(patch.open_incidents);
      const hil = pickFinite(patch.hil_pending);
      const audits = pickFinite(patch.audits_total);
      if (res != null) merged.azure_resources_total = res;
      if (incs != null) merged.open_incidents = incs;
      if (hil != null) merged.hil_pending = hil;
      if (audits != null) merged.audits_total = audits;
      if (patch.measurement_status) merged.measurement_status = patch.measurement_status;
      return merged;
    }
    // </welcome-metrics>

    function applyMetricsToWelcome(summary, opts) {
      if (!summary) return;
      const merged = mergeWelcomeMetrics(state.lastWelcomeSummary, summary);
      state.lastWelcomeSummary = merged;
      const silent = Boolean(opts && opts.silent);
      const loc = chatNumberLocale();
      const en = chatIsEn();
      const res = merged.azure_resources_total;
      const incs = merged.open_incidents;
      const hil = merged.hil_pending;
      const audits = merged.audits_total;
      if (res == null && incs == null && hil == null && audits == null) return;
      const nextSig = JSON.stringify([en, res ?? null, incs ?? null, hil ?? null, audits ?? null]);
      if (nextSig === state.welcomeMetricsSig) return;
      state.welcomeMetricsSig = nextSig;

      const setVal = (valId, valText) => {
        const vEl = document.getElementById(valId);
        if (vEl && valText != null && vEl.textContent !== String(valText)) {
          vEl.textContent = String(valText);
        }
      };

      if (res != null && Number.isFinite(Number(res))) {
        setVal("kpiResourcesVal", Number(res).toLocaleString(loc) + (en ? "" : "개"));
      }
      if (incs != null && Number.isFinite(Number(incs))) {
        setVal("kpiIncidentsVal", Number(incs).toLocaleString(loc) + (en ? "" : "건"));
      }
      if (hil != null && Number.isFinite(Number(hil))) {
        setVal("kpiHilVal", Number(hil).toLocaleString(loc) + (en ? "" : "건"));
      }
      if (audits != null && Number.isFinite(Number(audits))) {
        setVal("kpiAuditVal", Number(audits).toLocaleString(loc) + (en ? "" : "건"));
      }
      const kpiRow = document.getElementById("cdWelcomeKpis");
      const welcomeVisible = Boolean(welcomeHeroEl && !welcomeHeroEl.hidden);
      if (!silent && welcomeVisible && kpiRow && !prefersReducedMotion() && window.fdaiV1Shimmer && typeof window.fdaiV1Shimmer.pulse === "function") {
        kpiRow.querySelectorAll(".cd-live-metric-pill").forEach((pill) => window.fdaiV1Shimmer.pulse(pill));
      }
    }

    function classifyCitationBadge(c) {
      const pid = String(c?.panel_id || "").toLowerCase();
      const href = String(c?.href || "").toLowerCase();
      const rawTag = String(c?.tag || c?.kind || "").trim();
      const label = String(c?.title || c?.label || "").toLowerCase();
      if (pid === "ontology" || href.includes("/ontology") || label.includes("온톨로지")) {
        return { text: chatT("온톨로지", "Ontology"), symbol: "◈" };
      }
      if (pid === "rules" || href.includes("/rules") || label.includes("규칙") || label.includes("정책")) {
        return { text: chatT("규칙 · 정책", "Rules · policy"), symbol: "§" };
      }
      if (pid === "audit" || pid === "trace" || href.includes("/audit") || href.includes("/trace") || label.includes("감사")) {
        return { text: chatT("운영 이력", "Activity"), symbol: "≡" };
      }
      if (pid === "incidents" || href.includes("/incidents") || label.includes("인시던트")) {
        return { text: chatT("인시던트", "Incident"), symbol: "△" };
      }
      if (pid === "hil-queue" || href.includes("/hil-queue") || label.includes("승인")) {
        return { text: chatT("승인 대기", "Pending approval"), symbol: "◇" };
      }
      return { text: rawTag && rawTag !== "출처" ? rawTag : chatT("운영 자료", "Ops evidence"), symbol: "•" };
    }

    function cleanParens(raw) {
      return String(raw || "")
        .replace(/\(\(/g, "(")
        .replace(/\)\)/g, ")")
        .replace(/\(\s*\)/g, "")
        .replace(/\s{2,}/g, " ")
        .trim();
    }

    function shortResourceId(raw) {
      const cleaned = cleanParens(raw);
      return cleaned
        .replace(/\b[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}\b/gi, (m) => m.slice(0, 8) + "…")
        .replace(/([a-z0-9-]{10,})([0-9a-f]{12,})([a-z0-9_-]*)/gi, (_m, head, _hash, tail) => {
          const h = head.replace(/[-_.]+$/, "").slice(0, 20);
          const t = tail ? tail.replace(/^[-_.]+/, "").slice(-6) : "";
          return h + "…" + t;
        });
    }

    function formatDurationHuman(ms) {
      if (ms === null || ms === undefined || ms === "") return chatT("미측정", "Not measured");
      const n = Number(ms);
      if (!Number.isFinite(n) || n < 0) return chatT("미측정", "Not measured");
      if (typeof window.fdaiFormatDurationMs === "function") {
        try {
          const formatted = window.fdaiFormatDurationMs(n);
          if (typeof formatted === "string" && formatted.trim()) return formatted;
        } catch (_e) {
          window.__fdaiReportDiag?.("chat", _e);
        }
      }
      if (n === 0) return "<1ms";
      if (n >= 1000) return (n / 1000).toFixed(1) + (chatIsEn() ? "s" : "초");
      return Math.round(n) + "ms";
    }

    function renderInspectorTrajTimeline(steps) {
      if (!inspTrajTimelineEl) return;
      const frag = document.createDocumentFragment();
      if (!Array.isArray(steps) || !steps.length) {
        inspTrajTimelineEl.replaceChildren();
        return;
      }

      const maxMs = steps.reduce((mx, p) => Math.max(mx, Number(p?.duration_ms) || 0), 1);
      steps.forEach((p, idx) => {
        const done = p?.status === "done" || p?.status === "completed" || p?.duration_ms != null;
        const row = el("div", "cd-traj-step-row" + (done ? " is-done" : ""));
        const stepTitle = String(p?.title || "단계 " + (idx + 1));
        const qCount = Array.isArray(p?.queries) ? p.queries.length : 0;
        const stepTip = [p?.summary || "", qCount > 0 ? "조회 쿼리 " + qCount + "건" : ""].filter(Boolean).join(" · ");
        const stepFullTip = stepTip ? stepTitle + " · " + stepTip : stepTitle;
        row.setAttribute("data-ut-title", stepTitle);
        row.setAttribute("data-ut-body", stepTip || "실측 자료 수집 및 답변 구성 단계입니다.");
        row.setAttribute("data-ut-tip", stepFullTip);

        const head = el("div", "cd-traj-step-head");
        const label = el("span", "cd-traj-step-label");
        label.setAttribute("data-ut-tip", stepFullTip);
        label.appendChild(el("span", "cd-traj-step-sym", done ? "✓" : "◌"));
        label.appendChild(el("span", "", stepTitle));
        head.appendChild(label);
        head.appendChild(el("span", "cd-traj-step-dur", p?.duration_ms != null ? formatDurationHuman(p.duration_ms) : "-"));
        row.appendChild(head);

        const track = el("div", "cd-traj-bar-track");
        const fill = el("div", "cd-traj-bar-fill");
        const pct = p?.duration_ms != null ? Math.max(12, Math.min(100, Math.round((Number(p.duration_ms) / maxMs) * 100))) : done ? 100 : 35;
        fill.style.width = pct + "%";
        track.appendChild(fill);
        row.appendChild(track);
        if (Array.isArray(p?.queries) && p.queries.length) {
          const details = el("details", "drawer-tech-details");
          details.appendChild(el("summary", "", "조회 코드 " + p.queries.length + "건 보기"));
          p.queries.forEach((query, queryIdx) => {
            const title = query?.label || "조회 " + (queryIdx + 1);
            if (typeof query === "string") {
              details.appendChild(createChatCodeBlock(query, "", title));
              return;
            }
            const languages = ["iql", "sql"].filter((lang) => typeof query?.[lang] === "string");
            if (languages.length) {
              languages.forEach((lang) => details.appendChild(createChatCodeBlock(query[lang], lang, title)));
            } else {
              details.appendChild(createChatCodeBlock(JSON.stringify(query, null, 2), "json", title));
            }
          });
          row.appendChild(details);
        }
        frag.appendChild(row);
      });
      inspTrajTimelineEl.replaceChildren(frag);
    }

    function syncCitedChipHighlight(targetIdx) {
      if (!turnsContainerEl) return;
      turnsContainerEl.querySelectorAll(".cite-chip").forEach((chip) => {
        const cNum = String(chip.getAttribute("data-cite-ref") || chip.getAttribute("data-cite") || chip.textContent || "").replace(/[^\d]/g, "");
        chip.classList.toggle("is-cited-active", Boolean(targetIdx) && cNum === String(targetIdx));
      });
    }

    function compactCitationTitle(raw) {
      return shortResourceId(raw || "참고 자료");
    }

    function activateInspectorTab(target, optsOrSkipSave) {
      const opts =
        typeof optsOrSkipSave === "boolean"
          ? { skipSave: optsOrSkipSave, syncUrl: false }
          : (optsOrSkipSave || {});
      const skipSave = Boolean(opts.skipSave);
      const shouldSyncUrl = opts.syncUrl !== false;
      const tabName = VALID_INSP_TABS.has(target) ? target : "evidence";
      const changed = state.activeInspTab !== tabName;
      state.activeInspTab = tabName;
      document.querySelectorAll("[data-insp-tab]").forEach((b) => {
        const active = b.getAttribute("data-insp-tab") === tabName;
        b.classList.toggle("is-active", active);
        b.setAttribute("aria-selected", String(active));
      });
      const tabs = {
        evidence: document.getElementById("cdTabEvidence"),
        context: document.getElementById("cdTabContext"),
        lineage: document.getElementById("cdTabLineage"),
      };
      Object.entries(tabs).forEach(([k, node]) => {
        if (node) node.hidden = k !== tabName;
      });
      if (!skipSave) saveChatPrefs();
      if (shouldSyncUrl && (changed || opts.forceUrl)) {
        syncChatUrlState({ insp: tabName === "evidence" ? null : tabName }, { push: opts.push !== false });
      }
    }

    function syncOverlayAccessibility() {
      const isNarrowRight = window.innerWidth <= 1280;
      const isNarrowLeft = window.innerWidth <= 820;
      const leftOpen = Boolean(workspaceEl?.classList.contains("left-open-mobile"));
      const rightOpen = Boolean(workspaceEl?.classList.contains("right-open-mobile"));
      if (leftRailEl) {
        if (isNarrowLeft && leftOpen) leftRailEl.setAttribute("aria-modal", "true");
        else leftRailEl.removeAttribute("aria-modal");
      }
      if (rightRailEl) {
        if (isNarrowRight && rightOpen) rightRailEl.setAttribute("aria-modal", "true");
        else rightRailEl.removeAttribute("aria-modal");
      }
      document.getElementById("cdToggleLeftBtn")?.setAttribute(
        "aria-pressed",
        String(isNarrowLeft ? leftOpen : !workspaceEl?.classList.contains("left-collapsed")),
      );
      document.getElementById("cdToggleRightBtn")?.setAttribute(
        "aria-pressed",
        String(isNarrowRight ? rightOpen : !workspaceEl?.classList.contains("right-collapsed")),
      );
    }

    function syncMobileScrim() {
      const open = Boolean(
        workspaceEl &&
          (workspaceEl.classList.contains("left-open-mobile") || workspaceEl.classList.contains("right-open-mobile")),
      );
      if (mobileScrimEl) mobileScrimEl.hidden = !open;
      syncOverlayAccessibility();
    }

    function closeMobileOverlays(returnFocus) {
      const hadOverlay = Boolean(
        workspaceEl &&
          (workspaceEl.classList.contains("left-open-mobile") || workspaceEl.classList.contains("right-open-mobile")),
      );
      workspaceEl?.classList.remove("left-open-mobile", "right-open-mobile");
      syncMobileScrim();
      if (hadOverlay && returnFocus !== false) {
        inputEl?.focus();
      }
    }

    function syncInspectorSessionSummary(title, metaText) {
      if (inspSessionTitleEl) {
        inspSessionTitleEl.textContent = shortResourceId(title || stageTitleEl?.textContent || "새 운영 대화");
      }
      if (inspSessionMetaEl) {
        inspSessionMetaEl.textContent = metaText || ("실측 대화");
      }
      if (inspCopySessionIdBtnEl) {
        const cleanSid = sanitizeSessionPathId(state.activeSessionId);
        if (cleanSid) {
          inspCopySessionIdBtnEl.hidden = false;
          inspCopySessionIdBtnEl.setAttribute("data-copy-value", cleanSid);
          const shortSid = cleanSid.length > 12 ? cleanSid.slice(0, 10) + "…" : cleanSid;
          inspCopySessionIdBtnEl.textContent = "ID: " + shortSid;
          inspCopySessionIdBtnEl.title = chatT("세션 ID 복사: ", "Copy session ID: ") + cleanSid;
        } else {
          inspCopySessionIdBtnEl.hidden = true;
          inspCopySessionIdBtnEl.setAttribute("data-copy-value", "");
        }
      }
    }

    function prefillChatQuestion(questionText) {
      if (!inputEl || !questionText) return;
      inputEl.value = String(questionText).trim();
      autoGrowTextarea();
      syncSendButtonEmptyState();
      inputEl.focus();
    }

    // <focus-resource>
    /* Citations also point at incidents, audit rows and rules; only a resource belongs in this card. */
    const isRecordId = (id) => /^(inc|corr|hil|chg|apr|cve|hyp)-/i.test(String(id || "").trim());

    function isResourceCitation(c) {
      const id = String((c && c.item_id) || "").trim();
      if (!id || id === "active-scope" || isRecordId(id)) return false;
      const panel = String(c.panel_id || "").toLowerCase();
      return panel === "resources" || panel === "ontology" || id.includes("/providers/") || id.includes("/resource-group/");
    }

    function firstResourceCitation(cites) {
      return (Array.isArray(cites) ? cites : []).find(isResourceCitation) || null;
    }
    // </focus-resource>

    function syncInspectorFocusResource(cites) {
      const nameEl = document.getElementById("inspFocusResourceName");
      const kindEl = document.getElementById("inspFocusResourceKind");
      const ontoLinkEl = document.getElementById("inspFocusOntologyLink");
      const resLinkEl = document.getElementById("inspFocusResourceLink");
      if (!nameEl) return;

      const citeArr = Array.isArray(cites) ? cites : Array.isArray(state.lastEvidence?.citations) ? state.lastEvidence.citations : [];
      const firstCitedItem = firstResourceCitation(citeArr);
      const hasExplicitScope = Boolean(state.selectedNode && state.selectedNode !== "active-scope" && state.selectedNode !== "dashboard");

      let targetId = "";
      let targetLabel = chatT("전체 관측 범위", "Full observation scope");
      let targetKind = chatT("전체 범위", "Full scope");

      if (hasExplicitScope) {
        targetId = String(state.selectedNode);
        targetLabel = compactCitationTitle(state.selectedScopeLabel || scopeLabelEl?.textContent || targetId);
        targetKind = chatT("선택 범위", "Selected scope");
      } else if (firstCitedItem) {
        targetId = String(firstCitedItem.item_id);
        targetLabel = compactCitationTitle(firstCitedItem.title || firstCitedItem.label || targetId);
        targetKind = classifyCitationBadge(firstCitedItem).text;
      }

      nameEl.textContent = targetLabel;
      nameEl.setAttribute("data-ut-tip", targetId || targetLabel);
      if (kindEl) kindEl.textContent = targetKind;
      if (ontoLinkEl) {
        ontoLinkEl.href = buildCrossUrl("ontology", targetId, "/governance/ontology");
      }
      if (resLinkEl) {
        resLinkEl.href = targetId && !isRecordId(targetId) ? "/overview/resources?item=" + encodeURIComponent(targetId) : "/overview/resources";
      }
    }

    function syncQuickCrossLinks(cites) {
      const quickEl = document.getElementById("inspQuickLinks");
      if (!quickEl) return;
      const byPanel = {};
      (Array.isArray(cites) ? cites : []).forEach((c) => {
        if (c && c.panel_id && !byPanel[c.panel_id]) {
          byPanel[c.panel_id] = buildCrossUrl(c.panel_id, c.item_id, c.href);
        }
      });
      const fallbackMap = {
        incidents: "/operations/incidents",
        "hil-queue": "/operations/hil-queue",
        ontology: "/governance/ontology",
        audit: "/evidence/audit",
      };
      quickEl.querySelectorAll("[data-quick-panel]").forEach((a) => {
        const panel = a.getAttribute("data-quick-panel") || "";
        const target = byPanel[panel] || buildCrossUrl(panel, state.selectedNode !== "active-scope" ? state.selectedNode : "", fallbackMap[panel] || "/chat");
        a.setAttribute("href", target);
      });
    }

    function prefersReducedMotion() {
      try {
        if (document.documentElement.getAttribute("data-reduced-motion") === "true") return true;
        return Boolean(window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches);
      } catch (_e) {
        return false;
      }
    }

    function focusInspectorCitation(num) {
      const targetIdx = String(num || "").trim();
      if (!targetIdx) return;
      if (window.innerWidth <= 1280) {
        workspaceEl?.classList.add("right-open-mobile");
        workspaceEl?.classList.remove("left-open-mobile");
        syncMobileScrim();
        syncChatUrlState({ insp_open: "1" }, { push: false });
      } else {
        workspaceEl?.classList.remove("right-collapsed");
        document.getElementById("cdToggleRightBtn")?.setAttribute("aria-pressed", "true");
        syncChatUrlState({ insp_open: null }, { push: false });
      }
      activateInspectorTab("evidence", { push: false });
      const citeListEl = document.getElementById("inspCiteList");
      if (!citeListEl) return;
      let matchedBtn = null;
      citeListEl.querySelectorAll(".cd-insp-item-btn").forEach((btn) => {
        const isMatch = btn.getAttribute("data-cite-index") === targetIdx;
        btn.classList.remove("is-highlighted");
        if (isMatch) {
          void btn.offsetWidth;
          btn.classList.add("is-highlighted");
          matchedBtn = btn;
        }
      });
      syncCitedChipHighlight(targetIdx);
      if (matchedBtn) {
        matchedBtn.scrollIntoView({ block: "nearest", behavior: prefersReducedMotion() ? "auto" : "smooth" });
        if (!prefersReducedMotion() && window.fdaiV1Shimmer && typeof window.fdaiV1Shimmer.border === "function") {
          window.fdaiV1Shimmer.border(matchedBtn);
        }
        matchedBtn.focus({ preventScroll: true });
      }
    }

    function abortActiveStreamSafely(reason) {
      if (state.abortController) {
        try {
          state.abortController.abort(reason || "aborted");
        } catch (_e) {
          /* ignore already-aborted controller */
        }
        state.abortController = null;
      }
      state.streaming = false;
    }

    if (typeof window !== "undefined" && typeof window.addEventListener === "function") {
      window.addEventListener("pagehide", () => {
        abortActiveStreamSafely("pagehide");
      });
    }

    function fetchJsonDedup(url, opts) {
      const o = opts || {};
      if (!o.signal && window.fdaiV1Live && typeof window.fdaiV1Live.fetchJsonSafe === "function") {
        return window.fdaiV1Live.fetchJsonSafe(url, { force: Boolean(o.force) }).catch(() => null);
      }
      const ownedCtrl = !o.signal && typeof AbortController === "function" ? new AbortController() : null;
      const timerId = ownedCtrl
        ? setTimeout(() => {
            try {
              ownedCtrl.abort("timeout");
            } catch (_e) {
              /* ignore */
            }
          }, Math.max(1000, Number(o.timeoutMs) || 15000))
        : 0;
      const signal = o.signal || (ownedCtrl ? ownedCtrl.signal : undefined);
      return fetch(url, { headers: { Accept: "application/json" }, signal })
        .then((r) => (r.ok ? r.json() : null))
        .finally(() => {
          if (timerId) clearTimeout(timerId);
        });
    }

    function scheduleScrollToBottom(force) {
      if (!transcriptEl) return;
      if (!force && !state.autoScrollPinned) return;
      if (state.scrollRafId) return;
      state.scrollRafId = requestAnimationFrame(() => {
        state.scrollRafId = 0;
        if (!transcriptEl) return;
        if (force || state.autoScrollPinned) {
          transcriptEl.scrollTop = transcriptEl.scrollHeight;
        }
      });
    }

    function resetScrollBottomButton() {
      if (!scrollBottomBtnEl) return;
      scrollBottomBtnEl.classList.remove("has-new-reply");
      scrollBottomBtnEl.textContent = chatT("최신 답변으로 ↓", "Latest answer ↓");
    }

    function notifyNewReplyWhileScrolledUp() {
      if (!scrollBottomBtnEl || state.autoScrollPinned || !state.userScrolledUp || !transcriptEl) return;
      const hasTurns = Boolean(turnsContainerEl && turnsContainerEl.childElementCount > 0);
      const distFromBottom = transcriptEl.scrollHeight - transcriptEl.scrollTop - transcriptEl.clientHeight;
      if (!hasTurns || distFromBottom < 240) return;
      scrollBottomBtnEl.classList.add("has-new-reply");
      scrollBottomBtnEl.textContent = chatT("새 답변 도착 · 최신 답변으로 ↓", "New reply · Jump to latest ↓");
      scrollBottomBtnEl.hidden = false;
      scrollBottomBtnEl.removeAttribute("aria-hidden");
    }

    function syncScrollPinnedState() {
      if (!transcriptEl) return;
      const maxScroll = Math.max(0, transcriptEl.scrollHeight - transcriptEl.clientHeight);
      const isScrollable = maxScroll >= 240;
      const distFromBottom = transcriptEl.scrollHeight - transcriptEl.scrollTop - transcriptEl.clientHeight;
      const pinned = !isScrollable || distFromBottom < 96;
      if (pinned) state.userScrolledUp = false;
      const showScrollBtn = state.userScrolledUp && isScrollable && distFromBottom >= 240;
      state.autoScrollPinned = pinned;
      if (state.activeSessionId && turnsContainerEl && turnsContainerEl.childElementCount > 0) {
        if (pinned) state.sessionScrollTopMap.delete(state.activeSessionId);
        else if (state.userScrolledUp) state.sessionScrollTopMap.set(state.activeSessionId, transcriptEl.scrollTop);
      }
      if (scrollBottomBtnEl) {
        const hasTurns = Boolean(turnsContainerEl && turnsContainerEl.childElementCount > 0);
        if (!showScrollBtn || !hasTurns) {
          resetScrollBottomButton();
          scrollBottomBtnEl.hidden = true;
          scrollBottomBtnEl.setAttribute("aria-hidden", "true");
        } else {
          scrollBottomBtnEl.hidden = false;
          scrollBottomBtnEl.removeAttribute("aria-hidden");
        }
      }
    }

    function restoreThreadScrollPosition(sessionId) {
      if (!transcriptEl) return;
      const savedTop = sessionId ? state.sessionScrollTopMap.get(sessionId) : undefined;
      if (typeof savedTop === "number" && Number.isFinite(savedTop) && savedTop > 0) {
        state.autoScrollPinned = false;
        state.userScrolledUp = true;
        requestAnimationFrame(() => {
          if (!transcriptEl) return;
          const maxScroll = Math.max(0, transcriptEl.scrollHeight - transcriptEl.clientHeight);
          transcriptEl.scrollTop = Math.min(savedTop, maxScroll);
          syncScrollPinnedState();
        });
        return;
      }
      state.autoScrollPinned = true;
      state.userScrolledUp = false;
      resetScrollBottomButton();
      if (scrollBottomBtnEl) {
        scrollBottomBtnEl.hidden = true;
        scrollBottomBtnEl.setAttribute("aria-hidden", "true");
      }
      scheduleScrollToBottom(true);
    }

    const markUserScrolledIntent = () => {
      if (!transcriptEl) return;
      const distFromBottom = transcriptEl.scrollHeight - transcriptEl.scrollTop - transcriptEl.clientHeight;
      if (distFromBottom >= 240) {
        state.userScrolledUp = true;
      }
    };
    transcriptEl?.addEventListener("wheel", (ev) => {
      if (ev.deltaY < 0) state.userScrolledUp = true;
    }, { passive: true });
    transcriptEl?.addEventListener("touchmove", markUserScrolledIntent, { passive: true });
    transcriptEl?.addEventListener("pointerdown", markUserScrolledIntent, { passive: true });
    transcriptEl?.addEventListener("scroll", syncScrollPinnedState, { passive: true });
    scrollBottomBtnEl?.addEventListener("click", () => {
      state.autoScrollPinned = true;
      state.userScrolledUp = false;
      resetScrollBottomButton();
      if (scrollBottomBtnEl) {
        scrollBottomBtnEl.hidden = true;
        scrollBottomBtnEl.setAttribute("aria-hidden", "true");
      }
      scheduleScrollToBottom(true);
    });

    function scheduleInspectorEvidenceRender(evidence, trajectory) {
      state.pendingInspectorPayload = { evidence, trajectory };
      if (state.inspectorRafId) return;
      state.inspectorRafId = requestAnimationFrame(() => {
        state.inspectorRafId = 0;
        const pending = state.pendingInspectorPayload;
        state.pendingInspectorPayload = null;
        if (pending) renderInspectorEvidence(pending.evidence, pending.trajectory);
      });
    }

    function renderInspectorEvidence(evidence, trajectory) {
      const badgeEl = document.getElementById("inspTrajBadge");
      const summaryEl = document.getElementById("inspTrajSummary");
      const citeCountEl = document.getElementById("inspCiteCount");
      const citeListEl = document.getElementById("inspCiteList");

      const steps = Array.isArray(trajectory)
        ? trajectory
        : Array.isArray(trajectory?.phases)
        ? trajectory.phases
        : [];
      renderInspectorTrajTimeline(steps);
      if (steps.length) {
        const hasQueryField = steps.some((p) => Array.isArray(p.queries));
        const sqlCount = steps.reduce((acc, p) => acc + (Array.isArray(p.queries) ? p.queries.length : 0), 0);
        const promptStep = steps.find((p) => p.prompt && typeof p.prompt === "object");
        const measuredDurations = steps.filter((p) => p && p.duration_ms != null && Number.isFinite(Number(p.duration_ms)));
        const stepSumMs = measuredDurations.length
          ? measuredDurations.reduce((acc, p) => acc + Number(p.duration_ms), 0)
          : null;
        const reportedElapsedMs = evidence && evidence.elapsed_ms != null && Number.isFinite(Number(evidence.elapsed_ms))
          ? Number(evidence.elapsed_ms)
          : null;
        const totalMs =
          stepSumMs != null && reportedElapsedMs != null
            ? Math.max(stepSumMs, reportedElapsedMs)
            : reportedElapsedMs != null
            ? reportedElapsedMs
            : stepSumMs;
        if (badgeEl) {
          badgeEl.textContent = chatIsEn()
            ? steps.length + " steps · " + (totalMs != null ? formatDurationHuman(totalMs) : "Latency not measured")
            : steps.length + "단계 · " + (totalMs != null ? formatDurationHuman(totalMs) : "지연 미측정");
        }
        if (summaryEl) {
          const loc = chatNumberLocale();
          let sumIn = 0;
          let sumOut = 0;
          let sumTot = 0;
          let hasActualTok = false;
          const usedModels = [];
          steps.forEach((s) => {
            if (!s || typeof s !== "object") return;
            const m = typeof s.model === "string" ? s.model.trim() : "";
            if (m && !/^(운영 AI 서비스|결정적 데이터 분석|안전 정책 가드|조회 전용 안전 안내|Bragi 로컬)/.test(m) && !usedModels.includes(m)) {
              usedModels.push(m);
            }
            const u = s.usage && typeof s.usage === "object" ? s.usage : null;
            if (u) {
              const iVal = Number(u.input_tokens ?? u.prompt_tokens);
              const oVal = Number(u.output_tokens ?? u.completion_tokens);
              const tVal = Number(u.total_tokens);
              if (Number.isFinite(iVal)) { sumIn += iVal; hasActualTok = true; }
              if (Number.isFinite(oVal)) { sumOut += oVal; hasActualTok = true; }
              if (Number.isFinite(tVal)) { sumTot += tVal; hasActualTok = true; }
              else if (Number.isFinite(iVal) || Number.isFinite(oVal)) { sumTot += (Number.isFinite(iVal) ? iVal : 0) + (Number.isFinite(oVal) ? oVal : 0); }
            }
          });
          const modelTxt = usedModels.length ? " · " + usedModels.join(", ") : "";
          if (chatIsEn()) {
            const queryTxt = hasQueryField && sqlCount > 0
              ? formatChatNum(sqlCount) + " ledger lookup" + (sqlCount === 1 ? "" : "s")
              : formatChatNum(steps.length) + " verified step" + (steps.length === 1 ? "" : "s");
            const tokTxt = hasActualTok
              ? " · " + formatChatNum(sumTot) + " tok (" + formatChatNum(sumIn) + "/" + formatChatNum(sumOut) + ")"
              : "";
            summaryEl.textContent = queryTxt + modelTxt + tokTxt;
          } else {
            const queryTxt = hasQueryField && sqlCount > 0 ? "실측 원장 조회 " + formatChatNum(sqlCount) + "건" : "실측 단계 " + formatChatNum(steps.length) + "건";
            const tokTxt = hasActualTok
              ? " · " + formatChatNum(sumTot) + "토큰(" + formatChatNum(sumIn) + "/" + formatChatNum(sumOut) + ")"
              : "";
            summaryEl.textContent = queryTxt + modelTxt + tokTxt;
          }
        }
      }

      const rawCites = Array.isArray(evidence?.citations) ? evidence.citations : [];
      const cites = rawCites
        .map((c, idx) => ({ c, idx, order: Number.isFinite(Number(c?.id)) ? Number(c.id) : idx + 1 }))
        .sort((a, b) => a.order - b.order || a.idx - b.idx)
        .map((x) => x.c);
      const nextCiteSig = JSON.stringify(cites.map((c, idx) => [c.id ?? idx + 1, c.title || c.label || "", c.panel_id || "", c.item_id || ""]));
      if (nextCiteSig === state.citesSignature && citeListEl && citeListEl.childElementCount > 0) {
        return;
      }
      state.citesSignature = nextCiteSig;
      if (citeCountEl) citeCountEl.textContent = cites.length > 0 ? cites.length + "건" : steps.length ? "인용 없음" : "미측정";
      if (citeListEl) {
        const frag = document.createDocumentFragment();
        if (!cites.length) {
          const emptyMsg = steps.length
            ? "이 답변은 별도 출처 인용 없이 조회 경계 안내로 생성되었습니다."
            : "아직 수집된 참고 출처가 없습니다. 질문을 보내면 확인 자료가 번호순으로 표시됩니다.";
          frag.appendChild(el("div", "cs-empty-state cd-empty-compact is-left", emptyMsg));
        } else {
          cites.forEach((c, idx) => {
            const citeNum = String(c.id != null ? c.id : idx + 1);
            const btn = el("button", "cd-insp-item-btn");
            btn.type = "button";
            btn.setAttribute("data-action-surface", "sidebar");
            btn.setAttribute("data-cite-index", citeNum);
            const rawCiteTitle = String(c.title || c.label || "참고 자료").trim();
            const citeTitle = compactCitationTitle(rawCiteTitle);
            const badgeInfo = classifyCitationBadge(c);
            const citeDetail = c.detail || c.meta || "";
            const citeFullTip = citeDetail ? "[" + citeNum + "] " + rawCiteTitle + " · " + citeDetail : "[" + citeNum + "] " + rawCiteTitle;
            btn.setAttribute("data-ut-title", "[" + citeNum + "] " + badgeInfo.text);
            btn.setAttribute("data-ut-body", citeDetail || rawCiteTitle);
            btn.setAttribute("data-ut-tip", citeFullTip);
            const top = el("div", "cd-insp-item-top");
            const topTitleEl = el("span", "", "[" + citeNum + "] " + citeTitle);
            topTitleEl.setAttribute("data-ut-tip", rawCiteTitle);
            top.appendChild(topTitleEl);
            top.appendChild(el("span", "cd-insp-tag", badgeInfo.symbol + " " + badgeInfo.text));
            btn.appendChild(top);
            if (citeDetail) {
              const subEl = el("div", "cd-insp-item-sub", citeDetail);
              subEl.setAttribute("data-ut-tip", citeDetail);
              btn.appendChild(subEl);
            }
            const href = buildCrossUrl(c.panel_id, c.item_id, c.href);
            btn.addEventListener("click", () => {
              citeListEl.querySelectorAll(".cd-insp-item-btn").forEach((b) => b.classList.toggle("is-highlighted", b === btn));
              syncCitedChipHighlight(citeNum);
              const cleanRef = sanitizeRawVerificationText(c.ref_id || c.item_id || "");
              const citeKv = [
                ["출처 분류", badgeInfo.text],
                ["이동 화면", href],
              ];
              if (cleanRef) citeKv.push(["식별자 참조", compactCitationTitle(cleanRef)]);
              openDetailDrawer({
                title: citeTitle,
                meta: badgeInfo.symbol + " " + badgeInfo.text,
                summary: sanitizeRawVerificationText(citeDetail || "실측 운영 원장에서 확인한 출처입니다."),
                kv: citeKv,
                secondaryActions: [
                  {
                    label: chatT("이 항목으로 질문", "Ask about this item"),
                    onClick: () => prefillChatQuestion(citeTitle + " 항목의 상세 상태와 연관 리스크를 요약해 줘"),
                  },
                ],
                actionHref: href,
                actionLabel: "해당 화면에서 열기",
              });
            });
            frag.appendChild(btn);
          });
        }
        citeListEl.replaceChildren(frag);
      }
      syncQuickCrossLinks(cites);
      syncInspectorFocusResource(cites);

      const proposal = evidence?.proposal_draft || evidence?.proposal || null;
      if (inspProposalSlotEl) {
        if (proposal && typeof proposal === "object") {
          if (inspProposalRiskEl) inspProposalRiskEl.textContent = proposal.badge || proposal.risk_class || "승인 검토";
          if (inspProposalSummaryEl) {
            inspProposalSummaryEl.textContent =
              proposal.read_only_notice ||
              proposal.description ||
              "AI 채팅에서는 직접 변경하지 않으며, 7대 안전장치 확인 후 승인 대기열에서 승인해야 실행됩니다.";
          }
          if (inspProposalLinkEl) {
            const pHref = buildCrossUrl(
              proposal.panel_id || "hil-queue",
              proposal.item_id || proposal.id || "",
              proposal.href || proposal.primary_href || "/operations/hil-queue",
            );
            inspProposalLinkEl.setAttribute("href", pHref);
          }
          inspProposalSlotEl.hidden = false;
        } else {
          inspProposalSlotEl.hidden = true;
        }
      }
    }

