// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ── 8. Cross-panel Jump Buttons & Row Delegation ───── */
    document.addEventListener("click", (e) => {
      if (!(e.target instanceof Element)) return;
      const jumpBtn = e.target.closest("[data-jump-panel]");
      if (jumpBtn) {
        const pid = jumpBtn.getAttribute("data-jump-panel");
        if (pid) {
          if (window.fdaiNavigatePanel) window.fdaiNavigatePanel(pid);
          else location.hash = `tab=${pid}`;
        }
        return;
      }
      const scopeRow = e.target.closest("[data-scope-item]");
      if (scopeRow) {
        const sid = scopeRow.getAttribute("data-scope-item") || "";
        scopeRow.closest("tbody")?.querySelectorAll("tr").forEach((tr) => tr.classList.toggle("is-selected", tr === scopeRow));
        if (sid && activeGovernancePanelId() === "scope") selSetItem(sid);
        return;
      }
    });

    /* ── 9. Pure-Rust Live API Hydration Bridge (/api/v1/governance/*) ────── */
    const PANEL_API_MAP = {
      "rules": "/api/v1/governance/rules",
      "trust-routing": "/api/v1/governance/trust-routing",
      "scope": "/api/v1/governance/scope",
      "blast-radius": "/api/v1/governance/blast-radius",
      "promotion-gates": "/api/v1/governance/promotion-gates",
      "change-policies": "/api/v1/changes/policies",
      "workflow-builder": "/api/v1/governance/workflows",
      "automation-blueprints": "/api/v1/operations/automation-blueprints",
      "knowledge": "/api/v1/governance/knowledge",
      "repositories": "/api/v1/governance/knowledge",
      "documents": "/api/v1/governance/documents"
    };
    let lastLivePulse = null;
    let lastPulseTickHandled = -1;
    let livePulseRefreshing = false;

    function shortRefName(ref) {
      const s = String(ref || "").trim();
      if (!s) return "";
      const parts = s.split("/").filter(Boolean);
      return parts.length ? parts[parts.length - 1] : s;
    }

    // The head of an inline inspector is written once from its aria-label. Name the open item instead.
    function setGovInspectorTitle(aside, title) {
      const text = String(title || "").trim();
      const head = aside?.querySelector(".cs-float-inline-title");
      if (head && text) head.textContent = text;
    }

    // First card of an inline inspector: what the open item is, in one or two sentences.
    function setGovInspectorSummary(aside, text) {
      if (!aside) return;
      let card = aside.querySelector(":scope > .drawer-summary-card[data-gov-summary]");
      if (!card) {
        card = mkGovSummaryCard("");
        card.setAttribute("data-gov-summary", "1");
        const head = aside.querySelector(":scope > .cs-float-inline-head");
        if (head) head.after(card);
        else aside.prepend(card);
      }
      fillGovSummary(card, text);
      card.hidden = !card.textContent;
    }

    // One element per sentence, so the English catalog translates each sentence on its own.
    function fillGovSummary(card, text) {
      clearEl(card);
      String(text || "").split(/(?<=[.])\s+/).filter(Boolean).forEach((sentence, idx) => {
        if (idx) card.appendChild(document.createTextNode(" "));
        card.appendChild(mkEl("span", null, sentence));
      });
    }

    function mkGovSummaryCard(text) {
      const card = mkEl("div", { className: "drawer-summary-card" });
      fillGovSummary(card, text);
      return card;
    }

    function renderLiveBadgeWithPulse(panelId, state, source) {
      const badge = document.getElementById("govLiveStatusBadge");
      if (!badge) return;
      if (lastLivePulse && lastLivePulse.measurement_status === "measured") {
        const resCnt = lastLivePulse.azure_resources_total;
        const resText = typeof resCnt === "number" ? `리소스 ${resCnt.toLocaleString("ko-KR")}개` : "리소스 수 미측정";
        const lat = lastLivePulse.db_latency_ms != null ? `${lastLivePulse.db_latency_ms}ms` : "-";
        const ll = lastLivePulse.latest_lineage || null;
        const latestShort = ll && ll.subject_ref ? shortRefName(ll.subject_ref) : "";
        const mutKo = ll && ll.mutation_kind ? hMode(ll.mutation_kind) : "";
        setBadgeEl(
          badge,
          "live",
          "실시간",
          true
        );
        badge.setAttribute(
          "data-ut-tip",
          latestShort
            ? `실시간 원장 동기화 정상 · 최근 대상: ${latestShort}${mutKo ? ` (${mutKo})` : ""} · DB 응답 ${lat}`
            : `실시간 원장 동기화 정상 · 관측 ${resText} · DB 응답 ${lat}`
        );
        return;
      }
      const srcSuffix = source === "postgres-direct" ? " · 실DB" : (source === "operator-service" ? " · 운영 API" : "");
      if (state === "measured") {
        setBadgeEl(badge, "live", "실시간", true);
      } else if (state === "partial") {
        setBadgeEl(badge, "sre", `부분 실측${srcSuffix}`, true);
      } else if (state === "loading") {
        setBadgeEl(badge, "neutral", "연결 확인 중", true);
      } else {
        setBadgeEl(badge, "neutral", "미측정 · 연결 대기", true);
      }
    }

    function updateLiveStatusBadge(panelId, state, source) {
      renderLiveBadgeWithPulse(panelId, state, source);
    }

    function updateHeaderSubFilterFromScopes(scopes) {
      const sel = document.querySelector("select[data-sub-filter]");
      if (!sel || !Array.isArray(scopes) || !scopes.length) return;
      const unique = [...new Set(scopes.filter(Boolean).map(String))];
      if (!unique.length) return;
      const prev = sel.value;
      clearEl(sel);
      sel.appendChild(mkEl("option", { value: "all" }, `구독: 전체 실측 스코프 (${unique.length})`));
      unique.forEach((s) => {
        const shortLbl = window.fdaiV1Humanize && typeof window.fdaiV1Humanize.shortSubscription === "function"
          ? window.fdaiV1Humanize.shortSubscription(s)
          : s;
        const optLbl = /^구독\b/.test(shortLbl) ? shortLbl : `구독: ${shortLbl}`;
        sel.appendChild(mkEl("option", { value: s, title: s }, optLbl));
      });
      sel.value = unique.includes(prev) ? prev : "all";
    }

    function setPanelStatPillValues(panelId, values) {
      const panel = document.querySelector(`.panel-view[data-panel-id="${panelId}"]`);
      if (!panel) return;
      const pills = panel.querySelectorAll(".stat-strip .stat-pill .stat-pill-v");
      values.forEach((val, idx) => {
        if (val != null && pills[idx]) {
          pills[idx].textContent = String(val);
        }
      });
    }
    function iconForResourceType(resType, ref) {
      if (typeof window.fdaiResolveAzureIcon === "function") {
        return window.fdaiResolveAzureIcon(resType, "", ref);
      }
      const t = String(resType || "").toLowerCase();
      if (t.includes("resource-group") || t.includes("resourcegroup")) return "/azure-icons/resource-groups.svg";
      if (t.includes("subscription")) return "/azure-icons/subscriptions.svg";
      if (t.includes("kubernetes") || t.includes("managedcluster")) return "/azure-icons/kubernetes-services.svg";
      if (t.includes("containerapp") || t.includes("container-app")) return "/azure-icons/container-apps.svg";
      if (t.includes("postgres")) return "/azure-icons/postgresql.svg";
      if (t.includes("cosmos")) return "/azure-icons/cosmos-db.svg";
      if (t.includes("mysql")) return "/azure-icons/mysql-server.svg";
      if (t.includes("sql")) return "/azure-icons/sql-database.svg";
      if (t.includes("keyvault") || t.includes("key-vault") || t.includes("secret-store") || t.includes("vault")) return "/azure-icons/key-vault.svg";
      if (t.includes("redis") || t.includes("cache")) return "/azure-icons/cache-redis.svg";
      if (t.includes("disk")) return "/azure-icons/disks.svg";
      if (t.includes("storage") || t.includes("blob")) return "/azure-icons/storage-account.svg";
      if (t.includes("servicebus") || t.includes("service-bus")) return "/azure-icons/service-bus.svg";
      if (t.includes("eventhub") || t.includes("event-hub")) return "/azure-icons/event-hubs.svg";
      if (t.includes("waf")) return "/azure-icons/waf-policy.svg";
      if (t.includes("firewall")) return "/azure-icons/firewall.svg";
      if (t.includes("load-balancer") || t.includes("loadbalancer")) return "/azure-icons/load-balancer.svg";
      if (t.includes("apim") || t.includes("apimanagement") || t.includes("api-gateway")) return "/azure-icons/api-management-services.svg";
      if (t.includes("gateway")) return "/azure-icons/application-gateway.svg";
      if (t.includes("registry") || t.includes("acr")) return "/azure-icons/container-registry.svg";
      if (t.includes("vmss") || t.includes("scaleset") || t.includes("scale-set")) return "/azure-icons/vm-scale-sets.svg";
      if (t.includes("virtualmachine") || t.includes("virtual-machine") || t.includes("compute.vm")) return "/azure-icons/virtual-machine.svg";
      if (t.includes("roleassignment") || t.includes("role-assignment") || t.includes("rbac")) return "/azure-icons/users.svg";
      if (t.includes("managed-identity") || t.includes("managedidentity") || t.includes("userassignedidentit")) return "/azure-icons/managed-identity.svg";
      if (t.includes("log workspace") || t.includes("log-workspace") || t.includes("operationalinsights") || t.includes("loganalytics") || t.includes("monitor") || t.includes("insights")) return "/azure-icons/monitor.svg";
      if (t.includes("subnet")) return "/azure-icons/subnet.svg";
      if (t.includes("private-endpoint") || t.includes("privateendpoint")) return "/azure-icons/private-endpoint.svg";
      if (t.includes("public-ip") || t.includes("publicip")) return "/azure-icons/public-ip.svg";
      if (t.includes("nsg") || t.includes("securitygroup")) return "/azure-icons/network-security-group.svg";
      if (t.includes("networkinterface") || t.includes("network.interface")) return "/azure-icons/network-interface.svg";
      if (t.includes("dns")) return "/azure-icons/dns-zones.svg";
      if (t.includes("network") || t.includes("vnet")) return "/azure-icons/virtual-network.svg";
      return "/azure-icons/resource-graph.svg";
    }

