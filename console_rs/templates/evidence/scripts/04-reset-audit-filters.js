    function resetAuditFilters(skipLiveReload) {
      auditState.q = "";
      auditState.cat = "all";
      auditState.win = "all";
      auditState.agent = "all";
      auditState.mode = "all";
      auditState.sev = "all";
      auditState.status = "";
      auditState.corr = "";
      auditLiveMeta.serverAgent = "";
      setPanelDeepLinkNotice("audit", null);
      document.getElementById("evAuditSearch").value = "";
      document.getElementById("evAuditWindow").value = "all";
      document.getElementById("evAuditAgent").value = "all";
      document.getElementById("evAuditMode").value = "all";
      var sevEl = document.getElementById("evAuditSeverity");
      if (sevEl) sevEl.value = "all";
      if (!skipLiveReload && activeEvidencePanelId() === "audit") {
        syncEvidenceUrlParams({ q: null, window: null, agent: null, mode: null, severity: null, category: null, corr: null, status: null });
      }
      saveEvidenceUiPrefs();
      renderAuditList();
      if (!skipLiveReload && isEvidenceLiveMode()) {
        fetchLiveAudit({ append: false });
      }
    }

    var onAuditSearchDebounced = debounce(function () {
      if (activeEvidencePanelId() === "audit") {
        syncEvidenceUrlParams({ q: auditState.q.trim() || null });
      }
      renderAuditList();
      if (isEvidenceLiveMode()) {
        fetchLiveAudit({ append: false });
      }
    }, 250);
    var auditSearchInput = document.getElementById("evAuditSearch");
    auditSearchInput.addEventListener("input", function (e) {
      auditState.q = e.target.value;
      onAuditSearchDebounced();
    });
    auditSearchInput.addEventListener("keydown", function (e) {
      if (e.key === "Enter") {
        e.preventDefault();
        auditState.q = auditSearchInput.value;
        if (activeEvidencePanelId() === "audit") {
          syncEvidenceUrlParams({ q: auditState.q.trim() || null });
        }
        renderAuditList();
        if (isEvidenceLiveMode()) {
          fetchLiveAudit({ append: false });
        }
      }
    });
    document.getElementById("evAuditWindow").addEventListener("change", function (e) {
      auditState.win = e.target.value;
      syncEvidenceUrlParams({ window: auditState.win === "all" ? null : auditState.win });
      saveEvidenceUiPrefs();
      renderAuditList();
      if (isEvidenceLiveMode()) {
        fetchLiveAudit({ append: false });
      }
    });
    document.getElementById("evAuditAgent").addEventListener("change", function (e) {
      auditState.agent = e.target.value;
      syncEvidenceUrlParams({ agent: auditState.agent === "all" ? null : auditState.agent });
      renderAuditList();
      if (isEvidenceLiveMode()) {
        fetchLiveAudit({ append: false });
      }
    });
    var auditSevSel = document.getElementById("evAuditSeverity");
    if (auditSevSel) {
      auditSevSel.addEventListener("change", function (e) {
        auditState.sev = e.target.value;
        syncEvidenceUrlParams({ severity: auditState.sev === "all" ? null : auditState.sev });
        saveEvidenceUiPrefs();
        renderAuditList();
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
        if (isEvidenceLiveMode()) {
          fetchLiveAudit({ append: false });
        }
        showToast("감사 로그 표시 건수를 " + nextLim + "건으로 변경했습니다.");
      });
    }
    document.getElementById("evAuditMode").addEventListener("change", function (e) {
      auditState.mode = e.target.value;
      syncEvidenceUrlParams({ mode: auditModeToUrlParam(auditState.mode) });
      saveEvidenceUiPrefs();
      renderAuditList();
      if (isEvidenceLiveMode()) {
        fetchLiveAudit({ append: false });
      }
    });
    document.querySelectorAll("#evAuditChips [data-audit-cat]").forEach(function (chip) {
      chip.addEventListener("click", function () {
        auditState.cat = chip.getAttribute("data-audit-cat") || "all";
        syncEvidenceUrlParams({ category: auditState.cat === "all" ? null : auditState.cat });
        saveEvidenceUiPrefs();
        renderAuditList();
        if (isEvidenceLiveMode()) {
          fetchLiveAudit({ append: false });
        }
      });
    });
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
        if (isEvidenceLiveMode()) {
          fetchLiveAudit({ append: false });
        }
      });
    });
    document.getElementById("evAuditReset").addEventListener("click", function () {
      resetAuditFilters(false);
      flashButtonFeedback(this, "초기화됨 ✓", 1400);
      showToast("감사 로그 필터를 모두 초기화했습니다.");
    });
    var auditSaveViewBtn = document.getElementById("evAuditSaveView");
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
    if (auditSaveViewBtn) {
      auditSaveViewBtn.addEventListener("click", function () {
        var labelParts = ["감사 로그"];
        if (auditState.cat !== "all") labelParts.push(auditState.cat);
        if (auditState.win !== "all") labelParts.push(auditState.win);
        if ((auditState.q || "").trim()) labelParts.push("\"" + auditState.q.trim().slice(0, 24) + "\"");
        safeSaveView("audit", labelParts.join(" · "), {
          q: auditState.q,
          cat: auditState.cat,
          win: auditState.win,
          agent: auditState.agent,
          mode: auditState.mode,
          sev: auditState.sev,
          limit: auditState.pageSize || 25
        }, this);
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
        if (isEvidenceLiveMode()) {
          btn.setAttribute("aria-busy", "true");
          fetchLiveAudit({ append: false });
          setTimeout(function () { btn.removeAttribute("aria-busy"); }, 420);
          flashButtonFeedback(btn, "갱신됨 ✓", 1500);
          showToast("운영 이력과 무결성 상태를 최신화했습니다.");
        } else {
          renderAuditList();
          flashButtonFeedback(btn, "갱신됨 ✓", 1500);
        }
      });
    }
    var setAuditExportMenuOpen = bindActionMenu("evAuditExportMenu", "evAuditExportMenuBtn", "evAuditExportMenuPop");
    var setTraceShareMenuOpen = bindActionMenu("evTraceShareMenu", "evTraceShareMenuBtn", "evTraceShareMenuPop");
    var loadMoreBtn = document.getElementById("evAuditLoadMore");
    if (loadMoreBtn) {
      loadMoreBtn.addEventListener("click", function () {
        if (isEvidenceLiveMode() && auditLiveMeta.nextBeforeSeq && !auditLiveMeta.loading) {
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
      if (isEvidenceLiveMode() && stalePanels.audit && !auditLiveMeta.loading && !isEvidenceChatOpen()) {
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
    var auditScratchpadBtn = document.getElementById("evAuditScratchpad");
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
    if (auditScratchpadBtn) {
      auditScratchpadBtn.addEventListener("click", function () {
        var rec = AUDIT_RECORDS.find(function (r) { return r.seq === auditState.selectedSeq; }) || AUDIT_RECORDS[0];
        if (!rec) { showToast("추가할 감사 기록이 없습니다."); return; }
        var body = [
          "- 시퀀스: #" + rec.seq,
          "- 발생 시각 (KST): " + hzKstTimestamp(rec.time),
          "- 담당 주체: " + (rec.actorRole || rec.actor || "-"),
          "- 대상 리소스: " + (rec.targetLabel || rec.target || "대상 미지정"),
          "- 처리 결과: " + (rec.status || "-"),
          "- SHA-256: " + (rec.entryHash || "-")
        ].join("\n");
        safeAppendScratchpad("감사 #" + rec.seq + " · " + (rec.title || ""), body, { panel: "audit", seq: rec.seq }, this);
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
          total_records: isEvidenceLiveMode() && auditLiveMeta.totalCount > 0 ? auditLiveMeta.totalCount : AUDIT_RECORDS.length,
          filtered_records: rows.length,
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
    document.getElementById("evAuditExportJson").addEventListener("click", function () {
      var rows = filteredAuditRecords();
      if (!rows.length) { showToast("내보낼 감사 기록이 없습니다."); return; }
      var payload = Object.assign({}, currentExportBoundaryMeta(), {
        exported_count: rows.length,
        records: rows.map(function (r) { return Object.assign({}, r.raw, { title: r.title, entry_hash: r.entryHash, previous_hash: r.prevHash }); })
      });
      downloadText("audit-evidence-bundle.json", JSON.stringify(payload, null, 2), "application/json", "필터링된 감사 증적 번들(" + rows.length + "건 · SHA-256 포함)을 JSON으로 내보냈습니다.");
      flashButtonFeedback(document.getElementById("evAuditExportMenuBtn"), "저장됨 ✓", 1800);
    });
    var auditExportJsonlBtn = document.getElementById("evAuditExportJsonl");
    if (auditExportJsonlBtn) {
      auditExportJsonlBtn.addEventListener("click", function () {
        var rows = filteredAuditRecords();
        if (!rows.length) { showToast("내보낼 감사 기록이 없습니다."); return; }
        var head = rows[0] || null;
        var tail = rows[rows.length - 1] || null;
        var metaLine = Object.assign({ _record_type: "hash_chain_verification_meta" }, currentExportBoundaryMeta(), {
          integrity_status: liveBridgeState.integrity || "not-measured",
          integrity_alert: !!liveBridgeState.integrityAlert,
          verified_at_kst: lastAuditVerifiedAt || "미측정",
          exported_count: rows.length,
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
          "audit-ledger-export.jsonl",
          "필터링된 운영 이력 " + rows.length + "건(해시 체인 검증 메타 포함)을 JSONL로 내보냈습니다.",
          document.getElementById("evAuditExportMenuBtn")
        );
      });
    }
    document.getElementById("evAuditDownloadSingleJson").addEventListener("click", exportSingleAuditJson);
    document.getElementById("evAuditExportCsv").addEventListener("click", function () {
      var rows = filteredAuditRecords();
      if (!rows.length) { showToast("내보낼 감사 기록이 없습니다."); return; }
      var cols = ["seq", "recorded_at", "actor", "title", "target", "authority_mode", "status", "correlation_id", "action_kind", "entry_hash"];
      var csvRows = rows.map(function (r) {
        return [r.seq, r.time, r.actor, r.title, r.target, r.mode, r.status, r.corr, r.action, r.entryHash];
      });
      safeExportCsvRows(
        cols,
        csvRows,
        "audit-ledger-export.csv",
        "필터링된 감사 로그 " + rows.length + "건(SHA-256 증적 포함)을 CSV로 내보냈습니다.",
        document.getElementById("evAuditExportMenuBtn")
      );
    });
    document.getElementById("evAuditJumpPrev").addEventListener("click", function () {
      var btn = this;
      var rec = AUDIT_RECORDS.find(function (r) { return r.seq === auditState.selectedSeq; });
      if (!rec || !rec.prevSeq) return;
      if (AUDIT_RECORDS.some(function (x) { return x.seq === rec.prevSeq; })) {
        resetAuditFilters(true);
        auditState.selectedSeq = rec.prevSeq;
        setAuditDrawerOpen(true);
        setUrlSelectedItem("audit:" + rec.prevSeq);
        renderAuditList();
        flashButtonFeedback(btn, "이동됨 ✓", 1200);
        showToast("이전 연결 감사 기록(#" + rec.prevSeq + ")으로 이동했습니다.");
        return;
      }
      if (isEvidenceLiveMode() && Number(rec.prevSeq) > 0) {
        btn.disabled = true;
        btn.setAttribute("aria-busy", "true");
        btn.textContent = "이전 기록 조회 중...";
        liveFetchJson("/api/v4/evidence/audit?from_seq=" + encodeURIComponent(String(rec.prevSeq)) + "&through_seq=" + encodeURIComponent(String(rec.prevSeq)) + "&limit=1", "audit-prev-chain")
          .then(function (res) {
            btn.removeAttribute("aria-busy");
            if (!isEvidenceLiveMode() || (res && res.aborted)) {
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
            resetAuditFilters(true);
            auditState.selectedSeq = mapped.seq;
            setAuditDrawerOpen(true);
            setUrlSelectedItem("audit:" + mapped.seq);
            renderAuditList();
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
      if (corr && !isEvidenceLiveMode() && TRACES[corr]) {
        sel.value = corr;
        traceState.id = corr;
        traceState.spanIdx = TRACES[corr].defaultSpan || 0;
        renderTrace();
      } else if (corr && isEvidenceLiveMode()) {
        hydrateEvidencePanel("trace", corr);
      }
    });
    function openRcaForCorr(corr) {
      var keys = Object.keys(RCA_CASES);
      var targetCase = keys.find(function (k) {
        return k === corr || (RCA_CASES[k] && RCA_CASES[k].corr === corr);
      });
      if (!targetCase) {
        if (!isEvidenceLiveMode()) {
          targetCase = (corr === "corr-8a81d" && RCA_CASES["rca-439"]) ? "rca-439" : (RCA_CASES["rca-441"] ? "rca-441" : keys[0]);
        } else {
          targetCase = keys[0];
        }
      }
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
      setAuditDrawerOpen(false);
      openRcaForCorr(rec ? rec.corr : "");
    });

    /* 2. TRACE */
    var SAMPLE_TRACES = {
      "corr-8a91f": {
        title: "corr-8a91f · 분산 실행 워터폴 플레임그래프 (총 4.8초 · 6단계)", duration: "4.8초", complete: "완전 (결손 0건)",
        badge: "전체 기록 · 누락 링크 0건", target: "prod-aks-02", targetIcon: "/azure-icons/kubernetes-services.svg",
        ticks: ["0ms", "1.2s", "2.4s", "3.6s", "4.8s"], defaultSpan: 3,
        lifecycle: [
          { step: "1. 제안", state: "완료", current: false }, { step: "2. 정책 평가", state: "통과", current: false },
          { step: "3. 담당자 승인", state: "담당자 승인 대기 (#8841)", current: true }, { step: "4. 실행", state: "예정", current: false },
          { step: "5. 독립 관측", state: "예정", current: false }, { step: "6. 종결", state: "예정", current: false }
        ],
        spans: [
          { seq: 86640, name: "1. 관측 수집", actor: "Heimdall", icon: "/agent-icons/heimdall.svg", left: 0, width: 12, color: "var(--sig-live)", offset: "+0ms", dur: "340ms", tier: "T0 · Enforce", status: "완료", lineageKey: "input", body: "Azure Monitor에서 prod-aks-02 CPU P95 94.2%와 pg-orders-kr 활성 커넥션 98/100을 12초 신선도로 수집했습니다.", auditSeq: 86640 },
          { seq: 86640, name: "2. 규칙 평가", actor: "Forseti", icon: "/agent-icons/forseti.svg", left: 11, width: 17, color: "var(--sig-live)", offset: "+340ms", dur: "640ms", tier: "T0/T1 · Enforce", status: "매칭 통과", lineageKey: "rule", body: "결정론적 규칙 rule.aks.cpu_saturation.v3(5분간 CPU P95 > 90%)가 LLM 호출 없이 매칭되었습니다.", auditSeq: 86640 },
          { seq: 86640, name: "3. 온톨로지 해석", actor: "Muninn", icon: "/agent-icons/muninn.svg", left: 27, width: 21, color: "var(--sig-auto)", offset: "+980ms", dur: "920ms", tier: "T1 · Enforce", status: "관계 해석", lineageKey: "ontology", body: "AKSCluster(prod-aks-02) -> DEPENDS_ON -> Postgres(pg-orders-kr) 및 SERVES -> checkout-api 2-Hop 의존성을 확인했습니다.", auditSeq: 86640 },
          { seq: 86641, name: "4. 위험 판정", actor: "Var", icon: "/agent-icons/var.svg", left: 47, width: 25, color: "var(--sig-sre)", offset: "+1.9s", dur: "1.2s", tier: "T1 · A3 승인 필요", status: "승인 분기", lineageKey: "decision", body: "노드풀 3->5 증설은 영향 반경 > 3 노드(고위험 A3)에 해당해 담당자 승인 필수 판정을 내리고 감사 #86641을 봉인했습니다.", auditSeq: 86641 },
          { seq: 86641, name: "5. 승인 대기", actor: "Var", icon: "/agent-icons/var.svg", left: 70, width: 19, color: "var(--sig-human)", offset: "+3.1s", dur: "대기 중", tier: "담당자 승인 #8841 · Enforce", status: "대기", lineageKey: "audit", body: "담당자 승인 요청 #8841이 등록되었습니다. 미응답 시 자동 거부 정책이 적용되며 만료 12분 전입니다.", auditSeq: 86641 },
          { seq: 86641, name: "6. 독립 효과 검증", actor: "Vidar", icon: "/agent-icons/vidar.svg", left: 89, width: 11, color: "var(--cs-hairline)", offset: "예정", dur: "-", tier: "예정 · 미실행", status: "미실행", lineageKey: "audit", body: "담당자 승인과 Thor 실행 완료 후 Vidar가 독립 메트릭으로 정상 회복 여부를 확인합니다.", auditSeq: 86641 }
        ],
        lineage: [
          { key: "input", stage: "(입력)", title: "Azure Monitor Metric · prod-aks-02 CPU 94.2%", meta: "12초 전 수집 · heimdall-poller" },
          { key: "rule", stage: "(규칙)", title: "rule.aks.cpu_saturation.v3 [결정론적 매칭]", meta: "cpu_p95 > 90% for 5m · T0/T1" },
          { key: "ontology", stage: "(온톨로지)", title: "AKSCluster(prod-aks-02) -> Postgres(pg-orders-kr)", meta: "Muninn 스냅샷 v14 · 관계 6,842 검증" },
          { key: "decision", stage: "(판정)", title: "Var RiskGate -> 고위험(A3) 담당자 승인 필수", meta: "7대 안전장치: 롤백·잠금·사전검증 충족" },
          { key: "audit", stage: "(감사)", title: "Saga 원장 #86641 · 승인 #8841 봉인", meta: "sha256:9f4a...c10e · 결손 0건" }
        ]
      },
      "corr-8a90c": {
        title: "corr-8a90c · Key Vault 보안 예외 만료 추적 (총 2.4초 · 6단계)", duration: "2.4초", complete: "완전 (결손 0건)",
        badge: "보안 정책 차단 · 승인 대기", target: "kv-prod-kr", targetIcon: "/azure-icons/key-vault.svg",
        ticks: ["0ms", "600ms", "1.2s", "1.8s", "2.4s"], defaultSpan: 1,
        lifecycle: [
          { step: "1. 제안", state: "완료", current: false }, { step: "2. 정책 평가", state: "차단(승인)", current: false },
          { step: "3. 담당자 승인", state: "담당자 승인 대기 (#8839)", current: true }, { step: "4. 실행", state: "예정", current: false },
          { step: "5. 독립 관측", state: "예정", current: false }, { step: "6. 종결", state: "예정", current: false }
        ],
        spans: [
          { seq: 86639, name: "1. 정책 스캔", actor: "Heimdall", icon: "/agent-icons/heimdall.svg", left: 0, width: 18, color: "var(--sig-live)", offset: "+0ms", dur: "410ms", tier: "T0 · Enforce", status: "완료", lineageKey: "input", body: "kv-prod-kr 네트워크 규칙에서 TTL 만료 예외 CIDR 1건을 탐지했습니다.", auditSeq: 86639 },
          { seq: 86639, name: "2. 보안 정책 평가", actor: "Forseti", icon: "/agent-icons/forseti.svg", left: 17, width: 26, color: "var(--sig-sec)", offset: "+410ms", dur: "620ms", tier: "T0 · Rego", status: "차단", lineageKey: "rule", body: "rego.kv.no_expired_exception 정책에 따라 만료 예외 회수 초안을 생성하고 자동 실행을 차단했습니다.", auditSeq: 86639 },
          { seq: 86639, name: "3. 영향 범위 조회", actor: "Mimir", icon: "/agent-icons/mimir.svg", left: 42, width: 22, color: "var(--sig-auto)", offset: "+1.0s", dur: "520ms", tier: "T1 · 온톨로지", status: "영향 2서비스", lineageKey: "ontology", body: "Key Vault 비밀 참조 서비스 2건(checkout-api, billing-worker)이 사설 엔드포인트로 통신 중임을 확인했습니다.", auditSeq: 86639 },
          { seq: 86639, name: "4. 위험 등급 산정", actor: "Var", icon: "/agent-icons/var.svg", left: 63, width: 17, color: "var(--sig-human)", offset: "+1.5s", dur: "420ms", tier: "A3 · 보안 변경", status: "승인 필수", lineageKey: "decision", body: "보안 경계 변경은 반드시 보안 담당자 승인이 필요합니다.", auditSeq: 86639 },
          { seq: 86639, name: "5. 승인 요청 전송", actor: "Var", icon: "/agent-icons/var.svg", left: 79, width: 13, color: "var(--sig-human)", offset: "+2.0s", dur: "400ms", tier: "담당자 승인 #8839", status: "대기", lineageKey: "audit", body: "담당자 승인 요청 #8839를 생성하고 감사 #86639에 해시 봉인했습니다.", auditSeq: 86639 },
          { seq: 86639, name: "6. 사후 검증", actor: "Vidar", icon: "/agent-icons/vidar.svg", left: 92, width: 8, color: "var(--cs-hairline)", offset: "예정", dur: "-", tier: "예정", status: "미실행", lineageKey: "audit", body: "승인 후 CIDR 제거 적용 및 서비스 정상 인증 여부를 검증할 예정입니다.", auditSeq: 86639 }
        ],
        lineage: [
          { key: "input", stage: "(입력)", title: "Key Vault 네트워크 ACL 스냅샷 · kv-prod-kr", meta: "8초 전 수집 · heimdall-security" },
          { key: "rule", stage: "(규칙)", title: "rego.kv.no_expired_exception [보안 정책]", meta: "만료된 IP 예외 자동 차단 · T0" },
          { key: "ontology", stage: "(온톨로지)", title: "KeyVault(kv-prod-kr) <- READS_SECRET <- checkout-api", meta: "사설 엔드포인트 우회 영향 없음 확인" },
          { key: "decision", stage: "(판정)", title: "Var -> 보안 변경 담당자 승인 필수 (#8839)", meta: "승인자·실행자 분리 원칙 적용" },
          { key: "audit", stage: "(감사)", title: "Saga 원장 #86639 봉인 완료", meta: "sha256:3e88...04fd · 결손 0건" }
        ]
      },
      "corr-8a88b": {
        title: "corr-8a88b · Redis 메모리 자동 회수 완료 추적 (총 3.2초 · 6단계)", duration: "3.2초", complete: "종결 완료 (검증됨)",
        badge: "6단계 전체 완료 · 효과 검증됨", target: "kr-central-redis", targetIcon: "/azure-icons/cache-redis.svg",
        ticks: ["0ms", "800ms", "1.6s", "2.4s", "3.2s"], defaultSpan: 5,
        lifecycle: [
          { step: "1. 제안", state: "완료", current: false }, { step: "2. 정책 평가", state: "자동(A1)", current: false },
          { step: "3. 승인 확인", state: "상시위임", current: false }, { step: "4. 실행", state: "완료(Thor)", current: false },
          { step: "5. 독립 관측", state: "정상(61%)", current: false }, { step: "6. 종결", state: "봉인 완료", current: true }
        ],
        spans: [
          { seq: 86637, name: "1. 메모리 경보 감지", actor: "Heimdall", icon: "/agent-icons/heimdall.svg", left: 0, width: 14, color: "var(--sig-live)", offset: "+0ms", dur: "420ms", tier: "T0 · Enforce", status: "완료", lineageKey: "input", body: "kr-central-redis 메모리 사용률 89.4%(임계 85%) 초과를 감지했습니다.", auditSeq: 86637 },
          { seq: 86637, name: "2. 저위험 규칙 매칭", actor: "Forseti", icon: "/agent-icons/forseti.svg", left: 13, width: 16, color: "var(--sig-live)", offset: "+420ms", dur: "510ms", tier: "T0 · A1", status: "자동 허용", lineageKey: "rule", body: "만료 TTL 키 정리(A1 저위험) 상시 위임 정책과 정확히 일치합니다.", auditSeq: 86637 },
          { seq: 86637, name: "3. 의존성 영향 확인", actor: "Muninn", icon: "/agent-icons/muninn.svg", left: 28, width: 15, color: "var(--sig-auto)", offset: "+930ms", dur: "480ms", tier: "T1 · 온톨로지", status: "세션 안전", lineageKey: "ontology", body: "세션 저장소 키 prefix를 제외하고 만료 캐시만 대상임을 확인했습니다.", auditSeq: 86637 },
          { seq: 86637, name: "4. 안전 실행 수행", actor: "Thor", icon: "/agent-icons/thor.svg", left: 43, width: 24, color: "var(--sig-sre)", offset: "+1.4s", dur: "780ms", tier: "Enforce · 잠금", status: "실행 완료", lineageKey: "decision", body: "대상 잠금 및 멱등키 idem-redis-evict-7721로 만료 캐시 정리를 완료했습니다.", auditSeq: 86637 },
          { seq: 86638, name: "5. 독립 효과 검증", actor: "Vidar", icon: "/agent-icons/vidar.svg", left: 67, width: 21, color: "var(--sig-live)", offset: "+2.2s", dur: "690ms", tier: "독립 관측", status: "회복 확인", lineageKey: "audit", body: "실행 후 독립 지표에서 메모리 89.4% -> 61.2%, 오류율 0%를 확인했습니다.", auditSeq: 86638 },
          { seq: 86638, name: "6. 원장 해시 종결", actor: "Saga", icon: "/agent-icons/saga.svg", left: 88, width: 12, color: "var(--sig-live)", offset: "+2.9s", dur: "310ms", tier: "Append-only", status: "종결", lineageKey: "audit", body: "감사 레코드 #86638을 sha256:1a9d...8821로 봉인했습니다.", auditSeq: 86638 }
        ],
        lineage: [
          { key: "input", stage: "(입력)", title: "Redis Metric · used_memory_pct 89.4%", meta: "5초 전 수집 · heimdall-poller" },
          { key: "rule", stage: "(규칙)", title: "rule.redis.expired_key_reclaim [저위험 A1]", meta: "상시 위임 범위 충족 · T0" },
          { key: "ontology", stage: "(온톨로지)", title: "RedisCache(kr-central-redis) <- CACHES <- catalog-api", meta: "세션 키 제외 경계 검증" },
          { key: "decision", stage: "(실행)", title: "Thor 안전 실행 (잠금 + 멱등키 적용)", meta: "감사 #86637 사전 의도 봉인" },
          { key: "audit", stage: "(검증 · 감사)", title: "Vidar 독립 검증(61.2%) -> Saga #86638 종결", meta: "sha256:1a9d...8821 · 결손 0건" }
        ]
      },
      "corr-8a81d": {
        title: "corr-8a81d · Postgres Shadow 평가 추적 (총 1.1초 · 관측 전용)", duration: "1.1초", complete: "관측 완료 (무변경)",
        badge: "Shadow 모드 · 실행 경로 없음", target: "pg-orders-kr", targetIcon: "/azure-icons/postgresql.svg",
        ticks: ["0ms", "275ms", "550ms", "825ms", "1.1s"], defaultSpan: 0,
        lifecycle: [
          { step: "1. 관측", state: "완료", current: false }, { step: "2. Shadow 평가", state: "완료", current: true },
          { step: "3. 승인", state: "해당 없음", current: false }, { step: "4. 실행", state: "미수행", current: false },
          { step: "5. 관측", state: "미수행", current: false }, { step: "6. 종결", state: "기록 완료", current: false }
        ],
        spans: [
          { seq: 86636, name: "1. DB 메트릭 수집", actor: "Heimdall", icon: "/agent-icons/heimdall.svg", left: 0, width: 32, color: "var(--sig-live)", offset: "+0ms", dur: "350ms", tier: "T0 · Shadow", status: "완료", lineageKey: "input", body: "pg-orders-kr 커넥션 풀 추이(평균 58%, 피크 74%)를 수집했습니다.", auditSeq: 86636 },
          { seq: 86636, name: "2. 예측 추세 계산", actor: "Freyr", icon: "/agent-icons/freyr.svg", left: 31, width: 34, color: "var(--sig-auto)", offset: "+350ms", dur: "390ms", tier: "T1 · 예측", status: "평가 완료", lineageKey: "rule", body: "14일 계절성 기반 피크 시나리오에서 +20 풀 증설 후보를 산출했습니다.", auditSeq: 86636 },
          { seq: 86636, name: "3. Shadow 경계 기록", actor: "Odin", icon: "/agent-icons/odin.svg", left: 65, width: 35, color: "var(--sig-live)", offset: "+740ms", dur: "360ms", tier: "Shadow · 무변경", status: "종결", lineageKey: "audit", body: "신규 자동화 규칙은 승격 전 Shadow 모드로만 기록되며 인프라를 변경하지 않습니다.", auditSeq: 86636 }
        ],
        lineage: [
          { key: "input", stage: "(입력)", title: "Postgres Metric · pg-orders-kr 커넥션 추이", meta: "15초 전 수집 · heimdall-db" },
          { key: "rule", stage: "(예측 · 규칙)", title: "Freyr EWMA 추세 + shadow_pool_tune 후보", meta: "Shadow 전용 · 실제 변경 0건" },
          { key: "audit", stage: "(감사)", title: "Saga 원장 #86636 Shadow 기록 봉인", meta: "sha256:6b12...55bc" }
        ]
      }
    };

    var TRACES = {};
    var traceState = { id: "", spanIdx: 0, slowOnly: false };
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
      document.getElementById("evTraceStatDuration").textContent = isEvidenceLiveMode() && livePanelStatus.trace === "not-measured" ? "미측정" : "-";
      document.getElementById("evTraceStatComplete").textContent = isEvidenceLiveMode() && livePanelStatus.trace === "not-measured" ? "미측정" : "-";
      setBadge(document.getElementById("evTraceModeBadge"), "neutral", badgeText || "수집된 데이터 없음");
      document.getElementById("evTraceTitle").textContent = titleText || "수집된 실행 추적 기록 없음";
      document.getElementById("evTraceSub").textContent = subText || "표시할 실행 단계가 없습니다.";
      document.getElementById("evTraceTarget").textContent = "-";
      document.getElementById("evTraceResIcon").src = "/azure-icons/monitor.svg";
      document.getElementById("evTraceTicks").replaceChildren(mk("span", { text: "-" }));
      var acts = Array.isArray(emptyActions) ? emptyActions : [];
      if (acts.length === 0 && isEvidenceLiveMode() && livePanelStatus.trace === "not-measured") {
        acts = [
          { label: "다시 시도", accent: true, onClick: function () { hydrateEvidencePanel("trace", traceState.id || undefined); } },
          { label: "Sample 체험 보기", onClick: switchToSamplePreview }
        ];
      } else if (acts.length === 0 && isEvidenceLiveMode() && livePanelStatus.trace !== "loading") {
        acts = [
          { label: "최근 목록으로 복귀", accent: true, onClick: function () { var rb = document.getElementById("evTraceLookupReset"); if (rb && !rb.hidden) rb.click(); else hydrateEvidencePanel("trace"); } },
          { label: "Sample 체험 보기", onClick: switchToSamplePreview }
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
        mk("div", { className: "ev-empty-box" }, [mk("span", { text: "판단 근거 흐름 정보가 없습니다." })])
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
      if (isEvidenceLiveMode() && livePanelStatus.trace === "loading") {
        setPanelBusy("trace", true);
        renderTraceEmpty("실행 추적 불러오는 중...", "워크플로와 운영 이력에서 단계별 실행 흐름을 조회하고 있습니다.", "실측 조회 중");
        return;
      }
      setPanelBusy("trace", false);
      if (isEvidenceLiveMode() && livePanelStatus.trace === "not-measured") {
        var rTxt = livePanelReason.trace || "실시간 원천에 연결되지 않았습니다.";
        renderTraceEmpty("실행 추적 미측정", "현재 실시간 실행 추적 원천에 연결할 수 없어 값을 표시하지 않습니다 (" + rTxt + ").", "미측정");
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
      var traceSig = traceState.id + "|" + traceState.spanIdx + "|" + tr.spans.length + "|" + tr.duration + "|" + (activeSpan ? activeSpan.seq : "");
      if (traceSig === lastTraceRenderSig && document.getElementById("evTraceRows").childElementCount > 0) {
        return;
      }
      lastTraceRenderSig = traceSig;

      document.getElementById("evTraceStatDuration").textContent = tr.duration;
      document.getElementById("evTraceStatComplete").textContent = tr.complete;
      setBadge(document.getElementById("evTraceModeBadge"), tr.badgeTone || "live", tr.badge);
      document.getElementById("evTraceTitle").textContent = hzClean(tr.title);
      var activeStatusLead = activeSpan ? (activeSpan.status || "기록됨") : "확인 중";
      document.getElementById("evTraceSub").textContent = "총 " + tr.spans.length + "단계 · 소요 " + tr.duration + " · 현재 단계 상태: " + activeStatusLead + ": 단계를 누르면 근거가 연동됩니다.";
      document.getElementById("evTraceTarget").textContent = hzClean(hzResourceType(tr.target));
      document.getElementById("evTraceResIcon").src = safeAssetSrc(tr.targetIcon || "/azure-icons/monitor.svg");
      var traceCorrHost = document.getElementById("evTraceCorrChipHost");
      if (traceCorrHost) {
        traceCorrHost.replaceChildren();
        if (traceState.id) {
          traceCorrHost.appendChild(makeCopyChip("추적 ID", traceState.id, "사건 추적 ID를 클립보드에 복사했습니다."));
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
      var visibleSpans = (tr.spans || []).map(function (sp, origIdx) {
        return { sp: sp, origIdx: origIdx };
      }).filter(function (entry) {
        if (!traceState.slowOnly) return true;
        return typeof entry.sp.durationMs === "number" && entry.sp.durationMs > 500;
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
      if (traceState.slowOnly && visibleSpans.length === 0) {
        rowsHost.replaceChildren(
          makeEmptyStateCard({
            title: "500ms를 초과한 느린 단계가 없습니다",
            badge: "느린 단계 0건",
            badgeTone: "live",
            desc: "현재 추적의 모든 단계가 500ms 이하이거나 개별 지연 시간이 미측정 상태입니다.",
            actions: [{
              label: "전체 단계 보기",
              accent: true,
              onClick: function () {
                traceState.slowOnly = false;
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
          var bnLbl = safeFormatDurationMs(maxSpanMs);
          titleChildren.push(mk("span", { className: "ev-bottleneck-badge", text: "최대 지연 · " + bnLbl }));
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
          "data-ut-meta": sp.tier + (sp.stepLabel ? (" · " + sp.stepLabel) : (sp.dur ? (" · " + sp.dur) : "")) + " · 클릭하여 판단 근거 흐름 연동",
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
        var isWait = lc.current || st.indexOf("대기") !== -1 || st.indexOf("요청") !== -1;
        var isDone = !isAlert && !isWait && (st === "완료" || st === "통과" || st === "기록 완료" || st === "기록됨" || st === "평가 완료" || st === "연결됨" || st === "봉인 완료" || st === "실행 기록됨" || st === "검증 완료" || st === "승인 완료" || st === "승인 기록");
        var tone = isAlert ? "sec" : (isWait ? "human" : (isDone ? "live" : "neutral"));
        var dotColor = isAlert ? "var(--sig-sec)" : (isWait ? "var(--sig-human)" : (isDone ? "var(--sig-live)" : "var(--cs-hairline)"));
        var stepSym = isAlert ? "!" : (isWait ? "▲" : (isDone ? "✓" : "○"));
        lcFrag.appendChild(mk("div", {
          className: "cs-step" + (lc.current ? " is-current" : isDone ? " is-done" : ""),
          "aria-current": lc.current ? "step" : null,
          "data-ut-title": lc.step,
          "data-ut-val": lc.state,
          "data-ut-body": (tr.target || traceState.id) + " 사건의 6단계 안전 수명주기 중 " + lc.step + " 상태입니다.",
          "data-ut-tone": tone
        }, [
          mk("span", { className: "cs-dot", style: { background: dotColor } }),
          mk("strong", { text: stepSym + " " + lc.step }),
          mk("span", { className: "cell-muted", text: lc.state })
        ]));
        if (idx < (tr.lifecycle || []).length - 1) {
          lcFrag.appendChild(mk("span", { className: "cs-step-sep", "aria-hidden": "true", text: "›" }));
        }
      });
      lcHost.replaceChildren(lcFrag);

      var lineageHost = document.getElementById("evTraceLineage");
      var lineageFrag = document.createDocumentFragment();
      (tr.lineage || []).forEach(function (ln, i) {
        var on = activeSpan && ln.key === activeSpan.lineageKey;
        var headChildren = [mk("strong", { text: ln.stage + " " + ln.title })];
        if (on) headChildren.push(makeBadgeEl("live", "연동됨"));
        lineageFrag.appendChild(mk("button", {
          type: "button",
          className: "ev-lineage-btn" + (on ? " is-active" : ""),
          "data-lineage-key": ln.key,
          "aria-pressed": String(!!on),
          "data-ut-title": ln.stage + " " + ln.title,
          "data-ut-val": on ? "현재 연동됨" : "계통 단계",
          "data-ut-body": ln.meta,
          "data-ut-meta": "클릭하면 상단 실행 단계와 양방향 강조됩니다",
          "data-ut-tone": on ? "live" : "auto",
          onClick: function () {
            var matchIdx = tr.spans.findIndex(function (s) { return s.lineageKey === ln.key; });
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
        if (i < tr.lineage.length - 1) {
          lineageFrag.appendChild(mk("div", { className: "lineage-arrow", "aria-hidden": "true", text: "↓" }));
        }
      });
      lineageHost.replaceChildren(lineageFrag);

      if (activeSpan) {
        document.getElementById("evTraceSelTitle").textContent = activeSpan.name;
        document.getElementById("evTraceSelActor").textContent = activeSpan.actor;
        var selDurFmt = typeof activeSpan.durationMs === "number" ? safeFormatDurationMs(activeSpan.durationMs) : (activeSpan.latencyLabel || "");
        document.getElementById("evTraceSelMeta").textContent = activeSpan.offset + (selDurFmt ? (" (" + selDurFmt + ")") : "") + " · " + activeSpan.status + (activeSpan.stepLabel ? (" (" + activeSpan.stepLabel + ")") : "");
        document.getElementById("evTraceSelTier").textContent = activeSpan.tier;
        document.getElementById("evTraceSelBody").textContent = activeSpan.body;
        var techRowsHost = document.getElementById("evTraceSelTechRows");
        if (techRowsHost) {
          var traceTechRows = [
            makeTechRow("사건 추적 번호", traceState.id || "-"),
            makeTechRow("원본 이벤트 키", activeSpan.rawKind || activeSpan.name || "-"),
            makeTechRow("원본 기록 출처", activeSpan.rawSource || "-")
          ];
          if (activeSpan.rawStepId) traceTechRows.push(makeTechRow("원본 단계 ID", activeSpan.rawStepId));
          var spanStartStr = (activeSpan.startedAt || activeSpan.recordedAt) ? safeFormatTimezone(activeSpan.startedAt || activeSpan.recordedAt, "full") : "-";
          var spanEndStr = activeSpan.endedAt ? safeFormatTimezone(activeSpan.endedAt, "full") : spanStartStr;
          traceTechRows.push(
            makeTechRow("연결 운영 이력 번호", activeSpan.auditSeq ? ("#" + activeSpan.auditSeq) : "-"),
            makeTechRow("시작 · 종료 시각", spanStartStr === spanEndStr ? spanStartStr : (spanStartStr + " → " + spanEndStr)),
            makeTechRow("기록 시각 (UTC 원본)", activeSpan.recordedAt || "-")
          );
          var spanPayloadObj = {
            correlation_id: traceState.id || null,
            seq: activeSpan.seq || null,
            step_id: activeSpan.rawStepId || null,
            kind: activeSpan.rawKind || activeSpan.name || null,
            source_table: activeSpan.rawSource || null,
            actor: activeSpan.actor || null,
            tier: activeSpan.tier || null,
            status: activeSpan.status || null,
            offset: activeSpan.offset || null,
            audit_seq: activeSpan.auditSeq || null,
            recorded_at: activeSpan.recordedAt || null,
            summary: activeSpan.body || null
          };
          traceTechRows.push(
            mk("div", { className: "ev-code-host", style: { marginTop: "6px" } }, [
              createHighlightedCodeBlock(JSON.stringify(spanPayloadObj, null, 2), "json", {
                title: "선택 Span Payload (JSON)",
                maxHeight: "200px"
              })
            ])
          );
          techRowsHost.replaceChildren.apply(techRowsHost, traceTechRows);
        }
      }

      var linksHost = document.getElementById("evTraceLinks");
      var auditLinkBtn = mk("a", {
        className: "insp-action-item",
        id: "evTraceToAudit",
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
        mk("span", { text: "운영 이력에서 상세 확인" }),
        mk("span", { text: "→" })
      ]);
      var rcaLinkBtn = mk("a", {
        className: "insp-action-item",
        id: "evTraceToRca",
        href: buildPanelItemUrl("rca", traceState.id ? ("rca:" + traceState.id) : ""),
        onClick: function (ev) {
          ev.preventDefault();
          openRcaForCorr(traceState.id);
        }
      }, [
        mk("span", { text: "이 사건의 원인 분석 보기" }),
        mk("span", { text: "→" })
      ]);
      var traceTargetLink = resolveTargetCrossLink(tr.target, "");
      linksHost.replaceChildren(
        auditLinkBtn,
        rcaLinkBtn,
        mk("a", { className: "insp-action-item", href: traceTargetLink.href }, [
          mk("span", { text: traceTargetLink.isRule ? "운영 규칙 카탈로그 보기" : "영향 리소스 관계도 보기" }),
          mk("span", { text: "→" })
        ]),
        mk("button", { type: "button", className: "insp-action-item", "data-open-chat-context": "" }, [
          mk("span", { text: "AI에게 이 단계 근거 물어보기" }),
          mk("span", { text: "→" })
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
            nameCellChildren.push(mk("span", { className: "ev-bottleneck-badge", text: "병목" }));
          }
          return mk("tr", null, [
            mk("td", { className: "cell-mono", text: String(idx + 1) }),
            mk("td", null, nameCellChildren),
            mk("td", { text: sp.actor }),
            mk("td", { className: "cell-mono", text: sp.latencyLabel ? (sp.offset + " (" + sp.latencyLabel + ")") : sp.offset }),
            mk("td", { text: sp.status })
          ]);
        })
      );
      if (evColPickerInstances.evTraceTableEl && typeof evColPickerInstances.evTraceTableEl.apply === "function") {
        evColPickerInstances.evTraceTableEl.apply();
      }
    }

    var traceSlowOnlyBtn = document.getElementById("evTraceSlowOnly");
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
          showToast("체크리스트에 추가할 실행 추적 스팬이 없습니다.");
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
        var durTxt = typeof pickSpan.durationMs === "number" ? safeFormatDurationMs(pickSpan.durationMs) : (pickSpan.latencyLabel || pickSpan.offset || "미측정");
        safeAddChecklistItem(
          "병목 스팬 조사 · " + (pickSpan.name || "단계") + " (" + durTxt + ")",
          "상관 ID: " + (traceState.id || "-") + " · 담당 주체: " + (pickSpan.actor || "-") + " · 상태: " + (pickSpan.status || "-"),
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
          showToast("내보낼 실행 추적 스팬이 없습니다.");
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
          "trace-spans-" + safeCid + ".csv",
          "실행 추적 스팬 " + rows.length + "건을 CSV로 내보냈습니다.",
          document.getElementById("evTraceShareMenuBtn")
        );
      });
    }
    var traceExportJsonlBtn = document.getElementById("evTraceExportJsonl");
    if (traceExportJsonlBtn) {
      traceExportJsonlBtn.addEventListener("click", function () {
        var tr = TRACES[traceState.id];
        if (!tr || !Array.isArray(tr.spans) || tr.spans.length === 0) {
          showToast("내보낼 실행 추적 스팬이 없습니다.");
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
            duration_label: typeof sp.durationMs === "number" ? safeFormatDurationMs(sp.durationMs) : (sp.latencyLabel || ""),
            status: sp.status || "",
            tier: sp.tier || "",
            audit_seq: sp.auditSeq || null,
            recorded_at: sp.recordedAt || null
          };
        });
        safeExportJsonl(
          records,
          "trace-spans-" + safeCid + ".jsonl",
          "실행 추적 스팬 " + records.length + "건을 JSONL로 내보냈습니다.",
          document.getElementById("evTraceShareMenuBtn")
        );
      });
    }

    document.getElementById("evTraceSelector").addEventListener("change", function (e) {
      traceState.id = e.target.value;
      if (!traceState.id) return;
      setUrlSelectedItem("trace:" + traceState.id);
      syncEvidenceUrlParams({ span: null, corr: traceState.id });
      if (isEvidenceLiveMode()) {
        hydrateEvidencePanel("trace", traceState.id);
        showToast("실행 추적 데이터를 갱신했습니다.");
      } else if (TRACES[traceState.id]) {
        traceState.spanIdx = TRACES[traceState.id].defaultSpan || 0;
        renderTrace();
        showToast("선택한 사건의 실행 추적 워터폴과 데이터 계통을 갱신했습니다.");
      }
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
        setTraceLookupError("조회할 사건 추적 ID를 입력해 주세요. (예: corr-8a91f)");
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
      if (isEvidenceLiveMode()) {
        hydrateEvidencePanel("trace", q);
        showToast("실행 추적 기록을 조회했습니다.");
      } else if (TRACES[q]) {
        document.getElementById("evTraceSelector").value = q;
        traceState.id = q;
        traceState.spanIdx = TRACES[q].defaultSpan || 0;
        renderTrace();
        showToast("선택한 실행 추적 워터폴을 열었습니다.");
      } else {
        setTraceLookupError("Sample 모드에서 해당 사건 추적 번호를 찾을 수 없습니다.");
      }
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
        if (isEvidenceLiveMode()) {
          traceState.id = "";
          hydrateEvidencePanel("trace");
        } else {
          var firstKey = Object.keys(TRACES)[0] || "corr-8a91f";
          traceState.id = firstKey;
          var sel = document.getElementById("evTraceSelector");
          if (sel) sel.value = firstKey;
          traceState.spanIdx = (TRACES[firstKey] && TRACES[firstKey].defaultSpan) || 0;
          renderTrace();
        }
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

    /* 3. RCA */
    var SAMPLE_RCA_CASES = {
      "rca-441": {
        title: "RCA-2026-441 · 배포 Rev#4810 이후 pg-orders-kr 커넥션 풀 해제 누락",
        sub: "시간 선행성 · 온톨로지 의존성 · 지표 근거를 모두 충족한 경로만 실선 원인으로 표시합니다. 각 노드를 클릭해 상세 근거를 확인하세요.",
        badgeTone: "live", badgeLabel: "신뢰도 0.91 · 근거 확정",
        nodes: [
          { id: "root", x: 12, role: "근본 원인", roleColor: "var(--sig-sec-text)", stroke: "var(--sig-sec)", icon: "/azure-icons/kubernetes-services.svg", title: "orders-service Rev#4810", sub: "커넥션 해제 누락 · +14.2초", detail: "배포 Rev#4810 직후 비동기 예외 경로에서 DB 커넥션 close()가 누락되었습니다. 배포 시각(19:31:25)이 풀 포화(19:31:39)보다 14.2초 선행합니다. (감사 #86605)" },
          { id: "prop", x: 282, role: "전파 단계", roleColor: "var(--sig-sre-text)", stroke: "var(--sig-sre)", icon: "/azure-icons/postgresql.svg", title: "pg-orders-kr 풀 98%", sub: "활성 연결 98/100 · +8.6초", detail: "Postgres 인스턴스(pg-orders-kr)의 활성 연결이 100개 상한 중 98개에 도달해 신규 쿼리 대기열이 급증했습니다. (온톨로지 ORDERS -> PG_ORDERS 연결 확인)" },
          { id: "fail", x: 552, role: "관측 장애", roleColor: "var(--sig-human-text)", stroke: "var(--sig-human)", icon: "/azure-icons/application-gateway.svg", title: "checkout-api 503 급증", sub: "시간 초과 412건 · SLO 경보", detail: "게이트웨이 기준 checkout-api 503 응답이 412건 발생해 SLO 오류 예산 소진 경보가 발동했습니다. (사건 추적 corr-8a91f)" }
        ],
        edges: [
          { x1: 208, x2: 282, label: "+14.2초" },
          { x1: 478, x2: 552, label: "+8.6초" }
        ],
        excluded: [
          { id: "ex-1", title: "cdn-cache-warmup (동시 발생 · 경로 무관)", reason: "온톨로지 의존 경로 0건 · 독립 CDN 엣지 작업으로 원인에서 배제했습니다." },
          { id: "ex-2", title: "nightly-backup-job (시간대 겹침 · IO 정상)", reason: "스토리지 IOPS 및 지연 지표가 정상 범위(1.4ms)로 유지되어 원인에서 배제했습니다." }
        ],
        citations: [
          { label: "1. 배포 Rev#4810 운영 이력 #86605", sourceTag: "감사 #86605", summary: "비동기 예외 경로 커넥션 close() 누락 배포 기록", tab: "audit", auditSeq: 86605 },
          { label: "2. pg_active_conn 98/100 실행 추적 스팬", sourceTag: "실행 추적", summary: "배포 14.2초 후 활성 연결 98/100 포화 관측", tab: "trace" },
          { label: "3. ORDERS -> PG_ORDERS 온톨로지 관계", sourceTag: "온톨로지", summary: "2-Hop 의존성 경로 확인", href: "/governance/ontology" },
          { label: "4. checkout-api 503 관측 스냅샷 #86640", sourceTag: "감사 #86640", summary: "게이트웨이 503 응답 412건 · SLO 경보 발동", tab: "audit", auditSeq: 86640 }
        ],
        caseKind: "incident",
        statusRaw: "grounded",
        severityRaw: "high",
        openedAt: "2026-11-25T19:31:25Z",
        causalGates: [
          { key: "temporal", label: "시간 선행성 (Δt)", status: "met", detail: "Rev#4810 배포가 풀 포화보다 14.2초 선행" },
          { key: "topology", label: "온톨로지 의존 경로", status: "met", detail: "orders-service → pg-orders-kr → checkout-api 2-Hop 확인" },
          { key: "evidence", label: "독립 관측 근거", status: "met", detail: "감사 2건 · 실행 추적 스팬 · Azure Monitor 지표 일치" },
          { key: "exclusion", label: "비인과 이벤트 배제", status: "met", detail: "동시 발생 무관 작업 2건 원인에서 분리" }
        ],
        timelineEvents: [
          { offset: "T-14.2s", kind: "change", title: "orders-service Rev#4810 배포 완료", source: "감사 #86605", timestamp: "2026-11-25T19:31:25Z", isCausal: true },
          { offset: "T0 (감지)", kind: "transition", title: "pg-orders-kr 활성 커넥션 98/100 포화", source: "Heimdall · Azure Monitor", timestamp: "2026-11-25T19:31:39Z", isCausal: true },
          { offset: "T+8.6s", kind: "incident", title: "checkout-api 503 응답 412건 급증 · SLO 경보", source: "실행 추적 corr-8a91f", timestamp: "2026-11-25T19:31:48Z", isCausal: true }
        ],
        competingHypotheses: [
          { verdict: "adopted", verdictLabel: "근거 확인", title: "배포 Rev#4810 커넥션 해제 누락", supporting: "배포 14.2초 후 커넥션 98/100 급증 · 온톨로지 의존 경로 일치", missingOrRefuting: "독립 관측 및 운영 이력 대조 완료" },
          { verdict: "abstained", verdictLabel: "근거 부족 보류", title: "AKS-DB 네트워크 패킷 손실", supporting: "지연 급증 시점과 중첩 가능성", missingOrRefuting: "네트워크 패킷 손실 원천 지표 미연결 (0 대체 금지)" },
          { verdict: "refuted", verdictLabel: "반증 기각 (비인과)", title: "cdn-cache-warmup · nightly-backup-job", supporting: "동일 시간대 실행 로그 존재", missingOrRefuting: "의존 경로 0건 및 스토리지 IOPS 정상(1.4ms)으로 기각" }
        ],
        blastRadius: {
          targetLabel: "pg-orders-kr · checkout-api",
          targetIcon: "/azure-icons/postgresql.svg",
          snapshotResources: 148,
          snapshotLinks: 312,
          directAffectedCount: 3,
          scopeNote: "ORDERS → PG_ORDERS → checkout-api 2-Hop 직접 영향 확인"
        },
        linkedHil: [
          { ruleLabelKo: "AKS 노드풀 탄력 확장 정책", actionLabelKo: "노드풀 증설 (3→5) · 승인 #8841", severityKo: "높음", target: "prod-aks-02", expiresAt: "2026-11-26T20:00:00Z" }
        ],
        actionNote: "근거가 확정된 원인에 대해 롤백/확장 초안이 승인 요청 흐름에 연결되었습니다. (콘솔 직접 실행 불가)",
        actions: [
          { label: "담당자 승인 요청 #8841 검토하기", href: "/operations/hil-queue" },
          { label: "관련 장애 대응(INC-2026-1142) 열기", href: "/operations/incidents" },
          { label: "RCA 보고서 프리뷰 열기", tab: "reports" }
        ],
        abstainedTitle: "보류 가설 #2 · 네트워크 패킷 손실 가능성",
        abstainedBody: "신뢰도: 데이터 없음 (미수집 · 0 대체 금지): AKS-DB 구간 패킷 손실 원천 지표가 미연결 상태여서 추측하지 않고 명시적으로 보류했습니다."
      },
      "rca-439": {
        title: "RCA-2026-439 · prod-aks-02 간헐적 응답 지연 (근거 부족으로 보류됨)",
        sub: "필수 지표가 수집되지 않아 원인을 단정하지 않고 보류(Abstained) 상태로 유지합니다. 수집되지 않은 신뢰도는 0으로 표시하지 않습니다.",
        badgeTone: "human", badgeLabel: "신뢰도 미수집 · 근거 부족 보류",
        caseKind: "incident",
        statusRaw: "abstained",
        severityRaw: "medium",
        openedAt: "2026-11-25T18:10:00Z",
        nodes: [
          { id: "root", x: 12, role: "보류 가설", roleColor: "var(--cs-text-soft)", stroke: "var(--cs-hairline)", icon: "/azure-icons/monitor.svg", title: "외부 결제 게이트웨이 지연?", sub: "원천 트레이스 미수집", detail: "외부 결제 구간 응답 트레이스가 수집되지 않아 근본 원인으로 확정할 수 없습니다. (데이터 없음 · 0 대체 금지)", uncertain: true },
          { id: "prop", x: 282, role: "부분 근거", roleColor: "var(--sig-sre-text)", stroke: "var(--sig-sre)", icon: "/azure-icons/kubernetes-services.svg", title: "prod-aks-02 워커 대기", sub: "스레드 대기 증가 관측", detail: "애플리케이션 스레드 대기 증가는 관측되었으나 내부 CPU/메모리 포화는 확인되지 않았습니다." },
          { id: "fail", x: 552, role: "관측 증상", roleColor: "var(--sig-human-text)", stroke: "var(--sig-human)", icon: "/azure-icons/application-gateway.svg", title: "P99 지연 2.8초 상승", sub: "오류율 정상 (0.02%)", detail: "5xx 장애는 없으나 P99 지연만 일시 상승했습니다. 추가 관측 데이터 연결이 필요합니다." }
        ],
        edges: [
          { x1: 208, x2: 282, label: "근거 부족" },
          { x1: 478, x2: 552, label: "+4.1초" }
        ],
        excluded: [
          { id: "ex-3", title: "cert-manager 인증서 갱신 로그", reason: "지연 발생 42초 이후에 기록되어 시간 선행성 위반으로 원인에서 배제했습니다." },
          { id: "ex-4", title: "kr-central-redis 메모리 정리 (#86638)", reason: "지연 발생 노드풀과 별도 네임스페이스 캐시로 의존성이 없어 배제했습니다." }
        ],
        citations: [
          { label: "1. P99 지연 관측 스냅샷 (감사 #86636)", sourceTag: "감사 #86636", summary: "prod-aks-02 P99 지연 2.8초 일시 상승 관측", tab: "audit", auditSeq: 86636 },
          { label: "2. 실행 추적 corr-8a81d 보기", sourceTag: "실행 추적", summary: "감시 전용 평가 흐름 및 스팬 타임라인", tab: "trace" }
        ],
        causalGates: [
          { key: "temporal", label: "시간 선행성 (Δt)", status: "not-measured", detail: "외부 결제 구간 트레이스 미수집으로 선행 시각 확인 불가" },
          { key: "topology", label: "온톨로지 의존 경로", status: "met", detail: "prod-aks-02 → 외부 결제 호출 경계 식별" },
          { key: "evidence", label: "독립 관측 근거", status: "unmet", detail: "내부 스레드 대기만 관측 · 외부 지연 원천 근거 결여" },
          { key: "exclusion", label: "비인과 이벤트 배제", status: "met", detail: "시간 역전(cert-manager) · 무관 캐시(Redis) 2건 배제" }
        ],
        timelineEvents: [
          { offset: "T0 (감지)", kind: "incident", title: "prod-aks-02 워커 스레드 대기 증가 관측", source: "Heimdall", timestamp: "2026-11-25T18:10:00Z", isCausal: true },
          { offset: "T+4.1s", kind: "transition", title: "P99 응답 지연 2.8초 상승 (오류율 0.02% 정상)", source: "감사 #86636", timestamp: "2026-11-25T18:10:04Z", isCausal: true }
        ],
        competingHypotheses: [
          { verdict: "abstained", verdictLabel: "근거 부족 보류", title: "외부 결제 게이트웨이 응답 지연", supporting: "내부 CPU/메모리 정상 상태에서 워커 스레드 대기 증가", missingOrRefuting: "외부 결제 게이트웨이 분산 트레이스 원천 미수집" },
          { verdict: "refuted", verdictLabel: "반증 기각 (비인과)", title: "cert-manager 인증서 갱신", supporting: "근접 시간대 로그 존재", missingOrRefuting: "지연 발생 42초 이후 발생(시간 선행성 위반)" }
        ],
        blastRadius: {
          targetLabel: "prod-aks-02",
          targetIcon: "/azure-icons/kubernetes-services.svg",
          snapshotResources: 148,
          snapshotLinks: 312,
          directAffectedCount: null,
          scopeNote: "근거 부족 보류 상태 · 외부 호출 영향 반경 미측정"
        },
        linkedHil: [],
        additionalChecks: [
          "외부 결제 게이트웨이 OpenTelemetry 분산 트레이스 수집기 연동 확인",
          "prod-aks-02 egress 연결 풀 대기 시간 지표 활성화"
        ],
        actionNote: "근거 부족 보류 상태에서는 자동 조치나 롤백을 제안하지 않습니다. 외부 트레이스 수집 연결을 먼저 확인하세요.",
        actions: [
          { label: "관련 장애 대응 화면에서 확인", href: "/operations/incidents" },
          { label: "AI 채팅으로 추가 관측 체크리스트 질의", chat: true }
        ],
        abstainedTitle: "주 가설 보류 상태 (Abstained)",
        abstainedBody: "신뢰도: 데이터 없음 (미수집 · unavailable): 헌법 제6조(근거 중심 원칙)에 따라 근거가 불충분한 가설은 추측해 확정하지 않습니다."
      }
    };

    var RCA_CASES = {};
    var rcaState = { caseId: "", selectedId: "root", showExcluded: true, q: "", filter: "all" };

    function renderRcaEmpty(titleText, subText, badgeText) {
      document.getElementById("evRcaTitle").textContent = titleText || "수집된 원인 분석 사건 없음";
      document.getElementById("evRcaSub").textContent = subText || "표시할 원인 분석 사건이 없습니다.";
      setBadge(document.getElementById("evRcaStatusBadge"), "neutral", badgeText || "수집된 데이터 없음");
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
      if (isEvidenceLiveMode() && livePanelStatus.rca === "not-measured") {
        rcaActs.push({ label: "다시 시도", accent: true, onClick: function () { hydrateEvidencePanel("rca"); } });
        rcaActs.push({ label: "Sample 체험 보기", onClick: switchToSamplePreview });
      } else if (isEvidenceLiveMode() && livePanelStatus.rca !== "loading") {
        rcaActs.push({ label: "Sample 체험 보기", onClick: switchToSamplePreview });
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
        mk("div", { className: "ev-empty-box" }, [mk("span", { text: "근거 인용 항목이 없습니다." })])
      );
      document.getElementById("evRcaActionNote").textContent = "실측 사건이 기록되면 읽기 전용 근거와 후속 연계가 표시됩니다.";
      document.getElementById("evRcaActions").replaceChildren();
      document.getElementById("evRcaAbstained").replaceChildren(
        mk("strong", { text: "근거 부족 보류 원칙" }),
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

    function renderRca() {
      if (window.fdaiTip) window.fdaiTip.hide();
      if (isEvidenceLiveMode() && livePanelStatus.rca === "loading") {
        setPanelBusy("rca", true);
        renderRcaEmpty("원인 분석 불러오는 중...", "실시간 장애 원장 및 상태 전이 기록에서 분석 데이터를 조회하고 있습니다.", "실측 조회 중");
        return;
      }
      setPanelBusy("rca", false);
      if (isEvidenceLiveMode() && livePanelStatus.rca === "not-measured") {
        var rTxt = livePanelReason.rca || "실시간 원천에 연결되지 않았습니다.";
        renderRcaEmpty("원인 분석 미측정", "현재 실시간 원인 분석 원천에 연결할 수 없어 값을 표시하지 않습니다 (" + rTxt + ").", "미측정");
        return;
      }
      var rcaKeys = Object.keys(RCA_CASES);
      var qLowRca = String(rcaState.q || "").trim().toLowerCase();
      var filtRca = rcaState.filter || "all";
      var filteredRcaKeys = rcaKeys.filter(function (k) {
        var item = RCA_CASES[k];
        if (!item) return false;
        if (filtRca === "grounded" && item.statusRaw !== "grounded") return false;
        if (filtRca === "abstained" && item.statusRaw === "grounded") return false;
        if (filtRca === "hypothesis" && item.caseKind !== "hypothesis") return false;
        if (qLowRca) {
          var hay = (k + " " + (item.title || "") + " " + (item.sub || "") + " " + (item.corr || "")).toLowerCase();
          if (hay.indexOf(qLowRca) === -1) return false;
        }
        return true;
      });
      var caseListEl = document.getElementById("evRcaCaseList");
      if (caseListEl) {
        if (filteredRcaKeys.length === 0) {
          caseListEl.replaceChildren(mk("div", { className: "ev-empty-box", style: { margin: "10px" } }, [
            mk("span", { text: "조건과 일치하는 사건·가설이 없습니다." }),
            mk("button", { type: "button", className: "cs-btn cs-btn-sm", text: "필터 초기화", onClick: resetRcaQueueFilters })
          ]));
        } else {
          caseListEl.replaceChildren.apply(
            caseListEl,
            filteredRcaKeys.map(function (k, kIdx) {
              var item = RCA_CASES[k];
              var isOn = k === (RCA_CASES[rcaState.caseId] && filteredRcaKeys.indexOf(rcaState.caseId) !== -1 ? rcaState.caseId : filteredRcaKeys[0]);
              var kindTxt = item.caseKind === "hypothesis"
                ? ("정책 가설" + (item.repeatCount > 1 ? (" · " + item.repeatCount + "회") : ""))
                : "인시던트";
              var stTone = item.statusRaw === "grounded" ? "live" : "human";
              var stLbl = item.statusRaw === "grounded" ? "근거 확인" : "근거 보류";
              function activateCase() {
                rcaState.caseId = k;
                rcaState.selectedId = "root";
                var selEl = document.getElementById("evRcaCaseSelect");
                if (selEl) selEl.value = k;
                setUrlSelectedItem("rca:" + k);
                syncEvidenceUrlParams({ node: null });
                renderRca();
              }
              return mk("button", {
                type: "button",
                role: "option",
                className: "ev-rca-case-item" + (isOn ? " is-active" : ""),
                "data-rca-case-id": k,
                "aria-selected": String(isOn),
                onClick: activateCase,
                onKeydown: function (ev) {
                  var nextI = null;
                  if (ev.key === "ArrowDown") nextI = Math.min(filteredRcaKeys.length - 1, kIdx + 1);
                  else if (ev.key === "ArrowUp") nextI = Math.max(0, kIdx - 1);
                  else if (ev.key === "Home") nextI = 0;
                  else if (ev.key === "End") nextI = filteredRcaKeys.length - 1;
                  if (nextI !== null && nextI !== kIdx) {
                    ev.preventDefault();
                    var nextKey = filteredRcaKeys[nextI];
                    rcaState.caseId = nextKey;
                    rcaState.selectedId = "root";
                    var selEl2 = document.getElementById("evRcaCaseSelect");
                    if (selEl2) selEl2.value = nextKey;
                    setUrlSelectedItem("rca:" + nextKey);
                    renderRca();
                    var nextBtn = document.querySelector('#evRcaCaseList [data-rca-case-id="' + nextKey + '"]');
                    if (nextBtn) nextBtn.focus();
                  }
                }
              }, [
                mk("div", { className: "ev-rca-case-top" }, [
                  mk("span", { text: k }),
                  makeStatusInlineEl(stTone, stLbl)
                ]),
                mk("div", { className: "ev-rca-case-title", text: (item.title || k).replace(new RegExp("^" + k.replace(/[.*+?^${}()|[\]\\]/g, "\\$&") + "\\s*·\\s*"), "") }),
                mk("div", { className: "ev-rca-case-meta" }, [
                  mk("span", { text: kindTxt }),
                  mk("span", { text: item.openedAt ? hzLocalDate(item.openedAt) : "" })
                ])
              ]);
            })
          );
        }
      }
      document.querySelectorAll("#evRcaCaseChips [data-rca-filter]").forEach(function (ch) {
        ch.classList.toggle("is-active", ch.getAttribute("data-rca-filter") === filtRca);
      });

      if (rcaKeys.length > 0 && filteredRcaKeys.length === 0) {
        document.getElementById("evRcaTitle").textContent = "필터 조건에 맞는 사건이 없습니다";
        document.getElementById("evRcaSub").textContent = "검색어 또는 상태 필터를 초기화해 전체 원인 분석 사건을 확인하세요.";
        setBadge(document.getElementById("evRcaStatusBadge"), "neutral", "필터 결과 없음");
        document.getElementById("evRcaGatesStrip").replaceChildren();
        document.getElementById("evRcaSvgWrap").replaceChildren(
          makeEmptyStateCard({
            title: "조건과 일치하는 원인 분석 사건이 없습니다",
            badge: "필터 결과 없음",
            badgeTone: "neutral",
            desc: "현재 검색어 또는 상태 필터 조건과 일치하는 사건·가설이 없습니다.",
            actions: [{ label: "필터 초기화", accent: true, onClick: resetRcaQueueFilters }]
          })
        );
        document.getElementById("evRcaNodeDetail").replaceChildren();
        document.getElementById("evRcaTimeline").replaceChildren();
        document.getElementById("evRcaHypMatrix").replaceChildren();
        document.getElementById("evRcaBlastRadius").replaceChildren();
        document.getElementById("evRcaExcludedGrid").replaceChildren();
        return;
      }

      var pickKey = (RCA_CASES[rcaState.caseId] && filteredRcaKeys.indexOf(rcaState.caseId) !== -1)
        ? rcaState.caseId
        : (filteredRcaKeys[0] || rcaKeys[0]);
      var c = RCA_CASES[pickKey];
      if (!c) {
        renderRcaEmpty("수집된 원인 분석(RCA) 사건 없음", "현재 인시던트 운영 원장에 기록된 원인 분석 사건이 없습니다.", "수집된 데이터 없음");
        return;
      }
      rcaState.caseId = pickKey;
      var selSyncEl = document.getElementById("evRcaCaseSelect");
      if (selSyncEl && selSyncEl.value !== pickKey) selSyncEl.value = pickKey;

      document.getElementById("evRcaTitle").textContent = c.title;
      document.getElementById("evRcaSub").textContent = c.sub;
      var rcaCorrHost = document.getElementById("evRcaCorrChipHost");
      if (rcaCorrHost) {
        rcaCorrHost.replaceChildren();
        var rcaCopyId = String(c.corr || rcaState.caseId || "").trim();
        if (rcaCopyId) {
          rcaCorrHost.appendChild(makeCopyChip("추적 ID", rcaCopyId, "원인 분석 추적 ID를 클립보드에 복사했습니다."));
        }
      }
      var rcaAuditBtn = document.getElementById("evRcaOpenAuditLink");
      if (rcaAuditBtn) {
        var rcaCorrVal = String(c.corr || "").trim();
        if (rcaCorrVal || c.auditSeq) {
          rcaAuditBtn.hidden = false;
          rcaAuditBtn.setAttribute("data-rca-corr", rcaCorrVal);
          rcaAuditBtn.setAttribute("data-rca-audit-seq", c.auditSeq ? String(c.auditSeq) : "");
          if (!rcaAuditBtn.dataset.boundWave8) {
            rcaAuditBtn.dataset.boundWave8 = "1";
            rcaAuditBtn.addEventListener("click", function () {
              var corrArg = rcaAuditBtn.getAttribute("data-rca-corr") || "";
              var seqArg = Number(rcaAuditBtn.getAttribute("data-rca-audit-seq") || "0") || null;
              if (window.FdaiUrlState && typeof window.FdaiUrlState.set === "function") {
                try { window.FdaiUrlState.set({ tab: "audit", corr: corrArg || null, item: seqArg ? ("audit:" + seqArg) : null }); } catch (_e) { window.__fdaiReportDiag?.("evidence", _e); }
              }
              if (typeof jumpFromRcaToAudit === "function") {
                jumpFromRcaToAudit(corrArg, seqArg);
              } else {
                jumpToTab("audit", seqArg ? { itemId: "audit:" + seqArg } : {});
              }
            });
          }
        } else {
          rcaAuditBtn.hidden = true;
        }
      }
      setBadge(document.getElementById("evRcaStatusBadge"), c.badgeTone, c.badgeLabel);
      var evCountBadgeEl = document.getElementById("evRcaEvidenceCountBadge");
      if (evCountBadgeEl) {
        var citeCnt = Array.isArray(c.citations) ? c.citations.length : 0;
        var nodeCnt = Array.isArray(c.nodes) ? c.nodes.length : 0;
        var exCnt = Array.isArray(c.excluded) ? c.excluded.length : 0;
        setBadge(
          evCountBadgeEl,
          citeCnt > 0 ? "live" : "neutral",
          "인과 근거 " + citeCnt + "건 · " + nodeCnt + "단계 (제외 " + exCnt + "건)"
        );
      }
      var causalKindEl = document.getElementById("evRcaCausalKindBadge");
      if (causalKindEl) {
        var isGroundedCase = c.statusRaw === "grounded";
        var isPolicyHyp = c.caseKind === "hypothesis";
        if (isGroundedCase) {
          setBadge(causalKindEl, "live", "인과 가설 검증됨 · 상관≠인과");
        } else if (isPolicyHyp) {
          setBadge(causalKindEl, "auto", "정책 가설 · 인과 검증 중");
        } else {
          setBadge(causalKindEl, "human", "상관 신호 관측 · 인과 미확정(보류)");
        }
      }

      /* Phase 2: 4-Gate Causal Verification Strip */
      var gatesEl = document.getElementById("evRcaGatesStrip");
      if (gatesEl) {
        var gates = Array.isArray(c.causalGates) ? c.causalGates : [];
        gatesEl.replaceChildren.apply(
          gatesEl,
          gates.map(function (g) {
            var gTone = g.status === "met" ? "live" : (g.status === "unmet" ? "sec" : "human");
            var gBadge = g.status === "met" ? "충족" : (g.status === "unmet" ? "미충족" : "미측정");
            return mk("div", { className: "ev-rca-gate-cell", role: "listitem" }, [
              mk("div", { className: "ev-rca-gate-head" }, [
                mk("span", { text: g.label }),
                makeStatusInlineEl(gTone, gBadge)
              ]),
              mk("div", { className: "ev-rca-gate-detail", text: g.detail || "" })
            ]);
          })
        );
      }

      var rcaSvgWrap = document.getElementById("evRcaSvgWrap");
      var rcaLangTag = (window.fdaiV4I18n && typeof window.fdaiV4I18n.isEn === "function" && window.fdaiV4I18n.isEn()) ? "en" : "ko";
      var rcaNodeKey = (c.nodes || []).map(function (nd) { return (nd.title || "") + ":" + (nd.sub || ""); }).join(",");
      var rcaSig = rcaLangTag + "|" + rcaState.caseId + "|" + rcaState.selectedId + "|" + (c.nodes ? c.nodes.length : 0) + "|" + rcaNodeKey;
      var shouldRebuildRcaSvg = (rcaSig !== lastRcaSvgSig) || !rcaSvgWrap.querySelector("svg.ev-rca-svg");
      if (shouldRebuildRcaSvg) {
      lastRcaSvgSig = rcaSig;

      function splitSvgTwoLines(text, maxPerLine) {
        var s = String(text || "").trim();
        if (s.length <= maxPerLine) return [s, ""];
        var cut = s.lastIndexOf(" ", maxPerLine);
        if (cut < Math.floor(maxPerLine * 0.45)) cut = maxPerLine;
        var l1 = s.slice(0, cut).trim();
        var rest = s.slice(cut).trim();
        if (rest.length > maxPerLine) rest = rest.slice(0, maxPerLine - 1) + "…";
        return [l1, rest];
      }

      var svg = mkSvg("svg", {
        "class": "ev-rca-svg",
        viewBox: "0 0 760 204",
        role: "group",
        "aria-label": "인과 사슬 인터랙티브 그래프"
      }, [
        mkSvg("defs", null, [
          mkSvg("marker", {
            id: "evArrow",
            markerUnits: "userSpaceOnUse",
            markerWidth: "10",
            markerHeight: "10",
            refX: "1.2",
            refY: "5",
            orient: "auto"
          }, [
            mkSvg("path", { d: "M0 1.4 L8.6 5 L0 8.6 L1.6 5 Z", fill: "var(--cs-text-soft)" })
          ])
        ])
      ]);

      (c.edges || []).forEach(function (ed, idx) {
        var srcNode = c.nodes[idx];
        var dstNode = c.nodes[idx + 1];
        var srcName = srcNode ? srcNode.title : "선행 노드";
        var dstName = dstNode ? dstNode.title : "후행 노드";
        var isUncertainEdge = String(ed.label || "").indexOf("부족") !== -1;
        var edgeTone = isUncertainEdge ? "human" : "live";
        var gap = Math.max(12, ed.x2 - ed.x1);
        var xEnd = Math.max(ed.x1 + 4, ed.x2 - 8);
        var mx = (ed.x1 + ed.x2) / 2;
        var lw = Math.min(gap - 6, Math.max(46, String(ed.label || "").length * 9 + 12));
        var curvePath = "M " + (ed.x1 + 2) + " 104 Q " + mx.toFixed(1) + " 86 " + xEnd + " 104";
        svg.appendChild(mkSvg("g", {
          "class": "svg-edge-group",
          "data-edge-kind": isUncertainEdge ? "abstained" : "causal",
          "data-edge-src": srcName,
          "data-edge-dst": dstName,
          "data-ut-title": "인과 경로: " + srcName + " → " + dstName,
          "data-ut-val": ed.label,
          "data-ut-body": isUncertainEdge ? "원천 지표가 수집되지 않아 인과 전파 확정이 보류된 구간입니다." : "시간 선행성과 온톨로지 의존 경로가 함께 검증된 인과 전파 엣지입니다.",
          "data-ut-meta": "클릭해 다음 단계 근거 보기 · 상관관계 ≠ 인과관계",
          "data-ut-tone": edgeTone,
          onClick: function () {
            if (dstNode && dstNode.id) {
              rcaState.selectedId = dstNode.id;
              if (rcaState.caseId) setUrlSelectedItem("rca:" + rcaState.caseId, { extraParams: { node: dstNode.id } });
              renderRca();
            }
          }
        }, [
          mkSvg("rect", { x: ed.x1, y: 64, width: gap, height: 60, fill: "transparent", "pointer-events": "all" }),
          mkSvg("path", {
            "class": "ev-rca-edge-vis",
            d: curvePath,
            fill: "none",
            stroke: isUncertainEdge ? "var(--sig-human)" : "var(--cs-text-soft)",
            "stroke-width": "1.5",
            "stroke-dasharray": isUncertainEdge ? "5 4" : null,
            "stroke-opacity": "0.88",
            "marker-end": "url(#evArrow)"
          }),
          mkSvg("rect", { x: (mx - lw / 2).toFixed(1), y: 62, width: lw.toFixed(1), height: 22, rx: 4, "class": "svg-edge-lbl-bg" }),
          mkSvg("text", { x: mx.toFixed(1), y: 77, "text-anchor": "middle", "font-size": "12", "class": "svg-edge-lbl-txt", text: ed.label })
        ]));
      });

      var stepBadges = ["① 원인", "② 전파", "③ 결과"];
      var isCaseAbstained = c.badgeTone === "human";
      (c.nodes || []).forEach(function (n, idx) {
        var sel = rcaState.selectedId === n.id;
        var nodeTone = toneFromCssVar(n.stroke);
        var titleLines = splitSvgWeightedLines(evTr(n.title), 20);
        var subText = evTr(n.sub || "");
        if (subText.length > 24) subText = subText.slice(0, 23) + "…";
        var stepBadgeTxt = stepBadges[idx] || ("단계 " + (idx + 1));
        var isUncertainNode = !!n.uncertain || String(n.role || "").indexOf("보류") !== -1 || String(n.role || "").indexOf("미확인") !== -1 || (idx === 0 && isCaseAbstained);
        var statusSym = isUncertainNode ? "△" : "✓";
        function selectNode() {
          rcaState.selectedId = n.id;
          if (rcaState.caseId) setUrlSelectedItem("rca:" + rcaState.caseId, { extraParams: { node: n.id } });
          renderRca();
        }
        var nodeChildren = [
          mkSvg("rect", {
            x: n.x, y: 24, width: 196, height: 156, rx: 4,
            fill: sel ? "var(--cs-shade)" : "var(--cs-card)",
            stroke: sel ? "var(--sig-live)" : "var(--cs-hairline)",
            "stroke-width": sel ? "1.5" : "1",
            "stroke-dasharray": isUncertainNode ? "5 3" : null
          }),
          mkSvg("rect", {
            x: n.x + 12, y: 34, width: 54, height: 20, rx: 3,
            fill: "var(--cs-bg)", stroke: "var(--cs-hairline-soft)", "stroke-width": "1"
          }),
          mkSvg("text", { x: n.x + 39, y: 48, "text-anchor": "middle", "font-size": "12", "font-weight": "700", fill: "var(--cs-text-soft)", text: stepBadgeTxt }),
          mkSvg("text", { x: n.x + 166, y: 48, "text-anchor": "end", "font-size": "12", "font-weight": "700", fill: n.roleColor, text: statusSym }),
          mkSvg("circle", { cx: n.x + 182, cy: 44, r: 3.5, fill: n.stroke }),
          mkSvg("image", { href: safeAssetSrc(n.icon || "/azure-icons/monitor.svg"), x: n.x + 12, y: 62, width: 22, height: 22 }),
          mkSvg("text", { x: n.x + 40, y: 78, "font-size": "12", "font-weight": "700", fill: n.roleColor, text: n.role }),
          mkSvg("text", { x: n.x + 12, y: 106, "font-size": "13", "font-weight": "700", fill: "var(--cs-text)", text: titleLines[0] })
        ];
        if (titleLines[1]) {
          nodeChildren.push(mkSvg("text", { x: n.x + 12, y: 126, "font-size": "12.5", "font-weight": "700", fill: "var(--cs-text)", text: titleLines[1] }));
          nodeChildren.push(mkSvg("text", { x: n.x + 12, y: 156, "font-size": "12", fill: "var(--cs-text-soft)", text: subText }));
        } else {
          nodeChildren.push(mkSvg("text", { x: n.x + 12, y: 138, "font-size": "12", fill: "var(--cs-text-soft)", text: subText }));
        }
        svg.appendChild(mkSvg("g", {
          "class": "ev-rca-node" + (sel ? " is-selected" : ""),
          tabindex: "0",
          role: "button",
          "data-rca-node": n.id,
          "data-item-id": "rca:" + rcaState.caseId + ":" + n.id,
          "aria-selected": String(sel),
          "aria-pressed": String(sel),
          "data-ut-title": n.title,
          "data-ut-val": n.role,
          "data-ut-body": n.detail,
          "data-ut-meta": n.sub + " · 클릭 또는 Enter로 하단 근거 고정",
          "data-ut-tone": nodeTone,
          onClick: selectNode,
          onKeydown: function (e) {
            if (e.key === "Enter" || e.key === " ") {
              e.preventDefault();
              selectNode();
              return;
            }
            var nextIdx = null;
            if (e.key === "ArrowRight") nextIdx = Math.min(c.nodes.length - 1, idx + 1);
            else if (e.key === "ArrowLeft") nextIdx = Math.max(0, idx - 1);
            else if (e.key === "Home") nextIdx = 0;
            else if (e.key === "End") nextIdx = c.nodes.length - 1;
            if (nextIdx !== null && nextIdx !== idx) {
              e.preventDefault();
              var targetId = c.nodes[nextIdx].id;
              rcaState.selectedId = targetId;
              if (rcaState.caseId) setUrlSelectedItem("rca:" + rcaState.caseId, { extraParams: { node: targetId } });
              renderRca();
              var focusEl = document.querySelector('[data-rca-node="' + targetId + '"]');
              if (focusEl) focusEl.focus();
            }
          }
        }, nodeChildren));
      });
      document.getElementById("evRcaSvgWrap").replaceChildren(svg);
      }

      /* Phase 2: T0 Timeline, Competing Hypotheses Matrix, Blast Radius */
      var tlEl = document.getElementById("evRcaTimeline");
      if (tlEl) {
        var tlEvents = Array.isArray(c.timelineEvents) ? c.timelineEvents.slice() : [];
        tlEvents.sort(function (a, b) {
          var da = parseIsoDateSafe(a && a.timestamp);
          var db = parseIsoDateSafe(b && b.timestamp);
          if (da && db) return da.getTime() - db.getTime();
          return 0;
        });
        if (tlEvents.length === 0) {
          tlEl.replaceChildren(mk("div", { className: "ev-empty-box" }, [mk("span", { text: "연결된 시간축 이벤트가 기록되지 않았습니다." })]));
        } else {
          tlEl.replaceChildren.apply(
            tlEl,
            tlEvents.map(function (ev) {
              var offsetTxt = (ev.timestamp && c.openedAt)
                ? formatRcaDeltaT(ev.timestamp, c.openedAt, ev.offset)
                : (ev.offset || "T0");
              return mk("div", { className: "ev-rca-tl-row" }, [
                mk("span", { className: "ev-rca-tl-offset", text: offsetTxt }),
                mk("div", { className: "ev-rca-tl-copy" }, [
                  mk("span", { className: "ev-rca-tl-title", text: ev.title || "-" }),
                  mk("span", { className: "ev-rca-tl-src", text: ev.source || "" })
                ]),
                makeRelTimeEl(ev.timestamp, ev.timestamp ? safeFormatTimezone(ev.timestamp, "full") : "-", "ev-rca-tl-time")
              ]);
            })
          );
        }
      }

      var hypBody = document.getElementById("evRcaHypMatrix");
      if (hypBody) {
        var hList = Array.isArray(c.competingHypotheses) ? c.competingHypotheses : [];
        if (hList.length === 0) {
          hypBody.replaceChildren(mk("tr", null, [mk("td", { colspan: "4", className: "cell-muted", text: "비교할 후보 가설이 기록되지 않았습니다." })]));
        } else {
          hypBody.replaceChildren.apply(
            hypBody,
            hList.map(function (h) {
              var hTone = h.verdict === "adopted" ? "live" : (h.verdict === "refuted" ? "neutral" : "human");
              var hKindTxt = h.verdict === "adopted"
                ? "인과 가설 (채택)"
                : (h.verdict === "refuted" ? "상관 신호 (반증 기각)" : "상관·후보 가설 (보류)");
              return mk("tr", null, [
                mk("td", null, [makeStatusInlineEl(hTone, h.verdictLabel || h.verdict_label || hKindTxt)]),
                mk("td", { style: { fontWeight: "600" } }, [
                  mk("div", { text: h.title || "-" }),
                  mk("span", { className: "cell-muted", style: { fontSize: "12px", fontWeight: "500" }, text: hKindTxt })
                ]),
                mk("td", { text: h.supporting || "-" }),
                mk("td", { className: "cell-muted", text: h.missingOrRefuting || h.missing_or_refuting || "-" })
              ]);
            })
          );
        }
      }

      var blastEl = document.getElementById("evRcaBlastRadius");
      if (blastEl) {
        var br = c.blastRadius || null;
        if (!br) {
          blastEl.replaceChildren(mk("span", { className: "cell-muted", text: "영향 범위 정보 미측정 (0 대체 금지)" }));
        } else {
          var directTxt = (typeof br.directAffectedCount === "number")
            ? (fmtNum(br.directAffectedCount) + "개 리소스")
            : "미측정 (인과 경로 미확정)";
          var snapTxt = (typeof br.snapshotResources === "number" && br.snapshotResources > 0)
            ? (fmtNum(br.snapshotResources) + "개 자산 · 관계 " + fmtNum(br.snapshotLinks || 0) + "건")
            : "스냅샷 미연동";
          blastEl.replaceChildren(
            mk("div", { className: "ev-rca-blast-cell" }, [
              mk("span", { className: "ev-rca-blast-k", text: "핵심 대상 리소스" }),
              mk("span", { className: "ev-rca-blast-v" }, [
                mk("img", { className: "ev-icon-sm", src: safeAssetSrc(br.targetIcon || "/azure-icons/monitor.svg"), alt: "" }),
                br.targetLabel || "대상 미지정"
              ])
            ]),
            mk("div", { className: "ev-rca-blast-cell" }, [
              mk("span", { className: "ev-rca-blast-k", text: "직접 영향 범위" }),
              mk("span", { className: "ev-rca-blast-v", text: directTxt })
            ]),
            mk("div", { className: "ev-rca-blast-cell" }, [
              mk("span", { className: "ev-rca-blast-k", text: "온톨로지 대조 모수" }),
              mk("span", { className: "ev-rca-blast-v", text: snapTxt }),
              br.scopeNote ? mk("span", { className: "ev-rca-blast-k", text: br.scopeNote }) : null
            ])
          );
        }
      }

      var exBox = document.getElementById("evRcaExcludedBox");
      exBox.hidden = !rcaState.showExcluded;
      var toggleBtn = document.getElementById("evRcaToggleExcluded");
      toggleBtn.setAttribute("aria-expanded", String(rcaState.showExcluded));
      toggleBtn.textContent = rcaState.showExcluded ? "관련 없는 이벤트 숨기기" : "관련 없는 이벤트 보기 (" + (c.excluded || []).length + ")";

      var exGrid = document.getElementById("evRcaExcludedGrid");
      if (!c.excluded || c.excluded.length === 0) {
        exGrid.replaceChildren(mk("div", { className: "ev-empty-box", style: { gridColumn: "1/-1" } }, [
          mk("span", { text: "동시 발생한 원인 제외 이벤트가 기록되지 않았습니다." })
        ]));
      } else {
        exGrid.replaceChildren.apply(
          exGrid,
          c.excluded.map(function (ex) {
            var on = rcaState.selectedId === ex.id;
            return mk("button", {
              type: "button",
              className: "ev-excluded-card" + (on ? " is-active is-selected" : ""),
              "data-rca-ex": ex.id,
              "data-item-id": "rca:" + rcaState.caseId + ":" + ex.id,
              "aria-selected": String(on),
              "aria-pressed": String(on),
              "data-ut-title": ex.title,
              "data-ut-val": "원인 제외",
              "data-ut-body": ex.reason,
              "data-ut-meta": "동시 발생했으나 인과 경로 없음 · 클릭하여 상세 확인",
              "data-ut-tone": "neutral",
              onClick: function () {
                rcaState.selectedId = ex.id;
                if (rcaState.caseId) setUrlSelectedItem("rca:" + rcaState.caseId, { extraParams: { node: ex.id } });
                renderRca();
              }
            }, [
              mk("div", { style: { display: "flex", alignItems: "center", justifyContent: "space-between", gap: "6px" } }, [
                mk("strong", { text: ex.title }),
                makeStatusInlineEl("neutral", "상관 신호 · 원인 제외")
              ]),
              mk("span", { className: "cell-muted", style: { fontSize: "12px" }, text: ex.reason })
            ]);
          })
        );
      }

      var selectedNode = (c.nodes || []).find(function (n) { return n.id === rcaState.selectedId; }) || (c.nodes && c.nodes[0]);
      var selectedEx = (c.excluded || []).find(function (ex) { return ex.id === rcaState.selectedId; });
      var detailEl = document.getElementById("evRcaNodeDetail");
      if (selectedEx) {
        var exSnippetObj = {
          case_id: rcaState.caseId || null,
          correlation_id: c.corr || null,
          excluded_event_id: selectedEx.id || null,
          classification: "excluded_non_causal",
          title: selectedEx.title || null,
          exclusion_reason: selectedEx.reason || null
        };
        var exTechDetails = mk("details", { className: "drawer-tech-details" }, [
          mk("summary", null, [
            mk("span", { text: "기술 상세 (제외 근거 스니펫 · JSON)" }),
            mk("span", { className: "drawer-tech-hint", text: "펼쳐서 확인" })
          ]),
          mk("div", { className: "drawer-tech-list" }, [
            mk("div", { className: "ev-code-host" }, [
              createHighlightedCodeBlock(JSON.stringify(exSnippetObj, null, 2), "json", {
                title: "RCA 원인 제외 근거 스니펫 (JSON)",
                maxHeight: "190px"
              })
            ])
          ])
        ]);
        detailEl.replaceChildren(
          mk("div", { style: { display: "flex", alignItems: "center", justifyContent: "space-between", gap: "8px", flexWrap: "wrap" } }, [
            mk("strong", { text: "선택 항목: " + selectedEx.title }),
            makeBadgeEl("neutral", "관련 없는 이벤트 (원인 제외)")
          ]),
          mk("p", { className: "drawer-summary-card", text: selectedEx.reason }),
          exTechDetails
        );
      } else if (selectedNode) {
        var rcaSnippetObj = {
          case_id: rcaState.caseId || null,
          correlation_id: c.corr || null,
          node_id: selectedNode.id || null,
          role: selectedNode.role || null,
          title: selectedNode.title || null,
          status_summary: selectedNode.sub || null,
          evidence_detail: selectedNode.detail || null,
          correlation_is_not_causation: true
        };
        var rcaTechDetails = mk("details", { className: "drawer-tech-details" }, [
          mk("summary", null, [
            mk("span", { text: "기술 상세 (사건 식별자 · 근거 스니펫 JSON)" }),
            mk("span", { className: "drawer-tech-hint", text: "펼쳐서 확인" })
          ]),
          mk("div", { className: "drawer-tech-list" }, [
            makeTechRow("사건 ID", rcaState.caseId || "-"),
            makeTechRow("사건 추적 번호", c.corr || "-"),
            makeTechRow("노드 식별자", selectedNode.id || "-"),
            mk("div", { className: "ev-code-host", style: { marginTop: "4px" } }, [
              createHighlightedCodeBlock(JSON.stringify(rcaSnippetObj, null, 2), "json", {
                title: "RCA 근거 스니펫 (JSON)",
                maxHeight: "200px"
              })
            ])
          ])
        ]);
        detailEl.replaceChildren(
          mk("div", { style: { display: "flex", alignItems: "center", justifyContent: "space-between", gap: "8px", flexWrap: "wrap" } }, [
            mk("strong", { text: selectedNode.title }),
            makeBadgeEl("live", selectedNode.role)
          ]),
          mk("p", { className: "drawer-summary-card", text: selectedNode.detail }),
          mk("dl", { className: "drawer-kv-grid" }, [
            makeKvCell("단계 역할", selectedNode.role),
            makeKvCell("상태 요약", selectedNode.sub)
          ]),
          rcaTechDetails
        );
      } else {
        detailEl.replaceChildren();
      }

