// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    /* ---------------- AUDIT RECORD DRAWER (shared detail drawer) ---------------- */
    var evDrawerOwner = "";
    var evDrawerClosedAt = 0;

    /** Closing a panel that a link opened goes one step back to that link. It must not open again. */
    function evJustClosed(param) {
      if (Date.now() - evDrawerClosedAt > 500) return false;
      var patch = {};
      patch[param] = null;
      syncEvidenceUrlParams(patch);
      return true;
    }
    var auditDrawerSeq = null;

    /* The shared drawer belongs to the shell and closes there, by its button, Esc or a click beside it. */
    function evWatchDrawerClose() {
      var bd = document.getElementById("fdaiDrawerBackdrop");
      if (!bd || bd.dataset.evWatched) return;
      bd.dataset.evWatched = "1";
      new MutationObserver(function () {
        if (!bd.hidden) return;
        var owner = evDrawerOwner;
        evDrawerOwner = "";
        evDrawerClosedAt = Date.now();
        if (owner === "audit") onAuditDrawerClosed();
        else if (owner === "trace") onTraceDrawerClosed();
        else if (owner === "rca") onRcaDrawerClosed();
      }).observe(bd, { attributes: true, attributeFilter: ["hidden"] });
    }

    var evDrawerPart = "";
    /** Opens the shared drawer for one screen of this page. The shell script is deferred, so a first
     *  link can come before it is there. */
    function evOpenDrawer(owner, view, trigger) {
      if (!window.FdaiParts) {
        document.addEventListener("DOMContentLoaded", function () { evOpenDrawer(owner, view, trigger); }, { once: true });
        return;
      }
      evWatchDrawerClose();
      if (owner !== "audit") {
        auditState.drawerOpen = false;
        auditDrawerSeq = null;
      }
      // The steps of one trace and the parts of one case share an id, and each one starts at its top.
      var part = view.id + "|" + (view.node || "");
      if (part !== evDrawerPart) document.querySelector("#fdaiDrawerPanel .drawer-body")?.scrollTo(0, 0);
      evDrawerPart = part;
      window.FdaiParts.drawer.open(view, trigger);
      evDrawerOwner = owner;
    }

    function evCloseDrawer() {
      if (evDrawerOwner && window.FdaiParts && window.FdaiParts.drawer.isOpen()) window.FdaiParts.drawer.close();
    }

    /** A row of small buttons for a section of the shared drawer. */
    function evToolRow(buttons) {
      var box = mk("div", { className: "ev-drawer-tools" });
      buttons.filter(Boolean).forEach(function (b) {
        box.appendChild(mk("button", {
          type: "button",
          className: "cs-btn is-quiet",
          "data-action-surface": b.surface || "none",
          text: b.label,
          onClick: function () { b.onClick(this); }
        }));
      });
      return box;
    }

    function auditSelectedRecord() {
      return AUDIT_RECORDS.find(function (r) { return r.seq === auditState.selectedSeq; }) || null;
    }

    function onAuditDrawerClosed() {
      if (!auditState.drawerOpen) return;
      var item = getUrlSelectedItem() || (auditState.selectedSeq ? "audit:" + auditState.selectedSeq : "");
      auditState.drawerOpen = false;
      auditDrawerSeq = null;
      if (item) markEvidenceDeepLinkDismissed("audit", item);
      pinnedDeepLinkAuditRecord = null;
      if (activeEvidencePanelId() !== "audit") return;
      if (parseDeepLinkItem("audit", getUrlSelectedItem())) clearUrlSelectedItem();
      renderAuditList();
      if (stalePanels.audit && !auditLiveMeta.loading && !isEvidenceChatOpen()) {
        stalePanels.audit = false;
        fetchLiveAudit({ append: false, fromPulse: true });
      }
    }

    function setAuditDrawerOpen(open, opts) {
      opts = opts || {};
      if (open && opts.autoDeepLink) {
        var checkItem = opts.itemId || getUrlSelectedItem() || (auditState.selectedSeq ? ("audit:" + auditState.selectedSeq) : "");
        if (!isEvidenceDeepLinkAutoOpenAllowed("audit", checkItem, opts)) return false;
      }
      if (!open) {
        auditState.drawerOpen = false;
        auditDrawerSeq = null;
        if (evDrawerOwner === "audit") evCloseDrawer();
        return true;
      }
      auditState.drawerOpen = true;
      renderAuditDetail(auditSelectedRecord(), opts.trigger);
      return true;
    }

    /** Shows the selected record while the drawer is open. The same record is not drawn twice, so a live
     *  refresh does not move what the reader is looking at. */
    function renderAuditDetail(rec, trigger) {
      if (!auditState.drawerOpen || !rec || auditDrawerSeq === rec.seq) return;
      auditDrawerSeq = rec.seq;
      evOpenDrawer("audit", auditDrawerView(rec), trigger || (evDrawerOwner === "audit"));
    }

    /** Result of the integrity check for one record. Only the newest records are checked. */
    function auditRecordCheckText(rec) {
      if (liveBridgeState.integrity === "not-measured") return "";
      var checked = Number(auditLiveMeta.checkedWindow) || 0;
      if (checked > 0 && lastPulseAuditSeq > 0 && rec.seq <= lastPulseAuditSeq - checked) {
        return evTx("이번 점검 범위 밖 (최신 " + fmtNum(checked) + "건만 점검)", "Outside this check (only the newest " + fmtNum(checked) + " are checked)");
      }
      return liveBridgeState.integrityAlert ? evTx("점검한 범위에서 이상 발견", "A problem was found in the checked range") : evTx("저장된 뒤 바뀌지 않음", "Not changed since it was stored");
    }

    function openRelatedAuditRecord(item, trigger) {
      if (!AUDIT_RECORDS.some(function (x) { return x.seq === item.seq; })) {
        pinnedDeepLinkAuditRecord = item;
        AUDIT_RECORDS.unshift(item);
      }
      auditState.selectedSeq = item.seq;
      setAuditDrawerOpen(true, { trigger: trigger || true });
      setUrlSelectedItem("audit:" + item.seq);
      renderAuditList();
    }

    function auditRelatedRow(item) {
      return {
        name: item.title,
        sub: [safeFormatTimezone(item.time, "full"), item.words && item.target ? item.targetText : ""].filter(Boolean).join(" · "),
        badge: { text: item.statusText, tone: item.tone === "auto" ? "neutral" : item.tone },
        onOpen: function (node) { openRelatedAuditRecord(item, node); }
      };
    }

    function auditFetchItems(url) {
      return liveFetchJson(url, "").then(function (res) {
        var data = res && res.ok && res.data && res.data.measurement_state === "measured" && res.data.data;
        if (!data || !Array.isArray(data.items)) throw new Error("audit records unavailable");
        return data.items.map(mapLiveAuditItem);
      });
    }

    function openAuditSeq(seq, trigger) {
      var loaded = AUDIT_RECORDS.find(function (x) { return x.seq === seq; });
      if (loaded) { openRelatedAuditRecord(loaded, trigger); return Promise.resolve(); }
      return auditFetchItems("/api/v1/evidence/audit?from_seq=" + seq + "&through_seq=" + seq + "&limit=1").then(function (items) {
        if (items.length) openRelatedAuditRecord(items[0], trigger);
        else showToast(evTx("기록 #" + seq + "을 찾을 수 없습니다.", "Record #" + seq + " was not found."));
      }).catch(function () {
        showToast(evTx("기록을 불러오지 못했습니다. 잠시 후 다시 시도해 주세요.", "The record could not be loaded. Please try again in a moment."));
      });
    }

    function auditDrawerLinks(rec) {
      var w = rec.words || {};
      var off = function (id) { return !!window.fdaiIsPanelDisabled?.(id); };
      var hasCorr = rec.corr && rec.corr.indexOf("seq-") !== 0;
      var links = [];
      if (w.openSeq) links.push({ label: evTx("감사 기록 #" + w.openSeq + " 보기", "Open audit record #" + w.openSeq), onClick: function () { return openAuditSeq(w.openSeq, true); } });
      if ((w.panel === "hil-queue" || rec.approvalId || rec.cat === "approval") && !off("hil-queue")) {
        links.push({ label: evTx("승인 요청 열기", "Open approvals"), href: buildPanelItemUrl("hil-queue", rec.approvalId ? "hil:" + rec.approvalId : hasCorr ? rec.corr : "") });
      }
      if (w.panel === "agents" && !off("agents")) links.push({ label: evTx("에이전트 현황 보기", "Open agents"), href: "/agents" });
      if (rec.incidentNumber && !off("incidents")) links.push({ label: evTx("장애 보기", "Open the incident"), href: buildPanelItemUrl("incidents", "incident:" + rec.incidentNumber) });
      if (hasCorr && !off("trace")) links.push({ side: true, label: evTx("처리 단계 보기", "Show all steps"), onClick: function () { openTraceForCorr(rec.corr); } });
      if (hasCorr && !off("rca") && (rec.incidentNumber || /^(?:inc-|incident\.|rca\.)/.test(rec.action) || findRcaCaseForCorr(rec.corr))) {
        links.push({ label: evTx("원인 분석 보기", "Open root cause"), onClick: function () { setAuditDrawerOpen(false); openRcaForCorr(rec.corr); } });
      }
      return links;
    }

    function auditToolSection(rec) {
      return {
        title: evTx("복사와 저장", "Copy and save"),
        node: evToolRow([
          { label: evTx("링크 복사", "Copy link"), surface: "copy", onClick: function (b) { copyPanelItemLink("audit", "audit:" + rec.seq, "감사 기록", b); } },
          { label: evTx("요약 복사", "Copy summary"), surface: "copy", onClick: copySingleAuditMd },
          { label: evTx("원본 복사", "Copy raw record"), surface: "copy", onClick: copySingleAuditJson },
          { label: evTx("파일로 저장", "Save as file"), surface: "download", onClick: exportSingleAuditJson },
          { label: evTx("확인 값 복사", "Copy check value"), surface: "copy", onClick: function (b) { safeCopyText(rec.entryHash, "SHA-256 위변조 방지 지문을 복사했습니다.", b); } },
          { label: evTx("체크리스트에 추가", "Add to checklist"), onClick: addSelectedAuditToChecklist },
          rec.prevSeq > 0 ? { label: evTx("바로 앞 기록", "Previous record"), onClick: function (b) { openAuditSeq(rec.prevSeq, b); } } : null
        ])
        };
    }

    function auditDrawerView(rec) {
      var w = rec.words || {};
      var hasCorr = rec.corr && rec.corr.indexOf("seq-") !== 0;
      var phases = auditPhaseStates(rec);
      var acted = rec.cat === "action" && rec.mode !== "관찰 전용";
      var related = evTx("이어진 기록", "Related records");
      var ref = String(rec.targetRef || "");
      return {
        id: "audit:" + rec.seq,
        title: rec.title,
        badge: { text: rec.statusText, tone: rec.tone === "auto" ? "neutral" : rec.tone },
        meta: safeFormatTimezone(rec.time, "full"),
        summary: evTr(rec.summaryNote),
        targets: rec.targetText ? [{ name: rec.targetText, ref, type: (ref.match(/\/providers\/([^/]+\/[^/]+)\//i) || [])[1] || "", icon: /\/providers\//i.test(ref) ? "" : rec.targetIcon, sub: auditTargetGroup(ref) }] : [],
        facts: [
          rec.byPerson ? [evTx("기록에 남은 사람", "Person in the record"), rec.actor] : [evTx("기록한 에이전트", "Recorded by"), evAgentText(rec.actor)],
          [evTx("적용한 규칙", "Rule"), /^azure-policy\./i.test(rec.ruleId || "") ? evRuleText(rec.ruleId) : rec.ruleId ? evTr(evAuditPlain(rec).rule) : ""],
          [evTx("심각도", "Severity"), rec.raw && rec.raw.severity ? evTr(hzSeverity(rec.raw.severity)) : ""],
          [evTx("리소스 변경", "Resource changed"), acted ? evTx("기록된 조치에 따라 변경", "Changed as recorded") : evTx("바꾸지 않음", "No")],
          [evTx("조치 방식", "How FDAI may act"), evTr(rec.mode)]
        ].concat(evPeopleFacts(rec.raw && rec.raw.entry), w.facts || [], [[evTx("기록 변경 여부", "Record check"), auditRecordCheckText(rec)]]),
        // The four phases are shown only when the record belongs to a change that really ran.
        flow: acted ? [evTx("계획", "Plan"), evTx("실행", "Run"), evTx("결과 확인", "Result check"), evTx("마무리", "Close")].map(function (t, i) {
          return { title: t, text: phases[i].text ? evTr(phases[i].text) : "", current: phases[i].state === "current" };
        }).filter(function (_s, i) { return phases[i].state !== "none" && phases[i].state !== "next"; }) : [],
        next: { text: w.next || evTx("할 일은 없습니다.", "Nothing needs to be done."), links: auditDrawerLinks(rec) },
        sections: hasCorr ? [] : [auditToolSection(rec)],
        refs: [
          [evTx("기록 번호", "Record number"), "#" + rec.seq],
          [evTx("추적 번호", "Correlation id"), hasCorr ? rec.corr : ""],
          [evTx("기록 종류", "Record kind"), rec.action],
          [evTx("대상 원본", "Resource reference"), rec.targetRef || rec.target],
          [evTx("규칙 번호", "Rule id"), rec.ruleId],
          [evTx("조치 종류", "Action type"), rec.actionType],
          [evTx("승인 번호", "Approval id"), rec.approvalId],
          [evTx("이유 원문", "Reason as recorded"), rec.raw && rec.raw.entry ? rec.raw.entry.reason : ""],
          [evTx("기록을 남긴 프로그램", "Written by"), (rec.raw && rec.raw.actor) || ""],
          [evTx("기록 확인 값 (SHA-256)", "Check value (SHA-256)"), rec.entryHash],
          [evTx("앞 기록의 확인 값", "Check value of the record before"), rec.prevHash],
          [evTx("중복 방지 키", "Duplicate guard key"), rec.idem],
          [evTx("기록 시각 (UTC)", "Recorded at (UTC)"), rec.time]
        ],
        context: { entity_kind: "audit_event", audit_seq: rec.seq, event_type: rec.action, actor: rec.actor, observed_at: rec.time, raw_reason: rec.summaryNote || rec.status || "" },
        ask: evTx("감사 기록 #" + rec.seq + " \"" + rec.title + "\"에 대해 쉽게 설명해 줘. 대상: " + (rec.targetText || "없음") + ", 결과: " + rec.statusText + ".", "Explain audit record #" + rec.seq + " \"" + rec.title + "\" in simple words. Resource: " + (rec.targetText || "none") + ", outcome: " + rec.statusText + "."),
        pending: [related],
        load: hasCorr ? function () {
          return auditFetchItems("/api/v1/evidence/audit?correlation_id=" + encodeURIComponent(rec.corr) + "&limit=20").then(function (items) {
            var others = items.filter(function (x) { return x.seq !== rec.seq; });
            return { sections: [others.length
              ? { title: related, count: items.length >= 20 ? evTx("최근 19건", "Latest 19") : evTx(others.length + "건", String(others.length)), list: others.map(auditRelatedRow) }
              : { title: related, empty: evTx("이 일과 이어진 다른 기록은 없습니다.", "No other record belongs to this.") }, auditToolSection(rec)] };
          }, function (err) {
            // The record itself is complete, so its tools stay when only the related records fail.
            return { sections: [{ title: related, node: window.FdaiParts.failure(err, function () { auditDrawerSeq = null; renderAuditDetail(rec); }) }, auditToolSection(rec)] };
          });
        } : undefined
      };
    }

    /** Resource group of a reference, as a second line under the resource name. */
    function auditTargetGroup(ref) {
      var g = String(ref || "").match(/\/resource-?groups?\/([^/]+)/i);
      return g ? evTx("리소스 그룹 " + g[1], "Resource group " + g[1]) : "";
    }

    /** The integrity card opens what was checked and which records were reported as changed. */
    function openAuditIntegrityDrawer(trigger) {
      var measured = liveBridgeState.integrity !== "not-measured";
      var alert = !!liveBridgeState.integrityAlert;
      var checked = Number(auditLiveMeta.checkedWindow) || 0;
      var total = auditLiveMeta.totalCount;
      var found = evTx("변경 의심으로 보고된 기록", "Records reported as changed");
      evOpenDrawer("audit-integrity", {
        id: "audit-integrity",
        title: evTx("기록 변경 여부 점검", "Record check"),
        badge: !measured ? { text: evTx("점검 안 됨", "Not checked"), tone: "neutral" } : alert ? { text: evTx("이상 있음", "Problem found"), tone: "sec" } : { text: evTx("이상 없음", "No problem"), tone: "live" },
        summary: !measured
          ? evTx("이번에는 점검 결과를 받지 못했습니다.", "No check result was received this time.")
          : alert
          ? evTx("점검한 기록 가운데 저장된 뒤 바뀌었거나 빠진 것이 있습니다.", "Some of the checked records changed or went missing after they were stored.")
          : evTx("점검한 최신 기록은 저장된 뒤 바뀌지 않았습니다.", "The newest records that were checked have not changed since they were stored."),
        facts: [
          [evTx("점검한 기록", "Records checked"), checked ? evTx("최신 " + fmtNum(checked) + "건", "Newest " + fmtNum(checked)) : "", evTx("점검 범위가 오지 않음", "the range was not sent")],
          [evTx("전체 기록", "All records"), typeof total === "number" ? evTx(fmtNum(total) + "건", fmtNum(total)) : ""],
          [evTx("빠진 연결", "Missing links"), typeof auditLiveMeta.linkGaps === "number" ? evTx(auditLiveMeta.linkGaps + "건", String(auditLiveMeta.linkGaps)) : ""],
          [evTx("점검 시각", "Checked at"), lastAuditVerifiedAt]
        ],
        next: alert ? { text: evTx("아래 기록을 열어 내용이 실제로 바뀌었는지 확인하세요.", "Open the records below and check whether their content really changed.") } : undefined,
        sections: [{
          title: evTx("복사와 저장", "Copy and save"),
          node: evToolRow([{ label: evTx("점검 결과 복사", "Copy the check result"), surface: "copy", onClick: function () { document.getElementById("evAuditCopyChainJson").click(); } }])
        }],
        pending: [found],
        load: function () {
          return auditFetchItems("/api/v1/evidence/audit?q=" + encodeURIComponent("was changed after it was written") + "&agent=Saga&limit=100").then(function (items) {
            var seen = {};
            var reports = items.filter(function (x) {
              var n = x.words && x.words.openSeq;
              if (!n || seen[n]) return false;
              seen[n] = true;
              return true;
            });
            if (!reports.length) return { sections: [{ title: found, empty: evTx("변경이 의심된다고 보고된 기록은 없습니다.", "No record was reported as changed.") }] };
            return {
              next: { text: evTx("아래 기록을 열어 내용이 실제로 바뀌었는지 확인하세요.", "Open the records below and check whether their content really changed.") },
              sections: [{ title: found, count: evTx(reports.length + "건", String(reports.length)), text: evTx("이전 점검에서 저장된 확인 값과 내용이 다르다고 보고된 기록입니다.", "Earlier checks reported that the content of these records does not match the stored check value."), list: reports.map(auditRelatedRow) }]
            };
          });
        }
      }, trigger || true);
    }

    /* Titles and sentences are written when a record arrives, so a language change writes them again. */
    function rewriteAuditWords() {
      if (!AUDIT_RECORDS.length) return;
      AUDIT_RECORDS = AUDIT_RECORDS.map(function (r) { return mapLiveAuditItem(r.raw); });
      if (lastAuditPage) syncLiveAuditKpis(lastAuditPage);
      renderAuditList();
      if (auditState.drawerOpen) {
        auditDrawerSeq = null;
        renderAuditDetail(auditSelectedRecord());
      }
    }
    window.addEventListener("fdai:locale-change", rewriteAuditWords);
    evWhenWordsReady(rewriteAuditWords);
