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
          if (isEvidenceLiveMode()) {
            fetchLiveAudit({ append: false, correlationId: corr });
          } else {
            renderAuditList();
          }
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
        var rootNodeInsp = (c.nodes && c.nodes[0]) ? c.nodes[0] : null;
        var brInsp = c.blastRadius || null;
        var tlInsp = Array.isArray(c.timeline) ? c.timeline : [];
        var tlSummaryTxt = tlInsp.length > 0
          ? ((tlInsp[0].offset || "T0") + " · " + (tlInsp[0].title || "-") + (tlInsp.length > 1 ? (" 외 " + (tlInsp.length - 1) + "건") : ""))
          : (c.openedAt ? safeFormatTimezone(c.openedAt, "full") : "타임라인 미측정");
        var blastSummaryTxt = brInsp
          ? ((brInsp.targetLabel || "대상 미지정") + " · " + (typeof brInsp.directAffectedCount === "number" ? (fmtNum(brInsp.directAffectedCount) + "개 리소스") : "영향 미확정"))
          : "영향 범위 미측정";
        var summaryNodes = [
          mk("div", { className: "ev-rca-insp-head" }, [
            mk("span", { className: "insp-title", text: pickedHyp ? ("선택 가설 #" + (rcaState.selectedHypIdx + 1)) : "선택 사건 요약" }),
            mk("span", { className: "cell-mono", style: { fontSize: "12px", color: "var(--cs-text-soft)" }, text: pickKey })
          ]),
          mk("div", { className: "ev-rca-insp-title", text: pickedHyp ? (pickedHyp.title || c.title) : (c.title || pickKey) }),
          mk("div", { className: "ev-rca-insp-meta" }, [
            makeStatusInlineEl(
              pickedHyp ? (pickedHyp.verdict === "adopted" ? "live" : (pickedHyp.verdict === "refuted" ? "neutral" : "human")) : (c.badgeTone || "neutral"),
              pickedHyp ? (pickedHyp.verdictLabel || pickedHyp.verdict_label || (pickedHyp.verdict === "adopted" ? "채택" : (pickedHyp.verdict === "refuted" ? "반증 기각" : "보류"))) : (c.badgeLabel || "확인 중")
            )
          ]),
          mk("dl", { className: "drawer-kv-grid ev-rca-insp-kv" }, [
            mk("div", { className: "drawer-kv-cell insp-kv" }, [
              mk("dt", { text: pickedHyp ? "지지 근거" : "근본 원인 · 요약" }),
              mk("dd", { className: "insp-kv-wrap", "data-ut-tip": pickedHyp ? (pickedHyp.supporting || "-") : ((rootNodeInsp && rootNodeInsp.detail) || c.sub || "-"), text: pickedHyp ? (pickedHyp.supporting || "-") : ((rootNodeInsp && rootNodeInsp.detail) || c.sub || "-") })
            ]),
            pickedHyp ? mk("div", { className: "drawer-kv-cell insp-kv" }, [
              mk("dt", { text: "결여 · 반증 사유" }),
              mk("dd", { className: "insp-kv-wrap", "data-ut-tip": pickedHyp.missingOrRefuting || pickedHyp.missing_or_refuting || "-", text: pickedHyp.missingOrRefuting || pickedHyp.missing_or_refuting || "-" })
            ]) : null,
            mk("div", { className: "drawer-kv-cell insp-kv" }, [
              mk("dt", { text: "타임라인 (T0)" }),
              mk("dd", { className: "insp-kv-wrap", "data-ut-tip": tlSummaryTxt, text: tlSummaryTxt })
            ]),
            mk("div", { className: "drawer-kv-cell insp-kv" }, [
              mk("dt", { text: "영향 범위" }),
              mk("dd", { className: "insp-kv-wrap", "data-ut-tip": blastSummaryTxt, text: blastSummaryTxt })
            ]),
            mk("div", { className: "drawer-kv-cell insp-kv" }, [
              mk("dt", { text: "기록 시각" }),
              mk("dd", { className: "insp-kv-wrap", text: c.openedAt ? safeFormatTimezone(c.openedAt, "full") : "시각 미측정" })
            ]),
            mk("div", { className: "drawer-kv-cell insp-kv" }, [
              mk("dt", { text: "권장 후속 조치" }),
              mk("dd", { className: "insp-kv-wrap", "data-ut-tip": pickedHyp ? (pickedHyp.verdict === "adopted" ? "채택된 인과 근거와 연관 운영 이력을 교차 확인한 뒤 승인 흐름으로 대응하세요." : "근거 부족/반증 가설이므로 자동 조치 없이 아래 추가 관측 항목을 먼저 확인하세요.") : (c.actionNote || "읽기 전용 원인 분석입니다. 상태 변경은 담당자 승인 흐름을 거칩니다."), text: pickedHyp ? (pickedHyp.verdict === "adopted" ? "채택된 인과 근거와 연관 운영 이력을 교차 확인한 뒤 승인 흐름으로 대응하세요." : "근거 부족/반증 가설이므로 자동 조치 없이 아래 추가 관측 항목을 먼저 확인하세요.") : (c.actionNote || "읽기 전용 원인 분석입니다. 상태 변경은 담당자 승인 흐름을 거칩니다.") })
            ])
          ].filter(Boolean))
        ];
        inspSumHost.replaceChildren.apply(inspSumHost, summaryNodes);
        inspSumHost.setAttribute("data-rca-active-case", pickKey);
        inspSumHost.setAttribute("data-rca-active-hyp", pickedHyp ? String(rcaState.selectedHypIdx) : "case");
      }

      var citeHost = document.getElementById("evRcaCitations");
      var citeItems = Array.isArray(c.citations) ? c.citations : [];
      if (citeItems.length === 0) {
        citeHost.replaceChildren(mk("div", { className: "ev-empty-box" }, [mk("span", { text: "근거 인용 항목이 없습니다." })]));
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
                  if (isEvidenceLiveMode()) hydrateEvidencePanel("trace", c.corr);
                  else applyDeepLinkForPanel("trace", "trace:" + c.corr);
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

      document.getElementById("evRcaActionNote").textContent = c.actionNote;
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
        effectiveRcaActions.push({ label: "연관 감사 로그 필터링 보기", tab: "audit" });
      }
      var hasTraceLink = effectiveRcaActions.some(function (ac) { return ac && ac.tab === "trace"; });
      if (!hasTraceLink && c.corr) {
        effectiveRcaActions.push({ label: "연관 실행 추적(Trace) 열기", tab: "trace" });
      }
      actHost.replaceChildren.apply(
        actHost,
        effectiveRcaActions.map(function (ac) {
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
                if (isEvidenceLiveMode()) hydrateEvidencePanel("trace", c.corr);
                else applyDeepLinkForPanel("trace", "trace:" + c.corr);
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
        "- Data Mode: " + mdTableCell(boundary.export_mode) + " (sample_boundary=" + String(!!boundary.sample_boundary) + ")",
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

    /* 4. BROWSER EVIDENCE */
    var SAMPLE_ARTIFACTS = [
      {
        id: "art-2026-901", host: "external-kb.example", finalHost: "cdn-docs.external-kb.example",
        redirectPolicy: "정책 허용 리다이렉트 (동일 루트 도메인)", policy: "portal-obs@v4",
        captured: "2026-11-25 19:20:14 UTC", retention: "retained", retentionLabel: "정상 보관 (만료 2026-12-25)",
        finding: "present", injectionCount: 2, tone: "sec", status: "인젝션 차단 (2건)",
        hash: "sha256:4a129f08c31b77d24e901a5b62c8d30177ee9e01", selectors: 14, redactions: 6,
        digests: { dom: true, text: true, screenshot: true }, holdRef: "해당 없음",
        runtime: "chromium-140.0 · 격리 검증 완료 · 감사 #86639",
        previewDesc: "외부 문서 본문 내 숨겨진 프롬프트 인젝션 지시문 2건이 탐지되어 원문 렌더링을 차단하고 정제된 검증 지문만 안전하게 보관 중입니다."
      },
      {
        id: "art-2026-904", host: "status.azure.com", finalHost: "status.azure.com",
        redirectPolicy: "리다이렉트 없음 (직접 응답)", policy: "cloud-status@v2",
        captured: "2026-11-25 19:32:00 UTC", retention: "held", retentionLabel: "자동 삭제 중지 (법적 보류 활성)",
        finding: "clear", injectionCount: 0, tone: "human", status: "법적 보류 · 검증됨",
        hash: "sha256:8b31d440a9c2e1185f67b02c991a4d0e54112d17", selectors: 9, redactions: 2,
        digests: { dom: true, text: true, screenshot: true }, holdRef: "legal-case:INC-2026-1142 (2026-11-25 지정)",
        runtime: "chromium-140.0 · 격리 검증 완료 · 감사 #86640",
        previewDesc: "장애 대응 기간 중 Azure 상태 페이지 공지를 격리 브라우저로 수집했습니다. 법적 보류(자동 삭제 중지)가 적용되어 감사 종결 전까지 삭제되지 않습니다."
      },
      {
        id: "art-2026-899", host: "billing-portal.example", finalHost: "billing-portal.example",
        redirectPolicy: "리다이렉트 없음 (직접 응답)", policy: "finops-check@v3",
        captured: "2026-11-22 18:10:00 UTC", retention: "expiring", retentionLabel: "만료 임박 (3일 후 자동 파기 예정)",
        finding: "clear", injectionCount: 0, tone: "sre", status: "만료 임박",
        hash: "sha256:9c10e772d4a58b1102f63a88e01c77d491003b80", selectors: 11, redactions: 9,
        digests: { dom: false, text: true, screenshot: true }, holdRef: "해당 없음",
        runtime: "chromium-140.0 · 격리 검증 완료 · 감사 #86610",
        previewDesc: "비용 포털 요약 화면에서 구독 키·계정 번호 9건을 자동 마스킹한 뒤 스크린샷과 가시 텍스트 지문을 저장했습니다. (DOM 접근성 스냅샷은 정책상 미수집)"
      },
      {
        id: "art-2026-895", host: "dashboard.example", finalHost: "status.dashboard.example",
        redirectPolicy: "정책 허용 리다이렉트 (HTTPS 유지)", policy: "ops-check@v2",
        captured: "2026-11-24 14:05:30 UTC", retention: "retained", retentionLabel: "정상 보관",
        finding: "clear", injectionCount: 0, tone: "live", status: "정상 검증됨",
        hash: "sha256:2f09c881e7b4a2093c11d65f009e4b182231aa41", selectors: 7, redactions: 3,
        digests: { dom: true, text: true, screenshot: true }, holdRef: "해당 없음",
        runtime: "chromium-140.0 · 격리 검증 완료 · 감사 #86602",
        previewDesc: "정상 운영 대시보드 상태 확인 증적입니다. 3종 검증 지문(DOM·텍스트·스크린샷) 모두 일치하며 보안 위협이 탐지되지 않았습니다."
      }
    ];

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
      if (isEvidenceLiveMode()) hydrateEvidencePanel("browser-evidence");
      flashButtonFeedback(document.getElementById("evBeReset"), "초기화됨 ✓", 1300);
      showToast("웹 수집 기록 필터를 초기화했습니다.");
    }

    function syncBrowserFilterControls(visibleCount) {
      var countEl = document.getElementById("evBeCount");
      if (countEl) {
        countEl.textContent = isEvidenceLiveMode()
          ? ("표시 " + visibleCount + " / 실측 " + ARTIFACTS.length + "건")
          : ("표시 " + visibleCount + " / Sample " + ARTIFACTS.length + "건");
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
        if (isEvidenceLiveMode() && livePanelStatus["browser-evidence"] === "not-measured") {
          actions.push(mk("button", {
            type: "button",
            className: "cs-btn cs-btn-sm cs-btn-accent",
            "data-action-surface": "none",
            text: "다시 시도",
            onClick: function () { hydrateEvidencePanel("browser-evidence"); }
          }));
          actions.push(mk("button", {
            type: "button",
            className: "cs-btn cs-btn-sm",
            "data-action-surface": "none",
            text: "Sample 체험 보기",
            onClick: switchToSamplePreview
          }));
        } else if (isLiveZero) {
          actions.push(mk("button", {
            type: "button",
            className: "cs-btn cs-btn-sm",
            "data-action-surface": "none",
            text: "Sample 체험 보기",
            onClick: switchToSamplePreview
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
              ? "현재 운영 환경에 저장된 외부 웹 수집 아티팩트가 없습니다. 외부 웹 수집이 실행되면 원문 HTML·스크립트 실행을 차단하고 민감정보 마스킹 후 3종 지문(스크린샷·텍스트·화면 구조)과 법적 보류 정책을 자동 기록합니다."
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
      if (isEvidenceLiveMode() && livePanelStatus["browser-evidence"] === "loading") {
        setPanelBusy("browser-evidence", true);
        renderBrowserEmpty(
          "웹 수집 기록 불러오는 중...",
          "격리 브라우저 수집 보관소에서 실측 아티팩트를 조회하고 있습니다.",
          "실측 조회 중",
          "실시간 웹 수집 기록을 불러오는 중입니다...",
          false,
          false
        );
        return;
      }
      setPanelBusy("browser-evidence", false);
      if (isEvidenceLiveMode() && livePanelStatus["browser-evidence"] === "not-measured") {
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
        var isLiveEmpty = ARTIFACTS.length === 0 && isEvidenceLiveMode() && !hasBeFilter;
        renderBrowserEmpty(
          isLiveEmpty ? "저장된 웹 수집 아티팩트 없음 (0건 · 실측)" : "조건에 맞는 웹 수집 기록 없음",
          isLiveEmpty
            ? "현재 웹 수집 보관소에 저장된 아티팩트가 없습니다. 외부 웹 수집이 발생하면 3종 검증 지문이 자동 기록됩니다."
            : "필터를 초기화하거나 다른 검색 조건을 입력해 아티팩트를 선택하세요.",
          isLiveEmpty ? "안전 경계 활성 · 0건" : "일치 항목 없음",
          isLiveEmpty
            ? "실시간 조회 완료 · 보관 아티팩트 0건"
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

      document.getElementById("evBePreviewDesc").textContent = item.previewDesc;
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
      renderHighlightedCodeInto(
        document.getElementById("evBeJsonBlock"),
        JSON.stringify({
          artifact_id: item.id,
          source_host: item.host,
          final_host: item.finalHost,
          policy: item.policy,
          retention: item.retention,
          injection_blocked_count: item.injectionCount,
          digests_present: item.digests,
          content_digest_sha256: item.hash,
          raw_html_exposed: false
        }, null, 2),
        "json",
        { title: "아티팩트 검증 지문 메타 (원문 비노출 · JSON)", maxHeight: "180px" }
      );
    }

    var onBeSearchDebounced = debounce(function () {
      syncEvidenceUrlParams({ q: beState.q.trim() || null });
      renderBrowserEvidence();
      if (isEvidenceLiveMode()) hydrateEvidencePanel("browser-evidence");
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
        if (isEvidenceLiveMode()) hydrateEvidencePanel("browser-evidence");
      }
    });
    document.getElementById("evBeRetention").addEventListener("change", function (e) {
      beState.retention = e.target.value;
      syncEvidenceUrlParams({ retention: beState.retention === "all" ? null : beState.retention });
      renderBrowserEvidence();
      if (isEvidenceLiveMode()) hydrateEvidencePanel("browser-evidence");
    });
    document.getElementById("evBeFinding").addEventListener("change", function (e) {
      beState.finding = e.target.value;
      syncEvidenceUrlParams({ finding: beState.finding === "all" ? null : beState.finding });
      renderBrowserEvidence();
      if (isEvidenceLiveMode()) hydrateEvidencePanel("browser-evidence");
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

    /* 5. CONVERSATION SEARCH */
    var SAMPLE_CONVERSATIONS = [
      {
        id: "conv-9102", title: "conv-9102 · pg-orders-kr 커넥션 풀 급증 원인", channel: "web (운영 콘솔)",
        time: "2026-11-25 19:34:00 UTC", shortTime: "19:34", tone: "live", status: "근거 완료", roles: ["operator", "assistant"],
        corr: "corr-8a91f", incident: { id: "INC-2026-1142", title: "checkout-api 503 급증 및 커넥션 풀 포화", status: "대응 중", tone: "sre" },
        refs: ["audit:86641", "audit:86640", "rca:RCA-2026-441", "metric:pg_active_conn"],
        before: [
          { role: "operator", author: "운영자", time: "19:33:12", text: "prod-aks-02와 pg-orders-kr 지금 상태 이상 없어?" },
          { role: "assistant", author: "Bragi", icon: "/agent-icons/bragi.svg", time: "19:33:16", text: "Heimdall 최신 스냅샷 기준으로 pg-orders-kr 활성 커넥션이 98/100까지 급증해 경보 임계치를 넘겼습니다." }
        ],
        turns: [
          { role: "operator", author: "운영자", time: "19:34:00", text: "pg-orders-kr 커넥션 풀 급증 원인이 방금 배포된 Rev#4810 때문인지 근거와 함께 확인해 줘." },
          { role: "assistant", author: "Bragi", icon: "/agent-icons/bragi.svg", time: "19:34:05", text: "Mimir 원인 분석 결과 배포 Rev#4810의 비동기 예외 경로에서 커넥션 해제 누락이 확인되었습니다(신뢰도 0.91 · 감사 #86605). 동시에 발생한 cdn-cache-warmup은 온톨로지 의존성이 없어 원인에서 제외했습니다. 롤백 및 노드풀 증설은 고위험(A3) 작업이므로 담당자 승인 요청 #8841에 연결해 두었습니다." }
        ],
        after: [
          { role: "operator", author: "운영자", time: "19:35:02", text: "좋아, 담당자 승인 #8841에서 승인 검토할게." }
        ]
      },
      {
        id: "conv-9098", title: "conv-9098 · kv-prod-kr 방화벽 예외 만료 조치", channel: "teams (운영 채널)",
        time: "2026-11-25 19:22:00 UTC", shortTime: "19:22", tone: "human", status: "승인 연계", roles: ["operator", "assistant"],
        corr: "corr-8a90c", incident: { id: "INC-2026-1139", title: "kv-prod-kr 만료 IP 예외 잔존 경보", status: "승인 대기", tone: "human" },
        refs: ["audit:86639", "hil:HIL-8839", "policy:rego.kv.no_expired_exception"],
        before: [{ role: "operator", author: "운영자", time: "19:20:40", text: "kv-prod-kr에 오늘 만료되는 방화벽 예외가 남아 있나?" }],
        turns: [
          { role: "operator", author: "운영자", time: "19:22:00", text: "만료된 임시 IP 예외를 회수하면 checkout-api 커넥션이나 비밀 조회에 영향이 없는지 확인하고 승인 요청 올려 줘." },
          { role: "assistant", author: "Bragi", icon: "/agent-icons/bragi.svg", time: "19:22:07", text: "Muninn 온톨로지 조회 결과 checkout-api와 billing-worker는 모두 사설 엔드포인트(Private Endpoint)로 통신 중이어서 공용 IP 예외 회수 시 서비스 영향이 없습니다. Forseti 보안 정책에 따라 자동 실행은 차단하고 담당자 승인 요청 #8839를 생성했습니다." }
        ],
        after: [{ role: "assistant", author: "Var", icon: "/agent-icons/var.svg", time: "19:22:09", text: "운영 이력 #86639에 사전 의도 봉인을 완료했습니다." }]
      },
      {
        id: "conv-9081", title: "conv-9081 · kr-central-redis 메모리 회수 결과", channel: "web (운영 콘솔)",
        time: "2026-11-25 19:39:05 UTC", shortTime: "19:39", tone: "live", status: "검증 완료", roles: ["operator", "assistant"],
        corr: "corr-8a88b", incident: { id: "INC-2026-1135", title: "kr-central-redis 메모리 89% 도달", status: "해결됨", tone: "live" },
        refs: ["audit:86638", "audit:86637", "trace:corr-8a88b"],
        before: [{ role: "operator", author: "운영자", time: "19:37:30", text: "Redis 메모리 알람 들어왔는데 자동 정리 적용됐어?" }],
        turns: [
          { role: "operator", author: "운영자", time: "19:39:05", text: "kr-central-redis 만료 캐시 정리 후 실제 메모리 회복 수치와 세션 영향 여부를 알려 줘." },
          { role: "assistant", author: "Bragi", icon: "/agent-icons/bragi.svg", time: "19:39:09", text: "Thor가 만료 TTL 캐시만 정리한 뒤 Vidar 독립 관측으로 메모리 사용률이 89.4%에서 61.2%로 안정화된 것을 확인했습니다(감사 #86638). 세션 키 prefix는 제외되어 사용자 세션 끊김은 0건입니다." }
        ],
        after: []
      },
      {
        id: "conv-9064", title: "conv-9064 · 주간 비용 거버넌스 미수집 원천 확인", channel: "web (운영 콘솔)",
        time: "2026-11-24 11:12:00 UTC", shortTime: "11-24", tone: "sre", status: "부분 근거", roles: ["operator", "assistant"],
        corr: "corr-8a81d", incident: { id: "해당 없음", title: "정기 비용 거버넌스 점검 질의", status: "관측 전용", tone: "neutral" },
        refs: ["report:weekly-operations-2026-w48", "audit:86636"],
        before: [],
        turns: [
          { role: "operator", author: "운영자", time: "11:12:00", text: "이번 주 운영 보고서에 FOCUS 비용 원천이 왜 0원이 아니라 미수집으로 나와?" },
          { role: "assistant", author: "Njord", icon: "/agent-icons/njord.svg", time: "11:12:04", text: "FDAI 측정 원칙에 따라 수집 파이프라인이 아직 연결되지 않은 FOCUS 비용 내보내기 원천은 0원으로 대체하지 않고 미수집(unavailable) 상태로 명시합니다. 현재 확정된 유휴 리소스 절감 후보($4,820/월)만 실측 근거로 집계했습니다." }
        ],
        after: []
      }
    ];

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
            mk("span", { className: "cell-mono", text: turn.time })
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
          mk("span", { className: "cell-mono", text: turn.time })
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
      document.getElementById("evConvRefs").replaceChildren(
        mk("span", { className: "cell-muted", style: { fontSize: "12px" }, text: "참조 근거 없음" })
      );
      document.getElementById("evConvMetaId").textContent = "-";
      var metaSum = document.getElementById("evConvMetaSummary");
      if (metaSum) metaSum.textContent = "-";
      document.getElementById("evConvMetaChannel").textContent = "-";
      document.getElementById("evConvMetaTime").textContent = "-";
      document.getElementById("evConvMetaEvidence").replaceChildren(
        mk("span", { className: "cell-muted", style: { fontSize: "12px" }, text: "연결된 실행 기록 없음" })
      );
      document.getElementById("evConvIncidentCard").replaceChildren(
        mk("span", { className: "cell-muted", style: { fontSize: "12px" }, text: "연결된 장애 카드 없음" })
      );
    }

    function renderConversations() {
      var listEl = document.getElementById("evConvList");
      var countEl = document.getElementById("evConvCount");
      if (isEvidenceLiveMode() && livePanelStatus["conversation-search"] === "loading") {
        setPanelBusy("conversation-search", true);
        countEl.textContent = "대화 전달 이력 불러오는 중...";
        listEl.replaceChildren(mk("div", { className: "ev-empty-box" }, [mk("span", { text: "실시간 대화 이력을 불러오는 중입니다..." })]));
        clearConversationDetail("대화 이력 불러오는 중...", "알림 전송 이력 원장에서 실측 데이터를 조회하고 있습니다.", "실측 조회 중");
        return;
      }
      setPanelBusy("conversation-search", false);
      if (isEvidenceLiveMode() && livePanelStatus["conversation-search"] === "not-measured") {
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
              { label: "다시 시도", accent: true, onClick: function () { hydrateEvidencePanel("conversation-search"); } },
              { label: "Sample 체험 보기", onClick: switchToSamplePreview }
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

      var convCountMsg = isEvidenceLiveMode()
        ? ("일치 대화 " + safeFormatNumber(list.length) + " / 실측 " + safeFormatNumber(CONVERSATIONS.length) + "건 · PostgreSQL 전달 기록")
        : ("일치 대화 " + safeFormatNumber(list.length) + "건 · Sample 표본 (색인 " + safeFormatNumber(1084) + "턴)");
      countEl.textContent = convCountMsg;
      if (q || convState.role !== "all" || convState.mode !== "terms") {
        announceEvidenceLive(convCountMsg);
      }

      if (list.length === 0) {
        var hasConvFilter = !!(q || convState.role !== "all" || convState.mode !== "terms" || convActorQ || convStatusQ || (convSevQ && convSevQ !== "all"));
        var isConvLiveZero = CONVERSATIONS.length === 0 && isEvidenceLiveMode() && !hasConvFilter;
        var emptyMsg = isConvLiveZero
          ? "수집된 대화 전달 기록이 없습니다 (0건 · 실측)."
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
          convActs.push({ label: "Sample 체험 보기", onClick: switchToSamplePreview });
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
      renderHighlightedCodeInto(
        document.getElementById("evConvJsonBlock"),
        JSON.stringify({
          conversation_id: item.id,
          correlation_id: item.corr || null,
          channel: item.channel || null,
          status: item.status || null,
          recorded_at: item.time || null,
          references: Array.isArray(item.refs) ? item.refs : [],
          secret_masking: true
        }, null, 2),
        "json",
        { title: "대화 근거 메타 (JSON)", maxHeight: "170px" }
      );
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
            if (isEvidenceLiveMode()) {
              hydrateEvidencePanel("trace", item.corr);
            } else if (TRACES[item.corr]) {
              document.getElementById("evTraceSelector").value = item.corr;
              traceState.id = item.corr;
              traceState.spanIdx = TRACES[item.corr].defaultSpan || 0;
              renderTrace();
            }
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
              if (isEvidenceLiveMode()) {
                fetchLiveAudit({ append: false, correlationId: item.corr });
              } else {
                renderAuditList();
              }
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
        convEvidenceNodes
      );

      var incTitleEl = document.getElementById("evConvIncidentTitle");
      var hasLinkedIncident = !!(item.incident && item.incident.isIncident !== false && item.incident.id && /^INC-/i.test(String(item.incident.id)));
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
      if (isEvidenceLiveMode()) hydrateEvidencePanel("conversation-search");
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
        if (isEvidenceLiveMode()) hydrateEvidencePanel("conversation-search");
      } else if (e.key === "Escape") {
        e.preventDefault();
        if (convState.q || e.target.value) {
          convState.q = "";
          e.target.value = "";
          syncEvidenceUrlParams({ q: null });
          renderConversations();
          if (isEvidenceLiveMode()) hydrateEvidencePanel("conversation-search");
          showToast("대화 검색어를 초기화했습니다.");
        }
      }
    });
    document.getElementById("evConvMode").addEventListener("change", function (e) {
      convState.mode = e.target.value;
      syncEvidenceUrlParams({ mode: convState.mode === "terms" ? null : convState.mode });
      renderConversations();
      if (isEvidenceLiveMode()) hydrateEvidencePanel("conversation-search");
    });
    document.getElementById("evConvRole").addEventListener("change", function (e) {
      convState.role = e.target.value;
      syncEvidenceUrlParams({ role: convState.role === "all" ? null : convState.role });
      renderConversations();
      if (isEvidenceLiveMode()) hydrateEvidencePanel("conversation-search");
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
      if (isEvidenceLiveMode()) hydrateEvidencePanel("conversation-search");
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

    /* 6. REPORTS */
    var SAMPLE_REPORTS = [
      {
        id: "weekly-operations-2026-w48", category: "종합 운영 요약", title: "주간 자율 운영 현황 보고서 (예시)", version: "v2.1",
        tone: "sre", status: "일부 미수집", availLabel: "일부 항목 미수집 · 클라우드 청구서 데이터 연동 전",
        provKind: "시연용 예시 데이터 (미수집 1건 분리 표기)", hashBase: "sha256:sample",
        scopeQualifier: "시연용 예시 · 3개 가상 구독 범위 기준",
        executiveHighlights: [
          "규칙 기반 자동 처리율 99.1%를 유지하며 42건의 조치에 대해 결과 검증을 100% 통과했습니다.",
          "담당자 승인 요청 1건(승인 요청 #8841 · 고위험 노드풀 증설)이 대기 중이며, 파괴적 변경 정책 위반·우회는 0건입니다.",
          "외부 청구서 데이터는 아직 연동 전이므로 비용 절감 수치를 0원으로 표시하지 않고 미수집 항목으로 분리했습니다."
        ],
        scorecards: [
          { area: "서비스 안정성", headline: "결과 검증 42 / 42 통과", detail: "원인 분석 확인 13건 · 판단 보류 1건", scopeLabel: "최근 7일 · 예시", tone: "live" },
          { area: "변경 안전 · 자동화 통제", headline: "정책 위반 0건", detail: "규칙 기반 처리 99.1% · 운영 이력 누락 0건", scopeLabel: "최근 7일 · 예시", tone: "live" },
          { area: "보안 · 설정 준수 위험", headline: "승인 대기 1건 (고위험)", detail: "prod-aks-02 노드풀 증설 승인 요청 #8841", scopeLabel: "최근 7일 · 예시", tone: "human" },
          { area: "자산 · 비용 관리", headline: "청구서 데이터 미수집", detail: "클라우드 청구서 연동 대기 (0 표시 금지)", scopeLabel: "3개 구독 · 예시", tone: "neutral" }
        ],
        decisions: [
          { kind: "승인 대기", tone: "human", title: "prod-aks-02 노드풀 증설(3→5) 최종 승인 (요청 #8841)", reason: "고위험 변경 · 승인자와 실행자 분리 필수", impact: "prod-core-kr 주문 워크로드", owner: "운영 승인자 (김운영)", dueAt: "2026-11-26 20:00 UTC" },
          { kind: "검토 권고", tone: "sre", title: "외부 청구서 데이터 연동 일정 확정", reason: "비용 관리 지표 미수집 상태 해소", impact: "전체 3개 구독 비용 가시성", owner: "담당자 미배정 (비용 담당)", dueAt: "차주 정기 점검 전" }
        ],
        charts: {
          scope_distribution: [
            { label: "prod-core-kr", value: 142, unit: "개" },
            { label: "prod-data-platform", value: 98, unit: "개" },
            { label: "sec-shared-hub", value: 64, unit: "개" }
          ],
          autonomy_breakdown: [
            { label: "모니터링 전용", value: 840, tone: "auto", unit: "건" },
            { label: "승인 후 실행", value: 182, tone: "human", unit: "건" },
            { label: "자동 실행", value: 62, tone: "live", unit: "건" }
          ],
          risk_breakdown: [
            { label: "담당자 승인 대기", value: 1, tone: "human", unit: "건" },
            { label: "원인 분석 보류", value: 1, tone: "sre", unit: "건" },
            { label: "정책 위반 · 우회", value: 0, tone: "live", unit: "건" }
          ],
          coverage_rings: [
            { label: "결과 검증 통과율", completed: 42, total: 42, unit: "건", tone: "live", note: "42 / 42건 통과" },
            { label: "규칙 기반 자동 처리", completed: 99, total: 100, unit: "%", tone: "auto", note: "99.1% 규칙 처리" },
            { label: "운영 이력 무결성", completed: 1, total: 1, unit: "", tone: "live", status_label: "정상 검증됨", note: "누락 0건" }
          ]
        },
        blindSpots: [
          { area: "클라우드 청구서 데이터 집계", status: "미수집 (연동 대기)", reason: "외부 청구서 데이터 미연동으로 0원으로 표시하지 않았습니다.", recommendation: "Azure 비용 내보내기 저장소 연동을 완료하세요." }
        ],
        metricsByWin: {
          "7d": [
            { k: "규칙 기반 자동 처리율", v: "99.1%", note: "사전 정의 규칙 기준", unavail: false },
            { k: "정책 위반 · 우회", v: "0건", note: "안전 기준 100% 유지", unavail: false },
            { k: "클라우드 청구서 집계", v: "미수집", note: "0원으로 표시하지 않음", unavail: true }
          ],
          "30d": [
            { k: "규칙 기반 자동 처리율", v: "98.8%", note: "최근 30일 누적 기준", unavail: false },
            { k: "정책 위반 · 우회", v: "0건", note: "안전 기준 100% 유지", unavail: false },
            { k: "클라우드 청구서 집계", v: "미수집", note: "연결 대기 중", unavail: true }
          ],
          "90d": [
            { k: "규칙 기반 자동 처리율", v: "98.4%", note: "분기 누적 기준", unavail: false },
            { k: "정책 위반 · 우회", v: "0건", note: "안전 기준 100% 유지", unavail: false },
            { k: "클라우드 청구서 집계", v: "미수집", note: "연결 대기 중", unavail: true }
          ]
        },
        rows: [
          { item: "결과 검증", owner: "결과 검증", result: "42 / 42 통과", asOf: "2026-11-25 19:38 UTC" },
          { item: "기록 위변조 검증", owner: "기록 관리", result: "86,641건 · 누락 0건", asOf: "2026-11-25 19:41 UTC" },
          { item: "클라우드 청구서 연동", owner: "비용 관리", result: "미수집", asOf: "미기록" }
        ],
        sources: [
          { name: "운영 이력 (기록 관리)", state: "사용 가능", tone: "live", asOf: "2026-11-25 19:41 UTC" },
          { name: "실행 추적", state: "사용 가능", tone: "live", asOf: "2026-11-25 19:41 UTC" },
          { name: "결과 검증 관측", state: "사용 가능", tone: "live", asOf: "2026-11-25 19:38 UTC" },
          { name: "클라우드 청구서 데이터", state: "미수집", tone: "neutral", asOf: "연결 대기" }
        ]
      },
      {
        id: "chaos-enforce-results-2026-11", category: "복원력 검증", title: "카오스 복원력 실험 결과 보고서", version: "v1.4",
        tone: "live", status: "검증 완료", availLabel: "전체 근거 준비됨 (실측)",
        provKind: "실측 근거 (Measured · 전용 테스트 범위)", hashBase: "sha256:5d21a8e47c901b3f66a2e018c77b93a4d118",
        metricsByWin: {
          "7d": [
            { k: "장애 주입 · 감지", v: "8 / 8 (100%)", note: "Loki 주입 · Heimdall 감지", unavail: false },
            { k: "자동 롤백 성공", v: "8 / 8 (평균 19초)", note: "Thor 롤백 · Vidar 검증", unavail: false },
            { k: "멀티 리전 페일오버", v: "데이터 없음 (미수집)", note: "이번 주 실험 범위 외", unavail: true }
          ],
          "30d": [
            { k: "장애 주입 · 감지", v: "26 / 26 (100%)", note: "월간 카오스 캠페인", unavail: false },
            { k: "자동 롤백 성공", v: "26 / 26 (평균 21초)", note: "중단 조건 100% 작동", unavail: false },
            { k: "멀티 리전 페일오버", v: "데이터 없음 (미수집)", note: "승인 대기 일정", unavail: true }
          ],
          "90d": [
            { k: "장애 주입 · 감지", v: "74 / 74 (100%)", note: "분기 누적 복원력", unavail: false },
            { k: "자동 롤백 성공", v: "74 / 74 (평균 22초)", note: "회귀 누출 0건", unavail: false },
            { k: "멀티 리전 페일오버", v: "데이터 없음 (미수집)", note: "미실시 (0 대체 금지)", unavail: true }
          ]
        },
        rows: [
          { item: "AKS 파드 강제 종료 시나리오", owner: "Loki · Thor", result: "감지 6초 · 복구 18초", asOf: "2026-11-25 08:30 UTC" },
          { item: "Redis 지연 주입 시나리오", owner: "Loki · Vidar", result: "감지 4초 · 복구 14초", asOf: "2026-11-24 08:30 UTC" },
          { item: "멀티 리전 페일오버", owner: "Odin", result: "데이터 없음 (미수집)", asOf: "미실시" }
        ],
        sources: [
          { name: "chaos-runner (Loki)", state: "사용 가능", tone: "live", asOf: "2026-11-25 08:30 UTC" },
          { name: "audit (Saga 원장)", state: "사용 가능", tone: "live", asOf: "2026-11-25 08:30 UTC" },
          { name: "multi-region-dr", state: "미수집 (unavailable)", tone: "neutral", asOf: "미실시" }
        ]
      },
      {
        id: "incident-rca-dossier-441", category: "장애 · RCA", title: "인시던트 RCA-2026-441 감사 보고서", version: "v1.0",
        tone: "live", status: "근거 확정", availLabel: "근거 확정 (신뢰도 0.91)",
        provKind: "실측 인과 그래프 + 감사 인용 4건", hashBase: "sha256:3b90f124e8a67c50129d4b71a20e88c3f410",
        metricsByWin: {
          "7d": [
            { k: "인과 신뢰도", v: "0.91 (T1 검증)", note: "Rev#4810 -> 풀 포화 -> 503", unavail: false },
            { k: "배제된 비인과 이벤트", v: "2건 분리", note: "cdn-warmup · nightly-backup", unavail: false },
            { k: "패킷 손실 원천 지표", v: "데이터 없음 (미수집)", note: "보류 가설 #2 사유", unavail: true }
          ],
          "30d": [
            { k: "인과 신뢰도", v: "0.91 (T1 검증)", note: "단일 장애 도시에 고정", unavail: false },
            { k: "배제된 비인과 이벤트", v: "2건 분리", note: "상관 != 인과 원칙", unavail: false },
            { k: "패킷 손실 원천 지표", v: "데이터 없음 (미수집)", note: "보류 가설 #2 사유", unavail: true }
          ],
          "90d": [
            { k: "인과 신뢰도", v: "0.91 (T1 검증)", note: "단일 장애 도시에 고정", unavail: false },
            { k: "배제된 비인과 이벤트", v: "2건 분리", note: "상관 != 인과 원칙", unavail: false },
            { k: "패킷 손실 원천 지표", v: "데이터 없음 (미수집)", note: "보류 가설 #2 사유", unavail: true }
          ]
        },
        rows: [
          { item: "근본 원인: orders-service Rev#4810", owner: "Mimir", result: "신뢰도 0.94 (+14.2s 선행)", asOf: "2026-11-25 19:31 UTC" },
          { item: "권고 조치: Rev#4809 롤백 (A3)", owner: "Var", result: "담당자 승인 요청 #8841 등록", asOf: "2026-11-25 19:41 UTC" },
          { item: "보류 가설: 네트워크 패킷 손실", owner: "Mimir", result: "데이터 없음 (미수집)", asOf: "미기록" }
        ],
        sources: [
          { name: "rca-engine (Mimir)", state: "사용 가능", tone: "live", asOf: "2026-11-25 19:38 UTC" },
          { name: "audit (Saga 원장)", state: "사용 가능", tone: "live", asOf: "2026-11-25 19:41 UTC" },
          { name: "packet-loss-telemetry", state: "미수집 (unavailable)", tone: "neutral", asOf: "미연결" }
        ]
      },
      {
        id: "monthly-compliance-cost-2026-11", category: "거버넌스 · 비용", title: "월간 감사 · 비용 거버넌스 보고서", version: "v3.0",
        tone: "human", status: "검토 대기", availLabel: "부분 근거 · 외부 과금 내보내기 대기",
        provKind: "실측 운영 이력 + 유휴 자원 후보 집계", hashBase: "sha256:7e14c903a2b86d415f0c9e7218ab4d60c992",
        metricsByWin: {
          "7d": [
            { k: "식별된 월 절감 후보", v: "$4,820 / 월", note: "유휴 노드 · 미연결 디스크 실측", unavail: false },
            { k: "승인·실행 분리 준수", v: "100% (481건)", note: "정책 위반 0건", unavail: false },
            { k: "실제 청구서 대조", v: "데이터 없음 (미수집)", note: "월말 정산 파일 대기", unavail: true }
          ],
          "30d": [
            { k: "식별된 월 절감 후보", v: "$14,260 / 월", note: "3개 구독 합산 후보", unavail: false },
            { k: "승인·실행 분리 준수", v: "100% (1,620건)", note: "정책 위반 0건", unavail: false },
            { k: "실제 청구서 대조", v: "데이터 없음 (미수집)", note: "월말 정산 파일 대기", unavail: true }
          ],
          "90d": [
            { k: "식별된 분기 절감 후보", v: "$39,400 / 분기", note: "검토 완료 기준", unavail: false },
            { k: "승인·실행 분리 준수", v: "100% (4,812건)", note: "정책 위반 0건", unavail: false },
            { k: "실제 청구서 대조", v: "데이터 없음 (미수집)", note: "분기 정산 파일 대기", unavail: true }
          ]
        },
        rows: [
          { item: "승인·실행 분리 감사", owner: "Forseti · Saga", result: "100% 준수 · 위반 0건", asOf: "2026-11-25 09:00 UTC" },
          { item: "유휴 리소스 절감 후보", owner: "Njord", result: "$4,820/월 후보 도출", asOf: "2026-11-25 08:45 UTC" },
          { item: "Azure 실제 청구서 대조", owner: "Njord", result: "데이터 없음 (미수집)", asOf: "정산 대기" }
        ],
        sources: [
          { name: "audit (Saga 원장)", state: "사용 가능", tone: "live", asOf: "2026-11-25 09:00 UTC" },
          { name: "finops-advisor (Njord)", state: "사용 가능", tone: "live", asOf: "2026-11-25 08:45 UTC" },
          { name: "azure-billing-invoice", state: "미수집 (unavailable)", tone: "neutral", asOf: "정산 대기" }
        ]
      }
    ];

    var REPORTS = [];
    var repState = { selectedId: "", q: "", win: "7d", scope: "all", lang: "", status: "", severity: "", actor: "", sortKey: "", sortDir: "asc" };
    var reportHashCache = {};
    var reportHashGen = 0;
    var repPdfBusy = false;
    var repPrintBusy = false;

    function buildReportExportSnapshot(rep) {
      return {
        schema_version: "v4",
        export_mode: isEvidenceLiveMode() ? "live" : "sample",
        sample_boundary: !isEvidenceLiveMode(),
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

