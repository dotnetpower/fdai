// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    function normalizeSeverityParam(raw) {
      var v = String(raw || "").trim().toLowerCase();
      if (!v || v === "all") return "all";
      if (v === "critical" || v === "high" || v === "error" || v === "blocked" || v === "긴급" || v === "높음") return "critical";
      if (v === "attention" || v === "medium" || v === "warn" || v === "warning" || v === "pending" || v === "approval" || v === "주의" || v === "보통") return "attention";
      if (v === "normal" || v === "low" || v === "info" || v === "ok" || v === "일반" || v === "낮음") return "normal";
      return "all";
    }

    function applyUrlQueryFiltersForPanel(panelId) {
      var sp = getEvidenceUrlParams();
      var qParam = (sp.get("q") || sp.get("search") || "").trim();
      var sevParam = (sp.get("severity") || sp.get("sev") || "").trim();
      var actorParam = (sp.get("actor") || sp.get("agent") || "").trim();
      var statusParam = (sp.get("status") || "").trim();
      var winParam = (sp.get("window") || sp.get("win") || "").trim();
      var scopeParam = (sp.get("scope") || "").trim();
      var modeParam = (sp.get("mode") || "").trim();
      var catParam = (sp.get("category") || "").trim();
      var roleParam = (sp.get("role") || "").trim();
      var corrParam = (sp.get("corr") || sp.get("correlation_id") || "").trim();
      var rcaFilterParam = (sp.get("filter") || "").trim().toLowerCase();
      var excludedParam = (sp.get("excluded") || "").trim();
      var limitParam = (sp.get("limit") || "").trim();
      var langParam = (sp.get("lang") || "").trim().toLowerCase();
      var changed = false;

      if (panelId === "audit") {
        if (sp.has("q") || sp.has("search")) {
          if (auditState.q !== qParam) changed = true;
          auditState.q = qParam;
          var aq = document.getElementById("evAuditSearch");
          if (aq) aq.value = qParam;
        } else if (auditState.q) {
          auditState.q = "";
          var aqReset = document.getElementById("evAuditSearch");
          if (aqReset) aqReset.value = "";
          changed = true;
        }
        if (sevParam) {
          var normSev = normalizeSeverityParam(sevParam);
          if (auditState.sev !== normSev) changed = true;
          auditState.sev = normSev;
          var as = document.getElementById("evAuditSeverity");
          if (as) as.value = normSev;
        } else if (auditState.sev !== "all") {
          auditState.sev = "all";
          var asReset = document.getElementById("evAuditSeverity");
          if (asReset) asReset.value = "all";
          changed = true;
        }
        if (actorParam) {
          if (auditState.agent !== actorParam) changed = true;
          auditState.agent = actorParam;
          var aa = document.getElementById("evAuditAgent");
          if (aa) ensureSelectHasOption(aa, actorParam, "주체: " + hzActor(actorParam));
        } else if (auditState.agent !== "all") {
          auditState.agent = "all";
          var aaReset = document.getElementById("evAuditAgent");
          if (aaReset) aaReset.value = "all";
          changed = true;
        }
        if (winParam && ["all", "24h", "7d", "30d"].indexOf(winParam) !== -1) {
          if (auditState.win !== winParam) changed = true;
          auditState.win = winParam;
          var aw = document.getElementById("evAuditWindow");
          if (aw) aw.value = winParam;
        } else if (auditState.win !== "all") {
          auditState.win = "all";
          var awReset = document.getElementById("evAuditWindow");
          if (awReset) awReset.value = "all";
          changed = true;
        }
        if (catParam && ["all", "approval", "action", "observe", "shadow"].indexOf(catParam) !== -1) {
          if (auditState.cat !== catParam) changed = true;
          auditState.cat = catParam;
        } else if (auditState.cat !== "all") {
          auditState.cat = "all";
          changed = true;
        }
        var collapseParam = (sp.get("collapse") || "").trim();
        var nextCollapse = collapseParam !== "0" && collapseParam.toLowerCase() !== "false";
        if (auditState.collapseRepeats !== nextCollapse) {
          auditState.collapseRepeats = nextCollapse;
          changed = true;
        }
        if (modeParam) {
          var mLow = modeParam.toLowerCase();
          var mappedMode = mLow === "shadow" ? "관찰 전용"
            : (mLow === "enforce" ? "승인 후 조치"
            : (mLow === "auto" ? "자동 조치" : modeParam));
          if (["all", "승인 후 조치", "자동 조치", "관찰 전용"].indexOf(mappedMode) !== -1) {
            if (auditState.mode !== mappedMode) changed = true;
            auditState.mode = mappedMode;
            var am = document.getElementById("evAuditMode");
            if (am) am.value = mappedMode;
          }
        } else if (auditState.mode !== "all") {
          auditState.mode = "all";
          var amReset = document.getElementById("evAuditMode");
          if (amReset) amReset.value = "all";
          changed = true;
        }
        if (statusParam) {
          var stLow = statusParam.toLowerCase();
          if (stLow === "shadow" || stLow === "observe") {
            if (auditState.mode !== "관찰 전용") changed = true;
            auditState.mode = "관찰 전용";
            var ams = document.getElementById("evAuditMode");
            if (ams) ams.value = "관찰 전용";
          } else if (stLow === "approval" || stLow === "pending") {
            if (auditState.cat !== "approval") changed = true;
            auditState.cat = "approval";
          } else if (stLow === "all") {
            if (auditState.status !== "") changed = true;
            auditState.status = "";
          } else {
            if (auditState.status !== statusParam) changed = true;
            auditState.status = statusParam;
          }
        } else if (auditState.status) {
          auditState.status = "";
          changed = true;
        }
        if (corrParam) {
          if (auditState.corr !== corrParam) changed = true;
          auditState.corr = corrParam;
        } else if (auditState.corr) {
          auditState.corr = "";
          changed = true;
        }
        var parsedLim = parseInt(limitParam, 10);
        var nextPageSize = ([25, 50, 100].indexOf(parsedLim) !== -1) ? parsedLim : 25;
        if (auditState.pageSize !== nextPageSize) {
          auditState.pageSize = nextPageSize;
          changed = true;
        }
        var apSel = document.getElementById("evAuditPageSize");
        if (apSel && String(apSel.value) !== String(nextPageSize)) apSel.value = String(nextPageSize);
      } else if (panelId === "trace") {
        var inp = document.getElementById("evTraceLookupInput");
        var explicitTraceItem = parseDeepLinkItem("trace", getUrlSelectedItem()) || corrParam;
        if (inp) {
          if (qParam) inp.value = qParam;
          else if (explicitTraceItem) inp.value = explicitTraceItem;
          else if (inp.value) inp.value = "";
        }
        if (corrParam && traceState.id !== corrParam) {
          changed = true;
        }
        var slowParam = (sp.get("slow") || "").trim();
        var nextSlow = slowParam === "1" || slowParam === "true";
        if (!!traceState.slowOnly !== nextSlow) {
          traceState.slowOnly = nextSlow;
          changed = true;
        }
      } else if (panelId === "rca") {
        if (sp.has("q") || sp.has("search")) {
          if (rcaState.q !== qParam) changed = true;
          rcaState.q = qParam;
          var rcaQEl = document.getElementById("evRcaCaseSearch");
          if (rcaQEl) rcaQEl.value = qParam;
        } else if (rcaState.q) {
          rcaState.q = "";
          var rcaQReset = document.getElementById("evRcaCaseSearch");
          if (rcaQReset) rcaQReset.value = "";
          changed = true;
        }
        if (rcaFilterParam && ["all", "grounded", "abstained", "hypothesis"].indexOf(rcaFilterParam) !== -1) {
          if (rcaState.filter !== rcaFilterParam) changed = true;
          rcaState.filter = rcaFilterParam;
        } else if (rcaState.filter !== "all") {
          rcaState.filter = "all";
          changed = true;
        }
        if (excludedParam === "0" || excludedParam === "false") {
          if (rcaState.showExcluded !== false) changed = true;
          rcaState.showExcluded = false;
        } else if (excludedParam === "1" || excludedParam === "true") {
          if (rcaState.showExcluded !== true) changed = true;
          rcaState.showExcluded = true;
        }
      } else if (panelId === "reports") {
        if (sp.has("q") || sp.has("search")) {
          if (repState.q !== qParam) changed = true;
          repState.q = qParam;
          var rq = document.getElementById("evRepSearch");
          if (rq) rq.value = qParam;
        } else if (repState.q) {
          repState.q = "";
          var rqReset = document.getElementById("evRepSearch");
          if (rqReset) rqReset.value = "";
          changed = true;
        }
        if (winParam && ["24h", "7d", "30d", "90d"].indexOf(winParam) !== -1) {
          if (repState.win !== winParam) changed = true;
          repState.win = winParam;
          var rw = document.getElementById("evRepWindow");
          if (rw) ensureSelectHasOption(rw, winParam, windowLabelKo(winParam));
        }
        if (scopeParam) {
          if (repState.scope !== scopeParam) changed = true;
          repState.scope = scopeParam;
          var rs = document.getElementById("evRepScope");
          if (rs) ensureSelectHasOption(rs, scopeParam, hzShortSub(scopeParam));
        }
        if (langParam === "ko" || langParam === "en") {
          if (repState.lang !== langParam) changed = true;
          repState.lang = langParam;
          var rl = document.getElementById("evRepLang");
          if (rl && rl.value !== langParam) rl.value = langParam;
        }
        if (statusParam) {
          var nextRStatus = statusParam.toLowerCase() === "all" ? "" : statusParam;
          if (repState.status !== nextRStatus) changed = true;
          repState.status = nextRStatus;
        } else if (repState.status) {
          repState.status = "";
          changed = true;
        }
        if (sevParam) {
          var nextRSev = normalizeSeverityParam(sevParam);
          if (repState.severity !== nextRSev) changed = true;
          repState.severity = nextRSev;
        } else if (repState.severity && repState.severity !== "all") {
          repState.severity = "all";
          changed = true;
        }
        if (actorParam) {
          if (repState.actor !== actorParam) changed = true;
          repState.actor = actorParam;
        } else if (repState.actor) {
          repState.actor = "";
          changed = true;
        }
      }
      return changed;
    }

    function parseDeepLinkItem(panelId, rawItem) {
      var raw = String(rawItem || "").trim();
      if (!raw) return "";
      var prefixes = {
        audit: ["audit:", "audit-seq-", "audit-", "seq:", "seq-"],
        trace: ["trace:", "corr:", "correlation:"],
        rca: ["rca:", "case:", "incident:"],
        "browser-evidence": ["artifact:", "browser:", "capture:", "be:"],
        "conversation-search": ["conv:", "conversation:", "session:", "delivery:"],
        reports: ["report:", "rep:"]
      };
      var low = raw.toLowerCase();
      var list = prefixes[panelId] || [];
      for (var i = 0; i < list.length; i++) {
        if (low.indexOf(list[i]) === 0) {
          return raw.slice(list[i].length).trim();
        }
      }
      var colonIdx = raw.indexOf(":");
      if (colonIdx > 0) {
        var head = low.slice(0, colonIdx);
        if (
          head === "audit" || head === "trace" || head === "corr" || head === "correlation" ||
          head === "rca" || head === "case" || head === "incident" || head === "artifact" ||
          head === "browser" || head === "capture" || head === "be" || head === "conv" ||
          head === "conversation" || head === "session" || head === "delivery" ||
          head === "report" || head === "rep" || head === "seq" || head === "id"
        ) {
          return raw.slice(colonIdx + 1).trim();
        }
      }
      return raw;
    }

    function resolveTraceSpanIndex(tr, sp) {
      if (!tr || !Array.isArray(tr.spans) || tr.spans.length === 0) return 0;
      var spanParam = (sp.get("span") || "").trim();
      if (spanParam) {
        var cleanedNum = Number(spanParam.replace(/^span[-:]/i, ""));
        if (Number.isFinite(cleanedNum) && cleanedNum >= 0 && cleanedNum < tr.spans.length) {
          return cleanedNum;
        }
        var spLow = spanParam.toLowerCase();
        var byField = tr.spans.findIndex(function (s) {
          return String(s.seq || "") === spanParam ||
            String(s.ruleId || "").toLowerCase() === spLow ||
            String(s.name || "").toLowerCase().indexOf(spLow) !== -1;
        });
        if (byField !== -1) return byField;
      }
      var actorQ = (sp.get("actor") || sp.get("agent") || "").trim().toLowerCase();
      var statusQ = (sp.get("status") || "").trim().toLowerCase();
      var sevQ = normalizeSeverityParam(sp.get("severity") || sp.get("sev") || "");
      var qQ = (sp.get("q") || sp.get("search") || "").trim().toLowerCase();
      if (actorQ || statusQ || sevQ !== "all" || qQ) {
        var matchedIdx = tr.spans.findIndex(function (s) {
          if (actorQ && String(s.actor || "").toLowerCase().indexOf(actorQ) === -1) return false;
          if (statusQ && (String(s.status || "") + " " + String(s.tier || "")).toLowerCase().indexOf(statusQ) === -1) return false;
          if (sevQ !== "all") {
            var t = s.tone === "critical" ? "sec" : s.tone;
            if (sevQ === "critical" && t !== "sec") return false;
            if (sevQ === "attention" && t !== "human" && t !== "sre") return false;
            if (sevQ === "normal" && (t === "sec" || t === "human")) return false;
          }
          if (qQ) {
            var hay = (String(s.name || "") + " " + String(s.actor || "") + " " + String(s.body || "") + " " + String(s.status || "")).toLowerCase();
            if (hay.indexOf(qQ) === -1) return false;
          }
          return true;
        });
        if (matchedIdx !== -1) return matchedIdx;
      }
      return Math.min(traceState.spanIdx || 0, tr.spans.length - 1);
    }

    function applyDeepLinkForPanel(panelId, explicitRaw, opts) {
      if (gcScreens.has(panelId)) return;
      opts = opts || {};
      var sp = getEvidenceUrlParams();
      var filtersChanged = applyUrlQueryFiltersForPanel(panelId);
      var rawItem = explicitRaw !== undefined
        ? explicitRaw
        : (getUrlSelectedItem()
          || (panelId === "trace" ? ((sp.get("corr") || sp.get("correlation_id") || "").trim() ? ("trace:" + (sp.get("corr") || sp.get("correlation_id") || "").trim()) : "") : "")
          || (panelId === "reports" ? (sp.get("report_id") || "").trim() : ""));
      var urlNode = (sp.get("node") || "").trim();
      var urlSpan = (sp.get("span") || "").trim();
      var urlQ = (sp.get("q") || sp.get("search") || "").trim();
      var urlActor = (sp.get("actor") || sp.get("agent") || "").trim();
      var urlStatus = (sp.get("status") || "").trim();
      var urlSev = (sp.get("severity") || sp.get("sev") || "").trim();

      if (!rawItem) {
        setPanelDeepLinkNotice(panelId, null);
        if (panelId === "audit") {
          if (auditState.drawerOpen) {
            pinnedDeepLinkAuditRecord = null;
            setAuditDrawerOpen(false);
          }
          if (filtersChanged || urlQ || urlActor || urlStatus || urlSev) renderAuditList();
        } else if (panelId === "trace") {
          var trKeysNoItem = Object.keys(TRACES);
          if (trKeysNoItem.length > 0 && (urlSpan || urlQ || urlActor || urlStatus || urlSev)) {
            var pickTraceKey = traceState.id && TRACES[traceState.id] ? traceState.id : trKeysNoItem[0];
            if (urlQ) {
              var qLowT = urlQ.toLowerCase();
              var matchedT = trKeysNoItem.find(function (k) {
                var t = TRACES[k];
                return k.toLowerCase().indexOf(qLowT) !== -1 ||
                  (t && String(t.title || "").toLowerCase().indexOf(qLowT) !== -1) ||
                  (t && Array.isArray(t.spans) && t.spans.some(function (s) {
                    return (String(s.name || "") + " " + String(s.actor || "") + " " + String(s.body || "")).toLowerCase().indexOf(qLowT) !== -1;
                  }));
              });
              if (matchedT) pickTraceKey = matchedT;
            }
            traceState.id = pickTraceKey;
            traceState.spanIdx = resolveTraceSpanIndex(TRACES[pickTraceKey], sp);
            lastTraceRenderSig = "";
            renderTrace();
            if (urlSpan && !evJustClosed("span")) openTraceStep(traceState.spanIdx, true);
            var spEl0 = document.querySelector('#evTraceRows [data-trace-span="' + traceState.spanIdx + '"]');
            if (spEl0 && (urlSpan || urlActor || urlStatus || urlSev)) focusDeepLinkElement(spEl0);
          }
        } else if (panelId === "rca") {
          if (rcaList().length && (urlNode || urlQ || urlStatus || urlSev || urlActor)) {
            var rHit = (urlQ || urlStatus || urlSev || urlActor) ? rcaList().find(function (rc) {
              var hay = (rcaHay(rc) + " " + rc.statusRaw + " " + rc.severityRaw + " " + rc.actorRaw).toLowerCase();
              if ([urlQ, urlStatus, urlActor].some(function (v) { return v && hay.indexOf(v.toLowerCase()) === -1; })) return false;
              var ns = urlSev ? normalizeSeverityParam(urlSev) : "";
              if (ns === "critical") return /^(?:high|critical)$/i.test(rc.severityRaw);
              return ns !== "attention" || !rc.known;
            }) : null;
            if (rHit) rcaState.caseId = rHit.id;
            renderRca();
            if (urlNode && urlNode !== rcaNode && !evJustClosed("node")) openRcaItem(urlNode, true);
          }
        } else if (panelId === "reports") {
          if (filtersChanged || urlQ || urlStatus || urlSev || urlActor) renderReports();
        }
        return;
      }

      var value = parseDeepLinkItem(panelId, rawItem);
      if (!value) return;
      var dlKey = panelId + "|" + ("live") + "|" + value + "|" + urlNode + "|" + urlSpan;

      function clearAndReloadPanel(pid) {
        clearUrlSelectedItem();
        setPanelDeepLinkNotice(pid, null);
        lastAppliedDeepLinkKey = "";
        if (pid === "audit") resetAuditFilters(false);
        else if (pid === "trace") {
          var rb = document.getElementById("evTraceLookupReset");
          if (rb && !rb.hidden) rb.click();
          else hydrateEvidencePanel("trace");
        } else if (pid === "reports") {
          repState.q = "";
          repState.status = "";
          repState.severity = "";
          repState.actor = "";
          var ri = document.getElementById("evRepSearch");
          if (ri) ri.value = "";
          renderReports();
        } else if (pid === "rca") {
          hydrateEvidencePanel("rca");
        }
      }

      if (panelId === "audit") {
        var seqNum = Number(value.replace(/^#/, ""));
        var isNumericSeq = Number.isFinite(seqNum) && seqNum > 0;
        var isResourceRefValue = !isNumericSeq && (/^scope-/i.test(value) || value.indexOf("/") !== -1);
        var shortResName = isResourceRefValue
          ? (value.split("/").filter(function (seg) { return !!seg.trim(); }).pop() || value)
          : value;
        var vl = value.toLowerCase();
        var shortLow = shortResName.toLowerCase();
        var existing = isNumericSeq
          ? AUDIT_RECORDS.find(function (r) { return r.seq === seqNum; })
          : AUDIT_RECORDS.find(function (r) {
              if (String(r.corr || "").toLowerCase() === vl || String(r.entryHash || "").toLowerCase() === vl) return true;
              if (!isResourceRefValue) return false;
              var tRef = String(r.targetRef || "").toLowerCase();
              var tRaw = String(r.target || "").toLowerCase();
              var tLbl = String(r.targetLabel || "").toLowerCase();
              return tRef === vl || tRaw === vl || tRaw === shortLow || tLbl === shortLow || tRef.indexOf(shortLow) !== -1;
            });
        if (existing) {
          var visibleAudit = filteredAuditRecords();
          var relaxedAudit = false;
          if (!visibleAudit.some(function (r) { return r.seq === existing.seq; })) {
            auditState.q = isResourceRefValue ? shortResName : "";
            auditState.cat = "all";
            auditState.win = "all";
            auditState.agent = "all";
            auditState.mode = "all";
            auditState.sev = "all";
            auditState.status = "";
            auditState.corr = "";
            var aSet = function (id, v) { var el = document.getElementById(id); if (el) el.value = v; };
            aSet("evAuditSearch", auditState.q);
            aSet("evAuditWindow", "all");
            aSet("evAuditMode", "all");
            aSet("evAuditAgent", "all");
            aSet("evAuditSeverity", "all");
            relaxedAudit = true;
          }
          auditState.selectedSeq = existing.seq;
          if (isNumericSeq) {
            auditState.collapseRepeats = false;
          }
          var canAutoOpenAudit = isEvidenceDeepLinkAutoOpenAllowed("audit", rawItem || ("audit:" + existing.seq), opts);
          if (canAutoOpenAudit) {
            setAuditDrawerOpen(true, { autoDeepLink: true, itemId: rawItem || ("audit:" + existing.seq), force: !!opts.force });
            markEvidenceDeepLinkApplied("audit", rawItem || ("audit:" + existing.seq));
          }
          renderAuditList();
          if (isResourceRefValue) {
            setPanelDeepLinkNotice("audit", {
              tone: "neutral",
              text: "대상 리소스(" + shortResName + ")와 연결된 최신 감사 기록(#" + existing.seq + ")을 표시합니다."
            });
          } else if (relaxedAudit) {
            setPanelDeepLinkNotice("audit", {
              tone: "neutral",
              text: evTx("감사 기록 #" + existing.seq + "을 보여 주려고 걸러 보기를 풀었습니다.", "Filters were cleared to show audit record #" + existing.seq + ".")
            });
          } else {
            setPanelDeepLinkNotice("audit", null);
          }
          var rowEl = document.querySelector('#evAuditTbody tr[data-audit-seq="' + existing.seq + '"]');
          if (rowEl && dlKey !== lastAppliedDeepLinkKey && !isEvidenceChatOpen()) {
            lastAppliedDeepLinkKey = dlKey;
            focusDeepLinkElement(rowEl);
          }
          return;
        }
        if (!deepLinkFallbackTried[dlKey]) {
          deepLinkFallbackTried[dlKey] = true;
          var singleUrl = isNumericSeq
            ? ("/api/v1/evidence/audit?from_seq=" + encodeURIComponent(String(seqNum)) + "&through_seq=" + encodeURIComponent(String(seqNum)) + "&limit=1")
            : (isResourceRefValue
              ? ("/api/v1/evidence/audit?q=" + encodeURIComponent(shortResName) + "&limit=25")
              : ("/api/v1/evidence/audit?correlation_id=" + encodeURIComponent(value) + "&limit=1"));
          var auditItemsOf = function (res) {
            return res && res.ok && res.data && res.data.measurement_state === "measured" && res.data.data && Array.isArray(res.data.data.items)
              ? res.data.data.items
              : [];
          };
          liveFetchJson(singleUrl, "audit-deeplink").then(function (res) {
            /* A value that is no correlation number may be a plain resource name. */
            if (isNumericSeq || isResourceRefValue || (res && res.aborted) || auditItemsOf(res).length > 0) return res;
            isResourceRefValue = true;
            return liveFetchJson("/api/v1/evidence/audit?q=" + encodeURIComponent(value) + "&limit=25", "audit-deeplink");
          }).then(function (res) {
            if (res && res.aborted) return;
            var items = auditItemsOf(res);
            if (items.length === 0) {
              setPanelDeepLinkNotice("audit", {
                tone: "human",
                text: isResourceRefValue
                  ? ("대상 리소스(" + shortResName + ")와 연결된 감사 기록을 현재 원장 범위에서 찾을 수 없습니다.")
                  : ("요청한 감사 기록(" + value + ")을 현재 원장 범위에서 찾을 수 없습니다."),
                actionLabel: "전체 목록 보기",
                onAction: function () { clearAndReloadPanel("audit"); }
              });
              return;
            }
            var mappedList = items.map(mapLiveAuditItem);
            var mapped = mappedList[0];
            pinnedDeepLinkAuditRecord = mapped;
            mappedList.forEach(function (mItem) {
              if (!AUDIT_RECORDS.some(function (x) { return x.seq === mItem.seq; })) {
                AUDIT_RECORDS.unshift(mItem);
              }
            });
            if (isResourceRefValue) {
              auditState.q = shortResName;
              var qEl = document.getElementById("evAuditSearch");
              if (qEl) qEl.value = shortResName;
            } else if (!filteredAuditRecords().some(function (r) { return r.seq === mapped.seq; })) {
              auditState.q = "";
              auditState.cat = "all";
              auditState.win = "all";
              auditState.agent = "all";
              auditState.mode = "all";
              auditState.sev = "all";
              auditState.status = "";
              auditState.corr = "";
            }
            auditState.selectedSeq = mapped.seq;
            if (isNumericSeq) {
              auditState.collapseRepeats = false;
            }
            var fetchedAuditKey = rawItem || ("audit:" + mapped.seq);
            if (isEvidenceDeepLinkAutoOpenAllowed("audit", fetchedAuditKey, opts)) {
              setAuditDrawerOpen(true, { autoDeepLink: true, itemId: fetchedAuditKey, force: !!opts.force });
              markEvidenceDeepLinkApplied("audit", fetchedAuditKey);
            }
            setPanelDeepLinkNotice("audit", isResourceRefValue ? {
              tone: "neutral",
              text: "대상 리소스(" + shortResName + ")와 연결된 감사 기록 " + mappedList.length + "건을 조회했습니다.",
              actionLabel: "전체 목록 보기",
              onAction: function () { clearAndReloadPanel("audit"); }
            } : null);
            renderAuditList();
            lastAppliedDeepLinkKey = dlKey;
            var insertedRow = document.querySelector('#evAuditTbody tr[data-audit-seq="' + mapped.seq + '"]');
            if (insertedRow && !isEvidenceChatOpen()) focusDeepLinkElement(insertedRow);
          });
        }
      } else if (panelId === "trace") {
        var trValLow = value.toLowerCase();
        var trMatchedKey = Object.keys(TRACES).find(function (k) {
          return k === value || k.toLowerCase() === trValLow;
        });
        if (trMatchedKey && TRACES[trMatchedKey]) {
          traceState.id = trMatchedKey;
          traceState.spanIdx = resolveTraceSpanIndex(TRACES[trMatchedKey], sp);
          var trInp = document.getElementById("evTraceLookupInput");
          if (trInp && !trInp.value) trInp.value = trMatchedKey;
          setPanelDeepLinkNotice("trace", null);
          lastTraceRenderSig = "";
          renderTrace();
          if (dlKey !== lastAppliedDeepLinkKey) {
            lastAppliedDeepLinkKey = dlKey;
            var spanTarget = document.querySelector('#evTraceRows [data-trace-span="' + traceState.spanIdx + '"]');
            if (urlSpan && !evJustClosed("span")) openTraceStep(traceState.spanIdx, true);
            else if (traceState.spanIdx > 0) focusDeepLinkElement(spanTarget);
          }
        } else if (!deepLinkFallbackTried[dlKey]) {
          deepLinkFallbackTried[dlKey] = true;
          hydrateEvidencePanel("trace", value);
        } else if (livePanelStatus.trace === "measured") {
          setPanelDeepLinkNotice("trace", {
            tone: "human",
            text: evTx("추적 번호 " + value + "을 찾지 못했습니다. 목록에서 골라 보세요.", "No record has the tracking ID " + value + ". Choose one from the list."),
            actionLabel: evTx("최근 목록 보기", "Show the newest list"),
            onAction: function () { clearAndReloadPanel("trace"); }
          });
        }
      } else if (panelId === "rca") {
        var rcaCaseTarget = value;
        var embeddedNode = "";
        var rcaColonIdx = value.indexOf(":");
        if (rcaColonIdx > 0) {
          rcaCaseTarget = value.slice(0, rcaColonIdx).trim();
          embeddedNode = value.slice(rcaColonIdx + 1).trim();
        }
        var targetNode = urlNode || embeddedNode;
        var rcaHit = rcaFindCase(rcaCaseTarget);
        if (rcaHit) {
          setPanelDeepLinkNotice("rca", null);
          rcaShow(rcaHit.id);
          if (dlKey !== lastAppliedDeepLinkKey) {
            lastAppliedDeepLinkKey = dlKey;
            if (!targetNode || evJustClosed("node") || !openRcaItem(targetNode, true)) focusDeepLinkElement(document.getElementById("evRcaBody"));
          }
        } else if (!deepLinkFallbackTried[dlKey]) {
          deepLinkFallbackTried[dlKey] = true;
          liveFetchJson("/api/v1/evidence/rca?case_id=" + encodeURIComponent(rcaCaseTarget), "rca-deeplink").then(function (res) {
            if (res && res.aborted) return;
            var payload = res && res.ok && res.data && res.data.measurement_state === "measured" ? res.data : null;
            var foundCases = payload && payload.data && Array.isArray(payload.data.cases) ? payload.data.cases : [];
            if (foundCases.length === 0) {
              setPanelDeepLinkNotice("rca", {
                tone: "human",
                text: evTx("원인 분석 기록 " + rcaCaseTarget + "을 찾지 못했습니다. 목록에서 골라 보세요.", "No analysis has the number " + rcaCaseTarget + ". Choose one from the list."),
                actionLabel: evTx("전체 목록 보기", "Show the full list"),
                onAction: function () { clearAndReloadPanel("rca"); }
              });
              return;
            }
            hydrateRcaFromLive(payload, false);
          });
        } else if (livePanelStatus.rca === "measured") {
          setPanelDeepLinkNotice("rca", {
            tone: "human",
            text: evTx("원인 분석 기록 " + rcaCaseTarget + "을 찾지 못했습니다. 목록에서 골라 보세요.", "No analysis has the number " + rcaCaseTarget + ". Choose one from the list."),
            actionLabel: evTx("전체 목록 보기", "Show the full list"),
            onAction: function () { clearAndReloadPanel("rca"); }
          });
        }
      } else if (panelId === "reports") {
        var rpValLow = value.toLowerCase();
        var rpMatch = REPORTS.find(function (r) {
          var rl = String(r.id || "").toLowerCase();
          return r.id === value || rl === rpValLow || rpValLow.indexOf(rl + "-") === 0 || rl.indexOf(rpValLow) === 0;
        });
        if (rpMatch) {
          var relaxedRp = false;
          if (
            (repState.q.trim() && (rpMatch.id + " " + rpMatch.title + " " + rpMatch.category).toLowerCase().indexOf(repState.q.trim().toLowerCase()) === -1) ||
            repState.status || (repState.severity && repState.severity !== "all") || repState.actor
          ) {
            repState.q = "";
            repState.status = "";
            repState.severity = "";
            repState.actor = "";
            var rElQ = document.getElementById("evRepSearch");
            if (rElQ) rElQ.value = "";
            relaxedRp = true;
          }
          repState.selectedId = rpMatch.id;
          renderReports();
          setPanelDeepLinkNotice("reports", relaxedRp ? {
            tone: "neutral",
            text: "요청한 운영 보고서(" + rpMatch.id + ")를 표시하기 위해 현재 검색·필터 조건을 자동 완화했습니다."
          } : null);
          var rpBtn = Array.prototype.find.call(document.querySelectorAll("#evRepList [data-rep-id]"), function (el) {
            return el.getAttribute("data-rep-id") === rpMatch.id;
          });
          if (rpBtn && dlKey !== lastAppliedDeepLinkKey) {
            lastAppliedDeepLinkKey = dlKey;
            focusDeepLinkElement(rpBtn);
          }
        } else if (livePanelStatus.reports === "measured") {
          setPanelDeepLinkNotice("reports", {
            tone: "human",
            text: "요청한 운영 보고서(" + value + ")를 현재 보고서 라이브러리에서 찾을 수 없습니다.",
            actionLabel: "전체 목록 보기",
            onAction: function () { clearAndReloadPanel("reports"); }
          });
        }
      }
    }

    function evidenceApiForPanel(panelId, corrId) {
      if (panelId === "audit") {
        return auditQueryUrl(auditState, auditModeParamValue(auditState.mode), { correlationId: corrId });
      }
      if (panelId === "trace") {
        var effectiveCid = corrId || parseDeepLinkItem("trace", getUrlSelectedItem());
        return effectiveCid ? ("/api/v1/evidence/trace?correlation_id=" + encodeURIComponent(effectiveCid)) : "/api/v1/evidence/trace";
      }
      if (panelId === "rca") return "/api/v1/evidence/rca";
      if (panelId === "reports") return "/api/v1/evidence/reports?window=" + encodeURIComponent(repState.win) + "&scope=" + encodeURIComponent(repState.scope);
      return "/api/v1/evidence/summary";
    }

    var lastHydrateKey = "";
    var lastHydrateAt = 0;
    var panelReqGen = {};
    var lastPulsePayloadSig = {};
    var lastPulseFetchAtByPanel = {};
    var SLOW_PANEL_PULSE_COOLDOWN_MS = 60000;
    var SLOW_PULSE_PANELS = {
      reports: true,
      "browser-evidence": true,
      "conversation-search": true,
      rca: true
    };

    function computeEvidencePayloadSig(panelId, d) {
      try {
        var data = (d && d.data) || {};
        if (panelId === "audit") {
          var aItems = Array.isArray(data.items) ? data.items : [];
          return String(data.total_count || aItems.length) + "|" + aItems.map(function (it) {
            return String(it.seq || "") + ":" + String(it.action_kind || "") + ":" + String(it.status_ko || "");
          }).join(",");
        }
        if (panelId === "trace") {
          var tSpans = Array.isArray(data.spans) ? data.spans : [];
          var tAvail = Array.isArray(data.available_correlations) ? data.available_correlations : [];
          return String(data.correlation_id || "") + "|" + tAvail.length + "|" + tSpans.map(function (sp) {
            return String(sp.seq || sp.step_id || sp.action_kind || sp.name || "") + ":" + String(sp.status || sp.state || "");
          }).join(",");
        }
        if (panelId === "rca") {
          var rCases = Array.isArray(data.cases) ? data.cases : [];
          var rHyps = Array.isArray(data.recent_hypotheses) ? data.recent_hypotheses : [];
          var rTrans = Array.isArray(data.state_transitions) ? data.state_transitions : [];
          return rHyps.length + "|" + rTrans.length + "|" + rCases.map(function (c) {
            return String(c.id || c.case_id || c.correlation_id || "") + ":" + String(c.status || c.verdict || "") + ":" + String(c.history_count || 0);
          }).join(",");
        }
        if (panelId === "reports") {
          var rpItems = Array.isArray(data.items) ? data.items : [];
          return rpItems.map(function (r) {
            var rowsSig = Array.isArray(r.rows) ? r.rows.map(function (x) { return String(x.result || ""); }).join("|") : "";
            return String(r.id || "") + ":" + String(r.status || "") + ":" + String(r.integrity_summary || "") + ":" + rowsSig;
          }).join(";");
        }
      } catch (_e) { window.__fdaiReportDiag?.("evidence", _e); }
      return "";
    }

    function hydrateEvidencePanel(panelId, corrId, opts) {
      opts = opts || {};
      if (gcScreens.has(panelId)) {
        gcRefresh(panelId, Boolean(opts.fromPulse || opts.force), { fromPulse: Boolean(opts.fromPulse) });
        return;
      }
      var badge = document.getElementById("evLiveBridgeBadge");
      if (!badge) return;
      var targetPanel = panelId || "audit";
      if (targetPanel === "audit") paFollow(Boolean(opts.fromPulse));
      liveBridgeState.panel = targetPanel;
      if (!livePanelsCleared) {
        livePanelsCleared = true;
        clearAllPanelsForLive();
      }
      var endpoint = evidenceApiForPanel(targetPanel, corrId);
      var now = Date.now();
      var dedupeKey = targetPanel + "|" + endpoint;
      if (!opts.fromPulse && dedupeKey === lastHydrateKey && (now - lastHydrateAt) < 180) {
        return;
      }
      lastHydrateKey = dedupeKey;
      lastHydrateAt = now;
      var myPanelGen = (panelReqGen[targetPanel] || 0) + 1;
      panelReqGen[targetPanel] = myPanelGen;
      if (!opts.fromPulse) setPanelBusy(targetPanel, true);
      liveFetchJson(endpoint, targetPanel).then(function (res) {
        if (panelReqGen[targetPanel] !== myPanelGen) return;
        setPanelBusy(targetPanel, false);
        if (res && res.aborted) return;
        if (!res || !res.ok || !res.data) {
          if (opts.fromPulse) return;
          liveBridgeState.measurement_state = "not-measured";
          setBadge(badge, "neutral", "실측 대기 · 미측정");
          badge.setAttribute("data-ut-val", "미측정");
          badge.setAttribute("data-ut-body", "백엔드 응답을 확인할 수 없어 미측정 상태로 유지합니다.");
          syncStreamingIndicators(false);
          renderPanelNotMeasured(targetPanel, "백엔드 API 응답 없음");
          return;
        }
        var d = res.data;
        liveBridgeState.measurement_state = d.measurement_state || "not-measured";
        if (d.audit_integrity && typeof d.audit_integrity.status === "string" && d.audit_integrity.status) {
          liveBridgeState.integrity = d.audit_integrity.status;
          liveBridgeState.integrityBlock = d.audit_integrity;
          liveBridgeState.integrityAlert = !!d.integrity_alert;
        } else if (typeof d.integrity_alert === "boolean" && d.integrity_alert) {
          liveBridgeState.integrityAlert = true;
        }
        if (d.integrity_alert) {
          renderLiveBridgeBadge();
        }
        if (d.measurement_state === "measured") {
          renderLiveBridgeBadge();
          if (liveBridgeState.integrity === "not-measured" && targetPanel !== "audit" && !window.__evIntegrityProbeStarted) {
            window.__evIntegrityProbeStarted = true;
            liveFetchJson("/api/v1/evidence/audit?limit=1", "ev-integrity-probe").then(function (intRes) {
              var ai = intRes && intRes.ok && intRes.data && intRes.data.audit_integrity;
              if (ai && typeof ai.status === "string" && ai.status) {
                liveBridgeState.integrity = ai.status;
                liveBridgeState.integrityBlock = ai;
                liveBridgeState.integrityAlert = !!(intRes.data && intRes.data.integrity_alert);
                renderLiveBridgeBadge();
              }
            }).catch(function () {});
          }
          stalePanels[targetPanel] = false;
          if (lastPulseAuditSeq > 0) lastSyncedSeqByPanel[targetPanel] = lastPulseAuditSeq;
          badge.setAttribute("data-ut-body", integrityCheckText());
          var nextSig = computeEvidencePayloadSig(targetPanel, d);
          if (opts.fromPulse && nextSig && lastPulsePayloadSig[targetPanel] === nextSig) {
            return;
          }
          if (nextSig) {
            lastPulsePayloadSig[targetPanel] = nextSig;
          }
          lastPulseFetchAtByPanel[targetPanel] = Date.now();
          if (d.data && Array.isArray(d.data.available_scopes)) {
            applyLiveScopesToSelects(d.data.available_scopes, d.data.ontology_resource_count);
          }
          if (targetPanel === "audit") hydrateAuditFromLive(d, false, !!opts.fromPulse);
          else if (targetPanel === "trace") { lastTraceRenderSig = ""; hydrateTraceFromLive(d, !!opts.fromPulse); }
          else if (targetPanel === "rca") { hydrateRcaFromLive(d, !!opts.fromPulse); }
          else if (targetPanel === "reports") { lastReportChartsSig = ""; hydrateReportsFromLive(d, !!opts.fromPulse); }
        } else if (!opts.fromPulse) {
          setBadge(badge, "neutral", "실측 대기 · 미측정");
          badge.setAttribute("data-ut-val", "미측정");
          badge.setAttribute("data-ut-body", (d.reason || "운영자 서비스 오프라인 또는 미인증") + ": 미측정 항목을 0으로 대체하지 않습니다.");
          syncStreamingIndicators(false);
          renderPanelNotMeasured(targetPanel, d.reason || "실측 원천 미연결 (not-measured)");
        }
      });
    }

    function hydrateLiveScopesFromSummary() {
      clearMockScopesForLive();
      liveFetchJson("/api/v1/evidence/summary").then(function (res) {
        if (!res || !res.ok || !res.data || res.data.measurement_state !== "measured" || !res.data.data) return;
        applyLiveScopesToSelects(res.data.data.available_scopes, res.data.data.ontology_resource_count);
      });
    }

    function shimmerActivePanelOnPulse(activePanel) {
      var badge = document.getElementById("evLiveBridgeBadge");
      if (badge) shimmerBorder(badge, 950);
      if (activePanel === "audit") {
        shimmerBg(document.getElementById("evAuditLeadSummary"), 950);
        var topAuditRow = document.querySelector("#evAuditTbody tr.aud-row");
        if (topAuditRow) shimmerBorder(topAuditRow, 1000);
      } else if (activePanel === "trace") {
        var activeSpanBtn = document.querySelector("#evTraceRows .ev-wf-row.is-selected") || document.querySelector("#evTraceRows .ev-wf-row");
        if (activeSpanBtn) shimmerBg(activeSpanBtn, 950);
      } else if (activePanel === "rca") {
        shimmerBg(document.getElementById("evRcaFigureCases"), 950);
      } else if (activePanel === "reports") {
        shimmerBorder(document.getElementById("evRepAvailBadge"), 950);
        var topRepCard = document.querySelector("#evRepScorecards .fp-figure") || document.querySelector("#evRepMetrics .fp-figure");
        if (topRepCard) shimmerBg(topRepCard, 950);
      }
    }

    var lastPulseFingerPrint = "";
    var lastPulseFingerPrintAt = 0;

    function isUserEditingEvidenceInput() {
      var ae = document.activeElement;
      if (!ae || !ae.id) return false;
      return ae.id === "evAuditSearch" || ae.id === "evTraceLookupInput" ||
        ae.id === "evBeSearch" || ae.id === "evConvSearch" || ae.id === "evRepSearch";
    }

    function handleLivePulse(payload) {
      if (!payload) return;
      if (payload.measurement_status && payload.measurement_status !== "measured") return;
      /* R037: Power-save when tab is backgrounded: defer until tab becomes visible */
      if (document.hidden) {
        deferredPulsePending = true;
        return;
      }
      if (typeof payload.tick === "number") {
        if (payload.tick === lastPulseTick) return;
        lastPulseTick = payload.tick;
      } else {
        var fp = String(payload.audit_latest_seq || "") + ":" + String(payload.audit_total || "") +
          ":" + String(payload.delta_audit || 0) + ":" + String(payload.delta_watermark || 0);
        var nowTs = Date.now();
        if (fp === lastPulseFingerPrint && (nowTs - lastPulseFingerPrintAt) < 250) return;
        lastPulseFingerPrint = fp;
        lastPulseFingerPrintAt = nowTs;
      }
      var seq = typeof payload.audit_latest_seq === "number" ? payload.audit_latest_seq : null;
      var total = typeof payload.audit_total === "number" ? payload.audit_total : null;
      var latency = typeof payload.db_latency_ms === "number" ? payload.db_latency_ms : null;
      var delta = typeof payload.delta_audit === "number" ? payload.delta_audit : 0;

      lastPulseMeta.seq = seq;
      lastPulseMeta.latency = latency;
      lastPulseMeta.total = total;
      renderLiveBridgeBadge();
      var badge = document.getElementById("evLiveBridgeBadge");
      if (badge && !liveBridgeState.integrityAlert) {
        var ev = payload.latest_event || {};
        var evSummary = ev.action_kind ? hzEventSummary(ev) : null;
        var evNote = evSummary ? ("최근 기록: " + evSummary.title) : "실시간 원장 감시 중";
        var latNote = latency !== null ? (" · 응답 " + latency + "ms") : "";
        badge.setAttribute("data-ut-body", "실시간 동기화 중 · 누적 감사 " + (total !== null ? fmtNum(total) + "건" : "-") + latNote + " · " + integrityCheckText() + " · " + evNote);
      }

      var activePanel = activeEvidencePanelId();
      var totalChanged = false;
      if (total !== null && activePanel === "audit" && liveHydrationFlags.audit) {
        var elAll = document.getElementById("evAuditKpiAll");
        if (elAll) {
          var v = elAll.querySelector(".aud-kpi-val");
          var nextTxt = fmtNum(total) + "건";
          if (v && v.textContent !== nextTxt) {
            v.textContent = nextTxt;
            totalChanged = true;
          }
          elAll.setAttribute("data-ut-val", nextTxt);
        }
      }

      var hasNewAudit = delta > 0 || (seq !== null && lastPulseAuditSeq > 0 && seq > lastPulseAuditSeq);
      if (seq !== null && seq > lastPulseAuditSeq) {
        lastPulseAuditSeq = seq;
      }

      /* P0: Never refresh/rerender/shimmer while chat sidebar, drawer, floating inspector, modal, or search input is active */
      if (isEvidenceChatOpen() || isEvidenceAnyOverlayOpen() || isUserEditingEvidenceInput()) {
        if (hasNewAudit) stalePanels[activePanel] = true;
        return;
      }

      /* R032: Differential refresh ONLY for the currently active panel when sequence actually advanced */
      if (hasNewAudit) {
        ["audit", "trace", "rca", "browser-evidence", "conversation-search", "reports"].forEach(function (pid) {
          if (pid !== activePanel) stalePanels[pid] = true;
        });
        var panelSeqChanged = seq === null || lastSyncedSeqByPanel[activePanel] !== seq;
        if (!panelSeqChanged) return;
        /* P0: 60s cooldown on static/analytical panels so every 10s delta_audit never churns them */
        var nowMs = Date.now();
        if (SLOW_PULSE_PANELS[activePanel]) {
          var lastSlowAt = lastPulseFetchAtByPanel[activePanel] || 0;
          if (lastSlowAt > 0 && (nowMs - lastSlowAt) < SLOW_PANEL_PULSE_COOLDOWN_MS) {
            stalePanels[activePanel] = true;
            return;
          }
        }
        if (gcScreens.has(activePanel)) {
          lastPulseFetchAtByPanel[activePanel] = nowMs;
          hydrateEvidencePanel(activePanel, undefined, { fromPulse: true });
        } else if (activePanel === "audit" && liveHydrationFlags.audit && !auditLiveMeta.loading) {
          lastPulseFetchAtByPanel.audit = nowMs;
          fetchLiveAudit({ append: false, fromPulse: true });
          var moreInfo = document.getElementById("evAuditMoreInfo");
          if (moreInfo) {
            moreInfo.textContent = "실시간 동기화 · 신규 감사 기록 +" + Math.max(1, delta) + "건 자동 반영됨";
          }
        } else if (activePanel === "trace" && liveHydrationFlags.trace) {
          lastPulseFetchAtByPanel.trace = nowMs;
          hydrateEvidencePanel("trace", traceState.id || undefined, { fromPulse: true });
        } else if (activePanel === "rca" && liveHydrationFlags.rca) {
          lastPulseFetchAtByPanel.rca = nowMs;
          hydrateEvidencePanel("rca", undefined, { fromPulse: true });
        } else if (activePanel === "reports" && liveHydrationFlags.reports) {
          lastPulseFetchAtByPanel.reports = nowMs;
          hydrateEvidencePanel("reports", undefined, { fromPulse: true });
        }
      } else if (totalChanged) {
        shimmerPulse(document.getElementById("evAuditKpiAll"), 1200);
      }
    }

    document.addEventListener("visibilitychange", function () {
      if (!document.hidden && deferredPulsePending) {
        deferredPulsePending = false;
        if (isEvidenceChatOpen() || isEvidenceAnyOverlayOpen() || isUserEditingEvidenceInput()) return;
        var active = activeEvidencePanelId();
        var nowMs = Date.now();
        if (SLOW_PULSE_PANELS[active] && (nowMs - (lastPulseFetchAtByPanel[active] || 0)) < SLOW_PANEL_PULSE_COOLDOWN_MS) {
          return;
        }
        lastPulseFetchAtByPanel[active] = nowMs;
        hydrateEvidencePanel(active, active === "trace" ? (traceState.id || undefined) : undefined, { fromPulse: true });
      }
    });

    var pulseBound = false;
    var evRefreshTimer = null;
    var evTrackedIntervalIds = [];
    function clearAllEvidenceIntervals() {
      if (evRefreshTimer !== null) {
        clearInterval(evRefreshTimer);
        evRefreshTimer = null;
      }
      while (evTrackedIntervalIds.length > 0) {
        clearInterval(evTrackedIntervalIds.pop());
      }
    }
    function applyEvidenceRefreshInterval(intervalMs) {
      clearAllEvidenceIntervals();
      var ms = Number(intervalMs);
      if (!Number.isFinite(ms) || ms <= 0) return;
      var boundedMs = Math.max(5000, Math.min(ms, 3600000));
      evRefreshTimer = setInterval(function () {
        if (document.hidden) return;
        if (isEvidenceChatOpen() || isEvidenceAnyOverlayOpen()) return;
        var active = activeEvidencePanelId();
        if (active === "audit") {
          fetchLiveAudit({ append: false, fromPulse: true });
        } else {
          hydrateEvidencePanel(active, active === "trace" ? (traceState.id || undefined) : undefined, { fromPulse: true });
        }
      }, boundedMs);
      evTrackedIntervalIds.push(evRefreshTimer);
    }
    function bindLivePulseSubscription() {
      if (pulseBound) return;
      pulseBound = true;
      window.addEventListener("fdai:live-pulse", function (ev) {
        handleLivePulse(ev && ev.detail);
      });
      window.addEventListener("fdai:refresh-interval-change", function (ev) {
        var det = ev && ev.detail;
        var nextMs = (det && typeof det === "object")
          ? (det.intervalMs != null ? det.intervalMs : (det.ms != null ? det.ms : det.seconds * 1000))
          : det;
        applyEvidenceRefreshInterval(nextMs);
      });
      window.addEventListener("pagehide", clearAllEvidenceIntervals);
      if (window.fdaiV1Live && typeof window.fdaiV1Live.onPulse === "function") {
        window.fdaiV1Live.onPulse(handleLivePulse);
      }
      var syncBadge = document.getElementById("evLiveBridgeBadge");
      if (syncBadge && !syncBadge.dataset.syncBound) {
        syncBadge.dataset.syncBound = "1";
        function triggerManualSync() {
          var active = activeEvidencePanelId();
          lastHydrateKey = "";
          hydrateEvidencePanel(active, active === "trace" ? (traceState.id || undefined) : undefined);
          shimmerPulse(syncBadge, 1100);
          showToast("현재 화면의 실시간 원장 데이터를 다시 조회했습니다.");
        }
        syncBadge.addEventListener("click", triggerManualSync);
        syncBadge.addEventListener("keydown", function (ev) {
          if (ev.key === "Enter" || ev.key === " ") {
            ev.preventDefault();
            triggerManualSync();
          }
        });
      }
    }

    function activeEvidencePanelId() {
      if (typeof window.fdaiResolvePanelFromLocation === "function") {
        var resolved = window.fdaiResolvePanelFromLocation();
        if (resolved) return resolved;
      }
      var hashMatch = location.hash.match(/tab=([a-z0-9-]+)/i);
      if (hashMatch && hashMatch[1]) return hashMatch[1];
      var vis = document.querySelector("section.panel-view[data-panel-id]:not([hidden])");
      if (vis) return vis.getAttribute("data-panel-id") || "audit";
      return "audit";
    }

    function hydrateEvidenceLive() {
      var activePid = activeEvidencePanelId();
      if (!livePanelsCleared) {
        livePanelsCleared = true;
        clearAllPanelsForLive();
      }
      applyUrlQueryFiltersForPanel(activePid);
      hydrateEvidencePanel(activePid);
      /* R040: Defer secondary summary scope fetch until idle unless user landed directly on reports */
      if (activePid !== "reports") {
        var deferScopes = function () { hydrateLiveScopesFromSummary(); };
        if (typeof requestIdleCallback === "function") {
          requestIdleCallback(deferScopes, { timeout: 600 });
        } else {
          setTimeout(deferScopes, 320);
        }
      }
    }

    function buildEvidenceChatContext() {
      var panel = activeEvidencePanelId();
      if (panel === "audit") {
        var rec = AUDIT_RECORDS.find(function (r) { return r.seq === auditState.selectedSeq; }) || AUDIT_RECORDS[0];
        if (rec) {
          var recTime = rec.time ? safeFormatTimezone(rec.time, "full") : "시각 미측정";
          var recTarget = rec.targetLabel || rec.target || "미지정";
          return {
            prompt: "감사 기록 #" + rec.seq + " (" + rec.title + " · 대상: " + recTarget + " · 주체: " + rec.actor + " · 권한: " + rec.mode + " · 상태: " + rec.status + " · 시각: " + recTime + (rec.corr ? (" · 추적 ID: " + rec.corr) : "") + ")의 실측 원장 근거, 발생 배경, 권장 후속 조치를 요약해 줘.",
            focusContext: {
              source_domain: "evidence",
              source_panel: "audit",
              entity_kind: "audit_record",
              entity_id: "audit:" + rec.seq,
              display_title: rec.title,
              raw_reason: rec.summaryNote || rec.status || ""
            }
          };
        }
        return {
          prompt: "현재 운영 이력의 최근 운영 이벤트와 무결성 상태를 요약해 줘.",
          focusContext: { source_domain: "evidence", source_panel: "audit", entity_kind: "audit_record", entity_id: "", display_title: "감사 로그", raw_reason: "" }
        };
      }
      if (panel === "trace") {
        var tr = TRACES[traceState.id] || TRACES[Object.keys(TRACES)[0]];
        var sp = tr && tr.spans ? (tr.spans[traceState.spanIdx] || tr.spans[0]) : null;
        if (tr && sp) {
          var spDur = typeof sp.durationMs === "number" ? safeFormatDurationMs(sp.durationMs) : (sp.latencyLabel || sp.offset || "");
          var spWhen = (sp.recordedAt || sp.startedAt) ? safeFormatTimezone(sp.recordedAt || sp.startedAt, "full") : "";
          return {
            prompt: "실행 추적 '" + tr.title + "' (추적 ID: " + (traceState.id || tr.corr || "-") + " · 대상: " + hzClean(hzResourceType(tr.target || "미지정")) + ")의 '" + sp.name + "' 단계(" + sp.actor + " · " + sp.status + (spDur ? (" · " + spDur) : "") + (spWhen ? (" · " + spWhen) : "") + ")가 왜 이렇게 처리됐는지 실측 판단 근거와 권장 확인 사항을 설명해 줘.",
            focusContext: {
              source_domain: "evidence",
              source_panel: "trace",
              entity_kind: "execution_trace",
              entity_id: traceState.id ? ("trace:" + traceState.id) : "",
              display_title: tr.title + " · " + sp.name,
              raw_reason: sp.body || sp.status || ""
            }
          };
        }
        return {
          prompt: "현재 실행 추적 사건의 단계별 흐름과 병목 구간을 설명해 줘.",
          focusContext: { source_domain: "evidence", source_panel: "trace", entity_kind: "execution_trace", entity_id: "", display_title: "실행 추적", raw_reason: "" }
        };
      }
      if (panel === "rca") {
        var rc = RCA_CASES[rcaState.caseId];
        if (rc) {
          return {
            prompt: rc.byRule ? rcaRuleQuestion(rc) : evTx("원인 분석 " + rc.id + " (" + rc.title + ")을 쉽게 설명해 줘. 지금 판단은 '" + rc.badge.text + "'이야. 원인을 확인하려면 무엇을 더 봐야 하는지 순서대로 알려 줘.", "Explain root cause analysis " + rc.id + " (" + rc.title + ") in simple words. The present judgement is '" + rc.badge.text + "'. Say step by step what else to check to find the cause."),
            focusContext: { source_domain: "evidence", source_panel: "rca", entity_kind: "rca_case", entity_id: "rca:" + rc.id, display_title: rc.title, raw_reason: rc.why || rc.what }
          };
        }
        return {
          prompt: "현재 원인 분석(RCA) 사건의 검증된 원인과 보류 가설 차이를 설명해 줘.",
          focusContext: { source_domain: "evidence", source_panel: "rca", entity_kind: "rca_case", entity_id: "", display_title: "원인 분석(RCA)", raw_reason: "" }
        };
      }
      if (gcScreens.has(panel)) {
        return { prompt: gcScreens.get(panel).ask(), focusContext: { source_domain: "evidence", source_panel: panel, entity_kind: "panel", entity_id: panel, display_title: "", raw_reason: "" } };
      }
      if (panel === "reports") {
        var rep = REPORTS.find(function (r) { return r.id === repState.selectedId; }) || REPORTS[0];
        if (rep) {
          return {
            prompt: "운영 보고서 '" + rep.title + "' (" + windowLabelKo(repState.win) + " · 범위: " + hzShortSub(repState.scope) + ")의 실측 근거 기반 핵심 리스크와 우선 조치 3가지를 요약해 줘.",
            focusContext: {
              source_domain: "evidence",
              source_panel: "reports",
              entity_kind: "report",
              entity_id: "report:" + rep.id,
              display_title: rep.title,
              raw_reason: rep.sub || ""
            }
          };
        }
      }
      return {
        prompt: "감사 · 이력 화면의 현재 주요 운영 이벤트와 주의가 필요한 항목을 요약해 줘.",
        focusContext: { source_domain: "evidence", source_panel: panel, entity_kind: "evidence", entity_id: "", display_title: "감사 · 이력", raw_reason: "" }
      };
    }

    function buildEvidenceChatContextPrompt() {
      return buildEvidenceChatContext().prompt;
    }

    var _injectingChatCtx = false;
    function injectEvidenceChatContext(clickedBtn, clickEvent) {
      if (_injectingChatCtx) return;
      _injectingChatCtx = true;
      if (clickEvent) {
        try {
          clickEvent.preventDefault();
          clickEvent.stopPropagation();
        } catch (_e) {}
      }
      if (auditState && auditState.drawerOpen) {
        setAuditDrawerOpen(false);
      }
      var ctx = buildEvidenceChatContext();
      var promptText = evTr(ctx.prompt);
      if (typeof window.fdaiOpenChatWithPrompt === "function") {
        try {
          window.fdaiOpenChatWithPrompt(promptText, { focusContext: ctx.focusContext });
        } finally {
          _injectingChatCtx = false;
        }
        if (clickedBtn && clickedBtn.classList && clickedBtn.classList.contains("cs-btn")) {
          flashButtonFeedback(clickedBtn, "채팅 연결됨 ✓", 1400);
        }
        showToast("현재 선택 항목 실측 컨텍스트를 AI 채팅 입력창에 채웠습니다.");
        return;
      }
      var sidebar = document.getElementById("fdaiChatSidebar");
      if (sidebar && sidebar.hidden) {
        var headerChatBtn = document.querySelector(".page-head [data-open-chat-context], [data-chat-toggle]");
        if (headerChatBtn && headerChatBtn !== clickedBtn) {
          headerChatBtn.click();
        }
      }
      _injectingChatCtx = false;
      setTimeout(function () {
        var input = document.getElementById("chatInput") || document.querySelector("#fdaiChatSidebar textarea");
        if (!input) return;
        input.value = promptText;
        input.dispatchEvent(new Event("input", { bubbles: true }));
        try { input.focus(); } catch (_e) { window.__fdaiReportDiag?.("evidence", _e); }
        showToast("현재 선택 항목 실측 컨텍스트를 AI 채팅 입력창에 채웠습니다.");
      }, 60);
    }

    var lastObservedPanel = null;
    window.addEventListener("DOMContentLoaded", function () {
      var initialPanel = activeEvidencePanelId();
      lastObservedPanel = initialPanel;
      /* The language engine loads after this script, so a language kept from an earlier visit is known only now. */
      repState.lang = document.documentElement.lang === "en" ? "en" : "ko";
      var bootLangEl = document.getElementById("evRepLang");
      if (bootLangEl) bootLangEl.value = repState.lang;
      restoreEvidenceUiPrefs();
      applyUrlQueryFiltersForPanel(initialPanel);
      enhanceEvidenceCodeBlocks(document.getElementById("fdaiMain") || document);
      bindLivePulseSubscription();
      hydrateEvidenceLive();
      var sections = document.querySelectorAll("section.panel-view[data-panel-id]");
      if (typeof MutationObserver === "function" && sections.length > 0) {
        var obs = new MutationObserver(function () {
          var active = activeEvidencePanelId();
          if (active && active !== lastObservedPanel) {
            lastObservedPanel = active;
            applyUrlQueryFiltersForPanel(active);
            hydrateEvidencePanel(active);
          }
        });
        sections.forEach(function (sec) {
          obs.observe(sec, { attributes: true, attributeFilter: ["hidden"] });
        });
        /* R085: Immediately sync SVG charts/nodes when light <-> dark theme toggles */
        var themeObs = new MutationObserver(function () {
          lastTraceRenderSig = "";
          lastReportChartsSig = "";
          var active = activeEvidencePanelId();
          if (active === "rca" || active === "reports" || active === "trace") {
            renderPanelById(active);
          }
        });
        themeObs.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
      }
      function syncFromBrowserUrl() {
        var active = activeEvidencePanelId();
        lastObservedPanel = active;
        lastAppliedDeepLinkKey = "";
        deepLinkFallbackTried = {};
        lastTraceRenderSig = "";
        lastReportChartsSig = "";
        var filtersChanged = applyUrlQueryFiltersForPanel(active);
        var spNow = getEvidenceUrlParams();
        var dlTrace = active === "trace"
          ? (parseDeepLinkItem("trace", getUrlSelectedItem()) || (spNow.get("corr") || spNow.get("correlation_id") || "").trim())
          : "";
        if (gcScreens.has(active)) return; // these screens follow the address themselves
        var needsServerReload = !liveHydrationFlags[active] ||
          (active === "trace" && dlTrace && dlTrace !== traceState.id) ||
          (filtersChanged && (active === "audit" || active === "reports"));
        if (needsServerReload) {
          hydrateEvidencePanel(active, dlTrace || undefined);
        } else {
          applyDeepLinkForPanel(active);
        }
      }
      window.addEventListener("hashchange", function () {
        setTimeout(syncFromBrowserUrl, 25);
      });
      window.addEventListener("popstate", function () {
        evAppliedDeepLinkKeys = {};
        setTimeout(syncFromBrowserUrl, 25);
      });
      window.addEventListener("fdai:urlstatechange", function () {
        if (_evidenceWritingUrl) return;
        setTimeout(syncFromBrowserUrl, 25);
      });
      window.addEventListener("fdai:locale-change", function () {
        lastTraceRenderSig = "";
        lastReportChartsSig = "";
        var curLang = (window.fdaiV1I18n && typeof window.fdaiV1I18n.isEn === "function" && window.fdaiV1I18n.isEn()) ? "en" : "ko";
        repState.lang = curLang;
        var rlSync = document.getElementById("evRepLang");
        if (rlSync) rlSync.value = curLang;
        if (activeEvidencePanelId() === "reports") {
          syncEvidenceUrlParams({ lang: curLang });
        }
        renderLiveBridgeBadge();
        renderPanelById(activeEvidencePanelId());
      });
      function refreshEvidenceRelTimes() {
        var nodes = document.querySelectorAll("[data-fdai-reltime]");
        Array.prototype.forEach.call(nodes, function (el) {
          var iso = el.getAttribute("data-fdai-reltime");
          if (!iso) return;
          var dt = parseIsoDateSafe(iso);
          if (!dt) return;
          var rel = formatRelTimeKo(iso);
          el.title = safeFormatTimezone(iso, "full") + " (" + rel + ")";
        });
      }
      var evRelTimeInterval = setInterval(refreshEvidenceRelTimes, 60000);
      window.addEventListener("pagehide", function () {
        if (evRelTimeInterval) {
          clearInterval(evRelTimeInterval);
          evRelTimeInterval = null;
        }
      });
      window.addEventListener("fdai:timezone-change", function (ev) {
        var det = ev && ev.detail;
        var nextTz = (det && typeof det === "object" ? (det.timezone || det.tz || det.value || "") : (det || ""));
        var norm = String(nextTz).trim().toUpperCase();
        if (norm === "UTC" || norm === "KST") {
          evidenceTzOverride = norm;
        }
        lastTraceRenderSig = "";
        lastReportChartsSig = "";
        lastAuditVerifiedAt = hzLocalClock(new Date().toISOString());
        var active = activeEvidencePanelId();
        renderLiveBridgeBadge();
        renderPanelById(active);
        refreshEvidenceRelTimes();
        if (active === "audit" && auditState.drawerOpen) {
          var selRec = AUDIT_RECORDS.find(function (r) { return r.seq === auditState.selectedSeq; }) || AUDIT_RECORDS[0];
          if (selRec) renderAuditDetail(selRec);
        }
        showToast(getActiveEvidenceTz() === "UTC"
          ? "표시 시간대를 UTC 기준으로 전환했습니다."
          : "표시 시간대를 KST(한국 표준시) 기준으로 전환했습니다.");
      });
      var topSubFilter = document.querySelector("[data-sub-filter]");
      if (topSubFilter) {
        topSubFilter.addEventListener("change", function (e) {
          var v = e.target.value || "all";
          var repScopeEl = document.getElementById("evRepScope");
          if (repScopeEl && Array.prototype.some.call(repScopeEl.options, function (o) { return o.value === v; })) {
            repScopeEl.value = v;
            repState.scope = v;
            saveEvidenceUiPrefs();
          }
          var active = activeEvidencePanelId();
          if (active === "reports") {
            syncEvidenceUrlParams({ scope: repState.scope === "all" ? null : repState.scope });
            hydrateEvidencePanel("reports");
          } else if (active === "audit") {
            var scopeQ = (v && v !== "all" && v.indexOf("scope-") !== 0) ? v : "";
            var auditSearchEl = document.getElementById("evAuditSearch");
            if (auditSearchEl && (scopeQ || auditState.q)) {
              auditState.q = scopeQ;
              auditSearchEl.value = scopeQ;
              syncEvidenceUrlParams({ q: scopeQ || null });
              renderAuditList();
              fetchLiveAudit({ append: false });
            }
            showToast("범위 필터를 '" + hzShortSub(v) + "' 기준으로 동기화했습니다.");
          } else if (active === "rca") {
            showToast("원인 분석 범위를 '" + hzShortSub(v) + "' 기준으로 확인 중입니다.");
          }
        });
      }
      document.addEventListener("click", function (e) {
        if (!e.target || !e.target.closest) return;
        var chatTriggerBtn = e.target.closest("section.panel-view [data-open-chat-context]");
        if (chatTriggerBtn) {
          injectEvidenceChatContext(chatTriggerBtn, e);
          return;
        }
      }, true);
      document.addEventListener("click", function (e) {
        if (!e.target || !e.target.closest) return;
        var tabBtn = e.target.closest("[data-panel-tab], [data-hub-trigger], [data-nav-panel]");
        if (tabBtn) {
          var pid = tabBtn.getAttribute("data-panel-tab") || tabBtn.getAttribute("data-hub-trigger") || tabBtn.getAttribute("data-nav-panel");
          setTimeout(function () {
            var active = pid || activeEvidencePanelId();
            lastObservedPanel = active;
            hydrateEvidencePanel(active);
          }, 40);
        }
      });
    });
  })();
