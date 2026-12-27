    /* ==================== 10. ENTERPRISE CODE SECURITY (ASPM) ==================== */
    let CS_ENTERPRISE_STATE = null;
    let csEntActiveTab = "issues";
    let csEntScanInFlight = false;
    let csEntRefreshInFlight = false;
    let csEntSbomQuery = "";
    let csEntSbomAbortCtrl = null;
    let csEntSbomSeq = 0;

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
        shadow_draft: csEntT("사전 검토 수정 팩", "Dry-Run Patch Pack"),
        export_blocked: csEntT("외부 내보내기 차단", "External Export Blocked"),
        exported: csEntT("서명 내보내기 완료", "Signed Exported"),
        patch_pr_proposed: csEntT("안전 패치 PR 제안됨", "Safe Patch PR Proposed"),
        verified_fixed: csEntT("재스캔 검증 완료", "Verified Fixed"),
      };
      return m[mode] || mode || "-";
    }

    function csEntT(ko, en) {
      return window.fdaiV1I18n && typeof window.fdaiV1I18n.t === "function"
        ? window.fdaiV1I18n.t(ko, en)
        : ko;
    }

    function csEntReachLabel(label) {
      const m = {
        deployed_internet_exposed: csEntT("운영 배포 · 외부 노출", "Deployed · Internet Exposed"),
        deployed_internet_waf_mitigated: csEntT("운영 배포 · WAF 보호", "Deployed · WAF Mitigated"),
        deployed_internal_only: csEntT("운영 배포 · 내부망", "Deployed · Internal Only"),
        not_deployed: csEntT("미배포 (코드 전용)", "Not Deployed"),
      };
      return m[label] || csEntT("도달성 미측정", "Reachability Unmeasured");
    }

    function csEntReachTone(label) {
      if (label === "deployed_internet_exposed") return "danger";
      if (label === "deployed_internet_waf_mitigated") return "sre";
      if (label === "deployed_internal_only") return "info";
      return "neutral";
    }

    // What an image scan did not check. Without it, a low number looks like a safe image.
    function csEntImageScanGaps(cov) {
      if (!(Number(cov.osv_db?.total_advisories || 0) > 0)) {
        return csEntT(" 취약점 목록이 없어 알려진 취약점은 확인하지 못했습니다.", " There is no vulnerability list, so known vulnerabilities were not checked.");
      }
      const limits = Array.isArray(cov.analyzer_coverage_limits) ? cov.analyzer_coverage_limits : [];
      const codes = limits.map((limit) => String(limit?.descriptor?.id || ""));
      const coming = Array.isArray(cov.vulnerability_lists_on_the_way) ? cov.vulnerability_lists_on_the_way : [];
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
      if (missing.length) {
        const names = missing.join(", ");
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
        triaged: csEntT("분류 완료", "Triaged"),
        in_progress: csEntT("조치 중", "In Progress"),
        fix_claimed: csEntT("수정 보고 (재스캔 대기)", "Fix Claimed (Rescan Pending)"),
        verified_fixed: csEntT("재스캔 검증 완료", "Verified Fixed"),
        false_positive: csEntT("오탐 판정", "False Positive"),
        accepted_risk: csEntT("위험 수용 (TTL)", "Accepted Risk (TTL)"),
        risk_acceptance_requested: csEntT("위험 수용 요청 · 다른 사람의 승인 대기", "Risk Acceptance Requested · Awaiting Another Person"),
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
        const json = await res.json();
        const data = json?.data || json;
        if (typeof applyLivePayloadToPanel === "function") {
          applyLivePayloadToPanel("code-security", data);
        } else if (data?.enterprise) {
          window.fdaiRenderCodeSecurityEnterprise?.(data.enterprise);
        }
      } catch (_e) {
        window.__fdaiReportDiag?.("operations", _e);
      } finally {
        csEntRefreshInFlight = false;
      }
    }

    function switchCsEntTab(tabId) {
      const normalized = tabId === "repos" ? "repos-scans" : (tabId === "policies" ? "governance" : (tabId || "issues"));
      csEntActiveTab = normalized;
      const tabs = document.querySelectorAll("#csEntSubtabs [data-cs-ent-tab]");
      tabs.forEach((btn) => {
        const active = btn.getAttribute("data-cs-ent-tab") === csEntActiveTab;
        btn.classList.toggle("is-active", active);
        btn.setAttribute("aria-selected", String(active));
      });
      const views = {
        issues: document.getElementById("csEntViewIssues"),
        "repos-scans": document.getElementById("csEntViewReposScans"),
        "supply-chain": document.getElementById("csEntViewSupplyChain"),
        governance: document.getElementById("csEntViewGovernance"),
      };
      Object.entries(views).forEach(([k, el]) => {
        if (el) el.hidden = k !== csEntActiveTab;
      });
      if (csEntActiveTab !== "issues") {
        const csInsp = document.getElementById("csInspectorPane");
        if (csInsp && typeof window.fdaiCloseInlineInspector === "function") {
          window.fdaiCloseInlineInspector(csInsp);
        }
      }
      if (typeof window.fdaiOpsUrlSet === "function") {
        if (csEntActiveTab === "issues") {
          window.fdaiOpsUrlSet({ tab: null, sbom_q: null });
        } else {
          window.fdaiOpsUrlSet({
            tab: csEntActiveTab,
            item: null,
            sev: null,
            lang: null,
            ...(csEntActiveTab !== "supply-chain" ? { sbom_q: null } : {}),
          });
        }
      }
      if (csEntActiveTab === "repos-scans") renderCsEntReposScansView();
      if (csEntActiveTab === "supply-chain") renderCsEntSupplyChainView();
      if (csEntActiveTab === "governance") renderCsEntGovernanceView();
    }
    window.fdaiSwitchCsEntTab = switchCsEntTab;

    document.getElementById("csEntSubtabs")?.addEventListener("click", (ev) => {
      const btn = ev.target instanceof Element ? ev.target.closest("[data-cs-ent-tab]") : null;
      if (!btn) return;
      ev.stopPropagation();
      switchCsEntTab(btn.getAttribute("data-cs-ent-tab"));
    });

    function renderCsEntReachStrip() {
      const strip = document.getElementById("csEntReachStrip");
      if (!strip) return;
      const ent = CS_ENTERPRISE_STATE;
      if (!ent) {
        strip.replaceChildren(
          domEl("span", { className: "cs-badge tone-neutral", text: csEntT("실시간 도달성 확인 대기 중", "Awaiting Live Reachability") })
        );
        return;
      }
      const rs = ent.reachability_summary || {};
      const sbom = ent.sbom_summary || {};
      const pol = ent.policy || {};
      const gateMode = String(pol.pr_gate_mode || "shadow").toLowerCase();
      strip.replaceChildren(
        domEl("span", {
          className: `cs-badge tone-${(rs.deployed_internet_exposed || 0) > 0 ? "danger" : "neutral"}`,
          text: `${csEntT("외부 노출", "Exposed")} ${rs.deployed_internet_exposed ?? 0}`,
        }),
        domEl("span", {
          className: "cs-badge tone-sre",
          text: `${csEntT("WAF 보호", "WAF")} ${rs.deployed_internet_waf_mitigated ?? 0}`,
        }),
        domEl("span", {
          className: "cs-badge tone-neutral",
          text: `${csEntT("수정 그룹", "Fix Groups")} ${ent.fix_groups_count ?? 0}`,
        }),
        domEl("span", {
          className: "cs-badge tone-neutral",
          text: `SBOM ${sbom.count ?? 0}`,
        }),
        domEl("span", {
          className: `cs-badge tone-${gateMode === "enforce" ? "sre" : "live"}`,
          text: gateMode === "enforce" ? csEntT("PR 게이트 · Enforce", "PR Gate · Enforce") : csEntT("PR 게이트 · Shadow", "PR Gate · Shadow"),
        })
      );
    }

    async function executeDeterministicLiveScan(repoId, gitRef, triggerBtn) {
      if (!isLiveDataMode()) {
        showToast(csEntT("샘플 모드에서는 실스캔을 실행할 수 없습니다. 라이브 모드로 전환하세요.", "Live mode is required to run deterministic scans."));
        return;
      }
      if (csEntScanInFlight) return;
      const targetRepo = String(repoId || "").trim();
      if (!targetRepo) {
        showToast(csEntT("스캔할 저장소를 먼저 선택하거나 등록하세요.", "Select or register a repository first."));
        return;
      }
      const ok = await confirmOpsAction({
        button: triggerBtn || document.getElementById("csRunLiveScanBtn"),
        target: `${targetRepo} @ ${gitRef || "HEAD"}`,
        impact: csEntT(
          `[${targetRepo}] 저장소의 '${gitRef || "HEAD"}' 커밋을 단일 0-CVE Pure-Rust 엔진(fdai-code-analyzer Deep SAST · fdai-sca Reachable SCA/OSV/SBOM · Secrets · IaC)으로 읽기 전용 스캔하고 PostgreSQL에 기록합니다.`,
          `Run a read-only deterministic scan on [${targetRepo}] @ '${gitRef || "HEAD"}' and persist receipts/SBOM to PostgreSQL.`
        ),
        liveOnly: true,
      });
      if (!ok) return;
      csEntScanInFlight = true;
      if (triggerBtn) triggerBtn.disabled = true;
      try {
        const res = await fetch("/api/v1/operations/code-security/scans", {
          method: "POST",
          headers: csEntWriteHeaders(),
          body: JSON.stringify({
            repo_id: targetRepo,
            git_ref: String(gitRef || "HEAD").trim() || "HEAD",
            trigger_kind: "manual",
            actor_oid: "console-operator",
          }),
        });
        const payload = await res.json().catch(() => ({}));
        if (!res.ok) {
          showToast(payload?.message || csEntT("스캔 실행에 실패했습니다. 로컬 경로 등록 여부를 확인하세요.", "Scan failed. Verify repository local path."));
          return;
        }
        const run = payload?.data || {};
        const covLabel = run.coverage_complete
          ? csEntT("커버리지 완전", "Coverage Complete")
          : csEntT("부분 커버리지 (미설치 스캐너 명시)", "Partial Coverage (Missing Scanners Reported)");
        showToast(
          csEntT(
            `스캔 완료: ${run.repo_id || targetRepo} · 이슈 ${run.issues_count ?? 0}건 · SBOM ${run.sbom_count ?? 0}개 · ${covLabel}`,
            `Scan completed: ${run.repo_id || targetRepo} · ${run.issues_count ?? 0} issues · ${run.sbom_count ?? 0} SBOM · ${covLabel}`
          )
        );
        await refreshCodeSecurityLive();
      } catch (_) {
        showToast(csEntT("스캔 요청 중 네트워크 오류가 발생했습니다.", "Network error while triggering scan."));
      } finally {
        csEntScanInFlight = false;
        if (triggerBtn) triggerBtn.disabled = false;
      }
    }

    document.getElementById("csRunLiveScanBtn")?.addEventListener("click", (ev) => {
      const btn = ev.currentTarget;
      const repo = document.getElementById("codeSecRepoSelect")?.value || "fdai";
      const gitRef = document.getElementById("codeSecRefInput")?.value || "HEAD";
      executeDeterministicLiveScan(repo, gitRef, btn);
    });

    function renderCsEntReposScansView() {
      const rootEl = document.getElementById("csEntViewReposScans");
      if (!rootEl) return;
      const ent = CS_ENTERPRISE_STATE || {};
      const repos = Array.isArray(ent.repositories) ? ent.repositories : [];
      const runs = Array.isArray(ent.scan_runs) ? ent.scan_runs : [];
      const scanners = Array.isArray(ent.scanner_inventory) ? ent.scanner_inventory : [];

      // 1. Repository Registration Form Card
      const idInput = domEl("input", { className: "cs-input", attrs: { type: "text", placeholder: "repo_id (예: fdai)", value: "fdai", "aria-label": "저장소 ID" } });
      const pathInput = domEl("input", { className: "cs-input", attrs: { type: "text", placeholder: "절대 로컬 경로 (예: /workspace/my-repo)", "aria-label": "로컬 저장소 경로" } });
      const scmSel = domEl(
        "select",
        { className: "cs-select", attrs: { "aria-label": "SCM 제공자" } },
        domEl("option", { attrs: { value: "local" }, text: "Local Git" }),
        domEl("option", { attrs: { value: "github" }, text: "GitHub" }),
        domEl("option", { attrs: { value: "gitlab" }, text: "GitLab" }),
        domEl("option", { attrs: { value: "azure_devops" }, text: "Azure DevOps" })
      );
      const expSel = domEl(
        "select",
        { className: "cs-select", attrs: { "aria-label": "노출 등급" } },
        domEl("option", { attrs: { value: "internal" }, text: csEntT("내부망 (Internal)", "Internal") }),
        domEl("option", { attrs: { value: "waf_protected" }, text: csEntT("WAF 보호 외부 노출", "WAF Protected") }),
        domEl("option", { attrs: { value: "internet_exposed" }, text: csEntT("직접 외부 노출", "Internet Exposed") }),
        domEl("option", { attrs: { value: "not_deployed" }, text: csEntT("미배포", "Not Deployed") })
      );
      const regBtn = domEl("button", { type: "submit", className: "cs-btn cs-btn-accent", text: csEntT("저장소 등록", "Register Repo") });
      const regForm = domEl(
        "form",
        {
          className: "cs-ent-inline-form",
          on: {
            submit: async (ev) => {
              ev.preventDefault();
              if (!isLiveDataMode()) {
                showToast(csEntT("라이브 모드에서 저장소를 등록할 수 있습니다.", "Switch to Live mode to register repositories."));
                return;
              }
              const rid = idInput.value.trim();
              if (!rid) {
                showToast(csEntT("저장소 ID를 입력하세요.", "Enter a repository ID."));
                return;
              }
              const ok = await confirmOpsAction({
                button: regBtn,
                target: rid,
                impact: csEntT(
                  `[${rid}] 저장소를 코드 보안 읽기 전용 스캔 대상으로 등록합니다.`,
                  `Register [${rid}] as a read-only code security scan repository.`
                ),
                liveOnly: true,
              });
              if (!ok) return;
              regBtn.disabled = true;
              try {
                const res = await fetch("/api/v1/operations/code-security/repositories", {
                  method: "POST",
                  headers: csEntWriteHeaders(),
                  body: JSON.stringify({
                    repo_id: rid,
                    display_name: rid,
                    scm_provider: scmSel.value,
                    local_path: pathInput.value.trim(),
                    exposure_tier: expSel.value,
                  }),
                });
                const j = await res.json().catch(() => ({}));
                if (!res.ok) {
                  showToast(j?.message || csEntT("저장소 등록 실패", "Repository registration failed"));
                  return;
                }
                showToast(csEntT(`저장소 [${rid}] 등록 완료`, `Registered repository [${rid}]`));
                await refreshCodeSecurityLive();
              } finally {
                regBtn.disabled = false;
              }
            },
          },
        },
        idInput,
        pathInput,
        scmSel,
        expSel,
        regBtn
      );

      // 2. Scanner Inventory Card
      const scannerNodes = scanners.length
        ? scanners.map((s) =>
            domEl(
              "div",
              { className: "cs-ent-list-row" },
              domEl("div", null, domEl("strong", { text: s.label || s.scanner_id }), domEl("div", { className: "ops-muted ops-mono", text: s.binary_path || csEntT("미설치 (커버리지 영수증에 정직 표기)", "Not installed (reported honestly)") })),
              domEl("span", {
                className: `cs-badge tone-${s.installed ? "live" : "neutral"}`,
                text: s.built_in
                  ? csEntT("내장 엔진", "Built-in")
                  : s.installed
                  ? csEntT("설치됨", "Installed")
                  : csEntT("미설치", "Missing"),
              })
            )
          )
        : [mkEmptyBox(csEntT("스캐너 인벤토리 미수집", "Scanner inventory unmeasured"), csEntT("라이브 모드에서 로컬 스캐너 상태를 조회합니다.", "Available in Live mode."))];

      function openCsEntRowInspector(rowEl, opts) {
        const insp = document.getElementById("csInspectorPane");
        if (!insp) return;
        const tbody = rowEl?.closest("tbody");
        if (tbody) {
          tbody.querySelectorAll("tr").forEach((r) => {
            const on = r === rowEl;
            r.classList.toggle("row-active", on);
            r.setAttribute("aria-selected", String(on));
          });
        }
        const head = domEl(
          "div",
          { className: "card-head" },
          domEl(
            "div",
            null,
            domEl("h3", { className: "card-title", text: opts.title }),
            opts.subtitle ? domEl("p", { className: "card-desc ops-mono insp-kv-wrap", attrs: { "data-ut-tip": opts.subtitleFull || opts.subtitle }, text: opts.subtitle }) : null
          ),
          opts.badgeLabel ? mkBadge(opts.badgeTone || "neutral", opts.badgeLabel, true) : null
        );
        const bodyNodes = [head];
        if (opts.summary) bodyNodes.push(opsSummarySection(...[opts.summary].flat()));
        if (Array.isArray(opts.kvPairs) && opts.kvPairs.length) bodyNodes.push(mkKvGrid(opts.kvPairs.filter(Boolean)));
        if (Array.isArray(opts.extraNodes)) bodyNodes.push(...opts.extraNodes.filter(Boolean));
        if (Array.isArray(opts.techRows) && opts.techRows.length) bodyNodes.push(mkTechDetails(opts.techRows));
        replaceInspectorBody(insp, ...bodyNodes);
        openInlineInspectorPane(insp, rowEl, { userGesture: true });
      }

      // 3. Registered Repositories Table
      const repoRows = repos.map((r) => {
        const scanBtn = domEl("button", {
          type: "button",
          className: "cs-btn cs-btn-sm",
          text: csEntT("즉시 스캔", "Scan Now"),
          on: {
            click: (ev) => {
              ev.stopPropagation();
              executeDeterministicLiveScan(r.repo_id, r.default_branch || "HEAD", ev.currentTarget);
            },
          },
        });
        const openRepoDetail = (rowEl) => {
          openCsEntRowInspector(rowEl, {
            title: r.display_name || r.repo_id,
            subtitle: "",
            badgeTone: r.last_scanned_at ? "live" : "neutral",
            badgeLabel: r.last_scanned_at ? csEntT("스캔함", "Scanned") : csEntT("스캔 전", "Not scanned"),
            summary: r.last_scanned_at
              ? csEntT("이 저장소의 코드와 의존성을 스캔한 기록이 있습니다.", "The code and dependencies of this repository have been scanned.")
              : csEntT("아직 스캔하지 않은 저장소입니다. 스캔하면 취약점과 패키지 목록을 볼 수 있습니다.", "This repository has not been scanned yet. Scan it to see its vulnerabilities and packages."),
            kvPairs: [
              r.last_scanned_at ? [csEntT("마지막 스캔", "Last scan"), formatEventClockWithDate(r.last_scanned_at)] : null,
              r.next_scan_at ? [csEntT("다음 자동 스캔", "Next scheduled scan"), formatEventClockWithDate(r.next_scan_at)] : null,
              [csEntT("브랜치", "Branch"), r.default_branch || "main"],
              r.local_path || r.remote_url ? [csEntT("저장소 위치", "Location"), r.local_path || r.remote_url] : null,
            ],
            techRows: [
              [csEntT("저장소 ID", "Repository ID"), r.repo_id || "-"],
              r.last_commit_sha ? [csEntT("마지막으로 스캔한 커밋", "Last scanned commit"), r.last_commit_sha] : null,
            ].filter(Boolean),
            extraNodes: [
              domEl(
                "div",
                { className: "toolbar-inline", style: "flex-wrap:wrap;gap:6px;margin-top:8px" },
                domEl("button", {
                  type: "button",
                  className: "cs-btn cs-btn-sm cs-btn-accent",
                  text: csEntT("이 저장소 즉시 스캔", "Scan Repository Now"),
                  on: { click: (ev) => executeDeterministicLiveScan(r.repo_id, r.default_branch || "HEAD", ev.currentTarget) },
                })
              ),
            ],
          });
        };
        return domEl(
          "tr",
          {
            style: "cursor:pointer",
            attrs: { tabindex: "0", "aria-selected": "false", "data-cs-repo-id": r.repo_id || "" },
            on: {
              click: (ev) => {
                if (ev.target instanceof Element && ev.target.closest("button,a,input,select")) return;
                openRepoDetail(ev.currentTarget);
              },
              keydown: (ev) => {
                if (ev.key === "Enter" || ev.key === " ") {
                  ev.preventDefault();
                  openRepoDetail(ev.currentTarget);
                }
              },
            },
          },
          domEl("td", { className: "cell-strong", text: r.display_name || r.repo_id }),
          domEl("td", { text: `${r.scm_provider || "local"} · ${r.default_branch || "main"}` }),
          domEl("td", { className: "ops-mono", attrs: r.last_commit_sha ? { "data-ut-tip": String(r.last_commit_sha) } : undefined, text: r.last_commit_sha ? String(r.last_commit_sha).slice(0, 10) : "-" }),
          domEl("td", null, domEl("span", { className: "cs-badge tone-neutral", text: r.exposure_tier || "internal" })),
          domEl("td", { className: "ops-mono", text: r.last_scanned_at ? shortWhen(r.last_scanned_at) : csEntT("미스캔", "Never") }),
          domEl("td", null, scanBtn)
        );
      });

      // 4. Scan Run History with Coverage Receipt & Commit Diff
      const runRows = runs.map((run) => {
        const diff = run.diff_summary || {};
        const cov = run.coverage_receipt || {};
        const miss = Array.isArray(cov.missing_scanners) ? cov.missing_scanners : [];
        const osvSt = cov.osv_db?.status || "";
        const src = cov.source_scan;
        const srcCount = (gap) => Number(src?.[gap]?.count ?? 0);
        const srcTxt = src
          ? csEntT(
              `${src.files_scanned ?? 0}개 검사 · 사유가 있는 예외 ${srcCount("accepted_findings")}건 · 못 본 파일 ${srcCount("too_large_files") + srcCount("unreadable_paths")}개 · 일부만 본 파일 ${srcCount("cut_short_files")}개${src.files_limit_reached ? " · 한도에서 중단" : ""}`,
              `${src.files_scanned ?? 0} scanned · ${srcCount("accepted_findings")} accepted with a reason · ${srcCount("too_large_files") + srcCount("unreadable_paths")} not read · ${srcCount("cut_short_files")} partly read${src.files_limit_reached ? " · stopped at limit" : ""}`
            )
          : "-";
        const diffTxt = `+${diff.new_count ?? 0} / -${diff.fixed_count ?? 0} / =${diff.persisting_count ?? 0}`;
        const covBadge = domEl("span", {
          className: `cs-badge tone-${run.coverage_complete ? "live" : "sre"}`,
          text: run.coverage_complete
            ? `${csEntT("완전 커버리지", "Complete")}${osvSt ? ` · OSV ${osvSt}` : ""}`
            : `${csEntT("부분", "Partial")}${miss.length ? ` (${miss.length} ${csEntT("미설치", "missing")})` : ""}${osvSt ? ` · OSV ${osvSt}` : ""}`,
        });
        const openRunDetail = (rowEl) => {
          openCsEntRowInspector(rowEl, {
            title: csEntT(`${run.repo_id || "-"} 스캔 결과`, `Scan result of ${run.repo_id || "-"}`),
            subtitle: "",
            badgeTone: run.coverage_complete ? "live" : "sre",
            badgeLabel: run.coverage_complete ? csEntT("모두 검사", "Complete") : csEntT("일부만 검사", "Partial"),
            summary: [
              csEntT(
                `문제 ${run.issues_count ?? 0}건을 찾았습니다. 새로 생긴 문제 ${diff.new_count ?? 0}건, 해결된 문제 ${diff.fixed_count ?? 0}건입니다.`,
                `Found ${run.issues_count ?? 0} findings: ${diff.new_count ?? 0} new, ${diff.fixed_count ?? 0} fixed.`
              ),
              miss.length
                ? csEntT("설치되지 않은 검사 도구가 있어 일부 문제를 놓쳤을 수 있습니다.", "Some scanners are not installed, so findings may be missing.")
                : "",
            ],
            kvPairs: [
              [csEntT("이전부터 남아 있는 문제", "Still open from before"), csEntT(`${diff.persisting_count ?? 0}건`, String(diff.persisting_count ?? 0))],
              [csEntT("검사한 소스 파일", "Source files checked"), srcTxt],
              [csEntT("확인한 패키지", "Packages checked"), csEntT(`${run.sbom_count ?? 0}개`, String(run.sbom_count ?? 0))],
              src?.skipped_folders?.count
                ? [csEntT("일부러 뺀 폴더", "Folders left out on purpose"), src.skipped_folders.paths.join(", ")]
                : null,
              src?.ignored_by_git?.count
                ? [
                    csEntT("커밋에 없어 뺀 파일", "Left out, not in the commit"),
                    csEntT(
                      `Git이 무시하는 파일·폴더 ${src.ignored_by_git.count}개: `,
                      `${src.ignored_by_git.count} files or folders that Git ignores: `
                    ) + src.ignored_by_git.paths.join(", ") + (src.ignored_by_git.count > src.ignored_by_git.paths.length ? " …" : ""),
                  ]
                : null,
              cov.settled_by_analyzer?.count
                ? [
                    csEntT("심층 분석으로 문제없음을 확인", "Cleared by the deep analysis"),
                    csEntT(`${cov.settled_by_analyzer.count}건`, String(cov.settled_by_analyzer.count)),
                  ]
                : null,
              cov.truncated_sbom_count
                ? [csEntT("목록에 담지 못한 패키지", "Packages not listed"), csEntT(`${cov.truncated_sbom_count}개`, String(cov.truncated_sbom_count))]
                : null,
              miss.length ? [csEntT("설치되지 않은 검사 도구", "Scanners not installed"), miss.join(", ")] : null,
              Number(run.duration_ms) > 0 ? [csEntT("걸린 시간", "Time taken"), run.duration_ms >= 1000 ? csEntT(`${(run.duration_ms / 1000).toFixed(1)}초`, `${(run.duration_ms / 1000).toFixed(1)} s`) : `${run.duration_ms} ms`] : null,
            ],
            techRows: [
              [csEntT("스캔 실행 ID", "Scan run ID"), String(run.run_id || "-")],
              [csEntT("스캔한 커밋", "Scanned commit"), run.commit_sha || "-"],
              osvSt ? [csEntT("취약점 DB 상태 (OSV)", "Vulnerability database (OSV)"), osvSt] : null,
            ].filter(Boolean),
          });
        };
        return domEl(
          "tr",
          {
            style: "cursor:pointer",
            attrs: { tabindex: "0", "aria-selected": "false", "data-cs-run-id": String(run.run_id || "") },
            on: {
              click: (ev) => openRunDetail(ev.currentTarget),
              keydown: (ev) => {
                if (ev.key === "Enter" || ev.key === " ") {
                  ev.preventDefault();
                  openRunDetail(ev.currentTarget);
                }
              },
            },
          },
          domEl("td", { className: "ops-mono", attrs: run.run_id ? { "data-ut-tip": String(run.run_id) } : undefined, text: String(run.run_id || "").slice(0, 22) }),
          domEl("td", { className: "cell-strong", attrs: run.commit_sha ? { "data-ut-tip": `${run.repo_id || "-"} @ ${String(run.commit_sha)}` } : undefined, text: `${run.repo_id || "-"} @ ${String(run.commit_sha || "").slice(0, 8)}` }),
          domEl("td", null, covBadge),
          domEl("td", { className: "ops-mono", text: diffTxt }),
          domEl("td", { text: `${run.issues_count ?? 0} / SBOM ${run.sbom_count ?? 0}` }),
          domEl("td", { className: "ops-mono", text: `${run.duration_ms ?? 0}ms` })
        );
      });

      const osvFresh = ent.osv_db_freshness || {};
      const osvSummaryText = osvFresh.available
        ? `OSV 오프라인 DB: ${Number(osvFresh.total_advisories || 0).toLocaleString()}건 어드바이저리 · ${Array.isArray(osvFresh.ecosystems) ? osvFresh.ecosystems.length : 0}개 생태계 · ${osvFresh.stale ? csEntT("갱신 권장(14일 경과)", "Stale (>14d)") : `${osvFresh.age_days ?? 0}일 전 갱신 (최신)`}`
        : csEntT("OSV 오프라인 DB 미구축: 우측 버튼으로 6개 생태계 DB를 동기화하세요.", "OSV offline DB missing: click Refresh to sync 6 ecosystems.");
      const osvRefreshBtn = domEl("button", {
        type: "button",
        className: "cs-btn cs-btn-sm",
        text: csEntT("OSV 오프라인 DB 갱신", "Refresh OSV DB"),
        on: {
          click: async (ev) => {
            if (!isLiveDataMode()) {
              showToast(csEntT("샘플 모드 안내", "Sample mode"), csEntT("OSV DB 갱신은 라이브 모드에서 실행됩니다.", "Requires Live mode."), "info");
              return;
            }
            const btn = ev.currentTarget;
            btn.disabled = true;
            btn.textContent = csEntT("OSV DB 동기화 중...", "Syncing OSV DB...");
            try {
              const res = await fetch("/api/v1/operations/code-security/osv-db/refresh", {
                method: "POST",
                headers: csEntWriteHeaders(),
              });
              const j = await res.json().catch(() => ({}));
              if (!res.ok) {
                showToast(csEntT("OSV DB 갱신 실패", "OSV DB refresh failed"), j?.message || `HTTP ${res.status}`, "danger");
              } else {
                const f = j?.data?.freshness || {};
                showToast(
                  csEntT("OSV 오프라인 DB 갱신 완료", "OSV offline DB refreshed"),
                  `${Number(f.total_advisories || 0).toLocaleString()}건 어드바이저리 · ${Array.isArray(f.ecosystems) ? f.ecosystems.join(", ") : ""}`,
                  "live"
                );
                await refreshCodeSecurityLive();
              }
            } catch (err) {
              showToast(csEntT("OSV DB 갱신 오류", "OSV DB error"), String(err?.message || err), "danger");
            } finally {
              btn.disabled = false;
              btn.textContent = csEntT("OSV 오프라인 DB 갱신", "Refresh OSV DB");
            }
          },
        },
      });
      const osvFreshRow = domEl(
        "div",
        { className: "cs-ent-list-row", style: "margin-bottom:8px" },
        domEl("div", null, domEl("strong", { text: csEntT("OSV.dev 오프라인 취약점 DB 신선도", "OSV.dev Offline Vulnerability DB Freshness") }), domEl("div", { className: "ops-muted ops-mono", text: osvSummaryText })),
        domEl("div", { style: "display:flex;gap:6px;align-items:center" },
          domEl("span", { className: `cs-badge tone-${osvFresh.available && !osvFresh.stale ? "live" : "sre"}`, text: osvFresh.available ? (osvFresh.stale ? csEntT("갱신 필요", "Stale") : csEntT("최신", "Fresh")) : csEntT("미구축", "Missing") }),
          osvRefreshBtn
        )
      );

      const grid = domEl(
        "div",
        { className: "cs-ent-grid" },
        domEl(
          "section",
          { className: "surface-card" },
          domEl("div", { className: "card-head" }, domEl("div", null, domEl("h3", { className: "card-title", text: csEntT("저장소 등록 · 관리", "Registered Repositories") }), domEl("p", { className: "card-desc", text: csEntT("등록된 저장소의 정확한 HEAD 커밋을 읽기 전용으로 스캔합니다.", "Scans exact HEAD commits in read-only mode without mutating repositories.") }))),
          regForm,
          repos.length
            ? domEl(
                "div",
                { className: "table-wrap", style: "margin-top:12px" },
                domEl(
                  "table",
                  { className: "cs-table" },
                  domEl("thead", null, domEl("tr", null, domEl("th", { attrs: { scope: "col" }, text: csEntT("저장소", "Repository") }), domEl("th", { attrs: { scope: "col" }, text: "SCM" }), domEl("th", { attrs: { scope: "col" }, text: csEntT("최근 커밋", "Commit") }), domEl("th", { attrs: { scope: "col" }, text: csEntT("노출 등급", "Exposure") }), domEl("th", { attrs: { scope: "col" }, text: csEntT("최근 스캔", "Last Scan") }), domEl("th", { attrs: { scope: "col" }, text: csEntT("실행", "Action") }))),
                  domEl("tbody", null, ...repoRows)
                )
              )
            : mkEmptyBox(csEntT("등록된 저장소 없음", "No repositories registered"), csEntT("위 입력창에서 로컬 경로를 등록하고 즉시 결정론적 스캔을 실행하세요.", "Register a local path above to run a deterministic scan."))
        ),
        domEl(
          "section",
          { className: "surface-card" },
          domEl("div", { className: "card-head" }, domEl("div", null, domEl("h3", { className: "card-title", text: csEntT("결정론적 스캐너 인벤토리", "Deterministic Scanner Inventory") }), domEl("p", { className: "card-desc", text: csEntT("단일 0-CVE Pure-Rust 엔진(fdai-code-analyzer Deep SAST · fdai-sca OSV/SBOM/Reachable SCA) · CodeQL CLI 미번들(SARIF 2.1.0 수용) · 외부 Trivy는 컨테이너 이미지용 선택형.", "Unified 0-CVE Pure-Rust engine (fdai-code-analyzer Deep SAST · fdai-sca OSV/SBOM/Reachable SCA) · Zero CodeQL CLI bundling (SARIF 2.1.0) · External Trivy opt-in for container images only.") }))),
          osvFreshRow,
          domEl("div", { className: "cs-ent-list" }, ...scannerNodes)
        )
      );

      const historyCard = domEl(
        "section",
        { className: "surface-card", style: "margin-top:12px" },
        domEl("div", { className: "card-head" }, domEl("div", null, domEl("h3", { className: "card-title", text: csEntT("실스캔 실행 이력 · 커밋 Diff · 커버리지 영수증", "Scan Run History · Commit Diff · Coverage Receipts") }), domEl("p", { className: "card-desc", text: csEntT("커밋 간 신규(+)/해결(-)/잔존(=) 추세와 스캐너 실행 영수증을 추적합니다.", "Tracks commit-to-commit new/fixed/persisting counts and scanner receipts.") }))),
        runs.length
          ? domEl(
              "div",
              { className: "table-wrap" },
              domEl(
                "table",
                { className: "cs-table" },
                domEl("thead", null, domEl("tr", null, domEl("th", { attrs: { scope: "col" }, text: "Run ID" }), domEl("th", { attrs: { scope: "col" }, text: csEntT("저장소 · 커밋", "Repo · Commit") }), domEl("th", { attrs: { scope: "col" }, text: csEntT("커버리지", "Coverage") }), domEl("th", { attrs: { scope: "col" }, text: csEntT("커밋 Diff", "Commit Diff") }), domEl("th", { attrs: { scope: "col" }, text: csEntT("탐지 / SBOM", "Issues / SBOM") }), domEl("th", { attrs: { scope: "col" }, text: csEntT("소요 시간", "Duration") }))),
                domEl("tbody", null, ...runRows)
              )
            )
          : mkEmptyBox(csEntT("실행된 스캔 이력 없음", "No scan runs yet"), csEntT("저장소를 선택하고 '즉시 스캔 실행'을 눌러 첫 커버리지 영수증과 SBOM을 생성하세요.", "Trigger a live scan to generate the first coverage receipt and SBOM."))
      );

      const sarifRepoInput = domEl("input", {
        type: "text",
        className: "cs-input",
        value: repos[0]?.repo_id || "fdai",
        attrs: { placeholder: csEntT("대상 저장소 ID (예: fdai)", "Target repo_id (e.g. fdai)"), "aria-label": "SARIF 대상 저장소 ID" },
      });
      const sarifShaInput = domEl("input", {
        type: "text",
        className: "cs-input",
        attrs: { placeholder: csEntT("커밋 SHA (선택)", "Commit SHA (optional)"), "aria-label": "SARIF 커밋 SHA" },
      });
      const sarifTextArea = domEl("textarea", {
        className: "cs-input ops-mono",
        style: "width:100%;min-height:84px;resize:vertical;margin-top:8px",
        attrs: {
          placeholder: csEntT(
            "fdai-code-analyzer / CodeQL / GitHub Actions CI에서 생성된 SARIF 2.1.0 JSON을 붙여넣으세요...",
            "Paste SARIF 2.1.0 JSON from fdai-code-analyzer, CodeQL, or GitHub Actions CI..."
          ),
          "aria-label": "SARIF 2.1.0 JSON",
        },
      });
      const sarifFileInput = domEl("input", {
        type: "file",
        className: "cs-input",
        attrs: { accept: ".sarif,.json", "aria-label": "SARIF 2.1.0 파일 선택" },
        on: {
          change: (ev) => {
            const file = ev.target?.files?.[0];
            if (!file) return;
            if (file.size > 2 * 1024 * 1024) {
              showToast(
                csEntT("파일 크기 초과", "File too large"),
                csEntT("SARIF 파일은 최대 2MB까지만 가져올 수 있습니다.", "SARIF payload must be <= 2MB."),
                "warn"
              );
              ev.target.value = "";
              return;
            }
            const reader = new FileReader();
            reader.onload = () => {
              sarifTextArea.value = String(reader.result || "");
            };
            reader.readAsText(file);
          },
        },
      });
      const sarifSubmitBtn = domEl("button", {
        type: "submit",
        className: "cs-btn",
        text: csEntT("SARIF 2.1.0 가져오기", "Import SARIF 2.1.0"),
      });
      const sarifForm = domEl(
        "form",
        {
          on: {
            submit: async (ev) => {
              ev.preventDefault();
              if (!isLiveDataMode()) {
                showToast(csEntT("샘플 모드 안내", "Sample mode"), csEntT("SARIF 가져오기는 라이브 모드에서 동작합니다.", "SARIF import requires Live mode."), "info");
                return;
              }
              const repoId = sarifRepoInput.value.trim();
              const sarifJson = sarifTextArea.value.trim();
              if (!repoId || !sarifJson) {
                showToast(csEntT("입력 확인", "Input required"), csEntT("저장소 ID와 SARIF 2.1.0 JSON 본문을 입력하세요.", "Enter repo_id and SARIF 2.1.0 JSON."), "warn");
                return;
              }
              if (new Blob([sarifJson]).size > 2 * 1024 * 1024) {
                showToast(csEntT("페이로드 초과", "Payload too large"), csEntT("SARIF 본문은 2MB 이하만 허용됩니다.", "SARIF payload must be <= 2MB."), "warn");
                return;
              }
              sarifSubmitBtn.disabled = true;
              try {
                const res = await fetch("/api/v1/operations/code-security/import-sarif", {
                  method: "POST",
                  headers: csEntWriteHeaders(),
                  body: JSON.stringify({
                    repo_id: repoId,
                    commit_sha: sarifShaInput.value.trim() || null,
                    sarif_json: sarifJson,
                  }),
                });
                const j = await res.json().catch(() => ({}));
                if (!res.ok) {
                  showToast(csEntT("SARIF 가져오기 실패", "SARIF import failed"), j?.message || `HTTP ${res.status}`, "danger");
                } else {
                  const d = j?.data || {};
                  showToast(
                    csEntT("SARIF 2.1.0 가져오기 완료", "SARIF 2.1.0 imported"),
                    `${d.tool_name || "SARIF"} · ${d.accepted_count ?? 0}건 수락 (${d.rejected_count ?? 0}건 거부)`,
                    "live"
                  );
                  sarifTextArea.value = "";
                  sarifFileInput.value = "";
                  await refreshCodeSecurityLive();
                }
              } catch (err) {
                showToast(csEntT("SARIF 가져오기 오류", "SARIF import error"), String(err?.message || err), "danger");
              } finally {
                sarifSubmitBtn.disabled = false;
              }
            },
          },
        },
        domEl("div", { className: "cs-ent-form-grid" }, sarifRepoInput, sarifShaInput, sarifFileInput, sarifSubmitBtn),
        sarifTextArea
      );
      const sarifCard = domEl(
        "section",
        { className: "surface-card", style: "margin-top:12px" },
        domEl(
          "div",
          { className: "card-head" },
          domEl(
            "div",
            null,
            domEl("h3", { className: "card-title", text: csEntT("외부 SARIF 2.1.0 가져오기 (CodeQL · GitHub Actions · CI)", "Import External SARIF 2.1.0 (CodeQL · GitHub Actions · CI)") }),
            domEl("p", {
              className: "card-desc",
              text: csEntT(
                "CodeQL CLI를 로컬 번들링하지 않고 외부 CI에서 생성된 표준 SARIF 2.1.0 결과를 라이선스 안전하게 통합합니다.",
                "Ingests standard SARIF 2.1.0 output from CodeQL or external CI without bundling proprietary engines."
              ),
            })
          )
        ),
        sarifForm
      );

      const imgTargetInput = domEl("input", {
        type: "text",
        className: "cs-input",
        attrs: {
          placeholder: csEntT(
            "이미지 대상 (예: myacr.azurecr.io/app:latest, docker://alpine:3.20, /path/image.tar)",
            "Image target (e.g. myacr.azurecr.io/app:latest, docker://alpine:3.20, /path/image.tar)"
          ),
          "aria-label": csEntT("컨테이너 이미지 대상", "Container image target"),
        },
      });
      const imgRepoInput = domEl("input", {
        type: "text",
        className: "cs-input",
        value: repos[0]?.repo_id || "fdai",
        attrs: { placeholder: csEntT("연결 저장소 ID", "Linked repo_id"), "aria-label": "이미지 연결 저장소 ID" },
      });
      const imgScanBtn = domEl("button", {
        type: "submit",
        className: "cs-btn cs-btn-accent",
        text: csEntT("컨테이너 이미지 심층 스캔", "Deep-Scan Container Image"),
      });
      const imgResultNote = domEl("div", { className: "ops-muted", style: "margin-top:8px" });
      const imgScanForm = domEl(
        "form",
        {
          on: {
            submit: async (ev) => {
              ev.preventDefault();
              if (!isLiveDataMode()) {
                showToast(csEntT("샘플 모드 안내", "Sample mode"), csEntT("이미지 스캔은 라이브 모드에서 동작합니다.", "Image scan requires Live mode."), "info");
                return;
              }
              const target = imgTargetInput.value.trim();
              if (!target) {
                showToast(csEntT("입력 확인", "Input required"), csEntT("ACR 참조, docker:// 이미지, 또는 로컬 OCI/Tar 경로를 입력하세요.", "Enter an ACR ref, docker:// image, or local OCI/tar path."), "warn");
                return;
              }
              imgScanBtn.disabled = true;
              imgResultNote.textContent = csEntT("레이어 포렌식 · ELF 바이너리 해부 · OSV OS 샤드 매칭 중...", "Running layer forensics, ELF dissection & OSV OS shard matching...")
                + " " + csEntT("첫 검사는 취약점 목록을 내려받느라 1~2분 더 걸립니다.", "The first scan downloads the vulnerability list and takes one or two minutes longer.");
              try {
                const res = await fetch("/api/v1/operations/code-security/scan-image", {
                  method: "POST",
                  headers: csEntWriteHeaders(),
                  body: JSON.stringify({
                    image_target: target,
                    repo_id: imgRepoInput.value.trim() || "container-image",
                  }),
                });
                const j = await res.json().catch(() => ({}));
                if (!res.ok) {
                  imgResultNote.textContent = j?.message || j?.error || `HTTP ${res.status}`;
                  showToast(csEntT("이미지 스캔 실패", "Image scan failed"), imgResultNote.textContent, "danger");
                } else {
                  const d = j?.data || {};
                  const cov = d.coverage_receipt || {};
                  const msg = csEntT(
                    `완료 (${d.duration_ms ?? 0}ms): 이슈 ${d.issues_count ?? 0}건 · 유령 시크릿 ${cov.ghost_secrets_count ?? 0}건 · 엔트리포인트 도달 CVE ${cov.entrypoint_reachable_vulns ?? 0}건 · SBOM ${d.sbom_count ?? 0}건`,
                    `Done (${d.duration_ms ?? 0}ms): ${d.issues_count ?? 0} issues · ${cov.ghost_secrets_count ?? 0} ghost secrets · ${cov.entrypoint_reachable_vulns ?? 0} entrypoint-reachable CVEs · ${d.sbom_count ?? 0} SBOM`
                  );
                  const unchecked = csEntImageScanGaps(cov);
                  imgResultNote.textContent = msg + unchecked;
                  showToast(csEntT("컨테이너 이미지 심층 스캔 완료", "Container image deep scan complete"), msg + unchecked, unchecked ? "warn" : "live");
                  await refreshCodeSecurityLive();
                }
              } catch (err) {
                imgResultNote.textContent = String(err?.message || err);
                showToast(csEntT("이미지 스캔 오류", "Image scan error"), imgResultNote.textContent, "danger");
              } finally {
                imgScanBtn.disabled = false;
              }
            },
          },
        },
        domEl("div", { className: "cs-ent-form-grid" }, imgTargetInput, imgRepoInput, imgScanBtn),
        imgResultNote
      );
      const imageScanCard = domEl(
        "section",
        { className: "surface-card", style: "margin-top:12px" },
        domEl(
          "div",
          { className: "card-head" },
          domEl(
            "div",
            null,
            domEl("h3", { className: "card-title", text: csEntT("컨테이너 이미지 심층 스캔 (OCI · Docker Tar · ACR)", "Deep Container Image Scan (OCI · Docker Tar · ACR)") }),
            domEl("p", {
              className: "card-desc",
              text: csEntT(
                "삭제 레이어 유령 시크릿, Distroless Go/Rust 정적 ELF, DT_NEEDED 엔트리포인트 도달성, 베이스 이미지 Layer Blame, SBOM 드리프트를 0-CVE Pure-Rust로 직접 분석합니다.",
                "Analyzes deleted-layer ghost secrets, Distroless Go/Rust ELF binaries, DT_NEEDED entrypoint reachability, Layer Blame, and SBOM drift with zero external CVEs."
              ),
            })
          )
        ),
        imgScanForm
      );

      rootEl.replaceChildren(grid, imageScanCard, sarifCard, historyCard);
    }

    async function fetchAndRenderSbom(queryStr) {
      csEntSbomQuery = queryStr || "";
      if (typeof window.fdaiOpsUrlSet === "function") {
        window.fdaiOpsUrlSet({ sbom_q: csEntSbomQuery || null });
      }
      if (!isLiveDataMode()) {
        renderCsEntSupplyChainView();
        return;
      }
      if (csEntSbomAbortCtrl) {
        try { csEntSbomAbortCtrl.abort(); } catch (_e) { window.__fdaiReportDiag?.("operations", _e); }
      }
      csEntSbomAbortCtrl = new AbortController();
      const seq = ++csEntSbomSeq;
      try {
        const url = `/api/v1/operations/code-security/sbom?q=${encodeURIComponent(csEntSbomQuery)}`;
        const res = await fetch(url, { headers: { Accept: "application/json" }, signal: csEntSbomAbortCtrl.signal });
        if (seq !== csEntSbomSeq) return;
        if (res.ok) {
          const j = await res.json();
          if (seq !== csEntSbomSeq) return;
          if (CS_ENTERPRISE_STATE && j?.data) {
            CS_ENTERPRISE_STATE.sbom_summary = j.data;
          }
        }
      } catch (_) {
        if (seq !== csEntSbomSeq) return;
      }
      renderCsEntSupplyChainView();
    }

    function renderCsEntSupplyChainView() {
      const rootEl = document.getElementById("csEntViewSupplyChain");
      if (!rootEl) return;
      const sbom = CS_ENTERPRISE_STATE?.sbom_summary || {};
      const imgSum = CS_ENTERPRISE_STATE?.image_security_summary || {};
      const compsList = Array.isArray(sbom.components) ? sbom.components : [];
      const exportBar = domEl(
        "div",
        { className: "cs-ent-inline-form", style: "margin-bottom:10px;display:flex;gap:8px;flex-wrap:wrap;align-items:center;max-width:100%;min-width:0;box-sizing:border-box;" },
        domEl("a", {
          className: "cs-btn",
          attrs: {
            href: "/api/v1/operations/code-security/sbom/export?format=cyclonedx",
            download: "fdai-sbom-cyclonedx.json",
            "data-action-surface": "download",
          },
          text: csEntT("CycloneDX JSON (VEX 포함) 내보내기", "Export CycloneDX JSON (with VEX)"),
        }),
        Number(sbom.count) > compsList.length
          ? domEl("span", {
              className: "cs-badge tone-neutral",
              text: csEntT(
                `패키지 ${sbom.count}개 중 먼저 볼 ${compsList.length}개 표시 · 내보내기에는 모두 포함`,
                `Showing the first ${compsList.length} of ${sbom.count} packages · the export has all of them`
              ),
            })
          : null,
        domEl("span", { className: "cs-badge tone-live", style: "max-width:100%;white-space:normal;box-sizing:border-box;", text: csEntT("NTIA SBOM 최소 필수요소", "NTIA SBOM Minimum Elements") }),
        domEl("span", { className: "cs-badge tone-live", style: "max-width:100%;white-space:normal;box-sizing:border-box;", text: csEntT("MITRE CWE 5.0 · 276 CWE · 32 프레임워크", "MITRE CWE 5.0 · 276 CWEs · 32 Frameworks") }),
        domEl("a", {
          className: "cs-badge tone-live",
          style: "max-width:100%;white-space:normal;box-sizing:border-box;",
          href: "/api/v1/operations/code-security/framework-scorecard",
          attrs: { target: "_blank", rel: "noopener noreferrer", "data-action-surface": "external" },
          text: csEntT("32대 보안 프레임워크 스코어카드 JSON", "32 Security Frameworks Scorecard JSON"),
        }),
        domEl("span", { className: "cs-badge tone-live", style: "max-width:100%;white-space:normal;box-sizing:border-box;", text: csEntT("CISA KEV · EPSS · 15 생태계", "CISA KEV · EPSS · 15 Ecosystems") }),
        domEl("span", { className: "cs-badge tone-live", style: "max-width:100%;white-space:normal;box-sizing:border-box;", text: csEntT("HOT 메타인지 · 인과 온톨로지", "HOT Metacognitive · Causal Ontology") }),
        domEl("a", {
          className: "cs-btn cs-btn-sm",
          attrs: { href: "/api/v1/operations/code-security/hot-attack-paths", target: "_blank", rel: "noopener noreferrer", "data-action-surface": "external" },
          text: csEntT("HOT 공격경로 · Min-Cut", "HOT Attack Paths · Min-Cut"),
        }),
        domEl("a", {
          className: "cs-btn cs-btn-sm",
          attrs: { href: "/api/v1/operations/code-security/hot-calibration", target: "_blank", rel: "noopener noreferrer", "data-action-surface": "external" },
          text: csEntT("HOT 캘리브레이션", "HOT Calibration"),
        }),
        domEl("a", {
          className: "cs-btn cs-btn-sm",
          attrs: { href: "/api/v1/operations/code-security/policy-gate", target: "_blank", rel: "noopener noreferrer", "data-action-surface": "external" },
          text: csEntT("정책 게이트", "Policy Gate"),
        }),
        domEl("a", {
          className: "cs-btn cs-btn-sm",
          attrs: { href: "/api/v1/operations/code-security/pipeline-readiness", target: "_blank", rel: "noopener noreferrer", "data-action-surface": "external" },
          text: csEntT("7단계 파이프라인 (108 에이전트)", "7-Stage Pipeline (108 Agents)"),
        }),
        (() => {
          const hotLiveBox = domEl("div", {
            className: "cs-inline-hot-summary",
            attrs: { "data-hot-live-box": "1", style: "width:100%;max-width:100%;min-width:0;min-height:62px;box-sizing:border-box;display:flex;flex-wrap:wrap;gap:8px;align-items:center;padding:8px 10px;border:1px solid var(--border-subtle,#2b3340);border-radius:6px;margin-top:4px;font-size:12px;" },
          },
            domEl("strong", { text: csEntT("HOT 메타인지 · 인과 공격경로 요약:", "HOT Metacognitive · Causal Paths:") }),
            domEl("span", { className: "cs-badge tone-neutral", text: csEntT("실측 불러오는 중...", "Loading live telemetry...") })
          );
          Promise.all([
            fetch("/api/v1/operations/code-security/hot-attack-paths", { credentials: "same-origin" }).then((r) => (r.ok ? r.json() : null)).catch(() => null),
            fetch("/api/v1/operations/code-security/pipeline-readiness", { credentials: "same-origin" }).then((r) => (r.ok ? r.json() : null)).catch(() => null),
          ])
            .then(([payload, pipePayload]) => {
              const d = payload && payload.data ? payload.data : null;
              if (!d || !d.calibration) return;
              const pr = pipePayload && pipePayload.data ? pipePayload.data : null;
              const lp = pr && pr.live_pipeline ? pr.live_pipeline : null;
              const cal = d.calibration;
              const jointCuts = Array.isArray(d.joint_counterfactual_bundles) ? d.joint_counterfactual_bundles : [];
              const topJoint = jointCuts.length > 0 ? jointCuts[jointCuts.length - 1] : null;
              const topCut = Array.isArray(d.min_cut_bundles) && d.min_cut_bundles.length > 0
                ? d.min_cut_bundles[d.min_cut_bundles.length - 1]
                : null;
              const gate = d.policy_gate || null;
              const dnfList = Array.isArray(d.crown_jewel_dnf_risk) ? d.crown_jewel_dnf_risk : [];
              const cjList = Array.isArray(d.crown_jewel_blast_radius) ? d.crown_jewel_blast_radius : [];
              const pathList = Array.isArray(d.attack_paths) ? d.attack_paths : [];
              const summaryRow = domEl("div", { style: "display:flex;flex-wrap:wrap;gap:8px;align-items:center;width:100%;" },
                domEl("strong", { text: csEntT("HOT 메타인지 · Pearl Rung-3 인과:", "HOT Metacognitive · Pearl Rung-3:") }),
                domEl("span", { className: "cs-badge tone-live", text: `${csEntT("점화", "Ignited")} ${cal.ignited_count}/${cal.findings_evaluated}` }),
                domEl("span", { className: "cs-badge tone-neutral", text: `ToT ${cal.tot_triggered_count} (S2:${cal.tot_resweep_executed_count || 0})` }),
                domEl("span", { className: "cs-badge tone-neutral", text: `${csEntT("하이퍼엣지", "Hyperedges")} ${cal.hyperedges_evaluated || 0}` }),
                domEl("span", { className: `cs-badge tone-${cal.toxic_chained_paths_count > 0 ? "danger" : "neutral"}`, text: `${csEntT("연쇄 Toxic P0", "Toxic P0 Paths")} ${cal.toxic_chained_paths_count}` }),
                domEl("span", { className: "cs-badge tone-neutral", text: Number(cal.settled_tickets_count) > 0 && Number.isFinite(cal.rolling_brier_ema) ? `Brier ${cal.rolling_brier_ema.toFixed(3)} (${csEntT("판정 결과", "Settled findings")} ${cal.settled_tickets_count})` : csEntT("Brier 미측정 (판정 결과 없음)", "Brier not measured (no settled findings)") }),
                domEl("span", { className: "cs-badge tone-neutral", text: `${csEntT("온톨로지", "Ontology")} ${cal.ontology_nodes_indexed}N/${cal.ontology_edges_indexed}E` }),
                gate ? domEl("span", { className: `cs-badge tone-${gate.verdict === "block" ? "danger" : (gate.verdict === "hil_required" ? "sre" : "live")}`, text: `${csEntT("게이트", "Gate")}: ${gate.verdict}` }) : null,
                topJoint
                  ? domEl("span", { className: "cs-badge tone-live", text: `Joint Rung-3 k=${topJoint.k}: -${Number(topJoint.joint_reduction_pct || 0).toFixed(1)}% (Noisy-OR -${Number(topJoint.noisy_or_joint_reduction_pct || 0).toFixed(1)}%)` })
                  : (topCut
                      ? domEl("span", { className: "cs-badge tone-live", text: `Min-Cut k=${topCut.k}: -${Number(topCut.combined_risk_reduction_pct || 0).toFixed(1)}% (${topCut.total_paths_severed}/${topCut.total_paths})` })
                      : domEl("span", { className: "cs-badge tone-neutral", text: csEntT("크라운주얼 공격경로 0건", "0 Crown-Jewel Paths") })),
                cal.topology_stale
                  ? domEl("span", { className: "cs-badge tone-sre", text: `${csEntT("토폴로지 경과", "Topology Stale")}: ${cal.topology_freshness_seconds || 0}s` })
                  : null,
                String(cal.topology_source || "").endsWith("_truncated")
                  ? domEl("span", { className: "cs-badge tone-sre", text: csEntT("리소스가 많아 일부 경로만 계산", "Partial paths: too many resources") })
                  : null,
                dnfList.length > 0
                  ? (() => {
                      const topAttr = Array.isArray(dnfList[0].precondition_attributions) && dnfList[0].precondition_attributions.length > 0
                        ? dnfList[0].precondition_attributions[0]
                        : null;
                      const shapTxt = topAttr && typeof topAttr.exact_shapley_value === "number"
                        ? ` · φ=${Number(topAttr.exact_shapley_value).toFixed(3)}`
                        : "";
                      return domEl("span", { className: "cs-badge tone-neutral", text: `DNF ${Number((dnfList[0].dnf_compromise_probability || 0) * 100).toFixed(1)}% (${dnfList[0].dominant_precondition_kind || "-"}${shapTxt})` });
                    })()
                  : null
              );
              const detailNodes = [summaryRow];
              if (cjList.length > 0 || pathList.length > 0) {
                const cjChips = cjList.slice(0, 4).map((cj) =>
                  domEl("span", {
                    className: `cs-badge tone-${cj.toxic_p0_paths > 0 ? "danger" : "neutral"}`,
                    text: `${csEntT("크라운주얼", "Crown Jewel")}: ${cj.crown_jewel_name} (${cj.total_attack_paths} ${csEntT("경로", "paths")} · ${csEntT("최단", "min")} ${cj.min_hop_distance}-hop · ${csEntT("미확정 통제", "uncertain controls")} ${cj.uncertain_controls_count})`,
                  })
                );
                const topAction = topCut && Array.isArray(topCut.actions) && topCut.actions.length > 0
                  ? domEl("span", { className: "cs-badge tone-neutral", text: `${csEntT("권장 절단", "Recommended Cut")}: ${topCut.actions[0]}` })
                  : null;
                const topControlRem = Array.isArray(d.counterfactual_remediations)
                  ? d.counterfactual_remediations.find((r) => r && r.action_kind === "enable_defensive_control")
                  : null;
                const ctrlChip = topControlRem
                  ? domEl("span", { className: "cs-badge tone-neutral", text: `${csEntT("통제 활성화", "Enable Control")}: ${topControlRem.target_node} (-${Number(topControlRem.risk_reduction_pct || 0).toFixed(1)}%)` })
                  : null;
                detailNodes.push(
                  domEl("div", { style: "display:flex;flex-wrap:wrap;gap:6px;align-items:center;width:100%;margin-top:4px;" }, ...cjChips, ...(topAction ? [topAction] : []), ...(ctrlChip ? [ctrlChip] : []))
                );
              }
              if (pr && lp) {
                const abVerdict = String(lp.stage7_ab_verdict || "not_measured");
                const abText = abVerdict === "not_measured" || !Number.isFinite(lp.stage7_brier_delta)
                  ? csEntT("미측정", "not measured")
                  : `${abVerdict} (ΔBrier ${lp.stage7_brier_delta.toFixed(3)})`;
                const abTone = abVerdict === "promote_challenger_shadow" ? "live" : (abVerdict === "rollback_to_champion" ? "sre" : "neutral");
                detailNodes.push(
                  domEl(
                    "div",
                    { "data-pipeline-live-row": "1", style: "display:flex;flex-wrap:wrap;gap:6px;align-items:center;width:100%;margin-top:4px;" },
                    domEl("strong", { text: csEntT("7단계 파이프라인 실측:", "7-Stage Pipeline Live:") }),
                    domEl("span", { className: "cs-badge tone-neutral", text: `${csEntT("DB 탐지 입력", "DB Findings Fed")} ${pr.findings_hints_fed ?? 0}` }),
                    domEl("span", { className: "cs-badge tone-neutral", text: `${csEntT("특화 에이전트", "Specialists")} ${pr.specialist_auditors_total ?? 0}` }),
                    domEl("span", { className: "cs-badge tone-neutral", text: `${csEntT("Stage2 배정", "S2 Dispatches")} ${lp.stage2_dispatches_scheduled ?? 0}` }),
                    domEl("span", { className: "cs-badge tone-neutral", text: `${csEntT("Stage3 토론/FP기각", "S3 Debate/FP")} ${lp.stage3_verdicts_evaluated ?? 0}/${lp.stage3_refuted_false_positives ?? 0}` }),
                    domEl("span", { className: "cs-badge tone-neutral", style: "max-width:100%;white-space:normal;box-sizing:border-box;", text: `${csEntT("Stage4 패치클러스터", "S4 Clusters")} ${lp.stage4_output_clusters ?? 0} (-${Number(lp.stage4_compression_ratio_pct || 0).toFixed(0)}%)` }),
                    domEl("span", { className: "cs-badge tone-live", style: "max-width:100%;white-space:normal;box-sizing:border-box;", text: `${csEntT("Proof/Ullah", "Proof/Ullah")} ${lp.ullah_gate_passed_count ?? 0}/${lp.proof_contracts_emitted ?? 0}` }),
                    domEl("span", { className: "cs-badge tone-neutral", style: "max-width:100%;white-space:normal;box-sizing:border-box;", text: `${csEntT("온톨로지 증류", "Ontology Distilled")} ${lp.ontology_entities_distilled ?? 0}` }),
                    lp.multilayer_rung3_top_action
                      ? domEl("span", { className: "cs-badge tone-live", style: "max-width:100%;white-space:normal;box-sizing:border-box;", text: `${csEntT("Rung-3 최우선", "Rung-3 Top")}: ${lp.multilayer_rung3_top_action}` })
                      : null,
                    domEl("span", { className: `cs-badge tone-${abTone}`, style: "max-width:100%;white-space:normal;box-sizing:border-box;", text: `${csEntT("Stage7 A/B", "S7 A/B")}: ${abText}` })
                  )
                );
              }
              hotLiveBox.replaceChildren(...detailNodes);
            })
            .catch((_e) => { window.__fdaiReportDiag?.("operations", _e); });
          return hotLiveBox;
        })(),
        domEl("a", {
          className: "cs-btn cs-btn-sm",
          attrs: { href: "/api/v1/operations/code-security/sbom/export?format=cyclonedx", target: "_blank", rel: "noopener noreferrer", "data-action-surface": "external" },
          text: csEntT("서버 CycloneDX 1.5", "Server CycloneDX 1.5"),
        }),
        domEl("a", {
          className: "cs-btn cs-btn-sm",
          attrs: { href: "/api/v1/operations/code-security/sbom/export?format=spdx", target: "_blank", rel: "noopener noreferrer", "data-action-surface": "external" },
          text: csEntT("서버 SPDX 2.3", "Server SPDX 2.3"),
        }),
        domEl("a", {
          className: "cs-btn cs-btn-sm",
          attrs: { href: "/api/v1/operations/code-security/compliance-summary", target: "_blank", rel: "noopener noreferrer", "data-action-surface": "external" },
          text: csEntT("OWASP·CWE 컴플라이언스 JSON", "Compliance Summary JSON"),
        }),
        domEl("span", {
          className: `cs-badge tone-${(imgSum.ghost_secrets_total || 0) > 0 ? "danger" : "neutral"}`,
          text: `${csEntT("유령 시크릿", "Ghost Secrets")} ${imgSum.ghost_secrets_total ?? 0}`,
        }),
        domEl("span", {
          className: "cs-badge tone-neutral",
          text: `${csEntT("이미지 엔트리포인트 도달 CVE", "Image Entrypoint Reachable")} ${imgSum.entrypoint_reachable_total ?? 0}`,
        }),
        domEl("span", {
          className: "cs-badge tone-neutral",
          text: `${csEntT("베이스 이미지 Fix Group", "Base-Image Fix Groups")} ${imgSum.base_image_fix_groups_count ?? 0}`,
        })
      );
      const wb = window.fdaiCodeSecurityUI?.supplyChainWorkbench;
      if (typeof wb === "function") {
        // Keep CycloneDX 1.5 JSON export & server blast-radius query wired through shared component.
        const panel = wb(sbom, {
          query: csEntSbomQuery,
          pageSize: 25,
          onSearch: (q) => fetchAndRenderSbom(q),
          onInspectCve: (cveId, comp) => {
            switchCsEntTab("issues");
            const searchEl = document.getElementById("csSearchInput");
            if (searchEl) {
              searchEl.value = cveId || comp?.name || "";
              searchEl.dispatchEvent(new Event("input", { bubbles: true }));
              searchEl.focus({ preventScroll: true });
            }
          },
        });
        rootEl.replaceChildren(exportBar, panel);
        return;
      }

      // Minimal fallback if shared workbench bundle is unavailable (preserves CycloneDX 1.5 JSON contract).
      const comps = Array.isArray(sbom.components) ? sbom.components : [];
      rootEl.replaceChildren(
        mkEmptyBox(
          csEntT("공급망 SBOM (CycloneDX 1.5 JSON)", "Supply Chain SBOM (CycloneDX 1.5 JSON)"),
          csEntT(`수집된 컴포넌트 ${comps.length}건 · 공유 UI 컴포넌트 로드 중입니다.`, `${comps.length} components collected.`)
        )
      );
    }

    async function requestRemediationPackAction(groupId, repoId, issueIds, mode, providerId, triggerBtn) {
      if (!isLiveDataMode()) {
        showToast(csEntT("라이브 모드에서만 수정 팩과 정책 게이트를 실행할 수 있습니다.", "Switch to Live mode to generate remediation packs."));
        return;
      }
      const ok = await confirmOpsAction({
        button: triggerBtn,
        target: `${groupId}${providerId ? ` → ${providerId}` : ""}`,
        impact: mode === "export"
          ? csEntT(
              `[${groupId}] 수정 팩을 외부 코딩 에이전트(${providerId || "미지정"})로 내보내기 정책 게이트를 검증합니다(미승인 제공자는 Fail-Closed 차단).`,
              `Evaluate fail-closed export gate for [${groupId}] remediation pack to provider (${providerId || "none"}).`
            )
          : csEntT(
              `[${groupId}] Fix Group의 사전 검증 (Dry-Run) 수정 팩과 7대 안전장치 패치 PR 초안을 생성합니다.`,
              `Generate dry-run remediation pack and 7-safeguard patch PR draft for [${groupId}].`
            ),
        liveOnly: true,
      });
      if (!ok) return;
      if (triggerBtn) triggerBtn.disabled = true;
      try {
        const res = await fetch(`/api/v1/operations/code-security/fix-groups/${encodeURIComponent(groupId)}/remediation-pack`, {
          method: "POST",
          headers: csEntWriteHeaders(),
          body: JSON.stringify({
            repo_id: repoId || "",
            provider_id: providerId || null,
            mode,
            issue_ids: Array.isArray(issueIds) ? issueIds : [],
            changed_paths: [],
          }),
        });
        const j = await res.json().catch(() => ({}));
        const d = j?.data || {};
        if (res.status === 403) {
          showToast(
            csEntT(
              `Fail-Closed 정책 차단(403): ${d.deny_reason || "승인된 외부 코딩 에이전트 목록이 비어 있습니다."}`,
              `Fail-Closed Gate Blocked (403): ${d.deny_reason || "Approved provider allowlist is empty."}`
            )
          );
          await refreshCodeSecurityLive();
          return;
        }
        if (!res.ok) {
          showToast(j?.message || csEntT("수정 팩 생성 실패", "Remediation pack failed"));
          return;
        }
        showToast(
          csEntT(
            `수정 팩 [${d.pack_id || groupId}] 생성 완료 (다이제스트 ${String(d.pack_digest || "").slice(0, 10)} · 재스캔 검증 필수)`,
            `Created pack [${d.pack_id || groupId}] (digest ${String(d.pack_digest || "").slice(0, 10)} · rescan required)`
          )
        );
        await refreshCodeSecurityLive();
      } finally {
        if (triggerBtn) triggerBtn.disabled = false;
      }
    }

    function renderCsEntGovernanceView() {
      const rootEl = document.getElementById("csEntViewGovernance");
      if (!rootEl) return;
      const ent = CS_ENTERPRISE_STATE || {};
      const pol = ent.policy || {};
      const provPol = ent.provider_export_policy || {};
      const groups = Array.isArray(ent.fix_groups) ? ent.fix_groups : [];
      const packs = Array.isArray(ent.remediation_packs) ? ent.remediation_packs : [];
      const sla = ent.sla_summary || {};

      // 1. PR Gate & SLA Policy Card
      const modeSel = domEl(
        "select",
        { className: "cs-select", attrs: { "aria-label": "PR 게이트 모드" } },
        domEl("option", { attrs: { value: "shadow", ...(String(pol.pr_gate_mode || "shadow") === "shadow" ? { selected: "selected" } : {}) }, text: csEntT("감시 전용 · Shadow (PR 코멘트 권고)", "Shadow Mode (PR Advisory Comment)") }),
        domEl("option", { attrs: { value: "enforce", ...(String(pol.pr_gate_mode || "") === "enforce" ? { selected: "selected" } : {}) }, text: csEntT("적용 · Enforce (신규 P0/KEV/시크릿 차단)", "Enforce Mode (Block New P0/KEV/Secrets)") })
      );
      const savePolBtn = domEl("button", { type: "submit", className: "cs-btn cs-btn-accent", text: csEntT("정책 저장", "Save Policy") });
      const polForm = domEl(
        "form",
        {
          className: "cs-ent-inline-form",
          on: {
            submit: async (ev) => {
              ev.preventDefault();
              if (!isLiveDataMode()) {
                showToast(csEntT("라이브 모드에서 정책을 변경할 수 있습니다.", "Switch to Live mode to update policy."));
                return;
              }
              const ok = await confirmOpsAction({
                button: savePolBtn,
                target: `code_security_policy (${modeSel.value})`,
                impact: csEntT(
                  `PR 게이트 정책을 '${modeSel.value}' 모드로 저장합니다.`,
                  `Save PR Gate policy mode as '${modeSel.value}'.`
                ),
                liveOnly: true,
              });
              if (!ok) return;
              savePolBtn.disabled = true;
              try {
                const res = await fetch("/api/v1/operations/code-security/policy", {
                  method: "POST",
                  headers: csEntWriteHeaders(),
                  body: JSON.stringify({
                    pr_gate_mode: modeSel.value,
                    block_on_p0: true,
                    block_on_kev: true,
                    block_on_active_secret: true,
                    block_on_forbidden_license: true,
                    updated_by: "console-operator",
                  }),
                });
                if (res.ok) {
                  showToast(csEntT(`PR 게이트 정책이 '${modeSel.value}' 모드로 저장되었습니다.`, `Saved PR Gate policy: ${modeSel.value}`));
                  await refreshCodeSecurityLive();
                } else {
                  showToast(csEntT("정책 저장 실패", "Failed to save policy"));
                }
              } finally {
                savePolBtn.disabled = false;
              }
            },
          },
        },
        modeSel,
        savePolBtn
      );

      const polCard = domEl(
        "section",
        { className: "surface-card" },
        domEl("div", { className: "card-head" }, domEl("div", null, domEl("h3", { className: "card-title", text: csEntT("PR 게이트 · SLA · 외부 Export 정책", "PR Gate · SLA · Export Gate Policy") }), domEl("p", { className: "card-desc", text: csEntT("외부 코딩 에이전트 내보내기는 허용 목록이 비어 있으면 Fail-Closed로 차단됩니다.", "External coding-agent export fails closed whenever the approved provider allowlist is empty.") }))),
        polForm,
        mkKvGrid([
          [csEntT("SLA 기준 (P0/P1/P2/P3)", "SLA Windows (P0/P1/P2/P3)"), `${pol.sla_p0_days ?? 3}d / ${pol.sla_p1_days ?? 14}d / ${pol.sla_p2_days ?? 30}d / ${pol.sla_p3_days ?? 90}d`],
          [csEntT("억제 / 만료 임박(7일) / 자동 재개방", "Suppressed / Expiring 7d / Auto-Reopened"), `${sla.suppressed_count ?? 0} / ${sla.expiring_soon_7d ?? 0} / ${sla.expired_reopened_count ?? 0}`],
          [csEntT("외부 코딩 에이전트 Export 게이트", "Provider Export Gate"), provPol.fail_closed ? csEntT("Fail-Closed 차단 (승인 제공자 0개)", "Fail-Closed Blocked (0 approved providers)") : `${(provPol.approved_providers || []).join(", ")}`],
          [csEntT("금지 라이선스 목록", "Forbidden Licenses"), Array.isArray(pol.forbidden_licenses) ? pol.forbidden_licenses.join(", ") : "AGPL-3.0, GPL-3.0, SSPL-1.0"],
        ])
      );

      function openGovRowInspector(rowEl, opts) {
        const insp = document.getElementById("csInspectorPane");
        if (!insp) return;
        const tbody = rowEl?.closest("tbody");
        if (tbody) {
          tbody.querySelectorAll("tr").forEach((r) => {
            const on = r === rowEl;
            r.classList.toggle("row-active", on);
            r.setAttribute("aria-selected", String(on));
          });
        }
        const head = domEl(
          "div",
          { className: "card-head" },
          domEl(
            "div",
            null,
            domEl("h3", { className: "card-title", text: opts.title }),
            opts.subtitle ? domEl("p", { className: "card-desc ops-mono insp-kv-wrap", attrs: { "data-ut-tip": opts.subtitleFull || opts.subtitle }, text: opts.subtitle }) : null
          ),
          opts.badgeLabel ? mkBadge(opts.badgeTone || "neutral", opts.badgeLabel, true) : null
        );
        const bodyNodes = [head];
        if (opts.summary) bodyNodes.push(opsSummarySection(...[opts.summary].flat()));
        if (Array.isArray(opts.kvPairs) && opts.kvPairs.length) bodyNodes.push(mkKvGrid(opts.kvPairs.filter(Boolean)));
        if (Array.isArray(opts.extraNodes)) bodyNodes.push(...opts.extraNodes.filter(Boolean));
        if (Array.isArray(opts.techRows) && opts.techRows.length) bodyNodes.push(mkTechDetails(opts.techRows));
        replaceInspectorBody(insp, ...bodyNodes);
        openInlineInspectorPane(insp, rowEl, { userGesture: true });
      }

      // 2. Fix Groups Card
      const fgRows = groups.slice(0, 20).map((g) => {
        const draftBtn = domEl("button", {
          type: "button",
          className: "cs-btn cs-btn-sm",
          text: csEntT("모의 수정 팩", "Dry-Run Pack"),
          attrs: { "aria-label": `${g.group_id || g.title || "그룹"} ${csEntT("모의 수정 팩", "Dry-Run Pack")}` },
          on: {
            click: (ev) => {
              ev.stopPropagation();
              requestRemediationPackAction(g.group_id, "", g.issue_ids, "shadow_draft", null, ev.currentTarget);
            },
          },
        });
        const expBtn = domEl("button", {
          type: "button",
          className: "cs-btn cs-btn-sm",
          attrs: { "data-action-surface": "none" },
          text: csEntT("외부 Export 테스트", "Test Export Gate"),
          on: {
            click: (ev) => {
              ev.stopPropagation();
              requestRemediationPackAction(g.group_id, "", g.issue_ids, "export", "github-copilot", ev.currentTarget);
            },
          },
        });
        const openFgDetail = (rowEl) => {
          const prio = String(g.highest_priority || "P2");
          const prioTone = prio === "P0" ? "sec" : prio === "P1" ? "sre" : "neutral";
          const issueIds = Array.isArray(g.issue_ids) ? g.issue_ids : [];
          const groupCount = Number(g.issue_count ?? issueIds.length) || 0;
          const groupWeakness = window.fdaiCodeSecurityUI?.localizeWeakness?.(g.weakness_class, "") || g.weakness_class || csEntT("보안 문제", "Security finding");
          const inspDraftBtn = domEl("button", {
            type: "button",
            className: "cs-btn cs-btn-sm cs-btn-accent",
            text: csEntT("모의 수정 팩 생성", "Create Dry-Run Pack"),
            on: { click: (ev) => requestRemediationPackAction(g.group_id, "", issueIds, "shadow_draft", null, ev.currentTarget) },
          });
          const inspExpBtn = domEl("button", {
            type: "button",
            className: "cs-btn cs-btn-sm",
            attrs: { "data-action-surface": "none" },
            text: csEntT("외부 전송 허용 여부 확인", "Check whether export is allowed"),
            on: { click: (ev) => requestRemediationPackAction(g.group_id, "", issueIds, "export", "github-copilot", ev.currentTarget) },
          });
          const jumpBtn = issueIds.length
            ? domEl("button", {
                type: "button",
                className: "cs-btn cs-btn-sm",
                attrs: { "data-action-surface": "sidebar" },
                text: csEntT("첫 번째 문제 보기", "Open the first finding"),
                on: {
                  click: () => {
                    switchCsEntTab("issues");
                    if (typeof selectCodeSecurityRow === "function") {
                      selectCodeSecurityRow(issueIds[0], null, true);
                    }
                  },
                },
              })
            : null;
          openGovRowInspector(rowEl, {
            title: [groupWeakness, g.fix_site].filter(Boolean).join(" · "),
            subtitle: "",
            badgeTone: prioTone,
            badgeLabel: `${prio} · ${groupCount}${csEntT("건", groupCount === 1 ? " issue" : " issues")}`,
            summary: csEntT(
              `같은 위치에서 고칠 문제 ${groupCount}건을 묶었습니다. 한 번에 확인하고 고치세요.`,
              `${groupCount} ${groupCount === 1 ? "finding is" : "findings are"} grouped by the place to fix. Review and fix them together.`
            ),
            kvPairs: [
              g.fix_site ? [csEntT("고칠 위치", "Where to fix"), g.fix_site] : null,
              [csEntT("문제 유형", "Type of problem"), groupWeakness],
            ],
            techRows: [
              [csEntT("수정 그룹 ID", "Fix group ID"), g.group_id || "-"],
              issueIds.length ? [csEntT("포함된 문제 ID", "Finding IDs"), issueIds.slice(0, 8).join(", ") + (issueIds.length > 8 ? ` (+${issueIds.length - 8})` : "")] : null,
            ].filter(Boolean),
            extraNodes: [
              domEl("div", { className: "toolbar-inline", style: "flex-wrap:wrap;gap:6px;margin-top:8px" }, inspDraftBtn, inspExpBtn, jumpBtn),
            ],
          });
        };
        return domEl(
          "tr",
          {
            style: "cursor:pointer",
            attrs: { tabindex: "0", "aria-selected": "false", "data-cs-fg-id": g.group_id || "" },
            on: {
              click: (ev) => {
                if (ev.target instanceof Element && ev.target.closest("button,a,input,select")) return;
                openFgDetail(ev.currentTarget);
              },
              keydown: (ev) => {
                if (ev.key === "Enter" || ev.key === " ") {
                  ev.preventDefault();
                  openFgDetail(ev.currentTarget);
                }
              },
            },
          },
          domEl("td", { className: "ops-mono cell-strong", text: g.group_id }),
          domEl("td", { text: g.highest_priority || "P2" }),
          domEl("td", null, domEl("div", { className: "cell-strong", text: g.weakness_class }), domEl("div", { className: "ops-muted ops-mono", text: g.fix_site })),
          domEl("td", { text: `${g.issue_count ?? 0}` }),
          domEl("td", null, domEl("div", { className: "toolbar-inline" }, draftBtn, expBtn))
        );
      });

      const fgCard = domEl(
        "section",
        { className: "surface-card", style: "margin-top:12px" },
        domEl("div", { className: "card-head" }, domEl("div", null, domEl("h3", { className: "card-title", text: csEntT("수정 그룹 (Fix Groups) · 서명 수정 팩", "Fix Groups · Signed Remediation Packs") }), domEl("p", { className: "card-desc", text: csEntT("동일 근본원인·수정 지점 이슈를 한 번에 묶어 7대 안전장치 기반으로 패치를 준비합니다.", "Clusters issues by root cause and fix site for safe 7-safeguard remediation packs.") }))),
        groups.length
          ? domEl(
              "div",
              { className: "table-wrap" },
              domEl(
                "table",
                { className: "cs-table" },
                domEl("thead", null, domEl("tr", null, domEl("th", { attrs: { scope: "col" }, text: "Group" }), domEl("th", { attrs: { scope: "col" }, text: csEntT("최고 우선순위", "Priority") }), domEl("th", { attrs: { scope: "col" }, text: csEntT("약점 분류 · 수정 지점", "Weakness · Fix Site") }), domEl("th", { attrs: { scope: "col" }, text: csEntT("이슈 수", "Issues") }), domEl("th", { attrs: { scope: "col" }, text: csEntT("작업", "Actions") }))),
                domEl("tbody", null, ...fgRows)
              )
            )
          : mkEmptyBox(csEntT("수정 그룹 없음", "No fix groups"), csEntT("탐지된 취약점이 있으면 자동으로 Fix Group이 생성됩니다.", "Fix groups are computed automatically from detected issues."))
      );

      // 3. Remediation Pack Audit Receipts
      const packRows = packs.slice(0, 15).map((p) => {
        const openPackDetail = (rowEl) => {
          openGovRowInspector(rowEl, {
            title: csEntT("수정 팩 생성 기록", "Remediation pack record"),
            subtitle: "",
            badgeTone: p.mode === "export_blocked" ? "sec" : "live",
            badgeLabel: csEntPackModeLabel(p.mode),
            summary: p.mode === "export_blocked"
              ? csEntT("외부로 보내는 것이 정책에 따라 차단되었습니다.", "Policy blocked sending this pack outside.")
              : csEntT("수정안을 묶어 서명한 기록입니다.", "This is the record of a signed set of proposed fixes."),
            kvPairs: [
              p.actor_oid ? [csEntT("요청한 사람", "Requested by"), p.actor_oid] : null,
              p.created_at ? [csEntT("생성 시각", "Created at"), formatEventClockWithDate(p.created_at)] : null,
            ],
            techRows: [
              [csEntT("수정 팩 ID", "Pack ID"), p.pack_id || "-"],
              [csEntT("수정 그룹 ID", "Fix group ID"), p.group_id || "-"],
              [csEntT("서명 다이제스트", "Pack digest"), String(p.pack_digest || "-")],
            ],
          });
        };
        return domEl(
          "tr",
          {
            style: "cursor:pointer",
            attrs: { tabindex: "0", "aria-selected": "false", "data-cs-pack-id": p.pack_id || "" },
            on: {
              click: (ev) => openPackDetail(ev.currentTarget),
              keydown: (ev) => {
                if (ev.key === "Enter" || ev.key === " ") {
                  ev.preventDefault();
                  openPackDetail(ev.currentTarget);
                }
              },
            },
          },
          domEl("td", { className: "ops-mono", text: p.pack_id }),
          domEl("td", { className: "ops-mono", text: p.group_id }),
          domEl("td", null, domEl("span", { className: `cs-badge tone-${p.mode === "export_blocked" ? "danger" : "live"}`, text: csEntPackModeLabel(p.mode) })),
          domEl("td", { className: "ops-mono", attrs: p.pack_digest ? { "data-ut-tip": String(p.pack_digest) } : undefined, text: String(p.pack_digest || "").slice(0, 18) }),
          domEl("td", { text: p.actor_oid || "-" }),
          domEl("td", { className: "ops-mono", text: p.created_at ? shortWhen(p.created_at) : "-" })
        );
      });
      const packCard = domEl(
        "section",
        { className: "surface-card", style: "margin-top:12px" },
        domEl("div", { className: "card-head" }, domEl("div", null, domEl("h3", { className: "card-title", text: csEntT("수정 팩 · 패치 PR 안전장치 영수증", "Remediation Pack & Patch PR Receipts") }))),
        packs.length
          ? domEl(
              "div",
              { className: "table-wrap" },
              domEl(
                "table",
                { className: "cs-table" },
                domEl("thead", null, domEl("tr", null, domEl("th", { attrs: { scope: "col" }, text: "Pack ID" }), domEl("th", { attrs: { scope: "col" }, text: "Group" }), domEl("th", { attrs: { scope: "col" }, text: csEntT("상태", "Mode") }), domEl("th", { attrs: { scope: "col" }, text: "Digest" }), domEl("th", { attrs: { scope: "col" }, text: csEntT("요청한 사람", "Requested by") }), domEl("th", { attrs: { scope: "col" }, text: csEntT("시각", "Time") }))),
                domEl("tbody", null, ...packRows)
              )
            )
          : mkEmptyBox(csEntT("생성된 수정 팩 없음", "No remediation packs yet"), csEntT("위 Fix Group에서 모의 수정 팩이나 외부 Export 게이트를 실행하면 감사 영수증이 기록됩니다.", "Generate a remediation pack above to record audited receipts."))
      );

      rootEl.replaceChildren(polCard, fgCard, packCard);
    }

    function csEntParseWorkloadEntry(raw) {
      const s = String(raw || "").trim();
      const m = s.match(/^(.+?)\s*\(([^()]+)\)\s*$/);
      const name = (m ? m[1] : s).trim();
      const rawType = (m ? m[2] : "").trim();
      const shortType = (() => {
        const low = rawType.toLowerCase();
        if (!low) return csEntT("리소스", "Resource");
        if (low.includes("container-app") || low.includes("containerapps")) return csEntT("컨테이너 앱", "Container App");
        if (low.includes("containergroups") || low.includes("container-instance")) return csEntT("컨테이너 인스턴스", "Container Instance");
        if (low.includes("kubernetes-cluster") || low.includes("managedclusters") || low === "compute.aks") return csEntT("AKS 클러스터", "AKS Cluster");
        if (low.includes("node-pool") || low.includes("agentpool")) return csEntT("AKS 노드 풀", "AKS Node Pool");
        if (low.includes("vm-scale-set") || low.includes("vmss")) return csEntT("VM 확장 집합", "VMSS");
        if (low.includes("compute.vm") || low.includes("virtualmachines")) return csEntT("가상 머신", "VM");
        if (low.includes("registry") || low.includes("acr")) return csEntT("컨테이너 레지스트리", "ACR");
        if (low.includes("postgres")) return "PostgreSQL";
        if (low.includes("storage")) return csEntT("스토리지", "Storage");
        if (low.includes("gateway") || low.includes("frontdoor")) return csEntT("게이트웨이 · WAF", "Gateway · WAF");
        if (low.includes("web")) return csEntT("웹 앱", "Web App");
        return typeof hRes === "function" ? hRes(rawType) : rawType;
      })();
      return { name, rawType, shortType };
    }

    function csEntGuardLabel(rawGuard) {
      const g = String(rawGuard || "").trim();
      const low = g.toLowerCase();
      if (low === "unless:waf_active_protection") return csEntT("WAF 활성 보호", "WAF Active Protection");
      if (low === "unless:private_vnet_isolated") return csEntT("사설 VNet 격리", "Private VNet Isolated");
      if (low === "unless:not_deployed_in_observed_ontology") return csEntT("배포된 곳을 찾지 못함", "No deployment found");
      return g.replace(/^unless:/i, "");
    }

    // Inspector Enterprise Extension Cards (Runtime Reachability + Triage/TTL + Fix Group Pack)
    window.fdaiBuildCsEnterpriseInspectorCards = function fdaiBuildCsEnterpriseInspectorCards(cur) {
      if (!cur) return [];
      const reach = cur.reachability || {};
      const reachLabel = csEntReachLabel(reach.exposure_label);
      const reachTone = csEntReachTone(reach.exposure_label);
      const rawWorkloads = Array.isArray(reach.matched_workloads)
        ? reach.matched_workloads.filter((w) => String(w || "").trim())
        : [];
      const parsedWorkloads = rawWorkloads.map(csEntParseWorkloadEntry);
      const rawGuards = Array.isArray(reach.unless_guards)
        ? reach.unless_guards.filter((g) => String(g || "").trim())
        : [];

      // Full-width Section 1: Deployed Azure Workloads (top 4 chips + expand/collapse toggle)
      const INITIAL_WL_COUNT = 4;
      let wlExpanded = false;
      const wlChipsWrap = domEl("div", { className: "cs-wl-list" });
      const mkWlChip = (wl) => {
        const icoSrc = typeof iconForResourceType === "function"
          ? iconForResourceType(wl.rawType || "", wl.name || "")
          : (typeof window.fdaiResolveAzureIcon === "function"
            ? window.fdaiResolveAzureIcon(wl.rawType || "", wl.name || "")
            : "/azure-icons/container-apps.svg");
        return domEl(
          "a",
          {
            className: "cs-wl-chip",
            href: buildPanelItemUrl("ontology", wl.name),
            attrs: {
              title: `${wl.name}${wl.rawType ? ` (${wl.rawType})` : ""}`,
              "data-ut-tip": `${wl.name}${wl.rawType ? ` (${wl.rawType})` : ""}`,
            },
          },
          domEl("img", { className: "cs-wl-chip-icon", attrs: { src: icoSrc, alt: "" } }),
          domEl("span", { className: "cs-wl-chip-name ops-mono", text: wl.name }),
          domEl("span", { className: "cs-wl-chip-type", text: wl.shortType })
        );
      };
      const wlToggleBtn = parsedWorkloads.length > INITIAL_WL_COUNT
        ? domEl("button", {
            type: "button",
            className: "cs-btn cs-btn-sm cs-wl-toggle-btn",
            attrs: { "aria-expanded": "false", "data-no-float-open": "true" },
            text: `+ ${parsedWorkloads.length - INITIAL_WL_COUNT}${csEntT("개 더 보기", " more")}`,
          })
        : null;
      const renderWlChips = () => {
        if (!parsedWorkloads.length) {
          wlChipsWrap.replaceChildren(
            domEl("div", {
              className: "cs-guard-empty",
              text: csEntT("이 코드를 쓰는 배포된 리소스를 찾지 못했습니다", "No deployed resource using this code was found"),
            })
          );
          return;
        }
        const visible = wlExpanded ? parsedWorkloads : parsedWorkloads.slice(0, INITIAL_WL_COUNT);
        wlChipsWrap.replaceChildren(...visible.map(mkWlChip));
        if (wlToggleBtn) {
          wlToggleBtn.setAttribute("aria-expanded", String(wlExpanded));
          wlToggleBtn.textContent = wlExpanded
            ? csEntT("접기", "Collapse")
            : `+ ${parsedWorkloads.length - INITIAL_WL_COUNT}${csEntT("개 더 보기", " more")}`;
        }
      };
      if (wlToggleBtn) {
        wlToggleBtn.addEventListener("click", (ev) => {
          ev.stopPropagation();
          wlExpanded = !wlExpanded;
          renderWlChips();
        });
      }
      renderWlChips();

      const wlSection = domEl(
        "div",
        { className: "cs-reach-section" },
        domEl(
          "div",
          { className: "cs-reach-sec-head" },
          domEl("span", {
            className: "cs-reach-sec-lbl",
            text: `${csEntT("배포된 Azure 워크로드", "Deployed Azure Workloads")} (${parsedWorkloads.length}${csEntT("개", "")})`,
          }),
          wlToggleBtn
        ),
        wlChipsWrap
      );

      // Full-width Section 2: Mitigation Guards (compact 1-line neutral row when empty, chips when present)
      const guardSection = domEl(
        "div",
        { className: "cs-reach-section" },
        domEl(
          "div",
          { className: "cs-reach-sec-head" },
          domEl("span", {
            className: "cs-reach-sec-lbl",
            text: csEntT("위험을 낮추는 조건", "What lowers the risk"),
          })
        ),
        rawGuards.length
          ? domEl(
              "div",
              { className: "cs-guard-row" },
              ...rawGuards.map((g) => domEl("span", { className: "cs-guard-chip", text: csEntGuardLabel(g), attrs: { title: g } }))
            )
          : domEl("div", {
              className: "cs-guard-empty",
              text: csEntT("확인된 조건 없음", "None found"),
            })
      );

      const reachCard = domEl(
        "div",
        { className: "insp-card cs-reach-card" },
        domEl(
          "div",
          { className: "ops-tile-head" },
          domEl("div", { className: "insp-title", text: csEntT("실제로 배포된 곳", "Where it is deployed") }),
          mkBadge(reachTone, reachLabel, true)
        ),
        mkKvGrid([
          [csEntT("우선순위 · 위험 점수", "Priority · Risk score"), `${cur.enterprisePriority || cur.prio} · ${cur.riskScore100 != null ? `${cur.riskScore100}/100` : "-"}`],
          [csEntT("처리 상태", "Status"), csEntTriageLabel(cur.triageState)],
        ]),
        wlSection,
        guardSection
      );

      // Triage & TTL Exception Form (2-step confirmed)
      const decSel = domEl(
        "select",
        { className: "cs-select", attrs: { "aria-label": csEntT("판정 상태 선택", "Select triage decision") } },
        domEl("option", { attrs: { value: "triaged" }, text: csEntT("분류 완료 (Triaged)", "Triaged") }),
        domEl("option", { attrs: { value: "in_progress" }, text: csEntT("조치 중 (In Progress)", "In Progress") }),
        domEl("option", { attrs: { value: "fix_claimed" }, text: csEntT("수정 보고 · 재스캔 대기 (Fix Claimed)", "Fix Claimed (Needs Rescan)") }),
        domEl("option", { attrs: { value: "false_positive" }, text: csEntT("오탐 판정 (False Positive)", "False Positive") }),
        domEl("option", { attrs: { value: "accepted_risk" }, text: csEntT("위험 수용 요청 · TTL 필수 (Accepted Risk)", "Request Risk Acceptance (TTL Required)") }),
        domEl("option", { attrs: { value: "reopen" }, text: csEntT("재개방 (Reopen)", "Reopen") })
      );
      const ttlInput = domEl("input", {
        className: "cs-input",
        attrs: { type: "number", min: "1", max: "180", value: "30", placeholder: csEntT("예외 만료일(일)", "TTL days (1-180)"), "aria-label": "TTL 일수" },
      });
      const reasonInput = domEl("input", {
        className: "cs-input",
        attrs: { type: "text", placeholder: csEntT("판정 사유 입력 (5자 이상 필수)", "Rationale (>= 5 chars)"), "aria-label": "판정 사유" },
      });
      const saveAdjBtn = domEl("button", { type: "submit", className: "cs-btn cs-btn-sm cs-btn-accent", attrs: { "data-action-surface": "none", "data-action-risk": "write" }, text: csEntT("판정 저장", "Save Triage") });
      const packBtn = cur.fixGroupId
        ? domEl("button", {
            type: "button",
            className: "cs-btn cs-btn-sm",
            text: `${cur.fixGroupId} ${csEntT("수정 팩 생성", "Remediation Pack")}`,
            on: { click: (ev) => requestRemediationPackAction(cur.fixGroupId, cur.repo, [cur.id], "shadow_draft", null, ev.currentTarget) },
          })
        : null;

      const ttlRow = domEl("div", { className: "cs-ent-triage-row" }, ttlInput,
        domEl("p", { className: "ops-muted", text: csEntT("요청으로 기록됩니다. 승인자 권한으로 로그인한 다른 사람이 승인해야 적용됩니다.", "This is recorded as a request. It takes effect when another signed-in person with the Approver role approves it.") }));
      const syncTriageConditionalFields = () => {
        const needsTtl = decSel.value === "accepted_risk";
        ttlRow.hidden = !needsTtl;
      };
      decSel.addEventListener("change", syncTriageConditionalFields);
      syncTriageConditionalFields();

      const triageForm = domEl(
        "form",
        {
          className: "cs-ent-triage-form",
          on: {
            submit: async (ev) => {
              ev.preventDefault();
              if (!isLiveDataMode()) {
                showToast(csEntT("라이브 모드에서 판정을 저장할 수 있습니다.", "Switch to Live mode to persist triage decisions."));
                return;
              }
              const decision = decSel.value;
              const rationale = reasonInput.value.trim();
              if ((decision === "false_positive" || decision === "accepted_risk") && rationale.length < 5) {
                showToast(csEntT("오탐·위험 수용 판정은 5자 이상의 사유를 입력해야 합니다.", "False Positive and Accepted Risk require a rationale of at least 5 characters."));
                return;
              }
              const ok = await confirmOpsAction({
                button: saveAdjBtn,
                target: `${cur.id} → ${csEntTriageLabel(decision)}`,
                impact: csEntT(
                  `[${cur.id}] 이슈를 '${csEntTriageLabel(decision)}' 상태로 운영 이력에 기록합니다.`,
                  `Persist triage decision '${decision}' for [${cur.id}] to the audit ledger.`
                ),
                reason: rationale,
                liveOnly: true,
              });
              if (!ok) return;
              saveAdjBtn.disabled = true;
              try {
                const body = {
                  decision,
                  rationale,
                  repo_id: cur.repo || "",
                  expires_in_days: decision === "accepted_risk" ? Number(ttlInput.value || 30) : null,
                };
                const res = await fetch(`/api/v1/operations/code-security/issues/${encodeURIComponent(cur.id)}/adjudicate`, {
                  method: "POST",
                  headers: csEntWriteHeaders(),
                  body: JSON.stringify(body),
                });
                const j = await res.json().catch(() => ({}));
                if (!res.ok) {
                  showToast(j?.message || csEntT("판정 저장이 거부되었습니다.", "Triage rejected."));
                  return;
                }
                const saved = csEntTriageLabel(j?.data?.awaiting_second_approver ? "risk_acceptance_requested" : decision);
                showToast(csEntT(`판정 저장 완료: ${cur.id} → ${saved}`, `Saved triage: ${cur.id} → ${saved}`));
                await refreshCodeSecurityLive();
              } finally {
                saveAdjBtn.disabled = false;
              }
            },
          },
        },
        decSel,
        reasonInput,
        ttlRow,
        domEl("div", { className: "toolbar-inline" }, saveAdjBtn, packBtn)
      );

      const adj = cur.adjudication;
      const approveRiskBtn = cur.triageState === "risk_acceptance_requested" && adj?.adjudication_id
        ? domEl("button", {
            type: "button",
            className: "cs-btn cs-btn-sm cs-btn-accent",
            attrs: { "data-action-surface": "none", "data-action-risk": "write" },
            text: csEntT("위험 수용 승인", "Approve Risk Acceptance"),
            on: {
              click: async (ev) => {
                const btn = ev.currentTarget;
                const ok = await confirmOpsAction({
                  button: btn,
                  target: cur.id,
                  impact: csEntT(
                    `${adj.actor_oid || "-"} 님이 요청한 위험 수용을 내 로그인으로 승인합니다.`,
                    `Approve, with your sign-in, the risk acceptance requested by ${adj.actor_oid || "-"}.`
                  ),
                  reason: adj.rationale || "",
                  liveOnly: true,
                });
                if (!ok) return;
                btn.disabled = true;
                try {
                  const res = await fetch(`/api/v1/operations/code-security/issues/${encodeURIComponent(cur.id)}/adjudicate`, {
                    method: "POST",
                    headers: csEntWriteHeaders(),
                    body: JSON.stringify({ decision: "approve_accepted_risk", request_id: adj.adjudication_id }),
                  });
                  const j = await res.json().catch(() => ({}));
                  showToast(res.ok
                    ? csEntT("위험 수용을 승인했습니다.", "Risk acceptance approved.")
                    : csEntRiskApprovalError(j?.error, j?.message));
                  if (res.ok) await refreshCodeSecurityLive();
                } finally {
                  btn.disabled = false;
                }
              },
            },
          })
        : null;

      const triageCard = domEl(
        "div",
        { className: "insp-card" },
        domEl("div", { className: "insp-title", text: csEntT("판정 · 예외 관리 · 수정 팩 (승인자 ≠ 실행자)", "Triage · Exception · Remediation Pack (Approver ≠ Executor)") }),
        approveRiskBtn,
        triageForm
      );

      return [reachCard, triageCard];
    };

    window.fdaiRenderCodeSecurityEnterprise = function fdaiRenderCodeSecurityEnterprise(ent) {
      CS_ENTERPRISE_STATE = ent && typeof ent === "object" ? ent : null;
      renderCsEntReachStrip();
      const repoSel = document.getElementById("codeSecRepoSelect");
      if (repoSel && Array.isArray(CS_ENTERPRISE_STATE?.repositories) && CS_ENTERPRISE_STATE.repositories.length) {
        const curVal = repoSel.value;
        setSelectOptions(
          repoSel,
          CS_ENTERPRISE_STATE.repositories.map((r) => ({
            value: r.repo_id,
            label: `${r.display_name || r.repo_id} (${r.scm_provider || "local"} · ${r.exposure_tier || "internal"})`,
          })),
          csEntT("등록된 저장소 없음", "No repositories")
        );
        if (curVal && Array.from(repoSel.options).some((o) => o.value === curVal)) {
          repoSel.value = curVal;
        }
      }
      if (csEntActiveTab === "repos-scans") renderCsEntReposScansView();
      if (csEntActiveTab === "supply-chain") {
        if (csEntSbomQuery) fetchAndRenderSbom(csEntSbomQuery);
        else renderCsEntSupplyChainView();
      }
      if (csEntActiveTab === "governance") renderCsEntGovernanceView();
    };

    window.addEventListener("fdai:locale-change", () => {
      renderCsEntReachStrip();
      if (csEntActiveTab === "repos-scans") renderCsEntReposScansView();
      if (csEntActiveTab === "supply-chain") renderCsEntSupplyChainView();
      if (csEntActiveTab === "governance") renderCsEntGovernanceView();
    });

    window.addEventListener("fdai:data-mode-change", () => {
      if (!isLiveDataMode()) {
        CS_ENTERPRISE_STATE = null;
        renderCsEntReachStrip();
        if (csEntActiveTab === "repos-scans") renderCsEntReposScansView();
        if (csEntActiveTab === "supply-chain") renderCsEntSupplyChainView();
        if (csEntActiveTab === "governance") renderCsEntGovernanceView();
      }
    });
