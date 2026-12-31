// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

  /* 5b-2. Azure support case-opening wait state (part of the chat-engine IIFE).
     Shown while the read-only draft request is in flight. Opening a case here only prepares a
     draft for review; nothing is sent to Microsoft.Support until a person approves it later. */

  // <fdai-support-case-opening-model>
  /* Pure typed model: no DOM and no network access, so it can be evaluated in isolation. */
  const SUPPORT_DRAFT_TIMEOUT_MS = 18000;
  const SUPPORT_CASE_STATES = Object.freeze(["opening", "ready", "failed"]);
  const SUPPORT_CASE_TRANSITIONS = Object.freeze({
    opening: Object.freeze(["ready", "failed"]),
    ready: Object.freeze(["failed"]),
    failed: Object.freeze(["opening"]),
  });
  const SUPPORT_CASE_FAILURES = Object.freeze(["timeout", "busy", "rejected", "unavailable", "invalid"]);
  const SUPPORT_CASE_PHASES = Object.freeze(["context", "redaction", "catalog", "draft"]);

  /* Returns the requested state when the transition is allowed, otherwise null (the caller stays put). */
  function nextSupportCaseState(current, requested) {
    if (!SUPPORT_CASE_STATES.includes(current) || !SUPPORT_CASE_STATES.includes(requested)) return null;
    return SUPPORT_CASE_TRANSITIONS[current].includes(requested) ? requested : null;
  }

  /* Classifies a draft response. null means a usable draft; anything malformed fails closed. */
  function classifyDraftFailure(res) {
    const r = res && typeof res === "object" ? res : {};
    const data = r.data && typeof r.data === "object" ? r.data : null;
    const draft = data && data.draft && typeof data.draft === "object" && !Array.isArray(data.draft) ? data.draft : null;
    if (r.ok === true && draft) return null;
    if (r.timedOut === true) return "timeout";
    const status = Number.isInteger(r.status) ? r.status : 0;
    if (status === 429) return "busy";
    if (status >= 400 && status < 500) return "rejected";
    if (r.ok === true) return "invalid";
    return "unavailable";
  }

  /* Phase outcomes come only from the response, so a phase is never shown complete on a guess. */
  function settleSupportCasePhases(data) {
    const d = data && typeof data === "object" ? data : {};
    const draft = d.draft && typeof d.draft === "object" && !Array.isArray(d.draft) ? d.draft : {};
    const services = Array.isArray(d.services_options) ? d.services_options : [];
    const masked = Number.isInteger(draft.redacted_secret_count) && draft.redacted_secret_count > 0 ? draft.redacted_secret_count : 0;
    return {
      context: "done",
      redaction: "done",
      redactedSecretCount: masked,
      catalog: services.length > 0 ? "done" : "fallback",
      draft: d.llm_refined === true ? "refined" : "deterministic",
    };
  }

  /* Whole elapsed seconds for the wait counter; a missing or backwards clock reads as zero. */
  function supportCaseElapsedSeconds(startedAtMs, nowMs) {
    const span = Number(nowMs) - Number(startedAtMs);
    return Number.isFinite(span) && span > 0 ? Math.floor(span / 1000) : 0;
  }
  // </fdai-support-case-opening-model>

  /* Case-opening wait view (DOM API only). The stage is decorative and hidden from assistive
     technology; one polite status node carries the label. Phase rows describe what the single
     read-only draft request does and stay pending until the response confirms an outcome. */
  function createSupportCaseOpeningView(t, onRetry) {
    const limitSeconds = Math.round(SUPPORT_DRAFT_TIMEOUT_MS / 1000);
    const phaseCopy = {
      context: [t("대화 내용 정리", "Gather the conversation"), t("질문과 답변을 케이스 맥락으로 묶습니다", "Bundles the question and answer as case context")],
      redaction: [t("시크릿 자동 마스킹", "Mask secrets"), t("키, 토큰, 서명을 초안에서 가립니다", "Hides keys, tokens, and signatures in the draft")],
      catalog: [t("Microsoft.Support 조회", "Look up Microsoft.Support"), t("서비스와 문제 유형을 읽기 전용으로 찾습니다", "Finds the service and problem type, read-only")],
      draft: [t("4단계 초안 작성", "Write the 4-step draft"), t("AI 보강이 늦으면 규칙 기반 초안을 씁니다", "Falls back to a rule-based draft if AI refinement is slow")],
    };
    const failureCopy = {
      timeout: t(`${limitSeconds}초 안에 응답이 오지 않아 요청을 중단했습니다.`, `No response arrived within ${limitSeconds} seconds, so the request was stopped.`),
      busy: t("다른 초안 요청이 처리 중입니다. 잠시 후 다시 시도해 주세요.", "Another draft request is in progress. Try again shortly."),
      rejected: t("서버가 이 요청을 받아들이지 않았습니다. 권한이나 대화 길이를 확인하세요.", "The server did not accept this request. Check your permission or the conversation length."),
      unavailable: t("초안 서비스를 지금 사용할 수 없습니다.", "The draft service is unavailable right now."),
      invalid: t("응답에 초안이 없어 검토 화면을 열 수 없습니다.", "The response had no draft, so the review screen cannot open."),
    };

    const seal = svgNode("svg", "ed-case-seal", { viewBox: "0 0 48 48", width: 48, height: 48, focusable: "false" });
    seal.append(
      svgNode("circle", "ed-case-seal-core", { cx: 24, cy: 24, r: 13 }),
      svgNode("circle", "ed-case-seal-ring", { cx: 24, cy: 24, r: 19 }),
      svgNode("path", "ed-case-seal-check", { d: "M17.5 24.6l4.6 4.6 8.6-9.6" }),
      svgNode("path", "ed-case-seal-hold", { d: "M20.5 18.5v11M27.5 18.5v11" })
    );
    const fill = (count, className) => Array.from({ length: count }, () => el("span", { className }));
    const stage = el("div", { className: "ed-case-stage", "aria-hidden": "true" }, [
      el("span", { className: "ed-case-aurora is-teal" }),
      el("span", { className: "ed-case-aurora is-amethyst" }),
      el("span", { className: "ed-case-aurora is-dawn" }),
      el("span", { className: "ed-case-stars" }, fill(8, "ed-case-star")),
      el("span", { className: "ed-case-orbit" }, el("span", { className: "ed-case-orbit-ring" }, el("span", { className: "ed-case-orbit-dot" }))),
      el("span", { className: "ed-case-halo" }),
      el("span", { className: "ed-case-motes" }, fill(6, "ed-case-mote")),
      el("span", { className: "ed-case-dossier" }, [
        el("span", { className: "ed-case-dossier-tab" }),
        el("span", { className: "ed-case-line is-title" }),
        el("span", { className: "ed-case-line" }),
        el("span", { className: "ed-case-line" }),
        el("span", { className: "ed-case-line is-short" }),
        seal,
      ]),
    ]);

    const title = el("span", { className: "ed-case-title" }, "");
    const sub = el("span", { className: "ed-case-sub" }, "");
    const live = el("div", { className: "ed-case-live", role: "status", "aria-live": "polite", "aria-busy": "true" }, [title, sub]);
    const elapsed = el("span", { className: "ed-case-elapsed", "aria-hidden": "true" }, "");
    const meta = el("div", { className: "ed-case-meta" }, [
      makeBadge("tone-neutral", t("읽기 전용 초안", "Read-only draft"), false),
      makeBadge("tone-human", t("생성은 담당자 승인 후", "Created only after approval")),
      elapsed,
    ]);
    const phaseRows = {};
    const phaseItems = SUPPORT_CASE_PHASES.map((key) => {
      const glyph = createStateGlyph("waiting");
      const note = el("span", { className: "ed-case-phase-note" }, phaseCopy[key][1]);
      const row = el("li", { className: "ed-case-phase", "data-phase": key, "data-outcome": "pending" }, [
        glyph,
        el("span", { className: "ed-case-phase-text" }, [el("span", { className: "ed-case-phase-name" }, phaseCopy[key][0]), note]),
      ]);
      phaseRows[key] = { row, glyph, note };
      return row;
    });
    const phaseList = el("ol", { className: "ed-case-phases", "aria-label": t("이 요청이 하는 일", "What this request does") }, phaseItems);
    const alertBox = el("div", { className: "ed-case-alert", role: "alert" });
    const retryBtn = el("button", { type: "button", className: "ed-agui-tool-btn ed-support-primary-btn ed-case-retry" }, t("다시 시도", "Try again"));
    const actions = el("div", { className: "ed-case-actions", hidden: true }, [
      retryBtn,
      el("span", { className: "ed-case-actions-note" }, t("같은 대화 내용으로 읽기 전용 초안을 다시 요청합니다.", "Requests the read-only draft again from the same conversation.")),
    ]);
    retryBtn.addEventListener("click", () => {
      if (typeof onRetry === "function") onRetry();
    });

    const skel = (shape) => el("span", { className: `ed-case-skel-block ${shape}` });
    const skeleton = el("div", { className: "ed-case-skel", "aria-hidden": "true" }, [
      el("div", { className: "ed-case-skel-steps" }, [skel("is-pill"), skel("is-pill"), skel("is-pill"), skel("is-pill")]),
      el("div", { className: "ed-case-skel-cols" }, [
        el("div", { className: "ed-case-skel-col" }, [skel("is-label"), skel("is-field"), skel("is-label"), skel("is-area")]),
        el("div", { className: "ed-case-skel-col is-side" }, [skel("is-label"), skel("is-card"), skel("is-field")]),
      ]),
    ]);

    const root = el("div", { className: "ed-case-open", "data-state": "opening", tabindex: "-1" }, [
      el("div", { className: "ed-case-hero" }, [
        stage,
        el("div", { className: "ed-case-copy" }, [
          el("span", { className: "ed-case-eyebrow" }, t("케이스 오픈 · CASE OPENING", "CASE OPENING")),
          live,
          meta,
          phaseList,
          alertBox,
          actions,
        ]),
      ]),
      skeleton,
    ]);

    let startedAt = 0;
    let ticker = null;
    let settleTimer = null;
    let settleResolve = null;
    const seconds = () => supportCaseElapsedSeconds(startedAt, Date.now());
    const stopTicker = () => {
      if (ticker !== null) window.clearInterval(ticker);
      ticker = null;
    };
    const stopSettle = () => {
      if (settleTimer !== null) window.clearTimeout(settleTimer);
      settleTimer = null;
      if (settleResolve) settleResolve();
      settleResolve = null;
    };
    const paintElapsed = () => {
      const s = seconds();
      elapsed.textContent = t(`경과 ${s}초 · 최대 ${limitSeconds}초`, `${s}s elapsed · up to ${limitSeconds}s`);
    };
    const setPhase = (key, outcome, glyphState, noteText) => {
      const rec = phaseRows[key];
      if (!rec) return;
      rec.row.setAttribute("data-outcome", outcome);
      rec.glyph.setAttribute("data-state", glyphState);
      rec.note.textContent = noteText;
    };
    const setState = (state, titleText, subText, busy) => {
      root.setAttribute("data-state", state);
      root.removeAttribute("data-reason");
      title.textContent = titleText;
      sub.textContent = subText;
      live.setAttribute("aria-busy", busy ? "true" : "false");
    };

    return {
      root,
      showOpening() {
        stopTicker();
        stopSettle();
        setState(
          "opening",
          t("지원 케이스를 여는 중", "Opening the support case"),
          t("대화 내용으로 읽기 전용 초안을 준비합니다. 아직 지원 요청은 생성되지 않았습니다.", "Preparing a read-only draft from this conversation. No support request has been created yet."),
          true
        );
        SUPPORT_CASE_PHASES.forEach((key) => setPhase(key, "pending", "waiting", phaseCopy[key][1]));
        alertBox.replaceChildren();
        actions.hidden = true;
        startedAt = Date.now();
        paintElapsed();
        ticker = window.setInterval(paintElapsed, 1000);
      },
      showReady(outcomes) {
        const o = outcomes && typeof outcomes === "object" ? outcomes : {};
        stopTicker();
        setState(
          "ready",
          t("초안이 준비되었습니다", "The draft is ready"),
          t("검토 화면을 엽니다. 지원 요청은 담당자 승인 전까지 생성되지 않습니다.", "Opening the review screen. No support request is created until a person approves it."),
          false
        );
        setPhase("context", "done", "done", t("케이스 맥락으로 묶었습니다", "Bundled as case context"));
        setPhase(
          "redaction",
          "done",
          "done",
          o.redactedSecretCount > 0
            ? t(`시크릿 ${o.redactedSecretCount}건을 가렸습니다`, `Masked ${o.redactedSecretCount} secret(s)`)
            : t("마스킹 검사를 마쳤습니다", "Masking check finished")
        );
        if (o.catalog === "done") setPhase("catalog", "done", "done", t("서비스 목록을 확인했습니다", "Service list confirmed"));
        else setPhase("catalog", "fallback", "unknown", t("목록을 받지 못해 기본값을 씁니다", "No list returned, using defaults"));
        setPhase(
          "draft",
          o.draft === "refined" ? "refined" : "deterministic",
          "done",
          o.draft === "refined" ? t("AI 보강을 반영했습니다", "AI refinement applied") : t("규칙 기반 초안입니다", "Rule-based draft")
        );
        elapsed.textContent = t(`${seconds()}초 만에 준비`, `Ready in ${seconds()}s`);
      },
      showFailed(reason, status) {
        const why = SUPPORT_CASE_FAILURES.includes(reason) ? reason : "unavailable";
        stopTicker();
        stopSettle();
        setState(
          "failed",
          t("초안을 열지 못했습니다", "The draft could not be opened"),
          t("지원 요청은 생성되지 않았고 대화 내용은 그대로입니다.", "No support request was created and the conversation is unchanged."),
          false
        );
        root.setAttribute("data-reason", why);
        SUPPORT_CASE_PHASES.forEach((key) => setPhase(key, "stopped", "unknown", t("확인하지 못했습니다", "Not confirmed")));
        const code = Number.isInteger(status) && status >= 400 && status <= 599 ? ` (HTTP ${status})` : "";
        alertBox.replaceChildren(
          makeBadge("tone-sec", t("초안 열기 실패", "Draft not opened")),
          el("span", { className: "ed-case-alert-text" }, `${failureCopy[why]}${code}`)
        );
        actions.hidden = false;
        elapsed.textContent = t(`${seconds()}초 경과 후 중단`, `Stopped after ${seconds()}s`);
      },
      /* Lets the one-shot completion bloom play before the review form replaces this view. */
      settle() {
        stopSettle();
        const wait = preferReducedMotion() ? 0 : 520;
        return new Promise((resolve) => {
          settleResolve = resolve;
          settleTimer = window.setTimeout(() => {
            settleTimer = null;
            settleResolve = null;
            resolve();
          }, wait);
        });
      },
      focus() {
        try {
          root.focus({ preventScroll: true });
        } catch (_e) {
          if (window.__fdaiReportDiag) window.__fdaiReportDiag("fdai-chat-engine", _e);
        }
      },
      dispose() {
        stopTicker();
        stopSettle();
      },
    };
  }

