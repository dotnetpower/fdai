// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ---------------- 5. CODE SECURITY: findings and their panels ----------------
       The list shows places to fix, because one change often settles many findings.
       Repositories, packages and rules are in 10-code-security-enterprise.js. */
    let CS_ENTERPRISE_STATE = null;
    const CS_ISSUES = [];
    let csSev = "all", csLang = "all", csQuery = "", selectedCsId = "";
    let csRepo = "all", csExp = "all";
    // Set by the figures above the list: first, high, secret or fixable.
    let csFocus = "";
    let csGrouped = true;
    let csSort = null;
    let csPage = 1;
    let csVisibleRows = [];
    // Why the list has no measured rows. Empty while the first answer is on its way.
    let csUnreadReason = "";
    const CS_PAGE_SIZE = 15;
    /** Something was scanned, so a count of zero is a result and not a gap. */
    const csScanned = () => CS_ISSUES.length > 0 || Boolean(CS_ENTERPRISE_STATE?.scan_runs?.length || CS_ENTERPRISE_STATE?.repositories?.some((r) => r.last_scanned_at));
    const csIsRead = () => hydratedPanels.has("code-security") && !csUnreadReason;

    const CS_SEV_TEXT = {
      all: ["전체", "All"], critical: ["긴급", "Critical"], high: ["높음", "High"],
      medium: ["보통", "Medium"], clear: ["낮음", "Low"], undetermined: ["미판정", "Not rated"],
    };
    const CS_EXP_TEXT = {
      all: ["모든 배포 상태", "Any deployment"], exposed: ["외부 노출", "Exposed"], waf: ["WAF 뒤에서 노출", "Exposed behind a WAF"],
      internal: ["내부망에 배포", "Deployed, internal"], none: ["배포된 곳 못 찾음", "No deployment found"], unknown: ["확인 못 함", "Not checked"],
    };
    const CS_FOCUS_TEXT = {
      first: ["먼저 고칠 이슈", "Fix first"], high: ["긴급 · 높음", "Critical and high"],
      secret: ["비밀 값 의심", "Possible secrets"], fixable: ["고친 버전이 나온 이슈", "A fixed version is out"],
    };
    const CS_TOOL_TEXT = {
      "fdai-code-analyzer": ["코드 흐름 분석", "Code flow analysis"],
      "fdai-sca": ["패키지 취약점 점검", "Package vulnerability check"],
      "fdai-image-scanner": ["컨테이너 이미지 점검", "Container image check"],
      "fdai-rust-sast": ["코드 패턴 점검", "Code pattern check"],
      "fdai-rust-secrets": ["비밀 값 점검", "Secret check"],
      "fdai-rust-iac": ["인프라 코드 점검", "Infrastructure code check"],
      "sarif-import": ["외부 결과 가져오기", "Import of other results"],
      "trivy config": ["Trivy 설정 점검", "Trivy settings check"],
      "osv-scanner": ["OSV-Scanner", "OSV-Scanner"], trivy: ["Trivy", "Trivy"], gitleaks: ["Gitleaks", "Gitleaks"], syft: ["Syft", "Syft"],
    };
    const csToolName = (id) => (CS_TOOL_TEXT[String(id || "").toLowerCase()] ? opsTx(...CS_TOOL_TEXT[String(id).toLowerCase()]) : String(id || ""));
    const csCount = (n) => opsTx(`${Number(n || 0).toLocaleString()}건`, Number(n || 0).toLocaleString());

    function normalizeCsPriority(sev) {
      const s = String(sev || "").toLowerCase();
      if (s === "critical") return { prio: "P0", cls: "prio-p0", tone: "sec", label: "긴급", bucket: "critical" };
      if (s === "high") return { prio: "P1", cls: "prio-p1", tone: "sre", label: "높음", bucket: "high" };
      if (s === "medium") return { prio: "P2", cls: "prio-p2", tone: "neutral", label: "보통", bucket: "medium" };
      if (s === "low" || s === "info" || s === "clear") return { prio: "P3", cls: "prio-p3", tone: "live", label: s === "clear" ? "안전" : "낮음", bucket: "clear" };
      return { prio: "검토", cls: "prio-tbd", tone: "neutral", label: "미판정", bucket: "undetermined" };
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

    /** Why the code is missing, in words that say what to do. */
    function csSourceProblem(code) {
      if (/abort|timed? ?out/i.test(code)) return csEntT("응답이 늦어 중단했습니다. 다시 조회해 보세요.", "The answer took too long. Try again.");
      if (/not_registered|repository/.test(code)) return csEntT("저장소가 등록되어 있지 않거나 저장소 경로가 바뀌었습니다. '저장소 · 스캔' 탭에서 확인하세요.", "The repository is not registered or its path changed. Check the Repositories tab.");
      if (/identity_mismatch/.test(code)) return csEntT("저장된 코드가 스캔한 커밋과 달라 보여 주지 않습니다. 다시 스캔하세요.", "The stored code is from another commit, so it is not shown. Scan again.");
      return csEntT("스캔한 때의 코드가 보관되어 있지 않습니다. 지금 작업 중인 파일로 대신 보여 주지는 않습니다.", "The code of that scan was not kept. The current working files are not shown in its place.");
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
            const pane = card.closest?.('.drawer-body, [data-float-inspector="panel"], .wb-col-inspector');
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
          text: csEntT("스캔한 때의 코드를 불러오는 중입니다.", "Loading the code at the time of the scan."),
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
            domEl("strong", { text: csEntT("스캔한 때의 코드를 보여 줄 수 없습니다", "The code at the time of the scan cannot be shown") }),
            domEl("p", { className: "insp-summary", text: csSourceProblem(String(error.message || "source_unavailable")) }),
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


    /* What one finding means for the reader. */
    const csKind = (it) => (it.kind ||= csCategoryInfo(it.ruleId, it.weaknessClass, it.producers || it.tool).kind);
    const csIsImage = (it) => /^sha256:/.test(it.commitSha || "") || /^image\//.test(it.filePath || "");
    /** Files of published libraries often carry sample keys. */
    const csInLibrary = (it) => /(?:^|\/)(?:site-packages|dist-packages|node_modules|vendor|usr\/(?:lib|lib64|share))\//.test(`/${it.filePath || ""}`);
    const csSettled = (it) => ["verified_fixed", "false_positive", "accepted_risk"].includes(it.triageState);
    const csExposure = (it) => ({
      deployed_internet_exposed: "exposed", deployed_internet_waf_mitigated: "waf", deployed_internal_only: "internal", not_deployed: "none",
    }[it.reachability?.exposure_label] || "unknown");
    const csDeployed = (it) => ["exposed", "waf", "internal"].includes(csExposure(it));
    const csIsHigh = (it) => it.sev === "critical" || it.sev === "high";
    /** A machine or a web app whose installed programs were read. It is no image, although it is checked like one. */
    const csMachine = (it) => {
      const id = /^resource:\/\/([^#]+)/.exec(it.imageTarget || "")?.[1];
      if (!id) return null;
      const vm = /\/virtualmachines\//i.test(id), app = /\/sites\//i.test(id);
      return { name: id.split("/").pop(), group: /\/resource-group\/([^/]+)/i.exec(id)?.[1] || "", vm,
        type: vm ? opsTx("가상 머신", "Virtual machine") : app ? opsTx("웹앱", "Web app") : opsTx("실행 중인 서비스", "Running service"),
        icon: vm ? "/azure-icons/virtual-machine.svg" : app ? "/azure-icons/app-services.svg" : "" };
    };
    const csImageName = (it) => csMachine(it)?.name || String(it.imageTarget || "").replace(/^[a-z]+:\/\//, "");
    /** Something attackers use, a serious problem in code that runs, or a secret in own code. */
    const csFirst = (it) => !csSettled(it) && (Boolean(it.knownExploited)
      || (csDeployed(it) && csIsHigh(it) && !it.unmaintained)
      || (csKind(it) === "secret" && !csInLibrary(it)));
    const CS_FOCUS = {
      first: csFirst,
      high: (it) => csIsHigh(it) && !csSettled(it),
      secret: (it) => csKind(it) === "secret" && !csSettled(it),
      fixable: (it) => Boolean(it.fixedVersion) && !csSettled(it),
    };
    const csSevRank = (it) => ({ critical: 0, high: 1, medium: 2, undetermined: 3, clear: 4 }[it.sev] ?? 5);
    const csUrgency = (it) => (csSettled(it) ? 9 : it.knownExploited ? 0 : csFirst(it) ? 1 : 2);
    const csOrder = (a, b) => csUrgency(a) - csUrgency(b) || csSevRank(a) - csSevRank(b) || Number(!a.fixedVersion) - Number(!b.fixedVersion) || Number(csDeployed(b)) - Number(csDeployed(a));

    function csWeakness(it) {
      const kind = csKind(it);
      if (it.weaknessClass === "supply_chain_integrity") return opsTx("이미지 서명 없음", "Image without a signature");
      if (kind === "dependency") return it.unmaintained ? opsTx("관리 중단된 패키지", "Unmaintained package") : opsTx("취약한 패키지", "Vulnerable package");
      if (kind === "secret") return opsTx("비밀 값 의심", "Possible secret");
      if (kind === "config") return opsTx("권장값과 다른 설정", "Setting that differs from the recommendation");
      return window.fdaiCodeSecurityUI.localizeWeakness(it.weaknessClass, it.ruleId);
    }

    /** The name of an image without its registry and with a short digest. The drawer has the full address. */
    const csShortImage = (name) => String(name || "").replace(/^[^/\s]+\.[^/\s]+\//, "").replace(/@sha256:([0-9a-f]{8})[0-9a-f]*$/i, " ($1)");
    const csPlace = (it) => {
      if (csIsImage(it)) return csShortImage(csImageName(it)) || it.repo;
      const file = normalizeCodeSecDisplayPath(it.filePath);
      return file ? `${file}${it.startLine ? `:${it.startLine}` : ""}` : normalizeCodeSecDisplayPath(it.path || "");
    };
    const csRepoName = (it) => csMachine(it)?.type || (csIsImage(it) ? opsTx("컨테이너 이미지", "Container image") : it.repo);
    const csAdvisory = (it) => it.advisoryIds?.[0] || (/^(?:CVE|GHSA|RUSTSEC|GO|PYSEC|MAL|OSV)-/i.test(String(it.ruleId || "").trim()) ? String(it.ruleId).trim() : "");

    function csTitle(it) {
      const pkg = it.packageName ? `${it.packageName}${it.installedVersion ? ` ${it.installedVersion}` : ""}` : "";
      if (csKind(it) === "dependency") {
        if (it.unmaintained && pkg) return opsTx(`${pkg}: 관리 중단된 패키지`, `${pkg}: unmaintained package`);
        if (pkg) return opsTx(`${pkg} 취약점`, `Vulnerability in ${pkg}`);
      }
      const base = String(it.filePath || it.path || "").split("/").pop();
      return csAdvisory(it) || `${csWeakness(it)}${base && it.weaknessClass !== "supply_chain_integrity" ? ` · ${base}` : ""}`;
    }

    /** How to settle it, in a few words for the list. */
    function csFix(it) {
      const kind = csKind(it);
      if (csSettled(it)) return csEntTriageLabel(it.triageState);
      if (it.fixedVersion) return opsTx(`${it.fixedVersion} 이상으로 올리기`, `Upgrade to ${it.fixedVersion} or later`);
      if (kind === "dependency") {
        if (it.unmaintained) return opsTx("대신 쓸 패키지 찾기", "Find a replacement");
        if (csMachine(it)) return csMachine(it).vm ? opsTx("운영체제 업데이트 확인", "Check for an update of the system") : opsTx("고친 버전으로 다시 배포", "Deploy a fixed version");
        return csIsImage(it) ? opsTx("베이스 이미지 새로 받기", "Take a newer base image") : opsTx("공지에서 고친 버전 확인", "Check the advisory");
      }
      if (kind === "secret") return csInLibrary(it) ? opsTx("예시 값인지 확인", "Check whether it is a sample") : opsTx("키 폐기 후 새로 발급", "Revoke and issue again");
      if (kind === "config") return opsTx("설정 고치기", "Change the setting");
      return it.weaknessClass === "supply_chain_integrity" ? opsTx("서명된 이미지 쓰기", "Use a signed image") : opsTx("코드 검토 후 고치기", "Review and fix the code");
    }

    const csIcon = (it) => (csMachine(it)?.icon ? csMachine(it).icon : csIsImage(it) || /dockerfile/i.test(it.lang || "") ? "/azure-icons/container-registry.svg"
      : csKind(it) === "secret" ? "/azure-icons/key-vault.svg"
      : /kubernetes/i.test(it.lang || "") ? "/azure-icons/kubernetes-services.svg"
      : iconForResourceType(it.weaknessClass || "vulnerable_dependency", it.filePath || it.path || ""));

    /** Findings that one change in one place can settle. */
    const csGroupKey = (it) => (it.unmaintained ? `one|${it.id}` : [it.repo, it.imageTarget, it.filePath || it.path, it.weaknessClass, csSettled(it)].join("|"));
    function csGroups(rows) {
      const groups = new Map();
      rows.forEach((it) => {
        const key = csGroupKey(it);
        if (!groups.has(key)) groups.set(key, { key, items: [] });
        groups.get(key).items.push(it);
      });
      const all = Array.from(groups.values());
      return csSort ? all : all.sort((a, b) => csOrder(a.items[0], b.items[0]) || b.items.length - a.items.length);
    }
    function csGroupTitle(group) {
      const it = group.items[0];
      if (group.items.length === 1) return csTitle(it);
      if (csIsImage(it) && it.packageName) return opsTx(`${it.packageName} 패키지의 취약점`, `Vulnerabilities in ${it.packageName}`);
      return `${csWeakness(it)} · ${String(it.filePath || it.path || "").split("/").pop()}`;
    }

    /** Counts by severity in one short line, the worst first. */
    function csSevLine(items, max = 2) {
      return ["critical", "high", "medium", "clear", "undetermined"]
        .map((key) => [key, items.filter((x) => x.sev === key).length])
        .filter(([, n]) => n)
        .slice(0, max)
        .map(([key, n]) => `${opsTx(...CS_SEV_TEXT[key])} ${n.toLocaleString()}`)
        .join(" · ");
    }

    function csMatching(skip = {}) {
      const q = csQuery.trim().toLowerCase();
      return CS_ISSUES.filter((it) => (skip.sev || csSev === "all" || it.sev === csSev)
        && (csLang === "all" || it.lang === csLang)
        && (csRepo === "all" || it.repo === csRepo)
        && (csExp === "all" || csExposure(it) === csExp)
        && (!csFocus || CS_FOCUS[csFocus](it))
        && (!q || `${it.id} ${it.humanTitle || ""} ${csTitle(it)} ${it.repo} ${csImageName(it)} ${it.filePath || ""} ${it.path} ${it.packageName || ""} ${(it.producers || []).map(csToolName).join(" ")} ${it.ruleId} ${(it.advisoryIds || []).join(" ")}`.toLowerCase().includes(q))
        && matchesOpsQuery("code-security", it));
    }

    function csSorted(rows) {
      if (!csSort) return rows.sort(csOrder);
      const read = {
        title: csTitle, sev: csSevRank, fix: csFix, exp: csExposure, time: (it) => Date.parse(it.observedAt) || 0,
      }[csSort.key] || csSevRank;
      const sign = csSort.dir === "desc" ? -1 : 1;
      return rows.sort((a, b) => {
        const [x, y] = [read(a), read(b)];
        return sign * (typeof x === "number" ? x - y : String(x).localeCompare(String(y)));
      });
    }

    /* ---- The panel of one finding ---- */
    function csReading(it) {
      if (it.weaknessClass === "supply_chain_integrity") {
        return {
          summary: [["이 컨테이너 이미지에서 만든 곳을 증명하는 서명을 찾지 못했습니다.", "No signature that proves who built this container image was found."],
            ["이미지가 바뀌었다는 뜻은 아니며, 바뀌지 않았다고 확인할 방법이 없다는 뜻입니다.", "It does not mean that the image was changed, only that this cannot be ruled out."]],
          steps: [["서명된 이미지를 쓰거나, 직접 만드는 이미지라면 배포 전에 서명을 붙이세요.", "Use a signed image, or sign the images you build before you deploy them."]],
        };
      }
      const weak = window.fdaiCodeSecurityUI.localizeWeakness(it.weaknessClass, it.ruleId);
      const base = opsReadCodeFinding({
        kind: csKind(it), repo: csIsImage(it) ? "" : it.repo, place: csPlace(it), pkg: it.packageName, version: it.installedVersion, fixed: it.fixedVersion,
        cvss: it.cvssScore, exploited: Boolean(it.knownExploited), unmaintained: it.unmaintained, weakness: [weak, opsEnOf(weak)], here: true,
      });
      if (!csIsImage(it) || csKind(it) !== "dependency") return base;
      const machine = csMachine(it);
      if (machine) {
        const upgrade = it.fixedVersion ? [`${it.packageName} 버전을 ${it.fixedVersion} 이상으로 올리세요.`, `Move ${it.packageName} to ${it.fixedVersion} or later.`] : ["고친 버전이 나왔는지 공지에서 확인하세요.", "Check the advisory for a fixed version."];
        return { summary: base.summary, steps: [upgrade, machine.vm
          ? ["프로그램 안에 함께 들어 있는 패키지라면 그 프로그램을 새 버전으로 다시 배포하세요.", "If the package is part of a program, deploy a new version of that program."]
          : ["웹앱을 새 버전으로 다시 배포하세요.", "Deploy the web app again with the new version."]] };
      }
      return {
        summary: base.summary,
        steps: [
          it.fixedVersion
            ? [`이미지를 만들 때 ${it.packageName} 버전을 ${it.fixedVersion} 이상으로 설치하세요.`, `Install ${it.packageName} ${it.fixedVersion} or later when the image is built.`]
            : ["베이스 이미지를 새 버전으로 바꿔 이미지를 다시 만드세요.", "Move to a newer base image and build the image again."],
          ["새 이미지를 '저장소 · 스캔' 탭에서 다시 점검해 항목이 사라졌는지 확인하세요.", "Check the new image in the Repositories tab and see whether the finding is gone."],
        ],
      };
    }

    function csDeploySentence(it, places) {
      const exp = csExposure(it);
      if (exp === "unknown") return opsTx("어디에 배포되어 있는지는 확인하지 못했습니다.", "Where it is deployed could not be checked.");
      if (exp === "none") return opsTx("이 코드를 쓰는 배포된 리소스는 찾지 못했습니다.", "No deployed resource that uses this code was found.");
      const n = places.length.toLocaleString();
      if (exp === "exposed") return opsTx(`이 저장소와 이어진 배포 리소스가 ${n}개 있고, 그중 인터넷에서 닿는 것이 있습니다.`, `${n} deployed resources belong to this repository, and some can be reached from the internet.`);
      if (exp === "waf") return opsTx(`배포된 리소스 ${n}개가 인터넷에 있지만 WAF가 앞에서 걸러 줍니다.`, `${n} deployed resources are on the internet, with a WAF in front.`);
      return opsTx(`내부망에 배포된 리소스 ${n}개가 이어져 있습니다.`, `${n} deployed resources on the internal network use it.`);
    }

    function csUseText(it) {
      if (csMachine(it)) return it.codeReachability === "reachable" ? opsTx("실행 중인 프로그램이 사용", "Used by a running program") : opsTx("쓰이는지 확인하지 못함", "Not known if it is used");
      if (csIsImage(it) && csKind(it) === "dependency") {
        if (it.codeReachability === "reachable") return opsTx("이미지를 실행할 때 사용", "Used when the image runs");
        return it.codeReachability ? opsTx("설치만 되어 있고 실행할 때 쓰는 곳은 찾지 못함", "Installed, but no use was found when the image runs") : "";
      }
      const use = OPS_PACKAGE_USE_TEXT[it.codeReachability];
      return use ? opsPair(use) : "";
    }

    const csSmall = (text, surface, run, accent) => domEl("button", {
      type: "button", className: `cs-btn${accent ? " cs-btn-accent" : ""}`, text, attrs: { "data-no-float-open": "true", "data-action-surface": surface }, on: { click: (ev) => run(ev.currentTarget) },
    });

    function csAskContext(it) {
      const adv = csAdvisory(it) || it.id;
      return {
        source_domain: "operations", source_panel: "code-security", entity_kind: "code_finding", entity_id: String(it.id),
        display_title: csTitle(it).includes(adv) ? csTitle(it) : `${adv} · ${csTitle(it)}`, raw_reason: String(adv || it.ruleId || it.weaknessClass || ""),
      };
    }
    const csAsk = (it) => opsTx(
      `${csRepoName(it)}의 ${csPlace(it)}에서 찾은 ${csTitle(it)} (${opsTx(...CS_SEV_TEXT[it.sev])}, ${csAdvisory(it) || it.id})의 실제 영향 범위와 안전한 패치 방법을 알려줘.`,
      `What is the real impact of ${csTitle(it)} (${csAdvisory(it) || it.id}) at ${csPlace(it)}, and how can it be fixed safely?`
    );

    /** Card with the code, the suggested change and the checks, or null when there is no file to show. */
    function csSourceSection(it) {
      if (csMachine(it)) {
        return { section: { title: opsTx("문제 코드", "Code"), text: opsTx("서비스에 설치된 파일이라 보여 줄 소스 코드가 없습니다.", "It is a file installed in the service, so there is no source code to show.") } };
      }
      if (csIsImage(it)) {
        return { section: { title: opsTx("문제 코드", "Code"), text: opsTx("컨테이너 이미지 안에 설치된 파일이라 보여 줄 소스 코드가 없습니다.", "It is a file inside a container image, so there is no source code to show.") } };
      }
      const links = csAdvisoryLinks(it.advisoryIds);
      const steps = Array.isArray(it.flowSteps) ? it.flowSteps : [];
      const copied = (text, btn, ko, en) => navigator.clipboard?.writeText(text).then(
        () => { flashBtnFeedback(btn, csEntT("복사됨 ✓", "Copied ✓"), 1800); showToast(csEntT(ko, en)); },
        () => showToast(text)
      );
      const source = buildCodeSecuritySourceCard({ ...it, sevLabel: opsTx(...CS_SEV_TEXT[it.sev]) }, {
        advisoryLinks: links,
        renderCommandBlock: (cmd, lang, title) => createOpsCodeBlock(cmd, lang, title),
        onCopyDiff: (text, btn) => copied(text, btn, "권장 수정안 Diff를 복사했습니다.", "Copied suggested diff."),
        onCopyCommand: (text, btn) => copied(text, btn, "로컬 확인 명령을 복사했습니다.", "Copied local command."),
        onAskAi: () => openChatWithPrompt(csAsk(it), csAskContext(it)),
        getExtraNodes: (loadStepSource) => [
          steps.length > 1 && typeof window.fdaiCodeSecurityUI.flowTimeline === "function"
            ? window.fdaiCodeSecurityUI.flowTimeline(steps, {
              findingKind: csKind(it), primaryFile: normalizeCodeSecDisplayPath(it.filePath), primaryLine: it.startLine, interactive: true,
              language: it.lang, normalizePath: normalizeCodeSecDisplayPath, loadStepSource,
            })
            : null,
        ].filter(Boolean),
      });
      return { section: { title: opsTx("문제 코드", "Code"), node: source.card }, load: source.load };
    }

    /** What was decided when all images with the same package still shared one finding. */
    function csEarlierDecision(it) {
      const old = it.earlierDecision;
      if (!old) return null;
      const why = old.expired ? opsTx("기한이 지나 다시 열었습니다.", "It has expired, so the finding is open again.")
        : old.continues ? opsTx("이 이미지에 대한 판정이라 그대로 적용됩니다.", "It was about this image, so it still applies.")
        : old.about_this_image ? opsTx("승인을 받지 못한 요청이라 적용되지 않습니다. 필요하면 다시 요청하세요.", "The request was never approved, so it does not apply. Ask again if you still need it.")
        : opsTx("이 이미지에 대한 판정인지 확실하지 않아 다시 열었습니다.", "It is not certain that it was about this image, so the finding is open again.");
      const rows = [
        [opsTx("판정", "Decision"), old.expired || old.decision === "accepted_risk" ? opsTx("위험 수용", "Risk accepted") : csEntTriageLabel(old.decision)],
        [opsTx("이유", "Reason"), old.rationale],
        [opsTx("판정한 사람", "Decided by"), [csWho(old), csWho(old, "approver_oid")].filter(Boolean).join(", ")],
        [opsTx("판정 시각", "Decided at"), old.created_at ? formatEventClockWithDate(old.created_at) : ""],
      ].filter(([, value]) => value);
      return { title: opsTx("예전 판정", "Earlier decision"), text: why, facts: rows };
    }

    function csIssueView(it) {
      const reach = it.reachability || {};
      const places = (Array.isArray(reach.matched_workloads) ? reach.matched_workloads : []).filter((w) => String(w || "").trim()).map((w) => window.fdaiCodeSecurityUI.parseWorkloadEntry(w));
      const startOnly = new Set((it.runningOn || []).filter((r) => r.start_only).map((r) => `${r.name} (${r.type})`));
      const guards = (Array.isArray(reach.unless_guards) ? reach.unless_guards : []).filter((g) => g && !/not_deployed/.test(g));
      const reading = csReading(it);
      const kind = csKind(it);
      const image = csIsImage(it);
      const source = csSourceSection(it);
      const facts = (it.decidingFacts || []).filter(Boolean);
      const mates = CS_ISSUES.filter((x) => x !== it && csGroupKey(x) === csGroupKey(it));
      const due = it.slaDueDays ?? it.dueDays;
      const evidence = {
        id: it.id, title: csTitle(it), severity: it.sev, priority: it.enterprisePriority || it.prio, rule_id: it.ruleId || it.weaknessClass || null,
        advisory_ids: it.advisoryIds || [], cwe_ids: it.cweIds || [], file_path: csPlace(it), commit_sha: it.commitSha || null, repo: it.repo || null, time: it.observedAt || it.time || null,
      };
      return {
        load: source.load,
        view: {
          id: it.id,
          title: csTitle(it),
          badge: { text: opsTx(...CS_SEV_TEXT[it.sev]), tone: { critical: "critical", high: "sre" }[it.sev] || "neutral" },
          meta: [csAdvisory(it), it.observedAt ? opsTx(`확인 ${formatEventClockWithDate(it.observedAt)}`, `Checked ${formatEventClockWithDate(it.observedAt)}`) : ""].filter(Boolean).join(" · "),
          summary: [
            ...reading.summary.map(opsPair),
            kind === "secret" && csInLibrary(it) ? opsTx("공개 라이브러리에 들어 있는 파일이라 문서용 예시 값일 가능성이 큽니다. 실제 키인지 먼저 확인하세요.", "The file belongs to a public library, so this is probably a sample value. Check first whether it is a real key.") : "",
            image ? "" : csDeploySentence(it, places),
          ].filter(Boolean),
          targets: [{ name: csPlace(it), icon: csIcon(it), type: csRepoName(it), sub: csMachine(it) ? csMachine(it).group : image ? it.packageName : it.lang }],
          facts: [
            [opsTx("심각도", "Severity"), `${opsTx(...CS_SEV_TEXT[it.sev])}${typeof it.cvssScore === "number" ? ` · CVSS ${it.cvssScore.toFixed(1)}` : ""}`],
            kind === "dependency" ? [opsTx("지금 버전", "Current version"), it.installedVersion, opsTx("스캔 결과에 버전이 없습니다", "The scan result has no version")] : null,
            kind === "dependency" && !it.unmaintained ? [opsTx("고친 버전", "Fixed version"), it.fixedVersion, opsTx("취약점 목록에 고친 버전이 아직 없습니다", "The vulnerability list has no fixed version yet")] : null,
            csUseText(it) ? [opsTx("패키지 사용", "Package use"), csUseText(it)] : null,
            [opsTx("처리 상태", "Status"), csEntTriageLabel(it.triageState)],
            due != null ? [opsTx("권장 조치 기한", "Fix within"), opsTx(`${due}일`, `${due} days`)] : null,
          ].filter(Boolean).slice(0, 6),
          next: {
            text: "",
            steps: csSettled(it) ? [] : reading.steps.map(opsPair),
            links: [
              ...csAdvisoryLinks(it.advisoryIds).map((l) => ({ label: l.label.replace(/\s*↗$/, ""), href: l.href })),
              window.fdaiIsPanelDisabled?.("vulnerability-risk") ? null : { label: opsTx("취약점 · 노출 위험에서 보기", "See it in vulnerability risk"), href: buildPanelItemUrl("vulnerability-risk", csAdvisory(it) || it.id) },
            ].filter(Boolean),
          },
          sections: [
            facts.length ? { title: opsTx("심각도를 정하려면 확인할 것", "Check these to rate the severity"), text: facts.map(translateDecidingFact).join(", ") } : null,
            source.section,
            places.length ? {
              title: opsTx("배포된 곳", "Where it is deployed"),
              count: opsTx(`${places.length.toLocaleString()}개`, places.length.toLocaleString()),
              list: places.map((w) => ({ name: w.name, sub: [w.kindLabel, startOnly.has(w.raw) ? opsTx("시작할 때만 실행", "Runs only at the start") : ""].filter(Boolean).join(" · "), icon: iconForResourceType(w.rawKind || "", w.name || ""), href: window.fdaiIsPanelDisabled?.("ontology") ? "" : buildPanelItemUrl("ontology", w.name) })),
            } : null,
            guards.length ? { title: opsTx("위험을 낮추는 조건", "What lowers the risk"), text: guards.map(csEntGuardLabel).join(", ") } : null,
            csEarlierDecision(it),
            { title: opsTx("판정 기록", "Record a decision"), node: csTriageNode(it) },
            it.fixGroupId ? {
              title: opsTx("수정 묶음", "Fix bundle"),
              text: opsTx("저장소를 바꾸지 않고, 고칠 내용을 하나로 묶어 검토용으로 기록합니다.", "Bundles the proposed fix for review. It does not change the repository."),
              node: opsToolRow(csSmall(opsTx("이 이슈로 수정 묶음 만들기", "Make a bundle for this finding"), "none", (btn) => requestRemediationPackAction(it.fixGroupId, it.repo, [it.id], "shadow_draft", null, btn))),
            } : null,
            mates.length ? {
              title: opsTx("같은 곳에서 함께 고칠 이슈", "Fix together at the same place"),
              count: csCount(mates.length),
              list: mates.sort(csOrder).map(csListRow),
            } : null,
            {
              title: opsTx("남기기", "Keep"),
              node: opsToolRow(
                csSmall(opsTx("근거 JSON 복사", "Copy evidence JSON"), "copy", (btn) => opsCopyJson(evidence, "코드 보안 근거 JSON", btn)),
                csSmall(opsTx("경로 복사", "Copy path"), "copy", (btn) => navigator.clipboard?.writeText(csPlace(it)).then(
                  () => { flashBtnFeedback(btn, "복사됨 ✓", 1800); showToast(`파일 경로를 복사했습니다: ${csPlace(it)}`); },
                  () => showToast(csPlace(it))
                )),
                csSmall(opsTx("체크리스트에 추가", "Add to checklist"), "none", (btn) => opsAddChecklist(`[코드 보안] ${csTitle(it)} (${csPlace(it)})`, { panel: "code-security", entityId: it.id, severity: it.sev }, btn)),
                csSmall(opsTx("같은 심각도만 보기", "Show the same severity"), "none", () => csShowList({ sev: it.sev })),
                it.ruleId ? csSmall(opsTx("같은 규칙만 보기", "Show the same rule"), "none", () => csShowList({ q: String(it.ruleId) })) : null
              ),
            },
          ].filter(Boolean),
          refs: [
            [opsTx("CVE / 규칙 ID", "CVE or rule ID"), it.advisoryIds?.length ? it.advisoryIds.join(", ") : it.ruleId || it.weaknessClass],
            it.cweIds?.length ? [opsTx("약점 분류 (CWE)", "Weakness (CWE)"), it.cweIds.join(", ")] : null,
            [opsTx("찾은 도구", "Found by"), (it.producers || []).map(csToolName).join(", ")],
            it.commitSha ? [image ? opsTx("이미지 지문", "Image digest") : opsTx("스캔한 커밋", "Scanned commit"), it.commitSha] : null,
            it.riskScore100 != null ? [opsTx("위험 점수", "Risk score"), `${it.riskScore100}/100 · ${it.enterprisePriority || it.prio}`] : null,
            [opsTx("이슈 ID", "Finding ID"), it.id],
          ].filter(Boolean),
          context: { ...csAskContext(it), observed_at: it.observedAt || "" },
          ask: csAsk(it),
        },
      };
    }

    const csListRow = (it) => ({
      name: csKind(it) === "dependency" && csAdvisory(it) ? csAdvisory(it) : csTitle(it),
      sub: [csPlace(it), it.fixedVersion ? csFix(it) : ""].filter(Boolean).join(" · "),
      badge: { text: opsTx(...CS_SEV_TEXT[it.sev]), tone: { critical: "critical", high: "sre" }[it.sev] || "neutral" },
      onOpen: () => openCodeIssue(it, true),
    });

    function openCodeIssue(it, trigger) {
      selectedCsId = it.id;
      clearDeepLinkNotFound("code-security");
      const { view, load } = csIssueView(it);
      const opened = window.FdaiParts.drawer.open(view, trigger);
      const kept = csSourceSelection.get(it.id);
      if (load && (!it.codeContext?.lines?.length || kept?.revision === it.commitSha)) {
        queueMicrotask(() => load(kept?.revision === it.commitSha ? kept.step : null, kept?.revision === it.commitSha ? kept.line : null));
      }
      return opened;
    }

    /** The panel of this finding holds words that were not sent yet, so it must not be drawn again. */
    const csWriting = () => Boolean(document.querySelector("#csTriageReason")?.value.trim() || document.querySelector("#fdaiPartsDrawer .adv-inline-confirm"));

    /** Draws the open panel of a finding again with what the server says now. */
    function csRedraw(id) {
      const it = CS_ISSUES.find((x) => x.id === id);
      if (it && selectedCsId === id && window.FdaiParts?.drawer.isOpen()) openCodeIssue(it, null);
    }

    /** Panel of several findings in one place that one change can settle. */
    function openCodeGroup(group, trigger) {
      if (group.items.length === 1) return openCodeIssue(group.items[0], trigger);
      const all = CS_ISSUES.filter((x) => csGroupKey(x) === group.key).sort(csOrder);
      const it = all[0] || group.items[0];
      const n = all.length;
      const whole = { key: group.key, items: all };
      const fixes = Array.from(new Set(all.filter((x) => x.fixedVersion).map((x) => `${x.packageName} ${x.fixedVersion}`)));
      const fixId = it.fixGroupId;
      const ids = CS_ISSUES.filter((x) => fixId && x.fixGroupId === fixId).map((x) => x.id);
      selectedCsId = it.id;
      return window.FdaiParts.drawer.open({
        title: csGroupTitle(whole),
        badge: { text: csCount(n), tone: all.some((x) => x.sev === "critical") ? "critical" : all.some(csIsHigh) ? "sre" : "neutral" },
        summary: [
          opsTx(`같은 곳에서 찾은 이슈 ${n.toLocaleString()}건입니다. 한 번 고치면 여러 건이 함께 없어질 수 있습니다.`, `${n.toLocaleString()} findings are at the same place. One change may settle several of them.`),
          csKind(it) === "secret" && csInLibrary(it) ? opsTx("공개 라이브러리에 들어 있는 파일이라 예시 값일 가능성이 큽니다.", "The files belong to a public library, so these are probably sample values.") : "",
        ].filter(Boolean),
        targets: [{ name: csIsImage(it) ? csPlace(it) : normalizeCodeSecDisplayPath(it.filePath || it.path), icon: csIcon(it), type: csRepoName(it), sub: csMachine(it) ? csMachine(it).group : csIsImage(it) ? it.packageName : it.lang }],
        facts: [
          [opsTx("심각도별", "By severity"), csSevLine(all, 5)],
          csKind(it) === "dependency" ? [opsTx("고친 버전", "Fixed version"), fixes.slice(0, 3).join(", "), opsTx("취약점 목록에 고친 버전이 아직 없습니다", "The vulnerability list has no fixed version yet")] : null,
          [opsTx("배포", "Deployment"), opsTx(...CS_EXP_TEXT[csExposure(it)])],
          [opsTx("최근 확인", "Last checked"), it.time],
        ].filter(Boolean),
        next: { text: "", steps: csReading(it).steps.map(opsPair) },
        sections: [
          { title: opsTx("찾은 이슈", "Findings"), count: csCount(n), list: all.map(csListRow) },
          fixId ? {
            title: opsTx("수정 묶음", "Fix bundle"),
            text: opsTx("저장소를 바꾸지 않고, 고칠 내용을 하나로 묶어 검토용으로 기록합니다.", "Bundles the proposed fixes for review. It does not change the repository."),
            node: opsToolRow(
              csSmall(opsTx("수정 묶음 만들기", "Make a fix bundle"), "none", (btn) => requestRemediationPackAction(fixId, it.repo, ids, "shadow_draft", null, btn)),
              csSmall(opsTx("외부 전송 허용 여부 확인", "Check whether export is allowed"), "none", (btn) => requestRemediationPackAction(fixId, it.repo, ids, "export", "github-copilot", btn))
            ),
          } : null,
          opsDrawerTools({ title: csGroupTitle(whole), count: n, items: all.map((x) => ({ id: x.id, title: csTitle(x), severity: x.sev, place: csPlace(x) })) }, "코드 보안 근거 JSON", `[코드 보안] ${csGroupTitle(whole)} (${n}건)`, { panel: "code-security", entityId: it.id, severity: it.sev }),
        ].filter(Boolean),
        refs: [[opsTx("수정 묶음 번호", "Bundle number"), fixId], [opsTx("규칙", "Rule"), it.weaknessClass]],
        context: { ...csAskContext(it), display_title: csGroupTitle(whole) },
        ask: opsTx(`${csRepoName(it)}의 '${csGroupTitle(whole)}' ${n}건을 한 번에 고치는 방법을 알려 줘.`, `How can the ${n} findings of "${csGroupTitle(whole)}" be fixed in one go?`),
      }, trigger);
    }

    /* ---- The list ---- */
    /** Leaves the panel and shows the list with one filter. */
    function csShowList({ sev = "all", focus = "", q = "" }) {
      window.FdaiParts.drawer.closeThen(() => {
        switchCsEntTab("issues");
        csSetFilters({ sev, focus, q });
        document.getElementById("csListCard")?.scrollIntoView({ block: "start", behavior: isOpsReducedMotion() ? "auto" : "smooth" });
        window.fdaiAnnounce?.(document.getElementById("csResultSummary")?.textContent || "");
      });
    }

    /** Sets every filter of the list at once; a filter that is left out goes back to "all". */
    function csSetFilters({ sev = "all", lang = "all", repo = "all", exp = "all", focus = "", q = "" } = {}) {
      csSev = CS_SEV_TEXT[sev] ? sev : "all";
      csLang = lang;
      csRepo = repo;
      csExp = CS_EXP_TEXT[exp] ? exp : "all";
      csFocus = CS_FOCUS[focus] ? focus : "";
      csQuery = q;
      csPage = 1;
      const search = document.getElementById("csSearchInput");
      if (search) search.value = q;
      const clear = document.getElementById("csSearchClear");
      if (clear) clear.hidden = !q;
      opsWriteUrl({ sev: csSev === "all" ? null : csSev, lang: csLang === "all" ? null : csLang });
      renderCodeSecurity();
    }

    function renderCsFigures() {
      const host = document.getElementById("csFigures");
      if (!host) return;
      const ready = csIsRead();
      const open = CS_ISSUES.filter((it) => !csSettled(it));
      const pick = (key) => open.filter(CS_FOCUS[key]);
      const [first, high, secret, fixable] = ["first", "high", "secret", "fixable"].map(pick);
      const none = opsTx("찾은 것 없음", "None found");
      const running = high.filter(csDeployed).length;
      const own = secret.filter((it) => !csInLibrary(it)).length;
      const figure = (label, value, note, onOpen, alert) => ({
        label, value: !ready && !csUnreadReason ? "…" : ready && csScanned() ? value : undefined, note: ready && csScanned() ? note : "", alert: ready && alert, onOpen: ready && value ? onOpen : undefined,
      });
      host.replaceChildren(...window.FdaiParts.figures([
        figure(opsTx(...CS_FOCUS_TEXT.first), first.length, first.length ? opsTx("공격에 쓰이거나, 배포된 심각한 이슈, 비밀 값", "Used in attacks, serious and deployed, or a secret") : opsTx("급한 이슈는 없습니다", "Nothing urgent"), () => csShowList({ focus: "first" }), first.length > 0),
        figure(opsTx(...CS_FOCUS_TEXT.high), high.length, !high.length ? none : running ? opsTx(`배포된 것 ${running.toLocaleString()}건`, `${running.toLocaleString()} deployed`) : opsTx("배포된 곳은 찾지 못함", "No deployment found"), () => csShowList({ focus: "high" }), false),
        figure(opsTx(...CS_FOCUS_TEXT.secret), secret.length, !secret.length ? none : own ? opsTx(`내 코드에서 ${own.toLocaleString()}건`, `${own.toLocaleString()} in own code`) : opsTx("모두 공개 라이브러리 파일 안", "All inside public library files"), () => csShowList({ focus: "secret" }), false),
        figure(opsTx(...CS_FOCUS_TEXT.fixable), fixable.length, fixable.length ? opsTx("버전만 올리면 됩니다", "An upgrade settles them") : none, () => csShowList({ focus: "fixable" }), false),
        figure(opsTx("고칠 곳", "Places to fix"), csGroups(open.slice()).length, opsTx(`이슈 ${open.length.toLocaleString()}건을 묶은 수`, `${open.length.toLocaleString()} findings, grouped`), () => csShowList({}), false),
      ]).childNodes);
    }

    function csSyncChoices() {
      const ready = csIsRead();
      const pool = csMatching({ sev: true });
      opsPaintChips("data-cs-sev", csSev, CS_SEV_TEXT, ready ? Object.fromEntries(Object.keys(CS_SEV_TEXT).map((k) => [k, k === "all" ? pool.length : pool.filter((x) => x.sev === k).length])) : null);
      const choices = (id, value, first, read) => {
        const select = document.getElementById(id);
        if (!select) return value;
        const counts = new Map();
        CS_ISSUES.forEach((it) => counts.set(read(it), (counts.get(read(it)) || 0) + 1));
        const kept = value === "all" || counts.has(value) ? value : "all";
        setSelectOptions(select, [{ value: "all", label: opsTx(...first) }, ...Array.from(counts).filter(([k]) => k).sort((a, b) => b[1] - a[1]).map(([k, n]) => ({ value: k, label: `${id === "csExpSelect" ? opsTx(...CS_EXP_TEXT[k]) : k} (${n.toLocaleString()})` }))]);
        select.value = kept;
        return kept;
      };
      if (CS_ISSUES.length) {
        csLang = choices("csLangSelect", csLang, ["모든 언어 · 도구", "Any language or tool"], (it) => it.lang);
        csRepo = choices("csRepoSelect", csRepo, ["모든 저장소", "Any repository"], (it) => it.repo);
        csExp = choices("csExpSelect", csExp, CS_EXP_TEXT.all, csExposure);
      }
      const chip = document.getElementById("csFocusChip");
      if (chip) {
        chip.hidden = !csFocus;
        if (csFocus) chip.replaceChildren(opsTx(...CS_FOCUS_TEXT[csFocus]), domEl("span", { text: "×", attrs: { "aria-hidden": "true" } }));
        if (csFocus) chip.setAttribute("aria-label", opsTx(`${CS_FOCUS_TEXT[csFocus][0]} 필터 지우기`, `Remove the filter ${CS_FOCUS_TEXT[csFocus][1]}`));
      }
      document.getElementById("csGroupBtn")?.setAttribute("aria-pressed", String(csGrouped));
      const reset = document.getElementById("csResetFiltersBtn");
      if (reset) reset.hidden = csSev === "all" && csLang === "all" && csRepo === "all" && csExp === "all" && !csFocus && !csQuery.trim();
    }

    function csRow(group) {
      const it = group.items[0];
      const n = group.items.length;
      const label = (ko, en, extra) => ({ attrs: { "data-label": opsTx(ko, en) }, ...extra });
      const adv = csAdvisory(it);
      const sub = n > 1
        ? [csRepoName(it), csIsImage(it) ? csPlace(it) : normalizeCodeSecDisplayPath(it.filePath || it.path), csCount(n)]
        : [csTitle(it).includes(adv) ? "" : adv, csRepoName(it), csPlace(it)];
      const tags = [
        group.items.some((x) => x.knownExploited) ? window.FdaiParts.badge(opsTx("실제 공격에 쓰임", "Used in attacks"), "critical") : null,
        it.triageState && it.triageState !== "open" ? domEl("span", { className: "fp-badge", text: csEntTriageLabel(it.triageState) }) : null,
      ].filter(Boolean);
      const newest = group.items.reduce((a, b) => (String(b.observedAt) > String(a.observedAt) ? b : a));
      const exp = csExposure(it);
      const worst = group.items.reduce((a, b) => (csSevRank(b) < csSevRank(a) ? b : a));
      const row = domEl("tr", { attrs: { "data-cs-id": it.id, ...(n > 1 ? { "data-cs-group": String(n) } : {}) } },
        domEl("td", { className: "ops-cell-main" },
          domEl("div", { className: "ops-cell-res" }, mkIcon(csIcon(it), "ops-ico-sm"),
            domEl("div", null, domEl("strong", null, opsHighlightNode(csGroupTitle(group), csQuery), ...tags), domEl("small", null, opsHighlightNode(sub.filter(Boolean).join(" · "), csQuery))))),
        domEl("td", label("심각도", "Severity"), mkStatusInline(worst.sev === "critical" ? "sec" : worst.sev === "high" ? "sre" : "neutral",
          n > 1 ? csSevLine(group.items) : `${opsTx(...CS_SEV_TEXT[it.sev])}${typeof it.cvssScore === "number" ? ` ${it.cvssScore.toFixed(1)}` : ""}`, csIsHigh(worst))),
        domEl("td", label("고칠 방법", "How to fix", { text: n > 1 && new Set(group.items.map(csFix)).size > 1 && it.fixedVersion ? opsTx("버전 올리기", "Upgrade") : csFix(it) })),
        domEl("td", label("배포", "Deployment", { text: opsTx(...CS_EXP_TEXT[exp]) })),
        domEl("td", { ...label("확인", "Checked"), className: "ops-cell-time", text: newest.time })
      );
      return window.FdaiParts.drawer.bindRow(row, (node) => openCodeGroup(group.key ? group : { items: [it] }, node));
    }

    function renderCodeSecurity() {
      if (!window.FdaiParts) {
        document.addEventListener("DOMContentLoaded", renderCodeSecurity, { once: true });
        return;
      }
      const tbody = document.getElementById("csTableBody");
      const state = document.getElementById("csState");
      const wrap = document.getElementById("csTableWrap");
      const sum = document.getElementById("csResultSummary");
      const pager = document.getElementById("csTablePager");
      if (!tbody || !state || !wrap) return;
      csSyncChoices();
      renderCsFigures();
      const blank = (node) => {
        wrap.hidden = true;
        tbody.replaceChildren();
        pager?.replaceChildren();
        state.replaceChildren(node);
        if (sum) sum.textContent = "";
        csVisibleRows = [];
      };
      const parts = window.FdaiParts;
      if (csUnreadReason) return blank(opsUnreadState("code-security", opsTx("찾은 이슈를 불러오지 못했습니다", "The findings could not be read")));
      if (!csIsRead()) return blank(parts.loading(6, opsTx("찾은 이슈를 읽는 중", "Reading the findings")));
      const rows = csSorted(csMatching());
      csVisibleRows = rows;
      if (!rows.length) {
        return blank(parts.state("empty", CS_ISSUES.length
          ? { title: opsTx("조건에 맞는 이슈가 없습니다", "Nothing matches") }
          : csScanned()
            ? { title: opsTx("찾은 이슈가 없습니다", "No findings"), text: opsTx("마지막 스캔에서 문제를 찾지 못했습니다.", "The last scan found no problem.") }
            : { title: opsTx("아직 스캔한 기록이 없습니다", "Nothing was scanned yet"), text: opsTx("'저장소 · 스캔' 탭에서 저장소를 등록하고 스캔하면 여기에 결과가 나옵니다.", "Register and scan a repository in the Repositories tab. The results appear here.") }));
      }
      state.replaceChildren();
      wrap.hidden = false;
      const groups = csGrouped ? csGroups(rows) : rows.map((it) => ({ items: [it] }));
      csPage = Math.min(Math.max(1, csPage), Math.ceil(groups.length / CS_PAGE_SIZE));
      const start = (csPage - 1) * CS_PAGE_SIZE;
      if (sum) {
        const found = rows.length === CS_ISSUES.length ? csCount(rows.length) : opsTx(`${CS_ISSUES.length.toLocaleString()}건 중 ${rows.length.toLocaleString()}건`, `${rows.length.toLocaleString()} of ${CS_ISSUES.length.toLocaleString()}`);
        sum.textContent = csGrouped && groups.length < rows.length ? opsTx(`${groups.length.toLocaleString()}곳 · 이슈 ${found}`, `${groups.length.toLocaleString()} places · ${found} findings`) : found;
      }
      tbody.replaceChildren(...groups.slice(start, start + CS_PAGE_SIZE).map(csRow));
      pager?.replaceChildren(...(groups.length > CS_PAGE_SIZE ? [buildTablePager(groups.length, CS_PAGE_SIZE, csPage, (next) => { csPage = next; renderCodeSecurity(); })] : []));
    }

    /** Opens the page of the list that has this finding. */
    function csShowPageOf(id) {
      const rows = csSorted(csMatching());
      const groups = csGrouped ? csGroups(rows) : rows.map((it) => ({ items: [it] }));
      const at = groups.findIndex((g) => g.items.some((x) => x.id === id));
      csPage = at < 0 ? 1 : Math.floor(at / CS_PAGE_SIZE) + 1;
    }

    document.querySelectorAll("[data-cs-sev]").forEach((chip) => chip.addEventListener("click", () => {
      csSev = chip.getAttribute("data-cs-sev") || "all";
      csPage = 1;
      opsWriteUrl({ sev: csSev === "all" ? null : csSev });
      renderCodeSecurity();
      window.fdaiAnnounce?.(document.getElementById("csResultSummary")?.textContent || "");
    }));
    [["csLangSelect", (v) => { csLang = v; opsWriteUrl({ lang: v === "all" ? null : v }); }], ["csRepoSelect", (v) => { csRepo = v; }], ["csExpSelect", (v) => { csExp = v; }]].forEach(([id, set]) => {
      document.getElementById(id)?.addEventListener("change", (ev) => { set(ev.target.value); csPage = 1; renderCodeSecurity(); });
    });
    opsArrowRows(document.getElementById("csTableBody"));
    document.getElementById("csTable")?.addEventListener("fdai:sort", (ev) => {
      ev.preventDefault();
      csSort = ev.detail;
      csPage = 1;
      renderCodeSecurity();
    });
    const csSearch = document.getElementById("csSearchInput");
    const csClear = document.getElementById("csSearchClear");
    const csSearchDebounced = opsDebounce(() => renderCodeSecurity(), 220);
    const csClearSearch = () => { if (csSearch) csSearch.value = ""; csQuery = ""; csPage = 1; if (csClear) csClear.hidden = true; renderCodeSecurity(); };
    csSearch?.addEventListener("input", () => { csQuery = csSearch.value || ""; csPage = 1; if (csClear) csClear.hidden = !csQuery; csSearchDebounced(); });
    csSearch?.addEventListener("keydown", (ev) => { if (ev.key === "Escape") { ev.preventDefault(); csClearSearch(); } });
    csClear?.addEventListener("click", csClearSearch);
    document.getElementById("csFocusChip")?.addEventListener("click", () => { csFocus = ""; csPage = 1; renderCodeSecurity(); });
    document.getElementById("csGroupBtn")?.addEventListener("click", () => { csGrouped = !csGrouped; csPage = 1; renderCodeSecurity(); });
    document.getElementById("csResetFiltersBtn")?.addEventListener("click", () => {
      opsWriteUrl({ severity: null, status: null, scope: null, q: null });
      csSetFilters();
      showToast("코드 보안 필터를 초기화했습니다.");
    });
    document.getElementById("csExportCsvBtn")?.addEventListener("click", (ev) => {
      const head = Array.from(document.querySelectorAll("#csTable thead th")).map((th) => th.textContent.trim());
      opsExportTableCsv(opsCsvTable([...head, opsTx("찾은 도구", "Found by")], csVisibleRows.map((it) => [
        `${csAdvisory(it) ? `${csAdvisory(it)} · ` : ""}${csTitle(it)} · ${csRepoName(it)} · ${csPlace(it)}`, opsTx(...CS_SEV_TEXT[it.sev]), csFix(it), opsTx(...CS_EXP_TEXT[csExposure(it)]), it.time, it.tool,
      ])), "fdai-code-security.csv");
      flashBtnFeedback(ev.currentTarget, "내보냄 ✓", 1800);
      showToast("조건에 맞는 코드 보안 이슈 전체를 CSV로 내보냈습니다.");
    });
    document.getElementById("csExportJsonlBtn")?.addEventListener("click", (ev) => opsExportJsonl(csVisibleRows, "fdai-code-security.jsonl", ev.currentTarget));
    /* deferred via registerPanelRenderer("code-security") (Wave 4 R040) */

