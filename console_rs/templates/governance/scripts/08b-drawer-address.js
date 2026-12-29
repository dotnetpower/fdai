    /* ── 9b-2. The address names the open detail panel ─────────────────────────
       The graph screens keep their own side panels. Opening one writes the item into the address
       and closing it writes detail=closed, so a reload or a shared link shows the same thing. */
    const GOV_DRAWER_ADDRESS = {
      ontoDetailInspector: { panel: "ontology", item: () => (govOntoViewIs("instance") ? String(window.__ontoSelectedNodeObj?.id || "") : "") },
      ontoKgDetailInspector: { panel: "ontology", item: () => (liveKgSelectedId ? `kg:${liveKgSelectedId}` : "") },
      archDetailInspector: { panel: "architecture", item: () => String(selectedArchNodeId || "") },
      wfStepInspector: { panel: "workflow-builder", item: () => govWorkflowStepItem() }
    };

    function govOntoViewIs(view) {
      const btn = document.querySelector('.panel-view[data-panel-id="ontology"] [data-graph-view-btn].is-active');
      return (btn?.getAttribute("data-graph-view-btn") || "instance") === view;
    }

    function govWorkflowStepItem() {
      const key = String(document.getElementById("wfTemplateSelect")?.value || "");
      // A draft exists only in this browser tab, so an address cannot name it.
      if (!key || localWorkflowDraftActive) return "";
      return `wf:${key}:step-${wfStudioState.selectedIdx >= 0 ? wfStudioState.selectedIdx + 1 : 0}`;
    }

    function govDrawerIsMarkedClosed() {
      try { return new URLSearchParams(location.search || "").get("detail") === "closed"; } catch (_e) { return false; }
    }

    function govMarkDrawer(state) {
      try {
        const url = new URL(location.href);
        if ((url.searchParams.get("detail") || "") === (state || "")) return;
        if (state) url.searchParams.set("detail", state);
        else url.searchParams.delete("detail");
        history.replaceState(history.state, "", `${url.pathname}${url.search}${url.hash}`);
      } catch (_e) { window.__fdaiReportDiag?.("governance", _e); }
    }

    // Called when a panel opens and again when another item is chosen while it stays open.
    function govSyncDrawerAddress(aside) {
      const entry = aside ? GOV_DRAWER_ADDRESS[aside.id] : null;
      if (!entry || !aside.classList.contains("is-float-open") || activeGovernancePanelId() !== entry.panel) return;
      const item = entry.item();
      if (item && selGetItem() !== item) selSetItem(item);
      govMarkDrawer("");
    }

    function govOpenAddressedDrawer(asideId) {
      const aside = document.getElementById(asideId);
      if (aside && typeof window.fdaiOpenInlineInspector === "function") {
        window.fdaiOpenInlineInspector(aside, null, { source: "deeplink" });
      }
    }

    (function watchGovDrawers() {
      Object.keys(GOV_DRAWER_ADDRESS).forEach((id) => {
        const aside = document.getElementById(id);
        if (!aside) return;
        let open = aside.classList.contains("is-float-open");
        new MutationObserver(() => {
          const now = aside.classList.contains("is-float-open");
          if (now === open) return;
          open = now;
          if (now) govSyncDrawerAddress(aside);
          else if (activeGovernancePanelId() === GOV_DRAWER_ADDRESS[id].panel && selGetItem()
            && !Object.keys(GOV_DRAWER_ADDRESS).some((other) => document.getElementById(other)?.classList.contains("is-float-open"))) {
            govMarkDrawer("closed");
          }
        }).observe(aside, { attributes: true, attributeFilter: ["class"] });
      });
    })();
