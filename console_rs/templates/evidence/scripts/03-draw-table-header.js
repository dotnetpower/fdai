// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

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
          var aLines = wrapCanvasLines(ctx, "권장 사항  " + fmtInlineNumbersKo(bs.recommendation || ""), rightColW);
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
          var decided = pr.code_security_decisions || {};
          if (decided.accepted || decided.false_positive || decided.fixed) {
            ctx.fillStyle = BRAND.muted;
            ctx.font = "500 12.5px " + FONT_SANS;
            ctx.fillText(
              "위 건수와 따로 센 항목: 위험 수용 " + fmtNum(decided.accepted || 0) + "건, 오탐 " + fmtNum(decided.false_positive || 0) + "건, 조치 확인 " + fmtNum(decided.fixed || 0) + "건",
              M,
              y
            );
            y += 30;
          }
          var leftOut = pr.code_security_left_out;
          if (leftOut && (leftOut.places || leftOut.not_stored)) {
            ctx.fillStyle = BRAND.muted;
            ctx.font = "500 12.5px " + FONT_SANS;
            ctx.fillText(
              "이 목록에 담지 못한 점검: 이미지·저장소 " + fmtNum(leftOut.places || 0) + "곳(취약점 " + fmtNum(leftOut.findings || 0) + "건), 저장하지 못한 취약점 " + fmtNum(leftOut.not_stored || 0) + "건",
              M,
              y
            );
            y += 30;
          }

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
          "관측 커버리지 · FDAI 에이전트 15종 활동",
          winLabel + " 실측 기준",
          160,
          "상태 전이 수집 완전성과 FDAI 에이전트 15종의 기간 내 운영 이력 처리 분포를 기록합니다."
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
          drawSubTitle("2) FDAI 에이전트 15종 기간별 처리 활동", fmtNum(agAct.length) + "개 주체 활성");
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
        var key = [r.title || "", r.actor || "", r.targetText || "", r.statusText || "", r.mode || ""].join("\u001f");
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
          var hay = ("#" + r.seq + " " + r.title + " " + (r.targetText || "") + " " + (r.statusText || "") + " " + r.sub + " " + r.action + " " + r.actor + " " + r.actorRole + " " + r.target + " " + (r.targetLabel || "") + " " + (r.targetRef || "") + " " + r.corr + " " + r.mode + " " + r.status + " " + r.entryHash + " " + r.summaryNote).toLowerCase();
          if (hay.indexOf(q) === -1) return false;
        }
        return true;
      });
      var key = auditState.sortKey || "time";
      var dir = auditState.sortDir === "asc" ? 1 : -1;
      rows.sort(function (a, b) {
        if (key === "time") return (Number(a.seq || 0) - Number(b.seq || 0)) * dir;
        var va = String(a[key] || "");
        var vb = String(b[key] || "");
        var cmp = va.localeCompare(vb, "ko");
        return cmp !== 0 ? cmp * dir : (Number(b.seq || 0) - Number(a.seq || 0));
      });
      return rows;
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
          mk("span", { text: isMeasured ? evTx("아직 기록이 없습니다", "There are no records yet") : livePanelStatus.audit === "loading" ? evTx("불러오는 중", "Loading") : evTx("비율을 확인할 수 없습니다", "The shares are unknown") })
        );
        return;
      }
      track.className = "ev-audit-ratio-track";
      var total = counts.total;
      var segs = [
        { label: "점검 · 감지", val: Math.max(0, counts.observe || 0), color: "var(--sig-auto)", tone: "auto", sym: "●" },
        { label: "승인 · 차단", val: Math.max(0, counts.approval || 0), color: "var(--sig-human)", tone: "human", sym: "▲" },
        { label: "조치 · 되돌리기", val: Math.max(0, counts.action || 0), color: "var(--sig-live)", tone: "live", sym: "✓" }
      ];
      var frag = document.createDocumentFragment();
      var legItems = mk("div", { className: "ev-wf-legend-items" });
      segs.forEach(function (s) {
        // A small share must not read as none, nor a large one as all of it.
        var share = (s.val / total) * 100;
        var pct = s.val > 0 && share < 1 ? "<1" : s.val < total && share > 99 ? ">99" : String(Math.round(share));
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
          evTr(s.label) + " " + fmtNum(s.val) + " (" + pct + "%)"
        ]));
      });
      track.replaceChildren(frag);
      legend.replaceChildren(legItems);
    }

    var lastAuditVerifiedAt = "";

    function renderAuditActiveFiltersBar(resultCount) {
      var bar = document.getElementById("evAuditActiveFilters");
      if (!bar) return;
      var chips = [];
      if (auditState.q && auditState.q.trim()) chips.push(evTx("검색: ", "Search: ") + auditState.q.trim());
      var CAT = { approval: "승인 · 차단", action: "조치 · 되돌리기", observe: "점검 · 감지", shadow: "감시 전용" };
      var SEV = { critical: "긴급 · 차단", attention: "승인 · 주의", normal: "일반 · 기록" };
      if (auditState.cat && auditState.cat !== "all") chips.push(evTr(CAT[auditState.cat] || auditState.cat));
      if (auditState.win && auditState.win !== "all") chips.push(evTr(windowLabelKo(auditState.win)));
      if (auditState.mode && auditState.mode !== "all") chips.push(evTr(auditState.mode));
      if (auditState.agent && auditState.agent !== "all") chips.push(auditState.agent);
      if (auditState.sev && auditState.sev !== "all") chips.push(evTr(SEV[auditState.sev] || auditState.sev));
      if (auditState.status) chips.push(evTx("상태: ", "State: ") + auditState.status);
      if (auditState.corr) chips.push(evTx("이어진 기록만", "Related records only"));
      if (chips.length === 0) {
        bar.hidden = true;
        bar.replaceChildren();
        return;
      }
      bar.hidden = false;
      var chipWrap = mk("div", { className: "ev-active-filters-chips" }, [
        mk("span", { text: "적용한 필터" })
      ].concat(chips.map(function (lbl) {
        return mk("span", { className: "ev-active-filter-chip", text: lbl });
      })));
      var resetAllBtn = mk("button", {
        type: "button",
        className: "cs-btn cs-btn-sm",
        id: "evAuditResetAllChips",
        "data-action-surface": "none",
        text: "모두 해제",
        onClick: function () {
          resetAuditFilters(false);
          announceEvidenceLive("모든 감사 필터를 초기화했습니다.");
        }
      });
      bar.replaceChildren(chipWrap, resetAllBtn);
      announceEvidenceLive("운영 이력 필터 적용 결과 " + fmtNum(resultCount) + "건");
    }

    function auditStateRow(kind, opts) {
      var parts = window.FdaiParts;
      var box = parts ? parts.state(kind, opts) : mk("p", { text: opts.title });
      if (parts && opts.onReset) box.appendChild(parts.button({ label: evTx("필터 초기화", "Clear filters"), onClick: opts.onReset }));
      return mk("tr", null, [mk("td", { colspan: "6" }, [box])]);
    }
    /** Day heading of the list, in the chosen time zone. */
    function auditDayText(iso) {
      var tz = getActiveEvidenceTz() === "UTC" ? "UTC" : "Asia/Seoul";
      return new Date(iso).toLocaleDateString(evTx("ko-KR", "en-US"), { timeZone: tz, year: "numeric", month: "long", day: "numeric", weekday: "short" });
    }
    function auditLoadingRows() {
      return window.FdaiParts ? window.FdaiParts.loading(6) : mk("span", { text: "불러오는 중" });
    }
    /** The icon of the resource type. The recorded icon is the same picture for every unknown type. */
    function auditTargetIcon(r) {
      var type = (String(r.targetRef || "").match(/\/providers\/([^/]+\/[^/]+)\//i) || [])[1] || "";
      return (type && typeof window.fdaiResolveAzureIcon === "function" && window.fdaiResolveAzureIcon(type, "", r.targetRef)) || r.targetIcon || "/azure-icons/resource-graph.svg";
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
        countEl.textContent = evTx("불러오는 중", "Loading");
        tbody.replaceChildren(
          mk("tr", null, [
            mk("td", { colspan: "6", style: { padding: "20px" } }, [
              auditLoadingRows()
            ])
          ])
        );
        return;
      }
      setPanelBusy("audit", false);
      if (livePanelStatus.audit === "not-measured") {
        countEl.textContent = "";
        document.getElementById("evAuditLeadText").textContent = "실시간 운영 이력에 연결할 수 없습니다";
        document.getElementById("evAuditChainBadge").hidden = true;
        tbody.replaceChildren(auditStateRow("error", {
          title: evTx("기록을 불러오지 못했습니다", "The records could not be loaded"),
          text: evTx("FDAI 서버에 연결할 수 없습니다. 기록이 사라진 것은 아닙니다. 잠시 후 다시 시도해 주세요.", "FDAI cannot be reached. The records are not lost. Please try again in a moment."),
          onRetry: function () { hydrateEvidencePanel("audit"); }
        }));
        return;
      }
      var matching = typeof auditLiveMeta.matchingCount === "number" ? auditLiveMeta.matchingCount : null;
      countEl.textContent = [
        matching === null ? "" : auditAgentIsLocal() ? evTx("불러온 " + fmtNum(AUDIT_RECORDS.length) + "건 중 " + fmtNum(rawList.length) + "건", fmtNum(rawList.length) + " of " + fmtNum(AUDIT_RECORDS.length) + " loaded") : evTx(fmtNum(matching) + "건 중 최신 " + fmtNum(rawList.length) + "건", "Newest " + fmtNum(rawList.length) + " of " + fmtNum(matching)),
        foldedCount > 0 ? evTx("같은 기록 " + fmtNum(foldedCount) + "건은 묶어서 표시", fmtNum(foldedCount) + " repeats are grouped") : ""
      ].filter(Boolean).join(" · ");
      document.getElementById("evAuditLeadText").textContent = list.length > 0 ? (list[0].title + " (" + list[0].statusText + ")") : evTx("조건에 맞는 기록이 없습니다", "No record matches");
      document.getElementById("evAuditLeadMeta").textContent = countEl.textContent;
      var chainBadgeEl = document.getElementById("evAuditChainBadge");
      if (chainBadgeEl) {
        chainBadgeEl.hidden = !liveBridgeState.integrityAlert;
        if (liveBridgeState.integrityAlert) setBadge(chainBadgeEl, "sec", evTx("기록 변경 의심", "Records may have changed"));
      }
      if (list.length === 0) {
        var filtered = activeAuditFilterCount() > 0;
        tbody.replaceChildren(auditStateRow("empty", filtered ? {
          title: evTx("조건에 맞는 기록이 없습니다", "No record matches"),
          text: evTx("검색어나 필터를 바꿔 보세요.", "Try other words or filters."),
          onReset: function () { resetAuditFilters(false); }
        } : {
          title: evTx("아직 기록이 없습니다", "There are no records yet"),
          text: evTx("FDAI가 점검을 시작하면 여기에 기록이 쌓입니다.", "Records appear here once FDAI starts its checks."),
          onRetry: function () { fetchLiveAudit({ append: false }); }
        }));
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
          ? auditDayText(r.time)
          : r.dateGroup;
        if (showDateGroups && rowDateGroup !== lastGroup) {
          lastGroup = rowDateGroup;
          frag.appendChild(mk("tr", { className: "aud-date-row" }, [mk("td", { colspan: "6", text: rowDateGroup })]));
        }
        var rowClock = (r.time && parseIsoDateSafe(r.time)) ? evClock(r.time) : r.shortTime;
        var rowFullTime = safeFormatTimezone(r.time, "full");
        var active = (r.seq === auditState.selectedSeq || !!r._containsSelectedSeq) && auditState.drawerOpen;
        var avatar = r.agentIcon
          ? mk("img", { className: "aud-actor-avatar", src: safeAssetSrc(r.agentIcon), alt: "", "aria-hidden": "true" })
          : mk("span", { className: "aud-actor-avatar", "aria-hidden": "true", text: r.actorInitial || "운" });
        var targetDisplay = r.targetText || "";
        var auditQ = (auditState.q || "").trim();
        var titleSpan = mk("span", { className: "aud-summary-title" });
        safeHighlightText(titleSpan, r.title, auditQ, "terms");
        if (r._repeatCount && r._repeatCount > 1) {
          titleSpan.appendChild(mk("span", {
            className: "aud-repeat-pill",
            text: evTx("같은 기록 " + r._repeatCount + "건", r._repeatCount + " times"),
            "data-ut-title": evTx("묶은 기록", "Grouped records"),
            "data-ut-body": evTx("#" + r._repeatOldestSeq + "부터 #" + r._repeatLatestSeq + "까지 같은 내용입니다. '반복 기록 묶기'를 끄면 모두 볼 수 있습니다.", "#" + r._repeatOldestSeq + " to #" + r._repeatLatestSeq + " say the same. Turn off 'Group repeats' to see them all.")
          }));
        }
        var sumChildren = [titleSpan];
        if (r.summaryNote && r.summaryNote !== r.title) {
          var subSpan = mk("span", { className: "aud-summary-sub" });
          safeHighlightText(subSpan, r.summaryNote, auditQ, "terms");
          sumChildren.push(subSpan);
        }
        var actorSpan = mk("span", { className: "aud-actor-name", title: r.byPerson ? r.actor : "" });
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
          mk("td", { className: "aud-time-cell", title: safeFormatTimezone(r.time, "full") }, [mk("time", { dateTime: r.time, text: rowClock })]),
          mk("td", null, [mk("div", { className: "aud-summary-cell" }, sumChildren)]),
          mk("td", { className: "aud-target-cell" }, targetDisplay ? [
            mk("span", { className: "fp-res" }, [
              /\/providers\//i.test(r.targetRef || "") ? mk("img", { src: safeAssetSrc(auditTargetIcon(r)), alt: "", "aria-hidden": "true" }) : null,
              targetSpan
            ].filter(Boolean))
          ] : []),
          mk("td", { className: "aud-agent-cell" }, [mk("div", { className: "aud-actor-cell" }, [avatar, actorSpan])]),
          mk("td", { className: "aud-mode-cell", text: r.mode }),
          mk("td", { className: "aud-status-cell" }, [mk("span", { className: "fp-badge tone-" + (r.tone === "auto" ? "neutral" : r.tone), text: r.statusText })])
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
        setAuditDrawerOpen(true, { trigger: tr });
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

