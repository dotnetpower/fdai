    function ensureDelibSseStream() {
      if (!isLiveModeNow() || typeof EventSource !== "function") return;
      if (delibState.streamEs && delibState.streamEs.readyState !== 2) return;
      try {
        const es = new EventSource("/api/v1/agents/deliberations/stream");
        delibState.streamEs = es;
        es.addEventListener("deliberation-update", (ev) => {
          let msg = null;
          try { msg = JSON.parse(ev.data || "{}"); } catch (_e) { window.__fdaiReportDiag?.("agents", _e); return; }
          if (!msg || !msg.session_id) return;
          const prog = document.getElementById("delibLiveProgress");
          const progTxt = document.getElementById("delibLiveProgressText");
          if (msg.event_kind === "deliberation_started" || msg.event_kind === "deliberation_bidding" || msg.event_kind === "deliberation_research") {
            if (prog) prog.hidden = false;
            if (progTxt) progTxt.textContent = delibPickBi(msg.detail_ko, msg.detail_en) || delibT("자율 리서치 토론 진행 중...", "Running autonomous research deliberation...");
          } else if (msg.event_kind === "deliberation_turn" && msg.turn) {
            if (prog && msg.status === "running") {
              prog.hidden = false;
              if (progTxt) progTxt.textContent = delibPickBi(msg.detail_ko, msg.detail_en) || "";
            }
            let cached = delibState.detailCache.get(msg.session_id);
            if (!cached) {
              cached = {
                id: msg.session_id,
                cadence: msg.cadence || "manual",
                category: msg.category || "security",
                title_ko: msg.title_ko || msg.session_id,
                title_en: msg.title_en || msg.session_id,
                summary_ko: "",
                summary_en: "",
                status: msg.status || "running",
                total_tokens: msg.total_tokens || 0,
                participants: [],
                artifacts: [],
                evidence_refs: [],
                turns: []
              };
              delibCacheSet(msg.session_id, cached);
            }
            const tIdx = Number(msg.turn.turn_index);
            const existingPos = (cached.turns || []).findIndex((x) => Number(x.turn_index) === tIdx);
            if (existingPos >= 0) cached.turns[existingPos] = msg.turn;
            else cached.turns.push(msg.turn);
            if (msg.turn.speaker_agent && !cached.participants.includes(msg.turn.speaker_agent)) {
              cached.participants.push(msg.turn.speaker_agent);
            }
            cached.total_tokens = Math.max(Number(cached.total_tokens) || 0, Number(msg.total_tokens) || 0);
            if (actState.view === "deliberations" && (delibState.selectedId === msg.session_id || delibState.running || delibState.escalating)) {
              delibState.selectedId = msg.session_id;
              delibState.lastDetailSig = "";
              renderDelibSessionDetail(cached, { force: true });
              const vp = document.getElementById("delibChatViewport");
              if (vp) vp.scrollTop = vp.scrollHeight;
            }
          } else if (msg.event_kind === "deliberation_completed") {
            if (prog) prog.hidden = true;
            // RT-DELIB-86: Invalidate streamed partial cache so final hot_meta & artifacts load immediately!
            delibState.detailCache.delete(msg.session_id);
            delibState.lastDetailSig = "";
            fetchDeliberationsOverview(false, { silent: false });
            if (delibState.selectedId === msg.session_id && isLiveModeNow()) {
              loadDeliberationDetail(msg.session_id);
            }
          }
        });
        es.onerror = () => {
          try { es.close(); } catch (_e) { window.__fdaiReportDiag?.("agents", _e); }
          if (delibState.streamEs === es) delibState.streamEs = null;
        };
      } catch (_e) { window.__fdaiReportDiag?.("agents", _e); }
    }

    document.getElementById("delibInterveneForm")?.addEventListener("submit", async (ev) => {
      ev.preventDefault();
      const input = document.getElementById("delibInterveneInput");
      const btn = document.getElementById("delibInterveneBtn");
      const curId = delibState.selectedId;
      const msgText = input ? String(input.value || "").trim() : "";
      if (!isLiveModeNow()) {
        showLocalToast(delibT("Live 모드에서 토론에 직접 참여할 수 있습니다.", "Switch to Live mode to intervene in a roundtable."));
        return;
      }
      if (!curId || !msgText || delibState.intervening) return;
      delibState.intervening = true;
      if (btn) btn.disabled = true;
      const prog = document.getElementById("delibLiveProgress");
      const progTxt = document.getElementById("delibLiveProgressText");
      if (prog) prog.hidden = false;
      if (progTxt) progTxt.textContent = delibT(
        "운영자 개입을 Var가 중재하여 담당 에이전트가 실시간 리서치 후 응답을 작성 중입니다...",
        "Var is mediating your question: specialist agent is researching live data to reply..."
      );
      try {
        const res = await fetch(`/api/v1/agents/deliberations/${encodeURIComponent(curId)}/intervene`, {
          method: "POST",
          headers: { "Content-Type": "application/json", Accept: "application/json" },
          body: JSON.stringify({ message: msgText })
        });
        const resp = await res.json().catch(() => ({}));
        if (res.ok && resp.data && resp.data.ok) {
          if (input) input.value = "";
          delibState.detailCache.delete(curId);
          delibState.lastDetailSig = "";
          await loadDeliberationDetail(curId);
          const vp = document.getElementById("delibChatViewport");
          if (vp) vp.scrollTop = vp.scrollHeight;
          showLocalToast(delibT(
            `${resp.data.target_agent || "에이전트"}가 리서치 후 토론에 응답했습니다.`,
            `${resp.data.target_agent || "Agent"} researched and replied to your question.`
          ));
        } else {
          const errCode = (resp && (resp.error || (resp.data && resp.data.error))) || `HTTP ${res.status}`;
          showLocalToast(delibT(`토론 개입 실패: ${errCode}`, `Intervention failed: ${errCode}`));
        }
      } catch (_) {
        showLocalToast(delibT("토론 개입 실패: 코어 서비스 연결을 확인하세요.", "Intervention failed: core unreachable."));
      } finally {
        delibState.intervening = false;
        if (btn) btn.disabled = false;
        if (prog) prog.hidden = true;
      }
    });

    document.getElementById("delibScrollTopBtn")?.addEventListener("click", () => {
      const vp = document.getElementById("delibChatViewport");
      if (vp) vp.scrollTo({ top: 0, behavior: "smooth" });
    });
    document.getElementById("delibScrollBottomBtn")?.addEventListener("click", () => {
      const vp = document.getElementById("delibChatViewport");
      if (vp) vp.scrollTo({ top: vp.scrollHeight, behavior: "smooth" });
    });

    const markDelibPolicyDirty = () => {
      delibState.policyDirty = true;
    };
    ["delibEscEnabled", "delibEscMixed", "delibEscConflict", "delibEscMaxPct", "delibPolEnabled", "delibPolMentionsEn"].forEach((id) => {
      const el = document.getElementById(id);
      if (el) {
        el.addEventListener("change", markDelibPolicyDirty);
        el.addEventListener("input", markDelibPolicyDirty);
      }
    });

    document.getElementById("delibEscalateBtn")?.addEventListener("click", async (ev) => {
      const btn = ev.currentTarget;
      const cur = delibState.detailCache.get(delibState.selectedId) || delibState.sessions.find((x) => x.id === delibState.selectedId);
      if (!isLiveModeNow()) {
        showLocalToast(delibT("Live 모드에서 상위 모델 심화 재토론을 실행할 수 있습니다.", "Switch to Live mode to escalate deliberation."));
        return;
      }
      if (!cur || !cur.id || delibState.escalating) return;
      const nowMs = Date.now();
      if (!delibState.escalateArmedUntil || nowMs > delibState.escalateArmedUntil) {
        delibState.escalateArmedUntil = nowMs + 8000;
        const resetLabel = btn.textContent;
        btn.textContent = delibT("확인 · 다시 클릭 시 상위 모델 재토론 실행", "Confirm · Click again to run Frontier debate");
        setTimeout(() => {
          if (!delibState.escalating && Date.now() >= delibState.escalateArmedUntil) {
            delibState.escalateArmedUntil = 0;
            btn.textContent = delibT("⬆ 상위 모델로 심화 재토론", "⬆ Escalate to Frontier Model") || resetLabel;
          }
        }, 8100);
        return;
      }
      delibState.escalateArmedUntil = 0;
      delibState.escalating = true;
      btn.disabled = true;
      const origTxt = delibT("⬆ 상위 모델로 심화 재토론", "⬆ Escalate to Frontier Model");
      btn.textContent = delibT("⬆ 상위 모델 심화 토론 중...", "⬆ Running escalated debate...");
      const prog = document.getElementById("delibLiveProgress");
      const progTxt = document.getElementById("delibLiveProgressText");
      if (prog) prog.hidden = false;
      if (progTxt) progTxt.textContent = delibT(
        "상위·이종 모델 교차 검증으로 심화 재토론을 진행하고 있습니다...",
        "Running Frontier & Mixed-Model escalated deliberation..."
      );
      try {
        const res = await fetch("/api/v1/agents/deliberations/run", {
          method: "POST",
          headers: { "Content-Type": "application/json", Accept: "application/json" },
          body: JSON.stringify({
            cadence: cur.cadence === "calibration" ? "weekly" : (cur.cadence || "weekly"),
            category: cur.category || "auto",
            custom_topic: `Escalated deep re-deliberation of ${cur.id}`,
            force_tier: "tier2_frontier",
            parent_session_id: cur.id
          })
        });
        const resp = await res.json().catch(() => ({}));
        const created = resp && (resp.session || (resp.data && resp.data.session));
        if (res.ok && created && created.id) {
          delibState.detailCache.set(created.id, created);
          delibState.selectedId = created.id;
          delibState.lastDetailSig = "";
          await fetchDeliberationsOverview(false, { silent: false });
          renderDelibSessionDetail(created, { force: true });
          showLocalToast(delibT("상위 모델 심화 재토론이 완료되었습니다.", "Escalated deliberation completed."));
        } else {
          const err = (resp && (resp.error || (resp.data && resp.data.error))) || `HTTP ${res.status}`;
          showLocalToast(delibT(`심화 재토론 실패: ${err}`, `Escalation failed: ${err}`));
        }
      } catch (_) {
        showLocalToast(delibT("코어 서비스 연결 실패", "Core service unreachable"));
      } finally {
        delibState.escalating = false;
        btn.disabled = false;
        btn.textContent = origTxt;
        if (prog) prog.hidden = true;
      }
    });

    ["delibDailyLimitInput", "delibMonthlyLimitInput", "delibReservePctInput"].forEach((id) => {
      document.getElementById(id)?.addEventListener("input", () => {
        delibState.selectedPreset = "custom";
        document.querySelectorAll("[data-delib-preset]").forEach((btn) => {
          const on = btn.getAttribute("data-delib-preset") === "custom";
          btn.classList.toggle("is-active", on);
          btn.setAttribute("aria-pressed", String(on));
        });
      });
    });

    document.getElementById("delibSavePolicyBtn")?.addEventListener("click", async (ev) => {
      const btn = ev.currentTarget;
      const statusEl = document.getElementById("delibPolicyStatus");
      if (!isLiveModeNow()) {
        showLocalToast(delibT("Sample 모드에서는 정책을 저장할 수 없습니다.", "Cannot save policy in Sample mode."));
        return;
      }
      if (delibState.saving) return;
      if (!delibState.policy || !delibState.policy.budget) {
        if (statusEl) statusEl.textContent = delibT("현재 설정을 불러오지 못해 저장하지 않았습니다.", "Not saved: the current policy is not loaded.");
        return;
      }
      delibState.saving = true;
      btn.disabled = true;
      if (statusEl) statusEl.textContent = delibT("저장 중...", "Saving...");
      try {
        const payload = collectDelibPolicyForm();
        const res = await fetch("/api/v1/agents/deliberations/policy", {
          method: "PUT",
          headers: { "Content-Type": "application/json", Accept: "application/json" },
          body: JSON.stringify(payload)
        });
        const data = await res.json().catch(() => ({}));
        if (res.ok && data.ok) {
          delibState.policyDirty = false;
          if (data.policy) delibState.policy = data.policy;
          if (statusEl) statusEl.textContent = delibT("저장 완료 · 감사 로그 기록됨", "Saved · Audit logged");
          renderDelibPolicyAndBudget();
          showLocalToast(delibT("토론 주기·예산 정책이 저장되었습니다.", "Deliberation policy saved."));
        } else {
          const errMsg = (data && data.error) || `HTTP ${res.status}`;
          if (statusEl) statusEl.textContent = delibT(`저장 실패: ${errMsg}`, `Save failed: ${errMsg}`);
        }
      } catch (_) {
        if (statusEl) statusEl.textContent = delibT("코어 서비스 연결 실패", "Core service unreachable");
      } finally {
        delibState.saving = false;
        btn.disabled = false;
      }
    });

    document.getElementById("delibCalibrateBtn")?.addEventListener("click", async (ev) => {
      const btn = ev.currentTarget;
      const statusEl = document.getElementById("delibPolicyStatus");
      if (!isLiveModeNow()) {
        showLocalToast(delibT("Live 모드에서 현재 모델 실측을 실행할 수 있습니다.", "Switch to Live mode to calibrate."));
        return;
      }
      if (delibState.calibrating) return;
      delibState.calibrating = true;
      btn.disabled = true;
      const origLabel = btn.textContent;
      btn.textContent = delibT("4대 주기 실측 중...", "Calibrating 4 cadences...");
      if (statusEl) statusEl.textContent = delibT("실제 토론 4주기 드라이런 측정 중...", "Measuring 4 cadence dry-runs...");
      try {
        const res = await fetch("/api/v1/agents/deliberations/calibrate", {
          method: "POST",
          headers: { "Content-Type": "application/json", Accept: "application/json" },
          body: "{}"
        });
        const data = await res.json().catch(() => ({}));
        if (res.ok && data.ok && data.calibration) {
          delibState.calibration = data.calibration;
          if (data.calibration.presets) delibState.presets = data.calibration.presets;
          renderDelibPolicyAndBudget();
          if (statusEl) statusEl.textContent = delibT("실측 완료 · 최소/권장/최대 갱신됨", "Calibration complete · Presets updated");
          showLocalToast(delibT("토큰 예산 최소·권장·최대 프리셋이 실측 갱신되었습니다.", "Budget presets calibrated."));
        } else {
          if (statusEl) statusEl.textContent = delibT("실측 실패", "Calibration failed");
        }
      } catch (_) {
        if (statusEl) statusEl.textContent = delibT("코어 서비스 연결 실패", "Core service unreachable");
      } finally {
        delibState.calibrating = false;
        btn.disabled = false;
        btn.textContent = origLabel;
      }
    });

    document.getElementById("delibRunConfirmBtn")?.addEventListener("click", async (ev) => {
      const btn = ev.currentTarget;
      if (!isLiveModeNow()) {
        showLocalToast(delibT("Live 모드에서만 실시간 토론을 실행할 수 있습니다.", "Live mode required to run deliberation."));
        return;
      }
      if (delibState.running) return;
      delibState.running = true;
      btn.disabled = true;
      const origLabel = btn.textContent;
      btn.textContent = delibT("토론 진행 중...", "Deliberating...");
      closeDelibDrawer();
      startDelibRunProgress();
      try {
        const cadence = (document.getElementById("delibRunCadence")?.value) || "morning";
        const catRaw = (document.getElementById("delibRunCategory")?.value) || "auto";
        const hint = (document.getElementById("delibRunHint")?.value || "").trim();
        const body = { cadence, trigger_kind: "manual" };
        if (catRaw !== "auto") body.category = catRaw;
        if (hint) body.custom_topic = hint;
        const res = await fetch("/api/v1/agents/deliberations/run", {
          method: "POST",
          headers: { "Content-Type": "application/json", Accept: "application/json" },
          body: JSON.stringify(body)
        });
        const data = await res.json().catch(() => ({}));
        if (res.ok && data.ok && data.session) {
          delibCacheSet(data.session.id, data.session);
          delibState.selectedId = data.session.id;
          delibState.pendingNewCount = 0;
          const notice = document.getElementById("delibNewNoticeBtn");
          if (notice) notice.hidden = true;
          await fetchDeliberationsOverview(true, { silent: true });
          renderDelibSessionDetail(data.session, { force: true });
          showLocalToast(delibT("에이전트 토론이 완료되어 기록되었습니다.", "Agent deliberation completed and recorded."));
        } else {
          showLocalToast(delibT(
            `토론 실행 실패: ${(data && data.error) || res.status}`,
            `Deliberation failed: ${(data && data.error) || res.status}`
          ));
        }
      } catch (_) {
        showLocalToast(delibT("코어 서비스에 연결할 수 없습니다.", "Unable to reach core service."));
      } finally {
        stopDelibRunProgress();
        delibState.running = false;
        btn.disabled = false;
        btn.textContent = origLabel;
      }
    });
