    /* Keyboard navigation (↑/↓, j/k, Enter & / search focus across all searchable operations panels) */
    document.addEventListener("keydown", (e) => {
      const tag = document.activeElement?.tagName;
      const isEditable = tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" || document.activeElement?.isContentEditable;
      if (isEditable || e.ctrlKey || e.metaKey || e.altKey) return;
      if (e.key === "/") {
        const searchMap = {
          incidents: "incSearchInput",
          "hil-queue": "hilSearchInput",
          "code-security": "csSearchInput",
          "vulnerability-risk": "vrSearchInput",
          "workflow-apps": "wfSearchInput",
        };
        const targetId = searchMap[activePanelId()];
        const inp = targetId ? document.getElementById(targetId) : null;
        if (inp && inp.offsetParent !== null) { e.preventDefault(); inp.focus(); return; }
      }
      // Enter opens the details of the selected row. On any other control it must press that control.
      const focused = document.activeElement;
      const onRow = !window.FdaiParts?.drawer.isOpen() && (!focused || focused === document.body || Boolean(focused.closest("[data-inc-id].is-active, [data-hil-id]")));
      if (e.key === "Enter" && onRow) {
        const incPanel = document.querySelector('[data-panel-id="incidents"]');
        if (incPanel && !incPanel.hidden && selectedIncId) {
          e.preventDefault();
          openSelectedIncident(document.querySelector(`[data-inc-id="${CSS.escape(selectedIncId)}"]`));
          return;
        }
        const hilPanel = document.querySelector('[data-panel-id="hil-queue"]');
        const chosen = hilPanel && !hilPanel.hidden ? HIL_ITEMS.find((it) => it.id === selectedHilId) : null;
        if (chosen) {
          e.preventDefault();
          openHilItem(chosen, document.querySelector(`[data-hil-id="${CSS.escape(selectedHilId)}"]`) || true);
          return;
        }
      }
      if (!window.FdaiParts?.drawer.isOpen() && ["ArrowDown", "ArrowUp", "j", "k"].includes(e.key)) {
        const step = (e.key === "ArrowDown" || e.key === "j") ? 1 : -1;
        const incPanel = document.querySelector('[data-panel-id="incidents"]');
        if (incPanel && !incPanel.hidden) {
          const rows = filteredIncidents();
          if (rows.length) {
            e.preventDefault();
            const idx = Math.max(0, rows.findIndex((r) => r.id === selectedIncId));
            selectedIncId = rows[(idx + step + rows.length) % rows.length].id;
            reflectSelectedItemUrl(selectedIncId);
            renderIncidents();
            const row = document.querySelector(`[data-inc-id="${CSS.escape(selectedIncId)}"]`);
            row?.scrollIntoView({ block: "nearest" });
            // The focus moves along, so Enter opens the row that is marked.
            if (document.activeElement?.closest("#incListBody")) row?.focus({ preventScroll: true });
          }
          return;
        }
        const hilPanel = document.querySelector('[data-panel-id="hil-queue"]');
        if (hilPanel && !hilPanel.hidden) {
          const rows = Array.from(document.querySelectorAll("#hilListBody [data-hil-id]"));
          if (rows.length) {
            e.preventDefault();
            const at = rows.findIndex((r) => r.getAttribute("data-hil-id") === selectedHilId && r === document.activeElement);
            const row = rows[at < 0 ? (step > 0 ? 0 : rows.length - 1) : (at + step + rows.length) % rows.length];
            selectedHilId = row.getAttribute("data-hil-id");
            row.focus();
          }
        }
      }
    });
    /* deferred via registerPanelRenderer("incidents" / "hil-queue") (Wave 4 R040) */

    /* ---------------- 5. CODE-SECURITY FACET + DIFF INSPECTOR ---------------- */
    function replaceInspectorBody(inspEl, ...nodes) {
      if (!inspEl) return;
      if (typeof window.fdaiSetInlineInspectorContent === "function") {
        window.fdaiSetInlineInspectorContent(inspEl, nodes);
        return;
      }
      const inlineHead = inspEl.querySelector(":scope > .cs-float-inline-head");
      if (inlineHead) {
        inspEl.replaceChildren(inlineHead, ...nodes.filter(Boolean));
      } else {
        inspEl.replaceChildren(...nodes.filter(Boolean));
      }
    }
    function openInlineInspectorPane(inspEl, triggerEl, opts) {
      if (!inspEl) return;
      if (typeof window.fdaiOpenInlineInspector === "function") {
        window.fdaiOpenInlineInspector(inspEl, triggerEl || null, opts);
      }
    }
    function normalizeCsPriority(sev) {
      const s = String(sev || "").toLowerCase();
      if (s === "critical") return { prio: "P0", cls: "prio-p0", tone: "sec", label: "치명", bucket: "critical" };
      if (s === "high") return { prio: "P1", cls: "prio-p1", tone: "sre", label: "높음", bucket: "high" };
      if (s === "medium") return { prio: "P2", cls: "prio-p2", tone: "neutral", label: "보통", bucket: "medium" };
      if (s === "low" || s === "info" || s === "clear") return { prio: "P3", cls: "prio-p3", tone: "live", label: s === "clear" ? "안전" : "낮음", bucket: "clear" };
      return { prio: "검토", cls: "prio-tbd", tone: "neutral", label: "미판정", bucket: "undetermined" };
    }
    function csPriorityPill(prio, prioCls) {
      const cls = prioCls || (prio === "P0" ? "prio-p0" : prio === "P1" ? "prio-p1" : prio === "P2" ? "prio-p2" : prio === "P3" ? "prio-p3" : "prio-tbd");
      return domEl("span", { className: `cs-prio-pill ${cls}`, text: prio || "검토" });
    }
    function csCategoryInfo(ruleId, weaknessClass, producers) {
      const r = `${ruleId || ""} ${weaknessClass || ""}`.toLowerCase();
      const p = Array.isArray(producers) ? producers.join(",").toLowerCase() : String(producers || "").toLowerCase();
      if (r.includes("gitleaks") || r.includes("secret") || p.includes("gitleaks")) {
        return { kind: "secret", label: "시크릿 점검", heading: "시크릿 노출 의심" };
      }
      if (r.includes("insecure_configuration") || r.includes("misconfig") || r.includes(".iac.") || p.includes("trivy config") || p.includes("fdai-rust-iac")) {
        return { kind: "config", label: "IaC · 보안 설정", heading: "보안 설정 기준 위반" };
      }
      if (p.includes("fdai-sca") || r.includes("vulnerable_dependency") || window.fdaiCodeSecurityUI.category(ruleId, weaknessClass, producers) === "dependency") {
        return { kind: "dependency", label: "패키지 의존성", heading: "취약한 패키지 의존성" };
      }
      return { kind: "sast", label: "정적 보안 검사", heading: hRes(weaknessClass || ruleId || "코드 보안 이슈") };
    }
    function csAdvisoryLinks(advIds) {
      const list = Array.isArray(advIds) ? advIds : [];
      const links = [];
      list.forEach((raw) => {
        const id = String(raw || "").trim();
        if (!id) return;
        if (/^CVE-\d{4}-\d+$/i.test(id)) {
          links.push({ label: `NVD ${id} ↗`, href: `https://nvd.nist.gov/vuln/detail/${encodeURIComponent(id)}` });
        } else if (/^GHSA-[a-z0-9-]+$/i.test(id)) {
          links.push({ label: opsTx(`GitHub 취약점 공지 ${id} ↗`, `GitHub advisory ${id} ↗`), href: `https://github.com/advisories/${encodeURIComponent(id)}` });
        } else if (/^GO-\d{4}-\d+$/i.test(id)) {
          links.push({ label: opsTx(`Go 취약점 공지 ${id} ↗`, `Go advisory ${id} ↗`), href: `https://pkg.go.dev/vuln/${encodeURIComponent(id)}` });
        }
      });
      return links;
    }
    function translateDecidingFact(fact) {
      const m = {
        impact: ["영향 범위", "Impact"],
        attack_vector: ["공격 경로", "Attack path"],
        attack_complexity: ["공격 난이도", "Attack difficulty"],
        privileges_required: ["필요한 권한", "Privileges needed"],
        user_interaction: ["사용자 동작 필요 여부", "Whether a user must act"],
      };
      const hit = m[String(fact || "").toLowerCase()];
      return hit ? opsTx(hit[0], hit[1]) : String(fact || "");
    }
    function openChatWithPrompt(questionText, focusContext) {
      if (focusContext && typeof window.fdaiAskChatWithContext === "function") {
        window.fdaiAskChatWithContext(questionText, focusContext);
        return true;
      }
      if (typeof window.fdaiOpenChatWithPrompt === "function") {
        window.fdaiOpenChatWithPrompt(questionText);
        return true;
      }
      showToast("채팅 연동이 준비되지 않았습니다. 채팅 패널 연결 상태를 확인해 주세요.");
      return false;
    }

    const CS_ISSUES = [];
    let csSev = "all", csLang = "all", csQuery = "", selectedCsId = "";
    let csVisibleRows = [];
    function syncCodeSecCounts() {
      const counts = {
        all: CS_ISSUES.length,
        critical: CS_ISSUES.filter((x) => x.sev === "critical").length,
        high: CS_ISSUES.filter((x) => x.sev === "high").length,
        medium: CS_ISSUES.filter((x) => x.sev === "medium").length,
        undetermined: CS_ISSUES.filter((x) => x.sev === "undetermined").length,
        clear: CS_ISSUES.filter((x) => x.sev === "clear").length,
      };
      document.querySelectorAll("[data-cs-sev]").forEach((b) => {
        const k = b.getAttribute("data-cs-sev") || "all";
        const badge = b.querySelector(".tab-count, .cs-badge");
        if (badge && Object.prototype.hasOwnProperty.call(counts, k)) {
          badge.textContent = String(counts[k]);
        }
      });
    }
    function normalizeCodeSecDisplayPath(rawPath) {
      let s = String(rawPath || "").trim();
      if (!s) return "";
      s = s.replace(/\\/g, "/");
      s = s.replace(/^(?:\.\/|\/)?(?:\.fdai\/)?code-security-work\/sources\/[0-9a-f]{7,64}\//i, "");
      s = s.replace(/^(?:\.\/|\/)?sources\/[0-9a-f]{16,64}\//i, "");
      s = s.replace(/^\.\//, "");
      return s;
    }
    function normalizeCodeSecTextPaths(rawText) {
      return String(rawText || "")
        .replace(/(?:\.fdai\/)?code-security-work\/sources\/[0-9a-f]{7,64}\//gi, "")
        .replace(/\bsources\/[0-9a-f]{16,64}\//gi, "");
    }
    function sanitizeCodeSecTitle(rawTitle) {
      let s = String(rawTitle || "");
      s = s.replace(/·\s*(?:\\r\\n|\\r|\\n|r\\n-?|[\r\n\t])+\s*\*\*\*\[REDACTED/gi, "· ***[REDACTED");
      s = s.replace(/(?:\\r\\n|\\r|\\n|r\\n-?|[\r\n\t])+/g, " ");
      s = s.replace(/\s{2,}/g, " ").trim();
      return normalizeCodeSecTextPaths(s);
    }

    const csSourceCache = new Map();
    const csSourceSelection = new Map();
    function buildCodeSecuritySourceCard(cur, reviewOpts = {}) {
      const card = domEl("section", { className: "cs-workbench-wrap", attrs: { "aria-label": csEntT("문제 코드", "Finding source") } });
      let requestSequence = 0;
      let displayedContext = cur.codeContext || { lines: [] };
      const fetchSourceContext = async (step = null, line = null, radius = 12) => {
        const key = JSON.stringify([cur.id, cur.commitSha, step, line, radius]);
        if (csSourceCache.has(key)) return csSourceCache.get(key);
        const controller = new AbortController();
        const timer = setTimeout(() => controller.abort(), 10000);
        try {
          const query = new URLSearchParams({ radius: String(radius) });
          if (step != null) query.set("step", String(step));
          if (line != null) query.set("line", String(line));
          const response = await fetch(`/api/v1/operations/code-security/issues/${encodeURIComponent(cur.id)}/source-context?${query}`, {
            headers: { Accept: "application/json" }, signal: controller.signal,
          });
          const payload = await response.json();
          if (!response.ok) throw new Error(payload.reason || `HTTP ${response.status}`);
          const ctx = payload.data;
          if (!ctx || !Array.isArray(ctx.lines) || ctx.commit_sha !== cur.commitSha) throw new Error("source_context_identity_mismatch");
          if (csSourceCache.size >= 48) csSourceCache.delete(csSourceCache.keys().next().value);
          csSourceCache.set(key, ctx);
          return ctx;
        } finally {
          clearTimeout(timer);
        }
      };
      const show = (ctx) => {
        if (window.fdaiCodeSecurityUI.category(cur.ruleId, cur.weaknessClass, cur.producers || cur.tool) === "secret") {
          ctx = { ...ctx, lines: [], redacted: true };
        }
        displayedContext = ctx;
        const headerActions = [];
        if (!["git-blob", "retained-scan-snapshot"].includes(ctx.context_source)) {
          headerActions.push(domEl("button", {
            type: "button",
            className: "cs-btn cs-btn-sm",
            text: csEntT("스캔 커밋의 원문 보기", "View source at scan commit"),
            on: { click: () => load(null, null, true) },
          }));
        }
        let inlineComment = null;
        if (typeof window.fdaiCodeSecurityUI.reviewCommentCard === "function") {
          const extraNodes = typeof reviewOpts.getExtraNodes === "function"
            ? reviewOpts.getExtraNodes((stepIdx, lineOverride) => fetchSourceContext(stepIdx, lineOverride, 6))
            : (reviewOpts.extraNodes || []);
          inlineComment = window.fdaiCodeSecurityUI.reviewCommentCard(cur, ctx, {
            ...reviewOpts,
            extraNodes,
          });
        }
        card.replaceChildren(
          window.fdaiCodeSecurityUI.sourceViewer(ctx, {
            label: ctx.file_path || normalizeCodeSecDisplayPath(cur.filePath || cur.path),
            language: cur.lang,
            headerActions,
            inlineComment,
            navigate: (line) => load(null, line, true),
          })
        );
      };
      const load = async (step = null, line = null, focusSource = false) => {
        const accept = (context) => {
          if (csSourceSelection.size >= 32 && !csSourceSelection.has(cur.id)) {
            csSourceSelection.delete(csSourceSelection.keys().next().value);
          }
          csSourceSelection.set(cur.id, { revision: cur.commitSha, step: null, line });
          show(context);
          if (focusSource) {
            const codeRegion = card.querySelector(".cs-workbench-code");
            const shell = card.querySelector(".cs-wb-file-shell");
            const pane = card.closest?.('[data-float-inspector="panel"], .wb-col-inspector');
            if (pane && shell && typeof pane.scrollTo === "function") {
              const stickyH = pane.querySelector(":scope > .cs-float-inline-head")?.getBoundingClientRect().height || 0;
              const targetTop = shell.getBoundingClientRect().top - pane.getBoundingClientRect().top + pane.scrollTop - stickyH - 12;
              pane.scrollTo({ top: Math.max(0, targetTop), behavior: "auto" });
            } else {
              shell?.scrollIntoView?.({ block: "start" });
            }
            codeRegion?.focus?.({ preventScroll: true });
          }
        };
        const sequence = ++requestSequence;
        const key = JSON.stringify([cur.id, cur.commitSha, step, line, 12]);
        if (csSourceCache.has(key)) {
          accept(csSourceCache.get(key));
          return;
        }
        card.querySelector("[data-source-feedback]")?.remove();
        const loading = domEl("div", {
          className: "cs-source-loading", attrs: { role: "status", "aria-busy": "true", "data-source-feedback": "" },
          text: csEntT("스캔 커밋의 코드 컨텍스트를 불러오는 중입니다.", "Loading source context at the scan commit."),
        });
        if (displayedContext.lines?.length) card.append(loading);
        else card.replaceChildren(loading);
        try {
          const ctx = await fetchSourceContext(step, line, 12);
          if (sequence !== requestSequence || !card.isConnected) return;
          accept(ctx);
        } catch (error) {
          if (sequence !== requestSequence || !card.isConnected) return;
          show(displayedContext);
          const feedback = domEl("div", { className: "insp-card", attrs: { role: "alert", "data-source-feedback": "" } },
            domEl("strong", { text: csEntT("스캔 커밋의 소스를 확인하지 못했습니다.", "Source at the scan commit is unavailable.") }),
            domEl("p", { className: "insp-summary", text: csEntT("현재 코드 표시는 유지했습니다. 저장소 등록 경로와 스캔 시 보존된 원문을 확인하세요. 현재 작업 파일로 대체하지 않습니다.", "The existing source display is retained. Check the repository binding and retained scan source. Current worktree files are not substituted.") }),
            domEl("code", { text: String(error.message || "source_unavailable") }),
            domEl("button", { type: "button", className: "cs-btn cs-btn-sm", text: csEntT("다시 조회", "Retry"),
              on: { click: () => load(step, line, true) } }),
          );
          card.append(feedback);
          if (focusSource) feedback.querySelector("button")?.focus();
        }
      };
      show(cur.codeContext || { lines: [] });
      return { card, load };
    }

    function renderCodeSecurityInspector(cur) {
      const insp = document.getElementById("csInspectorPane");
      if (!insp) return;
      if (!cur) {
        replaceInspectorBody(
          insp,
          mkEmptyBox(
            "선택된 코드 보안 항목 없음",
            !CS_ISSUES.length
              ? "수집된 스캔 이력이 없거나 수집 대기 중입니다 (미측정)."
              : "심각도·언어 필터 또는 검색어를 초기화해 다른 항목을 확인하세요."
          )
        );
        return;
      }
      const cat = csCategoryInfo(cur.ruleId, cur.weaknessClass, cur.producers || cur.tool);
      const producers = Array.isArray(cur.producers) && cur.producers.length ? cur.producers : [cur.tool || "스캐너 미기재"];
      const isCorroborated = String(cur.confidence || "").toLowerCase() === "corroborated" || producers.length > 1;
      const rawLocLabel = cur.filePath
        ? (cur.startLine ? `${cur.filePath}:${cur.startLine}` : cur.filePath)
        : (cur.path || "위치 정보 미수집");
      const cleanFilePath = normalizeCodeSecDisplayPath(cur.filePath);
      const cleanLocLabel = cleanFilePath
        ? (cur.startLine ? `${cleanFilePath}:${cur.startLine}` : cleanFilePath)
        : normalizeCodeSecDisplayPath(cur.path || "위치 정보 미수집");
      const locLabel = cleanLocLabel;
      const rawOriginalTitle = sanitizeCodeSecTitle(cur.humanTitle || cur.title || cur.id);
      const cleanTitle = typeof window.fdaiCodeSecurityUI?.localizeFindingTitle === "function"
        ? sanitizeCodeSecTitle(window.fdaiCodeSecurityUI.localizeFindingTitle({ ...cur, rawTitle: rawOriginalTitle }))
        : rawOriginalTitle;
      const shortCommit = cur.commitSha ? String(cur.commitSha).slice(0, 8) : "";

      const cleanHeading = typeof window.fdaiCodeSecurityUI?.localizeWeakness === "function"
        ? window.fdaiCodeSecurityUI.localizeWeakness(cur.weaknessClass, cur.ruleId)
        : (String(cat.heading || "").trim() || "보안 취약점");
      const producerDisplay = producers
        .map((p) => (String(p).toLowerCase() === "trivy" ? "Trivy" : p))
        .join(", ");

      const headTitle = cur.unmaintained && cur.packageName
        ? opsTx(`${cur.packageName} ${cur.installedVersion}: 관리 중단된 패키지`, `${cur.packageName} ${cur.installedVersion}: unmaintained package`)
        : cat.kind === "dependency" && cur.packageName
        ? opsTx(
          `${cur.packageName}${cur.installedVersion ? ` ${cur.installedVersion}` : ""} 취약점`,
          `Vulnerability in ${cur.packageName}${cur.installedVersion ? ` ${cur.installedVersion}` : ""}`
        )
        : cleanTitle;
      const reading = opsReadCodeFinding({
        kind: cat.kind,
        repo: cur.repo,
        place: cleanLocLabel,
        pkg: cur.packageName,
        version: cur.installedVersion,
        fixed: cur.fixedVersion,
        cvss: cur.cvssScore,
        exploited: Boolean(cur.knownExploited),
        unmaintained: cur.unmaintained,
        weakness: [cleanHeading, opsEnOf(cleanHeading)],
        here: true,
      });

      // 1. Hero Header Card (clean relative path + single-row copy button + concise inline summary)
      const heroBadges = [
        mkBadge(cur.tone, `${cur.sevLabel} · ${cur.prio}`, true),
        domEl("span", { className: "cs-mini-tag", text: cat.label }),
      ];
      if (typeof cur.cvssScore === "number") {
        heroBadges.push(domEl("span", { className: "cs-cvss-chip", text: `CVSS ${cur.cvssScore.toFixed(1)}` }));
      }
      if (cur.knownExploited) {
        heroBadges.push(domEl("span", { className: "cs-mini-tag is-kev", text: opsTx("실제 공격 기록 있음", "Used in attacks") }));
      }
      if (isCorroborated) {
        heroBadges.push(domEl("span", { className: "cs-mini-tag is-corroborated", text: opsTx("여러 도구가 확인", "Found by several tools") }));
      }
      const copyPathBtn = cleanFilePath
        ? domEl("button", {
            type: "button",
            className: "cs-btn cs-btn-sm cs-hero-copy-btn",
            attrs: { "data-action-surface": "copy" },
            text: "경로 복사",
            on: {
              click: (ev) => {
                const b = ev.currentTarget;
                navigator.clipboard?.writeText(cleanLocLabel).then(
                  () => { flashBtnFeedback(b, "복사됨 ✓", 1800); showToast(`파일 경로를 복사했습니다: ${cleanLocLabel}`); },
                  () => showToast(cleanLocLabel)
                );
              },
            },
          })
        : null;

      const heroCard = domEl(
        "div",
        { className: "insp-card cs-hero-card" },
        domEl(
          "div",
          { className: "ops-tile-head" },
          domEl("div", { className: "cs-hero-badges" }, ...heroBadges),
          mkCopyLinkBtn("code-security", cur.id)
        ),
        domEl("strong", { className: "cs-hero-title", text: headTitle }),
        domEl(
          "div",
          { className: "cs-hero-meta" },
          domEl("span", {
            className: "ops-mono cs-hero-path insp-kv-wrap",
            attrs: {
              title: rawLocLabel,
              "data-ut-tip": `${cur.repo}${cur.commitSha ? ` @ ${cur.commitSha}` : ""} · ${rawLocLabel}`,
            },
            text: `${cur.repo}${shortCommit ? ` @ ${shortCommit}` : ""} · ${cleanLocLabel}`,
          }),
          copyPathBtn
        )
      );
      const summaryCard = opsSummarySection(...reading.summary.map(opsPair));

      // 2. Facts. A row without a value is left out, so an empty reading never looks like a finding.
      const packageUse = OPS_PACKAGE_USE_TEXT[cur.codeReachability];
      const isDependency = cat.kind === "dependency";
      const factsCard = opsSection(opsTx("상세 정보", "Details"), mkKvGrid([
        ["심각도", `${opsTx(cur.sevLabel, opsEnOf(cur.sevLabel))}${typeof cur.cvssScore === "number" ? ` · CVSS ${cur.cvssScore.toFixed(1)}` : ""}`],
        isDependency && cur.packageName ? ["패키지", `${cur.packageName}${cur.installedVersion ? ` ${cur.installedVersion}` : ""}`] : null,
        isDependency ? ["고친 버전", cur.fixedVersion || opsTx("수집되지 않음", "Not collected")] : ["위치", cleanLocLabel],
        packageUse ? ["코드에서 사용하는지", opsPair(packageUse)] : null,
        ["찾은 도구", producerDisplay],
        cur.dueDays != null ? ["권장 조치 기한", opsTx(`${cur.dueDays}일 이내`, `Within ${cur.dueDays} days`)] : null,
        cur.time && cur.time !== "-" ? ["마지막 확인", cur.observedAt ? formatEventClockWithDate(cur.observedAt) : cur.time] : null,
      ].filter(Boolean)));

      const cveFromRule = /^(?:CVE|GHSA)-/i.test(String(cur.ruleId || "").trim()) ? String(cur.ruleId).trim() : "";
      const advPrimary = (Array.isArray(cur.advisoryIds) && cur.advisoryIds[0]) || cveFromRule || cur.id;
      const aiPrompt = `${cur.repo} 저장소의 ${cleanLocLabel}에서 탐지된 ${cleanTitle} (${cur.sevLabel} · ${cur.prio}, ${advPrimary})의 실제 영향 범위와 안전한 패치 방법을 알려줘.`;
      const focusDisplayTitle = advPrimary && !cleanTitle.includes(advPrimary)
        ? `${advPrimary} · ${cleanTitle}`
        : cleanTitle;
      const openAiReview = () => openChatWithPrompt(aiPrompt, {
        source_domain: "operations",
        source_panel: "code-security",
        entity_kind: "code_finding",
        entity_id: String(cur.id || advPrimary || ""),
        display_title: focusDisplayTitle,
        raw_reason: String(advPrimary || cur.ruleId || cur.weaknessClass || ""),
      });

      const decidingFacts = Array.isArray(cur.decidingFacts) ? cur.decidingFacts.filter(Boolean) : [];
      const flowSteps = Array.isArray(cur.flowSteps) ? cur.flowSteps : [];
      const advLinks = csAdvisoryLinks(cur.advisoryIds);

      const sourceWorkbench = buildCodeSecuritySourceCard(cur, {
        advisoryLinks: advLinks,
        renderCommandBlock: (cmd, lang, title) => createOpsCodeBlock(cmd, lang, title),
        onCopyDiff: (diffText, btn) => {
          navigator.clipboard?.writeText(diffText).then(
            () => { flashBtnFeedback(btn, csEntT("Diff 복사됨 ✓", "Copied ✓"), 1800); showToast(csEntT("권장 수정안 Diff를 복사했습니다.", "Copied suggested diff.")); },
            () => showToast(diffText)
          );
        },
        onCopyCommand: (cmdText, btn) => {
          navigator.clipboard?.writeText(cmdText).then(
            () => { flashBtnFeedback(btn, csEntT("복사됨 ✓", "Copied ✓"), 1800); showToast(csEntT("로컬 확인 명령을 복사했습니다.", "Copied local command.")); },
            () => showToast(cmdText)
          );
        },
        onAskAi: openAiReview,
        getExtraNodes: (loadStepSourceFn) => {
          const extras = [];
          if (decidingFacts.length) {
            extras.push(
              domEl(
                "div",
                { style: "display:grid;gap:6px" },
                domEl("div", { className: "insp-title", style: "margin:0", text: opsTx("심각도를 확정하려면 더 확인할 항목", "Still to check before the severity is final") }),
                domEl("div", { className: "cs-chip-row" }, ...decidingFacts.map((f) => domEl("span", { className: "cs-mini-tag", text: translateDecidingFact(f) })))
              )
            );
          }
          if (flowSteps.length && typeof window.fdaiCodeSecurityUI?.flowTimeline === "function") {
            const timeline = window.fdaiCodeSecurityUI.flowTimeline(flowSteps, {
              findingKind: cat.kind,
              primaryFile: cleanFilePath,
              primaryLine: cur.startLine,
              interactive: true,
              language: cur.lang,
              normalizePath: normalizeCodeSecDisplayPath,
              loadStepSource: loadStepSourceFn,
            });
            if (timeline) extras.push(timeline);
          }
          if (advLinks.length && !(cat.kind === "dependency" && !cur.fixedVersion)) {
            extras.push(
              domEl(
                "div",
                { className: "cs-chip-row" },
                ...advLinks.map((lk) =>
                  domEl("a", {
                    className: "cs-advisory-link",
                    href: lk.href,
                    attrs: { target: "_blank", rel: "noopener noreferrer", "data-action-surface": "external" },
                    text: lk.label,
                  })
                )
              )
            );
          }
          return extras;
        },
      });
      const codeCard = sourceWorkbench.card;

      // 5. Action Bridge Card
      const actionCard = domEl(
        "div",
        { className: "insp-card" },
        domEl("div", { className: "insp-title", text: opsTx("관련 화면", "Related screens") }),
        domEl("a", { className: "insp-action-item", href: buildPanelItemUrl("vulnerability-risk", advPrimary), attrs: { "data-action-surface": "navigate" } }, domEl("span", { text: opsTx("취약점 · 노출 위험", "Vulnerability & exposure risk") })),
        domEl(
          "div",
          { className: "toolbar-inline", style: "flex-wrap:wrap;gap:6px" },
          domEl("button", {
            type: "button",
            className: "cs-btn cs-btn-sm",
            text: "근거 JSON 복사",
            attrs: { "data-no-float-open": "true", "data-action-surface": "copy" },
            on: {
              click: (ev) => opsCopyJson({
                id: cur.id,
                title: cleanTitle,
                severity: cur.sev,
                priority: cur.prio,
                rule_id: cur.ruleId || cur.weaknessClass || null,
                advisory_ids: cur.advisoryIds || [],
                cwe_ids: cur.cweIds || [],
                file_path: cleanLocLabel,
                commit_sha: cur.commitSha || null,
                repo: cur.repo || null,
                time: cur.observedAt || cur.time || null,
              }, "코드 보안 근거 JSON", ev.currentTarget),
            },
          }),
          cur.sev
            ? domEl("button", {
                type: "button",
                className: "cs-btn cs-btn-sm",
                text: opsTx("같은 심각도만 보기", "Show the same severity"),
                attrs: { "data-no-float-open": "true" },
                on: {
                  click: () => {
                    const sevBtn = document.querySelector(`[data-cs-sev="${CSS.escape(cur.sev)}"]`);
                    if (sevBtn instanceof HTMLElement) sevBtn.click();
                  },
                },
              })
            : null,
          cur.ruleId
            ? domEl("button", {
                type: "button",
                className: "cs-btn cs-btn-sm",
                text: opsTx("같은 규칙만 보기", "Show the same rule"),
                attrs: { "data-no-float-open": "true" },
                on: {
                  click: () => {
                    const inp = document.getElementById("csSearchInput");
                    if (inp) {
                      inp.value = String(cur.ruleId);
                      inp.dispatchEvent(new Event("input", { bubbles: true }));
                    }
                  },
                },
              })
            : null,
          (cur.sev === "critical" || cur.sev === "high")
            ? domEl("button", {
                type: "button",
                className: "cs-btn cs-btn-sm",
                text: "체크리스트 추가",
                attrs: { "data-no-float-open": "true" },
                on: {
                  click: (ev) => opsAddChecklist(
                    `[코드보안 ${cur.prio}] ${cleanTitle} (${cleanLocLabel})`,
                    { panel: "code-security", entityId: cur.id, severity: cur.sev },
                    ev.currentTarget
                  ),
                },
              })
            : null,
          domEl("button", {
            type: "button",
            className: "cs-btn cs-btn-sm",
            attrs: { "data-action-surface": "chat" },
            text: opsTx("AI에게 물어보기", "Ask AI"),
            on: { click: openAiReview },
          })
        )
      );

      // 6. Collapsible Technical Details (only 1-2 essential operational IDs)
      const primaryRefId = (Array.isArray(cur.advisoryIds) && cur.advisoryIds.length)
        ? cur.advisoryIds.join(", ")
        : (cur.ruleId || cur.weaknessClass || cur.id);
      const techRows = [
        primaryRefId ? ["CVE / 규칙 ID", primaryRefId] : null,
        cur.commitSha
          ? ["스캔 커밋 SHA", cur.commitSha]
          : (rawLocLabel && rawLocLabel !== cleanLocLabel ? ["원본 파일 경로", rawLocLabel] : null),
      ].filter(Boolean).slice(0, 2);

      const entCards = typeof window.fdaiBuildCsEnterpriseInspectorCards === "function"
        ? window.fdaiBuildCsEnterpriseInspectorCards(cur)
        : [];
      const linkParams = new URLSearchParams(location.search);
      const conflictingLink = linkParams.get("item") === cur.id
        && ((linkParams.has("sev") && linkParams.get("sev") !== cur.sev)
          || (linkParams.has("lang") && linkParams.get("lang") !== cur.lang));
      const selectionNotice = conflictingLink ? domEl("p", {
        className: "insp-summary", attrs: { role: "status" },
        text: csEntT("요청한 항목을 정확히 표시하기 위해 링크의 언어·심각도 필터보다 항목 선택을 우선했습니다.", "The exact linked finding takes precedence over conflicting language and severity filters."),
      }) : null;
      replaceInspectorBody(
        insp,
        heroCard,
        selectionNotice,
        summaryCard,
        opsNextSection(reading.steps.map(opsPair)),
        factsCard,
        codeCard,
        ...entCards,
        actionCard,
        mkTechDetails(techRows)
      );
      const sourceSelection = csSourceSelection.get(cur.id);
      if (!cur.codeContext?.lines?.length || sourceSelection?.revision === cur.commitSha) {
        queueMicrotask(() => {
          if (codeCard.isConnected) sourceWorkbench.load(
            sourceSelection?.revision === cur.commitSha ? sourceSelection.step : null,
            sourceSelection?.revision === cur.commitSha ? sourceSelection.line : null,
          );
        });
      }
    }
    function selectCodeSecurityRow(itemId, triggerEl, openDrawer) {
      const key = String(itemId || "");
      const hit = csVisibleRows.find((r) => String(r.id) === key) || CS_ISSUES.find((r) => String(r.id) === key);
      if (!hit) return;
      selectedCsId = hit.id;
      const tbody = document.getElementById("csTableBody");
      const insp = document.getElementById("csInspectorPane");
      if (tbody) {
        tbody.querySelectorAll("tr[data-cs-id]").forEach((row) => {
          const on = row.getAttribute("data-cs-id") === String(hit.id);
          row.classList.toggle("row-active", on);
          row.setAttribute("aria-selected", String(on));
        });
      }
      renderCodeSecurityInspector(hit);
      clearDeepLinkNotFound("code-security");
      reflectSelectedItemUrl(hit.id);
      if (openDrawer && insp) {
        openInlineInspectorPane(
          insp,
          triggerEl || tbody?.querySelector(`tr[data-cs-id="${CSS.escape(String(hit.id))}"]`),
          { userGesture: true }
        );
      }
    }
    let csPage = 1;
    const CS_PAGE_SIZE = 25;
    function renderCodeSecurity() {
      syncCodeSecCounts();
      const tbody = document.getElementById("csTableBody");
      const insp = document.getElementById("csInspectorPane");
      const sum = document.getElementById("csResultSummary");
      const pagerHost = document.getElementById("csTablePager");
      if (!tbody || !insp) return;
      const q = csQuery.trim().toLowerCase();
      const csResetBtn = document.getElementById("csResetFiltersBtn");
      if (csResetBtn) csResetBtn.hidden = csSev === "all" && csLang === "all" && !q;
      const rows = CS_ISSUES.filter((it) => {
        const sOk = csSev === "all" || it.sev === csSev;
        const lOk = csLang === "all" || it.lang === csLang;
        const qOk = !q || `${it.id} ${it.humanTitle || ""} ${it.title} ${it.repo} ${it.filePath || ""} ${it.path} ${it.packageName || ""} ${it.tool} ${(it.advisoryIds || []).join(" ")}`.toLowerCase().includes(q);
        return sOk && lOk && qOk && matchesOpsQuery("code-security", it);
      });
      csVisibleRows = rows;
      if (!rows.length) {
        if (sum) sum.textContent = `표시 0 / 전체 ${CS_ISSUES.length}건 · 조건을 조정하거나 검색어를 초기화하세요.`;
        if (pagerHost) pagerHost.replaceChildren();
        const emptyText = !CS_ISSUES.length
          ? "수집된 코드 보안 스캔 결과가 없습니다 (미측정 또는 0건)."
          : "조건에 일치하는 취약점이 없습니다.";
        tbody.replaceChildren(
          domEl("tr", null, domEl("td", { attrs: { colspan: "5" }, style: "text-align:center;padding:18px;color:var(--cs-text-soft)", text: emptyText }))
        );
        renderCodeSecurityInspector(null);
        return;
      }
      const totalPages = Math.max(1, Math.ceil(rows.length / CS_PAGE_SIZE));
      if (csPage > totalPages) csPage = totalPages;
      if (csPage < 1) csPage = 1;
      const pageStart = (csPage - 1) * CS_PAGE_SIZE;
      const pageRows = rows.slice(pageStart, pageStart + CS_PAGE_SIZE);
      if (!rows.some((r) => r.id === selectedCsId)) selectedCsId = pageRows[0].id;
      if (sum) {
        sum.textContent = rows.length > CS_PAGE_SIZE
          ? `표시 ${opsFormatNumber(pageStart + 1)}–${opsFormatNumber(pageStart + pageRows.length)} / 필터 ${opsFormatNumber(rows.length)}건 (전체 ${opsFormatNumber(CS_ISSUES.length)}건) · 행을 클릭하면 우측 상세 드로어가 열립니다.`
          : `표시 ${opsFormatNumber(rows.length)} / 전체 ${opsFormatNumber(CS_ISSUES.length)}건 · 행을 클릭하면 우측 상세 드로어에서 실측 코드 컨텍스트와 권장 조치를 확인할 수 있습니다.`;
      }
      const frag = document.createDocumentFragment();
      pageRows.forEach((it) => {
        const isActive = it.id === selectedCsId;
        const rawRowTitle = sanitizeCodeSecTitle(it.humanTitle || it.title);
        const titleText = typeof window.fdaiCodeSecurityUI?.localizeFindingTitle === "function"
          ? sanitizeCodeSecTitle(window.fdaiCodeSecurityUI.localizeFindingTitle({ ...it, rawTitle: rawRowTitle }))
          : rawRowTitle;
        const pkgDup = it.packageName && titleText.includes(it.packageName);
        const rowCleanPath = normalizeCodeSecDisplayPath(it.filePath);
        const locSub = rowCleanPath
          ? `${it.repo} · ${rowCleanPath}${it.startLine ? `:${it.startLine}` : ""}${it.packageName && !pkgDup ? ` · ${it.packageName}` : ""}`
          : `${it.repo}/${normalizeCodeSecDisplayPath(it.path)}`;
        const titleChips = [];
        if (it.knownExploited) titleChips.push(domEl("span", { className: "cs-mini-tag is-kev", text: "KEV" }));
        if (String(it.confidence || "").toLowerCase() === "corroborated") titleChips.push(domEl("span", { className: "cs-mini-tag is-corroborated", text: "교차검증" }));
        const expLbl = it.reachability?.exposure_label || "";
        if (expLbl === "deployed_internet_exposed") titleChips.push(domEl("span", { className: "cs-mini-tag is-kev", text: "외부노출" }));
        else if (expLbl === "deployed_internet_waf_mitigated") titleChips.push(domEl("span", { className: "cs-mini-tag", text: "WAF보호" }));
        else if (expLbl === "deployed_internal_only") titleChips.push(domEl("span", { className: "cs-mini-tag", text: "내부배포" }));
        if (it.triageState && it.triageState !== "open") {
          titleChips.push(domEl("span", { className: "cs-mini-tag", text: csEntTriageLabel(it.triageState) }));
        }
        const sevCellNodes = [mkStatusInline(it.tone, it.sevLabel, true)];
        if (typeof it.cvssScore === "number") {
          sevCellNodes.push(domEl("span", { className: "cs-cvss-chip", text: it.cvssScore.toFixed(1) }));
        }
        const tr = domEl(
          "tr",
          {
            className: isActive ? "row-active" : "",
            style: "cursor:pointer",
            attrs: { "data-cs-id": it.id, tabindex: "0", "aria-selected": String(isActive) },
          },
          domEl("td", null, csPriorityPill(it.prio, it.prioCls)),
          domEl(
            "td",
            null,
            domEl("div", { className: "cs-row-title-line" }, domEl("span", { className: "cell-strong", attrs: { title: titleText } }, opsHighlightNode(titleText, csQuery)), ...titleChips),
            domEl("div", { className: "ops-muted ops-mono", attrs: { title: locSub } }, opsHighlightNode(locSub, csQuery))
          ),
          domEl("td", { text: `${it.lang} · ${it.tool}` }),
          domEl("td", null, domEl("div", { className: "cs-sev-cell" }, ...sevCellNodes)),
          domEl("td", { className: "ops-mono", text: it.time })
        );
        frag.appendChild(tr);
      });
      tbody.replaceChildren(frag);
      if (!tbody.dataset.delegatedBound) {
        tbody.dataset.delegatedBound = "1";
        tbody.addEventListener("click", (ev) => {
          const tr = ev.target instanceof Element ? ev.target.closest("tr[data-cs-id]") : null;
          if (!tr) return;
          ev.stopPropagation();
          selectCodeSecurityRow(tr.getAttribute("data-cs-id"), tr, true);
        });
        tbody.addEventListener("keydown", (ev) => {
          const tr = ev.target instanceof Element ? ev.target.closest("tr[data-cs-id]") : null;
          if (!tr) return;
          const cid = tr.getAttribute("data-cs-id");
          if (ev.key === "Enter" || ev.key === " ") {
            ev.preventDefault();
            ev.stopPropagation();
            selectCodeSecurityRow(cid, tr, true);
          } else if (ev.key === "ArrowDown" || ev.key === "ArrowUp") {
            ev.preventDefault();
            ev.stopPropagation();
            const trs = Array.from(tbody.querySelectorAll("tr[data-cs-id]"));
            const idx = trs.indexOf(tr);
            if (idx >= 0 && trs.length) {
              const nextTr = trs[(idx + (ev.key === "ArrowDown" ? 1 : -1) + trs.length) % trs.length];
              selectCodeSecurityRow(nextTr.getAttribute("data-cs-id"), nextTr, true);
              nextTr.focus();
            }
          }
        });
      }
      if (pagerHost) {
        if (rows.length > CS_PAGE_SIZE) {
          pagerHost.replaceChildren(
            buildTablePager(rows.length, CS_PAGE_SIZE, csPage, (nextPage) => {
              csPage = nextPage;
              renderCodeSecurity();
            })
          );
        } else {
          pagerHost.replaceChildren();
        }
      }
      const cur = rows.find((r) => r.id === selectedCsId) || pageRows[0];
      renderCodeSecurityInspector(cur);
    }
    document.querySelectorAll("[data-cs-sev]").forEach((b) => b.addEventListener("click", (ev) => {
      ev.stopPropagation();
      csSev = b.getAttribute("data-cs-sev") || "all";
      csPage = 1;
      document.querySelectorAll("[data-cs-sev]").forEach((x) => x.classList.toggle("is-active", x === b));
      if (window.FdaiUrlState && typeof window.FdaiUrlState.set === "function") {
        window.FdaiUrlState.set({ sev: csSev === "all" ? null : csSev });
      } else if (typeof window.fdaiOpsUrlSet === "function") {
        window.fdaiOpsUrlSet({ sev: csSev === "all" ? null : csSev });
      }
      renderCodeSecurity();
      const cnt = document.querySelectorAll("#csTableBody tr[data-cs-id]").length;
      window.fdaiAnnounce?.(`코드 보안 심각도 필터 적용: ${cnt}건 표시`);
    }));
    document.querySelectorAll("[data-cs-lang]").forEach((b) => b.addEventListener("click", (ev) => {
      ev.stopPropagation();
      csLang = b.getAttribute("data-cs-lang") || "all";
      csPage = 1;
      document.querySelectorAll("[data-cs-lang]").forEach((x) => x.classList.toggle("is-active", x === b));
      if (window.FdaiUrlState && typeof window.FdaiUrlState.set === "function") {
        window.FdaiUrlState.set({ lang: csLang === "all" ? null : csLang });
      } else if (typeof window.fdaiOpsUrlSet === "function") {
        window.fdaiOpsUrlSet({ lang: csLang === "all" ? null : csLang });
      }
      renderCodeSecurity();
      const cnt = document.querySelectorAll("#csTableBody tr[data-cs-id]").length;
      window.fdaiAnnounce?.(`코드 보안 언어 필터 적용: ${cnt}건 표시`);
    }));
    const csSearch = document.getElementById("csSearchInput");
    const csClear = document.getElementById("csSearchClear");
    const csSearchDebounced = opsDebounce(() => renderCodeSecurity(), 220);
    csSearch?.addEventListener("input", () => { csQuery = csSearch.value || ""; csPage = 1; if (csClear) csClear.hidden = !csQuery; csSearchDebounced(); });
    csClear?.addEventListener("click", () => { if (csSearch) csSearch.value = ""; csQuery = ""; csPage = 1; csClear.hidden = true; renderCodeSecurity(); });
    document.getElementById("csResetFiltersBtn")?.addEventListener("click", () => {
      csSev = "all"; csLang = "all"; csQuery = ""; csPage = 1;
      if (csSearch) csSearch.value = "";
      if (csClear) csClear.hidden = true;
      document.querySelectorAll("[data-cs-sev]").forEach((x) => x.classList.toggle("is-active", x.getAttribute("data-cs-sev") === "all"));
      document.querySelectorAll("[data-cs-lang]").forEach((x) => x.classList.toggle("is-active", x.getAttribute("data-cs-lang") === "all"));
      if (window.FdaiUrlState && typeof window.FdaiUrlState.set === "function") {
        window.FdaiUrlState.set({ sev: null, lang: null, severity: null, status: null, scope: null, q: null });
      } else if (typeof window.fdaiOpsUrlSet === "function") {
        window.fdaiOpsUrlSet({ sev: null, lang: null, severity: null, status: null, scope: null, q: null });
      }
      renderCodeSecurity();
      window.fdaiAnnounce?.("코드 보안 필터를 초기화했습니다.");
      showToast("코드 보안 필터를 초기화했습니다.");
    });
    document.getElementById("csExportCsvBtn")?.addEventListener("click", (ev) => {
      const tbl = document.getElementById("csTable");
      if (!tbl) return;
      const filename = "fdai-code-security.csv";
      if (typeof window.fdaiExportTableCsv === "function") {
        window.fdaiExportTableCsv(tbl, filename);
      } else if (window.fdaiV1Table?.exportCsv) {
        window.fdaiV1Table.exportCsv(tbl, filename);
      } else {
        const csvLines = Array.from(tbl.querySelectorAll("tr")).map((tr) =>
          Array.from(tr.querySelectorAll("th, td"))
            .map((cell) => `"${String(cell.textContent || "").replace(/"/g, '""').trim()}"`)
            .join(",")
        );
        const blob = new Blob(["\uFEFF" + csvLines.join("\n")], { type: "text/csv;charset=utf-8;" });
        const url = URL.createObjectURL(blob);
        const a = domEl("a", { attrs: { href: url, download: filename } });
        document.body.appendChild(a);
        a.click();
        a.remove();
        setTimeout(() => URL.revokeObjectURL(url), 1000);
      }
      flashBtnFeedback(ev.currentTarget, "내보냄 ✓", 1800);
      showToast("현재 표시된 코드 보안 목록을 CSV로 내보냈습니다.");
    });
    document.getElementById("csExportJsonlBtn")?.addEventListener("click", (ev) => {
      opsExportJsonl(csVisibleRows, "fdai-code-security.jsonl", ev.currentTarget);
    });
    document.getElementById("codeSecScanForm")?.addEventListener("submit", (e) => {
      e.preventDefault();
      const repo = document.getElementById("codeSecRepoSelect")?.value || "";
      const refInput = document.getElementById("codeSecRefInput");
      const ref = (refInput?.value || "HEAD").trim() || "HEAD";
      if (!repo) {
        showToast("스캔 대상 저장소를 먼저 선택해 주세요.");
        return;
      }
      if (!/^[A-Za-z0-9._/@-]{1,80}$/.test(ref)) {
        showToast("브랜치 또는 커밋 참조 형식이 올바르지 않습니다 (영문·숫자·._/- 허용).");
        refInput?.focus();
        return;
      }
      const submitBtn = e.currentTarget?.querySelector('button[type="submit"]');
      if (!openChatWithPrompt(`${repo} 저장소의 ${ref} 참조에 대한 보안 스캔 요청 초안을 검토해 줘. 실제 스캔 등록이나 저장소 변경은 하지 마.`)) return;
      flashBtnFeedback(submitBtn, "초안 검토", 1800);
      showToast("스캔 요청 초안을 채팅에서 검토하세요. 스캔 큐 등록이나 실제 실행은 수행하지 않았습니다.");
    });
    /* deferred via registerPanelRenderer("code-security") (Wave 4 R040) */

    /* ---------------- 5B. VULNERABILITY-RISK (확인됨 · 노출 연계 · 사전 점검 통합) ---------------- */
    const VR_ITEMS = [];
    let vrTier = "all", vrExp = "all", vrConf = "all", vrQuery = "", selectedVrId = "";
