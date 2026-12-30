// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    async function hydrateIamPanel() {
      const res = await callSettingsApi("/api/v1/settings/iam", "GET");
      if (res?.aborted) return null;
      if (!isMeasuredResp(res) || !res.data.data) {
        renderIamUnmeasured(res);
        return res.data;
      }
      if (typeof res.data.db_writes_allowed === "boolean") {
        syncReadonlyPills(res.data.db_writes_allowed);
      }
      const d = res.data.data;
      const availScopes = Array.isArray(d.available_scopes) ? d.available_scopes : [];
      if (availScopes.length > 0) {
        const populateScopeSelect = (selId) => {
          const sel = document.getElementById(selId);
          if (!sel || sel.tagName !== "SELECT") return;
          const prev = sel.value || "subscription";
          const opts = availScopes.map((sc) => ({
            value: String(sc.value || "subscription"),
            label: sc.kind === "resource-group" || sc.value !== "subscription" ? String(sc.value) : tx("구독 전체", "Whole subscription")
          }));
          opts.push({ value: "__custom__", label: tx("리소스 그룹 직접 입력", "Type a resource group") });
          replaceSelectOptions(sel, opts, opts.some((o) => o.value === prev) ? prev : "subscription");
        };
        populateScopeSelect("slIamUserScope");
        populateScopeSelect("slIamReqScope");
      }
      currentIamActorId = d.self?.principal?.subject_id
        ? String(d.self.principal.subject_id).trim()
        : "console-v1-operator";
      currentIamActorEmail = String(d.self?.principal?.username || "").trim();
      window.fdaiPeoplePanels.set("iam", res.data); // 00h-iam-screen.js draws it
    applyIamRoleFilter();
    if (typeof applyIamRequestFilter === "function") applyIamRequestFilter();
      if (pendingDeepLinkItemId) applyDeepLinkSelection(pendingDeepLinkItemId, { fromPulse: false });
      return res.data;
    }

