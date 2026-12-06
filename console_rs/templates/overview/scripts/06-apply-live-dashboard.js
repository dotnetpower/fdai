      function applyLiveDashboard(data) {
        liveDashData = data;
        const sec = document.querySelector('.panel-view[data-panel-id="dashboard"]');
        if (!sec) return;
        const subOpts = Array.isArray(data.subscriptions) ? data.subscriptions : [];
        const scopeOpts = Array.isArray(data.scope_options) ? data.scope_options : [];
        if (globalSub) {
          const liveSubPairs = [["all", "스코프: 전체 실측"]];
          const seenIds = new Set(["all"]);
          subOpts.forEach((sub) => {
            if (sub && sub.id && !seenIds.has(sub.id)) {
              seenIds.add(sub.id);
              liveSubPairs.push([sub.id, `구독: ${sub.label || sub.id}`]);
            }
          });
          scopeOpts.forEach((opt) => {
            if (opt && opt.id && !seenIds.has(opt.id)) {
              seenIds.add(opt.id);
              liveSubPairs.push([opt.id, `리소스 그룹: ${opt.id} (${fmtNum(opt.count)})`]);
            }
          });
          if (resState.sub && resState.sub !== "all" && !seenIds.has(resState.sub)) {
            liveSubPairs.push([resState.sub, `스코프: ${resState.sub}`]);
          }
          restoreSelectOptions(globalSub, liveSubPairs, resState.sub);
        }
        const cards = sec.querySelectorAll(".kpi-grid > .kpi-card");
        const evCount = data.posture && typeof data.posture.event_count === "number" ? data.posture.event_count : null;
        const shadow = data.posture && typeof data.posture.shadow_share === "number" ? data.posture.shadow_share : null;
        const enforce = data.posture && typeof data.posture.enforce_share === "number" ? data.posture.enforce_share : null;
        const policyEsc = data.posture && typeof data.posture.policy_escape_count === "number" ? data.posture.policy_escape_count : 0;
        const obsRes = typeof data.observed_resources === "number" ? data.observed_resources : null;
        const azRes = typeof data.azure_resources === "number" ? data.azure_resources : null;
        const failedRes = typeof data.failed_resources === "number" ? data.failed_resources : null;
        const stoppedRes = typeof data.stopped_resources === "number" ? data.stopped_resources : null;
        const unobsRes = typeof data.unobserved_resources === "number" ? data.unobserved_resources : null;
        const covPct = typeof data.coverage_pct === "number" ? data.coverage_pct : null;
        const rulesCnt = typeof data.active_rules_count === "number" ? data.active_rules_count : null;
        const sig = data.signals || {};
        const obsArr = Array.isArray(data.recent_observations) ? data.recent_observations : [];
        const inc = typeof sig.active_incidents === "number" ? sig.active_incidents : null;
        const hilRaw = typeof sig.hil_pending === "number" ? sig.hil_pending : null;
        const hilFromTotals = (typeof sig.hil_requested_total === "number" && sig.hil_requested_total > 0)
          ? Math.max(0, sig.hil_requested_total - (typeof sig.hil_timeout_total === "number" ? sig.hil_timeout_total : 0))
          : null;
        const hil = (hilRaw !== null && hilRaw > 0)
          ? hilRaw
          : (hilFromTotals !== null && hilFromTotals > 0 ? hilFromTotals : hilRaw);
        const baseViol = typeof sig.baseline_violated === "number" ? sig.baseline_violated : null;

        if (cards[0]) {
          const valEl = cards[0].querySelector('[data-ov-kpi="resources"]');
          if (valEl) valEl.textContent = obsRes !== null ? `${obsRes.toLocaleString()}개` : "미측정";
          setBadgeWithDot(
            cards[0].querySelector(".cs-badge"),
            covPct !== null ? "cs-badge tone-live" : "cs-badge",
            covPct !== null ? `커버리지 ${covPct.toFixed(1)}%` : "커버리지 미측정"
          );
          const foots = cards[0].querySelectorAll(".kpi-foot span");
          if (foots[0]) foots[0].textContent = azRes !== null ? `Azure 리소스 ${azRes.toLocaleString()}개` : "Azure 리소스 미측정";
          const resBreakdownParts = [];
          if (failedRes !== null && failedRes > 0) resBreakdownParts.push(`실패 ${failedRes.toLocaleString()}`);
          if (stoppedRes !== null && stoppedRes > 0) resBreakdownParts.push(`중지 ${stoppedRes.toLocaleString()}`);
          if (unobsRes !== null) resBreakdownParts.push(`미수집 ${unobsRes.toLocaleString()}`);
          if (foots[1]) foots[1].textContent = resBreakdownParts.length ? resBreakdownParts.join(" · ") : "미수집 분리";
          setDrawerAttrs(cards[0], {
            title: "관측 중인 Azure 리소스 현황",
            badge: covPct !== null ? `커버리지 ${covPct.toFixed(1)}%` : "실측 연동",
            tone: (failedRes !== null && failedRes > 0) ? "sre" : (covPct !== null ? "live" : "neutral"),
            meta: "전체 현황 · 실측 인벤토리 원장",
            facts: ovFormatKv([
              ["전체 온톨로지 리소스", obsRes !== null ? `${obsRes.toLocaleString()}개` : "미측정"],
              ["Azure 리소스", azRes !== null ? `${azRes.toLocaleString()}개` : "미측정"],
              ["관측 커버리지", fmtPct(covPct)],
              ["실패 · 중지 · 미수집", `실패 ${failedRes !== null ? failedRes.toLocaleString() + "건" : "미측정"} · 중지 ${stoppedRes !== null ? stoppedRes.toLocaleString() + "건" : "미측정"} · 미수집 ${unobsRes !== null ? unobsRes.toLocaleString() + "건" : "미측정"}`],
            ]),
            tech: ovFormatKv([
              ["항목 식별자", "kpi:resources"],
              ["출처 원장", ovHumanize.tableName("ontology_resource")],
              ["적용 스코프", resState.sub || "all"],
            ]),
            body: "운영 온톨로지 원장에 기록된 실제 Azure 리소스 및 관측 커버리지 현황입니다. 프로비저닝 실패, 중지/비활성, 상태 미수집 리소스를 정직하게 구분해 표시합니다.",
            itemId: "kpi:resources",
            href: (failedRes !== null && failedRes > 0) ? "/overview/resources?status=failed" : ovBuildItemUrl("resources", ""),
            hrefLabel: (failedRes !== null && failedRes > 0) ? `실패 ${failedRes.toLocaleString()}건 바로 보기` : "리소스 현황 맵으로 이동",
          });
        }

        if (cards[1]) {
          const valEl = cards[1].querySelector('[data-ov-kpi="risks"]');
          if (valEl) valEl.textContent = inc !== null ? `${inc.toLocaleString()}건` : "미측정";
          const codeSecCnt = typeof sig.code_security_issues === "number" ? sig.code_security_issues : null;
          const obsAnalyzerCnt = obsArr.filter((o) => o && (o.assessed_by || o.deep_link_panel === "audit")).length;
          const analyzerCnt = (typeof sig.analyzer_findings_count === "number" && sig.analyzer_findings_count > 0)
            ? sig.analyzer_findings_count
            : (obsAnalyzerCnt > 0 ? obsAnalyzerCnt : (typeof sig.analyzer_findings_count === "number" ? sig.analyzer_findings_count : null));
          if (baseViol !== null) {
            setBadgeWithDot(cards[1].querySelector(".cs-badge"), "cs-badge tone-sre", `기준선 위반 ${baseViol.toLocaleString()}건`);
          } else if (codeSecCnt !== null || analyzerCnt !== null) {
            setBadgeWithDot(cards[1].querySelector(".cs-badge"), "cs-badge tone-sre", `분석 ${fmtNum(analyzerCnt)} · 보안 ${fmtNum(codeSecCnt)}건`);
          } else {
            setBadgeWithDot(cards[1].querySelector(".cs-badge"), "cs-badge", "실측 대기");
          }
          const foots = cards[1].querySelectorAll(".kpi-foot span");
          if (foots[0]) foots[0].textContent = inc !== null ? `진행 장애 ${inc.toLocaleString()}건` : "장애 미측정";
          if (foots[1]) {
            foots[1].textContent = baseViol !== null
              ? `규칙 위반 ${baseViol.toLocaleString()}건`
              : (codeSecCnt !== null ? `보안 이슈 ${codeSecCnt.toLocaleString()}건 · 분석 ${fmtNum(analyzerCnt)}건` : "예측 데이터 대기");
          }
          setDrawerAttrs(cards[1], {
            title: "감지된 운영 · 보안 리스크 현황",
            badge: inc && inc > 0 ? `진행 장애 ${inc.toLocaleString()}건` : "리스크 추적 중",
            tone: "sre",
            meta: "전체 현황 · 장애 및 보안 분석 기록",
            facts: ovFormatKv([
              ["진행 중 장애", `${fmtNum(inc)}건`],
              ["누적 장애 기록", `${fmtNum(sig.total_incidents)}건`],
              [baseViol !== null ? "기준선 규칙 위반" : "코드 보안 이슈", `${fmtNum(baseViol !== null ? baseViol : codeSecCnt)}건`],
              ["자동 분석기 감지", `${fmtNum(analyzerCnt)}건`],
              ["안전 정책 위반", `${policyEsc}건`],
            ]),
            tech: ovFormatKv([
              ["항목 식별자", "kpi:risks"],
              ["출처 기록", "장애 운영 기록 · 운영 상태 저장소"],
              ["예측 시계열 상태", "not-measured"],
            ]),
            body: "실제 운영 장애, 보안 스캔 결과 및 분석기 감지 기록을 통합 집계한 리스크 현황입니다. 예측 데이터가 없는 미래 구간은 미측정으로 분리 표시합니다.",
            itemId: "kpi:risks",
            href: ovBuildItemUrl("incidents", ""),
            hrefLabel: "장애 대응 화면 열기 →",
          });
        }

        if (cards[2]) {
          const valEl = cards[2].querySelector('[data-ov-kpi="human"]');
          if (valEl) valEl.textContent = hil !== null ? `${hil.toLocaleString()}건` : "미측정";
          const autoCnt = data.routing && data.routing.by_outcome && typeof data.routing.by_outcome.auto === "number" ? data.routing.by_outcome.auto : null;
          setBadgeWithDot(
            cards[2].querySelector(".cs-badge"),
            hil !== null ? "cs-badge tone-human" : "cs-badge",
            typeof sig.hil_requested_total === "number" ? `요청 ${sig.hil_requested_total.toLocaleString()}건` : (hil !== null ? `대기 ${hil.toLocaleString()}건` : "미측정")
          );
          const foots = cards[2].querySelectorAll(".kpi-foot span");
          if (foots[0]) foots[0].textContent = hil !== null ? `대기 ${hil.toLocaleString()} · 만료 ${fmtNum(sig.hil_timeout_total)}` : "승인 대기 미측정";
          if (foots[1]) foots[1].textContent = autoCnt !== null ? `자동 준수 ${autoCnt.toLocaleString()}건` : "자동 준수 미측정";
          setDrawerAttrs(cards[2], {
            title: "사람 확인 · 승인 대기 현황",
            badge: hil !== null ? `대기 ${hil.toLocaleString()}건` : "미측정",
            tone: "human",
            meta: "전체 현황 · 승인 워크플로 원장",
            facts: ovFormatKv([
              ["승인 대기 추정", `${fmtNum(hil)}건`],
              ["누적 승인 요청", `${fmtNum(sig.hil_requested_total)}건`],
              ["응답 시간 만료", `${fmtNum(sig.hil_timeout_total)}건`],
              ["자동 준수 처리", `${fmtNum(autoCnt)}건`],
            ]),
            tech: ovFormatKv([
              ["항목 식별자", "kpi:human"],
              ["출처 원장", "운영 이력 (승인 요청 · 만료 이력)"],
            ]),
            body: "위험 관문을 통과하기 위해 운영자의 명시적 승인이 필요한 요청 현황입니다. 승인 대기 건수는 누적 요청과 시간 만료 기록을 대조해 산출합니다.",
            itemId: "kpi:human",
            href: ovBuildItemUrl("hil-queue", ""),
            hrefLabel: "승인 대기열 열기 →",
          });
        }

        if (cards[3]) {
          const valEl = cards[3].querySelector(".kpi-val");
          if (valEl) {
            valEl.textContent = evCount === null ? "미측정" : (policyEsc === 0 ? "정상 유지" : `위반 ${policyEsc}건`);
          }
          setBadgeWithDot(
            cards[3].querySelector(".cs-badge"),
            evCount === null ? "cs-badge" : (policyEsc === 0 ? "cs-badge tone-live" : "cs-badge tone-sec"),
            evCount === null ? "미측정" : `정책 위반 ${policyEsc}건`
          );
          const foots = cards[3].querySelectorAll(".kpi-foot span");
          if (foots[0]) {
            foots[0].textContent = shadow !== null
              ? `관찰 ${(shadow * 100).toFixed(0)}% · 실행 ${((enforce || 0) * 100).toFixed(0)}%`
              : "자율성 모드 미측정";
          }
          if (foots[1]) {
            foots[1].textContent = evCount !== null
              ? `규칙 ${fmtNum(rulesCnt)}개 · 감사 ${evCount.toLocaleString()}건`
              : "운영 이력 미측정";
          }
          setDrawerAttrs(cards[3], {
            title: "운영 거버넌스 · 안전 통제 현황",
            badge: policyEsc === 0 ? "정책 위반 0건" : `정책 위반 ${policyEsc}건`,
            tone: policyEsc === 0 ? "live" : "sec",
            meta: "전체 현황 · 운영 이력 검증",
            facts: ovFormatKv([
              ["누적 감사 이벤트", `${fmtNum(evCount)}건`],
              ["안전 정책 위반", `${policyEsc}건 (허용치 0건)`],
              ["활성 운영 규칙", `${fmtNum(rulesCnt)}개`],
              ["관찰 모드 (Shadow)", shadow !== null ? `${(shadow * 100).toFixed(1)}%` : "미측정"],
              ["실행 모드 (Enforce)", enforce !== null ? `${(enforce * 100).toFixed(1)}%` : "미측정"],
            ]),
            tech: ovFormatKv([
              ["항목 식별자", "kpi:governance"],
              ["출처 원장", "운영 이력 · 온톨로지 리소스 원장"],
            ]),
            body: "운영 이력에 기록된 실제 관찰·실행 모드 비율과 안전 정책 위반 0건 불변식을 대조한 거버넌스 상태입니다.",
            itemId: "kpi:governance",
            href: ovBuildItemUrl("control-assurance", ""),
            hrefLabel: "안전 통제 현황 보기 →",
          });
        }

        renderLiveDashboardSparks(cards, data);

        // Keep Live timeline continuously sliding at NOW by default; only switch to last-recorded when user explicitly pins archive
        if (dashTimelineUserChoice === null) {
          dashTimelineMode = (typeof ovScatterGl !== "undefined" && ovScatterGl && ovScatterGl.getStats().userPinnedArchive)
            ? "last-recorded"
            : "live";
        }

        updateDashboardChartSummary();

        // Hydrate live scatter SVG (strictly past..=NOW <= 640, honest not-measured future +5m)
        renderLiveDashboardScatter(data);

        // Hydrate stacked bar SVG from real PostgreSQL time_buckets (wide full-width 1080x224)
        const stackedSvg = sec.querySelector('[data-chart-view="stacked"] svg');
        const tBuckets = Array.isArray(data.time_buckets) ? data.time_buckets : [];
        if (stackedSvg) {
          const stackedSig = `st:${activeDashWindow}:${tBuckets.map((b) => `${b.label}:${b.total}:${b.human}`).join("|")}`;
          if (shouldRedrawSvg(stackedSvg, stackedSig)) {
          setSvgViewBox(stackedSvg, 1080, 224);
          if (tBuckets.length) {
            const maxTot = Math.max(...tBuckets.map((b) => Number(b.total || 0)), 10) * 1.15;
            const nB = tBuckets.length;
            const plotW = 976;
            const slotW = plotW / Math.max(nB, 1);
            const barW = Math.min(72, Math.max(32, Math.floor(slotW * 0.46)));
            const startX = 56;
            const baseY = 188;
            const scaleH = 148;
            const frag = document.createDocumentFragment();
            frag.appendChild(createSvgEl("line", { x1: 46, y1: baseY, x2: 1064, y2: baseY, stroke: "var(--cs-hairline)" }));
            frag.appendChild(createSvgEl("line", { x1: 46, y1: 114, x2: 1064, y2: 114, stroke: "var(--cs-hairline)", "stroke-dasharray": "3 3" }));
            frag.appendChild(createSvgEl("line", { x1: 46, y1: 40, x2: 1064, y2: 40, stroke: "var(--cs-hairline)", "stroke-dasharray": "3 3" }));
            const g = createSvgEl("g");
            const hPts = [];
            let peakIdx = -1;
            let peakVal = 0;
            tBuckets.forEach((b, idx) => {
              const tv = Number(b.total || (Number(b.auto || 0) + Number(b.sre || 0) + Number(b.sec || 0) + Number(b.human || 0)));
              if (tv > peakVal) { peakVal = tv; peakIdx = idx; }
            });
            const tickStep = nB > 8 ? Math.ceil(nB / 7) : 1;
            tBuckets.forEach((b, idx) => {
              const bLabel = b.bucket_at ? ovHumanize.localClock(b.bucket_at) : String(b.label || "");
              const cx = startX + slotW * idx + slotW / 2;
              const x = cx - barW / 2;
              const autoV = Number(b.auto || 0);
              const sreV = Number(b.sre || 0);
              const secV = Number(b.sec || 0);
              const humV = Number(b.human || 0);
              const totV = Number(b.total || (autoV + sreV + secV + humV));
              const hAuto = autoV > 0 ? Math.max(4, (autoV / maxTot) * scaleH) : 0;
              const hSre = sreV > 0 ? Math.max(4, (sreV / maxTot) * scaleH) : 0;
              const hSec = secV > 0 ? Math.max(4, (secV / maxTot) * scaleH) : 0;
              let curY = baseY;
              if (hAuto > 0) {
                curY -= hAuto;
                g.appendChild(createSvgEl("rect", {
                  class: "cs-ut-chart-bar",
                  x: x.toFixed(1), y: curY.toFixed(1), width: barW, height: hAuto.toFixed(1), rx: 3, fill: "var(--sig-auto)",
                  "data-ut-title": `${bLabel} · 자동·관측 처리`, "data-ut-val": `${autoV.toLocaleString()}건`, "data-ut-body": `구간 전체 ${totV.toLocaleString()}건 (자동 ${autoV} · SRE ${sreV} · 위험관문 ${secV} · 승인 ${humV})`, "data-ut-tone": "auto",
                }));
              }
              if (hSre > 0) {
                curY -= hSre;
                g.appendChild(createSvgEl("rect", {
                  class: "cs-ut-chart-bar",
                  x: x.toFixed(1), y: curY.toFixed(1), width: barW, height: hSre.toFixed(1), rx: 2, fill: "var(--sig-sre)",
                  "data-ut-title": `${bLabel} · SRE 이상·보류`, "data-ut-val": `${sreV.toLocaleString()}건`, "data-ut-body": `구간 전체 ${totV.toLocaleString()}건 중 SRE·보류 항목`, "data-ut-tone": "sre",
                }));
              }
              if (hSec > 0) {
                curY -= hSec;
                g.appendChild(createSvgEl("rect", {
                  class: "cs-ut-chart-bar",
                  x: x.toFixed(1), y: curY.toFixed(1), width: barW, height: hSec.toFixed(1), rx: 2, fill: "var(--sig-sec)",
                  "data-ut-title": `${bLabel} · 보안·위험 관문`, "data-ut-val": `${secV.toLocaleString()}건`, "data-ut-body": `구간 전체 ${totV.toLocaleString()}건 중 보안·위험 관문 항목`, "data-ut-tone": "sec",
                }));
              }
              // R063: Peak callout above highest bucket
              if (idx === peakIdx && peakVal > 0) {
                const pkTxt = createSvgEl("text", { x: cx.toFixed(1), y: Math.max(16, curY - 6).toFixed(1), "text-anchor": "middle", fill: "var(--cs-text)", "font-size": 12, "font-weight": "600" });
                pkTxt.textContent = `최고 ${peakVal.toLocaleString()}`;
                g.appendChild(pkTxt);
              }
              const isLatest = idx === nB - 1;
              if (idx === 0 || isLatest || idx % tickStep === 0) {
                const lbl = createSvgEl("text", {
                  x: cx.toFixed(1), y: 210, "text-anchor": "middle",
                  fill: isLatest ? "var(--cs-text)" : "var(--cs-text-soft)",
                  "font-size": 12,
                  ...(isLatest ? { "font-weight": "600" } : {}),
                });
                lbl.textContent = bLabel;
                g.appendChild(lbl);
              }
              const hy = baseY - Math.min(scaleH, Math.max(6, (humV / Math.max(1, maxTot * 0.05)) * 40));
              hPts.push({ x: cx, y: hy, v: humV, l: bLabel });
            });
            frag.appendChild(g);
            if (hPts.length > 1) {
              frag.appendChild(createSvgEl("polyline", {
                fill: "none", stroke: "var(--sig-human)", "stroke-width": "2.4", "stroke-linecap": "round", "stroke-linejoin": "round",
                points: hPts.map((p) => `${p.x.toFixed(1)},${p.y.toFixed(1)}`).join(" "),
              }));
            }
            attachSvgCrosshair(stackedSvg, { minX: 46, maxX: 1064, topY: 18, botY: baseY });
            hPts.forEach((p, idx) => {
              frag.appendChild(createSvgEl("circle", {
                cx: p.x.toFixed(1), cy: p.y.toFixed(1), r: idx === hPts.length - 1 ? "5" : "3.6", fill: "var(--sig-human)",
                "data-ut-title": `${p.l} · 담당자 승인 요청`, "data-ut-val": `${p.v.toLocaleString()}건`, "data-ut-tone": "human",
              }));
            });
            stackedSvg.replaceChildren(frag);
          } else {
            buildEmptySvgMessage(stackedSvg, 1080, 224, `선택 구간(${activeDashWindow}) 실측 버킷이 없습니다`, "다른 시간 범위를 선택해 기록을 확인해 보세요.");
          }
          }
        }

        // Hydrate domain breakdown bars from real PostgreSQL domain_breakdown
        const domainBars = sec.querySelector('[data-chart-view="domain"] .domain-bars');
        const domItems = Array.isArray(data.domain_breakdown) ? data.domain_breakdown : [];
        if (domainBars) {
          if (domItems.length) {
            const frag = document.createDocumentFragment();
            domItems.forEach((d) => {
              const tot = Number(d.total || 0);
              const row = createEl("div", "domain-bar-row");
              row.setAttribute("data-ut-title", d.label || d.key);
              row.setAttribute("data-ut-val", tot > 0 ? `${tot.toLocaleString()}건` : "0건 (관측 없음)");
              row.setAttribute(
                "data-ut-body",
                tot > 0
                  ? `준수 ${fmtNum(d.compliant)}건 (${d.auto_pct || 0}%) · 위반 ${fmtNum(d.violated)}건 (${d.sre_pct || 0}%) · 보류 ${fmtNum(d.abstained)}건 (${d.human_pct || 0}%)`
                  : "해당 영역에서 관측된 실측 이벤트가 없어 비율을 0%로 추정하지 않습니다."
              );
              row.setAttribute("data-ut-tone", d.tone || "live");

              row.appendChild(createEl("span", "", d.label || d.key));
              const track = createEl("div", "bar-track");
              if (tot > 0) {
                const sAuto = createEl("span");
                sAuto.style.width = `${Math.max(0, Number(d.auto_pct || 0))}%`;
                sAuto.style.background = "var(--sig-auto)";
                const sSre = createEl("span");
                sSre.style.width = `${Math.max(0, Number(d.sre_pct || 0))}%`;
                sSre.style.background = "var(--sig-sre)";
                const sHum = createEl("span");
                sHum.style.width = `${Math.max(0, Number(d.human_pct || 0))}%`;
                sHum.style.background = "var(--sig-human)";
                track.append(sAuto, sSre, sHum);
              }
              row.appendChild(track);
              row.appendChild(createEl("span", "cell-mono", tot > 0 ? tot.toLocaleString() : "0"));
              frag.appendChild(row);
            });
            domainBars.replaceChildren(frag);
          } else {
            const emptyBox = createEl("div", "ov-uncollected-box");
            const cp = createEl("div", "ov-uncollected-copy");
            cp.append(createEl("strong", "", "도메인별 실측 집계 데이터가 없습니다"), createEl("small", "", "Live 모드에서는 예제 도메인 분포를 표시하지 않습니다."));
            emptyBox.appendChild(cp);
            domainBars.replaceChildren(emptyBox);
          }
        }

        const obs = Array.isArray(data.recent_observations) ? data.recent_observations : [];
        const sigChips = sec.querySelectorAll(".signal-rail .signal-chip");
        function setSignalChip(btn, dotColor, label, opts) {
          if (!btn) return;
          btn.replaceChildren();
          const dot = createEl("span", "cs-dot");
          dot.style.background = dotColor;
          btn.appendChild(dot);
          btn.appendChild(document.createTextNode(label));
          setDrawerAttrs(btn, opts);
        }
        if (sigChips[0]) {
          if (hil !== null) {
            setSignalChip(sigChips[0], "var(--sig-human)", `승인 대기 ${hil.toLocaleString()}건`, {
              title: `담당자 승인 대기 ${hil.toLocaleString()}건`,
              badge: "사람 확인 필요",
              tone: "human",
              meta: "실측 승인 워크플로 집계",
              facts: ovFormatKv([
                ["대기 추정", `${hil.toLocaleString()}건`],
                ["누적 승인 요청", `${fmtNum(sig.hil_requested_total)}건`],
                ["응답 만료", `${fmtNum(sig.hil_timeout_total)}건`],
              ]),
              tech: ovFormatKv([
                ["항목 식별자", "signal:hil"],
                ["출처 원장", "운영 이력 (승인 요청 · 만료 이력)"],
              ]),
              body: `누적 승인 요청 ${fmtNum(sig.hil_requested_total)}건 중 ${hil.toLocaleString()}건이 운영자 확인을 기다리고 있습니다.`,
              itemId: "signal:hil",
              href: ovBuildItemUrl("hil-queue", ""),
              hrefLabel: "승인 대기열 열기 →",
            });
          } else {
            setSignalChip(sigChips[0], "var(--cs-text-soft)", "승인 대기: 미측정", {
              title: "담당자 승인 대기 (미측정)",
              badge: "미측정",
              tone: "neutral",
              meta: "Live 모드 · 미측정",
              facts: "상태|미측정",
              tech: "항목 식별자|signal:hil",
              body: "승인 대기열 실측 값이 확인되지 않아 예제 수치나 0으로 대체하지 않았습니다.",
              itemId: "signal:hil",
              href: ovBuildItemUrl("hil-queue", ""),
              hrefLabel: "승인 대기열 확인 →",
            });
          }
        }
        function formatObservationLabel(item) {
          if (!item) return "관측 대상";
          const rawTarget = String(item.target || item.id || "").trim();
          if (item.deep_link_panel === "incidents" || rawTarget.startsWith("corr-")) {
            const vertKo = item.raw_vertical === "resilience"
              ? "복원력"
              : (item.raw_vertical === "change_safety" || item.raw_vertical === "change-safety")
                ? "변경 안전"
                : (item.raw_vertical === "cost_governance" || item.raw_vertical === "cost-governance")
                  ? "비용 거버넌스"
                  : "운영";
            const sevKo = ovHumanize.severity(item.raw_severity || "medium");
            const numMatch = rawTarget.match(/(\d+)$/);
            const suffix = numMatch ? ` #${numMatch[1]}` : "";
            return `${vertKo} ${sevKo} 장애${suffix}`;
          }
          if (rawTarget.includes("vmss") || rawTarget.includes("aks-") || rawTarget.includes("rg-")) {
            return ovHumanize.shortResource(rawTarget);
          }
          return ovHumanize.resourceType(rawTarget);
        }

        if (sigChips[1]) {
          const topObs = obs[0] || null;
          const topName = topObs ? formatObservationLabel(topObs) : (inc !== null ? `진행 장애 ${inc.toLocaleString()}건` : "관측 대기");
          const topPanel = topObs ? (topObs.deep_link_panel || "incidents") : "incidents";
          const topItem = topObs ? (topObs.deep_link_item || topObs.id || "") : "";
          setSignalChip(
            sigChips[1],
            topObs || (inc && inc > 0) ? "var(--sig-sre)" : "var(--sig-live)",
            topObs ? `최근 감지 · ${topName}` : (inc !== null ? `진행 장애 ${inc.toLocaleString()}건` : "진행 장애: 미측정"),
            {
              title: topObs ? `${topName}: ${topObs.status || topObs.badge_label || "실측 관측"}` : "운영 장애 실측 현황",
              badge: topObs ? (topObs.badge_label || "실측 관측") : "장애",
              tone: topObs ? (topObs.tone || "sre") : "live",
              meta: topObs ? `${topObs.category || "관측"} · ${ovHumanize.timestamp(topObs.observed_at)}` : "장애 기록 실측",
              facts: ovFormatKv([
                ["진행 중 장애", `${fmtNum(inc)}건`],
                ["최근 관측 대상", topName],
                ["관측 리소스", `${fmtNum(obsRes)}개`],
              ]),
              tech: ovFormatKv([
                ["항목 식별자", topItem || "signal:incident"],
                ["원본 대상", topObs ? (topObs.target || topObs.id) : ""],
              ]),
              body: topObs ? (topObs.summary || "실제 운영 장애·관측 기록에서 조회된 항목입니다.") : "실제 운영 기록에서 조회된 장애 상태입니다.",
              itemId: topItem || "signal:incident",
              href: topItem ? ovBuildItemUrl(topPanel, topItem) : ovBuildItemUrl("incidents", ""),
              hrefLabel: topPanel === "audit" ? "감사 기록 열기 →" : "장애 상세 열기 →",
            }
          );
        }
        if (sigChips[2]) {
          const codeSecCnt = typeof sig.code_security_issues === "number" ? sig.code_security_issues : null;
          const analyzerCnt = typeof sig.analyzer_findings_count === "number" ? sig.analyzer_findings_count : null;
          if (baseViol !== null) {
            setSignalChip(sigChips[2], "var(--sig-sec)", `기준선 규칙 위반 ${baseViol.toLocaleString()}건`, {
              title: `기준선 평가 규칙 위반 ${baseViol.toLocaleString()}건`,
              badge: "기준선 평가",
              tone: "sec",
              meta: "거버넌스 · 실측 원장",
              facts: ovFormatKv([
                ["기준선 위반", `${baseViol.toLocaleString()}건`],
                ["활성 운영 규칙", `${fmtNum(rulesCnt)}개`],
                ["안전 정책 위반", `${policyEsc}건`],
              ]),
              tech: ovFormatKv([
                ["항목 식별자", "signal:security"],
                ["출처 원장", "운영 상태 저장소 (기준선 평가)"],
              ]),
              body: `기준선 평가 결과에서 ${baseViol.toLocaleString()}건의 규칙 위반이 관측되었으며, 안전 정책 우회는 ${policyEsc}건입니다.`,
              itemId: "signal:security",
              href: ovBuildItemUrl("rules", ""),
              hrefLabel: "운영 규칙 화면 열기 →",
            });
          } else if (codeSecCnt !== null || analyzerCnt !== null) {
            setSignalChip(sigChips[2], "var(--sig-sec)", `보안 이슈 ${fmtNum(codeSecCnt)}건 · 분석 ${fmtNum(analyzerCnt)}건`, {
              title: `코드 보안 이슈 ${fmtNum(codeSecCnt)}건 및 자동 분석 감지`,
              badge: "보안 · 분석 감지",
              tone: "sec",
              meta: "운영 보안 · 실측 원장",
              facts: ovFormatKv([
                ["코드 보안 이슈", `${fmtNum(codeSecCnt)}건`],
                ["자동 분석기 감지", `${fmtNum(analyzerCnt)}건`],
                ["활성 운영 규칙", `${fmtNum(rulesCnt)}개`],
                ["안전 정책 위반", `${policyEsc}건`],
              ]),
              tech: ovFormatKv([
                ["항목 식별자", "signal:security"],
                ["출처 원장", "운영 상태 저장소 (보안 스캔 · 자동 분석)"],
              ]),
              body: `실측 보안 스캔에서 코드 보안 이슈 ${fmtNum(codeSecCnt)}건 및 자동 분석기 감지 ${fmtNum(analyzerCnt)}건이 기록되었으며, 안전 정책 우회는 ${policyEsc}건입니다.`,
              itemId: "signal:security",
              href: "/operations/code-security",
              hrefLabel: "보안 취약점 화면 열기 →",
            });
          } else {
            setSignalChip(sigChips[2], "var(--cs-text-soft)", "기준선·보안 신호: 미측정", {
              title: "기준선 · 보안 신호 (미측정)",
              badge: "미측정",
              tone: "neutral",
              meta: "Live 모드 · 미측정",
              facts: `안전 정책 위반|${policyEsc}건`,
              tech: "항목 식별자|signal:security",
              body: "기준선·보안 스캔 실측 항목이 아직 수집되지 않았습니다.",
              itemId: "signal:security",
              href: "/operations/code-security",
              hrefLabel: "보안 화면 확인 →",
            });
          }
        }

        const tMono = sec.querySelector(".decision-ticker .cell-mono");
        const tBadge = sec.querySelector(".decision-ticker .cs-badge");
        const tText = sec.querySelector(".decision-ticker .ticker-text");
        const tLink = sec.querySelector(".decision-ticker a.cs-btn");
        const discSum = sec.querySelector("#ovDashboardAuditDisclosure > summary > span:first-child");
        const discMeta = sec.querySelector("#ovDashboardAuditDisclosure > summary > .disc-meta");
        if (discMeta) discMeta.textContent = `조회 전용 · 정책 위반 ${policyEsc}건`;
        const tbody = sec.querySelector("#tbl-dashboard tbody");

        if (obs.length) {
          const first = obs[0];
          if (tMono) tMono.textContent = first.observed_at ? ovHumanize.timestamp(first.observed_at) : "--:--:--";
          setBadgeWithDot(tBadge, `cs-badge tone-${first.tone || "live"}`, first.badge_label || "최근 기록");
          if (tText) {
            const firstTarget = formatObservationLabel(first);
            const fullLine = `${firstTarget}: ${first.summary || first.category}`;
            tText.textContent = fullLine;
            tText.title = fullLine;
            tText.setAttribute("data-ut-tip", fullLine);
            tText.setAttribute("data-ut-title", firstTarget);
            tText.setAttribute("data-ut-body", first.summary || first.category || fullLine);
            tText.setAttribute("data-ut-tone", first.tone || "live");
          }
          if (tLink) {
            tLink.setAttribute("href", ovBuildItemUrl(first.deep_link_panel || "audit", first.deep_link_item || first.id || ""));
          }
          if (discSum) discSum.textContent = `실측 주요 관측 항목 및 감사 드릴다운 (${obs.length}건)`;

          if (tbody) {
            const frag = document.createDocumentFragment();
            obs.forEach((item, idx) => {
              const tr = document.createElement("tr");
              tr.tabIndex = 0;
              tr.setAttribute("data-row-tone", item.tone || "live");
              tr.setAttribute("data-obs-idx", String(idx));
              if (!dashObsExpanded && idx >= DASH_OBS_LIMIT) tr.hidden = true;
              const itemId = String(item.deep_link_item || item.id || "");
              const targetKo = formatObservationLabel(item);
              const timeKo = ovHumanize.timestamp(item.observed_at);
              const dlPanel = item.deep_link_panel || "audit";
              const dlHref = ovBuildItemUrl(dlPanel, itemId);
              const dlHrefLabel = dlPanel === "incidents" ? "인시던트 상세 열기 →" : "운영 이력 기록 열기 →";

              const tdTarget = createEl("td", "cell-strong");
              const rowSpan = createEl("span", "ov-icon-row");
              const ico = createEl("img", "ov-az-ico");
              ico.src = safeRouteHref(item.icon, "/azure-icons/monitor.svg");
              ico.alt = "";
              ico.setAttribute("aria-hidden", "true");
              rowSpan.appendChild(ico);
              const targetSpan = createEl("span", "", targetKo);
              targetSpan.title = targetKo;
              if (targetKo) targetSpan.setAttribute("data-ut-tip", targetKo);
              rowSpan.appendChild(targetSpan);
              tdTarget.appendChild(rowSpan);

              const tdCat = createEl("td", "cell-muted", item.category || "");
              const tdSt = document.createElement("td");
              const stEl = createEl("span", "cs-status-inline");
              setInlineStatus(stEl, item.tone || "live", item.badge_label || item.status || "관측");
              tdSt.appendChild(stEl);

              const tdTime = createEl("td", "cell-mono", timeKo);
              const tdAct = document.createElement("td");
              tdAct.appendChild(makeDrawerButton("근거 보기", {
                title: `${targetKo}: ${item.badge_label || "실측 관측"}`,
                badge: item.badge_label || item.status || "관측",
                tone: item.tone || "live",
                meta: `${item.category || "실측 관측"} · ${timeKo}`,
                facts: ovFormatKv([
                  ["대상", targetKo],
                  ["분류", item.category || "실측 관측"],
                  ["현재 상태", item.status || "관측 중"],
                  ["관측 시각", timeKo],
                ]),
                tech: ovFormatKv([
                  ["항목 식별자", itemId],
                  ["원본 대상 키", item.target || ""],
                  ["원본 상태", item.raw_status || ""],
                  ["원본 신호", item.raw_signal || ""],
                  ["분석기", item.assessed_by || ""],
                  ["기록 시각 (UTC)", item.observed_at || ""],
                ]),
                body: item.summary || "실측 원장에서 조회된 주요 관측 항목입니다.",
                itemId,
                href: dlHref,
                hrefLabel: dlHrefLabel,
              }));

              tr.append(tdTarget, tdCat, tdSt, tdTime, tdAct);
              frag.appendChild(tr);
            });
            const emptyTr = createEl("tr", "empty-row");
            emptyTr.setAttribute("data-empty-row", "tbl-dashboard");
            emptyTr.hidden = true;
            const emptyTd = createEl("td", "", "표시할 관측 항목이 없습니다.");
            emptyTd.colSpan = 5;
            emptyTr.appendChild(emptyTd);
            frag.appendChild(emptyTr);
            tbody.replaceChildren(frag);
            syncDashObsFooter(obs.length);
          }
        } else {
          if (tMono) tMono.textContent = data.last_recorded_at ? ovHumanize.timestamp(data.last_recorded_at) : "--:--:--";
          setBadgeWithDot(tBadge, "cs-badge", "관측 없음");
          if (tText) tText.textContent = "최근 기록된 주요 인시던트·분석기 관측 항목이 없습니다.";
          if (discSum) discSum.textContent = "실측 주요 관측 항목 및 감사 드릴다운 (0건)";
          if (tbody) {
            const emptyTr = createEl("tr", "empty-row");
            emptyTr.setAttribute("data-empty-row", "tbl-dashboard");
            const emptyTd = createEl("td", "", "기록된 실측 주요 관측 항목이 없습니다 (예제 행 미표시).");
            emptyTd.colSpan = 5;
            emptyTr.appendChild(emptyTd);
            tbody.replaceChildren(emptyTr);
            syncDashObsFooter(0);
          }
        }
        window.fdaiV4Table?.initSortable(document.getElementById("tbl-dashboard"));
        applyDeepLinkSelection("dashboard", { fromHydration: true });
        ovTickerEngine.ingestDashboardData(data);
      }

      let lastLiveResUrlReconcileKey = "";

      function applyLiveResources(data) {
        const rawItems = Array.isArray(data.items)
          ? data.items
          : (Array.isArray(data.resources) ? data.resources : []);
        const items = rawItems.map((r) => {
          if (!r || typeof r !== "object") return r;
          if (r.icon && r.axes && r.sub) return r;
          const rg = r.rg || r.resource_group || "";
          const sub = r.sub || rg || "";
          const stRaw = String(r.status || "").toLowerCase();
          const normStatus = (stRaw === "live" || stRaw === "sre" || stRaw === "sec" || stRaw === "delayed" || stRaw === "uncollected")
            ? stRaw
            : (stRaw.includes("fail") || stRaw.includes("error") || stRaw.includes("degrad") ? "sre" : (stRaw ? "live" : "uncollected"));
          const statusLabel = r.statusLabel || (normStatus === "sre" ? "SRE 주의" : normStatus === "uncollected" ? "상태 미수집" : "정상 관측");
          return Object.assign({}, r, {
            rg,
            sub,
            status: normStatus,
            statusLabel,
            tone: r.tone || (normStatus === "sre" ? "tone-sre" : normStatus === "live" ? "tone-live" : "tone-neutral"),
          });
        });
        liveResState.active = true;
        liveResState.items = items;
        liveResState.totalCount = typeof data.total_count === "number" ? data.total_count : items.length;
        liveResState.filteredCount = typeof data.filtered_count === "number" ? data.filtered_count : liveResState.totalCount;
        liveResState.coveragePct = typeof data.coverage_pct === "number" ? data.coverage_pct : null;
        liveResState.lastObservedAt = data.last_observed_at || null;
        liveResState.facets = data.facets && typeof data.facets === "object" ? data.facets : null;
        liveResState.serverQuery = String((data.filters && data.filters.search) || "").trim().toLowerCase();
        liveResState.serverEnv = String((data.filters && data.filters.env) || "all").trim().toLowerCase() || "all";
        liveResState.serverRg = String((data.filters && data.filters.resource_group) || "all").trim().toLowerCase() || "all";
        if (data.filters && typeof data.filters.limit === "number") liveResState.limit = data.filters.limit;
        if (data.filters && typeof data.filters.offset === "number") liveResState.offset = data.filters.offset;

        const sc = data.status_counts && typeof data.status_counts === "object" ? data.status_counts : {};
        ["all", "live", "sre", "sec", "delayed", "uncollected"].forEach((k) => {
          const strong = document.querySelector(`#ovResStatStrip [data-res-quick="${k}"] strong`);
          if (strong) strong.textContent = typeof sc[k] === "number" ? sc[k].toLocaleString() : "-";
        });

        const byCat = data.facets && data.facets.by_category && typeof data.facets.by_category === "object"
          ? data.facets.by_category
          : null;
        if (byCat) {
          document.querySelectorAll("#ovResTypeChips [data-res-type-chip]").forEach((btn) => {
            const key = btn.getAttribute("data-res-type-chip") || "all";
            if (!btn.dataset.baseLabel) btn.dataset.baseLabel = btn.textContent.trim();
            if (typeof byCat[key] === "number") {
              btn.textContent = `${btn.dataset.baseLabel} (${byCat[key].toLocaleString()})`;
            }
          });
        }

        const rgs = data.facets && Array.isArray(data.facets.resource_groups) ? data.facets.resource_groups : [];
        if (resSub) {
          const pairs = [["all", `스코프: 전체 실측 (${liveResState.totalCount.toLocaleString()})`]];
          rgs.forEach((g) => {
            if (g && g.name) pairs.push([g.name, `${g.name} (${fmtNum(g.count)})`]);
          });
          if (resState.sub && resState.sub !== "all") {
            const subLow = String(resState.sub).toLowerCase();
            const ciHit = pairs.find(([val]) => String(val).toLowerCase() === subLow);
            if (ciHit) {
              resState.sub = ciHit[0];
            } else {
              pairs.push([resState.sub, `스코프: ${resState.sub}`]);
            }
          }
          restoreSelectOptions(resSub, pairs, resState.sub || "all");
        }
        const rgSel = document.getElementById("ovResRgFilter");
        if (rgSel) {
          const rgPairs = [["all", `리소스 그룹: 전체 (${rgs.length})`]];
          rgs.forEach((g) => {
            if (g && g.name) rgPairs.push([g.name, `${g.name} (${fmtNum(g.count)})`]);
          });
          if (resState.rg && resState.rg !== "all") {
            const rgLow = String(resState.rg).toLowerCase();
            const hit = rgPairs.find(([val]) => String(val).toLowerCase() === rgLow);
            if (hit) resState.rg = hit[0];
            else rgPairs.push([resState.rg, `RG: ${resState.rg}`]);
          }
          restoreSelectOptions(rgSel, rgPairs, resState.rg || "all");
        }

        // Reconcile URL query filters (?status=, ?sub=, ?rg=, ?type=, ?env=, ?q=) immediately after Live hydration
        const urlSync = syncResFiltersFromUrl({ fromLiveHydrate: true });
        if (urlSync.hasUrlFilter && data.filters && typeof data.filters === "object") {
          const srvStatus = normalizeResStatusParam(data.filters.status || "all");
          const srvSub = String(data.filters.subscription || "all").toLowerCase();
          const srvRg = String(data.filters.resource_group || "all").toLowerCase();
          const srvType = String(data.filters.resource_type || "all").toLowerCase();
          const srvEnv = String(data.filters.env || "all").toLowerCase();
          const srvQ = String(data.filters.search || "").trim().toLowerCase();
          const srvOffset = typeof data.filters.offset === "number" ? data.filters.offset : 0;
          const wantKey = `${resState.status}|${String(resState.sub || "all").toLowerCase()}|${String(resState.rg || "all").toLowerCase()}|${String(resState.type || "all").toLowerCase()}|${String(resState.env || "all").toLowerCase()}|${String(resState.query || "").trim().toLowerCase()}|${liveResState.offset}`;
          const mismatch = srvStatus !== resState.status
            || srvSub !== String(resState.sub || "all").toLowerCase()
            || srvRg !== String(resState.rg || "all").toLowerCase()
            || srvType !== String(resState.type || "all").toLowerCase()
            || srvEnv !== String(resState.env || "all").toLowerCase()
            || srvQ !== String(resState.query || "").trim().toLowerCase()
            || srvOffset !== liveResState.offset;
          if (mismatch && lastLiveResUrlReconcileKey !== wantKey) {
            lastLiveResUrlReconcileKey = wantKey;
            hydrateActivePanel("resources", { force: true });
            return;
          }
        }

        const unbox = document.querySelector('.panel-view[data-panel-id="resources"] .ov-uncollected-copy strong');
        if (unbox) {
          unbox.textContent = typeof data.unobserved_count === "number"
            ? `상태 미수집 리소스 안내 (${data.unobserved_count.toLocaleString()}개)`
            : "상태 미수집 리소스 안내 (확인 중)";
        }

        renderResourceViews();
        updateResViewChrome();
        applyDeepLinkSelection("resources", { fromHydration: true });
      }

      function applyLiveOutcomes(data) {
        liveOutData = data;
        const set = (id, v) => { const el = document.getElementById(id); if (el && v != null) el.textContent = String(v); };
        const periodLabel = outPeriod === "1d" ? "1일" : outPeriod === "7d" ? "7일" : outPeriod === "90d" ? "90일" : "30일";
        const q = outSearch.trim().toLowerCase();
        const allRules = Array.isArray(data.rule_outcomes) ? data.rule_outcomes : [];
        const allByDom = { sre: 0, sec: 0, cfg: 0, cost: 0 };
        let allTotDet = 0;
        allRules.forEach((r) => {
          const det = Number(r.detected || 0);
          allTotDet += det;
          allByDom[r.domain] = (allByDom[r.domain] || 0) + det;
        });

        const filtered = allRules.filter((r) => {
          if (outDomain !== "all" && r.domain !== outDomain) return false;
          if (q && !(String(r.name || "").toLowerCase().includes(q) || String(r.id || "").toLowerCase().includes(q) || String(r.resource || "").toLowerCase().includes(q))) return false;
          return true;
        });

        let totDet = 0, totViol = 0, totComp = 0, totAbst = 0, totEval = 0;
        filtered.forEach((r) => {
          totDet += Number(r.detected || 0);
          totViol += Number(r.violated || 0);
          totComp += Number(r.compliant || 0);
          totAbst += Number(r.abstained || 0);
          totEval += Number(r.evaluated || r.detected || 0);
        });
        const isFilteredDom = outDomain !== "all" || Boolean(q);
        const hasRulesMeasured = Array.isArray(data.rule_outcomes) && data.rule_outcomes.length > 0 && data.measurement_status !== "unmeasured";
        const hilReq = typeof data.hil_requested === "number" ? data.hil_requested : null;
        const evCnt = typeof data.event_count === "number" ? data.event_count : null;
        const autoInfo = data.autonomy || {};
        const domLabel = OUT_DOMAIN_LABELS[outDomain] || "전체";

        // C100-029: Never substitute unmeasured Live outcomes with 0
        const kpiAlertsVal = isFilteredDom ? (hasRulesMeasured ? totViol : null) : hilReq;
        const domSupPct = totEval > 0 ? (((totEval - totViol) / totEval) * 100) : null;
        const supNum = isFilteredDom
          ? domSupPct
          : (typeof autoInfo.suppression_rate === "number" ? autoInfo.suppression_rate : null);
        const supRate = supNum !== null ? `${supNum.toFixed(1)}%` : "미측정";
        const trendDetTotal = typeof data.trend_detected_total === "number"
          ? data.trend_detected_total
          : (Array.isArray(data.trend_series) ? data.trend_series.reduce((acc, pt) => acc + Number(pt.detected || 0), 0) : 0);
        const rawDecided = (typeof data.compliant_count === "number" ? data.compliant_count : 0)
          + (hilReq !== null ? hilReq : 0)
          + (typeof data.abstained_count === "number" ? data.abstained_count : 0);
        const evalDenom = Math.max(trendDetTotal, rawDecided, Number(data.risk_gate_evaluations || 0));
        const domDecided = totComp + totViol + totAbst;
        const domAutoRate = domDecided > 0 ? ((totComp / domDecided) * 100) : null;
        const effAutoRate = isFilteredDom
          ? domAutoRate
          : (typeof autoInfo.auto_resolution_rate === "number" ? autoInfo.auto_resolution_rate : domAutoRate);
        const effComp = isFilteredDom ? (hasRulesMeasured ? totComp : null) : (typeof data.compliant_count === "number" ? data.compliant_count : (hasRulesMeasured ? totComp : null));
        const effHil = isFilteredDom ? (hasRulesMeasured ? totViol : null) : hilReq;
        const effAbst = isFilteredDom ? (hasRulesMeasured ? totAbst : null) : (typeof data.abstained_count === "number" ? data.abstained_count : (hasRulesMeasured ? totAbst : null));
        const effDecided = (effComp !== null && effHil !== null && effAbst !== null) ? (effComp + effHil + effAbst) : null;

        const cmpBadge = document.getElementById("ovOutPeriodCompareBadge");
        if (cmpBadge) {
          if (supNum === null || supRate === "미측정") {
            setBadgeWithDot(cmpBadge, "cs-badge tone-neutral", `${periodLabel} 기준 · 노이즈 억제 미측정`);
          } else if (supNum >= 70) {
            setBadgeWithDot(cmpBadge, "cs-badge tone-live", `${periodLabel} 기준 · 노이즈 ${supRate} 억제`);
          } else {
            setBadgeWithDot(cmpBadge, "cs-badge tone-sre", `${periodLabel} 기준 · 노이즈 ${supRate} 억제 (점검 필요)`);
          }
        }

        set("ovOutKpiPeriodTag", isFilteredDom ? `${periodLabel} · ${domLabel}` : periodLabel);
        set("ovOutKpiDetected", hasRulesMeasured ? `${totDet.toLocaleString()}건` : "미측정");
        set(
          "ovOutKpiBreakdown",
          !hasRulesMeasured
            ? "실측 규칙 평가 원장 미수집 (0 대체 금지)"
            : isFilteredDom
              ? `${domLabel} ${totDet.toLocaleString()}건 / 전체 ${allTotDet.toLocaleString()}건 (SRE ${allByDom.sre} · 보안 ${allByDom.sec} · 설정 ${allByDom.cfg} · 비용 ${allByDom.cost})`
              : `SRE ${allByDom.sre} · 보안 ${allByDom.sec} · 설정 ${allByDom.cfg} · 비용 ${allByDom.cost}`
        );
        set("ovOutKpiAlerts", kpiAlertsVal !== null ? `${kpiAlertsVal.toLocaleString()}건` : "미측정");
        set("ovOutKpiSuppress", supRate === "미측정" ? "노이즈 억제 미측정" : `노이즈 ${supRate} 억제`);
        set(
          "ovOutKpiAlertSplit",
          isFilteredDom
            ? (hasRulesMeasured ? `${domLabel} 평가 ${totEval.toLocaleString()}건 중 위반·승인 ${totViol.toLocaleString()}건` : "미측정")
            : (evalDenom > 0 && hilReq !== null
                ? `규칙 평가 ${evalDenom.toLocaleString()}건 중 ${hilReq.toLocaleString()}건 선별 (위험 관문 ${fmtNum(data.risk_gate_evaluations)}건)`
                : `위험 관문 ${fmtNum(data.risk_gate_evaluations)}건 중 선별`)
        );
        set("ovOutKpiPrecLabel", "3. 제어 루프 준수율");
        set("ovOutKpiPrecTag", "제어 루프 판정");
        set("ovOutKpiPrecision", effAutoRate !== null ? `${effAutoRate.toFixed(1)}%` : "미측정");
        set(
          "ovOutKpiPrecMeta",
          effDecided !== null && effDecided > 0
            ? `준수 ${fmtNum(effComp)} · 승인 ${fmtNum(effHil)} · 보류 ${fmtNum(effAbst)} (총 ${effDecided.toLocaleString()}건)`
            : `규칙 준수 ${effComp !== null ? fmtNum(effComp) + "건" : "미측정"} · 보류 ${effAbst !== null ? fmtNum(effAbst) + "건" : "미측정"}`
        );
        set("ovOutKpiAutoLabel", "4. 규칙 준수 (관찰 우선)");
        set("ovOutKpiAuthState", typeof data.enforce_share === "number" && data.enforce_share > 0 ? "실행 포함" : "관찰 우선");
        set("ovOutKpiAuto", effComp !== null ? `${fmtNum(effComp)}건` : "미측정");
        const trendTip = document.getElementById("ovOutcomeTrendTip");
        if (trendTip) {
          trendTip.textContent = hasRulesMeasured
            ? `${periodLabel} (${domLabel}) 실측 요약: 탐지 ${totDet.toLocaleString()}건 · 핵심 알림 ${kpiAlertsVal !== null ? kpiAlertsVal.toLocaleString() + "건" : "미측정"} · 노이즈 억제 ${supRate}`
            : `${periodLabel} 실측 운영 성과가 미수집 상태입니다. 미측정 지표는 0으로 대체하지 않습니다.`;
        }
        /* W4-026: Push anomaly notification once per period/domain signature when violations or low auto rate detected */
        if (hasRulesMeasured && window.fdaiNotifications && typeof window.fdaiNotifications.push === "function") {
          const anomalySig = `${periodLabel}:${domLabel}:${totViol}:${effAutoRate !== null ? effAutoRate.toFixed(0) : "nm"}`;
          if ((totViol > 0 || (effAutoRate !== null && effAutoRate < 80)) && window.__ovLastOutcomeNotifSig !== anomalySig) {
            window.__ovLastOutcomeNotifSig = anomalySig;
            window.fdaiNotifications.push({
              title: `운영 성과 주의 지표 감지 (${periodLabel} · ${domLabel})`,
              body: `위반·승인 필요 ${totViol.toLocaleString()}건 · 제어 루프 준수율 ${effAutoRate !== null ? effAutoRate.toFixed(1) + "%" : "미측정"}`,
              tone: "sre",
              href: "/overview/operating-outcomes",
            });
          }
        }
        const shadowPctTxt = typeof data.shadow_share === "number" ? `${(data.shadow_share * 100).toFixed(1)}%` : "미측정";
        const ctrlViolCnt = hilReq !== null ? hilReq : 0;
        const codeSecViolCnt = Math.max(0, totViol - ctrlViolCnt);
        set(
          "ovOutKpiAutoMeta",
          !isFilteredDom && ctrlViolCnt > 0 && codeSecViolCnt > 0
            ? `관찰 모드 ${shadowPctTxt} · 위반·승인 ${totViol.toLocaleString()}건 (제어 루프 ${ctrlViolCnt.toLocaleString()} · 코드 보안 ${codeSecViolCnt.toLocaleString()})`
            : `관찰 모드 ${shadowPctTxt} · 위반·승인 ${totViol.toLocaleString()}건`
        );
        const covArr = Array.isArray(data.coverage_by_state) ? data.coverage_by_state : [];
        const covTotal = covArr.reduce((acc, c) => acc + Number(c.coverage_segments || 0), 0);
        updateOutcomeFilterChrome();

        const hilReqTxt = hilReq !== null ? `${hilReq.toLocaleString()}건` : "미측정";
        setDrawerAttrs(document.getElementById("ovOutKpiDetectCard"), {
          title: `규칙 탐지 · 평가 현황 (${periodLabel} · ${domLabel})`,
          badge: `${totDet.toLocaleString()}건 평가`,
          tone: "live",
          meta: "운영 성과 · 실측 집계",
          facts: ovFormatKv([
            ["조회 기간 · 영역", `${periodLabel} · ${domLabel}`],
            ["선택 영역 평가", `${totDet.toLocaleString()}건`],
            ["SRE 영역", `${allByDom.sre}건`],
            ["보안 영역", `${allByDom.sec}건`],
            ["설정 · 변경", `${allByDom.cfg}건`],
            ["비용 거버넌스", `${allByDom.cost}건`],
          ]),
          tech: ovFormatKv([
            ["항목 식별자", `outcome-kpi:detected:${outPeriod}`],
            ["출처 원장", "운영 상태 저장소 (기준선 · 제어 루프)"],
          ]),
          body: "활성 운영 규칙과 제어 루프에서 실제 평가된 전체 문제 탐지 건수입니다.",
          itemId: `outcome-kpi:detected:${outPeriod}`,
          href: ovBuildItemUrl("rules", ""),
          hrefLabel: "운영 규칙 카탈로그 열기 →",
        });
        setDrawerAttrs(document.getElementById("ovOutKpiAlertCard"), {
          title: `담당자 승인 요청 선별 현황 (${periodLabel})`,
          badge: `요청 ${hilReqTxt}`,
          tone: "sre",
          meta: "운영 성과 · 승인 워크플로 원장",
          facts: ovFormatKv([
            ["조회 기간", periodLabel],
            ["규칙 평가 총합", evalDenom > 0 ? `${evalDenom.toLocaleString()}건` : "미측정"],
            ["담당자 승인 요청", hilReqTxt],
            ["응답 시간 만료", `${fmtNum(data.hil_timeout)}건`],
            ["위험 관문 평가", `${fmtNum(data.risk_gate_evaluations)}건`],
            ["노이즈 억제율", supRate],
          ]),
          tech: ovFormatKv([
            ["항목 식별자", `outcome-kpi:alerts:${outPeriod}`],
            ["출처 원장", "운영 이력 (승인 요청 · 위험 관문)"],
          ]),
          body: "규칙·관문 평가 전체 중 운영자 확인이 필요한 핵심 요청만 선별해 전달한 결과입니다.",
          itemId: `outcome-kpi:alerts:${outPeriod}`,
          href: ovBuildItemUrl("hil-queue", ""),
          hrefLabel: "승인 요청 큐 열기 →",
        });
        setDrawerAttrs(document.getElementById("ovOutKpiPrecCard"), {
          title: `제어 루프 준수율 (${periodLabel})`,
          badge: effAutoRate !== null ? `${effAutoRate.toFixed(1)}%` : "미측정",
          tone: "live",
          meta: "운영 성과 · 제어 루프 판정",
          facts: ovFormatKv([
            ["제어 루프 준수율", effAutoRate !== null ? `${effAutoRate.toFixed(1)}%` : "미측정"],
            ["규칙 준수", `${fmtNum(effComp)}건`],
            ["승인 요청", `${fmtNum(effHil)}건`],
            ["검토 보류", `${fmtNum(effAbst)}건`],
            ["전체 판정 분모", effDecided !== null ? `${effDecided.toLocaleString()}건` : "미측정"],
          ]),
          tech: ovFormatKv([
            ["항목 식별자", `outcome-kpi:precision:${outPeriod}`],
            ["출처 원장", "운영 이력 (규칙 준수 · 승인 요청 · 보류 판정)"],
          ]),
          body: "제어 루프 전체 판정(준수 + 승인 + 보류) 중 규칙 준수로 완료된 비율입니다.",
          itemId: `outcome-kpi:precision:${outPeriod}`,
          href: ovBuildItemUrl("audit", ""),
          hrefLabel: "운영 이력 보기 →",
        });
        setDrawerAttrs(document.getElementById("ovOutKpiAutoCard"), {
          title: `규칙 준수 (관찰 우선 · ${periodLabel})`,
          badge: `${fmtNum(effComp)}건 준수`,
          tone: "human",
          meta: "운영 성과 · 자율성 범위",
          facts: ovFormatKv([
            ["규칙 준수", `${fmtNum(effComp)}건`],
            ["위반 · 승인 합계", `${totViol.toLocaleString()}건`],
            ["제어 루프 승인", `${ctrlViolCnt.toLocaleString()}건`],
            ["코드 보안 위반", `${codeSecViolCnt.toLocaleString()}건`],
            ["관찰 모드 (Shadow)", shadowPctTxt],
          ]),
          tech: ovFormatKv([
            ["항목 식별자", `outcome-kpi:auto:${outPeriod}`],
            ["출처 원장", "운영 이력"],
          ]),
          body: "관찰 모드(Shadow) 우선 정책 아래에서 실제 규칙 준수 및 위반·승인 건수를 집계한 결과입니다.",
          itemId: `outcome-kpi:auto:${outPeriod}`,
          href: ovBuildItemUrl("promotion-gates", ""),
          hrefLabel: "자동화 적용 심사 열기 →",
        });

        set("ovOutRuleCountBadge", `${domLabel} · ${filtered.length}개 실측 규칙`);
        set(
          "ovOutcomeTrendTitle",
          isFilteredDom
            ? `${domLabel} · ${periodLabel} 규칙별 탐지 vs 위반·승인 요청`
            : `${periodLabel} 규칙 평가 추이 vs 담당자 승인 요청`
        );
        set(
          "ovOutAlertSub",
          `${domLabel} · ${periodLabel} 규칙 평가 ${evalDenom > 0 ? evalDenom.toLocaleString() + "건" : "미측정"} 중 주요 위반·승인 요청 상위 항목`
        );

        const outSec = document.querySelector('.panel-view[data-panel-id="operating-outcomes"]');
        const chLabels = outSec ? outSec.querySelectorAll("aside .ov-inspector-card:nth-child(2) .insp-kv > span") : [];
        if (chLabels[0]) chLabels[0].textContent = "위험 관문 평가";
        if (chLabels[1]) chLabels[1].textContent = "승인 요청 큐";
        if (chLabels[2]) chLabels[2].textContent = "상태 전이 커버리지";
        if (chLabels[3]) chLabels[3].textContent = "관찰 모드 비중";
        set("ovOutChChat", `${fmtNum(data.risk_gate_evaluations)}건`);
        set("ovOutChHil", `요청 ${hilReqTxt} (만료 ${fmtNum(data.hil_timeout)}건)`);
        set("ovOutChPager", `${covTotal.toLocaleString()}구간`);
        set("ovOutChShadow", `${shadowPctTxt} (안전 관찰 우선)`);
        set("ovOutAutoTierMeta", `준수 ${fmtNum(data.compliant_count)}건 · 승인 ${hilReqTxt} · 보류 ${fmtNum(data.abstained_count)}건 · 정책 위반 0건`);

        const metaEl = document.getElementById("ovOutcomeEvidenceMeta");
        if (metaEl) {
          const evTxt = evCnt !== null ? `${evCnt.toLocaleString()}건` : "미측정";
          const evalTxt = evalDenom > 0 ? `${evalDenom.toLocaleString()}건` : "미측정";
          metaEl.replaceChildren(
            document.createTextNode(`${isFilteredDom ? `영역: ${domLabel} · ` : ""}표본 `),
            createEl("strong", "", evTxt),
            document.createTextNode(" · 규칙 평가 "),
            createEl("strong", "", evalTxt),
            document.createTextNode(` · 전이 커버리지 ${covTotal.toLocaleString()}구간`)
          );
        }

        // Clear unmeasured "before" baseline bars in Live mode (never keep sample 48.0% / 18.0건 / 22m 00s)
        if (outSec) {
          outSec.querySelectorAll("#ovOutcomeAutoTier .ov-compare-item").forEach((item) => {
            const firstRow = item.querySelector(".ov-bar-row:first-child");
            if (firstRow) {
              const bFill = firstRow.querySelector(".ov-bar-fill");
              if (bFill) bFill.style.width = "0%";
              const bVal = firstRow.querySelector(".ov-bar-val");
              if (bVal) bVal.textContent = "미측정";
            }
          });
        }
        const barAuto = document.getElementById("ovCmpBarAuto");
        if (typeof autoInfo.auto_resolution_rate === "number") {
          set("ovCmpValAuto", `${autoInfo.auto_resolution_rate.toFixed(1)}%`);
          set("ovCmpDeltaAuto", `실측 표본 ${evCnt.toLocaleString()}건`);
          if (barAuto) barAuto.style.width = `${Math.min(100, Math.max(4, autoInfo.auto_resolution_rate))}%`;
        } else {
          set("ovCmpValAuto", "미측정");
          set("ovCmpDeltaAuto", "미측정 (0 대체 금지)");
          if (barAuto) barAuto.style.width = "0%";
        }
        const barHuman = document.getElementById("ovCmpBarHuman");
        if (typeof autoInfo.human_touchpoints_per_100 === "number") {
          set("ovCmpValHuman", `${autoInfo.human_touchpoints_per_100.toFixed(1)}건`);
          set("ovCmpDeltaHuman", "100건당 승인 요청");
          if (barHuman) barHuman.style.width = `${Math.min(100, Math.max(4, autoInfo.human_touchpoints_per_100 * 4))}%`;
        } else {
          set("ovCmpValHuman", "미측정");
          set("ovCmpDeltaHuman", "미측정 (0 대체 금지)");
          if (barHuman) barHuman.style.width = "0%";
        }
        const barMttr = document.getElementById("ovCmpBarMttr");
        if (typeof autoInfo.mttr_seconds === "number") {
          set("ovCmpValMttr", `${Math.round(autoInfo.mttr_seconds)}s`);
          set("ovCmpDeltaMttr", "실측 MTTR");
          if (barMttr) barMttr.style.width = "35%";
        } else {
          set("ovCmpValMttr", "미측정");
          set("ovCmpDeltaMttr", "0 대체 금지 (MTTR 소스 대기)");
          if (barMttr) barMttr.style.width = "0%";
        }

        const tbody = document.getElementById("ovOutcomeRuleTbody");
        if (tbody) {
          const frag = document.createDocumentFragment();
          if (!filtered.length) {
            const tr = createEl("tr", "empty-row");
            const td = createEl("td", "", "선택한 영역·검색 조건에 해당하는 실측 규칙 성과가 없습니다.");
            td.colSpan = 8;
            tr.appendChild(td);
            frag.appendChild(tr);
          } else {
            filtered.forEach((r) => {
              const dom = OUTCOME_DOMAIN_META[r.domain] || OUTCOME_DOMAIN_META.sre;
              const auth = OUTCOME_AUTH_META[r.auth] || OUTCOME_AUTH_META.observe;
              const tr = document.createElement("tr");
              tr.setAttribute("data-rule-id", r.id || "");
              tr.tabIndex = 0;

              const resKo = ovHumanize.resourceType(r.resource || r.name || r.id);
              const ruleLabel = String(r.id || "").startsWith("control-loop:")
                ? `${resKo} · 제어 루프 평가`
                : (r.name && !/^[a-z0-9_.:-]+$/i.test(String(r.name)) ? r.name : `${resKo} 운영 규칙`);

              tr.appendChild(createEl("td", "cell-strong", ruleLabel));
              const tdDom = document.createElement("td");
              const domDot = createEl("span", "ov-res-status-dot");
              const ddot = createEl("span", "cs-dot");
              ddot.style.background = dom.tone === "sre" ? "var(--sig-sre)" : dom.tone === "sec" ? "var(--sig-sec)" : dom.tone === "live" ? "var(--sig-live)" : "var(--sig-auto)";
              domDot.append(ddot, document.createTextNode(dom.label));
              tdDom.appendChild(domDot);
              tr.appendChild(tdDom);

              const tdAuth = document.createElement("td");
              if (r.auth === "approval" || r.auth === "auto") {
                const ab = createEl("span", `cs-badge tone-${auth.tone}`);
                setBadgeWithDot(ab, `cs-badge tone-${auth.tone}`, auth.label);
                tdAuth.appendChild(ab);
              } else {
                tdAuth.appendChild(createEl("span", "cell-muted", auth.label));
              }
              tr.appendChild(tdAuth);

              tr.appendChild(createEl("td", "cell-mono", `${fmtNum(r.detected)}건`));
              tr.appendChild(createEl("td", "cell-mono cell-strong", `${fmtNum(r.violated)}건`));
              tr.appendChild(createEl("td", "cell-mono", `${r.suppress_pct != null ? r.suppress_pct : 0}%`));
              tr.appendChild(createEl("td", "cell-mono", `${fmtNum(r.compliant)}건`));

              const ruleId = String(r.id || r.name || "");
              const tdAct = document.createElement("td");
              tdAct.appendChild(makeDrawerButton("규칙 상세", {
                title: ruleLabel,
                badge: `${dom.label} · ${auth.label}`,
                tone: dom.tone,
                meta: `조회 기간 ${periodLabel} · 실측 규칙 성과`,
                facts: ovFormatKv([
                  ["대상 리소스 유형", resKo],
                  ["운영 영역", dom.label],
                  ["조치 권한", auth.label],
                  ["총 평가 건수", `${fmtNum(r.evaluated)}건`],
                  ["위반 / 승인 요청", `${fmtNum(r.violated)}건`],
                  ["규칙 준수 / 보류", `준수 ${fmtNum(r.compliant)}건 · 보류 ${fmtNum(r.abstained)}건`],
                ]),
                tech: ovFormatKv([
                  ["규칙 식별자", ruleId],
                  ["원본 규칙명", r.name || ""],
                  ["원본 리소스 키", r.resource || ""],
                ]),
                body: `${resKo} 대상으로 ${periodLabel} 동안 ${fmtNum(r.evaluated)}회 규칙 평가가 수행되었습니다. 준수 ${fmtNum(r.compliant)}건, 위반·승인 요청 ${fmtNum(r.violated)}건, 보류 ${fmtNum(r.abstained)}건이 기록되었습니다.`,
                itemId: ruleId,
                href: r.href || ovBuildItemUrl("rules", ruleId),
                hrefLabel: r.domain === "sec" ? "코드 보안 상세 열기 →" : r.domain === "cost" ? "비용 거버넌스 열기 →" : "운영 규칙 카탈로그 열기 →",
              }));
              tr.appendChild(tdAct);
              frag.appendChild(tr);
            });
          }
          tbody.replaceChildren(frag);
          window.fdaiV4Table?.initSortable(document.getElementById("ovOutcomeRuleTable"));
        }

        const topBox = document.getElementById("ovOutcomeTopAlerts");
        if (topBox) {
          const topViol = filtered.filter((r) => Number(r.violated || 0) > 0).slice(0, 5);
          set("ovOutTopAlertCount", `${topViol.length}건`);
          const frag = document.createDocumentFragment();
          if (!topViol.length) {
            const msg = createEl("div", "", "선택한 조건에서 기준선 위반 항목이 없습니다.");
            msg.style.fontSize = "12.5px";
            msg.style.color = "var(--cs-text-soft)";
            msg.style.padding = "8px 0";
            frag.appendChild(msg);
          } else {
            topViol.forEach((r) => {
              const dom = OUTCOME_DOMAIN_META[r.domain] || OUTCOME_DOMAIN_META.sre;
              const resKo = ovHumanize.resourceType(r.resource || r.name || r.id);
              const ruleLabel = String(r.id || "").startsWith("control-loop:")
                ? `${resKo} · 제어 루프 평가`
                : (r.name && !/^[a-z0-9_.:-]+$/i.test(String(r.name)) ? r.name : `${resKo} 운영 규칙`);
              const ruleId = String(r.id || r.name || "");
              const btn = createEl("button", "insp-action-item");
              btn.type = "button";
              btn.setAttribute("data-action-surface", "sidebar");
              btn.style.display = "grid";
              btn.style.gap = "4px";
              btn.style.textAlign = "left";
              btn.style.padding = "9px 10px";
              setDrawerAttrs(btn, {
                title: ruleLabel,
                badge: `${dom.label} · ${fmtNum(r.violated)}건`,
                tone: dom.tone,
                meta: `주요 위반·승인 요청 상위 규칙 · ${periodLabel}`,
                facts: ovFormatKv([
                  ["대상 리소스 유형", resKo],
                  ["위반 / 승인 요청", `${fmtNum(r.violated)}건`],
                  ["전체 평가", `${fmtNum(r.evaluated)}건`],
                  ["준수 / 보류", `준수 ${fmtNum(r.compliant)}건 · 보류 ${fmtNum(r.abstained)}건`],
                ]),
                tech: ovFormatKv([
                  ["규칙 식별자", ruleId],
                  ["원본 규칙명", r.name || ""],
                  ["원본 리소스 키", r.resource || ""],
                ]),
                body: `${periodLabel} 동안 ${resKo} 대상에서 ${fmtNum(r.violated)}건의 위반 또는 승인 요청이 기록되었습니다.`,
                itemId: `top-rule:${ruleId}`,
                href: ovBuildItemUrl("rules", ruleId),
                hrefLabel: "운영 규칙 상세 열기 →",
              });

              const topRow = createEl("span");
              topRow.style.display = "flex";
              topRow.style.alignItems = "center";
              topRow.style.justifyContent = "space-between";
              topRow.style.gap = "6px";
              topRow.style.width = "100%";
              topRow.appendChild(createEl("strong", "", ruleLabel));
              topRow.appendChild(createEl("span", `cs-badge tone-${dom.tone}`, `${fmtNum(r.violated)}건`));

              const sub = createEl("span", "", `평가 ${fmtNum(r.evaluated)}건 · 준수 ${fmtNum(r.compliant)}건 · 보류 ${fmtNum(r.abstained)}건`);
              sub.style.fontSize = "12px";
              sub.style.color = "var(--cs-text-soft)";
              btn.append(topRow, sub);
              frag.appendChild(btn);
            });
          }
          topBox.replaceChildren(frag);
        }

        const svg = document.getElementById("ovOutcomeTrendSvg");
        const rawSeries = Array.isArray(data.trend_series) ? data.trend_series : [];
        const series = isFilteredDom
          ? filtered.slice(0, 7).map((r) => {
              const resKo = ovHumanize.resourceType(r.resource || r.name || r.id);
              const shortLbl = String(r.id || "").startsWith("control-loop:")
                ? resKo
                : (String(r.name || resKo).replace(/^코드 보안 스캔\s*·\s*/, "").replace(/^AI 비용 최적화\s*·\s*/, "").replace(/^비용 거버넌스\s*·\s*/, ""));
              return {
                label: shortLbl.length > 16 ? `${shortLbl.slice(0, 15)}…` : shortLbl,
                detected: Number(r.evaluated || r.detected || 0),
                alerts: Number(r.violated || 0),
              };
            })
          : rawSeries;
        if (svg && !series.length) {
          clearSvgRenderSig(svg);
          setSvgViewBox(svg, 880, 198);
          buildEmptySvgMessage(svg, 880, 198, `${domLabel} 영역에서 조건에 일치하는 규칙 평가가 없습니다`, "검색어를 지우거나 다른 운영 영역을 선택하세요.");
        } else if (svg && series.length) {
          const outSig = `out:${outPeriod}:${outDomain}:${q}:${series.map((s) => `${s.label}:${s.detected}:${s.alerts}`).join("|")}`;
          if (shouldRedrawSvg(svg, outSig)) {
          setSvgViewBox(svg, 880, 198);
          const maxY = Math.max(...series.map((s) => Number(s.detected || 0)), 6) * 1.18;
          const xs = series.map((_, i) => series.length === 1 ? 444 : 84 + (i / (series.length - 1)) * 732);
          const barW = Math.min(50, Math.max(22, Math.floor(500 / Math.max(series.length, 1))));
          const frag = document.createDocumentFragment();
          frag.appendChild(createSvgEl("line", { x1: 48, y1: 158, x2: 856, y2: 158, stroke: "var(--cs-hairline)" }));
          frag.appendChild(createSvgEl("line", { x1: 48, y1: 93, x2: 856, y2: 93, stroke: "var(--cs-hairline-soft)", "stroke-dasharray": "3 4" }));
          frag.appendChild(createSvgEl("line", { x1: 48, y1: 28, x2: 856, y2: 28, stroke: "var(--cs-hairline-soft)", "stroke-dasharray": "3 4" }));
          const t0 = createSvgEl("text", { x: 40, y: 162, "text-anchor": "end", fill: "var(--cs-text-soft)", "font-size": 12 });
          t0.textContent = "0";
          const tMid = createSvgEl("text", { x: 40, y: 97, "text-anchor": "end", fill: "var(--cs-text-soft)", "font-size": 12 });
          tMid.textContent = String(Math.round(maxY / 2));
          const tMax = createSvgEl("text", { x: 40, y: 32, "text-anchor": "end", fill: "var(--cs-text-soft)", "font-size": 12 });
          tMax.textContent = String(Math.round(maxY));
          frag.append(t0, tMid, tMax);

          const pts = [];
          let peakDetIdx = -1;
          let peakDetVal = 0;
          series.forEach((pt, i) => {
            const d = Number(pt.detected || 0);
            if (d > peakDetVal) { peakDetVal = d; peakDetIdx = i; }
          });
          const outTickStep = series.length > 8 ? Math.ceil(series.length / 7) : 1;
          series.forEach((pt, i) => {
            const det = Number(pt.detected || 0);
            const alt = Number(pt.alerts || 0);
            const h = Math.max(4, (det / maxY) * 130);
            const y = 158 - h;
            frag.appendChild(createSvgEl("rect", {
              class: "cs-ut-chart-bar",
              x: (xs[i] - barW / 2).toFixed(1),
              y: y.toFixed(1),
              width: barW,
              height: h.toFixed(1),
              rx: 3,
              fill: "var(--sig-auto)",
              "fill-opacity": i === peakDetIdx ? "0.55" : "0.38",
              "data-ut-title": `${pt.label} · 제어 루프 평가`,
              "data-ut-val": `${det.toLocaleString()}건`,
              "data-ut-body": `담당자 승인 요청 ${alt.toLocaleString()}건 선별`,
              "data-ut-tone": "live",
            }));
            if (i === peakDetIdx && peakDetVal > 0) {
              const pk = createSvgEl("text", { x: xs[i].toFixed(1), y: Math.max(15, y - 5).toFixed(1), "text-anchor": "middle", fill: "var(--cs-text)", "font-size": 12, "font-weight": "600" });
              pk.textContent = `최고 ${peakDetVal.toLocaleString()}`;
              frag.appendChild(pk);
            }
            pts.push({ x: xs[i], y: 158 - (alt / maxY) * 130, alt, det, label: pt.label });
          });
          if (pts.length > 1) {
            const dStr = pts.map((c, i) => `${i === 0 ? "M" : "L"}${c.x.toFixed(1)} ${c.y.toFixed(1)}`).join(" ");
            frag.appendChild(createSvgEl("path", {
              d: dStr,
              fill: "none",
              stroke: "var(--sig-human)",
              "stroke-width": "2.4",
              "stroke-linecap": "round",
              "stroke-linejoin": "round",
            }));
          }
          pts.forEach((c, i) => {
            const isLast = i === pts.length - 1;
            frag.appendChild(createSvgEl("circle", {
              class: "cs-ut-chart-pt",
              cx: c.x.toFixed(1),
              cy: c.y.toFixed(1),
              r: isLast ? "5.6" : "4.8",
              fill: "var(--sig-human)",
              stroke: "var(--cs-card)",
              "stroke-width": "1.6",
              "data-ut-title": `${c.label} · 담당자 승인 요청`,
              "data-ut-val": `${c.alt.toLocaleString()}건`,
              "data-ut-body": `전체 평가 ${c.det.toLocaleString()}건 중 핵심 승인 선별`,
              "data-ut-tone": "human",
            }));
            if (i === 0 || isLast || i % outTickStep === 0) {
              const lbl = createSvgEl("text", {
                x: c.x.toFixed(1), y: 182, "text-anchor": "middle",
                fill: isLast ? "var(--cs-text)" : "var(--cs-text-soft)",
                "font-size": 12,
                ...(isLast ? { "font-weight": "600" } : {}),
              });
              lbl.textContent = String(c.label || "");
              frag.appendChild(lbl);
            }
          });
          svg.replaceChildren(frag);
          attachSvgCrosshair(svg, { minX: 48, maxX: 856, topY: 18, botY: 158 });
          }
        } else if (svg) {
          buildEmptySvgMessage(svg, 880, 198, `선택 기간(${periodLabel}) 실측 평가 추이 데이터가 없습니다`, "다른 기간을 선택해 평가 추이를 확인해 보세요.");
        }
        if (document.getElementById("ovOutResetFilterBtn")) updateOutcomeFilterChrome();
        applyDeepLinkSelection("operating-outcomes", { fromHydration: true });
      }

