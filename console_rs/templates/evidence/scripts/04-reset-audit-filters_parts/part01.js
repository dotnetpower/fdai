    function resetAuditFilters(skipLiveReload) {
      auditState.q = "";
      auditState.cat = "all";
      auditState.win = "all";
      auditState.agent = "all";
      auditState.mode = "all";
      auditState.sev = "all";
      auditState.status = "";
      auditState.corr = "";
      auditState.collapseRepeats = true;
      auditLiveMeta.serverAgent = "";
      auditLiveMeta.serverSev = "";
      setPanelDeepLinkNotice("audit", null);
      document.getElementById("evAuditSearch").value = "";
      document.getElementById("evAuditWindow").value = "all";
      document.getElementById("evAuditAgent").value = "all";
      document.getElementById("evAuditMode").value = "all";
      var sevEl = document.getElementById("evAuditSeverity");
      if (sevEl) sevEl.value = "all";
      if (!skipLiveReload && activeEvidencePanelId() === "audit") {
        syncEvidenceUrlParams({ q: null, window: null, agent: null, mode: null, severity: null, category: null, corr: null, status: null, collapse: null });
      }
      saveEvidenceUiPrefs();
      renderAuditList();
      if (!skipLiveReload) {
        fetchLiveAudit({ append: false });
      }
    }

    var onAuditSearchDebounced = debounce(function () {
      if (activeEvidencePanelId() === "audit") {
        syncEvidenceUrlParams({ q: auditState.q.trim() || null });
      }
      renderAuditList();
      fetchLiveAudit({ append: false });
    }, 250);
    var auditSearchInput = document.getElementById("evAuditSearch");
    auditSearchInput.addEventListener("input", function (e) {
      auditState.q = e.target.value;
      onAuditSearchDebounced();
    });
    auditSearchInput.addEventListener("keydown", function (e) {
      if (e.key === "Enter") {
        e.preventDefault();
        window.fdaiCloseAllResourceAutocompletes?.();
        auditState.q = auditSearchInput.value;
        if (activeEvidencePanelId() === "audit") {
          syncEvidenceUrlParams({ q: auditState.q.trim() || null });
        }
        renderAuditList();
        fetchLiveAudit({ append: false });
      }
    });
    document.getElementById("evAuditWindow").addEventListener("change", function (e) {
      auditState.win = e.target.value;
      syncEvidenceUrlParams({ window: auditState.win === "all" ? null : auditState.win });
      saveEvidenceUiPrefs();
      renderAuditList();
      fetchLiveAudit({ append: false });
    });
    document.getElementById("evAuditAgent").addEventListener("change", function (e) {
      auditState.agent = e.target.value;
      syncEvidenceUrlParams({ agent: auditState.agent === "all" ? null : auditState.agent });
      renderAuditList();
      fetchLiveAudit({ append: false });
    });
    var auditSevSel = document.getElementById("evAuditSeverity");
    if (auditSevSel) {
      auditSevSel.addEventListener("change", function (e) {
        auditState.sev = e.target.value;
        syncEvidenceUrlParams({ severity: auditState.sev === "all" ? null : auditState.sev });
        saveEvidenceUiPrefs();
        renderAuditList();
        fetchLiveAudit({ append: false });
      });
    }
    var auditPageSizeSel = document.getElementById("evAuditPageSize");
    if (auditPageSizeSel) {
      auditPageSizeSel.addEventListener("change", function (e) {
        var nextLim = parseInt(e.target.value, 10);
        if ([25, 50, 100].indexOf(nextLim) === -1) nextLim = 25;
        auditState.pageSize = nextLim;
        syncEvidenceUrlParams({ limit: nextLim === 25 ? null : String(nextLim) });
        renderAuditList();
        fetchLiveAudit({ append: false });
        showToast("감사 로그 표시 건수를 " + nextLim + "건으로 변경했습니다.");
      });
    }
    document.getElementById("evAuditMode").addEventListener("change", function (e) {
      auditState.mode = e.target.value;
      syncEvidenceUrlParams({ mode: auditModeToUrlParam(auditState.mode) });
      saveEvidenceUiPrefs();
      renderAuditList();
      fetchLiveAudit({ append: false });
    });
    document.querySelectorAll("#evAuditChips [data-audit-cat]").forEach(function (chip) {
      chip.addEventListener("click", function () {
        auditState.cat = chip.getAttribute("data-audit-cat") || "all";
        syncEvidenceUrlParams({ category: auditState.cat === "all" ? null : auditState.cat });
        saveEvidenceUiPrefs();
        renderAuditList();
        fetchLiveAudit({ append: false });
      });
    });
    var auditCollapseBtn = document.getElementById("evAuditCollapseRepeats");
    if (auditCollapseBtn) {
      auditCollapseBtn.addEventListener("click", function () {
        auditState.collapseRepeats = !auditState.collapseRepeats;
        syncEvidenceUrlParams({ collapse: auditState.collapseRepeats ? null : "0" });
        renderAuditList();
        showToast(auditState.collapseRepeats ? "반복 주기 관측 이벤트를 묶어 표시합니다." : "원장 전체 행을 접지 않고 모두 표시합니다.");
      });
    }
    document.querySelectorAll("[data-aud-kpi]").forEach(function (kpiBtn) {
      kpiBtn.addEventListener("click", function () {
        var k = kpiBtn.getAttribute("data-aud-kpi");
        if (k === "integrity") {
          openAuditIntegrityDrawer(kpiBtn);
          return;
        }
        auditState.cat = k || "all";
        syncEvidenceUrlParams({ category: auditState.cat === "all" ? null : auditState.cat });
        renderAuditList();
        fetchLiveAudit({ append: false });
      });
    });
    document.getElementById("evAuditReset").addEventListener("click", function () {
      resetAuditFilters(false);
      flashButtonFeedback(this, "초기화됨 ✓", 1400);
      showToast("감사 로그 필터를 모두 초기화했습니다.");
    });
    var auditPrintBtn = document.getElementById("evAuditPrintBtn");
    if (auditPrintBtn) {
      auditPrintBtn.addEventListener("click", function () {
        safePrintView("FDAI 감사 로그", "audit");
      });
    }
    var auditAddChecklistBtn = document.getElementById("evAuditAddChecklist");
    if (auditAddChecklistBtn) {
      auditAddChecklistBtn.addEventListener("click", function () {
        var rows = filteredAuditRecords();
        if (liveBridgeState.integrityAlert) {
          safeAddChecklistItem(
            "운영 이력 해시 체인 결손 점검",
            "무결성 경고 감지 · 필터 표시 " + rows.length + "건 · 시각 " + safeFormatTimezone(new Date().toISOString(), "full"),
            { panel: "audit", severity: "critical" },
            this
          );
          return;
        }
        var targetRec = rows.find(function (r) {
          var b = auditSeverityBucket(r);
          return b === "critical" || b === "attention";
        }) || rows[0] || AUDIT_RECORDS[0];
        if (!targetRec) {
          showToast("체크리스트에 추가할 감사 항목이 없습니다.");
          return;
        }
        safeAddChecklistItem(
          "감사 점검 #" + targetRec.seq + " · " + (targetRec.title || targetRec.action),
          "대상: " + (targetRec.targetLabel || targetRec.target || "미지정") + " · 상태: " + (targetRec.status || "-") + " · 시각: " + safeFormatTimezone(targetRec.time, "full"),
          { panel: "audit", seq: targetRec.seq, corr: targetRec.corr || null },
          this
        );
      });
    }
    safeAttachColumnPicker({
      tableId: "evAuditTable",
      btnId: "evAuditColPickerBtn",
      popId: "evAuditColPickerPop",
      storageKey: "fdai-col-picker:evAuditTable"
    });
    var auditRefreshBtn = document.getElementById("evAuditRefreshBtn");
    if (auditRefreshBtn) {
      auditRefreshBtn.addEventListener("click", function () {
        var btn = this;
        btn.setAttribute("aria-busy", "true");
        fetchLiveAudit({ append: false });
        setTimeout(function () { btn.removeAttribute("aria-busy"); }, 420);
        flashButtonFeedback(btn, "갱신됨 ✓", 1500);
        showToast("운영 이력과 무결성 상태를 최신화했습니다.");
      });
    }
    var setAuditExportMenuOpen = bindActionMenu("evAuditExportMenu", "evAuditExportMenuBtn", "evAuditExportMenuPop");
    var setTraceShareMenuOpen = bindActionMenu("evTraceShareMenu", "evTraceShareMenuBtn", "evTraceShareMenuPop");
    var loadMoreBtn = document.getElementById("evAuditLoadMore");
    if (loadMoreBtn) {
      loadMoreBtn.addEventListener("click", function () {
        if (auditLiveMeta.nextBeforeSeq && !auditLiveMeta.loading) {
          loadMoreBtn.disabled = true;
          loadMoreBtn.textContent = "불러오는 중...";
          fetchLiveAudit({ append: true, beforeSeq: auditLiveMeta.nextBeforeSeq });
        }
      });
    }
    document.addEventListener("keydown", function (ev) {
      if (!auditState.drawerOpen) return;
      if ((ev.key === "ArrowDown" || ev.key === "ArrowUp") && !/INPUT|TEXTAREA|SELECT/.test((document.activeElement && document.activeElement.tagName) || "")) {
        var curList = filteredAuditRecords();
        var curIdx = curList.findIndex(function (r) { return r.seq === auditState.selectedSeq; });
        if (curIdx !== -1) {
          var nextIdx = ev.key === "ArrowDown"
            ? Math.min(curList.length - 1, curIdx + 1)
            : Math.max(0, curIdx - 1);
          if (nextIdx !== curIdx) {
            ev.preventDefault();
            var nextRec = curList[nextIdx];
            auditState.selectedSeq = nextRec.seq;
            setUrlSelectedItem("audit:" + nextRec.seq);
            renderAuditList();
            announceEvidenceLive("감사 기록 #" + nextRec.seq + " · " + nextRec.title);
          }
        }
      }
    });
    function copySingleAuditMd(triggerBtn) {
      var rec = AUDIT_RECORDS.find(function (r) { return r.seq === auditState.selectedSeq; }) || AUDIT_RECORDS[0];
      if (!rec) { showToast("복사할 감사 기록이 없습니다."); return; }
      var md = [
        "### " + evTr(rec.title || ("감사 기록 #" + rec.seq)),
        "- **시퀀스**: #" + rec.seq,
        "- **발생 시각 (KST)**: " + hzKstTimestamp(rec.time),
        "- **담당 주체**: " + (rec.actorRole || rec.actor || "-"),
        "- **대상 리소스**: " + (rec.targetLabel || rec.target || "대상 미지정"),
        "- **권한 방식**: " + (rec.mode || "-"),
        "- **처리 결과**: " + (rec.status || "-"),
        "- **상관 ID**: `" + (rec.corr || "-") + "`",
        "- **SHA-256 지문**: `" + (rec.entryHash || "-") + "`",
        "",
        "> " + evTr(rec.summaryNote || rec.sub || "")
      ].join("\n");
      safeCopyText(md, "감사 레코드(#" + rec.seq + ") 마크다운 요약을 클립보드에 복사했습니다.", triggerBtn);
      safePushActivity({ panel: "audit", action: "audit.copy_markdown", title: "#" + rec.seq + " " + (rec.title || "") });
    }
    function addSelectedAuditToChecklist(triggerBtn) {
      var rec = auditSelectedRecord();
      if (!rec) { showToast("체크리스트에 추가할 감사 항목이 없습니다."); return; }
      safeAddChecklistItem(
        "감사 레코드 #" + rec.seq + " · " + (rec.title || rec.action),
        "대상: " + (rec.targetLabel || rec.target || "미지정") + " · 주체: " + (rec.actorRole || rec.actor || "-") + " · SHA-256: " + (rec.entryHash || "-"),
        { panel: "audit", seq: rec.seq, corr: rec.corr || null },
        triggerBtn
      );
    }
    function copySingleAuditJson(triggerBtn) {
      var rec = AUDIT_RECORDS.find(function (r) { return r.seq === auditState.selectedSeq; }) || AUDIT_RECORDS[0];
      if (!rec) { showToast("복사할 감사 기록이 없습니다."); return; }
      var payload = Object.assign({}, currentExportBoundaryMeta(), { record: rec.raw, integrity_hash: rec.entryHash, previous_hash: rec.prevHash });
      safeCopyJson(payload, "감사 레코드(#" + rec.seq + ") JSON을 클립보드에 복사했습니다.", triggerBtn);
    }
    var auditCopyChainJsonBtn = document.getElementById("evAuditCopyChainJson");
    if (auditCopyChainJsonBtn) {
      auditCopyChainJsonBtn.addEventListener("click", function () {
        var rows = filteredAuditRecords();
        var head = rows[0] || AUDIT_RECORDS[0] || null;
        var tail = rows[rows.length - 1] || AUDIT_RECORDS[AUDIT_RECORDS.length - 1] || null;
        var summaryPayload = Object.assign({}, currentExportBoundaryMeta(), {
          integrity_status: liveBridgeState.integrity || "not-measured",
          integrity_alert: !!liveBridgeState.integrityAlert,
          verified_at_kst: lastAuditVerifiedAt || "미측정",
          total_records: auditLiveMeta.totalCount,
          matching_records: auditLiveMeta.matchingCount,
          loaded_records: rows.length,
          page_size: auditState.pageSize || 25,
          head_seq: head ? head.seq : null,
          head_entry_hash: head ? head.entryHash : null,
          tail_seq: tail ? tail.seq : null,
          tail_previous_hash: tail ? tail.prevHash : null
        });
        safeCopyJson(summaryPayload, "해시 체인 검증 요약 JSON을 클립보드에 복사했습니다.", document.getElementById("evAuditExportMenuBtn"));
      });
    }
    function exportSingleAuditJson(triggerBtn) {
      var rec = AUDIT_RECORDS.find(function (r) { return r.seq === auditState.selectedSeq; }) || AUDIT_RECORDS[0];
      if (!rec) { showToast("내보낼 감사 기록이 없습니다."); return; }
      var payload = Object.assign({}, currentExportBoundaryMeta(), { record: rec.raw, integrity_hash: rec.entryHash, previous_hash: rec.prevHash });
      downloadText("audit-" + rec.seq + ".json", JSON.stringify(payload, null, 2), "application/json", "감사 증적 단건 JSON을 내보냈습니다.");
      flashButtonFeedback(triggerBtn, "저장됨 ✓", 1600);
    }
    /* Says how much of the filtered set a file holds, in the file and in its name. */
    function auditExportCoverage(rows, info) {
      return { exported_count: rows.length, matching_count: info.matching, export_complete: info.complete };
    }
    function auditExportName(base, ext, rows, info) {
      if (info.complete) return base + "." + ext;
      return base + "-latest-" + rows.length + (info.matching ? "-of-" + info.matching : "") + "." + ext;
    }
    function auditExportNote(rows, info) {
      if (info.complete) return rows.length + "건";
      return "최신 " + rows.length + "건 (조건 일치 " + (info.matching ? fmtNum(info.matching) + "건" : "건수 미측정") + " 중 일부)";
    }
    document.getElementById("evAuditExportJson").addEventListener("click", function () { collectAuditExport(function (rows, info) {
      if (!rows.length) { showToast("내보낼 감사 기록이 없습니다."); return; }
      var payload = Object.assign({}, currentExportBoundaryMeta(), auditExportCoverage(rows, info), {
        records: rows.map(function (r) { return Object.assign({}, r.raw, { title: r.title, entry_hash: r.entryHash, previous_hash: r.prevHash }); })
      });
      downloadText(auditExportName("audit-evidence-bundle", "json", rows, info), JSON.stringify(payload, null, 2), "application/json", "필터링된 감사 증적 번들(" + auditExportNote(rows, info) + " · SHA-256 포함)을 JSON으로 내보냈습니다.");
      flashButtonFeedback(document.getElementById("evAuditExportMenuBtn"), "저장됨 ✓", 1800);
    }); });
    var auditExportJsonlBtn = document.getElementById("evAuditExportJsonl");
    if (auditExportJsonlBtn) {
      auditExportJsonlBtn.addEventListener("click", function () { collectAuditExport(function (rows, info) {
        if (!rows.length) { showToast("내보낼 감사 기록이 없습니다."); return; }
        var head = rows[0] || null;
        var tail = rows[rows.length - 1] || null;
        var metaLine = Object.assign({ _record_type: "hash_chain_verification_meta" }, currentExportBoundaryMeta(), {
          integrity_status: liveBridgeState.integrity || "not-measured",
          integrity_alert: !!liveBridgeState.integrityAlert,
          verified_at_kst: lastAuditVerifiedAt || "미측정"
        }, auditExportCoverage(rows, info), {
          head_seq: head ? head.seq : null,
          head_entry_hash: head ? head.entryHash : null,
          tail_seq: tail ? tail.seq : null,
          tail_previous_hash: tail ? tail.prevHash : null
        });
        var lines = [metaLine].concat(rows.map(function (r) {
          return Object.assign({ _record_type: "audit_entry" }, r.raw || {}, {
            seq: r.seq,
            recorded_at_kst: hzKstTimestamp(r.time),
            title: r.title,
            actor: r.actor,
            target: r.target,
            authority_mode: r.mode,
            status: r.status,
            correlation_id: r.corr,
            entry_hash: r.entryHash,
            previous_hash: r.prevHash
          });
        }));
        safeExportJsonl(
          lines,
          auditExportName("audit-ledger-export", "jsonl", rows, info),
          "필터링된 운영 이력 " + auditExportNote(rows, info) + "(해시 체인 검증 메타 포함)을 JSONL로 내보냈습니다.",
          document.getElementById("evAuditExportMenuBtn")
        );
      }); });
    }
    document.getElementById("evAuditExportCsv").addEventListener("click", function () { collectAuditExport(function (rows, info) {
      if (!rows.length) { showToast("내보낼 감사 기록이 없습니다."); return; }
      var cols = ["seq", "recorded_at", "actor", "title", "target", "authority_mode", "status", "correlation_id", "action_kind", "entry_hash"];
      var csvRows = rows.map(function (r) {
        return [r.seq, r.time, r.actor, r.title, r.target, r.mode, r.status, r.corr, r.action, r.entryHash];
      });
      safeExportCsvRows(
        cols,
        csvRows,
        auditExportName("audit-ledger-export", "csv", rows, info),
        "필터링된 감사 로그 " + auditExportNote(rows, info) + "(SHA-256 증적 포함)을 CSV로 내보냈습니다.",
        document.getElementById("evAuditExportMenuBtn")
      );
    }); });
    function openTraceForCorr(corr) {
      setAuditDrawerOpen(false);
      setUrlSelectedItem("trace:" + corr);
      jumpToTab("trace");
      hydrateEvidencePanel("trace", corr);
    }
    function findRcaCaseForCorr(corr) {
      return Object.keys(RCA_CASES).find(function (k) {
        return k === corr || (RCA_CASES[k] && RCA_CASES[k].corr === corr);
      }) || "";
    }
    function openRcaForCorr(corr) {
      if (window.fdaiIsPanelDisabled?.("rca")) return;
      var keys = Object.keys(RCA_CASES);
      var targetCase = keys.find(function (k) {
        return k === corr || (RCA_CASES[k] && RCA_CASES[k].corr === corr);
      });
      var sel = document.getElementById("evRcaCaseSelect");
      if (sel && targetCase && RCA_CASES[targetCase]) {
        sel.value = targetCase;
        rcaState.caseId = targetCase;
        rcaState.selectedId = "root";
        renderRca();
      }
      jumpToTab("rca");
      if (targetCase) setUrlSelectedItem("rca:" + targetCase);
      else if (corr) setUrlSelectedItem("rca:" + corr);
    }
    var TRACES = {};
    var traceState = { id: "", spanIdx: 0, slowOnly: false, q: "" };
    var lastTraceRenderSig = "";
    var lastRcaSvgSig = "";
    var lastReportChartsSig = "";

    function toneFromCssVar(colorStr) {
      if (!colorStr) return "live";
      if (colorStr.indexOf("sec") !== -1) return "sec";
      if (colorStr.indexOf("human") !== -1) return "human";
      if (colorStr.indexOf("sre") !== -1) return "sre";
      if (colorStr.indexOf("auto") !== -1) return "auto";
      if (colorStr.indexOf("hairline") !== -1) return "neutral";
      return "live";
    }

