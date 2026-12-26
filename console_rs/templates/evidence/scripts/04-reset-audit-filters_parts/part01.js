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
          setAuditDrawerOpen(true);
          var disc = document.getElementById("evAuditCryptoDisclosure");
          if (disc) { disc.open = true; disc.scrollIntoView({ behavior: "smooth", block: "nearest" }); }
          showToast("외부 감사관용 위변조 방지 지문 검증 영역을 열었습니다.");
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
    function closeAuditDrawerAndClearUrl() {
      var dismissedItem = getUrlSelectedItem() || (auditState.selectedSeq ? ("audit:" + auditState.selectedSeq) : "");
      if (dismissedItem) {
        markEvidenceDeepLinkDismissed("audit", dismissedItem);
      }
      pinnedDeepLinkAuditRecord = null;
      setAuditDrawerOpen(false);
      clearUrlSelectedItem();
      renderAuditList();
      if (stalePanels.audit && !auditLiveMeta.loading && !isEvidenceChatOpen()) {
        stalePanels.audit = false;
        fetchLiveAudit({ append: false, fromPulse: true });
      }
    }
    var auditBackdropEl = document.getElementById("evAuditBackdrop");
    if (auditBackdropEl) {
      auditBackdropEl.addEventListener("click", closeAuditDrawerAndClearUrl);
    }
    document.getElementById("evAuditCopyLink").addEventListener("click", function () {
      var rec = AUDIT_RECORDS.find(function (r) { return r.seq === auditState.selectedSeq; }) || AUDIT_RECORDS[0];
      if (!rec) { showToast("복사할 감사 기록이 없습니다."); return; }
      copyPanelItemLink("audit", "audit:" + rec.seq, "감사 기록", this);
    });
    document.getElementById("evAuditDrawerClose").addEventListener("click", closeAuditDrawerAndClearUrl);
    document.addEventListener("keydown", function (ev) {
      if (!auditState.drawerOpen) return;
      if (ev.key === "Escape") {
        closeAuditDrawerAndClearUrl();
        return;
      }
      var dr = document.getElementById("evAuditDrawer");
      if (!dr || dr.hidden) return;
      if (ev.key === "Tab") {
        var focusables = Array.prototype.filter.call(
          dr.querySelectorAll('a[href], button:not([disabled]), summary, input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])'),
          function (el) { return !el.hidden && el.offsetParent !== null; }
        );
        if (focusables.length > 0) {
          var firstEl = focusables[0];
          var lastEl = focusables[focusables.length - 1];
          if (ev.shiftKey && (document.activeElement === firstEl || !dr.contains(document.activeElement))) {
            ev.preventDefault();
            lastEl.focus();
          } else if (!ev.shiftKey && document.activeElement === lastEl) {
            ev.preventDefault();
            firstEl.focus();
          }
        }
        return;
      }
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
    document.getElementById("evAuditCopyHash").addEventListener("click", function () {
      var rec = AUDIT_RECORDS.find(function (r) { return r.seq === auditState.selectedSeq; }) || AUDIT_RECORDS[0];
      if (!rec) { showToast("복사할 감사 기록이 없습니다."); return; }
      safeCopyText(rec.entryHash, "SHA-256 위변조 방지 지문을 복사했습니다.", this);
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
    var auditCopyMdBtn = document.getElementById("evAuditCopyMd");
    if (auditCopyMdBtn) {
      auditCopyMdBtn.addEventListener("click", function () { copySingleAuditMd(this); });
    }
    var auditDrawerChecklistBtn = document.getElementById("evAuditDrawerChecklist");
    if (auditDrawerChecklistBtn) {
      auditDrawerChecklistBtn.addEventListener("click", function () {
        var rec = AUDIT_RECORDS.find(function (r) { return r.seq === auditState.selectedSeq; }) || AUDIT_RECORDS[0];
        if (!rec) { showToast("체크리스트에 추가할 감사 항목이 없습니다."); return; }
        safeAddChecklistItem(
          "감사 레코드 #" + rec.seq + " · " + (rec.title || rec.action),
          "대상: " + (rec.targetLabel || rec.target || "미지정") + " · 주체: " + (rec.actorRole || rec.actor || "-") + " · SHA-256: " + (rec.entryHash || "-"),
          { panel: "audit", seq: rec.seq, corr: rec.corr || null },
          this
        );
      });
    }
    function copySingleAuditJson(triggerBtn) {
      var rec = AUDIT_RECORDS.find(function (r) { return r.seq === auditState.selectedSeq; }) || AUDIT_RECORDS[0];
      if (!rec) { showToast("복사할 감사 기록이 없습니다."); return; }
      var payload = Object.assign({}, currentExportBoundaryMeta(), { record: rec.raw, integrity_hash: rec.entryHash, previous_hash: rec.prevHash });
      safeCopyJson(payload, "감사 레코드(#" + rec.seq + ") JSON을 클립보드에 복사했습니다.", triggerBtn);
    }
    var auditCopyJsonBtn = document.getElementById("evAuditCopyJson");
    if (auditCopyJsonBtn) {
      auditCopyJsonBtn.addEventListener("click", function () { copySingleAuditJson(this); });
    }
    var auditCopyJsonInlineBtn = document.getElementById("evAuditCopyJsonInline");
    if (auditCopyJsonInlineBtn) {
      auditCopyJsonInlineBtn.addEventListener("click", function () { copySingleAuditJson(this); });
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
    function exportSingleAuditJson() {
      var rec = AUDIT_RECORDS.find(function (r) { return r.seq === auditState.selectedSeq; }) || AUDIT_RECORDS[0];
      if (!rec) { showToast("내보낼 감사 기록이 없습니다."); return; }
      var payload = Object.assign({}, currentExportBoundaryMeta(), { record: rec.raw, integrity_hash: rec.entryHash, previous_hash: rec.prevHash });
      downloadText("audit-" + rec.seq + ".json", JSON.stringify(payload, null, 2), "application/json", "감사 증적 단건 JSON을 내보냈습니다.");
      flashButtonFeedback(document.getElementById("evAuditDownloadSingleJson"), "저장됨 ✓", 1600);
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
    document.getElementById("evAuditDownloadSingleJson").addEventListener("click", exportSingleAuditJson);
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
    /* Clears the filters for a record outside them, then reloads: the loaded rows were still the
       filtered set. The record stays pinned until the drawer closes. */
    function showAuditRecordUnfiltered(target) {
      var wasFiltered = activeAuditFilterCount() > 0;
      resetAuditFilters(true);
      syncEvidenceUrlParams({ q: null, window: null, agent: null, mode: null, severity: null, category: null, corr: null, status: null });
      auditState.selectedSeq = target.seq;
      setAuditDrawerOpen(true);
      setUrlSelectedItem("audit:" + target.seq);
      renderAuditList();
      if (wasFiltered) {
        pinnedDeepLinkAuditRecord = target;
        fetchLiveAudit({ append: false });
      }
    }
    document.getElementById("evAuditJumpPrev").addEventListener("click", function () {
      var btn = this;
      var rec = AUDIT_RECORDS.find(function (r) { return r.seq === auditState.selectedSeq; });
      if (!rec || !rec.prevSeq) return;
      var loadedPrev = AUDIT_RECORDS.find(function (x) { return x.seq === rec.prevSeq; });
      if (loadedPrev) {
        showAuditRecordUnfiltered(loadedPrev);
        flashButtonFeedback(btn, "이동됨 ✓", 1200);
        showToast("이전 연결 감사 기록(#" + rec.prevSeq + ")으로 이동했습니다.");
        return;
      }
      if (Number(rec.prevSeq) > 0) {
        btn.disabled = true;
        btn.setAttribute("aria-busy", "true");
        btn.textContent = "이전 기록 조회 중...";
        liveFetchJson("/api/v1/evidence/audit?from_seq=" + encodeURIComponent(String(rec.prevSeq)) + "&through_seq=" + encodeURIComponent(String(rec.prevSeq)) + "&limit=1", "audit-prev-chain")
          .then(function (res) {
            btn.removeAttribute("aria-busy");
            if (res && res.aborted) {
              btn.disabled = false;
              btn.textContent = "이전 체인 기록 조회";
              return;
            }
            var items = res && res.ok && res.data && res.data.measurement_state === "measured" && res.data.data && Array.isArray(res.data.data.items)
              ? res.data.data.items
              : [];
            if (items.length === 0) {
              btn.disabled = true;
              btn.textContent = "이전 기록 없음";
              showToast("연결된 이전 시퀀스(#" + rec.prevSeq + ")를 찾을 수 없습니다.");
              return;
            }
            var mapped = mapLiveAuditItem(items[0]);
            if (!AUDIT_RECORDS.some(function (x) { return x.seq === mapped.seq; })) {
              AUDIT_RECORDS.push(mapped);
            }
            showAuditRecordUnfiltered(mapped);
            showToast("이전 체인 감사 기록(#" + mapped.seq + ")을 불러왔습니다.");
          });
      }
    });
    document.getElementById("evAuditOpenTrace").addEventListener("click", function () {
      var rec = AUDIT_RECORDS.find(function (r) { return r.seq === auditState.selectedSeq; }) || AUDIT_RECORDS[0];
      setAuditDrawerOpen(false);
      var sel = document.getElementById("evTraceSelector");
      var corr = rec && rec.corr && rec.corr.indexOf("seq-") !== 0 ? rec.corr : "";
      if (corr) setUrlSelectedItem("trace:" + corr);
      jumpToTab("trace");
      if (corr) {
        hydrateEvidencePanel("trace", corr);
      }
    });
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
    document.getElementById("evAuditOpenRca").addEventListener("click", function () {
      var rec = AUDIT_RECORDS.find(function (r) { return r.seq === auditState.selectedSeq; }) || AUDIT_RECORDS[0];
      if (window.fdaiIsPanelDisabled?.("rca")) return;
      setAuditDrawerOpen(false);
      openRcaForCorr(rec ? rec.corr : "");
    });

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

    function renderTraceEmpty(titleText, subText, badgeText, emptyActions) {
      document.getElementById("evTraceStatDuration").textContent = livePanelStatus.trace === "not-measured" ? "미측정" : "-";
      document.getElementById("evTraceStatComplete").textContent = livePanelStatus.trace === "not-measured" ? "미측정" : "-";
      setBadge(document.getElementById("evTraceModeBadge"), "neutral", badgeText || "수집된 데이터 없음");
      document.getElementById("evTraceTitle").textContent = titleText || "수집된 실행 추적 기록 없음";
      document.getElementById("evTraceSub").textContent = subText || "표시할 실행 단계가 없습니다.";
      document.getElementById("evTraceTarget").textContent = "-";
      document.getElementById("evTraceResIcon").src = "/azure-icons/monitor.svg";
      document.getElementById("evTraceTicks").replaceChildren(mk("span", { text: "-" }));
      var acts = Array.isArray(emptyActions) ? emptyActions : [];
      if (acts.length === 0 && livePanelStatus.trace === "not-measured") {
        acts = [
          { label: "다시 시도", accent: true, onClick: function () { hydrateEvidencePanel("trace", traceState.id || undefined); } }
        ];
      } else if (acts.length === 0 && livePanelStatus.trace !== "loading") {
        acts = [
          { label: "최근 목록으로 복귀", accent: true, onClick: function () { var rb = document.getElementById("evTraceLookupReset"); if (rb && !rb.hidden) rb.click(); else hydrateEvidencePanel("trace"); } }
        ];
      }
      var emptyCard = makeEmptyStateCard({
        title: titleText || "수집된 실행 추적 기록 없음",
        badge: badgeText || "수집 항목 없음",
        badgeTone: "neutral",
        desc: subText || "조회된 실행 추적 기록이 없습니다.",
        actions: acts
      });
      emptyCard.style.margin = "12px 16px";
      document.getElementById("evTraceRows").replaceChildren(emptyCard);
      document.getElementById("evTraceLifecycle").replaceChildren();
      document.getElementById("evTraceLineage").replaceChildren(
        mk("div", { className: "ev-empty-box" }, [mk("span", { text: "단계별 판단 흐름 정보가 없습니다." })])
      );
      document.getElementById("evTraceSelTitle").textContent = "-";
      document.getElementById("evTraceSelActor").textContent = "-";
      document.getElementById("evTraceSelMeta").textContent = "-";
      document.getElementById("evTraceSelTier").textContent = "-";
      document.getElementById("evTraceSelBody").textContent = subText || "선택된 실행 단계가 없습니다.";
      var techEl = document.getElementById("evTraceSelTechRows");
      if (techEl) techEl.replaceChildren();
      document.getElementById("evTraceLinks").replaceChildren();
      document.getElementById("evTraceTableMeta").textContent = "0개 단계";
      document.getElementById("evTraceRawTable").replaceChildren();
    }

    function renderTrace() {
      if (window.fdaiTip) window.fdaiTip.hide();
      if (livePanelStatus.trace === "loading") {
        setPanelBusy("trace", true);
        renderTraceEmpty("실행 추적 불러오는 중...", "워크플로와 운영 이력에서 단계별 실행 흐름을 조회하고 있습니다.", "운영 데이터 조회 중");
        return;
      }
      setPanelBusy("trace", false);
      if (livePanelStatus.trace === "not-measured") {
        var rTxt = livePanelReason.trace || "실시간 운영 이력에 연결되지 않았습니다.";
        renderTraceEmpty("실행 추적 미측정", "현재 실시간 운영 이력에 연결할 수 없어 값을 표시하지 않습니다 (" + rTxt + ").", "미측정");
        return;
      }
      var trKeys = Object.keys(TRACES);
      var tr = TRACES[traceState.id] || TRACES[trKeys[0]];
      if (!tr) {
        renderTraceEmpty("수집된 실행 추적 기록 없음", "현재 워크플로 및 운영 이력에 조회된 실행 추적 사건이 없습니다.", "수집된 데이터 없음");
        return;
      }
      if (!TRACES[traceState.id] && trKeys[0]) traceState.id = trKeys[0];
      if (traceState.spanIdx >= tr.spans.length) traceState.spanIdx = tr.defaultSpan || 0;
      var activeSpan = tr.spans[traceState.spanIdx] || tr.spans[0];
      var traceSig = traceState.id + "|" + traceState.spanIdx + "|" + tr.spans.length + "|" + tr.duration + "|" + (activeSpan ? activeSpan.seq : "") + "|" + (traceState.slowOnly ? "1" : "0") + "|" + (traceState.q || "");
      if (traceSig === lastTraceRenderSig && document.getElementById("evTraceRows").childElementCount > 0) {
        return;
      }
      lastTraceRenderSig = traceSig;

      document.getElementById("evTraceStatDuration").textContent = tr.duration;
      document.getElementById("evTraceStatComplete").textContent = tr.complete;
      setBadge(document.getElementById("evTraceModeBadge"), tr.badgeTone || "live", tr.badge);
      document.getElementById("evTraceTitle").textContent = hzClean(tr.title);
      var activeStatusLead = activeSpan ? (activeSpan.status || "기록됨") : "확인 중";
      document.getElementById("evTraceSub").textContent = "총 " + tr.spans.length + "단계 · 전체 소요 " + tr.duration + " · 선택 단계 상태: " + activeStatusLead + " · 단계를 선택하면 상세 내용과 판단 흐름이 연동됩니다.";
      document.getElementById("evTraceTarget").textContent = hzClean(hzResourceType(tr.target));
      document.getElementById("evTraceResIcon").src = safeAssetSrc(tr.targetIcon || "/azure-icons/monitor.svg");
      var traceCorrHost = document.getElementById("evTraceCorrChipHost");
      if (traceCorrHost) {
        traceCorrHost.replaceChildren();
        if (traceState.id) {
          traceCorrHost.appendChild(makeCopyChip("추적 번호", traceState.id, "사건 추적 번호를 클립보드에 복사했습니다."));
        }
      }
      var traceHeadTime = document.getElementById("evTraceHeadTime");
      if (traceHeadTime) {
        var spanIso = activeSpan && (activeSpan.recordedAt || activeSpan.startedAt || "");
        var spanDt = spanIso ? parseIsoDateSafe(spanIso) : null;
        if (spanDt) {
          var isoVal = spanDt.toISOString();
          traceHeadTime.setAttribute("data-fdai-reltime", isoVal);
          traceHeadTime.setAttribute("data-live-reltime", isoVal);
          traceHeadTime.setAttribute("datetime", isoVal);
          traceHeadTime.textContent = safeFormatTimezone(isoVal, "full") + " (" + formatRelTimeKo(isoVal) + ")";
          traceHeadTime.hidden = false;
        } else {
          traceHeadTime.hidden = true;
        }
      }
      document.getElementById("evTraceTicks").replaceChildren.apply(
        document.getElementById("evTraceTicks"),
        (tr.ticks || []).map(function (t) { return mk("span", { text: t }); })
      );

      var slowChipBtn = document.getElementById("evTraceSlowOnly");
      if (slowChipBtn) {
        slowChipBtn.classList.toggle("is-active", !!traceState.slowOnly);
        slowChipBtn.setAttribute("aria-pressed", String(!!traceState.slowOnly));
      }
      var spanQueryLow = String(traceState.q || "").trim().toLowerCase();
      var visibleSpans = (tr.spans || []).map(function (sp, origIdx) {
        return { sp: sp, origIdx: origIdx };
      }).filter(function (entry) {
        if (traceState.slowOnly && !(typeof entry.sp.durationMs === "number" && entry.sp.durationMs > 500)) {
          return false;
        }
        if (spanQueryLow) {
          var hay = (String(entry.sp.name || "") + " " + String(entry.sp.actor || "") + " " + String(entry.sp.status || "") + " " + String(entry.sp.body || "") + " " + String(entry.sp.tier || "")).toLowerCase();
          if (hay.indexOf(spanQueryLow) === -1) return false;
        }
        return true;
      });
      var rowsHost = document.getElementById("evTraceRows");
      var rowsFrag = document.createDocumentFragment();
      var bottleneckIdx = -1;
      var maxSpanMs = 0;
      (tr.spans || []).forEach(function (sp, idx) {
        var msVal = (typeof sp.durationMs === "number" && Number.isFinite(sp.durationMs)) ? sp.durationMs : 0;
        if (msVal > maxSpanMs) {
          maxSpanMs = msVal;
          bottleneckIdx = idx;
        }
      });
      if ((traceState.slowOnly || spanQueryLow) && visibleSpans.length === 0) {
        rowsHost.replaceChildren(
          makeEmptyStateCard({
            title: spanQueryLow ? "검색 조건과 일치하는 실행 단계가 없습니다" : "500ms를 초과한 느린 단계가 없습니다",
            badge: spanQueryLow ? "검색 결과 0건" : "느린 단계 0건",
            badgeTone: spanQueryLow ? "neutral" : "live",
            desc: spanQueryLow
              ? ("입력한 검색어('" + traceState.q.trim() + "')와 일치하는 단계·에이전트·상태가 없습니다.")
              : "현재 추적의 모든 단계가 500ms 이하이거나 개별 지연 시간이 미측정 상태입니다.",
            actions: [{
              label: "전체 단계 보기",
              accent: true,
              onClick: function () {
                traceState.slowOnly = false;
                traceState.q = "";
                var spSearch = document.getElementById("evTraceSpanSearch");
                if (spSearch) spSearch.value = "";
                syncEvidenceUrlParams({ slow: null });
                lastTraceRenderSig = "";
                renderTrace();
              }
            }]
          })
        );
      } else {
      visibleSpans.forEach(function (entry) {
        var sp = entry.sp;
        var idx = entry.origIdx;
        var isOn = idx === traceState.spanIdx;
        var isBottleneck = idx === bottleneckIdx && maxSpanMs > 0 && tr.spans.length > 1;
        var spTone = toneFromCssVar(sp.color);
        var titleChildren = [mk("span", { className: "ev-wf-label-title", text: sp.name })];
        if (isBottleneck) {
          var bnLbl = sp.latencyLabel || safeFormatDurationMs(maxSpanMs);
          var bnPrefix = sp.durationMeasured === false ? "최장 구간 · " : "최대 지연 · ";
          titleChildren.push(mk("span", { className: "ev-bottleneck-badge", text: bnPrefix + bnLbl }));
        }
        rowsFrag.appendChild(mk("button", {
          type: "button",
          className: "wf-row ev-wf-row" + (isOn ? " is-active is-selected" : ""),
          "data-trace-span": idx,
          "data-item-id": "trace:" + traceState.id + ":" + idx,
          "aria-selected": String(isOn),
          "aria-pressed": String(isOn),
          "data-ut-title": sp.name + " · " + sp.actor,
          "data-ut-val": sp.offset + " · " + sp.status,
          "data-ut-body": sp.body,
          "data-ut-meta": sp.tier + (sp.stepLabel ? (" · " + sp.stepLabel) : (sp.dur ? (" · " + sp.dur) : "")) + " · 클릭하여 단계별 흐름 연동",
          "data-ut-tone": spTone,
          onClick: function () {
            traceState.spanIdx = idx;
            if (traceState.id) setUrlSelectedItem("trace:" + traceState.id, { extraParams: { span: idx } });
            renderTrace();
          },
          onKeydown: function (e) {
            var nextIdx = null;
            if (e.key === "ArrowDown") nextIdx = Math.min(tr.spans.length - 1, idx + 1);
            else if (e.key === "ArrowUp") nextIdx = Math.max(0, idx - 1);
            else if (e.key === "Home") nextIdx = 0;
            else if (e.key === "End") nextIdx = tr.spans.length - 1;
            if (nextIdx !== null && nextIdx !== idx) {
              e.preventDefault();
              traceState.spanIdx = nextIdx;
              if (traceState.id) setUrlSelectedItem("trace:" + traceState.id, { extraParams: { span: nextIdx } });
              renderTrace();
              var focusTarget = document.querySelector('[data-trace-span="' + nextIdx + '"]');
              if (focusTarget) focusTarget.focus();
            }
          }
        }, [
          mk("span", { className: "ev-wf-label" }, [
            mk("img", { className: "ev-icon-sm", src: safeAssetSrc(sp.icon || "/agent-icons/odin.svg"), alt: "" }),
            mk("span", { className: "ev-wf-label-copy" }, [
              mk("span", { style: { display: "inline-flex", alignItems: "center", flexWrap: "wrap", gap: "4px" } }, titleChildren),
              mk("span", { className: "ev-wf-label-actor", text: sp.actor })
            ])
          ]),
          mk("div", { className: "wf-track" }, (function () {
            var rawLeft = Number(sp.left);
            var clampedLeft = Number.isFinite(rawLeft) ? Math.max(0, Math.min(86, rawLeft)) : 0;
            var rawWidth = Number(sp.width);
            var clampedWidth = Number.isFinite(rawWidth)
              ? Math.max(4, Math.min(rawWidth, Math.max(4, 100 - clampedLeft)))
              : Math.min(18, Math.max(4, 100 - clampedLeft));
            var msLbl = sp.latencyLabel || (typeof sp.durationMs === "number" && sp.durationMs >= 0
              ? safeFormatDurationMs(sp.durationMs)
              : (sp.dur && /\d+\s*(ms|s|초|분)/i.test(String(sp.dur)) ? String(sp.dur) : ""));
            var barEl = mk("div", {
              className: "wf-bar",
              style: { left: clampedLeft + "%", width: clampedWidth + "%", background: sp.color },
              "data-ut-title": sp.name,
              "data-ut-val": sp.offset + (msLbl ? (" · " + msLbl) : "") + " · " + sp.status,
              "data-ut-body": sp.body,
              "data-ut-tone": spTone
            });
            if (!msLbl) return [barEl];
            var barEnd = clampedLeft + clampedWidth;
            var placeBefore = barEnd > 78 && clampedLeft >= 18;
            var lblStyle = placeBefore
              ? { right: (100 - clampedLeft + 1.5).toFixed(1) + "%" }
              : { left: Math.min(86, barEnd + 1.5).toFixed(1) + "%" };
            return [
              barEl,
              mk("span", { className: "ev-wf-bar-ms", style: lblStyle, text: msLbl })
            ];
          })()),
          mk("span", { className: "ev-wf-time" }, [
            mk("span", { className: "ev-wf-time-main", text: sp.latencyLabel ? (sp.offset + " · " + sp.latencyLabel) : sp.offset }),
            mk("span", { className: "ev-wf-time-sub", text: sp.status || sp.dur })
          ])
        ]));
      });
      rowsHost.replaceChildren(rowsFrag);
      }

      var lcHost = document.getElementById("evTraceLifecycle");
      var lcFrag = document.createDocumentFragment();
      (tr.lifecycle || []).forEach(function (lc, idx) {
        var st = String(lc.state || "");
        var isAlert = st.indexOf("차단") !== -1 || st.indexOf("경고") !== -1;
        var isDoneLabel = (st === "완료" || st === "통과" || st === "기록 완료" || st === "기록됨" || st === "평가 완료" || st === "연결됨" || st === "검증 완료" || st === "실행 기록됨" || st === "승인 완료" || st === "승인 기록" || st === "승인 단계 기록");
        var isWait = !isAlert && !isDoneLabel && (lc.current || st.indexOf("대기") !== -1 || st.indexOf("요청") !== -1);
        var isDone = !isAlert && !isWait && isDoneLabel;
        var tone = isAlert ? "sec" : (isWait ? "human" : (isDone ? "live" : "neutral"));
        var dotColor = isAlert ? "var(--sig-sec)" : (isWait ? "var(--sig-human)" : (isDone ? "var(--sig-live)" : "var(--cs-hairline)"));
        var stepSym = isAlert ? "!" : (isWait ? "▲" : (isDone ? "✓" : "○"));
        var stageMatchIdx = lc.key ? tr.spans.findIndex(function (s) { return s.lineageKey === lc.key; }) : -1;
        var isCurrentSpanStage = activeSpan && lc.key && activeSpan.lineageKey === lc.key;
        lcFrag.appendChild(mk("button", {
          type: "button",
          className: "cs-step ev-lc-step-btn" + (isCurrentSpanStage || (lc.current && !isDone) ? " is-current" : isDone ? " is-done" : "") + (stageMatchIdx < 0 ? " is-disabled" : ""),
          "aria-current": isCurrentSpanStage ? "step" : null,
          "data-ut-title": lc.step,
          "data-ut-val": lc.state,
          "data-ut-body": (tr.target || traceState.id) + " 사건의 6단계 안전 실행 흐름 중 " + lc.step + " 상태입니다." + (stageMatchIdx >= 0 ? " 클릭하면 해당 단계로 이동합니다." : ""),
          "data-ut-tone": tone,
          onClick: function () {
            if (stageMatchIdx >= 0) {
              traceState.spanIdx = stageMatchIdx;
              if (traceState.id) setUrlSelectedItem("trace:" + traceState.id, { extraParams: { span: stageMatchIdx } });
              renderTrace();
            }
          }
        }, [
          mk("span", { className: "ev-lc-sym", "aria-hidden": "true", style: { color: dotColor }, text: stepSym }),
          mk("strong", { text: lc.step }),
          mk("span", { className: "cell-muted", text: lc.state })
        ]));
        if (idx < (tr.lifecycle || []).length - 1) {
          lcFrag.appendChild(mk("span", { className: "cs-step-sep", "aria-hidden": "true", text: "›" }));
        }
      });
      lcHost.replaceChildren(lcFrag);

      var lineageHost = document.getElementById("evTraceLineage");
      var lineageFrag = document.createDocumentFragment();
      (tr.lineage || []).forEach(function (ln) {
        var on = activeSpan && ln.key === activeSpan.lineageKey;
        var matchIdx = tr.spans.findIndex(function (s) { return s.lineageKey === ln.key; });
        var headChildren = [mk("strong", { text: ln.stage + " · " + ln.title })];
        if (on) headChildren.push(makeBadgeEl("live", "현재 선택"));
        lineageFrag.appendChild(mk("button", {
          type: "button",
          className: "ev-lineage-btn" + (on ? " is-active" : ""),
          "data-lineage-key": ln.key,
          "aria-pressed": String(!!on),
          "data-ut-title": ln.stage + " " + ln.title,
          "data-ut-val": on ? "현재 선택됨" : (matchIdx >= 0 ? "클릭하여 이동" : "기록 없음"),
          "data-ut-body": ln.meta,
          "data-ut-meta": matchIdx >= 0 ? "클릭하면 해당 실행 단계로 이동합니다" : "이 사건에서 실행되지 않은 단계입니다",
          "data-ut-tone": on ? "live" : "auto",
          onClick: function () {
            if (matchIdx >= 0) {
              traceState.spanIdx = matchIdx;
              if (traceState.id) setUrlSelectedItem("trace:" + traceState.id, { extraParams: { span: matchIdx } });
              renderTrace();
            }
          }
        }, [
          mk("div", { className: "ev-lineage-head" }, headChildren),
          mk("span", { className: "cell-muted", style: { fontSize: "12px" }, text: ln.meta })
        ]));
      });
      lineageHost.replaceChildren(lineageFrag);

      if (activeSpan) {
        document.getElementById("evTraceSelTitle").textContent = activeSpan.name;
        document.getElementById("evTraceSelActor").textContent = activeSpan.actor;
        var selDurFmt = activeSpan.latencyLabel || (typeof activeSpan.durationMs === "number" ? safeFormatDurationMs(activeSpan.durationMs) : "");
        var isBottleneckSpan = traceState.spanIdx === bottleneckIdx && maxSpanMs > 0 && tr.spans.length > 1;
        var bnBadgeEl = document.getElementById("evTraceSelBottleneck");
        if (bnBadgeEl) {
          bnBadgeEl.hidden = false;
          var bnBadgeText = isBottleneckSpan
            ? (activeSpan.durationMeasured === false ? "최장 구간" : "지연 구간")
            : "정상 구간";
          setBadge(bnBadgeEl, isBottleneckSpan ? (activeSpan.durationMeasured === false ? "human" : "sec") : "live", bnBadgeText);
        }
        var prevSpanBtn = document.getElementById("evTracePrevSpan");
        var nextSpanBtn = document.getElementById("evTraceNextSpan");
        if (prevSpanBtn) {
          prevSpanBtn.disabled = traceState.spanIdx <= 0;
          prevSpanBtn.title = prevSpanBtn.disabled ? "첫 번째 단계여서 이전 단계로 이동할 수 없습니다" : "이전 단계로 이동";
          prevSpanBtn.onclick = function () {
            if (traceState.spanIdx > 0) {
              traceState.spanIdx -= 1;
              renderTrace();
            }
          };
        }
        if (nextSpanBtn) {
          nextSpanBtn.disabled = traceState.spanIdx >= (tr.spans.length - 1);
          nextSpanBtn.title = nextSpanBtn.disabled ? "마지막 단계여서 다음 단계로 이동할 수 없습니다" : "다음 단계로 이동";
          nextSpanBtn.onclick = function () {
            if (traceState.spanIdx < tr.spans.length - 1) {
              traceState.spanIdx += 1;
              renderTrace();
            }
          };
        }
        document.getElementById("evTraceSelMeta").textContent = activeSpan.offset + (selDurFmt ? (" · " + selDurFmt) : "") + " · " + activeSpan.status + (activeSpan.stepLabel ? (" (" + activeSpan.stepLabel + ")") : "");
        document.getElementById("evTraceSelTier").textContent = activeSpan.tier;
        renderRichProseInto(document.getElementById("evTraceSelBody"), activeSpan.body, traceState.q || "", "terms");
        var selTimeEl = document.getElementById("evTraceSelTime");
        if (selTimeEl) {
          var spanWhen = (activeSpan.recordedAt || activeSpan.startedAt)
            ? safeFormatTimezone(activeSpan.recordedAt || activeSpan.startedAt, "full")
            : "시각 미측정";
          selTimeEl.classList.add("insp-kv-wrap");
          selTimeEl.setAttribute("data-ut-tip", (tr.target || "") + " (" + spanWhen + ")");
          selTimeEl.textContent = spanWhen;
        }
        var selAdviceEl = document.getElementById("evTraceSelAdvice");
        if (selAdviceEl) {
          var stTxt = String(activeSpan.status || "");
          var isSlowSpan = typeof activeSpan.durationMs === "number" && activeSpan.durationMs > 500;
          var adviceTxt = /차단|거부|실패|오류/.test(stTxt)
            ? "연결된 운영 이력과 정책 위반 사유를 대조한 뒤 담당자 승인 경로를 확인하세요."
            : (/보류|대기/.test(stTxt)
              ? "추가 확인 또는 승인 대기 단계입니다. 원인 분석(RCA)에서 관련 관측 항목을 확인하세요."
              : (isSlowSpan
                ? (activeSpan.durationMeasured === false
                  ? "이전 단계 이후 500ms 이상 경과한 구간입니다. 필요 시 상단 '조사 체크리스트 추가'로 후속 확인을 등록하세요."
                  : "500ms를 초과한 지연 단계입니다. 상단 '조사 체크리스트 추가'로 후속 확인을 등록하세요.")
                : "정상 기록된 단계입니다. 필요 시 연결 운영 이력(#" + (activeSpan.auditSeq || "-") + ")에서 기록 위변조 여부를 확인하세요."));
          selAdviceEl.classList.add("insp-kv-wrap");
          selAdviceEl.setAttribute("data-ut-tip", adviceTxt);
          selAdviceEl.textContent = adviceTxt;
        }
        var techRowsHost = document.getElementById("evTraceSelTechRows");
        if (techRowsHost) {
          var readableSource = activeSpan.sourceLabel
            || (activeSpan.rawSource === "process_event" ? "워크플로 실행 기록" : (activeSpan.rawSource === "audit_log" ? "운영 이력 기록" : "운영 기록"));
          var traceTechRows = [
            makeTechRow("사건 추적 번호", traceState.id || "-"),
            makeTechRow("기록 출처 구분", readableSource),
            makeTechRow("처리 구분", activeSpan.tier || "-")
          ];
          if (activeSpan.stepLabel) traceTechRows.push(makeTechRow("세부 단계명", activeSpan.stepLabel));
          var spanStartStr = (activeSpan.startedAt || activeSpan.recordedAt) ? safeFormatTimezone(activeSpan.startedAt || activeSpan.recordedAt, "full") : "-";
          var spanEndStr = activeSpan.endedAt ? safeFormatTimezone(activeSpan.endedAt, "full") : spanStartStr;
          traceTechRows.push(
            makeTechRow("연결 운영 이력 번호", activeSpan.auditSeq ? ("#" + activeSpan.auditSeq) : "-"),
            makeTechRow("시작 · 종료 시각", spanStartStr === spanEndStr ? spanStartStr : (spanStartStr + " → " + spanEndStr)),
            makeTechRow("소요 측정 구분", activeSpan.durationMeasured ? "단계 자체 실측 지연" : "이전 단계와의 시각 간격")
          );
          techRowsHost.replaceChildren.apply(techRowsHost, traceTechRows);
        }
      }

      var linksHost = document.getElementById("evTraceLinks");
      var auditLinkBtn = mk("a", {
        className: "insp-action-item",
        id: "evTraceToAudit",
        "data-action-surface": "sidebar",
        href: activeSpan && activeSpan.auditSeq ? buildPanelItemUrl("audit", "audit:" + activeSpan.auditSeq) : buildPanelItemUrl("audit", ""),
        onClick: function (ev) {
          ev.preventDefault();
          resetAuditFilters(true);
          var targetAuditItem = (activeSpan && activeSpan.auditSeq) ? ("audit:" + activeSpan.auditSeq) : "";
          if (activeSpan && activeSpan.auditSeq) {
            auditState.selectedSeq = activeSpan.auditSeq;
          }
          setAuditDrawerOpen(true);
          renderAuditList();
          if (window.FdaiUrlState && typeof window.FdaiUrlState.set === "function") {
            try { window.FdaiUrlState.set({ tab: "audit", item: targetAuditItem || null, corr: traceState.id || null }); } catch (_e) { window.__fdaiReportDiag?.("evidence", _e); }
          }
          jumpToTab("audit", targetAuditItem ? { itemId: targetAuditItem } : {});
          if (targetAuditItem) applyDeepLinkForPanel("audit", targetAuditItem);
        }
      }, [
        mk("span", { text: "운영 이력에서 상세 확인" })
      ]);
      var rcaLinkBtn = mk("a", {
        className: "insp-action-item",
        id: "evTraceToRca",
        "data-action-surface": "navigate",
        href: buildPanelItemUrl("rca", traceState.id ? ("rca:" + traceState.id) : ""),
        onClick: function (ev) {
          ev.preventDefault();
          openRcaForCorr(traceState.id);
        }
      }, [
        mk("span", { text: "이 사건의 원인 분석 보기" })
      ]);
      linksHost.replaceChildren(
        auditLinkBtn,
        rcaLinkBtn,
        mk("button", { type: "button", className: "insp-action-item", "data-open-chat-context": "", "data-action-surface": "chat" }, [
          mk("span", { text: "AI에게 이 단계 상세 물어보기" })
        ])
      );

      document.getElementById("evTraceTableMeta").textContent = tr.spans.length + "개 단계";
      var rawTable = document.getElementById("evTraceRawTable");
      rawTable.replaceChildren.apply(
        rawTable,
        visibleSpans.map(function (entry) {
          var sp = entry.sp;
          var idx = entry.origIdx;
          var isBn = idx === bottleneckIdx && maxSpanMs > 0 && tr.spans.length > 1;
          var nameCellChildren = [mk("span", { text: sp.name })];
          if (isBn) {
            nameCellChildren.push(mk("span", { className: "ev-bottleneck-badge", text: sp.durationMeasured === false ? "최장 구간" : "지연" }));
          }
          var isSpanOn = idx === traceState.spanIdx;
          function pickRawSpan() {
            traceState.spanIdx = idx;
            renderTrace();
          }
          return mk("tr", {
            className: "ev-trace-raw-row" + (isSpanOn ? " is-selected" : ""),
            tabindex: "0",
            "aria-selected": String(isSpanOn),
            "data-trace-span": String(idx),
            onClick: pickRawSpan,
            onKeydown: function (ev) {
              if (ev.key === "Enter" || ev.key === " ") {
                ev.preventDefault();
                pickRawSpan();
              }
            }
          }, [
            mk("td", { className: "ev-num-tabular", text: String(idx + 1) }),
            mk("td", null, nameCellChildren),
            mk("td", { text: sp.actor }),
            mk("td", { className: "ev-num-tabular", text: sp.latencyLabel ? (sp.offset + " (" + sp.latencyLabel + ")") : sp.offset }),
            mk("td", { text: sp.status })
          ]);
        })
      );
      if (evColPickerInstances.evTraceTableEl && typeof evColPickerInstances.evTraceTableEl.apply === "function") {
        evColPickerInstances.evTraceTableEl.apply();
      }
      if (typeof window.fdaiEnforceSvgEdgeBehindNode === "function") {
        window.fdaiEnforceSvgEdgeBehindNode(document.getElementById("evTraceWb"));
      }
    }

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
        var bottleneckSpan = null;
        var maxMs = -1;
        tr.spans.forEach(function (sp) {
          if (typeof sp.durationMs === "number" && Number.isFinite(sp.durationMs) && sp.durationMs > maxMs) {
            maxMs = sp.durationMs;
            bottleneckSpan = sp;
          }
        });
        var pickSpan = bottleneckSpan || tr.spans[traceState.spanIdx] || tr.spans[0];
        var durTxt = pickSpan.latencyLabel || (typeof pickSpan.durationMs === "number" ? safeFormatDurationMs(pickSpan.durationMs) : (pickSpan.offset || "미측정"));
        safeAddChecklistItem(
          "지연 단계 조사 · " + (pickSpan.name || "단계") + " (" + durTxt + ")",
          "사건 추적 번호: " + (traceState.id || "-") + " · 담당 주체: " + (pickSpan.actor || "-") + " · 상태: " + (pickSpan.status || "-"),
          { panel: "trace", correlation_id: traceState.id || null, duration_ms: pickSpan.durationMs || null },
          this
        );
      });
    }
    if (traceSlowOnlyBtn) {
      traceSlowOnlyBtn.addEventListener("click", function () {
        traceState.slowOnly = !traceState.slowOnly;
        syncEvidenceUrlParams({ slow: traceState.slowOnly ? "1" : null });
        lastTraceRenderSig = "";
        renderTrace();
        showToast(traceState.slowOnly ? "500ms 초과 느린 단계만 표시합니다." : "전체 실행 단계를 표시합니다.");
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

    document.getElementById("evTraceSelector").addEventListener("change", function (e) {
      traceState.id = e.target.value;
      if (!traceState.id) return;
      setUrlSelectedItem("trace:" + traceState.id);
      syncEvidenceUrlParams({ span: null, corr: traceState.id });
      hydrateEvidencePanel("trace", traceState.id);
      showToast("실행 추적 데이터를 갱신했습니다.");
    });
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

