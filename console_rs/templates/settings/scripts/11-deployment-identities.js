(function () {
  "use strict";

  const state = {
    mode: "live",
    category: "all",
    statusFilter: "all",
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
    if (window.fdaiV1I18n?.t) return window.fdaiV1I18n.t(ko, en);
    return isEn() ? en : ko;
  }

  function el(tag, className, text) {
    const node = document.createElement(tag);
    if (className) node.className = className;
    if (text != null) node.textContent = String(text);
    return node;
  }

  async function copyTextSafe(text) {
    const clean = String(text || "").trim();
    if (!clean) return false;
    if (navigator.clipboard?.writeText) {
      try {
        await navigator.clipboard.writeText(clean);
        return true;
      } catch (_err) {
        // Fallback below
      }
    }
    try {
      const ta = document.createElement("textarea");
      ta.value = clean;
      ta.style.position = "fixed";
      ta.style.opacity = "0";
      document.body.appendChild(ta);
      ta.select();
      const ok = document.execCommand("copy");
      document.body.removeChild(ta);
      return Boolean(ok);
    } catch (_err) {
      return false;
    }
  }

  function statusMeta(code) {
    switch (code) {
      case "verified":
        return { tone: "live", label: t("정상 일치", "Verified") };
      case "no_identity_required":
        return { tone: "live", label: t("MI 미부착 (정상)", "No MI Required") };
      case "missing_roles":
        return { tone: "human", label: t("필수 권한 누락", "Missing Roles") };
      case "scope_escalated":
        return { tone: "human", label: t("스코프 확장", "Scope Escalated") };
      case "unexpected_roles":
        return { tone: "human", label: t("미계획 권한", "Unexpected Roles") };
      case "over_privileged":
        return { tone: "sec", label: t("과권한 경고", "Over-Privileged") };
      case "not_deployed":
        return { tone: "neutral", label: t("미배포 / 비활성", "Not Deployed") };
      default:
        return { tone: "neutral", label: t("미측정 (설계 명세)", "Blueprint / Unmeasured") };
    }
  }

  function diffStatusMeta(code) {
    switch (code) {
      case "satisfied":
        return { tone: "live", label: t("충족", "Satisfied") };
      case "scope_escalated":
        return { tone: "human", label: t("스코프 확장", "Scope Escalated") };
      case "missing_required":
        return { tone: "sec", label: t("필수 누락", "Missing Required") };
      case "optional_not_assigned":
        return { tone: "neutral", label: t("선택 (미할당)", "Optional (Off)") };
      case "forbidden":
        return { tone: "sec", label: t("금지 역할 위반", "Forbidden Violation") };
      case "unexpected":
        return { tone: "human", label: t("미계획 추가", "Unexpected Extra") };
      default:
        return { tone: "neutral", label: String(code || "-") };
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
      forbidden: t("금지", "Forbidden"),
      unplanned: t("미선언", "Unplanned"),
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
    if (state.statusFilter && state.statusFilter !== "all") p.set("status", state.statusFilter);
    if (state.subscriptionId && state.subscriptionId !== "all") {
      p.set("subscription_id", state.subscriptionId);
    }
    const q = (state.query || "").trim();
    if (q) p.set("q", q);
    return p.toString();
  }

  function renderReadiness(data) {
    const verdictEl = document.getElementById("slIamIdVerdictBadge");
    const scoreEl = document.getElementById("slIamIdPostureScore");
    const freshEl = document.getElementById("slIamIdFreshnessBadge");
    const digestEl = document.getElementById("slIamIdAuditDigest");
    const invGrid = document.getElementById("slIamIdInvariantsGrid");

    const verdict = data.readiness_verdict || "BLUEPRINT_ONLY";
    const verdictMap = {
      PASS: { tone: "live", label: t("배포 승인 가능 (PASS)", "Ready / PASS") },
      WARN: { tone: "human", label: t("보완 권고 (WARN)", "Caution / WARN") },
      BLOCK: { tone: "sec", label: t("배포 보류 권고 (BLOCK)", "Blocked / BLOCK") },
      BLUEPRINT_ONLY: { tone: "neutral", label: t("설계 명세 (BLUEPRINT)", "Blueprint Spec") },
    };
    const vm = verdictMap[verdict] || verdictMap.BLUEPRINT_ONLY;
    if (verdictEl) {
      verdictEl.className = "cs-status-inline tone-" + vm.tone;
      verdictEl.replaceChildren(el("span", "cs-dot"), document.createTextNode(vm.label));
    }
    if (scoreEl) {
      const sc = data.posture_score_100 != null ? data.posture_score_100 : "-";
      scoreEl.textContent = `${t("보안 점수", "Posture")}: ${sc} / 100`;
    }

    const fr = data.evidence_freshness || {};
    const frMap = {
      fresh: { tone: "live", label: t("신선 (<1시간)", "Fresh (<1h)") },
      aging: { tone: "human", label: t("경과 (<24시간)", "Aging (<24h)") },
      stale: { tone: "sec", label: t("오래됨 (>24시간)", "Stale (>24h)") },
      unmeasured: { tone: "neutral", label: t("미측정", "Unmeasured") },
    };
    const fm = frMap[fr.freshness_status] || frMap.unmeasured;
    if (freshEl) {
      freshEl.className = "cs-status-inline tone-" + fm.tone;
      const tsSuffix = fr.last_synced_at_utc ? ` · ${fr.last_synced_at_utc}` : "";
      freshEl.replaceChildren(
        el("span", "cs-dot"),
        document.createTextNode(`${t("증거 신선도", "Freshness")}: ${fm.label}${tsSuffix}`)
      );
    }

    if (digestEl) {
      const fullDigest = data.audit_digest_sha256 || "";
      digestEl.textContent = fullDigest
        ? `SHA-256: ${fullDigest.slice(0, 12)}…`
        : "SHA-256: -";
      digestEl.title = fullDigest;
    }

    if (invGrid) {
      const invariants = Array.isArray(data.security_invariants) ? data.security_invariants : [];
      const frag = document.createDocumentFragment();
      invariants.forEach((inv) => {
        const card = el("div");
        card.style.padding = "8px 10px";
        card.style.border = "1px solid var(--border-subtle,rgba(148,163,184,0.22))";
        card.style.borderRadius = "8px";
        card.style.display = "grid";
        card.style.gap = "4px";
        const tone =
          inv.status === "pass"
            ? "live"
            : inv.status === "warn"
            ? "human"
            : inv.status === "fail"
            ? "sec"
            : "neutral";
        const label =
          inv.status === "pass"
            ? t("충족", "PASS")
            : inv.status === "warn"
            ? t("주의", "WARN")
            : inv.status === "fail"
            ? t("위반", "FAIL")
            : t("설계", "SPEC");
        const top = el("div");
        top.style.display = "flex";
        top.style.justifyContent = "space-between";
        top.style.alignItems = "center";
        top.style.gap = "6px";
        const titleNode = el("strong", "", isEn() ? inv.title_en : inv.title_ko);
        titleNode.style.fontSize = "12px";
        top.appendChild(titleNode);
        top.appendChild(buildStatusBadge(tone, label));
        card.appendChild(top);
        const detail = el("div", "wb-item-sub", isEn() ? inv.detail_en : inv.detail_ko);
        detail.style.fontSize = "11.5px";
        card.appendChild(detail);
        frag.appendChild(card);
      });
      invGrid.replaceChildren(frag);
    }
  }

  function renderSubMatrix(data) {
    const wrap = document.getElementById("slIamIdSubMatrixWrap");
    const meta = document.getElementById("slIamIdSubMatrixMeta");
    const tbody = document.getElementById("slIamIdSubMatrixBody");
    if (!wrap || !meta || !tbody) return;
    const rows = Array.isArray(data.per_subscription_matrix) ? data.per_subscription_matrix : [];
    wrap.hidden = rows.length === 0;
    meta.textContent = `${rows.length}${t("개 구독", " sub(s)")}`;
    if (rows.length === 0) {
      tbody.replaceChildren();
      return;
    }
    const frag = document.createDocumentFragment();
    rows.forEach((r) => {
      const isSelected = state.subscriptionId === r.subscription_id;
      const tr = el("tr", "sl-selectable" + (isSelected ? " is-selected" : ""));
      tr.tabIndex = 0;
      tr.style.cursor = "pointer";
      tr.setAttribute("data-sub-matrix-id", r.subscription_id);
      tr.setAttribute("aria-selected", isSelected ? "true" : "false");

      const tdSub = el("td", "cell-mono", r.subscription_id);
      tdSub.style.fontSize = "12px";
      tr.appendChild(tdSub);

      tr.appendChild(el("td", "cell-num", `${r.observed_mi_count ?? 0}${t("개", "")}`));

      const tdQuota = el("td");
      const qTone =
        r.quota_status === "critical" ? "sec" : r.quota_status === "warning" ? "human" : "live";
      tdQuota.appendChild(
        buildStatusBadge(
          qTone,
          `${r.role_assignment_count ?? 0} / ${r.role_assignment_limit ?? 4000} (${r.utilization_pct ?? 0}%)`
        )
      );
      tr.appendChild(tdQuota);

      const tdComp = el("td");
      const parts = [];
      if (r.compliant_identities) parts.push(`${t("정상", "OK")} ${r.compliant_identities}`);
      if (r.missing_role_identities) parts.push(`${t("누락", "Missing")} ${r.missing_role_identities}`);
      if (r.scope_escalated_identities) parts.push(`${t("스코프확장", "Scope")} ${r.scope_escalated_identities}`);
      if (r.over_privileged_identities) parts.push(`${t("과권한", "Forbidden")} ${r.over_privileged_identities}`);
      if (r.unmatched_high_priv_count) {
        parts.push(`${t("미등록 고권한", "Unmatched Priv")} ${r.unmatched_high_priv_count}`);
      }
      tdComp.appendChild(
        el(
          "span",
          r.over_privileged_identities || r.unmatched_high_priv_count ? "cell-strong" : "wb-item-sub",
          parts.length ? parts.join(" · ") : t("관측된 매니페스트 MI 없음", "No manifest MI observed")
        )
      );
      tr.appendChild(tdComp);
      frag.appendChild(tr);
    });
    tbody.replaceChildren(frag);
  }

  function renderSummary() {
    const data = state.payload;
    if (!data) return;
    renderReadiness(data);
    renderSubMatrix(data);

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
    const alertIds = Array.isArray(data.identities)
      ? data.identities.filter((it) =>
          ["over_privileged", "scope_escalated", "missing_roles", "unexpected_roles"].includes(
            it.verification_status
          )
        ).length
      : 0;
    const alerts =
      (sum.alert_identities_count != null
        ? sum.alert_identities_count
        : Math.max(
            alertIds,
            (sum.over_privileged_count ?? 0) + (sum.scope_escalated_count ?? 0),
            sum.missing_roles_count ?? 0
          )) + (sum.unmatched_high_priv_count ?? 0);
    setText("slIamIdAlertCount", data.db_measured ? `${alerts}${t("건", "")}` : t("미측정", "Unmeasured"));
    const maxRa =
      sum.max_subscription_role_assignments != null
        ? sum.max_subscription_role_assignments
        : sum.total_subscription_role_assignments;
    if (data.db_measured && maxRa != null) {
      const pct = sum.role_assignment_utilization_pct != null ? ` (${sum.role_assignment_utilization_pct}%)` : "";
      const truncNote = sum.role_assignments_truncated ? t(" · 상한 절단 주의", " · truncated") : "";
      setText("slIamIdRaUtil", `${maxRa} / ${sum.role_assignment_limit ?? 4000}${pct}${truncNote}`);
    } else {
      setText("slIamIdRaUtil", t("미측정 (한도 4,000)", "Unmeasured (4,000 limit)"));
    }

    const banner = document.getElementById("slIamIdStatusBanner");
    if (banner) {
      if (data.mode === "blueprint") {
        banner.textContent = t(
          "배포 예정 명세(Blueprint) 모드입니다. 고객 구독 배포 전 보안팀 사전 검토 및 권한 명세서 제출에 활용하세요. (매니페스트 다이제스트: " +
            (data.manifest_digest || "-") +
            ")",
          "Blueprint pre-deploy mode. Use this specification for customer security review prior to deployment. (Digest: " +
            (data.manifest_digest || "-") +
            ")"
        );
      } else if (!data.db_measured) {
        banner.textContent = t(
          "현재 고객 구독 온톨로지 DB가 연결되지 않아 실측값이 미측정 상태입니다. 설계 기대 권한 명세를 먼저 확인할 수 있으며, 구독 연결 후 실권한이 자동 대조됩니다.",
          "Customer subscription ontology DB is not currently connected; displaying expected blueprint roles until live telemetry is connected."
        );
      } else {
        const subCnt = Array.isArray(sum.distinct_subscriptions) ? sum.distinct_subscriptions.length : 0;
        banner.textContent = t(
          `실구독 온톨로지 DB 기준 ${subCnt}개 구독의 Managed Identity와 Role Assignment를 대조 완료했습니다. (정상 ${sum.verified_count ?? 0} · 스코프 확장 ${sum.scope_escalated_count ?? 0} · 누락 ${sum.missing_roles_count ?? 0} · 과권한 ${sum.over_privileged_count ?? 0} · 미계획 권한 ${sum.unexpected_roles_count ?? 0} · 미등록 고권한 ${sum.unmatched_high_priv_count ?? 0})`,
          `Reconciled live Managed Identities and Role Assignments across ${subCnt} subscription(s). (Verified ${sum.verified_count ?? 0}, Scope Escalated ${sum.scope_escalated_count ?? 0}, Missing ${sum.missing_roles_count ?? 0}, Over-Privileged ${sum.over_privileged_count ?? 0}, Unexpected Roles ${sum.unexpected_roles_count ?? 0}, Unmatched Privileged ${sum.unmatched_high_priv_count ?? 0})`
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
      const critCount = unmatched.filter((u) => u.risk_level === "critical").length;
      if (critCount > 0) unmatchedWrap.open = true;
      unmatchedMeta.textContent =
        critCount > 0
          ? `${unmatched.length}${t("건", "")} · ${t("고권한 치명", "Critical")} ${critCount}${t("건", "")}`
          : `${unmatched.length}${t("건", "")}`;
      const frag = document.createDocumentFragment();
      unmatched.forEach((u) => {
        const row = el("div", "settings-row");
        row.style.flexWrap = "wrap";
        row.style.gap = "8px";
        const left = el("div");
        const titleRow = el("div");
        titleRow.style.display = "flex";
        titleRow.style.alignItems = "center";
        titleRow.style.gap = "8px";
        titleRow.style.flexWrap = "wrap";
        titleRow.appendChild(el("strong", "", u.name));
        const rTone =
          u.risk_level === "critical" ? "sec" : u.risk_level === "warning" ? "human" : "neutral";
        const rLabel =
          u.risk_level === "critical"
            ? t("치명 · 미등록 고권한", "CRITICAL · High Privilege")
            : u.risk_level === "warning"
            ? t("검토 필요", "Review")
            : t("정보", "Info");
        titleRow.appendChild(buildStatusBadge(rTone, rLabel));
        left.appendChild(titleRow);
        left.appendChild(
          el(
            "div",
            "wb-item-sub",
            `${t("구독", "Sub")}: ${u.subscription_id || "-"} · RG: ${u.resource_group || "-"} · Principal: ${u.principal_id || "-"}`
          )
        );
        if (u.verify_cli) {
          const cli = el("div", "cell-mono", u.verify_cli);
          cli.style.fontSize = "11px";
          cli.style.marginTop = "2px";
          left.appendChild(cli);
        }
        row.appendChild(left);
        const right = el("div");
        right.style.display = "flex";
        right.style.alignItems = "center";
        right.style.gap = "8px";
        right.style.flexWrap = "wrap";
        right.appendChild(el("span", "cell-mono", (u.observed_roles || []).join(", ") || "-"));
        if (u.verify_cli) {
          const cpBtn = el("button", "cs-btn cs-btn-sm", t("CLI 복사", "Copy CLI"));
          cpBtn.type = "button";
          cpBtn.addEventListener("click", async () => {
            const ok = await copyTextSafe(u.verify_cli);
            cpBtn.textContent = ok ? t("복사됨 ✓", "Copied ✓") : t("실패", "Failed");
            window.setTimeout(() => {
              cpBtn.textContent = t("CLI 복사", "Copy CLI");
            }, 1400);
          });
          right.appendChild(cpBtn);
        }
        row.appendChild(right);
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
        (item.observed_instances || [])
          .map((i) => `${i.name} ${i.principal_id} ${i.resource_group} ${i.subscription_id}`)
          .join(" "),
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
        tdObs.appendChild(el("span", "cell-muted", t("MI 미부착 확인", "No MI attached")));
      } else if (!state.payload.db_measured || state.payload.mode === "blueprint") {
        tdObs.appendChild(el("span", "cell-muted", t("실측 대기 (Blueprint)", "Pending live scan")));
      } else if (obsCount === 0) {
        tdObs.appendChild(el("span", "cell-muted", t("미탐지 (0개)", "Not observed (0)")));
      } else {
        tdObs.appendChild(
          el("div", "cell-strong", `${obsCount}${t("개 MI", " MI(s)")} · ${actualRoles.length}${t("종 역할", " role(s)")}`)
        );
        if (actualRoles.length > 0) {
          const rList = el("div", "wb-item-sub", actualRoles.join(", "));
          rList.style.fontSize = "11.5px";
          tdObs.appendChild(rList);
        }
        const escCnt = (item.scope_escalations || []).filter((e) => e.severity !== "low").length;
        const unexpCnt = (item.unexpected_roles || []).length;
        const missCnt = (item.missing_required_roles || []).length;
        const notes = [];
        if (escCnt > 0) notes.push(`${t("스코프 확장", "Scope")} ${escCnt}`);
        if (unexpCnt > 0) notes.push(`${t("미계획", "Extra")} ${unexpCnt}`);
        if (missCnt > 0) notes.push(`${t("누락", "Missing")} ${missCnt}`);
        if (notes.length > 0) {
          const noteEl = el("div", "wb-item-sub", notes.join(" · "));
          noteEl.style.fontSize = "11px";
          tdObs.appendChild(noteEl);
        }
      }
      tr.appendChild(tdObs);

      const tdStatus = el("td");
      const meta = statusMeta(item.verification_status);
      tdStatus.appendChild(buildStatusBadge(meta.tone, meta.label));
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

    const escs = item.scope_escalations || [];
    if (escs.length > 0) {
      const eRow = el("div", "settings-row");
      const eLeft = el("div");
      eLeft.appendChild(el("strong", "", t("탐지된 스코프 확장 (Scope Creep)", "Scope Escalations Detected")));
      eLeft.appendChild(
        el(
          "div",
          "wb-item-sub",
          escs
            .map(
              (e) =>
                `${e.role_name}: ${t("기대", "expected")} ${scopeLabel(e.expected_scope_kind)} -> ${t("실측", "actual")} ${e.actual_scope_level} (${e.severity})`
            )
            .join(" · ")
        )
      );
      eRow.appendChild(eLeft);
      eRow.appendChild(
        buildStatusBadge(
          escs.some((e) => e.severity === "high") ? "sec" : "human",
          t("범위 축소 권고", "Narrow Scope")
        )
      );
      frag.appendChild(eRow);
    }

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

    const unexps = item.unexpected_roles || [];
    if (unexps.length > 0) {
      const uRow = el("div", "settings-row");
      const uLeft = el("div");
      uLeft.appendChild(el("strong", "", t("매니페스트 미선언 추가 권한", "Unexpected Extra Roles")));
      uLeft.appendChild(
        el("div", "wb-item-sub", unexps.map((u) => `${u.role_name} [${u.severity}] (${u.scope})`).join(" · "))
      );
      uRow.appendChild(uLeft);
      uRow.appendChild(buildStatusBadge("human", t("드리프트 검토", "Drift Review")));
      frag.appendChild(uRow);
    }

    const diffRows = Array.isArray(item.role_diff_rows) ? item.role_diff_rows : [];
    if (diffRows.length > 0) {
      const diffWrap = el("div");
      const diffHead = el(
        "div",
        "insp-title",
        t("설계 vs 실측 권한 대조표 (Expected vs Actual Diff)", "Expected vs Actual Role Diff")
      );
      diffHead.style.fontSize = "12.5px";
      diffHead.style.marginBottom = "6px";
      diffWrap.appendChild(diffHead);

      const tblWrap = el("div", "table-wrap");
      const tbl = el("table", "cs-table");
      const thead = el("thead");
      const htr = el("tr");
      [
        t("역할명", "Role"),
        t("기대 범위", "Expected Scope"),
        t("실측 할당 범위", "Observed Scope(s)"),
        t("대조 결과", "Diff Status"),
      ].forEach((lbl) => {
        const th = el("th", "", lbl);
        th.scope = "col";
        htr.appendChild(th);
      });
      thead.appendChild(htr);
      tbl.appendChild(thead);

      const tb = el("tbody");
      diffRows.forEach((dr) => {
        const rtr = el("tr");
        const tdRole = el("td");
        tdRole.appendChild(el("code", "", dr.role_name || "-"));
        const purp = isEn() ? dr.purpose_en : dr.purpose_ko;
        if (purp) {
          const pEl = el("div", "wb-item-sub", purp);
          pEl.style.fontSize = "11px";
          tdRole.appendChild(pEl);
        }
        rtr.appendChild(tdRole);
        rtr.appendChild(el("td", "", scopeLabel(dr.expected_scope_kind || "-")));
        const scopes = Array.isArray(dr.actual_scopes) ? dr.actual_scopes : [];
        const tdSc = el("td", "cell-mono", scopes.length ? scopes.join(" | ") : "-");
        tdSc.style.fontSize = "11px";
        tdSc.style.wordBreak = "break-all";
        rtr.appendChild(tdSc);
        const dm = diffStatusMeta(dr.status);
        const tdSt = el("td");
        tdSt.appendChild(buildStatusBadge(dm.tone, dm.label));
        rtr.appendChild(tdSt);
        tb.appendChild(rtr);
      });
      tbl.appendChild(tb);
      tblWrap.appendChild(tbl);
      diffWrap.appendChild(tblWrap);
      frag.appendChild(diffWrap);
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

    if (item.remediation_cli) {
      const remWrap = el("div");
      const remHead = el(
        "div",
        "insp-title",
        t("인간 감사자 검토 · 시정용 명령 템플릿 (콘솔 자동 실행 불가)", "Human-Reviewed Remediation CLI Template (Never Auto-Executed)")
      );
      remHead.style.fontSize = "12.5px";
      remHead.style.marginBottom = "6px";
      remWrap.appendChild(remHead);
      const remPre = el("pre", "cs-code-pre", item.remediation_cli);
      remPre.id = "slIamIdRemediationCliPre";
      remPre.style.margin = "0";
      remPre.style.whiteSpace = "pre-wrap";
      remWrap.appendChild(remPre);
      frag.appendChild(remWrap);
    }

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
      search.placeholder = t(
        "계정명 · 역할 · 에이전트 · Principal ID 검색...",
        "Search accounts, roles, agents, Principal ID..."
      );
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
        const target = isEn() ? node.getAttribute("data-i18n-en") : node.getAttribute("data-i18n-ko");
        if (target != null) node.textContent = target;
      });
    }
  }

  async function hydrate() {
    const tbody = document.getElementById("slIamIdentitiesTbody");
    if (!tbody) return;
    if (state.abortController) {
      try {
        state.abortController.abort();
      } catch (_err) {
        // Ignore abort race
      }
    }
    const controller = typeof AbortController !== "undefined" ? new AbortController() : null;
    state.abortController = controller;
    try {
      const qs = buildQueryParams();
      const resp = await fetch(`/api/v1/settings/iam/identities?${qs}`, {
        credentials: "same-origin",
        headers: { Accept: "application/json" },
        signal: controller ? controller.signal : undefined,
      });
      if (!resp.ok) {
        renderError(`HTTP ${resp.status}`);
        return;
      }
      const data = await resp.json();
      if (state.abortController !== controller) return;
      state.payload = data.deployment_identities || null;
      if (!state.payload) {
        renderError(t("응답 페이로드 누락", "missing payload"));
        return;
      }
      renderSummary();
      renderTable();
      if (state.selectedId) renderDetail(state.selectedId);
    } catch (err) {
      if (err && err.name === "AbortError") return;
      renderError(t("네트워크 오류", "network error"));
    }
  }

  function bindEvents() {
    const modeSelect = document.getElementById("slIamIdModeSelect");
    const refreshBtn = document.getElementById("slIamIdRefreshBtn");
    const exportCsvBtn = document.getElementById("slIamIdExportCsvBtn");
    const exportJsonBtn = document.getElementById("slIamIdExportJsonBtn");
    const searchInput = document.getElementById("slIamIdSearch");
    const statusFilter = document.getElementById("slIamIdStatusFilter");
    const subFilter = document.getElementById("slIamIdSubFilter");
    const filterBar = document.getElementById("slIamIdFilterBar");
    const tbody = document.getElementById("slIamIdentitiesTbody");
    const subMatrixBody = document.getElementById("slIamIdSubMatrixBody");

    modeSelect?.addEventListener("change", () => {
      state.mode = modeSelect.value || "live";
      hydrate();
    });
    refreshBtn?.addEventListener("click", () => hydrate());
    exportCsvBtn?.addEventListener("click", () => {
      window.location.href = `/api/v1/settings/iam/identities/export?format=csv&${buildQueryParams()}`;
    });
    exportJsonBtn?.addEventListener("click", () => {
      window.location.href = `/api/v1/settings/iam/identities/export?format=json&${buildQueryParams()}`;
    });
    searchInput?.addEventListener("input", () => {
      state.query = searchInput.value || "";
      renderTable();
    });
    statusFilter?.addEventListener("change", () => {
      state.statusFilter = statusFilter.value || "all";
      hydrate();
    });
    subFilter?.addEventListener("change", () => {
      state.subscriptionId = subFilter.value || "all";
      hydrate();
    });

    const selectSubFromMatrix = (subId) => {
      if (!subId) return;
      state.subscriptionId = state.subscriptionId === subId ? "all" : subId;
      if (subFilter) subFilter.value = state.subscriptionId;
      hydrate();
    };
    subMatrixBody?.addEventListener("click", (ev) => {
      const tr = ev.target?.closest?.("tr[data-sub-matrix-id]");
      if (tr) selectSubFromMatrix(tr.getAttribute("data-sub-matrix-id"));
    });
    subMatrixBody?.addEventListener("keydown", (ev) => {
      if (ev.key !== "Enter" && ev.key !== " ") return;
      const tr = ev.target?.closest?.("tr[data-sub-matrix-id]");
      if (!tr) return;
      ev.preventDefault();
      selectSubFromMatrix(tr.getAttribute("data-sub-matrix-id"));
    });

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

    document.getElementById("slIamIdCopyDigestBtn")?.addEventListener("click", async () => {
      const fullDigest = state.payload?.audit_digest_sha256 || "";
      if (!fullDigest) return;
      const copied = await copyTextSafe(fullDigest);
      const btn = document.getElementById("slIamIdCopyDigestBtn");
      if (btn) {
        const orig = t("감사 해시 복사", "Copy Audit Digest");
        btn.textContent = copied ? t("복사됨 ✓", "Copied ✓") : t("복사 실패", "Copy Failed");
        window.setTimeout(() => {
          btn.textContent = orig;
        }, 1600);
      }
    });

    document.getElementById("slIamIdCopyCliBtn")?.addEventListener("click", async () => {
      const pre = document.getElementById("slIamIdVerifyCliPre");
      const copied = await copyTextSafe(pre?.textContent || "");
      const btn = document.getElementById("slIamIdCopyCliBtn");
      if (btn) {
        const orig = t("검증 CLI 복사", "Copy Verify CLI");
        btn.textContent = copied ? t("복사됨 ✓", "Copied ✓") : t("복사 실패", "Copy Failed");
        window.setTimeout(() => {
          btn.textContent = orig;
        }, 1600);
      }
    });

    document.getElementById("slIamIdCopyRemBtn")?.addEventListener("click", async () => {
      const pre = document.getElementById("slIamIdRemediationCliPre");
      const copied = await copyTextSafe(pre?.textContent || "");
      const btn = document.getElementById("slIamIdCopyRemBtn");
      if (btn) {
        const orig = t("시정 CLI 복사", "Copy Remediation CLI");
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
