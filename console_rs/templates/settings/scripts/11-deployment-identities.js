(function () {
  "use strict";

  const state = {
    mode: "live",
    category: "all",
    subscriptionId: "all",
    query: "",
    payload: null,
    selectedId: null,
    abortController: null,
  };

  function isEn() {
    const lang = (document.documentElement.lang || "").toLowerCase();
    return lang.startsWith("en");
  }

  function t(ko, en) {
    return isEn() ? en : ko;
  }

  function el(tag, className, text) {
    const node = document.createElement(tag);
    if (className) node.className = className;
    if (text != null) node.textContent = String(text);
    return node;
  }

  function statusMeta(code) {
    switch (code) {
      case "verified":
        return { tone: "live", label: t("정상 일치", "Verified") };
      case "no_identity_required":
        return { tone: "live", label: t("MI 미부착 (정상)", "No MI Required") };
      case "missing_roles":
        return { tone: "human", label: t("권한 누락", "Missing Roles") };
      case "over_privileged":
        return { tone: "sec", label: t("과권한 경고", "Over-Privileged") };
      case "not_deployed":
        return { tone: "neutral", label: t("미배포 / 비활성", "Not Deployed") };
      default:
        return { tone: "neutral", label: t("미측정 (설계 명세)", "Blueprint / Unmeasured") };
    }
  }

  function buildStatusBadge(tone, label) {
    const span = el("span", "cs-status-inline tone-" + tone);
    span.appendChild(el("span", "cs-dot"));
    span.appendChild(document.createTextNode(label));
    return span;
  }

  function scopeLabel(scopeKind) {
    const map = {
      subscription: t("구독", "Subscription"),
      target_subscriptions: t("대상 고객 구독", "Target Subscriptions"),
      app_resource_group: t("앱 RG", "App RG"),
      target_resource_group: t("대상 RG", "Target RG"),
      ops_resource_group: t("Ops RG", "Ops RG"),
      dr_resource_group: t("전용 DR RG", "Dedicated DR RG"),
      log_analytics_workspace: t("Log Analytics WS", "Log Analytics WS"),
      container_registry: "ACR",
      key_vault: "Key Vault",
      key_vault_secret: t("KV 단일 시크릿", "KV Single Secret"),
      event_hubs_topic: t("Event Hubs 토픽", "Event Hubs Topic"),
      azure_openai: "Azure OpenAI",
      aks_cluster: t("AKS 클러스터", "AKS Cluster"),
      document_storage: t("문서 ADLS", "Doc ADLS"),
      document_intelligence: "Document Intelligence",
      communication_service: "ACS Email",
      case_history_storage: t("히스토리 Blob", "History Blob"),
      state_storage_account: t("TF State 스토리지", "TF State Storage"),
      source_postgres_server: t("원본 DB", "Source DB"),
      virtual_machine: t("단일 VM", "Single VM"),
    };
    return map[scopeKind] || scopeKind;
  }

  function categoryLabel(catId) {
    const cats = state.payload?.categories || [];
    const found = cats.find((c) => c.id === catId);
    if (found) return isEn() ? found.label_en : found.label_ko;
    return catId;
  }

  function buildQueryParams() {
    const p = new URLSearchParams();
    p.set("mode", state.mode);
    if (state.category && state.category !== "all") p.set("category", state.category);
    if (state.subscriptionId && state.subscriptionId !== "all") {
      p.set("subscription_id", state.subscriptionId);
    }
    return p.toString();
  }

  function renderSummary() {
    const data = state.payload;
    if (!data) return;
    const sum = data.summary || {};
    const setText = (id, v) => {
      const node = document.getElementById(id);
      if (node) node.textContent = String(v);
    };
    setText("slIamIdTotalCount", `${sum.total_manifest_identities ?? 0}${t("종", "")}`);
    setText(
      "slIamIdObservedCount",
      data.db_measured ? `${sum.observed_fdai_mi_count ?? 0}${t("개", "")}` : t("미측정", "Unmeasured")
    );
    setText(
      "slIamIdVerifiedCount",
      data.db_measured
        ? `${(sum.verified_count ?? 0) + (sum.no_identity_count ?? 0)}${t("건", "")}`
        : `${sum.no_identity_count ?? 0}${t("건 (정적)", " (Static)")}`
    );
    const alerts = (sum.missing_roles_count ?? 0) + (sum.over_privileged_count ?? 0);
    setText("slIamIdAlertCount", data.db_measured ? `${alerts}${t("건", "")}` : t("미측정", "Unmeasured"));
    const maxRa =
      sum.max_subscription_role_assignments != null
        ? sum.max_subscription_role_assignments
        : sum.total_subscription_role_assignments;
    if (data.db_measured && maxRa != null) {
      const pct = sum.role_assignment_utilization_pct != null ? ` (${sum.role_assignment_utilization_pct}%)` : "";
      const truncNote = sum.role_assignments_truncated ? t(" · 상한 절단 주의", " · truncated") : "";
      setText(
        "slIamIdRaUtil",
        `${maxRa} / ${sum.role_assignment_limit ?? 4000}${pct}${truncNote}`
      );
    } else {
      setText("slIamIdRaUtil", t("미측정 (한도 4,000)", "Unmeasured (4,000 limit)"));
    }

    const banner = document.getElementById("slIamIdStatusBanner");
    if (banner) {
      if (data.mode === "blueprint") {
        banner.textContent = t(
          "배포 예정 명세(Blueprint) 모드입니다. 고객 구독 배포 전 보안팀 사전 검토 및 권한 명세서 제출에 활용하세요. (매니페스트 다이제스트: " + (data.manifest_digest || "-") + ")",
          "Blueprint pre-deploy mode. Use this specification for customer security review prior to deployment. (Digest: " + (data.manifest_digest || "-") + ")"
        );
      } else if (!data.db_measured) {
        banner.textContent = t(
          "현재 고객 구독 온톨로지 DB가 연결되지 않아 실측값이 미측정 상태입니다. 설계 기대 권한 명세를 먼저 확인할 수 있으며, 구독 연결 후 실권한이 자동 대조됩니다.",
          "Customer subscription ontology DB is not currently connected; displaying expected blueprint roles until live telemetry is connected."
        );
      } else {
        const subCnt = Array.isArray(sum.distinct_subscriptions) ? sum.distinct_subscriptions.length : 0;
        banner.textContent = t(
          `실구독 온톨로지 DB 기준 ${subCnt}개 구독의 Managed Identity와 Role Assignment를 대조 완료했습니다. (정상 ${sum.verified_count ?? 0} · 누락 ${sum.missing_roles_count ?? 0} · 과권한 경고 ${sum.over_privileged_count ?? 0} · 미배포 ${sum.not_deployed_count ?? 0})`,
          `Reconciled live Managed Identities and Role Assignments across ${subCnt} subscription(s). (Verified ${sum.verified_count ?? 0}, Missing ${sum.missing_roles_count ?? 0}, Over-privileged ${sum.over_privileged_count ?? 0}, Not deployed ${sum.not_deployed_count ?? 0})`
        );
      }
    }

    const subSelect = document.getElementById("slIamIdSubFilter");
    if (subSelect) {
      const subs = Array.isArray(sum.distinct_subscriptions) ? sum.distinct_subscriptions : [];
      const current = state.subscriptionId;
      const frag = document.createDocumentFragment();
      const allOpt = el("option", "", t("전체 구독", "All Subscriptions"));
      allOpt.value = "all";
      frag.appendChild(allOpt);
      subs.forEach((s) => {
        const opt = el("option", "", s);
        opt.value = s;
        frag.appendChild(opt);
      });
      subSelect.replaceChildren(frag);
      subSelect.value = subs.includes(current) ? current : "all";
    }

    const unmatched = Array.isArray(data.unmatched_fdai_identities) ? data.unmatched_fdai_identities : [];
    const unmatchedWrap = document.getElementById("slIamIdUnmatchedWrap");
    const unmatchedMeta = document.getElementById("slIamIdUnmatchedMeta");
    const unmatchedBody = document.getElementById("slIamIdUnmatchedBody");
    if (unmatchedWrap && unmatchedMeta && unmatchedBody) {
      unmatchedWrap.hidden = unmatched.length === 0;
      unmatchedMeta.textContent = `${unmatched.length}${t("건", "")}`;
      const frag = document.createDocumentFragment();
      unmatched.forEach((u) => {
        const row = el("div", "settings-row");
        const left = el("div");
        left.appendChild(el("strong", "", u.name));
        left.appendChild(
          el(
            "div",
            "wb-item-sub",
            `${u.subscription_id || "-"} / ${u.resource_group || "-"} · Principal ${u.principal_id || "-"}`
          )
        );
        row.appendChild(left);
        row.appendChild(el("span", "cell-mono", (u.observed_roles || []).join(", ") || "-"));
        frag.appendChild(row);
      });
      unmatchedBody.replaceChildren(frag);
    }
  }

  function renderTable() {
    const tbody = document.getElementById("slIamIdentitiesTbody");
    if (!tbody || !state.payload) return;
    const items = Array.isArray(state.payload.identities) ? state.payload.identities : [];
    const q = (state.query || "").trim().toLowerCase();
    const filtered = items.filter((item) => {
      if (!q) return true;
      const hay = [
        item.id,
        item.display_name_ko,
        item.display_name_en,
        item.name_pattern,
        item.category,
        (item.assigned_agents || []).join(" "),
        (item.expected_roles || []).map((r) => r.role_name).join(" "),
        (item.actual_assignments || []).map((r) => r.role_name).join(" "),
      ]
        .join(" ")
        .toLowerCase();
      return hay.includes(q);
    });

    const frag = document.createDocumentFragment();
    if (filtered.length === 0) {
      const tr = el("tr");
      const td = el(
        "td",
        "cell-muted",
        t("조건에 해당하는 배포 계정이 없습니다.", "No deployment identities match the active filters.")
      );
      td.colSpan = 6;
      tr.appendChild(td);
      frag.appendChild(tr);
      tbody.replaceChildren(frag);
      return;
    }

    filtered.forEach((item) => {
      const isSelected = state.selectedId === item.id;
      const tr = el("tr", "sl-selectable" + (isSelected ? " is-selected" : ""));
      tr.setAttribute("data-iam-identity-id", item.id);
      tr.setAttribute("aria-selected", isSelected ? "true" : "false");
      tr.tabIndex = 0;
      tr.style.cursor = "pointer";

      const tdName = el("td");
      tdName.appendChild(el("div", "cell-strong", isEn() ? item.display_name_en : item.display_name_ko));
      const pat = el("div", "cell-mono", item.name_pattern);
      pat.style.fontSize = "11.5px";
      tdName.appendChild(pat);
      tr.appendChild(tdName);

      const tdCat = el("td");
      tdCat.appendChild(el("div", "", categoryLabel(item.category)));
      const agents = (item.assigned_agents || []).length
        ? item.assigned_agents.join(", ")
        : t("플랫폼 구성요소", "Platform Component");
      tdCat.appendChild(el("div", "wb-item-sub", agents));
      tr.appendChild(tdCat);

      const tdWrite = el("td");
      if (item.identity_kind === "none") {
        tdWrite.appendChild(buildStatusBadge("live", t("MI 없음", "No MI")));
      } else if (item.allows_target_write) {
        tdWrite.appendChild(buildStatusBadge("human", t("실행 · 승인 필수", "Write (Approval)")));
      } else {
        tdWrite.appendChild(buildStatusBadge("neutral", t("읽기 / 내부 전용", "Read / Internal")));
      }
      tr.appendChild(tdWrite);

      const tdExp = el("td");
      const expRoles = item.expected_roles || [];
      if (expRoles.length === 0) {
        tdExp.appendChild(el("span", "cell-muted", t("할당 역할 없음", "No Azure roles")));
      } else {
        expRoles.forEach((r) => {
          const line = el("div");
          line.style.lineHeight = "1.45";
          line.appendChild(el("code", "", r.role_name));
          const suffix =
            scopeLabel(r.scope_kind) +
            (r.optional_flag ? " · " + t("옵션", "opt") : "") +
            (r.abac_constrained ? " · ABAC v2.0" : "");
          line.appendChild(document.createTextNode(" "));
          line.appendChild(el("span", "cell-muted", "(" + suffix + ")"));
          tdExp.appendChild(line);
        });
      }
      tr.appendChild(tdExp);

      const tdObs = el("td");
      const obsCount = item.observed_count || 0;
      const actualRoles = Array.from(
        new Set((item.actual_assignments || []).map((a) => a.role_name))
      );
      if (item.identity_kind === "none") {
        tdObs.appendChild(el("span", "cell-muted", t("해당 없음 (정적 호스팅)", "N/A (Static Host)")));
      } else if (!state.payload.db_measured || state.mode === "blueprint") {
        tdObs.appendChild(el("span", "cell-muted", t("미측정", "Unmeasured")));
      } else if (obsCount === 0) {
        tdObs.appendChild(el("span", "cell-muted", t("구독 내 미탐지", "Not found in subscription")));
      } else {
        tdObs.appendChild(
          el("div", "wb-item-sub", t(`탐지 ${obsCount}개`, `${obsCount} instance(s)`))
        );
        if (actualRoles.length === 0) {
          tdObs.appendChild(el("span", "cell-muted", t("할당 역할 0건", "0 assignments")));
        } else {
          actualRoles.forEach((roleName, idx) => {
            if (idx > 0) tdObs.appendChild(document.createTextNode(" "));
            tdObs.appendChild(el("code", "", roleName));
          });
        }
      }
      tr.appendChild(tdObs);

      const tdStatus = el("td");
      const st = statusMeta(item.verification_status);
      tdStatus.appendChild(buildStatusBadge(st.tone, st.label));
      tr.appendChild(tdStatus);

      frag.appendChild(tr);
    });

    tbody.replaceChildren(frag);
  }

  function renderDetail(itemId) {
    const card = document.getElementById("slIamIdDetailCard");
    const titleEl = document.getElementById("slIamIdDetailTitle");
    const subEl = document.getElementById("slIamIdDetailSub");
    const bodyEl = document.getElementById("slIamIdDetailBody");
    if (!card || !titleEl || !subEl || !bodyEl || !state.payload) return;

    const item = (state.payload.identities || []).find((x) => x.id === itemId);
    if (!item) {
      card.hidden = true;
      state.selectedId = null;
      return;
    }
    state.selectedId = item.id;
    card.hidden = false;
    titleEl.textContent = `${isEn() ? item.display_name_en : item.display_name_ko} (${item.name_pattern})`;
    subEl.textContent = `${t("Terraform 정의", "Terraform Source")}: ${item.terraform_module} · ${t("활성 조건", "Enable Flag")}: ${item.enable_flag}`;

    const frag = document.createDocumentFragment();
    frag.appendChild(el("div", "wb-item-sub", isEn() ? item.summary_en : item.summary_ko));

    const ratRow = el("div", "settings-row");
    const ratLeft = el("div");
    ratLeft.appendChild(el("strong", "", t("권한 분리 근거", "Separation Rationale")));
    ratLeft.appendChild(
      el("div", "wb-item-sub", isEn() ? item.separation_rationale_en : item.separation_rationale_ko)
    );
    ratRow.appendChild(ratLeft);
    const forbidden = (item.forbidden_roles || []).join(", ") || "-";
    ratRow.appendChild(buildStatusBadge("live", `${t("금지 역할", "Blocked")}: ${forbidden}`));
    frag.appendChild(ratRow);

    const missing = item.missing_required_roles || [];
    if (missing.length > 0) {
      const mRow = el("div", "settings-row");
      const mLeft = el("div");
      mLeft.appendChild(el("strong", "", t("누락된 필수 역할", "Missing Required Roles")));
      mLeft.appendChild(el("div", "wb-item-sub", missing.join(", ")));
      mRow.appendChild(mLeft);
      mRow.appendChild(buildStatusBadge("human", t("조치 필요", "Action Needed")));
      frag.appendChild(mRow);
    }

    const hits = item.forbidden_hits || [];
    if (hits.length > 0) {
      const hRow = el("div", "settings-row");
      const hLeft = el("div");
      hLeft.appendChild(
        el("strong", "", t("탐지된 금지 과권한", "Forbidden Over-Privileged Roles Detected"))
      );
      hLeft.appendChild(
        el("div", "wb-item-sub", hits.map((h) => `${h.role_name} (${h.scope})`).join(" · "))
      );
      hRow.appendChild(hLeft);
      hRow.appendChild(buildStatusBadge("sec", t("즉시 회수 권고", "Revoke Recommended")));
      frag.appendChild(hRow);
    }

    const instWrap = el("div");
    const instHead = el("div", "insp-title", t("실측 인스턴스 · Principal ID", "Observed Instances & Principal IDs"));
    instHead.style.fontSize = "12.5px";
    instHead.style.marginBottom = "6px";
    instWrap.appendChild(instHead);
    const instances = item.observed_instances || [];
    if (instances.length === 0) {
      instWrap.appendChild(
        el(
          "div",
          "wb-item-sub",
          item.identity_kind === "none"
            ? t("콘솔 웹(Static Web App)에는 Managed Identity가 부착되지 않습니다.", "No Managed Identity is attached to the Console Static Web App.")
            : t("현재 실측된 Managed Identity 인스턴스가 없습니다.", "No live Managed Identity instance observed yet.")
        )
      );
    } else {
      instances.forEach((inst) => {
        const iRow = el("div", "settings-row");
        const iLeft = el("div");
        iLeft.appendChild(el("strong", "", inst.name));
        const meta = el("div", "wb-item-sub");
        meta.textContent = `Subscription: ${inst.subscription_id || "-"} · RG: ${inst.resource_group || "-"} · Principal ID: ${inst.principal_id || "-"} · Client ID: ${inst.client_id || "-"}`;
        iLeft.appendChild(meta);
        iRow.appendChild(iLeft);
        iRow.appendChild(
          el("span", "cell-mono", (inst.roles || []).map((r) => r.role_name).join(", ") || t("역할 없음", "No roles"))
        );
        instWrap.appendChild(iRow);
      });
    }
    frag.appendChild(instWrap);

    const cliWrap = el("div");
    const cliHead = el("div", "insp-title", t("고객 구독 읽기 전용 확인 명령 (Azure CLI)", "Read-Only Verification Command (Azure CLI)"));
    cliHead.style.fontSize = "12.5px";
    cliHead.style.marginBottom = "6px";
    cliWrap.appendChild(cliHead);
    const pre = el("pre", "cs-code-pre", item.verify_cli || "");
    pre.id = "slIamIdVerifyCliPre";
    pre.style.margin = "0";
    pre.style.whiteSpace = "pre-wrap";
    cliWrap.appendChild(pre);
    frag.appendChild(cliWrap);

    bodyEl.replaceChildren(frag);
    renderTable();
  }

  function renderError(statusInfo) {
    const banner = document.getElementById("slIamIdStatusBanner");
    if (banner) {
      banner.textContent = t(
        `배포 계정 실권한 대조 데이터를 불러오지 못했습니다 (${statusInfo}). [다시 조회]를 눌러 재시도하세요.`,
        `Failed to load deployment identity reconciliation (${statusInfo}). Click Refresh to retry.`
      );
    }
    const tbody = document.getElementById("slIamIdentitiesTbody");
    if (tbody && !state.payload) {
      const tr = el("tr");
      const td = el(
        "td",
        "cell-muted",
        t(
          "서버 응답 오류로 배포 계정 목록을 표시할 수 없습니다.",
          "Unable to display deployment identities due to a server error."
        )
      );
      td.colSpan = 6;
      tr.appendChild(td);
      tbody.replaceChildren(tr);
    }
  }

  function syncStaticLocale() {
    const search = document.getElementById("slIamIdSearch");
    if (search) {
      search.placeholder = t("계정명 · 역할 · 에이전트 검색...", "Search accounts, roles, agents...");
      search.setAttribute("aria-label", t("배포 계정 검색", "Search deployment identities"));
    }
    const scopeLink = document.getElementById("slAzScopeIdentitiesLink");
    if (scopeLink) {
      scopeLink.textContent = t("배포 계정 · 실권한 확인", "Deployment Identities & RBAC");
    }
    const panel = document.getElementById("slIamPanel-identities");
    if (panel) {
      panel.querySelectorAll("[data-i18n-en]").forEach((node) => {
        if (!node.getAttribute("data-i18n-ko")) {
          node.setAttribute("data-i18n-ko", node.textContent || "");
        }
        node.textContent = isEn()
          ? node.getAttribute("data-i18n-en") || ""
          : node.getAttribute("data-i18n-ko") || "";
      });
    }
  }

  async function hydrate(opts) {
    if (state.abortController) {
      try {
        state.abortController.abort();
      } catch (_ignore) {}
    }
    const controller = new AbortController();
    state.abortController = controller;
    if (opts?.signal) {
      if (opts.signal.aborted) {
        controller.abort();
        return null;
      }
      opts.signal.addEventListener("abort", () => controller.abort(), { once: true });
    }
    try {
      const qs = buildQueryParams();
      const res = await fetch(`/api/v4/settings/iam/identities?${qs}`, {
        method: "GET",
        headers: { Accept: "application/json" },
        signal: controller.signal,
      });
      if (!res.ok) {
        renderError(`HTTP ${res.status}`);
        return null;
      }
      const json = await res.json();
      if (state.abortController !== controller) return null;
      if (json && json.deployment_identities) {
        state.payload = json.deployment_identities;
        renderSummary();
        renderTable();
        if (state.selectedId) renderDetail(state.selectedId);
      }
      return json;
    } catch (err) {
      if (err && err.name === "AbortError") return null;
      renderError(t("네트워크 오류", "network error"));
      return null;
    } finally {
      if (state.abortController === controller) {
        state.abortController = null;
      }
    }
  }

  function bindEvents() {
    const modeSel = document.getElementById("slIamIdModeSelect");
    modeSel?.addEventListener("change", () => {
      state.mode = modeSel.value === "blueprint" ? "blueprint" : "live";
      hydrate();
    });

    document.getElementById("slIamIdRefreshBtn")?.addEventListener("click", () => {
      hydrate();
    });

    document.getElementById("slIamIdExportCsvBtn")?.addEventListener("click", () => {
      const qs = new URLSearchParams({ format: "csv", mode: state.mode });
      if (state.category !== "all") qs.set("category", state.category);
      if (state.subscriptionId !== "all") qs.set("subscription_id", state.subscriptionId);
      window.location.assign(`/api/v4/settings/iam/identities/export?${qs.toString()}`);
    });

    document.getElementById("slIamIdExportJsonBtn")?.addEventListener("click", () => {
      const qs = new URLSearchParams({ format: "json", mode: state.mode });
      if (state.category !== "all") qs.set("category", state.category);
      if (state.subscriptionId !== "all") qs.set("subscription_id", state.subscriptionId);
      window.location.assign(`/api/v4/settings/iam/identities/export?${qs.toString()}`);
    });

    const filterBar = document.getElementById("slIamIdFilterBar");
    filterBar?.addEventListener("click", (ev) => {
      const btn = ev.target?.closest?.("[data-iam-id-cat]");
      if (!btn) return;
      state.category = btn.getAttribute("data-iam-id-cat") || "all";
      filterBar.querySelectorAll("[data-iam-id-cat]").forEach((b) => {
        const active = b === btn;
        b.classList.toggle("cs-btn-accent", active);
        b.setAttribute("aria-pressed", active ? "true" : "false");
      });
      hydrate();
    });

    const searchInput = document.getElementById("slIamIdSearch");
    searchInput?.addEventListener("input", () => {
      state.query = searchInput.value || "";
      renderTable();
    });

    const subSel = document.getElementById("slIamIdSubFilter");
    subSel?.addEventListener("change", () => {
      state.subscriptionId = subSel.value || "all";
      hydrate();
    });

    const tbody = document.getElementById("slIamIdentitiesTbody");
    tbody?.addEventListener("click", (ev) => {
      const tr = ev.target?.closest?.("tr[data-iam-identity-id]");
      if (!tr) return;
      renderDetail(tr.getAttribute("data-iam-identity-id"));
    });
    tbody?.addEventListener("keydown", (ev) => {
      if (ev.key !== "Enter" && ev.key !== " ") return;
      const tr = ev.target?.closest?.("tr[data-iam-identity-id]");
      if (!tr) return;
      ev.preventDefault();
      renderDetail(tr.getAttribute("data-iam-identity-id"));
    });

    document.getElementById("slIamIdDetailCloseBtn")?.addEventListener("click", () => {
      const card = document.getElementById("slIamIdDetailCard");
      if (card) card.hidden = true;
      state.selectedId = null;
      renderTable();
    });

    document.getElementById("slIamIdCopyCliBtn")?.addEventListener("click", async () => {
      const pre = document.getElementById("slIamIdVerifyCliPre");
      const text = (pre?.textContent || "").trim();
      if (!text) return;
      let copied = false;
      if (navigator.clipboard?.writeText) {
        try {
          await navigator.clipboard.writeText(text);
          copied = true;
        } catch (_err) {
          copied = false;
        }
      }
      if (!copied) {
        try {
          const ta = document.createElement("textarea");
          ta.value = text;
          ta.style.position = "fixed";
          ta.style.opacity = "0";
          document.body.appendChild(ta);
          ta.select();
          copied = document.execCommand("copy");
          document.body.removeChild(ta);
        } catch (_err) {
          copied = false;
        }
      }
      const btn = document.getElementById("slIamIdCopyCliBtn");
      if (btn) {
        const orig = t("검증 CLI 복사", "Copy Verify CLI");
        btn.textContent = copied ? t("복사됨 ✓", "Copied ✓") : t("복사 실패", "Copy Failed");
        window.setTimeout(() => {
          btn.textContent = orig;
        }, 1600);
      }
    });

    document
      .querySelector("[data-iam-subtab=\"iam-identities\"]")
      ?.addEventListener("click", () => {
        if (!state.payload) hydrate();
      });

    syncStaticLocale();
    if (typeof MutationObserver !== "undefined" && document.documentElement) {
      const mo = new MutationObserver(() => {
        syncStaticLocale();
        if (state.payload) {
          renderSummary();
          renderTable();
          if (state.selectedId) renderDetail(state.selectedId);
        }
      });
      mo.observe(document.documentElement, { attributes: true, attributeFilter: ["lang"] });
    }
  }

  window.fdaiSettingsDeploymentIdentities = {
    hydrate,
  };

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", bindEvents, { once: true });
  } else {
    bindEvents();
  }
})();
