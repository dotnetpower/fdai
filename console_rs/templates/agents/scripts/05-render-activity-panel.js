    function formatHumanActivityTarget(raw) {
      const s = String(raw || "").trim();
      if (!s) return "";
      const uuidTail = s.match(/^([a-z0-9._-]+?)[-_][0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i);
      if (uuidTail) {
        const prefix = uuidTail[1];
        return prefix.length > 14 && !prefix.includes("-") ? `${prefix.slice(0, 8)}…` : prefix;
      }
      if (/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(s)) {
        return `${s.slice(0, 8)}…`;
      }
      if (/^[a-z0-9]{18,}$/i.test(s)) {
        return `${s.slice(0, 8)}…`;
      }
      return s;
    }

    function cleanTrajectoryTitle(tr) {
      const raw = String((tr && (tr.baseTitle || tr.title)) || "").replace(/\s*\(\d+단계\)\s*$/, "").trim();
      if (!raw) return "운영 활동";
      const m = raw.match(/^([^:\s]+):\s+(.+)$/);
      if (m) {
        const rawTarget = m[1];
        const actionPart = m[2].trim();
        const isMachineTarget = /[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/i.test(rawTarget)
          || /^[a-z0-9]{18,}$/i.test(rawTarget);
        if (isMachineTarget) {
          return `${actionPart} · ${formatHumanActivityTarget(rawTarget)}`;
        }
      }
      return raw;
    }

    function classifyTrajectoryKind(tr) {
      const idLow = String((tr && tr.id) || "").toLowerCase();
      const topics = (tr && Array.isArray(tr.steps) ? tr.steps : []).map((s) => String(s.topic || "").toLowerCase());
      if (idLow.startsWith("observation-campaign:")) {
        return { key: "inventory", label: "정기 점검" };
      }
      if (
        idLow.startsWith("analyzer-t0:")
        || idLow.startsWith("ontology-findings:")
        || topics.some((t) => t.includes("rule") || t.includes("t0_") || t.includes("t1_") || t.includes("finding") || t.includes("verdict"))
      ) {
        return { key: "rules", label: "규칙 평가" };
      }
      if (idLow.startsWith("ontology-sync:") || topics.some((t) => t.includes("ontology.resource") || t.includes("context.indexed"))) {
        return { key: "inventory", label: "자산 동기화" };
      }
      if (
        idLow === "live"
        || idLow.startsWith("azure-arg-")
        || idLow.startsWith("azure-arm-")
        || idLow.startsWith("inventory-observer:")
        || topics.some((t) => t.includes("inventory") || t.includes("resource_graph") || t.includes("observation_campaign") || t.includes("metrics") || t.includes("log_analytics"))
      ) {
        return { key: "inventory", label: "자산 수집" };
      }
      if (idLow.startsWith("console-settings:") || topics.some((t) => t.startsWith("settings."))) {
        return { key: "other", label: "설정 감사" };
      }
      if (topics.some((t) => t.includes("hil") || t.includes("approval") || t.includes("remediat"))) {
        return { key: "rules", label: "승인·조치" };
      }
      return { key: "other", label: "운영 활동" };
    }

    function isHighRiskTrajectory(tr) {
      if (!tr) return false;
      if (tr.tone === "human") return true;
      const st = String(tr.status || "");
      if (st.includes("높음") || st.includes("긴급") || st.includes("승인 대기")) return true;
      return Array.isArray(tr.steps) && tr.steps.some((s) => {
        const sev = String(s.severityLabel || "").toLowerCase();
        return sev === "긴급" || sev === "높음" || sev === "critical" || sev === "high" || s.tone === "human";
      });
    }

    function compactTrajectoryStatus(tr) {
      const raw = String((tr && tr.status) || "관찰 전용").trim();
      const hiMatch = raw.match(/^(높음\s+\d+건|긴급\s+\d+건|승인 대기|실행 검증)/);
      if (hiMatch) return hiMatch[1];
      if (raw === "관찰 전용 기록") return "관찰 전용";
      return raw.replace(/\s*·\s*관찰 전용 기록$/, "").trim() || "관찰 전용";
    }

    function formatTierPlain(tiers) {
      if (!Array.isArray(tiers) || tiers.length === 0) return "자동 규칙 (T0 · AI 미사용)";
      return tiers.map((t) => {
        const u = String(t || "").toUpperCase();
        if (u === "T0") return "자동 규칙 (T0 · AI 미사용)";
        if (u === "T1") return "유사도 규칙 (T1)";
        if (u === "T2") return "검증 추론 (T2)";
        return u;
      }).join(" / ");
    }

    function syncActQuickChips() {
      document.querySelectorAll("[data-act-quick]").forEach((b) => {
        const on = (b.getAttribute("data-act-quick") || "all") === (actState.quickFilter || "all");
        b.classList.toggle("is-active", on);
        b.setAttribute("aria-pressed", String(on));
      });
    }

    function renderActivityPanel() {
      const liveMode = isLiveModeNow();
      const measured = !liveMode || actState.activityMeasured;

      // Populate selects safely via DOM API
      const agSel = document.getElementById("actAgentSelect");
      const curLang = (window.fdaiV1I18n && typeof window.fdaiV1I18n.getLang === "function")
        ? window.fdaiV1I18n.getLang()
        : (document.documentElement.lang || "ko");
      if (agSel && (agSel.options.length === 0 || agSel.dataset.i18nLang !== curLang)) {
        const frag = document.createDocumentFragment();
        const allOpt = document.createElement("option");
        allOpt.value = "all";
        allOpt.textContent = "에이전트: 전체 (15명)";
        frag.appendChild(allOpt);
        AGENTS.forEach((a) => {
          const opt = document.createElement("option");
          opt.value = a.name;
          opt.textContent = `${a.name} · ${a.shortRole}`;
          frag.appendChild(opt);
        });
        agSel.replaceChildren(frag);
        agSel.dataset.i18nLang = curLang;
        agSel.value = actState.agent;
      }

      const corrSel = document.getElementById("actCorrSelect");
      if (corrSel) {
        const frag = document.createDocumentFragment();
        const allOpt = document.createElement("option");
        allOpt.value = "all";
        allOpt.textContent = measured ? `작업 묶음: 전체 (${TRAJECTORIES.length})` : "작업 묶음: 미측정";
        frag.appendChild(allOpt);
        TRAJECTORIES.forEach((tr) => {
          const opt = document.createElement("option");
          opt.value = tr.id;
          opt.textContent = cleanParens(tr.displayLabel ? `${tr.title} · ${tr.displayLabel}` : `${tr.title} · ${shortRefId(tr.id)}`);
          frag.appendChild(opt);
        });
        corrSel.replaceChildren(frag);
        if (actState.corrFilter !== "all" && !TRAJECTORIES.some((tr) => tr.id === actState.corrFilter)) {
          actState.corrFilter = "all";
        }
        corrSel.value = actState.corrFilter;
      }

      // View pane visibility
      const paneSwim = document.getElementById("actPaneSwimlane");
      const paneLog = document.getElementById("actPaneLiveLog");
      const paneHm = document.getElementById("actPaneHeatmap");
      const paneDelib = document.getElementById("actPaneDeliberations");
      const phaseBarWrap = document.getElementById("actPhaseBar");
      const sourceBarEl = document.getElementById("actSourceBar");
      const guideStripEl = document.getElementById("actGuideStrip");
      if (paneSwim) {
        const show = actState.view === "swimlane";
        paneSwim.hidden = !show;
        paneSwim.setAttribute("aria-hidden", String(!show));
      }
      if (paneLog) {
        const show = actState.view === "livelog";
        paneLog.hidden = !show;
        paneLog.setAttribute("aria-hidden", String(!show));
      }
      if (paneHm) {
        const show = actState.view === "heatmap";
        paneHm.hidden = !show;
        paneHm.setAttribute("aria-hidden", String(!show));
      }
      if (paneDelib) {
        const show = actState.view === "deliberations";
        paneDelib.hidden = !show;
        paneDelib.setAttribute("aria-hidden", String(!show));
        const topControls = document.getElementById("delibTopControls");
        if (topControls) topControls.hidden = !show;
        document.querySelectorAll('[data-panel-id="agent-activity"] [data-act-non-delib]').forEach((el) => {
          if (el.id === "actCorrSelect") {
            if (show) el.hidden = true;
          } else {
            el.hidden = show;
          }
        });
        const obsDet = document.getElementById("actObserverDetails");
        if (obsDet) {
          if (show) obsDet.hidden = true;
          else if (typeof renderObserverTelemetryStrip === "function") renderObserverTelemetryStrip(false);
        }
        if (show && typeof renderDeliberationsPane === "function") {
          renderDeliberationsPane();
          if (typeof fetchDeliberationsOverview === "function" && !delibState.loaded && !delibState.loading) {
            fetchDeliberationsOverview(false);
          }
        } else if (!show) {
          const dwb = document.getElementById("delibWorkbench");
          if (dwb) dwb.removeAttribute("aria-busy");
        }
      }
      if (phaseBarWrap) {
        // Keep compact bar hidden since full 6-phase circular stepper renders inside the narrative card
        phaseBarWrap.hidden = true;
        phaseBarWrap.setAttribute("aria-hidden", "true");
      }
      if (sourceBarEl) {
        sourceBarEl.hidden = actState.view !== "swimlane";
      }
      if (guideStripEl) {
        guideStripEl.hidden = actState.view === "deliberations";
      }
      document.querySelectorAll("[data-act-view]").forEach((b) => {
        const on = b.getAttribute("data-act-view") === actState.view;
        b.classList.toggle("is-active", on);
        b.setAttribute("aria-selected", String(on));
      });
      if (actState.view === "deliberations") return;

      const hmChip = document.getElementById("actHeatmapFilterChip");
      if (hmChip) {
        if (actState.hmSlotFilter) {
          hmChip.hidden = false;
          hmChip.textContent = `${actState.hmSlotFilter.label} 필터 해제 ×`;
        } else {
          hmChip.hidden = true;
        }
      }

      const matchesHmSlot = (step) => {
        if (!actState.hmSlotFilter) return true;
        const ms = parseEventEpochMs(step && step.payload ? step.payload : step);
        if (ms == null) return true;
        if (liveMode && actState.hmSlotFilter.fromMs) {
          return ms >= actState.hmSlotFilter.fromMs && ms < actState.hmSlotFilter.toMs;
        }
        const d = new Date(ms);
        const di = (d.getDay() + 6) % 7;
        const si = Math.floor(d.getHours() / 2);
        return di === actState.hmSlotFilter.di && si === actState.hmSlotFilter.si;
      };

      const q = actState.q.trim().toLowerCase();
      // Keep all measured trajectories visible (sorted newest-first) so recent single events are never hidden
      const basePool = TRAJECTORIES;

      const filteredTrajs = basePool.filter((tr) => {
        if (!matchesActivityFilters(tr)) return false;
        if (actState.quickFilter === "high" && !isHighRiskTrajectory(tr)) return false;
        if (actState.quickFilter === "rules" && classifyTrajectoryKind(tr).key !== "rules") return false;
        if (actState.quickFilter === "inventory" && classifyTrajectoryKind(tr).key !== "inventory") return false;
        if (actState.stepMode === "multi" && (!tr.steps || tr.steps.length < 2)) return false;
        if (actState.corrFilter !== "all" && tr.id !== actState.corrFilter) return false;
        if (actState.agent !== "all" && !tr.steps.some((s) => s.agent === actState.agent)) return false;
        if (actState.hmSlotFilter && !tr.steps.some(matchesHmSlot)) return false;
        if (!q) return true;
        return `${tr.id} ${tr.title} ${tr.subtitle || ""} ${tr.steps.map((s) => `${s.agent} ${s.topic} ${s.actionLabel || ""} ${s.target} ${s.targetLabel || ""} ${s.reason || ""} ${s.ruleLabel || ""} ${s.summary}`).join(" ")}`.toLowerCase().includes(q);
      });

      syncActQuickChips();
      const guideDescEl = document.getElementById("actGuideDesc");
      if (guideDescEl) {
        if (!measured) {
          guideDescEl.textContent = "실측 운영 이력 연결을 확인하는 중입니다. 수집 전에는 예시 값이나 0으로 대체하지 않습니다.";
        } else if (!liveMode) {
          guideDescEl.textContent = `현재 Sample 표본 시나리오 ${basePool.length}건을 표시 중입니다. 상단 칩으로 확인이 필요한 작업만 빠르게 추려 볼 수 있습니다.`;
        } else {
          const highCount = basePool.filter(isHighRiskTrajectory).length;
          const hasEnforce = basePool.some((tr) => Array.isArray(tr.steps) && tr.steps.some((s) => s.dur === "enforce"));
          if (highCount > 0) {
            guideDescEl.textContent = hasEnforce
              ? `현재 확인이 필요한 항목이 포함된 작업 ${highCount}건이 있습니다. 우측에서 단계별 근거를 확인하세요.`
              : `현재 확인이 필요한 항목이 포함된 작업 ${highCount}건이 있으며, 관찰 전용 모드라 실제 리소스는 자동 변경되지 않습니다.`;
          } else {
            guideDescEl.textContent = `현재 고위험 항목 없이 안정적으로 ${basePool.length}건의 작업이 기록되었으며, 관찰 전용 모드라 실제 리소스는 자동 변경되지 않습니다.`;
          }
        }
      }

      const groupedTrajs = groupTrajectoriesForDisplay(filteredTrajs);
      actState.lastRenderedTrajs = filteredTrajs;
      let activeGroup = groupedTrajs.find((g) => g.members.some((m) => m.id === actState.selectedCorr)) || groupedTrajs[0] || null;
      const activeTraj = activeGroup
        ? (activeGroup.members.find((m) => m.id === actState.selectedCorr) || activeGroup.primary)
        : null;
      if (activeTraj) actState.selectedCorr = activeTraj.id;
      const isActPanelVisible = activePanelId() === "agent-activity";
      ["actOpenStepDetailBtn", "actStepsExpandAllBtn", "actStepsCollapseAllBtn"].forEach((id) => {
        const allow = !isActPanelVisible || !measured || Boolean(activeTraj && activeTraj.steps.length);
        setAgentButtonAvailable(id, allow, "현재 필터에 해당하는 작업 단계가 없어 상세 정보를 열 수 없습니다.");
      });

      // Update Source / Provenance Summary Bar
      const srcTextEl = document.getElementById("actSourceText");
      const srcHintEl = document.getElementById("actSourceHint");
      if (srcTextEl) {
        if (!measured) {
          srcTextEl.textContent = "실측 운영 이력 연결을 확인하는 중입니다 (예제 데이터 미표시).";
        } else {
          const totalRecs = actState.returnedRecordCount || TRAJECTORIES.reduce((acc, t) => acc + (t.steps ? t.steps.length : 0), 0);
          const uncorr = actState.uncorrelatedCount || TRAJECTORIES.filter((t) => String(t.id || "").startsWith("audit-seq-")).length;
          const srcNodes = [
            document.createTextNode("보존된 운영 이력 "),
            createEl("strong", { text: liveMode ? actCoverageText(actCurrentCoverage()) : `${totalRecs.toLocaleString()}건` }),
            document.createTextNode("에서 구성한 작업 흐름 "),
            createEl("strong", { text: `${filteredTrajs.length}건` }),
            document.createTextNode(` (유형별 ${groupedTrajs.length}개 묶음)`)
          ];
          if (uncorr > 0) {
            srcNodes.push(document.createTextNode(` · 단독 관측 ${uncorr}건 포함`));
          }
          srcTextEl.replaceChildren(...srcNodes);
        }
      }
      if (srcHintEl) {
        srcHintEl.textContent = liveMode
          ? "시간순 실행 기록 · 내부 추론 원문은 저장하지 않습니다."
          : "Sample 표본 시나리오 4건 표시 중";
      }

      const cntEl = document.getElementById("actTrajCount");
      if (cntEl) cntEl.textContent = measured ? `${groupedTrajs.length}개 묶음 · ${filteredTrajs.length}건` : "미측정";

      // Left Grouped Trajectory List (Existing Console Style: Agent Avatars + Group Count + Tier)
      const trajListEl = document.getElementById("actTrajList");
      const titleEl = document.getElementById("actSwimTitle");
      const subEl = document.getElementById("actSwimSub");
      const corrCodeEl = document.getElementById("actTjCorrCode");
      const badgeEl = document.getElementById("actSwimBadge");
      const occEl = document.getElementById("actTjOccurrences");
      const routeEl = document.getElementById("actTjRoute");
      const metricsEl = document.getElementById("actTjMetrics");
      const factsEl = document.getElementById("actTjFacts");
      const phasesEl = document.getElementById("actTjPhases");
      const mapBoxEl = document.getElementById("actTjMapBox");
      const axisEl = document.getElementById("actSwimAxis");
      const lanesEl = document.getElementById("actSwimLanes");
      const stepsEl = document.getElementById("actTjSteps");
      const footerEl = document.getElementById("actTjFooter");

      if (actState.view === "swimlane") {
        const selGrpIdx = activeGroup ? groupedTrajs.indexOf(activeGroup) : -1;
        if (selGrpIdx >= actState.visibleLimit) {
          actState.visibleLimit = Math.ceil((selGrpIdx + 1) / 12) * 12;
        }
        const visibleGroups = groupedTrajs.slice(0, actState.visibleLimit);
        if (trajListEl) {
          const frag = document.createDocumentFragment();
          if (groupedTrajs.length === 0) {
            frag.appendChild(createEmptyStateEl({
              title: !measured ? "운영 이력 미측정" : "일치하는 작업 흐름 없음",
              desc: !measured ? humanizeErrorReason(panelLastError["agent-activity"]) : "필터를 변경하거나 초기화해 보세요.",
              actionLabel: measured ? "필터 초기화" : "",
              onAction: measured ? () => document.getElementById("actFilterResetBtn")?.click() : null,
              retryPanelId: !measured ? "agent-activity" : ""
            }));
          } else {
            visibleGroups.forEach((grp) => {
              const tr = grp.primary;
              const isSelectedGrp = Boolean(activeGroup && grp.key === activeGroup.key);
              const meta = computeTrajectoryMetrics(tr);
              const durText = typeof tr.totalMs === "number" ? fmtAgentsDurMs(tr.totalMs) : (tr.durationLabel || "-");
              const avatarStack = createEl("span", { className: "ag-tj-avatar-stack", attrs: { "aria-label": meta.agents.join(", ") } });
              meta.agents.slice(0, 4).forEach((agName) => {
                avatarStack.appendChild(createEl("span", {
                  className: "ag-tj-avatar-mini",
                  attrs: { title: `${agName} (${(AGENT_MAP[agName] && AGENT_MAP[agName].shortRole) || "에이전트"})` }
                }, createIconEl(agName, "ag-icon")));
              });
              const cleanTitle = cleanTrajectoryTitle(tr);
              const kindInfo = classifyTrajectoryKind(tr);
              const compactStatus = compactTrajectoryStatus(tr);
              const startedClock = meta.started ? String(meta.started).split(" ").pop() : "";
              const latestTs = (tr.steps && tr.steps[0] && (tr.steps[0].timestamp || tr.steps[0].ts || tr.steps[0].timeIso)) || tr.updatedAt || tr.createdAt || "";
              const timeAttrs = latestTs
                ? { "data-live-reltime": String(latestTs), "data-fdai-reltime": String(latestTs), datetime: String(latestTs), title: String(latestTs) }
                : {};
              const btn = createEl("button", {
                type: "button",
                className: `wb-item ag-tj-item${isSelectedGrp ? " is-active" : ""}`,
                attrs: {
                  "data-pick-traj": tr.id,
                  "data-item-id": tr.id,
                  "data-no-float-open": "true",
                  "aria-pressed": String(isSelectedGrp),
                  title: `${cleanTitle} (${tr.id})`
                },
                onClick: () => {
                  actState.selectedLogRow = null;
                  actState.selectedCorr = tr.id;
                  if (tr.steps && tr.steps[0]) actState.selectedStepId = tr.steps[0].id;
                  actState.openSteps = null;
                  actState.batchRuleFilter = null;
                  Sel.syncIfActive("agent-activity", tr.id);
                  renderActivityPanel();
                  Shimmer.border(document.getElementById("actTjDetail"), 750);
                }
              },
                createEl("div", { className: "ag-tj-item-head" },
                  createEl("strong", null, renderHighlightedNode(cleanTitle, actState.q))
                ),
                createEl("div", { className: "ag-tj-item-status-row" },
                  createStatusInlineEl(tr.tone, compactStatus),
                  createEl("span", { text: `${fmtAgentsNum(tr.steps.length)}단계 · ${durText}` }),
                  grp.members.length > 1 ? createEl("span", { className: "ag-tj-group-chip", text: `${fmtAgentsNum(grp.members.length)}건 통합` }) : null
                ),
                createEl("div", { className: "ag-tj-item-foot" },
                  createEl("span", { style: "display:inline-flex;align-items:center;gap:6px;min-width:0" },
                    avatarStack,
                    createEl("span", { className: "ag-tj-kind-tag", text: kindInfo.label })
                  ),
                  createEl("time", { attrs: timeAttrs, text: startedClock || "-" })
                )
              );
              frag.appendChild(btn);
            });
            if (groupedTrajs.length > visibleGroups.length) {
              const rem = groupedTrajs.length - visibleGroups.length;
              const step = Math.min(12, rem);
              frag.appendChild(createEl("button", {
                type: "button",
                className: "cs-btn cs-btn-sm",
                id: "actTrajLoadMoreBtn",
                style: "width:calc(100% - 8px);margin:4px;justify-content:center",
                attrs: { "data-no-float-open": "true" },
                text: `더 보기 (+${step}개 묶음 · 남은 ${rem}개)`,
                onClick: () => {
                  actState.visibleLimit += 12;
                  renderActivityPanel();
                }
              }));
            }
          }
          if (liveMode && measured && groupedTrajs.length <= visibleGroups.length) {
            const older = createActLoadMoreEl(actCurrentCoverage());
            if (older) frag.appendChild(older);
          }
          trajListEl.replaceChildren(frag);
        }

        // Right Narrative Trajectory Detail Card
        if (activeTraj) {
          const meta = computeTrajectoryMetrics(activeTraj);
          const selectedStep = activeTraj.steps.find((s) => s.id === actState.selectedStepId) || activeTraj.steps[0];
          if (selectedStep) actState.selectedStepId = selectedStep.id;

          // Default open step in accordion: first attention/flagged step or first step
          if (!(actState.openSteps instanceof Set) || actState.openStepsForCorr !== activeTraj.id) {
            actState.batchRuleFilter = null;
            const firstFlagged = activeTraj.steps.find((s) => {
              const low = `${s.topic || ""} ${s.outcome || ""} ${s.result || ""}`.toLowerCase();
              return s.severityLabel === "긴급" || s.severityLabel === "높음" || s.tone === "human" || low.includes("hil") || low.includes("abstain") || low.includes("deny");
            });
            const defStep = firstFlagged || activeTraj.steps[0];
            actState.openSteps = new Set(defStep ? [defStep.id] : []);
            actState.openStepsForCorr = activeTraj.id;
          }

          // 1) Hero
          const cleanTitle = cleanTrajectoryTitle(activeTraj);
          const copyCorrBtn = document.getElementById("actCopyCorrBtn");
          const traceDirectLink = document.getElementById("actTraceDirectLink");
          if (corrCodeEl) {
            corrCodeEl.textContent = shortRefId(activeTraj.id);
            corrCodeEl.title = activeTraj.id;
          }
          if (copyCorrBtn) {
            copyCorrBtn.hidden = !activeTraj.id;
            copyCorrBtn.dataset.corrId = activeTraj.id || "";
          }
          const traceCorrId = activeTraj.baseCorrelationId || activeTraj.id;
          if (traceDirectLink) {
            traceDirectLink.hidden = !traceCorrId;
            if (traceCorrId) {
              traceDirectLink.href = Sel.buildUrl("trace", traceCorrId);
            }
          }
          if (titleEl) titleEl.textContent = cleanTitle;
          if (subEl) {
            const subParts = [];
            if (activeTraj.subtitle) subParts.push(activeTraj.subtitle);
            else {
              const firstTarget = activeTraj.steps.find((s) => s.targetLabel && s.targetLabel !== "특정 리소스 미지정");
              const firstRule = activeTraj.steps.find((s) => s.ruleLabel);
              const firstReason = activeTraj.steps.find((s) => s.reason);
              if (firstTarget) subParts.push(`대상: ${firstTarget.targetLabel}`);
              if (firstRule) subParts.push(`규칙: ${firstRule.ruleLabel}`);
              if (firstReason) subParts.push(humanizeReason(firstReason.reason));
            }
            subEl.textContent = subParts.length
              ? cleanParens(subParts.join(" · "))
              : `${meta.agents.join(" → ")} 협업 경로 · ${activeTraj.steps.length}단계 감사 기록`;
          }
          if (badgeEl) setBadgeTextSafe(badgeEl, activeTraj.tone, activeTraj.status);

          // 2) Grouped Occurrences Switcher (#1, #2, #3...)
          if (occEl) {
            const members = (activeGroup && activeGroup.members) ? activeGroup.members : [activeTraj];
            if (members.length > 1) {
              occEl.hidden = false;
              const frag = document.createDocumentFragment();
              frag.appendChild(createEl("strong", { text: `동일 유형 실행 이력 (${members.length}건)` }));
              members.slice(0, 8).forEach((m, idx) => {
                const isCur = m.id === activeTraj.id;
                frag.appendChild(createEl("button", {
                  type: "button",
                  className: "ag-tj-occ-btn",
                  attrs: { "aria-pressed": String(isCur), "data-no-float-open": "true", title: m.id },
                  onClick: () => {
                    actState.selectedCorr = m.id;
                    if (m.steps && m.steps[0]) actState.selectedStepId = m.steps[0].id;
                    actState.openSteps = null;
                    Sel.syncIfActive("agent-activity", m.id);
                    renderActivityPanel();
                  }
                },
                  createEl("span", { text: `#${idx + 1}` }),
                  createEl("code", { text: shortRefId(m.id) })
                ));
              });
              if (members.length > 8) {
                frag.appendChild(createEl("span", { text: `외 ${members.length - 8}건` }));
              }
              occEl.replaceChildren(frag);
            } else {
              occEl.hidden = true;
              occEl.replaceChildren();
            }
          }

          // 3) Agent Collaboration Route Chain
          const jumpToStepAccordion = (stepId) => {
            actState.selectedStepId = stepId;
            if (!(actState.openSteps instanceof Set)) actState.openSteps = new Set();
            actState.openSteps.add(stepId);
            const targetIdx = activeTraj.steps.findIndex((st) => st.id === stepId);
            if (targetIdx >= 12) actState.expandAllSteps = true;
            Sel.syncIfActive("agent-activity", `${activeTraj.id}::${stepId}`);
            renderActivityPanel();
            window.requestAnimationFrame(() => {
              const targetCard = document.querySelector(`#actTjSteps [data-step-card="${CSS.escape(stepId)}"]`);
              if (targetCard) {
                targetCard.scrollIntoView({ behavior: prefersReducedMotion() ? "auto" : "smooth", block: "nearest" });
                Shimmer.border(targetCard, 900);
              }
            });
          };

          if (routeEl) {
            const frag = document.createDocumentFragment();
            meta.agents.forEach((agName) => {
              const agSteps = activeTraj.steps.filter((s) => s.agent === agName);
              const agTone = agSteps.some((s) => s.tone === "human")
                ? "human"
                : (agSteps.some((s) => s.tone === "sre") ? "sre" : "live");
              const agInfo = AGENT_MAP[agName];
              frag.appendChild(createEl("li", null,
                createEl("button", {
                  type: "button",
                  className: "ag-tj-route-btn",
                  attrs: {
                    "data-tone": agTone,
                    "data-no-float-open": "true",
                    title: `${agName} (${agInfo ? agInfo.shortRole : "에이전트"}) 단계로 이동`
                  },
                  onClick: () => { if (agSteps[0]) jumpToStepAccordion(agSteps[0].id); }
                },
                  createEl("span", { className: "ag-avatar" }, createIconEl(agName)),
                  createEl("span", { className: "ag-tj-route-copy" },
                    createEl("strong", { text: agName }),
                    createEl("small", { text: `${agInfo ? agInfo.shortRole : "역할"} · ${agSteps.length}단계` })
                  )
                )
              ));
            });
            routeEl.replaceChildren(frag);
          }

          // 4) 4-KPI Metrics Strip + Facts Row
          const isBatchView = Boolean(activeTraj.isBatch) || isBatchTrajectory(activeTraj);
          const batchSummary = isBatchView ? summarizeBatchTrajectory(activeTraj) : null;
          if (metricsEl) {
            const kpis = isBatchView && batchSummary
              ? [
                  ["경과 시간", formatDurationKo(activeTraj.totalMs || 0), "일괄 스캔 소요 시간"],
                  ["탐지 · 기록 건수", `${activeTraj.steps.length}건`, `유형 ${batchSummary.groups.length}종 · 리소스 ${batchSummary.uniqueResourceCount}개`],
                  ["참여 에이전트", `${meta.agents.length}명`, meta.agents.join(", ") || "단일 에이전트 배치"],
                  ["검토 필요", `${meta.flagged}건`, meta.highRisk > 0 ? `높음 위험 ${meta.highRisk}건 포함` : "승인 대기 · 유보 · 실패"]
                ]
              : [
                  ["경과 시간", formatDurationKo(activeTraj.totalMs || 0), "첫 기록부터 최근 기록까지"],
                  ["기록 단계", `${activeTraj.steps.length}단계`, `참여 에이전트 ${meta.agents.length}명`],
                  ["에이전트 전환", `${meta.handoffs}회`, "에이전트 간 작업 전달"],
                  ["검토 필요", `${meta.flagged}건`, meta.highRisk > 0 ? `높음 위험 ${meta.highRisk}건 · 승인 대기` : "승인 대기 · 유보 · 실패"]
                ];
            const frag = document.createDocumentFragment();
            kpis.forEach(([lbl, val, note]) => {
              frag.appendChild(createEl("div", null,
                createEl("dt", { text: lbl }),
                createEl("dd", null, document.createTextNode(val), createEl("small", { text: note }))
              ));
            });
            metricsEl.replaceChildren(frag);
          }
          if (factsEl) {
            const firstStep = activeTraj.steps[0];
            const lastStep = activeTraj.steps[activeTraj.steps.length - 1];
            const facts = [
              ["시작", firstStep ? firstStep.time : "-"],
              ["최근 기록", lastStep ? lastStep.time : "-"],
              ["처리 방식", formatTierPlain(meta.tiers)],
              ["실행 모드", meta.modes.length ? meta.modes.join(" / ") : "관찰 전용"],
              ["최종 상태", activeTraj.status || "기록 완료"]
            ];
            const frag = document.createDocumentFragment();
            facts.forEach(([k, v]) => {
              frag.appendChild(createEl("span", null, document.createTextNode(`${k} `), createEl("strong", { text: v })));
            });
            factsEl.replaceChildren(frag);
          }

          // 5) 6-Stage Circular Node Lifecycle Bar
          if (phasesEl) {
            const frag = document.createDocumentFragment();
            (activeTraj.phases || []).forEach((p) => {
              const pState = safePhaseState(p.state);
              const glyph = pState === "done" ? "✓" : pState === "attention" ? "!" : "·";
              frag.appendChild(createEl("li", { attrs: { "data-state": pState } },
                createEl("span", { className: "ag-tj-phase-node", attrs: { "aria-hidden": "true" }, text: glyph }),
                createEl("strong", { text: p.label }),
                createEl("small", { text: p.note })
              ));
            });
            phasesEl.replaceChildren(frag);
          }

          // 6) Batch Rule-Evaluation Summary Matrix OR Collision-Free Bezier Trajectory Map
          const isSinglePoint = activeTraj.steps.length <= 1 || Number(activeTraj.totalMs || 0) <= 0;
          if (mapBoxEl) {
            mapBoxEl.hidden = false;
            const capH4 = mapBoxEl.querySelector("figcaption h4");
            const capSpan = mapBoxEl.querySelector("figcaption span");
            if (isBatchView && batchSummary) {
              if (capH4) capH4.textContent = `일괄 평가 · 수집 요약 (${batchSummary.groups.length}개 유형 · ${batchSummary.totalSteps}건)`;
              if (capSpan) capSpan.textContent = "규칙 또는 작업 행을 클릭하면 아래 타임라인에서 해당 항목만 필터링됩니다.";
            } else {
              if (capH4) capH4.textContent = "작업 흐름도";
              if (capSpan) capSpan.textContent = "에이전트 전환은 곡선으로 연결됩니다 · 막대를 누르면 아래 해당 단계 상세가 열립니다.";
            }
          }
          if (isBatchView && batchSummary && lanesEl) {
            if (axisEl) {
              axisEl.hidden = true;
              axisEl.replaceChildren();
            }
            const maxGrpCnt = Math.max(1, ...batchSummary.groups.map((g) => g.count));
            const sevPills = createEl("div", { className: "ag-batch-sev-pills" });
            [
              ["긴급", batchSummary.sevCounts.critical, "sre"],
              ["높음", batchSummary.sevCounts.high, "sre"],
              ["보통", batchSummary.sevCounts.medium, "human"],
              ["낮음", batchSummary.sevCounts.low, "live"]
            ].forEach(([lbl, n, tone]) => {
              if (n > 0) sevPills.appendChild(createStatusInlineEl(tone, `${lbl} ${n}건`));
            });
            if (sevPills.childNodes.length === 0) {
              sevPills.appendChild(createStatusInlineEl("live", `총 ${batchSummary.totalSteps}건 기록`));
            }
            const sevBar = createEl("div", { className: "ag-batch-sev-bar" },
              sevPills,
              actState.batchRuleFilter
                ? createEl("button", {
                    type: "button",
                    className: "ag-pill-btn is-active",
                    style: "min-height:28px;padding:2px 8px;font-size:12px",
                    attrs: { "data-no-float-open": "true" },
                    text: "규칙 필터 해제 ×",
                    onClick: () => {
                      actState.batchRuleFilter = null;
                      renderActivityPanel();
                    }
                  })
                : createEl("span", { text: `영향 리소스 ${batchSummary.uniqueResourceCount}개 · 심각도 높은 순 정렬` })
            );
            const listWrap = createEl("div", { className: "ag-batch-list" });
            batchSummary.groups.forEach((grp) => {
              const isActiveRule = actState.batchRuleFilter === grp.key;
              const pct = Math.max(6, Math.round((grp.count / maxGrpCnt) * 100));
              const sampleResList = [...grp.resources].slice(0, 3).join(", ")
                + (grp.resources.size > 3 ? ` 외 ${grp.resources.size - 3}개` : "");
              const subTxt = [
                grp.sampleReason || "",
                sampleResList ? `대상: ${sampleResList}` : ""
              ].filter(Boolean).join(" · ") || grp.rawKey;
              listWrap.appendChild(createEl("button", {
                type: "button",
                className: `ag-batch-row${isActiveRule ? " is-active" : ""}`,
                attrs: {
                  "data-batch-rule": grp.key,
                  "data-no-float-open": "true",
                  "aria-pressed": String(isActiveRule),
                  title: `${grp.title} (${grp.rawKey})`
                },
                onClick: () => {
                  actState.selectedLogRow = null;
                  actState.batchRuleFilter = isActiveRule ? null : grp.key;
                  const matchedStep = activeTraj.steps.find((st) => {
                    const k = st.rawRuleId || st.ruleLabel || st.topic || "operation";
                    return actState.batchRuleFilter ? k === actState.batchRuleFilter : true;
                  });
                  if (matchedStep) {
                    actState.selectedStepId = matchedStep.id;
                    if (!(actState.openSteps instanceof Set)) actState.openSteps = new Set();
                    actState.openSteps.add(matchedStep.id);
                    Sel.syncIfActive("agent-activity", `${activeTraj.id}::${matchedStep.id}`);
                  }
                  renderActivityPanel();
                }
              },
                createEl("div", { className: "ag-batch-row-main" },
                  createEl("span", { className: "ag-batch-row-title", text: grp.title }),
                  createEl("span", { className: "ag-batch-row-sub", text: subTxt })
                ),
                grp.severityLabel
                  ? createBadgeEl(grp.tone, grp.severityLabel)
                  : createStatusInlineEl("live", "관측"),
                createEl("div", { className: "ag-batch-row-stat" },
                  createEl("span", null,
                    createEl("strong", { text: `${grp.count}건` }),
                    document.createTextNode(grp.resources.size > 0 ? ` · 리소스 ${grp.resources.size}개` : "")
                  ),
                  createEl("span", { className: "ag-batch-bar-track" },
                    createEl("span", { className: `ag-batch-bar-fill tone-${safeTone(grp.tone)}`, style: `width:${pct}%` })
                  )
                )
              ));
            });
            lanesEl.replaceChildren(createEl("div", { className: "ag-batch-matrix" }, sevBar, listWrap));
          } else {
            if (axisEl) {
              axisEl.hidden = false;
              const axFrag = document.createDocumentFragment();
              const firstSt = activeTraj.steps[0];
              const lastSt = activeTraj.steps[activeTraj.steps.length - 1];
              const startClk = firstSt ? (firstSt.time || "-") : "-";
              const endClk = lastSt ? (lastSt.time || "-") : "-";
              const spanTxt = Number(activeTraj.totalMs || 0) > 0
                ? `+${formatDurationKo(Number(activeTraj.totalMs))}`
                : "0ms";
              [
                `#1 시작 ${startClk}`,
                `순번 기준 (${activeTraj.steps.length}단계 · 시간순 고정)`,
                `#${activeTraj.steps.length} 완료 ${endClk} (${spanTxt})`
              ].forEach((lbl) => {
                axFrag.appendChild(createEl("span", { text: lbl }));
              });
              axisEl.replaceChildren(axFrag);
            }
            if (lanesEl) {
              const SUB_ROW_H = 34;
              const LANE_PAD = 10;
              const lanes = meta.agents.length ? meta.agents : [activeTraj.steps[0]?.agent || NO_AGENT];

              const laneRowEnds = lanes.map(() => []);
              const stepN = Math.max(1, activeTraj.steps.length);
              const MAX_COLS_PER_ROW = Math.min(stepN, 4);
              const colW = Math.min(30, Math.max(18, Math.floor(92 / Math.max(1, MAX_COLS_PER_ROW)) - 2));
              const rawLayout = activeTraj.steps.map((s, idx) => {
                const laneIdx = Math.max(0, lanes.indexOf(s.agent));
                const stepNo = s.stepNo || (idx + 1);
                const labelTxt = `${stepNo}. ${s.result || H.action(s.topic)}`;
                const widthPct = Math.min(32, Math.max(colW, Math.round(labelTxt.length * 1.25) + 4));
                const slotInRow = idx % Math.max(1, MAX_COLS_PER_ROW);
                const leftPct = MAX_COLS_PER_ROW === 1
                  ? 4
                  : Math.max(2, Math.min(98 - widthPct, Math.round((slotInRow / (MAX_COLS_PER_ROW - 1)) * (94 - widthPct)) + 2));
                const rightPct = leftPct + widthPct;

                const ends = laneRowEnds[laneIdx];
                let subRow = Math.floor(idx / Math.max(1, MAX_COLS_PER_ROW));
                while (ends.length <= subRow) ends.push(0);
                if (ends[subRow] > 0 && ends[subRow] + 2 > leftPct) {
                  subRow = ends.length;
                  ends.push(rightPct);
                } else {
                  ends[subRow] = Math.max(ends[subRow], rightPct);
                }
                return { s, idx, laneIdx, subRow, leftPct, widthPct, labelTxt };
              });

              const laneHeights = lanes.map((_, li) => Math.max(1, laneRowEnds[li].length) * SUB_ROW_H + LANE_PAD);
              const laneTops = [];
              let accY = 0;
              laneHeights.forEach((h) => { laneTops.push(accY); accY += h; });
              const stageH = Math.max(SUB_ROW_H + LANE_PAD, accY);

              const labelUl = createEl("ul", { className: "ag-tj-lane-labels" });
              lanes.forEach((agName, li) => {
                labelUl.appendChild(createEl("li", {
                  style: `height:${laneHeights[li]}px`,
                  attrs: { title: `${agName} (${(AGENT_MAP[agName] && AGENT_MAP[agName].shortRole) || "에이전트"})` }
                },
                  createIconEl(agName, "ag-icon ag-icon-sm"),
                  createEl("span", { text: agName })
                ));
              });

              const plotDiv = createEl("div", { className: "ag-tj-plot", style: `height:${stageH}px` });
              lanes.forEach((_, li) => {
                const guideTop = laneTops[li] + laneHeights[li] / 2;
                plotDiv.appendChild(createEl("span", { className: "ag-tj-lane-guide", style: `top:${guideTop}px` }));
              });

              const stepPos = rawLayout.map((item) => {
                const cy = laneTops[item.laneIdx] + (LANE_PAD / 2) + item.subRow * SUB_ROW_H + (SUB_ROW_H / 2);
                return { ...item, cy };
              });

              const linkSvg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
              linkSvg.setAttribute("class", "ag-tj-links");
              linkSvg.setAttribute("viewBox", `0 0 1000 ${stageH}`);
              linkSvg.setAttribute("preserveAspectRatio", "none");
              linkSvg.setAttribute("aria-hidden", "true");
              for (let i = 1; i < stepPos.length; i += 1) {
                const prev = stepPos[i - 1];
                const cur = stepPos[i];
                if (prev.laneIdx === cur.laneIdx && prev.subRow === cur.subRow) continue;
                const x1 = (prev.leftPct + prev.widthPct) * 10;
                const x2 = cur.leftPct * 10;
                const path = document.createElementNS("http://www.w3.org/2000/svg", "path");
                if (x2 >= x1 - 30) {
                  const mid = (x1 + x2) / 2;
                  path.setAttribute("d", `M${x1.toFixed(1)} ${prev.cy} C${mid.toFixed(1)} ${prev.cy} ${mid.toFixed(1)} ${cur.cy} ${x2.toFixed(1)} ${cur.cy}`);
                } else {
                  const anchorX = Math.max(prev.leftPct, cur.leftPct) * 10 + 18;
                  path.setAttribute("d", `M${anchorX.toFixed(1)} ${prev.cy} L${anchorX.toFixed(1)} ${cur.cy}`);
                  path.setAttribute("opacity", "0.35");
                }
                linkSvg.appendChild(path);
              }
              plotDiv.appendChild(linkSvg);

              stepPos.forEach(({ s, idx, leftPct, widthPct, cy }) => {
                const actionKo = s.actionLabel || H.action(s.topic);
                const barBtn = createEl("button", {
                  type: "button",
                  className: `ag-swim-bar ag-swim-chip tone-${safeTone(s.tone)}${isSinglePoint ? " is-single-point" : ""}${s.id === actState.selectedStepId ? " is-selected" : ""}`,
                  style: `top:${cy - 12}px;left:${leftPct}%;width:${widthPct}%`,
                  attrs: {
                    title: `${idx + 1}단계 · ${s.agent} · ${s.result} (${actionKo})`,
                    "data-pick-step": s.id,
                    "aria-selected": String(s.id === actState.selectedStepId),
                    "data-item-id": `${activeTraj.id}::${s.id}`,
                    "data-no-float-open": "true",
                    "data-ut-title": `${idx + 1}단계 · ${s.agent} · ${s.result}`,
                    "data-ut-val": `${s.offset || "+0ms"} · ${s.time}`,
                    "data-ut-body": s.humanSummary || s.summary,
                    "data-ut-meta": `${actionKo} · 클릭하여 아래 단계 근거 펼치기`,
                    "data-ut-tone": safeTone(s.tone)
                  },
                  onClick: () => jumpToStepAccordion(s.id)
                },
                  createEl("span", { style: "font-variant-numeric:tabular-nums;opacity:0.75", text: `${idx + 1}.` }),
                  createEl("span", { text: s.result })
                );
                plotDiv.appendChild(barBtn);
              });

              lanesEl.replaceChildren(createEl("div", { className: "ag-tj-map-stage" }, labelUl, plotDiv));
            }
          }

          // 7) Rich Step-by-Step Accordion Timeline (Severity-sorted & Deduplicated for Batch Scans)
          if (stepsEl) {
            const frag = document.createDocumentFragment();
            const MAX_SWIM_ROWS = 12;
            let timelinePool = activeTraj.steps.map((s, sIdx) => ({ step: s, stepNo: s.stepNo || (sIdx + 1), repeatCount: 1 }));
            if (isBatchView && actState.batchRuleFilter) {
              timelinePool = timelinePool.filter(({ step }) => {
                const key = step.rawRuleId || step.ruleLabel || step.topic || "operation";
                return key === actState.batchRuleFilter;
              });
            }
            const visibleSteps = actState.expandAllSteps ? timelinePool : timelinePool.slice(0, MAX_SWIM_ROWS);
            visibleSteps.forEach(({ step: s, stepNo, repeatCount }, idx) => {
              const cat = stepCategoryInfo(s);
              const isOpen = actState.openSteps instanceof Set && actState.openSteps.has(s.id);
              const isSelected = s.id === actState.selectedStepId;
              const actionKo = s.ruleLabel || s.actionLabel || H.action(s.topic);
              const reasonKo = s.reason ? humanizeReason(s.reason) : "";
              const stageKo = H.stage(s.decision || s.outcome || s.result);
              const summaryHeadline = repeatCount > 1
                ? `${s.explicitSummary || s.humanSummary || s.summary} (동일 탐지 ×${repeatCount})`
                : (s.explicitSummary || s.humanSummary || s.summary);

              const details = document.createElement("details");
              details.className = "ag-tj-step-details";
              if (isOpen) details.open = true;
              let previousOpen = details.open;
              details.addEventListener("toggle", () => {
                if (!details.isConnected || details.open === previousOpen) return;
                previousOpen = details.open;
                if (!(actState.openSteps instanceof Set)) actState.openSteps = new Set();
                if (details.open) {
                  actState.openSteps.add(s.id);
                  actState.selectedStepId = s.id;
                  Sel.syncIfActive("agent-activity", `${activeTraj.id}::${s.id}`);
                  markDeepLinkSelection("#actSwimLanes [data-pick-step]", "data-pick-step", s.id);
                  markDeepLinkSelection('[data-panel-id="agent-activity"] [data-step-card]', "data-step-card", s.id);
                  renderPayloadInspector(s, activeTraj);
                } else {
                  actState.openSteps.delete(s.id);
                }
              });

              const footNodes = [
                s.severityLabel
                  ? createBadgeEl(s.severityLabel === "긴급" || s.severityLabel === "높음" ? "sre" : (s.severityLabel === "보통" ? "human" : "live"), s.severityLabel)
                  : createStatusInlineEl(s.tone, s.result)
              ];
              if (reasonKo) footNodes.push(createEl("span", { text: `· ${reasonKo}` }));
              if (s.durationMs != null) footNodes.push(createEl("span", { text: `· 처리 ${formatDurationKo(s.durationMs)}` }));
              if (s.tier) footNodes.push(createEl("code", { text: s.tier }));

              const summaryEl = createEl("summary", {
                onClick: () => {
                  actState.selectedLogRow = null;
                  actState.selectedStepId = s.id;
                  Sel.syncIfActive("agent-activity", `${activeTraj.id}::${s.id}`);
                  markDeepLinkSelection("#actSwimLanes [data-pick-step]", "data-pick-step", s.id);
                  markDeepLinkSelection('[data-panel-id="agent-activity"] [data-step-card]', "data-step-card", s.id);
                  renderPayloadInspector(s, activeTraj);
                }
              },
                createEl("span", { className: "ag-tj-step-node", attrs: { "aria-hidden": "true" }, text: String(stepNo || (idx + 1)) }),
                createEl("span", { className: "ag-tj-step-main" },
                  createEl("span", { className: "ag-tj-step-head" },
                    createEl("span", { className: "ag-tj-step-who" },
                      createIconEl(s.agent, "ag-icon ag-icon-sm"),
                      createEl("strong", { text: s.agent }),
                      createEl("span", { text: `${cat.label} · ${actionKo}` })
                    ),
                    createEl("span", { className: "ag-tj-step-when" },
                      createEl("strong", { text: s.stepDeltaLabel || s.offset || "시작" }),
                      (() => {
                        const iso = s.timestamp || s.ts || s.timeIso || (s.payload && (s.payload.created_at || s.payload.timestamp)) || "";
                        return createEl("time", {
                          attrs: iso ? { "data-fdai-reltime": String(iso), datetime: String(iso), title: String(iso) } : {},
                          text: s.time || "-"
                        });
                      })()
                    )
                  ),
                  createEl("span", { className: "ag-tj-step-summary", text: summaryHeadline }),
                  createEl("span", { className: "ag-tj-step-foot" }, ...footNodes)
                ),
                createEl("span", { className: "ag-tj-chev", attrs: { "aria-hidden": "true" }, text: "▸" })
              );
              details.appendChild(summaryEl);

              const decisionPairs = [
                ["판정 · 상태", stageKo],
                ["사유", reasonKo ? (s.reason && reasonKo !== s.reason ? `${reasonKo} (${s.reason})` : reasonKo) : ""],
                ["발동 규칙", s.ruleLabel ? (s.rawRuleId ? `${s.ruleLabel} (${s.rawRuleId})` : s.ruleLabel) : s.rawRuleId],
                ["권고 · 수행 조치", s.remediationLabel || s.rawRemediation],
                ["대상 리소스", s.targetLabel && s.targetLabel !== "특정 리소스 미지정" ? s.targetLabel : (s.target || "")],
                ["처리 방식 · 모드", `${s.tier || "T0"} · ${s.modeShortLabel || H.modeShort(s.dur)}`],
                ["심각도", s.severityLabel || ""]
              ];

              const bodyBlocks = [];
              if (Array.isArray(s.inputs) && s.inputs.length > 0) {
                bodyBlocks.push(createTjDataBlock("받은 입력", s.inputs, false));
              }
              if (Array.isArray(s.outputs) && s.outputs.length > 0) {
                bodyBlocks.push(createTjDataBlock("만든 출력", s.outputs, false));
              }
              if (Array.isArray(s.conversation) && s.conversation.length > 0) {
                const msgSec = createEl("section", { className: "ag-tj-block" }, createEl("h5", { text: "에이전트 메시지" }));
                s.conversation.forEach((turn) => {
                  msgSec.appendChild(createEl("div", {
                    style: "padding:8px 10px;border:1px solid var(--cs-hairline);border-radius:6px;background:var(--cs-card);display:grid;gap:4px"
                  },
                    createEl("span", { style: "font-size:12px;color:var(--cs-text-soft)", text: `${turn.from} → ${turn.to}` }),
                    createEl("span", { style: "font-size:12.5px;color:var(--cs-text)", text: turn.text })
                  ));
                });
                bodyBlocks.push(msgSec);
              }
              bodyBlocks.push(createTjDataBlock("분석 · 판정 결과", decisionPairs, false));

              const recordedPairs = (Array.isArray(s.entryFields) && s.entryFields.length > 0)
                ? s.entryFields
                : Object.entries(s.payload || {})
                    .filter(([, v]) => v != null && String(v).trim() !== "")
                    .slice(0, 12)
                    .map(([k, v]) => [k, typeof v === "object" ? JSON.stringify(v) : String(v)]);
              const techDetails = createTechDetailsEl(recordedPairs, [], `기록된 원장 필드 (${recordedPairs.length}개 항목)`);
              if (techDetails) bodyBlocks.push(techDetails);

              const recordBar = createEl("div", { className: "ag-tj-record-bar" },
                createEl("strong", { style: "color:var(--cs-text)", text: "감사 레코드" }),
                s.seq != null ? createEl("span", null, document.createTextNode("순번 "), createEl("code", { text: `#${s.seq}` })) : null,
                s.eventId ? createEl("span", null, document.createTextNode("이벤트 "), createEl("code", { text: shortRefId(s.eventId), attrs: { title: String(s.eventId), "data-ut-tip": String(s.eventId) } })) : null,
                s.hash ? createEl("span", null, document.createTextNode("해시 "), createEl("code", { text: shortRefId(s.hash), attrs: { title: String(s.hash), "data-ut-tip": String(s.hash) } })) : null,
                createEl("a", {
                  className: "cs-btn cs-btn-sm",
                  style: "margin-left:auto",
                  attrs: { "data-action-surface": "navigate" },
                  href: Sel.buildUrl("audit", s.seq != null ? String(s.seq) : s.id),
                  text: "운영 이력"
                }),
                createEl("button", {
                  type: "button",
                  className: "cs-btn cs-btn-sm",
                  text: "JSON 인스펙터",
                  attrs: { "data-action-surface": "sidebar", "aria-label": `${s.agent || "에이전트"} ${idx + 1}단계 JSON 인스펙터` },
                  onClick: (ev) => {
                    actState.selectedStepId = s.id;
                    renderPayloadInspector(s, activeTraj);
                    openDomainInspector("actPayloadInspector", ev.currentTarget);
                  }
                })
              );

              details.appendChild(createEl("div", { className: "ag-tj-step-body" }, ...bodyBlocks.filter(Boolean), recordBar));

              frag.appendChild(createEl("li", {
                className: `ag-tj-step-li${isSelected ? " is-selected" : ""}`,
                attrs: { "data-tone": safeTone(s.tone), "data-step-card": s.id }
              }, details));

              const nextEntry = visibleSteps[idx + 1];
              const nextStep = nextEntry ? nextEntry.step : null;
              if (nextStep && nextStep.agent !== s.agent) {
                const nextCat = stepCategoryInfo(nextStep);
                frag.appendChild(createEl("li", { className: "ag-tj-handoff-li" },
                  createEl("span", { className: "ag-tj-handoff-pill" },
                    createEl("span", { text: `→ ${s.agent}에서 ${nextStep.agent}로 인계 · 다음 단계: ${nextCat.label}` })
                  )
                ));
              }
            });

            if (timelinePool.length > MAX_SWIM_ROWS) {
              const remSteps = timelinePool.length - MAX_SWIM_ROWS;
              frag.appendChild(createEl("li", { style: "padding:8px 0 0 44px;list-style:none" },
                createEl("button", {
                  type: "button",
                  className: "cs-btn cs-btn-sm",
                  id: "actSwimExpandBtn",
                  attrs: { "data-no-float-open": "true" },
                  text: actState.expandAllSteps ? "12건만 요약 보기" : `나머지 ${remSteps}건 펼치기`,
                  onClick: () => {
                    actState.expandAllSteps = !actState.expandAllSteps;
                    renderActivityPanel();
                  }
                })
              ));
            }
            stepsEl.replaceChildren(frag);
          }

          // 8) Footer with Provenance & Cross-Domain Journeys
          if (footerEl) {
            const lastStep = activeTraj.steps[activeTraj.steps.length - 1];
            footerEl.replaceChildren(
              createEl("span", { style: "font-size:12px;color:var(--cs-text-soft)" },
                document.createTextNode(`출처: 운영 이력 ${activeTraj.steps.length}건 · 경로 ${meta.agents.join(" → ")}`)
              ),
              createEl("div", { className: "ag-filter-row" },
                createCopyLinkBtn("agent-activity", activeTraj.id, "작업 흐름 고유 링크"),
                createEl("a", {
                  className: "cs-btn cs-btn-sm",
                  attrs: { "data-action-surface": "navigate" },
                  href: Sel.buildUrl("trace", activeTraj.baseCorrelationId || activeTraj.id),
                  text: "분산 추적 열기"
                }),
                createEl("button", {
                  type: "button",
                  className: "cs-btn cs-btn-sm",
                  attrs: { "data-action-surface": "none" },
                  text: "실시간 로그에서 보기",
                  onClick: () => {
                    actState.view = "livelog";
                    actState.q = shortRefId(activeTraj.id);
                    renderActivityPanel();
                  }
                }),
                createEl("button", {
                  type: "button",
                  className: "cs-btn cs-btn-sm cs-btn-accent",
                  attrs: { "data-action-surface": "chat" },
                  text: "이 흐름 질문하기",
                  onClick: () => askInChat(`작업 흐름 '${cleanTitle}'(${meta.agents.join(" → ")}, ${activeTraj.steps.length}단계, 상태: ${activeTraj.status})의 판단 근거와 다음 안전 절차를 설명해 줘.`)
                })
              )
            );
          }

          renderPayloadInspector(selectedStep, activeTraj);
        } else {
          const targetLabel = actState.agent && actState.agent !== "all" ? `${actState.agent} · ` : "";
          if (corrCodeEl) corrCodeEl.textContent = "-";
          const copyCorrBtnEmpty = document.getElementById("actCopyCorrBtn");
          const traceDirectLinkEmpty = document.getElementById("actTraceDirectLink");
          if (copyCorrBtnEmpty) copyCorrBtnEmpty.hidden = true;
          if (traceDirectLinkEmpty) traceDirectLinkEmpty.hidden = true;
          if (titleEl) {
            titleEl.textContent = !measured
              ? `${targetLabel}운영 이력 미측정`
              : `${targetLabel}수집된 활동 이력 없음 (대기)`;
          }
          if (subEl) subEl.textContent = !measured ? humanizeErrorReason(panelLastError["agent-activity"]) : "조건에 일치하는 작업 흐름이 없습니다.";
          if (badgeEl) setBadgeTextSafe(badgeEl, "neutral", !measured ? "미측정" : "기록 없음");
          if (occEl) { occEl.hidden = true; occEl.replaceChildren(); }
          if (routeEl) routeEl.replaceChildren();
          if (metricsEl) metricsEl.replaceChildren();
          if (factsEl) factsEl.replaceChildren();
          if (phasesEl) phasesEl.replaceChildren();
          if (axisEl) axisEl.replaceChildren();
          if (lanesEl) {
            lanesEl.replaceChildren(createEmptyStateEl({
              title: !measured
                ? "운영 이력 실측을 불러오지 못했습니다 (미측정)"
                : `${targetLabel}선택 조건에 일치하는 작업 이력이 없습니다.`,
              desc: !measured
                ? humanizeErrorReason(panelLastError["agent-activity"])
                : "필터를 초기화하거나 상단 새로고침 버튼으로 최신 운영 이력을 다시 확인하세요.",
              actionLabel: measured ? "필터 초기화" : "",
              onAction: measured ? () => document.getElementById("actFilterResetBtn")?.click() : null,
              retryPanelId: !measured ? "agent-activity" : ""
            }));
          }
          if (stepsEl) stepsEl.replaceChildren();
          if (footerEl) footerEl.replaceChildren();
          renderPayloadInspector(null, null);
        }
      } else {
        if (trajListEl) trajListEl.replaceChildren();
        if (lanesEl) lanesEl.replaceChildren();
        if (axisEl) axisEl.replaceChildren();
        if (stepsEl) stepsEl.replaceChildren();
      }

      // Live Log View (lazy-rendered only when livelog view is active, paginated by logVisibleLimit)
      const logBody = document.getElementById("actLiveLogBody");
      if (logBody) {
        if (actState.view !== "livelog") {
          logBody.replaceChildren();
        } else {
          const incScanBtn = document.getElementById("actIncludeScansBtn");
          if (incScanBtn) {
            incScanBtn.classList.toggle("is-active", Boolean(actState.includeScans));
            incScanBtn.setAttribute("aria-pressed", String(Boolean(actState.includeScans)));
          }
          const scanRows = (liveMode && actState.includeScans && typeof buildObserverScanLogRows === "function")
            ? buildObserverScanLogRows()
            : [];
          const allLogs = [...scanRows, ...TRAJECTORIES.flatMap((tr) => tr.steps.map((s) => ({ ...s, traj: tr })))]
            .filter((row) => row.isObserverScan || matchesActivityFilters({ ...row.traj, steps: [row] }))
            .filter((row) => actState.agent === "all" || row.agent === actState.agent)
            .filter((row) => actState.logLane === "all" || row.lane === actState.logLane)
            .filter((row) => !actState.hmSlotFilter || matchesHmSlot(row))
            .filter((row) => !q || `${row.traj.id} ${row.agent} ${row.topic} ${row.headline || ""} ${row.target} ${row.summary}`.toLowerCase().includes(q));
          if (actState.logSortKey) {
            const dir = actState.logSortDir === "asc" ? 1 : -1;
            allLogs.sort((x, y) => {
              if (actState.logSortKey === "time") {
                const tx = Number((x.payload && x.payload.created_at_ms) || parseEventEpochMs(x.payload || x) || 0);
                const ty = Number((y.payload && y.payload.created_at_ms) || parseEventEpochMs(y.payload || y) || 0);
                if (tx && ty && tx !== ty) return (tx - ty) * dir;
                return String(x.time || "").localeCompare(String(y.time || ""), "ko") * dir;
              }
              const val = (r) => {
                if (actState.logSortKey === "agent") return r.agent || "";
                if (actState.logSortKey === "action") return r.headline || r.actionLabel || r.topic || "";
                if (actState.logSortKey === "target") return r.targetLabel || r.target || "";
                if (actState.logSortKey === "status") return r.result || "";
                if (actState.logSortKey === "corr") return r.traj.displayLabel || r.traj.id || "";
                return r.time || "";
              };
              return String(val(x)).localeCompare(String(val(y)), "ko") * dir;
            });
          }
          actState.lastRenderedLogs = allLogs;
          setAgentButtonAvailable("actExportCsvBtn", measured && allLogs.length > 0, measured ? "현재 필터에 해당하는 작업 로그가 없습니다." : "실측 작업 로그가 수집되지 않아 내보낼 수 없습니다.");
          const visibleLogs = allLogs.slice(0, actState.logVisibleLimit);
          const frag = document.createDocumentFragment();
          if (allLogs.length === 0) {
            frag.appendChild(createEl("tr", null,
              createEl("td", {
                attrs: { colspan: "6" },
                style: "text-align:center;color:var(--cs-text-soft);padding:20px",
                text: !measured ? "수집된 이벤트 로그 데이터가 없습니다 (미측정)." : "일치하는 실시간 이벤트 로그가 없습니다."
              })
            ));
          } else {
            visibleLogs.forEach((row, rowIdx) => {
              const actionKo = row.headline || row.actionLabel || H.action(row.topic);
              const targetKo = row.targetLabel || "특정 리소스 미지정";
              const modeShort = row.modeShortLabel || H.modeShort(row.dur);
              const badgeText = row.severityLabel
                ? `${row.severityLabel} · ${row.result}`
                : (modeShort === row.result || row.result.includes(modeShort) ? row.result : `${modeShort} · ${row.result}`);
              const trEl = createEl("tr", {
                style: "cursor:pointer",
                attrs: { "data-item-id": `${row.traj.id}::${row.id}` },
                onClick: (ev) => {
                  if (row.isObserverScan) {
                    const obsDet = document.getElementById("actObserverDetails");
                    if (obsDet) {
                      obsDet.open = true;
                      obsDet.scrollIntoView({ behavior: prefersReducedMotion() ? "auto" : "smooth", block: "nearest" });
                      Shimmer.border(obsDet, 800);
                    }
                    actState.selectedStepId = row.id || `scan-${rowIdx}`;
                    renderPayloadInspector(row, row.traj || { id: row.id || "observer-scan", title: actionKo, steps: [row] });
                    openDomainInspector("actPayloadInspector", ev.currentTarget);
                    return;
                  }
                  actState.selectedLogRow = {
                    rowIndex: rowIdx + 1,
                    id: row.id,
                    seq: row.seq,
                    time: row.time,
                    agent: row.agent,
                    result: row.result,
                    headline: actionKo,
                    topic: row.topic,
                    target: targetKo,
                    corrId: row.traj.id,
                    summary: row.humanSummary || row.summary,
                    payload: row.payload
                  };
                  actState.selectedCorr = row.traj.id;
                  actState.selectedStepId = row.id;
                  actState.view = "swimlane";
                  Sel.syncIfActive("agent-activity", `${row.traj.id}::${row.id}`);
                  document.querySelectorAll("[data-act-view]").forEach((b) => {
                    const on = b.getAttribute("data-act-view") === "swimlane";
                    b.classList.toggle("is-active", on);
                    b.setAttribute("aria-selected", String(on));
                  });
                  renderActivityPanel();
                  renderPayloadInspector(row, row.traj);
                  Shimmer.pulse(document.querySelector("#actPaneSwimlane .ag-swim-wrap"), 900);
                  Shimmer.border(document.getElementById("actPayloadInspector"), 900);
                  openDomainInspector("actPayloadInspector", ev.currentTarget);
                }
              },
                createEl("td", { className: "cell-mono" }, (() => {
                  const rowIso = row.timestamp || row.ts || row.timeIso || (row.payload && (row.payload.created_at || row.payload.timestamp)) || "";
                  return createEl("time", {
                    attrs: rowIso ? { "data-fdai-reltime": String(rowIso), datetime: String(rowIso), title: String(rowIso) } : {},
                    text: row.time || "-"
                  });
                })()),
                createEl("td", null,
                  createEl("span", { style: "display:inline-flex;align-items:center;gap:6px" },
                    createIconEl(row.agent, "ag-icon ag-icon-sm"),
                    createEl("strong", { text: row.agent })
                  )
                ),
                createEl("td", { text: actionKo }),
                createEl("td", null,
                  createEl("strong", { text: targetKo }),
                  document.createTextNode(` · ${row.humanSummary || row.summary}`)
                ),
                createEl("td", null, createStatusInlineEl(row.tone, badgeText)),
                createEl("td", { style: "font-size:12px;color:var(--cs-text-soft)", text: row.traj.displayLabel || row.traj.id })
              );
              frag.appendChild(trEl);
            });
            if (allLogs.length > visibleLogs.length) {
              const rem = allLogs.length - visibleLogs.length;
              const step = Math.min(40, rem);
              frag.appendChild(createEl("tr", null,
                createEl("td", { attrs: { colspan: "6" }, style: "text-align:center;padding:10px" },
                  createEl("button", {
                    type: "button",
                    className: "cs-btn cs-btn-sm",
                    id: "actLogLoadMoreBtn",
                    attrs: { "data-no-float-open": "true" },
                    text: `더 보기 (+${step}건 · 남은 ${rem}건)`,
                    onClick: () => {
                      actState.logVisibleLimit += 40;
                      renderActivityPanel();
                    }
                  })
                )
              ));
            }
          }
          logBody.replaceChildren(frag);
        }
      }

      // Heatmap View (lazy-rendered only when heatmap view is active; strict Live/Sample separation)
      const hmGrid = document.getElementById("actHeatmapGrid");
      if (hmGrid && actState.view !== "heatmap") {
        hmGrid.replaceChildren();
      } else if (hmGrid) {
        const days = ["월", "화", "수", "목", "금", "토", "일"];
        const slots = ["00시", "02시", "04시", "06시", "08시", "10시", "12시", "14시", "16시", "18시", "20시", "22시"];
        // Compute actual recent 7-day dates aligned to each Mon..Sun row with 오늘/어제 cue
        const dayDates = (() => {
          const out = Array(7).fill("");
          const now = new Date();
          for (let back = 0; back < 7; back += 1) {
            const dt = new Date(now.getFullYear(), now.getMonth(), now.getDate() - back);
            const di = (dt.getDay() + 6) % 7;
            const md = `${dt.getMonth() + 1}/${dt.getDate()}`;
            out[di] = back === 0 ? `오늘 ${md}` : (back === 1 ? `어제 ${md}` : md);
          }
          return out;
        })();
        const sampleLevels = [
          [1,1,1,2,2,3,3,2,3,4,2,1],
          [1,1,2,2,3,4,3,3,2,3,2,1],
          [1,0,1,2,2,3,2,3,3,4,2,1],
          [1,1,1,2,3,3,4,3,2,3,1,1],
          [1,1,2,2,3,4,3,2,3,3,2,1],
          [0,1,1,1,2,2,2,2,2,3,1,0],
          [0,0,1,1,1,2,2,3,3,4,-1,-1]
        ];
        const hasLiveHm = liveMode && actState.heatmapMeasured && Array.isArray(actState.liveHeatmap) && actState.liveHeatmap.length === 7;
        const tzLabel = actState.liveHeatmapTz || getLocalTzLabel();
        const hmNowMs = Date.now();
        let maxLive = 0;
        if (hasLiveHm) {
          for (const row of actState.liveHeatmap) {
            if (Array.isArray(row)) {
              for (const v of row) {
                if (typeof v === "number" && v > maxLive) maxLive = v;
              }
            }
          }
        }

        const frag = document.createDocumentFragment();
        frag.appendChild(createEl("span", {
          style: "font-size:12px;color:var(--cs-text-soft);text-align:center",
          text: liveMode ? tzLabel : "Sample"
        }));
        slots.forEach((s) => {
          frag.appendChild(createEl("span", { style: "text-align:center;color:var(--cs-text-soft);font-size:12px", text: s }));
        });

        days.forEach((d, di) => {
          const dayLbl = dayDates[di] ? `${d} ${dayDates[di]}` : `${d}요일`;
          frag.appendChild(createEl("span", { style: "font-weight:600;font-size:12px;color:var(--cs-text-soft);white-space:nowrap", text: dayLbl }));
          slots.forEach((s, si) => {
            let lv;
            let count;
            let tip;
            let bodyTxt;
            let hasActivity = false;
            const slotWindow = actSlotWindow(hmNowMs, di, si);
            const slotState = liveMode ? actSlotState(slotWindow, hmNowMs, actState.firstRecordMs) : "measured";
            if (liveMode) {
              if (hasLiveHm && slotState !== "measured") {
                lv = -1;
                count = "미수집";
                bodyTxt = slotState === "future" ? "아직 오지 않은 시간대" : "첫 기록 이전 시간대";
                tip = `${dayLbl} ${s} 구간 (${tzLabel}): ${slotState === "future" ? "아직 오지 않은 시간대라 데이터가 없습니다." : "첫 운영 기록 이전이라 데이터가 없습니다."}`;
              } else if (!hasLiveHm) {
                lv = -1;
                count = "미측정";
                tip = `${dayLbl} ${s} 구간 (${tzLabel}): 운영 이력 미측정 (수집된 데이터 없음 · 0건 대체 금지)`;
                bodyTxt = "미측정 · 수집된 데이터 없음";
              } else {
                const rawCnt = Number((actState.liveHeatmap[di] && actState.liveHeatmap[di][si]) || 0);
                if (rawCnt <= 0) {
                  lv = 0;
                  count = "0건 (측정됨)";
                  tip = `${dayLbl} ${s} 구간 (${tzLabel}): 실측 0건 (해당 2시간 구간에 기록된 에이전트 이벤트 없음)`;
                  bodyTxt = `운영 이력 실측 완료 (${tzLabel}) · 활동 0건`;
                } else {
                  hasActivity = true;
                  const ratio = maxLive > 0 ? rawCnt / maxLive : 0;
                  lv = ratio >= 0.75 ? 4 : ratio >= 0.45 ? 3 : ratio >= 0.15 ? 2 : 1;
                  count = `${rawCnt.toLocaleString()}건`;
                  tip = `${dayLbl} ${s} 구간 (${tzLabel}): 운영 이력 실측 ${count} · 클릭 시 해당 시간대 작업·로그 필터`;
                  bodyTxt = `운영 이력 실측 집계 (${tzLabel})`;
                }
              }
            } else {
              lv = sampleLevels[di][si];
              hasActivity = lv > 0;
              count = lv < 0 ? "미수집" : (lv === 0 ? "0건 (표본)" : `${lv * 38 + 14}건`);
              tip = lv < 0
                ? `${dayLbl} ${s} 구간 (Sample): 데이터 없음 (미수집 · 예정 구간)`
                : (lv === 0
                    ? `${dayLbl} ${s} 구간 (Sample): 표본 0건 (활동 없음)`
                    : `${dayLbl} ${s} 구간 (Sample): 이벤트 ${count} 처리 · 주요 활성 에이전트: Huginn, Heimdall, Forseti, Saga`);
              bodyTxt = lv < 0 ? "미수집 · 예정 구간" : (lv === 0 ? "표본 측정 · 활동 0건" : "Sample 표본 (주요 활성: Huginn, Heimdall, Forseti, Saga)");
            }

            const cls = lv < 0 ? "hm-fc" : `hm-${lv}`;
            const hmTone = lv <= 0 ? "neutral" : lv >= 4 ? "human" : lv >= 3 ? "sre" : "live";
            const cellGlyph = lv < 0 ? "◌" : (lv === 0 ? "·" : (lv >= 4 ? "★" : lv >= 3 ? "▲" : "●"));
            const isFilteredSlot = Boolean(actState.hmSlotFilter && actState.hmSlotFilter.di === di && actState.hmSlotFilter.si === si);
            const cellBtn = createEl("button", {
              type: "button",
              className: `ag-hm-btn ag-hm-cell ${cls}${isFilteredSlot ? " is-selected is-active-filter" : ""}`,
              text: cellGlyph,
              attrs: {
                "aria-label": tip,
                "data-hm-tip": tip,
                "data-ut-title": `${dayLbl} ${s} 에이전트 활동`,
                "data-ut-val": count,
                "data-ut-body": bodyTxt,
                "data-ut-meta": hasActivity ? "클릭하여 해당 시간대 스윔레인·로그 필터" : (lv === 0 ? "측정됨 · 기록 0건" : "미수집 (0건 대체 금지)"),
                "data-ut-tone": hmTone
              },
              onClick: (ev) => {
                hmGrid.querySelectorAll(".ag-hm-btn").forEach((c) => c.classList.remove("is-selected"));
                ev.currentTarget.classList.add("is-selected");
                const tipEl = document.getElementById("actHeatmapTip");
                if (tipEl) tipEl.textContent = tip;
                if (hasActivity) {
                  if (isFilteredSlot) {
                    actState.hmSlotFilter = null;
                    showLocalToast("시간대 필터를 해제했습니다.");
                  } else {
                    actState.hmSlotFilter = {
                      di,
                      si,
                      label: `${dayLbl} ${s}`,
                      fromMs: slotWindow.fromMs,
                      toMs: slotWindow.toMs,
                      count: liveMode ? Number(actState.liveHeatmap[di][si]) || 0 : null
                    };
                    showLocalToast(`${dayLbl} ${s} 구간 작업으로 필터링했습니다.`);
                  }
                  renderActivityPanel();
                  reloadActivityRecords();
                }
              }
            });
            frag.appendChild(cellBtn);
          });
        });
        hmGrid.replaceChildren(frag);

        const tipEl = document.getElementById("actHeatmapTip");
        if (tipEl) {
          if (liveMode) {
            if (hasLiveHm) {
              let activeSlots = 0;
              let slotSum = 0;
              actState.liveHeatmap.forEach((row) => row.forEach((v) => { if (v > 0) { activeSlots += 1; slotSum += v; } }));
              tipEl.textContent = `운영 이력 실측 (${tzLabel}): 활성 시간대 ${activeSlots} / 84 슬롯 · 총 ${slotSum.toLocaleString()}건: 셀을 클릭해 시간대 상세를 확인하세요.`;
            } else {
              tipEl.textContent = "Live · 미측정: 수집된 활동 히트맵 데이터가 없습니다 (예제 히트맵 미표시 · 0건 대체 금지).";
            }
          } else {
            tipEl.textContent = "Sample 모드: 시간대 셀을 클릭하면 표본 구간의 활성 에이전트와 처리 건수를 확인할 수 있습니다.";
          }
        }
      }

      const viewStatusEl = document.getElementById("actViewStatus");
      if (viewStatusEl) {
        const viewLabels = {
          swimlane: measured ? `${filteredTrajs.length}건` : "미측정",
          livelog: measured
            ? `로그 ${liveMode ? actCoverageText(actCurrentCoverage()) : `${TRAJECTORIES.reduce((acc, tr) => acc + tr.steps.length, 0)}건`}`
            : "미측정",
          heatmap: (() => {
            if (liveMode) {
              if (!actState.heatmapMeasured || !Array.isArray(actState.liveHeatmap)) return "히트맵 미측정";
              let activeSlots = 0;
              actState.liveHeatmap.forEach((row) => row.forEach((v) => { if (v > 0) activeSlots += 1; }));
              return `${activeSlots} / 84 활성 슬롯`;
            }
            return "Sample 84 슬롯";
          })()
        };
        setBadgeTextSafe(viewStatusEl, measured ? "live" : "neutral", viewLabels[actState.view] || "확인 중");
      }
      applyDomainI18nSync(document.querySelector('[data-panel-id="agent-activity"]'));
    }

    document.querySelectorAll("[data-act-view]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const nextView = btn.getAttribute("data-act-view") || "swimlane";
        const wasSame = actState.view === nextView;
        actState.view = nextView;
        if (nextView === "deliberations") {
          syncDelibUrl(delibState.selectedId, { push: !wasSame });
        } else {
          syncAgentUrlParams(
            {
              view: nextView === "swimlane" ? null : nextView,
              tab: null,
              delib: null,
              dtab: null,
              cad: null,
              calib: null,
              dq: null
            },
            { pathname: "/agents/agent-activity", push: !wasSame }
          );
        }
        renderActivityPanel();
        const paneMap = {
          swimlane: document.getElementById("actPaneSwimlane"),
          livelog: document.getElementById("actPaneLiveLog"),
          heatmap: document.getElementById("actPaneHeatmap"),
          deliberations: document.getElementById("actPaneDeliberations")
        };
        const activePane = paneMap[nextView];
        if (activePane) {
          activePane.setAttribute("data-view-activated-at", String(Date.now()));
          Shimmer.border(activePane, 900);
        }
        const labelMap = {
          swimlane: "스윔레인 타임라인",
          livelog: "실시간 로그",
          heatmap: "활동 히트맵",
          deliberations: "에이전트 토론"
        };
        if (nextView === "deliberations" && typeof fetchDeliberationsOverview === "function") {
          fetchDeliberationsOverview(wasSame, { silent: delibState.loaded });
        }
        if (wasSame && nextView === "swimlane" && window.fdaiV1Live && isLiveModeNow() && typeof probeActivityWithFilters === "function") {
          probeActivityWithFilters();
        }
        const viewStatusEl = document.getElementById("actViewStatus");
        if (viewStatusEl) {
          if (wasSame) {
            const ts = H.localClock(Date.now());
            setBadgeTextSafe(viewStatusEl, "live", `보기: ${labelMap[nextView] || nextView} · 동기화 ${ts}`);
          }
          Shimmer.bg(viewStatusEl, 900);
        }
        showLocalToast(`${labelMap[nextView] || nextView} 보기를 표시합니다.`);
      });
    });
    document.querySelectorAll("[data-act-quick]").forEach((btn) => {
      btn.addEventListener("click", () => {
        actState.quickFilter = btn.getAttribute("data-act-quick") || "all";
        actState.visibleLimit = 20;
        syncActQuickChips();
        renderActivityPanel();
        if (typeof syncAllFilterResetChips === "function") syncAllFilterResetChips();
      });
    });
    document.querySelectorAll("[data-act-step-mode]").forEach((btn) => {
      btn.addEventListener("click", () => {
        actState.stepMode = btn.getAttribute("data-act-step-mode") || "all";
        actState.visibleLimit = 20;
        document.querySelectorAll("[data-act-step-mode]").forEach((b) => {
          const on = b === btn;
          b.classList.toggle("is-active", on);
          b.setAttribute("aria-pressed", String(on));
        });
        renderActivityPanel();
      });
    });
    document.getElementById("actHeatmapFilterChip")?.addEventListener("click", () => {
      actState.hmSlotFilter = null;
      actState.visibleLimit = 20;
      renderActivityPanel();
      reloadActivityRecords();
    });
    document.getElementById("actOpenStepDetailBtn")?.addEventListener("click", (ev) => {
      openDomainInspector("actPayloadInspector", ev.currentTarget);
    });
    document.getElementById("actStepsExpandAllBtn")?.addEventListener("click", () => {
      const cur = TRAJECTORIES.find((tr) => tr.id === actState.selectedCorr);
      if (!cur) return;
      actState.openSteps = new Set(cur.steps.map((s) => s.id));
      actState.openStepsForCorr = cur.id;
      renderActivityPanel();
    });
    document.getElementById("actStepsCollapseAllBtn")?.addEventListener("click", () => {
      const cur = TRAJECTORIES.find((tr) => tr.id === actState.selectedCorr);
      if (!cur) return;
      actState.openSteps = new Set();
      actState.openStepsForCorr = cur.id;
      renderActivityPanel();
    });
    document.getElementById("actAgentSelect")?.addEventListener("change", (e) => {
      actState.agent = e.target.value || "all";
      syncAgentUrlParams({ agent: actState.agent });
      actState.visibleLimit = 20;
      actState.logVisibleLimit = 40;
      Shimmer.bg(document.getElementById("actViewStatus"), 850);
      if (window.fdaiV1Live && isLiveModeNow() && typeof probeActivityWithFilters === "function") {
        probeActivityWithFilters();
      } else {
        renderActivityPanel();
      }
    });
    document.getElementById("actStatusSelect")?.addEventListener("change", (e) => {
      actState.status = e.target.value || "all";
      syncAgentUrlParams({ status: actState.status === "all" ? null : actState.status });
      actState.visibleLimit = 20;
      actState.logVisibleLimit = 40;
      renderActivityPanel();
    });
    document.getElementById("actCopyCorrBtn")?.addEventListener("click", (e) => {
      const btn = e.currentTarget;
      const cid = (btn && btn.dataset && btn.dataset.corrId) || actState.selectedCorr || "";
      if (!cid) return;
      copyText(cid, "추적 ID", btn);
    });
    document.getElementById("actTrajExportCsvBtn")?.addEventListener("click", (ev) => {
      const list = actState.lastRenderedTrajs || TRAJECTORIES || [];
      const rows = list.map((tr) => {
        const meta = computeTrajectoryMetrics(tr);
        return [
          tr.id || "",
          cleanTrajectoryTitle(tr),
          tr.status || "",
          (meta.agents || []).join(" -> "),
          String((tr.steps && tr.steps.length) || 0),
          meta.started || ""
        ];
      });
      exportCsvSafe("fdai-agent-trajectories.csv", ["추적 ID", "작업 흐름", "상태", "참여 에이전트", "단계 수", "시작 시각"], rows);
      flashButtonFeedback(ev.currentTarget, "내보냄 ✓", 1800);
      showLocalToast(`에이전트 작업 흐름 ${rows.length}건을 CSV로 내보냈습니다.`);
    });
    document.getElementById("actTrajExportJsonlBtn")?.addEventListener("click", (ev) => {
      const list = (actState.lastRenderedTrajs || TRAJECTORIES || []).map((tr) => {
        const meta = computeTrajectoryMetrics(tr);
        return {
          trace_id: tr.id || "",
          title: cleanTrajectoryTitle(tr),
          status: tr.status || "",
          agents: meta.agents || [],
          steps: (tr.steps && tr.steps.length) || 0,
          started: meta.started || ""
        };
      });
      exportJsonlSafe("fdai-agent-trajectories.jsonl", list);
      pushAgentsActivity("activity.export.jsonl", `${list.length}건`);
      flashButtonFeedback(ev.currentTarget, "내보냄 ✓", 1800);
      showLocalToast(`에이전트 작업 흐름 ${list.length}건을 JSONL로 내보냈습니다.`);
    });
    document.getElementById("actChecklistBtn")?.addEventListener("click", (ev) => {
      const cur = (TRAJECTORIES || []).find((t) => t.id === actState.selectedCorr) || (actState.lastRenderedTrajs && actState.lastRenderedTrajs[0]) || null;
      if (!cur) {
        showLocalToast("체크리스트에 추가할 작업 흐름이 선택되지 않았습니다.");
        return;
      }
      const meta = computeTrajectoryMetrics(cur);
      const durText = typeof cur.totalMs === "number" ? fmtAgentsDurMs(cur.totalMs) : (cur.durationLabel || "-");
      addAgentsChecklistItem(
        `[작업 이력] ${cleanTrajectoryTitle(cur)} 점검`,
        `추적 ID: ${cur.id} · 상태: ${cur.status || "-"} · 소요: ${durText} · 참여: ${(meta.agents || []).join(" → ")}`,
        ev.currentTarget
      );
    });
    document.getElementById("actCorrSelect")?.addEventListener("change", (e) => {
      actState.corrFilter = e.target.value || "all";
      syncAgentUrlParams({ corr: actState.corrFilter });
      actState.visibleLimit = 20;
      if (actState.corrFilter !== "all") {
        actState.selectedCorr = actState.corrFilter;
        Sel.syncIfActive("agent-activity", actState.corrFilter);
      }
      Shimmer.bg(document.getElementById("actViewStatus"), 850);
      if (window.fdaiV1Live && isLiveModeNow() && typeof probeActivityWithFilters === "function") {
        probeActivityWithFilters();
      } else {
        renderActivityPanel();
      }
    });
    const actSearch = document.getElementById("actSearchInput");
    const actClear = document.getElementById("actSearchClear");
    const debouncedActSearch = debounce(() => { syncAgentUrlParams({ q: actState.q.trim() }); renderActivityPanel(); }, 220);
    actSearch?.addEventListener("input", () => {
      actState.q = actSearch.value;
      actState.visibleLimit = 12;
      actState.logVisibleLimit = 40;
      if (actClear) actClear.hidden = !actState.q;
      debouncedActSearch();
    });
    actClear?.addEventListener("click", () => {
      if (actSearch) { actSearch.value = ""; actState.q = ""; actClear.hidden = true; actSearch.focus(); }
      syncAgentUrlParams({ q: null });
      renderActivityPanel();
    });
    document.querySelectorAll("[data-log-lane]").forEach((btn) => {
      btn.addEventListener("click", () => {
        actState.logLane = btn.getAttribute("data-log-lane") || "all";
        syncAgentUrlParams({ lane: actState.logLane });
        document.querySelectorAll("[data-log-lane]").forEach((b) => {
          const on = b === btn;
          b.classList.toggle("is-active", on);
          b.setAttribute("aria-pressed", String(on));
        });
        renderActivityPanel();
        Shimmer.border(document.getElementById("actPaneLiveLog"), 850);
      });
    });
    document.getElementById("actIncludeScansBtn")?.addEventListener("click", (e) => {
      actState.includeScans = !actState.includeScans;
      e.currentTarget.classList.toggle("is-active", actState.includeScans);
      e.currentTarget.setAttribute("aria-pressed", String(actState.includeScans));
      renderActivityPanel();
      Shimmer.border(document.getElementById("actPaneLiveLog"), 750);
    });
    document.getElementById("actLogPauseBtn")?.addEventListener("click", (e) => {
      actState.logPaused = !actState.logPaused;
      e.currentTarget.setAttribute("aria-pressed", String(actState.logPaused));
      e.currentTarget.textContent = actState.logPaused ? "스트림 재개" : "스트림 일시정지";
      syncStreamingContainers(Boolean(agentsSse) || isLiveModeNow());
      showLocalToast(actState.logPaused ? "실시간 로그 스크롤을 일시정지했습니다." : "실시간 로그 스트림을 재개했습니다.");
    });

