      function jumpFromRcaToAudit(corr, auditSeq) {
        if (auditSeq) {
          resetAuditFilters(true);
          auditState.selectedSeq = auditSeq;
          setAuditDrawerOpen(true);
          jumpToTab("audit", { itemId: "audit:" + auditSeq });
          applyDeepLinkForPanel("audit", "audit:" + auditSeq);
          return;
        }
        resetAuditFilters(true);
        if (corr) {
          auditState.corr = corr;
          fetchLiveAudit({ append: false, correlationId: corr });
          showToast("해당 원인 분석 사건의 연관 운영 이력을 필터링했습니다.");
        }
        jumpToTab("audit");
      }

      var inspSumHost = document.getElementById("evRcaInspectorSummary");
      if (inspSumHost) {
        var hListInsp = Array.isArray(c.competingHypotheses) ? c.competingHypotheses : [];
        var pickedHyp = (typeof rcaState.selectedHypIdx === "number" && hListInsp[rcaState.selectedHypIdx])
          ? hListInsp[rcaState.selectedHypIdx]
          : null;
        var brInsp = c.blastRadius || null;
        var itemName = c.name || String(c.title || pickKey).replace(pickKey + " · ", "");
        var inspKv = function (label, value) {
          return mk("div", { className: "drawer-kv-cell insp-kv" }, [
            mk("dt", { text: label }),
            mk("dd", { className: "insp-kv-wrap", "data-ut-tip": value, text: value })
          ]);
        };
        var pickedTone = pickedHyp ? (pickedHyp.verdict === "adopted" ? "live" : (pickedHyp.verdict === "refuted" ? "neutral" : "human")) : (c.badgeTone || "neutral");
        var pickedLabel = pickedHyp ? (pickedHyp.verdictLabel || pickedHyp.verdict_label || "판단 보류") : (c.badgeLabel || "확인 중");
        var inspFacts = pickedHyp
          ? [
            inspKv("근거", pickedHyp.supporting || "기록되지 않음"),
            inspKv(pickedHyp.verdict === "refuted" ? "원인에서 뺀 이유" : (pickedHyp.verdict === "adopted" ? "확인 방법" : "부족한 근거"), pickedHyp.missingOrRefuting || pickedHyp.missing_or_refuting || "기록되지 않음")
          ]
          : [
            brInsp && brInsp.targetLabel ? inspKv("대상", brInsp.targetLabel) : null,
            c.severityLabel ? inspKv("심각도", c.severityLabel) : null,
            c.openedAt ? inspKv("처음 기록된 시각", safeFormatTimezone(c.openedAt, "full")) : null,
            brInsp && typeof brInsp.directAffectedCount === "number" ? inspKv("영향 범위", fmtNum(brInsp.directAffectedCount) + "개 리소스") : null
          ].filter(Boolean);
        inspSumHost.replaceChildren(
          mk("div", { className: "ev-rca-insp-head" }, [
            mk("span", { className: "insp-title", text: pickedHyp ? "선택한 가설" : "요약" }),
            makeStatusInlineEl(pickedTone, pickedLabel)
          ]),
          mk("div", { className: "ev-rca-insp-title", text: pickedHyp ? (pickedHyp.title || itemName) : itemName }),
          pickedHyp ? mk("span", { hidden: true }) : mk("p", { className: "ev-rca-insp-text", text: c.summaryText || (c.nodes && c.nodes[0] && c.nodes[0].detail) || c.sub || "" }),
          mk("dl", { className: "drawer-kv-grid ev-rca-insp-kv" }, inspFacts)
        );
        inspSumHost.setAttribute("data-rca-active-case", pickKey);
        inspSumHost.setAttribute("data-rca-active-hyp", pickedHyp ? String(rcaState.selectedHypIdx) : "case");
        evNameInspector(document.getElementById("evRcaInspector"), itemName + " · 원인 분석");
      }
      var trackHost = document.getElementById("evRcaTracking");
      if (trackHost) {
        var tracking = evTrackingDetails([
          ["사건 ID", pickKey],
          ["장애 ID", c.incidentId],
          ["사건 추적 번호", c.corr],
          ["규칙 ID", c.ruleId]
        ]);
        trackHost.replaceChildren.apply(trackHost, tracking ? [tracking] : []);
      }

      var citeHost = document.getElementById("evRcaCitations");
      var citeItems = Array.isArray(c.citations) ? c.citations : [];
      if (citeItems.length === 0) {
        citeHost.replaceChildren(mk("div", { className: "ev-empty-box" }, [mk("span", { text: "이 사건에 연결된 근거 기록이 아직 없습니다." })]));
      } else {
        citeHost.replaceChildren.apply(
          citeHost,
          citeItems.map(function (ci) {
            var isHref = !!ci.href;
            var destUrl = isHref
              ? safeInternalHref(ci.href)
              : (ci.tab === "trace" && c.corr
                ? buildPanelItemUrl("trace", "trace:" + c.corr)
                : (ci.tab === "audit" && ci.auditSeq
                  ? buildPanelItemUrl("audit", "audit:" + ci.auditSeq)
                  : (ci.tab === "audit" && c.corr
                    ? buildPanelItemUrl("audit", "", { corr: c.corr })
                    : buildPanelItemUrl(ci.tab || "audit", ""))));
            var tagTxt = ci.sourceTag || ci.source_tag || (ci.tab === "trace" ? "실행 추적" : (ci.tab === "audit" ? "운영 이력" : "온톨로지"));
            var tsTxt = ci.timestamp ? hzLocalClock(ci.timestamp) : "→";
            var cardChildren = [
              mk("div", { className: "ev-rca-cite-top" }, [
                mk("span", { text: tagTxt }),
                mk("span", { text: tsTxt })
              ]),
              mk("div", { className: "ev-rca-cite-title insp-kv-wrap", "data-ut-tip": ci.title || ci.label || "근거 항목", text: ci.title || ci.label || "근거 항목" })
            ];
            if (ci.summary) {
              cardChildren.push(mk("div", { className: "ev-rca-cite-sub insp-kv-wrap", "data-ut-tip": ci.summary, text: ci.summary }));
            }
            return mk("a", {
              className: "ev-rca-cite-card",
              href: destUrl,
              "data-rca-cite-tab": isHref ? null : (ci.tab || "audit"),
              onClick: isHref ? null : function (ev) {
                ev.preventDefault();
                if (ci.tab === "trace" && c.corr) {
                  jumpToTab("trace", { itemId: "trace:" + c.corr });
                  hydrateEvidencePanel("trace", c.corr);
                  return;
                }
                if (ci.tab === "audit") {
                  jumpFromRcaToAudit(c.corr, ci.auditSeq || ci.audit_seq);
                  return;
                }
                jumpToTab(ci.tab || "audit");
              }
            }, cardChildren);
          })
        );
      }

      var rcaNoteEl = document.getElementById("evRcaActionNote");
      if (rcaNoteEl) {
        var noteTxt = String(c.actionNote || "").trim();
        var isGenericNote = !noteTxt || /읽기 전용 원인 분석/.test(noteTxt);
        rcaNoteEl.hidden = isGenericNote;
        rcaNoteEl.textContent = isGenericNote ? "" : noteTxt;
      }
      var linkedHilHost = document.getElementById("evRcaLinkedHil");
      if (linkedHilHost) {
        var hilList = Array.isArray(c.linkedHil) ? c.linkedHil : [];
        if (hilList.length > 0 && c.statusRaw === "grounded") {
          linkedHilHost.replaceChildren.apply(
            linkedHilHost,
            hilList.slice(0, 2).map(function (hl) {
              return mk("div", { className: "ev-rca-hil-row" }, [
                mk("div", { style: { display: "flex", justifyContent: "space-between", gap: "6px" } }, [
                  mk("strong", { text: hl.ruleLabelKo || hl.rule_label_ko || "승인 대기 정책" }),
                  makeStatusInlineEl("human", hl.severityKo || hl.severity_ko || "승인 대기")
                ]),
                mk("span", { className: "cell-muted", text: (hl.actionLabelKo || hl.action_label_ko || "권장 조치") + (hl.target ? (" · " + hl.target) : "") })
              ]);
            })
          );
        } else {
          linkedHilHost.replaceChildren();
        }
      }

      var actHost = document.getElementById("evRcaActions");
      var effectiveRcaActions = Array.isArray(c.actions) ? c.actions.slice() : [];
      var hasIncLink = effectiveRcaActions.some(function (ac) { return ac && ac.href && String(ac.href).indexOf("/operations/incidents") !== -1; });
      if (!hasIncLink && (c.incidentId || c.corr)) {
        var incDest = c.incidentId
          ? buildPanelItemUrl("incidents", "incident:" + c.incidentId)
          : ("/operations/incidents?q=" + encodeURIComponent(c.corr || rcaState.caseId || ""));
        effectiveRcaActions.unshift({ label: "관련 장애 대응 화면 보기", href: incDest });
      }
      var hasAuditLink = effectiveRcaActions.some(function (ac) { return ac && ac.tab === "audit"; });
      if (!hasAuditLink) {
        effectiveRcaActions.push({ label: "이 사건의 운영 이력 보기", tab: "audit" });
      }
      var hasTraceLink = effectiveRcaActions.some(function (ac) { return ac && ac.tab === "trace"; });
      if (!hasTraceLink && c.corr) {
        effectiveRcaActions.push({ label: "연관 실행 추적(Trace) 열기", tab: "trace" });
      }
      actHost.replaceChildren.apply(
        actHost,
        effectiveRcaActions.slice(0, 3).map(function (ac) {
          if (ac.href) {
            return mk("a", { className: "insp-action-item", "data-action-surface": "navigate", href: safeInternalHref(ac.href) }, [
              mk("span", { text: ac.label })
            ]);
          }
          if (ac.chat) {
            return mk("button", { type: "button", className: "insp-action-item", "data-open-chat-context": "", "data-action-surface": "chat" }, [
              mk("span", { text: ac.label })
            ]);
          }
          var actSurface = (ac.tab === "audit" && (ac.auditSeq || ac.audit_seq)) ? "sidebar" : "navigate";
          return mk("button", {
            type: "button",
            className: "insp-action-item",
            "data-action-surface": actSurface,
            "data-rca-act-tab": ac.tab,
            onClick: function () {
              if (ac.tab === "audit") {
                jumpFromRcaToAudit(c.corr, ac.auditSeq || ac.audit_seq || null);
              } else if (ac.tab === "trace" && c.corr) {
                jumpToTab("trace", { itemId: "trace:" + c.corr });
                syncEvidenceUrlParams({ corr: c.corr });
                hydrateEvidencePanel("trace", c.corr);
              } else {
                jumpToTab(ac.tab);
              }
            }
          }, [
            mk("span", { text: ac.label })
          ]);
        })
      );

      var abstainedChildren = [
        mk("strong", { text: c.abstainedTitle }),
        mk("span", { text: c.abstainedBody })
      ];
      if (Array.isArray(c.additionalChecks) && c.additionalChecks.length > 0) {
        abstainedChildren.push(
          mk("ul", { className: "ev-rca-checklist" }, c.additionalChecks.map(function (chk) {
            return mk("li", { text: chk });
          }))
        );
      }
      document.getElementById("evRcaAbstained").replaceChildren.apply(
        document.getElementById("evRcaAbstained"),
        abstainedChildren
      );
    }

    document.getElementById("evRcaCaseSelect").addEventListener("change", function (e) {
      rcaState.caseId = e.target.value;
      rcaState.selectedId = "root";
      rcaState.selectedHypIdx = null;
      if (rcaState.caseId) {
        setUrlSelectedItem("rca:" + rcaState.caseId);
        syncEvidenceUrlParams({ node: null });
        safePushActivity({ panel: "rca", action: "rca.case_selected", title: rcaState.caseId });
      }
      renderRca();
    });
    var rcaSearchEl = document.getElementById("evRcaCaseSearch");
    if (rcaSearchEl) {
      var onRcaSearchDebounced = debounce(function () {
        syncEvidenceUrlParams({ q: rcaState.q.trim() || null });
        renderRca();
      }, 180);
      rcaSearchEl.addEventListener("input", function (e) {
        rcaState.q = e.target.value;
        onRcaSearchDebounced();
      });
      rcaSearchEl.addEventListener("keydown", function (e) {
        if (e.key === "Enter") {
          e.preventDefault();
          rcaState.q = e.target.value;
          syncEvidenceUrlParams({ q: rcaState.q.trim() || null });
          renderRca();
        }
      });
    }
    document.querySelectorAll("#evRcaCaseChips [data-rca-filter]").forEach(function (chip) {
      chip.addEventListener("click", function () {
        rcaState.filter = chip.getAttribute("data-rca-filter") || "all";
        syncEvidenceUrlParams({ filter: rcaState.filter === "all" ? null : rcaState.filter });
        renderRca();
      });
    });
    document.getElementById("evRcaCopyLink").addEventListener("click", function () {
      copyPanelItemLink("rca", rcaState.caseId ? ("rca:" + rcaState.caseId) : "", "원인 분석", this);
    });
    var rcaAddChecklistBtn = document.getElementById("evRcaAddChecklist");
    if (rcaAddChecklistBtn) {
      rcaAddChecklistBtn.addEventListener("click", function () {
        var c = RCA_CASES[rcaState.caseId];
        if (!c) { showToast("체크리스트에 추가할 원인 분석 사건이 없습니다."); return; }
        var extraCheck = (Array.isArray(c.additionalChecks) && c.additionalChecks.length > 0)
          ? (" · 추가 점검: " + c.additionalChecks[0])
          : "";
        safeAddChecklistItem(
          "RCA 후속 조치 · " + (c.title || rcaState.caseId),
          "판정: " + (c.badgeLabel || "-") + " · 상관 ID: " + (c.corr || "-") + extraCheck,
          { panel: "rca", case_id: rcaState.caseId, correlation_id: c.corr || null },
          this
        );
      });
    }
    function mdTableCell(val) {
      return String(val == null ? "" : val)
        .replace(/[\x00-\x1f\x7f]/g, " ")
        .replace(/\r?\n/g, " ")
        .replace(/\|/g, "\\|")
        .replace(/</g, "&lt;")
        .replace(/>/g, "&gt;")
        .trim();
    }

    function computeRcaPostmortemHash(bodyText) {
      if (window.crypto && window.crypto.subtle && typeof TextEncoder === "function") {
        try {
          var bytes = new TextEncoder().encode(String(bodyText || ""));
          return window.crypto.subtle.digest("SHA-256", bytes).then(function (buf) {
            return "sha256:" + Array.prototype.map.call(new Uint8Array(buf), function (b) {
              return b.toString(16).padStart(2, "0");
            }).join("");
          }).catch(function (_e) { window.__fdaiReportDiag?.("evidence", _e); return "미계산 (WebCrypto 제한)"; });
        } catch (_e) { window.__fdaiReportDiag?.("evidence", _e); }
      }
      return Promise.resolve("미계산 (보안 컨텍스트 필요)");
    }

    function buildRcaMarkdownSummary(c) {
      var boundary = currentExportBoundaryMeta();
      var bodyLines = [
        "# " + mdTableCell(evTr(c.title || rcaState.caseId)),
        "- Case ID: " + mdTableCell(rcaState.caseId),
        "- Correlation ID: " + mdTableCell(c.corr || "-"),
        "- Verdict: " + mdTableCell(evTr(c.badgeLabel || "")),
        "- Data Mode: " + mdTableCell(boundary.export_mode),
        "- Exported At (UTC): " + mdTableCell(boundary.exported_at),
        "- Read-Only RCA Postmortem Draft (execution_authority=false)",
        "",
        evTr("## 1. 핵심 요약"),
        mdTableCell(evTr(c.sub || "")),
        "",
        evTr("## 2. 인과 검증 4대 게이트"),
        "| Gate | Status | Detail |",
        "|---|---|---|"
      ];
      (c.causalGates || []).forEach(function (g) {
        bodyLines.push("| " + mdTableCell(evTr(g.label)) + " | " + mdTableCell(g.status) + " | " + mdTableCell(evTr(g.detail || "")) + " |");
      });
      bodyLines.push("", evTr("## 3. 인과 사슬"), "");
      (c.nodes || []).forEach(function (n, i) {
        bodyLines.push((i + 1) + ". **" + mdTableCell(evTr(n.role)) + ": " + mdTableCell(evTr(n.title)) + "** (" + mdTableCell(evTr(n.sub || "")) + "): " + mdTableCell(evTr(n.detail || "")));
      });
      bodyLines.push("", evTr("## 4. T0 기준 사건 타임라인"), "");
      (c.timelineEvents || []).forEach(function (ev) {
        bodyLines.push("- [" + mdTableCell(evTr(ev.offset || "T0")) + "] " + mdTableCell(evTr(ev.title || "")) + " (" + mdTableCell(evTr(ev.source || "")) + ")");
      });
      return bodyLines.join("\n");
    }

    var rcaCopyMdBtn = document.getElementById("evRcaCopyMd");
    if (rcaCopyMdBtn) {
      rcaCopyMdBtn.addEventListener("click", function () {
        var c = RCA_CASES[rcaState.caseId];
        if (!c) { showToast("복사할 원인 분석 사건이 없습니다."); return; }
        safeCopyText(buildRcaMarkdownSummary(c), "원인 분석 요약 마크다운을 클립보드에 복사했습니다.", this);
        safePushActivity({ panel: "rca", action: "rca.copy_markdown", title: c.title || rcaState.caseId });
      });
    }

    var rcaExportMdBtn = document.getElementById("evRcaExportMd");
    if (rcaExportMdBtn) {
      rcaExportMdBtn.addEventListener("click", function () {
        var btn = this;
        var c = RCA_CASES[rcaState.caseId];
        if (!c) { showToast("내보낼 원인 분석 사건이 없습니다."); return; }
        var bodyLines = buildRcaMarkdownSummary(c).split("\n");
        bodyLines.push("", evTr("## 5. 다중 가설 비교"), "| Verdict | Hypothesis | Supporting | Missing / Refuting |", "|---|---|---|---|");
        (c.competingHypotheses || []).forEach(function (h) {
          bodyLines.push("| " + mdTableCell(evTr(h.verdictLabel || h.verdict_label || "")) + " | " + mdTableCell(evTr(h.title || "")) + " | " + mdTableCell(evTr(h.supporting || "")) + " | " + mdTableCell(evTr(h.missingOrRefuting || h.missing_or_refuting || "")) + " |");
        });
        bodyLines.push("", evTr("## 6. 제외된 비인과 이벤트 (상관 ≠ 인과)"), "");
        (c.excluded || []).forEach(function (ex) {
          bodyLines.push("- " + mdTableCell(evTr(ex.title || "")) + ": " + mdTableCell(evTr(ex.reason || "")));
        });
        bodyLines.push("", evTr("## 7. 보류 가설 및 안전 경계"), "- " + mdTableCell(evTr(c.abstainedTitle || "")) + ": " + mdTableCell(evTr(c.abstainedBody || "")));
        var rawDoc = bodyLines.join("\n") + "\n";
        computeRcaPostmortemHash(rawDoc).then(function (digest) {
          var finalDoc = rawDoc + "\n---\n- Content Integrity (SHA-256): `" + digest + "`\n";
          var safeCase = String(rcaState.caseId || "case").replace(/[^A-Za-z0-9._-]/g, "-");
          var fname = "fdai-rca-" + safeCase + "-postmortem-" + formatLocalIsoDate() + ".md";
          downloadText(fname, finalDoc, "text/markdown;charset=utf-8", "RCA Postmortem(" + fname + ")을 내보냈습니다.");
          flashButtonFeedback(btn, "저장됨 ✓", 1600);
        });
      });
    }
    document.getElementById("evRcaToggleExcluded").addEventListener("click", function () {
      rcaState.showExcluded = !rcaState.showExcluded;
      syncEvidenceUrlParams({ excluded: rcaState.showExcluded ? null : "0" });
      renderRca();
    });

    var ARTIFACTS = [];
    var beState = { selectedId: "", q: "", retention: "all", finding: "all", actor: "" };

    function resetBrowserFilters() {
      beState.q = "";
      beState.retention = "all";
      beState.finding = "all";
      beState.actor = "";
      setPanelDeepLinkNotice("browser-evidence", null);
      document.getElementById("evBeSearch").value = "";
      document.getElementById("evBeRetention").value = "all";
      document.getElementById("evBeFinding").value = "all";
      syncEvidenceUrlParams({ q: null, retention: null, finding: null, status: null, severity: null, actor: null });
      renderBrowserEvidence();
      hydrateEvidencePanel("browser-evidence");
      flashButtonFeedback(document.getElementById("evBeReset"), "초기화됨 ✓", 1300);
      showToast("웹 수집 기록 필터를 초기화했습니다.");
    }

    function syncBrowserFilterControls(visibleCount) {
      var countEl = document.getElementById("evBeCount");
      if (countEl) {
        countEl.textContent = "표시 " + visibleCount + " / 실측 " + ARTIFACTS.length + "건";
      }
      var resetBtn = document.getElementById("evBeReset");
      if (resetBtn) {
        var activeFilters = (beState.q.trim() ? 1 : 0) + (beState.retention !== "all" ? 1 : 0) + (beState.finding !== "all" ? 1 : 0) + ((beState.actor || "").trim() ? 1 : 0);
        resetBtn.disabled = activeFilters === 0;
        resetBtn.classList.toggle("aud-reset-active", activeFilters > 0);
      }
    }

    function renderBrowserEmpty(titleText, subText, badgeText, emptyBoxText, showReset, isLiveZero) {
      syncBrowserFilterControls(0);
      var gal = document.getElementById("evBeGallery");
      var boxChildren = [mk("span", { text: emptyBoxText })];
      if (showReset) {
        boxChildren.push(mk("button", {
          type: "button",
          className: "cs-btn cs-btn-sm",
          id: "evBeEmptyReset",
          "data-action-surface": "none",
          text: "필터 초기화",
          onClick: resetBrowserFilters
        }));
      }
      gal.replaceChildren(mk("div", { className: "ev-empty-box", style: { gridColumn: "1/-1" } }, boxChildren));
      document.getElementById("evBeTitle").textContent = titleText;
      document.getElementById("evBeSub").textContent = subText;
      setBadge(document.getElementById("evBeBadge"), isLiveZero ? "live" : "neutral", badgeText);

      var emptyUnified = document.getElementById("evBeEmptyUnified");
      var detailBody = document.getElementById("evBeDetailBody");
      var withheldStrip = document.getElementById("evBeWithheldStrip");
      if (detailBody) detailBody.hidden = true;
      if (withheldStrip) withheldStrip.hidden = true;
      if (emptyUnified) {
        emptyUnified.hidden = false;
        var actions = [];
        if (showReset) {
          actions.push(mk("button", {
            type: "button",
            className: "cs-btn cs-btn-sm cs-btn-accent",
            "data-action-surface": "none",
            text: "필터 초기화",
            onClick: resetBrowserFilters
          }));
        }
        if (livePanelStatus["browser-evidence"] === "not-measured") {
          actions.push(mk("button", {
            type: "button",
            className: "cs-btn cs-btn-sm cs-btn-accent",
            "data-action-surface": "none",
            text: "다시 시도",
            onClick: function () { hydrateEvidencePanel("browser-evidence"); }
          }));
        }
        var emptyNodes = [
          mk("div", { className: "cs-empty-state-head" }, [
            mk("h4", { className: "cs-empty-state-title", text: isLiveZero ? "격리 브라우저 수집 0건 · 안전 경계 활성" : titleText }),
            makeBadgeEl(isLiveZero ? "live" : "neutral", isLiveZero ? "원시 HTML·스크립트 차단 활성" : badgeText)
          ]),
          mk("p", {
            className: "cs-empty-state-desc",
            text: isLiveZero
              ? "현재 운영 환경에 저장된 외부 웹 수집 자료가 없습니다. 외부 웹 수집이 실행되면 원문 HTML·스크립트 실행을 차단하고 민감정보 마스킹 후 3종 지문(스크린샷·텍스트·화면 구조)과 법적 보류 정책을 자동 기록합니다."
              : subText
          })
        ];
        if (actions.length > 0) {
          emptyNodes.push(mk("div", { className: "cs-empty-state-actions" }, actions));
        }
        emptyUnified.replaceChildren.apply(emptyUnified, emptyNodes);
      }
    }

    function renderBrowserEvidence() {
      if (livePanelStatus["browser-evidence"] === "loading") {
        setPanelBusy("browser-evidence", true);
        renderBrowserEmpty(
          "웹 수집 기록 불러오는 중...",
          "격리 브라우저 수집 보관소에서 수집 자료를 조회하고 있습니다.",
          "실측 조회 중",
          "실시간 웹 수집 기록을 불러오는 중입니다...",
          false,
          false
        );
        return;
      }
      setPanelBusy("browser-evidence", false);
      if (livePanelStatus["browser-evidence"] === "not-measured") {
        var rTxt = livePanelReason["browser-evidence"] || "실시간 원천에 연결되지 않았습니다.";
        renderBrowserEmpty(
          "웹 수집 기록 미측정",
          "현재 실시간 웹 수집 보관소에 연결할 수 없어 값을 표시하지 않습니다 (" + rTxt + ").",
          "미측정",
          "미측정: 실시간 웹 수집 원천에 연결되지 않았습니다 (" + rTxt + ").",
          false,
          false
        );
        return;
      }
      var q = beState.q.trim().toLowerCase();
      var beActorQ = (beState.actor || "").trim().toLowerCase();
      var hasBeFilter = !!(q || beState.retention !== "all" || beState.finding !== "all" || beActorQ);
      var list = ARTIFACTS.filter(function (a) {
        if (beState.retention !== "all" && a.retention !== beState.retention) return false;
        if (beState.finding !== "all" && a.finding !== beState.finding) return false;
        if (beActorQ && (String(a.policy || "") + " " + String(a.runtime || "") + " " + String(a.host || "")).toLowerCase().indexOf(beActorQ) === -1) return false;
        if (q && (a.id + " " + a.host + " " + a.finalHost + " " + a.policy + " " + a.hash).toLowerCase().indexOf(q) === -1) return false;
        return true;
      });
      if (list.length === 0) {
        var isLiveEmpty = ARTIFACTS.length === 0 && !hasBeFilter;
        renderBrowserEmpty(
          isLiveEmpty ? "저장된 웹 수집 자료 없음 (0건 · 실측)" : "조건에 맞는 웹 수집 기록 없음",
          isLiveEmpty
            ? "현재 웹 수집 보관소에 저장된 수집 자료가 없습니다. 외부 웹 수집이 발생하면 3종 검증 지문이 자동 기록됩니다."
            : "필터를 초기화하거나 다른 검색 조건을 입력해 수집 자료를 선택하세요.",
          isLiveEmpty ? "안전 경계 활성 · 0건" : "일치 항목 없음",
          isLiveEmpty
            ? "실시간 조회 완료 · 보관 자료 0건"
            : "조건에 맞는 웹 수집 기록이 없습니다.",
          hasBeFilter,
          isLiveEmpty
        );
        return;
      }
      syncBrowserFilterControls(list.length);
      var emptyUnified = document.getElementById("evBeEmptyUnified");
      var detailBody = document.getElementById("evBeDetailBody");
      var withheldStrip = document.getElementById("evBeWithheldStrip");
      if (emptyUnified) emptyUnified.hidden = true;
      if (detailBody) detailBody.hidden = false;
      if (withheldStrip) withheldStrip.hidden = false;

      if (!list.some(function (a) { return a.id === beState.selectedId; })) {
        beState.selectedId = list[0].id;
      }
      var gal = document.getElementById("evBeGallery");
      preserveScroll(gal, function () {
        gal.replaceChildren.apply(
          gal,
          list.map(function (a, idx) {
            var on = a.id === beState.selectedId;
            function digestDot(ok, lbl) {
              return mk("span", { className: "ev-digest-dot-item " + (ok ? "is-present" : "is-absent") }, [
                mk("span", { className: "cs-dot", style: { background: ok ? "var(--sig-live)" : "var(--cs-hairline)" } }),
                mk("span", { text: (ok ? "✓ " : "○ ") + lbl })
              ]);
            }
            return mk("button", {
              type: "button",
              className: "ev-art-card" + (on ? " is-active is-selected fdai-row-focused" : ""),
              "data-be-id": a.id,
              "data-item-id": "artifact:" + a.id,
              "aria-selected": String(on),
              "aria-pressed": String(on),
              "data-ut-title": a.host,
              "data-ut-val": a.status,
              "data-ut-body": a.previewDesc,
              "data-ut-meta": "마스킹 " + a.redactions + "건 · 원문 비노출",
              "data-ut-tone": safeTone(a.tone),
              onClick: function () {
                beState.selectedId = a.id;
                setUrlSelectedItem("artifact:" + a.id);
                renderBrowserEvidence();
              },
              onKeydown: function (e) {
                var nextIdx = null;
                if (e.key === "ArrowDown") nextIdx = Math.min(list.length - 1, idx + 1);
                else if (e.key === "ArrowUp") nextIdx = Math.max(0, idx - 1);
                else if (e.key === "Home") nextIdx = 0;
                else if (e.key === "End") nextIdx = list.length - 1;
                if (nextIdx !== null && nextIdx !== idx && list[nextIdx]) {
                  e.preventDefault();
                  var targetId = list[nextIdx].id;
                  beState.selectedId = targetId;
                  setUrlSelectedItem("artifact:" + targetId);
                  renderBrowserEvidence();
                  announceEvidenceLive("웹 수집 기록 " + (nextIdx + 1) + " / " + list.length + ": " + list[nextIdx].host);
                  var focusEl = gal.querySelector('[data-be-id="' + CSS.escape(targetId) + '"]');
                  if (focusEl) focusEl.focus();
                }
              }
            }, [
              mk("div", { className: "ev-art-thumb" }, [
                mk("div", { className: "ev-art-thumb-bar" }, [
                  makeRelTimeEl(a.capturedRaw || a.captured || "", hzKstTimestamp(a.capturedRaw || a.captured)),
                  mk("span", { text: "원문 비노출" })
                ]),
                mk("div", { className: "ev-digest-dots", "aria-label": "3종 검증 지문 상태" }, [
                  digestDot(a.digests.screenshot, "스크린샷"),
                  mk("span", { "aria-hidden": "true", text: "·" }),
                  digestDot(a.digests.text, "텍스트"),
                  mk("span", { "aria-hidden": "true", text: "·" }),
                  digestDot(a.digests.dom, "화면 구조")
                ])
              ]),
              (function () {
                var hostEl = mk("strong", { style: { fontSize: "13px" } });
                safeHighlightText(hostEl, a.host, beState.q, "terms");
                return hostEl;
              })(),
              mk("div", { className: "wb-item-meta" }, [
                makeStatusInlineEl(a.tone, a.status),
                (function () {
                  var polEl = mk("span", { className: "cell-muted" });
                  safeHighlightText(polEl, a.policy, beState.q, "terms");
                  return polEl;
                })()
              ])
            ]);
          })
        );
      });

      var itemIdx = list.findIndex(function (a) { return a.id === beState.selectedId; });
      if (itemIdx < 0) itemIdx = 0;
      var item = list[itemIdx];
      var capturedRaw = item.capturedRaw || item.captured || "";
      var capturedKst = hzKstTimestamp(capturedRaw);
      var beSyncEl = document.getElementById("evBeSyncIndicator");
      if (beSyncEl) {
        beSyncEl.textContent = "목록 동기화 · " + (itemIdx + 1) + " / " + list.length;
        beSyncEl.hidden = false;
      }
      if (hasBeFilter) {
        announceEvidenceLive("웹 수집 기록 필터 결과 " + list.length + "건");
      }
      var beTitleEl = document.getElementById("evBeTitle");
      if (beTitleEl) {
        beTitleEl.replaceChildren();
        safeHighlightText(beTitleEl, item.id + " · " + item.host, beState.q, "terms");
      }
      document.getElementById("evBeSub").textContent = "정책 " + item.policy + " · 수집 시각 " + capturedKst;
      setBadge(document.getElementById("evBeBadge"), item.tone, item.status);
      var beRelEl = document.getElementById("evBeRelTime");
      if (beRelEl) {
        var relStr = formatRelTimeKo(capturedRaw);
        var capDt = parseIsoDateSafe(capturedRaw);
        var capIso = capDt ? capDt.toISOString() : String(capturedRaw);
        beRelEl.setAttribute("data-live-reltime", capIso);
        if (capDt) {
          beRelEl.setAttribute("data-fdai-reltime", capIso);
          beRelEl.setAttribute("datetime", capIso);
        }
        beRelEl.textContent = relStr === "미측정" ? evTr("신선도 미측정") : (evTr("수집 신선도: ") + evTr(relStr));
        beRelEl.hidden = false;
      }

      var alertEl = document.getElementById("evBeAlert");
      if (item.injectionCount > 0) {
        alertEl.hidden = false;
        document.getElementById("evBeAlertTitle").textContent = "프롬프트 인젝션 패턴 " + item.injectionCount + "건 탐지 · 격리 차단됨";
        document.getElementById("evBeAlertBody").textContent = "신뢰할 수 없는 외부 웹 콘텐츠에서 지시문 탈취 시도가 감지되어 원문 실행을 차단했으며 자동 조치 권한을 부여하지 않습니다.";
      } else {
        alertEl.hidden = true;
      }

      var failReasonEl = document.getElementById("evBeFailReason");
      if (failReasonEl) {
        var missingDigests = [];
        if (!item.digests || !item.digests.dom) missingDigests.push("화면 구조(DOM)");
        if (!item.digests || !item.digests.text) missingDigests.push("가시 텍스트");
        if (!item.digests || !item.digests.screenshot) missingDigests.push("스크린샷");
        var explicitFail = String(item.failureReason || "").trim();
        if (explicitFail || missingDigests.length > 0 || capturedKst === "미측정") {
          failReasonEl.hidden = false;
          var ftEl = document.getElementById("evBeFailReasonTitle");
          var fbEl = document.getElementById("evBeFailReasonBody");
          if (ftEl) ftEl.textContent = explicitFail ? "수집 실패 · 보류 사유" : "일부 항목 미수집 · 미측정 안내";
          var parts = [];
          if (explicitFail) parts.push("사유: " + explicitFail);
          if (missingDigests.length > 0) parts.push("미수집 지문: " + missingDigests.join(", ") + " (0 또는 가상값으로 대체하지 않음)");
          if (capturedKst === "미측정") parts.push("수집 시각 미측정");
          if (fbEl) fbEl.textContent = parts.join(" · ");
        } else {
          failReasonEl.hidden = true;
        }
      }

      var bePreviewDescEl = document.getElementById("evBePreviewDesc");
      if (bePreviewDescEl) bePreviewDescEl.textContent = item.previewDesc;
      var beHashEl = document.getElementById("evBeArtifactHash");
      if (beHashEl) {
        beHashEl.classList.add("insp-kv-wrap");
        beHashEl.setAttribute("data-ut-tip", item.hash || "");
        beHashEl.textContent = item.hash;
      }
      document.getElementById("evBeRedirect").replaceChildren(
        mk("span", null, ["출발: ", mk("strong", { text: item.host })]),
        mk("span", { text: "→" }),
        mk("span", null, ["최종: ", mk("strong", { text: item.finalHost })])
      );
      document.getElementById("evBeRedirectPolicy").textContent = item.redirectPolicy;
      document.getElementById("evBeSanitize").textContent = "셀렉터 " + item.selectors + "개 · 마스킹 " + item.redactions + "건 · 인젝션 탐지 " + item.injectionCount + "건";

      var digestDefs = [
        { k: "dom", label: "화면 구조 지문" },
        { k: "text", label: "가시 텍스트 지문" },
        { k: "screenshot", label: "스크린샷 이미지 지문" }
      ];
      var digHost = document.getElementById("evBeDigests");
      digHost.replaceChildren.apply(
        digHost,
        digestDefs.map(function (d) {
          var present = item.digests[d.k];
          return mk("div", { className: "insp-kv" }, [
            mk("span", { text: d.label }),
            makeStatusInlineEl(present ? "live" : "neutral", present ? "검증됨" : "미수집")
          ]);
        })
      );

      document.getElementById("evBeRetentionVal").textContent = item.retentionLabel;
      document.getElementById("evBeHoldVal").textContent = item.holdRef;
      var beSizeEl = document.getElementById("evBeSizeVal");
      if (beSizeEl) beSizeEl.textContent = safeFormatBytes(item.sizeBytes);
      document.getElementById("evBeCustodyVal").textContent = item.runtime;
    }

    var onBeSearchDebounced = debounce(function () {
      syncEvidenceUrlParams({ q: beState.q.trim() || null });
      renderBrowserEvidence();
      hydrateEvidencePanel("browser-evidence");
    }, 250);
    document.getElementById("evBeSearch").addEventListener("input", function (e) {
      beState.q = e.target.value;
      onBeSearchDebounced();
    });
    document.getElementById("evBeSearch").addEventListener("keydown", function (e) {
      if (e.key === "Enter") {
        e.preventDefault();
        beState.q = e.target.value;
        syncEvidenceUrlParams({ q: beState.q.trim() || null });
        renderBrowserEvidence();
        hydrateEvidencePanel("browser-evidence");
      }
    });
    document.getElementById("evBeRetention").addEventListener("change", function (e) {
      beState.retention = e.target.value;
      syncEvidenceUrlParams({ retention: beState.retention === "all" ? null : beState.retention });
      renderBrowserEvidence();
      hydrateEvidencePanel("browser-evidence");
    });
    document.getElementById("evBeFinding").addEventListener("change", function (e) {
      beState.finding = e.target.value;
      syncEvidenceUrlParams({ finding: beState.finding === "all" ? null : beState.finding });
      renderBrowserEvidence();
      hydrateEvidencePanel("browser-evidence");
    });
    var beResetBtn = document.getElementById("evBeReset");
    if (beResetBtn) {
      beResetBtn.addEventListener("click", resetBrowserFilters);
    }
    var beExportJsonlBtn = document.getElementById("evBeExportJsonl");
    var beAddChecklistBtn = document.getElementById("evBeAddChecklist");
    if (beAddChecklistBtn) {
      beAddChecklistBtn.addEventListener("click", function () {
        var item = ARTIFACTS.find(function (a) { return a.id === beState.selectedId; })
          || ARTIFACTS.find(function (a) { return !!a.failureReason || a.injectionCount > 0; })
          || ARTIFACTS[0];
        if (!item) { showToast("체크리스트에 등록할 웹 수집 아티팩트가 없습니다."); return; }
        var issueHint = item.failureReason
          ? ("실패 사유: " + item.failureReason)
          : (item.injectionCount > 0 ? ("프롬프트 인젝션 " + item.injectionCount + "건 차단 확인") : ("상태: " + (item.status || "점검")));
        safeAddChecklistItem(
          "웹 수집 점검 · " + item.id + " (" + item.host + ")",
          issueHint + " · 수집 시각: " + safeFormatTimezone(item.capturedRaw || item.captured, "full"),
          { panel: "browser-evidence", artifact_id: item.id },
          this
        );
      });
    }
    if (beExportJsonlBtn) {
      beExportJsonlBtn.addEventListener("click", function () {
        var q = beState.q.trim().toLowerCase();
        var filtered = ARTIFACTS.filter(function (a) {
          if (beState.retention !== "all" && a.retention !== beState.retention) return false;
          if (beState.finding !== "all" && a.finding !== beState.finding) return false;
          if (q && (a.id + " " + a.host + " " + a.finalHost + " " + a.policy + " " + a.hash).toLowerCase().indexOf(q) === -1) return false;
          return true;
        });
        if (!filtered.length) { showToast("내보낼 웹 수집 아티팩트가 없습니다."); return; }
        var records = filtered.map(function (a) {
          return {
            artifact_id: a.id,
            source_host: a.host,
            final_host: a.finalHost,
            policy: a.policy,
            captured_kst: hzKstTimestamp(a.capturedRaw || a.captured),
            retention: a.retention,
            status: a.status,
            injection_blocked_count: a.injectionCount,
            digests_present: a.digests,
            content_digest_sha256: a.hash,
            failure_reason: a.failureReason || null,
            raw_html_exposed: false
          };
        });
        safeExportJsonl(
          records,
          "browser-evidence-artifacts.jsonl",
          "웹 수집 아티팩트 " + records.length + "건을 JSONL로 내보냈습니다.",
          this
        );
      });
    }
    var beOpenAuditBtn = document.getElementById("evBeOpenAudit");
    if (beOpenAuditBtn) {
      beOpenAuditBtn.addEventListener("click", function () {
        var item = ARTIFACTS.find(function (a) { return a.id === beState.selectedId; }) || ARTIFACTS[0];
        jumpToTab("audit");
        if (item && item.runtime) {
          var m = String(item.runtime).match(/#(\d+)/);
          if (m && m[1]) {
            setUrlSelectedItem("audit:" + m[1]);
            applyDeepLinkForPanel("audit", "audit:" + m[1]);
          }
        }
      });
    }
    var repToAuditBtn = document.getElementById("evRepToAudit");
    if (repToAuditBtn) {
      repToAuditBtn.addEventListener("click", function () {
        jumpToTab("audit");
      });
    }
    document.getElementById("evBeCopyLink").addEventListener("click", function () {
      var item = ARTIFACTS.find(function (a) { return a.id === beState.selectedId; }) || ARTIFACTS[0];
      copyPanelItemLink("browser-evidence", item ? ("artifact:" + item.id) : "", "웹 수집 기록", this);
    });
    document.getElementById("evBeCopyHash").addEventListener("click", function () {
      var item = ARTIFACTS.find(function (a) { return a.id === beState.selectedId; }) || ARTIFACTS[0];
      if (!item) {
        showToast("현재 저장된 웹 수집 아티팩트가 없습니다.");
        return;
      }
      copyText(item.hash, "웹 수집 아티팩트 지문을 복사했습니다.", this);
    });

    var CONVERSATIONS = [];
    var convState = { selectedId: "", q: "", mode: "terms", role: "all", actor: "", status: "", severity: "", showCtx: false };

    function appendConversationTurnBody(container, text, query, mode) {
      var raw = String(text || "");
      var fenceRe = /```([a-zA-Z0-9_+-]*)\n([\s\S]*?)```/g;
      var lastIdx = 0;
      var match;
      var hasFence = false;
      while ((match = fenceRe.exec(raw)) !== null) {
        hasFence = true;
        var before = raw.slice(lastIdx, match.index).trim();
        if (before) {
          var beforeHost = mk("div");
          renderRichProseInto(beforeHost, before, query, mode);
          container.appendChild(beforeHost);
        }
        var langHint = (match[1] || "").trim();
        var codeSrc = match[2].replace(/\n$/, "");
        container.appendChild(
          mk("div", { className: "ev-code-host", style: { marginTop: "6px" } }, [
            createHighlightedCodeBlock(codeSrc, langHint, {
              title: langHint ? (langHint.toUpperCase() + " 스니펫") : "대화 코드 스니펫",
              maxHeight: "220px"
            })
          ])
        );
        lastIdx = fenceRe.lastIndex;
      }
      var tail = raw.slice(lastIdx).trim();
      if (!hasFence || tail) {
        var tailHost = mk("div");
        renderRichProseInto(tailHost, hasFence ? tail : raw, query, mode);
        container.appendChild(tailHost);
      }
    }

    function renderTurnBlockEl(turn, query, mode) {
      if (turn.role === "operator") {
        var bubble = mk("div", { className: "chat-bubble-user" });
        appendConversationTurnBody(bubble, turn.text, query, mode);
        return mk("div", { className: "chat-turn-user", "data-turn-role": "operator" }, [
          mk("div", { className: "chat-turn-meta" }, [
            mk("strong", { text: turn.author }),
            mk("span", { className: "ev-num-tabular", text: turn.time })
          ]),
          bubble
        ]);
      }
      var proseHost = mk("div", { className: "agent-prose" });
      appendConversationTurnBody(proseHost, turn.text, query, mode);
      return mk("div", { className: "chat-turn-agent", "data-turn-role": "assistant" }, [
        mk("div", { className: "chat-turn-meta" }, [
          mk("img", { className: "ev-icon-sm", src: safeAssetSrc(turn.icon || "/agent-icons/bragi.svg"), alt: "" }),
          mk("strong", { text: turn.author + " · 에이전트" }),
          mk("span", { className: "ev-num-tabular", text: turn.time })
        ]),
        proseHost
      ]);
    }

    function clearConversationDetail(titleText, subText, badgeText) {
      document.getElementById("evConvTitle").textContent = titleText || "선택된 대화 없음";
      document.getElementById("evConvSub").textContent = subText || "표시할 대화 이력이 없습니다.";
      setBadge(document.getElementById("evConvBadge"), "neutral", badgeText || "수집된 데이터 없음");
      var ctxBtn = document.getElementById("evConvToggleCtx");
      if (ctxBtn) {
        ctxBtn.hidden = true;
        ctxBtn.setAttribute("aria-expanded", "false");
        ctxBtn.textContent = "앞뒤 문맥 (0턴)";
      }
      var beforeEl = document.getElementById("evConvBefore");
      var afterEl = document.getElementById("evConvAfter");
      if (beforeEl) { beforeEl.hidden = true; beforeEl.replaceChildren(); }
      if (afterEl) { afterEl.hidden = true; afterEl.replaceChildren(); }
      document.getElementById("evConvMainTurns").replaceChildren(
        mk("div", { className: "ev-empty-box" }, [mk("span", { text: subText || "표시할 대화 스레드가 없습니다." })])
      );
      setConversationInspector(null, subText);
    }

    /** Without a selected conversation the side panel shows one hint instead of empty cells and links. */
    function setConversationInspector(item, emptyText) {
      evNameInspector(document.getElementById("evConvInspector"), item ? ("대화 상세 · " + item.title) : "대화 상세");
      ["evConvMetaGrid", "evConvIncidentSection", "evConvNextSection", "evConvTracking"].forEach(function (id) {
        document.getElementById(id).hidden = !item;
      });
      var hint = document.getElementById("evConvInspectorHint");
      hint.hidden = !!item;
      hint.textContent = item ? "" : (CONVERSATIONS.length === 0 && emptyText
        ? emptyText
        : "대화를 선택하면 전달된 채널, 상태, 시각을 여기에 보여드립니다.");
    }

    function renderConversations() {
      var listEl = document.getElementById("evConvList");
      var countEl = document.getElementById("evConvCount");
      if (livePanelStatus["conversation-search"] === "loading") {
        setPanelBusy("conversation-search", true);
        countEl.textContent = "대화 전달 이력 불러오는 중...";
        listEl.replaceChildren(mk("div", { className: "ev-empty-box" }, [mk("span", { text: "실시간 대화 이력을 불러오는 중입니다..." })]));
        clearConversationDetail("대화 이력 불러오는 중...", "알림 전송 이력 원장에서 실측 데이터를 조회하고 있습니다.", "실측 조회 중");
        return;
      }
      setPanelBusy("conversation-search", false);
      if (livePanelStatus["conversation-search"] === "not-measured") {
        var rTxt = livePanelReason["conversation-search"] || "실시간 원천에 연결되지 않았습니다.";
        countEl.textContent = "미측정";
        listEl.replaceChildren(mk("div", { className: "ev-empty-box" }, [mk("span", { text: "실시간 대화 원천 미연결" })]));
        clearConversationDetail("대화 이력 미측정", rTxt, "미측정");
        document.getElementById("evConvMainTurns").replaceChildren(
          makeEmptyStateCard({
            title: "실시간 대화 이력 원천에 연결할 수 없습니다",
            badge: "미측정",
            badgeTone: "neutral",
            desc: "현재 실시간 원천에 연결되지 않아 값을 0으로 대체하지 않습니다. (" + rTxt + ")",
            actions: [
              { label: "다시 시도", accent: true, onClick: function () { hydrateEvidencePanel("conversation-search"); } }
            ]
          })
        );
        return;
      }

      var q = convState.q.trim().toLowerCase();
      var convActorQ = (convState.actor || "").trim().toLowerCase();
      var convStatusQ = (convState.status || "").trim().toLowerCase();
      var convSevQ = (convState.severity || "").trim().toLowerCase();
      var list = CONVERSATIONS.filter(function (c) {
        if (convState.role !== "all" && c.roles.indexOf(convState.role) === -1) return false;
        if (convActorQ) {
          var actorHay = (c.channel + " " + (c.turns || []).map(function (t) { return (t.author || "") + " " + (t.role || ""); }).join(" ")).toLowerCase();
          if (actorHay.indexOf(convActorQ) === -1) return false;
        }
        if (convStatusQ) {
          var stHay = (String(c.status || "") + " " + String(c.tone || "") + " " + String((c.incident && c.incident.status) || "")).toLowerCase();
          if (stHay.indexOf(convStatusQ) === -1) return false;
        }
        if (convSevQ && convSevQ !== "all") {
          var isCrit = c.tone === "sec";
          var isWarn = c.tone === "human" || c.tone === "sre";
          if ((convSevQ === "critical" || convSevQ === "high" || convSevQ === "error") && !isCrit) return false;
          if ((convSevQ === "attention" || convSevQ === "medium" || convSevQ === "warn") && !isWarn) return false;
          if ((convSevQ === "normal" || convSevQ === "low" || convSevQ === "info") && (isCrit || isWarn)) return false;
        }
        if (!q) return true;
        var allText = (c.id + " " + c.title + " " + c.incident.id + " " + c.turns.map(function (t) { return t.text; }).join(" ")).toLowerCase();
        if (convState.mode === "phrase") return allText.indexOf(q) !== -1;
        return q.split(/\s+/).every(function (w) { return allText.indexOf(w) !== -1; });
      });

      var convCountMsg = "일치 대화 " + safeFormatNumber(list.length) + " / 전체 " + safeFormatNumber(CONVERSATIONS.length) + "건 · 운영 대화 기록";
      countEl.textContent = convCountMsg;
      if (q || convState.role !== "all" || convState.mode !== "terms") {
        announceEvidenceLive(convCountMsg);
      }

      if (list.length === 0) {
        var hasConvFilter = !!(q || convState.role !== "all" || convState.mode !== "terms" || convActorQ || convStatusQ || (convSevQ && convSevQ !== "all"));
        var isConvLiveZero = CONVERSATIONS.length === 0 && !hasConvFilter;
        var emptyMsg = isConvLiveZero
          ? "수집된 대화 기록이 없습니다 (0건)."
          : "검색어 또는 역할 필터와 일치하는 대화 이력이 없습니다.";
        listEl.replaceChildren(mk("div", { className: "ev-empty-box" }, [mk("span", { text: emptyMsg })]));
        clearConversationDetail("일치하는 대화 없음", emptyMsg, isConvLiveZero ? "수집 항목 없음" : "일치 없음");
        var convActs = [];
        if (hasConvFilter) {
          convActs.push({
            label: "필터 초기화",
            accent: true,
            onClick: function () {
              var clearBtn = document.getElementById("evConvClear");
              if (clearBtn) clearBtn.click();
            }
          });
        }
        if (isConvLiveZero) {
        }
        document.getElementById("evConvMainTurns").replaceChildren(
          makeEmptyStateCard({
            title: isConvLiveZero ? "수집된 대화 전달 기록 없음 (0건)" : "조건과 일치하는 대화 이력이 없습니다",
            badge: isConvLiveZero ? "실측 0건" : "검색 결과 없음",
            badgeTone: "neutral",
            desc: emptyMsg,
            actions: convActs
          })
        );
        return;
      }
      if (!list.some(function (c) { return c.id === convState.selectedId; })) {
        convState.selectedId = list[0].id;
      }

      preserveScroll(listEl, function () {
        listEl.replaceChildren.apply(
          listEl,
          list.map(function (c, idx) {
            var on = c.id === convState.selectedId;
            var titleSpan = mk("span");
            appendHighlightedText(titleSpan, c.title, convState.q, convState.mode);
            var distinctTag = c.distinctChip || ("전달 #" + (idx + 1));
            var dateClock = c.time ? safeFormatTimezone(c.time, "full") : c.shortTime;
            return mk("button", {
              type: "button",
              className: "wb-item" + (on ? " is-active is-selected fdai-row-focused" : ""),
              "data-conv-id": c.id,
              "data-item-id": "conv:" + c.id,
              "aria-selected": String(on),
              "aria-pressed": String(on),
              onClick: function () {
                convState.selectedId = c.id;
                setUrlSelectedItem("conv:" + c.id);
                renderConversations();
              },
              onKeydown: function (e) {
                var nextIdx = null;
                if (e.key === "ArrowDown") nextIdx = Math.min(list.length - 1, idx + 1);
                else if (e.key === "ArrowUp") nextIdx = Math.max(0, idx - 1);
                else if (e.key === "Home") nextIdx = 0;
                else if (e.key === "End") nextIdx = list.length - 1;
                if (nextIdx !== null && nextIdx !== idx && list[nextIdx]) {
                  e.preventDefault();
                  var targetId = list[nextIdx].id;
                  convState.selectedId = targetId;
                  setUrlSelectedItem("conv:" + targetId);
                  renderConversations();
                  announceEvidenceLive("대화 이력 " + (nextIdx + 1) + " / " + list.length + ": " + list[nextIdx].title);
                  var focusEl = listEl.querySelector('[data-conv-id="' + CSS.escape(targetId) + '"]');
                  if (focusEl) focusEl.focus();
                }
              }
            }, [
              mk("div", { className: "wb-item-top" }, [titleSpan]),
              mk("div", { className: "wb-item-sub" }, [
                makeRelTimeEl(c.time, dateClock),
                mk("span", { text: " · " + c.channel })
              ]),
              mk("div", { className: "wb-item-meta" }, [
                makeStatusInlineEl(c.tone, c.status),
                mk("span", { className: "cell-muted", text: distinctTag })
              ])
            ]);
          })
        );
      });

      var convIdx = list.findIndex(function (c) { return c.id === convState.selectedId; });
      if (convIdx < 0) convIdx = 0;
      var item = list[convIdx];
      var convSyncEl = document.getElementById("evConvSyncIndicator");
      if (convSyncEl) {
        convSyncEl.textContent = "목록 동기화 · " + (convIdx + 1) + " / " + list.length;
        convSyncEl.hidden = false;
      }
      setConversationInspector(item);
      document.getElementById("evConvTitle").textContent = item.title;
      document.getElementById("evConvSub").textContent = item.channel + " · " + safeFormatTimezone(item.time, "full");
      setBadge(document.getElementById("evConvBadge"), item.tone, item.status);
      var openSessId = String(item.sessionId || item.id || "").trim();
      var openSessHref = openSessId ? safeInternalHref("/chat/sessions/" + encodeURIComponent(openSessId)) : "";
      var openSessBtn = document.getElementById("evConvOpenSession");
      if (openSessBtn) {
        if (openSessHref) {
          openSessBtn.hidden = false;
          openSessBtn.href = openSessHref;
        } else {
          openSessBtn.hidden = true;
        }
      }

      var ctxBtn = document.getElementById("evConvToggleCtx");
      var totalCtxTurns = (item.before ? item.before.length : 0) + (item.after ? item.after.length : 0);
      if (ctxBtn) {
        ctxBtn.hidden = totalCtxTurns === 0;
        ctxBtn.setAttribute("aria-expanded", String(convState.showCtx && totalCtxTurns > 0));
        ctxBtn.textContent = convState.showCtx ? "앞뒤 문맥 접기" : ("앞뒤 문맥 펼치기 (" + totalCtxTurns + "턴)");
      }

      var beforeEl = document.getElementById("evConvBefore");
      var afterEl = document.getElementById("evConvAfter");
      beforeEl.hidden = !convState.showCtx || item.before.length === 0;
      afterEl.hidden = !convState.showCtx || item.after.length === 0;
      var beforeChildren = [mk("span", { className: "insp-title", text: "이전 문맥 턴" })];
      item.before.forEach(function (t) { beforeChildren.push(renderTurnBlockEl(t, convState.q, convState.mode)); });
      beforeEl.replaceChildren.apply(beforeEl, beforeChildren);
      var afterChildren = [mk("span", { className: "insp-title", text: "이후 문맥 턴" })];
      item.after.forEach(function (t) { afterChildren.push(renderTurnBlockEl(t, convState.q, convState.mode)); });
      afterEl.replaceChildren.apply(afterEl, afterChildren);

      var mainTurns = document.getElementById("evConvMainTurns");
      mainTurns.replaceChildren.apply(
        mainTurns,
        item.turns.map(function (t) { return renderTurnBlockEl(t, convState.q, convState.mode); })
      );

      var refsHost = document.getElementById("evConvRefs");
      refsHost.replaceChildren.apply(
        refsHost,
        item.refs.map(function (r) { return mk("span", { className: "ev-ref-chip", text: r }); })
      );

      var convIdEl = document.getElementById("evConvMetaId");
      if (convIdEl) {
        convIdEl.classList.add("insp-kv-wrap");
        convIdEl.setAttribute("data-ut-tip", item.id || "");
        convIdEl.textContent = item.id;
      }
      var metaSumEl = document.getElementById("evConvMetaSummary");
      if (metaSumEl) metaSumEl.textContent = item.status || "전달 완료";
      document.getElementById("evConvMetaChannel").textContent = item.channel;
      var convMetaTimeEl = document.getElementById("evConvMetaTime");
      if (convMetaTimeEl) {
        var convDt = parseIsoDateSafe(item.time);
        if (convDt) {
          var convIso = convDt.toISOString();
          convMetaTimeEl.setAttribute("data-fdai-reltime", convIso);
          convMetaTimeEl.setAttribute("datetime", convIso);
          convMetaTimeEl.title = safeFormatTimezone(convIso, "full") + " (" + formatRelTimeKo(convIso) + ")";
        } else {
          convMetaTimeEl.removeAttribute("data-fdai-reltime");
        }
        convMetaTimeEl.textContent = safeFormatTimezone(item.time, "full");
      }
      var convEvidenceNodes = [];
      if (openSessHref) {
        convEvidenceNodes.push(
          mk("a", {
            className: "insp-action-item",
            id: "evConvToChatSession",
            "data-action-surface": "navigate",
            href: openSessHref
          }, [
            mk("span", { text: "원본 채팅 세션 바로 열기" })
          ])
        );
      }
      convEvidenceNodes.push(
        mk("a", {
          className: "insp-action-item",
          id: "evConvToTrace",
          "data-action-surface": "navigate",
          href: buildPanelItemUrl("trace", item.corr ? ("trace:" + item.corr) : ""),
          onClick: function (ev) {
            ev.preventDefault();
            hydrateEvidencePanel("trace", item.corr);
            jumpToTab("trace");
            if (item.corr) {
              setUrlSelectedItem("trace:" + item.corr);
              syncEvidenceUrlParams({ corr: item.corr });
            }
          }
        }, [
          mk("span", { text: "연관 실행 추적 열기" })
        ]),
        mk("a", {
          className: "insp-action-item",
          id: "evConvToAudit",
          "data-action-surface": "navigate",
          href: item.corr ? buildPanelItemUrl("audit", "", { corr: item.corr }) : buildPanelItemUrl("audit", ""),
          onClick: function (ev) {
            ev.preventDefault();
            if (item.corr) {
              resetAuditFilters(true);
              auditState.corr = item.corr;
              jumpToTab("audit");
              syncEvidenceUrlParams({ corr: item.corr });
              fetchLiveAudit({ append: false, correlationId: item.corr });
              showToast("선택한 대화의 연관 운영 이력을 필터링했습니다.");
            } else {
              jumpToTab("audit");
            }
          }
        }, [
          mk("span", { text: "관련 운영 이력 보기" })
        ])
      );
      document.getElementById("evConvMetaEvidence").replaceChildren.apply(
        document.getElementById("evConvMetaEvidence"),
        convEvidenceNodes.slice(0, 2)
      );

      var incTitleEl = document.getElementById("evConvIncidentTitle");
      var hasLinkedIncident = !!(item.incident && item.incident.isIncident !== false && item.incident.id && /^INC-/i.test(String(item.incident.id)));
      // The delivery state is already in the summary, so this card stays only for something more.
      document.getElementById("evConvIncidentSection").hidden =
        !hasLinkedIncident && (!item.incident.title || item.incident.title === item.title);
      if (incTitleEl) {
        incTitleEl.textContent = hasLinkedIncident ? "관련 장애 카드" : "알림 전달 상태";
      }
      var incCardNodes = [
        mk("div", { style: { display: "flex", alignItems: "center", justifyContent: "space-between", gap: "6px" } }, [
          mk("strong", { text: hasLinkedIncident ? item.incident.id : (item.incident.status || "전달 완료") }),
          makeBadgeEl(item.incident.tone, item.incident.status)
        ]),
        mk("p", { className: "insp-summary", text: item.incident.title })
      ];
      if (hasLinkedIncident) {
        incCardNodes.push(
          mk("a", { className: "insp-action-item", "data-action-surface": "navigate", href: buildPanelItemUrl("incidents", item.incident.id || "") }, [
            mk("span", { text: "장애 대응 화면 열기" })
          ])
        );
      }
      document.getElementById("evConvIncidentCard").replaceChildren.apply(
        document.getElementById("evConvIncidentCard"),
        incCardNodes
      );
    }

    var onConvSearchDebounced = debounce(function () {
      syncEvidenceUrlParams({ q: convState.q.trim() || null });
      renderConversations();
      hydrateEvidencePanel("conversation-search");
    }, 250);
    document.getElementById("evConvSearch").addEventListener("input", function (e) {
      convState.q = e.target.value;
      onConvSearchDebounced();
    });
    document.getElementById("evConvSearch").addEventListener("keydown", function (e) {
      if (e.key === "Enter") {
        e.preventDefault();
        convState.q = e.target.value;
        syncEvidenceUrlParams({ q: convState.q.trim() || null });
        renderConversations();
        hydrateEvidencePanel("conversation-search");
      } else if (e.key === "Escape") {
        e.preventDefault();
        if (convState.q || e.target.value) {
          convState.q = "";
          e.target.value = "";
          syncEvidenceUrlParams({ q: null });
          renderConversations();
          hydrateEvidencePanel("conversation-search");
          showToast("대화 검색어를 초기화했습니다.");
        }
      }
    });
    document.getElementById("evConvMode").addEventListener("change", function (e) {
      convState.mode = e.target.value;
      syncEvidenceUrlParams({ mode: convState.mode === "terms" ? null : convState.mode });
      renderConversations();
      hydrateEvidencePanel("conversation-search");
    });
    document.getElementById("evConvRole").addEventListener("change", function (e) {
      convState.role = e.target.value;
      syncEvidenceUrlParams({ role: convState.role === "all" ? null : convState.role });
      renderConversations();
      hydrateEvidencePanel("conversation-search");
    });
    document.getElementById("evConvClear").addEventListener("click", function () {
      convState.q = "";
      convState.mode = "terms";
      convState.role = "all";
      convState.actor = "";
      convState.status = "";
      convState.severity = "";
      convState.showCtx = false;
      setPanelDeepLinkNotice("conversation-search", null);
      document.getElementById("evConvSearch").value = "";
      document.getElementById("evConvMode").value = "terms";
      document.getElementById("evConvRole").value = "all";
      syncEvidenceUrlParams({ q: null, mode: null, role: null, ctx: null, status: null, severity: null, actor: null });
      renderConversations();
      hydrateEvidencePanel("conversation-search");
      flashButtonFeedback(this, "초기화됨 ✓", 1300);
      showToast("대화 검색 조건을 초기화했습니다.");
    });
    document.getElementById("evConvCopyLink").addEventListener("click", function () {
      var item = CONVERSATIONS.find(function (c) { return c.id === convState.selectedId; }) || CONVERSATIONS[0];
      copyPanelItemLink("conversation-search", item ? ("conv:" + item.id) : "", "대화 이력", this);
    });
    var convAddChecklistBtn = document.getElementById("evConvAddChecklist");
    if (convAddChecklistBtn) {
      convAddChecklistBtn.addEventListener("click", function () {
        var item = CONVERSATIONS.find(function (c) { return c.id === convState.selectedId; }) || CONVERSATIONS[0];
        if (!item) { showToast("체크리스트에 추가할 대화 이력이 없습니다."); return; }
        safeAddChecklistItem(
          "대화 추적 · " + (item.title || item.id),
          "세션: " + (item.sessionId || item.id) + " · 채널: " + (item.channel || "-") + " · 시각: " + safeFormatTimezone(item.time, "full"),
          { panel: "conversation-search", conversation_id: item.id, correlation_id: item.corr || null },
          this
        );
      });
    }
    var convExportCsvBtn = document.getElementById("evConvExportCsv");
    if (convExportCsvBtn) {
      convExportCsvBtn.addEventListener("click", function () {
        var q = convState.q.trim().toLowerCase();
        var rowsData = CONVERSATIONS.filter(function (c) {
          if (convState.role !== "all" && c.roles.indexOf(convState.role) === -1) return false;
          if (!q) return true;
          var allText = (c.id + " " + c.title + " " + (c.incident ? c.incident.id : "") + " " + (c.turns || []).map(function (t) { return t.text; }).join(" ")).toLowerCase();
          return convState.mode === "phrase" ? allText.indexOf(q) !== -1 : q.split(/\s+/).every(function (w) { return allText.indexOf(w) !== -1; });
        });
        if (!rowsData.length) {
          showToast("내보낼 대화 검색 결과가 없습니다.");
          return;
        }
        var cols = ["conversation_id", "session_id", "title", "channel", "status", "recorded_at_kst", "correlation_id", "turn_count"];
        var csvRows = rowsData.map(function (c) {
          return [
            c.id || "",
            c.sessionId || c.id || "",
            c.title || "",
            c.channel || "",
            c.status || "",
            hzKstTimestamp(c.time),
            c.corr || "",
            Array.isArray(c.turns) ? c.turns.length : 0
          ];
        });
        safeExportCsvRows(
          cols,
          csvRows,
          "conversation-search-export.csv",
          "대화 검색 결과 " + csvRows.length + "건을 CSV로 내보냈습니다.",
          this
        );
      });
    }
    var convExportJsonlBtn = document.getElementById("evConvExportJsonl");
    if (convExportJsonlBtn) {
      convExportJsonlBtn.addEventListener("click", function () {
        var q = convState.q.trim().toLowerCase();
        var rowsData = CONVERSATIONS.filter(function (c) {
          if (convState.role !== "all" && c.roles.indexOf(convState.role) === -1) return false;
          if (!q) return true;
          var allText = (c.id + " " + c.title + " " + (c.incident ? c.incident.id : "") + " " + (c.turns || []).map(function (t) { return t.text; }).join(" ")).toLowerCase();
          return convState.mode === "phrase" ? allText.indexOf(q) !== -1 : q.split(/\s+/).every(function (w) { return allText.indexOf(w) !== -1; });
        });
        if (!rowsData.length) {
          showToast("내보낼 대화 검색 결과가 없습니다.");
          return;
        }
        var records = rowsData.map(function (c) {
          return {
            conversation_id: c.id || "",
            session_id: c.sessionId || c.id || "",
            title: c.title || "",
            channel: c.channel || "",
            status: c.status || "",
            recorded_at_kst: hzKstTimestamp(c.time),
            correlation_id: c.corr || null,
            turn_count: Array.isArray(c.turns) ? c.turns.length : 0,
            refs: Array.isArray(c.refs) ? c.refs : []
          };
        });
        safeExportJsonl(
          records,
          "conversation-search-export.jsonl",
          "대화 검색 결과 " + records.length + "건을 JSONL로 내보냈습니다.",
          this
        );
      });
    }
    document.getElementById("evConvToggleCtx").addEventListener("click", function () {
      convState.showCtx = !convState.showCtx;
      syncEvidenceUrlParams({ ctx: convState.showCtx ? "1" : null });
      renderConversations();
    });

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