/* @include: evidence/scripts/04b-trace-screen.js */

    var traceSlowOnlyBtn = document.getElementById("evTraceSlowOnly");
    var traceSpanSearchEl = document.getElementById("evTraceSpanSearch");
    if (traceSpanSearchEl) {
      traceSpanSearchEl.addEventListener("input", function (e) {
        traceState.q = e.target.value || "";
        lastTraceRenderSig = "";
        renderTrace();
      });
    }
    var traceFocusToggleBtn = document.getElementById("evTraceFocusToggle");
    if (traceFocusToggleBtn) {
      traceFocusToggleBtn.addEventListener("click", function () {
        safeToggleFocusMode(this);
      });
    }
    var traceAddChecklistBtn = document.getElementById("evTraceAddChecklist");
    if (traceAddChecklistBtn) {
      traceAddChecklistBtn.addEventListener("click", function () {
        var tr = TRACES[traceState.id];
        if (!tr || !Array.isArray(tr.spans) || tr.spans.length === 0) {
          showToast("체크리스트에 추가할 실행 단계가 없습니다.");
          return;
        }
        var longest = traceLongest(tr);
        addTraceStepToChecklist(tr.spans[longest < 0 ? 0 : longest], this);
      });
    }
    if (traceSlowOnlyBtn) {
      traceSlowOnlyBtn.addEventListener("click", function () {
        traceState.slowOnly = !traceState.slowOnly;
        syncEvidenceUrlParams({ slow: traceState.slowOnly ? "1" : null });
        lastTraceRenderSig = "";
        renderTrace();
        
      });
    }
    safeAttachColumnPicker({
      tableId: "evTraceTableEl",
      btnId: "evTraceColPickerBtn",
      popId: "evTraceColPickerPop",
      storageKey: "fdai-col-picker:evTraceTableEl"
    });

    var traceExportCsvBtn = document.getElementById("evTraceExportCsv");
    if (traceExportCsvBtn) {
      traceExportCsvBtn.addEventListener("click", function () {
        var tr = TRACES[traceState.id];
        if (!tr || !Array.isArray(tr.spans) || tr.spans.length === 0) {
          showToast("내보낼 실행 단계가 없습니다.");
          return;
        }
        var cols = ["order", "correlation_id", "step_name", "actor", "offset", "duration_ms", "status", "tier", "audit_seq", "recorded_at"];
        var rows = tr.spans.map(function (sp, idx) {
          return [
            idx + 1,
            traceState.id || "",
            sp.name || "",
            sp.actor || "",
            sp.offset || "",
            typeof sp.durationMs === "number" ? sp.durationMs : "",
            sp.status || "",
            sp.tier || "",
            sp.auditSeq || "",
            sp.recordedAt || ""
          ];
        });
        var safeCid = String(traceState.id || "trace").replace(/[^A-Za-z0-9._-]/g, "-");
        safeExportCsvRows(
          cols,
          rows,
          "trace-steps-" + safeCid + ".csv",
          "실행 단계 " + rows.length + "건을 CSV로 내보냈습니다.",
          document.getElementById("evTraceShareMenuBtn")
        );
      });
    }
    var traceExportJsonlBtn = document.getElementById("evTraceExportJsonl");
    if (traceExportJsonlBtn) {
      traceExportJsonlBtn.addEventListener("click", function () {
        var tr = TRACES[traceState.id];
        if (!tr || !Array.isArray(tr.spans) || tr.spans.length === 0) {
          showToast("내보낼 실행 단계가 없습니다.");
          return;
        }
        var safeCid = String(traceState.id || "trace").replace(/[^A-Za-z0-9._-]/g, "-");
        var records = tr.spans.map(function (sp, idx) {
          return {
            order: idx + 1,
            correlation_id: traceState.id || "",
            step_name: sp.name || "",
            actor: sp.actor || "",
            offset: sp.offset || "",
            duration_ms: typeof sp.durationMs === "number" ? sp.durationMs : null,
            duration_label: sp.latencyLabel || (typeof sp.durationMs === "number" ? safeFormatDurationMs(sp.durationMs) : ""),
            status: sp.status || "",
            tier: sp.tier || "",
            audit_seq: sp.auditSeq || null,
            recorded_at: sp.recordedAt || null
          };
        });
        safeExportJsonl(
          records,
          "trace-steps-" + safeCid + ".jsonl",
          "실행 단계 " + records.length + "건을 JSONL로 내보냈습니다.",
          document.getElementById("evTraceShareMenuBtn")
        );
      });
    }

    function setTraceLookupError(msg) {
      var inputEl = document.getElementById("evTraceLookupInput");
      var hintEl = document.getElementById("evTraceLookupHint");
      if (inputEl) {
        if (msg) inputEl.setAttribute("aria-invalid", "true");
        else inputEl.removeAttribute("aria-invalid");
      }
      if (hintEl) {
        hintEl.textContent = msg || "";
        hintEl.hidden = !msg;
      }
    }
    function runTraceLookup() {
      var inputEl = document.getElementById("evTraceLookupInput");
      if (!inputEl) return;
      var q = inputEl.value.trim();
      if (!q) {
        setTraceLookupError("조회할 사건 추적 번호를 입력해 주세요. (예: corr-8a91f)");
        inputEl.focus();
        return;
      }
      if (!/^[A-Za-z0-9._:-]{1,128}$/.test(q) || q.indexOf("..") !== -1) {
        setTraceLookupError("형식 오류: 영문·숫자와 - _ . : 만 입력할 수 있습니다 (.. 불가).");
        inputEl.focus();
        return;
      }
      setTraceLookupError("");
      setUrlSelectedItem("trace:" + q);
      syncEvidenceUrlParams({ corr: q });
      var lookupBtn = document.getElementById("evTraceLookupBtn");
      if (lookupBtn) {
        lookupBtn.setAttribute("aria-busy", "true");
        flashButtonFeedback(lookupBtn, "조회 요청 ✓", 1100);
        setTimeout(function () { lookupBtn.removeAttribute("aria-busy"); }, 420);
      }
      var resetLookupBtn = document.getElementById("evTraceLookupReset");
      if (resetLookupBtn) resetLookupBtn.hidden = false;
      hydrateEvidencePanel("trace", q);
      showToast("실행 추적 기록을 조회했습니다.");
    }
    document.getElementById("evTraceLookupBtn").addEventListener("click", runTraceLookup);
    var traceLookupResetBtn = document.getElementById("evTraceLookupReset");
    if (traceLookupResetBtn) {
      traceLookupResetBtn.addEventListener("click", function () {
        var inp = document.getElementById("evTraceLookupInput");
        if (inp) inp.value = "";
        setTraceLookupError("");
        setPanelDeepLinkNotice("trace", null);
        traceLookupResetBtn.hidden = true;
        clearUrlSelectedItem();
        syncEvidenceUrlParams({ span: null, corr: null, q: null });
        traceState.id = "";
        hydrateEvidencePanel("trace");
        showToast("최근 실행 추적 목록으로 복귀했습니다.");
      });
    }
    document.getElementById("evTraceLookupInput").addEventListener("input", function (e) {
      var v = e.target.value.trim();
      if (!v || (/^[A-Za-z0-9._:-]{1,128}$/.test(v) && v.indexOf("..") === -1)) {
        setTraceLookupError("");
      } else {
        setTraceLookupError("형식 오류: 영문·숫자와 - _ . : 만 입력할 수 있습니다.");
      }
    });
    document.getElementById("evTraceLookupInput").addEventListener("keydown", function (e) {
      if (e.key === "Enter") {
        e.preventDefault();
        runTraceLookup();
      }
    });
    document.getElementById("evTraceCopyLink").addEventListener("click", function () {
      copyPanelItemLink("trace", traceState.id ? ("trace:" + traceState.id) : "", "실행 추적", document.getElementById("evTraceShareMenuBtn"));
    });
    document.getElementById("evTraceCopyId").addEventListener("click", function () {
      if (!traceState.id) {
        showToast("복사할 사건 추적 번호가 없습니다.");
        return;
      }
      copyText(traceState.id, "사건 추적 번호를 복사했습니다.", document.getElementById("evTraceShareMenuBtn"));
    });

    var RCA_CASES = {};
    var rcaState = { caseId: "", selectedId: "root", selectedHypIdx: null, showExcluded: true, q: "", filter: "all" };

    function renderRcaEmpty(titleText, subText, badgeText) {
      document.getElementById("evRcaTitle").textContent = titleText || "수집된 원인 분석 사건 없음";
      document.getElementById("evRcaSub").textContent = subText || "표시할 원인 분석 사건이 없습니다.";
      setBadge(document.getElementById("evRcaStatusBadge"), "neutral", badgeText || "수집된 데이터 없음");
      var inspSumEl = document.getElementById("evRcaInspectorSummary");
      if (inspSumEl) {
        inspSumEl.replaceChildren(
          mk("div", { className: "insp-title", text: "요약" }),
          mk("div", { className: "cell-muted", style: { fontSize: "12.5px" }, text: subText || "표시할 원인 분석 사건이 없습니다." })
        );
      }
      var qList = document.getElementById("evRcaCaseList");
      if (qList) qList.replaceChildren(mk("div", { className: "ev-empty-box", style: { margin: "10px" } }, [mk("span", { text: subText || "표시할 사건이 없습니다." })]));
      var gatesEl = document.getElementById("evRcaGatesStrip");
      if (gatesEl) gatesEl.replaceChildren();
      var tlEl = document.getElementById("evRcaTimeline");
      if (tlEl) tlEl.replaceChildren();
      var hypEl = document.getElementById("evRcaHypMatrix");
      if (hypEl) hypEl.replaceChildren();
      var blastEl = document.getElementById("evRcaBlastRadius");
      if (blastEl) blastEl.replaceChildren();
      var hilEl = document.getElementById("evRcaLinkedHil");
      if (hilEl) hilEl.replaceChildren();
      var rcaActs = [];
      if (livePanelStatus.rca === "not-measured") {
        rcaActs.push({ label: "다시 시도", accent: true, onClick: function () { hydrateEvidencePanel("rca"); } });
      } else if (livePanelStatus.rca !== "loading") {
      }
      document.getElementById("evRcaSvgWrap").replaceChildren(
        makeEmptyStateCard({
          title: titleText || "수집된 원인 분석 사건 없음",
          badge: badgeText || "수집 항목 없음",
          badgeTone: "neutral",
          desc: subText || "수집된 원인 분석 사건이 없습니다.",
          actions: rcaActs
        })
      );
      document.getElementById("evRcaNodeDetail").replaceChildren(
        mk("span", { className: "cell-muted", text: "선택된 인과 노드가 없습니다." })
      );
      var exBox = document.getElementById("evRcaExcludedBox");
      if (exBox) exBox.hidden = true;
      var toggleBtn = document.getElementById("evRcaToggleExcluded");
      if (toggleBtn) {
        toggleBtn.setAttribute("aria-expanded", "false");
        toggleBtn.textContent = "원인 제외 이벤트 (0)";
      }
      document.getElementById("evRcaExcludedGrid").replaceChildren();
      document.getElementById("evRcaCitations").replaceChildren(
        mk("div", { className: "ev-empty-box" }, [mk("span", { text: "선택된 사건이 없습니다." })])
      );
      document.getElementById("evRcaActionNote").textContent = "사건이 기록되면 확인할 화면이 여기에 표시됩니다.";
      document.getElementById("evRcaActions").replaceChildren();
      evNameInspector(document.getElementById("evRcaInspector"), "원인 분석 상세");
      document.getElementById("evRcaTracking").replaceChildren();
      document.getElementById("evRcaAbstained").replaceChildren(
        mk("strong", { text: "추측하지 않습니다" }),
        mk("span", { text: "수집된 사건이 없거나 근거가 부족할 때 원인을 추측하지 않습니다." })
      );
    }

    function resetRcaQueueFilters() {
      rcaState.q = "";
      rcaState.filter = "all";
      var searchInput = document.getElementById("evRcaCaseSearch");
      if (searchInput) searchInput.value = "";
      syncEvidenceUrlParams({ q: null, filter: null });
      renderRca();
    }

    function formatRcaDeltaT(evIso, t0Iso, fallbackOffset) {
      var evDate = parseIsoDateSafe(evIso);
      var t0Date = parseIsoDateSafe(t0Iso);
      if (!evDate || !t0Date) return fallbackOffset || "T0";
      var diffSec = Math.round((evDate.getTime() - t0Date.getTime()) / 1000);
      if (diffSec === 0) return fallbackOffset || "T0 (감지)";
      var sign = diffSec < 0 ? "T-" : "T+";
      var abs = Math.abs(diffSec);
      if (abs < 60) return sign + abs + "s";
      var mins = Math.floor(abs / 60);
      var remS = abs % 60;
      if (mins < 60) return sign + mins + "m" + (remS > 0 ? (" " + remS + "s") : "");
      var hrs = Math.floor(mins / 60);
      var remM = mins % 60;
      if (hrs < 48) return sign + hrs + "h" + (remM > 0 ? (" " + remM + "m") : "");
      var days = Math.floor(hrs / 24);
      var remH = hrs % 24;
      return sign + days + "d" + (remH > 0 ? (" " + remH + "h") : "");
    }

    function splitSvgWeightedLines(text, maxUnits) {
      var s = String(text || "").trim();
      var limit = maxUnits || 20;
      function charUnits(ch) {
        return /[\uAC00-\uD7A3\u3000-\u9FFF\uFF00-\uFFEF]/.test(ch) ? 1.85 : 1.0;
      }
      function measure(str) {
        var u = 0;
        for (var i = 0; i < str.length; i++) u += charUnits(str.charAt(i));
        return u;
      }
      if (measure(s) <= limit) return [s, ""];
      var l1 = "";
      var u1 = 0;
      var cutIdx = 0;
      var lastSpace = -1;
      for (var i = 0; i < s.length; i++) {
        var ch = s.charAt(i);
        var cu = charUnits(ch);
        if (ch === " ") lastSpace = i;
        if (u1 + cu > limit) {
          cutIdx = (lastSpace > Math.floor(i * 0.45)) ? lastSpace : i;
          break;
        }
        u1 += cu;
        cutIdx = i + 1;
      }
      l1 = s.slice(0, cutIdx).trim();
      var rest = s.slice(cutIdx).trim();
      if (measure(rest) > limit) {
        var l2 = "";
        var u2 = 0;
        for (var j = 0; j < rest.length; j++) {
          var ch2 = rest.charAt(j);
          var cu2 = charUnits(ch2);
          if (u2 + cu2 + 1.2 > limit) break;
          l2 += ch2;
          u2 += cu2;
        }
        rest = l2.trimEnd() + "…";
      }
      return [l1, rest];
    }

