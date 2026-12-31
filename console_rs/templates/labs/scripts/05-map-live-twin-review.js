// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/* @include: shared/rule-text.js */
    /* The threat map is a separate asset and names the same rules. */
    window.fdaiLabsRuleText = {
      name: opsRuleNameKo,
      reason: opsReasonKo,
      posture: opsPostureTitleKo,
      policy: (id) => AZURE_POLICY_DEF_KO[String(id || "").toLowerCase()] || "",
    };

    /** Name of a reviewed rule. Several findings can share one rule, so the finding number stays. */
    function twinReviewTitleKo(rev) {
      const rule = opsRuleNameKo(rev.raw_resource_type);
      if (!rule) return "";
      const no = String(rev.display_ref || "").match(/#(\d+)$/);
      return no ? `${rule} · 탐지 #${no[1]}` : rule;
    }

    function humanizeTwinPolicyTitleKo(raw) {
      const s = String(raw || "");
      return s
        .replace(/compute vm environment tag required/gi, "VM 환경 태그 필수 정책")
        .replace(/postgresql server diagnostic settings required/gi, "PostgreSQL 진단 설정 필수 정책")
        .replace(/storage account public access disabled/gi, "스토리지 공용 접근 차단 정책")
        .replace(/key vault purge protection required/gi, "Key Vault 영구 삭제 보호 필수 정책");
    }

    /** The API repeats the rule id as the resource name; show the rule name in its place. */
    function twinResourceNameKo(raw, rev, ruleTitle) {
      const name = String(raw || "-");
      const plain = String(rev.display_ref || "").replace(/\s*#\d+$/, "");
      if (ruleTitle && plain && name.startsWith(plain)) return `${ruleTitle}${name.slice(plain.length)}`;
      return H.localizeIsoTimestamps(H.humanizeResourceTokens(name));
    }

    function mapLiveTwinReview(rev, idx) {
      const fCount = typeof rev.finding_count === "number" ? rev.finding_count : null;
      const rawKey = rev.review_key || rev.id || `rev-${idx}`;
      const ruleTitle = opsRuleNameKo(rev.raw_resource_type);
      const displayRef = twinReviewTitleKo(rev) || humanizeTwinPolicyTitleKo(rev.display_ref || H.humanizeResourceTokens(H.ruleId(rawKey) || rawKey));
      const rawResList = Array.isArray(rev.resources) ? rev.resources : [];
      const humanResList = rawResList.map((r) => ({
        ico: r.ico,
        name: twinResourceNameKo(r.name, rev, ruleTitle),
        sub: H.localizeIsoTimestamps(H.humanizeResourceTokens(r.sub || "")),
        sev: H.severity(r.sev) || r.sev || "미측정",
        cls: r.cls || "tone-neutral"
      }));
      return {
        reviewKey: rawKey,
        displayRef,
        rawResourceType: rev.raw_resource_type || "-",
        rawRemediation: rev.raw_remediation ? H.remediationAction(rev.raw_remediation) : "",
        mode: rev.mode || "shadow",
        verdictKey: rev.verdict || "unmeasured",
        verdictCls: rev.verdict_tone || "tone-neutral",
        verdict: rev.verdict_label || rev.verdict || "미측정",
        afterCount: rev.verdict === "unmeasured" || rev.verdict === "not_found_in_postgres"
          ? "미측정"
          : (fCount === null ? "미측정" : `${labFormatNumber(fCount, 0)}건`),
        before: (Array.isArray(rev.before) ? rev.before : []).map(String),
        after: (Array.isArray(rev.after) ? rev.after : []).map(String),
        res: humanResList,
        act: rev.activity_id || "-",
        corr: rev.correlation_id || "-",
        digest: rev.evidence_digest || "-",
        rev: rev.source_revision || "-",
        evaluatedAt: rev.recorded_at ? H.localizeIsoTimestamps(rev.recorded_at) : "",
        withheld: rev.withheld || "-"
      };
    }

    LAB_HYDRATORS["assurance-twin"] = (data, _env, opts) => {
      if (typeof syncTwinSimulatorTargets === "function" && !(opts && opts.skipRebuild)) {
        syncTwinSimulatorTargets(data.simulator_targets);
      }
      if (data.posture && typeof data.posture === "object") {
        const resCnt = typeof data.posture.cloud_resource_count === "number"
          ? data.posture.cloud_resource_count
          : data.posture.ontology_resource_count;
        const ok = data.posture.compliant_count;
        setTxt("slTwinRevisionPill", [
          "규칙으로 리소스를 점검한 기록입니다.",
          typeof resCnt === "number" ? `리소스 ${labFormatNumber(resCnt, 0)}개를 기준으로 했습니다.` : "",
          typeof ok === "number" ? `최근 7일에 기준에 맞은 평가는 ${labFormatNumber(ok, 0)}건입니다.` : ""
        ].filter(Boolean).join(" "));
      } else {
        setTxt("slTwinRevisionPill", "규칙으로 리소스를 점검한 기록입니다.");
      }

      if (opts && opts.skipRebuild) {
        if (data.detail && typeof data.detail === "object") {
          const mappedDetail = mapLiveTwinReview(data.detail, 0);
          const targetKey = Object.keys(activeTwinPrMap).find((k) =>
            k === mappedDetail.reviewKey || activeTwinPrMap[k]?.reviewKey === mappedDetail.reviewKey
          );
          // A late answer for a row that is no longer selected must not replace the open detail.
          if (activeTwinPrKey && targetKey !== activeTwinPrKey) return;
          if (targetKey && activeTwinPrMap[targetKey]) {
            activeTwinPrMap[targetKey] = { ...activeTwinPrMap[targetKey], ...mappedDetail };
          }
        }
        return;
      }

      const reviews = Array.isArray(data.reviews) ? data.reviews.slice() : [];
      // Each evaluation records its findings under new ids. When the selected one was replaced,
      // continue with the latest finding of the same rule.
      const prevKey = activeTwinPrKey;
      const prevTwin = prevKey ? activeTwinPrMap[prevKey] : null;
      let followReview = prevTwin?.reviewKey || "";
      if (followReview && !reviews.some((review, idx) => mapLiveTwinReview(review, idx).reviewKey === followReview)) {
        const next = reviews.find((review) => review.raw_resource_type && review.raw_resource_type === prevTwin.rawResourceType);
        if (next) followReview = mapLiveTwinReview(next, 0).reviewKey;
      }
      const replaced = Boolean(prevTwin) && followReview !== prevTwin.reviewKey;
      if (data.detail && typeof data.detail === "object") {
        const detail = data.detail;
        const detailKey = mapLiveTwinReview(detail, 0).reviewKey;
        const index = reviews.findIndex((review, idx) => mapLiveTwinReview(review, idx).reviewKey === detailKey);
        if (index >= 0) reviews[index] = { ...reviews[index], ...detail };
        else if (detailKey && !(replaced && detailKey === prevTwin.reviewKey)) reviews.push(detail);
      }
      if (reviews.length === 0) {
        activeTwinPrMap = {};
        activeTwinPrKey = null;
        const reloadBtn = document.getElementById("slTwinReloadBtn");
        if (reloadBtn) reloadBtn.disabled = true;
        renderEmptyTableRow(document.querySelector("#slTwinPrTable tbody"), 5, "저장된 점검 결과가 없습니다.");
        setTxt("slTwinListCount", "");
        const twinEmpty = document.getElementById("slTwinEmpty");
        if (twinEmpty) twinEmpty.hidden = true;
        return;
      }

      const nextMap = {};
      const tbody = document.querySelector("#slTwinPrTable tbody");
      const rowFrag = document.createDocumentFragment();
      reviews.forEach((rev, idx) => {
        const key = rev.id || `rev-${idx}`;
        const fCount = typeof rev.finding_count === "number" ? rev.finding_count : null;
        const mapped = mapLiveTwinReview(rev, idx);
        nextMap[key] = mapped;
        const tr = document.createElement("tr");
        tr.tabIndex = 0;
        tr.style.cursor = "pointer";
        tr.setAttribute("data-twin-pr", key);
        tr.setAttribute("data-search-text", [rev.title, mapped.displayRef, mapped.reviewKey].filter(Boolean).join(" "));
        const liveVerdict = rev.verdict === "blocked" ? "blocked" : (rev.verdict === "clear" ? "clear" : (rev.verdict === "unmeasured" ? "unmeasured" : "needs_review"));
        tr.setAttribute("data-twin-verdict", liveVerdict);
        tr.setAttribute("aria-selected", idx === 0 ? "true" : "false");
        if (idx === 0) tr.classList.add("sl-row-selected");
        const tdRef = makeCell(mapped.displayRef || key, "cell-strong");
        const tdVerdict = document.createElement("td");
        tdVerdict.appendChild(makeInlineStatusSpan(rev.verdict_tone || "tone-neutral", rev.verdict_label || rev.verdict || "미측정"));
        const tdMode = makeCell(H.mode(rev.mode || "shadow"), "");
        const tdCnt = makeCell(rev.verdict === "unmeasured" || fCount === null ? "-" : `${labFormatNumber(fCount, 0)}건`, "sl-num-cell");
        const tdFresh = makeCell(mapped.evaluatedAt || "기록 없음", mapped.evaluatedAt ? "" : "cell-muted");
        tr.append(tdRef, tdVerdict, tdMode, tdCnt, tdFresh);
        rowFrag.appendChild(tr);
      });
      activeTwinPrMap = nextMap;
      if (tbody) tbody.replaceChildren(rowFrag);
      filterTwinRows();
      // Row ids are positions, so follow the selected review to its new row by its own key.
      const keptKey = followReview ? Object.keys(nextMap).find((k) => nextMap[k].reviewKey === followReview) : null;
      const nextKey = keptKey || Object.keys(nextMap)[0];
      if (nextKey) selectTwinPr(nextKey, true, { skipUrl: !keptKey || keptKey === prevKey || labUrlParam("item") !== prevKey });
    };

    let lastForecastBins = [];

    function renderForecastMetricsTable(bins) {
      lastForecastBins = Array.isArray(bins) ? bins : [];
      const modelSel = document.getElementById("slForecastModelFilter");
      const prevModel = modelSel ? modelSel.value : (labUrlParam("model") || "all");
      if (modelSel) {
        const frag = document.createDocumentFragment();
        const allOpt = document.createElement("option");
        allOpt.value = "all";
        allOpt.textContent = `전체 (${lastForecastBins.length})`;
        frag.appendChild(allOpt);
        const seen = new Set();
        lastForecastBins.forEach((b, idx) => {
          const key = String(b.mechanism || `bin-${idx + 1}`);
          if (seen.has(key)) return;
          seen.add(key);
          const opt = document.createElement("option");
          opt.value = key;
          opt.textContent = b.display_label || H.mechanism(key);
          frag.appendChild(opt);
        });
        modelSel.replaceChildren(frag);
        const urlModel = labUrlParam("model");
        const desired = urlModel && seen.has(urlModel) ? urlModel : (seen.has(prevModel) ? prevModel : "all");
        modelSel.value = desired;
      }
      syncForecastFilterView();
    }

    let activeForecastBinsMap = {};

    function selectForecastMetricsRow(binKey, tr, opts) {
      const entry = activeForecastBinsMap[binKey];
      if (!entry) return;
      document.querySelectorAll("#slForecastMetricsTable tbody tr").forEach((r) => {
        const on = r === tr;
        r.classList.toggle("sl-row-selected", on);
        r.setAttribute("aria-selected", String(on));
      });
      openForecastDrawer(`metric:${entry.key}`, forecastBinDetail(entry.bin, entry.label), tr, opts);
      if (opts && opts.focus) Sel.focus(tr);
    }

    function syncForecastFilterView() {
      const tbody = document.querySelector("#slForecastMetricsTable tbody");
      activeForecastBinsMap = {};
      const modSel = document.getElementById("slForecastModelFilter");
      const searchEl = document.getElementById("slForecastMetricsSearch");
      const resetBtn = document.getElementById("slForecastFilterResetBtn");
      const model = modSel ? modSel.value : "all";
      const q = (searchEl?.value || "").trim();
      const qLower = q.toLowerCase();
      const activeCnt = (model !== "all" ? 1 : 0) + (q ? 1 : 0);
      if (resetBtn) {
        resetBtn.hidden = activeCnt === 0;
        if (activeCnt > 0) resetBtn.textContent = `필터 초기화 (${activeCnt})`;
      }
      if (!tbody) return;
      const filtered = lastForecastBins.filter((b, idx) => {
        const key = String(b.mechanism || `bin-${idx + 1}`);
        if (model !== "all" && key !== model) return false;
        if (qLower) {
          const label = String(b.display_label || H.mechanism(key)).toLowerCase();
          if (!label.includes(qLower) && !key.toLowerCase().includes(qLower)) return false;
        }
        return true;
      });
      if (!filtered.length) {
        renderEmptyTableRow(tbody, 6, lastForecastBins.length ? "조건에 맞는 진단 방식이 없습니다." : "시험한 기록이 없습니다.");
        return;
      }
      const frag = document.createDocumentFragment();
      filtered.forEach((bin, idx) => {
        const tr = document.createElement("tr");
        const key = String(bin.mechanism || `bin-${idx + 1}`);
        const label = bin.display_label || H.mechanism(key);
        const total = typeof bin.total === "number" ? bin.total : 0;
        const passed = typeof bin.passed === "number" ? bin.passed : null;
        const hasSample = total > 0 && bin.pass_rate_pct !== null && bin.pass_rate_pct !== undefined && Number.isFinite(Number(bin.pass_rate_pct));
        const rateTxt = hasSample ? labFormatPercent(bin.pass_rate_pct, 1) : "미측정";
        const tone = !hasSample ? "tone-neutral" : (Number(bin.pass_rate_pct) >= FORECAST_TARGET_PCT ? "tone-live" : "tone-sre");
        const statusTxt = !hasSample ? "미측정" : (Number(bin.pass_rate_pct) >= FORECAST_TARGET_PCT ? "기준 이상" : "기준 미달");
        activeForecastBinsMap[key] = { bin, key, label };
        tr.tabIndex = 0;
        tr.style.cursor = "pointer";
        tr.setAttribute("data-forecast-bin", key);
        const lblCell = makeCell(label, "cell-strong");
        if (q) labHighlightText(lblCell, q);
        tr.append(
          makeCell(String(lastForecastBins.indexOf(bin) + 1), "sl-num-cell sl-table-num"),
          lblCell,
          makeCell(total > 0 ? `${labFormatNumber(total, 0)}건` : "미측정", "sl-num-cell sl-table-num"),
          makeCell(hasSample && passed !== null ? `${labFormatNumber(passed, 0)}건` : "미측정", "sl-num-cell sl-table-num"),
          makeCell(rateTxt, "sl-num-cell sl-table-num")
        );
        const tdSt = document.createElement("td");
        tdSt.appendChild(makeInlineStatusSpan(tone, statusTxt));
        tr.appendChild(tdSt);
        frag.appendChild(tr);
      });
      tbody.replaceChildren(frag);
    }

    const debouncedForecastSearch = debounce(() => {
      syncForecastFilterView();
    }, 150);
    document.getElementById("slForecastMetricsSearch")?.addEventListener("input", debouncedForecastSearch);
    document.getElementById("slForecastMetricsSearch")?.addEventListener("keydown", (ev) => {
      if (ev.key !== "Escape") return;
      const inp = ev.currentTarget;
      if (!inp || !inp.value) return;
      ev.preventDefault();
      inp.value = "";
      syncForecastFilterView();
    });
    delegateTableRows("slForecastMetricsTable", "data-forecast-bin", (tr, binKey) => {
      selectForecastMetricsRow(binKey, tr);
    });
    labAttachColumnPicker("slForecastMetricsTable", "slForecastMetricsColPickerBtn");

    document.getElementById("slForecastPeriodFilter")?.addEventListener("change", () => {
      const p = document.getElementById("slForecastPeriodFilter")?.value || "14d";
      if (getActivePanelId() === "forecast-learning") {
        setLabUrlParams({ period: p === "14d" ? null : p });
        probePanelApi("forecast-learning", buildActiveLabQuery("forecast-learning"), { force: true });
      }
    });
    document.getElementById("slForecastModelFilter")?.addEventListener("change", () => {
      const m = document.getElementById("slForecastModelFilter")?.value || "all";
      if (getActivePanelId() === "forecast-learning") {
        setLabUrlParams({ model: m === "all" ? null : m });
      }
      syncForecastFilterView();
    });
    document.getElementById("slForecastFilterResetBtn")?.addEventListener("click", () => {
      const modSel = document.getElementById("slForecastModelFilter");
      const searchEl = document.getElementById("slForecastMetricsSearch");
      if (modSel) modSel.value = "all";
      if (searchEl) searchEl.value = "";
      if (getActivePanelId() === "forecast-learning") setLabUrlParams({ model: null });
      syncForecastFilterView();
    });

    document.getElementById("slForecastMetricsCsvBtn")?.addEventListener("click", (ev) => {
      exportTableToCsv("slForecastMetricsTable", "forecast-metrics", ev.currentTarget);
    });
    document.getElementById("slForecastChecklistBtn")?.addEventListener("click", (ev) => {
      const low = lastForecastBins.filter((b) => !(Number(b.total || 0) > 0) || b.pass_rate_pct == null || Number(b.pass_rate_pct) < FORECAST_TARGET_PCT);
      const detail = low.length > 0
        ? `통과율이 기준보다 낮거나 시험하지 않은 진단 방식 ${low.length}개 확인`
        : `진단 방식 ${lastForecastBins.length}개 모두 기준 이상`;
      labAddChecklistItem("[예측 모델 학습] 진단 시험 점검", detail, ev.currentTarget, "forecast-learning");
    });

    LAB_HYDRATORS["forecast-learning"] = (data) => {
      const sum = data.summary && typeof data.summary === "object" ? data.summary : {};
      const debt = data.debt_inspector && typeof data.debt_inspector === "object" ? data.debt_inspector : {};
      const num = (value) => (typeof value === "number" ? labFormatNumber(value, 0) : null);
      const testTotal = Number(sum.benchmark_total || 0);
      setTxt("slDebtLead", testTotal > 0 && sum.benchmark_pass_rate_pct != null ? labFormatPercent(sum.benchmark_pass_rate_pct, 1) : "미측정");
      setTxt("slDebtLeadNote", testTotal > 0 ? `시험 ${num(testTotal)}건 중 ${num(Number(sum.benchmark_passed || 0))}건 통과` : "시험한 기록이 없습니다.");
      const perSel = document.getElementById("slForecastPeriodFilter");
      const periodTxt = perSel?.selectedOptions?.[0]?.textContent?.trim() || "";
      const covTotal = num(sum.coverage_total);
      setTxt("slDebtOverdue", covTotal === null ? "미측정" : `${covTotal}건`);
      setTxt("slDebtOverdueNote", covTotal === null ? "" : `${periodTxt}, 빠짐없이 확인 ${num(sum.coverage_complete) || 0}건`);
      setTxt("slDebtOutbox", num(sum.coverage_initial_only) === null ? "미측정" : `${num(sum.coverage_initial_only)}건`);
      const rate = Number.isFinite(sum.avg_completeness_pct) ? labFormatPercent(sum.avg_completeness_pct, 1) : "";
      setTxt("slDebtCompleteness", rate || "미측정");
      setTxt("slDebtCompletenessNote", typeof sum.batch_count === "number" ? `수집 ${num(sum.batch_count)}회` : "");
      const kept = String(debt.retention_text || "");
      const known = kept && !kept.startsWith("미측정");
      setTxt("slDebtRetention", known ? kept : "미측정");
      setTxt("slDebtRetentionNote", known ? "" : "기한을 확인하는 기능이 없습니다.");

      const bins = Array.isArray(data.calibration_bins) ? data.calibration_bins : [];
      const step = bins.length > 1 ? 380 / (bins.length - 1) : 0;
      renderCalSvgSeries(bins.map((bin, idx) => {
        const label = bin.display_label || H.mechanism(bin.mechanism || `bin-${idx + 1}`);
        const measured = Number(bin.total || 0) > 0 && bin.pass_rate_pct != null;
        const pct = Math.max(0, Math.min(100, Number(bin.pass_rate_pct || 0)));
        const enough = pct >= FORECAST_TARGET_PCT;
        return {
          cx: bins.length === 1 ? 310 : Math.round(120 + idx * step),
          cy: Math.round(188 - (pct / 100) * 168),
          unmeasured: !measured,
          rawKey: bin.mechanism || `bin:${idx}`,
          fill: enough ? "var(--sig-live)" : "var(--sig-sre)",
          utTitle: label,
          utVal: measured ? `${pct}%` : "미측정",
          utMeta: `시험 ${bin.total ?? 0}건 중 ${bin.passed ?? 0}건 통과`,
          detail: forecastBinDetail(bin, label),
          utTone: enough ? "live" : "sre",
          tip: measured ? `${label}: 시험 ${bin.total}건 중 ${bin.passed ?? 0}건 통과 (${pct}%)` : `${label}: 미측정`
        };
      }), "시험한 기록이 없습니다.");
      setTxt("slCalReadout", bins.length ? "점이나 표의 행을 누르면 자세한 내용이 열립니다." : "시험한 기록이 없습니다.");
      renderForecastMetricsTable(bins);

      renderForecastHeatmapGrid(Array.isArray(data.heatmap_rows) && data.heatmap_rows.length === 7
        ? data.heatmap_rows
        : buildEmptyLiveHeatmapMatrix());
      renderForecastOutcomes(data.outcomes && Array.isArray(data.outcomes.items) ? data.outcomes.items : []);
    };

    const CONV_WORK_KO = {
      "chat.intent": "질문 뜻 파악",
      "chat.answer": "답변 작성",
      "t1.embedding": "비슷한 기록 찾기",
      "t2.reasoner.primary": "원인 추론",
      "t2.reasoner.secondary": "원인 추론 교차 확인"
    };

    LAB_HYDRATORS["conversation-assurance"] = (data) => {
      const semCnt = Number(data.semantic_result_count ?? 0);
      const llmCnt = Number(data.llm_invocation_count ?? 0);
      const assessCnt = Number(data.assessment_count ?? 0);
      const casesList = Array.isArray(data.cases) ? data.cases : [];
      const agentSummary = Array.isArray(data.agent_summary) ? data.agent_summary : [];
      setTxt("slConvTopBadge1", llmCnt > 0 ? `${labFormatNumber(llmCnt, 0)}회` : "기록 없음");
      setTxt("slConvTopBadge2", `${labFormatNumber(casesList.length, 0)}건`);
      setTxt("slConvTopBadge3", assessCnt > 0 ? `${labFormatNumber(assessCnt, 0)}건` : "아직 없음");
      setTxt("slConvPantheonSummary", semCnt > 0
        ? `어떤 일에 어떤 모델을 얼마나 썼는지 보여 줍니다. 대화로 처리한 기록은 ${labFormatNumber(semCnt, 0)}건입니다.`
        : "어떤 일에 어떤 모델을 얼마나 썼는지 보여 줍니다.");
      const agentTbody = document.querySelector("#slConvAgentTable tbody");
      if (agentTbody) {
        if (agentSummary.length === 0) {
          renderEmptyTableRow(agentTbody, 7, "저장된 모델 호출이 없습니다.");
        } else {
          const frag = document.createDocumentFragment();
          agentSummary.forEach((row) => {
            const tr = document.createElement("tr");
            const capLabel = String(row.display_capability || row.capability_id || "-").replace(/\s*\(T[012]\)\s*$/i, "");
            const capCell = makeCell(CONV_WORK_KO[row.capability_id] || capLabel, "cell-strong");
            tr.append(
              capCell,
              makeCell(row.model_key || "-", ""),
              makeCell(H.mode(row.mode), ""),
              makeCell(labFormatNumber(row.calls ?? 0, 0), "sl-num-cell"),
              makeCell(labFormatNumber(row.avg_prompt_tokens ?? 0, 0), "sl-num-cell"),
              makeCell(labFormatNumber(row.avg_completion_tokens ?? 0, 0), "sl-num-cell"),
              makeCell(labFormatNumber(row.total_tokens ?? 0, 0), "sl-num-cell")
            );
            frag.appendChild(tr);
          });
          agentTbody.replaceChildren(frag);
        }
      }

      renderConvCasesTable(
        casesList,
        data.pass_count ?? 0,
        data.review_count ?? 0,
        data.fail_count ?? 0
      );
    };

    LAB_HYDRATORS["context-selection-comparisons"] = (data) => {
      const hdrBadge = document.getElementById("slAbHeaderBadge");
      const admCnt = Number(data.admission_receipt_count ?? 0);
      const corrCnt = Number(data.correction_receipt_count ?? data.decision_evidence_count ?? 0);
      const comparisons = Array.isArray(data.comparisons) ? data.comparisons : [];
      const evalCnt = typeof data.evaluation_count === "number" ? data.evaluation_count : comparisons.length;
      const kept = admCnt > 0 ? `근거 채택 기록 ${labFormatNumber(admCnt, 0)}건` : (corrCnt > 0 ? `보정 기록 ${labFormatNumber(corrCnt, 0)}건` : "");
      setBadge(hdrBadge, "tone-neutral", evalCnt > 0 || kept ? [kept, `비교 ${labFormatNumber(evalCnt, 0)}건`].filter(Boolean).join(" · ") : "기록 없음");
      renderAbComparisonsTable(comparisons, "비교할 기록이 없습니다.");
    };

    /* =====================================================================
       DEEP-LINK RESTORATION (?item=<id>, ?review=<id>, ?q=<text>) AFTER HYDRATION
       ===================================================================== */
    const autoOpenedDeepLinkKeys = new Set();

    function resetAutoOpenedDeepLinkForPanel(pid) {
      const prefix = `${pid || ""}::`;
      Array.from(autoOpenedDeepLinkKeys).forEach((k) => {
        if (!pid || k.startsWith(prefix)) autoOpenedDeepLinkKeys.delete(k);
      });
    }

    function canAutoOpenDeepLink(pid, item, opts) {
      if (opts && (opts.fromPulse || opts.skipFocus || opts.skipAutoOpen)) return false;
      if (isLabChatOpen()) return false;
      const cleanItem = String(item || "").trim();
      if (!cleanItem) return false;
      if (typeof window.fdaiIsDeepLinkInspectorSuppressed === "function"
        && window.fdaiIsDeepLinkInspectorSuppressed(pid, cleanItem)) {
        return false;
      }
      const key = `${pid}::${cleanItem}`;
      if (autoOpenedDeepLinkKeys.has(key)) return false;
      autoOpenedDeepLinkKeys.add(key);
      return true;
    }

    function restoreLabDeepLink(pid, opts) {
      if (typeof lastLabUrlItemSig !== "undefined") {
        lastLabUrlItemSig = `${pid}|${requestedLabItem(pid)}|${labUrlParam("q")}`;
      }
      applyLabUrlFiltersToDom(pid);
      if (pid === "labs" && typeof filterSummaryRuns === "function") filterSummaryRuns();
      const query = labUrlParam("q");
      const searches = {
        "assurance-twin": ["slTwinSearch", filterTwinRows],
        "conversation-assurance": ["slConvSearch", filterConv],
        "context-selection-comparisons": ["slAbSearch", filterAbRows]
      };
      const search = searches[pid];
      if (search) {
        if (new URLSearchParams(location.search).has("q")) {
          const input = document.getElementById(search[0]);
          if (input) input.value = query;
        }
        search[1]();
      }
      const selectors = {
        "labs": ["#slRecentRunsTable tbody tr[data-run-id]", "data-run-id", ""],
        "aks-commerce": ["#slAksTransTable tbody tr[data-trans-id]", "data-trans-id", "tr:"],
        "assurance-twin": ["#slTwinPrTable tbody tr[data-twin-pr]", "data-twin-pr", ""],
        "forecast-learning": ["#slCalSeriesGroup circle[data-cal-idx]", "data-cal-idx", "bin:"],
        "conversation-assurance": ["#slConvTable tbody tr[data-conv-id]", "data-conv-id", ""],
        "context-selection-comparisons": ["#slAbTable tbody tr[data-ab-id]", "data-ab-id", ""]
      };
      const candidates = [selectors[pid]];
      if (pid === "aks-commerce") candidates.push(
        ["#slAksSignalTable tbody tr[data-sig-name]", "data-sig-name", "sig:"],
        ["#slAksTopo [data-topo-node]", "data-topo-node", ""]
      );
      if (pid === "forecast-learning") candidates.push(
        ["#slForecastMetricsTable tbody tr[data-forecast-bin]", "data-forecast-bin", "metric:"],
        ["#slForecastHeatmap .sl-hm-cell", "data-hm-row", "cell:"],
        ["#slForecastOutcomeList [data-outcome-key]", "data-outcome-key", "out:"]
      );
      let item = requestedLabItem(pid);
      if (!item && query) {
        for (const [selector, attribute, prefix] of candidates) {
          const match = Array.from(document.querySelectorAll(selector)).find((element) =>
            [element.textContent, ...Array.from(element.attributes).filter((attr) =>
              attr.name.startsWith("data-") || attr.name === "aria-label").map((attr) => attr.value)]
              .join(" ").toLowerCase().includes(query.toLowerCase()));
          if (match) {
            item = prefix + match.getAttribute(attribute);
            if (prefix === "cell:") item += `-${match.getAttribute("data-hm-col")}`;
            break;
          }
        }
      }
      if (!item && !query) item = opts?.fallbackItem || "";
      if (!item && !query) return false;
      const allowAutoOpen = canAutoOpenDeepLink(pid, item || query, opts);
      // Only an address that names an item scrolls to it. A row chosen by default stays where it is.
      const named = Boolean(requestedLabItem(pid) || query);
      const effectiveOpts = { ...(opts || {}), allowAutoOpen, skipFocus: Boolean(opts?.skipFocus) || !named };
      const selected = Boolean(item && applyDeepLinkForPanel(pid, item, effectiveOpts));
      const panel = document.querySelector(`.panel-view[data-panel-id="${pid}"]`);
      if (panel) panel.dataset.deepLinkStatus = selected ? "selected" : "not-found";
      if (!selected) {
        if (panel) panel.querySelectorAll('.is-selected, .sl-row-selected, [aria-selected="true"]').forEach((element) => {
          element.classList.remove("is-selected", "sl-row-selected");
          element.setAttribute("aria-selected", "false");
        });
        const backdrop = document.getElementById("fdaiDrawerBackdrop");
        if (backdrop) backdrop.hidden = true;
        if (!(opts && (opts.skipFocus || opts.fromPulse)) && !isLabChatOpen()) {
          toast("요청한 항목 또는 검색어에 일치하는 실험실 기록이 없습니다.");
        }
      }
      return selected;
    }

    function applyDeepLinkForPanel(pid, itemId, opts) {
      const clean = String(itemId || "").trim();
      const doFocus = !(opts && opts.skipFocus);
      const canOpenOverlay = doFocus && opts?.allowAutoOpen !== false && !isLabChatOpen();
      if (!clean) return false;

      // The threat map opens its own items when its data arrives.
      if (pid === "threat-map") return true;
      if (pid === "agent-gateway") return canOpenOverlay ? agOpenById(clean) : true;

      if (pid === "labs") {
        const rows = Array.from(document.querySelectorAll("#slRecentRunsTable tbody tr[data-run-id]"));
        const tr = rows.find((r) => r.getAttribute("data-run-id") === clean)
          || rows.find((r) => (r.getAttribute("data-run-id") || "").toLowerCase() === clean.toLowerCase());
        if (!tr) return false;
        tr.hidden = false;
        rows.forEach((r) => {
          const on = r === tr;
          r.classList.toggle("sl-row-selected", on);
          r.classList.toggle("is-selected", on);
          r.setAttribute("aria-selected", String(on));
        });
        if (doFocus && !isLabChatOpen()) Sel.focus(tr);
        const run = activeSummaryRunsMap[tr.getAttribute("data-run-id")];
        if (run && canOpenOverlay) openSummaryRunDrawer(run, tr, { skipUrl: true });
        return true;
      }

      if (pid === "aks-commerce") {
        if (clean.startsWith("tr:") || Object.hasOwn(activeAksTransitionsMap, clean)) {
          const tid = clean.startsWith("tr:") ? clean.slice(3) : clean;
          const rows = Array.from(document.querySelectorAll("#slAksTransTable tbody tr[data-trans-id]"));
          const tr = rows.find((r) => r.getAttribute("data-trans-id") === tid)
            || rows.find((r) => (r.getAttribute("data-trans-id") || "").toLowerCase() === tid.toLowerCase());
          if (!tr) return false;
          rows.forEach((r) => {
            const on = r === tr;
            r.classList.toggle("sl-row-selected", on);
            r.classList.toggle("is-selected", on);
            r.setAttribute("aria-selected", String(on));
          });
          if (doFocus && !isLabChatOpen()) Sel.focus(tr);
          if (canOpenOverlay) {
            const trItem = activeAksTransitionsMap[tr.getAttribute("data-trans-id")];
            if (trItem) openAksTransitionDrawer(trItem, tr, { skipUrl: true });
          }
          return true;
        }
        if (clean.startsWith("sig:") || Object.hasOwn(activeAksSignalsMap, clean)) {
          const sname = clean.startsWith("sig:") ? clean.slice(4) : clean;
          const rows = Array.from(document.querySelectorAll("#slAksSignalTable tbody tr[data-sig-name]"));
          const tr = rows.find((r) => r.getAttribute("data-sig-name") === sname);
          if (!tr) return false;
          rows.forEach((r) => {
            const on = r === tr;
            r.classList.toggle("sl-row-selected", on);
            r.classList.toggle("is-selected", on);
            r.setAttribute("aria-selected", String(on));
          });
          if (doFocus && !isLabChatOpen()) Sel.focus(tr);
          if (canOpenOverlay) {
            const sig = activeAksSignalsMap[sname];
            if (sig) openAksSignalDrawer(sig, tr, { skipUrl: true });
          }
          return true;
        }
        const nodes = Array.from(document.querySelectorAll("[data-topo-node]"));
        const nodeEl = nodes.find((n) => n.getAttribute("data-topo-node") === clean)
          || nodes.find((n) => (n.getAttribute("data-topo-node") || "").toLowerCase() === clean.toLowerCase());
        if (!nodeEl) return false;
        nodes.forEach((node) => {
          const on = node === nodeEl;
          node.classList.toggle("is-selected", on);
          node.setAttribute("aria-selected", String(on));
        });
        const resolvedNode = nodeEl.getAttribute("data-topo-node") || clean;
        if (doFocus && !isLabChatOpen()) Sel.focus(nodeEl);
        if (canOpenOverlay) openNodeDrawer(resolvedNode, nodeEl, { skipUrl: true });
        return true;
      }

      if (pid === "assurance-twin") {
        const keys = Object.keys(activeTwinPrMap);
        const matchKey = keys.find((k) => k === clean)
          || keys.find((k) => k.toLowerCase() === clean.toLowerCase() || String(activeTwinPrMap[k]?.reviewKey || "").toLowerCase() === clean.toLowerCase());
        if (!matchKey) return false;
        const row = Array.from(document.querySelectorAll("#slTwinPrTable tbody tr[data-twin-pr]"))
          .find((element) => element.getAttribute("data-twin-pr") === matchKey);
        if (row) row.hidden = false;
        selectTwinPr(matchKey, true, { skipUrl: true, focus: doFocus });
        if (canOpenOverlay) openTwinDetailDrawer(matchKey, row, { skipUrl: true });
        return true;
      }

      if (pid === "forecast-learning") {
        const circles = Array.from(document.querySelectorAll("#slCalSeriesGroup circle[data-cal-idx]"));
        const circle = circles.find((element) => element.getAttribute("data-cal-raw") === clean)
          || (clean.startsWith("bin:") ? circles.find((element) => element.getAttribute("data-cal-idx") === clean.slice(4)) : null);
        if (circle) {
          selectForecastCalPoint(circle, {
            rawKey: circle.getAttribute("data-cal-raw") || clean,
            tip: circle.getAttribute("data-cal-tip") || ""
          }, { skipUrl: true, focus: doFocus, open: canOpenOverlay });
          return true;
        }
        if (clean.startsWith("metric:")) {
          const key = clean.slice(7);
          const tr = Array.from(document.querySelectorAll("#slForecastMetricsTable tbody tr[data-forecast-bin]"))
            .find((element) => element.getAttribute("data-forecast-bin") === key);
          if (!tr) return false;
          selectForecastMetricsRow(key, tr, { skipUrl: true, focus: doFocus, open: canOpenOverlay });
          return true;
        }
        if (clean.startsWith("cell:")) {
          const parts = clean.slice(5).split("-");
          if (parts.length === 2) {
            const cell = Array.from(document.querySelectorAll("#slForecastHeatmap .sl-hm-cell"))
              .find((element) => element.getAttribute("data-hm-row") === parts[0] && element.getAttribute("data-hm-col") === parts[1]);
            if (!cell) return false;
            activateHeatmapCell(cell, true, { skipUrl: true, open: canOpenOverlay });
            if (doFocus) Sel.focus(cell);
            return true;
          }
        }
        if (clean.startsWith("out:")) {
          const key = clean.slice(4);
          const rows = Array.from(document.querySelectorAll("#slForecastOutcomeList .sl-ratio-row[data-outcome-key]"));
          const row = rows.find((r) => r.getAttribute("data-outcome-key") === key);
          if (!row) return false;
          if (typeof row.fdaiPick === "function") row.fdaiPick({ skipUrl: true, open: canOpenOverlay });
          if (doFocus) Sel.focus(row);
          return true;
        }
        return false;
      }

      if (pid === "conversation-assurance") {
        const rows = Array.from(document.querySelectorAll("#slConvTable tbody tr[data-conv-id]"));
        const tr = rows.find((r) => r.getAttribute("data-conv-id") === clean)
          || rows.find((r) => (r.getAttribute("data-conv-id") || "").toLowerCase() === clean.toLowerCase());
        if (!tr) return false;
        if (tr.hidden) tr.hidden = false;
        selectConvRow(tr, { skipUrl: true, focus: doFocus });
        if (canOpenOverlay) openConvDetailDrawer(tr.getAttribute("data-conv-id"), tr, { skipUrl: true });
        return true;
      }

      if (pid === "context-selection-comparisons") {
        const rows = Array.from(document.querySelectorAll("#slAbTable tbody tr[data-ab-id]"));
        const tr = rows.find((r) => r.getAttribute("data-ab-id") === clean)
          || rows.find((r) => (r.getAttribute("data-ab-id") || "").toLowerCase() === clean.toLowerCase());
        if (!tr) return false;
        if (tr.hidden) tr.hidden = false;
        selectAbRow(tr, { skipUrl: true, focus: doFocus });
        if (canOpenOverlay) openAbDetailDrawer(tr.getAttribute("data-ab-id"), tr, { skipUrl: true });
        return true;
      }

      return false;
    }

    /* =====================================================================
       LIVE HYDRATION & BOOTSTRAP
       ===================================================================== */
    function startLabHydration() {
      ++probeGeneration;
      Object.keys(lastHydratedDigest).forEach((k) => { delete lastHydratedDigest[k]; });
      Object.keys(lastHydratedAt).forEach((k) => { delete lastHydratedAt[k]; });
      lastLabPulseSig = "";
      pendingPanelRender.clear();
      setApiErrorBanner(false);
      syncLiveBoundaryBarVisibility();

      const activePid = getActivePanelId();
      lastActivatedLabPanel = activePid;
      activeForecastItemId = null;
      LAB_IDS.forEach((pid) => {
        const sec = document.querySelector(`.panel-view[data-panel-id="${pid}"]`);
        if (sec) sec.removeAttribute("data-live-hydrated");
        if (pid === activePid) {
          if (typeof LIVE_EMPTY_RENDERERS[pid] === "function") {
            LIVE_EMPTY_RENDERERS[pid]("불러오는 중입니다.");
          }
        } else {
          pendingPanelRender.add(pid);
        }
      });
      probePanelApi(activePid, buildActiveLabQuery(activePid), { force: true });
      if (window.fdaiV1Live && typeof window.fdaiV1Live.getLastPulse === "function") {
        const lastP = window.fdaiV1Live.getLastPulse();
        if (lastP) {
          lastLabPulseTick = -1;
          handleLabLivePulse(lastP);
        }
      }
    }

    function syncLabsLocaleAwareElements(rootEl) {
      const i18n = window.fdaiV1I18n;
      if (!i18n || typeof i18n.isEn !== "function" || typeof i18n.translate !== "function") return;
      const isEn = i18n.isEn();
      const scope = rootEl || document.getElementById("fdaiMain") || document;

      // Sync UI status text inside <code> elements skipped by the shared i18n walker (SKIP_TAGS).
      const codeSelectors = [
        "#agPromptPreviewCode",
        "#agInspResponseCode"
      ];
      scope.querySelectorAll(codeSelectors.join(",")).forEach((el) => {
        if (!el || el.childElementCount > 0) return;
        const cur = (el.textContent || "").trim();
        if (!cur) return;
        if (/[\uAC00-\uD7A3]/.test(cur)) {
          el.dataset.slOrigKo = cur;
        }
        const origKo = el.dataset.slOrigKo;
        if (!origKo) return;
        if (isEn) {
          const translated = i18n.translate(origKo);
          if (translated && translated !== cur) el.textContent = translated;
        } else if (cur !== origKo) {
          el.textContent = origKo;
        }
      });

      // Sync custom attributes outside shared TRANSLATABLE_ATTRS.
      const customAttrs = [
        { el: document.getElementById("slCalSvg"), attr: "data-ut-chart-title" },
        { el: document.body, attr: "data-domain-label" }
      ];
      customAttrs.forEach(({ el, attr }) => {
        if (!el || !el.hasAttribute(attr)) return;
        const dataKey = `slOrig_${attr.replace(/[^a-zA-Z0-9]/g, "_")}`;
        const cur = el.getAttribute(attr) || "";
        if (!el.dataset[dataKey] && /[\uAC00-\uD7A3]/.test(cur)) {
          el.dataset[dataKey] = cur;
        }
        const origKo = el.dataset[dataKey];
        if (!origKo) return;
        if (isEn) {
          const translated = i18n.translate(origKo);
          if (translated && translated !== cur) el.setAttribute(attr, translated);
        } else if (cur !== origKo) {
          el.setAttribute(attr, origKo);
        }
      });
    }

    window.addEventListener("fdai:locale-change", (ev) => {
      const lang = ev && ev.detail && (ev.detail.lang === "en" || ev.detail.lang === "ko")
        ? ev.detail.lang
        : (window.fdaiV1I18n && window.fdaiV1I18n.isEn && window.fdaiV1I18n.isEn() ? "en" : "ko");
      const activePid = getActivePanelId();
      const mainEl = document.getElementById("fdaiMain");
      const drawerEl = document.getElementById("fdaiDrawerBackdrop");

      if (activePid === "agent-gateway" && typeof agRenderSummary === "function" && typeof agState !== "undefined" && agState.summary) {
        agRenderSummary(agState.summary);
      } else if (activePid === "assurance-twin" && typeof renderTwinSimReport === "function" && typeof lastSimReport !== "undefined" && lastSimReport) {
        renderTwinSimReport(lastSimReport);
      }

      if (window.fdaiV1I18n && typeof window.fdaiV1I18n.apply === "function") {
        if (mainEl) window.fdaiV1I18n.apply(lang, mainEl);
        if (drawerEl) window.fdaiV1I18n.apply(lang, drawerEl);
      }
      syncLabsLocaleAwareElements(mainEl);
      enhancePanelTips(activePid);
    });

    function resolveInitialLabPanel() {
      const pathMatch = location.pathname.match(/^\/labs\/([a-z0-9-]+)\/?$/i);
      if (pathMatch && LAB_IDS.has(pathMatch[1])) return pathMatch[1];
      if (typeof window.fdaiResolvePanelFromLocation === "function") {
        const fromShell = window.fdaiResolvePanelFromLocation();
        if (fromShell && LAB_IDS.has(fromShell)) return fromShell;
      }
      const m = location.hash.match(/tab=([a-z0-9-]+)/i);
      if (m && LAB_IDS.has(m[1])) return m[1];
      return window.__FDAI_V1_BOOTSTRAP__?.defaultPanel || "labs";
    }

    window.addEventListener("DOMContentLoaded", () => {
      const initial = resolveInitialLabPanel();
      const targetId = LAB_IDS.has(initial) ? initial : "labs";
      const views = document.querySelectorAll(".panel-view[data-panel-id]");
      let target = document.querySelector(`.panel-view[data-panel-id="${targetId}"]`);
      if (!target) target = views[0];
      if (target) {
        lastActivatedLabPanel = target.getAttribute("data-panel-id") || "labs";
        const title = target.getAttribute("data-panel-title") || "실험실 개요";
        const summary = target.getAttribute("data-panel-summary") || "";
        views.forEach((v) => { v.hidden = v !== target; });
        setTxt("activePanelTitle", title);
        if (summary) setTxt("activePanelSubtitle", summary);
        const ctxText = `개발 전용 실험실 / ${title}`;
        setTxt("chatCtxBadge", ctxText);
        setTxt("chatInspContext", ctxText);
        if (summary) setTxt("chatInspSummary", `${title} 컨텍스트 요약: ${summary}`);
      }
      syncDisclosureBodies(document.getElementById("fdaiMain"));
      initSortableTables();
      restoreLabFilterState();
      syncDisputeCharCount();
      syncGlobalSubscriptionScope(false);
      /* Sync SVG/CSS custom properties cleanly on live light<->dark theme switch */
      try {
        const themeObserver = new MutationObserver(() => {
          const activePid = getActivePanelId();
          if (activePid === "forecast-learning") {
            const selected = document.querySelector("#slCalSeriesGroup circle.is-selected");
            if (selected) moveCalCrosshair(selected.getAttribute("cx"), selected.getAttribute("cy"));
          }
        });
        themeObserver.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme", "data-reduced-motion"] });
      } catch (_e) { window.__fdaiReportDiag?.("labs", _e); }
      const aksOnt = document.getElementById("slAksOntLink");
      if (aksOnt) aksOnt.href = Sel.buildUrl("ontology", "");
      const abMod = document.getElementById("slAbModelsLink");
      if (abMod) abMod.href = Sel.buildUrl("settings-models", "");
      const topoWrap = document.getElementById("slAksTopo");
      if (topoWrap && !topoWrap.dataset.slKeyNav) {
        topoWrap.dataset.slKeyNav = "1";
        topoWrap.addEventListener("keydown", (ev) => {
          if (ev.key !== "ArrowRight" && ev.key !== "ArrowLeft") return;
          const nodes = Array.from(topoWrap.querySelectorAll("[data-topo-node]"));
          const cur = ev.target instanceof Element ? ev.target.closest("[data-topo-node]") : null;
          const idx = cur ? nodes.indexOf(cur) : -1;
          if (idx < 0 || !nodes.length) return;
          ev.preventDefault();
          const nextIdx = ev.key === "ArrowRight" ? (idx + 1) % nodes.length : (idx - 1 + nodes.length) % nodes.length;
          nodes[nextIdx]?.focus();
        });
      }
      document.addEventListener("keydown", (ev) => {
        if (ev.key !== "Escape") return;
        const backdrop = document.getElementById("fdaiDrawerBackdrop");
        if (backdrop && !backdrop.hidden) {
          document.getElementById("fdaiDrawerClose")?.click();
          return;
        }
        const active = document.activeElement;
        if (active && active.matches && active.matches("input[type='search'].search-input")) {
          if (active.value) {
            active.value = "";
            active.dispatchEvent(new Event("input", { bubbles: true }));
          } else {
            active.blur();
          }
        }
      });
      syncLabTabsChrome();
      startLabHydration();
      enhanceLabCode(document.getElementById("fdaiMain"));
      installLabButtonTooltips(document.getElementById("fdaiMain"));
      installLabButtonTooltips(document.getElementById("fdaiDrawerBackdrop"));
      window.setTimeout(() => {
        enhancePanelTips();
        syncLabTabsChrome();
        syncLiveBoundaryBarVisibility();
        syncLabsLocaleAwareElements(document.getElementById("fdaiMain"));
      }, 30);
    });
  })();
