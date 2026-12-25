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
      var retParam = (sp.get("retention") || "").trim();
      var findParam = (sp.get("finding") || "").trim();
      var corrParam = (sp.get("corr") || sp.get("correlation_id") || "").trim();
      var rcaFilterParam = (sp.get("filter") || "").trim().toLowerCase();
      var excludedParam = (sp.get("excluded") || "").trim();
      var nodeParam = (sp.get("node") || "").trim();
      var ctxParam = (sp.get("ctx") || "").trim();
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
          var mappedMode = mLow === "shadow" ? "감시 전용"
            : (mLow === "enforce" ? "승인 후 조치"
            : (mLow === "auto" ? "자동 조치" : modeParam));
          if (["all", "승인 후 조치", "자동 조치", "감시 전용"].indexOf(mappedMode) !== -1) {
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
            if (auditState.mode !== "감시 전용") changed = true;
            auditState.mode = "감시 전용";
            var ams = document.getElementById("evAuditMode");
            if (ams) ams.value = "감시 전용";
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
        if (nodeParam) {
          if (rcaState.selectedId !== nodeParam) changed = true;
          rcaState.selectedId = nodeParam;
        }
      } else if (panelId === "browser-evidence") {
        if (sp.has("q") || sp.has("search")) {
          if (beState.q !== qParam) changed = true;
          beState.q = qParam;
          var bq = document.getElementById("evBeSearch");
          if (bq) bq.value = qParam;
        } else if (beState.q) {
          beState.q = "";
          var bqReset = document.getElementById("evBeSearch");
          if (bqReset) bqReset.value = "";
          changed = true;
        }
        if (retParam && ["all", "retained", "held", "expiring"].indexOf(retParam) !== -1) {
          if (beState.retention !== retParam) changed = true;
          beState.retention = retParam;
          var br = document.getElementById("evBeRetention");
          if (br) br.value = retParam;
        } else if (!statusParam && beState.retention !== "all") {
          beState.retention = "all";
          var brReset = document.getElementById("evBeRetention");
          if (brReset) brReset.value = "all";
          changed = true;
        }
        if (findParam && ["all", "present", "clear"].indexOf(findParam) !== -1) {
          if (beState.finding !== findParam) changed = true;
          beState.finding = findParam;
          var bf = document.getElementById("evBeFinding");
          if (bf) bf.value = findParam;
        } else if (!statusParam && !sevParam && beState.finding !== "all") {
          beState.finding = "all";
          var bfReset = document.getElementById("evBeFinding");
          if (bfReset) bfReset.value = "all";
          changed = true;
        }
        if (statusParam) {
          var bsLow = statusParam.toLowerCase();
          if (bsLow === "held" || bsLow === "legal_hold" || bsLow === "보류") {
            if (beState.retention !== "held") changed = true;
            beState.retention = "held";
            var br2 = document.getElementById("evBeRetention");
            if (br2) br2.value = "held";
          } else if (bsLow === "retained" || bsLow === "expiring") {
            if (beState.retention !== bsLow) changed = true;
            beState.retention = bsLow;
            var br3 = document.getElementById("evBeRetention");
            if (br3) br3.value = bsLow;
          } else if (bsLow === "blocked" || bsLow === "injection" || bsLow === "present" || bsLow === "차단") {
            if (beState.finding !== "present") changed = true;
            beState.finding = "present";
            var bf2 = document.getElementById("evBeFinding");
            if (bf2) bf2.value = "present";
          } else if (bsLow === "verified" || bsLow === "clear" || bsLow === "clean" || bsLow === "정상") {
            if (beState.finding !== "clear") changed = true;
            beState.finding = "clear";
            var bf3 = document.getElementById("evBeFinding");
            if (bf3) bf3.value = "clear";
          }
        }
        if (sevParam) {
          var bSev = normalizeSeverityParam(sevParam);
          var mappedFinding = bSev === "critical" || bSev === "attention" ? "present" : (bSev === "normal" ? "clear" : "all");
          if (beState.finding !== mappedFinding) changed = true;
          beState.finding = mappedFinding;
          var bf4 = document.getElementById("evBeFinding");
          if (bf4) bf4.value = mappedFinding;
        }
        if (actorParam) {
          if (beState.actor !== actorParam) changed = true;
          beState.actor = actorParam;
        } else if (beState.actor) {
          beState.actor = "";
          changed = true;
        }
      } else if (panelId === "conversation-search") {
        if (sp.has("q") || sp.has("search")) {
          if (convState.q !== qParam) changed = true;
          convState.q = qParam;
          var cq = document.getElementById("evConvSearch");
          if (cq) cq.value = qParam;
        } else if (convState.q) {
          convState.q = "";
          var cqReset = document.getElementById("evConvSearch");
          if (cqReset) cqReset.value = "";
          changed = true;
        }
        if (modeParam && ["terms", "phrase"].indexOf(modeParam) !== -1) {
          if (convState.mode !== modeParam) changed = true;
          convState.mode = modeParam;
          var cm = document.getElementById("evConvMode");
          if (cm) cm.value = modeParam;
        } else if (convState.mode !== "terms") {
          convState.mode = "terms";
          var cmReset = document.getElementById("evConvMode");
          if (cmReset) cmReset.value = "terms";
          changed = true;
        }
        var effectiveRole = roleParam || actorParam;
        if (effectiveRole) {
          var rLow = effectiveRole.toLowerCase();
          if (rLow === "operator" || rLow === "user" || rLow === "운영자") {
            if (convState.role !== "operator") changed = true;
            convState.role = "operator";
            var cr1 = document.getElementById("evConvRole");
            if (cr1) cr1.value = "operator";
          } else if (rLow === "assistant" || rLow === "agent" || rLow === "에이전트") {
            if (convState.role !== "assistant") changed = true;
            convState.role = "assistant";
            var cr2 = document.getElementById("evConvRole");
            if (cr2) cr2.value = "assistant";
          } else if (rLow === "all") {
            if (convState.role !== "all") changed = true;
            convState.role = "all";
            convState.actor = "";
            var cr3 = document.getElementById("evConvRole");
            if (cr3) cr3.value = "all";
          } else {
            if (convState.actor !== effectiveRole) changed = true;
            convState.actor = effectiveRole;
          }
        } else if (convState.role !== "all" || convState.actor) {
          convState.role = "all";
          convState.actor = "";
          var crReset = document.getElementById("evConvRole");
          if (crReset) crReset.value = "all";
          changed = true;
        }
        if (statusParam) {
          var nextCStatus = statusParam.toLowerCase() === "all" ? "" : statusParam;
          if (convState.status !== nextCStatus) changed = true;
          convState.status = nextCStatus;
        } else if (convState.status) {
          convState.status = "";
          changed = true;
        }
        if (sevParam) {
          var nextCSev = normalizeSeverityParam(sevParam);
          if (convState.severity !== nextCSev) changed = true;
          convState.severity = nextCSev;
        } else if (convState.severity && convState.severity !== "all") {
          convState.severity = "all";
          changed = true;
        }
        if (ctxParam === "1" || ctxParam === "true") {
          if (convState.showCtx !== true) changed = true;
          convState.showCtx = true;
        } else if (ctxParam === "0" || ctxParam === "false") {
          if (convState.showCtx !== false) changed = true;
          convState.showCtx = false;
        } else if (convState.showCtx) {
          convState.showCtx = false;
          changed = true;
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
            String(s.rawStepId || "").toLowerCase() === spLow ||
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
            var t = toneFromCssVar(s.color);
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
            var trSel0 = document.getElementById("evTraceSelector");
            if (trSel0 && Array.prototype.some.call(trSel0.options, function (o) { return o.value === pickTraceKey; })) trSel0.value = pickTraceKey;
            lastTraceRenderSig = "";
            renderTrace();
            var spEl0 = document.querySelector('#evTraceRows [data-trace-span="' + traceState.spanIdx + '"]');
            if (spEl0 && (urlSpan || urlActor || urlStatus || urlSev)) focusDeepLinkElement(spEl0);
          }
        } else if (panelId === "rca") {
          var rcaKeys0 = Object.keys(RCA_CASES);
          if (rcaKeys0.length > 0 && (urlNode || urlQ || urlStatus || urlSev || urlActor)) {
            var pickRcaKey = rcaState.caseId && RCA_CASES[rcaState.caseId] ? rcaState.caseId : rcaKeys0[0];
            if (urlQ || urlStatus || urlSev || urlActor) {
              var rMatched = rcaKeys0.find(function (k) {
                var rc = RCA_CASES[k];
                if (!rc) return false;
                var hay = (k + " " + (rc.corr || "") + " " + (rc.title || "") + " " + (rc.sub || "") + " " + (rc.badgeLabel || "") + " " + (rc.statusRaw || "") + " " + (rc.severityRaw || "") + " " + (rc.actorRaw || "")).toLowerCase();
                if (urlQ && hay.indexOf(urlQ.toLowerCase()) === -1) return false;
                if (urlStatus && hay.indexOf(urlStatus.toLowerCase()) === -1) return false;
                if (urlActor && hay.indexOf(urlActor.toLowerCase()) === -1) return false;
                if (urlSev) {
                  var ns = normalizeSeverityParam(urlSev);
                  if (ns === "critical" && rc.badgeTone !== "sec" && String(rc.severityRaw || "").toLowerCase() !== "high" && String(rc.severityRaw || "").toLowerCase() !== "critical") return false;
                  if (ns === "attention" && rc.badgeTone !== "human") return false;
                }
                return true;
              });
              if (rMatched) pickRcaKey = rMatched;
            }
            rcaState.caseId = pickRcaKey;
            var rObj0 = RCA_CASES[pickRcaKey];
            if (urlNode && rObj0) {
              var inEx0 = (rObj0.excluded || []).some(function (ex) { return ex.id === urlNode; });
              if (inEx0) rcaState.showExcluded = true;
              rcaState.selectedId = urlNode;
            }
            var rSel0 = document.getElementById("evRcaCaseSelect");
            if (rSel0 && Array.prototype.some.call(rSel0.options, function (o) { return o.value === pickRcaKey; })) rSel0.value = pickRcaKey;
            lastRcaSvgSig = "";
            renderRca();
            if (urlNode) {
              var nEl0 = document.querySelector('[data-rca-node="' + urlNode + '"]') || document.querySelector('[data-rca-ex="' + urlNode + '"]');
              if (nEl0) focusDeepLinkElement(nEl0);
            }
          }
        } else if (panelId === "browser-evidence") {
          if (filtersChanged || urlQ || urlStatus || urlSev || urlActor) renderBrowserEvidence();
        } else if (panelId === "conversation-search") {
          if (filtersChanged || urlQ || urlStatus || urlSev || urlActor) renderConversations();
        } else if (panelId === "reports") {
          if (filtersChanged || urlQ || urlStatus || urlSev || urlActor) renderReports();
        }
        return;
      }

      var value = parseDeepLinkItem(panelId, rawItem);
      if (!value) return;
      var dlKey = panelId + "|" + (isEvidenceLiveMode() ? "live" : "sample") + "|" + value + "|" + urlNode + "|" + urlSpan;

      function clearAndReloadPanel(pid) {
        clearUrlSelectedItem();
        setPanelDeepLinkNotice(pid, null);
        lastAppliedDeepLinkKey = "";
        if (pid === "audit") resetAuditFilters(false);
        else if (pid === "trace") {
          var rb = document.getElementById("evTraceLookupReset");
          if (rb && !rb.hidden) rb.click();
          else if (isEvidenceLiveMode()) hydrateEvidencePanel("trace");
          else renderTrace();
        } else if (pid === "browser-evidence") resetBrowserFilters();
        else if (pid === "conversation-search") {
          var cb = document.getElementById("evConvClear");
          if (cb) cb.click();
        } else if (pid === "reports") {
          repState.q = "";
          repState.status = "";
          repState.severity = "";
          repState.actor = "";
          var ri = document.getElementById("evRepSearch");
          if (ri) ri.value = "";
          renderReports();
        } else if (pid === "rca") {
          if (isEvidenceLiveMode()) hydrateEvidencePanel("rca");
          else renderRca();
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
              text: "요청한 감사 기록(#" + existing.seq + ")을 표시하기 위해 기존 필터 조건을 자동 완화했습니다."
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
        if (isEvidenceLiveMode() && !deepLinkFallbackTried[dlKey]) {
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
            if (!isEvidenceLiveMode() || (res && res.aborted)) return;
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
        } else if (!isEvidenceLiveMode()) {
          setPanelDeepLinkNotice("audit", {
            tone: "human",
            text: "요청한 감사 기록(" + (isResourceRefValue ? shortResName : value) + ")을 Sample 표본 목록에서 찾을 수 없습니다.",
            actionLabel: "기본 목록 보기",
            onAction: function () { clearAndReloadPanel("audit"); }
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
          var trSel = document.getElementById("evTraceSelector");
          if (trSel) ensureSelectHasOption(trSel, trMatchedKey, trMatchedKey);
          var trInp = document.getElementById("evTraceLookupInput");
          if (trInp && !trInp.value) trInp.value = trMatchedKey;
          setPanelDeepLinkNotice("trace", null);
          lastTraceRenderSig = "";
          renderTrace();
          if (dlKey !== lastAppliedDeepLinkKey) {
            lastAppliedDeepLinkKey = dlKey;
            var spanTarget = document.querySelector('#evTraceRows [data-trace-span="' + traceState.spanIdx + '"]');
            focusDeepLinkElement(spanTarget || document.getElementById("evTraceWb"));
          }
        } else if (isEvidenceLiveMode() && !deepLinkFallbackTried[dlKey]) {
          deepLinkFallbackTried[dlKey] = true;
          hydrateEvidencePanel("trace", value);
        } else if (!isEvidenceLiveMode() || livePanelStatus.trace === "measured") {
          setPanelDeepLinkNotice("trace", {
            tone: "human",
            text: "요청한 실행 추적 사건(" + value + ")을 현재 조회 범위에서 찾을 수 없습니다.",
            actionLabel: "최근 목록으로 복귀",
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
        var rcaKeys = Object.keys(RCA_CASES);
        var rcaValLow = rcaCaseTarget.toLowerCase();
        var matchKey = rcaKeys.find(function (k) {
          var rc = RCA_CASES[k];
          return k === rcaCaseTarget ||
            k.toLowerCase() === rcaValLow ||
            (rc && rc.corr && String(rc.corr).toLowerCase() === rcaValLow) ||
            (rc && rc.incidentId && String(rc.incidentId).toLowerCase() === rcaValLow);
        });
        function relaxRcaFiltersForDeepLink(targetKey) {
          var targetCaseObj = RCA_CASES[targetKey];
          if (!targetCaseObj) return;
          var matchesFilter = rcaState.filter === "all" ||
            (rcaState.filter === "grounded" && targetCaseObj.statusRaw === "grounded") ||
            (rcaState.filter === "abstained" && targetCaseObj.statusRaw !== "grounded") ||
            (rcaState.filter === "hypothesis" && targetCaseObj.caseKind === "hypothesis");
          var qLow = String(rcaState.q || "").trim().toLowerCase();
          var hay = (targetKey + " " + (targetCaseObj.title || "") + " " + (targetCaseObj.corr || "")).toLowerCase();
          var matchesQ = !qLow || hay.indexOf(qLow) !== -1;
          if (!matchesFilter) rcaState.filter = "all";
          if (!matchesQ) {
            rcaState.q = "";
            var rsInput = document.getElementById("evRcaCaseSearch");
            if (rsInput) rsInput.value = "";
          }
        }
        if (matchKey) {
          relaxRcaFiltersForDeepLink(matchKey);
          rcaState.caseId = matchKey;
          var rcObj = RCA_CASES[matchKey];
          var resolvedNodeId = "root";
          if (targetNode && rcObj) {
            var tnLow = targetNode.toLowerCase();
            var nMatch = (rcObj.nodes || []).find(function (n) {
              return n.id === targetNode || String(n.id || "").toLowerCase() === tnLow || String(n.role || "").toLowerCase() === tnLow;
            });
            var exMatch = !nMatch && (rcObj.excluded || []).find(function (ex) {
              return ex.id === targetNode || String(ex.id || "").toLowerCase() === tnLow;
            });
            if (nMatch) {
              resolvedNodeId = nMatch.id;
            } else if (exMatch) {
              rcaState.showExcluded = true;
              resolvedNodeId = exMatch.id;
            } else {
              resolvedNodeId = targetNode;
            }
          }
          rcaState.selectedId = resolvedNodeId;
          var rcaSel = document.getElementById("evRcaCaseSelect");
          if (rcaSel) ensureSelectHasOption(rcaSel, matchKey, matchKey);
          setPanelDeepLinkNotice("rca", null);
          lastRcaSvgSig = "";
          renderRca();
          if (dlKey !== lastAppliedDeepLinkKey) {
            lastAppliedDeepLinkKey = dlKey;
            var nodeEl = document.querySelector('[data-rca-node="' + resolvedNodeId + '"]') || document.querySelector('[data-rca-ex="' + resolvedNodeId + '"]');
            focusDeepLinkElement(nodeEl || document.getElementById("evRcaWb"));
          }
        } else if (isEvidenceLiveMode() && !deepLinkFallbackTried[dlKey]) {
          deepLinkFallbackTried[dlKey] = true;
          liveFetchJson("/api/v1/evidence/rca?case_id=" + encodeURIComponent(rcaCaseTarget), "rca-deeplink").then(function (res) {
            if (!isEvidenceLiveMode() || (res && res.aborted)) return;
            var payload = res && res.ok && res.data && res.data.measurement_state === "measured" ? res.data : null;
            var foundCases = payload && payload.data && Array.isArray(payload.data.cases) ? payload.data.cases : [];
            if (foundCases.length === 0) {
              setPanelDeepLinkNotice("rca", {
                tone: "human",
                text: "요청한 원인 분석 사건(" + rcaCaseTarget + ")을 현재 조회 범위에서 찾을 수 없습니다.",
                actionLabel: "기본 목록 보기",
                onAction: function () { clearAndReloadPanel("rca"); }
              });
              return;
            }
            hydrateRcaFromLive(payload, false);
          });
        } else if (!isEvidenceLiveMode() || livePanelStatus.rca === "measured") {
          setPanelDeepLinkNotice("rca", {
            tone: "human",
            text: "요청한 원인 분석 사건(" + rcaCaseTarget + ")을 현재 조회 범위에서 찾을 수 없습니다.",
            actionLabel: "기본 목록 보기",
            onAction: function () { clearAndReloadPanel("rca"); }
          });
        }
      } else if (panelId === "browser-evidence") {
        var beValLow = value.toLowerCase();
        var beMatch = ARTIFACTS.find(function (a) {
          return a.id === value ||
            String(a.id || "").toLowerCase() === beValLow ||
            String(a.hash || "").toLowerCase() === beValLow ||
            String(a.host || "").toLowerCase() === beValLow;
        });
        if (beMatch) {
          var relaxedBe = false;
          if (
            (beState.retention !== "all" && beMatch.retention !== beState.retention) ||
            (beState.finding !== "all" && beMatch.finding !== beState.finding) ||
            (beState.q.trim() && (beMatch.id + " " + beMatch.host + " " + beMatch.finalHost + " " + beMatch.policy + " " + beMatch.hash).toLowerCase().indexOf(beState.q.trim().toLowerCase()) === -1) ||
            (beState.actor && (String(beMatch.policy || "") + " " + String(beMatch.runtime || "") + " " + String(beMatch.host || "")).toLowerCase().indexOf(beState.actor.toLowerCase()) === -1)
          ) {
            beState.q = "";
            beState.retention = "all";
            beState.finding = "all";
            beState.actor = "";
            var bElQ = document.getElementById("evBeSearch");
            var bElR = document.getElementById("evBeRetention");
            var bElF = document.getElementById("evBeFinding");
            if (bElQ) bElQ.value = "";
            if (bElR) bElR.value = "all";
            if (bElF) bElF.value = "all";
            relaxedBe = true;
          }
          beState.selectedId = beMatch.id;
          renderBrowserEvidence();
          setPanelDeepLinkNotice("browser-evidence", relaxedBe ? {
            tone: "neutral",
            text: "요청한 웹 수집 아티팩트(" + beMatch.id + ")를 표시하기 위해 현재 필터 조건을 자동 완화했습니다."
          } : null);
          var card = Array.prototype.find.call(document.querySelectorAll("#evBeGallery [data-be-id]"), function (el) {
            return el.getAttribute("data-be-id") === beMatch.id;
          });
          if (card && dlKey !== lastAppliedDeepLinkKey) {
            lastAppliedDeepLinkKey = dlKey;
            focusDeepLinkElement(card);
          }
        } else if (isEvidenceLiveMode() && !deepLinkFallbackTried[dlKey] && (beState.q || beState.retention !== "all" || beState.finding !== "all")) {
          deepLinkFallbackTried[dlKey] = true;
          beState.q = "";
          beState.retention = "all";
          beState.finding = "all";
          beState.actor = "";
          hydrateEvidencePanel("browser-evidence");
        } else if (!isEvidenceLiveMode() || livePanelStatus["browser-evidence"] === "measured") {
          setPanelDeepLinkNotice("browser-evidence", {
            tone: "human",
            text: "요청한 웹 수집 아티팩트(" + value + ")를 현재 보관 범위에서 찾을 수 없습니다.",
            actionLabel: "전체 목록 보기",
            onAction: function () { clearAndReloadPanel("browser-evidence"); }
          });
        }
      } else if (panelId === "conversation-search") {
        var cvValLow = value.toLowerCase();
        var cvMatch = CONVERSATIONS.find(function (c) {
          return c.id === value ||
            String(c.id || "").toLowerCase() === cvValLow ||
            String(c.corr || "").toLowerCase() === cvValLow ||
            (c.incident && String(c.incident.id || "").toLowerCase() === cvValLow);
        });
        if (cvMatch) {
          var relaxedCv = false;
          var cvQ = convState.q.trim().toLowerCase();
          var cvHay = (cvMatch.id + " " + cvMatch.title + " " + (cvMatch.incident ? cvMatch.incident.id : "") + " " + (cvMatch.turns || []).map(function (t) { return t.text; }).join(" ")).toLowerCase();
          var hiddenByConvQ = cvQ && (convState.mode === "phrase" ? cvHay.indexOf(cvQ) === -1 : !cvQ.split(/\s+/).every(function (w) { return cvHay.indexOf(w) !== -1; }));
          if (
            hiddenByConvQ ||
            (convState.role !== "all" && cvMatch.roles.indexOf(convState.role) === -1) ||
            convState.actor || convState.status || (convState.severity && convState.severity !== "all")
          ) {
            convState.q = "";
            convState.role = "all";
            convState.actor = "";
            convState.status = "";
            convState.severity = "";
            var cElQ = document.getElementById("evConvSearch");
            var cElR = document.getElementById("evConvRole");
            if (cElQ) cElQ.value = "";
            if (cElR) cElR.value = "all";
            relaxedCv = true;
          }
          convState.selectedId = cvMatch.id;
          renderConversations();
          setPanelDeepLinkNotice("conversation-search", relaxedCv ? {
            tone: "neutral",
            text: "요청한 대화 이력(" + cvMatch.id + ")을 표시하기 위해 현재 검색·필터 조건을 자동 완화했습니다."
          } : null);
          var cvBtn = Array.prototype.find.call(document.querySelectorAll("#evConvList [data-conv-id]"), function (el) {
            return el.getAttribute("data-conv-id") === cvMatch.id;
          });
          if (cvBtn && dlKey !== lastAppliedDeepLinkKey) {
            lastAppliedDeepLinkKey = dlKey;
            focusDeepLinkElement(cvBtn);
          }
        } else if (isEvidenceLiveMode() && !deepLinkFallbackTried[dlKey] && (convState.q || convState.role !== "all")) {
          deepLinkFallbackTried[dlKey] = true;
          convState.q = "";
          convState.role = "all";
          convState.actor = "";
          convState.status = "";
          convState.severity = "";
          hydrateEvidencePanel("conversation-search");
        } else if (!isEvidenceLiveMode() || livePanelStatus["conversation-search"] === "measured") {
          setPanelDeepLinkNotice("conversation-search", {
            tone: "human",
            text: "요청한 대화 이력(" + value + ")을 현재 조회 범위에서 찾을 수 없습니다.",
            actionLabel: "전체 목록 보기",
            onAction: function () { clearAndReloadPanel("conversation-search"); }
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
        } else if (!isEvidenceLiveMode() || livePanelStatus.reports === "measured") {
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
      if (panelId === "browser-evidence") {
        var beParams = [];
        if (beState.retention && beState.retention !== "all") beParams.push("retention=" + encodeURIComponent(beState.retention));
        if (beState.finding && beState.finding !== "all") beParams.push("finding=" + encodeURIComponent(beState.finding));
        if (beState.q && beState.q.trim()) beParams.push("q=" + encodeURIComponent(beState.q.trim()));
        return beParams.length ? ("/api/v1/evidence/browser-evidence?" + beParams.join("&")) : "/api/v1/evidence/browser-evidence";
      }
      if (panelId === "conversation-search") {
        var cvParams = [];
        if (convState.q && convState.q.trim()) cvParams.push("q=" + encodeURIComponent(convState.q.trim()));
        if (convState.mode && convState.mode !== "terms") cvParams.push("mode=" + encodeURIComponent(convState.mode));
        if (convState.role && convState.role !== "all") cvParams.push("role=" + encodeURIComponent(convState.role));
        return cvParams.length ? ("/api/v1/evidence/conversations?" + cvParams.join("&")) : "/api/v1/evidence/conversations";
      }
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
        if (panelId === "browser-evidence") {
          var bItems = Array.isArray(data.items) ? data.items : [];
          var bSum = data.summary || {};
          return String(bSum.total || bItems.length) + "|" + String(bSum.injection_blocked || 0) + "|" + bItems.map(function (it) {
            return String(it.id || it.artifact_id || "") + ":" + String(it.retention || "");
          }).join(",");
        }
        if (panelId === "conversation-search") {
          var cItems = Array.isArray(data.items) ? data.items : (Array.isArray(data.conversations) ? data.conversations : []);
          return cItems.length + "|" + cItems.map(function (it) {
            return String(it.id || it.conversation_id || "") + ":" + String(it.state || it.status_ko || "") + ":" + String(it.attempt_count || 0);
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
      var badge = document.getElementById("evLiveBridgeBadge");
      if (!badge) return;
      var targetPanel = panelId || "audit";
      liveBridgeState.panel = targetPanel;
      if (!isEvidenceLiveMode()) {
        liveBridgeState.measurement_state = "sample";
        setBadge(badge, "human", "Sample 표본 모드");
        badge.setAttribute("data-ut-val", "Sample");
        badge.setAttribute("data-ut-body", "시뮬레이션 표본 데이터를 표시 중입니다. Live 원장 무결성을 대체하지 않습니다.");
        syncStreamingIndicators(false);
        if (lastAppliedMode !== "sample") {
          lastAppliedMode = "sample";
          restoreSampleDatasets();
        } else {
          applyDeepLinkForPanel(targetPanel);
        }
        return;
      }
      if (lastAppliedMode !== "live") {
        var wasSample = lastAppliedMode === "sample";
        lastAppliedMode = "live";
        clearAllPanelsForLive(wasSample);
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
        if ((res && res.aborted) || !isEvidenceLiveMode()) return;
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
                liveBridgeState.integrityAlert = !!(intRes.data && intRes.data.integrity_alert);
                renderLiveBridgeBadge();
              }
            }).catch(function () {});
          }
          stalePanels[targetPanel] = false;
          if (lastPulseAuditSeq > 0) lastSyncedSeqByPanel[targetPanel] = lastPulseAuditSeq;
          badge.setAttribute("data-ut-body", "실시간 운영 이력과 정상 연결되어 있으며 원장 무결성이 유지되고 있습니다.");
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
          else if (targetPanel === "rca") { lastRcaSvgSig = ""; hydrateRcaFromLive(d, !!opts.fromPulse); }
          else if (targetPanel === "browser-evidence") hydrateBrowserFromLive(d, !!opts.fromPulse);
          else if (targetPanel === "conversation-search") hydrateConversationsFromLive(d, !!opts.fromPulse);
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
      if (!isEvidenceLiveMode()) return;
      clearMockScopesForLive();
      liveFetchJson("/api/v1/evidence/summary").then(function (res) {
        if (!isEvidenceLiveMode()) return;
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
        shimmerBorder(document.getElementById("evTraceModeBadge"), 950);
        var activeSpanBtn = document.querySelector("#evTraceRows .ev-wf-row.is-active") || document.querySelector("#evTraceRows .ev-wf-row");
        if (activeSpanBtn) shimmerBg(activeSpanBtn, 950);
      } else if (activePanel === "rca") {
        shimmerBorder(document.getElementById("evRcaStatusBadge"), 950);
        var rcaDonePill = document.getElementById("evRcaStatDone") && document.getElementById("evRcaStatDone").closest(".stat-pill");
        if (rcaDonePill) shimmerBg(rcaDonePill, 950);
      } else if (activePanel === "browser-evidence") {
        shimmerBorder(document.getElementById("evBeBadge"), 950);
        var bePill = document.getElementById("evBeStatTotal") && document.getElementById("evBeStatTotal").closest(".stat-pill");
        if (bePill) shimmerBg(bePill, 950);
      } else if (activePanel === "conversation-search") {
        shimmerBorder(document.getElementById("evConvBadge"), 950);
        var topConv = document.querySelector("#evConvList .wb-item.is-active") || document.querySelector("#evConvList .wb-item");
        if (topConv) shimmerBg(topConv, 950);
      } else if (activePanel === "reports") {
        shimmerBorder(document.getElementById("evRepAvailBadge"), 950);
        var topRepCard = document.querySelector("#evRepScorecards .ev-scorecard") || document.querySelector("#evRepMetrics .ev-report-kpi");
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
      if (!isEvidenceLiveMode() || !payload) return;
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
        badge.setAttribute("data-ut-body", "실시간 동기화 중 · 누적 감사 " + (total !== null ? fmtNum(total) + "건" : "-") + latNote + " · " + evNote);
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
        if (activePanel === "audit" && liveHydrationFlags.audit && !auditLiveMeta.loading) {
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
        } else if (activePanel === "browser-evidence" && liveHydrationFlags.browser) {
          lastPulseFetchAtByPanel["browser-evidence"] = nowMs;
          hydrateEvidencePanel("browser-evidence", undefined, { fromPulse: true });
        } else if (activePanel === "conversation-search" && liveHydrationFlags.conv) {
          lastPulseFetchAtByPanel["conversation-search"] = nowMs;
          hydrateEvidencePanel("conversation-search", undefined, { fromPulse: true });
        } else if (activePanel === "reports" && liveHydrationFlags.reports) {
          lastPulseFetchAtByPanel.reports = nowMs;
          hydrateEvidencePanel("reports", undefined, { fromPulse: true });
        }
      } else if (totalChanged) {
        shimmerPulse(document.getElementById("evAuditKpiAll"), 1200);
      }
    }

    document.addEventListener("visibilitychange", function () {
      if (!document.hidden && deferredPulsePending && isEvidenceLiveMode()) {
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
        if (document.hidden || !isEvidenceLiveMode()) return;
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
          if (!isEvidenceLiveMode()) {
            showToast("현재 Sample 체험 모드입니다. Live 모드에서 실시간 동기화를 재조회할 수 있습니다.");
            return;
          }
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
      if (isEvidenceLiveMode()) {
        if (lastAppliedMode !== "live") {
          var switchedFromSample = lastAppliedMode === "sample";
          lastAppliedMode = "live";
          clearAllPanelsForLive(switchedFromSample);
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
      } else {
        lastAppliedMode = "sample";
        hydrateEvidencePanel(activePid);
        restoreSampleDatasets();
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
        var rc = RCA_CASES[rcaState.caseId] || RCA_CASES[Object.keys(RCA_CASES)[0]];
        var hypList = rc && Array.isArray(rc.competingHypotheses) ? rc.competingHypotheses : [];
        var selHyp = (typeof rcaState.selectedHypIdx === "number" && hypList[rcaState.selectedHypIdx]) ? hypList[rcaState.selectedHypIdx] : null;
        var rn = rc && rc.nodes ? (rc.nodes.find(function (n) { return n.id === rcaState.selectedId; }) || rc.nodes[0]) : null;
        var brTarget = (rc && rc.blastRadius && rc.blastRadius.targetLabel) ? rc.blastRadius.targetLabel : (rn ? rn.title : "미지정");
        if (rc && selHyp) {
          var hypLbl = selHyp.verdictLabel || selHyp.verdict_label || selHyp.verdict || "보류";
          return {
            prompt: "원인 분석 '" + rc.title + "' (사건 ID: " + (rcaState.caseId || "-") + " · 대상: " + brTarget + ")에서 선택된 가설 #" + (rcaState.selectedHypIdx + 1) + " '" + (selHyp.title || "-") + "' (판정: " + hypLbl + ")의 지지 근거와 결여·반증 사유, 권장 추가 관측 순서를 정리해 줘.",
            focusContext: {
              source_domain: "evidence",
              source_panel: "rca",
              entity_kind: "rca_hypothesis",
              entity_id: "rca:" + (rcaState.caseId || "") + ":hyp:" + rcaState.selectedHypIdx,
              display_title: selHyp.title || rc.title,
              raw_reason: selHyp.missingOrRefuting || selHyp.supporting || ""
            }
          };
        }
        if (rc && rn) {
          var rcWhen = rc.openedAt ? safeFormatTimezone(rc.openedAt, "full") : "";
          return {
            prompt: "원인 분석 '" + rc.title + "' (사건 ID: " + (rcaState.caseId || "-") + " · 대상: " + brTarget + (rcWhen ? (" · 시각: " + rcWhen) : "") + ")에서 '" + rn.title + "'(" + rn.role + ")의 실측 인과 근거와 권장 대응 순서를 정리해 줘.",
            focusContext: {
              source_domain: "evidence",
              source_panel: "rca",
              entity_kind: "rca_case",
              entity_id: rcaState.caseId ? ("rca:" + rcaState.caseId) : "",
              display_title: rc.title,
              raw_reason: rn.detail || rc.sub || ""
            }
          };
        }
        return {
          prompt: "현재 원인 분석(RCA) 사건의 검증된 원인과 보류 가설 차이를 설명해 줘.",
          focusContext: { source_domain: "evidence", source_panel: "rca", entity_kind: "rca_case", entity_id: "", display_title: "원인 분석(RCA)", raw_reason: "" }
        };
      }
      if (panel === "browser-evidence") {
        var art = ARTIFACTS.find(function (a) { return a.id === beState.selectedId; }) || ARTIFACTS[0];
        if (art) {
          var artTime = art.capturedAt ? safeFormatTimezone(art.capturedAt, "full") : "";
          return {
            prompt: "웹 수집 기록 '" + art.host + "' (ID: " + art.id + " · 상태: " + art.status + " · 정책: " + art.policy + (artTime ? (" · 수집 시각: " + artTime) : "") + ")의 보안 검증 결과와 주의할 점을 알려 줘.",
            focusContext: {
              source_domain: "evidence",
              source_panel: "browser-evidence",
              entity_kind: "browser_artifact",
              entity_id: "artifact:" + art.id,
              display_title: art.host,
              raw_reason: art.status || ""
            }
          };
        }
        return {
          prompt: "격리 브라우저 웹 수집 보관소의 현재 보안 경계 및 3종 지문 검증 상태를 요약해 줘.",
          focusContext: { source_domain: "evidence", source_panel: "browser-evidence", entity_kind: "browser_artifact", entity_id: "", display_title: "웹 수집 기록", raw_reason: "" }
        };
      }
      if (panel === "conversation-search") {
        var cv = CONVERSATIONS.find(function (c) { return c.id === convState.selectedId; }) || CONVERSATIONS[0];
        if (cv) {
          var cvTime = cv.time ? safeFormatTimezone(cv.time, "full") : "";
          return {
            prompt: "대화 기록 '" + cv.title + "' (세션 ID: " + cv.id + " · 채널: " + cv.channel + " · 상태: " + cv.status + (cvTime ? (" · 시각: " + cvTime) : "") + ")과 연결된 운영 근거 및 후속 확인 사항을 요약해 줘.",
            focusContext: {
              source_domain: "evidence",
              source_panel: "conversation-search",
              entity_kind: "conversation_record",
              entity_id: "conv:" + cv.id,
              display_title: cv.title,
              raw_reason: cv.status || ""
            }
          };
        }
        return {
          prompt: "최근 운영자-에이전트 대화 전달 이력 요약과 주요 근거를 알려 줘.",
          focusContext: { source_domain: "evidence", source_panel: "conversation-search", entity_kind: "conversation_record", entity_id: "", display_title: "대화 이력 검색", raw_reason: "" }
        };
      }
      if (panel === "reports") {
        var rep = REPORTS.find(function (r) { return r.id === repState.selectedId; }) || REPORTS[0];
        if (rep) {
          return {
            prompt: "운영 보고서 '" + rep.title + "' (" + windowLabelKo(repState.win) + " · 범위: " + hzShortSub(repState.scope) + ")의 실측 근거 기반 핵심 리스크와 우선 조치 3가지를 요약해 줘.",
            focusContext: {
              source_domain: "evidence",
              source_panel: "reports",
              entity_kind: "operations_report",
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

    /* Round 2: Rich, live-data-backed right-side drawer drilldown for Trace / RCA / Browser-Evidence KPI pills (pure DOM API) */
    function closeSharedEvidenceDrawer() {
      var closeBtn = document.getElementById("fdaiDrawerClose");
      if (closeBtn) closeBtn.click();
    }

    function buildEvDrawerSection(titleText, metaText) {
      var head = mk("div", { style: { display: "flex", alignItems: "center", justifyContent: "space-between", gap: "8px", marginBottom: "6px" } }, [
        mk("strong", { style: { fontSize: "12.5px", color: "var(--cs-text)" }, text: titleText })
      ]);
      if (metaText) {
        head.appendChild(mk("span", { style: { fontSize: "12px", color: "var(--cs-text-soft)" }, text: metaText }));
      }
      return mk("section", {
        className: "cs-subpanel",
        style: { marginTop: "10px", display: "grid", gap: "6px" }
      }, [head]);
    }

    function enhanceEvidenceStatDrawer(triggerEl) {
      if (!triggerEl) return;
      var bd = document.getElementById("fdaiDrawerBackdrop");
      if (!bd || bd.hidden) return;
      var panelEl = triggerEl.closest ? triggerEl.closest(".panel-view[data-panel-id]") : null;
      var panelId = panelEl ? panelEl.getAttribute("data-panel-id") : "";
      if (panelId !== "trace" && panelId !== "rca" && panelId !== "browser-evidence") return;
      var factsHost = document.getElementById("fdaiDrawerFacts");
      if (!factsHost) return;
      var oldSlot = factsHost.querySelector(".ev-dr-rich");
      if (oldSlot && oldSlot.parentNode) oldSlot.parentNode.removeChild(oldSlot);

      var rich = mk("div", { className: "ev-dr-rich", style: { display: "grid", gap: "8px", marginTop: "8px" } });
      var askBtn = document.getElementById("fdaiDrawerAskChat");
      var drawerTitle = (triggerEl.getAttribute("data-drawer-title") || "").trim();

      if (panelId === "trace") {
        var curCid = traceState.id || "";
        var curTrace = curCid && TRACES[curCid] ? TRACES[curCid] : null;
        var spans = curTrace && Array.isArray(curTrace.spans) ? curTrace.spans : [];
        var maxMs = 0;
        var bnIdx = -1;
        spans.forEach(function (sp, i) {
          var ms = typeof sp.durationMs === "number" ? sp.durationMs : 0;
          if (ms > maxMs) { maxMs = ms; bnIdx = i; }
        });

        var spanSec = buildEvDrawerSection(
          "단계별 소요 시간",
          spans.length > 0 ? (fmtNum(spans.length) + "개 단계 · " + (curTrace.duration || "-")) : "로드된 단계 없음"
        );
        if (spans.length === 0) {
          spanSec.appendChild(mk("div", { className: "cell-muted", style: { fontSize: "12px" }, text: "현재 선택된 실행 추적 단계가 없습니다." }));
        } else {
          spans.slice(0, 8).forEach(function (sp, idx) {
            var durTxt = typeof sp.durationMs === "number" ? safeFormatDurationMs(sp.durationMs) : "미측정";
            var isBn = idx === bnIdx && maxMs > 0 && spans.length > 1;
            var rowBtn = mk("button", {
              type: "button",
              className: "insp-action-item",
              style: { display: "grid", gap: "3px", textAlign: "left", width: "100%" },
              "data-action-surface": "none",
              onClick: function () {
                traceState.spanIdx = idx;
                renderTrace();
                closeSharedEvidenceDrawer();
              }
            }, [
              mk("div", { style: { display: "flex", alignItems: "center", justifyContent: "space-between", gap: "6px" } }, [
                mk("strong", { style: { fontSize: "12.5px" }, text: (sp.name || ((idx + 1) + ". 실행 단계")) + (isBn ? " (가장 오래 걸림)" : "") }),
                mk("span", { className: "ev-num-tabular", style: { fontSize: "12px", color: "var(--cs-text-soft)" }, text: durTxt })
              ]),
              mk("span", { className: "cell-muted", style: { fontSize: "12px" }, text: (sp.stepLabel ? (sp.stepLabel + " · ") : "") + (sp.actor || "시스템") })
            ]);
            spanSec.appendChild(rowBtn);
          });
        }
        var isTraceCountPill = /추적 사건/.test(drawerTitle);
        var isTraceDurationPill = /소요 시간/.test(drawerTitle);
        if (isTraceDurationPill) rich.appendChild(spanSec);

        var availList = Array.isArray(window.__evLiveTraceCorrelations) && window.__evLiveTraceCorrelations.length > 0
          ? window.__evLiveTraceCorrelations
          : Array.prototype.map.call((document.getElementById("evTraceSelector") || { options: [] }).options || [], function (opt) {
              return { correlation_id: opt.value, label: opt.textContent || opt.value, span_count: null };
            }).filter(function (x) { return !!x.correlation_id; });
        if (isTraceCountPill && availList.length > 0) {
          var corrSec = buildEvDrawerSection("최근 추적 사건", "최근 " + fmtNum(Math.min(6, availList.length)) + "건");
          availList.slice(0, 6).forEach(function (item) {
            var itemCid = String(item.correlation_id || "");
            var isCur = itemCid === curCid;
            var lbl = item.target_label_ko || item.label || itemCid;
            var metaRight = (item.started_at ? (safeFormatTimezone(item.started_at, "human") + " · ") : "") + (typeof item.span_count === "number" ? ("단계 " + item.span_count + "개") : (isCur ? "선택됨" : "보기"));
            corrSec.appendChild(mk("button", {
              type: "button",
              className: "insp-action-item",
              style: { display: "flex", alignItems: "center", justifyContent: "space-between", gap: "8px", textAlign: "left", width: "100%" },
              "data-action-surface": "none",
              onClick: function () {
                var selEl = document.getElementById("evTraceSelector");
                if (selEl) selEl.value = itemCid;
                if (isEvidenceLiveMode()) {
                  hydrateEvidencePanel("trace", itemCid);
                } else if (TRACES[itemCid]) {
                  traceState.id = itemCid;
                  traceState.spanIdx = TRACES[itemCid].defaultSpan || 0;
                  renderTrace();
                }
                closeSharedEvidenceDrawer();
              }
            }, [
              mk("span", { style: { fontSize: "12px", fontWeight: isCur ? "600" : "400" } }, [isCur ? mk("span", { text: "● " }) : null, mk("span", { text: lbl })]),
              mk("span", { className: "ev-num-tabular", style: { fontSize: "12px", color: "var(--cs-text-soft)", flexShrink: "0" }, text: metaRight })
            ]));
          });
          rich.appendChild(corrSec);
        }

        var actSec = buildEvDrawerSection("지금 할 일", "");
        actSec.appendChild(mk("div", { style: { display: "flex", flexWrap: "wrap", gap: "6px" } }, [
          mk("button", {
            type: "button",
            className: "cs-btn cs-btn-sm cs-btn-accent",
            "data-action-surface": "navigate",
            onClick: function () {
              closeSharedEvidenceDrawer();
              var activeSp = spans[traceState.spanIdx] || spans[0];
              if (activeSp && activeSp.auditSeq) {
                jumpFromRcaToAudit(curCid, activeSp.auditSeq);
              } else {
                jumpFromRcaToAudit(curCid, null);
              }
            },
            text: "운영 이력에서 이 사건 보기"
          }),
          window.fdaiIsPanelDisabled?.("rca") ? null : mk("button", {
            type: "button",
            className: "cs-btn cs-btn-sm",
            "data-action-surface": "navigate",
            onClick: function () {
              closeSharedEvidenceDrawer();
              openRcaForCorr(curCid);
            },
            text: "원인 분석 보기"
          })
        ]));
        rich.appendChild(actSec);

        if (askBtn) {
          askBtn.dataset.askPrompt = "[감사·이력 · 실행 추적] '" + (curTrace ? curTrace.title : drawerTitle) + "' (" + fmtNum(spans.length) + "개 단계, 총 소요 " + (curTrace ? curTrace.duration : "-") + ")의 병목 구간과 각 에이전트 판단 근거를 요약해 줘.";
        }
      } else if (panelId === "rca") {
        var rcaKeys = Object.keys(RCA_CASES || {});
        var groundedList = [];
        var abstainedList = [];
        rcaKeys.forEach(function (k) {
          var cObj = RCA_CASES[k];
          if (!cObj) return;
          if (cObj.statusRaw === "grounded" || cObj.badgeTone === "live") groundedList.push({ key: k, item: cObj });
          else abstainedList.push({ key: k, item: cObj });
        });

        var isRcaRatePill = /근거 충족률/.test(drawerTitle);
        var isRcaTimePill = /분석 시간/.test(drawerTitle);
        var shownKeys = isRcaRatePill ? groundedList.map(function (g) { return g.key; }) : rcaKeys;
        var listSec = buildEvDrawerSection(
          isRcaRatePill ? "근거가 확인된 사건" : "원인 분석 사건",
          shownKeys.length > 8 ? (fmtNum(shownKeys.length) + "건 중 8건") : (fmtNum(shownKeys.length) + "건")
        );
        if (shownKeys.length === 0) {
          listSec.appendChild(mk("div", { className: "cell-muted", style: { fontSize: "12px" }, text: isRcaRatePill ? "직접 근거가 확인된 사건이 아직 없습니다." : "현재 로드된 원인 분석 사건이 없습니다." }));
        } else {
          shownKeys.slice(0, 8).forEach(function (k) {
            var cObj = RCA_CASES[k];
            var isCur = k === rcaState.caseId;
            var isGnd = cObj.statusRaw === "grounded" || cObj.badgeTone === "live";
            listSec.appendChild(mk("button", {
              type: "button",
              className: "insp-action-item",
              style: { display: "grid", gap: "3px", textAlign: "left", width: "100%" },
              "data-action-surface": "none",
              onClick: function () {
                rcaState.caseId = k;
                rcaState.selectedId = "root";
                rcaState.selectedHypIdx = null;
                var selEl = document.getElementById("evRcaCaseSelect");
                if (selEl) selEl.value = k;
                renderRca();
                closeSharedEvidenceDrawer();
              }
            }, [
              mk("div", { style: { display: "flex", alignItems: "center", justifyContent: "space-between", gap: "6px" } }, [
                mk("strong", { style: { fontSize: "12.5px" } }, [isCur ? mk("span", { text: "● " }) : null, mk("span", { text: cObj.name || cObj.title || k })]),
                mk("span", { style: { fontSize: "12px", color: isGnd ? "var(--sig-live-text)" : "var(--sig-human-text)", flexShrink: "0" }, text: isGnd ? "근거 확인" : "판단 보류" })
              ]),
              mk("span", { className: "cell-muted", style: { fontSize: "12px" }, text: k + (cObj.targetName ? (" · " + cObj.targetName) : "") })
            ]));
          });
        }
        if (!isRcaTimePill) rich.appendChild(listSec);

        var curCase = RCA_CASES[rcaState.caseId] || (rcaKeys[0] ? RCA_CASES[rcaKeys[0]] : null);
        var rcaActSec = buildEvDrawerSection("지금 할 일", "");
        rcaActSec.appendChild(mk("div", { style: { display: "flex", flexWrap: "wrap", gap: "6px" } }, [
          mk("button", {
            type: "button",
            className: "cs-btn cs-btn-sm cs-btn-accent",
            "data-action-surface": "navigate",
            onClick: function () {
              closeSharedEvidenceDrawer();
              jumpFromRcaToAudit(curCase ? curCase.corr : "", null);
            },
            text: "선택한 사건의 운영 이력 보기"
          }),
          mk("button", {
            type: "button",
            className: "cs-btn cs-btn-sm",
            "data-action-surface": "navigate",
            onClick: function () {
              closeSharedEvidenceDrawer();
              var cid = curCase ? curCase.corr : "";
              jumpToTab("trace", cid ? { itemId: "trace:" + cid } : {});
              if (cid && isEvidenceLiveMode()) hydrateEvidencePanel("trace", cid);
            },
            text: "실행 추적 열기"
          })
        ]));
        rich.appendChild(rcaActSec);

        if (askBtn) {
          askBtn.dataset.askPrompt = "[감사·이력 · 원인 분석(RCA)] 전체 " + fmtNum(rcaKeys.length) + "건(근거 확인 " + fmtNum(groundedList.length) + "건, 판단 보류 " + fmtNum(abstainedList.length) + "건) 중 현재 사건('" + (curCase ? curCase.title : drawerTitle) + "')의 핵심 가설과 추가 확인 포인트를 정리해 줘.";
        }
      } else if (panelId === "browser-evidence") {
        var beSec = buildEvDrawerSection("보관된 수집 자료", fmtNum(ARTIFACTS.length) + "건");
        if (ARTIFACTS.length === 0) {
          beSec.appendChild(mk("div", { className: "cell-muted", style: { fontSize: "12px" }, text: "보관된 수집 자료가 없습니다. 웹 수집이 실행되면 접속한 주소와 검증 결과가 여기에 표시됩니다." }));
        } else {
          ARTIFACTS.slice(0, 6).forEach(function (art) {
            beSec.appendChild(mk("button", {
              type: "button",
              className: "insp-action-item",
              style: { display: "grid", gap: "3px", textAlign: "left", width: "100%" },
              "data-action-surface": "none",
              onClick: function () {
                beState.selectedId = art.id;
                renderBrowserEvidence();
                closeSharedEvidenceDrawer();
              }
            }, [
              mk("strong", { style: { fontSize: "12.5px" }, text: art.host || art.id }),
              mk("span", { className: "cell-muted", style: { fontSize: "12px" }, text: (art.status || "검증됨") + " · " + (art.retentionLabel || "") })
            ]));
          });
        }
        if (/보관 수집 자료/.test(drawerTitle)) rich.appendChild(beSec);

        var beActSec = buildEvDrawerSection("지금 할 일", "");
        beActSec.appendChild(mk("div", { style: { display: "flex", flexWrap: "wrap", gap: "6px" } }, [
          mk("button", {
            type: "button",
            className: "cs-btn cs-btn-sm cs-btn-accent",
            "data-action-surface": "navigate",
            onClick: function () {
              closeSharedEvidenceDrawer();
              jumpToTab("audit");
            },
            text: "관련 운영 이력 보기"
          })
        ]));
        rich.appendChild(beActSec);
      }

      if (rich.childNodes.length > 0) {
        // Raw reference IDs stay last, below the readable sections.
        factsHost.insertBefore(rich, factsHost.querySelector(":scope > details.drawer-tech-details"));
      }
    }

    document.addEventListener("click", function (ev) {
      if (!(ev.target instanceof Element)) return;
      var trigger = ev.target.closest(".panel-view[data-panel-id] [data-drawer-title]");
      if (!trigger) return;
      window.requestAnimationFrame(function () { enhanceEvidenceStatDrawer(trigger); });
    });
    document.addEventListener("keydown", function (ev) {
      if (ev.key !== "Enter" && ev.key !== " ") return;
      if (!(ev.target instanceof Element)) return;
      var trigger = ev.target.closest(".panel-view[data-panel-id] [data-drawer-title]");
      if (!trigger || trigger.tagName === "BUTTON" || trigger.tagName === "A") return;
      window.requestAnimationFrame(function () { enhanceEvidenceStatDrawer(trigger); });
    });

    var lastObservedPanel = null;
    window.addEventListener("DOMContentLoaded", function () {
      var initialPanel = activeEvidencePanelId();
      lastObservedPanel = initialPanel;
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
          lastRcaSvgSig = "";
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
        lastRcaSvgSig = "";
        lastReportChartsSig = "";
        var filtersChanged = applyUrlQueryFiltersForPanel(active);
        var spNow = getEvidenceUrlParams();
        var dlTrace = active === "trace"
          ? (parseDeepLinkItem("trace", getUrlSelectedItem()) || (spNow.get("corr") || spNow.get("correlation_id") || "").trim())
          : "";
        var flagKey = active === "browser-evidence" ? "browser" : (active === "conversation-search" ? "conv" : active);
        var needsServerReload = isEvidenceLiveMode() && (
          !liveHydrationFlags[flagKey] ||
          (active === "trace" && dlTrace && dlTrace !== traceState.id) ||
          (filtersChanged && (active === "audit" || active === "browser-evidence" || active === "conversation-search" || active === "reports"))
        );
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
      window.addEventListener("fdai:data-mode-change", function () {
        lastObservedPanel = null;
        lastPulseTick = -1;
        lastHydrateKey = "";
        lastAppliedMode = null;
        setTimeout(hydrateEvidenceLive, 60);
      });
      window.addEventListener("fdai:locale-change", function () {
        lastTraceRenderSig = "";
        lastRcaSvgSig = "";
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
          if (el.id === "evBeRelTime") {
            el.textContent = rel === "미측정" ? evTr("신선도 미측정") : (evTr("수집 신선도: ") + evTr(rel));
          } else if (el.id === "evTraceHeadTime") {
            el.textContent = safeFormatTimezone(iso, "full") + " (" + rel + ")";
          }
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
        lastRcaSvgSig = "";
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
            if (isEvidenceLiveMode()) hydrateEvidencePanel("reports");
            else renderReports();
          } else if (active === "audit") {
            var scopeQ = (v && v !== "all" && v.indexOf("scope-") !== 0) ? v : "";
            var auditSearchEl = document.getElementById("evAuditSearch");
            if (auditSearchEl && (scopeQ || auditState.q)) {
              auditState.q = scopeQ;
              auditSearchEl.value = scopeQ;
              syncEvidenceUrlParams({ q: scopeQ || null });
              renderAuditList();
              if (isEvidenceLiveMode()) fetchLiveAudit({ append: false });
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
        if (e.target.closest("[data-data-mode]")) {
          lastObservedPanel = null;
          lastPulseTick = -1;
          lastHydrateKey = "";
          lastAppliedMode = null;
          setTimeout(hydrateEvidenceLive, 60);
        }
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
