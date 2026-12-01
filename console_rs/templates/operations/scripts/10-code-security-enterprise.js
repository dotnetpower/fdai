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
        shadow_draft: csEntT("모의 수정 팩 (Shadow)", "Dry-Run Pack (Shadow)"),
        export_blocked: csEntT("외부 Export 차단 (Fail-Closed)", "Export Blocked (Fail-Closed)"),
        exported: csEntT("서명 내보내기 완료", "Signed Exported"),
        patch_pr_proposed: csEntT("안전 패치 PR 제안됨", "Safe Patch PR Proposed"),
        verified_fixed: csEntT("재스캔 검증 완료", "Verified Fixed"),
      };
      return m[mode] || mode || "—";
    }

    function csEntT(ko, en) {
      return window.fdaiV4I18n && typeof window.fdaiV4I18n.t === "function"
        ? window.fdaiV4I18n.t(ko, en)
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

    function csEntTriageLabel(state) {
      const m = {
        open: csEntT("미조치", "Open"),
        triaged: csEntT("분류 완료", "Triaged"),
        in_progress: csEntT("조치 중", "In Progress"),
        fix_claimed: csEntT("수정 보고 (재스캔 대기)", "Fix Claimed (Rescan Pending)"),
        verified_fixed: csEntT("재스캔 검증 완료", "Verified Fixed"),
        false_positive: csEntT("오탐 판정", "False Positive"),
        accepted_risk: csEntT("위험 수용 (TTL)", "Accepted Risk (TTL)"),
      };
      return m[state] || state || csEntT("미조치", "Open");
    }

    async function refreshCodeSecurityLive() {
      if (!isLiveDataMode() || csEntRefreshInFlight) return;
      csEntRefreshInFlight = true;
      try {
        const res = await fetch("/api/v4/operations/security", { headers: { Accept: "application/json" } });
        if (!res.ok) return;
        const json = await res.json();
        const data = json?.data || json;
        if (typeof applyLivePayloadToPanel === "function") {
          applyLivePayloadToPanel("code-security", data);
        } else if (data?.enterprise) {
          window.fdaiRenderCodeSecurityEnterprise?.(data.enterprise);
        }
      } catch (_) {
      } finally {
        csEntRefreshInFlight = false;
      }
    }

    function switchCsEntTab(tabId) {
      csEntActiveTab = tabId || "issues";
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
          domEl("span", { className: "cs-badge tone-neutral", text: csEntT("실측 온톨로지 도달성 대기 중", "Awaiting Live Reachability") })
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
          `[${targetRepo}] 저장소의 '${gitRef || "HEAD"}' 커밋을 읽기 전용으로 다중 스캔(fdai-code-analyzer 심층 의미 분석 · Pure-Rust SAST/Secrets/IaC · Trivy SCA/SBOM)하고 PostgreSQL에 기록합니다.`,
          `Run a read-only deterministic scan on [${targetRepo}] @ '${gitRef || "HEAD"}' and persist receipts/SBOM to PostgreSQL.`
        ),
        liveOnly: true,
      });
      if (!ok) return;
      csEntScanInFlight = true;
      if (triggerBtn) triggerBtn.disabled = true;
      try {
        const res = await fetch("/api/v4/operations/code-security/scans", {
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
      const pathInput = domEl("input", { className: "cs-input", attrs: { type: "text", placeholder: "절대 로컬 경로 (예: /home/moonchoi/dev/fdai)", "aria-label": "로컬 저장소 경로" } });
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
                const res = await fetch("/api/v4/operations/code-security/repositories", {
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

      // 3. Registered Repositories Table
      const repoRows = repos.map((r) => {
        const scanBtn = domEl("button", {
          type: "button",
          className: "cs-btn cs-btn-sm",
          text: csEntT("즉시 스캔", "Scan Now"),
          on: { click: (ev) => executeDeterministicLiveScan(r.repo_id, r.default_branch || "HEAD", ev.currentTarget) },
        });
        return domEl(
          "tr",
          null,
          domEl("td", { className: "cell-strong", text: r.display_name || r.repo_id }),
          domEl("td", { text: `${r.scm_provider || "local"} · ${r.default_branch || "main"}` }),
          domEl("td", { className: "ops-mono", text: r.last_commit_sha ? String(r.last_commit_sha).slice(0, 10) : "—" }),
          domEl("td", null, domEl("span", { className: "cs-badge tone-neutral", text: r.exposure_tier || "internal" })),
          domEl("td", { className: "ops-mono", text: r.last_scanned_at ? shortClock(r.last_scanned_at) : csEntT("미스캔", "Never") }),
          domEl("td", null, scanBtn)
        );
      });

      // 4. Scan Run History with Coverage Receipt & Commit Diff
      const runRows = runs.map((run) => {
        const diff = run.diff_summary || {};
        const cov = run.coverage_receipt || {};
        const miss = Array.isArray(cov.missing_scanners) ? cov.missing_scanners : [];
        const diffTxt = `+${diff.new_count ?? 0} / -${diff.fixed_count ?? 0} / =${diff.persisting_count ?? 0}`;
        const covBadge = domEl("span", {
          className: `cs-badge tone-${run.coverage_complete ? "live" : "sre"}`,
          text: run.coverage_complete
            ? csEntT("완전 커버리지", "Complete")
            : `${csEntT("부분", "Partial")}${miss.length ? ` (${miss.length} ${csEntT("미설치", "missing")})` : ""}`,
        });
        return domEl(
          "tr",
          null,
          domEl("td", { className: "ops-mono", text: String(run.run_id || "").slice(0, 22) }),
          domEl("td", { className: "cell-strong", text: `${run.repo_id || "—"} @ ${String(run.commit_sha || "").slice(0, 8)}` }),
          domEl("td", null, covBadge),
          domEl("td", { className: "ops-mono", text: diffTxt }),
          domEl("td", { text: `${run.issues_count ?? 0} / SBOM ${run.sbom_count ?? 0}` }),
          domEl("td", { className: "ops-mono", text: `${run.duration_ms ?? 0}ms` })
        );
      });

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
                  domEl("thead", null, domEl("tr", null, domEl("th", { text: csEntT("저장소", "Repository") }), domEl("th", { text: "SCM" }), domEl("th", { text: csEntT("최근 커밋", "Commit") }), domEl("th", { text: csEntT("노출 등급", "Exposure") }), domEl("th", { text: csEntT("최근 스캔", "Last Scan") }), domEl("th", { text: csEntT("실행", "Action") }))),
                  domEl("tbody", null, ...repoRows)
                )
              )
            : mkEmptyBox(csEntT("등록된 저장소 없음", "No repositories registered"), csEntT("위 입력창에서 로컬 경로를 등록하고 즉시 결정론적 스캔을 실행하세요.", "Register a local path above to run a deterministic scan."))
        ),
        domEl(
          "section",
          { className: "surface-card" },
          domEl("div", { className: "card-head" }, domEl("div", null, domEl("h3", { className: "card-title", text: csEntT("결정론적 스캐너 인벤토리", "Deterministic Scanner Inventory") }), domEl("p", { className: "card-desc", text: csEntT("fdai-code-analyzer(CodeQL 대체 IFDS·SMT 엔진) · 오프라인 FDAI 규칙 카탈로그 · CodeQL CLI 미번들(SARIF 2.1.0 수용) · 미설치 스캐너는 부분 커버리지로 정직 기록됩니다.", "fdai-code-analyzer (CodeQL-replacement IFDS/SMT engine) · Offline FDAI rule catalog · Zero CodeQL CLI bundling (SARIF 2.1.0 import) · Missing scanners stay honestly incomplete.") }))),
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
                domEl("thead", null, domEl("tr", null, domEl("th", { text: "Run ID" }), domEl("th", { text: csEntT("저장소 · 커밋", "Repo · Commit") }), domEl("th", { text: csEntT("커버리지", "Coverage") }), domEl("th", { text: csEntT("커밋 Diff", "Commit Diff") }), domEl("th", { text: csEntT("탐지 / SBOM", "Issues / SBOM") }), domEl("th", { text: csEntT("소요 시간", "Duration") }))),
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
                const res = await fetch("/api/v4/operations/code-security/import-sarif", {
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

      rootEl.replaceChildren(grid, sarifCard, historyCard);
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
        try { csEntSbomAbortCtrl.abort(); } catch (_) {}
      }
      csEntSbomAbortCtrl = new AbortController();
      const seq = ++csEntSbomSeq;
      try {
        const url = `/api/v4/operations/code-security/sbom?q=${encodeURIComponent(csEntSbomQuery)}`;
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
      const qLow = String(csEntSbomQuery || "").trim().toLowerCase();
      const rawComps = Array.isArray(sbom.components) ? sbom.components : [];
      const comps = qLow
        ? rawComps.filter((c) => `${c.name || ""} ${c.purl || ""} ${c.license_spdx || ""} ${(c.vulnerability_ids || []).join(" ")}`.toLowerCase().includes(qLow))
        : rawComps;

      const qInput = domEl("input", {
        className: "cs-input",
        attrs: {
          type: "search",
          value: csEntSbomQuery,
          placeholder: csEntT("패키지명, purl, CVE, 라이선스 역추적 검색...", "Search package, purl, CVE, or license..."),
          "aria-label": csEntT("SBOM 영향 반경 검색", "SBOM blast-radius search"),
        },
      });
      const searchBtn = domEl("button", {
        type: "submit",
        className: "cs-btn cs-btn-accent",
        text: csEntT("영향 반경 역추적", "Trace Blast Radius"),
      });
      const form = domEl(
        "form",
        {
          className: "cs-ent-inline-form",
          on: {
            submit: (ev) => {
              ev.preventDefault();
              fetchAndRenderSbom(qInput.value.trim());
            },
          },
        },
        qInput,
        searchBtn,
        domEl("span", { className: "cs-badge tone-neutral", text: `${csEntT("컴포넌트", "Components")} ${sbom.count ?? comps.length}` }),
        domEl("span", { className: `cs-badge tone-${(sbom.forbidden_license_count || 0) > 0 ? "danger" : "live"}`, text: `${csEntT("금지 라이선스", "Forbidden Licenses")} ${sbom.forbidden_license_count ?? 0}` }),
        domEl("span", { className: `cs-badge tone-${(sbom.affected_count || 0) > 0 ? "sre" : "neutral"}`, text: `VEX Affected ${sbom.affected_count ?? 0}` })
      );

      const rows = comps.slice(0, 120).map((c) => {
        const wls = Array.isArray(c.deployed_workloads) && c.deployed_workloads.length ? c.deployed_workloads.join(", ") : csEntT("미배포", "Not deployed");
        const vulns = Array.isArray(c.vulnerability_ids) && c.vulnerability_ids.length ? c.vulnerability_ids.join(", ") : "—";
        return domEl(
          "tr",
          null,
          domEl("td", null, domEl("div", { className: "cell-strong", text: `${c.name}@${c.version || "?"}` }), domEl("div", { className: "ops-muted ops-mono", text: c.purl || "" })),
          domEl("td", { text: `${c.repo_id || "—"} (${c.ecosystem || "—"})` }),
          domEl("td", null, domEl("span", { className: `cs-badge tone-${c.license_forbidden ? "danger" : "neutral"}`, text: c.license_spdx || "UNKNOWN" })),
          domEl("td", null, domEl("span", { className: `cs-badge tone-${c.vex_status === "affected" ? "sre" : "neutral"}`, text: c.vex_status || "under_investigation" })),
          domEl("td", { className: "ops-mono", text: vulns }),
          domEl("td", { text: wls })
        );
      });

      const card = domEl(
        "section",
        { className: "surface-card" },
        domEl("div", { className: "card-head" }, domEl("div", null, domEl("h3", { className: "card-title", text: csEntT("공급망 SBOM (CycloneDX) · 라이선스 · VEX 역추적", "Supply Chain SBOM (CycloneDX) · License · VEX Blast-Radius") }), domEl("p", { className: "card-desc", text: csEntT("특정 패키지나 CVE가 포함된 저장소와 실행 중인 Azure 워크로드를 즉시 역추적합니다.", "Instantly trace repositories and live Azure workloads impacted by any package or CVE.") }))),
        form,
        comps.length
          ? domEl(
              "div",
              { className: "table-wrap", style: "margin-top:12px" },
              domEl(
                "table",
                { className: "cs-table" },
                domEl("thead", null, domEl("tr", null, domEl("th", { text: csEntT("패키지 · PURL", "Package · PURL") }), domEl("th", { text: csEntT("저장소 · 생태계", "Repo · Ecosystem") }), domEl("th", { text: csEntT("라이선스", "License") }), domEl("th", { text: "VEX" }), domEl("th", { text: "CVE" }), domEl("th", { text: csEntT("배포 워크로드", "Deployed Workloads") }))),
                domEl("tbody", null, ...rows)
              )
            )
          : mkEmptyBox(csEntT("수집된 SBOM 컴포넌트 없음", "No SBOM components yet"), csEntT("'저장소 · 스캔 이력' 탭에서 저장소 스캔을 실행하면 Cargo/Trivy SBOM이 자동 적재됩니다.", "Run a scan from the Repositories tab to populate SBOM components."))
      );

      rootEl.replaceChildren(card);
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
              `[${groupId}] Fix Group의 모의 실행 수정 팩과 7대 안전장치 패치 PR 초안을 생성합니다.`,
              `Generate dry-run remediation pack and 7-safeguard patch PR draft for [${groupId}].`
            ),
        liveOnly: true,
      });
      if (!ok) return;
      if (triggerBtn) triggerBtn.disabled = true;
      try {
        const res = await fetch(`/api/v4/operations/code-security/fix-groups/${encodeURIComponent(groupId)}/remediation-pack`, {
          method: "POST",
          headers: csEntWriteHeaders(),
          body: JSON.stringify({
            repo_id: repoId || "",
            provider_id: providerId || null,
            mode,
            issue_ids: Array.isArray(issueIds) ? issueIds : [],
            changed_paths: [],
            actor_oid: "console-operator",
            approver_oid: "security-reviewer",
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
        domEl("option", { attrs: { value: "shadow", ...(String(pol.pr_gate_mode || "shadow") === "shadow" ? { selected: "selected" } : {}) }, text: csEntT("모의 실행 · Shadow (PR 코멘트 권고)", "Shadow Mode (PR Advisory Comment)") }),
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
                const res = await fetch("/api/v4/operations/code-security/policy", {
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

      // 2. Fix Groups Card
      const fgRows = groups.slice(0, 20).map((g) => {
        const draftBtn = domEl("button", {
          type: "button",
          className: "cs-btn cs-btn-sm",
          text: csEntT("모의 수정 팩", "Dry-Run Pack"),
          on: { click: (ev) => requestRemediationPackAction(g.group_id, "", g.issue_ids, "shadow_draft", null, ev.currentTarget) },
        });
        const expBtn = domEl("button", {
          type: "button",
          className: "cs-btn cs-btn-sm",
          text: csEntT("외부 Export 테스트", "Test Export Gate"),
          on: { click: (ev) => requestRemediationPackAction(g.group_id, "", g.issue_ids, "export", "github-copilot", ev.currentTarget) },
        });
        return domEl(
          "tr",
          null,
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
                domEl("thead", null, domEl("tr", null, domEl("th", { text: "Group" }), domEl("th", { text: csEntT("최고 우선순위", "Priority") }), domEl("th", { text: csEntT("약점 분류 · 수정 지점", "Weakness · Fix Site") }), domEl("th", { text: csEntT("이슈 수", "Issues") }), domEl("th", { text: csEntT("작업", "Actions") }))),
                domEl("tbody", null, ...fgRows)
              )
            )
          : mkEmptyBox(csEntT("수정 그룹 없음", "No fix groups"), csEntT("탐지된 취약점이 있으면 자동으로 Fix Group이 생성됩니다.", "Fix groups are computed automatically from detected issues."))
      );

      // 3. Remediation Pack Audit Receipts
      const packRows = packs.slice(0, 15).map((p) =>
        domEl(
          "tr",
          null,
          domEl("td", { className: "ops-mono", text: p.pack_id }),
          domEl("td", { className: "ops-mono", text: p.group_id }),
          domEl("td", null, domEl("span", { className: `cs-badge tone-${p.mode === "export_blocked" ? "danger" : "live"}`, text: csEntPackModeLabel(p.mode) })),
          domEl("td", { className: "ops-mono", text: String(p.pack_digest || "").slice(0, 18) }),
          domEl("td", { text: `${p.actor_oid || "—"} / ${p.approver_oid || "—"}` }),
          domEl("td", { className: "ops-mono", text: p.created_at ? shortClock(p.created_at) : "—" })
        )
      );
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
                domEl("thead", null, domEl("tr", null, domEl("th", { text: "Pack ID" }), domEl("th", { text: "Group" }), domEl("th", { text: csEntT("상태", "Mode") }), domEl("th", { text: "Digest" }), domEl("th", { text: csEntT("요청자 / 승인자", "Actor / Approver") }), domEl("th", { text: csEntT("시각", "Time") }))),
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
      if (low === "unless:not_deployed_in_observed_ontology") return csEntT("관측 온톨로지 미배포", "Not Deployed in Observed Ontology");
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
          ? iconForResourceType(wl.rawType || wl.name)
          : "/azure-icons/container-apps.svg";
        return domEl(
          "a",
          {
            className: "cs-wl-chip",
            href: buildPanelItemUrl("ontology", wl.name),
            attrs: { title: `${wl.name}${wl.rawType ? ` (${wl.rawType})` : ""}` },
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
              text: csEntT("실측 온톨로지 매칭 워크로드 없음", "No deployed workload matched in live ontology"),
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
            text: csEntT("완화 조건 · 예외 가드", "Mitigation · Exception Guards"),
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
              text: csEntT("등록된 완화 가드 없음", "No active mitigation guards"),
            })
      );

      const reachCard = domEl(
        "div",
        { className: "insp-card cs-reach-card" },
        domEl(
          "div",
          { className: "ops-tile-head" },
          domEl("div", { className: "insp-title", text: csEntT("런타임 도달성 · 우선순위", "Runtime Reachability · Priority") }),
          mkBadge(reachTone, reachLabel, true)
        ),
        mkKvGrid([
          [csEntT("우선순위 · 위험 점수", "Priority · Risk Score"), `${cur.enterprisePriority || cur.prio} · ${cur.riskScore100 != null ? `${cur.riskScore100}/100` : "—"}`],
          [csEntT("수정 그룹 · 판정 상태", "Fix Group · Triage"), `${cur.fixGroupId || "—"} · ${csEntTriageLabel(cur.triageState)}`],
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
        domEl("option", { attrs: { value: "accepted_risk" }, text: csEntT("위험 수용 · TTL 필수 (Accepted Risk)", "Accepted Risk (TTL Required)") }),
        domEl("option", { attrs: { value: "reopen" }, text: csEntT("재개방 (Reopen)", "Reopen") })
      );
      const ttlInput = domEl("input", {
        className: "cs-input",
        attrs: { type: "number", min: "1", max: "180", value: "30", placeholder: csEntT("예외 만료일(일)", "TTL days (1-180)"), "aria-label": "TTL 일수" },
      });
      const approverInput = domEl("input", {
        className: "cs-input",
        attrs: { type: "text", value: "security-reviewer", placeholder: csEntT("승인자 ID (요청자와 상이)", "Approver ID (distinct)"), "aria-label": "승인자 ID" },
      });
      const reasonInput = domEl("input", {
        className: "cs-input",
        attrs: { type: "text", placeholder: csEntT("판정 사유 입력 (5자 이상 필수)", "Rationale (>= 5 chars)"), "aria-label": "판정 사유" },
      });
      const saveAdjBtn = domEl("button", { type: "submit", className: "cs-btn cs-btn-sm cs-btn-accent", text: csEntT("판정 저장", "Save Triage") });
      const packBtn = cur.fixGroupId
        ? domEl("button", {
            type: "button",
            className: "cs-btn cs-btn-sm",
            text: `${cur.fixGroupId} ${csEntT("수정 팩 생성", "Remediation Pack")}`,
            on: { click: (ev) => requestRemediationPackAction(cur.fixGroupId, cur.repo, [cur.id], "shadow_draft", null, ev.currentTarget) },
          })
        : null;

      const ttlRow = domEl("div", { className: "cs-ent-triage-row" }, ttlInput, approverInput);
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
              const approverVal = approverInput.value.trim();
              if ((decision === "false_positive" || decision === "accepted_risk") && rationale.length < 5) {
                showToast(csEntT("오탐·위험 수용 판정은 5자 이상의 사유를 입력해야 합니다.", "False Positive and Accepted Risk require a rationale of at least 5 characters."));
                return;
              }
              if (decision === "accepted_risk" && (!approverVal || approverVal.toLowerCase() === "console-operator")) {
                showToast(csEntT("요청자와 승인자는 서로 다른 ID여야 합니다.", "Approver ID must differ from the requesting operator."));
                return;
              }
              const ok = await confirmOpsAction({
                button: saveAdjBtn,
                target: `${cur.id} → ${csEntTriageLabel(decision)}`,
                impact: csEntT(
                  `[${cur.id}] 이슈를 '${csEntTriageLabel(decision)}' 상태로 감사 원장에 기록합니다.`,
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
                  actor_oid: "console-operator",
                  approver_oid: decision === "accepted_risk" ? approverVal : null,
                  repo_id: cur.repo || "",
                  expires_in_days: decision === "accepted_risk" ? Number(ttlInput.value || 30) : null,
                };
                const res = await fetch(`/api/v4/operations/code-security/issues/${encodeURIComponent(cur.id)}/adjudicate`, {
                  method: "POST",
                  headers: csEntWriteHeaders(),
                  body: JSON.stringify(body),
                });
                const j = await res.json().catch(() => ({}));
                if (!res.ok) {
                  showToast(j?.message || csEntT("판정 저장이 거부되었습니다.", "Triage rejected."));
                  return;
                }
                showToast(csEntT(`판정 저장 완료: ${cur.id} → ${csEntTriageLabel(decision)}`, `Saved triage: ${cur.id} → ${decision}`));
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

      const triageCard = domEl(
        "div",
        { className: "insp-card" },
        domEl("div", { className: "insp-title", text: csEntT("판정 · 예외 관리 · 수정 팩 (승인자 ≠ 실행자)", "Triage · Exception · Remediation Pack (Approver ≠ Executor)") }),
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
