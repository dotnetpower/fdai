    function toneCssBarColor(tone) {
      var t = safeTone(tone);
      if (t === "live") return "var(--sig-live, #059669)";
      if (t === "human") return "var(--sig-human, #d97706)";
      if (t === "sec") return "var(--sig-sec, #dc2626)";
      if (t === "sre") return "var(--sig-sre, #4f46e5)";
      if (t === "auto") return "var(--sig-auto, #2563eb)";
      return "var(--cs-text-soft, #64748b)";
    }

    function handleReportChartBarActivate(rawLabel, isScopeBar) {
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
          if (isEvidenceLiveMode()) hydrateEvidencePanel("reports");
          else renderReports();
          showToast("보고서 범위를 '" + rawLabel + "' 기준으로 전환했습니다.");
          return;
        }
      }
      var allRows = document.querySelectorAll("#evRepDecisions tr, #evRepTable tr");
      var matched = null;
      var kw = String(rawLabel).split(/\s+/)[0] || "";
      allRows.forEach(function (tr) {
        tr.classList.remove("ev-rep-row-focus");
        if (!matched && kw && (tr.textContent || "").indexOf(kw) !== -1) {
          matched = tr;
        }
      });
      if (matched) {
        matched.classList.add("ev-rep-row-focus");
        matched.scrollIntoView({ behavior: prefersReducedMotion() ? "auto" : "smooth", block: "nearest" });
        showToast("'" + rawLabel + "' 관련 세부 근거 항목을 강조했습니다.");
      } else {
        showToast("'" + rawLabel + "' 실측 수치를 확인했습니다.");
      }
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
          "data-ut-meta": isScopeBar ? "클릭하여 해당 리소스 그룹으로 보고서 범위 필터링" : "클릭하여 하단 세부 점검 항목 강조",
          "data-ut-tone": isNull ? "neutral" : barTone,
          onClick: function () { handleReportChartBarActivate(rawLabel, !!isScopeBar); }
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
      var isEn = window.fdaiV4I18n && typeof window.fdaiV4I18n.isEn === "function" && window.fdaiV4I18n.isEn();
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

    function clearReportPreview(titleText, subText, badgeText) {
      document.getElementById("evRepTitle").textContent = titleText || "선택된 보고서 없음";
      document.getElementById("evRepSub").textContent = subText || "표시할 운영 보고서가 없습니다.";
      setBadge(document.getElementById("evRepAvailBadge"), "neutral", badgeText || "수집된 데이터 없음");
      setBadge(document.getElementById("evRepAvailBadgeFallback"), "neutral", badgeText || "수집된 데이터 없음");
      ["evRepExecBriefCard", "evRepScorecardsCard", "evRepDecisionsCard", "evRepChartsCard", "evRepBlindSpotsCard"].forEach(function (id) {
        var card = document.getElementById(id);
        if (card) card.hidden = true;
      });
      var metricsCard = document.getElementById("evRepMetricsCard");
      if (metricsCard) metricsCard.hidden = false;
      var fb = document.getElementById("evRepAvailBadgeFallback");
      if (fb) fb.hidden = false;
      document.getElementById("evRepMetrics").replaceChildren(
        mk("div", { className: "ev-report-kpi is-unavailable" }, [
          mk("span", { text: "실측 상태" }),
          mk("strong", { text: badgeText || "수집된 데이터 없음" }),
          mk("span", { text: subText || "수집된 운영 보고서 데이터가 없습니다." })
        ])
      );
      document.getElementById("evRepTable").replaceChildren(
        mk("tr", null, [mk("td", { colspan: "4", className: "cell-muted", text: "표시할 검증 항목이 없습니다." })])
      );
      document.getElementById("evRepHashVal").textContent = "-";
      document.getElementById("evRepProvKind").textContent = "-";
      document.getElementById("evRepSourceCount").textContent = "0개 출처";
      document.getElementById("evRepSources").replaceChildren();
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
      var libTitle = document.getElementById("evRepLibTitle");
      if (isEvidenceLiveMode() && livePanelStatus.reports === "loading") {
        setPanelBusy("reports", true);
        if (libTitle) libTitle.textContent = "보고서 라이브러리 (불러오는 중...)";
        listEl.replaceChildren(mk("div", { className: "ev-empty-box" }, [mk("span", { text: "실시간 운영 보고서를 불러오는 중입니다..." })]));
        clearReportPreview("운영 보고서 불러오는 중...", "실측 원장 및 온톨로지 투영을 집계하고 있습니다.", "실측 조회 중");
        return;
      }
      setPanelBusy("reports", false);
      if (isEvidenceLiveMode() && livePanelStatus.reports === "not-measured") {
        var rTxt = livePanelReason.reports || "실시간 원천에 연결되지 않았습니다.";
        if (libTitle) libTitle.textContent = "보고서 라이브러리 (미측정)";
        listEl.replaceChildren(
          makeEmptyStateCard({
            title: "실시간 운영 보고서 미연결",
            badge: "미측정",
            badgeTone: "neutral",
            desc: "현재 백엔드 응답을 확인할 수 없습니다. (" + rTxt + ")",
            actions: [
              { label: "다시 시도", accent: true, onClick: function () { hydrateEvidencePanel("reports"); } },
              { label: "Sample 체험 보기", onClick: switchToSamplePreview }
            ]
          })
        );
        clearReportPreview("운영 보고서 미측정", rTxt, "미측정");
        return;
      }

      var q = repState.q.trim().toLowerCase();
      var repStatusQ = (repState.status || "").trim().toLowerCase();
      var repSevQ = (repState.severity || "").trim().toLowerCase();
      var repActorQ = (repState.actor || "").trim().toLowerCase();
      var hasRepFilter = !!(q || repStatusQ || (repSevQ && repSevQ !== "all") || repActorQ);
      var list = REPORTS.filter(function (r) {
        if (repStatusQ) {
          var stHay = (String(r.status || "") + " " + String(r.availLabel || "") + " " + String(r.tone || "")).toLowerCase();
          if (stHay.indexOf(repStatusQ) === -1) return false;
        }
        if (repSevQ && repSevQ !== "all") {
          var isCrit = r.tone === "sec";
          var isWarn = r.tone === "human" || r.tone === "sre";
          if ((repSevQ === "critical" || repSevQ === "high") && !isCrit) return false;
          if ((repSevQ === "attention" || repSevQ === "medium" || repSevQ === "warn") && !isWarn) return false;
          if ((repSevQ === "normal" || repSevQ === "low") && (isCrit || isWarn)) return false;
        }
        if (repActorQ) {
          var rowOwners = (Array.isArray(r.rows) ? r.rows.map(function (rw) { return rw.owner || ""; }).join(" ") : "");
          if ((String(r.title || "") + " " + rowOwners).toLowerCase().indexOf(repActorQ) === -1) return false;
        }
        if (!q) return true;
        return (r.id + " " + r.title + " " + r.category).toLowerCase().indexOf(q) !== -1;
      });
      var repCountEl = document.getElementById("evRepCount");
      var repClearBtn = document.getElementById("evRepSearchClear");
      if (repCountEl) {
        repCountEl.textContent = "표시 " + list.length + " / " + REPORTS.length + "종";
      }
      if (repClearBtn) {
        repClearBtn.hidden = !hasRepFilter;
      }
      if (libTitle) {
        libTitle.textContent = isEvidenceLiveMode()
          ? ("보고서 라이브러리 (" + REPORTS.length + "종 · 실측)")
          : ("보고서 라이브러리 (" + REPORTS.length + "종 · Sample)");
      }
      if (list.length === 0) {
        var isRepLiveZero = REPORTS.length === 0 && isEvidenceLiveMode() && !hasRepFilter;
        var emptyMsg = isRepLiveZero
          ? "수집된 운영 보고서가 없습니다 (0건 · 실측)."
          : "검색어·필터 조건과 일치하는 보고서가 없습니다.";
        var repEmptyActs = [];
        if (hasRepFilter) {
          repEmptyActs.push({
            label: "검색 지우기",
            accent: true,
            onClick: function () {
              repState.q = "";
              repState.status = "";
              repState.severity = "";
              repState.actor = "";
              var si = document.getElementById("evRepSearch");
              if (si) si.value = "";
              setPanelDeepLinkNotice("reports", null);
              renderReports();
            }
          });
        }
        if (isRepLiveZero) {
          repEmptyActs.push({ label: "Sample 체험 보기", onClick: switchToSamplePreview });
        }
        listEl.replaceChildren(
          makeEmptyStateCard({
            title: isRepLiveZero ? "생성된 운영 보고서 없음 (0건)" : "일치하는 보고서가 없습니다",
            badge: isRepLiveZero ? "실측 0건" : "검색 결과 없음",
            badgeTone: "neutral",
            desc: emptyMsg,
            actions: repEmptyActs
          })
        );
        clearReportPreview("표시할 운영 보고서 없음", emptyMsg, isRepLiveZero ? "수집 항목 없음" : "일치 없음");
        return;
      }
      if (!list.some(function (r) { return r.id === repState.selectedId; })) {
        repState.selectedId = list[0].id;
      }

      preserveScroll(listEl, function () {
        listEl.replaceChildren.apply(
          listEl,
          list.map(function (r) {
            var on = r.id === repState.selectedId;
            return mk("button", {
              type: "button",
              className: "wb-item" + (on ? " is-active is-selected" : ""),
              "data-rep-id": r.id,
              "data-item-id": "report:" + r.id,
              "aria-selected": String(on),
              "aria-pressed": String(on),
              onClick: function () {
                repState.selectedId = r.id;
                saveEvidenceUiPrefs();
                setUrlSelectedItem("report:" + r.id);
                renderReports();
              }
            }, [
              mk("div", { className: "wb-item-top" }, [mk("span", { text: r.title })]),
              mk("div", { className: "wb-item-sub", text: r.category }),
              mk("div", { className: "wb-item-meta" }, [
                makeStatusInlineEl(r.tone, r.status),
                mk("span", { className: "ev-num-tabular cell-muted", text: r.version })
              ])
            ]);
          })
        );
      });

      var rep = list.find(function (r) { return r.id === repState.selectedId; }) || list[0];
      var genTimeStr = rep.generatedAt ? hzTimestamp(rep.generatedAt) : "미측정";
      var winKoLabel = windowLabelKo(repState.win);
      var scopeKoLabel = hzShortSub(repState.scope);
      var catBadge = document.getElementById("evRepCatBadge");
      if (catBadge) catBadge.textContent = rep.category || "종합 운영 요약";
      document.getElementById("evRepTitle").textContent = hzClean(rep.title);
      document.getElementById("evRepSub").textContent = winKoLabel + " · " + scopeKoLabel + " · 기준 " + genTimeStr;
      var printMeta = document.getElementById("evRepPrintBannerMeta");
      if (printMeta) {
        printMeta.textContent = (isEvidenceLiveMode() ? "실제 운영 데이터 기준" : "시연용 예시 데이터") + " · " + winKoLabel + " · 기준 " + genTimeStr;
      }
      setBadge(document.getElementById("evRepAvailBadge"), rep.tone, rep.availLabel);
      setBadge(document.getElementById("evRepAvailBadgeFallback"), rep.tone, rep.availLabel);

      /* 1) Executive Highlights */
      var hl = Array.isArray(rep.executiveHighlights) ? rep.executiveHighlights : [];
      var execCard = document.getElementById("evRepExecBriefCard");
      var fbBadge = document.getElementById("evRepAvailBadgeFallback");
      if (execCard) execCard.hidden = hl.length === 0;
      if (fbBadge) fbBadge.hidden = hl.length > 0;
      if (hl.length > 0) {
        var scopeNoteEl = document.getElementById("evRepScopeNote");
        if (scopeNoteEl) scopeNoteEl.textContent = rep.scopeQualifier || "";
        var execList = document.getElementById("evRepExecList");
        if (execList) {
          execList.replaceChildren.apply(
            execList,
            hl.map(function (txt, idx) {
              return mk("li", null, [
                mk("span", { className: "ev-exec-num", text: String(idx + 1) }),
                mk("span", null, buildHighlightedHighlightNodes(txt))
              ]);
            })
          );
        }
      }

      /* 2) 4-Pillar Executive Scorecards (with honest proportional bar or .cs-track-unmeasured) */
      var scs = Array.isArray(rep.scorecards) ? rep.scorecards : [];
      var scCard = document.getElementById("evRepScorecardsCard");
      if (scCard) scCard.hidden = scs.length === 0;
      if (scs.length > 0) {
        var scHost = document.getElementById("evRepScorecards");
        if (scHost) {
          scHost.replaceChildren.apply(
            scHost,
            scs.map(function (sc) {
              var hlTxt = String(sc.headline || "-");
              var dtTxt = String(sc.detail || "");
              var isUnmeasuredSc = /미측정|미수집/.test(hlTxt);
              var explicitRatio = typeof sc.ratio === "number" && Number.isFinite(sc.ratio) ? sc.ratio : null;
              var hlPctMatch = hlTxt.match(/(\d+(?:\.\d+)?)\s*%/);
              var hlFracMatch = hlTxt.match(/(\d+)\s*\/\s*(\d+)/);
              var dtTotalMatch = explicitRatio === null ? dtTxt.match(/총\s*([\d,]+)\s*건\s*중[^0-9]*([\d,]+)\s*건/) : null;
              var measuredRatio = explicitRatio;
              if (measuredRatio === null && hlPctMatch) {
                measuredRatio = Math.max(0, Math.min(1, Number(hlPctMatch[1]) / 100));
              } else if (measuredRatio === null && hlFracMatch && Number(hlFracMatch[2]) > 0) {
                measuredRatio = Math.max(0, Math.min(1, Number(hlFracMatch[1]) / Number(hlFracMatch[2])));
              } else if (measuredRatio === null && dtTotalMatch) {
                var denom = Number(String(dtTotalMatch[1]).replace(/,/g, ""));
                var numer = Number(String(dtTotalMatch[2]).replace(/,/g, ""));
                if (denom > 0) measuredRatio = Math.max(0, Math.min(1, numer / denom));
              }
              var meterEl = null;
              if (isUnmeasuredSc) {
                meterEl = mk("div", {
                  className: "ev-scorecard-track cs-track-unmeasured",
                  "data-ut-title": sc.area || "영역 지표",
                  "data-ut-val": "미측정",
                  "data-ut-body": "수집되지 않은 항목은 0%로 대체하지 않고 미측정 트랙으로 표기합니다.",
                  "data-ut-tone": "neutral"
                });
              } else if (measuredRatio !== null) {
                var fillPct = Math.max(3, Math.min(100, Math.round(measuredRatio * 100)));
                meterEl = mk("div", {
                  className: "ev-scorecard-track",
                  "data-ut-title": sc.area || "영역 지표",
                  "data-ut-val": sc.ratioLabel || (fillPct + "%"),
                  "data-ut-body": dtTxt || hlTxt,
                  "data-ut-tone": safeTone(sc.tone)
                }, [
                  mk("div", {
                    className: "ev-scorecard-fill",
                    style: { width: fillPct + "%", background: toneCssBarColor(sc.tone) }
                  })
                ]);
              }
              return mk("div", { className: "ev-scorecard" }, [
                mk("div", { className: "ev-scorecard-head" }, [
                  mk("span", { className: "ev-scorecard-area-wrap" }, [
                    mk("span", { className: "cs-dot", style: { background: toneCssBarColor(sc.tone) } }),
                    sc.area || ""
                  ]),
                  mk("span", { className: "ev-scorecard-scope", text: sc.scopeLabel || sc.scope_label || "" })
                ]),
                mk("div", { className: "ev-scorecard-val", text: hlTxt }),
                meterEl,
                mk("div", { className: "ev-scorecard-desc", text: dtTxt })
              ]);
            })
          );
        }
      }

      /* 3) Executive Decisions & Reviews */
      var decs = Array.isArray(rep.decisions) ? rep.decisions : [];
      var decCard = document.getElementById("evRepDecisionsCard");
      if (decCard) decCard.hidden = decs.length === 0;
      if (decs.length > 0) {
        var decHost = document.getElementById("evRepDecisions");
        if (decHost) {
          decHost.replaceChildren.apply(
            decHost,
            decs.map(function (dec) {
              var dueDisp = parseIsoDateSafe(dec.dueAt || dec.due_at) ? hzTimestamp(dec.dueAt || dec.due_at) : (dec.dueAt || dec.due_at || "지정 필요");
              return mk("tr", null, [
                mk("td", null, [makeBadgeEl(dec.tone || "human", dec.kind || "검토 권고")]),
                mk("td", null, [mk("strong", { text: dec.title || "-" })]),
                mk("td", { text: (dec.reason || "") + (dec.impact ? (" · " + dec.impact) : "") }),
                mk("td", null, [
                  mk("div", { text: dec.owner || "지정 필요" }),
                  mk("div", { className: "cell-muted", style: { fontSize: "12px" }, text: dueDisp })
                ])
              ]);
            })
          );
        }
      }

      /* 4) Rich 2x2 Visual Analytics Grid (Donut + Risk Bars + Asset Distribution + Coverage Rings) */
      var charts = rep.charts || {};
      var scopeDist = Array.isArray(charts.scope_distribution) ? charts.scope_distribution : [];
      var autoDist = Array.isArray(charts.autonomy_breakdown) ? charts.autonomy_breakdown : [];
      var riskDist = Array.isArray(charts.risk_breakdown) ? charts.risk_breakdown : [];
      var covRings = Array.isArray(charts.coverage_rings) ? charts.coverage_rings : [];
      var chartsCard = document.getElementById("evRepChartsCard");
      var hasCharts = scopeDist.length > 0 || autoDist.length > 0 || riskDist.length > 0 || covRings.length > 0;
      if (chartsCard) chartsCard.hidden = !hasCharts;
      if (hasCharts) {
        var repChartsSig = rep.id + "|" + repState.win + "|" + repState.scope + "|" + (rep.generatedAt || "") + "|" + scopeDist.length + "|" + riskDist.length + "|" + autoDist.length + "|" + covRings.length;
        var chartHost = document.getElementById("evRepCharts");
        if (chartHost && (repChartsSig !== lastReportChartsSig || chartHost.childElementCount === 0)) {
          lastReportChartsSig = repChartsSig;
          var chartFrag = document.createDocumentFragment();
          if (autoDist.length > 0) {
            chartFrag.appendChild(buildStackedBarChartCard("자동화 통제 모드 비중 (" + windowLabelKo(repState.win) + ")", "실제 운영 이력", autoDist));
          }
          if (riskDist.length > 0) {
            chartFrag.appendChild(buildHorizontalBarChartCard("보안 · 승인 · 장애 리스크 현황", "단위: 건 · 미수집 0 표시 금지", riskDist, "sec", false));
          }
          if (scopeDist.length > 0) {
            chartFrag.appendChild(buildHorizontalBarChartCard("리소스 그룹별 자산 분포 (상위 6개)", "단위: 개 · 기준 " + genTimeStr, scopeDist, "auto", true));
          }
          if (covRings.length > 0) {
            chartFrag.appendChild(buildCoverageRingsCard("점검 완료율 · 보관 · 무결성 현황", "실측 비율", covRings));
          }
          chartHost.replaceChildren(chartFrag);
        }
      }

      /* 5) Core Metrics (hidden when executive 4-pillar scorecards already summarize the KPIs) */
      var metricsCardEl = document.getElementById("evRepMetricsCard");
      if (metricsCardEl) metricsCardEl.hidden = scs.length > 0;
      var metrics = (rep.metricsByWin && (rep.metricsByWin[repState.win] || rep.metricsByWin["7d"])) || [];
      var metricsHost = document.getElementById("evRepMetrics");
      metricsHost.replaceChildren.apply(
        metricsHost,
        metrics.map(function (m) {
          return mk("div", {
            className: "ev-report-kpi" + (m.unavail ? " is-unavailable" : ""),
            "data-ut-title": m.k,
            "data-ut-val": m.v,
            "data-ut-body": m.unavail ? (m.note + " (수집되지 않은 항목은 0으로 표시하지 않습니다)") : m.note,
            "data-ut-tone": m.unavail ? "neutral" : "live"
          }, [
            mk("span", { text: m.k }),
            mk("strong", { text: m.v }),
            mk("span", { text: m.note })
          ]);
        })
      );

      /* 6) Verification Breakdown Table (sortable) */
      var tableHost = document.getElementById("evRepTable");
      var sortedRepRows = (rep.rows || []).slice();
      if (repState.sortKey) {
        var rDir = repState.sortDir === "desc" ? -1 : 1;
        var rKey = repState.sortKey;
        sortedRepRows.sort(function (a, b) {
          return String(a[rKey] || "").localeCompare(String(b[rKey] || ""), "ko") * rDir;
        });
      }
      var repRowsFrag = document.createDocumentFragment();
      sortedRepRows.forEach(function (row) {
        var asOfDisplay = parseIsoDateSafe(row.asOf) ? hzTimestamp(row.asOf) : row.asOf;
        repRowsFrag.appendChild(mk("tr", null, [
          mk("td", null, [mk("strong", { text: row.item })]),
          mk("td", { text: row.owner }),
          mk("td", { text: row.result }),
          mk("td", { className: "ev-num-tabular", text: asOfDisplay })
        ]));
      });
      tableHost.replaceChildren(repRowsFrag);

      /* 7) Honest Observation Blind Spots */
      var bsList = Array.isArray(rep.blindSpots) ? rep.blindSpots : [];
      var bsCard = document.getElementById("evRepBlindSpotsCard");
      if (bsCard) bsCard.hidden = bsList.length === 0;
      if (bsList.length > 0) {
        var bsHost = document.getElementById("evRepBlindSpots");
        if (bsHost) {
          bsHost.replaceChildren.apply(
            bsHost,
            bsList.map(function (bs) {
              var cardChildren = [
                mk("div", { className: "ev-blindspot-head" }, [
                  mk("strong", { text: bs.area || "-" }),
                  bs.priority ? mk("span", { className: "cs-badge tone-neutral", text: bs.priority }) : null
                ]),
                makeStatusInlineEl("neutral", bs.status || "미수집"),
                mk("p", { text: (window.fdaiIsEn && window.fdaiIsEn()) ? (bs.reason || bs.reason_ko || "") : (bs.reason_ko || bs.reason || "") }),
                mk("p", { style: { color: "var(--cs-text)", fontWeight: "600" }, text: "보완 권고: " + (bs.recommendation || "") })
              ];
              var expOutcome = bs.expected_outcome || bs.expectedOutcome || "";
              if (expOutcome) {
                cardChildren.push(mk("div", { className: "ev-blindspot-outcome", text: "기대 효과: " + expOutcome }));
              }
              return mk("div", { className: "ev-blindspot-card" }, cardChildren);
            })
          );
        }
      }

      /* 8) Real SHA-256 Content Hash & Sources (generation-guarded against rapid switch race) */
      var hashEl = document.getElementById("evRepHashVal");
      if (hashEl) hashEl.textContent = "SHA-256 계산 중...";
      var myHashGen = ++reportHashGen;
      computeReportContentHash(rep).then(function (digest) {
        if (myHashGen === reportHashGen) {
          if (hashEl) hashEl.textContent = digest;
          var provKindOut = rep.provKind
            ? (window.fdaiV4I18n && typeof window.fdaiV4I18n.t === "function"
              ? window.fdaiV4I18n.t(rep.provKind, evTr(rep.provKind))
              : rep.provKind)
            : null;
          renderHighlightedCodeInto(
            document.getElementById("evRepJsonBlock"),
            JSON.stringify({
              report_id: rep.id,
              window: repState.win,
              scope: repState.scope,
              generated_at: rep.generatedAt || null,
              provenance_kind: provKindOut,
              execution_authority: false,
              content_sha256: digest,
              sources_count: Array.isArray(rep.sources) ? rep.sources.length : 0
            }, null, 2),
            "json",
            { title: evTr("보고서 위변조 확인 정보 (JSON)"), maxHeight: "180px" }
          );
        }
      });
      document.getElementById("evRepProvKind").textContent = rep.provKind;
      document.getElementById("evRepSourceCount").textContent = (rep.sources || []).length + "개 출처";
      updateReportLastGeneratedBadge(rep.generatedAt || rep.asOf || "");
      var srcHost = document.getElementById("evRepSources");
      srcHost.replaceChildren.apply(
        srcHost,
        (rep.sources || []).map(function (s) {
          var asOfSrc = parseIsoDateSafe(s.asOf) ? hzTimestamp(s.asOf) : s.asOf;
          return mk("div", { className: "insp-kv" }, [
            mk("span", null, [mk("strong", { text: s.name }), " (" + asOfSrc + ")"]),
            makeStatusInlineEl(s.tone, s.state)
          ]);
        })
      );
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
      if (isEvidenceLiveMode()) hydrateEvidencePanel("reports");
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
      if (isEvidenceLiveMode()) hydrateEvidencePanel("reports");
    });
    var repLangEl = document.getElementById("evRepLang");
    if (repLangEl) {
      var initEn = window.fdaiV4I18n && typeof window.fdaiV4I18n.isEn === "function" && window.fdaiV4I18n.isEn();
      repState.lang = initEn ? "en" : "ko";
      repLangEl.value = repState.lang;
      repLangEl.addEventListener("change", function (e) {
        var nextLang = e.target.value === "en" ? "en" : "ko";
        repState.lang = nextLang;
        syncEvidenceUrlParams({ lang: nextLang });
        if (window.fdaiV4I18n && typeof window.fdaiV4I18n.setLocale === "function") {
          try { window.fdaiV4I18n.setLocale(nextLang); } catch (_e) { window.__fdaiReportDiag?.("evidence", _e); }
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
            lang: repState.lang || ((window.fdaiV4I18n && typeof window.fdaiV4I18n.isEn === "function" && window.fdaiV4I18n.isEn()) ? "en" : "ko"),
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

    function buildSampleDetailedReportData(rep) {
      return {
        measurement_status: "measured",
        source: "sample-isolated",
        window: repState.win,
        scope: repState.scope,
        generated_at: (rep && rep.generatedAt) || new Date().toISOString(),
        read_only: true,
        execution_authority: false,
        problem_resources: {
          incidents: [
            { id: "INC-2026-1142", projected_state: "in_progress", projected_severity: "high", severity_ko: "높음", title: "checkout-api 503 급증 및 pg-orders-kr 커넥션 풀 포화", canonical_opened_at: "2026-11-25T19:31:25Z", correlation_id: "corr-8a91f" },
            { id: "INC-2026-1139", projected_state: "mitigated", projected_severity: "medium", severity_ko: "보통", title: "kv-prod-kr 만료 방화벽 예외 잔존 경보", canonical_opened_at: "2026-11-25T19:20:00Z", correlation_id: "corr-8a90c" }
          ],
          code_security: [
            { repo: "orders-service", severity: "high", severity_ko: "높음", rule_id: "CWE-404", title: "비동기 예외 경로 DB 커넥션 해제 누락", file_path: "src/db/pool.rs" }
          ],
          hil_pending: [
            { rule_id: "compute.aks.nodepool.scale", rule_label_ko: "AKS 노드풀 탄력 확장 정책", action_type: "scale.nodepool", action_label_ko: "노드풀 증설 (3→5)", severity: "high", severity_ko: "높음", target_resource_ref: "prod-aks-02", expires_at: "2026-11-26T20:00:00Z" }
          ],
          analyzer_findings: [
            { key: "sample:finding:1", rule_id: "network.nsg.ssh-open", rule_label_ko: "NSG 인바운드 SSH 제한 기준", severity: "high", severity_ko: "높음", resource_ref: "nsg-prod-edge", summary: "TCP 22 임시 허용 규칙 감지 (감시 전용)" }
          ]
        },
        monitored_assets: {
          scoped_total: 148,
          ontology_total: 148,
          snapshot_meta: { status: "active", resource_count: 148, link_count: 312, started_at: "2026-11-25T19:00:00Z", completed_at: "2026-11-25T19:00:18Z" },
          by_type: [
            { type: "compute.aks", type_label_ko: "AKS 클러스터", count: 34, share_pct: 23.0 },
            { type: "database.postgresql", type_label_ko: "PostgreSQL 서버", count: 28, share_pct: 18.9 },
            { type: "network.security-group", type_label_ko: "네트워크 보안 그룹 (NSG)", count: 24, share_pct: 16.2 }
          ],
          by_resource_group: [
            { resource_group: "rg-prod-core-kr", count: 64 },
            { resource_group: "rg-prod-data-kr", count: 48 },
            { resource_group: "rg-shared-edge-kr", count: 36 }
          ],
          sample_resources: [
            { id: "prod-aks-02", type: "compute.aks", type_label_ko: "AKS 클러스터", resource_group: "rg-prod-core-kr", location: "koreacentral", provisioning_state: "Succeeded", updated_at: "2026-11-25T19:30:00Z" },
            { id: "pg-orders-kr", type: "database.postgresql", type_label_ko: "PostgreSQL 서버", resource_group: "rg-prod-data-kr", location: "koreacentral", provisioning_state: "Succeeded", updated_at: "2026-11-25T19:30:00Z" },
            { id: "kv-prod-kr", type: "security.key-vault", type_label_ko: "Key Vault", resource_group: "rg-shared-edge-kr", location: "koreacentral", provisioning_state: "Succeeded", updated_at: "2026-11-25T19:22:00Z" }
          ]
        },
        observability: {
          coverage_total: 42,
          coverage_complete: 42,
          coverage_by_state: [
            { state_type: "compute.availability", total: 24, complete: 24, complete_pct: 100.0 },
            { state_type: "security.baseline", total: 18, complete: 18, complete_pct: 100.0 }
          ],
          agent_activity: [
            { agent: "Forseti", role_ko: "정책 심의 엔진 (Forseti)", count: 320, primary_mode: "감시 전용" },
            { agent: "Heimdall", role_ko: "관측 수집기 (Heimdall)", count: 180, primary_mode: "감시 전용" },
            { agent: "Var", role_ko: "승인 워크플로 (Var)", count: 14, primary_mode: "승인 후 조치" },
            { agent: "Saga", role_ko: "운영 이력 (Saga)", count: 514, primary_mode: "감시 전용" }
          ]
        },
        governance_assurance: {
          retention_policies: [
            { policy_id: "ret-audit-worm-365", fact_family: "audit_log", purpose: "변경 불가 운영 이력 보존", archive_class: "immutable_worm", deletion_method: "retain" }
          ],
          fdai_principles: [
            { id: "P1-P2", principle: "의도·온톨로지 기반 관측", status: "준수 (Sample)", tone: "live", evidence: "연결 자산 148개 · 온톨로지 관계 312건 · 커버리지 42/42건 (100%)" },
            { id: "P4", principle: "결정론 우선 (T0/T1) · 비혼합", status: "준수 (Sample)", tone: "live", evidence: "규칙 기반 자동 처리율 99.1% · 활성 에이전트 4개 계층 기록" },
            { id: "P7", principle: "안전 자율성 · 7대 안전장치 · 승인/실행 분리", status: "승인 경계 활성", tone: "human", evidence: "승인 대기 1건 (승인 #8841 · 승인 전 변경 미실행) · 승인자/실행자 100% 분리" },
            { id: "P6-P8", principle: "독립 효과 검증 · 변경 불가 감사 체인", status: "검증 완료", tone: "live", evidence: "독립 효과 검증 42/42 통과 · 운영 이력 누락 0건" },
            { id: "P9", principle: "미측정 분리 표기 · 읽기 전용 경계", status: "강제 적용", tone: "live", evidence: "외부 과금 원천 미수집 분리 표기 · 읽기 전용" }
          ]
        }
      };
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
      if (!rep) { showToast("다운로드할 보고서가 없습니다."); return; }
      repPdfBusy = true;
      setReportPdfButtonsDisabled(true);
      if (!btn.dataset.origLabel) btn.dataset.origLabel = btn.textContent;
      var defaultLabel = evTr(variant === "detailed" ? "상세 PDF 다운로드" : "요약 PDF 다운로드");
      btn.textContent = evTr(variant === "detailed" ? "상세 PDF 생성 중..." : "PDF 생성 중...");
      setReportPdfStatus("busy", variant === "detailed"
        ? "상세 운영 보고서 PDF를 생성하고 있습니다. 완료될 때까지 잠시 기다려 주세요..."
        : "요약 운영 보고서 PDF를 생성하고 있습니다. 완료될 때까지 잠시 기다려 주세요...");

      var pdfLang = (repState.lang === "en" || repState.lang === "ko")
        ? repState.lang
        : ((window.fdaiV4I18n && typeof window.fdaiV4I18n.isEn === "function" && window.fdaiV4I18n.isEn()) ? "en" : "ko");
      var pdfMode = isEvidenceLiveMode() ? "live" : "sample";
      var filename = buildReportPdfFilename(rep, variant, repState.win);
      var variantLabel = variant === "detailed" ? "상세 운영 보고서" : "요약 운영 보고서";
      var vectorUrl = "/api/v4/evidence/reports/export.pdf?variant=" + encodeURIComponent(variant) +
        "&lang=" + encodeURIComponent(pdfLang) +
        "&window=" + encodeURIComponent(repState.win) +
        "&scope=" + encodeURIComponent(repState.scope) +
        "&mode=" + encodeURIComponent(pdfMode) +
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
              downloadBlob(filename, blob, variantLabel + " 벡터 PDF 파일(" + filename + ")을 다운로드했습니다.");
              var genIso = new Date().toISOString();
              updateReportLastGeneratedBadge(genIso);
              safePushActivity({ panel: "reports", action: "report.export_pdf", title: variantLabel + " (" + filename + ")" });
              safeNotifyGlobal({
                level: "success",
                title: evTr("운영 보고서 PDF 생성 완료"),
                body: evTr(variantLabel + " PDF 다운로드가 완료되었습니다 (" + filename + ").")
              });
              flashButtonFeedback(btn, "저장됨 ✓", 1800);
              setReportPdfStatus("done", variantLabel + " PDF 다운로드가 완료되었습니다 (" + filename + ").");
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
          ? (isEvidenceLiveMode()
            ? liveFetchJson(
                "/api/v4/evidence/reports/detailed?window=" + encodeURIComponent(repState.win) +
                "&scope=" + encodeURIComponent(repState.scope) +
                "&report_id=" + encodeURIComponent(rep.id || ""),
                "reports-detailed"
              ).then(function (res) {
                return (res && res.ok && res.data && res.data.measurement_state === "measured" && res.data.data)
                  ? res.data.data
                  : null;
              })
            : Promise.resolve(buildSampleDetailedReportData(rep)))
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
            downloadBlob(filename, pdfBlob, variantLabel + " PDF 파일(" + filename + ")을 다운로드했습니다.");
            updateReportLastGeneratedBadge(new Date().toISOString());
            safePushActivity({ panel: "reports", action: "report.export_pdf", title: variantLabel + " (" + filename + ")" });
            safeNotifyGlobal({
              level: "success",
              title: evTr("운영 보고서 PDF 생성 완료"),
              body: evTr(variantLabel + " PDF 다운로드가 완료되었습니다 (" + filename + ").")
            });
            flashButtonFeedback(btn, "저장됨 ✓", 1800);
            setReportPdfStatus("done", variantLabel + " PDF 다운로드가 완료되었습니다 (" + filename + ").");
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
          : ((window.fdaiV4I18n && typeof window.fdaiV4I18n.isEn === "function" && window.fdaiV4I18n.isEn()) ? "en" : "ko");
        var xlsxMode = isEvidenceLiveMode() ? "live" : "sample";
        var safeWin = String(repState.win || "7d").replace(/[^a-zA-Z0-9_-]/g, "");
        var isSecRep = rep && rep.id === "security-posture-live";
        var filename = (isSecRep ? "fdai-security-entra-report-" : "fdai-evidence-report-") + safeWin + "-" + xlsxLang + ".xlsx";
        var xlsxUrl = "/api/v4/evidence/reports/export.xlsx?lang=" + encodeURIComponent(xlsxLang) +
          "&window=" + encodeURIComponent(repState.win || "7d") +
          "&scope=" + encodeURIComponent(repState.scope || "all") +
          "&mode=" + encodeURIComponent(xlsxMode) +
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
          downloadBlob(filename, blob, evTr("운영 보고서 Excel 파일(" + filename + ")을 다운로드했습니다."));
          updateReportLastGeneratedBadge(new Date().toISOString());
          safePushActivity({ panel: "reports", action: "report.export_xlsx", title: "Excel (.xlsx) (" + filename + ")" });
          safeNotifyGlobal({
            level: "success",
            title: evTr("운영 보고서 Excel 생성 완료"),
            body: evTr("Excel (.xlsx) 다운로드가 완료되었습니다 (" + filename + ").")
          });
          flashButtonFeedback(btn, evTr("저장됨 ✓"), 1800);
          setReportPdfStatus("done", evTr("Excel (.xlsx) 다운로드가 완료되었습니다 (" + filename + ")."));
        }).catch(function (_e) {
          window.__fdaiReportDiag?.("evidence", _e);
          btn.textContent = btn.dataset.origLabel || "Excel (.xlsx)";
          safeNotifyGlobal({
            level: "error",
            title: evTr("운영 보고서 Excel 생성 실패"),
            body: evTr("Excel 파일 생성에 실패했습니다. 라이브 데이터 연결 상태를 확인하거나 샘플 모드에서 다시 시도해 주세요.")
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
            showToast("교대 핸드오버 패키지(.md)를 다운로드했습니다.");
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
          "- 무결성 요약: " + ((rep && rep.integritySummary) || liveBridgeState.integrity || "미측정"),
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
        downloadText(fname, lines.join("\n") + "\n", "text/markdown;charset=utf-8", "교대 핸드오버 패키지(.md)를 다운로드했습니다.");
        safePushActivity({ panel: "reports", action: "report.shift_handover", title: fname });
        flashButtonFeedback(btn, "저장됨 ✓", 1800);
      });
    }

    /* Isolated Sample options/metadata (used ONLY in Sample mode) */
    var SAMPLE_TOP_SUB_OPTIONS = [
      { value: "all", label: "구독: 전체 Azure 구독 (3 · Sample)" },
      { value: "prod-core-kr", label: "구독: prod-core-kr" },
      { value: "prod-data-platform", label: "구독: prod-data-platform" },
      { value: "sec-shared-hub", label: "구독: sec-shared-hub" }
    ];
    var SAMPLE_REP_SCOPE_OPTIONS = [
      { value: "all", label: "구독: 전체 (3 · Sample)" },
      { value: "prod-core-kr", label: "구독: prod-core-kr" },
      { value: "prod-data-platform", label: "구독: prod-data-platform" },
      { value: "sec-shared-hub", label: "구독: sec-shared-hub" }
    ];
    var SAMPLE_REP_WIN_OPTIONS = [
      { value: "7d", label: "기간: 최근 7일 (2026-W48)" },
      { value: "30d", label: "기간: 최근 30일 (2026-11)" },
      { value: "90d", label: "기간: 최근 90일 (Q4)" }
    ];
    var LIVE_REP_WIN_OPTIONS = [
      { value: "7d", label: "기간: 최근 7일 (실측)" },
      { value: "30d", label: "기간: 최근 30일 (실측)" },
      { value: "90d", label: "기간: 최근 90일 (실측)" }
    ];
    var SAMPLE_AUDIT_AGENT_OPTIONS = [
      { value: "all", label: "주체: 전체" },
      { value: "김운영", label: "김운영 (승인자)" },
      { value: "Var", label: "Var (위험 평가)" },
      { value: "Thor", label: "Thor (안전 실행)" },
      { value: "Forseti", label: "Forseti (정책 · 규칙)" },
      { value: "Heimdall", label: "Heimdall (실시간 관측)" },
      { value: "Vidar", label: "Vidar (독립 효과 검증)" },
      { value: "Odin", label: "Odin (오케스트레이션)" }
    ];
    var SAMPLE_TRACE_OPTIONS = [
      { value: "corr-8a91f", label: "corr-8a91f · prod-aks-02 CPU 포화 대응 (결정·실행)" },
      { value: "corr-8a90c", label: "corr-8a90c · kv-prod-kr 방화벽 예외 만료 (보안 승인)" },
      { value: "corr-8a88b", label: "corr-8a88b · kr-central-redis 메모리 자동 회수 (완료)" },
      { value: "corr-8a81d", label: "corr-8a81d · pg-orders-kr 상태 정기 관측 (관측·조회)" }
    ];
    var SAMPLE_RCA_OPTIONS = [
      { value: "rca-441", label: "RCA-2026-441 · pg-orders-kr 풀 포화 (근거 확정 · 0.91)" },
      { value: "rca-439", label: "RCA-2026-439 · prod-aks-02 지연 급증 (근거 부족 보류)" }
    ];

    var liveHydrationFlags = { audit: false, trace: false, rca: false, browser: false, conv: false, reports: false };
    var auditLiveMeta = { nextBeforeSeq: null, hasMore: false, totalCount: 0, loading: false, serverQuery: "" };
    var corrTimelineCache = {};
    var pinnedDeepLinkAuditRecord = null;
    var lastPulseTick = -1;
    var lastPulseAuditSeq = 0;
    var lastPulseMeta = { seq: null, latency: null, total: null };
    var lastAppliedMode = null;

    function renderLiveBridgeBadge() {
      var badge = document.getElementById("evLiveBridgeBadge");
      if (!badge || !isEvidenceLiveMode()) return;
      var integrity = liveBridgeState.integrity || "not-measured";
      if (liveBridgeState.integrityAlert) {
        setBadge(badge, "sec", "감사 무결성 경고");
        badge.setAttribute("data-ut-val", "무결성 점검 필요");
        badge.setAttribute("data-ut-body", "위변조 방지 연결 결손 또는 변조 경고가 탐지되었습니다. 즉시 운영 이력을 확인하세요.");
        return;
      }
      var intKo = integrity === "verified" ? "무결성 검증됨" : (integrity === "not-measured" ? "무결성 미측정" : (integrity || ""));
      var intPart = intKo ? (" · " + intKo) : "";
      if (lastPulseMeta.seq !== null) {
        setBadge(badge, "live", "실시간 동기화 중" + intPart);
        badge.setAttribute("data-ut-val", "실시간 동기화 중");
        syncStreamingIndicators(true);
      } else if (liveBridgeState.measurement_state === "measured") {
        setBadge(badge, "live", "실측 연결됨" + intPart);
        badge.setAttribute("data-ut-val", "실측 연결됨");
        syncStreamingIndicators(true);
      } else {
        setBadge(badge, "neutral", "실측 대기 · 미측정");
        badge.setAttribute("data-ut-val", "미측정");
        syncStreamingIndicators(false);
      }
    }

    function isEvidenceLiveMode() {
      var liveApi = window.fdaiV4Live;
      return !liveApi || typeof liveApi.isLiveMode !== "function" || liveApi.isLiveMode();
    }

    function applyAuditKpiCard(id, valText, subText, utTitle, utVal, utBody) {
      var btn = document.getElementById(id);
      if (!btn) return;
      var v = btn.querySelector(".aud-kpi-val");
      var s = btn.querySelector(".aud-kpi-sub");
      if (v && valText !== undefined) v.textContent = valText;
      if (s && subText !== undefined) s.textContent = subText;
      if (utTitle !== undefined) btn.setAttribute("data-ut-title", utTitle);
      if (utVal !== undefined) btn.setAttribute("data-ut-val", utVal);
      if (utBody !== undefined) btn.setAttribute("data-ut-body", utBody);
    }

    function setBrowserWithheldStrip(titleText, detailNodes) {
      var titleEl = document.getElementById("evBeWithheldTitle");
      var detailEl = document.getElementById("evBeWithheldDetail");
      if (titleEl) titleEl.textContent = titleText;
      if (detailEl) {
        if (Array.isArray(detailNodes)) {
          detailEl.replaceChildren.apply(detailEl, detailNodes);
        } else {
          detailEl.textContent = String(detailNodes || "");
        }
      }
    }

    function clearMockScopesForLive() {
      var repScopeEl = document.getElementById("evRepScope");
      if (repScopeEl) {
        setSelectOptions(repScopeEl, [{ value: "all", label: "범위: 전체 연결 범위 (실측 로딩 중)" }], "all");
        repState.scope = "all";
      }
      var topSubEl = document.querySelector("[data-sub-filter]");
      if (topSubEl) {
        setSelectOptions(topSubEl, [{ value: "all", label: "구독: 전체 연결 범위 (실측 로딩 중)" }], "all");
      }
      var repWinEl = document.getElementById("evRepWindow");
      if (repWinEl) {
        var curWin = repWinEl.value || repState.win || "7d";
        setSelectOptions(repWinEl, LIVE_REP_WIN_OPTIONS, curWin);
      }
    }

    function applyLiveScopesToSelects(scopes, totalResources) {
      if (!isEvidenceLiveMode()) return;
      var list = Array.isArray(scopes) ? scopes : [];
      var totalLabel = typeof totalResources === "number" && totalResources > 0
        ? ("전체 연결 범위 (" + fmtNum(totalResources) + "개 리소스)")
        : "전체 연결 범위 (실측)";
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
        setSelectOptions(topSubEl, opts, validIds[prevTop] ? prevTop : "all");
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
      var liveApi = window.fdaiV4Live;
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
      else if (panelId === "browser-evidence") renderBrowserEvidence();
      else if (panelId === "conversation-search") renderConversations();
      else if (panelId === "reports") renderReports();
    }

    function resetAllEvidenceFiltersForModeSwitch() {
      auditState.q = "";
      auditState.cat = "all";
      auditState.win = "all";
      auditState.agent = "all";
      auditState.mode = "all";
      auditState.sev = "all";
      auditState.status = "";
      auditState.corr = "";
      auditState.collapseRepeats = true;
      rcaState.selectedHypIdx = null;
      beState.q = "";
      beState.retention = "all";
      beState.finding = "all";
      beState.actor = "";
      convState.q = "";
      convState.mode = "terms";
      convState.role = "all";
      convState.actor = "";
      convState.status = "";
      convState.severity = "";
      convState.showCtx = false;
      repState.q = "";
      repState.scope = "all";
      repState.status = "";
      repState.severity = "";
      repState.actor = "";
      traceState.id = "";
      traceState.spanIdx = 0;
      rcaState.nodeId = "";
      rcaState.showExcluded = true;
      rcaState.q = "";
      rcaState.filter = "all";
      var rcaSearchResetEl = document.getElementById("evRcaCaseSearch");
      if (rcaSearchResetEl) rcaSearchResetEl.value = "";
      liveBridgeState.integrity = "not-measured";
      liveBridgeState.integrityAlert = false;
      lastAppliedDeepLinkKey = "";
      deepLinkFallbackTried = {};
      clearUrlSelectedItem();
      ["audit", "trace", "rca", "browser-evidence", "conversation-search", "reports"].forEach(function (pid) {
        setPanelDeepLinkNotice(pid, null);
      });
      reportHashCache = {};
      var setVal = function (id, val) { var el = document.getElementById(id); if (el) el.value = val; };
      setVal("evAuditSearch", "");
      setVal("evAuditWindow", "all");
      setVal("evAuditMode", "all");
      setVal("evAuditAgent", "all");
      setVal("evAuditSeverity", "all");
      setVal("evBeSearch", "");
      setVal("evBeRetention", "all");
      setVal("evBeFinding", "all");
      setVal("evConvSearch", "");
      setVal("evConvMode", "terms");
      setVal("evConvRole", "all");
      setVal("evRepSearch", "");
      setVal("evRepScope", "all");
      setVal("evTraceLookupInput", "");
      var topSubEl = document.querySelector("[data-sub-filter]");
      if (topSubEl) topSubEl.value = "all";
      setTraceLookupError("");
      lastAuditVerifiedAt = "";
    }

    function clearAllPanelsForLive(isModeSwitch) {
      abortAllPanelChannels();
      if (isModeSwitch) resetAllEvidenceFiltersForModeSwitch();
      AUDIT_RECORDS = [];
      TRACES = {};
      RCA_CASES = {};
      ARTIFACTS = [];
      CONVERSATIONS = [];
      REPORTS = [];
      lastTraceRenderSig = "";
      lastRcaSvgSig = "";
      lastReportChartsSig = "";
      stalePanels = {};
      lastSyncedSeqByPanel = {};
      corrTimelineCacheBySeq = {};
      liveHydrationFlags = { audit: false, trace: false, rca: false, browser: false, conv: false, reports: false };
      livePanelStatus = {
        audit: "loading",
        trace: "loading",
        rca: "loading",
        "browser-evidence": "loading",
        "conversation-search": "loading",
        reports: "loading"
      };
      livePanelReason = {};
      auditLiveMeta = { nextBeforeSeq: null, hasMore: false, totalCount: 0, loading: false, serverQuery: "", serverAgent: "" };
      knownLiveAuditAgents = {};
      auditState.corr = "";
      corrTimelineCache = {};
      pinnedDeepLinkAuditRecord = null;
      var trResetBtn = document.getElementById("evTraceLookupReset");
      if (trResetBtn) trResetBtn.hidden = true;
      closeAllActionMenus();

      auditState.selectedSeq = null;
      setAuditDrawerOpen(false);
      applyAuditKpiCard("evAuditKpiAll", "-", "실시간 운영 이력 불러오는 중...", "전체 감사 기록 (PostgreSQL 실측)", "조회 중", "PostgreSQL 운영 이력에서 실측 기록을 조회합니다.");
      applyAuditKpiCard("evAuditKpiApproval", "-", "승인 · 정책 차단 실측 조회 중...", "담당자 승인 · 정책 차단", "조회 중", "승인자·실행자 분리 기록 및 정책 차단 실측 건수를 표시합니다.");
      applyAuditKpiCard("evAuditKpiAction", "-", "실행 · 롤백 실측 조회 중...", "실행 완료 · 롤백 복구", "조회 중", "실측 원장에 기록된 실행 및 롤백 건수를 표시합니다.");
      applyAuditKpiCard("evAuditKpiIntegrity", "확인 중", "변경 불가 운영 이력 무결성 확인 중", "원장 무결성 자동 검증", "확인 중", "변경 불가 운영 이력의 위변조 방지 연결을 검증합니다.");
      renderAuditRatioBar(null, false);
      setSelectOptions(document.getElementById("evAuditAgent"), [{ value: "all", label: "주체: 전체" }], "all");
      auditState.agent = "all";
      var moreBar = document.getElementById("evAuditMoreBar");
      if (moreBar) moreBar.hidden = true;

      traceState.id = "";
      traceState.spanIdx = 0;
      setSelectOptions(document.getElementById("evTraceSelector"), [{ value: "", label: "추적 사건 불러오는 중..." }], "");
      var traceCnt = document.getElementById("evTraceStatCount");
      if (traceCnt) traceCnt.textContent = "-";
      setPillDrawerAttrs("evTraceStatCount", "PostgreSQL 실측 조회", "상태|실측 조회 중");
      setPillDrawerAttrs("evTraceStatDuration", "PostgreSQL 실측 조회", "상태|실측 조회 중");
      setPillDrawerAttrs("evTraceStatComplete", "PostgreSQL 실측 조회", "상태|실측 조회 중");

      rcaState.caseId = "";
      rcaState.selectedId = "root";
      setSelectOptions(document.getElementById("evRcaCaseSelect"), [{ value: "", label: "원인 분석 사건 불러오는 중..." }], "");
      var rcaDone = document.getElementById("evRcaStatDone");
      var rcaRate = document.getElementById("evRcaStatRate");
      var rcaTime = document.getElementById("evRcaStatTime");
      if (rcaDone) rcaDone.textContent = "-";
      if (rcaRate) rcaRate.textContent = "-";
      if (rcaTime) rcaTime.textContent = "-";
      setPillDrawerAttrs("evRcaStatDone", "PostgreSQL 실측 조회", "상태|실측 조회 중");
      setPillDrawerAttrs("evRcaStatRate", "PostgreSQL 실측 조회", "상태|실측 조회 중");
      setPillDrawerAttrs("evRcaStatTime", "PostgreSQL 실측 조회", "상태|실측 조회 중");

      beState.selectedId = "";
      ["evBeStatTotal", "evBeStatInj", "evBeStatMask", "evBeStatHold"].forEach(function (id) {
        var el = document.getElementById(id);
        if (el) el.textContent = "-";
        setPillDrawerAttrs(id, "PostgreSQL 실측 조회", "상태|실측 조회 중");
      });
      setBrowserWithheldStrip("보류된 스냅샷 (미측정)", "실측 조회 중...");

      convState.selectedId = "";
      if (convState.q === "커넥션") convState.q = "";
      var convInp = document.getElementById("evConvSearch");
      if (convInp && convInp.value === "커넥션") convInp.value = "";

      repState.selectedId = "";
      clearMockScopesForLive();

