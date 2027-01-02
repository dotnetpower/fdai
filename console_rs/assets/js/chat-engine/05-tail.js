// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

  /* Whose records an answer used, when the question named agents with @. The server says it per source. */
  function showAskedAgents(slot, citations) {
    const agents = Array.from(new Set((citations || []).map((c) => c && c.agent).filter((name) => /^[A-Z][a-z]+$/.test(name || ""))));
    /* The other records of the plan have an empty agent. Product knowledge has none. */
    const others = (citations || []).some((c) => c && c.agent === "");
    slot.hidden = !agents.length;
    slot.replaceChildren(
      ...agents.map((name) => el("img", { src: `/agent-icons/${name.toLowerCase()}.svg`, alt: "", width: "14", height: "14" })),
      document.createTextNode(others
        ? tUi(`${agents.join(" · ")}의 기록과 다른 기록으로 답변`, `From the records of ${agents.join(" and ")} and other records`)
        : tUi(`${agents.join(" · ")}의 기록으로 답변`, `From the records of ${agents.join(" and ")}`))
    );
  }

  function buildAgentHead(badgeEl, askedSlot) {
    return el("div", { className: "chat-turn-meta ed-meta" }, [
      el("span", { className: "chat-agent-id ed-agent" }, [
        el("span", { className: "ed-avatar" }, el("img", { src: "/agent-icons/bragi.svg", alt: "", width: "16", height: "16" })),
        el("strong", null, "Bragi"),
      ]),
      askedSlot,
      badgeEl,
    ]);
  }

  /* Render a persisted turn (session reload / switching). Stored turns never animate in. */
  function renderStoredTurn(container, turn, opts) {
    if (!container || !turn) return;
    const o = opts || {};
    const timeLabel = localClockShort(turn.recorded_at || Date.now());
    container.appendChild(
      buildUserTurn(String(turn.user_message || ""), timeLabel, turn.attachments || null, false)
    );

    const steps = Array.isArray(turn.trajectory) ? turn.trajectory : [];
    const citations = Array.isArray(turn.citations) ? turn.citations : null;
    const measurement = turn.measurement_status || "not-measured";
    const traj = createTrajectoryWidget();
    const refs = createReferenceRail({ live: false });
    if (steps.length) {
      traj.setAll(steps, true);
      refs.ingestAll(steps);
    } else {
      traj.el.hidden = true;
    }
    refs.setCitationList(citations);
    const askedSlot = el("span", { className: "ed-asked", "data-i18n-skip": "" });
    showAskedAgents(askedSlot, citations);

    // The answer keeps the language of the question on every screen.
    const proseWrap = el("div", { className: "agent-prose chat-md ed-prose", "data-i18n-skip": "" });
    const evidenceWrap = el("div", { className: "ed-evidence", "data-sse-evidence": "" });
    const linker = createEvidenceLinker(proseWrap, evidenceWrap);
    const highlightCite = (num) => {
      linker.select(num, "chip");
      if (typeof o.onCitationClick === "function") o.onCitationClick(num);
    };
    renderMarkdownToNode(proseWrap, turn.assistant_answer || "", { streaming: false, onCitationClick: highlightCite });
    evidenceWrap.replaceChildren(
      buildEvidenceFragment(
        {
          measurement_state: measurement,
          citations: citations || [],
          proposal_draft: turn.proposal_draft || null,
          followups: turn.followups || [],
        },
        { selectedNode: turn.selected_node, onQuickAsk: o.onQuickAsk, sessionId: turn.session_id || o.sessionId }
      )
    );
    linker.setVerification(turn.verification);
    linker.setData(citations || [], measurement);

    const flow = createStageFlow({
      live: false,
      targets: {
        gather: () => refs.el,
        judge: () => traj.el,
        respond: () => proseWrap,
        verify: () => evidenceWrap.querySelector("[data-citations-box]"),
      },
    });
    const storedAnswer = String(turn.assistant_answer || "");
    flow.setSteps(steps);
    flow.setRespond(storedAnswer.trim() ? "done" : "unknown", storedAnswer.trim() ? storedAnswer.length : null);
    flow.setVerify({
      measurement,
      citations: citations ? citations.length : null,
      guard: turn.policy_guard || "",
    });
    traj.setFlow(flow.el);

    const isMeasured = measurement === "measured";
    const isConv = turn.source === "console-v1-conversation";
    const srcLabel = isConv
      ? "일반 대화"
      : turn.source === "postgres-direct"
      ? "운영 기록으로 답변"
      : isMeasured
      ? "운영 기록으로 답변"
      : "운영 기록 없음";
    const badgeTone = isConv ? "tone-neutral" : isMeasured ? "tone-live" : "tone-human";
    const turnIdx = Number.isFinite(Number(turn.turn_index)) ? Number(turn.turn_index) : 0;
    const actionUi = buildTurnActionBar({
      answer: turn.assistant_answer || "",
      userText: turn.user_message || "",
      reqId: turn.request_id || "stored-turn",
      sessionId: turn.session_id || o.sessionId || "active",
      vote: turn.vote,
      turnIndex: turnIdx,
      source: turn.source || "console-v1-rust",
      measurement,
      policyGuard: turn.policy_guard || "read_only_enforced",
      model: publicText(turn.model),
      usage: turn.usage || null,
      modelCalls: Array.isArray(turn.model_calls) ? turn.model_calls : [],
      timeLabel: turn.recorded_at_kst || `${timeLabel} KST`,
      onQuickAsk: o.onQuickAsk,
    });

    const storedInsightCard = turn.session_insight ? buildSessionInsightCard(turn.session_insight, isMeasured) : null;
    const remainingSurfaces = Array.isArray(turn.surfaces)
      ? mountInlineSurfaceAnchors(proseWrap, turn.surfaces, { onQuickAsk: o.onQuickAsk })
      : [];
    const storedSurfaceDock = remainingSurfaces.length
      ? renderAgUiSurfaceDock(remainingSurfaces, { onQuickAsk: o.onQuickAsk })
      : null;
    container.appendChild(
      el("div", { id: `turn-${turnIdx}`, className: "chat-turn-agent ed-turn", "data-sse-turn": "1", "data-fx-done": "true" }, [
        buildAgentHead(makeBadge(badgeTone, srcLabel, true), askedSlot),
        proseWrap,
        turn.session_insight ? buildMissingRightsCard(turn.session_insight, { question: turn.user_message, onQuickAsk: o.onQuickAsk }) : null,
        turn.session_insight ? buildOutsideConsentCard(turn.session_insight, { question: turn.user_message, onQuickAsk: o.onQuickAsk }) : null,
        storedSurfaceDock,
        evidenceWrap,
        el("div", { className: "ed-record" }, [refs.el, storedInsightCard, traj.el]),
        el("div", { className: "sse-turn-foot ed-foot" }, [actionUi.bar, actionUi.techPanel]),
      ])
    );
    focusHashedTurnIfPresent(container);
  }

  /* The server writes an answer to the end even when this page lost it, so it can be fetched. */
  async function fetchFinishedTurn(sessionId, requestId) {
    if (!sessionId || !requestId) return null;
    for (let attempt = 0; attempt < 20; attempt += 1) {
      await new Promise((resolve) => window.setTimeout(resolve, attempt < 5 ? 1500 : 4000));
      try {
        const resp = await fetch(`/api/v1/chat/sessions/${encodeURIComponent(sessionId)}/turns`, { headers: { Accept: "application/json" } });
        const data = resp.ok ? await resp.json() : null;
        const turns = data && data.turns;
        const turn = Array.isArray(turns) ? turns.find((t) => t && t.request_id === requestId) : null;
        if (turn) return turn;
      } catch (_e) { /* The connection may still be down; the next attempt follows. */ }
    }
    return null;
  }

  /* An answer that finished while another tab was open is marked in the tab title until it is seen. */
  function markAnswerInTabTitle() {
    if (!document.hidden || document.title.startsWith("● ")) return;
    const plain = document.title;
    const marked = `● ${tUi("답변 도착", "Answer ready")} · ${plain}`;
    document.title = marked;
    document.addEventListener("visibilitychange", () => {
      if (document.title === marked) document.title = plain;
    }, { once: true });
  }

  /* 7. Primary Unified Streaming Turn Executor (POST /api/v1/chat/stream) */
  async function streamTurn(params) {
    const p = params || {};
    const rawText = String(p.message || "").trim();
    if (!rawText) return { ok: false, reason: "empty" };
    const text = rawText.length > MAX_PROMPT_CHARS ? rawText.slice(0, MAX_PROMPT_CHARS) : rawText;

    const transcriptEl = p.transcriptEl || document.getElementById("chatTranscriptInner");
    const scrollerEl = p.scrollerEl || document.getElementById("chatTranscript");
    if (!transcriptEl) return { ok: false, reason: "missing_transcript" };

    // Remove welcome/empty placeholder when the first real message is sent
    transcriptEl.querySelectorAll("[data-chat-welcome], [data-chat-empty-state]").forEach((n) => n.remove());

    const animateIn = !preferReducedMotion() && !document.hidden;
    const userTurn = buildUserTurn(text, localClockShort(Date.now()), p.attachments, animateIn);
    transcriptEl.appendChild(userTurn);

    const badgeEl = makeBadge("tone-sre", "기록 조회 중", true, { "data-sse-state-badge": "" });
    const askedSlot = el("span", { className: "ed-asked", "data-i18n-skip": "", hidden: true });
    const trajWidget = createTrajectoryWidget({ live: true });
    const refsRail = createReferenceRail({ live: true });
    // While the answer appears, "12월 29일" can stand in two text parts, so a translator would see "2월 29일".
    const proseWrap = el("div", { className: "agent-prose chat-md ed-prose is-streamed", "data-sse-prose": "", "data-i18n-skip": "" });
    const skeletonEl = createAnswerSkeleton();
    proseWrap.appendChild(skeletonEl);

    /* What the records show while Azure is still being read. The answer takes its place. */
    const firstWordsEl = el("div", { className: "ed-first-words", "data-first-words": "", hidden: true });
    /* Under the text while it is a draft. The answer counts only after its check. */
    const draftNote = el("p", { className: "ed-draft-note", "data-draft-note": "", "data-i18n-skip": "", hidden: true });
    const surfaceSlot = el("div", { className: "ed-surface-slot", "data-sse-surfaces": "", hidden: true });
    const evidenceEl = el("div", { className: "ed-evidence", "data-sse-evidence": "", hidden: true });
    const insightSlot = el("div", { className: "ed-insight-slot", hidden: true });
    const rightsSlot = el("div", { className: "ed-insight-slot", hidden: true });
    const footEl = el("div", { className: "sse-turn-foot ed-foot", "data-sse-foot": "", hidden: true });
    /* The lookups are shown above the answer until its text starts, then with the other records below it. */
    const recordEl = el("div", { className: "ed-record" }, [insightSlot, trajWidget.el]);
    const flowUi = createStageFlow({
      live: true,
      targets: {
        gather: () => refsRail.el,
        judge: () => trajWidget.el,
        respond: () => proseWrap,
        verify: () => (evidenceEl.hidden ? null : evidenceEl.querySelector("[data-citations-box]")),
      },
    });
    trajWidget.setFlow(flowUi.el);
    const linker = createEvidenceLinker(proseWrap, evidenceEl);
    let lastCitations = null;

    const agentTurn = el(
      "div",
      {
        className: `chat-turn-agent ed-turn${animateIn ? " is-entering" : ""}`,
        "data-sse-turn": "1",
        "data-live": "true",
        "aria-busy": "true",
      },
      [buildAgentHead(badgeEl, askedSlot), refsRail.el, firstWordsEl, proseWrap, draftNote, rightsSlot, surfaceSlot, evidenceEl, recordEl, footEl]
    );
    transcriptEl.appendChild(agentTurn);
    const added = createAddedWords(newRunId(), agentTurn);
    runningAnswer = added;
    if (scrollerEl) scrollerEl.scrollTop = scrollerEl.scrollHeight;
    const follower = createScrollFollower(scrollerEl);

    /* Every looping affordance (caret, skeleton, running glyph) is scoped to data-live, so a
       settled turn holds zero running animations whatever status its recorded steps carry. */
    /* A screen reader hears one sentence at the start and the finished answer once. The text that
       grows while it streams is not announced. */
    const announce = (text) => {
      let region = document.getElementById("chatAnswerAnnouncer");
      if (!region) {
        region = el("div", { id: "chatAnswerAnnouncer", className: "fx-sr-only", role: "status", "aria-live": "polite", "data-i18n-skip": "" });
        document.body.appendChild(region);
      }
      region.textContent = text;
    };
    announce(tUi("답변을 준비하고 있습니다", "Preparing the answer"));

    const endLive = () => {
      if (agentTurn.hasAttribute("data-live")) {
        const spoken = (proseWrap.textContent || "").replace(/\s+/g, " ").trim();
        announce(spoken.length > 800 ? `${spoken.slice(0, 800)}…` : spoken || tUi("답변이 끝났습니다", "The answer is finished"));
      }
      agentTurn.removeAttribute("data-live");
      agentTurn.removeAttribute("aria-busy");
      window.setTimeout(() => {
        if (!agentTurn.hasAttribute("data-live")) {
          agentTurn.classList.remove("is-entering");
          agentTurn.setAttribute("data-fx-done", "true");
        }
        if (userTurn) {
          userTurn.classList.remove("is-entering");
          userTurn.setAttribute("data-fx-done", "true");
        }
      }, 650);
    };

    const highlightCitation = (num) => {
      linker.select(num, "chip");
      if (typeof p.onCitationClick === "function") p.onCitationClick(num);
    };

    const streamBuf = createSmoothStreamBuffer(proseWrap, follower, highlightCitation);
    const askedAgents = window.fdaiAgentMentions ? window.fdaiAgentMentions.inText(text) : [];
    const askedResources = window.fdaiAgentMentions ? window.fdaiAgentMentions.resourcesIn(text) : [];
    const reqBody = {
      run_id: added.runId,
      message: text,
      ...(askedAgents.length ? { asked_agents: askedAgents } : {}),
      ...(askedResources.length ? { asked_resources: askedResources } : {}),
      // A conversation without a name is a new one. "active" would read the history of the last one.
      session_id: p.sessionId && p.sessionId !== "active" ? p.sessionId : `conv-${Date.now()}`,
      mode: p.mode || "operator",
      tier: p.tier || "auto",
      context: p.context || "AI 채팅",
      selected_node: p.selectedNode || "active-scope",
      busy_mode: p.busyMode || "queue",
      attachments: Array.isArray(p.attachments) ? p.attachments : [],
      include_visuals: p.includeVisuals !== undefined ? !!p.includeVisuals : readVisualsEnabled(),
      ...(p.focusContext && typeof p.focusContext === "object" ? { focus_context: p.focusContext } : {}),
      ...(p.screenText && p.screenText.text ? { screen_text: p.screenText } : {}),
      ...(p.attachmentAnalysisToken ? { attachment_analysis_token: String(p.attachmentAnalysisToken) } : {}),
    };

    // Only an answer that takes its time is worth a notification.
    let offerNote = null;
    const offerTimer = window.setTimeout(() => { offerNote = window.fdaiAnswerReady?.offer(proseWrap.parentElement || agentTurn) || null; }, 8000);
    let lastMeta = {};
    let lastMeasurement = "not-measured";
    let lastRequestId = "";
    let lastPolicyGuard = "read_only_enforced";
    const attachmentFiles = Array.isArray(p.attachmentFiles) ? p.attachmentFiles : [];
    // A question that continues about the file of an earlier one. The server decides whether it does.
    if (!attachmentFiles.length && keptFiles.has(reqBody.session_id)) reqBody.kept_attachment = keptFiles.get(reqBody.session_id);
    let resolvedSessionId = reqBody.session_id;
    let firstDeltaSeen = false;
    let pendingDonePayload = null;
    let lastSurfaces = null;
    let serverError = null;
    const waitingWords = { records: [], live: [] };

    const dropSkeleton = () => {
      if (firstDeltaSeen) return;
      firstDeltaSeen = true;
      skeletonEl.remove();
      firstWordsEl.remove();
      recordEl.prepend(refsRail.el);
      added.closed();
    };

    if (p.signal && typeof p.signal.addEventListener === "function") {
      p.signal.addEventListener(
        "abort",
        () => {
          streamBuf.abort();
        },
        { once: true },
      );
    }

    /* Cards about the answer wait until its text is on screen, so nothing moves while it is read. */
    const pendingReveals = [];
    const revealWithAnswer = (slot, card) => {
      slot.replaceChildren(card);
      pendingReveals.push(slot);
    };

    const finalizeTurnUi = (payload) => {
      if (!payload) return;
      pendingReveals.forEach((slot) => {
        slot.hidden = false;
        slot.classList.add("ed-reveal");
      });
      trajWidget.complete();
      refsRail.settle("complete");
      recordEl.prepend(refsRail.el);

      const finalAns = String(payload.answer || streamBuf.getText());
      const ms = payload.measurement_status || payload.measurement_state || lastMeasurement;
      const guard = String(payload.policy_guard || lastPolicyGuard);
      const reqId = String(payload.request_id || lastRequestId || "");
      const srcName = String(payload.source || "console-v1-rust");
      if (payload.session_id) resolvedSessionId = String(payload.session_id);
      const isMeasured = ms === "measured";
      const isBlocked = guard === "read_only_mutation_blocked";
      const isPgDirect = srcName === "postgres-direct";
      const topic = String(payload.topic || lastMeta.topic || "");
      const isConversational =
        srcName === "console-v1-conversation" || topic === "chitchat" || topic === "general_chat";

      if (isBlocked) {
        setBadge(badgeEl, "tone-sec", "직접 변경 차단 · 조회 전용", true);
      } else if (isConversational && !isMeasured) {
        setBadge(badgeEl, "tone-neutral", "일반 대화", true);
      } else if (payload.verification && payload.verification.reason_code === "no_model_answer") {
        setBadge(badgeEl, "tone-human", uiLocale() === "en" ? "No AI model answer" : "AI 모델 답변 없음", true);
      } else if (isMeasured && isPgDirect) {
        setBadge(badgeEl, "tone-live", "운영 기록으로 답변", true);
      } else if (isMeasured) {
        setBadge(badgeEl, "tone-live", "운영 기록으로 답변", true);
      } else {
        setBadge(badgeEl, "tone-human", "운영 기록 없음", true);
      }

      if (evidenceEl.childElementCount > 0) {
        evidenceEl.hidden = false;
        evidenceEl.classList.add("ed-reveal");
      }

      const turnIdx = Number.isFinite(Number(payload.turn_index)) ? Number(payload.turn_index) : 0;
      agentTurn.id = `turn-${turnIdx}`;
      const actionUi = buildTurnActionBar({
        answer: finalAns,
        userText: text,
        reqId: reqId || "req-chat",
        sessionId: resolvedSessionId,
        turnIndex: turnIdx,
        source: srcName,
        measurement: ms,
        policyGuard: guard,
        verificationStatus: payload.verification && payload.verification.status ? String(payload.verification.status) : ms,
        model: publicText(payload.model),
        usage: payload.usage || null,
        modelCalls: Array.isArray(payload.model_calls) ? payload.model_calls : [],
        onQuickAsk: p.onQuickAsk,
      });

      footEl.replaceChildren(actionUi.bar, actionUi.techPanel);
      offerNote?.remove();
      window.fdaiAnswerReady?.finished(resolvedSessionId);
      if (payload.saved) window.fdaiTabSync?.post({ kind: "chat", domain: "chat", change: "turn", sessionId: resolvedSessionId });
      if (payload.saved === false) {
        footEl.prepend(el("p", { className: "ed-turn-note", role: "status" }, tUi(
          "이 답변은 저장되지 않았습니다. 새로고침하면 사라질 수 있으니 필요하면 복사해 두세요.",
          "This answer was not saved. It can be gone after a reload, so copy it if you need it."
        )));
      }
      footEl.hidden = false;
      footEl.classList.add("ed-reveal");
      markAnswerInTabTitle();

      linker.setVerification(payload.verification);
      linker.setData(lastCitations || [], ms);
      flowUi.setSteps(trajWidget.getSteps());
      flowUi.setRespond("done", finalAns.length);
      flowUi.setVerify({ measurement: ms, citations: lastCitations ? lastCitations.length : null, guard });
      flowUi.settle("complete");

      if (typeof p.onEvent === "function") p.onEvent("done", payload);
      window.fdaiTip?.enhance?.(agentTurn);
    };

    const handleEvent = (evName, payload) => {
      if (!payload || typeof payload !== "object") return;
      if (evName === "meta") {
        lastMeta = payload;
        lastMeasurement = payload.measurement_status || payload.measurement_state || "not-measured";
        lastRequestId = String(payload.request_id || "");
        lastPolicyGuard = String(payload.policy_guard || "read_only_enforced");
        if (payload.session_id) resolvedSessionId = String(payload.session_id);
        window.fdaiAnswerReady?.started(resolvedSessionId, lastRequestId, text);
        if (typeof p.onEvent === "function") p.onEvent("meta", payload);
      } else if (evName === "steered") {
        if (Array.isArray(payload.ids)) added.taken(payload.ids);
      } else if (evName === "trajectory") {
        trajWidget.upsertStep(payload);
        refsRail.ingestStep(payload);
        flowUi.setSteps(trajWidget.getSteps());
        if (payload.phase === "prompt_assembly") {
          setBadge(badgeEl, "tone-sre", "자료 정리 · 답변 작성 중…", true);
        } else if (payload.phase === "generation" && normalizeStatus(payload.status) === "running") {
          setBadge(badgeEl, "tone-sre", "Bragi 답변 작성 중…", true);
          if (Number(payload.total) === 2) {
            refsRail.settle("complete");
          }
        }
        if (typeof p.onEvent === "function") p.onEvent("trajectory", payload);
      } else if (evName === "step" || evName === "status") {
        /* Progress label recorded by the server; shown verbatim while the turn is streaming. */
        const label = softenCopy(publicText(payload.label) || publicText(payload.message) || publicText(payload.text));
        if (label) refsRail.setActivity(label);
        if (typeof p.onEvent === "function") p.onEvent(evName, payload);
      } else if (evName === "first_words") {
        const words = String(payload.text || "").split("\n").map((line) => publicText(line)).filter(Boolean);
        if (words.length && !firstDeltaSeen) {
          const title = tUi("먼저, 기록으로 확인한 내용", "First, what the records show");
          const wait = tUi("Azure를 직접 확인하고 있습니다. 끝나면 전체 답변으로 바뀝니다.", "Azure is being read directly. The full answer replaces this when it is done.");
          const liveTitle = tUi("Azure에서 지금까지 확인한 내용", "What Azure shows so far");
          waitingWords[payload.live === true ? "live" : "records"] = words;
          const part = (head, body) => (body.length ? [el("strong", {}, head), ...body.map((line) => el("p", { "data-i18n-skip": "" }, line))] : []);
          firstWordsEl.replaceChildren(...part(title, waitingWords.records), ...part(liveTitle, waitingWords.live), el("p", { className: "ed-turn-note" }, wait));
          firstWordsEl.hidden = false;
          announce(`${payload.live === true ? liveTitle : title}. ${words.join(" ")}`);
        }
      } else if (evName === "restart") {
        streamBuf.restart();
        draftNote.textContent = tUi("기록과 대조하며 답변을 고치고 있습니다.", "The answer is being corrected against the records.");
        setBadge(badgeEl, "tone-sre", tUi("근거 재확인 · 답변 고쳐 쓰는 중…", "Rechecking evidence · Rewriting…"), true);
      } else if (evName === "delta") {
        if (!firstDeltaSeen) {
          dropSkeleton();
          setBadge(badgeEl, "tone-sre", tUi("초안 작성 중…", "Writing a draft…"), true);
          draftNote.textContent = tUi("아직 확인하지 않은 초안입니다.", "This is a draft that is not checked yet.");
          draftNote.hidden = false;
          flowUi.setRespond("running", null);
        }
        streamBuf.push(payload.text || "");
        if (typeof p.onEvent === "function") p.onEvent("delta", payload);
      } else if (evName === "evidence") {
        if (Array.isArray(payload.trajectory) && payload.trajectory.length) {
          trajWidget.setAll(payload.trajectory, true);
          refsRail.ingestAll(payload.trajectory);
        }
        lastCitations = Array.isArray(payload.citations) ? payload.citations : null;
        refsRail.setCitationList(lastCitations);
        showAskedAgents(askedSlot, lastCitations);
        evidenceEl.replaceChildren(
          buildEvidenceFragment(payload, {
            selectedNode: reqBody.selected_node,
            onQuickAsk: p.onQuickAsk,
            sessionId: reqBody.session_id,
          })
        );
        linker.setData(lastCitations || [], payload.measurement_state || payload.measurement_status || lastMeasurement);
        flowUi.setSteps(trajWidget.getSteps());
        if (typeof p.onEvent === "function") p.onEvent("evidence", payload);
        window.fdaiTip?.enhance?.(evidenceEl);
      } else if (evName === "surfaces") {
        const list = Array.isArray(payload.surfaces) ? payload.surfaces : [];
        lastSurfaces = list;
        if (typeof p.onEvent === "function") p.onEvent("surfaces", payload);
      } else if (evName === "insight") {
        const card = buildSessionInsightCard(payload);
        if (card) revealWithAnswer(insightSlot, card);
        const rights = buildMissingRightsCard(payload, { question: text, onQuickAsk: p.onQuickAsk });
        const consent = buildOutsideConsentCard(payload, { question: text, onQuickAsk: p.onQuickAsk });
        if (rights || consent) revealWithAnswer(rightsSlot, rights && consent ? el("div", {}, [rights, consent]) : rights || consent);
        if (typeof p.onEvent === "function") p.onEvent("insight", payload);
      } else if (evName === "constitutional") {
        if (typeof p.onEvent === "function") p.onEvent("constitutional", payload);
      } else if (evName === "done") {
        dropSkeleton();
        pendingDonePayload = payload;
      } else if (evName === "error") {
        /* Server-reported failure: the turn settles as failed and never as answered. */
        serverError =
          publicText(payload.message) || publicText(payload.error) || publicText(payload.detail) || "error";
        if (typeof p.onEvent === "function") p.onEvent("error", payload);
      }
    };

    const turnCtrl = new AbortController();
    let timedOutReason = "";
    const onExternalAbort = () => turnCtrl.abort();
    if (p.signal) {
      if (p.signal.aborted) turnCtrl.abort();
      else p.signal.addEventListener("abort", onExternalAbort, { once: true });
    }
    let idleTimer = null;
    let hardTimer = null;
    let activeReader = null;
    const resetIdleWatchdog = (ms) => {
      if (idleTimer) window.clearTimeout(idleTimer);
      idleTimer = window.setTimeout(() => {
        timedOutReason = "stream_idle_timeout";
        turnCtrl.abort();
      }, ms);
    };
    hardTimer = window.setTimeout(() => {
      timedOutReason = "stream_hard_timeout";
      turnCtrl.abort();
    }, 300000);
    // Reading an image takes the model up to a minute, and the page hears nothing until then.
    resetIdleWatchdog(attachmentFiles.length ? 85000 : 25000);

    let attachedXlsxExport = null;
    try {
      if (attachmentFiles.length) {
        const read = await Promise.all(attachmentFiles.map((file) => uploadAttachmentForAnalysis(file, turnCtrl.signal, attachmentFiles.length > 1)));
        const up = read.length > 1 ? await joinAttachments(read, turnCtrl.signal) : read[0];
        reqBody.attachment_analysis_token = String(up.analysis_token);
        if (up.more_questions) keptFiles.set(reqBody.session_id, { token: reqBody.attachment_analysis_token, name: String(up.filename || "") });
        else keptFiles.delete(reqBody.session_id);
        const report = read.find((one) => one.xlsx_export_supported && one.xlsx_export_url);
        const safeUrl = report ? safeInternalHref(report.xlsx_export_url, "") : "";
        if (safeUrl) attachedXlsxExport = { url: safeUrl, filename: String(report.filename || "fdai-log-summary.json") };
      }
      const lent = takeLentSignIn(text);
      const agreed = takeAgreedCalls(text);
      if (agreed) reqBody.agreed_calls = agreed;
      const machines = takeAgreedInside(text);
      if (machines) reqBody.agreed_inside = machines;
      const resp = await fetch("/api/v1/chat/stream", {
        method: "POST",
        headers: {
          "Content-Type": "application/json",
          Accept: "text/event-stream",
          ...(lent ? { "X-Fdai-Azure-Once": lent } : {}),
        },
        body: JSON.stringify(reqBody),
        signal: turnCtrl.signal,
      });
      if (!resp.ok || !resp.body) {
        throw new Error(`HTTP ${resp.status}`);
      }
      const reader = resp.body.getReader();
      activeReader = reader;
      const decoder = new TextDecoder("utf-8");
      let buffer = "";

      let pendingChunkSignals = 0;
      let lastChunkSignalTs = 0;
      const flushChunkSignals = (force) => {
        if (pendingChunkSignals <= 0) return;
        const now = Date.now();
        if (!force && now - lastChunkSignalTs < 250) return;
        const cnt = pendingChunkSignals;
        pendingChunkSignals = 0;
        lastChunkSignalTs = now;
        if (window.fdaiV1Live && typeof window.fdaiV1Live.recordSseSignal === "function") {
          window.fdaiV1Live.recordSseSignal({
            weight: Math.min(2.0, cnt * 0.35),
            count: cnt,
            isPing: true,
            source: "/api/v1/chat/stream",
            kind: "delta",
          });
        }
      };

      const processFrame = (frame) => {
        let evName = "message";
        const dataLines = [];
        for (const rawLine of frame.split(/\r?\n/)) {
          if (rawLine.startsWith("event:")) evName = rawLine.slice(6).trim();
          else if (rawLine.startsWith("data:")) dataLines.push(rawLine.slice(5).trimStart());
        }
        if (dataLines.length) {
          try {
            const parsedEv = JSON.parse(dataLines.join("\n"));
            if (window.fdaiV1Live && typeof window.fdaiV1Live.recordSseSignal === "function") {
              const evLow = String(evName || "").toLowerCase();
              const isChunk = evLow === "token" || evLow === "delta" || evLow === "chunk";
              if (isChunk) {
                pendingChunkSignals += 1;
                flushChunkSignals(false);
              } else {
                flushChunkSignals(true);
                window.fdaiV1Live.recordSseSignal({
                  weight: 1.2,
                  count: 1,
                  isPing: true,
                  source: "/api/v1/chat/stream",
                  kind: evLow || "chat",
                });
              }
            }
            handleEvent(evName, parsedEv);
          } catch (_e) {
            // Ignore keepalive comments and malformed frames
          }
        }
        if (serverError !== null && !pendingDonePayload) {
          const failure = new Error("SSE error event");
          failure.name = "StreamError";
          failure.publicMessage = serverError;
          throw failure;
        }
      };

      while (true) {
        const { value, done } = await reader.read();
        if (done) break;
        resetIdleWatchdog(25000);
        buffer += decoder.decode(value, { stream: true });
        if (buffer.length > MAX_SSE_BUFFER_CHARS) {
          throw new Error("SSE buffer limit exceeded");
        }
        const frames = buffer.split(/\r?\n\r?\n/);
        buffer = frames.pop() || "";
        for (const frame of frames) {
          processFrame(frame);
        }
      }
      buffer += decoder.decode();
      if (buffer.trim()) {
        for (const frame of buffer.split(/\r?\n\r?\n/)) {
          if (frame.trim()) processFrame(frame);
        }
      }
      dropSkeleton();
      const finalAns = String((pendingDonePayload && pendingDonePayload.answer) || streamBuf.getText());
      await streamBuf.finish(finalAns);
      draftNote.remove();
      if (Array.isArray(lastSurfaces) && lastSurfaces.length > 0) {
        const remainingAfterFinish = mountInlineSurfaceAnchors(proseWrap, lastSurfaces, { onQuickAsk: p.onQuickAsk });
        const dockAfterFinish = renderAgUiSurfaceDock(remainingAfterFinish, { onQuickAsk: p.onQuickAsk });
        if (dockAfterFinish) {
          surfaceSlot.replaceChildren(dockAfterFinish);
          surfaceSlot.hidden = false;
        } else {
          surfaceSlot.replaceChildren();
          surfaceSlot.hidden = true;
        }
      }
      if (attachedXlsxExport && attachedXlsxExport.url) {
        const isEn = typeof document !== "undefined" && document.documentElement && document.documentElement.lang === "en";
        const primaryLang = isEn ? "en" : "ko";
        const secondaryLang = isEn ? "ko" : "en";
        const actionBar = el(
          "div",
          {
            className: "chat-xlsx-export-bar",
            "data-cli-summary-xlsx-bar": "1",
            style: "display:flex;flex-wrap:wrap;align-items:center;gap:8px;margin-top:10px;padding:8px 12px;border:1px solid var(--border-subtle,#d8dee9);border-radius:8px;font-size:12px;",
          },
          [
            el("span", { style: "font-weight:600;" }, tUi("Executive Excel 보고서", "Executive Excel Report")),
            el(
              "a",
              {
                href: safeInternalHref(`${attachedXlsxExport.url}?lang=${primaryLang}`, "/overview/dashboard"),
                download: "",
                className: "btn btn-sm",
                style: "padding:3px 10px;border:1px solid var(--border-subtle,#cbd5e1);border-radius:6px;text-decoration:none;font-weight:500;",
              },
              tUi("Excel (.xlsx) 내려받기", "Download Excel (.xlsx)")
            ),
            el(
              "a",
              {
                href: safeInternalHref(`${attachedXlsxExport.url}?lang=${secondaryLang}`, "/overview/dashboard"),
                download: "",
                className: "btn btn-sm",
                style: "padding:3px 8px;border:1px solid var(--border-subtle,#cbd5e1);border-radius:6px;text-decoration:none;opacity:0.85;",
              },
              isEn ? "한국어 (.xlsx)" : "English (.xlsx)"
            ),
            el(
              "span",
              { style: "opacity:0.7;" },
              tUi("Zero-PII · 30분 동안 내려받기", "Zero-PII · available for 30 minutes")
            ),
          ]
        );
        proseWrap.appendChild(actionBar);
      }
      if (pendingDonePayload) {
        finalizeTurnUi(pendingDonePayload);
      } else {
        trajWidget.complete();
        refsRail.settle("complete");
        if (evidenceEl.childElementCount > 0) evidenceEl.hidden = false;
        linker.refresh();
        flowUi.setRespond("done", streamBuf.getText().length);
        flowUi.setVerify({
          measurement: lastMeasurement,
          citations: lastCitations ? lastCitations.length : null,
          guard: "",
        });
        flowUi.settle("complete");
      }
      return {
        ok: true,
        sessionId: resolvedSessionId,
        answer: streamBuf.getText(),
        trajectory: trajWidget.getSteps(),
        meta: lastMeta,
        unread: added.left(),
      };
    } catch (err) {
      skeletonEl.remove();
      draftNote.remove();
      const isTimeoutAbort = Boolean(timedOutReason);
      const interrupted = !isTimeoutAbort && err && err.name === "AbortError" ? "aborted" : "failed";
      trajWidget.settle(interrupted);
      refsRail.settle(interrupted);
      flowUi.settle(interrupted);
      if (evidenceEl.childElementCount > 0) evidenceEl.hidden = false;
      linker.refresh();
      if (interrupted === "aborted") {
        setBadge(badgeEl, "tone-neutral", tUi("중단됨", "Aborted"), true);
        streamBuf.abort("");
        proseWrap.after(el("p", { className: "ed-turn-note", role: "status" }, tUi(
          "여기서 표시를 멈췄습니다. 답변은 끝까지 작성되어 이 대화에 저장됩니다.",
          "Stopped here. The answer is still written to the end and saved in this conversation."
        )));
        return { ok: false, aborted: true, sessionId: resolvedSessionId };
      }
      badgeEl.setAttribute("role", "alert");
      setBadge(badgeEl, "tone-sec", tUi("응답 연결 오류 · 미측정", "Connection error · Not measured"), true);
      const reported = err && typeof err.publicMessage === "string"
        ? err.publicMessage
        : isTimeoutAbort
          ? tUi("응답 스트림이 시간 제한을 초과해 안전하게 연결을 정리했습니다. 다시 시도해 주세요.", "Response stream timed out and was cleanly closed. Please retry.")
          : "";
      streamBuf.abort(
        reported && reported !== "error"
          ? tUi(`응답 생성 중 오류가 보고되었습니다: ${reported}`, `An error occurred while generating the response: ${reported}`)
          : tUi("실시간 응답 채널에 연결하지 못했습니다. 미측정 상태를 유지합니다.", "Could not connect to the live response stream. Keeping not-measured status.")
      );
      if (serverError === null && lastRequestId) {
        const note = el("p", { className: "ed-turn-note", role: "status" }, tUi(
          "연결이 끊겼습니다. 서버가 답변을 마치면 여기에 표시합니다…",
          "The connection was lost. The answer appears here once the server has finished it…"
        ));
        proseWrap.after(note);
        fetchFinishedTurn(resolvedSessionId, lastRequestId).then((turn) => {
          if (!agentTurn.isConnected) return;
          if (!turn) {
            note.textContent = tUi("답변을 가져오지 못했습니다. 질문을 다시 보내 주세요.", "The answer could not be fetched. Send the question again.");
            return;
          }
          const holder = document.createElement("div");
          renderStoredTurn(holder, turn, { onQuickAsk: p.onQuickAsk, onCitationClick: p.onCitationClick, sessionId: resolvedSessionId });
          userTurn.remove();
          agentTurn.replaceWith(...holder.childNodes);
        });
      }
      return { ok: false, error: isTimeoutAbort ? timedOutReason : String(err), sessionId: resolvedSessionId, unread: added.left() };
    } finally {
      if (idleTimer) window.clearTimeout(idleTimer);
      if (hardTimer) window.clearTimeout(hardTimer);
      added.closed();
      if (runningAnswer === added) runningAnswer = null;
      window.clearTimeout(offerTimer);
      offerNote?.remove();
      window.fdaiAnswerReady?.left(resolvedSessionId);
      if (p.signal) p.signal.removeEventListener("abort", onExternalAbort);
      if (activeReader) {
        try { activeReader.cancel().catch(() => {}); } catch (_e) {}
      }
      endLive();
      follower.settle();
    }
  }

  const MAX_CLIENT_ATTACHMENT_BYTES = 160 * 1024 * 1024;
  const RELEASE_HUB_BASE_URL = "https://hub.msfdai.com";
  const CLI_ARCHIVE_EXT_RE = /\.(?:tar\.gz|tar\.zst|tar\.bz2|tar\.xz|tgz|gz|gzip|zst|zstd|zip|tar|bz2|xz)$/i;

  function formatHumanBytes(bytes) {
    const n = Number(bytes) || 0;
    if (n >= 1024 * 1024 * 1024) return `${(n / (1024 * 1024 * 1024)).toFixed(2)} GiB`;
    if (n >= 1024 * 1024) return `${(n / (1024 * 1024)).toFixed(1)} MiB`;
    if (n >= 1024) return `${Math.max(1, Math.round(n / 1024)).toLocaleString()} KiB`;
    return `${n} B`;
  }

  function detectClientCliTarget() {
    const ua = String(navigator.userAgent || "").toLowerCase();
    const plat = String((navigator.userAgentData && navigator.userAgentData.platform) || navigator.platform || "").toLowerCase();
    const isArm = ua.includes("arm64") || ua.includes("aarch64") || plat.includes("arm");
    if (plat.includes("win") || ua.includes("windows")) return "windows-x86_64";
    if (plat.includes("mac") || ua.includes("mac os")) return isArm ? "darwin-aarch64" : "darwin-x86_64";
    return isArm ? "linux-aarch64" : "linux-x86_64";
  }

  function buildCliInstallCommand(target) {
    if (target === "windows-x86_64") {
      return `& ([scriptblock]::Create((irm ${RELEASE_HUB_BASE_URL}/install.ps1))) -Tool fdai-log`;
    }
    return `curl -fsSL ${RELEASE_HUB_BASE_URL}/install | sh -s -- --tool fdai-log`;
  }

  function sanitizeCliArgFilename(rawName) {
    const base = String(rawName || "logs.jsonl.gz").replace(/\\/g, "/").split("/").pop() || "logs.jsonl.gz";
    return base.replace(/["`$\\;\r\n|&<>]/g, "_").slice(0, 160);
  }

  async function sniffArchiveKindLocal(file) {
    const name = String((file && file.name) || "");
    const low = name.toLowerCase();
    if (low.endsWith(".tar.gz") || low.endsWith(".tgz")) return "TAR.GZ";
    if (low.endsWith(".gz") || low.endsWith(".gzip")) return "GZIP";
    if (low.endsWith(".zst") || low.endsWith(".zstd") || low.endsWith(".tar.zst")) return "ZSTD";
    if (low.endsWith(".zip")) return "ZIP";
    if (low.endsWith(".tar")) return "TAR";
    if (low.endsWith(".bz2") || low.endsWith(".tar.bz2")) return "BZIP2";
    if (low.endsWith(".xz") || low.endsWith(".tar.xz")) return "XZ";
    if (low.endsWith(".xlsx")) return "";
    try {
      if (file && typeof file.slice === "function") {
        const buf = await file.slice(0, 512).arrayBuffer();
        const b = new Uint8Array(buf);
        if (b.length >= 2 && b[0] === 0x1f && b[1] === 0x8b) return "GZIP";
        if (b.length >= 4 && b[0] === 0x28 && b[1] === 0xb5 && b[2] === 0x2f && b[3] === 0xfd) return "ZSTD";
        if (b.length >= 4 && b[0] === 0x50 && b[1] === 0x4b && b[2] === 0x03 && b[3] === 0x04) return "ZIP";
        if (b.length >= 3 && b[0] === 0x42 && b[1] === 0x5a && b[2] === 0x68) return "BZIP2";
        if (b.length >= 6 && b[0] === 0xfd && b[1] === 0x37 && b[2] === 0x7a && b[3] === 0x58 && b[4] === 0x5a) return "XZ";
        if (b.length >= 263 && b[257] === 0x75 && b[258] === 0x73 && b[259] === 0x74 && b[260] === 0x61 && b[261] === 0x72) return "TAR";
      }
    } catch (_e) {
      // Best-effort local magic sniff only.
    }
    return "";
  }

  async function inspectAttachmentPreflight(file) {
    const safeName = sanitizeCliArgFilename(file && file.name);
    const sizeBytes = Number((file && file.size) || 0);
    const archiveKind = await sniffArchiveKindLocal(file);
    const isOversize = sizeBytes > MAX_CLIENT_ATTACHMENT_BYTES;
    const isCompressed = Boolean(archiveKind) || CLI_ARCHIVE_EXT_RE.test(safeName);
    const offloadToCli = isOversize || isCompressed;
    const osTarget = detectClientCliTarget();
    const downloadUrl = `${RELEASE_HUB_BASE_URL}/v1/downloads/fdai-log/${osTarget}`;
    const cliPath = `./${safeName}`;
    return {
      offloadToCli,
      reason: isOversize && isCompressed ? "oversize_and_compressed" : isOversize ? "oversize" : isCompressed ? "compressed" : "ok",
      filename: safeName,
      sizeBytes,
      sizeLabel: formatHumanBytes(sizeBytes),
      kindLabel: archiveKind || (safeName.includes(".") ? safeName.split(".").pop().toUpperCase() : "LOG"),
      osTarget,
      downloadUrl,
      installCmd: buildCliInstallCommand(osTarget),
      inspectCmd: `fdai-log inspect "${cliPath}"`,
      interactiveCmd: `fdai-log interactive "${cliPath}"`,
      analyzeCmd: `fdai-log analyze "${cliPath}" --date YYYY-MM-DD --time-range 00:00-23:59 --report-html ./fdai-report.html --summary-json ./fdai-summary.json`,
    };
  }

  function buildCliOffloadGuidanceCard(info, onDismiss) {
    const targets = ["linux-x86_64", "linux-aarch64", "darwin-aarch64", "darwin-x86_64", "windows-x86_64"];
    let activeTarget = info.osTarget || "linux-x86_64";
    const card = el("div", {
      className: "fdai-cli-offload-card",
      role: "status",
      style: "margin:8px 0;padding:12px 14px;border:1px solid var(--cs-border, #d8dee6);border-radius:10px;background:var(--cs-surface-subtle, var(--cs-card, #ffffff));color:var(--cs-text, inherit);display:grid;gap:8px;font-size:13px;line-height:1.5;",
    });

    const headRow = el("div", { style: "display:flex;align-items:center;justify-content:space-between;gap:8px;flex-wrap:wrap;" });
    const titleWrap = el("div", { style: "display:flex;align-items:center;gap:6px;flex-wrap:wrap;" });
    titleWrap.appendChild(makeBadge(tUi("로컬 CLI 스트리밍 권장", "Local CLI Streaming Recommended"), "sec"));
    titleWrap.appendChild(el("strong", {}, `${info.filename} (${info.sizeLabel} · ${info.kindLabel})`));
    headRow.appendChild(titleWrap);
    if (typeof onDismiss === "function") {
      const closeBtn = el("button", {
        type: "button",
        "aria-label": tUi("안내 닫기", "Dismiss guidance"),
        style: "border:1px solid var(--cs-border, #d8dee6);background:transparent;color:inherit;border-radius:6px;padding:2px 8px;cursor:pointer;font-size:12px;",
      }, "×");
      closeBtn.addEventListener("click", () => onDismiss(card));
      headRow.appendChild(closeBtn);
    }
    card.appendChild(headRow);

    card.appendChild(el("p", { style: "margin:0;color:var(--cs-text-muted, inherit);" }, tUi(
      "네트워크로 1바이트도 업로드하지 않았습니다. 160 MiB 초과 또는 압축 로그(최대 수백 GB)는 원본 분할 없이 로컬 Pure-Rust CLI(fdai-log)로 날짜·시간 범위를 확인해 분석하세요.",
      "Zero bytes were uploaded. Files over 160 MiB or compressed archives (up to hundreds of GB) should be analyzed locally without manual splitting using the Pure-Rust CLI (fdai-log)."
    )));

    const osRow = el("div", { style: "display:flex;align-items:center;gap:8px;flex-wrap:wrap;" });
    osRow.appendChild(el("span", { style: "font-weight:600;" }, tUi("1) CLI 내려받기 (서명 검증):", "1) Download signed CLI:")));
    const targetSel = el("select", {
      "aria-label": tUi("대상 OS/아키텍처", "Target OS/architecture"),
      style: "border:1px solid var(--cs-border, #d8dee6);border-radius:6px;padding:3px 6px;background:var(--cs-card, transparent);color:inherit;font-size:12px;",
    });
    for (const t of targets) {
      const opt = el("option", { value: t }, t);
      if (t === activeTarget) opt.selected = true;
      targetSel.appendChild(opt);
    }
    const dlLink = el("a", {
      href: `${RELEASE_HUB_BASE_URL}/v1/downloads/fdai-log/${activeTarget}`,
      target: "_blank",
      rel: "noopener noreferrer",
      style: "font-weight:600;text-decoration:underline;color:var(--cs-link, inherit);",
    }, `${RELEASE_HUB_BASE_URL}/v1/downloads/fdai-log/${activeTarget}`);
    osRow.appendChild(targetSel);
    osRow.appendChild(dlLink);
    card.appendChild(osRow);

    const makeCmdRow = (labelKo, labelEn, initialCmd) => {
      const wrap = el("div", { style: "display:grid;gap:3px;" });
      wrap.appendChild(el("span", { style: "font-size:12px;color:var(--cs-text-muted, inherit);" }, tUi(labelKo, labelEn)));
      const box = el("div", { style: "display:flex;align-items:center;gap:6px;border:1px solid var(--cs-border, #d8dee6);border-radius:7px;padding:5px 8px;background:var(--cs-code-bg, rgba(127,127,127,0.06));" });
      const codeEl = el("code", { style: "flex:1;overflow-x:auto;white-space:nowrap;font-family:var(--cs-mono, monospace);font-size:12px;" }, initialCmd);
      const copyBtn = el("button", {
        type: "button",
        style: "border:1px solid var(--cs-border, #d8dee6);border-radius:6px;padding:2px 8px;background:var(--cs-card, transparent);color:inherit;cursor:pointer;font-size:12px;flex-shrink:0;",
      }, tUi("복사", "Copy"));
      copyBtn.addEventListener("click", () => copyWithFeedback(copyBtn, codeEl.textContent || ""));
      box.appendChild(codeEl);
      box.appendChild(copyBtn);
      wrap.appendChild(box);
      return { wrap, codeEl };
    };

    const installRow = makeCmdRow("설치 명령어 (SHA-256 검증 포함)", "Install command (with SHA-256 verification)", buildCliInstallCommand(activeTarget));
    const inspectRow = makeCmdRow("2) 날짜·시간 범위 및 이상 날짜 스파이크 확인 (원본 분할 불필요)", "2) Inspect date/time coverage & anomaly spikes (no manual splitting)", info.inspectCmd);
    const interRow = makeCmdRow("3) 대화형 날짜/시간 선택 정밀 분석 (HTML/MD + Zero-PII 요약 JSON 생성)", "3) Interactive date/time picker & deep analysis (HTML/MD + Zero-PII summary JSON)", info.interactiveCmd);
    const analyzeRow = makeCmdRow("비대화형 배치 실행 예시", "Non-interactive batch example", info.analyzeCmd);

    targetSel.addEventListener("change", () => {
      activeTarget = targetSel.value;
      const nextUrl = `${RELEASE_HUB_BASE_URL}/v1/downloads/fdai-log/${activeTarget}`;
      dlLink.href = nextUrl;
      dlLink.textContent = nextUrl;
      installRow.codeEl.textContent = buildCliInstallCommand(activeTarget);
    });

    card.appendChild(installRow.wrap);
    card.appendChild(inspectRow.wrap);
    card.appendChild(interRow.wrap);
    card.appendChild(analyzeRow.wrap);
    card.appendChild(el("div", { style: "font-size:12px;color:var(--cs-text-muted, inherit);" }, tUi(
      "4) 분석 완료 후 생성된 수십 KB의 Zero-PII 요약 파일(./fdai-summary.json)을 이 채팅창에 첨부하면 AI 브리핑과 대응 플레이북으로 바로 이어갈 수 있습니다.",
      "4) After analysis, attach the tiny Zero-PII summary file (./fdai-summary.json) right back here for AI executive briefing and remediation playbooks."
    )));
    return card;
  }

  // Only in this page and never stored: the token opens the text of the file for 30 minutes.
  const keptFiles = new Map();

  function imageRefusal(message) {
    const known = {
      "Images are switched off.": "이미지 첨부가 꺼져 있습니다. 관리자가 설정의 '실행 환경 · 수집기' 화면에서 \"첨부한 이미지를 AI 모델에 보내기\"를 켜면 쓸 수 있습니다.",
      "An image can have up to 8 MB.": "이미지는 8 MB까지 첨부할 수 있습니다.",
      "The image could not be read.": "이미지를 읽지 못했습니다. 잠시 후 다시 첨부해 주세요.",
    };
    const found = Object.keys(known).find((start) => String(message || "").startsWith(start));
    return found ? tUi(known[found], message) : "";
  }

  async function uploadAttachmentForAnalysis(file, signal, named) {
    /* With several files the message says which one it was. */
    const which = named && file ? `${file.name}: ` : "";
    if (!file || typeof file.size !== "number" || file.size <= 0) {
      const e = new Error("empty_attachment");
      e.publicMessage = which + tUi("첨부 파일이 비어 있습니다.", "Uploaded attachment is empty.");
      throw e;
    }
    if (file.size > MAX_CLIENT_ATTACHMENT_BYTES) {
      const e = new Error("attachment_too_large");
      e.publicMessage = which + tUi("첨부 파일이 최대 인메모리 분석 한도(160 MiB)를 초과했습니다.", "Attachment exceeds maximum in-memory analysis limit (160 MiB).");
      throw e;
    }
    const resp = await fetch("/api/v1/chat/analyze-attachment", {
      method: "POST",
      headers: {
        "Content-Type": "application/octet-stream",
        "X-FDAI-Filename": encodeURIComponent(String(file.name || "attachment.csv")),
      },
      body: file,
      signal,
    });
    const data = await resp.json().catch(() => ({}));
    if (!resp.ok || !data || !data.ok || !data.analysis_token) {
      const e = new Error(`attachment_http_${resp.status}`);
      e.publicMessage = which + (
        imageRefusal(data && data.error && data.error.message) ||
        (data && data.error && data.error.message) ||
        tUi("첨부 파일을 읽지 못했습니다 (문서 .pdf .docx .pptx .txt .md, 표 .csv .xlsx .json .jsonl, 로그 .log, 설정 파일과 코드 지원).", "The attached file could not be read (documents .pdf .docx .pptx .txt .md, tables .csv .xlsx .json .jsonl, logs .log, settings and code are supported)."));
      throw e;
    }
    return data;
  }

  /* One result of several, so that a further question and another console use the files as one. */
  async function joinAttachments(read, signal) {
    const resp = await fetch("/api/v1/chat/join-attachments", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ tokens: read.map((one) => one.analysis_token) }),
      signal,
    });
    const data = await resp.json().catch(() => ({}));
    if (!resp.ok || !data.ok || !data.analysis_token) {
      const e = new Error(`attachment_join_http_${resp.status}`);
      e.publicMessage = tUi("첨부한 파일들을 함께 읽지 못했습니다. 파일을 다시 첨부해 주세요.", "The attached files could not be read together. Attach them again.");
      throw e;
    }
    return data;
  }

  window.fdaiChatEngine = {
    el,
    inspectAttachmentPreflight,
    buildCliOffloadGuidanceCard,
    uploadAttachmentForAnalysis,
    addToRunningAnswer,
    saveAnswerFile,
    makeBadge,
    setBadge,
    safeInternalHref,
    safeAssetSrc,
    buildDeepLink,
    localClockShort,
    copyWithFeedback,
    renderMarkdownToNode,
    createAnswerSkeleton,
    createTrajectoryWidget,
    createReferenceRail,
    createStageFlow,
    createEvidenceLinker,
    normalizeStatus,
    buildEvidenceFragment,
    renderStoredTurn,
    recordWord,
    readableLookupScope,
    streamTurn,
  };
})();
