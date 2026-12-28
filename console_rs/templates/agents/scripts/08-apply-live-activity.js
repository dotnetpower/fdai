    function applyLiveActivity(payload, opts) {
      const fromPulse = Boolean(opts && opts.fromPulse);
      const data = payload && payload.data;
      const rawItems = data && typeof data === "object"
        ? (Array.isArray(data.items) ? data.items : (Array.isArray(data.events) ? data.events : null))
        : null;
      if (!rawItems) {
        applyNotMeasuredPanel("agent-activity", "activity_payload_missing");
        return;
      }
      const nextSig = `${data.total_matching || rawItems.length}|${rawItems.length}|${rawItems.slice(0, 6).map((x) => `${x.seq || x.id || ""}:${x.timestamp || ""}`).join(",")}`;
      if (fromPulse && panelLastDataSig.get("agent-activity") === nextSig) return;
      panelLastDataSig.set("agent-activity", nextSig);

      actState.lastPayload = payload;
      const have = new Set(rawItems.map((r) => String(r.correlation_id || "")));
      const items = [...rawItems, ...(actState.linkedItems || []).filter((r) => !have.has(String(r.correlation_id || "")))];
      const tzLabel = getLocalTzLabel();
      const rawGroups = new Map();
      items.forEach((item, idx) => {
        const cid = item.correlation_id && String(item.correlation_id).trim()
          ? String(item.correlation_id).trim()
          : `audit-seq-${item.seq || idx}`;
        if (!rawGroups.has(cid)) rawGroups.set(cid, []);
        rawGroups.get(cid).push(item);
      });

      const CYCLE_SPLIT_GAP_MS = 20000;
      const groups = new Map();
      for (const [rawCid, rawRows] of rawGroups.entries()) {
        const sortedRaw = [...rawRows].sort((a, b) => {
          const ta = parseEventEpochMs(a);
          const tb = parseEventEpochMs(b);
          if (ta != null && tb != null && ta !== tb) return ta - tb;
          const seqDiff = Number(a.seq || 0) - Number(b.seq || 0);
          if (seqDiff !== 0) return seqDiff;
          return String(a.event_id || a.id || a.action_kind || "").localeCompare(String(b.event_id || b.id || b.action_kind || ""));
        });
        const isDailySynthetic = /:\d{4}-\d{2}-\d{2}$/.test(rawCid) || rawCid === "live";
        if (!isDailySynthetic || sortedRaw.length <= 1) {
          groups.set(rawCid, { baseCid: rawCid, rows: sortedRaw });
          continue;
        }
        const bursts = [];
        let curBurst = [];
        let prevMs = null;
        sortedRaw.forEach((row) => {
          const ms = parseEventEpochMs(row);
          if (curBurst.length > 0 && ms != null && prevMs != null && (ms - prevMs) >= CYCLE_SPLIT_GAP_MS) {
            bursts.push(curBurst);
            curBurst = [];
          }
          curBurst.push(row);
          if (ms != null) prevMs = ms;
        });
        if (curBurst.length) bursts.push(curBurst);
        if (bursts.length <= 1) {
          groups.set(rawCid, { baseCid: rawCid, rows: sortedRaw });
        } else {
          bursts.forEach((bRows, bIdx) => {
            const firstMs = parseEventEpochMs(bRows[0]);
            const clkTag = firstMs != null ? H.localClock(firstMs) : `c${bIdx + 1}`;
            const cycleCid = `${rawCid}@${clkTag}`;
            groups.set(cycleCid, { baseCid: rawCid, rows: bRows });
          });
        }
      }

      const nextTrajs = [];
      for (const [cid, groupEntry] of groups.entries()) {
        const baseCid = groupEntry.baseCid || cid;
        const rows = groupEntry.rows || [];
        const ordered = rows;
        const stepCount = ordered.length;
        const tsValues = ordered.map((r) => parseEventEpochMs(r)).filter((v) => v != null);
        const minTs = tsValues.length ? Math.min(...tsValues) : null;
        const maxTs = tsValues.length ? Math.max(...tsValues) : null;
        const spanMs = (minTs != null && maxTs != null) ? Math.max(0, maxTs - minTs) : 0;

        const axisLabels = minTs == null
          ? ["시각 미측정", "", "", "", ""]
          : spanMs === 0
            ? [H.localClock(minTs), "", `동일 시각 기록 (${tzLabel})`, "", H.localClock(maxTs)]
            : [0, 0.25, 0.5, 0.75, 1].map((frac, idx) => {
                const tickMs = minTs + Math.round(spanMs * frac);
                const clk = H.localClock(tickMs);
                return idx === 4 ? `${clk} (+${formatElapsedMs(spanMs)})` : clk;
              });

        const durationLabel = minTs == null
          ? "시각 미측정"
          : spanMs === 0
            ? `${H.localClock(maxTs)} · 단일 시점`
            : `${formatElapsedMs(spanMs)} · ${H.localClock(maxTs)}`;

        const steps = ordered.map((r, sIdx) => {
          const agName = AGENT_MAP[r.canonical_agent] ? r.canonical_agent : NO_AGENT;
          const stepMs = parseEventEpochMs(r);
          const prevStepMs = sIdx > 0 ? parseEventEpochMs(ordered[sIdx - 1]) : null;
          const elapsedMs = (stepMs != null && minTs != null) ? Math.max(0, stepMs - minTs) : null;
          const stepDeltaMs = sIdx === 0 ? 0 : (stepMs != null && prevStepMs != null ? Math.max(0, stepMs - prevStepMs) : null);
          const left = stepCount <= 1 ? 4 : Math.min(82, Math.round((sIdx / Math.max(1, stepCount - 1)) * 78) + 2);
          const width = Math.max(14, Math.min(28, Math.round(76 / Math.max(1, stepCount))));
          const lane = ["Huginn", "Heimdall", "Freyr", "Njord", "Muninn"].includes(agName)
            ? "ingest"
            : ["Forseti", "Var", "Mimir", "Odin", "Norns"].includes(agName)
              ? "judge"
              : "audit";

          const rawAction = r.action_kind || "audit.record";
          const copy = H.composeIncidentCopy({
            agent: agName,
            actor: r.actor || agName,
            action_kind: rawAction,
            target: r.target || "",
            target_resource_name: r.target_resource_name || "",
            target_resource_ref: r.target_resource_ref || "",
            rule_id: r.rule_id || "",
            remediation_action: r.remediation_action || "",
            severity: r.severity || "",
            mode: r.mode || "shadow"
          });
          const view = describeWork(r);
          const tierRaw = r.tier ? String(r.tier).toUpperCase() : "";
          const tierKo = r.tier ? `${String(r.tier).toUpperCase()} 판단` : copy.modeShort;
          const rawReason = r.reason || (() => {
            const m = String(r.summary || "").match(/\(([a-z0-9_:-]+)\)\s*$/i);
            return m ? m[1] : "";
          })();
          const summaryText = view.summary.join(" ");
          const stableStepId = (r.event_id && String(r.event_id).trim())
            || (r.id && String(r.id).trim())
            || `seq-${r.seq || 0}-${stepMs || 0}-${sIdx}`;
          const stepDeltaLabel = sIdx === 0
            ? (stepCount > 1 ? T("시작", "Start") : "")
            : (stepDeltaMs > 0 ? T(`${durationText(stepDeltaMs)} 뒤`, `${durationText(stepDeltaMs)} later`) : "");
          return {
            id: stableStepId,
            raw: r,
            view,
            stepNo: sIdx + 1,
            seq: r.seq != null ? r.seq : null,
            agent: agName,
            rawActor: r.actor || "",
            lane,
            left,
            width,
            time: stepMs != null ? H.timestamp(stepMs) : (r.created_at ? H.timestamp(r.created_at) : "-"),
            offset: elapsedMs ? durationText(elapsedMs) : "",
            stepDeltaLabel,
                        dur: r.mode || "shadow",
            durationMs: r.duration_ms != null ? Number(r.duration_ms) : null,
            modeLabel: H.mode(r.mode || "shadow"),
            modeShortLabel: copy.modeShort,
            topic: rawAction,
            actionLabel: copy.actionKo,
            headline: copy.headline,
            ruleLabel: copy.ruleKo,
            rawRuleId: r.rule_id || "",
            remediationLabel: copy.remedKo,
            rawRemediation: r.remediation_action || "",
            severityLabel: copy.sevKo,
            incidentNumber: r.incident_number || "",
            tier: tierRaw,
            tierLabel: tierKo,
            outcome: r.outcome || "",
            decision: r.decision || "",
            reason: rawReason,
            eventId: r.event_id || "",
            explicitSummary: summaryText,
            inputs: Array.isArray(r.inputs) ? r.inputs : [],
            outputs: Array.isArray(r.outputs) ? r.outputs : [],
            conversation: Array.isArray(r.conversation) ? r.conversation : [],
            entryFields: Array.isArray(r.entry_fields) ? r.entry_fields : [],
            result: view.title,
            tone: view.check ? "sre" : "live",
            target: r.target_resource_ref || r.target || "",
            targetRef: r.target_resource_ref || r.target || "",
            targetLabel: view.target.name,
            summary: summaryText,
            humanSummary: summaryText,
            hash: r.entry_hash || "",
            payload: {
              seq: r.seq,
              correlation_id: r.correlation_id || null,
              actor: r.actor,
              canonical_agent: agName,
              action_kind: r.action_kind,
              mode: r.mode,
              target_resource_name: r.target_resource_name || null,
              rule_id: r.rule_id || null,
              remediation_action: r.remediation_action || null,
              severity: r.severity || null,
              incident_number: r.incident_number || null,
              stage: r.stage || null,
              reason: r.reason || null,
              source: r.source || null,
              created_at_utc: r.created_at || null,
              created_at_ms: stepMs
            }
          };
        });

        const richestStep = steps.find((s) => s.targetLabel || s.ruleLabel || s.remediationLabel) || steps[steps.length - 1];
        const cidLow = cid.toLowerCase();
        const provisionalTraj = { id: cid, steps };
        const batchFlag = isBatchTrajectory(provisionalTraj);
        const checks = openChecks(steps);
        const waiting = checks.some((s) => s.view.waits);
        const first = richestStep ? richestStep.view : null;
        const uniq = (list) => [...new Set(list.filter(Boolean))];
        const shortList = (list) => (list.length > 3 ? `${list.slice(0, 3).join(", ")} ${T(`외 ${list.length - 3}`, `and ${list.length - 3} more`)}` : list.join(", "));
        const kindNames = uniq(steps.map((s) => s.view.title));
        const targetNames = uniq(steps.map((s) => s.view.target.name));
        let trajHeadline = first ? [first.target.name, first.title].filter(Boolean).join(" · ") : T("운영 기록", "Record");
        let trajSubtitle = first ? (first.summary[0] || "") : "";
        const partial = steps.some((s) => /^(partial|unavailable|failed)$/i.test(String(s.raw.stage || "")));
        if (batchFlag) {
          const bSum = summarizeBatchTrajectory(provisionalTraj);
          const found = steps.filter((s) => s.view.rule).length;
          const area = targetNames.length ? T(`자산 ${targetNames.length}개`, `${targetNames.length} resources`) : "";
          if (found) {
            trajHeadline = T("자동 규칙 점검", "Automatic rule check");
            trajSubtitle = [T(`규칙 ${bSum.groups.length}개에서 ${found.toLocaleString()}건을 찾았습니다`, `${found.toLocaleString()} findings from ${bSum.groups.length} rules`), area].filter(Boolean).join(" · ");
          } else if (kindNames.length === 1) {
            trajHeadline = kindNames[0];
            trajSubtitle = [countText(stepCount), area].filter(Boolean).join(" · ");
          } else {
            trajHeadline = T(`${richestStep ? richestStep.agent : "에이전트"} 묶음 작업`, `Batch work of ${richestStep ? richestStep.agent : "an agent"}`);
            trajSubtitle = [shortList(kindNames), area].filter(Boolean).join(" · ");
          }
        } else if (cidLow.startsWith("observation-campaign:")) {
          trajHeadline = stepCount > 1 ? T("정기 점검", "Regular check") : (first ? first.title : T("정기 점검", "Regular check"));
          trajSubtitle = [stepCount > 1 ? shortList(kindNames) : (first ? first.summary.join(" ") : ""),
            partial && stepCount > 1 ? T("일부 대상은 확인하지 못했습니다", "some targets could not be checked") : ""].filter(Boolean).join(" · ");
        } else if (cidLow.startsWith("console-settings:")) {
          trajHeadline = T("콘솔 설정 변경", "Console settings change");
        }
        const worst = checks.map((s) => s.view.severity).find((v) => v && v.tone === "critical") || (checks.find((s) => s.view.severity) || { view: {} }).view.severity;
        const trajStatus = waiting ? T("승인 대기", "Waiting for approval")
          : checks.length ? (worst ? T(`${worst.text} ${checks.length}건`, `${worst.text}: ${checks.length}`) : T(`확인할 것 ${checks.length}건`, `${checks.length} to check`))
            : partial ? T("일부만 확인", "Partly checked") : T("기록됨", "Recorded");
        const statusTone = waiting ? "human" : checks.length ? (worst && worst.tone === "critical" ? "critical" : "sre") : "neutral";
        const latestWhenKo = maxTs != null ? H.timestamp(maxTs) : "";
        const corrLabel = richestStep && richestStep.incidentNumber
          ? `${richestStep.incidentNumber} · ${latestWhenKo}`
          : latestWhenKo;

        const phaseCounts = {
          intake: 0,
          evidence: 0,
          judgment: 0,
          approval: 0,
          execution: 0,
          outcome: 0
        };
        steps.forEach((s) => {
          const cidStep = stepCategoryInfo(s).id;
          if (cidStep === "intake") phaseCounts.intake += 1;
          else if (cidStep === "evidence") phaseCounts.evidence += 1;
          else if (cidStep === "decision" || cidStep === "risk") phaseCounts.judgment += 1;
          else if (cidStep === "approval") phaseCounts.approval += 1;
          else if ((cidStep === "recovery" || cidStep === "activity") && s.dur === "enforce") phaseCounts.execution += 1;
          else phaseCounts.outcome += 1;
        });

        nextTrajs.push({
          id: cid,
          baseCorrelationId: baseCid,
          displayLabel: corrLabel,
          baseTitle: trajHeadline,
          subtitle: trajSubtitle,
          isBatch: batchFlag,
          title: trajHeadline,
          status: trajStatus,
          tone: statusTone,
          totalMs: spanMs,
          endMs: maxTs || 0,
          durationLabel,
          axisLabels,
          phases: [
            [T("모으기", "Collect"), phaseCounts.intake], [T("분석", "Analyze"), phaseCounts.evidence], [T("판단", "Decide"), phaseCounts.judgment],
            [T("승인", "Approve"), phaseCounts.approval], [T("실행", "Act"), phaseCounts.execution], [T("기록", "Record"), phaseCounts.outcome]
          ].map(([label, n], i) => ({ label, state: n > 0 ? (i === 3 && waiting ? "attention" : "done") : "pending", note: n > 0 ? countText(n) : "" })),
          steps
        });
      }

      // Sort newest trajectories first so latest real operational activity always leads
      nextTrajs.sort((a, b) => {
        const timeDiff = (b.endMs || 0) - (a.endMs || 0);
        if (Math.abs(timeDiff) > 60000) return timeDiff;
        const stepDiff = (b.steps ? b.steps.length : 0) - (a.steps ? a.steps.length : 0);
        if (stepDiff !== 0) return stepDiff;
        return timeDiff;
      });

      actState.returnedRecordCount = rawItems.length;
      actState.totalRecordCount = Number(data.total_matching) || items.length;
      actState.week7dCount = data.total_7d_matching != null ? Number(data.total_7d_matching) : null;
      actState.recordMax = Number(data.list_max) || items.length;
      actState.firstRecordMs = Number(data.first_record_at_ms) || null;
      actState.uncorrelatedCount = Number(data.uncorrelated_count != null ? data.uncorrelated_count : items.filter((x) => !x.correlation_id).length);

      const prevSelected = actState.selectedCorr;
      const prevStep = actState.selectedStepId;
      TRAJECTORIES.splice(0, TRAJECTORIES.length, ...nextTrajs);
      actState.activityMeasured = true;
      if (prevSelected && TRAJECTORIES.some((tr) => tr.id === prevSelected)) {
        actState.selectedCorr = prevSelected;
        const foundPrev = TRAJECTORIES.find((tr) => tr.id === prevSelected);
        if (foundPrev && prevStep && foundPrev.steps.some((s) => s.id === prevStep)) {
          actState.selectedStepId = prevStep;
        } else if (foundPrev && foundPrev.steps[0]) {
          actState.selectedStepId = foundPrev.steps[0].id;
        }
      } else {
        const firstCorr = TRAJECTORIES.find((tr) => !String(tr.id || "").startsWith("audit-seq-")) || TRAJECTORIES[0];
        actState.selectedCorr = firstCorr ? firstCorr.id : "";
        actState.selectedStepId = (firstCorr && firstCorr.steps[0]) ? firstCorr.steps[0].id : "";
      }

      const hmRes = buildLiveHeatmap(data);
      if (hmRes) {
        actState.liveHeatmap = hmRes.grid;
        actState.liveHeatmapTz = hmRes.tz;
        actState.heatmapMeasured = true;
      } else {
        actState.liveHeatmap = null;
        actState.liveHeatmapTz = null;
        actState.heatmapMeasured = false;
      }

      if (data.inventory_telemetry && typeof ingestObserverTelemetry === "function") {
        ingestObserverTelemetry(data.inventory_telemetry, { pulse: false });
      }
      const totalMatching = Number(data.total_matching || items.length);
      const actBadge = document.getElementById("actLiveBadge");
      setBadgeTextSafe(
        actBadge,
        totalMatching > 0 ? "live" : "neutral",
        totalMatching > 0
          ? T(`전체 기록 ${totalMatching.toLocaleString()}건`, `${totalMatching.toLocaleString()} records in all`)
          : T("기록 없음", "No records")
      );
      renderActivityPanel();
      if (!fromPulse) {
        tryResolvePendingDeepLink("agent-activity", opts);
      }
    }

    const linkedWorkTried = new Set();
    /** Loads the work an address names when it is older than the loaded records. */
    async function loadLinkedWork(correlationId, rawItem) {
      const live = window.fdaiV1Live;
      if (!correlationId || linkedWorkTried.has(rawItem) || !live || typeof live.fetchJson !== "function") return;
      linkedWorkTried.add(rawItem);
      let rows = [];
      if (!/^audit-seq-/i.test(correlationId)) {
        try {
          const res = await live.fetchJson(`/api/v1/agents/activity?limit=360&correlation_id=${encodeURIComponent(correlationId)}`);
          rows = res.ok && res.data && res.data.data && Array.isArray(res.data.data.items) ? res.data.data.items : [];
        } catch (_e) { window.__fdaiReportDiag?.("agents", _e); }
      }
      if (Sel.get() !== rawItem || activePanelId() !== "agent-activity") return;
      if (rows.length && actState.lastPayload) {
        actState.linkedItems = rows;
        panelLastDataSig.delete("agent-activity");
        applyLiveActivity(actState.lastPayload, {});
        if (TRAJECTORIES.some((tr) => tr.steps.some((s) => s.raw === rows[0]))) return;
      }
      showLocalToast(T("주소에 있는 작업 기록을 찾지 못했습니다.", "The work named in the address was not found."));
    }

    let activityReqSeq = 0;
    let activityAbortCtrl = null;
    async function probeActivityWithFilters(opts) {
      const live = window.fdaiV1Live;
      if (!live || typeof live.fetchJson !== "function") return;
      const fromPulse = Boolean(opts && opts.fromPulse);
      if (fromPulse && isInteractiveOverlayOrInputBusy()) return;
      if (activityAbortCtrl) {
        try { activityAbortCtrl.abort(); } catch (_e) { window.__fdaiReportDiag?.("agents", _e); }
      }
      const ctrl = typeof AbortController === "function" ? new AbortController() : null;
      activityAbortCtrl = ctrl;
      const mySeq = ++activityReqSeq;
      const myHydrate = liveHydrateSeq;
      const params = new URLSearchParams({ limit: String(actState.fetchLimit || 120) });
      if (actState.hmSlotFilter && actState.hmSlotFilter.fromMs) {
        params.set("from_ms", String(actState.hmSlotFilter.fromMs));
        params.set("to_ms", String(actState.hmSlotFilter.toMs));
      }
      if (actState.agent && actState.agent !== "all") params.set("agent", actState.agent);
      if (actState.corrFilter && actState.corrFilter !== "all" && !actState.corrFilter.startsWith("audit-seq-")) {
        params.set("correlation_id", actState.corrFilter);
      }
      const res = await (async () => {
        if (!fromPulse) setPanelBusy("agent-activity", true);
        try {
          return await live.fetchJson(
            `/api/v1/agents/activity?${params.toString()}`,
            ctrl ? { signal: ctrl.signal } : undefined
          );
        } catch (_err) {
          return { ok: false, status: 0, data: { reason: "network_unreachable" } };
        } finally {
          if (!fromPulse) setPanelBusy("agent-activity", false);
        }
      })();
      if ((ctrl && ctrl.signal.aborted) || mySeq !== activityReqSeq || myHydrate !== liveHydrateSeq) return;
      if (fromPulse && isInteractiveOverlayOrInputBusy()) return;
      panelLastFetchedAt.set("agent-activity", Date.now());
      const ms = res.ok && res.data && (res.data.measurement_status || res.data.measurement_state);
      panelMeasurementState["agent-activity"] = ms || "not-measured";
      if (ms === "measured") {
        delete panelLastError["agent-activity"];
        applyLiveActivity(res.data, opts);
        if (!fromPulse) shimmerActivitySurface(Boolean(opts && opts.shimmerDelta));
      } else {
        applyNotMeasuredPanel("agent-activity", (res.data && res.data.reason) || (res.ok ? "not-measured" : `http_${res.status}`));
      }
    }

    function applyLiveSkills(payload, opts) {
      const fromPulse = Boolean(opts && opts.fromPulse);
      const data = payload && payload.data;
      if (!data || typeof data !== "object") {
        applyNotMeasuredPanel("skills", "skills_payload_missing");
        return;
      }
      const workflows = Array.isArray(data.workflows) ? data.workflows : [];
      const actionTypes = Array.isArray(data.action_types) ? data.action_types : [];
      const genericSkills = Array.isArray(data.skills)
        ? data.skills
        : (Array.isArray(data.items) ? data.items : []);
      const nextSig = `${workflows.length}|${actionTypes.length}|${genericSkills.length}`;
      if (fromPulse && panelLastDataSig.get("skills") === nextSig) return;
      panelLastDataSig.set("skills", nextSig);
      const mapped = [];

      workflows.forEach((wf) => {
        const lc = String(wf.lifecycle || "shadow").toLowerCase();
        const status = lc === "disabled" || lc === "retired" ? "disabled" : "eligible";
        const resolved = wf.resolved_action_versions && typeof wf.resolved_action_versions === "object"
          ? wf.resolved_action_versions
          : {};
        const reqTools = Object.keys(resolved);
        const rawName = String(wf.workflow_name || wf.definition_id || "워크플로");
        const koWf = H.workflowKo(rawName, lc);
        mapped.push({
          id: `workflow:${wf.workflow_name || wf.definition_id}`,
          kind: "workflow",
          displayTitle: koWf.title,
          categoryLabel: "자동화 워크플로",
          version: wf.workflow_version || "1.0.0",
          publisher: `workflow.${wf.origin || "upstream"}`,
          status,
          statusLabel: status === "disabled" ? "비활성" : "사용 가능",
          tone: status === "disabled" ? "neutral" : "live",
          summary: cleanParens(koWf.summary),
          allowedAgents: inferSkillAgents(wf.workflow_name),
          requiredTools: reqTools.length ? reqTools : ["event_bus_contract"],
          missingTools: [],
          sha256: wf.definition_hash || "postgres-direct",
          schema: {
            definition_id: wf.definition_id,
            visibility: wf.visibility,
            lifecycle: lc,
            resolved_action_versions: resolved
          },
          rules: [wf.definition_id || wf.workflow_name, `lifecycle:${lc}`]
        });
      });

      actionTypes.forEach((at) => {
        const irreversible = Boolean(at.irreversible);
        const status = irreversible ? "blocked" : "eligible";
        const rawName = String(at.name || "action-type");
        const catKo = H.category(at.category || "core");
        const koAt = H.actionTypeKo(rawName, at.category, at.description);
        mapped.push({
          id: rawName,
          kind: "action_type",
          displayTitle: koAt.title,
          categoryLabel: catKo,
          version: String(at.default_mode || "shadow"),
          publisher: `action-type.${at.category || "core"}`,
          status,
          statusLabel: irreversible ? "검토 필요" : "사용 가능",
          tone: irreversible ? "sre" : "live",
          summary: cleanParens(koAt.summary),
          allowedAgents: inferSkillAgents(`${at.category || ""} ${at.name || ""}`),
          requiredTools: [String(at.execution_path || "event_bus"), `rollback:${at.rollback_contract || "required"}`],
          operation: at.operation || "update",
          irreversible,
          missingTools: irreversible ? ["소유자 명시적 승인 필수 (비가역 작업)"] : [],
          sha256: String(data.action_types_revision || "state-kv-projection"),
          schema: {
            category: at.category,
            operation: at.operation,
            env_scope: at.env_scope,
            hil_tiers: at.hil_tiers || [],
            default_mode: at.default_mode,
            irreversible,
            original_description: at.description || ""
          },
          rules: [`op:${at.operation || "read"}`, `path:${at.execution_path || "event_bus"}`]
        });
      });

      if (mapped.length === 0 && genericSkills.length > 0) {
        genericSkills.forEach((sk) => {
          if (!sk || typeof sk !== "object") return;
          const rawId = String(sk.id || sk.name || sk.skill_id || "skill");
          const rawCat = String(sk.category || sk.publisher || "core");
          const catKo = H.category(rawCat);
          const st = String(sk.status || "eligible").toLowerCase();
          const status = st === "disabled" ? "disabled" : (st === "blocked" ? "blocked" : "eligible");
          mapped.push({
            id: rawId,
            kind: sk.kind || (rawId.startsWith("workflow:") ? "workflow" : "action_type"),
            displayTitle: sk.displayTitle || sk.title || sk.name || rawId,
            categoryLabel: catKo,
            version: String(sk.version || "1.0.0"),
            publisher: String(sk.publisher || `skill.${rawCat}`),
            status,
            statusLabel: status === "disabled" ? "비활성" : (status === "blocked" ? "검토 필요" : "사용 가능"),
            tone: status === "disabled" ? "neutral" : (status === "blocked" ? "sre" : "live"),
            summary: cleanParens(String(sk.summary || sk.description || "등록된 에이전트 도구입니다.")),
            allowedAgents: Array.isArray(sk.allowedAgents) && sk.allowedAgents.length
              ? sk.allowedAgents
              : (Array.isArray(sk.allowed_agents) && sk.allowed_agents.length ? sk.allowed_agents : inferSkillAgents(`${rawCat} ${rawId}`)),
            requiredTools: Array.isArray(sk.requiredTools) ? sk.requiredTools : (Array.isArray(sk.required_tools) ? sk.required_tools : ["event_bus_contract"]),
            missingTools: Array.isArray(sk.missingTools) ? sk.missingTools : (Array.isArray(sk.missing_tools) ? sk.missing_tools : []),
            sha256: String(sk.sha256 || sk.digest || "operator-service"),
            schema: sk.schema && typeof sk.schema === "object" ? sk.schema : {},
            rules: Array.isArray(sk.rules) ? sk.rules : []
          });
        });
      }

      // Always replace SKILLS completely (even when empty)
      SKILLS.splice(0, SKILLS.length, ...mapped);
      skillState.measured = true;
      const skAll = document.getElementById("skillFacetAllCnt");
      if (skAll) skAll.textContent = String(SKILLS.length);
      setBadgeTextSafe(
        document.getElementById("skillLiveBadge"),
        SKILLS.length > 0 ? "live" : "neutral",
        `실측 연결 · 워크플로 ${workflows.length} · 실행 작업 ${actionTypes.length}`
      );
      renderSkillsPanel();
      if (capState.measured) {
        renderCapabilitiesPanel();
      }
      if (!fromPulse) {
        Shimmer.bg(document.getElementById("skillLiveBadge"), 950);
        tryResolvePendingDeepLink("skills", opts);
      }
    }

    function updateCapFacetCounts() {
      const measured = capState.measured;
      const setTxt = (id, n) => { const el = document.getElementById(id); if (el) el.textContent = measured ? String(n) : "-"; };
      setTxt("capFacetAllCnt", CAPABILITIES.length);
      setTxt("capFacetResCnt", CAPABILITIES.filter((c) => c.category === "resilience").length);
      setTxt("capFacetSecCnt", CAPABILITIES.filter((c) => c.category === "security").length);
      setTxt("capFacetCostCnt", CAPABILITIES.filter((c) => c.category === "cost").length);
      setTxt("capFacetInvCnt", CAPABILITIES.filter((c) => c.category === "inventory").length);
      setTxt("capEffAllCnt", CAPABILITIES.length);
      setTxt("capEffReadCnt", CAPABILITIES.filter((c) => c.effect === "read-only").length);
      setTxt("capEffMutCnt", CAPABILITIES.filter((c) => c.effect === "mutating").length);
    }

    function applyLiveCapabilities(payload, opts) {
      const fromPulse = Boolean(opts && opts.fromPulse);
      const data = payload && payload.data;
      const rawCaps = data && typeof data === "object"
        ? (Array.isArray(data.capabilities) ? data.capabilities : (Array.isArray(data.items) ? data.items : null))
        : null;
      if (!rawCaps) {
        applyNotMeasuredPanel("capabilities", "capabilities_payload_missing");
        return;
      }
      const nextSig = `${rawCaps.length}|${data.mutating_count || 0}`;
      if (fromPulse && panelLastDataSig.get("capabilities") === nextSig) return;
      panelLastDataSig.set("capabilities", nextSig);
      const mapped = rawCaps.map((c) => {
        const sideEffect = String(c.side_effect_class || "read").toLowerCase();
        const isMutating = ["execute", "approve", "mutate", "write"].includes(sideEffect);
        const isSimulate = sideEffect === "simulate";
        const requiredRole = normalizeRoleName(c.required_role);
        const rawCat = String(c.category || "knowledge");
        const mappedCat = mapCapabilityCategory(rawCat);
        const mode = String(c.default_mode || "shadow");
        const capId = String(c.capability_id || c.name || "cap");
        const koCap = H.capabilityKo(capId, c.name, c.summary);
        return {
          id: capId,
          name: koCap.name,
          category: mappedCat,
          rawCategory: rawCat,
          effect: isMutating ? "mutating" : "read-only",
          effectLabel: isMutating ? "변경 수반" : (isSimulate ? "사전 검증 · 비변경" : "읽기 전용"),
          requiredRole,
          defaultMode: mode,
          status: String(c.runtime_status || c.lifecycle || "").toLowerCase(),
          promotionStage: `${H.modeShort(mode)} · ${H.category(rawCat)}`,
          summary: cleanParens(koCap.summary),
          agents: inferSkillAgents(`${rawCat} ${c.capability_id || ""}`),
          states: {
            declared: { label: "목록 등록됨", tone: "live" },
            runtime: { label: c.runtime_status ? H.modeShort(c.runtime_status) : "미측정", tone: c.runtime_status ? "live" : "neutral" },
            binding: c.binding_status
              ? { label: H.modeShort(c.binding_status), tone: "live" }
              : (String(c.parity || "").toLowerCase() === "external-binding"
                  ? { label: "외부 연동 필요", tone: "human" }
                  : (String(c.parity || "").toLowerCase() === "safer-alternative"
                      ? { label: "안전 대체 제공", tone: "live" }
                      : (c.parity ? { label: "기본 내장", tone: "live" } : { label: "미측정", tone: "neutral" }))),
            role: { label: `${H.role(requiredRole)} 필요`, tone: isMutating ? "human" : "live" },
            execution: { label: "실행 권한 없음", tone: "neutral" }
          },
          schema: {
            capability_id: c.capability_id,
            original_name: c.name || "",
            category: rawCat,
            parity: c.parity,
            default_mode: mode,
            required_role: c.required_role,
            side_effect_class: c.side_effect_class,
            tags: c.tags || [],
            slide_ref: c.slide_ref || null
          },
          evidence: (Array.isArray(c.evidence_refs) && c.evidence_refs.length)
            ? c.evidence_refs
            : ["지원 기능 목록", H.category(rawCat), ...(Array.isArray(c.tags) ? c.tags.slice(0, 3) : [])]
        };
      });

      // Always replace CAPABILITIES completely (even when empty)
      CAPABILITIES.splice(0, CAPABILITIES.length, ...mapped);
      capState.measured = true;
      updateCapFacetCounts();
      const mutCount = Number(data.mutating_count != null ? data.mutating_count : CAPABILITIES.filter((c) => c.effect === "mutating").length);
      setBadgeTextSafe(
        document.getElementById("capLiveBadge"),
        CAPABILITIES.length > 0 ? "live" : "neutral",
        `실측 연결됨 · 등록 ${CAPABILITIES.length}건 · 변경 수반 ${mutCount}건 · 자동 실행 0건`
      );
      renderCapabilitiesPanel();
      if (!fromPulse) {
        Shimmer.bg(document.getElementById("capLiveBadge"), 950);
        tryResolvePendingDeepLink("capabilities", opts);
      }
    }

    async function probePanelEndpoint(panelId, opts) {
      const live = window.fdaiV1Live;
      const url = PANEL_API_MAP[panelId];
      if (!live || typeof live.fetchJson !== "function" || !url) return;
      if (window.fdaiIsPanelDisabled?.(panelId)) return;
      const fromPulse = Boolean(opts && opts.fromPulse);
      if (fromPulse && isInteractiveOverlayOrInputBusy()) return;
      const force = Boolean(opts && opts.force) && !fromPulse;
      const ttlMs = CATALOG_PANEL_IDS.has(panelId) ? CATALOG_FRESH_TTL_MS : PANEL_FRESH_TTL_MS;
      const lastAt = panelLastFetchedAt.get(panelId) || 0;
      if (!force && panelMeasurementState[panelId] === "measured" && (Date.now() - lastAt) < ttlMs) {
        return;
      }
      const prevCtrl = panelAbortCtrls.get(panelId);
      if (prevCtrl) {
        try { prevCtrl.abort(); } catch (_e) { window.__fdaiReportDiag?.("agents", _e); }
      }
      const ctrl = typeof AbortController === "function" ? new AbortController() : null;
      if (ctrl) panelAbortCtrls.set(panelId, ctrl);
      const myPanelSeq = (panelReqSeq.get(panelId) || 0) + 1;
      panelReqSeq.set(panelId, myPanelSeq);
      const mySeq = liveHydrateSeq;
      if (!fromPulse) setPanelBusy(panelId, true);
      let res;
      try {
        res = await live.fetchJson(url, ctrl ? { signal: ctrl.signal } : undefined);
      } catch (_err) {
        res = { ok: false, status: 0, data: { reason: "network_unreachable" } };
      } finally {
        if (panelAbortCtrls.get(panelId) === ctrl) panelAbortCtrls.delete(panelId);
        if (!fromPulse) setPanelBusy(panelId, false);
      }
      if ((ctrl && ctrl.signal.aborted) || panelReqSeq.get(panelId) !== myPanelSeq || mySeq !== liveHydrateSeq) return;
      if (fromPulse && isInteractiveOverlayOrInputBusy()) return;
      panelLastFetchedAt.set(panelId, Date.now());
      const ms = res.ok && res.data && (res.data.measurement_status || res.data.measurement_state)
        ? (res.data.measurement_status || res.data.measurement_state)
        : "not-measured";
      panelMeasurementState[panelId] = ms;
    function syncInlineRetryBanner(panelId, reason) {
      const sec = document.querySelector(`.panel-view[data-panel-id="${CSS.escape(panelId)}"]`);
      if (!sec) return;
      const existing = sec.querySelector(":scope > .ag-inline-retry-bar");
      if (!reason) {
        if (existing) existing.remove();
        return;
      }
      const bar = existing || createEl("div", {
        className: "ag-notice-bar ag-inline-retry-bar",
        attrs: { role: "status", "aria-live": "polite" }
      });
      const msg = createEl("span", { text: `미측정 · ${humanizeErrorReason(reason)}` });
      const retryBtn = createEl("button", {
        type: "button",
        className: "cs-btn cs-btn-sm cs-btn-accent",
        attrs: { "data-retry-panel": panelId, "aria-label": `${panelId} 실측 데이터 다시 시도` },
        text: "다시 시도",
        onClick: (ev) => {
          const b = ev.currentTarget;
          if (panelId === "agent-activity") probeActivityWithFilters({ shimmerDelta: true });
          else probePanelEndpoint(panelId, { force: true });
          flashButtonFeedback(b, "재조회 중...", 1200);
        }
      });
      bar.replaceChildren(msg, retryBtn);
      if (!existing) sec.prepend(bar);
    }

      if (ms !== "measured") {
        const reason = (res.data && res.data.reason) || (res.ok ? "not-measured" : `http_${res.status}`);
        applyNotMeasuredPanel(panelId, reason);
        syncInlineRetryBanner(panelId, reason);
        return;
      }
      delete panelLastError[panelId];
      syncInlineRetryBanner(panelId, "");
      if (panelId === "agents") {
        applyLiveAgentsSummary(res.data, opts);
        if (!fromPulse && !hoState.measured) probePanelEndpoint("handover");
      } else if (panelId === "pantheon") {
        applyLiveAgentsSummary(res.data, opts);
        if (!fromPulse) {
          await fetchPantheonAgentLive(orgState.selected);
          if (!hoState.measured) probePanelEndpoint("handover");
          if (!skillState.measured) probePanelEndpoint("skills");
        }
      } else if (panelId === "handover") {
        applyLiveHandover(res.data, opts);
        if (!fromPulse) {
          if (!liveSummaryCache) probePanelEndpoint("agents");
          if (typeof fetchAgentRecentEvents === "function" && hoState.target) {
            fetchAgentRecentEvents(hoState.target);
          }
        }
      } else if (panelId === "agent-activity") {
        applyLiveActivity(res.data, opts);
      } else if (panelId === "skills") {
        applyLiveSkills(res.data, opts);
        if (!fromPulse && !liveSummaryCache) probePanelEndpoint("agents");
      } else if (panelId === "capabilities") {
        applyLiveCapabilities(res.data, opts);
        if (!fromPulse && !skillState.measured) probePanelEndpoint("skills");
      }
    }

    async function hydrateAgentsV1Live() {
      const live = window.fdaiV1Live;
      panelLastFetchedAt.clear();
      panelLastDataSig.clear();
      lastAgentsSseSig = "";
      lastConstellationSig = "";
      // Fail-closed Live reset before any probe resolves
      const mySeq = ++liveHydrateSeq;
      resetToLiveBlankState();
      applyInitialAgentContext();
      renderActiveAgentPanel(activePanelId());
      const currentPanel = activePanelId();
      const initialDeepItem = Sel.get();
      if (initialDeepItem) {
        applyDeepLinkFromUrl({
          panel: currentPanel,
          item: initialDeepItem,
          focus: true,
          openDrawer: currentPanel === "agents" && !shouldSuppressAutoInspector("agents", initialDeepItem)
        });
      }
      if (!live || typeof live.fetchJson !== "function") {
        ["agents", "handover", "agent-activity", "skills", "capabilities"].forEach((pid) => {
          applyNotMeasuredPanel(pid, "live_client_unavailable");
        });
        return;
      }
      // Lazy Hydration (R040): hydrate ONLY the active panel on initial load for fast TTI;
      // the remaining 5 panels hydrate on-demand when switched via handleRouteOrPanelSync.
      if (currentPanel === "agent-activity") {
        await probeActivityWithFilters();
      } else {
        await probePanelEndpoint(currentPanel, { force: true });
      }
      if (mySeq !== liveHydrateSeq) return;
      const deepItem = Sel.get();
      if (deepItem && !autoOpenedDeepLinkKeys.has(`${currentPanel}::${deepItem.toLowerCase()}`)) {
        applyDeepLinkFromUrl({
          panel: currentPanel,
          item: deepItem,
          focus: true,
          openDrawer: currentPanel === "agents" && !shouldSuppressAutoInspector("agents", deepItem)
        });
      }
      if (!agentsSseManualPaused) {
        openAgentsSse();
      }
      scheduleTipEnhance();
    }

    let unsubscribePulse = null;
    function bindLivePulseSubscription() {
      if (unsubscribePulse) return;
      const onCustomPulse = (ev) => handleLivePulse(ev && ev.detail);
      window.addEventListener("fdai:live-pulse", onCustomPulse);
      let offCb = null;
      if (window.fdaiV1Live && typeof window.fdaiV1Live.onPulse === "function") {
        offCb = window.fdaiV1Live.onPulse(handleLivePulse);
      }
      unsubscribePulse = () => {
        window.removeEventListener("fdai:live-pulse", onCustomPulse);
        if (typeof offCb === "function") offCb();
        unsubscribePulse = null;
      };
    }

    document.getElementById("agLivePulseBanner")?.addEventListener("click", () => {
      if (agentsSse) {
        agentsSseManualPaused = true;
        closeAgentsSse("paused");
        updateLivePulseBanner("not-measured", "실시간 동기화 일시정지", "일시정지", false);
        showLocalToast("에이전트 실시간 스트림을 일시정지했습니다.");
      } else {
        agentsSseManualPaused = false;
        agentsSseState = "reconnecting";
        openAgentsSse();
        Shimmer.pulse(document.getElementById("agLivePulseBanner"), 900);
        showLocalToast("에이전트 실시간 스트림에 다시 연결합니다.");
      }
    });

    function syncGlobalSubscriptionScope(nextSub) {
      const params = new URLSearchParams(location.search);
      const val = String(nextSub || params.get("sub") || params.get("subscription") || params.get("scope") || "all").trim() || "all";
      if (val === globalSubScope) return;
      globalSubScope = val;
      document.querySelectorAll("[data-sub-filter]").forEach((sel) => {
        if (sel.value !== val && Array.from(sel.options || []).some((o) => o.value === val)) {
          sel.value = val;
        }
      });
      const lead = document.getElementById("agLeadSummary");
      if (lead) {
        const cleanedLead = String(lead.textContent || "").replace(/^\[(?:구독|Sub):\s*[^\]]+\]\s*/i, "");
        lead.textContent = val !== "all" ? `[구독: ${val}] ${cleanedLead}` : cleanedLead;
      }
      if (activePanelId() === "agent-activity") {
        renderActivityPanel();
      }
    }

    function abortInactivePanelFetches(activePid) {
      panelAbortCtrls.forEach((ctrl, pid) => {
        if (pid !== activePid) {
          try { ctrl.abort(); } catch (_e) { window.__fdaiReportDiag?.("agents", _e); }
          panelAbortCtrls.delete(pid);
        }
      });
      if (activePid !== "agent-activity" && activityAbortCtrl) {
        try { activityAbortCtrl.abort(); } catch (_e) { window.__fdaiReportDiag?.("agents", _e); }
        activityAbortCtrl = null;
      }
      if (activePid !== "agents" && agentDetailAbortCtrl) {
        try { agentDetailAbortCtrl.abort(); } catch (_e) { window.__fdaiReportDiag?.("agents", _e); }
        agentDetailAbortCtrl = null;
      }
      if (activePid !== "pantheon" && pantheonAbortCtrl) {
        try { pantheonAbortCtrl.abort(); } catch (_e) { window.__fdaiReportDiag?.("agents", _e); }
        pantheonAbortCtrl = null;
      }
    }

    function handleRouteOrPanelSync(ev) {
      applyInitialAgentContext();
      syncGlobalSubscriptionScope();
      const activePid = (ev && ev.detail && ev.detail.panelId && PANEL_API_MAP[ev.detail.panelId])
        ? ev.detail.panelId
        : activePanelId();
      abortInactivePanelFetches(activePid);
      renderActiveAgentPanel(activePid);
      const deepItem = Sel.get();
      if (deepItem) {
        applyDeepLinkFromUrl({ panel: activePid, item: deepItem, focus: true, openDrawer: false });
      } else {
        // Browser Back to no ?item=: close agent drawer cleanly without extra history push (R060)
        closeSafeAgentDrawer({ clearSelection: false });
      }
      if (activePid === "agent-activity") {
        const lastActAt = panelLastFetchedAt.get("agent-activity") || 0;
        if ((ev && ev.type === "popstate") || panelMeasurementState["agent-activity"] !== "measured" || (Date.now() - lastActAt) >= PANEL_FRESH_TTL_MS) {
          probeActivityWithFilters();
        }
      } else {
        probePanelEndpoint(activePid);
      }
      scheduleTipEnhance();
    }

    window.addEventListener("DOMContentLoaded", () => {
      renderAgentsPanel();
      renderActivityPanel();
      hydrateAgentNodeTooltips();
      bindLivePulseSubscription();
      hydrateAgentsV1Live();
      mountAgentSearchSuggestions();
      if (typeof window.fdaiAttachColumnPicker === "function") {
        try {
          const agTbl = document.querySelector(".ag-roster-table");
          const agSlot = document.getElementById("agTableColPickerSlot");
          if (agTbl && agSlot) window.fdaiAttachColumnPicker(agTbl, "fdai:agents:roster:cols", agSlot);
          const logTbl = document.querySelector(".ag-log-table");
          const logSlot = document.getElementById("actLogColPickerSlot");
          if (logTbl && logSlot) window.fdaiAttachColumnPicker(logTbl, "fdai:agents:log:cols", logSlot);
          const hoTbl = document.querySelector(".ag-ho-table");
          const orgSlot = document.getElementById("orgColPickerSlot");
          if (hoTbl && orgSlot) window.fdaiAttachColumnPicker(hoTbl, "fdai:agents:pantheon:cols", orgSlot);
        } catch (_e) { window.__fdaiReportDiag?.("agents", _e); }
      }
    });
    window.addEventListener("hashchange", handleRouteOrPanelSync);
    window.addEventListener("popstate", handleRouteOrPanelSync);
    window.addEventListener("fdai:panelchange", handleRouteOrPanelSync);
    let modeSyncTimer = null;

    // Power-saving SSE & timer pause when tab is backgrounded + bfcache-safe pagehide cleanup (R037/R038)
    document.addEventListener("visibilitychange", () => {
      if (document.hidden) {
        if (agentsSse) {
          agentsSsePausedByHidden = true;
          closeAgentsSse();
        } else {
          stopLiveSyncClock();
        }
      } else {
        if (lastLiveSyncMeta.rxAt) ensureLiveSyncClock();
        if (agentsSsePausedByHidden && !agentsSseManualPaused) {
          agentsSsePausedByHidden = false;
          openAgentsSse();
        }
      }
    });
    window.addEventListener("fdai:session-restored", () => {
      if (document.hidden || agentsSseManualPaused) return;
      closeAgentsSse();
      openAgentsSse();
    });
    const onResizeRaf = rafThrottle(() => {
      if (activePanelId() === "agents") syncConstellationSvgModeAndDots();
    });
    window.addEventListener("resize", onResizeRaf, { passive: true });
    let agentsRefreshIntervalTimer = null;
    function applyAgentsRefreshInterval(ms) {
      if (agentsRefreshIntervalTimer) {
        clearTrackedAgentsInterval(agentsRefreshIntervalTimer);
        agentsRefreshIntervalTimer = null;
      }
      const intervalMs = Number(ms) || 0;
      if (intervalMs >= 5000) {
        agentsRefreshIntervalTimer = trackAgentsInterval(window.setInterval(() => {
          if (document.hidden || isInteractiveOverlayOrInputBusy()) return;
          const pid = activePanelId();
          if (pid === "agent-activity") {
            if (typeof probeActivityWithFilters === "function") probeActivityWithFilters({ fromPulse: true });
          } else {
            probePanelEndpoint(pid, { force: true, fromPulse: true });
          }
        }, intervalMs));
      }
    }
    window.addEventListener("fdai:refresh-interval-change", (ev) => {
      const detail = (ev && ev.detail) || {};
      const ms = detail.intervalMs != null ? detail.intervalMs : (detail.ms != null ? detail.ms : detail.seconds ? Number(detail.seconds) * 1000 : 0);
      applyAgentsRefreshInterval(ms);
      pushAgentsActivity("agents.refresh_interval", `${ms}ms`);
    });
    window.addEventListener("fdai:timezone-change", () => {
      const pid = activePanelId();
      renderActiveAgentPanel(pid);
      if (pid === "agent-activity" && typeof renderDeliberationsPane === "function") {
        renderDeliberationsPane({ force: true });
      }
      if (typeof updateLiveSyncClockDisplay === "function") {
        try { updateLiveSyncClockDisplay(); } catch (_e) { window.__fdaiReportDiag?.("agents", _e); }
      }
      document.querySelectorAll("[data-live-reltime]").forEach((el) => {
        const raw = el.getAttribute("data-live-reltime");
        if (raw) el.textContent = formatLocalTime(raw);
      });
    });

    function cleanupAgentsResources() {
      if (agentsRefreshIntervalTimer) { clearTrackedAgentsInterval(agentsRefreshIntervalTimer); agentsRefreshIntervalTimer = null; }
      clearAllAgentsIntervals();
      closeAgentsSse();
      stopLiveSyncClock();
      clearAllPulseTimers();
      if (modeSyncTimer) { window.clearTimeout(modeSyncTimer); modeSyncTimer = null; }
      if (hoResetArmTimer) { window.clearTimeout(hoResetArmTimer); hoResetArmTimer = null; }
      panelAbortCtrls.forEach((ctrl) => { try { ctrl.abort(); } catch (_e) { window.__fdaiReportDiag?.("agents", _e); } });
      panelAbortCtrls.clear();
      if (activityAbortCtrl) { try { activityAbortCtrl.abort(); } catch (_e) { window.__fdaiReportDiag?.("agents", _e); } activityAbortCtrl = null; }
      if (agentDetailAbortCtrl) { try { agentDetailAbortCtrl.abort(); } catch (_e) { window.__fdaiReportDiag?.("agents", _e); } agentDetailAbortCtrl = null; }
      if (pantheonAbortCtrl) { try { pantheonAbortCtrl.abort(); } catch (_e) { window.__fdaiReportDiag?.("agents", _e); } pantheonAbortCtrl = null; }
      if (themeObserver) { try { themeObserver.disconnect(); } catch (_e) { window.__fdaiReportDiag?.("agents", _e); } themeObserver = null; }
      if (typeof unsubscribePulse === "function") unsubscribePulse();
    }
    window.addEventListener("pagehide", cleanupAgentsResources, { passive: true });
    window.addEventListener("beforeunload", cleanupAgentsResources);

    // Wave 5 Unified Interaction Controls: Compound Filter Reset, Sortable Tables, CSV Export, Keyboard Nav & Session Prefs (R042-R049)
    function syncAllFilterResetChips() {
      const agBtn = document.getElementById("agFilterResetBtn");
      if (agBtn) {
        const n = (agState.status !== "all" ? 1 : 0) + (agState.layer !== "all" ? 1 : 0) + (agState.roleGroup !== "all" ? 1 : 0) + (agState.q.trim() ? 1 : 0);
        agBtn.hidden = n === 0;
        if (n > 0) agBtn.textContent = `필터 ${n}개 해제 ×`;
      }
      const actBtn = document.getElementById("actFilterResetBtn");
      if (actBtn) {
        const n = (actState.agent !== "all" ? 1 : 0) + (actState.corrFilter !== "all" ? 1 : 0)
          + (actState.stepMode !== "all" ? 1 : 0) + (actState.quickFilter && actState.quickFilter !== "all" ? 1 : 0)
          + (actState.hmSlotFilter ? 1 : 0)
          + (actState.logLane !== "all" ? 1 : 0) + (actState.batchRuleFilter ? 1 : 0)
          + (actState.q.trim() ? 1 : 0) + (actState.status !== "all" ? 1 : 0);
        actBtn.hidden = n === 0;
        if (n > 0) actBtn.textContent = `필터 ${n}개 해제 ×`;
      }
      const skBtn = document.getElementById("skillFilterResetBtn");
      if (skBtn) {
        const n = (skillState.facet !== "all" ? 1 : 0) + (skillState.kind !== "all" ? 1 : 0)
          + (skillState.risk !== "all" ? 1 : 0)
          + (skillState.category !== "all" ? 1 : 0) + (skillState.agent !== "all" ? 1 : 0) + (skillState.q.trim() ? 1 : 0);
        skBtn.hidden = n === 0;
        if (n > 0) skBtn.textContent = `필터 초기화 (${n})`;
      }
      const capBtn = document.getElementById("capFilterResetBtn");
      if (capBtn) {
        const n = (capState.cat !== "all" ? 1 : 0) + (capState.effect !== "all" ? 1 : 0)
          + (capState.promo !== "all" ? 1 : 0)
          + (capState.role !== "all" ? 1 : 0) + (capState.q.trim() ? 1 : 0) + (capState.agent !== "all" ? 1 : 0) + (capState.status !== "all" ? 1 : 0);
        capBtn.hidden = n === 0;
        if (n > 0) capBtn.textContent = `필터 초기화 (${n})`;
      }
    }

    document.getElementById("agFilterResetBtn")?.addEventListener("click", () => {
      agState.status = "all"; agState.layer = "all"; agState.roleGroup = "all"; agState.q = "";
      if (agSearch) agSearch.value = "";
      if (agClear) agClear.hidden = true;
      const lSel = document.getElementById("agLayerSelect"); if (lSel) lSel.value = "all";
      syncAgentUrlParams({ status: null, layer: null, role: null, q: null });
      syncAgStatusButtons();
      if (typeof syncAgRoleGroupButtons === "function") syncAgRoleGroupButtons();
      renderAgentsPanel();
      syncAllFilterResetChips();
    });
    document.getElementById("hoFilterResetBtn")?.addEventListener("click", () => {
      hoState.filter = "all"; hoState.q = ""; hoState.agent = "all";
      if (hoSearch) hoSearch.value = "";
      if (hoClear) hoClear.hidden = true;
      const fSel = document.getElementById("hoFilterSelect"); if (fSel) fSel.value = "all";
      renderHandoverTable();
    });
    document.getElementById("actFilterResetBtn")?.addEventListener("click", () => {
      actState.agent = "all"; actState.corrFilter = "all"; actState.stepMode = "all";
      actState.quickFilter = "all";
      actState.status = "all"; actState.logLane = "all"; actState.batchRuleFilter = null;
      actState.hmSlotFilter = null; actState.q = ""; actState.visibleLimit = 12;
      if (typeof syncActQuickChips === "function") syncActQuickChips();
      if (actSearch) actSearch.value = "";
      if (actClear) actClear.hidden = true;
      const agS = document.getElementById("actAgentSelect"); if (agS) agS.value = "all";
      const stS = document.getElementById("actStatusSelect"); if (stS) stS.value = "all";
      const cS = document.getElementById("actCorrSelect"); if (cS) cS.value = "all";
      document.querySelectorAll("[data-act-step-mode]").forEach((b) => {
        const on = b.getAttribute("data-act-step-mode") === "all";
        b.classList.toggle("is-active", on); b.setAttribute("aria-pressed", String(on));
      });
      document.querySelectorAll("[data-log-lane]").forEach((b) => {
        const on = b.getAttribute("data-log-lane") === "all";
        b.classList.toggle("is-active", on); b.setAttribute("aria-pressed", String(on));
      });
      if (typeof probeActivityWithFilters === "function") probeActivityWithFilters();
      else renderActivityPanel();
      syncAllFilterResetChips();
    });
    document.getElementById("skillFilterResetBtn")?.addEventListener("click", () => {
      skillState.facet = "all"; skillState.kind = "all"; skillState.risk = "all"; skillState.category = "all";
      skillState.agent = "all"; skillState.q = ""; skillState.visibleLimit = 12;
      if (skSearch) skSearch.value = ""; if (skClear) skClear.hidden = true;
      const cS = document.getElementById("skillCategoryFilter"); if (cS) cS.value = "all";
      const aS = document.getElementById("skillAgentFilter"); if (aS) aS.value = "all";
      syncAgentUrlParams({ status: null, kind: null, risk: null, cat: null, agent: null, q: null });
      document.querySelectorAll("[data-skill-facet]").forEach((b) => b.classList.toggle("is-active", b.getAttribute("data-skill-facet") === "all"));
      document.querySelectorAll("[data-skill-kind]").forEach((b) => b.classList.toggle("is-active", b.getAttribute("data-skill-kind") === "all"));
      document.querySelectorAll("[data-skill-risk]").forEach((b) => {
        const on = b.getAttribute("data-skill-risk") === "all";
        b.classList.toggle("is-active", on);
        b.setAttribute("aria-pressed", String(on));
      });
      renderSkillsPanel(); syncAllFilterResetChips();
    });
    document.getElementById("capFilterResetBtn")?.addEventListener("click", () => {
      capState.cat = "all"; capState.effect = "all"; capState.promo = "all"; capState.role = "all";
      capState.agent = "all"; capState.status = "all";
      capState.q = ""; capState.visibleLimit = 10;
      if (capSearch) capSearch.value = ""; if (capClear) capClear.hidden = true;
      syncCapEffectUi("all");
      syncAgentUrlParams({ cat: null, effect: null, promo: null, role: null, agent: null, status: null, q: null });
      const rS = document.getElementById("capRoleFilter"); if (rS) rS.value = "all";
      document.querySelectorAll("[data-cap-cat]").forEach((b) => b.classList.toggle("is-active", b.getAttribute("data-cap-cat") === "all"));
      document.querySelectorAll("[data-cap-promo]").forEach((b) => {
        const on = b.getAttribute("data-cap-promo") === "all";
        b.classList.toggle("is-active", on);
        b.setAttribute("aria-pressed", String(on));
      });
      renderCapabilitiesPanel(); syncAllFilterResetChips();
    });
    document.addEventListener("click", () => window.setTimeout(syncAllFilterResetChips, 0), { passive: true });
    document.addEventListener("change", () => window.setTimeout(syncAllFilterResetChips, 0), { passive: true });
    document.addEventListener("input", debounce(syncAllFilterResetChips, 240), { passive: true });
    ["click", "change", "input"].forEach((type) => {
      document.addEventListener(type, (ev) => {
        if (!(ev.target instanceof Element) || !ev.target.closest("[data-panel-id]")) return;
        const clearItem = Boolean(ev.target.closest("#hoFilterResetBtn, #actFilterResetBtn, #skillFilterResetBtn, #capFilterResetBtn, #actAgentSelect, #skillAgentFilter"));
        syncAgentFiltersToUrl(clearItem);
        syncAllFilterResetChips();
      }, { passive: true });
    });

    // Sortable Table Headers (R043)
    function bindSortableTable(tableSelector, getState, setState, onSort) {
      const table = document.querySelector(tableSelector);
      if (!table) return;
      const applySort = (th) => {
        const key = th.getAttribute("data-sortable");
        if (!key) return;
        const cur = getState();
        const nextDir = cur.key === key && cur.dir === "asc" ? "desc" : "asc";
        setState(key, nextDir);
        table.querySelectorAll("th[data-sortable]").forEach((h) => {
          h.setAttribute("aria-sort", h === th ? (nextDir === "asc" ? "ascending" : "descending") : "none");
        });
        onSort();
      };
      table.querySelector("thead")?.addEventListener("click", (e) => {
        const th = e.target instanceof Element ? e.target.closest("th[data-sortable]") : null;
        if (th) applySort(th);
      });
      table.querySelector("thead")?.addEventListener("keydown", (e) => {
        if (e.key !== "Enter" && e.key !== " ") return;
        const th = e.target instanceof Element ? e.target.closest("th[data-sortable]") : null;
        if (th) { e.preventDefault(); applySort(th); }
      });
    }
    hoState.sortKey = readSessionPref("fdai:agents:hoSortKey", "");
    hoState.sortDir = readSessionPref("fdai:agents:hoSortDir", "asc");
    bindSortableTable(
      ".ag-ho-table",
      () => ({ key: hoState.sortKey, dir: hoState.sortDir }),
      (k, d) => { hoState.sortKey = k; hoState.sortDir = d; writeSessionPref("fdai:agents:hoSortKey", k); writeSessionPref("fdai:agents:hoSortDir", d); },
      () => renderHandoverTable()
    );
    actState.logSortKey = readSessionPref("fdai:agents:logSortKey", "time");
    actState.logSortDir = readSessionPref("fdai:agents:logSortDir", "desc");
    bindSortableTable(
      ".ag-log-table",
      () => ({ key: actState.logSortKey, dir: actState.logSortDir }),
      (k, d) => { actState.logSortKey = k; actState.logSortDir = d; writeSessionPref("fdai:agents:logSortKey", k); writeSessionPref("fdai:agents:logSortDir", d); },
      () => renderActivityPanel()
    );

    // CSV Export Buttons (R043/R046/W2-045)
    document.getElementById("orgExportCsvBtn")?.addEventListener("click", (ev) => {
      const headers = ["에이전트", "역할", "분기", "계층", "권한 경계", "소유 리소스 수", "보고 상위"];
      const rows = AGENTS.map((a) => {
        const boundary = a.name === "Thor"
          ? "실행 권한 (격리 실행)"
          : a.name === "Var"
            ? "승인 게이트 (HIL 중재)"
            : (a.name === "Forseti" || a.name === "Loki")
              ? "승인 · 정책 게이트"
              : "읽기 전용";
        return [
          a.name, a.shortRole || a.role || "", a.branchLabel || a.branch || "",
          a.layerLabel || a.layer || "", boundary, String((a.owns && a.owns.length) || 0), a.reportsTo || "-"
        ];
      });
      if (typeof window.fdaiExportTableCsv === "function") {
        const tmpTbl = document.createElement("table");
        const thead = document.createElement("thead");
        const htr = document.createElement("tr");
        headers.forEach((h) => { const th = document.createElement("th"); th.scope = "col"; th.textContent = h; htr.appendChild(th); });
        thead.appendChild(htr);
        const tbody = document.createElement("tbody");
        rows.forEach((r) => {
          const tr = document.createElement("tr");
          r.forEach((c) => { const td = document.createElement("td"); td.textContent = c; tr.appendChild(td); });
          tbody.appendChild(tr);
        });
        tmpTbl.appendChild(thead);
        tmpTbl.appendChild(tbody);
        window.fdaiExportTableCsv(tmpTbl, "fdai-pantheon-role-matrix.csv");
      } else {
        exportCsvSafe("fdai-pantheon-role-matrix.csv", headers, rows);
      }
      flashButtonFeedback(ev.currentTarget, "내보냄 ✓", 1800);
      showLocalToast(`15개 에이전트 역할 매트릭스를 CSV로 내보냈습니다.`);
    });
    document.getElementById("orgExportJsonlBtn")?.addEventListener("click", (ev) => {
      const list = AGENTS.map((a) => ({
        id: a.id, name: a.name, role: a.shortRole || a.role || "",
        branch: a.branch, layer: a.layer,
        authority: a.name === "Thor" ? "execute" : a.name === "Var" ? "approval_gate" : (a.name === "Forseti" || a.name === "Loki") ? "policy_gate" : "read_only",
        owns: a.owns || [], reports_to: a.reportsTo || null
      }));
      exportJsonlSafe("fdai-pantheon-responsibility-matrix.jsonl", list);
      pushAgentsActivity("pantheon.export.jsonl", `${list.length}건`);
      flashButtonFeedback(ev.currentTarget, "내보냄 ✓", 1800);
      showLocalToast(`15개 에이전트 책임 매트릭스를 JSONL로 내보냈습니다.`);
    });
    document.getElementById("hoTableBody")?.addEventListener("keydown", (e) => {
      const tr = e.target instanceof Element ? e.target.closest("tr[data-ho-row]") : null;
      if (!tr) return;
      if (e.key === "ArrowDown" || e.key === "ArrowUp") {
        e.preventDefault();
        const rows = [...document.querySelectorAll("#hoTableBody tr[data-ho-row]")];
        const idx = rows.indexOf(tr);
        const next = rows[(idx + (e.key === "ArrowUp" ? -1 : 1) + rows.length) % rows.length];
        if (next instanceof HTMLElement) next.focus();
      } else if (e.key === "Enter" || e.key === " ") {
        e.preventDefault();
        tr.click();
      }
    });
    document.getElementById("hoExportCsvBtn")?.addEventListener("click", (ev) => {
      const headers = ["에이전트", "역할", "주 담당자", "백업 담당자", "단독 담당 위험", "에스컬레이션"];
      const rows = (hoState.lastRenderedRows || AGENTS).map((a) => [
        a.name, a.shortRole,
        (!a.stewardMeasured) ? "미측정" : (a.name === "Loki" || a.isAutonomousOnly) ? "자율 운영 (예외)" : (isPrimaryUnassignedAgent(a) ? "미배정" : a.primary),
        (!a.stewardMeasured) ? "미측정" : (a.name === "Loki" || a.isAutonomousOnly) ? "플랫폼 관리자" : (a.backup || "미배정"),
        (!a.stewardMeasured) ? "미측정" : (a.name === "Loki" || a.isAutonomousOnly) ? "자율 예외" : isPrimaryUnassignedAgent(a) ? "담당자 미배정" : isBusFactorRiskAgent(a) ? "단독 담당(1인)" : "2인 완비",
        a.sla || "-"
      ]);
      if (typeof window.fdaiExportTableCsv === "function") {
        const tbl = document.querySelector(".ag-ho-table");
        if (tbl) window.fdaiExportTableCsv(tbl, "fdai-agents-handover.csv");
        else exportCsvSafe("fdai-agents-handover.csv", headers, rows);
      } else {
        exportCsvSafe("fdai-agents-handover.csv", headers, rows);
      }
      flashButtonFeedback(ev.currentTarget, "내보냄 ✓", 1800);
      showLocalToast(`담당자 매핑 ${rows.length}건을 CSV로 내보냈습니다.`);
    });
    document.getElementById("actExportCsvBtn")?.addEventListener("click", (ev) => {
      const logs = actState.lastRenderedLogs || [];
      const rows = logs.map((r) => [
        r.time || "", r.agent || "", r.headline || r.actionLabel || r.topic || "",
        r.targetLabel || r.target || "", r.result || "", r.traj ? (r.traj.displayLabel || r.traj.id) : ""
      ]);
      exportCsvSafe("fdai-agent-activity-log.csv", ["발생 시각", "에이전트", "수행 작업", "대상", "상태", "작업 묶음"], rows);
      flashButtonFeedback(ev.currentTarget, "내보냄 ✓", 1800);
      showLocalToast(`에이전트 작업 로그 ${rows.length}건을 CSV로 내보냈습니다.`);
    });

    // Keyboard Navigation for Card/List Grids & 7x12 Heatmap (R047)
    ["agPaneCards", "skillListBody", "capListBody"].forEach((id) => {
      document.getElementById(id)?.addEventListener("keydown", (e) => {
        const item = e.target instanceof Element ? e.target.closest(".ag-tile-title-btn, [role=\"button\"], button.ag-cat-row") : null;
        if (!item) return;
        if ((e.key === "Enter" || e.key === " ") && item.tagName !== "BUTTON") {
          e.preventDefault();
          item.click();
          return;
        }
        if (e.key === "ArrowDown" || e.key === "ArrowUp") {
          const all = [...e.currentTarget.querySelectorAll(".ag-tile-title-btn, [role=\"button\"], button.ag-cat-row")];
          const idx = all.indexOf(item);
          if (idx < 0 || all.length < 2) return;
          e.preventDefault();
          const next = all[(idx + (e.key === "ArrowDown" ? 1 : -1) + all.length) % all.length];
          next.focus();
        }
      });
    });
    document.getElementById("actHeatmapGrid")?.addEventListener("keydown", (e) => {
      const btn = e.target instanceof Element ? e.target.closest("button.ag-hm-btn") : null;
      if (!btn) return;
      if (!["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown"].includes(e.key)) return;
      const cells = [...e.currentTarget.querySelectorAll("button.ag-hm-btn")];
      const idx = cells.indexOf(btn);
      if (idx < 0) return;
      e.preventDefault();
      const delta = e.key === "ArrowRight" ? 1 : e.key === "ArrowLeft" ? -1 : e.key === "ArrowDown" ? 12 : -12;
      const next = cells[(idx + delta + cells.length) % cells.length];
      if (next) next.focus();
    });

    // Session Preference Sync for Views & Quick Filters (R049)
    document.querySelectorAll("[data-ag-view]").forEach((b) => {
      b.addEventListener("click", () => writeSessionPref("fdai:agents:view", b.getAttribute("data-ag-view") || "constellation"));
    });
    document.querySelectorAll("[data-act-view]").forEach((b) => {
      b.addEventListener("click", () => writeSessionPref("fdai:agents:actView", b.getAttribute("data-act-view") || "swimlane"));
    });
    document.querySelectorAll("[data-act-step-mode]").forEach((b) => {
      b.addEventListener("click", () => writeSessionPref("fdai:agents:stepMode", b.getAttribute("data-act-step-mode") || "all"));
    });
    // Wave 6 Drawer Close (?item= cleanup + focus restore) & Global Subscription Bidirectional Sync (R056/R058/R060)
    document.getElementById("hoTableBody")?.addEventListener("keydown", (e) => {
      if (e.key !== "Enter" && e.key !== " ") return;
      if (e.target instanceof Element && e.target.closest("button, a, input, select")) return;
      const row = e.target instanceof Element ? e.target.closest("tr[data-ho-row]") : null;
      if (!row) return;
      e.preventDefault();
      row.click();
    });
    window.addEventListener("fdai:urlstatechange", (ev) => {
      const p = ev && ev.detail && ev.detail.params;
      if (p && (Object.prototype.hasOwnProperty.call(p, "sub") || Object.prototype.hasOwnProperty.call(p, "subscription") || Object.prototype.hasOwnProperty.call(p, "scope"))) {
        syncGlobalSubscriptionScope(p.sub || p.subscription || p.scope || "all");
      }
    });
    document.addEventListener("change", (e) => {
      const sel = e.target instanceof Element ? e.target.closest("[data-sub-filter]") : null;
      if (!sel) return;
      const val = sel.value || "all";
      syncGlobalSubscriptionScope(val);
      if (window.FdaiUrlState && typeof window.FdaiUrlState.set === "function") {
        window.FdaiUrlState.set({ sub: val === "all" ? null : val, subscription: null, scope: null });
      } else {
        const url = new URL(location.href);
        url.searchParams.delete("subscription");
        url.searchParams.delete("scope");
        if (val === "all") url.searchParams.delete("sub");
        else url.searchParams.set("sub", val);
        history.replaceState(history.state, "", `${url.pathname}${url.search}`);
      }
    }, { passive: true });

    // Wave 8 Manual Refresh & Stale Stream Recovery (R074/R079)
    document.getElementById("agManualRefreshBtn")?.addEventListener("click", (ev) => {
      ev.stopPropagation();
      const btn = ev.currentTarget;
      lastAgentsSseSig = "";
      probePanelEndpoint(activePanelId(), { force: true });
      if (!agentsSse && !agentsSseManualPaused) openAgentsSse();
      flashButtonFeedback(btn, "갱신됨 ✓", 1500);
    });
    document.getElementById("actManualRefreshBtn")?.addEventListener("click", (ev) => {
      const btn = ev.currentTarget;
      lastAgentsSseSig = "";
      probeActivityWithFilters({ shimmerDelta: true });
      if (actState.view === "deliberations" && typeof fetchDeliberationsOverview === "function") {
        fetchDeliberationsOverview(true);
      }
      if (!agentsSse && !agentsSseManualPaused) openAgentsSse();
      flashButtonFeedback(btn, "갱신됨 ✓", 1500);
    });

    // Wave 9 Light <-> Dark Theme Immediate SVG/Heatmap Sync (R085)
    themeObserver = typeof MutationObserver === "function"
      ? new MutationObserver(() => {
          lastConstellationSig = "";
          syncConstellationSvgModeAndDots(true);
          const pid = activePanelId();
          if (pid === "pantheon") highlightOrgNode(orgState.selected);
          else if (pid === "agent-activity" && actState.view === "heatmap") renderActivityPanel();
        })
      : null;
    if (themeObserver) {
      themeObserver.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
    }

    // Locale switch (ko <-> en) immediate dynamic re-render across all 6 panels
    window.addEventListener("fdai:locale-change", () => {
      // Texts that are made while reading the data have to be made again in the new language.
      if (liveSummaryCache) {
        panelLastDataSig.delete("agents");
        applyLiveAgentsSummary({ data: liveSummaryCache }, { fromPulse: true });
      }
      if (actState.lastPayload) {
        panelLastDataSig.delete("agent-activity");
        applyLiveActivity(actState.lastPayload, { fromPulse: true });
      }
      renderAgentsPanel();
      highlightOrgNode(orgState.selected);
      renderOrgInspector(orgState.selected);
      renderHandoverTable();
      renderHandoverChecklist();
      renderHoDirtyBar();
      renderActivityPanel();
      updateSkillFacetCounts();
      renderSkillsPanel();
      updateCapFacetCounts();
      renderCapabilitiesPanel();
      hydrateAgentNodeTooltips();
      renderLivePopoverList();
      if (typeof renderObserverTelemetryStrip === "function") renderObserverTelemetryStrip(false);
      if (typeof renderDeliberationsPane === "function") renderDeliberationsPane({ force: true });
      syncAllFilterResetChips();
      reopenDrawerInLanguage();
      scheduleTipEnhance();
    });

    syncAllFilterResetChips();
  })();
