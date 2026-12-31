// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ==================== 10. CODE SECURITY: repositories, packages, rules ==================== */
    let csEntActiveTab = "issues";
    let csEntScanInFlight = false;
    let csEntRefreshInFlight = false;
    let csEntSbomQuery = "";
    let csEntSbomAbortCtrl = null;
    let csEntSbomSeq = 0;
    // Result of the last package search; null shows the packages that came with the page.
    let csPkgFound = null;
    let csPkgSearching = false;
    const csPkg = { status: "all", dep: "all", eco: "all", lic: "all", sort: "risk", page: 1 };
    let csRunPage = 1;
    let csPackPage = 1;
    let csPolicyEdited = false;

    function csEntWriteHeaders() {
      return {
        "Content-Type": "application/json",
        Accept: "application/json",
        "X-FDAI-Operator": "console-operator",
        "X-Requested-With": "XMLHttpRequest",
      };
    }

    function csEntPackModeLabel(mode) {
      const m = {
        shadow_draft: csEntT("검토용으로 만듦", "Made for review"),
        export_blocked: csEntT("외부 전송 막힘", "Export blocked"),
        exported: csEntT("외부로 보냄", "Sent outside"),
        patch_pr_proposed: csEntT("수정 PR 제안함", "Fix proposed as a PR"),
        verified_fixed: csEntT("다시 스캔해 확인함", "Confirmed by a new scan"),
      };
      return m[mode] || mode || "-";
    }

    function csEntT(ko, en) {
      return window.fdaiV1I18n && typeof window.fdaiV1I18n.t === "function"
        ? window.fdaiV1I18n.t(ko, en)
        : ko;
    }

    // "No vulnerability" is only true when there was a recent list to compare with.
    function csListDoubt() {
      const list = CS_ENTERPRISE_STATE?.osv_db_freshness || {};
      if (!list.available) return opsTx("취약점 목록이 없어 알려진 취약점이 있는지 확인하지 못했습니다.", "There is no vulnerability list, so it was not checked for known vulnerabilities.");
      return list.stale ? opsTx("오래된 취약점 목록으로는 찾은 것이 없습니다. 목록을 새로 받은 뒤 다시 검사하세요.", "Nothing was found with an old vulnerability list. Download the list and scan again.") : "";
    }

    // What an image scan did not check. Without it, a low number looks like a safe image. A download that a
    // scan started long ago is no promise any more: the list is here now, or it will not come by itself.
    const csKinds = (names) => names.map((name) => name.replace(/\b[a-z]/g, (letter) => letter.toUpperCase())).join(", ");
    function csEntImageScanGaps(cov, scannedAt) {
      if (!(Number(cov.osv_db?.total_advisories || 0) > 0)) {
        return csEntT(" 취약점 목록이 없어 알려진 취약점은 확인하지 못했습니다.", " There is no vulnerability list, so known vulnerabilities were not checked.");
      }
      const limits = Array.isArray(cov.analyzer_coverage_limits) ? cov.analyzer_coverage_limits : [];
      const codes = limits.map((limit) => String(limit?.descriptor?.id || ""));
      const here = (CS_ENTERPRISE_STATE?.osv_db_freshness?.ecosystems || []).map((name) => String(name).toLowerCase());
      const arrived = (name) => here.includes(String(name).toLowerCase());
      const recent = !scannedAt || Date.now() - Date.parse(scannedAt) < 15 * 60000;
      const coming = (recent && Array.isArray(cov.vulnerability_lists_on_the_way) ? cov.vulnerability_lists_on_the_way : []).filter((name) => !arrived(name));
      const missingPrefix = "image.osv_ecosystem_missing.";
      const missing = codes
        .filter((code) => code.startsWith(missingPrefix))
        .map((code) => code.slice(missingPrefix.length).replaceAll("_", " "))
        .filter((name) => !coming.some((list) => String(list).toLowerCase() === name));
      const gaps = [];
      if (coming.length) {
        const names = coming.join(", ");
        gaps.push(csEntT(
          `${names} 패키지는 아직 확인하지 못했습니다. 취약점 목록을 내려받고 있으니 5분쯤 뒤에 다시 검사하세요.`,
          `The ${names} packages were not checked yet. Their vulnerability list is being downloaded, so scan again in about five minutes.`
        ));
      }
      const ready = missing.filter(arrived);
      if (ready.length) {
        gaps.push(csEntT(`${csKinds(ready)} 목록을 그 뒤에 받았습니다. 다시 검사하면 확인됩니다.`, `The list for ${csKinds(ready)} arrived after this scan. A new scan covers it.`));
      }
      if (missing.length > ready.length) {
        const names = csKinds(missing.filter((name) => !arrived(name)));
        gaps.push(csEntT(
          `취약점 목록이 없어 확인하지 못한 패키지 종류: ${names}.`,
          `Kinds of packages not checked, because there is no vulnerability list: ${names}.`
        ));
      }
      if (codes.includes("image.os_packages_unread")) {
        gaps.push(csEntT("운영체제 패키지 목록을 읽지 못해 그 취약점은 확인하지 못했습니다.", "The packages of the operating system could not be read, so they were not checked."));
      }
      if (codes.includes("image.osv_release_missing")) {
        gaps.push(csEntT("이 운영체제 버전은 취약점 목록에 없어 확인하지 못했습니다.", "The vulnerability list does not have this version of the operating system, so it was not checked."));
      }
      if (codes.includes("image.platforms_left_out")) {
        gaps.push(csEntT("플랫폼이 많아 앞의 8개만 검사했습니다.", "The image has many platforms, and only the first 8 were checked."));
      }
      if (!gaps.length && codes.length) {
        gaps.push(csEntT("이미지의 일부는 검사하지 못했습니다.", "Some parts of the image could not be checked."));
      }
      return gaps.length ? ` ${gaps.join(" ")}` : "";
    }

    function csEntTriageLabel(state) {
      const m = {
        open: csEntT("미조치", "Open"),
        reopen: csEntT("다시 열림", "Reopened"),
        triaged: csEntT("분류 완료", "Triaged"),
        in_progress: csEntT("조치 중", "In progress"),
        fix_claimed: csEntT("고쳤다고 보고 · 재스캔 대기", "Reported as fixed, waiting for a scan"),
        verified_fixed: csEntT("재스캔으로 해결 확인", "Fixed, confirmed by a scan"),
        false_positive: csEntT("오탐", "False positive"),
        accepted_risk: csEntT("위험 수용 중", "Risk accepted"),
        risk_acceptance_requested: csEntT("위험 수용 요청 · 다른 사람의 승인 대기", "Risk acceptance requested, another person must approve"),
      };
      return m[state] || state || csEntT("미조치", "Open");
    }

    function csEntRiskApprovalError(code, message) {
      const m = {
        approver_must_differ_from_actor: csEntT("요청한 사람은 승인할 수 없습니다. 다른 사람이 승인해야 합니다.", "The person who asked cannot approve it. Another person must."),
        signed_in_person_required: csEntT("공유 토큰으로는 승인할 수 없습니다. 본인 계정으로 로그인하세요.", "A shared token cannot approve this. Sign in with your own account."),
        requester_must_be_signed_in_person: csEntT("공유 토큰으로 만든 요청입니다. 로그인한 사람이 다시 요청해야 합니다.", "This request was made with a shared token. A signed-in person must ask again."),
        risk_acceptance_request_expired: csEntT("요청의 만료일이 지났습니다. 다시 요청하세요.", "The requested end date has passed. Ask again."),
        risk_acceptance_request_not_open: csEntT("그사이 판정이 바뀌었습니다. 화면을 새로 고치세요.", "The decision changed in the meantime. Refresh the page."),
      };
      return m[code] || message || csEntT("승인하지 못했습니다.", "The approval failed.");
    }

    async function refreshCodeSecurityLive() {
      if (!isLiveDataMode() || csEntRefreshInFlight) return;
      csEntRefreshInFlight = true;
      try {
        const res = await fetch("/api/v1/operations/security", { headers: { Accept: "application/json" } });
        if (!res.ok) return;
        hydrateOperationsPanel("code-security", await res.json(), { fromPulse: true });
      } catch (_e) {
        window.__fdaiReportDiag?.("operations", _e);
      } finally {
        csEntRefreshInFlight = false;
      }
    }

    const CS_TIER_TEXT = {
      internal: ["내부망", "Internal"], waf_protected: ["WAF 뒤에서 외부 노출", "Exposed behind a WAF"],
      internet_exposed: ["외부 노출", "Exposed"], not_deployed: ["배포 안 함", "Not deployed"],
    };
    const csTierName = (tier) => (CS_TIER_TEXT[tier] ? opsTx(...CS_TIER_TEXT[tier]) : tier || opsTx("기록 없음", "Not recorded"));
    /** Who is behind `field` of a record: a name when the Console knows one, never a bare account ID. */
    const csWho = (rec, field = "actor_oid") => {
      const actor = String(rec?.[field] || "");
      if (/scheduler/.test(actor)) return opsTx("자동 스캔", "Scheduled scan");
      if (actor === "console-operator") return opsTx("콘솔 사용자", "Console user");
      return rec?.[`${field}_name`] || window.fdaiV1Humanize?.account?.(actor) || actor;
    };
    /** Why the parts below the finding list have nothing to show yet, or null when they were read. */
    function csEntWaiting() {
      if (csUnreadReason) return opsUnreadState("code-security", opsTx("코드 보안 기록을 불러오지 못했습니다", "The records could not be read"));
      return csIsRead() ? null : window.FdaiParts.loading(4, opsTx("기록을 읽는 중", "Reading the records"));
    }

    /** Fills one table: rows, or the reason why there are none. */
    function csFillTable(name, rows, waiting, empty) {
      const wrap = document.getElementById(`cs${name}Wrap`);
      const state = document.getElementById(`cs${name}State`);
      if (!wrap || !state) return;
      wrap.hidden = Boolean(waiting) || !rows.length;
      document.getElementById(`cs${name}Body`)?.replaceChildren(...(waiting ? [] : rows));
      state.replaceChildren(...(waiting ? [waiting] : rows.length ? [] : [window.FdaiParts.state("empty", empty)]));
    }
    const csCell = (ko, en, extra) => ({ attrs: { "data-label": opsTx(ko, en) }, ...extra });
    const csMainCell = (icon, title, sub, tag) => domEl("td", { className: "ops-cell-main" },
      domEl("div", { className: "ops-cell-res" }, mkIcon(icon, "ops-ico-sm"), domEl("div", null, domEl("strong", null, title, ...(tag ? [tag] : [])), domEl("small", { text: sub }))));
    const csFactList = (rows) => domEl("dl", { className: "ops-scope" }, ...rows.filter(Boolean).map(([k, v]) => domEl("div", null, domEl("dt", { text: k }), domEl("dd", { text: v }))));

    const csBullets = (items) => domEl("ul", { className: "cs-bullets" }, ...items.filter(Boolean).map((x) => (typeof x === "string" ? domEl("li", { text: x }) : domEl("li", null, x.name, x.sub ? domEl("small", { text: x.sub }) : null))));

    function switchCsEntTab(tabId, opts = {}) {
      const wanted = tabId === "repos" ? "repos-scans" : tabId === "policies" ? "governance" : tabId;
      const views = { issues: "csEntViewIssues", "repos-scans": "csEntViewReposScans", "supply-chain": "csEntViewSupplyChain", governance: "csEntViewGovernance" };
      const next = views[wanted] ? wanted : "issues";
      if (next !== csEntActiveTab && !opts.keepDrawer && window.FdaiParts?.drawer.isOpen()) window.FdaiParts.drawer.close();
      csEntActiveTab = next;
      document.querySelectorAll("#csEntSubtabs [data-cs-ent-tab]").forEach((btn) => {
        const active = btn.getAttribute("data-cs-ent-tab") === next;
        btn.classList.toggle("is-active", active);
        btn.setAttribute("aria-selected", String(active));
      });
      Object.entries(views).forEach(([key, id]) => {
        const view = document.getElementById(id);
        if (view) view.hidden = key !== next;
      });
      if (!opts.skipUrl) {
        opsWriteUrl(next === "issues"
          ? { tab: null, sbom_q: null }
          : { tab: next, item: null, sev: null, lang: null, ...(next === "supply-chain" ? {} : { sbom_q: null }) });
      }
      renderCsEntTab();
    }
    window.fdaiSwitchCsEntTab = switchCsEntTab;
    document.getElementById("csEntSubtabs")?.addEventListener("click", (ev) => {
      const btn = ev.target instanceof Element ? ev.target.closest("[data-cs-ent-tab]") : null;
      if (btn) switchCsEntTab(btn.getAttribute("data-cs-ent-tab"));
    });
    opsArrowTabs(document.getElementById("csEntSubtabs"));

    function renderCsEntTab() {
      if (!window.FdaiParts) return;
      if (csEntActiveTab === "repos-scans") renderCsRepos();
      if (csEntActiveTab === "supply-chain") renderCsPackages();
      if (csEntActiveTab === "governance") renderCsRules();
    }

    /** Sends one change, says what came of it, and reads the screen again. Returns the answer, or null. */
    async function csSend(btn, path, body, failed) {
      const said = btn?.textContent;
      if (btn) btn.disabled = true;
      try {
        const res = await fetch(`/api/v1/operations/code-security/${path}`, {
          method: "POST", headers: csEntWriteHeaders(), ...(body ? { body: JSON.stringify(body) } : {}),
        });
        const answer = await res.json().catch(() => ({}));
        if (!res.ok) {
          showToast(answer?.message || answer?.error || `${failed} (HTTP ${res.status})`);
          return null;
        }
        return answer?.data || {};
      } catch (_) {
        showToast(csEntT("서버에 닿지 못했습니다. 잠시 후 다시 시도해 주세요.", "The server did not answer. Try again in a moment."));
        return null;
      } finally {
        if (btn) {
          btn.disabled = false;
          btn.textContent = said;
        }
      }
    }

    /* ---- Repositories and scans ---- */
    async function executeDeterministicLiveScan(repoId, gitRef, triggerBtn) {
      if (csEntScanInFlight) {
        showToast(csEntT("다른 스캔이 끝난 뒤 다시 시도하세요.", "Wait until the running scan is done."));
        return;
      }
      const repo = String(repoId || "").trim();
      const ref = String(gitRef || "").trim() || "HEAD";
      if (!repo) {
        showToast(csEntT("스캔할 저장소를 먼저 선택하거나 등록하세요.", "Select or register a repository first."));
        return;
      }
      const ok = await confirmOpsAction({
        button: triggerBtn,
        target: `${repo} @ ${ref}`,
        impact: csEntT("코드를 읽기만 하고 바꾸지 않습니다. 결과는 스캔 기록에 남습니다.", "Reads the code and changes nothing. The result is kept in the scan records."),
        liveOnly: true,
      });
      if (!ok) return;
      csEntScanInFlight = true;
      try {
        if (triggerBtn) requestAnimationFrame(() => { if (csEntScanInFlight) triggerBtn.textContent = csEntT("스캔 중...", "Scanning..."); });
        const run = await csSend(triggerBtn, "scans", { repo_id: repo, git_ref: ref, trigger_kind: "manual", actor_oid: "console-operator" }, csEntT("스캔하지 못했습니다. 저장소 경로를 확인하세요.", "The scan failed. Check the repository path."));
        if (!run) return;
        showToast(csEntT(
          `스캔을 마쳤습니다. 이슈 ${run.issues_count ?? 0}건, 패키지 ${run.sbom_count ?? 0}개${run.coverage_complete ? "" : ". 일부는 검사하지 못했습니다"}.`,
          `Scan done: ${run.issues_count ?? 0} findings, ${run.sbom_count ?? 0} packages${run.coverage_complete ? "" : ". Some parts were not checked"}.`
        ));
        await refreshCodeSecurityLive();
      } finally {
        csEntScanInFlight = false;
      }
    }

    const csCanScan = (repo) => Boolean(repo.local_path || repo.remote_url);
    const csRunsOf = (id) => (CS_ENTERPRISE_STATE?.scan_runs || []).filter((run) => run.repo_id === id);
    // Images of a repository whose newest scan could not check everything.
    const csUncheckedImages = (id) => (CS_ENTERPRISE_STATE?.unchecked_images || []).filter((image) => image.repo === id);
    const csImageOf = (run) => String(run.coverage_receipt?.image_target || "").replace(/^registry:\/\//, "").replace(/^resource:\/\/.*\/([^/#]+)(#.*)?$/, "$1");
    // What is open about an image, and the button that closes it, are in one place: the map of the rules screen.
    const csGapLink = () => ({ label: opsTx("확인하지 못한 이미지 보기", "Show the images"), href: "/governance/rules?tab=vuln&item=vx:gap" });
    const csLastScan = (repo) => [repo.last_scanned_at, csRunsOf(repo.repo_id)[0]?.started_at].filter(Boolean).sort().pop() || "";

    function openCsRepo(repo, trigger) {
      const unsure = csUncheckedImages(repo.repo_id).length;
      const last = csLastScan(repo);
      const found = CS_ISSUES.filter((it) => it.repo === repo.repo_id && !csSettled(it));
      const runs = csRunsOf(repo.repo_id);
      const can = csCanScan(repo);
      window.FdaiParts.drawer.open({
        title: csSourceName(repo.repo_id, repo.display_name),
        badge: { text: last ? opsTx("스캔함", "Scanned") : opsTx("스캔 전", "Not scanned"), tone: last ? "live" : "neutral" },
        summary: [
          last
            ? opsTx(`마지막 스캔에서 찾아 아직 남은 이슈가 ${found.length.toLocaleString()}건입니다.`, `${found.length.toLocaleString()} findings from the last scan are still open.`)
            : opsTx("아직 스캔하지 않은 저장소입니다.", "This repository was not scanned yet."),
          unsure ? opsTx(`이미지 ${unsure}개는 다 검사하지 못했습니다. 이슈가 없어도 안전하다는 뜻이 아닙니다.`, `${unsure} ${unsure === 1 ? "image was" : "images were"} not fully checked. No finding does not mean that they are safe.`) : "",
          can ? "" : csNoRepo(repo.repo_id) ? opsTx("FDAI가 자동으로 점검합니다.", "FDAI checks this by itself.") : opsTx("코드가 있는 경로가 등록되어 있지 않아 여기서 다시 스캔할 수 없습니다.", "No path to the code is registered, so it cannot be scanned again from here."),
        ].filter(Boolean),
        facts: [
          [opsTx("마지막 스캔", "Last scan"), last ? formatEventClockWithDate(last) : ""],
          csNoRepo(repo.repo_id) ? null : [opsTx("다음 자동 스캔", "Next scheduled scan"), repo.next_scan_at ? formatEventClockWithDate(repo.next_scan_at) : "", opsTx("자동 스캔이 잡혀 있지 않습니다", "No scheduled scan")],
          [opsTx("노출 등급", "Exposure"), csTierName(repo.exposure_tier)],
          csNoRepo(repo.repo_id) ? null : [opsTx("기본 브랜치", "Default branch"), repo.default_branch || "main"],
          csNoRepo(repo.repo_id) ? null : [opsTx("저장소 위치", "Location"), repo.local_path || repo.remote_url, opsTx("등록된 경로가 없습니다", "No path is registered")],
        ],
        sections: [
          can ? { title: opsTx("다시 스캔", "Scan again"), node: opsToolRow(csSmall(opsTx("지금 스캔", "Scan now"), "none", (btn) => executeDeterministicLiveScan(repo.repo_id, repo.default_branch || "HEAD", btn), true)) } : null,
          { title: opsTx("이 저장소의 스캔 기록", "Scans of this repository"), count: csCount(runs.length), list: runs.map((run) => ({ name: run.started_at ? formatEventClockWithDate(run.started_at) : run.run_id, sub: [csImageOf(run), csRunDiff(run)].filter(Boolean).join(" · "), onOpen: () => openCsRun(run, true) })), empty: opsTx("스캔 기록이 없습니다.", "No scans on record.") },
        ].filter(Boolean),
        next: found.length
          ? { text: opsTx("남은 이슈를 급한 것부터 확인하세요.", "Look at the open findings, the urgent ones first."), links: [{ label: opsTx("이 저장소의 이슈 보기", "Show its findings"), onClick: () => { csShowList({}); csSetFilters({ repo: repo.repo_id }); } }, unsure ? csGapLink() : null].filter(Boolean) }
          : unsure ? { text: opsTx("다 검사하지 못한 이미지를 확인하세요.", "Look at the images that were not fully checked."), links: [csGapLink()] }
          : last ? null : { text: can ? opsTx("지금 스캔해서 고칠 곳이 있는지 확인하세요.", "Scan it now to see what needs a fix.") : opsTx("저장소 경로를 등록하세요.", "Register the path of the repository.") },
        refs: [[opsTx("저장소 ID", "Repository ID"), repo.repo_id], [opsTx("마지막으로 스캔한 커밋", "Last scanned commit"), repo.last_commit_sha]],
        ask: opsTx(`${repo.display_name || repo.repo_id} 저장소의 코드 보안 상태를 요약해 줘.`, `Summarize the code security of the repository ${repo.display_name || repo.repo_id}.`),
      }, trigger);
    }

    function csRunDiff(run) {
      const diff = run.diff_summary || {};
      return [
        opsTx(`이슈 ${Number(run.issues_count || 0).toLocaleString()}건`, `${Number(run.issues_count || 0).toLocaleString()} findings`),
        diff.new_count ? opsTx(`새로 ${diff.new_count}`, `${diff.new_count} new`) : "",
        diff.fixed_count ? opsTx(`해결 ${diff.fixed_count}`, `${diff.fixed_count} fixed`) : "",
      ].filter(Boolean).join(" · ");
    }

    function csRunTook(ms) {
      const n = Number(ms);
      if (!(n > 0)) return "";
      if (n < 1000) return `${n} ms`;
      if (n < 60000) return csEntT(`${(n / 1000).toFixed(1)}초`, `${(n / 1000).toFixed(1)} s`);
      return csEntT(`${Math.floor(n / 60000)}분 ${Math.round((n % 60000) / 1000)}초`, `${Math.floor(n / 60000)} min ${Math.round((n % 60000) / 1000)} s`);
    }

    function openCsRun(run, trigger) {
      const diff = run.diff_summary || {};
      const cov = run.coverage_receipt || {};
      const miss = Array.isArray(cov.missing_scanners) ? cov.missing_scanners : [];
      const failed = Array.isArray(cov.failed_scanners) ? cov.failed_scanners : [];
      const partly = (Array.isArray(cov.analyzer_coverage_limits) ? cov.analyzer_coverage_limits : [])
        .filter((limit) => /syntax_error|parse_error|ast_depth/.test(limit?.code || "")).reduce((sum, limit) => sum + Number(limit.count || 0), 0);
      const src = cov.source_scan;
      const gap = (key) => Number(src?.[key]?.count ?? 0);
      const unread = gap("too_large_files") + gap("unreadable_paths");
      const image = /^sha256:/.test(run.commit_sha || "");
      const imageGaps = image && !run.coverage_complete ? csEntImageScanGaps(cov, run.started_at).trim() : "";
      const scanned = csImageOf(run);
      const stillOpen = scanned && csUncheckedImages(run.repo_id).some((it) => it.image === scanned && Date.parse(it.observed_at) === Date.parse(run.started_at));
      const later = scanned && csRunsOf(run.repo_id).some((it) => csImageOf(it) === scanned && Date.parse(it.started_at) > Date.parse(run.started_at));
      const left = [
        miss.length ? opsTx(`설치되지 않은 도구: ${miss.map(csToolName).join(", ")}`, `Tools that are not installed: ${miss.map(csToolName).join(", ")}`) : "",
        failed.length ? opsTx(`실패한 도구: ${failed.map(csToolName).join(", ")}`, `Tools that failed: ${failed.map(csToolName).join(", ")}`) : "",
        partly ? opsTx(`문법을 다 해석하지 못해 일부만 본 파일 ${partly.toLocaleString()}개`, `${partly.toLocaleString()} files read only in part, because their syntax could not be parsed`) : "",
        unread ? opsTx(`크거나 읽지 못한 파일 ${unread.toLocaleString()}개`, `${unread.toLocaleString()} files too large or unreadable`) : "",
        gap("cut_short_files") ? opsTx(`앞부분만 본 파일 ${gap("cut_short_files").toLocaleString()}개`, `${gap("cut_short_files").toLocaleString()} files read only in part`) : "",
        src?.files_limit_reached || cov.files_limit_reached ? opsTx("파일 수 한도에서 멈춤", "Stopped at the file limit") : "",
        cov.truncated_sbom_count ? opsTx(`목록에 담지 못한 패키지 ${Number(cov.truncated_sbom_count).toLocaleString()}개`, `${Number(cov.truncated_sbom_count).toLocaleString()} packages not listed`) : "",
        cov.truncated_findings_count ? opsTx(`목록에 담지 못한 이슈 ${Number(cov.truncated_findings_count).toLocaleString()}건`, `${Number(cov.truncated_findings_count).toLocaleString()} findings not listed`) : "",
      ].filter(Boolean);
      const named = Number(cov.library_name_matches_count || 0);
      const namedAt = (Array.isArray(cov.library_name_matches) ? cov.library_name_matches : []).map((m) => `${m.path}:${m.line}`);
      const skipped = [
        named ? { name: opsTx(`비밀 값이 아닌 공개 라이브러리 코드 ${named.toLocaleString()}줄`, `${named.toLocaleString()} lines of public library code that hold no secret`), sub: opsTx("password 같은 이름만 쓰거나 파이썬 기본 설명서의 예시 값입니다. 실제 값으로 보이는 줄은 라이브러리 안이라도 이슈로 알립니다.", "They only use a name such as password, or show a sample from the Python documentation. A value that looks real is reported, also inside a library.") } : null,
        src?.skipped_folders?.count ? { name: opsTx("일부러 뺀 폴더", "Folders left out on purpose"), sub: src.skipped_folders.paths.join(", ") } : null,
        src?.ignored_by_git?.count ? { name: opsTx(`Git이 무시하는 파일과 폴더 ${src.ignored_by_git.count.toLocaleString()}개`, `${src.ignored_by_git.count.toLocaleString()} files and folders that Git ignores`), sub: src.ignored_by_git.paths.join(", ") + (src.ignored_by_git.count > src.ignored_by_git.paths.length ? " …" : "") } : null,
        gap("accepted_findings") ? { name: opsTx(`사유를 적고 넘긴 이슈 ${gap("accepted_findings").toLocaleString()}건`, `${gap("accepted_findings").toLocaleString()} findings accepted with a reason`), sub: "" } : null,
        cov.settled_by_analyzer?.count ? { name: opsTx(`자세히 분석해 문제없음을 확인한 것 ${cov.settled_by_analyzer.count.toLocaleString()}건`, `${cov.settled_by_analyzer.count.toLocaleString()} cleared by the deep analysis`), sub: "" } : null,
      ].filter(Boolean);
      window.FdaiParts.drawer.open({
        title: opsTx(`${scanned || run.repo_id || "-"} 스캔 결과`, `Scan of ${scanned || run.repo_id || "-"}`),
        badge: { text: run.coverage_complete ? opsTx("모두 검사", "Complete") : opsTx("일부만 검사", "Partial"), tone: run.coverage_complete ? "live" : "sre" },
        summary: [
          opsTx(`이슈 ${run.issues_count ?? 0}건을 찾았습니다. 이전 스캔보다 새로 생긴 것이 ${diff.new_count ?? 0}건, 없어진 것이 ${diff.fixed_count ?? 0}건입니다.`, `Found ${run.issues_count ?? 0} findings: ${diff.new_count ?? 0} new and ${diff.fixed_count ?? 0} gone since the scan before.`),
          run.coverage_complete ? "" : opsTx("검사하지 못한 부분이 있어 놓친 이슈가 있을 수 있습니다.", "Some parts were not checked, so findings may be missing."),
          later ? opsTx("이 이미지는 그 뒤에 다시 스캔했습니다.", "This image was scanned again later.") : "",
        ].filter(Boolean),
        facts: [
          scanned ? [opsTx("등록된 이름", "Registered as"), run.repo_id] : null,
          [opsTx("시작한 때", "Started"), run.started_at ? formatEventClockWithDate(run.started_at) : ""],
          [opsTx("걸린 시간", "Time taken"), csRunTook(run.duration_ms)],
          [opsTx("시작한 사람", "Started by"), csWho(run)],
          [opsTx("전부터 남은 이슈", "Still open from before"), csCount(diff.persisting_count)],
          src ? [opsTx("검사한 파일", "Files checked"), opsTx(`${Number(src.files_scanned || 0).toLocaleString()}개`, Number(src.files_scanned || 0).toLocaleString())] : null,
          [opsTx("확인한 패키지", "Packages checked"), opsTx(`${Number(run.sbom_count || 0).toLocaleString()}개`, Number(run.sbom_count || 0).toLocaleString())],
        ].filter(Boolean),
        sections: [
          left.length || imageGaps ? { title: run.coverage_complete ? opsTx("일부만 본 부분", "Read only in part") : opsTx("검사하지 못한 부분", "What was not checked"), node: csBullets([...left, imageGaps]) } : null,
          skipped.length ? { title: opsTx("검사에서 뺀 것", "Left out of the check"), node: csBullets(skipped) } : null,
          namedAt.length ? { title: opsTx("이슈에서 뺀 라이브러리 코드", "Library code left out of the findings"), count: String(named), list: namedAt.map((at) => ({ name: at.split("/").pop(), sub: at })) } : null,
        ].filter(Boolean),
        next: run.coverage_complete || later ? null : stillOpen ? { text: opsTx("이 이미지에서 확인하지 못한 부분을 처리하세요.", "Close what was left open for this image."), links: [csGapLink()] } : { text: opsTx("검사하지 못한 부분을 확인한 뒤 다시 스캔하세요.", "Look at the parts that were not checked, then scan again.") },
        refs: [[opsTx("스캔 ID", "Scan ID"), run.run_id], [image ? opsTx("이미지 지문", "Image digest") : opsTx("스캔한 커밋", "Scanned commit"), run.commit_sha], [opsTx("취약점 목록 상태 (OSV)", "Vulnerability list (OSV)"), cov.osv_db?.status]],
        ask: opsTx(`${run.repo_id} 저장소의 이 스캔 결과를 쉽게 설명해 줘.`, `Explain this scan of ${run.repo_id} in plain words.`),
      }, trigger);
    }

    /** Images and running services share one entry each. They are no repositories, so they get plain names. */
    const csSourceName = (id, name) => (id === "container-image" ? opsTx("컨테이너 이미지", "Container images") : id === "running-service" ? opsTx("실행 중인 서비스", "Running services") : name || id);
    const csNoRepo = (id) => ["container-image", "running-service"].includes(id);

    function renderCsRepos() {
      const ent = CS_ENTERPRISE_STATE || {};
      const waiting = csEntWaiting;
      const repos = Array.isArray(ent.repositories) ? ent.repositories : [];
      const runs = Array.isArray(ent.scan_runs) ? ent.scan_runs : [];
      const bind = window.FdaiParts.drawer.bindRow;
      csFillTable("Repo", repos.map((repo) => {
        const n = CS_ISSUES.filter((it) => it.repo === repo.repo_id && !csSettled(it));
        const last = csLastScan(repo);
        const scan = csCanScan(repo)
          ? domEl("div", null, domEl("button", {
            type: "button", className: "cs-btn", text: opsTx("지금 스캔", "Scan now"), attrs: { "data-no-float-open": "true", "data-action-surface": "none", "aria-label": opsTx(`${repo.display_name || repo.repo_id} 지금 스캔`, `Scan ${repo.display_name || repo.repo_id} now`) },
            on: { click: (ev) => { ev.stopPropagation(); executeDeterministicLiveScan(repo.repo_id, repo.default_branch || "HEAD", ev.currentTarget); }, keydown: (ev) => ev.stopPropagation() },
          }))
          : csNoRepo(repo.repo_id) ? opsTx("자동", "Automatic") : opsTx("등록된 경로 없음", "No path registered");
        return bind(domEl("tr", { attrs: { "data-cs-repo-id": repo.repo_id || "" } },
          csMainCell(csImageOnly(repo) ? "/azure-icons/container-registry.svg" : iconForResourceType("repository", repo.repo_id || ""), csSourceName(repo.repo_id, repo.display_name),
            csNoRepo(repo.repo_id) ? opsTx("FDAI가 자동으로 점검", "Checked by FDAI itself") : [{ local: opsTx("로컬 Git", "Local Git"), github: "GitHub", gitlab: "GitLab", azure_devops: "Azure DevOps" }[repo.scm_provider] || repo.scm_provider, repo.default_branch || "main", String(repo.last_commit_sha || "").slice(0, 8)].filter(Boolean).join(" · ")),
          domEl("td", csCell("이슈", "Findings", { text: n.length ? `${csCount(n.length)}${n.some(csIsHigh) ? ` (${csSevLine(n.filter(csIsHigh))})` : ""}${csUncheckedImages(repo.repo_id).length ? opsTx(" · 일부 확인 못 함", " · not fully checked") : ""}` : !last ? "" : csUncheckedImages(repo.repo_id).length ? opsTx("일부 확인 못 함", "Not fully checked") : opsTx("없음", "None") })),
          domEl("td", csCell("노출 등급", "Exposure", { text: csTierName(repo.exposure_tier) })),
          domEl("td", { ...csCell("최근 스캔", "Last scan"), className: "ops-cell-time", text: last ? shortWhen(last) : opsTx("스캔 전", "Not scanned") }),
          domEl("td", csCell("스캔", "Scan"), scan)
        ), (node) => openCsRepo(repo, node));
      }), waiting(), { title: opsTx("등록된 저장소가 없습니다", "No repository is registered"), text: opsTx("아래 '저장소 등록'에서 추가하세요.", "Add one under Register a repository below.") });

      const size = 8;
      csRunPage = Math.min(Math.max(1, csRunPage), Math.max(1, Math.ceil(runs.length / size)));
      csFillTable("Run", runs.slice((csRunPage - 1) * size, csRunPage * size).map((run) => bind(domEl("tr", { attrs: { "data-cs-run-id": String(run.run_id || "") } },
        csMainCell(/^sha256:/.test(run.commit_sha || "") ? "/azure-icons/container-registry.svg" : iconForResourceType("repository", run.repo_id || ""), csImageOf(run).split("/").slice(-3).join("/") || run.repo_id || "-",
          [csImageOf(run) ? csSourceName(run.repo_id) : "", csWho(run), String(run.commit_sha || "").replace(/^sha256:/, "").slice(0, 8)].filter(Boolean).join(" · ")),
        domEl("td", csCell("검사 범위", "Coverage"), mkStatusInline(run.coverage_complete ? "live" : "sre", run.coverage_complete ? opsTx("모두 검사", "Complete") : opsTx("일부만 검사", "Partial"), false)),
        domEl("td", csCell("찾은 이슈", "Findings", { text: csRunDiff(run) })),
        domEl("td", csCell("패키지", "Packages", { text: opsTx(`${Number(run.sbom_count || 0).toLocaleString()}개`, Number(run.sbom_count || 0).toLocaleString()) })),
        domEl("td", { ...csCell("시각", "Time"), className: "ops-cell-time" }, run.started_at ? shortWhen(run.started_at) : "-", domEl("small", { text: csRunTook(run.duration_ms) }))
      ), (node) => openCsRun(run, node))), waiting(), { title: opsTx("스캔 기록이 없습니다", "No scans on record") });
      document.getElementById("csRunCount").textContent = csIsRead() && runs.length ? opsTx(`최근 ${runs.length}번`, `Last ${runs.length}`) : "";
      document.getElementById("csRunPager").replaceChildren(...(runs.length > size && csIsRead() ? [buildTablePager(runs.length, size, csRunPage, (next) => { csRunPage = next; renderCsRepos(); })] : []));

      const osv = ent.osv_db_freshness || {};
      const kinds = Array.isArray(osv.ecosystems) ? osv.ecosystems : [];
      document.getElementById("csOsvBox").replaceChildren(waiting() || csFactList([
        [opsTx("상태", "State"), !osv.available ? opsTx("없음. 새로 받아야 패키지 취약점을 찾을 수 있습니다", "Missing. Download it to find vulnerable packages") : osv.stale ? opsTx("오래됨. 새로 받으세요", "Old. Download it again") : opsTx("최신", "Up to date")],
        osv.available ? [opsTx("마지막으로 받은 때", "Last download"), osv.built_at_unix_s ? formatEventClockWithDate(new Date(osv.built_at_unix_s * 1000).toISOString()) : opsTx(`${osv.age_days ?? 0}일 전`, `${osv.age_days ?? 0} days ago`)] : null,
        osv.available ? [opsTx("알려진 취약점", "Known vulnerabilities"), csCount(osv.total_advisories)] : null,
        kinds.length ? [opsTx("확인할 수 있는 패키지 종류", "Kinds of packages covered"), kinds.join(", ")] : null,
      ]));

      const img = ent.image_security_summary || {};
      document.getElementById("csImageFacts").replaceChildren(...(csIsRead() ? [csFactList([
        [opsTx("이미지를 실행할 때 쓰이는 취약한 패키지", "Vulnerable packages used when the image runs"), csCount(img.entrypoint_reachable_total)],
        [opsTx("베이스 이미지를 바꾸면 한 번에 고쳐지는 묶음", "Bundles a newer base image would settle"), csCount(img.base_image_fix_groups_count)],
        [opsTx("지운 층에 남은 비밀 값", "Secrets left in deleted layers"), csCount(img.ghost_secrets_total)],
        [opsTx("비밀 값에서 뺀 공개 라이브러리 코드", "Library code left out of the secrets"), csCount(img.library_name_matches_total)],
      ])] : []));

      const tools = Array.isArray(ent.scanner_inventory) ? ent.scanner_inventory : [];
      document.getElementById("csScannerBox").replaceChildren(tools.length ? csFactList(tools.map((s) => [
        csToolName(s.scanner_id),
        s.status === "optional_disabled" ? opsTx("꺼져 있음 (선택)", "Off (optional)") : s.installed ? (s.built_in ? opsTx("사용 중 · 기본 제공", "In use, built in") : opsTx("사용 중", "In use")) : opsTx("설치 안 됨 (선택)", "Not installed (optional)"),
      ])) : domEl("p", { className: "ops-note", text: opsTx("도구 정보를 아직 읽지 못했습니다.", "The tools were not read yet.") }));

      const status = document.getElementById("codeSecWorkerBadge");
      const newest = repos.map(csLastScan).filter(Boolean).sort().pop();
      if (status) status.textContent = csIsRead() ? (newest ? opsTx(`최근 스캔 ${shortWhen(newest)}`, `Last scan ${shortWhen(newest)}`) : opsTx("스캔한 기록 없음", "No scan yet")) : "";
      const sarifRepo = document.getElementById("csSarifRepoInput");
      if (sarifRepo && !sarifRepo.value && repos.length) sarifRepo.placeholder = repos[0].repo_id;
    }
    const csImageOnly = (repo) => repo.repo_id === "container-image";

    document.getElementById("csRunLiveScanBtn")?.addEventListener("click", (ev) => {
      const ref = csReadRef();
      if (ref) executeDeterministicLiveScan(document.getElementById("codeSecRepoSelect")?.value || "", ref, ev.currentTarget);
    });
    /** The branch or commit in the form, or "" after saying what is wrong with it. */
    function csReadRef() {
      const input = document.getElementById("codeSecRefInput");
      const ref = (input?.value || "").trim() || "HEAD";
      if (/^[A-Za-z0-9._/@-]{1,80}$/.test(ref)) return ref;
      showToast("브랜치 또는 커밋 참조 형식이 올바르지 않습니다 (영문·숫자·._/- 허용).");
      input?.focus();
      return "";
    }
    document.getElementById("codeSecScanForm")?.addEventListener("submit", (ev) => {
      ev.preventDefault();
      const repo = document.getElementById("codeSecRepoSelect")?.value || "";
      if (!repo) {
        showToast("스캔 대상 저장소를 먼저 선택해 주세요.");
        return;
      }
      const ref = csReadRef();
      if (!ref || !openChatWithPrompt(opsTx(`${repo} 저장소의 ${ref} 참조에 대한 보안 스캔 요청 초안을 검토해 줘. 실제 스캔 등록이나 저장소 변경은 하지 마.`, `Review a draft request to scan ${ref} of the repository ${repo}. Do not start a scan or change the repository.`))) return;
      showToast("스캔 요청 초안을 채팅에서 검토하세요. 스캔 큐 등록이나 실제 실행은 수행하지 않았습니다.");
    });
    document.getElementById("csRepoForm")?.addEventListener("submit", async (ev) => {
      ev.preventDefault();
      const id = document.getElementById("csRepoIdInput");
      const where = document.getElementById("csRepoPathInput");
      const btn = document.getElementById("csRepoSaveBtn");
      const name = id.value.trim();
      if (!name) {
        showToast(csEntT("저장소 이름을 입력하세요.", "Enter a name for the repository."));
        id.focus();
        return;
      }
      if (!await confirmOpsAction({ button: btn, target: name, impact: csEntT("코드를 읽기만 하는 스캔 대상으로 등록합니다.", "Registers it for scans that only read the code."), liveOnly: true })) return;
      const saved = await csSend(btn, "repositories", {
        repo_id: name, display_name: name, scm_provider: document.getElementById("csRepoScmSelect").value, local_path: where.value.trim(), exposure_tier: document.getElementById("csRepoTierSelect").value,
      }, csEntT("저장소를 등록하지 못했습니다", "The repository could not be registered"));
      if (!saved) return;
      showToast(csEntT(`${name} 저장소를 등록했습니다.`, `Registered ${name}.`));
      id.value = "";
      where.value = "";
      await refreshCodeSecurityLive();
    });
    document.getElementById("csImageForm")?.addEventListener("submit", async (ev) => {
      ev.preventDefault();
      const input = document.getElementById("csImageInput");
      const note = document.getElementById("csImageNote");
      const target = input.value.trim();
      if (!target) {
        showToast(csEntT("점검할 이미지를 입력하세요.", "Enter the image to check."));
        input.focus();
        return;
      }
      note.textContent = csEntT("점검하는 중입니다. 첫 점검은 취약점 목록을 내려받느라 1~2분 더 걸립니다.", "Checking. The first check downloads the vulnerability list and takes one or two minutes longer.");
      const run = await csSend(document.getElementById("csImageBtn"), "scan-image", { image_target: target, repo_id: document.getElementById("csImageRepoInput").value.trim() || "container-image" }, csEntT("이미지를 점검하지 못했습니다", "The image could not be checked"));
      if (!run) {
        note.textContent = csEntT("점검하지 못했습니다. 주소와 접근 권한을 확인하세요.", "The check failed. Look at the address and the access rights.");
        return;
      }
      if (run.waits) {
        note.textContent = csEntT("이미지를 읽었습니다. 취약점 목록을 받으면 자동으로 비교합니다.", "The image was read. It is compared by itself when the vulnerability list has arrived.");
        return;
      }
      const cov = run.coverage_receipt || {};
      note.textContent = csEntT(
        `점검을 마쳤습니다. 이슈 ${run.issues_count ?? 0}건, 그중 실행할 때 쓰이는 취약점 ${cov.entrypoint_reachable_vulns ?? 0}건, 지운 층에 남은 비밀 값 ${cov.ghost_secrets_count ?? 0}건, 패키지 ${run.sbom_count ?? 0}개.`,
        `Done: ${run.issues_count ?? 0} findings, ${cov.entrypoint_reachable_vulns ?? 0} of them in what the image runs, ${cov.ghost_secrets_count ?? 0} secrets left in deleted layers, ${run.sbom_count ?? 0} packages.`
      ) + csEntImageScanGaps(cov);
      showToast(csEntT("이미지 점검을 마쳤습니다.", "The image was checked."));
      await refreshCodeSecurityLive();
    });
    const CS_SARIF_LIMIT = 2 * 1024 * 1024;
    document.getElementById("csSarifFile")?.addEventListener("change", async (ev) => {
      const file = ev.target.files?.[0];
      if (!file) return;
      if (file.size > CS_SARIF_LIMIT) {
        showToast(csEntT("SARIF 파일은 2MB까지만 가져올 수 있습니다.", "A SARIF file can have up to 2 MB."));
        ev.target.value = "";
        return;
      }
      document.getElementById("csSarifText").value = await file.text();
    });
    document.getElementById("csSarifForm")?.addEventListener("submit", async (ev) => {
      ev.preventDefault();
      const repo = document.getElementById("csSarifRepoInput");
      const text = document.getElementById("csSarifText");
      const body = text.value.trim();
      const name = repo.value.trim();
      if (!name || !body) {
        showToast(csEntT("저장소 이름과 SARIF 내용을 넣으세요.", "Enter the repository name and the SARIF content."));
        (name ? text : repo).focus();
        return;
      }
      if (new Blob([body]).size > CS_SARIF_LIMIT) {
        showToast(csEntT("SARIF 파일은 2MB까지만 가져올 수 있습니다.", "A SARIF file can have up to 2 MB."));
        return;
      }
      const done = await csSend(document.getElementById("csSarifBtn"), "import-sarif", { repo_id: name, commit_sha: document.getElementById("csSarifShaInput").value.trim() || null, sarif_json: body }, csEntT("결과를 가져오지 못했습니다", "The results could not be imported"));
      if (!done) return;
      showToast(csEntT(`${done.tool_name || "SARIF"} 결과 ${done.accepted_count ?? 0}건을 가져왔습니다. 쓸 수 없는 것은 ${done.rejected_count ?? 0}건입니다.`, `Imported ${done.accepted_count ?? 0} results of ${done.tool_name || "SARIF"}. ${done.rejected_count ?? 0} could not be used.`));
      text.value = "";
      document.getElementById("csSarifFile").value = "";
      await refreshCodeSecurityLive();
    });
    document.getElementById("csOsvBtn")?.addEventListener("click", async (ev) => {
      const btn = ev.currentTarget;
      requestAnimationFrame(() => { if (btn.disabled) btn.textContent = csEntT("받는 중...", "Downloading..."); });
      const done = await csSend(btn, "osv-db/refresh", null, csEntT("취약점 목록을 받지 못했습니다", "The vulnerability list could not be downloaded"));
      if (!done) return;
      if (done.asked) {
        showToast(csEntT("취약점 목록을 새로 받기 시작했습니다. 몇 분이 걸립니다.", "The download of the vulnerability list has started. It takes a few minutes."));
        return;
      }
      showToast(csEntT(`취약점 목록을 새로 받았습니다. ${Number(done.freshness?.total_advisories || 0).toLocaleString()}건입니다.`, `Downloaded the vulnerability list: ${Number(done.freshness?.total_advisories || 0).toLocaleString()} entries.`));
      await refreshCodeSecurityLive();
    });

    /* ---- Packages ---- */
    async function fetchAndRenderSbom(query) {
      csEntSbomQuery = String(query || "").trim();
      const input = document.getElementById("csPkgInput");
      if (input && document.activeElement !== input) input.value = csEntSbomQuery;
      opsWriteUrl({ sbom_q: csEntSbomQuery || null });
      csEntSbomAbortCtrl?.abort();
      csPkg.page = 1;
      if (!csEntSbomQuery) {
        csPkgFound = null;
        csPkgSearching = false;
        renderCsPackages();
        return;
      }
      csEntSbomAbortCtrl = new AbortController();
      const seq = ++csEntSbomSeq;
      csPkgSearching = true;
      renderCsPackages();
      try {
        const res = await fetch(`/api/v1/operations/code-security/sbom?q=${encodeURIComponent(csEntSbomQuery)}`, { headers: { Accept: "application/json" }, signal: csEntSbomAbortCtrl.signal });
        const answer = res.ok ? await res.json() : null;
        if (seq !== csEntSbomSeq) return;
        csPkgFound = answer?.data || { failed: true };
      } catch (_) {
        if (seq !== csEntSbomSeq) return;
        csPkgFound = { failed: true };
      }
      csPkgSearching = false;
      renderCsPackages();
    }

    const CS_PKG_STATUS = {
      affected: ["취약한 패키지", "Vulnerable packages"], forbidden: ["금지 라이선스", "Forbidden licenses"], multi: ["여러 버전이 섞인 패키지", "Packages with several versions"],
    };
    const csPkgState = (p) => ({ affected: opsTx("취약점 있음", "Vulnerable"), fixed: opsTx("고쳐짐", "Fixed"), not_affected: opsTx("문제 없음", "No problem") }[p.vexStatus] || (p.vulnerabilityIds?.length ? opsTx("확인 중", "Being checked") : opsTx("확인 못 함", "Not checked")));
    const csPkgTone = (p) => ({ affected: "sre", fixed: "live" }[p.vexStatus] || "neutral");
    const csPkgLicense = (p) => (p.licenseUnknown ? opsTx("확인 못 함", "Unknown") : p.licenseSpdx);

    function csPkgRows(items) {
      const rows = items.filter((p) => (csPkg.status === "all" || (csPkg.status === "affected" && p.vexStatus === "affected") || (csPkg.status === "forbidden" && p.licenseForbidden) || (csPkg.status === "multi" && p.multiVersion))
        && (csPkg.dep === "all" || (csPkg.dep === "direct") === p.direct)
        && (csPkg.eco === "all" || p.ecosystem === csPkg.eco)
        && (csPkg.lic === "all" || p.licenseSpdx === csPkg.lic));
      const name = (a, b) => a.name.localeCompare(b.name) || a.version.localeCompare(b.version);
      return rows.sort({
        risk: (a, b) => a.vexRank - b.vexRank || Number(b.licenseForbidden) - Number(a.licenseForbidden) || b.vulnerabilityIds.length - a.vulnerabilityIds.length || name(a, b),
        cve: (a, b) => b.vulnerabilityIds.length - a.vulnerabilityIds.length || name(a, b),
        workloads: (a, b) => b.workloads.length - a.workloads.length || name(a, b),
        name,
      }[csPkg.sort]);
    }

    function openCsPackage(p, trigger) {
      const find = (q) => csShowList({ q });
      const others = Array.from(new Map(p.siblingVersions.filter((s) => s.key !== p.key).map((s) => [`${s.version}|${s.repoId}`, s])).values());
      const bad = p.vexStatus === "affected";
      window.FdaiParts.drawer.open({
        title: `${p.name} ${p.version}`,
        badge: { text: csPkgState(p), tone: csPkgTone(p) },
        summary: [
          bad ? opsTx(`알려진 취약점 ${p.vulnerabilityIds.length.toLocaleString()}건이 있는 패키지입니다.`, `This package has ${p.vulnerabilityIds.length.toLocaleString()} known vulnerabilities.`)
            : p.vexStatus === "under_investigation" && !p.vulnerabilityIds.length ? opsTx("취약점 목록이 없어 알려진 취약점이 있는지 확인하지 못했습니다.", "There was no vulnerability list for it, so it was not checked for known vulnerabilities.")
            : p.vexStatus === "under_investigation" ? opsTx("취약점이 이 패키지에 영향을 주는지 아직 확인하지 못했습니다.", "Whether the vulnerabilities affect this package is not known yet.")
              : csListDoubt() || opsTx("알려진 취약점이 없습니다.", "It has no known vulnerability."),
          p.licenseForbidden ? opsTx("쓰지 않기로 한 라이선스입니다.", "Its license is on the forbidden list.") : "",
        ].filter(Boolean),
        facts: [
          [opsTx("들어 있는 곳", "Found in"), csSourceName(p.repoId)],
          [opsTx("패키지 종류", "Kind"), p.ecosystem],
          [opsTx("설치 방식", "Installed"), p.direct ? opsTx("직접 설치", "Directly") : opsTx("다른 패키지가 함께 설치함", "Through another package")],
          [opsTx("라이선스", "License"), p.licenseUnknown ? "" : p.licenseSpdx, opsTx("패키지 정보에 라이선스가 적혀 있지 않습니다", "The package does not state its license")],
          [opsTx("확인 시각", "Checked"), p.observedAt ? formatEventClockWithDate(p.observedAt) : ""],
        ],
        sections: [
          p.vulnerabilityIds.length ? { title: opsTx("취약점", "Vulnerabilities"), count: csCount(p.vulnerabilityIds.length), list: p.vulnerabilityIds.map((id) => {
            const it = CS_ISSUES.find((x) => x.advisoryIds?.includes(id) && (x.repo === p.repoId || x.packageName === p.name)) || CS_ISSUES.find((x) => x.ruleId === id);
            return it ? { ...csListRow(it), name: id, sub: csFix(it) } : { name: id, onOpen: () => find(id) };
          }) } : null,
          p.workloads.length ? { title: opsTx("배포된 곳", "Where it is deployed"), count: opsTx(`${p.workloads.length.toLocaleString()}개`, p.workloads.length.toLocaleString()), list: p.workloads.map((w) => ({ name: w.name, sub: w.kindLabel, icon: iconForResourceType(w.rawKind || "", w.name || ""), href: window.fdaiIsPanelDisabled?.("ontology") ? "" : buildPanelItemUrl("ontology", w.name) })) } : null,
          others.length ? { title: opsTx("함께 쓰이는 다른 버전", "Other versions in use"), list: others.map((s) => ({ name: s.version, sub: csSourceName(s.repoId) })) } : null,
          { title: opsTx("남기기", "Keep"), node: opsToolRow(csSmall(opsTx("패키지 주소 복사", "Copy package address"), "copy", (btn) => navigator.clipboard?.writeText(p.purl).then(() => flashBtnFeedback(btn, "복사됨 ✓", 1800), () => showToast(p.purl)))) },
        ].filter(Boolean),
        next: bad || p.licenseForbidden
          ? {
            text: bad ? opsTx("이슈 목록에서 고친 버전이 나왔는지 확인하고 올리세요.", "Check in the findings whether a fixed version is out, and upgrade.") : opsTx("다른 라이선스의 패키지로 바꿀지 결정하세요.", "Decide whether to change to a package with another license."),
            links: bad ? [{ label: opsTx("이 패키지의 이슈 보기", "Show its findings"), onClick: () => find(p.name) }] : [],
          }
          : null,
        refs: [["PURL", p.purl], [opsTx("스캔 ID", "Scan ID"), p.runId]],
        ask: opsTx(`${p.name} ${p.version} 패키지를 계속 써도 되는지 알려 줘.`, `Is it safe to keep using the package ${p.name} ${p.version}?`),
      }, trigger);
    }

    let csPkgShown = [];
    function renderCsPackages() {
      const own = CS_ENTERPRISE_STATE?.sbom_summary || {};
      const waiting = csEntWaiting() || (csPkgSearching ? window.FdaiParts.loading(4, opsTx("패키지를 찾는 중", "Searching packages")) : null)
        || (csPkgFound?.failed ? window.FdaiParts.state("unavailable", { title: opsTx("패키지를 찾지 못했습니다", "The search did not work"), text: opsTx("결과가 없다는 뜻이 아닙니다.", "This does not mean that nothing matches."), onRetry: () => fetchAndRenderSbom(csEntSbomQuery) }) : null);
      const shown = csPkgFound && !csPkgFound.failed ? csPkgFound : own;
      const { items } = window.fdaiCodeSecurityUI.normalizeSbomCatalog(shown.components);
      const base = window.fdaiCodeSecurityUI.normalizeSbomCatalog(own.components);
      const ready = csIsRead();
      const total = Number(own.count ?? base.items.length);
      const partial = total > base.items.length;
      const count = (key, local) => (Number.isFinite(Number(own[key])) && own[key] != null ? Number(own[key]) : local);
      const bad = count("affected_count", base.items.filter((p) => p.vexStatus === "affected").length);
      const forbidden = count("forbidden_license_count", base.items.filter((p) => p.licenseForbidden).length);
      const pick = (status) => () => { csPkg.status = csPkg.status === status ? "all" : status; csPkg.page = 1; renderCsPackages(); };
      const figure = (label, value, note, onOpen, alert) => ({ label, value: !ready && !csUnreadReason ? "…" : ready && (total || csScanned()) ? value : undefined, note: ready && (total || csScanned()) ? note : "", alert: ready && alert, onOpen: ready && value ? onOpen : undefined });
      document.getElementById("csPkgFigures").replaceChildren(...window.FdaiParts.figures([
        figure(opsTx("전체 패키지", "All packages"), total, partial ? opsTx(`아래에는 먼저 볼 ${base.items.length.toLocaleString()}개`, `The first ${base.items.length.toLocaleString()} are below`) : "", pick("all"), false),
        figure(opsTx(...CS_PKG_STATUS.affected), bad, bad ? opsTx("고친 버전이 있는지 확인하세요", "Check for a fixed version") : opsTx("찾은 것 없음", "None found"), pick("affected"), false),
        figure(opsTx(...CS_PKG_STATUS.forbidden), forbidden, forbidden ? opsTx("바꿀지 결정하세요", "Decide on a replacement") : opsTx("찾은 것 없음", "None found"), pick("forbidden"), forbidden > 0),
        figure(opsTx(...CS_PKG_STATUS.multi), base.multiVersionPackages, base.multiVersionPackages ? opsTx("버전을 맞추면 관리가 쉬워집니다", "One version is easier to maintain") : opsTx("찾은 것 없음", "None found"), pick("multi"), false),
      ]).childNodes);

      const options = (id, key, first, read, name) => {
        const select = document.getElementById(id);
        const counts = new Map();
        items.forEach((p) => counts.set(read(p), (counts.get(read(p)) || 0) + 1));
        if (csPkg[key] !== "all" && !counts.has(csPkg[key])) csPkg[key] = "all";
        setSelectOptions(select, [{ value: "all", label: first }, ...Array.from(counts).sort((a, b) => b[1] - a[1]).map(([value, n]) => ({ value, label: `${name(value)} (${n.toLocaleString()})` }))]);
        select.value = csPkg[key];
      };
      if (items.length) {
        options("csPkgEcoSelect", "eco", opsTx("모든 종류", "Any kind"), (p) => p.ecosystem, (v) => v);
        options("csPkgLicSelect", "lic", opsTx("모든 라이선스", "Any license"), (p) => p.licenseSpdx, (v) => (v === "UNKNOWN" ? opsTx("확인 못 함", "Unknown") : v));
      }
      opsPaintChips("data-cs-pkg-dep", csPkg.dep, { all: ["전체", "All"], direct: ["직접 설치", "Direct"], transitive: ["딸려 온 패키지", "Through others"] },
        ready ? { all: items.length, direct: items.filter((p) => p.direct).length, transitive: items.filter((p) => !p.direct).length } : null);
      document.getElementById("csPkgResetBtn").hidden = csPkg.status === "all" && csPkg.dep === "all" && csPkg.eco === "all" && csPkg.lic === "all" && !csEntSbomQuery;

      csPkgShown = csPkgRows(items);
      const size = 15;
      csPkg.page = Math.min(Math.max(1, csPkg.page), Math.max(1, Math.ceil(csPkgShown.length / size)));
      csFillTable("Pkg", csPkgShown.slice((csPkg.page - 1) * size, csPkg.page * size).map((p) => window.FdaiParts.drawer.bindRow(domEl("tr", { attrs: { "data-cs-pkg": p.purl } },
        csMainCell(p.repoId === "container-image" ? "/azure-icons/container-registry.svg" : iconForResourceType("vulnerable_dependency", p.name), `${p.name} ${p.version}`,
          [csSourceName(p.repoId), p.ecosystem, p.direct ? opsTx("직접 설치", "Direct") : opsTx("딸려 온 패키지", "Through others"), p.multiVersion ? opsTx("여러 버전", "Several versions") : ""].filter(Boolean).join(" · ")),
        domEl("td", csCell("상태", "State"), mkStatusInline(csPkgTone(p), csPkgState(p), p.vexStatus === "affected")),
        domEl("td", csCell("취약점", "Vulnerabilities", { text: p.vulnerabilityIds.length ? csCount(p.vulnerabilityIds.length) : opsTx("없음", "None") })),
        domEl("td", csCell("라이선스", "License"), p.licenseForbidden ? mkStatusInline("sec", opsTx(`${p.licenseSpdx} (금지)`, `${p.licenseSpdx} (forbidden)`), true) : csPkgLicense(p)),
        domEl("td", csCell("배포된 곳", "Deployed", { text: p.workloads.length ? opsTx(`${p.workloads.length.toLocaleString()}개`, p.workloads.length.toLocaleString()) : opsTx("찾지 못함", "None found") }))
      ), (node) => openCsPackage(p, node))), waiting, items.length || csEntSbomQuery
        ? { title: opsTx("조건에 맞는 패키지가 없습니다", "Nothing matches") }
        : { title: opsTx("패키지 목록이 없습니다", "No packages on record"), text: opsTx("저장소를 스캔하면 쓰고 있는 패키지가 모입니다.", "Scan a repository to collect the packages it uses.") });
      document.getElementById("csPkgCount").textContent = waiting ? "" : [
        opsTx(`${csPkgShown.length.toLocaleString()}개`, csPkgShown.length.toLocaleString()),
        csPkgFound ? opsTx(`'${csEntSbomQuery}' 검색 결과`, `Results for "${csEntSbomQuery}"`) : partial ? opsTx(`전체 ${total.toLocaleString()}개는 검색하거나 내보내서 볼 수 있습니다`, `Search or export to see all ${total.toLocaleString()}`) : "",
        csPkg.status === "all" ? "" : opsTx(...CS_PKG_STATUS[csPkg.status]),
      ].filter(Boolean).join(" · ");
      document.getElementById("csPkgPager").replaceChildren(...(!waiting && csPkgShown.length > size ? [buildTablePager(csPkgShown.length, size, csPkg.page, (next) => { csPkg.page = next; renderCsPackages(); })] : []));
    }

    document.getElementById("csPkgForm")?.addEventListener("submit", (ev) => { ev.preventDefault(); fetchAndRenderSbom(document.getElementById("csPkgInput").value); });
    document.getElementById("csPkgInput")?.addEventListener("search", (ev) => { if (!ev.target.value && csEntSbomQuery) fetchAndRenderSbom(""); });
    [["csPkgEcoSelect", "eco"], ["csPkgLicSelect", "lic"], ["csPkgSortSelect", "sort"]].forEach(([id, key]) => {
      document.getElementById(id)?.addEventListener("change", (ev) => { csPkg[key] = ev.target.value; csPkg.page = 1; renderCsPackages(); });
    });
    document.querySelectorAll("[data-cs-pkg-dep]").forEach((chip) => chip.addEventListener("click", () => { csPkg.dep = chip.getAttribute("data-cs-pkg-dep"); csPkg.page = 1; renderCsPackages(); }));
    document.getElementById("csPkgResetBtn")?.addEventListener("click", () => {
      Object.assign(csPkg, { status: "all", dep: "all", eco: "all", lic: "all", page: 1 });
      document.getElementById("csPkgInput").value = "";
      fetchAndRenderSbom("");
    });
    document.getElementById("csPkgExportBtn")?.addEventListener("click", (ev) => {
      const url = URL.createObjectURL(new Blob([JSON.stringify(window.fdaiCodeSecurityUI.buildCycloneDxPayload(csPkgShown), null, 2)], { type: "application/json" }));
      const a = domEl("a", { attrs: { href: url, download: "fdai-sbom-view.json" } });
      document.body.append(a);
      a.click();
      a.remove();
      setTimeout(() => URL.revokeObjectURL(url), 1000);
      flashBtnFeedback(ev.currentTarget, "내보냄 ✓", 1800);
    });

    /** What the analysis engine measured. It is read only when somebody opens it. */
    async function loadCsEngine() {
      const box = document.getElementById("csEngineBox");
      if (!box || box.dataset.state === "loading") return;
      box.dataset.state = "loading";
      box.replaceChildren(window.FdaiParts.loading(3, opsTx("분석 엔진 기록을 읽는 중", "Reading the engine records")));
      const read = (name) => fetch(`/api/v1/operations/code-security/${name}`, { headers: { Accept: "application/json" } }).then((r) => (r.ok ? r.json() : null)).then((j) => j?.data || null).catch(() => null);
      const [paths, line] = await Promise.all([read("hot-attack-paths"), read("pipeline-readiness")]);
      box.dataset.state = "";
      const link = (name, label) => domEl("a", { className: "cs-btn is-quiet", text: label, attrs: { href: `/api/v1/operations/code-security/${name}`, target: "_blank", rel: "noopener noreferrer", "data-action-surface": "external" } });
      const links = opsToolRow(
        link("hot-attack-paths", opsTx("공격 경로 (JSON)", "Attack paths (JSON)")), link("hot-calibration", opsTx("예측 정확도 (JSON)", "Prediction accuracy (JSON)")),
        link("policy-gate", opsTx("엔진 판단 (JSON)", "Engine verdict (JSON)")), link("pipeline-readiness", opsTx("분석 단계 (JSON)", "Analysis steps (JSON)"))
      );
      const cal = paths?.calibration;
      if (!cal) {
        box.replaceChildren(window.FdaiParts.state("unavailable", { title: opsTx("분석 엔진 기록을 불러오지 못했습니다", "The engine records could not be read"), onRetry: loadCsEngine }), links);
        return;
      }
      const n = (v) => Number(v || 0).toLocaleString();
      const last = (list) => (Array.isArray(list) && list.length ? list[list.length - 1] : null);
      const cut = last(paths.min_cut_bundles);
      const joint = last(paths.joint_counterfactual_bundles);
      const control = (paths.counterfactual_remediations || []).find((r) => r?.action_kind === "enable_defensive_control");
      const risk = paths.crown_jewel_dnf_risk?.[0];
      const steps = line?.live_pipeline;
      const verdict = { block: ["막아야 함", "Block"], hil_required: ["사람이 확인해야 함", "A person must check"], allow: ["통과", "Pass"], pass: ["통과", "Pass"] }[paths.policy_gate?.verdict];
      const age = Math.round(Number(cal.topology_freshness_seconds || 0) / 60);
      box.replaceChildren(csFactList([
        [opsTx("중요한 리소스까지 이어지는 공격 경로", "Attack paths to important resources"), opsTx(`${n(paths.attack_paths?.length)}개`, n(paths.attack_paths?.length))],
        [opsTx("여러 약점이 이어진 위험한 경로", "Dangerous chains of weaknesses"), opsTx(`${n(cal.toxic_chained_paths_count)}개`, n(cal.toxic_chained_paths_count))],
        ...(paths.crown_jewel_blast_radius || []).slice(0, 4).map((c) => [opsTx(`${c.crown_jewel_name}에 닿는 경로`, `Paths to ${c.crown_jewel_name}`), opsTx(`${n(c.total_attack_paths)}개 · 가장 짧은 경로 ${n(c.min_hop_distance)}단계 · 확인 안 된 보호 설정 ${n(c.uncertain_controls_count)}개`, `${n(c.total_attack_paths)}, shortest ${n(c.min_hop_distance)} steps, ${n(c.uncertain_controls_count)} controls not confirmed`)]),
        risk ? [opsTx("중요한 리소스가 뚫릴 가능성 (추정)", "Chance that an important resource is reached (estimate)"), `${(Number(risk.dnf_compromise_probability || 0) * 100).toFixed(1)}%`] : null,
        cut ? [opsTx("경로를 가장 많이 끊는 조치", "What cuts the most paths"), `${cut.actions?.[0] || "-"} (${opsTx("위험", "risk")} -${Number((joint?.joint_reduction_pct ?? cut.combined_risk_reduction_pct) || 0).toFixed(1)}%)`] : null,
        control ? [opsTx("켜면 좋은 보호 설정", "Protection worth turning on"), `${control.target_node} (${opsTx("위험", "risk")} -${Number(control.risk_reduction_pct || 0).toFixed(1)}%)`] : null,
        [opsTx("분석한 이슈", "Findings analyzed"), opsTx(`${n(cal.findings_evaluated)}건 중 ${n(cal.ignited_count)}건을 자세히 봄`, `${n(cal.ignited_count)} of ${n(cal.findings_evaluated)} in depth`)],
        [opsTx("함께 본 리소스 연결 정보", "Resource links used"), `${opsTx(`리소스 ${n(cal.ontology_nodes_indexed)}개 · 연결 ${n(cal.ontology_edges_indexed)}개`, `${n(cal.ontology_nodes_indexed)} resources, ${n(cal.ontology_edges_indexed)} links`)}${cal.topology_stale ? opsTx(` · ${n(age)}분 전 정보`, `, ${n(age)} min old`) : ""}${String(cal.topology_source || "").endsWith("_truncated") ? opsTx(" · 많아서 일부만", ", only a part") : ""}`],
        verdict ? [opsTx("엔진의 판단", "Engine verdict"), opsTx(...verdict)] : null,
        [opsTx("예측 정확도", "Prediction accuracy"), Number(cal.settled_tickets_count) > 0 && Number.isFinite(cal.rolling_brier_ema) ? opsTx(`예측 오차 ${cal.rolling_brier_ema.toFixed(3)} (사람이 판정한 ${n(cal.settled_tickets_count)}건 기준, 0에 가까울수록 정확)`, `Error ${cal.rolling_brier_ema.toFixed(3)} over ${n(cal.settled_tickets_count)} decided findings, closer to 0 is better`) : opsTx("미측정 (사람이 판정한 이슈 없음)", "Not measured, no finding was decided")],
        steps ? [opsTx("전문 점검 역할", "Specialist checks"), opsTx(`${n(line.specialist_auditors_total)}개에 이슈 ${n(line.findings_hints_fed)}건을 넘김`, `${n(line.findings_hints_fed)} findings given to ${n(line.specialist_auditors_total)}`)] : null,
        steps ? [opsTx("다시 따져 본 이슈", "Findings argued again"), opsTx(`${n(steps.stage3_verdicts_evaluated)}건 · 오탐으로 뺀 것 ${n(steps.stage3_refuted_false_positives)}건`, `${n(steps.stage3_verdicts_evaluated)}, ${n(steps.stage3_refuted_false_positives)} dropped as false`)] : null,
        steps ? [opsTx("묶은 수정안", "Bundled fixes"), opsTx(`${n(steps.stage4_output_clusters)}묶음 · 검증 통과 ${n(steps.ullah_gate_passed_count)}/${n(steps.proof_contracts_emitted)}`, `${n(steps.stage4_output_clusters)}, ${n(steps.ullah_gate_passed_count)} of ${n(steps.proof_contracts_emitted)} passed the check`)] : null,
        steps ? [opsTx("새 분석 방식과 비교", "Comparison with a new method"), steps.stage7_ab_verdict === "not_measured" || !Number.isFinite(steps.stage7_brier_delta) ? opsTx("미측정", "Not measured") : `${steps.stage7_ab_verdict} (${steps.stage7_brier_delta.toFixed(3)})`] : null,
      ]), links);
    }
    document.getElementById("csEngineFold")?.addEventListener("toggle", (ev) => { if (ev.currentTarget.open) loadCsEngine(); });

    /* ---- Rules and records of fixes ---- */
    async function requestRemediationPackAction(groupId, repoId, issueIds, mode, providerId, triggerBtn) {
      const ids = Array.isArray(issueIds) ? issueIds : [];
      const sending = mode === "export";
      const ok = await confirmOpsAction({
        button: triggerBtn,
        target: opsTx(`이슈 ${ids.length.toLocaleString()}건`, `${ids.length.toLocaleString()} findings`),
        impact: sending
          ? csEntT(`외부 코딩 도구(${providerId || "미지정"})로 보내도 되는지 규칙을 확인합니다. 허용한 곳이 아니면 막히고 기록만 남습니다.`, `Checks whether the rules allow sending it to an outside coding tool (${providerId || "none"}). It is blocked and recorded unless that tool is allowed.`)
          : csEntT("고칠 내용을 하나로 묶어 검토용으로 기록합니다. 저장소는 바꾸지 않습니다.", "Bundles the proposed fixes for review. The repository is not changed."),
        liveOnly: true,
      });
      if (!ok) return;
      if (triggerBtn) triggerBtn.disabled = true;
      try {
        const res = await fetch(`/api/v1/operations/code-security/fix-groups/${encodeURIComponent(groupId)}/remediation-pack`, {
          method: "POST",
          headers: csEntWriteHeaders(),
          body: JSON.stringify({ repo_id: repoId || "", provider_id: providerId || null, mode, issue_ids: ids, changed_paths: [] }),
        });
        const answer = await res.json().catch(() => ({}));
        if (res.status === 403) {
          showToast(csEntT("규칙에 따라 막혔습니다. 외부로 보내도록 허용한 도구가 없습니다.", "Blocked by the rules. No outside tool is allowed."));
        } else if (!res.ok) {
          showToast(answer?.message || csEntT("수정 묶음을 만들지 못했습니다.", "The bundle could not be made."));
          return;
        } else {
          showToast(csEntT("수정 묶음을 만들었습니다. '규칙 · 수정 기록' 탭에서 볼 수 있습니다.", "The bundle was made. You find it in the Rules tab."));
        }
        await refreshCodeSecurityLive();
      } catch (_) {
        showToast(csEntT("서버에 닿지 못했습니다. 잠시 후 다시 시도해 주세요.", "The server did not answer. Try again in a moment."));
      } finally {
        if (triggerBtn) triggerBtn.disabled = false;
      }
    }

    function openCsPack(pack, trigger) {
      const blocked = pack.mode === "export_blocked";
      const safe = pack.safeguards || {};
      const guards = [
        safe.dry_run_only ? opsTx("저장소를 바꾸지 않음", "The repository is not changed") : "",
        safe.tested_rollback ? opsTx("되돌리는 방법을 확인함", "A way back was checked") : "",
        safe.approver_distinct_ok ? opsTx("승인하는 사람과 실행하는 사람이 다름", "The approver and the executor are different people") : "",
        safe.stop_condition ? opsTx("멈추는 조건이 있음", "It has a stop condition") : "",
        safe.two_phase_audit ? opsTx("실행 전후를 모두 기록함", "Recorded before and after") : "",
      ].filter(Boolean);
      const ids = Array.isArray(pack.issue_ids) ? pack.issue_ids : [];
      window.FdaiParts.drawer.open({
        title: blocked ? opsTx("외부 전송 확인 기록", "Record of an export check") : opsTx("수정 묶음 기록", "Record of a fix bundle"),
        badge: { text: csEntPackModeLabel(pack.mode), tone: blocked ? "sre" : "live" },
        summary: blocked
          ? opsTx("외부 코딩 도구로 보내려 했지만 규칙에 따라 막혔습니다. 밖으로 나간 내용은 없습니다.", "Somebody tried to send it to an outside coding tool, and the rules blocked it. Nothing left the system.")
          : opsTx("고칠 내용을 하나로 묶어 둔 검토용 기록입니다. 저장소는 바뀌지 않았습니다.", "A bundle of proposed fixes for review. The repository was not changed."),
        facts: [
          [opsTx("요청한 사람", "Requested by"), csWho(pack)],
          [opsTx("만든 때", "Made"), pack.created_at ? formatEventClockWithDate(pack.created_at) : ""],
          [opsTx("담긴 이슈", "Findings in it"), csCount(ids.length)],
        ],
        sections: [
          ids.length ? { title: opsTx("담긴 이슈", "Findings in it"), list: ids.map((id) => {
            const it = CS_ISSUES.find((x) => x.id === id);
            return it ? csListRow(it) : { name: id, sub: opsTx("지금 목록에는 없습니다. 고쳐졌거나 다시 스캔하며 바뀌었습니다.", "Not in the current list. It was fixed or changed by a later scan.") };
          }) } : null,
          guards.length ? { title: opsTx("지킨 안전장치", "Safeguards"), node: csBullets(guards) } : null,
        ].filter(Boolean),
        next: null,
        refs: [[opsTx("묶음 ID", "Bundle ID"), pack.pack_id], [opsTx("수정 묶음 번호", "Bundle number"), pack.group_id], [opsTx("서명 지문", "Signature digest"), pack.pack_digest]],
        ask: opsTx("이 수정 묶음 기록이 무슨 뜻인지 설명해 줘.", "What does this record of a fix bundle mean?"),
      }, trigger);
    }

    function renderCsRules() {
      const ent = CS_ENTERPRISE_STATE || {};
      const pol = ent.policy || {};
      const sla = ent.sla_summary || {};
      const send = ent.provider_export_policy || {};
      const packs = Array.isArray(ent.remediation_packs) ? ent.remediation_packs : [];
      const waiting = csEntWaiting;
      const mode = document.getElementById("csPolicyMode");
      const enforce = pol.pr_gate_mode === "enforce";
      if (mode && !csPolicyEdited) mode.value = enforce ? "enforce" : "shadow";
      const now = Number(ent.pr_gate_evaluation?.violation_count || 0);
      const day = (v) => opsTx(`${v}일`, `${v} days`);
      document.getElementById("csPolicyFacts").replaceChildren(waiting() || csFactList([
        [opsTx("이 규칙에 걸리는 지금 이슈", "Findings that match this rule now"), `${csCount(now)}${now ? (enforce ? opsTx(" · 새 PR에 들어오면 막힘", ", blocked in a new PR") : opsTx(" · 막지 않고 알려 주기만 함", ", reported but not blocked")) : ""}`],
        [opsTx("권장 조치 기한", "Fix within"), opsTx(`긴급 ${day(pol.sla_p0_days ?? 3)} · 높음 ${day(pol.sla_p1_days ?? 14)} · 보통 ${day(pol.sla_p2_days ?? 30)} · 낮음 ${day(pol.sla_p3_days ?? 90)}`, `Critical ${day(pol.sla_p0_days ?? 3)}, high ${day(pol.sla_p1_days ?? 14)}, medium ${day(pol.sla_p2_days ?? 30)}, low ${day(pol.sla_p3_days ?? 90)}`)],
        [opsTx("위험을 받아들이기로 한 이슈", "Findings with accepted risk"), `${csCount(sla.suppressed_count)}${sla.expiring_soon_7d ? opsTx(` · 7일 안에 끝나는 것 ${sla.expiring_soon_7d}건`, `, ${sla.expiring_soon_7d} end within 7 days`) : ""}${sla.expired_reopened_count ? opsTx(` · 기한이 끝나 다시 열린 것 ${sla.expired_reopened_count}건`, `, ${sla.expired_reopened_count} reopened`) : ""}`],
        [opsTx("외부 코딩 도구로 보내기", "Sending to outside coding tools"), send.approved_providers?.length ? opsTx(`허용: ${send.approved_providers.join(", ")}`, `Allowed: ${send.approved_providers.join(", ")}`) : opsTx("막힘 (허용한 도구 없음)", "Blocked, no tool is allowed")],
        [opsTx("금지 라이선스", "Forbidden licenses"), Array.isArray(pol.forbidden_licenses) && pol.forbidden_licenses.length ? pol.forbidden_licenses.join(", ") : opsTx("없음", "None")],
        pol.updated_at ? [opsTx("마지막 변경", "Last change"), [formatEventClockWithDate(pol.updated_at), pol.updated_by === "system" ? opsTx("처음 설정 그대로", "initial setting") : csWho(pol, "updated_by")].filter(Boolean).join(" · ")] : null,
      ]));

      const size = 10;
      csPackPage = Math.min(Math.max(1, csPackPage), Math.max(1, Math.ceil(packs.length / size)));
      csFillTable("Pack", packs.slice((csPackPage - 1) * size, csPackPage * size).map((pack) => window.FdaiParts.drawer.bindRow(domEl("tr", { attrs: { "data-cs-pack-id": pack.pack_id || "" } },
        domEl("td", { className: "ops-cell-main" }, domEl("strong", { text: opsTx(`이슈 ${(pack.issue_ids || []).length}건 묶음`, `Bundle of ${(pack.issue_ids || []).length} findings`) }), domEl("small", { text: [pack.repo_id, pack.pack_id].filter(Boolean).join(" · ") })),
        domEl("td", csCell("결과", "Result"), mkStatusInline(pack.mode === "export_blocked" ? "sre" : "live", csEntPackModeLabel(pack.mode), false)),
        domEl("td", csCell("요청한 사람", "Requested by", { text: csWho(pack) || "-" })),
        domEl("td", { ...csCell("시각", "Time"), className: "ops-cell-time", text: pack.created_at ? shortWhen(pack.created_at) : "-" })
      ), (node) => openCsPack(pack, node))), waiting(), { title: opsTx("수정 묶음 기록이 없습니다", "No fix bundles on record"), text: opsTx("이슈를 열어 '수정 묶음 만들기'를 누르면 여기에 남습니다.", "Open a finding and choose Make a fix bundle. The record appears here.") });
      document.getElementById("csPackCount").textContent = csIsRead() && packs.length ? csCount(packs.length) : "";
      document.getElementById("csPackPager").replaceChildren(...(packs.length > size && csIsRead() ? [buildTablePager(packs.length, size, csPackPage, (next) => { csPackPage = next; renderCsRules(); })] : []));
    }

    document.getElementById("csPolicyMode")?.addEventListener("change", (ev) => { csPolicyEdited = ev.target.value !== (CS_ENTERPRISE_STATE?.policy?.pr_gate_mode || "shadow"); });
    document.getElementById("csPolicyForm")?.addEventListener("submit", async (ev) => {
      ev.preventDefault();
      const mode = document.getElementById("csPolicyMode");
      const btn = document.getElementById("csPolicySaveBtn");
      const block = mode.value === "enforce";
      const ok = await confirmOpsAction({
        button: btn,
        target: opsTx("PR 점검 규칙", "PR rule"),
        impact: block
          ? csEntT("심각한 이슈가 새로 들어온 PR은 머지되지 않습니다.", "A PR that adds a serious finding can no longer be merged.")
          : csEntT("PR을 막지 않고 의견만 남깁니다.", "PRs are not blocked. They only get a comment."),
        liveOnly: true,
      });
      if (!ok) return;
      const saved = await csSend(btn, "policy", {
        pr_gate_mode: mode.value, block_on_p0: true, block_on_kev: true, block_on_active_secret: true, block_on_forbidden_license: true, updated_by: "console-operator",
      }, csEntT("규칙을 저장하지 못했습니다", "The rule could not be saved"));
      if (!saved) return;
      csPolicyEdited = false;
      showToast(csEntT("PR 점검 규칙을 저장했습니다.", "The PR rule was saved."));
      await refreshCodeSecurityLive();
    });

    function csEntGuardLabel(raw) {
      const low = String(raw || "").trim().toLowerCase();
      if (low === "unless:waf_active_protection") return csEntT("WAF가 앞에서 막아 줌", "A WAF protects it");
      if (low === "unless:private_vnet_isolated") return csEntT("사설망 안에만 있음", "Only inside a private network");
      return String(raw || "").replace(/^unless:/i, "").replaceAll("_", " ");
    }

    /** Form that records what a person decided about a finding, with the approval of a risk request. */
    function csTriageNode(it) {
      const option = (value, ko, en) => domEl("option", { attrs: { value }, text: csEntT(ko, en) });
      const choice = domEl("select", { className: "cs-select", attrs: { "aria-label": csEntT("판정", "Decision") } },
        option("triaged", "분류 완료", "Triaged"), option("in_progress", "조치 중", "In progress"), option("fix_claimed", "고쳤음 (재스캔으로 확인)", "Fixed, a scan will confirm it"),
        option("false_positive", "오탐", "False positive"), option("accepted_risk", "위험 수용 요청", "Ask to accept the risk"), option("reopen", "다시 열기", "Reopen"));
      const days = domEl("input", { className: "cs-input", attrs: { type: "number", min: "1", max: "180", value: "30" } });
      const reason = domEl("input", { className: "cs-input", attrs: { type: "text", id: "csTriageReason", maxlength: "500", placeholder: csEntT("오탐과 위험 수용은 5자 이상 필요", "At least 5 letters for a false positive or accepted risk") } });
      const save = domEl("button", { type: "submit", className: "cs-btn cs-btn-accent", attrs: { "data-action-surface": "none", "data-action-risk": "write" }, text: csEntT("판정 저장", "Save decision") });
      const field = (label, input, cls) => domEl("label", { className: `cs-field${cls ? ` ${cls}` : ""}` }, domEl("span", { text: label }), input);
      const until = field(csEntT("받아들일 기간 (일)", "Accept for (days)"), days);
      const note = domEl("p", { className: "ops-note", text: csEntT("요청으로 기록됩니다. 승인 권한이 있는 다른 사람이 로그인해 승인해야 적용됩니다.", "It is recorded as a request. It takes effect when another person with the Approver role signs in and approves it.") });
      const sync = () => { until.hidden = note.hidden = choice.value !== "accepted_risk"; };
      choice.addEventListener("change", sync);
      sync();
      const decide = async (btn, body, failed) => {
        btn.disabled = true;
        try {
          const res = await fetch(`/api/v1/operations/code-security/issues/${encodeURIComponent(it.id)}/adjudicate`, { method: "POST", headers: csEntWriteHeaders(), body: JSON.stringify(body) });
          const answer = await res.json().catch(() => ({}));
          if (res.ok) return answer?.data || {};
          showToast(csEntRiskApprovalError(answer?.error, answer?.message || failed));
        } catch (_) {
          showToast(csEntT("서버에 닿지 못했습니다. 잠시 후 다시 시도해 주세요.", "The server did not answer. Try again in a moment."));
        } finally {
          btn.disabled = false;
        }
        return null;
      };
      const form = domEl("form", {
        className: "cs-form",
        on: {
          submit: async (ev) => {
            ev.preventDefault();
            const decision = choice.value;
            const rationale = reason.value.trim();
            if ((decision === "false_positive" || decision === "accepted_risk") && rationale.length < 5) {
              showToast(csEntT("오탐과 위험 수용은 사유를 5자 이상 적어야 합니다.", "A false positive or an accepted risk needs a reason of at least 5 letters."));
              reason.focus();
              return;
            }
            // Accepting a risk is only a request until another person approves it.
            const next = csEntTriageLabel(decision === "accepted_risk" ? "risk_acceptance_requested" : decision);
            const ok = await confirmOpsAction({
              button: save, target: csTitle(it), reason: rationale, liveOnly: true,
              impact: csEntT(`이 이슈를 '${next}' 상태로 기록합니다.`, `Records this finding as "${next}".`),
            });
            if (!ok) return;
            const saved = await decide(save, { decision, rationale, repo_id: it.repo || "", expires_in_days: decision === "accepted_risk" ? Number(days.value || 30) : null }, csEntT("판정을 저장하지 못했습니다.", "The decision could not be saved."));
            if (!saved) return;
            reason.value = "";
            showToast(csEntT(`'${csEntTriageLabel(saved.awaiting_second_approver ? "risk_acceptance_requested" : decision)}' 상태로 기록했습니다.`, `Recorded as "${csEntTriageLabel(saved.awaiting_second_approver ? "risk_acceptance_requested" : decision)}".`));
            await refreshCodeSecurityLive();
            csRedraw(it.id);
          },
        },
      }, field(csEntT("판정", "Decision"), choice), until, field(csEntT("사유", "Reason"), reason, "is-wide"), note, domEl("div", { className: "cs-form-actions" }, save));

      const adj = it.adjudication;
      if (it.triageState !== "risk_acceptance_requested" || !adj?.adjudication_id) return form;
      const approve = domEl("button", {
        type: "button", className: "cs-btn cs-btn-accent", attrs: { "data-action-surface": "none", "data-action-risk": "write" }, text: csEntT("위험 수용 승인", "Approve the accepted risk"),
        on: {
          click: async (ev) => {
            const btn = ev.currentTarget;
            const ok = await confirmOpsAction({
              button: btn, target: csTitle(it), reason: adj.rationale || "", liveOnly: true,
              impact: csEntT(`${csWho(adj) || "-"} 님이 요청한 위험 수용을 내 로그인으로 승인합니다.`, `Approves, with your sign-in, the accepted risk that ${csWho(adj) || "-"} asked for.`),
            });
            if (!ok) return;
            if (!await decide(btn, { decision: "approve_accepted_risk", request_id: adj.adjudication_id })) return;
            showToast(csEntT("위험 수용을 승인했습니다.", "The accepted risk was approved."));
            await refreshCodeSecurityLive();
            csRedraw(it.id);
          },
        },
      });
      return domEl("div", { className: "cs-triage" },
        domEl("p", { className: "hil-warn", text: csEntT(`${csWho(adj) || "-"} 님이 위험 수용을 요청했습니다${adj.rationale ? `: ${adj.rationale}` : "."}`, `${csWho(adj) || "-"} asked to accept the risk${adj.rationale ? `: ${adj.rationale}` : "."}`) }),
        domEl("div", { className: "cs-form-actions" }, approve), form);
    }

    window.fdaiRenderCodeSecurityEnterprise = function fdaiRenderCodeSecurityEnterprise(ent) {
      CS_ENTERPRISE_STATE = ent && typeof ent === "object" ? ent : null;
      const select = document.getElementById("codeSecRepoSelect");
      if (select) {
        const chosen = select.value;
        const repos = (CS_ENTERPRISE_STATE?.repositories || []).filter(csCanScan);
        setSelectOptions(select, repos.map((r) => ({ value: r.repo_id, label: r.display_name || r.repo_id })), csEntT("스캔할 수 있는 저장소 없음", "No repository to scan"));
        if (repos.some((r) => r.repo_id === chosen)) select.value = chosen;
      }
    };
    window.addEventListener("fdai:locale-change", () => { renderCodeSecurity(); renderCsEntTab(); });
