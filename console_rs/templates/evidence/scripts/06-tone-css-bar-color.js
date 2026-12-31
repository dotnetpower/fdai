// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

    function toneCssBarColor(tone) {
      var t = safeTone(tone);
      if (t === "live") return "var(--sig-live, #059669)";
      if (t === "human") return "var(--sig-human, #d97706)";
      if (t === "sec") return "var(--sig-sec, #dc2626)";
      if (t === "sre") return "var(--sig-sre, #4f46e5)";
      if (t === "auto") return "var(--sig-auto, #2563eb)";
      return "var(--cs-text-soft, #64748b)";
    }

    function handleReportChartBarActivate(rawLabel, isScopeBar, trigger) {
      if (!rawLabel) return;
      if (isScopeBar) {
        var scopeSel = document.getElementById("evRepScope");
        if (scopeSel && Array.prototype.some.call(scopeSel.options, function (o) { return o.value === rawLabel; })) {
          scopeSel.value = rawLabel;
          repState.scope = rawLabel;
          saveEvidenceUiPrefs();
          var topSub = document.querySelector("[data-sub-filter]");
          if (topSub && Array.prototype.some.call(topSub.options, function (o) { return o.value === rawLabel; })) {
            topSub.value = rawLabel;
          }
          hydrateEvidencePanel("reports");
          showToast("보고서 범위를 '" + rawLabel + "' 기준으로 전환했습니다.");
          return;
        }
      }
      rpOpenNumber(rawLabel, trigger);
    }

    function buildHorizontalBarChartCard(title, subtitle, items, defaultTone, isScopeBar) {
      var box = mk("div", { className: "ev-chart-box" }, [
        mk("div", { className: "ev-chart-title" }, [
          mk("span", { text: title }),
          mk("span", { className: "ev-chart-sub", text: subtitle })
        ])
      ]);
      var list = Array.isArray(items) ? items.slice(0, 6) : [];
      var hasMeasuredPos = list.some(function (it) { return typeof it.value === "number" && it.value > 0; });
      if (list.length === 0) {
        box.appendChild(mk("div", {
          className: "ev-scorecard-track cs-track-unmeasured",
          style: { height: "28px", borderRadius: "6px" },
          "data-ut-title": title,
          "data-ut-val": "0건",
          "data-ut-body": "수집된 분포 항목이 없어 빈 트랙으로 표시합니다."
        }));
        box.appendChild(mk("span", { className: "cell-muted", style: { fontSize: "13px" }, text: "수집된 분포 항목이 없습니다 (0건)." }));
        return box;
      }
      var maxVal = 1;
      var sumVal = 0;
      list.forEach(function (it) {
        if (typeof it.value === "number" && it.value > 0) {
          if (it.value > maxVal) maxVal = it.value;
          sumVal += it.value;
        }
      });
      var listEl = mk("div", { className: "ev-hbar-list", role: "list", "aria-label": title });
      list.forEach(function (it) {
        var isNull = it.value === null || it.value === undefined;
        var v = isNull ? 0 : Number(it.value || 0);
        var rawLabel = String(it.label || "-");
        var valTxt = isNull ? "미수집" : (fmtNum(v) + (it.unit || ""));
        var sharePct = (!isNull && sumVal > 0) ? Math.round((v / sumVal) * 100) : null;
        var barPct = (!isNull && v > 0) ? Math.max(4, Math.round((v / maxVal) * 100)) : 0;
        var barTone = safeTone(it.tone || defaultTone || "auto");
        var valChildren = [valTxt];
        if (isScopeBar && sharePct !== null) {
          valChildren.push(mk("span", { className: "ev-hbar-pct", text: "(" + sharePct + "%)" }));
        } else if (it.note && !isNull) {
          valChildren.push(mk("span", { className: "ev-hbar-pct", text: "· " + it.note }));
        }
        var trackEl = isNull
          ? mk("div", { className: "ev-hbar-track cs-track-unmeasured" })
          : mk("div", { className: "ev-hbar-track" }, barPct > 0 ? [
              mk("div", { className: "ev-hbar-fill", style: { width: barPct + "%", background: toneCssBarColor(barTone) } })
            ] : []);
        var rowBtn = mk("button", {
          type: "button",
          className: "ev-hbar-row",
          role: "listitem",
          "aria-label": rawLabel + " " + valTxt,
          "data-ut-title": rawLabel,
          "data-ut-val": valTxt,
          "data-ut-body": isNull ? (title + ": 데이터 미수집 (0으로 표시하지 않음)") : (title + " · " + subtitle),
          "data-ut-meta": isScopeBar ? "클릭하면 이 리소스 그룹만 봅니다" : "클릭하면 자세히 봅니다",
          "data-ut-tone": isNull ? "neutral" : barTone,
          onClick: function (ev) { handleReportChartBarActivate(rawLabel, !!isScopeBar, ev.currentTarget); }
        }, [
          mk("div", { className: "ev-hbar-head" }, [
            mk("span", { className: "ev-hbar-label" }, [
              mk("span", { className: "cs-dot", style: { background: isNull ? "var(--cs-hairline)" : toneCssBarColor(barTone), flexShrink: "0" } }),
              rawLabel
            ]),
            mk("span", { className: "ev-hbar-val" }, valChildren)
          ]),
          trackEl
        ]);
        listEl.appendChild(rowBtn);
      });
      box.appendChild(listEl);
      if (!hasMeasuredPos) {
        box.appendChild(mk("span", { className: "cell-muted", style: { fontSize: "13px" }, text: "모든 수집 항목이 0건 또는 미수집 상태입니다." }));
      }
      return box;
    }

    function buildStackedBarChartCard(title, subtitle, items) {
      var list = Array.isArray(items) ? items : [];
      var total = list.reduce(function (acc, it) { return acc + Number(it.value || 0); }, 0);
      var box = mk("div", { className: "ev-chart-box" }, [
        mk("div", { className: "ev-chart-title" }, [
          mk("span", { text: title }),
          mk("span", { className: "ev-chart-sub", text: subtitle + " · 총 " + fmtNum(total) + "건" })
        ])
      ]);
      var r = 56;
      var cx = 74;
      var cy = 74;
      var circ = 2 * Math.PI * r;
      var svg = mkSvg("svg", { "class": "ev-chart-svg", viewBox: "0 0 148 148", width: "148", height: "148", role: "img", "aria-label": title });
      svg.appendChild(mkSvg("defs", null, [
        mkSvg("pattern", { id: "evUnmeasuredHatch", width: "8", height: "8", patternUnits: "userSpaceOnUse", patternTransform: "rotate(45)" }, [
          mkSvg("line", { x1: "0", y1: "0", x2: "0", y2: "8", stroke: "var(--cs-hairline)", "stroke-width": "2" })
        ])
      ]));
      svg.appendChild(mkSvg("circle", {
        cx: String(cx), cy: String(cy), r: String(r),
        fill: "none",
        stroke: total > 0 ? "var(--cs-hairline-soft)" : "url(#evUnmeasuredHatch)",
        "stroke-width": "18"
      }));
      var offset = 0;
      if (total > 0) {
        list.forEach(function (seg) {
          var v = Number(seg.value || 0);
          if (v <= 0) return;
          var frac = v / total;
          var len = Math.max(4, frac * circ);
          var pctStr = Math.round(frac * 100) + "%";
          svg.appendChild(mkSvg("circle", {
            cx: String(cx), cy: String(cy), r: String(r),
            fill: "none",
            stroke: toneCssBarColor(seg.tone),
            "stroke-width": "18",
            "stroke-dasharray": len.toFixed(2) + " " + Math.max(0, circ - len).toFixed(2),
            "stroke-dashoffset": String((-offset).toFixed(2)),
            transform: "rotate(-90 " + cx + " " + cy + ")",
            "data-ut-title": seg.label || title,
            "data-ut-val": fmtNum(v) + (seg.unit || "건") + " (" + pctStr + ")",
            "data-ut-body": title + " · 전체 " + fmtNum(total) + "건 중 차지 비중",
            "data-ut-tone": safeTone(seg.tone || "auto")
          }));
          offset += len;
        });
      }
      var topSeg = list.slice().sort(function (a, b) { return Number(b.value || 0) - Number(a.value || 0); })[0];
      var centerMain = total > 0 ? (Math.round((Number((topSeg && topSeg.value) || 0) / total) * 100) + "%") : "0건";
      var centerSub = total > 0 ? ((topSeg && topSeg.label) || "전체 합계") : "기록 없음";
      var donutWrap = mk("div", { className: "ev-donut-wrap" }, [
        svg,
        mk("div", { className: "ev-donut-center" }, [
          mk("strong", { text: centerMain }),
          mk("span", { text: centerSub })
        ])
      ]);
      var legend = mk("div", { className: "ev-donut-legend" });
      list.forEach(function (seg) {
        var v = Number(seg.value || 0);
        var pct = total > 0 ? Math.round((v / total) * 100) + "%" : "0%";
        legend.appendChild(mk("div", {
          className: "ev-donut-leg-item",
          "data-ut-title": seg.label,
          "data-ut-val": fmtNum(v) + (seg.unit || "건") + " (" + pct + ")",
          "data-ut-body": title + " 구성 비중입니다.",
          "data-ut-tone": safeTone(seg.tone || "auto")
        }, [
          mk("span", { className: "ev-donut-leg-left" }, [
            mk("span", { className: "cs-dot", style: { background: toneCssBarColor(seg.tone), flexShrink: "0" } }),
            seg.label || "-"
          ]),
          mk("span", { className: "ev-donut-leg-val", text: fmtNum(v) + (seg.unit || "건") + " (" + pct + ")" })
        ]));
      });
      box.appendChild(mk("div", { className: "ev-donut-layout" }, [donutWrap, legend]));
      return box;
    }

    function buildCoverageRingsCard(title, subtitle, rings) {
      var list = Array.isArray(rings) ? rings : [];
      var box = mk("div", { className: "ev-chart-box" }, [
        mk("div", { className: "ev-chart-title" }, [
          mk("span", { text: title }),
          mk("span", { className: "ev-chart-sub", text: subtitle })
        ])
      ]);
      var grid = mk("div", { className: "ev-rings-grid" });
      var r = 36;
      var circ = 2 * Math.PI * r;
      list.forEach(function (item) {
        var isNull = item.completed === null || item.completed === undefined || item.total === null || item.total === undefined;
        var comp = isNull ? 0 : Number(item.completed || 0);
        var tot = isNull ? 0 : Number(item.total || 0);
        var hasRatio = !isNull && tot > 0;
        var ratio = hasRatio ? Math.max(0, Math.min(1, comp / tot)) : 0;
        var pctTxt = isNull ? "미수집" : (hasRatio ? (Math.round(ratio * 100) + "%") : "0%");
        var tone = safeTone(item.tone || "auto");
        var svg = mkSvg("svg", { "class": "ev-chart-svg", viewBox: "0 0 92 92", width: "92", height: "92", role: "img", "aria-label": (item.label || "") + " " + pctTxt });
        svg.appendChild(mkSvg("circle", {
          cx: "46", cy: "46", r: String(r),
          fill: "none",
          stroke: "var(--cs-hairline-soft)",
          "stroke-width": "10",
          "stroke-dasharray": isNull ? "4 3" : null
        }));
        if (hasRatio && ratio > 0) {
          var dash = Math.max(3, ratio * circ);
          svg.appendChild(mkSvg("circle", {
            cx: "46", cy: "46", r: String(r),
            fill: "none",
            stroke: toneCssBarColor(tone),
            "stroke-width": "10",
            "stroke-linecap": "round",
            "stroke-dasharray": dash.toFixed(2) + " " + Math.max(0, circ - dash).toFixed(2),
            transform: "rotate(-90 46 46)"
          }));
        }
        grid.appendChild(mk("div", {
          className: "ev-ring-card",
          "data-ut-title": item.label || title,
          "data-ut-val": item.status_label || pctTxt,
          "data-ut-body": item.note || (title + " 기준 실측 비율입니다."),
          "data-ut-tone": isNull ? "neutral" : tone
        }, [
          mk("div", { className: "ev-ring-svg-wrap" }, [
            svg,
            mk("div", { className: "ev-ring-center" }, [
              mk("strong", { text: pctTxt })
            ])
          ]),
          mk("div", { className: "ev-ring-label", text: item.label || "-" }),
          mk("div", { className: "ev-ring-note", text: item.note || item.status_label || "" })
        ]));
      });
      box.appendChild(grid);
      return box;
    }

    function buildHighlightedHighlightNodes(txt) {
      var s = evTr(String(txt || ""));
      var isEn = window.fdaiV1I18n && typeof window.fdaiV1I18n.isEn === "function" && window.fdaiV1I18n.isEn();
      var re = isEn
        ? /(\d[\d,]*(?:\.\d+)?(?:\s*\/\s*\d[\d,]*)?%?)/g
        : /(\d[\d,]*(?:\.\d+)?(?:\s*\/\s*\d[\d,]*)?(?:%|건|개))/g;
      var out = [];
      var last = 0;
      var m;
      while ((m = re.exec(s)) !== null) {
        if (m.index > last) out.push(document.createTextNode(s.slice(last, m.index)));
        out.push(mk("strong", { className: "ev-exec-em", text: m[0] }));
        last = re.lastIndex;
      }
      if (last < s.length) out.push(document.createTextNode(s.slice(last)));
      return out.length ? out : [document.createTextNode(s)];
    }

    function clearReportPreview(titleText, subText) {
      document.getElementById("evRepTitle").textContent = titleText || "선택된 보고서 없음";
      document.getElementById("evRepSub").textContent = subText || "표시할 운영 보고서가 없습니다.";
      document.getElementById("evRepAvailBadge").hidden = true;
      ["evRepExecBriefCard", "evRepScorecardsCard", "evRepDecisionsCard", "evRepChartsCard", "evRepBlindSpotsCard", "evRepMetricsCard", "evRepRowsCard", "evRepTechDetails"].forEach(function (id) {
        document.getElementById(id).hidden = true;
      });
      setReportPdfButtonsDisabled(true);
    }

    function updateReportLastGeneratedBadge(isoRaw) {
      var el = document.getElementById("evRepLastGenAt");
      if (!el) return;
      var raw = String(isoRaw || "").trim();
      if (!raw) {
        el.hidden = true;
        return;
      }
      el.setAttribute("data-live-reltime", raw);
      var genDt = parseIsoDateSafe(raw);
      if (genDt) {
        var genIso = genDt.toISOString();
        el.setAttribute("data-fdai-reltime", genIso);
        el.setAttribute("datetime", genIso);
      }
      el.textContent = evTr("최근 생성: ") + hzKstTimestamp(raw);
      el.hidden = false;
    }

    function renderReports() {
      var listEl = document.getElementById("evRepList");
      var countEl = document.getElementById("evRepCount");
      var clearBtn = document.getElementById("evRepSearchClear");
      var state = livePanelStatus.reports;
      setPanelBusy("reports", state === "loading");
      if (state === "loading" || state === "not-measured") {
        clearBtn.hidden = true;
        countEl.textContent = "";
        if (state === "loading") {
          listEl.replaceChildren(window.FdaiParts.loading(5));
          clearReportPreview("운영 보고서 불러오는 중...", "");
        } else {
          listEl.replaceChildren(window.FdaiParts.state("unavailable", {
            title: gcTx("보고서를 불러오지 못했습니다", "The reports could not be read"),
            text: gcTx("보고서가 없다는 뜻이 아닙니다.", "This does not mean that there are none."),
            onRetry: function () { hydrateEvidencePanel("reports"); }
          }));
          clearReportPreview("운영 보고서를 표시할 수 없습니다", "");
        }
        return;
      }

      var q = repState.q.trim().toLowerCase();
      var statusQ = (repState.status || "").trim().toLowerCase();
      var sevQ = (repState.severity || "").trim().toLowerCase();
      var actorQ = (repState.actor || "").trim().toLowerCase();
      var filtered = !!(q || statusQ || (sevQ && sevQ !== "all") || actorQ);
      var list = REPORTS.filter(function (r) {
        if (statusQ && (r.status + " " + r.availLabel + " " + r.tone).toLowerCase().indexOf(statusQ) === -1) return false;
        if (sevQ && sevQ !== "all") {
          var isCrit = r.tone === "sec";
          var isWarn = r.tone === "human" || r.tone === "sre";
          if ((sevQ === "critical" || sevQ === "high") && !isCrit) return false;
          if ((sevQ === "attention" || sevQ === "medium" || sevQ === "warn") && !isWarn) return false;
          if ((sevQ === "normal" || sevQ === "low") && (isCrit || isWarn)) return false;
        }
        if (actorQ && (r.title + " " + r.rows.map(function (rw) { return rw.owner; }).join(" ")).toLowerCase().indexOf(actorQ) === -1) return false;
        return !q || (r.id + " " + r.title + " " + r.category + " " + evTr(r.title)).toLowerCase().indexOf(q) !== -1;
      });
      countEl.textContent = rcCount(list.length, REPORTS.length);
      clearBtn.hidden = !filtered;
      if (list.length === 0) {
        listEl.replaceChildren(window.FdaiParts.state("empty", {
          title: filtered ? gcTx("조건에 맞는 보고서가 없습니다", "No report matches") : gcTx("만들어진 보고서가 없습니다", "No report was made")
        }));
        clearReportPreview("표시할 운영 보고서 없음", "");
        return;
      }
      if (!list.some(function (r) { return r.id === repState.selectedId; })) repState.selectedId = list[0].id;
      preserveScroll(listEl, function () {
        listEl.replaceChildren.apply(listEl, list.map(function (r) {
          var on = r.id === repState.selectedId;
          return mk("button", {
            type: "button",
            className: "rp-item",
            "data-rep-id": r.id,
            "data-item-id": "report:" + r.id,
            "aria-pressed": String(on),
            onClick: function () {
              repState.selectedId = r.id;
              saveEvidenceUiPrefs();
              setUrlSelectedItem("report:" + r.id);
              renderReports();
            }
          }, [
            mk("strong", { text: r.title }),
            mk("small", { text: r.category }),
            r.tone === "sec" || r.tone === "sre" || r.tone === "human" ? window.FdaiParts.badge(evTr(r.status), "human") : null
          ]);
        }));
      });

      var rep = list.find(function (r) { return r.id === repState.selectedId; });
      var genTimeStr = parseIsoDateSafe(rep.generatedAt) ? hzTimestamp(rep.generatedAt) : "미측정";
      var winKoLabel = windowLabelKo(repState.win);
      setReportPdfButtonsDisabled(repPdfBusy);
      document.getElementById("evRepTitle").textContent = hzClean(rep.title);
      document.getElementById("evRepSub").textContent = winKoLabel + " · " + hzShortSub(repState.scope) + " · 기준 " + genTimeStr;
      document.getElementById("evRepPrintBannerMeta").textContent = "실제 운영 데이터 기준 · " + winKoLabel + " · 기준 " + genTimeStr;
      var stateBadge = document.getElementById("evRepAvailBadge");
      stateBadge.hidden = rep.tone === "live" || rep.tone === "auto";
      setBadge(stateBadge, rep.tone === "neutral" ? "neutral" : "human", rep.status);

      function fill(cardId, hostId, rows, build) {
        document.getElementById(cardId).hidden = rows.length === 0;
        var host = document.getElementById(hostId);
        host.replaceChildren.apply(host, rows.map(build));
      }
      function openRow(cells, open) {
        return window.FdaiParts.drawer.bindRow(mk("tr", null, cells), open);
      }

      fill("evRepExecBriefCard", "evRepExecList", rep.executiveHighlights, function (txt) {
        return mk("li", null, buildHighlightedHighlightNodes(txt));
      });

      fill("evRepDecisionsCard", "evRepDecisions", rep.decisions, function (dec) {
        return openRow([
          mk("td", null, [window.FdaiParts.badge(evTr(dec.kind), "human")]),
          mk("td", null, [mk("strong", { text: dec.title })]),
          mk("td", { text: dec.reason + (dec.impact ? (" · " + dec.impact) : "") }),
          mk("td", null, [mk("div", { text: dec.owner }), mk("div", { className: "cell-muted", text: rpWhen(dec.dueAt) })])
        ], function (node) { rpOpenDecision(dec, node); });
      });

      fill("evRepScorecardsCard", "evRepScorecards", rep.scorecards, function (sc) {
        var unread = /미측정|미수집/.test(sc.headline);
        return window.FdaiParts.figure({ label: evTr(sc.area), value: unread ? "" : evTr(sc.headline), note: evTr(sc.detail), onOpen: function (node) { rpOpenCard(sc, node); } });
      });

      var charts = rep.charts;
      function chartRows(key) { return Array.isArray(charts[key]) ? charts[key] : []; }
      var scopeDist = chartRows("scope_distribution");
      var autoDist = chartRows("autonomy_breakdown");
      var riskDist = chartRows("risk_breakdown");
      var covRings = chartRows("coverage_rings");
      var hasCharts = scopeDist.length > 0 || autoDist.length > 0 || riskDist.length > 0 || covRings.length > 0;
      document.getElementById("evRepChartsCard").hidden = !hasCharts;
      if (hasCharts) {
        var sig = JSON.stringify([rep.id, repState.win, repState.scope, charts, document.documentElement.lang]);
        var chartHost = document.getElementById("evRepCharts");
        if (sig !== lastReportChartsSig || chartHost.childElementCount === 0) {
          lastReportChartsSig = sig;
          chartHost.replaceChildren.apply(chartHost, [
            riskDist.length ? buildHorizontalBarChartCard("처리할 항목", "단위: 건", riskDist, "sec", false) : null,
            autoDist.length ? buildStackedBarChartCard("FDAI가 조치한 방식 (" + winKoLabel + ")", "실제 운영 이력", autoDist) : null,
            scopeDist.length ? buildHorizontalBarChartCard("리소스 그룹별 자산 분포 (상위 6개)", "단위: 개", scopeDist, "auto", true) : null,
            covRings.length ? buildCoverageRingsCard("점검 완료율 · 보관 · 무결성 현황", "", covRings) : null
          ].filter(Boolean));
        }
      }

      // The areas above already hold these numbers when a report has them.
      var metrics = rep.scorecards.length ? [] : (rep.metricsByWin[repState.win] || rep.metricsByWin["7d"] || []);
      fill("evRepMetricsCard", "evRepMetrics", metrics, function (m) {
        return window.FdaiParts.figure({ label: evTr(m.k), value: m.unavail ? "" : evTr(m.v), note: evTr(m.note) });
      });

      var rows = rep.rows.map(rpNamed);
      if (repState.sortKey) {
        var dir = repState.sortDir === "desc" ? -1 : 1;
        rows.sort(function (a, b) { return String(a[repState.sortKey] || "").localeCompare(String(b[repState.sortKey] || ""), "ko") * dir; });
      }
      fill("evRepRowsCard", "evRepTable", rows, function (row) {
        return openRow([
          mk("td", null, [mk("strong", { text: row.item })]),
          mk("td", { text: row.owner }),
          mk("td", { text: row.result }),
          mk("td", { className: "ev-num-tabular", text: rpWhen(row.asOf) })
        ], function (node) { rpOpenCheck(row, node); });
      });

      document.getElementById("evRepBlindSpotsCard").hidden = rep.blindSpots.length === 0;
      document.getElementById("evRepBlindSpots").replaceChildren(window.FdaiParts.list(rep.blindSpots.map(function (bs) {
        return { title: evTr(bs.area || "-"), sub: evTr(rpReason(bs)), end: evTr(bs.status || "미수집"), onOpen: function (node) { rpOpenGap(bs, node); } };
      })));

      document.getElementById("evRepTechDetails").hidden = false;
      var hashEl = document.getElementById("evRepHashVal");
      hashEl.textContent = "SHA-256 계산 중...";
      var myHashGen = ++reportHashGen;
      computeReportContentHash(rep).then(function (digest) {
        if (myHashGen !== reportHashGen) return;
        hashEl.textContent = digest;
        renderHighlightedCodeInto(
          document.getElementById("evRepJsonBlock"),
          JSON.stringify({
            report_id: rep.id,
            window: repState.win,
            scope: repState.scope,
            generated_at: rep.generatedAt || null,
            provenance_kind: rep.provKind ? evTr(rep.provKind) : null,
            execution_authority: false,
            content_sha256: digest,
            sources_count: rep.sources.length
          }, null, 2),
          "json",
          { title: evTr("보고서 위변조 확인 정보 (JSON)"), maxHeight: "180px" }
        );
      });
      document.getElementById("evRepProvKind").textContent = rep.provKind;
      document.getElementById("evRepSourceCount").textContent = rep.sources.length + "개 출처";
      updateReportLastGeneratedBadge(rep.generatedAt || rep.asOf || "");
      var srcHost = document.getElementById("evRepSources");
      srcHost.replaceChildren.apply(srcHost, rep.sources.map(function (s) {
        return mk("div", { className: "insp-kv" }, [
          mk("span", null, [mk("strong", { text: s.name }), " (" + rpWhen(s.asOf) + ")"]),
          makeStatusInlineEl(s.tone, s.state)
        ]);
      }));
    }

    var setRepExportMenuOpen = bindActionMenu("evRepExportMenu", "evRepExportMenuBtn", "evRepExportMenuPop");
    var repFocusToggleBtn = document.getElementById("evRepFocusToggle");
    if (repFocusToggleBtn) {
      repFocusToggleBtn.addEventListener("click", function () {
        var wb = document.getElementById("evReportsWb");
        if (!wb) return;
        var isFocus = wb.classList.toggle("is-focus-reading");
        repFocusToggleBtn.setAttribute("aria-pressed", String(isFocus));
        repFocusToggleBtn.textContent = isFocus ? "목록 펼치기" : "목록 접기";
      });
    }

    (function bindReportTableSort() {
      var repThead = document.querySelector("#evRepTableEl thead");
      if (!repThead || repThead.dataset.sortBound) return;
      repThead.dataset.sortBound = "1";
      function toggleRepSort(th) {
        var key = th.getAttribute("data-sort-key");
        if (!key) return;
        if (repState.sortKey === key) {
          repState.sortDir = repState.sortDir === "asc" ? "desc" : "asc";
        } else {
          repState.sortKey = key;
          repState.sortDir = "asc";
        }
        repThead.querySelectorAll("th[data-sort-key]").forEach(function (h) {
          h.setAttribute("aria-sort", h === th ? (repState.sortDir === "asc" ? "ascending" : "descending") : "none");
        });
        renderReports();
      }
      repThead.addEventListener("click", function (ev) {
        var th = ev.target && ev.target.closest ? ev.target.closest("th[data-sort-key]") : null;
        if (th) toggleRepSort(th);
      });
      repThead.addEventListener("keydown", function (ev) {
        if (ev.key !== "Enter" && ev.key !== " ") return;
        var th = ev.target && ev.target.closest ? ev.target.closest("th[data-sort-key]") : null;
        if (th) {
          ev.preventDefault();
          toggleRepSort(th);
        }
      });
    })();

    var onRepSearchDebounced = debounce(function () {
      syncEvidenceUrlParams({ q: repState.q.trim() || null });
      renderReports();
    }, 250);
    document.getElementById("evRepSearch").addEventListener("input", function (e) {
      repState.q = e.target.value;
      onRepSearchDebounced();
    });
    var repSearchClearBtn = document.getElementById("evRepSearchClear");
    if (repSearchClearBtn) {
      repSearchClearBtn.addEventListener("click", function () {
        repState.q = "";
        repState.status = "";
        repState.severity = "";
        repState.actor = "";
        setPanelDeepLinkNotice("reports", null);
        syncEvidenceUrlParams({ q: null, status: null, severity: null, actor: null });
        var searchEl = document.getElementById("evRepSearch");
        if (searchEl) {
          searchEl.value = "";
          searchEl.focus();
        }
        renderReports();
        showToast("보고서 검색어를 초기화했습니다.");
      });
    }
    document.getElementById("evRepWindow").addEventListener("change", function (e) {
      repState.win = e.target.value;
      syncEvidenceUrlParams({ window: repState.win || null });
      saveEvidenceUiPrefs();
      renderReports();
      hydrateEvidencePanel("reports");
    });
    document.getElementById("evRepScope").addEventListener("change", function (e) {
      repState.scope = e.target.value;
      syncEvidenceUrlParams({ scope: repState.scope === "all" ? null : repState.scope });
      saveEvidenceUiPrefs();
      var topSub = document.querySelector("[data-sub-filter]");
      if (topSub && Array.prototype.some.call(topSub.options, function (o) { return o.value === repState.scope; })) {
        topSub.value = repState.scope;
      }
      renderReports();
      hydrateEvidencePanel("reports");
    });
    var repLangEl = document.getElementById("evRepLang");
    if (repLangEl) {
      var initEn = window.fdaiV1I18n && typeof window.fdaiV1I18n.isEn === "function" && window.fdaiV1I18n.isEn();
      repState.lang = initEn ? "en" : "ko";
      repLangEl.value = repState.lang;
      repLangEl.addEventListener("change", function (e) {
        var nextLang = e.target.value === "en" ? "en" : "ko";
        repState.lang = nextLang;
        syncEvidenceUrlParams({ lang: nextLang });
        if (window.fdaiV1I18n && typeof window.fdaiV1I18n.setLocale === "function") {
          try { window.fdaiV1I18n.setLocale(nextLang); } catch (_e) { window.__fdaiReportDiag?.("evidence", _e); }
        }
        renderReports();
        showToast(nextLang === "en" ? "보고서 언어를 English (EN)로 전환했습니다." : "보고서 언어를 한국어 (KO)로 전환했습니다.");
      });
    }
    document.getElementById("evRepCopyLink").addEventListener("click", function () {
      var rep = REPORTS.find(function (r) { return r.id === repState.selectedId; }) || REPORTS[0];
      copyPanelItemLink("reports", rep ? ("report:" + rep.id) : "", "운영 보고서", document.getElementById("evRepExportMenuBtn"));
    });
    var repCopyMetaJsonBtn = document.getElementById("evRepCopyMetaJson");
    if (repCopyMetaJsonBtn) {
      repCopyMetaJsonBtn.addEventListener("click", function () {
        var rep = REPORTS.find(function (r) { return r.id === repState.selectedId; }) || REPORTS[0];
        if (!rep) { showToast("복사할 보고서가 없습니다."); return; }
        computeReportContentHash(rep).then(function (digest) {
          var metaPayload = Object.assign({}, currentExportBoundaryMeta(), {
            report_id: rep.id || "",
            title: rep.title || "",
            version: rep.version || "",
            category: rep.cat || "",
            window: repState.win || "7d",
            scope: repState.scope || "all",
            lang: repState.lang || ((window.fdaiV1I18n && typeof window.fdaiV1I18n.isEn === "function" && window.fdaiV1I18n.isEn()) ? "en" : "ko"),
            availability: rep.availLabel || rep.status || "",
            integrity_summary: rep.integritySummary || "",
            content_hash_sha256: digest,
            sources: Array.isArray(rep.sources) ? rep.sources : [],
            read_only: true
          });
          safeCopyJson(metaPayload, "보고서 메타데이터 JSON을 클립보드에 복사했습니다.", document.getElementById("evRepExportMenuBtn"));
        });
      });
    }
    var repAddChecklistBtn = document.getElementById("evRepAddChecklist");
    if (repAddChecklistBtn) {
      repAddChecklistBtn.addEventListener("click", function () {
        var rep = REPORTS.find(function (r) { return r.id === repState.selectedId; }) || REPORTS[0];
        if (!rep) { showToast("체크리스트에 추가할 보고서가 없습니다."); return; }
        safeAddChecklistItem(
          "보고서 검토 · " + (rep.title || rep.id),
          "기간: " + (repState.win || "7d") + " · 범위: " + (repState.scope || "all") + " · 무결성: " + (rep.integritySummary || "확인 필요"),
          { panel: "reports", report_id: rep.id, window: repState.win, scope: repState.scope },
          document.getElementById("evRepExportMenuBtn")
        );
      });
    }
    document.getElementById("evRepCopyHash").addEventListener("click", function () {
      var rep = REPORTS.find(function (r) { return r.id === repState.selectedId; }) || REPORTS[0];
      if (!rep) { showToast("복사할 보고서가 없습니다."); return; }
      computeReportContentHash(rep).then(function (digest) {
        copyText(digest, "콘텐츠 무결성 해시(SHA-256)를 복사했습니다.", document.getElementById("evRepExportMenuBtn"));
      });
    });
    document.getElementById("evRepJson").addEventListener("click", function () {
      var rep = REPORTS.find(function (r) { return r.id === repState.selectedId; }) || REPORTS[0];
      if (!rep) { showToast("내보낼 보고서가 없습니다."); return; }
      computeReportContentHash(rep).then(function (digest) {
        var exportedIso = new Date().toISOString();
        var payload = Object.assign({}, buildReportExportSnapshot(rep), {
          hash_algorithm: "SHA-256",
          content_hash: digest,
          exported_at: exportedIso
        });
        downloadText(rep.id + "-" + repState.win + ".json", JSON.stringify(payload, null, 2), "application/json", rep.title + " JSON 파일을 내보냈습니다.");
        updateReportLastGeneratedBadge(exportedIso);
        safePushActivity({ panel: "reports", action: "report.export_json", title: rep.title || rep.id });
        flashButtonFeedback(document.getElementById("evRepExportMenuBtn"), "저장됨 ✓", 1800);
      });
    });
    document.getElementById("evRepMd").addEventListener("click", function () {
      var rep = REPORTS.find(function (r) { return r.id === repState.selectedId; }) || REPORTS[0];
      if (!rep) { showToast("내보낼 보고서가 없습니다."); return; }
      computeReportContentHash(rep).then(function (digest) {
        var metrics = (rep.metricsByWin && (rep.metricsByWin[repState.win] || rep.metricsByWin["7d"])) || [];
        var lines = [
          "# " + evTr(rep.title),
          "- ID: " + rep.id + " (" + rep.version + ")",
          "- Window: " + repState.win + " · Scope: " + evTr(repState.scope),
          "- Content Hash (SHA-256): " + digest,
          "- Read-Only Projection: true (execution_authority=false)",
          ""
        ];
        if (rep.executiveHighlights && rep.executiveHighlights.length) {
          lines.push(evTr("## 핵심 분석 요약"), "");
          rep.executiveHighlights.forEach(function (h, i) { lines.push((i + 1) + ". " + evTr(h)); });
          lines.push("");
        }
        if (rep.decisions && rep.decisions.length) {
          lines.push(evTr("## 의사결정 · 검토 요청"), "", evTr("| 구분 | 사항 | 사유 및 영향 | 담당 · 기한 |"), "|---|---|---|---|");
          rep.decisions.forEach(function (d) {
            lines.push("| " + evTr(d.kind || "-") + " | " + evTr(d.title || "-") + " | " + evTr(d.reason || "-") + " | " + evTr(d.owner || "지정 필요") + " |");
          });
          lines.push("");
        }
        lines.push(evTr("## 핵심 지표"), "");
        metrics.forEach(function (m) {
          lines.push("- **" + evTr(m.k) + "**: " + evTr(m.v) + " (" + evTr(m.note) + ")");
        });
        lines.push("", evTr("## 검증 항목 분해"), "", evTr("| 항목 | 담당 | 결과 | 기준 시각 |"), "|---|---|---|---|");
        (rep.rows || []).forEach(function (row) {
          lines.push("| " + evTr(row.item) + " | " + evTr(row.owner) + " | " + evTr(row.result) + " | " + evTr(row.asOf) + " |");
        });
        lines.push("", evTr("## 데이터 출처 연결 상태"), "");
        (rep.sources || []).forEach(function (s) {
          lines.push("- " + evTr(s.name) + ": " + evTr(s.state) + " (" + evTr(s.asOf) + ")");
        });
        downloadText(rep.id + "-" + repState.win + ".md", lines.join("\n") + "\n", "text/markdown;charset=utf-8", rep.title + " Markdown 파일을 내보냈습니다.");
        updateReportLastGeneratedBadge(new Date().toISOString());
        safePushActivity({ panel: "reports", action: "report.export_markdown", title: rep.title || rep.id });
        flashButtonFeedback(document.getElementById("evRepExportMenuBtn"), "저장됨 ✓", 1800);
      });
    });
    function formatLocalIsoDate() {
      var d = new Date();
      var pad = function (n) { return String(n).padStart(2, "0"); };
      return d.getFullYear() + "-" + pad(d.getMonth() + 1) + "-" + pad(d.getDate());
    }

    function buildReportPdfFilename(rep, variant, win) {
      var safeId = String((rep && rep.id) || "report").replace(/[^A-Za-z0-9._-]/g, "-");
      var v = variant === "detailed" ? "detailed" : "executive";
      return "fdai-report-" + safeId + "-" + v + "-" + String(win || "7d") + "-" + formatLocalIsoDate() + ".pdf";
    }

    document.getElementById("evRepPrintPdf").addEventListener("click", function () {
      if (repPrintBusy) return;
      var btn = this;
      var rep = REPORTS.find(function (r) { return r.id === repState.selectedId; }) || REPORTS[0];
      if (!rep) { showToast("인쇄할 보고서가 없습니다."); return; }
      repPrintBusy = true;
      btn.disabled = true;
      btn.setAttribute("aria-busy", "true");
      if (!btn.dataset.origLabel) btn.dataset.origLabel = btn.textContent;
      btn.textContent = "인쇄 준비 중...";
      var techDetails = document.getElementById("evRepTechDetails");
      var wasOpen = techDetails ? techDetails.open : false;
      if (techDetails) techDetails.open = true;
      computeReportContentHash(rep).then(function (digest) {
        var hashEl = document.getElementById("evRepHashVal");
        if (hashEl) hashEl.textContent = digest;
        showToast("인쇄 대화상자에서 'PDF로 저장'을 선택하면 텍스트 검색 가능한 벡터 PDF가 저장됩니다.");
        setTimeout(function () {
          var prevTitle = document.title;
          try {
            document.title = buildReportPdfFilename(rep, "executive", repState.win).replace(/\.pdf$/, "");
            window.print();
          } catch (_e) {
            window.__fdaiReportDiag?.("evidence", _e);
          } finally {
            document.title = prevTitle;
          }
          if (techDetails) techDetails.open = wasOpen;
          repPrintBusy = false;
          btn.disabled = false;
          btn.removeAttribute("aria-busy");
          btn.textContent = btn.dataset.origLabel || "인쇄 · PDF 저장";
        }, 120);
      }).catch(function (_e) {
        window.__fdaiReportDiag?.("evidence", _e);
        repPrintBusy = false;
        btn.disabled = false;
        btn.removeAttribute("aria-busy");
        btn.textContent = btn.dataset.origLabel || "인쇄 · PDF 저장";
      });
    });

    function setReportPdfButtonsDisabled(disabled) {
      ["evRepPdf", "evRepPdfDetailed", "evRepXlsx", "evRepPrintPdf"].forEach(function (id) {
        var el = document.getElementById(id);
        if (!el) return;
        el.disabled = !!disabled;
        if (disabled) el.setAttribute("aria-busy", "true");
        else el.removeAttribute("aria-busy");
      });
    }

    var _repPdfStatusHideTimer = null;
    function setReportPdfStatus(state, message, onRetry) {
      var bar = document.getElementById("evRepPdfStatus");
      if (!bar) return;
      if (_repPdfStatusHideTimer) {
        clearTimeout(_repPdfStatusHideTimer);
        _repPdfStatusHideTimer = null;
      }
      if (!state || !message) {
        bar.hidden = true;
        bar.replaceChildren();
        return;
      }
      var dotColor = state === "error"
        ? "var(--sig-sec)"
        : (state === "done" ? "var(--sig-live)" : "var(--sig-auto)");
      var children = [
        mk("span", { className: "ev-pdf-status-main" }, [
          mk("span", { className: "cs-dot", style: { background: dotColor } }),
          mk("span", { text: evTr(message) })
        ])
      ];
      if (state === "error" && typeof onRetry === "function") {
        children.push(
          mk("button", {
            type: "button",
            className: "cs-btn cs-btn-sm cs-btn-accent",
            "data-action-surface": "none",
            text: evTr("다시 시도"),
            onClick: onRetry
          })
        );
      }
      bar.replaceChildren.apply(bar, children);
      bar.hidden = false;
      if (state === "done") {
        _repPdfStatusHideTimer = setTimeout(function () {
          bar.hidden = true;
          bar.replaceChildren();
        }, 4200);
      }
    }

    function runReportPdfDownload(btn, variant) {
      if (repPdfBusy) return;
      var rep = REPORTS.find(function (r) { return r.id === repState.selectedId; }) || REPORTS[0];
      if (!rep) { showToast("내려받을 보고서가 없습니다."); return; }
      repPdfBusy = true;
      setReportPdfButtonsDisabled(true);
      if (!btn.dataset.origLabel) btn.dataset.origLabel = btn.textContent;
      var defaultLabel = evTr(variant === "detailed" ? "상세 PDF 내려받기" : "요약 PDF 내려받기");
      btn.textContent = evTr(variant === "detailed" ? "상세 PDF 생성 중..." : "PDF 생성 중...");
      setReportPdfStatus("busy", variant === "detailed"
        ? "상세 운영 보고서 PDF를 생성하고 있습니다. 완료될 때까지 잠시 기다려 주세요..."
        : "요약 운영 보고서 PDF를 생성하고 있습니다. 완료될 때까지 잠시 기다려 주세요...");

      var pdfLang = (repState.lang === "en" || repState.lang === "ko")
        ? repState.lang
        : ((window.fdaiV1I18n && typeof window.fdaiV1I18n.isEn === "function" && window.fdaiV1I18n.isEn()) ? "en" : "ko");
      var filename = buildReportPdfFilename(rep, variant, repState.win);
      var variantLabel = variant === "detailed" ? "상세 운영 보고서" : "요약 운영 보고서";
      var vectorUrl = "/api/v1/evidence/reports/export.pdf?variant=" + encodeURIComponent(variant) +
        "&lang=" + encodeURIComponent(pdfLang) +
        "&window=" + encodeURIComponent(repState.win) +
        "&scope=" + encodeURIComponent(repState.scope) +
        "&report_id=" + encodeURIComponent(rep.id || "");

      var pdfAbortCtrl = null;
      var pdfTimeoutId = null;
      if (typeof AbortController === "function") {
        abortPanelChannel("reports-pdf");
        pdfAbortCtrl = new AbortController();
        panelAbortControllers["reports-pdf"] = pdfAbortCtrl;
        pdfTimeoutId = setTimeout(function () {
          try { pdfAbortCtrl.abort(); } catch (_e) {}
        }, 30000);
      }
      var pdfFetchOpts = {
        method: "GET",
        credentials: "same-origin",
        headers: { "Accept": "application/pdf" }
      };
      if (pdfAbortCtrl) pdfFetchOpts.signal = pdfAbortCtrl.signal;

      function restorePdfButton() {
        repPdfBusy = false;
        setReportPdfButtonsDisabled(false);
        btn.textContent = btn.dataset.origLabel || defaultLabel;
      }

      fetch(vectorUrl, pdfFetchOpts).then(function (resp) {
        if (pdfTimeoutId) { clearTimeout(pdfTimeoutId); pdfTimeoutId = null; }
        if (pdfAbortCtrl && panelAbortControllers["reports-pdf"] === pdfAbortCtrl) delete panelAbortControllers["reports-pdf"];
        var ct = (resp && resp.headers && resp.headers.get("content-type")) || "";
        if (resp && resp.ok && ct.toLowerCase().indexOf("application/pdf") !== -1) {
          return resp.blob().then(function (blob) {
            if (blob && blob.size > 1024) {
              downloadBlob(filename, blob, variantLabel + " 벡터 PDF 파일(" + filename + ")을 내려받았습니다.");
              var genIso = new Date().toISOString();
              updateReportLastGeneratedBadge(genIso);
              safePushActivity({ panel: "reports", action: "report.export_pdf", title: variantLabel + " (" + filename + ")" });
              safeNotifyGlobal({
                level: "success",
                title: evTr("운영 보고서 PDF 생성 완료"),
                body: evTr(variantLabel + " PDF 내려받기가 완료되었습니다 (" + filename + ").")
              });
              flashButtonFeedback(btn, "저장됨 ✓", 1800);
              setReportPdfStatus("done", variantLabel + " PDF 내려받기가 완료되었습니다 (" + filename + ").");
              return true;
            }
            return false;
          });
        }
        return false;
      }).catch(function (_e) {
        if (pdfTimeoutId) { clearTimeout(pdfTimeoutId); pdfTimeoutId = null; }
        if (pdfAbortCtrl && panelAbortControllers["reports-pdf"] === pdfAbortCtrl) delete panelAbortControllers["reports-pdf"];
        if (_e && _e.name === "AbortError") return "aborted";
        window.__fdaiReportDiag?.("evidence", _e);
        return false;
      }).then(function (servedVector) {
        if (servedVector === "aborted") {
          restorePdfButton();
          setReportPdfStatus(null, "");
          return;
        }
        if (servedVector) {
          repPdfBusy = false;
          setReportPdfButtonsDisabled(false);
          return;
        }
        var detailedPromise = (variant === "detailed")
          ? (liveFetchJson(
                "/api/v1/evidence/reports/detailed?window=" + encodeURIComponent(repState.win) +
                "&scope=" + encodeURIComponent(repState.scope) +
                "&report_id=" + encodeURIComponent(rep.id || ""),
                "reports-detailed"
              ).then(function (res) {
                return (res && res.ok && res.data && res.data.measurement_state === "measured" && res.data.data)
                  ? res.data.data
                  : null;
              }))
          : Promise.resolve(null);

        return Promise.all([computeReportContentHash(rep), loadFdaiBrandLogoImage(), detailedPromise]).then(function (triple) {
          var digest = triple[0];
          var logoImg = triple[1];
          var detailed = triple[2];
          try {
            var pdfBlob = buildReportPdfBlob(rep, digest, logoImg, {
              variant: variant,
              detailedData: detailed
            });
            downloadBlob(filename, pdfBlob, variantLabel + " PDF 파일(" + filename + ")을 내려받았습니다.");
            updateReportLastGeneratedBadge(new Date().toISOString());
            safePushActivity({ panel: "reports", action: "report.export_pdf", title: variantLabel + " (" + filename + ")" });
            safeNotifyGlobal({
              level: "success",
              title: evTr("운영 보고서 PDF 생성 완료"),
              body: evTr(variantLabel + " PDF 내려받기가 완료되었습니다 (" + filename + ").")
            });
            flashButtonFeedback(btn, "저장됨 ✓", 1800);
            setReportPdfStatus("done", variantLabel + " PDF 내려받기가 완료되었습니다 (" + filename + ").");
          } catch (err) {
            window.__fdaiReportDiag?.("evidence", err);
            var errMsg = err && err.message ? err.message : "일시적인 브라우저 렌더링 오류";
            btn.textContent = btn.dataset.origLabel || defaultLabel;
            safeNotifyGlobal({
              level: "error",
              title: evTr("운영 보고서 PDF 생성 실패"),
              body: evTr("PDF 생성에 실패했습니다 (" + errMsg + "). 네트워크 및 메모리 상태를 확인한 뒤 다시 시도해 주세요.")
            });
            setReportPdfStatus(
              "error",
              "PDF 생성에 실패했습니다 (" + errMsg + "). 네트워크 및 메모리 상태를 확인한 뒤 다시 시도해 주세요.",
              function () { runReportPdfDownload(btn, variant); }
            );
            showToast("PDF 생성 중 오류가 발생했습니다: " + errMsg);
          } finally {
            repPdfBusy = false;
            setReportPdfButtonsDisabled(false);
          }
        });
      }).catch(function (_e) {
        window.__fdaiReportDiag?.("evidence", _e);
        restorePdfButton();
        safeNotifyGlobal({
          level: "error",
          title: evTr("운영 보고서 PDF 생성 실패"),
          body: evTr("PDF 생성 요청이 완료되지 못했습니다. 잠시 후 다시 시도해 주세요.")
        });
        setReportPdfStatus(
          "error",
          "PDF 생성 요청이 완료되지 못했습니다. 잠시 후 다시 시도해 주세요.",
          function () { runReportPdfDownload(btn, variant); }
        );
        showToast("PDF 생성에 실패했습니다. 다시 시도해 주세요.");
      });
    }

    document.getElementById("evRepPdf").addEventListener("click", function () {
      runReportPdfDownload(this, "executive");
    });
    var repPdfDetailedBtn = document.getElementById("evRepPdfDetailed");
    if (repPdfDetailedBtn) {
      repPdfDetailedBtn.addEventListener("click", function () {
        runReportPdfDownload(this, "detailed");
      });
    }
    var repXlsxBtn = document.getElementById("evRepXlsx");
    if (repXlsxBtn) {
      repXlsxBtn.addEventListener("click", function () {
        var btn = this;
        if (repPdfBusy) return;
        var rep = REPORTS.find(function (r) { return r.id === repState.selectedId; }) || REPORTS[0];
        var xlsxLang = (repState.lang === "en" || repState.lang === "ko")
          ? repState.lang
          : ((window.fdaiV1I18n && typeof window.fdaiV1I18n.isEn === "function" && window.fdaiV1I18n.isEn()) ? "en" : "ko");
        var safeWin = String(repState.win || "7d").replace(/[^a-zA-Z0-9_-]/g, "");
        var isSecRep = rep && rep.id === "security-posture-live";
        var filename = (isSecRep ? "fdai-security-entra-report-" : "fdai-evidence-report-") + safeWin + "-" + xlsxLang + ".xlsx";
        var xlsxUrl = "/api/v1/evidence/reports/export.xlsx?lang=" + encodeURIComponent(xlsxLang) +
          "&window=" + encodeURIComponent(repState.win || "7d") +
          "&scope=" + encodeURIComponent(repState.scope || "all") +
          "&report_id=" + encodeURIComponent((rep && rep.id) || "");

        repPdfBusy = true;
        if (!btn.dataset.origLabel) btn.dataset.origLabel = btn.textContent;
        setReportPdfButtonsDisabled(true);
        btn.textContent = evTr("Excel 생성 중...");
        setReportPdfStatus("busy", evTr("운영 보고서 Excel (.xlsx) 파일을 생성하고 있습니다..."));

        fetch(xlsxUrl, {
          method: "GET",
          credentials: "same-origin",
          headers: { "Accept": "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" }
        }).then(function (resp) {
          var ct = (resp && resp.headers && resp.headers.get("content-type")) || "";
          if (!resp || !resp.ok || ct.toLowerCase().indexOf("spreadsheetml.sheet") === -1) {
            throw new Error("xlsx_export_unavailable");
          }
          return resp.blob();
        }).then(function (blob) {
          downloadBlob(filename, blob, evTr("운영 보고서 Excel 파일(" + filename + ")을 내려받았습니다."));
          updateReportLastGeneratedBadge(new Date().toISOString());
          safePushActivity({ panel: "reports", action: "report.export_xlsx", title: "Excel (.xlsx) (" + filename + ")" });
          safeNotifyGlobal({
            level: "success",
            title: evTr("운영 보고서 Excel 생성 완료"),
            body: evTr("Excel (.xlsx) 내려받기가 완료되었습니다 (" + filename + ").")
          });
          flashButtonFeedback(btn, evTr("저장됨 ✓"), 1800);
          setReportPdfStatus("done", evTr("Excel (.xlsx) 내려받기가 완료되었습니다 (" + filename + ")."));
        }).catch(function (_e) {
          window.__fdaiReportDiag?.("evidence", _e);
          btn.textContent = btn.dataset.origLabel || "Excel (.xlsx)";
          safeNotifyGlobal({
            level: "error",
            title: evTr("운영 보고서 Excel 생성 실패"),
            body: evTr("Excel 파일 생성에 실패했습니다. 데이터 연결 상태를 확인한 뒤 다시 시도해 주세요.")
          });
          setReportPdfStatus("error", evTr("Excel 파일 생성에 실패했습니다. 잠시 후 다시 시도해 주세요."));
          showToast(evTr("Excel 생성에 실패했습니다."));
        }).finally(function () {
          repPdfBusy = false;
          setReportPdfButtonsDisabled(false);
          if (btn.textContent === evTr("Excel 생성 중...")) {
            btn.textContent = btn.dataset.origLabel || "Excel (.xlsx)";
          }
        });
      });
    }
    var repShiftHandoverBtn = document.getElementById("evRepShiftHandover");
    if (repShiftHandoverBtn) {
      repShiftHandoverBtn.addEventListener("click", function () {
        var btn = this;
        var rep = REPORTS.find(function (r) { return r.id === repState.selectedId; }) || REPORTS[0];
        if (window.fdaiShiftHandover && typeof window.fdaiShiftHandover.download === "function") {
          try {
            window.fdaiShiftHandover.download({
              domain: "evidence",
              panel: "reports",
              reportId: rep ? rep.id : "",
              window: repState.win,
              scope: repState.scope,
              timezone: getActiveEvidenceTz()
            });
            safePushActivity({ panel: "reports", action: "report.shift_handover", title: (rep && rep.title) || "교대 핸드오버 패키지" });
            flashButtonFeedback(btn, "저장됨 ✓", 1800);
            showToast("교대 핸드오버 패키지(.md)를 내려받았습니다.");
            return;
          } catch (_e) {
            window.__fdaiReportDiag?.("evidence", _e);
          }
        }
        var nowIso = new Date().toISOString();
        var lines = [
          "# FDAI 교대 핸드오버 패키지 (Shift Handover)",
          "- 생성 시각 (" + getActiveEvidenceTz() + "): " + safeFormatTimezone(nowIso, "full"),
          "- 보고서: " + (rep ? (rep.title + " (" + rep.id + ")") : "종합 운영 현황"),
          "- 기간 / 범위: " + (repState.win || "7d") + " / " + (repState.scope || "all"),
          "- 무결성 요약: " + ((rep && rep.integritySummary) || integrityCheckText()),
          "- Read-Only Handover Package (execution_authority=false)",
          ""
        ];
        if (rep && Array.isArray(rep.executiveHighlights) && rep.executiveHighlights.length) {
          lines.push("## 핵심 인수인계 요약", "");
          rep.executiveHighlights.forEach(function (h, i) { lines.push((i + 1) + ". " + evTr(h)); });
          lines.push("");
        }
        if (rep && Array.isArray(rep.decisions) && rep.decisions.length) {
          lines.push("## 승인 대기 · 검토 요청 사항", "", "| 구분 | 사항 | 사유 및 영향 | 담당 · 기한 |", "|---|---|---|---|");
          rep.decisions.forEach(function (d) {
            lines.push("| " + evTr(d.kind || "-") + " | " + evTr(d.title || "-") + " | " + evTr(d.reason || "-") + " | " + evTr(d.owner || "지정 필요") + " |");
          });
          lines.push("");
        }
        var fname = "fdai-shift-handover-" + formatLocalIsoDate() + ".md";
        downloadText(fname, lines.join("\n") + "\n", "text/markdown;charset=utf-8", "교대 핸드오버 패키지(.md)를 내려받았습니다.");
        safePushActivity({ panel: "reports", action: "report.shift_handover", title: fname });
        flashButtonFeedback(btn, "저장됨 ✓", 1800);
      });
    }

    var LIVE_REP_WIN_OPTIONS = [
      { value: "7d", label: "기간: 최근 7일" },
      { value: "30d", label: "기간: 최근 30일" },
      { value: "90d", label: "기간: 최근 90일" }
    ];

    var liveHydrationFlags = { audit: false, trace: false, rca: false, reports: false };
    var auditLiveMeta = { nextBeforeSeq: null, hasMore: false, totalCount: 0, loading: false, serverQuery: "" };
    var pinnedDeepLinkAuditRecord = null;
    var lastPulseTick = -1;
    var lastPulseAuditSeq = 0;
    var lastPulseMeta = { seq: null, latency: null, total: null };
    var livePanelsCleared = false;

    /** What the integrity check really covered. It recomputes only the newest records, so the text says how many. */
    function integrityCheckText() {
      var status = liveBridgeState.integrity || "not-measured";
      if (liveBridgeState.integrityAlert) return "점검한 기록에서 이상 발견";
      if (status !== "verified") return "기록 점검 안 됨";
      var block = liveBridgeState.integrityBlock || {};
      var checked = Number(block.checked_window) || 0;
      if (!checked) return "점검 범위 미확인";
      var total = Number(block.current_record_count) || 0;
      return (total > 0 && total <= checked ? "전체 " : "최신 ") + fmtNum(checked) + "건 점검 이상 없음";
    }
    function renderLiveBridgeBadge() {
      var badge = document.getElementById("evLiveBridgeBadge");
      if (!badge) return;
      if (liveBridgeState.integrityAlert) {
        setBadge(badge, "sec", "감사 무결성 경고");
        badge.setAttribute("data-ut-val", "무결성 점검 필요");
        badge.setAttribute("data-ut-body", "위변조 방지 연결 결손 또는 변조 경고가 탐지되었습니다. 즉시 운영 이력을 확인하세요.");
        return;
      }
      if (lastPulseMeta.seq !== null) {
        setBadge(badge, "live", "실시간");
        badge.setAttribute("data-ut-val", "실시간 동기화 중");
        syncStreamingIndicators(true);
      } else if (liveBridgeState.measurement_state === "measured") {
        setBadge(badge, "live", "실시간");
        badge.setAttribute("data-ut-val", "실측 연결됨");
        syncStreamingIndicators(true);
      } else {
        setBadge(badge, "neutral", "연결 안 됨");
        badge.setAttribute("data-ut-val", "미측정");
        syncStreamingIndicators(false);
      }
      // The badge itself stays one word. How much was checked is in its hint.
      badge.setAttribute("data-ut-body", integrityCheckText());
    }

    function applyAuditKpiCard(id, valText, subText, utTitle, utVal, utBody) {
      var btn = document.getElementById(id);
      if (!btn) return;
      var v = btn.querySelector(".aud-kpi-val");
      var s = btn.querySelector(".aud-kpi-sub");
      if (v && valText !== undefined) v.textContent = valText;
      if (s && subText !== undefined) s.textContent = subText;
      evWaitFigure(v, subText);
      if (utTitle !== undefined) btn.setAttribute("data-ut-title", utTitle);
      if (utVal !== undefined) btn.setAttribute("data-ut-val", utVal);
      if (utBody !== undefined) btn.setAttribute("data-ut-body", utBody);
    }


    function clearMockScopesForLive() {
      var repScopeEl = document.getElementById("evRepScope");
      if (repScopeEl) {
        setSelectOptions(repScopeEl, [{ value: "all", label: "전체 연결 범위" }], "all");
        repState.scope = "all";
      }
      var topSubEl = document.querySelector("[data-sub-filter]");
      if (topSubEl) {
        setSelectOptions(topSubEl, [{ value: "all", label: "구독: 전체" }], "all");
      }
      var repWinEl = document.getElementById("evRepWindow");
      if (repWinEl) {
        var curWin = repWinEl.value || repState.win || "7d";
        setSelectOptions(repWinEl, LIVE_REP_WIN_OPTIONS, curWin);
      }
    }

    function applyLiveScopesToSelects(scopes, totalResources) {
      var list = Array.isArray(scopes) ? scopes : [];
      var totalLabel = typeof totalResources === "number" && totalResources > 0
        ? ("전체 연결 범위 (" + fmtNum(totalResources) + "개 리소스)")
        : "전체 연결 범위";
      var opts = [{ value: "all", label: totalLabel }];
      var validIds = { all: true };
      list.forEach(function (s) {
        if (!s || !s.id) return;
        validIds[s.id] = true;
        var rawLbl = s.label || hzShortSub(s.id);
        var cleanLbl = rawLbl.replace(/scope-[0-9a-f-]{12,}/gi, function (m) { return hzShortSub(m); });
        opts.push({ value: s.id, label: hzClean(cleanLbl) });
      });

      var repScopeEl = document.getElementById("evRepScope");
      if (repScopeEl) {
        var prevScope = repState.scope || "all";
        repState.scope = validIds[prevScope] ? prevScope : "all";
        setSelectOptions(repScopeEl, opts, repState.scope);
      }
      var topSubEl = document.querySelector("[data-sub-filter]");
      if (topSubEl) {
        var prevTop = topSubEl.value || "all";
        setSelectOptions(topSubEl, [{ value: "all", label: "구독: 전체" }].concat(opts.slice(1)), validIds[prevTop] ? prevTop : "all");
      }
    }

    var panelAbortControllers = {};
    var stalePanels = {};
    var lastSyncedSeqByPanel = {};
    var deferredPulsePending = false;

    function abortPanelChannel(channel) {
      if (!channel || !panelAbortControllers[channel]) return;
      try { panelAbortControllers[channel].abort(); } catch (_e) { window.__fdaiReportDiag?.("evidence", _e); }
      delete panelAbortControllers[channel];
    }

    function abortAllPanelChannels() {
      Object.keys(panelAbortControllers).forEach(abortPanelChannel);
    }
    if (typeof window !== "undefined" && typeof window.addEventListener === "function") {
      window.addEventListener("pagehide", abortAllPanelChannels);
    }

    function liveFetchJson(url, channel) {
      var opts = { headers: { Accept: "application/json" } };
      var ctrl = null;
      var timeoutId = null;
      if (typeof AbortController === "function") {
        if (channel) abortPanelChannel(channel);
        ctrl = new AbortController();
        if (channel) panelAbortControllers[channel] = ctrl;
        opts.signal = ctrl.signal;
        timeoutId = setTimeout(function () {
          try { ctrl.abort(); } catch (_e) {}
        }, 15000);
      }
      var liveApi = window.fdaiV1Live;
      if (!ctrl && liveApi && typeof liveApi.fetchJson === "function") {
        return liveApi.fetchJson(url);
      }
      return fetch(url, opts)
        .then(function (r) {
          if (timeoutId) { clearTimeout(timeoutId); timeoutId = null; }
          if (ctrl && channel && panelAbortControllers[channel] === ctrl) delete panelAbortControllers[channel];
          return r.json()
            .then(function (d) { return { ok: r.ok, status: r.status, data: d }; })
            .catch(function (_e) { window.__fdaiReportDiag?.("evidence", _e); return { ok: false, status: r.status || 0, data: null }; });
        })
        .catch(function (err) {
          if (timeoutId) { clearTimeout(timeoutId); timeoutId = null; }
          if (ctrl && channel && panelAbortControllers[channel] === ctrl) delete panelAbortControllers[channel];
          if (err && err.name === "AbortError") {
            return { ok: false, status: 0, data: null, aborted: true };
          }
          window.__fdaiReportDiag?.("evidence", err);
          return { ok: false, status: 0, data: null };
        });
    }

    function renderPanelById(panelId) {
      if (panelId === "audit") renderAuditList();
      else if (panelId === "trace") renderTrace();
      else if (panelId === "rca") renderRca();
      else if (gcScreens.has(panelId)) gcDraw(gcScreens.get(panelId));
      else if (panelId === "reports") renderReports();
    }

    function clearAllPanelsForLive() {
      abortAllPanelChannels();
      AUDIT_RECORDS = [];
      TRACES = {};
      RCA_CASES = {};
      REPORTS = [];
      lastTraceRenderSig = "";
      lastReportChartsSig = "";
      stalePanels = {};
      lastSyncedSeqByPanel = {};
      liveHydrationFlags = { audit: false, trace: false, rca: false, browser: false, conv: false, reports: false };
      livePanelStatus = {
        audit: "loading",
        trace: "loading",
        rca: "loading",
        reports: "loading"
      };
      livePanelReason = {};
      auditLiveMeta = { nextBeforeSeq: null, hasMore: false, totalCount: 0, loading: false, serverQuery: "", serverAgent: "" };
      knownLiveAuditAgents = {};
      auditState.corr = "";
      pinnedDeepLinkAuditRecord = null;
      var trResetBtn = document.getElementById("evTraceLookupReset");
      if (trResetBtn) trResetBtn.hidden = true;
      closeAllActionMenus();

      auditState.selectedSeq = null;
      setAuditDrawerOpen(false);
      ["evAuditKpiAll", "evAuditKpiApproval", "evAuditKpiAction", "evAuditKpiIntegrity"].forEach(function (id) {
        applyAuditKpiCard(id, "-", evTx("불러오는 중", "Loading"));
      });
      renderAuditRatioBar(null, false);
      setSelectOptions(document.getElementById("evAuditAgent"), [{ value: "all", label: "모든 에이전트" }], "all");
      auditState.agent = "all";
      var moreBar = document.getElementById("evAuditMoreBar");
      if (moreBar) moreBar.hidden = true;

      traceState.id = "";
      traceState.spanIdx = 0;
      traceCases = [];
      traceAnswer = null;

      rcaState.caseId = "";
      rcaAnswer = null;

      repState.selectedId = "";
      clearMockScopesForLive();

