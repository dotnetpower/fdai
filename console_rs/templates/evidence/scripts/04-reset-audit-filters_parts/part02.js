    function renderRca() {
      if (window.fdaiTip) window.fdaiTip.hide();
      if (livePanelStatus.rca === "loading") {
        setPanelBusy("rca", true);
        renderRcaEmpty("원인 분석 불러오는 중...", "실시간 장애 원장 및 상태 전이 기록에서 분석 데이터를 조회하고 있습니다.", "실측 조회 중");
        return;
      }
      setPanelBusy("rca", false);
      if (livePanelStatus.rca === "not-measured") {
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
            mk("button", { type: "button", className: "cs-btn cs-btn-sm", "data-action-surface": "none", text: "필터 초기화", onClick: resetRcaQueueFilters })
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
                rcaState.selectedHypIdx = null;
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
                    rcaState.selectedHypIdx = null;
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
        var emptyInspSum = document.getElementById("evRcaInspectorSummary");
        if (emptyInspSum) {
          emptyInspSum.replaceChildren(
            mk("div", { className: "insp-title", text: "요약" }),
            mk("div", { className: "cell-muted", style: { fontSize: "12.5px" }, text: "필터 조건에 맞는 사건이 없습니다." })
          );
        }
        evNameInspector(document.getElementById("evRcaInspector"), "원인 분석 상세");
        ["evRcaAbstained", "evRcaCitations", "evRcaLinkedHil", "evRcaActions", "evRcaTracking"].forEach(function (id) {
          document.getElementById(id).replaceChildren();
        });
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
              mk("div", { className: "ev-rca-gate-detail", text: (window.fdaiIsEn && window.fdaiIsEn()) ? (g.detail || g.detail_ko || "") : (g.detail_ko || g.detail || "") })
            ]);
          })
        );
      }

      var rcaSvgWrap = document.getElementById("evRcaSvgWrap");
      var rcaLangTag = (window.fdaiV1I18n && typeof window.fdaiV1I18n.isEn === "function" && window.fdaiV1I18n.isEn()) ? "en" : "ko";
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

      var edgesLayer = mkSvg("g", { "class": "ev-rca-edges-layer", "data-svg-layer": "edges" });
      var nodesLayer = mkSvg("g", { "class": "ev-rca-nodes-layer", "data-svg-layer": "nodes" });
      svg.appendChild(edgesLayer);
      svg.appendChild(nodesLayer);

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
        edgesLayer.appendChild(mkSvg("g", {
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
              rcaState.selectedHypIdx = null;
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
          rcaState.selectedHypIdx = null;
          if (rcaState.caseId) setUrlSelectedItem("rca:" + rcaState.caseId, { extraParams: { node: n.id } });
          renderRca();
        }
        var nodeChildren = [
          mkSvg("rect", {
            x: n.x, y: 24, width: 196, height: 156, rx: 4,
            fill: sel ? "var(--cs-shade, #f1f5f9)" : "var(--cs-card, #ffffff)",
            "fill-opacity": "1",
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
        nodesLayer.appendChild(mkSvg("g", {
          "class": "ev-rca-node" + (sel ? " is-selected" : ""),
          tabindex: "0",
          role: "button",
          "data-rca-node": n.id,
          "data-item-id": "rca:" + rcaState.caseId + ":" + n.id,
          "aria-selected": String(sel),
          "aria-pressed": String(sel),
          "data-ut-tip": (n.title || "") + (n.sub ? (" · " + n.sub) : ""),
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
      if (typeof window.fdaiEnforceSvgEdgeBehindNode === "function") {
        window.fdaiEnforceSvgEdgeBehindNode(document.getElementById("evRcaWb"));
      }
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
            hList.map(function (h, hIdx) {
              var hTone = h.verdict === "adopted" ? "live" : (h.verdict === "refuted" ? "neutral" : "human");
              var hKindTxt = h.verdict === "adopted"
                ? "인과 가설 (채택)"
                : (h.verdict === "refuted" ? "상관 신호 (반증 기각)" : "상관·후보 가설 (보류)");
              var isHypOn = rcaState.selectedHypIdx === hIdx;
              function selectHypothesisRow() {
                rcaState.selectedHypIdx = hIdx;
                renderRca();
              }
              return mk("tr", {
                className: "ev-rca-hyp-row" + (isHypOn ? " is-selected" : ""),
                tabindex: "0",
                "aria-selected": String(isHypOn),
                "data-rca-hyp-idx": String(hIdx),
                onClick: selectHypothesisRow,
                onKeydown: function (ev) {
                  if (ev.key === "Enter" || ev.key === " ") {
                    ev.preventDefault();
                    selectHypothesisRow();
                  }
                }
              }, [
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
          blastEl.replaceChildren(mk("span", { className: "cell-muted", text: "영향 범위 정보 미측정" }));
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
          mk("span", { text: "원인에서 제외한 이벤트가 기록되지 않았습니다." })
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
              "data-ut-meta": "인과 경로 없음 · 클릭하여 상세 확인",
              "data-ut-tone": "neutral",
              onClick: function () {
                rcaState.selectedId = ex.id;
                rcaState.selectedHypIdx = null;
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
      var hypListForDetail = Array.isArray(c.competingHypotheses) ? c.competingHypotheses : [];
      var selectedHyp = (typeof rcaState.selectedHypIdx === "number" && hypListForDetail[rcaState.selectedHypIdx])
        ? hypListForDetail[rcaState.selectedHypIdx]
        : null;
      var detailEl = document.getElementById("evRcaNodeDetail");
      function makeRcaInspKv(label, value, fullTip) {
        var valStr = value || "-";
        var tipStr = fullTip ? String(fullTip) : (valStr.indexOf("…") !== -1 || valStr.length > 36 ? valStr : null);
        return mk("div", { className: "drawer-kv-cell insp-kv" }, [
          mk("dt", { text: label }),
          mk("dd", { className: "insp-kv-wrap", "data-ut-tip": tipStr, text: valStr })
        ]);
      }
      function makeRcaAskChatBtn(titleText, reasonText, entityId) {
        return mk("button", {
          type: "button",
          className: "cs-btn cs-btn-sm",
          "data-action-surface": "chat",
          text: "이 항목 채팅으로 질문",
          "data-ut-title": "이 항목 채팅으로 질문",
          "data-ut-body": "현재 선택된 원인 분석 항목의 실측 근거와 권장 조치를 묻는 질문을 채팅 입력칸에 채웁니다. 내용을 확인한 뒤 전송하세요.",
          "data-ut-tone": "auto",
          onClick: function (ev) {
            ev.preventDefault();
            ev.stopPropagation();
            var ctx = buildEvidenceChatContext();
            var promptTxt = evTr(ctx.prompt);
            if (typeof window.fdaiAskChatWithContext === "function") {
              window.fdaiAskChatWithContext({
                prompt: promptTxt,
                title: titleText || ctx.focusContext.display_title,
                reason: reasonText || ctx.focusContext.raw_reason,
                source_domain: "evidence",
                source_panel: "rca",
                entity_id: entityId || ctx.focusContext.entity_id
              });
              flashButtonFeedback(ev.currentTarget, "채팅 연결됨 ✓", 1400);
              return;
            }
            injectEvidenceChatContext(ev.currentTarget);
          }
        });
      }
      var rcaCaseTimeTxt = c.openedAt ? safeFormatTimezone(c.openedAt, "full") : "시각 미측정";
      /* An item with its own record shows the time and resource of that record, never those of the incident. */
      var rcaItemTimeTxt = function (item) { return evItemTimeText(item, rcaCaseTimeTxt, function (at) { return safeFormatTimezone(at, "full"); }); };
      var rcaCaseSevTxt = c.severityRaw ? hzSeverity(c.severityRaw) : (c.badgeLabel || "확인 중");
      var rcaCaseTargetTxt = (c.blastRadius && c.blastRadius.targetLabel) ? c.blastRadius.targetLabel : (selectedNode ? selectedNode.title : "대상 미지정");
      if (selectedHyp) {
        var hypVerdictTone = selectedHyp.verdict === "adopted" ? "live" : (selectedHyp.verdict === "refuted" ? "neutral" : "human");
        var hypKindTxt = selectedHyp.verdict === "adopted"
          ? "인과 가설 (채택)"
          : (selectedHyp.verdict === "refuted" ? "상관 신호 (반증 기각)" : "상관·후보 가설 (보류)");
        var hypVerdictLbl = selectedHyp.verdictLabel || selectedHyp.verdict_label || hypKindTxt;
        var hypSupporting = selectedHyp.supporting || "-";
        var hypRefuting = selectedHyp.missingOrRefuting || selectedHyp.missing_or_refuting || "-";
        var hypTargetLbl = selectedHyp.targetLabel || rcaCaseTargetTxt;
        var hypSnippetObj = {
          case_id: rcaState.caseId || null,
          correlation_id: c.corr || null,
          hypothesis_index: rcaState.selectedHypIdx,
          verdict: selectedHyp.verdict || null,
          verdict_label: hypVerdictLbl,
          title: selectedHyp.title || null,
          supporting: hypSupporting,
          missing_or_refuting: hypRefuting,
          target_resource: hypTargetLbl
        };
        var hypTechDetails = mk("details", { className: "drawer-tech-details" }, [
          mk("summary", null, [
            mk("span", { text: "후보 가설 검증 스니펫 (JSON)" }),
            mk("span", { className: "drawer-tech-hint", text: "펼쳐서 확인" })
          ]),
          mk("div", { className: "drawer-tech-list" }, [
            makeTechRow("사건 ID", rcaState.caseId || "-"),
            makeTechRow("가설 순번", "#" + (rcaState.selectedHypIdx + 1)),
            mk("div", { className: "ev-code-host", style: { marginTop: "4px" } }, [
              createHighlightedCodeBlock(JSON.stringify(hypSnippetObj, null, 2), "json", {
                title: "RCA 후보 가설 검증 스니펫 (JSON)",
                maxHeight: "190px"
              })
            ])
          ])
        ]);
        var hypBodyCard = mk("div", { className: "drawer-summary-card" });
        renderRichProseInto(hypBodyCard, hypSupporting, "", "terms");
        detailEl.replaceChildren(
          mk("div", { style: { display: "flex", alignItems: "center", justifyContent: "space-between", gap: "8px", flexWrap: "wrap" } }, [
            mk("strong", { text: "선택 가설 #" + (rcaState.selectedHypIdx + 1) + ": " + (selectedHyp.title || "-") }),
            mk("div", { className: "toolbar-inline" }, [
              makeBadgeEl(hypVerdictTone, hypVerdictLbl),
              makeRcaAskChatBtn(selectedHyp.title, hypRefuting, "rca:" + (rcaState.caseId || "") + ":hyp:" + rcaState.selectedHypIdx)
            ])
          ]),
          hypBodyCard,
          mk("dl", { className: "drawer-kv-grid" }, [
            makeRcaInspKv("노드 단계 · 판정", hypKindTxt),
            makeRcaInspKv("심각도 · 상태", rcaCaseSevTxt + " · " + hypVerdictLbl),
            makeRcaInspKv("근거 시각", rcaItemTimeTxt(selectedHyp)),
            makeRcaInspKv("연관 리소스", hypTargetLbl),
            makeRcaInspKv("결여 데이터 · 반증 사유", hypRefuting)
          ]),
          hypTechDetails
        );
      } else if (selectedEx) {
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
            mk("span", { text: "제외 근거 스니펫 (JSON)" }),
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
            mk("div", { className: "toolbar-inline" }, [
              makeBadgeEl("neutral", "관련 없는 이벤트 (원인 제외)"),
              makeRcaAskChatBtn(selectedEx.title, selectedEx.reason, "rca:" + (rcaState.caseId || "") + ":" + selectedEx.id)
            ])
          ]),
          mk("p", { className: "drawer-summary-card", text: selectedEx.reason }),
          mk("dl", { className: "drawer-kv-grid" }, [
            makeRcaInspKv("노드 단계", "원인에서 제외"),
            makeRcaInspKv("심각도 · 판정", "상관 신호 (원인 배제)"),
            makeRcaInspKv("근거 시각", rcaItemTimeTxt(selectedEx)),
            makeRcaInspKv("연관 리소스", selectedEx.targetLabel || "기록되지 않음")
          ]),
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
            mk("span", { text: "추적 참조 ID · 근거 스니펫 (JSON)" }),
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
        var nodeBodyCard = mk("div", { className: "drawer-summary-card" });
        renderRichProseInto(nodeBodyCard, selectedNode.detail, "", "terms");
        detailEl.replaceChildren(
          mk("div", { style: { display: "flex", alignItems: "center", justifyContent: "space-between", gap: "8px", flexWrap: "wrap" } }, [
            mk("strong", { text: selectedNode.title }),
            mk("div", { className: "toolbar-inline" }, [
              makeBadgeEl(c.badgeTone || "live", selectedNode.role),
              makeRcaAskChatBtn(selectedNode.title, selectedNode.detail, "rca:" + (rcaState.caseId || "") + ":" + selectedNode.id)
            ])
          ]),
          nodeBodyCard,
          mk("dl", { className: "drawer-kv-grid" }, [
            makeRcaInspKv("노드 단계", selectedNode.role),
            makeRcaInspKv("심각도 · 상태", rcaCaseSevTxt + " · " + (selectedNode.sub || "-")),
            makeRcaInspKv("근거 시각", rcaItemTimeTxt(selectedNode)),
            makeRcaInspKv("연관 리소스", selectedNode.targetLabel || rcaCaseTargetTxt)
          ]),
          rcaTechDetails
        );
      } else {
        detailEl.replaceChildren();
      }

