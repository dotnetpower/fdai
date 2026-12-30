// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    var repToAuditBtn = document.getElementById("evRepToAudit");
    if (repToAuditBtn) {
      repToAuditBtn.addEventListener("click", function () {
        jumpToTab("audit");
      });
    }

    var REPORTS = [];
    var repState = { selectedId: "", q: "", win: "7d", scope: "all", lang: "", status: "", severity: "", actor: "", sortKey: "", sortDir: "asc" };
    var reportHashCache = {};
    var reportHashGen = 0;
    var repPdfBusy = false;
    var repPrintBusy = false;

    function buildReportExportSnapshot(rep) {
      return {
        schema_version: "v4",
        export_mode: "live",
        id: rep.id,
        title: rep.title,
        version: rep.version,
        window: repState.win,
        scope: repState.scope,
        generated_at: rep.generatedAt || null,
        scope_qualifier: rep.scopeQualifier || null,
        executive_highlights: rep.executiveHighlights || [],
        scorecards: rep.scorecards || [],
        decisions: rep.decisions || [],
        metrics: (rep.metricsByWin && (rep.metricsByWin[repState.win] || rep.metricsByWin["7d"])) || [],
        rows: rep.rows || [],
        blind_spots: rep.blindSpots || [],
        sources: rep.sources || [],
        execution_authority: false
      };
    }

    function computeReportContentHash(rep) {
      var snap = buildReportExportSnapshot(rep);
      var canonical = JSON.stringify(snap);
      if (reportHashCache[canonical]) return Promise.resolve(reportHashCache[canonical]);
      if (window.crypto && window.crypto.subtle && typeof TextEncoder === "function") {
        var bytes = new TextEncoder().encode(canonical);
        return window.crypto.subtle.digest("SHA-256", bytes).then(function (buf) {
          var arr = new Uint8Array(buf);
          var hex = "";
          for (var i = 0; i < arr.length; i++) {
            hex += arr[i].toString(16).padStart(2, "0");
          }
          var out = "sha256:" + hex;
          reportHashCache[canonical] = out;
          return out;
        }).catch(function (_e) {
          window.__fdaiReportDiag?.("evidence", _e);
          return "미계산 (WebCrypto 제한)";
        });
      }
      return Promise.resolve("미계산 (보안 컨텍스트 필요)");
    }

