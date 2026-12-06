      function applyLiveControlAssurance(data) {
        const sec = document.querySelector('.panel-view[data-panel-id="control-assurance"]');
        if (!sec) return;
        const mat = data.maturity || {};
        const sig = data.intervention_signals || {};
        const cat = data.catalog_counts || {};
        const cp = data.control_path || {};
        const esc = typeof data.policy_escape_observed === "number" ? data.policy_escape_observed : 0;

        setBadgeWithDot(
          sec.querySelector(".ov-banner .cs-badge"),
          esc === 0 ? "cs-badge tone-live" : "cs-badge tone-sec",
          esc === 0 ? "정상 유지" : `정책 위반 ${esc}건`
        );
        const bannerStrong = sec.querySelector(".ov-banner strong");
        if (bannerStrong) {
          const tailNote = typeof sig.baseline_violated === "number"
            ? `기준선 위반 ${fmtNum(sig.baseline_violated)}건`
            : `활성 규칙 ${fmtNum(cat.rules)}개`;
          bannerStrong.textContent = `지금 상태: 정책 위반 ${esc}건 · 승인 대기 ${fmtNum(sig.hil_pending)}건 · ${tailNote} (감사 기록 ${fmtNum(mat.total_events)}건 실측)`;
        }

        const shPct = typeof mat.shadow_share === "number" ? (mat.shadow_share * 100) : null;
        const enPct = typeof mat.enforce_share === "number" ? (mat.enforce_share * 100) : null;
        const mDesc = sec.querySelector('section[data-ov-section="maturity"] .card-desc, section[aria-label*="성숙도"] .card-desc');
        if (mDesc) {
          mDesc.textContent = shPct !== null
            ? `관찰 모드 ${shPct.toFixed(1)}% · 실행 모드 ${(enPct || 0).toFixed(1)}% (감사 기록 ${fmtNum(mat.total_events)}건 기준)`
            : `자율성 모드 비율 미측정`;
        }
        const distHead = sec.querySelector(".surface-card .ov-dist-head");
        if (distHead) {
          const spans = distHead.querySelectorAll("span");
          if (spans[0]) spans[0].textContent = shPct !== null ? `관찰 모드 ${shPct.toFixed(1)}% (${fmtNum(mat.shadow_count)}건)` : "관찰 모드 미측정";
          if (spans[1]) spans[1].textContent = enPct !== null ? `실행 모드 ${enPct.toFixed(1)}% (${fmtNum(mat.enforce_count)}건)` : "실행 모드 미측정";
        }
        const barTrack = sec.querySelector(".surface-card .bar-track");
        if (barTrack && shPct !== null && enPct !== null) {
          barTrack.setAttribute("aria-label", `관찰 모드 ${shPct.toFixed(1)}%, 실행 모드 ${enPct.toFixed(1)}%`);
        }
        const barSpans = sec.querySelectorAll(".surface-card .bar-track > span");
        if (barSpans.length >= 2) {
          barSpans[0].style.width = shPct !== null ? `${shPct.toFixed(1)}%` : "0%";
          barSpans[1].style.width = enPct !== null ? `${enPct.toFixed(1)}%` : "0%";
        }
        const legends = sec.querySelectorAll(".surface-card .ov-dist-legend span");
        if (legends.length >= 4) {
          legends[0].textContent = `활성 규칙 ${fmtNum(cat.rules)}개 · 정책 ${fmtNum(cat.policy_artifacts)}개`;
          legends[1].textContent = `등록 실행 조치 ${fmtNum(cat.action_types)}종`;
          legends[2].textContent = `거버넌스 통제 항목 ${fmtNum(cat.framework_controls)}개`;
          legends[3].textContent = `정책 위반 ${esc}건`;
        }

        const guards = Array.isArray(data.guards) ? data.guards : [];
        const notMeasuredGuards = guards.filter((g) => g && g.status === "not-measured").length;
        setInlineStatus(
          document.getElementById("ovCtrlGuardMeta"),
          "live",
          `미측정 ${notMeasuredGuards}건 분리`
        );
        const rows = sec.querySelectorAll(".ov-guard-list .ov-guard-row");
        rows.forEach((row, idx) => {
          const g = guards[idx];
          const bdg = row.querySelector(".ov-guard-head .cs-badge, .ov-guard-head .cs-status-inline");
          if (!g || g.status === "not-measured") {
            setInlineStatus(bdg, "auto", "미측정");
            const copySpan = row.querySelector(".ov-uncollected-copy span");
            const gDetail = g ? ((window.fdaiIsEn && window.fdaiIsEn()) ? (g.detail || g.detail_ko) : (g.detail_ko || g.detail)) : "";
            if (copySpan && gDetail) copySpan.textContent = gDetail;
            const fill = row.querySelector(".ov-meter-fill");
            if (fill) fill.style.width = "0%";
            const wrap = row.querySelector(".ov-meter-wrap");
            if (wrap) {
              wrap.setAttribute("aria-valuenow", "0");
              wrap.setAttribute("data-ut-val", "미측정");
              wrap.setAttribute("data-ut-body", (g && g.detail) || "실측 데이터 없음");
            }
            const gCode = (g && g.code) || row.getAttribute("data-guard-code") || `guard-${idx}`;
            const gTitle = (g && g.title) || row.querySelector(".ov-guard-title strong")?.textContent || "안전 가드";
            setDrawerAttrs(row, {
              title: gTitle,
              badge: "미측정",
              tone: "neutral",
              meta: "안전 통제 현황 · 수집기 연동 대기",
              facts: ovFormatKv([
                ["평가 상태", "미측정 (0% 대체 없음)"],
                ["사유", (g && g.detail) || "실측 데이터가 아직 수집되지 않았습니다."],
                ["안전 임계치", (g && g.threshold) || "수집기 연동 후 평가"],
                ["안전 정책 위반", `${esc}건`],
              ]),
              tech: ovFormatKv([
                ["가드 코드", gCode],
                ["항목 식별자", `guard:${gCode}`],
              ]),
              body: (g && g.detail) || "실측 수집기가 아직 연결되지 않아 미측정 상태로 분리 유지합니다.",
              itemId: `guard:${gCode}`,
              href: "/settings/integrations",
              hrefLabel: "수집기 연동 설정 →",
            });
            return;
          }
          const titleStrong = row.querySelector(".ov-guard-title strong");
          if (titleStrong && g.title) titleStrong.textContent = g.title;
          const pctVal = typeof g.value_pct === "number" ? g.value_pct : 0;
          const tone = g.status === "pass" ? "tone-live" : g.status === "fail" ? "tone-sec" : "tone-sre";
          const lbl = g.status === "pass" ? `통과 · ${pctVal.toFixed(1)}%` : (g.status === "fail" ? `위반 · ${pctVal.toFixed(1)}%` : `추적 중 · ${pctVal.toFixed(1)}%`);
          if (g.status === "pass") {
            setInlineStatus(bdg, "live", lbl);
          } else {
            setBadgeWithDot(bdg, `cs-badge ${tone}`, lbl);
          }
          const fill = row.querySelector(".ov-meter-fill");
          if (fill) {
            fill.style.width = `${Math.min(100, Math.max(2, pctVal))}%`;
            fill.style.background = g.status === "pass" ? "var(--sig-live)" : (g.status === "fail" ? "var(--sig-sec)" : "var(--sig-sre)");
          }
          const gDetail = (window.fdaiIsEn && window.fdaiIsEn()) ? (g.detail || g.detail_ko || "") : (g.detail_ko || g.detail || "");
          const wrap = row.querySelector(".ov-meter-wrap");
          if (wrap) {
            wrap.setAttribute("aria-label", `${g.title || g.code} ${pctVal.toFixed(1)}%`);
            wrap.setAttribute("aria-valuenow", String(Math.round(pctVal)));
            wrap.setAttribute("data-ut-title", g.title || g.code || "");
            wrap.setAttribute("data-ut-val", `${pctVal.toFixed(1)}%`);
            wrap.setAttribute("data-ut-body", `${gDetail} · ${g.threshold || ""}`);
            wrap.setAttribute("data-ut-tone", g.status === "pass" ? "live" : (g.status === "fail" ? "sec" : "sre"));
          }
          const metas = row.querySelectorAll(".ov-guard-meta span");
          if (metas[0] && gDetail) metas[0].textContent = gDetail;
          if (metas[1] && g.threshold) metas[1].textContent = g.threshold;
          row.style.cursor = "pointer";
          setDrawerAttrs(row, {
            title: g.title || g.code || "안전 가드",
            badge: lbl,
            tone: g.status === "pass" ? "live" : (g.status === "fail" ? "sec" : "sre"),
            meta: "안전 통제 현황 · 결정론적 안전 가드",
            facts: ovFormatKv([
              ["평가 상태", g.status === "pass" ? "통과" : (g.status === "fail" ? "위반 감지" : "추적 중")],
              ["측정 비율", `${pctVal.toFixed(1)}%`],
              ["관측 근거", gDetail || "실측 집계"],
              ["안전 임계치", g.threshold || "-"],
            ]),
            tech: ovFormatKv([
              ["가드 코드", g.code || ""],
              ["항목 식별자", `guard:${g.code || idx}`],
            ]),
            body: `${g.title || "안전 가드"} 평가 결과입니다. ${gDetail} (${g.threshold || ""})`,
            itemId: `guard:${g.code || idx}`,
            href: ovBuildItemUrl("audit", `guard:${g.code || idx}`),
            hrefLabel: "운영 이력에서 근거 확인 →",
          });
        });

        const hilEl = document.getElementById("ovCtrlHilCount");
        if (hilEl) {
          hilEl.textContent = typeof sig.hil_pending === "number" ? `${sig.hil_pending.toLocaleString()}건 →` : "미측정";
        }
        const factItems = sec.querySelectorAll(".ov-fact-list .ov-fact-link");
        if (factItems[1]) {
          const lblSpan = factItems[1].querySelector("span:first-child");
          const bdgSpan = factItems[1].querySelector(".cs-badge");
          if (typeof sig.baseline_violated === "number") {
            if (lblSpan) lblSpan.textContent = "2. 기준선 규칙 위반";
            if (bdgSpan) bdgSpan.textContent = `${sig.baseline_violated.toLocaleString()}건 →`;
          } else {
            if (lblSpan) lblSpan.textContent = "2. 활성 거버넌스 규칙";
            if (bdgSpan) bdgSpan.textContent = `규칙 ${fmtNum(cat.rules)}개 →`;
          }
        }
        if (factItems[2]) {
          const bdgSpan = factItems[2].querySelector(".cs-badge");
          const unattrCnt = typeof sig.unattributed_count === "number" ? sig.unattributed_count : null;
          if (bdgSpan) bdgSpan.textContent = unattrCnt !== null ? `${unattrCnt.toLocaleString()}건` : "미측정";
          setDrawerAttrs(factItems[2], {
            title: unattrCnt !== null ? `미귀속 상태 변경 ${unattrCnt.toLocaleString()}건` : "미귀속 상태 변경 (미측정)",
            badge: unattrCnt !== null ? `${unattrCnt.toLocaleString()}건` : "미측정",
            tone: unattrCnt && unattrCnt > 0 ? "sre" : "live",
            meta: "안전 통제 현황 · 미귀속 변경 추적",
            facts: ovFormatKv([
              ["미귀속 건수", `${fmtNum(unattrCnt)}건`],
              ["안전 정책 위반", `${esc}건`],
              ["누적 감사 이벤트", `${fmtNum(mat.total_events)}건`],
              ["담당 에이전트", "운영 이력 (Saga)"],
            ]),
            tech: ovFormatKv([
              ["가드 코드", "unattributed_effect_guard"],
              ["항목 식별자", "signal:unattributed"],
            ]),
            body: "운영 이력과 온톨로지 기준선 평가에서 소유 영역 귀속 정보를 대조한 결과입니다. 미귀속 항목은 다른 영역에 임의로 합산하지 않습니다.",
            itemId: "signal:unattributed",
            href: ovBuildItemUrl("audit", "signal:unattributed"),
            hrefLabel: "감사 로그에서 추적 →",
          });
        }

        const asideCards = sec.querySelectorAll("aside .ov-inspector-card");
        if (asideCards[1]) {
          const titleSpan = asideCards[1].querySelector(".insp-title .ov-icon-row > span");
          if (titleSpan) titleSpan.textContent = "벤치마크 · 거버넌스 검증 (실측)";
          const kvLabels = asideCards[1].querySelectorAll(".insp-kv > span");
          const kvs = asideCards[1].querySelectorAll(".insp-kv strong");
          if (kvLabels[0]) kvLabels[0].textContent = "벤치마크 검증 총건수";
          if (kvLabels[1]) kvLabels[1].textContent = "검증 통과 현황";
          if (kvLabels[2]) kvLabels[2].textContent = "안전 정책 위반";
          if (kvLabels[3]) kvLabels[3].textContent = "등록 실행 조치";
          if (kvs[0]) kvs[0].textContent = typeof cat.benchmark_validations === "number" ? `${cat.benchmark_validations.toLocaleString()}건` : "미측정";
          if (kvs[1]) kvs[1].textContent = typeof cat.benchmark_validations === "number" ? `${fmtNum(cat.benchmark_passed)} / ${cat.benchmark_validations.toLocaleString()} 통과` : "미측정";
          if (kvs[2]) kvs[2].textContent = `정책 위반 ${esc}건`;
          if (kvs[3]) kvs[3].textContent = typeof cat.action_types === "number" ? `${cat.action_types.toLocaleString()}개` : "미측정";
        }
        if (asideCards[2]) {
          const blocks = asideCards[2].querySelectorAll(".ov-dist-block");
          const hasTotal = typeof cp.total === "number" && cp.total > 0;
          const vals = hasTotal ? [cp.auto_pct || 0, cp.approval_pct || 0, cp.deferred_pct || 0] : [null, null, null];
          blocks.forEach((blk, idx) => {
            const pct = vals[idx];
            const mono = blk.querySelector(".cell-mono");
            if (mono) mono.textContent = pct !== null ? `${pct.toFixed(1)}%` : "미측정";
            const bar = blk.querySelector(".ov-bar-fill");
            if (bar) bar.style.width = pct !== null ? `${Math.min(100, Math.max(1, pct))}%` : "0%";
            const rail = blk.querySelector(".ov-bar-rail");
            if (rail) rail.classList.toggle("cs-track-unmeasured", pct === null);
          });
        }
        applyDeepLinkSelection("control-assurance", { fromHydration: true });
        if (window.fdaiV4I18n && typeof window.fdaiV4I18n.isEn === "function" && window.fdaiV4I18n.isEn()) {
          if (typeof window.fdaiV4I18n.applyLocale === "function") {
            window.fdaiV4I18n.applyLocale("en", sec);
          } else if (typeof window.fdaiV4I18n.apply === "function") {
            window.fdaiV4I18n.apply("en", sec);
          }
        }
      }

      function buildMiniRatioSpark(svgEl, pct, colorVar, label) {
        if (!svgEl) return;
        svgEl.setAttribute("aria-label", label || "실측 비율");
        if (typeof pct !== "number" || !Number.isFinite(pct)) {
          buildNeutralSparkline(svgEl, label || "미측정");
          return;
        }
        const clamped = Math.max(0, Math.min(100, pct));
        const fillW = Math.round((clamped / 100) * 172);
        const frag = document.createDocumentFragment();
        frag.appendChild(createSvgEl("rect", { x: "4", y: "14", width: "172", height: "8", rx: "4", fill: "var(--cs-hairline)" }));
        if (fillW > 0) {
          frag.appendChild(createSvgEl("rect", { x: "4", y: "14", width: String(fillW), height: "8", rx: "4", fill: colorVar || "var(--sig-live)" }));
        }
        svgEl.replaceChildren(frag);
      }

      function ovCollectorStatusKo(raw) {
        const k = String(raw || "").trim().toLowerCase();
        if (k === "disabled") return "비활성";
        if (k === "enabled" || k === "active" || k === "completed" || k === "ok" || k === "running") return "정상 활성";
        if (k === "degraded" || k === "partial") return "부분 수집";
        if (k === "unconfigured" || k === "missing" || !k) return "미설정";
        if (k === "failed" || k === "error") return "오류";
        return raw;
      }

      function ovPeriodLabelKo(p) {
        const k = String(p || "").trim().toLowerCase();
        if (k === "1m") return "최근 1분";
        if (k === "15m") return "최근 15분";
        if (k === "1h") return "최근 1시간";
        if (k === "24h" || k === "1d") return "최근 24시간";
        if (k === "7d") return "최근 7일";
        if (k === "30d") return "최근 30일";
        if (k === "90d") return "최근 90일";
        return k ? `최근 ${k}` : "최근 30일";
      }

      function applyLiveVerticals(data) {
        const sec = document.querySelector('.panel-view[data-panel-id="verticals"]');
        if (!sec) return;
        const verts = data.verticals || {};
        const attr = typeof data.attributed_events === "number" ? data.attributed_events : 0;
        const unattr = typeof data.unattributed_events === "number" ? data.unattributed_events : 0;
        const total = attr + unattr;
        const attrPct = typeof data.attribution_rate_pct === "number" ? data.attribution_rate_pct : null;
        const periodTag = (data.filters && data.filters.period) || "30d";
        const periodKo = ovPeriodLabelKo(periodTag);
        setBadgeWithDot(sec.querySelector(".ov-evidence-bar > .cs-badge"), "cs-badge tone-live", `${periodKo} 실측`);

        const barSpans = sec.querySelectorAll(".ov-evidence-bar > span");
        if (barSpans[1]) {
          barSpans[1].replaceChildren(
            document.createTextNode("귀속 완료: "),
            createEl("strong", "", `${attr.toLocaleString()} / ${total.toLocaleString()}건 (${fmtPct(attrPct)})`)
          );
        }
        if (barSpans[2]) {
          barSpans[2].replaceChildren(
            document.createTextNode("미귀속 별도 분리: "),
            createEl("strong", "", `${unattr.toLocaleString()}건`)
          );
        }

        const r = verts.resilience || {};
        const cs = verts["change-safety"] || {};
        const cg = verts["cost-governance"] || {};
        const cgStatusKo = cg.collector_status_label_ko || ovCollectorStatusKo(cg.collector_status || "disabled");

        const cardR = sec.querySelector('[data-vert-key="resilience"]');
        if (cardR) {
          setBadgeWithDot(cardR.querySelector(".cs-badge"), "cs-badge tone-sre", `장애 ${fmtNum(r.open_risks)}건`);
          const sub = cardR.querySelector(".cell-muted");
          if (sub) sub.textContent = "핵심 지표: 규칙 준수율";
          const num = cardR.querySelector(".ov-vertical-num");
          if (num) num.textContent = fmtPct(r.auto_rate_pct);
          buildMiniRatioSpark(cardR.querySelector("svg.kpi-spark"), r.auto_rate_pct, "var(--sig-live)", "서비스 복원력 규칙 준수율");
          const foots = cardR.querySelectorAll(".kpi-foot span");
          if (foots[0]) foots[0].textContent = `준수 ${fmtNum(r.compliant_or_auto)} / ${fmtNum(r.observed_events)}건`;
          if (foots[1]) foots[1].textContent = `위반 ${fmtNum(r.violated_rules)}건`;
        }
        const cardCs = sec.querySelector('[data-vert-key="change-safety"]');
        if (cardCs) {
          setBadgeWithDot(cardCs.querySelector(".cs-badge"), "cs-badge tone-human", `위반 ${fmtNum(cs.violated_rules)}건`);
          const sub = cardCs.querySelector(".cell-muted");
          if (sub) sub.textContent = "핵심 지표: 규칙 준수율";
          const num = cardCs.querySelector(".ov-vertical-num");
          if (num) num.textContent = fmtPct(cs.auto_rate_pct);
          buildMiniRatioSpark(cardCs.querySelector("svg.kpi-spark"), cs.auto_rate_pct, "var(--sig-human)", "변경 안전 규칙 준수율");
          const foots = cardCs.querySelectorAll(".kpi-foot span");
          if (foots[0]) foots[0].textContent = `준수 ${fmtNum(cs.compliant_or_auto)} / ${fmtNum(cs.observed_events)}건`;
          if (foots[1]) foots[1].textContent = `정책 위반 ${fmtNum(cs.policy_escapes)}건`;
        }
        const cardCg = sec.querySelector('[data-vert-key="cost-governance"]');
        if (cardCg) {
          setBadgeWithDot(cardCg.querySelector(".cs-badge"), cg.cost_observations > 0 ? "cs-badge tone-live" : "cs-badge", `수집기 ${cgStatusKo}`);
          const sub = cardCg.querySelector(".cell-muted");
          if (sub) sub.textContent = cg.cost_observations > 0 ? "핵심 지표: 실측 비용 관측 건수" : "핵심 지표: 비용 수집기 상태";
          const num = cardCg.querySelector(".ov-vertical-num");
          if (num) num.textContent = cg.cost_observations > 0 ? `${fmtNum(cg.cost_observations)}건` : "미수집";
          buildMiniRatioSpark(cardCg.querySelector("svg.kpi-spark"), cg.t0_savings_pct, "var(--sig-sre)", "무토큰 규칙 처리율");
          const foots = cardCg.querySelectorAll(".kpi-foot span");
          if (foots[0]) foots[0].textContent = `분석 실행 ${fmtNum(cg.cost_runs)}회 · 평가 ${fmtNum(cg.observed_events)}건`;
          if (foots[1]) foots[1].textContent = `규칙 절감 ${fmtPct(cg.t0_savings_pct)}`;
        }

        liveVertDetails = {
          resilience: {
            title: "서비스 복원력 · 실측 성과",
            desc: "운영 장애 기록과 규칙 점검 결과에서 서비스 복원력 영역을 실시간 집계했습니다.",
            link: "/operations/incidents",
            linkText: "장애 대응 열기 →",
            metrics: [
              ["관측 이벤트", `${fmtNum(r.observed_events)}건`],
              ["규칙 준수", `${fmtNum(r.compliant_or_auto)}건 (${fmtPct(r.auto_rate_pct)})`],
              ["기준선 위반", `${fmtNum(r.violated_rules)}건`],
              ["미해결 장애", `${fmtNum(r.open_risks)}건`],
            ],
          },
          "change-safety": {
            title: "변경 안전 · 실측 성과",
            desc: "권한·태그·정책 기준선 평가와 안전 정책 위반 0건 기준을 대조한 결과입니다.",
            link: "/governance/promotion-gates",
            linkText: "자동화 적용 심사 열기 →",
            metrics: [
              ["관측 이벤트", `${fmtNum(cs.observed_events)}건`],
              ["규칙 준수", `${fmtNum(cs.compliant_or_auto)}건 (${fmtPct(cs.auto_rate_pct)})`],
              ["기준선 위반", `${fmtNum(cs.violated_rules)}건`],
              ["정책 위반", `${fmtNum(cs.policy_escapes)}건`],
            ],
          },
          "cost-governance": {
            title: "비용 거버넌스 · 실측 성과",
            desc: "비용 분석 실행 기록과 무토큰 규칙 처리 절감률을 실시간 집계했습니다.",
            link: "/overview/cost-governance",
            linkText: "비용 거버넌스 열기 →",
            metrics: [
              ["비용 분석 실행", `${fmtNum(cg.cost_runs)}회 (${cgStatusKo})`],
              ["비용 관측 건수", cg.cost_observations > 0 ? `${fmtNum(cg.cost_observations)}건` : "미수집"],
              ["무토큰 규칙 비율", fmtPct(cg.t0_savings_pct)],
              ["청구 검증 절감", "미수집"],
            ],
          },
        };
        renderVerticalDetail(activeVerticalKey);

        const tbody = sec.querySelector("#tbl-ov-verticals tbody") || sec.querySelector("table.cs-table tbody");
        if (tbody) {
          const rowsSpec = [
            {
              key: "resilience",
              name: "서비스 복원력",
              ev: fmtNum(r.observed_events),
              comp: fmtNum(r.compliant_or_auto),
              rate: fmtPct(r.auto_rate_pct),
              riskTone: "tone-sre",
              riskLabel: `${fmtNum(r.open_risks)}건`,
              sav: "해당 없음",
              href: "/operations/incidents",
              body: `전체 장애 ${fmtNum(r.incidents_total)}건 중 진행 ${fmtNum(r.open_risks)}건, 규칙 위반 ${fmtNum(r.violated_rules)}건이 기록되었습니다.`,
            },
            {
              key: "change-safety",
              name: "변경 안전",
              ev: fmtNum(cs.observed_events),
              comp: fmtNum(cs.compliant_or_auto),
              rate: fmtPct(cs.auto_rate_pct),
              riskTone: "tone-human",
              riskLabel: `${fmtNum(cs.violated_rules)}건`,
              sav: "해당 없음",
              href: "/governance/promotion-gates",
              body: `안전 정책 위반 ${fmtNum(cs.policy_escapes)}건 · 변경 안전 규칙 위반 ${fmtNum(cs.violated_rules)}건이 추적 중입니다.`,
            },
            {
              key: "cost-governance",
              name: "비용 거버넌스",
              ev: fmtNum(cg.observed_events),
              comp: fmtNum(cg.compliant_or_auto),
              rate: fmtPct(cg.auto_rate_pct),
              riskTone: "tone-live",
              riskLabel: `${fmtNum(cg.open_risks)}건`,
              sav: cg.cost_observations > 0 ? `${fmtNum(cg.cost_observations)}건` : "미수집",
              href: "/overview/cost-governance",
              body: `비용 분석 실행 ${fmtNum(cg.cost_runs)}회 기록 · 수집기 상태: ${cgStatusKo}`,
            },
            {
              key: "unattributed",
              name: "미귀속 (별도 분리)",
              muted: true,
              ev: fmtNum(unattr),
              comp: "-",
              rate: "분리됨",
              riskTone: "",
              riskLabel: "귀속 대기",
              sav: "미측정",
              href: "/governance/ontology",
              body: "소유 영역이 아직 지정되지 않은 이벤트는 다른 영역에 합산하지 않고 별도 분리해 관리합니다.",
            },
          ];
          const frag = document.createDocumentFragment();
          rowsSpec.forEach((row, idx) => {
            const tr = document.createElement("tr");
            tr.tabIndex = 0;
            const rKey = row.key || (idx === 1 ? "change-safety" : idx === 2 ? "cost-governance" : "unattributed");
            tr.setAttribute("data-vert-row", rKey);
            if (rKey === activeVerticalKey) tr.classList.add("is-active");
            tr.appendChild(createEl("td", row.muted ? "cell-muted" : "cell-strong", row.name));
            tr.appendChild(createEl("td", "cell-mono", row.ev));
            tr.appendChild(createEl("td", "cell-mono", row.comp));
            tr.appendChild(createEl("td", "cell-mono", row.rate));
            const tdRisk = document.createElement("td");
            const isWarnRisk = row.riskTone === "tone-sre" || row.riskTone === "tone-human";
            if (isWarnRisk) {
              tdRisk.appendChild(createEl("span", `cs-badge ${row.riskTone}`.trim(), row.riskLabel));
            } else {
              const stEl = createEl("span", "cs-status-inline");
              setInlineStatus(stEl, row.riskTone === "tone-live" ? "live" : "auto", row.riskLabel);
              tdRisk.appendChild(stEl);
            }
            tr.appendChild(tdRisk);
            tr.appendChild(createEl("td", row.muted ? "cell-muted" : "cell-mono", row.sav));
            const tdAct = document.createElement("td");
            const vItemId = `vertical:${rKey}`;
            const vTone = row.riskTone ? row.riskTone.replace("tone-", "") : "neutral";
            const vHref = rKey === "resilience"
              ? ovBuildItemUrl("incidents", "")
              : rKey === "change-safety"
                ? ovBuildItemUrl("promotion-gates", "")
                : rKey === "cost-governance"
                  ? ovBuildItemUrl("cost-governance", "")
                  : ovBuildItemUrl("ontology", "");
            tdAct.appendChild(makeDrawerButton("영역 상세", {
              title: `${row.name} 운영 성과 상세`,
              badge: row.rate,
              tone: vTone,
              meta: `영역별 성과 · ${periodKo} 실측 집계`,
              facts: ovFormatKv([
                ["운영 영역", row.name],
                ["관측 이벤트", `${row.ev}건`],
                ["규칙 준수", `${row.comp}건`],
                ["준수 비율", row.rate],
                ["리스크 / 위반", row.riskLabel],
                ["비용 / 절감", row.sav],
              ]),
              tech: ovFormatKv([
                ["항목 식별자", vItemId],
                ["영역 키", rKey],
                ["조회 기간", periodTag],
              ]),
              body: row.body,
              itemId: vItemId,
              href: vHref,
              hrefLabel: "관련 화면 열기 →",
            }));
            tr.appendChild(tdAct);
            frag.appendChild(tr);
          });
          const emptyTr = createEl("tr", "empty-row");
          emptyTr.setAttribute("data-empty-row", "tbl-ov-verticals");
          emptyTr.hidden = true;
          const emptyTd = createEl("td", "", "검색 조건과 일치하는 운영 영역이 없습니다.");
          emptyTd.colSpan = 7;
          emptyTr.appendChild(emptyTd);
          frag.appendChild(emptyTr);
          tbody.replaceChildren(frag);
          window.fdaiV4Table?.initSortable(document.getElementById("tbl-ov-verticals"));
        }
        applyDeepLinkSelection("verticals", { fromHydration: true });
      }

      function applyLiveCostGovernance(data) {
        const sec = document.querySelector('.panel-view[data-panel-id="cost-governance"]');
        if (!sec) return;
        const set = (id, v) => { const el = document.getElementById(id); if (el && v != null) el.textContent = String(v); };
        const avail = data.availability || {};
        const sum = data.summary || {};
        const receipts = Array.isArray(data.receipts) ? data.receipts : [];
        const groups = Array.isArray(data.inventory_groups) ? data.inventory_groups : [];
        const budgetOpts = Array.isArray(data.budget_options) ? data.budget_options : [];
        const dailyRuns = Array.isArray(data.daily_runs) ? data.daily_runs : [];
        const collectorUp = data.collector_available === true;
        const statusKo = avail.latest_status_label_ko || ovCollectorStatusKo(avail.latest_status || "disabled");

        const callout = document.getElementById("ovCostUnmeasuredCallout");
        if (callout) {
          callout.hidden = collectorUp;
          const desc = document.getElementById("ovCostUnmeasuredDesc");
          if (desc) {
            const rgCnt = groups.reduce((a, g) => a + Number(g.resource_count || 0), 0);
            desc.textContent = `미수집 과금·예산·절감 금액은 0원으로 추정하지 않고 미수집으로 유지합니다. 현재 비용 분석 실행 ${fmtNum(sum.total_runs)}회와 관측 리소스 ${fmtNum(rgCnt)}개 스코프를 확인 중입니다.`;
          }
        }

        // Replace budget/scope dropdown with real PostgreSQL scopes & resource groups (zero sample subscription names)
        const budgetSel = document.getElementById("ovCostBudgetSelect");
        if (budgetSel) {
          const pairs = budgetOpts.length
            ? budgetOpts.map((o) => {
                const rawLbl = String(o.label || o.id || "전체 실측 스코프");
                const cleanLbl = rawLbl
                  .replace(/\bdisabled\b/gi, "비활성")
                  .replace(/구독 스코프\s+([0-9a-f-]{8,})\.\.\./i, (_m, sub) => {
                    const shortSub = window.fdaiV4Humanize?.shortSubscription ? window.fdaiV4Humanize.shortSubscription(sub) : `구독 ${sub.slice(0, 8)}…`;
                    return shortSub;
                  });
                return [String(o.id || "all"), cleanLbl];
              })
            : [["all", `전체 실측 스코프 (분석 실행 ${fmtNum(sum.total_runs)}회)`]];
          if (activeCostBudget && activeCostBudget !== "all" && !pairs.some(([val]) => val === activeCostBudget)) {
            pairs.push([activeCostBudget, `스코프: ${activeCostBudget}`]);
          }
          restoreSelectOptions(budgetSel, pairs, activeCostBudget);
          activeCostBudget = budgetSel.value || "all";
        }

        // Update top evidence bar freshness & source metadata (quiet inline status; callout owns primary alert)
        const evBar = sec.querySelector(".ov-evidence-bar");
        if (evBar) {
          const freshBadge = document.getElementById("ovCostEvBadge");
          setInlineStatus(
            freshBadge,
            collectorUp ? "live" : "sre",
            collectorUp ? "수집기 활성" : `수집기 ${statusKo}`
          );
          const evSrcEl = document.getElementById("ovCostSourceMeta");
          if (evSrcEl) {
            const latestTs = avail.latest_recorded_at ? ovHumanize.timestamp(avail.latest_recorded_at) : "기록 없음";
            evSrcEl.replaceChildren(
              document.createTextNode("출처: "),
              createEl("span", "", avail.source_label_ko || "비용 분석 실행 원장"),
              document.createTextNode(` · 최근 ${latestTs}`)
            );
          }
        }

        // Update Surface 1 description & header badge (concise, no repeated defensive copy)
        const ovDesc = sec.querySelector('[data-cost-pane="overview"] .surface-card .card-desc');
        if (ovDesc) {
          ovDesc.textContent = collectorUp
            ? "실측 비용 분석 실행 및 관측·권고 추이를 표시합니다."
            : "비용 분석 실행 이력과 관측 리소스 스코프 분포를 표시합니다.";
        }
        const headerBadge = sec.querySelector('[data-cost-pane="overview"] .surface-card .card-head .cs-badge');
        setBadgeWithDot(
          headerBadge,
          collectorUp ? "cs-badge tone-live" : "cs-badge",
          collectorUp
            ? `관측 ${fmtNum(sum.observation_count)}건 · 권고 ${fmtNum(sum.recommendation_count)}건`
            : `분석 실행 ${fmtNum(sum.total_runs)}회 · ${statusKo}`
        );

        const rgTotal = groups.reduce((a, g) => a + Number(g.resource_count || 0), 0);
        const llmRef = data.llm_cross_reference || {};
        const finLabels = sec.querySelectorAll('[data-cost-pane="overview"] .ov-fin-metrics .ov-fin-metric > span');
        if (!collectorUp && finLabels.length >= 4) {
          finLabels[0].textContent = "청구 관측 지출 (FOCUS)";
          finLabels[1].textContent = "관측 리소스 스코프 (실측)";
          finLabels[2].textContent = "AI 모델 누적 비용 (실측)";
          finLabels[3].textContent = "비용 분석 실행 (실측)";
        } else if (collectorUp && finLabels.length >= 4) {
          finLabels[0].textContent = "실측 비용 관측";
          finLabels[1].textContent = "연결된 예산 수";
          finLabels[2].textContent = "절감 권고 후보";
          finLabels[3].textContent = "완료된 분석 실행";
        }

        set("ovCostTrendTitle", collectorUp
          ? `실측 비용 분석 실행 ${fmtNum(sum.total_runs)}회`
          : `관측 리소스 그룹 분포 (${groups.length}개 스코프 · ${fmtNum(rgTotal)}개 리소스)`);
        set("ovCostObserved", collectorUp ? `${fmtNum(sum.observation_count)}건` : "미측정 (통화 미수집)");
        set("ovCostForecast", collectorUp ? `${fmtNum(sum.budget_count)}개 예산` : `${fmtNum(rgTotal)}개 (${groups.length}그룹)`);
        set("ovCostCandidate", collectorUp ? `${fmtNum(sum.recommendation_count)}건` : `${fmtUsd(llmRef.cost_usd)} (${fmtNum(llmRef.invocations)}회)`);
        set("ovCostVerified", collectorUp ? `${fmtNum(sum.completed_runs)}건` : `${fmtNum(sum.total_runs)}회 (${statusKo})`);
        const spendHeadLabel = sec.querySelector('[data-cost-pane="overview"] .ov-dist-head > span:first-child');
        if (spendHeadLabel) {
          spendHeadLabel.textContent = "관측 리소스 그룹별 분포 (실측)";
        }
        set("ovSpendTotal", `${fmtNum(rgTotal)}개 관측 리소스`);

        // Rebuild #ovCostTrendSvg from real PostgreSQL data (inventory groups when FOCUS collector is disabled, daily runs when active)
        const costSvg = document.getElementById("ovCostTrendSvg");
        if (costSvg) {
          setSvgViewBox(costSvg, 680, 205);
          const frag = document.createDocumentFragment();
          frag.appendChild(createSvgEl("line", { x1: 48, y1: 168, x2: 652, y2: 168, stroke: "var(--cs-hairline)" }));
          frag.appendChild(createSvgEl("line", { x1: 48, y1: 100, x2: 652, y2: 100, stroke: "var(--cs-hairline-soft)", "stroke-dasharray": "3 4" }));
          frag.appendChild(createSvgEl("line", { x1: 48, y1: 36, x2: 652, y2: 36, stroke: "var(--cs-hairline-soft)", "stroke-dasharray": "3 4" }));
          const useGroupChart = !collectorUp && groups.length >= 2;
          const chartRows = useGroupChart
            ? groups.slice(0, 6).map((g) => ({
                label: (g.group && g.group !== "unscoped") ? String(g.group) : "구독·전역 스코프",
                val: Number(g.resource_count || 0),
                unit: "개",
                meta: `관측 리소스 스코프 · FOCUS 수집기 ${statusKo}`,
              }))
            : dailyRuns.map((d) => ({
                label: String(d.label || ""),
                val: Number(d.runs || 0),
                unit: "회",
                meta: `비활성 ${d.disabled_runs || 0}회 · 관측 ${d.observations || 0}건`,
              }));
          const cap = createSvgEl("text", { x: 648, y: 24, "text-anchor": "end", fill: "var(--cs-text-soft)", "font-size": 12 });
          cap.textContent = useGroupChart
            ? "리소스 그룹별 관측 규모 (실측 · 과금 금액 미수집)"
            : (collectorUp ? "일별 비용 분석 실행 및 관측 건수" : "일별 비용 분석 실행 이력 (금액 미수집)");
          frag.appendChild(cap);
          if (chartRows.length) {
            const maxVal = Math.max(...chartRows.map((d) => d.val), 4) * 1.18;
            const nRows = chartRows.length;
            const barW = Math.min(58, Math.max(28, Math.floor(420 / Math.max(nRows, 1))));
            const gap = nRows <= 2 ? 48 : Math.max(18, Math.floor((540 - barW * nRows) / Math.max(nRows, 1)));
            const totalW = nRows * barW + Math.max(0, nRows - 1) * gap;
            const startX = Math.max(58, 48 + (604 - totalW) / 2);
            let peakIdx = -1;
            let peakVal = 0;
            chartRows.forEach((d, i) => {
              if (d.val > peakVal) { peakVal = d.val; peakIdx = i; }
            });
            chartRows.forEach((d, idx) => {
              const h = Math.max(8, (d.val / maxVal) * 124);
              const x = startX + idx * (barW + gap);
              const y = 168 - h;
              const isPeak = idx === peakIdx && peakVal > 0;
              const shortLbl = d.label.length > 13 ? `${d.label.slice(0, 12)}…` : d.label;
              frag.appendChild(createSvgEl("rect", {
                class: "cs-ut-chart-bar",
                x: x.toFixed(1),
                y: y.toFixed(1),
                width: barW,
                height: h.toFixed(1),
                rx: 3,
                fill: isPeak ? "var(--sig-live)" : "var(--sig-auto)",
                "fill-opacity": isPeak ? "0.92" : "0.78",
                "data-ut-title": useGroupChart ? `${d.label} · 관측 리소스` : `${d.label} · 비용 분석 실행`,
                "data-ut-val": `${d.val.toLocaleString()}${d.unit}`,
                "data-ut-meta": d.meta,
                "data-ut-tone": isPeak ? "live" : "auto",
              }));
              const vTxt = createSvgEl("text", {
                x: (x + barW / 2).toFixed(1), y: (y - 5).toFixed(1), "text-anchor": "middle",
                fill: "var(--cs-text)", "font-size": 12,
                ...(isPeak ? { "font-weight": "600" } : {}),
              });
              vTxt.textContent = `${d.val.toLocaleString()}${d.unit}`;
              const lTxt = createSvgEl("text", {
                x: (x + barW / 2).toFixed(1), y: 188, "text-anchor": "middle",
                fill: isPeak ? "var(--cs-text)" : "var(--cs-text-soft)", "font-size": 12,
                ...(isPeak ? { "font-weight": "600" } : {}),
              });
              lTxt.textContent = shortLbl;
              frag.append(vTxt, lTxt);
            });
            costSvg.replaceChildren(frag);
            attachSvgCrosshair(costSvg, { minX: 48, maxX: 652, topY: 32, botY: 168 });
          } else {
            const emptyTxt = createSvgEl("text", { x: 350, y: 108, "text-anchor": "middle", fill: "var(--cs-text-soft)", "font-size": 13 });
            emptyTxt.textContent = "아직 기록된 비용 분석 실행 이력이 없습니다. 수집기 설정을 확인하세요.";
            frag.appendChild(emptyTxt);
            costSvg.replaceChildren(frag);
          }
        }

        const effTab = sec.querySelector('[data-cost-surface="efficiency"]');
        if (effTab) effTab.textContent = `분석 실행 이력 (${receipts.length})`;
        const caseTab = sec.querySelector('[data-cost-surface="cases"]');
        if (caseTab) caseTab.textContent = `최적화 케이스 (${fmtNum(sum.recommendation_count)})`;
        const outTab = sec.querySelector('[data-cost-surface="outcomes"]');
        if (outTab) outTab.textContent = `청구 검증 성과 (${fmtNum(sum.completed_runs)})`;

        // Update Surface 1 lower section headings & cards (zero sample cards even when empty)
        const candTitle = sec.querySelector('[data-cost-pane="overview"] section[data-ov-section="idle-candidates"] .card-title, [data-cost-pane="overview"] section[aria-label*="유휴"] .card-title');
        const candDesc = sec.querySelector('[data-cost-pane="overview"] section[data-ov-section="idle-candidates"] .card-desc, [data-cost-pane="overview"] section[aria-label*="유휴"] .card-desc');
        if (candTitle) candTitle.textContent = collectorUp ? "비용 분석 영수증 및 관측 스코프 (실측)" : "비용 분석 실행 영수증 · 관측 리소스 스코프";
        if (candDesc) candDesc.textContent = "비용 분석 실행 원장과 온톨로지 리소스 원장의 실측 기록입니다.";

        const candGrid = sec.querySelector('[data-cost-pane="overview"] .ov-grid-2');
        if (candGrid) {
          const frag = document.createDocumentFragment();
          const latestCards = receipts.slice(0, 2);
          latestCards.forEach((rc) => {
            const runShort = String(rc.run_id || "").slice(0, 24);
            const runItemId = `cost-run:${rc.run_id || runShort}`;
            const statusKo = ovCollectorStatusKo(rc.status || "disabled");
            const timeKo = ovHumanize.timestamp(rc.recorded_at);
            const btn = createEl("button", "kanban-card");
            btn.type = "button";
            setDrawerAttrs(btn, {
              title: `비용 분석 실행 · ${rc.scope_label || "전체 스코프"}`,
              badge: statusKo,
              tone: rc.status === "completed" ? "live" : "neutral",
              meta: `비용 거버넌스 · ${timeKo}`,
              facts: ovFormatKv([
                ["대상 스코프", rc.scope_label || "-"],
                ["실행 상태", statusKo],
                ["관측 레코드", `${fmtNum(rc.observation_count)}건`],
                ["절감 권고", `${fmtNum(rc.recommendation_count)}건`],
                ["기록 시각", timeKo],
              ]),
              tech: ovFormatKv([
                ["항목 식별자", runItemId],
                ["실행 ID", rc.run_id || ""],
                ["패키지 / 환경", `${rc.package_id || "cost-governance"} (${rc.venue || "local"})`],
                ["기록 시각 (UTC)", rc.recorded_at || ""],
              ]),
              body: "비용 분석 실행 원장에 기록된 실제 수행 결과입니다. FOCUS 비용 수집기가 비활성 상태일 때는 금액을 0으로 추정하지 않습니다.",
              itemId: runItemId,
              href: ovBuildItemUrl("settings-integrations", ""),
              hrefLabel: "비용 수집기 연동 설정 →",
            });

            const top = createEl("div", "wb-item-top");
            const left = createEl("span", "ov-icon-row");
            const ico = createEl("img", "ov-az-ico");
            ico.src = "/azure-icons/monitor.svg";
            ico.alt = "";
            ico.setAttribute("aria-hidden", "true");
            left.append(ico, createEl("span", "", rc.scope_label || runShort));
            const bdg = createEl("span", `cs-badge ${rc.status === "completed" ? "tone-live" : ""}`.trim(), statusKo);
            top.append(left, bdg);
            const sub = createEl("div", "wb-item-sub", `관측 ${fmtNum(rc.observation_count)}건 · 권고 ${fmtNum(rc.recommendation_count)}건 · ${timeKo}`);
            btn.append(top, sub);
            frag.appendChild(btn);
          });
          groups.slice(0, 2).forEach((g) => {
            const grpName = (g.group && g.group !== "unscoped") ? g.group : "구독·전역 스코프";
            const grpItemId = `cost-scope:${grpName}`;
            const btn = createEl("button", "kanban-card");
            btn.type = "button";
            setDrawerAttrs(btn, {
              title: `${grpName} · 관측 리소스 스코프`,
              badge: `${fmtNum(g.resource_count)}개 리소스`,
              tone: "live",
              meta: "비용 거버넌스 · 온톨로지 리소스 스코프",
              facts: ovFormatKv([
                ["리소스 그룹", grpName],
                ["관측 리소스", `${fmtNum(g.resource_count)}개`],
                ["비용 수집 상태", collectorUp ? "활성 (수집 중)" : "비활성 (금액 미수집)"],
              ]),
              tech: ovFormatKv([
                ["항목 식별자", grpItemId],
                ["출처 원장", ovHumanize.tableName("ontology_resource")],
              ]),
              body: "실제 온톨로지 원장에서 관측 중인 Azure 리소스 그룹입니다. FOCUS 비용 내보내기가 연결되면 그룹별 실제 청구 금액이 자동 매핑됩니다.",
              itemId: grpItemId,
              href: ovBuildItemUrl("resources", grpName),
              hrefLabel: "리소스 현황에서 보기 →",
            });

            const top = createEl("div", "wb-item-top");
            const left = createEl("span", "ov-icon-row");
            const ico = createEl("img", "ov-az-ico");
            ico.src = "/azure-icons/resource-groups.svg";
            ico.alt = "";
            ico.setAttribute("aria-hidden", "true");
            left.append(ico, createEl("span", "", grpName));
            const cntEl = createEl("span", "cs-status-inline");
            setInlineStatus(cntEl, "live", `${fmtNum(g.resource_count)}개`);
            top.append(left, cntEl);
            const sub = createEl("div", "wb-item-sub", `관측 리소스 그룹 · ${collectorUp ? "비용 수집 중" : "비용 수집 대기"}`);
            btn.append(top, sub);
            frag.appendChild(btn);
          });
          if (!frag.childNodes.length) {
            const empty = createEl("div", "cell-muted", "기록된 비용 분석 영수증 및 관측 스코프가 없습니다 (예제 후보 미표시).");
            empty.style.fontSize = "12.5px";
            frag.appendChild(empty);
          }
          candGrid.replaceChildren(frag);
        }

        const spendList = document.getElementById("ovSpendList");
        if (spendList) {
          if (groups.length) {
            const maxCnt = Math.max(...groups.map((g) => Number(g.resource_count || 0)), 1);
            const tones = ["var(--sig-live)", "var(--sig-auto)", "var(--sig-human)", "var(--sig-sre)", "var(--sig-auto)", "var(--sig-live)"];
            const frag = document.createDocumentFragment();
            groups.forEach((g, idx) => {
              const cnt = Number(g.resource_count || 0);
              const pct = Math.max(6, Math.round((cnt / maxCnt) * 100));
              const grpLabel = (g.group && g.group !== "unscoped") ? g.group : "구독·전역 스코프";
              const row = createEl("div", "ov-spend-row");
              row.appendChild(createEl("span", "", grpLabel));
              const rail = createEl("div", "ov-bar-rail");
              const fill = createEl("div", "ov-bar-fill");
              fill.style.width = `${pct}%`;
              fill.style.background = tones[idx % tones.length];
              rail.appendChild(fill);
              row.appendChild(rail);
              row.appendChild(createEl("span", "ov-bar-val", `${cnt}개`));
              frag.appendChild(row);
            });
            spendList.replaceChildren(frag);
          } else {
            const d = createEl("div", "cell-muted", "관측된 리소스 그룹 분포 데이터가 없습니다 (0 대체 금지).");
            d.style.fontSize = "12.5px";
            spendList.replaceChildren(d);
          }
        }

        const njordLabels = sec.querySelectorAll('[data-cost-pane="overview"] aside .ov-inspector-card:first-child .insp-kv > span');
        const njordKvs = sec.querySelectorAll('[data-cost-pane="overview"] aside .ov-inspector-card:first-child .insp-kv strong');
        if (njordLabels.length >= 5) {
          njordLabels[0].textContent = "비용 분석 실행";
          njordLabels[1].textContent = "비용 관측 레코드";
          njordLabels[2].textContent = "절감 권고 건수";
          njordLabels[3].textContent = "관측 스코프";
          njordLabels[4].textContent = "AI 모델 비용 연동";
        }
        if (njordKvs.length >= 5) {
          njordKvs[0].textContent = `${fmtNum(sum.total_runs)}회 (${statusKo})`;
          njordKvs[1].textContent = collectorUp ? `${fmtNum(sum.observation_count)}건` : "미수집 (비활성)";
          njordKvs[2].textContent = collectorUp ? `${fmtNum(sum.recommendation_count)}건` : "미수집";
          njordKvs[3].textContent = `${fmtNum(avail.distinct_scopes)}개 스코프`;
          njordKvs[4].textContent = `AI ${fmtNum(llmRef.invocations)}회 · ${fmtUsd(llmRef.cost_usd)}`;
        }

        const focusCard = sec.querySelector('[data-cost-pane="overview"] aside .ov-inspector-card:nth-child(2)');
        if (focusCard) {
          const fBdg = focusCard.querySelector(".cs-badge");
          if (fBdg) {
            fBdg.className = collectorUp ? "cs-badge tone-live" : "cs-badge";
            fBdg.textContent = collectorUp ? "수집 중" : `미수집 (${statusKo})`;
          }
        }

        // Update Surface 2 (efficiency -> analytics run receipts) title, sortable headers, and rows
        const effTitle = sec.querySelector('[data-cost-pane="efficiency"] .card-title');
        const effDesc = sec.querySelector('[data-cost-pane="efficiency"] .card-desc');
        if (effTitle) effTitle.textContent = `비용 분석 실행 이력 (${receipts.length}건)`;
        if (effDesc) effDesc.textContent = "실제 비용 분석 실행 이력, 대상 스코프, 관측·권고 건수를 표시합니다.";
        const effTbl = document.getElementById("tbl-cost-eff");
        const effThead = sec.querySelector("#tbl-cost-eff thead");
        if (effThead) {
          const htr = document.createElement("tr");
          [
            ["run_id", "실행 ID"],
            ["pkg", "패키지 · 환경"],
            ["scope", "스코프"],
            ["counts", "관측 / 권고"],
            ["time", "기록 시각"],
            ["status", "상태"],
          ].forEach(([key, h]) => {
            const th = createEl("th", "", h);
            th.setAttribute("scope", "col");
            th.setAttribute("data-sort-key", key);
            htr.appendChild(th);
          });
          effThead.replaceChildren(htr);
          if (effTbl) effTbl.dataset.fdaiSortBound = "";
        }
        const effTbody = sec.querySelector("#tbl-cost-eff tbody");
        if (effTbody) {
          const frag = document.createDocumentFragment();
          if (receipts.length) {
            receipts.slice(0, 15).forEach((rc) => {
              const tr = document.createElement("tr");
              const isOk = rc.status === "completed" || rc.status === "succeeded";
              const statusKo = ovCollectorStatusKo(rc.status || "disabled");
              const timeKo = ovHumanize.timestamp(rc.recorded_at);
              const runItemId = `cost-run:${rc.run_id || ""}`;
              tr.setAttribute("data-row-tone", isOk ? "live" : "neutral");
              tr.setAttribute("data-fdai-nav-row", "1");
              tr.tabIndex = 0;
              tr.style.cursor = "pointer";
              setDrawerAttrs(tr, {
                title: `비용 분석 실행 · ${rc.scope_label || "전체 스코프"}`,
                badge: statusKo,
                tone: isOk ? "live" : "neutral",
                meta: `비용 거버넌스 실행 이력 · ${timeKo}`,
                facts: ovFormatKv([
                  ["대상 스코프", rc.scope_label || "-"],
                  ["실행 상태", statusKo],
                  ["관측 레코드", `${fmtNum(rc.observation_count)}건`],
                  ["절감 권고", `${fmtNum(rc.recommendation_count)}건`],
                  ["기록 시각", timeKo],
                ]),
                tech: ovFormatKv([
                  ["항목 식별자", runItemId],
                  ["실행 ID", rc.run_id || ""],
                  ["패키지 / 환경", `${rc.package_id || "cost-governance"} (${rc.venue || "local"})`],
                  ["기록 시각 (UTC)", rc.recorded_at || ""],
                ]),
                body: "비용 거버넌스 분석 실행 이력입니다. FOCUS 비용 수집기 연결 상태에 따라 관측 및 절감 권고가 산출됩니다.",
                itemId: runItemId,
                href: ovBuildItemUrl("settings-integrations", ""),
                hrefLabel: "비용 수집기 연동 설정 →",
              });
              const fullRunId = String(rc.run_id || "");
              const runTd = createEl("td", "cell-strong cell-mono", fullRunId.slice(0, 22));
              if (fullRunId) {
                runTd.title = fullRunId;
                runTd.setAttribute("data-ut-tip", fullRunId);
              }
              tr.appendChild(runTd);
              tr.appendChild(createEl("td", "", `${rc.package_id || "cost-governance"} (${rc.venue || "local"})`));
              tr.appendChild(createEl("td", "cell-mono", rc.scope_label || "-"));
              tr.appendChild(createEl("td", "cell-mono", `관측 ${fmtNum(rc.observation_count)} / 권고 ${fmtNum(rc.recommendation_count)}`));
              tr.appendChild(createEl("td", "cell-mono", timeKo));
              const tdSt = document.createElement("td");
              const stWrap = createEl("span", "ov-row-act-wrap");
              stWrap.appendChild(createEl("span", `cs-badge ${isOk ? "tone-live" : ""}`.trim(), statusKo));
              const cpBtn = createEl("button", "fdai-copy-chip", "복사");
              cpBtn.type = "button";
              cpBtn.setAttribute("data-action-surface", "copy");
              cpBtn.setAttribute("data-ov-copy-text", `${rc.run_id || runItemId} | ${rc.scope_label || "전체"} | ${statusKo}`);
              cpBtn.setAttribute("aria-label", `${rc.run_id || "실행 ID"} 요약 복사`);
              stWrap.appendChild(cpBtn);
              tdSt.appendChild(stWrap);
              tr.appendChild(tdSt);
              frag.appendChild(tr);
            });
            const emptyTr = createEl("tr", "empty-row");
            emptyTr.setAttribute("data-empty-row", "tbl-cost-eff");
            emptyTr.hidden = true;
            const emptyTd = createEl("td", "", "일치하는 비용 분석 실행 이력이 없습니다.");
            emptyTd.colSpan = 6;
            emptyTr.appendChild(emptyTd);
            frag.appendChild(emptyTr);
          } else {
            const emptyTr = createEl("tr", "empty-row");
            emptyTr.setAttribute("data-empty-row", "tbl-cost-eff");
            const emptyTd = createEl("td", "", "기록된 비용 분석 실행 이력이 없습니다 (예제 후보 미표시).");
            emptyTd.colSpan = 6;
            emptyTr.appendChild(emptyTd);
            frag.appendChild(emptyTr);
          }
          effTbody.replaceChildren(frag);
          window.fdaiV4Table?.initSortable(document.getElementById("tbl-cost-eff"));
        }

        const casesEmpty = document.getElementById("ovCostCasesEmpty");
        if (casesEmpty) casesEmpty.hidden = collectorUp && Number(sum.recommendation_count || 0) > 0;
        const outcomesEmpty = document.getElementById("ovCostOutcomesEmpty");
        if (outcomesEmpty) outcomesEmpty.hidden = collectorUp && Number(sum.completed_runs || 0) > 0;

        // Hide redundant dashed FOCUS card in Live aside since top .cs-unmeasured-callout owns it cleanly
        const costAsides = sec.querySelectorAll('[data-cost-pane="overview"] aside .ov-inspector-card');
        if (costAsides[1]) costAsides[1].hidden = !collectorUp;

        const funnelStrongs = sec.querySelectorAll(".ov-funnel li strong");
        if (funnelStrongs.length >= 4) {
          funnelStrongs[0].textContent = `${fmtNum(sum.total_runs)}회 실행 (관측 ${fmtNum(sum.observation_count)}건)`;
          funnelStrongs[1].textContent = collectorUp ? `${fmtNum(sum.recommendation_count)}건` : "미수집";
          funnelStrongs[2].textContent = collectorUp ? `${fmtNum(sum.budget_count)}개 예산` : "미수집";
          funnelStrongs[3].textContent = collectorUp ? `${fmtNum(sum.completed_runs)}건` : "미수집";
        }

        const outBadge = sec.querySelector('[data-cost-pane="outcomes"] .card-head .cs-badge');
        setBadgeWithDot(outBadge, collectorUp ? "cs-badge tone-live" : "cs-badge", collectorUp ? "수집기 활성 · 검증 중" : `수집기 ${statusKo} (미측정)`);
        const outMetrics = sec.querySelectorAll('[data-cost-pane="outcomes"] .ov-fin-metric strong');
        if (outMetrics.length >= 4) {
          outMetrics[0].textContent = collectorUp ? `${fmtNum(sum.completed_runs)}건` : "미수집";
          outMetrics[1].textContent = collectorUp && typeof sum.slo_regressions === "number" ? `${fmtNum(sum.slo_regressions)}` : "미측정";
          outMetrics[2].textContent = collectorUp && typeof sum.rollbacks === "number" ? `${fmtNum(sum.rollbacks)}` : "미측정";
          outMetrics[3].textContent = `${fmtNum(sum.disabled_runs)}회 비활성 실행`;
        }
        applyDeepLinkSelection("cost-governance", { fromHydration: true });
      }

      function applyLiveLlmCost(data) {
        liveLlmData = data;
        const sec = document.querySelector('.panel-view[data-panel-id="llm-cost"]');
        if (!sec) return;
        const set = (id, v) => { const el = document.getElementById(id); if (el && v != null) el.textContent = String(v); };

        const srcLabel = data.source_label_ko
          || (data.metering_source === "postgres-llm-invocation" ? "AI 호출 원장" : (data.metering_source === "postgres-direct" || !data.metering_source ? "AI 호출 원장" : data.metering_source));
        setInlineStatus(document.getElementById("ovLlmSourceBadge"), "live", srcLabel);
        const tipBtn = document.getElementById("ovLlmTipBtn");
        if (tipBtn) {
          tipBtn.setAttribute(
            "data-ut-body",
            `반복 운영 이벤트는 T0 결정론 규칙(현재 실측 ${fmtPct(data.t0_share_pct)}, 토큰 0)으로 먼저 해결하고, 분류는 T1, 잔여 모호성만 T2 모델을 호출해 AI 비용을 최소화합니다.`
          );
        }
        const winEl = document.getElementById("ovLlmWindowText");
        if (winEl) {
          const sIso = data.window_start_iso || "";
          const eIso = data.window_end_iso || "";
          let winLabel = ovPeriodLabelKo(activeLlmRange) + " (로컬 시각)";
          if (sIso && eIso) {
            const sKo = ovHumanize.timestamp(sIso);
            const eKo = ovHumanize.timestamp(eIso);
            winLabel = sKo === eKo ? `최근 기록: ${eKo}` : `${sKo} ~ ${eKo}`;
          } else if (eIso) {
            winLabel = `최근 기록: ${ovHumanize.timestamp(eIso)}`;
          }
          winEl.replaceChildren(
            document.createTextNode(winLabel.startsWith("최근 기록:") ? "" : "기간: "),
            createEl("strong", "", winLabel)
          );
        }
        const llmRangeKo = ovPeriodLabelKo(activeLlmRange);
        set("ovLlmChartTitle", `${llmRangeKo} T0/T1/T2 호출 절감 & 모델 토큰 추이`);
        const badge = document.getElementById("ovLlmTotalBadge");
        setBadgeWithDot(
          badge,
          "cs-badge tone-live",
          `합계 ${fmtNum(data.total_tokens)} 토큰 · 총 ${fmtUsd(data.total_cost_usd)}`
        );
        set("ovLlmKpiT0", fmtPct(data.t0_share_pct));
        set("ovLlmKpiCost", data.daily_estimated_cost_usd != null ? `${fmtUsd(data.daily_estimated_cost_usd)} / 일` : "미수집");
        const budgetWarnBadge = document.getElementById("ovLlmBudgetWarnBadge");
        if (budgetWarnBadge) {
          const dailyCost = typeof data.daily_estimated_cost_usd === "number" ? data.daily_estimated_cost_usd : null;
          const dailyCap = typeof data.daily_budget_usd === "number" && data.daily_budget_usd > 0 ? data.daily_budget_usd : 50;
          if (dailyCost === null) {
            setBadgeWithDot(budgetWarnBadge, "cs-badge", "예산 미측정");
          } else {
            const pct = (dailyCost / dailyCap) * 100;
            if (pct >= 85) {
              setBadgeWithDot(budgetWarnBadge, "cs-badge tone-sec", `예산 임박 (${pct.toFixed(0)}%)`);
              /* W7-028: Notify & link War Room when LLM daily cost exceeds 85% threshold */
              const llmAlertSig = `llm:${activeLlmRange}:${pct.toFixed(0)}`;
              if (window.__ovLastLlmBudgetAlertSig !== llmAlertSig) {
                window.__ovLastLlmBudgetAlertSig = llmAlertSig;
                if (window.fdaiNotifications && typeof window.fdaiNotifications.push === "function") {
                  window.fdaiNotifications.push({
                    title: `AI 모델 일일 예산 임계 초과 (${pct.toFixed(0)}%)`,
                    body: `일평균 추정 비용 ${fmtUsd(dailyCost)} / 상한 ${fmtUsd(dailyCap)} (${activeLlmRange})`,
                    tone: "sec",
                    href: "/overview/llm-cost",
                  });
                }
                if (typeof window.fdaiPushActivity === "function") {
                  window.fdaiPushActivity("AI 모델 예산 임계 경고", `${pct.toFixed(0)}% (${fmtUsd(dailyCost)})`, "/overview/llm-cost");
                }
              }
            }
            else if (pct >= 65) setBadgeWithDot(budgetWarnBadge, "cs-badge tone-sre", `예산 주의 (${pct.toFixed(0)}%)`);
            else setBadgeWithDot(budgetWarnBadge, "cs-badge tone-live", `예산 정상 (${pct.toFixed(0)}%)`);
          }
        }
        set("ovLlmKpiCache", data.prompt_cache_hit_rate != null ? fmtPct(data.prompt_cache_hit_rate) : "미수집");
        const fallbackEl = sec.querySelector(".ov-fin-metrics .ov-fin-metric:nth-child(4) strong");
        if (fallbackEl) {
          fallbackEl.textContent = typeof data.fallback_error_count === "number"
            ? `${data.fallback_error_count.toLocaleString()}건`
            : "미수집";
        }

        set("ovLlmTierT0", `${fmtPct(data.t0_share_pct)} · ${fmtNum(data.t0_invocations)}회`);
        set("ovLlmTierT1", `${fmtPct(data.t1_share_pct)} · ${fmtNum(data.t1_invocations)}회`);
        set("ovLlmTierT2", `${fmtPct(data.t2_share_pct)} · ${fmtNum(data.t2_invocations)}회`);
        const tierBars = sec.querySelectorAll("aside .ov-inspector-card:first-child .ov-bar-fill");
        const tierRaw = [data.t0_share_pct, data.t1_share_pct, data.t2_share_pct];
        tierBars.forEach((bar, i) => {
          const v = tierRaw[i];
          const isMeasured = typeof v === "number" && Number.isFinite(v);
          bar.style.width = isMeasured && v > 0 ? `${Math.min(100, Math.max(2, v))}%` : "0%";
          const rail = bar.closest(".ov-bar-rail");
          if (rail) rail.classList.toggle("cs-track-unmeasured", !isMeasured);
          const distBlock = bar.closest(".ov-dist-block");
          if (distBlock) {
            const tierTag = i === 0 ? "T0" : i === 1 ? "T1" : "T2";
            distBlock.setAttribute("data-ut-val", isMeasured ? `${v.toFixed(1)}%` : "미측정");
            distBlock.setAttribute("data-ut-body", isMeasured
              ? `${tierTag} 계층이 전체 AI 호출의 ${v.toFixed(1)}%를 차지합니다 (${ovPeriodLabelKo(activeLlmRange)}).`
              : `${tierTag} 계층 비중이 아직 측정되지 않았습니다.`);
          }
        });

        const scopeLabels = sec.querySelectorAll("aside .ov-inspector-card:nth-child(2) .insp-kv > span");
        const scopeKvs = sec.querySelectorAll("aside .ov-inspector-card:nth-child(2) .insp-kv strong");
        const scopes = Array.isArray(data.scopes) ? data.scopes : [];
        if (scopeLabels[0]) scopeLabels[0].textContent = scopes[0] && scopes[0].scope ? `호출 범위 1 (${scopes[0].scope})` : "호출 범위 1 (제어 루프)";
        if (scopeKvs[0]) {
          scopeKvs[0].textContent = scopes[0]
            ? `${fmtNum(scopes[0].invocations)}회 (${fmtNum(scopes[0].total_tokens)} 토큰)`
            : "기록 없음";
        }
        if (scopeLabels[1]) scopeLabels[1].textContent = scopes[1] && scopes[1].scope ? `호출 범위 2 (${scopes[1].scope})` : "호출 범위 2 (추가 스코프)";
        if (scopeKvs[1]) {
          scopeKvs[1].textContent = scopes[1]
            ? `${fmtNum(scopes[1].invocations)}회 (${fmtNum(scopes[1].total_tokens)} 토큰)`
            : "기록 없음";
        }
        if (scopeLabels[2]) scopeLabels[2].textContent = "기간 합계 추정 비용";
        if (scopeKvs[2]) {
          scopeKvs[2].textContent = `${fmtUsd(data.total_cost_usd)} (${ovPeriodLabelKo(activeLlmRange)})`;
        }

        const svg = document.getElementById("ovLlmTrendSvg");
        const tip = document.getElementById("ovLlmTip");
        const buckets = Array.isArray(data.buckets) ? data.buckets : [];
        if (svg) {
          setSvgViewBox(svg, 680, 210);
          if (buckets.length) {
            const nBk = buckets.length;
            const maxSum = Math.max(...buckets.map((b) => Number(b.t1_tokens || 0) + Number(b.t2_tokens || 0)), 1) * 1.18;
            const barW = Math.min(56, Math.max(24, Math.floor(420 / Math.max(nBk, 1))));
            const gap = nBk <= 2 ? 48 : Math.max(16, Math.floor((540 - barW * nBk) / Math.max(nBk, 1)));
            const totalW = nBk * barW + Math.max(0, nBk - 1) * gap;
            const startX = nBk <= 2 ? Math.max(68, 48 + (604 - totalW) / 2) : 68;
            const baseY = 172;
            const scaleH = 134;
            let peakIdx = -1;
            let peakTok = 0;
            buckets.forEach((b, i) => {
              const s = Number(b.t1_tokens || 0) + Number(b.t2_tokens || 0);
              if (s > peakTok) { peakTok = s; peakIdx = i; }
            });
            const llmTickStep = nBk > 7 ? Math.ceil(nBk / 6) : 1;

            const frag = document.createDocumentFragment();
            frag.appendChild(createSvgEl("line", { x1: 48, y1: baseY, x2: 652, y2: baseY, stroke: "var(--cs-hairline)" }));
            frag.appendChild(createSvgEl("line", { x1: 48, y1: 104, x2: 652, y2: 104, stroke: "var(--cs-hairline-soft)", "stroke-dasharray": "3 4" }));
            frag.appendChild(createSvgEl("line", { x1: 48, y1: 36, x2: 652, y2: 36, stroke: "var(--cs-hairline-soft)", "stroke-dasharray": "3 4" }));
            const legend = createSvgEl("text", { x: 648, y: 26, "text-anchor": "end", fill: "var(--cs-text-soft)", "font-size": 12 });
            legend.textContent = "● T1 경량 (하단) · ■ T2 심층 추론 (상단) · 실측 토큰";
            frag.appendChild(legend);

            buckets.forEach((b, i) => {
              const x = startX + i * (barW + gap);
              const t1 = Number(b.t1_tokens || 0);
              const t2 = Number(b.t2_tokens || 0);
              const h1 = t1 > 0 ? Math.max(6, (t1 / maxSum) * scaleH) : 0;
              const h2 = t2 > 0 ? Math.max(6, (t2 / maxSum) * scaleH) : 0;
              const y1 = baseY - h1;
              const y2 = y1 - h2 - (h1 > 0 && h2 > 0 ? 2 : 0);
              const topY = h2 > 0 ? y2 : y1;
              const bLbl = b.bucket_at ? ovHumanize.localClock(b.bucket_at) : String(b.label || "");
              const msg = `${bLbl} (로컬) · T1 ${t1.toLocaleString()}토큰 (${b.t1_invocations}회) · T2 ${t2.toLocaleString()}토큰 (${b.t2_invocations}회) · 비용 ${fmtUsd(b.cost_usd)}`;
              const isLast = i === nBk - 1;
              const isPeak = i === peakIdx && peakTok > 0;

              const g = createSvgEl("g", {
                class: "ov-llm-bar cs-ut-chart-bar",
                tabindex: "0",
                role: "button",
                "aria-label": msg,
                "data-llm-msg": msg,
                "data-ut-title": `${bLbl} · AI 모델 토큰 소비`,
                "data-ut-val": `${(t1 + t2).toLocaleString()} 토큰`,
                "data-ut-body": `T1 경량 ${t1.toLocaleString()}토큰 (${b.t1_invocations}회) · T2 심층 ${t2.toLocaleString()}토큰 (${b.t2_invocations}회) · 추정 비용 ${fmtUsd(b.cost_usd)}`,
                "data-ut-tone": t2 > 0 ? "human" : "live",
                style: "cursor:pointer",
              });
              if (h1 > 0) {
                g.appendChild(createSvgEl("rect", {
                  x: x.toFixed(1),
                  y: y1.toFixed(1),
                  width: barW,
                  height: h1.toFixed(1),
                  rx: 3,
                  fill: "var(--sig-auto)",
                }));
              }
              if (h2 > 0) {
                g.appendChild(createSvgEl("rect", {
                  x: x.toFixed(1),
                  y: y2.toFixed(1),
                  width: barW,
                  height: h2.toFixed(1),
                  rx: 3,
                  fill: "var(--sig-human)",
                }));
              }
              if (isPeak && nBk > 1) {
                const pk = createSvgEl("text", { x: (x + barW / 2).toFixed(1), y: Math.max(18, topY - 5).toFixed(1), "text-anchor": "middle", fill: "var(--cs-text)", "font-size": 12, "font-weight": "600" });
                pk.textContent = `최고 ${peakTok >= 1000 ? `${(peakTok / 1000).toFixed(1)}K` : peakTok.toLocaleString()}`;
                g.appendChild(pk);
              }
              if (i === 0 || isLast || i % llmTickStep === 0) {
                const lbl = createSvgEl("text", {
                  x: (x + barW / 2).toFixed(1), y: 194, "text-anchor": "middle",
                  fill: isLast ? "var(--cs-text)" : "var(--cs-text-soft)", "font-size": 12,
                  ...(isLast ? { "font-weight": "600" } : {}),
                });
                lbl.textContent = bLbl;
                g.appendChild(lbl);
              }

              const show = () => { if (tip) tip.textContent = msg; };
              g.addEventListener("mouseenter", show);
              g.addEventListener("focus", show);
              g.addEventListener("click", () => {
                show();
                const tbl = document.getElementById("tbl-llm-models");
                if (tbl) tbl.scrollIntoView({ block: "nearest", behavior: ovScrollBehavior() });
              });
              frag.appendChild(g);
            });
            svg.replaceChildren(frag);
            attachSvgCrosshair(svg, { minX: 48, maxX: 652, topY: 32, botY: baseY });
            if (tip) tip.textContent = `AI 모델 호출 계량 원장 실측 ${buckets.length}개 구간 표시 중 · 막대에 마우스를 올리면 상세 토큰·비용이 표시됩니다.`;
          } else {
            buildEmptySvgMessage(svg, 680, 210, `선택 기간(${activeLlmRange}) 실측 LLM 토큰 호출이 없습니다`, "Live 모드에서는 예제 토큰 막대를 표시하지 않습니다.");
            if (tip) tip.textContent = `선택 기간(${activeLlmRange})에 기록된 실측 LLM 호출이 없습니다.`;
          }
        }

        const tbody = sec.querySelector("#tbl-llm-models tbody");
        const models = Array.isArray(data.models) ? data.models : [];
        if (tbody) {
          const frag = document.createDocumentFragment();
          const t0Tr = document.createElement("tr");
          t0Tr.tabIndex = 0;
          t0Tr.setAttribute("data-row-tone", "live");
          t0Tr.setAttribute("data-llm-tier", "T0");
          const t0NameTd = createEl("td", "cell-strong");
          const t0Span = createEl("span", "ov-icon-row");
          const t0Ico = createEl("img", "ov-az-ico");
          t0Ico.src = "/azure-icons/monitor.svg";
          t0Ico.alt = "";
          t0Ico.setAttribute("aria-hidden", "true");
          t0Span.append(t0Ico, createEl("span", "", "T0 결정론 규칙 엔진 (무토큰)"));
          t0NameTd.appendChild(t0Span);
          const t0TierTd = document.createElement("td");
          const t0St = createEl("span", "cs-status-inline");
          setInlineStatus(t0St, "live", "T0 규칙");
          t0TierTd.appendChild(t0St);
          const t0ActTd = document.createElement("td");
          t0ActTd.appendChild(makeDrawerButton("사용 내역", {
            title: "T0 결정론 규칙 엔진 (무토큰 처리)",
            badge: "T0 규칙",
            tone: "live",
            meta: `AI 모델 비용 · ${activeLlmRange} 실측 집계`,
            facts: ovFormatKv([
              ["처리 계층", "T0 결정론 규칙 (LLM 미호출)"],
              ["호출 건수", `${fmtNum(data.t0_invocations)}회 (${fmtPct(data.t0_share_pct)})`],
              ["토큰 소비", "0 토큰 (무토큰)"],
              ["추정 비용", "$0.00"],
            ]),
            tech: ovFormatKv([
              ["항목 식별자", "llm:T0:deterministic-rules"],
              ["출처 원장", "운영 이력 (T0 결정론 규칙)"],
            ]),
            body: "반복 운영 이벤트를 LLM 호출 없이 결정론적 규칙으로 즉시 해결한 실측 건수입니다.",
            itemId: "llm:T0:deterministic-rules",
            href: ovBuildItemUrl("rules", ""),
            hrefLabel: "운영 규칙 카탈로그 열기 →",
          }));
          t0Tr.append(
            t0NameTd,
            t0TierTd,
            createEl("td", "cell-mono", fmtNum(data.t0_invocations)),
            createEl("td", "cell-mono", "0 / 0 (무토큰)"),
            createEl("td", "cell-mono", "해당 없음"),
            createEl("td", "cell-mono", "$0.00"),
            t0ActTd
          );
          frag.appendChild(t0Tr);

          models.forEach((m) => {
            const isT2 = String(m.tier || "").toUpperCase() === "T2";
            const tierLabel = isT2 ? "T2 심층 추론" : "T1 경량 분류";
            const mItemId = `llm:${m.tier || "T1"}:${m.model_key || "model"}`;
            const tr = document.createElement("tr");
            tr.tabIndex = 0;
            tr.setAttribute("data-row-tone", isT2 ? "human" : "live");
            tr.setAttribute("data-llm-tier", isT2 ? "T2" : "T1");
            tr.setAttribute("data-fdai-nav-row", "1");
            const tdName = createEl("td", "cell-strong");
            const span = createEl("span", "ov-icon-row");
            const ico = createEl("img", "ov-az-ico");
            ico.src = isT2 ? "/azure-icons/ai-foundry.svg" : "/azure-icons/azure-openai.svg";
            ico.alt = "";
            ico.setAttribute("aria-hidden", "true");
            span.append(ico, createEl("span", "", `${m.model_key}${m.capability_id ? " (" + m.capability_id + ")" : ""}`));
            tdName.appendChild(span);

            const tdTier = document.createElement("td");
            tdTier.appendChild(createEl("span", `cs-badge ${isT2 ? "tone-human" : "tone-live"}`, isT2 ? "T2 심층" : "T1 경량"));

            const tdAct = document.createElement("td");
            const actWrap = createEl("span", "ov-row-act-wrap");
            actWrap.appendChild(makeDrawerButton("사용 내역", {
              title: `${m.model_key}: ${tierLabel}`,
              badge: isT2 ? "T2 심층" : "T1 경량",
              tone: isT2 ? "human" : "live",
              meta: `AI 모델 비용 · ${activeLlmRange} 실측 집계`,
              facts: ovFormatKv([
                ["모델 배포", m.model_key || "-"],
                ["호출 계층", tierLabel],
                ["호출 수", `${fmtNum(m.invocations)}회`],
                ["입력 / 출력 토큰", `${fmtNum(m.prompt_tokens)} / ${fmtNum(m.completion_tokens)}`],
                ["추정 비용", fmtUsd(m.cost_total_usd)],
                ["단가 정책", "내부 단가 비노출"],
              ]),
              tech: ovFormatKv([
                ["항목 식별자", mItemId],
                ["기능 범위", m.capability_id || "control_plane"],
                ["출처 원장", "AI 모델 호출 계량 원장"],
              ]),
              body: "실제 AI 모델 호출 계량 원장에서 집계된 호출 수, 토큰 소비량 및 추정 비용입니다. 내부 단가는 보안 정책상 외부에 노출하지 않습니다.",
              itemId: mItemId,
              href: ovBuildItemUrl("audit", mItemId),
              hrefLabel: "호출 감사 이력 열기 →",
            }));
            const llmCpBtn = createEl("button", "fdai-copy-chip", "복사");
            llmCpBtn.type = "button";
            llmCpBtn.setAttribute("data-action-surface", "copy");
            llmCpBtn.setAttribute("data-ov-copy-text", `${mItemId} | ${fmtNum(m.invocations)}회 | ${fmtUsd(m.cost_total_usd)}`);
            llmCpBtn.setAttribute("aria-label", `${m.model_key || mItemId} 요약 복사`);
            actWrap.appendChild(llmCpBtn);
            tdAct.appendChild(actWrap);
            tr.append(
              tdName,
              tdTier,
              createEl("td", "cell-mono", fmtNum(m.invocations)),
              createEl("td", "cell-mono", `${fmtNum(m.prompt_tokens)} / ${fmtNum(m.completion_tokens)}`),
              createEl("td", "cell-mono", "미수집"),
              createEl("td", "cell-mono", fmtUsd(m.cost_total_usd)),
              tdAct
            );
            frag.appendChild(tr);
          });

          const emptyTr = createEl("tr", "empty-row");
          emptyTr.setAttribute("data-empty-row", "tbl-llm-models");
          emptyTr.hidden = true;
          const emptyTd = createEl("td", "", "검색 조건과 일치하는 모델 배포가 없습니다.");
          emptyTd.colSpan = 7;
          emptyTr.appendChild(emptyTd);
          frag.appendChild(emptyTr);
          tbody.replaceChildren(frag);
          const llmTbl = document.getElementById("tbl-llm-models");
          window.fdaiV4Table?.initSortable(llmTbl);
          if (llmTbl && typeof window.fdaiAttachColumnPicker === "function") {
            window.fdaiAttachColumnPicker(llmTbl, "overview:llm-models");
          }
          const llmQ = (document.querySelector('[data-table-search="tbl-llm-models"]')?.value || "").trim();
          if (llmQ && typeof window.fdaiHighlightText === "function") {
            window.fdaiHighlightText(tbody, llmQ);
          }
        }
        applyDeepLinkSelection("llm-cost", { fromHydration: true });
      }

      const OV_NOT_MEASURED_KO = {
        forecast: "미래 예측(+5분)",
        cost_metrics: "비용 금액",
        attributed_cost_usd: "귀속 비용 금액",
        verified_savings: "청구 검증 절감액",
        verified_savings_usd: "청구 검증 절감액",
        prompt_cache_hit_rate: "프롬프트 캐시 적중률",
        mttr: "평균 복구시간",
        alert_precision: "알림 정밀도",
        chaos_rehearsal: "카오스 롤백 리허설",
        focus_cost_export: "Azure 비용 수집기",
        "focus-cost-export": "Azure 비용 수집기",
        llm_cost: "AI 모델 호출 비용",
      };

