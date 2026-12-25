/* @include: shared/rule-text.js */
    /* The threat map is a separate asset and names the same rules. */
    window.fdaiLabsRuleText = {
      name: opsRuleNameKo,
      reason: opsReasonKo,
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
        verdictCls: rev.verdict_tone || "tone-neutral",
        verdict: rev.verdict_label || rev.verdict || "미측정",
        afterCount: rev.verdict === "unmeasured" || rev.verdict === "not_found_in_postgres"
          ? "미측정"
          : (fCount === null ? "미측정" : `위반 ${fCount}건`),
        afterCls: rev.verdict_tone || "tone-neutral",
        resTitle: `영향받는 리소스 (${humanResList.length}건)`,
        before: (Array.isArray(rev.before) ? rev.before : []).map(String),
        after: (Array.isArray(rev.after) ? rev.after : []).map(String),
        res: humanResList,
        act: rev.activity_id || "-",
        corr: rev.correlation_id || "-",
        digest: rev.evidence_digest || "-",
        rev: rev.source_revision || "-",
        fresh: rev.freshness || "미측정",
        withheld: rev.withheld || "-"
      };
    }

    LAB_HYDRATORS["assurance-twin"] = (data, _env, opts) => {
      if (typeof syncTwinSimulatorTargets === "function" && !(opts && opts.skipRebuild)) {
        syncTwinSimulatorTargets(data.simulator_targets, true);
      }
      if (data.posture && typeof data.posture === "object") {
        const rev = data.posture.revision || "미측정";
        const resCnt = typeof data.posture.cloud_resource_count === "number"
          ? data.posture.cloud_resource_count
          : data.posture.ontology_resource_count;
        setTxt("slTwinRevisionPill", `실측 기준선 · ${rev}${typeof resCnt === "number" ? ` · 리소스 ${resCnt}개` : ""}`);
        setTxt("slTwinBeforeTitle", `적용 전 · 운영 온톨로지 기준선 (${rev})`);
        setPlainBadge(
          document.getElementById("slTwinBeforeBadge"),
          typeof data.posture.compliant_count === "number" ? "tone-live" : "tone-neutral",
          typeof data.posture.compliant_count === "number" ? `준수 ${data.posture.compliant_count}건` : "미측정"
        );
      } else {
        setTxt("slTwinRevisionPill", "온톨로지 기준선: 미측정");
        setTxt("slTwinBeforeTitle", "적용 전 · 현재 보안·정책 상태");
        setPlainBadge(document.getElementById("slTwinBeforeBadge"), "tone-neutral", "미측정");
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
            applyTwinDetail(activeTwinPrMap[targetKey]);
          } else {
            applyTwinDetail(mappedDetail);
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
        const sel = document.getElementById("slTwinPrSelect");
        if (sel) {
          const opt = document.createElement("option");
          opt.value = "";
          opt.textContent = "수집된 사전 검증 리뷰 없음";
          sel.replaceChildren(opt);
        }
        renderEmptyTableRow(document.querySelector("#slTwinPrTable tbody"), 5, "수집된 사전 검증 리뷰가 없습니다 (미측정).");
        setTxt("slTwinListCount", "표시: 0 / 0 리뷰");
        const twinEmpty = document.getElementById("slTwinEmpty");
        if (twinEmpty) twinEmpty.hidden = true;
        setBadge(document.getElementById("slTwinVerdict"), "tone-neutral", "미측정");
        setPlainBadge(document.getElementById("slTwinAfterCount"), "tone-neutral", "미측정");
        setTxt("slTwinResTitle", "영향받는 리소스 (0건)");
        renderDiffLines(document.getElementById("slTwinBeforeLines"), "diff-line-del", [], "수집된 기준선 Diff 없음");
        renderDiffLines(document.getElementById("slTwinAfterLines"), "diff-line-add", [], "수집된 시뮬레이션 Diff 없음");
        renderTwinResources(document.getElementById("slTwinResources"), [], "수집된 영향 리소스가 없습니다.");
        setTxt("slTwinSummary", "수집된 사전 검증 리뷰가 없습니다 (미측정).");
        setTxt("slTwinKvVerdict", "미측정");
        setTxt("slTwinKvMode", "미측정");
        setTxt("slTwinRawKey", "-");
        setTxt("slTwinRawType", "-");
        setTxt("slTwinAct", "-");
        setTxt("slTwinCorr", "-");
        setTxt("slTwinDigest", "-");
        setTxt("slTwinRev", "-");
        setTxt("slTwinFresh", "미측정");
        setTxt("slTwinWithheld", "-");
        return;
      }

      const nextMap = {};
      const sel = document.getElementById("slTwinPrSelect");
      const tbody = document.querySelector("#slTwinPrTable tbody");
      const optFrag = document.createDocumentFragment();
      const rowFrag = document.createDocumentFragment();
      reviews.forEach((rev, idx) => {
        const key = rev.id || `rev-${idx}`;
        const fCount = typeof rev.finding_count === "number" ? rev.finding_count : null;
        const mapped = mapLiveTwinReview(rev, idx);
        nextMap[key] = mapped;
        const opt = document.createElement("option");
        opt.value = key;
        const baseTitle = humanizeTwinPolicyTitleKo(H.humanizeResourceTokens(rev.title || mapped.displayRef || key));
        opt.textContent = `#${idx + 1} · ${baseTitle}`;
        if (idx === 0) opt.selected = true;
        optFrag.appendChild(opt);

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
        tdRef.setAttribute("data-ut-title", mapped.displayRef || key);
        tdRef.setAttribute("data-ut-val", rev.verdict_label || rev.verdict || "미측정");
        tdRef.setAttribute("data-ut-meta", `원본 리뷰 키: ${rev.review_key || key}`);
        const tdVerdict = document.createElement("td");
        tdVerdict.appendChild(makeInlineStatusSpan(rev.verdict_tone || "tone-neutral", rev.verdict_label || rev.verdict || "미측정"));
        const tdMode = makeCell(H.mode(rev.mode || "shadow"), "");
        const tdCnt = makeCell(rev.verdict === "unmeasured" || fCount === null ? "-" : `${fCount}건`, "sl-num-cell");
        const tdFresh = document.createElement("td");
        tdFresh.appendChild(makeInlineStatusSpan(rev.verdict === "unmeasured" ? "tone-neutral" : "tone-live", rev.freshness || "미측정"));
        tr.append(tdRef, tdVerdict, tdMode, tdCnt, tdFresh);
        rowFrag.appendChild(tr);
      });
      activeTwinPrMap = nextMap;
      if (sel) sel.replaceChildren(optFrag);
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
        allOpt.textContent = `전체 모델 · 구간 (${lastForecastBins.length})`;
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
      const itemKey = `metric:${entry.key}`;
      activeForecastItemId = itemKey;
      const detail = forecastBinDetail(entry.bin, entry.label);
      const summaryTxt = detail.summary;
      setForecastDetail(detail.title, detail.summary, detail.rows, detail.next);
      setTxt("slForecastTechKey", entry.key);
      syncForecastInspectorFocus(entry.statusTxt, entry.tone);
      const insp = document.getElementById("slForecastInspector");
      if (insp) insp.dataset.selectedItem = itemKey;
      updateLabChatContext("예측 모델 학습", entry.label, summaryTxt);
      if (!(opts && opts.skipUrl) && getActivePanelId() === "forecast-learning") {
        Sel.set(itemKey, { push: false });
      }
    }

    function syncForecastFilterView() {
      const t0 = performance.now();
      const tbody = document.querySelector("#slForecastMetricsTable tbody");
      activeForecastBinsMap = {};
      const perSel = document.getElementById("slForecastPeriodFilter");
      const modSel = document.getElementById("slForecastModelFilter");
      const searchEl = document.getElementById("slForecastMetricsSearch");
      const resetBtn = document.getElementById("slForecastFilterResetBtn");
      const period = perSel ? perSel.value : "14d";
      const model = modSel ? modSel.value : "all";
      const q = (searchEl?.value || "").trim();
      const qLower = q.toLowerCase();
      const activeCnt = (period !== "14d" ? 1 : 0) + (model !== "all" ? 1 : 0) + (q ? 1 : 0);
      if (resetBtn) {
        resetBtn.hidden = activeCnt === 0;
        if (activeCnt > 0) resetBtn.textContent = `필터 초기화 (${activeCnt})`;
      }
      setTxt("slForecastFilterStatus", `조회 조건: ${period} · ${model === "all" ? "전체 모델" : model}`);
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
        const tr = document.createElement("tr");
        const td = makeCell("수집된 학습 지표 표본이 없습니다 (미측정).", "cell-muted");
        td.colSpan = 5;
        tr.appendChild(td);
        tbody.replaceChildren(tr);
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
        const tone = !hasSample ? "tone-neutral" : (Number(bin.pass_rate_pct) >= 80 ? "tone-live" : "tone-sre");
        const statusTxt = !hasSample ? "미측정" : (Number(bin.pass_rate_pct) >= 80 ? "양호" : "보정 필요");
        activeForecastBinsMap[key] = { bin, idx, key, label, total, passed, hasSample, rateTxt, tone, statusTxt };
        tr.tabIndex = 0;
        tr.style.cursor = "pointer";
        tr.setAttribute("data-forecast-bin", key);
        const lblCell = makeCell(label, "cell-strong");
        if (q) labHighlightText(lblCell, q);
        tr.append(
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
      const elapsedMs = Math.max(1, Math.round(performance.now() - t0));
      const latEl = document.getElementById("slForecastLatencyChip");
      if (latEl) {
        latEl.dataset.tzClockOnly = "1";
        labStampTzEl(latEl, new Date().toISOString(), `처리 지연: ${labFormatDurationMs(elapsedMs)} · 학습 기준 `, "");
      }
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
    document.getElementById("slForecastAskChatBtn")?.addEventListener("click", () => {
      if (typeof window.fdaiOpenChatWithPrompt !== "function") {
        toast("채팅 연동이 아직 준비되지 않았습니다. 잠시 후 다시 시도하세요.");
        return;
      }
      const sourceLbl = document.getElementById("slForecastActiveSource")?.textContent?.trim() || "예측 모델 학습";
      const itemTitle = document.getElementById("slForecastInspTitle")?.textContent?.trim() || sourceLbl;
      const techKey = document.getElementById("slForecastTechKey")?.textContent?.trim() || "-";
      const summary = document.getElementById("slForecastSummary")?.textContent?.trim() || "";
      const rec = document.getElementById("slForecastRecommendation")?.textContent?.trim() || "";
      const prompt = `[실험실 · 예측 모델 학습] '${itemTitle}' (키: ${techKey}) · ${summary} ${rec ? `[권장 조치: ${rec}] ` : ""}실측 정확도 근거와 보정 방안을 분석해 줘. (읽기 전용)`;
      window.fdaiOpenChatWithPrompt(prompt, {
        autoSend: true,
        focusContext: {
          source_domain: "labs",
          source_panel: "forecast-learning",
          entity_id: activeForecastItemId || techKey,
          display_title: itemTitle,
          raw_reason: techKey
        }
      });
    });
    labAttachColumnPicker("slForecastMetricsTable", "slForecastMetricsColPickerBtn");

    document.getElementById("slForecastPeriodFilter")?.addEventListener("change", () => {
      const p = document.getElementById("slForecastPeriodFilter")?.value || "14d";
      if (getActivePanelId() === "forecast-learning") {
        setLabUrlParams({ period: p === "14d" ? null : p });
      }
      syncForecastFilterView();
      if (isLabLiveMode() && getActivePanelId() === "forecast-learning") {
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
      const perSel = document.getElementById("slForecastPeriodFilter");
      const modSel = document.getElementById("slForecastModelFilter");
      const searchEl = document.getElementById("slForecastMetricsSearch");
      if (perSel) perSel.value = "14d";
      if (modSel) modSel.value = "all";
      if (searchEl) searchEl.value = "";
      if (getActivePanelId() === "forecast-learning") {
        setLabUrlParams({ period: null, model: null });
      }
      syncForecastFilterView();
      if (isLabLiveMode() && getActivePanelId() === "forecast-learning") {
        probePanelApi("forecast-learning", buildActiveLabQuery("forecast-learning"), { force: true });
      }
    });

    document.getElementById("slForecastMetricsCsvBtn")?.addEventListener("click", (ev) => {
      exportTableToCsv("slForecastMetricsTable", "forecast-metrics", ev.currentTarget);
    });
    document.getElementById("slForecastMetricsJsonlBtn")?.addEventListener("click", (ev) => {
      const per = document.getElementById("slForecastPeriodFilter")?.value || "14d";
      const mod = document.getElementById("slForecastModelFilter")?.value || "all";
      const records = lastForecastBins
        .filter((b, idx) => mod === "all" || String(b.mechanism || `bin-${idx + 1}`) === mod)
        .map((bin, idx) => {
          const total = typeof bin.total === "number" ? bin.total : 0;
          const hasSample = total > 0 && bin.pass_rate_pct !== null && bin.pass_rate_pct !== undefined && Number.isFinite(Number(bin.pass_rate_pct));
          return {
            period: per,
            mechanism: bin.mechanism || `bin-${idx + 1}`,
            label: bin.display_label || H.mechanism(bin.mechanism || `bin-${idx + 1}`),
            samples: total > 0 ? total : null,
            passed: hasSample ? bin.passed : null,
            hit_rate_pct: hasSample ? Number(bin.pass_rate_pct) : null,
            measurement_status: hasSample ? "measured" : "not-measured"
          };
        });
      labExportJsonl(records, "forecast-metrics", ev.currentTarget);
    });

    document.getElementById("slForecastChecklistBtn")?.addEventListener("click", (ev) => {
      const per = document.getElementById("slForecastPeriodFilter")?.value || "14d";
      const mod = document.getElementById("slForecastModelFilter")?.value || "all";
      const driftBins = lastForecastBins.filter((b) => {
        const total = typeof b.total === "number" ? b.total : 0;
        return total === 0 || b.pass_rate_pct == null || Number(b.pass_rate_pct) < 80;
      });
      const detail = driftBins.length > 0
        ? `기간 ${per} · 모델 ${mod} · 보정/미측정 구간 ${driftBins.length}개 점검`
        : `기간 ${per} · 모델 ${mod} · 전체 ${lastForecastBins.length}개 구간 드리프트 정상 확인`;
      labAddChecklistItem("[예측 학습] 모델 드리프트 · 보정 점검", detail, ev.currentTarget, "forecast-learning");
    });

    LAB_HYDRATORS["forecast-learning"] = (data) => {
      if (data.summary && typeof data.summary === "object") {
        const benchTotal = typeof data.summary.benchmark_total === "number" ? data.summary.benchmark_total : null;
        const batchCnt = typeof data.summary.batch_count === "number" ? data.summary.batch_count : null;
        const covTotal = typeof data.summary.coverage_total === "number" ? data.summary.coverage_total : null;
        setTxt(
          "slForecastCalTitle",
          benchTotal !== null
            ? `예측 정확도 & 벤치마크 검증 곡선 (실측 · ${labFormatNumber(benchTotal, 0)}건)`
            : "예측 정확도 검증 곡선 (실측)"
        );
        const calBadge = document.getElementById("slForecastCalBadge");
        const comp = Number.isFinite(data.summary.avg_completeness_pct)
          ? labFormatPercent(data.summary.avg_completeness_pct, 1)
          : "미측정";
        const badgeTone = Number.isFinite(data.summary.avg_completeness_pct) ? "tone-live" : "tone-neutral";
        setBadge(
          calBadge,
          badgeTone,
          batchCnt !== null ? `전환 완전성 ${comp} · 배치 ${labFormatNumber(batchCnt, 0)}건` : `전환 완전성 ${comp}`
        );
        const passRate = data.summary.benchmark_pass_rate_pct != null ? labFormatPercent(data.summary.benchmark_pass_rate_pct, 1) : "미수집";
        setTxt(
          "slCalReadout",
          `실측 집계: 수집 회차 ${batchCnt !== null ? labFormatNumber(batchCnt, 0) : "미측정"}회 · 관측 범위 ${covTotal !== null ? labFormatNumber(covTotal, 0) : "미측정"}건 · 벤치마크 통과율 ${passRate} (${labFormatNumber(data.summary.benchmark_passed ?? 0, 0)}/${labFormatNumber(benchTotal ?? 0, 0)})`
        );
      } else {
        setTxt("slForecastCalTitle", "예측 정확도 검증 곡선");
        setBadge(document.getElementById("slForecastCalBadge"), "tone-neutral", "미측정");
        setTxt("slCalReadout", "아직 수집된 예측 검증 기록이 없습니다.");
      }

      const bins = Array.isArray(data.calibration_bins) ? data.calibration_bins : [];
      if (bins.length > 0) {
        const spanX = bins.length > 1 ? 380 / (bins.length - 1) : 0;
        const svgPoints = bins.map((bin, idx) => {
          const pct = Math.max(0, Math.min(100, Number(bin.pass_rate_pct || 0)));
          const cx = bins.length === 1 ? 310 : Math.round(120 + idx * spanX);
          const cy = Math.round(188 - (pct / 100) * 168);
          const tone = pct >= 50 ? "live" : "sre";
          const mechLabel = bin.display_label || H.mechanism(bin.mechanism || `bin-${idx + 1}`);
          return {
            cx,
            cy,
            rawKey: bin.mechanism || `bin:${idx}`,
            fill: tone === "live" ? "var(--sig-live)" : "var(--sig-sre)",
            utTitle: `검증 통과율 · ${mechLabel}`,
            utVal: `${pct}%`,
            utMeta: `표본 ${bin.total ?? 0}건 · 통과 ${bin.passed ?? 0}건`,
            detail: forecastBinDetail(bin, mechLabel),
            utTone: tone,
            tip: `${mechLabel}: 통과 ${bin.passed ?? 0}/${bin.total ?? 0} (${pct}%)`
          };
        });
        renderCalSvgSeries(svgPoints, null);
        const measuredBins = bins.filter((b) => Number(b.total || 0) > 0 && b.pass_rate_pct != null);
        if (measuredBins.length > 0) {
          const sorted = measuredBins.slice().sort((a, b) => Number(b.pass_rate_pct) - Number(a.pass_rate_pct));
          const best = sorted[0];
          const worst = sorted[sorted.length - 1];
          const totalSamples = measuredBins.reduce((acc, b) => acc + Number(b.total || 0), 0);
          const bestLbl = best.display_label || H.mechanism(best.mechanism || "");
          const worstLbl = worst.display_label || H.mechanism(worst.mechanism || "");
          setTxt(
            "slForecastSummary",
            `검증 항목 ${measuredBins.length}개를 표본 ${totalSamples.toLocaleString()}건으로 확인했습니다. 통과율은 '${bestLbl}' ${Number(best.pass_rate_pct).toFixed(1)}%로 가장 높고 '${worstLbl}' ${Number(worst.pass_rate_pct).toFixed(1)}%로 가장 낮습니다.`
          );
          setTxt(
            "slForecastRecommendation",
            Number(worst.pass_rate_pct) < 80
              ? `'${worstLbl}'부터 통과하지 못한 표본의 원인을 확인하세요.`
              : "모든 항목이 목표(80% 이상)를 충족합니다. 지금 할 일은 없습니다."
          );
        } else {
          setTxt("slForecastSummary", `검증 항목 ${bins.length}개가 등록됐지만 아직 표본이 없습니다.`);
          setTxt("slForecastRecommendation", "표본이 쌓이면 통과율과 할 일을 보여 줍니다.");
        }
        renderForecastMetricsTable(bins);
      } else {
        renderCalSvgSeries([], null, "수집된 벤치마크 보정 표본이 없습니다 (미측정)");
        setTxt("slForecastSummary", "수집된 벤치마크 보정 표본이 없습니다 (미측정).");
        setTxt("slForecastRecommendation", "표본이 쌓이면 통과율과 할 일을 보여 줍니다.");
        renderForecastMetricsTable([]);
      }

      const debt = data.debt_inspector && typeof data.debt_inspector === "object" ? data.debt_inspector : {};
      setForecastDetail("예측 정확도 요약", document.getElementById("slForecastSummary")?.textContent || "", [
        ["상태 전환 수집률", debt.completeness_text || "미측정"],
        ["관측 건수", debt.coverage_text || "미측정"],
        ["처음 상태만 기록", String(debt.initial_only_text || "미측정").replace(/\s*\(초기 상태 한정\)\s*/g, "")],
        ["검증 결과", debt.benchmark_text || "미측정"]
      ]);
      setForecastRetention(debt.retention_text || "미측정");
      syncForecastInspectorFocus("전체 요약", "tone-neutral");

      setTxt("slForecastHmTitle", "요일 × 시간대별 관측 커버리지 히트맵 (KST)");
      setTxt("slForecastHmDesc", "셀에 마우스를 올리거나 클릭하면 해당 시간대(KST)의 실측 관측 밀도와 미수집 구간을 확인할 수 있습니다.");
      setTxt("slHmLegend1", "<250건 관측");
      setTxt("slHmLegend2", "250~499건 집중");
      setTxt("slHmLegend3", "500건+ 고밀도");
      if (Array.isArray(data.heatmap_rows) && data.heatmap_rows.length === 7) {
        renderForecastHeatmapGrid(data.heatmap_rows, true);
      } else {
        renderForecastHeatmapGrid(buildEmptyLiveHeatmapMatrix(), true);
      }

      if (data.outcomes && Array.isArray(data.outcomes.items) && data.outcomes.items.length > 0) {
        setTxt("slForecastOutcomeTitle", `기준선 · 커버리지 결과 분포 (${data.outcomes.total ?? 0}건 실측)`);
        renderForecastOutcomes(data.outcomes.items);
      } else {
        setTxt("slForecastOutcomeTitle", "기준선 · 커버리지 결과 분포 (0건)");
        renderForecastOutcomes([], "수집된 기준선 · 커버리지 결과 분포 데이터가 없습니다 (미측정).");
      }
    };

    LAB_HYDRATORS["conversation-assurance"] = (data) => {
      const semCnt = Number(data.semantic_result_count ?? 0);
      const llmCnt = Number(data.llm_invocation_count ?? 0);
      const assessCnt = Number(data.assessment_count ?? 0);
      const casesList = Array.isArray(data.cases) ? data.cases : [];
      const agentSummary = Array.isArray(data.agent_summary) ? data.agent_summary : [];
      const zeroConvCard = document.getElementById("slConvZeroStateCard");
      if (zeroConvCard) zeroConvCard.hidden = casesList.length > 0;

      setPlainBadge(document.getElementById("slConvTopBadge1"), llmCnt > 0 ? "tone-live" : "tone-neutral", llmCnt > 0 ? `모델 호출 ${llmCnt}회` : "모델 호출: 미측정");
      setPlainBadge(
        document.getElementById("slConvTopBadge2"),
        semCnt > 0 || casesList.length > 0 ? "tone-live" : "tone-neutral",
        semCnt > 0 ? `대화 평가 ${labFormatNumber(semCnt, 0)}턴` : (casesList.length > 0 ? `점검 케이스 ${labFormatNumber(casesList.length, 0)}건` : "케이스: 미측정")
      );
      setPlainBadge(
        document.getElementById("slConvTopBadge3"),
        assessCnt > 0 ? "tone-live" : "tone-neutral",
        assessCnt > 0 ? `평가 기록 ${labFormatNumber(assessCnt, 0)}건 · 실측` : "평가 기록 미수집"
      );
      setTxt(
        "slConvPantheonSummary",
        semCnt > 0
          ? `누적 모델 호출 · 대화 평가 실측 요약 (총 ${labFormatNumber(llmCnt, 0)}회 · 평가 ${labFormatNumber(semCnt, 0)}턴 · 기록 ${labFormatNumber(assessCnt, 0)}건)`
          : `누적 모델 호출 실측 요약 (총 ${labFormatNumber(llmCnt, 0)}회 · 정식 평가 ${assessCnt > 0 ? `${labFormatNumber(assessCnt, 0)}건` : "미수집"})`
      );
      setTxt("slConvPantheonMeta", `${agentSummary.length}개 모델/기능 집계`);

      const agentHead = document.getElementById("slConvAgentHead");
      if (agentHead) {
        const tr = document.createElement("tr");
        [
          ["기능 / 모델", false],
          ["단계", false],
          ["모드", false],
          ["호출 수", true],
          ["평균 입력 토큰", true],
          ["평균 출력 토큰", true],
          ["총 토큰", true],
          ["상태", false]
        ].forEach(([h, isNum]) => {
          const th = document.createElement("th");
          th.scope = "col";
          if (isNum) th.className = "sl-table-num";
          th.textContent = h;
          tr.appendChild(th);
        });
        agentHead.replaceChildren(tr);
      }
      const agentTbody = document.querySelector("#slConvAgentTable tbody");
      if (agentTbody) {
        if (agentSummary.length === 0) {
          renderEmptyTableRow(agentTbody, 8, "수집된 LLM 호출 집계 데이터가 없습니다 (미측정).");
        } else {
          const frag = document.createDocumentFragment();
          agentSummary.forEach((row) => {
            const tr = document.createElement("tr");
            const capLabel = String(row.display_capability || row.capability_id || "-").replace(/\s*\(T[012]\)\s*$/i, "");
            const capCell = makeCell(`${capLabel} · ${row.model_key || "-"}`, "cell-strong");
            if (row.capability_id) {
              capCell.setAttribute("data-ut-title", capLabel);
              capCell.setAttribute("data-ut-val", `${row.calls ?? 0}회 호출`);
              capCell.setAttribute("data-ut-meta", `원본 기능 키: ${row.capability_id} · 모델: ${row.model_key || "-"}`);
            }
            tr.append(
              capCell,
              makeCell(row.tier || "-", "cell-mono"),
              makeCell(H.mode(row.mode), ""),
              makeCell(String(row.calls ?? 0), "sl-num-cell"),
              makeCell(String(row.avg_prompt_tokens ?? 0), "sl-num-cell"),
              makeCell(String(row.avg_completion_tokens ?? 0), "sl-num-cell"),
              makeCell(String(row.total_tokens ?? 0), "sl-num-cell")
            );
            const tdSt = document.createElement("td");
            tdSt.appendChild(makeInlineStatusSpan(row.status_tone || "tone-live", row.status_label || "실측"));
            tr.appendChild(tdSt);
            frag.appendChild(tr);
          });
          agentTbody.replaceChildren(frag);
        }
      }

      renderConvCasesTable(
        casesList,
        data.pass_count ?? 0,
        data.review_count ?? 0,
        data.fail_count ?? 0,
        `실측 대화 평가 케이스 (${casesList.length}건)`
      );
      renderDisputeListForCurrentMode();
    };

    LAB_HYDRATORS["context-selection-comparisons"] = (data) => {
      const hdrBadge = document.getElementById("slAbHeaderBadge");
      const admCnt = Number(data.admission_receipt_count ?? 0);
      const corrCnt = Number(data.correction_receipt_count ?? data.decision_evidence_count ?? 0);
      const comparisons = Array.isArray(data.comparisons) ? data.comparisons : [];
      const evalCnt = typeof data.evaluation_count === "number" ? data.evaluation_count : comparisons.length;
      if (admCnt > 0) {
        setBadge(hdrBadge, "tone-live", `근거 채택 ${labFormatNumber(admCnt, 0)}건 · 비교 ${labFormatNumber(evalCnt, 0)}건 실측`);
      } else if (corrCnt > 0 || evalCnt > 0) {
        setBadge(hdrBadge, "tone-live", `보정 기록 ${labFormatNumber(corrCnt, 0)}건 · 비교 ${labFormatNumber(evalCnt, 0)}건 실측`);
      } else {
        setBadge(hdrBadge, "tone-neutral", "미측정 (비교 기록 없음)");
      }
      renderAbComparisonsTable(comparisons, "수집된 A/B 컨텍스트 비교 평가가 없습니다 (미측정).");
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
      const effectiveOpts = { ...(opts || {}), allowAutoOpen };
      const selected = Boolean(item && applyDeepLinkForPanel(pid, item, effectiveOpts));
      const panel = document.querySelector(`.panel-view[data-panel-id="${pid}"]`);
      if (panel) panel.dataset.deepLinkStatus = selected ? "selected" : "not-found";
      if (selected && allowAutoOpen && (requestedLabItem(pid) || query)
        && typeof window.fdaiOpenInlineInspector === "function") {
        const inspector = panel?.querySelector('[data-float-inspector="panel"]');
        if (inspector) {
          window.fdaiOpenInlineInspector(inspector, null, { auto: true, source: "deeplink" });
        }
      }
      if (!selected) {
        if (panel) panel.querySelectorAll('.is-selected, .sl-row-selected, [aria-selected="true"]').forEach((element) => {
          element.classList.remove("is-selected", "sl-row-selected");
          element.setAttribute("aria-selected", "false");
        });
        const summaries = {
          "assurance-twin": "slTwinSummary", "forecast-learning": "slForecastSummary",
          "conversation-assurance": "slConvDetailMeta", "context-selection-comparisons": "slAbTitle"
        };
        if (summaries[pid]) setTxt(summaries[pid], "요청한 항목 또는 검색어에 일치하는 기록이 없습니다.");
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
          }, { skipUrl: true, focus: doFocus });
          return true;
        }
        if (clean.startsWith("cell:")) {
          const parts = clean.slice(5).split("-");
          if (parts.length === 2) {
            const cell = Array.from(document.querySelectorAll("#slForecastHeatmap .sl-hm-cell"))
              .find((element) => element.getAttribute("data-hm-row") === parts[0] && element.getAttribute("data-hm-col") === parts[1]);
            if (!cell) return false;
            activateHeatmapCell(cell, true, { skipUrl: true });
            if (doFocus) Sel.focus(cell);
            return true;
          }
        }
        if (clean.startsWith("out:")) {
          const key = clean.slice(4);
          const rows = Array.from(document.querySelectorAll("#slForecastOutcomeList .sl-ratio-row[data-outcome-key]"));
          const row = rows.find((r) => r.getAttribute("data-outcome-key") === key);
          if (!row) return false;
          if (typeof row.fdaiPick === "function") row.fdaiPick({ skipUrl: true });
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
        return true;
      }

      if (pid === "context-selection-comparisons") {
        const rows = Array.from(document.querySelectorAll("#slAbTable tbody tr[data-ab-id]"));
        const tr = rows.find((r) => r.getAttribute("data-ab-id") === clean)
          || rows.find((r) => (r.getAttribute("data-ab-id") || "").toLowerCase() === clean.toLowerCase());
        if (!tr) return false;
        if (tr.hidden) tr.hidden = false;
        selectAbRow(tr, { skipUrl: true, focus: doFocus });
        return true;
      }

      return false;
    }

    /* =====================================================================
       LIVE <-> SAMPLE MODE SWITCHING & BOOTSTRAP
       ===================================================================== */
    function applyDataMode(explicitMode) {
      const mode = explicitMode === "sample" || explicitMode === "live"
        ? explicitMode
        : (isLabLiveMode() ? "live" : "sample");
      if (currentRenderedMode === mode) return;
      currentRenderedMode = mode;
      ++probeGeneration;
      Object.keys(lastHydratedDigest).forEach((k) => { delete lastHydratedDigest[k]; });
      Object.keys(lastHydratedAt).forEach((k) => { delete lastHydratedAt[k]; });
      lastLabPulseSig = "";
      pendingPanelRender.clear();
      setApiErrorBanner(false);
      syncLiveBoundaryBarVisibility();

      const activePid = getActivePanelId();
      lastActivatedLabPanel = activePid;
      hideChaosConfirm();
      chaosVerifiedScenario = null;
      setChaosStepProgress(0);
      activeForecastItemId = null;
      if (mode === "sample") {
        stopChaosTimer("대기 (300초 상한)");
        syncStreamingIndicators(false);
        LAB_IDS.forEach((pid) => {
          const sec = document.querySelector(`.panel-view[data-panel-id="${pid}"]`);
          if (pid === activePid) {
            if (typeof SAMPLE_RENDERERS[pid] === "function") SAMPLE_RENDERERS[pid]();
            if (sec) sec.setAttribute("data-live-hydrated", "sample");
          } else {
            pendingPanelRender.add(pid);
            if (sec) sec.removeAttribute("data-live-hydrated");
          }
        });
        const badge = document.getElementById("slLiveStatusBadge");
        if (badge) {
          setBadge(badge, "tone-human", "Sample · 시연 데이터 (읽기 전용)");
          badge.setAttribute("data-ut-val", "Sample 모드");
          badge.setAttribute("data-ut-body", "Sample 모드에서는 시연용 표본 데이터를 표시합니다. Live 모드로 전환하면 실제 관측 데이터를 조회합니다.");
          badge.setAttribute("data-ut-tone", "human");
          badge.setAttribute("data-hydrated-panel", activePid);
          badge.setAttribute("data-hydrated-source", "sample");
        }
        restoreLabDeepLink(activePid);
        enhancePanelTips(activePid);
      } else {
        stopChaosTimer("대기 (300초 상한)");
        LAB_IDS.forEach((pid) => {
          const sec = document.querySelector(`.panel-view[data-panel-id="${pid}"]`);
          if (sec) sec.removeAttribute("data-live-hydrated");
          if (pid === activePid) {
            if (typeof LIVE_EMPTY_RENDERERS[pid] === "function") {
              LIVE_EMPTY_RENDERERS[pid]("Live 실측 데이터 조회 중...");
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

      if (!isLabLiveMode() && typeof SAMPLE_RENDERERS[activePid] === "function") {
        // Re-render Sample panel dynamically (avoid resetting an active chaos countdown).
        const chaosActive = activePid === "aks-commerce" && typeof chaosTimerId !== "undefined" && chaosTimerId !== null;
        if (!chaosActive) {
          SAMPLE_RENDERERS[activePid]();
        }
      } else if (activePid === "agent-gateway" && typeof agRenderSummary === "function" && typeof agState !== "undefined" && agState.summary) {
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

    window.addEventListener("fdai:data-mode-change", (ev) => {
      const m = ev && ev.detail ? ev.detail.mode : undefined;
      applyDataMode(m);
    });

    document.addEventListener("click", (ev) => {
      const btn = ev.target instanceof Element ? ev.target.closest("[data-data-mode]") : null;
      if (!btn) return;
      const mode = btn.getAttribute("data-data-mode") || "live";
      window.setTimeout(() => {
        applyDataMode(mode);
      }, 0);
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
        if (summary) setTxt("chatInspSummary", `${title} 컨텍스트 요약: ${summary} (격리 범위: lab-sandbox · 부작용 0건)`);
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
      document.getElementById("slAksCopyLinkBtn")?.addEventListener("click", (ev) => {
        copyItemDeepLink("aks-commerce", Sel.get() || activeAksService || "gateway", ev.currentTarget);
      });
      const aksOnt = document.getElementById("slAksOntLink");
      if (aksOnt) aksOnt.href = Sel.buildUrl("ontology", "");
      const fcOnt = document.getElementById("slForecastOntLink");
      if (fcOnt) fcOnt.href = Sel.buildUrl("ontology", "");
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
      applyDataMode(isLabLiveMode() ? "live" : "sample");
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
