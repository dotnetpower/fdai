      function drawTableHeader() {
        ensureSpace(46);
        drawHLine(ctx, M, y, W - M, BRAND.ruleDark, 1.2);
        ctx.fillStyle = BRAND.mist;
        ctx.fillRect(M, y + 2, CW, 34);
        ctx.fillStyle = BRAND.ink;
        ctx.font = "700 12px " + FONT_SANS;
        var hx = M;
        headers.forEach(function (h, hi) {
          drawTrackedText(ctx, h, hx + 8, y + 14, 0.5);
          hx += colWidths[hi];
        });
        y += 36;
        drawHLine(ctx, M, y, W - M, BRAND.ruleMid, 0.8);
      }

      if (rows.length === 0) {
        ctx.fillStyle = BRAND.muted;
        ctx.font = "500 14px " + FONT_SANS;
        ctx.fillText("표시할 검증 항목이 없습니다.", M, y);
        y += 34;
      } else {
        drawTableHeader();
        rows.forEach(function (row, rIdx) {
          var ownerDisp = humanizePdfAgentOwner(row.owner || "-");
          var resDisp = fmtInlineNumbersKo(row.result || "-");
          var stInfo = classifyVerifyRowStatus(resDisp);
          var col4Txt = allRowsSameTime ? stInfo.label : formattedRowTimes[rIdx];
          var vals = [row.item || "-", ownerDisp, resDisp, col4Txt];
          ctx.font = "400 13px " + FONT_SANS;
          var wrappedCols = vals.map(function (v, ci) {
            return wrapCanvasLines(ctx, v, colWidths[ci] - 18);
          });
          var maxLines = Math.max.apply(null, wrappedCols.map(function (a) { return a.length; }));
          var rowH = Math.max(44, maxLines * 20 + 22);
          if (y + rowH > H - 96) {
            drawHLine(ctx, M, y, W - M, BRAND.ruleDark, 1.2);
            createDetailPage();
            drawTableHeader();
          }
          var rx = M;
          wrappedCols.forEach(function (lines, ci) {
            if (ci === 3 && allRowsSameTime) {
              drawStatusMarker(rx + 8, y + 12, stInfo.label, stInfo.tone);
            } else {
              var isAsciiTs = ci === 3 && /^[0-9.:\s-]+$/.test(col4Txt);
              ctx.fillStyle = ci === 0 ? BRAND.ink : (ci === 1 ? BRAND.muted : (ci === 3 ? BRAND.soft : BRAND.body));
              ctx.font = (ci === 0 ? "600 " : "400 ") + (isAsciiTs ? ("12px " + FONT_MONO) : ("13px " + FONT_SANS));
              lines.forEach(function (ln, li) {
                ctx.fillText(ln, rx + 8, y + 11 + li * 20);
              });
            }
            rx += colWidths[ci];
          });
          y += rowH;
          drawHLine(ctx, M, y, W - M, rIdx === rows.length - 1 ? BRAND.ruleDark : BRAND.ruleLight, rIdx === rows.length - 1 ? 1.2 : 0.7);
        });
      }
      y += 28;

      /* ===== SECTION 06: OBSERVATION BLIND SPOTS & PRIORITIZED ACTION ROADMAP ===== */
      if (blindSpots.length > 0) {
        drawSectionHeading("아직 수집되지 않은 항목 및 보완 안내", "수집되지 않은 값은 0으로 표시하지 않음 · 단기/중기 보완 계획", 120);
        var leftColW = Math.floor(CW * 0.30);
        var rightColX = M + leftColW + 26;
        var rightColW = CW - leftColW - 26;
        blindSpots.forEach(function (bs, bi) {
          var prioLbl = bs.priority || (bi === 1 ? "단기 · 즉시 보완" : "중기 · 차기 스프린트");
          var expOutcome = bs.expected_outcome || bs.expectedOutcome || "";
          var statusDisp = fmtInlineNumbersKo(bs.status || "미측정");
          ctx.font = "400 13px " + FONT_SANS;
          var areaLines = wrapCanvasLines(ctx, bs.area || "-", leftColW - 10);
          var rLines = wrapCanvasLines(ctx, "현황  " + fmtInlineNumbersKo(bs.reason || ""), rightColW);
          ctx.font = "600 13px " + FONT_SANS;
          var aLines = wrapCanvasLines(ctx, "권고  " + fmtInlineNumbersKo(bs.recommendation || ""), rightColW);
          var oLines = expOutcome ? wrapCanvasLines(ctx, "기대 효과  " + expOutcome, rightColW) : [];
          var leftH = areaLines.length * 20 + 44;
          var rightH = (rLines.length + aLines.length + oLines.length) * 19 + 14;
          var bH = Math.max(leftH, rightH) + 18;
          ensureSpace(bH + 8);

          ctx.fillStyle = BRAND.steelBlue;
          ctx.font = "700 12px " + FONT_SANS;
          ctx.fillText(prioLbl, M, y);
          ctx.fillStyle = BRAND.ink;
          ctx.font = "700 14px " + FONT_SANS;
          areaLines.forEach(function (al, ali) { ctx.fillText(al, M, y + 18 + ali * 20); });
          drawStatusMarker(M, y + 20 + areaLines.length * 20, statusDisp, "neutral");

          var ry2 = y;
          ctx.fillStyle = BRAND.muted;
          ctx.font = "400 13px " + FONT_SANS;
          rLines.forEach(function (ln) { ctx.fillText(ln, rightColX, ry2); ry2 += 19; });
          ry2 += 4;
          ctx.fillStyle = BRAND.ink;
          ctx.font = "600 13px " + FONT_SANS;
          aLines.forEach(function (ln) { ctx.fillText(ln, rightColX, ry2); ry2 += 19; });
          if (oLines.length > 0) {
            ry2 += 3;
            ctx.fillStyle = TONE_COLOR.live.fg;
            ctx.font = "500 12.5px " + FONT_SANS;
            oLines.forEach(function (ln) { ctx.fillText(ln, rightColX, ry2); ry2 += 18; });
          }

          y += bH - 2;
          drawHLine(ctx, M, y, W - M, bi === blindSpots.length - 1 ? BRAND.ruleMid : BRAND.ruleLight, 0.8);
          y += 14;
        });
        y += 14;
      }

      /* ===== DETAILED VARIANT SECTIONS (4 FDAI-GROUNDED APPENDIX SECTIONS) ===== */
      if (pdfVariant === "detailed") {
        function drawSubTitle(label, countText) {
          ensureSpace(64);
          ctx.fillStyle = BRAND.ink;
          ctx.font = "700 14.5px " + FONT_SANS;
          ctx.fillText(label, M, y);
          if (countText) {
            ctx.fillStyle = BRAND.soft;
            ctx.font = "500 12px " + FONT_SANS;
            ctx.fillText(countText, W - M - ctx.measureText(countText).width, y + 2);
          }
          y += 24;
        }

        function drawDetailedTable(tHeaders, tColWidths, tRows, emptyMsg, barColIdx) {
          function drawHdr() {
            ensureSpace(44);
            drawHLine(ctx, M, y, W - M, BRAND.ruleDark, 1.2);
            ctx.fillStyle = BRAND.mist;
            ctx.fillRect(M, y + 2, CW, 32);
            ctx.fillStyle = BRAND.ink;
            ctx.font = "700 12px " + FONT_SANS;
            var hx = M;
            tHeaders.forEach(function (h, hi) {
              drawTrackedText(ctx, h, hx + 8, y + 11, 0.4);
              hx += tColWidths[hi];
            });
            y += 34;
            drawHLine(ctx, M, y, W - M, BRAND.ruleMid, 0.8);
          }
          if (!tRows || tRows.length === 0) {
            ensureSpace(34);
            ctx.fillStyle = BRAND.muted;
            ctx.font = "500 13px " + FONT_SANS;
            ctx.fillText(emptyMsg || "식별된 항목 없음 (실측 확인)", M, y + 4);
            y += 30;
            return;
          }
          drawHdr();
          tRows.forEach(function (rObj, ri) {
            var cells = Array.isArray(rObj) ? rObj : (rObj.cells || []);
            var statusCol = (!Array.isArray(rObj) && typeof rObj.statusCol === "number") ? rObj.statusCol : -1;
            var statusTone = (!Array.isArray(rObj) && rObj.statusTone) ? rObj.statusTone : "neutral";
            var barRatio = (!Array.isArray(rObj) && typeof rObj.barRatio === "number") ? Math.max(0, Math.min(1, rObj.barRatio)) : null;
            var wrapped = cells.map(function (val, ci) {
              var maxW = Math.max(40, tColWidths[ci] - 16);
              ctx.font = (ci === 0 ? "600 " : "400 ") + "12.5px " + FONT_SANS;
              var allLines = wrapCanvasLines(ctx, fmtInlineNumbersKo(String(val == null || val === "" ? "-" : val)), maxW);
              if (allLines.length > 2) {
                var second = truncateToWidth(ctx, allLines[1] + " " + allLines[2], maxW);
                return [allLines[0], second];
              }
              return allLines.map(function (ln) { return truncateToWidth(ctx, ln, maxW); });
            });
            var maxL = Math.max.apply(null, wrapped.map(function (a) { return a.length; }));
            var rH = Math.max(36, maxL * 18 + 16 + (barRatio !== null ? 8 : 0));
            if (y + rH > H - 96) {
              drawHLine(ctx, M, y, W - M, BRAND.ruleMid, 0.8);
              createDetailPage();
              drawHdr();
            }
            var rx = M;
            wrapped.forEach(function (lines, ci) {
              if (ci === statusCol) {
                drawStatusMarker(rx + 8, y + 10, lines[0] || "-", statusTone);
              } else {
                ctx.fillStyle = ci === 0 ? BRAND.ink : (ci === cells.length - 1 ? BRAND.muted : BRAND.body);
                ctx.font = (ci === 0 ? "600 " : "400 ") + "12.5px " + FONT_SANS;
                lines.forEach(function (ln, li) {
                  ctx.fillText(ln, rx + 8, y + 9 + li * 18);
                });
                if (ci === barColIdx && barRatio !== null) {
                  var bw = Math.max(36, tColWidths[ci] - 20);
                  var by = y + 9 + lines.length * 18 + 2;
                  ctx.fillStyle = BRAND.surface;
                  ctx.fillRect(rx + 8, by, bw, 4);
                  ctx.fillStyle = BRAND.steelBlue;
                  ctx.fillRect(rx + 8, by, Math.max(3, Math.round(bw * barRatio)), 4);
                }
              }
              rx += tColWidths[ci];
            });
            y += rH;
            drawHLine(ctx, M, y, W - M, ri === tRows.length - 1 ? BRAND.ruleDark : BRAND.ruleLight, ri === tRows.length - 1 ? 1.1 : 0.7);
          });
          y += 20;
        }

        var notMeasuredNote = "상세 실측 데이터 미수집 (백엔드 연결 상태 확인 필요)";
        var pr = (detailedData && detailedData.problem_resources) || null;
        var ma = (detailedData && detailedData.monitored_assets) || null;
        var ob = (detailedData && detailedData.observability) || null;
        var ga = (detailedData && detailedData.governance_assurance) || null;

        /* Detailed Section A: Problem Resources & Risks */
        drawSectionHeading(
          "식별된 문제 리소스 및 위험 항목 상세",
          detailedData ? "실제 운영 이력 · 상태 저장소 기반" : "상세 원천 미수집",
          160,
          "장애, 코드 보안 사전 점검 항목, 담당자 승인 대기 및 활성 이상 탐지 항목을 사실 그대로 분류합니다."
        );
        if (!pr) {
          ctx.fillStyle = BRAND.muted;
          ctx.font = "500 13.5px " + FONT_SANS;
          ctx.fillText(notMeasuredNote, M, y);
          y += 36;
        } else {
          // The lists hold the first rows only, so the totals come from the server.
          var countText = function (key, list) {
            var total = pr.totals && typeof pr.totals[key] === "number" ? pr.totals[key] : list.length;
            return fmtNum(Math.max(total, list.length)) + "건";
          };
          var dInc = Array.isArray(pr.incidents) ? pr.incidents : [];
          drawSubTitle("1) 진행 중 · 최근 운영 장애", countText("incidents", dInc));
          drawDetailedTable(
            ["장애 번호", "상태", "심각도", "요약", "발생 시각"],
            [150, 110, 100, 482, 190],
            dInc.slice(0, 20).map(function (it) {
              var st = String(it.projected_state || "unknown");
              var isClosed = st === "resolved" || st === "closed";
              return {
                cells: [it.id || "-", st, it.severity_ko || it.projected_severity || "-", it.title || "-", fmtPdfDateShort(it.canonical_opened_at)],
                statusCol: 2,
                statusTone: isClosed ? "live" : "sec"
              };
            }),
            "식별된 운영 장애 없음 (실측 확인)"
          );

          var dCs = Array.isArray(pr.code_security) ? pr.code_security : [];
          drawSubTitle("2) 코드 보안 · 사전 점검 식별 리소스", countText("code_security", dCs));
          drawDetailedTable(
            ["저장소 · 대상", "심각도", "규칙 · 분류", "점검 요약", "경로"],
            [180, 96, 170, 386, 200],
            dCs.slice(0, 24).map(function (it) {
              var sevLow = String(it.severity || "").toLowerCase();
              return {
                cells: [it.repo || "-", it.severity_ko || it.severity || "-", it.rule_id || "-", it.title || "-", it.file_path || "-"],
                statusCol: 1,
                statusTone: (sevLow === "critical" || sevLow === "high" || sevLow === "error") ? "sec" : "human"
              };
            }),
            "식별된 코드 보안 사전 점검 항목 없음 (실제 운영 데이터 기준)"
          );

          var dHil = Array.isArray(pr.hil_pending) ? pr.hil_pending : [];
          drawSubTitle("3) 담당자 승인 대기 목록", countText("hil_pending", dHil) + " · 승인 전 실행 없음");
          drawDetailedTable(
            ["정책 기준", "제안 조치", "심각도", "대상 리소스", "만료 시각"],
            [270, 200, 96, 276, 190],
            dHil.slice(0, 24).map(function (it) {
              return {
                cells: [it.rule_label_ko || it.rule_id || "-", it.action_label_ko || it.action_type || "-", it.severity_ko || it.severity || "-", it.target_resource_ref || "-", fmtPdfDateShort(it.expires_at)],
                statusCol: 2,
                statusTone: "human"
              };
            }),
            "현재 승인 대기 항목 없음 (실측 확인)"
          );

          var dFind = Array.isArray(pr.analyzer_findings) ? pr.analyzer_findings : [];
          drawSubTitle("4) 활성 이상 탐지 항목", countText("analyzer_findings", dFind));
          drawDetailedTable(
            ["규칙 · 식별자", "심각도", "대상 리소스", "탐지 요약"],
            [260, 100, 240, 432],
            dFind.slice(0, 20).map(function (it) {
              return {
                cells: [it.rule_label_ko || it.rule_id || it.key || "-", it.severity_ko || it.severity || "-", it.resource_ref || "-", it.summary || "-"],
                statusCol: 1,
                statusTone: "sre"
              };
            }),
            "식별된 활성 이상 탐지 항목 없음 (실측 확인)"
          );
        }

        /* Detailed Section B: Monitored Azure Assets & Scope */
        drawSectionHeading(
          "모니터링 대상 Azure 자산 및 관측 범위",
          ma ? ("선택 범위 " + fmtNum(ma.scoped_total || 0) + "개 / 전체 " + fmtNum(ma.ontology_total || 0) + "개") : "자산 상세 미수집",
          160,
          "온톨로지 인벤토리 스냅샷 기준 리소스 유형별 비중, 리소스 그룹 분포 및 최근 관측 자산 목록입니다."
        );
        if (!ma) {
          ctx.fillStyle = BRAND.muted;
          ctx.font = "500 13.5px " + FONT_SANS;
          ctx.fillText(notMeasuredNote, M, y);
          y += 36;
        } else {
          if (ma.snapshot_meta && typeof ma.snapshot_meta === "object") {
            ensureSpace(34);
            var sm = ma.snapshot_meta;
            ctx.fillStyle = BRAND.body;
            ctx.font = "500 13px " + FONT_SANS;
            ctx.fillText(
              "활성 스냅샷 상태: " + (sm.status || "active") +
              "  ·  자산 " + fmtNum(sm.resource_count || 0) + "개" +
              "  ·  온톨로지 관계 " + fmtNum(sm.link_count || 0) + "건" +
              "  ·  수집 완료 " + fmtPdfDateShort(sm.completed_at || sm.started_at),
              M, y
            );
            y += 28;
          }
          var byType = Array.isArray(ma.by_type) ? ma.by_type : [];
          drawSubTitle("1) 리소스 유형별 자산 분포 (상위 15개)", fmtNum(byType.length) + "개 유형");
          drawDetailedTable(
            ["리소스 유형", "원본 유형 키", "자산 수 · 비중"],
            [320, 412, 300],
            byType.slice(0, 15).map(function (it) {
              var pct = Number(it.share_pct || 0);
              return {
                cells: [it.type_label_ko || it.type || "-", it.type || "-", fmtNum(it.count || 0) + "개 (" + pct.toFixed(1) + "%)"],
                barRatio: pct / 100
              };
            }),
            "수집된 리소스 유형 없음 (실측 확인)",
            2
          );

          var byRg = Array.isArray(ma.by_resource_group) ? ma.by_resource_group : [];
          drawSubTitle("2) 리소스 그룹별 분포 (상위 12개)", fmtNum(byRg.length) + "개 그룹");
          drawDetailedTable(
            ["리소스 그룹", "모니터링 자산 수"],
            [732, 300],
            byRg.slice(0, 12).map(function (it) {
              return [it.resource_group || "-", fmtNum(it.count || 0) + "개"];
            }),
            "수집된 리소스 그룹 없음 (실측 확인)"
          );

          var sRes = Array.isArray(ma.sample_resources) ? ma.sample_resources : [];
          drawSubTitle("3) 최근 관측 모니터링 리소스 목록 (상위 24개)", fmtNum(sRes.length) + "개");
          drawDetailedTable(
            ["리소스명", "유형", "리소스 그룹", "위치 · 상태"],
            [290, 260, 262, 220],
            sRes.slice(0, 24).map(function (it) {
              var locSt = [it.location || "", it.provisioning_state || ""].filter(Boolean).join(" · ") || "-";
              return [it.id || "-", it.type_label_ko || it.type || "-", it.resource_group || "-", locSt];
            }),
            "수집된 리소스 목록 없음 (실측 확인)"
          );
        }

        /* Detailed Section C: Observability Coverage & 15-Agent Pantheon Activity */
        drawSectionHeading(
          "관측 커버리지 · 15-에이전트 판테온 활동",
          winLabel + " 실측 기준",
          160,
          "상태 전이 수집 완전성과 FDAI 15-에이전트 판테온의 기간 내 운영 이력 처리 분포를 기록합니다."
        );
        if (!ob) {
          ctx.fillStyle = BRAND.muted;
          ctx.font = "500 13.5px " + FONT_SANS;
          ctx.fillText(notMeasuredNote, M, y);
          y += 36;
        } else {
          var covByState = Array.isArray(ob.coverage_by_state) ? ob.coverage_by_state : [];
          drawSubTitle("1) 상태 전이 관측 커버리지 (유형별)", fmtNum(ob.coverage_complete || 0) + " / " + fmtNum(ob.coverage_total || 0) + "건 완료");
          drawDetailedTable(
            ["상태 전이 유형", "완료 / 전체", "완전성 (%)"],
            [532, 220, 280],
            covByState.slice(0, 20).map(function (it) {
              var pct = Number(it.complete_pct || 0);
              return {
                cells: [it.state_type || "-", fmtNum(it.complete || 0) + " / " + fmtNum(it.total || 0) + "건", pct.toFixed(1) + "%"],
                barRatio: pct / 100
              };
            }),
            "수집된 상태 전이 커버리지 없음 (미수집)",
            2
          );

          var agAct = Array.isArray(ob.agent_activity) ? ob.agent_activity : [];
          drawSubTitle("2) 15-에이전트 판테온 기간별 처리 활동", fmtNum(agAct.length) + "개 주체 활성");
          drawDetailedTable(
            ["에이전트", "담당 역할", "처리 건수", "주요 실행 모드"],
            [180, 412, 200, 240],
            agAct.slice(0, 20).map(function (it) {
              return [it.agent || "-", it.role_ko || "-", fmtNum(it.count || 0) + "건", it.primary_mode || "감시 전용"];
            }),
            "해당 기간 기록된 에이전트 활동 없음 (실측 확인)"
          );
        }

        /* Detailed Section D: FDAI Operational Principles, 7 Safeguards & Retention Policies */
        drawSectionHeading(
          "FDAI 운영 사상 · 7대 안전장치 · 데이터 보관 정책 증명",
          "헌법 핵심 원칙 기반 실측 검증",
          160,
          "FDAI 헌법 핵심 원칙별 실측 근거와 플랫폼 전체에 적용된 변경 불가 데이터 보관 정책을 증명합니다."
        );
        if (!ga) {
          ctx.fillStyle = BRAND.muted;
          ctx.font = "500 13.5px " + FONT_SANS;
          ctx.fillText(notMeasuredNote, M, y);
          y += 36;
        } else {
          var principles = Array.isArray(ga.fdai_principles) ? ga.fdai_principles : [];
          drawSubTitle("1) FDAI 헌법 핵심 원칙별 실측 준수 현황", fmtNum(principles.length) + "개 원칙");
          drawDetailedTable(
            ["원칙", "FDAI 운영 사상", "실측 상태", "실측 근거 요약"],
            [90, 280, 140, 522],
            principles.map(function (it) {
              return {
                cells: [it.id || "-", it.principle || "-", it.status || "-", it.evidence || "-"],
                statusCol: 2,
                statusTone: it.tone || "live"
              };
            }),
            "원칙 준수 데이터 미수집"
          );

          var retPols = Array.isArray(ga.retention_policies) ? ga.retention_policies : [];
          drawSubTitle("2) 데이터 보관 정책 (operational_retention_policy)", fmtNum(retPols.length) + "건");
          drawDetailedTable(
            ["정책 ID", "데이터군", "목적", "보관 등급", "삭제 방식"],
            [230, 200, 252, 170, 180],
            retPols.slice(0, 30).map(function (it) {
              return [it.policy_id || "-", it.fact_family || "-", it.purpose || "-", it.archive_class || "-", it.deletion_method || "-"];
            }),
            "등록된 데이터 보관 정책 없음 (실측 확인)"
          );
        }
      }

      /* ===== SECTION 07: DATA PROVENANCE (BALANCED GRID) & DYNAMIC-HEIGHT COLOPHON ===== */
      drawSectionHeading("데이터 수집 출처 및 문서 위변조 확인 정보", "읽기 전용 조회 · 변경 불가 운영 이력", Math.ceil(sources.length / 2) * 42 + 124);
      if (sources.length > 0) {
        var srcGap = 36;
        var srcHalfW = Math.floor((CW - srcGap) / 2);
        for (var sIdx = 0; sIdx < sources.length; sIdx += 2) {
          ensureSpace(44);
          var pairSrc = sources.slice(sIdx, sIdx + 2);
          var isOddLast = pairSrc.length === 1;
          pairSrc.forEach(function (s, pi) {
            var sx = M + pi * (srcHalfW + srcGap);
            var cellW = isOddLast ? CW : srcHalfW;
            var asOfSrc = parseIsoDateSafe(s.asOf) ? fmtPdfDateTime(s.asOf, false) : (s.asOf || "-");
            var pal = tonePal(s.tone);
            ctx.fillStyle = pal.bar;
            ctx.fillRect(sx, y + 5, 6, 6);
            ctx.fillStyle = BRAND.ink;
            ctx.font = "600 13px " + FONT_SANS;
            ctx.fillText(s.name || "-", sx + 14, y);
            ctx.fillStyle = pal.fg;
            ctx.font = "600 12.5px " + FONT_SANS;
            var stTxt = fmtInlineNumbersKo(String(s.state || "-").replace(/\s*\(not-measured\)/gi, ""));
            ctx.fillText(stTxt, sx + cellW - ctx.measureText(stTxt).width, y + 1);
            ctx.fillStyle = BRAND.soft;
            ctx.font = "400 12px " + FONT_SANS;
            ctx.fillText("기준 시각: " + asOfSrc, sx + 14, y + 19);
          });
          y += 42;
          drawHLine(ctx, M, y - 6, W - M, BRAND.ruleLight, 0.7);
        }
        y += 10;
      }

      /* Dynamic-height editorial colophon band (zero awkward blank line under 1-line SHA-256) */
      ctx.font = "500 12px " + FONT_MONO;
      var hashLines = wrapCanvasLines(ctx, hash, CW - 36).slice(0, 2);
      var colophonH = 92 + hashLines.length * 18;
      ensureSpace(colophonH + 14);
      drawHLine(ctx, M, y, W - M, BRAND.ruleDark, 1.2);
      ctx.fillStyle = BRAND.mist;
      ctx.fillRect(M, y + 2, CW, colophonH - 2);
      ctx.fillStyle = BRAND.ink;
      ctx.font = "700 12.5px " + FONT_SANS;
      ctx.fillText("문서 위변조 확인 코드 (SHA-256 · 내보내기 시점 기준)", M + 18, y + 16);
      ctx.fillStyle = BRAND.steelBlue;
      ctx.font = "500 12px " + FONT_MONO;
      hashLines.forEach(function (ln, idx) {
        ctx.fillText(ln, M + 18, y + 36 + idx * 18);
      });
      var metaY = y + 42 + hashLines.length * 18;
      ctx.fillStyle = BRAND.muted;
      ctx.font = "500 12.5px " + FONT_SANS;
      ctx.fillText("데이터 출처 구분: " + (rep.provKind || "읽기 전용 조회"), M + 18, metaY);
      ctx.fillText("권한 경계: 변경 권한 없음 (읽기 전용 · 공식 전자서명이 아닌 문서 변경 확인용 코드)", M + 18, metaY + 20);
      drawHLine(ctx, M, y + colophonH, W - M, BRAND.ruleMid, 0.9);
      y += colophonH + 12;

      /* Unified Page Footers (Page 2+ only; Page 1 is full-bleed cover) & 300 DPI JPEG->PDF encoding */
      var totalPages = canvases.length;
      var jpegPages = canvases.map(function (cv, idx) {
        if (idx > 0) {
          var fc = cv.getContext("2d");
          var fy = H - 56;
          drawHLine(fc, M, fy - 14, W - M, BRAND.ruleMid, 0.8);
          fc.fillStyle = BRAND.soft;
          fc.font = "500 12px " + FONT_SANS;
          fc.fillText(pdfT(cleanTitle + (pdfVariant === "detailed" ? " (상세)" : " (요약)") + "   ·   읽기 전용 · 내부 운영 검토용"), M, fy);
          var pgLbl = String(idx + 1).padStart(2, "0") + " / " + String(totalPages).padStart(2, "0");
          fc.fillStyle = BRAND.ink;
          fc.font = "700 12px " + FONT_MONO;
          fc.fillText(pgLbl, W - M - fc.measureText(pgLbl).width, fy);
        }

        var dataUrl = cv.toDataURL("image/jpeg", 0.95);
        var b64 = dataUrl.split(",")[1] || "";
        return { width: W * SCALE, height: H * SCALE, bytes: base64ToUint8Array(b64) };
      });

      var pdfBytes = encodeJpegPagesToPdf(
        jpegPages,
        {
          title: pdfT(cleanTitle) + " (" + pdfT(winLabel) + ")",
          subject: "FDAI Operations Assurance Report · " + pdfT(scopeLabel) + " · " + pdfT(genTime),
          author: "FDAI Autonomous Cloud Operations",
          keywords: "FDAI, Operations Assurance, Read-Only Projection, " + reportDocCode
        },
        bookmarks
      );
      return new Blob([pdfBytes], { type: "application/pdf" });
    }

    function jumpToTab(tabId, opts) {
      opts = opts || {};
      var currentActive = activeEvidencePanelId();
      var isSamePanel = currentActive === tabId;
      var savedSearch = isSamePanel ? (location.search || "") : "";
      if (typeof window.fdaiNavigatePanel === "function") {
        window.fdaiNavigatePanel(tabId, Boolean(opts.replace || isSamePanel));
      } else {
        var btn = document.querySelector('[data-panel-tab="' + tabId + '"]') || document.querySelector('[data-hub-trigger="' + tabId + '"]');
        var nextPath = canonicalPanelPath(tabId);
        try {
          history.pushState({ panelId: tabId }, "", nextPath + savedSearch);
        } catch (_e) { window.__fdaiReportDiag?.("evidence", _e); }
        if (btn) btn.click();
      }
      if (opts.itemId) {
        setUrlSelectedItem(opts.itemId, opts.itemOpts || {});
      }
      lastObservedPanel = tabId;
    }

    var AUDIT_RECORDS = [];
    var auditState = { selectedSeq: null, drawerOpen: false, cat: "all", q: "", win: "all", agent: "all", mode: "all", sev: "all", status: "", corr: "", collapseRepeats: true, pageSize: 25, sortKey: "time", sortDir: "desc" };
    var lastAuditFocusEl = null;

    function isCollapsiblePeriodicAuditRow(r) {
      if (!r) return false;
      if (r.cat === "approval" || r.cat === "action") return false;
      if (r.tone === "sec" || r.tone === "human") return false;
      var ak = String(r.action || "").toLowerCase();
      if (ak === "control_loop.t0_evaluate" || ak.indexOf("measurement.control_loop") === 0) return true;
      return r.cat === "observe" && r.mode === "감시 전용";
    }

    function collapsePeriodicAuditRows(rows) {
      if (!auditState.collapseRepeats || auditState.corr || !Array.isArray(rows) || rows.length <= 1) {
        return { rows: rows, foldedCount: 0 };
      }
      var byKey = Object.create(null);
      var out = [];
      var foldedCount = 0;
      rows.forEach(function (r) {
        if (!isCollapsiblePeriodicAuditRow(r)) {
          out.push(r);
          return;
        }
        var tDisp = String(r.targetLabel || r.target || "");
        var key = [r.title || "", r.actor || "", tDisp, r.status || "", r.mode || ""].join("\u001f");
        var existing = byKey[key];
        if (!existing) {
          var clone = Object.assign({}, r, {
            _repeatCount: 1,
            _repeatLatestSeq: r.seq,
            _repeatOldestSeq: r.seq,
            _repeatSeqs: [r.seq]
          });
          byKey[key] = clone;
          out.push(clone);
        } else {
          existing._repeatCount += 1;
          existing._repeatSeqs.push(r.seq);
          if (typeof r.seq === "number" && (typeof existing._repeatOldestSeq !== "number" || r.seq < existing._repeatOldestSeq)) {
            existing._repeatOldestSeq = r.seq;
          }
          if (typeof r.seq === "number" && (typeof existing._repeatLatestSeq !== "number" || r.seq > existing._repeatLatestSeq)) {
            existing._repeatLatestSeq = r.seq;
          }
          if (r.seq === auditState.selectedSeq) {
            existing._containsSelectedSeq = true;
          }
          foldedCount += 1;
        }
      });
      return { rows: out, foldedCount: foldedCount };
    }

    function activeAuditFilterCount() {
      var n = 0;
      if ((auditState.q || "").trim()) n += 1;
      if (auditState.cat && auditState.cat !== "all") n += 1;
      if (auditState.win && auditState.win !== "all") n += 1;
      if (auditState.agent && auditState.agent !== "all") n += 1;
      if (auditState.mode && auditState.mode !== "all") n += 1;
      if (auditState.sev && auditState.sev !== "all") n += 1;
      if ((auditState.status || "").trim()) n += 1;
      if (auditState.corr) n += 1;
      return n;
    }

    function syncAuditResetButton() {
      var resetBtn = document.getElementById("evAuditReset");
      if (!resetBtn) return;
      var cnt = activeAuditFilterCount();
      resetBtn.classList.toggle("aud-reset-active", cnt > 0);
      resetBtn.textContent = evTr(cnt > 0 ? ("필터 초기화 (" + cnt + ")") : "필터 초기화");
    }

    function auditSeverityBucket(r) {
      if (!r) return "normal";
      if (r.raw && r.raw.severity_bucket) return r.raw.severity_bucket;
      if (r.tone === "sec" || /긴급|높음|차단|실패/.test(String(r.risk || "") + " " + String(r.status || ""))) return "critical";
      if (r.tone === "human" || r.tone === "sre" || /승인|주의|보류|대기/.test(String(r.status || ""))) return "attention";
      return "normal";
    }

    // <audit-category>
    /* "감시 전용" is a mode, so it selects by mode like the authority filter does. The other
       categories split the log by what was recorded. */
    function auditRowInCategory(r, cat) {
      if (!cat || cat === "all") return true;
      if (cat === "shadow") return r.mode === "감시 전용" || r.cat === "shadow";
      if (cat === "observe") return r.cat !== "approval" && r.cat !== "action";
      return r.cat === cat;
    }
    /* State text of the four recording phases. A record without authority to act never shows an
       executed or independently observed step. */
    function auditPhaseStates(rec) {
      var order = ["intent", "dispatch", "observe", "close"];
      var cur = order.indexOf(rec.recordedPhase);
      var acted = rec.cat === "action" && rec.mode !== "감시 전용";
      return order.map(function (id, i) {
        if (i === cur) return { state: "current", text: "현재 단계" };
        if (id === "dispatch" && !acted) {
          return { state: "none", text: rec.mode === "감시 전용" ? "실행 안 함 (감시 전용)" : "실행 기록 없음" };
        }
        if (id === "observe" && !acted) return { state: "none", text: "해당 없음" };
        if (id === "intent" && !acted && rec.cat !== "approval") return { state: "none", text: "해당 없음" };
        return i < cur ? { state: "done", text: "완료됨" } : { state: "next", text: "" };
      });
    }
    // </audit-category>

    function filteredAuditRecords(source) {
      var q = auditState.q.trim().toLowerCase();
      var serverMatched = !!(auditLiveMeta && auditLiveMeta.serverQuery && auditLiveMeta.serverQuery === q);
      var serverAgentMatched = !!(auditLiveMeta && auditLiveMeta.serverAgent && auditLiveMeta.serverAgent === auditState.agent);
      var serverSevMatched = !!(auditLiveMeta && auditLiveMeta.serverSev && auditLiveMeta.serverSev === auditState.sev);
      var rows = (source || AUDIT_RECORDS).filter(function (r) {
        if (!auditRowInCategory(r, auditState.cat)) return false;
        if (auditState.corr && r.corr !== auditState.corr) return false;
        if (auditState.sev !== "all" && !serverSevMatched && auditSeverityBucket(r) !== auditState.sev) return false;
        if (auditState.win !== "all" && !liveHydrationFlags.audit) {
          if (auditState.win === "24h" && r.window !== "24h") return false;
          if (auditState.win === "7d" && r.window === "30d") return false;
        }
        if (auditState.agent !== "all" && !serverAgentMatched && r.actor !== auditState.agent && r.rawActor !== auditState.agent) return false;
        if (auditState.mode !== "all" && r.mode !== auditState.mode) return false;
        if ((auditState.status || "").trim()) {
          var stQ = auditState.status.trim().toLowerCase();
          var stHay = (String(r.status || "") + " " + String(r.mode || "") + " " + String(r.tone || "") + " " + String(r.action || "")).toLowerCase();
          if (stHay.indexOf(stQ) === -1) return false;
        }
        if (q && !serverMatched) {
          var hay = ("#" + r.seq + " " + r.title + " " + r.sub + " " + r.action + " " + r.actor + " " + r.actorRole + " " + r.target + " " + (r.targetLabel || "") + " " + (r.targetRef || "") + " " + r.corr + " " + r.mode + " " + r.status + " " + r.entryHash + " " + r.summaryNote).toLowerCase();
          if (hay.indexOf(q) === -1) return false;
        }
        return true;
      });
      var key = auditState.sortKey || "time";
      var dir = auditState.sortDir === "asc" ? 1 : -1;
      rows.sort(function (a, b) {
        if (key === "time") return (Number(a.seq || 0) - Number(b.seq || 0)) * dir;
        var va = String(key === "target" ? (a.targetLabel || a.target || "") : (a[key] || ""));
        var vb = String(key === "target" ? (b.targetLabel || b.target || "") : (b[key] || ""));
        var cmp = va.localeCompare(vb, "ko");
        return cmp !== 0 ? cmp * dir : (Number(b.seq || 0) - Number(a.seq || 0));
      });
      return rows;
    }

    function setAuditDrawerOpen(open, opts) {
      opts = opts || {};
      if (open && opts.autoDeepLink) {
        var checkItem = opts.itemId || getUrlSelectedItem() || (auditState.selectedSeq ? ("audit:" + auditState.selectedSeq) : "");
        if (!isEvidenceDeepLinkAutoOpenAllowed("audit", checkItem, opts)) {
          return false;
        }
      }
      var wasOpen = !!auditState.drawerOpen;
      auditState.drawerOpen = !!open;
      var dr = document.getElementById("evAuditDrawer");
      var bd = document.getElementById("evAuditBackdrop");
      if (auditState.drawerOpen && !wasOpen) {
        lastAuditFocusEl = document.activeElement;
      }
      if (dr) {
        dr.hidden = !auditState.drawerOpen;
        dr.classList.toggle("is-open", auditState.drawerOpen);
        dr.setAttribute("aria-hidden", String(!auditState.drawerOpen));
      }
      if (bd) {
        bd.hidden = !auditState.drawerOpen;
        bd.setAttribute("aria-hidden", String(!auditState.drawerOpen));
      }
      if (auditState.drawerOpen && !wasOpen) {
        var closeBtn = document.getElementById("evAuditDrawerClose");
        if (closeBtn) {
          try { closeBtn.focus({ preventScroll: true }); } catch (_e) { window.__fdaiReportDiag?.("evidence", _e); closeBtn.focus(); }
        }
      } else if (!auditState.drawerOpen && wasOpen) {
        if (activeEvidencePanelId() === "audit" && parseDeepLinkItem("audit", getUrlSelectedItem())) {
          syncEvidenceUrlParams({ item: null });
        }
        if (lastAuditFocusEl && lastAuditFocusEl.isConnected) {
          try { lastAuditFocusEl.focus({ preventScroll: true }); } catch (_e) { window.__fdaiReportDiag?.("evidence", _e); }
          lastAuditFocusEl = null;
        }
      }
    }

    /** With no record selected only the summary note stays; the other sections would be empty. */
    function setAuditDetailSectionsHidden(hidden) {
      document.querySelectorAll("#evAuditDrawer .aud-drawer-body > *").forEach(function (el, i) {
        if (i > 0) el.hidden = hidden;
      });
    }

    function clearAuditDetail(titleText, subText) {
      document.getElementById("evAuditTitle").textContent = titleText || "선택된 감사 기록 없음";
      document.getElementById("evAuditSub").textContent = subText || "표시할 감사 기록이 없습니다.";
      setBadge(document.getElementById("evAuditBadge"), "neutral", "기록 없음");
      var authPill = document.getElementById("evAuditAuthPill");
      if (authPill) authPill.hidden = true;
      document.getElementById("evAudit5w1h").replaceChildren();
      document.getElementById("evAuditSummaryNote").textContent = "목록에서 기록을 선택하면 무엇이 기록됐는지 보여드립니다.";
      setAuditDetailSectionsHidden(true);
      document.getElementById("evAuditPhases").replaceChildren();
      document.getElementById("evAuditDiff").replaceChildren();
      document.getElementById("evAuditCorrTimeline").replaceChildren(
        mk("div", { className: "ev-empty-box" }, [mk("span", { text: "연관 기록이 없습니다." })])
      );
      var cryptoDisc = document.getElementById("evAuditCryptoDisclosure");
      if (cryptoDisc) cryptoDisc.open = false;
      var techRowsEl = document.getElementById("evAuditTechRows");
      if (techRowsEl) techRowsEl.replaceChildren();
      document.getElementById("evAuditHashVal").textContent = "-";
      document.getElementById("evAuditPrevHashVal").textContent = "-";
      document.getElementById("evAuditChainCheck").textContent = "선택된 기록 없음";
      document.getElementById("evAuditTechIds").textContent = "-";
      document.getElementById("evAuditJsonMeta").textContent = "기록 없음";
      var jumpPrev = document.getElementById("evAuditJumpPrev");
      if (jumpPrev) {
        jumpPrev.disabled = true;
        jumpPrev.textContent = "이전 기록 없음";
      }
    }

    var corrTimelineCacheBySeq = {};

    function renderAuditDetail(rec) {
      if (!rec) {
        clearAuditDetail();
        return;
      }
      setAuditDetailSectionsHidden(false);
      var plain = evAuditPlain(rec);
      var timeKo = safeFormatTimezone(rec.time, "full");
      document.getElementById("evAuditTitle").textContent = plain.title;
      document.getElementById("evAuditSub").textContent = timeKo + " · " + rec.actorRole;
      setBadge(document.getElementById("evAuditBadge"), rec.tone, plain.status);
      var authPill = document.getElementById("evAuditAuthPill");
      if (authPill) {
        authPill.hidden = !rec.mode;
        authPill.textContent = rec.mode;
      }

      var audSumEl = document.getElementById("evAuditSummaryNote");
      renderRichProseInto(audSumEl, plain.summary, "", "terms");
      var kvCells = [
        makeKvCell("대상", plain.target || "기록되지 않음"),
        makeKvCell("한 일", (plain.action || plain.status) + (rec.mode === "감시 전용" ? " · 리소스는 변경하지 않음" : ""))
      ];
      if (plain.rule) kvCells.push(makeKvCell("적용한 규칙", plain.rule));
      document.getElementById("evAudit5w1h").replaceChildren.apply(document.getElementById("evAudit5w1h"), kvCells);

      var lineageLink = document.getElementById("evAuditOpenLineage");
      if (lineageLink) {
        var targetLink = resolveTargetCrossLink(rec.target, rec.ruleId);
        lineageLink.href = targetLink.href;
        lineageLink.textContent = evTr(targetLink.label);
      }
      var hilLink = document.getElementById("evAuditOpenHil");
      if (hilLink) {
        var showHil = !!(rec.approvalId || rec.cat === "approval");
        hilLink.hidden = !showHil;
        if (showHil) {
          hilLink.href = buildPanelItemUrl("hil-queue", rec.approvalId ? ("hil:" + rec.approvalId) : "");
        }
      }
      var rcaBtn = document.getElementById("evAuditOpenRca");
      if (rcaBtn) rcaBtn.hidden = !!window.fdaiIsPanelDisabled?.("rca");
      var incLink = document.getElementById("evAuditOpenIncident");
      if (incLink) {
        var showInc = !!rec.incidentNumber;
        incLink.hidden = !showInc;
        if (showInc) {
          incLink.href = buildPanelItemUrl("incidents", "incident:" + rec.incidentNumber);
        }
      }

      var phaseStates = auditPhaseStates(rec);
      var phases = [
        { id: "intent", label: "① 의도 기록", hint: "계획·잠금" },
        { id: "dispatch", label: "② 실행", hint: "안전 전달" },
        { id: "observe", label: "③ 독립 관측", hint: "효과 확인" },
        { id: "close", label: "④ 종결", hint: "원장 봉인" }
      ];
      document.getElementById("evAuditPhases").replaceChildren.apply(
        document.getElementById("evAuditPhases"),
        phases.map(function (p, i) {
          var isCur = phaseStates[i].state === "current";
          var isDone = phaseStates[i].state === "done";
          var cls = "aud-step" + (isCur ? " is-current" : isDone ? " is-done" : "");
          var stText = phaseStates[i].text || p.hint;
          return mk("li", {
            className: cls,
            "data-ut-title": p.label,
            "data-ut-val": stText,
            "data-ut-body": "이 기록이 의도, 실행, 독립 관측, 종결 중 어디까지 진행됐는지 보여줍니다.",
            "data-ut-tone": isCur || isDone ? "live" : "neutral"
          }, [
            mk("strong", { text: p.label }),
            mk("span", { text: stText })
          ]);
        })
      );

      var diffSection = document.getElementById("evAuditDiffSection");
      var hasDiffContent = (rec.hasRealDiff !== false) && Array.isArray(rec.preLines) && rec.preLines.length > 0 && Array.isArray(rec.postLines) && rec.postLines.length > 0;
      if (diffSection) diffSection.hidden = !hasDiffContent;
      if (hasDiffContent) {
        var preBox = mk("div", { className: "diff-box" }, [mk("strong", { text: "변경 전 (실행 전 상태)" })]);
        (rec.preLines || []).forEach(function (l) {
          preBox.appendChild(mk("div", {
            className: l.type === "del" ? "diff-line-del" : "diff-line-add",
            text: (l.type === "del" ? "- " : "+ ") + l.text
          }));
        });
        var postBox = mk("div", { className: "diff-box" }, [mk("strong", { text: "변경 후 (실행·판정 결과)" })]);
        (rec.postLines || []).forEach(function (l) {
          postBox.appendChild(mk("div", {
            className: l.type === "del" ? "diff-line-del" : "diff-line-add",
            text: (l.type === "del" ? "- " : "+ ") + l.text
          }));
        });
        var diffTextLines = [];
        (rec.preLines || []).forEach(function (l) {
          diffTextLines.push((l.type === "del" ? "- " : "+ ") + l.text);
        });
        (rec.postLines || []).forEach(function (l) {
          diffTextLines.push((l.type === "del" ? "- " : "+ ") + l.text);
        });
        var diffCodeWrap = mk("div", { className: "ev-code-host ev-diff-code-span" }, [
          createHighlightedCodeBlock(diffTextLines.join("\n"), "diff", {
            title: "변경 전 · 후 Diff 비교",
            prose: true,
            maxHeight: "200px"
          })
        ]);
        document.getElementById("evAuditDiff").replaceChildren(preBox, postBox, diffCodeWrap);
      } else {
        document.getElementById("evAuditDiff").replaceChildren();
      }

      function renderCorrTimelineItems(items) {
        var host = document.getElementById("evAuditCorrTimeline");
        if (Object.keys(corrTimelineCacheBySeq).length > 200) {
          corrTimelineCacheBySeq = {};
        }
        var frag = document.createDocumentFragment();
        items.forEach(function (item) {
          corrTimelineCacheBySeq[item.seq] = item;
          var cur = item.seq === rec.seq;
          frag.appendChild(mk("button", {
            type: "button",
            className: "aud-corr-btn" + (cur ? " is-current" : ""),
            "data-action-surface": "sidebar",
            "data-aud-corr-seq": item.seq
          }, [
            mk("span", { className: "aud-corr-btn-copy" }, [
              mk("strong", { text: evAuditPlain(item).title }),
              mk("span", { text: item.shortTime + (item.actorRole !== rec.actorRole ? (" · " + item.actorRole) : "") })
            ]),
            makeStatusInlineEl(cur ? "neutral" : item.tone, cur ? "지금 보는 기록" : evAuditPlain(item).status)
          ]));
        });
        host.replaceChildren(frag);
      }

      var corrHostEl = document.getElementById("evAuditCorrTimeline");
      if (corrHostEl && !corrHostEl.dataset.delegated) {
        corrHostEl.dataset.delegated = "1";
        corrHostEl.addEventListener("click", function (ev) {
          var btn = ev.target && ev.target.closest ? ev.target.closest("[data-aud-corr-seq]") : null;
          if (!btn) return;
          var targetSeq = Number(btn.getAttribute("data-aud-corr-seq"));
          if (!Number.isFinite(targetSeq)) return;
          var cached = corrTimelineCacheBySeq[targetSeq];
          if (cached && !AUDIT_RECORDS.some(function (x) { return x.seq === targetSeq; })) {
            AUDIT_RECORDS.unshift(cached);
          }
          auditState.selectedSeq = targetSeq;
          setAuditDrawerOpen(true);
          setUrlSelectedItem("audit:" + targetSeq);
          renderAuditList();
        });
      }

      var related = AUDIT_RECORDS.filter(function (x) { return x.corr === rec.corr; });
      if (related.length === 0) related = [rec];
      renderCorrTimelineItems(related);
      if (auditState.drawerOpen && liveHydrationFlags.audit && rec.corr && rec.corr.indexOf("seq-") !== 0) {
        if (corrTimelineCache[rec.corr]) {
          renderCorrTimelineItems(corrTimelineCache[rec.corr]);
        } else {
          liveFetchJson("/api/v1/evidence/audit?correlation_id=" + encodeURIComponent(rec.corr) + "&limit=20", "corr-timeline").then(function (res) {
            if (res && res.aborted) return;
            if (!res || !res.ok || !res.data || res.data.measurement_state !== "measured" || !res.data.data) return;
            var mapped = (res.data.data.items || []).map(mapLiveAuditItem);
            if (mapped.length > 0) {
              if (Object.keys(corrTimelineCache).length > 40) corrTimelineCache = {};
              corrTimelineCache[rec.corr] = mapped;
              if (auditState.selectedSeq === rec.seq && auditState.drawerOpen) {
                renderCorrTimelineItems(mapped);
              }
            }
          });
        }
      }

      var cryptoDisc = document.getElementById("evAuditCryptoDisclosure");
      if (cryptoDisc) cryptoDisc.open = false;
      var techRowsEl = document.getElementById("evAuditTechRows");
      if (techRowsEl) {
        var techList = [
          makeTechRow("원장 시퀀스 번호", "#" + rec.seq),
          makeTechRow("사건 추적 번호", rec.corr || "-"),
          makeTechRow("원본 액션 키", rec.action || "-"),
          makeTechRow("원본 행위자", (rec.raw && rec.raw.actor) || rec.actor || "-"),
          makeTechRow("원본 대상 참조", rec.targetRef || rec.target || "-")
        ];
        if (rec.auditWriter) techList.push(makeTechRow("감사 기록 주체", rec.auditWriter));
        if (rec.ruleId) techList.push(makeTechRow("발동 규칙 ID", rec.ruleId));
        if (rec.actionType) techList.push(makeTechRow("원본 조치 키", rec.actionType));
        if (rec.approvalId) techList.push(makeTechRow("승인 요청 ID", rec.approvalId));
        techList.push(makeTechRow("기록 시각 (UTC 원본)", rec.time || "-"));
        techRowsEl.replaceChildren.apply(techRowsEl, techList.filter(function (row) { return row.lastChild.textContent !== "-"; }));
      }
      document.getElementById("evAuditHashVal").textContent = rec.entryHash || "-";
      document.getElementById("evAuditPrevHashVal").textContent = rec.prevHash || "-";
      document.getElementById("evAuditChainCheck").textContent = liveBridgeState.integrityAlert
        ? (rec.prevSeq > 0
          ? ("운영 이력 #" + rec.seq + " → #" + rec.prevSeq + " 무결성 경고 · 연결 누락 점검 필요")
          : ("운영 이력 #" + rec.seq + " 무결성 경고 · 연결 누락 점검 필요"))
        : (rec.prevSeq > 0
          ? ("운영 이력 #" + rec.seq + " → #" + rec.prevSeq + " 체인 연결 일치 · 누락 0건")
          : ("운영 이력 #" + rec.seq + " (최초 기록) · 누락 0건"));
      document.getElementById("evAuditTechIds").textContent = "유형=" + rec.action + " · 중복방지=" + rec.idem + " · 롤백참조=" + rec.rollback;
      document.getElementById("evAuditJsonMeta").textContent = liveBridgeState.integrityAlert ? "무결성 주의 · 펼쳐서 확인" : "검증됨 · 펼쳐서 확인";

      var jumpPrev = document.getElementById("evAuditJumpPrev");
      var hasPrevLoaded = AUDIT_RECORDS.some(function (x) { return x.seq === rec.prevSeq; });
      var canFetchPrev = !hasPrevLoaded && Number(rec.prevSeq || 0) > 0;
      jumpPrev.disabled = !hasPrevLoaded && !canFetchPrev;
      jumpPrev.textContent = hasPrevLoaded ? "이전 연결 기록으로 이동" : (canFetchPrev ? "이전 체인 기록 조회" : "이전 기록 없음");
    }

    function syncAuditKpiActive() {
      document.querySelectorAll("[data-aud-kpi]").forEach(function (el) {
        var k = el.getAttribute("data-aud-kpi");
        el.classList.toggle("is-active", k === auditState.cat || (k === "all" && auditState.cat === "all"));
      });
      document.querySelectorAll("#evAuditChips [data-audit-cat]").forEach(function (c) {
        c.classList.toggle("is-active", c.getAttribute("data-audit-cat") === auditState.cat);
      });
    }

    function renderAuditRatioBar(counts, isMeasured) {
      var track = document.getElementById("evAuditRatioTrack");
      var legend = document.getElementById("evAuditRatioLegend");
      if (!track || !legend) return;
      if (!isMeasured || !counts || !counts.total || counts.total <= 0) {
        track.className = "ev-audit-ratio-track cs-track-unmeasured";
        track.replaceChildren();
        legend.replaceChildren(
          mk("span", { text: isMeasured ? "수집된 감사 기록 0건" : "미측정: 비율을 0으로 대체하지 않음" }),
          mk("span", { text: "기준: 브라우저 로컬 시각(KST)" })
        );
        return;
      }
      track.className = "ev-audit-ratio-track";
      var total = counts.total;
      var segs = [
        { label: "관측 · 감시", val: Math.max(0, counts.observe || 0), color: "var(--sig-auto)", tone: "auto", sym: "●" },
        { label: "승인 · 차단", val: Math.max(0, counts.approval || 0), color: "var(--sig-human)", tone: "human", sym: "▲" },
        { label: "실행 · 복구", val: Math.max(0, counts.action || 0), color: "var(--sig-live)", tone: "live", sym: "✓" }
      ];
      var frag = document.createDocumentFragment();
      var legItems = mk("div", { className: "ev-wf-legend-items" });
      segs.forEach(function (s) {
        var pct = Math.round((s.val / total) * 100);
        if (s.val > 0) {
          frag.appendChild(mk("div", {
            className: "ev-audit-ratio-seg",
            style: { width: Math.max(2, (s.val / total) * 100).toFixed(1) + "%", background: s.color },
            "data-ut-title": s.label,
            "data-ut-val": fmtNum(s.val) + "건 (" + pct + "%)",
            "data-ut-body": "전체 " + fmtNum(total) + "건 중 " + s.label + " 비중입니다.",
            "data-ut-tone": s.tone
          }));
        }
        legItems.appendChild(mk("span", { className: "ev-wf-legend-item" }, [
          mk("span", { className: "ev-leg-sym", "aria-hidden": "true", style: { color: s.color }, text: s.sym }),
          s.label + " " + pct + "%"
        ]));
      });
      track.replaceChildren(frag);
      legend.replaceChildren(legItems, mk("span", { text: "기준: 브라우저 로컬 시각(KST)" }));
    }

    var lastAuditVerifiedAt = "";

    function renderAuditActiveFiltersBar(resultCount) {
      var bar = document.getElementById("evAuditActiveFilters");
      if (!bar) return;
      var chips = [];
      if (auditState.q && auditState.q.trim()) chips.push("검색: " + auditState.q.trim());
      if (auditState.cat && auditState.cat !== "all") chips.push("유형: " + auditState.cat);
      if (auditState.win && auditState.win !== "all") chips.push("기간: " + windowLabelKo(auditState.win));
      if (auditState.mode && auditState.mode !== "all") chips.push("권한: " + auditState.mode);
      if (auditState.agent && auditState.agent !== "all") chips.push("주체: " + auditState.agent);
      if (auditState.sev && auditState.sev !== "all") chips.push("중요도: " + auditState.sev);
      if (auditState.status) chips.push("상태: " + auditState.status);
      if (auditState.corr) chips.push("추적 ID: " + auditState.corr);
      if (chips.length === 0) {
        bar.hidden = true;
        bar.replaceChildren();
        return;
      }
      bar.hidden = false;
      var chipWrap = mk("div", { className: "ev-active-filters-chips" }, [
        mk("span", { text: "적용 필터 (" + chips.length + "):" })
      ].concat(chips.map(function (lbl) {
        return mk("span", { className: "ev-active-filter-chip", text: lbl });
      })));
      var resetAllBtn = mk("button", {
        type: "button",
        className: "cs-btn cs-btn-sm",
        id: "evAuditResetAllChips",
        "data-action-surface": "none",
        text: "모든 필터 초기화",
        onClick: function () {
          resetAuditFilters(false);
          announceEvidenceLive("모든 감사 필터를 초기화했습니다.");
        }
      });
      bar.replaceChildren(chipWrap, resetAllBtn);
      announceEvidenceLive("운영 이력 필터 적용 결과 " + fmtNum(resultCount) + "건");
    }

    function renderAuditList() {
      syncAuditKpiActive();
      syncAuditResetButton();
      var collapseBtn = document.getElementById("evAuditCollapseRepeats");
      if (collapseBtn) {
        var collapseOn = !!auditState.collapseRepeats && !auditState.corr;
        collapseBtn.classList.toggle("is-active", collapseOn);
        collapseBtn.setAttribute("aria-pressed", String(collapseOn));
        collapseBtn.disabled = !!auditState.corr;
      }
      var rawList = filteredAuditRecords();
      var collapsed = collapsePeriodicAuditRows(rawList);
      var list = collapsed.rows;
      var foldedCount = collapsed.foldedCount;
      renderAuditActiveFiltersBar(rawList.length);
      var countEl = document.getElementById("evAuditCount");
      var tbody = document.getElementById("evAuditTbody");
      if (livePanelStatus.audit === "loading") {
        setPanelBusy("audit", true);
        countEl.textContent = "실시간 운영 이력 불러오는 중...";
        tbody.replaceChildren(
          mk("tr", null, [
            mk("td", { colspan: "6", style: { padding: "20px" } }, [
              mk("div", { className: "ev-empty-box" }, [mk("span", { text: "실시간 운영 이력을 불러오는 중입니다..." })])
            ])
          ])
        );
        clearAuditDetail("감사 기록 불러오는 중...", "실시간 운영 이력에서 실측 데이터를 조회하고 있습니다.");
        return;
      }
      setPanelBusy("audit", false);
      if (livePanelStatus.audit === "not-measured") {
        var reasonTxt = livePanelReason.audit || "실시간 원천에 연결되지 않았습니다.";
        countEl.textContent = "미측정 · " + reasonTxt;
        document.getElementById("evAuditLeadText").textContent = "실시간 운영 이력에 연결할 수 없습니다";
        setBadge(document.getElementById("evAuditChainBadge"), "neutral", "해시 체인 미측정");
        tbody.replaceChildren(
          mk("tr", null, [
            mk("td", { colspan: "6", style: { padding: "18px" } }, [
              makeEmptyStateCard({
                title: "실시간 운영 이력에 연결할 수 없습니다",
                badge: "미측정",
                badgeTone: "neutral",
                desc: "현재 백엔드 또는 데이터베이스 응답을 확인할 수 없어 값을 0으로 대체하지 않고 미측정 상태로 유지합니다. (" + reasonTxt + ")",
                actions: [
                  { label: "다시 시도", accent: true, onClick: function () { hydrateEvidencePanel("audit"); } }
                ]
              })
            ])
          ])
        );
        clearAuditDetail("운영 이력 미측정", reasonTxt);
        return;
      }
      countEl.textContent = foldedCount > 0
        ? ("표시 " + list.length + "건 (반복 관측 " + foldedCount + "건 접힘) / 로드 " + AUDIT_RECORDS.length + "건 · 행 클릭 시 상세 근거")
        : ("표시 " + list.length + " / 로드 " + AUDIT_RECORDS.length + "건 · 행 클릭 시 상세 근거");
      var leadTxtEl = document.getElementById("evAuditLeadText");
      var leadMetaEl = document.getElementById("evAuditLeadMeta");
      if (leadTxtEl) {
        if (list.length > 0) {
          var latest = list[0];
          leadTxtEl.textContent = "최근 사건: " + latest.title + " (" + latest.status + ")";
        } else {
          leadTxtEl.textContent = "현재 조건과 일치하는 감사 기록이 없습니다.";
        }
      }
      var chainBadgeEl = document.getElementById("evAuditChainBadge");
      if (chainBadgeEl) {
        if (liveBridgeState.integrity === "not-measured") {
          setBadge(chainBadgeEl, "neutral", "해시 체인 미측정");
        } else if (liveBridgeState.integrityAlert) {
          setBadge(chainBadgeEl, "sec", "해시 체인 점검 필요");
        } else {
          setBadge(chainBadgeEl, "live", "해시 체인 " + (auditLiveMeta.integrityScope || "") + "무결성 검증됨");
        }
      }
      if (leadMetaEl) {
        var totalAll = auditLiveMeta.totalCount;
        var verClock = lastAuditVerifiedAt ? ("점검 " + (String(lastAuditVerifiedAt).includes(getActiveEvidenceTz()) ? lastAuditVerifiedAt : (lastAuditVerifiedAt + " (" + getActiveEvidenceTz() + ")")) + " · ") : "";
        var intTxt = liveBridgeState.integrity === "not-measured"
          ? "무결성 미측정"
          : (liveBridgeState.integrityAlert ? "무결성 점검 필요" : ((auditLiveMeta.integrityScope || "") + "결손 0건"));
        leadMetaEl.textContent = verClock + "표시 " + fmtNum(list.length) + (foldedCount > 0 ? ("건 (반복 " + fmtNum(foldedCount) + "건 접힘)") : "") + " / 전체 " + (typeof totalAll === "number" ? fmtNum(totalAll) + "건" : "미측정") + " · " + intTxt;
      }
      if (list.length === 0) {
        var isLiveZero = AUDIT_RECORDS.length === 0 && activeAuditFilterCount() === 0;
        var emptyMsg = isLiveZero
          ? "현재 운영 원장에 수집된 감사 기록이 없습니다 (0건 · 실측)."
          : "선택한 검색어·필터 조건과 일치하는 감사 기록이 없습니다.";
        var emptyActs = [];
        if (activeAuditFilterCount() > 0) {
          emptyActs.push({ id: "evAuditEmptyReset", label: "필터 초기화", accent: true, onClick: function () { resetAuditFilters(false); } });
        }
        if (isLiveZero) {
          emptyActs.push({ label: "다시 시도", onClick: function () { fetchLiveAudit({ append: false }); } });
        }
        tbody.replaceChildren(
          mk("tr", null, [
            mk("td", { colspan: "6", style: { padding: "18px" } }, [
              makeEmptyStateCard({
                title: isLiveZero ? "수집된 감사 기록 없음 (0건)" : "조건에 맞는 감사 기록이 없습니다",
                badge: isLiveZero ? "실측 0건" : "필터 결과 없음",
                badgeTone: "neutral",
                desc: emptyMsg,
                actions: emptyActs
              })
            ])
          ])
        );
        clearAuditDetail("표시할 감사 기록 없음", emptyMsg);
        return;
      }
      if (!list.some(function (r) { return r.seq === auditState.selectedSeq || r._containsSelectedSeq; })) {
        auditState.selectedSeq = list[0].seq;
      }
      var frag = document.createDocumentFragment();
      var lastGroup = "";
      var showDateGroups = (auditState.sortKey || "time") === "time";
      var activeTzLabel = getActiveEvidenceTz();
      list.forEach(function (r) {
        var rowDateGroup = r.time && parseIsoDateSafe(r.time)
          ? (hzLocalDate(r.time) + " (운영 DB)")
          : r.dateGroup;
        if (showDateGroups && rowDateGroup !== lastGroup) {
          lastGroup = rowDateGroup;
          frag.appendChild(mk("tr", { className: "aud-date-row" }, [mk("td", { colspan: "6", text: rowDateGroup })]));
        }
        var rowClock = (r.time && parseIsoDateSafe(r.time)) ? hzLocalClock(r.time) : r.shortTime;
        var rowFullTime = safeFormatTimezone(r.time, "full");
        var active = (r.seq === auditState.selectedSeq || !!r._containsSelectedSeq) && auditState.drawerOpen;
        var avatar = r.agentIcon
          ? mk("img", { className: "aud-actor-avatar", src: safeAssetSrc(r.agentIcon), alt: "", "aria-hidden": "true" })
          : mk("span", { className: "aud-actor-avatar", "aria-hidden": "true", text: r.actorInitial || "운" });
        var targetDisplay = r.targetLabel || hzResourceType(r.target);
        var fullSub = r.summaryNote || r.sub || "";
        var trSub = fullSub ? evTr(fullSub) : "";
        var displaySub = trSub.length > 96 ? (trSub.slice(0, 95) + "…") : trSub;
        var trTitle = evTr(r.title);
        var showSub = !!(displaySub && displaySub !== trTitle && displaySub.indexOf(trTitle) !== 0);
        var auditQ = (auditState.q || "").trim();
        var titleSpan = mk("span", { className: "aud-summary-title" });
        safeHighlightText(titleSpan, r.title, auditQ, "terms");
        if (r._repeatCount && r._repeatCount > 1) {
          titleSpan.appendChild(mk("span", {
            className: "aud-repeat-pill",
            text: "×" + r._repeatCount + "회",
            "data-ut-title": "반복 주기 관측 요약",
            "data-ut-val": r._repeatCount + "건 묶음",
            "data-ut-body": "동일한 주기적 제어 루프 관측·평가 이벤트 " + r._repeatCount + "건(#" + r._repeatOldestSeq + " ~ #" + r._repeatLatestSeq + ")을 최신 1건으로 접어 표시했습니다. 상단 '반복 관측 접기'를 해제하면 전체 원장 행을 볼 수 있습니다.",
            "data-ut-tone": "neutral"
          }));
        }
        var sumChildren = [titleSpan];
        if (showSub) {
          var subSpan = mk("span", {
            className: "aud-summary-sub",
            "data-ut-tip": displaySub !== trSub ? trSub : null
          });
          safeHighlightText(subSpan, displaySub, auditQ, "terms");
          sumChildren.push(subSpan);
        }
        var actorSpan = mk("span", { className: "aud-actor-name" });
        safeHighlightText(actorSpan, r.actor, auditQ, "terms");
        var targetSpan = mk("span");
        safeHighlightText(targetSpan, targetDisplay, auditQ, "terms");
        var tr = mk("tr", {
          className: "aud-row" + (active ? " is-selected fdai-row-focused" : ""),
          tabIndex: 0,
          role: "button",
          "data-fdai-nav-row": "1",
          "data-audit-seq": r.seq,
          "data-item-id": "audit:" + r.seq,
          "aria-selected": String(active),
          "aria-pressed": String(active)
        }, [
          mk("td", {
            className: "aud-time-cell",
            "data-ut-title": "기록 시각 (" + activeTzLabel + ")",
            "data-ut-val": rowClock,
            "data-ut-body": rowFullTime + " · " + r.actorRole,
            "data-ut-tone": "neutral"
          }, [makeRelTimeEl(r.time, rowClock)]),
          mk("td", null, [
            mk("div", { className: "aud-actor-cell" }, [
              avatar,
              actorSpan
            ])
          ]),
          mk("td", null, [mk("div", { className: "aud-summary-cell" }, sumChildren)]),
          mk("td", null, [
            mk("span", {
              className: "aud-res-chip",
              "data-ut-title": "대상 리소스",
              "data-ut-val": targetDisplay,
              "data-ut-body": r.targetRef || r.target || targetDisplay,
              "data-ut-tone": "neutral"
            }, [
              mk("img", { src: safeAssetSrc(r.targetIcon || "/azure-icons/monitor.svg"), alt: "", "aria-hidden": "true" }),
              targetSpan
            ])
          ]),
          mk("td", null, [mk("span", { className: "aud-auth-pill", text: r.mode })]),
          mk("td", null, [makeStatusInlineEl(r.tone, r.status)])
        ]);
        frag.appendChild(tr);
      });
      tbody.replaceChildren(frag);
      if (evColPickerInstances.evAuditTable && typeof evColPickerInstances.evAuditTable.apply === "function") {
        evColPickerInstances.evAuditTable.apply();
      }
      if (window.fdaiTableNav && typeof window.fdaiTableNav.refresh === "function") {
        try { window.fdaiTableNav.refresh(document.getElementById("evAuditTable")); } catch (_e) { window.__fdaiReportDiag?.("evidence", _e); }
      }

      var selected = rawList.find(function (r) { return r.seq === auditState.selectedSeq; }) || list[0];
      renderAuditDetail(selected);
    }

    (function bindAuditTableDelegation() {
      var tbody = document.getElementById("evAuditTbody");
      if (!tbody || tbody.dataset.delegated) return;
      tbody.dataset.delegated = "1";
      function focusAndSyncRow(targetTr) {
        if (!targetTr) return;
        Array.prototype.forEach.call(tbody.querySelectorAll("tr.aud-row[data-fdai-nav-row]"), function (rowEl) {
          rowEl.classList.toggle("fdai-row-focused", rowEl === targetTr);
        });
        targetTr.focus();
        var seq = Number(targetTr.getAttribute("data-audit-seq"));
        if (Number.isFinite(seq)) {
          auditState.selectedSeq = seq;
          var rec = AUDIT_RECORDS.find(function (r) { return r.seq === seq; });
          if (rec) {
            renderAuditDetail(rec);
            announceEvidenceLive("감사 기록 #" + rec.seq + " · " + rec.title);
          }
        }
      }
      function activateRow(tr) {
        if (!tr) return;
        var seq = Number(tr.getAttribute("data-audit-seq"));
        if (!Number.isFinite(seq)) return;
        auditState.selectedSeq = seq;
        clearEvidenceDeepLinkDismissed("audit", "audit:" + seq);
        setAuditDrawerOpen(true);
        setUrlSelectedItem("audit:" + seq);
        renderAuditList();
      }
      tbody.addEventListener("click", function (ev) {
        var tr = ev.target && ev.target.closest ? ev.target.closest("tr.aud-row[data-audit-seq]") : null;
        if (tr) activateRow(tr);
      });
      tbody.addEventListener("keydown", function (ev) {
        var tr = ev.target && ev.target.closest ? ev.target.closest("tr.aud-row[data-audit-seq]") : null;
        if (!tr) return;
        if (ev.key === "Enter" || ev.key === " ") {
          ev.preventDefault();
          activateRow(tr);
          return;
        }
        var isNext = ev.key === "ArrowDown" || ev.key === "j" || ev.key === "J";
        var isPrev = ev.key === "ArrowUp" || ev.key === "k" || ev.key === "K";
        if (isNext || isPrev || ev.key === "Home" || ev.key === "End") {
          var rows = Array.prototype.slice.call(tbody.querySelectorAll("tr.aud-row[data-audit-seq]"));
          var idx = rows.indexOf(tr);
          if (idx === -1 || !rows.length) return;
          var nextIdx = idx;
          if (isNext) nextIdx = Math.min(rows.length - 1, idx + 1);
          else if (isPrev) nextIdx = Math.max(0, idx - 1);
          else if (ev.key === "Home") nextIdx = 0;
          else if (ev.key === "End") nextIdx = rows.length - 1;
          if (nextIdx !== idx) {
            ev.preventDefault();
            focusAndSyncRow(rows[nextIdx]);
          }
        }
      });

      var auditThead = document.querySelector("#evAuditTable thead");
      if (auditThead && !auditThead.dataset.sortBound) {
        auditThead.dataset.sortBound = "1";
        function toggleAuditSort(th) {
          var key = th.getAttribute("data-sort-key");
          if (!key) return;
          if (auditState.sortKey === key) {
            auditState.sortDir = auditState.sortDir === "asc" ? "desc" : "asc";
          } else {
            auditState.sortKey = key;
            auditState.sortDir = key === "time" ? "desc" : "asc";
          }
          auditThead.querySelectorAll("th[data-sort-key]").forEach(function (h) {
            h.setAttribute("aria-sort", h === th ? (auditState.sortDir === "asc" ? "ascending" : "descending") : "none");
          });
          renderAuditList();
        }
        auditThead.addEventListener("click", function (ev) {
          var th = ev.target && ev.target.closest ? ev.target.closest("th[data-sort-key]") : null;
          if (th) toggleAuditSort(th);
        });
        auditThead.addEventListener("keydown", function (ev) {
          if (ev.key !== "Enter" && ev.key !== " ") return;
          var th = ev.target && ev.target.closest ? ev.target.closest("th[data-sort-key]") : null;
          if (th) {
            ev.preventDefault();
            toggleAuditSort(th);
          }
        });
      }
    })();

