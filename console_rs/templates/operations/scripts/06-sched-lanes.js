    /* deferred via registerPanelRenderer("processes") (Wave 4 R040) */

    /* ---------------- 13. SCHEDULER-RUNS TIMELINE ---------------- */
    const SCHED_LANES = [];
    let selectedSched = { task: "", slot: null };
    let schedFailedOnly = false;
    let lastSchedSig = "";
    function renderScheduler() {
      const body = document.getElementById("schedTimelineBody");
      const insp = document.getElementById("schedInspectorPane");
      const filter = document.getElementById("schedTaskFilter")?.value || "all";
      if (!body || !insp) return;
      const lanes = SCHED_LANES
        .filter((l) => filter === "all" || l.task === filter)
        .map((l) => {
          if (!schedFailedOnly) return l;
          const failSlots = (l.slots || []).filter((s) => s.tone === "sec" || s.tone === "sre" || (s.err && s.err !== "-"));
          return failSlots.length ? Object.assign({}, l, { slots: failSlots }) : null;
        })
        .filter(Boolean);
      const nextSig = `${filter}|${schedFailedOnly ? 1 : 0}|${selectedSched.slot?.id || ""}|${lanes.map((l) => `${l.task}:${(l.slots || []).map((s) => `${s.id}:${s.st}`).join(",")}`).join(";")}`;
      if (nextSig === lastSchedSig && body.childElementCount > 0) return;
      lastSchedSig = nextSig;
      if (!lanes.length) {
        body.replaceChildren(mkEmptyBox("정기 실행 이력 없음 (미측정 또는 0건)", "PostgreSQL 스케줄러·인벤토리·비용 분석 실행 기록이 없습니다."));
        replaceInspectorBody(insp, mkEmptyBox("선택된 실행 시도 없음", "실행 기록이 수집되면 시도별 시각, 규모, 오류 상세가 표시됩니다."));
        return;
      }
      const frag = document.createDocumentFragment();
      frag.appendChild(
        domEl(
          "div",
          { className: "ops-sched-axis" },
          domEl("span", { className: "ops-sched-axis-title", text: "작업별 최근 실행 이력 (최신순 · KST · 칩 클릭 시 상세 표시)" }),
          domEl(
            "span",
            { className: "ops-sched-legend" },
            domEl("span", { text: "✓ 정상" }),
            domEl("span", { text: "▲ 지연·주의" }),
            domEl("span", { text: "× 실패" }),
            domEl("span", { text: "○ 예정" })
          )
        )
      );
      lanes.forEach((l) => {
        const laneLabel = l.humanTask || humanizeWorkflowSlug(l.task);
        const slotCount = (l.slots || []).length;
        const slotsWrap = domEl("div", {
          className: "ops-timeline-slots",
          style: slotCount <= 2
            ? `grid-template-columns:repeat(${Math.max(1, slotCount)},minmax(92px,156px))`
            : `grid-template-columns:repeat(${Math.min(6, slotCount)},minmax(0,1fr))`,
        });
        (l.slots || []).forEach((s) => {
          const st = safeTone(s.tone);
          const sym = st === "live" ? "✓" : st === "sec" ? "×" : st === "sre" ? "▲" : "○";
          slotsWrap.appendChild(
            domEl("button", {
              type: "button",
              className: `ops-slot-pill ${s.future ? "is-future" : ""} ${selectedSched.slot && selectedSched.slot.id === s.id ? "is-active" : ""}`,
              text: `${s.t} ${sym}`,
              attrs: {
                "data-sched-task": l.task,
                "data-sched-id": s.id,
                "data-ut-title": `${laneLabel} · ${s.st}`,
                "data-ut-val": `${s.st} (${opsFormatDurationMs(s.durationMs ?? s.ms)})`,
                "data-ut-meta": `실행 ${opsFormatTime(s.rawTime || s.t)} · 오류 ${s.err}`,
                "data-ut-tone": st,
              },
              on: {
                click: (e) => {
                  selectedSched = { task: l.task, humanTask: laneLabel, slot: s };
                  clearDeepLinkNotFound("scheduler-runs");
                  reflectSelectedItemUrl(s.id);
                  renderScheduler();
                  openInlineInspectorPane(insp, e.currentTarget);
                },
              },
            })
          );
        });
        frag.appendChild(domEl("div", { className: "ops-timeline-lane" }, domEl("strong", { text: laneLabel }), slotsWrap));
      });
      body.replaceChildren(frag);
      const s = selectedSched.slot || (lanes[0] && lanes[0].slots && lanes[0].slots[0]);
      if (!s) {
        replaceInspectorBody(insp, mkEmptyBox("선택된 실행 시도 없음", "타임라인 슬롯을 선택하세요."));
        return;
      }
      const selTaskKo = selectedSched.humanTask || humanizeWorkflowSlug(selectedSched.task);
      const durText = opsFormatDurationMs(s.durationMs ?? s.ms);
      const runTimeIso = String(s.rawTime || s.startedAt || "");
      const runTimeText = opsFormatTime(runTimeIso || s.t);
      const cveTriggerKo = (tr) => (
        tr === "startup_auto" ? "서버 기동 자동 동기화"
          : tr === "manual_api" ? "운영자 수동 동기화"
          : "정기 스케줄 자동 동기화"
      );
      const isProblem = s.tone === "sec" || s.tone === "sre" || (s.err && s.err !== "-");
      const cd = s.cveDetail || null;
      const deltaLabel = cd && cd.delta_cves !== null && cd.delta_cves !== undefined
        ? (cd.delta_cves > 0 ? `+${cd.delta_cves.toLocaleString("ko-KR")}건` : (cd.delta_cves === 0 ? "0건 (변동 없음)" : `${cd.delta_cves.toLocaleString("ko-KR")}건`))
        : "최초 기록";
      let kvRows;
      let readSummary;
      let readSteps;
      let techRows;
      if (cd) {
        const errList = Array.isArray(cd.errors) ? cd.errors : [];
        const msrcErrs = errList.filter((e) => e.startsWith("msrc"));
        const kevErrs = errList.filter((e) => e.startsWith("cisa_kev"));
        const nvErrs = errList.filter((e) => e.startsWith("nvd_nvidia"));
        const total = Number(cd.merged_total_cves || 0).toLocaleString("ko-KR");
        const delta = cd.delta_cves;
        const feedBad = [msrcErrs.length ? "MSRC" : "", kevErrs.length ? "CISA KEV" : "", nvErrs.length ? "NVIDIA GPU" : ""].filter(Boolean);
        readSteps = errList.length
          ? [opsTx("실패한 피드에 연결할 수 있는지 확인한 뒤 다시 동기화하세요.", "Check the connection to the failed feed, then sync again.")]
          : [];
        readSummary = [
          errList.length
            ? opsTx(`보안 취약점(CVE) 목록을 일부만 갱신했습니다. 문제가 있는 피드: ${feedBad.join(", ") || "미확인"}.`, `The vulnerability (CVE) list was only partly updated. Feeds with a problem: ${feedBad.join(", ") || "unknown"}.`)
            : opsTx(`보안 취약점(CVE) 목록을 최신으로 갱신했습니다. 모두 ${total}건입니다.`, `The vulnerability (CVE) list is up to date with ${total} entries.`),
          typeof delta === "number"
            ? (delta === 0 ? opsTx("직전 동기화 뒤 새로 늘어난 항목은 없습니다.", "Nothing was added since the previous sync.") : opsTx(`직전 동기화보다 ${Math.abs(delta).toLocaleString("ko-KR")}건 ${delta > 0 ? "늘었습니다" : "줄었습니다"}.`, `${Math.abs(delta).toLocaleString("en-US")} ${delta > 0 ? "more" : "fewer"} than in the previous sync.`))
            : "",
        ];
        kvRows = [
          [opsTx("시작 시각", "Started at"), opsWhen(Date.parse(cd.started_at) || 0, cd.started_at)],
          [opsTx("걸린 시간", "Time taken"), durText],
          [opsTx("시작한 방식", "Started by"), opsTx(cveTriggerKo(cd.trigger), opsEnOf(cveTriggerKo(cd.trigger)))],
          [opsTx("Microsoft 보안 업데이트 (MSRC)", "Microsoft security updates (MSRC)"), msrcErrs.length ? opsTx("오류", "Error") : opsTx(`${Number(cd.msrc_delta_count || 0).toLocaleString("ko-KR")}건 받음`, `${Number(cd.msrc_delta_count || 0).toLocaleString("en-US")} received`)],
          [opsTx("실제 악용된 취약점 (CISA KEV)", "Exploited vulnerabilities (CISA KEV)"), kevErrs.length ? opsTx("오류", "Error") : opsTx(`${Number(cd.cisa_kev_count || 0).toLocaleString("ko-KR")}건`, Number(cd.cisa_kev_count || 0).toLocaleString("en-US"))],
          [opsTx("NVIDIA GPU 드라이버", "NVIDIA GPU drivers"), nvErrs.length ? opsTx("오류", "Error") : opsTx(`${Number(cd.nvidia_gpu_count || 0).toLocaleString("ko-KR")}건`, Number(cd.nvidia_gpu_count || 0).toLocaleString("en-US"))],
        ];
        if (errList.length) kvRows.push([opsTx("오류 상세", "Error details"), errList.join(" | ")]);
        techRows = [
          ["실행 ID", s.rawId || s.id],
          cd.source_revision ? ["통합 리비전", cd.source_revision] : null,
        ].filter(Boolean).slice(0, 2);
      } else {
        const reading = opsReadScheduledRun(selectedSched.task, s);
        kvRows = reading.rows;
        readSummary = reading.summary;
        readSteps = reading.steps;
        techRows = [
          ["실행 ID", s.rawId || s.id],
        ];
      }
      const activeLane = SCHED_LANES.find((l) => l.task === selectedSched.task);
      const allHistorySlots = cd && activeLane && Array.isArray(activeLane.allSlots) && activeLane.allSlots.length > 1
        ? activeLane.allSlots
        : null;
      const aiPrompt = isProblem
        ? `정기 작업 '${selTaskKo}' (${runTimeText} 실행, 상태: ${s.st}, 오류: ${s.err})의 실패·지연 원인과 안전한 대응 방안을 분석해 줘.`
        : (cd
          ? `CVE 피드 실시간 동기화(${runTimeText}, 통합 ${Number(cd.merged_total_cves || 0).toLocaleString("ko-KR")}건, MSRC Delta +${Number(cd.msrc_delta_count || 0).toLocaleString("ko-KR")}건, CISA KEV ${Number(cd.cisa_kev_count || 0).toLocaleString("ko-KR")}건 v${cd.cisa_kev_catalog_version || "-"}) 기준 최근 추가된 긴급 KEV/CVE와 우리 운영 환경 우선 점검 대상을 요약해 줘.`
          : `정기 작업 '${selTaskKo}' (${runTimeText} 실행, 상태: ${s.st}, 소요: ${durText})의 실행 결과와 점검 포인트를 요약해 줘.`);
      replaceInspectorBody(
        insp,
        opsDetailHead("/azure-icons/monitor.svg", opsTx(selTaskKo, opsEnOf(selTaskKo)), [mkBadge(s.tone, s.st, true), mkCopyLinkBtn("scheduler-runs", s.id)]),
        opsSummarySection(...readSummary),
        mkKvGrid(kvRows),
        opsNextSection(readSteps),
        domEl(
          "div",
          { className: "toolbar-inline", style: "flex-wrap:wrap;gap:6px" },
          cd
            ? domEl("a", {
                className: "cs-btn cs-btn-sm",
                text: "CVE 목록 보기 →",
                attrs: { href: "/governance/rules?framework=sec-cves", "data-action-surface": "navigate" },
              })
            : null,
          cd
            ? domEl("button", {
                type: "button",
                className: "cs-btn cs-btn-sm",
                text: "지금 동기화",
                attrs: { "data-no-float-open": "true", "data-action-surface": "mutation" },
                on: {
                  click: async (ev) => {
                    const btn = ev.currentTarget;
                    if (!(btn instanceof HTMLButtonElement) || btn.disabled) return;
                    const orig = btn.textContent || "지금 동기화";
                    btn.disabled = true;
                    btn.textContent = "동기화 중…";
                    try {
                      const resp = await fetch("/api/v1/governance/security/cves/sync", {
                        method: "POST",
                        headers: { "content-type": "application/json" },
                        body: "{}",
                      });
                      if (!resp.ok) {
                        showToast(`CVE 피드 동기화 실패 (HTTP ${resp.status})`);
                        return;
                      }
                      const schedResp = await fetch("/api/v1/operations/scheduler-runs", {
                        cache: "no-store",
                        headers: { Accept: "application/json" },
                      });
                      if (schedResp.ok) {
                        const payload = await schedResp.json();
                        const nextData = payload && payload.data ? payload.data : payload;
                        if (nextData && typeof hydrateSchedulerPanel === "function") {
                          hydrateSchedulerPanel(nextData);
                          const cveLane = SCHED_LANES.find((l) => l.task === "cve-feed-sync");
                          if (cveLane && cveLane.slots && cveLane.slots[0]) {
                            selectedSched = { task: "cve-feed-sync", humanTask: humanizeWorkflowSlug("cve-feed-sync"), slot: cveLane.slots[0] };
                            lastSchedSig = "";
                            renderScheduler();
                          }
                        }
                      }
                      showToast("최신 CVE 피드 동기화가 완료되었습니다.");
                    } catch (_err) {
                      showToast("CVE 피드 동기화 요청 중 연결 오류가 발생했습니다.");
                    } finally {
                      btn.disabled = false;
                      btn.textContent = orig;
                    }
                  },
                },
              })
            : null,
          domEl("button", {
            type: "button",
            className: "cs-btn cs-btn-sm",
            text: "상세 JSON 복사",
            attrs: { "data-no-float-open": "true", "data-action-surface": "copy" },
            on: {
              click: (ev) => opsCopyJson({
                run_id: s.rawId || s.id,
                task: selectedSched.task,
                task_label: selTaskKo,
                started_at: runTimeIso || s.t,
                time_display: runTimeText,
                status: s.st,
                duration_ms: s.durationMs ?? null,
                duration_display: durText,
                error: s.err,
                ...(cd ? { cve_sync: cd } : {}),
              }, "정기 실행 상세 JSON", ev.currentTarget),
            },
          }),
          domEl("button", {
            type: "button",
            className: "cs-btn cs-btn-sm",
            text: "체크리스트 추가",
            attrs: { "data-no-float-open": "true", "data-action-surface": "none" },
            on: {
              click: (ev) => opsAddChecklist(
                `[정기작업 ${selTaskKo}] ${runTimeText} ${s.st} (${s.err})`,
                { panel: "scheduler-runs", entityId: s.rawId || s.id },
                ev.currentTarget
              ),
            },
          }),
          domEl("button", {
            type: "button",
            className: "cs-btn cs-btn-sm cs-btn-accent",
            attrs: { "data-action-surface": "chat" },
            text: opsTx("AI에게 물어보기", "Ask AI"),
            on: {
              click: () => openChatWithPrompt(
                aiPrompt,
                { source_domain: "operations", source_panel: "scheduler-runs", entity_id: s.rawId || s.id }
              ),
            },
          })
        ),
        allHistorySlots
          ? domEl(
              "details",
              { className: "drawer-tech-details" },
              domEl(
                "summary",
                null,
                domEl("span", { text: `보관된 동기화 이력 전체 (${allHistorySlots.length}건 · 최대 30회)` }),
                domEl("span", { className: "drawer-tech-hint", text: "회차 선택" })
              ),
              domEl(
                "div",
                { className: "drawer-tech-list" },
                ...allHistorySlots.map((hs) => domEl(
                  "button",
                  {
                    type: "button",
                    className: `drawer-tech-row ${hs.id === s.id ? "is-active" : ""}`,
                    style: "width:100%;text-align:left;background:transparent;border:0;cursor:pointer;padding:4px 2px",
                    on: {
                      click: () => {
                        selectedSched = { task: selectedSched.task, humanTask: selTaskKo, slot: hs };
                        lastSchedSig = "";
                        renderScheduler();
                      },
                    },
                  },
                  domEl("span", { text: `${opsFormatTime(hs.rawTime || hs.t)} · ${hs.st}` }),
                  domEl("code", {
                    className: "cell-mono",
                    text: `${Number(hs.cveDetail?.merged_total_cves || 0).toLocaleString("ko-KR")} CVE · ${opsFormatDurationMs(hs.durationMs ?? hs.ms)}`,
                  })
                ))
              )
            )
          : null,
        mkTechDetails(techRows)
      );
    }
    document.getElementById("schedTaskFilter")?.addEventListener("change", renderScheduler);
    document.getElementById("schedFailedOnlyBtn")?.addEventListener("click", (ev) => {
      schedFailedOnly = !schedFailedOnly;
      const btn = ev.currentTarget;
      if (btn instanceof HTMLElement) {
        btn.classList.toggle("is-active", schedFailedOnly);
        btn.setAttribute("aria-pressed", String(schedFailedOnly));
        btn.setAttribute("data-sched-failed-only", String(schedFailedOnly));
      }
      lastSchedSig = "";
      renderScheduler();
    });
    document.getElementById("schedExportJsonlBtn")?.addEventListener("click", (ev) => {
      const filter = document.getElementById("schedTaskFilter")?.value || "all";
      const flat = [];
      SCHED_LANES.filter((l) => filter === "all" || l.task === filter).forEach((l) => {
        (l.allSlots || l.slots || []).forEach((s) => {
          if (schedFailedOnly && !(s.tone === "sec" || s.tone === "sre" || (s.err && s.err !== "-"))) return;
          flat.push({
            task: l.task,
            run_id: s.rawId || s.id,
            started_at: s.rawTime || s.t,
            status: s.st,
            duration_ms: s.durationMs ?? null,
            duration: s.ms,
            error: s.err,
            ...(s.cveDetail ? { cve_sync: s.cveDetail } : {}),
          });
        });
      });
      opsExportJsonl(flat, "fdai-scheduler-runs.jsonl", ev.currentTarget);
    });
    /* deferred via registerPanelRenderer("scheduler-runs") (Wave 4 R040) */

    /* ---------------- 14. BACKGROUND-TASKS ---------------- */
    const BG_TASKS = [];
    let bgFilter = "all";
    let bgQuery = "";
    function getFilteredBgTasks() {
      const bq = bgQuery.trim().toLowerCase();
      return BG_TASKS.filter((t) => {
        const isInv = t.taskSource === "inventory_progress" || String(t.id || "").toLowerCase().startsWith("inventory.");
        let fOk = true;
        if (bgFilter === "failed") {
          fOk = t.tone === "sec" || /실패|오류|차단|fail|error/i.test(`${t.status || ""} ${t.step || ""}`);
        } else if (bgFilter === "inventory") {
          fOk = isInv;
        } else if (bgFilter === "investigation") {
          fOk = !isInv;
        }
        const qOk = !bq || `${t.id || ""} ${t.summary || ""} ${t.agent || ""} ${t.status || ""} ${t.step || ""}`.toLowerCase().includes(bq);
        return fOk && qOk;
      });
    }
    function renderBgTasks() {
      const tbody = document.getElementById("bgTaskTableBody");
      if (!tbody) return;
      const rows = getFilteredBgTasks();
      if (!rows.length) {
        const emptyText = bgFilter === "failed"
          ? "실패·오류 상태인 백그라운드 작업이 없습니다."
          : (bgFilter === "inventory"
            ? "기록된 인벤토리 동기화 진행 작업이 없습니다."
            : (bgFilter === "investigation"
              ? "수집된 심층 조사 작업이 없습니다. 우측 폼에서 조회 전용 조사 초안을 검토할 수 있습니다."
              : "수집된 백그라운드 조사 작업이 없습니다 (0건). 우측 폼에서 조회 전용 작업을 등록할 수 있습니다."));
        tbody.replaceChildren(
          domEl("tr", null, domEl("td", { attrs: { colspan: "5" }, style: "text-align:center;padding:18px;color:var(--cs-text-soft)", text: emptyText }))
        );
        return;
      }
      const frag = document.createDocumentFragment();
      rows.forEach((t) => {
        const isInv = t.taskSource === "inventory_progress" || String(t.id || "").toLowerCase().startsWith("inventory.");
        const openBgDrawer = () => {
          clearDeepLinkNotFound("background-tasks");
          const facts = [
            ["작업 구분", isInv ? "인벤토리 자동 수집 (진행 원장)" : "비동기 심층 조사"],
            ["담당 · 상태", `${hActor(t.agent)} · ${t.status}`],
            ["진행 단계", t.step],
          ];
          const techFacts = [
            ["작업 ID", t.id],
          ];
          if (isInv) {
            if (t.latestSnapshot && t.latestSnapshot.id) {
              const rc = t.latestSnapshot.resource_count;
              const lc = t.latestSnapshot.link_count;
              const doneClock = t.latestSnapshot.completed_at ? opsTx(` · 완료 ${shortWhen(t.latestSnapshot.completed_at)}`, `, finished ${shortClock(t.latestSnapshot.completed_at)}`) : "";
              const snapSummary = (rc != null && lc != null)
                ? `${opsTx(`리소스 ${rc}개 · 연결 ${lc}개`, `${rc} resources, ${lc} links`)}${doneClock}`
                : `${hMode(t.latestSnapshot.status || "active")}${doneClock}`;
              const snapLabel = t.snapshotMatchKind === "time_window"
                ? "동기화 시각대 매칭 스냅샷 (±1시간)"
                : "현재 최신 인벤토리 스냅샷 (참고)";
              facts.push([snapLabel, snapSummary]);
              techFacts.push(["스냅샷 ID", t.latestSnapshot.id]);
            } else {
              facts.push(["현재 최신 인벤토리 스냅샷", "미측정 (연결된 스냅샷 정보 없음)"]);
            }
            if (t.payloadSummary && typeof t.payloadSummary === "object") {
              const ps = t.payloadSummary;
              const psParts = [];
              if (ps.scope_id) psParts.push(`범위 ${ps.scope_id}`);
              if (ps.subscription_id) psParts.push(`구독 ${ps.subscription_id}`);
              if (ps.resource_count != null) psParts.push(`리소스 ${ps.resource_count}개`);
              if (ps.observed_count != null) psParts.push(`관측 ${ps.observed_count}건`);
              if (ps.link_count != null) psParts.push(`연결 ${ps.link_count}개`);
              if (psParts.length) facts.push(["수집 요약", psParts.join(" · ")]);
            }
            if (t.nearbyInventoryAudit && Number(t.nearbyInventoryAudit.seq) > 0) {
              const na = t.nearbyInventoryAudit;
              const deltaTxt = Number.isFinite(Number(na.delta_seconds)) ? opsTx(`${na.delta_seconds}초 차이`, `${na.delta_seconds}s apart`) : opsTx("동일 시각대", "same time window");
              const cntTxt = Number(na.window_match_count) > 1 ? opsTx(` · ±5분 내 ${na.window_match_count}건`, `, ${na.window_match_count} within 5 min`) : "";
              facts.push(["동일 시각대 인벤토리 관측 (참고)", `#${na.seq} (${deltaTxt}${cntTxt}${opsTx(" · 직접 연결 아님", ", not directly linked")})`]);
              if (techFacts.length < 2) techFacts.push(["근접 관측 시퀀스", `audit:${na.seq}`]);
            }
            if (Array.isArray(t.events) && t.events.length) {
              const shownEvents = t.events.length > 6 ? t.events.slice(-6) : t.events;
              const trailSuffix = t.events.length > 6 ? ` (총 ${t.events.length}단계)` : "";
              const stageTrail = shownEvents
                .map((ev) => `${ev.sequence ?? "-"}단계 ${hMode(ev.stage || ev.state || "complete")}(${shortWhen(ev.recorded_at)})`)
                .join(" → ") + trailSuffix;
              facts.push(["단계 이력", stageTrail]);
            }
          } else if (Array.isArray(t.evidenceRefs) && t.evidenceRefs.length) {
            facts.push(["근거 참조", `${t.evidenceRefs.length}건`]);
          }
          const footerLinks = [];
          if (t.linkedAuditSeq) {
            footerLinks.push({ label: "연결된 운영 이력 보기 →", href: buildPanelItemUrl("audit", `audit:${t.linkedAuditSeq}`) });
          }
          if (isInv) {
            if (t.nearbyInventoryAudit && Number(t.nearbyInventoryAudit.seq) > 0) {
              footerLinks.push({
                label: `동일 시각대 인벤토리 관측 보기 (#${t.nearbyInventoryAudit.seq}) →`,
                href: buildPanelItemUrl("audit", `audit:${t.nearbyInventoryAudit.seq}`),
              });
            }
            footerLinks.push({ label: "스케줄러 실행 이력에서 보기 →", href: buildPanelItemUrl("scheduler-runs", "") });
            if (footerLinks.length < 3) {
              footerLinks.push({ label: "인벤토리 관련 운영 이력 검색 →", href: buildAuditSearchUrl("inventory") });
            }
          } else if (!t.linkedAuditSeq) {
            footerLinks.push(buildSafeAuditLink(t.id, t.id));
          }
          const drawerBody = isInv
            ? opsTx("리소스 목록을 자동으로 수집한 기록입니다.", "A record of an automatic resource inventory sync.")
              + (t.nearbyInventoryAudit && Number(t.nearbyInventoryAudit.seq) > 0 ? opsTx(" 같은 시각대의 관측 기록은 참고용이며 이 작업과 직접 연결되지 않습니다.", " The observation from the same time window is for reference and is not directly linked to this job.") : "")
            : opsTx("담당 에이전트가 따로 실행한 심층 조사 결과입니다.", "The result of an in-depth investigation the assigned agent ran separately.");
          openDetailDrawer(
            t.summary,
            opsTx(`담당 ${hActor(t.agent)} · 갱신 ${t.time}`, `Owner ${window.fdaiV1I18n ? window.fdaiV1I18n.translate(hActor(t.agent)) : hActor(t.agent)}, updated ${t.time}`),
            facts,
            drawerBody,
            {
              itemId: t.id,
              badgeText: t.status,
              badgeTone: t.tone,
              techFacts: techFacts.slice(0, 2),
              footerLinks: footerLinks.slice(0, 3),
            }
          );
        };
        frag.appendChild(
          domEl(
            "tr",
            {
              style: "cursor:pointer",
              attrs: { "data-bg-id": t.id, tabindex: "0", "aria-label": `${t.summary} 상세 보기` },
              on: {
                click: openBgDrawer,
                keydown: (ev) => {
                  if (ev.target instanceof Element && ev.target.closest("button, a, input")) return;
                  if (ev.key === "Enter" || ev.key === " ") {
                    ev.preventDefault();
                    openBgDrawer();
                  }
                },
              },
            },
            domEl(
              "td",
              null,
              domEl(
                "div",
                { className: "toolbar-inline", style: "justify-content:flex-start;gap:6px;flex-wrap:wrap" },
                mkBadge(isInv ? "sre" : "neutral", isInv ? "인벤토리 동기화" : "심층 조사", false),
                domEl("span", { className: "cell-strong", text: t.summary })
              ),
              domEl("div", { className: "ops-muted", text: t.humanSub || "비동기 조회 전용 작업" })
            ),
            domEl("td", { text: hActor(t.agent) }),
            domEl("td", null, mkBadge(t.tone, t.status, true)),
            domEl("td", { text: t.step }),
            domEl(
              "td",
              null,
              domEl(
                "div",
                { className: "toolbar-inline", style: "justify-content:flex-start;gap:10px" },
                domEl("time", {
                  className: "ops-muted",
                  attrs: {
                    "data-fdai-reltime": String(t.rawTime || t.updatedAt || t.time || ""),
                    datetime: String(t.rawTime || t.updatedAt || t.time || ""),
                  },
                  text: opsFormatTime(t.time),
                }),
                domEl("button", {
                  type: "button",
                  className: "cs-btn cs-btn-sm",
                  text: "복사",
                  attrs: { title: "작업 요약 데이터 복사", "aria-label": `${t.id} 요약 데이터 복사`, "data-no-float-open": "true", "data-action-surface": "copy" },
                  on: {
                    click: (ev) => {
                      ev.stopPropagation();
                      opsCopyJson({
                        task_id: t.id,
                        task_source: isInv ? "inventory_progress" : "operator_task",
                        ledger_source: isInv ? "inventory_progress_event" : "operator_background_task_projection",
                        summary: t.summary,
                        agent: t.agent,
                        status: t.status,
                        step: t.step,
                        updated_at: t.rawTime || t.time,
                        ...(isInv ? {
                          attempt_id: t.attemptId || null,
                          record_digest: t.recordDigest || null,
                          payload_summary: t.payloadSummary || null,
                          events: Array.isArray(t.events) ? t.events : [],
                          latest_snapshot: t.latestSnapshot || null,
                          snapshot_match_kind: t.snapshotMatchKind || "none",
                          nearby_inventory_audit: t.nearbyInventoryAudit || null,
                        } : {
                          evidence_refs: Array.isArray(t.evidenceRefs) ? t.evidenceRefs : [],
                        }),
                        linked_audit_seq: t.linkedAuditSeq || null,
                      }, "백그라운드 작업 JSON", ev.currentTarget);
                    },
                  },
                })
              )
            )
          )
        );
      });
      tbody.replaceChildren(frag);
    }
    const bgSearch = document.getElementById("bgSearchInput");
    const bgClear = document.getElementById("bgSearchClear");
    const bgSearchDebounced = opsDebounce(() => {
      renderBgTasks();
      if (typeof window.fdaiOpsUrlSet === "function") {
        window.fdaiOpsUrlSet({ q: bgQuery.trim() || null });
      }
    }, 180);
    bgSearch?.addEventListener("input", () => {
      bgQuery = bgSearch.value || "";
      if (bgClear) bgClear.hidden = !bgQuery;
      bgSearchDebounced();
    });
    bgClear?.addEventListener("click", () => {
      if (bgSearch) bgSearch.value = "";
      bgQuery = "";
      if (bgClear) bgClear.hidden = true;
      renderBgTasks();
    });
    document.querySelectorAll("#bgStatusFilterChips [data-bg-filter]").forEach((btn) => {
      btn.addEventListener("click", () => {
        bgFilter = btn.getAttribute("data-bg-filter") || "all";
        document.querySelectorAll("#bgStatusFilterChips [data-bg-filter]").forEach((b) => {
          const on = b === btn;
          b.classList.toggle("is-active", on);
          b.setAttribute("aria-pressed", String(on));
        });
        renderBgTasks();
      });
    });
    document.getElementById("bgExportJsonlBtn")?.addEventListener("click", (ev) => {
      opsExportJsonl(getFilteredBgTasks(), "fdai-background-tasks.jsonl", ev.currentTarget);
    });
    document.getElementById("bgCreateForm")?.addEventListener("submit", (e) => {
      e.preventDefault();
      const prEl = document.getElementById("bgPromptInput");
      const rsEl = document.getElementById("bgResourceInput");
      const fbEl = document.getElementById("bgFormFeedback");
      const pr = (prEl?.value || "").trim();
      const rs = (rsEl?.value || "").trim();
      if (!pr || !rs) {
        const msg = !pr && !rs
          ? "조사 질의와 대상 리소스를 입력한 뒤 조회 전용 조사 작업을 등록해 주세요."
          : (!pr ? "조사 질의를 입력해 주세요." : "대상 리소스를 입력해 주세요.");
        if (fbEl) {
          fbEl.textContent = msg;
          fbEl.hidden = false;
        }
        (!pr ? prEl : rsEl)?.focus();
        showToast(msg);
        return;
      }
      if (!openChatWithPrompt(`대상 ${rs}: ${pr}. 조회 전용 조사 요청 초안을 검토해 줘. 백그라운드 작업 등록이나 리소스 변경은 하지 마.`)) return;
      opsPushActivity("bg_investigation_draft", `${rs}: ${pr.slice(0, 60)}`);
      if (fbEl) {
        fbEl.textContent = "조사 요청 초안을 채팅에서 검토하세요. 실제 백그라운드 작업 등록·실행은 수행하지 않았습니다.";
        fbEl.hidden = false;
      }
      showToast("조사 요청 초안을 준비했습니다. 작업 큐 등록이나 실제 실행은 수행하지 않았습니다.");
    });
    /* deferred via registerPanelRenderer("background-tasks") (Wave 4 R040) */

    /* ---------------- 15. SCHEDULED-CONTINUATIONS ---------------- */
    const CONTINUATIONS = [];
    let contState = "all";
    function syncContinuationCounts() {
      const total = CONTINUATIONS.length;
      const activeCnt = CONTINUATIONS.filter((c) => c.state === "active").length;
      const expiredCnt = CONTINUATIONS.filter((c) => c.state !== "active").length;
      const labels = {
        all: `전체 (${total})`,
        active: `예약 활성 (${activeCnt})`,
        expired: `만료 회수 (${expiredCnt})`,
      };
      document.querySelectorAll("[data-cont-state]").forEach((btn) => {
        const k = btn.getAttribute("data-cont-state") || "all";
        if (labels[k]) btn.textContent = labels[k];
        const on = k === contState;
        btn.classList.toggle("is-active", on);
        btn.setAttribute("aria-pressed", String(on));
      });
    }
    function renderContinuations() {
      syncContinuationCounts();
      const tbody = document.getElementById("contTableBody");
      if (!tbody) return;
      const rows = CONTINUATIONS.filter((c) => contState === "all" || c.state === contState);
      const sumEl = document.getElementById("contFilterSummary");
      if (sumEl) {
        const stLbl = contState === "all" ? "전체" : (contState === "active" ? "예약 활성" : "만료 회수");
        sumEl.textContent = `표시 ${rows.length} / 전체 ${CONTINUATIONS.length}건 · 상태 필터: ${stLbl} (만료 시 자동 회수)`;
      }
      if (!rows.length) {
        const msg = !CONTINUATIONS.length
          ? "수집된 예약 후속 점검 항목이 없습니다 (0건)."
          : "선택한 상태의 예약 후속 점검 항목이 없습니다.";
        tbody.replaceChildren(
          domEl("tr", null, domEl("td", { attrs: { colspan: "6" }, style: "text-align:center;padding:18px;color:var(--cs-text-soft)", text: msg }))
        );
        return;
      }
      const frag = document.createDocumentFragment();
      rows.forEach((c) => {
        frag.appendChild(
          domEl(
            "tr",
            { attrs: { "data-cont-id": c.id } },
            domEl("td", null, domEl("div", { className: "cell-strong", text: c.humanTask || c.task }), domEl("div", { className: "ops-muted ops-mono", text: c.id })),
            domEl("td", { text: c.scope }),
            domEl("td", null, mkBadge(c.tone, c.label, true)),
            domEl("td", { className: "ops-mono", text: c.exp }),
            domEl("td", { className: "ops-mono", text: c.digest, attrs: { title: c.rawDigest || c.digest } }),
            domEl("td", null, domEl("button", {
              type: "button",
              className: "cs-btn cs-btn-sm",
              attrs: { "data-action-surface": "sidebar" },
              text: "상세",
              on: {
                click: () => {
                  clearDeepLinkNotFound("scheduled-continuations");
                  openDetailDrawer(
                    c.humanTask || c.task,
                    `상태: ${c.label} · 만료 예정: ${c.exp}`,
                    [["관측 범위 · 원점", c.scope], ["예약 상태", c.label], ["만료 예정", c.exp], ["만료 정책", "만료 시각 경과 시 자동 회수"]],
                    "승인된 조치의 효과가 유지되는지 독립 관측으로 재검증하는 예약 후속 점검 앵커입니다.",
                    {
                      itemId: c.id,
                      badgeText: c.label,
                      badgeTone: c.tone,
                      techFacts: [["앵커 ID", c.id], ...(c.taskId ? [["작업 ID", c.taskId]] : [])].slice(0, 2),
                      footerLinks: [{ label: "관련 운영 이력 검색 →", href: buildAuditSearchUrl(c.taskId || c.id) }],
                    }
                  );
                },
              },
            }))
          )
        );
      });
      tbody.replaceChildren(frag);
    }
    let contFilterSeq = 0;
    document.querySelectorAll("[data-cont-state]").forEach((b) => b.addEventListener("click", () => {
      contState = b.getAttribute("data-cont-state") || "all";
      contFilterSeq += 1;
      renderContinuations();
      const sumEl = document.getElementById("contFilterSummary");
      if (sumEl) sumEl.setAttribute("data-filter-seq", String(contFilterSeq));
      const cnt = CONTINUATIONS.filter((c) => contState === "all" || c.state === contState).length;
      showToast(`후속 점검 필터 적용: ${b.textContent || contState} (${cnt}건)`);
    }));
    /* deferred via registerPanelRenderer("scheduled-continuations") (Wave 4 R040) */

    /* ---------------- 16. PROVISION (3 PATHS + 3 EVIDENCE TABS) ---------------- */
    const PROV_PATHS = {
      hub: { title: "Hub 서명 이미지 · 7단계 배포 재생 현황", desc: "hub.msfdai.com 공개키 신뢰 및 다이제스트 고정 이미지로 배포합니다. 실패 시 임의로 소스 빌드로 우회하지 않습니다." },
      source: { title: "로컬 소스 빌드 (--source) · 7단계 배포 현황", desc: "로컬 체크아웃에서 Hub 없이 직접 컨테이너를 빌드합니다. 기본 30일 Trial이며 업스트림 서명 키 선택 시 전체 권한이 활성화됩니다." },
      offline: { title: "서명 오프라인 패키지 · 7단계 배포 현황", desc: "폐쇄망 내부 저장소로 반입한 서명 패키지의 체크섬 검증 후 배포합니다." },
    };
    const PROV_TAB_ROWS = { stages: null, readiness: null, resources: null };
    let provTab = "stages";
    let provStageStep = 0;
    function renderProvisionTab() {
      const el = document.getElementById("provTabBody");
      const statusEl = document.getElementById("provStageStatus");
      if (!el) return;
      const customRows = Array.isArray(PROV_TAB_ROWS[provTab])
        ? PROV_TAB_ROWS[provTab]
        : (null);
      if (Array.isArray(customRows)) {
        if (!customRows.length) {
          el.replaceChildren(mkEmptyBox("수집된 배포 근거 없음 (미측정)", "PostgreSQL에서 해당 배포 근거 항목이 아직 수집되지 않았습니다."));
        } else {
          const frag = document.createDocumentFragment();
          if (provTab === "stages" && customRows.length > 0) {
            const doneCnt = customRows.filter((r) => r.tone === "live").length;
            const pct = Math.round((doneCnt / customRows.length) * 100);
            frag.appendChild(
              domEl(
                "div",
                { className: "ops-prov-progress" },
                domEl(
                  "div",
                  { className: "ops-prov-progress-head" },
                  domEl("span", { text: `배포 파이프라인 진행률 (${doneCnt} / ${customRows.length}단계 확인)` }),
                  domEl("strong", { className: "ops-mono", text: `${pct}%` })
                ),
                domEl("div", { className: "ops-meter-track" }, domEl("div", { className: "ops-meter-fill", style: `width:${pct}%` }))
              )
            );
          }
          customRows.forEach((r, idx) => {
            const rowId = r.id || `${provTab}-${idx + 1}`;
            if (r.detail) {
              const st = safeTone(r.tone || "neutral");
              const sym = st === "live" ? "✓" : st === "sre" ? "●" : st === "sec" ? "×" : "○";
              const copyEl = domEl(
                "div",
                { className: "ops-prov-stage-copy" },
                domEl("strong", { text: `${sym} ${r.label}` }),
                domEl("span", { text: r.detail })
              );
              frag.appendChild(
                domEl(
                  "div",
                  {
                    className: "ops-prov-stage-row",
                    attrs: {
                      role: "button",
                      tabindex: "0",
                      "data-prov-row-id": rowId,
                      "data-ut-title": r.label,
                      "data-ut-val": `${sym} ${r.badge || "대기"}`,
                      "data-ut-meta": r.detail,
                      "data-ut-tone": st,
                    },
                    on: {
                      click: () => {
                        provStageStep = idx;
                        clearDeepLinkNotFound("provision");
                        reflectSelectedItemUrl(rowId);
                        renderProvisionTab();
                      },
                      keydown: (e) => {
                        if (e.key === "Enter" || e.key === " ") {
                          e.preventDefault();
                          e.currentTarget.click();
                        }
                      },
                    },
                  },
                  copyEl,
                  mkStatusInline(st, r.badge || "-", true)
                )
              );
              return;
            }
            const left = r.icon
              ? domEl("span", { className: "ops-inline-flex" }, mkIcon(r.icon, "ops-ico-sm"), domEl("span", { className: r.mono ? "ops-mono" : "", text: r.label }))
              : domEl("span", { className: r.mono ? "ops-mono" : "", text: r.label });
            frag.appendChild(domEl("div", {
              className: "insp-kv",
              style: "cursor:pointer",
              attrs: { "data-prov-row-id": rowId },
              on: {
                click: () => {
                  clearDeepLinkNotFound("provision");
                  reflectSelectedItemUrl(rowId);
                },
              },
            }, left, mkStatusInline(r.tone || "neutral", r.badge || "-", true)));
          });
          el.replaceChildren(frag);
        }
      } else {
        el.replaceChildren(mkEmptyBox("수집된 배포 근거 없음 (미측정)", "해당 배포 근거 탭에 기록된 항목이 없습니다."));
      }
      const rows = Array.from(el.querySelectorAll(".ops-prov-stage-row, .insp-kv"));
      const total = rows.length;
      if (provTab === "stages" && total > 0) {
        const idx = provStageStep % total;
        rows.forEach((row, i) => {
          row.style.background = i === idx ? "var(--cs-bg)" : "";
          row.style.borderRadius = i === idx ? "var(--cs-radius-sm)" : "";
          row.setAttribute("data-stage-focused", String(i === idx));
        });
        el.setAttribute("data-active-step", String(idx + 1));
        if (statusEl) {
          statusEl.className = "cs-badge tone-live";
          statusEl.replaceChildren(domEl("span", { className: "cs-dot" }), document.createTextNode(`단계 ${idx + 1} / ${total}`));
        }
      } else if (statusEl) {
        const tabName = provTab === "stages"
          ? "단계 근거 미측정"
          : provTab === "readiness"
            ? (total > 0 ? `준비 프로브 ${total}건` : "준비 프로브 미측정")
            : (total > 0 ? `스냅샷/리소스 ${total}건` : "생성 리소스 미측정");
        statusEl.className = `cs-badge tone-${total > 0 ? "live" : "neutral"}`;
        statusEl.replaceChildren(domEl("span", { className: "cs-dot" }), document.createTextNode(tabName));
      }
    }
    document.querySelectorAll("[data-prov-path]").forEach((b) => b.addEventListener("click", () => {
      const k = b.getAttribute("data-prov-path") || "hub";
      document.querySelectorAll("[data-prov-path]").forEach((x) => { const on = x === b; x.classList.toggle("is-selected", on); x.setAttribute("aria-checked", String(on)); });
      const meta = PROV_PATHS[k];
      if (meta) {
        const t = document.getElementById("provPathTitle");
        const d = document.getElementById("provPathDesc");
        if (t) t.textContent = meta.title;
        if (d) d.textContent = meta.desc;
      }
      showToast(`배포 경로 선택: ${meta ? meta.title : k}`);
    }));
    document.querySelectorAll("[data-prov-tab]").forEach((b) => b.addEventListener("click", () => {
      const nextTab = b.getAttribute("data-prov-tab") || "stages";
      if (nextTab === "stages" && provTab === "stages") {
        provStageStep += 1;
      } else {
        provTab = nextTab;
        if (nextTab === "stages") provStageStep = 0;
      }
      document.querySelectorAll("[data-prov-tab]").forEach((x) => { const on = x === b; x.classList.toggle("is-active", on); x.setAttribute("aria-selected", String(on)); });
      renderProvisionTab();
      const statusTxt = document.getElementById("provStageStatus")?.textContent || nextTab;
      showToast(`배포 근거 전환: ${statusTxt}`);
    }));
    /* deferred via registerPanelRenderer("provision") (Wave 4 R040) */

    /* ---------------- 17. ONBOARDING INTERACTIVE CHECKLIST ---------------- */
    const ONB_ITEMS = [];
    function renderOnboarding() {
      const box = document.getElementById("onbChecklist");
      if (!box) return;
      const doneCnt = ONB_ITEMS.filter((i) => i.done).length;
      const hasItems = ONB_ITEMS.length > 0;
      const pct = hasItems ? Math.round((doneCnt / ONB_ITEMS.length) * 100) : 0;
      const fill = document.getElementById("onbProgressFill");
      const track = document.getElementById("onbProgressTrack");
      const badge = document.getElementById("onbStatusBadge");
      const pTxt = document.getElementById("onbPercentText");
      if (fill) fill.style.width = `${pct}%`;
      if (track) track.setAttribute("aria-valuenow", String(pct));
      if (pTxt) pTxt.textContent = hasItems ? `${pct}% (${doneCnt} / ${ONB_ITEMS.length})` : "미측정";
      if (badge) {
        const tone = !hasItems ? "neutral" : (doneCnt === ONB_ITEMS.length ? "live" : "sre");
        const txt = !hasItems ? "미측정 · 수집 대기" : `${doneCnt === ONB_ITEMS.length ? "준비 완료" : "보완 필요"} · ${doneCnt} / ${ONB_ITEMS.length} 완료`;
        badge.className = `cs-badge tone-${tone}`;
        badge.replaceChildren(domEl("span", { className: "cs-dot" }), document.createTextNode(txt));
      }
      if (!hasItems) {
        box.replaceChildren(mkEmptyBox("초기 설정 상태 없음 (미측정)", "초기 설정 원장 데이터가 아직 수집되지 않았습니다."));
        return;
      }
      const frag = document.createDocumentFragment();
      ONB_ITEMS.forEach((it) => {
        const cb = domEl("input", {
          type: "checkbox",
          attrs: { "data-onb-id": it.id },
          on: { change: () => { it.done = cb.checked; renderOnboarding(); } },
        });
        cb.checked = Boolean(it.done);
        const actions = [mkStatusInline(it.done ? "live" : "sre", it.done ? "완료" : "보완 필요", true)];
        if (it.link === "iam") {
          actions.push(domEl("a", { className: "cs-btn cs-btn-sm", href: "/settings/iam", text: "IAM 요청 →" }));
        } else if (it.link === "provision") {
          actions.push(domEl("button", {
            type: "button",
            className: "cs-btn cs-btn-sm",
            text: "배포 관리 →",
            on: { click: () => { location.href = "/settings/provision"; } },
          }));
        }
        frag.appendChild(
          domEl(
            "div",
            {
              className: "ops-check-row",
              attrs: { "data-onb-row": it.id },
              on: {
                click: (ev) => {
                  if (ev.target instanceof Element && ev.target.closest("a, button, input")) return;
                  clearDeepLinkNotFound("onboarding");
                  reflectSelectedItemUrl(it.id);
                },
              },
            },
            domEl("label", { className: "ops-check-label" }, cb, domEl("div", null, domEl("strong", { text: it.title }), domEl("div", { className: "ops-muted", text: it.detail }))),
            domEl("div", { className: "toolbar-inline" }, ...actions)
          )
        );
      });
      box.replaceChildren(frag);
    }
    /* deferred via registerPanelRenderer("onboarding") (Wave 4 R040) */

    /* ---------------- 18. PURE-RUST V1 LIVE API, DB HYDRATION & SSE BRIDGE ---------------- */
    const PANEL_API_MAP = {
      live: "/api/v1/operations/live",
      gpu: "/api/v1/operations/gpu",
      incidents: "/api/v1/operations/incidents",
      "code-security": "/api/v1/operations/security",
      "vulnerability-risk": "/api/v1/operations/security",
      "configuration-baselines": "/api/v1/operations/baselines",
      "hil-queue": "/api/v1/operations/hil-queue",
      "alert-quality": "/api/v1/operations/alert-quality",
      "detection-readiness": "/api/v1/operations/detection-readiness",
      "workflow-apps": "/api/v1/operations/workflow-apps",
      processes: "/api/v1/operations/processes",
      "scheduler-runs": "/api/v1/operations/scheduler-runs",
      "background-tasks": "/api/v1/operations/background-tasks",
      "change-requests": "/api/v1/changes/requests",
      "change-calendar": "/api/v1/changes/calendar",
    };

    let liveEventSource = null;
    let livePaused = false;
    let sseErrorCount = 0;

    function syncLiveScopeSelects(effectiveScope) {
      const entries = effectiveScope?.monitoring?.entries;
      const subs = Array.isArray(entries)
        ? entries.map((e) => String(e.subscription || e.address || "").trim()).filter(Boolean)
        : [];
      const uniqueSubs = Array.from(new Set(subs));
      if (uniqueSubs.length) liveKnownSubs = uniqueSubs;
      const effectiveSubs = uniqueSubs.length ? uniqueSubs : liveKnownSubs;
      const fmtSubOpt = (s, withPrefix) => {
        const shortLbl = window.fdaiV1Humanize && typeof window.fdaiV1Humanize.shortSubscription === "function"
          ? window.fdaiV1Humanize.shortSubscription(s)
          : s;
        const label = withPrefix ? (/^구독\b/.test(shortLbl) ? shortLbl : `구독: ${shortLbl}`) : shortLbl;
        return { value: s, label, title: s };
      };
      const incSel = document.getElementById("incNewSub");
      if (incSel) {
        setSelectOptions(
          incSel,
          effectiveSubs.map((s) => fmtSubOpt(s, false)),
          "연결된 구독 없음 (미등록)"
        );
      }
      const opsSel = document.getElementById("opsSubFilter");
      if (opsSel) {
        const prev = opsSel.value || "all";
        const opts = effectiveSubs.length
          ? [{ value: "all", label: `구독: 전체 연결 구독 (${effectiveSubs.length})` }, ...effectiveSubs.map((s) => fmtSubOpt(s, true))]
          : [{ value: "all", label: "구독: 연결된 구독 없음 (미등록)" }];
        setSelectOptions(opsSel, opts);
        if (opts.some((o) => o.value === prev)) opsSel.value = prev;
        else { opsSel.value = "all"; currentSub = "all"; }
      }
    }

    function bindAqPickButtons(container) {
      if (!container) return;
      container.querySelectorAll("[data-aq-pick]").forEach((btn) => {
        btn.addEventListener("click", () => {
          const [rule, axis, val] = (btn.getAttribute("data-aq-pick") || "").split("|");
          const rEl = document.getElementById("aqRuleSelect");
          const aEl = document.getElementById("aqAxisSelect");
          const vEl = document.getElementById("aqValueInput");
          if (rEl && rule) rEl.value = rule;
          if (aEl && axis) aEl.value = axis;
          if (vEl && val) vEl.value = val;
          updateAqPreview();
          showToast(`${hRule(rule)} 항목을 개선 제안 폼에 불러왔습니다.`);
        });
      });
    }

    function bindCsLangButtons() {
      document.querySelectorAll("[data-cs-lang]").forEach((b) => {
        b.setAttribute("data-no-float-open", "1");
        b.addEventListener("click", (ev) => {
          ev.stopPropagation();
          csLang = b.getAttribute("data-cs-lang") || "all";
          csPage = 1;
          document.querySelectorAll("[data-cs-lang]").forEach((x) => x.classList.toggle("is-active", x === b));
          renderCodeSecurity();
        });
      });
    }

    function clearPanelForLive(panelId, reasonMsg) {
      const msg = reasonMsg || "수집된 데이터 없음 (미측정)";
      switch (panelId) {
        case "live": {
          updateGuestLogReview(null, null);
          const lbl = document.getElementById("liveActiveRulesLabel");
          if (lbl) lbl.textContent = "승인 대기";
          const rulesEl = document.getElementById("liveActiveRulesCount");
          if (rulesEl) rulesEl.textContent = "미측정";
          const obsEl = document.getElementById("liveObservedCount");
          if (obsEl) obsEl.textContent = "미측정";
          const dropEl = document.getElementById("liveDroppedFrames");
          if (dropEl) dropEl.textContent = "미측정";
          const unmEl = document.getElementById("liveUnmeasuredNotice");
          if (unmEl) {
            unmEl.className = "cs-badge tone-neutral";
            unmEl.replaceChildren(domEl("span", { className: "cs-dot" }), document.createTextNode(msg));
          }
          const srcList = document.getElementById("liveSourceHealthList");
          if (srcList) srcList.replaceChildren(mkEmptyBox("관측 소스 상태 없음", msg));
          replaceArray(LIVE_TILES, []);
          LIVE_TICKER_ENTRIES.splice(0, LIVE_TICKER_ENTRIES.length);
          lastLiveSseRxAt = 0;
          const freshBadge = document.getElementById("liveTileFreshnessBadge");
          if (freshBadge) {
            freshBadge.className = "cs-badge tone-neutral";
            freshBadge.replaceChildren(domEl("span", { className: "cs-dot" }), document.createTextNode("관측 대기"));
          }
          syncLiveTileFilterLabels();
          renderLiveTiles();
          renderLiveHeatmap([], "-", { dayBuckets: [], anchorAt: "", emptyMessage: msg });
          renderLiveTickerFromItems([], msg);
          break;
        }
        case "gpu": {
          replaceArray(GPU_NODES, []);
          selectedGpuId = "";
          const gpuCovEl = document.getElementById("gpuCoverageItems");
          if (gpuCovEl) {
            gpuCovEl.replaceChildren(
              mkBadge("neutral", "수집 GPU 노드 미측정", true),
              domEl("span", { className: "ops-coverage-item" }, mkIcon("/azure-icons/vm-scale-sets.svg"), "평균 VRAM 점유 ", domEl("strong", { text: "미측정" })),
              domEl("span", { className: "ops-coverage-item" }, "이상 징후 ", domEl("strong", { text: "미측정" }))
            );
          }
          renderGpu();
          break;
        }
        case "incidents": {
          replaceArray(INCIDENTS, []);
          selectedIncId = "";
          renderIncidents();
          break;
        }
        case "hil-queue": {
          hilTotalCountFromDb = null;
          replaceArray(HIL_ITEMS, []);
          selectedHilId = "";
          hilUnreadReason = msg;
          renderHilQueue();
          break;
        }
        case "code-security":
        case "vulnerability-risk": {
          replaceArray(CS_ISSUES, []);
          selectedCsId = "";
          csLang = "all";
          const repoSel = document.getElementById("codeSecRepoSelect");
          if (repoSel) setSelectOptions(repoSel, [], "등록된 저장소 없음 (미수집)");
          const workerBadge = document.getElementById("codeSecWorkerBadge");
          if (workerBadge) {
            workerBadge.className = "cs-badge tone-neutral";
            workerBadge.replaceChildren(domEl("span", { className: "cs-dot" }), document.createTextNode("스캔 이력 미측정"));
          }
          const langGrp = document.getElementById("csLangFacetGroup");
          if (langGrp) {
            langGrp.replaceChildren(
              domEl("button", { type: "button", className: "tree-node-btn is-active", attrs: { "data-cs-lang": "all", "data-no-float-open": "1" } }, domEl("span", { text: "모든 언어·도구" }))
            );
            bindCsLangButtons();
          }
          renderCodeSecurity();
          VR_BACKEND_SUMMARY = null;
          replaceArray(VR_ITEMS, []);
          selectedVrId = "";
          const vrUnEl = document.getElementById("vrUnscannedBox");
          if (vrUnEl) {
            vrUnEl.replaceChildren(
              domEl("strong", { text: "커버리지 경계 (미측정)" }),
              domEl("span", { className: "ops-muted", text: `${msg} (미측정)` })
            );
          }
          renderVulnRisk();
          break;
        }
        case "configuration-baselines": {
          baselineCoverageFromDb = null;
          replaceArray(BASELINES, []);
          selectedBlId = "";
          const heading = document.getElementById("blViewHeading");
          if (heading) heading.textContent = "설정 기준 평가 (실측 조회 중)";
          const kpiChips = document.getElementById("blKpiChips");
          if (kpiChips) kpiChips.replaceChildren();
          const metaCard = document.getElementById("blMetaCard");
          if (metaCard) {
            metaCard.replaceChildren(
              domEl("div", { className: "insp-title", text: "기준선 요약" }),
              mkKv("활성 세대", "조회 중...", { mono: true }),
              mkKv("준수 / 이탈", "조회 중..."),
              mkKv("최근 평가", "조회 중...", { mono: true })
            );
          }
          renderBaselines();
          break;
        }
        case "alert-quality": {
          const aqScopeSel = document.getElementById("aqScopeSelect");
          if (aqScopeSel) setSelectOptions(aqScopeSel, [], "등록된 평가 범위 없음 (미측정)");
          const aqSupBadge = document.getElementById("aqSuppressionBadge");
          if (aqSupBadge) {
            aqSupBadge.className = "cs-badge tone-neutral";
            aqSupBadge.replaceChildren(domEl("span", { className: "cs-dot" }), document.createTextNode(`알림 품질: ${msg}`));
          }
          const aqAckBadge = document.getElementById("aqAckBadge");
          if (aqAckBadge) {
            aqAckBadge.className = "cs-badge tone-neutral";
            aqAckBadge.replaceChildren(domEl("span", { className: "cs-dot" }), document.createTextNode("확인 응답률: 미측정"));
          }
          const titleEl = document.getElementById("aqChartTitle");
          const descEl = document.getElementById("aqChartDesc");
          const hostEl = document.getElementById("aqChartHost");
          if (titleEl) titleEl.textContent = "규칙별 실측 알림 전달 · 에피소드 현황";
          if (descEl) descEl.textContent = "PostgreSQL 알림 품질 평가 리포트 실측 기준입니다. 미수집 일별 시계열은 임의 생성하지 않습니다.";
          if (hostEl) hostEl.replaceChildren(mkEmptyBox("알림 품질 평가 그래프 미측정", msg));
          const tbody = document.getElementById("aqFindingsTableBody");
          if (tbody) {
            tbody.replaceChildren(
              domEl("tr", null, domEl("td", { attrs: { colspan: "5" }, style: "text-align:center;padding:18px;color:var(--cs-text-soft)", text: msg }))
            );
          }
          const rSel = document.getElementById("aqRuleSelect");
          if (rSel) setSelectOptions(rSel, [], "선택 가능한 규칙 없음");
          const vEl = document.getElementById("aqValueInput");
          if (vEl) vEl.value = "";
          updateAqPreview();
          break;
        }
        case "detection-readiness": {
          const sumEl = document.getElementById("detCoverageSummaryItems");
          if (sumEl) {
            sumEl.replaceChildren(
              mkBadge("neutral", `탐지 커버리지: ${msg}`, true),
              domEl("span", { className: "ops-coverage-item" }, "K8s 커서 ", domEl("strong", { text: "미측정" }))
            );
          }
          replaceArray(DET_ROWS, []);
          detSel = { row: 0, col: DET_COLS[0] };
          renderDetectionMatrix();
          break;
        }
        case "conversation-delivery": {
          replaceArray(DELIV_ROWS, []);
          const ratioEl = document.getElementById("delivRatioBars");
          if (ratioEl) ratioEl.replaceChildren(mkEmptyBox("채널별 전송 비율 미측정", msg));
          const brkEl = document.getElementById("delivBreakersBody");
          if (brkEl) brkEl.replaceChildren(mkEmptyBox("서킷 브레이커 상태 미측정", msg));
          renderDelivery();
          break;
        }
        case "workflow-apps": {
          replaceArray(WF_CARDS, []);
          renderWfKanban();
          break;
        }
        case "automation-blueprints": {
          replaceArray(BLUEPRINTS, []);
          const sel = document.getElementById("bpStateFilter");
          if (sel && sel.options.length >= 3) {
            sel.options[0].textContent = "상태: 전체 (0)";
            sel.options[1].textContent = "승격 완료 (0)";
            sel.options[2].textContent = "초안 · 관찰 전용 (0)";
          }
          renderBlueprints();
          break;
        }
        case "processes": {
          replaceObj(PROCESSES, {});
          selectedProcId = "";
          renderProcesses();
          break;
        }
        case "scheduler-runs": {
          replaceArray(SCHED_LANES, []);
          selectedSched = { task: "", slot: null };
          const srcBadge = document.getElementById("schedSourceBadge");
          if (srcBadge) {
            srcBadge.className = "cs-badge tone-neutral";
            srcBadge.replaceChildren(domEl("span", { className: "cs-dot" }), document.createTextNode("영구 스케줄러 원장 · 상태 확인 중"));
          }
          const metEl = document.getElementById("schedMetricsSummary");
          if (metEl) metEl.textContent = "실행 통계: 미측정";
          const sel = document.getElementById("schedTaskFilter");
          if (sel) setSelectOptions(sel, [{ value: "all", label: "작업: 전체 정기 작업 (0)" }]);
          renderScheduler();
          break;
        }
        case "background-tasks": {
          const desc = document.getElementById("bgWorkerSummary");
          if (desc) desc.textContent = "비동기 작업 원장 기준 (워커 수 미측정 · 조회 전용).";
          replaceArray(BG_TASKS, []);
          renderBgTasks();
          break;
        }
        case "scheduled-continuations": {
          replaceArray(CONTINUATIONS, []);
          renderContinuations();
          break;
        }
        case "provision": {
          provStageStep = 0;
          PROV_TAB_ROWS.stages = [];
          PROV_TAB_ROWS.readiness = [];
          PROV_TAB_ROWS.resources = [];
          const covEl = document.getElementById("provCoverageItems");
          if (covEl) {
            covEl.replaceChildren(
              mkBadge("neutral", `배포 상태: ${msg}`, true),
              domEl("span", { className: "ops-coverage-item" }, "최근 실행 ", domEl("strong", { className: "ops-mono", text: "-" })),
              domEl("span", { className: "ops-coverage-item" }, "준비 프로브 ", domEl("strong", { text: "미측정" }))
            );
          }
          const hubBadge = document.getElementById("provHubCardBadge");
          if (hubBadge) {
            hubBadge.className = "cs-badge tone-neutral";
            hubBadge.replaceChildren(domEl("span", { className: "cs-dot" }), document.createTextNode("기본 배포 경로 · 실측 참조"));
          }
          const pTrack = document.getElementById("provProgressTrack");
          const pFill = document.getElementById("provProgressFill");
          if (pTrack) pTrack.setAttribute("aria-valuenow", "0");
          if (pFill) pFill.style.width = "0%";
          const sumEl = document.getElementById("provSummaryPane");
          if (sumEl) {
            sumEl.replaceChildren(
              domEl("div", { className: "card-head" }, domEl("h3", { className: "card-title", text: "배포 요약 · 준비 상태" })),
              mkEmptyBox("배포 근거 미측정", msg)
            );
          }
          renderProvisionTab();
          break;
        }
        case "onboarding": {
          replaceArray(ONB_ITEMS, []);
          const presEl = document.getElementById("onbPresentRes");
          if (presEl) presEl.textContent = "미측정";
          const missResEl = document.getElementById("onbMissingRes");
          if (missResEl) missResEl.textContent = "미측정";
          const missRoleEl = document.getElementById("onbMissingRole");
          if (missRoleEl) missRoleEl.textContent = "미측정";
          const probeDesc = document.getElementById("onbProbeModeDesc");
          if (probeDesc) probeDesc.textContent = "프로브 모드: 미측정";
          const tupleCard = document.getElementById("onbMissingTupleCard");
          if (tupleCard) tupleCard.replaceChildren(mkEmptyBox("RBAC · 유효 범위 미측정", msg));
          renderOnboarding();
          break;
        }
        default:
          break;
      }
    }

    function resetInteractiveModeState() {
      Object.keys(hilDecisions).forEach((k) => delete hilDecisions[k]);
      currentSub = "all";
      liveFilter = "all";
      incFilter = "all";
      incQuery = "";
      window._opsIncInterveneOpen = false;
      if (incCreateModal) incCreateModal.hidden = true;
      if (incCreateOfflineNotice) incCreateOfflineNotice.hidden = true;
      hilFilter = "all";
      hilQuery = "";
      window._opsHilExpanded = false;
      window._opsLiveTilesExpanded = false;
      csSev = "all";
      csLang = "all";
      csQuery = "";
      csPage = 1;
      vrTier = "all";
      vrExp = "all";
      vrConf = "all";
      vrQuery = "";
      vrPage = 1;
      blFilter = "all";
      blPage = 1;
      aqViewMode = "core";
      syncAqViewChips();
      delivCh = "all";
      wfMode = "all";
      contState = "all";
      ["incSearchInput", "hilSearchInput", "csSearchInput", "vrSearchInput", "wfSearchInput", "bpSearchInput"].forEach((id) => {
        const inp = document.getElementById(id);
        if (inp) inp.value = "";
      });
      ["incSearchClear", "hilSearchClear", "csSearchClear", "vrSearchClear"].forEach((id) => {
        const clr = document.getElementById(id);
        if (clr) clr.hidden = true;
      });
    }

    function clearAllPanelsForLive(reasonMsg) {
      hydratedPanels.clear();
      resetInteractiveModeState();
      setHubBadge("hubBadgeIncidents", "-", "장애 대응 실측 조회 중");
      setHubBadge("hubBadgeSecurity", "-", "취약점 · 노출 위험 실측 조회 중");
      setHubBadge("hubBadgeHilQueue", "-", "승인 요청 실측 조회 중");
      const fmtSubShort = (s, withPrefix) => {
        const shortLbl = window.fdaiV1Humanize && typeof window.fdaiV1Humanize.shortSubscription === "function"
          ? window.fdaiV1Humanize.shortSubscription(s)
          : s;
        const label = withPrefix ? (/^구독\b/.test(shortLbl) ? shortLbl : `구독: ${shortLbl}`) : shortLbl;
        return { value: s, label, title: s };
      };
      const opsSel = document.getElementById("opsSubFilter");
      if (opsSel) {
        const opts = liveKnownSubs.length
          ? [{ value: "all", label: `구독: 전체 연결 구독 (${liveKnownSubs.length})` }, ...liveKnownSubs.map((s) => fmtSubShort(s, true))]
          : [{ value: "all", label: "구독: 연결 구독 확인 중" }];
        setSelectOptions(opsSel, opts);
        opsSel.value = "all";
      }
      const incSel = document.getElementById("incNewSub");
      if (incSel) {
        setSelectOptions(
          incSel,
          liveKnownSubs.map((s) => fmtSubShort(s, false)),
          "연결된 구독 없음 (미등록)"
        );
      }
      updateLiveStreamBadge("not-measured", "실시간 연결 준비 중", "neutral");
      [
        "live", "gpu", "incidents", "hil-queue", "code-security",
        "vulnerability-risk", "configuration-baselines", "alert-quality",
        "detection-readiness", "conversation-delivery", "workflow-apps",
        "automation-blueprints", "processes", "scheduler-runs", "background-tasks",
        "scheduled-continuations", "provision", "onboarding",
      ].forEach((pid) => clearPanelForLive(pid, reasonMsg || "수집된 데이터 없음 (미측정)"));
    }

